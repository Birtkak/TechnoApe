//! The conveyor (ADR 0402): a belt with a motor of its own, run by wire (ADR 0559: a machine of `data/power.toml` that does `carry`), carries who stands on it and the bodies that lie on it the way its turn
//! points. The server and its clients go by the same `World::turning`, so a player's own steps ride as the server's do.
//! The items it carries are no bodies but places along it (`Belts`): two lanes, one item every `GAP`. The server and its clients step them
//! alike; only what is put on, taken off or let past a sorter is told, and every so often all that is near.
//! shortcut: on the belt's own face of the planet; a rigid body is carried by what touches the top only.
use crate::same::Same;
use crate::blocks::BLOCKS;
use crate::items::Stack;
use crate::power::{Does, MACHINES};
use crate::shaft::{pace, LEVEL1};
use crate::world::{Block, FxMap, World};
use glam::{DVec3, IVec3};
use std::sync::LazyLock;

/// m/s at most, at full power: what a stack still stops from before a chest, and rounds a corner at. A fast conveyor's is `FAST`.
pub const MOST: f64 = 2.0;
pub const FAST: f64 = 4.0;
/// How far along the belt a stack stops, 0..1, when a chest, a machine or a rail is at its end: there the server puts it in, or it waits for a cart.
pub const STOP: f64 = 0.7;

/// The grid step belt `m` runs; None for any other block.
pub fn runs(m: u16) -> Option<IVec3> {
    // (by block id: asked of every belt every step)
    static RUNS: LazyLock<Vec<Option<IVec3>>> = LazyLock::new(|| {
        let mut v = Vec::new();
        for d in BLOCKS.placeable().filter(|d| MACHINES.of(d.id).is_some_and(|r| r.does == Some(Does::Carry))) {
            let t = crate::edit::TURNS[d.turn as usize];
            v.resize(v.len().max(d.id as usize + 1), None);
            v[d.id as usize] = Some(IVec3::new(t[0], t[1], 0));
        }
        v
    });
    RUNS.get(m as usize).copied().flatten()
}

/// Whether belt `m` is a fast conveyor.
fn fast(m: u16) -> bool {
    static IDS: LazyLock<Vec<u16>> = LazyLock::new(|| {
        let base = BLOCKS.id("fast conveyor");
        BLOCKS.placeable().filter(|d| crate::edit::turned_of(d.id) == base).map(|d| d.id).collect()
    });
    IDS.contains(&m)
}

/// The furthest a tunnel's way out is from its way in, cells: seven blocks between them.
pub const REACH: i32 = 8;

/// An end of a belt tunnel ([draft]): whether `m` is its way out; None for any other block.
pub fn tunnel(m: u16) -> Option<bool> {
    static IDS: LazyLock<Vec<(u16, bool)>> = LazyLock::new(|| {
        let of = |n: &str, out: bool| {
            let base = BLOCKS.id(n);
            BLOCKS.placeable().filter(move |d| d.upright() == base).map(move |d| (d.id, out)).collect::<Vec<_>>()
        };
        [of("belt tunnel", false), of("belt tunnel out", true)].concat()
    });
    // (asked of every belt every step: all of them lie in one run of ids)
    let (first, last) = (IDS[0].0, IDS[IDS.len() - 1].0);
    if m < first || m > last {
        return None;
    }
    IDS.iter().find(|t| t.0 == m).map(|t| t.1)
}

/// The other end of the tunnel whose end is in cell `b`, and how many cells off: the first one that runs the same way within `REACH`, with no end like
/// this one before it. None: it has none, or none stands in `b`.
pub fn other_end(world: &World, b: Block) -> Option<(Block, i32)> {
    end_from(&|c| world.block(c), b)
}

fn end_from(at: &dyn Fn(Block) -> u16, b: Block) -> Option<(Block, i32)> {
    let m = at(b);
    let (out, d) = (tunnel(m)?, runs(m)?);
    let way = if out { -d } else { d };
    for k in 1..=REACH {
        let c = Block { pos: b.pos + way * k, ..b };
        let m = at(c);
        match tunnel(m) {
            Some(o) if runs(m) == Some(d) => return (o != out).then_some((c, k)),
            _ => {}
        }
    }
    None
}

/// The cell the belt in `b`, running `d`, brings things to, and how many cells its own lanes are long: a tunnel's way in holds what is under the ground
/// up to its way out. None: a tunnel with no way out.
pub fn onto(world: &World, b: Block, d: IVec3) -> Option<(Block, i32)> {
    if tunnel(world.block(b)) == Some(false) {
        return other_end(world, b);
    }
    Some((Block { pos: b.pos + d, ..b }, 1))
}

/// The block of a tunnel's end that runs along `d`.
pub fn tunnel_block(out: bool, d: IVec3) -> u16 {
    let base = BLOCKS.id(if out { "belt tunnel out" } else { "belt tunnel" });
    BLOCKS.placeable().find(|x| x.upright() == base && turn_step(x.turn as usize) == d).map_or(base, |x| x.id)
}

/// The end of a tunnel that goes down in cell `b` for a look nearest `look` (`edit::TURNS`): the way out of one that waits for it within reach, the
/// one behind that look first; else a way in that runs along the look. `at`: what stands in a cell, or is planned there.
pub fn lay_tunnel(at: &dyn Fn(Block) -> u16, b: Block, look: usize) -> u16 {
    let waits = |d: &IVec3| {
        let from = |k: i32| Block { pos: b.pos - *d * k, ..b };
        let near = (1..=REACH).map(from).find(|c| tunnel(at(*c)).is_some() && runs(at(*c)) == Some(*d));
        near.is_some_and(|c| tunnel(at(c)) == Some(false) && end_from(at, c).is_none())
    };
    let ways = [0, 2, 1, 3].map(|k| turn_step((look + k) % 4));
    ways.iter().find(|d| waits(d)).map_or_else(|| tunnel_block(false, ways[0]), |d| tunnel_block(true, *d))
}

/// Whether the belt in cell `b` runs at `FAST`: a fast conveyor, or a sorter or a tunnel that one feeds, straight, round a corner or through others (the
/// nearest 16 are looked at, so a field of them stays cheap).
pub fn quick(world: &World, b: Block) -> bool {
    let sorts = |m: u16| BLOCKS.get(m).is_some_and(|d| !d.shows.is_empty());
    let left = |d: IVec3| IVec3::new(-d.y, d.x, 0);
    let m = world.block(b);
    let keeps = |m: u16| sorts(m) || tunnel(m).is_some();
    let Some(d) = runs(m).filter(|_| keeps(m)) else { return fast(m) };
    let mut seen = vec![(b, d)];
    let mut k = 0;
    while let Some(&(b, d)) = seen.get(k) {
        k += 1;
        // (a tunnel's ends have only what is behind them, its way out the way in)
        let end = tunnel(world.block(b));
        let ways = if end.is_some() { &[d][..] } else { &[d, left(d), -left(d)] };
        for &way in ways {
            let from = if end == Some(true) { other_end(world, b).map(|e| e.0) } else { Some(Block { pos: b.pos - way, ..b }) };
            let Some(c) = from else { continue };
            let m = world.block(c);
            let Some(r) = runs(m).filter(|_| end == Some(true) || tunnel(m) != Some(false)) else { continue };
            if r == way && fast(m) {
                return true;
            }
            // (a sorter that runs in here, or sends aside into it)
            if keeps(m) && (r == way || sorts(m) && left(r) == way) && seen.len() < 16 && seen.iter().all(|s| s.0 != c) {
                seen.push((c, r));
            }
        }
    }
    false
}

