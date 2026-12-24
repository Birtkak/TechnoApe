//! Flying robots ([draft], the developer, 2026-12-22: "robots like factorio"): what the server and its clients both know of them.
//! A robot station covers `REACH_M` round it; stations within twice that of each other are one network. Cargo robots carry what a request
//! chest's top row asks for out of the network's supply and storage chests; builder robots set what a drawn plan lays out, take away what
//! a clearing plan marks, and put back what a fire or an impact took. A robot is an item in its station's slots until it is sent out.
//! It flies from cell to cell at one speed, so a flight is told once, as it starts, and costs nothing until it ends (`Seen`, `at`).
//! shortcut: a robot flies through what stands in its way, over the ground on an arc; and at the same speed in any air or none.
use crate::blocks::{AIR, BLOCKS};
use crate::edit::{turned_of, TURNS};
use crate::items::{Stack, ITEMS};
use crate::world::{Block, World};
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// How far from a station its robots serve chests and plans, m (taste default; Factorio's square is 25 to its side, 55 for building).
pub const REACH_M: f64 = 32.0;
/// m/s, and how long a robot takes to pick up, set down or build, s (taste defaults).
pub const SPEED: f64 = 8.0;
pub const HANDLE_S: f64 = 0.5;
/// How many of one thing a cargo robot carries, and how many cells a builder does before it comes back (taste defaults).
pub const CARRIES: u16 = 8;
pub const BUILDS: usize = 8;
/// J a metre flown, and a full battery: 800 m (taste defaults: 160 W in flight, a real drone of a few kilos).
pub const J_PER_M: f64 = 20.0;
pub const BATTERY: f64 = 16_000.0;
/// What a station keeps to charge robots from, J: 125 full batteries.
pub const STORE: f64 = 2.0e6;
/// The slots of a request chest that say what it asks for: its top row. One item there asks for a full stack of it, two for two.
pub const ASKS: usize = 9;
/// A plan's longest side, cells, and its most blocks.
pub const PLAN_SIDE: i32 = 48;
pub const PLAN_CELLS: usize = 4096;
/// The same for a ship drawn in a yard in orbit, and how far any cell of a plan lies from its first corner at most.
pub const YARD_CELLS: usize = 1 << 16;
pub const PLAN_LONG: i32 = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chest {
    /// Robots take from it, players and belts fill it.
    Supply,
    /// Robots bring what its top row asks for.
    Request,
    /// Robots take from it, and put there what they have left over.
    Storage,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Cargo,
    Builder,
}

/// What a plan item in hand does to the block it is used on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    /// Two corners: what is built between them drawn on it.
    Draw,
    /// The drawn plan laid out on the block, or taken back.
    Lay,
    /// Two corners: what is built between them marked to be taken away.
    Clear,
}

struct Ids {
    station: u16,
    chests: [(u16, Chest); 3],
    robots: [(u16, Kind); 2],
    tools: [(u16, Tool); 3],
}

static IDS: LazyLock<Ids> = LazyLock::new(|| {
    let item = |n: &str| ITEMS.named(n).unwrap_or_else(|| panic!("data/items.toml has no '{n}'"));
    Ids {
        station: BLOCKS.id("robot station"),
        chests: [("supply chest", Chest::Supply), ("request chest", Chest::Request), ("storage chest", Chest::Storage)].map(|(n, c)| (BLOCKS.id(n), c)),
        robots: [("cargo robot", Kind::Cargo), ("builder robot", Kind::Builder)].map(|(n, k)| (item(n), k)),
        tools: [("building plan", Tool::Draw), ("drawn plan", Tool::Lay), ("clearing plan", Tool::Clear)].map(|(n, t)| (item(n), t)),
    }
});

pub fn is_station(m: u16) -> bool {
    m == IDS.station
}

pub fn chest(m: u16) -> Option<Chest> {
    IDS.chests.iter().find(|c| c.0 == m).map(|c| c.1)
}

/// How many of the first slots of the chest block `m` no robot, belt or chute touches: a request chest's asks.
pub fn asks(m: u16) -> usize {
    if chest(m) == Some(Chest::Request) { ASKS } else { 0 }
}

