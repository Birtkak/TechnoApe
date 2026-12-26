//! The space elevator's tether ([draft], `data/elevator.toml`): which bodies can hold one, how long it is and what ribbon it takes, all from the
//! body's own size, pull and spin. A tether stands because the part past the balance height (where a day is as long as an orbit; for a
//! moon that keeps one face to its planet, where the planet's pull takes over) is flung outwards and holds up the part below. Its ribbon is
//! thickest there and tapers both ways, so every metre bears the same stress: the area is e^(energy / specific strength) of the foot's.
//! The real Earth's asks 48 MJ/kg of a ribbon, over ten times what steel bears; this Terra, 1500 times smaller with a day of half an
//! hour, asks some 66 kJ/kg, which steel wire holds twice over.
//! shortcut: the tether is a straight line out from its foot, though off the equator a real one hangs in a bow towards it.
use crate::same::Same;
use crate::blocks::BLOCKS;
use crate::items::ITEMS;
use crate::world::{Block, World, INERTIAL};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
use std::sync::LazyLock;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Reach {
    /// To just past the balance height: a pod let go lower down falls anywhere on its own body.
    Sync,
    /// On to where the tether moves faster than escape: a pod let go there leaves for another body.
    Escape,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStage {
    name: String,
    load: f64,
    reach: Reach,
    stacks: usize,
    every: f64,
    yard: i32,
    cranes: f64,
    watts: f64,
    parts: Vec<(String, u32)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    strength: f64,
    density: f64,
    safety: f64,
    spool: String,
    spool_kg: f64,
    latitude: f64,
    efficiency: f64,
    car_kg: f64,
    sync: f64,
    escape: f64,
    stage: Vec<RawStage>,
}

/// A stage of the elevator, its parts beside the ribbon by item.
#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    pub name: String,
    pub load: f64,
    pub reach: Reach,
    pub stacks: usize,
    pub every: f64,
    pub watts: f64,
    pub parts: Vec<(u16, u32)>,
    /// How long the ships are that its yard has room for, m.
    pub yard: i32,
    /// How many blocks a second its cranes put down of a ship on a plan (`server::cranes`).
    pub cranes: f64,
}

/// How wide and how high the ships are that a yard has room for, m.
pub const YARD_WIDE: i32 = 40;
pub const YARD_HIGH: i32 = 32;
/// The steel floor before the berth, blocks along, the yard's whole width (the berth's and a lit rail on both sides), and how far the porch is
/// from the elevator's ribbon, m.
pub const YARD_PORCH: i32 = 7;
pub const YARD_ACROSS: i32 = YARD_WIDE + 2;
pub const YARD_OFF: f64 = 12.0;
/// Its control desk's cell from the yard's corner, by which the corner is found.
pub const YARD_DESK: glam::IVec3 = glam::IVec3::new(2, YARD_ACROSS / 2 - 3, 1);

#[derive(Clone, Debug)]
pub struct Rules {
    /// What the ribbon may bear, J/kg (its strength over its density and the safety), and the item it comes as.
    pub bears: f64,
    pub spool: u16,
    pub spool_kg: f64,
    pub latitude: f64,
    pub efficiency: f64,
    pub car_kg: f64,
    pub sync: f64,
    pub escape: f64,
    pub stages: Vec<Stage>,
}

impl Rules {
    pub fn parse(text: &str) -> Result<Rules, String> {
        let r: Raw = toml::from_str(text).map_err(|e| e.to_string())?;
        let over = [r.strength, r.density, r.safety, r.spool_kg, r.latitude, r.efficiency, r.car_kg];
        if !over.iter().all(|x| x.is_finite() && *x > 0.0) || r.efficiency > 1.0 || r.latitude > 45.0 {
            return Err("every number is over 0, the efficiency at most 1, the latitude at most 45".into());
        }
        if !(1.0 < r.sync && 2f64.powf_same(1.0 / 3.0) < r.escape && r.sync < r.escape && r.escape < 3.0) {
            return Err("sync is over 1, escape over 1.26 (where a thing let go escapes) and under 3".into());
        }
        let item = |n: &str| ITEMS.named(n).ok_or(format!("no item '{n}'"));
        let mut stages: Vec<Stage> = Vec::new();
        for s in r.stage {
            let who = |e: &str| format!("stage '{}': {e}", s.name);
            let ok = [s.load, s.every, s.watts].iter().all(|x| x.is_finite() && *x > 0.0) && (8..=200).contains(&s.yard) && (0.1..=100.0).contains(&s.cranes) && (1..=crate::items::CHEST_SLOTS).contains(&s.stacks);
            if !ok || s.parts.iter().any(|p| p.1 == 0) {
                return Err(who("its load, seconds, watts, stacks and parts are over 0, a pod of a chest's slots at most"));
            }
            if stages.last().is_some_and(|l| l.load >= s.load || l.reach == Reach::Escape && s.reach == Reach::Sync) {
                return Err(who("it carries more than the one before and reaches as far"));
            }
            let parts = s.parts.iter().map(|(n, k)| Ok((item(n)?, *k))).collect::<Result<Vec<_>, String>>().map_err(|e| who(&e))?;
            stages.push(Stage { name: s.name, load: s.load, reach: s.reach, stacks: s.stacks, every: s.every, watts: s.watts, parts, yard: s.yard, cranes: s.cranes });
        }
        if stages.is_empty() {
            return Err("no stage".into());
        }
        Ok(Rules { bears: r.strength / r.density / r.safety, spool: item(&r.spool)?, spool_kg: r.spool_kg, latitude: r.latitude, efficiency: r.efficiency, car_kg: r.car_kg, sync: r.sync, escape: r.escape, stages })
    }

