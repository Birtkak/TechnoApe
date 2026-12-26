//! Server: the factory overview (ADR 0592, `engine::factory`): what the machines make and use is counted as they work, a hash a thing made; the
//! machines are looked over, once a second a body, only while a player has the overview open there.
use super::*;
use engine::factory::{Count, Overview, Part, Parts, Stuck, Why, BUCKET_S, PARTS, ROWS, SLOW, SPOTS};
use engine::needs::{Maker, Need};
use engine::notice::{Notice, Tone};
use engine::output::POWER;
use engine::furnace::{Furnace, Stuck as Lacks, FUEL};
use engine::power::{Kind, MACHINES};
use engine::recipes::{Stands, RECIPES};

/// A machine that finished something this many seconds ago or less is at work though it stands now: a line's gaps are no trouble.
const LULL_S: u64 = 10;
/// How long a fire that ran dry is still waited for: a furnace a hand fed once is not a line that stopped.
const FED_S: u64 = 300;
/// Ticks at least between two answers to one player.
const ANSWER: u64 = 10;

/// How long after it last made or used an item a machine counts as one that does: as long as the count goes back.
const LATE_S: u64 = 300;

/// So many things made by all machines together is a moment told to everyone, and how it is said: few, and each ten times as far as the last.
const MOMENTS: [(u64, &str); 7] = [(1_000, "1 000"), (10_000, "10 000"), (100_000, "100 000"), (1_000_000, "1 million"), (10_000_000, "10 million"), (100_000_000, "100 million"), (1_000_000_000, "1 billion")];

/// The kind of machine that block `m` is, as the count has it.
pub(super) fn kind(m: u16) -> u16 {
    RECIPES.furnace(m).map(|d| d.block).unwrap_or_else(|| BLOCKS.get(m).map_or(m, |d| d.upright()))
}

/// What a machine made last, by kind of machine (another one may stand there now), and what it took for it ([draft], `causes`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Last {
    machine: u16,
    pub made: Vec<u16>,
    pub used: Vec<u16>,
    /// The fuel it burnt last; 0: none.
    pub fuel: u16,
}

impl Last {
    /// Its items as they are named now; false: nothing is left of it.
    pub fn check(&mut self, now: impl Fn(u16) -> Option<u16>) -> bool {
        for v in [&mut self.made, &mut self.used] {
            *v = v.iter().filter_map(|i| now(*i)).collect();
        }
        self.fuel = now(self.fuel).unwrap_or(0);
        !self.made.is_empty() || self.fuel != 0
    }
}

/// `Last` of each machine, as it is saved.
pub type LastFile = Vec<(PileKey, Last)>;

/// What the server keeps for the overview; of it what was made over time and what each machine made last is saved.
#[derive(Default)]
pub(super) struct Factory {
    count: Count,
    /// Each machine that made something in the last `FED_S`, and its last tick.
    done: HashMap<PileKey, u64>,
    /// By machine and item, the tick it last made and used it; 0: never.
    late: HashMap<(PileKey, u16), (u64, u64)>,
    /// (a machine taken away stays in it until the world is loaded again: a few words each)
    lasts: HashMap<PileKey, Last>,
    /// All ever made when the last bucket was full and somebody was there; None before the first, so a load tells nothing twice.
    all: Option<u64>,
}

impl Factory {
    /// The machine `m` at `at` made or used `moved` at tick `now`.
    pub fn note(&mut self, now: u64, at: PileKey, m: u16, moved: &[(u16, i64)]) {
        let kind = if moved.is_empty() { 0 } else { kind(m) };
        for &(item, n) in moved {
            self.count.add(at.0, kind, item, n);
            let t = self.late.entry((at, item)).or_default();
            *(if n > 0 { &mut t.0 } else { &mut t.1 }) = now;
        }
        if moved.iter().any(|m| m.1 > 0) {
            self.done.insert(at, now);
            self.keep_last(at, kind, moved);
        }
    }

    /// Keeps what was made and used in a step that made something; fuel burnt in it too (`burnt`, told before) is none of that.
    fn keep_last(&mut self, at: PileKey, machine: u16, moved: &[(u16, i64)]) {
        let fuel = self.lasts.get(&at).filter(|l| l.machine == machine).map_or(0, |l| l.fuel);
        let lit = fuel != 0 && moved.iter().any(|m| *m == (fuel, -1));
        let ash = RECIPES.fuels.iter().find(|x| lit && x.item == fuel).and_then(|x| x.leaves);
        let made = || moved.iter().filter(|m| m.1 > 0 && Some(m.0) != ash).map(|m| m.0);
        let used = || moved.iter().filter(|m| m.1 < 0 && m.0 != fuel).map(|m| m.0);
        if made().next().is_none() {
            return;
        }
        // (mostly the same again)
        if self.lasts.get(&at).is_none_or(|l| l.machine != machine || !l.made.iter().copied().eq(made()) || !l.used.iter().copied().eq(used())) {
            let l = Last { machine, made: made().collect(), used: used().collect(), fuel };
            self.lasts.insert(at, l);
        }
    }

