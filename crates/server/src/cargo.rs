//! Server: ships on a cargo run ([draft], the developer, 2026-12-23: "ships landing and leaving every couple of minutes"). A ship remembers the last
//! two launch pads it left from; its pilot switches the run on at the helm on one of them (match speed's key), gets out, and from then on
//! it goes back and forth between them with nobody aboard. On a pad it empties into the `cargo unloader`s at the pad's edge, fills from the
//! `cargo loader`s there, waits while a fuel loader fills it, and leaves by the autopilot. It comes down on the very cells it stood on.
//! What keeps it is told in the loaders' windows, and on a card once it has waited a minute for something that does not mend itself.
use super::*;
use crate::ships::{fitted, kind_of, looks, step, Not, Ship, SIDES};
use engine::blocks::{AIR, BLOCKS};
use engine::notice::{Notice, Tone};
use engine::rigid::{cell_turn, Rigid};
use engine::ship::{self, Dock};
use glam::{DQuat, IVec3};

/// Stacks each loader moves a second.
const STACKS: usize = 4;
/// A ship with something aboard leaves when no more came for this long, s.
const QUIET_S: u32 = 60;
/// A fuel loader that gave nothing for this long is waited for no more, s.
const DRY_S: u32 = 5;
/// How often what stands round a waiting ship is looked over again, and how often one that could not leave tries once more, s.
const LOOK_S: u32 = 10;
/// Trouble is told on a card after this long, s.
const TELL_S: u32 = 60;
/// One this near its place as it comes to rest stands on exactly the cells it had there, m.
const NEAR: f64 = 4.0;
/// Two places nearer to each other than this are one pad, m.
const APART: f64 = 24.0;

/// Where a ship stands: its cockpit's cell, and the cockpit's block, which says the way it looks.
pub type Spot = (Block, u16);

/// A ship's run: the last two launch pads it left from, the later one last, and whether it flies between them by itself.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Run {
    pub ends: Vec<Spot>,
    pub on: bool,
}

/// The runs as saved: of the ships that stand, by their cockpits, and of those in flight, by their bodies, with where each comes down.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RunsFile {
    pub standing: Vec<(Block, Run)>,
    pub flying: Vec<(u32, Run, Option<Spot>)>,
}

impl RunsFile {
    /// Only what the world loaded can hold.
    pub fn check(&mut self, on: impl Fn(&Block) -> bool) {
        let whole = |r: &Run| r.ends.len() <= 2 && r.ends.iter().all(|e| on(&e.0) && ship::is_helm(e.1));
        self.standing.retain(|(b, r)| on(b) && whole(r));
        self.flying.retain(|(_, r, to)| whole(r) && to.is_none_or(|e| on(&e.0) && ship::is_helm(e.1)));
    }
}

/// What stands round a ship on its pad.
#[derive(Clone, Default)]
struct Look {
    chests: Vec<Block>,
    loaders: Vec<Block>,
    unloaders: Vec<Block>,
    fuel: Vec<Block>,
    tanks: Vec<(PileKey, f64)>,
    /// What it burns on its way and keeps aboard (`ship::Far`).
    keeps: Option<u16>,
}

/// A ship that stands, with its run.
#[derive(Default)]
pub(super) struct Stand {
    pub(super) run: Run,
    look: Option<Look>,
    /// Seconds until the next look, and until it tries again to leave.
    again: u32,
    tries: u32,
    /// Emptied here; and the seconds since something was loaded.
    emptied: bool,
    quiet: u32,
    /// What its tanks held a second ago, kg, and the seconds since that rose: a fuel loader may be stuck itself.
    has: f64,
    dry: u32,
    /// What it does or waits for, whether that is trouble, for how many seconds, and whether that was told.
    pub(super) says: String,
    trouble: u32,
    told: bool,
}

pub(super) type Stands = BTreeMap<PileKey, Stand>;

