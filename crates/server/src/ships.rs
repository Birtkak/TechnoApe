//! Server: the spaceships ([draft]; `engine::ship` has their parts and how they fly). Landed, a ship is ordinary blocks. The place button on
//! its cockpit gathers it: every block joined to the cockpit, over the launch pad it stands on (a ship that has flown needs no pad: what a
//! player put there and is joined, but no loose ground), becomes one rigid body that this file moves (the solver leaves it alone, as a
//! balloon), with what its chests, furnaces and tanks hold kept by cell. Its pilot sits in the cockpit (`rides`), everyone else aboard
//! stands and walks in it and is carried (`phys::carried`). Down and still, it turns to the nearest quarter turn and settles back into the
//! grid's blocks.
//! At the space station (`station`) it docks: it is held beside it, its tanks are filled from the station's, and it is a stop on the way for a
//! trip its own tanks do not reach (`Goal::Via`).
//! shortcut: a ship's machines stand still in flight, and another ship or body in its way is passed through; the station has one berth.
use engine::notice::{Notice, Tone};
use engine::liftoff::{Check, Go};
use super::*;
use crate::autopilot;
use engine::blocks::{AIR, BLOCKS};
use engine::airship;
use engine::geysers;
use engine::attitude::{self, Hands, Hold};
use engine::rigid::{cell_turn, Rigid};
use engine::ship::{self, Around, Beside, Can, Craft, Crossing, Dock, Flight, Goal, Helm, Leg, Stick, Way, SHIPS};
use engine::trim::Trim;
use glam::{DQuat, IVec3};
use std::collections::HashSet;

/// Seconds on the ground before it settles into blocks.
const SETTLE_S: f64 = 1.0;
/// How hard the ground holds the deck of an airship that comes down on it, m/s2: more than a storm on its bag.
const GRIP: f64 = 8.0;
/// It rights itself, and turns into its berth, at most this fast, rad/s.
const TURN: f64 = 0.6;
/// Match speed finds a ship or the station this near, m, this near the middle of the view, rad.
const SEEN: f64 = 3000.0;
const AIMED: f64 = 0.15;
/// A knock at under this is a landing, m/s.
const SOFT: f64 = 6.0;
/// The most layers it settles higher than it stands, where the ground is uneven.
const LIFT: i32 = 3;
/// Under this share of their thrust the engines of a ship that lands, faster than this, m/s, only trim its way, and show no fire: it is seen to fall. (A
/// strong engine holds a light ship up on less, over a small moon: that fire shows.)
const TRIMS: f64 = 0.05;
const FALLS: f64 = 20.0;
/// How far over the ground a ship draws its legs and ladders up, and from where it lets them down again, m; and how long before it is there, s.
const GEAR_UP: f64 = 80.0;
const GEAR_DOWN: f64 = 50.0;
const GEAR_S: f64 = 2.0;
/// The space station fills empty tanks in this many seconds, whatever their size.
const FILL_S: f64 = 15.0;
/// How far off its berth at least a ship turns its nose to the station before it goes in, m, and how near a ship is taken in by hand, not by a
/// crossing.
const OFF: f64 = 14.0;
const NEAR: f64 = 60.0;
/// How far over a giant's cloud tops a ship is in its air, m, and how many times its weight there its engines must push to bring it out again.
const AIR_IN: f64 = 800.0;
const ENOUGH: f64 = 1.1;
/// From this high on a landing ship is brought down by a crossing: falling and braking all the way would burn its tanks dry, m.
const FAR_UP: f64 = ship::CLEAR + 1000.0;
/// A ship this near over the place it picked is over it, m.
const BESIDE: f64 = 100.0;
/// From how high up a ship that lands is given a place, m, and how fast it goes over to it, m/s.
const GIVEN: f64 = 150.0;
const SLIDE: f64 = 6.0;
/// What a trip is reckoned to burn over what it should.
pub(super) const SPARE: f64 = 1.3;
/// Air this dense at the ground brakes a ship that comes down from the station, kg/m3 (Mars's 0.02 does not).
const THICK: f64 = 0.1;
/// The most life supports of one ship that are looked at.
pub(super) const UNITS: usize = 8;
/// A ship lifts off on this many times its weight or more.
pub(super) const LEAST_LIFT: f64 = 1.1;

/// How the autopilot takes a ship somewhere: what it is set to, and what its pilot is told of it: `ship::Way`'s `short` and `say`.
pub(super) struct Plan {
    pub(super) to: Option<u16>,
    pub(super) landing: bool,
    /// Whether it leaves propellant for the way back (`ship::Way::back`).
    pub(super) back: bool,
    pub(super) short: String,
    pub(super) say: String,
}

/// Why a ship cannot go somewhere, in a word or two, and what to do about it.
pub(super) struct Not {
    pub(super) short: String,
    pub(super) say: String,
}

impl Not {
    pub(super) fn new(short: &str, say: impl Into<String>) -> Not {
        Not { short: short.into(), say: say.into() }
    }
}

/// A ship over the air with nobody aboard or near it goes on this long, s, before it lands.
const LEFT_S: f64 = 60.0;
/// Who is this near it, m, may be coming back to it: it does not set out to land.
const COMPANY: f64 = 1000.0;
/// With less of its tanks than this it no longer holds its place with nobody at the helm: the rest is for the landing.
const HOLDS: f64 = 0.3;
/// With less than this share of what a landing is reckoned to take (`ship::sink`) its pilot is told that is too little. Flown, one took 0.86 to all of
/// that (`engine::ship`'s test): so one that may just do is told too, for the other way round a ship breaks unwarned.
const LEAST: f64 = 0.95;
/// What ship `c` weighing `mass` weighs once it has changed its speed by `dv` m/s, no less than empty, kg.
pub(super) fn left(c: &Craft, mass: f64, dv: f64) -> f64 {
    (mass * (-dv * c.flow / c.thrust.max(1.0)).exp()).max(c.dry)
}

/// How far `p` is over the ground or the sea there, m, trees and what is built on it left out.
fn over_ground(world: &World, p: DVec3) -> f64 {
    let b = &world.bodies[world.nearest(p)];
    let from = p - b.centre;
    from.length() - b.height(from.normalize()).max(b.radius)
}

/// A hovering ship lands with this many seconds of hovering left over what coming down takes.
const SPARE_S: f64 = 3.0;
/// So many seconds before braking for the ground cannot wait any more, a ship left to drift lands.
const SOON_S: f64 = 5.0;
/// How far over the air's end the computer of a ship too big to land brings it before it only goes round, m.
const OVER_AIR: f64 = 300.0;
/// And this far under it one with empty tanks was falling before the world was loaded, m.
const UNDER_AIR: f64 = 60.0;
/// The seconds it takes to come to the speed that needs.
const CATCH_S: f64 = 1.0;
/// Of a huge ship's hull so many blocks feel for the ground as it falls.
const FEELS: usize = 1500;
/// Ticks between two tellings of how hard engines burn, and between two of all that burn (who has just come in).
const BURNS_TOLD: u64 = TICK_HZ as u64 / 4;
const BURNS_ALL: u64 = 2 * TICK_HZ as u64;

/// The way client `c` looks, `up` being up where it is.
pub(super) fn gaze(c: &Client, up: DVec3) -> DVec3 {
    let level = phys::tangent(c.phys.fwd, up, c.phys.fwd);
    DQuat::from_axis_angle(level.cross(up).normalize_or(DVec3::X), c.last.pitch as f64) * level
}

/// How the station's tanks, or the store of a `yard`, are filled for `kind` engines, in words.
pub(super) fn bring(yard: bool, kind: &str) -> &'static str {
    match (yard, kind == ship::CHEMICAL) {
        (false, true) => "Launch a fuel tanker.",
        (false, false) => "Launch a tanker of fusion cells.",
        (true, true) => "Put propellant canisters in the yard's store.",
        (true, false) => "Put fusion cells in the yard's store.",
    }
}

/// `s` seconds as a pilot is told them.
pub(super) fn minutes(s: f64) -> String {
    let m = (s / 60.0).round().max(1.0);
    format!("{m:.0} min")
}

/// Where a ship stands docked: over which body, its middle and its turn there, and its middle where it waits to go in.
pub(super) struct Berth {
    pub(super) over: usize,
    pub(super) at: DVec3,
    pub(super) rot: DQuat,
    pub(super) off: DVec3,
    /// How the station is turned, and how far over or under its tunnel's line the ship passes it.
    pub(super) turn: DQuat,
    pub(super) clear: f64,
}

/// The foremost cell of a hull of `shell` towards `nose`; of those as far out the one nearest the middle of the hull's box.
fn bow(shell: &[DVec3], nose: DVec3) -> DVec3 {
    let front = shell.iter().map(|c| c.dot(nose)).fold(f64::MIN, f64::max);
    let (lo, hi) = shell.iter().fold((DVec3::MAX, DVec3::MIN), |(a, b), c| (a.min(*c), b.max(*c)));
    let mid = (lo + hi) * 0.5;
    let aside = |c: &DVec3| { let d = *c - mid; (d - nose * d.dot(nose)).length_squared() };
    shell.iter().filter(|c| c.dot(nose) > front - 0.1).min_by(|a, b| aside(a).total_cmp(&aside(b))).copied().unwrap_or_default()
}

#[derive(Clone, Debug)]
pub(super) struct Ship {
    pub(super) body: u32,
    pub(super) pilot: Option<u32>,
    pub(super) flight: Flight,
    pub(super) craft: Craft,
    pub(super) shell: Vec<DVec3>,
    /// The cell that touches the station's tunnel when it docks (`bow`), known as the shell is.
    bow: DVec3,
    /// The tick its pilot was last told where it can go.
    pub(super) asked: u64,
    /// Its cockpit's cell and the way its nose points, in its own cells, and whether the grid it left ran against them (`cell_turn`).
    pub(super) helm: IVec3,
    pub(super) nose: DVec3,
    pub(super) flip: bool,
    pub(super) chests: Vec<(IVec3, Vec<Slot>)>,
    pub(super) furnaces: Vec<(IVec3, engine::furnace::Furnace)>,
    /// The charge of its batteries, J.
    pub(super) charge: Vec<(IVec3, f64)>,
    /// Who was aboard when last here, by name, and where in its cells: one who comes back stands there again, wherever it has flown.
    pub(super) riders: BTreeMap<String, DVec3>,
    /// Where its autopilot is bound, a `Goal`'s code.
    pub(super) to: Option<u16>,
    pub(super) landing: bool,
    /// On its way between two bodies, or up to the space station and down again.
    pub(super) cross: Option<Crossing>,
    /// How that crossing begins and ends (`autopilot`; None: straight up and down), and what the autopilot is at before and after it (not saved: found anew).
    pub(super) ends: Option<engine::transfer::Ends>,
    pub(super) auto: Option<autopilot::Auto>,
    /// The world its pilot flies to by hand (not saved: then it lands there by itself).
    pub(super) mark: Option<u16>,
    /// Whether it is docked at the station, and where a way down ends (neither saved: found anew; the map's pick sets it to None to have its new `aim` found).
    pub(super) dock: Dock,
    pub(super) spot: Option<DVec3>,
    /// The landing place its pilot picked (`bound_at`): the body, and the way to it from the body's middle in the body's own frame.
    pub(super) aim: Option<(u16, DVec3)>,
    /// Its cargo run, and where on it it comes down next, once it left by itself (`cargo`, saved with the runs).
    pub(super) run: cargo::Run,
    pub(super) goes: Option<cargo::Spot>,
    /// What was said of it on the pad it left by itself, for should it come to nothing (not saved).
    pub(super) stood: Option<cargo::Stand>,
    /// Whether it has left the ground since it was gathered: only then, or with nobody at the helm, it settles.
    pub(super) flew: bool,
    /// Told that something over it holds it, once a flight.
    held: bool,
    /// Its computer keeps it still beside something (match speed; not saved): what, that thing's rigid body, and whether the stick was already
    /// held as it was asked, which does not end it.
    beside: Option<(Beside, Option<u32>, bool)>,
    /// Flown by hand (`attitude`; not saved): what its computer holds, and how fast the ship turns, rad/s.
    pub(super) steer: Option<Hold>,
    /// Taken in hand low over the ground and not touched since: its computer still holds it up.
    idle: bool,
    /// Those aboard were told that its fuel is too little to hover with.
    short: bool,
    spin: DVec3,
    /// The seconds nobody has been aboard (one who left the server aboard counts as there).
    left: f64,
    /// Whether its computer is bringing it round (`catches`), and whether those aboard were told it is as low as it comes.
    caught: bool,
    sunk: bool,
    /// Too big to land, its tanks empty, and on its way down into the air or onto an airless body faster than a hull bears ([draft]): nothing holds it any
    /// more and it breaks up. Not saved: one found well under the air's end is one of these (`fly`).
    pub(super) doomed: bool,
    pub(super) still: f64,
    /// Its legs and ladders are drawn up (not saved: its cells say it, `ship::draw_gear`).
    pub(super) drawn: bool,
    /// Told why it does not settle here, once a landing.
    told: bool,
    /// The cells its life support keeps the air of (not saved: filled anew), and what it last told those aboard of it.
    pub(super) cabin: HashSet<IVec3>,
    pub(super) airs: Option<Airs>,
    pub(super) launch: liftoff::Launch,
    /// What space did to it (ADR 0610, `dangers`).
    pub(super) hurts: dangers::Hurts,
    /// The yard in orbit it was built in, its station (None: the space station), saved with the yards (`yard`).
    pub(super) yard: Option<Moored>,
    /// The huge ship it stands on (`carried`), and the cells of its own docking clamps.
    pub(super) aboard: Option<carried::Aboard>,
    pub(super) clamps: Vec<IVec3>,
    /// What a huge one's machines do in flight (not saved).
    pub(super) works: works::Works,
    /// How its trip goes by (`voyage`).
    pub(super) trip: voyage::Trip,
    /// The world it has come to from another and not landed on yet (`arrival`; not saved: then it is an ordinary landing).
    pub(super) came: Option<Came>,
}

/// A ship's trip to another world, over but for the landing: which, and whether nobody was ever there, or on its ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Came {
    pub(super) to: u16,
    pub(super) first: bool,
    pub(super) first_down: bool,
}

/// Whether block `m` is made for ships: what flies one, its hull and windows, its nose and its legs.
fn ship_made(m: u16) -> bool {
    SHIPS.of(m).is_some() || BLOCKS.get(m).is_some_and(|d| ["ship hull", "ship window", "ship nose", "landing leg", "landing foot"].iter().any(|n| d.name.contains(n)))
}

/// So many blocks left off the pad are counted, and no more.
pub(super) const LEFT_MOST: usize = 500;
/// Climbing faster than this from a world too small to go round, engines on, a ship flown by hand leaves it, m/s.
const LEAVES: f64 = 5.0;
/// How much more than a landing takes is little, as a share of that.
const LAST: f64 = 1.15;

/// A ship's place in the yard it was built in: the yard's anchor, and its first cell's from the yard's corner.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Moored {
    pub at: Block,
    pub place: IVec3,
}

impl Ship {
    /// The autopilot set to `plan`, when there is one; what the pilot is told.
    pub(super) fn bind(&mut self, name: &str, plan: Result<Plan, Not>) -> String {
        let ok = plan.is_ok();
        let (short, say) = plan.map_or_else(|n| (n.short, n.say), |p| {
            (self.to, self.landing) = (p.to, p.landing);
            (p.short, p.say)
        });
        if self.landing && self.to.is_none() && ok {
            return format!("Landing on {name}. {say}").trim_end().to_string();
        }
        format!("{name}: {short}. {say}").trim_end().to_string()
    }

    /// Its pilot takes over: the world the autopilot was bound for stays marked.
    fn keep_mark(&mut self) {
        self.mark = self.to.filter(|t| matches!(Goal::of(*t), Goal::Body(_))).or(self.mark);
    }

    /// How its weight stands over its engines, for its pilot's drawing of it.
    fn balance(&self) -> engine::trim::Shown {
        let t = &self.craft.trim;
        engine::trim::Shown { mid: t.mid.as_vec3().to_array(), nose: self.nose.truncate().as_vec2().to_array(), off: t.off.as_vec2().to_array(), even: t.even as f32, flip: self.flip }
    }
    /// The way its nose points, in its own cells.
    pub(super) fn nose(&self) -> DVec3 {
        self.nose
    }
    /// What match speed keeps it still beside.
    pub(super) fn beside(&self) -> Option<Beside> {
        self.beside.map(|h| h.0)
    }
    /// The slots of its chests in the cells `of` picks.
    pub(super) fn cargo_of(&self, of: impl Fn(IVec3) -> bool) -> impl Iterator<Item = &Vec<Slot>> {
        self.chests.iter().filter(move |c| of(c.0)).map(|c| &c.1)
    }
    /// The slots of its chests and furnaces (the ledgers count them).
    pub(super) fn cargo(&self) -> impl Iterator<Item = &Vec<Slot>> {
        self.chests.iter().map(|c| &c.1).chain(self.furnaces.iter().map(|f| &f.1.slots))
    }
}

/// How the air aboard stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Airs {
    Good,
    Leaks,
    Dry,
    /// A short circuit stopped its last life support (`dangers`).
    Broken,
}

/// A ship in flight as saved: its body, flight, cockpit cell, nose and flip, what its chests and furnaces hold, and its autopilot's goal.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShipFile {
    pub body: u32,
    pub flight: Flight,
    pub helm: IVec3,
    pub nose: DVec3,
    pub flip: bool,
    pub chests: Vec<(IVec3, Vec<Slot>)>,
    pub furnaces: Vec<(IVec3, engine::furnace::Furnace)>,
    pub charge: Vec<(IVec3, f64)>,
    pub riders: BTreeMap<String, DVec3>,
    pub to: Option<u16>,
    pub landing: bool,
    pub cross: Option<Crossing>,
}

/// Where in the helm's cell who floated beside the ship is listed: not at its very middle, as its pilot is.
pub(super) const BY_HELM: DVec3 = DVec3::new(0.5, 0.5, 0.4);

/// The ships as saved: those in flight, the propellant in each tank that stands, kg, and the cockpits that have flown.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShipsFile {
    pub flying: Vec<ShipFile>,
    pub tanks: Vec<(Block, f64)>,
    pub flown: Vec<Block>,
}

/// `v` at no more than `MOST_V`, far over what a ship reaches (some 50 km/s on fusion engines), m/s: the land under a fast one is looked at in steps of under a
/// metre, and a damaged save's speed would take the server hours of them.
fn clamped(v: DVec3) -> DVec3 {
    const MOST_V: f64 = 2e5;
    // (by its largest part first: the square of a number this big is none)
    let big = v.abs().max_element();
    if big > MOST_V { (v / big).normalize() * MOST_V } else { v.clamp_length_max(MOST_V) }
}

impl ShipsFile {
    /// Only what the world loaded can hold (a damaged save, or one of a world with other bodies): cells `on` it, numbers, and goals among its
    /// `bodies`; a ship whose crossing or goal is not there comes down by itself where it is.
    pub fn check(&mut self, on: impl Fn(&Block) -> bool, bodies: usize) {
        self.tanks.retain(|t| on(&t.0) && t.1.is_finite() && t.1 >= 0.0);
        self.flown.retain(on);
        let there = |b: u16| (b as usize) < bodies;
        for s in &mut self.flying {
            if !(s.flight.fuel.is_finite() && s.flight.v.is_finite() && s.flight.burn.is_finite()) {
                s.flight = Flight::default();
            }
            s.flight.v = clamped(s.flight.v);
            s.nose = s.nose.try_normalize().unwrap_or(DVec3::X);
            let whole = |c: &Crossing| there(c.from) && there(c.to) && c.off.abs().max_element() < 1e9 && c.all > 0.0 && c.all <= 86_400.0 && (0.0..=c.all).contains(&c.gone);
            if s.to.and_then(|t| Goal::of(t).body()).is_some_and(|t| !there(t)) || s.cross.is_some_and(|c| !whole(&c)) {
                (s.to, s.cross, s.landing) = (None, None, true);
            }
            // (a chest's slots and a furnace's are indexed whole, and a chest of another length would stop the next load)
            s.chests.iter_mut().for_each(|c| c.1.resize(items::CHEST_SLOTS, None));
            s.furnaces.iter_mut().for_each(|f| f.1 = std::mem::take(&mut f.1).whole());
            s.charge.retain(|c| c.1.is_finite() && c.1 >= 0.0);
            s.riders.retain(|_, p| p.is_finite());
        }
    }
}

/// The cell `o` grid steps from `at` on the same face; none past its edge (shortcut: a ship over a face's seam is not gathered whole).
pub(super) fn step(world: &World, at: Block, o: IVec3) -> Option<Block> {
    let (p, n) = (at.pos + o, world.bodies[at.body as usize].n);
    (p.x >= 0 && p.y >= 0 && p.x < n && p.y < n && p.z >= 0).then_some(Block { pos: p, ..at })
}

/// Whether the head over feet at `p` is in one of `cells` of `body`, or in a block beside one (the pilot's, in the cockpit).
pub(super) fn breathes(body: &Rigid, cells: &HashSet<IVec3>, p: DVec3) -> bool {
    let c = (body.to_local(p) + DVec3::Z * phys::EYE).floor().as_ivec3();
    cells.contains(&c) || body.solid(c) && SIDES.iter().any(|d| cells.contains(&(c + *d)))
}

/// Who gets up on the ground is stood at most so many blocks off, each way.
const WALKS: i32 = 3;

pub(super) const SIDES: [IVec3; 6] = [IVec3::X, IVec3::Y, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Y, IVec3::NEG_Z];

/// How long a ship of the blocks `cells` crosses from body `a` to `b`, s: its slowest engine's. `huge`: it is too big to land
/// (`Craft::orbit`). None: one of them does not reach it, or it is too small to set out there (`too_small`): what is asked where a goal is picked.
pub(super) fn trip(world: &World, cells: &[u16], a: usize, b: usize, huge: bool) -> Option<f64> {
    if too_small(world, cells, a, b).is_some() { None } else { crossing(world, cells, a, b, huge) }
}

/// `trip` of a ship on its way, whatever its size is by now: one that was let go there and lost blocks since goes on.
pub(super) fn crossing(world: &World, cells: &[u16], a: usize, b: usize, huge: bool) -> Option<f64> {
    let name = |i: usize| world.rows[i].name.as_str();
    let kinds: std::collections::BTreeSet<&str> = cells.iter().filter_map(|m| SHIPS.of(*m)).filter(|p| p.thrust > 0.0).map(|p| p.engine.as_str()).collect();
    kinds.into_iter().map(|e| ship::crossing(e, name(a), name(b), name(0), huge)).try_fold(0.0f64, |m, t| Some(m.max(t?)))
}

/// The blocks a ship takes to set out from body `a` to the far planet or moon `b` on its engines, and those it has in `cells`, where it has fewer
/// (`ship::Far::blocks`). Out there and on the way home its size is not asked.
fn too_small(world: &World, cells: &[u16], a: usize, b: usize) -> Option<(usize, usize)> {
    let name = |i: usize| world.rows[i].name.as_str();
    let f = ship::far(kind_of(cells), name(a), name(b)).filter(|f| f.reaches(name(b)) && !f.reaches(name(a)))?;
    let has = cells.iter().filter(|m| **m != AIR).count();
    (has < f.blocks).then_some((f.blocks, has))
}

/// Takes what ship `s` burns on a far way out of its chests, each `item` leaving what is left of it in its place; the items used and made. None:
/// there are too few, and nothing is taken.
fn burn_far(s: &mut Ship, f: &ship::Far) -> Option<[(u16, i64); 2]> {
    let (item, left) = (ITEMS.named(&f.item)?, ITEMS.named(&f.leaves)?);
    let want = f.takes(s.craft.dry) as usize;
    let of = |x: &Slot| x.is_some_and(|x| x.item == item);
    if s.chests.iter().flat_map(|c| &c.1).filter(|x| of(x)).count() < want {
        return None;
    }
    // (one to a slot, as `Ships::parse` asks)
    s.chests.iter_mut().flat_map(|c| &mut c.1).filter(|x| of(x)).take(want).for_each(|x| *x = Some(Stack::new(left, 1)));
    Some([(item, -(want as i64)), (left, want as i64)])
}

/// Whether ship `s` holds what `burn_far` takes.
fn holds_far(s: &Ship, f: &ship::Far) -> bool {
    let item = ITEMS.named(&f.item);
    s.chests.iter().flat_map(|c| &c.1).filter(|x| x.is_some_and(|x| Some(x.item) == item)).count() >= f.takes(s.craft.dry) as usize
}

/// The kind of engine a ship of the blocks `cells` flies on (it has one: `gather`).
pub(super) fn kind_of(cells: &[u16]) -> &'static str {
    cells.iter().filter_map(|m| SHIPS.of(*m)).find(|p| p.thrust > 0.0).map_or(ship::CHEMICAL, |p| p.engine.as_str())
}

/// What the pilot is told of the way to `to`.
fn way(to: u16, plan: Result<Plan, Not>) -> Way {
    match plan {
        Ok(p) => Way { to, can: Can::Go, back: p.back, short: p.short, say: p.say },
        Err(n) => Way { to, can: Can::No, back: true, short: n.short, say: n.say },
    }
}

/// What a ship's station is called: its own yard or the space station.
fn port(y: Option<Moored>) -> &'static str {
    if y.is_some() { "Shipyard" } else { "Space station" }
}

/// What those aboard are told when the station ship `s` is bound for is there no more.
fn gone(s: &Ship) -> &'static str {
    if matches!(s.to.map(Goal::of), Some(Goal::Host(_))) {
        return "The big ship left, or its docking clamp is taken: the ship lands.";
    }
    match s.yard {
        Some(_) if s.craft.orbit => "The yard is gone: the ship keeps circling.",
        Some(_) => "The yard is gone: the ship lands.",
        None => "The space station is gone: the ship lands.",
    }
}