pub fn kind_of(item: u16) -> Option<Kind> {
    IDS.robots.iter().find(|r| r.0 == item).map(|r| r.1)
}

/// The item a robot of this kind is.
pub fn item_of(k: Kind) -> u16 {
    IDS.robots.iter().find(|r| r.1 == k).expect("both kinds").0
}

/// The plan item a stack is; a drawn plan with nothing on it is none.
pub fn tool(s: Stack) -> Option<Tool> {
    IDS.tools.iter().find(|t| t.0 == s.item).map(|t| t.1).filter(|t| *t != Tool::Lay || s.payload != 0)
}

/// The item of a drawn plan, its plan's number the payload.
pub fn drawn(id: u64) -> Stack {
    let item = IDS.tools.iter().find(|t| t.1 == Tool::Lay).expect("a drawn plan").0;
    Stack { payload: id, ..Stack::new(item, 1) }
}

/// A flight as clients are told it: from one cell to another in `secs`, `went` of them gone. `holds`: the item it carries, `AIR` for none.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Seen {
    pub id: u32,
    pub kind: Kind,
    pub from: Block,
    pub to: Block,
    pub secs: f32,
    pub went: f32,
    pub holds: u16,
}

impl Seen {
    /// Where the robot is `since` seconds after it was told: it hangs over its goal once there.
    pub fn at(&self, world: &World, since: f64) -> DVec3 {
        world.bodies[self.from.body as usize].centre + Flight::of(world, self).at(since)
    }
}

/// What of a flight stays the same all the way, from its body's centre: the ends' places cost most of a robot's, and a client asks for
/// a thousand of them a frame.
pub struct Flight {
    ends: [DVec3; 2],
    /// From end to end, m.
    pub far: f64,
    /// Seconds in the air, and those gone when it was told.
    fly: f64,
    went: f64,
    id: u32,
}

impl Flight {
    pub fn of(world: &World, s: &Seen) -> Flight {
        let c = world.bodies[s.from.body as usize].centre;
        let ends = [s.from, s.to].map(|b| world.block_centre(b) - c);
        // (the end of the flight is the handling: it hangs there)
        Flight { ends, far: ends[0].distance(ends[1]), fly: (s.secs as f64 - HANDLE_S).max(1e-3), went: s.went as f64, id: s.id }
    }
    /// The way from its start to its goal.
    pub fn way(&self) -> DVec3 {
        self.ends[1] - self.ends[0]
    }
    /// How far `p` is at least from all of the flight, m: neither the arc nor the lanes stray further than this from the line.
    pub fn off(&self, p: DVec3) -> f64 {
        ((self.ends[0] + self.ends[1]) * 0.5).distance(p) - self.far * 0.5 - (OVER + 6.0 + 2.0 * LANE_M + self.far * 0.15)
    }
    /// Where the robot is `since` seconds after it was told, from the body's centre.
    pub fn at(&self, since: f64) -> DVec3 {
        let share = ((self.went + since) / self.fly).clamp(0.0, 1.0);
        let p = arc(self.ends[0], self.ends[1], share);
        let up = p.normalize();
        let (side, high) = lane(self.id, self.far * share, self.far * (1.0 - share));
        p + up.cross(self.way()).normalize_or_zero() * side + up * high
    }
}

/// The room between two lanes, side by side or one over the other, m: more than a robot is wide over its rotors.
const LANE_M: f64 = 1.5;
/// How far from its ends a flight has moved over into its lane, m.
const LANE_IN_M: f64 = 3.0;
/// Lanes side by side, and one over the other.
const LANES: (u32, u32) = (3, 2);

/// How far beside and over the plain arc robot `id` flies, `gone` m from its start with `left` m to go. Robots of stations side by side
/// leave together with ids in a row, and would fly nose to tail as one long box.
fn lane(id: u32, gone: f64, left: f64) -> (f64, f64) {
    let t = (gone.min(left) / LANE_IN_M).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    let (side, high) = (id % LANES.0, id / LANES.0 % LANES.1);
    ((side as f64 - (LANES.0 - 1) as f64 * 0.5) * LANE_M * t, high as f64 * LANE_M * t)
}

