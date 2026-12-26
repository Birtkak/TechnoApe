//! Server: electricity in the world (research features 7 and 8, `engine::power`): the machines of
//! `data/power.toml` by their cells, their networks and each one's graph of cable runs kept between edits and stepped
//! once a second by the world's clock, each panel's sunlight looked at once a second, a twentieth of them a tick; a
//! lamp dark, dim or lit by the share its network gives (ADR 0442), each dynamo asked for a share of its power, and the
//! stores' charge (saved, ADR 0438).
//! shortcut: the machines are found again among the edits, as the crops are. A machine on a body that never loads
//! waits, left out of every network.
use engine::notice::{Notice, Tone};
use super::*;
use engine::power::{self, At, Kind, Store, MACHINES};
use engine::recipes::RECIPES;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// So many ticks before a step stale networks are built again.
const BUILDS_BEFORE: u64 = 5;

/// How far from the feet a pole line is taken down by hand, m ([draft]): the client aims 8 m from an eye 1.6 m up.
const SPAN_REACH: f64 = 10.0;
/// A step's longest sub-step, s, and the most sub-steps a step takes (a sleep's step of about 5,760 s: 96 of 60 s).
const SUB: f64 = 60.0;
const MAX_SUB: f64 = 128.0;
/// How much more than its network needs a dynamo is asked for (ADR 0438; taste default).
const MARGIN: f64 = 0.02;
/// A run over its limit at x times it heats by (x^2 - 1) / `HEATS` a second, and at or under it cools by 1 / `COOLS`; it
/// smokes from heat `SMOKES` and melts at 1 (ADR 0440; taste defaults: 10 % over melts in about 48 s, twice in 3.3 s).
/// shortcut: a cable's heat is its own number, not the world's heat map (ADR 0436), and only an edge's weak cell
/// (`Edge::weak`) smokes and melts; until a cable warms what is round it.
const HEATS: f64 = 10.0;
const COOLS: f64 = 10.0;
const SMOKES: f64 = 0.5;
/// A lamp is dark under a share of `DARK`, its last lit block from `FULL`, its dim blocks sharing the span between evenly;
/// it keeps its block until the share is more than `HOLD` past a border on the far side (ADR 0442; taste defaults). With one
/// dim block: dark to dim from 0.22, dim to lit from 0.99, lit to dim under 0.95, dim to dark under 0.18 (the review: with
/// `FULL` at 0.98 a dim lamp was lit again only at a share of exactly 1).
const DARK: f64 = 0.2;
const FULL: f64 = 0.97;
const HOLD: f64 = 0.02;
/// A wet bare cell stays a node of its graph until it has been dry this long, world s ([draft]; taste default); and a network
/// fizzes at most `FIZZ` of its shorts a second.
const DRY_S: f64 = 60.0;
const FIZZ: usize = 4;

/// The level a share gives a lamp of `n` lit blocks: 0 dark, k its k-th lit block (n full; with one, dark under `FULL`).
fn lamp_level(share: f64, n: usize) -> usize {
    if share >= FULL {
        n
    } else if share < DARK || n < 2 {
        0
    } else {
        1 + (((share - DARK) / (FULL - DARK) * (n - 1) as f64) as usize).min(n - 2)
    }
}

/// The row a turned twin `m` is a turn of and its quarter turns (a turned screen, [draft]); any other block itself, 0.
pub(super) fn turn_of(m: u16) -> (u16, u8) {
    BLOCKS.get(m).map_or((m, 0), |d| (d.faces.unwrap_or(m), d.turn))
}

/// Row `base`'s twin turned `k` quarters (itself at 0, or a row with no such twin).
fn twin_of(base: u16, k: u8) -> u16 {
    if k == 0 {
        return base;
    }
    BLOCKS.placeable().find(|d| d.faces == Some(base) && d.turn == k).map_or(base, |d| d.id)
}

/// The block a lamp now `m` (`dark` or one of `lit`) is at `share`: its level's, unless its own level is still within
/// `HOLD` of the share.
fn lamp_block(share: f64, m: u16, dark: u16, lit: &[u16]) -> u16 {
    let n = lit.len();
    let now = lit.iter().position(|&b| b == m).map_or(0, |i| i + 1);
    let to = if (lamp_level(share - HOLD, n)..=lamp_level(share + HOLD, n)).contains(&now) { now } else { lamp_level(share, n) };
    if to == 0 { dark } else { lit[to - 1] }
}

/// One network: its cells (in key order), its graph, each edge's flow at the last step, W, and its runs' loss then;
/// whether it has been stepped since it was built (before that its flows are none yet).
struct Net {
    cells: Vec<Block>,
    graph: power::Graph,
    flow: Vec<f64>,
    lost: f64,
    solved: bool,
    /// The share of what its machines asked for that it gave at its last step; None: nothing was asked.
    share: Option<f64>,
    /// What a screen on it shows, from its last step ([draft]; no history: each screen keeps its own).
    reading: power::Reading,
    /// What its machines and cables asked for at that step, W; its machines at work by block: how many, W.
    wants: f64,
    users: BTreeMap<u16, (u32, f64)>,
    /// Its bare cells, by index, found once at the build; and those wet at the last step ([draft], Electric step 2): each cell's
    /// index and what it leaks to ground, W.
    bare: Vec<usize>,
    /// Its breakers, by index, found once at the build.
    breakers: Vec<usize>,
    taps: Vec<(usize, f64)>,
    /// Its pole line's spans ([draft], `power::spans`), by index into its cells, and their metres.
    spans: Vec<(usize, usize, f64)>,
}

/// The electricity the server keeps.
pub(super) struct Power {
    /// Every machine, by its cell, with its row (`Machine::block`); each store's charge, J; each panel's power at its last look, W.
    pub(super) machines: BTreeMap<PileKey, u16>,
    pub(super) stored: BTreeMap<PileKey, f64>,
    pub(super) sun: HashMap<PileKey, f64>,
    /// Each flux mast's share of its watts and the tick it is looked at again (`jupiter`).
    pub(super) masts: HashMap<PileKey, (f64, u64)>,
    /// Each panel's shade at its last look while the sun was over its horizon: whether it saw the sun (a warped step
    /// takes it for the whole step rather than march every panel's ray at every sub-step).
    clear: HashMap<PileKey, bool>,
    /// The share of its power each dynamo is asked for (its shaft's load until the next step; none: 0), and the share
    /// of its power each machine at work got.
    asked: BTreeMap<PileKey, f64>,
    shares: BTreeMap<PileKey, f32>,
    /// The fridges that had power at the last step.
    cold: BTreeSet<PileKey>,
    /// Each body's power at the last step that a time warp did not hurry (`factory`).
    pub(super) bodies: BTreeMap<u16, engine::factory::Power>,
    /// The networks of the machines on loaded bodies; None after an edit that adds, takes or changes one, a load, or a
    /// body coming in (`loaded`, how many were in at the last build).
    nets: Option<Vec<Net>>,
    loaded: usize,
    /// The world time of the last step; NaN until the first (after a start or a load), which only sets it.
    pub(super) t: f64,
    /// Every step's energy summed: made + drawn = used + lost + charged + spilled.
    pub ledger: power::Ledger,
    /// Each hot run's heat, 0 to 1, by its weak cell (ADR 0440; saved, ADR 0441).
    pub(super) heat: BTreeMap<PileKey, f64>,
    /// The weak cells that smoked at the last step, with their heat: what `burn` heats beside them next.
    pub(super) hot: Vec<(Block, f64)>,
    /// Each steam turbine at the last step and each boiler whose steam turns it (both, on a wall two share) ([draft]): what it was asked for is taken from that
    /// boiler's shaft (`Server::steam_share`).
    pub(super) turbines: Vec<(PileKey, PileKey)>,
    /// Each screen's made and drawn, W, every `power::SAMPLE_S` s, the last `power::HISTORY` ([draft]).
    screens: BTreeMap<PileKey, std::collections::VecDeque<(f32, f32)>>,
    /// What each machine drew or gave at the last step, W (unsigned; the meter's reading, [draft]).
    metered: HashMap<PileKey, f64>,
    /// Each bare cell found wet in the last `DRY_S` s, by the world time it was last ([draft]): a node of its network's graph
    /// while it is here, so wetness coming and going does not build the graph again each time.
    taps: BTreeMap<PileKey, f64>,
    /// How many times a network's graph was built: all of them at once, or one for a newly wet cell (a test's count).
    pub(super) builds: u64,
    /// Each charging bench's part of a joule drawn and not yet put into a pack (the review: whole joules move).
    charge_rest: BTreeMap<PileKey, f64>,
    /// The pole lines strung by hand ([draft], the developer, 2026-12-18): each span's two poles, the lesser key first (saved).
    pub(super) spans: BTreeSet<(PileKey, PileKey)>,
}

impl Default for Power {
    fn default() -> Power {
        Power { machines: BTreeMap::new(), stored: BTreeMap::new(), sun: HashMap::new(), masts: HashMap::new(), bodies: BTreeMap::new(), clear: HashMap::new(), asked: BTreeMap::new(), shares: BTreeMap::new(), cold: BTreeSet::new(), nets: None, loaded: 0, t: f64::NAN, ledger: power::Ledger::default(), heat: BTreeMap::new(), hot: Vec::new(), turbines: Vec::new(), screens: BTreeMap::new(), metered: HashMap::new(), taps: BTreeMap::new(), builds: 0, spans: BTreeSet::new(), charge_rest: BTreeMap::new() }
    }
}

impl Power {
    /// Cell k is no machine now: its charge is spilled, its look forgotten.
    fn forget(&mut self, k: PileKey) {
        if self.machines.remove(&k).is_some() {
            self.nets = None;
        }
        if let Some(j) = self.stored.remove(&k) {
            self.ledger.spilled += j;
        }
        self.sun.remove(&k);
        self.masts.remove(&k);
        self.clear.remove(&k);
        self.asked.remove(&k);
        self.shares.remove(&k);
        self.cold.remove(&k);
        self.charge_rest.remove(&k);
        self.screens.remove(&k);
    }

    /// The cells of each network; None while they are built again.
    pub(super) fn nets(&self) -> Option<impl Iterator<Item = &[Block]>> {
        Some(self.nets.as_ref()?.iter().map(|n| &n.cells[..]))
    }

    /// The share of its power the dynamo at cell k is asked for, 0 to 1 (ADR 0438).
    pub fn asked(&self, k: PileKey) -> f64 {
        self.asked.get(&k).copied().unwrap_or(0.0)
    }

    /// The share of its power the machine at cell k works at (0 with no work or no power): its furnace step's drive.
    pub fn share(&self, k: PileKey) -> f32 {
        self.shares.get(&k).copied().unwrap_or(0.0)
    }