/// How fast the frame of body `f` turns against the stars, rad/s about its axis, in the frame.
pub(super) fn turning(world: &World, f: usize) -> DVec3 {
    let q = |h: f64| world.pose(f, world.time + h).rot;
    (q(-0.5).inverse() * q(0.5)).to_scaled_axis()
}

/// Whether `m` is ground a ship must not take along though it lies in the edits: rock, rubble, sand.
fn ground(m: u16) -> bool {
    BLOCKS.get(m).is_none_or(|d| d.falls || d.rubble.is_some() || d.rubble_of.is_some())
}

/// Block `m` turned to face `want` (0 to 3): its twin of that turn, or of as near as it has.
fn turned(m: u16, want: usize) -> u16 {
    let Some(d) = BLOCKS.get(m) else { return m };
    let base = if d.turn == 0 { d.name.as_str() } else { d.name.rsplit_once(' ').map_or(d.name.as_str(), |x| x.0) };
    let twin = |t: usize| BLOCKS.placeable().find(|e| e.turn as usize == t && if t == 0 { e.name == base } else { e.name.strip_prefix(base).is_some_and(|r| r == format!(" {t}")) }).map(|e| e.id);
    twin(want).or_else(|| twin(want % 2)).unwrap_or(m)
}

/// A ship of `blocks` as flown, and its kind of engine; or what it lacks.
pub(super) fn fitted(blocks: &[u16]) -> Result<(Craft, &'static str), String> {
    let craft = Craft::of(blocks);
    if craft.engines == 0 {
        return Err("this ship has no engine: put a ship engine under it, joined to the hull".into());
    }
    // (one kind of engine and its fuel: `Flight::fuel` is one store)
    let parts = || blocks.iter().filter_map(|m| SHIPS.of(*m));
    let kind = kind_of(blocks);
    if parts().any(|p| p.thrust > 0.0 && p.engine != kind || p.feeds().is_some_and(|k| k != kind)) {
        return Err("two kinds of engine or fuel aboard: a fusion engine holds its own fusion cells, so take the kerosene engines and fuel tanks off, or the fusion engine".into());
    }
    if craft.tank <= 0.0 {
        return Err("this ship has no fuel tank".into());
    }
    Ok((craft, kind))
}

/// Why the blocks round a helm cannot fly.
pub(super) struct Grounded {
    pub(super) why: String,
    /// What is wrong in a word or two and the blocks at fault, steps from the helm; none of what is not there.
    pub(super) wrong: &'static str,
    pub(super) at: Vec<IVec3>,
    /// The line about the engines or the fuel says it too.
    pub(super) listed: bool,
}

impl From<String> for Grounded {
    fn from(why: String) -> Grounded {
        Grounded { why, wrong: "", at: Vec::new(), listed: false }
    }
}

/// What a piece `m` of a machine of many blocks does for a ship: what its heart does.
fn part(m: u16) -> Option<&'static ship::Part> {
    SHIPS.of(engine::multiblocks::formed(m).map_or(m, |p| p.cells[0].1[0].formed(0)))
}

/// The box of `steps`, its least corner and its size, and where a step is in it; `flip`: its y runs the other way (`cell_turn`).
pub(super) fn boxed(steps: &[IVec3], flip: bool) -> (IVec3, impl Fn(IVec3) -> IVec3) {
    let (lo, hi) = steps.iter().fold((IVec3::MAX, IVec3::MIN), |(lo, hi), o| (lo.min(*o), hi.max(*o)));
    (hi - lo + 1, move |o: IVec3| IVec3::new(o.x - lo.x, if flip { hi.y - o.y } else { o.y - lo.y }, o.z - lo.z))
}

/// The way helm `m` looks, in the cells of its box.
pub(super) fn looks(m: u16, flip: bool) -> IVec3 {
    let turn = engine::edit::TURNS[BLOCKS.get(m).map_or(0, |d| d.turn as usize)];
    IVec3::new(turn[0], if flip { -turn[1] } else { turn[1] }, 0)
}

impl Ship {
    /// A ship just made of `body` with its cockpit at `helm`, its nose along `nose` in its cells.
    pub(super) fn new(body: &Rigid, craft: Craft, fuel: f64, helm: IVec3, nose: DVec3, flip: bool) -> Ship {
        let shell = ship::shell(body);
        let (bow, craft) = (bow(&shell, nose), Craft { area: ship::area(body), trim: Trim::of(body, flip), ..craft });
        Ship { body: body.id, pilot: None, flight: Flight { fuel, ..Default::default() }, craft, shell, bow, asked: 0, helm, nose, flip, chests: Vec::new(), furnaces: Vec::new(), charge: Vec::new(), riders: BTreeMap::new(), to: None, landing: false, cross: None, ends: None, auto: None, mark: None, dock: Dock::Away, spot: None, aim: None, run: Default::default(), goes: None, stood: None, flew: false, still: 0.0, told: false, drawn: false, held: false, cabin: HashSet::new(), airs: None, launch: Default::default(), hurts: Default::default(), beside: None, steer: None, idle: false, short: false, spin: DVec3::ZERO, left: 0.0, caught: false, sunk: false, doomed: false, yard: None, aboard: None, clamps: if craft.orbit { carried::clamps(body) } else { Vec::new() }, works: Default::default(), trip: Default::default(), came: None }
    }
}

/// What the standing `of`, each with what it holds at most, hold now by `tanks`, and at most, kg.
pub(super) fn level(tanks: &BTreeMap<PileKey, f64>, of: &[(PileKey, f64)]) -> (f64, f64) {
    (of.iter().filter_map(|r| tanks.get(&r.0)).sum(), of.iter().map(|r| r.1).sum())
}