/// The pace (`shaft::pace`) a belt runs at on `share` of its power (ADR 0559): 2 m/s on nearly all of it, half that on less, still under a fifth.
/// One that runs `quick` at twice that. `was`: its pace now, kept until the share is 0.05 past a border, so a wavering supply does not flip a whole line.
pub fn level(share: f32, was: u8, quick: bool) -> u8 {
    let more = quick as u8;
    let was = was.saturating_sub(more);
    let border = |s: f32, l: u8| if was >= l { s - 0.05 } else { s };
    match share {
        s if s >= border(0.9, LEVEL1 + 1) => LEVEL1 + 1 + more,
        s if s >= border(0.2, LEVEL1) => LEVEL1 + more,
        _ => 0,
    }
}

/// Laying a line by holding the place button (ADR 0559): from cell `p`, laid along `way` so far (None: just begun), towards the cell aimed at `t`,
/// the way its next belt goes, or None while the aim is still on `p`. Straight on while the aim is further that way; it turns only for an aim
/// two cells off to a side, so a hand a cell off the line makes no jog in it.
pub fn lay(p: IVec3, way: Option<IVec3>, t: IVec3) -> Option<IVec3> {
    let o = (t - p).with_z(0);
    let long = if o.x.abs() >= o.y.abs() { IVec3::new(o.x.signum(), 0, 0) } else { IVec3::new(0, o.y.signum(), 0) };
    let Some(d) = way else { return (o != IVec3::ZERO).then_some(long) };
    let side = IVec3::new(-d.y, d.x, 0);
    let (on, off) = (o.dot(d), o.dot(side));
    if on > 0 {
        Some(d)
    } else {
        (off.abs() >= 2).then(|| side * off.signum())
    }
}

/// Whether block `m` holds items (a chest, a furnace, a machine's window) or takes them (a shredder).
pub fn holder(m: u16) -> bool {
    crate::recipes::RECIPES.furnace(m).is_some() || BLOCKS.get(m).is_some_and(|d| d.window.as_deref() == Some("chest")) || shreds(m)
}

/// Whether block `m` only stores what is put in it: a chest of any kind, a fridge, a silo. A belt neither takes from one nor gives to one by itself,
/// a funnel does (the developer, 2026-12-23); a machine beside a belt still takes and gives.
pub fn stores(m: u16) -> bool {
    static IDS: LazyLock<Vec<u16>> = LazyLock::new(|| ["chest", "copper chest", "iron chest", "steel chest", "supply chest", "request chest", "storage chest", "fridge", "silo"].map(|n| BLOCKS.id(n)).to_vec());
    IDS.contains(&m)
}

/// Whether block `m` is a shredder ([draft]): what a belt, a funnel or a chute brings it is gone for good.
pub fn shreds(m: u16) -> bool {
    static ID: LazyLock<u16> = LazyLock::new(|| BLOCKS.id("shredder"));
    m == *ID
}

/// A funnel (ADR 0613): it stands on a belt, or in line with one, its back to a holder.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Funnel {
    /// The grid step to the holder it serves.
    pub back: IVec3,
    /// It puts what the belt brings into the holder; else it takes out of it onto the belt.
    pub fills: bool,
}

/// The funnel block `m` is; None for any other.
pub fn funnel(m: u16) -> Option<Funnel> {
    static IDS: LazyLock<Vec<(u16, Funnel)>> = LazyLock::new(|| {
        let of = |n: &str, fills: bool| {
            let base = BLOCKS.id(n);
            let rows = BLOCKS.placeable().filter(move |d| d.faces == Some(base));
            rows.map(move |d| (d.id, Funnel { back: turn_step(d.turn as usize), fills })).collect::<Vec<_>>()
        };
        [of("funnel", false), of("funnel in", true)].concat()
    });
    IDS.iter().find(|f| f.0 == m).map(|f| f.1)
}

fn turn_step(t: usize) -> IVec3 {
    let t = crate::edit::TURNS[t];
    IVec3::new(t[0], t[1], 0)
}

/// The block of the funnel with its back towards `back`.
pub fn funnel_block(back: IVec3, fills: bool) -> u16 {
    let base = BLOCKS.id(if fills { "funnel in" } else { "funnel" });
    BLOCKS.placeable().find(|d| d.faces == Some(base) && turn_step(d.turn as usize) == back).map_or(base, |d| d.id)
}

/// The funnel that goes down in cell `b` against the side `side` of the block clicked, for a look nearest `look` (`edit::TURNS`): its back to the
/// holder clicked, else to one beside it (on a belt also one at the belt's level), the one ahead first; and filling it where the belt runs there.
pub fn lay_funnel(world: &World, b: Block, look: usize, side: Option<IVec3>) -> u16 {
    let at = |d: IVec3| world.block(Block { pos: b.pos + d, ..b });
    let under = runs(at(-IVec3::Z)).filter(|_| tunnel(at(-IVec3::Z)).is_none());
    let holds = |d: IVec3| {
        let m = at(d);
        holder(m) || stores(m) || crate::multiblocks::formed(m).is_some()
    };
    let serves = |k: &IVec3| holds(*k) || under.is_some() && holds(*k - IVec3::Z);
    let clicked = side.filter(|s| s.z == 0).map(|s| -s);
    let back = clicked.into_iter().chain([0, 2, 1, 3].map(|k| turn_step((look + k) % 4))).find(serves).unwrap_or(turn_step(look));
    funnel_block(back, under.or_else(|| runs(at(-back))) == Some(back))
}

/// How far point `p` is along the belt at `b`, and how far off its middle, each 0..1 over the cell (the middle 0.5).
pub fn along(world: &World, b: Block, step: IVec3, p: DVec3) -> (f64, f64) {
    let g = world.grid_at(p).2 - b.pos.as_dvec3() - 0.5;
    (0.5 + g.dot(step.as_dvec3()), 0.5 + g.dot(IVec3::new(-step.y, step.x, 0).as_dvec3()))
}

/// The belt that runs in cell `b`: its grid step and its speed now, m/s.
fn moves(world: &World, b: Block) -> Option<(IVec3, f64)> {
    let v = speed(world, b)?;
    Some((runs(world.block(b))?, v))
}

/// What the belt in cell `b` runs at now, m/s.
pub fn speed(world: &World, b: Block) -> Option<f64> {
    Some(pace(*world.turning.get(&b)?).min(FAST))
}

/// The world's way along grid step `d` in cell `b`.
fn way(world: &World, b: Block, d: IVec3) -> DVec3 {
    let (body, c) = (&world.bodies[b.body as usize], b.pos.as_dvec3() + 0.5);
    let (x, y) = (d.x as f64 * 0.5, d.y as f64 * 0.5);
    (body.dir(b.face as usize, c.x + x, c.y + y) - body.dir(b.face as usize, c.x - x, c.y - y)).normalize_or_zero()
}