    /// Whether the fridge at cell k has power.
    pub(super) fn cools(&self, k: PileKey) -> bool {
        self.cold.contains(&k)
    }

    /// The share of its power the machine at cell k got at the last step; None: it wanted none then.
    pub fn shares_at(&self, k: PileKey) -> Option<f32> {
        self.shares.get(&k).copied()
    }

    /// What the machine at cell k drew or gave at the last step, W; None: it asked nothing.
    pub(super) fn drew(&self, k: PileKey) -> Option<f64> {
        self.metered.get(&k).copied()
    }

    /// Whether the panel at cell k had no sun at its last look.
    pub fn sunless(&self, k: PileKey) -> bool {
        self.sun.get(&k).is_some_and(|w| *w <= 0.0)
    }

    /// Every body's power at this step, its networks `nets` as one.
    fn sum_up(nets: &[Net]) -> BTreeMap<u16, engine::factory::Power> {
        let mut by: BTreeMap<u16, (engine::factory::Power, BTreeMap<u16, (u32, f64)>)> = BTreeMap::new();
        for n in nets {
            let Some(c) = n.cells.first() else { continue };
            let (p, users) = by.entry(c.body).or_default();
            for (a, b) in [(&mut p.made, n.reading.made), (&mut p.used, n.reading.drawn), (&mut p.wants, n.wants as f32), (&mut p.stored, n.reading.stored), (&mut p.capacity, n.reading.capacity), (&mut p.charging, n.reading.charging)] {
                *a += b;
            }
            for (m, u) in &n.users {
                let e = users.entry(*m).or_default();
                (e.0, e.1) = (e.0 + u.0, e.1 + u.1);
            }
        }
        let top = |users: BTreeMap<u16, (u32, f64)>| {
            let mut v: Vec<(u16, u32, f32)> = users.into_iter().map(|(m, u)| (m, u.0, u.1 as f32)).filter(|u| u.2 > 0.0).collect();
            v.sort_by(|a, b| b.2.total_cmp(&a.2));
            v.truncate(engine::factory::USERS);
            v
        };
        by.into_iter().map(|(b, (p, users))| (b, engine::factory::Power { users: top(users), ..p })).collect()
    }

    /// The cells of the machines at work.
    pub fn working(&self) -> impl Iterator<Item = PileKey> + '_ {
        self.shares.iter().filter(|s| *s.1 > 0.0).map(|s| *s.0)
    }
}

/// Whether the block `m` is a machine that turns a shaft by wire (the electric motor, [draft]): an engine of data/shafts.toml.
fn motor(m: u16) -> bool {
    matches!(engine::shaft::SHAFTS.of(m).map(|p| p.kind), Some(engine::shaft::Kind::Engine { .. }))
}

/// The block breaker `m` trips into, turned as it was (a breaker turned to its wall trips into the tripped breaker turned the
/// same way, ADR 0419's twins); None for a block that is no breaker.
pub(super) fn tripped(m: u16) -> Option<u16> {
    let (_, to) = MACHINES.of(m).and_then(|m| m.trips)?;
    let turn = BLOCKS.get(m).map_or(0, |d| d.turn);
    Some(BLOCKS.placeable().find(|d| d.faces == Some(to) && d.turn == turn).map_or(to, |d| d.id))
}

impl Server {
    /// A lightning strike's surge ([draft], `lightning`) into every network with a cell within `lightning::SURGE_M` of cell b:
    /// each breaker on it trips. The breakers tripped.
    /// shortcut: a network without a breaker takes the surge unharmed; its machines are not damaged yet.
    pub(super) fn surge(&mut self, b: Block, changed: &mut Vec<(Block, u16)>) -> usize {
        self.power_nets();
        let Some(nets) = &self.elec.nets else { return 0 };
        let mid = self.world.block_centre(b);
        let w = &self.world;
        let hit = |c: &Block| c.body == b.body && w.block_centre(*c).distance(mid) <= super::lightning::SURGE_M;
        let trips: Vec<(Block, u16)> = nets.iter().filter(|n| n.cells.iter().any(hit)).flat_map(|n| n.cells.iter().filter_map(|&c| Some((c, tripped(w.block(c))?)))).collect();
        for &(c, to) in &trips {
            self.world.set_block(c, to);
            changed.push((c, to));
            self.elec.forget(key(c));
        }
        if !trips.is_empty() {
            self.elec.nets = None;
        }
        trips.len()
    }

    /// What the edits did to the machines (`changed`, or a save's edits): one put down joins, one taken away or
    /// built over leaves (its store's charge spilled); a store replaced by another machine loses its charge, and any
    /// machine replaced by another row makes the graphs stale. A lamp lit or put out stays where it was.
    pub(super) fn note_power(&mut self, changed: &[(Block, u16)]) {
        let e = &mut self.elec;
        for &(b, m) in changed {
            let k = key(b);
            match MACHINES.of(m) {
                Some(row) => {
                    // (a turn of a belt tunnel's end is the same machine, and joins another)
                    if engine::belt::tunnel(m).is_some() {
                        e.nets = None;
                    }
                    if e.machines.insert(k, row.block) != Some(row.block) {
                        e.nets = None;
                        // (another machine in its cell has neither the old one's work nor its want)
                        e.asked.remove(&k);
                        e.shares.remove(&k);
                        // (the cooling comes half a second after the step that drew it)
                        self.cool.drawn.remove(&k);
                    }
                    if !matches!(row.kind, Kind::Store { .. }) {
                        if let Some(j) = e.stored.remove(&k) {
                            e.ledger.spilled += j;
                        }
                    }
                }
                None if e.machines.contains_key(&k) => e.forget(k),
                None => {}
            }
        }
        // a pole dug, built over or swapped for one of less reach: its lines that no longer hold come down ([draft])
        for &(b, _) in changed {
            if self.elec.spans.is_empty() {
                break;
            }
            self.recheck_spans(b);
        }
    }

    /// The networks and their graphs, built again when an edit, a load or a body coming in made them stale: a cell
    /// that is no machine now (built over by no edit this server saw) leaves. Called twice a second (`BUILDS_BEFORE`), and by who needs them now.
    /// shortcut: every network is built again whole after any edit to a machine (docs/perf-debt.md); only the
    /// network an edit touched when that cost shows.
    fn power_nets(&mut self) {
        let loaded = (0..self.world.bodies.len()).filter(|&i| self.world.loaded(i)).count();
        if self.elec.nets.is_some() && loaded == self.elec.loaded {
            return;
        }
        let mut cells = Vec::new();
        for k in self.elec.machines.keys().copied().collect::<Vec<_>>() {
            let b = unkey(k);
            // (a body not loaded yet reads as air: its machines wait for it)
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            if MACHINES.of(self.world.block(b)).is_none() {
                self.elec.forget(k);
                self.recheck_spans(b);
                continue;
            }
            cells.push(b);
        }
        let kinds: Vec<Kind> = cells.iter().map(|&b| MACHINES.of(self.world.block(b)).expect("a machine").kind).collect();
        // (and the two ends of a belt tunnel, which touch)
        // the pole lines strung ([draft]): by index into the cells, of the metres between their poles' centres
        let at: HashMap<Block, usize> = cells.iter().enumerate().map(|(i, &b)| (b, i)).collect();
        let spans: Vec<(usize, usize, f64)> = (self.elec.spans.iter())
            .filter_map(|&(a, b)| Some((*at.get(&unkey(a))?, *at.get(&unkey(b))?, self.world.block_centre(unkey(a)).distance(self.world.block_centre(unkey(b))))))
            .chain(cells.iter().enumerate().filter(|c| engine::belt::tunnel(self.world.block(*c.1)) == Some(false)).filter_map(|(i, &b)| Some((i, *at.get(&engine::belt::other_end(&self.world, b)?.0)?, 0.0))))
            .collect();
        let nets = power::networks_of(&cells, &kinds, &spans);
        // each cell's network and its place in it, then each network's spans, in one pass over them
        let mut place = vec![(0, 0); cells.len()];
        for (ni, n) in nets.iter().enumerate() {
            n.iter().enumerate().for_each(|(li, &i)| place[i] = (ni, li));
        }
        let mut by_net: Vec<Vec<(usize, usize, f64)>> = vec![Vec::new(); nets.len()];
        for &(a, b, m) in &spans {
            by_net[place[a].0].push((place[a].1, place[b].1, m));
        }
        let nets = nets
            .into_iter()
            .zip(by_net)
            .map(|(n, spans)| {
                let cells: Vec<Block> = n.iter().map(|&i| cells[i]).collect();
                let kinds: Vec<Kind> = n.iter().map(|&i| kinds[i]).collect();
                let bare: Vec<usize> = (0..cells.len()).filter(|&i| MACHINES.of(self.world.block(cells[i])).is_some_and(|r| r.bare)).collect();
                let breakers: Vec<usize> = (0..cells.len()).filter(|&i| MACHINES.of(self.world.block(cells[i])).is_some_and(|r| r.trips.is_some())).collect();
                let graph = power::Graph::tapped(&cells, &kinds, &self.tapped(&cells, &bare), &spans);
                Net { flow: vec![0.0; graph.edges.len()], lost: 0.0, solved: false, share: None, cells, graph, reading: power::Reading::default(), wants: 0.0, users: BTreeMap::new(), bare, breakers, taps: Vec::new(), spans }
            })
            .collect();
        self.elec.nets = Some(nets);
        self.elec.loaded = loaded;
        self.elec.builds += 1;
    }

    /// Which of `cells` are nodes of their graph for being wet ([draft], Electric step 2): its `bare` cells kept in `taps`.
    fn tapped(&self, cells: &[Block], bare: &[usize]) -> Vec<bool> {
        let mut t = vec![false; cells.len()];
        bare.iter().filter(|&&i| self.elec.taps.contains_key(&key(cells[i]))).for_each(|&i| t[i] = true);
        t
    }

    /// What bare cell b leaks to ground now ([draft]): `power::SHORT_W` touching water on any face, `power::LEAK_W` in rain open
    /// to the sky, else 0. `rained`: whether it rains, by weather column, and `made`: the columns' generated
    /// water, kept for the step (one look a column).
    /// shortcut: a wet block (mud, a soaked log) does not count, only water standing beside it; until blocks keep wetness.
    fn leak_of(&self, b: Block, rained: &mut HashMap<(u16, usize), bool>, made: &mut engine::world::FxMap<engine::liquid::Col, engine::liquid::MadeWater>) -> f64 {
        let w = &self.world;
        if w.water_beside(b, made) {
            power::SHORT_W
        } else if self.raining(b, rained) && engine::fire::open_sky(w, b) {
            power::LEAK_W
        } else {
            0.0
        }
    }

