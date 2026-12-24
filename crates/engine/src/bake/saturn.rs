//! Saturn's six airless round moons, each an entry of `bake::crusts` with the look the real one is known by: all water ice hard as
//! rock, small, with the great ringed planet in their sky:
//! - **Mimas**: one crater a third as wide as the moon, a peak in its middle;
//! - **Enceladus**: the whitest world there is, under snow from its own jets: old craters in the north, plains creased and cracked
//!   round the middle, and at the south pole four deep warm cracks (the tiger stripes) that blow the sea under the ice
//!   out into space (`jets`, `geysers`);
//! - **Tethys**: a crater so wide its floor bulges out again, and a canyon three quarters of the way round;
//! - **Dione**: old plains on one side, on the other a net of bright cliffs;
//! - **Rhea**: craters on craters, two great old basins and one young crater whose rays cross a quarter of the moon;
//! - **Iapetus**: one half black, one half white, and along the equator of the black one a wall of mountains.
//!
//! The relief is exaggerated as every small world's is (ADR 0060).
use super::crusts::{Crust, Order};
use super::land::Rng;
use super::luna::{self, Crater};
use super::outer::{at, smooth, Line, Work};
use super::Map;
use crate::geysers::Jet;
use crate::same::Same;
use glam::DVec3;
use std::f64::consts::TAU;

const fn plain(_: usize) -> usize {
    0
}

pub const MIMAS: Crust = Crust { name: "mimas", body: "Mimas", version: 711, kinds: &[("mimas plain", [176, 176, 178]), ("herschel floor", [206, 208, 212])], provinces: &[], province: plain, bake: mimas };
pub const ENCELADUS: Crust = Crust {
    name: "enceladus",
    body: "Enceladus",
    version: 721,
    kinds: &[("enceladus old ground", [226, 232, 238]), ("creased plain", [240, 244, 248]), ("jet snow", [252, 253, 255]), ("tiger stripe", [130, 184, 204]), ("jet mouth", [84, 150, 184])],
    provinces: &[],
    province: plain,
    bake: enceladus,
};
pub const TETHYS: Crust = Crust { name: "tethys", body: "Tethys", version: 731, kinds: &[("tethys plain", [214, 212, 206]), ("odysseus floor", [226, 226, 222]), ("ithaca chasma", [188, 190, 194])], provinces: &[], province: plain, bake: tethys };
pub const DIONE: Crust = Crust { name: "dione", body: "Dione", version: 741, kinds: &[("dione plain", [178, 176, 174]), ("dione dark plain", [140, 136, 132]), ("bright cliffs", [236, 242, 248])], provinces: &[], province: plain, bake: dione };
pub const RHEA: Crust = Crust { name: "rhea", body: "Rhea", version: 752, kinds: &[("rhea plain", [168, 164, 160]), ("rhea old basin", [184, 180, 174]), ("rhea bright rays", [232, 236, 240])], provinces: &[], province: plain, bake: rhea };
/// Rhea's maps before `world::LANDMARKS`: without her cliffs and the blue splashes.
pub const RHEA_BEFORE: u32 = 751;
pub const IAPETUS: Crust = Crust { name: "iapetus", body: "Iapetus", version: 761, kinds: &[("iapetus bright ice", [222, 216, 206]), ("iapetus dark ground", [62, 48, 38]), ("equator wall", [96, 78, 64])], provinces: &[], province: plain, bake: iapetus };

/// A crater wide for its moon: `half` rad to its rim, its floor `deep` m down and pushed out again by `bulge` m, its `rim` and the
/// mountains in its middle `peak` m high. Its inside is ground of kind `kind`.
struct Giant {
    c: DVec3,
    half: f64,
    deep: f64,
    bulge: f64,
    rim: f64,
    peak: f64,
    kind: u8,
}

fn giant(w: &mut Work, g: Giant) {
    let r = w.r;
    let (ragged, rock) = (luna::noise(w.seed, 0x311, 1.0 / 120.0, 3), luna::noise(w.seed, 0x312, 1.0 / 26.0, 3));
    w.near(g.c, 1.9 * g.half, |d, a, h, k| {
        let p = d * r;
        let x = a / g.half * (1.0 + 0.07 * at(&ragged, p));
        let old = *h as f64;
        let level = 40.0 + 0.25 * (old - 40.0);
        // (walls in two steps, as a wide crater's slump)
        let wall = 0.55 * smooth(0.72, 0.83, x) + 0.45 * smooth(0.9, 1.0, x);
        let inside = level - g.deep * (1.0 - wall) + g.bulge * (1.0 - smooth(0.0, 0.7, x));
        let peak = g.peak * (1.0 - smooth(0.0, 0.2, x * (1.0 + 0.35 * at(&rock, p)))) * (0.75 + 0.5 * at(&rock, p * 1.7).abs());
        let rim = g.rim * smooth(0.88, 1.0, x) * (1.0 - smooth(1.0, 1.85, x)) * (1.0 + 0.6 * at(&ragged, p * 2.0));
        let t = smooth(1.05, 0.95, x);
        *h = (t * (inside + peak) + (1.0 - t) * old + rim) as f32;
        if x < 0.86 {
            *k = g.kind;
        }
    });
}