/// Why it does not leave yet: it is at work, or something is wrong.
enum Waits {
    Busy(&'static str),
    Trouble(String),
}

impl Run {
    /// The other end than the one at `at`; None: it is at neither.
    fn other(&self, at: Block) -> Option<Spot> {
        self.ends.iter().position(|e| e.0 == at).and_then(|k| self.ends.get(1 - k)).copied()
    }
}

/// The chests beside a pad by what they do: none, `ship::cargo_loader`'s two, or the fuel loader.
fn beside(m: u16) -> Option<u8> {
    ship::cargo_loader(m).map(|fills| fills as u8).or(ship::is_loader(m).then_some(2))
}

impl Server {
    /// The ship round the cockpit at `at` is gathered: its run, which goes along with it. Left by hand from a launch pad, that pad is an end of it.
    pub(super) fn takes_run(&mut self, at: Block) -> Run {
        let mut run = self.runs.remove(&key(at)).map_or_else(Run::default, |s| s.run);
        let m = self.world.block(at);
        if run.on || !ship::is_helm(m) || self.pad_of(at).is_none() {
            return run;
        }
        // (put down a little aside on the same pad, that is the same end)
        let same = |e: &Spot| e.0.body == at.body && self.world.block_centre(e.0).distance(self.world.block_centre(at)) < APART;
        run.ends.retain(|e| !same(e));
        run.ends.push((at, m));
        let n = run.ends.len();
        run.ends.drain(..n.saturating_sub(2));
        run
    }

    /// A cell of the launch pad under the cockpit at `at`.
    fn pad_of(&self, at: Block) -> Option<Block> {
        self.pad_under(at, IVec3::ZERO).or_else(|| self.pad_under(at, IVec3::X))
    }

    /// Ship `s` stands as blocks again, its cockpit at `at`.
    pub(super) fn keeps_run(&mut self, s: &Ship, at: Block) {
        let mut run = s.run.clone();
        if run.ends.is_empty() {
            return;
        }
        let mut stand = Stand::default();
        if run.on && run.other(at).is_none() {
            run.on = false;
            let line = "It is not on its pad. Fly it there and switch it on again";
            let name = &self.world.rows[at.body as usize].name;
            self.clients.iter().for_each(|c| c.tell(Notice::new(Tone::Care, "cargo", format!("Cargo run off: {name}"), line)));
        } else if let Some(no) = s.goes.filter(|_| !s.flew).and_then(|_| s.launch.no()) {
            // (it never left: what its checklist said)
            (stand.says, stand.trouble, stand.tries) = (no, 1, LOOK_S);
            stand.emptied = true;
        }
        stand.run = run;
        self.runs.insert(key(at), stand);
    }

    /// The pilot, client `i`, of ship `k` on its pad switches its cargo run on or off.
    pub(super) fn switch_run(&mut self, i: usize, k: usize) {
        let s = &mut self.ships[k];
        let tell = |c: &Client, tone, title: &str, line: &str| c.tell(Notice::new(tone, "cargo", title, line));
        let c = &self.clients[i];
        if s.craft.orbit {
            return tell(c, Tone::Care, "Too big for a cargo run", "It never lands");
        }
        if s.run.on {
            s.run.on = false;
            return tell(c, Tone::Info, "Cargo run off", "It stays here until you fly it");
        }
        if s.run.ends.len() < 2 {
            return tell(c, Tone::Care, "No cargo run yet", "First fly it from one launch pad to another");
        }
        s.run.on = true;
        tell(c, Tone::Good, "Cargo run on", "Get out: it leaves by itself once it is loaded");
    }

    /// The checklist's line of the run of ship `s`, standing with its cockpit on body `here`; what the key at the helm does about it.
    pub(super) fn run_check(&self, s: &Ship) -> Option<engine::liftoff::Check> {
        // (gathered here, this pad is the last of its ends, unless it is on)
        let there = s.run.ends.first().filter(|_| s.run.ends.len() == 2 && !s.craft.orbit)?;
        let say = if s.run.on { "stop the cargo run".into() } else { format!("cargo run to {}", self.pad_name(there.0, s.run.ends[1].0)) };
        Some(engine::liftoff::Check::new(engine::liftoff::CARGO, engine::liftoff::Go::Go, say))
    }

    /// How the pad at `there` is called seen from `here`.
    fn pad_name(&self, there: Block, here: Block) -> String {
        if there.body == here.body { "the other pad".into() } else { self.world.rows[there.body as usize].name.clone() }
    }

    /// Where the body of ship `s` is, and how it is turned, when it stands at `spot`.
    pub(super) fn stands_at(&self, s: &Ship, body: &Rigid, spot: Spot) -> (DVec3, DQuat) {
        let (rot, flip) = cell_turn(&self.world, spot.0);
        let nose = looks(spot.1, flip).as_dvec3();
        let rot = rot * DQuat::from_rotation_z(nose.y.atan2(nose.x) - s.nose.y.atan2(s.nose.x));
        let helm = body.rot.inverse() * (body.to_world(s.helm.as_dvec3() + 0.5) - body.pos);
        (self.world.block_centre(spot.0) - rot * helm, rot)
    }

