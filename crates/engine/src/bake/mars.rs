//! A planet's crust without plates (planet-model.md step 5a, 0167-mars-bake): the bake of a body that circles
//! the sun and lists `crust` first (`bodies::Planet`), the Mars-like planet's. Real-world logic, the relief
//! exaggerated for a planet of 2.3 km as Terra's is (ADR 0043, 0060), each landform something to find:
//! - `crust`: the dichotomy: low smooth northern plains (`SHARE` of the surface), high old southern highlands and
//!   a scarp between them;
//! - `impacts`: two giant basins in the highlands, then Luna's craters (`luna::K`'s power law times the row's `age`,
//!   her crater shapes), each kept only where the ground it fell on is older than it: the plains were laid at
//!   `T_PLAINS`, so their older craters lie buried; with `volcanism` listed, those after `T_VOLC` fall after it;
//! - `volcanism`: one plate over a hot spot, dead now: a bulge on the dichotomy's edge, lava plains over it, three
//!   shields in a row on it and one far larger past its edge, each with a summit caldera; lava tubes marked down
//!   their flanks (as Luna's map marks hers, for the cave run); the great canyon the crust tore as the bulge rose
//!   (along the dichotomy, away from the giant); then the young craters;
//! - `erosion`, long ago and dry now: chaos at the canyon's end and the outflow channels it burst into the plains;
//!   the drainage of Terra's bake (`land::drain`) to the old shore of the northern plains, whose valley networks are
//!   carved into the highlands (their beds kept as the map's dry `rivers`), the lake beds they filled in crater
//!   floors and the basins, and deltas at their mouths;
//! - `ice`: layered polar caps with spiral troughs, frost on the floors of high-latitude craters.
//!
//! What the game will keep is a `bake::Map` of `VERSION` (Terra's maps count from 1, Luna's from 101, a planet's
//! crust's from 201): per 4 m cell the height and the kind (`KINDS`, after Luna's), the valleys' beds and the tubes'
//! balls, kept under `file`'s name. Nothing reads where a player lands: the map's `spawn` is picked after the last
//! stage.
use crate::same::Same;
use super::grid::Grid;
use super::land::{self, Rng};
use super::luna::{self, Crater, Land};
use super::{Map, Reach, Stage};
use crate::bodies::Planet;
use fastnoise_lite::FastNoiseLite;
use glam::DVec3;
use rayon::prelude::*;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::Instant;

/// Changes whenever this bake makes other ground or bytes: 200 + its own version.
pub const VERSION: u32 = 203;
/// Its maps before `world::SAME_MATHS`: the same bake with the system's own maths (`super::old`).
pub const BEFORE_SAME: u32 = 202;
/// Whether `version` is a map of a planet's crust.
pub fn is(version: u32) -> bool {
    version == VERSION || version == BEFORE_SAME
}

/// The kinds, after Luna's (rows of `data/biomes.toml` to come, with the run that puts the planet in the world).
pub const HIGHLAND: u8 = 22;
pub const PLAIN: u8 = 23;
pub const LAVA: u8 = 24;
pub const SHIELD: u8 = 25;
pub const CANYON: u8 = 26;
pub const CHAOS: u8 = 27;
pub const CHANNEL: u8 = 28;
pub const SEDIMENT: u8 = 29;
pub const DELTA: u8 = 30;
pub const CAP: u8 = 31;
pub const FROST: u8 = 32;
pub const KINDS: [&str; 11] = ["cratered highland", "dust plain", "lava plain", "basalt shield", "canyon floor", "chaos", "outflow channel", "sediment basin", "delta", "polar ice", "frost"];

/// The rock province of a kind of ground (`data/rocks.toml`): her map keeps no rock field, as Luna's keeps none.
pub fn province(kind: u8) -> u8 {
    use super::rock::{MARS_CAPS, MARS_CRUST, MARS_LAKES, MARS_LAVA, MARS_PLAINS};
    match kind {
        PLAIN | CHANNEL => MARS_PLAINS,
        LAVA | SHIELD => MARS_LAVA,
        CANYON | SEDIMENT | DELTA => MARS_LAKES,
        CAP => MARS_CAPS,
        _ => MARS_CRUST,
    }
}

/// Columns per cell: 4 m cells (Terra's 8, Luna's 2).
const CELL: i32 = 4;
/// Metres over the world's sea datum: the highlands' mean and the plains'.
const HIGH: f32 = 40.0;
const LOW: f32 = -25.0;
/// The plains' share of the surface (the real northern lowlands about a third), and the scarp's half width, rad.
const SHARE: f64 = 0.38;
const SCARP: f64 = 0.035;
/// Craters from `D_MIN` m (smaller ones the dust filled) to `D_MAX` of the radius.
const D_MIN: f64 = 12.0;
const D_MAX: f64 = 0.1;
/// When (0 the oldest crust, 1 now) the plains were laid, and the lava over the bulge.
const T_PLAINS: f32 = 0.8;
const T_VOLC: f32 = 0.9;
/// The northern plains' old shore, m: where the valleys' water met standing water.
const SHORE: f32 = -12.0;
/// The giant's summit at most, m (the world's columns end at `world::AMP` less a tree: 378).
const TOP: f32 = 360.0;
/// A giant basin's depth at most, m: 0.045 of its width reaches it near n 3328; on larger planets the basins
/// stay this deep, so their floors (with craters in them) stay over the world's floor (-56).
const BASIN_DEP: f64 = 66.0;
/// The drained area a valley starts at, m^2.
const A_VALLEY: f32 = 6e4;
/// The bulge's radius, rad, and height, m.
const RB: f64 = 0.6;
const HB: f64 = 70.0;

/// A shield volcano as the volcanism stage built it.
#[derive(Clone, Copy, Debug)]
pub struct Shield {
    pub c: DVec3,
    /// Its radius, m.
    pub radius: f64,
    /// The ground round its foot, its caldera's rim and how deep the caldera is, m.
    pub base: f32,
    pub summit: f32,
    pub caldera: f32,
    pub giant: bool,
}

