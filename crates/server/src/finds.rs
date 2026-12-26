//! Server: rare finds ([draft]; `engine::finds`, `data/finds.toml`): one at a time, near a player who has a pick for it, told in a card, marked on everyone's
//! map, and gone again after a while. What was built, dug, parked or dropped is never touched: none comes near it, and none goes where there is any by then.
use super::*;
use engine::finds::{self, Kind, Shape, Told, FINDS};
use engine::meteorites::way;
use engine::notice::{Notice, Tone};
use serde::{Deserialize, Serialize};

/// None comes nearer than this to a player, or to what somebody built, dug, parked or dropped, m.
const CLEAR_M: f64 = 100.0;
/// A meteorite is told this long before it strikes, s; and how long after that its crater is looked into.
const COMING_S: f64 = 30.0;
const LANDED_S: u64 = 3;
/// Its crater opens late on a busy machine: it is given up as lost only after this, s.
const LOST_S: u64 = 60;
/// Seconds a kind is tried, before the next kind is; and the places looked at in one of them.
const TRIES: u32 = 12;
const LOOKS: u64 = 40;
/// Seconds left when it is told that a find goes; and between two tellings of the marks.
const SOON_S: u32 = 180;
const TELL_S: u64 = 10;

/// The find that lies there now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Now {
    pub told: Told,
    /// The tick its meteorite strikes; 0 once it lies there.
    pub due: u64,
    /// Each cell of it: what it was made and what it was before.
    pub cells: Vec<(Block, u16, u16)>,
    /// What one comes for: taken whole, the find is over.
    pub prize: Vec<(Block, u16)>,
}

/// As the save keeps it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct File {
    /// Seconds of play to the next; None before the first was waited for.
    pub wait: Option<u32>,
    /// How many there were, and the kind of the last.
    pub made: u32,
    pub last: Option<Kind>,
    pub now: Option<Now>,
    /// Those whose time ran out on a world that was not in: shut once it is and nobody is near.
    pub shut: Vec<Now>,
}

impl File {
    /// It read from a save, what lies on no cell of this world left out.
    pub fn sound(mut self, exists: impl Fn(Block) -> bool) -> File {
        let on = |n: &Now| exists(n.told.at) && n.cells.iter().all(|c| exists(c.0)) && n.prize.iter().all(|c| exists(c.0));
        self.now = self.now.filter(on);
        // (ticks begin anew at a start, and what flew is not saved: given up soon)
        if let Some(n) = self.now.as_mut().filter(|n| n.due > 0) {
            n.due = 1;
        }
        self.shut.retain(on);
        self
    }
}

#[derive(Default)]
pub(super) struct Finds {
    pub file: File,
    /// Seconds looked in vain for the one that is due.
    tries: u32,
    /// The one coming was spared (`find_spared`): it broke up.
    pub broke: bool,
    /// Whose `/find` asks for one now, and which kind.
    pub asked: Option<(u32, Option<Kind>)>,
    /// Whether the clients were told of one last.
    sent: bool,
}

impl Server {
    /// Once a second.
    pub(super) fn run_finds(&mut self, changed: &mut Vec<(Block, u16)>) {
        if self.warp > 1 || !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let was = self.finds.file.now.as_ref().map(|n| n.told.at);
        if self.finds.asked.is_some() && self.finds.tries == 0 && was.is_some() {
            self.end_find(true, changed);
        }
        self.shut_finds(changed);
        if self.finds.file.now.is_some() {
            self.tend_find(changed);
        } else {
            self.seek_find(changed);
        }
        let now = self.finds.file.now.as_ref().map(|n| n.told);
        if now.map(|t| t.at) != was || now.is_some() && (self.tick / TICK_HZ as u64).is_multiple_of(TELL_S) || now.is_none() && self.finds.sent {
            self.finds.sent = now.is_some();
            self.clients.iter().for_each(|c| c.link.send(ToClient::Find(now)));
        }
    }

    /// The bodies' ground a find can lie in: made, solid, no city.
    fn ground_of(&self, c: &Client) -> Option<usize> {
        let b = self.world.frame_at(c.phys.pos);
        let body = self.world.bodies.get(b)?;
        (self.world.loaded(b) && !body.gas && body.city.is_none() && self.world.rows.get(b).is_some_and(|r| r.deep.is_none())).then_some(b)
    }

