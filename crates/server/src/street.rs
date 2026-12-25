//! Server: the Indigenti's lit street (`docs/design/indigenti-world.md`, "The first piece"): only in a world of generation `CITY`. Its people
//! (`engine::people`) go by the clock, so they are not stepped or saved; here is only what a player changes of that: who stands still to talk.
//! And the first delivery (`/deliver`): what it mends (`City::mending`) is laid step by step as plain edits, so it is saved, lit and drawn as
//! any other block; how far it came is kept in the save (`Save::street`).
use super::*;
use engine::belt::{Belts, Item};
use engine::notice::{Notice, Tone};
use engine::people::{self, Doing, Person, Street as State};
use engine::world::{City, Mend, CITY};

/// The seconds the light takes to run down the streets, the works to be mended, and each house.
const LIGHT_S: f64 = 60.0;
const WORKS_S: f64 = 40.0;
const HOUSE_S: f64 = 60.0;
/// The seconds all of it takes to go back (`/deliver back`).
const BACK_S: f64 = 12.0;
/// How long somebody stands still after a word, s, and after looking up at a player who comes near.
const TALK_S: f64 = 7.0;
const LOOK_S: f64 = 2.5;
/// How near a player is looked up at, m, and how far they must have gone to be looked up at again.
const LOOK_M: f64 = 6.0;
const FORGET_M: f64 = 40.0;
/// Seconds between two words.
const WAIT_S: f64 = 0.6;
/// How fast one who stood talking makes up for it, s a second.
const HURRY: f64 = 0.6;
/// Ticks from a start to when the plan is taken: 5 s, by when it is long done.
const PLAN_TICK: u64 = 100;
/// Talks remembered: past it all are forgotten.
const WORDS: usize = 4096;

/// What the line makes, and how far along it each is made: rusted scrap in, gears out.
const MADE: [(&str, f64); 4] = [("crushed hematite", 0.0), ("iron ingot", 0.25), ("iron plate", 0.55), ("cut gear", 0.8)];
/// Ticks between two pieces laid on the line.
const PIECE: u64 = 30;

/// What the first delivery mends, worked out once, beside the ticks (`City::mending`: seconds of one core).
struct Plan {
    steps: Vec<Mend>,
    /// What stands in a step's cell once all are done.
    last: FxMap<glam::IVec3, u16>,
    /// The number of steps at the end of the light, the works and each house.
    ends: Vec<usize>,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Who {
    /// How far behind their day they are, s.
    late: f64,
    /// They stand still till then (`Server::clock`), looking at this player.
    till: f64,
    at: u32,
}

#[derive(Default)]
pub(super) struct Street {
    plan: Option<Plan>,
    /// The tick it was asked for, and it being worked out.
    since: Option<u64>,
    coming: Option<Receiver<Plan>>,
    /// How many of the plan's steps are done; the share of one more.
    pub(super) done: usize,
    part: f64,
    /// Under way: forward, or back.
    pub(super) goes: Option<bool>,
    /// The steps a player stood in the way of.
    held: Vec<usize>,
    pub(super) who: FxMap<u32, Who>,
    /// The works' belt from its start, and its goods with how many cells along each is made.
    line: Vec<Block>,
    made: Vec<(u16, usize)>,
    /// By player and person: the words they had, kept as long as the server runs.
    words: BTreeMap<(String, u32), usize>,
    /// Who has looked up at which player.
    seen: BTreeSet<(u32, u32)>,
    spoke: FxMap<u32, f64>,
    /// The creature rows they are drawn as (`people::KIND` and those named after it): each keeps their own.
    kinds: Vec<u16>,
}

impl Street {
    /// For the save. What a player stands in the way of is tried again after a load.
    pub(super) fn file(&self) -> (u32, u8) {
        let done = self.held.iter().copied().min().unwrap_or(self.done).min(self.done);
        (done as u32, self.goes.map_or(0, |on| if on { 1 } else { 2 }))
    }
    pub(super) fn read(&mut self, (done, goes): (u32, u8)) {
        (self.done, self.goes) = (done as usize, [None, Some(true), Some(false)].get(goes as usize).copied().flatten());
    }
}

impl Server {
    pub(super) fn in_city(&self) -> bool {
        self.world.bodies[0].gen == CITY
    }

    /// The way a new player first looks: in the city along the avenue at the hall.
    pub(super) fn first_look(&self, at: DVec3) -> DVec3 {
        if !self.in_city() {
            return DVec3::X;
        }
        let hall = self.world.bodies[0].in_city(engine::world::HALL.0 as f64, engine::world::HALL.1 as f64);
        phys::tangent(hall - at, phys::up(&self.world, at), DVec3::X)
    }

