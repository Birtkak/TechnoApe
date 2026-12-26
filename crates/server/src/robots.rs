//! Server: the flying robots ([draft], `engine::robots`). Every half second each network of stations is asked what its request chests lack and
//! which laid-out cells wait, and sends out the nearest free robot with the charge for the trip; between, a robot costs one comparison a tick:
//! it only does something when it arrives. Stations charge the robots they send out from a store of their own, filled by wire (`power`).
//! Nothing is made or lost: a robot in the air and what it carries count as held (`held_now`), and what finds no room is laid down.
use engine::notice::{Notice, Tone};
use super::*;
use engine::recipes::RECIPES;
use engine::robots::{self, Chest, Kind, Seen, Tool, BATTERY, BUILDS, CARRIES, HANDLE_S, J_PER_M, REACH_M, SPEED, STORE};

/// Ticks between hand-outs of work: two a second.
const EVERY: u64 = TICK_HZ as u64 / 2;
/// The most jobs a network hands out at once, and the most laid-out cells looked at, so a big plan takes no long tick.
const JOBS: usize = 64;
const LOOKS: usize = 1024;
/// The laid-out cells counted at once for what is missing (`Survey`), each time work is handed out.
const COUNTS: usize = 2048;
/// How far apart the cells of one builder's trip lie at most, m.
const TRIP_M: f64 = 12.0;
/// The most cells laid out or marked at once on the server, and the most drawn on all plans together: every client that joins is told the
/// first, the save holds both, and without an end one player could make either too big for them.
pub(super) const LAID: usize = 1 << 17;
pub(super) const DRAWN: usize = 1 << 19;

/// What a laid-out cell is to become: a block (`AIR`: taken away), and the recipe an assembler there makes.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Want {
    pub block: u16,
    pub choice: Option<String>,
}

/// What a plan item has drawn on it: cells from its first corner, that corner's way the player looked (`edit::look_turn`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Plan {
    pub cells: Vec<([i32; 3], Want)>,
    pub look: u8,
}

/// What a robot is flying to do.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
enum Job {
    /// To take `n` alike `like` out of the chest at `at`, for the request chest at `to`.
    Fetch { at: Block, to: Block, like: Stack, n: u16 },
    /// To put what it carries into the chest at `to`.
    Bring { to: Block },
    /// To take blocks to build these cells out of the chest at `at`.
    Gather { at: Block, like: Stack, cells: Vec<Block> },
    /// To build, or to take away, the first of these cells.
    Build { cells: Vec<Block> },
    Clear { cells: Vec<Block> },
    /// To a station, free for other work on the way.
    Home,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Robot {
    id: u32,
    kind: Kind,
    from: Block,
    to: Block,
    /// The tick its flight began (in a save: how many ago), and how many it takes.
    start: u64,
    ticks: u32,
    charge: f64,
    cargo: Vec<Stack>,
    job: Job,
}

/// The robots as a save holds them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Saved {
    pub stations: Vec<(Block, f64)>,
    pub robots: Vec<Robot>,
    pub plans: Vec<(Block, Want)>,
    pub drawn: Vec<(u64, Plan)>,
    pub next: u32,
}

impl Saved {
    /// Every stack in it, for a load that gives items new ids: false drops that one.
    pub fn stacks(&mut self, mut keep: impl FnMut(&mut Stack) -> bool) {
        for r in &mut self.robots {
            r.cargo.retain_mut(&mut keep);
            if let Job::Fetch { like, .. } | Job::Gather { like, .. } = &mut r.job {
                if !keep(like) {
                    r.job = Job::Home;
                }
            }
        }
    }
    /// Only what lies on a cell and names a block there is.
    pub fn check(&mut self, on: impl Fn(&Block) -> bool) {
        let known = |w: &Want| w.block == AIR || BLOCKS.get(w.block).is_some();
        self.stations.retain(|s| on(&s.0) && s.1.is_finite());
        self.plans.retain(|p| on(&p.0) && known(&p.1));
        self.drawn.iter_mut().for_each(|d| d.1.cells.retain(|c| known(&c.1)));
        // (a plan's turn is of four and its cells lie within a plan's side: both are reckoned with)
        self.drawn.retain(|d| d.0 != 0 && d.0 < u64::MAX);
        for (_, p) in &mut self.drawn {
            p.look %= 4;
            p.cells.retain(|c| c.0.iter().all(|o| o.unsigned_abs() < robots::PLAN_LONG as u32));
            p.cells.truncate(robots::YARD_CELLS);
        }
        self.robots.retain(|r| {
            let on = |b: &Block| b.body == r.to.body && on(b);
            let job = match &r.job {
                Job::Fetch { at, to, .. } => on(at) && on(to),
                Job::Bring { to } => on(to),
                Job::Gather { at, cells, .. } => on(at) && cells.iter().all(&on),
                Job::Build { cells } | Job::Clear { cells } => !cells.is_empty() && cells.iter().all(&on),
                Job::Home => true,
            };
            job && on(&r.from) && on(&r.to) && r.from.body == r.to.body && r.charge.is_finite()
        });
    }
}

/// Stations near enough to each other to be one, and the robot chests in reach of any of them, in key order.
#[derive(Default, Debug)]
pub(super) struct Net {
    stations: Vec<(Block, DVec3)>,
    pub(super) chests: Vec<(Block, DVec3, Chest)>,
}

impl Net {
    pub(super) fn reaches(&self, body: u16, p: DVec3) -> bool {
        self.stations.iter().any(|s| s.0.body == body && s.1.distance(p) <= REACH_M)
    }

    pub(super) fn stations(&self) -> impl Iterator<Item = Block> + '_ {
        self.stations.iter().map(|s| s.0)
    }
}

/// What a network can't finish its building without: so many of a block more than its chests have, or a builder robot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lack {
    pub item: u16,
    pub n: u32,
}

/// The count of what the laid-out cells take: each new one as it is laid out, and all of them by turns, some at a time, as the world round them changes.
#[derive(Default)]
struct Survey {
    fresh: Vec<PileKey>,
    /// Where the turn goes on; None: at the first.
    cursor: Option<PileKey>,
    /// Each cell counted: the station nearest to it, and what it takes (`AIR`: work, and no block).
    of: HashMap<PileKey, (PileKey, u16)>,
    /// How many cells by those two.
    cells: BTreeMap<(PileKey, u16), u32>,
}

impl Survey {
    /// Cell `k` counts as `to` from now on; None: not at all.
    fn set(&mut self, k: PileKey, to: Option<(PileKey, u16)>) {
        let was = match to {
            Some(to) => self.of.insert(k, to),
            None => self.of.remove(&k),
        };
        if let Some(to) = to {
            *self.cells.entry(to).or_default() += 1;
        }
        if let Some(n) = was.and_then(|w| self.cells.get_mut(&w)) {
            *n -= 1;
        }
    }
}

/// The robots the server keeps.
#[derive(Default)]
pub(super) struct Robots {
    survey: Survey,
    /// By station, one a network: the one nearest to most of what waits.
    lacks: BTreeMap<PileKey, Lack>,
    /// Every station and its store, J; every robot chest.
    stations: BTreeMap<PileKey, f64>,
    chests: BTreeSet<PileKey>,
    /// The robots in the air, by id.
    air: BTreeMap<u32, Robot>,
    next: u32,
    /// The cells laid out, and the plans drawn on items, by number.
    pub(super) plans: BTreeMap<PileKey, Want>,
    pub(super) drawn: BTreeMap<u64, Plan>,
    /// What goes with the cells laid out by blueprints (`blueprint`).
    pub(super) marks: crate::blueprint::Marks,
    /// Each player's first corner, and whether to clear.
    corner: BTreeMap<u32, (Block, Tool)>,
    /// The networks; None after an edit to a station or chest, or a body coming in (`loaded`).
    nets: Option<Vec<Net>>,
    loaded: usize,
    /// Where the look at the laid-out cells goes on.
    cursor: Option<PileKey>,
    /// Told at the end of the tick: robots that began a flight, that landed, and cells that changed.
    flew: Vec<u32>,
    gone: Vec<u32>,
    laid: Vec<PileKey>,
    /// What an impact took of what was put there, with what it was: its thousands of edits are told as one event, so not found among those.
    struck: Vec<(Block, u16)>,
    /// The cells robots emptied this tick: no loss to make good.
    pub(super) took: Vec<Block>,
}