/// What the bake measured, for its report, its pictures and its tests.
#[derive(Default)]
pub struct Stats {
    /// The plains' centre, and their share of the surface.
    pub north: DVec3,
    pub lowland: f64,
    /// Every crater: its centre, diameter (m) and whether it can still be seen.
    pub craters: Vec<(DVec3, f64, bool)>,
    pub basins: Vec<(DVec3, f64)>,
    pub bulge: DVec3,
    pub shields: Vec<Shield>,
    /// The canyon's axis, from the bulge, and its length, m.
    pub canyon: Vec<DVec3>,
    pub canyon_m: f64,
    /// The outflow channels' axes, from the chaos.
    pub channels: Vec<Vec<DVec3>>,
    /// Valley cells, and their mouths: into the plains, a basin, a lake bed, other ground (younger lava).
    pub valleys: usize,
    pub mouths: [usize; 4],
    pub deltas: usize,
    /// Every kind's area, m^2, and its mean height, m.
    pub area: [f64; 11],
    pub mean_h: [f64; 11],
    /// Tubes, their balls, and the pits open to the sky.
    pub tubes: usize,
    pub balls: usize,
    pub pits: usize,
    pub stages: Vec<(&'static str, f64)>,
    pub seconds: f64,
}

pub(super) fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
pub(super) fn angle(a: DVec3, b: DVec3) -> f64 {
    a.dot(b).clamp(-1.0, 1.0).acos_same()
}
/// The point `s` radians from `c` toward the tangent direction `u`.
pub(super) fn toward(c: DVec3, u: DVec3, s: f64) -> DVec3 {
    let u = (u - c * u.dot(c)).normalize();
    (c * s.cos_same() + u * s.sin_same()).normalize()
}
/// The local east and north at `c` (+z the pole).
pub(super) fn east(c: DVec3) -> DVec3 {
    DVec3::Z.cross(c).normalize_or(DVec3::X)
}
pub(super) fn northward(c: DVec3) -> DVec3 {
    c.cross(east(c))
}
pub(super) fn at(n: &FastNoiseLite, p: DVec3) -> f32 {
    n.get_noise_3d(p.x as f32, p.y as f32, p.z as f32)
}

/// A bake of a planet's crust under way: its ground and kinds, when each cell's surface was last made, its craters
/// and features.
pub struct Work {
    seed: i32,
    n: i32,
    r: f64,
    rng: Rng,
    land: Land,
    /// When each cell's surface was last made, 0 the oldest crust .. 1 now: a crater older than it is buried.
    age: Vec<f32>,
    /// The crust's lowland.
    low: Vec<bool>,
    north: DVec3,
    theta0: f64,
    craters: Vec<Crater>,
    young: Vec<Crater>,
    canyon: Vec<DVec3>,
    tubes: Vec<(u32, f32, f32)>,
    rivers: Vec<Reach>,
    stats: Stats,
    t0: Instant,
}

impl Work {
    /// Every cell within `a` radians of `c`, with its angle.
    pub(super) fn each(land: &Land, c: DVec3, a: f64, mut f: impl FnMut(usize, f64)) {
        let r = land.r;
        land.cap(c, 2.0 * (0.5 * a.min(PI)).sin_same() * r * 1.0001, |cell, dist| f(cell, 2.0 * (dist / (2.0 * r)).min(1.0).asin_same()));
    }
}

/// The bake of a list (`super::check`ed for a planet) on a planet's crust, the stages in its order, and what it
/// measured; `age` is the row's (`bodies::Planet`).
pub fn run(stages: &[Stage], seed: i32, n: i32, age: f64) -> (Map, Stats) {
    use Stage::*;
    super::check(stages, false).unwrap_or_else(|e| panic!("a bake of {stages:?}: {e}"));
    assert_eq!(stages[0], Crust, "a planet's crust");
    // the title menu's bar ("Making the universe"): each stage as it starts
    let say = |k: usize| {
        let what = match stages[k] {
            Impacts => "the planet's craters",
            Volcanism => "the planet's volcanoes",
            Erosion => "the planet's dry valleys",
            Ice => "the planet's ice",
            _ => "the planet's crust",
        };
        super::report(what, k as f32 / stages.len() as f32);
    };
    say(0);
    let mut lap = Instant::now();
    let mut w = crust(seed, n);
    w.stats.stages.push(("crust", lap.elapsed().as_secs_f64()));
    super::body_lap("mars", "crust", &mut lap);
    for (k, &st) in stages.iter().enumerate().skip(1) {
        say(k);
        lap = Instant::now();
        let name = match st {
            Impacts => (impacts(&mut w, stages.contains(&Volcanism), age), "impacts").1,
            Volcanism => (volcanism(&mut w), "volcanism").1,
            Erosion => (erosion(&mut w), "erosion").1,
            Ice => (ice(&mut w), "ice").1,
            Plates | Crust | Climate | Life => unreachable!("checked: one crust, nothing of plates; one with a climate is `venus`'s"),
        };
        w.stats.stages.push((name, lap.elapsed().as_secs_f64()));
        super::body_lap("mars", name, &mut lap);
    }
    let out = w.finish();
    super::body_lap("mars", "finish", &mut lap);
    out
}

/// The `crust` stage: the dichotomy. The plains are a cap round a centre near the north pole (the seed tilts it),
/// lobed; the highlands rough and old, the plains smooth and laid at `T_PLAINS`.
pub fn crust(seed: i32, n: i32) -> Work {
    let t0 = Instant::now();
    let m = (n / CELL).max(4) as usize;
    let r = n as f64 / (2.0 * PI / 3.0).sqrt();
    let mut rng = Rng::new(seed as u32 as u64 ^ 0x4d61_7273);
    let north = (DVec3::Z + rng.dir() * 0.45).normalize();
    let theta0 = (1.0 - 2.0 * SHARE).acos_same();
    let (lobes, rough, region) = (luna::noise(seed, 0x31, 1.0 / 900.0, 3), luna::noise(seed, 0x32, 1.0 / 180.0, 4), luna::noise(seed, 0x33, 1.0 / 1200.0, 2));
    let g = Grid::new(m, r);
    let cells: Vec<(f32, bool)> = (0..g.n() as u32)
        .into_par_iter()
        .map(|c| {
            let (d, p) = (g.d(c), g.d(c) * r);
            let b = theta0 + 0.25 * at(&lobes, p) as f64;
            let t = smooth(b - SCARP, b + SCARP, angle(d, north)) as f32;
            // the highlands rise away from the plains, as the real ones slope north: their water ran to the plains
            let hi = HIGH - 12.0 + 24.0 * smooth(theta0, PI, angle(d, north)) as f32 + 9.0 * at(&rough, p) + 5.0 * at(&region, p);
            let lo = LOW + 1.5 * at(&rough, p);
            (lo + (hi - lo) * t, t < 0.5)
        })
        .collect();
    let low: Vec<bool> = cells.iter().map(|c| c.1).collect();
    let land = Land { h: cells.iter().map(|c| c.0).collect(), kind: low.iter().map(|&l| if l { PLAIN } else { HIGHLAND }).collect(), g, r };
    let age = low.iter().map(|&l| if l { T_PLAINS } else { 0.0 }).collect();
    let stats = Stats { north, ..Stats::default() };
    Work { seed, n, r, rng, land, age, low, north, theta0, craters: Vec::new(), young: Vec::new(), canyon: Vec::new(), tubes: Vec::new(), rivers: Vec::new(), stats, t0 }
}

/// A giant basin: a deep flat floor, steep walls and a broad low rim, older than everything on it.
fn basin(land: &mut Land, c: DVec3, d: f64) {
    // deep for its width on a small planet, but never deeper than the world's columns hold under the highlands
    let (rb, dep, rim) = (0.5 * d / land.r, (0.045 * d).min(BASIN_DEP), 10.0);
    let h0 = land.h[land.g.locate(c) as usize] as f64;
    let mut h = std::mem::take(&mut land.h);
    Work::each(land, c, 1.5 * rb, |cell, a| {
        let x = a / rb;
        let p = if x < 1.0 { -dep * (1.0 - smooth(0.55, 1.0, x)) + rim * smooth(0.8, 1.0, x) } else { rim * (1.0 - smooth(1.0, 1.5, x)) };
        let w = smooth(1.15, 0.85, x);
        h[cell] = (w * (h0 + p) + (1.0 - w) * (h[cell] as f64 + p)) as f32;
    });
    land.h = h;
}

/// The `impacts` stage: two giant basins on the highlands, then Luna's power law of craters, each kept where the
/// ground it fell on is older than it, stamped oldest first; with `volcanism` listed those after `T_VOLC` wait for it.
pub fn impacts(w: &mut Work, volcanism: bool, age: f64) {
    let Work { r, rng, land, age: made, north, theta0, craters, young, stats, .. } = w;
    let r = *r;
    for k in 0..2 {
        let c = loop {
            let c = rng.dir();
            if angle(c, *north) > *theta0 + 0.45 && stats.basins.iter().all(|b| angle(c, b.0) > 1.2) {
                break c;
            }
        };
        let d = r * if k == 0 { rng.range(0.6, 0.72) } else { rng.range(0.38, 0.48) };
        basin(land, c, d);
        stats.basins.push((c, d));
    }
    let count = (luna::K * age * 4.0 * PI * r * r / (D_MIN * D_MIN)) as usize;
    let d_max = D_MAX * r;
    let mut all = Vec::new();
    for _ in 0..count {
        let d = D_MIN / rng.f().max(1e-12).sqrt();
        let (c, t) = (rng.dir(), rng.f());
        if d <= d_max && t as f32 >= made[land.g.locate(c) as usize] {
            all.push(Crater::new(c, d, t, false, false));
        }
    }
    all.sort_by(|a, b| a.t.total_cmp(&b.t));
    let split = if volcanism { all.partition_point(|c| (c.t as f32) < T_VOLC) } else { all.len() };
    *young = all.split_off(split);
    for cr in &mut all {
        land.stamp(cr, &[], false);
    }
    *craters = all;
}

/// The `volcanism` stage: the bulge, its lava plains, the shields and their calderas and tubes, the canyon, then the
/// craters younger than the lava.
pub fn volcanism(w: &mut Work) {
    let Work { seed, r, rng, land, age, north, theta0, craters, young, canyon, tubes, stats, .. } = w;
    let (seed, r, north) = (*seed, *r, *north);
    let (e1, e2) = (north.any_orthonormal_vector(), north.cross(north.any_orthonormal_vector()));
    // the bulge: on the dichotomy's edge, the highland side, the azimuth nearest the equator far from the basins
    let a = *theta0 + 0.15;
    let phi0 = rng.range(0.0, TAU);
    let score = |p: DVec3| p.z.abs() + if stats.basins.iter().all(|b| angle(p, b.0) > 1.3) { 0.0 } else { 1.0 };
    let c = (0..64)
        .map(|k| {
            let phi = phi0 + k as f64 / 64.0 * TAU;
            (north * a.cos_same() + (e1 * phi.cos_same() + e2 * phi.sin_same()) * a.sin_same()).normalize()
        })
        .min_by(|p, q| score(*p).total_cmp(&score(*q)))
        .unwrap();
    stats.bulge = c;
    let (wrinkle, lobe) = (luna::noise(seed, 0x41, 1.0 / 40.0, 2), luna::noise(seed, 0x42, 1.0 / 500.0, 2));
    let dome = |d: DVec3| {
        let x = angle(d, c) / RB;
        if x < 1.0 { HB * (1.0 - x * x).powi_same(2) } else { 0.0 }
    };
    // the bulge rises and lava floods its low ground: craters older than it drown, high rims stand out
    let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
    Work::each(land, c, 1.35 * 1.3 * RB, |cell, ang| {
        let p = land.g.d(cell as u32) * r;
        let up = dome(p.normalize());
        let mut v = h[cell] as f64 + up;
        let xl = ang / (1.35 * RB * (1.0 + 0.2 * at(&lobe, p) as f64));
        if xl < 1.0 {
            let level = up + 44.0 + (-20.0 - 44.0) * smooth(0.6, 1.0, xl);
            if v < level {
                v = level + 0.6 * at(&wrinkle, p) as f64;
                kind[cell] = LAVA;
                age[cell] = T_VOLC;
            }
        }
        h[cell] = v as f32;
    });
    (land.h, land.kind) = (h, kind);

    // the shields: three in a row across the bulge (north-east to south-west), and the giant past its north-west edge
    let (ea, no) = (east(c), northward(c));
    let turn = rng.range(-0.3, 0.3);
    let ne = (no + ea).normalize() * turn.cos_same() + (no - ea).normalize() * turn.sin_same();
    let mut plan: Vec<(DVec3, f64, Option<f32>)> = [-0.24, 0.0, 0.24].iter().map(|&s| (toward(c, ne, s + rng.range(-0.03, 0.03)), rng.range(0.13, 0.16), None)).collect();
    let tw = rng.range(-0.25, 0.25);
    let nw = (no - ea).normalize() * tw.cos_same() + (no + ea).normalize() * tw.sin_same();
    plan.push((toward(c, nw, RB * rng.range(0.9, 1.05)), 0.3, Some(TOP - rng.range(0.0, 12.0) as f32)));
    // (the domes: lobes of a few hundred metres on the outline, flow tongues of 90 m on it and down the flanks)
    let (outline, tongue) = (luna::noise(seed, 0x43, 1.0 / 320.0, 2), luna::noise(seed, 0x44, 1.0 / 90.0, 2));
    for (sc, rad, top) in plan {
        let giant = top.is_some();
        // wide and gently flanked (the giant's a little less so)
        let rad = rad * if giant { 1.25 } else { 1.35 };
        let (e3, n3) = (east(sc), northward(sc));
        let base = (0..16).map(|k| land.h[land.g.locate(toward(sc, e3 * (k as f64 / 16.0 * TAU).cos_same() + n3 * (k as f64 / 16.0 * TAU).sin_same(), rad)) as usize]).sum::<f32>() / 16.0;
        let summit = top.unwrap_or(base + rng.range(150.0, 190.0) as f32) as f64;
        let (rc, scarp): (f64, f64) = if giant { (0.13, 35.0) } else { (0.1, 0.0) };
        // the flank's height over its foot at x of the way out: flat on top, steepest two
        // thirds out, level where it meets the plain
        let flank = |x: f64| (1.0 - x.powf_same(1.6)).max(0.0).powf_same(1.4);
        let hh = (summit - base as f64 - scarp) / flank(rc);
        let cd = 0.07 * hh;
        // the giant's caldera is two, nested
        let inner = toward(sc, e3 * rng.range(-1.0, 1.0) + n3 * rng.range(-1.0, 1.0), 0.05 * rad);
        let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
        Work::each(land, sc, 1.35 * rad, |cell, ang| {
            let p = land.g.d(cell as u32) * r;
            // a dome's foot runs out in lobes and tongues of lava, not a circle; its summit is where it was
            let (lobe, flow) = (at(&outline, p) as f64, at(&tongue, p) as f64);
            let x = ang / (rad * (1.0 + smooth(0.45, 1.1, ang / rad) * (0.22 * lobe + 0.02 * flow)));
            if x >= 1.0 {
                return;
            }
            let wall = scarp * (1.0 - smooth(0.9, 0.95, x));
            let mut v = base as f64 + hh * flank(x) + wall;
            // its foot lies on the ground as it is there (no step where the ground is under the foot's level),
            // and flows a few metres high run down the flank
            v += (h[cell] as f64 - base as f64) * smooth(0.7, 1.0, x) + 2.5 * flow * smooth(rc, 2.0 * rc, x) * (1.0 - smooth(0.8, 1.0, x));
            if x < rc {
                v = summit - cd * (1.0 - smooth(0.7 * rc, rc, x));
            }
            if giant {
                let x2 = angle(land.g.d(cell as u32), inner) / (0.06 * rad);
                v = v.min(summit - 1.6 * cd * (1.0 - smooth(0.6, 1.0, x2)));
            }
            if v >= h[cell] as f64 - 1.0 && x < 0.97 {
                kind[cell] = SHIELD;
                age[cell] = T_VOLC;
            }
            h[cell] = h[cell].max(v as f32);
        });
        (land.h, land.kind) = (h, kind);
        stats.shields.push(Shield { c: sc, radius: rad * r, base, summit: summit as f32, caldera: cd as f32, giant });
    }

    // lava tubes down the flanks: balls of air under a roof, pits where it fell in (cut by the cave run)
    for sh in stats.shields.clone() {
        let rad = sh.radius / r;
        for _ in 0..if sh.giant { 5 } else { 2 } {
            let w0 = rng.range(0.0, TAU);
            let out = east(sh.c) * w0.cos_same() + northward(sh.c) * w0.sin_same();
            let mut d = toward(sh.c, out, rad * rng.range(0.18, 0.3));
            let mut head = out;
            let rt = rng.range(4.0, 6.5);
            let steps = (0.7 * sh.radius / (1.2 * rt)) as u64;
            let pits = [rng.u64() % steps.max(1), rng.u64() % steps.max(1)];
            let mut any = false;
            for s in 0..steps {
                let cell = land.g.locate(d);
                let (_, i, j) = land.g.fij(cell);
                let edge = (rt / CELL as f64) as usize + 2;
                if land.kind[cell as usize] != SHIELD || i.min(j) < edge || i.max(j) + edge >= land.g.m || angle(d, sh.c) > 0.92 * rad {
                    break;
                }
                let pit = pits.contains(&s);
                let roof = if pit { -1.5 } else { rng.range(5.0, 9.0) };
                tubes.push((cell, (rt + roof) as f32, rt as f32));
                stats.pits += pit as usize;
                any = true;
                // down the flank, wandering
                let radial = (d - sh.c) - d * (d - sh.c).dot(d);
                head = (head - d * head.dot(d)).normalize() * 0.8 + radial.normalize_or(head) * 0.2;
                head = (head - d * head.dot(d)).normalize();
                let tn = rng.range(-0.25, 0.25);
                head = (head * tn.cos_same() + d.cross(head) * tn.sin_same()).normalize();
                d = (d + head * (1.2 * rt / r)).normalize();
            }
            stats.tubes += any as usize;
        }
    }
    stats.balls = tubes.len();

    // the canyon: the crust torn as the bulge rose, from its flank along the dichotomy's edge, away from the giant
    let ac = *theta0 + 0.24;
    let az = |d: DVec3| {
        let q = d - north * d.dot(north);
        q.dot(e2).atan2_same(q.dot(e1))
    };
    let giant = stats.shields.last().unwrap().c;
    let on = |phi: f64, da: f64| (north * (ac + da).cos_same() + (e1 * phi.cos_same() + e2 * phi.sin_same()) * (ac + da).sin_same()).normalize();
    let sgn = if angle(on(az(c) + 0.3, 0.0), giant) > angle(on(az(c) - 0.3, 0.0), giant) { 1.0 } else { -1.0 };
    let len = rng.range(0.9, 1.05);
    let meander = luna::noise(seed, 0x43, 1.0 / 400.0, 2);
    let steps = (len * r / 2.0) as usize;
    let axis: Vec<DVec3> = (0..=steps)
        .map(|k| {
            let arc = 0.3 + len * k as f64 / steps as f64;
            let p = on(az(c) + sgn * arc / ac.sin_same(), 0.0);
            on(az(c) + sgn * arc / ac.sin_same(), 0.04 * at(&meander, p * r) as f64)
        })
        .collect();
    // each cell's nearest point of the troughs, as a share of their half width there, and how far along
    let mut near: HashMap<usize, (f32, f32)> = HashMap::new();
    let mut put = |land: &Land, p: DVec3, s: f64, wm: f64| {
        Work::each(land, p, wm / r, |cell, ang| {
            let q = (ang * r / wm) as f32;
            let e = near.entry(cell).or_insert((f32::INFINITY, 0.0));
            if q < e.0 {
                *e = (q, s as f32);
            }
        })
    };
    for (k, &p) in axis.iter().enumerate() {
        let s = k as f64 / steps as f64;
        let wm = 35.0 + 65.0 * (PI * s).sin_same().powf_same(0.8);
        put(land, p, s, wm);
        // a second trough beside the first along its middle, on the highland side
        if (0.35..0.75).contains(&s) {
            put(land, toward(p, -north, 0.045 + 0.02 * (PI * (s - 0.35) / 0.4).sin_same()), s, 0.55 * wm);
        }
    }
    for (&cell, &(q, s)) in &near {
        if q < 1.0 {
            let floor = 45.0 + (-8.0 - 45.0) * s;
            let v = floor + (land.h[cell] - floor) * smooth(0.55, 1.0, q as f64) as f32;
            land.h[cell] = land.h[cell].min(v);
            if q < 0.75 {
                land.kind[cell] = CANYON;
                age[cell] = T_VOLC;
            }
        }
    }
    stats.canyon_m = len * r;
    stats.canyon = axis.clone();
    *canyon = axis;

    // the craters since
    for cr in young.iter_mut() {
        land.stamp(cr, &[], false);
    }
    craters.append(young);
}

/// The `erosion` stage, long ago: the chaos and outflow channels, the valley networks to the plains' old shore,
/// their lake beds and deltas; dry now, the beds kept.
pub fn erosion(w: &mut Work) {
    let Work { seed, r, rng, land, age, low, north, canyon, rivers, stats, .. } = w;
    let (seed, r, north) = (*seed, *r, *north);
    let n = land.g.n();
    // 1. chaos at the canyon's end, where the ground water burst out, and the channels it cut into the plains
    if let Some(&e) = canyon.last() {
        let knobs = luna::noise(seed, 0x51, 1.0 / 30.0, 2);
        let down = north - e * north.dot(e);
        let side = down.cross(e).normalize();
        let mut near: HashMap<usize, (f32, f32)> = HashMap::new();
        for k in 0..3 {
            let cc = toward(toward(e, side, [0.0, 0.08, -0.08][k]), down, 0.02 * k as f64);
            let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
            Work::each(land, cc, 0.065, |cell, ang| {
                let x = ang / 0.065;
                let floor = -10.0 + 14.0 * at(&knobs, land.g.d(cell as u32) * r).max(0.0);
                let v = floor + (h[cell] - floor) * smooth(0.7, 1.0, x) as f32;
                if v < h[cell] {
                    h[cell] = v;
                    if x < 0.85 {
                        kind[cell] = CHAOS;
                        age[cell] = T_VOLC;
                    }
                }
            });
            (land.h, land.kind) = (h, kind);
            // the channel: toward the plains, wandering, until well out on them
            let (mut d, mut head) = (cc, (down - cc * down.dot(cc)).normalize());
            head = (head * 1.0 + cc.cross(head) * rng.range(-0.35, 0.35)).normalize();
            let mut path = vec![d];
            let mut out = 0;
            while out < 30 && path.len() < 4000 {
                let tl = north - d * north.dot(d);
                head = (head - d * head.dot(d)).normalize() * 0.97 + tl.normalize_or(head) * 0.03;
                head = (head - d * head.dot(d)).normalize();
                let tn = rng.range(-0.08, 0.08);
                head = (head * tn.cos_same() + d.cross(head) * tn.sin_same()).normalize();
                d = (d + head * (2.0 / r)).normalize();
                path.push(d);
                let cell = land.g.locate(d) as usize;
                if low[cell] && land.h[cell] < SHORE {
                    out += 1;
                }
            }
            let wm = rng.range(20.0, 30.0);
            for (i, &p) in path.iter().enumerate() {
                let s = i as f32 / (path.len() - 1) as f32;
                Work::each(land, p, wm / r, |cell, ang| {
                    let q = (ang * r / wm) as f32;
                    let e = near.entry(cell).or_insert((f32::INFINITY, 0.0));
                    if q < e.0 {
                        *e = (q, s);
                    }
                });
            }
            stats.channels.push(path);
        }
        for (&cell, &(q, s)) in &near {
            if q < 1.0 {
                let floor = -10.0 + (LOW - 4.0 + 10.0) * s;
                land.h[cell] = land.h[cell].min(floor + (land.h[cell] - floor) * smooth(0.5, 1.0, q as f64) as f32);
                if q < 0.8 {
                    land.kind[cell] = CHANNEL;
                    age[cell] = T_VOLC;
                }
            }
        }
    }

    // 2. Drainage to the old shore (Terra's: Priority-Flood and D8) on the ground as the water saw it: regional slope,
    // 8 cells wide, so valleys run through craters as real ones did; only large hollows held lakes.
    let q = (land.g.m / 8).max(4);
    let gc = Grid::new(q, r);
    let mut mean = vec![(0f64, 0u32); gc.n()];
    for c in 0..n {
        let e = &mut mean[gc.locate(land.g.d(c as u32)) as usize];
        *e = (e.0 + land.h[c] as f64, e.1 + 1);
    }
    let coarse: Vec<f32> = mean.iter().map(|e| (e.0 / e.1.max(1) as f64) as f32).collect();
    let ground = land::upsample(&gc, &land.g, &coarse);
    let dr = land::drain(&land.g, &ground, SHORE);
    // a lake: water stood two metres or more over the ground the water saw
    let lake = |c: usize| !dr.ocean[c] && dr.lvl[c] - ground[c] > 2.0;
    let valley: Vec<bool> = (0..n).into_par_iter().map(|c| !dr.ocean[c] && !lake(c) && dr.area[c] >= A_VALLEY && !matches!(land.kind[c], LAVA | SHIELD)).collect();
    // the mouths: a valley cell whose water leaves the network
    let mut beds: Vec<usize> = Vec::new();
    let mut fans: Vec<(usize, f32)> = Vec::new();
    for &c in &dr.order {
        let c = c as usize;
        if !valley[c] {
            continue;
        }
        stats.valleys += 1;
        let to = dr.recv[c] as usize;
        if valley[to] {
            continue;
        }
        let sink = if dr.ocean[to] { if low[to] { 0 } else { 1 } } else if lake(to) { 2 } else { 3 };
        stats.mouths[sink] += 1;
        if sink == 2 {
            beds.push(to);
        }
        if sink < 3 && dr.area[c] >= 4.0 * A_VALLEY {
            fans.push((c, dr.area[c]));
        }
    }
    // the lake beds the valleys fed: the lake's cells, a flat of sediment three metres under its spill
    let mut seen = vec![false; n];
    while let Some(c0) = beds.pop() {
        if seen[c0] {
            continue;
        }
        seen[c0] = true;
        let mut todo = vec![c0];
        while let Some(c) = todo.pop() {
            if matches!(land.kind[c], CANYON | CHAOS | CHANNEL) {
                continue;
            }
            land.h[c] = land.h[c].max(dr.lvl[c] - 3.0);
            land.kind[c] = SEDIMENT;
            for o in land.g.around(c as u32) {
                let o = o as usize;
                if !seen[o] && lake(o) && !valley[o] {
                    seen[o] = true;
                    todo.push(o);
                }
            }
        }
    }
    // the basins' floors under the shore: old sediment too
    for c in 0..n {
        if dr.ocean[c] && !low[c] && land.kind[c] == HIGHLAND {
            land.kind[c] = SEDIMENT;
        }
    }
    // 3. the valleys carved, deeper and wider downstream, the bed falling all the way: from the springs down, a bed
    // never higher than the one above it, so a rim in the way is cut through
    let depth = |a: f32| (1.2 * (a / A_VALLEY).powf_same(0.3)).min(7.0);
    let mut bed: Vec<f32> = (0..n).map(|c| if valley[c] { land.h[c] - depth(dr.area[c]) } else { f32::INFINITY }).collect();
    for &c in dr.order.iter().rev() {
        let (c, to) = (c as usize, dr.recv[c as usize] as usize);
        if valley[c] && valley[to] {
            bed[to] = bed[to].min(bed[c] - 0.02);
        }
    }
    for c in 0..n {
        if valley[c] && dr.area[c] > 4.0 * A_VALLEY {
            for o in land.g.around(c as u32) {
                let o = o as usize;
                if !valley[o] && !dr.ocean[o] && land.h[o] > bed[c] + 0.5 {
                    land.h[o] = (land.h[o] - 0.5 * depth(dr.area[c])).max(bed[c] + 0.5);
                }
            }
        }
    }
    for c in 0..n {
        if valley[c] {
            land.h[c] = bed[c];
        }
    }
    // 4. the deltas: fans where the big valleys met standing water
    for &(c, area) in &fans {
        let hm = land.h[c];
        let rho = (25.0 + 20.0 * (area / (4.0 * A_VALLEY)).powf_same(0.35)).min(90.0) as f64;
        let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
        Work::each(land, land.g.d(c as u32), rho / r, |cell, ang| {
            if dr.ocean[cell] || kind[cell] == SEDIMENT {
                let v = hm - 0.15 * (ang * r) as f32;
                if v > h[cell] {
                    h[cell] = v;
                    kind[cell] = DELTA;
                }
            }
        });
        (land.h, land.kind) = (h, kind);
        stats.deltas += 1;
    }
    *rivers = dr.order.iter().filter(|&&c| valley[c as usize]).map(|&c| Reach { cell: c, to: dr.recv[c as usize], area: dr.area[c as usize], flow: 0.0 }).collect();
}

/// The `ice` stage on a planet with air: layered caps over both poles, cut by spiral troughs, and frost on the floors
/// of the craters at high latitudes.
pub fn ice(w: &mut Work) {
    let Work { seed, r, land, age, craters, rivers, .. } = w;
    let (seed, r) = (*seed, *r);
    let lobe = luna::noise(seed, 0x61, 1.0 / 300.0, 2);
    for (pole, rc, hc) in [(DVec3::Z, 0.2, 45.0), (DVec3::NEG_Z, 0.15, 32.0)] {
        let (e1, e2) = (DVec3::X, DVec3::Y * pole.z);
        let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
        Work::each(land, pole, rc * 1.2, |cell, ang| {
            let d = land.g.d(cell as u32);
            let x = ang / (rc * (1.0 + 0.15 * at(&lobe, d * r) as f64));
            if x >= 1.0 {
                return;
            }
            let mut t = (1.0 - x * x).sqrt() * hc;
            // the layers, as terraces on its slopes
            t += ((t / 3.0).round() * 3.0 - t) * 0.5;
            // the spiral troughs the wind cut
            let u = (d.dot(e2).atan2_same(d.dot(e1)) / TAU * 3.0 + x * 1.5).rem_euclid(1.0);
            if (0.25..0.95).contains(&x) && u < 0.08 {
                t -= 6.0 * (1.0 - (u / 0.04 - 1.0).abs());
            }
            h[cell] += t.max(1.0) as f32;
            kind[cell] = CAP;
            age[cell] = 1.0;
        });
        (land.h, land.kind) = (h, kind);
    }
    let mut kind = std::mem::take(&mut land.kind);
    for cr in craters.iter().filter(|c| c.c.z.abs() > 0.87 && c.d >= 30.0) {
        Work::each(land, cr.c, 0.3 * cr.d / r, |cell, _| {
            if kind[cell] != CAP {
                kind[cell] = FROST;
            }
        });
    }
    land.kind = kind;
    // the valleys the caps buried are beds no more
    rivers.retain(|v| land.kind[v.cell as usize] != CAP);
}

impl Work {
    /// The map of what the stages made, and what they measured.
    pub fn finish(self) -> (Map, Stats) {
        let Work { seed, n, land, age, low, craters, tubes, rivers, mut stats, t0, .. } = self;
        // which craters can still be seen: youngest first, a crater hides under a younger, wider one over its middle
        // and under ground made after it
        let mut cover = vec![0f32; land.g.n()];
        let mut seen = vec![false; craters.len()];
        let mut order: Vec<usize> = (0..craters.len()).collect();
        order.sort_by(|&a, &b| craters[b].t.total_cmp(&craters[a].t));
        for k in order {
            let cr = &craters[k];
            let cc = land.g.locate(cr.c) as usize;
            seen[k] = (cover[cc] as f64) < cr.d && cr.t as f32 >= age[cc];
            Work::each(&land, cr.c, 0.4 * cr.d / land.r, |cell, _| cover[cell] = cover[cell].max(cr.d as f32));
        }
        stats.craters = craters.iter().zip(&seen).map(|(c, &s)| (c.c, c.d, s)).collect();
        let (mut all, mut lowland) = (0.0, 0.0);
        for c in 0..land.g.n() {
            let (a, k) = (land.g.area(c as u32) as f64, (land.kind[c] - HIGHLAND) as usize);
            stats.area[k] += a;
            stats.mean_h[k] += a * land.h[c] as f64;
            all += a;
            lowland += a * low[c] as u8 as f64;
        }
        for k in 0..KINDS.len() {
            stats.mean_h[k] /= stats.area[k].max(1e-9);
        }
        stats.lowland = lowland / all;
        let spawn = luna::spawn(&land, CELL);
        let mut map = Map { version: VERSION, seed, n, m: land.g.m as u32, h: land.h, biome: land.kind, spawn, rivers, tubes, ..Map::empty() };
        map.finish(&map.to_bytes());
        stats.seconds = t0.elapsed().as_secs_f64();
        eprintln!("[bake] a planet's crust of seed {seed} planet {n}: {:.1} s", stats.seconds);
        (map, stats)
    }
}

/// Where a planet's crust map is kept: row name, hash of what its stages read (list and age), and version, so another
/// list, row or bake code is another file. Icy bodies' maps (`bake::icy`) follow the same rule under their own version.
pub fn file(stages: &[Stage], seed: i32, n: i32, p: &Planet) -> PathBuf {
    file_v(stages, seed, n, p, version(p))
}
/// `file` for a world of generation `gen`.
pub fn file_at(stages: &[Stage], seed: i32, n: i32, p: &Planet, gen: u8) -> PathBuf {
    file_v(stages, seed, n, p, version_at(p, gen))
}
fn file_v(stages: &[Stage], seed: i32, n: i32, p: &Planet, v: u32) -> PathBuf {
    // every input the bake reads: an icy body's ice also reads the sun's height (a planet's tag as before)
    let key = match p.crust.map(|_| p.high).or(p.icy).or(p.airless).map(|high| if super::same_maths(v) { high } else { p.was }) {
        Some(high) => format!("{stages:?} {:?} {:016x}", p.age, high.to_bits()),
        None => format!("{stages:?} {:?}", p.age),
    };
    let key = if p.salt == 0 { key } else { format!("{key} {:x}", p.salt) };
    let tag = crate::world::fnv(crate::world::FNV0, key.as_bytes()) as u32;
    let name: String = p.name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    PathBuf::from(super::DIR).join(format!("seed-{seed}-planet-{n}-{name}-{tag:08x}-v{v}.map"))
}

/// The map version a named bake makes: a planet's crust's, one's under thick air (`bake::venus`), an icy body's (`bake::icy`) or an airless planet's
/// (`bake::mercury`).
pub fn version(p: &Planet) -> u32 {
    match p {
        Planet { crust: Some(c), .. } => c.version,
        Planet { icy: Some(_), .. } => super::icy::VERSION,
        Planet { hot: true, .. } => super::venus::VERSION,
        Planet { airless: Some(_), .. } => super::mercury::VERSION,
        _ => VERSION,
    }
}
/// `version` for a world of generation `gen`: before `world::SAME_MATHS` the map its system's own maths baked, numbered
/// one less (each bake's `BEFORE_SAME`).
fn version_at(p: &Planet, gen: u8) -> u32 {
    if gen < crate::world::SAME_MATHS {
        before(p)
    } else if gen < crate::world::PLUMES && p.hot {
        super::venus::BEFORE_PLUMES
    } else if gen < crate::world::LANDMARKS && p.icy.is_some() {
        super::icy::BEFORE_SPIRES
    } else if gen < crate::world::LANDMARKS && p.crust.is_some() {
        before(p)
    } else {
        version(p)
    }
}
/// Every version of this planet's maps that a world may stand on, the newest first.
fn versions(p: &Planet) -> Vec<u32> {
    // (a crust of the table has at most one before its own, and no other body's lies between)
    (before(p)..=version(p)).rev().collect()
}
/// Whether `v` is the version of this planet's maps, now or before.
pub fn makes(p: &Planet, v: u32) -> bool {
    (before(p)..=version(p)).contains(&v)
}
fn before(p: &Planet) -> u32 {
    // (the table's worlds are all younger than `world::SAME_MATHS`)
    match p {
        _ if p.crust.is_some() => super::crusts::before(version(p)),
        _ if p.icy.is_some() => super::icy::BEFORE_SAME,
        _ if p.hot => super::venus::BEFORE_SAME,
        _ => version(p) - 1,
    }
}

/// Maps of planets' crusts in memory, by file.
static KEPT: LazyLock<Mutex<HashMap<PathBuf, Weak<Map>>>> = LazyLock::new(Mutex::default);

/// The planet's map of (seed, n): from memory, from its file, else baked now and kept.
pub fn get(stages: &[Stage], seed: i32, n: i32, p: &Planet) -> Arc<Map> {
    get_v(stages, seed, n, p, version(p))
}
/// `get` for a world of generation `gen`.
pub fn get_at(stages: &[Stage], seed: i32, n: i32, p: &Planet, gen: u8) -> Arc<Map> {
    get_v(stages, seed, n, p, version_at(p, gen))
}
fn get_v(stages: &[Stage], seed: i32, n: i32, p: &Planet, v: u32) -> Arc<Map> {
    if let Some(m) = kept(stages, seed, n, p, v) {
        return m;
    }
    // (each world of its own: the same crust baked for two of one size is not the same ground, `Planet::salt`)
    let own = seed.wrapping_add(p.salt);
    let of_seed = |mut m: Map| {
        if p.salt != 0 {
            m.seed = seed;
            m.hash = crate::world::fnv(crate::world::FNV0, &m.to_bytes());
        }
        m
    };
    if let Some(c) = p.crust {
        return keep(stages, seed, n, p, of_seed((c.bake)(&super::crusts::Order { stages, seed: own, n, age: p.age, high: p.high, version: v })));
    }
    let bake = |p: &Planet| match (p.icy, p.airless) {
        (Some(high), _) => super::icy::run_v(stages, own, n, high, v).0,
        (None, Some(high)) => super::mercury::run(stages, own, n, p.age, high).0,
        (None, None) if p.hot => super::venus::run_v(stages, own, n, p.age, v).0,
        (None, None) => run(stages, own, n, p.age).0,
    };
    if super::same_maths(v) {
        return keep(stages, seed, n, p, of_seed(bake(p)));
    }
    let old = super::old_map(v, || bake(&Planet { icy: p.icy.map(|_| p.was), airless: p.airless.map(|_| p.was), ..p.clone() }));
    keep(stages, seed, n, p, old)
}

/// The kept map of version `v` of a planet, from memory or its file.
fn kept(stages: &[Stage], seed: i32, n: i32, p: &Planet, v: u32) -> Option<Arc<Map>> {
    let path = file_v(stages, seed, n, p, v);
    if let Some(m) = KEPT.lock().unwrap().get(&path).and_then(Weak::upgrade) {
        return Some(m);
    }
    let m = std::fs::read(&path).ok().and_then(|b| Map::from_bytes(&b).ok()).filter(|m| m.version == v && m.seed == seed && m.n == n)?;
    Some(remember(path, m))
}

/// The planet's map a save names by `hash`: kept, or baked now, of this version or the one before; None if neither is it.
pub fn for_hash(stages: &[Stage], seed: i32, n: i32, p: &Planet, hash: u64) -> Option<Arc<Map>> {
    let versions = versions(p);
    let is = |m: &Arc<Map>| m.hash == hash;
    versions.iter().find_map(|&v| kept(stages, seed, n, p, v).filter(is)).or_else(|| versions.iter().find_map(|&v| Some(get_v(stages, seed, n, p, v)).filter(is)))
}

/// Keeps a planet's map in memory and in its file.
pub fn keep(stages: &[Stage], seed: i32, n: i32, p: &Planet, map: Map) -> Arc<Map> {
    let path = file_v(stages, seed, n, p, map.version);
    super::write(&path, &map);
    remember(path, map)
}

/// The kept planet's map (memory or its file, never baked here) of (seed, n) with this hash, of any row that
/// bakes a planet's crust: what `bake::find` gives a client before it asks the server for a map.
pub fn find(seed: i32, n: i32, hash: u64) -> Option<Arc<Map>> {
    planets().find_map(|(s, p)| versions(p).into_iter().find_map(|v| kept(s, seed, n, p, v).filter(|m| m.hash == hash)))
}

/// Keeps a planet's (or an icy body's) map that came from a server (`bake::keep`) under its row's name.
/// The first row whose bake makes the map's version; worlds that share a bake need `bake::keep_for`.
pub fn keep_any(map: Map) -> Arc<Map> {
    let (s, p) = planets().find(|(_, p)| makes(p, map.version)).expect("a planet's map, so a row that bakes one");
    keep(s, map.seed, map.n, p, map)
}

/// The rows' stage lists and rows that bake a planet's crust.
fn planets() -> impl Iterator<Item = (&'static [Stage], &'static Planet)> {
    crate::bodies::BODIES.iter().filter_map(|r| r.bake.as_ref().and_then(|b| Some((&b.0[..], b.2.as_ref()?))))
}

fn remember(path: PathBuf, map: Map) -> Arc<Map> {
    let m = Arc::new(map);
    KEPT.lock().unwrap().insert(path, Arc::downgrade(&m));
    m
}

impl Stats {
    /// One JSON line of the numbers: the kinds' shares and heights, craters by ground, the shields, canyon,
    /// channels, valleys and tubes, and the stages' seconds.
    pub fn json(&self, map: &Map) -> String {
        let all: f64 = self.area.iter().sum();
        let kinds: Vec<String> = KINDS.iter().enumerate().map(|(k, n)| format!("\"{n}\": [{:.4}, {:.1}]", self.area[k] / all, self.mean_h[k])).collect();
        let dens = density(self, map, 24.0);
        let dens: Vec<String> = KINDS.iter().zip(dens).filter(|d| d.1 > 0.0).map(|(n, d)| format!("\"{n}\": {d:.1}")).collect();
        let shields: Vec<String> = self.shields.iter().map(|s| format!("{{\"radius\": {:.0}, \"base\": {:.0}, \"summit\": {:.0}, \"caldera\": {:.1}, \"giant\": {}}}", s.radius, s.base, s.summit, s.caldera, s.giant)).collect();
        let stages: Vec<String> = self.stages.iter().map(|(n, s)| format!("\"{n}\": {s:.2}")).collect();
        let chan: Vec<String> = self.channels.iter().map(|c| format!("{:.0}", 2.0 * (c.len() - 1) as f64)).collect();
        format!(
            "{{\"seed\": {}, \"n\": {}, \"cells\": {}, \"seconds\": {:.2}, \"stages\": {{{}}}, \"bytes\": {}, \"hash\": \"{:016x}\", \"lowland\": {:.3}, \"kinds_share_mean_h\": {{{}}}, \"craters\": {}, \"seen\": {}, \"seen_per_km2_over_24m\": {{{}}}, \"basins_m\": {:?}, \"shields\": [{}], \"canyon_m\": {:.0}, \"channels_m\": [{}], \"valley_cells\": {}, \"mouths_plain_basin_lake_other\": {:?}, \"deltas\": {}, \"tubes\": {}, \"balls\": {}, \"pits\": {}, \"min_h\": {:.1}, \"max_h\": {:.1}}}",
            map.seed, map.n, map.h.len(), self.seconds, stages.join(", "), map.to_bytes().len(), map.hash, self.lowland, kinds.join(", "), self.craters.len(), self.craters.iter().filter(|c| c.2).count(), dens.join(", "),
            self.basins.iter().map(|b| b.1.round()).collect::<Vec<_>>(), shields.join(", "), self.canyon_m, chan.join(", "), self.valleys, self.mouths, self.deltas, self.tubes, self.balls, self.pits,
            map.h.iter().fold(f32::MAX, |a, &b| a.min(b)), map.h.iter().fold(f32::MIN, |a, &b| a.max(b))
        )
    }
}

/// Craters seen at least `d` m wide per km^2, by the kind of ground their middle lies on.
pub fn density(s: &Stats, map: &Map, d: f64) -> [f64; 11] {
    let g = Grid::bare(map.m as usize, 1.0);
    let mut k = [0f64; 11];
    for c in s.craters.iter().filter(|c| c.2 && c.1 >= d) {
        let (f, x, y) = g.locate_xy(c.0);
        k[(map.biome(f, x, y) - HIGHLAND) as usize] += 1.0;
    }
    std::array::from_fn(|i| if s.area[i] > 0.0 { k[i] / (s.area[i] / 1e6) } else { 0.0 })
}

pub use super::pictures::mars as pictures;

#[cfg(test)]
mod tests {
    use super::*;