    /// Whether it rains on cell b's weather column now (over 0.1 mm an hour), looked up once a column and kept in `rained`.
    fn raining(&self, b: Block, rained: &mut HashMap<(u16, usize), bool>) -> bool {
        let col = match self.weather.as_ref().filter(|_| b.body == 0) {
            Some(wx) => wx.column(self.world.bodies[0].dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5)),
            None => 0,
        };
        *rained.entry((b.body, col)).or_insert_with(|| self.rain_on(b) > 0.1)
    }

    /// The rain on cell b now, mm an hour: the air's (as `burn` takes it), or a forced weather's where there is no air grid (a test's).
    pub(super) fn rain_on(&self, b: Block) -> f64 {
        if b.body != 0 {
            return 0.0;
        }
        let Some(wx) = self.weather.as_ref() else { return self.force.map_or(0.0, |f| f.rain as f64) };
        let b0 = &self.world.bodies[0];
        let d = b0.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5);
        let sea = b0.sea.map_or(b0.radius, |s| b0.layer_r(s));
        let h = wx.here(d, b0.layer_r(b.pos.z as f64) - sea);
        self.force.map_or(h, |f| f.here(h, wx.view().theta[wx.column(d)])).rain as f64
    }

    /// What cell b leaks to ground at the last step, W ([draft]); 0 for a dry or coated one.
    pub fn leak_at(&self, b: Block) -> f64 {
        let Some(net) = self.elec.nets.as_ref().and_then(|n| n.iter().find(|n| n.cells.contains(&b))) else { return 0.0 };
        net.taps.iter().find(|t| net.cells[t.0] == b).map_or(0.0, |t| t.1)
    }

    /// Every tick a twentieth of the panels look at the sun; once a second every network steps over the world time
    /// since the last step (a time warp's too): its panels' and dynamos' power, its lamps lit or not by the share it
    /// served, its stores charged or drawn, its runs' flows and loss, and the share it asks of its dynamos next.
    pub(super) fn power(&mut self, changed: &mut Vec<(Block, u16)>) {
        if self.elec.machines.is_empty() {
            self.elec.bodies.clear();
            self.lifts.iter_mut().for_each(|l| l.power = 0.0);
            return;
        }
        let hz = TICK_HZ as u64;
        let now = self.tick % hz;
        let panel = |m: u16| MACHINES.of(m).is_some_and(|m| matches!(m.kind, Kind::Panel { .. }));
        // (by its place, not its turn in the list: that shifts with every machine set down before it)
        let turn = |k: &PileKey| (k.2 as i64 + 7 * k.3 as i64 + 3 * k.4 as i64).rem_euclid(hz as i64) as u64;
        let looked: Vec<Block> = self.elec.machines.iter().filter(|m| turn(m.0) == now && panel(*m.1)).map(|m| unkey(*m.0)).collect();
        for b in looked {
            if self.world.loaded(b.body as usize) && panel(self.world.block(b)) {
                self.look(b);
            }
        }
        // (only the step needs the networks. One edit's build falls some ticks before the step; edits at every tick, robots at a blueprint, make it stale
        // again and the step builds too: twice a second at most)
        if now == hz - BUILDS_BEFORE || now == 0 {
            self.power_nets();
        }
        if now != 0 {
            return;
        }
        let mut nets = self.elec.nets.take().unwrap_or_default();
        // (the first step after a start or a load only sets the clock: none of the time before it is credited)
        let first = self.elec.t.is_nan();
        let t0 = self.elec.t;
        let dt = self.world.time - t0;
        self.elec.t = self.world.time;
        // A step longer than SUB (a warp's, a /time jump) is credited whole, in sub-steps each taking the sun at its
        // middle (bug hunt S12), at most MAX_SUB. Sun direction and flux once a sub-step per body; a panel's shade is
        // its last look while the sun was up. shortcut: a shade changing with the sun's path is the last look's all
        // step.
        let n = if dt <= SUB { 1 } else { (dt / SUB).ceil().min(MAX_SUB) as usize };
        let h = dt / n as f64;
        let mut suns: HashMap<u16, Vec<(glam::DVec3, f64)>> = HashMap::new();
        if first || !(dt > 0.0) {
            self.elec.nets = Some(nets);
            return;
        }
        // the share of this step that passed for the shafts and the machines' work, which a time warp does not hurry: past it a dynamo keeps the
        // machines and the cables served but charges no store, and a machine draws nothing
        let real = (hz as f64 * self.dt / dt).min(1.0);
        let mut stale = false;
        self.elec.turbines.clear();
        self.elec.metered.clear();
        // the heaters and vent fans at work, what each drew in the step (W) and the share it got ([draft])
        let mut deeds: Vec<(Block, power::Does, f64)> = Vec::new();
        // the breakers past their rating ([draft])
        let mut trips: Vec<(Block, u16)> = Vec::new();
        // (the blocks that trip, upright: the cells checked against them before any row is looked up)
        let breakers: Vec<u16> = MACHINES.rows.iter().filter(|m| m.trips.is_some()).flat_map(|m| m.blocks()).collect();
        // a lift's ride draws on the network at its base (ADR 0496 amended, [draft]); one at no network has no power
        let ride_w = match MACHINES.of(BLOCKS.id("lift")).map(|r| r.kind) {
            Some(Kind::Use { watts, .. }) => watts,
            _ => 0.0,
        };
        let mut rides: Vec<Option<usize>> = vec![None; self.lifts.len()];
        self.cool.drawn.clear();
        // a lift's car is lit by its base's network, the one its ride draws on ([draft]): each network's share, then the cars
        let (mut net_shares, mut cars) = (Vec::new(), Vec::new());
        self.lifts.iter_mut().for_each(|l| l.power = 0.0);
        let (mut rained, mut made_water) = (HashMap::new(), Default::default());
        for (ni, net) in nets.iter_mut().enumerate() {
            // ([draft], Electric step 2) its wet bare cells, each kept a node of its graph while wet and `DRY_S` after: one newly wet
            // in a run makes this network's graph again now, so its leak is drawn at this step
            let mut wet = Vec::new();
            let mut again = false;
            for &i in &net.bare {
                let w = self.leak_of(net.cells[i], &mut rained, &mut made_water);
                if w > 0.0 {
                    self.elec.taps.insert(key(net.cells[i]), self.world.time);
                    again |= matches!(net.graph.at[i], At::Run(_));
                    wet.push((i, w));
                }
            }
            if again {
                match net.cells.iter().map(|&b| MACHINES.of(self.world.block(b)).map(|m| m.kind)).collect::<Option<Vec<Kind>>>() {
                    Some(kinds) => {
                        net.graph = power::Graph::tapped(&net.cells, &kinds, &self.tapped(&net.cells, &net.bare), &net.spans);
                        net.flow = vec![0.0; net.graph.edges.len()];
                        self.elec.builds += 1;
                    }
                    // (a machine gone by no edit this server saw: all are built again before the next step)
                    None => stale = true,
                }
            }
            let g = &net.graph;
            // (each machine cell is a node: only cable is ever in a run)
            let node = |i: usize| match g.at[i] {
                At::Node(n) => n,
                _ => 0,
            };
            let fridge = BLOCKS.id("fridge");
            let mut by_shaft = 0.0;
            let (mut want, mut stores, mut lamps, mut panels) = (0.0, Vec::new(), Vec::new(), Vec::new());
            let (mut dynamos, mut works, mut full) = (Vec::new(), Vec::new(), 0.0);
            // (for a screen, [draft]: each user's want and each source's power by its row's block, W; a dynamo's at the share asked)
            let (mut users, mut sources, mut turning): (Vec<(u16, f64)>, Vec<(u16, f64)>, Vec<(u16, f64)>) = (Vec::new(), Vec::new(), Vec::new());
            // by node: the panels' power at their last look, the dynamos' and the machines' want, W
            let (mut sun_at, mut turned, mut uses) = (vec![0.0; g.nodes], vec![0.0; g.nodes], vec![0.0; g.nodes]);
            // what they leak, by node
            let mut leaks = vec![0.0; g.nodes];
            for &(i, w) in &wet {
                if let At::Node(nd) = g.at[i] {
                    leaks[nd] += w;
                }
            }
            let leak_w: f64 = leaks.iter().sum();
            // the meter's readings ([draft]): each machine's key, its W before the share, and what scales it (0 none, 1 the share, 2 the dynamos')
            let mut meter: Vec<(PileKey, f64, u8)> = Vec::new();
            for (i, &b) in net.cells.iter().enumerate() {
                let m = self.world.block(b);
                let Some(row) = MACHINES.of(m) else {
                    stale = true;
                    continue;
                };
                match row.kind {
                    // (told to stand still by a signal: it asks nothing and gets nothing)
                    Kind::Use { .. } if self.told_to_wait(key(b)) => {
                        self.elec.shares.remove(&key(b));
                    }
                    Kind::Panel { .. } => {
                        panels.push((node(i), b));
                        let w = match self.elec.sun.get(&key(b)) {
                            Some(&w) => w,
                            None => self.look(b),
                        };
                        sun_at[node(i)] += w;
                        sources.push((row.block, w));
                        meter.push((key(b), w, 0));
                    }
                    Kind::Store { capacity, rate } => stores.push((key(b), node(i), Store { energy: self.elec.stored.get(&key(b)).copied().unwrap_or(0.0), capacity, rate })),
                    // what its shaft gives it at the share it is asked for (ADR 0438); what it could give at its shaft's rate now
                    Kind::Dynamo { watts } => {
                        dynamos.push(key(b));
                        // (one whose load follows its speed, the boiler's generator, takes its torque times its rate: its watts by rate squared, ADR 0434)
                        // (a steam turbine, a dynamo with no shaft, by the share of its fire's full steam its boiler boiled: [draft])
                        // (on a wall two boilers share, both: [draft])
                        // (a generator that burns its own fuel, by its fire's heat and its casing's; a steady one always: [draft])
                        let fired = RECIPES.furnace(m).filter(|d| d.generates).map(|d| self.furnaces.get(&key(b)).map_or(0.0, |f| f.gives(d)) * self.drawn_share(b, m));
                        if fired.is_some() {
                            // (its working light, and what warms a reactor's casing: `cooling`)
                            self.cool.drawn.insert(key(b), fired.unwrap_or(0.0) * self.elec.asked(key(b)));
                        }
                        let own = if row.steady { Some(1.0) } else { fired };
                        let boilers: Vec<Block> = if own.is_none() && engine::shaft::SHAFTS.of(m).is_none() { self.engines_at(b).collect() } else { Vec::new() };
                        self.elec.turbines.extend(boilers.iter().map(|h| (key(b), key(*h))));
                        // (each boiler's turbines share its steam alike: the review; one on two boilers turns on its part of each, at most its full rate)
                        let d = if let Some(d) = own {
                            d
                        } else if let Some(r) = self.reactor(b, m) {
                            // (a reactor, [draft]: by the fuel in it and its heat; its casing warms by what it is asked for: `luna`)
                            self.cool.drawn.insert(key(b), r * self.elec.asked(key(b)));
                            r
                        // (a rectenna by the share of a power satellite's beam it gets, [draft]: `space`)
                        } else if crate::space::is_rectenna(m) {
                            self.beam(key(b))
                        // (a flux mast by the giant's field that sweeps over it: `jupiter`)
                        } else if crate::jupiter::is_mast(m) {
                            self.mast(b)
                        // (a geyser turbine by its share of the geyser it stands on, ADR 0652: `geysers`)
                        } else if crate::geysers::is_turbine(m) {
                            self.geyser_share(b)
                        // (a vent turbine by its share of the hot vent it stands by: `europa`)
                        } else if crate::europa::is_turbine(m) {
                            self.vent_share(b)
                        } else if boilers.is_empty() {
                            self.shafts.drive(key(b)) as f64
                        } else {
                            boilers.iter().map(|&h| self.steam_boiled(key(h)).unwrap_or(0.0) / self.turbines_on(h) as f64).sum::<f64>().min(1.0)
                        };
                        let follows = matches!(engine::shaft::SHAFTS.of(m).map(|p| p.kind), Some(engine::shaft::Kind::Load { follows: true, .. }));
                        let can = watts * if follows { d * d } else { d };
                        full += can;
                        // (at the share its shaft carried since the last step: a share asked now loads its shaft from the next tick)
                        turned[node(i)] += can * self.elec.asked(key(b));
                        turning.push((row.block, can * self.elec.asked(key(b))));
                        meter.push((key(b), can * self.elec.asked(key(b)), 2));
                    }
                    // a machine with works draws only while it has one to do; an engine of a shaft (the electric motor) while its line has work
                    // (and a mining drill, while it has rock ahead, [draft])
                    // (and an electric pump while it has water and somewhere to put it, [draft]: `boilers`)
                    Kind::Use { watts, .. } if RECIPES.furnace(m).is_some() || motor(m) || crate::drills::mine_way(m).is_some() || crate::boilers::electric_pump(m) => {
                        self.elec.shares.remove(&key(b));
                        // (a shaft machine its shaft already turns at its full rate draws nothing by wire too: the review of ADR 0484)
                        // (a vacuum pump draws too while a machine beside it wants its vacuum, [draft]: `cooling`)
                        let wants = RECIPES.furnace(m).is_some_and(|d| d.stands.is_none_or(|p| p.drive(&self.world, b).is_some()) && self.furnaces.get(&key(b)).is_some_and(|f| f.wants(d, &RECIPES).is_some())) || self.mine_next(b).is_some() || self.pump_serves(b) || crate::boilers::electric_pump(m) && self.pumps_now(b);
                        if motor(m) && self.shafts.busy(key(b)) || wants && self.shafts.drive(key(b)) < 1.0 {
                            // (a hot casing slows it, and one waiting on its vacuum draws nothing, [draft])
                            let watts = watts * self.drawn_share(b, m) * if RECIPES.furnace(m).is_some() || crate::drills::mine_way(m).is_some() { self.geared(b) as f64 } else { 1.0 };
                            want += watts * real;
                            // (what a shaft turns and no cable reaches asks for no power)
                            if engine::shaft::SHAFTS.of(m).is_some() && !motor(m) && net.cells.len() == 1 {
                                by_shaft += watts * real;
                            }
                            uses[node(i)] += watts * real;
                            works.push((key(b), engine::belt::runs(m).is_some()));
                            users.push((row.block, watts * real));
                            meter.push((key(b), watts * real, 1));
                        }
                    }
                    // a regolith harvester while it has dust to strip and room for it, a mass driver while it charges a shot, a quarry or a borer while
                    // it has rock ([draft]: `luna`, `diggers`)
                    Kind::Use { watts, .. } if crate::luna::is_harvester(m) || crate::luna::is_driver(m) || crate::diggers::is_digger(m) => {
                        self.elec.shares.remove(&key(b));
                        if if crate::luna::is_driver(m) { self.shot_charges(b) } else if crate::luna::is_harvester(m) { self.strip_next(b) } else { self.dig_next(b) } {
                            let watts = if crate::diggers::is_digger(m) { watts * self.geared(b) as f64 } else { watts };
                            want += watts * real;
                            uses[node(i)] += watts * real;
                            works.push((key(b), engine::belt::runs(m).is_some()));
                            users.push((row.block, watts * real));
                            meter.push((key(b), watts * real, 1));
                        }
                    }
                    // a space elevator by its stage, while its flywheels are short of full ([draft]: `elevator`)
                    Kind::Use { watts, .. } if engine::tether::is_elevator(m) => {
                        self.elec.shares.remove(&key(b));
                        if let Some(d) = self.elevator_draw(b) {
                            want += watts * d * real;
                            uses[node(i)] += watts * d * real;
                            works.push((key(b), engine::belt::runs(m).is_some()));
                            users.push((row.block, watts * d * real));
                            meter.push((key(b), watts * d * real, 1));
                        }
                    }
                    // An air liquefier draws while a tank has room, as a working machine [draft]; a weather station
                    // always (its share is whether it reads) and a shredder [draft]; an air filter [draft: `cooling`] and a habitat air unit
                    // and a cargo catcher [draft: `luna`] too, a drone's console and dock, an electric or station rail [draft: `carts`]; an oil derrick while it
                    // bores or pumps ADR 0627; a rover charger while a rover near it is not full; a bucket elevator while it has something to lift ADR 0627.
                    Kind::Use { watts, .. } if crate::instruments::is_liquefier(m) || crate::instruments::is_station(m) || crate::space::is_control(m) || crate::cooling::is_filter(m) || crate::luna::is_habitat(m) || crate::luna::is_catcher(m) || crate::oil::is_derrick(m) || crate::drones::draws(m) || engine::rail::wired(m) || crate::goods::is_elevator(m) || crate::rovers::is_charger(m) || engine::belt::shreds(m) => {
                        self.elec.shares.remove(&key(b));
                        if crate::instruments::is_station(m) || crate::space::is_control(m) || crate::cooling::is_filter(m) || crate::luna::is_habitat(m) || crate::luna::is_catcher(m) || crate::drones::draws(m) || engine::rail::wired(m) || engine::belt::shreds(m) || if crate::rovers::is_charger(m) { self.charges_rover(b) } else if crate::goods::is_elevator(m) { self.elevates(b) } else if crate::oil::is_derrick(m) { self.derrick_works(b) } else { self.liquefies(b) } {
                            want += watts * real;
                            uses[node(i)] += watts * real;
                            works.push((key(b), engine::belt::runs(m).is_some()));
                            users.push((row.block, watts * real));
                            meter.push((key(b), watts * real, 1));
                        }
                    }
                    // a robot station ([draft]) while its store has room
                    Kind::Use { watts, .. } if engine::robots::is_station(m) => {
                        self.elec.shares.remove(&key(b));
                        if self.bots.wants_power(key(b), watts) {
                            want += watts * real;
                            uses[node(i)] += watts * real;
                            works.push((key(b), engine::belt::runs(m).is_some()));
                            users.push((row.block, watts * real));
                            meter.push((key(b), watts * real, 1));
                        }
                    }
                    // a heater or a vent fan ([draft]): draws always on its network, as a machine at work (its `working` light);
                    // a charging bench only while a pack or a suit in it is short of full
                    Kind::Use { watts, .. } if row.does.is_some() => {
                        self.elec.shares.remove(&key(b));
                        if row.does != Some(power::Does::Charge) || self.charging(b) {
                            want += watts * real;
                            uses[node(i)] += watts * real;
                            works.push((key(b), engine::belt::runs(m).is_some()));
                            users.push((row.block, watts * real));
                            meter.push((key(b), watts * real, 1));
                            deeds.push((b, row.does.unwrap(), watts * real));
                        }
                    }
                    Kind::Use { watts, lit } => {
                        // (a lift's car: a standby trickle that keeps it lit while its network gives power; a ride draws at its base)
                        // (a fridge holding liquid nitrogen is kept cold by it and draws nothing, [draft])
                        let watts = if crate::lifts::is_lift(m) { crate::lifts::STANDBY_W } else if self.fridge_cold(b) { 0.0 } else { watts };
                        want += watts;
                        uses[node(i)] += watts;
                        meter.push((key(b), watts, 1));
                        // (a riding car is listed once, by its ride on its base's network: not "2 x lift")
                        if !self.lifts.iter().any(|l| l.at == b) {
                            users.push((row.block, watts));
                        }
                        if crate::lifts::is_lift(m) {
                            cars.push((b, m, row.block, lit));
                        } else {
                            lamps.push((b, m, row.block, lit));
                        }
                    }
                    Kind::Wire { .. } => {}
                }
                for (r, l) in rides.iter_mut().zip(&self.lifts) {
                    // (never a car's own network: one alone over its base has none to give, and it would wait for ever)
                    if r.is_none() && !crate::lifts::is_lift(m) && crate::lifts::touching(l.base).any(|t| t == b) {
                        *r = Some(ni);
                        want += ride_w;
                        users.push((BLOCKS.id("lift"), ride_w));
                        // (a cable in a run: the run's end, which takes it near enough for the flow)
                        uses[match g.at[i] { At::Run(e) => g.edges[e].a, _ => node(i) }] += ride_w;
                    }
                }
            }
            // each sub-step's panels' power by node: their last look's, or under a warp the sun through the step
            let mut made_k = vec![sun_at; n];
            if n > 1 {
                made_k.iter_mut().for_each(|m| m.fill(0.0));
                for &(nd, b) in &panels {
                    let sun = suns.entry(b.body).or_insert_with(|| (0..n).map(|k| power::sun_at(&self.world, b.body as usize, t0 + (k as f64 + 0.5) * h)).collect());
                    let up = power::up_of(&self.world, b);
                    let clear = match self.elec.clear.get(&key(b)) {
                        Some(&c) => c,
                        // (never looked at with the sun up: one march, toward the step's highest sun)
                        None => sun.iter().max_by(|x, y| x.0.dot(up).total_cmp(&y.0.dot(up))).is_none_or(|x| x.0.dot(up) <= 0.0 || power::sees(&self.world, b, x.0)),
                    };
                    let Some(row) = MACHINES.of(self.world.block(b)) else { continue };
                    for (m, (dir, flux)) in made_k.iter_mut().zip(sun.iter()) {
                        let cos = dir.dot(up);
                        m[nd] += row.watts(*flux, cos, clear && cos > 0.0);
                    }
                }
            }
            let mut s: Vec<Store> = stores.iter().map(|x| x.2).collect();
            let turned_w: f64 = turned.iter().sum();
            let (mut share, mut panels_w) = (1.0, 0.0);
            let (mut last, mut last_tf) = (power::Ledger::default(), 0.0);
            for made_n in &made_k {
                panels_w = made_n.iter().sum::<f64>();
                let cap = turned_w.min((want + net.lost - panels_w).max(0.0) + turned_w * real);
                let tf = if turned_w > 0.0 { cap / turned_w } else { 0.0 };
                let made = panels_w + cap;
                // One solve a sub-step: the pool without loss (on a copy of the stores) says what each node puts in or
                // takes out; the graph gives flows and loss; the pool serves the loss beside the machines' want.
                let mut dry = s.clone();
                let (sh, l) = power::step(made, want + leak_w, 0.0, &mut dry, h);
                let give = if l.made > 0.0 { 1.0 - l.spilled / l.made } else { 0.0 };
                // (a run's flow is so what the machines beyond it take, without its own loss; short, the ledger books the
                // loss at the pool's share, while `lost` keeps all of it as the next step's demand)
                let mut p: Vec<f64> = (0..g.nodes).map(|j| (made_n[j] + turned[j] * tf) * give - (uses[j] + leaks[j]) * sh).collect();
                for ((_, nd, _), (a, b)) in stores.iter().zip(s.iter().zip(&dry)) {
                    p[*nd] += (a.energy - b.energy) / h;
                }
                net.flow = g.solve(&p);
                net.lost = g.edges.iter().zip(&net.flow).map(|(e, f)| e.loss(*f)).sum::<f64>() + leak_w;
                let (sh, l) = power::step(made, want, net.lost, &mut s, h);
                share = sh;
                (last, last_tf) = (l, tf * give);
                let led = &mut self.elec.ledger;
                for (a, b) in [(&mut led.made, l.made), (&mut led.drawn, l.drawn), (&mut led.used, l.used), (&mut led.lost, l.lost), (&mut led.charged, l.charged), (&mut led.spilled, l.spilled)] {
                    *a += b;
                }
            }
            for ((k, _, was), st) in stores.iter().zip(&s) {
                self.elec.stored.insert(*k, st.energy);
                meter.push((*k, (st.energy - was.energy).abs() / dt, 0));
            }
            for (k, w, by) in meter {
                // (a machine at work not drawing this step reads none: it is not in `meter`, so its old reading is dropped below)
                self.elec.metered.insert(k, w * [1.0, share, last_tf][by as usize]);
            }
            // (each machine at the share it works at: the network's, slowed by its heat, its vacuum and its air, [draft]: `cooling`)
            let worked: Vec<(PileKey, f32, bool)> = works.into_iter().map(|(k, belt)| (k, share as f32 * if belt { 1.0 } else { self.work_share(unkey(k)) as f32 }, belt)).collect();
            // (not a belt: its 10 W warm nothing, and there are thousands)
            let drawn: Vec<(PileKey, f64)> = worked.iter().filter(|w| !w.2).map(|&(k, ..)| (k, share * self.drawn_share(unkey(k), self.world.block(unkey(k))))).collect();
            self.cool.drawn.extend(drawn);
            self.elec.shares.extend(worked.into_iter().map(|w| (w.0, w.1)));
            // a short fizzes while current flows into it, at most `FIZZ` a network a second
            if share > 0.0 {
                for &(i, _) in wet.iter().filter(|t| t.1 >= power::SHORT_W).take(FIZZ) {
                    self.events.push(Event::Cable { at: net.cells[i], melted: false });
                }
            }
            net.taps = wet;
            net_shares.push(share);
            for (l, r) in self.lifts.iter_mut().zip(&rides) {
                if *r == Some(ni) {
                    l.power = share;
                }
            }
            net.solved = true;
            net.share = (want > 0.0).then_some(share);
            // what a screen on it shows ([draft])
            let name = |m: u16| BLOCKS.get(m).map_or_else(String::new, |d| d.name.clone());
            let named = |v: Vec<(u16, f64)>, by: f64| v.into_iter().map(|(m, w)| (name(m), w * by)).collect::<Vec<_>>();
            let mut from = named(sources, 1.0);
            from.extend(named(turning, last_tf));
            net.wants = want - by_shaft + net.lost;
            net.users.clear();
            for &(m, w) in users.iter().filter(|u| u.1 * share > 0.0) {
                let u = net.users.entry(m).or_default();
                (u.0, u.1) = (u.0 + 1, u.1 + w * share);
            }
            net.reading = power::Reading {
                made: (last.made / h) as f32,
                drawn: ((last.used + last.lost) / h) as f32,
                stored: s.iter().map(|x| x.energy).sum::<f64>() as f32,
                capacity: s.iter().map(|x| x.capacity).sum::<f64>() as f32,
                charging: ((last.charged - last.drawn) / h) as f32,
                users: power::top(&named(users, share)),
                sources: power::top(&from),
                history: Vec::new(),
                ..Default::default()
            };
            if self.tick.is_multiple_of(power::SAMPLE_S * hz) {
                for &b in &net.cells {
                    if BLOCKS.get(self.world.block(b)).is_some_and(|d| d.window.as_deref() == Some("screen")) {
                        let q = self.elec.screens.entry(key(b)).or_default();
                        q.push_back((net.reading.made, net.reading.drawn));
                        while q.len() > power::HISTORY {
                            q.pop_front();
                        }
                    }
                }
            }
            // a breaker past its rating at this step trips ([draft]): in a run its edge's flow, at a node (a junction) all that
            // flows into it from its runs
            for &i in &net.breakers {
                let b = net.cells[i];
                let m = self.world.block(b);
                if !breakers.contains(&BLOCKS.get(m).map_or(m, |d| d.upright())) {
                    continue;
                }
                let Some((most, _)) = MACHINES.of(m).and_then(|m| m.trips) else { continue };
                let through = match g.at[i] {
                    At::Run(e) => net.flow[e].abs(),
                    At::Node(n) => g.edges.iter().zip(&net.flow).map(|(e, f)| if e.b == n { f.max(0.0) } else if e.a == n { (-f).max(0.0) } else { 0.0 }).sum(),
                    At::Idle => 0.0,
                };
                if through > most {
                    trips.extend(tripped(m).map(|to| (b, to)));
                }
            }
            // What the network asks of its dynamos next step: its machines' want, its runs' loss, and what its stores
            // can take in a second, less its panels' make, over what shafts can give now. Shafts answer late, so they
            // are asked `MARGIN` more; the surplus charges a store or is spilled.
            let room: f64 = s.iter().map(|x| x.rate.min(x.capacity - x.energy).max(0.0)).sum();
            let need = want + net.lost + room - panels_w;
            let ask = if need <= 0.0 { 0.0 } else if full > 0.0 { (need * (1.0 + MARGIN) / full).min(1.0) } else { 1.0 };
            for k in dynamos {
                if ask > 0.0 {
                    self.elec.asked.insert(k, ask);
                } else {
                    self.elec.asked.remove(&k);
                }
            }
            // a lamp dark, dim or lit by the share (ADR 0442)
            for (b, m, dark, lit) in lamps {
                // (a fridge keeps ice by its share: `melt_ice`)
                if m == fridge {
                    if share > 0.0 { self.elec.cold.insert(key(b)) } else { self.elec.cold.remove(&key(b)) };
                }
                // (a turned one, a screen: judged as its row, and kept turned)
                let (base, k) = turn_of(m);
                let to = twin_of(lamp_block(share, base, dark, lit), k);
                if to != m {
                    self.world.set_block(b, to);
                    changed.push((b, to));
                }
            }
        }
        for (b, m, dark, lit) in cars {
            let base = crate::lifts::base(&self.world, b);
            // (the car itself counts only standing at its base)
            let on = |c: Block| (c != b || base == b) && crate::lifts::touching(base).any(|t| t == c);
            let share = nets.iter().zip(&net_shares).find(|(n, _)| n.cells.iter().any(|&c| on(c))).map_or(0.0, |x| *x.1);
            let to = lamp_block(share, m, dark, lit);
            if to != m {
                self.world.set_block(b, to);
                changed.push((b, to));
            }
        }
        // (a cell dry `DRY_S` leaves its graph at the next build, whatever makes it)
        let now = self.world.time;
        self.elec.taps.retain(|_, t| now - *t < DRY_S);
        let melted = self.heat_cables(&nets, real * dt, changed);
        for &(b, to) in &trips {
            self.world.set_block(b, to);
            changed.push((b, to));
            self.elec.forget(key(b));
            self.recheck_spans(b);
        }
        let mut kept = engine::world::Gaps::default();
        let watched = super::gas::Watched::new(&self.clients);
        for (b, does, watts) in deeds {
            let share = self.elec.share(key(b)) as f64;
            if share > 0.0 && matches!(does, power::Does::Heat) {
                let g = self.world.ground_kept(std::mem::take(&mut kept));
                let follows = watched.follows(&self.world, &g, b);
                kept = g.kept.map(std::cell::RefCell::into_inner).unwrap_or_default();
                if !follows {
                    continue;
                }
            }
            if share > 0.0 {
                self.deed(b, does, watts * share * dt, &mut kept);
            }
        }
        // (a machine's work is not hurried by a warp and its lamps are: such a step's watts would say little)
        if real > 0.9 {
            self.elec.bodies = Power::sum_up(&nets);
        }
        // (a machine gone by no edit this server saw, a cable melted or a breaker tripped: the networks are built again before the next step)
        self.elec.nets = if stale || melted || !trips.is_empty() { None } else { Some(nets) };
    }

    /// What a heater or a vent fan at `b` does with `joules` drawn over the step ([draft]). A heater gives them to the air of the
    /// open cells beside it, shared alike (the near gas, ADR 0254: a shut room keeps it, the open air stirs it back to rest). A
    /// vent fan pushes the air behind it (against its turn) out of its front: half a cubic metre a second at its full draw,
    /// with what that air holds over the air at rest (smoke, CO2, heat).
    /// `kept`: the columns' gaps asked by the deeds before it in this step.
    /// shortcut: the fan's flow is a share of the cell behind it moved, not a face's speed in the gas's own step.
    pub(super) fn deed(&mut self, b: Block, does: power::Does, joules: f64, kept: &mut engine::world::Gaps) {
        let g = self.world.ground_kept(std::mem::take(kept));
        let col = |c: Block| (World::col(c), c.pos.z);
        match does {
            power::Does::Heat => {
                let open: Vec<Block> = engine::fire::beside(&self.world, b).filter(|c| self.gas.o2_share(&g, World::col(*c), c.pos.z, false).is_some()).collect();
                for c in &open {
                    self.gas.heat(&g, World::col(*c), c.pos.z, joules / open.len() as f64);
                }
            }
            power::Does::Vent => {
                let Some(row) = MACHINES.of(self.world.block(b)) else { return };
                let Kind::Use { watts, .. } = row.kind else { return };
                let t = engine::edit::TURNS[BLOCKS.get(self.world.block(b)).map_or(0, |d| d.turn as usize)];
                let d = glam::IVec3::new(t[0], t[1], 0);
                let (from, to) = (Block { pos: b.pos - d, ..b }, Block { pos: b.pos + d, ..b });
                self.gas.blow(&g, col(from), col(to), (0.5 * joules / watts).min(1.0));
            }
            // (its belt turns: `Server::shafts` tells it at its share)
            power::Does::Carry => {}
            power::Does::Charge => {
                // (whole joules into a pack, any part into a suit; the part of one left over waits for the next step, the review)
                let rest = self.elec.charge_rest.entry(key(b)).or_insert(0.0);
                *rest += joules;
                for st in self.chests.get_mut(&key(b)).into_iter().flatten().flatten() {
                    *rest -= items::charge(st, *rest);
                }
                // (full packs take nothing more: what is over a joule is lost, as a charger's heat)
                *rest = rest.min(1.0);
            }
        }
        *kept = g.kept.map(std::cell::RefCell::into_inner).unwrap_or_default();
    }

    /// Whether the charging bench at `b` holds a battery pack or a suit short of full ([draft]): it draws only then.
    pub(super) fn charging(&self, b: Block) -> bool {
        self.chests.get(&key(b)).is_some_and(|v| v.iter().flatten().any(|st| items::battery_share(*st).is_some_and(|f| f < 1.0)))
    }

    /// Each run's heat over `secs` real seconds from the flows (ADR 0440), kept by its weak cell. Smoking is an event,
    /// the cell kept for `burn`. At 1 the cell is air as this tick's edit: the cable destroyed (ADR 0441), nothing
    /// booked. Whether any melted.
    fn heat_cables(&mut self, nets: &[Net], secs: f64, changed: &mut Vec<(Block, u16)>) -> bool {
        // each weak cell's worst x over the edges it limits (a junction's arms share it)
        let mut worst: BTreeMap<PileKey, f64> = BTreeMap::new();
        for net in nets {
            for (e, f) in net.graph.edges.iter().zip(&net.flow) {
                let Some(w) = e.weak.map(|i| net.cells[i]) else { continue };
                let x = worst.entry(key(w)).or_insert(0.0);
                *x = x.max(f.abs() / e.carries);
            }
        }
        let (mut heat, mut melted) = (BTreeMap::new(), Vec::new());
        self.elec.hot.clear();
        for (k, x) in worst {
            let w = unkey(k);
            // (dug by no edit this server saw)
            if !matches!(MACHINES.of(self.world.block(w)).map(|m| m.kind), Some(Kind::Wire { .. })) {
                continue;
            }
            let h = self.elec.heat.get(&k).copied().unwrap_or(0.0) + secs * if x > 1.0 { (x * x - 1.0) / HEATS } else { -1.0 / COOLS };
            if h >= 1.0 {
                melted.push(w);
            } else if h > 0.0 {
                heat.insert(k, h);
                if h >= SMOKES {
                    self.events.push(Event::Cable { at: w, melted: false });
                    self.elec.hot.push((w, h));
                }
            }
        }
        self.elec.heat = heat;
        for &w in &melted {
            self.world.set_block(w, AIR);
            changed.push((w, AIR));
            self.elec.forget(key(w));
            self.recheck_spans(w);
            self.events.push(Event::Cable { at: w, melted: true });
        }
        !melted.is_empty()
    }

    /// Panel b looks at the sun now (`power::sunlight`): its power kept, W, and returned; its shade kept while the
    /// sun is over its horizon.
    fn look(&mut self, b: Block) -> f64 {
        let Some(row) = MACHINES.of(self.world.block(b)) else { return 0.0 };
        let (flux, cos, seen) = power::sunlight(&self.world, b);
        if cos > 0.0 {
            self.elec.clear.insert(key(b), seen);
        }
        let w = row.watts(flux, cos, seen);
        self.elec.sun.insert(key(b), w);
        w
    }

    /// The charge API (a suit's battery later): up to `joules` taken now from the stores of the network the machine
    /// at `at` is in, each at most its rate over a second; what was given. 0 where no machine stands.
    pub fn draw_power(&mut self, at: Block, joules: f64) -> f64 {
        self.power_nets();
        let Some(net) = self.elec.nets.as_ref().and_then(|n| n.iter().find(|n| n.cells.contains(&at))) else { return 0.0 };
        let stores: Vec<(PileKey, Store)> = net
            .cells
            .iter()
            .filter_map(|&b| match MACHINES.of(self.world.block(b))?.kind {
                Kind::Store { capacity, rate } => Some((key(b), Store { energy: self.elec.stored.get(&key(b)).copied().unwrap_or(0.0), capacity, rate })),
                _ => None,
            })
            .collect();
        let mut s: Vec<Store> = stores.iter().map(|x| x.1).collect();
        let given = power::draw(&mut s, joules, 1.0);
        for ((k, _), new) in stores.iter().zip(&s) {
            self.elec.stored.insert(*k, new.energy);
        }
        self.elec.ledger.drawn += given;
        self.elec.ledger.used += given;
        given
    }

    /// What cable cell `b` reads at the last step (ADR 0438, 0443): its run's flow (W, unsigned), limit and loss (W),
    /// and the run's weak-cell heat, 0 to 1. A node reads its edge with the greatest flow over its limit; none for a
    /// non-cable or while networks are stale.
    pub fn cable_flow(&self, b: Block) -> Option<(f64, f64, f64, f64)> {
        let Some(Kind::Wire { carries, .. }) = MACHINES.of(self.world.block(b)).map(|m| m.kind) else { return None };
        let net = self.elec.nets.as_ref()?.iter().find(|n| n.solved && n.cells.contains(&b))?;
        let g = &net.graph;
        let x = |e: usize| net.flow[e].abs() / g.edges[e].carries;
        let worst = match g.at[net.cells.iter().position(|c| *c == b)?] {
            At::Run(e) => Some(e),
            At::Node(n) => (0..g.edges.len()).filter(|&e| g.edges[e].a == n || g.edges[e].b == n).max_by(|&p, &q| x(p).total_cmp(&x(q))),
            At::Idle => None,
        };
        let Some(e) = worst else { return Some((0.0, carries, 0.0, 0.0)) };
        let (f, edge) = (net.flow[e], &g.edges[e]);
        let heat = edge.weak.and_then(|w| self.elec.heat.get(&key(net.cells[w]))).copied().unwrap_or(0.0);
        Some((f.abs(), edge.carries, edge.loss(f), heat))
    }

    /// What machine b drew or gave at the last step and its rating, W ([draft], the meter): a use's watts, a dynamo's, a store's
    /// rate, a panel's in full sun. None for a cable or no machine.
    pub fn machine_flow(&self, b: Block) -> Option<(f64, f64)> {
        let rated = match MACHINES.of(self.world.block(b))?.kind {
            Kind::Use { watts, .. } | Kind::Dynamo { watts } => watts,
            Kind::Store { rate, .. } => rate,
            Kind::Panel { area, efficiency, .. } => engine::world::S0 * area * efficiency,
            Kind::Wire { .. } => return None,
        };
        Some((self.elec.metered.get(&key(b)).copied().unwrap_or(0.0), rated))
    }

    /// What the power overlay shows ([draft], `engine::overlay`) of every cell `far` says is near: a cable by its load, a machine by the share it
    /// gets, a source by what it gives, a store by its charge. While the networks are built anew (an edit, a cable melted) what was told, `was`, stands.
    pub(super) fn power_marks(&self, far: &dyn Fn(Block) -> Option<f64>, was: &engine::world::FxMap<(engine::overlay::Layer, Block), engine::overlay::Mark>, put: &mut dyn FnMut(f64, Block, engine::overlay::Mark)) {
        use engine::overlay::{self, Mark, Tone};
        let before = |b: Block| was.get(&(overlay::Layer::Power, b)).copied();
        let Some(nets) = &self.elec.nets else {
            for b in was.keys().filter(|k| k.0 == overlay::Layer::Power).map(|k| k.1).filter(|b| MACHINES.of(self.world.block(*b)).is_some()) {
                if let (Some(d), Some(m)) = (far(b), before(b)) {
                    put(d, b, m);
                }
            }
            return;
        };
        for net in nets {
            if !net.solved {
                for &b in &net.cells {
                    if let (Some(d), Some(m)) = (far(b), before(b)) {
                        put(d, b, m);
                    }
                }
                continue;
            }
            if !net.cells.iter().any(|b| far(*b).is_some()) {
                continue;
            }
            let g = &net.graph;
            // each node's cable is as loaded as the worst run that ends in it
            let load: Vec<f64> = g.edges.iter().zip(&net.flow).map(|(e, f)| if e.carries > 0.0 { f.abs() / e.carries } else { 0.0 }).collect();
            let mut node = vec![0.0f64; g.nodes];
            for (e, l) in g.edges.iter().zip(&load) {
                node[e.a] = node[e.a].max(*l);
                node[e.b] = node[e.b].max(*l);
            }
            // (a cable with nothing on it to give power is dead)
            let live = net.reading.made > 0.0 || net.reading.stored > 0.0;
            for (&b, at) in net.cells.iter().zip(&g.at) {
                let Some(d) = far(b) else { continue };
                let k = key(b);
                let Some(row) = MACHINES.of(self.world.block(b)) else { continue };
                // (what it drew or gave of its rating; none: it wanted none)
                let of = |rated: f64| self.elec.metered.get(&k).map(|w| if rated > 0.0 { w / rated } else { 1.0 });
                let mark = match row.kind {
                    Kind::Wire { .. } if !live => Mark::new(Tone::Idle, 0.0),
                    Kind::Wire { .. } => overlay::wire(match *at {
                        At::Node(n) => node[n],
                        At::Run(e) => load[e],
                        At::Idle => 0.0,
                    }),
                    // (by what the network gives: `shares_at` is what it works at, less for its heat or a missing vacuum)
                    Kind::Use { watts, .. } => self.elec.shares_at(k).and(net.share).or_else(|| of(watts)).map_or(Mark::new(Tone::Idle, 0.0), overlay::user),
                    Kind::Store { capacity, .. } => Mark::new(Tone::Stores, self.elec.stored.get(&k).copied().unwrap_or(0.0) / capacity),
                    Kind::Dynamo { .. } | Kind::Panel { .. } => match self.machine_flow(b) {
                        Some((w, rated)) if w > 0.0 => Mark::new(Tone::Gives, w / rated),
                        _ => Mark::new(Tone::Idle, 0.0),
                    },
                };
                put(d, b, mark);
            }
        }
    }

    /// Whether every network has been worked out since the last change to one.
    pub(super) fn nets_solved(&self) -> bool {
        self.elec.nets.as_ref().is_some_and(|n| n.iter().all(|n| n.solved))
    }

    /// The network the cable or machine at `at` is on, as the power overlay's words give it; None where there is none.
    pub(super) fn power_line(&self, at: Block) -> Option<engine::overlay::Line> {
        let b = engine::multiblocks::of(&self.world, at).unwrap_or(at);
        let net = self.elec.nets.as_ref()?.iter().find(|n| n.solved && n.cells.contains(&b))?;
        let r = &net.reading;
        let short = net.share.is_some_and(|s| s < engine::factory::SLOW as f64);
        // (two figures: the words change when the power does, not with every flicker)
        let round = |w: f32| if w > 0.0 { let p = 10f32.powi(w.log10().floor() as i32 - 1); (w / p).round() * p } else { 0.0 };
        Some(engine::overlay::Line { made: round(r.made), used: round(r.drawn), stored: (r.capacity > 0.0).then(|| (r.stored / r.capacity * 100.0).round() / 100.0), short })
    }

    /// Client i looks at cable cell `at`, or at none (`ToServer::Look`, ADR 0443): kept from any distance, one of a cell the
    /// world lacks or the one already kept ignored; its reading sent at once if there is one (`tell_cable` checks the range).
    pub(super) fn look_at_cable(&mut self, i: usize, at: Option<Block>) {
        let c = &mut self.clients[i];
        // (the look it has already: nothing to do)
        if at == c.look && c.look_span.is_none() || at.is_some_and(|b| !engine::edit::Shape::one(b).fits(&self.world)) {
            return;
        }
        (c.look, c.look_span, c.told_cable, c.told_gauge, c.told_needs, c.told_inside) = (at, None, None, None, None, None);
        self.tell_cable(i);
    }

    /// Client i looks at the pole line between `a` and `b` ([draft], `ToServer::LookSpan`): kept as a look at `a` read as that span.
    pub(super) fn look_at_span(&mut self, i: usize, a: Block, b: Block) {
        let pair = (key(a).min(key(b)), key(a).max(key(b)));
        if self.clients[i].look_span == Some((a, b)) || ![a, b].iter().all(|p| engine::edit::Shape::one(*p).fits(&self.world)) || !self.elec.spans.contains(&pair) {
            return;
        }
        // (one past reach is ignored, as a cable's is past `tell_cable`'s)
        if self.span_distance(a, b, self.clients[i].phys.pos) > REACH {
            return;
        }
        let c = &mut self.clients[i];
        (c.look, c.look_span, c.told_cable, c.told_gauge, c.told_needs, c.told_inside) = (Some(a), Some((a, b)), None, None, None, None);
        self.tell_cable(i);
    }

    /// The reading of the pole line between `a` and `b` ([draft]): its own edge of its network's graph, as `cable_flow` reads a run.
    pub fn span_flow(&self, a: Block, b: Block) -> Option<(f64, f64, f64, f64)> {
        let net = self.elec.nets.as_ref()?.iter().find(|n| n.solved && n.cells.contains(&a))?;
        let (i, j) = (net.cells.iter().position(|c| *c == a)?, net.cells.iter().position(|c| *c == b)?);
        let node = |k: usize| match net.graph.at[k] {
            At::Node(n) => Some(n),
            _ => None,
        };
        let (na, nb) = (node(i)?, node(j)?);
        // (a span's edge is the one with no cable cells between these two nodes)
        let e = (0..net.graph.edges.len()).find(|&e| {
            let x = &net.graph.edges[e];
            x.cells.is_empty() && ((x.a, x.b) == (na, nb) || (x.a, x.b) == (nb, na))
        })?;
        let (f, edge) = (net.flow[e], &net.graph.edges[e]);
        Some((f.abs(), edge.carries, edge.loss(f), 0.0))
    }

    /// The least distance from `p` to the line between poles `a` and `b`, m ([draft]).
    fn span_distance(&self, a: Block, b: Block, p: DVec3) -> f64 {
        let c = engine::lines::curve(&self.world, a, b);
        c.windows(2).map(|s| {
            let d = s[1] - s[0];
            let t = ((p - s[0]).dot(d) / d.length_squared().max(1e-12)).clamp(0.0, 1.0);
            p.distance(s[0] + d * t)
        }).fold(f64::INFINITY, f64::min)
    }

    /// Every looking client's reading after a power step (ADR 0443).
    pub(super) fn tell_cables(&mut self) {
        if self.tick.is_multiple_of(TICK_HZ as u64) {
            (0..self.clients.len()).for_each(|i| self.tell_cable(i));
        }
    }

    /// Client i's looked-at cable reading, sent when it changes and the cell is within `net::REACH` of the feet (the
    /// client aims 8 m from the eye, 12 with the longest reach). Out of range or with no reading, nothing is sent.
    fn tell_cable(&mut self, i: usize) {
        let Some(at) = self.clients[i].look else { return };
        // (a pole line, [draft]: its own reading, in range of the line, not of its pole)
        if let Some((a, b)) = self.clients[i].look_span {
            if self.span_distance(a, b, self.clients[i].phys.pos) > REACH {
                return;
            }
            let Some((f, l, loss, _)) = self.span_flow(a, b) else { return };
            let r = (f as f32, l as f32, loss as f32, 0, 0.0);
            let c = &mut self.clients[i];
            if c.told_cable != Some(r) {
                c.told_cable = Some(r);
                c.link.send(ToClient::Cable { at: a, flow: r.0, limit: r.1, loss: r.2, heat: 0, leak: 0.0 });
            }
            return;
        }
        if self.world.block_centre(at).distance(self.clients[i].phys.pos) > REACH {
            return;
        }
        // (a chest: what is in it)
        let m = self.world.block(at);
        if engine::stores::is_chest(m) {
            let name = self.labels.cells.get(&key(at)).cloned().unwrap_or_default();
            let inside = engine::stores::Inside { name, ..engine::stores::Inside::of(m, self.chests.get(&key(at)).map_or(&[], |s| s)) };
            let c = &mut self.clients[i];
            if c.told_inside.as_ref() != Some(&inside) {
                c.told_inside = Some(inside.clone());
                c.link.send(ToClient::Inside { at, inside });
            }
        }
        // (a machine's own reading, [draft]: `cooling`)
        if let Some(g) = self.gauge(at) {
            let c = &mut self.clients[i];
            if c.told_gauge != Some(g) {
                c.told_gauge = Some(g);
                c.link.send(ToClient::Gauge { at, gauge: g });
            }
        }
        // (why it stands still, as the factory overview has it)
        let why = self.stands_still(at);
        let c = &mut self.clients[i];
        if c.told_needs != why {
            c.told_needs = why;
            c.link.send(ToClient::Needs { at, why });
        }
        // (a machine, [draft]: what the meter reads of it, its watts now against its rating)
        let Some((f, l, loss, h)) = self.cable_flow(at).or_else(|| self.machine_flow(at).map(|(f, l)| (f, l, 0.0, 0.0))) else { return };
        // (rounded up: any heat reads warm)
        let r = (f as f32, l as f32, loss as f32, (h * 100.0).ceil().min(100.0) as u8, self.leak_at(at) as f32);
        let c = &mut self.clients[i];
        if c.told_cable != Some(r) {
            c.told_cable = Some(r);
            c.link.send(ToClient::Cable { at, flow: r.0, limit: r.1, loss: r.2, heat: r.3, leak: r.4 });
        }
    }

    /// What the screen at `at` shows ([draft]): its network's reading at the last step, with its own history; or why nothing: dark
    /// (no power), no Compute Box touching it, or no step yet.
    pub(super) fn screen_reading(&self, at: Block) -> Result<power::Reading, String> {
        // the space elevator's desk ([draft])
        if let Some(p) = self.elevator_panel(at) {
            return p.map(|p| power::Reading { panels: vec![p], own: true, ..Default::default() });
        }
        // a weather station's, a well's or an air liquefier's own panel ([draft])
        if let Some(p) = self.panel(at) {
            return p.map(|p| power::Reading { panels: vec![p], own: true, ..Default::default() });
        }
        if turn_of(self.world.block(at)).0 != BLOCKS.id("screen lit") {
            return Err("The screen is dark: it needs power by wire.".into());
        }
        let boxed = BLOCKS.id("compute box");
        let beside: Vec<Block> = [glam::IVec3::X, glam::IVec3::NEG_X, glam::IVec3::Y, glam::IVec3::NEG_Y, glam::IVec3::Z, glam::IVec3::NEG_Z].iter().map(|d| Block { pos: at.pos + *d, ..at }).filter(|b| self.world.block(*b) == boxed).collect();
        if beside.is_empty() {
            return Err("No Compute Box: place the screen touching one.".into());
        }
        let Some(net) = self.elec.nets.as_ref().and_then(|n| n.iter().find(|n| n.solved && n.cells.contains(&at))) else {
            return Err("Reading the network...".into());
        };
        // (the review: a box beside it counts only on its own network)
        if !beside.iter().any(|b| net.cells.contains(b)) {
            return Err("There is no Compute Box on this network: cable it in with the screen.".into());
        }
        let history = self.elec.screens.get(&key(at)).map_or_else(Vec::new, |h| h.iter().copied().collect());
        // the instruments on the network ([draft]): its stations and liquefiers, in its cells' order
        let panels = net.cells.iter().filter_map(|b| self.panel(*b)?.ok()).filter(|p| !matches!(p, engine::instruments::Panel::Well(_))).take(power::PANELS).collect();
        Ok(power::Reading { history, panels, ..net.reading.clone() })
    }

    /// Every client with a screen open is told its reading once a second ([draft]); one walked away from, or dead, closes.
    pub(super) fn tell_screens(&mut self) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let Some(at) = c.screen else { continue };
            if c.vitals.dead.is_some() || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH || BLOCKS.get(self.world.block(at)).is_none_or(|d| d.window.as_deref() != Some("screen")) {
                self.clients[i].screen = None;
                continue;
            }
            let reading = self.screen_reading(at);
            self.clients[i].link.send(ToClient::Screen { at, open: false, reading });
        }
    }

    /// The energy every store holds now, J.
    pub fn stored_energy(&self) -> f64 {
        self.elec.stored.values().sum()
    }

    /// Every store's charge, J, by its cell: what a save keeps (ADR 0438).
    pub(super) fn charges(&self) -> Vec<(Block, f64)> {
        self.elec.stored.iter().filter(|c| *c.1 > 0.0).map(|(k, j)| (unkey(*k), *j)).collect()
    }

    /// A save's charges, after its edits are noted: each into its store, at most its capacity. A restored charge is no
    /// flow, so the ledger books none of it; a charge in a non-store cell is dropped.
    pub(super) fn restore_charges(&mut self, charge: &[(Block, f64)]) {
        let e = &mut self.elec;
        for &(b, j) in charge.iter().filter(|c| c.1.is_finite() && c.1 > 0.0) {
            let k = key(b);
            if let Some(Kind::Store { capacity, .. }) = e.machines.get(&k).and_then(|&m| MACHINES.of(m)).map(|r| r.kind) {
                e.stored.insert(k, j.min(capacity));
            }
        }
    }

    /// Every hot cable's heat by its weak cell: what a save keeps (ADR 0441).
    pub(super) fn cable_heats(&self) -> Vec<(Block, f64)> {
        self.elec.heat.iter().map(|(k, h)| (unkey(*k), *h)).collect()
    }

    /// A save's cables' heat, after its edits are noted: a heat whose cell is no cable now is dropped. The load's first
    /// step only sets the clock, so a heat kept waits for the networks to be built and stepped (ADR 0441).
    pub(super) fn restore_cable_heat(&mut self, heat: &[(Block, f64)]) {
        let e = &mut self.elec;
        for &(b, h) in heat.iter().filter(|c| c.1.is_finite() && c.1 > 0.0) {
            if let Some(Kind::Wire { .. }) = e.machines.get(&key(b)).and_then(|&m| MACHINES.of(m)).map(|r| r.kind) {
                e.heat.insert(key(b), h.min(1.0));
            }
        }
    }

    /// Every step's energy summed.
    /// Whether a machine of the networks stands in cell `b`.
    pub(super) fn is_machine(&self, b: Block) -> bool {
        self.elec.machines.contains_key(&key(b))
    }

    pub fn power_ledger(&self) -> power::Ledger {
        self.elec.ledger
    }
}

