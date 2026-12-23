//! The crust of a moon its giant kneads until it melts (Io): no crater at all, since fresh lava and falling sulfur bury each
//! one within a few million years. Every landform is one the real moon has, the relief exaggerated as Terra's is:
//! - `crust`: plains of sulfur lying in broad steps, each step the edge of an old layer; a dozen mountains that no lava built:
//!   slabs of crust as wide as a county, broken loose under the weight of new lava and tipped up, steep on one side;
//! - `volcanism`: the **paterae**, sunken pits with steep walls and flat black floors, most with a lake of lava that has
//!   never gone out, one of them many times wider than the rest, with an island in it; long black flows out of them; round
//!   the greatest a **red ring** where the plume's sulfur falls, round others a white one of frozen sulfur dioxide;
//! - `ice`: white sulfur dioxide frost on the low plains near the equator's cold side, dark red-brown ground at the poles.
//!
//! The lava lakes are the map's `volcanoes`, which `world::volcano` fills, heats and lights as it does Terra's.
use crate::same::Same;
use super::jovian::{by_area, bend, line, noise, round, smooth, way, Stats, Work};
use super::luna;
use super::mars::toward;
use super::volcano::Volcano;
use super::{Map, Stage};
use glam::DVec3;
use std::f64::consts::{PI, TAU};

/// Changes whenever this bake makes other ground or bytes.
pub const VERSION: u32 = 601;

/// The kinds of ground, as they follow `FIRST` in `data/biomes.toml`, each with its colour on the globe.
pub const FIRST: u8 = super::crusts::first(VERSION);
pub const PLAIN: u8 = FIRST;
pub const FROST: u8 = FIRST + 1;
pub const RED: u8 = FIRST + 2;
pub const PATERA: u8 = FIRST + 3;
pub const FLOW: u8 = FIRST + 4;
pub const MOUNTAIN: u8 = FIRST + 5;
pub const POLAR: u8 = FIRST + 6;
pub const KINDS: [(&str, [u8; 3]); 7] = [
    ("sulfur plain", [222, 196, 92]),
    ("sulfur frost field", [234, 230, 208]),
    ("red plume ring", [188, 74, 38]),
    ("patera floor", [46, 36, 34]),
    ("black lava flow", [62, 52, 46]),
    ("tilted mountain", [176, 146, 92]),
    ("dark polar sulfur", [128, 82, 46]),
];
/// Its rock provinces (`data/rocks.toml`), and the one under each kind.
pub const PROVINCES: [(&str, [f32; 3]); 3] = [("sulfur beds", [225.0, 195.0, 80.0]), ("lava pits", [120.0, 50.0, 40.0]), ("tipped crust", [150.0, 130.0, 100.0])];
pub fn province(kind: usize) -> usize {
    match FIRST + kind as u8 {
        PATERA | FLOW => 1,
        MOUNTAIN => 2,
        _ => 0,
    }
}
/// The ground's mean, C (the real one's 110 K, over the whole moon alike).
pub const GROUND_C: f32 = -163.0;
/// The columns of the size these numbers are for (its row's at a 4 km Terra): a larger one has as many to the square metre.
const BASE: i32 = 1760;

/// The plains' mean height over the datum, m, and the steps they lie in.
const PLAINS: f64 = 26.0;
const STEP: f64 = 9.0;
const MOUNTAINS: usize = 11;
/// The pits, and how many of them hold a lava lake; the first is the greatest.
const PATERAE: usize = 26;
const LIVE: usize = 14;

/// The bake of a list (`super::check`ed for a moon), its stages in order.
pub fn run(stages: &[Stage], seed: i32, n: i32, _age: f64, _high: f64) -> (Map, Stats) {
    assert!(stages[0] == Stage::Crust && !stages.contains(&Stage::Impacts), "a moon without a crater: {stages:?}");
    let mut w = crust(seed, n);
    let mut lakes = Vec::new();
    for st in &stages[1..] {
        match st {
            Stage::Volcanism => lakes = volcanism(&mut w),
            Stage::Ice => frost(&mut w),
            _ => unreachable!("not a stage of this moon: {st:?}"),
        }
    }
    w.finish(VERSION, FIRST, KINDS.len(), lakes)
}

