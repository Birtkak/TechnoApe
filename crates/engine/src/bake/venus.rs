//! The crust of a planet under thick air (Venus): the bake of a body that circles the sun and whose list starts `crust`
//! and holds `climate` (`bodies::Planet::hot`). Real-world logic, the relief exaggerated for a small planet as
//! Terra's and Mars's is, each landform something to find:
//! - `crust`: rolling lava plains, two continents and some smaller highlands standing over them on lobed scarps, their
//!   top the oldest ground she has, crumpled into two crossing sets of ridges (**tesserae**); on the northern one a
//!   mountain range with the planet's top, its heights white with metal frost;
//! - `impacts`: a few wide, fresh craters. Small ones there are none: the air burns up what would have dug them;
//! - `volcanism`: what makes her ground young. Broad shield volcanoes with calderas, fields of small domes, steep flat
//!   **pancake domes**, **coronae** (rings of ridge and moat where a plume pushed the crust up and let it sink), long
//!   lava channels of one width (**canali**) and two rifts;
//!   From `world::PLUMES` on what lies deep decides where: **plumes** under the crust hold up broad rises crowned with shields and torn by
//!   three rifts each, coronae lie along the rifts and round the plumes' edges, old plumes let their ground sink, and at the highlands'
//!   edges the crust's root peels off and the ground sags in steps (`sinks`);
//! - `climate`: her air at rest on her map (`Climate::hot`): some 460 C at every latitude, day and night.
//!
//! What the game keeps is a `bake::Map` of `VERSION` (from 401) under its row's name (`mars::file`): per 8 m cell the
//! height and the kind (`KINDS`), and the climate her live air starts from. Its rock is read off the kinds (`province`),
//! as Luna's is.
use crate::same::Same;
use super::climate::Climate;
use super::grid::Grid;
use super::land::Rng;
use super::luna::{self, Crater, Land};
use super::mars::{angle, at, east, northward, smooth, toward, Work};
use super::{Map, Stage};
use fastnoise_lite::FastNoiseLite;
use glam::DVec3;
use rayon::prelude::*;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

/// Changes whenever this bake makes other ground or bytes: 400 + its own version.
pub const VERSION: u32 = 403;
/// Its maps of the worlds before `world::PLUMES`: volcanoes, coronae and rifts strewn by chance.
pub const BEFORE_PLUMES: u32 = 402;
/// Its maps before `world::SAME_MATHS`: the same bake with the system's own maths (`super::old`).
pub const BEFORE_SAME: u32 = 401;
/// Whether `version` is a map of such a crust.
pub fn is(version: u32) -> bool {
    (BEFORE_SAME..=VERSION).contains(&version)
}

/// The kinds, rows of `data/biomes.toml` after the molten plain.
pub const PLAIN: u8 = 53;
pub const TESSERA: u8 = 54;
pub const FLOW: u8 = 55;
pub const CORONA: u8 = 56;
pub const DOME: u8 = 57;
pub const CANALI: u8 = 58;
pub const FROST: u8 = 59;
pub const CRATER: u8 = 60;
pub const KINDS: [&str; 8] = ["volcanic plain", "tessera", "shield flow", "corona", "pancake dome", "lava channel", "metal frost peak", "bright crater"];

/// The rock province under a kind of ground (`data/rocks.toml`).
pub fn province(kind: u8) -> u8 {
    use super::rock::{VENUS_PLAINS, VENUS_SHIELDS, VENUS_TESSERA};
    match kind {
        TESSERA | FROST => VENUS_TESSERA,
        FLOW | DOME | CORONA => VENUS_SHIELDS,
        _ => VENUS_PLAINS,
    }
}

/// Columns per cell: 8 m, as Terra's (she is nearly as large).
const CELL: i32 = 8;
/// The plains' mean and the highlands' top, metres over the datum.
const PLAINS: f64 = -4.0;
const HIGHLAND: f64 = 84.0;
/// The mountain range's crest at most, m (columns end at 378), and the height metal frost lies from.
const TOP: f64 = 345.0;
const FROST_AT: f64 = 215.0;
/// The least crater the air lets through, m.
const D_MIN: f64 = 90.0;

/// A feature of the map, for its report and tests.
#[derive(Clone, Copy, Debug)]
pub struct Feature {
    pub kind: u8,
    pub c: DVec3,
    /// Its radius (a channel's or a rift's length), m.
    pub size: f64,
}

#[derive(Default)]
pub struct Stats {
    pub features: Vec<Feature>,
    /// Every kind's area, m^2, and mean height, m.
    pub area: [f64; 8],
    pub mean_h: [f64; 8],
    pub seconds: f64,
}

