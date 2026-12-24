//! The two dwarf planets and Pluto's great moon, each after what the probes saw there (New Horizons 2015, Dawn 2015), on the
//! tools of `super::outer`. The relief is exaggerated as every small world's is (ADR 0060).
//! - **Pluto**: a pale heart of frozen nitrogen in a deep old basin, its ice slowly turning over in cells some 50 m wide;
//!   mountains of water ice as steep as rock along its west shore, tipped blocks that float in it; a belt of dark red tar round
//!   the equator; a field of blades of methane ice, taller than houses, in the east; and one great ice volcano;
//! - **Charon**: a belt of canyons that goes a third of the way round, where a sea under the ice froze and burst it; smooth
//!   plains in the south, with one mountain standing in a moat; a cap of red tar on the north pole, blown over from Pluto;
//! - **Ceres**: soft dark clay with worn craters; bright salt on the floor of one wide young crater and in spots elsewhere, left
//!   by brine that came up and dried; and one lone mountain, a dome of salt and mud.
use super::crusts::{Crust, Order};
use super::luna::{self, Crater};
use super::outer::{at, smooth, Line, Work};
use super::Map;
use crate::same::Same;
use fastnoise_lite::{CellularDistanceFunction, CellularReturnType, FastNoiseLite, NoiseType};
use glam::DVec3;
use std::f64::consts::TAU;

pub const PLUTO: Crust = Crust {
    name: "pluto",
    body: "Pluto",
    version: 901,
    kinds: &[("pluto plain", [186, 166, 148]), ("nitrogen heart", [240, 230, 214]), ("ice mountains", [206, 206, 208]), ("red belt", [98, 58, 44]), ("ice blades", [212, 198, 172]), ("bright upland", [226, 214, 200])],
    provinces: &[("pluto crust", [170.0, 150.0, 135.0]), ("heart ice", [240.0, 230.0, 215.0]), ("blade ice", [150.0, 200.0, 190.0])],
    province: |k| match k as u8 {
        HEART => 1,
        BLADES => 2,
        _ => 0,
    },
    bake: pluto,
};
const HEART: u8 = 1;
const MOUNTAIN: u8 = 2;
const BELT: u8 = 3;
const BLADES: u8 = 4;
const UPLAND: u8 = 5;

pub const CHARON: Crust = Crust {
    name: "charon",
    body: "Charon",
    version: 911,
    kinds: &[("charon highland", [142, 140, 138]), ("charon plain", [160, 157, 153]), ("red pole", [122, 76, 60]), ("canyon ice", [196, 200, 204]), ("charon bright crater", [218, 222, 226])],
    provinces: &[("charon crust", [140.0, 140.0, 145.0]), ("canyon ice bed", [120.0, 190.0, 170.0])],
    province: |k| (k as u8 == CANYON) as usize,
    bake: charon,
};
const SMOOTH: u8 = 1;
const RED_POLE: u8 = 2;
const CANYON: u8 = 3;
const RAYED: u8 = 4;

pub const CERES: Crust = Crust {
    name: "ceres",
    body: "Ceres",
    version: 921,
    kinds: &[("ceres clay", [78, 76, 74]), ("bright salt", [238, 238, 232]), ("salt dome", [150, 148, 144]), ("ceres young crater", [112, 114, 118]), ("ceres shadow ice", [190, 206, 218])],
    provinces: &[("ceres crust", [90.0, 85.0, 80.0]), ("brine chimney", [230.0, 230.0, 220.0])],
    province: |k| matches!(k as u8, SALT | DOME) as usize,
    bake: ceres,
};
const SALT: u8 = 1;
const DOME: u8 = 2;
const YOUNG: u8 = 3;
const SHADOW: u8 = 4;

/// The way Charon always hangs from Pluto, in Pluto's own frame: they turn in step (`Row::faces`), and a moon starts its
/// circle a quarter turn on (`sky::Sky::circle`).
pub const TO_CHARON: DVec3 = DVec3::Y;