impl Server {
    /// The columns of the launch pad `p` is a cell of: all of it that joins, and a gap of one block with pad on its four sides and nothing built in
    /// it (dug out, or skipped under somebody's feet): what stands over that is the ship's as well, not left hanging there at lift-off.
    pub(super) fn pad_from(&self, p: Block) -> BTreeSet<(i32, i32)> {
        let (mut over, mut todo) = (BTreeSet::new(), vec![p]);
        while let Some(b) = todo.pop() {
            if self.world.block(b) != *ship::PAD_ID || over.len() > 4096 || !over.insert((b.pos.x, b.pos.y)) {
                continue;
            }
            todo.extend(SIDES.iter().filter(|s| s.z == 0).filter_map(|s| step(&self.world, b, *s)));
        }
        let beside = |(x, y): (i32, i32)| [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)];
        let at = |(x, y): (i32, i32), z: i32| self.world.block(Block { pos: IVec3::new(x, y, p.pos.z + z), ..p });
        // (in a pad laid flush the gap is ground: what stands on that is the base's)
        let bare = |c: (i32, i32)| at(c, 0) == AIR || ground(at(c, 0)) && at(c, 1) == AIR;
        let gaps: Vec<(i32, i32)> = over.iter().flat_map(|c| beside(*c)).filter(|c| !over.contains(c) && beside(*c).iter().all(|n| over.contains(n)) && bare(*c)).collect();
        over.extend(gaps);
        over
    }

    /// The launch pad's block right under the place `from` a cockpit at `at`.
    pub(super) fn pad_under(&self, at: Block, from: IVec3) -> Option<Block> {
        (1..=ship::LONGEST).filter_map(|z| step(&self.world, at, from - IVec3::Z * z)).find(|b| self.world.block(*b) == *ship::PAD_ID)
    }

    /// How many blocks joined to the ship `steps` round the cockpit at `at` stay behind as they stand off its pad: only what is made for ships (`ship_made`), or the
    /// stairs, wires and belts that touch it would count. At most `LEFT_MOST` are looked at.
    fn left_behind(&self, at: Block, steps: &[IVec3]) -> usize {
        let Some(pad) = self.pad_under(at, IVec3::ZERO).or_else(|| self.pad_under(at, IVec3::X)) else { return 0 };
        let over = self.pad_from(pad);
        let ours: HashSet<IVec3> = steps.iter().copied().collect();
        let (mut left, mut todo) = (HashSet::new(), steps.to_vec());
        while let Some(o) = todo.pop() {
            for n in SIDES.iter().map(|s| o + *s).filter(|n| !ours.contains(n)) {
                let Some(b) = step(&self.world, at, n) else { continue };
                let off = b.pos.z > pad.pos.z && !over.contains(&(b.pos.x, b.pos.y));
                if off && left.len() < LEFT_MOST && self.world.edit(b).is_some_and(ship_made) && left.insert(n) {
                    todo.push(n);
                }
            }
        }
        left.len()
    }

    /// What a ship's chests, furnaces and tanks hold, with the cells it is made of (steps from its cockpit), or why it cannot be one.
    pub(super) fn hull(&self, at: Block) -> Result<Vec<IVec3>, String> {
        self.joined(at, false)
    }

    /// `hull`; `bare`: also of what stands on no launch pad, by what is joined to the cockpit and is no ground.
    pub(super) fn joined(&self, at: Block, bare: bool) -> Result<Vec<IVec3>, String> {
        // the pad under it: all of it that joins, by column (an airship asks for none)
        let float = airship::is_wheel(self.world.block(at));
        let under = |from: IVec3| if float { None } else { self.pad_under(at, from) };
        let mut over = BTreeSet::new();
        let mut pad = under(IVec3::ZERO);
        if let Some(p) = pad {
            over = self.pad_from(p);
        } else if let Some(p) = under(IVec3::X) {
            // (the one gap may be under the cockpit itself)
            over = self.pad_from(p);
            pad = Some(p).filter(|_| over.contains(&(at.pos.x, at.pos.y)));
        }
        if pad.is_none() && !float && !bare && !self.flown.contains(&key(at)) {
            return Err("build the ship on a launch pad: lay launch pad blocks under it, so it knows what is ship and what is base".into());
        }
        let mut cells = std::collections::BTreeSet::from([[0, 0, 0]]);
        let mut todo = vec![IVec3::ZERO];
        while let Some(o) = todo.pop() {
            // (cloth is sewn to cloth along its edges too)
            let cloth = float && step(&self.world, at, o).is_some_and(|b| airship::is_cloth(self.world.block(b)));
            let edges = if cloth { &airship::EDGES[..] } else { &[] };
            for s in SIDES.iter().chain(edges) {
                let n = o + *s;
                let Some(b) = step(&self.world, at, n) else { continue };
                let Some(m) = self.world.edit(b).filter(|m| *m != AIR && *m != *ship::PAD_ID) else { continue };
                if s.element_sum().abs() != 1 && !airship::is_cloth(m) {
                    continue;
                }
                let mine = if pad.is_some() { over.contains(&(b.pos.x, b.pos.y)) && b.pos.z > pad.unwrap().pos.z } else { !ground(m) && !(float && self.ashore(at, b)) };
                if !mine || !cells.insert(n.to_array()) {
                    continue;
                }
                if cells.len() > ship::MOST || n.abs().max_element() >= ship::LONGEST {
                    return Err(format!("too big to fly: a ship has at most {} blocks and is under {} m long", ship::MOST, ship::LONGEST));
                }
                todo.push(n);
            }
        }
        let steps: Vec<IVec3> = cells.into_iter().map(IVec3::from_array).collect();
        // (long arms both ways from the helm: a box of it all would be more than a body holds)
        let (lo, hi) = steps.iter().fold((IVec3::MAX, IVec3::MIN), |(lo, hi), o| (lo.min(*o), hi.max(*o)));
        if (hi - lo + 1).max_element() > ship::LONGEST {
            return Err(format!("too big to fly: a ship is at most {} m long, wide and high", ship::LONGEST));
        }
        Ok(steps)
    }

    /// Client i's place button on the cockpit standing at `at`: the ship round it gathered into a body and the client in its seat; or told
    /// what it still needs.
    pub(super) fn use_helm(&mut self, i: usize, at: Block, changed: &mut Vec<(Block, u16)>) {
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || c.seat.is_some() || c.spectator || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH {
            return;
        }
        let now = self.tick0.wrapping_add(self.tick);
        if now.wrapping_sub(c.helm_used) < TICK_HZ as u64 / 2 && c.helm_used != 0 {
            return;
        }
        self.clients[i].helm_used = now;
        // (what it lacks and which keys fly it stand in the checklist: no card says it too)
        match self.gather(Some(i), at, changed) {
            Ok((k, ready)) => {
                self.sit_helm(i, k);
                if let Some(line) = ready {
                    self.clients[i].tell(Notice::told(Tone::Info, "ship", &line));
                }
            }
            Err(e) => self.tell_faults(i, at, e),
        }
    }

    /// The ship round the helm at `at`, and for an airship what its pilot is told; or why it cannot fly. For client i; None: it leaves by itself (`cargo`).
    pub(super) fn gather(&mut self, i: Option<usize>, at: Block, changed: &mut Vec<(Block, u16)>) -> Result<(usize, Option<String>), Grounded> {
        let steps = self.hull(at)?;
        let cell = |o: IVec3| Block { pos: at.pos + o, ..at };
        let blocks: Vec<u16> = steps.iter().map(|o| self.world.block(cell(*o))).collect();
        let those = |f: &dyn Fn(u16) -> bool| -> Vec<IVec3> { steps.iter().zip(&blocks).filter(|c| f(*c.1)).map(|c| *c.0).collect() };
        let grounded = |why: String, wrong: &'static str, at: Vec<IVec3>, listed: bool| Err(Grounded { why, wrong, at, listed });
        let seats = those(&ship::is_helm);
        if seats.len() > 1 {
            return grounded("this ship has more than one seat to fly it from: take one out".into(), "Two seats", seats, false);
        }
        let float = airship::is_wheel(self.world.block(at));
        // shortcut: what pipes, pressure tanks and works' tanks hold is not carried; when a ship wants plumbing, carry it by cell as the chests
        let wet = |o: &&IVec3| self.pipes.net.units(cell(**o)).is_some_and(|u| u > 0) || self.ins.tanks.get(&key(cell(**o))).is_some_and(|t| t.iter().any(|u| *u > 0.0))
            // (an airship burns none of the propellant in a fuel tank, and has no store for it)
            || float && self.tanks.get(&key(cell(**o))).is_some_and(|kg| *kg > 0.0);
        if let Some(o) = steps.iter().find(wet) {
            let why = format!("the {} aboard still holds something and would spill it: empty it first", BLOCKS.get(self.world.block(cell(*o))).map_or("pipe", |d| d.name.as_str()));
            return grounded(why, "Not empty", steps.iter().filter(wet).copied().collect(), false);
        }
        // (a machine of many blocks goes whole or not at all)
        let ours: HashSet<IVec3> = steps.iter().copied().collect();
        for (o, m) in steps.iter().zip(&blocks) {
            let Some(p) = engine::multiblocks::formed(*m) else { continue };
            let mut hearts = engine::multiblocks::owners(&self.world, cell(*o)).peekable();
            let aboard = |h: Block| -> Vec<IVec3> { engine::multiblocks::cells_of(&self.world, h).iter().map(|c| c.pos - at.pos).collect() };
            let lost = hearts.peek().is_none().then(|| vec![*o]).or_else(|| hearts.map(aboard).find(|v| v.iter().any(|c| !ours.contains(c))));
            if let Some(pieces) = lost {
                let how = if float { "join all of it to the airship, or take it off" } else { "lay launch pads under the whole of it" };
                return grounded(format!("the {} is not all aboard: {how}", p.name), "Not whole", pieces.into_iter().filter(|c| ours.contains(c)).collect(), false);
            }
        }
        if float {
            let Some(i) = i else { return grounded("an airship has no autopilot".into(), "", Vec::new(), false) };
            let (words, kept) = match self.airship_ready(i, at, &steps) {
                Ok(r) => r,
                Err(no) if no.name == "Fuel" => return grounded(no.say, "No fuel", those(&|m| airship::AIRSHIPS.of(m).is_some_and(|p| p.pushes == 0.0 && p.turns == 0)), true),
                Err(no) => return grounded(no.say, "", Vec::new(), true),
            };
            self.moored.remove(&key(at));
            let k = self.cast_off(self.clients[i].creative, at, &steps, &blocks, Craft::of(&blocks), 0.0, changed);
            let s = &mut self.ships[k];
            s.launch = Default::default();
            // (it stands until it is asked to climb: the wind on its bag would shift it, and it would land again under its pilot)
            s.still = self.dt;
            let body = self.world.rigid.get(s.body).expect("just spawned");
            self.bags.insert(s.body, airships::Aloft::of(body, s.helm, kept));
            return Ok((k, words));
        }
        let (craft, kind) = match fitted(&blocks) {
            Ok(f) => f,
            Err(why) => {
                // (what is not there is nowhere; of two kinds the lesser one is in the way)
                let craft = Craft::of(&blocks);
                let missing = craft.engines == 0 || craft.tank <= 0.0;
                let kind = kind_of(&blocks);
                let of = |own: bool| those(&|m| part(m).is_some_and(|p| (p.thrust > 0.0 || p.feeds().is_some()) && own != (p.thrust > 0.0 && p.engine != kind || p.feeds().is_some_and(|k| k != kind))));
                let (own, other) = (of(true), of(false));
                return grounded(why, "Wrong kind", if missing { Vec::new() } else if own.len() < other.len() { own } else { other }, missing);
            }
        };
        let creative = i.is_some_and(|i| self.clients[i].creative);
        let fuel = if creative { craft.tank } else { steps.iter().filter_map(|o| self.tanks.get(&key(cell(*o)))).sum::<f64>().min(craft.tank) };
        if fuel <= 0.0 {
            let why = if kind == ship::CHEMICAL { "the tanks are empty: use propellant canisters on a fuel tank to fill it" } else { "the engine is empty: use fusion cells on it to fill it" };
            return grounded(why.into(), "No fuel", those(&|m| part(m).is_some_and(|p| p.fuel > 0.0)), true);
        }
        let g = self.world.gravity(self.world.block_centre(at)).length();
        let lift = craft.thrust / ((craft.dry + fuel) * g);
        if lift < LEAST_LIFT {
            let need = ((craft.dry + fuel) * g * 1.3 / (craft.thrust / craft.engines as f64)).ceil();
            let why = format!("too heavy to lift off: it needs {need:.0} engines like these instead of {}, or fewer blocks", craft.engines);
            return grounded(why, "Too weak", those(&|m| part(m).is_some_and(|p| p.thrust > 0.0)), true);
        }
        let left = self.left_behind(at, &steps);
        let k = self.cast_off(creative, at, &steps, &blocks, craft, fuel, changed);
        self.ships[k].launch.left = left;
        Ok((k, None))
    }

    /// The blocks `blocks`, `steps` from the helm at `at`, out of the grid and into a body, with what they hold: `craft` its numbers
    /// and `fuel` in its tanks (`creative`: its pilot plays so).
    #[allow(clippy::too_many_arguments)]
    fn cast_off(&mut self, creative: bool, at: Block, steps: &[IVec3], blocks: &[u16], craft: Craft, fuel: f64, changed: &mut Vec<(Block, u16)>) -> usize {
        let cell = |o: IVec3| Block { pos: at.pos + o, ..at };
        let run = self.takes_run(at);
        let (rot, flip) = cell_turn(&self.world, at);
        let (dims, local) = boxed(steps, flip);
        let mut cells = vec![AIR; (dims.x * dims.y * dims.z) as usize];
        let (mut chests, mut furnaces, mut charge, mut names) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        // (the air its life support has filled the cabin with goes along)
        let kept: HashSet<Block> = steps.iter().filter_map(|o| self.rooms.get(&key(cell(*o)))).flatten().copied().collect();
        let cabin = kept.iter().map(|b| local(b.pos - at.pos)).collect();
        for (&o, &m) in steps.iter().zip(blocks) {
            let (b, c) = (cell(o), local(o));
            cells[((c.z * dims.y + c.y) * dims.x + c.x) as usize] = m;
            let mut has = self.chests.remove(&key(b));
            // (in creative the tanks are full, and so is the life support)
            if creative && ship::is_air(m) && !has.as_ref().is_some_and(|s| luna::has_oxygen(s)) {
                let slots = has.get_or_insert_with(|| vec![None; items::CHEST_SLOTS]);
                if let Some(free) = slots.iter_mut().find(|s| s.is_none()) {
                    *free = ITEMS.named("oxygen tank").map(|t| Stack::new(t, 1));
                    if let Some(t) = *free {
                        *self.item_made.entry(t.item).or_default() += 1;
                    }
                }
            }
            chests.extend(has.map(|s| (c, s)));
            names.extend(self.labels.cells.remove(&key(b)).map(|n| (c.to_array(), n)));
            furnaces.extend(self.furnaces.remove(&key(b)).map(|f| (c, f)));
            charge.extend(self.elec.stored.remove(&key(b)).map(|j| (c, j)));
            self.tanks.remove(&key(b));
        }
        let mates = self.seated_mates(&steps.iter().map(|o| cell(*o)).collect());
        for &o in steps {
            let b = cell(o);
            self.world.set_block(b, AIR);
            changed.push((b, AIR));
        }
        let first = !self.flown.remove(&key(at));
        let nose = looks(blocks[steps.iter().position(|o| *o == IVec3::ZERO).unwrap()], flip).as_dvec3();
        let helm = local(IVec3::ZERO);
        let id = self.world.rigid.spawn(dims, cells, DVec3::ZERO, rot, false);
        self.labels.aboard.extend(names.into_iter().map(|(c, n)| ((id, c), n)));
        let centre = self.world.block_centre(at);
        let body = self.world.rigid.get_mut(id).expect("just spawned");
        body.pos = centre - (body.to_world(helm.as_dvec3() + 0.5) - body.pos);
        let made = Ship::new(body, craft, fuel, helm, nose, flip);
        self.ships.push(Ship { chests, furnaces, charge, cabin, run, launch: liftoff::Launch::held(first), ..made });
        let k = self.ships.len() - 1;
        for (i, b) in mates {
            self.stay_seated(i, k, local(b.pos - at.pos));
        }
        k
    }

    /// Client i in ship k's seat.
    pub(super) fn sit_helm(&mut self, i: usize, k: usize) {
        let c = &mut self.clients[i];
        self.ships[k].pilot = Some(c.player.id);
        c.rides = true;
        self.hold_pilot(k, None);
    }

    /// Whether ship k goes round and round with its engines off: it needs nobody at the helm while someone is aboard.
    fn coasts(&self, k: usize) -> bool {
        let s = &self.ships[k];
        !self.bags.contains_key(&s.body) && self.world.rigid.get(s.body).and_then(|b| self.path(b.pos, s.flight.v)).is_some_and(|p| p.stays())
    }

    /// Whether ship k goes too fast to ever come round again with its engines off.
    fn leaves_for_good(&self, k: usize) -> bool {
        let s = &self.ships[k];
        self.world.rigid.get(s.body).and_then(|b| self.path(b.pos, s.flight.v)).is_some_and(|p| p.stays() && p.high.is_infinite())
    }

    /// Whether ship k, its helm left, waits where it goes with its engines off or holds its place, and does not land: over the air, where who got out
    /// of it goes the same way beside it.
    fn waits(&self, k: usize) -> bool {
        let s = &self.ships[k];
        let Some(p) = self.world.rigid.get(s.body).map(|b| b.pos) else { return false };
        !self.bags.contains_key(&s.body) && !s.craft.orbit && !self.world.bodies[self.world.near(p)].gas && self.world.altitude(p) > ship::LOW
    }

    /// Whether a living player is in or near a ship at `p`.
    fn company(&self, p: DVec3) -> bool {
        self.clients.iter().any(|c| !c.spectator && c.vitals.dead.is_none() && c.phys.pos.distance(p) < COMPANY)
    }

    /// Why block `m` cannot go into cell `at` of ship k in flight; None if it can: its blocks can be mined (bugs/2026-12-23_20-23-25), all but
    /// what it cannot fly without, and none placed.
    pub(super) fn ship_forbids(&self, k: usize, at: IVec3, m: u16) -> Option<&'static str> {
        if m != AIR {
            return Some("land first: in flight a ship's blocks can be mined, but none placed");
        }
        let mut b = self.world.rigid.get(self.ships[k].body)?.clone();
        let old = b.cell(at);
        if ship::is_helm(old) || airship::is_wheel(old) {
            return Some("land first: this is what the ship is flown from");
        }
        if self.bags.contains_key(&b.id) || SHIPS.of(old).is_none() && engine::multiblocks::formed(old).is_none() {
            return None;
        }
        // (a large engine or tank is none any more with a piece gone)
        let hearts: Vec<IVec3> = engine::multiblocks::reach().iter().map(|d| at - *d).filter(|h| engine::multiblocks::heart(b.cell(*h)).is_some()).collect();
        b.set_cells([(at, AIR)]);
        for h in hearts {
            let set = engine::multiblocks::settle_in(&|c| b.cell(c), h);
            b.set_cells(set);
        }
        fitted(&b.cells).is_err().then_some("land first: without this the ship has no engine or no tank left")
    }

    /// Ship k flies on as what client i's mining left of it: its weight, engines, tanks and hull looked at again; what a block gone held goes to
    /// the client, and what it has no room for falls beside it.
    pub(super) fn refit(&mut self, i: usize, k: usize) {
        let s = &mut self.ships[k];
        let Some(b) = self.world.rigid.get(s.body) else { return };
        let craft = Craft { area: ship::area(b), trim: Trim::of(b, s.flip), orbit: s.craft.orbit, ..Craft::of(&b.cells) };
        // (an airship has no fuel in tanks: its `Flight::fuel` stays as it is)
        if let Some(a) = self.bags.get(&s.body) {
            let new = airships::Aloft::of(b, s.helm, a.kept);
            self.bags.insert(s.body, new);
        } else {
            s.flight.fuel = s.flight.fuel.min(craft.tank);
        }
        s.shell = ship::shell(b);
        s.bow = bow(&s.shell, s.nose);
        // (no life support left: its air goes, for `air_ship` looks at a ship with one alone)
        let airless = s.craft.air && !craft.air;
        if airless {
            s.cabin.clear();
            s.airs = Some(Airs::Dry);
        }
        s.craft = craft;
        s.hurts.holes.retain(|h| b.solid(IVec3::from_array(*h)));
        s.hurts.faults.retain(|f| b.solid(IVec3::from_array(f.at)));
        let gone = |c: &IVec3| b.cell(*c) == AIR;
        let mut out: Vec<Stack> = s.chests.iter().filter(|x| gone(&x.0)).flat_map(|x| x.1.iter().flatten().copied()).collect();
        out.extend(s.furnaces.iter().filter(|x| gone(&x.0)).flat_map(|x| x.1.slots.iter().flatten().copied()));
        // (a sign's text is no thing to have)
        out.retain(|x| !engine::signs::is_text(x));
        s.chests.retain(|x| !gone(&x.0));
        s.furnaces.retain(|x| !gone(&x.0));
        s.charge.retain(|x| !gone(&x.0));
        let v = s.flight.v;
        if airless {
            self.tell_aboard(&self.ships[k], Tone::Bad, "air", "The life support is gone, and the cabin's air with it.");
        }
        let c = &mut self.clients[i];
        c.inv_dirty |= !out.is_empty();
        let left: Vec<Stack> = out.into_iter().filter_map(|st| Some(items::give(&mut c.slots, st)).filter(|n| *n > 0).map(|n| Stack { n, ..st })).collect();
        let p = c.phys.pos;
        if !left.is_empty() {
            self.let_go(p, v, left, (0, 0), 0);
        }
    }

    /// Ship k's seat in the world.
    fn seat_of(&self, k: usize) -> Option<DVec3> {
        let s = &self.ships[k];
        self.world.rigid.get(s.body).map(|b| b.to_world(s.helm.as_dvec3() + DVec3::new(0.5, 0.5, 0.3)))
    }

    /// Ship k's pilot in its seat where the ship is now. (Its place to stand is nowhere: jump and down fly, `phys::sit`.)
    /// Flown by hand (`was`: how the ship was turned a tick ago), its look goes round with the ship.
    fn hold_pilot(&mut self, k: usize, was: Option<DQuat>) {
        let (Some(seat), Some(id)) = (self.seat_of(k), self.ships[k].pilot) else { return };
        if let Some(c) = self.clients.iter_mut().find(|c| c.player.id == id) {
            c.seat = Some((seat, DVec3::INFINITY));
            (c.phys.pos, c.phys.vel) = (seat, DVec3::ZERO);
            c.player.pos = seat.to_array();
            if let (Some(was), Some(b)) = (was.filter(|_| self.ships[k].steer.is_some()), self.world.rigid.get(self.ships[k].body)) {
                c.phys.fwd = phys::tangent(b.rot * was.inverse() * c.phys.fwd, b.rot * DVec3::Z, c.phys.fwd);
            }
        }
    }

    /// Client i stood beside the cell middle `mid`, on the nearest open place round it; its seat let go.
    /// False: under way with no room inside, it stays in its seat.
    pub(super) fn stand_by(&mut self, i: usize, mid: DVec3) -> bool {
        let up = phys::up(&self.world, mid);
        let (a, b) = up.any_orthonormal_pair();
        let tries = [0.0, 0.5, 1.0, -1.0, 1.5, 2.0].into_iter().flat_map(|h| [1.0, 1.3, 1.7].into_iter().flat_map(move |r| (0..8).map(move |k| (h, r, k as f64 * std::f64::consts::FRAC_PI_4))));
        let open: Vec<DVec3> = tries.map(|(h, r, t)| mid - up * 0.49 + up * h + (a * t.cos() + b * t.sin()) * r).filter(|p| !phys::blocked(&self.world, *p)).collect();
        // (one with a floor under it first: beside a cockpit in the nose is only air)
        let floor = |p: &&DVec3| phys::blocked(&self.world, **p - up * 0.6);
        // (and aboard a ship not through its wall: out there it is left behind)
        let near = |p: &&DVec3| {
            self.world.rigid.deck(mid).is_none_or(|b| {
                let (from, to) = (b.to_local(mid), b.to_local(**p + up * 0.9));
                (0..=16).map(|k| from.lerp(to, k as f64 / 16.0).floor().as_ivec3()).all(|c| c == from.floor().as_ivec3() || !b.solid(c))
            })
        };
        // (an open cockpit: beside the seat on the ship, not over its edge)
        let within = |p: &&DVec3| self.world.rigid.deck(mid).is_none_or(|b| b.aboard(b.to_local(**p)));
        let inside = open.iter().find(|p| floor(p) && near(p) && within(p)).or_else(|| open.iter().find(|p| near(p) && within(p)));
        // (nothing beside it, a pod between others: the nearest place to stand on the way out over them, air or not)
        let out = || {
            let b = self.world.rigid.deck(mid)?;
            let from = b.to_local(mid).floor().as_ivec3();
            let (mut seen, mut todo) = (HashSet::from([from]), VecDeque::from([from]));
            while let Some(c) = todo.pop_front() {
                let p = b.to_world(c.as_dvec3() + DVec3::new(0.5, 0.5, 0.01));
                if !b.solid(c) && b.solid(c - IVec3::Z) && !phys::blocked(&self.world, p) {
                    return Some(p);
                }
                let inside = |n: &IVec3| n.cmpge(IVec3::ZERO).all() && n.cmplt(b.dims).all();
                todo.extend(engine::pipes::FACES.map(|d| c + d).into_iter().filter(|n| inside(n) && (!b.solid(*n) || engine::voyage::is_pod(b.cell(*n))) && seen.insert(*n)));
            }
            None
        };
        // (else on top of the seat; who only steps in from beside it, on the roof over that)
        let rides = self.clients[i].rides;
        let over = || {
            let b = self.world.rigid.deck(mid)?;
            let c = b.to_local(mid).floor().as_ivec3();
            let roof = (c.z + 1..=if rides { c.z + 1 } else { b.dims.z }).map(|z| b.to_world(c.with_z(z).as_dvec3() + DVec3::new(0.5, 0.5, 0.01)));
            roof.into_iter().find(|p| !phys::blocked(&self.world, *p) && within(&p))
        };
        // (else off the ship, only where one floats along with it: from one under its engines, between two worlds or low over the ground one would
        // be left behind or fall)
        let sails = self.world.rigid.deck(mid).and_then(|b| self.ships.iter().position(|s| s.body == b.id && s.flew && s.still == 0.0 && s.dock == Dock::Away));
        let drifts = |s: &Ship| s.cross.is_none() && s.auto.is_none() && s.to.is_none() && !s.landing;
        let leaves = sails.is_none_or(|k| drifts(&self.ships[k]) && (self.waits(k) || self.coasts(k)));
        let beside = || open.iter().find(|p| leaves && floor(p) && near(p)).or_else(|| open.iter().find(|p| leaves && near(p))).copied();
        // (landed, or a chair in a house: the nearest place to stand on the way there, not one through a wall)
        let walk = || {
            let from = self.world.block_at(mid);
            // (one in space, a yard's or the station's, is no block of the ground)
            if self.world.rigid.deck(mid).is_some() || self.world.block(from) == AIR {
                return None;
            }
            // (on the seat itself only where there is nothing beside it)
            let mut atop = None;
            let (mut seen, mut todo) = (HashSet::from([from]), VecDeque::from([from]));
            while let Some(c) = todo.pop_front() {
                // (its floor by its own up, and a little higher where the ground curves)
                let (mid, up) = (self.world.block_centre(c), phys::up(&self.world, self.world.block_centre(c)));
                let stand = (0..4).map(|h| mid + up * (0.05 * h as f64 - 0.49)).find(|p| !phys::blocked(&self.world, *p));
                if let Some(p) = stand.filter(|p| c != from && phys::blocked(&self.world, *p - up * 0.6)) {
                    if (c.pos.x, c.pos.y) != (from.pos.x, from.pos.y) {
                        return Some(p);
                    }
                    atop = atop.or(Some(p));
                }
                let near = |n: &Block| (n.pos - from.pos).abs().max_element() <= WALKS && Some(self.world.block(*n)).is_some_and(|m| !BLOCKS.solid(m) || engine::voyage::is_pod(m));
                todo.extend(engine::pipes::FACES.iter().filter_map(|d| step(&self.world, c, *d)).filter(|n| near(n) && seen.insert(*n)));
            }
            atop
        };
        let inside = walk().or_else(|| inside.copied()).or_else(out).or_else(over).or_else(beside);
        if inside.is_none() && rides && self.clients[i].vitals.dead.is_none() && sails.is_some() {
            self.clients[i].tell(Notice::new(Tone::Care, "ship", "No room to get up", "Clear a block beside the seat"));
            return false;
        }
        let to = inside.or_else(|| open.iter().find(floor).or(open.first()).copied()).unwrap_or(mid + up * 1.0);
        let c = &mut self.clients[i];
        (c.seat, c.rides) = (None, false);
        (c.phys.pos, c.phys.vel) = (to, DVec3::ZERO);
        c.player.pos = to.to_array();
        c.link.send(ToClient::Helm(None));
        if c.berth.take().is_some() {
            c.link.send(ToClient::Berth(None));
        }
        true
    }

    /// The door or hatch in cell `at` of ship k becomes `to`, its twin, and its other half with it; one that would close on a player stays
    /// open, and this is false.
    pub(super) fn swing_aboard(&mut self, k: usize, at: IVec3, to: u16) -> bool {
        let id = self.ships[k].body;
        let Some(body) = self.world.rigid.get(id) else { return false };
        let top = |m: u16| BLOCKS.get(m).is_some_and(|d| d.name.contains(" top"));
        let m = body.cell(at);
        let mut cells = vec![(at, to)];
        for o in [at + IVec3::Z, at - IVec3::Z] {
            let half = body.cell(o);
            if let Some(t) = BLOCKS.get(half).and_then(|d| d.opens).filter(|_| top(half) != top(m)) {
                cells.push((o, t));
            }
        }
        let shuts = |at: IVec3| cells.iter().any(|&(c, to)| c == at && BLOCKS.solid(to));
        if self.clients.iter().any(|c| !c.spectator && phys::box_meets(body, c.phys.pos, phys::up(&self.world, c.phys.pos), shuts)) {
            return false;
        }
        let body = self.world.rigid.get_mut(id).expect("found above");
        for (c, to) in cells {
            body.set_cell(c, to);
        }
        self.ships[k].shell = ship::shell(body);
        self.ships[k].bow = bow(&self.ships[k].shell, self.ships[k].nose);
        self.world.rigid.changed(id);
        true
    }

    /// Client i's place button on cell `at` of body `id` (`ToServer::Touch`): a flying ship's cockpit taken or let go, its door swung.
    pub(super) fn touch(&mut self, i: usize, id: u32, at: IVec3) {
        if self.touch_yard(i, id, at) {
            return;
        }
        let Some(k) = self.ships.iter().position(|s| s.body == id) else { return };
        let c = &self.clients[i];
        let Some(body) = self.world.rigid.get(id) else { return };
        let mid = body.to_world(at.as_dvec3() + 0.5);
        if c.vitals.dead.is_some() || c.spectator || mid.distance(c.phys.pos) > items::BENCH_REACH {
            return;
        }
        if self.patch(i, k, at) || self.tinker(i, k, at) || self.sit_aboard(i, k, at) || self.garden(i, k, at) {
            return;
        }
        let (c, Some(body)) = (&self.clients[i], self.world.rigid.get(id)) else { return };
        let (me, m) = (c.player.id, body.cell(at));
        if ship::is_helm(m) {
            match self.ships[k].pilot {
                Some(p) if p == me => {
                    if !self.stand_by(i, mid) {
                        return;
                    }
                    self.ships[k].pilot = None;
                    if self.bags.contains_key(&id) {
                        let line = if self.ships[k].still > 0.0 { "The airship stands here as blocks: you can build on it" } else { "Nobody is at the wheel: the airship drifts with the wind" };
                        self.clients[i].tell(Notice::told(Tone::Info, "ship", line));
                    } else if self.ships[k].to.is_none() && !self.ships[k].launch.stands() {
                        let coasts = self.coasts(k);
                        let waits = self.waits(k);
                        // (one told to land goes on with it)
                        let lands = self.ships[k].landing || self.ships[k].cross.is_some();
                        self.ships[k].landing = lands || !coasts && !waits;
                        let line = if lands { "The ship goes on landing by itself." } else if self.ships[k].beside.is_some() && waits && self.ships[k].flight.fuel > self.ships[k].craft.tank * HOLDS { "The ship holds its place." } else if self.leaves_for_good(k) { "The ship flies on, away into space." } else if coasts { "The ship stays in orbit." } else if waits { "The ship drifts on, engines off." } else if self.world.bodies[self.world.near(mid)].gas { "The ship keeps circling." } else if self.catches(&self.ships[k], mid) { "The computer brings the ship into an orbit that stays." } else if self.ships[k].craft.orbit { "Nothing brings this ship back up: it falls as low as the air." } else { "The ship lands by itself." };
                        self.clients[i].tell(Notice::told(Tone::Info, "ship", line));
                    }
                }
                None if self.clients[i].seat.is_none() => {
                    self.ships[k].landing = false;
                    self.sit_helm(i, k);
                }
                _ => {}
            }
        } else if let Some(to) = BLOCKS.get(m).and_then(|d| d.opens) {
            if self.clients[i].busy(self.tick, 4) {
                return;
            }
            self.swing_aboard(k, at, to);
        } else if airship::is_fed(m) && self.bags.contains_key(&id) {
            self.feed(i, k, at, m);
        } else if self.touch_dial(i, k, at, m) {
        } else if let Some(window) = self.window_aboard(k, at).filter(|w| matches!(*w, "chest" | "workbench")) {
            // (used as on the ground, ADR 0639: a long trip is spent among them)
            let b = ship::aboard_cell(&self.world, id, at);
            let c = &mut self.clients[i];
            if window == "chest" {
                (c.chest, c.sent_chest) = (Some(b), None);
            } else {
                c.bench = Some(b);
            }
            c.link.send(ToClient::Opened { at: b, by: (at.as_dvec3() + 0.5).to_array(), aboard: Some((id, m)) });
        } else if self.open_aboard(i, k, at) {
        } else {
            self.clients[i].tell(Notice::new(Tone::Care, "ship", "It does not work in flight", "Land first"));
        }
    }

    /// Whether a ship's computer has a map to land on body `t` by ([draft]; the developer, 2026-12-23): of Luna, the first world flown to, only
    /// once a probe stands there, so nobody skips the rockets; the worlds after her are seen from the ship.
    pub(super) fn mapped(&self, t: usize) -> bool {
        let k = &self.space.kept;
        self.world.rows[t].name != "Luna" || k.probe.iter().chain(k.probes.values()).any(|p| p.body as usize == t)
    }

    /// The pilot, client i, asks its computer to stop the ship beside what it looks at (`ToServer::Match`): the station or another ship within
    /// `SEEN` m, else the ground under it. Asked again with nothing new in sight it lets go.
    pub(super) fn match_speed(&mut self, i: usize) {
        let c = &self.clients[i];
        let id = c.player.id;
        let Some(k) = self.ships.iter().position(|s| s.pilot == Some(id)) else { return };
        let s = &self.ships[k];
        // (on the pad there is nothing to keep still beside: the key switches its cargo run, `cargo`)
        if s.launch.pad() == ship::Pad::Stands && !self.bags.contains_key(&s.body) && s.aboard.is_none() {
            return self.switch_run(i, k);
        }
        // (between two bodies, on the pad and docked it does not fly by hand)
        if self.bags.contains_key(&s.body) || s.aboard.is_some() || s.cross.is_some() || s.launch.pad() != ship::Pad::Off || s.launch.rising() || s.dock != Dock::Away {
            return;
        }
        let up = phys::up(&self.world, c.phys.pos);
        let look = gaze(c, up);
        let station = self.space.kept.station.as_ref().map(|s| (Beside::Station, s.id));
        let near = |(what, id): (Beside, u32)| {
            let b = self.world.rigid.get(id)?;
            let to = b.pos - c.phys.pos;
            let far = to.length();
            // (a big one near by is looked at anywhere on it)
            let wide = (b.dims.as_dvec3().length() / 2.0 / far.max(1.0)).min(1.0).asin().max(AIMED);
            let off = to.angle_between(look);
            (far < SEEN && off < wide && self.world.frame_at(b.pos) == self.world.frame_at(c.phys.pos)).then_some((off, what, id))
        };
        let seen = self.ships.iter().filter(|o| o.body != s.body).map(|o| (Beside::Ship, o.body)).chain(station).filter_map(near).min_by(|a, b| a.0.total_cmp(&b.0));
        let (what, id) = seen.map_or((Beside::Ground, None), |n| (n.1, Some(n.2)));
        let s = &mut self.ships[k];
        if s.beside.is_some_and(|h| id.is_none() || h.1 == id) {
            s.beside = None;
            return;
        }
        (s.to, s.landing, s.steer, s.beside) = (None, false, None, Some((what, id, true)));
    }

    /// The pilot, client i, turns the ship by hand with its computer holding `hold`, or gives it back to the computer (`ToServer::Steer`).
    pub(super) fn steer(&mut self, i: usize, hold: Option<Hold>) {
        let c = &self.clients[i];
        let id = c.player.id;
        let Some(k) = self.ships.iter().position(|s| s.pilot == Some(id) && !self.bags.contains_key(&s.body)) else { return };
        let s = &mut self.ships[k];
        let not = if s.cross.is_some() {
            "The computer flies between worlds"
        } else if s.dock != Dock::Away {
            "Cast off first."
        } else if s.launch.pad() != ship::Pad::Off || s.launch.rising() {
            "Lift off first."
        } else {
            let at = self.world.rigid.get(s.body).map_or(DVec3::ZERO, |b| b.pos);
            let low = self.world.altitude(at) < ship::LOW;
            s.idle = hold == Some(Hold::Still) && low && (s.steer.is_none() || s.idle);
            // (nearer the ground the computer keeps it, and says so)
            if s.idle && s.steer.is_none() && over_ground(&self.world, at) > attitude::FLOOR {
                c.tell(Notice::new(Tone::Info, "ship", "The ship hovers", "It is yours once you turn it or burn"));
            }
            s.steer = hold;
            if hold.is_some() {
                s.keep_mark();
                (s.to, s.landing, s.beside) = (None, false, None);
            }
            return;
        };
        if hold.is_some() {
            c.tell(Notice::told(Tone::Care, "ship", not));
        }
    }

    /// The pilot, client i, picks where the autopilot flies (`ToServer::Bound`): a body, the one it is at to land here, or none, by hand.
    pub(super) fn bound(&mut self, i: usize, to: Option<u16>) {
        self.fly_to(i, to, None);
    }

    /// The same, to land on body `to` at the place `dir` from its middle, in its own frame: also on the body it is on, from the ground too.
    pub(super) fn bound_at(&mut self, i: usize, to: u16, dir: DVec3) {
        if let Some(dir) = dir.try_normalize().filter(|_| Goal::of(to) == Goal::Body(to) && (to as usize) < self.world.bodies.len()) {
            self.fly_to(i, Some(to), Some(dir));
        }
    }

    fn fly_to(&mut self, i: usize, to: Option<u16>, dir: Option<DVec3>) {
        let id = self.clients[i].player.id;
        let Some(k) = self.ships.iter().position(|s| s.pilot == Some(id)) else { return };
        if self.clients[i].busy(self.tick, 2) {
            return;
        }
        if self.bags.contains_key(&self.ships[k].body) {
            if to.is_some() {
                self.clients[i].tell(Notice::new(Tone::Care, "ship", "An airship has no autopilot", "Find a wind your way, or use propellers"));
            }
            return;
        }
        let Some(p) = self.world.rigid.get(self.ships[k].body).map(|b| b.pos) else { return };
        if let Some(c) = self.ships[k].cross {
            let goal = self.ships[k].to.map(Goal::of);
            let name = if matches!(goal, Some(Goal::Host(_))) { "Big ship" } else if goal.is_some_and(Goal::docks) && c.from == c.to { port(self.ships[k].yard) } else { self.world.rows[c.to as usize].name.as_str() };
            self.clients[i].tell(Notice::new(Tone::Info, "ship", format!("{name} in {:.0} s", c.all - c.gone), "There is no turning back"));
            return;
        }
        if self.ships[k].aboard.is_some_and(|a| self.ships.iter().any(|h| h.body == a.host && (h.cross.is_some() || h.auto.is_some()))) {
            self.clients[i].tell(Notice::new(Tone::Care, "ship", "The big ship is under way", "Wait until it is there"));
            return;
        }
        let here = self.world.near(p);
        // (still on the ground: nothing to land, and nobody flies yet)
        if self.ships[k].launch.stands() && dir.is_none() && to.is_none_or(|t| t as usize == here) {
            let was = self.ships[k].to.take();
            self.ships[k].aim = None;
            match to {
                Some(_) => self.clients[i].tell(Notice::told(Tone::Info, "ship", &format!("You are on {}. Pick another world.", self.world.rows[here].name))),
                None if was.is_some() => self.clients[i].tell(Notice::over("ship")),
                None => {}
            }
            return;
        }
        if self.ships[k].dock != Dock::Away && to == Some(ship::STATION) && self.ships[k].yard.is_some() {
            return self.lay_up(i, k);
        }
        if self.ships[k].dock != Dock::Away && to == Some(ship::STATION) {
            return self.step_over(i, k);
        }
        // (already over the place: it only lands)
        let dir = dir.filter(|d| self.ships[k].launch.stands() || self.ships[k].dock != Dock::Away || to != Some(here as u16) || self.aside(here, p, *d) > BESIDE);
        let known = to.filter(|t| dir.is_none() && *t as usize != here && Goal::of(*t) == Goal::Body(*t)).and_then(|t| self.known_place(i, t));
        let mut s = self.ships[k].clone();
        let line = match to.map(Goal::of) {
            // (docked it stays so: jump casts off)
            None if s.dock != Dock::Away => {
                (s.to, s.aim) = (Some(ship::STATION), None);
                "Still docked. Jump casts off.".to_string()
            }
            None if s.aboard.is_some() => {
                s.aim = None;
                s.to = s.aboard.map(|a| Goal::host(a.host).code());
                s.aboard = s.aboard.map(|a| carried::Aboard { leaves: false, ..a });
                "Still docked. Jump casts off.".to_string()
            }
            Some(Goal::Host(n)) => {
                s.aim = None;
                self.bind_host(i, &mut s, n)
            }
            Some(Goal::Station) => {
                let plan = self.to_station(k, p, self.clients[i].creative);
                s.aim = s.aim.filter(|_| plan.is_err());
                s.bind(port(s.yard), plan)
            }
            Some(Goal::Body(t)) if (t as usize) < self.world.bodies.len() => {
                let mut dir = dir;
                let mut plan = self.world.rigid.get(s.body).map(|b| self.to_body(&s, b, t as usize, dir, self.clients[i].creative));
                // (the place it knows there, unless what that may cost leaves too little to come home on)
                if let (Some(Ok(p)), Some((d, say)), false) = (&mut plan, known, s.craft.orbit) {
                    let there = self.world.rigid.get(s.body).map(|b| self.to_body(&s, b, t as usize, Some(d), self.clients[i].creative));
                    if let Some(Ok(q)) = there.filter(|q| q.as_ref().is_ok_and(|q| q.to == p.to && (q.say.is_empty() || !p.say.is_empty()))) {
                        dir = Some(d);
                        // (what the way there takes, so nobody brings too little for the way back)
                        p.say = format!("{} {say}", q.say).trim_start().into();
                    }
                }
                // (a trip refused leaves the one it is on)
                if plan.as_ref().is_some_and(|p| p.is_ok()) {
                    s.aim = dir.filter(|_| !self.world.bodies[t as usize].gas && !s.craft.orbit).map(|d| (t, d));
                }
                plan.map_or(String::new(), |plan| s.bind(&self.world.rows[t as usize].name, plan))
            }
            _ => {
                (s.to, s.landing, s.aim, s.mark) = (None, false, None, None);
                String::new()
            }
        };
        self.ships[k] = s;
        // (switched off as asked, the strip shows it: the card of the trip goes)
        self.clients[i].tell(if line.is_empty() { Notice::over("ship") } else { Notice::told(Tone::Info, "ship", &line) });
    }

    /// Where `p` is from the middle of body `b`, in that body's frame, whatever frame it is in itself.
    fn from_middle(&self, b: usize, p: DVec3) -> DVec3 {
        let w = &self.world;
        (if w.frame_at(p) == b { p } else { w.from_inertial(b, w.to_inertial(p)) }) - w.bodies[b].centre
    }

    /// How far the point of body `b` under `p` is from the one `dir` from its middle, m over the ground.
    fn aside(&self, b: usize, p: DVec3, dir: DVec3) -> f64 {
        self.from_middle(b, p).normalize_or(dir).angle_between(dir) * self.world.bodies[b].radius
    }

    /// What it takes to be thrown from `from` to the place `dir` on body `b`, and stopped there, m/s: nothing from an orbit or the station, which pass over it.
    /// From another body half way round, for where it arrives is not known yet.
    pub(super) fn throw_cost(&self, b: usize, from: DVec3, dir: DVec3) -> f64 {
        let (g, r) = self.ball(b);
        let x = self.from_middle(b, from);
        let turn = if self.world.near(from) != b { std::f64::consts::PI } else if x.length() > r + FAR_UP { 0.0 } else { x.angle_between(dir) };
        ship::throw(g, r, turn) * if self.thick(b) { 1.0 } else { 2.0 }
    }

    /// Body `b`'s pull and radius.
    fn ball(&self, b: usize) -> (f64, f64) {
        (self.world.surface_g(b), self.world.bodies[b].radius)
    }

    /// What it takes ship `c` weighing `mass` to climb from `p` to where crossings begin; nothing when it is as high. A giant is circled, and
    /// climbed from by as much as the ship sank into its air.
    fn climb_cost(&self, c: &Craft, mass: f64, p: DVec3) -> f64 {
        let b = self.world.near(p);
        let high = self.world.altitude(p);
        // (one too big to land begins its way wherever it goes round)
        if high >= if c.orbit && !self.world.bodies[b].gas { self.ring(b).0 } else { ship::CLEAR } {
            return 0.0;
        }
        if self.world.bodies[b].gas {
            // (at the speed it has it goes round over the air: only under the air's top is there a climb)
            let deep = (engine::world::AIR_TOP_M - high).max(0.0) / ship::CLEAR;
            return if c.thrust > mass * self.ball(b).0 * ENOUGH && deep > 0.0 { deep.max(0.5) * ship::well(c, mass, self.ball(b).0, self.air_at(p).map_or(0.0, |a| a.rho)) } else { 0.0 };
        }
        ship::well(c, mass, self.ball(b).0, self.air_at(p).map_or(0.0, |a| a.rho))
    }

    /// How low a ship too big to land comes over body `b`, where it goes round it, m over its datum: no lower than where the air ends, and as high as any
    /// ship's way there ends; both lower over a small moon close to its planet, whose own pull holds nothing further out (past half its Hill sphere).
    pub(super) fn ring(&self, b: usize) -> (f64, f64) {
        let w = &self.world;
        let m = &w.bodies[b];
        let holds = if m.parent == engine::world::INERTIAL { f64::INFINITY } else { m.orbit * (m.interior.mass / (3.0 * w.bodies[m.parent].interior.mass)).cbrt() * 0.5 };
        let small = 1.5 * m.radius;
        if m.radius + ship::CLEAR < holds { (engine::world::AIR_TOP_M, ship::CLEAR) } else { (small.min(engine::world::AIR_TOP_M), small.min(ship::CLEAR) + m.radius.min(500.0)) }
    }

    /// Whether the computer of ship `s`, at `p`, can bring it round where it is: one too big to land, with propellant, and near a body with room for a ring.
    fn catches(&self, s: &Ship, p: DVec3) -> bool {
        let b = self.world.near(p);
        s.craft.orbit && s.flight.fuel > 0.0 && !self.world.bodies[b].gas && self.world.frame_at(p) == b && self.ring(b).1 >= ship::CLEAR
    }

    /// The way and the share of its engines' most that bring ship `s`, at `p` over body `b`, into an orbit that stays: its speed across first, as the air's
    /// end bears it while it has too little (its engines may push less than it weighs), then up from there with what is left.
    pub(super) fn catch_burn(&self, s: &Ship, b: usize, p: DVec3) -> (DVec3, f64) {
        let from = p - self.world.bodies[b].centre;
        let (r, up) = (from.length(), from.normalize_or(DVec3::Z));
        let g = self.world.gravity(p).length();
        let v = self.way_of(p, s.flight.v);
        let level = v.reject_from(up);
        let ahead = level.try_normalize().unwrap_or(up.any_orthonormal_vector());
        // (what the engines give at the full share: `Flight::step`)
        let most = (s.craft.thrust / (s.craft.dry + s.flight.fuel)).min(ship::HARD + g);
        let across = ((ahead * (g * r).sqrt() - level) / CATCH_S).clamp_length_max(most);
        let climb = if self.world.altitude(p) < ship::LOW + OVER_AIR { 30.0 } else { 0.0 };
        let left = (most * most - across.length_squared()).max(0.0).sqrt();
        let push = across + up * ((climb - v.dot(up)) / CATCH_S + g - level.length_squared() / r).clamp(-left, left);
        (push.normalize_or_zero(), push.length() / most.max(1e-9))
    }

    /// The change of speed it takes ship `c` weighing `mass` to go from `p` to body `t` and land there, m/s, with some to spare. (The far end's
    /// air is not known from here: as none, what is spare covers it, and a hand's detour; crates/server/src/tests/ships.rs)
    pub(super) fn cost(&self, c: &Craft, mass: f64, p: DVec3, t: usize) -> f64 {
        let here = self.world.near(p);
        let ((g, r), (gt, rt)) = (self.ball(here), self.ball(t));
        let at = self.from_middle(here, p).length().max(r + ship::CLEAR);
        let way = self.climb_cost(c, mass, p) + if here == t { self.fall_cost(here, at) } else { ship::escape(g, r, at) + ship::away(gt, rt) };
        let down = if self.world.bodies[t].gas || c.orbit { 0.0 } else { ship::sink(c, left(c, mass, way), (gt, rt), 0.0, ship::CLEAR) };
        (way + down) * SPARE
    }

    /// What braking a fall round body `b` from `at` m from its middle down to `ship::CLEAR` takes, m/s: nothing where there is air to brake it.
    fn fall_cost(&self, b: usize, at: f64) -> f64 {
        let (g, r) = self.ball(b);
        if self.thick(b) { 0.0 } else { ship::lift(g, r, r + ship::CLEAR, at) }
    }

    /// Whether body `b`'s air brakes a ship.
    fn thick(&self, b: usize) -> bool {
        self.air_at(self.world.bodies[b].centre + DVec3::Z * self.world.bodies[b].radius).is_some_and(|a| a.rho > THICK)
    }

    /// How a ship of `c` that has too little for `need` m/s could have it, in words.
    pub(super) fn short(c: &Craft, need: f64) -> String {
        if ship::reach(c, c.tank) >= need {
            return "Fill the tanks.".into();
        }
        format!("Needs {:.0} % more tank.", (((need / (c.thrust / c.flow)).exp() - 1.0) * c.dry / c.tank - 1.0).max(0.01) * 100.0)
    }

    /// The same, from `p` to the station over body `b` with its berth at `at`.
    pub(super) fn cost_up(&self, c: &Craft, mass: f64, p: DVec3, b: usize, at: DVec3) -> f64 {
        let here = self.world.near(p);
        let ((g, r), (gb, rb)) = (self.ball(here), self.ball(b));
        let high = self.from_middle(b, at).length();
        let from = self.from_middle(here, p).length().max(r + ship::CLEAR);
        let way = if here == b { ship::lift(g, r, from, high) } else { ship::escape(g, r, from) + ship::away(gb, rb) + ship::lift(gb, rb, rb + ship::CLEAR, high) };
        (self.climb_cost(c, mass, p) + way) * SPARE
    }

    /// Where ship `s`, `b` its body, stands docked: its nose to the space station, the hull's foremost cell nearest its middle line against the
    /// docking tunnel; or in its own place in the yard it was built in. None: there is none.
    pub(super) fn berth(&self, s: &Ship, b: &Rigid) -> Option<Berth> {
        if let Some(y) = s.yard {
            let (at, rot) = (self.slip(y, b)?, self.yard_turn(y.at)?);
            return Some(Berth { over: y.at.body as usize, at, rot, turn: rot, clear: 0.0, off: at });
        }
        let (over, port, turn) = self.port()?;
        // (the collar is the station's outermost, this cell the ship's: they touch, and nothing else can)
        let face = b.rot.inverse() * (b.to_world(s.bow) - b.pos) + s.nose * 0.5;
        let rot = (turn * DQuat::from_rotation_z(-s.nose.y.atan2(s.nose.x))).normalize();
        let at = port - rot * face;
        Some(Berth { over, at, rot, turn, clear: b.reach() + 14.0, off: at - turn * DVec3::X * (b.reach() - face.dot(s.nose) + 2.0).max(OFF) })
    }

    /// The propellant for `kind` engines in the station's tanks, kg.
    fn stored(&self, y: Option<Moored>, kind: &str) -> f64 {
        if let Some(y) = y {
            return self.yard_fuel(y.at, kind);
        }
        self.space.kept.fuel.get(kind).copied().unwrap_or(0.0)
    }

    /// The propellant for `kind` engines where ship `s` is filled: the huge ship it stands on, its yard or the station, kg.
    fn store_of(&self, s: &Ship, kind: &str) -> f64 {
        s.aboard.map_or_else(|| self.stored(s.yard, kind), |a| self.host_fuel(a.host, kind))
    }

    /// Whether a ship but `body` is docked at the station or bound for it.
    pub(super) fn berth_taken(&self, body: u32) -> bool {
        self.ships.iter().any(|o| o.body != body && o.yard.is_none() && o.to.is_some_and(|t| matches!(Goal::of(t), Goal::Station | Goal::Via(_))))
    }

    /// Whether ship k at `p` can go to the space station, and what its pilot is told.
    fn to_station(&self, k: usize, p: DVec3, creative: bool) -> Result<Plan, Not> {
        let s = &self.ships[k];
        let y = s.yard;
        let Some(b) = self.world.rigid.get(s.body) else { return Err(Not::new("Gone", "")) };
        let Some(Berth { over, at, .. }) = self.berth(s, b) else { return Err(if y.is_some() { Not::new("Gone", "The yard it was built in is gone.") } else { Not::new("Not built yet", "Launch a station module first.") }) };
        if y.is_none() && self.berth_taken(s.body) {
            return Err(Not::new("Berth taken", "Another ship has it."));
        }
        let (have, need) = (ship::reach(&s.craft, s.flight.fuel), self.cost_up(&s.craft, s.craft.dry + s.flight.fuel, p, over, at));
        let kind = kind_of(&b.cells);
        let here = self.world.near(p);
        let far = if here == over { Some(0.0) } else { trip(&self.world, &b.cells, here, over, s.craft.orbit) };
        let Some(far) = far else { return Err(self.no_way(s, b, here, over)) };
        if let Some(not) = self.far_lacks(s, kind, here, over).filter(|_| !creative) {
            return Err(not);
        }
        if have < need {
            return Err(Not::new("Too little fuel", Self::short(&s.craft, need)));
        }
        let store = self.stored(y, kind);
        // (nobody is sent up to where the fuel ends)
        let left = (s.craft.dry + s.flight.fuel) * (-need / 1.2 / (s.craft.thrust / s.craft.flow)).exp() - s.craft.dry;
        let there = if creative { s.craft.tank } else { s.craft.tank.min(left.max(0.0) + store) };
        if y.is_none() && ship::reach(&s.craft, there) < self.cost(&s.craft, s.craft.dry + there, at, over) {
            return Err(Not::new("No fuel there", bring(false, kind)));
        }
        let tanks = match store {
            _ if creative || store >= s.craft.tank - left.max(0.0) => String::new(),
            _ if store < 1.0 => if y.is_some() { bring(true, kind).into() } else { "No fuel for this ship there.".into() },
            _ => format!("Only {:.1} t of fuel there.", store / 1000.0),
        };
        let time = far + ship::hop(kind) + 25.0;
        Ok(Plan { to: Some(ship::STATION), landing: false, back: true, short: minutes(time), say: tanks })
    }

    /// Why ship `s`, `b` its body, has no `trip` from body `here` to `t`: for a far planet its size, then its blocks; else its engines.
    fn no_way(&self, s: &Ship, b: &Rigid, here: usize, t: usize) -> Not {
        let far = ship::far(kind_of(&b.cells), &self.world.rows[here].name, &self.world.rows[t].name).is_some();
        match too_small(&self.world, &b.cells, here, t) {
            _ if far && !s.craft.orbit => Not::new("Too far", "Only a huge ship gets there."),
            Some((least, has)) => Not::new("Too small", format!("Takes {least} blocks, this ship has {has}.")),
            None => Not::new("Too far", "Needs better engines."),
        }
    }

    /// How ship `s`, `b` its body, flies to body `t`, as far as its propellant, or the station's, takes it there; or why it cannot.
    pub(super) fn to_body(&self, s: &Ship, b: &Rigid, t: usize, dir: Option<DVec3>, creative: bool) -> Result<Plan, Not> {
        let p = b.pos;
        let here = self.world.near(p);
        // (a ship too big for the ground circles as over a giant)
        let (gas, y) = (self.world.bodies[t].gas || s.craft.orbit, s.yard);
        let docked = s.dock != Dock::Away || s.aboard.is_some();
        // (what circles comes down nowhere)
        let dir = dir.filter(|_| !gas);
        if t == here && s.craft.orbit {
            return Err(Not::new("Too big to land", "It stays in orbit."));
        }
        if t == here && gas {
            return Err(Not::new("No ground", "You can only circle it."));
        }
        let kind = kind_of(&b.cells);
        // (what never lands needs no map to land by)
        if t != here && !creative && !s.craft.orbit && !self.mapped(t) {
            return Err(Not::new("No map yet", "Launch a luna probe first."));
        }
        // (the way down from the station is its hop; anywhere lower it just lands)
        let time = if t == here { Some(ship::hop(kind) - if docked { 35.0 } else { 0.0 }) } else { trip(&self.world, &b.cells, here, t, s.craft.orbit).map(|s| s + if dir.is_some() { ship::hop(kind) } else { 0.0 }) };
        let Some(time) = time else { return Err(self.no_way(s, b, here, t)) };
        if let Some(not) = self.far_lacks(s, kind, here, t).filter(|_| !creative) {
            return Err(not);
        }
        let throw = |from: DVec3| dir.map_or(0.0, |d| self.throw_cost(t, from, d) * SPARE);
        if t == here && !docked && dir.is_none() {
            // (it lands all the same: nothing else is left to it, but its pilot knows)
            let (up, (g, r)) = (self.world.altitude(p), self.ball(t));
            let rho = self.air_at(self.world.bodies[t].centre + DVec3::Z * r).map_or(0.0, |a| a.rho);
            // (its own speed is braked by the air where there is enough of it, as in `last`)
            let speed = if self.thick(t) { 0.0 } else { self.way_of(p, s.flight.v).length() };
            let need = speed + self.fall_cost(t, self.from_middle(t, p).length().max(r + ship::CLEAR)) + LEAST * ship::sink(&s.craft, s.craft.dry + s.flight.fuel, (g, r), rho, up.clamp(0.0, ship::CLEAR));
            let say = if !creative && ship::reach(&s.craft, s.flight.fuel) < need { "Too little fuel to come down softly." } else { "" };
            return Ok(Plan { to: None, landing: true, back: true, short: "Land here".into(), say: say.into() });
        }
        let mass = s.craft.dry + s.flight.fuel;
        let need = self.cost(&s.craft, mass, p, t) + throw(p);
        let have = ship::reach(&s.craft, s.flight.fuel);
        let ve = s.craft.thrust / s.craft.flow;
        let about = |s: f64| minutes(s + 75.0);
        // what the tanks hold once the station has topped up the `left` kg in them
        let topped = |left: f64| if creative { s.craft.tank } else { s.craft.tank.min(left.max(0.0) + self.store_of(s, kind)) };
        let reaches = |fuel: f64, from: DVec3| ship::reach(&s.craft, fuel) >= self.cost(&s.craft, s.craft.dry + fuel, from, t) + throw(from);
        // what the autopilot will ask for the way back, against what a trip of `need` m/s begun at `mass` leaves, a little on the safe side
        let want = self.way_back(&s.craft, here, t);
        let leaves = |mass: f64, need: f64| mass * (-need / 1.2 / ve).exp() - s.craft.dry;
        // (over a giant nothing can be filled: no way back is no trip)
        let stuck = |fuel: f64| Not::new("Too little fuel", if want <= s.craft.tank && fuel < s.craft.tank * 0.98 { "No way back. Fill the tanks." } else { "No way back: too few tanks." });
        if docked && s.flight.fuel < s.craft.tank - 1.0 && s.aboard.map_or(s.dock, |a| a.fuel) == Dock::Filling && reaches(topped(s.flight.fuel), p) {
            let full = s.craft.dry + topped(s.flight.fuel);
            let back = t == here || leaves(full, self.cost(&s.craft, full, p, t) + throw(p)) >= want;
            if gas && !back {
                return Err(stuck(topped(s.flight.fuel)));
            }
            return Ok(Plan { to: Some(Goal::Via(t as u16).code()), landing: false, back, short: about(time), say: self.storm_ahead("Leaves when the tanks are full.".into(), time + 75.0) });
        }
        let fuel = SHIPS.fuel.iter().rev().find(|f| f.engine == kind);
        let back = |left: f64| match fuel {
            _ if left >= want => String::new(),
            Some(f) if want <= s.craft.tank => format!("One way: bring {:.0} {}s.", ((want - left) / f.kg).ceil(), f.item),
            _ => "One way: too few tanks to return.".to_string(),
        };
        if have < need {
            // by way of the station, when that takes it there
            let stop = self.berth(s, b).filter(|_| !docked && (!gas || y.is_some()) && t != here && (y.is_some() || !self.berth_taken(s.body)));
            let stop = stop.map(|Berth { over, at, .. }| (over, at, self.cost_up(&s.craft, mass, p, over, at))).filter(|x| have >= x.2 && trip(&self.world, &b.cells, x.0, t, s.craft.orbit).is_some());
            if let Some((over, at, up)) = stop.filter(|x| x.0 == here || trip(&self.world, &b.cells, here, x.0, s.craft.orbit).is_some()) {
                let left = mass * (-up / 1.2 / ve).exp() - s.craft.dry;
                if reaches(topped(left), at) {
                    let on = if over == t { ship::hop(kind) } else { trip(&self.world, &b.cells, over, t, s.craft.orbit).unwrap_or(0.0) };
                    let first = if over == here { 0.0 } else { trip(&self.world, &b.cells, here, over, s.craft.orbit).unwrap_or(0.0) };
                    let secs = first + ship::hop(kind) + FILL_S + on;
                    let time = about(secs);
                    let full = s.craft.dry + topped(left);
                    let left = if over == t { want } else { leaves(full, self.cost(&s.craft, full, at, t) + throw(at)) };
                    if gas && left < want {
                        return Err(stuck(full - s.craft.dry));
                    }
                    return Ok(Plan { to: Some(Goal::Via(t as u16).code()), landing: false, back: left >= want, short: format!("{time}, one stop"), say: self.storm_ahead(back(left), secs + 75.0) });
                }
                if reaches(s.craft.tank, at) {
                    return Err(Not::new("No fuel at station", bring(y.is_some(), kind)));
                }
            }
            let full = ship::reach(&s.craft, s.craft.tank);
            let what = if docked && full >= need { carried::bring_to(s, kind).to_string() } else { Self::short(&s.craft, need) };
            return Err(Not::new("Too little fuel", what));
        }
        if t == here && !docked {
            return Ok(Plan { to: Some(t as u16), landing: false, back: true, short: about(time), say: String::new() });
        }
        if t == here {
            return Ok(Plan { to: None, landing: true, back: true, short: about(time), say: String::new() });
        }
        let left = leaves(mass, need);
        if gas && left < want {
            return Err(stuck(s.flight.fuel));
        }
        Ok(Plan { to: Some(t as u16), landing: false, back: left >= want, short: about(time), say: self.storm_ahead(if s.craft.orbit { "Too big to land: it circles.".into() } else if gas { "Circles only: no ground.".into() } else { back(left) }, time + 75.0) })
    }

    /// Why ship `s` on `kind` engines cannot leave body `here` for `t` on what its chests hold for the far way (`ship::Far`): to a planet where none
    /// is made it takes the way back along. None: it can, or it needs nothing.
    fn far_lacks(&self, s: &Ship, kind: &str, here: usize, t: usize) -> Option<Not> {
        let name = |i: usize| self.world.rows[i].name.as_str();
        let f = ship::far(kind, name(here), name(t))?;
        let want = f.takes(s.craft.dry) * if f.reaches(name(t)) { 2 } else { 1 };
        let item = ITEMS.named(&f.item)?;
        let has = s.cargo_of(|_| true).flatten().flatten().filter(|x| x.item == item).map(|x| x.n as u32).sum::<u32>();
        (has < want).then(|| Not::new(format!("No {}", f.item.trim_end_matches(" tank")).as_str(), format!("Bring {} more {}s.", want - has, f.item)))
    }

    /// The propellant ship `c` needs to come back from body `t` to `here`, kg. (Home is as far for a ship that left from the station: down to the
    /// ground.) None from home: the tanks are filled there, and nobody has to come back.
    pub(super) fn way_back(&self, c: &Craft, here: usize, t: usize) -> f64 {
        if t == 0 {
            return 0.0;
        }
        let end = |b: usize, rho: f64, down: bool| {
            let (g, r) = self.ball(b);
            ship::away(g, r) + if self.world.bodies[b].gas || c.orbit && down { 0.0 } else if down { ship::sink(c, c.dry, (g, r), rho, ship::CLEAR) } else { ship::well(c, c.dry, g, rho) }
        };
        let ground = self.world.bodies[t].centre + DVec3::Z * self.world.bodies[t].radius;
        let thick = self.air_at(ground).map_or(0.0, |a| a.rho);
        c.dry * (((end(t, thick, false) + end(here, 0.0, true)) * SPARE / (c.thrust / c.flow)).exp() - 1.0)
    }

    /// Whether ship `s`, its `body` standing on another world than home, gets back there on the propellant it has, and what it is short of. Asks what the
    /// autopilot is asked (`to_body`), so the two cannot disagree. None: it is home, or flies no trips.
    pub(super) fn way_home(&self, s: &Ship, body: &Rigid) -> Option<Check> {
        let here = self.world.near(body.pos);
        if here == 0 || s.craft.flow <= 0.0 || self.bags.contains_key(&s.body) {
            return None;
        }
        let home = &self.world.rows[0].name;
        let c = &s.craft;
        let kind = kind_of(&body.cells);
        // (no way for these engines, or nothing in the chests for a far one: propellant mends neither)
        let lacks = if trip(&self.world, &body.cells, here, 0, c.orbit).is_none() { Some(self.no_way(s, body, here, 0)) } else { self.far_lacks(s, kind, here, 0) };
        if let Some(not) = lacks {
            return Some(Check::new("Way home", Go::Care, format!("this ship does not get to {home}. {}", not.say)));
        }
        let not = match self.to_body(s, body, 0, None, false) {
            // (from another world every place there is as far, `throw_cost`: any of them stands for one's base)
            Ok(p) if p.to == Some(0) => {
                // (a pilot reads only what is not all right)
                let (go, but) = if self.to_body(s, body, 0, Some(DVec3::Z), false).is_ok() { (Go::Go, "") } else { (Go::Care, ", but not to a place you pick there") };
                return Some(Check::new("Way home", go, format!("enough fuel to fly to {home}{but}")));
            }
            Ok(_) => return Some(Check::new("Way home", Go::Go, format!("enough fuel to fly to {home}, with a stop at the station"))),
            Err(not) => not,
        };
        // (more propellant is more weight to lift: asked again with what it came to, until that carries itself too)
        let full = (0..30).fold(s.flight.fuel, |kg, _| c.dry * ((self.cost(c, c.dry + kg, body.pos, 0) / (c.thrust / c.flow)).exp() - 1.0).min(1e3));
        let say = match SHIPS.fuel.iter().rev().find(|f| f.engine == kind) {
            Some(f) if full <= c.tank => {
                let n = ((full - s.flight.fuel) / f.kg).ceil().max(1.0);
                format!("needs {n:.0} more {}{} to fly to {home}", f.item, if n == 1.0 { "" } else { "s" })
            }
            _ if not.short == "No fuel at station" => format!("the station has no fuel for the stop on the way to {home}. {}", not.say),
            _ => format!("the tanks are too small to fly to {home}: build on more, and fill them"),
        };
        Some(Check::new("Way home", Go::Care, say))
    }

    /// The bodies ship `s`, its `body` standing on `here`, reaches on the propellant it has, how many: there and back, and there alone (a giant
    /// without a way back is out of reach, as in `to_body`). What the autopilot asks besides (a map, the station's fuel) is told where a world is picked.
    pub(super) fn reaches(&self, s: &Ship, body: &Rigid, here: usize) -> (usize, usize) {
        let c = &s.craft;
        let mass = c.dry + s.flight.fuel;
        let (mut back, mut there) = (0, 0);
        let engines: Vec<u16> = body.cells.iter().copied().filter(|m| SHIPS.of(*m).is_some_and(|p| p.thrust > 0.0)).collect();
        for t in (0..self.world.bodies.len()).filter(|t| *t != here && crossing(&self.world, &engines, here, *t, c.orbit).is_some() && too_small(&self.world, &body.cells, here, *t).is_none()) {
            let need = self.cost(c, mass, body.pos, t);
            if ship::reach(c, s.flight.fuel) < need {
                continue;
            }
            let left = mass * (-need / 1.2 / (c.thrust / c.flow)).exp() - c.dry;
            if left >= self.way_back(c, here, t) {
                back += 1;
            } else if !self.world.bodies[t].gas {
                there += 1;
            }
        }
        (back, there)
    }

    /// Where the ship client i flies can go, told to its pilot and copilots (`ToServer::Ways`): the space station, then every body.
    pub(super) fn ways(&mut self, i: usize) {
        let Some(k) = self.at_controls(self.clients[i].player.id) else { return };
        // (one answer for all of them, by what the pilot may do: each asking alone, one would take the other's turn)
        let pilot = self.ships[k].pilot.and_then(|p| self.clients.iter().position(|c| c.player.id == p));
        // (its screen asks once a second; not `Client::busy`, which would swallow the click that comes with it)
        if self.tick < self.ships[k].asked || self.bags.contains_key(&self.ships[k].body) {
            return;
        }
        self.ships[k].asked = self.tick + 10;
        let s = &self.ships[k];
        let Some(b) = self.world.rigid.get(s.body) else { return };
        let (p, creative) = (b.pos, self.clients[pilot.unwrap_or(i)].creative);
        let mut ways = Vec::new();
        if s.cross.is_none() {
            let docked = |short: &str, say: &str| Way { to: ship::STATION, can: Can::Go, back: true, short: short.into(), say: say.into() };
            ways.push(if s.dock == Dock::Away { way(ship::STATION, self.to_station(k, p, creative)) } else if s.yard.is_some() { docked("Set it down", "It becomes part of the yard again, to build on.") } else { docked("Step inside", "The yellow hatch brings you back.") });
            ways.extend(self.host_ways(s, creative));
            let here = self.world.near(p);
            for t in 0..self.world.bodies.len() {
                let at = |say: String| Way { to: t as u16, can: Can::Here, back: true, short: "You are here".into(), say };
                ways.push(match t == here && s.dock == Dock::Away && s.aboard.is_none() {
                    true if self.world.bodies[t].gas => at("No ground to land on.".into()),
                    true if s.craft.orbit => at("This ship is too big to land.".into()),
                    true if s.launch.stands() => at(String::new()),
                    _ => way(t as u16, self.to_body(s, b, t, None, creative)),
                });
            }
        }
        let mates = self.world.rigid.get(self.ships[k].body).map_or(Vec::new(), |b| self.mates(&self.ships[k], b));
        for c in mates.into_iter().map(|m| m.0).chain(pilot) {
            self.clients[c].link.send(ToClient::Ways(ways.clone()));
        }
    }

    /// Whether the ship client i flies can land on body `to` at the place `dir` from its middle (as `bound_at`), as `ways` says it of a body; None: it flies none, or an
    /// airship, or is on its way between two worlds.
    pub(super) fn way_at(&self, i: usize, to: u16, dir: DVec3) -> Option<Way> {
        let id = self.clients[i].player.id;
        let s = self.ships.iter().find(|s| s.pilot == Some(id) && s.cross.is_none() && !self.bags.contains_key(&s.body))?;
        let dir = dir.try_normalize().filter(|_| (to as usize) < self.world.bodies.len())?;
        Some(way(to, self.to_body(s, self.world.rigid.get(s.body)?, to as usize, Some(dir), self.clients[i].creative)))
    }

    /// Client i out of docked ship k's seat into the space station.
    fn step_over(&mut self, i: usize, k: usize) {
        let (tone, line) = match self.aboard() {
            Some((to, look)) => {
                // (it waits for its pilot, wherever it was to go on to)
                (self.ships[k].pilot, self.ships[k].to, self.ships[k].aim) = (None, Some(ship::STATION), None);
                self.space.visiting.insert(self.clients[i].player.name.clone());
                self.put(i, to, look);
                let c = &mut self.clients[i];
                (c.seat, c.rides) = (None, false);
                c.link.send(ToClient::Helm(None));
                (Tone::Info, "Aboard the station. The yellow hatch brings you back.")
            }
            None => (Tone::Care, "The station's hatch is gone. No way in."),
        };
        self.clients[i].tell(Notice::told(tone, "ship", line));
    }

    /// Whether the station's hatch leads client i into the ship docked there: one who came out of it. After a restart nobody is known to have:
    /// then whoever stands there, when the ship is empty.
    pub(super) fn came_by(&self, i: usize, k: usize) -> bool {
        let (v, s) = (&self.space.visiting, &self.ships[k]);
        v.contains(&self.clients[i].player.name) || v.is_empty() && s.pilot.is_none() && s.riders.is_empty()
    }

    /// The docked ship the station's hatch leads to: one that has the propellant to land, or it is no way home.
    pub(super) fn hatch_ship(&self) -> Option<usize> {
        let k = self.ships.iter().position(|s| s.dock != Dock::Away && s.yard.is_none())?;
        let s = &self.ships[k];
        let p = self.world.rigid.get(s.body)?.pos;
        (ship::reach(&s.craft, s.flight.fuel) >= self.cost(&s.craft, s.craft.dry + s.flight.fuel, p, self.world.near(p))).then_some(k)
    }

    /// Client i from the station into docked ship k: its seat, or beside it when that is taken.
    pub(super) fn step_back(&mut self, i: usize, k: usize) {
        if self.ships[k].pilot.is_none() {
            return self.sit_helm(i, k);
        }
        if let Some(mid) = self.world.rigid.get(self.ships[k].body).map(|b| b.to_world(self.ships[k].helm.as_dvec3() + 0.5)) {
            self.stand_by(i, mid);
        }
    }

    /// Ship `s` with its `body` near the station, a tick on: brought into its berth `b` and held there, and its tanks filled from the
    /// station's; full, or with nothing more to come, it goes on to where it is bound.
    fn moor(&mut self, s: &mut Ship, body: &mut Rigid, b: &Berth) {
        (s.auto, s.ends) = (None, None);
        // it turns its nose to the station off it, then goes in, slower the nearer it is
        let turn = b.rot * body.rot.inverse();
        let turn = if turn.w < 0.0 { -turn } else { turn }.to_scaled_axis();
        body.rot = (DQuat::from_scaled_axis(turn.clamp_length_max(TURN * self.dt)) * body.rot).normalize();
        // (one that comes from beside or behind the station goes over or under it first, not through its wings)
        let from = b.turn.inverse() * (body.pos - b.off);
        let lane = from.y.hypot(from.z) < 0.5 && from.x < b.at.distance(b.off) + 0.5;
        let to = if from.x > 1.0 && !lane {
            let z = if from.z < 0.0 { -b.clear } else { b.clear };
            b.off + b.turn * if from.z.abs() < b.clear - 0.5 { DVec3::new(from.x, from.y, z) } else { DVec3::new(0.0, 0.0, z) }
        } else if turn.length() > 0.02 || !lane {
            b.off
        } else {
            b.at
        };
        // (its own place in a yard, between the arms, it goes straight to)
        let to = if s.yard.is_some() { b.at } else { to };
        let way = to - body.pos;
        body.pos += way.clamp_length_max((way.length() * 0.5 + 0.5).min(6.0) * self.dt);
        let gap = b.at - body.pos;
        (body.v, body.w, body.asleep, body.idle) = (DVec3::ZERO, DVec3::ZERO, false, 0.0);
        (s.flight.v, s.flight.burn, s.still, s.flew) = (DVec3::ZERO, 0.0, 0.0, true);
        if gap.length() > 0.05 || !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let kind = kind_of(&body.cells);
        let creative = s.pilot.is_some_and(|p| self.clients.iter().any(|c| c.player.id == p && c.creative));
        if let Some(y) = s.yard {
            self.yard_oxygen(s, body, y.at, creative);
        }
        let room = s.craft.tank - s.flight.fuel;
        let store = if creative { room } else { self.stored(s.yard, kind) };
        let mut kg = room.min(store).min(s.craft.tank / FILL_S).max(0.0);
        if let Some(y) = s.yard.filter(|_| !creative && kg > 0.0) {
            kg = self.take_yard_fuel(y.at, kind, kg).min(room);
        }
        s.flight.fuel += kg;
        if !creative && s.yard.is_none() && kg > 0.0 {
            if let Some(v) = self.space.kept.fuel.get_mut(kind) {
                *v -= kg;
            }
        }
        let dock = if s.craft.tank - s.flight.fuel < 1.0 { Dock::Full } else if store - kg < 1.0 { Dock::Dry } else { Dock::Filling };
        let share = s.flight.fuel / s.craft.tank * 100.0;
        if s.dock != dock {
            s.dock = dock;
            // (that they fill or are full stands in the pilot's strip)
            if dock == Dock::Dry {
                self.tell_aboard(s, Tone::Info, "ship", &format!("Docked. No fuel for this ship here, it has {share:.0} %. {}", bring(s.yard.is_some(), kind)));
            }
        }
        let Some(Goal::Via(t)) = s.to.map(Goal::of).filter(|_| dock != Dock::Filling) else { return };
        // (as asked now: the station may have given less than was reckoned on)
        s.to = Some(ship::STATION);
        let line = s.bind(&self.world.rows[t as usize].name, self.to_body(s, body, t as usize, s.aim.filter(|a| a.0 == t).map(|a| a.1), creative));
        self.tell_aboard(s, Tone::Info, "ship", &line);
    }

    /// A card to everyone aboard ship `s`, about `about`.
    pub(super) fn tell_aboard(&self, s: &Ship, tone: Tone, about: &str, line: &str) {
        for c in self.clients.iter().filter(|c| s.pilot == Some(c.player.id) || s.riders.contains_key(&c.player.name)) {
            c.tell(Notice::told(tone, about, line));
        }
    }

    /// Where a ship comes down from the station over body `b`, `ship::CLEAR` up: over level dry ground 150 m or more from the launch gantry (100 m farther counts as a metre rougher)
    /// it was built from, with nothing built there; for a ship `r` big that comes from anywhere but the station (`from_it`) right under `p`.
    pub(super) fn way_down(&self, b: usize, p: DVec3, r: f64, from_it: bool) -> DVec3 {
        let body = &self.world.bodies[b];
        let g = self.space.kept.station.as_ref().filter(|s| from_it && s.gantry.body as usize == b).map(|s| self.world.block_centre(s.gantry));
        let d = g.map_or(p - body.centre, |g| {
            let up = (g - body.centre).normalize();
            let (e, f) = up.any_orthonormal_pair();
            let ground = |x: f64, y: f64| {
                let d = (up * body.radius + e * x + f * y).normalize();
                (d, body.height(d))
            };
            let places = (0..60).map(|k| (k as f64 * std::f64::consts::TAU / 12.0, 150.0 + 70.0 * (k / 12) as f64));
            // (a base, or the ship that came down before: a look every other metre through where its hull would stand)
            let n = (r / 2.0).ceil() as i32 + 1;
            let built = |x: f64, y: f64| {
                let at = |i: i32, j: i32| ground(x + 2.0 * i as f64, y + 2.0 * j as f64);
                (-n..=n).flat_map(|i| (-n..=n).map(move |j| (i, j))).any(|(i, j)| {
                    let (d, h) = at(i, j);
                    (0..=2 * n).any(|z| self.world.edit(self.world.block_at(body.centre + d * (h + 0.5 + 2.0 * z as f64))).is_some_and(|m| m != AIR))
                })
            };
            let rough = |(a, out): (f64, f64)| {
                let (x, y) = (out * a.cos(), out * a.sin());
                let h: Vec<f64> = [(0.0, 0.0), (8.0, 0.0), (-8.0, 0.0), (0.0, 8.0), (0.0, -8.0)].iter().map(|(i, j)| ground(x + i, y + j).1).collect();
                let d = ground(x, y).0;
                let wet = self.world.fluid_surface(body.centre + d * (h[0] + 0.5)).is_some();
                (d, h.iter().copied().fold(f64::MIN, f64::max) - h.iter().copied().fold(f64::MAX, f64::min) + if wet { 1000.0 } else { 0.0 } + out * 0.01)
            };
            let mut all: Vec<(DVec3, f64, (f64, f64))> = places.map(|q| { let (d, h) = rough(q); (d, h, (q.1 * q.0.cos(), q.1 * q.0.sin())) }).collect();
            all.sort_by(|a, b| a.1.total_cmp(&b.1));
            all.iter().find(|x| !built(x.2 .0, x.2 .1)).or(all.first()).map_or(up, |x| x.0)
        });
        body.centre + d.normalize_or(DVec3::Z) * (body.radius + ship::CLEAR)
    }

    /// Where the hop of a ship that picked `aim` ends over body `b`: over that place, when it is on this body, else as `way_down`.
    fn lands_at(&self, aim: Option<(u16, DVec3)>, b: usize, p: DVec3, r: f64, from_it: bool) -> DVec3 {
        let body = &self.world.bodies[b];
        aim.filter(|a| a.0 as usize == b).map_or_else(|| self.way_down(b, body.centre + self.from_middle(b, p), r, from_it), |a| body.centre + a.1 * (body.radius + ship::CLEAR))
    }

    /// The cells of the tank that the one at `at` is part of, and what it holds and could hold, kg; None: there is none.
    pub(super) fn tank_level(&self, at: Block) -> Option<(Vec<PileKey>, (f64, f64))> {
        let kind = self.world.edit(at).and_then(|m| SHIPS.of(m))?.feeds()?;
        let all = self.joined_tank(at, kind, &BTreeMap::new());
        let level = level(&self.tanks, &all);
        Some((all.into_iter().map(|c| c.0).collect(), level))
    }

    /// The one tank that the tanks touching the one at `at` make with it, those that feed engines of `kind`: each with what it holds at most,
    /// kg, the lowest first, for that is where its fuel lies. Through the cells of `dug` too, tanks till this tick, which hold nothing.
    fn joined_tank(&self, at: Block, kind: &str, dug: &BTreeMap<PileKey, f64>) -> Vec<(PileKey, f64)> {
        let world = &self.world;
        // (a tank is always an edit: the ground round it need not be made up)
        let part = |b: Block| world.edit(b).and_then(|m| SHIPS.of(m)).filter(|p| p.fuel > 0.0);
        let holds = |b: Block| part(b).filter(|p| p.feeds() == Some(kind)).map_or(0.0, |p| p.fuel);
        let (mut all, mut seen) = (vec![at], BTreeSet::from([key(at)]));
        let mut k = 0;
        while k < all.len() && all.len() < ship::MOST {
            let beside = SIDES.iter().filter_map(|d| step(world, all[k], *d)).filter(|b| holds(*b) > 0.0 || dug.contains_key(&key(*b)));
            let new: Vec<Block> = beside.filter(|b| seen.insert(key(*b))).collect();
            all.extend(new);
            k += 1;
        }
        all.sort_by_key(|b| b.pos.z);
        all.iter().map(|b| (key(*b), holds(*b))).collect()
    }

    /// The tanks of `dug`, each with the kg it held, are gone: what they held goes to the rest of the tank they were part of, as far as that has
    /// room. Each joined tank is walked once, however many of its blocks went (a crater's).
    /// shortcut: what stood there is not known here, so a fusion engine broken beside a kerosene tank leaves it its few kg; no ship flies with both.
    fn drain_to_rest(&mut self, mut dug: BTreeMap<PileKey, f64>) {
        while let Some(&k) = dug.keys().next() {
            let tank = self.joined_tank(unkey(k), ship::CHEMICAL, &dug);
            let mut kg: f64 = tank.iter().filter_map(|t| dug.remove(&t.0)).sum();
            dug.remove(&k);
            for (t, most) in tank.into_iter().filter(|t| t.1 > 0.0) {
                if kg <= 0.0 {
                    break;
                }
                let v = self.tanks.entry(t).or_default();
                let d = (most - *v).clamp(0.0, kg);
                *v += d;
                kg -= d;
            }
        }
    }

    /// Client i's place button on the fuel tank at `at`: tanks that touch are filled as one, by as much of the stack in hand as they take, or
    /// it tells how full they are.
    pub(super) fn fill_tank(&mut self, i: usize, at: Block) {
        let c = &mut self.clients[i];
        if c.vitals.dead.is_some() || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH {
            return;
        }
        // (looking over tanks that touch is work, as walking a hull is)
        let now = self.tick0.wrapping_add(self.tick);
        if now.wrapping_sub(c.helm_used) < TICK_HZ as u64 / 2 && c.helm_used != 0 {
            return;
        }
        c.helm_used = now;
        let Some(kind) = SHIPS.of(self.world.block(at)).filter(|p| p.fuel > 0.0).and_then(|p| p.feeds()) else { return };
        let room = self.joined_tank(at, kind, &BTreeMap::new());
        let c = &mut self.clients[i];
        let (has, whole) = level(&self.tanks, &room);
        let k = c.hand as usize;
        let held = c.slots.get(k).copied().flatten();
        let fuel = held.and_then(|s| SHIPS.fuel_of(s.item)).filter(|f| f.engine == kind);
        let line = match (fuel, held) {
            (Some(f), Some(s)) if has < whole - 1.0 => {
                let used = (((whole - has) / f.kg).ceil() as u16).clamp(1, s.n);
                c.slots[k] = (s.n > used).then_some(Stack { n: s.n - used, ..s });
                let feet = c.phys.pos;
                if let Some(left) = self.pour(&room, f, s.item, used) {
                    let over = items::give(&mut self.clients[i].slots, left);
                    if over > 0 {
                        self.lay(self.world.block_at(feet + phys::up(&self.world, feet) * 0.3), vec![Stack { n: over, ..left }], (0, 0));
                    }
                }
                self.clients[i].inv_dirty = true;
                let now = level(&self.tanks, &room).0;
                format!("Fuel: {now:.0} of {whole:.0} kg")
            }
            _ => format!("Fuel: {has:.0} of {whole:.0} kg{}", if has < whole - 1.0 { if kind == ship::CHEMICAL { ". Use a stack of propellant canisters on it to fill it" } else { ". Use fusion cells on it to fill it" } } else { ", full" }),
        };
        self.clients[i].tell(Notice::told(Tone::Info, "ship", &line));
    }

    /// `n` of `item`, the fuel `f`, already taken from who held it, poured into the standing `tanks` (each with what it holds at most), in their
    /// order; what is over is lost, as with the last canister into a tank near full. The empties it leaves.
    pub(super) fn pour(&mut self, tanks: &[(PileKey, f64)], f: &ship::Fuel, item: u16, n: u16) -> Option<Stack> {
        let mut more = f.kg * n as f64;
        for &(t, most) in tanks {
            let v = self.tanks.entry(t).or_default();
            let d = (most - *v).clamp(0.0, more);
            *v += d;
            more -= d;
        }
        let left = f.empties(n);
        *self.item_made.entry(item).or_default() -= n as i64;
        *self.matter_out.entry("ships").or_default() += engine::recipes::mass(item) * n as f64 - left.map_or(0.0, |e| engine::recipes::mass(e.item) * e.n as f64);
        if let Some(e) = left {
            *self.item_made.entry(e.item).or_default() += e.n as i64;
        }
        left
    }

    /// Whether ship `s`'s body moved by `shift` has a cell in a solid block. Going straight up, what a cell stood in already does not hold it: the ground
    /// curves and a ship's floor does not, so on a small world its edge stands in the blocks beside it as it leaves the grid.
    fn hits(&self, body: &Rigid, shell: &[DVec3], up: DVec3, shift: DVec3) -> bool {
        // (moved less than a block, only a cell with its front side open can meet what the one before it did not)
        let to = body.rot.inverse() * shift;
        let front = [IVec3::X, IVec3::Y, IVec3::Z].map(|a| a * to.dot(a.as_dvec3()).signum() as i32 * (to.dot(a.as_dvec3()).abs() > 1e-6) as i32);
        // (a crown's leaves give way)
        let solid = |p: DVec3| BLOCKS.get(self.world.block(self.world.block_at(p))).is_some_and(|d| d.solid && d.fluff.is_none());
        let rises = shift.dot(up) > shift.length() * 0.999;
        shell.iter().filter(|c| shift == DVec3::ZERO || front.iter().any(|f| *f != IVec3::ZERO && !body.solid(c.floor().as_ivec3() + *f))).any(|c| {
            let mid = body.to_world(*c);
            [-0.45, 0.45].iter().any(|h| solid(mid + shift + up * *h) && !(rises && solid(mid + up * *h)))
        })
    }

    /// Those who float beside ship `s`, which stood at `was`, a tick on with it (`phys::along`); who got out of it, or comes near it while its helm is empty,
    /// goes with it from now on, who got too far off no more. Which ship is remembered: another that passes takes nobody.
    fn float_along(&mut self, s: &mut Ship, was: (DVec3, DQuat), got_out: &[(usize, DVec3)], out: &mut Vec<usize>) {
        let Some(b) = self.world.rigid.get(s.body) else { return };
        let ours = !self.bags.contains_key(&s.body) && s.aboard.is_none() && s.cross.is_none() && s.yard.is_none() && !self.world.is_yard(b);
        let waits = s.dock == Dock::Away && !s.landing && s.to.is_none();
        for (i, c) in self.clients.iter_mut().enumerate() {
            if out.contains(&i) {
                continue;
            }
            let mine = c.phys.beside == Some(s.body);
            let sits = c.spectator || c.seat.is_some() || c.vitals.dead.is_some();
            if mine {
                phys::along(&mut c.phys, was, b);
            }
            let far = phys::off_hull(b, c.phys.pos);
            let left = got_out.iter().find(|g| g.0 == i);
            // (nor one who is just stepping out of another ship)
            let near = !mine && c.phys.beside.is_none() && ours && waits && far < phys::COMES_BY && (left.is_some() || s.pilot.is_none()) && !self.ships.iter().any(|o| o.body != s.body && o.riders.contains_key(&c.player.name));
            if !(mine || near) {
                continue;
            }
            // (one already beside it changes frame when it does, `phys::along`)
            let same = mine || self.world.frame_at(b.pos) == self.world.frame_at(c.phys.pos);
            let floats = !sits && ours && same && far < phys::BESIDE && !c.phys.on_ground && phys::afloat(&self.world, c.phys.pos);
            if mine && !floats {
                if ours && far < phys::BESIDE && !c.phys.on_ground && self.world.altitude(c.phys.pos) <= engine::world::AIR_TOP_M {
                    // (below the ship it comes to the air before the ship does)
                    out.push(i);
                    continue;
                }
                // (told of its speed once: not a rider who steps out again next tick)
                c.phys.beside = None;
                s.riders.remove(&c.player.name);
                if !c.phys.on_ground {
                    c.phys.vel += s.flight.v;
                }
            } else if near && floats {
                // (stepped out this tick: the ship has moved on by one from under them; `carry` took them along if they touch its hull)
                if left.is_some_and(|g| g.1 == c.phys.pos) {
                    phys::along(&mut c.phys, was, b);
                }
                (c.phys.beside, c.phys.vel) = (Some(s.body), DVec3::ZERO);
            }
            c.player.pos = c.phys.pos.to_array();
        }
    }

    /// Every ship a tick on, those aboard with it; one down and still settled into blocks.
    pub(super) fn ships(&mut self, changed: &mut Vec<(Block, u16)>) {
        // (a carried ship after the one that carries it: it stands where that one is now)
        self.ships.sort_by_key(|s| s.aboard.is_some());
        self.loose_berths();
        self.stow();
        // (who floated into a ship is aboard it from here on, before any ship moves: moved with it once)
        for c in self.clients.iter_mut().filter(|c| c.phys.beside.is_some()) {
            if let Some(d) = self.world.rigid.deck(c.phys.pos).map(|b| b.id) {
                let from = c.phys.beside.take();
                self.ships.iter_mut().filter(|s| Some(s.body) == from && s.body != d).for_each(|s| { s.riders.remove(&c.player.name); });
            }
        }
        let on = self.on_carried();
        // (a ship that is none any more has nobody beside it, and who sits, looks on or is dead floats beside none)
        let flying: HashSet<u32> = self.ships.iter().map(|s| s.body).collect();
        self.clients.iter_mut().filter(|c| c.spectator || c.seat.is_some() || c.vitals.dead.is_some() || c.phys.beside.is_some_and(|b| !flying.contains(&b))).for_each(|c| c.phys.beside = None);
        let mut k = 0;
        while k < self.ships.len() {
            let Some(at) = self.world.rigid.list.iter().position(|b| b.id == self.ships[k].body) else {
                let mut s = self.ships.swap_remove(k);
                s.hurts.holes.clear();
                s.hurts.faults.clear();
                self.healed(&s);
                self.let_go_helm(s.pilot);
                continue;
            };
            // its pilot dead, gone, moved or a spectator: the helm is free, and unbound it lands
            let pilot = self.ships[k].pilot;
            if pilot.is_some_and(|p| !self.clients.iter().any(|c| c.player.id == p && c.rides && !c.spectator && c.vitals.dead.is_none())) {
                self.ships[k].pilot = None;
                self.ships[k].landing |= self.ships[k].to.is_none() && !self.coasts(k) && !self.waits(k);
                self.let_go_helm(pilot);
            }
            // (taken out while it moves: the world is asked by its own cells)
            let mut body = self.world.rigid.list.remove(at);
            let mut s = self.ships[k].clone();
            let mut aboard: Vec<(usize, u32, DVec3, DVec3)> = {
                let r = body.shape().radius + phys::HEIGHT + 1.0;
                self.clients.iter().enumerate().filter(|(_, c)| !c.spectator && c.avatar.is_none() && c.seat.is_none() && c.phys.pos.distance(body.pos) < r).map(|(i, c)| (i, body.id, body.to_local(c.phys.pos), body.rot.inverse() * c.phys.fwd)).collect()
            };
            let (was, going, place) = (body.rot, s.flight.v, (body.pos, body.rot));
            if !on.is_empty() {
                let mine = s.aboard.is_some();
                aboard.retain(|a| on[a.0].map_or(!mine, |b| b == s.body));
            }
            let knock = self.fly(&mut s, &mut body);
            // (one who leaves the server stays in the list as it was; one who gets out here is taken off)
            // (who gets out of it in flight: between two worlds back in, for nothing else goes that way and the ship would be gone
            // (bugs/2026-12-23_20-17-40); else with its speed, which who comes aboard sheds again)
            let (mut out, mut got_out) = (Vec::new(), Vec::new());
            for &(i, _, l, _) in &aboard {
                let c = &mut self.clients[i];
                if c.vitals.dead.is_some() {
                    continue;
                }
                let (was, is) = (s.riders.contains_key(&c.player.name), body.aboard(l));
                let v = s.flight.v;
                if c.phys.beside == Some(s.body) {
                    // (it goes along with it, `float_along`)
                } else if was && !is && s.cross.is_some() {
                    out.push(i);
                } else if was && !is {
                    c.phys.vel += v;
                    got_out.push((i, c.phys.pos));
                } else if is && !was && (c.phys.vel - v).length() < c.phys.vel.length() {
                    c.phys.vel -= v;
                }
            }
            // (who works through a player drone left their body aboard: it stays in the list, as one who left the server)
            for c in self.clients.iter().filter(|c| c.avatar.is_none()) {
                match aboard.iter().find(|a| self.clients[a.0].player.id == c.player.id && body.aboard(a.2)) {
                    _ if s.pilot == Some(c.player.id) => s.riders.insert(c.player.name.clone(), s.helm.as_dvec3() + 0.5),
                    // (one in a seat or a bed aboard is held there, `voyage`)
                    _ if c.berth.is_some_and(|b| b.body == s.body) => s.riders.insert(c.player.name.clone(), c.berth.map_or(DVec3::ZERO, |b| b.at.as_dvec3() + 0.5)),
                    Some(a) => s.riders.insert(c.player.name.clone(), a.2),
                    // (who leaves the server while floating beside it is found aboard, on their feet: it goes on without them)
                    None if c.phys.beside == Some(s.body) => s.riders.insert(c.player.name.clone(), s.helm.as_dvec3() + BY_HELM),
                    None => s.riders.remove(&c.player.name),
                };
            }
            // (only who stands in or on it is hurt when it strikes, not who stands near)
            let struck: Vec<usize> = aboard.iter().filter(|a| body.aboard(a.2)).map(|a| a.0).collect();
            self.world.rigid.list.insert(at, body);
            if !self.world.rigid.decks.contains(&s.body) {
                self.world.rigid.decks.push(s.body);
            }
            let rigid = std::mem::take(&mut self.world.rigid);
            // (who floats beside a ship is moved with that one alone)
            aboard.retain(|a| self.clients[a.0].phys.beside.is_none());
            self.carry(&rigid, &aboard);
            self.world.rigid = rigid;
            // (those who float beside it are taken in as it sets out, lands or stands on a huge ship: it would leave them)
            if s.cross.is_some() || s.landing || s.aboard.is_some() {
                out.extend((0..self.clients.len()).filter(|&i| self.clients[i].phys.beside == Some(s.body)));
            }
            self.float_along(&mut s, place, &got_out, &mut out);
            out.sort_unstable();
            out.dedup();
            // (who is in a huge ship that breaks at the ground is out before it: they were told, and stand clear of it)
            if knock > SOFT && !s.doomed {
                let lie = self.clients.iter().enumerate().filter(|(_, c)| c.berth.is_some_and(|b| b.body == s.body)).map(|(i, _)| i);
                let ids: Vec<usize> = struck.into_iter().chain(lie).chain(s.pilot.and_then(|p| self.clients.iter().position(|c| c.player.id == p))).collect();
                for i in ids {
                    let c = &mut self.clients[i];
                    let name = c.player.name.clone();
                    if !c.creative && c.avatar.is_none() && !self.rules.has(engine::rules::Rule::Soft) && c.vitals.hurt(vitals::impact_damage(knock), || format!("{name} crashed at {knock:.0} m/s")) {
                        let line = c.vitals.dead.clone();
                        self.died(&line.unwrap_or_default());
                    }
                }
            }
            let settle = s.still >= SETTLE_S && (s.flew || s.pilot.is_none());
            // (an airship's bag gives way: it comes down hard and holds; on a giant's clouds, or where a ship too big to land stops, there is no
            // ground; and with propellant left the computer never breaks one, whatever wall it meets on its way down)
            let flown = s.pilot.is_some() && !s.landing && s.to.is_none();
            let soft = self.bags.contains_key(&s.body) || s.craft.orbit || self.world.rigid.get(s.body).is_none_or(|b| self.world.bodies[self.world.near(b.pos)].gas);
            let breaks = knock >= engine::breakup::BREAKS && !soft && (flown || s.flight.fuel <= 0.0);
            // (one too big to land, falling: torn apart in the air once well down in it, else by the ground)
            let torn = s.doomed && self.world.rigid.get(s.body).is_some_and(|b| self.world.altitude(b.pos) < engine::entry::TORN_M && self.world.air_rho(b.pos) > 0.0);
            let breaks = breaks || s.doomed && knock > 0.0;
            self.ships[k] = s;
            if torn {
                self.tear(k, going);
                continue;
            }
            if breaks {
                self.wreck(k, knock, going, changed);
                continue;
            }
            self.hold_pilot(k, Some(was));
            self.hold_berths(k, Some(was));
            for i in out {
                if let Some(mid) = self.world.rigid.get(self.ships[k].body).map(|b| b.to_world(self.ships[k].helm.as_dvec3() + 0.5)) {
                    let was = self.clients[i].phys.beside.take().is_some();
                    if !self.stand_by(i, mid) && was {
                        // (no room: on its own, with the ship's speed)
                        self.clients[i].phys.vel += self.ships[k].flight.v;
                        continue;
                    }
                    self.clients[i].tell(Notice::new(Tone::Care, "ship", "Stay aboard", "Between two worlds the ship would leave you behind"));
                }
            }
            if settle && self.settle_ship(k, changed) {
                continue;
            }
            if settle {
                // (no room: again in a second)
                self.ships[k].still = self.dt;
            }
            self.gear(k);
            self.air_ship(k);
            self.rock_struck(k);
            self.rock_ahead(k);
            self.endanger(k);
            self.grow_aboard(k);
            self.sleep_away(k);
            self.airship_after(k);
            self.tell_helm(k);
            k += 1;
        }
        self.carry_stowed();
        self.gaze_ahead();
        self.tell_burns();
    }

    /// How hard the engines of every ship in flight burn, to everyone (`ToClient::Burns`): their fire shows and is heard only while they do. An airship's
    /// burner is told by itself (`airship_after`).
    pub(super) fn tell_burns(&mut self) {
        if !self.tick.is_multiple_of(BURNS_TOLD) {
            return;
        }
        let now: BTreeMap<u32, u8> = self.ships.iter().filter(|s| !self.bags.contains_key(&s.body)).map(|s| (s.body, if s.landing && s.flight.burn < TRIMS && s.flight.v.length() > FALLS { 0 } else { (s.flight.burn * 8.0).ceil().clamp(0.0, 8.0) as u8 })).filter(|b| b.1 > 0).collect();
        let all = self.tick.is_multiple_of(BURNS_ALL);
        let mut told: Vec<(u32, u8)> = now.iter().filter(|(k, v)| all || self.burns.get(k) != Some(v)).map(|(k, v)| (*k, *v)).collect();
        told.extend(self.burns.keys().filter(|k| !now.contains_key(k)).map(|k| (*k, 0)));
        self.burns = now;
        if !told.is_empty() {
            self.clients.iter().for_each(|c| c.link.send(ToClient::Burns(told.clone())));
        }
    }

    /// Ship k's landing legs and hanging ladders drawn up well over the ground and let down over it (bugs/2026-12-23_20-13-20).
    fn gear(&mut self, k: usize) {
        let s = &self.ships[k];
        let Some(b) = self.world.rigid.get(s.body) else { return };
        let body = &self.world.bodies[self.world.near(b.pos)];
        let from = self.from_middle(self.world.near(b.pos), b.pos);
        // (shortcut: over the land as it was made; on a tower higher than this it lets them down as it settles, `settle_ship`)
        let high = from.length() - body.height(from.normalize()) - b.reach();
        let sinks = -s.flight.v.dot(from.normalize());
        let away = s.cross.is_some() || s.dock != Dock::Away;
        let up = away || high > if s.drawn { GEAR_DOWN + sinks.max(0.0) * GEAR_S } else { GEAR_UP + sinks.max(0.0) * GEAR_S };
        if up == s.drawn {
            return;
        }
        let set = ship::draw_gear(b, up);
        self.ships[k].drawn = up;
        if set.is_empty() {
            return;
        }
        let id = b.id;
        self.world.rigid.set_cells(id, &set);
        let s = &mut self.ships[k];
        s.shell = self.world.rigid.get(id).map(ship::shell).unwrap_or_default();
        s.bow = bow(&s.shell, s.nose);
    }

    /// Once a second: ship k's life support looks at the cabin it stands in, fills what is new of it with oxygen from the tanks in it and
    /// draws what those inside breathe; those aboard are told when that changes.
    fn air_ship(&mut self, k: usize) {
        if !self.ships[k].craft.air || !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let mut s = self.ships[k].clone();
        let Some(body) = self.world.rigid.get(s.body) else { return };
        let was = std::mem::take(&mut s.cabin);
        let mut airs = Airs::Leaks;
        let breath = self.tick.is_multiple_of(luna::BREATH_S * TICK_HZ as u64);
        // (just loaded, the cabin is as it was left: full)
        let full = was.is_empty() && s.airs == Some(Airs::Good);
        for (from, slots) in s.chests.iter_mut().filter(|c| ship::is_air(body.cell(c.0))).take(UNITS) {
            let mut open = SIDES.iter().map(|d| *from + *d).filter(|c| !body.solid(*c)).peekable();
            if open.peek().is_some() && open.all(|c| s.cabin.contains(&c)) {
                continue;
            }
            if s.hurts.burnt(*from) {
                airs = if airs == Airs::Good { airs } else { Airs::Broken };
                continue;
            }
            if !luna::has_oxygen(slots) {
                airs = if airs == Airs::Good { airs } else { Airs::Dry };
                continue;
            }
            let cells = ship::cabin(body, *from, luna::ROOM_MAX);
            if cells.is_empty() {
                continue;
            }
            let inside = self.clients.iter().filter(|c| c.vitals.dead.is_none() && !c.creative && !c.spectator && breathes(body, &cells, c.phys.pos)).count();
            let new = if full { 0 } else { cells.difference(&was).count() };
            let kg = new as f64 * luna::FILL_KG + if breath { inside as f64 * luna::BREATH_KG * luna::BREATH_S as f64 } else { 0.0 } + if self.ships[k].hurts.holes.is_empty() || self.leaks(&self.ships[k], &cells) > 0.0 { std::mem::take(&mut s.trip.leaked) } else { 0.0 };
            let Some(moved) = luna::draw_oxygen(slots, kg) else {
                airs = if airs == Airs::Good { airs } else { Airs::Dry };
                continue;
            };
            for (item, d) in moved {
                *self.item_made.entry(item).or_default() += d;
            }
            airs = Airs::Good;
            s.cabin.extend(cells);
        }
        s.trip.leaked = 0.0;
        if s.chests.iter().all(|c| !ship::is_air(body.cell(c.0))) {
            airs = Airs::Dry;
        }
        if s.airs != Some(airs) {
            s.airs = Some(airs);
            let leak = if airs == Airs::Leaks { engine::leak::find(body) } else { None };
            let line = match airs {
                Airs::Good => "The cabin has air. You need no suit in here",
                Airs::Leaks => "No air: the cabin is open. Wear a suit.",
                Airs::Broken => "No air: the wiring burnt out. Mend it, or wear a suit.",
                Airs::Dry if s.craft.orbit => "No air: life support needs an oxygen tank from the yard's store. Wear a suit.",
                Airs::Dry => "No air: life support needs an oxygen tank. Wear a suit.",
            };
            for c in self.clients.iter().filter(|c| s.riders.contains_key(&c.player.name)) {
                c.tell(match &leak {
                    Some(l) => { let (title, todo) = l.card(); Notice::new(Tone::Bad, "air", title, todo) }
                    None => Notice::told(if airs == Airs::Good { Tone::Good } else { Tone::Bad }, "air", line),
                });
            }
        }
        self.ships[k] = s;
    }

    /// Whether feet at `p` stand in the air a ship in flight keeps.
    pub(super) fn ship_air(&self, p: DVec3) -> bool {
        self.ships.iter().any(|s| !s.cabin.is_empty() && self.world.rigid.get(s.body).is_some_and(|b| breathes(b, &s.cabin, p)))
    }

    /// Player `id` told it has no helm any more, and out of its seat if it still sits there.
    pub(super) fn let_go_helm(&mut self, id: Option<u32>) {
        let Some(c) = id.and_then(|p| self.clients.iter_mut().find(|c| c.player.id == p)) else { return };
        if c.rides {
            (c.seat, c.rides) = (None, false);
        }
        c.link.send(ToClient::Helm(None));
    }

    /// Client i's seat in a ship or a craft let go, for the one who comes back under its name this very tick (`board_again`, `ride_again`).
    pub(super) fn free_seat(&mut self, i: usize) {
        let c = &mut self.clients[i];
        let id = Some(c.player.id);
        (c.berth, c.seat, c.rides) = (None, None, false);
        self.ships.iter_mut().filter(|s| s.pilot == id).for_each(|s| s.pilot = None);
        self.free_rover(id);
    }

    /// Client i, back on the server, where it was in the ship it left by: in its seat again, at the helm or in a berth, when it sat and nobody
    /// has taken it since; else on its feet.
    pub(super) fn board_again(&mut self, i: usize) {
        let me = &self.clients[i];
        let name = &me.player.name;
        let Some((k, l)) = self.ships.iter().enumerate().find_map(|(k, s)| Some((k, *s.riders.get(name)?))) else { return };
        let s = &self.ships[k];
        // (who sits is listed at the very middle of the seat's cell, `fly_ships`)
        let cell = l.floor().as_ivec3();
        if l == cell.as_dvec3() + 0.5 && me.vitals.dead.is_none() && !me.spectator {
            if cell == s.helm {
                if s.pilot.is_none() {
                    self.sit_helm(i, k);
                    return self.show_helm(k);
                }
            } else if self.sit_aboard(i, k, cell) && self.clients[i].berth.is_some() {
                return;
            }
        }
        let s = &self.ships[k];
        let Some((p, mid)) = self.world.rigid.get(s.body).map(|b| (b.to_world(l), b.to_world(s.helm.as_dvec3() + 0.5))) else { return };
        if phys::blocked(&self.world, p) {
            self.stand_by(i, mid);
            return;
        }
        let c = &mut self.clients[i];
        (c.phys.pos, c.phys.vel) = (p, DVec3::ZERO);
        c.player.pos = p.to_array();
    }

    /// What the tick's edits did to the ships' things on the ground: a tank dug up leaves its propellant to those it was joined to, a cockpit
    /// its leave to fly without a pad.
    pub(super) fn note_ships(&mut self, changed: &[(Block, u16)]) {
        let mut dug = BTreeMap::new();
        for (b, _) in changed {
            let m = self.world.block(*b);
            if SHIPS.of(m).is_none_or(|p| p.fuel <= 0.0) {
                if let Some(kg) = self.tanks.remove(&key(*b)) {
                    dug.insert(key(*b), kg);
                }
            }
            if !ship::is_helm(m) {
                self.flown.remove(&key(*b));
                self.runs.remove(&key(*b));
                if let Some(m) = self.moored.remove(&key(*b)).filter(|m| m.kept.float.gas + m.kept.float.store > 1.0) {
                    let at = self.world.block_centre(*b);
                    let line = format!("Without its wheel the airship's bag lets go: {:.0} m3 of hydrogen is gone.", m.kept.float.gas + m.kept.float.store);
                    self.clients.iter().filter(|c| c.phys.pos.distance(at) < 16.0).for_each(|c| c.tell(Notice::told(Tone::Care, "ship", &line)));
                }
            }
        }
        // (what an airship came down beside and is dug away: what is built there next is the airship's)
        if !self.moored.is_empty() {
            let gone: HashSet<Block> = changed.iter().map(|c| c.0).filter(|b| self.world.block(*b) == AIR).collect();
            self.moored.values_mut().for_each(|m| m.shore.retain(|b| !gone.contains(b)));
        }
        self.drain_to_rest(dug);
    }

    /// Ship `s` with its `body` one tick on; the speed it struck the land at, m/s.
    fn fly(&mut self, s: &mut Ship, body: &mut Rigid) -> f64 {
        let dt = self.dt;
        let p = body.pos;
        let world = &self.world;
        let near = world.near(p);
        let high = world.altitude(p);
        if s.aboard.is_some() {
            let on = |c: &&Client| Some(c.player.id) == s.pilot && c.rides && c.vitals.dead.is_none();
            let rise = self.clients.iter().find(on).map(|c| c.last.jump);
            s.pilot = s.pilot.filter(|_| rise.is_some());
            if self.go_along(s, body, rise == Some(true)) {
                return 0.0;
            }
        }
        let world = &self.world;
        // (over ground not loaded yet it waits: there is nothing to land on)
        if s.cross.is_none() && !world.loaded(near) && high < ship::CLEAR + 500.0 {
            return 0.0;
        }
        let pilot = s.pilot.and_then(|r| self.clients.iter().find(|c| c.player.id == r && c.rides && c.vitals.dead.is_none()));
        s.pilot = pilot.map(|c| c.player.id);
        if s.cross.is_some() {
            // (still held from a boost as the way ends, jump is no hand on the stick: the computer lands the ship, as after a lift-off)
            s.launch.keeps = pilot.is_some_and(|c| c.last.jump);
            if let Some((to, why)) = self.cross(s, body) {
                self.arrived(s, to, None, why);
            }
            return 0.0;
        }
        if self.taken_over(s, body) {
            s.goes = None;
        }
        let stood = s.launch.stands();
        if self.count_down(s, body) {
            return 0.0;
        }
        if let Some(name) = pilot.filter(|_| stood).map(|c| c.player.name.clone()) {
            self.sets_off(name, body.pos);
        }
        let (world, pilot) = (&self.world, s.pilot.and_then(|r| self.clients.iter().find(|c| c.player.id == r)));
        // (an airship comes down when it is left by all)
        let floats = self.bags.contains_key(&s.body);
        if floats {
            (s.to, s.landing) = (None, !self.manned(s));
        }
        // (over a small moon its planet pulls harder than it does, from under 500 m up: up is still away from its ground, or the ship came
        // down towards the planet)
        let (pull, out) = (world.gravity(p), world.up_at(p));
        let up = if pull.dot(out) > -0.5 * pull.length() { out } else { phys::up(world, p) };
        let r = body.shape().radius;
        let jump = pilot.is_some_and(|c| c.last.jump);
        s.launch.still_held(jump);
        let mut stick = pilot.map(|c| {
            let i = &c.last;
            let look = gaze(c, up);
            Stick { fwd: i.mv[0] as f64, right: i.mv[1] as f64, rise: i.jump as i32 as f64 - i.down as i32 as f64, look, hold: None, burn: None }
        });
        // (held on since the lift-off, jump is no hand on the stick: the trip went by hand from `CLEAR_M` up, unasked)
        if let Some(k) = stick.as_mut().filter(|_| s.launch.keeps && (s.to.is_some() || s.landing)) {
            k.rise = -(pilot.is_some_and(|c| c.last.down) as i32 as f64);
        }
        // (docked, only jump or down casts off: a foot on the stick must not leave the station with its tanks half full)
        let moved = stick.is_some_and(|k| s.dock == Dock::Away && (k.fwd != 0.0 || k.right != 0.0) || k.rise != 0.0);
        // a hand on the stick takes over from the autopilot (not while the goal catches it: it would fly on for good)
        let catch = s.auto.is_some_and(|a| a.leg == Leg::Catch);
        if moved && !catch && !s.launch.rising() && (s.to.is_some() || s.landing) {
            s.keep_mark();
            (s.to, s.landing, s.aim) = (None, false, None);
            if let Some(c) = pilot {
                let on = s.mark.filter(|t| *t as usize != near).map_or(String::new(), |t| format!("{} stays marked: burn at the mark", world.rows[t as usize].name));
                c.tell(Notice::new(Tone::Info, "ship", "Autopilot off", on));
            }
        }
        // (the place it was to land on goes with its trip, whoever ended that)
        if s.to.is_none() && !s.landing {
            s.aim = None;
        }
        if pilot.is_none() || s.to.is_some() || s.landing || s.mark == Some(near as u16) {
            s.mark = None;
        }
        // so does flying by hand with an empty seat or a trip
        if pilot.is_none() || s.to.is_some() || s.landing {
            s.steer = None;
        }
        s.idle &= s.steer.is_some() && !moved && pilot.is_some_and(|c| c.last.roll == 0.0);
        // match speed ends with a new hand on the stick or a trip; its seat empty it goes on over the air while someone is near and the tanks allow it
        let company = self.company(p);
        let alone = pilot.is_none() && !(company && !floats && high > ship::LOW && s.flight.fuel > s.craft.tank * HOLDS);
        if let Some(h) = &mut s.beside {
            if s.to.is_some() || s.landing || alone || moved && !h.2 {
                s.beside = None;
                // (held its place on an empty seat until the tanks ran low)
                if company && alone && high > ship::LOW {
                    self.clients.iter().filter(|c| c.phys.pos.distance(p) < COMPANY).for_each(|c| c.tell(Notice::new(Tone::Care, "ship", "Low on fuel", "The ship drifts on")));
                }
            } else {
                h.2 &= moved;
            }
        }
        let goal = s.to.map(Goal::of);
        let berth = goal.filter(|g| g.docks()).and_then(|_| self.goal_berth(s, body));
        if let Some(b) = berth.as_ref().filter(|b| b.at.distance(p).min(b.off.distance(p)) < NEAR) {
            if matches!(goal, Some(Goal::Host(_))) {
                self.catch(s, body);
                return 0.0;
            }
            self.moor(s, body, b);
            return 0.0;
        }
        s.dock = Dock::Away;
        let world = &self.world;
        // (one too big to land is clear of all wherever it goes)
        let clear = if s.craft.orbit && !world.bodies[near].gas { self.ring(near).0 } else { ship::CLEAR };
        // high over the ground it lands on, or bound for the station from under it: a crossing round this body
        let up_there = berth.as_ref().filter(|b| b.over == near && high >= clear);
        // (or picked to land elsewhere on it)
        let aside = s.aim.is_some_and(|a| a.0 as usize == near && high > ship::CLEAR * 0.7 && self.aside(near, p, a.1) > BESIDE);
        let caught = s.auto.is_some_and(|a| matches!(a.leg, Leg::Catch | Leg::Down));
        if !caught && (up_there.is_some() || s.landing && !floats && !s.craft.orbit && !world.bodies[near].gas && (high > FAR_UP || aside)) {
            let off = world.to_inertial(p) - world.pose(near, world.time).centre;
            s.spot = up_there.is_none().then(|| {
                let from_it = self.berth(s, body).is_some_and(|b| b.at.distance(p) < 2000.0);
                self.lands_at(s.aim, near, p, r, from_it)
            });
            // (where nobody picked a place: the one it comes down on, which `sites` moves to the nearest even ground. Half of all places on the moons
            // are too steep to stand on, and some are lava)
            s.aim = s.aim.filter(|a| a.0 as usize == near).or(s.spot.map(|d| (near as u16, (d - world.bodies[near].centre).normalize())));
            s.cross = Some(Crossing { from: near as u16, to: near as u16, off, gone: 0.0, all: ship::hop(kind_of(&body.cells)) });
            (s.auto, s.ends) = (None, None);
            return 0.0;
        }
        // coming down with no place given it, as after a trip to a world by its name alone: the one under it, which `sites` moves to the nearest even ground
        // (once it has shed the way it came in with; flown on by its pilot instead, it has none any more)
        let own = world.frame_at(p) == near;
        let level = (s.flight.v - up * s.flight.v.dot(up)).length();
        if !s.landing && s.to.is_none() && !caught {
            s.aim = None;
        } else if s.landing && own && !caught && !floats && !s.craft.orbit && !world.bodies[near].gas && high > GIVEN && level < SLIDE && s.aim.is_none_or(|a| a.0 as usize != near) {
            s.aim = Some((near as u16, self.from_middle(near, p).normalize_or(up)));
        }
        // standing, with nothing asked of it, it stays down
        let rest = s.still > 0.0 && s.to.is_none() && stick.is_none_or(|k| k.rise <= 0.0);
        // a geyser under it that can lift it: blowing it throws the ship (`thrown`: the gas's velocity and its weight on this hull), resting it waits for the next blow
        let mass = s.craft.dry + s.flight.fuel;
        let lifts = |j: &geysers::Jet, up_m: f64, gas: f64| 0.5 * geysers::RHO * j.share(s.craft.area, up_m) * ship::CD * s.craft.area * gas * gas > mass * pull.length();
        let on_mouth = rest && world.mouth_under(p, r + geysers::ON_M).is_some_and(|(j, at)| lifts(j, j.place(at).1, j.full(at)));
        let thrown = world.jet_at(p).filter(|_| s.cross.is_none()).map(|(j, at)| (j.flow(at, world.time), geysers::RHO * j.share(s.craft.area, j.place(at).1), lifts(j, j.place(at).1, j.gas(at, world.time))));
        if rest && thrown.is_some_and(|t| t.2) && pilot.is_none() && !floats {
            // (nobody at the helm: the computer brings it down again)
            s.landing = true;
        }
        let rest = rest && !thrown.is_some_and(|t| t.2);
        // the ground under its keel
        let keel = s.shell.iter().map(|c| (body.to_world(*c) - p).dot(up)).fold(0.0, f64::min) - 0.5;
        // (one too big to land circles there as over a giant, and goes no lower than where the air ends)
        let in_gas = world.bodies[near].gas;
        // (one whose tanks are empty and whose path ends in the air falls through that end and breaks up, as a small ship out of propellant does at the ground;
        // it does not begin while someone aboard, or in a small ship on it, is out of the game, nor with nobody aboard: then the air's end bears it as before.
        // One already well under that end was falling when the world was saved, and goes on)
        let falls = -s.flight.v.dot(up);
        let ends = s.craft.orbit && !in_gas && s.flight.fuel <= 0.0 && s.aboard.is_none();
        let sure = falls >= engine::breakup::BREAKS && high < self.ring(near).0 + OVER_AIR && self.path(p, s.flight.v).is_none_or(|p| !p.stays());
        let fell = high < self.ring(near).0 - UNDER_AIR;
        if ends && !s.doomed && (sure || fell) && self.watched_all(s) {
            s.doomed = true;
            // (hundreds of blocks a metre of way would be asked: a part of its hull says where the ground is)
            let every = s.shell.len().div_ceil(FEELS).max(1);
            s.shell = s.shell.iter().copied().step_by(every).collect();
            for s in self.ships.iter().filter(|o| o.aboard.is_some_and(|a| a.host == s.body)).chain([&*s]) {
                self.tell_aboard(s, Tone::Bad, "depth", "The big ship is falling: its tanks are empty. Leave in a small ship if you can");
            }
        }
        s.doomed &= ends;
        // (over a giant: as deep in its air as a hull holds, one that never lands not into it at all)
        let floor = match (s.craft.orbit, in_gas) {
            _ if s.doomed => -1e9,
            (true, true) => engine::world::AIR_TOP_M,
            (true, false) => self.ring(near).0,
            (false, true) => world.hull_floor(near),
            _ => 0.0,
        };
        let gas = world.bodies[near].gas || s.craft.orbit;
        s.landing &= !gas;
        let ground = if gas { high + keel - floor } else if high < engine::world::AMP + 400.0 + r || world.near_monolith(p, 500.0) {
            // (the sea bears it, not its bed: braked for the bed it would strike the water)
            engine::edit::aim(world, p + up * keel, -up, 500.0).map_or(500.0, |h| {
                let bed = world.block_centre(h.0);
                let sea = world.fluid_surface(bed + up).map(|f| ((p + up * keel - world.bodies[near].centre).length() - f.0).max(0.0));
                sea.unwrap_or((p + up * keel - bed).dot(up) - 0.5)
            })
        } else {
            // (a guess that is never too high: over the peaks, or over the monolith where it is near)
            world.over_monolith(p, 500.0).map_or(f64::MAX, |h| h + keel).min(high - engine::world::AMP)
        };
        let mut stick = liftoff::leave(s, stick, high, dt);
        // (nobody at an airship's wheel, someone aboard: it hangs)
        stick = stick.or((floats && !s.landing && !rest || s.beside.is_some()).then(Stick::default));
        if let (Some(k), Some(h)) = (&mut stick, s.beside) {
            // (its own frame's velocities: in another's, or gone, there is nothing to keep beside)
            let away = |id: u32| self.ships.iter().any(|o| o.body == id && o.cross.is_some());
            k.hold = h.1.map_or(Some(DVec3::ZERO), |id| self.world.rigid.get(id).filter(|b| !away(id) && world.frame_at(b.pos) == world.frame_at(p)).map(|b| b.v));
            if k.hold.is_none() {
                s.beside = None;
            }
        }
        let air = self.air_at(p);
        // the turning of the frame it flies in, as pushes: so a climb is one against the stars
        let f = world.frame_at(p);
        let w = turning(world, f);
        let from = p - world.nominal(f);
        let free = high > ship::LOW;
        let spin = if free { -w.cross(w.cross(from)) } else { DVec3::ZERO };
        // (the turning's push across its way as a turn of its velocity, half before the step and half after: added as a push it wound every
        // orbit up or down by 100 m in a quarter of an hour)
        let veer = if free { DQuat::from_scaled_axis(-w * dt) } else { DQuat::IDENTITY };
        let (rho, wind) = air.map_or((0.0, DVec3::ZERO), |a| (a.rho, a.wind));
        // (the geyser's gas for the air where it is the thicker of the two)
        let (rho, wind) = thrown.filter(|t| t.1 > rho).map_or((rho, wind), |t| (t.1, t.0));
        let a = Around { g: pull + spin, up, high: if s.to.is_some() || s.landing { 0.0 } else { high }, ground, rho, wind, round: self.path(p, s.flight.v).is_some_and(|p| p.stays()), rot: body.rot };
        // (the velocity its directions go by: against the stars where it flies free, as its path)
        let way = s.flight.v + if free { w.cross(from) } else { DVec3::ZERO };
        if s.steer.is_some() {
            let low = ground < attitude::FLOOR && s.flight.v.dot(up) <= 0.0;
            if low || s.flight.late(&s.craft, &a, 2.0) {
                s.steer = None;
                if let Some(c) = pilot {
                    c.tell(Notice::told(Tone::Care, "ship", if low { "Too low to fly by hand: the computer flies." } else { "Falling too fast: the computer brakes." }));
                }
            }
        }
        // hovering with the keys let go burns what coming down takes: with no more than that left it lands
        let hovers = pilot.is_some_and(|c| !self.free_fire(s) && c.last.roll == 0.0) && !moved && (s.steer.is_none() || s.idle) && s.to.is_none() && !s.landing && s.beside.is_none() && !floats && !s.craft.orbit;
        if hovers && s.still == 0.0 && high < ship::LOW && s.launch.pad() == ship::Pad::Off && !s.launch.rising() && !world.bodies[near].gas && s.flight.fuel > 0.0 {
            let g = pull.length();
            // (`ground` is looked for no farther down than its ray goes)
            let deep = ground.max(over_ground(world, p)).max(0.0);
            let need = s.flight.v.length() + ship::sink(&s.craft, s.craft.dry + s.flight.fuel, self.ball(near), a.rho, deep) + g * SPARE_S;
            let have = ship::reach(&s.craft, s.flight.fuel);
            // (told once, not at each touch of the keys on the way down)
            s.short &= have < need * 1.5;
            if have < need {
                if !std::mem::replace(&mut s.short, true) {
                    self.tell_aboard(s, Tone::Care, "ship", "Too little fuel to hover: the ship lands.");
                }
                (s.landing, s.steer, s.idle) = (true, None, false);
            }
        }
        // to another world by way of an orbit; caught there, round and down
        let creative = pilot.is_some_and(|c| c.creative);
        let far = |t: usize| ship::far(kind_of(&body.cells), &world.rows[near].name, &world.rows[t].name).filter(|_| !creative);
        let over = goal.and_then(|t| if t.docks() { berth.as_ref().map(|b| b.over) } else { t.body().map(|b| b as usize) }).filter(|t| *t != near);
        if over.is_none() && !caught {
            (s.auto, s.ends) = (None, None);
        }
        let mut by_itself = if caught { self.caught(s, body, near) } else { None };
        if let Some(t) = over.filter(|_| !caught && self.orbits(near, p)) {
            // (without what a far way burns it does not leave: it goes on round)
            if far(t).is_some_and(|f| !holds_far(s, f)) {
                self.tell_aboard(s, Tone::Care, "ship", "Too few methane tanks: the trip is off.");
                (s.to, s.auto) = (None, None);
                return 0.0;
            }
            let trip = crossing(world, &body.cells, near, t, s.craft.orbit).unwrap_or(600.0);
            by_itself = Some(self.legs(s, body, (near, t), (ground, a.rho), trip));
            if s.cross.is_some() {
                self.leaves_far(s, far(t));
                return 0.0;
            }
        }
        // by hand to another world: off once its own way leads there; from one too small to go round its computer takes it from where crossings begin
        if let Some(t) = s.mark.filter(|_| !caught) {
            let way = crossing(world, &body.cells, near, t as usize, s.craft.orbit).unwrap_or(600.0);
            let f = far(t as usize);
            if engine::transfer::rounds(world, near) {
                // (the same: without it the ship only goes round wider)
                if f.is_none_or(|f| holds_far(s, f)) {
                    self.thrown(s, p, (near, t as usize), s.flight.burn, way);
                }
            } else if high >= clear && s.flight.burn > 0.0 && s.flight.v.dot(up) > LEAVES {
                // (its engines still taking it away; not while it only hops about up there)
                let plan = self.to_body(s, body, t as usize, None, pilot.is_some_and(|c| c.creative));
                let line = s.bind(&world.rows[t as usize].name, plan);
                (s.mark, s.steer) = (None, None);
                self.tell_aboard(s, Tone::Info, "ship", &line);
            }
            if s.cross.is_some() {
                self.leaves_far(s, f);
                return 0.0;
            }
        }
        // clear of the ground, the autopilot's crossing begins
        if let Some(t) = goal.filter(|_| high >= clear && by_itself.is_none()) {
            // (to the station over another body it goes over that body first)
            let over = if t.docks() { berth.as_ref().map(|b| b.over as u16) } else { t.body() };
            let Some(t) = over else {
                self.tell_aboard(s, Tone::Info, "ship", gone(s));
                (s.to, s.landing) = (None, true);
                return 0.0;
            };
            // (a huge ship may have gone on to another world since: whether the engines and the tanks reach it there is asked again)
            if let Some(h) = s.to.and_then(|t| if let Goal::Host(n) = Goal::of(t) { self.host(n) } else { None }) {
                if let Err(not) = self.to_host(s, h, false, body) {
                    self.tell_aboard(s, Tone::Care, "ship", &format!("Big ship: {}. {} The ship lands.", not.short, not.say));
                    (s.to, s.landing) = (None, true);
                    return 0.0;
                }
            }
            let off = world.to_inertial(p) - world.pose(near, world.time).centre;
            // (what a far way burns goes at its start; without it, since the plan was made, it stays)
            let far = ship::far(kind_of(&body.cells), &world.rows[near].name, &world.rows[t as usize].name).filter(|_| !pilot.is_some_and(|c| c.creative));
            if let Some(f) = far {
                let Some(made) = burn_far(s, f) else {
                    self.tell_aboard(s, Tone::Care, "ship", &format!("Too few {}s aboard: the ship stays here.", f.item));
                    (s.to, s.landing) = (None, false);
                    return 0.0;
                };
                self.used_up(&made);
            }
            let world = &self.world;
            s.cross = Some(Crossing { from: near as u16, to: t, off, gone: 0.0, all: if t as usize == near { ship::hop(kind_of(&body.cells)) } else { crossing(world, &body.cells, near, t as usize, s.craft.orbit).unwrap_or(600.0) } });
            // (from a world too small to go round: straight up, and caught where it goes to)
            s.ends = (t as usize != near).then(|| self.arrival(s, near, t as usize, world.time + s.cross.map_or(0.0, |c| c.all))).filter(|e| e.came != DVec3::ZERO);
            s.auto = None;
            return 0.0;
        }
        // (one too big to land that would come down into the air, and nobody at its helm: the computer brings it round, until its low point is well over the air)
        let low = self.path(p, s.flight.v).map_or(f64::MIN, |p| p.low as f64);
        s.caught = stick.is_none() && s.to.is_none() && self.catches(s, p) && (!a.round || s.caught && low < ship::LOW + 0.5 * OVER_AIR);
        let stick = stick.or(s.caught.then(|| Stick { burn: Some(self.catch_burn(s, near, p)), ..Default::default() }));
        // (over a giant there is nothing to land on: with nobody at the helm it goes on circling)
        let stick = stick.or(gas.then(Stick::default));
        // (over the air it goes on with its engines off while anyone is aboard or near, so who got out finds it beside them; left by all, or come so low that
        // braking cannot wait, it lands; in an orbit that stays one who left the server aboard counts too, ADR 0639)
        s.left = if company || a.round && !s.riders.is_empty() { 0.0 } else { s.left + dt };
        let drifts = high > ship::LOW && !s.flight.late(&s.craft, &a, SOON_S);
        let stays = (a.round || drifts) && !floats && !s.landing && s.left < LEFT_S;
        let stick = stick.or(stays.then(Stick::default));
        if stick.is_none() && !s.landing && !floats && !gas && s.to.is_none() && high > ship::LOW * 0.9 {
            s.landing = true;
            for c in self.clients.iter().filter(|c| c.phys.pos.distance(p) < COMPANY) {
                c.tell(Notice::new(Tone::Info, "ship", "The ship lands by itself", ""));
            }
        }
        let flown = if by_itself.is_some() { by_itself } else if s.landing { None } else if s.to.is_some() { Some(Stick { rise: 1.0, look: up, ..Default::default() }) } else { stick };
        let hands = pilot.filter(|_| s.steer.is_some() && !s.idle && !caught).map(|c| {
            let k = &c.last;
            let turn = |x: f32| x.clamp(-1.0, 1.0) as f64;
            (Hands { pitch: turn(k.mv[0]), yaw: turn(k.mv[1]), roll: turn(k.roll) }, if k.jump { 1.0 } else if k.down { attitude::GENTLE } else { 0.0 })
        });
        let flown = match hands {
            Some((_, share)) => Some(Stick { rise: share, burn: Some((body.rot * DVec3::Z, share)), ..Default::default() }),
            None => flown,
        };
        let nose = body.rot * s.nose;
        let down_on = self.comes_down(s, body, near).filter(|_| own);
        let (creative, burns) = (self.free_fire(s), self.air_burns(near));
        let mut made = Vec::new();
        if let Some(b) = self.bags.get_mut(&s.body).filter(|_| rest && pilot.is_some()) {
            // (its pilot seated, it stands with its bag kept full)
            s.flight.v = DVec3::ZERO;
            b.step(s, Some(Stick::default()), nose, &a, burns, creative, dt, &mut made);
        }
        if rest {
            self.used_up(&made);
            (s.flight.v, s.flight.burn) = (DVec3::ZERO, 0.0);
            // (on a giant's clouds it lies, never as blocks, nor on a geyser's mouth, whose next blow throws it)
            s.still += if gas || on_mouth { 0.0 } else { dt };
            if on_mouth && !s.told {
                s.told = true;
                self.tell_aboard(s, Tone::Care, "ship", "You stand on a geyser. Its next blow throws the ship: move off it");
            }
            return 0.0;
        }
        s.flight.v = veer * s.flight.v;
        let flown = if let Some(b) = self.bags.get_mut(&s.body) {
            b.step(s, flown, nose, &a, burns, creative, dt, &mut made);
            airships::steer(flown, nose, up, b.turned)
        } else {
            // (in a giant's air its computer flies it against the air that carries it, not against the stars)
            let drift = world.deep_at(p).filter(|_| !s.craft.orbit).map_or(DVec3::ZERO, |h| h.vel * h.share);
            // (landing it goes over sideways to its place, slower the nearer, and straight down the last of the way)
            let place = s.aim.filter(|a| own && s.landing && flown.is_none() && !floats && a.0 as usize == near && ground > r);
            // (on a cargo run it comes down on the cells it stood on, its hull's middle over where that was, to the last)
            let berth = down_on.filter(|_| flown.is_none() && !floats).map(|b| (b.0 - p) - up * (b.0 - p).dot(up)).filter(|to| to.length() < BESIDE);
            let drift = drift + berth.map(|to| (to * 0.5).clamp_length_max(SLIDE)).unwrap_or_else(|| place.map_or(DVec3::ZERO, |(_, d)| {
                let from = self.from_middle(near, p);
                let to = d * from.length() - from;
                let to = to - up * to.dot(up);
                if to.length() < BESIDE { (to * 0.25).clamp_length_max(SLIDE) } else { DVec3::ZERO }
            }));
            s.flight.v -= drift;
            s.flight.step(&s.craft, &Around { wind: a.wind - drift, ..a }, flown.map(|k| Stick { hold: k.hold.map(|v| v - drift), ..k }), dt);
            s.flight.v += drift;
            flown
        };
        s.flight.v = veer * s.flight.v;
        // the nose after the look, when it is flown, and upright under the pull
        let mut rot = (DQuat::from_rotation_arc(body.rot * DVec3::Z, up).to_scaled_axis().clamp_length_max(TURN * dt), 0.0f64);
        if let Some(k) = flown.filter(|k| s.to.is_none() && (k.fwd != 0.0 || k.right != 0.0)) {
            let (nose, look) = (phys::tangent(body.rot * s.nose, up, up), phys::tangent(k.look, up, up));
            let most = s.craft.trim.turns(s.craft.dry + s.flight.fuel) * dt;
            rot.1 = (nose.cross(look).dot(up).atan2(nose.dot(look)) * 1.5 * dt).clamp(-most, most);
        }
        if let Some((_, to)) = down_on.filter(|_| flown.is_none()) {
            let (nose, look) = (phys::tangent(body.rot * s.nose, up, up), phys::tangent(to * s.nose, up, up));
            let most = s.craft.trim.turns(s.craft.dry + s.flight.fuel) * dt;
            rot.1 = (nose.cross(look).dot(up).atan2(nose.dot(look)) * 1.5 * dt).clamp(-most, most);
        }
        let was = body.rot;
        body.rot = if let (Some((h, _)), Some(hold)) = (hands, &mut s.steer) {
            // (a hand on the keys ends a hold: it keeps as the pilot leaves it)
            if h.pitch != 0.0 || h.yaw != 0.0 {
                *hold = Hold::Still;
            }
            attitude::turn(was, &mut s.spin, h, hold.way(way, up), s.nose, s.craft.trim.turns(s.craft.dry + s.flight.fuel), dt)
        } else if let Some(want) = s.auto.and_then(|a| a.want) {
            attitude::turn(was, &mut s.spin, Hands::default(), Some(want), s.nose, s.craft.trim.turns(s.craft.dry + s.flight.fuel), dt)
        } else {
            s.spin = DVec3::ZERO;
            (DQuat::from_axis_angle(up, rot.1) * DQuat::from_scaled_axis(rot.0) * was).normalize()
        };
        let land = !in_gas && high < engine::world::AMP + engine::world::BUILD_HEADROOM + r + s.flight.v.length() * dt || world.near_monolith(p, r + s.flight.v.length() * dt);
        if land && body.rot.angle_between(was) > 1e-6 && self.hits(body, &s.shell, up, DVec3::ZERO) {
            (body.rot, s.spin) = (was, DVec3::ZERO);
        }
        let mut knock: f64 = 0.0;
        // (the sea bears it: it comes down on the water, not on its bed)
        // (as a giant's cloud tops bear whoever stands on them)
        // (level is not down, whatever the last digit says: else what goes level along the air's end is stopped dead)
        let down = |d: DVec3| d.dot(up) < -1e-9;
        let clouds = |p: DVec3, d: DVec3| gas && down(d) && world.altitude(p + d) + keel < floor;
        let sea = |p: DVec3, d: DVec3| clouds(p, d) || down(d) && world.fluid_surface(p + d + up * (keel + 0.5)).is_some() && world.fluid_surface(p + up * (keel + 0.5) - d).is_none();
        let n = if land { (s.flight.v.length() * dt / 0.8).ceil().max(1.0) as usize } else { 1 };
        for _ in 0..n {
            let d = s.flight.v * (dt / n as f64);
            if !land && !clouds(body.pos, d) || land && !self.hits(body, &s.shell, up, d) && !sea(body.pos, d) {
                body.pos += d;
                continue;
            }
            // on only up and down, or only across, or not at all
            let v = s.flight.v;
            let rise = up * v.dot(up);
            let keep = [rise, v - rise, DVec3::ZERO].into_iter().find(|v| !self.hits(body, &s.shell, up, *v * (dt / n as f64)) && !sea(body.pos, *v * (dt / n as f64))).unwrap_or(DVec3::ZERO);
            // (a bag that the wind lays against a hill gives way: only how hard its deck comes down counts)
            // (what stops it in a giant's air is ever thicker air, not a floor it strikes; nor is the air's end, that bears one too big to land)
            knock = knock.max(if in_gas || s.craft.orbit && !s.doomed { 0.0 } else if floats { (v - keep).dot(up).abs() } else { (v - keep).length() });
            // (coming down, its deck holds on the ground, or it would slide before the wind for ever)
            let keep = if floats && v.dot(up) <= 0.0 && keep.dot(up).abs() < 1e-6 && flown.is_none_or(|k| k.rise < 0.0) { keep * (1.0 - GRIP * dt / n as f64 / keep.length().max(1e-9)).max(0.0) } else { keep };
            if v.dot(up) > 0.0 && keep.dot(up) < 1e-6 && !s.held {
                s.held = true;
                if let Some(c) = pilot {
                    c.tell(Notice::new(Tone::Care, "ship", "Something holds the ship down", "Clear the blocks on or in it"));
                }
            }
            s.flight.v = keep;
            body.pos += keep * (dt / n as f64);
        }
        if !land && !floats {
            self.meet_rocks(s, body);
        }
        s.sunk &= high < floor + OVER_AIR;
        if s.craft.orbit && !in_gas && !a.round && !s.sunk && world.bodies[near].air && high < floor + 50.0 {
            s.sunk = true;
            self.tell_aboard(s, Tone::Care, "depth", "The air starts here: this ship is too big to go any lower");
        }
        if in_gas && !s.craft.orbit {
            let now = world.altitude(body.pos);
            let sank = |to: f64| now < to && high >= to;
            if sank(AIR_IN) && s.craft.thrust < (s.craft.dry + s.flight.fuel) * pull.length() * ENOUGH {
                self.tell_aboard(s, Tone::Bad, "depth", &format!("{} pulls harder than these engines push: the ship is sinking", world.bodies[near].name));
            } else if sank(floor + 150.0) {
                self.tell_aboard(s, Tone::Bad, "depth", "The hull groans: it goes no deeper than this");
            }
        }
        let down = s.flight.v.dot(up) <= 0.05 && s.flight.v.length() < 0.5 && land && (self.hits(body, &s.shell, up, -up * 0.12) || sea(body.pos, -up * 0.12));
        s.still = if down && stick.is_none_or(|k| k.rise <= 0.0) && s.to.is_none() { s.still + dt } else { 0.0 };
        if s.still > 0.0 {
            s.aim = None;
        }
        if s.still == 0.0 {
            s.told = false;
        }
        s.flew |= !down;
        self.used_up(&made);
        // out of a body's reach, or into one: its frame's
        if let Some(q) = self.world.reframe(&mut body.pos, &mut s.flight.v) {
            body.rot = (q * body.rot).normalize();
        }
        (body.v, body.w, body.asleep, body.idle) = (s.flight.v, DVec3::ZERO, false, 0.0);
        knock
    }

    /// Ship `s` off on a far way: what `f` burns out of its chests, booked.
    fn leaves_far(&mut self, s: &mut Ship, f: Option<&ship::Far>) {
        if let Some(made) = f.and_then(|f| burn_far(s, f)) {
            self.used_up(&made);
        }
    }

    /// The items `made` a ship in flight used up (under 0) and was left with, booked.
    fn used_up(&mut self, made: &[(u16, i64)]) {
        for (item, n) in made {
            *self.item_made.entry(*item).or_default() += n;
            *self.matter_out.entry("ships").or_default() -= engine::recipes::mass(*item) * *n as f64;
        }
    }

    /// Ship `s` a tick on in its crossing: its place on the path between its two bodies as they stand now, its burns paid, its floor turned
    /// slowly to the goal. There, it lands.
    /// The body it circles from now on, its trip over, and why it does not land there.
    fn cross(&self, s: &mut Ship, body: &mut Rigid) -> Option<(usize, &'static str)> {
        let world = &self.world;
        let mut c = s.cross?;
        let docks = s.to.is_some_and(|t| Goal::of(t).docks());
        // round one body: up to the station or down from it (their places turn with the body)
        let hop = c.from == c.to;
        let end = if !hop {
            DVec3::ZERO
        } else if docks {
            body.shape();
            let Some(berth) = self.goal_berth(s, body) else {
                self.tell_aboard(s, Tone::Info, "ship", gone(s));
                (s.cross, s.to, s.landing) = (None, None, true);
                return None;
            };
            world.to_inertial(berth.off)
        } else {
            // (a save keeps no spot: the same one again)
            let here = s.aim;
            let r = body.reach();
            let from_it = self.berth(s, body).is_some_and(|b| b.over == c.from as usize && (b.at.distance(world.bodies[b.over].centre) - c.off.length()).abs() < 2000.0);
            let spot = *s.spot.get_or_insert_with(|| self.lands_at(here, c.from as usize, body.pos, r, from_it));
            world.to_inertial(spot)
        };
        if !hop {
            // (the rest of its burns, and what landing takes)
            let t = c.to as usize;
            let (to_go, mass) = (1.0 - c.burnt(c.gone), s.craft.dry + s.flight.fuel);
            let ends = s.ends.unwrap_or_default();
            let ((g, r), (gt, rt)) = (self.ball(c.from as usize), self.ball(t));
            let out = if ends.go == DVec3::ZERO { ship::escape(g, r, c.off.length().max(r + ship::CLEAR)) } else { 0.0 };
            let caught = if ends.came == DVec3::ZERO { ship::away(gt, rt) * (1.0 - to_go) } else { 0.0 };
            // (from half way round: where it arrives is not known; and up to a station there, `cost_up`)
            let throw = s.aim.filter(|a| a.0 == c.to).map_or(0.0, |_| ship::throw(gt, rt, std::f64::consts::PI) * if self.thick(t) { 1.0 } else { 2.0 });
            let up = if docks { self.goal_berth(s, body).map_or(0.0, |b| ship::lift(gt, rt, rt + ship::CLEAR, self.from_middle(b.over, b.at).length())) } else { 0.0 };
            let ahead = (out * to_go + self.arrives(&s.craft, mass, t) - caught + throw + up) * SPARE;
            let back = (self.way_back(&s.craft, c.from as usize, t), world.bodies[t].gas || s.craft.orbit);
            self.boost_ship(s, &c, ahead, back);
        }
        // (one that will circle a body with ground ends its way over the air)
        let circles = !docks && s.craft.orbit && !world.bodies[c.to as usize].gas;
        let over = if circles { self.ring(c.to as usize).1 - ship::CLEAR } else { 0.0 };
        let at = |t: f64| if hop { c.round(t, world.pose(c.from as usize, world.time).centre, end, docks) } else { c.way(world, t, over, s.ends.as_ref()) };
        let was = c.gone;
        // (its own time, which its sleeping crew has faster, `voyage`; slower while its coolant leaks, faster on hot engines)
        let slow = s.hurts.slow() * s.trip.boost.pace;
        let step = self.dt * s.trip.pace * slow;
        let now = (was + step).min(c.all);
        s.trip.step = now - was;
        // (over a whole tick: the last may be a sliver of one)
        let v = (at(now) - at((now - step).max(0.0))) / step.min(now).max(1e-9) * slow;
        // (round the rocks on its way: at the speed it really goes, with the world it is by)
        let by = if now * 2.0 < c.all { c.from } else { c.to } as usize;
        let past = v * s.trip.pace + world.frame_vel(by, world.nominal(by));
        let aside = engine::rocks::round(world, at(now), past, body.reach(), now.min(c.all - now));
        let (f, x) = (world.frame_at(body.pos), world.locate(at(now) + aside));
        let ((g, r), (gt, rt)) = (self.ball(c.from as usize), self.ball(c.to as usize));
        // (from higher up less: the station's gain)
        let from = c.off.length().max(r + ship::CLEAR);
        let cost = if hop && !docks {
            let thrown = s.aim.filter(|_| from < r + FAR_UP).map_or(0.0, |_| {
                // (over the ground, as it was reckoned: the ground has turned since it left)
                let (then, now) = (world.pose(c.from as usize, world.time - c.gone), world.pose(c.from as usize, world.time));
                ship::throw(g, r, (then.rot.inverse() * c.off).angle_between(now.rot.inverse() * (end - now.centre)))
            } * if self.thick(c.from as usize) { 1.0 } else { 2.0 });
            self.fall_cost(c.from as usize, from) + thrown
        } else if hop { ship::lift(g, r, from, end.distance(world.pose(c.from as usize, world.time).centre)) } else {
            // (what it burns to leave an orbit and to be caught in one it burns there, `autopilot`)
            let ends = s.ends.unwrap_or_default();
            (if ends.go == DVec3::ZERO { ship::escape(g, r, from) } else { 0.0 }) + if ends.came == DVec3::ZERO { ship::away(gt, rt) } else { 0.0 }
        };
        let dv = cost * (c.burnt(now) - c.burnt(was));
        let mass = s.craft.dry + s.flight.fuel;
        s.flight.fuel = (s.flight.fuel - mass * (1.0 - (-dv * s.craft.flow / s.craft.thrust).exp())).max(0.0);
        s.flight.burn = if dv > 0.0 { 1.0 } else { s.trip.boost.flow };
        let (from, to) = (world.pose(f, world.time).rot, world.pose(x.1, world.time).rot.inverse());
        body.rot = to * from * body.rot;
        body.pos = x.0;
        s.flight.v = to * v;
        // (its floor to the goal over the second half: down is there when it lands; its engines ahead where it is to brake)
        let brakes = s.ends.filter(|e| e.came != DVec3::ZERO && c.all - now < 25.0);
        let up = if let Some(e) = brakes { to * e.came } else { to * (at(now) - world.pose(if now * 2.0 < c.all { c.from } else { c.to } as usize, world.time).centre).normalize_or(DVec3::Z) };
        body.rot = (DQuat::from_scaled_axis(DQuat::from_rotation_arc(body.rot * DVec3::Z, up).to_scaled_axis().clamp_length_max(0.1 * self.dt)) * body.rot).normalize();
        (body.v, body.w, body.asleep, body.idle) = (DVec3::ZERO, DVec3::ZERO, false, 0.0);
        c.gone = now;
        s.cross = Some(c);
        if now >= c.all && !hop && !docks {
            self.came(s, c.to as usize);
        }
        if now >= c.all && docks && !autopilot::catches(&s.ends) {
            // (at its berth it is moored; over the station's body, the way up to it is next)
            (s.cross, s.ends, s.flight.v) = (None, None, DVec3::ZERO);
        } else if now >= c.all && autopilot::catches(&s.ends) {
            // (as fast as it came: the goal is to catch it first)
            // (flown by hand, its pilot has it back once it goes round there)
            let by_hand = s.mark == Some(c.to) && s.pilot.is_some();
            let lands = !docks && !circles && !by_hand && !world.bodies[c.to as usize].gas;
            (s.cross, s.landing, s.spot, s.auto) = (None, lands, None, Some(autopilot::Auto::new(Leg::Catch, 0.0)));
            s.flight.v -= turning(world, x.1).cross(body.pos - world.nominal(x.1));
            if !docks {
                s.to = None;
            }
            if by_hand && !circles && !world.bodies[c.to as usize].gas {
                if let Some(p) = self.clients.iter().find(|p| Some(p.player.id) == s.pilot) {
                    p.tell(Notice::new(Tone::Good, "ship", format!("{} catches the ship", world.rows[c.to as usize].name), "Once it is in orbit you fly again"));
                }
            } else if !lands && !docks {
                return Some((c.to as usize, self.why_circles(c.to as usize, circles)));
            }
        } else if now >= c.all {
            (s.cross, s.ends, s.to, s.landing, s.flight.v, s.spot) = (None, None, None, true, DVec3::ZERO, None);
            // a giant has no ground: the ship circles it, engines off, at the speed that takes against the stars
            if world.bodies[c.to as usize].gas || circles {
                let (from, w) = (body.pos - world.nominal(x.1), turning(world, x.1));
                let round = w.cross(from);
                (s.landing, s.flight.v) = (false, round.try_normalize().unwrap_or(up.any_orthonormal_vector()) * (world.gravity(body.pos).length() * from.length()).sqrt() - round);
                if !hop {
                    return Some((c.to as usize, self.why_circles(c.to as usize, circles)));
                }
                if let Some(p) = self.clients.iter().find(|p| Some(p.player.id) == s.pilot) {
                    p.tell(Notice::new(Tone::Info, "ship", format!("Circling {}", world.rows[c.to as usize].name), self.why_circles(c.to as usize, circles)));
                }
            }
        }
        None
    }

    /// Why a ship goes round body `to` and does not land there (`big`: it is too big).
    fn why_circles(&self, to: usize, big: bool) -> &'static str {
        if big { "This ship is too big to land." } else if self.world.rows[to].deep.is_some() { "No ground to land on, but you can fly down into its clouds." } else { "No ground to land on." }
    }

    /// Ship k set back into the grid where it stands: at its nearest quarter turn, up to `LIFT` layers higher where the ground is in the
    /// way. False when it does not fit; then it stands as the body it is.
    fn settle_ship(&mut self, k: usize, changed: &mut Vec<(Block, u16)>) -> bool {
        let mut s = self.ships[k].clone();
        let Some(mut body) = self.world.rigid.get(s.body).cloned() else { return false };
        // (on its cargo run it stands where it stood, not a hand's breadth beside)
        (body.pos, body.rot) = self.rests_by(&s, &body).unwrap_or((body.pos, body.rot));
        let at = self.world.block_at(body.to_world(s.helm.as_dvec3() + 0.5));
        let snapped = self.rests_by(&s, &body).is_some();
        let (rot, flip) = cell_turn(&self.world, at);
        let q = rot.inverse() * body.rot;
        let quarter = (2.0 * q.z.atan2(q.w) / std::f64::consts::FRAC_PI_2).round().rem_euclid(4.0) as usize;
        let [c, n] = engine::edit::TURNS[quarter];
        // (a step in the body's cells as one in the grid's)
        let across = |o: IVec3| IVec3::new(o.x * c - o.y * n, if flip { -(o.x * n + o.y * c) } else { o.x * n + o.y * c }, o.z);
        let cells: Vec<(IVec3, u16)> = (0..body.cells.len() as i32)
            .map(|j| IVec3::new(j % body.dims.x, (j / body.dims.x) % body.dims.y, j / (body.dims.x * body.dims.y)))
            .map(|c| (c, ship::let_down(body.cell(c))))
            .filter(|c| c.1 != AIR)
            .collect();
        // (legs still drawn up need room under the ship: as many layers higher as it is high)
        let lift = if cells.iter().any(|c| body.cell(c.0) != c.1) { LIFT + body.dims.z } else { LIFT };
        let place = |s: &Server, by: IVec3| -> Option<Vec<Block>> {
            cells.iter().map(|(c, _)| step(&s.world, at, across(*c - s.ships[k].helm) + by).filter(|b| BLOCKS.get(s.world.block(*b)).is_none_or(|d| !d.solid || d.fluff.is_some()))).collect()
        };
        // (the wind lays an airship against what stands there: a block or two off it, as wide as the grid's cells are here, it has room)
        let sides = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y];
        let off = if self.bags.contains_key(&s.body) { 2 } else { 0 };
        let aside = std::iter::once(IVec3::ZERO).chain((1..=off).flat_map(|k| sides.map(|d| d * k)));
        let Some(to) = aside.flat_map(|d| (0..=lift).map(move |l| d + IVec3::Z * l)).find_map(|by| place(self, by)) else {
            if snapped {
                // (its place is taken: then where it lies)
                self.ships[k].goes = None;
                return false;
            }
            if !self.ships[k].told {
                self.ships[k].told = true;
                if let Some(c) = self.clients.iter().find(|c| Some(c.player.id) == s.pilot) {
                    c.tell(Notice::new(Tone::Care, "ship", "Too uneven to stand here", "Get out, or lift off to flatter ground"));
                }
            }
            return false;
        };
        // (what waits outside a ship from another world, before its own blocks stand there)
        let outside = s.came.filter(|c| c.to == at.body).map(|_| (self.outside(self.world.block_centre(at)), self.way_home(&s, &body)));
        // who stands in it stands where they stood in the grid's
        let riders: Vec<(usize, DVec3)> = self.clients.iter().enumerate().filter(|(_, c)| !c.spectator && c.seat.is_none()).map(|(i, c)| (i, body.to_local(c.phys.pos))).filter(|(_, l)| l.cmpge(DVec3::splat(-0.5)).all() && l.cmple(body.dims.as_dvec3() + 2.0).all()).collect();
        let pilot = s.pilot.and_then(|p| self.clients.iter().position(|c| c.player.id == p));
        let lie: Vec<(usize, IVec3)> = self.clients.iter().enumerate().filter_map(|(i, c)| c.berth.filter(|b| b.body == s.body).map(|b| (i, b.at))).collect();
        self.healed(&s);
        self.world.rigid.remove(s.body);
        self.world.rigid.decks.retain(|d| *d != s.body);
        self.ships.remove(k);
        let mut full = s.flight.fuel;
        let mut faces: HashMap<u16, u16> = HashMap::new();
        let mut helm = at;
        for ((c, m), b) in cells.iter().zip(&to) {
            // (its twin for the way it now faces)
            let m = *faces.entry(*m).or_insert_with(|| BLOCKS.get(*m).filter(|d| turned(*m, (d.turn as usize + 1) % 4) != *m).map_or(*m, |d| {
                let t = engine::edit::TURNS[d.turn as usize];
                let g = across(IVec3::new(t[0], if s.flip { -t[1] } else { t[1] }, 0));
                turned(*m, engine::edit::TURNS.iter().position(|t| (t[0], t[1]) == (g.x, g.y)).unwrap_or(0))
            }));
            // (a torch, a rail or an open door in the way drops, its other half with it; leaves give way)
            let old = self.world.block(*b);
            if old != AIR && BLOCKS.get(old).is_some_and(|d| d.fluff.is_none()) {
                if let Some(p) = engine::edit::partner(&self.world, *b, old).filter(|p| !to.contains(p)) {
                    self.world.set_block(p, AIR);
                    changed.push((p, AIR));
                }
                self.knock_off(*b, old);
            }
            self.world.set_block(*b, m);
            changed.push((*b, m));
            if let Some(x) = s.chests.iter().find(|x| x.0 == *c) {
                // (a switch's links turn with the ship; one to what was not aboard ends: here something else stands there)
                let aboard = |o: IVec3| IVec3::new(o.x, if s.flip { -o.y } else { o.y }, o.z);
                let slots = engine::signal::kept(&x.1, |o| cells.iter().any(|(k, _)| *k == *c + aboard(o)));
                let slots = engine::signal::mapped(&slots, |o| across(aboard(o)));
                self.chests.insert(key(*b), slots);
            }
            if let Some(n) = self.labels.aboard.remove(&(s.body, c.to_array())) {
                self.labels.cells.insert(key(*b), n);
            }
            if let Some(x) = s.furnaces.iter().find(|x| x.0 == *c) {
                self.furnaces.insert(key(*b), x.1.clone());
            }
            if let Some(x) = s.charge.iter().find(|x| x.0 == *c) {
                self.elec.stored.insert(key(*b), x.1);
            }
            if *c == s.helm {
                helm = *b;
            }
            if let Some(p) = SHIPS.of(m).filter(|p| p.fuel > 0.0) {
                let has = full.min(p.fuel);
                full -= has;
                if has > 0.0 {
                    self.tanks.insert(key(*b), has);
                }
            }
        }
        // (one that never left its pad has its first flight still to come)
        if s.flew || !s.launch.first {
            self.flown.insert(key(helm));
        }
        self.keeps_run(&s, helm);
        self.moor_airship(s.body, helm, &to);
        // (the cabin's air stays in it, for who breathes it in this tick too: `habitats` looks once a second)
        if let Some(unit) = cells.iter().zip(&to).find(|c| ship::is_air(c.0 .1)).map(|c| *c.1) {
            let room: HashSet<Block> = s.cabin.iter().filter_map(|c| step(&self.world, helm, across(*c - s.helm))).collect();
            self.world.rooms.extend(&room);
            self.rooms.insert(key(unit), room);
        }
        for (i, l) in riders {
            let d = l - (s.helm.as_dvec3() + 0.5);
            let mid = self.world.block_centre(helm);
            let q = rot * DQuat::from_rotation_z(quarter as f64 * std::f64::consts::FRAC_PI_2);
            let up = phys::up(&self.world, mid);
            let p = mid + q * d;
            let to = (0..40).map(|h| p + up * (h as f64 * 0.05)).find(|p| !phys::blocked(&self.world, *p)).unwrap_or(p);
            let c = &mut self.clients[i];
            (c.phys.pos, c.phys.vel) = (to, DVec3::ZERO);
            c.player.pos = to.to_array();
        }
        // who lay or sat in it is up, beside where that is now
        for (i, l) in lie {
            if let Some(b) = step(&self.world, helm, across(l - s.helm)) {
                self.stand_by(i, self.world.block_centre(b));
                // (a copilot keeps the seat, and stands up from it there)
                if ship::is_mate(self.world.block(b)) {
                    let (seat, c) = (phys::seat_at(&self.world, b), &mut self.clients[i]);
                    c.seat = Some((seat, c.phys.pos));
                    (c.phys.pos, c.player.pos) = (seat, seat.to_array());
                }
            }
        }
        // what lay loose in it lies in the same cell (by the grid: its columns are not a metre wide everywhere)
        let turn = rot * DQuat::from_rotation_z(quarter as f64 * std::f64::consts::FRAC_PI_2);
        let spots: HashMap<IVec3, DVec3> = self.stowed.iter().filter(|t| t.ship == s.body).map(|t| t.at.floor().as_ivec3()).filter_map(|c| Some((c, self.world.block_centre(step(&self.world, helm, across(c - s.helm))?)))).collect();
        let mid = self.world.block_centre(helm);
        self.unstow(s.body, DVec3::ZERO, |l| {
            let c = l.floor();
            spots.get(&c.as_ivec3()).map_or(mid, |m| *m + turn * (l - c - 0.5))
        });
        // the rovers lashed down in it stand where they stood
        let (mid, q) = (self.world.block_centre(helm), rot * DQuat::from_rotation_z(quarter as f64 * std::f64::consts::FRAC_PI_2));
        self.unload_rovers(s.body, |l| mid + q * (l - (s.helm.as_dvec3() + 0.5)), q);
        // who left the server aboard comes back to it here
        for (name, l) in &s.riders {
            if let Some(a) = self.absent.get_mut(name) {
                let mid = self.world.block_centre(helm);
                a.pos = (mid + rot * DQuat::from_rotation_z(quarter as f64 * std::f64::consts::FRAC_PI_2) * (*l - (s.helm.as_dvec3() + 0.5))).to_array();
            }
        }
        if let Some(i) = pilot {
            self.stand_by(i, self.world.block_centre(helm));
        }
        if let Some((o, back)) = outside {
            self.arrived(&mut s, helm.body as usize, Some((&o, back)), "");
        }
        true
    }

    /// Ship k's instruments to its pilot and copilots, four times a second; to who walks about in it on a trip where it goes and how long yet, once a second.
    fn tell_helm(&self, k: usize) {
        let s = &self.ships[k];
        if let (Some(c), Some(to), true) = (s.cross, s.cross.map(|c| s.to.unwrap_or(c.to)), self.tick.is_multiple_of(TICK_HZ as u64)) {
            let at = self.world.rigid.get(s.body).map_or(DVec3::ZERO, |b| self.world.to_inertial(b.pos));
            let far = |b: u16| self.world.pose(b as usize, self.world.time).centre.distance(at);
            let gone = (far(c.from) / (far(c.from) + far(c.to)).max(1.0)) as f32;
            let word = ToClient::Voyage { to, eta: self.left_s(s, &c) as f32, pace: s.trip.pace as f32, pods: s.trip.pods, way: [c.from, c.to], gone };
            // (those in a small ship that stands on it are on the same way)
            self.hands(k).into_iter().for_each(|i| self.clients[i].link.send(word.clone()));
        }
        // (a pilot who boosts watches a needle)
        if self.tick.is_multiple_of(if self.boosts(s).is_some_and(|b| b.on()) { 2 } else { TICK_HZ as u64 / 4 }) {
            self.show_helm(k);
        }
    }

    /// What ship k's pilot and copilots see of its instruments, sent now; not to who looks through a camera drone.
    pub(super) fn show_helm(&self, k: usize) {
        let s = &self.ships[k];
        let Some(b) = self.world.rigid.get(s.body) else { return };
        let pilot = s.pilot.and_then(|p| self.clients.iter().find(|c| c.player.id == p && c.drone.is_none()));
        let mut mates = self.mates(s, b);
        mates.retain(|m| self.clients[m.0].drone.is_none());
        if pilot.is_none() && mates.is_empty() {
            return;
        }
        let boost = self.boosts(s);
        // (aboard, up is the way its floor points: what its height changes by is another)
        let up = self.world.up_at(b.pos);
        let g = self.world.gravity(b.pos).length();
        let eta = s.cross.map_or(0.0, |c| self.left_s(s, &c) as f32);
        let bag = self.bags.get(&s.body).map(|a| {
            let rho = self.air_at(b.pos).map_or(0.0, |a| a.rho);
            (a.reading(s, rho, self.air_burns(self.world.nearest(b.pos)), self.free_fire(s)), a.rig.lifts(rho, a.rig.heats <= 0.0) / a.rig.kg.max(1.0))
        });
        let helm = Helm {
            body: s.body,
            mate: false,
            seat: (s.helm.as_dvec3() + DVec3::new(0.5, 0.5, 0.3)).to_array(),
            fuel: s.flight.fuel as f32,
            tank: s.craft.tank as f32,
            high: self.world.altitude(b.pos) as f32,
            climb: s.flight.v.dot(up) as f32,
            // (in a giant's air against that air: it carries everything along)
            speed: (s.flight.v - self.world.deep_at(b.pos).map_or(DVec3::ZERO, |h| h.vel * h.share)).length() as f32,
            lift: bag.map_or(s.craft.thrust / ((s.craft.dry + s.flight.fuel) * g.max(0.01)), |b| b.1).min(99.0) as f32,
            burn: (s.flight.burn * 100.0) as u8,
            to: s.to.or(s.cross.filter(|c| c.from != c.to).map(|c| c.to)),
            landing: s.landing,
            pad: s.launch.pad(),
            eta: s.auto.map_or(eta, |a| a.left as f32),
            leg: s.auto.map(|a| a.leg),
            mark: s.mark.or(s.to.filter(|_| s.auto.is_some_and(|a| a.leg == Leg::Round))).filter(|t| matches!(Goal::of(*t), Goal::Body(_))).and_then(|t| self.mark(s, b.pos, t as usize)),
            last: self.last(s, b.pos),
            dock: s.aboard.map_or(s.dock, |a| a.fuel),
            station: s.yard.map_or(self.port().is_some(), |y| self.yard_turn(y.at).is_some()).then(|| self.stored(s.yard, kind_of(&b.cells)) as f32),
            yard: s.yard.is_some(),
            orbit: s.craft.orbit,
            path: self.path(b.pos, s.flight.v).filter(|_| s.cross.is_none()),
            bag: bag.map(|b| b.0),
            trim: s.launch.stands().then(|| s.balance()),
            beside: s.beside(),
            steer: s.steer,
            way: self.way_of(b.pos, s.flight.v).as_vec3().to_array(),
            nose: s.nose.to_array(),
            boost,
        };
        if let Some(c) = pilot {
            c.link.send(ToClient::Helm(Some(helm)));
        }
        for (i, seat) in mates {
            self.clients[i].link.send(ToClient::Helm(Some(Helm { mate: true, seat, ..helm })));
        }
    }

    /// Whether what ship `s` at `p`, over the air, has left only just lands it on the body it is over: a pilot is told while that can still be done.
    pub(super) fn last(&self, s: &Ship, p: DVec3) -> bool {
        let near = self.world.near(p);
        let free = s.dock == Dock::Away && s.aboard.is_none() && s.cross.is_none() && s.auto.is_none() && !s.landing;
        if !free || s.craft.orbit || self.world.bodies[near].gas || self.world.altitude(p) < ship::LOW {
            return false;
        }
        // (what it goes and what its fall adds is braked by the air where there is enough of it)
        let (thick, (g, r)) = (self.thick(near), self.ball(near));
        let brakes = if thick { 0.0 } else { self.way_of(p, s.flight.v).length() + self.fall_cost(near, self.from_middle(near, p).length()) };
        let down = ship::sink(&s.craft, s.craft.dry + s.flight.fuel, (g, r), self.air_at(self.world.bodies[near].centre + DVec3::Z * r).map_or(0.0, |a| a.rho), ship::CLEAR);
        ship::reach(&s.craft, s.flight.fuel) < (brakes + down) * LAST
    }

    /// How fast the ground's turning carries a thing at `p` against the stars, m/s.
    pub(super) fn ship_frame(&self, p: DVec3) -> DVec3 {
        let f = self.world.frame_at(p);
        turning(&self.world, f).cross(p - self.world.nominal(f))
    }

    #[cfg(test)]
    pub(super) fn path_speed(&self, k: usize) -> DVec3 {
        self.world.rigid.get(self.ships[k].body).map_or(DVec3::ZERO, |b| self.way_of(b.pos, self.ships[k].flight.v))
    }

    /// The velocity a ship at `p` going at `v` is steered by: against the stars over `ship::LOW`, else over the ground.
    fn way_of(&self, p: DVec3, v: DVec3) -> DVec3 {
        let f = self.world.frame_at(p);
        if self.world.altitude(p) > ship::LOW { v + turning(&self.world, f).cross(p - self.world.nominal(f)) } else { v }
    }

    /// Where a ship at `p` going at `v` goes with its engines off; None under `ship::LOW`, or far from every body.
    pub(super) fn path(&self, p: DVec3, v: DVec3) -> Option<ship::Path> {
        let (w, f) = (&self.world, self.world.frame_at(p));
        let b = w.bodies.get(f)?;
        let x = p - b.centre;
        // (what the body's turning adds to its speed over the ground)
        (x.length() - b.radius > ship::LOW).then(|| ship::Path::of(w, f, x, v + turning(w, f).cross(x)))
    }

    /// The ships as saved and hashed.
    pub(super) fn ships_file(&self) -> ShipsFile {
        let block = |k: &PileKey| Block { body: k.0, face: k.1, pos: IVec3::new(k.2, k.3, k.4) };
        ShipsFile {
            flying: self.ships.iter().map(|s| ShipFile { body: s.body, flight: s.flight, helm: s.helm, nose: s.nose, flip: s.flip, chests: s.chests.clone(), furnaces: s.furnaces.clone(), charge: s.charge.clone(), riders: s.riders.clone(), to: s.to.filter(|_| !s.launch.stands()), landing: s.landing, cross: s.cross }).collect(),
            tanks: self.tanks.iter().map(|(k, v)| (block(k), *v)).collect(),
            flown: self.flown.iter().map(block).collect(),
        }
    }

    /// The landing places picked by the ships in flight, as saved: each ship's body's id, the body it lands on and the way there from its middle.
    pub(super) fn aims_file(&self) -> Vec<(u32, u16, DVec3)> {
        self.ships.iter().filter(|s| !s.launch.stands()).filter_map(|s| s.aim.map(|a| (s.body, a.0, a.1))).collect()
    }

    pub(super) fn load_aims(&mut self, f: &[(u32, u16, DVec3)]) {
        for (id, b, dir) in f {
            // (a damaged save's: no such place)
            // (one that has its length is kept to the bit: made one again its last digit may turn, and the loaded world would be another)
            let dir = if dir.is_normalized() { Some(*dir) } else { dir.try_normalize() }.filter(|_| (*b as usize) < self.world.bodies.len());
            if let Some(s) = self.ships.iter_mut().find(|s| s.body == *id) {
                s.aim = dir.map(|d| (*b, d));
            }
        }
    }

    /// The ships of a save put back: one whose body did not load is left out. Nobody is at a helm: it lands by itself, or flies on to where
    /// its autopilot was bound.
    pub(super) fn load_ships(&mut self, f: &ShipsFile) {
        self.tanks = f.tanks.iter().map(|(b, v)| (key(*b), *v)).collect();
        self.flown = f.flown.iter().map(|b| key(*b)).collect();
        for s in &f.flying {
            // (one over the air waits a while: who floated beside it may be on the way back)
            let low = self.world.rigid.get(s.body).is_some_and(|b| self.world.altitude(b.pos) < ship::LOW);
            let Some(b) = self.world.rigid.get_mut(s.body) else { continue };
            if self.ships.iter().any(|o| o.body == s.body) {
                continue;
            }
            b.shape();
            // (a cockpit's cell that is none, in a damaged save: the one there is, or the first cell)
            let helm = if ship::is_helm(b.cell(s.helm)) { s.helm } else { b.cells.iter().position(|m| ship::is_helm(*m)).map_or(IVec3::ZERO, |k| IVec3::new(k as i32 % b.dims.x, k as i32 / b.dims.x % b.dims.y, k as i32 / (b.dims.x * b.dims.y))) };
            let craft = Craft { area: ship::area(b), trim: Trim::of(b, s.flip), ..Craft::of(&b.cells) };
            let flight = Flight { fuel: s.flight.fuel.clamp(0.0, craft.tank), ..s.flight };
            let shell = ship::shell(b);
            let bow = bow(&shell, s.nose);
            self.ships.push(Ship { body: s.body, pilot: None, flight, craft, shell, bow, asked: 0, helm, nose: s.nose, flip: s.flip, chests: s.chests.clone(), furnaces: s.furnaces.clone(), charge: s.charge.clone(), riders: s.riders.clone(), to: s.to, landing: s.landing || s.to.is_none() && s.riders.is_empty() && low, cross: s.cross, ends: None, auto: None, mark: None, dock: Dock::Away, spot: None, aim: None, run: Default::default(), goes: None, stood: None, flew: true, still: 0.0, told: false, drawn: b.cells.iter().any(|m| ship::let_down(*m) != *m), held: false, beside: None, steer: None, idle: false, short: false, spin: DVec3::ZERO, left: 0.0, caught: false, sunk: false, doomed: false, cabin: HashSet::new(), airs: Some(Airs::Good), launch: Default::default(), hurts: Default::default(), yard: None, aboard: None, clamps: carried::clamps(b), works: Default::default(), trip: Default::default(), came: None });
            // (a deck from the start: who comes back in the first tick stands in it, not beside it)
            if !self.world.rigid.decks.contains(&s.body) {
                self.world.rigid.decks.push(s.body);
            }
        }
    }
}
