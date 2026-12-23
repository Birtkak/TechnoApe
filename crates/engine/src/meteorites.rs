//! Meteorite falls ([draft] the meteorite falls, environment topic): now and then a meteorite falls on the home body by
//! itself, by the same flight and crater as `/meteor`'s (ADR 0230, 0343). Everything about a fall comes from the seed and
//! the clock: the year is cut into slots of `year / falls` seconds (`data/bodies.toml` `falls`, a year's falls), each
//! slot has one fall at a moment in it, and its place, size, speed and angle; nothing is kept in a save. A place within
//! `CLEAR_M` of a bed or a base block is passed over for the slot's next (`TRIES`), so a fall never lands on a base.
use crate::same::Same;
use crate::impact::Strike;
use crate::world::Block;
use glam::DVec3;

/// No fall comes down within this many metres of a bed or a base block.
pub const CLEAR_M: f64 = 100.0;
/// Places tried for one slot's fall; when every one is near a base or under a sea the slot has none (64: some 70 % of a
/// planet is sea, and a crowded small one has few clear places left).
pub const TRIES: u32 = 64;
/// Seconds a fall is seen coming before it strikes: from far out in space, time to find it in a telescope.
pub const COMING_S: f64 = 60.0;
/// The share of falls that leave a lump of taenite (the nickel-rich iron) beside their meteoric iron.
pub const RARE: f64 = 0.35;

/// One slot's fall: when it strikes (the world's clock, s), where (a unit direction from the body's centre in its
/// own frame), the way it comes from (radians east of north) and the rock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fall {
    pub slot: u64,
    pub t: f64,
    pub dir: DVec3,
    pub heading: f64,
    pub strike: Strike,
}

fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A number in [0, 1) from the seed, the slot and `k`.
fn unit(seed: i32, slot: u64, k: u64) -> f64 {
    (mix(seed as u32 as u64 ^ mix(slot ^ mix(k))) >> 11) as f64 / (1u64 << 53) as f64
}

/// A slot's length, s, for `per_year` falls a year of `year` s; None for a body without falls.
pub fn slot_s(per_year: f64, year: f64) -> Option<f64> {
    (per_year > 0.0 && year > 0.0).then(|| year / per_year)
}

/// Slot `slot`'s fall in its place number `try_k` (0 first): its moment is the slot's whatever the place.
pub fn fall(seed: i32, slot: u64, slot_s: f64, try_k: u32) -> Fall {
    let u = |k: u64| unit(seed, slot, k + 16 * try_k as u64);
    let t = (slot as f64 + unit(seed, slot, 1_000)) * slot_s;
    // a direction even over the sphere
    let (z, phi) = (2.0 * u(0) - 1.0, std::f64::consts::TAU * u(1));
    let r = (1.0 - z * z).max(0.0).sqrt();
    let dir = DVec3::new(r * phi.cos_same(), r * phi.sin_same(), z);
    // an iron of 1 to 2 m, slowed by the air to 1.2 to 2.5 km/s, 30 to 70 degrees up: a crater of some 10 to 25 m
    let strike = Strike { size: 1.0 + u(2), speed: 1200.0 + 1300.0 * u(3), angle: 30.0 + 40.0 * u(4) };
    Fall { slot, t, dir, heading: std::f64::consts::TAU * u(5), strike }
}

/// The first slot whose fall comes in the clock's step (t0, t1]; a jump of many slots looks at the last 64 alone.
pub fn due(seed: i32, t0: f64, t1: f64, slot_s: f64) -> Option<u64> {
    if !(t1 > t0) || slot_s <= 0.0 {
        return None;
    }
    let (a, b) = ((t0 / slot_s).floor().max(0.0) as u64, (t1 / slot_s).floor().max(0.0) as u64);
    (a.max(b.saturating_sub(64))..=b).find(|&k| {
        let t = fall(seed, k, slot_s, 0).t;
        t > t0 && t <= t1
    })
}

/// Whether `at` is clear of every point of `keep` by `CLEAR_M` (all in one body's coordinates).
pub fn clear(at: DVec3, keep: &[DVec3]) -> bool {
    keep.iter().all(|k| k.distance(at) > CLEAR_M)
}

/// North and east along the ground at `up` (a body's own frame turns about its +z; at a pole its +x is north), as
/// the compass has them.
pub fn north_east(up: DVec3) -> (DVec3, DVec3) {
    let n = DVec3::Z - up * up.z;
    let n = if n.length() < 1e-6 { DVec3::X } else { n.normalize() };
    (n, n.cross(up))
}

/// The way `to` lies from `from` over the ground of the body centred at `c`, roughly: "2.4 km north-east", "350 m
/// south" (to 50 m under a kilometre).
pub fn way(c: DVec3, from: DVec3, to: DVec3) -> String {
    const EIGHT: [&str; 8] = ["north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west"];
    let (a, b) = (from - c, to - c);
    let up = a.normalize();
    let (n, e) = north_east(up);
    let d = to - from;
    let deg = d.dot(e).atan2_same(d.dot(n)).to_degrees().rem_euclid(360.0);
    let m = crate::same::angle(a, b) * b.length();
    // (to 50 m under a kilometre: what rounds up to one is "1.0 km")
    let far = if m >= 975.0 { format!("{:.1} km", m / 1000.0) } else { format!("{:.0} m", (m / 50.0).round().max(1.0) * 50.0) };
    format!("{far} {}", EIGHT[((deg / 45.0).round() as usize) % 8])
}