/// A unit vector at a latitude and a longitude (degrees), east counted from `zero` on the equator.
fn spot(zero: DVec3, lat: f64, lon: f64) -> DVec3 {
    let (la, lo) = (lat.to_radians(), lon.to_radians());
    (zero * lo.cos_same() + DVec3::Z.cross(zero) * lo.sin_same()) * la.cos_same() + DVec3::Z * la.sin_same()
}
/// Latitude and longitude (degrees, -180 to 180) of `d` from `zero`.
fn lat_lon(zero: DVec3, d: DVec3) -> (f64, f64) {
    (d.z.clamp(-1.0, 1.0).asin_same().to_degrees(), d.dot(DVec3::Z.cross(zero)).atan2_same(d.dot(zero)).to_degrees())
}
/// How far `lon` lies east of `from`, degrees, -180 to 180.
fn east(lon: f64, from: f64) -> f64 {
    (lon - from + 540.0).rem_euclid(360.0) - 180.0
}

/// Cells `wide` metres across: `value` one number for the whole of each (-1 to 1), else 0 on its edge and more to its middle.
fn cells(seed: i32, wide: f64, value: bool) -> FastNoiseLite {
    let mut n = luna::noise(seed, 0x521, (1.0 / wide) as f32, 1);
    n.set_noise_type(Some(NoiseType::Cellular));
    n.set_fractal_type(None);
    n.set_cellular_distance_function(Some(CellularDistanceFunction::Euclidean));
    n.set_cellular_return_type(Some(if value { CellularReturnType::CellValue } else { CellularReturnType::Distance2Sub }));
    n
}

/// The heart's middle: on the side away from Charon, a little north, where its weight has turned the planet.
fn heart() -> DVec3 {
    spot(TO_CHARON, 20.0, 176.0)
}
/// The ice volcano's: south of the heart.
fn volcano() -> DVec3 {
    spot(TO_CHARON, -26.0, 172.0)
}