/// The bake of a list (`super::check`ed for a planet) that ends with a climate, and what it measured. `age`: the share of
/// Luna's craters her ground has collected (small: it is young).
pub fn run(stages: &[Stage], seed: i32, n: i32, age: f64) -> (Map, Stats) {
    run_v(stages, seed, n, age, VERSION)
}
/// `run` as the bake of version `v` made it (`BEFORE_PLUMES`; `BEFORE_SAME` within `super::old_map`).
pub fn run_v(stages: &[Stage], seed: i32, n: i32, age: f64, v: u32) -> (Map, Stats) {
    use Stage::*;
    super::check(stages, false).unwrap_or_else(|e| panic!("a bake of {stages:?}: {e}"));
    assert!(stages[0] == Crust && stages.contains(&Climate), "a planet's crust under thick air");
    let t0 = std::time::Instant::now();
    let r = n as f64 / (2.0 * PI / 3.0).sqrt();
    let mut rng = Rng::new(seed as u32 as u64 ^ 0x5665_6e75);
    let mut stats = Stats::default();
    let mut land = crust(seed, n, r, &mut rng, &mut stats);
    let mut climate = None;
    for (k, &st) in stages.iter().enumerate().skip(1) {
        super::report("the hot planet", k as f32 / stages.len() as f32);
        match st {
            Impacts => impacts(&mut land, &mut rng, age, &mut stats),
            Volcanism => {
                let heads = if v > BEFORE_PLUMES { plumes(&land, &mut rng) } else { Vec::new() };
                volcanism(&mut land, seed, &mut rng, &heads, &mut stats);
                if v > BEFORE_PLUMES {
                    sinks(&mut land, seed);
                }
            }
            Climate => climate = Some(self::Climate::hot(r, &land.g, &land.h)),
            _ => unreachable!("checked"),
        }
    }
    for h in &mut land.h {
        *h = h.clamp(-52.0, 372.0);
    }
    for c in 0..land.g.n() {
        let (a, k) = (land.g.area(c as u32) as f64, (land.kind[c] - PLAIN) as usize);
        stats.area[k] += a;
        stats.mean_h[k] += a * land.h[c] as f64;
    }
    for k in 0..KINDS.len() {
        stats.mean_h[k] /= stats.area[k].max(1e-9);
    }
    let spawn = luna::spawn(&land, CELL);
    let mut map = Map { version: v, seed, n, m: land.g.m as u32, h: land.h, biome: land.kind, spawn, climate, ..Map::empty() };
    map.finish(&map.to_bytes());
    stats.seconds = t0.elapsed().as_secs_f64();
    eprintln!("[bake] a hot planet's crust of seed {seed} planet {n}: {:.1} s", stats.seconds);
    (map, stats)
}

/// A highland's outline: how far inside its lobed edge (1 well inside, 0 out) a point `a` radians from its middle lies;
/// long along `along` by `long`.
struct Upland {
    c: DVec3,
    along: DVec3,
    a: f64,
    long: f64,
    height: f64,
}

