//! Titan's crust, an entry of `bake::crusts`: the ringed giant's great moon, a world of ice under thick orange air, where methane does
//! what water does on Terra. Each landform is one Cassini's radar saw, the relief exaggerated as Terra's is (ADR 0043):
//! - `crust`: plains of soot fallen from the haze, and bright hills of water ice hard as rock (the greatest, a
//!   continent by the equator, is Xanadu);
//! - `impacts`: next to none; the air and the rain have worn them away;
//! - `volcanism`: two cold volcanoes, ice and ammonia for lava, a deep pit beside each summit;
//! - `erosion`: a belt of dunes round the equator, long dark ridges of soot sand that run with the wind; labyrinths, high ground the
//!   rain has cut to a maze; the seas of methane round the north pole (Kraken, Ligeia, Punga), one great lake in the
//!   south (Ontario), small lakes with raised rims, and steep canyons that run down to the seas and stand full;
//! - `climate`: cold nitrogen, `Climate::cold`.
//!
//! The methane itself is not in the map: every column whose ground lies under `LEVEL` holds it (`World`'s `Body::lakes`),
//! so the bake keeps all other ground over it.
use crate::same::Same;
use super::climate::Climate;
use super::crusts::{first, Crust, Order};
use super::grid::Grid;
use super::land::Rng;
use super::luna::{self, Crater, Land};
use super::mars::{angle, at, east, northward, smooth, toward, Work};
use super::venus::{bend, cut};
use super::{Map, Stage};
use glam::DVec3;
use rayon::prelude::*;
use std::f64::consts::{PI, TAU};

pub const CRUST: Crust = Crust { name: "titan", body: "Titan", version: VERSION, kinds: &KINDS, provinces: &PROVINCES, province, bake };

/// Changes whenever this bake makes other ground or bytes.
pub const VERSION: u32 = 701;
pub fn is(version: u32) -> bool {
    version == VERSION
}

/// The level of every lake and sea of it, metres over the datum.
pub const LEVEL: f64 = -20.0;
/// The least height of ground that is no lake's or canyon's: clear of the level by more than the ground's fine detail.
const DRY: f64 = LEVEL + 7.0;
/// Columns per cell.
const CELL: i32 = 4;
/// From crest to crest of the dunes and their height, m.
const DUNE_W: f64 = 68.0;
const DUNE_H: f64 = 11.0;

// its kinds, from `first(VERSION)`
const PLAIN: u8 = 0;
const DUNES: u8 = 1;
const ICE: u8 = 2;
const MAZE: u8 = 3;
const SHORE: u8 = 4;
pub const COLD: u8 = 5;
pub const KINDS: [(&str, [u8; 3]); 6] = [
    ("soot plain", [168, 112, 52]),
    ("dune sea", [84, 54, 30]),
    ("ice hills", [206, 168, 110]),
    ("labyrinth", [146, 100, 54]),
    ("methane shore", [120, 92, 62]),
    ("cold volcano", [190, 158, 116]),
];
pub const PROVINCES: [(&str, [f32; 3]); 3] = [("titan ice crust", [0.72, 0.66, 0.54]), ("soot beds", [0.45, 0.30, 0.16]), ("cold lava", [0.62, 0.60, 0.66])];
pub fn province(kind: usize) -> usize {
    match kind as u8 {
        DUNES | MAZE | SHORE => 1,
        COLD => 2,
        _ => 0,
    }
}

/// A sea or a lake: its middle, its radius (rad), how long it is for its width and along what, how deep (m).
struct Lake {
    c: DVec3,
    a: f64,
    long: f64,
    along: DVec3,
    deep: f64,
    /// A raised rim round it, m (the small lakes').
    rim: f64,
}

impl Lake {
    /// How far out `d` lies, in the lake's own radii (its shore, before the bays, at 1).
    fn out(&self, d: DVec3) -> f64 {
        let v = d - self.c * d.dot(self.c);
        (v.dot(self.along) / self.long).hypot_same(v.dot(self.c.cross(self.along))) / self.a
    }
}

/// The point at latitude and longitude, degrees.
fn place(lat: f64, lon: f64) -> DVec3 {
    let (a, b) = (lat.to_radians(), lon.to_radians());
    DVec3::new(a.cos_same() * b.cos_same(), a.cos_same() * b.sin_same(), a.sin_same())
}