    const MARS: [Stage; 5] = [Stage::Crust, Stage::Impacts, Stage::Volcanism, Stage::Erosion, Stage::Ice];

    /// One bake of (seed, n), shared by the tests that only read it.
    fn shared(seed: i32, n: i32) -> Arc<(Map, Stats)> {
        static MAPS: LazyLock<Mutex<HashMap<(i32, i32), Arc<std::sync::OnceLock<Arc<(Map, Stats)>>>>>> = LazyLock::new(Mutex::default);
        let cell = MAPS.lock().unwrap().entry((seed, n)).or_default().clone();
        cell.get_or_init(|| Arc::new(run(&MARS, seed, n, 1.0))).clone()
    }

    /// The heights stay within the world's columns at every size of planet: what scales with the body (the basins,
    /// the craters) is held to the world's range, not left to grow with n.
    #[test]
    fn heights_stay_in_the_worlds_columns_at_every_size() {
        for n in [832, 6144] {
            for seed in [1, 2] {
                let m = &shared(seed, n).0;
                let (lo, hi) = m.h.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
                assert!(lo >= -56.0 && hi < 378.0, "seed {seed} n {n}: heights {lo:.1} to {hi:.1}");
            }
        }
    }

    /// A dome's foot is no circle (ADR 0207): round the giant at its radius some of the ground is the shield's and
    /// some is not.
    #[test]
    fn a_domes_foot_runs_out_in_lobes() {
        let (m, s) = run(&MARS, 1337, 3328, 1.0);
        let share = {
            let g = Grid::new(m.m as usize, 3328.0 / (2.0 * PI / 3.0).sqrt());
            let sh = s.shields.iter().find(|s| s.giant).unwrap();
            let on = (0..256).filter(|&a| {
                let a = a as f64 / 256.0 * TAU;
                m.biome[g.locate(toward(sh.c, east(sh.c) * a.cos() + northward(sh.c) * a.sin(), 0.95 * sh.radius / g.r)) as usize] == SHIELD
            });
            on.count() as f64 / 256.0
        };
        assert!(share > 0.2 && share < 0.8, "a dome's foot at 0.95 of its radius: {share} of the way round is shield");
        // and the map keeps what every map of Mars does: its heights in the world's columns, its tubes on shields
        let (lo, hi) = m.h.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
        assert!(m.version == VERSION && lo >= -56.0 && hi < 378.0, "version {}, heights {lo:.1} to {hi:.1}", m.version);
        assert!(!m.tubes.is_empty() && m.tubes.iter().all(|t| m.biome[t.0 as usize] == SHIELD), "a tube off the shields");
    }