impl Server {
    /// Client i uses block `at` ([draft], the pole lines strung by hand): with the line coil in hand, the first pole used is where a line
    /// starts and the second within reach is strung to it (a coil a span), or, strung already, the span between them taken down (the coil
    /// given back); with a pick in hand every line on the pole comes down. Whether `at` was a pole (then nothing else is done with it).
    pub(super) fn use_pole(&mut self, i: usize, at: Block) -> bool {
        if !power::is_pole(self.world.block(at)) {
            return false;
        }
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH {
            return true;
        }
        let held = c.slots.get(c.hand as usize).copied().flatten();
        if held.is_some_and(|s| ITEMS.named(power::COIL) == Some(s.item)) {
            let line = match self.clients[i].strung.take() {
                Some(from) if from != at && power::is_pole(self.world.block(from)) => self.string(i, from, at),
                Some(from) if from == at => "You let go of the line".to_string(),
                _ => {
                    self.clients[i].strung = Some(at);
                    "The line starts here: use the coil on the next pole".to_string()
                }
            };
            self.clients[i].tell(Notice::told(Tone::Info, "line", &line));
        } else if items::tool(held).is_some_and(|t| t.kind.as_deref() == Some("pick")) {
            let n = self.unstring(at);
            self.give_coils(Some(i), at, n);
        }
        true
    }