fn mimas(o: &Order) -> Map {
    let mut w = Work::new(o, MIMAS.version, 40.0, 11.0);
    w.craters(1.1 * o.age, (8.0, 0.24), 0.0, 0.0, None);
    // Herschel, on the equator: 139 km on a moon of 396
    let c = DVec3::new(0.6, 0.8, 0.02).normalize();
    let deep = 0.085 * w.r;
    giant(&mut w, Giant { c, half: 0.35, deep, bulge: 0.0, rim: 0.3 * deep, peak: 0.62 * deep, kind: 1 });
    w.craters(0.07 * o.age, (7.0, 0.06), 0.0, 0.0, None);
    w.finish(MIMAS.version)
}

fn tethys(o: &Order) -> Map {
    let mut w = Work::new(o, TETHYS.version, 42.0, 11.0);
    w.craters(0.85 * o.age, (8.0, 0.2), 0.0, 0.0, None);
    // Odysseus: two fifths of the moon wide, its floor long since pushed back out to the moon's own round
    let c = DVec3::new(-0.35, 0.8, 0.48).normalize();
    giant(&mut w, Giant { c, half: 0.4, deep: 46.0, bulge: 22.0, rim: 17.0, peak: 40.0, kind: 1 });
    // Ithaca: a quarter turn from it all the way round, three quarters of the circle, a smaller one beside it
    let a = c.any_orthonormal_vector();
    w.canyon(&Line::new(a, c.cross(a), 0.75 * TAU), 62.0, 58.0, 2, 2);
    let b = (a * 0.985 - c * 0.17).normalize();
    w.canyon(&Line::new(b, c.cross(b), 0.4 * TAU), 20.0, 30.0, 2, 2);
    w.craters(0.1 * o.age, (8.0, 0.07), 0.0, 0.0, None);
    w.finish(TETHYS.version)
}

/// A cliff along `line`, a drop of `drop` m to its one side, where the ground comes back up slowly over `back_m` m; its face is of `kind`.
fn scarp(w: &mut Work, line: &Line, drop: f64, back_m: f64, kind: u8) {
    let bend = luna::noise(w.seed, 0x322, 1.0 / 140.0, 3);
    let r = w.r;
    w.each(|d, h, k| {
        let Some((side, along)) = line.at(d, 1.2 * back_m / r) else { return };
        let ends = smooth(0.0, 0.25, along) * smooth(1.0, 0.75, along);
        // metres to the low side of the cliff's foot; behind its edge the ground comes back up slowly
        let u = side * r + 30.0 * at(&bend, d * r);
        let fall = smooth(-11.0, 5.0, u) * (1.0 - smooth(0.15 * back_m, back_m, u));
        // (where cliffs cross, the lower ground gives less: never as deep as the clamp)
        *h -= (drop * ends * fall * smooth(-50.0, 0.0, *h as f64)) as f32;
        if ends > 0.2 && (-12.0..9.0).contains(&u) {
            *k = kind;
        }
    });
}

fn dione(o: &Order) -> Map {
    let mut w = Work::new(o, DIONE.version, 42.0, 12.0);
    w.craters(0.9 * o.age, (8.0, 0.2), 0.0, 0.0, None);
    // the side that looks back along its way: darker, and torn into a net of cliffs, each a drop of clean ice
    let back = DVec3::new(0.2, -0.97, 0.1).normalize();
    let edge = luna::noise(o.seed, 0x321, 1.0 / 380.0, 3);
    let r = w.r;
    w.each(|d, _, k| {
        if d.dot(back) + 0.35 * at(&edge, d * r) > 0.25 {
            *k = 1;
        }
    });
    for k in 0..15 {
        let from = (back + w.rng.dir() * 0.75).normalize();
        // (most run about north and south, some across them)
        let way = if k % 4 == 3 { from.cross(DVec3::Z) } else { DVec3::Z + w.rng.dir() * 0.5 };
        let line = Line::new(from, way, w.rng.range(0.6, 1.5));
        let (drop, back_m) = (w.rng.range(24.0, 52.0), w.rng.range(90.0, 170.0));
        scarp(&mut w, &line, drop, back_m, 2);
    }
    w.craters(0.07 * o.age, (8.0, 0.06), 0.0, 0.0, None);
    w.finish(DIONE.version)
}