    fn planet() -> Planet {
        Planet { name: "Mars".into(), age: 1.0, icy: None, airless: None, was: 0.0, hot: false, crust: None, high: 0.0, salt: 0 }
    }

    /// The bake is the same twice and reads back from its bytes, kept under its own name: read back from that file if
    /// valid (so it was read, not baked), baked again when it is no map; another list or age is another file.
    #[test]
    fn a_planets_bake_is_the_same_twice_and_round_trips_through_its_file() {
        let (seed, n) = (-4242, 832);
        let (a, b) = (run(&MARS, seed, n, 1.0).0, run(&MARS, seed, n, 1.0).0);
        assert_eq!(a.hash, b.hash, "deterministic");
        let back = Map::from_bytes(&a.to_bytes()).unwrap();
        assert_eq!((back.hash, back.version, &back.tubes, back.rivers.len(), &back.biome), (a.hash, VERSION, &a.tubes, a.rivers.len(), &a.biome));
        assert!(!a.tubes.is_empty() && !a.rivers.is_empty());
        let mut odd = Map::from_bytes(&a.to_bytes()).unwrap();
        odd.biome[0] = HIGHLAND - 1;
        assert!(Map::from_bytes(&odd.to_bytes()).is_err(), "a kind outside a planet's crust's is refused");
        let path = file(&MARS, seed, n, &planet());
        assert_eq!(path.file_name().unwrap().to_str().unwrap(), format!("seed--4242-planet-832-mars-{:08x}-v203.map", crate::world::fnv(crate::world::FNV0, b"[Crust, Impacts, Volcanism, Erosion, Ice] 1.0") as u32));
        assert_ne!(path, file(&MARS[..4], seed, n, &planet()), "another list, another file");
        assert_ne!(path, file(&MARS, seed, n, &Planet { age: 0.5, ..planet() }), "another age, another file");
        assert!(![super::super::file(seed, n), luna::file(seed, n)].contains(&path));
        let _ = std::fs::remove_file(&path);
        let got = get(&MARS, seed, n, &planet());
        assert_eq!(got.hash, a.hash, "baked and kept");
        assert!(path.exists());
        drop(got);
        // a valid map of this version in the file: it is what comes back
        let other = Map { spawn: [1.0, 0.0, 0.0], ..Map::from_bytes(&a.to_bytes()).unwrap() };
        let other = Map::from_bytes(&other.to_bytes()).unwrap();
        assert_ne!(other.hash, a.hash);
        std::fs::write(&path, other.to_bytes()).unwrap();
        assert_eq!(get(&MARS, seed, n, &planet()).hash, other.hash, "read back from its file, not baked");
        // and no map there: baked again
        std::fs::write(&path, b"no map").unwrap();
        assert_eq!(get(&MARS, seed, n, &planet()).hash, a.hash, "baked again");
        let _ = std::fs::remove_file(&path);
    }

