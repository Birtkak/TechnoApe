//! What the bakes of the giant's three inner moons share (`super::io`, `super::europa`, `super::ganymede`): the ground
//! under way, lines drawn over it, patches of it, and how a bake ends. Each moon's own file says what it makes and why.
use crate::same::Same;
use super::grid::Grid;
use super::land::Rng;
use super::luna::{self, Crater, Land};
use super::mars::{at, east, northward};
use super::volcano::Volcano;
use super::Map;
use fastnoise_lite::FastNoiseLite;
use glam::DVec3;
use rayon::prelude::*;
use std::f64::consts::{PI, TAU};
use std::time::Instant;

/// Columns per cell: 4 m cells, as Luna's sisters'.
pub(super) const CELL: i32 = 4;

/// A feature of a map, for its report and tests: its kind of ground, its middle, and its radius or its length, m.
#[derive(Clone, Copy, Debug)]
pub struct Feature {
    pub kind: u8,
    pub c: DVec3,
    pub size: f64,
}

/// What a bake measured, for its report and tests.
#[derive(Default)]
pub struct Stats {
    pub features: Vec<Feature>,
    pub craters: usize,
    /// Every kind's area, m^2, in its table's order.
    pub area: Vec<f64>,
    pub seconds: f64,
}

impl Stats {
    /// The features on ground of kind `k`.
    pub fn of(&self, k: u8) -> impl Iterator<Item = &Feature> {
        self.features.iter().filter(move |f| f.kind == k)
    }
    /// One JSON line of the numbers (`technoape-server bakemap`).
    pub fn json(&self, map: &Map, kinds: &[(&str, [u8; 3])]) -> String {
        let all: f64 = self.area.iter().sum();
        let shares: Vec<String> = kinds.iter().zip(&self.area).map(|((n, _), a)| format!("\"{n}\": {:.4}", a / all)).collect();
        let (lo, hi) = map.h.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
        format!(
            "{{\"seed\": {}, \"n\": {}, \"seconds\": {:.2}, \"hash\": \"{:016x}\", \"kinds_share\": {{{}}}, \"craters\": {}, \"features\": {}, \"min_h\": {lo:.1}, \"max_h\": {hi:.1}}}",
            map.seed, map.n, self.seconds, map.hash, shares.join(", "), self.craters, self.features.len()
        )
    }
}

/// A moon's ground under way.
pub(super) struct Work {
    pub seed: i32,
    pub n: i32,
    pub r: f64,
    pub rng: Rng,
    pub land: Land,
    pub stats: Stats,
    t0: Instant,
}