    /// The machine `m` at `at` burnt `fuel`.
    pub fn burnt(&mut self, at: PileKey, m: u16, fuel: u16) {
        let machine = kind(m);
        let l = self.lasts.entry(at).or_default();
        if l.machine != machine {
            *l = Last { machine, ..Default::default() };
        }
        l.fuel = fuel;
    }

    /// What the machine `m` at `k` made last, if that one did.
    pub fn last(&self, k: PileKey, m: u16) -> Option<&Last> {
        self.lasts.get(&k).filter(|l| l.machine == kind(m))
    }

    /// What each machine made last, as it is saved: of those that `stands` says are there.
    pub fn last_file(&self, stands: impl Fn(PileKey, u16) -> bool) -> LastFile {
        let mut v: LastFile = self.lasts.iter().filter(|(k, l)| stands(**k, l.machine)).map(|(k, l)| (*k, l.clone())).collect();
        v.sort_unstable_by_key(|l| l.0);
        v
    }

    pub fn restore_last(&mut self, file: LastFile) {
        self.lasts = file.into_iter().collect();
    }

    pub fn output(&mut self) -> &mut engine::output::Output {
        &mut self.count.long
    }

    /// What each item came to: all made less all the machines used of it.
    pub fn kept(&self) -> BTreeMap<u16, i64> {
        self.count.kept()
    }

    /// What was made over time, as it is saved.
    pub fn output_file(&self) -> engine::output::Output {
        self.count.file()
    }

    #[cfg(test)]
    pub fn since_done(&self, now: u64, at: PileKey) -> Option<u64> {
        self.since(now, at)
    }

    fn since(&self, now: u64, at: PileKey) -> Option<u64> {
        self.done.get(&at).map(|t| now.saturating_sub(*t) / TICK_HZ as u64)
    }
}

/// How a machine does: at work, or not and why, with what it waits for or has no room for (0: none known).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Does {
    Works,
    Waits(Why, u16),
}

/// Whether machine `m` of a network can be on the list: one that makes, burns to make power, or works by wire. Not a belt: a line of a
/// thousand is no thousand machines, and one without power shows at the machines it feeds.
pub(super) fn counted(m: u16) -> bool {
    RECIPES.furnace(m).is_some_and(|d| !d.open) || matches!(MACHINES.of(m).map(|r| r.kind), Some(Kind::Use { .. })) && engine::belt::runs(m).is_none()
}

/// Whether block `m` is a machine a dust storm can jam: one that makes things by wire or shaft, or digs. Not what serves a player or keeps them alive, nor
/// a reactor, nor what carries: consoles, docks, air units, pumps, rails, belts, lifts.
pub(super) fn outdoors(m: u16) -> bool {
    RECIPES.furnace(m).is_some_and(|d| (d.powered || d.driven) && !d.generates && !luna::is_reactor(m)) || drills::mine_way(m).is_some() || diggers::is_digger(m) || luna::is_harvester(m) || oil::is_derrick(m)
}

/// The fire a hand feeds and lights that block `m` is, but a steel boiler's; None: anything else.
fn hand_fed(m: u16) -> Option<&'static engine::recipes::FurnaceDef> {
    RECIPES.furnace(m).filter(|d| !d.driven && !d.powered && !d.generates && d.suns <= 0.0 && !luna::is_reactor(m) && !engine::boiler::formed(d.block))
}

/// How hot fire `f` gets on fuel `item` alone, C, its bellows at `blast`.
fn heated(f: &Furnace, def: &engine::recipes::FurnaceDef, item: u16, blast: f32) -> f32 {
    let mut slots = f.slots.clone();
    slots[FUEL] = Some(engine::items::Stack::new(item, 1));
    Furnace { slots, ..Furnace::default() }.reaches(def, &RECIPES, blast)
}

impl Server {
    /// Client i opens the overview on a body, or the nearest, with the graph of an item; or closes it.
    pub(super) fn see_factory(&mut self, i: usize, open: bool, body: Option<u16>, item: Option<u16>) {
        let body = body.filter(|b| (*b as usize) < self.world.bodies.len());
        self.clients[i].factory = open.then_some((body, item.filter(|i| *i == POWER || ITEMS.known(*i))));
        if open && self.tick >= self.clients[i].factory_told + ANSWER {
            self.tell_factory(i, &mut HashMap::new());
        }
    }

