//! The huge factory (ADR 0607, the developer, 2026-12-23: "I want to feel an impact of huge factories"): `/start factory` stands one that turns ore into
//! rockets and launches them, to walk through and to measure by (the server's `factory=1` run). Nothing in it is laid out by hand: from
//! what it must make a minute (`GOALS`) the recipes say what each step needs and how many machines that takes (`plan`), each step becomes a
//! piece of floor with its machines, belts and chests (`Piece`), and the pieces are set beside aisles in the order the goods go (`build`).
//! So a new price or speed in the data makes another factory, and the plan says how big a sensible one is.
//! - Ore goes by belt from a pit through its mill, its washing and its melting; a step of many machines is a row on one belt, sorters
//!   feeding each machine, one belt behind them taking away what they make.
//! - Everything else is brought by cargo robots from supply chests to request chests.
//! shortcut: what no belt or robot can bring yet comes out of full silos (`OUTSIDE`): buckets of oil and water, what an arc furnace makes (it
//! needs a water loop), chips (a chip fab needs a pump and a clean room).
use crate::blocks::{AIR, BLOCKS};
use crate::items::{Slot, Stack, CHEST_SLOTS, ITEMS};
use crate::power::{Kind, MACHINES};
use crate::recipes::{Work, RECIPES};
use crate::robots::ASKS;
use crate::starts::Camp;
use glam::IVec3;
use std::collections::{BTreeMap, HashMap, HashSet};

/// What it makes a minute at size 1 (taste defaults): a rocket with its satellite and propellant, a small ship's parts every ten minutes and
/// half its fuel every two. (The ship's parts lie ready in chests: once those are full their steps rest until someone builds.)
pub const GOALS: [(&str, f64); 8] = [
    ("carrier rocket", 1.0),
    ("survey satellite", 1.0),
    ("propellant canister", 31.0),
    ("ship engine", 0.1),
    ("fuel tank", 2.3),
    ("ship hull", 3.5),
    ("cockpit", 0.1),
    ("landing strut", 0.4),
];
/// Dug in its pits, each with what a mill, a washing and a melting make of it, as far as it goes by belt.
const PITS: [(&str, &[&str]); 6] = [
    ("hematite", &["crushed hematite", "iron concentrate", "iron ingot"]),
    ("hematite", &["crushed hematite", "iron concentrate", "iron ingot"]),
    ("chalcopyrite", &["crushed chalcopyrite", "copper concentrate", "copper ingot"]),
    ("bauxite", &["crushed bauxite", "alumina"]),
    ("coal", &["coke"]),
    ("coal", &["coke"]),
];
/// Brought from outside, in silos.
const OUTSIDE: [&str; 15] = [
    "naphtha", "diesel", "lubricant", "sulfuric acid", "graphite", "chip", "silicon", "solder", "glass", "cryolite", "latex", "planks", "plant fibre", "coal lump", "log",
];
/// The machines, the better first: where several can make a thing the first that can does.
const BEST: [&str; 19] = [
    "rocket works", "machine works", "induction furnace", "machining centre", "hydraulic press", "extruder", "flotation cell", "ball mill", "cryocooler", "autoclave",
    "aluminium smelter", "refinery column", "electrolyser", "arc welder", "lathe", "sawmill", "chemical reactor", "electric furnace", "industrial assembler",
];
/// Where the first machine's recipe is not the one meant: the thing made, and an input it must have.
const OF: [(&str, &str); 6] = [
    ("plastic", "planks"),
    ("copper cable", "plastic"),
    ("ball bearing", "lubricant"),
    ("copper concentrate", "crushed chalcopyrite"),
    ("empty tank", "iron plate"),
    ("rubber", "latex"),
];
/// Machines over what the plan needs, so a step catches up.
const SPARE: f64 = 1.15;
/// A step of this many machines or more, one or two inputs and one output, is a row on a belt.
const ROW: usize = 3;
/// The floor's side along y, the aisles between bands of pieces, the avenue through the middle, and the free cells between two pieces.
const WIDE: i32 = 124;
const AISLE: i32 = 3;
const AVENUE: i32 = 5;
const APART: i32 = 2;
/// The pits' floor along x: the way round them and the pit itself.
const PIT: i32 = 9;
const PIT_DEEP: i32 = 48;
/// A robot station every so many cells each way (it reaches 32 m), and the robots in each.
const STATIONS: i32 = 28;
const ROBOTS: u16 = 100;
/// How uneven the ground under it may be, blocks: it is cut and filled level.
const ROUGH: i32 = 32;
/// The lookout the player starts on: its height.
const DECK: i32 = 9;

fn item(n: &str) -> u16 {
    ITEMS.named(n).unwrap_or_else(|| panic!("the factory: no item '{n}'"))
}

/// A step: what is worked, in what machine, how many of them, and how busy the plan has them all together (machines' worth of work).
pub struct Step {
    pub makes: u16,
    pub work: &'static Work,
    /// The furnace block, or of a multiblock its interface.
    pub machine: u16,
    /// The recipe set in an assembler.
    pub choice: Option<String>,
    pub busy: f64,
    pub count: usize,
}

pub struct Plan {
    /// The steps, each after those that make what it takes.
    pub steps: Vec<Step>,
    /// How many of each thing are made or brought a minute.
    pub flow: BTreeMap<u16, f64>,
}

