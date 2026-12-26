//! The rocks between the worlds ([draft] the belts, `data/belts.toml`): the asteroid belt, Jupiter's two swarms, the Kuiper
//! belt and the strays. Each has a place, a size, a shape and a turn of its own from the world's seed and its number
//! (`Id`), so every player sees the same one there and one can later be landed on or mined; nothing is kept or sent. Ships strike them (`rocks`).
//!
//! They stand in classes, each four times as large and as far apart as the one before. Up to a belt's `largest` they are
//! what is really there, seen while a ship is slow. A crossing goes at up to some thousands of km/s, where a rock of a real
//! size is gone within one picture: there the classes above it show in their place, as many times larger and farther apart as the
//! ship is fast, so they pass as slowly as rocks beside a slow ship. In the empty space between the worlds nothing tells the two apart.
use crate::same::{turn, turn_z, Same};
use crate::world::{World, INERTIAL};
use glam::{DQuat, DVec3, I64Vec3};
use serde::Deserialize;
use std::f64::consts::TAU;
use std::sync::LazyLock;

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Kind {
    pub share: f64,
    pub colour: [f32; 3],
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub name: String,
    pub around: String,
    pub inner: f64,
    pub outer: f64,
    pub lead: f64,
    pub arc: f64,
    pub lean: f64,
    pub share: f64,
    pub largest: u8,
    pub kind: Vec<Kind>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    belt: Vec<Row>,
}

pub fn parse(text: &str) -> Result<Vec<Row>, String> {
    let f: File = toml::from_str(text).map_err(|e| format!("data/belts.toml: {e}"))?;
    for r in &f.belt {
        let bad = |why: &str| Err(format!("data/belts.toml: '{}': {why}", r.name));
        if ![r.inner, r.outer, r.lead, r.arc, r.lean, r.share].iter().all(|x| x.is_finite()) || !(0.0 < r.inner && r.inner < r.outer) {
            return bad("numbers, and an inner edge over 0 and under the outer one");
        }
        if !(0.0..=180.0).contains(&r.arc) || r.arc == 0.0 || !(1.0..=60.0).contains(&r.lean) || !(0.0..=1.0).contains(&r.share) || r.largest >= CLASSES {
            return bad("an arc up to 180, a lean of 1 to 60, a share of 0 to 1, and a largest class there is");
        }
        if !crate::bodies::BODIES.iter().any(|b| b.name == r.around && b.parent.is_none()) {
            return bad("around a body that circles the sun");
        }
        if r.kind.is_empty() || (r.kind.iter().map(|k| k.share).sum::<f64>() - 1.0).abs() > 1e-6 {
            return bad("kinds whose shares make 1");
        }
    }
    Ok(f.belt)
}

pub static BELTS: LazyLock<Vec<Row>> = LazyLock::new(|| parse(include_str!("../../../data/belts.toml")).unwrap_or_else(|e| panic!("{e}")));

/// The room of one rock of class 0, m a side, and its radius from the least to the most: each class four times the last.
const ROOM: f64 = 240.0;
const LEAST: f64 = 7.0;
const MOST: f64 = 24.0;
/// The classes there are: the last passes well at 15,000 km/s, over any crossing's speed.
pub const CLASSES: u8 = 11;
/// How many rooms off a class is seen, and from where on it grows smaller with distance, so none springs up.
const REACH: f64 = 9.0;
const WHOLE: f64 = 5.0;
/// The shapes there are to draw.
pub const SHAPES: u8 = 6;
/// A ship's room round every world: no rock nearer to its ground than this, m.
const ROUND: f64 = 4000.0;

/// Which rock it is: the belt (a row of `BELTS`), its class and its room. For good, in one world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Id {
    pub belt: u8,
    pub class: u8,
    pub room: I64Vec3,
}

/// A rock as it is, in its belt's own frame (`Frame`), which goes round the sun with the belt's body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rock {
    pub id: Id,
    pub at: DVec3,
    pub radius: f64,
    pub shape: u8,
    pub colour: [f32; 3],
    /// How it lay at world time 0, about what it turns, and how fast, radians a second.
    pub(crate) lay: DQuat,
    pub(crate) axis: DVec3,
    pub(crate) spin: f64,
}