    /// Strings poles `a` and `b` for client i ([draft]), or takes the line between them down: what it says.
    pub(super) fn string(&mut self, i: usize, a: Block, b: Block) -> String {
        let pair = (key(a).min(key(b)), key(a).max(key(b)));
        if self.elec.spans.remove(&pair) {
            self.give_coils(Some(i), b, 1);
            self.spans_changed();
            return "the line taken down".into();
        }
        let d = match self.span_fits(a, b) {
            Ok(d) => d,
            Err(why) => return why,
        };
        // (in creative too: the coil comes back when the line comes down, so a free line would make one; the review, 2026-12-18)
        let c = &mut self.clients[i];
        let k = c.hand as usize;
        c.slots[k] = c.slots[k].and_then(|s| (s.n > 1).then(|| Stack { n: s.n - 1, ..s }));
        // (the items' ledger: a coil gone into the line, back when it comes down)
        *self.item_made.entry(ITEMS.named(power::COIL).unwrap_or(0)).or_default() -= 1;
        self.elec.spans.insert(pair);
        self.spans_changed();
        format!("strung: {d:.0} m of line")
    }

    /// How long a line between poles `a` and `b` would be, m, or why none can hang there.
    pub(super) fn span_fits(&self, a: Block, b: Block) -> Result<f64, String> {
        let reach = |p: Block| MACHINES.of(self.world.block(p)).and_then(|m| m.reach).unwrap_or(0.0);
        let d = self.world.block_centre(a).distance(self.world.block_centre(b));
        if a.body != b.body || !power::spannable(d, reach(a), reach(b)) {
            return Err(format!("too far: {d:.0} m, and these poles reach {:.0} m", reach(a).min(reach(b))));
        }
        // (the line passes through nothing solid: a hill or a building between, [draft], the developer, 2026-12-18)
        if !engine::lines::clear(&self.world, a, b) {
            return Err("blocked: the line would pass through the ground or a building".into());
        }
        // (nor through anyone: it would hold them, the review of 2026-12-18)
        if self.holds_anyone(&engine::lines::span_pieces(&self.world, a, b)) {
            return Err("in the way: someone stands where the line would hang".into());
        }
        Ok(d)
    }

