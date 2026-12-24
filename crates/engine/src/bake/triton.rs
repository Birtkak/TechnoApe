//! Triton, Neptune's great moon, which circles it backwards: a young, bright world of frozen nitrogen over water ice at
//! -235 C, with next to no craters:
//! - `volcanism`: the **melon skin** (cantaloupe terrain) of its west, dimple beside dimple where warm ice rose through
//!   the crust, crossed by long double ridges; and the smooth plains of its east with frozen lakes in steps;
//! - `ice`: the pink cap of nitrogen frost over its south, and its **geysers** (`geysers`): the sun warms the nitrogen under
//!   the clear ice until it bursts out, and soot it carries falls downwind in long dark streaks.
use super::crusts::{Crust, Order};
use super::land::Rng;
use super::luna;
use super::outer::{at, smooth, Line, Work};
use super::Map;
use crate::geysers::Jet;
use crate::same::Same;
use fastnoise_lite::{CellularDistanceFunction, CellularReturnType, NoiseType};
use glam::DVec3;

pub const CRUST: Crust = Crust {
    name: "triton",
    body: "Triton",
    version: 801,
    kinds: &[("melon skin", [176, 186, 178]), ("nitrogen plain", [214, 206, 196]), ("pink cap", [238, 208, 196]), ("geyser streak", [92, 76, 72]), ("geyser mouth", [58, 48, 50]), ("double ridge", [204, 218, 226])],
    provinces: &[],
    province: |_| 0,
    bake,
};
const MELON: u8 = 0;
const PLAIN: u8 = 1;
const CAP: u8 = 2;
const STREAK: u8 = 3;
pub const MOUTH: u8 = 4;
const DOUBLE: u8 = 5;

/// How far north the cap reaches, as the sine of the latitude.
const CAP_EDGE: f64 = -0.22;
/// Geysers on it, and how wide their mouths are, m.
pub const GEYSERS: usize = 14;
pub const MOUTH_M: f64 = 7.0;

/// One geyser: where its mouth is, and the way its plume blows (a unit direction along the ground).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geyser {
    pub at: DVec3,
    pub wind: DVec3,
    /// How far its streak reaches, m.
    pub long: f64,
}

/// The geysers of Triton in the world of `seed`: by the seed alone, so the server, the client and the bake agree.
pub fn geysers(seed: i32) -> [Geyser; GEYSERS] {
    let mut rng = Rng::new(seed as u32 as u64 ^ 0x5472_6974);
    let mut out: Vec<Geyser> = Vec::new();
    while out.len() < GEYSERS {
        let at = rng.dir();
        if !(-0.86..-0.46).contains(&at.z) || out.iter().any(|g| g.at.dot(at) > 0.955) {
            continue;
        }
        // the wind over the cap blows north-east, a little otherwise at each
        let east = DVec3::Z.cross(at).normalize();
        let a = 0.7 + rng.range(-0.25, 0.25);
        out.push(Geyser { at, wind: (east * a.cos_same() + at.cross(east) * a.sin_same()).normalize(), long: rng.range(110.0, 230.0) });
    }
    out.try_into().unwrap()
}

/// What each of them blows (`geysers`, ADR 0649): 30 s in every 75, its gas some 160 m up and leaning with the wind. The real ones'
/// plumes stand 8 km high; a world a five-hundredth as wide has them this much lower.
pub fn jets(seed: i32) -> Vec<Jet> {
    let mut rng = Rng::new(seed as u32 as u64 ^ 0x6a65_7473);
    geysers(seed).map(|g| Jet { mouth: g.at, foot: 0.0, wind: g.wind, lean: 0.06, wide: 6.5, flare: 0.12, high: rng.range(130.0, 190.0), speed: rng.range(24.0, 30.0), period: 75.0, blow: 30.0, phase: rng.range(0.0, 75.0) }).to_vec()
}