    /// The map has what the row calls for, on two seeds (the seed moves detail, the row makes the planet): dichotomy,
    /// craters by age, shields and calderas, canyon, chaos and channels, valleys, polar caps, shield tubes; nothing
    /// placed for where a player lands.
    #[test]
    fn the_map_has_what_the_row_calls_for() {
        let mut bulges = Vec::new();
        for seed in [1, 2] {
            let st = shared(seed, 1664);
            let (m, s) = (&st.0, &st.1);
            let why = |w: &str| format!("seed {seed}: {w}");
            let k = |kind: u8| (kind - HIGHLAND) as usize;
            let all: f64 = s.area.iter().sum();
            for (i, a) in s.area.iter().enumerate() {
                assert!(*a > 0.0, "{}", why(&format!("no {}", KINDS[i])));
            }
            assert!(m.h.iter().all(|h| (-56.0..378.0).contains(h)), "{}", why("within the world's columns"));
            // the dichotomy: low plains about a third, the highlands far over them
            assert!((0.3..0.46).contains(&s.lowland), "{}", why(&format!("lowland {:.3}", s.lowland)));
            assert!(s.mean_h[k(HIGHLAND)] - s.mean_h[k(PLAIN)] > 50.0, "{}", why(&format!("highland {:.0} m, plains {:.0} m", s.mean_h[k(HIGHLAND)], s.mean_h[k(PLAIN)])));
            assert!(s.area[k(HIGHLAND)] / all > 0.3, "{}", why("highland share"));
            // craters by age: the old highlands many times the plains and the volcanic ground
            let dens = density(s, m, 24.0);
            assert!(dens[k(HIGHLAND)] > 3.0 * dens[k(PLAIN)] && dens[k(HIGHLAND)] > 3.0 * dens[k(LAVA)], "{}", why(&format!("craters per km2 {dens:?}")));
            assert_eq!(s.basins.len(), 2);
            // the shields: three and a giant, each with a caldera in its summit, the giant far higher
            assert_eq!((s.shields.len(), s.shields.iter().filter(|v| v.giant).count()), (4, 1));
            let g = Grid::new(m.m as usize, m.radius());
            for v in &s.shields {
                let (mut top, mut mid) = (f32::MIN, m.h[g.locate(v.c) as usize]);
                for c in 0..g.n() as u32 {
                    let a = angle(g.d(c), v.c) * m.radius();
                    if a < 0.3 * v.radius {
                        top = top.max(m.h[c as usize]);
                    }
                    if a < 0.04 * v.radius {
                        mid = mid.min(m.h[c as usize]);
                    }
                }
                assert!(top - mid > 0.5 * v.caldera && v.caldera > 5.0, "{}", why(&format!("caldera {:.1} m deep, rim {top:.0}, floor {mid:.0}", v.caldera)));
                assert_eq!(m.biome[g.locate(v.c) as usize], SHIELD);
            }
            let giant = s.shields.iter().find(|v| v.giant).unwrap();
            assert!(giant.summit - s.mean_h[k(HIGHLAND)] as f32 > 250.0, "{}", why(&format!("the giant's summit {:.0} m", giant.summit)));
            for v in s.shields.iter().filter(|v| !v.giant) {
                assert!(giant.summit - giant.base > 1.5 * (v.summit - v.base) && giant.radius > 1.5 * v.radius, "{}", why("the giant far larger"));
            }
            // the canyon, a stated length, and the channels out of the chaos onto the plains
            assert!((0.85..1.1).contains(&(s.canyon_m / m.radius())), "{}", why(&format!("canyon {:.0} m", s.canyon_m)));
            let floor = s.canyon.iter().filter(|&&p| m.biome[g.locate(p) as usize] == CANYON).count();
            assert!(floor > s.canyon.len() * 8 / 10, "{}", why(&format!("canyon floor at {floor} of {} axis points", s.canyon.len())));
            let onto = s.channels.iter().filter(|c| m.h[g.locate(*c.last().unwrap()) as usize] < SHORE).count();
            assert!(s.channels.len() == 3 && onto == 3, "{}", why(&format!("{onto} of {} channels onto the plains", s.channels.len())));
            // the valleys: down the whole way, and into the plains or a basin or lake bed
            let reach: HashMap<u32, f32> = m.rivers.iter().map(|r| (r.cell, m.h[r.cell as usize])).collect();
            let up = m.rivers.iter().filter(|r| reach.get(&r.to).is_some_and(|&h| h >= m.h[r.cell as usize])).count();
            assert_eq!(up, 0, "{}", why("a valley running uphill"));
            let into: usize = s.mouths[..3].iter().sum();
            assert!(m.rivers.len() > 500 && into * 10 >= (into + s.mouths[3]) * 8, "{}", why(&format!("{} valley cells, mouths {:?}", m.rivers.len(), s.mouths)));
            assert!(s.deltas > 0, "{}", why("no delta"));
            // the caps at both poles
            for z in [1.0, -1.0] {
                let near: Vec<u32> = (0..g.n() as u32).filter(|&c| g.d(c).z * z > 0.995).collect();
                let ice = near.iter().filter(|&&c| m.biome[c as usize] == CAP).count();
                assert!(ice * 100 >= near.len() * 95, "{}", why(&format!("cap at z {z}: {ice} of {}", near.len())));
            }
            // the tubes on the shields
            assert!(s.tubes >= 6 && s.pits >= 6, "{}", why(&format!("{} tubes, {} pits", s.tubes, s.pits)));
            assert!(m.tubes.iter().all(|t| m.biome[t.0 as usize] == SHIELD), "{}", why("a tube off the shields"));
            bulges.push((s.bulge, giant.c, DVec3::from_array(m.spawn)));
        }
        // the seed moves the planet's features, and with them nothing follows the landing point
        let ((b1, g1, s1), (b2, g2, s2)) = (bulges[0], bulges[1]);
        assert!(angle(b1, b2) > 0.2, "the bulge moves with the seed");
        assert!((angle(g1, s1) - angle(g2, s2)).abs() > 0.05, "the giant is not placed by the landing point");
    }

