//! Water (ADR 0020): shallow water on the columns' air runs, with momentum.
//!
//! A column of blocks is split by solid blocks into air runs, its *gaps*; each gap that matters is a node
//! holding water in fixed-point units (`U` per block). Water inside one gap always lies at its bottom, so a
//! node is one number however deep, and the cost of water is its area, not its volume. Neighbouring
//! columns' gaps that overlap are linked; every link carries a velocity (the virtual pipe model), which a
//! difference in water height speeds up and friction slows down. That gives waves, surges and real speeds.
//! Volume moves between nodes in whole units, so the total is exact: nothing appears or vanishes.
//!
//! Only awake nodes are visited. A node sleeps when it and its links have been still for a while; settled
//! water costs nothing, and untouched sea is not stored at all: it is generated from the seed like terrain.
use crate::interior::{HEAT_PACE, LIGHT};
use crate::world::FxMap;
/// A byte of `drops`' answers, read and written by the flows' threads at once: a race can only lose an answer kept
/// (it is worked out again), never keep a wrong one, as every byte written is one that was read with bits added.
#[derive(Default)]
struct Kept(std::sync::atomic::AtomicU8);
impl Kept {
    fn get(&self) -> u8 {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn set(&self, v: u8) {
        self.0.store(v, std::sync::atomic::Ordering::Relaxed)
    }
}
/// Awake nodes from which a step's flows are worked out on the liquids' own pool (`Liquids::pool`), in chunks of
/// PAR_CHUNK (16 in tests, so a small flow is many chunks), on PAR_THREADS threads.
const PAR_MIN: usize = 4096;
const PAR_CHUNK: usize = if cfg!(test) { 16 } else { 256 };
const PAR_THREADS: usize = 4;
/// Columns stored or taken out that `edge_dirty` holds before it drops every view instead (`Liquids::edge_changed`).
const EDGE_DIRTY_MAX: usize = 4096;

pub mod phases;

/// Units of water in one full block.
pub const U: i64 = 1 << 12;
/// A gap open to the sky.
pub const OPEN: i32 = i32::MAX;
/// log2 of U.
pub(crate) const UB: u32 = 12;
/// Velocity is stored in 1/2^VF blocks per step.
pub(crate) const VF: u32 = 20;
/// g dt^2 / dx in 1/2^VF blocks per step per block of head, for dt = 1/60 s, at the pull every world before real
/// gravity flowed by (9.81 m/s^2, whatever its body's). Under real gravity each body's own (`Ground::g`, `cg`);
/// this stays what `moves` reckons a head with, so its dead band is a head (1.6 mm) on every body.
pub(crate) const CG: i64 = cg(EARTH_G);
/// The pull water flowed by before real gravity (`world::REAL`), m/s^2.
pub const EARTH_G: f64 = 9.81;
/// `CG` under a pull of `g` m/s^2.
const fn cg(g: f64) -> i64 {
    (g / 3600.0 / crate::world::BLOCK * (1u64 << VF) as f64) as i64
}
/// Fastest flow: half a block per step (30 m/s).
pub(crate) const VMAX: i64 = 1 << (VF - 1);
/// The deepest water that still speeds a link up; deeper water flows as if it were this deep. It keeps a
/// step of 1/60 s stable in deep water (waves there run at sqrt(g 16 m) instead of sqrt(g depth)).
const ACAP: i64 = 16 * U;
/// Water shallower than this does not spread over level ground (surface tension; puddles stay puddles).
pub const MIN: i64 = U / 32;
/// Water this deep still runs out over dry level ground; shallower, its front stops (the developer, 2026-12-07: "have
/// water spread out only so many blocks from a full block"): a block poured out reaches 2
/// blocks, ten reach 8 (from 2 MIN: 3 and 11). From U / 4 a slowly fed lake over a sill no longer sleeps.
const SPREAD: i64 = 3 * U / 16;
/// Friction: a link loses 1/2^FRICTION of its speed a step, and up to 1/THIN more in water under a block deep.
const FRICTION: u32 = 9;
const THIN: i64 = 128;
/// A link slower than this (0.2 mm/s) stops, and a height difference too small to speed a link past it
/// (1.6 mm) moves nothing and keeps nothing awake. Small, because a slow fill leaves its slope behind: a
/// lake filled from one end ends tilted by up to this per column.
pub(crate) const VSTOP: i64 = 1 << 2;
/// Flow slower than this (12 cm/s) is calm (`settle`).
const VSLOW: i64 = 1 << 11;
/// Every SETTLE_EVERY steps, a body of water whose flow is all slower than VSLOW and whose level varies by
/// less than SETTLE_DH (3 cm) is laid flat (`settle`). Bodies over SETTLE_MAX nodes are left to friction.
const SETTLE_EVERY: u64 = 15;
const SETTLE_DH: i64 = U / 32;
/// Stored water next to open sea that is not stored, and this close to sea level, trades with the sea
/// instead of storing it: the edge of the stored region is open water, and a wave smaller than this (3 cm)
/// leaves through it.
const SEA_DH: i64 = U / 32;
const SETTLE_MAX: usize = 200_000;
/// The gaps a pool laid again may spread to past those it lies in and a quarter more (`fill`).
const REACH: usize = 600;
/// A link between floors more than this many blocks apart, the lower's water under the higher floor, is a fall's
/// (`fall`): `settle` neither follows it nor asks it to be calm, and a node pouring over one is left out of its body,
/// so a fed lake sleeps while its sill pours over (`prototypes/fall-band`; the fall lakes' `FALL_M`).
const FALL_CUT: i32 = 2;
/// A sleeping body is laid again when its tide moved this far since it was laid (`relay`): 1/256 block (3.9 mm), a
/// quarter of the dead band (`prototypes/tide-force`: a closed basin within 7.8 mm of the potential's tilt).
const BAND: i64 = U / 256;

/// Units a step that fall through one block of opening under `h` units of head under a pull of `g`: sqrt(2 g h) dt / dx.
fn fall_cap(h: i64, g: f64) -> i64 {
    let m = h.max(U / 8) as f64 / U as f64 * crate::world::BLOCK;
    ((2.0 * g * m).sqrt() / 60.0 / crate::world::BLOCK * U as f64) as i64
}

/// Whether the link between `a` and `b` is a fall's: their floors more than FALL_CUT apart and the lower one's water
/// under the higher floor (it falls, it is not a drowned step).
fn fall(a: &Node, b: &Node) -> bool {
    let (hi, lo) = if a.floor > b.floor { (a, b) } else { (b, a) };
    hi.floor - lo.floor > FALL_CUT && lo.surface() < hi.floor as i64 * U
}

/// Whether `n` pours over a fall (a link of its to a fall flowing VSLOW or faster; a film on a ledge does not): such a
/// node is the fall's, never laid in a body by `settle`.
fn pours(nodes: &[Node], n: &Node) -> bool {
    n.links.iter().any(|l| l.v as i64 >= VSLOW && fall(n, &nodes[l.to as usize]))
}

fn moves(dh: i64) -> bool {
    (dh * CG) >> 12 > VSTOP
}
/// `moves` for a fluid of viscosity `visc` over a window `area` deep under its body's `cg`: the speed a head
/// difference gives a link from rest in one step, after the friction the step takes (`Liquids::step`), reaches
/// `VSTOP`. Water keeps `moves`, whose dead band is a head on every body.
fn thick_moves(dh: i64, cg: i64, visc: i64, area: i64) -> bool {
    let mut v = (dh * cg) >> UB;
    v -= ((v * visc) >> FRICTION).max(1);
    if area < U {
        v -= v * (U - area) * visc / (THIN * U);
    }
    v >= VSTOP
}

/// Thin water runs downhill but spreads over level ground only while it is deeper than MIN, and onto dry
/// ground only from SPREAD deep: a puddle's edge stops instead of crawling on. Not where that ground leads to a drop
/// within DROP blocks: there it runs on, so a step drains whole and keeps no puddle behind its edge.
/// (A gap without a's fluid is dry ground to it: oil spreads over water as over a floor.)
fn spreads(nodes: &[Node], near: &[Kept], a: u32, b: u32) -> bool {
    let (x, y) = (&nodes[a as usize], &nodes[b as usize]);
    y.floor < x.floor || x.water >= SPREAD || x.water >= MIN && (y.water != 0 && y.kind == x.kind || y.floor == x.floor && nearer(nodes, near, a, b))
}
/// Whether a drop lies within DROP blocks of b, and nearer to it than to a: water runs to the edge, not along it or back.
fn nearer(nodes: &[Node], near: &[Kept], a: u32, b: u32) -> bool {
    (1..=DROP).find(|&k| drops(nodes, near, b, k)).is_some_and(|k| !drops(nodes, near, a, k))
}
/// How far off a drop draws water over dry level ground, blocks (Minecraft's water looks as far).
const DROP: u32 = 4;
/// Whether a drop lies within `far` blocks of b over level ground, as far as the gaps are stored (the water that came
/// by stored them). `near` keeps the answers while no link changes, a byte a node: bit k - 1 set once `far` = k was
/// asked, bit k + 3 its answer; empty, nothing is kept. (A film over a wide floor asked the same ground a million times
/// a step.)
fn drops(nodes: &[Node], near: &[Kept], b: u32, far: u32) -> bool {
    let kept = near.get(b as usize);
    if let Some(m) = kept.map(Kept::get).filter(|m| m >> (far - 1) & 1 != 0) {
        return m >> (far + 3) & 1 != 0;
    }
    let n = &nodes[b as usize];
    let floor = |l: &Link| nodes[l.to as usize].floor;
    let yes = n.links.iter().any(|l| floor(l) < n.floor) || far > 1 && n.links.iter().any(|l| floor(l) == n.floor && drops(nodes, near, l.to, far - 1));
    if let Some(c) = kept {
        c.set(c.get() | 1 << (far - 1) | (yes as u8) << (far + 3));
    }
    yes
}
const _: () = assert!(DROP <= 4);
/// Layers of fluid a gap may hold (liquids.md "Mixing in the world": the first guess). At the cap a pour of a new
/// fluid is refused, a flow of one passes nothing, and what an edit joins past it is pushed out and booked.
pub const LAYERS: usize = 4;
/// Steps a node stays awake after it last moved.
const QUIET: u16 = 30;
/// Steps between `budget`'s looks at who is in reach (a second).
const PARK_EVERY: u64 = 60;
/// A full gap under a ceiling holds more water under pressure: one block of head per 1/K block of excess.
/// Without it a closed tunnel could not pass on the pressure of the lake it leads from.
pub const K: i64 = 16;

/// A body in a packed word's top 12 bits (ADR 0355): its low byte in bits 56-63, where the whole body was while it
/// was a byte (a word of a body under 256 is the number it was: saves hold columns and aquifer cells), its high bits
/// in 52-55. The word's own part stays under bit 52 (a column's face in 48-51).
pub const fn body_word(body: u16) -> u64 {
    ((body & 0xFF) as u64) << 56 | ((body >> 8) as u64 & 0xF) << 52
}
/// The body of a word `body_word` packed.
pub const fn word_body(v: u64) -> u16 {
    (v >> 56) as u16 | (((v >> 52) & 0xF) as u16) << 8
}

/// The columns `seep` looks up in the map for the first time a call, at most (4 us each).
const AQ_LOOKS: usize = 2000;

/// A column: body, face and column (i, j), packed.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, serde::Serialize, serde::Deserialize)]
pub struct Col(pub u64);

impl Col {
    pub fn new(body: u16, face: u8, i: i32, j: i32) -> Col {
        Col(body_word(body) | (face as u64 & 0xF) << 48 | (i as u64 & 0xFF_FFFF) << 24 | (j as u64 & 0xFF_FFFF))
    }
    pub fn body(self) -> u16 {
        word_body(self.0)
    }
    pub fn face(self) -> u8 {
        (self.0 >> 48 & 0xF) as u8
    }
    pub fn i(self) -> i32 {
        (self.0 >> 24 & 0xFF_FFFF) as i32
    }
    pub fn j(self) -> i32 {
        (self.0 & 0xFF_FFFF) as i32
    }
    /// The tile of TILE x TILE columns that holds this one: what the server sends a client at a time.
    pub fn tile(self) -> Col {
        Col::new(self.body(), self.face(), self.i() / TILE, self.j() / TILE)
    }
}

/// Columns per tile edge (`Col::tile`).
pub const TILE: i32 = 16;

/// What the water needs to know about the solid world.
/// The part of a column's generated water that no tide moves (`Ground::still`): its floor, units, and the top of
/// the river or lake generation puts there, as a layer coordinate (the sea is the tide's part).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Still {
    pub lo: i64,
    pub land: Option<f64>,
}

/// The nodes a walk of the water has reached (`Liquids::gather`): a flag a node, or a map (the reference).
trait Marks {
    fn has(&self, a: u32) -> bool;
    fn mark(&mut self, a: u32);
}
impl Marks for Vec<bool> {
    fn has(&self, a: u32) -> bool {
        self[a as usize]
    }
    fn mark(&mut self, a: u32) {
        self[a as usize] = true;
    }
}
impl Marks for FxMap<u32, ()> {
    fn has(&self, a: u32) -> bool {
        self.contains_key(&a)
    }
    fn mark(&mut self, a: u32) {
        self.insert(a, ());
    }
}

/// Column c's generated water (`Ground::generated`) from the part kept across moments: the generator is asked
/// once a column, the tide once a step (`GenAt::step`; outside a step every time).
fn gen_of(gen_at: &mut GenAt, g: &impl Ground, c: Col) -> (i64, i64) {
    let step = gen_at.step;
    let e = gen_at.map.entry(c).or_insert_with(|| (g.still(c), 0, (0, 0)));
    if step != 0 && e.1 == step {
        #[cfg(test)]
        assert_eq!(e.2, g.at_tide(c, e.0), "the tide kept for the step as asked again");
        return e.2;
    }
    let r = g.at_tide(c, e.0);
    (e.1, e.2) = (step, r);
    r
}

/// `gen_of`'s columns: what no tide moves, and the tide's answer with the step it was asked in. Within a step the
/// ground is one (`Liquids::step` takes it once), so `open_ends` before and after the flows, the runoff and the settle
/// ask the tide of a column once (the tide was a third of `open_ends`, which was 40 % of a 50 bot soak's water).
#[derive(Default)]
struct GenAt {
    map: FxMap<Col, (Still, u64, (i64, i64))>,
    /// The step under way, counted from 1; 0 outside a step (and under `slow_walks`): nothing kept is read.
    step: u64,
    steps: u64,
    /// `Ground::tide_key` of the last step: while it holds, `steps` stays and the tide kept is read on.
    key: Option<(i64, u64)>,
}

pub trait Ground {
    /// The air runs of column `c`, bottom-up, as (floor, ceil) layers: air from `floor` to below `ceil`. The
    /// last one is open (`ceil == OPEN`).
    fn gaps(&self, c: Col) -> Vec<(i32, i32)>;
    /// The water generation puts in column `c`: (bottom, top) in units, empty when bottom >= top.
    fn generated(&self, c: Col) -> (i64, i64);
    /// What of `generated` no tide moves, kept across moments (`Liquids::gen_at`); `at_tide` makes the answer
    /// from it, cheaply. By default nothing is kept: `at_tide` asks `generated`.
    fn still(&self, _c: Col) -> Still {
        Still::default()
    }
    /// `generated` from its part `still` at this moment's tide.
    fn at_tide(&self, c: Col, _s: Still) -> (i64, i64) {
        self.generated(c)
    }
    /// The layers over column c's ground that generation itself made solid (the frozen sea's sheet, a trunk in a lake) and
    /// no edit changed, bottom-up: none of `generated`'s water lies in them (`generated_wet`).
    fn grown(&self, _c: Col) -> Vec<i32> {
        Vec::new()
    }
    /// The fluids other than water generation puts in column `c` (a live volcano's lava, `Body::lava_col`), as a
    /// column is built from them: (bottom, top, units held under pressure, kind), units, bottom-up; each lies in one
    /// of the gaps generation leaves, and every one's head is its body's level, so untouched it lies still.
    fn generated_other(&self, _c: Col) -> Vec<(i64, i64, i64, u8)> {
        Vec::new()
    }
    /// The four neighbouring columns as [-i, +i, -j, +j] in this column's own frame, so slot `k ^ 1` is
    /// straight on from slot `k` (none at the edge of a test box).
    fn neighbours(&self, c: Col) -> [Option<Col>; 4];
    /// Whether column c's world is of real water (ADR 0236 stage 1, generation 21): a river's flow poured into
    /// stored water is counted as carried in (`Liquids::poured`), not lent by its reach's account, and water a block
    /// displaced rises into the gap above it, none booked to the sea's or a lake's account (0071's rule goes).
    fn real_water(&self, _c: Col) -> bool {
        false
    }
    /// Whether the home's water runs in the water cycle (ADR 0236 stage 3, `world::WATER_CYCLE`): stored water gives what
    /// it hands the open water to the coarse land's store of the column (`coarse`, in `reach_extra` keyed so) instead of
    /// the reaches' accounts, and takes in what the coarse land runs into its stores (`rain_held`, so keyed); no reach
    /// pours its baked flow.
    fn cycle(&self) -> bool {
        false
    }
    /// The coarse land's store open water at column `c` belongs to (`hydro::Land::key`): a river cell, a lake, or `SEA`.
    fn coarse(&self, _c: Col) -> u32 {
        SEA
    }
    /// `coarse` with column c's generated water (`generated`) given, as `Liquids` keeps it (`gen_of`): the same answer
    /// without asking generation again.
    fn coarse_of(&self, c: Col, _gen: (i64, i64)) -> u32 {
        self.coarse(c)
    }
    /// The account the open water of column `c` books against: a reach of a river or a lake, or `SEA`.
    fn reach(&self, _c: Col) -> u32 {
        SEA
    }
    /// A river column's flow, units a step per column of width; its generated surface's fall, units a column;
    /// and the runoff it gathers, units a step (None: still water). Its friction is chosen from the first two
    /// (`drag_for`) so the live water carries the reach's flow at its generated level, and live it is given the
    /// third, as generation's flow grows downstream by it.
    fn river(&self, _c: Col) -> Option<(f64, f64, f64)> {
        None
    }
    /// The account reach `acct`'s water flows on into, and how long the reach holds it, in seconds: what its
    /// open water took in leaves it at that share of a second (`Liquids::step`, once a second).
    fn down(&self, _acct: u32) -> (u32, f64) {
        (SEA, 0.0)
    }
    /// Reach `acct`'s generated (dry-weather) flow, units a second (0: none, as a lake's). Live water upstream
    /// is poured the rain's flow (`reach_flow`) on top, at this flow's share per column.
    fn base(&self, _acct: u32) -> f64 {
        0.0
    }
    /// The moment its answers are for: `generated` and `tide` change only when this does (the whole second of world
    /// time the ground was taken at; 0 for a ground that never changes).
    fn moment(&self) -> i64 {
        0
    }
    /// What `at_tide`'s answers hang on besides the column: under the same key the same answers, so a step reads the
    /// tide a column was given in an earlier one (`gen_of`). None: asked again each step.
    fn tide_key(&self) -> Option<(i64, u64)> {
        None
    }
    /// The tide's equilibrium in column `c` at this moment, units over the mean: the height the tidal potential of
    /// the bodies' real positions puts water at rest at (0177's formula; `sky::Tide::at`). Water flows by its head
    /// less this (`Liquids::step`), so water at rest lies at its level plus it.
    fn tide(&self, _c: Col) -> i64 {
        0
    }
    /// `tide` of every column of tile `t` (`Col::tile`) where it is one number for all of them; None: ask each.
    fn tile_tide(&self, _t: Col) -> Option<i64> {
        None
    }
    /// The pull water flows by on body `body`, m/s^2 (ADR 0180: its own from real gravity on; `EARTH_G` before).
    fn g(&self, _body: u16) -> f64 {
        EARTH_G
    }
    /// The heat a fluid at layer `z` of column `c` rests at, C: what the air and rock round it hold (`Body::heat`),
    /// and in a place generation fills with a fluid other than water, the heat that keeps it so (a live volcano's).
    fn heat(&self, _c: Col, _z: f64) -> f32 {
        AMBIENT
    }
    /// `heat` at two heights of column `c` at once (the column's part asked once).
    fn heats(&self, c: Col, zs: [f64; 2]) -> [f32; 2] {
        zs.map(|z| self.heat(c, z))
    }
    /// `heat` for a node of fluid `kind`: where only that fluid is held hot (a live crater's bowl holds lava at its
    /// chamber's heat, `Body::fluid_heat`; water there rests at the rock's).
    fn heat_of(&self, c: Col, z: f64, _kind: u8) -> f32 {
        self.heat(c, z)
    }
    /// Whether solid cell `z` of column `c` is held at its `heat` (the planet's own ground, not ice): what gives water
    /// beside it held heat (`phases`).
    fn held(&self, c: Col, z: i32) -> bool {
        !self.ice(c, z)
    }
    /// The air at layer `z` of column `c`: its temperature, C, and its pressure, Pa (0: no air). What water's phases
    /// go by (`phases`): the weather's.
    fn air(&self, _c: Col, _z: f64) -> (f64, f64) {
        (AMBIENT as f64, phases::ATM)
    }
    /// The air's humidity at layer `z` of column `c`, its vapour over what it holds saturated over liquid water, 0 to
    /// 1 (the weather's). What ice sublimates into (`phases`); None where nothing follows it: ice under freezing air
    /// that holds a liquid keeps, as before the air's vapour was read.
    fn humidity(&self, _c: Col, _z: f64) -> Option<f64> {
        None
    }
    /// Body `body`'s air at rest (ADR 0333): its row's, or the world's whole air as it is now.
    fn gases(&self, body: u16) -> Option<crate::bodies::Gases> {
        crate::bodies::BODIES.get(body as usize).and_then(|r| r.gases)
    }
    /// Whether cell `z` of column `c` holds water's solid (its row's `freeze` block, ice).
    fn ice(&self, _c: Col, _z: i32) -> bool {
        false
    }
    /// The sunlight on the top of cell `z` of column `c`, W/m2 (S times the sun's height's sine): none in shade (night,
    /// a roof over it, a polar crater's floor). Only a body without air gives it (`phases`: what ice there takes
    /// from the sun); where air is, its weather's temperature carries the sun.
    fn sun(&self, _c: Col, _z: i32) -> f64 {
        0.0
    }
    /// Whether the world has ground water at all (ADR 0190: a map with a table); without, `seep` does nothing.
    fn ground_water(&self) -> bool {
        false
    }
    /// How many times faster ground water runs between its cells than the real rate (ADR 0190, the calendar's pace: it
    /// is rain-driven, so it keeps the calendar's clock; a well's own trade does not, ADR 0527): the real year (`REAL_YEAR`) over the game's. Heat no longer uses it (ADR 0200).
    fn calendar(&self) -> f64 {
        1.0
    }
    /// The aquifer under column `c` (`Aq`, its `table` the column's), None where there is no ground water there.
    fn aquifer(&self, _c: Col) -> Option<Aq> {
        None
    }
    /// Whether layer `floor` of column `c` lies in a cave made dry (ADR 0461): no ground water comes into it there.
    fn dry_cave(&self, _c: Col, _floor: i32) -> bool {
        false
    }
    /// The aquifer of map cell `cell` at rest (`Aq::cell`), for a touched cell's neighbours.
    fn aquifer_cell(&self, _cell: u64) -> Option<Aq> {
        None
    }
}

/// Micro-units to a unit (ADR 0190, the spike `prototypes/ground-water`): ground water moves far less than a unit a
/// step, so the aquifer is counted finer and trades whole units with open water.
pub const SUB: i64 = 1 << 16;
/// The real year, s (a Julian year): ground water's pace is it over the sky's year (`Ground::calendar`).
pub const REAL_YEAR: f64 = 365.25 * 86_400.0;
/// What a 1 m column is as a well, m (Peaceman's equivalent radius of a square block, 0.198 of its side).
const R_W: f64 = 0.198;

/// The aquifer at a place (ADR 0190; `Ground::aquifer`): its map cell (a key) and that cell's four neighbours', the
/// cell's table at rest and the column's (layers), the aquifer's floor (layers), its hydraulic conductivity (m/s) and
/// specific yield, and the cell's width (m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aq {
    pub cell: u64,
    pub nb: [u64; 4],
    pub rest: f64,
    pub table: f64,
    pub base: f64,
    pub k: f64,
    pub sy: f64,
    pub dx: f64,
}

impl Aq {
    /// Micro-units a layer of head holds in the cell.
    fn store(&self) -> f64 {
        self.sy * self.dx * self.dx * (U * SUB) as f64
    }
}

/// A touched cell of the aquifer (`Liquids::aquifer`): its water over its table's rest, micro-units (negative: drawn
/// down), and by well (column, gap floor) what it gave the well short of a unit.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cell {
    pub dev: i64,
    pub owed: std::collections::BTreeMap<(Col, i32), i64>,
}

/// `Ground::heat` where nothing says otherwise (a test box, the noise land without a map's climate), C.
pub const AMBIENT: f32 = 15.0;

/// A stored node's heat (liquids.md "Phases"; lava basics, draft decision): held only for a fluid with a `heat` row
/// whose node is off its rest (`Ground::heat`); a node without one is at rest. Not on the wire; the save keeps it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Therm {
    /// Its temperature, C.
    pub t: f64,
    /// Seconds since it came to lie on the rock under it: the rock's own warming slows what it takes.
    pub age: f64,
    /// Units frozen out of it short of a whole one, and whole units frozen short of a block (`cool`).
    pub frac: f64,
    pub solid: i64,
}

/// The heats held, by node: a list of them and each node's place in it, asked as a map is (a hash a link was most of what
/// a big flow's heat cost: each link in carries its sender's, each step).
#[derive(Clone, Debug, Default)]
struct Heats {
    /// Each node's place in `list`, from 1 (0: none held).
    at: Vec<u32>,
    list: Vec<(u32, Therm)>,
}
impl Heats {
    fn get(&self, a: &u32) -> Option<&Therm> {
        let k = self.at.get(*a as usize).filter(|&&k| k != 0)?;
        Some(&self.list[*k as usize - 1].1)
    }
    fn get_mut(&mut self, a: &u32) -> Option<&mut Therm> {
        let k = self.at.get(*a as usize).filter(|&&k| k != 0)?;
        Some(&mut self.list[*k as usize - 1].1)
    }
    fn contains_key(&self, a: &u32) -> bool {
        self.get(a).is_some()
    }
    fn or_insert(&mut self, a: u32, h: Therm) -> &mut Therm {
        if self.at.len() <= a as usize {
            self.at.resize(a as usize + 1, 0);
        }
        let k = &mut self.at[a as usize];
        if *k == 0 {
            self.list.push((a, h));
            *k = self.list.len() as u32;
        }
        &mut self.list[*k as usize - 1].1
    }
    fn insert(&mut self, a: u32, h: Therm) {
        *self.or_insert(a, h) = h;
    }
    fn remove(&mut self, a: &u32) -> Option<Therm> {
        let k = std::mem::take(self.at.get_mut(*a as usize)?) as usize;
        let h = (k != 0).then(|| self.list.swap_remove(k - 1).1)?;
        if let Some(m) = self.list.get(k - 1) {
            self.at[m.0 as usize] = k as u32;
        }
        Some(h)
    }
    fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    fn iter(&self) -> impl Iterator<Item = (&u32, &Therm)> {
        self.list.iter().map(|(a, h)| (a, h))
    }
    fn keys(&self) -> impl Iterator<Item = &u32> {
        self.list.iter().map(|x| &x.0)
    }
}
impl std::ops::Index<&u32> for Heats {
    type Output = Therm;
    fn index(&self, a: &u32) -> &Therm {
        self.get(a).expect("a heat held")
    }
}
#[cfg(test)]
impl Heats {
    fn len(&self) -> usize {
        self.list.len()
    }
    fn values(&self) -> impl Iterator<Item = &Therm> {
        self.list.iter().map(|x| &x.1)
    }
    fn clear(&mut self) {
        *self = Heats::default();
    }
}
#[cfg(test)]
impl PartialEq for Heats {
    fn eq(&self, o: &Heats) -> bool {
        self.len() == o.len() && self.iter().all(|(a, h)| o.get(a) == Some(h))
    }
}

/// A node within this of its rest heat, liquid, is at rest (`Liquids::cool`), K.
const REST_K: f64 = 0.5;
/// The rock's thermal effusivity sqrt(k rho c), W s^0.5 / (m^2 K): basalt and granite, k 2.0 W/(m K), rho 2700
/// kg/m3, c 900 J/(kg K) (Turcotte and Schubert, Geodynamics, table 4.1 and 4.2's ranges).
/// shortcut: one rock for every block; from the rock rows once they carry their heat (liquids.md step 5).
/// The real one: `effusivity` is the world's (k times `HEAT_PACE`, its heat capacity over `LIGHT`).
const ROCK_EFFUSIVITY: f64 = 2200.0;
/// The world's rock effusivity, sqrt(HEAT_PACE k rho c / LIGHT).
pub(crate) fn effusivity() -> f64 {
    ROCK_EFFUSIVITY * (HEAT_PACE / LIGHT).sqrt()
}
/// W through one block face from a fluid at t, C, (conductivity `conduct`) into an ice block melting at tf: through
/// half a block of the fluid, at the pace. `thaw` melts by it and `loss` takes it from the fluid, so both sides agree.
fn ice_face(t: f64, tf: f64, conduct: f32) -> f64 {
    (t - tf).max(0.0) / (0.5 / (conduct as f64 * HEAT_PACE))
}
/// Stefan-Boltzmann, W/(m^2 K^4).
const SIGMA: f64 = 5.670374e-8;
/// Free convection over a hot surface in still air, W/(m^2 K) (a horizontal plate's, 5 to 25; the mean of the
/// low end, no wind).
const H_AIR: f64 = 10.0;

/// What a body at `t` C gives a second through `r_in` m^2 K/W of itself (the world's, its conductivity paced) and
/// then from its surface of emissivity `e` to air at `ta` C by radiation and convection, both at `HEAT_PACE`, W/m^2:
/// the surface's heat found where the two flows meet (the real one: every flow carries the same factor).
pub fn surface(t: f64, ta: f64, r_in: f64, e: f64) -> f64 {
    let k4 = |c: f64| (c + 273.15).powi(4);
    let (mut lo, mut hi) = (t.min(ta), t.max(ta));
    for _ in 0..48 {
        let s = 0.5 * (lo + hi);
        // through the body minus off the surface: falls as the surface warms
        if (t - s) / r_in - HEAT_PACE * (e * SIGMA * (k4(s) - k4(ta)) + H_AIR * (s - ta)) > 0.0 {
            lo = s;
        } else {
            hi = s;
        }
    }
    (t - 0.5 * (lo + hi)) / r_in
}

/// `Ground::reach` and `Ground::river` of column c, from `cache` or asked once.
fn river_of(cache: &mut FxMap<Col, (u32, Option<(f64, f64, f64)>)>, g: &impl Ground, c: Col) -> (u32, Option<(f64, f64, f64)>) {
    *cache.entry(c).or_insert_with(|| (g.reach(c), g.river(c)))
}

/// The account water given to the open water at column `c` goes to: its reach's (`Ground::reach`), or in the water cycle
/// the coarse land's store there (`Ground::coarse`), so `reach_extra` holds what the stored water owes each store.
fn acct_at(rivers: &mut FxMap<Col, (u32, Option<(f64, f64, f64)>)>, coarse: &mut FxMap<Col, u32>, gen_at: &mut GenAt, g: &impl Ground, c: Col) -> u32 {
    if g.cycle() {
        // (cleared each second for the tide: generation's part of it is kept, `gen_at`)
        *coarse.entry(c).or_insert_with(|| g.coarse_of(c, gen_of(gen_at, g, c)))
    } else {
        river_of(rivers, g, c).0
    }
}

/// Of `held` units waiting at an inlet, what a step pours: a linear store holding them `INLET_HOLD` steps, a unit at
/// least, so it empties (negative: what the stored water owes back, taken).
fn inlet_share(held: i64) -> i64 {
    if held == 0 { 0 } else { held.signum() * (held.abs() / INLET_HOLD).max(1) }
}
/// Steps the water cycle's inlets hold what the coarse land ran in (`pour_inlets`): ten seconds at 60 a second, the air's
/// step, so a landing's runoff is poured before the next lands.
const INLET_HOLD: i64 = 600;

/// The friction that makes water `depth` units deep on a surface falling `grad` units a column carry `q`
/// units a step per column of width, in steady flow: there each link's speed-up from the slope equals its
/// friction, so v = 65536 grad CG / (U f), and the flow v depth / 2^VF is q. Proportional to the depth, the
/// loss is the same on every column whatever the bed's steps do, so the live surface falls as the generated
/// one does.
pub fn drag_for(grad: f64, depth: f64, q: f64, g: f64) -> i32 {
    (65536.0 * grad * cg(g) as f64 * depth / (U as f64 * q.max(1.0) * (1u64 << VF) as f64)).clamp(65536.0 / 2048.0, 16384.0) as i32
}
/// The speed of steady flow down a fall of `dh` units a column under friction `f` (`drag_for` of the same `g`).
fn steady_speed(dh: i64, f: i32, g: f64) -> i32 {
    if f <= 0 || dh <= 0 {
        return 0;
    }
    (65536 * dh as i128 * cg(g) as i128 / (U as i128 * f as i128)).min(VMAX as i128) as i32
}

/// The open sea's account (`Ground::reach`).
pub const SEA: u32 = u32::MAX;
/// The key `Liquids::poured` is saved under among the reaches' extras (no reach has it).
pub const POURED: u32 = u32::MAX - 1;
/// The wire's dead band: water this close to generation is generation (a reach's patch is forgotten).
pub const DEAD: i64 = U / 64;
/// `DEAD` in a running river: a pillar in it backs its water up by 2 cm for good (the flow goes round it), and the patch
/// round it would stay awake for that. (3 cm, as `SETTLE_DH` and `SEA_DH`.)
const RIVER_DEAD: i64 = U / 32;

/// One gap of a column, with its water and its links to the neighbours' gaps.
#[derive(Clone, Debug)]
pub struct Node {
    pub col: Col,
    pub floor: i32,
    pub ceil: i32,
    pub water: i64,
    /// The fluid it holds (`data/fluids.toml`'s row; 0 water, and 0 when empty).
    pub kind: u8,
    /// Its place in its gap's stack of layers (liquids.md "Mixing in the world"; `restack`): the units of the layers
    /// under it and over it, the weight of those over it in units of its own fluid, the layers the gap holds and which
    /// this is, bottom-up. A gap of one fluid is one node: 0, 0, 0, 1, 0, and every rule is the old one to the bit.
    pub base: i64,
    pub above: i64,
    press: i64,
    pub stack: u8,
    pub layer: u8,
    links: Links,
    quiet: u16,
    /// Its neighbour columns are stored (once stored, a column stays stored).
    rim: bool,
    /// The water the clients were last told about (the wire's dead band).
    sent: i64,
    /// A river column's friction (`drag_for`; 0: still water's) and its surface's fall a column, units.
    drag: i32,
    grad: i32,
    /// Runoff it gathers, in 1/65536 units a step, and what did not make a whole unit yet.
    lat: u32,
    lacc: u32,
    /// Its generated surface, units (a river column's).
    top: i64,
    /// The tide's equilibrium in its column (`Ground::tide`, taken each second by `relay`), units: it flows by its
    /// head less this. And the tide it was last laid at rest by (`flatten`, or falling asleep): `relay` lays it
    /// again when the tide has moved BAND since.
    /// shortcut: open lakes and rivers have no tide in their generated level, so a stored edge against one is held
    /// untided while the body behind it flows by head less tide (2 units on Terra); give generation's lakes the
    /// formula too if a body with a large tide gets lakes.
    /// shortcut: `laid` is not saved, so a loaded world may lay a sleeping body again a second apart from the
    /// running one: only with a tide over BAND, which today's Terra never has (2 units) but a world of a generation
    /// before real gravity does (6.3 mm, 26 units); save it if such a world needs exact replays from a save.
    eta: i32,
    laid: i32,
    /// It never takes part in `seep`: its column has no aquifer, or its floor lies at or over the table.
    no_well: bool,
}

#[derive(Clone, Copy, Debug)]
struct Link {
    to: u32,
    /// The index of the link back, in `to`'s list.
    back: u16,
    /// Which neighbour slot the link leads to.
    dir: u8,
    /// The speed of the flow out through this link, in 1/2^VF blocks per step; never negative (the other
    /// side's link carries the flow the other way).
    v: i32,
    /// The units leaving through this link this step, and what did not make a whole unit yet.
    out: i32,
    frac: i32,
    /// What came in through this link last step, and how fast: water carries its speed on (`step`).
    fin: i32,
    vin: i32,
}

/// A node's links, the first `INLINE` in the node itself: a list a node in its own allocation was a cache miss a node in
/// each of the flows, `carry_out` and the wake pass. Pushed and swap-removed as a `Vec`, so in the same order.
#[derive(Clone, Debug)]
enum Links {
    Inline(u8, [Link; INLINE]),
    Heap(Vec<Link>),
}
/// Links a node holds inline: a gap of one fluid has one to each side, a column's few gaps rarely more.
const INLINE: usize = 4;
const NO_LINK: Link = Link { to: 0, back: 0, dir: 0, v: 0, out: 0, frac: 0, fin: 0, vin: 0 };
impl Default for Links {
    fn default() -> Links {
        Links::Inline(0, [NO_LINK; INLINE])
    }
}
impl std::ops::Deref for Links {
    type Target = [Link];
    fn deref(&self) -> &[Link] {
        match self {
            Links::Inline(n, a) => &a[..*n as usize],
            Links::Heap(v) => v,
        }
    }
}
impl std::ops::DerefMut for Links {
    fn deref_mut(&mut self) -> &mut [Link] {
        match self {
            Links::Inline(n, a) => &mut a[..*n as usize],
            Links::Heap(v) => v,
        }
    }
}
impl<'a> IntoIterator for &'a Links {
    type Item = &'a Link;
    type IntoIter = std::slice::Iter<'a, Link>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<'a> IntoIterator for &'a mut Links {
    type Item = &'a mut Link;
    type IntoIter = std::slice::IterMut<'a, Link>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
impl IntoIterator for Links {
    type Item = Link;
    type IntoIter = std::vec::IntoIter<Link>;
    fn into_iter(self) -> Self::IntoIter {
        match self {
            Links::Inline(n, a) => a[..n as usize].to_vec().into_iter(),
            Links::Heap(v) => v.into_iter(),
        }
    }
}
impl Links {
    fn push(&mut self, l: Link) {
        match self {
            Links::Inline(n, a) if (*n as usize) < INLINE => {
                a[*n as usize] = l;
                *n += 1;
            }
            Links::Inline(_, a) => {
                let mut v = a.to_vec();
                v.push(l);
                *self = Links::Heap(v);
            }
            Links::Heap(v) => v.push(l),
        }
    }
    fn swap_remove(&mut self, k: usize) -> Link {
        match self {
            Links::Inline(n, a) => {
                let last = *n as usize - 1;
                assert!(k <= last, "a link past the end");
                let l = a[k];
                a[k] = a[last];
                *n -= 1;
                l
            }
            Links::Heap(v) => v.swap_remove(k),
        }
    }
}

impl Node {
    fn cap(&self) -> i64 {
        if self.ceil == OPEN { i64::MAX } else { (self.ceil - self.floor) as i64 * U }
    }
    /// Where its fluid's top is, in units.
    pub fn surface(&self) -> i64 {
        self.floor as i64 * U + (self.base + self.water).min(self.cap())
    }
    /// Where its fluid's bottom is, in units (its gap's floor, or the top of the layer under it).
    pub fn bottom(&self) -> i64 {
        self.floor as i64 * U + self.base.min(self.cap())
    }
    /// All its gap holds, units.
    fn fill(&self) -> i64 {
        self.base + self.water + self.above
    }
    /// The height its fluid flows from: its surface pressed by the layers over it, and under a ceiling the pressure
    /// of what the gap holds past it.
    fn head(&self) -> i64 {
        let over = self.fill() - self.cap();
        self.surface() + self.press + if over > 0 { over * K } else { 0 }
    }
}

/// The head `a`'s fluid meets across its link into `b`, if that link carries it (liquids.md "Mixing in the world"):
/// into b's own fluid or a dry gap, as ever; into a gap that holds other fluids and none of a's, through the link to
/// its bottom layer only, at the level a's fluid would lie there by density, pressed by the lighter layers over it.
/// None: another link carries it (a layer of a's fluid there), or the gap holds its most layers (`dens`: each kind's
/// density, `most`: the cap).
fn carry(nodes: &[Node], cols: &FxMap<Col, Vec<u32>>, dens: &[i64], most: usize, a: &Node, b: &Node) -> Option<i64> {
    if b.water == 0 || b.kind == a.kind {
        return Some(b.head());
    }
    if b.layer != 0 {
        return None;
    }
    let gap = || cols[&b.col].iter().map(|&i| &nodes[i as usize]).filter(|n| n.floor == b.floor);
    if gap().count() >= most || gap().any(|n| n.kind == a.kind && n.water > 0) {
        return None;
    }
    let d = |k: u8| dens[(k as usize).min(dens.len() - 1)];
    let (da, mut under, mut press) = (d(a.kind), 0i64, 0i64);
    for n in gap() {
        if d(n.kind) >= da {
            under += n.water;
        } else {
            press += (n.water as i128 * d(n.kind) as i128 / da as i128) as i64;
        }
    }
    Some(b.floor as i64 * U + under.min(b.cap()) + press)
}

/// Each kind's density, g/m3: what layers sort and press by.
fn densities() -> Vec<i64> {
    crate::fluids::FLUIDS.rows.iter().map(|r| (r.density as f64 * 1000.0) as i64).collect()
}

/// Units a step a layer of density `heavy` sinks through one of `light` and viscosity `visc` under it, under a pull of
/// `g`: a Rayleigh-Taylor overturn's fingers fall at about sqrt(A g l) (A the Atwood number, l their size, a block),
/// slowed by the lighter fluid's friction. shortcut: one speed whatever the depths, fingers a block wide; a two-phase
/// rate (drop size, Stokes) if a game rule ever hangs on the time.
fn sink_rate(light: f64, heavy: f64, visc: i64, g: f64) -> i64 {
    let a = (heavy - light) / (heavy + light);
    ((a * g * crate::world::BLOCK).sqrt() / visc as f64 / 60.0 / crate::world::BLOCK * U as f64).max(1.0) as i64
}

/// A gap's units and its fluid as the wire and saves carry them (`ColWater`).
/// The kind rides in the top byte (kept under 128, so the number stays positive): water is kind 0, so water's
/// columns are the very numbers they were before fluid rows, and every older save and recording reads as water.
pub fn pack(kind: u8, units: i64) -> i64 {
    units | (kind as i64) << 56
}
pub fn unpack(v: i64) -> (u8, i64) {
    ((v >> 56) as u8, v & ((1 << 56) - 1))
}

/// A column's water as the wire and saves carry it: (floor, ceil, water) per gap, and a gap of several layers once a
/// layer, bottom-up (liquids.md step 4: a gap of one fluid is the one entry it always was). Empty: back to generated.
pub type ColWater = (Col, Vec<(i32, i32, i64)>);

/// A column's layers, (floor, ceil, (kind, units)) bottom-up, as intervals of fluid to pour (`Liquids::build`):
/// (bottom, top, units held under pressure, kind) in units, each layer over those before it in its gap.
fn intervals(layers: impl Iterator<Item = (i32, i32, (u8, i64))>) -> Vec<(i64, i64, i64, u8)> {
    let (mut wet, mut at, mut base) = (Vec::new(), None, 0i64);
    for (floor, ceil, (kind, water)) in layers {
        if at != Some(floor) {
            (at, base) = (Some(floor), 0);
        }
        let f = floor as i64 * U;
        let cap = if ceil == OPEN { i64::MAX } else { (ceil - floor) as i64 * U };
        let (lo, hi) = (f + base.min(cap), f + (base + water).min(cap));
        wet.push((lo, hi, water - (hi - lo), kind));
        base += water;
    }
    wet
}

/// Generation's water in column `c` as `build` takes it: none in what generation made solid (`Ground::grown`), and what
/// lies under that pressed as the open water beside it is, so that a column stored untouched is at rest.
fn generated_wet(g: &impl Ground, c: Col) -> Vec<(i64, i64, i64, u8)> {
    let (mut at, hi) = g.generated(c);
    let mut wet = Vec::new();
    if at >= hi {
        return wet;
    }
    // (what grew at the water's top or over it, a crown's leaves, takes none of it)
    for z in g.grown(c).into_iter().filter(|&z| (z as i64) * U < hi) {
        let (lo, top) = (z as i64 * U, (z as i64 + 1) * U);
        if at < lo {
            wet.push((at, lo, (hi - lo) / K, crate::fluids::WATER));
        }
        at = at.max(top);
    }
    if at < hi {
        wet.push((at, hi, 0, crate::fluids::WATER));
    }
    wet
}

/// `open_ends`' view of a column: its neighbours that are not stored (kept until a column beside it is stored or taken
/// out, `edge_dirty`), and its own and their generated water (`gen_of`) at the tide's epoch `stamp` (`GenAt::step`).
#[derive(Clone, Copy)]
struct Edge {
    stamp: u64,
    own: (i64, i64),
    nb: [(Col, (i64, i64)); 4],
    n: u8,
}

#[derive(Default)]
pub struct Liquids {
    nodes: Vec<Node>,
    free: Vec<u32>,
    /// The nodes of every stored column, bottom-up.
    cols: FxMap<Col, Vec<u32>>,
    /// The stored columns of each tile.
    tiles: FxMap<Col, Vec<Col>>,
    /// Nodes stepped next, sorted.
    awake: Vec<u32>,
    /// Nodes fallen asleep since the last `forget_matching`: a body that slept before it matched generation
    /// is tried once more.
    slept: Vec<u32>,
    /// Columns `budget` put to sleep out of every player's reach or past its cap, by tile: woken, nearest first,
    /// when a player comes within reach and the cap has room (ADR 0468). Not saved: a load lays all water asleep.
    parked: std::collections::BTreeMap<Col, std::collections::BTreeSet<Col>>,
    parked_nodes: u64,
    /// `budget`'s ranks of tiles, asked again every PARK_EVERY steps.
    ranks: FxMap<Col, Option<u32>>,
    /// The parked tile `budget` looks at next.
    park_at: Col,
    /// The threads that work out a big step's flows (PAR_MIN), made at the first.
    pool: Option<std::sync::Arc<rayon::ThreadPool>>,
    /// The flows on the pool (true) or the caller's thread whatever their number (tests: both against each other).
    #[cfg(test)]
    pub(crate) par: Option<bool>,
    /// The walks of the water by a map of the nodes seen, `forget_matching_ref` in its place (tests: the reference).
    #[cfg(test)]
    pub(crate) slow_walks: bool,
    /// The heat riding the flow by `mix_heat_ref` (tests: the reference).
    #[cfg(test)]
    pub(crate) slow_heat: bool,
    /// Columns the clients must hear about.
    dirty: FxMap<Col, ()>,
    /// What generation put into each stored column, and its sum.
    gen: FxMap<Col, i64>,
    gen_total: i64,
    /// What generation put into the stored columns of each fluid other than water (`Ground::generated_other`), by
    /// kind: never forgotten, a column of it stays stored.
    gen_other: std::collections::BTreeMap<u8, i64>,
    /// `Ground::generated` of the columns next to awake ones, kept: it samples the terrain noise, and a shore
    /// that trades with the sea asks for the same columns every step. Pruned to the stored columns by `relay` when
    /// grown to twice their number.
    gen_at: GenAt,
    /// `open_ends`' columns (`Edge`), and the columns stored or taken out since it last looked, whose neighbours' views
    /// are dropped (the map's lookups were most of the soak's `open_ends`).
    edges: FxMap<Col, Edge>,
    edge_dirty: Vec<Col>,
    /// `Ground::reach` and `Ground::river` of the same columns, kept the same way (`open_ends` asks every step).
    river_at: FxMap<Col, (u32, Option<(f64, f64, f64)>)>,
    /// `Ground::coarse` of the same columns, kept the same way (the water cycle's).
    coarse_at: FxMap<Col, u32>,
    /// The water cycle's (ADR 0236 stage 3): where what the coarse land ran into each store the stored water owns
    /// (`rain_held`, by that store's key) is poured, the store's stored column standing highest (`own`). Not saved: the
    /// next landing's `own` sets it again.
    pub inlets: std::collections::BTreeMap<u32, Col>,
    /// Units the coarse land ran into the stored water (`take`) and the stored water gave it (`hand`; net of what it took),
    /// summed: the stats line's and the tests'.
    pub cycle_in: i64,
    pub cycle_out: i64,
    /// Units the open sea took in from stored water (negative: gave out). Calm water at sea level next to
    /// sea that is not stored settles to exactly sea level, the difference goes here, and columns equal to
    /// generation are forgotten again. shortcut: the sea's level does not rise with it; a whole sea holds
    /// millions of blocks, so a bucket is far under a unit of its level, until the water cycle moves sea.
    pub sea_extra: i64,
    /// The same for the open water of each river reach and lake (`Ground::reach`): what it took in from
    /// stored water. The reach graph takes it into the reach's water.
    pub reach_extra: std::collections::BTreeMap<u32, i64>,
    /// Water rain brought into the reaches (`rain`): counted, as water carried in.
    pub rained: i64,
    /// Water a river's baked flow poured into stored water where it enters it (ADR 0236 stage 1, `Ground::real_water`):
    /// counted, as water carried in. Saved among the reaches' as `POURED`'s.
    pub poured: i64,
    /// The lakes that spill over a drop held stored (`World::store_falls`), by account: never forgotten for matching
    /// generation, so a fall lake that has not spilt yet is not given back. Not saved: the next `store_falls` holds them
    /// again.
    /// (false: a lake looked at that does not, or is too big to hold.)
    pub falls: std::collections::BTreeMap<u32, bool>,
    /// Rivers' baked flow poured into stored water no river column carries in (a fall lake's inflow, `store_falls`):
    /// (column, units a second), counted in `poured`. Not saved: `store_falls` sets them again.
    pub pours: Vec<(Col, i64)>,
    /// The rain each reach holds (W5, ADR 0059): kept apart from `reach_extra`, which also carries what the
    /// reach lends its live water and gets back, so the rain's flow (`reach_flow`) never feeds on itself. Live
    /// water upstream is poured it on top of generation's dry-weather base; the rest runs down to the sea.
    pub rain_held: std::collections::BTreeMap<u32, i64>,
    /// Work done, for the stats line and the tests.
    pub stepped: u64,
    /// Steps taken: `settle` and `run_reaches` run on its multiples, so a save keeps it (W5).
    pub steps: u64,
    /// Each node's place among those the step works on, from 1 (`Moved`; 0: not among them), all 0 between steps.
    at: Vec<u32>,
    /// A fluid other than water was ever stored: only then does a step sort out two kinds flowing into one gap.
    other: bool,
    /// Viscosities set by a test (`set_viscosity`), by kind; empty: the rows'.
    viscosity: Vec<i64>,
    /// Units of a fluid other than water an edit pushed out of a gap a denser one kept (`build`), by kind: counted.
    /// shortcut: not saved; with water and lava only, lava is never pushed out (it is the denser)
    pub spilt: std::collections::BTreeMap<u8, i64>,
    /// `Ground::moment` at the last step: when it moves, `relay`.
    moment: i64,
    /// The heat of the nodes off their rest (`Therm`), by node: empty in a world of water only.
    heat: Heats,
    /// The last column `wake_water` looked at: the next call goes on after it (not saved).
    wake_at: Option<Col>,
    /// The last ice block `thaw` stepped, when a call steps only a share of them: the next goes on after it (not saved).
    ice_at: Option<(Col, i32)>,
    /// The followed ice blocks and the stored columns in order, listed on a round's first call (`cool_turn`) for
    /// `thaw` and `wake_water` (not saved).
    ice_order: Vec<(Col, i32)>,
    wake_order: Vec<Col>,
    /// Each stored column's aquifer as `seep` last looked it up (not saved).
    aq_of: FxMap<Col, Option<Aq>>,
    /// Columns of `aq_of` taken out since the last `seep` (not saved).
    aq_gone: Vec<Col>,
    /// Each stored tile's one tide as `relay` last gave it to its nodes, where there was one and it moved none of them to be
    /// laid again (not saved).
    tile_eta: FxMap<Col, i32>,
    /// The column `seep`'s look-ups go on from when one call's were not enough (not saved).
    aq_from: Col,
    /// Units of each fluid that froze (`cool`): into its `freeze` block, a block for every U, or, a sheet thinner
    /// than a block frozen through, into nothing. `counted_of(kind)` plus this is what was carried in.
    pub froze: std::collections::BTreeMap<u8, i64>,
    /// Units of each fluid boiled off by a reaction (`react`): steam the air grid will take in (liquids.md step 6).
    /// `counted_of(kind)` plus this and `froze` is what was carried in.
    pub vapour: std::collections::BTreeMap<u8, i64>,
    /// Where fluid boiled off since the caller last took them, (column, layer, kind, units): the steam's places.
    pub boils: Vec<(Col, i32, u8, i64)>,
    /// Blocks frozen (booked in `froze`) whose cell was taken, (column, layer, kind): rock waiting for its cell, set
    /// by the next `cool`'s caller; never liquid again, so it holds no heat to give.
    pub waiting: Vec<(Col, i32, u8)>,
    /// Frozen rock short of a block whose node emptied with no neighbour of its fluid to take it, by (column, fluid):
    /// (the floor it froze at, its units), booked in `froze`, under a block each; it joins the column's next freeze
    /// and is set as a block once it makes one. Saved (a fifth tail).
    /// shortcut: under a block of frozen rock is held unseen until layers in eighths (ADR 0189) can show it
    pub crust: std::collections::BTreeMap<(Col, u8), (i32, i64)>,
    /// J a hot fluid gave ice blocks through their faces (`ice_face`), summed: the lava's side of the flow `thaw`
    /// takes (the energy-balance test).
    pub ice_given: f64,
    /// Layers a gap may hold (`LAYERS`; a test sets fewer, `set_layers`; 0: `LAYERS`).
    most: u8,
    /// Ice blocks whose heat is followed (`phases`; placed, frozen, or touched by an edit), by (column, layer): the units
    /// of the block melted or sublimated so far and of those the sublimated (negative: booked already, `refreeze`),
    /// held in it until the whole block goes. shortcut: not saved (a reload
    /// starts each block's melt again, its units kept; the server watches every ice edit again on load).
    ice: FxMap<(Col, i32), (f64, f64)>,
    /// Ice blocks gone since the caller last took them, (column, layer, units): the cell is air again and `units` of
    /// water are poured there (0: it sublimated, its units are in `vapour`).
    pub thawed: Vec<(Col, i32, i64)>,
    /// The chamber of each of the home's craters (`Body::craters`' order; `World::erupt`): the units of melt over its
    /// rest, and whether its conduit is open (erupting). Empty until the first step of a world with a live one.
    pub chambers: Vec<(f64, bool)>,
    /// Units of lava the chambers poured (`World::erupt`): carried in from below, so `counted_of(lava)` plus what of
    /// it `froze` and boiled to `vapour` is this plus what buckets brought.
    pub erupted: i64,
    /// Ground water off its rest (ADR 0190; `seep`): the touched map cells. Empty in a world without a table.
    pub aquifer: std::collections::BTreeMap<u64, Cell>,
    /// Units the aquifer took in from stored water (negative: gave it): counted, as `sea_extra` is.
    pub ground_extra: i64,
    /// Micro-units the aquifer at rest round the touched cells gave them (its formula, an open edge): with it the
    /// aquifer's own ledger, `ground_ledger`, is 0.
    pub rim: i64,
    /// `dry_films`: what each film has given the air short of a unit. Not saved (a second's worth at most is lost).
    films: FxMap<u32, f64>,
}

/// What one link lets out this step (`Link::v`, `out`, `frac`), of which fluid, and whether it falls into the gap it
/// leads to (its surface under the opening).
#[derive(Clone, Copy)]
struct Out {
    v: i32,
    out: i32,
    frac: i32,
    falls: bool,
    kind: u8,
}
/// A link `carry_out` follows apart: it falls, or leads to a node asleep. Its ends and its place in its part's `outs`.
struct Run {
    from: u32,
    to: u32,
    at: u32,
}
/// What a run of 2^`sh` awake nodes lets out, their links in order, worked out on one thread.
struct Part {
    outs: Vec<Out>,
    runs: Vec<Run>,
}
/// The awake nodes' `Part`s, each 2^`sh` of them, and where in its part each node's links begin.
struct Flows {
    sh: u32,
    first: Vec<u32>,
    parts: Vec<Part>,
}
impl Flows {
    /// Link `back` of the node at place `at` (`Liquids::at`) among the awake.
    fn of(&self, at: u32, back: usize) -> &Out {
        let k = at as usize - 1;
        &self.parts[k >> self.sh].outs[self.first[k] as usize + back]
    }
}
/// What a node's links say of it once the flows are known (`carry_out`): it moves, a node asleep lies beside it, its
/// gap holds layers.
const MOVES: u8 = 1;
const SHORE: u8 = 2;
const LAYERED: u8 = 4;
/// What `carry_out` did: the awake nodes and then those they reached, what their links say of each (`MOVES` and on), and
/// the fluid that came into a layer of another (receiver, kind, units, sender).
struct Moved {
    touched: Vec<u32>,
    states: Vec<u8>,
    foreign: Vec<(u32, u8, i64, u32)>,
}
/// What `gather_in` finds in a run of nodes: each one's state, the fluid come into layers of another, and the heats it
/// mixed (None: one that flows in, or its own, is its rest's, which the ground is asked for after).
#[derive(Default)]
struct Came {
    states: Vec<u8>,
    foreign: Vec<(u32, u8, i64, u32)>,
    mixed: Vec<(u32, Mix, Option<Therm>)>,
}
/// What a node's new heat is mixed from: its water and fluid before the step moved any, and its units that stay.
#[derive(Clone, Copy)]
struct Mix {
    water: i64,
    kind: u8,
    own: i64,
}
/// Node `a`'s heat (its `links`, its state before the step `m`) mixed by what flows in of its own fluid: its own that
/// stays and what came, by units. `rest` answers for a node at rest; None where it does not, or nothing flows in
/// (the bool: it did).
fn mix(a: u32, links: &[Link], m: Mix, flows: &Flows, at: &[u32], heat: &Heats, mut rest: impl FnMut(u32) -> Option<f64>) -> (bool, Option<Therm>) {
    let (mut inn, mut sum, mut cold) = (0i64, 0.0, false);
    for l in links.iter().filter(|l| l.fin > 0) {
        // (only its own fluid mixes in: another's goes to its own layer, `layers_after`)
        if flows.of(at[l.to as usize], l.back as usize).kind == m.kind {
            inn += l.fin as i64;
            match heat.get(&l.to).map(|h| h.t).or_else(|| rest(l.to)) {
                Some(t) => sum += l.fin as f64 * t,
                None => cold = true,
            }
        }
    }
    if inn == 0 {
        return (false, None);
    }
    let h = heat.get(&a).copied().filter(|_| m.own > 0);
    let t0 = if m.own > 0 { h.map(|h| h.t).or_else(|| rest(a)) } else { Some(0.0) };
    let Some(t0) = t0.filter(|_| !cold) else { return (true, None) };
    let t = (t0 * m.own as f64 + sum) / (m.own + inn) as f64;
    (true, Some(Therm { t, ..h.unwrap_or(Therm { t, age: 0.0, frac: 0.0, solid: 0 }) }))
}
/// `f` of each item, in order: on the caller's thread and the pool's, each taking the next, so a step waits for no thread
/// to wake before it starts (handed to the pool whole, the wait was half of a flow's step); without a pool on the
/// caller's.
fn spread<T: Send, R: Send>(pool: Option<&rayon::ThreadPool>, items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    let Some(pool) = pool else { return items.into_iter().map(f).collect() };
    let cells: Vec<std::sync::Mutex<(Option<T>, Option<R>)>> = items.into_iter().map(|x| std::sync::Mutex::new((Some(x), None))).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        while let Some(c) = cells.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            let mut c = c.lock().unwrap();
            c.1 = c.0.take().map(&f);
        }
    };
    pool.in_place_scope(|s| {
        (1..cells.len().min(PAR_THREADS)).for_each(|_| s.spawn(|_| work()));
        work();
    });
    cells.into_iter().map(|c| c.into_inner().unwrap().1.expect("each item done")).collect()
}
/// The nodes of each run of `ch` in `ids` (sorted), a slice each with the id it starts at, so each is written on its own
/// thread.
fn runs_of<'a>(mut nodes: &'a mut [Node], ids: &[u32], ch: usize) -> Vec<(u32, &'a mut [Node])> {
    let mut base = 0;
    (ids.chunks(ch))
        .map(|c| {
            let (x, rest) = std::mem::take(&mut nodes).split_at_mut((c[c.len() - 1] + 1 - base) as usize);
            nodes = rest;
            (std::mem::replace(&mut base, c[c.len() - 1] + 1), x)
        })
        .collect()
}

/// What a level difference needs to move fluid (`pushes`): each body's speed-up a step, each fluid's friction, the
/// densities of layers (empty while only water was stored).
struct Push {
    cgs: [i64; crate::bodies::MAX],
    rows: Vec<i64>,
    dens: Vec<i64>,
    most: usize,
    /// `drops`' answers, kept for a step (empty elsewhere: the links may change between two looks).
    near: Vec<Kept>,
}

/// Whether node a's fluid would move into b across their link (step 3's test, and `lay`'s shore): a thick fluid only
/// while the speed a step gives it outlasts its friction (else it never sleeps).
fn pushes(nodes: &[Node], cols: &FxMap<Col, Vec<u32>>, p: &Push, a: u32, b: u32) -> bool {
    let (x, y) = (&nodes[a as usize], &nodes[b as usize]);
    let (lo, hi) = window(x, y);
    let Some(hy) = (if spreads(nodes, &p.near, a, b) { carry(nodes, cols, &p.dens, p.most, x, y) } else { None }) else { return false };
    let (area, dh) = (x.surface().min(hi) - lo.max(x.bottom()), x.head() - hy.max(lo) - (x.eta - y.eta) as i64);
    let visc = p.rows[(x.kind as usize).min(p.rows.len() - 1)];
    let moving = if visc == 1 { moves(dh) } else { thick_moves(dh, p.cgs[x.col.body() as usize], visc, area) };
    area > 0 && moving
}

fn window(a: &Node, b: &Node) -> (i64, i64) {
    let hi = a.ceil.min(b.ceil);
    (a.floor.max(b.floor) as i64 * U, if hi == OPEN { i64::MAX } else { hi as i64 * U })
}

impl Liquids {
    /// `Push` for this world: each body's pull as its speed-up a step (`cg`), each fluid's friction a step in water's
    /// (`data/fluids.toml` viscosity), layers by density (`carry`) only once a fluid other than water was stored.
    fn push(&self, g: &impl Ground) -> Push {
        let pulls: [f64; crate::bodies::MAX] = std::array::from_fn(|b| g.g(b as u16));
        let rows = if self.viscosity.is_empty() { crate::fluids::FLUIDS.rows.iter().map(|r| r.viscosity as i64).collect() } else { self.viscosity.clone() };
        Push { cgs: pulls.map(cg), rows, dens: if self.other { densities() } else { Vec::new() }, most: self.most(), near: Vec::new() }
    }
    pub fn awake(&self) -> usize {
        self.awake.len()
    }
    /// Body `body`'s ground was put in or taken out (`World::put`, `unload`): what generation gave its columns
    /// is asked again.
    pub fn forget_generated(&mut self, body: u16) {
        self.gen_at.map.retain(|c, _| c.body() != body);
        self.edges.clear(); self.edge_dirty.clear();
    }
    pub fn stored(&self) -> usize {
        self.cols.len()
    }
    /// The gaps of column `c` with their water, if it is stored.
    pub fn column(&self, c: Col) -> Option<impl Iterator<Item = &Node>> {
        self.cols.get(&c).map(|ids| ids.iter().map(|&i| &self.nodes[i as usize]))
    }
    /// Column c holds stored fluid in its gap open to the sky (where snow would lie), not in a cave under it.
    pub fn open_water(&self, c: Col) -> bool {
        self.column(c).is_some_and(|mut n| n.any(|n| n.water > 0 && n.ceil == OPEN))
    }
    /// All water that differs from generation, sorted: for saves, hashes and a joining client.
    pub fn all(&self) -> Vec<ColWater> {
        let mut v: Vec<ColWater> = self.cols.keys().map(|&c| self.col_water(c)).collect();
        v.sort_unstable_by_key(|(c, _)| *c);
        v
    }
    /// What generation was counted to have put into each stored column when it was first stored, in `all`'s order.
    /// A save keeps them: the generated sea follows the tide, so the amount asked again at a load is another, and
    /// the water counted (`counted`) moved by the difference at every load of a world with stored water by the sea
    /// (2 units in a test at a time warp; the developer's worlds a few a load).
    pub fn gens(&self) -> Vec<i64> {
        let mut v: Vec<(Col, i64)> = self.cols.keys().map(|&c| (c, self.gen.get(&c).copied().unwrap_or(0))).collect();
        v.sort_unstable_by_key(|x| x.0);
        v.into_iter().map(|x| x.1).collect()
    }
    /// After `restore` of `cols`: each column's generated share as the save kept it (`gens`), in place of the one
    /// just asked at the load's tide. A save without them (or of another length) keeps what was asked.
    pub fn restore_gens(&mut self, cols: &[ColWater], gens: &[i64]) {
        if gens.len() != cols.len() {
            return;
        }
        for ((c, _), &was) in cols.iter().zip(gens) {
            if let Some(v) = self.gen.get_mut(c) {
                self.gen_total += was - *v;
                *v = was;
            }
        }
    }
    fn col_water(&self, c: Col) -> ColWater {
        (c, self.cols[&c].iter().map(|&i| &self.nodes[i as usize]).map(|n| (n.floor, n.ceil, pack(n.kind, n.water))).collect())
    }
    /// The columns whose water changed by more than the dead band, or settled, since the last call; each is
    /// sent whole. Settled water is sent exactly, so a client ends equal to the server.
    pub fn take_changes(&mut self) -> Vec<ColWater> {
        const DEAD: i64 = U / 64;
        for &i in &self.awake {
            let n = &self.nodes[i as usize];
            if (n.water - n.sent).abs() >= DEAD {
                self.dirty.insert(n.col, ());
            }
        }
        let mut cols: Vec<Col> = self.dirty.drain().map(|(c, _)| c).collect();
        cols.sort_unstable();
        cols.into_iter()
            .map(|c| match self.cols.get(&c) {
                Some(ids) => {
                    for &i in ids {
                        let n = &mut self.nodes[i as usize];
                        n.sent = n.water;
                    }
                    self.col_water(c)
                }
                None => (c, Vec::new()),
            })
            .collect()
    }
    /// The total water stored, in units. Generation's share of it is `generated_total`.
    pub fn total(&self) -> i64 {
        self.total_of(crate::fluids::WATER)
    }
    /// The total of fluid `kind` stored, in units.
    pub fn total_of(&self, kind: u8) -> i64 {
        self.cols.values().flatten().map(|&i| &self.nodes[i as usize]).filter(|n| n.kind == kind).map(|n| n.water).sum()
    }
    /// The units stored by (body, kind): what the map's totals add to a body's seas (`atmos::Totals`).
    pub fn by_body(&self) -> std::collections::BTreeMap<(u16, u8), i64> {
        let mut out = std::collections::BTreeMap::new();
        for n in self.cols.values().flatten().map(|&i| &self.nodes[i as usize]).filter(|n| n.water > 0) {
            *out.entry((n.col.body(), n.kind)).or_default() += n.water;
        }
        out
    }
    /// What generation put into the stored columns.
    pub fn generated_total(&self) -> i64 {
        self.gen_total
    }
    /// The water that differs from the seed's: changed only by water carried in or out (a bucket, creative,
    /// later rain and steam), never by flowing (ADR 0020).
    pub fn counted(&self) -> i64 {
        // (generation's water in caves under the table is `gen_other`'s, ADR 0190: 0 in a world without one)
        let caves = self.gen_other.get(&crate::fluids::WATER).copied().unwrap_or(0);
        self.total() - self.gen_total - caves + self.sea_extra + self.reach_extra.values().sum::<i64>() + self.rain_held.values().sum::<i64>() - self.rained - self.poured + self.ground_extra
    }
    /// The aquifer's own ledger (ADR 0190): its touched cells' water off rest and what they owe their wells, less what
    /// the rest round them gave and what it took in from stored water, in micro-units: always 0.
    pub fn ground_ledger(&self) -> i64 {
        let off: i64 = self.aquifer.values().map(|c| c.dev + c.owed.values().sum::<i64>()).sum();
        off - self.rim - SUB * self.ground_extra
    }

    /// Fills the aquifer cache for every stored column the home has (the first `seep` otherwise asks the map for
    /// every one of a big strike's columns at once: 2.9 s on the tick). Call it where a wait is
    /// a load, before the first tick; what it fills is what `seep` would, so the sim sees the same answers.
    pub fn warm_aquifers(&mut self, g: &impl Ground) {
        if !g.ground_water() {
            return;
        }
        let cols: Vec<Col> = self.cols.keys().copied().collect();
        for c in cols {
            if self.aq_of.contains_key(&c) {
                continue;
            }
            let aq = g.aquifer(c);
            // (as `seep` caches: the home's none too, another body's only once it has one)
            if aq.is_some() || c.body() == 0 {
                self.aq_of.insert(c, aq);
            }
        }
    }

    /// `dt` seconds of ground water (ADR 0190; the server's, once a second):
    /// every stored gap of water alone whose floor lies under its column's table is a well in its map cell, and trades
    /// with it by Peaceman's well index, Q = 2 pi K b / ln(0.198 dx / r_w) (head of the cell less the gap's), b the
    /// gap's wetted height in the aquifer, on the world's clock (ADR 0527: a bucket outruns a
    /// gallery's seep), never
    /// past the cell's head; whole units move, what is short of one waits in the cell. A touched cell draws from its
    /// four neighbours by Darcy (K b, the harmonic mean of K and the mean thickness; at the calendar's pace,
    /// `Ground::calendar`), each one untouched at its table's
    /// rest; a touched cell back within 1/64 m of its rest with nothing owed is dropped, its last bit given to the rest.
    /// shortcut: the cell's head rises over the ground without seeping (water poured into a well runs off through the
    /// rim), only its four neighbours are drawn from (a pump's wider cone needs more), a layered gap takes no part.
    /// At most `AQ_LOOKS` columns new to it are looked up a call, the rest in the next ones: a melt or a cut lake stores
    /// tens of thousands at once.
    pub fn seep(&mut self, g: &impl Ground, dt: f64) {
        if !g.ground_water() {
            return;
        }
        let (pace, um) = (g.calendar(), (U * SUB) as f64);
        // (only the columns with a gap that may be a well: a look at all 140,000 a crater's flood stored was 27 ms)
        let mut cols: Vec<Col> = self.nodes.iter().filter(|n| !n.no_well).map(|n| n.col).collect();
        #[cfg(test)]
        if self.slow_walks {
            cols = self.cols.keys().copied().collect();
        }
        cols.sort_unstable();
        cols.dedup();
        // (a freed node's column may be stored no more)
        cols.retain(|c| self.cols.contains_key(c));
        let mut wells: Vec<(u64, (Col, i32))> = Vec::new();
        // (a column's aquifer is its map's, the same every second: 4 us a look, 26,000 stored columns after rain;
        // home's none is kept too, its map being in when it has ground water, another body's only once it has one)
        for c in std::mem::take(&mut self.aq_gone) {
            if !self.cols.contains_key(&c) {
                self.aq_of.remove(&c);
            }
        }
        let (mut looks, from) = (0, std::mem::take(&mut self.aq_from));
        for c in cols {
            let aq = match self.aq_of.get(&c) {
                Some(&aq) => aq,
                None if c < from => continue,
                None if looks == AQ_LOOKS => {
                    // (from here next: another body's none is not kept, and would be asked first every call)
                    if self.aq_from == Col::default() {
                        self.aq_from = c;
                    }
                    continue;
                }
                None => {
                    looks += 1;
                    let aq = g.aquifer(c);
                    if aq.is_some() || c.body() == 0 {
                        self.aq_of.insert(c, aq);
                    }
                    aq
                }
            };
            let Some(aq) = aq else {
                // (another body's none is asked again: its map may not be in yet)
                if c.body() == 0 {
                    for &a in &self.cols[&c] {
                        self.nodes[a as usize].no_well = true;
                    }
                }
                continue;
            };
            for k in 0..self.cols[&c].len() {
                let a = self.cols[&c][k];
                let floor = self.nodes[a as usize].floor;
                if floor as f64 >= aq.table || g.dry_cave(c, floor) {
                    self.nodes[a as usize].no_well = true;
                    continue;
                }
                let n = &self.nodes[a as usize];
                if n.stack != 1 || (n.water > 0 && n.kind != crate::fluids::WATER) || self.heat.contains_key(&a) {
                    continue;
                }
                let dev = self.aquifer.get(&aq.cell).map_or(0, |x| x.dev);
                let lift = dev as f64 / aq.store();
                let (h, head) = (aq.table + lift, n.head() as f64 / U as f64);
                let diff = h - head;
                if diff.abs() * (U as f64) < 1.0 {
                    continue;
                }
                // the gap's own wetted height, not the aquifer's thickness: a gallery two blocks high is no well
                // through 100 m of rock (ADR 0527)
                let b = (h.max(head).min(n.ceil as f64) - (n.floor as f64).max(aq.base)).max(0.0);
                let wi = 2.0 * std::f64::consts::PI * aq.k * b / (0.198 * aq.dx / R_W).ln();
                // never past the cell's head: an open gap rises a unit a unit, a full closed one K units of head a unit
                let full = n.ceil != OPEN && n.fill() >= n.cap();
                let most = ((diff.abs() * U as f64 / if full { K as f64 } else { 1.0 }) as i64) * SUB;
                // (on the world's clock: the calendar's pace is the cells' trade below, the rain's)
                let mut q = ((wi * diff * dt * um) as i64).clamp(-most, most);
                let owed = self.aquifer.get(&aq.cell).and_then(|x| x.owed.get(&(c, n.floor))).copied().unwrap_or(0);
                if q > 0 {
                    // no more than the cell holds over the gap's floor
                    q = q.min((((aq.rest + lift - (n.floor as f64).max(aq.base)) * aq.store()) as i64).max(0));
                } else {
                    q = q.max(-(n.water * SUB + owed));
                }
                if q == 0 {
                    continue;
                }
                let cell = self.aquifer.entry(aq.cell).or_default();
                cell.dev -= q;
                let o = cell.owed.entry((c, n.floor)).or_default();
                *o += q;
                let whole = *o / SUB;
                *o -= whole * SUB;
                if *o == 0 {
                    cell.owed.remove(&(c, n.floor));
                }
                wells.push((aq.cell, (c, n.floor)));
                if whole != 0 {
                    let n = &mut self.nodes[a as usize];
                    n.water += whole;
                    n.kind = if n.water == 0 { 0 } else { crate::fluids::WATER };
                    self.ground_extra -= whole;
                    self.wake(a);
                    self.dirty.insert(c, ());
                }
            }
        }
        wells.sort_unstable();
        // a well that took no part this second gives back what it was owed
        for (&key, cell) in self.aquifer.iter_mut() {
            let mut back = 0;
            cell.owed.retain(|w, o| {
                let kept = wells.binary_search(&(key, *w)).is_ok();
                if !kept {
                    back += *o;
                }
                kept
            });
            cell.dev += back;
        }
        // the cells by Darcy, each with its neighbours: a touched one by both heads, an untouched one at its rest
        let keys: Vec<u64> = self.aquifer.keys().copied().collect();
        for key in keys {
            let Some(me) = g.aquifer_cell(key) else {
                // no aquifer there any more: its water off rest to the rest
                let cell = self.aquifer.remove(&key).expect("listed");
                self.rim -= cell.dev + cell.owed.values().sum::<i64>();
                continue;
            };
            for nk in me.nb {
                let Some(o) = g.aquifer_cell(nk) else { continue };
                let touched = self.aquifer.contains_key(&nk);
                if touched && nk < key {
                    continue;
                }
                let hm = me.rest + self.aquifer[&key].dev as f64 / me.store();
                let ho = o.rest + if touched { self.aquifer[&nk].dev as f64 / o.store() } else { 0.0 };
                let kh = if me.k > 0.0 && o.k > 0.0 { 2.0 * me.k * o.k / (me.k + o.k) } else { 0.0 };
                let bm = 0.5 * ((hm - me.base).max(0.0) + (ho - o.base).max(0.0));
                // never past equal heads (a fast rock's K moves more in a step than levels the pair): an untouched
                // neighbour holds its rest, a touched one gives what it takes
                let level = ((ho - hm) / (1.0 / me.store() + if touched { 1.0 / o.store() } else { 0.0 })) as i64;
                let q = ((kh * bm * (ho - hm) * dt * pace * um) as i64).clamp(level.min(0), level.max(0));
                self.aquifer.get_mut(&key).expect("listed").dev += q;
                if touched {
                    self.aquifer.get_mut(&nk).expect("listed").dev -= q;
                } else {
                    self.rim += q;
                }
            }
        }
        let mut gone = Vec::new();
        for (&key, cell) in &self.aquifer {
            let band = g.aquifer_cell(key).map_or(0.0, |a| a.store() / 64.0);
            if cell.owed.is_empty() && (cell.dev.abs() as f64) <= band {
                gone.push((key, cell.dev));
            }
        }
        for (key, dev) in gone {
            self.aquifer.remove(&key);
            self.rim -= dev;
        }
    }
    /// Rain (or a spring) brings `units` into reach `acct` (`rain_held`; W5: the air's runoff, `Weather::tick`):
    /// it raises the reach's live water and runs on down to the sea.
    pub fn rain(&mut self, acct: u32, units: i64) {
        if acct == SEA {
            self.sea_extra += units;
        } else if units != 0 {
            *self.rain_held.entry(acct).or_default() += units;
        }
        self.rained += units;
    }
    /// The water cycle (ADR 0236 stage 3): the stores of the coarse land the stored water owns from now (`Ground::coarse`
    /// of every stored column with open water; `hydro::Land::own`), each with its inlet, the column of it standing
    /// highest, where what the land runs in is poured (`pour_inlets`).
    pub fn own(&mut self, g: &impl Ground) -> Vec<u32> {
        let mut best: std::collections::BTreeMap<u32, (i64, Col)> = Default::default();
        let mut cols: Vec<Col> = self.cols.keys().copied().collect();
        cols.sort_unstable();
        for c in cols {
            let Some(a) = self.column_open(c) else { continue };
            let n = &self.nodes[a as usize];
            if n.water == 0 {
                continue;
            }
            let s = n.surface();
            let key = acct_at(&mut self.river_at, &mut self.coarse_at, &mut self.gen_at, g, c);
            if key != SEA && best.get(&key).is_none_or(|b| s > b.0) {
                best.insert(key, (s, c));
            }
        }
        self.inlets = best.iter().map(|(&k, &(_, c))| (k, c)).collect();
        best.into_keys().collect()
    }
    /// `own` asking generation for every column (`Ground::coarse`), no cache: the reference.
    #[cfg(test)]
    pub fn own_ref(&mut self, g: &impl Ground) -> Vec<u32> {
        let mut best: std::collections::BTreeMap<u32, (i64, Col)> = Default::default();
        let mut cols: Vec<Col> = self.cols.keys().copied().collect();
        cols.sort_unstable();
        for c in cols {
            let Some(a) = self.column_open(c) else { continue };
            let n = &self.nodes[a as usize];
            if n.water == 0 {
                continue;
            }
            let s = n.surface();
            let key = if g.cycle() { g.coarse(c) } else { river_of(&mut self.river_at, g, c).0 };
            if key != SEA && best.get(&key).is_none_or(|b| s > b.0) {
                best.insert(key, (s, c));
            }
        }
        self.inlets = best.iter().map(|(&k, &(_, c))| (k, c)).collect();
        best.into_keys().collect()
    }
    /// What the stored water gave the coarse land's stores (negative: took) since the last call, by key (the sea's as
    /// `SEA`): out of its books, as water carried out (`rained` less).
    pub fn hand(&mut self) -> std::collections::BTreeMap<u32, i64> {
        let mut out = std::mem::take(&mut self.reach_extra);
        out.retain(|_, x| *x != 0);
        if self.sea_extra != 0 {
            *out.entry(SEA).or_default() += std::mem::take(&mut self.sea_extra);
        }
        let x = out.values().sum::<i64>();
        self.rained -= x;
        self.cycle_out += x;
        out
    }
    /// What the coarse land ran into the stores the stored water owns (`hydro::Land::handed`): poured at their inlets,
    /// counted as water carried in (`rained`).
    pub fn take(&mut self, handed: std::collections::BTreeMap<u32, i64>) {
        for (k, x) in handed {
            *self.rain_held.entry(k).or_default() += x;
            self.rained += x;
            self.cycle_in += x;
        }
    }
    /// A step of the inlets: each pours its share (`inlet_share`) of what it holds into its column's open water, or
    /// takes what is owed from it; a store with no inlet stored any more gives what it holds back to the land.
    fn pour_inlets(&mut self, g: &impl Ground) {
        let keys: Vec<u32> = self.rain_held.keys().copied().collect();
        for k in keys {
            let held = self.rain_held[&k];
            let at = self.inlets.get(&k).and_then(|&c| self.column_open(c));
            let Some(a) = at else {
                self.rain_held.remove(&k);
                self.book(k, held);
                continue;
            };
            let u = inlet_share(held).max(-self.nodes[a as usize].water);
            if u != 0 {
                let n = &mut self.nodes[a as usize];
                n.water += u;
                let c = n.col;
                self.dirty.insert(c, ());
                self.wake(a);
            }
            let left = held - u;
            if left == 0 {
                self.rain_held.remove(&k);
            } else {
                self.rain_held.insert(k, left);
            }
        }
        let _ = g;
    }
    fn book(&mut self, acct: u32, units: i64) {
        if acct == SEA {
            self.sea_extra += units;
        } else if units != 0 {
            *self.reach_extra.entry(acct).or_default() += units;
        }
    }

    /// A client's copy: column `c` becomes what the server sent (no links: a client does not simulate).
    pub fn set_column(&mut self, (c, gaps): &ColWater) {
        self.remove(*c, false);
        if gaps.is_empty() {
            return;
        }
        self.other |= gaps.iter().any(|g| unpack(g.2).0 != 0);
        let ids = gaps.iter().map(|&(floor, ceil, w)| (floor, ceil, unpack(w))).map(|(floor, ceil, (kind, water))| self.alloc(Node { col: *c, floor, ceil, water, links: Links::default(), quiet: u16::MAX, kind, base: 0, above: 0, press: 0, stack: 1, layer: 0, rim: true, sent: water, drag: 0, grad: 0, lat: 0, lacc: 0, top: 0, eta: 0, laid: 0, no_well: false })).collect();
        self.cols.insert(*c, ids);
        self.edge_changed(*c);
        self.tiles.entry(c.tile()).or_default().push(*c);
        if self.other {
            self.restack(*c);
        }
    }

    /// Each gap of column c's layers, bottom-up as they lie in its list: what lies under and over each and how hard
    /// the layers over it press (by density, in its own fluid's units of head).
    fn restack(&mut self, c: Col) {
        let Some(ids) = self.cols.get(&c) else { return };
        let dens = densities();
        let d = |k: u8| dens[(k as usize).min(dens.len() - 1)];
        let mut k = 0;
        while k < ids.len() {
            let floor = self.nodes[ids[k] as usize].floor;
            let e = k + ids[k..].iter().take_while(|&&i| self.nodes[i as usize].floor == floor).count();
            let total: i64 = ids[k..e].iter().map(|&i| self.nodes[i as usize].water).sum();
            let mut base = 0;
            for x in k..e {
                let da = d(self.nodes[ids[x] as usize].kind);
                let press = ids[x + 1..e].iter().map(|&i| &self.nodes[i as usize]).map(|o| (o.water as i128 * d(o.kind) as i128 / da as i128) as i64).sum();
                let n = &mut self.nodes[ids[x] as usize];
                (n.base, n.above, n.press, n.stack, n.layer) = (base, total - base - n.water, press, (e - k) as u8, (x - k) as u8);
                base += n.water;
            }
            k = e;
        }
    }

    /// The nodes of column c's gap on floor `floor`, bottom-up.
    fn gap(&self, c: Col, floor: i32) -> Vec<u32> {
        self.cols.get(&c).into_iter().flatten().copied().filter(|&i| self.nodes[i as usize].floor == floor).collect()
    }

    /// A new layer of fluid `kind` in column c's gap on floor `floor`, empty, `at` from the bottom of the gap's
    /// layers: linked to every neighbour's gap it opens onto, awake. (`restack` after the units are in.)
    fn add_layer(&mut self, g: &impl Ground, c: Col, floor: i32, kind: u8, at: usize) -> u32 {
        let ids = self.cols[&c].clone();
        let first = ids.iter().position(|&i| self.nodes[i as usize].floor == floor).expect("the gap is stored");
        let s = &self.nodes[ids[first] as usize];
        let n = Node { col: c, floor, ceil: s.ceil, water: 0, kind, base: 0, above: 0, press: 0, stack: 1, layer: 0, links: Links::default(), quiet: 0, rim: s.rim, sent: 0, drag: s.drag, grad: s.grad, lat: 0, lacc: 0, top: s.top, eta: s.eta, laid: s.laid, no_well: false };
        let a = self.alloc(n);
        let width = ids[first..].iter().take_while(|&&i| self.nodes[i as usize].floor == floor).count();
        self.cols.get_mut(&c).unwrap().insert(first + at.min(width), a);
        for (sa, d) in g.neighbours(c).into_iter().enumerate() {
            let Some(d) = d else { continue };
            let Some(nb) = self.cols.get(&d).cloned() else { continue };
            let sb = g.neighbours(d).iter().position(|&e| e == Some(c)).unwrap_or(sa ^ 1);
            for b in nb {
                let (lo, hi) = window(&self.nodes[a as usize], &self.nodes[b as usize]);
                if lo < hi {
                    self.link(a, b, sa as u8, sb as u8, (0, 0));
                }
            }
        }
        self.other = true;
        self.wake(a);
        self.dirty.insert(c, ());
        a
    }

    /// Drops empty layer a from its gap (it holds others): its links go, its heat's crust to a neighbour of its fluid.
    /// Its index is freed by the caller once the awake list no longer holds it.
    fn drop_layer(&mut self, a: u32) {
        let c = self.nodes[a as usize].col;
        if let Some(h) = self.heat.remove(&a) {
            self.hand_crust(a, self.nodes[a as usize].kind, &h);
        }
        for l in std::mem::take(&mut self.nodes[a as usize].links) {
            self.unlink(l.to, l.back as usize);
        }
        self.cols.get_mut(&c).unwrap().retain(|&i| i != a);
        self.dirty.insert(c, ());
    }

    /// A node of fluid with heat that froze or flowed out through hands the crust it froze short of a block to a
    /// neighbour of the same fluid (what froze in a pool makes its blocks wherever the rest flowed), else its column
    /// keeps it (`crust`): a sheet's rock joins the next freeze there and sets a block once it makes a whole one.
    fn hand_crust(&mut self, a: u32, kind: u8, h: &Therm) {
        if h.solid <= 0 {
            return;
        }
        let b = self.nodes[a as usize].links.iter().map(|l| l.to).find(|&b| self.nodes[b as usize].kind == kind && self.nodes[b as usize].water > 0);
        if let Some(b) = b {
            let t = self.heat.get(&b).map_or(h.t, |x| x.t);
            let e = self.heat.or_insert(b, Therm { t, age: h.age, frac: 0.0, solid: 0 });
            e.solid += h.solid;
            return;
        }
        let (col, floor) = (self.nodes[a as usize].col, self.nodes[a as usize].floor);
        let e = self.crust.entry((col, kind)).or_insert((floor, 0));
        e.0 = e.0.min(floor);
        e.1 += h.solid;
        // a whole block: set at the first free cell at or over its floor (the caller's, as `waiting` is)
        while e.1 >= U {
            e.1 -= U;
            self.waiting.push((col, e.0, kind));
        }
        if e.1 == 0 {
            self.crust.remove(&(col, kind));
        }
    }

    /// `units` of fluid `kind` at `t` C come into node a: a fluid with heat mixes its heat by units (water carries none).
    fn warm(&mut self, g: &impl Ground, a: u32, kind: u8, units: i64, t: f64) {
        if kind == crate::fluids::WATER || crate::fluids::FLUIDS.now().get(kind).heat.is_none() {
            return;
        }
        let was = self.nodes[a as usize].water;
        let t0 = if was > 0 { self.temp_of(g, a) } else { 0.0 };
        let e = self.heat.or_insert(a, Therm { t: 0.0, age: 0.0, frac: 0.0, solid: 0 });
        e.t = (t0 * was as f64 + t * units as f64) / (was + units).max(1) as f64;
    }

    /// The fluid that flowed this step into gaps holding other fluids (`foreign`: receiver, kind, units, sender) joins
    /// its own layer there, or lies as a new one by density, or past the cap is pushed out and booked; then every gap
    /// of these columns and of the touched layered ones loses its empty layers, joins neighbouring layers of one fluid,
    /// lets a denser layer over a lighter one sink through it a step (`sink_rate`), and is restacked.
    fn layers_after(&mut self, g: &impl Ground, foreign: Vec<(u32, u8, i64, u32)>, touched: &[u32]) {
        let rows = crate::fluids::FLUIDS.now();
        let most = self.most();
        let mut cols: Vec<Col> = touched.iter().map(|&a| &self.nodes[a as usize]).filter(|n| n.stack > 1).map(|n| n.col).collect();
        for (a, kind, units, from) in foreign {
            let (c, floor) = (self.nodes[a as usize].col, self.nodes[a as usize].floor);
            cols.push(c);
            let t = self.temp_of(g, from);
            let gap = self.gap(c, floor);
            let to = match gap.iter().copied().find(|&i| self.nodes[i as usize].kind == kind && self.nodes[i as usize].water > 0) {
                Some(i) => Some(i),
                None if gap.len() < most => {
                    // under the first lighter layer
                    let d = rows.get(kind).density;
                    let at = gap.iter().position(|&i| self.nodes[i as usize].water > 0 && rows.get(self.nodes[i as usize].kind).density < d).unwrap_or(gap.len());
                    Some(self.add_layer(g, c, floor, kind, at))
                }
                None => None,
            };
            match to {
                Some(i) => {
                    self.warm(g, i, kind, units, t);
                    self.nodes[i as usize].water += units;
                    self.wake(i);
                }
                None => self.spill(g, c, kind, units),
            }
        }
        cols.sort_unstable();
        cols.dedup();
        let mut dropped = Vec::new();
        for c in cols {
            let floors: Vec<i32> = {
                let mut f: Vec<i32> = self.cols[&c].iter().map(|&i| self.nodes[i as usize].floor).collect();
                f.dedup();
                f
            };
            for floor in floors {
                self.sink(g, c, floor);
                let gap = self.gap(c, floor);
                if gap.len() < 2 {
                    continue;
                }
                // empty layers go (a dry gap keeps one node), and two layers of one fluid that came to touch are one
                let mut keep: Vec<u32> = Vec::new();
                for (x, &i) in gap.iter().enumerate() {
                    let n = &self.nodes[i as usize];
                    let joins = keep.last().copied().filter(|&p| n.water > 0 && self.nodes[p as usize].kind == n.kind);
                    if let Some(p) = joins {
                        let (k, w, t) = (n.kind, n.water, self.temp_of(g, i));
                        self.warm(g, p, k, w, t);
                        self.nodes[p as usize].water += w;
                        self.nodes[i as usize].water = 0;
                        // (water's `frac` is progress, not matter, `phases`: the kept node's is enough)
                        if let Some(h) = self.heat.remove(&i) {
                            if let Some(e) = self.heat.get_mut(&p) {
                                (e.frac, e.solid) = (e.frac + h.frac, e.solid + h.solid);
                            }
                        }
                        self.wake(p);
                    } else if n.water > 0 || (keep.is_empty() && x == gap.len() - 1) {
                        if n.water == 0 {
                            self.nodes[i as usize].kind = 0;
                        }
                        keep.push(i);
                        continue;
                    }
                    self.drop_layer(i);
                    dropped.push(i);
                }
            }
            self.restack(c);
        }
        if !dropped.is_empty() {
            dropped.sort_unstable();
            self.awake.retain(|a| dropped.binary_search(a).is_err());
            self.free.extend(dropped);
        }
    }

    /// The first denser layer over a lighter one in column c's gap on floor `floor` sinks through it by a step's
    /// worth (`sink_rate`): into the layer of its fluid under the lighter one, or a new one there; at the cap into
    /// its fluid's layer further down, else the stack stays as it is. An overturning gap stays awake.
    fn sink(&mut self, g: &impl Ground, c: Col, floor: i32) {
        let gap = self.gap(c, floor);
        let rows = crate::fluids::FLUIDS.now();
        let dens = |i: u32| rows.get(self.nodes[i as usize].kind).density as f64;
        let Some(x) = (0..gap.len().saturating_sub(1)).find(|&x| self.nodes[gap[x] as usize].water > 0 && self.nodes[gap[x + 1] as usize].water > 0 && dens(gap[x + 1]) > dens(gap[x])) else { return };
        let (light, heavy) = (gap[x], gap[x + 1]);
        let kind = self.nodes[heavy as usize].kind;
        let visc = if self.viscosity.is_empty() { rows.get(self.nodes[light as usize].kind).viscosity as i64 } else { self.viscosity[(self.nodes[light as usize].kind as usize).min(self.viscosity.len() - 1)] };
        let s = sink_rate(dens(light), dens(heavy), visc, g.g(c.body())).min(self.nodes[heavy as usize].water);
        let to = match x.checked_sub(1).map(|y| gap[y]).filter(|&y| self.nodes[y as usize].kind == kind) {
            Some(y) => y,
            None if gap.len() < self.most() => self.add_layer(g, c, floor, kind, x),
            // no room for a new layer: through the lighter ones to its own fluid's layer further down
            None => match gap[..x].iter().rev().copied().find(|&y| self.nodes[y as usize].kind == kind && self.nodes[y as usize].water > 0) {
                Some(y) => y,
                None => return,
            },
        };
        let t = self.temp_of(g, heavy);
        self.warm(g, to, kind, s, t);
        self.nodes[to as usize].water += s;
        self.nodes[heavy as usize].water -= s;
        for i in self.gap(c, floor) {
            self.wake(i);
        }
        self.dirty.insert(c, ());
    }

    /// `units` of fluid `kind` with no room in column c's gap: water to the column's open water's account (as a block
    /// set into it, ADR 0071), another fluid to `spilt`. Counted either way.
    fn spill(&mut self, g: &impl Ground, c: Col, kind: u8, units: i64) {
        if kind == crate::fluids::WATER {
            let acct = acct_at(&mut self.river_at, &mut self.coarse_at, &mut self.gen_at, g, c);
            self.book(acct, units);
        } else {
            *self.spilt.entry(kind).or_default() += units;
        }
    }

    /// Tile `t` as the clients are told it: each column's water as `take_changes` last listed it. The current
    /// water would leak a neighbour's change within the dead band, and when that change undid itself while
    /// the column slept, nothing would ever send the client the undo.
    pub fn tile_sent(&self, t: Col) -> Vec<ColWater> {
        let mut v: Vec<ColWater> = self.tiles.get(&t).into_iter().flatten().map(|&c| (c, self.cols[&c].iter().map(|&i| &self.nodes[i as usize]).map(|n| (n.floor, n.ceil, pack(n.kind, n.sent))).collect())).collect();
        v.sort_unstable_by_key(|w| w.0);
        v
    }
    /// A tile's stored columns, sorted (empty: all of it is as generation gives it).
    pub fn tile(&self, t: Col) -> Vec<ColWater> {
        let mut v: Vec<ColWater> = self.tiles.get(&t).into_iter().flatten().map(|&c| self.col_water(c)).collect();
        v.sort_unstable_by_key(|w| w.0);
        v
    }
    /// Whether tile `t` holds stored water.
    pub fn wet(&self, t: Col) -> bool {
        self.tiles.contains_key(&t)
    }
    /// The wet tiles among the columns i0..i0+span, j0..j0+span of a face, sorted.
    pub fn wet_tiles(&self, body: u16, face: u8, i0: i32, j0: i32, span: i32) -> Vec<Col> {
        let mut v = Vec::new();
        if self.tiles.is_empty() {
            return v;
        }
        for ti in i0 / TILE..(i0 + span + TILE - 1) / TILE {
            for tj in j0 / TILE..(j0 + span + TILE - 1) / TILE {
                let t = Col::new(body, face, ti, tj);
                if self.tiles.contains_key(&t) {
                    v.push(t);
                }
            }
        }
        v.sort_unstable();
        v
    }
    /// Whether all water stored in tile `t` is asleep.
    pub fn tile_settled(&self, t: Col) -> bool {
        self.tiles.get(&t).into_iter().flatten().flat_map(|c| &self.cols[c]).all(|&i| self.nodes[i as usize].quiet == u16::MAX)
    }
    /// A client's copy: tile `t` becomes what the server sent.
    pub fn set_tile(&mut self, t: Col, cols: &[ColWater]) {
        for c in self.tiles.get(&t).cloned().unwrap_or_default() {
            self.remove(c, false);
        }
        for c in cols {
            self.set_column(c);
        }
    }

    /// Stores columns as a save left them: their water poured into the gaps the terrain has now, asleep.
    pub fn restore(&mut self, g: &impl Ground, cols: &[ColWater]) {
        // the save was taken after its second's `relay`: a loaded world steps as the running one did
        self.moment = g.moment();
        for (c, gaps) in cols {
            let wet = intervals(gaps.iter().map(|&(floor, ceil, w)| (floor, ceil, unpack(w))));
            self.other |= wet.iter().any(|w| w.3 != 0);
            self.remove(*c, false);
            self.build(g, *c, &wet, false);
            // ground that changed since (a strike's bowl under water stored before it): it finds its level again
            if self.cols.get(c).is_some_and(|ids| ids.iter().any(|&a| !gaps.iter().any(|x| x.0 == self.nodes[a as usize].floor))) {
                self.wake_col(*c);
            }
        }
        // a river's water was moving when it was saved: it runs on (the sea's and a pond's sleep)
        for (c, _) in cols {
            for a in self.cols.get(c).cloned().unwrap_or_default() {
                if self.nodes[a as usize].drag > 0 && self.nodes[a as usize].water > 0 {
                    self.wake(a);
                }
            }
        }
        // water parked mid-flow (`budget`, ADR 0468) loads asleep: a column whose water would still move to or from a
        // neighbour is parked again, so a player coming near wakes it as in the running world
        let pu = self.push(g);
        for (c, _) in cols {
            let Some(ids) = self.cols.get(c) else { continue };
            let moves = |a: u32| {
                let n = &self.nodes[a as usize];
                n.quiet == u16::MAX && n.links.iter().any(|l| pushes(&self.nodes, &self.cols, &pu, a, l.to) || pushes(&self.nodes, &self.cols, &pu, l.to, a))
            };
            if ids.iter().any(|&a| moves(a)) {
                self.parked.entry(c.tile()).or_default().insert(*c);
            }
        }
    }

    /// After `restore` of `cols` and the save's accounts: the sea, a lake or a river over ground that changed since it was
    /// stored (a strike's rim or bowl in the sea) is as generation gives it there, the difference to its account, and
    /// stored no more. Left as `restore` poured it, it stood blocks over the sea (or under it) and ran out over it as a
    /// wave. Only what was that water: three quarters as deep as it stood over the old ground, or more, and no further over
    /// its level than the ground moved and a block. A room bailed dry stays dry. (A cave's gap under the bed is left.)
    pub fn level_reshaped(&mut self, g: &impl Ground, cols: &[ColWater]) {
        let mut level = Vec::new();
        for (c, gaps) in cols {
            let (Some(&(floor, OPEN, w)), Some(&a)) = (gaps.last(), self.cols.get(c).and_then(|ids| ids.last())) else { continue };
            let n = &self.nodes[a as usize];
            let moved = (n.floor - floor).abs() as i64 * U;
            if moved == 0 || n.ceil != OPEN || n.kind != crate::fluids::WATER || n.stack > 1 || self.heat.contains_key(&a) {
                continue;
            }
            let (lo, hi) = g.generated(*c);
            let ((kind, w), deep) = (unpack(w), hi - floor as i64 * U);
            if lo >= hi || n.floor as i64 * U != lo || kind != crate::fluids::WATER || w < deep * 3 / 4 || w - deep > moved + U {
                continue;
            }
            let n = &mut self.nodes[a as usize];
            let d = n.water - (hi - lo);
            (n.water, n.sent) = (hi - lo, hi - lo);
            let acct = acct_at(&mut self.river_at, &mut self.coarse_at, &mut self.gen_at, g, *c);
            self.book(acct, d);
            level.push(*c);
        }
        self.forget(g, level);
    }

    /// Takes back what a frozen sea's columns spilt onto their ice before they were stored without it (saves of 26 and
    /// older, `generated_wet`): the water lying on the generated sheet goes, what lies under it is as generation gives it,
    /// the difference to each column's account, and a column no edit changed is stored no more. How many units it took
    /// off the ice. (What a player poured onto the sheet goes with it.)
    pub fn clear_sheets(&mut self, g: &impl Ground) -> i64 {
        let mut cols: Vec<Col> = self.cols.keys().copied().collect();
        cols.sort_unstable();
        let (mut took, mut gone) = (0, FxMap::<u32, ()>::default());
        for c in cols {
            let (lo, hi) = g.generated(c);
            if lo >= hi {
                continue;
            }
            let Some(z) = g.grown(c).into_iter().find(|&z| (z as i64) * U < hi && (z as i64 + 1) * U >= hi) else { continue };
            let ids = self.cols[&c].clone();
            if ids.iter().any(|&a| self.nodes[a as usize].kind != crate::fluids::WATER || self.nodes[a as usize].stack > 1) {
                continue;
            }
            let acct = acct_at(&mut self.river_at, &mut self.coarse_at, &mut self.gen_at, g, c);
            // the gap on the sheet, and the one under it down to the bed: a column of these alone is as generation made it
            let mut own = 0;
            for &a in &ids {
                let n = &mut self.nodes[a as usize];
                let want = if n.floor == z + 1 {
                    own += (n.ceil == OPEN) as usize;
                    took += n.water;
                    0
                // (not a room walled off and bailed: the sea's is full but for its pressure)
                } else if n.ceil == z && n.floor as i64 * U == lo && n.water >= n.cap() - U / 8 {
                    own += 1;
                    z as i64 * U - lo + (hi - z as i64 * U) / K
                } else {
                    continue;
                };
                let d = n.water - want;
                (n.water, n.sent) = (want, want);
                self.book(acct, d);
            }
            // (a wall built up to the ice has no gap under it: not as generation made it)
            if own == ids.len() && own == 1 + (lo < z as i64 * U) as usize {
                let w: i64 = ids.iter().map(|&a| self.nodes[a as usize].water).sum();
                self.take_out(c, false);
                let rec = self.gen.remove(&c).unwrap_or(0);
                self.gen_total -= rec;
                self.book(acct, w - rec);
                gone.extend(ids.into_iter().map(|a| (a, ())));
            }
        }
        self.awake.retain(|a| !gone.contains_key(a));
        took
    }

    fn alloc(&mut self, n: Node) -> u32 {
        match self.free.pop() {
            Some(i) => {
                self.nodes[i as usize] = n;
                i
            }
            None => {
                self.nodes.push(n);
                (self.nodes.len() - 1) as u32
            }
        }
    }

    /// The open node of column c's water, if it is stored and has one.
    pub fn column_open(&self, c: Col) -> Option<u32> {
        self.cols.get(&c)?.iter().copied().find(|&a| self.nodes[a as usize].ceil == OPEN && self.nodes[a as usize].kind == crate::fluids::WATER)
    }
    /// Pours `units` of water onto node a, counted as carried in (`poured`), and sends it.
    pub fn lift(&mut self, a: u32, units: i64) {
        let n = &mut self.nodes[a as usize];
        n.water += units;
        self.poured += units;
        let c = n.col;
        self.dirty.insert(c, ());
    }
    /// Wakes column c's stored nodes, if it has any.
    pub fn wake_col(&mut self, c: Col) {
        for a in self.cols.get(&c).cloned().unwrap_or_default() {
            self.wake(a);
        }
    }

    /// The water's work budget and simulation distance before a step (ADR 0468): `rank` gives a tile's distance to
    /// the nearest player (any whole number, smaller nearer) or None out of reach, asked once a tile every PARK_EVERY
    /// steps. The parked tiles are looked at a share a step, each once in PARK_EVERY steps (in key order from a cursor),
    /// and those in reach are woken whatever the cap. At every step the awake nodes out of reach are put to sleep (so
    /// water running out of reach stops at its edge), and past `cap` awake nodes those ranked last (by rank, then node):
    /// a parked pool a player comes to wakes while a farther flood holds the cap. A node put to sleep keeps its water
    /// and loses its speed, as one that settles; its column is parked, never lost. Only counts and the players' places
    /// decide, never the clock: a replay steps the same water.
    pub fn budget(&mut self, rank: impl Fn(Col) -> Option<u32>, cap: usize) {
        if self.steps.is_multiple_of(PARK_EVERY) {
            self.ranks.clear();
        }
        let ranks = &mut self.ranks;
        let mut rank_of = |t: Col| *ranks.entry(t).or_insert_with(|| rank(t));
        self.awake.sort_unstable();
        self.awake.dedup();
        if !self.parked.is_empty() {
            // (a share a step: a far tile stays parked, and ranking them all on one step grew with the map)
            let k = self.parked.len().div_ceil(PARK_EVERY as usize);
            let from = self.park_at;
            let look: Vec<Col> = self.parked.range(from..).chain(self.parked.range(..from)).take(k).map(|(t, _)| *t).collect();
            self.park_at = look.last().map_or(Col(0), |t| Col(t.0 + 1));
            for t in look {
                if rank_of(t).is_none() {
                    continue;
                }
                for c in self.parked.remove(&t).unwrap_or_default() {
                    // (`wake_col`, field by field beside the ranks)
                    for &a in self.cols.get(&c).map_or(&[][..], |v| &v[..]) {
                        self.nodes[a as usize].quiet = 0;
                        self.awake.push(a);
                    }
                }
            }
            self.awake.sort_unstable();
            self.awake.dedup();
        }
        let mut keep: Vec<(u32, u32)> = Vec::with_capacity(self.awake.len());
        let mut out = Vec::new();
        // (the awake list is by node, and a column's nodes mostly lie together: the last tile's rank is kept)
        let mut last: Option<(Col, Option<u32>)> = None;
        for &a in &self.awake {
            let t = self.nodes[a as usize].col.tile();
            let r = match last {
                Some((lt, r)) if lt == t => r,
                _ => rank_of(t),
            };
            last = Some((t, r));
            match r {
                Some(r) => keep.push((r, a)),
                None => out.push(a),
            }
        }
        if keep.len() > cap {
            keep.sort_unstable();
            out.extend(keep.drain(cap..).map(|x| x.1));
        }
        if out.is_empty() {
            return;
        }
        self.parked_nodes += out.len() as u64;
        out.sort_unstable();
        self.awake.retain(|a| out.binary_search(a).is_err());
        for a in out {
            let n = &mut self.nodes[a as usize];
            // (as a node falls asleep in `step`)
            (n.quiet, n.laid) = (u16::MAX, n.eta);
            for l in &mut n.links {
                (l.v, l.out, l.frac, l.fin, l.vin) = (0, 0, 0, 0, 0);
            }
            let c = n.col;
            if n.water != n.sent {
                self.dirty.insert(c, ());
            }
            self.slept.push(a);
            self.parked.entry(c.tile()).or_default().insert(c);
        }
    }
    /// The columns `budget` holds parked, and the nodes it has put to sleep since the start.
    pub fn parked(&self) -> (usize, u64) {
        (self.parked.values().map(|v| v.len()).sum(), self.parked_nodes)
    }

    /// Stores column `c` (with the water generation gives it) if it is not stored yet.
    pub fn materialize(&mut self, g: &impl Ground, c: Col) {
        if self.cols.contains_key(&c) {
            return;
        }
        let mut wet = generated_wet(g, c);
        wet.extend(g.generated_other(c));
        // asleep: generated water is level; a neighbour's flow wakes it
        self.build(g, c, &wet, false);
    }

    /// Builds column `c`'s nodes from its gaps and pours `wet` into them: intervals of water in units, each
    /// with the units it held under pressure, which stay with the gap that holds the interval's bottom. Fluid
    /// in what is solid now goes to the gap above it (water with a side to go to was taken out before, `aside`).
    /// Each interval is of one fluid (its fourth number) and lies on what came before it in its gap, a layer of its
    /// own unless it is the fluid of the layer it lies on (where an edit joins two gaps, the upper's fluid lies on the
    /// lower's, and a denser one sinks from there); past the cap of layers it joins its own fluid's layer there, else
    /// is pushed out and booked (`spill`).
    fn build(&mut self, g: &impl Ground, c: Col, wet: &[(i64, i64, i64, u8)], wake: bool) {
        if let std::collections::hash_map::Entry::Vacant(e) = self.gen.entry(c) {
            let units = generated_wet(g, c).iter().map(|w| w.1 - w.0 + w.2).sum();
            e.insert(units);
            self.gen_total += units;
            for (lo, hi, extra, kind) in g.generated_other(c) {
                *self.gen_other.entry(kind).or_default() += hi - lo + extra;
            }
        }
        self.other |= wet.iter().any(|w| w.3 != 0);
        let gaps = g.gaps(c);
        let mut stacks: Vec<Vec<(u8, i64)>> = vec![Vec::new(); gaps.len()];
        for &(lo, hi, extra, kind) in wet {
            let k = gaps.iter().rposition(|&(f, _)| f as i64 * U <= lo).unwrap_or(0);
            self.put(g, c, &mut stacks[k], extra, kind);
            for (k, &(f, cl)) in gaps.iter().enumerate() {
                let (gl, gh) = (f as i64 * U, if cl == OPEN { i64::MAX } else { cl as i64 * U });
                self.put(g, c, &mut stacks[k], (hi.min(gh) - lo.max(gl)).max(0), kind);
            }
            // the parts in solid layers (under each gap, down to the gap below): each rises into the gap above it,
            // unless that gap's floor stands over generation's still water here (the sea's, a lake's): a block set
            // into its surface pushed it out, and on top of the block it stood as a puddle over the sea for good
            // (ADR 0071); it joins the water's account instead, as a splash does when it is forgotten. A river's
            // runs off the block on its own (a dam and a pillar's tests hold it to that)
            let (glo, ghi) = g.generated(c);
            let mut below = i64::MIN;
            for (k, &(f, cl)) in gaps.iter().enumerate() {
                let gl = f as i64 * U;
                let part = (hi.min(gl) - lo.max(below)).max(0);
                // (only what lay under generation's level: water standing over it, poured or carried, still rises)
                let sunk = if kind == crate::fluids::WATER && !g.real_water(c) && glo < ghi && gl >= ghi && g.river(c).is_none() { (hi.min(gl).min(ghi) - lo.max(below)).max(0) } else { 0 };
                if sunk != 0 {
                    let acct = acct_at(&mut self.river_at, &mut self.coarse_at, &mut self.gen_at, g, c);
                    self.book(acct, sunk);
                }
                self.put(g, c, &mut stacks[k], part - sunk, kind);
                below = if cl == OPEN { i64::MAX } else { cl as i64 * U };
            }
        }
        let mut ids: Vec<u32> = Vec::with_capacity(gaps.len());
        let eta = g.tide(c) as i32;
        for (&(floor, ceil), stack) in gaps.iter().zip(stacks) {
            let (lo, hi) = g.generated(c);
            let (drag, grad, lat) = match g.river(c) {
                Some((q, grad, lat)) if ceil == OPEN && lo < hi && floor as i64 * U == lo => (drag_for(grad, (hi - lo) as f64, q, g.g(c.body())), grad as i32, (lat * 65536.0) as u32),
                _ => (0, 0, 0),
            };
            let layers = if stack.is_empty() { vec![(0, 0)] } else { stack };
            for (kind, water) in layers {
                ids.push(self.alloc(Node { col: c, floor, ceil, water, kind, base: 0, above: 0, press: 0, stack: 1, layer: 0, links: Links::default(), quiet: 0, rim: false, sent: water, drag, grad, lat, lacc: 0, top: hi, eta, laid: eta, no_well: false }));
            }
        }
        let layered = ids.len() > gaps.len();
        self.cols.insert(c, ids.clone());
        self.edge_changed(c);
        self.tiles.entry(c.tile()).or_default().push(c);
        if layered {
            self.restack(c);
        }
        for (sa, d) in g.neighbours(c).into_iter().enumerate() {
            let Some(d) = d else { continue };
            if let Some(nb) = self.cols.get(&d).cloned() {
                // the slot c has among d's neighbours (seams turn the frame)
                let sb = g.neighbours(d).iter().position(|&e| e == Some(c)).unwrap_or(sa ^ 1);
                for &a in &ids {
                    for &b in &nb {
                        let (lo, hi) = window(&self.nodes[a as usize], &self.nodes[b as usize]);
                        if lo < hi {
                            // two river columns: the link starts at the speed generation's flow has, so a patch
                            // carries the reach's flow from its first step (from rest its upstream end would
                            // fill up while the water speeds up, and the patch would grow up the whole river)
                            let (na, nb) = (&self.nodes[a as usize], &self.nodes[b as usize]);
                            // across a generated fall (a reach's lip) the water speeds up on the reach's own fall,
                            // not the drop's: the lip keeps its depth, and passes the reach's flow
                            let (mut v, mut fall) = ((0, 0), 0u8);
                            if na.drag > 0 && nb.drag > 0 {
                                let (ga, gb) = (g.generated(c).1, g.generated(d).1);
                                let cap = |n: &Node| (U / 2).max(4 * n.grad as i64);
                                if (ga - gb).abs() > cap(na).min(cap(nb)) {
                                    fall = 4;
                                }
                                let dh = |dh: i64, n: &Node| if fall > 0 { dh.min(n.grad as i64) } else { dh };
                                let pull = g.g(c.body());
                                v = (steady_speed(dh(ga - gb, na), na.drag, pull), steady_speed(dh(gb - ga, nb), nb.drag, pull));
                            }
                            self.link(a, b, sa as u8 | fall, sb as u8 | fall, v);
                        }
                    }
                }
            }
        }
        for &a in &ids {
            if wake {
                self.wake(a);
            } else {
                self.nodes[a as usize].quiet = u16::MAX;
            }
        }
        self.dirty.insert(c, ());
    }

    /// `units` of fluid `kind` onto a gap being built that holds the layers `stack` (`build`): on the top layer if it
    /// is of that fluid, else a layer of its own; at the cap into its fluid's layer there, else the lightest of the
    /// gap's fluids and it is pushed out (`spill`), as a denser fluid displaces a lighter one.
    fn put(&mut self, g: &impl Ground, c: Col, stack: &mut Vec<(u8, i64)>, units: i64, kind: u8) {
        if units <= 0 {
            return;
        }
        let most = self.most();
        match stack.last().map(|l| l.0) {
            Some(top) if top == kind => stack.last_mut().unwrap().1 += units,
            _ if stack.len() < most => stack.push((kind, units)),
            _ => {
                if let Some(l) = stack.iter_mut().find(|l| l.0 == kind) {
                    l.1 += units;
                    return;
                }
                let rows = crate::fluids::FLUIDS.now();
                let light = (0..stack.len()).min_by(|&a, &b| rows.get(stack[a].0).density.total_cmp(&rows.get(stack[b].0).density)).unwrap();
                if rows.get(stack[light].0).density < rows.get(kind).density {
                    let (k, n) = stack.remove(light);
                    self.spill(g, c, k, n);
                    stack.push((kind, units));
                } else {
                    self.spill(g, c, kind, units);
                }
            }
        }
    }

    fn link(&mut self, a: u32, b: u32, sa: u8, sb: u8, v: (i32, i32)) {
        let (la, lb) = (self.nodes[a as usize].links.len() as u16, self.nodes[b as usize].links.len() as u16);
        let l = |to, back, dir, v| Link { to, back, v, out: 0, frac: 0, dir, fin: 0, vin: 0 };
        self.nodes[a as usize].links.push(l(b, lb, sa, v.0));
        self.nodes[b as usize].links.push(l(a, la, sb, v.1));
    }

    /// Steps node `a` from the next step on (`step` sorts out repeats).
    fn wake(&mut self, a: u32) {
        self.nodes[a as usize].quiet = 0;
        self.awake.push(a);
    }

    /// The terrain of column `c` changed: its gaps are found again and its water poured into them. A column
    /// not stored yet is stored when it or a neighbour holds water.
    pub fn regap(&mut self, g: &impl Ground, c: Col) {
        let Some(ids) = self.cols.get(&c).cloned() else {
            let (lo, hi) = g.generated(c);
            let other = g.generated_other(c);
            // (a column dug under its table is stored too, dry: it fills from the aquifer, `seep`; ADR 0190)
            let well = || g.aquifer(c).is_some_and(|a| g.gaps(c).iter().any(|&(f, _)| (f as f64) < a.table && !g.dry_cave(c, f)));
            let wet = lo < hi || !other.is_empty() || well() || g.neighbours(c).iter().flatten().any(|d| match self.cols.get(d) {
                Some(ids) => ids.iter().any(|&i| self.nodes[i as usize].water > 0),
                None => {
                    let (lo, hi) = g.generated(*d);
                    lo < hi || !g.generated_other(*d).is_empty()
                }
            });
            if wet {
                // generation's water (and lava) poured into the gaps the edit left
                let mut wet = generated_wet(g, c);
                wet.extend(other);
                for d in g.neighbours(c).into_iter().flatten() {
                    self.materialize(g, d);
                }
                let aside = self.aside(g, c, &mut wet);
                self.build(g, c, &wet, true);
                self.push_aside(g, aside);
            }
            return;
        };
        let mut wet = intervals(ids.iter().map(|&i| &self.nodes[i as usize]).map(|n| (n.floor, n.ceil, (n.kind, n.water))));
        let kept = self.take_heat(g, &ids);
        for d in g.neighbours(c).into_iter().flatten() {
            self.materialize(g, d);
        }
        let aside = self.aside(g, c, &mut wet);
        self.take_out(c, true);
        self.build(g, c, &wet, true);
        // (`build` took the nodes' ids again and woke them; the awake list is walked only for one it left over: walked for
        // every column of a crater beside 60,000 awake nodes it was seconds of a tick, 2026-12-07)
        if ids.iter().any(|a| !self.cols[&c].contains(a)) {
            self.awake.retain(|a| !ids.contains(a) || self.cols[&c].contains(a));
        }
        self.give_heat(c, kept);
        self.push_aside(g, aside);
    }

    /// Takes out of `wet` (column c's intervals, before `build`) the water in what is solid now that has a side to go
    /// to, and says where: (node, units), evenly over the neighbours whose gap is open beside it with the room. Water
    /// with none (a shaft, a full closed cave), and any other fluid, stays in `wet` and rises (`build`).
    /// shortcut: of blocks placed side by side in one tick in water not stored yet, the later ones' rises and runs off;
    /// pass the edit's columns together if a tool that places many at once makes it seen.
    fn aside(&self, g: &impl Ground, c: Col, wet: &mut Vec<(i64, i64, i64, u8)>) -> Vec<(u32, i64)> {
        let mut out: Vec<(u32, i64)> = Vec::new();
        let mut below = i64::MIN;
        for (floor, ceil) in g.gaps(c) {
            // the solid run under this gap, down to the gap below
            let (lo, hi) = (below, floor as i64 * U);
            below = if ceil == OPEN { i64::MAX } else { ceil as i64 * U };
            for k in (0..wet.len()).rev() {
                let (wl, wh, extra, kind) = wet[k];
                let (s, e) = (wl.max(lo), wh.min(hi));
                if s >= e || kind != crate::fluids::WATER {
                    continue;
                }
                let to: Vec<u32> = g
                    .neighbours(c)
                    .into_iter()
                    .flatten()
                    .filter_map(|d| {
                        self.cols.get(&d)?.iter().copied().find(|&a| {
                            let n = &self.nodes[a as usize];
                            let held: i64 = out.iter().filter(|o| o.0 == a).map(|o| o.1).sum();
                            let meets = (n.floor as i64 * U) < e && (n.ceil == OPEN || n.ceil as i64 * U > s);
                            meets && n.above == 0 && (n.kind == kind || n.water == 0) && n.cap() - n.fill() - held >= e - s
                        })
                    })
                    .collect();
                let n = to.len() as i64;
                if n == 0 {
                    continue;
                }
                out.extend(to.into_iter().zip(0..).map(|(a, i)| (a, (e - s) / n + (i < (e - s) % n) as i64)));
                wet[k] = (wl, s, extra, kind);
                wet.insert(k + 1, (e, wh, 0, kind));
            }
        }
        out
    }
    /// The water `aside` took, onto its nodes (at the heat they have, as water poured is).
    fn push_aside(&mut self, g: &impl Ground, aside: Vec<(u32, i64)>) {
        for (a, units) in aside.into_iter().filter(|o| o.1 > 0) {
            let n = &mut self.nodes[a as usize];
            n.kind = crate::fluids::WATER;
            n.water += units;
            let c = n.col;
            self.touch(g, a);
            if self.other {
                self.restack(c);
            }
        }
    }

    /// `take_out`, its nodes off the awake list.
    fn remove(&mut self, c: Col, wake: bool) {
        let Some(ids) = self.cols.get(&c).cloned() else { return };
        let awake = ids.iter().any(|&a| self.nodes[a as usize].quiet != u16::MAX);
        self.take_out(c, wake);
        // (a sleeping node is not on it)
        if awake {
            self.awake.retain(|a| !ids.contains(a));
        }
    }

    /// The water stored in every column `gone` says boiled away: how many units, the caller's to book as steam. Under a
    /// roof (a cave, a cistern) only where `shallow` says so of the column and the water's floor.
    pub fn boil_off(&mut self, gone: impl Fn(Col) -> bool, shallow: impl Fn(Col, i32) -> bool) -> i64 {
        let mut ids: Vec<u32> = self.cols.iter().filter(|(c, _)| gone(**c)).flat_map(|(_, v)| v.iter().copied()).collect();
        ids.sort_unstable();
        let mut took = 0;
        for a in ids {
            let n = &self.nodes[a as usize];
            if n.kind == crate::fluids::WATER && n.water > 0 && (n.ceil == OPEN || shallow(n.col, n.floor)) {
                took += std::mem::take(&mut self.nodes[a as usize].water);
                self.wake(a);
            }
        }
        took
    }

    /// Drops column `c`'s nodes and their links (the neighbours' links to them too), waking the neighbours
    /// if `wake`: not when `c` is forgotten as generation gives it, which changes nothing they would see.
    fn take_out(&mut self, c: Col, wake: bool) {
        let Some(ids) = self.cols.remove(&c) else { return };
        self.edge_changed(c);
        if self.aq_of.contains_key(&c) {
            self.aq_gone.push(c);
        }
        if let Some(t) = self.tiles.get_mut(&c.tile()) {
            t.retain(|&d| d != c);
            if t.is_empty() {
                self.tiles.remove(&c.tile());
            }
        }
        for &a in &ids {
            let links = std::mem::take(&mut self.nodes[a as usize].links);
            for l in links {
                self.unlink(l.to, l.back as usize);
                self.nodes[l.to as usize].rim = false;
                if wake {
                    self.wake(l.to);
                }
            }
            self.nodes[a as usize].quiet = 0;
            self.free.push(a);
            self.heat.remove(&a);
            // (its id may come back as a film: no progress from the water that was here)
            self.films.remove(&a);
        }
    }

    /// Removes link `k` of node `a` (swap-remove, fixing the moved link's back index).
    fn unlink(&mut self, a: u32, k: usize) {
        let links = &mut self.nodes[a as usize].links;
        links.swap_remove(k);
        if k < links.len() {
            let moved = links[k];
            self.nodes[moved.to as usize].links[moved.back as usize].back = k as u16;
        }
    }

    /// Puts `units` into the gap of column `c` that holds layer `layer` (or the one above it): a bucket
    /// poured, creative water. Returns false when the column has no such gap.
    pub fn pour(&mut self, g: &impl Ground, c: Col, layer: i32, units: i64) -> bool {
        self.pour_kind(g, c, layer, units, crate::fluids::WATER)
    }
    /// `pour` of fluid `kind`: onto the gap's top layer, a layer of its own on it when that is another fluid (a
    /// denser one then sinks through, `sink`); refused when the gap holds its most layers.
    pub fn pour_kind(&mut self, g: &impl Ground, c: Col, layer: i32, units: i64, kind: u8) -> bool {
        self.materialize(g, c);
        let ids = &self.cols[&c];
        let Some(&first) = ids.iter().find(|&&i| self.nodes[i as usize].ceil > layer) else { return false };
        let floor = self.nodes[first as usize].floor;
        let gap = self.gap(c, floor);
        let top = *gap.last().unwrap();
        let n = &self.nodes[top as usize];
        let a = if n.water == 0 || n.kind == kind {
            top
        } else if gap.len() < self.most() {
            self.add_layer(g, c, floor, kind, gap.len())
        } else {
            return false;
        };
        // a fluid with heat comes at its row's pour heat, mixed with what the layer held
        if let Some(h) = crate::fluids::FLUIDS.now().get(kind).heat.as_ref() {
            self.warm(g, a, kind, units, h.pour as f64);
        }
        let n = &mut self.nodes[a as usize];
        n.kind = kind;
        self.other |= kind != 0;
        n.water += units;
        self.touch(g, a);
        if self.other {
            self.restack(c);
        }
        true
    }
    /// `units` of fluid `kind` poured on the floor at column `c`'s layer `layer` and laid at once as the still pool they
    /// end as, asleep: the dry gaps joined to it are filled from the lowest way out of the pool up (a priority flood)
    /// until it holds all of them, each to one level. False, and nothing poured, where it cannot say how they end: the
    /// pool reaches a column not `within`, or one that holds another fluid, or is under half a block deep on average (a film: lava
    /// freezes before it has run that thin). The terrain's changes are found first (`regap`).
    /// shortcut: two hollows with a sill between them both fill to the one level, not the nearer one first.
    pub fn pour_pool(&mut self, g: &impl Ground, c: Col, layer: i32, units: i64, kind: u8, within: impl Fn(Col) -> bool) -> bool {
        self.regapped(g, c);
        let Some(&first) = self.cols[&c].iter().find(|&&i| self.nodes[i as usize].ceil > layer) else { return false };
        self.fill(g, first, units, kind, &[], within)
    }

    /// Column `c` stored, its gaps the terrain's now.
    fn regapped(&mut self, g: &impl Ground, c: Col) {
        self.materialize(g, c);
        let mut have: Vec<(i32, i32)> = self.cols[&c].iter().map(|&i| &self.nodes[i as usize]).map(|n| (n.floor, n.ceil)).collect();
        have.dedup();
        if have != g.gaps(c) {
            self.regap(g, c);
        }
    }

    /// `pour_pool` from node `first`; `own` (sorted): nodes whose fluid, of `kind`, is part of `units` already, laid again
    /// with the rest. False too where most of those would end dry, or it takes in `REACH` gaps and a quarter of its own more:
    /// the pool would be gone from where it lies to a lower place it has not run to.
    fn fill(&mut self, g: &impl Ground, first: u32, mut units: i64, kind: u8, own: &[u32], within: impl Fn(Col) -> bool) -> bool {
        let mut ready: FxMap<Col, ()> = own.iter().map(|&a| (self.nodes[a as usize].col, ())).collect();
        ready.insert(self.nodes[first as usize].col, ());
        let held = |w: &Liquids, pool: &[u32], level: i64| -> i64 { pool.iter().map(|&a| &w.nodes[a as usize]).map(|n| (level - n.floor as i64 * U).clamp(0, n.cap())).sum() };
        // (the level a gap is reached at, its node), the lowest first
        let mut edge = std::collections::BinaryHeap::from([std::cmp::Reverse((self.nodes[first as usize].floor as i64 * U, first))]);
        let mut seen: FxMap<u32, ()> = Default::default();
        seen.insert(first, ());
        let (mut pool, mut lo, mut new) = (Vec::new(), i64::MIN, 0);
        let mut hi = loop {
            // (no way out left: a closed hollow, filled as high as it takes)
            let Some(std::cmp::Reverse((at, a))) = edge.pop() else {
                if pool.iter().all(|&a: &u32| self.nodes[a as usize].ceil != OPEN) {
                    return false;
                }
                break lo + units;
            };
            if at > lo {
                if held(self, &pool, at) >= units {
                    break at;
                }
                lo = at;
            }
            let n = &self.nodes[a as usize];
            if (n.water > 0 && n.kind != kind) || n.stack > 1 || !within(n.col) || pool.len() > SETTLE_MAX {
                return false;
            }
            // (a puddle of the same fluid it comes to is taken in)
            if own.binary_search(&a).is_err() {
                units += n.water;
                new += 1;
                if !own.is_empty() && new > REACH + own.len() / 4 {
                    return false;
                }
            }
            pool.push(a);
            // (every gap here is under the level it ends at: a film)
            if units < pool.len() as i64 * U / 2 {
                return false;
            }
            for d in g.neighbours(self.nodes[a as usize].col).into_iter().flatten() {
                if ready.insert(d, ()).is_none() {
                    self.regapped(g, d);
                }
            }
            for l in &self.nodes[a as usize].links {
                if seen.insert(l.to, ()).is_none() {
                    edge.push(std::cmp::Reverse((at.max(self.nodes[l.to as usize].floor as i64 * U), l.to)));
                }
            }
        };
        // the highest level that takes no more than there is
        let mut lo = pool.iter().map(|&a| self.nodes[a as usize].floor as i64 * U).min().unwrap_or(0);
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if held(self, &pool, mid) <= units { lo = mid } else { hi = mid }
        }
        let mut left = units - held(self, &pool, lo);
        let mut dry: Vec<u32> = own.iter().chain(&pool).copied().filter(|&a| self.nodes[a as usize].water > 0).collect();
        pool.retain(|&a| self.nodes[a as usize].floor as i64 * U <= lo);
        pool.sort_unstable();
        if own.iter().filter(|a| pool.binary_search(a).is_ok()).count() * 4 < own.len() * 3 {
            return false;
        }
        let pour = crate::fluids::FLUIDS.now().get(kind).heat.as_ref().map(|h| h.pour as f64);
        dry.retain(|a| pool.binary_search(a).is_err());
        for &a in &dry {
            (self.nodes[a as usize].kind, self.nodes[a as usize].water) = (0, 0);
            self.touch(g, a);
        }
        for &a in &pool {
            let n = &self.nodes[a as usize];
            // (the units short of one more everywhere: one each to the first with room)
            let more = (left > 0 && lo - (n.floor as i64 * U) < n.cap()) as i64;
            let w = (lo - n.floor as i64 * U).min(n.cap()) + more;
            left -= more;
            if w == 0 && n.water == 0 {
                continue;
            }
            // (what lay there keeps its own heat; shortcut: what a settled pool spreads to is as hot as poured, until a
            // pool is settled long after its pour)
            if let Some(t) = pour.filter(|_| n.water == 0) {
                self.warm(g, a, kind, w, t);
            }
            let n = &mut self.nodes[a as usize];
            (n.kind, n.water) = (if w > 0 { kind } else { 0 }, w);
            self.other |= kind != 0;
            self.touch(g, a);
        }
        debug_assert_eq!(left, 0);
        dry.extend(pool.iter().copied().filter(|&a| self.nodes[a as usize].water == 0));
        for a in dry {
            if let Some(h) = self.heat.remove(&a) {
                self.hand_crust(a, kind, &h);
            }
        }
        pool.retain(|&a| self.nodes[a as usize].water > 0);
        self.rest(g, &pool);
        true
    }

    /// The fluid joined to the one lying at column `c`'s top (as `gather` joins a body, however far from calm) laid as the
    /// still pool it ends as (`pour_pool`); where that cannot be told, at one level as far as it lies.
    pub fn settle_at(&mut self, g: &impl Ground, c: Col) {
        let Some(&first) = self.cols.get(&c).and_then(|ids| ids.iter().rev().find(|&&i| self.nodes[i as usize].water > 0)) else { return };
        let kind = self.nodes[first as usize].kind;
        let mut seen: FxMap<u32, ()> = Default::default();
        seen.insert(first, ());
        let (mut body, mut k) = (vec![first], 0);
        while k < body.len() {
            let n = &self.nodes[body[k] as usize];
            for l in &n.links {
                let b = &self.nodes[l.to as usize];
                let (lo, hi) = window(n, b);
                if b.kind == kind && n.surface().min(hi) > lo && b.surface().min(hi) > lo && !fall(n, b) && !pours(&self.nodes, b) && seen.insert(l.to, ()).is_none() {
                    body.push(l.to);
                }
            }
            k += 1;
            if body.len() > SETTLE_MAX {
                return;
            }
        }
        body.sort_unstable();
        let units = body.iter().map(|&a| self.nodes[a as usize].water).sum();
        let low = body.iter().copied().min_by_key(|&a| self.nodes[a as usize].floor).unwrap();
        if !self.fill(g, low, units, kind, &body, |_| true) {
            self.rest(g, &body);
        }
    }

    /// Lays `body` (sorted) at rest (`lay`) and takes it off the awake list, but for what would still run out of it
    /// (`lay` wakes a thick fluid's shore not at all).
    fn rest(&mut self, g: &impl Ground, body: &[u32]) {
        if body.is_empty() {
            return;
        }
        self.lay(g, body, None);
        self.awake.retain(|a| self.nodes[*a as usize].quiet != u16::MAX || body.binary_search(a).is_err());
        let pu = self.push(g);
        let out = |a: u32| {
            let n = &self.nodes[a as usize];
            n.quiet == u16::MAX && n.links.iter().any(|l| body.binary_search(&l.to).is_err() && pushes(&self.nodes, &self.cols, &pu, a, l.to))
        };
        let mut shore: Vec<u32> = body.iter().copied().filter(|&a| out(a)).collect();
        // and what lies beside it and would run into it
        for &a in body {
            let n = &self.nodes[a as usize];
            let runs = |b: u32| self.nodes[b as usize].water > 0 && body.binary_search(&b).is_err() && pushes(&self.nodes, &self.cols, &pu, b, a);
            shore.extend(n.links.iter().map(|l| l.to).filter(|&b| runs(b)));
        }
        shore.into_iter().for_each(|a| self.wake(a));
    }

    /// The stored nodes of a fluid that gives light in tiles `tiles` (`wet_tiles`), as (column, its surface's top
    /// layer, kind), sorted by column: what is round a camera, not the world.
    pub fn glowing_in(&self, tiles: &[Col]) -> Vec<(Col, i32, u8)> {
        if !self.other {
            return Vec::new();
        }
        let rows = crate::fluids::FLUIDS.now();
        let mut v: Vec<(Col, i32, u8)> = tiles
            .iter()
            .flat_map(|t| self.tiles.get(t).into_iter().flatten())
            .flat_map(|c| &self.cols[c])
            .map(|&i| &self.nodes[i as usize])
            .filter(|n| n.water > 0 && rows.get(n.kind).glows())
            .map(|n| (n.col, ((n.surface() - 1).div_euclid(U)) as i32, n.kind))
            .collect();
        v.sort_unstable_by_key(|x| (x.0, x.1));
        v
    }
    /// The block of fluid `kind` frozen for column c's cell z could not be set (the cell was taken): it stays frozen
    /// and booked, rock `waiting` to be set the next time (`cool`), whatever became of the node it froze from. Put
    /// back as liquid it would carry heat it gave away already (a reaction's skin boiled water with it).
    pub fn unfreeze(&mut self, c: Col, z: i32, kind: u8) {
        self.waiting.push((c, z, kind));
    }
    /// The heat node a holds, C: its own, or at rest what its place gives.
    fn temp_of(&self, g: &impl Ground, a: u32) -> f64 {
        self.heat.get(&a).map_or_else(|| self.rest_of(g, a), |h| h.t)
    }
    /// `Ground::heat` at the middle of node a's fluid.
    fn rest_of(&self, g: &impl Ground, a: u32) -> f64 {
        let n = &self.nodes[a as usize];
        g.heat_of(n.col, n.floor as f64 + n.water.min(n.cap()) as f64 / U as f64 * 0.5, n.kind) as f64
    }
    /// The heat of the node holding layer `layer` of column `c`, if it is held off its rest (tests, F3).
    pub fn temp_at(&self, c: Col, layer: i32) -> Option<f64> {
        let ids = self.cols.get(&c)?;
        let &a = ids.iter().find(|&&i| self.nodes[i as usize].ceil > layer)?;
        self.gap(c, self.nodes[a as usize].floor).iter().find_map(|i| self.heat.get(i)).map(|h| h.t)
    }
    /// Every heat held, as (column, the node's floor, heat), sorted by those and its fluid: for saves.
    pub fn heats(&self) -> Vec<(Col, i32, Therm)> {
        self.held_heats().into_iter().map(|(c, f, _, h)| (c, f, h)).collect()
    }
    /// The fluid of each of `heats`, in its order (a save's: layers of one gap share a floor).
    pub fn heat_kinds(&self) -> Vec<u8> {
        self.held_heats().into_iter().map(|x| x.2).collect()
    }
    fn held_heats(&self) -> Vec<(Col, i32, u8, Therm)> {
        let mut v: Vec<(Col, i32, u8, Therm)> = self.heat.iter().map(|(&a, &h)| (self.nodes[a as usize].col, self.nodes[a as usize].floor, self.nodes[a as usize].kind, h)).collect();
        v.sort_unstable_by_key(|x| (x.0, x.1, x.2));
        v
    }
    /// A save's heats back on the nodes `restore` built: each on its column's node of its fluid (`kinds`, by `heats`'
    /// order; a save from before them names none: a fluid other than water) and that floor, else on the column's first
    /// node of that fluid that has none yet (the ground under it changed since), else dropped. Then every stored node of such a fluid still without one, outside generation's own (which rests at
    /// its place's heat) and where its place would not hold it molten (it rested there, `cool` dropped its heat), is
    /// given its row's pour heat: a save from before heat, or one whose heat was dropped, must not leave lava liquid
    /// for ever.
    pub fn restore_heat(&mut self, g: &impl Ground, heats: &[(Col, i32, Therm)], kinds: &[u8]) {
        let rows = crate::fluids::FLUIDS.now();
        let hot = |n: &Node| n.water > 0 && n.kind != crate::fluids::WATER && rows.get(n.kind).heat.is_some();
        for (k, &(c, floor, h)) in heats.iter().enumerate() {
            let kind = kinds.get(k).copied();
            let held = |n: &Node| n.water > 0 && rows.get(n.kind).heat.is_some() && kind.map_or(n.kind != crate::fluids::WATER, |k| n.kind == k);
            let Some(ids) = self.cols.get(&c) else { continue };
            let own = ids.iter().copied().find(|&i| held(&self.nodes[i as usize]) && self.nodes[i as usize].floor == floor && !self.heat.contains_key(&i));
            if let Some(a) = own.or_else(|| ids.iter().copied().find(|&i| held(&self.nodes[i as usize]) && !self.heat.contains_key(&i))) {
                self.heat.insert(a, h);
            }
        }
        if !self.other {
            return;
        }
        let mut cols: Vec<Col> = self.cols.keys().copied().collect();
        cols.sort_unstable();
        for c in cols {
            let gen = g.generated_other(c);
            for &a in &self.cols[&c] {
                let n = &self.nodes[a as usize];
                let (lo, hi) = (n.floor as i64 * U, n.surface());
                if !hot(n) || self.heat.contains_key(&a) || gen.iter().any(|w| w.0 < hi && lo < w.1.max(w.0 + 1)) {
                    continue;
                }
                // where its place holds it molten it rests there with none (`cool` dropped it): no heat from nothing
                if rows.get(n.kind).freeze.as_ref().is_some_and(|f| self.rest_of(g, a) > f.at as f64) {
                    continue;
                }
                let t = rows.get(n.kind).heat.as_ref().map_or(0.0, |h| h.pour as f64);
                self.heat.insert(a, Therm { t, age: 0.0, frac: 0.0, solid: 0 });
            }
        }
    }
    /// The heats of column c's nodes, by fluid, before its nodes are built again (`give_heat`): a node with none
    /// carries its rest's, which is its old place's.
    fn take_heat(&self, g: &impl Ground, ids: &[u32]) -> Vec<(u8, i64, Therm)> {
        if !self.other && self.heat.is_empty() {
            return Vec::new();
        }
        let rows = crate::fluids::FLUIDS.now();
        // (water carries one only while it is held off its rest, `phases`)
        ids.iter()
            .map(|&a| (a, &self.nodes[a as usize]))
            .filter(|&(a, n)| n.water > 0 && (n.kind != crate::fluids::WATER || self.heat.contains_key(&a)) && rows.get(n.kind).heat.is_some())
            .map(|(a, n)| (n.kind, n.water, self.heat.get(&a).copied().unwrap_or(Therm { t: self.rest_of(g, a), age: 0.0, frac: 0.0, solid: 0 })))
            .collect()
    }
    /// What `take_heat` took, on column c's new nodes: each of a fluid takes the fluid's mean heat by units and its
    /// oldest age; the first takes what froze short of a block. shortcut: one heat per fluid a column across an
    /// edit, where its gaps were split; per gap if a split ever holds two heats far apart.
    fn give_heat(&mut self, c: Col, kept: Vec<(u8, i64, Therm)>) {
        let mut kinds: Vec<u8> = kept.iter().map(|k| k.0).collect();
        kinds.sort_unstable();
        kinds.dedup();
        for k in kinds {
            let of = kept.iter().filter(|x| x.0 == k);
            let w: i64 = of.clone().map(|x| x.1).sum();
            let t = of.clone().map(|x| x.2.t * x.1 as f64).sum::<f64>() / w.max(1) as f64;
            let age = of.clone().map(|x| x.2.age).fold(0.0, f64::max);
            let (mut frac, mut solid) = (of.clone().map(|x| x.2.frac).sum::<f64>(), of.map(|x| x.2.solid).sum::<i64>());
            for &a in self.cols.get(&c).into_iter().flatten() {
                let n = &self.nodes[a as usize];
                if n.kind == k && n.water > 0 {
                    self.heat.insert(a, Therm { t, age, frac, solid });
                    (frac, solid) = (0.0, 0);
                }
            }
        }
    }
    /// Node heats mixed by what flows this step (before the units move): a node's new heat is its own that stays and what
    /// flows in, by units; nodes at rest that send are given their rest's heat to carry. As first written (tests:
    /// `mix`'s reference).
    #[cfg(test)]
    fn mix_heat_ref(&mut self, g: &impl Ground, touched: &[u32]) {
        let rows = crate::fluids::FLUIDS.now();
        let hot = |n: &Node| n.kind != crate::fluids::WATER && rows.get(n.kind).heat.is_some();
        let mut rest = Vec::new();
        for &a in touched {
            let n = &self.nodes[a as usize];
            if !hot(n) {
                continue;
            }
            // (only its own fluid mixes in: another's goes to its own layer, `layers_after`)
            for l in &n.links {
                if self.nodes[l.to as usize].links[l.back as usize].out > 0 && self.nodes[l.to as usize].kind == n.kind && !self.heat.contains_key(&l.to) {
                    rest.push(l.to);
                }
            }
        }
        rest.sort_unstable();
        rest.dedup();
        for a in rest {
            let t = self.rest_of(g, a);
            self.heat.insert(a, Therm { t, age: 0.0, frac: 0.0, solid: 0 });
        }
        let mut mixed = Vec::new();
        for &a in touched {
            let n = &self.nodes[a as usize];
            if !hot(n) {
                continue;
            }
            let (mut inn, mut sum, mut gone) = (0i64, 0.0, 0i64);
            for l in &n.links {
                gone += l.out as i64;
                let m = self.nodes[l.to as usize].links[l.back as usize];
                if m.out > 0 && self.nodes[l.to as usize].kind == n.kind {
                    inn += m.out as i64;
                    sum += m.out as f64 * self.heat[&l.to].t;
                }
            }
            if inn == 0 {
                continue;
            }
            let own = (n.water - gone).max(0);
            let had = self.heat.get(&a).copied().filter(|_| own > 0);
            let t0 = if own > 0 { self.temp_of(g, a) } else { 0.0 };
            let t = (t0 * own as f64 + sum) / (own + inn) as f64;
            mixed.push((a, Therm { t, ..had.unwrap_or(Therm { t, age: 0.0, frac: 0.0, solid: 0 }) }));
        }
        for (a, h) in mixed {
            self.heat.insert(a, h);
        }
    }

    /// One heat step of `dt` seconds for every node held off its rest (lava basics, draft decision; 1 Hz on the
    /// server): it gives heat to the air over its open surface (radiation and convection) and its open sides, and to
    /// the rock under it and beside it (conduction through half its own depth, then into rock warming since it came,
    /// a semi-infinite solid's), all to its place's rest heat (`Ground::heat`). Past its freeze point what it loses
    /// more freezes its units at its row's latent heat; each whole block of them is a cell of its `freeze` block at
    /// the node's floor, returned (column, layer, kind) for the caller to set; a sheet frozen through short of a
    /// block is nothing. Every unit frozen is booked to `froze`. A node back at rest, liquid, is forgotten.
    /// Fluids that react meet first (`react`). Heat runs on the world's two constants (`interior::HEAT_PACE`, `LIGHT`).
    pub fn cool(&mut self, g: &impl Ground, dt: f64) -> Vec<(Col, i32, u8)> {
        self.cool_turn(g, dt, 0, 1)
    }
    /// `cool` spread over `of` calls a second (the server's ticks: a once-a-second step of a scar's lava pool was a
    /// 50 ms hitch, docs/perf-debt.md "A scar's strike and its heat"): call `k` (0 to of - 1) steps the hot nodes whose
    /// id is k modulo `of`, each by the whole second's `dt`, so each node is stepped once a second exactly as `cool`
    /// steps it (a node's while it stays: flowing lava's heat moves to the nodes it flows into, stepped once a second
    /// on the whole); the reactions on call 0 (and the ground water's seep, the caller's: the reactions in turns let a
    /// bucket of lava into water freeze as crusts in several nodes as it sank, never a block), the films a share of the
    /// stored columns each call; stored water woken and ice thawed a share each call (`thaw`: each block by the time
    /// since its last turn). `cool` is call 0 of 1.
    pub fn cool_turn(&mut self, g: &impl Ground, dt: f64, k: u32, of: u32) -> Vec<(Col, i32, u8)> {
        let mut out = std::mem::take(&mut self.waiting);
        if k == 0 {
            out.extend(self.react(g));
        }
        let rows = crate::fluids::FLUIDS.now();
        // water's phases (liquids.md step 5): stored water off its rest is given a heat, ice blocks followed melt
        let ph = phases::Phases::of(rows.get(crate::fluids::WATER));
        if let Some(ph) = &ph {
            self.wake_water(g, ph, phases::WAKE_COLS.div_ceil(of as usize), k == 0);
            self.thaw(g, dt, of, k == 0, ph);
            // (every call takes its share of the nodes; `dt` is the whole second's, as for the heat's share)
            self.dry_films(g, dt, ph, k, of);
        }
        if self.heat.is_empty() {
            return out;
        }
        // shortcut: heat that flows into another node mid-round is stepped by that node's turn, so it can miss or take
        // a second step in the round; fix (a step's time kept per node) if a flowing melt's cooling is seen off
        let pu = self.push(g);
        let mut ids: Vec<u32> = self.heat.keys().copied().filter(|a| a % of == k).collect();
        ids.sort_unstable();
        for a in ids {
            let n = &self.nodes[a as usize];
            if let (Some(ph), true) = (&ph, n.kind == crate::fluids::WATER && n.water > 0) {
                let h = self.heat[&a];
                match self.water_heat(g, a, h, dt, ph, &mut out) {
                    Some(h) => self.heat.insert(a, h),
                    None => drop(self.heat.remove(&a)),
                };
                continue;
            }
            let row = rows.get(n.kind);
            let Some(hr) = row.heat.as_ref().filter(|_| n.water > 0 && n.kind != crate::fluids::WATER) else {
                self.heat.remove(&a);
                continue;
            };
            let tf = row.freeze.as_ref().map_or(f64::NEG_INFINITY, |f| f.at as f64);
            let ta = self.rest_of(g, a);
            let mut h = self.heat[&a];
            if (h.t - ta).abs() < REST_K && ta > tf && h.solid == 0 {
                self.heat.remove(&a);
                continue;
            }
            let rho = row.density as f64;
            // what it stores is a `LIGHT`th of the real; its loss's flows are paced in `loss`, and slowed by its row's
            // own factor (lava's 0.5: the developer's taste call, 2026-11-24, so a flow runs further before it crusts)
            let cap = n.water as f64 / U as f64 * rho * hr.capacity as f64 / LIGHT;
            // what goes into an ice block is at the plain pace, the very number `thaw` melts it by
            let (lost, to_ice) = self.loss(g, a, &h, ta, hr);
            let q = (lost * hr.pace as f64 + to_ice) * dt;
            self.ice_given += to_ice * dt;
            // a coarse step never carries it past the place's temperature, either way; it freezes only from heat taken
            // below its freeze point, so a place over that point never makes rock
            if q <= 0.0 {
                h.t += (-q / cap).min((ta - h.t).max(0.0));
            } else {
                let sensible = ((h.t - ta.max(tf)).max(0.0) * cap).min(q);
                h.t -= sensible / cap;
                if ta < tf {
                    h.frac += (q - sensible) / (hr.latent as f64 / LIGHT * rho / U as f64);
                }
            }
            let take = (h.frac.floor() as i64).min(n.water);
            let (col, floor, kind) = (n.col, n.floor, n.kind);
            if take > 0 {
                h.frac -= take as f64;
                // a sheet's crust held in this column freezes on with it
                h.solid += take + self.crust.remove(&(col, kind)).map_or(0, |x| x.1);
                *self.froze.entry(kind).or_default() += take;
                let n = &mut self.nodes[a as usize];
                n.water -= take;
                if n.water == 0 && n.stack == 1 {
                    n.kind = 0;
                }
                // (asleep, it wakes once it or a neighbour has cause to flow, not at every unit: a still pool that cooled was
                // awake whole until it was rock, 2026-12-07)
                let n = &self.nodes[a as usize];
                if n.quiet == u16::MAX && n.links.iter().any(|l| pushes(&self.nodes, &self.cols, &pu, a, l.to) || pushes(&self.nodes, &self.cols, &pu, l.to, a)) {
                    self.wake(a);
                }
                self.dirty.insert(col, ());
                if self.nodes[a as usize].stack > 1 {
                    self.restack(col);
                }
            }
            // every whole block a step (a coarse step freezes more than one)
            while h.solid >= U && row.freeze.is_some() {
                out.push((col, floor, kind));
                h.solid -= U;
            }
            if self.nodes[a as usize].water == 0 {
                // frozen through: its crust short of a block goes as any emptied node's does (`hand_crust`)
                self.heat.remove(&a);
                self.hand_crust(a, kind, &h);
                // a layer under or over others goes, as every emptied layer does (`layers_after`)
                if self.nodes[a as usize].stack > 1 {
                    self.drop_layer(a);
                    self.awake.retain(|&i| i != a);
                    self.free.push(a);
                    self.restack(col);
                }
            } else {
                h.age += dt;
                self.heat.insert(a, h);
            }
        }
        out
    }
    /// Fluids meeting fluids their rows react with (liquids.md "Mixing in the world"; once a second, before `cool`'s
    /// heat step): a node of a fluid whose row `reacts` with another, touching a node of that one (a layer on or under
    /// it in its gap, or a neighbour's beside it, the two fluids side by side), freezes its skin at the contact at
    /// once, a cell of itself (U units, or what it holds), into its `freeze` block. The heat that skin gives, cooling
    /// from the node's own heat (`temp_of`) to the other's boiling point and freezing (its row's capacity and latent
    /// heat), and the reaction's own `heat`, boils the other off: from its place's heat to its boiling point, and its
    /// latent heat of vaporisation (its row's `heat`). Where the other cannot take a whole skin's heat the skin is what
    /// it can quench; a film too thin to quench a unit takes its heat from the node, which is colder for it. Frozen
    /// units go to `froze` (a block a U at the node's floor, returned as `cool`'s), boiled ones to `vapour`, the
    /// contact's cell to `boils`.
    /// shortcut: the skin's heat all goes at once (a block carries no heat), and a node reacts with each node it
    /// touches once a second whatever the contact's area; by area once blocks carry heat (liquids.md step 5).
    fn react(&mut self, g: &impl Ground) -> Vec<(Col, i32, u8)> {
        let mut out = Vec::new();
        if !self.other {
            return out;
        }
        let rows = crate::fluids::FLUIDS.now();
        let reacts = |k: u8, with: u8| rows.get(k).reacts.iter().find(|r| rows.kind(&r.with) == Some(with));
        // the pairs (reacting, other): what every stored node of a fluid that reacts touches, held hot or at rest in a
        // hot place, awake or asleep. shortcut: every stored node is looked at once a second; a list of the contacts
        // kept by the step if worlds come to hold a great deal of stored fluid other than water
        let mut pairs: Vec<(u32, u32)> = Vec::new();
        // (in their list's order, not by the columns' map: 13 ms of 140,000 nodes, most of it water)
        let active: Vec<bool> = (0..=u8::MAX).map(|k| !rows.get(k).reacts.is_empty()).collect();
        for (a, n) in self.nodes.iter().enumerate() {
            // (a freed node keeps its fluid)
            let a = a as u32;
            if n.water == 0 || !active[n.kind as usize] || !self.cols.get(&n.col).is_some_and(|ids| ids.contains(&a)) {
                continue;
            }
            for b in self.touching(a) {
                if reacts(n.kind, self.nodes[b as usize].kind).is_some() {
                    pairs.push((a, b));
                }
            }
        }
        pairs.sort_unstable();
        pairs.dedup();
        #[cfg(test)]
        {
            let mut all: Vec<(u32, u32)> = self.cols.values().flatten().filter(|&&a| self.nodes[a as usize].water > 0).flat_map(|&a| self.touching(a).into_iter().map(move |b| (a, b))).filter(|&(a, b)| reacts(self.nodes[a as usize].kind, self.nodes[b as usize].kind).is_some()).collect();
            all.sort_unstable();
            all.dedup();
            assert_eq!(pairs, all, "the contacts of every stored node");
        }
        let mut cols = Vec::new();
        for (r, w) in pairs {
            let (rn, wn) = (&self.nodes[r as usize], &self.nodes[w as usize]);
            let (Some(rx), true) = (reacts(rn.kind, wn.kind), rn.water > 0 && wn.water > 0) else { continue };
            let (rr, wr) = (rows.get(rn.kind), rows.get(wn.kind));
            let (Some(hr), Some(hw)) = (rr.heat.as_ref(), wr.heat.as_ref().filter(|h| h.vaporise > 0.0)) else { continue };
            let tb = wr.boil.as_ref().map_or(100.0, |b| b.at as f64);
            let t = self.temp_of(g, r);
            if t <= tb {
                continue;
            }
            let tw = self.rest_of(g, w).min(tb);
            // J a unit of the skin gives, and a unit of the other takes to boil off, real: only their ratio is used, in
            // which `LIGHT` cancels (the skin's heat is the water's boil, both sides in one step, at no rate)
            let e_r = rr.density as f64 / U as f64 * (hr.capacity as f64 * (t - tb) + hr.latent as f64) + rx.heat as f64 * 1000.0;
            let e_w = wr.density as f64 / U as f64 * (hw.capacity as f64 * (tb - tw) + hw.vaporise as f64);
            let mut skin = rn.water.min(U);
            if skin as f64 * e_r > wn.water as f64 * e_w {
                skin = (wn.water as f64 * e_w / e_r) as i64;
            }
            let boil = if skin > 0 { ((skin as f64 * e_r / e_w) as i64).min(wn.water) } else { wn.water };
            let (rc, rf, rk, rw, wk) = (rn.col, rn.floor, rn.kind, rn.water, wn.kind);
            let z = ((rn.surface().min(wn.surface()) - 1).div_euclid(U)) as i32;
            self.boils.push((wn.col, z, wk, boil));
            cols.extend([rc, wn.col]);
            let n = &mut self.nodes[w as usize];
            n.water -= boil;
            if n.water == 0 && n.stack == 1 {
                n.kind = 0;
            }
            *self.vapour.entry(wk).or_default() += boil;
            let h = self.heat.or_insert(r, Therm { t, age: 0.0, frac: 0.0, solid: 0 });
            if skin == 0 {
                h.t -= boil as f64 * e_w / (rw as f64 / U as f64 * rr.density as f64 * hr.capacity as f64);
            }
            h.solid += skin;
            while h.solid >= U && rr.freeze.is_some() {
                out.push((rc, rf, rk));
                h.solid -= U;
            }
            *self.froze.entry(rk).or_default() += skin;
            let n = &mut self.nodes[r as usize];
            n.water -= skin;
            if n.water == 0 {
                if n.stack == 1 {
                    n.kind = 0;
                }
                let h = self.heat.remove(&r).unwrap();
                self.hand_crust(r, rk, &h);
            }
            self.wake(r);
            self.wake(w);
        }
        cols.sort_unstable();
        cols.dedup();
        for c in cols {
            self.dirty.insert(c, ());
            self.restack(c);
        }
        out
    }
    /// The wet nodes node a's fluid touches: the layers on and under it in its gap, and the neighbours' fluids beside
    /// its own.
    fn touching(&self, a: u32) -> Vec<u32> {
        let n = &self.nodes[a as usize];
        let mut v: Vec<u32> = self.gap(n.col, n.floor).into_iter().filter(|&i| (self.nodes[i as usize].layer as i32 - n.layer as i32).abs() == 1).collect();
        for l in &n.links {
            let b = &self.nodes[l.to as usize];
            let (lo, hi) = window(n, b);
            if b.water > 0 && n.bottom().max(b.bottom()).max(lo) < n.surface().min(b.surface()).min(hi) {
                v.push(l.to);
            }
        }
        v.retain(|&i| self.nodes[i as usize].water > 0);
        v
    }
    /// The heat node a gives away a second at heat `h`, its place's rest heat `ta`, W (negative: it takes in): every
    /// flow the world's (`HEAT_PACE` on its conductivity, the air's terms and the rock's effusivity, the rock storing
    /// a `LIGHT`th).
    fn loss(&self, g: &impl Ground, a: u32, h: &Therm, ta: f64, hr: &crate::fluids::Heat) -> (f64, f64) {
        let n = &self.nodes[a as usize];
        let k = hr.conduct as f64 * HEAT_PACE;
        let e = hr.emissivity as f64;
        let deep = (n.water.min(n.cap()) as f64 / U as f64).max(1.0 / 64.0);
        // the watched ice blocks beside its cells, as `thaw` finds them (a cell's middle in this fluid): each face
        // gives that block `ice_face`, the one number both sides use; it is not rock
        let (mut ice_side, mut ice_floor, mut to_ice) = (0i64, false, 0.0);
        if !self.ice.is_empty() {
            let tf = crate::fluids::FLUIDS.now().get(crate::fluids::WATER).freeze.as_ref().map_or(0.0, |f| f.at as f64);
            let iced = |c: Col, z: i64| self.ice.contains_key(&(c, z as i32)) && g.ice(c, z as i32);
            let mut y = n.bottom().div_euclid(U);
            while y * U + U / 2 < n.surface() {
                if y * U + U / 2 >= n.bottom() {
                    let sides = g.neighbours(n.col).into_iter().flatten().filter(|&d| iced(d, y)).count() as i64;
                    ice_side += sides * (((y + 1) * U).min(n.surface()) - (y * U).max(n.bottom())).max(0);
                    to_ice += sides as f64 * ice_face(h.t, tf, hr.conduct);
                    for z in [y - 1, y + 1].into_iter().filter(|&z| iced(n.col, z)) {
                        ice_floor |= z == y - 1 && n.base == 0 && y == n.floor as i64;
                        to_ice += ice_face(h.t, tf, hr.conduct);
                    }
                }
                y += 1;
            }
        }
        // into rock: through half its own depth (or half a block, sideways), then the rock's own warming
        let rock = |r_in: f64| (h.t - ta) / (r_in + (std::f64::consts::PI * h.age.max(1.0)).sqrt() / effusivity());
        // (a layer on another lies on it, not on rock; one under another has no open surface: what it gives the fluid
        // over it is a reaction's, `react`. shortcut: no heat passes between layers that do not react)
        let mut p = if n.base > 0 || ice_floor { 0.0 } else { rock(deep * 0.5 / k) };
        if n.above == 0 && n.fill() < n.cap() {
            p += surface(h.t, ta, deep * 0.5 / k, e);
        }
        // its four sides (a block wide each): fluid beside it takes nothing here (the same fluid is one body; another's
        // exchange is `react`'s alone), air over a neighbour's surface is an open side, ice is `to_ice`, the rest rock
        let (lo, hi) = (n.bottom(), n.surface());
        let (mut wet, mut open) = (0i64, 0i64);
        for l in &n.links {
            let b = &self.nodes[l.to as usize];
            let (wl, wh) = window(n, b);
            let (wl, wh) = (wl.max(lo), wh.min(hi));
            if wh <= wl {
                continue;
            }
            let cover = if b.water > 0 { (b.surface().min(wh) - wl).max(0) } else { 0 };
            wet += cover;
            open += wh - wl - cover;
        }
        let side = (4 * (hi - lo) - wet - open - ice_side).max(0);
        p += side as f64 / U as f64 * rock(0.5 / k);
        (p + open as f64 / U as f64 * surface(h.t, ta, 0.5 / k, e), to_ice)
    }
    /// `scoop` of fluid `kind`.
    pub fn scoop_kind(&mut self, g: &impl Ground, c: Col, layer: i32, units: i64, kind: u8) -> i64 {
        self.materialize(g, c);
        let ids = &self.cols[&c];
        let Some(&first) = ids.iter().find(|&&i| self.nodes[i as usize].ceil > layer) else { return 0 };
        // from the gap's top layer (an empty one under layers goes with the next step, `layers_after`)
        let a = *self.gap(c, self.nodes[first as usize].floor).last().unwrap();
        let n = &mut self.nodes[a as usize];
        if n.kind != kind {
            return 0;
        }
        let took = units.min(n.water).max(0);
        n.water -= took;
        if n.water == 0 {
            n.kind = 0;
        }
        self.touch(g, a);
        if self.other {
            self.restack(c);
        }
        took
    }
    /// The units of fluid `kind` that differ from the seed's (`counted` for water).
    pub fn counted_of(&self, kind: u8) -> i64 {
        // (only water trades with the sea and rivers, or rains; lava is generated in volcanoes, `gen_other`)
        if kind == crate::fluids::WATER {
            return self.counted();
        }
        self.total_of(kind) + self.spilt.get(&kind).copied().unwrap_or(0) - self.gen_other.get(&kind).copied().unwrap_or(0)
    }
    /// The fluid in layer `layer` of column `c`, if any (stored, else as generation gives it): what a player's
    /// feet stand in.
    pub fn kind_at(&self, g: &impl Ground, c: Col, layer: f64) -> Option<u8> {
        let u = layer * U as f64;
        if self.cols.contains_key(&c) {
            return self.in_gap(c, layer).find(|n| n.water > 0 && u >= n.bottom() as f64 && u < n.surface() as f64).map(|n| n.kind);
        }
        generated_kind(layer, g.generated(c), &g.generated_other(c))
    }
    /// The fluid anywhere in block `layer` of column `c` (`kind_at` at its middle, else just over its floor): a film
    /// thinner than half a block is in the cell too, and a bucket takes it (bugs/2026-11-30_18-39-32).
    pub fn kind_in(&self, g: &impl Ground, c: Col, layer: i32) -> Option<u8> {
        self.kind_at(g, c, layer as f64 + 0.5).or_else(|| self.kind_at(g, c, layer as f64 + 0.5 / U as f64))
    }
    /// Whether column c is stored (then `kind_at` reads its nodes, else `generated_kind`).
    pub fn is_stored(&self, c: Col) -> bool {
        self.cols.contains_key(&c)
    }
    /// The layers of column c's gap that holds layer `layer`, bottom-up (none if c is not stored or it is solid there).
    fn in_gap(&self, c: Col, layer: f64) -> impl Iterator<Item = &Node> {
        let ids = self.cols.get(&c).map_or(&[][..], |v| &v[..]);
        let floor = ids.iter().map(|&i| &self.nodes[i as usize]).find(|n| (n.ceil as f64) > layer && n.floor as f64 <= layer.floor()).map(|n| n.floor);
        ids.iter().map(|&i| &self.nodes[i as usize]).filter(move |n| Some(n.floor) == floor)
    }
    /// Fluid `kind` flows with viscosity `v` instead of its row's (tests).
    pub fn set_viscosity(&mut self, kind: u8, v: i64) {
        if self.viscosity.is_empty() {
            self.viscosity = crate::fluids::FLUIDS.rows.iter().map(|r| r.viscosity as i64).collect();
        }
        self.viscosity[kind as usize] = v;
    }

    /// A gap holds at most `n` layers (tests: the cap reached with few fluids).
    pub fn set_layers(&mut self, n: u8) {
        self.most = n;
    }
    fn most(&self) -> usize {
        if self.most == 0 { LAYERS } else { self.most as usize }
    }

    /// Takes up to `units` from the gap of column `c` that holds layer `layer`; returns what it took.
    pub fn scoop(&mut self, g: &impl Ground, c: Col, layer: i32, units: i64) -> i64 {
        self.scoop_kind(g, c, layer, units, crate::fluids::WATER)
    }

    fn touch(&mut self, g: &impl Ground, a: u32) {
        let c = self.nodes[a as usize].col;
        for d in g.neighbours(c).into_iter().flatten() {
            self.materialize(g, d);
        }
        self.wake(a);
        self.dirty.insert(c, ());
    }

    /// The water surface over layer `layer` of column `c`, in layers, if that layer is under water. Columns
    /// not stored are generated water.
    pub fn surface_at(&self, g: &impl Ground, c: Col, layer: f64) -> Option<f64> {
        let top = match self.cols.get(&c) {
            Some(_) => {
                // (water's alone: what is drunk, swum in and puts out a flame; `fluid_surface_at` holds a body up in any):
                // the top of the gap's highest water layer (a dry gap's is its floor)
                self.in_gap(c, layer).filter(|n| n.kind == crate::fluids::WATER).last()?.surface()
            }
            None => {
                let (lo, hi) = g.generated(c);
                if lo < hi && (layer * U as f64) >= lo as f64 {
                    hi
                } else {
                    // generation's water in a cave under the table (ADR 0190; none in a world without one)
                    g.generated_other(c).into_iter().find(|w| w.3 == crate::fluids::WATER && (w.0 as f64..w.1 as f64).contains(&(layer * U as f64)))?.1
                }
            }
        };
        let s = top as f64 / U as f64;
        (layer < s).then_some(s)
    }

    /// `surface_at` of any fluid, with its kind: stored, or as generation gives it (water, then a volcano's lava).
    pub fn fluid_surface_at(&self, g: &impl Ground, c: Col, layer: f64) -> Option<(f64, u8)> {
        let u = layer * U as f64;
        let (top, kind) = match self.cols.get(&c) {
            // the layer at `layer`, else (over them all) the top one, as before layers
            Some(_) => {
                let n = self.in_gap(c, layer).filter(|n| n.water > 0).find(|n| u < n.surface() as f64).or_else(|| self.in_gap(c, layer).filter(|n| n.water > 0).last())?;
                (n.surface(), n.kind)
            }
            None => {
                let (lo, hi) = g.generated(c);
                if lo < hi && u >= lo as f64 {
                    (hi, crate::fluids::WATER)
                } else {
                    g.generated_other(c).into_iter().find(|w| (w.0 as f64..w.1 as f64).contains(&u)).map(|w| (w.1, w.3))?
                }
            }
        };
        let s = top as f64 / U as f64;
        (layer < s).then_some((s, kind))
    }

    /// One step of 1/60 s for every awake node.
    pub fn step(&mut self, g: &impl Ground) {
        // (the tide of a column was asked again each step: a third of `open_ends`, which was 40 % of a soak's water)
        let key = g.tide_key();
        if key.is_none() || key != self.gen_at.key {
            (self.gen_at.steps, self.gen_at.key) = (self.gen_at.steps + 1, key);
        }
        self.gen_at.step = self.gen_at.steps;
        #[cfg(test)]
        if self.slow_walks {
            self.gen_at.step = 0;
        }
        if g.moment() != self.moment {
            self.moment = g.moment();
            self.relay(g);
        }

        self.awake.sort_unstable();
        self.awake.dedup();
        self.open_ends(g, true);

        if g.cycle() {
            self.pour_inlets(g);
        }
        // the poured flows, exact over each second
        let s = (self.steps % 60) as i64;
        for k in 0..self.pours.len() {
            let (c, per_s) = self.pours[k];
            let u = per_s * (s + 1) / 60 - per_s * s / 60;
            let Some(a) = self.column_open(c) else { continue };
            if u > 0 {
                self.lift(a, u);
                self.wake(a);
            }
        }
        self.awake.sort_unstable();
        self.awake.dedup();
        // the runoff a live river column gathers, from its reach's account
        for k in 0..self.awake.len() {
            let n = &mut self.nodes[self.awake[k] as usize];
            if n.lat > 0 && n.kind == crate::fluids::WATER && !g.cycle() {
                n.lacc += n.lat;
                let add = (n.lacc >> 16) as i64;
                n.lacc &= 0xFFFF;
                if add > 0 {
                    n.water += add;
                    let c = n.col;
                    let acct = river_of(&mut self.river_at, g, c).0;
                    self.book(acct, -add);
                }
            }
        }
        let awake = std::mem::take(&mut self.awake);

        self.stepped += awake.len() as u64;
        // 1: speeds and outflows from the old state: each node reads only its own links and its neighbours'
        // water, so all are worked out before any is written back
        self.at.resize(self.nodes.len(), 0);
        let par = awake.len() >= PAR_MIN;
        #[cfg(test)]
        let par = self.par.unwrap_or(par);
        if par && self.pool.is_none() {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(PAR_THREADS - 1).thread_name(|i| format!("water {i}")).build();
            self.pool = pool.ok().map(std::sync::Arc::new);
        }
        let nodes = &self.nodes;
        // each body's pull (`fall_cap`), and what a level difference needs to move fluid
        let pulls: [f64; crate::bodies::MAX] = std::array::from_fn(|b| g.g(b as u16));
        let mut pu = self.push(g);
        if !awake.is_empty() {
            pu.near = (0..nodes.len()).map(|_| Kept::default()).collect();
        }
        #[cfg(test)]
        if self.slow_walks {
            pu.near.clear();
        }
        let (cgs, rows, dens) = (pu.cgs, &pu.rows, &pu.dens);
        let (cols, most) = (&self.cols, self.most());
        for (k, &a) in awake.iter().enumerate() {
            self.at[a as usize] = k as u32 + 1;
        }
        let at = &self.at;
        // (into one list a part: a list a node was 54,000 allocations a step in a big flow)
        let flows = |a: u32, Part { outs, runs }: &mut Part| {
            let n = &nodes[a as usize];
            let cg = cgs[n.col.body() as usize];
            let visc = rows[(n.kind as usize).min(rows.len() - 1)]; // an unknown kind (a newer save): the last row, as `Fluids::get`
            let (ha, sa, wa) = (n.head(), n.surface(), n.water);
            // what came in last step from each side, and how fast
            let mut came = [(0i64, 0i64); 4];
            for m in &n.links {
                let c = &mut came[m.dir as usize & 3];
                (c.0, c.1) = (c.0 + m.fin as i64, c.1.max(m.vin as i64));
            }
            let first = outs.len();
            let mut total = 0i64;
            // the links over an edge: the neighbour's surface under this floor, so what goes over falls (`drip`)
            let mut edges = 0u64;
            for l in &n.links {
                let b = &nodes[l.to as usize];
                let (lo, hi) = window(n, b);
                // (a layer flows through its own depth in the window)
                let area = (sa.min(hi) - lo.max(n.bottom())).clamp(0, ACAP);
                let mut v = l.v as i64;
                let hb = if area > 0 && spreads(nodes, &pu.near, a, l.to) { carry(nodes, cols, dens, most, n, b) } else { None };
                // (an open gap only: a closed one takes what levels the heads, ADR 0071; a link past the 64th is left out)
                if hb.is_some() && b.ceil == OPEN && b.surface() < n.floor as i64 * U && outs.len() - first < 64 {
                    edges |= 1u64 << (outs.len() - first);
                }
                if let Some(hb) = hb {
                    // the tide's force: the potential's slope between the two (ADR 0236 stage 2)
                    let mut dh = ha - hb.max(lo) - (n.eta - b.eta) as i64;
                    if l.dir & 4 != 0 {
                        // over a fall the reach's surface runs on as if there were none: the lip passes the
                        // reach's flow when it stands at its generated level, more when higher
                        dh = dh.min(n.grad as i64 + ha - n.top);
                    }
                    v += (dh * cg) >> UB;
                    // water that came in from straight behind brings its speed: the share of this node's water
                    // it makes up moves on at the speed it came (a front runs, a jet keeps going)
                    let (fin, vin) = came[(l.dir ^ 1) as usize & 3];
                    if fin > 0 && n.drag == 0 {
                        // (in 64 bits where it fits, as it all but always does: a 128-bit division is many times as slow)
                        let (dv, part) = (vin - v, fin.min(wa));
                        v += match dv.checked_mul(part) {
                            Some(x) => x / wa.max(1),
                            None => (dv as i128 * part as i128 / wa.max(1) as i128) as i64,
                        };
                    }
                    // friction, stronger in a thin sheet
                    if n.drag > 0 {
                        v -= ((v * n.drag as i64) >> 16).max(1);
                    } else {
                        // a thick fluid loses `visc` times water's (water's 1 is the old rule to the bit)
                        v -= ((v * visc) >> FRICTION).max(1);
                        if area < U {
                            v -= v * (U - area) * visc / (THIN * U);
                        }
                    }
                    if v < VSTOP {
                        v = 0;
                    }
                    v = v.clamp(0, VMAX);
                } else {
                    v = 0;
                }
                let mut flow = v * area + l.frac as i64;
                // a closed gap's head rises K times as fast as the water it takes in: unbounded, a full gap under
                // a block set into the sea took in a wave, shot it out again at K times the height, and swung
                // on, pumping water out over the block and leaving the gap half empty (ADR 0071). Into or out of
                // a closed gap, a link passes at most what would level the two heads, shared over its links: half
                // the difference between two open surfaces, a (K + 1)-th of it against a full gap's pressure.
                if let Some(hb) = hb.filter(|_| v > 0 && (n.ceil != OPEN || b.ceil != OPEN)) {
                    let dh = (ha - hb.max(lo)).max(0);
                    let mut most = i64::MAX;
                    if b.ceil != OPEN {
                        let room = (b.cap() - b.fill()).max(0);
                        let level = if 2 * room >= dh { dh / 2 } else { room + (dh - 2 * room) / (K + 1) };
                        most = most.min(level / b.links.len().max(1) as i64);
                    }
                    if n.ceil != OPEN {
                        let over = (n.fill() - n.cap()).max(0);
                        most = most.min((over + (sa - hb.max(lo)).max(0) / 2) / n.links.len().max(1) as i64);
                    }
                    flow = flow.min(most.max(0) << VF);
                    // (nothing passes: a speed kept for it would hold a level patch awake for ever)
                    if most <= 0 {
                        v = 0;
                    }
                }
                outs.push(Out { v: v as i32, out: (flow >> VF) as i32, frac: (flow & ((1 << VF) - 1)) as i32, falls: b.surface() < lo, kind: n.kind });
                total += flow >> VF;
            }
            // a film of water too thin to hold together over an edge drips off it at once, shared over the edges
            // (bugs/2026-11-30_18-37-16, 18-32-47): the thin sheet's friction let it out ever slower, so it stood on
            // a block for good, awake, its links drawn as falls
            // (water alone in its gap: a layer over another fluid is that one's to move; and none while more comes in:
            // what runs over a step's edge is as deep as its flow makes it, else the edge of every step stood dry in it)
            if edges != 0 && came.iter().all(|c| c.0 == 0) && visc == 1 && wa < 2 * MIN && n.ceil == OPEN && n.stack <= 1 {
                let k = edges.count_ones() as i64;
                let mut e = 0;
                for (j, o) in outs[first..].iter_mut().enumerate() {
                    let share = if j < 64 && edges & (1u64 << j) != 0 { e += 1; wa / k + (e <= wa % k) as i64 } else { 0 };
                    (o.v, o.out, o.frac) = (if share > 0 { o.v.max(VSTOP as i32 + 1) } else { 0 }, share as i32, 0);
                }
                total = wa;
            }
            // never more out than there is
            if total > wa {
                for o in &mut outs[first..] {
                    o.out = (o.out as i64 * wa.max(0) / total) as i32;
                }
            }
            for (k, (o, l)) in outs[first..].iter_mut().zip(&n.links).enumerate() {
                if o.v == 0 {
                    o.frac = 0;
                }
                if o.out > 0 && (o.falls || at[l.to as usize] == 0) {
                    runs.push(Run { from: a, to: l.to, at: (first + k) as u32 });
                }
            }
        };
        // not on rayon's global pool: side by side there, a server tick waited behind the client's chunk jobs and cave
        // walks; on the liquids' own pool in parts of 2^sh nodes, kept in order (whatever the threads, the same
        // lists), else on the caller's thread in one (the reference: `a_step_by_its_flowing_links_is_the_one_by_every_link`)
        let ch = if par { (awake.len() / (4 * PAR_THREADS)).max(PAR_CHUNK) } else { awake.len() }.next_power_of_two();
        let part = |(ids, first): (&[u32], &mut [u32])| {
            let mut p = Part { outs: Vec::with_capacity(ids.len() * 4), runs: Vec::new() };
            for (&a, f) in ids.iter().zip(first) {
                *f = p.outs.len() as u32;
                flows(a, &mut p);
            }
            p
        };
        let mut first = vec![0; awake.len()];
        let pool = self.pool.clone().filter(|_| par);
        let parts = spread(pool.as_deref(), awake.chunks(ch).zip(first.chunks_mut(ch)).collect(), part);
        // (the fluid of each node with a heat, before the step zeroes an emptied one's kind: its crust is handed under it; the review)
        // (only the awake can empty; `awake` is sorted, so these are too)
        let hot_kinds: Vec<(u32, u8)> = if self.heat.is_empty() { Vec::new() } else { awake.iter().filter(|a| self.heat.contains_key(a)).map(|&a| (a, self.nodes[a as usize].kind)).collect() };
        let Moved { touched, states, foreign } = self.carry_out(g, &awake, Flows { sh: ch.trailing_zeros(), first, parts }, &pulls, pool.as_deref());
        self.awake = self.stay(awake, &touched, &states, &pu, pool.as_deref());
        // a node its fluid left keeps no heat: its crust to a neighbour, as `drop_layer` does (else a save wrote it until `cool`'s turn,
        // and fluid back before that took the old heat; the soak of dams, 2026-12-17)
        if !self.heat.is_empty() {
            for &a in &touched {
                if self.nodes[a as usize].water == 0 {
                    if let Some(h) = self.heat.remove(&a) {
                        self.hand_crust(a, hot_kinds.binary_search_by_key(&a, |x| x.0).map_or(self.nodes[a as usize].kind, |k| hot_kinds[k].1), &h);
                    }
                }
            }
        }

        if self.other {
            let layered: Vec<u32> = touched.iter().zip(&states).filter(|x| x.1 & LAYERED != 0).map(|x| *x.0).collect();
            self.layers_after(g, foreign, &layered);
        }
        self.open_ends(g, false);

        self.steps += 1;
        if self.steps.is_multiple_of(SETTLE_EVERY) {
            self.settle(g);
            self.forget_matching(g);
        }

        if self.steps.is_multiple_of(60) && !g.cycle() {
            self.run_reaches(g);
        }

        self.gen_at.step = 0;
    }

    /// Step 3: who of the `touched` (the `awake` first) stays awake: moving nodes, nodes that just received, and the
    /// sleeping neighbours a level difference would move. A node that moves and has none asleep beside it (`states`)
    /// stays and wakes nobody: nothing of it is looked at. The rest ask their links, on the pool for a big step: a node
    /// falls asleep only when no link of it would move either way, so no order of them wakes it again.
    fn stay(&mut self, mut awake: Vec<u32>, touched: &[u32], states: &[u8], pu: &Push, pool: Option<&rayon::ThreadPool>) -> Vec<u32> {
        #[cfg(test)]
        if self.slow_walks {
            return self.stay_ref(awake.len(), touched, states, pu);
        }
        let look: Vec<(u32, bool)> = touched.iter().zip(states).filter(|x| x.1 & (MOVES | SHORE) != MOVES).map(|(&a, s)| (a, s & MOVES != 0)).collect();
        // (the nodes woken, and those that do not move with whether a link of them would)
        let ask = |list: &[(u32, bool)]| {
            let (mut woken, mut still) = (Vec::new(), Vec::new());
            for &(a, mv) in list {
                let mut pull = false;
                for l in &self.nodes[a as usize].links {
                    let up = (1..=awake.len() as u32).contains(&self.at[l.to as usize]);
                    // an awake neighbour sees to itself; a moving node stays awake anyway
                    if mv && up {
                        continue;
                    }
                    let push = |x: u32, y: u32| pushes(&self.nodes, &self.cols, pu, x, y);
                    if push(a, l.to) || push(l.to, a) {
                        pull = true;
                        if !up {
                            woken.push(l.to);
                        }
                    }
                }
                if !mv {
                    still.push((a, pull));
                }
            }
            (woken, still)
        };
        let asked = spread(pool.filter(|_| look.len() > PAR_CHUNK), look.chunks(PAR_CHUNK).collect(), ask);
        let mut more = touched[awake.len()..].to_vec();
        let mut fell = false;
        for (woken, still) in asked {
            more.extend(woken);
            for (a, pull) in still {
                let n = &mut self.nodes[a as usize];
                n.quiet = if pull { 0 } else { n.quiet.saturating_add(1) };
                if n.quiet >= QUIET {
                    (self.at[a as usize], fell) = (0, true);
                    self.fall_asleep(a);
                }
            }
        }
        if fell {
            awake.retain(|&a| self.at[a as usize] != 0);
        }
        touched.iter().for_each(|&a| self.at[a as usize] = 0);
        for &a in &more {
            let n = &mut self.nodes[a as usize];
            if n.quiet == u16::MAX {
                n.quiet = 0;
            }
        }
        if !more.is_empty() {
            // (two sorted runs: a stable sort joins them)
            more.sort_unstable();
            awake.extend(more);
            awake.sort();
            awake.dedup();
        }
        awake
    }
    /// Node `a`, still for QUIET steps, sleeps as it lies.
    fn fall_asleep(&mut self, a: u32) {
        let n = &mut self.nodes[a as usize];
        (n.quiet, n.laid) = (u16::MAX, n.eta);
        self.slept.push(a);
        for l in &mut n.links {
            (l.v, l.out, l.frac, l.fin, l.vin) = (0, 0, 0, 0, 0);
        }
        // asleep away from what the clients last heard: they get it exactly now
        if n.water != n.sent {
            let c = n.col;
            self.dirty.insert(c, ());
        }
    }
    /// `stay` as first written, every node asking every link in order (tests: its reference).
    #[cfg(test)]
    fn stay_ref(&mut self, awake: usize, touched: &[u32], states: &[u8], pu: &Push) -> Vec<u32> {
        let mut next = Vec::with_capacity(touched.len());
        for (&a, s) in touched.iter().zip(states) {
            let mv = s & MOVES != 0;
            let mut pull = false;
            for l in &self.nodes[a as usize].links {
                // (by its place: the awake come first in `touched`, and one that fell asleep or woke below is put right)
                let up = (1..=awake as u32).contains(&self.at[l.to as usize]);
                // an awake neighbour sees to itself; a moving node stays awake anyway
                if mv && up {
                    continue;
                }
                let push = |x: u32, y: u32| pushes(&self.nodes, &self.cols, pu, x, y);
                if push(a, l.to) || push(l.to, a) {
                    pull = true;
                    if !up {
                        next.push(l.to);
                    }
                }
            }
            let n = &mut self.nodes[a as usize];
            n.quiet = if mv || pull { 0 } else { n.quiet.saturating_add(1) };
            if n.quiet < QUIET {
                self.at[a as usize] = 1;
                next.push(a);
            } else {
                self.at[a as usize] = 0;
                self.fall_asleep(a);
            }
        }
        touched.iter().for_each(|&a| self.at[a as usize] = 0);
        for &a in &next {
            if self.nodes[a as usize].quiet == u16::MAX {
                self.nodes[a as usize].quiet = 0;
            }
        }
        next.sort_unstable();
        next.dedup();
        next
    }

    /// Step 1b and 2: what each link lets out (`flows`, the awake nodes' links) is held to what can fall, written to the
    /// links and moved: each node gathers what its neighbours' links let in, so a run of nodes is written on its own
    /// thread and only `flows` is read of the others. `at` is left as the nodes' places in `touched`.
    fn carry_out(&mut self, g: &impl Ground, awake: &[u32], mut flows: Flows, pulls: &[f64; crate::bodies::MAX], pool: Option<&rayon::ThreadPool>) -> Moved {
        #[cfg(test)]
        if self.slow_walks || self.slow_heat {
            return self.carry_out_ref(g, awake, flows.parts.into_iter().flat_map(|p| p.outs).collect(), pulls);
        }
        // 1b: water falling into a gap (its surface under the opening) goes down that column one block wide,
        // at most as fast as Torricelli's sqrt(2 g h) for the head h over the opening; a hole in a lake's floor
        // drains it through one block, not through every side of the column over the hole
        let mut fall: FxMap<u32, (i64, i64)> = FxMap::default();
        for p in &flows.parts {
            for (r, o) in p.runs.iter().map(|r| (r, &p.outs[r.at as usize])).filter(|x| x.1.falls) {
                let n = &self.nodes[r.from as usize];
                let lo = n.floor.max(self.nodes[r.to as usize].floor) as i64 * U;
                let e = fall.entry(r.to).or_insert((0, 0));
                (e.0, e.1) = (e.0 + o.out as i64, e.1.max(n.head() - lo));
            }
        }
        let nodes = &self.nodes;
        fall.retain(|&to, (sum, h)| {
            let cap = fall_cap(*h, pulls[nodes[to as usize].col.body() as usize]);
            *h = cap;
            *sum > cap
        });
        let mut touched: Vec<u32> = awake.to_vec();
        for Part { outs, runs } in &mut flows.parts {
            for r in runs.iter() {
                let o = &mut outs[r.at as usize];
                if let Some(&(sum, cap)) = fall.get(&r.to).filter(|_| o.falls) {
                    (o.out, o.v) = ((o.out as i64 * cap / sum) as i32, (o.v as i64 * cap / sum) as i32);
                }
                if o.out > 0 && self.at[r.to as usize] == 0 {
                    touched.push(r.to);
                    self.at[r.to as usize] = touched.len() as u32;
                }
            }
        }
        // 2: every awake node and every node it sends to gathers what flows in and out, and notes what came
        // in through each link for the next step's carried speed
        let (at, heat, other, flows) = (&self.at, &self.heat, self.other, &flows);
        let rows = crate::fluids::FLUIDS.now();
        let hot: [bool; 256] = std::array::from_fn(|k| k as u8 != crate::fluids::WATER && rows.get(k as u8).heat.is_some());
        let gather = |a: u32, n: &mut Node, own: &[Out], came: &mut Came| {
            let Came { states, foreign, mixed } = came;
            let (mut inn, mut gone, mut s) = (0i64, 0i64, if n.stack > 1 { LAYERED } else { 0 });
            let (was, mut kind) = (n.water, n.kind);
            let mut others = false;
            for (j, l) in n.links.iter_mut().enumerate() {
                // (first what it lets out: a node asleep lets out nothing)
                if let Some(o) = own.get(j) {
                    (l.v, l.out, l.frac) = (o.v, o.out, o.frac);
                }
                gone += l.out as i64;
                let k = at[l.to as usize];
                // (a river column built asleep has links with a speed and no flow: its neighbour's `vin` is 0 where the first
                // pass noted that speed; a river's node, `drag` over 0, never reads its `vin`)
                if (1..=awake.len() as u32).contains(&k) {
                    let o = flows.of(k, l.back as usize);
                    (l.fin, l.vin) = (o.out, o.v);
                    inn += o.out as i64;
                    others |= o.out > 0 && (was == 0 || o.kind != kind);
                } else {
                    s |= SHORE;
                    (l.fin, l.vin) = (0, 0);
                }
                if l.v > 0 || l.out > 0 || l.fin > 0 {
                    s |= MOVES;
                }
            }
            // a dry layer takes the kind of its first link that brings any; what another fluid brings a layer goes on to
            // its own layer in that gap, or a new one, after the step (`foreign`: receiver, kind, units, sender)
            if other && others {
                let mut have = (was != 0).then_some(kind);
                for l in n.links.iter().filter(|l| l.fin > 0) {
                    let from = flows.of(at[l.to as usize], l.back as usize).kind;
                    if *have.get_or_insert(from) != from {
                        foreign.push((a, from, l.fin as i64, l.to));
                        inn -= l.fin as i64;
                    }
                }
                kind = have.unwrap_or(kind);
                n.kind = kind;
            }
            // heat rides with what flows (water carries none)
            if other && inn > 0 && hot[kind as usize] {
                let m = Mix { water: was, kind, own: (was - gone).max(0) };
                if let (true, h) = mix(a, &n.links, m, flows, at, heat, |_| None) {
                    mixed.push((a, m, h));
                }
            }
            n.water += inn - gone;
            // (an emptied layer of a stack keeps its fluid until `layers_after` drops it)
            if n.water == 0 && n.stack == 1 {
                n.kind = 0;
            }
            if s & MOVES != 0 {
                n.quiet = 0;
            }
            states.push(s);
        };
        let ch = 1 << flows.sh;
        let some = |(((base, nodes), ids), p): (((u32, &mut [Node]), &[u32]), usize)| {
            let mut came = Came { states: Vec::with_capacity(ids.len()), ..Came::default() };
            let outs = &flows.parts[p].outs;
            let first = &flows.first[p << flows.sh..];
            for (k, &a) in ids.iter().enumerate() {
                let n = &mut nodes[(a - base) as usize];
                let f = first[k] as usize;
                let own = &outs[f..f + n.links.len()];
                gather(a, n, own, &mut came);
            }
            came
        };
        let runs = runs_of(&mut self.nodes, awake, ch);
        let mut came = spread(pool, runs.into_iter().zip(awake.chunks(ch)).zip(0..).collect(), some);
        let mut rest = Came::default();
        for &a in &touched[awake.len()..] {
            gather(a, &mut self.nodes[a as usize], &[], &mut rest);
        }
        came.push(rest);
        // a sender at rest carries its rest's heat, which it is given after (by its water before the step); a node given it
        // that mixes takes it as its own
        let mut given = Vec::new();
        let mut mixed = Vec::new();
        for (a, m, h) in came.iter_mut().flat_map(|c| c.mixed.drain(..)) {
            let h = h.or_else(|| {
                mix(a, &self.nodes[a as usize].links, m, flows, at, heat, |b| {
                    let n = &self.nodes[b as usize];
                    let was = if b == a {
                        m
                    } else {
                        // (a sender is awake: its units before the step are its now, less what came, and what it let out)
                        let mut was = Mix { water: n.water, kind: m.kind, own: 0 };
                        let mut have = was.water + n.links.iter().map(|l| l.out as i64).sum::<i64>();
                        have -= n.links.iter().filter(|l| l.fin > 0 && flows.of(at[l.to as usize], l.back as usize).kind == m.kind).map(|l| l.fin as i64).sum::<i64>();
                        was.water = have;
                        was
                    };
                    let t = g.heat_of(n.col, n.floor as f64 + was.water.min(n.cap()) as f64 / U as f64 * 0.5, was.kind) as f64;
                    if b != a {
                        given.push((b, t));
                    }
                    Some(t)
                })
                .1
            });
            mixed.extend(h.map(|h| (a, h)));
        }
        for (a, t) in given {
            self.heat.insert(a, Therm { t, age: 0.0, frac: 0.0, solid: 0 });
        }
        for (a, h) in mixed {
            self.heat.insert(a, h);
        }
        let (mut states, mut foreign) = (Vec::with_capacity(touched.len()), Vec::new());
        for c in came {
            states.extend(c.states);
            foreign.extend(c.foreign);
        }
        Moved { touched, states, foreign }
    }
    /// `carry_out` as first written, every link followed in each pass (tests: its reference).
    #[cfg(test)]
    fn carry_out_ref(&mut self, g: &impl Ground, awake: &[u32], outs: Vec<Out>, pulls: &[f64; crate::bodies::MAX]) -> Moved {
        let mut outs = outs.into_iter();
        for &a in awake {
            for (l, Out { v, out, frac, .. }) in self.nodes[a as usize].links.iter_mut().zip(&mut outs) {
                (l.v, l.frac, l.out) = (v, frac, out);
            }
        }
        // 1b: water falling into a gap (its surface under the opening) goes down that column one block wide,
        // at most as fast as Torricelli's sqrt(2 g h) for the head h over the opening; a hole in a lake's floor
        // drains it through one block, not through every side of the column over the hole
        let mut fall: FxMap<u32, (i64, i64)> = FxMap::default();
        for &a in awake {
            let n = &self.nodes[a as usize];
            for l in n.links.iter().filter(|l| l.out > 0) {
                let b = &self.nodes[l.to as usize];
                let lo = n.floor.max(b.floor) as i64 * U;
                if b.surface() < lo {
                    let e = fall.entry(l.to).or_insert((0, 0));
                    (e.0, e.1) = (e.0 + l.out as i64, e.1.max(n.head() - lo));
                }
            }
        }
        let nodes = &self.nodes;
        fall.retain(|&to, (sum, h)| *sum > fall_cap(*h, pulls[nodes[to as usize].col.body() as usize]));
        if !fall.is_empty() {
            for &a in awake {
                let fa = self.nodes[a as usize].floor;
                for k in 0..self.nodes[a as usize].links.len() {
                    let l = self.nodes[a as usize].links[k];
                    let b = &self.nodes[l.to as usize];
                    let lo = fa.max(b.floor) as i64 * U;
                    if let Some(&(sum, h)) = fall.get(&l.to) {
                        if l.out > 0 && b.surface() < lo {
                            let cap = fall_cap(h, pulls[b.col.body() as usize]);
                            let m = &mut self.nodes[a as usize].links[k];
                            m.out = (m.out as i64 * cap / sum) as i32;
                            m.v = (m.v as i64 * cap / sum) as i32;
                        }
                    }
                }
            }
        }
        // 2: every awake node and every node it sends to gathers what flows in and out, and notes what came
        // in through each link for the next step's carried speed
        let mut touched: Vec<u32> = Vec::with_capacity(awake.len() * 2);
        for &a in awake {
            touched.push(a);
            self.at[a as usize] = touched.len() as u32;
        }
        for &a in awake {
            for k in 0..self.nodes[a as usize].links.len() {
                let l = self.nodes[a as usize].links[k];
                if l.out > 0 && self.at[l.to as usize] == 0 {
                    touched.push(l.to);
                    self.at[l.to as usize] = touched.len() as u32;
                }
            }
        }
        // a dry layer takes the kind of its first link that brings any; what another fluid brings a layer goes on to
        // its own layer in that gap, or a new one, after the step (`foreign`: receiver, kind, units, sender)
        let mut foreign: Vec<(u32, u8, i64, u32)> = Vec::new();
        let mut divert: FxMap<u32, i64> = FxMap::default();
        if self.other {
            for &a in &touched {
                let wet = self.nodes[a as usize].water != 0;
                let mut kind = wet.then_some(self.nodes[a as usize].kind);
                for k in 0..self.nodes[a as usize].links.len() {
                    let l = self.nodes[a as usize].links[k];
                    let (from, m) = (self.nodes[l.to as usize].kind, self.nodes[l.to as usize].links[l.back as usize]);
                    if m.out <= 0 {
                        continue;
                    }
                    match kind {
                        None => kind = Some(from),
                        Some(have) if have != from => {
                            foreign.push((a, from, m.out as i64, l.to));
                            *divert.entry(a).or_default() += m.out as i64;
                        }
                        _ => {}
                    }
                }
                if let Some(k) = kind.filter(|_| !wet) {
                    self.nodes[a as usize].kind = k;
                }
            }
            // heat rides with what flows (water carries none)
            self.mix_heat_ref(g, &touched);
        }
        let mut states: Vec<u8> = Vec::with_capacity(touched.len());
        for &a in &touched {
            let mut d = 0i64;
            let mut mv = false;
            for k in 0..self.nodes[a as usize].links.len() {
                let l = self.nodes[a as usize].links[k];
                let m = self.nodes[l.to as usize].links[l.back as usize];
                d += m.out as i64 - l.out as i64;
                mv |= l.v > 0 || l.out > 0 || m.out > 0;
                let n = &mut self.nodes[a as usize].links[k];
                (n.fin, n.vin) = (m.out, m.v);
            }
            if !divert.is_empty() {
                d -= divert.get(&a).copied().unwrap_or(0);
            }
            let n = &mut self.nodes[a as usize];
            n.water += d;
            // (an emptied layer of a stack keeps its fluid until `layers_after` drops it)
            if n.water == 0 && n.stack == 1 {
                n.kind = 0;
            }
            states.push(if mv { MOVES } else { 0 } | SHORE | LAYERED);
            if mv {
                self.nodes[a as usize].quiet = 0;
            }
        }
        Moved { touched, states, foreign }
    }

    /// A new second (`Ground::moment`): generation's water is asked again, every stored node takes the tide's
    /// equilibrium now (`Node::eta`), and a sleeping body whose equilibrium moved BAND or more since it was laid is
    /// laid again in place, asleep (`flatten`; beside the sea, at the sea's level, the difference to its account): the
    /// tide's slope is under VSTOP's head a column, so links alone never raise it (`prototypes/tide-force`). A body
    /// laid off calm (over SETTLE_DH) is woken instead. Sleeping water whose tide did not move costs a comparison.
    fn relay(&mut self, g: &impl Ground) {
        // (`gen_at` is kept: what the tide moves is worked out from it every time; grown to twice the stored
        // columns, it keeps only theirs, and the dry ones beside them are asked again, once)
        if self.gen_at.map.len() > 2 * self.cols.len() + 4096 {
            let cols = &self.cols;
            self.gen_at.map.retain(|c, _| cols.contains_key(c));
        }
        self.coarse_at.clear();
        self.river_at.clear();
        // (every view is of the last moment's tide now; dropped, so the map holds only what is looked at)
        self.edges.clear(); self.edge_dirty.clear();
        let mut moved = Vec::new();
        let was = std::mem::take(&mut self.tile_eta);
        let (cols, nodes) = (&self.cols, &mut self.nodes);
        for (&t, list) in &self.tiles {
            let one = g.tile_tide(t).map(|x| x as i32);
            #[cfg(test)]
            let one = one.filter(|_| !self.slow_walks);
            // (the same as last second: its nodes hold it, a column stored since took it as it was built, and none was off
            // its laying by BAND then; asked of each of 143,000 stored columns it was 25 ms)
            if one.is_some() && was.get(&t).copied() == one {
                self.tile_eta.insert(t, one.unwrap_or(0));
                continue;
            }
            let before = moved.len();
            for c in list {
                let eta = one.unwrap_or_else(|| g.tide(*c) as i32);
                for &a in &cols[c] {
                    let n = &mut nodes[a as usize];
                    n.eta = eta;
                    if n.quiet == u16::MAX && n.water > 0 && (n.eta - n.laid).abs() as i64 >= BAND {
                        moved.push(a);
                    }
                }
            }
            if let Some(eta) = one.filter(|_| moved.len() == before) {
                self.tile_eta.insert(t, eta);
            }
        }
        moved.sort_unstable();
        let mut seen = vec![false; self.nodes.len()];
        for a in moved {
            if seen.has(a) {
                continue;
            }
            match self.gather(g, a, &mut seen) {
                Some((body, sea)) if body.iter().all(|&b| self.nodes[b as usize].quiet == u16::MAX) => self.lay(g, &body, sea),
                Some(_) => {}
                None => self.wake(a),
            }
        }
    }

    /// Once a second, each reach's open water passes on what it took in (or gave out) to the reach below: a
    /// linear store, out = extra / hold, at least a unit a second so it empties. Highest account first, so the
    /// bake's reaches (numbered downstream first) mostly pass water down in one tick; any order keeps the count.
    fn run_reaches(&mut self, g: &impl Ground) {
        let accts: Vec<u32> = self.reach_extra.keys().rev().copied().collect();
        for a in accts {
            let x = self.reach_extra[&a];
            if x == 0 {
                self.reach_extra.remove(&a);
                continue;
            }
            let (down, hold) = g.down(a);
            let out = if hold <= 1.0 { x } else { x.signum() * ((x.abs() as f64 / hold) as i64).max(1) };
            *self.reach_extra.get_mut(&a).unwrap() -= out;
            self.book(down, out);
        }
        // the rain the reaches hold, by the same linear store, into the rain of the reach below
        let accts: Vec<u32> = self.rain_held.keys().rev().copied().collect();
        for a in accts {
            let x = self.rain_held[&a];
            if x == 0 {
                self.rain_held.remove(&a);
                continue;
            }
            let (down, hold) = g.down(a);
            let out = if hold <= 1.0 { x } else { x.signum() * ((x.abs() as f64 / hold) as i64).max(1) };
            *self.rain_held.get_mut(&a).unwrap() -= out;
            if down == SEA {
                self.sea_extra += out;
            } else {
                *self.rain_held.entry(down).or_default() += out;
            }
        }
    }

    /// The flow reach `acct` carries over its generated (dry-weather) one, units a second: the rain it holds
    /// over the time it holds it (a wheel's read: one lookup).
    pub fn reach_flow(&self, g: &impl Ground, acct: u32) -> f64 {
        let x = self.rain_held.get(&acct).copied().unwrap_or(0).max(0) as f64;
        x / g.down(acct).1.max(1.0)
    }

    /// Calm water is laid flat and put to sleep as one body. Friction alone leaves a slowly filled lake
    /// tilted and lets the last millimetres creep for minutes; a body whose flow is all slow and whose level
    /// differs by less than SETTLE_DH is given its one exact level instead (every unit kept).
    fn settle(&mut self, g: &impl Ground) {
        #[cfg(test)]
        if self.slow_walks {
            return self.settle_with(g, FxMap::<u32, ()>::default());
        }
        // (a flag a node: a map of a 44,000-node body was a third of a walk)
        self.settle_with(g, vec![false; self.nodes.len()]);
    }
    fn settle_with(&mut self, g: &impl Ground, mut seen: impl Marks) {
        let mut forget: Vec<Col> = Vec::new();
        let starts = self.awake.clone();
        for a in starts {
            if seen.has(a) {
                continue;
            }
            let Some((body, sea)) = self.gather(g, a, &mut seen) else { continue };
            if body.len() < 2 {
                continue;
            }
            let near = sea.is_some();
            self.lay(g, &body, sea);
            if near {
                // columns back to what generation gives, wet or the dry shore around them, are not stored
                for &a in &body {
                    let c = self.nodes[a as usize].col;
                    forget.push(c);
                    forget.extend(g.neighbours(c).into_iter().flatten());
                }
            }
        }
        self.awake.retain(|a| self.nodes[*a as usize].quiet != u16::MAX || !seen.has(*a));
        self.forget(g, forget);
    }

    /// The body of water node `a` is in (nodes joined by links wet on both sides, of one fluid), sorted, if it is
    /// calm (its flow under VSLOW, its heads less the tide within SETTLE_DH of each other and of the open sea beside
    /// it, at most SETTLE_MAX nodes), and the open sea's level and account beside it: what `settle` and `relay` lay.
    /// Every node it reaches is put in `seen`.
    fn gather(&mut self, g: &impl Ground, a: u32, seen: &mut impl Marks) -> Option<(Vec<u32>, Option<(i64, u32)>)> {
        let mut body = vec![a];
        seen.mark(a);
        // a node pouring over a fall is the fall's: never laid, its body lies flat without it (its drawdown and the
        // friction of the flow to it would hold a fed lake past SETTLE_DH), and the shore wake keeps feeding it
        if pours(&self.nodes, &self.nodes[a as usize]) {
            return None;
        }
        let (mut k, mut calm) = (0, true);
        let (mut lo_h, mut hi_h) = (i64::MAX, i64::MIN);
        let mut sea = None;
        while k < body.len() && calm {
            let n = &self.nodes[body[k] as usize];
            k += 1;
            if n.water == 0 {
                continue;
            }
            // open sea next to it that is not stored: only a node whose rim was never stored can have it
            // (only water: another fluid is never laid at the sea's level nor given to it)
            // (a stack of layers is never laid at the sea's level: the sea is water alone)
            calm &= n.stack == 1 || n.ceil == OPEN;
            if !n.rim && n.ceil == OPEN && n.kind == crate::fluids::WATER && n.stack == 1 {
                for d in g.neighbours(n.col).into_iter().flatten().filter(|d| !self.cols.contains_key(d)) {
                    let (lo, hi) = gen_of(&mut self.gen_at, g, d);
                    if lo < hi && n.surface() > lo.max(n.floor as i64 * U) {
                        // (the sea's head less its tide, with this column's: a neighbour's differs by under a unit)
                        sea = Some((hi - n.eta as i64, d));
                    }
                }
            }
            let h = n.head() - n.eta as i64;
            (lo_h, hi_h) = (lo_h.min(h), hi_h.max(h));
            for l in &n.links {
                let b = &self.nodes[l.to as usize];
                if fall(n, b) || pours(&self.nodes, b) {
                    continue;
                }
                calm &= (l.v as i64) < VSLOW;
                let (lo, hi) = window(n, b);
                if n.surface().min(hi) > lo && b.surface().min(hi) > lo && b.kind == n.kind && !seen.has(l.to) {
                    seen.mark(l.to);
                    body.push(l.to);
                }
            }
            calm &= hi_h - lo_h < SETTLE_DH && body.len() <= SETTLE_MAX;
        }
        if !calm || sea.is_some_and(|(l, _)| (lo_h - l).abs().max((hi_h - l).abs()) >= SETTLE_DH) {
            return None;
        }
        body.sort_unstable();
        Some((body, sea.map(|(l, d)| (l, acct_at(&mut self.river_at, &mut self.coarse_at, &mut self.gen_at, g, d)))))
    }

    /// Lays a calm `body` (`gather`) at rest, asleep (`flatten`), its layers sorted again.
    fn lay(&mut self, g: &impl Ground, body: &[u32], sea: Option<(i64, u32)>) {
        self.flatten(body, sea);
        // the shore: a node that would spill onto a neighbour outside the body stays awake, or a pool laid flat beside
        // a dry sill would never go over it, however much is poured in (`prototypes/fall-band`). Thin fluids only: a
        // thick one at rest holds a slope that laying it flat undoes, so woken it would creep and be laid for ever
        let pu = self.push(g);
        let shore: Vec<u32> = body
            .iter()
            .copied()
            .filter(|&a| {
                let n = &self.nodes[a as usize];
                // (2 MIN deep at least: thinner water laid asleep on a ledge stays, as it always did)
                n.water >= 2 * MIN
                    && pu.rows[(n.kind as usize).min(pu.rows.len() - 1)] == 1
                    && n.links.iter().any(|l| body.binary_search(&l.to).is_err() && pushes(&self.nodes, &self.cols, &pu, a, l.to))
            })
            .collect();
        shore.into_iter().for_each(|a| self.wake(a));
        if self.other {
            let mut cols: Vec<Col> = body.iter().filter(|&&a| self.nodes[a as usize].stack > 1).map(|&a| self.nodes[a as usize].col).collect();
            cols.dedup();
            cols.into_iter().for_each(|c| self.restack(c));
        }
    }

    /// Column c was stored or taken out: its neighbours' views go at the next look. None kept, nothing to note; past
    /// EDGE_DIRTY_MAX all go now (a calm world dug for hours kept every change until an edge column woke).
    fn edge_changed(&mut self, c: Col) {
        if self.edges.is_empty() {
            return;
        }
        if self.edge_dirty.len() >= EDGE_DIRTY_MAX {
            self.edges.clear(); self.edge_dirty.clear();
            return;
        }
        self.edge_dirty.push(c);
    }

    /// Column c's `Edge` (outside a step, or under `slow_walks`, made afresh and not kept).
    fn edge(&mut self, g: &impl Ground, c: Col) -> Edge {
        for d in std::mem::take(&mut self.edge_dirty) {
            self.edges.remove(&d);
            g.neighbours(d).into_iter().flatten().for_each(|x| drop(self.edges.remove(&x)));
        }
        let step = self.gen_at.step;
        let kept = self.edges.get(&c).copied().filter(|_| step != 0);
        let mut e = match kept {
            Some(e) if e.stamp == step => e,
            // the same neighbours, at another tide
            Some(mut e) => {
                e.own = gen_of(&mut self.gen_at, g, c);
                for k in 0..e.n as usize {
                    e.nb[k].1 = gen_of(&mut self.gen_at, g, e.nb[k].0);
                }
                e
            }
            None => {
                let mut e = Edge { stamp: step, own: gen_of(&mut self.gen_at, g, c), nb: [(Col(0), (0, 0)); 4], n: 0 };
                for d in g.neighbours(c).into_iter().flatten().filter(|d| !self.cols.contains_key(d)) {
                    e.nb[e.n as usize] = (d, gen_of(&mut self.gen_at, g, d));
                    e.n += 1;
                }
                e
            }
        };
        #[cfg(test)]
        {
            // (by the kept `Still`, as `gen_of` answers)
            let at = |d: Col| g.at_tide(d, self.gen_at.map.get(&d).map_or_else(|| g.still(d), |x| x.0));
            let fresh: Vec<(Col, (i64, i64))> = g.neighbours(c).into_iter().flatten().filter(|d| !self.cols.contains_key(d)).map(|d| (d, at(d))).collect();
            let own = at(c);
            assert_eq!((e.own, &e.nb[..e.n as usize]), (own, &fresh[..]), "the edge kept as made again");
        }
        if step != 0 {
            e.stamp = step;
            self.edges.insert(c, e);
        }
        e
    }

    /// The edge of the stored water against open water that is not stored (the sea, a lake, a river reach).
    /// At the start of a step (`start`): moving water may reach any neighbour, so those are stored before
    /// anything moves, and an open river upstream pours in its flow. At its end: an open end that holds a level
    /// is put back to it, the difference to its account.
    fn open_ends(&mut self, g: &impl Ground, start: bool) {
        // moving water may reach any neighbour, so those are stored before anything moves; open sea next to
        // water at sea level is the exception: that water is held at sea level and trades with the sea
        let mut cols: Vec<Col> = self.awake.iter().filter(|&&a| !self.nodes[a as usize].rim).map(|&a| self.nodes[a as usize].col).collect();
        cols.sort_unstable();
        cols.dedup();
        for c in cols {
            let e = self.edge(g, c);
            let own = e.own;
            let ids = &self.cols[&c];
            let open = ids.iter().copied().find(|&a| self.nodes[a as usize].ceil == OPEN);
            let mut sea = None;
            // water under a roof at or under generation's level (a sea or lake under its ice), from its bed up
            let under = ids.iter().copied().find(|&a| {
                let n = &self.nodes[a as usize];
                n.ceil != OPEN && n.floor as i64 * U == own.0 && own.0 < own.1 && n.ceil as i64 * U <= own.1 && n.kind == crate::fluids::WATER && n.stack == 1
            });
            let mut roofed = None;
            let mut grow: Vec<Col> = Vec::new();
            let mut feed: Vec<(i64, u32)> = Vec::new();
            let mut rainfed: Vec<(i64, u32)> = Vec::new();
            for &(d, (lo, hi)) in &e.nb[..e.n as usize] {
                // (that water beside the gap itself, not over a higher bed with rock between)
                if !start && lo < hi && hi == own.1 && under.is_some_and(|a| lo < self.nodes[a as usize].ceil as i64 * U) {
                    roofed = Some(acct_at(&mut self.river_at, &mut self.coarse_at, &mut self.gen_at, g, d));
                }
                match open.map(|a| &self.nodes[a as usize]) {
                    // (only water alone trades with open water; another fluid, or layers, store the column)
                    Some(n) if lo < hi && n.floor as i64 * U < hi && n.kind == crate::fluids::WATER && n.stack == 1 => {
                        // held at its own generated level (a river slopes), or the open water's where generation
                        // left this column dry (dug); open water downstream takes whatever arrives and gives back
                        // what is missing, open water level or upstream only while the surface is near it
                        let t = if own.0 < own.1 { own.1 } else { hi };
                        if hi > t {
                            // upstream: the open river pours in its steady flow whatever this column holds, until
                            // the water here stands over its level (a dam's pond: the patch grows upstream)
                            // (after the flow, `!start`, only `sea` below is read: what is poured or grown is not
                            // worked out a second time)
                            if !start {
                            } else if n.surface() > t + SEA_DH {
                                grow.push(d);
                            } else if g.cycle() {
                                // the water cycle: what runs in is the coarse land's (`inlets`), none poured from nowhere
                            } else if let (acct, Some((q, grad, _))) = river_of(&mut self.river_at, g, d) {
                                // its share of the reach's flow: all of it straight downstream, none across; the
                                // dry-weather base from the reach's account, and the rain's flow on top from its rain
                                let share = q * ((hi - t) as f64 / grad.max(1.0)).min(1.0);
                                feed.push((share.round() as i64, acct));
                                let base = g.base(acct);
                                if base > 0.0 {
                                    // up, so light rain on a small river is poured too (capped by what the reach holds)
                                    rainfed.push(((share * self.reach_flow(g, acct) / base).ceil() as i64, acct));
                                }
                            }
                        } else if hi < t || (n.surface() - t).abs() < SEA_DH {
                            sea = Some((t, acct_at(&mut self.river_at, &mut self.coarse_at, &mut self.gen_at, g, d)));
                        } else if start {
                            grow.push(d);
                        }
                    }
                    // a dry column over the open water beside it: nothing can pass between them
                    Some(n) if n.water == 0 && n.stack == 1 && lo < hi && n.floor as i64 * U >= hi => {}
                    _ if start => grow.push(d),
                    _ => {}
                }
            }
            if !start {
                // the still water under the ice goes on past the stored patch as the open sea does: its edge is held at
                // that water's pressure, the difference to its account
                if let (Some(a), Some(acct)) = (under, roofed) {
                    let n = &mut self.nodes[a as usize];
                    let roof = n.ceil as i64 * U;
                    let want = roof - own.0 + (own.1 - roof) / K;
                    let d = n.water - want;
                    n.water = want;
                    let unsent = n.quiet == u16::MAX && n.water != n.sent;
                    self.book(acct, d);
                    if unsent {
                        self.dirty.insert(c, ());
                    }
                }
                // after the flow: the open ends that hold a level put it back exactly (what is sent and saved)
                if let (Some(a), Some((hi, acct))) = (open, sea) {
                    let n = &mut self.nodes[a as usize];
                    let want = hi - n.floor as i64 * U;
                    let d = n.water - want;
                    n.water = want;
                    self.book(acct, d);
                    let n = &self.nodes[a as usize];
                    // the open node may sleep while another node of its column moves: no step will send this
                    if n.quiet == u16::MAX && n.water != n.sent {
                        self.dirty.insert(c, ());
                    }
                }
                continue;
            }
            for d in grow {
                self.materialize(g, d);
            }
            if let Some(a) = open {
                for (q, acct) in feed {
                    self.nodes[a as usize].water += q;
                    if g.real_water(c) {
                        self.poured += q;
                    } else {
                        self.book(acct, -q);
                    }
                }
                for (q, acct) in rainfed {
                    let held = self.rain_held.get_mut(&acct).map_or(0, |x| *x);
                    let q = q.min(held).max(0);
                    if q > 0 {
                        self.nodes[a as usize].water += q;
                        *self.rain_held.get_mut(&acct).unwrap() -= q;
                    }
                }
            }
            // (a column with every neighbour stored before the pass has them all now)
            if sea.is_none() && !self.cols[&c].is_empty() && (e.n == 0 || g.neighbours(c).into_iter().flatten().all(|d| self.cols.contains_key(&d))) {
                for &a in &self.cols[&c] {
                    self.nodes[a as usize].rim = true;
                }
            }
        }
    }

    /// A body of water whose every column is within the dead band of what generation gives it is forgotten,
    /// moving or not: a river's patch flows on in its open water once it matches it. The difference goes to
    /// each column's account (`Ground::reach`), so the count holds.
    fn forget_matching(&mut self, g: &impl Ground) {
        #[cfg(test)]
        if self.slow_walks {
            return self.forget_matching_ref(g);
        }
        // (by node: a map of 50,000 nodes was a third of a walk of a big body)
        let mut seen = vec![false; self.nodes.len()];
        let mut starts = self.awake.clone();
        starts.append(&mut self.slept);
        let mut gone: Vec<Col> = Vec::new();
        // columns whose ground was changed under generated water (a pit dug in a river's bed): generation
        // cannot describe them, so they stay stored, asleep, once the water around them is forgotten
        let mut keep: Vec<u32> = Vec::new();
        for a in starts {
            // a slept node may have been removed since (its index free or reused)
            let live = self.cols.get(&self.nodes[a as usize].col).is_some_and(|ids| ids.contains(&a));
            if !live || seen[a as usize] || self.nodes[a as usize].water == 0 {
                continue;
            }
            let mut body = vec![a];
            seen[a as usize] = true;
            let (mut k, mut ok, mut open, mut kept) = (0, true, false, Vec::new());
            // the whole body, even once it fails: a part left unseen would pass as a body of its own
            while k < body.len() {
                k += 1;
                // (once it fails only its extent is needed: generation is asked while it may still match)
                if ok {
                    let c = self.nodes[body[k - 1] as usize].col;
                    let (lo, hi) = gen_of(&mut self.gen_at, g, c);
                    let n = &self.nodes[body[k - 1] as usize];
                    let dug = lo < hi && n.floor as i64 * U < lo;
                    let want = if lo < hi && (n.floor as i64 * U == lo || dug) { hi - n.floor as i64 * U } else { 0 };
                    ok &= self.cols[&c].len() == 1 && n.ceil == OPEN && n.kind == crate::fluids::WATER && (n.water - want).abs() < if n.drag > 0 { RIVER_DEAD } else { DEAD };
                    if dug {
                        kept.push(body[k - 1]);
                    }
                    open |= !n.rim;
                }
                let n = &self.nodes[body[k - 1] as usize];
                for l in &n.links {
                    let b = &self.nodes[l.to as usize];
                    if b.water > 0 && b.kind == n.kind && !seen[l.to as usize] {
                        seen[l.to as usize] = true;
                        body.push(l.to);
                    }
                }
            }
            if !ok || !open {
                continue;
            }
            if !self.falls.is_empty() && body.iter().any(|&a| self.falls.get(&river_of(&mut self.river_at, g, self.nodes[a as usize].col).0) == Some(&true)) {
                continue;
            }
            keep.extend(kept);
            for &a in &body {
                let c = self.nodes[a as usize].col;
                gone.push(c);
                // its dry shore too: the banks stored around it, linked or not
                gone.extend(g.neighbours(c).into_iter().flatten());
            }
        }
        self.forget(g, gone);
        for a in keep {
            let n = &mut self.nodes[a as usize];
            n.quiet = u16::MAX;
            // (asleep as it lies, not laid by its tide: `relay` looks at its tile again)
            self.tile_eta.remove(&n.col.tile());
            for l in &mut n.links {
                (l.v, l.out, l.frac, l.fin, l.vin) = (0, 0, 0, 0, 0);
            }
            if n.water != n.sent {
                let c = n.col;
                self.dirty.insert(c, ());
            }
        }
        self.awake.retain(|&a| self.nodes[a as usize].quiet != u16::MAX);
    }

    /// `forget_matching` asking every node of a body, failed or not, with a map of the nodes seen: the reference.
    #[cfg(test)]
    fn forget_matching_ref(&mut self, g: &impl Ground) {
        let mut seen: FxMap<u32, ()> = FxMap::default();
        let mut starts = self.awake.clone();
        starts.append(&mut self.slept);
        let mut gone: Vec<Col> = Vec::new();
        // columns whose ground was changed under generated water (a pit dug in a river's bed): generation
        // cannot describe them, so they stay stored, asleep, once the water around them is forgotten
        let mut keep: Vec<u32> = Vec::new();
        for a in starts {
            // a slept node may have been removed since (its index free or reused)
            let live = self.cols.get(&self.nodes[a as usize].col).is_some_and(|ids| ids.contains(&a));
            if !live || seen.contains_key(&a) || self.nodes[a as usize].water == 0 {
                continue;
            }
            let mut body = vec![a];
            seen.insert(a, ());
            let (mut k, mut ok, mut open, mut kept) = (0, true, false, Vec::new());
            // the whole body, even once it fails: a part left unseen would pass as a body of its own
            while k < body.len() {
                let n = &self.nodes[body[k] as usize];
                k += 1;
                let c = n.col;
                let (lo, hi) = gen_of(&mut self.gen_at, g, c);
                let n = &self.nodes[body[k - 1] as usize];
                let dug = lo < hi && n.floor as i64 * U < lo;
                let want = if lo < hi && (n.floor as i64 * U == lo || dug) { hi - n.floor as i64 * U } else { 0 };
                ok &= self.cols[&c].len() == 1 && n.ceil == OPEN && n.kind == crate::fluids::WATER && (n.water - want).abs() < if n.drag > 0 { RIVER_DEAD } else { DEAD };
                if dug {
                    kept.push(body[k - 1]);
                }
                open |= !n.rim;
                for l in &n.links {
                    let b = &self.nodes[l.to as usize];
                    if b.water > 0 && b.kind == n.kind && !seen.contains_key(&l.to) {
                        seen.insert(l.to, ());
                        body.push(l.to);
                    }
                }
            }
            if !ok || !open {
                continue;
            }
            if !self.falls.is_empty() && body.iter().any(|&a| self.falls.get(&river_of(&mut self.river_at, g, self.nodes[a as usize].col).0) == Some(&true)) {
                continue;
            }
            keep.extend(kept);
            for &a in &body {
                let c = self.nodes[a as usize].col;
                gone.push(c);
                // its dry shore too: the banks stored around it, linked or not
                gone.extend(g.neighbours(c).into_iter().flatten());
            }
        }
        self.forget(g, gone);
        for a in keep {
            let n = &mut self.nodes[a as usize];
            n.quiet = u16::MAX;
            // (asleep as it lies, not laid by its tide: `relay` looks at its tile again)
            self.tile_eta.remove(&n.col.tile());
            for l in &mut n.links {
                (l.v, l.out, l.frac, l.fin, l.vin) = (0, 0, 0, 0, 0);
            }
            if n.water != n.sent {
                let c = n.col;
                self.dirty.insert(c, ());
            }
        }
        self.awake.retain(|&a| self.nodes[a as usize].quiet != u16::MAX);
    }

    /// Columns back to what generation gives (within the dead band) are not stored: the difference goes to
    /// each one's account. A dry one forgotten offers its neighbours too, so a patch's whole dry shore goes.
    fn forget(&mut self, g: &impl Ground, mut todo: Vec<Col>) {
        let mut tried: FxMap<Col, ()> = FxMap::default();
        // (the awake ones taken off the list at the end: the list walked for each was 7 s of a tick as a strike's flood
        // was given back, 2026-12-08)
        let mut up: FxMap<u32, ()> = FxMap::default();
        while let Some(c) = todo.pop() {
            if tried.insert(c, ()).is_some() {
                continue;
            }
            let Some(ids) = self.cols.get(&c) else { continue };
            let [a] = ids[..] else { continue };
            let n = &self.nodes[a as usize];
            let (lo, hi) = g.generated(c);
            let want = if lo < hi && n.floor as i64 * U == lo { hi - lo } else { 0 };
            // (a column generation fills with another fluid is never given back: it would come back full)
            if n.ceil != OPEN || n.kind != crate::fluids::WATER || self.heat.contains_key(&a) || (n.water - want).abs() >= if n.drag > 0 { RIVER_DEAD } else { DEAD } || (want == 0 && lo < hi) || g.gaps(c) != [(n.floor, OPEN)] || !g.generated_other(c).is_empty() {
                continue;
            }
            let w = n.water;
            if n.quiet != u16::MAX {
                up.insert(a, ());
            }
            self.take_out(c, false);
            let rec = self.gen.remove(&c).unwrap_or(0);
            self.gen_total -= rec;
            let acct = acct_at(&mut self.river_at, &mut self.coarse_at, &mut self.gen_at, g, c);
            self.book(acct, w - rec);
            self.dirty.insert(c, ());
            if want == 0 {
                todo.extend(g.neighbours(c).into_iter().flatten().filter(|d| !tried.contains_key(d)));
            }
        }
        if !up.is_empty() {
            self.awake.retain(|a| !up.contains_key(a));
        }
    }

    /// Gives every node of `body` the water that puts all of them at one level, and puts them to sleep: the
    /// level its water reaches, or `sea` (in units) with the difference given to the open sea. A layer's level is its
    /// head (its surface pressed by the layers over it), over the layers under it, less its tide (`Node::eta`): at rest
    /// water stands the tide over the level (0177's formula).
    fn flatten(&mut self, body: &[u32], sea: Option<(i64, u32)>) {
        let w = |n: &Node, l: i64| -> i64 {
            let l = l + n.eta as i64;
            let f = n.floor as i64 * U + n.base + n.press;
            if l <= f {
                0
            } else if n.ceil == OPEN || l <= n.ceil as i64 * U {
                l - f
            } else {
                n.cap() + (l - n.ceil as i64 * U) / K
            }
        };
        let total: i64 = body.iter().map(|&a| self.nodes[a as usize].water).sum();
        // the highest level that does not need more water than there is
        let ns = || body.iter().map(|&a| &self.nodes[a as usize]);
        let mut lo = ns().map(|n| n.floor as i64 * U - n.eta as i64).min().unwrap();
        let mut hi = ns().map(|n| if n.ceil == OPEN { n.floor } else { n.ceil } as i64 * U + n.base + n.press - n.eta as i64).max().unwrap() + total * K + 1;
        if let Some((l, _)) = sea {
            lo = l;
        }
        while sea.is_none() && hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            let need: i64 = body.iter().map(|&a| w(&self.nodes[a as usize], mid)).sum();
            if need <= total { lo = mid } else { hi = mid }
        }
        let mut left = total - body.iter().map(|&a| w(&self.nodes[a as usize], lo)).sum::<i64>();
        if let Some((_, acct)) = sea {
            self.book(acct, left);
            left = 0;
        }
        // the flow into a node pouring over a fall goes on: zeroed every SETTLE_EVERY steps it would throttle the fall
        let feeds: Vec<bool> = body.iter().flat_map(|&a| self.nodes[a as usize].links.iter().map(|l| pours(&self.nodes, &self.nodes[l.to as usize]))).collect();
        let mut feeds = feeds.into_iter();
        let mut keep: Vec<u32> = Vec::new();
        for &a in body {
            let n = &mut self.nodes[a as usize];
            let (now, up) = (w(n, lo), w(n, lo + 1));
            let extra = (up - now).min(left);
            left -= extra;
            n.water = now + extra;
            (n.quiet, n.laid) = (u16::MAX, n.eta);
            for l in &mut n.links {
                // (its speed only: what it moved this step is the step's, and the body's water is laid again)
                let v = if feeds.next() == Some(true) { l.v } else { 0 };
                (l.v, l.out, l.frac, l.fin, l.vin) = (v, 0, 0, 0, 0);
                if v > 0 && keep.last() != Some(&a) {
                    keep.push(a);
                }
            }
            if n.water != n.sent {
                let c = n.col;
                self.dirty.insert(c, ());
            }
        }
        debug_assert_eq!(left, 0);
        // a node that keeps its speed into a fall is moving: awake, so it never sleeps with a speed the fall outlived
        keep.into_iter().for_each(|a| self.wake(a));
    }
}

/// The fluid a column that is not stored holds at `layer` (`Liquids::kind_at`), from its generated water
/// (`Ground::generated`) and its other generated fluids (`Ground::generated_other`).
pub fn generated_kind(layer: f64, (lo, hi): (i64, i64), other: &[(i64, i64, i64, u8)]) -> Option<u8> {
    let u = layer * U as f64;
    if lo < hi && (lo as f64..hi as f64).contains(&u) {
        return Some(crate::fluids::WATER);
    }
    other.iter().find(|w| (w.0 as f64..w.1 as f64).contains(&u)).map(|w| w.3)
}

/// A box world for tests and the prototype: nx x ny columns of nz layers, walls around it, open above.
pub mod test_ground {
    use super::*;

    /// nx x ny columns of nz layers, walls around it, open above.
    pub struct Box3 {
        pub nx: i32,
        pub ny: i32,
        pub nz: i32,
        pub solid: Vec<bool>,
        /// The sea level and the floors it was generated over (the terrain before any edit).
        pub sea: Option<(i64, Vec<i32>)>,
        /// `Ground::moment`: a test that moves the tide moves this with it.
        pub epoch: i64,
        /// `Ground::tide`, units, by column (x + y nx; empty: none): generation's sea stands this over its level.
        pub tide: Vec<i64>,
        /// `Ground::g`, every column's.
        pub g: f64,
        /// `Ground::real_water`, every column's (false: the old rule, a displaced block's water booked to the sea).
        pub real: bool,
        /// `Ground::heat`, everywhere, C.
        pub heat: f32,
        /// `Ground::air` (C, Pa), everywhere; with a `lapse` at layer 0, falling by it (K a layer) with the height.
        pub air: (f64, f64),
        pub lapse: f64,
        /// `Ground::humidity`, everywhere (None: not followed).
        pub humid: Option<f64>,
        /// The cells generation made solid in its water (`Ground::grown`), solid too.
        pub grown: Vec<(i32, i32, i32)>,
        /// The cells holding ice (`Ground::ice`), solid too.
        pub ice: Vec<(i32, i32, i32)>,
        /// How often generation was asked a column's water (`Ground::generated`, `still`): what a test bounds.
        pub asked: std::cell::Cell<usize>,
        /// How often a column's air runs were asked (`Ground::gaps`): what a test bounds.
        pub gaps_asked: std::cell::Cell<usize>,
        /// The sunlight on every cell's top (`Ground::sun`), W/m2.
        pub sun: f64,
    }

    impl Box3 {
        pub fn new(nx: i32, ny: i32, nz: i32) -> Box3 {
            Box3 { nx, ny, nz, solid: vec![false; (nx * ny * nz) as usize], sea: None, epoch: 0, tide: Vec::new(), g: EARTH_G, real: false, heat: AMBIENT, air: (AMBIENT as f64, phases::ATM), lapse: 0.0, humid: None, grown: Vec::new(), ice: Vec::new(), asked: Default::default(), gaps_asked: Default::default(), sun: 0.0 }
        }
        /// Generation fills every column to `level` units over the terrain as it is now.
        pub fn with_sea(&mut self, level: i64) {
            let floors = (0..self.ny).flat_map(|y| (0..self.nx).map(move |x| (x, y))).map(|(x, y)| self.gaps(col(x, y)).last().unwrap().0).collect();
            self.sea = Some((level, floors));
        }
        pub fn set(&mut self, x: i32, y: i32, z: i32, s: bool) {
            let i = (x + y * self.nx + z * self.nx * self.ny) as usize;
            self.solid[i] = s;
        }
        pub fn fill(&mut self, x: std::ops::Range<i32>, y: std::ops::Range<i32>, z: std::ops::Range<i32>, s: bool) {
            for a in x {
                for b in y.clone() {
                    for c in z.clone() {
                        self.set(a, b, c, s);
                    }
                }
            }
        }
        fn is_solid(&self, x: i32, y: i32, z: i32) -> bool {
            z < 0 || (z < self.nz && self.solid[(x + y * self.nx + z * self.nx * self.ny) as usize])
        }
    }

    impl Ground for Box3 {
        fn g(&self, _body: u16) -> f64 {
            self.g
        }
        fn real_water(&self, _c: Col) -> bool {
            self.real
        }
        fn heat(&self, _c: Col, _z: f64) -> f32 {
            self.heat
        }
        fn air(&self, _c: Col, z: f64) -> (f64, f64) {
            if self.lapse != 0.0 {
                let (t, t0) = (self.air.0 - self.lapse * z, self.air.0 + 273.15);
                return (t, self.air.1 * ((t + 273.15) / t0).powf(self.g * 0.02896 / (8.314 * self.lapse)));
            }
            self.air
        }
        fn humidity(&self, _c: Col, _z: f64) -> Option<f64> {
            self.humid
        }
        fn grown(&self, c: Col) -> Vec<i32> {
            self.grown.iter().filter(|g| (g.0, g.1) == (c.i(), c.j())).map(|g| g.2).collect()
        }
        fn ice(&self, c: Col, z: i32) -> bool {
            self.ice.contains(&(c.i(), c.j(), z))
        }
        fn sun(&self, _c: Col, _z: i32) -> f64 {
            self.sun
        }
        fn gaps(&self, c: Col) -> Vec<(i32, i32)> {
            self.gaps_asked.set(self.gaps_asked.get() + 1);
            let (x, y) = (c.i(), c.j());
            let mut out = Vec::new();
            let mut start = None;
            for z in 0..=self.nz {
                match (self.is_solid(x, y, z), start) {
                    (false, None) => start = Some(z),
                    (true, Some(s)) => {
                        out.push((s, z));
                        start = None;
                    }
                    _ => {}
                }
            }
            out.push((start.unwrap(), OPEN));
            out
        }
        fn generated(&self, c: Col) -> (i64, i64) {
            self.asked.set(self.asked.get() + 1);
            match &self.sea {
                Some((s, floors)) => (floors[(c.i() + c.j() * self.nx) as usize] as i64 * U, *s + self.tide(c)),
                None => (0, 0),
            }
        }
        fn still(&self, c: Col) -> Still {
            self.asked.set(self.asked.get() + 1);
            match &self.sea {
                Some((_, floors)) => Still { lo: floors[(c.i() + c.j() * self.nx) as usize] as i64 * U, land: None },
                None => Still::default(),
            }
        }
        fn at_tide(&self, c: Col, s: Still) -> (i64, i64) {
            match &self.sea {
                Some((sea, _)) => (s.lo, *sea + self.tide(c)),
                None => (0, 0),
            }
        }
        fn moment(&self) -> i64 {
            self.epoch
        }
        fn tide(&self, c: Col) -> i64 {
            self.tide.get((c.i() + c.j() * self.nx) as usize).copied().unwrap_or(0)
        }
        fn tile_tide(&self, t: Col) -> Option<i64> {
            let mut all = (0..TILE * TILE).map(|k| (t.i() * TILE + k % TILE, t.j() * TILE + k / TILE)).filter(|&(x, y)| x < self.nx && y < self.ny).map(|(x, y)| self.tide(col(x, y)));
            let first = all.next()?;
            all.all(|x| x == first).then_some(first)
        }
        fn neighbours(&self, c: Col) -> [Option<Col>; 4] {
            let (x, y) = (c.i(), c.j());
            [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
                .map(|(a, b)| ((0..self.nx).contains(&a) && (0..self.ny).contains(&b)).then(|| Col::new(0, 0, a, b)))
        }
    }

    pub fn col(x: i32, y: i32) -> Col {
        Col::new(0, 0, x, y)
    }

    /// Every column of the box stored.
    /// Whether column (x, 0)'s top gap holds any water.
    pub fn wet(w: &Liquids, x: i32) -> bool {
        w.column(col(x, 0)).unwrap().last().unwrap().water > 0
    }
    pub fn stored(g: &Box3) -> Liquids {
        let mut w = Liquids::default();
        for y in 0..g.ny {
            for x in 0..g.nx {
                w.materialize(g, col(x, y));
            }
        }
        w
    }

    /// A river in a straight channel along +x (`prototypes/river-reach`): banks at y < 2 and y >= 2 + W, a bed
    /// falling `slope` blocks a column in whole-block steps under a smooth surface `depth` over it, a drop of
    /// `fall` blocks at x = nx * 3 / 4 (a waterfall: the reach below is account 1), and a flow that grows from
    /// `Q0` units a second at x = 0 to twice that at the far end. `edits` are solid (true) or air cells.
    pub struct Channel {
        pub nx: i32,
        pub slope: f64,
        pub depth: f64,
        pub fall: f64,
        pub edits: FxMap<(i32, i32, i32), bool>,
    }
    pub const W: i32 = 6;
    pub const B0: f64 = 40.0;
    pub const Q0: f64 = 4.0 * U as f64;

    impl Channel {
        pub fn new(nx: i32, slope: f64, depth: f64, fall: f64) -> Channel {
            Channel { nx, slope, depth, fall, edits: FxMap::default() }
        }
        fn xf(&self) -> i32 {
            self.nx * 3 / 4
        }
        pub fn bed(&self, x: i32) -> f64 {
            B0 - self.slope * x as f64 - if x >= self.xf() { self.fall } else { 0.0 }
        }
        pub fn gen_floor(&self, x: i32, y: i32) -> i32 {
            if (2..2 + W).contains(&y) { self.bed(x).floor() as i32 } else { (B0 + 6.0) as i32 }
        }
        /// The generated level, units: smooth, as a river's is.
        pub fn level(&self, x: i32) -> i64 {
            ((self.bed(x) + self.depth) * U as f64) as i64
        }
        fn solid(&self, x: i32, y: i32, z: i32) -> bool {
            self.edits.get(&(x, y, z)).copied().unwrap_or(z < self.gen_floor(x, y))
        }
        /// Cells x, y, z0..z1 made solid (or air), the water told.
        pub fn set(&mut self, w: &mut Liquids, x: i32, y: i32, z: std::ops::Range<i32>, solid: bool) {
            for z in z {
                self.edits.insert((x, y, z), solid);
            }
            w.regap(self, col(x, y));
        }
    }

    impl Ground for Channel {
        fn gaps(&self, c: Col) -> Vec<(i32, i32)> {
            let (x, y) = (c.i(), c.j());
            let top = (B0 + 12.0) as i32;
            let mut out = Vec::new();
            let mut start = None;
            for z in 0..top {
                match (self.solid(x, y, z), start) {
                    (false, None) => start = Some(z),
                    (true, Some(s)) => {
                        out.push((s, z));
                        start = None;
                    }
                    _ => {}
                }
            }
            out.push((start.unwrap_or(top), OPEN));
            out
        }
        fn generated(&self, c: Col) -> (i64, i64) {
            let (x, y) = (c.i(), c.j());
            let lo = self.gen_floor(x, y) as i64 * U;
            let hi = self.level(x);
            if (2..2 + W).contains(&y) && lo < hi { (lo, hi) } else { (0, 0) }
        }
        fn neighbours(&self, c: Col) -> [Option<Col>; 4] {
            let (x, y) = (c.i(), c.j());
            [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)].map(|(a, b)| ((0..self.nx).contains(&a) && (0..W + 4).contains(&b)).then(|| Col::new(0, 0, a, b)))
        }
        fn reach(&self, c: Col) -> u32 {
            (c.i() >= self.xf()) as u32
        }
        fn down(&self, acct: u32) -> (u32, f64) {
            if acct == 0 { (1, 10.0) } else { (SEA, 5.0) }
        }
        fn base(&self, _acct: u32) -> f64 {
            Q0
        }
        fn river(&self, c: Col) -> Option<(f64, f64, f64)> {
            let (lo, hi) = self.generated(c);
            let q = Q0 / 60.0 * (1.0 + c.i() as f64 / self.nx as f64);
            (lo < hi).then(|| (q / W as f64, self.slope * U as f64, Q0 / 60.0 / self.nx as f64 / W as f64))
        }
    }

    /// The largest |live - generated| over the stored river columns, in blocks.
    pub fn off(g: &Channel, w: &Liquids) -> f64 {
        let mut worst = 0i64;
        for (c, gaps) in w.all() {
            let (lo, hi) = g.generated(c);
            if lo < hi && gaps.len() == 1 && gaps[0].0 as i64 * U == lo {
                worst = worst.max((lo + gaps[0].2 - hi).abs());
            }
        }
        worst as f64 / U as f64
    }

    /// The water top of the open gap of column (x, y), in blocks.
    pub fn level(w: &Liquids, x: i32, y: i32) -> f64 {
        w.column(col(x, y)).unwrap().last().unwrap().surface() as f64 / U as f64
    }
}

#[cfg(test)]
mod tests {
    use super::test_ground::*;
    use super::*;

    #[test]
    fn col_packs_and_unpacks() {
        let c = Col::new(1, 5, 12287, 3);
        assert_eq!((c.body(), c.face(), c.i(), c.j()), (1, 5, 12287, 3));
    }

    #[test]
    fn still_water_stays_still_and_sleeps() {
        let mut g = Box3::new(8, 8, 8);
        g.fill(0..8, 0..8, 0..2, true);
        let mut w = stored(&g);
        for y in 0..8 {
            for x in 0..8 {
                w.pour(&g, col(x, y), 2, 3 * U);
            }
        }
        let t = w.total();
        for _ in 0..200 {
            w.step(&g);
        }
        assert_eq!(w.total(), t);
        assert_eq!(w.awake(), 0, "level water falls asleep");
        assert!((0..8).all(|x| level(&w, x, 3) == 5.0));
    }

    /// A lake of 4,900 columns a bucket is poured into is laid flat and sleeps within 15 s (9 measured): capped at 2,000 nodes
    /// (2026-12-06) it took 27 s, and a breached lake moved no differently.
    #[test]
    fn a_splash_in_a_big_lake_sleeps() {
        let mut g = Box3::new(70, 70, 8);
        g.fill(0..70, 0..70, 0..1, true);
        let mut w = stored(&g);
        for y in 0..70 {
            for x in 0..70 {
                w.pour(&g, col(x, y), 1, 3 * U);
            }
        }
        w.pour(&g, col(35, 35), 1, U);
        let t = w.total();
        let asleep = (1..=60 * 15).find(|_| {
            w.step(&g);
            w.awake() == 0
        });
        assert_eq!(w.total(), t);
        assert!(asleep.is_some(), "{} nodes still awake after 15 s", w.awake());
    }

    /// A dam breaks in a 120 m channel: 4 m of water rushes onto a dry floor. Ritter's solution gives a front
    /// at 2 sqrt(g h) = 12.5 m/s; a grid model is slower at the very tip. Then it all settles level and asleep
    /// within 150 s (a real one sloshes for a minute or two).
    #[test]
    fn a_dam_break_runs_at_real_speed_and_settles() {
        let mut g = Box3::new(120, 1, 8);
        g.fill(0..120, 0..1, 0..1, true);
        let mut w = stored(&g);
        for x in 0..40 {
            w.pour(&g, col(x, 0), 1, 4 * U);
        }
        let t = w.total();
        let front = |w: &Liquids| (0..120).rev().find(|&x| w.column(col(x, 0)).unwrap().last().unwrap().water >= U / 16).unwrap();
        for _ in 0..60 {
            w.step(&g);
        }
        // metres the front ran in one second
        let ran = (front(&w) - 39) as f64 * crate::world::BLOCK;
        assert!((6.0..14.0).contains(&ran), "the front ran {ran} m in 1 s");
        // the bore runs to the far wall, comes back and dies down
        for _ in 0..60 * 150 {
            w.step(&g);
        }
        assert_eq!(w.total(), t, "not a unit appears or vanishes");
        assert_eq!(w.awake(), 0, "settles and sleeps");
        let (lo, hi) = (0..120).map(|x| level(&w, x, 0)).fold((f64::MAX, f64::MIN), |(a, b), l| (a.min(l), b.max(l)));
        assert!(hi - lo < 0.02, "levels {lo}..{hi}");
    }

    /// The water's budget (ADR 0468): the dam break with tiles 0 and 1 (columns 0..32) in a player's reach and at most
    /// 40 nodes stepped. The front stops at the edge of reach, no step steps more than the cap, not a unit is lost, and
    /// when the reach widens the parked water runs on and settles as without the budget.
    #[test]
    fn water_out_of_reach_waits_and_the_cap_holds() {
        let mut g = Box3::new(120, 1, 8);
        g.fill(0..120, 0..1, 0..1, true);
        let mut w = stored(&g);
        for x in 0..40 {
            w.pour(&g, col(x, 0), 1, 4 * U);
        }
        let t = w.total();
        let wet = |w: &Liquids, x: i32| w.column(col(x, 0)).unwrap().last().unwrap().water > 0;
        for _ in 0..600 {
            w.budget(|t| (t.i() < 2).then_some(t.i() as u32), 40);
            assert!(w.awake() <= 40, "{} awake past the cap", w.awake());
            w.step(&g);
        }
        assert_eq!(w.total(), t, "not a unit appears or vanishes");
        assert!(!wet(&w, 50), "the front ran on out of reach");
        assert!(w.parked().0 > 0, "water out of reach is parked");
        for _ in 0..60 * 150 {
            w.budget(|t| Some(t.i() as u32), usize::MAX);
            w.step(&g);
        }
        assert_eq!(w.total(), t, "not a unit appears or vanishes");
        assert_eq!((w.awake(), w.parked().0), (0, 0), "woken in reach, settles and sleeps");
        let (lo, hi) = (0..120).map(|x| level(&w, x, 0)).fold((f64::MAX, f64::MIN), |(a, b), l| (a.min(l), b.max(l)));
        assert!(hi - lo < 0.02, "levels {lo}..{hi}");
    }

    /// A tile parked out of reach wakes when a player comes near even while a flood holds the cap full (review of
    /// ADR 0468): the flood's farthest nodes wait instead. Tile 0's pool, walled off from a dam break at x 41..120, a
    /// cap of 10.
    #[test]
    fn parked_water_wakes_in_reach_while_the_cap_is_full() {
        let mut g = Box3::new(120, 1, 8);
        g.fill(0..120, 0..1, 0..1, true);
        g.fill(40..41, 0..1, 0..8, true);
        let mut w = stored(&g);
        for x in 0..16 {
            w.pour(&g, col(x, 0), 1, 4 * U);
        }
        for x in 41..80 {
            w.pour(&g, col(x, 0), 1, 4 * U);
        }
        // the player by the flood: tile 0 out of reach, parked
        for _ in 0..120 {
            w.budget(|t| (t.i() >= 2).then_some(10 - t.i() as u32), 10);
            w.step(&g);
        }
        assert!(w.parked().0 > 0 && !wet(&w, 16), "tile 0 parked, still");
        // the player by tile 0: it wakes and runs out, though the flood holds the cap
        for _ in 0..240 {
            w.budget(|t| Some(t.i() as u32), 10);
            assert!(w.awake() <= 10);
            w.step(&g);
        }
        assert!(wet(&w, 16), "tile 0's pool never woke");
    }

    /// The columns stored or taken out while no edge column looks (`edge_dirty`) stay a bounded list (review of the
    /// edges' views): a calm world that is dug and loaded for hours never keeps every change for the first look.
    #[test]
    fn the_edges_changed_list_stays_bounded_while_no_edge_looks() {
        let mut g = Box3::new(40, 4, 8);
        g.fill(0..40, 0..4, 0..1, true);
        let mut w = Liquids::default();
        for y in 0..4 {
            for x in 0..20 {
                w.materialize(&g, col(x, y));
            }
        }
        w.pour(&g, col(19, 1), 1, 2 * U);
        w.step(&g);
        assert!(!w.edges.is_empty(), "an edge column looked");
        let gaps = w.col_water(col(5, 2));
        for _ in 0..20_000 {
            w.set_column(&gaps);
        }
        assert!(w.edge_dirty.len() <= EDGE_DIRTY_MAX, "{} columns kept", w.edge_dirty.len());
    }

    /// Water parked mid-flow and then saved runs on after a load as it does in the running world (review of ADR
    /// 0468): the load parks what would still move, so a player coming near wakes it.
    #[test]
    fn parked_water_runs_on_after_a_load() {
        let mut g = Box3::new(120, 1, 8);
        g.fill(0..120, 0..1, 0..1, true);
        let mut w = stored(&g);
        for x in 0..40 {
            w.pour(&g, col(x, 0), 1, 4 * U);
        }
        for _ in 0..60 * 60 {
            w.budget(|t| (t.i() < 2).then_some(t.i() as u32), usize::MAX);
            w.step(&g);
        }
        assert!(w.parked().0 > 0, "water out of reach is parked");
        let mut back = Liquids::default();
        back.steps = w.steps;
        back.restore(&g, &w.all());
        assert_eq!(back.all(), w.all(), "the load holds the same water");
        for _ in 0..600 {
            for x in [&mut w, &mut back] {
                x.budget(|t| Some(t.i() as u32), usize::MAX);
                x.step(&g);
            }
        }
        assert_eq!(back.all(), w.all(), "the loaded water runs on as the running one");
    }

    /// What the cap buys (ignored; `cargo test --profile play -p engine --lib water_budget_cost -- --ignored --nocapture`):
    /// a flood of 300 x 300 columns, all awake, stepped whole and under a cap of 20,000 nodes, the worst step of each.
    #[test]
    #[ignore]
    fn water_budget_cost() {
        let run = |cap: usize| {
            let mut g = Box3::new(300, 300, 8);
            g.fill(0..300, 0..300, 0..1, true);
            let mut w = stored(&g);
            for x in 0..150 {
                for y in 0..300 {
                    w.pour(&g, col(x, y), 1, 4 * U);
                }
            }
            let t = w.total();
            let mut ms = Vec::new();
            for _ in 0..60 {
                let t0 = std::time::Instant::now();
                w.budget(|t| Some(t.i() as u32), cap);
                let n = w.awake();
                w.step(&g);
                ms.push((t0.elapsed().as_secs_f64() * 1000.0, n));
            }
            assert_eq!(w.total(), t);
            ms
        };
        let (a, b) = (run(usize::MAX), run(20_000));
        eprintln!("steps (ms, awake) whole {:?}\ncapped at 20,000 {:?}", &a[..12], &b[..12]);
    }

    /// The water's whole state after a flood over steps, a lava flow beside it and a cap, as one hash: a speed-up of the
    /// step must print the same as the code before it (cargo test -p engine --profile play --lib water_state_hash --
    /// --ignored --nocapture).
    #[test]
    #[ignore]
    fn water_state_hash() {
        use std::hash::{Hash, Hasher};
        let mut g = Box3::new(160, 100, 8);
        g.fill(0..160, 0..100, 0..1, true);
        g.fill(60..100, 20..80, 1..3, true);
        g.fill(120..121, 0..100, 1..2, true);
        let mut w = stored(&g);
        for x in 0..50 {
            for y in 0..100 {
                w.pour(&g, col(x, y), 1, 3 * U);
            }
        }
        for x in 130..140 {
            for y in 40..60 {
                assert!(w.pour_kind(&g, col(x, y), 1, 2 * U, LAVA));
            }
        }
        // (WATER_PAR=0: the flows on the caller's thread, which must print the same)
        if std::env::var("WATER_PAR").is_ok_and(|v| v == "0") {
            w.par = Some(false);
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let t0 = std::time::Instant::now();
        for s in 0..900 {
            w.budget(|t| Some(t.i() as u32), if s < 450 { usize::MAX } else { 6_000 });
            w.step(&g);
            if s % 150 == 0 {
                (w.awake(), w.parked()).hash(&mut h);
            }
        }
        println!("900 steps {:.0} ms", t0.elapsed().as_secs_f64() * 1e3);
        w.all().hash(&mut h);
        for (c, f, t) in w.heats() {
            (c, f, format!("{t:?}")).hash(&mut h);
        }
        (w.total(), w.counted_of(LAVA), w.awake(), w.parked()).hash(&mut h);
        println!("water_state_hash: {:016x}", h.finish());
    }

    /// Water by its body's pull (`Ground::g`): the same dam break under Terra's 19.62 and Callisto's 1.85 m/s^2
    /// runs its front 10 m out in times whose ratio is the root of the pulls' (3.26), as Ritter's 2 sqrt(g h)
    /// (3.45 measured). Further out the fixed friction a step costs the slower front more: 3.97 at 20 m.
    #[test]
    fn a_dam_break_runs_slower_under_a_weaker_pull() {
        let reach = |pull: f64| {
            let mut g = Box3::new(120, 1, 8);
            g.g = pull;
            g.fill(0..120, 0..1, 0..1, true);
            let mut w = stored(&g);
            for x in 0..40 {
                w.pour(&g, col(x, 0), 1, 4 * U);
            }
            (1..).find(|_| {
                w.step(&g);
                w.column(col(49, 0)).unwrap().last().unwrap().water >= U / 16
            })
            .unwrap() as f64
        };
        let (fast, slow) = (reach(19.62), reach(1.85));
        let want = (19.62f64 / 1.85).sqrt();
        assert!((slow / fast / want - 1.0).abs() < 0.15, "10 m in {fast} steps under 19.62, {slow} under 1.85: {} (Ritter {want})", slow / fast);
    }

    /// Two shafts joined by a closed tunnel at the bottom: water poured into one rises in the other to the
    /// same height (the tunnel passes the pressure on).
    #[test]
    fn a_u_tube_evens_out() {
        let mut g = Box3::new(12, 1, 24);
        g.fill(0..12, 0..1, 0..24, true);
        g.fill(0..1, 0..1, 1..24, false); // left shaft
        g.fill(11..12, 0..1, 1..24, false); // right shaft
        g.fill(0..12, 0..1, 1..3, false); // the tunnel, two blocks high, under 21 blocks of rock
        let mut w = stored(&g);
        w.pour(&g, col(0, 0), 1, 40 * U);
        let t = w.total();
        for _ in 0..60 * 120 {
            w.step(&g);
        }
        assert_eq!(w.total(), t);
        let (l, r) = (level(&w, 0, 0), level(&w, 11, 0));
        assert!((l - r).abs() < 0.25, "left {l} right {r}");
        assert!(l > 3.5, "the water stands in the shafts, {l}");
    }

    /// A pool full to a dry sill 10 blocks over the floor below, `ny` wide, fed 14 units a step (0.2 m3/s) at its far
    /// end: the stored world, the units fed and the units that went over the sill, after `seconds`, and the most
    /// nodes awake over its last 10 s (`prototypes/fall-band`).
    fn fed_sill(ny: i32, seconds: u64) -> (Liquids, i64, i64, usize) {
        let mut g = Box3::new(48, ny, 16);
        g.fill(0..36, 0..ny, 0..10, true); // the pool's floor
        g.fill(36..37, 0..ny, 0..11, true); // the sill
        g.fill(37..48, 0..ny, 0..1, true); // the floor below
        let mut w = stored(&g);
        for y in 0..ny {
            for x in 0..36 {
                w.pour(&g, col(x, y), 10, U);
            }
        }
        let below = |w: &Liquids| (37..48).flat_map(|x| (0..ny).map(move |y| (x, y))).map(|(x, y)| w.column(col(x, y)).unwrap().map(|n| n.water).sum::<i64>()).sum::<i64>();
        let (mut fed, mut most) = (0, 0);
        for s in 0..60 * seconds {
            w.pour(&g, col(0, (s % ny as u64) as i32), 10, 14);
            fed += 14;
            w.step(&g);
            if s >= 60 * (seconds - 10) {
                most = most.max(w.awake());
            }
        }
        let over = below(&w);
        (w, fed, over, most)
    }

    /// A pool fed slowly up to its dry sill spills over it. `settle` lays such a pool flat and asleep every 15 steps;
    /// before its shore was woken (`flatten`), the pour woke only the inlet and the pool rose for ever beside the
    /// sill, nothing going over (fall-band: 3.7 m in an hour at 0.2 m3/s).
    #[test]
    fn a_slowly_fed_pool_spills_over_its_dry_sill() {
        let (w, fed, over, _) = fed_sill(6, 300);
        assert!(over > fed / 2, "{over} of {fed} units went over the sill");
        assert!(level(&w, 18, 3) < 11.2, "the pool stands {} over its sill's 11", level(&w, 18, 3));
    }

    /// A lake fed slowly above a running fall sleeps but for its sill and inlet: `settle` does not follow the fall's
    /// links (floors more than FALL_CUT apart), which no longer keep the whole lake awake (fall-band: 1,236 nodes awake
    /// to 38).
    #[test]
    fn a_slowly_fed_lake_sleeps_beside_its_running_fall() {
        let (_, fed, over, most) = fed_sill(16, 300);
        assert!(over > fed / 2, "{over} of {fed} units went over the sill");
        assert!(most < 36 * 16 / 5, "{most} of the lake's {} nodes awake", 36 * 16);
    }

    /// Water over a ledge falls to the floor below and none stays on the ledge but a film.
    #[test]
    fn water_runs_off_a_ledge() {
        let mut g = Box3::new(20, 1, 12);
        g.fill(0..20, 0..1, 0..1, true);
        g.fill(0..6, 0..1, 1..8, true); // a ledge 7 blocks up
        let mut w = stored(&g);
        for x in 0..6 {
            w.pour(&g, col(x, 0), 8, 2 * U);
        }
        let t = w.total();
        for _ in 0..60 * 30 {
            w.step(&g);
        }
        assert_eq!(w.total(), t);
        let up: i64 = (0..6).map(|x| w.column(col(x, 0)).unwrap().last().unwrap().water).sum();
        assert!(up <= 6 * 2 * MIN, "{up} units left on the ledge: more than a film");
    }

    /// Blocks set into the sea, one on another up out of it, push their water up; it runs off the top at once and
    /// no film stays on it (bugs/2026-11-30_18-37-16 "this water should instantly drop back down"; 18-32-47: blocks
    /// placed fast in the water left sheets standing on them).
    #[test]
    fn water_pushed_up_onto_a_block_runs_off_it() {
        // the report's: the sea 7/8 of a block over its floor, a pillar two blocks high (one tall, five too)
        for (high, wait, pull) in [(2, 3, EARTH_G), (2, 0, EARTH_G), (2, 40, EARTH_G), (1, 3, EARTH_G), (5, 3, EARTH_G), (2, 4, 4.9), (2, 4, 2.0), (2, 4, 19.6)] {
            let mut g = Box3::new(12, 12, 10);
            (g.g, g.real) = (pull, true);
            g.fill(0..12, 0..12, 0..2, true);
            g.with_sea(2 * U + 7 * U / 8);
            let mut w = Liquids::default();
            for z in 2..2 + high {
                g.set(5, 5, z, true);
                w.regap(&g, col(5, 5));
                for _ in 0..wait {
                    w.step(&g);
                }
            }
            // a second under Earth's pull, longer under a weaker one (a fall's speed goes as its root)
            for _ in 0..(60.0 * (EARTH_G / pull).sqrt()).ceil() as usize {
                w.step(&g);
            }
            let top: Vec<_> = w.column(col(5, 5)).unwrap().map(|n| (n.floor, n.water)).collect();
            assert_eq!(top, vec![(2 + high, 0)], "a pillar {high} high, {wait} steps between blocks, g {pull}: its top is dry");
            for _ in 0..180 {
                w.step(&g);
            }
            assert_eq!(w.awake(), 0, "and the water sleeps");
        }
    }

    /// A drop of water on a wide floor spreads into a puddle and stops: it does not crawl on as a film.
    #[test]
    fn a_puddle_stops_spreading() {
        let mut g = Box3::new(64, 64, 4);
        g.fill(0..64, 0..64, 0..1, true);
        let mut w = stored(&g);
        w.pour(&g, col(32, 32), 1, 8 * U);
        for _ in 0..60 * 30 {
            w.step(&g);
        }
        assert_eq!(w.total(), 8 * U);
        assert_eq!(w.awake(), 0);
        let wet = (0..64).flat_map(|y| (0..64).map(move |x| (x, y))).filter(|&(x, y)| w.column(col(x, y)).unwrap().last().unwrap().water > 0).count();
        assert!((8..=(8 * U / MIN) as usize).contains(&wet), "{wet} wet columns");
        assert!(wet < 64 * 64 / 2, "{wet} wet columns: the puddle crawled over the floor");
    }

    /// A block of water poured on a flat floor stays a puddle round where it fell: no column over 2 blocks off is wet.
    /// More water reaches farther, but stops too.
    #[test]
    fn a_block_of_water_spreads_only_a_few_blocks() {
        for (blocks, reach) in [(1, 2), (10, 8), (30, 14)] {
            let mut g = Box3::new(64, 64, 40);
            g.fill(0..64, 0..64, 0..1, true);
            let mut w = stored(&g);
            w.pour(&g, col(32, 32), 1, blocks * U);
            for _ in 0..60 * 30 {
                w.step(&g);
            }
            assert_eq!((w.total(), w.awake()), (blocks * U, 0));
            let far = (0..64 * 64).filter(|k| w.column(col(k % 64, k / 64)).unwrap().any(|n| n.water > 0)).map(|k| (k % 64 - 32).abs() + (k / 64 - 32).abs()).max();
            assert!(far <= Some(reach), "{blocks} blocks poured reach {far:?} off");
        }
    }

    /// Water poured on a stair of wide steps runs all the way down (the developer, 2026-12-07: what stayed on the steps,
    /// block by block, was "not even connected anymore"): no step keeps more than a film, the pool below has the rest.
    #[test]
    fn steps_drain_into_the_pool_below() {
        for wide in [1, 2, 3, 4] {
            let mut g = Box3::new(4 * wide + 8, 7, 12);
            g.fill(0..4 * wide + 8, 0..7, 0..1, true);
            for k in 0..4 {
                g.fill(0..(4 - k) * wide, 0..7, 1 + k..2 + k, true);
            }
            let mut w = stored(&g);
            w.pour(&g, col(0, 3), 5, 8 * U);
            for _ in 0..60 * 60 {
                w.step(&g);
            }
            // (a film of a few units, its column forgotten as dry, is booked to its account)
            let booked = w.sea_extra + w.reach_extra.values().sum::<i64>();
            assert_eq!((w.total() + booked, w.awake()), (8 * U, 0), "steps {wide} wide");
            let most = (0..4 * wide).flat_map(|x| (0..7).map(move |y| (x, y))).map(|(x, y)| (w.column(col(x, y)).unwrap().last().unwrap().water, x, y)).max().unwrap();
            assert!(most.0 < MIN, "steps {wide} wide keep {most:?}");
        }
    }

    /// Thin water at a step's edge goes over it, never back over the dry step behind it.
    #[test]
    fn thin_water_runs_to_the_drop_and_not_from_it() {
        let mut g = Box3::new(12, 7, 6);
        g.fill(0..12, 0..7, 0..1, true);
        g.fill(0..8, 0..7, 1..2, true);
        let mut w = stored(&g);
        w.pour(&g, col(7, 3), 2, SPREAD - 1);
        for k in 0..300 {
            w.step(&g);
            for (x, y) in (0..7).flat_map(|x| (0..7).map(move |y| (x, y))) {
                assert_eq!(w.column(col(x, y)).unwrap().last().unwrap().water, 0, "step {k}: at {x},{y}");
            }
        }
        assert!(w.column(col(7, 3)).unwrap().last().unwrap().water < MIN);
    }

    /// A block placed in water pushes it aside (the developer, 2026-12-07: "displace water to the side when i place a
    /// block inside it not on top"): at once its four neighbours hold it, evenly, and what lay over the block stays; on
    /// its top nothing is added. In a shaft a block wide there is no side: it rises.
    #[test]
    fn a_block_placed_in_water_pushes_it_to_the_sides() {
        for real in [false, true] {
            for (z, over) in [(3, U / 2), (4, 0)] {
                let mut g = Box3::new(6, 6, 10);
                g.real = real;
                g.fill(0..6, 0..6, 0..3, true);
                let mut w = stored(&g);
                for k in 0..36 {
                    w.pour(&g, col(k % 6, k / 6), 3, U + U / 2);
                }
                let t = w.total();
                g.set(2, 2, z, true);
                w.regap(&g, col(2, 2));
                assert_eq!(w.total(), t);
                let top = w.column(col(2, 2)).unwrap().last().unwrap();
                assert_eq!((top.floor, top.water), (z + 1, over), "layer {z}: nothing lifted onto the block");
                let share = if z == 3 { U } else { U / 2 } / 4;
                for (x, y) in [(1, 2), (3, 2), (2, 1), (2, 3)] {
                    assert_eq!(w.column(col(x, y)).unwrap().last().unwrap().water, U + U / 2 + share, "layer {z}: beside it at {x},{y}");
                }
            }
        }
        let mut g = Box3::new(3, 3, 8);
        g.fill(0..3, 0..3, 0..6, true);
        g.fill(1..2, 1..2, 1..6, false);
        let mut w = stored(&g);
        w.pour(&g, col(1, 1), 1, 2 * U);
        g.set(1, 1, 1, true);
        w.regap(&g, col(1, 1));
        assert_eq!(w.column(col(1, 1)).unwrap().map(|n| (n.floor, n.water)).collect::<Vec<_>>(), vec![(2, 2 * U)], "no side to go: up the shaft");
    }

    /// A block placed in a pool pushes its water aside; a floor dug out lets the water down into the hole.
    #[test]
    fn edits_move_water_but_keep_every_unit() {
        let mut g = Box3::new(6, 6, 10);
        g.fill(0..6, 0..6, 0..3, true);
        let mut w = stored(&g);
        for y in 0..6 {
            for x in 0..6 {
                w.pour(&g, col(x, y), 3, 2 * U);
            }
        }
        let t = w.total();
        g.set(2, 2, 3, true);
        w.regap(&g, col(2, 2));
        assert_eq!(w.total(), t);
        let n: Vec<_> = w.column(col(2, 2)).unwrap().map(|n| (n.floor, n.water)).collect();
        assert_eq!(n, vec![(4, U)], "the water over the new block stays, the block's own went aside");
        g.set(4, 4, 2, false);
        g.set(4, 4, 1, false);
        w.regap(&g, col(4, 4));
        assert_eq!(w.total(), t);
        for _ in 0..600 {
            w.step(&g);
        }
        assert_eq!(w.total(), t);
        assert_eq!(w.column(col(4, 4)).unwrap().last().unwrap().floor, 1);
        // a closed hollow in the ground fills only if something opens it
        g.fill(1..2, 1..2, 0..2, false);
        w.regap(&g, col(1, 1));
        let gaps: Vec<_> = w.column(col(1, 1)).unwrap().map(|n| (n.floor, n.ceil, n.water)).collect();
        assert_eq!(gaps[0], (0, 2, 0));
    }

    /// Untouched sea is generated and still; a stored sea column next to it agrees and nothing moves.
    #[test]
    fn generated_sea_is_level() {
        let mut g = Box3::new(10, 10, 10);
        g.fill(0..10, 0..10, 0..2, true);
        g.fill(0..5, 0..10, 2..4, true);
        g.with_sea(5 * U);
        let mut w = Liquids::default();
        w.regap(&g, col(7, 7));
        for _ in 0..120 {
            w.step(&g);
        }
        assert_eq!(w.awake(), 0);
        assert_eq!(w.counted(), 0);
        assert_eq!(w.surface_at(&g, col(2, 2), 4.5), Some(5.0));
        assert_eq!(w.surface_at(&g, col(2, 2), 5.5), None);
    }

    /// A basin filled slowly from one end ends level: the slope a slow fill needs does not stay behind.
    #[test]
    fn a_slow_fill_ends_level() {
        let mut g = Box3::new(80, 3, 8);
        g.fill(0..80, 0..3, 0..1, true);
        let mut w = stored(&g);
        for _ in 0..60 * 20 {
            w.pour(&g, col(0, 1), 1, U / 8);
            w.step(&g);
        }
        // (80 m of basin: a wave crosses it in about 20 s)
        for _ in 0..60 * 180 {
            w.step(&g);
        }
        let (lo, hi) = (0..80).map(|x| level(&w, x, 1)).fold((f64::MAX, f64::MIN), |(a, b), l| (a.min(l), b.max(l)));
        assert!(hi - lo < 0.01, "levels {lo}..{hi}");
        assert_eq!(w.awake(), 0);
    }

    /// A tank 8 m deep empties through a hole in its floor about as fast as Torricelli says
    /// (v = sqrt(2 g h)), slowing as it empties.
    #[test]
    fn a_tank_drains_through_its_floor() {
        let mut g = Box3::new(9, 9, 30);
        g.fill(0..9, 0..9, 0..20, true);
        g.fill(2..7, 2..7, 12..20, false); // the tank: 5 x 5 columns, 8 blocks deep
        g.fill(0..9, 0..9, 0..11, false); // a big room under it
        g.fill(0..9, 0..9, 0..1, true);
        let mut w = stored(&g);
        for y in 2..7 {
            for x in 2..7 {
                w.pour(&g, col(x, y), 12, 8 * U);
            }
        }
        g.set(4, 4, 11, false); // the hole: one block
        w.regap(&g, col(4, 4));
        let t = w.total();
        let tank = |w: &Liquids| -> i64 {
            (2..7).flat_map(|y| (2..7).map(move |x| (x, y))).map(|(x, y)| w.column(col(x, y)).unwrap().filter(|n| n.floor >= 11).map(|n| n.water).sum::<i64>()).sum()
        };
        let start = tank(&w);
        for _ in 0..60 {
            w.step(&g);
        }
        // a 1 m hole under 8 m of water passes about 1 m^2 x 12.5 m/s; in blocks per second:
        let rate = (start - tank(&w)) as f64 / U as f64;
        assert!((10.0..80.0).contains(&rate), "{rate} blocks in the first second");
        // (Torricelli empties these 200 m^3 in about 32 s)
        for _ in 0..60 * 60 {
            w.step(&g);
        }
        assert_eq!(w.total(), t);
        // (a film under 2 MIN a column may stay: the floor by the hole drips dry, and a film that thin does not
        // spread onto dry floor, `spreads`)
        assert!(tank(&w) < 25 * 2 * MIN, "{} units left in the tank", tank(&w));
    }

    /// A channel dug from the sea fills to sea level; the sea far away stays generated and untouched.
    #[test]
    fn the_sea_fills_a_dug_channel() {
        // a sea of 600 columns: what the channel takes from it lowers it by less than SETTLE_DH, so it is
        // laid back to sea level and forgotten
        let mut g = Box3::new(40, 30, 12);
        g.fill(0..40, 0..30, 0..2, true);
        g.fill(20..40, 0..30, 2..8, true); // land up to layer 8, sea over the rest at layer 6
        g.with_sea(6 * U);
        let mut w = Liquids::default();
        // dig a channel 3 deep into the land, from the shore inwards
        for x in 20..30 {
            g.fill(x..x + 1, 2..3, 5..8, false);
            w.regap(&g, col(x, 2));
        }
        for _ in 0..60 * 60 {
            w.step(&g);
        }
        assert_eq!(w.awake(), 0);
        // level with the sea
        for x in 20..30 {
            let l = level(&w, x, 2);
            assert!((l - 6.0).abs() < 0.001, "column {x} at {l}");
        }
        // the water in the channel came out of the sea, which is counted
        assert_eq!(w.counted(), 0);
        assert!(w.sea_extra < 0, "the open sea gave {} units", -w.sea_extra);
        assert!(w.stored() < 100, "{} columns still stored", w.stored());
    }

    /// The tide (ADR 0067): a harbour dug behind the shore, open to the sea through a channel 2 wide, fills as
    /// the sea rises and empties as it falls, a metre either way, every unit counted every step.
    #[test]
    fn a_dug_harbour_follows_the_tide_in_and_out() {
        let mut g = Box3::new(40, 30, 12);
        g.fill(0..40, 0..30, 0..2, true);
        g.fill(20..40, 0..30, 2..8, true); // land up to layer 8, sea over the rest at layer 6
        g.with_sea(6 * U);
        let mut w = Liquids::default();
        let mut dug = Vec::new();
        for x in 20..36 {
            for y in 10..12 {
                dug.push((x, y));
            }
        }
        for x in 26..36 {
            for y in 6..16 {
                dug.push((x, y));
            }
        }
        dug.sort_unstable();
        dug.dedup();
        for &(x, y) in &dug {
            g.fill(x..x + 1, y..y + 1, 4..8, false);
            w.regap(&g, col(x, y));
        }
        // the tide a metre from low to high and back over 480 s, the same everywhere (the box is small), taken once a
        // second as `world::Solid` takes it
        let sea = |s: i64| 6 * U + (U as f64 / 2.0 * (std::f64::consts::TAU * s as f64 / 480.0).sin()) as i64;
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for s in 0..960 {
            g.tide = vec![sea(s) - 6 * U; (g.nx * g.ny) as usize];
            g.epoch = s;
            for k in 0..60 {
                w.step(&g);
                assert_eq!(w.counted(), 0, "the count at {s} s, step {k}");
            }
            if s >= 480 {
                let l = level(&w, 33, 13);
                (lo, hi) = (lo.min(l), hi.max(l));
            }
        }
        assert!(hi > 6.45 && lo < 5.55, "the harbour from {lo:.3} to {hi:.3}");
        // and it ends where the sea is
        let end = sea(959) as f64 / U as f64;
        assert!((level(&w, 33, 13) - end).abs() < 0.03, "{} against the sea's {end}", level(&w, 33, 13));
    }

    /// Buckets poured into the open sea spread, calm down, and are given to the sea: nothing stays stored, and
    /// the water is still counted.
    #[test]
    fn a_splash_in_the_sea_is_forgotten_when_calm() {
        let mut g = Box3::new(80, 80, 30);
        g.fill(0..80, 0..80, 0..4, true);
        g.with_sea(20 * U);
        let mut w = Liquids::default();
        w.pour(&g, col(40, 40), 21, 4 * U);
        let mut peak = 0;
        for _ in 0..60 * 60 {
            w.step(&g);
            peak = peak.max(w.stored());
        }
        assert_eq!((w.awake(), w.stored()), (0, 0), "after a peak of {peak} stored columns");
        assert_eq!((w.counted(), w.sea_extra), (4 * U, 4 * U));
        let gone = w.take_changes();
        assert!(gone.iter().all(|(_, gaps)| gaps.is_empty()) && !gone.is_empty(), "clients hear the columns are generated again");
    }

    /// The same pours give the same water, bit for bit.
    /// Steps until the river's live patch is forgotten (or `cap` steps), checking the count every step: what was
    /// poured, and nothing else, whatever went to the reaches' accounts.
    fn until_forgotten(w: &mut Liquids, g: &Channel, cap: usize, poured: i64) -> Option<usize> {
        for t in 1..=cap {
            w.step(g);
            assert_eq!(w.counted(), poured, "the count at step {t}");
            if w.stored() == 0 {
                return Some(t);
            }
        }
        None
    }

    /// A bucket into a river at rest (W5, ADR 0059): the touched columns are live, the open river upstream pours
    /// in its flow, the river downstream takes what arrives, and the patch is forgotten again once it is within
    /// the dead band of generation, moving or not; the bucket's water went to the reach's account.
    #[test]
    fn a_bucket_in_a_river_is_forgotten_and_counted() {
        for slope in [0.005, 0.05, 0.1] {
            let g = Channel::new(160, slope, 1.5, 0.0);
            let mut w = Liquids::default();
            for y in 3..5 {
                assert!(w.pour(&g, col(80, y), (g.level(80) / U) as i32, U));
            }
            let t = until_forgotten(&mut w, &g, 60 * 30, 2 * U).unwrap_or_else(|| panic!("slope {slope}: {} columns still stored, {:.4} off", w.stored(), off(&g, &w)));
            assert!(t < 60 * 10, "slope {slope}: live {:.1} s", t as f64 / 60.0);
            assert_eq!(w.reach_extra.values().sum::<i64>() + w.sea_extra, 2 * U, "the bucket went to the reach, and on to the sea");
        }
    }

    /// The same across a waterfall (a reach boundary with a drop of 3 blocks): the lip passes the reach's flow at
    /// its generated depth, so a patch spanning the fall matches generation and goes too.
    #[test]
    fn a_touched_waterfall_is_forgotten() {
        let g = Channel::new(160, 0.02, 1.5, 3.0);
        let mut w = Liquids::default();
        for x in [119, 120, 121] {
            for y in 3..5 {
                w.pour(&g, col(x, y), (g.level(x) / U) as i32, U);
            }
        }
        let t = until_forgotten(&mut w, &g, 60 * 60, 6 * U).unwrap_or_else(|| panic!("{} columns still stored, {:.4} off", w.stored(), off(&g, &w)));
        assert!(t < 60 * 20, "live {:.1} s", t as f64 / 60.0);
    }

    /// A dam across the river: no rule of its own. The pond behind it rises over generation and backs up the
    /// river; the count holds every step; broken, its wave runs down and the patch is forgotten.
    #[test]
    fn a_dam_backs_the_river_up_and_its_wave_goes_when_broken() {
        // (long enough that the pond does not back up to the channel's end, where no river comes in)
        let mut g = Channel::new(400, 0.02, 1.5, 0.0);
        let mut w = Liquids::default();
        let (xd, top) = (300, (g.level(300) / U) as i32 + 1);
        for y in 2..2 + W {
            let z = g.gen_floor(xd, y)..top;
            g.set(&mut w, xd, y, z, true);
        }
        for t in 0..60 * 60 {
            w.step(&g);
            assert_eq!(w.counted(), 0, "the count at step {t}");
        }
        let pond = level(&w, xd - 1, 4) - g.level(xd - 1) as f64 / U as f64;
        assert!(pond > 0.4, "the pond stands {pond:.2} blocks over the river");
        assert!(w.column(col(xd - 25, 4)).is_some(), "and backs it up");
        for y in 2..2 + W {
            let z = g.gen_floor(xd, y)..top;
            for z in z {
                g.edits.remove(&(xd, y, z));
            }
            w.regap(&g, col(xd, y));
        }
        let t = until_forgotten(&mut w, &g, 60 * 400, 0).unwrap_or_else(|| panic!("{} columns still stored, {:.4} off", w.stored(), off(&g, &w)));
        println!("the dam's wave was live {:.1} s", t as f64 / 60.0);
    }

    /// Rain raises a river's live water (W5, ADR 0059): the open river pours in its dry-weather base plus the
    /// flow of the rain its reach holds, which it uses up, so a dam's pond fills faster after rain.
    #[test]
    fn rain_fills_a_dams_pond_faster() {
        let pond = |rain: i64| {
            let mut g = Channel::new(200, 0.02, 1.5, 0.0);
            let mut w = Liquids::default();
            let (xd, top) = (100, (g.level(100) / U) as i32 + 3);
            for y in 2..2 + W {
                let z = g.gen_floor(xd, y)..top;
                g.set(&mut w, xd, y, z, true);
            }
            w.rain(0, rain);
            // 4 s: before a heavy rain's backwater reaches the test channel's upstream edge, where no river pours
            for t in 0..60 * 4 {
                w.step(&g);
                assert_eq!(w.counted(), 0, "the count at step {t}");
            }
            (w.total() - w.generated_total()) as f64 / U as f64
        };
        let (dry, wet) = (pond(0), pond((Q0 * 40.0) as i64));
        assert!(wet > dry * 1.3, "the pond holds {wet:.1} blocks after rain, {dry:.1} without");
    }

    /// And a dry spell lowers it to the base: a patch a bucket woke stands over generation while its reach
    /// holds rain, and once the rain has run off it settles to generation and is forgotten.
    #[test]
    fn rain_raises_a_live_river_and_a_dry_spell_lowers_it_to_the_base() {
        let run = |rain: i64| {
            let g = Channel::new(160, 0.02, 1.5, 0.0);
            let mut w = Liquids::default();
            for y in 3..5 {
                w.pour(&g, col(60, y), (g.level(60) / U) as i32, U);
            }
            w.rain(0, rain);
            let mut high = 0.0f64;
            for t in 0..60 * 3 {
                w.step(&g);
                assert_eq!(w.counted(), 2 * U, "the count at step {t}");
                // the water standing over generation, block-seconds: the bucket's, and what the rain raised
                high += (w.total() - w.generated_total()) as f64 / U as f64 / 60.0;
            }
            let gone = until_forgotten(&mut w, &g, 60 * 600, 2 * U);
            // the rain left runs on down its reaches to the sea, waking nothing
            for _ in 0..60 * 200 {
                w.step(&g);
            }
            assert_eq!((w.stored(), w.counted()), (0, 2 * U));
            (high, gone, w.rain_held.values().sum::<i64>())
        };
        // rain that triples the reach's flow at first (its hold is 10 s): a heavier one spreads the patch to the
        // test box's ends, where no river takes the water on
        let (dry, wet) = (run(0), run((Q0 * 20.0) as i64));
        assert!(wet.0 > dry.0 * 1.5, "the river stood {:.1} block-seconds over generation in rain, {:.1} without", wet.0, dry.0);
        assert!(wet.1.is_some(), "after the rain the patch settles to generation and is forgotten");
        assert_eq!(wet.2, 0, "the rain ran off");
    }

    /// What a reach's open water took in runs down its reaches to the sea, each holding it for its own time
    /// (a linear store); rain booked to a reach goes the same way. The count holds every step.
    #[test]
    fn a_reach_passes_what_it_took_in_down_to_the_sea() {
        let g = Channel::new(160, 0.02, 1.5, 3.0);
        let mut w = Liquids::default();
        for y in 3..5 {
            w.pour(&g, col(60, y), (g.level(60) / U) as i32, U);
        }
        w.rain(0, U);
        for t in 0..60 * 120 {
            w.step(&g);
            assert_eq!(w.counted(), 2 * U, "the count at step {t}");
        }
        assert_eq!((w.stored(), w.rained), (0, U));
        assert!(w.reach_extra.values().all(|&x| x == 0), "{:?}", w.reach_extra);
        assert_eq!(w.sea_extra, 3 * U, "the bucket and the rain reached the sea");
    }

    /// A river patch saved while it moved loads live (review of W5): it runs on and is forgotten, instead of
    /// standing frozen in the river.
    #[test]
    fn a_restored_river_patch_runs_on() {
        let g = Channel::new(160, 0.02, 1.5, 0.0);
        let mut w = Liquids::default();
        for y in 3..5 {
            w.pour(&g, col(80, y), (g.level(80) / U) as i32, U);
        }
        for _ in 0..30 {
            w.step(&g);
        }
        let mut back = Liquids::default();
        back.restore(&g, &w.all());
        assert!(back.stored() > 0);
        let poured = back.counted();
        assert!(until_forgotten(&mut back, &g, 60 * 30, poured).is_some(), "{} columns still stored", back.stored());
    }

        /// A pit dug in the river's bed (review of W5): the river around it is forgotten again and the pit, which
    /// generation cannot describe, stays stored but asleep at the river's level; nothing keeps working.
    #[test]
    fn a_pit_dug_in_a_river_bed_falls_asleep() {
        let mut g = Channel::new(160, 0.02, 1.5, 0.0);
        let mut w = Liquids::default();
        let z = g.gen_floor(80, 4);
        g.set(&mut w, 80, 4, z - 2..z, false);
        for t in 0..60 * 60 {
            w.step(&g);
            assert_eq!(w.counted(), 0, "the count at step {t}");
        }
        let s0 = w.stepped;
        for _ in 0..60 * 10 {
            w.step(&g);
        }
        assert_eq!((w.stored(), w.awake(), w.stepped - s0), (1, 0, 0));
        assert!((level(&w, 80, 4) - g.level(80) as f64 / U as f64).abs() < 0.02, "the pit stands at the river's level");
    }

        /// A pillar standing in the river (a bridge's) keeps nothing live but its own column, which sleeps.
    #[test]
    fn a_pillar_in_a_river_keeps_nothing_awake() {
        let mut g = Channel::new(160, 0.02, 1.5, 0.0);
        let mut w = Liquids::default();
        let z = g.gen_floor(80, 4)..(g.level(80) / U) as i32 + 2;
        g.set(&mut w, 80, 4, z, true);
        for _ in 0..60 * 30 {
            w.step(&g);
        }
        let s0 = w.stepped;
        for _ in 0..60 * 10 {
            w.step(&g);
        }
        assert_eq!((w.stored(), w.awake(), w.stepped - s0), (1, 0, 0));
    }

    #[test]
    fn deterministic() {
        let run = || {
            let mut g = Box3::new(30, 30, 6);
            g.fill(0..30, 0..30, 0..1, true);
            g.fill(10..12, 0..20, 1..4, true);
            let mut w = stored(&g);
            for k in 0..40 {
                w.pour(&g, col(k % 30, (k * 7) % 30), 1, U + k as i64);
                w.step(&g);
            }
            for _ in 0..300 {
                w.step(&g);
            }
            w.all()
        };
        assert_eq!(run(), run());
    }

    /// Water alone steps to the bit as it did before fluids lay in layers (liquids.md step 4): the `deterministic`
    /// run's every column and gap after every step, hashed, against the number the build before layers made: the
    /// same trace run on commit cddfd4f2's engine (the parent of layers) printed this hash and ledger, seen equal.
    /// Re-pinned when films began to drip off edges (bugs/2026-11-30_18-37-16): the ledger the same, the trace not.
    /// And when a front began to stop at `SPREAD` and a fed edge no longer dripped dry (2026-12-07), the ledger the same.
    #[test]
    fn water_alone_steps_to_the_bit_as_before_layers() {
        let mut g = Box3::new(30, 30, 6);
        g.fill(0..30, 0..30, 0..1, true);
        g.fill(10..12, 0..20, 1..4, true);
        let mut w = stored(&g);
        let mut h: u64 = 0xcbf29ce484222325;
        let mut eat = |v: i64| {
            for b in v.to_le_bytes() {
                h = (h ^ b as u64).wrapping_mul(0x100000001b3);
            }
        };
        for k in 0..340 {
            if k < 40 {
                w.pour(&g, col(k % 30, (k * 7) % 30), 1, U + k as i64);
            }
            w.step(&g);
            for (c, gaps) in w.all() {
                eat(c.0 as i64);
                gaps.iter().for_each(|&(f, t, u)| [f as i64, t as i64, u].into_iter().for_each(&mut eat));
            }
        }
        assert_eq!((h, w.counted()), (16552820061897122174, 164620), "the trace's hash and the ledger");
    }

    const LAVA: u8 = 1;

    /// Steps until a dam break of 4 m of fluid `kind` (viscosity `visc`, None: its row's) has run its front 10 m
    /// out, and until 10 blocks of it have passed the dam.
    fn dam_break(kind: u8, visc: Option<i64>) -> (f64, f64) {
        let run = |done: &dyn Fn(&Liquids) -> bool| {
            let mut g = Box3::new(120, 1, 8);
            g.fill(0..120, 0..1, 0..1, true);
            let mut w = stored(&g);
            if let Some(v) = visc {
                w.set_viscosity(kind, v);
            }
            for x in 0..40 {
                w.pour_kind(&g, col(x, 0), 1, 4 * U, kind);
            }
            (1..60 * 600)
                .find(|_| {
                    w.step(&g);
                    done(&w)
                })
                .expect("it gets there") as f64
        };
        let top = |w: &Liquids, x: i32| w.column(col(x, 0)).unwrap().last().unwrap().water;
        (run(&|w| top(w, 49) >= U / 16), run(&|w| (40..120).map(|x| top(w, x)).sum::<i64>() >= 10 * U))
    }

    /// Lava flows by its row (viscosity 64: its link loses 64 times water's friction a step). That thick, its dam
    /// break is overdamped (friction leads, inertia hardly counts), and the rule predicts the time its flow takes
    /// grows linearly with the viscosity: half as thick, half as long (measured 2.08 for the 10 blocks past the dam).
    /// (Past about 128 the stop speed `VSTOP` holds the slowest links still and it grows faster.) Against water,
    /// whose front runs at Ritter's inertial speed, its front is 12 times slower (848 steps for 10 m against 69).
    #[test]
    fn a_dam_break_of_lava_runs_slower_by_its_viscosity() {
        let (water, _) = dam_break(crate::fluids::WATER, None);
        let (lava, lava_flow) = dam_break(LAVA, None);
        let (_, half_flow) = dam_break(LAVA, Some(32));
        println!("{{\"water_front\":{water},\"lava_front\":{lava},\"lava_flow\":{lava_flow},\"visc32_flow\":{half_flow}}}");
        assert!(lava > 8.0 * water, "lava's front {lava} steps against water's {water}: visibly slower");
        assert!((lava_flow / half_flow / 2.0 - 1.0).abs() < 0.1, "viscosity 64 against 32: {} (2 overdamped)", lava_flow / half_flow);
    }

    /// A thin sheet of lava stopped on a ledge beside a drop falls asleep: `settle` lays it, and its shore is woken
    /// only by the step's own test of what moves (`pushes`, its viscosity), not water's, which would wake it for ever.
    #[test]
    fn lava_stopped_on_a_ledge_sleeps() {
        let mut g = Box3::new(20, 4, 8);
        g.fill(0..20, 0..4, 0..1, true);
        g.fill(0..10, 0..4, 1..2, true); // the ledge, a block over the floor beside it
        let mut w = stored(&g);
        for y in 0..4 {
            for x in 0..10 {
                assert!(w.pour_kind(&g, col(x, y), 2, U / 8, LAVA));
            }
        }
        for _ in 0..60 * 60 {
            w.step(&g);
        }
        let on = (0..10).flat_map(|x| (0..4).map(move |y| (x, y))).map(|(x, y)| w.column(col(x, y)).unwrap().map(|n| n.water).sum::<i64>()).sum::<i64>();
        assert!(on > 0, "some lava stays on the ledge");
        assert_eq!(w.awake(), 0, "the lava's ledge sleeps");
    }

    /// Water and lava poured side by side meet and lie in layers, the lava under: each fluid's ledger is exact at
    /// every one of 1,000 steps (no heat step runs, so they do not react).
    #[test]
    fn water_and_lava_side_by_side_layer_and_each_ledger_is_exact() {
        let mut g = Box3::new(20, 3, 6);
        g.fill(0..20, 0..3, 0..1, true);
        let mut w = stored(&g);
        let (mut wet, mut hot) = (0, 0);
        for y in 0..3 {
            for x in 0..10 {
                assert!(w.pour_kind(&g, col(x, y), 1, 3 * U, crate::fluids::WATER));
                wet += 3 * U;
            }
            for x in 10..20 {
                assert!(w.pour_kind(&g, col(x, y), 1, 2 * U, LAVA));
                hot += 2 * U;
            }
        }
        // and a pour onto the other fluid lies on it
        assert!(w.pour_kind(&g, col(12, 1), 1, U, crate::fluids::WATER), "water is poured onto lava");
        wet += U;
        for _ in 0..1000 {
            w.step(&g);
            assert_eq!((w.counted_of(crate::fluids::WATER), w.counted_of(LAVA)), (wet, hot));
        }
        // where both lie in a gap, the lava is under
        for (x, y) in (0..20).flat_map(|x| (0..3).map(move |y| (x, y))) {
            let l = layers(&w, x, y);
            assert!(l.windows(2).all(|p| p[0].0 == LAVA && p[1].0 == WATER), "({x}, {y}): {l:?}");
        }
        assert!((0..3).any(|y| layers(&w, 15, y).len() == 2), "the water ran out over the lava");
    }

    /// Two fluids flowing into one empty gap in the same step: it takes one, the other stays where it was.
    #[test]
    fn two_fluids_into_one_dry_gap_keep_their_ledgers() {
        let mut g = Box3::new(3, 1, 6);
        g.fill(0..3, 0..1, 0..1, true);
        let mut w = stored(&g);
        w.pour_kind(&g, col(0, 0), 1, 3 * U, crate::fluids::WATER);
        w.pour_kind(&g, col(2, 0), 1, 3 * U, LAVA);
        for _ in 0..1000 {
            w.step(&g);
            assert_eq!((w.counted_of(crate::fluids::WATER), w.counted_of(LAVA)), (3 * U, 3 * U));
        }
    }

    /// The kind rides in a gap's units on the wire and in saves: water's bytes are what they were, lava's come back.
    #[test]
    fn lava_round_trips_through_its_columns_and_water_packs_as_before() {
        assert_eq!(pack(crate::fluids::WATER, 12345), 12345);
        assert_eq!(unpack(pack(LAVA, 12345)), (LAVA, 12345));
        let mut g = Box3::new(6, 1, 6);
        g.fill(0..6, 0..1, 0..1, true);
        let mut w = stored(&g);
        w.pour_kind(&g, col(1, 0), 1, 2 * U, LAVA);
        w.pour_kind(&g, col(5, 0), 1, 2 * U, crate::fluids::WATER);
        for _ in 0..30 {
            w.step(&g);
        }
        let all = w.all();
        let mut back = Liquids::default();
        back.restore(&g, &all);
        assert_eq!((back.all(), back.counted_of(LAVA)), (all.clone(), w.counted_of(LAVA)));
        // a client's copy from the tiles it is sent
        let mut client = Liquids::default();
        for t in w.wet_tiles(0, 0, 0, 0, 16) {
            client.set_tile(t, &w.tile_sent(t));
        }
        assert!(client.column(col(1, 0)).unwrap().any(|n| n.kind == LAVA));
    }

    /// A save from a build with more fluid rows: an unknown kind flows as the last row, it does not panic.
    #[test]
    fn a_kind_past_the_last_row_steps_as_the_last_row() {
        let mut g = Box3::new(6, 1, 6);
        g.fill(0..6, 0..1, 0..1, true);
        let mut w = stored(&g);
        w.pour_kind(&g, col(1, 0), 1, 2 * U, LAVA);
        let all: Vec<ColWater> = w.all().into_iter().map(|(c, gaps)| (c, gaps.into_iter().map(|(f, t, v)| (f, t, pack(9, unpack(v).1))).collect())).collect();
        let mut back = Liquids::default();
        back.restore(&g, &all);
        back.pour_kind(&g, col(1, 0), 1, U, 9); // wakes it
        for _ in 0..30 {
            back.step(&g);
        }
        assert_eq!(back.counted_of(9), 3 * U);
    }

    fn oil() -> u8 {
        crate::fluids::FLUIDS.kind("oil").expect("an oil row")
    }
    const WATER: u8 = crate::fluids::WATER;
    /// The wet layers of column (x, y)'s open gap, bottom-up, as (kind, units).
    fn layers(w: &Liquids, x: i32, y: i32) -> Vec<(u8, i64)> {
        w.column(col(x, y)).unwrap().filter(|n| n.ceil == OPEN && n.water > 0).map(|n| (n.kind, n.water)).collect()
    }
    /// A 12 x 12 pond two blocks deep, settled, with two blocks of oil poured on its middle.
    fn oiled_pond() -> (Box3, Liquids) {
        let mut g = Box3::new(12, 12, 8);
        g.fill(0..12, 0..12, 0..1, true);
        let mut w = stored(&g);
        for y in 0..12 {
            for x in 0..12 {
                w.pour(&g, col(x, y), 1, 2 * U);
            }
        }
        for _ in 0..120 {
            w.step(&g);
        }
        assert!(w.pour_kind(&g, col(6, 6), 1, 2 * U, oil()), "oil is poured onto water");
        (g, w)
    }

    /// Oil poured on a pond floats (liquids.md "Mixing in the world"): it spreads as a layer on top of the water and
    /// stays there, and every unit of both is kept at every step.
    #[test]
    fn oil_poured_on_a_pond_floats_on_top_and_both_ledgers_are_exact() {
        let oil = oil();
        let (g, mut w) = oiled_pond();
        for s in 0..60 * 60 {
            w.step(&g);
            assert_eq!((w.counted_of(WATER), w.counted_of(oil)), (144 * 2 * U, 2 * U), "step {s}");
        }
        let mut slick = 0;
        for y in 0..12 {
            for x in 0..12 {
                let l = layers(&w, x, y);
                if let Some(i) = l.iter().position(|&(k, _)| k == oil) {
                    slick += 1;
                    assert!(i == l.len() - 1 && l[0].0 == WATER && l.len() == 2, "({x}, {y}): oil on top of water, {l:?}");
                }
            }
        }
        assert!(slick > 8, "the oil spread as a layer: {slick} columns");
    }

    /// Water poured onto oil lands on top and sinks under it at a rate, not at once: a Rayleigh-Taylor overturn's
    /// fall, sqrt(A g l) / 4 (A = 150 / 1850, l a block, oil 4 times water's friction) = 0.22 m/s, 15 units a step:
    /// a block of water through in 270 steps (4.5 s) by hand. Then the stack lies still, water under oil.
    #[test]
    fn water_poured_on_oil_sinks_under_it_at_a_rate() {
        let oil = oil();
        let mut g = Box3::new(1, 1, 8);
        g.fill(0..1, 0..1, 0..1, true);
        let mut w = stored(&g);
        assert!(w.pour_kind(&g, col(0, 0), 1, 2 * U, oil));
        assert!(w.pour_kind(&g, col(0, 0), 1, U, WATER), "water is poured onto oil");
        assert_eq!(layers(&w, 0, 0), vec![(oil, 2 * U), (WATER, U)], "it lands on top");
        let mut t = 0;
        while layers(&w, 0, 0) != vec![(WATER, U), (oil, 2 * U)] {
            w.step(&g);
            t += 1;
            assert_eq!((w.counted_of(WATER), w.counted_of(oil)), (U, 2 * U), "step {t}");
            assert!(t < 60 * 60, "sank in an hour: {:?}", layers(&w, 0, 0));
        }
        eprintln!("a block of water sank through two of oil in {t} steps (by hand 270)");
        assert!((135..540).contains(&t), "{t} steps, by hand 270");
        for _ in 0..600 {
            w.step(&g);
        }
        assert_eq!((layers(&w, 0, 0), w.awake()), (vec![(WATER, U), (oil, 2 * U)], 0), "then it lies still");
    }

    /// A dam of oil breaks over a channel of still water: the oil runs out on top of the water, the water under it
    /// gives way, and neither fluid loses a unit.
    #[test]
    fn a_dam_break_of_oil_over_water_spreads_on_top() {
        let oil = oil();
        let mut g = Box3::new(60, 1, 8);
        g.fill(0..60, 0..1, 0..1, true);
        let mut w = stored(&g);
        for x in 0..60 {
            w.pour(&g, col(x, 0), 1, 2 * U);
        }
        for x in 0..10 {
            assert!(w.pour_kind(&g, col(x, 0), 1, 2 * U, oil));
        }
        for s in 0..60 * 30 {
            w.step(&g);
            assert_eq!((w.counted_of(WATER), w.counted_of(oil)), (60 * 2 * U, 10 * 2 * U), "step {s}");
        }
        let front = (0..60).rev().find(|&x| layers(&w, x, 0).iter().any(|l| l.0 == oil)).unwrap();
        eprintln!("the oil's front ran to column {front} in 30 s");
        assert!(front >= 20, "the oil ran out over the water: its front at {front}");
        for x in 0..60 {
            let l = layers(&w, x, 0);
            assert!(l[0].0 == WATER && l.iter().skip(1).all(|k| k.0 == oil) && l.len() <= 2, "column {x}: oil over water, {l:?}");
        }
    }

    /// Two fluids in one gap go through a save and to a client's copy as they are: each gap's layers bottom-up.
    #[test]
    fn layers_survive_a_save_and_reach_a_clients_copy() {
        let oil = oil();
        let (g, mut w) = oiled_pond();
        for _ in 0..600 {
            w.step(&g);
        }
        let all = w.all();
        assert!(all.iter().any(|(_, gaps)| gaps.len() > 1), "a column of two layers");
        let mut back = Liquids::default();
        back.restore(&g, &all);
        assert_eq!((back.all(), back.counted_of(oil), back.counted_of(WATER)), (all.clone(), 2 * U, 288 * U));
        w.take_changes();
        let mut client = Liquids::default();
        for t in w.wet_tiles(0, 0, 0, 0, 16) {
            client.set_tile(t, &w.tile_sent(t));
        }
        assert_eq!(client.all(), all);
        let tops = |w: &Liquids| (0..12).flat_map(|y| (0..12).map(move |x| (x, y))).map(|(x, y)| level(w, x, y)).collect::<Vec<_>>();
        assert_eq!(tops(&client), tops(&w), "the client sees the stack's tops where the server has them");
    }

    /// A stack at rest does not move (liquids.md, the rule): oil lying evenly on water in every column, stored as a save
    /// leaves it and woken, steps a minute and is what it was, asleep.
    #[test]
    fn a_stored_stack_at_rest_does_not_move() {
        let oil = oil();
        let mut g = Box3::new(8, 8, 8);
        g.fill(0..8, 0..8, 0..1, true);
        let mut cols: Vec<ColWater> = (0..8).flat_map(|y| (0..8).map(move |x| (col(x, y), vec![(1, OPEN, pack(WATER, 2 * U)), (1, OPEN, pack(oil, U / 2))]))).collect();
        cols.sort_unstable_by_key(|c| c.0);
        let mut w = Liquids::default();
        w.restore(&g, &cols);
        assert_eq!(w.all(), cols);
        for &(c, _) in &cols {
            w.pour_kind(&g, c, 1, 0, oil);
        }
        for _ in 0..60 * 60 {
            w.step(&g);
        }
        assert_eq!((w.all(), w.awake()), (cols, 0));
    }

    /// The cap of layers a gap holds (4; here 1, to reach it with these fluids): a pour of a new fluid onto a full gap
    /// is refused, a flow into one passes nothing, and an edit that joins two gaps of different fluids pushes the
    /// lighter out to `spilt` (water to its account): every ledger stays exact.
    #[test]
    fn the_layer_cap_keeps_every_ledger_exact() {
        let oil = oil();
        let mut g = Box3::new(6, 1, 8);
        g.fill(0..6, 0..1, 0..1, true);
        g.fill(3..4, 0..1, 0..8, true); // a wall
        let mut w = stored(&g);
        w.set_layers(1);
        for x in 0..3 {
            assert!(w.pour_kind(&g, col(x, 0), 1, 2 * U, WATER));
        }
        assert!(w.pour_kind(&g, col(4, 0), 1, 3 * U, oil) && w.pour_kind(&g, col(5, 0), 1, 3 * U, oil));
        assert!(!w.pour_kind(&g, col(1, 0), 1, U, oil), "a full gap takes no new fluid");
        // the wall falls: oil meets water, and only one of them may lie in a gap
        g.fill(3..4, 0..1, 1..8, false);
        w.regap(&g, col(3, 0));
        for s in 0..60 * 60 {
            w.step(&g);
            assert_eq!((w.counted_of(WATER), w.counted_of(oil)), (6 * U, 6 * U), "step {s}");
        }
        assert!((0..6).all(|x| layers(&w, x, 0).len() <= 1), "one layer a gap");
        // a block between a gap of oil and one of water is dug: the lighter of the joined gap is pushed out, booked
        let mut g = Box3::new(1, 1, 8);
        g.fill(0..1, 0..1, 0..1, true);
        g.set(0, 0, 3, true);
        let mut w = stored(&g);
        w.set_layers(1);
        assert!(w.pour_kind(&g, col(0, 0), 1, U, oil) && w.pour_kind(&g, col(0, 0), 4, U, WATER));
        g.set(0, 0, 3, false);
        w.regap(&g, col(0, 0));
        assert_eq!((w.counted_of(WATER), w.counted_of(oil), w.spilt.get(&oil).copied()), (U, U, Some(U)), "oil pushed out, booked");
        assert_eq!(layers(&w, 0, 0), vec![(WATER, U)]);
    }

    /// The sea frozen over (ADR 0107), 7/8 into its sheet's layer: a hole dug in it, a block set on it and water poured
    /// over it each store the frozen columns they touch at rest, under their sheet's pressure and nothing on top, so it
    /// all sleeps. (The sheet's 7/8 of a block of sea was set on top of it, ran to the next frozen column and stored that
    /// one too: bugs/2026-12-06_19-16-54's world stored its polar sea without end, 100 ms a tick.)
    #[test]
    fn a_frozen_sea_touched_lies_still() {
        for what in ["a hole", "a block", "poured"] {
            for real in [true, false] {
                let (n, level) = (48, 4 * U + 7 * U / 8);
                let mut g = Box3::new(n, n, 8);
                g.real = real;
                g.with_sea(level);
                for (x, y) in (0..n).flat_map(|x| (0..n).map(move |y| (x, y))) {
                    g.set(x, y, 4, true);
                    g.grown.push((x, y, 4));
                }
                let mut w = Liquids::default();
                let m = n / 2;
                let poured = match what {
                    "a hole" => {
                        g.set(m, m, 4, false);
                        g.grown.retain(|c| *c != (m, m, 4));
                        w.regap(&g, col(m, m));
                        0
                    }
                    "a block" => {
                        g.set(m, m, 5, true);
                        w.regap(&g, col(m, m));
                        0
                    }
                    _ => {
                        for d in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                            w.materialize(&g, col(m + d.0, m + d.1));
                        }
                        assert!(w.pour(&g, col(m, m), 5, U));
                        U
                    }
                };
                for _ in 0..3000 {
                    w.step(&g);
                }
                let top: i64 = w.all().iter().flat_map(|c| &c.1).filter(|x| x.0 >= 5).map(|x| unpack(x.2).1).sum();
                assert_eq!((w.counted(), top, w.awake()), (poured, poured, 0), "{what}, real {real}: the count, the water on the sheet, the awake");
                assert!(w.stored() < 100, "{what}, real {real}: {} columns stored", w.stored());
                if what == "a hole" {
                    assert!((super::test_ground::level(&w, m, m) - level as f64 / U as f64).abs() < 0.04, "the hole stands at the sea's level: {}", super::test_ground::level(&w, m, m));
                }
            }
        }
    }

    /// What generation grew over the water (a crown's leaves, a lake's sheet on its whole level) takes none of it: the
    /// column is stored as full as without.
    #[test]
    fn water_under_a_crown_or_a_sheet_on_it_is_stored_whole() {
        for z in [4, 6] {
            let mut g = Box3::new(3, 3, 8);
            g.with_sea(4 * U);
            g.set(1, 1, z, true);
            g.grown.push((1, 1, z));
            let mut w = Liquids::default();
            w.materialize(&g, col(1, 1));
            let held: i64 = w.all().iter().flat_map(|c| &c.1).map(|x| unpack(x.2).1).sum();
            assert_eq!(held, 4 * U, "grown at {z}");
        }
    }

    /// A trench dug hole by hole through a sea's sheet stands at the sea's level all along it, as the first hole does:
    /// the sea under the sheet that is not stored fills it.
    #[test]
    fn a_trench_through_a_frozen_sea_stands_at_its_level() {
        let (n, level) = (48, 4 * U + 7 * U / 8);
        let mut g = Box3::new(n, n, 8);
        g.real = true;
        g.with_sea(level);
        for (x, y) in (0..n).flat_map(|x| (0..n).map(move |y| (x, y))) {
            g.set(x, y, 4, true);
            g.grown.push((x, y, 4));
        }
        let mut w = Liquids::default();
        for x in 20..26 {
            g.set(x, 24, 4, false);
            g.grown.retain(|c| *c != (x, 24, 4));
            w.regap(&g, col(x, 24));
            for _ in 0..3000 {
                w.step(&g);
            }
            for h in 20..=x {
                let at = super::test_ground::level(&w, h, 24);
                assert!((at - level as f64 / U as f64).abs() < 0.04, "{} holes: the one at {h} stands at {at}", x - 19);
            }
            assert_eq!((w.counted(), w.awake()), (0, 0), "{} holes: the count, the awake", x - 19);
        }
        assert!(w.stored() < 200, "{} columns stored", w.stored());
    }

    /// A frozen sea as saves of 26 and older hold it, 7/8 of a block on the ice of every column stored and none of the
    /// sea's pressure under it: cleared, the ice is dry and the water under it at rest, the count as it was, and only
    /// the columns that edits changed (a hole, a block on the ice) are stored. Water on a block set on the ice stays.
    #[test]
    fn a_flooded_sheet_from_an_old_save_is_cleared() {
        let (n, level) = (40, 4 * U + 7 * U / 8);
        let mut g = Box3::new(n, n, 8);
        g.real = true;
        g.with_sea(level);
        for (x, y) in (0..n).flat_map(|x| (0..n).map(move |y| (x, y))).filter(|&c| c != (20, 20)) {
            g.set(x, y, 4, true);
            g.grown.push((x, y, 4));
        }
        g.set(24, 20, 5, true);
        let cols: Vec<ColWater> = (10..30)
            .flat_map(|x| (10..30).map(move |y| (x, y)))
            .map(|(x, y)| {
                let gaps = match (x, y) {
                    (20, 20) => vec![(0, OPEN, level)],
                    (24, 20) => vec![(0, 4, 4 * U), (6, OPEN, U / 64)],
                    _ => vec![(0, 4, 4 * U), (5, OPEN, 7 * U / 8)],
                };
                (col(x, y), gaps)
            })
            .collect();
        let mut w = Liquids::default();
        w.restore(&g, &cols);
        w.restore_gens(&cols, &vec![level; cols.len()]);
        let was = w.counted();
        assert_eq!(w.clear_sheets(&g), 398 * (7 * U / 8), "taken off the ice");
        assert_eq!((w.counted(), w.stored(), w.awake()), (was, 2, 0), "the count, the stored, the awake");
        assert_eq!(w.all().iter().find(|c| c.0 == col(24, 20)).unwrap().1, vec![(0, 4, 4 * U + 7 * U / 8 / K), (6, OPEN, U / 64)], "under and on the block");
        w.wake_col(col(20, 20));
        for _ in 0..1200 {
            w.step(&g);
        }
        let on: i64 = w.all().iter().flat_map(|c| &c.1).filter(|x| x.0 == 5).map(|x| x.2).sum();
        assert_eq!((w.counted(), on, w.awake()), (was, 0, 0), "stirred: the count, the water on the ice, the awake");
        assert_eq!(w.clear_sheets(&g), 0, "nothing more to take");
    }

    /// A room walled off from the bed up to a frozen sea's ice and bailed dry stays as it is when an old save's sheet is
    /// cleared, the water on the ice over it gone: its own column holds no edit, only those round it.
    #[test]
    fn a_dry_room_under_a_flooded_sheet_stays_dry() {
        let (n, level) = (24, 4 * U + 7 * U / 8);
        let mut g = Box3::new(n, n, 8);
        g.real = true;
        g.with_sea(level);
        for (x, y) in (0..n).flat_map(|x| (0..n).map(move |y| (x, y))) {
            g.set(x, y, 4, true);
            g.grown.push((x, y, 4));
        }
        let walls = [(11, 12), (13, 12), (12, 11), (12, 13)];
        for (x, y) in walls {
            g.fill(x..x + 1, y..y + 1, 0..4, true);
        }
        let cols: Vec<ColWater> = walls.iter().map(|&(x, y)| (col(x, y), vec![(5, OPEN, U / 2)])).chain([(col(12, 12), vec![(0, 4, 0), (5, OPEN, U / 2)])]).collect();
        let mut w = Liquids::default();
        w.restore(&g, &cols);
        let was = w.counted();
        assert_eq!(w.clear_sheets(&g), 5 * U / 2, "taken off the ice");
        w.wake_col(col(12, 12));
        for _ in 0..600 {
            w.step(&g);
        }
        assert_eq!(w.all().iter().find(|c| c.0 == col(12, 12)).map(|c| c.1.clone()), Some(vec![(0, 4, 0), (5, OPEN, 0)]), "the room, and the ice over it");
        assert_eq!(w.counted(), was);
    }

    /// Water saved over a floor that has since gone down (stored before a strike dug its bowl) loads awake, and the sea
    /// beside it fills it to its level; a column whose ground is as it was loads asleep.
    #[test]
    fn water_whose_floor_went_down_loads_awake() {
        let mut g = Box3::new(16, 16, 8);
        g.real = true;
        g.with_sea(6 * U);
        let mut w = Liquids::default();
        w.restore(&g, &[(col(8, 8), vec![(0, OPEN, 6 * U)])]);
        assert_eq!(w.awake(), 0, "as it was");
        let mut w = Liquids::default();
        w.restore(&g, &[(col(8, 8), vec![(4, OPEN, 2 * U)])]);
        for _ in 0..3000 {
            w.step(&g);
        }
        // (level with the sea, it is given back to generation)
        assert!(w.column(col(8, 8)).is_none_or(|c| (c.last().unwrap().surface() - 6 * U).abs() < U / 25), "{:?}", w.all());
        assert_eq!(w.awake(), 0);
    }

    /// Sea stored before a strike moved its bed, up or down, loads as the sea, not as a mound of it over the new bed (with a
    /// cave under it too); a room bailed dry in it stays dry however far its bed moved, and every unit is counted.
    #[test]
    fn sea_over_a_moved_bed_loads_level() {
        let mut g = Box3::new(24, 24, 12);
        g.real = true;
        g.fill(8..14, 8..14, 0..3, true);
        g.set(12, 12, 1, false); // a cave under the raised bed
        g.with_sea(8 * U);
        // raised from 0, its sea up to 2 blocks low; raised from 1; lowered from 5 to 0
        let mut cols: Vec<ColWater> = (8..14).flat_map(|x| (8..14).map(move |y| (col(x, y), vec![(0, OPEN, 8 * U - (x as i64 % 3) * U)]))).collect();
        cols.extend((16..20).map(|x| (col(x, 16), vec![(5, OPEN, 3 * U)])));
        let rooms = [(col(10, 10), (0, OPEN, U)), (col(8, 8), (5, OPEN, 0)), (col(22, 4), (5, OPEN, 0)), (col(22, 8), (6, OPEN, U / 4))];
        for (c, gap) in rooms {
            cols.retain(|x| x.0 != c);
            cols.push((c, vec![gap]));
        }
        cols.sort_unstable_by_key(|c| c.0);
        let mut w = Liquids::default();
        w.restore(&g, &cols);
        let was = w.counted();
        w.level_reshaped(&g, &cols);
        let mut left: Vec<Col> = rooms.iter().map(|r| r.0).chain([col(12, 12)]).collect();
        left.sort_unstable();
        assert_eq!(w.all().iter().map(|c| c.0).collect::<Vec<_>>(), left, "only the rooms and the column over the cave are stored");
        for (c, _) in rooms {
            assert!(w.column(c).unwrap().all(|n| n.water <= U), "a bailed room: {:?}", w.col_water(c));
        }
        assert_eq!(w.column(col(12, 12)).unwrap().last().unwrap().surface(), 8 * U, "over the cave");
        assert_eq!(w.counted(), was);
    }

    /// A hole in a lake's sheet, whose underside lies on the lake's level, fills again from the lake after each bucket.
    #[test]
    fn a_hole_in_a_frozen_lake_fills_again() {
        let n = 32;
        let mut g = Box3::new(n, n, 8);
        g.real = true;
        g.with_sea(4 * U);
        for (x, y) in (0..n).flat_map(|x| (0..n).map(move |y| (x, y))).filter(|&c| c != (16, 16)) {
            g.set(x, y, 4, true);
            g.grown.push((x, y, 4));
        }
        let mut w = Liquids::default();
        w.regap(&g, col(16, 16));
        let mut took = 0;
        for k in 1..=6 {
            took += w.scoop(&g, col(16, 16), 3, U);
            for _ in 0..3000 {
                w.step(&g);
            }
            let at = super::test_ground::level(&w, 16, 16);
            assert!((at - 4.0).abs() < 0.04, "{k} buckets: the hole stands at {at}");
            assert_eq!((w.counted(), w.awake()), (-took, 0), "{k} buckets: the count, the awake");
        }
        assert_eq!(took, 6 * U);
    }

    /// A room on the seabed bailed dry, rock between it and the sea over a higher bed beside it, stays dry when that
    /// sea is not stored and the water over its roof is stirred.
    #[test]
    fn a_dry_room_on_the_seabed_is_not_filled_through_rock() {
        let mut g = Box3::new(24, 24, 10);
        g.real = true;
        g.fill(13..24, 0..24, 0..4, true);
        g.with_sea(8 * U);
        let mut w = Liquids::default();
        for (x, y) in [(11, 12), (12, 11), (12, 13)] {
            g.fill(x..x + 1, y..y + 1, 0..4, true);
            w.regap(&g, col(x, y));
        }
        g.set(12, 12, 3, true);
        w.regap(&g, col(12, 12));
        while w.scoop(&g, col(12, 12), 0, U) > 0 {}
        for _ in 0..3000 {
            w.step(&g);
        }
        w.forget(&g, vec![col(13, 12)]);
        assert!(w.column(col(13, 12)).is_none(), "the sea over the higher bed is not stored");
        // (a wave's way: a pour would store the neighbours again)
        let over = w.cols[&col(12, 12)][1];
        w.wake(over);
        for _ in 0..600 {
            w.step(&g);
        }
        let room = &w.nodes[w.cols[&col(12, 12)][0] as usize];
        assert_eq!((room.floor, room.ceil, room.water), (0, 3, 0), "the room");
    }

    /// Lava under water (liquids.md "Mixing in the world"): one heat step freezes the lava's skin at the contact, a
    /// block of it, to basalt at its floor, and boils off the water that skin's heat can: by hand, the skin gives
    /// 2600 kg x (1200 J/(kg K) x (1150 - 100) K + 400 kJ/kg) = 4.316e9 J as it cools to the boil and freezes; water at
    /// 15 C takes 1000 kg/m3 x (4186 x 85 + 2.257e6) J/kg = 2.6128e9 J/m3 to boil off: 1.6519 blocks, 6766 units.
    /// The water lost is the vapour booked, the lava frozen is `froze`, and the energies balance to a unit's rounding.
    #[test]
    fn lava_under_water_freezes_its_skin_to_basalt_and_boils_the_water_by_its_heat() {
        let mut g = Box3::new(1, 1, 8);
        g.fill(0..1, 0..1, 0..1, true);
        let mut w = stored(&g);
        assert!(w.pour_kind(&g, col(0, 0), 1, 2 * U, LAVA));
        assert!(w.pour_kind(&g, col(0, 0), 1, 3 * U, WATER), "water is poured onto lava");
        assert_eq!(layers(&w, 0, 0), vec![(LAVA, 2 * U), (WATER, 3 * U)]);
        let out = w.cool(&g, 1.0);
        let (froze, steam) = (w.froze.get(&LAVA).copied().unwrap_or(0), w.vapour.get(&WATER).copied().unwrap_or(0));
        eprintln!("froze {froze} units of lava, boiled {steam} of water (by hand {U} and 6766)");
        assert_eq!(out, vec![(col(0, 0), 1, LAVA)], "a block of basalt at the lava's floor");
        assert_eq!(froze, U, "the skin, a block");
        let (e_l, e_w) = (2600.0 * (1200.0 * 1050.0 + 4.0e5) / U as f64, 1000.0 * (4186.0 * 85.0 + 2.257e6) / U as f64);
        assert!((steam as f64 * e_w - froze as f64 * e_l).abs() <= e_w, "energy: {} J boiled, {} J given", steam as f64 * e_w, froze as f64 * e_l);
        assert_eq!((steam, w.total_of(WATER), w.counted_of(WATER) + steam), (6766, 3 * U - 6766, 3 * U), "the water lost is the vapour");
        assert_eq!((w.total_of(LAVA), w.counted_of(LAVA) + froze), (U, 2 * U), "the lava left and what froze");
        assert!(!w.boils.is_empty(), "the steam's place, for its effect");
    }

    /// Lava's heat step never passes its place's heat (the review of the two constants, 2026-11-24): a thin sheet on
    /// ground at 1100 C, over its freeze point, stepped at a warp's coarse steps stays liquid between that heat and its
    /// pour heat and makes no rock.
    #[test]
    fn a_thin_lava_sheet_on_hot_ground_rests_liquid_at_any_step() {
        for dt in [100.0, 10_000.0] {
            let mut g = Box3::new(1, 1, 3);
            g.heat = 1100.0;
            let mut w = stored(&g);
            assert!(w.pour_kind(&g, col(0, 0), 0, U / 16, LAVA));
            for k in 0..50 {
                assert!(w.cool(&g, dt).is_empty(), "dt {dt}: no rock at step {k}");
                if let Some(t) = w.temp_at(col(0, 0), 0) {
                    assert!((1100.0..=1150.0).contains(&t), "dt {dt}: {t} C at step {k}");
                }
            }
            assert_eq!((w.froze.get(&LAVA).copied().unwrap_or(0), w.total_of(LAVA)), (0, U / 16), "dt {dt}: all of it liquid");
        }
    }

    /// The heat node a of `w` gives a second to air and rock (`loss`), at its own heat.
    fn lava_loss(w: &Liquids, g: &Box3, a: u32) -> f64 {
        let hr = crate::fluids::FLUIDS.now().get(LAVA).heat.clone().unwrap();
        w.loss(g, a, &w.heat[&a], w.rest_of(g, a), &hr).0
    }

    /// Thousands of columns stored at once (a melt, a cut lake) are looked up over several `seep`s, every one in the end.
    #[test]
    fn a_seep_looks_up_only_so_many_new_columns() {
        let g = Cross { k: 1.0 };
        let mut w = Liquids::default();
        let side = (AQ_LOOKS as f64 * 1.5).sqrt() as i32;
        for (x, y) in (0..side).flat_map(|x| (0..side).map(move |y| (x, y))) {
            w.materialize(&g, col(x, y));
        }
        assert!(w.cols.len() > AQ_LOOKS && w.cols.len() < 2 * AQ_LOOKS, "{} stored", w.cols.len());
        w.seep(&g, 1.0);
        assert_eq!(w.aq_of.len(), AQ_LOOKS, "one call's");
        w.seep(&g, 1.0);
        assert_eq!(w.aq_of.len(), w.cols.len(), "the rest in the next");
    }

    /// `warm_aquifers` leaves no stored column for `seep` to ask the map for: a big strike's melt is thousands of
    /// columns, and the first `seep` spent 2.9 s asking. The map gives `Cross`'s aquifer where it has one
    /// and none elsewhere; the home's are cached either way, as `seep` caches them.
    #[test]
    fn the_aquifers_warm_for_every_stored_column() {
        let g = Cross { k: 1.0 };
        let mut w = Liquids::default();
        for x in 0..4 {
            for y in 0..4 {
                w.materialize(&g, col(x, y));
            }
        }
        assert!(w.cols.len() >= 16, "the fixture stores columns");
        w.warm_aquifers(&g);
        assert_eq!(w.aq_of.len(), w.cols.len(), "every stored column warmed, so `seep` looks none up");
    }

    /// A face lava shares with another fluid gives nothing to the air (the review): that exchange is `react`'s alone.
    /// Lava beside water loses what lava beside lava (no flow through that face) does.
    #[test]
    fn lava_beside_water_loses_nothing_through_their_face() {
        let loss = |other: u8| {
            let g = Box3::new(2, 1, 3);
            let mut w = stored(&g);
            assert!(w.pour_kind(&g, col(0, 0), 0, U / 2, LAVA));
            assert!(w.pour_kind(&g, col(1, 0), 0, U, other));
            let a = *w.cols[&col(0, 0)].iter().find(|&&i| w.nodes[i as usize].kind == LAVA).unwrap();
            lava_loss(&w, &g, a)
        };
        let (by_water, by_lava) = (loss(WATER), loss(LAVA));
        assert!((by_water / by_lava - 1.0).abs() < 1e-9, "beside water {by_water} W, beside lava {by_lava} W");
    }

    /// A node its fluid leaves keeps no heat to the next `cool` (the soak of dams, 2026-12-17: a save between wrote it, and a load put it on
    /// another node): warm water on a ledge runs off it, and water poured there again before any `cool` has no heat of the old.
    #[test]
    fn a_node_its_fluid_leaves_keeps_no_heat() {
        let mut g = Box3::new(4, 1, 6);
        g.fill(0..4, 0..1, 0..1, true);
        g.fill(0..1, 0..1, 1..3, true);
        let mut w = stored(&g);
        assert!(w.pour_kind(&g, col(0, 0), 3, U / 4, WATER));
        let ledge = |w: &Liquids| *w.cols[&col(0, 0)].iter().find(|&&i| w.nodes[i as usize].floor == 3).unwrap();
        let a = ledge(&w);
        w.heat.insert(a, Therm { t: 60.0, age: 0.0, frac: 0.0, solid: 0 });
        for _ in 0..120 {
            w.step(&g);
        }
        assert_eq!(w.nodes[ledge(&w) as usize].water, 0, "it ran off");
        assert!(w.heat.get(&ledge(&w)).is_none(), "its heat went with it: {:?}", w.heat.get(&ledge(&w)));
        assert!(w.pour_kind(&g, col(0, 0), 3, U / 4, WATER));
        w.step(&g);
        assert!(w.heat.get(&ledge(&w)).is_none_or(|h| h.t != 60.0), "the new water has none of the old's");
    }

    /// The review of the last: a molten metal with a crust that runs off its ledge hands its crust to the same metal under the ledge, under its
    /// own kind, never kind 0 (the step zeroes an emptied node's kind before its heat is dropped).
    #[test]
    fn a_crust_on_a_melt_that_runs_off_goes_to_the_melt_beside() {
        let tin = crate::fluids::FLUIDS.now().kind("molten tin").unwrap();
        let mut g = Box3::new(4, 1, 6);
        g.fill(0..4, 0..1, 0..1, true);
        g.fill(0..1, 0..1, 1..3, true);
        let mut w = stored(&g);
        // (as thin as water, so it leaves no film on the ledge)
        w.set_viscosity(tin, 1);
        assert!(w.pour_kind(&g, col(1, 0), 1, U, tin));
        assert!(w.pour_kind(&g, col(0, 0), 3, U / 4, tin));
        let ledge = |w: &Liquids| *w.cols[&col(0, 0)].iter().find(|&&i| w.nodes[i as usize].floor == 3).unwrap();
        let a = ledge(&w);
        let before: i64 = w.heat.iter().map(|(_, h)| h.solid).sum();
        w.heat.insert(a, Therm { t: 300.0, age: 0.0, frac: 0.0, solid: 7 });
        for _ in 0..1200 {
            w.step(&g);
            if w.nodes[ledge(&w) as usize].water == 0 {
                break;
            }
        }
        assert_eq!(w.nodes[ledge(&w) as usize].water, 0, "it ran off");
        assert!(!w.crust.keys().any(|k| k.1 != tin), "nothing booked under another kind: {:?}", w.crust);
        let after: i64 = w.heat.iter().filter(|(&b, _)| w.nodes[b as usize].kind == tin).map(|(_, h)| h.solid).sum::<i64>() + w.crust.values().map(|v| v.1).sum::<i64>();
        assert_eq!(after, before + 7, "the crust kept, on tin");
    }

    /// The heat riding the flow (`mix_heat`: one pass, one look-up a link) is the reference's (`mix_heat_ref`: the
    /// senders at rest given their heat in a pass of their own) to the bit: lava run over a floor and into water, a third
    /// of the heats dropped now and then so that nodes at rest send, a heat step each second, stepped both ways.
    #[test]
    fn the_heat_riding_the_flow_is_the_references_to_the_bit() {
        let run = |slow: bool| {
            let mut g = Box3::new(10, 10, 8);
            g.fill(0..10, 0..10, 0..1, true);
            let mut w = stored(&g);
            w.slow_heat = slow;
            for (x, y) in (6..10).flat_map(|x| (0..10).map(move |y| (x, y))) {
                assert!(w.pour_kind(&g, col(x, y), 1, 2 * U, WATER));
            }
            for (x, y) in [(0, 0), (1, 3), (2, 7), (0, 9)] {
                assert!(w.pour_kind(&g, col(x, y), 1, 5 * U, LAVA));
            }
            let mut seen = Vec::new();
            for s in 0..600 {
                if s % 50 == 25 {
                    let mut ids: Vec<u32> = w.heat.keys().copied().collect();
                    ids.sort_unstable();
                    for a in ids.into_iter().step_by(3) {
                        w.heat.remove(&a);
                    }
                }
                w.step(&g);
                if s % 60 == 59 {
                    w.cool(&g, 1.0);
                }
                let mut h: Vec<(u32, [u64; 3], i64)> = w.heat.iter().map(|(&a, t)| (a, [t.t.to_bits(), t.age.to_bits(), t.frac.to_bits()], t.solid)).collect();
                h.sort_unstable();
                seen.push((h, w.nodes.iter().map(|n| (n.water, n.kind)).collect::<Vec<_>>()));
            }
            seen
        };
        let (a, b) = (run(true), run(false));
        assert!(a.iter().any(|s| s.0.len() > 20), "a flow of hot lava");
        for (s, (x, y)) in a.iter().zip(&b).enumerate() {
            assert!(x == y, "step {s}: the heats or the nodes differ");
        }
    }

    /// A step that follows only the links with flow in them and keeps `drops`' answers (`carry_out`) is the one that
    /// follows every link in each pass and asks each time (`carry_out_ref`), to the bit: water and lava poured off a
    /// plateau onto a wide floor with pillars, a pit and a tunnel, its films run to the edges, a block set and dug in the
    /// flow, and a heat step each second, on several grounds. The flows worked out on the liquids' pool in chunks
    /// (`Liquids::pool`) are those of the caller's thread too.
    #[test]
    fn a_step_by_its_flowing_links_is_the_one_by_every_link() {
        let (mut layers, mut films, mut closed, mut slept) = (0, 0, 0, 0);
        for seed in 1..=4u32 {
            let run = |slow: bool, par: bool| {
                let mut g = Box3::new(20, 20, 16);
                g.fill(0..20, 0..20, 0..4, true);
                g.fill(0..5, 0..20, 4..9, true); // the plateau
                g.fill(17..20, 0..20, 1..4, false); // a drop at the floor's far side
                g.fill(9..10, 9..10, 1..4, false); // a pit a block wide
                g.fill(9..18, 9..10, 1..2, false); // and the tunnel from it
                let mut x = seed;
                for _ in 0..25 {
                    x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                    g.set(5 + (x >> 8) as i32 % 12, (x >> 20) as i32 % 20, 4, true);
                }
                let mut w = stored(&g);
                (w.slow_walks, w.par) = (slow, Some(par));
                let mut seen = Vec::new();
                for s in 0..900 {
                    if s < 200 && s % 20 == 0 {
                        assert!(w.pour_kind(&g, col(1, 4 + seed as i32), 9, 4 * U, WATER));
                        assert!(w.pour_kind(&g, col(2, 14), 9, 2 * U, if s % 40 == 0 { LAVA } else { WATER }));
                    }
                    if s == 150 || s == 400 {
                        g.set(7, 6, 4, s == 150);
                        w.regap(&g, col(7, 6));
                    }
                    w.step(&g);
                    if s % 60 == 59 {
                        w.cool(&g, 1.0);
                    }
                    let mut heat: Vec<(u32, u64)> = w.heat.iter().map(|(&a, t)| (a, t.t.to_bits())).collect();
                    heat.sort_unstable();
                    let nodes: Vec<_> = w.nodes.iter().map(|n| (n.water, n.kind, n.quiet, n.stack, n.ceil, n.links.iter().map(|l| [l.v, l.out, l.frac, l.fin, l.vin]).collect::<Vec<_>>())).collect();
                    seen.push((nodes, w.awake.clone(), heat));
                }
                seen
            };
            let (a, b, c) = (run(true, false), run(false, false), run(false, true));
            for (s, ((x, y), z)) in a.iter().zip(&b).zip(&c).enumerate() {
                assert!(x == y, "ground {seed}, step {s}: the nodes, the awake or the heats differ");
                assert!(x == z, "ground {seed}, step {s}: the flows on the pool differ");
            }
            assert!(c.iter().any(|s| s.1.len() > 4 * PAR_CHUNK), "ground {seed}: the pool's steps were a chunk or less");
            for n in a.iter().flat_map(|s| &s.0) {
                layers += (n.3 > 1) as u32;
                films += (n.0 >= MIN && n.0 < SPREAD && n.2 != u16::MAX) as u32;
                closed += (n.4 != OPEN && n.0 > 0 && n.2 != u16::MAX) as u32;
                slept += (n.0 > 0 && n.2 == u16::MAX) as u32;
            }
        }
        assert!(layers > 100 && films > 10_000 && closed > 100 && slept > 100, "layers {layers}, films {films}, closed {closed}, slept {slept}: the run shows none of some");
    }

    /// One flow at a face of lava on ice (the review): what lava gives an ice block through their face is what the block
    /// takes, within 1 %, over a run.
    #[test]
    fn lava_beside_an_ice_block_gives_it_exactly_the_heat_it_takes() {
        let mut g = Box3::new(2, 1, 2);
        g.fill(0..2, 0..1, 1..2, true);
        g.set(1, 0, 0, true);
        g.ice.push((1, 0, 0));
        let mut w = stored(&g);
        w.watch_ice(col(1, 0), 0);
        assert!(w.pour_kind(&g, col(0, 0), 0, U, LAVA));
        for _ in 0..30 {
            w.cool(&g, 1.0);
        }
        let took = w.ice_melted(col(1, 0), 0).unwrap() * phases::Phases::water().lf;
        eprintln!("the lava gave {:.0} J through the face, the ice took {took:.0} J", w.ice_given);
        assert!(took > 0.0 && (w.ice_given / took - 1.0).abs() < 0.01, "gave {} J, took {took} J", w.ice_given);
    }

    /// Lava flowing into a pool beside it: where it meets the water its skin freezes and the water boils off, and
    /// every unit of both is booked (lava's frozen in `froze`, water's boiled in `vapour`).
    #[test]
    fn lava_flowing_into_a_pool_makes_rock_and_steam_and_the_ledgers_hold() {
        let mut g = Box3::new(12, 1, 8);
        g.fill(0..12, 0..1, 0..1, true);
        let mut w = stored(&g);
        for x in 4..12 {
            assert!(w.pour_kind(&g, col(x, 0), 1, 2 * U, WATER));
        }
        for x in 0..3 {
            assert!(w.pour_kind(&g, col(x, 0), 1, 3 * U, LAVA));
        }
        let mut blocks = Vec::new();
        for _ in 0..60 {
            for _ in 0..60 {
                w.step(&g);
            }
            blocks.extend(w.cool(&g, 1.0));
            let (froze, steam) = (w.froze.get(&LAVA).copied().unwrap_or(0), w.vapour.get(&WATER).copied().unwrap_or(0));
            assert_eq!((w.counted_of(WATER) + steam, w.counted_of(LAVA) + froze), (16 * U, 9 * U));
        }
        eprintln!("{} blocks of basalt, {:?} froze, {:?} boiled", blocks.len(), w.froze, w.vapour);
        assert!(!blocks.is_empty() && w.vapour.get(&WATER).is_some_and(|&v| v > 0), "rock and steam");
    }

    /// A block of lava frozen by water whose cell is taken waits as rock: it boils nothing more than its skin's heat
    /// did (a block put back as lava at its freeze point would boil the water again every second, from nothing).
    #[test]
    fn a_frozen_block_waiting_for_its_cell_boils_nothing_more() {
        let mut g = Box3::new(1, 1, 8);
        g.fill(0..1, 0..1, 0..1, true);
        let mut w = stored(&g);
        assert!(w.pour_kind(&g, col(0, 0), 1, U, LAVA) && w.pour_kind(&g, col(0, 0), 1, 5 * U, WATER));
        let mut steam = Vec::new();
        for s in 0..10 {
            for (c, z, k) in w.cool(&g, 1.0) {
                w.unfreeze(c, z, k); // a player stands in the cell
            }
            w.step(&g);
            steam.push(w.vapour.get(&WATER).copied().unwrap_or(0));
            assert_eq!(w.counted_of(LAVA) + w.froze.get(&LAVA).copied().unwrap_or(0), U, "lava's ledger, second {s}");
            assert_eq!(w.counted_of(WATER) + steam[s], 5 * U, "water's, second {s}");
        }
        assert!(steam[0] > 0 && steam.iter().all(|&s| s == steam[0]), "boiled once, by the skin: {steam:?}");
    }

    /// Two blocks frozen for one cell in a second: the first is set, the cell's gap moves up, and the second, its cell
    /// taken and its gap gone, still comes back the next second to be set (it was dropped, its units booked frozen).
    #[test]
    fn a_second_block_for_a_cell_whose_gap_is_gone_is_not_lost() {
        let mut g = Box3::new(1, 1, 8);
        g.fill(0..1, 0..1, 0..1, true);
        let mut w = stored(&g);
        assert!(w.pour_kind(&g, col(0, 0), 1, 2 * U, LAVA) && w.pour_kind(&g, col(0, 0), 1, 5 * U, WATER));
        let out = w.cool(&g, 1.0);
        assert_eq!(out, vec![(col(0, 0), 1, LAVA)]);
        g.set(0, 0, 1, true);
        w.regap(&g, col(0, 0));
        w.unfreeze(col(0, 0), 1, LAVA); // a second block for the same cell, now basalt
        assert!(w.cool(&g, 1.0).contains(&(col(0, 0), 1, LAVA)), "it waits, to be set");
    }

    /// A layer frozen through under another is emptied as every layer is: its node goes and no dry node of water's
    /// kind is left under the oil for the oil to flow into as water.
    #[test]
    fn a_layer_frozen_through_under_oil_leaves_no_water_behind() {
        let oil = oil();
        let mut g = Box3::new(3, 1, 8);
        g.fill(0..3, 0..1, 0..1, true);
        let mut w = stored(&g);
        assert!(w.pour_kind(&g, col(0, 0), 1, U / 8, LAVA));
        for x in 0..3 {
            assert!(w.pour_kind(&g, col(x, 0), 1, U, oil));
        }
        let all_oil = |w: &Liquids, when: &str| {
            for x in 0..3 {
                let kinds: Vec<(u8, i64)> = w.column(col(x, 0)).unwrap().map(|n| (n.kind, n.water)).collect();
                assert!(kinds.iter().all(|k| k.0 == oil), "{when}, column {x}: {kinds:?}");
            }
        };
        for t in 0..100_000 {
            w.cool(&g, 60.0);
            if w.total_of(LAVA) == 0 {
                break;
            }
            assert!(t < 99_999, "the lava froze through");
            for _ in 0..4 {
                w.step(&g);
            }
        }
        all_oil(&w, "as it froze through");
        for _ in 0..600 {
            w.step(&g);
        }
        all_oil(&w, "after");
        assert_eq!((w.total_of(WATER), w.counted_of(oil)), (0, 3 * U));
    }

    /// Lava at rest in a hot place (no heat of its own held, not awake) touching water at rest reacts all the same:
    /// under it in its gap, and beside it across a link.
    #[test]
    fn lava_and_water_at_rest_in_a_hot_place_still_react() {
        for beside in [false, true] {
            let mut g = Box3::new(2, 1, 8);
            g.fill(0..2, 0..1, 0..1, true);
            g.heat = 1150.0;
            let mut w = stored(&g);
            assert!(w.pour_kind(&g, col(0, 0), 1, U, LAVA) && w.pour_kind(&g, col(beside as i32, 0), 1, U, WATER));
            for a in std::mem::take(&mut w.awake) {
                w.nodes[a as usize].quiet = u16::MAX;
            }
            w.heat.clear();
            w.cool(&g, 1.0);
            assert!(w.vapour.get(&WATER).is_some_and(|&v| v > 0), "beside {beside}: they met and the water boiled");
        }
    }

    /// Lava poured on a full stack (lava, water, oil) sinks through to its own layer at the bottom, with no room for
    /// a fifth layer on the way.
    #[test]
    fn a_denser_layer_sinks_to_its_own_at_the_cap() {
        let oil = oil();
        let mut g = Box3::new(1, 1, 8);
        g.fill(0..1, 0..1, 0..1, true);
        let mut w = stored(&g);
        for (k, u) in [(LAVA, U), (WATER, U), (oil, U), (LAVA, U / 2)] {
            assert!(w.pour_kind(&g, col(0, 0), 1, u, k));
        }
        assert_eq!(layers(&w, 0, 0).len(), 4, "the cap");
        for _ in 0..3600 {
            w.step(&g);
        }
        assert_eq!(layers(&w, 0, 0), vec![(LAVA, 3 * U / 2), (WATER, U), (oil, U)]);
    }

    /// The step's cost with 10,000 stored columns of water, all awake (a 100 x 100 basin whose half is 2 m
    /// higher): `cargo test -p engine --release step_cost -- --ignored --nocapture` prints ms a step.
    #[test]
    #[ignore]
    fn step_cost() {
        let mut g = Box3::new(100, 100, 8);
        g.fill(0..100, 0..100, 0..1, true);
        let mut w = stored(&g);
        for y in 0..100 {
            for x in 0..100 {
                w.pour(&g, col(x, y), 1, if x < 50 { 4 * U } else { 2 * U });
            }
        }
        for _ in 0..10 {
            w.step(&g);
        }
        let (t, n) = (std::time::Instant::now(), 300);
        for _ in 0..n {
            w.step(&g);
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
        println!("{{\"liquid_step_ms\":{ms:.3},\"stored\":{},\"awake\":{}}}", w.stored(), w.awake());
    }

    /// An aquifer of five map cells, a cross round cell 0, for `seep` alone (ADR 0190): sandstone-like yield, a fast
    /// rock's K, 50 m thick, at the calendar's pace of 52.
    struct Cross {
        k: f64,
    }
    impl Ground for Cross {
        fn gaps(&self, _c: Col) -> Vec<(i32, i32)> {
            vec![(0, OPEN)]
        }
        fn generated(&self, _c: Col) -> (i64, i64) {
            (0, 0)
        }
        fn neighbours(&self, _c: Col) -> [Option<Col>; 4] {
            [None; 4]
        }
        fn ground_water(&self) -> bool {
            true
        }
        fn calendar(&self) -> f64 {
            52.0
        }
        fn aquifer_cell(&self, cell: u64) -> Option<Aq> {
            let nb = if cell == 0 { [1, 2, 3, 4] } else { [0, 99, 99, 99] };
            (cell <= 4).then_some(Aq { cell, nb, rest: 50.0, table: 50.0, base: 0.0, k: self.k, sy: 0.2, dx: 8.0 })
        }
    }

    /// A touched cell a metre over its rest goes back to it and never past: with the fastest K `rocks.toml` allows
    /// (1e-2 m/s) a second's Darcy between cells moves more than levels them, so unbounded it swings and grows; bounded
    /// by what levels each pair it settles, the ledger exact every second.
    #[test]
    fn a_touched_cell_levels_with_its_neighbours_and_never_swings_past_them() {
        for k in [1e-5, 1e-2] {
            let g = Cross { k };
            let mut w = Liquids::default();
            let store = g.aquifer_cell(0).unwrap().store();
            let up = store as i64;
            w.aquifer.insert(0, Cell { dev: up, ..Cell::default() });
            w.rim = up;
            let mut last = up;
            for s in 0..200 {
                w.seep(&g, 1.0);
                assert_eq!(w.ground_ledger(), 0, "K {k}: the ledger at {s} s");
                let dev = w.aquifer.get(&0).map_or(0, |c| c.dev);
                for nk in 1..=4 {
                    let other = w.aquifer.get(&nk).map_or(0, |c| c.dev);
                    assert!(other >= 0 && other <= up, "K {k}: cell {nk} at {other} after {s} s");
                }
                assert!(dev >= 0 && dev <= last, "K {k}: {dev} after {last} at {s} s, a metre is {up}");
                last = dev;
            }
            println!("K {k}: cell 0 at {:.4} m over its rest after 200 s, {} cells touched", last as f64 / store, w.aquifer.len());
        }
    }
}

/// The tide as a force (ADR 0236 stage 2; `prototypes/tide-force`, its four tests): a springs range of a metre on a
/// sphere of Terra's radius, Luna's bulge turning once a lunar day, a thousand times Terra's derived tide (0.55 mm)
/// so there is something to measure. Flat floors 2 blocks under the water, as the prototype's.
#[cfg(test)]
mod tide_tests {
    use super::test_ground::*;
    use super::*;

    /// Terra's radius on the 4 km planet, m; the lunar day of the prototype's raiser, s.
    const R: f64 = 4245.0;
    const LUNAR_DAY: f64 = 1920.0;
    /// The wire's dead band, the bar every test is held to.
    const BAR: i64 = DEAD;

    /// The equilibrium at column x (along the equator from longitude 0.3) with Luna's bulge at longitude `a`, units.
    fn eta(x: i32, range: f64, a: f64) -> i64 {
        let c = (0.3 + x as f64 / R - a).cos();
        (range / 1.5 * (1.5 * c * c - 0.5) * U as f64).round() as i64
    }
    /// The box's tide at world second `s`, as `world::Solid` takes it: once a second.
    fn set_tide(g: &mut Box3, range: f64, s: i64, frozen: Option<f64>) {
        let a = frozen.unwrap_or(std::f64::consts::TAU * s as f64 / LUNAR_DAY);
        g.tide = (0..g.ny).flat_map(|_| (0..g.nx).map(move |x| eta(x, range, a))).collect();
        g.epoch = s;
    }
    fn surface(w: &Liquids, x: i32, y: i32) -> i64 {
        w.column(col(x, y)).unwrap().last().unwrap().surface()
    }
    /// An nx x ny box, floor at layer 4, the sea generated 2 blocks deep in column x = 0 (if `sea`) and the rest
    /// stored, laid at the formula of the tide at second 0 (`frozen`: Luna's bulge held there), all awake.
    fn tidal(nx: i32, ny: i32, sea: bool, range: f64, frozen: Option<f64>) -> (Box3, Liquids) {
        let mut g = Box3::new(nx, ny, 10);
        g.fill(0..nx, 0..ny, 0..4, true);
        // land over the stored columns while generation lays the sea, so it lays none there
        g.fill(1..nx, 0..ny, 4..10, true);
        g.with_sea(6 * U);
        g.fill(1..nx, 0..ny, 4..10, false);
        if !sea {
            g.sea = None;
        }
        set_tide(&mut g, range, 0, frozen);
        let mut w = Liquids::default();
        let lo = if sea { 1 } else { 0 };
        let cols: Vec<ColWater> = (0..ny).flat_map(|y| (lo..nx).map(move |x| (x, y))).map(|(x, y)| (col(x, y), vec![(4, OPEN, 2 * U + g.tide(col(x, y)))])).collect();
        w.restore(&g, &cols);
        for (c, _) in &cols {
            w.wake_col(*c);
        }
        (g, w)
    }
    /// Steps the box `secs` seconds from second `from`, the tide taken each second; `each` after every second.
    fn run(g: &mut Box3, w: &mut Liquids, range: f64, from: i64, secs: i64, frozen: Option<f64>, mut each: impl FnMut(&Box3, &mut Liquids, i64)) {
        for s in from..from + secs {
            set_tide(g, range, s, frozen);
            for _ in 0..60 {
                w.step(&*g);
            }
            each(&*g, w, s);
        }
    }

    /// 1. A 200-column harbour beside the sea, half a tide: every stored column stays at the sea's level there (the
    /// mean plus the tide), within the dead band. Without the term it is laid flat, off the sea's slope.
    #[test]
    fn a_stored_harbour_stays_level_with_the_sea() {
        let (mut g, mut w) = tidal(201, 1, true, 1.0, None);
        // (what was laid in is counted: carried in)
        let (mut worst, count) = (0, w.counted());
        run(&mut g, &mut w, 1.0, 0, LUNAR_DAY as i64 / 2, None, |g, w, s| {
            if s >= 60 {
                worst = worst.max((1..201).map(|x| (surface(w, x, 0) - 6 * U - g.tide(col(x, 0))).abs()).max().unwrap());
            }
            assert_eq!(w.counted(), count, "the count at {s} s");
        });
        println!("harbour: worst {:.2} mm off the sea", worst as f64 / U as f64 * 1e3);
        assert!(worst < BAR, "{worst} units off the sea's level");
    }

    /// 2. A closed 200-column basin, half a tide: its tilt end to end follows the potential's, and not a unit is
    /// made or lost.
    #[test]
    fn a_closed_basin_tilts_with_the_tide_and_keeps_its_units() {
        let (mut g, mut w) = tidal(200, 1, false, 1.0, None);
        let units = w.total();
        let (mut worst, mut most) = (0, 0);
        run(&mut g, &mut w, 1.0, 0, LUNAR_DAY as i64 / 2, None, |g, w, s| {
            assert_eq!(w.total(), units, "the units at {s} s");
            if s >= 60 {
                let want = g.tide(col(199, 0)) - g.tide(col(0, 0));
                worst = worst.max((surface(w, 199, 0) - surface(w, 0, 0) - want).abs());
                most = most.max(want.abs());
            }
        });
        println!("basin: the potential tilts it up to {:.1} mm; off that {:.2} mm", most as f64 / U as f64 * 1e3, worst as f64 / U as f64 * 1e3);
        assert!(most > 2 * BAR, "a tide to see: {most}");
        assert!(worst < BAR, "{worst} units off the potential's tilt");
    }

    /// 3. A 200 x 5 band behind its mouth: a block set in at a quarter tide leaves its neighbours at the sea's level
    /// once its wave has passed, and the count whole.
    #[test]
    fn a_block_in_the_band_leaves_the_sea_whole() {
        let (mut g, mut w) = tidal(201, 5, true, 1.0, None);
        let count = w.counted();
        let quarter = LUNAR_DAY as i64 / 4;
        run(&mut g, &mut w, 1.0, 0, quarter, None, |_, _, _| {});
        g.fill(100..101, 2..3, 4..10, true);
        w.regap(&g, col(100, 2));
        let mut worst = 0;
        run(&mut g, &mut w, 1.0, quarter, quarter, None, |g, w, s| {
            assert_eq!(w.counted(), count, "the count at {s} s");
            // (once the wave the displaced water raised has passed: stage 1 moves it into the neighbours)
            if s < quarter + 120 {
                return;
            }
            worst = worst.max([(99, 2), (101, 2), (100, 1), (100, 3)].iter().map(|&(x, y)| (surface(w, x, y) - 6 * U - g.tide(col(x, y))).abs()).max().unwrap());
        });
        println!("block: its neighbours {:.2} mm off the sea", worst as f64 / U as f64 * 1e3);
        assert!(worst < BAR, "{worst} units off");
    }

    /// 4. The rest rule (0177's exception): water laid at the formula, the tide frozen at its steepest over the
    /// stretch, 10 m springs (so the slope a column is past VSTOP's), stepped 60 s, does not move.
    #[test]
    fn untouched_water_laid_at_the_formula_does_not_move() {
        let steep = Some(0.3 + 100.0 / R - std::f64::consts::FRAC_PI_4);
        let (mut g, mut w) = tidal(200, 1, false, 10.0, steep);
        let (mut vmax, mut off) = (0i64, 0i64);
        run(&mut g, &mut w, 10.0, 0, 60, steep, |g, w, _| {
            vmax = vmax.max(w.nodes.iter().flat_map(|n| n.links.iter()).map(|l| l.v as i64).max().unwrap_or(0));
            off = off.max((0..200).map(|x| (surface(w, x, 0) - 6 * U - g.tide(col(x, 0))).abs()).max().unwrap());
        });
        println!("rest: vmax {vmax}, {:.2} mm off the formula", off as f64 / U as f64 * 1e3);
        assert!(vmax < VSTOP && off < 5, "vmax {vmax}, {off} units off");
    }

    /// The cost (`cargo test -p engine --lib tide_force_cost -- --ignored --nocapture`, the test profile's opt-level 2):
    /// 100,000 stored columns (500 x 200) beside the sea along x = 0, a metre's tide. A step with all of them awake, the
    /// second's `relay` over them asleep with the tide unmoved (Terra's case: under BAND), and one that lays them all
    /// again (the tide moved a quarter cycle).
    #[test]
    #[ignore]
    fn tide_force_cost() {
        use std::time::Instant;
        let (mut g, mut w) = tidal(501, 200, true, 1.0, Some(0.0));
        let t = Instant::now();
        for _ in 0..30 {
            w.step(&g);
        }
        let awake_ms = t.elapsed().as_secs_f64() * 1e3 / 30.0;
        let stepped = w.awake();
        // asleep, the tide frozen
        let mut s = 0;
        while w.awake() > 0 && s < 600 {
            s += 1;
            set_tide(&mut g, 1.0, s, Some(0.0));
            for _ in 0..60 {
                w.step(&g);
            }
        }
        let still = |g: &mut Box3, w: &mut Liquids, s: i64, a: f64| {
            set_tide(g, 1.0, s, Some(a));
            let t = Instant::now();
            w.step(&*g);
            t.elapsed().as_secs_f64() * 1e3
        };
        let quiet_ms = still(&mut g, &mut w, s + 1, 0.0);
        let relaid_ms = still(&mut g, &mut w, s + 2, std::f64::consts::FRAC_PI_4);
        println!("{{\"stored\":{},\"awake_after_30\":{stepped},\"step_awake_ms\":{awake_ms:.2},\"asleep_after_s\":{s},\"relay_unmoved_ms\":{quiet_ms:.2},\"relay_all_ms\":{relaid_ms:.2},\"awake_after\":{}}}", w.stored(), w.awake());
    }
}
