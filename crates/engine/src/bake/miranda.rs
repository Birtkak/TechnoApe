//! Miranda, the smallest round moon of Uranus, which looks put together from pieces that do not fit, as the real one does:
//! - `impacts`: old, rolling ground with worn craters;
//! - `volcanism`: three **coronae**, wide ovals where ice welled up and the ground cracked round it in bands, dark and
//!   bright, ridge and groove, one of them with corners and a bright chevron; and the **great cliff** (Verona Rupes, the
//!   highest known anywhere): the crust broke in two, one side rose, and the edge stands some 300 m sheer over a rift, on
//!   a moon of half a kilometre in radius. A stone dropped from it falls for half a minute;
//! - `ice`: frost with ammonia in it, in the rift's floor.
//!
//! Its resource is **ammonia ice**, in the ice that welled up: lenses under the coronae (`data/minerals.toml`).
use super::crusts::{Crust, Order};
use super::luna;
use super::outer::{at, smooth, Line, Work};
use super::Map;
use crate::same::Same;
use glam::DVec3;

pub const CRUST: Crust = Crust {
    name: "miranda",
    body: "Miranda",
    version: 811,
    kinds: &[("miranda old ground", [150, 150, 152]), ("corona ridge", [214, 216, 218]), ("corona groove", [98, 98, 104]), ("great cliff", [236, 240, 244]), ("ammonia frost", [186, 214, 204])],
    provinces: &[("miranda crust", [160.0, 160.0, 165.0]), ("corona ice", [120.0, 190.0, 170.0])],
    province: |k| matches!(k as u8, RIDGE | GROOVE) as usize,
    bake,
};
const RIDGE: u8 = 1;
const GROOVE: u8 = 2;
const CLIFF: u8 = 3;
const FROST: u8 = 4;

/// The cliff's edge over the datum and the rift's floor, m.
const EDGE: f64 = 318.0;
const FLOOR: f64 = -22.0;

/// The coronae: their middles, how wide (radians to the edge), and whether it is the one with corners.
fn coronae() -> [(DVec3, f64, bool); 3] {
    [(DVec3::new(0.25, 0.1, -1.0).normalize(), 0.50, true), (DVec3::new(0.35, 0.95, -0.15).normalize(), 0.60, false), (DVec3::new(-0.45, -0.85, -0.1).normalize(), 0.52, false)]
}
/// The great cliff's line: the ground on its `side` is the high one.
fn cliff() -> Line {
    Line::new(DVec3::new(0.93, 0.05, -0.62).normalize(), DVec3::new(0.35, -0.55, 0.62).normalize(), 1.8)
}