    /// Client i's place button on the line between poles `a` and `b` ([draft], `ToServer::UseSpan`): with the line coil or a pick in
    /// hand, alive and within `SPAN_REACH` of the line, that one span comes down and its coil goes into the slots.
    pub(super) fn use_span(&mut self, i: usize, a: Block, b: Block) {
        let c = &self.clients[i];
        let held = c.slots.get(c.hand as usize).copied().flatten();
        let coil = held.is_some_and(|s| ITEMS.named(power::COIL) == Some(s.item));
        let pick = items::tool(held).is_some_and(|t| t.kind.as_deref() == Some("pick"));
        let pair = (key(a).min(key(b)), key(a).max(key(b)));
        if c.vitals.dead.is_some() || c.spectator || !(coil || pick) || !self.elec.spans.contains(&pair) || self.span_distance(a, b, c.phys.pos) > SPAN_REACH + c.own().reach() - Boosts::default().reach() {
            return;
        }
        self.elec.spans.remove(&pair);
        self.give_coils(Some(i), b, 1);
        self.spans_changed();
        self.clients[i].tell(Notice::over("line"));
    }

    /// Whether `pieces` of a pole line ([draft]) would meet a player's box (not a spectator's) or an animal's.
    pub(super) fn holds_anyone(&self, pieces: &[engine::lines::Piece]) -> bool {
        let Some(mid) = pieces.first().map(|p| (p.a + p.b) * 0.5) else { return false };
        // (the farthest a box that meets a piece of at most 48 m of line stands from its first piece's middle)
        let near = |p: DVec3| p.distance(mid) < 60.0;
        let meets = |p: DVec3| near(p) && engine::lines::meets(&self.world, pieces, p, phys::WIDTH * 0.5, phys::HEIGHT);
        self.clients.iter().any(|c| !c.spectator && meets(c.phys.pos)) || self.herds.sites.values().flat_map(|h| &h.animals).any(|a| meets(a.p.pos))
    }

