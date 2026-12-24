//! The dangers of a ship's crossing (ADR 0610, `data/dangers.toml`; the server's part is crates/server/src/dangers.rs): the meteoroids it
//! meets, a schedule of the seed and the crossing alone; which cell of the hull one strikes; and what the ship's own mass leaves of the
//! radiation of space for who is aboard.
use crate::same::Same;
use crate::radiation::RAD;
use crate::rigid::Rigid;
use crate::ship::{self, Crossing, SHIPS};
use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Meteoroids {
    pub every_s: f64,
    pub chance: f64,
    pub warn_s: f64,
    pub quiet_s: f64,
    pub hurts: u8,
    pub near_m: f64,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Leak {
    pub kg_s: f64,
    pub most: usize,
    pub robot_s: f64,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Flares {
    pub space: f64,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Dangers {
    pub meteoroid: Meteoroids,
    pub leak: Leak,
    pub storm: Flares,
    pub fault: Faults,
}

/// What breaks aboard ([`Fault`]).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Faults {
    pub every_s: f64,
    pub chance: f64,
    pub quiet_s: f64,
    pub most: usize,
    pub slow: f64,
    pub air_s: f64,
    pub by_hand: u8,
    pub with_part: u8,
    pub robot_s: f64,
    pub coolant_part: String,
    pub short_part: String,
}

impl Dangers {
    pub fn parse(text: &str) -> Result<Dangers, String> {
        let d: Dangers = toml::from_str(text).map_err(|e| format!("data/dangers.toml: {e}"))?;
        let m = &d.meteoroid;
        if [m.every_s, m.warn_s, m.quiet_s, m.near_m, d.leak.kg_s, d.leak.robot_s, d.storm.space].iter().any(|x| !x.is_finite() || *x <= 0.0) {
            return Err("data/dangers.toml: every time, length and rate is above 0".into());
        }
        if !(0.0..=1.0).contains(&m.chance) || m.hurts >= crate::vitals::MAX || !(1..=MOST_HOLES).contains(&d.leak.most) {
            return Err(format!("data/dangers.toml: chance in 0..=1, hurts under a whole life, most in 1..={MOST_HOLES}"));
        }
        // (at most one is on its way at a time)
        if m.warn_s < 10.0 || m.warn_s >= m.every_s {
            return Err("data/dangers.toml: a meteoroid is told 10 s ahead or more, and less than every_s".into());
        }
        let f = &d.fault;
        if [f.every_s, f.quiet_s, f.air_s, f.robot_s].iter().any(|x| !x.is_finite() || *x <= 0.0) || !(0.0..=1.0).contains(&f.chance) {
            return Err("data/dangers.toml: a fault's times are above 0, its chance in 0..=1".into());
        }
        if !(f.slow > 0.0 && f.slow <= 1.0) || !(1..=MOST_FAULTS).contains(&f.most) || f.with_part == 0 || f.with_part > f.by_hand {
            return Err(format!("data/dangers.toml: slow in 0..=1, most in 1..={MOST_FAULTS}, with_part from 1 to by_hand"));
        }
        for n in [&f.coolant_part, &f.short_part] {
            if crate::items::ITEMS.named(n).is_none() {
                return Err(format!("data/dangers.toml: no item '{n}'"));
            }
        }
        Ok(d)
    }
}

/// The most faults a message tells of.
pub const MOST_FAULTS: usize = 8;
/// The most holes a message tells of.
pub const MOST_HOLES: usize = 64;

pub static DANGERS: LazyLock<Dangers> = LazyLock::new(|| Dangers::parse(include_str!("../../../data/dangers.toml")).unwrap_or_else(|e| panic!("{e}")));

/// The block that stops a meteoroid and takes no hole.
pub const SHIELD: &str = "meteor shield";
/// The hull no meteoroid goes through (`data/blocks.toml`).
pub static NACRE_ID: LazyLock<u16> = LazyLock::new(|| crate::blocks::BLOCKS.id("nacre hull"));
pub static SHIELD_ID: LazyLock<u16> = LazyLock::new(|| crate::blocks::BLOCKS.id(SHIELD));
/// The item that closes a hole.
pub const PATCH: &str = "hull patch";
pub static PATCH_ID: LazyLock<u16> = LazyLock::new(|| crate::items::ITEMS.named(PATCH).unwrap_or_else(|| panic!("data/items.toml has no '{PATCH}'")));

fn mix(mut h: u64) -> u64 {
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

fn unit(h: u64) -> f64 {
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// A meteoroid on a crossing: when it strikes, seconds into it, and the number the rest of it (`Meteoroid::from`, `struck`) comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meteoroid {
    pub at: f64,
    pub seed: u64,
}

/// The meteoroids crossing `c` meets, in order: of the world's seed and where it began, so a save on the way changes none of them.
pub fn met(seed: i32, c: &Crossing) -> impl Iterator<Item = Meteoroid> {
    let m = &DANGERS.meteoroid;
    let own = c.off.to_array().iter().fold(seed as u32 as u64 ^ (c.from as u64) << 40 ^ (c.to as u64) << 52, |h, x| mix(h ^ x.to_bits()).wrapping_add(0x9e37_79b9_7f4a_7c15));
    // (the way up to a station or down from it stays by its planet: too short for one, however long it takes)
    let all = if c.from == c.to { 0.0 } else { c.all };
    // (each in the part of its slot that leaves the last one's strike before its own warning)
    (0..(all / m.every_s).ceil().max(0.0) as u64).filter_map(move |k| {
        let h = mix(own ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let at = k as f64 * m.every_s + m.warn_s + unit(mix(h ^ 1)) * (m.every_s - m.warn_s);
        (unit(h) < m.chance && at >= m.quiet_s + m.warn_s && at <= all - m.quiet_s).then_some(Meteoroid { at, seed: mix(h ^ 2) })
    })
}

impl Meteoroid {
    /// The way to where it comes from, in the ship's own cells.
    pub fn from(&self) -> DVec3 {
        let (z, a) = (unit(mix(self.seed ^ 3)) * 2.0 - 1.0, unit(mix(self.seed ^ 4)) * std::f64::consts::TAU);
        let r = (1.0 - z * z).sqrt();
        DVec3::new(r * a.cos_same(), r * a.sin_same(), z)
    }

    /// The place it is aimed at: one of `shell` (`ship::shell`). Kept from its warning on, as a door swung changes the list.
    pub fn aim(&self, shell: &[DVec3]) -> Option<DVec3> {
        shell.get((unit(mix(self.seed ^ 5)) * shell.len() as f64) as usize).copied()
    }

    /// The first cell of ship `b` on its way in to `aim`, or behind that when the hull is open there by now, and the way out of the face
    /// it comes in by.
    pub fn struck(&self, b: &Rigid, aim: DVec3) -> Option<(IVec3, DVec3)> {
        let from = self.from();
        let far = b.dims.as_dvec3().length() + 1.0;
        let steps = (far / 0.1) as i32;
        let at = |k: i32| aim + from * (far - k as f64 * 0.1);
        let k = (0..=2 * steps).find(|k| b.solid(at(*k).floor().as_ivec3()))?;
        let c = at(k).floor().as_ivec3();
        // (the open sides it can come in by; over an edge, the one most in its way)
        let open = |d: &&IVec3| !b.solid(c + **d) && d.as_dvec3().dot(from) > 0.0;
        let face = crate::pipes::FACES.iter().filter(open).map(|d| d.as_dvec3()).max_by(|x, y| x.dot(from).total_cmp(&y.dot(from))).unwrap_or(from);
        Some((c, face))
    }
}

/// What can break aboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Broken {
    /// A coolant pipe in a cabin wall: the ship goes slower.
    Coolant,
    /// The wiring of a life support unit: it stops after a while.
    Short,
}

impl Broken {
    pub fn name(self) -> &'static str {
        match self {
            Broken::Coolant => "coolant leak",
            Broken::Short => "short circuit",
        }
    }
    /// The item that mends it in fewer presses.
    pub fn part(self) -> &'static str {
        match self {
            Broken::Coolant => &DANGERS.fault.coolant_part,
            Broken::Short => &DANGERS.fault.short_part,
        }
    }
    pub fn part_id(self) -> u16 {
        crate::items::ITEMS.named(self.part()).unwrap_or(0)
    }
}

/// A fault aboard (saved): the cell it is in, what broke, the presses it still takes, and how long it has been there, s.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fault {
    pub at: [i32; 3],
    pub what: Broken,
    pub work: u8,
    pub age: f64,
}