    /// Whether a find may come to client `c`: on foot or in a rover on some ground, with the page of the journal that says it can use one.
    fn may_find(&self, c: &Client) -> bool {
        let knows = |page: &str| knows(c, page);
        let up = |b: usize| (c.phys.pos - self.world.bodies[b].centre).length() - self.world.bodies[b].radius;
        !c.spectator && c.vitals.dead.is_none() && c.aboard.is_none() && !c.aired && knows(&FINDS.after) && self.ground_of(c).is_some_and(|b| up(b) < 1500.0)
    }

    /// Waits for the next, and looks for its place once it is due.
    fn seek_find(&mut self, changed: &mut Vec<(Block, u16)>) {
        let asked = self.finds.asked;
        let i = match asked {
            Some((id, _)) => self.clients.iter().position(|c| c.player.id == id && self.ground_of(c).is_some()),
            None => {
                let fit: Vec<usize> = (0..self.clients.len()).filter(|&i| self.may_find(&self.clients[i])).collect();
                if fit.is_empty() {
                    return;
                }
                let wait = self.finds.file.wait.get_or_insert((FINDS.first * 60.0) as u32);
                if *wait > 0 {
                    *wait -= 1;
                    return;
                }
                Some(fit[self.tick as usize / TICK_HZ as usize % fit.len()])
            }
        };
        let Some(i) = i else {
            self.finds.asked = None;
            return;
        };
        let tries = self.finds.tries;
        self.finds.tries += 1;
        if tries >= 3 * TRIES {
            // (nowhere here: asked again after a while)
            self.finds.tries = 0;
            if let Some(c) = asked.and_then(|a| self.clients.iter().find(|c| c.player.id == a.0)) {
                c.tell(Notice::new(Tone::Care, "find", "No find near you", "No place here suits one: try again farther on"));
            } else {
                self.finds.file.wait = Some(300);
            }
            self.finds.asked = None;
            return;
        }
        let seed = (self.seed as u32 as u64) << 32 ^ (self.finds.file.made as u64) << 8;
        // (another kind than the last)
        let others: Vec<Kind> = Kind::ALL.into_iter().filter(|k| Some(*k) != self.finds.file.last).collect();
        let first = (finds::share(seed, 0) * others.len() as f64) as usize;
        let kind = asked.and_then(|a| a.1).unwrap_or(others[(first + (tries / TRIES) as usize) % others.len()]);
        // (a flight foreseen is some 8 ms, a look at the ground a tenth of one)
        let looks = if kind == Kind::Meteorite { 1 } else { LOOKS };
        let found = (0..looks).find_map(|k| self.lay_find(i, kind, seed ^ (tries as u64 + 1) ^ self.tick << 20 ^ k << 56, changed));
        let Some((now, what)) = found else { return };
        self.finds.tries = 0;
        let lasts = FINDS.lasts as u32;
        for c in self.clients.iter().filter(|c| self.world.frame_at(c.phys.pos) == now.told.at.body as usize) {
            let where_ = way(self.world.bodies[now.told.at.body as usize].centre, c.phys.pos, self.world.block_centre(now.told.at));
            c.tell(match kind {
                Kind::Meteorite => Notice::new(Tone::Good, "find", "A meteorite is coming down", format!("{where_}: star iron, for {lasts} min")),
                Kind::Hollow => Notice::new(Tone::Good, "find", "A crystal hollow has opened", format!("{where_}: it falls shut in {lasts} min")),
                Kind::Vein => Notice::new(Tone::Good, "find", format!("Rich {what} vein laid bare"), format!("{where_}: buried again in {lasts} min")),
            });
        }
        self.finds.asked = None;
        self.finds.file.made += 1;
        self.finds.file.last = Some(kind);
        self.finds.broke = false;
        self.finds.file.now = Some(now);
    }