#[cfg(test)]
impl Robot {
    pub fn cargo(&self) -> &[Stack] {
        &self.cargo
    }
}

#[cfg(test)]
impl Robots {
    pub fn drawn_as(&mut self, id: u64, p: Plan) {
        self.drawn.insert(id, p);
    }
}

impl Robots {
    /// The store of the station at `k`, full (a start's camp).
    pub fn fill_store(&mut self, k: PileKey) {
        self.stations.insert(k, STORE);
        self.nets = None;
    }

    /// The stations on body `body`.
    pub fn stations_on(&self, body: u16) -> impl Iterator<Item = Block> + '_ {
        self.stations.keys().filter(move |k| k.0 == body).map(|k| unkey(*k))
    }

    pub fn stations_none(&self) -> bool {
        self.stations.is_empty()
    }

    /// How many are in the air.
    pub fn flying(&self) -> usize {
        self.air.len()
    }

    /// Every robot in the air as the item it is, and what they carry.
    pub fn stacks(&self) -> impl Iterator<Item = Stack> + '_ {
        self.air.values().flat_map(|r| r.cargo.iter().copied().chain([Stack::new(robots::item_of(r.kind), 1)]))
    }

    /// Whether the station at `k` has room for a second's charge.
    pub fn wants_power(&self, k: PileKey, watts: f64) -> bool {
        self.stations.get(&k).is_some_and(|j| *j <= STORE - watts)
    }

    pub(super) fn unplan(&mut self, k: PileKey) {
        if self.plans.remove(&k).is_some() {
            self.survey.set(k, None);
            self.marks.freed(k);
            self.laid.push(k);
        }
    }
    /// Block `now` put at `k` by hand: what was laid out there is done.
    pub(super) fn filled(&mut self, k: PileKey, now: u16) {
        if self.plans.get(&k).is_some_and(|w| w.block == robots::planned(now)) {
            self.unplan(k);
        }
    }
    pub(super) fn plan(&mut self, k: PileKey, w: Want) {
        self.marks.over.remove(&k);
        self.marks.sets.remove(&k);
        self.plans.insert(k, w);
        self.survey.fresh.push(k);
        self.laid.push(k);
    }

    pub fn save(&self, tick: u64) -> Saved {
        Saved {
            stations: self.stations.iter().filter(|s| *s.1 > 0.0).map(|(k, j)| (unkey(*k), *j)).collect(),
            robots: self.air.values().map(|r| Robot { start: tick.saturating_sub(r.start), ..r.clone() }).collect(),
            plans: self.plans.iter().map(|(k, w)| (unkey(*k), w.clone())).collect(),
            drawn: self.drawn.iter().map(|(k, p)| (*k, p.clone())).collect(),
            next: self.next,
        }
    }

    fn seen(&self, r: &Robot, tick: u64) -> Seen {
        Seen { id: r.id, kind: r.kind, from: r.from, to: r.to, secs: r.ticks as f32 / TICK_HZ as f32, went: tick.saturating_sub(r.start) as f32 / TICK_HZ as f32, holds: r.cargo.first().map_or(0, |s| s.item) }
    }

    /// All of it, for a joining client; None where there is nothing.
    pub fn told(&self, tick: u64) -> Option<ToClient> {
        let seen: Vec<Seen> = self.air.values().map(|r| self.seen(r, tick)).collect();
        let plans: Vec<(Block, Option<u16>)> = self.plans.iter().map(|(k, w)| (unkey(*k), Some(w.block))).collect();
        (!seen.is_empty() || !plans.is_empty()).then_some(ToClient::Robots { seen, gone: Vec::new(), plans })
    }
}

/// What makes two stacks one thing to a robot (`Items::alike`), as a key.
type Thing = (u16, Option<u8>);
fn thing(s: &Stack) -> Thing {
    (s.item, ITEMS.held_fluid(*s).map(|h| h.0))
}

/// The robots of a network that could be sent now.
struct Free {
    /// At a station: its cell, its place, how many.
    docked: Vec<(Block, DVec3, u32)>,
    /// On their way home: id, where they are, the charge left.
    flying: Vec<(u32, DVec3, f64)>,
}

impl Free {
    fn none(&self) -> bool {
        self.flying.is_empty() && self.docked.iter().all(|d| d.2 == 0)
    }
}

/// So many of each item, the most first: "35 ship hull, 23 fuel tank and 2 other kinds".
pub(super) fn listed(need: BTreeMap<u16, u32>) -> String {
    few(need, 8)
}

/// The same, the `kinds` it takes most of by name: for a card, which has room for two.
pub(super) fn few(need: BTreeMap<u16, u32>, kinds: usize) -> String {
    let mut v: Vec<(u16, u32)> = need.into_iter().collect();
    v.sort_by_key(|n| std::cmp::Reverse(n.1));
    let more = v.len().saturating_sub(kinds);
    let said: Vec<String> = v.iter().take(kinds).map(|(item, n)| format!("{n} {}", ITEMS.name(*item))).collect();
    said.join(", ") + &if more > 0 { format!(" and {more} other kind{}", if more == 1 { "" } else { "s" }) } else { String::new() }
}

impl Robots {
    /// What the network of the station at `k` lacks to build what is laid out, if this station tells it.
    pub(super) fn lack(&self, k: PileKey) -> Option<Lack> {
        self.lacks.get(&k).copied()
    }

    /// The network the robot chest at `b` is in, of those `robot_nets` found.
    pub(super) fn net_of(&self, b: Block) -> Option<&Net> {
        self.nets.iter().flatten().find(|n| n.chests.iter().any(|c| c.0 == b))
    }

    /// The network of the station at `b`.
    pub(super) fn net_at(&self, b: Block) -> Option<&Net> {
        self.nets.iter().flatten().find(|n| n.stations.iter().any(|s| s.0 == b))
    }

    /// What the station at `b` has stored, J.
    pub(super) fn store(&self, b: Block) -> f64 {
        self.stations.get(&key(b)).copied().unwrap_or(0.0)
    }

    /// Where each robot in the air set out from.
    pub(super) fn set_out(&self) -> impl Iterator<Item = Block> + '_ {
        self.air.values().map(|r| r.from)
    }
}

impl Server {
    /// What the edits did: stations, robot chests and laid-out cells.
    pub(super) fn note_robots(&mut self, changed: &[(Block, u16)]) {
        for &(b, m) in changed {
            let k = key(b);
            let r = &mut self.bots;
            if robots::is_station(m) {
                if let std::collections::btree_map::Entry::Vacant(e) = r.stations.entry(k) {
                    e.insert(0.0);
                    r.nets = None;
                    r.survey = Survey::default();
                }
            } else if r.stations.remove(&k).is_some() {
                r.nets = None;
                (r.survey, r.lacks) = Default::default();
            }
            // (a kind swapped for another too)
            if if robots::chest(m).is_some() { r.chests.insert(k); true } else { r.chests.remove(&k) } {
                r.nets = None;
            }
            // built by hand, or taken away by hand: as it was laid out
            if r.plans.get(&k).is_some_and(|w| w.block == robots::planned(m)) {
                r.unplan(k);
            }
        }
    }

    /// The robots of a save, after its edits.
    pub(super) fn restore_robots(&mut self, s: &Saved, marks: &crate::blueprint::Saved) {
        let r = &mut self.bots;
        for (b, j) in &s.stations {
            if let Some(have) = r.stations.get_mut(&key(*b)) {
                *have = j.clamp(0.0, STORE);
            }
        }
        // (the ticks begin at 0 again: a flight goes on with the rest of its time)
        r.air = s.robots.iter().map(|b| (b.id, Robot { start: 0, ticks: (b.ticks as u64).saturating_sub(b.start) as u32, ..b.clone() })).collect();
        r.plans = s.plans.iter().map(|(b, w)| (key(*b), w.clone())).collect();
        r.drawn = s.drawn.iter().cloned().collect();
        r.marks.restore(marks);
        // (no robot sent out gets the number of one in the air)
        r.next = s.robots.iter().map(|b| b.id).fold(s.next, u32::max);
    }