    /// The count's next bucket when it is time, and every open overview told once a second. After `power`, whose shares it reads.
    pub(super) fn factory(&mut self) {
        let hz = TICK_HZ as u64;
        if self.tick.is_multiple_of(hz) {
            // (the watts of now for a second: as the items, it goes by its own seconds, not by a warp's)
            for (b, p) in &self.elec.bodies {
                self.factory.count.energy(*b, p.made as f64, p.used as f64);
            }
        }
        if self.tick.is_multiple_of(hz * BUCKET_S as u64) {
            // (what a save held is in it before the first turn. shortcut: a moment passed in the 5 s before a save is not told after its load)
            let was = self.factory.all.unwrap_or_else(|| self.factory.count.long.all());
            self.factory.count.turn();
            let all = self.factory.count.long.all();
            // (with nobody there it waits for the first who comes)
            self.factory.all = Some(if self.clients.is_empty() { was } else { all });
            if let Some((_, n)) = MOMENTS.iter().rev().find(|m| was < m.0 && m.0 <= all) {
                self.announce(Notice::new(Tone::Good, "made", format!("{n} things made and dug"), "See by which machines on the map: Factory"));
            }
            let now = self.tick;
            self.factory.done.retain(|_, t| now.saturating_sub(*t) <= FED_S * hz);
            self.factory.late.retain(|_, t| now.saturating_sub(t.0.max(t.1)) <= LATE_S * hz);
        }
        if self.tick.is_multiple_of(hz) {
            let mut seen = HashMap::new();
            for i in 0..self.clients.len() {
                self.tell_factory(i, &mut seen);
            }
        }
    }

    /// Client i's overview, if it is open, sent; `seen`: the bodies looked over already.
    fn tell_factory(&mut self, i: usize, seen: &mut HashMap<u16, Vec<(Block, Does)>>) {
        let c = &self.clients[i];
        let Some((body, item)) = c.factory else { return };
        let near = c.phys.pos;
        let body = body.unwrap_or_else(|| self.world.near(near) as u16);
        let all = seen.entry(body).or_insert_with(|| self.look_over(body));
        let mut o = Overview { body, machines: all.len() as u32, rates: self.factory.count.rows(body), asleep: !self.world.loaded(body as usize), ..Default::default() };
        o.graph = item.map(|i| self.factory.count.long.graph(body, i));
        let power = self.elec.bodies.get(&body);
        o.drawn = power.map_or(0.0, |p| p.used);
        o.grid = power.is_some_and(|p| p.made.max(p.wants).max(p.capacity) >= 1.0);
        o.power = (item == Some(POWER)).then(|| power.cloned().unwrap_or_default());
        let mut spots: Vec<(f64, (Block, Why))> = Vec::new();
        let (mut stuck, mut rows): (HashMap<(Why, u16, u16), (usize, f64)>, _) = (HashMap::new(), causes::Rows::default());
        for &(at, does) in all.iter() {
            let Does::Waits(why, item) = does else {
                o.working += 1;
                rows.works(at, self.world.block(at));
                continue;
            };
            let m = self.world.block(at);
            let machine = BLOCKS.get(m).map_or(m, |d| d.upright());
            let far = self.world.block_centre(at).distance(near);
            spots.push((far, (at, why)));
            let s = stuck.entry((why, item, if why.shared() { 0 } else { machine })).or_insert_with(|| {
                rows.rows.push(Stuck { machine, why, item, n: 0, at, holds: 0, held: false });
                (rows.rows.len() - 1, far)
            });
            let row = &mut rows.rows[s.0];
            row.n += 1;
            if row.machine != machine {
                row.machine = 0;
            }
            if far < s.1 {
                (row.at, s.1) = (at, far);
            }
            rows.stands(s.0, at, m);
        }
        o.stuck = self.causes(rows);
        o.stuck.truncate(ROWS);
        if spots.len() > SPOTS {
            spots.select_nth_unstable_by(SPOTS, |a, b| a.0.total_cmp(&b.0));
            spots.truncate(SPOTS);
        }
        o.spots = spots.into_iter().map(|s| s.1).collect();
        if let Some(item) = item.filter(|i| *i != POWER && !o.asleep) {
            o.parts = self.parts_of(body, item, near, all);
            o.needs = self.needs_of(item, all);
        }
        self.clients[i].factory_told = self.tick;
        self.clients[i].link.send(ToClient::Factory(o));
    }

