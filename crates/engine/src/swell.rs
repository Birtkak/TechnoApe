//! The slow, giant waves of a world of lakes (Titan's methane seas; the developer, 2026-12-24). Her pull is weak, so a wave as long as a
//! street takes half a minute to pass. Terra's wind sea (`waves`) is stepped by the server under her air grid; Titan has no such grid, so this is a
//! formula of the place and the world's clock alone: a few long trains of waves over the whole ball, each at the speed deep liquid gives it,
//! as high as a spell of weather makes them (`strength`) and as the depth under them lets them be (`Swell::share`): nothing by a shore or in
//! a river, so no beach is swept. The client draws it by the same numbers (shader_water.wgsl `swell`) and works them out for
//! itself: nothing of it is sent, saved or simulated.
use crate::same::Same;
use crate::world::Body;
use glam::DVec3;
use rayon::prelude::*;

/// Columns a side of a cell of the field.
pub const CELL: i32 = 64;
/// The highest a crest stands over the level at rest, m, in the roughest spell over deep liquid; and the share of it left in the calmest.
pub const MOST: f64 = 4.0;
const CALM: f64 = 0.22;
/// A crest is at most this share of the least depth in its cell and round it.
const DEEP: f64 = 0.3;
/// The trains of waves: which way each runs (rad, round the poles' axis: the seas lie by the poles), its length, m, its share of the height
/// (they sum to 1) and where it starts (rad).
pub const TRAINS: [[f64; 4]; 4] = [[0.40, 170.0, 0.40, 0.3], [0.95, 118.0, 0.28, 2.1], [-0.25, 83.0, 0.19, 4.4], [1.55, 61.0, 0.13, 1.2]];
/// How long a spell of weather lasts, s.
const SPELL_S: f64 = 1200.0;

/// How high waves may run, by the place: cells of `CELL` columns a side, in the order of `waves::Waves`' (face, j, i).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swell {
    /// Cells a face edge.
    pub m: i32,
    /// The share of `MOST` a cell lets stand, in 255ths.
    pub cells: Vec<u8>,
}

impl Swell {
    /// The field over body `b`'s lakes, whose level lies `level` m over its datum; None without any.
    pub fn of(b: &Body, level: f64) -> Option<Swell> {
        let (map, m) = (b.map()?, b.n / CELL);
        if m < 1 || map.m == 0 {
            return None;
        }
        let g = crate::bake::grid::Grid::bare(map.m as usize, 1.0);
        // (looked at past its own edges too: the drawing blends each cell into the next)
        let at = [-0.4, -0.1, 0.2, 0.5, 0.8, 1.1, 1.4];
        let cells = (0..6 * m * m)
            .into_par_iter()
            .map(|c| {
                let (f, i, j) = ((c / (m * m)) as usize, (c % m) as f64, (c / m % m) as f64);
                let mut deep = f64::INFINITY;
                for (x, y) in at.iter().flat_map(|x| at.iter().map(move |y| (x, y))) {
                    let d = b.dir(f, (i + x) * CELL as f64, (j + y) * CELL as f64);
                    deep = deep.min(level - map.h[g.locate(d) as usize] as f64);
                    if deep <= 0.0 {
                        return 0;
                    }
                }
                ((deep * DEEP / MOST).min(1.0) * 255.0) as u8
            })
            .collect();
        Some(Swell { m, cells })
    }

    /// The share of `MOST` that may stand at face point (i, j), in columns: blended between the cells as the drawing's sampler does.
    pub fn share(&self, face: usize, i: f64, j: f64) -> f64 {
        let k = |v: f64| (v / CELL as f64).clamp(0.5, self.m as f64 - 0.5) - 0.5;
        let (x, y) = (k(i), k(j));
        let (x0, y0) = (x.floor(), y.floor());
        let at = |a: f64, b: f64| {
            let (a, b) = ((a as i32).min(self.m - 1), (b as i32).min(self.m - 1));
            self.cells[((face as i32 * self.m + b) * self.m + a) as usize] as f64 / 255.0
        };
        let (u, v) = (x - x0, y - y0);
        (at(x0, y0) * (1.0 - u) + at(x0 + 1.0, y0) * u) * (1.0 - v) + (at(x0, y0 + 1.0) * (1.0 - u) + at(x0 + 1.0, y0 + 1.0) * u) * v
    }
}

