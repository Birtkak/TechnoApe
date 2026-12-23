//! The crust of an airless planet: a body that circles the sun, lists `crust` first, and has neither air nor the
//! valleys air once cut (`bodies::Planet::airless`): Mercury's. Luna's crater law on a world of its own, each landform
//! one the real planet has, the relief exaggerated as Terra's and Mars's is (ADR 0043, 0060):
//! - `crust`: old rough crust, the intercrater ground;
//! - `impacts`: one giant basin a quarter of the planet's width with broken mountains round it, four lesser ones, and
//!   opposite the giant the ground its shock threw into blocks (`JUMBLED`); then Luna's power law of craters
//!   (`luna::K`), the ones older than the plains before them, the rest after;
//! - `volcanism`: lava lies smooth over the north, in the giant basin and round it, drowning what was low; then the
//!   planet cooled and shrank and its crust slid over itself along long cliffs (`Scarp`: every one is steep on one
//!   side); the young craters, the brightest with rays; some dug up the dark graphite of the first crust, and there the
//!   ground is eaten into bright flat **hollows**, where what the sun can boil off has gone; red vents round the giant;
//! - `ice`: the floors of polar craters no sun reaches, hours' walk from ground that melts lead: water ice.
//!
//! What the game keeps is a `bake::Map` of `VERSION` (an airless planet's from 501): per 4 m cell the height and the
//! kind (`KINDS`), under `mars::file`'s name. Its rock provinces are its kinds' (`province`), as Luna's are; its lava
//! tubes are `data/caves.toml`'s, not the map's.
use crate::same::Same;
use super::grid::Grid;
use super::land::Rng;
use super::luna::{self, Crater, Land};
use super::{Map, Stage};
use fastnoise_lite::FastNoiseLite;
use glam::DVec3;
use rayon::prelude::*;
use std::f64::consts::{PI, TAU};
use std::time::Instant;

/// Changes whenever this bake makes other ground or bytes: 500 + its own version.
pub const VERSION: u32 = 502;
/// Its maps before `world::SAME_MATHS`: the same bake with the system's own maths (`super::old`).
pub const BEFORE_SAME: u32 = 501;
/// Whether `version` is a map of an airless planet's crust.
pub fn is(version: u32) -> bool {
    version == VERSION || version == BEFORE_SAME
}

/// The first of its kinds' rows in `data/biomes.toml`; the rest follow in `KINDS`' order.
pub const FIRST: u8 = super::venus::PLAIN + super::venus::KINDS.len() as u8;
pub const CRUST: u8 = FIRST;
pub const PLAIN: u8 = FIRST + 1;
pub const BASIN: u8 = FIRST + 2;
pub const DARK: u8 = FIRST + 3;
pub const HOLLOWS: u8 = FIRST + 4;
pub const RAYS: u8 = FIRST + 5;
pub const VENT: u8 = FIRST + 6;
pub const JUMBLED: u8 = FIRST + 7;
pub const COLD: u8 = FIRST + 8;
pub const KINDS: [&str; 9] = ["intercrater ground", "smooth plain", "giant basin floor", "dark graphite ground", "hollows", "rayed ground", "red vent", "jumbled hills", "polar cold trap"];

/// The rock province under a kind of ground (`data/rocks.toml`).
pub fn province(kind: u8) -> u8 {
    use super::rock::{MERCURY_CRUST, MERCURY_DARK, MERCURY_HOLLOWS, MERCURY_JUMBLED, MERCURY_PLAIN};
    match kind {
        PLAIN | BASIN | VENT => MERCURY_PLAIN,
        DARK => MERCURY_DARK,
        HOLLOWS => MERCURY_HOLLOWS,
        JUMBLED => MERCURY_JUMBLED,
        _ => MERCURY_CRUST,
    }
}