/// The `crust` stage: plains and highlands, the tesserae's ridges and the range.
fn crust(seed: i32, n: i32, r: f64, rng: &mut Rng, stats: &mut Stats) -> Land {
    let m = (n / CELL).max(4) as usize;
    let g = Grid::new(m, r);
    // two continents: one near the north pole, one long along the equator; then smaller ones clear of them
    let north = (DVec3::Z + rng.dir() * 0.35).normalize();
    let eq = {
        let d = rng.dir();
        DVec3::new(d.x, d.y, 0.15 * d.z).normalize_or(DVec3::X)
    };
    let mut up = vec![
        Upland { c: north, along: east(north), a: 0.36, long: 1.5, height: HIGHLAND },
        Upland { c: eq, along: east(eq), a: 0.24, long: 2.6, height: HIGHLAND * 0.8 },
    ];
    for _ in 0..200 {
        let (c, a) = (rng.dir(), rng.range(0.07, 0.15));
        if up.len() < 8 && up.iter().all(|u| angle(u.c, c) > u.a * u.long + a + 0.12) {
            let turn = rng.range(0.0, PI);
            up.push(Upland { c, along: east(c) * turn.cos_same() + northward(c) * turn.sin_same(), a, long: 1.3, height: HIGHLAND * rng.range(0.45, 0.75) });
        }
    }
    stats.features.extend(up.iter().map(|u| Feature { kind: TESSERA, c: u.c, size: u.a * r }));
    let (broad, rough, wrinkle, lobe, warp) =
        (luna::noise(seed, 0x71, 1.0 / 1400.0, 3), luna::noise(seed, 0x72, 1.0 / 170.0, 3), luna::noise(seed, 0x73, 1.0 / 420.0, 1), luna::noise(seed, 0x74, 1.0 / 600.0, 3), luna::noise(seed, 0x75, 1.0 / 260.0, 2));
    // the tesserae's two sets of ridges, each highland's its own way
    let sets: Vec<[DVec3; 2]> = up
        .iter()
        .map(|u| {
            let w = rng.range(0.0, PI);
            let (e, nn) = (east(u.c), northward(u.c));
            let cross = w + rng.range(1.0, 1.5);
            [e * w.cos_same() + nn * w.sin_same(), e * cross.cos_same() + nn * cross.sin_same()]
        })
        .collect();
    // the range: along the northern continent, a third of the way to its edge
    let range_c = toward(north, northward(north), 0.10);
    let range_u = up[0].along;
    let cells: Vec<(f32, u8)> = (0..g.n() as u32)
        .into_par_iter()
        .map(|c| {
            let d = g.d(c);
            let p = d * r;
            // wrinkle ridges: thin low lines where the cooling lava was squeezed
            let line = (1.0 - (at(&wrinkle, p).abs() as f64 * 9.0).min(1.0)).powi_same(2);
            let mut h = PLAINS + 11.0 * at(&broad, p) as f64 + 1.6 * at(&rough, p) as f64 + 3.5 * line;
            let mut kind = PLAIN;
            for (k, u) in up.iter().enumerate() {
                let ang = angle(d, u.c);
                if ang > u.a * u.long * 1.6 {
                    continue;
                }
                let v = d - u.c * d.dot(u.c);
                let x = v.dot(u.along) / u.long;
                let y = v.dot(u.c.cross(u.along));
                let e = x.hypot_same(y) / u.a + 0.32 * at(&lobe, p) as f64;
                let w = 1.0 - smooth(0.86, 1.0, e);
                if w <= 0.0 {
                    continue;
                }
                let wob = 26.0 * at(&warp, p) as f64;
                let ridge = |a: DVec3, len: f64| 1.0 - ((p.dot(a) + wob) / len * PI).sin_same().abs();
                let crumple = 15.0 * ridge(sets[k][0], 74.0) + 9.0 * ridge(sets[k][1], 118.0) - 10.0;
                h += w * (u.height + 14.0 * at(&broad, p * 2.3) as f64 + crumple);
                if w > 0.55 {
                    kind = TESSERA;
                }
            }
            // the range, 0.26 rad long and 0.075 wide, its crest broken into peaks
            let v = d - range_c * d.dot(range_c);
            let (x, y) = (v.dot(range_u) / 0.26, v.dot(range_c.cross(range_u)) / 0.075);
            let q = x.hypot_same(y);
            if q < 1.3 && d.dot(range_c) > 0.0 {
                let crest = (1.0 - smooth(0.0, 1.3, q)) * (0.80 + 0.35 * at(&warp, p * 1.7) as f64 + 0.2 * at(&rough, p) as f64);
                h += (TOP - HIGHLAND) * crest.max(0.0);
            }
            if h > FROST_AT + 14.0 * at(&rough, p) as f64 {
                kind = FROST;
            }
            (h.min(TOP) as f32, kind)
        })
        .collect();
    Land { h: cells.iter().map(|c| c.0).collect(), kind: cells.iter().map(|c| c.1).collect(), g, r }
}

/// The `impacts` stage: Luna's power law cut off under `D_MIN`, every crater fresh, its floor and near debris bright.
fn impacts(land: &mut Land, rng: &mut Rng, age: f64, stats: &mut Stats) {
    let r = land.r;
    let count = (luna::K * age * 4.0 * PI * r * r / (D_MIN * D_MIN)).ceil() as usize;
    for _ in 0..count {
        let d = (D_MIN / rng.f().max(1e-12).sqrt()).min(0.075 * r);
        let c = rng.dir();
        if land.kind[land.g.locate(c) as usize] == FROST {
            continue;
        }
        let mut cr = Crater::new(c, d, 1.0, false, false);
        land.stamp(&mut cr, &[], false);
        let mut kind = std::mem::take(&mut land.kind);
        // (the debris fell in petals: the thick air stopped it short)
        let (e1, e2) = (east(c), northward(c));
        let turn = rng.range(0.0, TAU);
        Work::each(land, c, 1.1 * d / r, |cell, ang| {
            let v = land.g.d(cell as u32) - c;
            let w = v.dot(e2).atan2_same(v.dot(e1)) + turn;
            if ang * r < d * (0.72 + 0.2 * (3.0 * w).sin_same()) {
                kind[cell] = CRATER;
            }
        });
        land.kind = kind;
        stats.features.push(Feature { kind: CRATER, c, size: 0.5 * d });
    }
}

