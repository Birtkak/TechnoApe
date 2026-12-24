//! The four plain moons of Uranus: Ariel, Umbriel, Titania and Oberon, one bake with a look each (`Look`), and the tools
//! the bakes of Miranda (`super::miranda`) and Triton (`super::triton`) share with it. All are grey water ice as hard as
//! rock, airless, and differ as the real ones do:
//! - **Ariel**, the brightest: its crust pulled apart into long flat-floored canyons that something slushy half filled, few
//!   old craters;
//! - **Umbriel**, the darkest and oldest: craters on craters under a cover of soot-dark ice, one bright ring on a crater's floor;
//! - **Titania**, the largest: one great canyon (Messina) across it, with branches, its walls bright with frost;
//! - **Oberon**: old craters, some with floors as black as tar, and one lone mountain, the peak of a crater the ice has
//!   long since swallowed.
//!
//! The relief is exaggerated as every small world's is (ADR 0060).
use super::crusts::{first, Crust, Order};
use super::grid::Grid;
use super::land::Rng;
use super::luna::{self, Crater, Land};
use super::{Map, Stage};
use crate::same::Same;
use fastnoise_lite::FastNoiseLite;
use glam::DVec3;
use rayon::prelude::*;
use std::f64::consts::{PI, TAU};

/// Columns a cell, as Luna's.
pub(super) const CELL: i32 = luna::CELL;
/// Columns a cell of a world `n` columns wide: Mars's 4 on one as wide as Luna or wider, a quarter of the work, the memory and the file.
pub(super) const fn cell(n: i32) -> i32 {
    if n >= 3000 { 4 } else { CELL }
}
/// Heights the world's columns hold (`world::Body::held_ground`).
const HELD: (f32, f32) = (-55.0, 370.0);

pub(super) fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
pub(super) fn at(n: &FastNoiseLite, p: DVec3) -> f64 {
    n.get_noise_3d(p.x as f32, p.y as f32, p.z as f32) as f64
}

/// A bake under way: its ground, all of the first kind, and its dice.
pub(super) struct Work {
    pub seed: i32,
    pub n: i32,
    pub r: f64,
    pub rng: Rng,
    pub land: Land,
    pub first: u8,
}

impl Work {
    /// Old rough crust round `datum` m, its roughness `rough` m.
    pub fn new(o: &Order, version: u32, datum: f64, rough: f64) -> Work {
        assert!(o.stages[0] == Stage::Crust, "a crust: {:?}", o.stages);
        let r = o.n as f64 / (2.0 * PI / 3.0).sqrt();
        let g = Grid::new((o.n / cell(o.n)).max(4) as usize, r);
        let (small, wide) = (luna::noise(o.seed, version as i32, 1.0 / 90.0, 4), luna::noise(o.seed, version as i32 ^ 0x77, 1.0 / 500.0, 2));
        let h = (0..g.n() as u32)
            .into_par_iter()
            .map(|c| {
                let p = g.d(c) * r;
                (datum + rough * (0.6 * at(&small, p) + at(&wide, p))) as f32
            })
            .collect();
        let first = first(version);
        Work { seed: o.seed, n: o.n, r, rng: Rng::new(o.seed as u32 as u64 ^ (version as u64) << 32), land: Land { kind: vec![first; g.n()], g, r, h }, first }
    }

    /// Every cell, with its place on the unit sphere, its height and its kind (from 0).
    pub fn each(&mut self, f: impl Fn(DVec3, &mut f32, &mut u8) + Sync) {
        let (g, first) = (&self.land.g, self.first);
        self.land.h.par_iter_mut().zip(&mut self.land.kind).enumerate().for_each(|(c, (h, k))| {
            let mut kind = *k - first;
            f(g.d(c as u32), h, &mut kind);
            *k = first + kind;
        });
    }

    /// Every cell within `a` radians of `c`: the angle, its height and its kind (from 0).
    pub fn near(&mut self, c: DVec3, a: f64, mut f: impl FnMut(DVec3, f64, &mut f32, &mut u8)) {
        let (mut h, mut kind) = (std::mem::take(&mut self.land.h), std::mem::take(&mut self.land.kind));
        let (r, first) = (self.r, self.first);
        let g = &self.land.g;
        self.land.cap(c, 2.0 * (0.5 * a.min(PI)).sin_same() * r * 1.0001, |cell, dist| {
            let mut k = kind[cell] - first;
            f(g.d(cell as u32), 2.0 * (dist / (2.0 * r)).min(1.0).asin_same(), &mut h[cell], &mut k);
            kind[cell] = first + k;
        });
        (self.land.h, self.land.kind) = (h, kind);
    }