    /// The machines of `body` that make and use `item`, by kind; `all`: how each machine there does, in order.
    fn parts_of(&self, body: u16, item: u16, near: DVec3, all: &[(Block, Does)]) -> Parts {
        // by kind: how many make and use it, and the nearest of each
        let mut of: HashMap<(u16, bool), (u32, f64, Block)> = HashMap::new();
        let mut at_work = true;
        for (&(k, _), t) in self.factory.late.iter().filter(|(k, _)| k.0 .0 == body && k.1 == item) {
            let (at, m) = (unkey(k), self.world.block(unkey(k)));
            // (one taken away since)
            if !self.furnaces.contains_key(&k) && !alarms::makes(m) {
                continue;
            }
            let far = self.world.block_centre(at).distance(near);
            for (used, t) in [(false, t.0), (true, t.1)] {
                if t == 0 || self.tick.saturating_sub(t) > LATE_S * TICK_HZ as u64 {
                    continue;
                }
                at_work &= used || all.binary_search_by_key(&k, |a| key(a.0)).is_ok_and(|n| all[n].1 == Does::Works);
                let e = of.entry((kind(m), used)).or_insert((0, f64::MAX, at));
                e.0 += 1;
                if far < e.1 {
                    (e.1, e.2) = (far, at);
                }
            }
        }
        let kinds = self.factory.count.kinds(body, item);
        let rows = |used: bool| {
            let mut v: Vec<Part> = kinds.iter().filter_map(|k| of.get(&(k.0, used)).map(|e| Part { machine: k.0, n: e.0, rate: if used { k.2 } else { k.1 }, at: e.2 })).filter(|p| p.rate > 0.0).collect();
            v.sort_by(|a, b| b.rate.total_cmp(&a.rate).then(a.machine.cmp(&b.machine)));
            let more = v.len().saturating_sub(PARTS) as u16;
            v.truncate(PARTS);
            (v, more)
        };
        let (made, used) = (rows(false), rows(true));
        let sum = kinds.iter().fold((0.0, 0.0), |s, k| (s.0 + k.1, s.1 + k.2));
        // (more is made than used: what waits is not reached by it; a blueprint waits once, a line for ever; and one of the same kind that stands could be the one that is missed)
        let short = at_work && !made.0.is_empty() && sum.0 <= sum.1 * 1.1 && all.iter().any(|a| a.1 == Does::Waits(Why::NoInput, item) && !engine::robots::is_station(self.world.block(a.0)));
        let short = short && !all.iter().any(|a| a.1 != Does::Works && of.contains_key(&(kind(self.world.block(a.0)), false)));
        Parts { made: made.0, used: used.0, more: (made.1, used.1), short }
    }

    /// What one `item` a minute takes, made as the machines `all` of a planet make it now, else in what stands there.
    pub(super) fn needs_of(&self, item: u16, all: &[(Block, Does)]) -> Vec<Need> {
        // by item and kind of machine: how many make it, and what the first of them took for it
        let mut of: BTreeMap<(u16, u16), (u32, Vec<u16>)> = BTreeMap::new();
        let mut stands = std::collections::HashSet::new();
        for &(at, _) in all {
            let (k, m) = (key(at), self.world.block(at));
            stands.insert(kind(m));
            for &i in self.makes_now(k, m) {
                of.entry((i, kind(m))).or_insert_with(|| (0, self.takes_now(k, m, i))).0 += 1;
            }
        }
        let mut makers: HashMap<u16, Maker> = HashMap::new();
        for ((i, machine), (n, used)) in of {
            let m = makers.entry(i).or_default();
            // (the kind there are most of: another kind has another speed)
            if n > m.n {
                *m = Maker { machine, used, n };
            }
        }
        engine::needs::needs(item, &makers, &stands)
    }

    /// What the machine `m` at `k`, which makes `item`, takes for it: what it took last, else what the recipe chosen in it asks for.
    fn takes_now(&self, k: PileKey, m: u16, item: u16) -> Vec<u16> {
        if let Some(l) = self.factory.last(k, m).filter(|l| l.made.contains(&item)) {
            return l.used.clone();
        }
        let chosen = self.furnaces.get(&k).and_then(|f| RECIPES.assembly.get(f.choice.as_ref()?)?.first());
        chosen.map_or(Vec::new(), |w| w.inputs().map(|i| i.0).collect())
    }

    /// Every machine of `body` and how it does.
    pub(super) fn look_over(&self, body: u16) -> Vec<(Block, Does)> {
        if !self.world.loaded(body as usize) {
            return Vec::new();
        }
        let (lo, hi) = ((body, 0, i32::MIN, i32::MIN, i32::MIN), (body, u8::MAX, i32::MAX, i32::MAX, i32::MAX));
        // (cables and belts are machines of the network too, by the thousand: their row says so without a look at the world)
        let mut keys: Vec<PileKey> = self.elec.machines.range(lo..=hi).filter(|m| counted(*m.1)).map(|m| *m.0).collect();
        keys.extend(self.furnaces.range(lo..=hi).map(|f| *f.0));
        keys.extend(self.shafts.cells().chain(self.factory.done.keys().copied()).filter(|k| k.0 == body));
        keys.sort_unstable();
        keys.dedup();
        keys.into_iter().map(unkey).filter_map(|b| Some((b, self.does(b)?))).collect()
    }