fn pluto(o: &Order) -> Map {
    let mut w = Work::new(o, PLUTO.version, 42.0, 12.0);
    let r = w.r;
    w.craters(0.55 * o.age, (10.0, 0.16), 0.0, 0.0, None);
    let (bend, wide) = (luna::noise(o.seed, 0x501, 1.0 / 90.0, 3), luna::noise(o.seed, 0x502, 1.0 / 420.0, 2));
    // (the heart's cells; the mountains' blocks, one height each, and how far in from a block's sides)
    let (cell, block, sides) = (cells(o.seed, 52.0, false), cells(o.seed, 44.0, true), cells(o.seed, 44.0, false));
    let tilt = luna::noise(o.seed, 0x503, 1.0 / 30.0, 2);
    // the belt of tar, from the heart's west shore half way round, over low and high alike
    w.each(|d, _, k| {
        let (lat, lon) = lat_lon(TO_CHARON, d);
        let (p, back) = (d * r, -east(lon, 150.0));
        let edge = 17.0 * (1.0 + 0.5 * at(&bend, p) + 0.5 * at(&wide, p)) * smooth(-4.0, 14.0, back) * smooth(172.0, 140.0, back);
        if (lat + 6.0 - 6.0 * at(&wide, p)).abs() < edge {
            *k = BELT;
        }
    });
    // the bright upland east of the heart, frost lying on hills, eaten into pits
    let pits = cells(o.seed ^ 0x33, 26.0, false);
    w.each(|d, h, k| {
        let (lat, lon) = lat_lon(TO_CHARON, d);
        let p = d * r;
        let (x, y) = (east(lon, 216.0) / 20.0, (lat - 6.0) / 27.0);
        let t = 1.0 - (x * x + y * y).sqrt() + 0.22 * at(&bend, p) + 0.15 * at(&wide, p);
        if t > 0.0 {
            let up = smooth(0.0, 0.3, t);
            *h += (up * (9.0 - 9.0 * smooth(0.35, 0.8, at(&pits, p) + 1.0))) as f32;
            *k = UPLAND;
        }
    });
    // the blades: ranks of thin ridges on high ground, all one way, broken along their length
    w.each(|d, h, k| {
        let (lat, lon) = lat_lon(TO_CHARON, d);
        let p = d * r;
        let (x, y) = (east(lon, 260.0) / 24.0, (lat - 9.0) / 15.0);
        let t = 1.0 - (x * x + y * y).sqrt() + 0.2 * at(&wide, p);
        if t > 0.0 {
            let up = smooth(0.0, 0.25, t);
            // metres across the ranks, which wander
            let across = east(lon, 260.0).to_radians() * r + 13.0 * at(&bend, p);
            let u = (across / 27.0).rem_euclid(1.0);
            let ridge = (1.0 - (u - 0.5).abs() * 3.4).max(0.0);
            let whole = smooth(-0.55, 0.0, at(&tilt, DVec3::new(p.x, p.y, p.z * 0.4)));
            *h += (up * (16.0 + 27.0 * ridge.powf_same(0.8) * whole)) as f32;
            *k = BLADES;
        }
    });
    // the ice volcano: a wide lumpy mound with a deep hole down its middle
    let (c, foot) = (volcano(), 0.14 * r);
    let level = 40.0;
    w.near(c, 1.5 * foot / r, |d, a, h, k| {
        let p = d * r;
        let x = a * r / foot * (1.0 + 0.12 * at(&bend, p));
        if x >= 1.4 {
            return;
        }
        let on = smooth(1.35, 0.95, x);
        let mound = 78.0 * smooth(1.05, 0.25, x) + 6.0 * at(&bend, p * 1.6) * smooth(1.2, 0.8, x);
        let hole = 92.0 * smooth(0.27, 0.13, x);
        *h = ((*h as f64) * (1.0 - on) + on * level + mound - hole) as f32;
        if x < 1.02 {
            *k = MOUNTAIN;
        }
    });
    // the heart: its basin, the ice level in it but for its cells, and the mountains round its west shore
    let c = heart();
    let (e, n) = (DVec3::Z.cross(c).normalize(), c.cross(DVec3::Z.cross(c).normalize()));
    let (half_e, half_n) = (0.33, 0.45);
    w.near(c, 0.85, |d, a, h, k| {
        let p = d * r;
        let v = d - c * d.dot(c);
        let v = v.normalize_or_zero() * a;
        let (x, y) = (v.dot(e) / half_e, v.dot(n) / half_n);
        // (pointed at its foot, as a heart's lobe is)
        let x = x / (1.0 + 0.35 * y.clamp(-1.0, 0.4));
        let s = (x * x + y * y).sqrt() * (1.0 + 0.1 * at(&bend, p) + 0.08 * at(&wide, p));
        let old = *h as f64;
        let west = smooth(0.1, -0.35, x);
        // cells: each a low dome, a trough round it; none along the shore, where the ice lies flat
        let dome = smooth(0.0, 0.35, at(&cell, p) + 1.0) * smooth(0.96, 0.8, s);
        let ice = 5.0 + 3.2 * dome;
        let shore = smooth(1.0, 1.06, s);
        let mut new = if s < 1.3 { ice * (1.0 - shore) + old * shore } else { old };
        // mountains: tipped blocks, whole ranges of them on the west shore, lone ones afloat out in the ice
        let q = p + DVec3::new(at(&bend, p), at(&bend, p + 200.0), 0.0) * 9.0;
        let v = at(&block, q);
        let range = smooth(0.80, 0.93, s) * smooth(1.42, 1.2, s) * west;
        let afloat = smooth(0.62, 0.7, s) * smooth(1.0, 0.95, s) * (west > 0.4 && v > 0.62) as i32 as f64;
        let keep = if range > 0.0 { (v > -0.35 + 0.5 * (1.0 - range)) as i32 as f64 } else { 0.0 };
        let on = (range * keep).max(0.55 * afloat);
        if on > 0.12 {
            // (steep at its sides, its top leaning)
            let edge = smooth(0.03, 0.2, at(&sides, q) + 1.0);
            let high = 46.0 + 62.0 * (v * 0.5 + 0.5) + 22.0 * at(&tilt, p);
            new += on * edge * high;
            *k = if edge > 0.15 || s > 1.0 { MOUNTAIN } else { HEART };
        } else if s < 1.0 {
            *k = HEART;
        }
        *h = new as f32;
    });
    w.finish(PLUTO.version)
}