pub fn bake(o: &Order) -> Map {
    let r = o.n as f64 / (2.0 * PI / 3.0).sqrt();
    let mut rng = Rng::new(o.seed as u32 as u64 ^ 0x5469_7461);
    // (which way round the seed turns her)
    let turn = rng.range(0.0, 360.0);
    let mut land = crust(o, r, turn, &mut rng);
    let mut climate = None;
    let mut spawn = [0.0, 1.0, 0.0];
    for (k, st) in o.stages.iter().enumerate().skip(1) {
        super::report("titan", k as f32 / o.stages.len() as f32);
        match st {
            Stage::Impacts => impacts(&mut land, &mut rng, o.age),
            Stage::Volcanism => volcanism(&mut land, o.seed, turn),
            Stage::Erosion => spawn = erosion(&mut land, o.seed, turn, &mut rng),
            Stage::Climate => climate = Some(Climate::cold(r, &land.g, &land.h)),
            _ => {}
        }
    }
    land.h.iter_mut().for_each(|h| *h = h.clamp(-55.0, 370.0));
    let of = first(VERSION);
    let biome = land.kind.iter().map(|k| of + k).collect();
    let mut map = Map { version: VERSION, seed: o.seed, n: o.n, m: land.g.m as u32, h: land.h, biome, spawn, climate, ..Map::empty() };
    map.finish(&map.to_bytes());
    map
}

/// Plains and the hills of ice on them.
fn crust(o: &Order, r: f64, turn: f64, rng: &mut Rng) -> Land {
    let g = Grid::new((o.n / CELL).max(4) as usize, r);
    let n = |id, len: f32, oct| luna::noise(o.seed, id, 1.0 / len, oct);
    let (broad, rough, lobe, hill, warp) = (n(0x91, 1100.0, 3), n(0x92, 120.0, 3), n(0x93, 520.0, 3), n(0x94, 210.0, 4), n(0x95, 300.0, 2));
    // Xanadu by the equator, wide; then smaller hill country, off the poles
    let mut ups = vec![(place(-10.0, turn), 0.34, 1.7, 78.0)];
    for _ in 0..400 {
        let (c, a) = (rng.dir(), rng.range(0.06, 0.14));
        if ups.len() < 9 && c.z.abs() < 0.72 && ups.iter().all(|u| angle(u.0, c) > u.1 * u.2 + a * 1.4 + 0.1) {
            ups.push((c, a, 1.4, rng.range(38.0, 70.0)));
        }
    }
    let cells: Vec<(f32, u8)> = (0..g.n() as u32)
        .into_par_iter()
        .map(|c| {
            let d = g.d(c);
            let p = d * r;
            let mut h = 12.0 + 13.0 * at(&broad, p) as f64 + 1.8 * at(&rough, p) as f64;
            let mut kind = PLAIN;
            for &(uc, a, long, high) in &ups {
                if angle(d, uc) > a * long * 1.5 {
                    continue;
                }
                let v = d - uc * d.dot(uc);
                let e = (v.dot(east(uc)) / long).hypot_same(v.dot(northward(uc))) / a + 0.4 * at(&lobe, p) as f64;
                let w = 1.0 - smooth(0.7, 1.0, e);
                if w <= 0.0 {
                    continue;
                }
                // hills: ridges where two folds of noise meet, valleys the rain cut between them
                let q = p + DVec3::splat(34.0 * at(&warp, p) as f64);
                let ridge = 1.0 - (2.2 * at(&hill, q) as f64).abs().min(1.0);
                h += w * high * (0.28 + 0.72 * ridge * ridge + 0.25 * at(&broad, p * 2.0) as f64);
                if w > 0.4 {
                    kind = ICE;
                }
            }
            (h.max(DRY + 4.0) as f32, kind)
        })
        .collect();
    Land { h: cells.iter().map(|c| c.0).collect(), kind: cells.iter().map(|c| c.1).collect(), g, r }
}

/// The few craters she has kept: half filled with soot.
fn impacts(land: &mut Land, rng: &mut Rng, age: f64) {
    const D: f64 = 110.0;
    let r = land.r;
    let count = (luna::K * age * 4.0 * PI * r * r / (D * D)).ceil() as usize;
    for _ in 0..count.min(40) {
        let d = (D / rng.f().max(1e-12).sqrt()).min(0.14 * r);
        let mut cr = Crater::new(rng.dir(), d, 0.35, false, false);
        land.stamp(&mut cr, &[], false);
    }
}