    /// Craters by Luna's power law times `share`, from `from` m to `to` of the radius wide, stamped oldest first; the
    /// youngest `young` share of them, `wide` m and more, made `fresh` with bright rays. The craters, oldest first.
    pub fn craters(&mut self, share: f64, (from, to): (f64, f64), young: f64, wide: f64, fresh: Option<u8>) -> Vec<(DVec3, f64, f64)> {
        let count = (luna::K * share * 4.0 * PI * self.r * self.r / (from * from)) as usize;
        let mut all = Vec::new();
        for _ in 0..count {
            let d = from / self.rng.f().max(1e-12).sqrt();
            let (c, t) = (self.rng.dir(), self.rng.f());
            if d <= to * self.r {
                all.push((c, d, t));
            }
        }
        all.sort_by(|a, b| a.2.total_cmp(&b.2));
        for &(c, d, t) in &all {
            self.land.stamp(&mut Crater::new(c, d, t, false, false), &[], false);
            if let Some(k) = fresh.filter(|_| t > 1.0 - young && d >= wide) {
                self.rays(c, 0.5 * d, k);
            }
        }
        all
    }

    /// The bright ground of a young crater of radius `rc` m at `c`: its bowl, and rays out to seven times as far.
    pub fn rays(&mut self, c: DVec3, rc: f64, kind: u8) {
        let (e1, e2) = (c.any_orthonormal_vector(), c.cross(c.any_orthonormal_vector()));
        let rays: Vec<(f64, f64)> = (0..10).map(|_| (self.rng.range(0.0, TAU), self.rng.f())).collect();
        let r = self.r;
        self.near(c, 7.0 * rc / r, |d, a, _, k| {
            let x = a * r / rc;
            let v = d - c;
            let phi = v.dot(e2).atan2_same(v.dot(e1));
            if x < 1.35 || rays.iter().any(|&(a, len)| ((phi - a + TAU * 1.5).rem_euclid(TAU) - PI).abs() < 0.04 + 0.17 / x && x < 2.5 + 4.5 * len) {
                *k = kind;
            }
        });
    }

    /// A canyon along `line`: `half` m to each side a flat floor `deep` m down, walls as steep as cells make them; its
    /// floor's kind and its walls'. It ends shallow.
    pub fn canyon(&mut self, line: &Line, half: f64, deep: f64, floor: u8, wall: u8) {
        let bend = luna::noise(self.seed, 0x2a1, 1.0 / 110.0, 3);
        let r = self.r;
        self.each(|d, h, k| {
            let Some((side, along)) = line.at(d, (1.8 * half + 40.0) / r) else { return };
            let ends = smooth(0.0, 0.2, along) * smooth(1.0, 0.8, along);
            let u = (side * r + 22.0 * at(&bend, d * r)).abs() / (half * (0.45 + 0.55 * ends));
            let t = 1.0 - smooth(0.82, 1.12, u);
            if t > 0.0 && ends > 0.0 {
                // (the floor lies as deep under the ground as that is high on the whole: level, not a copy of what was there)
                let level = 0.25 * *h as f64 + 0.75 * 30.0 - deep * ends;
                *h = (*h as f64 * (1.0 - t) + t * level.min(*h as f64)) as f32;
                if ends > 0.25 {
                    *k = if u < 0.8 { floor } else { wall };
                }
            }
        });
    }

    /// The map of what was made.
    pub fn finish(mut self, version: u32) -> Map {
        self.land.h.iter_mut().for_each(|h| *h = h.clamp(HELD.0, HELD.1));
        let spawn = luna::spawn(&self.land, cell(self.n));
        let mut map = Map { version, seed: self.seed, n: self.n, m: self.land.g.m as u32, h: self.land.h, biome: self.land.kind, spawn, ..Map::empty() };
        map.finish(&map.to_bytes());
        map
    }
}

/// An arc of a great circle: from `a` toward `b`, `len` radians long.
#[derive(Clone, Copy, Debug)]
pub(super) struct Line {
    a: DVec3,
    /// Square to it, and the way it runs at `a`.
    side: DVec3,
    way: DVec3,
    pub len: f64,
}