    /// Has what is mended worked out on a thread of its own, and takes it at tick `PLAN_TICK`, so a replay has it at the same one. A delivery
    /// asked for before that begins then.
    pub(super) fn plan_street(&mut self) {
        if !self.in_city() || self.street.plan.is_some() {
            return;
        }
        let c = City { n: self.world.bodies[0].n };
        let coming = self.street.coming.take().unwrap_or_else(|| {
            let (tx, rx) = channel();
            let make = move || {
                let (steps, ends) = c.mending();
                let last = steps.iter().copied().collect();
                tx.send(Plan { steps, last, ends })
            };
            std::thread::Builder::new().name("the street's plan".into()).spawn(make).expect("a thread for the street's plan");
            rx
        });
        let since = *self.street.since.get_or_insert(self.tick);
        if self.tick < since + PLAN_TICK {
            self.street.coming = Some(coming);
            return;
        }
        let plan = coming.recv().expect("the street's plan");
        self.street.done = self.street.done.min(plan.steps.len());
        self.street.plan = Some(plan);
    }

    /// The cell of a place in the city, its layer from the street's.
    pub(super) fn street_cell(&self, p: glam::IVec3) -> Block {
        Block { body: 0, face: City::FACE, pos: p + glam::IVec3::Z * self.world.bodies[0].street() }
    }

    /// How far the first delivery's mending is, and the name of what is mended next.
    fn street_state(&self) -> (State, &'static str) {
        let Some(p) = &self.street.plan else { return (State::Dark, "") };
        let d = self.street.done;
        match p.ends.iter().position(|e| d < *e) {
            _ if d == 0 || self.street.goes == Some(false) => (State::Dark, ""),
            None => (State::Done, ""),
            Some(0) => (State::Lighting, "the works"),
            Some(1) => (State::Mending, "the works"),
            Some(k) => (State::Mending, ["the first house", "the second house", "the last house"][(k - 2).min(2)]),
        }
    }

    /// `/deliver`: the first antimatter comes, or with `back` it never came.
    pub(super) fn deliver(&mut self, back: Option<&str>) -> String {
        if !self.in_city() {
            return "nobody here waits for it\n  Main menu, New world, Land: Indigenti city".into();
        }
        if back.is_some_and(|w| w != "back") {
            return "/deliver, or /deliver back".into();
        }
        let (done, goes) = (self.street.done, self.street.goes);
        if back.is_some() {
            if done == 0 {
                return "nothing was delivered yet: /deliver".into();
            }
            (self.street.goes, self.street.part) = (Some(false), 0.0);
            self.street.held.clear();
            return "the street goes dark again: /deliver when it is".into();
        }
        match goes {
            Some(false) => "wait until the street is dark".into(),
            Some(true) => "it came: watch the street".into(),
            // (it stops only whole or dark)
            None if done > 0 => "all it mends is mended: /deliver back to see it again".into(),
            None => {
                (self.street.goes, self.street.part) = (Some(true), 0.0);
                self.street_card(Tone::Good, "The first delivery", "Watch the light run from the hall down the street");
                "delivered: 1 kg of antimatter".into()
            }
        }
    }

    fn street_card(&self, tone: Tone, title: &str, todo: &str) {
        self.clients.iter().for_each(|c| c.tell(Notice::new(tone, "delivery", title, todo)));
    }