/// A plume: hot rock rising from deep in the mantle, its head spread out under the crust (plume tectonics: with no plates to move, this
/// is what shapes her). A young one holds the ground up; an old one has cooled and let it sink.
struct Plume {
    c: DVec3,
    /// Its head's radius, rad.
    a: f64,
    /// How hard it pushes, 0.5 to 1.
    push: f64,
    old: bool,
    /// The ways its rifts run from it, unit tangents.
    arms: Vec<DVec3>,
}

/// Where the plumes rise: five, their heads clear of each other, on the plains, the last two old ones. A young one tears the crust three
/// ways, one of them toward the next young one, as rifts join the great rises of the real Venus.
fn plumes(land: &Land, rng: &mut Rng) -> Vec<Plume> {
    let mut out: Vec<Plume> = Vec::new();
    // (a little closer at each hundred tries, so that a small planet with wide highlands has its five too)
    for k in 0..600 {
        let (c, a) = (rng.dir(), rng.range(0.30, 0.44));
        let gap = 1.0 - k as f64 / 1000.0;
        if out.len() < 5 && land.kind[land.g.locate(c) as usize] == PLAIN && out.iter().all(|p| angle(p.c, c) > (p.a + a) * gap) {
            let old = out.len() >= 3;
            out.push(Plume { c, a, push: rng.range(0.6, 1.0), old, arms: Vec::new() });
        }
    }
    let young: Vec<DVec3> = out.iter().filter(|p| !p.old).map(|p| p.c).collect();
    for (k, p) in out.iter_mut().enumerate().filter(|p| !p.1.old) {
        let to = young[(k + 1) % young.len()] - p.c;
        let first = (to - p.c * to.dot(p.c)).normalize_or(east(p.c));
        let side = p.c.cross(first);
        p.arms = (0..3).map(|n| n as f64 * TAU / 3.0 + if n == 0 { 0.0 } else { rng.range(-0.35, 0.35) }).map(|w| first * w.cos_same() + side * w.sin_same()).collect();
    }
    out
}

/// The rise over each plume's head, highest over its middle; over an old one a shallow bowl in a low swell.
fn rises(land: &mut Land, heads: &[Plume], seed: i32) {
    let (r, swell) = (land.r, luna::noise(seed, 0x83, 1.0 / 700.0, 2));
    for p in heads {
        let mut h = std::mem::take(&mut land.h);
        Work::each(land, p.c, 1.2 * p.a, |cell, ang| {
            let x = ang / p.a * (1.0 + 0.16 * at(&swell, land.g.d(cell as u32) * r) as f64);
            let up = if p.old { 16.0 * (1.0 - smooth(0.55, 1.0, x)) - 24.0 * (1.0 - smooth(0.0, 0.6, x)) } else { 62.0 * p.push * (1.0 - smooth(0.0, 1.0, x)) };
            h[cell] += up as f32;
        });
        land.h = h;
    }
}

/// Where the crust's root peels off and sinks into the mantle (lithospheric delamination; `vents::sinks`, read off the kinds and so left as
/// they are): the edge of a highland sagged in steps along ring faults, its floor flat with lava.
fn sinks(land: &mut Land, seed: i32) {
    let (r, crack) = (land.r, luna::noise(seed, 0x84, 1.0 / 90.0, 2));
    for v in crate::vents::sinks(&land.kind, land.g.m, r) {
        let mut h = std::mem::take(&mut land.h);
        let wide = 1.5 * v.reach;
        let floor = h[land.g.locate(v.dir) as usize].min(PLAINS as f32) as f64 - 14.0;
        Work::each(land, v.dir, 1.4 * wide / r, |cell, ang| {
            let x = ang * r / wide * (1.0 + 0.14 * at(&crack, land.g.d(cell as u32) * r) as f64);
            let was = h[cell] as f64;
            // three steps down from the edge, each a fault's scarp
            let down = [0.95, 0.76, 0.58].iter().map(|e| 1.0 - smooth(e - 0.05, *e, x)).sum::<f64>() / 3.0;
            // (a low shoulder where the crust bends before it breaks)
            h[cell] = (was + (floor - was) * down + 5.0 * smooth(0.95, 1.02, x) * (1.0 - smooth(1.02, 1.35, x))) as f32;
        });
        land.h = h;
    }
}