fn crust(seed: i32, n: i32) -> Work {
    let (broad, edge, rough) = (luna::noise(seed, 0xa1, 1.0 / 620.0, 3), luna::noise(seed, 0xa2, 1.0 / 90.0, 3), luna::noise(seed, 0xa3, 1.0 / 40.0, 2));
    let mut w = Work::new(seed, n, 0x496f, |p| {
        // steps: the broad swell cut into layers, each edge a ragged scarp
        let v = (22.0 * noise(&broad, p) + 2.5 * noise(&edge, p)) / STEP;
        let (whole, part) = (v.floor(), v - v.floor());
        (PLAINS + STEP * (whole + smooth(0.40, 0.60, part)) + 0.8 * noise(&rough, p), PLAIN)
    });
    // the mountains: slabs tipped up, a cliff at the high edge, slumped ground at its foot
    let ragged = luna::noise(seed, 0xa4, 1.0 / 130.0, 4);
    let mut put: Vec<DVec3> = Vec::new();
    let mut tries = 0;
    let mountains = by_area(MOUNTAINS, n, BASE);
    while put.len() < mountains && tries < 400 * mountains {
        tries += 1;
        let c = w.rng.dir();
        if put.iter().any(|o| (*o - c).length() * w.r < 455.0) {
            continue;
        }
        let first = put.is_empty();
        let (long, wide) = (w.rng.range(120.0, 230.0), w.rng.range(75.0, 125.0));
        let high = if first { 215.0 } else { w.rng.range(70.0, 165.0) };
        let a = w.rng.range(0.0, TAU);
        let (e1, e2) = (way(c, a), c.cross(way(c, a)));
        let r = w.r;
        w.dab(c, 1.6 * long, |p, _, h, kind| {
            let v = p - c * r;
            let g = 0.30 * noise(&ragged, p);
            let (x, y) = (v.dot(e1) / long, v.dot(e2) / wide);
            let q = x.hypot_same(y) + g;
            if q >= 1.0 {
                return;
            }
            // rising along the slab's width to the cliff at y = 0.75
            let up = smooth(-1.0, 0.72, y + 0.5 * g) * (1.0 - smooth(0.74, 0.92, y + 0.5 * g)) * (1.0 - smooth(0.55, 1.0, x.abs() + g));
            let ridge = 1.0 + 0.35 * noise(&ragged, p * 2.6);
            *h += (high * up * ridge) as f32;
            if up > 0.12 {
                *kind = MOUNTAIN;
            }
        });
        w.mark(MOUNTAIN, c, long);
        put.push(c);
    }
    w
}