    /// The middles of the stations of the network whose robots serve place `p` of body `body`; none: no station reaches it.
    pub(super) fn posts_over(&mut self, body: u16, p: DVec3) -> Vec<DVec3> {
        self.robot_nets();
        self.bots.nets.iter().flatten().find(|n| n.reaches(body, p)).map_or(Vec::new(), |n| n.stations.iter().map(|s| s.1).collect())
    }

    pub(super) fn robot_nets(&mut self) {
        let loaded = (0..self.world.bodies.len()).filter(|&i| self.world.loaded(i)).count();
        if self.bots.nets.is_some() && self.bots.loaded == loaded {
            return;
        }
        let here = |k: &PileKey| Some(unkey(*k)).filter(|b| self.world.loaded(b.body as usize)).map(|b| (b, self.world.block_centre(b)));
        let mut nets: Vec<Net> = Vec::new();
        for s in self.bots.stations.keys().filter_map(here) {
            let near = |n: &Net| n.stations.iter().any(|o| o.0.body == s.0.body && o.1.distance(s.1) <= 2.0 * REACH_M);
            // (it may join several into one)
            let (mine, rest): (Vec<Net>, Vec<Net>) = nets.into_iter().partition(near);
            let mut one = Net { stations: mine.into_iter().flat_map(|n| n.stations).chain([s]).collect(), chests: Vec::new() };
            one.stations.sort_unstable_by_key(|s| key(s.0));
            nets = rest;
            nets.push(one);
        }
        nets.sort_by_key(|n| key(n.stations[0].0));
        for (b, p) in self.bots.chests.iter().filter_map(here) {
            let Some(c) = robots::chest(self.world.block(b)) else { continue };
            if let Some(n) = nets.iter_mut().find(|n| n.reaches(b.body, p)) {
                n.chests.push((b, p, c));
            }
        }
        (self.bots.nets, self.bots.loaded) = (Some(nets), loaded);
    }

    /// The robots a tick on. Before the falls and the machines' notes, so what they build is an edit of this tick.
    pub(super) fn robots(&mut self, changed: &mut Vec<(Block, u16)>) {
        self.bots.took.clear();
        if self.bots.stations.is_empty() && self.bots.air.is_empty() {
            self.bots.survey.fresh.clear();
            return;
        }
        for (k, j) in self.bots.stations.iter_mut() {
            let share = self.elec.share(*k) as f64;
            if share > 0.0 {
                *j = (*j + share * station_watts() / TICK_HZ).min(STORE);
            }
        }
        let now = self.tick;
        let due: Vec<u32> = self.bots.air.values().filter(|r| now >= r.start + r.ticks as u64 && self.world.loaded(r.to.body as usize)).map(|r| r.id).collect();
        if !due.is_empty() || now.is_multiple_of(EVERY) {
            self.robot_nets();
        }
        for id in due {
            let r = self.bots.air.remove(&id).expect("it was there");
            self.arrive(r, changed);
        }
        if now.is_multiple_of(EVERY) {
            let nets = self.bots.nets.take().unwrap_or_default();
            self.hand_out(&nets);
            self.count_laid(&nets);
            self.bots.nets = Some(nets);
        }
    }

    /// Tells every client what the robots did this tick.
    pub(super) fn tell_robots(&mut self) {
        let r = &mut self.bots;
        if r.flew.is_empty() && r.gone.is_empty() && r.laid.is_empty() {
            return;
        }
        let (mut flew, gone, mut laid) = (std::mem::take(&mut r.flew), std::mem::take(&mut r.gone), std::mem::take(&mut r.laid));
        flew.sort_unstable();
        flew.dedup();
        laid.sort_unstable();
        laid.dedup();
        let seen: Vec<Seen> = flew.iter().filter_map(|id| r.air.get(id)).map(|b| r.seen(b, self.tick)).collect();
        let plans: Vec<(Block, Option<u16>)> = laid.iter().map(|k| (unkey(*k), r.plans.get(k).map(|w| w.block))).collect();
        for c in &self.clients {
            c.link.send(ToClient::Robots { seen: seen.clone(), gone: gone.clone(), plans: plans.clone() });
        }
    }

    /// Where a robot is now.
    fn robot_at(&self, r: &Robot) -> DVec3 {
        self.bots.seen(r, self.tick).at(&self.world, 0.0)
    }

    /// Robot `r` off to cell `to`, from where it is.
    fn robot_flies(&mut self, mut r: Robot, to: Block, job: Job) {
        r.from = if self.tick >= r.start + r.ticks as u64 { r.to } else { self.world.block_at(self.robot_at(&r)) };
        let far = self.world.block_centre(r.from).distance(self.world.block_centre(to));
        r.charge = (r.charge - far * J_PER_M).max(0.0);
        (r.to, r.start, r.job) = (to, self.tick, job);
        r.ticks = ((far / SPEED + HANDLE_S) * TICK_HZ).ceil() as u32;
        self.bots.flew.push(r.id);
        self.bots.air.insert(r.id, r);
    }

    /// The network cell `b` is in reach of.
    pub(super) fn net_of(&self, b: Block) -> Option<&Net> {
        let p = self.world.block_centre(b);
        self.bots.nets.as_ref()?.iter().find(|n| n.reaches(b.body, p))
    }

    /// Robot `r` with nothing to do: what it still carries to a storage chest with room, then to a station; with none left it comes down.
    fn homeward(&mut self, r: Robot) {
        let p = self.world.block_centre(r.to);
        let near = |a: &DVec3, b: &DVec3| a.distance(p).total_cmp(&b.distance(p));
        if let Some(s) = r.cargo.first().copied() {
            let to = self.net_of(r.to).and_then(|n| n.chests.iter().filter(|c| c.2 == Chest::Storage && self.takes_one(c.0, s)).min_by(|a, b| near(&a.1, &b.1)).map(|c| c.0));
            if let Some(to) = to {
                return self.robot_flies(r, to, Job::Bring { to });
            }
        }
        match self.station_for(&r) {
            Some(to) => self.robot_flies(r, to, Job::Home),
            None => self.come_down(r),
        }
    }

    /// The nearest station with room for robot `r`, of the network it is in reach of where there is one, or where all of that are full the nearest:
    /// it lies down beside it. None where there is none.
    fn station_for(&self, r: &Robot) -> Option<Block> {
        let (p, me) = (self.world.block_centre(r.to), Stack::new(robots::item_of(r.kind), 1));
        let mut all: Vec<(f64, Block)> = self.bots.nets.iter().flatten().flat_map(|n| n.stations.iter()).filter(|s| s.0.body == r.to.body).map(|s| (s.1.distance(p), s.0)).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let own = self.net_of(r.to);
        let near = |b: &Block| own.is_none_or(|n| n.stations.iter().any(|s| s.0 == *b));
        all.iter().find(|s| near(&s.1) && self.takes_one(s.1, me)).or(all.iter().find(|s| near(&s.1))).or(all.first()).map(|s| s.1)
    }

    /// Robot `r` lies down where it is, an item again, beside what it carried.
    fn come_down(&mut self, r: Robot) {
        let at = Block { pos: r.to.pos + glam::IVec3::Z, ..r.to };
        let mut all = r.cargo;
        all.push(Stack::new(robots::item_of(r.kind), 1));
        self.bots.gone.push(r.id);
        self.lay(at, all, (0, 0));
    }

    /// Up to `n` alike `like` out of the chest at `at` (never a request chest's asks), one slot's kind of it.
    pub(super) fn robot_takes(&mut self, at: Block, like: Stack, n: u16) -> Option<Stack> {
        let skip = robots::asks(self.world.block(at));
        let slots = self.chests.get_mut(&key(at))?;
        let mut got: Option<Stack> = None;
        for slot in slots.iter_mut().skip(skip) {
            let Some(s) = slot.as_mut().filter(|s| ITEMS.alike(**s, like) && got.is_none_or(|g| g.payload == s.payload)) else { continue };
            let k = s.n.min(n - got.map_or(0, |g| g.n));
            got = Some(Stack { n: got.map_or(0, |g| g.n) + k, ..*s });
            s.n -= k;
            if s.n == 0 {
                *slot = None;
            }
            if got.is_some_and(|g| g.n == n) {
                break;
            }
        }
        got.filter(|g| g.n > 0)
    }