fn charon(o: &Order) -> Map {
    let mut w = Work::new(o, CHARON.version, 44.0, 16.0);
    let r = w.r;
    let (bend, wide) = (luna::noise(o.seed, 0x511, 1.0 / 90.0, 3), luna::noise(o.seed, 0x512, 1.0 / 380.0, 2));
    w.craters(0.8 * o.age, (10.0, 0.16), 0.0, 0.0, None);
    // the canyons: one after another along a line a little north of the equator (-X looks at Pluto)
    let zero = -DVec3::X;
    let belt = [(-62.0, 14.0, 74.0, 56.0, 88.0), (4.0, 8.0, 66.0, 42.0, 74.0), (62.0, 16.0, 52.0, 30.0, 104.0)];
    // the south: lava of ice filled it level; long shallow furrows
    let furrow = luna::noise(o.seed, 0x513, 1.0 / 330.0, 2);
    w.each(|d, h, k| {
        let p = d * r;
        let (lat, _) = lat_lon(zero, d);
        let t = smooth(0.0, 9.0, -2.0 - lat + 9.0 * at(&wide, p));
        if t > 0.0 {
            let groove = 3.5 * (1.0 - 30.0 * at(&furrow, DVec3::new(p.x, p.y, p.z * 1.6)).abs()).max(0.0) * smooth(-0.1, 0.15, at(&bend, p * 0.4));
            let level = 27.0 + 2.5 * at(&wide, p) + 0.8 * at(&bend, p) - groove;
            *h = (*h as f64 * (1.0 - t) + t * level) as f32;
            if t > 0.5 {
                *k = SMOOTH;
            }
        }
    });
    for (lon, lat, long, half, deep) in belt {
        let (a, b) = (spot(zero, lat, lon), spot(zero, lat - 4.0, lon + long));
        w.canyon(&Line::new(a, b, a.dot(b).clamp(-1.0, 1.0).acos_same()), half, deep, CANYON, CANYON);
    }
    // the mountain in its moat, on the south's plain
    let c = spot(zero, -22.0, 38.0);
    let foot = 0.075 * r;
    w.near(c, 2.2 * foot / r, |d, a, h, k| {
        let x = a * r / foot * (1.0 + 0.22 * at(&bend, d * r * 1.5));
        let up = (1.0 - x).max(0.0).powf_same(0.75);
        *h += (84.0 * up - 17.0 * smooth(0.95, 1.15, x) * smooth(1.9, 1.3, x)) as f32;
        if x < 1.0 {
            *k = 0;
        }
    });
    w.craters(0.07 * o.age, (10.0, 0.08), 0.35, 24.0, Some(RAYED));
    // the red cap: thinning out to its ragged edge, over whatever is there
    w.each(|d, _, k| {
        let p = d * r;
        let t = d.z - 0.885 + 0.05 * at(&bend, p) + 0.06 * at(&wide, p) + 0.05 * at(&bend, p * 4.0);
        if t > 0.0 {
            *k = RED_POLE;
        }
    });
    w.finish(CHARON.version)
}

/// The wide young crater with the salt in it.
fn occator() -> DVec3 {
    spot(DVec3::X, 20.0, -120.0)
}
/// The lone mountain.
fn ahuna() -> DVec3 {
    spot(DVec3::X, -10.0, -44.0)
}

