//! Radiation from the sky (progression.md "Radiation", Luna features research 5 and 6): a dose in mSv that builds
//! with exposure and fades slowly, its rate the open sky's (`data/radiation.toml`, the Moon's measured surface rate
//! times a play scale) cut by the mass along the way to the sky: blocks by their density along a few rays up, the
//! body's air as its column, and a body's magnetic field (ADR 0185's `World::field`). Solar storms are a schedule of
//! the seed and the world's clock alone, on every body at once; a field turns them away and air soaks them up.
use crate::same::Same;
use crate::blocks::{Def, BLOCKS};
use crate::world::World;
use glam::DVec3;
use serde::Deserialize;

pub const RADIATION_TOML: &str = include_str!("../../../data/radiation.toml");

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub surface_msv_day: f64,
    pub play: f64,
    pub storm: f64,
    pub gcr_gcm2: f64,
    pub storm_gcm2: f64,
    pub field_gcr: f64,
    pub fade_day: f64,
    pub sick_msv: f64,
    pub sick_s: f64,
    pub deadly_msv: f64,
    pub deadly_s: f64,
    pub every_days: f64,
    pub hours: f64,
    pub warn_s: f64,
    pub belt_msv_day: f64,
    pub belt_radii: f64,
    pub belt_fall: f64,
    pub belt_field: f64,
}

impl Params {
    pub fn parse(text: &str) -> Result<Params, String> {
        let p: Params = toml::from_str(text).map_err(|e| format!("data/radiation.toml: {e}"))?;
        let pos = [p.surface_msv_day, p.play, p.storm, p.gcr_gcm2, p.storm_gcm2, p.sick_msv, p.sick_s, p.deadly_msv, p.deadly_s, p.every_days, p.hours, p.warn_s, p.belt_msv_day, p.belt_radii, p.belt_fall, p.belt_field];
        if pos.iter().any(|x| !x.is_finite() || *x <= 0.0) {
            return Err("data/radiation.toml: every rate, length, threshold and time is above 0".into());
        }
        if !(0.0..=1.0).contains(&p.field_gcr) || !(0.0..1.0).contains(&p.fade_day) || p.deadly_msv <= p.sick_msv {
            return Err("data/radiation.toml: field_gcr in 0..=1, fade_day in 0..1, deadly_msv over sick_msv".into());
        }
        if p.hours / 24.0 + p.warn_s / crate::sky::DAY >= p.every_days {
            return Err("data/radiation.toml: a storm and its warning fit in its window".into());
        }
        Ok(p)
    }
}

pub static RAD: std::sync::LazyLock<Params> = std::sync::LazyLock::new(|| Params::parse(RADIATION_TOML).unwrap_or_else(|e| panic!("{e}")));

/// A block's density, g/cm3, from what the row says it is.
/// shortcut: by kind, not a row value (rock 2.7, soil and rubble 1.6, wood 0.6, a plant 0.1, metal 7.9); a
/// `density` key in data/blocks.toml when a block must shield otherwise (lead, packed regolith). Liquids not counted.
pub fn density(d: &Def) -> f64 {
    if !d.solid {
        0.0
    } else if d.metal > 0.5 {
        7.9
    } else if d.soft || d.see == crate::blocks::See::Cutout {
        0.1
    } else if d.wood {
        0.6
    } else if d.loose || d.falls || d.rubble_of.is_some() {
        1.6
    } else {
        2.7
    }
}

/// The rays up from the eye: equal shares of the sky's half, cos of the zenith angle evenly spaced, round by the
/// golden angle.
pub const RAYS: usize = 10;
/// How far a ray looks, m, and its step.
/// shortcut: rock farther than 32 m along a ray is not counted (any roof that far is a shelter by its first metres).
pub const REACH: f64 = 32.0;
pub const STEP: f64 = 0.5;

/// The share of the open sky's dose (cosmic rays, storm) that reaches the eye at `eye` (up `up`) through the blocks
/// over it: the mean over `RAYS` of e^-(g/cm2 along the ray / the source's length).
pub fn shade(world: &World, eye: DVec3, up: DVec3) -> [f64; 2] {
    let p = &*RAD;
    let (a, b) = up.any_orthonormal_pair();
    let mut out = [0.0; 2];
    for k in 0..RAYS {
        let cz = 1.0 - (k as f64 + 0.5) / RAYS as f64;
        let (sz, phi) = ((1.0 - cz * cz).sqrt(), k as f64 * 2.399_963);
        let dir = up * cz + (a * phi.cos_same() + b * phi.sin_same()) * sz;
        let mut gcm2 = 0.0;
        let mut s = STEP * 0.5;
        while s < REACH && gcm2 < 20.0 * p.gcr_gcm2 {
            let id = world.block(world.block_at(eye + dir * s));
            gcm2 += BLOCKS.get(id).map_or(0.0, density) * STEP * 100.0;
            s += STEP;
        }
        out[0] += (-gcm2 / p.gcr_gcm2).exp_same() / RAYS as f64;
        out[1] += (-gcm2 / p.storm_gcm2).exp_same() / RAYS as f64;
    }
    out
}