/// Seconds before it strikes that a fall's streak is looked for over a player's horizon (`seen`): some kilometres up.
pub const STREAK_S: f64 = 2.0;

/// Whether point `p` of a fall's streak stands over the horizon of the eye at `eye` (both in the body's coordinates,
/// its centre `c`; the ground's hills not counted).
pub fn seen(c: DVec3, eye: DVec3, p: DVec3) -> bool {
    (p - eye).dot((eye - c).normalize()) > 0.0
}

/// The rarer find (`RARE`, by `seed`'s roll): one cell of the impactor's matter in a crater's edits made taenite,
/// the deepest-laid one (the last of them); whether it was.
pub fn rare(edits: &mut [(Block, u16)], impactor: u16, taenite: u16, seed: u64) -> bool {
    if (mix(seed ^ 0x7AE1_17E) >> 11) as f64 / (1u64 << 53) as f64 >= RARE {
        return false;
    }
    match edits.iter_mut().rev().find(|e| e.1 == impactor) {
        Some(e) => {
            e.1 = taenite;
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A year's falls come once a slot, each at its own moment, the same from the same seed, other from another;
    /// the clock's steps find each exactly once, and a long jump does not throw a crowd at once.
    #[test]
    fn falls_come_once_a_slot_from_the_seed_and_the_clock() {
        let s = slot_s(4.0, 97_200.0).unwrap();
        assert_eq!(s, 24_300.0);
        assert!(slot_s(0.0, 97_200.0).is_none(), "a body without falls");
        assert_eq!(fall(7, 3, s, 0), fall(7, 3, s, 0));
        assert_ne!(fall(7, 3, s, 0).dir, fall(8, 3, s, 0).dir);
        assert_eq!(fall(7, 3, s, 0).t, fall(7, 3, s, 5).t, "a place passed over keeps the slot's moment");
        assert_ne!(fall(7, 3, s, 0).dir, fall(7, 3, s, 5).dir);
        let mut found = Vec::new();
        let mut t = 0.0;
        while t < 10.0 * s {
            if let Some(k) = due(7, t, t + 0.05, s) {
                found.push(k);
            }
            t += 0.05;
        }
        assert_eq!(found, (0..10).collect::<Vec<u64>>(), "one a slot, each once");
        for k in 0..10 {
            let f = fall(7, k, s, 0);
            assert!(f.t >= k as f64 * s && f.t < (k + 1) as f64 * s);
            assert!((f.dir.length() - 1.0).abs() < 1e-9);
            assert!((1.0..=2.0).contains(&f.strike.size) && (1200.0..=2500.0).contains(&f.strike.speed) && (30.0..=70.0).contains(&f.strike.angle));
        }
        assert!(due(7, 5.0 * s, 5.0 * s, s).is_none() && due(7, 6.0 * s, 5.0 * s, s).is_none());
    }

    /// A fall is passed over near a bed or base: 100 m clear.
    #[test]
    fn a_fall_keeps_clear_of_beds_and_bases() {
        let bed = DVec3::new(0.0, 0.0, 4000.0);
        assert!(!clear(bed + DVec3::X * 99.0, &[bed]));
        assert!(clear(bed + DVec3::X * 101.0, &[bed]));
        assert!(clear(bed, &[]));
    }

    /// The chat's "where": eight ways by the compass and the distance along the ground, rounded.
    #[test]
    fn the_way_to_a_fall_reads_by_the_compass() {
        let (c, r) = (DVec3::ZERO, 4000.0);
        // on the equator at +x: north is +z, east is +y
        let from = DVec3::X * r;
        let at = |east: f64, north: f64| glam::DQuat::from_axis_angle(DVec3::Z, east / r) * glam::DQuat::from_axis_angle(-DVec3::Y, north / r) * from;
        assert_eq!(way(c, from, at(0.0, 2400.0)), "2.4 km north");
        assert_eq!(way(c, from, at(330.0, 0.0)), "350 m east");
        assert_eq!(way(c, from, at(-700.0, -700.0)), "1.0 km south-west");
        assert_eq!(north_east(DVec3::Z).0, DVec3::X, "at the pole, the body's +x");
        // seen: a streak 3 km up half a radius away stands over the horizon, the ground there does not, nor the far side
        let up = |p: DVec3, h: f64| p + p.normalize() * h;
        assert!(seen(c, up(from, 2.0), up(at(2000.0, 0.0), 3000.0)));
        assert!(!seen(c, up(from, 2.0), at(2000.0, 0.0)));
        assert!(!seen(c, up(from, 2.0), up(-from, 3000.0)));
    }

    /// The rarer find: about a third of craters turn one of their iron cells into taenite, the others none.
    #[test]
    fn a_third_of_falls_leave_taenite() {
        let b = |z: i32| Block { body: 0, face: 0, pos: glam::IVec3::new(0, 0, z) };
        let mut n = 0;
        for seed in 0..1000u64 {
            let mut e = vec![(b(3), 0), (b(2), 9), (b(1), 9), (b(0), 4)];
            if rare(&mut e, 9, 11, seed) {
                n += 1;
                assert_eq!(e, vec![(b(3), 0), (b(2), 9), (b(1), 11), (b(0), 4)], "the deepest iron");
            }
        }
        assert!((250..450).contains(&n), "{n} of 1000");
        assert!((0..50).all(|s| !rare(&mut [(b(0), 4)], 9, 11, s)), "no iron, no taenite");
    }
}