    /// Why the machine at `at` (any block of it) stands still, and the item that is about.
    pub(super) fn stands_still(&self, at: Block) -> Option<(Why, u16)> {
        let b = engine::multiblocks::of(&self.world, at).unwrap_or(at);
        if engine::tether::is_elevator(self.world.block(b)) {
            return self.elevator_waits(b);
        }
        match self.does(b) {
            Some(Does::Waits(why @ (Why::Held | Why::Jammed | Why::Eaten), _)) => Some((why, 0)),
            _ if hand_fed(self.world.block(b)).is_some() => self.by_hand(b),
            Some(Does::Waits(Why::NoShaft, _)) => Some((self.boiler_lacks(b).unwrap_or(Why::NoShaft), 0)),
            Some(Does::Waits(why, item)) => Some((why, item)),
            Some(Does::Works) => None,
            None => self.by_hand(b),
        }
    }

    /// What a thing the overview leaves out needs when it is looked at: a fire (a campfire, a bloomery), in the order a hand puts it right; bellows, a
    /// pump or a dynamo with no engine on its line; a panel in the shade; a vacuum pump at rest. None: it goes, or it is none of these.
    fn by_hand(&self, b: Block) -> Option<(Why, u16)> {
        let (k, m) = (key(b), self.world.block(b));
        let Some(def) = hand_fed(m) else {
            return match (MACHINES.of(m).map(|r| r.kind), engine::shaft::SHAFTS.of(m).map(|p| p.kind)) {
                // (a vacuum pump at rest: a machine beside it switches it on, else it wants a tube; between two tubes it only waits)
                _ if cooling::is_pump(m) && !self.wired(b) => Some((Why::NoPower, 0)),
                _ if cooling::is_pump(m) && self.beside_pump(b).next().is_none() && self.factory.since(self.tick, k).is_none_or(|s| s > LULL_S) => {
                    let none = Furnace::default();
                    let f = self.furnaces.get(&k).unwrap_or(&none);
                    Some((Why::NoInput, RECIPES.furnace(m).and_then(|d| f.short_of(d, &RECIPES)).unwrap_or(0)))
                }
                _ if RECIPES.furnace(m).is_some() => None,
                _ if engine::belt::tunnel(m).is_some() && engine::belt::other_end(&self.world, b).is_none() => Some((Why::NoEnd, 0)),
                // (a belt runs always, or it lacks power)
                _ if engine::belt::runs(m).is_some() => match self.elec.shares_at(k)? {
                    s if s <= 0.0 => Some((Why::NoPower, 0)),
                    // (by its pace, which drops to half under nine tenths of its power)
                    _ => {
                        let full = engine::belt::level(1.0, 0, engine::belt::quick(&self.world, b));
                        (self.world.turning.get(&b).copied().unwrap_or(0) < full).then_some((Why::Slow, 0))
                    }
                },
                // (a boiler's own generator is the boiler's to tell)
                (Some(Kind::Dynamo { .. }), Some(engine::shaft::Kind::Load { .. })) if engine::multiblocks::of(&self.world, b).is_some() => None,
                // (in the wrong place first: no engine helps there)
                _ if crate::boilers::is_water_pump(m) && self.pump_water(b).is_none() => Some((Why::NoIntake, 0)),
                (_, Some(engine::shaft::Kind::Wheel { .. })) => self.shafts.dry(k).then_some((Why::NoStream, 0)),
                _ if crate::wind::is_bearing(m) => self.mill_lacks(b).map(|w| (w, 0)),
                _ if crate::geysers::is_turbine(m) => (self.geyser_share(b) <= 0.0).then_some((Why::NoGeyser, 0)),
                _ if crate::jupiter::is_mast(m) => self.mast_lacks(b).map(|w| (w, 0)),
                _ if crate::space::is_rectenna(m) => (self.beam(k) <= 0.0).then(|| (if self.beamed(b.body) { Why::Below } else { Why::NoBeam }, 0)),
                _ if crate::instruments::is_well(m) => self.well_lacks(b).map(|w| (w, 0)),
                (_, Some(engine::shaft::Kind::Load { .. })) => match self.shafts.led(&self.world, b) {
                    false => Some((Why::NoTurn, 0)),
                    true => self.boiler_lacks(b).or_else(|| self.well_lacks(b)).map(|w| (w, 0)),
                },
                (Some(Kind::Panel { .. }), _) => self.elec.sunless(k).then_some((Why::NoSun, 0)),
                (Some(Kind::Use { .. }), _) => self.unpowered(b, m).map(|w| (w, 0)),
                _ => None,
            };
        };
        let none = Furnace::default();
        let f = self.furnaces.get(&k).unwrap_or(&none);
        let Some(w) = f.wants(def, &RECIPES) else {
            return match f.stuck(def, &RECIPES) {
                // (a fire of its own warms, with nothing in it)
                Lacks::Empty if def.open => self.unlit(b, def, f),
                Lacks::Empty => Some((Why::NoInput, f.short_of(def, &RECIPES).unwrap_or(0))),
                Lacks::Full => Some((Why::Full, f.full(def, &RECIPES).unwrap_or(0))),
                Lacks::Mould => Some((Why::NoMould, 0)),
                Lacks::Alien(i) => Some((Why::Wrong, i)),
                Lacks::Fuel(i) => Some((Why::Misplaced, i)),
                Lacks::Hotter(i) => Some((Why::Hotter, i)),
                Lacks::Crucible => Some((Why::NoCrucible, 0)),
                Lacks::Apart | Lacks::Twice => Some((Why::Wrong, 0)),
                Lacks::Part(i) => Some((Why::Part, i)),
                Lacks::Short(v) => v.first().map(|&(i, _)| (if engine::furnace::INS.iter().any(|&s| f.slots[s].is_some_and(|s| s.item == i)) { Why::More } else { Why::NoInput }, i)),
            };
        };
        let now = self.shafts.blast(&self.world, def, b);
        // (an unlit fire's bellows stand still, and blow once it burns)
        let blast = if f.burning() || !self.shafts.bellowed(&self.world, def, b) { now } else { 1.0 };
        let with = |i: u16| heated(f, def, i, blast) >= w.heat;
        if f.burning() && f.reaches(def, &RECIPES, now) >= w.heat {
            return None;
        }
        match f.slots[FUEL] {
            // (hot enough once the fuel before it has burnt off)
            Some(s) if with(s.item) => self.unlit(b, def, f),
            None if !f.burning() => Some((Why::NoFuel, 0)),
            _ => {
                let fuels = RECIPES.fuels.iter().filter(|x| def.fuel(&RECIPES, x.item).is_some() && with(x.item));
                Some((Why::Cold, fuels.min_by(|a, b| a.heat.total_cmp(&b.heat)).map_or(0, |x| x.item)))
            }
        }
    }

