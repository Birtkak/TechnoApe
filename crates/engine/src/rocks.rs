//! The rocks of `belts` and `ringrocks` as things a ship meets ([draft] solid rocks; the developer, 2026-12-25: "all these astroids are fake"): where they are
//! round a ship's way, how they move, what of their room is rock, and how a ship under its computer goes round them.
//!
//! What is met is what is drawn: a rock as large as it shows at the ship's speed (`belts` says why that changes), made of the same cubes.
//! Of a ring's ice only what is `LEAST_M` or more in radius: the rest is too thick about a ship to steer through, and stays something it goes through.
use crate::belts::{self, smooth, Frame, Id, Rock, BELTS, CLASSES, SHAPES};
use crate::ringrocks;
use crate::same::Same;
use crate::world::World;
use glam::{DQuat, DVec3, I64Vec3, IVec3, Vec3};
use std::sync::OnceLock;

/// The least of a ring's ice a ship meets, m in radius.
pub const LEAST_M: f64 = 2.4;
/// The cubes a side of a rock, seen from near and as met.
pub const CELLS: i32 = 44;
/// Under its computer a ship keeps so many of a rock's radii from its middle, and swings out from so many rooms ahead of it to there.
const KEEPS: f64 = 3.0;
const SWINGS: (f64, f64) = (0.8, 5.0);
/// It does so in full this many seconds after its trip began, and until as many before it ends.
const EASES: f64 = 12.0;

pub fn hash(p: IVec3, seed: u32) -> f32 {
    let mut h = (p.x as u32).wrapping_mul(0x8da6_b343) ^ (p.y as u32).wrapping_mul(0xd816_3841) ^ (p.z as u32).wrapping_mul(0xcb1a_b31f) ^ seed.wrapping_mul(0x9e37_79b9);
    h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ h >> 12).wrapping_mul(0x297a_2d39);
    (h ^ h >> 15) as f32 / u32::MAX as f32
}
/// Smooth noise, -1 to 1.
pub fn noise(p: Vec3, seed: u32) -> f32 {
    let (c, f) = (p.floor().as_ivec3(), p - p.floor());
    let f = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let at = |x, y, z| hash(c + IVec3::new(x, y, z), seed);
    let row = |y, z| at(0, y, z) + (at(1, y, z) - at(0, y, z)) * f.x;
    let sheet = |z| row(0, z) + (row(1, z) - row(0, z)) * f.y;
    (sheet(0) + (sheet(1) - sheet(0)) * f.z) * 2.0 - 1.0
}

/// Shape `k`: whether point `p` (-1 to 1 an axis) lies in it. A long lump with bays and craters; the last two are two lumps that came to rest on each other.
pub struct Shape {
    lumps: Vec<(Vec3, Vec3)>,
    pits: Vec<(Vec3, f32)>,
    pub seed: u32,
}
impl Shape {
    pub fn new(k: u32) -> Shape {
        let d = |n: u32| hash(IVec3::new(n as i32, 7, 3), k + 100);
        let lumps = if k + 2 >= SHAPES as u32 {
            // (the second begins well inside the first, so a neck holds them together)
            let r = 0.36 + 0.08 * d(0);
            let (from, to) = (2.0 * r - 1.10, 0.88);
            let far = (to - from) / 2.0;
            vec![(Vec3::new(r - 0.88, 0.0, 0.0), Vec3::new(r, r * 0.9, r * (0.7 + 0.25 * d(1)))), (Vec3::new(from + far, 0.05, 0.04), Vec3::new(far, far * 0.8, far * 0.75))]
        } else {
            vec![(Vec3::ZERO, Vec3::new(0.82, 0.52 + 0.24 * d(0), 0.44 + 0.26 * d(1)))]
        };
        let mut s = Shape { lumps, pits: Vec::new(), seed: k };
        for n in 0..9 {
            // a crater: a ball taken out of its side, many small and a few wide
            let way = Vec3::new(d(10 + n * 4) - 0.5, d(11 + n * 4) - 0.5, d(12 + n * 4) - 0.5).normalize_or(Vec3::X);
            let wide = 0.13 + 0.30 * d(13 + n * 4).powi_same(3);
            // (out along that way to where the rock ends)
            let edge = (0..60).rev().map(|i| way * (i as f32 / 60.0)).find(|p| s.deep(*p) > 0.0).unwrap_or(Vec3::ZERO);
            s.pits.push((edge + way * wide * 0.45, wide));
        }
        s
    }
    /// How deep under its uneven skin `p` lies, over 0 inside, the craters left out.
    pub fn deep(&self, p: Vec3) -> f32 {
        let bumps = noise(p * 2.3 + 9.0, self.seed) * 0.17 + noise(p * 5.1 + 5.0, self.seed + 31) * 0.07 + noise(p * 11.0, self.seed + 62) * 0.03;
        self.lumps.iter().map(|(c, r)| 1.0 - ((p - *c) / *r).length()).fold(f32::MIN, f32::max) + bumps
    }
    pub fn solid(&self, p: Vec3) -> bool {
        p.abs().max_element() < 1.0 && self.deep(p) > 0.0 && self.pits.iter().all(|(c, r)| p.distance(*c) > *r)
    }
}