/// How high over a cell's middle a robot starts and ends.
const OVER: f64 = 0.9;

/// The place `share` of the way from cell `a` to cell `b` of one body: on an arc over the ground between them.
pub fn at(world: &World, a: Block, b: Block, share: f64) -> DVec3 {
    let c = world.bodies[a.body as usize].centre;
    c + arc(world.block_centre(a) - c, world.block_centre(b) - c, share)
}

/// `at` between two places from the body's centre, and from there.
fn arc(p: DVec3, q: DVec3, share: f64) -> DVec3 {
    let way = p.lerp(q, share).normalize_or(p.normalize());
    let rise = (1.0 + p.distance(q) * 0.08).min(6.0) * (4.0 * share * (1.0 - share)).max(0.0).sqrt();
    way * (p.length() + (q.length() - p.length()) * share + OVER + rise)
}

/// The item block `m` is built of, and that a robot gets back for it.
pub fn made_of(m: u16) -> u16 {
    let base = turned_of(m);
    BLOCKS.get(base).and_then(|d| d.drops).unwrap_or(base)
}

/// Block `m` as a plan says it: the block that goes down for it, turned as it is; a lit lamp dark, an open door shut, a wall
/// of a formed machine the casing it was.
pub fn planned(m: u16) -> u16 {
    let m = crate::multiblocks::placed(m).unwrap_or(m);
    let (base, item) = (turned_of(m), made_of(m));
    if base == item { m } else { twin(item, item, BLOCKS.get(m).map_or(0, |d| d.turn)) }
}

/// The twin of `like` that lies turned `turn` (of two turns, that or its opposite), else `like`.
pub fn twin(base: u16, like: u16, turn: u8) -> u16 {
    let Some(l) = BLOCKS.get(like) else { return like };
    let find = |t: u8| BLOCKS.placeable().find(|d| d.turn == t && d.lays == l.lays && d.model == l.model && turned_of(d.id) == base).map(|d| d.id);
    find(turn).or_else(|| find(turn % 2)).unwrap_or(like)
}

/// Block `m` turned `k` quarters with the plan it is on.
pub fn turned(m: u16, k: u8) -> u16 {
    let Some(d) = BLOCKS.get(m).filter(|_| !k.is_multiple_of(4)) else { return m };
    if has_turns(m) { twin(turned_of(m), m, (d.turn + k) % 4) } else { m }
}

/// Whether block `m` has turned twins (a block with none, and an upright log or shaft among its lying twins, has not).
pub fn has_turns(m: u16) -> bool {
    let base = turned_of(m);
    BLOCKS.get(m).is_some_and(|d| BLOCKS.placeable().any(|o| o.id != m && o.lays == d.lays && o.model == d.model && turned_of(o.id) == base))
}

/// A place in a plan turned `k` quarters about its first corner.
pub fn turned_step(o: IVec3, k: u8) -> IVec3 {
    let [x, y] = TURNS[k as usize % 4];
    IVec3::new(o.x * x - o.y * y, o.x * y + o.y * x, o.z)
}