    /// Everything stage `k` (from 0) takes on a body whose tether is `t`: the spools first, then its parts.
    pub fn bill(&self, t: &Tether, k: usize) -> Vec<(u16, u32)> {
        let Some(s) = self.stages.get(k) else { return Vec::new() };
        let kg = |s: &Stage| t.ribbon(self, s.load, s.reach);
        let had = if k > 0 { kg(&self.stages[k - 1]) } else { 0.0 };
        let spools = ((kg(s) - had) / self.spool_kg).ceil().max(1.0) as u32;
        std::iter::once((self.spool, spools)).chain(s.parts.iter().copied()).collect()
    }

    /// The electricity that lifts `kg` of cargo in a climber to the balance height, J.
    pub fn lift_j(&self, t: &Tether, kg: f64) -> f64 {
        (kg + self.car_kg) * t.climb / self.efficiency
    }
}

pub static RULES: LazyLock<Rules> = LazyLock::new(|| Rules::parse(include_str!("../../../data/elevator.toml")).unwrap_or_else(|e| panic!("data/elevator.toml: {e}")));

/// What a tether on a body would be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tether {
    /// The body's radius and the balance height's distance from its centre, m.
    pub radius: f64,
    pub balance: f64,
    /// The work of climbing from the ground to the balance height, J/kg.
    pub climb: f64,
    /// Its pull at the ground less its spin's push, m/s2.
    pub g: f64,
    gm: f64,
    /// The outward pull a metre from the centre, 1/s2: the spin's, or on a moon its spin's and its planet's tide.
    out: f64,
}

/// Steps the ribbon's profile is summed in.
const STEPS: usize = 400;

impl Tether {
    /// Body `i`'s, or why it can hold none.
    pub fn of(w: &World, i: usize) -> Result<Tether, String> {
        let Some(b) = w.bodies.get(i) else { return Err("no body here".into()) };
        if b.gas {
            return Err(format!("{} has no ground to tie a tether to", b.name));
        }
        let gm = b.interior.surface_g * b.radius * b.radius;
        let out = if b.parent == INERTIAL {
            // (its spin against the stars)
            let spin = if i == 0 { TAU * (1.0 / crate::sky::DAY + 1.0 / w.sky.year) } else if b.day > 0.0 { TAU / b.day } else { 0.0 };
            spin * spin
        } else if b.day != 0.0 {
            // (a moon that turns by itself; over one that tumbles nothing hangs still)
            if b.tumble.is_some() {
                return Err(format!("{} tumbles: no tether would hang still over it", b.name));
            }
            (TAU / b.day).powi_same(2)
        } else {
            // (locked to its planet: the planet's pull less the fall round it, 3 GM / D3 a metre)
            let p = &w.bodies[b.parent];
            3.0 * p.interior.surface_g * p.radius * p.radius / b.orbit.powi_same(3)
        };
        let balance = if out > 0.0 { (gm / out).cbrt_same() } else { f64::INFINITY };
        if balance <= b.radius * 1.05 {
            return Err(format!("{} spins too fast to stand on", b.name));
        }
        // (the far end must still be the body's own: past its sphere another's pull has it)
        if balance * RULES.escape > 1.5 * w.soi(i) {
            return Err(format!("{} turns too slowly: a tether would have to reach past its own pull", b.name));
        }
        let mut t = Tether { radius: b.radius, balance, climb: 0.0, g: 0.0, gm, out };
        (t.climb, t.g) = (t.energy(balance), gm / (b.radius * b.radius) - out * b.radius);
        // (e^4: a ribbon fifty times thicker at the top than at its foot)
        if t.climb > 4.0 * RULES.bears {
            return Err(format!("{} pulls too hard: no ribbon known could hold its own weight", b.name));
        }
        Ok(t)
    }