impl Rock {
    /// How it lies at world time `t`, in its belt's frame.
    pub fn turn(&self, t: f64) -> DQuat {
        turn(self.axis, (self.spin * t).rem_euclid(TAU)) * self.lay
    }
}

/// A belt's own frame: x from the sun to the body it goes round with, z out of the planets' plane.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub rot: DQuat,
    sun: DVec3,
}

impl Frame {
    pub fn of(world: &World, belt: usize, t: f64) -> Option<Frame> {
        let row = &BELTS[belt];
        let b = world.rows.iter().take(world.bodies.len()).position(|r| r.name == row.around)?;
        let sun = world.sky.sun(t);
        let out = world.pose(b, t).centre - sun;
        Some(Frame { rot: turn_z(out.y.atan2_same(out.x)), sun })
    }
    pub fn from_inertial(&self, x: DVec3) -> DVec3 {
        self.rot.inverse() * (x - self.sun)
    }
    pub fn to_inertial(&self, p: DVec3) -> DVec3 {
        self.rot * p + self.sun
    }
}

pub(crate) fn mix(mut h: u64) -> u64 {
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

/// A rock's numbers from its own, 0 to 1 each, one after the other.
pub(crate) struct Dice(pub(crate) u64);
impl Dice {
    pub(crate) fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        (mix(self.0) >> 11) as f64 / (1u64 << 53) as f64
    }
    pub(crate) fn way(&mut self) -> DVec3 {
        DVec3::new(self.next() - 0.5, self.next() - 0.5, self.next() - 0.5).normalize_or(DVec3::Z)
    }
}

pub(crate) fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

pub(crate) fn room_of(class: u8) -> f64 {
    ROOM * (1u64 << (2 * class)) as f64
}

impl Row {
    /// How full it is at `p` of its frame, `home` the home's distance from the sun: whole inside, thin towards its edges, 0 outside.
    pub fn full(&self, p: DVec3, home: f64) -> f64 {
        let flat = p.x.hypot_same(p.y);
        let r = flat / home;
        if r <= self.inner || r >= self.outer {
            return 0.0;
        }
        let edge = (self.outer - self.inner) * 0.12;
        let up = (p.z.abs() / flat).atan_same().to_degrees();
        let off = ((p.y.atan2_same(p.x).to_degrees() - self.lead + 180.0).rem_euclid(360.0) - 180.0).abs();
        let round = if self.arc >= 180.0 { 1.0 } else { 1.0 - smooth(self.arc * 0.6, self.arc, off) };
        self.share * smooth(self.inner, self.inner + edge, r) * (1.0 - smooth(self.outer - edge, self.outer, r)) * (1.0 - smooth(self.lean * 0.6, self.lean, up)) * round
    }
}

/// The rock `id` of the world of `seed`, if its room has one.
pub fn rock(seed: u64, home: f64, id: Id) -> Option<Rock> {
    let row = &BELTS[id.belt as usize];
    let mut h = mix(seed ^ 0x0be1_70be_1700_0001);
    for k in [id.belt as i64 + 1 + ((id.class as i64) << 8), id.room.x, id.room.y, id.room.z] {
        h = mix(h.wrapping_add(k as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (h >> 17));
    }
    let mut dice = Dice(h);
    let there = dice.next();
    if there >= row.share {
        return None;
    }
    let side = room_of(id.class);
    // (off its room's walls, so no two of a class touch)
    let at = (id.room.as_dvec3() + DVec3::new(dice.next(), dice.next(), dice.next()) * 0.8 + 0.1) * side;
    if there >= row.full(at, home) {
        return None;
    }
    // (many small ones for one large)
    let radius = (LEAST + (MOST - LEAST) * dice.next().powi_same(2)) * side / ROOM;
    let mut k = dice.next();
    let kind = row.kind.iter().find(|x| { k -= x.share; k < 0.0 }).unwrap_or(&row.kind[0]);
    let shade = 0.8 + 0.4 * dice.next() as f32;
    Some(Rock {
        id,
        at,
        radius,
        shape: ((dice.next() * SHAPES as f64) as u8).min(SHAPES - 1),
        colour: kind.colour.map(|c| c * shade),
        lay: DQuat::from_rotation_arc(DVec3::Z, dice.way()),
        axis: dice.way(),
        // (the large ones that are really there slower, or their skin would go by at a crash's speed)
        spin: (0.02 + 0.10 * dice.next()) / if id.class <= row.largest { (1u64 << (2 * id.class)) as f64 } else { 1.0 },
    })
}

/// How much of its size a rock of `class` shows at, seen by one who goes at `speed` m/s, 0 to 1: those really there while they
/// pass slowly enough to be seen, a class over `largest` only at the speeds where it passes as they do beside a slow ship.
pub(crate) fn shows(class: u8, largest: u8, speed: f64) -> f64 {
    // (in classes: 0 where a rock of twice the least radius goes by its own radius five times a second)
    let q = (speed.max(1e-3) / (5.0 * 2.0 * LEAST)).log2_same() / 2.0 - class as f64;
    let slow = 1.0 - smooth(0.8, 1.8, q);
    if class <= largest { slow } else { slow * smooth(-1.0, -0.3, q) }
}

/// A rock as one sees it: where it is from the eye, against the stars, how it lies, and the radius it is drawn with.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub rock: Rock,
    pub from_eye: DVec3,
    pub turn: DQuat,
    pub radius: f64,
}