/// The way `it` is made here: the work, the furnace block, and an assembler's recipe.
fn way(it: u16) -> (&'static Work, u16, Option<String>) {
    let must = OF.iter().find(|o| item(o.0) == it).map(|o| item(o.1));
    let fits = |w: &Work| w.out.0 == it && !w.crucible && w.mould.is_none() && w.leaves.is_none() && must.is_none_or(|m| w.inputs().any(|i| i.0 == m));
    let own = RECIPES.works.iter().filter(|w| !w.assembled && fits(w)).filter_map(|w| {
        let m = w.machine.unwrap_or(BLOCKS.id("electric furnace"));
        (w.heat <= RECIPES.furnace(m)?.top).then_some((w, m, None))
    });
    let mut names: Vec<&String> = RECIPES.assembly.keys().collect();
    names.sort_unstable();
    let set = names.into_iter().flat_map(|n| RECIPES.assembly[n].iter().filter(|w| fits(w)).take(1).map(move |w| (w, BLOCKS.id("industrial assembler"), Some(n.clone()))));
    let rank = |m: u16| BEST.iter().position(|b| BLOCKS.id(b) == m);
    own.chain(set).filter(|w| rank(w.1).is_some()).min_by_key(|w| rank(w.1)).unwrap_or_else(|| panic!("the factory: nothing here makes '{}'", ITEMS.name(it)))
}

