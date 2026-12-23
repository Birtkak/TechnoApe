//! The crust of a moon of ice over a sea (Europa): smooth from far off, all cracks from near. Hardly a crater, since the ice is
//! made new from below. Every landform is one the real moon has, the relief exaggerated as Terra's is:
//! - `crust`: bright plains crossed by thousands of ridges, laid one over the other as the tide bends the shell: the great
//!   red-brown **lines** that run a third of the way round it, a trough between two ridges; smaller ones; and **cycloids**, chains
//!   of arcs, each arc a day's crack; grey **bands** where the ice was pulled apart and new ice welled up;
//! - then the **chaos**: ground where the sea came near and the ice broke into rafts that drifted, tipped and froze in again;
//!   and dark spots and low domes, where warm ice rose;
//! - `impacts`: a few young craters, white, and one with rings round it, where something went through to the water;
//! - `ice`: frost on the poles.
//!
//! Under the chaos the sea is within reach (`data/caves.toml` "ice sea", `SEA`).
use crate::same::Same;
use super::jovian::{by_area, by_width, line, noise, round, smooth, way, Patches, Stats, Work, TRIES};
use super::luna;
use super::{Map, Stage};
use glam::DVec3;
use std::f64::consts::{PI, TAU};

/// Changes whenever this bake makes other ground or bytes.
pub const VERSION: u32 = 621;

/// The kinds of ground, as they follow `FIRST` in `data/biomes.toml`, each with its colour on the globe.
pub const FIRST: u8 = super::crusts::first(VERSION);
pub const PLAIN: u8 = FIRST;
pub const LINE: u8 = FIRST + 1;
pub const BAND: u8 = FIRST + 2;
pub const CHAOS: u8 = FIRST + 3;
pub const RAFT: u8 = FIRST + 4;
pub const CLEAN: u8 = FIRST + 5;
pub const KINDS: [(&str, [u8; 3]); 6] = [
    ("ridged ice plain", [214, 216, 212]),
    ("red ridge", [152, 96, 66]),
    ("grey ice band", [168, 178, 184]),
    ("chaos ice", [172, 124, 94]),
    ("ice raft", [200, 198, 190]),
    ("clean white ice", [240, 244, 248]),
];
/// Its rock provinces (`data/rocks.toml`), and the one under each kind.
pub const PROVINCES: [(&str, [f32; 3]); 2] = [("ice shell", [200.0, 215.0, 230.0]), ("thin ice", [70.0, 130.0, 190.0])];
pub fn province(kind: usize) -> usize {
    matches!(FIRST + kind as u8, CHAOS | RAFT) as usize
}
/// The ground's mean, C (the real one's 100 K at its equator).
pub const GROUND_C: f32 = -165.0;
/// The columns of the size these numbers are for (its row's at a 4 km Terra): a larger one has as many to the square metre.
const BASE: i32 = 1504;
/// The sea's level, m over the datum: what the ice floats at, and how high its water comes up a shaft.
pub const SEA: f64 = 21.0;

/// The plains' mean height over the datum, m.
const PLAINS: f64 = 34.0;
/// Fields of chaos, and how far each reaches, m.
const FIELDS: usize = 9;

/// The bake of a list (`super::check`ed for a moon), its stages in order.
pub fn run(stages: &[Stage], seed: i32, n: i32, _age: f64, _high: f64) -> (Map, Stats) {
    assert!(stages[0] == Stage::Crust && !stages.contains(&Stage::Volcanism), "a shell of ice: {stages:?}");
    let mut w = crust(seed, n);
    chaos(&mut w);
    for st in &stages[1..] {
        match st {
            Stage::Impacts => impacts(&mut w),
            Stage::Ice => frost(&mut w),
            _ => unreachable!("not a stage of this moon: {st:?}"),
        }
    }
    w.finish(VERSION, FIRST, KINDS.len(), Vec::new())
}

/// A ridge's height across it: two crests and the trough between them, 1 at a crest; `x` from -1 to 1.
fn double(x: f64) -> f64 {
    let a = x.abs();
    smooth(1.0, 0.45, a) - 1.15 * smooth(0.34, 0.0, a)
}