/// The pits, their lakes and flows, the rings of what they throw. The lava lakes.
fn volcanism(w: &mut Work) -> Vec<Volcano> {
    let (r, seed) = (w.r, w.seed);
    let ragged = luna::noise(seed, 0xa5, 1.0 / 75.0, 3);
    let bare: Vec<(DVec3, f64)> = w.stats.of(MOUNTAIN).map(|f| (f.c, f.size)).collect();
    // where the pits lie: clear of the mountains and of each other, the greatest away from the poles
    let mut pits: Vec<(DVec3, f64)> = Vec::new();
    // (as many as find room in `TRIES` throws: a test's small world holds few)
    let more = |count: usize| by_area(count, w.n, BASE);
    let (paterae, live_ones, ringed, red_ones, flowing) = (more(PATERAE), more(LIVE), more(9), more(4), more(LIVE + 4));
    let mut gap = 330.0;
    for _ in 0..super::jovian::TRIES {
        if pits.len() == paterae {
            break;
        }
        let c = w.rng.dir();
        let rad = if pits.is_empty() { 135.0 } else { w.rng.range(34.0, 72.0) };
        gap = (gap - 0.02f64).max(150.0);
        let clear = |o: DVec3, by: f64| (o - c).length() * r > by;
        if (pits.is_empty() && c.z.abs() > 0.4) || !bare.iter().all(|b| clear(b.0, b.1 + rad + 30.0)) || !pits.iter().all(|p| clear(p.0, p.1 + rad + gap * 0.5)) {
            continue;
        }
        pits.push((c, rad));
    }
    // the rings first, so the flows and floors lie on them: red round the great plumes, frost round some lesser ones
    for (k, &(c, rad)) in pits.iter().enumerate().take(ringed) {
        let red = k < red_ones;
        let (at, thick) = if red { (rad + w.rng.range(170.0, 260.0), 55.0) } else { (rad + w.rng.range(60.0, 110.0), 45.0) };
        w.dab(c, at + 2.0 * thick, |p, dist, _, kind| {
            let off = (dist + 45.0 * noise(&ragged, p) - at).abs() / thick;
            if off < 1.0 + 0.5 * noise(&ragged, p * 3.0) && *kind == PLAIN {
                *kind = if red { RED } else { FROST };
            }
        });
        w.mark(if red { RED } else { FROST }, c, at);
    }
    // the flows: long, winding, a little over the ground, breaking up into fingers
    for &(c, rad) in pits.iter().take(flowing) {
        for a in round(2, &mut w.rng) {
            let len = w.rng.range(180.0, 620.0);
            let half = w.rng.range(13.0, 30.0);
            let (wave, phase) = (w.rng.range(120.0, 300.0), w.rng.range(0.0, TAU));
            let from = toward(c, way(c, a), 0.7 * rad / r);
            let head = bend(from, way(c, a), 0.0);
            let path = line(from, head, len, 4.0, r, |m| 0.035 * (m / wave * TAU + phase).sin_same());
            w.draw(&path, 1.5 * half, |p, x, s, h, kind| {
                let edge = (1.0 - 0.45 * s) * (1.0 + 0.7 * noise(&ragged, p * 1.6)) / 1.5;
                if x.abs() < edge && *kind != MOUNTAIN {
                    *h += (2.6 * (1.0 - smooth(0.6, 1.0, x.abs() / edge)) + 0.4) as f32;
                    *kind = FLOW;
                }
            });
            w.mark(FLOW, from, len);
        }
    }
    // the pits: a wall, a flat floor, and in a live one a bowl for its lake
    let mut lakes = Vec::new();
    for (k, &(c, rad)) in pits.iter().enumerate() {
        let deep = if k == 0 { 24.0 } else { w.rng.range(12.0, 21.0) };
        let level = w.height(c) - deep;
        let level = level.max(-20.0);
        let live = k < live_ones;
        let lake = (0.62 * rad).max(14.0);
        let bowl = 9.0;
        let isle = if k == 0 { 0.30 * rad } else { 0.0 };
        let mut rim = f64::MAX;
        w.dab(c, 1.35 * rad, |p, dist, h, kind| {
            // (a pit's wall wanders, its lake's shore does not: the lake is a circle in the world)
            let x = dist / (rad * (1.0 + 0.22 * noise(&ragged, p)));
            let floor = if live { level - bowl * (1.0 - smooth(0.85 * lake, lake, dist)) } else { level };
            let floor = if isle > 0.0 { floor + 1.7 * bowl * (1.0 - smooth(0.55 * isle, isle, dist)) } else { floor };
            let t = smooth(0.90, 1.02, x);
            *h = (*h as f64 * t + (floor + 0.4 * noise(&ragged, p * 4.0)) * (1.0 - t)) as f32;
            if x < 1.0 {
                *kind = PATERA;
            } else {
                rim = rim.min(*h as f64);
            }
        });
        w.mark(PATERA, c, rad);
        if live {
            let chamber_r = 9.0f64;
            lakes.push(Volcano {
                cell: w.land.g.locate(c),
                radius: rad as f32,
                summit: level as f32,
                crater: lake as f32,
                depth: bowl as f32,
                chamber: (level - 60.0) as f32,
                chamber_r: chamber_r as f32,
                conduit: 3.0,
                alive: true,
            });
        }
    }
    lakes
}

/// Frozen sulfur dioxide on the low flat plains, and the poles' dark ground.
fn frost(w: &mut Work) {
    let patch = luna::noise(w.seed, 0xa6, 1.0 / 260.0, 3);
    let r = w.r;
    for c in 0..w.land.g.n() {
        if w.land.kind[c] != PLAIN {
            continue;
        }
        let d = w.land.g.d(c as u32);
        let (v, lat) = (noise(&patch, d * r), d.z.abs().min(1.0).asin_same());
        if lat > 0.30 * PI + 0.35 * v {
            w.land.kind[c] = POLAR;
        } else if v > 0.22 && (w.land.h[c] as f64) < PLAINS + STEP {
            w.land.kind[c] = FROST;
        }
    }
}