    /// The place on body `near` that ship `s`, landing, is to come down on.
    pub(super) fn comes_down(&self, s: &Ship, body: &Rigid, near: usize) -> Option<(DVec3, DQuat)> {
        s.goes.filter(|g| g.0.body as usize == near && s.landing).map(|g| self.stands_at(s, body, g))
    }

    /// `comes_down`, for one that has come to rest right by it.
    pub(super) fn rests_by(&self, s: &Ship, body: &Rigid) -> Option<(DVec3, DQuat)> {
        s.goes.map(|g| self.stands_at(s, body, g)).filter(|p| p.0.distance(body.pos) < NEAR)
    }

    /// Once a second each ship that stands on its run: emptied, loaded, and off once it can go.
    pub(super) fn cargo_runs(&mut self, changed: &mut Vec<(Block, u16)>) {
        let hz = TICK_HZ as u64;
        // (each on a tick of its own)
        let due: Vec<PileKey> = self.runs.iter().enumerate().filter(|(n, (k, s))| s.run.on && (self.tick + *n as u64).is_multiple_of(hz) && self.world.loaded(k.0 as usize)).map(|(_, (k, _))| *k).collect();
        for k in due {
            let Some(mut s) = self.runs.remove(&k) else { continue };
            let at = unkey(k);
            let waits = self.run_step(at, &mut s);
            let waits = match waits {
                Some(w) => w,
                None if s.tries > 0 => {
                    s.tries -= 1;
                    self.runs.insert(k, s);
                    continue;
                }
                None => {
                    let to = s.run.other(at);
                    // (`gather` takes the run along)
                    self.runs.insert(k, s);
                    match to.ok_or_else(|| "It is not on its pad".to_string()).and_then(|to| self.sets_out(at, to, changed)) {
                        Ok(()) => continue,
                        Err(why) => {
                            let Some(back) = self.runs.remove(&k) else { continue };
                            s = back;
                            s.tries = LOOK_S;
                            Waits::Trouble(why)
                        }
                    }
                }
            };
            self.run_says(at, &mut s, waits);
            self.runs.insert(k, s);
        }
    }

    /// What `s` at `at` waits for now, kept for the loaders' windows; trouble is told once, a while after it began.
    fn run_says(&self, at: Block, s: &mut Stand, waits: Waits) {
        let (says, bad) = match waits {
            Waits::Busy(w) => (w.to_string(), false),
            Waits::Trouble(w) => (w, true),
        };
        if !bad {
            (s.trouble, s.told) = (0, false);
        } else if s.says != says {
            (s.trouble, s.told) = (1, false);
        } else {
            s.trouble += 1 + if s.tries == LOOK_S { LOOK_S } else { 0 };
        }
        s.says = says;
        if s.trouble >= TELL_S && !s.told {
            s.told = true;
            let title = format!("Cargo ship waits on {}", self.world.rows[at.body as usize].name);
            self.clients.iter().for_each(|c| c.tell(Notice::new(Tone::Care, "cargo", title.as_str(), s.says.as_str())));
        }
    }

    /// What stands round the ship at `at`.
    fn look_round(&self, at: Block, to: Option<Spot>) -> Result<Look, String> {
        let Some(pad) = self.pad_of(at) else { return Err("No launch pad under the ship".into()) };
        let cells: Vec<Block> = self.hull(at)?.iter().map(|o| Block { pos: at.pos + *o, ..at }).collect();
        let mut l = Look::default();
        let blocks: Vec<u16> = cells.iter().map(|b| self.world.block(*b)).collect();
        for (b, m) in cells.iter().zip(&blocks) {
            if engine::belt::stores(*m) {
                l.chests.push(*b);
            }
            if let Some(p) = ship::SHIPS.of(*m).filter(|p| p.fuel > 0.0) {
                l.tanks.push((key(*b), p.fuel));
            }
        }
        for (b, what) in self.edge_of(pad) {
            match what {
                0 => l.unloaders.push(b),
                1 => l.loaders.push(b),
                _ => l.fuel.push(b),
            }
        }
        let row = |b: u16| self.world.rows[b as usize].name.as_str();
        l.keeps = to.and_then(|t| ship::far(kind_of(&blocks), row(at.body), row(t.0.body))).and_then(|f| ITEMS.named(&f.item));
        Ok(l)
    }