    /// Takes every line on pole `at` down ([draft]): how many there were.
    pub(super) fn unstring(&mut self, at: Block) -> u16 {
        let k = key(at);
        let n = self.elec.spans.len();
        self.elec.spans.retain(|s| s.0 != k && s.1 != k);
        let gone = (n - self.elec.spans.len()) as u16;
        if gone > 0 {
            self.spans_changed();
        }
        gone
    }

    /// Takes the lines on cell `at` down that no longer hold ([draft]): every one when it is no pole now, those past its reach when it
    /// is another pole; their coils laid where it stands.
    fn recheck_spans(&mut self, at: Block) {
        let k = key(at);
        let reach = |p: Block| MACHINES.of(self.world.block(p)).and_then(|m| m.reach).unwrap_or(0.0);
        let gone: Vec<(PileKey, PileKey)> = (self.elec.spans.iter())
            .filter(|s| s.0 == k || s.1 == k)
            .filter(|s| {
                let (a, b) = (unkey(s.0), unkey(s.1));
                !power::spannable(self.world.block_centre(a).distance(self.world.block_centre(b)), reach(a), reach(b))
            })
            .copied()
            .collect();
        if gone.is_empty() {
            return;
        }
        gone.iter().for_each(|s| _ = self.elec.spans.remove(s));
        self.spans_changed();
        self.give_coils(None, at, gone.len() as u16);
    }