/// A working reactor's gamma rays at 1 m from its open front, mSv a second, and the mass that cuts them to 1/e, g/cm2 (taste defaults, [draft]:
/// two metres off for four minutes makes one sick; a metre of rock between lets a hundredth through).
pub const REACTOR_MSV: f64 = 16.0;
pub const REACTOR_GCM2: f64 = 55.0;
/// How far a reactor's rays are looked at, m.
pub const REACTOR_REACH: f64 = 24.0;

/// The dose rate, mSv a second, at `eye` from a reactor whose front is block `b` ([draft]): less by the square of the way and by what stands on it.
pub fn reactor(world: &World, eye: DVec3, b: crate::world::Block) -> f64 {
    let way = world.block_centre(b) - eye;
    let d = way.length();
    if d > REACTOR_REACH {
        return 0.0;
    }
    let (dir, mut s, mut gcm2) = (way / d.max(1e-6), STEP * 0.5, 0.0);
    while s < d {
        let c = world.block_at(eye + dir * s);
        if c == b {
            break;
        }
        gcm2 += BLOCKS.get(world.block(c)).map_or(0.0, density) * STEP * 100.0;
        s += STEP;
    }
    REACTOR_MSV / d.max(1.0).powi_same(2) * (-gcm2 / REACTOR_GCM2).exp_same()
}

/// The sky's own shares for each source over a body: its air's column `air_gcm2` (the pressure over g), and its
/// field (`World::field`, Terra's 1) turning away `field_gcr` of the cosmic rays and all of a storm.
pub fn sky(air_gcm2: f64, field: f64) -> [f64; 2] {
    let (p, f) = (&*RAD, field.clamp(0.0, 1.0));
    [(-air_gcm2 / p.gcr_gcm2).exp_same() * (1.0 - p.field_gcr * f), (-air_gcm2 / p.storm_gcm2).exp_same() * (1.0 - f)]
}

/// How many times as hard as at home's distance a solar storm strikes the open sky of body `b`: by the square of how much nearer the sun it stands, at
/// most `NEAR_SUN` times, and nowhere weaker (taste defaults: far from the sun its storms would otherwise be nothing to fear).
pub fn near_sun(world: &World, b: usize) -> f64 {
    let sun = world.sky.sun(world.time);
    let far = |i: usize| (world.pose(i, world.time).centre - sun).length();
    if b < world.bodies.len() { (far(0) / far(b)).powi_same(2).clamp(1.0, NEAR_SUN) } else { 1.0 }
}
const NEAR_SUN: f64 = 4.0;

/// The dose rate, mSv a second of the world's clock, at shares `through` (`shade` times `sky`) with a storm on or
/// not and a giant's belts giving `belt` in the open (`belts`); `worn` g/cm2 is what the player wears (`items::Suit::shield`).
pub fn rate(through: [f64; 2], storm: bool, belt: f64, worn: f64) -> f64 {
    let (p, worn) = (&*RAD, worn.max(0.0));
    let open = p.surface_msv_day * p.play / crate::sky::DAY;
    let soft = through[1] * (-worn / p.storm_gcm2).exp_same();
    open * (through[0] * (-worn / p.gcr_gcm2).exp_same() + if storm { p.storm * soft } else { 0.0 }) + belt * soft
}

/// The giant whose field sweeps over position `p` (shared coordinates): how far off its middle is, in its radii, and its field (Terra's 1). The one
/// that counts most there; None where no gas body with a field of its own is within `SWEPT` radii.
pub fn giant(world: &World, p: DVec3) -> Option<(f64, f64)> {
    let x = world.to_inertial(p);
    let of = |i: usize| ((x - world.pose(i, world.time).centre).length() / world.bodies[i].radius, world.field(i));
    (0..world.bodies.len()).filter(|&i| world.bodies[i].gas && world.field(i) > 0.0).map(of).filter(|g| g.0 < SWEPT).max_by(|a, b| (a.1 / a.0.powi_same(3)).total_cmp(&(b.1 / b.0.powi_same(3))))
}
/// A giant's field is looked at this far out, radii.
const SWEPT: f64 = 20.0;