/// How the one who looks goes: so fast beside the rocks of whatever belt, m/s, or against the stars, m/s: each belt goes round the sun at
/// a rate of its own, so beside Pluto one hovers among its rocks and goes past Ceres's by kilometres a second.
#[derive(Clone, Copy, Debug)]
pub enum Going {
    Beside(f64),
    Against(DVec3),
}

impl Going {
    /// How fast beside belt `k`'s rocks at `eye`, m/s.
    fn past(self, world: &World, k: usize, eye: DVec3) -> f64 {
        match self {
            Going::Beside(v) => v,
            Going::Against(v) => {
                let h = 0.5;
                let (Some(now), Some(a), Some(b)) = (Frame::of(world, k, world.time), Frame::of(world, k, world.time - h), Frame::of(world, k, world.time + h)) else { return 0.0 };
                let p = now.from_inertial(eye);
                v.distance((b.to_inertial(p) - a.to_inertial(p)) / (2.0 * h))
            }
        }
    }
}

/// The worlds about `eye` (against the stars) now, where each is from it and how far its room goes, its moons' with it: that is free of rocks, for they go
/// round in it, and the ships with them.
pub(crate) fn clear(world: &World, eye: DVec3) -> Vec<(DVec3, f64)> {
    let widest = room_of(CLASSES - 1) * REACH;
    (0..world.bodies.len())
        .filter(|&i| world.bodies[i].parent == INERTIAL)
        .map(|i| {
            let moons = world.bodies.iter().filter(|m| m.parent == i).map(|m| m.orbit + m.radius).fold(world.bodies[i].radius, f64::max);
            (world.pose(i, world.time).centre - eye, moons + ROUND)
        })
        .filter(|(c, r)| c.length() < r * 1.5 + widest)
        .collect()
}