/// A time on a crossing at which something may break: when, seconds into it, the roll that decides whether it does (under the chance it does),
/// and the number the rest comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strain {
    pub at: f64,
    pub roll: f64,
    pub seed: u64,
}

/// The strains of crossing `c`, in order: of the world's seed and where it began, as the meteoroids are (`met`).
pub fn strains(seed: i32, c: &Crossing) -> impl Iterator<Item = Strain> {
    let f = &DANGERS.fault;
    let own = c.off.to_array().iter().fold(seed as u32 as u64 ^ 0xfa_0170 ^ (c.from as u64) << 40 ^ (c.to as u64) << 52, |h, x| mix(h ^ x.to_bits()).wrapping_add(0x9e37_79b9_7f4a_7c15));
    let all = if c.from == c.to { 0.0 } else { c.all };
    (0..(all / f.every_s).ceil().max(0.0) as u64).filter_map(move |k| {
        let h = mix(own ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let at = (k as f64 + unit(mix(h ^ 1))) * f.every_s;
        (at >= f.quiet_s && at <= all - f.quiet_s).then_some(Strain { at, roll: unit(h), seed: mix(h ^ 2) })
    })
}

impl Strain {
    /// One of `n` things, picked by it; `salt` for another pick.
    pub fn pick(&self, n: usize, salt: u64) -> usize {
        (unit(mix(self.seed ^ salt)) * n as f64) as usize
    }
}

/// The sides of a ship, as told: `side` of the way `out` of one of its faces, its nose `nose`, in its cells.
pub const SIDES: [&str; 6] = ["front", "back", "left side", "right side", "top", "underside"];

pub fn side(out: DVec3, nose: DVec3) -> u8 {
    let left = DVec3::Z.cross(nose);
    let d = [out.dot(nose), -out.dot(nose), out.dot(left), -out.dot(left), out.z, -out.z];
    (0..6).fold(0, |m, k| if d[k] > d[m] { k } else { m }) as u8
}

/// The ways looked along for a ship's shielding: evenly all round.
const RAYS: usize = 48;
const STEP: f64 = 0.5;

/// The share of the dose of space (cosmic rays, storm) that reaches the point `p` in the cells of ship `b`, its tanks `full` (0 to 1) of
/// propellant: the mean over all ways out of e^-(g/cm2 on it / the source's length), as `radiation::shade`, but each cell by what it
/// weighs aboard (`ship::weighs`): a hull is thin, a full tank is not.
pub fn shade(b: &Rigid, p: DVec3, full: f64) -> [f64; 2] {
    let mut out = [0.0; 2];
    let all = b.dims.as_dvec3();
    for k in 0..RAYS {
        let z = 1.0 - (2 * k + 1) as f64 / RAYS as f64;
        let (r, a) = ((1.0 - z * z).sqrt(), k as f64 * 2.399_963);
        let dir = DVec3::new(r * a.cos_same(), r * a.sin_same(), z);
        let (mut gcm2, mut s) = (0.0, STEP * 0.5);
        loop {
            let q = p + dir * s;
            if q.cmplt(DVec3::ZERO).any() || q.cmpge(all).any() || gcm2 > 20.0 * RAD.gcr_gcm2 {
                break;
            }
            let c = q.floor().as_ivec3();
            let m = b.cell(c);
            if m != crate::blocks::AIR && b.solid(c) {
                // (kg in a cubic metre over 10: g/cm2 a metre)
                gcm2 += (ship::weighs(m) + SHIPS.of(m).map_or(0.0, |p| p.fuel) * full) / 10.0 * STEP;
            }
            s += STEP;
        }
        out[0] += (-gcm2 / RAD.gcr_gcm2).exp_same() / RAYS as f64;
        out[1] += (-gcm2 / RAD.storm_gcm2).exp_same() / RAYS as f64;
    }
    out
}

/// How a holed ship's air stands: so many seconds of oxygen left at what leaks, the holes shut off from every cabin with air, the oxygen
/// gone, or the leak waiting for someone aboard who is logged off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Air {
    #[default]
    Shut,
    Lasts(f32),
    Gone,
    Waits,
}