/// The cold volcanoes: a mountain of ice that welled up as slush, lobes run out round it, and beside its top a pit deeper than it is high.
fn volcanism(land: &mut Land, seed: i32, turn: f64) {
    let r = land.r;
    let tongue = luna::noise(seed, 0x96, 1.0 / 130.0, 3);
    for (lat, lon, a, high) in [(-15.0, turn + 115.0, 0.13, 150.0), (24.0, turn + 208.0, 0.10, 105.0)] {
        let c = place(lat, lon);
        let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
        let g = &land.g;
        let pit = toward(c, east(c), 0.36 * a);
        Work::each(land, c, 1.4 * a, |cell, ang| {
            let d = g.d(cell as u32);
            let t = at(&tongue, d * r) as f64;
            let x = ang / a * (1.0 + 0.45 * t * smooth(0.2, 0.8, ang / a));
            if x >= 1.0 {
                return;
            }
            let bulk = high * (1.0 - x).powf_same(1.6) + 7.0 * (1.0 - smooth(0.82, 1.0, x));
            // (its pit, 0.13 of its width across, with steep walls)
            let y = angle(d, pit) / (0.15 * a) * (1.0 + 0.2 * t);
            let deep = (0.75 * high + 10.0) * (1.0 - smooth(0.5, 1.0, y));
            h[cell] = (h[cell] as f64 + bulk + 3.0 * t - deep).max(DRY + 2.0) as f32;
            kind[cell] = COLD;
        });
        (land.h, land.kind) = (h, kind);
    }
}