    /// The work from the ground to `r` from the centre, J/kg.
    fn energy(&self, r: f64) -> f64 {
        self.gm * (1.0 / self.radius - 1.0 / r) - self.out * 0.5 * (r * r - self.radius * self.radius)
    }

    /// How far its end is from the ground at reach `r`, m.
    pub fn length(&self, rules: &Rules, r: Reach) -> f64 {
        self.balance * if r == Reach::Escape { rules.escape } else { rules.sync } - self.radius
    }

    /// The kg of ribbon that carries `load` kg at its foot out to reach `r`: every metre as thick as its stress asks.
    pub fn ribbon(&self, rules: &Rules, load: f64, r: Reach) -> f64 {
        let h = self.length(rules, r) / STEPS as f64;
        let foot = load * self.g / rules.bears;
        (0..STEPS).map(|k| (self.energy(self.radius + (k as f64 + 0.5) * h) / rules.bears).exp_same() * h).sum::<f64>() * foot
    }
}

/// The way out of body `i` its tether's foot should stand nearest to: any on its equator (None) for one that spins, a moon with a day of its own too, the middle of the
/// face a moon keeps to its planet.
pub fn foot(w: &World, i: usize) -> Option<DVec3> {
    // (a moon's pose has its -x to its parent, `Sky::circle`)
    w.bodies.get(i).filter(|b| b.parent != INERTIAL && b.day == 0.0).map(|_| DVec3::NEG_X)
}

/// How far from where a tether may stand the way `up` is on body `i`, degrees from the equator or a moon's middle, and the way along the
/// ground to walk there (a unit vector, zero at it).
pub fn off(w: &World, i: usize, up: DVec3) -> (f64, DVec3) {
    let to = match foot(w, i) {
        Some(m) => m,
        None => DVec3::new(up.x, up.y, 0.0).normalize_or(DVec3::X),
    };
    let way = (to - up * to.dot(up)).normalize_or_zero();
    (up.dot(to).clamp(-1.0, 1.0).acos_same().to_degrees(), way)
}

/// The tether an anchor whose interface is at `b` would hold, or why none can hang there: the server's rule, and what a client says
/// of an interface before anything is built round it.
pub fn stands(w: &World, b: Block) -> Result<Tether, String> {
    let i = b.body as usize;
    let t = Tether::of(w, i)?;
    let up = (w.block_centre(b) - w.bodies[i].centre).normalize();
    let (deg, way) = off(w, i, up);
    if deg <= RULES.latitude {
        return Ok(t);
    }
    // (which way that is by the sky: +z is north, east the way it turns)
    let north = (DVec3::Z - up * up.z).normalize_or_zero();
    let east = north.cross(up);
    let (n, e) = (way.dot(north), way.dot(east));
    let to = if n.abs() >= e.abs() { if n > 0.0 { "north" } else { "south" } } else if e > 0.0 { "east" } else { "west" };
    let far = (deg - RULES.latitude).to_radians() * t.radius;
    let what = if foot(w, i).is_some() { "the middle of the side facing its planet" } else { "the equator" };
    Err(format!("a tether hangs over {what}: build at least {:.0} m further {to}", far.ceil()))
}

/// A climber's speed on the ribbon, and the cabin's at its fastest, m/s.
pub const CLIMBS: f64 = 150.0;

/// A tether that hangs, as a client draws it: its anchor's cell, the stages up, and its cabin when that is under
/// way (what else climbs it: `pods::Away`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Hung {
    pub at: Block,
    pub stage: u8,
    pub cabin: Option<Cabin>,
}

/// A cabin under way: who rides it, where they got in (its floor there), how high over that it is, m, and its speed, m/s, down below 0.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Cabin {
    pub rider: u32,
    pub from: [f64; 3],
    pub up: f64,
    pub speed: f64,
}

impl Hung {
    /// Whether a client can draw it.
    pub fn fits(&self) -> bool {
        (1..=RULES.stages.len()).contains(&(self.stage as usize)) && self.cabin.is_none_or(|c| c.from.iter().chain([&c.up, &c.speed]).all(|x| x.is_finite()))
    }
}