impl Work {
    /// The ground each cell starts as: `ground` of its point (a direction times the radius, m), its height and kind.
    pub fn new(seed: i32, n: i32, salt: u64, ground: impl Fn(DVec3) -> (f64, u8) + Sync) -> Work {
        let t0 = Instant::now();
        let m = (n / CELL).max(4) as usize;
        let r = n as f64 / (2.0 * PI / 3.0).sqrt();
        let g = Grid::new(m, r);
        let cells: Vec<(f32, u8)> = (0..g.n() as u32).into_par_iter().map(|c| ground(g.d(c) * r)).map(|(h, k)| (h as f32, k)).collect();
        let land = Land { h: cells.iter().map(|c| c.0).collect(), kind: cells.iter().map(|c| c.1).collect(), g, r };
        Work { seed, n, r, rng: Rng::new(seed as u32 as u64 ^ salt), land, stats: Stats::default(), t0 }
    }
    /// Changes every cell within `reach` m of `c`: `f` of its point (m), its distance (m), its height and its kind.
    pub fn dab(&mut self, c: DVec3, reach: f64, mut f: impl FnMut(DVec3, f64, &mut f32, &mut u8)) {
        let (mut h, mut kind) = (std::mem::take(&mut self.land.h), std::mem::take(&mut self.land.kind));
        let (g, r) = (&self.land.g, self.r);
        self.land.cap(c, reach, |cell, dist| f(g.d(cell as u32) * r, dist, &mut h[cell], &mut kind[cell]));
        (self.land.h, self.land.kind) = (h, kind);
    }
    /// Changes the ground along `path` (directions a cell or so apart), to `half` m to each side: `f` of the cell's point,
    /// how far off the line it is (-1 to 1, left under 0), how far along (0 to 1), its height and its kind. Each cell
    /// once, by its nearest point of the line.
    pub fn draw(&mut self, path: &[DVec3], half: f64, mut f: impl FnMut(DVec3, f64, f64, &mut f32, &mut u8)) {
        let r = self.r;
        let mut near: std::collections::BTreeMap<usize, (f64, f64, f64)> = Default::default();
        for (k, &p) in path.iter().enumerate() {
            let (a, b) = (path[k.saturating_sub(1)], path[(k + 1).min(path.len() - 1)]);
            let left = p.cross((b - a).normalize_or(east(p)));
            let g = &self.land.g;
            self.land.cap(p, half * 1.05, |cell, dist| {
                let side = (g.d(cell as u32) - p).dot(left) * r;
                let e = near.entry(cell).or_insert((f64::MAX, 0.0, 0.0));
                if dist < e.0 {
                    *e = (dist, side, k as f64 / (path.len() - 1).max(1) as f64);
                }
            });
        }
        for (cell, (dist, side, s)) in near {
            if dist < half {
                f(self.land.g.d(cell as u32) * r, dist / half * side.signum(), s, &mut self.land.h[cell], &mut self.land.kind[cell]);
            }
        }
    }
    /// The height at direction `d`, m.
    pub fn height(&self, d: DVec3) -> f64 {
        self.land.h[self.land.g.locate(d) as usize] as f64
    }
    pub fn kind(&self, d: DVec3) -> u8 {
        self.land.kind[self.land.g.locate(d) as usize]
    }
    pub fn mark(&mut self, kind: u8, c: DVec3, size: f64) {
        self.stats.features.push(Feature { kind, c, size });
    }
    /// Craters by Luna's power law, `share` of what her highlands have collected, from `least` m to `most` of the radius,
    /// oldest first; `after` each one is told (its middle, its width, when it fell: 0 the oldest, 1 now).
    pub fn craters(&mut self, share: f64, least: f64, most: f64, mut after: impl FnMut(&mut Work, DVec3, f64, f64)) {
        let r = self.r;
        let count = (luna::K * share * 4.0 * PI * r * r / (least * least)) as usize;
        let mut all: Vec<Crater> = Vec::new();
        for _ in 0..count {
            let d = least / self.rng.f().max(1e-12).sqrt();
            let (c, t) = (self.rng.dir(), self.rng.f());
            if d <= most * r {
                all.push(Crater::new(c, d, t, false, false));
            }
        }
        all.sort_by(|a, b| a.t.total_cmp(&b.t));
        self.stats.craters += all.len();
        for cr in &mut all {
            self.land.stamp(cr, &[], false);
            after(self, cr.c, cr.d, cr.t);
        }
    }
    /// The bake's end: its heights held to the world's columns, its kinds counted (`kinds` of them from `first`), its map.
    pub fn finish(mut self, version: u32, first: u8, kinds: usize, volcanoes: Vec<Volcano>) -> (Map, Stats) {
        self.land.h.iter_mut().for_each(|h| *h = h.clamp(-55.0, 370.0));
        self.stats.area = vec![0.0; kinds];
        for c in 0..self.land.g.n() {
            self.stats.area[(self.land.kind[c] - first) as usize] += self.land.g.area(c as u32) as f64;
        }
        let spawn = luna::spawn(&self.land, CELL);
        let mut map = Map { version, seed: self.seed, n: self.n, m: self.land.g.m as u32, h: self.land.h, biome: self.land.kind, spawn, volcanoes, ..Map::empty() };
        map.finish(&map.to_bytes());
        self.stats.seconds = self.t0.elapsed().as_secs_f64();
        eprintln!("[bake] a giant's moon (map {version}) of seed {} planet {}: {:.1} s", self.seed, self.n, self.stats.seconds);
        (map, self.stats)
    }
}

pub(super) fn smooth(a: f64, b: f64, x: f64) -> f64 {
    super::mars::smooth(a, b, x)
}
pub(super) fn noise(n: &FastNoiseLite, p: DVec3) -> f64 {
    at(n, p) as f64
}
/// The unit way from `c` at `angle` from its east.
pub(super) fn way(c: DVec3, angle: f64) -> DVec3 {
    east(c) * angle.cos_same() + northward(c) * angle.sin_same()
}
/// The heading `head` at `d`, turned `by` radians and laid level again.
pub(super) fn bend(d: DVec3, head: DVec3, by: f64) -> DVec3 {
    let h = (head - d * head.dot(d)).normalize();
    h * by.cos_same() + d.cross(h) * by.sin_same()
}
/// A line over the sphere from `c` along `head`, `len` m in steps of `step` m on radius `r`; `turn` gives each step's turn,
/// rad, from the metres gone.
pub(super) fn line(c: DVec3, head: DVec3, len: f64, step: f64, r: f64, mut turn: impl FnMut(f64) -> f64) -> Vec<DVec3> {
    let (mut d, mut head, mut out) = (c, head, vec![c]);
    for k in 0..(len / step) as usize {
        head = bend(d, head, turn(k as f64 * step));
        d = (d + head * (step / r)).normalize();
        out.push(d);
    }
    out
}