impl Line {
    pub fn new(a: DVec3, toward: DVec3, len: f64) -> Line {
        let side = a.cross(toward).normalize();
        Line { a, side, way: side.cross(a).normalize(), len }
    }
    /// One anywhere.
    pub fn any(rng: &mut Rng, len: f64) -> Line {
        let a = rng.dir();
        loop {
            let b = rng.dir();
            if a.cross(b).length() > 0.3 {
                return Line::new(a, b, len);
            }
        }
    }
    /// The point `s` of its length along it (0..1).
    pub fn point(&self, s: f64) -> DVec3 {
        (self.a * (s * self.len).cos_same() + self.way * (s * self.len).sin_same()).normalize()
    }
    /// Radians to its side (over 0 on `side`'s) and how far along (0..1) `d` lies, within `reach` radians of it.
    pub fn at(&self, d: DVec3, reach: f64) -> Option<(f64, f64)> {
        let s = d.dot(self.side);
        if s.abs() > reach {
            return None;
        }
        let along = d.dot(self.way).atan2_same(d.dot(self.a)).rem_euclid(TAU) / self.len;
        (along <= 1.0).then(|| (s.asin_same(), along))
    }
}

/// The kinds of the four, from 0: the old ground, then two of its own.
const GROUND: u8 = 0;
const OWN: u8 = 1;
const FRESH: u8 = 2;

const fn plain(_: usize) -> usize {
    0
}

pub const ARIEL: Crust = Crust { name: "ariel", body: "Ariel", version: 821, kinds: &[("ariel plain", [176, 176, 178]), ("ariel canyon floor", [206, 206, 204]), ("ariel bright crater", [232, 238, 244])], provinces: &[], province: plain, bake: ariel };
pub const UMBRIEL: Crust = Crust { name: "umbriel", body: "Umbriel", version: 831, kinds: &[("umbriel dark plain", [84, 82, 84]), ("umbriel old basin", [104, 102, 102]), ("umbriel bright ring", [222, 226, 230])], provinces: &[], province: plain, bake: umbriel };
pub const TITANIA: Crust = Crust { name: "titania", body: "Titania", version: 841, kinds: &[("titania plain", [150, 142, 136]), ("titania canyon", [212, 208, 202]), ("titania bright crater", [226, 230, 234])], provinces: &[], province: plain, bake: titania };
pub const OBERON: Crust = Crust { name: "oberon", body: "Oberon", version: 851, kinds: &[("oberon plain", [132, 118, 110]), ("oberon dark floor", [56, 46, 44]), ("oberon bright crater", [214, 214, 214])], provinces: &[], province: plain, bake: oberon };

fn ariel(o: &Order) -> Map {
    let mut w = Work::new(o, ARIEL.version, 34.0, 12.0);
    w.craters(0.45 * o.age, (10.0, 0.12), 0.0, 0.0, None);
    // the canyons: some long ones that run about one way, and cross ones between them
    let pole = w.rng.dir();
    for k in 0..9 {
        let a = w.rng.dir();
        let toward = if k < 6 { pole.cross(a).normalize_or(a.any_orthonormal_vector()) } else { pole };
        let (len, half, deep) = (w.rng.range(0.8, 1.9), w.rng.range(20.0, 44.0), w.rng.range(30.0, 52.0));
        w.canyon(&Line::new(a, toward, len), half, deep, OWN, FRESH);
    }
    w.craters(0.05 * o.age, (12.0, 0.08), 0.35, 26.0, Some(FRESH));
    w.finish(ARIEL.version)
}

fn umbriel(o: &Order) -> Map {
    let mut w = Work::new(o, UMBRIEL.version, 40.0, 14.0);
    let r = w.r;
    // a few wide old basins, a little paler
    for _ in 0..5 {
        let (c, d) = (w.rng.dir(), r * w.rng.range(0.25, 0.45));
        w.land.stamp(&mut Crater::new(c, d, 0.05, true, false), &[], false);
        w.near(c, 0.42 * d / r, |_, _, _, k| *k = OWN);
    }
    w.craters(1.15 * o.age, (8.0, 0.16), 0.0, 0.0, None);
    // the bright ring: frost on the floor of one crater near the equator, round its middle
    let c = (DVec3::Y + w.rng.dir() * 0.35).normalize();
    let d = 0.22 * r;
    w.land.stamp(&mut Crater::new(c, d, 0.9, false, false), &[], false);
    let ragged = luna::noise(o.seed, 0x2b7, 1.0 / 18.0, 2);
    w.near(c, 0.5 * d / r, |p, a, _, k| {
        let x = a * r / (0.5 * d) + 0.09 * at(&ragged, p * r);
        if (0.38..0.78).contains(&x) {
            *k = FRESH;
        }
    });
    w.finish(UMBRIEL.version)
}