    /// The loaders of every kind against the edge of the launch pad `pad` is a cell of: level with it, or one higher, on the ground beside it.
    fn edge_of(&self, pad: Block) -> Vec<(Block, u8)> {
        let over = self.pad_from(pad);
        let mut out = BTreeMap::new();
        for (x, y) in &over {
            let cell = Block { pos: IVec3::new(*x, *y, pad.pos.z), ..pad };
            for s in SIDES.iter().filter(|s| s.z == 0 && !over.contains(&(x + s.x, y + s.y))) {
                let up = [0, 1].map(|z| step(&self.world, cell, *s + IVec3::Z * z));
                out.extend(up.into_iter().flatten().filter_map(|b| beside(self.world.block(b)).map(|w| (key(b), (b, w)))));
            }
        }
        out.into_values().collect()
    }

    /// Whether anyone is inside the ship `steps` round `at`: it does not take along who only came to look.
    fn inside(&self, at: Block, steps: &[IVec3]) -> bool {
        let (lo, hi) = steps.iter().fold((IVec3::MAX, IVec3::MIN), |(lo, hi), o| (lo.min(*o), hi.max(*o)));
        self.clients.iter().filter(|c| !c.spectator && c.vitals.dead.is_none()).any(|c| {
            let b = self.world.block_at(c.phys.pos + phys::up(&self.world, c.phys.pos) * 0.5);
            let o = b.pos - at.pos;
            (b.body, b.face) == (at.body, at.face) && o.cmpge(lo).all() && o.cmple(hi + IVec3::Z).all()
        })
    }

    /// The stacks in `from` that may go, but for `keeps`, into `to`: at most `most` of them. How many went, and whether any is left.
    fn shift(&mut self, from: &[Block], to: &[Block], keeps: Option<u16>, most: usize) -> (usize, bool) {
        let mut went = 0;
        for f in from {
            for k in self.may_leave(*f) {
                let Some(s) = self.chests.get(&key(*f)).and_then(|v| v[k]).filter(|s| Some(s.item) != keeps && !engine::signs::is_text(s)) else { continue };
                if went >= most {
                    return (went, true);
                }
                let mut left = s.n;
                for t in to {
                    if left > 0 {
                        left = self.fill(*t, Stack { n: left, ..s });
                    }
                }
                if left == s.n {
                    continue;
                }
                went += 1;
                if let Some(v) = self.chests.get_mut(&key(*f)) {
                    v[k] = (left > 0).then_some(Stack { n: left, ..s });
                }
            }
        }
        let any = from.iter().any(|f| self.chests.get(&key(*f)).is_some_and(|v| v.iter().flatten().any(|s| Some(s.item) != keeps && !engine::signs::is_text(s))));
        (went, any)
    }

    /// A second of the ship at `at`; None: it is ready to go.
    fn run_step(&mut self, at: Block, s: &mut Stand) -> Option<Waits> {
        s.again = s.again.saturating_sub(1);
        if s.again == 0 || s.look.is_none() {
            s.again = LOOK_S;
            match self.look_round(at, s.run.other(at)) {
                Ok(l) => s.look = Some(l),
                Err(why) => {
                    s.look = None;
                    return Some(Waits::Trouble(why));
                }
            }
        }
        let l = s.look.as_ref()?;
        if l.loaders.is_empty() && l.unloaders.is_empty() {
            return Some(Waits::Trouble("Put a cargo loader or unloader beside its pad".into()));
        }
        if l.chests.is_empty() {
            return Some(Waits::Trouble("There is no chest aboard for its cargo".into()));
        }
        if !s.emptied && !l.unloaders.is_empty() {
            let (went, any) = self.shift(&l.chests, &l.unloaders, l.keeps, STACKS * l.unloaders.len());
            if went > 0 {
                return Some(Waits::Busy("Unloading"));
            }
            if any {
                return Some(Waits::Trouble("The cargo unloader is full".into()));
            }
        }
        s.emptied = true;
        if !l.loaders.is_empty() {
            let (went, any) = self.shift(&l.loaders, &l.chests, None, STACKS * l.loaders.len());
            s.quiet = if went > 0 { 0 } else { s.quiet + 1 };
            if went > 0 {
                return Some(Waits::Busy("Loading"));
            }
            // (something is left that has no room: it is full)
            if !any && s.quiet < QUIET_S {
                return Some(Waits::Busy("Waiting for more cargo"));
            }
            if !any && l.chests.iter().all(|c| self.chests.get(&key(*c)).is_none_or(|v| v.iter().flatten().all(|s| Some(s.item) == l.keeps))) {
                return Some(Waits::Busy("Waiting for cargo"));
            }
        }
        let (has, whole) = crate::ships::level(&self.tanks, &l.tanks);
        s.dry = if has > s.has { 0 } else { s.dry + 1 };
        s.has = has;
        if has < whole - 1.0 && s.dry < DRY_S && l.fuel.iter().any(|f| self.chests.get(&key(*f)).is_some_and(|v| v.iter().any(crate::loader::fuel_in))) {
            return Some(Waits::Busy("Filling the tanks"));
        }
        None
    }