/// Places tried for what must keep clear of what lies there already, at most: on a real moon a few hundred do.
pub(super) const TRIES: usize = 20_000;

/// The ground cut into patches: each point belongs to its nearest of some middles strewn over the sphere.
pub(super) struct Patches {
    pub c: Vec<DVec3>,
}

impl Patches {
    /// `count` middles, none much nearer another than its share of the sphere.
    pub fn new(count: usize, rng: &mut Rng) -> Patches {
        let gap = (4.0 * PI / count as f64).sqrt() * 0.72;
        let mut c: Vec<DVec3> = Vec::new();
        let mut near = gap.cos_same();
        while c.len() < count {
            let d = rng.dir();
            if c.iter().all(|o| o.dot(d) < near) {
                c.push(d);
            } else {
                // (a little nearer each miss, so there is always room)
                near = (near + 1e-5).min(1.0);
            }
        }
        Patches { c }
    }
    /// The patch unit direction `d` is in, and how far it lies inside its edge, rad.
    pub fn at(&self, d: DVec3) -> (usize, f64) {
        let (mut a, mut b) = ((0, f64::MIN), (0, f64::MIN));
        for (k, c) in self.c.iter().enumerate() {
            let v = c.dot(d);
            if v > a.1 {
                (a, b) = ((k, v), a);
            } else if v > b.1 {
                b = (k, v);
            }
        }
        // the edge is the plane between the two middles
        let across = self.c[a.0] - self.c[b.0];
        (a.0, (across.dot(d) / across.length()).clamp(-1.0, 1.0).asin_same())
    }
}

/// `count` even directions round a circle, starting anywhere, each a little off its place.
pub(super) fn round(count: usize, rng: &mut Rng) -> Vec<f64> {
    let start = rng.range(0.0, TAU);
    (0..count).map(|k| start + (k as f64 + rng.range(-0.3, 0.3)) / count as f64 * TAU).collect()
}

#[cfg(test)]
mod tests {
    use crate::world::{World, GENERATION};
    use glam::DVec3;

    /// The newest world with the maps of Jupiter's four great moons, each at its row's size, and where they stand in its bodies.
    pub(crate) fn moons() -> (World, [usize; 4]) {
        let rows = crate::bodies::of(GENERATION);
        let at = ["Io", "Europa", "Ganymede", "Callisto"].map(|n| rows.iter().position(|r| r.name == n).unwrap());
        // (the others without their maps, at their size: it sets the distances, the pull and the fields)
        let list = rows.iter().enumerate().map(|(i, r)| if at.contains(&i) { (r.n, r.bake.as_ref().map(|b| b.get(1, r.n))) } else { (r.n, None) }).collect();
        (World::of(rows, list, 1, 0.0, GENERATION), at)
    }