fn crust(seed: i32, n: i32) -> Work {
    let (broad, fine) = (luna::noise(seed, 0xb1, 1.0 / 420.0, 3), luna::noise(seed, 0xb2, 1.0 / 60.0, 2));
    let mut w = Work::new(seed, n, 0x4575_726f, |p| (PLAINS + 5.0 * noise(&broad, p) + 1.2 * noise(&fine, p), PLAIN));
    let r = w.r;
    // the oldest: a ball of yarn of low ridges over everything, short and close
    for _ in 0..(r * r / 2600.0) as usize {
        let c = w.rng.dir();
        let (a, len, half, high) = (w.rng.range(0.0, TAU), w.rng.range(120.0, 520.0), w.rng.range(9.0, 14.0), w.rng.range(1.2, 2.8));
        let turn = w.rng.range(-0.004, 0.004);
        let path = line(c, way(c, a), len, 4.0, r, |_| turn);
        w.draw(&path, half, |_, x, s, h, _| *h += (high * double(x) * smooth(0.0, 0.08, s) * smooth(1.0, 0.92, s)) as f32);
    }
    // bands: the shell pulled apart, smooth grey ice between, faint ribs along it
    for _ in 0..by_width(7, n, BASE) {
        let c = w.rng.dir();
        let (a, len, half) = (w.rng.range(0.0, TAU), r * w.rng.range(0.5, 1.1), w.rng.range(22.0, 42.0));
        let turn = w.rng.range(-0.006, 0.006);
        let path = line(c, way(c, a), len, 5.0, r, |_| turn);
        w.draw(&path, half, |p, x, s, h, kind| {
            let wide = (PI * s).sin_same().max(0.0).sqrt();
            if x.abs() < wide {
                let flat = smooth(1.0, 0.8, x.abs() / wide);
                *h = (*h as f64 * (1.0 - flat) + flat * (PLAINS + 2.5 + 0.9 * (x * 5.0 * PI).cos_same() + 0.5 * noise(&fine, p))) as f32;
                *kind = BAND;
            }
        });
        w.mark(BAND, c, len);
    }
    // the cycloids: arcs end to end, a cusp between each two
    for _ in 0..by_area(9, n, BASE) {
        let c = w.rng.dir();
        let (a, arc) = (w.rng.range(0.0, TAU), w.rng.range(110.0, 190.0));
        let per = 4.0;
        let path = line(c, way(c, a), arc * w.rng.range(5.0, 9.0), per, r, |m| {
            // through each arc it turns one way, at the cusp it springs back
            let k = (m / arc).fract();
            if k < per / arc { -1.5 } else { 1.5 * per / arc }
        });
        let len = path.len() as f64 * per;
        w.draw(&path, 11.0, |_, x, _, h, kind| {
            *h += (3.6 * double(x)) as f32;
            if x.abs() < 0.7 {
                *kind = LINE;
            }
        });
        w.mark(LINE, c, len);
    }
    // the great lines, over all of it
    let wide = by_width(6, n, BASE);
    for k in 0..by_width(26, n, BASE) {
        let c = w.rng.dir();
        let (a, len) = (w.rng.range(0.0, TAU), r * w.rng.range(0.9, 2.2));
        let (half, high) = if k < wide { (w.rng.range(24.0, 30.0), w.rng.range(9.0, 13.0)) } else { (w.rng.range(13.0, 20.0), w.rng.range(4.5, 8.0)) };
        let turn = w.rng.range(-0.002, 0.002);
        let path = line(c, way(c, a), len, 5.0, r, |_| turn);
        w.draw(&path, 1.5 * half, |p, x, s, h, kind| {
            let end = smooth(0.0, 0.06, s) * smooth(1.0, 0.94, s);
            let x = 1.5 * x;
            if x.abs() < 1.0 {
                *h += (high * end * double(x) * (1.0 + 0.25 * noise(&fine, p * 0.7))) as f32;
            }
            // the stain reaches past the ridge, ragged
            if end > 0.3 && x.abs() < 1.15 + 0.6 * noise(&fine, p) {
                *kind = LINE;
            }
        });
        w.mark(LINE, c, len);
    }
    w
}