    /// What robot `r` carries into the chest at `to`, as far as it fits.
    fn unload(&mut self, r: &mut Robot, to: Block) {
        for s in std::mem::take(&mut r.cargo) {
            let left = self.fill(to, s);
            if left > 0 {
                r.cargo.push(Stack { n: left, ..s });
            }
        }
    }

    /// Robot `r` is where it flew to: it does what it came for and flies on.
    fn arrive(&mut self, mut r: Robot, changed: &mut Vec<(Block, u16)>) {
        match std::mem::replace(&mut r.job, Job::Home) {
            Job::Fetch { at, to, like, n } => match self.robot_takes(at, like, n) {
                Some(s) => {
                    r.cargo.push(s);
                    self.robot_flies(r, to, Job::Bring { to });
                }
                None => self.homeward(r),
            },
            Job::Bring { to } => {
                self.unload(&mut r, to);
                self.homeward(r);
            }
            Job::Gather { at, like, mut cells } => match self.robot_takes(at, like, cells.len() as u16) {
                Some(s) => {
                    cells.truncate(s.n as usize);
                    r.cargo.push(s);
                    self.robot_flies(r, cells[0], Job::Build { cells });
                }
                None => self.homeward(r),
            },
            Job::Build { mut cells } => {
                let b = cells.remove(0);
                let want = self.bots.plans.get(&key(b)).cloned().filter(|w| w.block != AIR);
                // (over what stands there only where a blueprint said so: that comes along home)
                let over = self.bots.marks.over.contains(&key(b)) || self.world.block(b) == AIR;
                if let Some(w) = want.filter(|_| over) {
                    let item = robots::made_of(w.block);
                    let has = r.cargo.iter().position(|s| s.item == item && s.n > 0);
                    if let Some((k, got)) = has.and_then(|k| Some((k, self.build_at(b, w.block, false, changed)?))) {
                        r.cargo[k].n -= 1;
                        *self.item_made.entry(item).or_default() -= 1;
                        r.cargo.extend(got);
                        r.cargo.retain(|s| s.n > 0);
                        if let (Some(c), Some(true)) = (&w.choice, RECIPES.furnace(w.block).map(|d| d.assembles)) {
                            self.furnaces.entry(key(b)).or_default().choice = Some(RECIPES.choice_now(c.clone())).filter(|c| RECIPES.assembly.contains_key(c));
                        }
                    }
                }
                match cells.first().copied() {
                    Some(next) if r.cargo.iter().any(|s| self.bots.plans.get(&key(next)).is_some_and(|w| robots::made_of(w.block) == s.item)) => self.robot_flies(r, next, Job::Build { cells }),
                    _ => self.homeward(r),
                }
            }
            Job::Clear { mut cells } => {
                let b = cells.remove(0);
                if self.bots.plans.get(&key(b)).is_some_and(|w| w.block == AIR) {
                    r.cargo.extend(self.robot_clears(b, changed));
                }
                match cells.first().copied() {
                    Some(next) => self.robot_flies(r, next, Job::Clear { cells }),
                    None => self.homeward(r),
                }
            }
            Job::Home => {
                if !robots::is_station(self.world.block(r.to)) {
                    // (its station went while it flew)
                    if self.bots.nets.iter().flatten().all(|n| n.stations.iter().all(|s| s.0.body != r.to.body)) {
                        return self.come_down(r);
                    }
                    return self.homeward(r);
                }
                let (to, me) = (r.to, Stack::new(robots::item_of(r.kind), 1));
                self.unload(&mut r, to);
                // (it filled up while this one flew: on to one with room)
                if r.cargo.is_empty() && !self.takes_one(to, me) {
                    if let Some(next) = self.station_for(&r).filter(|s| *s != to && self.takes_one(*s, me)) {
                        return self.robot_flies(r, next, Job::Home);
                    }
                }
                // (no room for it anywhere: it lies beside its station)
                if self.fill(to, me) > 0 || !r.cargo.is_empty() && self.robot_takes(to, me, 1).is_some() {
                    return self.come_down(r);
                }
                if let Some(j) = self.bots.stations.get_mut(&key(to)) {
                    *j = (*j + r.charge).min(STORE);
                }
                self.bots.gone.push(r.id);
            }
        }
    }

    /// Whether block `m` can go down in cell `b` now, by the rules a player's place keeps (`Server::edit`).
    pub(super) fn can_set(&mut self, b: Block, m: u16) -> bool {
        let w = &self.world;
        let clear = |b: Block| self.clients.iter().any(|c| !c.spectator && phys::holds(w, &c.phys, b));
        let cells = edit::changes(w, &Shape::one(b), m, clear);
        if cells.is_empty() || engine::fall::hangs_unheld(w, b, m) || engine::lines::pole(m) && self.holds_anyone(&engine::lines::pole_pieces(w, b)) {
            return false;
        }
        if self.pipes_join_badly(&cells) {
            return false;
        }
        let w = &self.world;
        let clear = |b: Block| self.clients.iter().any(|c| !c.spectator && phys::holds(w, &c.phys, b));
        BLOCKS.get(m).is_none_or(|d| d.above.is_none()) || edit::other_half(w, b, m).is_some_and(|(o, _)| w.block(o) == AIR && !clear(o))
    }

    /// Block `m` put in cell `b`, whose plan is done.
    pub(super) fn robot_sets(&mut self, b: Block, m: u16, changed: &mut Vec<(Block, u16)>) {
        self.robot_puts(b, m, changed);
        self.bots.unplan(key(b));
    }

    pub(super) fn robot_puts(&mut self, b: Block, m: u16, changed: &mut Vec<(Block, u16)>) {
        let half = if m == AIR { edit::partner(&self.world, b, self.world.block(b)).map(|p| (p, AIR)) } else { edit::other_half(&self.world, b, m).filter(|_| BLOCKS.get(m).is_some_and(|d| d.above.is_some())) };
        for (c, m) in [(b, m)].into_iter().chain(half) {
            let was = self.world.block(c);
            self.world.set_block(c, m);
            changed.push((c, m));
            self.events.push(Event::Edit { at: c, was, now: m, by: None });
            if m == AIR {
                self.bots.took.push(c);
            }
        }
    }

    /// The block in cell `b` taken away: what a dig by the right tool would give.
    fn robot_clears(&mut self, b: Block, changed: &mut Vec<(Block, u16)>) -> Vec<Stack> {
        let old = self.world.block(b);
        if old == AIR {
            self.bots.unplan(key(b));
            return Vec::new();
        }
        let out = self.robot_gets(b, old);
        self.robot_sets(b, AIR, changed);
        out
    }

    /// What block `old`, about to go from cell `b`, gives: as a dig by the right tool.
    pub(super) fn robot_gets(&mut self, b: Block, old: u16) -> Vec<Stack> {
        let got = if let Some((item, n)) = edit::yields(old) {
            vec![item; n as usize]
        } else if crate::cooling::fab_part(old) {
            // (the fab gone pays its one, `Server::fabs`)
            Vec::new()
        } else {
            engine::farm::drops(old, cell_hash(b, self.tick0.wrapping_add(self.tick))).unwrap_or_else(|| vec![BLOCKS.get(old).and_then(|d| d.drops).unwrap_or(old)])
        };
        let mut out: Vec<Stack> = Vec::new();
        for item in got {
            *self.item_made.entry(item).or_default() += 1;
            match out.iter_mut().find(|s| s.item == item) {
                Some(s) => s.n += 1,
                None => out.push(Stack::new(item, 1)),
            }
        }
        out
    }