/// Whether a ship meets it at all.
pub fn solid(r: &Rock) -> bool {
    r.id.belt != ringrocks::RING || r.radius >= LEAST_M
}

/// Shape `k`'s cubes at `CELLS` a side, worked out the first time a ship comes to one.
fn cubes(k: u8) -> &'static Vec<bool> {
    static ALL: [OnceLock<Vec<bool>>; SHAPES as usize] = [const { OnceLock::new() }; SHAPES as usize];
    ALL[k as usize].get_or_init(|| {
        let s = Shape::new(k as u32);
        let n = CELLS;
        (0..n * n * n).map(|i| s.solid((IVec3::new(i % n, i / n % n, i / n / n).as_vec3() + 0.5) / n as f32 * 2.0 - 1.0)).collect()
    })
}
fn full(k: u8, c: IVec3) -> bool {
    c.min_element() >= 0 && c.max_element() < CELLS && cubes(k)[(c.x + CELLS * (c.y + CELLS * c.z)) as usize]
}

/// A rock near a ship's way: where its middle is from the ship, how it lies and how it goes and turns (radians a second), all against the stars, and the
/// radius it shows with, `shown` of its own.
#[derive(Clone, Copy, Debug)]
pub struct Near {
    pub id: Id,
    pub shape: u8,
    pub off: DVec3,
    pub turn: DQuat,
    pub vel: DVec3,
    pub spin: DVec3,
    pub radius: f64,
    pub shown: f64,
    /// Its room's side, m.
    pub side: f64,
}

impl Near {
    /// The cube of it that `p` (from the ship, against the stars) lies in, if that is rock.
    pub fn cube(&self, p: DVec3) -> Option<IVec3> {
        let q = p - self.off;
        if q.length_squared() >= 3.0 * self.radius * self.radius {
            return None;
        }
        let c = ((self.turn.inverse() * q / self.radius * 0.5 + 0.5) * CELLS as f64).floor().as_ivec3();
        full(self.shape, c).then_some(c)
    }
    /// The way out of it at cube `c`, against the stars.
    pub fn out(&self, c: IVec3) -> DVec3 {
        let r = -2..=2;
        let near = r.clone().flat_map(|z| r.clone().flat_map(move |y| (-2..=2).map(move |x| IVec3::new(x, y, z))));
        let sum: DVec3 = near.filter(|d| !full(self.shape, c + *d)).map(|d| d.as_dvec3().normalize_or_zero()).sum();
        self.turn * sum.normalize_or_zero()
    }
    /// How its skin goes at `p` (from the ship), m/s against the stars.
    pub fn goes(&self, p: DVec3) -> DVec3 {
        self.vel + self.spin.cross(p - self.off)
    }
    /// A cube's edge, m.
    pub fn grain(&self) -> f64 {
        2.0 * self.radius / CELLS as f64
    }
}