/// The broken ground: rafts of the old shell, each at its own height and tilt, in low rubble.
fn chaos(w: &mut Work) {
    let r = w.r;
    let (edge, rubble) = (luna::noise(w.seed, 0xb3, 1.0 / 110.0, 3), luna::noise(w.seed, 0xb4, 1.0 / 14.0, 2));
    // rafts some 40 m across
    let count = (4.0 * PI * r * r / (42.0 * 42.0)) as usize;
    let mut fields: Vec<(DVec3, f64)> = Vec::new();
    // (as many as find room: a test's small world holds few)
    for _ in 0..TRIES {
        if fields.len() == by_area(FIELDS, w.n, BASE) {
            break;
        }
        let c = w.rng.dir();
        let size = if fields.is_empty() { 260.0 } else { w.rng.range(110.0, 190.0) };
        if fields.iter().all(|f| (f.0 - c).length() * r > f.1 + size + 60.0) {
            fields.push((c, size));
        }
    }
    for (c, size) in fields {
        // the patches of this field alone, on a sphere's worth of them near it
        let near = (size * 1.4 / r).min(1.0);
        let here = (count as f64 * near * near / 4.0).max(12.0) as usize;
        let mut rafts = Patches::of(Vec::new());
        let mut gap = 36.0;
        while rafts.c.len() < here {
            let (a, out) = (w.rng.range(0.0, TAU), size * 1.4 * w.rng.f().sqrt());
            let d = super::mars::toward(c, way(c, a), out / r);
            gap = (gap - 0.01f64).max(8.0);
            if rafts.c.iter().all(|o| (*o - d).length() * r > gap) {
                rafts.c.push(d);
            }
        }
        let tips: Vec<(f64, f64, f64, f64)> = rafts.c.iter().map(|_| (w.rng.range(-3.0, 8.0), w.rng.range(0.0, TAU), w.rng.range(0.03, 0.26), w.rng.f())).collect();
        w.dab(c, 1.4 * size, |p, dist, h, kind| {
            let x = dist / (size * (1.0 + 0.45 * noise(&edge, p)));
            if x >= 1.0 {
                return;
            }
            let (k, inside) = rafts.at(p / r);
            let (up, a, tilt, luck) = tips[k];
            // toward the middle fewer rafts are left whole
            let whole = luck > 0.25 + 0.35 * (1.0 - x);
            let low = PLAINS - 7.0 + 2.6 * noise(&rubble, p);
            let v = if whole && inside * r > 3.0 {
                *kind = RAFT;
                *h as f64 + up + tilt * (p - rafts.c[k] * r).dot(way(rafts.c[k], a))
            } else {
                *kind = CHAOS;
                low
            };
            let t = smooth(1.0, 0.93, x);
            *h = (*h as f64 * (1.0 - t) + v * t) as f32;
        });
        w.mark(CHAOS, c, size);
    }
    // spots and domes: warm ice risen under the shell
    for k in 0..by_area(46, w.n, BASE) {
        let c = w.rng.dir();
        if w.kind(c) != PLAIN {
            continue;
        }
        let size = w.rng.range(18.0, 42.0);
        let up = if k % 2 == 0 { w.rng.range(5.0, 11.0) } else { -w.rng.range(3.0, 7.0) };
        w.dab(c, 1.4 * size, |p, dist, h, kind| {
            let x = dist / (size * (1.0 + 0.3 * noise(&edge, p * 2.0)));
            if x < 1.0 {
                *h += (up * smooth(1.0, 0.45, x)) as f32;
                if up < 0.0 && *kind == PLAIN {
                    *kind = CHAOS;
                }
            }
        });
    }
}

/// A few young craters, and the ringed one.
fn impacts(w: &mut Work) {
    let r = w.r;
    w.craters(0.035, 12.0, 0.05, |w, c, d, _| {
        if d < 16.0 {
            return;
        }
        w.dab(c, 0.9 * d, |_, dist, _, kind| {
            if dist < 0.8 * d {
                *kind = CLEAN;
            }
        });
        w.mark(CLEAN, c, 0.5 * d);
    });
    // the ringed one: the hole closed again, flat; the shell broke round it in circles
    let mut c = w.rng.dir();
    for _ in 0..TRIES {
        if w.stats.of(CHAOS).all(|f| (f.c - c).length() * r > f.size + 260.0) {
            break;
        }
        c = w.rng.dir();
    }
    let rad = 70.0;
    w.dab(c, 3.9 * rad, |_, dist, h, kind| {
        let x = dist / rad;
        if x < 1.0 {
            *h = (*h as f64 + (PLAINS - 3.0 - *h as f64) * smooth(1.0, 0.8, x)) as f32;
            *kind = CLEAN;
        } else {
            let k = ((x - 1.35) / 0.45).round();
            if (0.0..=5.0).contains(&k) {
                let off = (x - 1.35 - 0.45 * k).abs() * rad;
                *h -= (6.5 * (1.0 - 0.12 * k) * smooth(6.5, 1.5, off)) as f32;
                if off < 4.5 {
                    *kind = LINE;
                }
            }
        }
    });
    w.mark(CLEAN, c, rad);
    // (rays: straight splashes of clean ice)
    for a in round(9, &mut w.rng) {
        let len = w.rng.range(200.0, 420.0);
        let path = line(super::mars::toward(c, way(c, a), rad / r), way(c, a), len, 5.0, r, |_| 0.0);
        w.draw(&path, 9.0, |_, x, s, _, kind| {
            if x.abs() < 1.0 - s && *kind == PLAIN {
                *kind = CLEAN;
            }
        });
    }
}

fn frost(w: &mut Work) {
    let patch = luna::noise(w.seed, 0xb5, 1.0 / 190.0, 3);
    let r = w.r;
    for c in 0..w.land.g.n() {
        let d = w.land.g.d(c as u32);
        if w.land.kind[c] == PLAIN && d.z.abs() + 0.12 * noise(&patch, d * r) > 0.86 {
            w.land.kind[c] = CLEAN;
        }
    }
}