/// The rocks round `eye` (against the stars) now, for one who goes as `going` says, into `out`; with `look` (a way and the
/// cosine of how far to its sides is seen) at least all of those in that view.
pub fn near(world: &World, eye: DVec3, going: Going, look: Option<(DVec3, f64)>, out: &mut Vec<Seen>) {
    let (t, home, seed) = (world.time, world.sky.sun_dist, world.seed());
    let clear = clear(world, eye);
    for (k, row) in BELTS.iter().enumerate() {
        let Some(f) = Frame::of(world, k, t) else { continue };
        let me = f.from_inertial(eye);
        let speed = going.past(world, k, eye);
        let look = look.map(|(d, c)| (f.rot.inverse() * d, c));
        for class in 0..CLASSES {
            let shown = shows(class, row.largest, speed);
            let side = room_of(class);
            // (none in reach: the eye is that far inside the sun's side of it, or outside it)
            let (r, reach) = (me.x.hypot_same(me.y), side * REACH);
            // (nor where all of it is some world's own room, as on Terra's ground)
            if shown < 0.02 || clear.iter().any(|(c, r)| c.length() + reach < *r) || r + reach < row.inner * home || r - reach > row.outer * home {
                continue;
            }
            let mid = (me / side).floor().as_i64vec3();
            let n = REACH as i64;
            let from = me / side - mid.as_dvec3() - 0.5;
            for z in -n..=n {
                for y in -n..=n {
                    for x in -n..=n {
                        // (half a room's diagonal is 0.87 of its side; and a rock may stand out of its room)
                        let to = DVec3::new(x as f64, y as f64, z as f64) - from;
                        let far = to.length();
                        if far > REACH + 0.87 || look.is_some_and(|(d, c)| to.dot(d) < far * c - 1.5) {
                            continue;
                        }
                        let Some(rock) = rock(seed, home, Id { belt: k as u8, class, room: mid + I64Vec3::new(x, y, z) }) else { continue };
                        let off = rock.at - me;
                        let far = off.length() / side;
                        if far >= REACH {
                            continue;
                        }
                        let from_eye = f.rot * off;
                        let free = clear.iter().map(|(c, r)| smooth(*r, r * 1.5, from_eye.distance(*c) - rock.radius)).fold(1.0, f64::min);
                        let radius = rock.radius * shown * free * (1.0 - smooth(WHOLE, REACH, far));
                        if radius > 0.0 {
                            out.push(Seen { rock, from_eye, turn: f.rot * rock.turn(t), radius });
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn world() -> World {
        let mut w = World::with_grid(1536, crate::bodies::moon_columns(1536), 1, None, None, 0.0, crate::world::GENERATION);
        w.time = 5000.0;
        w
    }
    fn seen(w: &World, eye: DVec3, speed: f64) -> Vec<Seen> {
        let mut out = Vec::new();
        near(w, eye, Going::Beside(speed), None, &mut out);
        out
    }
    /// A place `r` home distances out in belt `k`, `deg` along from its body.
    pub(crate) fn place(w: &World, k: usize, r: f64, deg: f64) -> DVec3 {
        let f = Frame::of(w, k, w.time).unwrap();
        f.to_inertial(turn_z(deg.to_radians()) * DVec3::X * r * w.sky.sun_dist)
    }

    /// Every belt is thick with rocks in its middle and has none past its edges, over it or, for a swarm, away from its place.
    #[test]
    fn the_belts_are_where_the_real_ones_are() {
        let w = world();
        for (k, row) in BELTS.iter().enumerate() {
            let mid = (row.inner + row.outer) / 2.0;
            let of = |eye: DVec3| seen(&w, eye, 0.0).iter().filter(|s| s.rock.id.belt == k as u8).count();
            // (half a turn further than its body for the ones all round: no world is near there)
            let at = row.lead + if row.arc < 180.0 { 0.0 } else { 77.0 };
            assert!(of(place(&w, k, mid, at)) > 60, "{}: {}", row.name, of(place(&w, k, mid, at)));
            assert_eq!(of(place(&w, k, row.outer * 1.02, at)), 0, "{}", row.name);
            assert_eq!(of(place(&w, k, row.inner * 0.98, at)), 0, "{}", row.name);
            assert_eq!(of(place(&w, k, mid, at) + DVec3::Z * w.sky.sun_dist * mid), 0, "{}", row.name);
            if row.arc < 180.0 {
                assert_eq!(of(place(&w, k, mid, row.lead + row.arc + 1.0)), 0, "{}", row.name);
            }
        }
        // from the sun outwards, nowhere between Mercury's way and the Kuiper belt's edge is wholly empty
        for r in 1..98 {
            let r = r as f64 / 2.0;
            assert!((0..BELTS.len()).any(|k| BELTS[k].full(turn_z(60f64.to_radians()) * DVec3::X * r, 1.0) > 0.0) || [2.0, 31.0].contains(&r) || r < 0.5, "{r}");
        }
    }

    /// A rock is the same one for everybody: from another place, at another speed, and an hour later beside the same world. Another
    /// seed has others.
    #[test]
    fn a_rock_keeps_its_place_and_size() {
        let mut w = world();
        let eye = place(&w, 0, 2.7, 40.0);
        let a = seen(&w, eye, 0.0);
        let b = seen(&w, eye + DVec3::new(500.0, -300.0, 200.0), 300.0);
        let of = |l: &[Seen], id: Id| l.iter().find(|s| s.rock.id == id).copied();
        let both: Vec<(Seen, Seen)> = a.iter().filter_map(|s| Some((*s, of(&b, s.rock.id)?))).collect();
        assert!(both.len() > 100);
        for (x, y) in &both {
            assert_eq!((x.rock.at, x.rock.radius, x.rock.shape), (y.rock.at, y.rock.radius, y.rock.shape));
            assert!((x.from_eye - DVec3::new(500.0, -300.0, 200.0)).distance(y.from_eye) < 1e-3);
        }
        let of_far = Frame::of(&w, 0, w.time).unwrap().from_inertial(eye);
        w.time += 3600.0;
        let later = seen(&w, Frame::of(&w, 0, w.time).unwrap().to_inertial(of_far), 0.0);
        assert!(a.iter().all(|s| of(&later, s.rock.id).is_some_and(|l| (l.from_eye.length() - s.from_eye.length()).abs() < 1e-3)));
        assert!(a.iter().all(|s| rock(2, w.sky.sun_dist, s.rock.id).is_none_or(|r| r.at != s.rock.at)));
    }

    /// One who keeps pace with a world out there, as a ship beside it or a player on it does, stands still among that belt's rocks: Pluto's
    /// belt goes round far slower than Ceres's.
    #[test]
    fn beside_its_world_a_belt_stands_still() {
        let w = world();
        for (k, row) in BELTS.iter().enumerate() {
            let b = w.rows.iter().position(|r| r.name == row.around).unwrap();
            let at = |t: f64| w.pose(b, t).centre;
            let v = (at(w.time + 0.1) - at(w.time - 0.1)) / 0.2;
            let past = Going::Against(v).past(&w, k, at(w.time) + DVec3::Z * 5000.0);
            assert!(past < 0.1, "{}: {past} m/s", row.name);
            let fast = Going::Against(v + DVec3::Z * 3000.0).past(&w, k, at(w.time));
            assert!((fast - 3000.0).abs() < 1.0, "{}: {fast} m/s", row.name);
        }
    }

    /// Asked for a view alone, every rock in it is there, and most of the others are not looked at.
    #[test]
    fn a_view_has_all_of_its_rocks() {
        let w = world();
        let eye = place(&w, 0, 2.7, 40.0);
        for (d, v) in [(DVec3::X, 0.0), (DVec3::new(-0.3, 0.5, 0.8).normalize(), 3e5), (-DVec3::Y, 3e6)] {
            let all = seen(&w, eye, v);
            let mut some = Vec::new();
            near(&w, eye, Going::Beside(v), Some((d, 0.6)), &mut some);
            let ids: std::collections::HashSet<Id> = some.iter().map(|s| s.rock.id).collect();
            assert!(all.iter().filter(|s| s.from_eye.dot(d) > s.from_eye.length() * 0.6).all(|s| ids.contains(&s.rock.id)));
            assert!(some.len() * 2 < all.len(), "{} of {}", some.len(), all.len());
        }
    }

    /// No rock stands in the room of a world, its moons and the ships round them.
    #[test]
    fn round_a_world_it_is_free() {
        let w = world();
        for i in (0..w.bodies.len()).filter(|&i| w.bodies[i].parent == INERTIAL) {
            let c = w.pose(i, w.time).centre;
            let moons = w.bodies.iter().filter(|m| m.parent == i).map(|m| m.orbit + m.radius).fold(w.bodies[i].radius, f64::max);
            for speed in [0.0, 3e3, 3e5, 3e6] {
                for s in seen(&w, c + DVec3::Y * (w.bodies[i].radius + 3000.0), speed) {
                    let off = (s.from_eye + DVec3::Y * (w.bodies[i].radius + 3000.0)).length();
                    assert!(off - s.radius > moons, "{}: a rock {off:.0} m off", w.rows[i].name);
                }
            }
        }
        // but over Ceres they are in sight
        let ceres = w.rows.iter().position(|r| r.name == "Ceres").unwrap();
        let eye = w.pose(ceres, w.time).centre + DVec3::Z * (w.bodies[ceres].radius + 2.0);
        let large = seen(&w, eye, 0.0).iter().filter(|s| s.radius / s.from_eye.length() > 0.004).count();
        assert!(large > 10, "{large} rocks half a degree wide");
    }

    /// At any speed some rocks pass and few at once, none faster than the eye can follow, and none springs up: from one speed to the
    /// next one a hundredth higher each grows or shrinks by little.
    #[test]
    fn at_every_speed_they_drift_by() {
        let w = world();
        let eye = place(&w, 0, 2.7, 40.0);
        let mut v = 1.0;
        while v < 1.5e7 {
            let (a, b) = (seen(&w, eye, v), seen(&w, eye, v * 1.01));
            assert!((80..4000).contains(&a.len()), "{} rocks at {v:.0} m/s", a.len());
            let sum = |l: &[Seen]| l.iter().map(|s| (s.radius / s.from_eye.length()).powi_same(2)).sum::<f64>();
            assert!((sum(&a) - sum(&b)).abs() < 0.1 * sum(&a), "{v:.0} m/s: {} and {}", sum(&a), sum(&b));
            // (the largest a rock is seen at: it is passed at 30 of its radii or so, in some seconds)
            let quick = a.iter().filter(|s| s.radius > 0.5 * s.rock.radius).map(|s| v / s.rock.radius).fold(0.0, f64::max);
            assert!(quick < 90.0, "{v:.0} m/s: {quick:.0} radii a second");
            v *= 1.7;
        }
    }

    /// A real crossing from the home to Jupiter goes through the belt with rocks in sight all the way.
    #[test]
    fn a_crossing_to_jupiter_goes_through_the_belt() {
        let w = world();
        let jupiter = w.rows.iter().position(|r| r.name == "Jupiter").unwrap();
        let c = crate::ship::Crossing { from: 0, to: jupiter as u16, off: DVec3::X * (w.bodies[0].radius + 3000.0), gone: 0.0, all: 825.0 };
        let (mut belt, mut close) = (0, 0);
        for s in (60..760).step_by(5) {
            let s = s as f64;
            let v = (c.way(&w, s + 0.5, 3000.0, None) - c.way(&w, s - 0.5, 3000.0, None)).length();
            let l = seen(&w, c.way(&w, s, 3000.0, None), v);
            belt += l.iter().any(|s| s.rock.id.belt == 0) as u32;
            close += l.iter().any(|s| s.radius / s.from_eye.length() > 0.008) as u32;
        }
        assert!(belt >= 8, "in the belt for {} s", belt * 5);
        assert!(close >= 10, "a rock a degree wide in {close} of 140 looks");
    }

    /// What it costs, in the middle of the belt at a crossing's speed: run with `--release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn the_cost_of_looking_round() {
        let w = world();
        let mut out = Vec::new();
        for (r, v) in [(1.0, 0.0), (2.7, 0.0), (2.7, 3e3), (2.7, 3e6), (40.0, 0.0), (40.0, 3e6)] {
            let eye = place(&w, 0, r, 40.0);
            let t = std::time::Instant::now();
            for _ in 0..50 {
                out.clear();
                near(&w, eye, Going::Beside(v), Some((DVec3::X, 0.6)), &mut out);
            }
            println!("{r} home distances out at {v:.0} m/s: {:.3} ms, {} rocks", t.elapsed().as_secs_f64() * 20.0, out.len());
        }
    }

    #[test]
    fn a_bad_row_is_told() {
        // (a Windows checkout ends its lines with \r\n)
        let good = &include_str!("../../../data/belts.toml").replace("\r\n", "\n");
        assert!(parse(good).is_ok());
        for (was, bad) in [("around = \"Ceres\"", "around = \"Luna\""), ("share = 0.60", "share = 0.70"), ("inner = 2.05\nouter", "inner = 9.0\nouter"), ("lean = 22.0", "lean = 0.0")] {
            assert!(good.contains(was) && parse(&good.replacen(was, bad, 1)).is_err(), "{bad}");
        }
    }
}