/// Whether a plan may hold block `m` standing in the world by an edit: something put there, and that a robot can carry.
pub fn holds(m: u16) -> bool {
    let item = made_of(m);
    // (a two-block thing's upper half goes with its lower; a cut piece has no row: shortcut, not planned)
    m != AIR && BLOCKS.get(m).is_some_and(|d| d.below.is_none() && d.rubble_of.is_none() && !d.falls && !d.flame) && ITEMS.known(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A conveyor turns with its plan through all four ways and back; a chest has no turns; a lit lamp is planned dark.
    #[test]
    fn a_planned_block_turns_with_its_plan() {
        let id = |n: &str| BLOCKS.id(n);
        assert_eq!([0, 1, 2, 3, 4].map(|k| turned(id("conveyor"), k)), [id("conveyor"), id("conveyor 1"), id("conveyor 2"), id("conveyor 3"), id("conveyor")]);
        assert_eq!(turned(id("conveyor 3"), 2), id("conveyor 1"));
        assert_eq!(turned(id("wooden shaft"), 1), id("wooden shaft 1"));
        assert_eq!(turned(id("wooden shaft"), 2), id("wooden shaft"));
        assert_eq!(turned(id("upright shaft"), 1), id("upright shaft"));
        assert_eq!(turned(id("chest"), 1), id("chest"));
        assert_eq!((planned(id("electric lamp lit")), planned(id("conveyor 2")), made_of(id("conveyor 2"))), (id("electric lamp"), id("conveyor 2"), id("conveyor")));
        // the way a belt runs turns as its place in the plan does
        for k in 0..4 {
            assert_eq!(crate::belt::runs(turned(id("conveyor"), k)), Some(turned_step(IVec3::X, k)));
        }
    }

    /// A robot's arc starts and ends over its cells and is over the straight line between.
    #[test]
    fn a_flight_is_an_arc_from_cell_to_cell() {
        let w = World::new(256, 32, 1);
        let a = w.block_at(w.bodies[0].centre + DVec3::Z * w.bodies[0].radius);
        let b = Block { pos: a.pos + IVec3::new(20, 5, 3), ..a };
        let over = |c: Block, p: DVec3| p.distance(w.block_centre(c));
        assert!((over(a, at(&w, a, b, 0.0)) - OVER).abs() < 1e-6 && (over(b, at(&w, a, b, 1.0)) - OVER).abs() < 1e-6);
        let c = w.bodies[0].centre;
        let (mid, line) = (at(&w, a, b, 0.5), (w.block_centre(a) + w.block_centre(b)) * 0.5);
        assert!(mid.distance(c) > line.distance(c) + 2.0);
    }

    #[test]
    fn robots_that_leave_together_keep_apart_in_the_air() {
        let w = World::new(256, 32, 1);
        let a = w.block_at(w.bodies[0].centre + DVec3::Z * w.bodies[0].radius);
        // (six stations in a row along the flight, each a metre behind the next, and one goal)
        let to = Block { pos: a.pos + IVec3::new(26, 0, 0), ..a };
        let seen = |id: u32| Seen { id, kind: Kind::Cargo, from: Block { pos: a.pos + IVec3::new(id as i32 % 6, 0, 0), ..a }, to, secs: 5.0 + HANDLE_S as f32, went: 0.0, holds: 0 };
        for first in [0, 6, 600] {
            for since in [1.0, 2.0, 2.5, 3.0, 3.8] {
                let p: Vec<DVec3> = (first..first + 6).map(|id| seen(id).at(&w, since)).collect();
                for i in 0..6 {
                    for j in 0..i {
                        assert!(p[i].distance(p[j]) > 1.3, "{i} and {j} are {:.2} m apart after {since} s", p[i].distance(p[j]));
                    }
                }
            }
        }
        // (the ends stay over the cells)
        let s = seen(5);
        assert!(s.at(&w, 0.0).distance(at(&w, s.from, to, 0.0)) < 1e-6 && s.at(&w, 9.0).distance(at(&w, s.from, to, 1.0)) < 1e-6);
    }

    /// What `Flight::off` says is so all along flights short and long: a client leaves out what it says is out of sight.
    #[test]
    fn a_flight_is_never_nearer_than_off_says() {
        let w = World::new(256, 32, 1);
        let c = w.bodies[0].centre;
        let a = w.block_at(c + DVec3::Z * w.bodies[0].radius);
        for (id, d) in [(0, IVec3::new(3, 0, 0)), (5, IVec3::new(20, 5, 3)), (3, IVec3::new(60, -50, -8)), (4, IVec3::new(0, 90, 0))] {
            let s = Seen { id, kind: Kind::Cargo, from: a, to: Block { pos: a.pos + d, ..a }, secs: 10.0, went: 0.0, holds: 0 };
            let f = Flight::of(&w, &s);
            for eye in [DVec3::X, DVec3::Y, DVec3::Z, -DVec3::Z, DVec3::ONE].map(|v| w.block_centre(a) - c + v * 70.0) {
                for k in 0..=50 {
                    assert!(f.at(k as f64 * 0.2).distance(eye) >= f.off(eye), "{d} at {k}");
                }
            }
        }
    }
}