/// A rift from `c` along `head`, `len` rad long: a trough torn across the plains, shoulders raised beside it. Its path.
fn rift(land: &mut Land, rng: &mut Rng, c: DVec3, mut head: DVec3, len: f64, stats: &mut Stats) -> Vec<DVec3> {
    let r = land.r;
    let half = 0.012 * r;
    let mut d = c;
    let mut path = Vec::new();
    let step = 6.0 / r;
    for _ in 0..(len / step) as usize {
        head = bend(d, head, rng.range(-0.012, 0.012));
        d = (d + head * step).normalize();
        path.push(d);
    }
    cut(land, &path, half * 2.2, |h, q, s| {
        let ends = (PI * s).sin_same().powf_same(0.6);
        let q = q * 2.2;
        h + ends * if q < 1.0 { -34.0 * (1.0 - smooth(0.45, 1.0, q)) + 7.0 * smooth(0.8, 1.0, q) } else { 7.0 * (1.0 - smooth(1.0, 2.2, q)) }
    }, |q, k| if q * 2.2 < 0.8 && k == PLAIN { CANALI } else { k });
    stats.features.push(Feature { kind: CANALI, c, size: len * r });
    path
}

/// A shield volcano `a` rad in radius: broad and low, a caldera on top, flows running out in tongues.
fn shield(land: &mut Land, rng: &mut Rng, tongue: &FastNoiseLite, c: DVec3, a: f64, stats: &mut Stats) {
    let r = land.r;
    let (base, top) = (land.h[land.g.locate(c) as usize] as f64, rng.range(95.0, 190.0));
    let rc = rng.range(0.07, 0.12);
    let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
    Work::each(land, c, 1.35 * a, |cell, ang| {
        let p = land.g.d(cell as u32) * r;
        let x = ang / a * (1.0 + 0.3 * at(tongue, p) as f64 * smooth(0.3, 0.9, ang / a));
        if x >= 1.0 {
            return;
        }
        let flank = |x: f64| (1.0 - x.powf_same(1.4)).max(0.0).powf_same(1.5);
        let mut v = top * flank(x) + 2.0 * at(tongue, p * 2.0) as f64 * smooth(rc, 2.0 * rc, x) * (1.0 - smooth(0.85, 1.0, x));
        if x < rc {
            v = top * flank(rc) - 0.14 * top * (1.0 - smooth(0.75 * rc, rc, x));
        }
        // (laid on the ground there is, level with its own base toward the top)
        h[cell] = (h[cell] as f64 + (base - h[cell] as f64) * (1.0 - smooth(0.4, 0.9, x)) + v) as f32;
        if kind[cell] != FROST {
            kind[cell] = FLOW;
        }
    });
    (land.h, land.kind) = (h, kind);
    stats.features.push(Feature { kind: FLOW, c, size: a * r });
}

/// A corona `rm` m in radius.
fn corona(land: &mut Land, tongue: &FastNoiseLite, crack: &FastNoiseLite, c: DVec3, rm: f64, stats: &mut Stats) {
    let r = land.r;
    let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
    Work::each(land, c, 1.6 * rm / r, |cell, ang| {
        let p = land.g.d(cell as u32) * r;
        let x = ang * r / rm + 0.10 * at(tongue, p) as f64;
        let bump = |at: f64, w: f64| (-((x - at) / w).powi_same(2)).exp_same();
        // two rings of ridge and a moat round a sunken middle, cracked
        let v = 17.0 * bump(0.92, 0.075) + 9.0 * bump(0.70, 0.06) - 11.0 * bump(1.16, 0.10) - 5.0 * (1.0 - smooth(0.3, 0.65, x));
        let c = if x < 0.65 { (1.0 - (at(crack, p).abs() as f64 * 12.0).min(1.0)) * 4.0 } else { 0.0 };
        h[cell] += ((v - c) * (1.0 - smooth(1.3, 1.6, x))) as f32;
        if x < 1.25 && kind[cell] == PLAIN {
            kind[cell] = CORONA;
        }
    });
    (land.h, land.kind) = (h, kind);
    stats.features.push(Feature { kind: CORONA, c, size: rm });
}