    /// What a thing that serves by wire lacks: no cable at it, or a network that gives it nothing or too little for its light; one that is wired and asks
    /// nothing lacks nothing.
    fn unpowered(&self, b: Block, m: u16) -> Option<Why> {
        let row = MACHINES.of(m)?;
        let Kind::Use { watts, lit } = row.kind else { return None };
        // (a fridge with liquid nitrogen in it needs none)
        if self.fridge_cold(b) {
            return None;
        }
        // (a lift's car has its power from the foot of its shaft, wherever it stands)
        let lift = crate::lifts::is_lift(m);
        if !lift && !self.wired(b) {
            return Some(Why::NoPower);
        }
        // (what is always on has no share of its own: what it drew of its rating at the last step)
        let rated = if lift { crate::lifts::STANDBY_W } else { watts };
        let share = self.elec.shares_at(key(b)).or_else(|| self.elec.drew(key(b)).map(|w| (w / rated) as f32));
        let now = lit.iter().position(|&l| l == crate::power::turn_of(m).0).map_or(0, |i| i + 1);
        match share {
            Some(s) if s <= 0.0 => Some(Why::NoPower),
            None if now == 0 && !lit.is_empty() => Some(Why::NoPower),
            // (one with a light needs what lights it in full, any other what a machine does)
            Some(s) if now < lit.len() || lit.is_empty() && s < SLOW => Some(Why::Slow),
            _ => None,
        }
    }

    /// Why the line of the part at `b` stands still, where portable boilers alone turn it: none has steam up, or it is too much for them. None: it
    /// turns, or something else is on it to turn it (a motor at rest and a mill in calm air lack nothing).
    fn boiler_lacks(&self, b: Block) -> Option<Why> {
        let leads = self.shafts.leads(&self.world, b);
        if self.shaft_speed(b) > 0.0 || leads.is_empty() || !leads.iter().all(|c| hand_fed(self.world.block(*c)).is_some()) {
            return None;
        }
        let steams = |c: &Block| RECIPES.furnace(self.world.block(*c)).is_some_and(|d| self.furnaces.get(&key(*c)).is_some_and(|f| f.working(d, &RECIPES)));
        Some(if leads.iter().any(steams) { Why::Heavy } else { Why::NoSteam })
    }

    /// What the fire at `b`, with its work in it, lacks to burn; None: it does, or is hot still and lights by itself.
    fn unlit(&self, b: Block, def: &engine::recipes::FurnaceDef, f: &Furnace) -> Option<(Why, u16)> {
        match () {
            _ if f.burning() => None,
            _ if f.slots[FUEL].is_none() => Some((Why::NoFuel, 0)),
            _ if self.airless(b, def) => Some((Why::NoAir, 0)),
            _ => (!f.lit()).then_some((Why::NotLit, 0)),
        }
    }

    /// Whether the air at `b` holds too little oxygen for the fire of a `def` there.
    fn airless(&self, b: Block, def: &engine::recipes::FurnaceDef) -> bool {
        def.breathes(&RECIPES) && crate::fire::furnace_breath(&self.world, &self.world.ground(), &self.gas, b) < engine::fire::MIN_O2
    }