fn bake(o: &Order) -> Map {
    let mut w = Work::new(o, CRUST.version, 34.0, 16.0);
    w.craters(0.9 * o.age, (8.0, 0.24), 0.0, 0.0, None);
    // (old and worn: something soft has snowed on it)
    let r = w.r;
    let bend = luna::noise(o.seed, 0x311, 1.0 / 120.0, 2);
    for (c, wide, corners) in coronae() {
        let (e1, e2) = (c.any_orthonormal_vector(), c.cross(c.any_orthonormal_vector()));
        w.near(c, 1.5 * wide, |d, a, h, k| {
            let v = d - c;
            let phi = v.dot(e2).atan2_same(v.dot(e1));
            // an oval; or a box with round corners
            let shape = if corners { let (s, c) = (phi.sin_same().abs(), phi.cos_same().abs()); 0.86 / (s.powi_same(6) + c.powi_same(6)).powf_same(1.0 / 6.0).max(0.5) } else { 1.0 + 0.16 * (2.0 * phi).cos_same() };
            let x = a / (wide * shape) + 0.05 * at(&bend, d * r);
            if x >= 1.0 {
                return;
            }
            // bands round the middle, each a tilted block of crust: steep to the outside
            let band = x * wide * r / 24.0;
            let t = band.fract();
            let steep = if t < 0.8 { t / 0.8 } else { 1.0 - (t - 0.8) / 0.2 };
            let outer = smooth(0.30, 0.45, x) * smooth(1.0, 0.93, x);
            let level = 24.0 + 0.25 * (*h as f64 - 34.0);
            let new = level + outer * (14.0 * steep - 6.0) + (1.0 - smooth(0.0, 0.4, x)) * 7.0 * (3.0 * at(&bend, d * r * 5.0)).clamp(-1.0, 1.0);
            let w = smooth(1.0, 0.94, x);
            *h = ((1.0 - w) * *h as f64 + w * new) as f32;
            // the chevron: two bright bars that meet in the middle of the cornered one
            let (px, py) = (a * phi.cos_same() / wide, a * phi.sin_same() / wide);
            let bright = if corners && x < 0.62 { ((px + 0.25 - 0.9 * py.abs()).abs() < 0.12) && px < 0.45 } else { (band as i64).rem_euclid(3) == 0 || x < 0.12 };
            *k = if bright { RIDGE } else { GROOVE };
        });
    }
    // the great cliff: the crust lifts toward the break over half a kilometre, then falls sheer into the rift
    let line = cliff();
    let ragged = luna::noise(o.seed, 0x312, 1.0 / 46.0, 3);
    w.each(|d, h, k| {
        let Some((side, along)) = line.at(d, 0.98) else { return };
        let ends = smooth(0.0, 0.42, along) * smooth(1.0, 0.58, along);
        if ends <= 0.0 {
            return;
        }
        let back = side * r + 20.0 * at(&ragged, d * r) + 5.0 * at(&ragged, d * r * 4.0);
        let old = *h as f64;
        // the high side
        let up = smooth(-3.0, 4.0, back) * (1.0 - smooth(0.0, 460.0, back)).powf_same(1.15);
        // the rift under it, and its low far wall
        let down = smooth(5.0, -2.0, back) * smooth(-150.0, -100.0, back);
        let mut new = old + up * (EDGE - 34.0) * ends;
        new += down * ends * (FLOOR + 0.12 * (old - 34.0) - old);
        // blocks fallen from it lie at its foot
        let foot = smooth(-46.0, -6.0, back) * smooth(4.0, -2.0, back);
        new += foot * ends * (9.0 + 26.0 * at(&ragged, d * r * 2.0).abs());
        *h = new as f32;
        if ends > 0.12 {
            if (-7.0..9.0).contains(&back) {
                *k = CLIFF;
            } else if (-112.0..-7.0).contains(&back) && at(&ragged, d * r) > -0.25 {
                *k = FROST;
            }
        }
    });
    w.craters(0.05 * o.age, (8.0, 0.08), 0.0, 0.0, None);
    w.finish(CRUST.version)
}

#[cfg(test)]
mod tests {
    use super::super::crusts::first;
    use super::super::grid::Grid;
    use super::super::Stage;
    use super::*;

    /// The map has what the real moon is known for, on two seeds: three banded coronae, and a cliff whose edge stands
    /// 200 m or more over the ground 24 m away from it, along a good part of its length.
    #[test]
    fn miranda_has_its_coronae_and_its_great_cliff() {
        for seed in [1, 2] {
            let m = bake(&Order { stages: &[Stage::Crust, Stage::Impacts, Stage::Volcanism, Stage::Ice], seed, n: 768, age: 1.0, high: 0.0, version: CRUST.version });
            let g = Grid::bare(m.m as usize, m.radius());
            let kind = |d: DVec3| m.biome[g.locate(d) as usize] - first(CRUST.version);
            let share: Vec<f64> = (0..5).map(|k| m.biome.iter().filter(|&&b| b == first(CRUST.version) + k).count() as f64 / m.biome.len() as f64).collect();
            eprintln!("seed {seed}: {share:.3?}");
            assert!(share.iter().all(|&s| s > 0.002) && share[0] > 0.4, "{share:?}");
            for (c, wide, _) in coronae() {
                let e = c.any_orthonormal_vector();
                let bands: std::collections::BTreeSet<u8> = (0..60).map(|k| kind((c + e * (wide * 0.8 * k as f64 / 60.0).tan()).normalize())).collect();
                assert!(bands.contains(&RIDGE) && bands.contains(&GROOVE), "bands at {c}: {bands:?}");
            }
            let line = cliff();
            let mut drops: Vec<f32> = (0..41)
                .map(|k| {
                    let p = line.point(0.35 + 0.3 * k as f64 / 40.0);
                    let side = line.point(0.0).cross(line.point(0.4)).normalize();
                    // (the edge wanders: the steepest 24 m across it)
                    let h: Vec<f32> = (-30..=30).map(|m_| m.h[g.locate((p + side * (m_ as f64 * 2.0 / m.radius())).normalize()) as usize]).collect();
                    h.windows(13).map(|w| w[12] - w[0]).fold(0.0, f32::max)
                })
                .collect();
            drops.sort_by(f32::total_cmp);
            eprintln!("drops {:.0?}", drops);
            assert!(drops[10] > 200.0 && drops[40] > 300.0, "seed {seed}: the cliff's drops {drops:?}");
        }
    }
}