    /// Work given out to the free robots of each network.
    fn hand_out(&mut self, nets: &[Net]) {
        // what is on its way to each request chest, what is spoken for in each chest, and the cells someone flies to
        let (mut coming, mut spoken): (HashMap<(PileKey, Thing), u32>, HashMap<(PileKey, Thing), u32>) = Default::default();
        let mut claimed: std::collections::HashSet<PileKey> = Default::default();
        let mut free: Vec<[Free; 2]> = nets.iter().map(|_| [Kind::Cargo, Kind::Builder].map(|_| Free { docked: Vec::new(), flying: Vec::new() })).collect();
        for r in self.bots.air.values() {
            match &r.job {
                Job::Fetch { at, to, like, n } => {
                    *coming.entry((key(*to), thing(like))).or_default() += *n as u32;
                    *spoken.entry((key(*at), thing(like))).or_default() += *n as u32;
                }
                Job::Bring { to } => r.cargo.iter().for_each(|s| *coming.entry((key(*to), thing(s))).or_default() += s.n as u32),
                Job::Gather { at, like, cells } => {
                    *spoken.entry((key(*at), thing(like))).or_default() += cells.len() as u32;
                    claimed.extend(cells.iter().map(|c| key(*c)));
                }
                Job::Build { cells } | Job::Clear { cells } => claimed.extend(cells.iter().map(|c| key(*c))),
                Job::Home if r.cargo.is_empty() => {
                    if let Some(n) = nets.iter().position(|n| n.stations.iter().any(|s| s.0 == r.to)) {
                        free[n][r.kind as usize].flying.push((r.id, self.robot_at(r), r.charge));
                    }
                }
                Job::Home => {}
            }
        }
        for (n, free) in nets.iter().zip(&mut free) {
            for &(b, p) in &n.stations {
                let Some(slots) = self.chests.get(&key(b)) else { continue };
                for k in [Kind::Cargo, Kind::Builder] {
                    let count = slots.iter().flatten().filter(|s| robots::kind_of(s.item) == Some(k)).map(|s| s.n as u32).sum();
                    if count > 0 {
                        free[k as usize].docked.push((b, p, count));
                    }
                }
            }
        }
        self.carry_out(nets, &mut free, &coming, &mut spoken);
        self.build_out(nets, &mut free, &claimed, &mut spoken);
    }

    /// What the chests of `n` hold that robots may take, by thing, less what is spoken for.
    fn stock(&self, n: &Net, spoken: &HashMap<(PileKey, Thing), u32>) -> HashMap<Thing, Vec<(Block, DVec3, u32)>> {
        let mut all: HashMap<Thing, Vec<(Block, DVec3, u32)>> = HashMap::new();
        for &(b, p, _) in n.chests.iter().filter(|c| c.2 != Chest::Request) {
            for s in self.chests.get(&key(b)).into_iter().flatten().flatten() {
                let v = all.entry(thing(s)).or_default();
                match v.last_mut().filter(|l| l.0 == b) {
                    Some(l) => l.2 += s.n as u32,
                    None => v.push((b, p, s.n as u32)),
                }
            }
        }
        for (t, v) in &mut all {
            v.iter_mut().for_each(|c| c.2 = c.2.saturating_sub(spoken.get(&(key(c.0), *t)).copied().unwrap_or(0)));
            v.retain(|c| c.2 > 0);
        }
        all
    }

    /// Cargo robots sent for what the request chests lack.
    fn carry_out(&mut self, nets: &[Net], free: &mut [[Free; 2]], coming: &HashMap<(PileKey, Thing), u32>, spoken: &mut HashMap<(PileKey, Thing), u32>) {
        for (n, free) in nets.iter().zip(free) {
            let free = &mut free[Kind::Cargo as usize];
            if free.none() {
                continue;
            }
            let (mut stock, mut jobs) = (None, 0);
            // (another chest first each time, now up and now down the list: what is short reaches each, not the first alone)
            let mut asking: Vec<&(Block, DVec3, Chest)> = n.chests.iter().filter(|c| c.2 == Chest::Request).collect();
            let round = (self.tick / EVERY).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let first = (round >> 40) as usize % asking.len().max(1);
            asking.rotate_left(first);
            if round >> 39 & 1 == 1 {
                asking.reverse();
            }
            for &&(b, p, _) in &asking {
                for (like, mut lacks) in self.chest_lacks(b, coming) {
                    let stock = stock.get_or_insert_with(|| self.stock(n, spoken));
                    let Some(from) = stock.get_mut(&thing(&like)) else { continue };
                    while lacks > 0 && jobs < JOBS {
                        let Some(s) = from.iter_mut().filter(|s| s.2 > 0).min_by(|x, y| x.1.distance(p).total_cmp(&y.1.distance(p))) else { break };
                        let n = lacks.min(s.2).min(CARRIES as u32);
                        if !self.send(free, Kind::Cargo, s.0, s.1, s.1.distance(p), Job::Fetch { at: s.0, to: b, like, n: n as u16 }) {
                            break;
                        }
                        s.2 -= n;
                        *spoken.entry((key(s.0), thing(&like))).or_default() += n;
                        (lacks, jobs) = (lacks - n, jobs + 1);
                    }
                }
            }
        }
    }

    /// What the request chest at `b` still lacks of each thing its top row asks for, with what is on its way, as far as it has room.
    fn chest_lacks(&self, b: Block, coming: &HashMap<(PileKey, Thing), u32>) -> Vec<(Stack, u32)> {
        let Some(slots) = self.chests.get(&key(b)) else { return Vec::new() };
        let (asks, rest) = slots.split_at(robots::ASKS.min(slots.len()));
        let mut want: Vec<(Stack, u32)> = Vec::new();
        for a in asks.iter().flatten() {
            let n = a.n as u32 * ITEMS.stack(a.item) as u32;
            match want.iter_mut().find(|w| ITEMS.alike(w.0, *a)) {
                Some(w) => w.1 += n,
                None => want.push((*a, n)),
            }
        }
        // (all that comes takes the empty slots first: never more sent than fits)
        let mut empty = rest.iter().filter(|s| s.is_none()).count() as u32;
        for (like, n) in &mut want {
            let full = ITEMS.stack(like.item) as u32;
            let (mut have, mut open) = (0, 0);
            for s in rest.iter().flatten().filter(|s| ITEMS.alike(**s, *like)) {
                (have, open) = (have + s.n as u32, open + full.saturating_sub(s.n as u32));
            }
            let on_way = coming.get(&(key(b), thing(like))).copied().unwrap_or(0);
            *n = n.saturating_sub(have + on_way).min((open + empty * full).saturating_sub(on_way));
            empty = empty.saturating_sub((on_way + *n).saturating_sub(open).div_ceil(full));
        }
        want.retain(|w| w.1 > 0);
        want
    }

    /// The nearest free robot with the charge to get to `at` (place `p`), `on` m further and home, sent there; false when there is none.
    fn send(&mut self, free: &mut Free, kind: Kind, at: Block, p: DVec3, on: f64, job: Job) -> bool {
        let need = |from: DVec3| (from.distance(p) + on + 2.0 * REACH_M) * J_PER_M;
        let far = |a: DVec3| a.distance(p);
        let flying = (0..free.flying.len()).filter(|&k| free.flying[k].2 >= need(free.flying[k].1)).min_by(|&a, &b| far(free.flying[a].1).total_cmp(&far(free.flying[b].1)));
        let ready = |d: &(Block, DVec3, u32)| d.2 > 0 && need(d.1) <= BATTERY && self.bots.stations.get(&key(d.0)).is_some_and(|j| *j >= BATTERY);
        let docked = (0..free.docked.len()).filter(|&k| ready(&free.docked[k])).min_by(|&a, &b| far(free.docked[a].1).total_cmp(&far(free.docked[b].1)));
        // (one in the air before one at a station no nearer)
        if let Some(k) = flying.filter(|&k| docked.is_none_or(|d| far(free.flying[k].1) <= far(free.docked[d].1) + REACH_M)) {
            let (id, ..) = free.flying.swap_remove(k);
            let r = self.bots.air.remove(&id).expect("a robot on its way home");
            self.robot_flies(r, at, job);
            return true;
        }
        let Some(k) = docked else { return false };
        let (b, ..) = free.docked[k];
        if self.robot_takes(b, Stack::new(robots::item_of(kind), 1), 1).is_none() {
            free.docked[k].2 = 0;
            return false;
        }
        free.docked[k].2 -= 1;
        *self.bots.stations.get_mut(&key(b)).expect("a station") -= BATTERY;
        self.bots.next = self.bots.next.wrapping_add(1);
        let r = Robot { id: self.bots.next, kind, from: b, to: b, start: self.tick, ticks: 0, charge: BATTERY, cargo: Vec::new(), job: Job::Home };
        self.robot_flies(r, at, job);
        true
    }