/// Columns per cell: 4 m cells, as Mars's.
const CELL: i32 = 4;
/// The old crust's mean height over the world's datum, m.
const DATUM: f32 = 40.0;
/// Craters from `D_MIN` m to `D_MAX` of the radius.
const D_MIN: f64 = 12.0;
const D_MAX: f64 = 0.14;
/// When (0 the oldest crust, 1 now) the lava plains were laid: the older craters under them are gone.
const T_PLAINS: f64 = 0.55;
/// Craters younger than this throw bright rays, when at least `RAY_D` m wide.
const T_RAYS: f64 = 0.985;
const RAY_D: f64 = 28.0;
/// The giant basin's width over the radius (the real Caloris: 1550 km on a planet of 2440), its floor's depth under
/// the crust and its mountains' height, m.
const GIANT: f64 = 0.63;
const GIANT_DEP: f64 = 52.0;
const GIANT_RIM: f64 = 34.0;
/// How far the jumbled ground reaches round the giant's far side, rad.
const JUMBLE: f64 = 0.42;
/// The northern plains' edge, rad from their middle, and how high the lava stood, m.
const NORTH: f64 = 0.85;
const NORTH_LEVEL: f64 = 46.0;
const SCARPS: usize = 14;
const VENTS: usize = 8;
/// Craters whose floors are eaten into hollows, at most.
const HOLLOWED: usize = 70;

/// A cliff where the shrinking crust slid over itself: a bow of ground raised behind a steep front.
#[derive(Clone, Copy, Debug)]
pub struct Scarp {
    /// The bow's middle, its angle from it, and the azimuth it is centred on and its half span, rad.
    pub c: DVec3,
    pub bow: f64,
    pub az: f64,
    pub span: f64,
    /// Its height, m.
    pub high: f64,
}

impl Scarp {
    fn axes(&self) -> (DVec3, DVec3) {
        let e = self.c.any_orthonormal_vector();
        (e, self.c.cross(e))
    }
    /// The point of its front at `s` of its half span (-1..1).
    pub fn front(&self, s: f64) -> DVec3 {
        let (e1, e2) = self.axes();
        let a = self.az + s * self.span;
        (self.c * self.bow.cos_same() + (e1 * a.cos_same() + e2 * a.sin_same()) * self.bow.sin_same()).normalize()
    }
    /// Its length, m, on a planet of radius r.
    pub fn length(&self, r: f64) -> f64 {
        2.0 * self.span * self.bow.sin_same() * r
    }
}