    /// Mars's map bytes as `bakemap=` makes them (seed 1 at n 832 and its full 3328).
    #[test]
    fn the_map_is_as_it_was_baked() {
        for (n, want, before) in [(832, 0x300b8eac7b988218u64, 0xce7efbbff65382b5u64), (3328, 0xe49112a2de7b5163, 0xf3a6fe913216e273)] {
            let m = &shared(1, n).0;
            assert_eq!(m.hash, want, "n {n}: {:016x}", m.hash);
            // (the map of a world from before `world::SAME_MATHS`, baked back)
            let old = get_at(&MARS, 1, n, &planet(), crate::world::SAME_MATHS - 1);
            assert_eq!((old.version, old.hash), (BEFORE_SAME, before), "n {n} before: {:016x}", old.hash);
        }
    }

    /// A world of generation 5 with Mars on its map at n 832 (Terra on the noise land, Luna small).
    fn world() -> crate::world::World {
        let rows = crate::bodies::of(5);
        let list = vec![(1536, None), (32, None), (832, Some(Arc::new(Map::from_bytes(&shared(1, 832).0.to_bytes()).unwrap())))];
        crate::world::World::of(rows, list, 1, 0.0, 5)
    }

    /// Each of Mars's kinds has its own ground from `data/biomes.toml` (planet-model.md step 5b): top, band under it,
    /// its province's rock below, generated so in its columns; no Terra or Luna biome, water or plant.
    #[test]
    fn each_kind_of_mars_generates_its_ground_and_nothing_of_terra_or_luna() {
        use crate::biomes::ROWS;
        use crate::world::Block;
        let w = world();
        let b = &w.bodies[2];
        assert_eq!((b.name.as_str(), b.map().map(|m| m.version), b.sea), ("Mars", Some(VERSION), None));
        let (mut seen, mut tops) = ([0usize; 11], [false; 11]);
        let n = 832;
        for c in (0..6 * n * n).step_by(53) {
            let (f, i, j) = ((c / (n * n)) as u8, (c % n) as i32, ((c / n) % n) as i32);
            let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
            let kind = b.biome_at(f as usize, ci, cj, b.dir(f as usize, ci, cj)).unwrap();
            assert!((HIGHLAND..=FROST).contains(&kind), "column {c}: kind {kind}");
            seen[(kind - HIGHLAND) as usize] += 1;
            assert!(b.water_at(f, i, j).is_none() && b.col_plants(f, i, j).is_empty(), "column {c}: water or a plant");
            let ground = ROWS.biomes[kind as usize].ground;
            let top = w.column_height(Block { body: 2, face: f, pos: glam::IVec3::new(i, j, 0) });
            // every layer from 12 m down to over the ground is its kind's stack (`world::material` of the depth of
            // the layer's middle; on a small body's thicker layers the top block's metre can fall between two)
            let z0 = b.layer_of(top).floor() as i32;
            for z in b.layer_of(top - 12.0).floor() as i32..=z0 + 1 {
                let deep = top - b.layer_r(z as f64 + 0.5);
                let mut want = crate::world::material(deep, &ground);
                if want == ground[2] {
                    want = crate::rock::ROCKS.at(b.col_rock(f, i, j), b.layer_r(z as f64 + 0.5) as f32, want);
                }
                // (a tube, a salt crust, a glacier or an ore's halo has the cell)
                if b.col_caves(f, i, j).iter().any(|&(lo, hi)| (lo..hi).contains(&z)) || !b.col_ores(f, i, j, top).is_empty() {
                    continue;
                }
                assert_eq!(w.generated_block(Block { body: 2, face: f, pos: glam::IVec3::new(i, j, z) }), want, "column {c} ({}), layer {z} of {z0}", KINDS[(kind - HIGHLAND) as usize]);
                tops[(kind - HIGHLAND) as usize] |= want == ground[0];
            }
        }
        assert!(seen.iter().all(|&k| k > 0), "every kind seen: {seen:?}");
        assert!(tops.iter().all(|&t| t), "every kind's top block generated somewhere: {tops:?}");
    }