/// The solid rocks round the way of a ship at `x` that goes at `v`, both against the stars, into `out`: `reach` says of a class with rooms so wide (m), passed
/// so fast (m/s), how far behind it, ahead of it and to the sides of its way are asked, m.
pub fn along(world: &World, x: DVec3, v: DVec3, reach: impl Fn(f64, f64) -> [f64; 3], out: &mut Vec<Near>) {
    out.clear();
    ringrocks::along(world, x, v, &reach, out);
    let (t, home) = (world.time, world.sky.sun_dist);
    let r = x.distance(world.sky.sun(t)) / home;
    // (quick for the most there is to ask of: a ship by a world, where there are none)
    let clear = belts::clear(world, x);
    if clear.iter().any(|(c, r)| c.length() < *r) || !BELTS.iter().any(|b| r > b.inner * 0.8 && r < b.outer * 1.3) {
        return;
    }
    let h = 0.5;
    for (k, row) in BELTS.iter().enumerate() {
        let Some([f, a, b]) = Frame::of(world, k, t).and_then(|f| Some([f, Frame::of(world, k, t - h)?, Frame::of(world, k, t + h)?])) else { continue };
        let me = f.from_inertial(x);
        let flat = me.truncate().length();
        let of = |p: DVec3| (b.to_inertial(p) - a.to_inertial(p)) / (2.0 * h);
        let u = v - of(me);
        let speed = u.length();
        let way = f.rot.inverse() * u.normalize_or(DVec3::X);
        for class in 0..CLASSES {
            let shown = belts::shows(class, row.largest, speed);
            if shown < 0.02 {
                continue;
            }
            let side = belts::room_of(class);
            let [behind, ahead, wide] = reach(side, speed);
            // (all of it inside the belt's inner edge, or past its outer one)
            let most = behind.max(ahead) + wide + side;
            if flat + most < row.inner * home || flat - most > row.outer * home {
                continue;
            }
            // (a rock stands at most a tenth of its room's side out of it, and its middle at most 0.87 from the room's)
            let wide = wide + side * 0.1;
            let mut rooms: Vec<I64Vec3> = Vec::new();
            let steps = ((behind + ahead) / (side * 0.5)).ceil() as i64;
            let n = (wide / side + 0.25).ceil() as i64;
            for s in 0..=steps {
                let p = me + way * ((s as f64 * 0.5 * side).min(behind + ahead) - behind);
                let mid = (p / side).floor().as_i64vec3();
                rooms.extend((-n..=n).flat_map(|z| (-n..=n).flat_map(move |y| (-n..=n).map(move |x| mid + I64Vec3::new(x, y, z)))));
            }
            rooms.sort_unstable_by_key(|r| r.to_array());
            rooms.dedup();
            for room in rooms {
                let to = (room.as_dvec3() + 0.5) * side - me;
                let on = to.dot(way);
                if (to - way * on).length() > wide + 0.87 * side || on < -behind - side || on > ahead + side {
                    continue;
                }
                let Some(r) = belts::rock(world.seed(), home, Id { belt: k as u8, class, room }) else { continue };
                let off = f.rot * (r.at - me);
                let free = clear.iter().map(|(c, r1)| smooth(*r1, r1 * 1.5, off.distance(*c) - r.radius)).fold(1.0, f64::min);
                if shown * free > 0.0 {
                    out.push(Near { id: r.id, shape: r.shape, off, turn: f.rot * r.turn(t), vel: of(r.at), spin: f.rot * r.axis * r.spin, radius: r.radius * shown * free, shown: shown * free, side });
                }
            }
        }
    }
}