/// How hard the sea runs at world time `t`, `CALM` to 1: it swells and dies down over tens of minutes, from the seed and the clock.
pub fn strength(seed: u64, t: f64) -> f64 {
    let k = (t.max(0.0) / SPELL_S).floor();
    let v = |k: f64| {
        let mut h = (seed ^ 0x5377_656c).wrapping_add((k as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    let u = t.max(0.0) / SPELL_S - k;
    let u = u * u * (3.0 - 2.0 * u);
    CALM + (1.0 - CALM) * (v(k) * (1.0 - u) + v(k + 1.0) * u)
}

/// A wave train's wavenumber (rad/m) and its pace (rad/s) under gravity `g`: deep liquid's, sqrt(g k), in whole turns an hour, so the clock's
/// hourly wrap (the drawing's) leaves no jump.
pub fn pace(len: f64, g: f64) -> (f64, f64) {
    let k = std::f64::consts::TAU / len;
    let turn = std::f64::consts::TAU / 3600.0;
    (k, ((g * k).sqrt() / turn).round() * turn)
}

/// The sea's height over its rest at unit direction `d` of a ball `r` m in radius with gravity `g` at world time `t`, -1 to 1 of its most.
pub fn height(d: DVec3, r: f64, g: f64, t: f64) -> f64 {
    let t = t.rem_euclid(3600.0);
    TRAINS
        .iter()
        .map(|&[way, len, share, from]| {
            let (k, w) = pace(len, g);
            let (s, c) = way.sin_cos_same();
            share * (k * r * (d.x * c + d.y * s) - w * t + from).cos_same()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Slow and giant: the longest wave takes over twenty seconds to pass under Titan's pull, and is no wall.
    #[test]
    fn the_waves_are_long_and_slow() {
        let (k, w) = pace(TRAINS[0][1], 1.35);
        assert!((24.0..40.0).contains(&(std::f64::consts::TAU / w)), "{} s", std::f64::consts::TAU / w);
        assert!(k * MOST < 0.2, "no steeper than 1 in 5");
        assert!((TRAINS.iter().map(|t| t[2]).sum::<f64>() - 1.0).abs() < 1e-9);
        let top = (0..4000).map(|n| height(DVec3::new((n as f64 * 0.01).sin() * 0.3, (n as f64 * 0.017).cos() * 0.3, 0.9), 2400.0, 1.35, n as f64)).fold(0.0, f64::max);
        assert!((0.75..=1.0).contains(&top), "{top}");
    }

    /// The hour's wrap leaves no jump, nor does a spell's end.
    #[test]
    fn nothing_jumps() {
        let d = DVec3::new(0.2, 0.1, 0.97).normalize();
        assert!((height(d, 2400.0, 1.35, 3600.0 - 1e-6) - height(d, 2400.0, 1.35, 3600.0)).abs() < 1e-5);
        for k in 0..20000 {
            let t = k as f64;
            let (a, b) = (strength(7, t), strength(7, t + 1.0));
            assert!((CALM..=1.0).contains(&a) && (a - b).abs() < 0.003);
        }
        let (lo, hi) = (0..400).map(|k| strength(7, k as f64 * 100.0)).fold((1.0f64, 0.0f64), |(a, b), v| (a.min(v), b.max(v)));
        assert!(lo < 0.45 && hi > 0.8, "{lo} to {hi}");
    }

    #[test]
    fn a_share_blends_between_the_cells() {
        let mut s = Swell { m: 4, cells: vec![0; 96] };
        s.cells[16 + 4 + 1] = 255;
        assert_eq!(s.share(1, 96.0, 96.0), 1.0);
        assert!((s.share(1, 128.0, 96.0) - 0.5).abs() < 1e-9 && s.share(1, 160.0, 96.0) == 0.0 && s.share(0, 96.0, 96.0) == 0.0);
        assert_eq!(s.share(1, 0.0, 0.0), 0.0);
    }
}