/// The `volcanism` stage. The large ones are placed over the plumes (`heads`; none before `world::PLUMES`: by chance), the small by the
/// ground there is.
fn volcanism(land: &mut Land, seed: i32, rng: &mut Rng, heads: &[Plume], stats: &mut Stats) {
    let r = land.r;
    let km2 = 4.0 * PI * r * r / 1e6;
    let (tongue, crack) = (luna::noise(seed, 0x81, 1.0 / 110.0, 2), luna::noise(seed, 0x82, 1.0 / 70.0, 2));
    let on = |land: &Land, c: DVec3| land.kind[land.g.locate(c) as usize];
    let mut shields: Vec<(DVec3, f64)> = Vec::new();
    let coronae = ((0.055 * km2) as usize).clamp(6, 24);
    if heads.is_empty() {
        for _ in 0..2 {
            let c = plain(land, rng);
            let w = rng.range(0.0, TAU);
            let head = east(c) * w.cos_same() + northward(c) * w.sin_same();
            let len = rng.range(0.7, 1.1);
            rift(land, rng, c, head, len, stats);
        }
        for _ in 0..400 {
            let c = rng.dir();
            let a = rng.range(0.09, 0.17);
            if shields.len() >= 9 || on(land, c) != PLAIN || !shields.iter().all(|s| angle(s.0, c) > s.1 + a + 0.05) {
                continue;
            }
            shield(land, rng, &tongue, c, a, stats);
            shields.push((c, a));
        }
        for _ in 0..coronae {
            let c = plain(land, rng);
            let rm = rng.range(150.0, 340.0).min(0.09 * r);
            corona(land, &tongue, &crack, c, rm, stats);
        }
    } else {
        rises(land, heads, seed);
        let mut torn: Vec<DVec3> = Vec::new();
        for p in heads {
            for (k, &arm) in p.arms.iter().enumerate() {
                let len = p.a * if k == 0 { rng.range(1.7, 2.2) } else { rng.range(1.0, 1.5) };
                torn.extend(rift(land, rng, p.c, arm, len, stats));
            }
        }
        // a great shield over each young plume's middle, smaller ones between its rifts
        for p in heads.iter().filter(|p| !p.old) {
            let a = 0.11 + 0.06 * p.push;
            shield(land, rng, &tongue, p.c, a, stats);
            shields.push((p.c, a));
            for k in 0..p.arms.len() {
                let between = p.arms[k] + p.arms[(k + 1) % 3];
                let a = rng.range(0.07, 0.11);
                let c = toward(p.c, between, p.a * rng.range(0.75, 0.95));
                if shields.len() < 10 && on(land, c) == PLAIN && shields.iter().all(|s| angle(s.0, c) > s.1 + a) {
                    shield(land, rng, &tongue, c, a, stats);
                    shields.push((c, a));
                }
            }
        }
        // the largest coronae where an old plume let its ground sink; the others along the rifts and round the heads' edges
        for p in heads.iter().filter(|p| p.old) {
            corona(land, &tongue, &crack, p.c, (0.42 * p.a * r).min(0.16 * r), stats);
        }
        for k in 0..coronae {
            let rm = rng.range(130.0, 300.0).min(0.08 * r);
            for _ in 0..40 {
                let p = &heads[(rng.f() * heads.len() as f64) as usize % heads.len()];
                let w = rng.range(0.0, TAU);
                let c = if k % 2 == 0 && !torn.is_empty() { torn[(rng.f() * torn.len() as f64) as usize % torn.len()] } else { toward(p.c, east(p.c) * w.cos_same() + northward(p.c) * w.sin_same(), p.a * rng.range(0.95, 1.2)) };
                if matches!(on(land, c), PLAIN | CANALI) && shields.iter().all(|s| angle(s.0, c) * r > 0.8 * s.1 * r + rm) {
                    corona(land, &tongue, &crack, c, rm, stats);
                    break;
                }
            }
        }
    }
    // the canali: one width from end to end for kilometres, winding
    for _ in 0..((0.03 * km2) as usize).clamp(4, 14) {
        let c = plain(land, rng);
        let w0 = rng.range(0.0, TAU);
        let (mut d, mut head) = (c, east(c) * w0.cos_same() + northward(c) * w0.sin_same());
        let (half, step) = (rng.range(11.0, 17.0), 5.0);
        let (wave, phase) = (rng.range(260.0, 520.0), rng.range(0.0, TAU));
        let len = rng.range(1800.0, 4200.0);
        let mut path = Vec::new();
        for k in 0..(len / step) as usize {
            head = bend(d, head, 0.022 * (k as f64 * step / wave * TAU + phase).sin_same() + rng.range(-0.01, 0.01));
            d = (d + head * (step / r)).normalize();
            if on(land, d) != PLAIN {
                break;
            }
            path.push(d);
        }
        if path.len() < 80 {
            continue;
        }
        let size = path.len() as f64 * step;
        cut(land, &path, half * 1.5, |h, q, s| {
            let q = q * 1.5;
            let ends = smooth(0.0, 0.04, s) * (1.0 - smooth(0.96, 1.0, s));
            h + ends * if q < 1.0 { -9.0 * (1.0 - smooth(0.55, 1.0, q)) } else { 1.5 * (1.0 - smooth(1.0, 1.5, q)) }
        }, |q, k| if q * 1.5 < 0.9 { CANALI } else { k });
        stats.features.push(Feature { kind: CANALI, c, size });
    }
    // the pancake domes, in twos and threes: thick lava that heaped up flat with steep sides
    for _ in 0..((0.07 * km2) as usize).clamp(8, 32) {
        let c0 = plain(land, rng);
        let mut c = c0;
        for _ in 0..2 + (rng.f() * 2.0) as usize {
            let rm = rng.range(38.0, 75.0);
            let high = rng.range(13.0, 22.0);
            let base = land.h[land.g.locate(c) as usize] as f64;
            if on(land, c) == PLAIN {
                let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
                Work::each(land, c, rm / r, |cell, ang| {
                    let x = ang * r / rm;
                    // (a pit where it sank back in the middle)
                    let v = base + high * (1.0 - smooth(0.80, 1.0, x)) - 4.0 * (1.0 - smooth(0.08, 0.2, x));
                    h[cell] = h[cell].max(v as f32);
                    if x < 0.97 {
                        kind[cell] = DOME;
                    }
                });
                (land.h, land.kind) = (h, kind);
                stats.features.push(Feature { kind: DOME, c, size: rm });
            }
            let w = rng.range(0.0, TAU);
            c = toward(c, east(c) * w.cos_same() + northward(c) * w.sin_same(), 1.8 * rm / r);
        }
    }
    // the small domes: fields of low cones, a few metres high
    for _ in 0..((0.12 * km2) as usize).clamp(10, 60) {
        let c0 = plain(land, rng);
        for _ in 0..10 + (rng.f() * 14.0) as usize {
            let w = rng.range(0.0, TAU);
            let c = toward(c0, east(c0) * w.cos_same() + northward(c0) * w.sin_same(), rng.range(10.0, 260.0) / r);
            let (rm, high) = (rng.range(16.0, 34.0), rng.range(4.0, 11.0));
            if on(land, c) != PLAIN {
                continue;
            }
            let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
            Work::each(land, c, rm / r, |cell, ang| {
                let x = ang * r / rm;
                h[cell] += (high * (1.0 - x).max(0.0).min(0.85)) as f32;
                if x < 0.7 {
                    kind[cell] = FLOW;
                }
            });
            (land.h, land.kind) = (h, kind);
        }
    }
}