fn bake(o: &Order) -> Map {
    let mut w = Work::new(o, CRUST.version, 36.0, 9.0);
    let r = w.r;
    // the dimples: a cell of noise each, its middle low and its edge a ridge
    let mut dimple = luna::noise(o.seed, 0x401, 1.0 / 52.0, 1);
    dimple.set_noise_type(Some(NoiseType::Cellular));
    dimple.set_fractal_type(None);
    dimple.set_cellular_distance_function(Some(CellularDistanceFunction::Euclidean));
    dimple.set_cellular_return_type(Some(CellularReturnType::Distance2Sub));
    let (bend, wide) = (luna::noise(o.seed, 0x402, 1.0 / 70.0, 3), luna::noise(o.seed, 0x403, 1.0 / 420.0, 2));
    w.each(|d, h, k| {
        let p = d * r;
        let west = smooth(-0.1, 0.12, -d.x + 0.35 * at(&wide, p));
        let bent = p + DVec3::new(at(&bend, p), at(&bend, p + 300.0), at(&bend, p + 600.0)) * 14.0;
        let inner = smooth(0.02, 0.5, at(&dimple, bent) + 1.0);
        let base = 34.0 + 0.8 * (*h as f64 - 36.0);
        let melon = base + 9.0 - 17.0 * inner + 2.0 * at(&bend, p * 3.0);
        let plain = 30.0 + 0.35 * (*h as f64 - 36.0) + 1.0 * at(&bend, p);
        *h = (melon * west + plain * (1.0 - west)) as f32;
        *k = if west > 0.5 { MELON } else { PLAIN };
    });
    // frozen lakes in steps on the plains
    let mut lakes: Vec<DVec3> = Vec::new();
    while lakes.len() < 6 {
        let c = w.rng.dir();
        if c.x > 0.35 && c.z > -0.05 && lakes.iter().all(|l| l.dot(c) < 0.9) {
            lakes.push(c);
        }
    }
    for c in lakes {
        let half = w.rng.range(60.0, 115.0);
        w.near(c, 1.5 * half / r, |d, a, h, k| {
            let x = a * r / half * (1.0 + 0.3 * at(&bend, d * r));
            for (edge, level) in [(1.0, 22.0), (0.78, 14.0), (0.55, 7.0)] {
                let t = smooth(edge, edge - 0.05, x);
                *h = (*h as f64 * (1.0 - t) + level * t) as f32;
            }
            if x < 1.0 {
                *k = PLAIN;
            }
        });
    }
    // the double ridges, over everything but the cap
    for _ in 0..9 {
        let len = w.rng.range(0.9, 2.2);
        let line = Line::any(&mut w.rng, len);
        w.each(|d, h, k| {
            let Some((side, along)) = line.at(d, 50.0 / r) else { return };
            let ends = smooth(0.0, 0.05, along) * smooth(1.0, 0.95, along);
            let u = (side * r + 12.0 * at(&bend, d * r * 0.5)).abs();
            // two crests 10 m out from a trough
            let up = (1.0 - (u - 10.0).abs() / 9.0).max(0.0);
            *h += (ends * (12.0 * up - 5.0 * (1.0 - u / 6.0).max(0.0))) as f32;
            if u < 17.0 && ends > 0.3 {
                *k = DOUBLE;
            }
        });
    }
    w.craters(0.03 * o.age, (10.0, 0.05), 0.0, 0.0, None);
    // the cap: deep frost that evens the ground out, its edge ragged
    w.each(|d, h, k| {
        let p = d * r;
        let t = smooth(0.0, 0.07, CAP_EDGE - d.z + 0.16 * at(&bend, p) + 0.1 * at(&wide, p));
        if t > 0.0 {
            let frost = 44.0 + 6.0 * at(&wide, p) + 2.5 * at(&bend, p);
            *h = (*h as f64 * (1.0 - 0.85 * t) + 0.85 * t * frost) as f32;
            if t > 0.5 {
                *k = CAP;
            }
        }
    });
    for g in geysers(o.seed) {
        let across = g.at.cross(g.wind);
        let level = w.land.h[w.land.g.locate(g.at) as usize] as f64;
        w.near(g.at, 1.05 * g.long / r, |d, a, h, k| {
            let v = d - g.at;
            let (along, side, dist) = (v.dot(g.wind) * r, v.dot(across) * r, a * r);
            // a low mound with a pit in it
            let mound = 5.0 * (1.0 - dist / 34.0).max(0.0);
            let flat = smooth(40.0, 20.0, dist);
            *h = (*h as f64 * (1.0 - flat) + level * flat + mound) as f32;
            let pit = smooth(MOUTH_M + 1.5, MOUTH_M - 1.5, dist);
            *h -= (13.0 * pit) as f32;
            // its soot, a fan downwind: thick near the mouth, ragged to the end
            let t = along / g.long;
            let fan = 9.0 + 0.24 * along;
            if dist < 14.0 || (0.0..1.0).contains(&t) && side.abs() < fan * (1.0 - 0.5 * t) && at(&bend, d * r * 2.0) + 0.5 + 0.7 * smooth(0.55, 0.3, t) > t {
                *k = STREAK;
            }
            if dist < MOUTH_M {
                *k = MOUTH;
            }
        });
    }
    w.finish(CRUST.version)
}

#[cfg(test)]
mod tests {
    use super::super::crusts::first;
    use super::super::grid::Grid;
    use super::super::Stage;
    use super::*;

    /// The map has what the real one is known for, on two seeds: dimpled ground in the west, plains in the east, a cap over
    /// the south and nowhere else, few craters; every geyser's mouth a pit in the cap, its streak downwind of it alone.
    #[test]
    fn triton_has_its_melon_skin_its_cap_and_its_geysers() {
        for seed in [1, 2] {
            let m = bake(&Order { stages: &[Stage::Crust, Stage::Impacts, Stage::Volcanism, Stage::Ice], seed, n: 1312, age: 1.0, high: 0.0, version: CRUST.version });
            let g = Grid::new(m.m as usize, m.radius());
            let kind = |d: DVec3| m.biome[g.locate(d) as usize] - first(CRUST.version);
            let h = |d: DVec3| m.h[g.locate(d) as usize];
            let share: Vec<f64> = (0..6).map(|k| m.biome.iter().filter(|&&b| b == first(CRUST.version) + k).count() as f64 / m.biome.len() as f64).collect();
            eprintln!("seed {seed}: {share:.4?}");
            assert!(share.iter().all(|&s| s > 0.0) && share[MELON as usize] > 0.2 && share[PLAIN as usize] > 0.15 && share[CAP as usize] > 0.2, "{share:?}");
            assert!((0..g.n() as u32).filter(|&c| m.biome[c as usize] == first(CRUST.version) + CAP).all(|c| g.d(c).z < 0.1), "a cap in the south");
            for v in geysers(seed) {
                assert_eq!(kind(v.at), MOUTH);
                let to = |m_: f64| (v.at + v.wind * (m_ / m.radius())).normalize();
                assert!(h(to(16.0)) - h(v.at) > 7.0, "its mouth is a pit: {} against {}", h(v.at), h(to(16.0)));
                assert_eq!((kind(to(30.0)), kind(to(-40.0))), (STREAK, CAP), "soot downwind alone");
            }
            assert_eq!(geysers(seed), geysers(seed));
        }
    }
}