    /// A find of this kind made near client `i`, and what a vein holds, if the one place that `seed` gives suits it.
    fn lay_find(&mut self, i: usize, kind: Kind, seed: u64, changed: &mut Vec<(Block, u16)>) -> Option<(Now, String)> {
        let u = |k: u64| finds::share(seed, k);
        let feet = self.clients[i].phys.pos;
        let b = self.ground_of(&self.clients[i])?;
        let body = &self.world.bodies[b];
        let most = FINDS.far_m[1].min(body.radius * 1.05);
        let least = FINDS.far_m[0].min(most * 0.6);
        let d = finds::toward(&self.world, b, feet, least + (most - least) * u(1), std::f64::consts::TAU * u(2));
        let (centre, radius) = (body.centre, body.radius);
        let at = self.world.air_over_ground(b, d);
        let p = self.world.block_centre(at);
        // (`body`'s frame alone: a small moon's other side is near too)
        if at.body as usize != b || self.world.fluid_surface(p).is_some() || self.clients.iter().any(|c| c.phys.pos.distance(p) < CLEAR_M) {
            return None;
        }
        let turn = (u(3) * 4.0) as u8;
        let mut due = 0;
        let mut what = String::new();
        let shape = match kind {
            Kind::Vein => {
                let ore = self.vein_ore(b, u(4))?;
                what = ore_name(ore);
                finds::vein(&self.world, at, turn, ore)?
            }
            Kind::Hollow => finds::hollow(&self.world, at, turn, seed)?,
            Kind::Meteorite => Shape::default(),
        };
        if !self.untouched(b, p, CLEAR_M) {
            return None;
        }
        if kind == Kind::Meteorite {
            let hit = Block { pos: at.pos - glam::IVec3::Z, ..at };
            if !BLOCKS.solid(self.world.block(hit)) {
                return None;
            }
            let rock = engine::strikes::Rock { far: 0.0, way: 0.0, from: 0.0, wide: 0.3 + 0.5 * u(5), speed: 1400.0, angle: 45.0 + 25.0 * u(6), after: 0.0 };
            let g = self.world.gravity(p).length().max(0.1);
            let strike = rock.strike(g, engine::impact::ground_strength(&self.world, hit), radius);
            let (north, east) = engine::meteorites::north_east((p - centre).normalize());
            let from = std::f64::consts::TAU * u(7);
            let (hit, _, met, ..) = self.launch_meteor(hit, north * from.cos() + east * from.sin(), strike, COMING_S).ok()?;
            let q = self.world.block_centre(hit);
            // (a hill on its way is asked again)
            if !matches!(met, engine::impact::Contact::Crater(_)) || !self.untouched(b, q, CLEAR_M) || self.world.fluid_surface(q + d).is_some() || self.clients.iter().any(|c| c.phys.pos.distance(q) < CLEAR_M) {
                self.meteors.pop();
                self.events.pop();
                return None;
            }
            due = self.meteors.last().map_or(0, |m| m.2);
            self.quiet.push((hit, due + 60 * TICK_HZ as u64));
            let told = Told { kind, at: Block { pos: hit.pos + glam::IVec3::Z, ..hit }, left: (FINDS.lasts * 60.0) as u32 };
            return Some((Now { told, due, cells: Vec::new(), prize: Vec::new() }, what));
        }
        let mut now = Now { told: Told { kind, at: shape.mark.unwrap_or(at), left: (FINDS.lasts * 60.0) as u32 }, due, cells: Vec::new(), prize: Vec::new() };
        self.put_find(&mut now, &shape, changed);
        Some((now, what))
    }

    /// Lays `s` into the ground.
    fn put_find(&mut self, now: &mut Now, s: &Shape, changed: &mut Vec<(Block, u16)>) {
        for &(c, m) in &s.cells {
            let was = self.world.block(c);
            if was != m {
                now.cells.push((c, m, was));
                self.world.set_block(c, m);
                changed.push((c, m));
            }
        }
        now.prize = s.prize.iter().map(|c| (*c, self.world.block(*c))).collect();
    }

    /// The ore of a vein on body `b`: at home one of the newest the players there know, elsewhere one that world has.
    fn vein_ore(&self, b: usize, u: f64) -> Option<u16> {
        let list: Vec<u16> = if b == 0 {
            let known = |page: &str| self.clients.iter().any(|c| knows(c, page));
            let all: Vec<u16> = FINDS.vein.iter().filter(|v| known(&v.after)).map(|v| BLOCKS.id(&v.ore)).collect();
            // (`/find` before any: the first)
            if all.is_empty() { vec![BLOCKS.id(&FINDS.vein[0].ore)] } else { all[all.len().saturating_sub(FINDS.newest)..].to_vec() }
        } else {
            finds::ores(&self.world, b)
        };
        list.get((u * list.len() as f64) as usize).copied()
    }