/// How far to the side of its place a ship `hull` m in radius at `x` that goes at `v`, against the stars, is to be so that it goes round every rock on its way:
/// nothing far from one, all of it beside it, and even in between. A function of its place alone, so nothing is kept of it. `ends`: the seconds since its trip
/// began, or until it ends: one may do so right among them.
pub fn round(world: &World, x: DVec3, v: DVec3, hull: f64, ends: f64) -> DVec3 {
    // (as it leaves the room of a world, where there are none, it comes to them little by little)
    let out = belts::clear(world, x).iter().map(|(c, r)| smooth(*r, r * 1.5, c.length())).fold(smooth(0.0, EASES, ends), f64::min);
    if out <= 0.0 {
        return DVec3::ZERO;
    }
    let mut l = Vec::new();
    let hull = hull * 1.2 + 10.0;
    along(world, x, v, |side, _| [side * SWINGS.1, side * SWINGS.1, side * 0.6 + hull], &mut l);
    // (a ring's ice is too thick to go round, and no crossing is slow enough there to see it)
    l.retain(|r| r.id.belt != ringrocks::RING);
    // (the smallest last: what it still moves for them takes it into none of the larger)
    l.sort_unstable_by_key(|r| (std::cmp::Reverse(r.id.class), r.id.belt, r.id.room.to_array()));
    let mut off = DVec3::ZERO;
    for r in &l {
        let u = v - r.vel;
        let (speed, way) = (u.length(), u.normalize_or(DVec3::X));
        let to = r.off - off;
        let on = to.dot(way);
        let aside = to - way * on;
        let least = r.radius * KEEPS + hull.min(r.side * 0.2) * smooth(0.02, 0.06, r.shown);
        let near = 1.0 - smooth(SWINGS.0, SWINGS.1, on.abs() / r.side);
        if aside.length() < least {
            off -= aside.normalize_or(way.any_orthonormal_vector()) * (least - aside.length()) * near * smooth(1.0, 20.0, speed);
        }
    }
    off * out
}

/// A ship's meeting with a rock.
pub struct Struck {
    /// Which of its cells met the rock first, how fast it closed there, m/s, and what the ship's velocity and its place change by, against the stars.
    pub cell: usize,
    pub knock: f64,
    pub dv: DVec3,
    pub by: DVec3,
}

/// How much of the speed it strikes with a ship keeps off a rock, and of the speed along its skin.
const BOUNCE: f64 = 0.25;
const SLIPS: f64 = 0.85;
/// A ship a rock has turned or grown into is let out of it so fast, m/s.
const LETS_OUT: f64 = 20.0;