/// The dose rate of a giant's radiation belts in the open at `p`, mSv a second; none inside its own air (under 1.1 radii).
pub fn belts(world: &World, p: DVec3) -> f64 {
    let q = &*RAD;
    giant(world, p).filter(|g| g.0 > 1.1).map_or(0.0, |(x, field)| belt_at(q, x, field))
}
fn belt_at(p: &Params, x: f64, field: f64) -> f64 {
    p.belt_msv_day / crate::sky::DAY * (field / p.belt_field).powi_same(2) * (-(x.max(p.belt_radii) - p.belt_radii) / p.belt_fall).exp_same()
}

/// The share of its watts a flux mast makes at `p`: the giant's field turns with it and sweeps over the moon, and a long wire standing in it is a
/// dynamo. As the field, by the cube of the distance: 1 at `belt_radii` (Io's) round Jupiter, at most 1; 0 with no giant near.
pub fn flux(world: &World, p: DVec3) -> f64 {
    let q = &*RAD;
    giant(world, p).filter(|g| g.0 > 1.1).map_or(0.0, |(x, field)| (field / q.belt_field * (q.belt_radii / x).powi_same(3)).min(1.0))
}

/// Where the storms stand at time `t` (s of the world's clock).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Storm {
    Calm,
    /// It comes in this many seconds.
    Warn(f64),
    /// It is on, this many seconds left.
    On(f64),
}

/// The storm of window k starts (s): at a time in the window from the seed, never in its first fifth.
pub fn storm_start(seed: i32, k: u64) -> f64 {
    let p = &*RAD;
    let (window, len) = (p.every_days * crate::sky::DAY, p.hours * crate::sky::DAY / 24.0);
    let mut h = (seed as u32 as u64) ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5241_4449;
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    let u = ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64;
    k as f64 * window + (0.2 + 0.8 * u) * (window - len)
}

pub fn storm(seed: i32, t: f64) -> Storm {
    let p = &*RAD;
    let (window, len) = (p.every_days * crate::sky::DAY, p.hours * crate::sky::DAY / 24.0);
    let k = (t.max(0.0) / window) as u64;
    // this window's storm, or the next's warning reaching back over its edge
    for k in [k, k + 1] {
        let s = storm_start(seed, k);
        if t >= s && t < s + len {
            return Storm::On(s + len - t);
        }
        if t >= s - p.warn_s && t < s {
            return Storm::Warn(s - t);
        }
    }
    Storm::Calm
}

/// How hard a storm blows now, 0 to 1: up over its first minute and down over its last (the auroras').
pub fn blows(seed: i32, t: f64) -> f64 {
    let Storm::On(left) = storm(seed, t) else { return 0.0 };
    let len = RAD.hours * crate::sky::DAY / 24.0;
    let edge = 60.0f64.min(len / 3.0);
    ((len - left).min(left) / edge).clamp(0.0, 1.0)
}

/// A player's dose, mSv (the server's; saved as the breath), and its harm's clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Dose {
    pub msv: f64,
    pub clock: u32,
}