    /// The find that lies there: its time runs while anybody plays, on whatever world, and it goes once that is up and nobody is near.
    fn tend_find(&mut self, changed: &mut Vec<(Block, u16)>) {
        let Some(mut now) = self.finds.file.now.take() else { return };
        let b = now.told.at.body as usize;
        let mid = self.world.block_centre(now.told.at);
        if self.clients.is_empty() {
            self.finds.file.now = Some(now);
            return;
        }
        // (everybody has left its world: it holds up no other)
        if !self.world.loaded(b) {
            now.told.left = now.told.left.saturating_sub(1);
            let over = now.told.left == 0;
            self.finds.file.now = Some(now);
            if over {
                self.end_find(true, changed);
            }
            return;
        }
        if now.due > 0 {
            if self.tick < now.due + LANDED_S * TICK_HZ as u64 {
                self.finds.file.now = Some(now);
                return;
            }
            let hit = Block { pos: now.told.at.pos - glam::IVec3::Z, ..now.told.at };
            let broke = std::mem::take(&mut self.finds.broke);
            if broke || BLOCKS.solid(self.world.block(hit)) {
                if !broke && self.tick < now.due + LOST_S * TICK_HZ as u64 {
                    self.finds.file.now = Some(now);
                    return;
                }
                // (lost: the server stopped while it flew)
                let why = if broke { "It would have struck too near to somebody" } else { "Nothing of it reached the ground" };
                for c in self.clients.iter().filter(|c| self.world.frame_at(c.phys.pos) == b) {
                    c.tell(Notice::new(Tone::Info, "find", "The meteorite broke up", why));
                }
                self.next_find(300);
                return;
            }
            now.due = 0;
            let heart = finds::heart(&self.world, hit);
            now.told.at = heart.prize.first().copied().unwrap_or(now.told.at);
            self.put_find(&mut now, &heart, changed);
        }
        let taken = now.prize.iter().all(|(c, m)| self.world.block(*c) != *m);
        now.told.left = now.told.left.saturating_sub(1);
        let left = now.told.left;
        if left == SOON_S && !taken {
            for c in self.clients.iter().filter(|c| self.world.frame_at(c.phys.pos) == b) {
                let where_ = way(self.world.bodies[b].centre, c.phys.pos, mid);
                c.tell(Notice::new(Tone::Info, "find", format!("{}: {} min left", now.told.kind.name(), SOON_S / 60), format!("{where_}. It stays while you are near")));
            }
        }
        let near = self.clients.iter().any(|c| c.phys.pos.distance(mid) < FINDS.near_m);
        self.finds.file.now = Some(now);
        if taken || left == 0 && !near {
            // (emptied, it stays as it is left)
            self.end_find(!taken, changed);
        }
    }

    /// The find is over; with `shut` its ground is made as it was, unless something was built, parked or dropped there.
    fn end_find(&mut self, shut: bool, changed: &mut Vec<(Block, u16)>) {
        let Some(now) = self.finds.file.now.take() else { return };
        let [least, most] = FINDS.apart;
        let wait = least + (most - least) * finds::share(self.seed as u32 as u64, 1 << 20 | self.finds.file.made as u64);
        self.next_find((wait * 60.0) as u32);
        if shut {
            self.finds.file.shut.push(now);
            self.shut_finds(changed);
        }
    }

    /// Whether somebody is near find `now`.
    fn find_watched(&self, now: &Now) -> bool {
        let mid = self.world.block_centre(now.told.at);
        self.clients.iter().any(|c| c.phys.pos.distance(mid) < FINDS.near_m)
    }

    /// Those that are over and whose world is in are shut.
    fn shut_finds(&mut self, changed: &mut Vec<(Block, u16)>) {
        let mut k = 0;
        while k < self.finds.file.shut.len() {
            let now = &self.finds.file.shut[k];
            if self.world.loaded(now.told.at.body as usize) && !self.find_watched(now) {
                let now = self.finds.file.shut.remove(k);
                self.shut_find(&now, changed);
            } else {
                k += 1;
            }
        }
    }