/// What those aboard are told of their ship's hurts (`net::ToClient::Danger`): its body, the cells with a hole, a meteoroid on its way (the
/// side of `SIDES`, the seconds left, the cell it will strike), the cell one struck just now, and how the air stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub body: u32,
    pub holes: Vec<[i32; 3]>,
    pub coming: Option<(u8, f32, [i32; 3])>,
    pub struck: Option<[i32; 3]>,
    pub air: Air,
    pub faults: Vec<Fault>,
}

impl Told {
    pub fn fits(&self) -> bool {
        self.holes.len() <= MOST_HOLES && self.faults.len() <= MOST_FAULTS && self.faults.iter().all(|f| f.age.is_finite()) && self.coming.is_none_or(|c| (c.0 as usize) < SIDES.len() && c.1.is_finite()) && !matches!(self.air, Air::Lasts(s) if !(s.is_finite() && s >= 0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::{AIR, BLOCKS};

    fn crossing(all: f64, x: f64) -> Crossing {
        Crossing { from: 0, to: 2, off: DVec3::new(x, 3.0, 9000.0), gone: 0.0, all }
    }

    #[test]
    fn the_data_parses_and_its_ranges_hold() {
        let text = include_str!("../../../data/dangers.toml");
        assert!(Dangers::parse(text).is_ok());
        for (a, b) in [("chance = 0.6", "chance = 1.5"), ("warn_s = 30.0", "warn_s = 1.0"), ("warn_s = 30.0", "warn_s = 400.0"), ("kg_s = 2.5", "kg_s = nan"), ("hurts = 4", "hurts = 20"), ("most = 6", "most = 0"), ("space = 4.0", "space = -1.0"), ("slow = 0.5", "slow = 0.0"), ("with_part = 3", "with_part = 13"), ("\"copper pipe\"", "\"no such pipe\"")] {
            assert!(text.contains(a) && Dangers::parse(&text.replace(a, b)).is_err(), "{b}");
        }
    }

    /// The same crossing meets the same ones; each is told ahead with the one before it over, none at the ends; a short trip meets few.
    #[test]
    fn a_crossings_meteoroids_are_its_own_and_warned() {
        let m = &DANGERS.meteoroid;
        let mut n = [0usize; 2];
        for (k, all) in [225.0, 1125.0].into_iter().enumerate() {
            for x in 0..400 {
                let c = crossing(all, x as f64);
                let v: Vec<Meteoroid> = met(7, &c).collect();
                assert_eq!(v, met(7, &Crossing { gone: 50.0, ..c }).collect::<Vec<_>>());
                let mut last = 0.0;
                for h in &v {
                    assert!(h.at - m.warn_s >= last && h.at >= m.quiet_s + m.warn_s && h.at <= all - m.quiet_s, "{v:?}");
                    last = h.at;
                }
                n[k] += v.len();
            }
        }
        println!("mean of a trip: {:.2} to Luna, {:.2} to Mars", n[0] as f64 / 400.0, n[1] as f64 / 400.0);
        assert!((80..320).contains(&n[0]) && n[1] > 3 * n[0], "{n:?}");
        assert_ne!(met(7, &crossing(1125.0, 1.0)).collect::<Vec<_>>(), met(8, &crossing(1125.0, 1.0)).collect::<Vec<_>>());
    }

    /// The same crossing strains the ship at the same moments, never near its ends; Luna is often reached with nothing broken, a long trip never
    /// without.
    #[test]
    fn what_breaks_is_the_crossings_own() {
        let f = &DANGERS.fault;
        let mut mean = [0.0; 3];
        for (k, all) in [225.0, 1125.0, 2400.0].into_iter().enumerate() {
            for x in 0..400 {
                let c = crossing(all, x as f64);
                let v: Vec<Strain> = strains(7, &c).collect();
                assert_eq!(v, strains(7, &Crossing { gone: 50.0, ..c }).collect::<Vec<_>>());
                assert!(v.iter().all(|s| s.at >= f.quiet_s && s.at <= all - f.quiet_s && s.pick(5, 1) < 5));
                mean[k] += v.iter().filter(|s| s.roll < f.chance).count() as f64 / 400.0;
            }
        }
        println!("faults a trip: {:.2} to Luna, {:.2} to Mars, {:.2} to Jupiter", mean[0], mean[1], mean[2]);
        assert!((0.1..0.5).contains(&mean[0]) && (1.2..3.0).contains(&mean[1]) && (3.0..6.0).contains(&mean[2]), "{mean:?}");
        assert!(strains(7, &Crossing { to: 0, ..crossing(4000.0, 1.0) }).next().is_none(), "none on the way to a station");
    }

    /// The way up to a station and down again is a crossing from a body to itself: nothing comes on it, however long.
    #[test]
    fn none_comes_on_the_way_to_a_station() {
        assert!((0..50).all(|x| met(7, &Crossing { to: 0, ..crossing(4000.0, x as f64) }).next().is_none()));
    }

    fn boxed(n: i32, wall: impl Fn(IVec3) -> u16) -> Rigid {
        let cells = (0..n * n * n).map(|k| wall(IVec3::new(k % n, k / n % n, k / (n * n)))).collect();
        let mut b = crate::rigid::Bodies::default();
        let id = b.spawn(IVec3::splat(n), cells, DVec3::ZERO, glam::DQuat::IDENTITY, false);
        b.get(id).unwrap().clone()
    }

    /// One comes to the outside of the hull on the side it was told for, never to an inner wall.
    #[test]
    fn it_strikes_the_outside() {
        let hull = BLOCKS.id("ship hull");
        let rim = |c: IVec3, a: i32, b: i32| c.min_element() == a || c.max_element() == b;
        let b = boxed(9, |c| if rim(c, 0, 8) || c.cmpge(IVec3::splat(2)).all() && c.cmple(IVec3::splat(6)).all() && rim(c, 2, 6) { hull } else { AIR });
        let shell = ship::shell(&b);
        for seed in 0..500 {
            let m = Meteoroid { at: 0.0, seed: mix(seed) };
            let (c, out) = m.struck(&b, m.aim(&shell).unwrap()).expect("a closed hull is struck");
            assert!(rim(c, 0, 8), "{c}");
            // (the side told is the one it comes in by: nothing of the hull is out that way)
            let beyond = c + out.as_ivec3();
            assert!(beyond.min_element() < 0 || beyond.max_element() > 8, "{c} by {out}");
        }
        assert_eq!([DVec3::X, -DVec3::X, DVec3::Y, -DVec3::Y, DVec3::Z, -DVec3::Z].map(|d| side(d, DVec3::X)), [0, 1, 2, 3, 4, 5]);
    }

    /// One wall of hull lets a good share of a storm through, two let less, and full tanks round one next to none; empty ones are thin.
    #[test]
    fn mass_round_a_cabin_shelters() {
        let (hull, tank) = (BLOCKS.id("ship hull"), BLOCKS.id("fuel tank"));
        let rim = |c: IVec3, a: i32, b: i32| c.min_element() <= a || c.max_element() >= b;
        let mid = DVec3::splat(3.5);
        let one = shade(&boxed(7, |c| if rim(c, 0, 6) { hull } else { AIR }), mid, 1.0)[1];
        let two = shade(&boxed(7, |c| if rim(c, 1, 5) { hull } else { AIR }), mid, 1.0)[1];
        let tanks = boxed(7, |c| if rim(c, 0, 6) { hull } else if rim(c, 1, 5) { tank } else { AIR });
        let (full, empty) = (shade(&tanks, mid, 1.0)[1], shade(&tanks, mid, 0.0)[1]);
        println!("one wall {one:.3}, two {two:.3}, tanks full {full:.4}, empty {empty:.3}");
        assert!((0.15..0.45).contains(&one) && two < 0.5 * one && full < 0.02 && empty > 5.0 * full);
        assert!(shade(&boxed(1, |_| AIR), DVec3::splat(0.5), 1.0)[1] > 0.999);
    }
}