    /// Each moon in the world has what it is flown to for, and its giant over it as the real ones have: Io lakes of lava and the hardest belts,
    /// Europa a sea under thin ice with chimneys on its floor, Ganymede heavy ice and a field of its own, Callisto iridium in her ringed basins
    /// and hardly a belt left.
    #[test]
    fn jupiters_moons_hold_what_they_are_flown_to_for() {
        let (w, at) = moons();
        let kind = |o: &crate::ore::OreBody| crate::ore::MINERALS.kinds[o.kind as usize].gives.as_str();
        let (mut belts, mut flux) = (Vec::new(), Vec::new());
        for (&i, gives) in at.iter().zip([None, Some("europium"), Some("deuterium"), Some("iridium")]) {
            let b = &w.bodies[i];
            let up = b.centre + DVec3::Z * (b.radius + 2.0);
            belts.push(crate::radiation::belts(&w, up) * crate::sky::DAY);
            flux.push(crate::radiation::flux(&w, up));
            eprintln!("{}: {} columns, field {:.2}, pull {:.3}, belts {:.0} mSv a day, flux {:.3}, {} ores, {} caves of {:?}, {} volcanoes", b.name, b.n, w.field(i), b.interior.surface_g, belts.last().unwrap(), flux.last().unwrap(), b.ores.len(), b.caves.len(), b.caves.iter().map(|c| crate::caves::CAVES.kinds.get(c.kind as usize).map_or("the bake's own tube", |k| k.name.as_str())).collect::<std::collections::BTreeSet<_>>(), b.map().unwrap().volcanoes.len());
            assert!(b.ores.iter().all(|o| Some(kind(o)) == gives) && gives.is_some() == (b.ores.len() >= 5), "{}: {} ores", b.name, b.ores.len());
        }
        assert!((6000.0..10000.0).contains(&belts[0]) && (0.1..0.3).contains(&(belts[1] / belts[0])) && belts[2] < 0.03 * belts[0] && belts[3] < 10.0, "{belts:?}");
        assert!((0.85..=1.0).contains(&flux[0]) && (0.2..0.4).contains(&flux[1]) && (0.05..0.15).contains(&flux[2]) && flux[3] < 0.05, "{flux:?}");
        assert!(w.field(at[2]) > 0.05 && w.field(at[0]) + w.field(at[1]) + w.field(at[3]) < 0.02, "Ganymede's own field alone");
        // Io's lakes: lava stands in the live pits, and hot rock lies nowhere else near the ground
        let io = &w.bodies[at[0]];
        let lakes = io.map().unwrap().volcanoes.iter().filter(|v| {
            let (c, m) = (v.cell as usize, io.map().unwrap().m as usize);
            let at = |x: usize| (x as f64 + 0.5) * io.n as f64 / m as f64;
            let (i, j) = io.unwarp_col(at(c % m), at(c / m % m));
            !io.lava_col((c / m / m) as u8, i as i32, j as i32).is_empty()
        }).count();
        eprintln!("Io: {lakes} lakes");
        assert!(lakes >= 4, "{lakes} lakes");
        // Europa's halls: under thin ice, full of water that is no ice though the ground is at -160 C, warm on their floors
        let eu = &w.bodies[at[1]];
        assert!(eu.caves.len() >= 40, "{} halls", eu.caves.len());
        let mut roofs = Vec::new();
        for c in &eu.caves {
            let (f, i, j) = (c.face, c.at.x as i32, c.at.y as i32);
            let run = eu.ground_water_col(f, i, j);
            assert!(!run.is_empty() && run.iter().any(|r| r.2 > 0), "a dry hall: {c:?} {run:?}");
            let top = c.at.z + c.h;
            roofs.push(eu.ground_r(f as usize, c.at.x, c.at.y) - eu.layer_r(top));
            let t = eu.heat(f, i, j, c.at.z).unwrap();
            assert!((0.0..8.0).contains(&t), "its water at {t} C");
        }
        roofs.sort_by(f64::total_cmp);
        let cold = eu.heat(eu.caves[0].face, eu.caves[0].at.x as i32, eu.caves[0].at.y as i32, eu.layer_of(eu.ground_r(eu.caves[0].face as usize, eu.caves[0].at.x, eu.caves[0].at.y) - 1.0)).unwrap();
        eprintln!("Europa: the ice over its halls {:.1} / {:.1} / {:.1} m, the ground {cold:.0} C", roofs[0], roofs[roofs.len() / 2], roofs[roofs.len() - 1]);
        assert!(roofs[0] > 5.0 && roofs[roofs.len() / 2] < 25.0 && cold < -80.0, "{roofs:?} {cold}");
    }

    /// Callisto's ice holds ore in the newest worlds alone, and none of the other moons her bake makes has it: older worlds keep their ground.
    #[test]
    fn callistos_older_worlds_and_her_like_stay_ice_alone() {
        use crate::world::{PLANETS, SAME_MATHS};
        for (gen, name, has) in [(PLANETS, "Callisto", true), (SAME_MATHS, "Callisto", false), (PLANETS, "Rhea", false)] {
            let rows = crate::bodies::of(gen);
            let me = rows.iter().position(|r| r.name == name).unwrap();
            let map = rows[me].bake.as_ref().unwrap().get(1, 256);
            let list = rows.iter().enumerate().map(|(i, _)| if i == me { (256, Some(map.clone())) } else { ([1536, 416, 64][i.min(2)], None) }).collect();
            let b = World::of(rows, list, 1, 0.0, gen).bodies[me].clone();
            assert_eq!((b.rock_field(), b.col_rock(0, 100, 100).province != crate::rock::Rock::NONE.province, !b.ores.is_empty()), (has, has, has), "{name} of {gen}");
        }
    }
}