/// The dunes, the labyrinths, the lakes and the canyons. Gives where a player lands: on open ground by the greatest sea.
fn erosion(land: &mut Land, seed: i32, turn: f64, rng: &mut Rng) -> [f64; 3] {
    let r = land.r;
    let n = |id, len: f32, oct| luna::noise(seed, id, 1.0 / len, oct);
    let (belt, sway, cutn, patch) = (n(0xa1, 900.0, 3), n(0xa2, 380.0, 2), n(0xa3, 95.0, 2), n(0xa4, 700.0, 2));
    let g = &land.g;
    let cells: Vec<(f32, u8)> = (0..g.n())
        .into_par_iter()
        .map(|c| {
            let d = g.d(c as u32);
            let p = d * r;
            let (mut h, mut kind) = (land.h[c] as f64, land.kind[c]);
            if kind == ICE || kind == COLD {
                return (h as f32, kind);
            }
            let lat = d.z.clamp(-1.0, 1.0).asin_same();
            // dunes: in the belt round the equator, thinning out at its edges; long ridges along the wind (east), 68 m apart, that
            // sway, part and join
            let in_belt = 1.0 - smooth(0.40, 0.52, lat.abs() + 0.16 * at(&belt, p) as f64);
            if in_belt > 0.0 {
                let s = (lat * r + 60.0 * at(&sway, p) as f64) / DUNE_W;
                let crest = 1.0 - 2.0 * (s - s.floor() - 0.5).abs();
                h += in_belt * (DUNE_H * crest.powf_same(1.5) * (0.75 + 0.5 * at(&patch, p * 2.0) as f64) - 2.0);
                if in_belt > 0.35 {
                    kind = DUNES;
                }
            }
            // labyrinths: in patches of the middle latitudes high flat ground cut through by winding valleys
            let zone = smooth(0.58, 0.66, lat.abs()) * (1.0 - smooth(0.98, 1.06, lat.abs())) * smooth(0.12, 0.24, at(&patch, p) as f64);
            if zone > 0.0 {
                let valley = (at(&cutn, p) as f64).abs();
                h += zone * (34.0 * smooth(0.05, 0.17, valley) + 4.0 * (h / 6.0 - (h / 6.0).floor()));
                if zone > 0.5 {
                    kind = MAZE;
                }
            }
            (h.max(DRY + 1.0) as f32, kind)
        })
        .collect();
    land.h = cells.iter().map(|c| c.0).collect();
    land.kind = cells.iter().map(|c| c.1).collect();

    // the seas as they lie round the real pole, then the small lakes
    let sea = |lat, lon: f64, a, long, way: f64, deep| {
        let c = place(lat, turn + lon);
        Lake { c, a, long, along: east(c) * way.cos_same() + northward(c) * way.sin_same(), deep, rim: 0.0 }
    };
    let mut lakes = vec![sea(66.0, 50.0, 0.17, 1.9, 1.2, 31.0), sea(78.0, 245.0, 0.13, 1.3, 0.3, 27.0), sea(84.0, 340.0, 0.075, 1.2, 0.9, 20.0), sea(-72.0, 180.0, 0.075, 1.8, 0.4, 14.0)];
    for _ in 0..4000 {
        let c = rng.dir();
        let a = rng.range(16.0, 62.0) / r;
        let polar = if c.z > 0.0 { 0.84 } else { 0.93 };
        if lakes.len() < 48 && c.z.abs() > polar && lakes.iter().all(|l| l.out(c) > 1.7 + a / l.a * 1.6) {
            let way = rng.range(0.0, TAU);
            lakes.push(Lake { c, a, long: rng.range(1.0, 1.5), along: east(c) * way.cos_same() + northward(c) * way.sin_same(), deep: rng.range(9.0, 22.0), rim: rng.range(4.0, 11.0) });
        }
    }
    let (bays, coves, isles) = (n(0xa5, 420.0, 4), n(0xa6, 60.0, 3), n(0xa7, 170.0, 3));
    let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
    let g = &land.g;
    for l in &lakes {
        let small = l.rim > 0.0;
        Work::each(land, l.c, l.a * l.long * 2.1, |cell, _| {
            let d = g.d(cell as u32);
            let p = d * r;
            let x = l.out(d) + if small { 0.22 * at(&coves, p) as f64 } else { 0.55 * at(&bays, p) as f64 + 0.10 * at(&coves, p) as f64 };
            if x >= 1.7 {
                return;
            }
            let old = h[cell] as f64;
            let bed = LEVEL - l.deep * smooth(0.0, if small { 0.3 } else { 0.55 }, 1.0 - x);
            h[cell] = if small {
                // steep walls, a rim round them
                let wall = smooth(1.0, 1.12, x);
                let rim = l.rim * (1.0 - smooth(1.12, 1.6, x));
                bed.min(LEVEL) * (1.0 - wall) + (old.max(DRY) + rim) * wall
            } else {
                // a beach that rises slowly to the land; islands where the bed stands high
                let isle = 90.0 * (at(&isles, p) as f64 - 0.42).max(0.0) * smooth(0.0, 0.25, 1.0 - x);
                let shore = if x < 1.0 { bed + isle } else { LEVEL + 9.0 * smooth(1.0, 1.25, x) };
                let w = smooth(1.08, 1.6, x);
                shore * (1.0 - w) + old * w
            } as f32;
            if x < if small { 1.12 } else { 1.22 } {
                kind[cell] = SHORE;
            }
        });
    }
    (land.h, land.kind) = (h, kind);

    // the canyons: from the land round a sea down into it, the lower half under its level and so full of methane
    for (k, l) in lakes[..4].iter().enumerate() {
        let reach = l.a * l.long;
        for i in 0..[9, 6, 4, 4][k] {
            let w = (i as f64 + rng.range(0.15, 0.85)) / [9.0, 6.0, 4.0, 4.0][k] * TAU;
            let from = toward(l.c, east(l.c) * w.cos_same() + northward(l.c) * w.sin_same(), reach * rng.range(1.5, 2.2));
            river(land, from, l.c, rng, rng_half(k, i));
        }
    }

    // where one lands: flat dry ground on the beach of the greatest sea, where the most of it lies in sight
    let l = &lakes[0];
    let m = land.g.m;
    let best = (0..land.g.n() as u32)
        .filter_map(|c| {
            let (f, i, j) = land.g.fij(c);
            let h = |i: usize, j: usize| land.h[(f * m + j) * m + i] as f64;
            let inside = (SIGHT..m.saturating_sub(SIGHT)).contains(&i) && (SIGHT..m.saturating_sub(SIGHT)).contains(&j);
            if !inside || l.out(land.g.d(c)) > 1.5 || !(LEVEL + 3.0..LEVEL + 9.0).contains(&h(i, j)) || (h(i + 2, j) - h(i - 2, j)).hypot_same(h(i, j + 2) - h(i, j - 2)) / (4.0 * CELL as f64) > 0.12 {
                return None;
            }
            // (the ground round it, a cell in four: how much is methane, and none of it a wall)
            let round = (0..=SIGHT / 2).flat_map(|y| (0..=SIGHT / 2).map(move |x| (4 * x, 4 * y))).map(|(x, y)| h(i + x - SIGHT, j + y - SIGHT));
            let wet = round.fold(0i32, |n, h| n + if h < LEVEL - 1.0 { 1 } else if h > LEVEL + 20.0 { -2 } else { 0 });
            Some((wet, c))
        })
        .max_by_key(|&(wet, c)| (wet, std::cmp::Reverse(c)))
        .map(|b| b.1);
    best.map_or(place(40.0, turn + 50.0), |c| land.g.d(c)).to_array()
}

/// How far round a landing place the sea is looked for, cells.
const SIGHT: usize = 32;

/// A canyon's half width, m, by its place in the row.
fn rng_half(k: usize, i: usize) -> f64 {
    [22.0, 16.0, 13.0, 19.0][(k + i) % 4]
}