/// The speed of the belt under feet at `p`, `up` there: zero off one.
pub fn under(world: &World, p: DVec3, up: DVec3) -> DVec3 {
    if world.turning.is_empty() {
        return DVec3::ZERO;
    }
    let b = world.block_at(p - up * 0.1);
    // (who stands on a tunnel's lid stands still)
    let lid = |d: IVec3| tunnel(world.block(b)).is_some_and(|out| (along(world, b, d, p).0 > IN as f64) != out);
    moves(world, b).filter(|m| !lid(m.0)).map_or(DVec3::ZERO, |(d, v)| way(world, b, d) * v)
}

/// The speed of the belt's top where a body touches it at `p`, the ground's normal there `n`: along it, and towards its middle, so what lies on it
/// stays on; still at the end where a holder stands at its level.
pub fn touched(world: &World, p: DVec3, n: DVec3) -> DVec3 {
    if world.turning.is_empty() {
        return DVec3::ZERO;
    }
    let b = world.block_at(p - n * 0.2);
    let Some((d, v)) = moves(world, b) else { return DVec3::ZERO };
    let top = way(world, b, d);
    if n.dot(world.bodies[b.body as usize].dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5)) < 0.9 {
        return DVec3::ZERO;
    }
    let (s, off) = along(world, b, d, p);
    let ahead = world.block(Block { pos: b.pos + d, ..b });
    // (a tunnel's way in ends at its lid)
    let v = if tunnel(world.block(b)) == Some(false) && s > IN as f64 { 0.0 } else { v };
    let v = if s > STOP && (holder(ahead) || crate::rail::ends(ahead).is_some() || BLOCKS.get(ahead).is_some_and(|d| d.name == "chute")) { 0.0 } else { v };
    top * v + way(world, b, IVec3::new(-d.y, d.x, 0)) * (0.5 - off) * v
}

/// m from one item of a lane to the next, middle to middle: eight a metre on the two lanes, so 8 a second at 1 m/s, 16 at `MOST` and 32 at `FAST`.
pub const GAP: f32 = 0.25;
/// Where the last belt's items stop, and where a sorter looks at them.
pub const END: f32 = 0.9;
pub const GATE: f32 = 0.5;
/// Where a tunnel's way in takes an item out of sight, and its way out shows it again.
pub const IN: f32 = 0.55;
/// A lane's way off the belt's middle, cells.
const LANE: f32 = 0.2;

/// One item on a belt.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Item {
    /// What it is, one of it.
    pub stack: Stack,
    /// How far along its cell, 0..1; in a tunnel's way in on to its way out (`onto`).
    pub s: f32,
    /// Where it came on: 0 from behind, 1 from the left side, -1 from the right.
    pub from: i8,
    /// A sorter let it go straight on.
    pub past: bool,
}

/// An item as told and saved: its place in 256ths, `from` + 1, 4 if past a sorter and 8 times the whole cells of its place, what it is.
pub type Told = (u8, u8, Stack);
/// The belts that hold something, their left and right lanes from the front back.
pub type Lanes = Vec<(Block, [Vec<Told>; 2])>;

impl Item {
    pub fn new(stack: Stack, s: f32, from: i8) -> Item {
        Item { stack: Stack { n: 1, ..stack }, s, from, past: false }
    }
    pub fn told(&self) -> Told {
        let s = self.at();
        ((s & 255) as u8, (self.from + 1) as u8 | if self.past { 4 } else { 0 } | (s >> 8 << 3) as u8, self.stack)
    }
    /// Its place in 256ths.
    pub fn at(&self) -> u16 {
        (self.s * 256.0).clamp(0.0, (REACH * 256 - 1) as f32) as u16
    }
    pub fn of(t: Told) -> Item {
        Item { stack: Stack { n: 1, ..t.2 }, s: (t.1 >> 3) as f32 + t.0 as f32 / 256.0, from: (t.1 & 3).min(2) as i8 - 1, past: t.1 & 4 != 0 }
    }
}

/// An item that waits for the server: at a sorter's middle or as near it as a full line past it lets it (`gate`), or at the end of the last belt.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stop {
    pub at: Block,
    pub lane: usize,
    pub k: usize,
    pub gate: bool,
    /// At a sorter: the one ahead of it stands, so past the middle there is room only once it has moved on.
    pub full: bool,
}

/// What lies on the belts, by cell: a lane's items from the front back. Only belts that hold something are here.
#[derive(Clone, Default, Debug)]
pub struct Belts {
    pub cells: FxMap<Block, [Vec<Item>; 2]>,
    /// The steps taken: which of two feeders of one lane goes first changes by it.
    steps: u32,
}

/// What happened to a lane besides its moving on, as told to clients, each in its turn.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Change {
    /// Put on.
    Put(Told),
    /// The one about here taken off.
    Gone(u16),
    /// The one about here let past a sorter.
    Past(u16),
}

/// How what leaves a belt running `d` comes onto the next one, running `nd` in cell `next`: the side it comes from (`Item::from`), and the one
/// lane it goes on (None: each keeps its own). A belt joined from the side by another that also has one behind it or across takes it on the
/// near lane, so two feeders fill a lane each; with none it is a corner. None: head to head, no way on.
pub fn joins(world: &World, next: Block, nd: IVec3, d: IVec3) -> Option<(i8, Option<usize>)> {
    // (into a tunnel from behind alone, and into its way out only under the ground)
    match tunnel(world.block(next)) {
        Some(true) => return None,
        Some(false) if nd != d => return None,
        _ => {}
    }
    if nd == d {
        return Some((0, None));
    }
    if nd == -d {
        return None;
    }
    let from = if d == IVec3::new(nd.y, -nd.x, 0) { 1 } else { -1 };
    // (a tunnel's way in brings to its way out, not to the cell before it)
    let feeds = |c: IVec3, way: IVec3| Some(world.block(Block { pos: c, ..next })).is_some_and(|m| runs(m) == Some(way) && tunnel(m) != Some(false));
    let shared = feeds(next.pos - nd, nd) || feeds(next.pos + d, -d);
    Some((from, shared.then_some((from < 0) as usize)))
}