    /// Builder robots sent to the laid-out cells that can be done now.
    fn build_out(&mut self, nets: &[Net], free: &mut [[Free; 2]], claimed: &std::collections::HashSet<PileKey>, spoken: &mut HashMap<(PileKey, Thing), u32>) {
        if self.bots.plans.is_empty() || free.iter().all(|f| f[Kind::Builder as usize].none()) {
            return;
        }
        // the next cells from where the last look stopped, round to the start
        let from = self.bots.cursor.unwrap_or((0, 0, i32::MIN, i32::MIN, i32::MIN));
        let keys: Vec<PileKey> = self.bots.plans.range(from..).chain(self.bots.plans.range(..from)).map(|p| *p.0).take(LOOKS).collect();
        self.bots.cursor = self.bots.plans.range((std::ops::Bound::Excluded(*keys.last().expect("some plan")), std::ops::Bound::Unbounded)).next().map(|p| *p.0);
        // per network: what to take away, and by the item what to build
        let mut clear: Vec<Vec<(Block, DVec3)>> = nets.iter().map(|_| Vec::new()).collect();
        let mut build: Vec<BTreeMap<u16, Vec<(Block, DVec3)>>> = nets.iter().map(|_| BTreeMap::new()).collect();
        for k in keys {
            let b = unkey(k);
            if claimed.contains(&k) || !self.world.loaded(b.body as usize) {
                continue;
            }
            let (now, want) = (self.world.block(b), self.bots.plans[&k].block);
            if robots::planned(now) == want {
                self.bots.unplan(k);
                continue;
            }
            let p = self.world.block_centre(b);
            let Some(n) = nets.iter().position(|n| n.reaches(b.body, p)) else { continue };
            if want == AIR {
                clear[n].push((b, p));
            } else if (now == AIR || self.bots.marks.over.contains(&k)) && self.can_swap(b, want) {
                build[n].entry(robots::made_of(want)).or_default().push((b, p));
            }
        }
        for (((n, free), clear), build) in nets.iter().zip(free).zip(clear).zip(build) {
            let free = &mut free[Kind::Builder as usize];
            let mut jobs = 0;
            let mut trips = |left: &mut Vec<(Block, DVec3)>, most: usize| -> Vec<(Block, DVec3)> {
                jobs += 1;
                if jobs > JOBS || left.is_empty() {
                    return Vec::new();
                }
                let first = left[0].1;
                let mut trip = Vec::new();
                left.retain(|c| {
                    let go = trip.len() < most && c.1.distance(first) <= TRIP_M;
                    if go {
                        trip.push(*c);
                    }
                    !go
                });
                trip
            };
            let mut left = clear;
            // (from the top down, so nothing is left hanging)
            left.sort_by_key(|c| std::cmp::Reverse(c.0.pos.z));
            loop {
                let t = trips(&mut left, BUILDS);
                if t.is_empty() || !self.send(free, Kind::Builder, t[0].0, t[0].1, TRIP_M * BUILDS as f64, Job::Clear { cells: t.iter().map(|c| c.0).collect() }) {
                    break;
                }
            }
            if build.is_empty() || free.none() {
                continue;
            }
            let mut stock = self.stock(n, spoken);
            for (item, mut left) in build {
                let like = Stack::new(item, 1);
                let Some(from) = stock.get_mut(&thing(&like)) else { continue };
                left.sort_by_key(|c| c.0.pos.z);
                while let Some(first) = left.first().map(|c| c.1) {
                    let Some(s) = from.iter_mut().filter(|s| s.2 > 0).min_by(|x, y| x.1.distance(first).total_cmp(&y.1.distance(first))) else { break };
                    let t = trips(&mut left, BUILDS.min(s.2 as usize));
                    if t.is_empty() || !self.send(free, Kind::Builder, s.0, s.1, s.1.distance(first) + TRIP_M * BUILDS as f64, Job::Gather { at: s.0, like, cells: t.iter().map(|c| c.0).collect() }) {
                        break;
                    }
                    s.2 -= t.len() as u32;
                    *spoken.entry((key(s.0), thing(&like))).or_default() += t.len() as u32;
                }
            }
        }
    }

    /// Cell `b` is about to be emptied by an impact: what somebody built there, on a world with a robot station, is a loss for `plan_losses`.
    pub(super) fn struck(&mut self, b: Block) {
        if let Some(m) = self.world.edit(b).filter(|m| *m != AIR && self.bots.stations_on(b.body).next().is_some()) {
            self.bots.struck.push((b, m));
        }
    }

    /// The next `COUNTS` laid-out cells counted by what they take, those just laid out first; then what each network lacks as its chests and robots are now.
    fn count_laid(&mut self, nets: &[Net]) {
        use std::ops::Bound::{Excluded, Unbounded};
        if self.bots.plans.is_empty() {
            (self.bots.survey, self.bots.lacks) = Default::default();
            return;
        }
        let mut s = std::mem::take(&mut self.bots.survey);
        let mut ks = s.fresh.split_off(s.fresh.len().saturating_sub(COUNTS));
        let turn = COUNTS - ks.len();
        let from = s.cursor.map_or(Unbounded, Excluded);
        ks.extend(self.bots.plans.range((from, Unbounded)).take(turn).map(|p| *p.0));
        if turn > 0 {
            s.cursor = ks.last().copied().filter(|_| ks.len() == COUNTS);
        }
        for k in ks {
            s.set(k, self.takes(nets, k));
        }
        s.cells.retain(|_, n| *n > 0);
        self.bots.lacks = nets.iter().filter_map(|n| self.lack_of(n, &s.cells)).collect();
        self.bots.survey = s;
    }

    /// The station nearest to laid-out cell `k` and what the cell takes; None: no station reaches it, it is done, or something stands in its way.
    fn takes(&self, nets: &[Net], k: PileKey) -> Option<(PileKey, u16)> {
        let (b, want) = (unkey(k), self.bots.plans.get(&k)?.block);
        if !self.world.loaded(b.body as usize) {
            return None;
        }
        let now = self.world.block(b);
        if robots::planned(now) == want || want != AIR && now != AIR && !self.bots.marks.over.contains(&k) {
            return None;
        }
        let p = self.world.block_centre(b);
        let near = nets.iter().flat_map(|n| &n.stations).filter(|s| s.0.body == b.body).map(|s| (s.1.distance(p), s.0)).filter(|s| s.0 <= REACH_M).min_by(|a, b| a.0.total_cmp(&b.0))?;
        // (one only turned gives back what it takes)
        let none = want == AIR || now != AIR && robots::made_of(now) == robots::made_of(want);
        Some((key(near.1), if none { AIR } else { robots::made_of(want) }))
    }