/// A canyon that winds from `from` toward `to` until it meets methane, its side streams with it.
fn river(land: &mut Land, from: DVec3, to: DVec3, rng: &mut Rng, half: f64) {
    let r = land.r;
    let walk = |land: &Land, from: DVec3, to: DVec3, rng: &mut Rng, wild: f64| {
        let step = 5.0 / r;
        let (mut d, mut path) = (from, Vec::new());
        let (wave, phase) = (rng.range(230.0, 420.0), rng.range(0.0, TAU));
        for k in 0..(1.4 * PI / step) as usize {
            let home = (to - d * to.dot(d)).normalize_or(east(d));
            let head = bend(d, home, wild * (k as f64 * 5.0 / wave * TAU + phase).sin_same() + 0.3 * (k as f64 * 5.0 / (0.37 * wave) * TAU).sin_same());
            d = (d + head * step).normalize();
            path.push(d);
            if (land.h[land.g.locate(d) as usize] as f64) < LEVEL - 1.0 || angle(d, to) < 2.0 * step {
                break;
            }
        }
        path
    };
    let main = walk(land, from, to, rng, 0.85);
    if main.len() < 30 {
        return;
    }
    let mut arms = Vec::new();
    for k in 0..3 {
        let join = main[main.len() * (2 + 2 * k) / 9];
        let w = rng.range(0.0, TAU);
        let from = toward(join, east(join) * w.cos_same() + northward(join) * w.sin_same(), rng.range(110.0, 260.0) / r);
        arms.push((walk(land, from, join, rng, 0.6), (2 + 2 * k) as f64 / 9.0));
    }
    // (its floor falls to under the level by the middle of its way; a side stream's comes down to it where they join)
    let floor = |s: f64| LEVEL - 3.0 + 30.0 * (1.0 - s / 0.55).max(0.0);
    let bed = |h: f64, q: f64, f: f64| h.min(f + 40.0 * smooth(0.45, 1.0, q) + if q > 0.93 { 400.0 } else { 0.0 });
    for (path, join) in &arms {
        cut(land, path, 0.6 * half, |h, q, s| bed(h, q, floor(*join) + 14.0 * (1.0 - s)), |q, k| if q < 0.7 { SHORE } else { k });
    }
    cut(land, &main, half, |h, q, s| bed(h, q, floor(s)), |q, k| if q < 0.7 { SHORE } else { k });
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const STAGES: [Stage; 5] = [Stage::Crust, Stage::Impacts, Stage::Volcanism, Stage::Erosion, Stage::Climate];

    /// What Cassini saw is there on two seeds: every kind of ground, dunes round the equator alone, the seas round the north pole, much
    /// less methane in the south and none by the equator; she is as cold as she is, and one lands dry beside a sea.
    #[test]
    fn the_map_has_her_landforms() {
        for seed in [1, 2] {
            let m = bake(&Order { stages: &STAGES, seed, n: 1536, age: 0.05, high: 0.03, version: VERSION });
            let g = Grid::new(m.m as usize, m.radius());
            let (mut kinds, mut wet, mut all) = ([0f64; 6], [0f64; 3], 0.0);
            for c in 0..g.n() {
                let (d, a) = (g.d(c as u32), g.area(c as u32) as f64);
                let k = m.biome[c] - first(VERSION);
                all += a;
                kinds[k as usize] += a;
                assert!(k != DUNES || d.z.abs() < 0.62, "dunes at the equator alone");
                if (m.h[c] as f64) < LEVEL {
                    wet[if d.z > 0.5 { 0 } else if d.z < -0.5 { 1 } else { 2 }] += a;
                } else {
                    assert!(k == SHORE || m.h[c] as f64 >= DRY, "seed {seed}: dry ground at {:.1} by the level", m.h[c]);
                }
            }
            eprintln!("seed {seed}: kinds {:?}, wet {:?}", kinds.map(|k| (k / all * 1000.0).round() / 10.0), wet.map(|k| (k / all * 1000.0).round() / 10.0));
            assert!(kinds.iter().all(|k| *k / all > 0.004), "{kinds:?}");
            assert!((0.12..0.4).contains(&(kinds[DUNES as usize] / all)));
            assert!(wet[0] / all > 0.015 && wet[0] > 3.0 * wet[1] && wet[2] < 0.05 * wet[0], "{wet:?}");
            let theta = m.climate.as_ref().unwrap().theta.iter().fold((f32::MAX, f32::MIN), |(a, b), &t| (a.min(t), b.max(t)));
            assert!(theta.0 > -190.0 && theta.1 < -165.0, "{theta:?}");
            let at = g.locate(DVec3::from_array(m.spawn));
            assert!((LEVEL + 2.0..LEVEL + 15.0).contains(&(m.h[at as usize] as f64)));
        }
    }
}