/// Where the tower stands on the anchor whose heart is at `b`, in the body's frame: the middle of its roof, the way out of the body and a
/// side of the anchor.
pub fn roof(w: &World, b: Block) -> (DVec3, DVec3, DVec3) {
    let mid = crate::multiblocks::middle(w, b).unwrap_or(b);
    let at = w.block_centre(mid);
    let up = (at - w.bodies[b.body as usize].centre).normalize_or(DVec3::Z);
    let side = w.block_centre(Block { pos: mid.pos + glam::IVec3::X, ..mid }) - at;
    (at + up * 1.5, up, side.reject_from(up).normalize_or(up.any_orthonormal_vector()))
}

/// Where a yard is, in its body's frame: the middle of its porch's edge, the way along its berth and the way out of the body.
#[derive(Clone, Copy, Debug)]
pub struct Yard {
    pub middle: DVec3,
    pub along: DVec3,
    pub up: DVec3,
}

/// The yard of the elevator whose anchor's heart is at `b`, at the balance height `balance` from the body's middle.
pub fn yard(w: &World, b: Block, balance: f64) -> Yard {
    let (foot, up, _) = roof(w, b);
    let along = DVec3::Z.cross(up).try_normalize().unwrap_or(DVec3::X);
    Yard { middle: foot + up * (balance - foot.distance(w.bodies[b.body as usize].centre)) + along * YARD_OFF, along, up }
}

/// The least a tower is drawn wide, as a share of how far off it is: about a pixel, so it does not break up into dots.
const SEEN: f64 = 0.0015;

/// A tower `long` m from its foot up, cut for drawing to an eye `high` m over the foot's ground and `side` m beside it: pieces from height to
/// height and how wide each is drawn, m, short ones near the eye and each further one twice as long.
pub fn pieces(long: f64, wide: f64, high: f64, side: f64) -> Vec<(f64, f64, f64)> {
    let mut cuts = vec![0.0, long];
    let mut step = 16.0;
    while step < long + high.abs() {
        cuts.extend([high - step, high + step].into_iter().filter(|h| *h > 0.0 && *h < long));
        step *= 2.0;
    }
    cuts.sort_by(f64::total_cmp);
    cuts.windows(2).map(|w| (w[0], w[1], wide.max(SEEN * side.hypot_same((w[0] + w[1]) * 0.5 - high)))).collect()
}

/// Whether `m` is a formed elevator's heart.
pub fn is_elevator(m: u16) -> bool {
    static ID: LazyLock<u16> = LazyLock::new(|| BLOCKS.id("space elevator"));
    BLOCKS.get(m).is_some_and(|d| d.upright() == *ID)
}