fn ceres(o: &Order) -> Map {
    let mut w = Work::new(o, CERES.version, 40.0, 13.0);
    let r = w.r;
    let (bend, ragged) = (luna::noise(o.seed, 0x531, 1.0 / 80.0, 3), luna::noise(o.seed, 0x532, 1.0 / 14.0, 2));
    // one basin so old that the soft crust has nearly closed it, then the craters, which it softens too
    w.land.stamp(&mut Crater::new(spot(DVec3::X, -11.0, 124.0), 0.6 * r, 0.02, true, false), &[], false);
    let craters = w.craters(1.0 * o.age, (9.0, 0.2), 0.0, 0.0, None);
    w.each(|_, h, _| *h = 40.0 + 0.72 * (*h - 40.0));
    let young = w.craters(0.08 * o.age, (10.0, 0.1), 0.25, 26.0, Some(YOUNG));
    // ice on the floors the sun never reaches
    let floors: Vec<(DVec3, f64)> = craters.iter().chain(&young).filter(|c| c.0.z.abs() > 0.97 && c.1 > 18.0).map(|c| (c.0, c.1)).collect();
    for (c, d) in floors {
        w.near(c, 0.3 * d / r, |p, a, _, k| {
            if a * r / (0.3 * d) + 0.5 * at(&ragged, p * r) < 0.8 {
                *k = SHADOW;
            }
        });
    }
    // the salt's crater, clean-edged, terraced, with a pit in its middle and a low dome of salt in that
    let c = occator();
    let half = 0.098 * r;
    w.land.stamp(&mut Crater::new(c, 2.0 * half, 0.98, false, false), &[], false);
    let floor = w.land.h[w.land.g.locate(c) as usize] as f64;
    w.near(c, 1.8 * half / r, |d, a, h, k| {
        let (p, x) = (d * r, a * r / half);
        if x < 1.5 + 0.5 * at(&bend, p) {
            *k = YOUNG;
        }
        let flat = smooth(0.62, 0.5, x);
        *h = (*h as f64 * (1.0 - flat) + flat * (floor - 5.0 + 1.5 * at(&bend, p * 2.0))) as f32;
        let pit = -7.0 * smooth(0.22, 0.17, x) + 9.0 * smooth(0.12, 0.0, x);
        *h += pit as f32;
        if x + 0.12 * at(&ragged, p) < 0.25 {
            *k = SALT;
        }
    });
    // the fainter spots east of it in the same crater, then one here and there in others
    let mut spots: Vec<(DVec3, f64)> = (0..5).map(|j| (spot(c, 0.0, 0.0), j as f64)).map(|(c, j)| ((c + DVec3::Z.cross(c).normalize() * (half / r * (0.42 + 0.06 * j)) + DVec3::Z * (half / r * (0.1 * j - 0.2))).normalize(), 5.0 + 2.0 * (j % 3.0))).collect();
    for &(c, d, t) in craters.iter().chain(&young) {
        if spots.len() < 26 && d > 34.0 && t > 0.6 && w.rng.f() < 0.4 {
            let e = c.any_orthonormal_vector();
            let a = w.rng.range(0.0, TAU);
            let out = w.rng.range(0.0, 0.9) * 0.5 * d / r;
            spots.push(((c + (e * a.cos_same() + c.cross(e) * a.sin_same()) * out).normalize(), w.rng.range(4.0, 11.0)));
        }
    }
    for (c, wide) in spots {
        w.near(c, 1.7 * wide / r, |d, a, _, k| {
            if a * r / wide + 0.5 * at(&ragged, d * r) < 1.0 {
                *k = SALT;
            }
        });
    }
    // the lone mountain: steep even sides, streaked with salt, a cracked level top
    let (c, foot) = (ahuna(), 0.062 * r);
    let (e, n) = (c.any_orthonormal_vector(), c.cross(c.any_orthonormal_vector()));
    w.near(c, 1.6 * foot / r, |d, a, h, k| {
        let p = d * r;
        let v = d - c;
        let phi = v.dot(n).atan2_same(v.dot(e));
        let x = a * r / foot * (1.0 + 0.14 * (2.0 * phi).cos_same()) * (1.0 + 0.06 * at(&bend, p));
        let up = smooth(1.05, 0.42, x);
        *h += (98.0 * up - 2.5 * at(&ragged, p).abs() * smooth(0.55, 0.4, x)) as f32;
        if x < 1.0 {
            // streaks down its sides
            let streak = x > 0.42 && (9.0 * phi + 3.0 * at(&bend, p)).sin_same() > 0.72;
            *k = if streak { SALT } else { DOME };
        }
    });
    w.finish(CERES.version)
}

#[cfg(test)]
mod tests {
    use super::super::crusts::first;
    use super::super::grid::Grid;
    use super::super::Stage;
    use super::*;