fn titania(o: &Order) -> Map {
    let mut w = Work::new(o, TITANIA.version, 42.0, 14.0);
    w.craters(0.8 * o.age, (9.0, 0.2), 0.0, 0.0, None);
    // Messina: a third of the way round, with branches off it
    let main = Line::any(&mut w.rng, 2.2);
    w.canyon(&main, 62.0, 78.0, OWN, OWN);
    for k in 0..4 {
        let from = main.point(0.2 + 0.2 * k as f64);
        let turn = if k % 2 == 0 { main.side } else { -main.side };
        let toward = (turn + main.way * w.rng.range(-0.5, 0.5)).normalize();
        let (len, half, deep) = (w.rng.range(0.35, 0.8), w.rng.range(18.0, 34.0), w.rng.range(30.0, 50.0));
        w.canyon(&Line::new(from, toward, len), half, deep, OWN, OWN);
    }
    w.craters(0.08 * o.age, (10.0, 0.1), 0.25, 28.0, Some(FRESH));
    w.finish(TITANIA.version)
}

fn oberon(o: &Order) -> Map {
    let mut w = Work::new(o, OBERON.version, 38.0, 13.0);
    let r = w.r;
    let craters = w.craters(o.age, (8.0, 0.18), 0.02, 30.0, Some(FRESH));
    // the dark floors: something black welled up in the middle of one wide crater in three
    let ragged = luna::noise(o.seed, 0x2c9, 1.0 / 26.0, 3);
    for &(c, d, t) in craters.iter().filter(|c| c.1 >= 46.0) {
        if t > 0.35 && w.rng.f() < 0.45 {
            w.near(c, 0.42 * d / r, |p, a, _, k| {
                if a * r / (0.5 * d) + 0.3 * at(&ragged, p * r) < 0.62 {
                    *k = OWN;
                }
            });
        }
    }
    // the mountain: a cone 120 m up out of the plain
    let c = w.rng.dir();
    let foot = 115.0;
    w.near(c, 1.6 * foot / r, |p, a, h, k| {
        let x = a * r / foot * (1.0 + 0.35 * at(&ragged, p * r));
        let up = (1.0 - x).max(0.0);
        *h += (120.0 * up * (0.55 + 0.45 * up)) as f32;
        if up > 0.72 {
            *k = FRESH;
        }
    });
    w.finish(OBERON.version)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shares(m: &Map, c: &Crust) -> Vec<f64> {
        (0..c.kinds.len()).map(|k| m.biome.iter().filter(|&&b| b == first(c.version) + k as u8).count() as f64 / m.biome.len() as f64).collect()
    }
    fn made(c: &Crust, seed: i32) -> Map {
        (c.bake)(&Order { stages: &[Stage::Crust, Stage::Impacts, Stage::Ice], seed, n: 960, age: 1.0, high: 0.0, version: c.version })
    }

    /// Each moon has what makes it that moon, on two seeds: every kind on it, Ariel's and Titania's canyons deep and
    /// flat-floored, Umbriel dark but for its ring, Oberon's mountain over everything else.
    #[test]
    fn each_moon_has_its_look() {
        for seed in [1, 2] {
            for c in [&ARIEL, &UMBRIEL, &TITANIA, &OBERON] {
                let m = made(c, seed);
                let s = shares(&m, c);
                eprintln!("{} seed {seed}: {s:.3?}", c.name);
                assert!(s.iter().all(|&s| s > 0.0002) && s[0] > 0.5, "{}: {s:?}", c.name);
                let mean = |k: u8| {
                    let of: Vec<f64> = m.h.iter().zip(&m.biome).filter(|h| *h.1 == first(c.version) + k).map(|h| *h.0 as f64).collect();
                    of.iter().sum::<f64>() / of.len() as f64
                };
                match c.name {
                    "ariel" => assert!(mean(GROUND) - mean(OWN) > 18.0, "canyons {} under {}", mean(OWN), mean(GROUND)),
                    "titania" => assert!(mean(GROUND) - mean(OWN) > 25.0, "canyons {} under {}", mean(OWN), mean(GROUND)),
                    "umbriel" => assert!(s[2] < 0.02, "one ring: {s:?}"),
                    _ => {
                        let top = m.h.iter().fold(f32::MIN, |a, &b| a.max(b)) as f64;
                        assert!(top > mean(GROUND) + 85.0, "the mountain's top {top}, the plain {}", mean(GROUND));
                    }
                }
            }
        }
    }
}