impl Dose {
    /// `dt` seconds at `rate` mSv/s: it builds, and the body repairs `fade_day` of it a game day.
    pub fn step(&mut self, rate: f64, dt: f64) {
        let k = -(1.0 - RAD.fade_day).ln_same() / crate::sky::DAY;
        self.msv = (self.msv + rate * dt) * (-k * dt).exp_same();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_parses_and_its_ranges_hold() {
        let p = Params::parse(RADIATION_TOML).unwrap();
        assert_eq!(p.surface_msv_day, 1.4);
        assert!(Params::parse(&RADIATION_TOML.replace("fade_day = 0.1", "fade_day = 1.5")).is_err());
        assert!(Params::parse(&RADIATION_TOML.replace("deadly_msv = 4000.0", "deadly_msv = 10.0")).is_err());
        // a threshold that is not a number passed the comparison (`nan <= sick_msv` is false) and no dose ever
        // reached it: it is a rate, length, threshold and time above 0 like the others
        assert!(Params::parse(&RADIATION_TOML.replace("deadly_msv = 4000.0", "deadly_msv = nan")).is_err());
        assert!(Params::parse(&RADIATION_TOML.replace("deadly_msv = 4000.0", "deadly_msv = inf")).is_err());
        assert!(Params::parse(&format!("{RADIATION_TOML}\nglow = 1\n")).unwrap_err().contains("glow"));
    }

    /// The belts by distance (Io's 2.6 radii, Europa's 3.8, Ganymede's 5.5, Callisto's 8): each step in costs far more, a roof of two metres stops
    /// them, a suit's shield most, and a field of the ground's own (Ganymede's) some.
    #[test]
    fn the_belts_thin_out_with_distance_and_a_roof_stops_them() {
        let p = &*RAD;
        let day = |x: f64| belt_at(p, x, p.belt_field) * crate::sky::DAY;
        assert!((day(2.6) - 8000.0).abs() < 1.0 && (1000.0..2000.0).contains(&day(3.8)) && (80.0..200.0).contains(&day(5.5)) && day(8.0) < 10.0, "{} {} {} {}", day(2.6), day(3.8), day(5.5), day(8.0));
        assert!(day(1.5) == day(2.6), "no worse nearer in");
        let io = belt_at(p, 2.6, p.belt_field);
        let day = |r: f64| r * crate::sky::DAY;
        let roof = (-2.0f64 * 270.0 / p.storm_gcm2).exp();
        assert!(day(rate([1.0, roof], false, io, 0.0)) < 141.0, "under two metres of rock only the sky's own is left");
        assert!(day(rate([1.0; 2], false, io, 40.0)) < 0.09 * day(rate([1.0; 2], false, io, 0.0)), "a shielded suit");
        assert!(rate(sky(0.0, 0.5), false, io, 0.0) < 0.52 * rate([1.0; 2], false, io, 0.0));
    }

    /// The open sky on an airless body: the play rate, 140 mSv a game day; a storm 51 times it; air and a field.
    #[test]
    fn the_open_rate_and_what_the_sky_takes() {
        let day = |r: f64| r * crate::sky::DAY;
        assert!((day(rate([1.0; 2], false, 0.0, 0.0)) - 140.0).abs() < 1e-9);
        assert!((day(rate([1.0; 2], true, 0.0, 0.0)) - 140.0 * 51.0).abs() < 1e-6);
        // Terra: 101 kPa over 9.8 m/s2 is 1033 g/cm2 of air, and her field: next to nothing reaches the ground (under
        // the real sea level's cosmic dose, about 1e-3 mSv a day)
        let terra = sky(101_325.0 / 9.81 / 10.0, 1.0);
        assert!(day(rate(terra, true, 0.0, 0.0)) < 0.01, "{terra:?}");
        // Luna: no air, a field of 0.0025: the open rate, a storm all but whole
        let luna = sky(0.0, 0.0025);
        assert!(luna[0] > 0.99 && luna[1] > 0.99, "{luna:?}");
        // a suit's few g/cm2 take a share of a storm
        assert!(rate([1.0; 2], true, 0.0, 5.0) < rate([1.0; 2], true, 0.0, 0.0));
        assert_eq!(rate([1.0; 2], true, 0.0, -50.0), rate([1.0; 2], true, 0.0, 0.0), "nothing worn adds no dose");
    }

    #[test]
    fn the_dose_builds_and_fades() {
        let mut d = Dose::default();
        let r = rate([1.0; 2], false, 0.0, 0.0);
        for _ in 0..1800 {
            d.step(r, 1.0);
        }
        assert!(d.msv > 125.0 && d.msv < 140.0, "a day in the open {}", d.msv);
        let was = d.msv;
        for _ in 0..1800 {
            d.step(0.0, 1.0);
        }
        assert!((d.msv / was - 0.9).abs() < 1e-6, "a day out of it repairs a tenth: {}", d.msv / was);
    }

    /// The schedule is the seed's and the clock's alone: the same twice, one storm a window, its warning first.
    #[test]
    fn a_storm_comes_up_and_dies_down() {
        let (s, len) = (storm_start(4, 1), RAD.hours * crate::sky::DAY / 24.0);
        assert_eq!([s - 1.0, s, s + len / 2.0, s + len + 1.0].map(|t| blows(4, t)), [0.0, 0.0, 1.0, 0.0]);
        assert!(blows(4, s + 10.0) < blows(4, s + 15.0) && blows(4, s + len - 5.0) < 0.5);
    }

    #[test]
    fn storms_are_the_seeds_and_warned() {
        let p = &*RAD;
        let len = p.hours * crate::sky::DAY / 24.0;
        let window = p.every_days * crate::sky::DAY;
        for seed in [1, 7, -12345] {
            for k in 0..20 {
                let s = storm_start(seed, k);
                assert_eq!(s, storm_start(seed, k));
                assert!(s >= k as f64 * window + 0.2 * (window - len) && s + len <= (k + 1) as f64 * window);
                assert_eq!(storm(seed, s - p.warn_s + 1.0), Storm::Warn(p.warn_s - 1.0));
                assert_eq!(storm(seed, s + 10.0), Storm::On(len - 10.0));
                assert_eq!(storm(seed, s + len + 1.0), Storm::Calm);
                assert_eq!(storm(seed, s - p.warn_s - 1.0), Storm::Calm);
            }
        }
        assert_ne!(storm_start(1, 3), storm_start(2, 3), "another seed, another time");
        // about one storm-hours' share of the time on
        let on = (0..20_000).filter(|i| matches!(storm(5, *i as f64 * 9.0), Storm::On(_))).count() as f64 / 20_000.0;
        assert!((on - len / window).abs() < 0.01, "{on}");
    }
}