    fn shut_find(&mut self, now: &Now, changed: &mut Vec<(Block, u16)>) {
        let (at, mid) = (now.told.at, self.world.block_centre(now.told.at));
        // (whatever was set in it, a torch or a rail too, keeps it open)
        let used = now.cells.iter().any(|&(c, put, was)| ![put, was, engine::blocks::AIR].contains(&self.world.block(c)));
        if used || self.built_near(at.body, mid, FINDS.near_m) || !self.none_parked(mid, FINDS.near_m) {
            return;
        }
        for &(c, put, was) in &now.cells {
            let is = self.world.block(c);
            // (what is left of a meteorite's heart is iron like any other's)
            let to = if now.told.kind == Kind::Meteorite { BLOCKS.id("meteoric iron") } else { was };
            // (what was dug there since is filled too)
            if is != to && (is == put || is == engine::blocks::AIR && now.told.kind != Kind::Meteorite) {
                self.world.set_block(c, to);
                changed.push((c, to));
            }
        }
    }

    /// `/find go`: client `i` beside the find that lies there, looking at it; asked from there, into it.
    pub(super) fn go_to_find(&mut self, i: usize) -> String {
        let Some(now) = self.finds.file.now.as_ref().filter(|n| n.due == 0) else { return "no find lies there now: /find first".into() };
        let (at, mid) = (now.told.at, self.world.block_centre(now.told.at));
        let feet = self.clients[i].phys.pos;
        // (its lowest open cells' middle: from beyond the mouth one looks down the way in, and in there back at the way out)
        let open: Vec<Block> = now.cells.iter().filter(|c| !BLOCKS.solid(c.1)).map(|c| c.0).collect();
        let low = open.iter().map(|b| b.pos.z).min().unwrap_or(at.pos.z);
        let floor: Vec<Block> = open.into_iter().filter(|b| b.pos.z == low).collect();
        let heart = floor.get(floor.len() / 4).map_or(mid + DVec3::Z, |b| self.world.block_centre(*b));
        let out = (mid - heart).normalize_or(DVec3::X);
        let (to, look) = if feet.distance(mid) < 25.0 && !floor.is_empty() {
            (heart, out)
        } else {
            // (a meteorite has no way in: the second time one stands at its star iron)
            let off = if feet.distance(mid) < 25.0 { 2.0 } else { 7.0 };
            let to = self.world.air_over_ground(at.body as usize, (mid + out * off - self.world.bodies[at.body as usize].centre).normalize());
            (self.world.block_centre(to), -out)
        };
        self.put(i, to, look);
        String::new()
    }

    /// Whether the meteorite foreseen at `hit` is the find that is coming.
    pub(super) fn is_find(&self, hit: Block) -> bool {
        self.finds.file.now.as_ref().is_some_and(|n| n.due > 0 && n.told.at == Block { pos: hit.pos + glam::IVec3::Z, ..hit })
    }

    /// Whether that one must not strike: somebody stands, built, parked or dropped something there while it flew.
    pub(super) fn find_spared(&self, hit: Block) -> bool {
        let p = self.world.block_centre(hit);
        let clear = engine::strikes::STRIKES.clear_m;
        self.is_find(hit) && (self.clients.iter().any(|c| c.phys.pos.distance(p) < clear) || !self.none_parked(p, clear) || self.built_near(hit.body, p, clear))
    }

    fn next_find(&mut self, secs: u32) {
        self.finds.file.wait = Some(secs);
        self.finds.tries = 0;
    }
}

fn knows(c: &Client, page: &str) -> bool {
    use engine::journal::{State, JOURNAL};
    JOURNAL.index(page).is_some_and(|k| c.journal.get(k) == Some(&State::Known))
}

/// What a vein of `ore` is called in a card: its metal, as the prospecting tools name it.
fn ore_name(ore: u16) -> String {
    let gives = engine::ore::MINERALS.kinds.iter().find(|k| k.block == ore).map(|k| k.gives.as_str());
    let name = gives.and_then(|g| engine::ore::SOUGHT.iter().find(|s| s.gives == g)).map(|s| s.name.to_lowercase());
    name.unwrap_or_else(|| BLOCKS.get(ore).map_or(String::new(), |d| d.name.clone()))
}