    /// What network `n` lacks for `cells` (`Survey::cells`), and the station that tells it.
    fn lack_of(&self, n: &Net, cells: &BTreeMap<(PileKey, u16), u32>) -> Option<(PileKey, Lack)> {
        let here = |k: PileKey| n.stations.iter().any(|s| key(s.0) == k);
        let mine: Vec<(PileKey, u16, u32)> = cells.iter().filter(|c| here(c.0 .0)).map(|(&(k, item), &n)| (k, item, n)).collect();
        if mine.is_empty() {
            return None;
        }
        // (the station with the most of the cells that `of` picks)
        let teller = |of: &dyn Fn(u16) -> bool| mine.iter().filter(|c| of(c.1)).max_by_key(|c| c.2).map(|c| c.0);
        let out = || self.bots.air.values().filter(|r| r.kind == Kind::Builder && n.reaches(r.to.body, self.world.block_centre(r.to)));
        let docked = n.stations.iter().filter_map(|s| self.chests.get(&key(s.0))).flatten().flatten().any(|s| robots::kind_of(s.item) == Some(Kind::Builder));
        if !docked && out().next().is_none() {
            return Some((teller(&|_| true)?, Lack { item: robots::item_of(Kind::Builder), n: 1 }));
        }
        let mut need: BTreeMap<u16, u32> = BTreeMap::new();
        mine.iter().filter(|c| c.1 != AIR).for_each(|c| *need.entry(c.1).or_default() += c.2);
        let chests = n.chests.iter().filter(|c| c.2 != Chest::Request).filter_map(|c| self.chests.get(&key(c.0))).flatten().flatten();
        for s in chests.chain(out().flat_map(|r| &r.cargo)) {
            if let Some(n) = need.get_mut(&s.item) {
                *n = n.saturating_sub(s.n as u32);
            }
        }
        let (&item, &n) = need.iter().filter(|n| *n.1 > 0).max_by_key(|n| n.1)?;
        Some((teller(&|i| i == item)?, Lack { item, n }))
    }

    /// What a fire, an impact or a melt took this tick from among what was built in reach of a station is laid out to be built again.
    pub(super) fn plan_losses(&mut self) {
        if self.bots.stations.is_empty() {
            return;
        }
        let mut lost = Vec::new();
        let struck = std::mem::take(&mut self.bots.struck);
        let told = self.events.iter().filter_map(|e| if let Event::Edit { at, was, now, by: None } = e { Some((at, was, now)) } else { None });
        for (at, was, now) in told.chain(struck.iter().map(|(b, m)| (b, m, &AIR))) {
            let made = |m: u16| robots::holds(m) && RECIPES.makes(robots::made_of(m));
            // (what hung on a wall someone took, and a lift's car on its way, are no losses)
            if made(*was) && !made(*now) && *now != *was && !BLOCKS.get(*was).is_some_and(|d| d.hangs || d.hung) && !crate::lifts::is_lift(*was) && !self.bots.took.contains(at) {
                lost.push((*at, robots::planned(*was)));
            }
        }
        // (none known since a station or a chest was put there or lost: the same impact may have taken one)
        if !lost.is_empty() {
            self.robot_nets();
        }
        for (b, block) in lost {
            if self.bots.plans.len() < LAID && self.world.block(b) != block && !self.bots.plans.contains_key(&key(b)) && self.net_of(b).is_some() {
                self.bots.plan(key(b), Want { block, choice: None });
            }
        }
    }

    /// Client i's place button with a plan in hand on the block at `at`; whether it holds one.
    pub(super) fn use_plan(&mut self, i: usize, at: Block) -> bool {
        let c = &self.clients[i];
        let k = c.hand as usize;
        let Some((held, tool)) = c.slots.get(k).copied().flatten().and_then(|s| Some((s, robots::tool(s)?))) else { return false };
        if c.vitals.dead.is_some() || c.spectator || self.world.block_centre(at).distance(c.phys.pos) > REACH {
            return true;
        }
        if self.clients[i].busy(self.tick, 4) {
            return true;
        }
        let c = &self.clients[i];
        let (id, look) = (c.player.id, edit::look_turn(&self.world, at, c.phys.fwd) as u8);
        let line = if tool == Tool::Lay {
            let (line, laid) = self.lay_plan(at, held.payload, look);
            // (what a builder without robots goes and gets)
            line + &if self.clients[i].creative { String::new() } else { self.still_needs(i, laid) }
        } else if tool == Tool::Draw && engine::ship::is_helm(self.world.block(at)) && self.bots.corner.get(&id).is_none_or(|c| c.1 != tool) {
            self.draw_ship(i, k, at, look)
        } else {
            match self.bots.corner.remove(&id).filter(|c| c.1 == tool && (c.0.body, c.0.face) == (at.body, at.face)) {
                None => {
                    self.bots.corner.insert(id, (at, tool));
                    "First corner set. Now the opposite corner.".to_string()
                }
                Some((from, _)) => {
                    let (lo, hi) = (from.pos.min(at.pos), from.pos.max(at.pos));
                    if (hi - lo).max_element() >= robots::PLAN_SIDE {
                        format!("Too big: at most {} blocks a side.", robots::PLAN_SIDE)
                    } else if tool == Tool::Clear {
                        self.lay_clear(at, lo, hi)
                    } else {
                        self.draw_plan(i, k, from, lo, hi, look)
                    }
                }
            }
        };
        self.clients[i].tell(Notice::told(Tone::Info, "robots", &line));
        true
    }