/// Where an item of `lane` is over its cell: along the belt 0..1, and off its middle to the left, cells. Round a corner on a quarter of an ellipse.
pub fn spot(lane: usize, i: &Item) -> (f32, f32) {
    let off = if lane == 0 { LANE } else { -LANE };
    if i.from == 0 {
        return (i.s, off);
    }
    let (f, (sin, cos)) = (i.from as f32, (i.s.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin_cos_same());
    let start = 0.5 + off * f;
    (start + (1.0 - start) * sin, off + (0.5 * f - off) * cos)
}

/// How far under the belt's top an item at `s` on belt `m` rides, cells: down the slope of a tunnel's way in, up that of its way out, 0 on any other.
/// None: it is out of sight.
pub fn sunk(m: u16, s: f32) -> Option<f32> {
    // (what lay in a tunnel is far past a belt put in place of its way in, until that lets it go)
    let Some(out) = tunnel(m) else { return (s < 1.1).then_some(0.0) };
    let s = if out { 1.0 - s } else { s };
    (s <= IN).then_some(s.max(0.0) * 0.95)
}

impl Belts {
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// Every item on the belts.
    pub fn stacks(&self) -> impl Iterator<Item = Stack> + '_ {
        self.cells.values().flatten().flatten().map(|i| i.stack)
    }

    /// Whether an item may be put on a lane of `b` at `s`.
    pub fn room(&self, b: Block, lane: usize, s: f32) -> bool {
        self.cells.get(&b).is_none_or(|c| c[lane].iter().all(|x| (x.s - s).abs() >= GAP - 1e-3))
    }

    /// Where an item put on lane `lane` of `b` at `s` goes: there, or on a fast belt up to a step further on, close behind the one ahead, which moved on
    /// more than `GAP` in the steps since.
    pub fn start(&self, world: &World, b: Block, lane: usize, s: f32, dt: f32) -> f32 {
        let v = moves(world, b).map_or(0.0, |m| m.1 as f32 * dt);
        if v <= GAP * 0.5 {
            return s;
        }
        // (front first)
        self.cells.get(&b).and_then(|c| c[lane].iter().rev().find(|i| i.s >= s)).map_or(s, |i| (i.s - GAP).clamp(s, s + v))
    }

    /// Puts `i` on a lane of `b` at its place, if nothing lies within `GAP` of it there.
    pub fn put(&mut self, b: Block, lane: usize, i: Item) -> bool {
        if !self.room(b, lane, i.s) {
            return false;
        }
        let l = &mut self.cells.entry(b).or_default()[lane];
        let k = l.iter().position(|x| x.s < i.s).unwrap_or(l.len());
        l.insert(k, i);
        true
    }

    /// The `k`th item of a lane, from the front, off the belt.
    pub fn take(&mut self, b: Block, lane: usize, k: usize) -> Option<Item> {
        let l = &mut self.cells.get_mut(&b)?[lane];
        (k < l.len()).then(|| l.remove(k))
    }

    /// The item of a lane nearest `s` (256ths): what a client is told of, its own a hair off the server's.
    fn nearest(&self, b: Block, lane: usize, s: u16) -> Option<usize> {
        let l = &self.cells.get(&b)?[lane];
        (0..l.len()).min_by(|&x, &y| (l[x].s - s as f32 / 256.0).abs().total_cmp(&(l[y].s - s as f32 / 256.0).abs()))
    }

    /// A client's: what the server told of a lane.
    pub fn told(&mut self, b: Block, lane: usize, c: Change) {
        match c {
            Change::Put(i) => {
                let i = Item::of(i);
                if !self.put(b, lane, i) {
                    // (its own last one a step behind the server's, as on a fast belt they lie as close as they may: close up behind it, not lost)
                    let l = &mut self.cells.entry(b).or_default()[lane];
                    if let Some(s) = l.last().map(|x| x.s - GAP).filter(|s| *s > -GAP && *s <= i.s) {
                        l.push(Item { s, ..i });
                    }
                }
            }
            Change::Gone(s) => {
                if let Some(k) = self.nearest(b, lane, s) {
                    self.take(b, lane, k);
                }
            }
            Change::Past(s) => {
                if let Some(k) = self.nearest(b, lane, s) {
                    self.cells.get_mut(&b).unwrap()[lane][k].past = true;
                }
            }
        }
    }

    /// Everything `dt` seconds on: each belt after the one it runs onto, so a line moves as one. Returns what waits for the server.
    /// shortcut: every belt that holds something is stepped, a blocked one too; let a full line sleep when factories make it cost.
    pub fn step(&mut self, world: &World, dt: f32) -> Vec<Stop> {
        let (mut seen, mut order, mut line) = (FxMap::<Block, ()>::default(), Vec::with_capacity(self.cells.len()), Vec::new());
        // (from either end by turns that look random, so of two lines that fill one lane neither always finds the gap)
        self.steps = self.steps.wrapping_add(1);
        let mut starts: Vec<Block> = self.cells.keys().copied().collect();
        if self.steps.wrapping_mul(0x9e37_79b9) >> 31 == 1 {
            starts.reverse();
        }
        for mut b in starts {
            // (one walked over already needs no look: a cell's block is read about once a step, what a big factory's belts cost most)
            if seen.contains_key(&b) {
                continue;
            }
            let mut m = world.block(b);
            while self.cells.contains_key(&b) && seen.insert(b, ()).is_none() {
                let Some(d) = runs(m) else { break };
                let end = if tunnel(m) == Some(false) { other_end(world, b) } else { Some((Block { pos: b.pos + d, ..b }, 1)) };
                let end = end.map(|(next, long)| (next, world.block(next), long));
                line.push((b, m, d, end));
                let Some((next, to, _)) = end else { break };
                (b, m) = (next, to);
            }
            order.extend(line.drain(..).rev());
        }
        let mut stops = Vec::new();
        for (b, m, d, end) in order {
            let Some(v) = speed(world, b) else { continue };
            let v = v as f32 * dt;
            let gate = BLOCKS.get(m).is_some_and(|m| !m.shows.is_empty());
            let (next, to, long) = end.unwrap_or((b, m, 1));
            let long = long as f32;
            let on = match end {
                Some(_) if tunnel(m) == Some(false) => Some((0, None)),
                // (straight on, by far the most: nothing to look up)
                Some(_) if tunnel(to).is_none() && runs(to) == Some(d) => Some((0, None)),
                Some(_) => runs(to).and_then(|nd| joins(world, next, nd, d)),
                None => None,
            };
            for lane in 0..2 {
                let to = on.map(|(from, l)| (from, l.unwrap_or(lane)));
                let mut most = match to {
                    Some((_, l)) => self.cells.get(&next).and_then(|c| c[l].last()).map_or(f32::MAX, |i| long + i.s - GAP),
                    None => END,
                };
                // (a tunnel dug up and made shorter holds things past its way out: those come up one by one, as there is room)
                let room = most - long;
                let Some(items) = self.cells.get_mut(&b).map(|c| &mut c[lane]) else { continue };
                // (the one ahead has been let past the sorter and stands: one behind it, short of the middle, may still go aside)
                let mut full = false;
                for (k, i) in items.iter_mut().enumerate() {
                    let was = i.s;
                    let held = gate && !i.past && i.s <= GATE;
                    // (on a fast one the server is asked a step before, here and at the end, or every item would stand there for one)
                    let soon = if v > GAP * 0.5 { v } else { 0.0 };
                    let lim = if held { most.min(GATE) } else { most };
                    i.s = i.s.max((i.s + v).min(lim));
                    let stands = i.s - was < v * 0.5;
                    // (behind one that stands, on a fast belt from wherever it is: that one may have stopped short of its place)
                    if held && (i.s + soon >= GATE || full && (soon > 0.0 || stands && i.s > GATE - GAP)) {
                        stops.push(Stop { at: b, lane, k, gate: true, full });
                    } else if k == 0 && to.is_none() && i.s + soon >= END {
                        stops.push(Stop { at: b, lane, k, gate: false, full });
                    }
                    full = gate && i.past && stands;
                    most = i.s - GAP;
                }
                // (one at a time: `GAP` is more than any belt moves in a step)
                if let Some((from, l)) = to.filter(|_| room >= 0.0 && items.first().is_some_and(|i| i.s >= long)) {
                    let i = items.remove(0);
                    self.cells.entry(next).or_default()[l].push(Item { s: (i.s - long).min(v).min(room), from, past: false, ..i });
                    stops.iter_mut().filter(|s| s.at == b && s.lane == lane).for_each(|s| s.k -= 1);
                }
            }
        }
        self.cells.retain(|_, c| c.iter().any(|l| !l.is_empty()));
        stops
    }

    /// The belts `near` says, as told and saved.
    pub fn lanes(&self, near: impl Fn(Block) -> bool) -> Lanes {
        self.cells.iter().filter(|c| near(*c.0)).map(|(b, c)| (*b, [0, 1].map(|l| c[l].iter().map(Item::told).collect()))).collect()
    }

    pub fn of(lanes: Lanes) -> Belts {
        Belts { steps: 0, cells: lanes.into_iter().map(|(b, c)| (b, c.map(|l| l.into_iter().map(Item::of).collect()))).collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::{Stack, ITEMS};
    use crate::rigid::Loose;
    use crate::shaft::LEVELS;

    /// A world with `row` of belts by name in the air at (i, j), all turning at the clip's own pace; and its cells.
    fn belts(row: &[(i32, i32, &str)]) -> (World, impl Fn(i32, i32) -> Block) {
        let mut w = World::new(512, 32, 5);
        let g = w.air_over_ground(0, DVec3::new(0.3, 0.5, 0.8).normalize());
        let at = move |i: i32, j: i32| Block { pos: g.pos + IVec3::new(i, j, 12), ..g };
        for &(i, j, n) in row {
            w.set_block(at(i, j), BLOCKS.id(n));
            w.turning.insert(at(i, j), LEVEL1);
        }
        (w, at)
    }
    fn item(n: &str) -> Item {
        Item::new(Stack::new(ITEMS.named(n).unwrap(), 1), 0.0, 0)
    }
    /// Steps `s` seconds, putting `feed`'s items on whenever there is room; how many went on.
    fn run(b: &mut Belts, w: &World, s: f64, feed: &[(Block, usize, Item)]) -> usize {
        let mut n = 0;
        for _ in 0..(s * crate::net::TICK_HZ) as usize {
            b.step(w, (1.0 / crate::net::TICK_HZ) as f32);
            n += feed.iter().filter(|(at, lane, i)| b.put(*at, *lane, *i)).count();
        }
        n
    }

    /// Holding the place button: straight on through a hand a cell off, round a corner at two, never back over itself.
    #[test]
    fn a_line_is_laid_after_the_aim() {
        let walk = |mut p: IVec3, mut way: Option<IVec3>, t: IVec3| {
            while let Some(d) = lay(p, way, t) {
                (p, way) = (p + d, Some(d));
            }
            (p, way)
        };
        let v = |x, y| IVec3::new(x, y, 0);
        assert_eq!(walk(v(0, 0), None, v(0, 0)), (v(0, 0), None));
        assert_eq!(walk(v(0, 0), None, v(5, 1)), (v(5, 0), Some(IVec3::X)), "a cell off is no turn");
        assert_eq!(walk(v(5, 0), Some(IVec3::X), v(5, -3)), (v(5, -3), Some(-IVec3::Y)), "a corner");
        assert_eq!(walk(v(5, 0), Some(IVec3::X), v(1, 0)), (v(5, 0), Some(IVec3::X)), "nor back over itself");
        assert_eq!((level(1.0, 0, false), level(0.5, 0, false), level(0.1, 0, false)), (LEVEL1 + 1, LEVEL1, 0));
        assert_eq!((level(0.87, LEVEL1, false), level(0.87, LEVEL1 + 1, false), level(0.17, LEVEL1, false)), (LEVEL1, LEVEL1 + 1, LEVEL1), "kept a little past a border");
        assert_eq!(pace(level(1.0, 0, false)), MOST);
        assert_eq!([1.0, 0.5, 0.1].map(|s| pace(level(s, 0, true))), [FAST, FAST / 2.0, 0.0]);
        assert_eq!((level(0.87, LEVEL1 + 2, true), level(0.87, LEVEL1 + 1, true)), (LEVEL1 + 2, LEVEL1 + 1), "kept a little past a border");
    }

    /// A line round a corner carries eight a second and loses none; at its end they stand `GAP` apart, and a full line moves nothing on.
    #[test]
    fn a_line_carries_two_lanes_and_fills_up() {
        let (w, at) = belts(&[(0, 0, "conveyor"), (1, 0, "conveyor"), (2, 0, "conveyor 1"), (2, 1, "conveyor 1")]);
        let (mut b, ore) = (Belts::default(), item("copper ingot"));
        let feed = [(at(0, 0), 0, ore), (at(0, 0), 1, ore)];
        let n = run(&mut b, &w, 3.0, &feed);
        assert!((22..=26).contains(&n), "{n} in 3 s");
        let more = n + run(&mut b, &w, 20.0, &feed);
        assert_eq!(b.stacks().count(), more);
        assert!((28..=32).contains(&more), "{more} on 4 m");
        assert_eq!(run(&mut b, &w, 5.0, &feed), 0, "full");
        for (at, c) in &b.cells {
            for l in c {
                assert!(l.windows(2).all(|p| p[0].s - p[1].s > GAP - 0.01), "{at:?} {l:?}");
            }
        }
        // the front one taken, the line closes up
        let stops = b.step(&w, 0.0);
        assert_eq!(stops.iter().filter(|s| !s.gate && s.at == at(2, 1)).count(), 2);
        b.take(stops[0].at, stops[0].lane, stops[0].k).unwrap();
        assert_eq!(run(&mut b, &w, 5.0, &feed), 1);
        // as told and read back
        let back = Belts::of(b.lanes(|_| true));
        assert_eq!(back.stacks().count(), b.stacks().count());
        // standing still
        let mut still = w.turning.clone();
        still.clear();
        let mut w = w;
        w.turning = still;
        assert!(b.step(&w, 0.05).is_empty());
    }

    /// A funnel put down finds its chest and its way: over a belt's start it takes out, over its end it puts in, whichever way one looks; a chest
    /// clicked is its own; away from any it goes by the look. Its item goes down as either, and joins what it stands on and at.
    #[test]
    fn a_funnel_finds_its_chest_and_its_way() {
        let (mut w, at) = belts(&[(1, 0, "conveyor"), (2, 0, "conveyor"), (6, 0, "conveyor")]);
        let id = |n: &str| BLOCKS.id(n);
        for b in [at(0, 0), at(3, 0), at(8, 0)] {
            w.set_block(b, id("chest"));
        }
        let over = |b: Block| Block { pos: b.pos + IVec3::Z, ..b };
        for look in 0..4 {
            assert_eq!(lay_funnel(&w, over(at(1, 0)), look, Some(IVec3::Z)), id("funnel 2"), "over the start");
            assert_eq!(lay_funnel(&w, over(at(2, 0)), look, Some(IVec3::Z)), id("funnel in"), "over the end");
            // in line, the belt running into it
            assert_eq!(lay_funnel(&w, at(7, 0), look, None), id("funnel in"));
            assert_eq!(lay_funnel(&w, at(4, 0), look, Some(IVec3::X)), id("funnel 2"), "the chest clicked");
        }
        assert_eq!(lay_funnel(&w, at(0, 5), 1, None), id("funnel 1"));
        assert_eq!((funnel(id("funnel 3")), funnel(id("funnel in 1")).map(|f| f.fills)), (Some(Funnel { back: -IVec3::Y, fills: false }), Some(true)));
        let item = id("funnel");
        assert!(crate::edit::turns_into(item, id("funnel in 3")) && crate::edit::turns_into(item, id("funnel 1")) && !crate::edit::turns_into(id("switch"), id("switch off")));
        assert_eq!((crate::robots::made_of(id("funnel in 2")), crate::robots::turned(id("funnel in"), 1)), (item, id("funnel in 1")));
        let joined = |m: &str, n: &str, d: IVec3| crate::links::linked(id(m), id(n), d);
        assert!(joined("funnel", "conveyor 1", -IVec3::Z) && joined("funnel 2", "chest", -IVec3::X) && !joined("funnel", "chest", -IVec3::X) && !joined("funnel", "stone", IVec3::X));
        assert!(["chest", "silo", "fridge", "request chest"].iter().all(|n| stores(id(n))) && !stores(id("crusher")) && !stores(id("launch gantry")) && !stores(id("fuel loader")));
    }

    /// Under six blocks and out again ([draft]): every item comes out, in its order and in its lane, as late as over as many belts, and a line that
    /// stands holds as many; what lies under the ground is told and read back in its place.
    #[test]
    fn a_tunnel_carries_a_line_under() {
        let over: Vec<(i32, i32, &str)> = (0..10).map(|i| (i, 0, "conveyor")).collect();
        let (mut under, k) = (over.clone(), 7);
        under.retain(|c| c.0 <= 1 || c.0 >= 1 + k);
        under[1].2 = "belt tunnel";
        under[2].2 = "belt tunnel out";
        under.extend((2..8).map(|i| (i, 0, "conveyor 1")));
        let kinds = ["copper ingot", "tin ingot", "iron ingot"].map(item);
        let ride = |row: &[(i32, i32, &str)]| {
            let (w, at) = belts(row);
            let (mut b, mut put, mut out, mut last) = (Belts::default(), 0, Vec::new(), 0);
            for t in 0..600i32 {
                for s in b.step(&w, 0.05).into_iter().filter(|s| s.at == at(9, 0) && !s.gate) {
                    out.push(b.take(s.at, s.lane, s.k).unwrap());
                    last = t;
                }
                if put < 40 && b.put(at(0, 0), 0, kinds[put % 3]) {
                    put += 1;
                }
                if t == 100 {
                    b = Belts::of(b.lanes(|_| true));
                }
                for l in b.cells.values().flatten() {
                    assert!(l.windows(2).all(|p| p[0].s - p[1].s > GAP - 0.02), "{l:?}");
                }
            }
            (out, last, put)
        };
        let (a, b) = (ride(&over), ride(&under));
        assert_eq!((a.0.len(), a.2), (40, 40));
        assert!(b.0.iter().zip(0..).all(|(s, n)| s.stack.item == kinds[n % 3].stack.item) && b.0.len() == 40, "{:?}", b.0);
        assert!(a.1.abs_diff(b.1) <= 4, "{} and {}", a.1, b.1);
        // standing, it is as full as the belts over the ground
        let full = |row: &[(i32, i32, &str)]| {
            let (w, at) = belts(row);
            let mut b = Belts::default();
            run(&mut b, &w, 60.0, &[(at(0, 0), 0, kinds[0]), (at(0, 0), 1, kinds[0])])
        };
        assert!(full(&over).abs_diff(full(&under)) <= 2, "{} and {}", full(&over), full(&under));
        let far = Item { s: 6.75, ..kinds[0] };
        assert_eq!((Item::of(far.told()).s, Item::of(kinds[0].told()).s), (6.75, 0.0));
    }

    /// Its way out set nearer while things lie under the ground: they come up in order, none on another.
    #[test]
    fn a_tunnel_made_shorter_keeps_its_order() {
        let (mut w, at) = belts(&[(0, 0, "belt tunnel"), (8, 0, "belt tunnel out"), (9, 0, "conveyor"), (10, 0, "conveyor")]);
        let (mut b, kinds) = (Belts::default(), ["copper ingot", "tin ingot", "iron ingot"].map(item));
        let mut n = 0;
        for _ in 0..1200 {
            n += b.put(at(0, 0), 0, kinds[n % 3]) as usize;
            b.step(&w, 0.05);
        }
        assert!(n >= 40, "{n}");
        w.set_block(at(8, 0), crate::blocks::AIR);
        for (i, name) in [(2, "belt tunnel out"), (3, "conveyor"), (4, "conveyor"), (5, "conveyor")] {
            w.set_block(at(i, 0), BLOCKS.id(name));
            w.turning.insert(at(i, 0), LEVEL1);
        }
        let mut out = Vec::new();
        for _ in 0..1200 {
            for s in b.step(&w, 0.05).into_iter().filter(|s| s.at == at(5, 0)) {
                out.push(b.take(s.at, s.lane, s.k).unwrap().stack.item);
            }
            for i in 2..6 {
                let l = b.cells.get(&at(i, 0)).map_or(&[][..], |c| &c[0]);
                assert!(l.windows(2).all(|p| p[0].s - p[1].s > GAP - 0.01), "{l:?}");
            }
        }
        assert!(out.len() >= 24, "{}", out.len());
        assert!(out.windows(4).all(|o| o[0] == o[3] && o[0] != o[1]), "{out:?}");
    }

    /// A tunnel's ends: found over what lies between, not past another end like it or too far, nor one that runs another way; nothing gets in from
    /// the side or from above the way out, and one with no way out keeps what it has.
    #[test]
    fn a_tunnel_finds_its_other_end() {
        let (w, at) = belts(&[(0, 0, "belt tunnel"), (3, 0, "belt tunnel out 1"), (5, 0, "belt tunnel out"), (6, 0, "belt tunnel out")]);
        assert_eq!(other_end(&w, at(0, 0)), Some((at(5, 0), 5)));
        assert_eq!((other_end(&w, at(5, 0)), other_end(&w, at(6, 0)), other_end(&w, at(3, 0))), (Some((at(0, 0), 5)), None, None));
        let (w, at) = belts(&[(0, 0, "belt tunnel"), (9, 0, "belt tunnel out"), (20, 0, "belt tunnel"), (22, 0, "belt tunnel"), (24, 0, "belt tunnel out")]);
        assert_eq!([0, 9, 20].map(|i| other_end(&w, at(i, 0))), [None; 3]);
        assert_eq!(other_end(&w, at(22, 0)).map(|e| e.0), Some(at(24, 0)));
        let (w, at) = belts(&[(0, 0, "conveyor 1"), (0, 1, "belt tunnel"), (3, 1, "belt tunnel out"), (2, 1, "conveyor"), (3, 0, "conveyor 1"), (9, 0, "conveyor"), (10, 0, "belt tunnel"), (11, 0, "conveyor")]);
        let (mut b, ore) = (Belts::default(), item("copper ingot"));
        for (i, j) in [(0, 0), (2, 1), (3, 0), (9, 0)] {
            b.put(at(i, j), 0, ore);
        }
        run(&mut b, &w, 10.0, &[]);
        assert_eq!([(0, 0), (2, 1), (3, 0), (10, 0)].map(|(i, j)| b.cells.get(&at(i, j)).map_or(0, |c| c[0].len())), [1; 4]);
        assert!(!b.cells.contains_key(&at(11, 0)));
        assert_eq!(["belt tunnel", "belt tunnel out", "conveyor"].map(|n| (sunk(BLOCKS.id(n), 0.0).is_some(), sunk(BLOCKS.id(n), 1.0).is_some())), [(true, false), (false, true), (true, true)]);
    }

    /// Put down, the first end is the way in and the next within reach its way out, whichever way one looks; then a new pair begins.
    #[test]
    fn a_tunnel_is_laid_in_two() {
        let (mut w, at) = belts(&[]);
        let id = |n: &str| BLOCKS.id(n);
        let lay_tunnel = |w: &World, b: Block, look: usize| super::lay_tunnel(&|c| w.block(c), b, look);
        assert_eq!(lay_tunnel(&w, at(0, 0), 0), id("belt tunnel"));
        w.set_block(at(0, 0), id("belt tunnel"));
        for look in 0..4 {
            assert_eq!(lay_tunnel(&w, at(8, 0), look), id("belt tunnel out"));
        }
        assert_eq!((lay_tunnel(&w, at(9, 0), 0), lay_tunnel(&w, at(-1, 0), 0), lay_tunnel(&w, at(4, 1), 1)), (id("belt tunnel"), id("belt tunnel"), id("belt tunnel 1")));
        w.set_block(at(4, 0), id("belt tunnel out"));
        assert_eq!(lay_tunnel(&w, at(6, 0), 0), id("belt tunnel"), "it has its way out");
        let item = id("belt tunnel");
        assert!((0..4).all(|k| BLOCKS.placeable().filter(|d| tunnel(d.id).is_some() && d.turn == k).all(|d| crate::edit::turns_into(item, d.id))));
        assert_eq!((crate::robots::made_of(id("belt tunnel out 2")), crate::robots::turned(id("belt tunnel out"), 1)), (item, id("belt tunnel out 1")));
    }

    /// What stands beyond a way in is not fed by it: a belt round the corner there keeps both its lanes, and a sorter there is no faster for it.
    #[test]
    fn a_way_in_feeds_only_its_way_out() {
        let (w, at) = belts(&[(-1, 0, "fast conveyor"), (0, 0, "belt tunnel"), (1, 0, "conveyor"), (1, -1, "conveyor 1"), (4, 0, "belt tunnel out"), (5, 0, "sorter")]);
        assert_eq!(joins(&w, at(1, 0), IVec3::X, IVec3::Y).map(|j| j.1), Some(None));
        assert!(quick(&w, at(0, 0)) && quick(&w, at(4, 0)) && quick(&w, at(5, 0)));
        let (w, at) = belts(&[(-1, 0, "fast conveyor"), (0, 0, "belt tunnel"), (1, 0, "sorter")]);
        assert!(!quick(&w, at(1, 0)));
    }

    /// Two belts that meet head on over a third fill a lane each, so neither starves the other.
    #[test]
    fn two_side_belts_fill_a_lane_each() {
        let (w, at) = belts(&[(0, 0, "conveyor"), (1, 0, "conveyor"), (0, 1, "conveyor 3"), (0, -1, "conveyor 1")]);
        assert_eq!((runs(w.block(at(0, 1))), runs(w.block(at(0, -1)))), (Some(-IVec3::Y), Some(IVec3::Y)));
        let (mut b, x, y) = (Belts::default(), item("copper ingot"), item("tin ingot"));
        run(&mut b, &w, 20.0, &[(at(0, 1), 0, x), (at(0, 1), 1, x), (at(0, -1), 0, y), (at(0, -1), 1, y)]);
        let end = &b.cells[&at(1, 0)];
        assert!(end[0].len() == 4 && end[0].iter().all(|i| i.stack == x.stack), "{end:?}");
        assert!(end[1].len() == 4 && end[1].iter().all(|i| i.stack == y.stack), "{end:?}");
    }

    /// A fast belt brings twice what a conveyor does, its items no closer; a sorter it feeds, also past another, keeps up with it, one behind a
    /// conveyor does not run ahead.
    #[test]
    fn a_fast_belt_brings_twice_as_much() {
        let rate = |n: &str| {
            let row: Vec<(i32, i32, &str)> = (0..6).map(|i| (i, 0, n)).collect();
            let (mut w, at) = belts(&row);
            (0..6).for_each(|i| drop(w.turning.insert(at(i, 0), level(1.0, 0, quick(&w, at(i, 0))))));
            let (mut b, mut out) = (Belts::default(), 0);
            for k in 0..400 {
                for s in b.step(&w, 0.05).into_iter().rev() {
                    b.take(s.at, s.lane, s.k);
                    out += (k >= 200) as usize;
                }
                for l in 0..2 {
                    let s = b.start(&w, at(0, 0), l, 0.0, 0.05);
                    b.put(at(0, 0), l, Item { s, ..item("log") });
                }
                assert!(b.cells.values().flatten().all(|l| l.windows(2).all(|p| p[0].s - p[1].s > GAP - 0.01)));
            }
            out as f64 / 10.0
        };
        let (slow, quick_) = (rate("conveyor"), rate("fast conveyor"));
        assert!((13.0..=16.5).contains(&slow) && (30.0..=33.0).contains(&quick_), "{slow} and {quick_} a second");
        let (w, at) = belts(&[(0, 0, "fast conveyor"), (1, 0, "sorter"), (2, 0, "sorter"), (3, 0, "conveyor"), (4, 0, "sorter"), (6, 0, "sorter"), (0, 2, "fast conveyor 1"), (1, 2, "sorter")]);
        assert_eq!([(0, 0), (1, 0), (2, 0), (3, 0), (4, 0), (6, 0), (0, 2), (1, 2)].map(|(i, j)| quick(&w, at(i, j))), [true, true, true, false, false, false, true, false]);
        let (w, at) = belts(&[(0, 0, "fast conveyor"), (1, 0, "sorter 1"), (1, 1, "sorter 1"), (0, 1, "sorter 1"), (5, 0, "conveyor"), (6, 0, "sorter 1")]);
        assert_eq!([(1, 0), (1, 1), (0, 1), (6, 0)].map(|(i, j)| quick(&w, at(i, j))), [true, true, true, false], "round a corner and off a sorter's side");
    }

    /// What a big factory's belts cost: 10,000 turning, all full and moving (100 lines whose ends are emptied). A number, no bound.
    #[test]
    #[ignore]
    fn cost_of_ten_thousand_belts() {
        for n in ["conveyor", "fast conveyor"] {
            cost_of(n);
        }
    }
    fn cost_of(name: &str) {
        let row: Vec<(i32, i32, &str)> = (0..100).flat_map(|j| (0..100).map(move |i| (i, j * 2, name))).collect();
        let (mut w, at) = belts(&row);
        row.iter().for_each(|&(i, j, _)| drop(w.turning.insert(at(i, j), level(1.0, 0, quick(&w, at(i, j))))));
        let mut b = Belts::default();
        row.iter().for_each(|&(i, j, _)| (0..8).for_each(|k| drop(b.put(at(i, j), k % 2, Item { s: (k / 2) as f32 * GAP, ..item("log") }))));
        let (t, n) = (std::time::Instant::now(), 200);
        for _ in 0..n {
            for s in b.step(&w, 0.05).into_iter().rev() {
                b.take(s.at, s.lane, s.k);
            }
        }
        eprintln!("{:.3} ms a step for {} belts, {name}", t.elapsed().as_secs_f64() * 1e3 / n as f64, row.len());
    }

    /// A client a step behind still has every item the server puts on a full fast belt.
    #[test]
    fn a_client_a_step_behind_loses_nothing() {
        let (mut w, at) = belts(&[(0, 0, "fast conveyor"), (1, 0, "fast conveyor"), (2, 0, "fast conveyor")]);
        (0..3).for_each(|i| drop(w.turning.insert(at(i, 0), LEVEL1 + 2)));
        let (mut b, mut c) = (Belts::default(), Belts::default());
        for _ in 0..12 {
            b.step(&w, 0.05);
            let i = Item { s: b.start(&w, at(0, 0), 0, 0.0, 0.05), ..item("log") };
            if b.put(at(0, 0), 0, i) {
                c.told(at(0, 0), 0, Change::Put(i.told()));
            }
            c.step(&w, 0.05);
        }
        assert!(b.stacks().count() >= 8);
        assert_eq!(b.stacks().count(), c.stacks().count());
        let mut late = Belts::default();
        late.put(at(0, 0), 0, Item { s: 0.2, ..item("log") });
        late.told(at(0, 0), 0, Change::Put(Item { s: 0.05, ..item("log") }.told()));
        assert_eq!(late.stacks().count(), 2);
    }

    /// Two lines that fill the same lane both get through: neither always finds the gap.
    #[test]
    fn two_feeders_of_one_lane_share_it() {
        let (w, at) = belts(&[(0, 0, "conveyor"), (1, 0, "conveyor"), (2, 0, "conveyor"), (1, 1, "conveyor 3")]);
        let (mut b, x, y) = (Belts::default(), item("copper ingot"), item("tin ingot"));
        let (mut n, dt) = ([0, 0], (1.0 / crate::net::TICK_HZ) as f32);
        for _ in 0..1200 {
            for s in b.step(&w, dt).into_iter().rev() {
                n[(b.take(s.at, s.lane, s.k).unwrap().stack == y.stack) as usize] += 1;
            }
            b.put(at(0, 0), 0, x);
            b.put(at(1, 1), 0, y);
        }
        assert!(n[0] > 50 && n[1] > 50 && n[0] + n[1] > 200, "{n:?} in a minute");
    }

    /// Where an item is drawn has no jump from one belt to the next, straight or round either corner.
    #[test]
    fn an_item_is_drawn_without_a_jump_round_a_corner() {
        for (turn, from) in [("conveyor", 0), ("conveyor 1", 1), ("conveyor 3", -1)] {
            let (w, at) = belts(&[(0, 0, "conveyor"), (1, 0, turn)]);
            let nd = runs(w.block(at(1, 0))).unwrap();
            assert_eq!(joins(&w, at(1, 0), nd, IVec3::X), Some((from, None)));
            let on = |c: Block, d: IVec3, lane: usize, i: Item| {
                let (a, o) = spot(lane, &i);
                c.pos.as_dvec3() + d.as_dvec3() * (a as f64 - 0.5) + IVec3::new(-d.y, d.x, 0).as_dvec3() * o as f64
            };
            for lane in 0..2 {
                let (end, start) = (on(at(0, 0), IVec3::X, lane, Item { s: 1.0, ..item("log") }), on(at(1, 0), nd, lane, Item { s: 0.0, from, ..item("log") }));
                assert!(end.distance(start) < 1e-5, "{turn} lane {lane}: {end} {start}");
            }
        }
    }

    /// Four belts in a row a few blocks over the ground, running each way in turn: a stack let go on the first is carried along their middle about a
    /// metre a second while they turn and lies still when they do not, and a player who stands on them rides at the same speed.
    #[test]
    fn a_belt_carries_a_stack_and_a_player() {
        for t in 0..4 {
            let mut w = World::new(512, 32, 5);
            let g = w.air_over_ground(0, DVec3::new(0.3, 0.5, 0.8).normalize());
            let m = BLOCKS.placeable().find(|d| d.turn == t && runs(d.id).is_some()).unwrap().id;
            let step = runs(m).unwrap();
            let at = |k: i32| Block { pos: g.pos + IVec3::Z * 12 + step * k, ..g };
            for k in 0..4 {
                w.set_block(at(k), m);
            }
            let up = crate::phys::up(&w, w.block_centre(at(0)));
            let side = way(&w, at(0), IVec3::new(-step.y, step.x, 0));
            let l = Loose { stack: Stack::new(ITEMS.named("copper ingot").unwrap(), 8), size: DVec3::new(0.3, 0.15, 0.15), kg: 8.0, wait: (0, 0), mark: 0 };
            let start = w.block_centre(at(0)) + up * 0.62 + side * 0.2;
            let turn = crate::rigid::cell_turn(&w, at(0)).0;
            let mut rigid = std::mem::take(&mut w.rigid);
            let id = rigid.spawn_loose(l, start, turn, DVec3::ZERO, DVec3::ZERO);
            let run = |w: &World, r: &mut crate::rigid::Bodies, s: f64| (0..(s * crate::net::TICK_HZ) as usize).for_each(|_| r.tick(w));
            run(&w, &mut rigid, 1.0);
            assert!(rigid.get(id).unwrap().pos.distance(start) < 0.1, "turn {t}: still belts hold it");
            (0..4).for_each(|k| drop(w.turning.insert(at(k), LEVEL1)));
            rigid.wake_near(&w, at(0));
            run(&w, &mut rigid, 2.5);
            let p = rigid.get(id).unwrap().pos;
            let (s, off) = along(&w, at(0), step, p);
            assert!((2.2..3.4).contains(&s) && (off - 0.5).abs() < 0.12, "turn {t}: {s} along, {off} across");
            // the player, on the second belt
            let mut me = crate::phys::Player::at(w.block_centre(at(0)) + up * 0.51, side);
            let from = along(&w, at(0), step, me.pos).0;
            let rest = crate::phys::Input { fwd: me.fwd.as_vec3().to_array(), ..Default::default() };
            (0..(1.0 / crate::phys::DT) as usize).for_each(|_| drop(crate::phys::step(&w, &mut me, &rest, crate::phys::DT)));
            let rode = along(&w, at(0), step, me.pos).0 - from;
            assert!((0.8..1.3).contains(&rode), "turn {t}: rode {rode}");
        }
        let w = World::new(512, 32, 5);
        assert_eq!(under(&w, w.bodies[0].spawn_point(), DVec3::Z), DVec3::ZERO);
        assert!(pace(LEVELS) > FAST);
    }
}