/// Whether `m` is a pod pad.
pub fn is_pad(m: u16) -> bool {
    static ID: LazyLock<u16> = LazyLock::new(|| BLOCKS.id("pod pad"));
    m == *ID
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        World::new(6144, 1664, 1)
    }

    /// Terra's balance height is where a circle round it takes a day; the tether's length, work and ribbon are of the sizes the plan names.
    #[test]
    fn terras_tether_stands_and_steel_holds_it() {
        let w = world();
        let t = Tether::of(&w, 0).unwrap();
        let spin = TAU * (1.0 / crate::sky::DAY + 1.0 / w.sky.year);
        let v = spin * t.balance;
        assert!((v * v / t.balance - t.gm / (t.balance * t.balance)).abs() < 1e-9, "its spin's push is its pull there");
        let bills: Vec<Vec<(u16, u32)>> = (0..RULES.stages.len()).map(|k| RULES.bill(&t, k)).collect();
        println!("Terra: balance {:.0} m from the centre, climb {:.0} J/kg of {:.0} borne, long {:.0} m, spools {:?}", t.balance, t.climb, RULES.bears, t.length(&RULES, Reach::Escape), bills.iter().map(|b| b[0].1).collect::<Vec<_>>());
        assert!((20_000.0..40_000.0).contains(&t.balance));
        assert!((50_000.0..80_000.0).contains(&t.climb) && t.climb < RULES.bears, "steel holds it");
        // (the work by the sum of the pull on the way)
        let n = 20_000;
        let h = (t.balance - t.radius) / n as f64;
        let sum: f64 = (0..n).map(|k| t.radius + (k as f64 + 0.5) * h).map(|r| (t.gm / (r * r) - t.out * r) * h).sum();
        assert!((sum - t.climb).abs() < 1.0, "{sum} {}", t.climb);
        let all: u32 = bills.iter().map(|b| b[0].1).sum();
        assert!((2000..12_000).contains(&all), "{all} spools in all");
    }

    /// On a new world's Terra, twice as wide as the one it was planned on, all five stages take the 43,000 steel ingots of the plan (it had
    /// become 99,000; the developer, 2026-12-25).
    #[test]
    fn the_whole_ribbon_takes_the_steel_of_the_plan() {
        let w = World::new(12_288, 3328, 1);
        let t = Tether::of(&w, 0).unwrap();
        let spools: Vec<u32> = (0..RULES.stages.len()).map(|k| RULES.bill(&t, k)[0].1).collect();
        let steel = crate::recipes::RECIPES.works.iter().find(|k| k.out.0 == RULES.spool).unwrap().input.1 as u32;
        let all = spools.iter().sum::<u32>() * steel;
        println!("a new world's Terra: {spools:?} spools, {all} steel ingots");
        assert!((42_000..44_000).contains(&all), "{all} ingots: {spools:?}");
    }

    /// Luna can hold one over the middle of her near side, on far less ribbon a kg carried; no body that hardly turns can.
    #[test]
    fn a_moon_holds_one_to_its_planet_and_a_still_body_none() {
        let mut w = world();
        let (terra, luna) = (Tether::of(&w, 0).unwrap(), Tether::of(&w, 1).unwrap());
        println!("Luna: balance {:.0} m, climb {:.0} J/kg, spools {}", luna.balance, luna.climb, RULES.bill(&luna, 0)[0].1);
        assert!(luna.balance > terra.balance && luna.climb < terra.climb / 5.0);
        assert!(RULES.bill(&luna, 0)[0].1 < RULES.bill(&terra, 0)[0].1);
        assert!(off(&w, 1, DVec3::NEG_X).0 < 1e-6 && off(&w, 1, DVec3::Y).0 > 89.0);
        for b in 2..w.bodies.len() {
            println!("{}: {:?}", w.bodies[b].name, Tether::of(&w, b).map(|t| (t.balance, t.climb)));
        }
        let mars = w.bodies.iter().position(|b| b.name == "Mars").unwrap();
        assert!(Tether::of(&w, mars).is_ok());
        let bodies = std::sync::Arc::make_mut(&mut w.bodies);
        std::sync::Arc::get_mut(&mut bodies[mars]).expect("one owner").day *= 200.0;
        assert!(Tether::of(&w, mars).unwrap_err().contains("too slowly"));
        assert!(Tether::of(&w, w.bodies.iter().position(|b| b.gas).unwrap()).is_err());
    }

    /// The equator is where a tether of a spinning body stands, and `off` says how far and which way it is.
    #[test]
    fn off_points_to_the_equator() {
        let w = world();
        let up = DVec3::new(0.0, 30f64.to_radians().cos(), 30f64.to_radians().sin());
        let (deg, way) = off(&w, 0, up);
        assert!((deg - 30.0).abs() < 1e-9 && way.z < 0.0 && way.dot(up).abs() < 1e-9);
    }

    /// The pieces drawn are the whole ribbon end to end, short by the eye, and none thinner than an eye sees.
    #[test]
    fn a_ribbon_is_drawn_whole_from_anywhere() {
        for (high, side) in [(2.0, 5.0), (12_000.0, 3.0), (90_000.0, 40_000.0), (-50.0, 900.0)] {
            let v = pieces(37_000.0, 1.0, high, side);
            assert!(v.len() < 40 && v[0].0 == 0.0 && v.last().unwrap().1 == 37_000.0);
            assert!(v.windows(2).all(|w| w[0].1 == w[1].0 && w[0].0 < w[0].1));
            assert!(v.iter().all(|p| p.2 >= 1.0 && p.2 >= 0.001 * side));
        }
        assert!(pieces(37_000.0, 1.0, 100.0, 5.0).iter().any(|p| p.0 <= 100.0 && p.1 >= 100.0 && p.1 - p.0 <= 32.0 && p.2 == 1.0));
    }

    #[test]
    fn a_wrong_file_says_why() {
        let text = include_str!("../../../data/elevator.toml");
        assert!(Rules::parse(&text.replace("tether spool", "tether spol")).unwrap_err().contains("spol"));
        assert!(Rules::parse(&text.replace("load = 600.0", "load = 100.0")).unwrap_err().contains("long ribbon"));
        assert!(Rules::parse(&text.replace("escape = 1.35", "escape = 1.2")).is_err());
    }
}