    /// Mars's rock is her provinces', every one of them somewhere; her own ores lie in it, the perchlorate at the ground and nowhere
    /// but on her.
    #[test]
    fn mars_has_her_rock_and_her_ores() {
        use crate::bake::rock::{MARS_CAPS, MARS_CRUST};
        use crate::ore::MINERALS;
        use crate::world::Block;
        let w = world();
        let b = &w.bodies[2];
        let me = b.rock_body();
        assert_eq!((w.rows[me].name.as_str(), b.rock_field()), ("Mars", true));
        let mut seen = [0usize; 5];
        for c in (0..6 * 832 * 832usize).step_by(97) {
            let (f, i, j) = ((c / (832 * 832)) as u8, (c % 832) as i32, ((c / 832) % 832) as i32);
            let p = b.col_rock(f, i, j).province;
            assert!((MARS_CRUST..=MARS_CAPS).contains(&p), "province {p}");
            seen[(p - MARS_CRUST) as usize] += 1;
        }
        assert!(seen.iter().all(|&n| n > 0), "{seen:?}");
        let count = |n: &str| b.ores.iter().filter(|o| MINERALS.kinds[o.kind as usize].name == n).count();
        println!("Mars at 832: provinces {seen:?}, {} ore bodies, {} cave balls", b.ores.len(), b.caves.len());
        for k in MINERALS.kinds.iter().filter(|k| k.body == me) {
            assert!(count(&k.name) > 0, "no {} on Mars", k.name);
        }
        assert!(w.bodies[..2].iter().all(|o| o.ores.iter().all(|x| MINERALS.kinds[x.kind as usize].body != me)));
        // the salt shows: at the middle of a crust the ground's top block is it
        let salt = crate::blocks::BLOCKS.id("perchlorate salt");
        for o in b.ores.iter().filter(|o| MINERALS.kinds[o.kind as usize].block == salt) {
            let (i, j) = (o.at.x as i32, o.at.y as i32);
            let top = b.layer_of(w.column_height(Block { body: 2, face: o.face, pos: glam::IVec3::new(i, j, 0) })).floor() as i32;
            assert!((-1..=0).any(|d| w.generated_block(Block { body: 2, face: o.face, pos: glam::IVec3::new(i, j, top + d) }) == salt), "a crust under cover at {i}, {j}");
        }
    }

    /// Her lava has tubes, in the lava alone. At her full size: at the tests' quarter of it the shields are four times as steep, and
    /// a tube climbs into the caldera's wall and ends there.
    #[test]
    fn mars_at_her_full_size_has_lava_tubes() {
        let map = Arc::new(Map::from_bytes(&shared(1, 3328).0.to_bytes()).unwrap());
        let list = vec![(1536, None), (32, None), (3328, Some(map))];
        let w = crate::world::World::of(crate::bodies::of(5), list, 1, 0.0, 5);
        let b = &w.bodies[2];
        let kind = crate::caves::CAVES.kinds.iter().position(|k| k.name == "martian lava tube").unwrap();
        let made = crate::caves::systems(b, b.baked_seed().unwrap());
        println!("Mars at 3328: {} tubes, the longest {} m", made.len(), made.iter().map(|s| s.axis.len()).max().unwrap_or(0));
        assert!(made.len() >= 10, "{} lava tubes", made.len());
        assert!(made.iter().all(|s| {
            let o = s.balls[0];
            s.kind as usize == kind && b.col_rock(o.face, o.at.x as i32, o.at.y as i32).province == crate::bake::rock::MARS_LAVA
        }));
    }