    /// The mending a tick on.
    pub(super) fn mend_street(&mut self, changed: &mut Vec<(Block, u16)>) {
        if !self.in_city() {
            return;
        }
        self.plan_street();
        let Some(goes) = self.street.goes else { return };
        let Some(plan) = self.street.plan.take() else { return };
        let city = City { n: self.world.bodies[0].n };
        let dt = self.dt;
        let all = plan.steps.len();
        if goes {
            let k = plan.ends.iter().position(|e| self.street.done < *e).unwrap_or(plan.ends.len() - 1);
            let from = if k == 0 { 0 } else { plan.ends[k - 1] };
            self.street.part += (plan.ends[k] - from) as f64 * dt / [LIGHT_S, WORKS_S, HOUSE_S][k.min(2)];
            let n = (self.street.part as usize).min(plan.ends[k] - self.street.done);
            self.street.part -= n as f64;
            let todo: Vec<usize> = std::mem::take(&mut self.street.held).into_iter().chain(self.street.done..self.street.done + n).collect();
            for s in todo {
                let (p, m) = plan.steps[s];
                let b = self.street_cell(p);
                let was = self.world.block(b);
                // (what a player built in its place stays)
                let own = was == AIR || was == city.cell(City::FACE, p.x, p.y, p.z, false).block();
                if !own || was == m {
                    continue;
                }
                if BLOCKS.solid(m) && self.clients.iter().any(|c| !c.spectator && phys::holds(&self.world, &c.phys, b)) {
                    self.street.held.push(s);
                    continue;
                }
                self.lay_street(b, was, m, changed);
            }
            self.street.done += n;
            if self.street.done == plan.ends[k] && n > 0 {
                match k {
                    0 => self.street_card(Tone::Good, "The street has light", "Next they mend the works, then three houses"),
                    1 => self.street_card(Tone::Good, "The works run again", "Go in and watch the line"),
                    _ if self.street.done == all => self.street_card(Tone::Good, "Three houses are whole again", "Talk to those who live there"),
                    _ => {}
                }
            }
            // (one who stands in the way of the last steps holds up nothing but them)
            if self.street.done == all && self.street.held.is_empty() {
                self.street.goes = None;
            }
        } else {
            self.street.part += all as f64 * dt / BACK_S;
            let n = (self.street.part as usize).min(self.street.done);
            self.street.part -= n as f64;
            for s in (self.street.done - n..self.street.done).rev() {
                let (p, m) = plan.steps[s];
                let b = self.street_cell(p);
                let (was, old) = (self.world.block(b), city.cell(City::FACE, p.x, p.y, p.z, false).block());
                let in_way = BLOCKS.solid(old) && self.clients.iter().any(|c| !c.spectator && phys::holds(&self.world, &c.phys, b));
                if (was == m || Some(&was) == plan.last.get(&p)) && was != old && !in_way {
                    self.lay_street(b, was, old, changed);
                }
            }
            self.street.done -= n;
            if self.street.done == 0 {
                self.street.goes = None;
            }
        }
        self.street.plan = Some(plan);
    }

    fn lay_street(&mut self, b: Block, was: u16, now: u16, changed: &mut Vec<(Block, u16)>) {
        // (what lies on the line goes with it, and the robots do not mourn what the street takes back)
        for i in self.world.belts.cells.remove(&b).iter().flatten().flatten() {
            *self.item_made.entry(i.stack.item).or_default() -= i.stack.n as i64;
        }
        self.bots.took.push(b);
        self.world.set_block(b, now);
        changed.push((b, now));
        self.events.push(Event::Edit { at: b, was, now, by: None });
    }

    /// By the world's clock, which goes on after a load and which `/time` sets: where person k stands now, their feet and which way they look, and what they do.
    pub(super) fn person_at(&self, k: usize) -> (DVec3, DVec3, Doing) {
        let (p, w) = (&people::all()[k], self.street.who.get(&(k as u32)).copied().unwrap_or_default());
        let s = p.at(self.tick0.wrapping_add(self.tick) as f64 * self.dt - w.late);
        let b = &self.world.bodies[0];
        let foot = b.in_city(s.u, s.v);
        let up = (foot - b.centre).normalize();
        let at = foot + up * s.up;
        if self.clock() < w.till {
            if let Some(c) = self.clients.iter().find(|c| c.player.id == w.at) {
                return (at, phys::tangent(c.phys.pos - at, up, DVec3::X), Doing::Rest);
            }
        }
        (at, phys::tangent(b.in_city(s.u + s.face[0], s.v + s.face[1]) - foot, up, DVec3::X), s.doing)
    }

    /// The people a tick on: who stands talking falls behind their day, and makes up for it after.
    pub(super) fn people(&mut self) {
        if !self.in_city() {
            return;
        }
        if self.street.kinds.is_empty() {
            self.street.kinds = (0..self.herds.kinds.len() as u16).filter(|k| self.herds.kinds[*k as usize].name.starts_with(people::KIND)).collect();
        }
        let (now, dt) = (self.clock(), self.dt);
        self.street.spoke.retain(|id, _| self.clients.iter().any(|c| c.player.id == *id));
        let who: Vec<(u32, DVec3)> = self.clients.iter().filter(|c| !c.spectator && c.vitals.dead.is_none()).map(|c| (c.player.id, c.phys.pos)).collect();
        for k in 0..people::all().len() {
            let at = self.person_at(k).0;
            for &(id, p) in &who {
                let far = p.distance(at);
                if far < LOOK_M && self.street.seen.insert((k as u32, id)) {
                    let w = self.street.who.entry(k as u32).or_default();
                    if w.till < now {
                        (w.till, w.at) = (now + LOOK_S, id);
                    }
                } else if far > FORGET_M {
                    self.street.seen.remove(&(k as u32, id));
                }
            }
        }
        self.street.seen.retain(|s| who.iter().any(|w| w.0 == s.1));
        self.street.who.retain(|_, w| {
            w.late = if now < w.till { w.late + dt } else { w.late - HURRY * dt };
            w.late > 0.0
        });
    }