/// A point of open plain.
fn plain(land: &Land, rng: &mut Rng) -> DVec3 {
    let mut c = rng.dir();
    for _ in 0..200 {
        if land.kind[land.g.locate(c) as usize] == PLAIN {
            break;
        }
        c = rng.dir();
    }
    c
}

/// The heading `head` at `d`, turned `by` radians and laid level again.
pub(super) fn bend(d: DVec3, head: DVec3, by: f64) -> DVec3 {
    let h = (head - d * head.dot(d)).normalize();
    h * by.cos_same() + d.cross(h) * by.sin_same()
}

/// Reshapes the ground within `half` m of a path: each cell's height by (its height, its distance as a share of `half`,
/// how far along), its kind by (the distance, its kind).
pub(super) fn cut(land: &mut Land, path: &[DVec3], half: f64, shape: impl Fn(f64, f64, f64) -> f64, kind: impl Fn(f64, u8) -> u8) {
    let r = land.r;
    let mut near: HashMap<usize, (f32, f32)> = HashMap::new();
    for (k, &p) in path.iter().enumerate() {
        let s = k as f32 / path.len().max(2) as f32;
        Work::each(land, p, half / r, |cell, ang| {
            let q = (ang * r / half) as f32;
            let e = near.entry(cell).or_insert((f32::INFINITY, 0.0));
            if q < e.0 {
                *e = (q, s);
            }
        });
    }
    for (&c, &(q, s)) in near.iter().filter(|e| e.1 .0 < 1.0) {
        land.h[c] = shape(land.h[c] as f64, q as f64, s as f64) as f32;
        land.kind[c] = kind(q as f64, land.kind[c]);
    }
}