    /// How the machine at `b` does; None for a block that is none, or one with nothing asked of it.
    pub(super) fn does(&self, b: Block) -> Option<Does> {
        use Does::{Waits, Works};
        let (k, m) = (key(b), self.world.block(b));
        if self.told_to_wait(k) {
            // (a switch first: a roof would not start it)
            return Some(Waits(if self.signals.held.contains(&k) { Why::Held } else if self.acid.eaten.contains(&k) { Why::Eaten } else { Why::Jammed }, 0));
        }
        let since = self.factory.since(self.tick, k);
        let lull = |w: Does| if since.is_some_and(|s| s <= LULL_S) { Works } else { w };
        // (none yet: it began to want power since the last step)
        let share = self.elec.shares_at(k);
        let powered = |s: Option<f32>| match s {
            // (one a shaft could turn as well, with no cable at it, is a shaft's)
            Some(s) if s <= 0.0 && engine::shaft::SHAFTS.of(m).is_some() && !self.cabled(b) => Waits(Why::NoShaft, 0),
            Some(s) if s <= 0.0 => Waits(Why::NoPower, 0),
            Some(s) if s < SLOW => Waits(Why::Slow, 0),
            _ => Works,
        };
        let Some(def) = RECIPES.furnace(m) else {
            // (its network's share: what its own heat takes off is no lack of power, and more of that would not help it)
            let worked = |s: Option<f32>| {
                let own = self.cool.drawn.contains_key(&k).then(|| self.net_share(b, m)).flatten();
                match powered(own.or(s)) {
                    Works if own.is_some() && self.casing_speed(b) < 0.5 => Waits(Why::Hot, 0),
                    does => does,
                }
            };
            // what digs: its holder behind it full, nothing left, or its power
            let dug = |next: Option<(u16, u16)>| match next {
                None => Waits(Why::Done, 0),
                Some(gives) if !self.room_for(self.down_chutes(self.behind(b)), gives) => lull(Waits(Why::Full, gives.0)),
                Some(_) => worked(share),
            };
            // (one still looking its cells over has nothing to dig, unless it just did)
            let looks = |next: Option<Option<(u16, u16)>>| match next {
                Some(next) => dug(next),
                None => lull(Waits(Why::Done, 0)),
            };
            return if drills::mine_way(m).is_some() {
                Some(dug(self.mine_ahead(b).map(|c| drills::mined(c.1))))
            } else if diggers::is_digger(m) {
                Some(looks(self.dig_ahead(b)))
            } else if luna::is_harvester(m) {
                Some(looks(self.strip_ahead(b)))
            } else if oil::is_derrick(m) {
                Some(match () {
                    _ if self.crude(k) > oil::TANK - 1.0 => Waits(Why::Full, 0),
                    _ if !self.derrick_works(b) => Waits(Why::Done, 0),
                    _ => worked(share),
                })
            } else if engine::robots::is_station(m) {
                // (its robots carry on; what is laid out waits for this)
                match (self.bots.lack(k), share) {
                    (Some(l), None) => Some(Waits(Why::NoInput, l.item)),
                    (Some(l), s) if powered(s) == Works => Some(Waits(Why::NoInput, l.item)),
                    (_, s) => s.map(|s| powered(Some(s))),
                }
            } else if crate::europa::is_turbine(m) {
                Some(if engine::grotto::vent_by(&self.world, b, crate::europa::REACH).is_some() { Works } else { Waits(Why::NoVent, 0) })
            } else {
                // any other by wire, while something is asked of it
                share.filter(|_| counted(m)).map(|s| worked(Some(s)))
            };
        };
        if def.open {
            return None;
        }
        let none = Furnace::default();
        let f = self.furnaces.get(&k).unwrap_or(&none);
        let speed = self.casing_speed(b) as f32;
        if def.generates || luna::is_reactor(m) {
            if let Some(i) = f.choked_by(def, &RECIPES).filter(|_| def.generates) {
                return Some(Waits(Why::Full, i));
            }
            let fuelled = if def.generates { f.burning() || f.slots[FUEL].is_some() } else { f.wants(def, &RECIPES).is_some() };
            return Some(match () {
                _ if def.generates && fuelled && !f.burning() && self.airless(b, def) => Waits(Why::NoAir, 0),
                _ if fuelled && speed < 0.5 => Waits(Why::Hot, 0),
                _ if fuelled => Works,
                _ => f.full(def, &RECIPES).map_or(Waits(Why::NoFuel, 0), |i| Waits(Why::Full, i)),
            });
        }
        let fired = !def.driven && !def.powered;
        // (a steel boiler's work is its steam: lit, with water in its inlets)
        if fired && engine::boiler::formed(def.block) {
            return Some(if f.burning() && self.boiler_dry(k) { Waits(Why::NoWater, 0) } else if f.burning() { Works } else if f.slots[FUEL].is_some() { Waits(if self.airless(b, def) { Why::NoAir } else { Why::NotLit }, 0) } else { Waits(Why::NoFuel, 0) });
        }
        let Some(w) = f.wants(def, &RECIPES) else {
            if let Some(i) = f.full(def, &RECIPES) {
                return Some(lull(Waits(Why::Full, i)));
            }
            if def.assembles && f.choice.is_none() {
                return Some(Waits(Why::NoRecipe, 0));
            }
            // (a vacuum pump at rest serves none; a cold fire no line feeds is a hand's; what it gave last may lie there still)
            if cooling::is_pump(m) || fired && since.is_none() {
                return self.pump_serves(b).then(|| powered(self.net_share(b, m)));
            }
            // (an empty one that can work many things waits for what it worked last)
            let last = || self.factory.last(k, m).and_then(|l| l.used.iter().copied().find(|i| engine::furnace::INS.iter().all(|&s| f.slots[s].is_none_or(|s| s.item != *i))));
            return Some(lull(Waits(Why::NoInput, f.short_of(def, &RECIPES).or_else(last).unwrap_or(0))));
        };
        if fired {
            if f.slots[FUEL].is_some() && f.reaches(def, &RECIPES, self.shafts.blast(&self.world, def, b)) < w.heat {
                return Some(Waits(Why::Cold, 0));
            }
            return Some(if f.lit() && (f.burning() || f.slots[FUEL].is_some()) { Works } else if f.slots[FUEL].is_some() { Waits(Why::NotLit, 0) } else { lull(Waits(Why::NoFuel, 0)) });
        }
        let mix = self.world.gases.get(b.body as usize).copied().flatten().or(self.world.rows[b.body as usize].gases).map(|a| a.mix);
        if !w.air.is_empty() && !w.breathes(mix) {
            return Some(Waits(Why::WrongAir, 0));
        }
        match def.stands.map(|p| (p, p.drive(&self.world, b))) {
            Some((Stands::Methane, None)) => return Some(Waits(Why::NoMethane, 0)),
            Some((Stands::Geyser, None)) => return Some(Waits(Why::NoGeyser, 0)),
            // (it blows by turns, so between two blows it is at work too)
            Some((Stands::Geyser, _)) => return Some(Works),
            _ => {}
        }
        if def.suns > 0.0 {
            return Some(if self.suns.get(&k).is_some_and(|s| f.settles(def, s.1) < w.heat) { Waits(Why::NoSun, 0) } else { Works });
        }
        if speed < 0.5 {
            return Some(Waits(Why::Hot, 0));
        }
        if self.drawn_share(b, m) <= 0.0 {
            return Some(Waits(Why::NoVacuum, 0));
        }
        if self.shafts.drive(k) > 0.0 {
            return Some(Works);
        }
        if !matches!(MACHINES.of(m).map(|r| r.kind), Some(Kind::Use { .. })) {
            return Some(Waits(Why::NoShaft, 0));
        }
        // (its network's share, not what its own heat or air takes off)
        let net = self.net_share(b, m);
        let does = powered(net);
        // a melt the heat never gets to is no work, however near: short of power, or slowed by its own casing
        if let (Works, Some(s), true) = (does, share, def.powered) {
            if f.settles(def, s) < w.heat {
                return Some(Waits(if net.is_some_and(|n| n > 0.98) { Why::Hot } else { Why::Slow }, 0));
            }
        }
        // (last: with no power its filters stand still too, and the dust is not what to mend)
        if does == Works && self.dusty(b, m) {
            return Some(Waits(Why::Dusty, 0));
        }
        Some(does)
    }