/// What it takes to make `size` times the goals.
pub fn plan(size: f64) -> Plan {
    let dug = PITS.map(|p| BLOCKS.id(p.0)).map(|m| crate::edit::yields(m).map_or_else(|| BLOCKS.get(m).and_then(|d| d.rubble.or(d.drops)).unwrap_or(m), |y| y.0));
    let raw = |i: u16| dug.contains(&i) || OUTSIDE.iter().any(|o| item(o) == i);
    type Way = (&'static Work, u16, Option<String>);
    fn after(it: u16, raw: &impl Fn(u16) -> bool, seen: &mut HashSet<u16>, out: &mut Vec<(u16, Way)>) {
        if raw(it) || !seen.insert(it) {
            return;
        }
        let w = way(it);
        w.0.inputs().for_each(|i| after(i.0, raw, seen, out));
        out.push((it, w));
    }
    let (mut seen, mut order) = (HashSet::new(), Vec::new());
    GOALS.iter().for_each(|g| after(item(g.0), &raw, &mut seen, &mut order));
    let mut flow: BTreeMap<u16, f64> = GOALS.iter().map(|g| (item(g.0), g.1 * size)).collect();
    let mut steps: Vec<Step> = Vec::new();
    for (makes, (work, m, choice)) in order.into_iter().rev() {
        let makes_a_minute = flow[&makes] / work.out.1 as f64;
        for (i, n) in work.inputs() {
            *flow.entry(i).or_default() += makes_a_minute * n as f64;
        }
        let busy = makes_a_minute / 60.0 * work.secs as f64 / RECIPES.furnace(m).map_or(1.0, |f| f.speed) as f64;
        let stands = crate::multiblocks::formed(m).map_or(m, |p| p.cells[0].1[0].placed(0));
        steps.push(Step { makes, work, machine: stands, choice, busy, count: (busy * SPARE).ceil().max(1.0) as usize });
    }
    steps.reverse();
    Plan { steps, flow }
}

impl Plan {
    pub fn machines(&self) -> usize {
        self.steps.iter().map(|s| s.count).sum()
    }

    /// W the machines draw together with all at work.
    pub fn watts(&self) -> f64 {
        self.steps.iter().map(|s| s.count as f64 * watts(s.machine)).sum()
    }

    fn step(&self, makes: u16) -> &Step {
        self.steps.iter().find(|s| s.makes == makes).expect("a step of the plan")
    }

    /// How many a minute go in and out of its steps, all together: what the belts and robots have to move.
    pub fn moved(&self) -> f64 {
        self.flow.values().sum()
    }
}

fn watts(m: u16) -> f64 {
    let m = crate::multiblocks::heart(m).map_or(m, |(p, ..)| p.cells[0].1[0].formed(0));
    MACHINES.of(m).map_or(0.0, |r| match r.kind {
        Kind::Use { watts, .. } | Kind::Dynamo { watts } => watts,
        _ => 0.0,
    })
}

/// A piece of the factory, its cells from its own corner; a cable of its own in the floor under it (z -1) reaches x 0 at `port`.
#[derive(Default)]
struct Piece {
    name: String,
    size: [i32; 2],
    cells: HashMap<IVec3, u16>,
    chests: Vec<(IVec3, Vec<Slot>)>,
    loads: Vec<(IVec3, Vec<Slot>)>,
    choices: Vec<(IVec3, String)>,
    port: i32,
}

struct Ids {
    cable: u16,
    belt: [u16; 4],
    sorter: u16,
    supply: u16,
    request: u16,
    silo: u16,
}

fn ids() -> Ids {
    let id = |n: &str| BLOCKS.id(n);
    Ids { cable: id("superconducting cable"), belt: [id("conveyor"), id("conveyor 1"), id("conveyor 2"), id("conveyor 3")], sorter: id("sorter"), supply: id("supply chest"), request: id("request chest"), silo: id("silo") }
}

pub(crate) const EAST: usize = 0;
pub(crate) const NORTH: usize = 1;
pub(crate) const WEST: usize = 2;
pub(crate) const SOUTH: usize = 3;

/// The machine `m` (a multiblock by its interface) from its lowest corner, and where its heart is.
pub(crate) fn machine(m: u16) -> (Vec<(IVec3, u16)>, IVec3, IVec3) {
    let Some((p, ..)) = crate::multiblocks::heart(m) else { return (vec![(IVec3::ZERO, m)], IVec3::ZERO, IVec3::ONE) };
    let lo = p.cells(0).fold(IVec3::MAX, |lo, c| lo.min(c.0));
    let cells: Vec<_> = p.cells(0).map(|(d, ps)| (d - lo, ps[0].placed(0))).collect();
    let size = cells.iter().fold(IVec3::ZERO, |s, c| s.max(c.0 + IVec3::ONE));
    (cells, -lo, size)
}

/// `n` of `it` in as many stacks as they take, `room` at the most, in a chest's slots.
fn stocked(it: u16, n: f64, room: usize, slots: &mut [Slot]) {
    let full = ITEMS.stack(it);
    let mut n = (n.ceil() as u32).min(room as u32 * full as u32);
    for s in slots.iter_mut().filter(|s| s.is_none()).take(room) {
        if n == 0 {
            return;
        }
        let k = n.min(full as u32) as u16;
        *s = Some(Stack::new(it, k));
        n -= k as u32;
    }
}

impl Piece {
    fn put(&mut self, x: i32, y: i32, z: i32, m: u16) {
        let was = self.cells.insert(IVec3::new(x, y, z), m);
        assert!(was.is_none_or(|w| w == m), "{}: two things at {x}, {y}, {z}", self.name);
        self.size = [self.size[0].max(x + 1), self.size[1].max(y + 1)];
    }

    /// A belt or a sorter with its cable under it.
    fn run(&mut self, x: i32, y: i32, m: u16) {
        self.put(x, y, 0, m);
        self.put(x, y, -1, ids().cable);
    }

    /// A chest that asks for `n` stacks of each of `of`, with them in it.
    fn asks(&mut self, x: i32, y: i32, of: &[(u16, u16)]) {
        self.put(x, y, 0, ids().request);
        let mut slots: Vec<Slot> = vec![None; CHEST_SLOTS];
        for (k, &(it, n)) in of.iter().enumerate() {
            slots[k] = Some(Stack::new(it, n.min(ITEMS.stack(it))));
            stocked(it, n as f64 * ITEMS.stack(it) as f64, n as usize, &mut slots[ASKS..]);
        }
        self.chests.push((IVec3::new(x, y, 0), slots));
    }

    /// A chest the robots take `it` from, all but full: the factory has run a while, and what is made is what is used from the first minute on.
    fn gives(&mut self, x: i32, y: i32, it: u16) {
        self.put(x, y, 0, ids().supply);
        let mut slots = vec![None; CHEST_SLOTS];
        stocked(it, f64::MAX, CHEST_SLOTS - 1, &mut slots);
        self.chests.push((IVec3::new(x, y, 0), slots));
    }

    /// The machine of step `s` with its corner at `x`, `y`; where its heart is, and its sides.
    fn stand(&mut self, x: i32, y: i32, s: &Step) -> (IVec3, IVec3) {
        let (cells, heart, size) = machine(s.machine);
        for (d, m) in cells {
            self.put(x + d.x, y + d.y, d.z, m);
        }
        let at = IVec3::new(x, y, 0) + heart;
        if let Some(c) = &s.choice {
            self.choices.push((at, c.clone()));
        }
        (at, size)
    }

    /// The machines of `s` in a row along a belt at `y` that comes in at `x`: a sorter before each, and behind them a belt that takes what they
    /// make. Where that belt goes on: the cell after its last.
    fn row(&mut self, x: i32, y: i32, s: &Step) -> (i32, i32) {
        let i = ids();
        let (_, _, size) = machine(s.machine);
        let step = size.x + if size.x == 1 { 1 } else { 0 };
        let end = x + step * s.count as i32;
        for k in 0..s.count as i32 {
            let mx = x + k * step;
            self.stand(mx, y + 1, s);
            for dx in 0..step {
                self.run(mx + dx, y, if dx == 0 { i.sorter } else { i.belt[EAST] });
                self.run(mx + dx, y + size.y + 2, i.belt[EAST]);
            }
            self.run(mx, y + size.y + 1, i.belt[NORTH]);
            // (its power, and the way over to the other belt's, under the machine)
            for dy in 1..=size.y {
                self.put(mx, y + dy, -1, i.cable);
            }
        }
        (end, y + size.y + 2)
    }

    /// A belt along x from `a` up to but without `b`.
    fn along(&mut self, a: i32, b: i32, y: i32) {
        (a..b).for_each(|x| self.run(x, y, ids().belt[EAST]));
    }

    /// The end of a belt at `x`, `y`: some supply chests of `it`, a sorter before each but the last to share it out.
    fn shared_out(&mut self, x: i32, y: i32, it: u16, chests: i32) {
        for k in 0..chests - 1 {
            self.run(x + 2 * k, y, ids().sorter);
            self.gives(x + 2 * k, y + 1, it);
            self.run(x + 2 * k + 1, y, ids().belt[EAST]);
        }
        self.gives(x + 2 * (chests - 1), y, it);
    }
}

fn name(it: u16) -> String {
    let mut s = ITEMS.name(it).to_string();
    s[..1].make_ascii_uppercase();
    s.truncate(crate::signs::WIDTH);
    s
}

/// How many chests share out `a` things a minute (a chest holds some minutes of it).
fn outs(a: f64) -> i32 {
    (a / 60.0).ceil().clamp(1.0, 4.0) as i32
}

/// A quarry and the belt from it through its steps to the chests the robots take from; the pit itself is dug at `x` -`PIT`.
fn chain(through: &[&str], plan: &Plan, of: usize) -> Piece {
    let mut p = Piece { name: name(item(through[through.len() - 1])), port: PIT / 2, ..Piece::default() };
    let mid = PIT / 2;
    p.put(0, mid, 0, BLOCKS.id("quarry 2"));
    // (its 40 kW heat it: with none of these it digs at a quarter of its speed)
    [(-1, 0), (1, 0), (0, 1)].iter().for_each(|&(y, z)| p.put(0, mid + y, z, BLOCKS.id("ammonia radiator")));
    p.put(0, mid, -1, ids().cable);
    p.put(1, mid, 0, BLOCKS.id("chest"));
    p.put(1, mid, -1, ids().cable);
    let (mut x, mut y) = (2, mid);
    for n in through {
        let s = plan.step(item(n));
        let s = Step { count: s.count.div_ceil(of), choice: None, ..*s };
        p.along(x, x + 2, y);
        (x, y) = p.row(x + 2, y, &s);
    }
    let it = item(through[through.len() - 1]);
    let a = plan.flow[&it] / of as f64;
    p.shared_out(x, y, it, outs(a));
    p
}

/// A step of many machines as a row, its one or two things from request chests, a lane each.
fn row(s: &Step, plan: &Plan) -> Piece {
    let mut p = Piece { name: name(s.makes), ..Piece::default() };
    let belt = ids().belt;
    let ins: Vec<(u16, u16)> = s.work.inputs().collect();
    let a_minute = plan.flow[&s.makes] / s.work.out.1 as f64;
    let ask = |(it, n): (u16, u16)| (it, ((a_minute * n as f64 / ITEMS.stack(it) as f64).ceil() as u16 + 1).clamp(2, 6));
    let y = if ins.len() == 2 { 2 } else { 0 };
    p.port = y;
    p.put(0, y, -1, ids().cable);
    if ins.len() == 2 {
        p.asks(1, 0, &[ask(ins[0])]);
        p.run(1, 1, belt[NORTH]);
        p.asks(1, 4, &[ask(ins[1])]);
        p.run(1, 3, belt[SOUTH]);
    } else {
        p.asks(0, 0, &[ask(ins[0])]);
    }
    p.along(1, 3, y);
    let (x, y) = p.row(3, y, s);
    let a = plan.flow[&s.makes];
    p.shared_out(x, y, s.makes, outs(a));
    p
}

/// `count` of a step's machines side by side, each with a request chest before it and a supply chest behind.
fn cells(s: &Step, count: usize, plan: &Plan) -> Piece {
    let mut p = Piece { name: name(s.makes), ..Piece::default() };
    let i = ids();
    let (_, heart, size) = machine(s.machine);
    let asks: Vec<(u16, u16)> = s.work.inputs().map(|(it, n)| (it, (4 * n).div_ceil(ITEMS.stack(it)).clamp(1, 2))).collect();
    for k in 0..count as i32 {
        let y = k * (size.y + 1);
        let (at, _) = p.stand(2, y, s);
        p.asks(0, at.y, &asks);
        p.run(1, at.y, i.belt[EAST]);
        p.run(2 + size.x, at.y, i.belt[EAST]);
        p.gives(3 + size.x, at.y, s.makes);
        (0..2 + size.x).for_each(|x| p.put(x, at.y, -1, i.cable));
        if k > 0 {
            (at.y - size.y - 1..=at.y).for_each(|y| p.put(1, y, -1, i.cable));
        }
    }
    p.port = heart.y;
    p
}

/// Silos of what comes from outside, a belt from each to a chest for the robots.
fn silos(plan: &Plan) -> Piece {
    let mut p = Piece { name: "Goods from afar".into(), ..Piece::default() };
    let i = ids();
    let mut y = 0;
    for it in OUTSIDE.iter().map(|o| item(o)).filter(|it| plan.flow.contains_key(it)) {
        for _ in 0..outs(plan.flow[&it]) {
            p.put(1, y, 0, i.silo);
            let mut slots = vec![None; CHEST_SLOTS];
            slots[0] = Some(Stack { n: 8192, ..Stack::new(it, 1) });
            p.chests.push((IVec3::new(1, y, 0), slots));
            // (a tile for the funnel out of the silo and one for the funnel into the chest)
            p.along(2, 4, y);
            p.gives(4, y, it);
            (0..2).for_each(|x| p.put(x, y, -1, i.cable));
            if y > 0 {
                (y - 2..=y).for_each(|y| p.put(0, y, -1, i.cable));
            }
            y += 2;
        }
    }
    p
}

/// A chest that asks for something, and a belt from it into `to`.
fn sink(what: &str, to: u16, asks: &[(&str, u16)]) -> Piece {
    let mut p = Piece { name: what.into(), ..Piece::default() };
    p.asks(0, 0, &asks.iter().map(|a| (item(a.0), a.1)).collect::<Vec<_>>());
    p.put(0, 0, -1, ids().cable);
    p.along(1, 3, 0);
    p.put(3, 0, 0, to);
    p
}

/// A launch pad: rockets, satellites and `fuel` stacks of propellant, each by a belt of its own on its own side of the gantry (on one belt whatever
/// the gantry has enough of stops what it still lacks).
fn pad(fuel: u16) -> Piece {
    let mut p = Piece { name: "Launch pad".into(), port: 2, ..Piece::default() };
    let belt = ids().belt;
    for (y, what, n) in [(0, "survey satellite", 1), (2, crate::orbit::ROCKET, 1), (4, crate::orbit::FUEL, fuel)] {
        p.asks(0, y, &[(item(what), n)]);
        p.along(1, 4, y);
    }
    (0..5).for_each(|y| p.put(0, y, -1, ids().cable));
    [(0, NORTH), (1, NORTH), (3, SOUTH), (4, SOUTH)].iter().for_each(|&(y, way)| p.run(4, y, belt[way]));
    p.put(4, 2, 0, BLOCKS.id("launch gantry"));
    p
}

/// Fusion reactors with their fuel, enough for `needs` W, a few in a row.
fn reactors(needs: f64) -> Vec<Piece> {
    let m = BLOCKS.id("fusion reactor interface");
    let n = (needs / watts(m)).ceil() as i32;
    (0..n).step_by(6).map(|k| reactor_row(m, (n - k).min(6))).collect()
}

fn reactor_row(m: u16, n: i32) -> Piece {
    let mut p = Piece { name: "Fusion power".into(), port: 2, ..Piece::default() };
    let (body, heart, size) = machine(m);
    let mut slots = crate::furnace::Furnace::default().slots;
    slots[crate::furnace::IN] = Some(Stack::new(item("fusion cell"), 60));
    for k in 0..n {
        let y = k * (size.y + 2);
        body.iter().for_each(|(d, m)| p.put(1 + d.x, y + d.y, d.z, *m));
        p.loads.push((IVec3::new(1, y, 0) + heart, slots.clone()));
        (0..2).for_each(|x| p.put(x, y + 2, -1, ids().cable));
        if k > 0 {
            (y - size.y..=y + 2).for_each(|y| p.put(0, y, -1, ids().cable));
        }
    }
    p
}

/// The funnels (ADR 0613) `cells` need: over each belt's start behind a chest or silo one that takes out, over its end before one that puts in.
pub(crate) fn funnels(cells: &[(IVec3, u16)]) -> Vec<(IVec3, u16)> {
    let at: HashMap<IVec3, u16> = cells.iter().copied().collect();
    let stores = |d: IVec3| at.get(&d).is_some_and(|m| crate::belt::stores(*m));
    let ends = cells.iter().filter_map(|&(b, m)| Some((b, crate::belt::runs(m)?))).flat_map(|(b, d)| [(b, -d, false), (b, d, true)]);
    ends.filter(|(b, back, _)| stores(*b + *back)).map(|(b, back, fills)| (b + IVec3::Z, crate::belt::funnel_block(back, fills))).collect()
}

/// The factory at `size` times its goals, as a camp the server stands.
pub fn build(size: f64, kept: &[Stack]) -> Camp {
    let plan = plan(size);
    let i = ids();
    let mut c = Camp { floor: BLOCKS.id("asphalt"), ..Camp::default() };
    let chained: HashSet<u16> = PITS.iter().flat_map(|p| p.1).map(|n| item(n)).collect();
    // each size of its own set of pits: a pit feeds one belt
    let sets = size.ceil().max(1.0) as usize;
    let mut chains: Vec<(u16, Piece)> = Vec::new();
    for (ore, through) in PITS.iter().cycle().take(PITS.len() * sets) {
        let same = PITS.iter().filter(|p| p.0 == *ore).count() * sets;
        chains.push((BLOCKS.id(ore), chain(through, &plan, same)));
    }
    let mut pieces: Vec<Piece> = vec![silos(&plan)];
    for s in plan.steps.iter().filter(|s| !chained.contains(&s.makes)) {
        let ins = s.work.inputs().count();
        if s.count >= ROW && ins <= 2 && s.work.also.is_empty() {
            pieces.push(row(s, &plan));
            continue;
        }
        // (as many side by side as fit between the wall and the avenue)
        let most = ((WIDE - AVENUE) / 2 - 3) / (machine(s.machine).2.y + 1);
        pieces.extend((0..s.count).step_by(most as usize).map(|k| cells(s, (s.count - k).min(most as usize), &plan)));
    }
    // (the propellant goes on into silos, as ships would take it; a silo of hulls would swallow all the metal, an industrial assembler makes 120 a minute)
    pieces.extend((0..sets).map(|_| sink("Ship propellant", i.silo, &[(crate::orbit::FUEL, 4)])));
    let mut parts = Piece { name: "Ship parts".into(), ..Piece::default() };
    for (k, (n, stacks)) in [("ship hull", 4), ("fuel tank", 3), ("ship engine", 2), ("landing strut", 1), ("cockpit", 1)].into_iter().enumerate() {
        parts.asks(0, 2 * k as i32, &[(item(n), stacks)]);
    }
    (0..=8).for_each(|y| parts.put(0, y, -1, i.cable));
    pieces.push(parts);
    let area = (WIDE * 160) as f64 * sets as f64;
    let stations = area / (STATIONS * STATIONS) as f64;
    // (spread through the floor, or one cable carries it all and melts)
    let power = reactors((plan.watts() + stations * watts(BLOCKS.id("robot station")) + PITS.len() as f64 * sets as f64 * 40_000.0 + 50_000.0) * 1.1);
    let every = pieces.len() / power.len();
    power.into_iter().enumerate().for_each(|(k, p)| pieces.insert(k * (every + 1), p));
    let gantries = (GOALS[0].1 * size * 0.75).ceil() as usize;
    let fuel = crate::orbit::payload(item("survey satellite")).map_or(8, |p| p.fuel) as u16;
    let pads = (0..gantries).map(|_| pad(fuel.div_ceil(16) + 1));

    // the pits first, behind the lookout; then the bands
    let first = 8;
    let mut x = first + PIT + 2;
    let set = |c: &mut Camp, p: Piece, at: IVec3, pit: bool, taken: &mut HashSet<IVec3>| {
        for (d, m) in &p.cells {
            assert!(taken.insert(at + *d), "{}: over another piece at {}", p.name, at + *d);
            c.cells.push((at + *d, *m));
        }
        c.chests.extend(p.chests.into_iter().map(|(d, s)| (at + d, s)));
        c.loads.extend(p.loads.into_iter().map(|(d, s)| (at + d, s)));
        c.choices.extend(p.choices.into_iter().map(|(d, s)| (at + d, s)));
        // (its sign stands before it in the aisle, off its cables)
        c.signs.push((at + IVec3::new(if pit { 0 } else { -1 }, p.port.max(1) - 1, 0), p.name));
        (at.y + p.port, p.size)
    };
    let mut taken: HashSet<IVec3> = HashSet::new();
    let mut ports: Vec<(i32, i32)> = Vec::new();
    let mid = WIDE / 2;
    let (low, high) = (mid - AVENUE / 2 - 1, mid + AVENUE / 2 + 1);
    // each band: pieces side by side along y, below the avenue and then over it, until one does not fit
    let mut rest: std::collections::VecDeque<(Option<u16>, Piece)> = chains.into_iter().map(|(m, p)| (Some(m), p)).chain(pieces.into_iter().map(|p| (None, p))).collect();
    while !rest.is_empty() {
        let pits = rest.iter().any(|r| r.0.is_some());
        let mut deep = 0;
        for (from, to) in [(1, low), (high, WIDE - 1)] {
            let mut y = from;
            // (the first that fits, so a long one leaves no hole)
            while let Some(k) = rest.iter().position(|r| r.0.is_some() == pits && y + r.1.size[1].max(if pits { PIT + 1 } else { 0 }) <= to) {
                let (ore, p) = rest.remove(k).unwrap();
                let at = IVec3::new(x, y, 0);
                let wide = p.size[1].max(if ore.is_some() { PIT + 1 } else { 0 });
                if let Some(m) = ore {
                    for d in 0..PIT_DEEP {
                        c.cells.extend((0..PIT * PIT).map(|k| (IVec3::new(x - PIT + k / PIT, y + k % PIT, -1 - d), m)));
                    }
                    taken.extend((0..PIT * PIT).map(|k| IVec3::new(x - PIT + k / PIT, y + k % PIT, -1)));
                }
                let (port, size) = set(&mut c, p, at, pits, &mut taken);
                // (a pit's line behind its machine, out of the hole)
                ports.push((if pits { x + 2 } else { x }, port));
                deep = deep.max(size[0]);
                y += wide + APART;
            }
        }
        assert!(deep > 0, "a piece wider than half the floor: {:?}", rest.iter().map(|r| (&r.1.name, r.1.size)).collect::<Vec<_>>());
        x += deep + AISLE + if rest.iter().any(|r| r.0.is_some()) { PIT + 2 } else { 0 };
    }
    // the launch pads at the back, far apart
    let (n, back) = (pads.len() as i32, x + 4);
    for (k, p) in pads.enumerate() {
        let at = IVec3::new(back, WIDE * (2 * k as i32 + 1) / (2 * n), 0);
        for d in (0..49).map(|d| IVec3::new(at.x + d / 7, at.y - 3 + d % 7, -1)) {
            if !p.cells.contains_key(&(d - at)) && taken.insert(d) {
                c.cells.push((d, BLOCKS.id("launch pad")));
            }
        }
        let (port, _) = set(&mut c, p, at, false, &mut taken);
        ports.push((at.x, port));
    }
    c.size = [back + 12, WIDE];

    // the cables under the floor: a line along each band's front, one under the avenue that joins them, and up to each piece
    let mut wire: HashSet<IVec3> = HashSet::new();
    let bands: std::collections::BTreeSet<i32> = ports.iter().map(|p| p.0).collect();
    for &b in &bands {
        let ys = ports.iter().filter(|p| p.0 == b).map(|p| p.1).chain([mid]);
        let (lo, hi) = (ys.clone().min().unwrap(), ys.max().unwrap());
        wire.extend((lo..=hi).map(|y| IVec3::new(b - 1, y, -2)));
    }
    wire.extend((*bands.first().unwrap() - 1..=*bands.last().unwrap()).map(|x| IVec3::new(x, mid, -2)));
    wire.extend(ports.iter().flat_map(|&(x, y)| [IVec3::new(x - 1, y, -2), IVec3::new(x - 1, y, -1)]));
    // robot stations where there is room, `STATIONS` apart: on each band's front, and between the lines of a deep one, over a spur of its cable
    let robot = Some(Stack::new(item("cargo robot"), ITEMS.stack(item("cargo robot"))));
    let station = BLOCKS.id("robot station");
    let fronts: Vec<i32> = bands.iter().copied().chain([c.size[0]]).collect();
    let spots = fronts.windows(2).flat_map(|w| (w[0]..).step_by(STATIONS as usize).take_while(move |x| *x == w[0] || *x < w[1] - STATIONS / 2).map(move |x| (w[0], x)));
    for (b, sx) in spots {
        for gy in (0..WIDE / STATIONS + 1).map(|k| 6 + k * STATIONS).filter(|y| *y < WIDE - 1) {
            // (narrow bands share theirs)
            if c.stations.iter().any(|s| (s.x - sx).abs() < STATIONS / 2 && (s.y - gy).abs() < STATIONS / 2) {
                continue;
            }
            let free = |y: &i32| !taken.contains(&IVec3::new(sx - 2, *y, 0)) && !taken.contains(&IVec3::new(sx - 2, *y, -1));
            let Some(y) = (0..STATIONS).flat_map(|k| [gy + k, gy - k]).filter(|y| (1..WIDE - 1).contains(y) && (y - mid).abs() > AVENUE / 2 + 1).find(free) else { continue };
            let at = IVec3::new(sx - 2, y, 0);
            if !taken.insert(at) {
                continue;
            }
            c.cells.push((at, station));
            let mut slots = vec![None; CHEST_SLOTS];
            slots.iter_mut().take((ROBOTS / ITEMS.stack(item("cargo robot"))) as usize).for_each(|s| *s = robot);
            c.chests.push((at, slots));
            c.stations.push(at);
            wire.extend([at - IVec3::Z, at - IVec3::Z * 2]);
            let (lo, hi) = (y.min(mid), y.max(mid));
            wire.extend((lo..=hi).map(|y| IVec3::new(b - 1, y, -2)).chain((b - 1..sx - 2).map(|x| IVec3::new(x, y, -2))));
        }
    }
    let wire: Vec<IVec3> = wire.into_iter().filter(|d| !taken.contains(d)).collect();
    taken.extend(&wire);
    c.cells.extend(wire.into_iter().map(|d| (d, i.cable)));
    // signs on the floor, lamps in the aisles
    let sign = BLOCKS.id("wooden sign");
    c.signs.retain(|(d, _)| taken.insert(*d));
    c.cells.extend(c.signs.iter().map(|(d, _)| (*d, sign)));
    let lamp = BLOCKS.id("lamp");
    for x in (4..c.size[0]).step_by(12) {
        for y in [low + 1, high - 1] {
            let d = IVec3::new(x, y, -1);
            if taken.insert(d) {
                c.cells.push((d, lamp));
            }
        }
    }
    // the lookout: a steel deck before the pits with a stair down to the avenue
    let steel = BLOCKS.id("steel");
    for (x, y) in (0..5).flat_map(|x| (mid - 4..=mid + 4).map(move |y| (x, y))) {
        c.cells.push((IVec3::new(x, y, DECK - 1), steel));
        if (x == 0 || x == 4) && (y - mid).abs() == 4 {
            c.cells.extend((0..DECK - 1).map(|z| (IVec3::new(x, y, z), steel)));
        }
        if x == 0 && (y - mid).abs() < 4 || (y - mid).abs() == 4 {
            c.cells.push((IVec3::new(x, y, DECK), BLOCKS.id("iron railing")));
        }
    }
    for k in 0..DECK - 1 {
        c.cells.extend((mid - 1..=mid + 1).flat_map(|y| (0..DECK - 1 - k).map(move |z| (IVec3::new(5 + k, y, z), steel))));
    }
    c.cells.extend(funnels(&c.cells));
    // (what the player had, on the deck beside them)
    for (k, v) in kept.chunks(CHEST_SLOTS).enumerate() {
        let at = IVec3::new(1 + k as i32 / 7, mid - 3 + k as i32 % 7, DECK);
        c.cells.push((at, BLOCKS.id("chest")));
        c.chests.push((at, v.iter().copied().map(Some).chain(std::iter::repeat(None)).take(CHEST_SLOTS).collect()));
    }
    c.stand = IVec3::new(3, mid, DECK);
    c.rough = ROUGH;
    c.cells.retain(|c| c.1 != AIR);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The plan makes its goals of what is dug and brought alone, in whole machines that are never too few.
    #[test]
    fn the_plan_has_machines_enough_for_every_step() {
        let p = plan(1.0);
        println!("{} machines in {} steps, {:.0} of them busy, {:.0} kW, {:.0} things a minute moved", p.machines(), p.steps.len(), p.steps.iter().map(|s| s.busy).sum::<f64>(), p.watts() / 1e3, p.moved());
        for s in &p.steps {
            println!("  {:>3} {:<26} {:<24} busy {:.2}, {:.1} a minute", s.count, BLOCKS.get(s.machine).unwrap().name, ITEMS.name(s.makes), s.busy, p.flow[&s.makes]);
            assert!(s.count as f64 >= s.busy - 1e-6);
            let before = |i: u16| p.steps.iter().position(|o| o.makes == i).is_none_or(|k| k < p.steps.iter().position(|o| o.makes == s.makes).unwrap());
            assert!(s.work.inputs().all(|i| before(i.0)), "{}: made after what it takes", ITEMS.name(s.makes));
        }
        // twice the goals: twice the work
        let busy = |p: &Plan| p.steps.iter().map(|s| s.busy).sum::<f64>();
        assert!((busy(&plan(2.0)) / busy(&p) - 2.0).abs() < 1e-6);
    }

    /// Each block has a cell of its own inside the floor, each chest and load stands on its block, and all of it hangs on one cable.
    #[test]
    fn the_factory_is_one_connected_floor() {
        for size in [0.2, 1.0, 2.0, 3.0] {
            let had = vec![Stack::new(BLOCKS.id("dirt"), 1); 40];
            let c = build(size, &had);
            assert_eq!(c.chests.iter().flat_map(|c| c.1.iter().flatten()).filter(|s| s.item == had[0].item).count(), 40, "all the player had is kept");
            let at: HashMap<IVec3, u16> = c.cells.iter().copied().collect();
            println!("size {size}: {:?}, {} cells, {} chests, {} stations", c.size, c.cells.len(), c.chests.len(), c.stations.len());
            if std::env::var_os("MAP").is_some() {
                for y in 0..c.size[1] {
                    let of = |x: i32| at.get(&IVec3::new(x, y, 0)).map_or(if at.get(&IVec3::new(x, y, -1)).is_some_and(|m| BLOCKS.get(*m).unwrap().name == "launch pad") { '_' } else { ' ' }, |m| BLOCKS.get(*m).unwrap().name.chars().next().unwrap());
                    println!("{}", (0..c.size[0]).map(of).collect::<String>());
                }
            }
            assert_eq!(at.len(), c.cells.len(), "two things in a cell");
            assert!(at.keys().all(|d| (0..c.size[0]).contains(&d.x) && (0..c.size[1]).contains(&d.y)), "off its floor");
            assert!(c.chests.iter().map(|x| x.0).chain(c.choices.iter().map(|x| x.0)).chain(c.stations.iter().copied()).all(|d| at.contains_key(&d)));
            assert!((0..2).all(|z| !at.contains_key(&(c.stand + IVec3::Z * z))) && at.contains_key(&(c.stand - IVec3::Z)));
            let cable = ids().cable;
            let mut open: Vec<IVec3> = at.iter().filter(|c| *c.1 == cable).map(|c| *c.0).take(1).collect();
            let mut seen: HashSet<IVec3> = open.iter().copied().collect();
            while let Some(d) = open.pop() {
                for n in [IVec3::X, IVec3::Y, IVec3::Z].into_iter().flat_map(|s| [d + s, d - s]) {
                    if at.get(&n) == Some(&cable) && seen.insert(n) {
                        open.push(n);
                    }
                }
            }
            // the robots' stations are one network, and each of its chests is in reach of one
            let near = |a: IVec3, r: f64| c.stations.iter().copied().filter(move |b| (*b - a).as_dvec3().length() <= r);
            let (mut net, mut open): (HashSet<IVec3>, Vec<IVec3>) = (HashSet::new(), vec![c.stations[0]]);
            while let Some(a) = open.pop() {
                if net.insert(a) {
                    open.extend(near(a, 2.0 * crate::robots::REACH_M));
                }
            }
            assert_eq!(net.len(), c.stations.len(), "size {size}: one network of robots");
            let far: Vec<IVec3> = c.chests.iter().map(|c| c.0).filter(|d| [ids().supply, ids().request].contains(&at[d]) && near(*d, crate::robots::REACH_M).next().is_none()).collect();
            assert!(far.is_empty(), "size {size}: no robot reaches {far:?}");
            assert_eq!(seen.len(), at.values().filter(|m| **m == cable).count(), "every cable hangs on the others");
            let wired = |d: IVec3| [IVec3::X, IVec3::Y, IVec3::Z].into_iter().any(|s| seen.contains(&(d + s)) || seen.contains(&(d - s)));
            for (d, m) in &at {
                let own = crate::belt::runs(*m).is_some() || watts(*m) > 0.0 && crate::multiblocks::heart(*m).is_none();
                assert!(!own || wired(*d), "no power at {d}: {}", BLOCKS.get(*m).unwrap().name);
            }
        }
    }
}