fn rhea(o: &Order) -> Map {
    let mut w = Work::new(o, RHEA_BEFORE, 44.0, 14.0);
    let r = w.r;
    for (c, d) in [(DVec3::new(0.3, -0.75, 0.58), 0.5), (DVec3::new(-0.6, -0.7, 0.4), 0.62)] {
        let c = c.normalize();
        w.land.stamp(&mut Crater::new(c, d * r, 0.2, true, false), &[], false);
        w.near(c, 0.43 * d, |_, _, _, k| *k = 1);
    }
    w.craters(1.25 * o.age, (8.0, 0.2), 0.0, 0.0, None);
    // Inktomi, the splat: young, its rays far over the old ground
    let c = DVec3::new(0.75, 0.6, -0.24).normalize();
    let d = 0.085 * r;
    w.land.stamp(&mut Crater::new(c, d, 1.0, false, false), &[], false);
    w.rays(c, 0.5 * d, 2);
    w.rays(c, 0.62 * d, 2);
    if o.version > RHEA_BEFORE {
        // the side that looks back: bright cliffs in a few long bands, as on Dione
        let back = DVec3::new(0.25, -0.95, -0.1).normalize();
        for _ in 0..7 {
            let from = (back + w.rng.dir() * 0.6).normalize();
            let line = Line::new(from, DVec3::Z + w.rng.dir() * 0.45, w.rng.range(0.6, 1.3));
            let (drop, behind) = (w.rng.range(22.0, 44.0), w.rng.range(110.0, 190.0));
            scarp(&mut w, &line, drop, behind, 2);
        }
        // the splashes: where bits of an old ring came down, a line of patches of bared blue ice along the equator
        for k in 0..46 {
            let a = TAU * (k as f64 + w.rng.range(-0.4, 0.4)) / 46.0;
            let c = DVec3::new(a.cos_same(), a.sin_same(), w.rng.range(-0.02, 0.02)).normalize();
            let wide = w.rng.range(9.0, 26.0);
            w.land.stamp(&mut Crater::new(c, wide, 0.9, false, false), &[], false);
            w.rays(c, 0.32 * wide, 2);
        }
    }
    w.finish(o.version)
}

fn iapetus(o: &Order) -> Map {
    let mut w = Work::new(o, IAPETUS.version, 42.0, 14.0);
    let r = w.r;
    for (c, d) in [(DVec3::new(0.35, 0.9, 0.3), 0.55), (DVec3::new(-0.8, 0.3, -0.5), 0.42)] {
        w.land.stamp(&mut Crater::new(c.normalize(), d * r, 0.3, true, false), &[], false);
    }
    w.craters(1.0 * o.age, (8.0, 0.2), 0.0, 0.0, None);
    // the wall: along the equator of the dark side, steep, its crest broken into peaks and in two or three places gone
    let front = DVec3::Y;
    let (peaks, broad) = (luna::noise(o.seed, 0x331, 1.0 / 90.0, 3), luna::noise(o.seed, 0x332, 1.0 / 420.0, 2));
    let high = 0.085 * r;
    w.each(|d, h, k| {
        let p = d * r;
        let along = d.x.atan2_same(d.y).abs();
        let side = (d.z.asin_same() * r + 14.0 * at(&broad, p)).abs() / 66.0;
        let ends = smooth(1.45, 1.15, along);
        let crest = ends * smooth(-0.55, -0.3, at(&broad, p * 1.3)) * (0.78 + 0.45 * at(&peaks, p));
        let up = (1.0 - side).max(0.0);
        *h += (high * crest * up * (0.6 + 0.4 * up)) as f32;
        if crest * up > 0.12 {
            *k = 2;
        }
    });
    // the dark: dust the moon runs into on the side that goes ahead. It lies on what the sun warms, so it ends in ragged spots
    // (first on the low ground), and leaves the poles white
    let spots = luna::noise(o.seed, 0x333, 1.0 / 55.0, 3);
    w.each(|d, h, k| {
        let p = d * r;
        let dark = d.dot(front) + 0.25 * at(&broad, p) - 1.1 * smooth(0.55, 0.95, d.z.abs()) + 0.45 * at(&spots, p) - 0.004 * (*h as f64 - 42.0);
        if dark > 0.12 && *k == 0 {
            *k = 1;
        } else if dark <= 0.12 && *k == 2 {
            *k = 0;
        }
    });
    w.finish(IAPETUS.version)
}