    /// The share of what it asked that the network of the machine at `b` gave at the last step; None: it asked nothing.
    pub(super) fn net_share(&self, b: Block, m: u16) -> Option<f32> {
        let own = self.drawn_share(b, m);
        self.elec.shares_at(key(b))?;
        Some(if own > 0.0 { (self.cool.drawn.get(&key(b)).copied().unwrap_or(0.0) / own) as f32 } else { 1.0 })
    }

    /// Whether what touches the machine at `b` could bring it power: a cable or a machine, but none that only takes power and turns on a shaft as
    /// well (two trip hammers side by side on one line have no wire).
    fn cabled(&self, b: Block) -> bool {
        let takes = |m: u16| engine::shaft::SHAFTS.of(m).is_some() && matches!(MACHINES.of(m).map(|r| r.kind), Some(Kind::Use { .. }));
        engine::pipes::FACES.iter().map(|d| Block { pos: b.pos + *d, ..b }).any(|n| self.elec.machines.contains_key(&key(n)) && !takes(self.world.block(n)))
    }

    /// Whether a cable or another machine touches the machine at `b`.
    fn wired(&self, b: Block) -> bool {
        engine::pipes::FACES.iter().any(|d| self.elec.machines.contains_key(&key(Block { pos: b.pos + *d, ..b })))
    }
}