/// The first rock a ship of `cells` (their middles from its own, against the stars, no farther off than `hull`) at `x` struck on its way here at `v` in the last `dt` seconds.
pub fn strike(world: &World, x: DVec3, v: DVec3, cells: &[DVec3], hull: f64, dt: f64) -> Option<Struck> {
    let mut l = Vec::new();
    along(world, x, v, |_, speed| [speed * dt + hull, hull, hull], &mut l);
    let mut first: Option<(f64, Struck)> = None;
    for r in &l {
        let u = v - r.vel;
        // (from where it was against this rock to where it is: only while it is near enough to touch)
        let far = |k: f64| (r.off + u * dt * (1.0 - k)).length() < r.radius * 1.75 + hull;
        let step = r.grain().max(1.0) * 0.8;
        let n = (u.length() * dt / step).ceil().max(1.0) as usize;
        let hit = (0..=n).map(|i| i as f64 / n as f64).filter(|k| far(*k)).find_map(|k| {
            let shift = u * dt * (k - 1.0);
            let on: Vec<(usize, IVec3)> = cells.iter().enumerate().filter_map(|(i, c)| Some((i, r.cube(*c + shift)?))).collect();
            (!on.is_empty()).then_some((k, shift, on))
        });
        let Some((k, shift, on)) = hit else { continue };
        if first.as_ref().is_some_and(|f| f.0 <= k) {
            continue;
        }
        let out = on.iter().map(|c| r.out(c.1)).sum::<DVec3>().normalize_or_zero();
        // the cell that goes into it fastest is the one that is struck
        let into = |i: usize| -(v - r.goes(cells[i] + shift)).dot(out);
        let cell = on.iter().map(|c| c.0).max_by(|a, b| into(*a).total_cmp(&into(*b)))?;
        let rel = v - r.goes(cells[cell] + shift);
        // (in a hollow, or with all of it in the rock: away from the rock's middle; and never the way it came)
        let mut out = if out == DVec3::ZERO || k == 0.0 { (shift - r.off).normalize_or(DVec3::Z) } else { out };
        if k > 0.0 && rel.dot(out) > 0.0 {
            out = -rel.normalize_or(-out);
        }
        let close = (-rel.dot(out)).max(0.0);
        let along = rel + out * close;
        let dv = if close > 0.0 { along * SLIPS + out * close * BOUNCE - rel } else { DVec3::ZERO };
        // (back to the last place it was clear at)
        let back = if k > 0.0 { shift - u * dt / n as f64 } else { shift + out * LETS_OUT * dt };
        first = Some((k, Struck { cell, knock: close, dv, by: back }));
    }
    first.map(|f| f.1)
}

/// Whether there is any rock near enough for `strike` to look.
pub fn any(world: &World, x: DVec3, v: DVec3, hull: f64, dt: f64) -> bool {
    let mut l = Vec::new();
    along(world, x, v, |_, speed| [speed * dt + hull, hull, hull], &mut l);
    l.iter().any(|r| {
        let u = v - r.vel;
        let k = (r.off.dot(u) / (u.length_squared() * dt).max(1e-9)).clamp(-1.0, 0.0);
        (r.off - u * dt * k).length() < r.radius * 1.75 + hull
    })
}