    /// The people as the clients are told of them, with the animals (`send_animals`).
    pub(super) fn people_seen(&self) -> Vec<engine::net::Animal> {
        let kinds = &self.street.kinds;
        if !self.in_city() || kinds.is_empty() {
            return Vec::new();
        }
        (0..people::all().len())
            .map(|k| {
                let (at, fwd, doing) = self.person_at(k);
                let act = if doing == Doing::Walk { engine::herds::Mind::Wander } else { engine::herds::Mind::Stand };
                engine::net::Animal { id: people::FIRST + k as u32, kind: kinds[(k * 5 + k / 4) % kinds.len()], pos: at.to_array(), fwd: fwd.as_vec3().to_array(), act: act as u8, call: 0, hurt: 0 }
            })
            .collect()
    }

    /// Client i speaks to person `id` (`ToServer::Talk`): they stop, look at them and say something.
    pub(super) fn talk(&mut self, i: usize, id: u32) {
        let (Some(p), true) = (people::of(id), self.in_city()) else { return };
        let k = id - people::FIRST;
        let c = &self.clients[i];
        let (now, me, name) = (self.clock(), c.player.id, c.player.name.clone());
        let eye = c.phys.pos + phys::up(&self.world, c.phys.pos) * phys::EYE;
        let at = self.person_at(k as usize).0;
        let body = at + phys::up(&self.world, at) * 1.0;
        if name.is_empty() || c.vitals.dead.is_some() || eye.distance(body) > people::NEAR + 1.0 || self.street.spoke.get(&me).is_some_and(|t| now < t + WAIT_S) {
            return;
        }
        self.street.spoke.insert(me, now);
        let (state, next) = self.street_state();
        if self.street.words.len() >= WORDS {
            self.street.words.clear();
        }
        let turn = self.street.words.entry((name.clone(), k)).or_default();
        let line = p.says(&name, *turn, *turn > 0, state, next);
        *turn += 1;
        let w = self.street.who.entry(k).or_default();
        (w.till, w.at) = (now + TALK_S, me);
        self.clients[i].tell(Notice::new(Tone::Info, "talk", card_title(p), line));
    }

    /// The works' line (`City::line`), its belt running: scrap is laid on at its start, is something else past each of its stations, and what
    /// comes to its end is taken away, a player's own too. What it makes is free to take: this world is a look ahead, not a game to win. What was put on, and what was taken off, for the clients.
    pub(super) fn works_line(&mut self, belts: &mut Belts, mut put: impl FnMut(&mut Belts, Block, usize, Item) -> bool, mut take: impl FnMut(&mut Belts, Block, usize, usize)) {
        if !self.in_city() || self.world.turning.is_empty() {
            return;
        }
        if self.street.line.is_empty() {
            let line: Vec<Block> = City { n: self.world.bodies[0].n }.line().map(|p| self.street_cell(p)).collect();
            self.street.made = MADE.iter().map(|(n, at)| (ITEMS.named(n).expect("the line's goods"), (at * line.len() as f64) as usize)).collect();
            self.street.line = line;
        }
        // (given back below)
        let (line, made) = (std::mem::take(&mut self.street.line), std::mem::take(&mut self.street.made));
        let runs = |s: &Server, b: Block| s.world.turning.contains_key(&b);
        let count = |s: &mut Server, m: u16, n: i64| *s.item_made.entry(m).or_default() += n;
        for lane in 0..2 {
            if self.tick % PIECE == lane as u64 * PIECE / 2 && runs(self, line[0]) && put(belts, line[0], lane, Item::new(Stack::new(made[0].0, 1), 0.0, 0)) {
                count(self, made[0].0, 1);
            }
            // (a station's cell: what came to it as the one before goes on as the next)
            for w in made.windows(2) {
                let b = line[w[1].1];
                let Some(k) = belts.cells.get(&b).and_then(|c| c[lane].iter().position(|i| i.stack.item == w[0].0 && i.s >= 0.4)) else { continue };
                let s = belts.cells[&b][lane][k].s;
                take(belts, b, lane, k);
                count(self, w[0].0, -1);
                if put(belts, b, lane, Item::new(Stack::new(w[1].0, 1), s, 0)) {
                    count(self, w[1].0, 1);
                }
            }
            let b = *line.last().expect("a line");
            if let Some(i) = belts.cells.get(&b).and_then(|c| c[lane].first()).copied().filter(|i| i.s >= 0.5) {
                take(belts, b, lane, 0);
                count(self, i.stack.item, -(i.stack.n as i64));
            }
        }
        (self.street.line, self.street.made) = (line, made);
    }
}

/// A person's name and trade over what they say; the name alone where both are too long.
fn card_title(p: &Person) -> String {
    let t = format!("{}, {}", p.name, p.trade);
    if t.chars().count() <= engine::notice::TITLE { t } else { p.name.to_string() }
}