    /// Mars pulls with its own interior: not Terra's nor Luna's, and with no field to speak of (no aurora).
    #[test]
    fn mars_pulls_as_its_own_and_has_no_field() {
        let w = world();
        let (t, l, m) = (w.surface_g(0), w.surface_g(1), w.surface_g(2));
        assert!(m < t && m > 0.2 * t && m != l, "Terra {t}, Luna {l}, Mars {m}");
        let p = w.bodies[2].centre + DVec3::Y * (w.bodies[2].radius + 1.0);
        assert!((w.gravity(p).length() / m - 1.0).abs() < 0.01, "{} against {m}", w.gravity(p).length());
        assert!(w.field(2) < 0.02, "field {}", w.field(2));
        println!("Mars: g {m:.3} m/s2 (Terra {t:.3}, Luna {l:.3}), field {:.4}", w.field(2));
    }

    /// Mars's generated blocks at generation 5, locked (as `luna_blocks_hash` locks Luna's).
    #[test]
    fn mars_generates_as_locked() {
        assert_eq!(format!("{:016x}", blocks_hash(&world())), "d80d401323859b07");
    }

    /// Step 6b: Mars loaded on approach is a stub (no map, heights, caves or ores) until built, then generates bit for
    /// bit as one built at the start (the lock, ores, ledger, spawn); out and in again the same.
    #[test]
    fn mars_loaded_late_is_mars_from_the_start() {
        use crate::world::Source;
        let rows = crate::bodies::of(5);
        let map = || Arc::new(Map::from_bytes(&shared(1, 832).0.to_bytes()).unwrap());
        let list = vec![(1536, Source::Now(None)), (32, Source::Now(None)), (832, Source::Later(map().hash))];
        let mut w = crate::world::World::of_sources(rows, list, 1, 0.0, 5);
        let eager = world();
        w.open_ledger();
        let (stub, all) = (w.ore_left.clone().unwrap(), { let mut e = world(); e.open_ledger(); e.ore_left.unwrap() });
        assert!(!w.loaded(2) && w.loaded(0) && w.bodies[2].map().is_none() && w.bodies[2].ores.is_empty(), "a stub");
        assert_eq!(w.map_hash(2), eager.map_hash(2), "the stub says its map");
        for _ in 0..2 {
            // the real path: the loader finds the map of the hash (`for_hash`: kept, on disk or baked) on its own
            let b = w.loader(2).expect("a stub has a loader")().expect("this build makes this map");
            w.put(2, b);
            assert!(w.loaded(2) && w.builder(2).is_none());
            assert_eq!(blocks_hash(&w), blocks_hash(&eager), "generated as at the start");
            let (a, e) = (&w.bodies[2], &eager.bodies[2]);
            assert_eq!((a.ores.len(), a.caves.len(), a.spawn, a.sea, a.layers), (e.ores.len(), e.caves.len(), e.spawn, e.sea, e.layers));
            assert_eq!(w.ore_left.as_ref().unwrap(), &all, "the ledger as opened with Mars in (stub's {} bodies)", stub.len());
            // (the ledger's world keeps what it loaded: out again only on a client's)
            w.ore_left = None;
            w.unload(2);
            assert!(!w.loaded(2) && w.bodies[2].map().is_none());
            w.ore_left = Some(stub.clone());
        }
    }

    /// Step 6b: from Terra, Mars (a stub) is neither streamed nor asked for: no slot, no map, no tables. A camera
    /// near enough asks for it; once its ground is put in, its chunks stream until it is drawn with no hole (the
    /// sky's point held till then); the camera back on Terra drops every chunk of it and their room.
    #[test]
    fn mars_streams_only_once_it_is_near() {
        use crate::stream::{FrameStats, Opts, Streamer, View};
        use crate::world::Source;
        let rows = crate::bodies::of(5);
        let map = Arc::new(Map::from_bytes(&shared(1, 832).0.to_bytes()).unwrap());
        let list = vec![(1536, Source::Now(None)), (32, Source::Now(None)), (832, Source::Later(map.hash))];
        let mut w = crate::world::World::of_sources(rows, list, 1, 0.0, 5);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        // (a coarse pixel, so the distances below stay in Mars's frame: 1.5 pixels is some 15 km out)
        let px = 0.05;
        let planes = [glam::Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
        let frames = |s: &mut Streamer, w: &crate::world::World, cam: DVec3, n: usize| {
            let view = View::new(cam, planes, w);
            let mut want = Vec::new();
            for _ in 0..n {
                let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
                s.apply(usize::MAX, &mut st, |_, _| {});
                s.frame += 1;
                want = s.seen(w, &view, px);
                s.select(w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
                s.dispatch(w, &mut reqs);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            want
        };
        let terra = w.bodies[0].spawn_point() + w.bodies[0].spawn * 2.0;
        assert_eq!(frames(&mut s, &w, terra, 50), Vec::<usize>::new(), "Mars is not asked for from Terra");
        assert!(s.slots_of(0) > 0 && s.slots_of(2) == 0 && !s.ready(2), "Terra streams, Mars does not");
        // 1.5 pixels across: asked for, not streamed before it is in
        let (mc, mr) = (w.bodies[2].centre, w.bodies[2].radius);
        let near = mc + DVec3::Y * (2.0 * mr / (1.5 * px));
        assert_eq!(frames(&mut s, &w, near, 3), vec![2], "near enough, Mars is asked for");
        assert_eq!(s.slots_of(2), 0);
        let b = w.builder(2).unwrap()(map.clone());
        w.put(2, b);
        let (mut n, t0) = (0, std::time::Instant::now());
        while !s.ready(2) {
            assert!(t0.elapsed().as_secs() < 600, "Mars never drawn whole (its jobs wait behind the bakes of the tests beside it: some minutes)");
            frames(&mut s, &w, near, 1);
            n += 1;
        }
        let held = s.slots_of(2);
        assert!(held > 0, "its chunks are in");
        // between the two thresholds it stays (0.75 px), under OUT_PX it goes
        let mid = mc + DVec3::Y * (2.0 * mr / (0.75 * px));
        assert!(frames(&mut s, &w, mid, 5).is_empty() && s.slots_of(2) > 0, "held between the thresholds");
        let released = s.released.len();
        frames(&mut s, &w, terra, 5);
        assert!(s.slots_of(2) == 0 && !s.ready(2), "dropped back on Terra: {} slots", s.slots_of(2));
        assert!(s.released.len() > released, "its room given back");
        println!("Mars: {held} slots after {n} frames, all gone on Terra");
    }

    /// Step 6b: a player near Mars before its ground is in is held where it is (not dropped through it): a pause, not a
    /// brake. Keeps its speed and may look round; once Mars is in, it goes on as an unheld player would; a teleport
    /// below ground is set on it.
    #[test]
    fn a_player_near_mars_is_held_until_its_ground_is_in() {
        use crate::phys::{self, Input, Player};
        use crate::world::Source;
        let rows = crate::bodies::of(5);
        let map = Arc::new(Map::from_bytes(&shared(1, 832).0.to_bytes()).unwrap());
        let list = vec![(1536, Source::Now(None)), (32, Source::Now(None)), (832, Source::Later(map.hash))];
        let mut w = crate::world::World::of_sources(rows, list, 1, 0.0, 5);
        let m = &w.bodies[2];
        let start = m.centre + DVec3::Y * (m.top(DVec3::Y) + 30.0);
        let below = m.centre + DVec3::Y * (m.top(DVec3::Y) - 5.0);
        let mut p = Player::at(start, DVec3::X);
        let mut deep = Player::at(below, DVec3::X);
        p.vel = DVec3::Y * -20.0;
        let look = Input { fwd: [0.0, 0.0, 1.0], ..Input::default() };
        for _ in 0..60 {
            phys::step(&w, &mut p, &look, phys::DT);
            phys::step(&w, &mut deep, &Input::default(), phys::DT);
        }
        assert!(p.pos == start && p.vel == DVec3::Y * -20.0, "paused: {} m off, {:?} m/s", p.pos.distance(start), p.vel);
        assert!(p.fwd.dot(DVec3::Z) > 0.99, "it looked round while held: {:?}", p.fwd);
        let b = w.builder(2).unwrap()(map);
        w.put(2, b);
        phys::onto_ground(&w, &mut deep);
        assert!(!phys::inside(&w, &deep) && (deep.pos - w.bodies[2].centre).length() >= w.bodies[2].top(DVec3::Y), "set on the ground");
        p.fwd = DVec3::X;
        for _ in 0..600 {
            phys::step(&w, &mut p, &Input::default(), phys::DT);
        }
        // the same fall on a Mars built at the start, step for step
        let eager = world();
        let mut q = Player::at(start, DVec3::X);
        q.vel = DVec3::Y * -20.0;
        for _ in 0..600 {
            phys::step(&eager, &mut q, &Input::default(), phys::DT);
        }
        let m = &w.bodies[2];
        let over = (p.pos - m.centre).length() - m.top((p.pos - m.centre).normalize());
        println!("landed {over:.2} m from the top, on ground {}, inside {}", p.on_ground, phys::inside(&w, &p));
        assert!(p.on_ground && p.pos == q.pos && p.vel == q.vel, "as on Mars from the start: {} m apart", p.pos.distance(q.pos));
    }

    fn blocks_hash(w: &crate::world::World) -> u64 {
        use crate::world::Block;
        let b = &w.bodies[2];
        let n = 832;
        let mut h = crate::world::FNV0;
        for c in (0..6 * n * n).step_by(997) {
            let (f, i, j) = ((c / (n * n)) as u8, (c % n) as i32, ((c / n) % n) as i32);
            let top = w.column_height(Block { body: 2, face: f, pos: glam::IVec3::new(i, j, 0) });
            for z in b.layer_of(top - 70.0).floor() as i32..=b.layer_of(top + 1.0).ceil() as i32 {
                h = crate::world::fnv(h, &w.generated_block(Block { body: 2, face: f, pos: glam::IVec3::new(i, j, z) }).to_le_bytes());
            }
        }
        h
    }
}