/// The seconds until a ship `hull` m in radius at `x` that goes on at `v` strikes a rock faster than `least` m/s, if it does within `secs`.
pub fn ahead(world: &World, x: DVec3, v: DVec3, hull: f64, least: f64, secs: f64) -> Option<f64> {
    let mut l = Vec::new();
    along(world, x, v, |_, speed| [0.0, speed * secs, hull], &mut l);
    let hits = l.iter().filter_map(|r| {
        let u = v - r.vel;
        let on = r.off.dot(u) / u.length_squared().max(1e-9);
        // (its shape fills some three quarters of its radius)
        let room = r.radius * 0.75 + hull * 0.7;
        let aside = (r.off - u * on).length();
        (on > 0.0 && aside < room && u.length() > least).then(|| (on - (room * room - aside * aside).sqrt() / u.length().max(1e-9)).max(0.0))
    });
    hits.filter(|t| *t < secs).min_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::belts::tests::{place, world};

    /// The solid rocks about a place in the asteroid belt, those really there.
    fn there(w: &World, x: DVec3, m: f64) -> Vec<Near> {
        let mut l = Vec::new();
        along(w, x, still(w, x), |_, _| [m, m, m], &mut l);
        l
    }
    /// The velocity that stands still among the asteroid belt's rocks at `x`.
    fn still(w: &World, x: DVec3) -> DVec3 {
        let f = |t: f64| Frame::of(w, 0, t).unwrap();
        let p = f(w.time).from_inertial(x);
        f(w.time + 0.5).to_inertial(p) - f(w.time - 0.5).to_inertial(p)
    }
    /// A box of cells about the origin.
    fn hull() -> Vec<DVec3> {
        (0..5 * 5 * 9).map(|i| DVec3::new((i % 5 - 2) as f64, (i / 5 % 5 - 2) as f64, (i / 25 - 4) as f64)).collect()
    }

    /// What a ship meets is what is drawn: the same rocks at the same places, as large.
    #[test]
    fn the_rocks_met_are_those_seen() {
        let w = world();
        let x = place(&w, 0, 2.7, 40.0);
        for speed in [0.0, 400.0, 3000.0, 3e5] {
            let v = still(&w, x) + DVec3::new(0.6, 0.0, 0.8) * speed;
            let (mut l, mut seen) = (Vec::new(), Vec::new());
            along(&w, x, v, |side, _| [2.0 * side; 3], &mut l);
            belts::near(&w, x, belts::Going::Against(v), None, &mut seen);
            let mut same = 0;
            for r in &l {
                let Some(s) = seen.iter().find(|s| s.rock.id == r.id) else { continue };
                assert!(s.from_eye.distance(r.off) < 1e-3 * r.side && (s.radius - r.radius).abs() < 1e-3 * r.radius && s.turn.dot(r.turn).abs() > 1.0 - 1e-9);
                same += 1;
            }
            let close = seen.iter().filter(|s| s.from_eye.length() < belts::room_of(s.rock.id.class)).count();
            assert!(same >= close && close > 0 && l.iter().filter(|r| r.off.length() < r.side).count() == close, "{speed}: {same} of {}, {close}", l.len());
        }
    }

    /// A ship sent straight at a rock stops at its skin, at any speed, with the speed it closed at told, and bounces off slowly; one sent past it goes on.
    #[test]
    fn a_ship_strikes_a_rock_and_bounces_off() {
        let w = world();
        let (eye, cells, dt) = (place(&w, 0, 2.7, 40.0), hull(), 0.05);
        let mut met = 0;
        for r in there(&w, eye, 1000.0).iter().filter(|r| r.radius > 10.0).take(12) {
            for speed in [5.0, 60.0, 180.0] {
                for (d, aside) in [(DVec3::X, 0.0), (DVec3::new(-0.3, 0.5, 0.8).normalize(), 0.2), (-DVec3::Y, 2.0)] {
                    let rock = eye + r.off + d.any_orthonormal_vector() * aside * (r.radius + 6.0);
                    // (from 40 m or two seconds off)
                    let from = r.radius + 10.0 + speed * 0.4;
                    let mut x = rock - d * from;
                    let mut v = r.vel + d * speed;
                    let mut hit = None;
                    for _ in 0..((from + r.radius) / speed / dt) as usize {
                        x += (v - r.vel) * dt;
                        if let Some(h) = strike(&w, x, v, &cells, 5.0, dt) {
                            assert!(there(&w, x + h.by, 20.0).iter().all(|r| cells.iter().all(|c| r.cube(*c + h.by).is_none())), "left in the rock");
                            v += h.dv;
                            hit = Some(h);
                            break;
                        }
                    }
                    if aside > 1.0 {
                        assert!(hit.is_none(), "struck something beside it");
                        continue;
                    }
                    // (a rock may have a neighbour in the way, or a waist)
                    let Some(h) = hit else { continue };
                    met += 1;
                    assert!(h.knock <= speed + 3.5 && h.knock > speed * 0.2, "{speed}: {}", h.knock);
                    assert!((v - r.vel).length() < speed + 4.0 && (v - r.vel).dot(d) < speed * 0.9, "{speed}: {:?}", v - r.vel);
                }
            }
        }
        assert!(met > 50, "{met}");
    }

    /// One held against a rock that turns is let out of it and never thrown.
    #[test]
    fn a_rock_that_turns_into_a_ship_pushes_it_off() {
        let w = world();
        let eye = place(&w, 0, 2.7, 40.0);
        let r = there(&w, eye, 1000.0).into_iter().find(|r| r.radius > 15.0).unwrap();
        let (mut x, mut v, cells) = (eye + r.off + DVec3::X * r.radius * 0.3, r.vel, hull());
        let mut free = 0;
        for _ in 0..400 {
            x += (v - r.vel) * 0.05;
            match strike(&w, x, v, &cells, 5.0, 0.05) {
                Some(h) => (x, v) = (x + h.by, v + h.dv),
                None => free += 1,
            }
            assert!((v - r.vel).length() < 5.0, "{}", (v - r.vel).length());
        }
        assert!(free > 100, "out of it after {} steps", 400 - free);
    }

    /// A rock dead ahead is told in time and one to the side is not.
    #[test]
    fn a_rock_ahead_is_told() {
        let w = world();
        let eye = place(&w, 0, 2.7, 40.0);
        let r = there(&w, eye, 1000.0).into_iter().find(|r| r.radius > 15.0).unwrap();
        let x = eye + r.off - DVec3::Z * 200.0;
        let t = ahead(&w, x, r.vel + DVec3::Z * 50.0, 5.0, 6.0, 8.0).unwrap();
        assert!((3.0..4.0).contains(&t), "{t}");
        assert_eq!(ahead(&w, x, r.vel + DVec3::Z * 5.0, 5.0, 6.0, 80.0), None, "too slow to matter");
        assert_eq!(ahead(&w, x, r.vel - DVec3::Z * 50.0, 5.0, 6.0, 1.0), None);
        // nothing by a world
        assert_eq!(ahead(&w, w.pose(0, w.time).centre + DVec3::Z * (w.bodies[0].radius + 2000.0), DVec3::X * 100.0, 5.0, 6.0, 8.0), None);
    }

    /// At every speed of a crossing the computer's way through the belt keeps well clear of all rocks, and swings gently: in rooms of the rocks one sees, over a
    /// tick, by little, and without it a rock would be struck now and then.
    #[test]
    fn a_crossing_goes_round_the_rocks() {
        let w = world();
        let (hull, dt) = (20.0, 0.05);
        let (mut would, mut close, mut worst, mut jolt) = (0, 0, f64::MAX, 0.0f64);
        for speed in [700.0, 5e3, 3e4, 4e5, 3e6] {
            let start = place(&w, 0, 2.6, 40.0);
            let v = still(&w, start) + DVec3::new(0.8, 0.55, 0.05).normalize() * speed;
            let mut was: Option<[DVec3; 2]> = None;
            for i in 0..3000 {
                // (the rocks stand still in this test: it is the way against them that counts)
                let x = start + (v - still(&w, start)) * dt * i as f64;
                let off = round(&w, x, v, hull, 100.0);
                let mut l = Vec::new();
                along(&w, x + off, v, |side, _| [side; 3], &mut l);
                for r in &l {
                    // (against the ship as it goes: what it passes between two ticks too)
                    let u = v - r.vel;
                    let k = (r.off.dot(u) / u.length_squared()).clamp(-dt, dt);
                    let far = |o: DVec3| (o - u * k).length();
                    would += (far(r.off + off) < r.radius + hull) as u32;
                    // (one that only begins to show is a pebble yet)
                    if r.shown < 0.06 {
                        continue;
                    }
                    let room = (far(r.off) - hull) / r.radius;
                    close += (room < 1.0) as u32;
                    worst = worst.min(room);
                }
                if let Some([a, b]) = was {
                    // (how hard it swings, against the rooms of the smallest rocks there and the time it has for them)
                    let side = l.iter().map(|r| r.side).fold(f64::MAX, f64::min).max(240.0);
                    jolt = jolt.max((off - b * 2.0 + a).length() / side);
                    was = Some([b, off]);
                } else {
                    was = Some([off, off]);
                }
            }
        }
        println!("would strike {would}, closer than its radius {close}, nearest {worst:.2} radii, jolt {jolt:.4}");
        assert!(would > 0 && close == 0 && worst > 1.2, "{would} {close} {worst}");
        assert!(jolt < 0.06, "{jolt}");
    }

    /// The way round them never leaps to the side: out of a world's own room, in through a belt's edge, and on a trip that begins right among the rocks it
    /// swings by less in a tick than the ship goes on.
    #[test]
    fn the_way_round_never_leaps() {
        let w = world();
        let (dt, home) = (0.05, w.sky.sun_dist);
        let ways = |n: usize| (0..n).map(|i| (DQuat::from_rotation_z(i as f64 * 2.4) * DQuat::from_rotation_x(i as f64 * 0.37) * DVec3::X, i));
        let mut swung = 0;
        // `at`: where it is against rocks that stand still at `v0`, `t` seconds on
        let mut fly = |name: &str, v0: DVec3, ends: bool, secs: f64, at: &dyn Fn(f64) -> DVec3| {
            let mut was: Option<DVec3> = None;
            for i in 0..(secs / dt) as usize {
                let t = i as f64 * dt;
                let (x, y) = (at(t), at(t + dt));
                let off = round(&w, x, v0 + (y - x) / dt, 8.0, if ends { t } else { 100.0 });
                if let Some(o) = was {
                    let (on, side) = (x.distance(at(t - dt)), off.distance(o));
                    assert!(side < on * if ends { 0.8 } else { 0.5 } + if ends { 20.0 } else { 1.0 }, "{name}: {side:.0} m aside in a tick of {on:.0} m at {t:.2} s");
                }
                swung += (off.length() > 10.0) as u32;
                was = Some(off);
            }
        };
        let ceres = w.rows.iter().position(|r| r.name == "Ceres").unwrap();
        let (c, r) = (w.pose(ceres, w.time).centre, w.bodies[ceres].radius);
        for (d, _) in ways(60) {
            fly("out of Ceres", still(&w, c), false, 25.0, &|t| c + d * (r + 3000.0 + 800.0 * t));
        }
        for (_, i) in ways(60) {
            // (from the sun outwards into the asteroid belt, on ways of their own)
            let edge = place(&w, 0, BELTS[0].inner, 40.0 + i as f64);
            let out = (edge - w.sky.sun(w.time)).normalize();
            fly("into the belt", still(&w, edge), false, 60.0, &|t| edge + out * (1.2e6 * t - 0.012 * home));
        }
        for (d, i) in ways(60) {
            let from = place(&w, 0, 2.7, 40.0 + i as f64);
            fly("from rest", still(&w, from), true, 20.0, &|t| {
                let k: f64 = t / 60.0;
                from + d * 1e8 * (k * k * k * (k * (k * 6.0 - 15.0) + 10.0))
            });
        }
        assert!(swung > 300, "{swung}");
    }

    /// `cargo test -p engine --profile play --lib the_cost_of_solid_rocks -- --ignored --nocapture` (docs/perf-debt.md)
    #[test]
    #[ignore = "measures"]
    fn the_cost_of_solid_rocks() {
        let w = world();
        let (cells, over) = (hull(), w.pose(0, w.time).centre + DVec3::Z * (w.bodies[0].radius + 2500.0));
        let time = |name: &str, f: &mut dyn FnMut()| {
            let t = std::time::Instant::now();
            (0..500).for_each(|_| f());
            println!("{name}: {:.4} ms", t.elapsed().as_secs_f64() * 2.0);
        };
        for (name, x) in [("by Terra", over), ("in the belt", place(&w, 0, 2.7, 40.0))] {
            for speed in [200.0, 3e6] {
                let v = still(&w, x) + DVec3::X * speed;
                if speed < 1e3 {
                    time(&format!("{name}, to strike at {speed} m/s"), &mut || drop(strike(&w, x, v, &cells, 5.0, 0.05)));
                    time(&format!("{name}, looking ahead at {speed} m/s"), &mut || drop(ahead(&w, x, v, 5.0, 6.0, 8.0)));
                }
                time(&format!("{name}, going round at {speed} m/s"), &mut || { round(&w, x, v, 20.0, 100.0); });
            }
        }
    }
}