impl Stats {
    /// One JSON line: the kinds' shares and heights, how many of each feature.
    pub fn json(&self, map: &Map) -> String {
        let all: f64 = self.area.iter().sum();
        let kinds: Vec<String> = KINDS.iter().enumerate().map(|(k, n)| format!("\"{n}\": [{:.4}, {:.1}, {}]", self.area[k] / all, self.mean_h[k], self.features.iter().filter(|f| f.kind as usize == PLAIN as usize + k).count())).collect();
        format!(
            "{{\"seed\": {}, \"n\": {}, \"cells\": {}, \"seconds\": {:.2}, \"hash\": \"{:016x}\", \"kinds_share_mean_h_count\": {{{}}}, \"lowest\": {:.1}, \"highest\": {:.1}}}",
            map.seed, map.n, map.h.len(), self.seconds, map.hash, kinds.join(", "), map.h.iter().fold(f32::MAX, |a, &b| a.min(b)), map.h.iter().fold(f32::MIN, |a, &b| a.max(b))
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VENUS: [Stage; 4] = [Stage::Crust, Stage::Impacts, Stage::Volcanism, Stage::Climate];

    /// Every kind is on the map at two sizes and seeds, within the world's columns; plains most of it, the highlands high
    /// over them, frost only on the heights, and no small crater.
    #[test]
    fn the_map_has_her_landforms() {
        for (seed, n) in [(1, 1536), (2, 3072)] {
            let (m, s) = run(&VENUS, seed, n, 0.02);
            println!("{}", s.json(&m));
            let all: f64 = s.area.iter().sum();
            let k = |kind: u8| (kind - PLAIN) as usize;
            assert!(m.h.iter().all(|h| (-56.0..378.0).contains(h)));
            assert!(s.area.iter().all(|a| *a > 0.0), "{:?}", s.area);
            assert!(s.area[k(PLAIN)] / all > 0.4, "plains {:.2}", s.area[k(PLAIN)] / all);
            assert!(s.mean_h[k(TESSERA)] > s.mean_h[k(PLAIN)] + 35.0 && s.mean_h[k(FROST)] > 200.0, "{:?}", s.mean_h);
            assert!(s.features.iter().filter(|f| f.kind == CRATER).all(|f| 2.0 * f.size >= D_MIN.min(0.075 * m.radius()) - 1e-6));
        }
    }

    /// The same twice, and back from its bytes with its climate: some 460 C at the pole as at the equator, colder up high.
    #[test]
    fn the_bake_repeats_and_reads_back_hot() {
        let a = run(&VENUS, 7, 1536, 0.02).0;
        assert_eq!(a.hash, run(&VENUS, 7, 1536, 0.02).0.hash);
        let b = Map::from_bytes(&a.to_bytes()).unwrap();
        assert_eq!((b.hash, &b.biome, b.climate.is_some()), (a.hash, &a.biome, true));
        let mid = b.m as f64 / 2.0;
        for face in 0..6 {
            let (t, h) = (b.temp(face, mid, mid).unwrap(), b.height(face, mid, mid, 0));
            assert!((430.0..480.0).contains(&t), "face {face}: {t} C at {h} m");
        }
    }

    /// What Venus's live air costs beside Terra's of the same world, a job of the grid each second on its worker
    /// (cargo test -p engine --profile play --lib venus_weather_cost -- --ignored --nocapture; PLANET= another size).
    #[test]
    #[ignore]
    fn venus_weather_cost() {
        let n: i32 = std::env::var("PLANET").map_or(1536, |v| v.parse().unwrap());
        let rows = crate::bodies::of(crate::world::GENERATION);
        let row = rows.iter().find(|r| r.name == "Venus").unwrap();
        let terra = Map::bake_with(1, n, &crate::bake::land::Params::default());
        let venus = run(&VENUS, 1, ((n as f64 / row.size.unwrap() / 32.0).round() * 32.0) as i32, 0.02).0;
        for (name, map) in [("Terra", &terra), ("Venus", &venus)] {
            let c = map.climate.as_ref().unwrap();
            let year = crate::world::year_of(n, crate::world::REAL);
            let mut w = if name == "Terra" { crate::weather::Weather::new(c, None, year) } else { crate::weather::Weather::elsewhere(c, year, crate::sky::DAY * -243.0, 0.0) }.unwrap();
            let (mut ms, mut seen) = (Vec::new(), -1.0);
            for tick in 0..60_000u64 {
                w.tick(tick, tick as f64);
                if w.view().t != seen {
                    seen = w.view().t;
                    ms.push(w.view().ms);
                }
            }
            ms.sort_by(f32::total_cmp);
            let v = w.view();
            let wind: Vec<f32> = v.wind.iter().map(|w| w[0].hypot(w[1])).collect();
            let (lo, hi) = v.theta.iter().fold((f32::MAX, f32::MIN), |(a, b), &t| (a.min(t), b.max(t)));
            println!("{name}: {} columns, {} jobs, a job {:.3} ms (p50 {:.3}, worst {:.3}); wind mean {:.2} worst {:.2} m/s, aloft {:.1}; {lo:.1} to {hi:.1} C", wind.len(), ms.len(), ms.iter().sum::<f32>() / ms.len() as f32, ms[ms.len() / 2], ms[ms.len() - 1], wind.iter().sum::<f32>() / wind.len() as f32, wind.iter().fold(0f32, |a, &b| a.max(b)), v.aloft.iter().map(|l| l[crate::bake::air::LAYERS - 1][0].hypot(l[crate::bake::air::LAYERS - 1][1])).sum::<f32>() / wind.len() as f32);
        }
    }
}