/// Enceladus's tiger stripes: how far each lies from the pole's middle one, rad, and how long it is.
const STRIPES: [(f64, f64); 4] = [(-0.21, 0.42), (-0.07, 0.58), (0.07, 0.62), (0.21, 0.5)];
/// The south's own ground reaches this far from the pole, rad.
const SOUTH: f64 = 0.62;
/// How wide a jet's mouth is, m.
const MOUTH_M: f64 = 6.0;

/// The stripes of a seed: arcs side by side over the south pole.
fn stripes(seed: i32) -> [Line; 4] {
    let a = Rng::new(seed as u32 as u64 ^ 0x7469_6772).range(0.0, TAU);
    let (way, side) = (DVec3::new(a.cos_same(), a.sin_same(), 0.0), DVec3::new(-a.sin_same(), a.cos_same(), 0.0));
    STRIPES.map(|(off, len)| {
        let mid = (DVec3::NEG_Z + side * off.tan_same()).normalize();
        let from = (mid * (0.5 * len).cos_same() - way * (0.5 * len).sin_same()).normalize();
        Line::new(from, way, len)
    })
}

/// What blows out of them (`geysers`): three jets a stripe, by the seed alone. They blow for most of the time, higher than on any other
/// world: the sea under the ice boils off straight into space.
pub fn jets(seed: i32) -> Vec<Jet> {
    let mut rng = Rng::new(seed as u32 as u64 ^ 0x656e_6365);
    let mut out = Vec::new();
    for line in stripes(seed) {
        for k in 0..3 {
            let mouth = line.point((k as f64 + rng.range(0.3, 0.7)) / 3.0);
            let wind = (mouth.cross(DVec3::Z).normalize_or(DVec3::X) + rng.dir() * 0.6).cross(mouth).normalize();
            out.push(Jet { mouth, foot: 0.0, wind, lean: rng.range(-0.12, 0.12), wide: 5.0, flare: 0.075, high: rng.range(260.0, 380.0), speed: rng.range(30.0, 36.0), period: 90.0, blow: 62.0, phase: rng.range(0.0, 90.0) });
        }
    }
    out
}

fn enceladus(o: &Order) -> Map {
    let mut w = Work::new(o, ENCELADUS.version, 40.0, 8.0);
    let r = w.r;
    w.craters(0.7 * o.age, (9.0, 0.2), 0.0, 0.0, None);
    let (edge, crease, sway, small) = (luna::noise(o.seed, 0x341, 1.0 / 260.0, 3), luna::noise(o.seed, 0x342, 1.0 / 64.0, 2), luna::noise(o.seed, 0x343, 1.0 / 190.0, 2), luna::noise(o.seed, 0x344, 1.0 / 30.0, 2));
    // the young plains: round the middle on two sides, the old craters drowned, long creases and cracks side by side
    w.each(|d, h, k| {
        let p = d * r;
        let young = smooth(0.0, 0.14, d.y.abs() - 0.52 + 0.45 * at(&edge, p)) * smooth(0.62, 0.45, d.z);
        if young > 0.0 {
            let s = (d.z * r + 0.55 * d.x * r + 44.0 * at(&sway, p)) / 27.0;
            let ridge = 1.0 - (std::f64::consts::PI * s).sin_same().abs();
            let crack = 1.0 - smooth(0.03, 0.10, at(&crease, p).abs());
            let v = 36.0 + 6.0 * at(&sway, p * 0.7) + 7.5 * ridge * ridge - 9.0 * crack;
            *h = (*h as f64 * (1.0 - young) + v * young) as f32;
            if young > 0.5 {
                *k = 1;
            }
        }
    });
    // the south: low ground under fresh snow, a bent wall of ridges round it
    let lines = stripes(o.seed);
    w.each(|d, h, k| {
        let p = d * r;
        let x = (-d.z).clamp(-1.0, 1.0).acos_same() / SOUTH + 0.2 * at(&edge, p);
        if x < 1.35 {
            let floor = 22.0 + 3.0 * at(&sway, p) + 1.6 * at(&small, p);
            let wall = 26.0 * smooth(0.84, 1.02, x) * (1.0 - smooth(1.02, 1.32, x)) * (0.75 + 0.6 * at(&crease, p).abs());
            let t = 1.0 - smooth(0.85, 1.05, x);
            *h = (*h as f64 * (1.0 - t) + floor * t + wall) as f32;
            if x < 1.12 {
                *k = 2;
            }
        }
        // the stripes: a crack 30 m deep between two ridges
        for l in &lines {
            let Some((side, along)) = l.at(d, 75.0 / r) else { continue };
            let ends = smooth(0.0, 0.12, along) * smooth(1.0, 0.88, along);
            let u = (side * r + 7.0 * at(&crease, p)).abs();
            *h += (ends * (15.0 * smooth(12.0, 21.0, u) * (1.0 - smooth(21.0, 58.0, u)) - 31.0 * (1.0 - smooth(8.0, 17.0, u)))) as f32;
            if u < 15.0 && ends > 0.3 {
                *k = 3;
            }
        }
    });
    for j in jets(o.seed) {
        let m = w.land.h[w.land.g.locate(j.mouth) as usize];
        w.near(j.mouth, 2.4 * MOUTH_M / r, |_, a, h, k| {
            let x = a * r / MOUTH_M;
            let t = 1.0 - smooth(1.0, 2.2, x);
            *h = *h * (1.0 - t as f32) + (m - 3.0) * t as f32;
            if x < 1.5 {
                *k = 4;
            }
        });
    }
    w.finish(ENCELADUS.version)
}