    /// `n` line coils back ([draft]): into client i's slots, what does not fit (or all, with no client) laid at `at`.
    fn give_coils(&mut self, i: Option<usize>, at: Block, n: u16) {
        let Some(coil) = ITEMS.named(power::COIL).filter(|_| n > 0) else { return };
        let mut left = n;
        if let Some(c) = i.map(|i| &mut self.clients[i]) {
            left = items::give(&mut c.slots, Stack::new(coil, n));
        }
        *self.item_made.entry(coil).or_default() += n as i64;
        if left > 0 {
            self.lay(at, vec![Stack::new(coil, left)], (0, 0));
        }
    }

    /// The lines changed ([draft]): the networks built again, every client told.
    pub(super) fn spans_changed(&mut self) {
        self.elec.nets = None;
        let v = self.span_list();
        self.world.set_spans(v.clone());
        for c in &self.clients {
            c.link.send(ToClient::Spans(v.clone()));
        }
    }

    /// Every pole line strung ([draft]): each span's two poles.
    pub(super) fn span_list(&self) -> Vec<(Block, Block)> {
        self.elec.spans.iter().map(|&(a, b)| (unkey(a), unkey(b))).collect()
    }

    /// A save's pole lines ([draft]): each kept whose two cells are poles now, or whose body is not loaded yet (it reads as air).
    pub(super) fn restore_spans(&mut self, spans: &[(Block, Block)]) {
        let pole = |b: Block| !self.world.loaded(b.body as usize) || power::is_pole(self.world.block(b));
        self.elec.spans = spans.iter().filter(|(a, b)| pole(*a) && pole(*b)).map(|&(a, b)| (key(a).min(key(b)), key(a).max(key(b)))).collect();
        self.elec.nets = None;
        self.world.set_spans(self.span_list());
    }
}