    /// The ship at `at` off to `to` with nobody aboard, or why it stays.
    fn sets_out(&mut self, at: Block, to: Spot, changed: &mut Vec<(Block, u16)>) -> Result<(), String> {
        let steps = self.hull(at)?;
        if self.inside(at, &steps) {
            return Err("Someone is still inside the ship".into());
        }
        // (all is asked of a picture of it first: nothing is taken out of the ground for a ship that stays)
        let cell = |o: &IVec3| Block { pos: at.pos + *o, ..at };
        let blocks: Vec<u16> = steps.iter().map(|o| self.world.block(cell(o))).collect();
        let (craft, _) = fitted(&blocks)?;
        let (rot, flip) = cell_turn(&self.world, at);
        let (dims, local) = crate::ships::boxed(&steps, flip);
        let mut cells = vec![AIR; (dims.x * dims.y * dims.z) as usize];
        for (o, m) in steps.iter().zip(&blocks) {
            let c = local(*o);
            cells[((c.z * dims.y + c.y) * dims.x + c.x) as usize] = *m;
        }
        let mut body = Rigid::new(0, dims, cells, DVec3::ZERO, rot);
        let helm = local(IVec3::ZERO);
        body.pos = self.world.block_centre(at) - body.to_world(helm.as_dvec3() + 0.5);
        let fuel = steps.iter().filter_map(|o| self.tanks.get(&key(cell(o)))).sum::<f64>().min(craft.tank);
        let nose = looks(self.world.block(at), flip).as_dvec3();
        let mut ghost = Ship::new(&body, craft, fuel, helm, nose, flip);
        ghost.chests = steps.iter().filter_map(|o| self.chests.get(&key(cell(o))).map(|s| (local(*o), s.clone()))).collect();
        self.may_come_down(&ghost, &body, to, at)?;
        let there = to.0.body as usize;
        let dir = (self.stands_at(&ghost, &body, to).0 - self.world.bodies[there].centre).normalize();
        let say = |n: Not| format!("{}. {}", n.short, n.say);
        let plan = self.to_body(&ghost, &body, there, Some(dir), false).map_err(say)?;
        if plan.to != Some(to.0.body) {
            return Err("Too little fuel. Fill its tanks".into());
        }
        // (one that could not come back would wait there for ever, unless it is filled there)
        let back = if there == at.body as usize {
            // (what the way there leaves, as `to_body` reckons it for another world)
            let (mass, ve) = (craft.dry + fuel, craft.thrust / craft.flow);
            let need = self.cost(&ghost.craft, mass, body.pos, there) + self.throw_cost(there, body.pos, dir) * crate::ships::SPARE;
            ghost.flight.fuel = (mass * (-need / 1.2 / ve).exp() - craft.dry).max(0.0);
            self.to_body(&ghost, &body, there, Some(dir), false).is_ok_and(|p| p.to == plan.to)
        } else {
            plan.back
        };
        if !back && !self.pad_of(to.0).is_some_and(|p| self.edge_of(p).iter().any(|e| e.1 == 2)) {
            return Err("Too little fuel for both ways. Put a fuel loader there".into());
        }
        let (k, _) = self.gather(None, at, changed).map_err(|e| e.why)?;
        let s = &mut self.ships[k];
        (s.to, s.aim, s.goes) = (plan.to, Some((to.0.body, dir)), Some(to));
        Ok(())
    }