#[cfg(test)]
mod tests {
    use super::super::crusts::first;
    use super::super::Stage;
    use super::*;

    /// Each moon has what makes it that moon, on two seeds: every kind on it, and its landmark as high or as deep as it is told of.
    #[test]
    fn each_moon_has_its_landmark() {
        for seed in [1, 2] {
            for (c, n) in [(&MIMAS, 768), (&ENCELADUS, 960), (&TETHYS, 1536), (&DIONE, 1600), (&RHEA, 2176), (&IAPETUS, 2112)] {
                let m = (c.bake)(&Order { stages: &[Stage::Crust, Stage::Impacts, Stage::Ice], seed, n, age: 1.0, high: 0.0, version: c.version });
                let share: Vec<f64> = (0..c.kinds.len()).map(|k| m.biome.iter().filter(|&&b| b == first(c.version) + k as u8).count() as f64 / m.biome.len() as f64).collect();
                let of = |k: u8| m.h.iter().zip(&m.biome).filter(|h| *h.1 == first(c.version) + k).map(|h| *h.0 as f64).collect::<Vec<_>>();
                let mean = |k: u8| of(k).iter().sum::<f64>() / of(k).len() as f64;
                let (lo, hi) = m.h.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
                eprintln!("{} seed {seed} r {:.0}: {share:.3?}, means {:.0?}, {lo:.0} to {hi:.0}", c.name, m.radius(), (0..c.kinds.len()).map(|k| mean(k as u8)).collect::<Vec<_>>());
                assert!(share.iter().all(|&s| s > 0.0003), "{}: {share:?}", c.name);
                assert!(lo > -55.0 && hi < 370.0, "{}: none held by the clamp", c.name);
                match c.name {
                    "mimas" => assert!((0.015..0.05).contains(&share[1]) && mean(0) - mean(1) > 20.0),
                    "enceladus" => assert!(mean(2) - mean(3) > 12.0, "the stripes lie deep"),
                    "tethys" => assert!(mean(0) - mean(2) > 22.0 && share[2] > 0.03),
                    "dione" => assert!((0.2..0.5).contains(&share[1]) && share[2] > 0.015),
                    "rhea" => assert!(share[2] < 0.06),
                    _ => assert!((0.25..0.5).contains(&share[1]) && of(2).iter().fold(f64::MIN, |a, &b| a.max(b)) > mean(1) + 80.0, "black, white and its wall"),
                }
            }
        }
    }

    /// Enceladus's jets stand in its stripes round the south pole, apart from each other.
    #[test]
    fn the_jets_stand_in_the_stripes() {
        for seed in 0..20 {
            let j = jets(seed);
            assert_eq!(j.len(), 12);
            for (i, a) in j.iter().enumerate() {
                assert!((-a.mouth.z).acos() < 0.5 && a.wind.dot(a.mouth).abs() < 1e-9);
                assert!(j[..i].iter().all(|b| b.mouth.dot(a.mouth).acos() > 0.04), "seed {seed}");
            }
        }
    }
}