    struct Seen {
        m: Map,
        g: Grid,
        first: u8,
    }
    impl Seen {
        fn new(c: &Crust, seed: i32, n: i32) -> Seen {
            let m = (c.bake)(&Order { stages: &[Stage::Crust, Stage::Impacts, Stage::Ice], seed, n, age: 1.0, high: 0.0, version: c.version });
            Seen { g: Grid::bare(m.m as usize, m.radius()), first: first(c.version), m }
        }
        fn kind(&self, d: DVec3) -> u8 {
            self.m.biome[self.g.locate(d.normalize()) as usize] - self.first
        }
        /// The least and the most height within `a` radians of `d`.
        fn heights(&self, d: DVec3, a: f64) -> (f32, f32) {
            let e = d.any_orthonormal_vector();
            let n = d.cross(e);
            let mut out = (f32::MAX, f32::MIN);
            for i in -40..=40 {
                for j in -40..=40 {
                    let (x, y) = (i as f64 / 40.0, j as f64 / 40.0);
                    if x * x + y * y <= 1.0 {
                        let h = self.m.h[self.g.locate((d + (e * x + n * y) * a).normalize()) as usize];
                        out = (out.0.min(h), out.1.max(h));
                    }
                }
            }
            out
        }
        fn shares(&self, kinds: usize) -> Vec<f64> {
            (0..kinds as u8).map(|k| self.m.biome.iter().filter(|&&b| b == self.first + k).count() as f64 / self.m.biome.len() as f64).collect()
        }
    }

    /// Every kind is there, and Pluto has its heart (flat, low, away from Charon) with mountains on its west shore, blades in
    /// the east and a volcano with a hole in it, on two seeds.
    #[test]
    fn pluto_has_its_heart_its_mountains_and_its_blades() {
        for seed in [1, 2] {
            let s = Seen::new(&PLUTO, seed, 1536);
            let share = s.shares(6);
            eprintln!("pluto {seed}: {share:.3?}");
            assert!(share.iter().all(|&s| s > 0.004) && share[0] > 0.35, "{share:?}");
            assert!(s.kind(heart()) == HEART && heart().dot(TO_CHARON) < -0.9);
            let (lo, hi) = s.heights(heart(), 0.15);
            assert!(lo > 0.0 && hi < 12.0, "the heart's ice lies level: {lo} to {hi}");
            let west = s.heights((heart() - DVec3::Z.cross(heart()).normalize() * 0.36).normalize(), 0.09);
            let east = s.heights((heart() + DVec3::Z.cross(heart()).normalize() * 0.36).normalize(), 0.09);
            assert!(west.1 > 85.0 && west.1 > east.1 + 20.0, "west {west:?} east {east:?}");
            let (lo, hi) = s.heights(spot(TO_CHARON, 9.0, 260.0), 0.1);
            assert!(hi - lo > 22.0, "blades: {lo} to {hi}");
            let (lo, hi) = s.heights(volcano(), 0.1);
            assert!(hi > 95.0 && lo < 40.0, "the volcano: {lo} to {hi}");
        }
    }

    /// Charon's canyons are deep, its south smoother than its north, its pole red.
    #[test]
    fn charon_has_its_canyons_and_its_red_pole() {
        for seed in [1, 2] {
            let s = Seen::new(&CHARON, seed, 1536);
            let share = s.shares(5);
            eprintln!("charon {seed}: {share:.3?}");
            assert!(share.iter().all(|&s| s > 0.002) && share[0] > 0.25, "{share:?}");
            assert_eq!((s.kind(DVec3::Z), s.kind(spot(-DVec3::X, -50.0, 90.0))), (RED_POLE, SMOOTH));
            let (lo, hi) = s.heights(spot(-DVec3::X, 13.0, -25.0), 0.09);
            assert!(hi - lo > 55.0, "the canyon: {lo} to {hi}");
            let (lo, hi) = s.heights(spot(-DVec3::X, -22.0, 38.0), 0.12);
            assert!(hi > 85.0 && lo < 22.0, "the mountain in its moat: {lo} to {hi}");
        }
    }

    /// Ceres's lone mountain stands over everything near it, and its wide young crater holds bright salt.
    #[test]
    fn ceres_has_its_salt_and_its_mountain() {
        for seed in [1, 2] {
            let s = Seen::new(&CERES, seed, 1536);
            let share = s.shares(5);
            eprintln!("ceres {seed}: {share:.4?}");
            assert!(share.iter().all(|&s| s > 0.0004) && share[0] > 0.8, "{share:?}");
            assert_eq!(s.kind(occator()), SALT);
            let (top, round) = (s.heights(ahuna(), 0.07).1, s.heights(ahuna(), 0.2).0);
            assert!(top > 110.0 && round < 45.0 && s.kind(ahuna()) == DOME, "{top} over {round}");
        }
    }
}