/// What the bake measured, for its report and its tests.
#[derive(Default)]
pub struct Stats {
    /// The giant basin's middle and width (m), then the lesser ones'.
    pub basins: Vec<(DVec3, f64)>,
    pub scarps: Vec<Scarp>,
    pub vents: Vec<DVec3>,
    pub craters: usize,
    pub rayed: usize,
    pub hollows: usize,
    /// Every kind's area, m^2.
    pub area: [f64; 9],
    pub seconds: f64,
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn at(n: &FastNoiseLite, p: DVec3) -> f64 {
    n.get_noise_3d(p.x as f32, p.y as f32, p.z as f32) as f64
}
/// Every cell within `a` radians of `c`, with its angle.
fn each(land: &Land, c: DVec3, a: f64, mut f: impl FnMut(usize, f64)) {
    let r = land.r;
    land.cap(c, 2.0 * (0.5 * a.min(PI)).sin_same() * r * 1.0001, |cell, dist| f(cell, 2.0 * (dist / (2.0 * r)).min(1.0).asin_same()));
}

struct Work {
    seed: i32,
    rng: Rng,
    land: Land,
    young: Vec<Crater>,
    stats: Stats,
}

/// The bake of a list (`super::check`ed for a planet), its stages in order; `age` is the row's, `high` the sun's height
/// over its equator at most, rad (`bodies::Planet::airless`).
pub fn run(stages: &[Stage], seed: i32, n: i32, age: f64, high: f64) -> (Map, Stats) {
    use Stage::*;
    super::check(stages, false).unwrap_or_else(|e| panic!("a bake of {stages:?}: {e}"));
    assert!(stages[0] == Crust && !stages.contains(&Erosion), "an airless planet's crust: {stages:?}");
    let (t0, mut lap) = (Instant::now(), Instant::now());
    let mut w = crust(seed, n);
    super::body_lap("mercury", "crust", &mut lap);
    let volcanism_too = stages.contains(&Volcanism);
    for &st in &stages[1..] {
        match st {
            Impacts => {
                impacts(&mut w, age);
                if !volcanism_too {
                    young(&mut w);
                }
            }
            Volcanism => {
                plains(&mut w);
                scarps(&mut w);
                young(&mut w);
                vents(&mut w);
            }
            Ice => ice(&mut w, high),
            Plates | Crust | Erosion | Climate | Life => unreachable!("checked: one crust, no plates or air on it"),
        }
        super::body_lap("mercury", &format!("{st:?}"), &mut lap);
    }
    let Work { land, mut stats, .. } = w;
    let mut land = land;
    // (held to the world's columns, `Body::held_ground`)
    land.h.iter_mut().for_each(|h| *h = h.clamp(-55.0, 370.0));
    for c in 0..land.g.n() {
        stats.area[(land.kind[c] - FIRST) as usize] += land.g.area(c as u32) as f64;
    }
    let spawn = luna::spawn(&land, CELL);
    let mut map = Map { version: VERSION, seed, n, m: land.g.m as u32, h: land.h, biome: land.kind, spawn, ..Map::empty() };
    map.finish(&map.to_bytes());
    stats.seconds = t0.elapsed().as_secs_f64();
    eprintln!("[bake] an airless planet's crust of seed {seed} planet {n}: {:.1} s", stats.seconds);
    (map, stats)
}

fn crust(seed: i32, n: i32) -> Work {
    let m = (n / CELL).max(4) as usize;
    let r = n as f64 / (2.0 * PI / 3.0).sqrt();
    let (rough, region) = (luna::noise(seed, 0x51, 1.0 / 150.0, 4), luna::noise(seed, 0x52, 1.0 / 900.0, 2));
    let g = Grid::new(m, r);
    let h = (0..g.n() as u32)
        .into_par_iter()
        .map(|c| {
            let p = g.d(c) * r;
            DATUM + (9.0 * at(&rough, p) + 12.0 * at(&region, p)) as f32
        })
        .collect();
    let land = Land { kind: vec![CRUST; g.n()], g, r, h };
    Work { seed, rng: Rng::new(seed as u32 as u64 ^ 0x4d65_7263), land, young: Vec::new(), stats: Stats::default() }
}

fn impacts(w: &mut Work, age: f64) {
    let Work { seed, rng, land, young, stats, .. } = w;
    let r = land.r;
    // the giant, well off the poles, so the sun crosses it
    let giant = loop {
        let c = rng.dir();
        if c.z.abs() < 0.6 {
            break c;
        }
    };
    stats.basins.push((giant, GIANT * r));
    let mut near = 0.5;
    while stats.basins.len() < 5 {
        let (c, d) = (rng.dir(), r * rng.range(0.2, 0.32));
        // apart from the others, and off the jumbled ground (a little nearer each try, so there is always room)
        near = (near + 0.001f64).min(0.95);
        if stats.basins.iter().all(|b| c.dot(b.0) < near) && c.dot(-giant) < 0.8 {
            stats.basins.push((c, d));
        }
    }
    let (blocks, bend) = (luna::noise(*seed, 0x53, 1.0 / 45.0, 3), luna::noise(*seed, 0x54, 1.0 / 260.0, 2));
    let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
    for (k, &(c, d)) in stats.basins.iter().enumerate() {
        let rb = 0.5 * d / r;
        let (dep, rim) = if k == 0 { (GIANT_DEP, GIANT_RIM) } else { ((0.06 * d).min(34.0), 12.0) };
        let g = &land.g;
        each(land, c, 1.7 * rb, |cell, a| {
            let p = g.d(cell as u32) * r;
            let x = a / rb * (1.0 + 0.05 * at(&bend, p));
            // its bowl, and round it mountains broken into blocks
            let bowl = -dep * (1.0 - smooth(0.72, 1.0, x));
            let ring = rim * smooth(0.86, 1.02, x) * (1.0 - smooth(1.08, 1.6, x)) * (0.55 + 0.9 * at(&blocks, p).abs() + 0.35 * at(&blocks, p));
            let flat = smooth(1.05, 0.8, x);
            h[cell] = ((1.0 - flat) * h[cell] as f64 + flat * DATUM as f64 + bowl + ring) as f32;
        });
    }
    // the far side of the giant: its shock met there and threw the crust into hills and grooves
    let g = &land.g;
    each(land, -giant, JUMBLE * 1.2, |cell, a| {
        let p = g.d(cell as u32) * r;
        let t = 1.0 - smooth(0.75, 1.0, a / JUMBLE * (1.0 + 0.15 * at(&bend, p)));
        if t > 0.0 {
            let v = at(&blocks, p);
            h[cell] += (t * (26.0 * (v.abs() * 2.0).min(1.0) - 9.0 + 7.0 * at(&bend, p))) as f32;
            if t > 0.4 {
                kind[cell] = JUMBLED;
            }
        }
    });
    (land.h, land.kind) = (h, kind);

    let count = (luna::K * age * 4.0 * PI * r * r / (D_MIN * D_MIN)) as usize;
    let mut all = Vec::new();
    for _ in 0..count {
        let d = D_MIN / rng.f().max(1e-12).sqrt();
        let (c, t) = (rng.dir(), rng.f());
        if d <= D_MAX * r {
            all.push(Crater::new(c, d, t, false, false));
        }
    }
    all.sort_by(|a, b| a.t.total_cmp(&b.t));
    stats.craters = all.len();
    *young = all.split_off(all.partition_point(|c| c.t < T_PLAINS));
    for cr in &mut all {
        land.stamp(cr, &[], false);
    }
}

/// The lava: over the north, in the giant basin and the lesser ones, and pooled round the giant. High rims stand out.
fn plains(w: &mut Work) {
    let Work { seed, rng, land, stats, .. } = w;
    let r = land.r;
    let (lobe, ridge) = (luna::noise(*seed, 0x55, 1.0 / 420.0, 3), luna::noise(*seed, 0x56, 1.0 / 130.0, 2));
    let north = (DVec3::Z + rng.dir() * 0.3).normalize();
    let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
    let g = &land.g;
    // a plain's ground at p: level but for its wrinkle ridges, long low swells where the lava sank and buckled
    let wrinkled = |level: f64, p: DVec3| level + 3.0 * (1.0 - 7.0 * at(&ridge, p).abs()).max(0.0) + 0.5 * at(&lobe, p);
    let mut lay = |cell: usize, level: f64, k: u8, p: DVec3| {
        let v = wrinkled(level, p);
        if (h[cell] as f64) < v {
            h[cell] = v as f32;
            kind[cell] = k;
        }
    };
    each(land, north, NORTH * 1.35, |cell, a| {
        let p = g.d(cell as u32) * r;
        let x = a / (NORTH * (1.0 + 0.3 * at(&lobe, p)));
        if x < 1.0 {
            // (falling toward its edge, where it ends in the low ground between old rims)
            lay(cell, NORTH_LEVEL + 6.0 - 20.0 * smooth(0.6, 1.0, x), PLAIN, p);
        }
    });
    for (k, &(c, d)) in stats.basins.iter().enumerate() {
        let rb = 0.5 * d / r;
        each(land, c, 1.9 * rb, |cell, a| {
            let (p, x) = (g.d(cell as u32) * r, a / rb);
            if x < 1.0 {
                let floor = if k == 0 { DATUM as f64 - GIANT_DEP + 16.0 } else { DATUM as f64 - (0.06 * d).min(34.0) + 9.0 };
                lay(cell, floor, if k == 0 { BASIN } else { PLAIN }, p);
            } else if k == 0 && x > 1.2 && at(&lobe, p) > -0.1 {
                lay(cell, DATUM as f64 + 7.0 - 12.0 * smooth(1.5, 1.9, x), PLAIN, p);
            }
        });
    }
    (land.h, land.kind) = (h, kind);
}

/// The planet shrank as its great core froze: its crust broke and slid over itself. Cliffs up to 30 m high and
/// hundreds of metres long, through whatever craters stood there.
fn scarps(w: &mut Work) {
    let Work { seed, rng, land, stats, .. } = w;
    let r = land.r;
    let wander = luna::noise(*seed, 0x57, 1.0 / 170.0, 3);
    let giant = stats.basins[0].0;
    let mut tries = 0;
    while stats.scarps.len() < SCARPS && tries < 4000 {
        tries += 1;
        let k = stats.scarps.len();
        let bow = rng.range(0.25, 0.5);
        // (the first is the longest and the highest)
        let s = Scarp { c: rng.dir(), bow, az: rng.range(0.0, TAU), span: if k == 0 { 1.0 } else { rng.range(0.35, 0.8) }, high: if k == 0 { 32.0 } else { rng.range(12.0, 27.0) } };
        let mid = s.front(0.0);
        // clear of the giant and of each other
        if mid.dot(giant) > 0.88 || stats.scarps.iter().any(|o| mid.dot(o.front(0.0)) > 0.93) {
            continue;
        }
        stats.scarps.push(s);
    }
    let mut h = std::mem::take(&mut land.h);
    let g = &land.g;
    for s in &stats.scarps {
        let (e1, e2) = s.axes();
        each(land, s.c, s.bow * 1.15, |cell, a| {
            let d = g.d(cell as u32);
            let da = (d.dot(e2).atan2_same(d.dot(e1)) - s.az + TAU * 1.5).rem_euclid(TAU) - PI;
            let along = da.abs() / s.span;
            if along >= 1.0 {
                return;
            }
            // metres behind its front, which wanders
            let back = (s.bow - a) * r + 16.0 * at(&wander, d * r);
            let up = smooth(0.0, 13.0, back) * (1.0 - smooth(30.0, 230.0, back));
            h[cell] += (s.high * up * (1.0 - smooth(0.55, 1.0, along))) as f32;
        });
    }
    land.h = h;
}

/// The craters since the plains, oldest first: bright rays round the youngest; dark graphite dug up by some, and
/// hollows eaten into that.
fn young(w: &mut Work) {
    let Work { seed, rng, land, young, stats, .. } = w;
    let r = land.r;
    let patch = luna::noise(*seed, 0x58, 1.0 / 70.0, 3);
    let mut dark: Vec<(DVec3, f64)> = Vec::new();
    for cr in young.iter_mut() {
        land.stamp(cr, &[], false);
        let (c, rc) = (cr.c, 0.5 * cr.d);
        let (e1, e2) = (c.any_orthonormal_vector(), c.cross(c.any_orthonormal_vector()));
        let digs = cr.d >= 55.0 && rng.f() < 0.14;
        let rays: Vec<(f64, f64)> = if cr.t > T_RAYS && cr.d >= RAY_D { (0..11).map(|_| (rng.range(0.0, TAU), rng.f())).collect() } else { Vec::new() };
        if !digs && rays.is_empty() {
            continue;
        }
        let mut kind = std::mem::take(&mut land.kind);
        let g = &land.g;
        land.cap(c, rc * if rays.is_empty() { 2.4 } else { 9.0 }, |cell, dist| {
            let (x, d) = (dist / rc, g.d(cell as u32));
            if digs && x < 1.7 + 1.2 * at(&patch, d * r) {
                kind[cell] = DARK;
            } else if !rays.is_empty() {
                let v = d - c;
                let phi = v.dot(e2).atan2_same(v.dot(e1));
                let on = x < 1.4 || rays.iter().any(|&(a, len)| ((phi - a + TAU * 1.5).rem_euclid(TAU) - PI).abs() < 0.03 + 0.16 / x && x < 3.0 + 6.0 * len);
                if on {
                    kind[cell] = RAYS;
                }
            }
        });
        land.kind = kind;
        stats.rayed += !rays.is_empty() as usize;
        if digs {
            dark.push((c, cr.d));
        }
    }
    // the hollows, in the youngest dark craters: flat bright pits without a rim, on floor and wall
    for &(c, d) in dark.iter().rev().take(HOLLOWED) {
        let (e1, e2) = (c.any_orthonormal_vector(), c.cross(c.any_orthonormal_vector()));
        for _ in 0..5 + (d / 9.0) as usize {
            let (a, out) = (rng.range(0.0, TAU), 0.5 * d * rng.f().sqrt() * 1.05);
            let at_ = (c + (e1 * a.cos_same() + e2 * a.sin_same()) * (out / r)).normalize();
            let (rad, dep) = (rng.range(8.0, 17.0), rng.range(2.5, 5.0));
            let floor = land.h[land.g.locate(at_) as usize] - dep as f32;
            let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
            let g = &land.g;
            land.cap(at_, 1.5 * rad, |cell, dist| {
                let x = dist / (rad * (1.0 + 0.5 * at(&patch, g.d(cell as u32) * r * 2.0)));
                if x < 1.0 && kind[cell] != HOLLOWS {
                    h[cell] = h[cell].min(floor);
                }
                if x < 1.35 {
                    kind[cell] = HOLLOWS;
                }
            });
            (land.h, land.kind) = (h, kind);
            stats.hollows += 1;
        }
    }
}

/// Where gas blew lava to dust round the giant's edge: a deep pit without a rim in a wide red blanket.
fn vents(w: &mut Work) {
    let Work { seed, rng, land, stats, .. } = w;
    let r = land.r;
    let ragged = luna::noise(*seed, 0x59, 1.0 / 60.0, 3);
    let (c, d) = stats.basins[0];
    let (e1, e2) = (c.any_orthonormal_vector(), c.cross(c.any_orthonormal_vector()));
    let turn = rng.range(0.0, TAU);
    for k in 0..VENTS {
        let (a, out) = (turn + (k as f64 + rng.range(-0.3, 0.3)) / VENTS as f64 * TAU, 0.5 * d / r * rng.range(0.82, 1.2));
        let v = (c * out.cos_same() + (e1 * a.cos_same() + e2 * a.sin_same()) * out.sin_same()).normalize();
        let (pit, reach, dep) = (rng.range(16.0, 30.0), rng.range(80.0, 150.0), rng.range(10.0, 20.0));
        let (mut h, mut kind) = (std::mem::take(&mut land.h), std::mem::take(&mut land.kind));
        let g = &land.g;
        land.cap(v, 1.5 * reach, |cell, dist| {
            let n = 1.0 + 0.5 * at(&ragged, g.d(cell as u32) * r);
            let x = dist / (pit * n);
            h[cell] -= (dep * (1.0 - smooth(0.55, 1.0, x))) as f32;
            if dist < reach * n && kind[cell] != HOLLOWS {
                kind[cell] = VENT;
            }
        });
        (land.h, land.kind) = (h, kind);
        stats.vents.push(v);
    }
}

/// The polar ground the sun never reaches.
fn ice(w: &mut Work, high: f64) {
    let land = &mut w.land;
    let q = land.g.m / 4;
    for (c, _) in luna::polar_shadow(land, high) {
        let (f, i, j) = (c / (q * q), c % q, (c / q) % q);
        for b in 0..4 {
            for a in 0..4 {
                let cell = land.g.idx(f, 4 * i + a, 4 * j + b) as usize;
                land.kind[cell] = COLD;
            }
        }
    }
}

impl Stats {
    /// One JSON line of the numbers (`technoape-server bakemap`).
    pub fn json(&self, map: &Map) -> String {
        let all: f64 = self.area.iter().sum();
        let kinds: Vec<String> = KINDS.iter().zip(self.area).map(|(n, a)| format!("\"{n}\": {:.4}", a / all)).collect();
        let scarps: Vec<String> = self.scarps.iter().map(|s| format!("[{:.0}, {:.0}]", s.length(map.radius()), s.high)).collect();
        let (lo, hi) = map.h.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
        format!(
            "{{\"seed\": {}, \"n\": {}, \"seconds\": {:.2}, \"bytes\": {}, \"hash\": \"{:016x}\", \"kinds_share\": {{{}}}, \"craters\": {}, \"rayed\": {}, \"hollows\": {}, \"scarps_m_long_high\": [{}], \"vents\": {}, \"min_h\": {lo:.1}, \"max_h\": {hi:.1}}}",
            map.seed, map.n, self.seconds, map.to_bytes().len(), map.hash, kinds.join(", "), self.craters, self.rayed, self.hollows, scarps.join(", "), self.vents.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: [Stage; 4] = [Stage::Crust, Stage::Impacts, Stage::Volcanism, Stage::Ice];

    /// The map has what the row calls for on two seeds, within the world's columns, and reads back from its bytes; a
    /// kind that is not Mercury's is refused.
    #[test]
    fn the_map_has_what_the_row_calls_for_and_reads_back() {
        let row = crate::bodies::BODIES.iter().find(|r| r.name == "Mercury").unwrap();
        let high = row.bake.as_ref().unwrap().2.as_ref().unwrap().airless.unwrap();
        for seed in [1, 2] {
            let (m, s) = run(&LIST, seed, row.n, 1.0, high);
            eprintln!("{}", s.json(&m));
            let all: f64 = s.area.iter().sum();
            for (k, a) in s.area.iter().enumerate() {
                assert!(*a > 0.0, "seed {seed}: no {}", KINDS[k]);
            }
            let share = |k: u8| s.area[(k - FIRST) as usize] / all;
            assert!((0.12..0.45).contains(&(share(PLAIN) + share(BASIN))), "seed {seed}: plains {:.3}", share(PLAIN) + share(BASIN));
            assert!(share(CRUST) > 0.35, "seed {seed}: old ground {:.3}", share(CRUST));
            assert!(s.scarps.len() >= 10 && s.vents.len() == VENTS && s.basins.len() == 5);
            let (lo, hi) = m.h.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
            assert!(lo > -55.0 && hi < 200.0, "seed {seed}: heights {lo:.1} to {hi:.1}, none held by the clamp");
            // the longest cliff is one: 20 m or more within a few cells of its front, on its steep side
            let g = Grid::new(m.m as usize, m.radius());
            let front = s.scarps[0];
            let step = |s: f64| {
                let p = front.front(s);
                let out = (p - front.c * p.dot(front.c)).normalize();
                let h = |m_: f64| m.h[g.locate((p + out * (m_ / m.radius())).normalize()) as usize];
                h(-40.0) - h(24.0)
            };
            let mut steps: Vec<f32> = (0..21).map(|k| step(-0.5 + k as f64 / 20.0)).collect();
            steps.sort_by(f32::total_cmp);
            assert!(steps[10] > 14.0, "seed {seed}: the cliff's step {steps:?}");
            let back = Map::from_bytes(&m.to_bytes()).unwrap();
            assert_eq!((back.hash, back.version, &back.biome), (m.hash, VERSION, &m.biome));
            let mut odd = back;
            odd.biome[0] = FIRST - 1;
            assert!(Map::from_bytes(&odd.to_bytes()).is_err(), "a kind that is not its own");
        }
        assert_eq!(run(&LIST, 3, 416, 1.0, high).0.hash, run(&LIST, 3, 416, 1.0, high).0.hash, "the same twice");
    }

    /// In the world, at its row's size: three turns in two years, noon coming back to a column every second year; noon near
    /// 346 C (the real one's at this mean distance; its 430 is at its nearest) and the night near -184 C, nothing set for it, middle latitudes mild under the ground; its pull 0.38 of
    /// Terra's; its grid down to its metal sea; oldhamite under the hollows alone, and lava tubes in the plains.
    #[test]
    fn mercury_in_the_world_turns_bakes_and_holds_its_ore() {
        use crate::world::{World, GENERATION};
        let rows = crate::bodies::of(GENERATION);
        let me = rows.iter().position(|r| r.name == "Mercury").unwrap();
        let map = rows[me].bake.as_ref().unwrap().get(1, rows[me].n);
        // (the others without their maps; Terra and Luna at their size: they set the sun's, the distances' and the pull's scale)
        let list = rows.iter().enumerate().map(|(i, r)| if i == me { (r.n, Some(map.clone())) } else { ([6144, 1664, 64][i.min(2)], None) }).collect();
        let mut w = World::of(rows, list, 1, 0.0, GENERATION);
        let b = w.bodies[me].clone();
        let sun_in = |w: &World, t: f64| {
            let p = w.pose(me, t);
            (p.rot.inverse() * (w.sky.sun(t) - p.centre)).normalize()
        };
        assert!((b.period / b.day - 1.5).abs() < 1e-12, "{} turns a year", b.period / b.day);
        let (s0, one, two) = (sun_in(&w, 0.0), sun_in(&w, b.period), sun_in(&w, 2.0 * b.period));
        assert!(s0.dot(one) < -0.999 && s0.dot(two) > 0.999_999, "midnight after one year, noon after two: {} {}", s0.dot(one), s0.dot(two));
        assert!((crate::sky::REPEAT / b.period / 2.0).fract().abs() < 1e-9, "its lock repeats with the sky");
        let temp = |w: &World, d: DVec3| w.dust(me, 0.0, true).at(d);
        let (noon, dawn) = (temp(&w, s0), (0..36).map(|k| temp(&w, glam::DQuat::from_rotation_z(k as f64 / 36.0 * TAU) * s0)).fold(f64::MAX, f64::min));
        let mean = |lat: f64| w.dust(me, 0.0, true).mean(DVec3::new(lat.to_radians().cos(), 0.0, lat.to_radians().sin()));
        eprintln!("Mercury: year {:.1} days, noon {noon:.0} C, coldest {dawn:.0} C, under the ground at 0/45/65/80 deg {:.0} {:.0} {:.0} {:.0} C, {} layers of mantle, {} ores, {} caves", b.period / crate::sky::DAY, mean(0.0), mean(45.0), mean(65.0), mean(80.0), b.mantle, b.ores.len(), b.caves.len());
        assert!((335.0..355.0).contains(&noon) && (-195.0..-170.0).contains(&dawn), "noon {noon}, coldest {dawn}");
        assert!(mean(0.0) > 30.0 && mean(65.0) < 0.0, "somewhere between, a mild cave");
        let pull = |i: usize| w.bodies[i].interior.surface_g;
        eprintln!("pull {:.3}, core {:?}", pull(me), b.interior.zones.iter().map(|z| (z.outer / b.radius * 1000.0).round()).collect::<Vec<_>>());
        assert!(b.mantle > 0);
        let kind = |o: &crate::ore::OreBody| crate::ore::MINERALS.kinds[o.kind as usize].name.as_str();
        assert!(b.ores.len() >= 10 && b.ores.iter().all(|o| kind(o) == "oldhamite pocket"), "{} ores", b.ores.len());
        for o in &b.ores {
            let k = b.biome_at(o.face as usize, o.at.x, o.at.y, b.dir(o.face as usize, o.at.x, o.at.y));
            assert_eq!(k, Some(HOLLOWS), "{o:?}");
        }
        assert!(b.caves.len() >= 5, "{} tubes", b.caves.len());
        w.time = 0.5 * b.period;
        assert!(temp(&w, s0) < noon - 200.0, "dusk by a half year");
    }
}