    /// The cells from `lo` to `hi` that someone built in, bottom up.
    fn built_in(&self, on: Block, lo: glam::IVec3, hi: glam::IVec3) -> Vec<(Block, u16)> {
        let mut v = Vec::new();
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let b = Block { pos: glam::IVec3::new(x, y, z), ..on };
                    v.extend(self.world.edit(b).filter(|m| *m != AIR).map(|m| (b, m)));
                }
            }
        }
        v
    }

    fn draw_plan(&mut self, i: usize, k: usize, from: Block, lo: glam::IVec3, hi: glam::IVec3, look: u8) -> String {
        self.draw_cells(i, k, from, self.built_in(from, lo, hi), look)
    }

    /// The whole ship the cockpit at `at` is of (ADR 0614), on the plan in client i's slot `k`; laid out, its cockpit stands over the block used.
    fn draw_ship(&mut self, i: usize, k: usize, at: Block, look: u8) -> String {
        let hull = match self.hull(at) {
            Ok(h) => h,
            Err(e) => return format!("Cockpit: {e}"),
        };
        let cell = |o: glam::IVec3| Block { pos: at.pos + o, ..at };
        let low = hull.iter().map(|o| o.z).min().unwrap_or(0);
        let mut built: Vec<_> = hull.iter().map(|o| (cell(*o), self.world.block(cell(*o)))).collect();
        built.sort_by_key(|c| c.0.pos.z);
        let mut need = BTreeMap::new();
        for (_, m) in built.iter().filter(|c| robots::holds(c.1)) {
            *need.entry(robots::made_of(robots::planned(*m))).or_insert(0u32) += 1;
        }
        let said = self.draw_cells(i, k, cell(glam::IVec3::Z * low), built, look);
        if !said.starts_with("Drawn") {
            return said;
        }
        format!("The ship is saved on the plan: {}. Use the plan on a launch pad.", listed(need))
    }

    /// What client i has not on them of the blocks `need`, in words.
    fn still_needs(&self, i: usize, mut need: BTreeMap<u16, u32>) -> String {
        for (item, n) in &mut need {
            *n = n.saturating_sub(items::count(&self.clients[i].slots, *item));
        }
        need.retain(|_, n| *n > 0);
        if need.is_empty() { String::new() } else { format!(" By hand you still need {}.", listed(need)) }
    }

    /// What is built in cells `built` drawn on the plan in client i's slot `k`, its first corner at `from`.
    fn draw_cells(&mut self, i: usize, k: usize, from: Block, built: Vec<(Block, u16)>, look: u8) -> String {
        let choice = |b: Block| self.furnaces.get(&key(b)).and_then(|f| f.choice.clone());
        let cells: Vec<_> = built.into_iter().filter(|c| robots::holds(c.1)).map(|(b, m)| ((b.pos - from.pos).to_array(), Want { block: robots::planned(m), choice: choice(b) })).collect();
        let n = cells.len();
        match self.draw_wants(i, k, cells, look, robots::PLAN_CELLS) {
            Ok(_) => format!("Drawn: {n} blocks. Use it on the ground to lay it out: the first corner goes on top of that block."),
            Err(why) => why,
        }
    }

    /// `cells`, at most `most`, drawn on the plan in client i's slot `k`: that plan's number, or why not.
    pub(super) fn draw_wants(&mut self, i: usize, k: usize, cells: Vec<([i32; 3], Want)>, look: u8, most: usize) -> Result<u64, String> {
        if cells.is_empty() {
            return Err("Nothing built between those corners.".into());
        }
        if cells.len() > most {
            return Err(format!("Too much for one plan: {} blocks, at most {}.", cells.len(), most));
        }
        let n = cells.len();
        let plan = Plan { cells, look };
        // (the same drawn again is the same plan)
        let same = self.bots.drawn.iter().find(|d| *d.1 == plan).map(|d| *d.0);
        if same.is_none() && !self.plan_room(n) {
            return Err("Every plan there is room for is drawn: burn or grind up some drawn plans first.".into());
        }
        let id = same.unwrap_or_else(|| self.bots.drawn.keys().next_back().map_or(1, |k| k + 1));
        let c = &mut self.clients[i];
        let Some(s) = c.slots[k] else { return Err(String::new()) };
        // one blank becomes a drawn one: in the hand, or in a free slot when there are more
        let new = robots::drawn(id);
        if s.n == 1 {
            c.slots[k] = Some(new);
        } else if items::give(&mut c.slots, new) == 0 {
            c.slots[k] = Some(Stack { n: s.n - 1, ..s });
        } else {
            return Err("No free slot for the drawn plan.".into());
        }
        c.inv_dirty = true;
        *self.item_made.entry(s.item).or_default() -= 1;
        *self.item_made.entry(new.item).or_default() += 1;
        self.bots.drawn.insert(id, plan);
        Ok(id)
    }

    /// Whether `n` more cells can be drawn; when not, the plans no item has any more are forgotten first.
    fn plan_room(&mut self, n: usize) -> bool {
        let full = |s: &Server| s.bots.drawn.values().map(|p| p.cells.len()).sum::<usize>() + n > DRAWN;
        if full(self) {
            let item = robots::drawn(1).item;
            let flown = self.space.kept.flights.iter().flat_map(|f| f.cargo.iter().copied());
            let held: std::collections::HashSet<u64> = self.stacks_held().chain(flown).filter(|s| s.item == item).map(|s| s.payload).collect();
            let cranes: std::collections::HashSet<u64> = self.bots.drawn.keys().copied().filter(|id| self.on_slip(*id)).collect();
            self.bots.drawn.retain(|id, _| held.contains(id) || cranes.contains(id));
        }
        !full(self)
    }

    /// Whether `n` more cells can be laid out or marked.
    pub(super) fn laid_room(&self, n: usize) -> Result<(), String> {
        let had = self.bots.plans.len();
        if had + n <= LAID { Ok(()) } else { Err(format!("Too much is laid out already: {had} blocks wait for robots, at most {LAID}.")) }
    }

    #[cfg(test)]
    pub(super) fn lay_out(&mut self, at: Block, id: u64, look: u8) -> String {
        self.lay_plan(at, id, look).0
    }

    /// Plan `id` laid out with its first corner on top of `at`, turned with the look; all of it laid out there already: taken back. What is told, and the
    /// items the cells laid out take.
    fn lay_plan(&mut self, at: Block, id: u64, look: u8) -> (String, BTreeMap<u16, u32>) {
        let none = BTreeMap::new();
        let Some(plan) = self.bots.drawn.get(&id).cloned() else { return ("Nothing is drawn on this plan.".into(), none) };
        let turn = (4 + look % 4 - plan.look % 4) % 4;
        let mut twins: HashMap<u16, u16> = HashMap::new();
        let (mut cells, mut taken) = (Vec::new(), 0);
        for (o, w) in plan.cells {
            let b = Block { pos: at.pos + glam::IVec3::Z + robots::turned_step(o.into(), turn), ..at };
            let block = *twins.entry(w.block).or_insert_with(|| robots::turned(w.block, turn));
            if !self.exists(b) || self.world.block(b) != AIR {
                taken += (!self.exists(b) || robots::planned(self.world.block(b)) != block) as usize;
                continue;
            }
            cells.push((key(b), Want { block, ..w }));
        }
        let in_the_way = if taken > 0 { format!(" {taken} left out: something stands there.") } else { String::new() };
        if cells.is_empty() {
            return (format!("Nothing to build here.{in_the_way}"), none);
        }
        if cells.iter().all(|(k, w)| self.bots.plans.get(k).is_some_and(|p| p.block == w.block)) {
            cells.iter().for_each(|c| self.bots.unplan(c.0));
            return (format!("Taken back: {} blocks.", cells.len()), none);
        }
        let n = cells.len();
        if let Err(why) = self.laid_room(n) {
            return (why, none);
        }
        let mut need = none;
        for (_, w) in &cells {
            *need.entry(robots::made_of(w.block)).or_insert(0) += 1;
        }
        self.robot_nets();
        let near = cells.iter().filter(|c| self.net_of(unkey(c.0)).is_some()).count();
        for (k, w) in cells {
            self.bots.plan(k, w);
        }
        let reach = if near < n { format!(" {} are out of reach of a robot station.", n - near) } else { String::new() };
        (format!("Laid out: {n} blocks.{in_the_way}{reach}"), need)
    }

    /// What is built from `lo` to `hi` marked to go, and what is laid out there taken back; all of it marked already: unmarked.
    pub(super) fn lay_clear(&mut self, on: Block, lo: glam::IVec3, hi: glam::IVec3) -> String {
        let inside = |k: &PileKey| (k.0, k.1) == (on.body, on.face) && (lo.x..=hi.x).contains(&k.2) && (lo.y..=hi.y).contains(&k.3) && (lo.z..=hi.z).contains(&k.4);
        let ghosts: Vec<PileKey> = self.bots.plans.iter().filter(|(k, w)| w.block != AIR && inside(k)).map(|p| *p.0).collect();
        ghosts.iter().for_each(|k| self.bots.unplan(*k));
        // (a two-block thing by its lower half; a cut piece is left: shortcut)
        let cells: Vec<PileKey> = self.built_in(on, lo, hi).into_iter().filter(|c| !engine::cut::is(c.1) && BLOCKS.get(c.1).is_some_and(|d| d.below.is_none())).map(|c| key(c.0)).collect();
        let back = if ghosts.is_empty() { String::new() } else { format!(" {} laid out are taken back.", ghosts.len()) };
        let marked = |s: &Server, k: &PileKey| s.bots.plans.get(k).is_some_and(|w| w.block == AIR);
        if !cells.is_empty() && cells.iter().all(|k| marked(self, k)) {
            cells.iter().for_each(|k| self.bots.unplan(*k));
            return format!("Left standing: {} blocks.{back}", cells.len());
        }
        if let Err(why) = self.laid_room(cells.len()) {
            return why;
        }
        for k in &cells {
            self.bots.plan(*k, Want { block: AIR, choice: None });
        }
        format!("To be taken away: {} blocks.{back}", cells.len())
    }

    /// `/robots`: how the networks stand; `/robots cancel`: nothing laid out any more.
    pub(super) fn robots_line(&mut self, arg: &str) -> String {
        if arg == "cancel" {
            let all: Vec<PileKey> = self.bots.plans.keys().copied().collect();
            all.iter().for_each(|k| self.bots.unplan(*k));
            return format!("taken back: {} laid-out blocks", all.len());
        }
        self.robot_nets();
        let nets = self.bots.nets.as_deref().unwrap_or_default();
        let kj: f64 = self.bots.stations.values().sum::<f64>() / 1000.0;
        let docked: u32 = self.bots.stations.keys().filter_map(|k| self.chests.get(k)).flatten().flatten().filter(|s| robots::kind_of(s.item).is_some()).map(|s| s.n as u32).sum();
        let chests: usize = nets.iter().map(|n| n.chests.len()).sum();
        format!("{} stations in {} networks ({kj:.0} kJ), {chests} robot chests, {docked} robots docked, {} flying, {} blocks laid out", self.bots.stations.len(), nets.len(), self.bots.air.len(), self.bots.plans.len())
    }
}

/// A station's draw by wire, W.
fn station_watts() -> f64 {
    static W: std::sync::LazyLock<f64> = std::sync::LazyLock::new(|| match engine::power::MACHINES.of(BLOCKS.id("robot station")).map(|m| m.kind) {
        Some(engine::power::Kind::Use { watts, .. }) => watts,
        _ => 0.0,
    });
    *W
}