    /// Whether ship `s` can come down at `to`: its pad is there, and nothing stands on it or is on its way to it.
    fn may_come_down(&mut self, s: &Ship, body: &Rigid, to: Spot, from: Block) -> Result<(), String> {
        let name = self.pad_name(to.0, from);
        if !self.world.loaded(to.0.body as usize) {
            self.want_body(to.0.body as usize);
            return Err(format!("Looking at the ground of {name}"));
        }
        if self.pad_of(to.0).is_none() {
            return Err(format!("Its launch pad is gone: {name}"));
        }
        let (pos, rot) = self.stands_at(s, body, to);
        let r = body.reach();
        let taken = self.ships.iter().any(|o| {
            let here = self.world.rigid.get(o.body).is_some_and(|b| b.pos.distance(pos) < r + b.reach());
            here || o.goes.is_some_and(|g| g.0.body == to.0.body && self.world.block_centre(g.0).distance(pos) < 2.0 * r)
        });
        if taken {
            return Err(format!("Another ship is on its pad: {name}"));
        }
        let mut there = body.clone();
        (there.pos, there.rot) = (pos, rot);
        let d = there.dims;
        let full = (0..there.cells.len() as i32).filter(|j| there.cells[*j as usize] != AIR).any(|j| {
            let c = IVec3::new(j % d.x, j / d.x % d.y, j / (d.x * d.y));
            let m = self.world.block(self.world.block_at(there.to_world(c.as_dvec3() + 0.5)));
            BLOCKS.get(m).is_some_and(|b| b.solid && b.fluff.is_none())
        });
        if full { Err(format!("Something stands on its pad: {name}")) } else { Ok(()) }
    }

    /// What the window of the cargo loader or unloader at `b` says (`doing`).
    pub(super) fn cargo_line(&self, b: Block) -> String {
        if self.pads_by(b).is_empty() {
            return "Needs a launch pad beside it: put it against the edge of one".into();
        }
        let by = |l: &Look| l.loaders.contains(&b) || l.unloaders.contains(&b);
        if let Some((k, s)) = self.runs.iter().find(|(_, s)| s.run.on && s.look.as_ref().is_some_and(by)) {
            let to = s.run.other(unkey(*k)).map_or(String::new(), |t| format!(" to {}", self.pad_name(t.0, b)));
            return format!("Ship{to}: {}", s.says);
        }
        // (its ship is away: the one with an end by this pad)
        let near = |e: &Spot| e.0.body == b.body && self.world.block_centre(e.0).distance(self.world.block_centre(b)) < 2.0 * ship::LONGEST as f64;
        match self.ships.iter().find(|s| s.run.on && s.run.ends.iter().any(near)) {
            Some(s) if s.goes.as_ref().is_some_and(near) => "Its ship is on its way here".into(),
            Some(_) => "Its ship is away".into(),
            None => "Waits for a ship on a cargo run: switch one on at its helm".into(),
        }
    }

    pub(super) fn runs_file(&self) -> RunsFile {
        RunsFile {
            standing: self.runs.iter().map(|(k, s)| (unkey(*k), s.run.clone())).collect(),
            flying: self.ships.iter().filter(|s| !s.run.ends.is_empty()).map(|s| (s.body, s.run.clone(), s.goes)).collect(),
        }
    }

    /// (After the ships and their landing places: one saved in its count keeps neither.)
    pub(super) fn load_runs(&mut self, f: &RunsFile) {
        self.runs = f.standing.iter().map(|(b, r)| (key(*b), Stand { run: r.clone(), ..Default::default() })).collect();
        for (id, run, goes) in &f.flying {
            let Some(k) = self.ships.iter().position(|s| s.body == *id) else { continue };
            (self.ships[k].run, self.ships[k].goes) = (run.clone(), *goes);
            let aim = goes.filter(|g| self.ships[k].to == Some(g.0.body)).and_then(|g| {
                let body = self.world.rigid.get(*id)?;
                Some((g.0.body, (self.stands_at(&self.ships[k], body, g).0 - self.world.bodies[g.0.body as usize].centre).normalize()))
            });
            self.ships[k].aim = self.ships[k].aim.or(aim);
        }
    }

    /// Whether ship `s` flies on a run with nobody aboard: its going is no news.
    pub(super) fn plies(&self, s: &Ship) -> bool {
        s.goes.is_some() && s.pilot.is_none() && s.dock == Dock::Away
    }
}
