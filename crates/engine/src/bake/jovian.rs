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

/// `count` things of a moon `base` columns wide, on one of `n`: as many to the square metre (at least one).
pub(super) fn by_area(count: usize, n: i32, base: i32) -> usize {
    ((count as f64 * (n as f64 / base as f64).powi_same(2)).round() as usize).max(1)
}
/// The same of things as long as the moon is round, which cover it as before when there are as many more as it is wider.
pub(super) fn by_width(count: usize, n: i32, base: i32) -> usize {
    ((count as f64 * n as f64 / base as f64).round() as usize).max(1)
}

/// The ground cut into patches: each point belongs to its nearest of some middles strewn over the sphere.
pub(super) struct Patches {
    pub c: Vec<DVec3>,
    /// The middles that can be nearest or next to it in each cell of a coarse grid (`index`); empty: all are asked.
    near: Vec<Vec<u16>>,
}

/// The coarse grid's cells along a face.
const COARSE: usize = 16;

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
        Patches { near: index(&c), c }
    }
    /// Middles already laid, few enough to ask them all.
    pub fn of(c: Vec<DVec3>) -> Patches {
        Patches { c, near: Vec::new() }
    }
    /// The patch unit direction `d` is in, and how far it lies inside its edge, rad.
    pub fn at(&self, d: DVec3) -> (usize, f64) {
        let (mut a, mut b) = ((0, f64::MIN), (0, f64::MIN));
        let mut ask = |k: usize| {
            let v = self.c[k].dot(d);
            if v > a.1 {
                (a, b) = ((k, v), a);
            } else if v > b.1 {
                b = (k, v);
            }
        };
        if self.near.is_empty() {
            (0..self.c.len()).for_each(&mut ask);
        } else {
            self.near[Grid::bare(COARSE, 1.0).locate(d) as usize].iter().for_each(|&k| ask(k as usize));
        }
        // the edge is the plane between the two middles
        let across = self.c[a.0] - self.c[b.0];
        (a.0, (across.dot(d) / across.length()).clamp(-1.0, 1.0).asin_same())
    }
}

/// For each cell of the coarse grid the middles that may be nearest or second to some point of it, in order: those no farther from its middle
/// than the second there and twice the cell's half diagonal.
fn index(c: &[DVec3]) -> Vec<Vec<u16>> {
    let g = Grid::new(COARSE, 1.0);
    // (a cell's corner lies at most this far from its middle: a face's middle cells are the widest)
    let half = 2f64.sqrt() * 1.05 / COARSE as f64;
    (0..6 * COARSE * COARSE)
        .into_par_iter()
        .map(|k| {
            let d = g.d(k as u32);
            let away: Vec<f64> = c.iter().map(|o| (*o - d).length()).collect();
            let mut by = away.clone();
            by.sort_by(f64::total_cmp);
            let reach = by[1.min(by.len() - 1)] + 2.0 * half;
            (0..c.len()).filter(|&o| away[o] <= reach).map(|o| o as u16).collect()
        })
        .collect()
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
    fn moons() -> (World, [usize; 4]) {
        moons_of(crate::bodies::BODIES[0].n)
    }
    /// The same in a world whose Terra has `first` columns.
    fn moons_of(first: i32) -> (World, [usize; 4]) {
        let rows = crate::bodies::of(GENERATION);
        let at = ["Io", "Europa", "Ganymede", "Callisto"].map(|n| rows.iter().position(|r| r.name == n).unwrap());
        // (the others without their maps, at their size: it sets the distances, the pull and the fields)
        let list = rows.iter().enumerate().map(|(i, r)| { let n = crate::bodies::columns(i, first); (n, r.bake.as_ref().filter(|_| at.contains(&i)).map(|b| b.get(1, n))) }).collect();
        (World::of(rows, list, 1, 0.0, GENERATION), at)
    }

    /// Each moon in the world has what it is flown to for, and its giant over it as the real ones have: Io lakes of lava and the hardest belts,
    /// Europa a sea under thin ice with chimneys on its floor, Ganymede heavy ice and a field of its own, Callisto iridium in her ringed basins
    /// and hardly a belt left.
    #[test]
    fn jupiters_moons_hold_what_they_are_flown_to_for() {
        let (w, at) = moons();
        for (moon, engine) in ["Io", "Europa", "Ganymede", "Callisto"].into_iter().flat_map(|m| [(m, "fusion"), (m, "antimatter")]) {
            assert!(crate::ship::crossing(engine, "Terra", moon, "Terra", false).is_some(), "no ship on {engine} engines reaches {moon} (data/ships.toml)");
        }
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
        let lakes = io.map().unwrap().volcanoes.iter().map(|v| {
            let (c, m) = (v.cell as usize, io.map().unwrap().m as usize);
            let at = |x: usize| (x as f64 + 0.5) * io.n as f64 / m as f64;
            let (i, j) = io.unwarp_col(at(c % m), at(c / m % m));
            !io.lava_col((c / m / m) as u8, i as i32, j as i32).is_empty()
        }).collect::<Vec<_>>();
        let (n, held) = (lakes.len(), lakes.iter().filter(|l| **l).count());
        eprintln!("Io: {held} lakes of {n}");
        // (a pit whose rim dips to its floor holds none, `Body::craters_of`' shortcut: 1 of 15 here, 8 of 58 under the 8 km Terra)
        assert!(lakes[0] && 5 * held >= 4 * n, "the greatest pit has its lake, and four in five of them all: {held} of {n}");
        assert_eq!(crate::vents::of(io.map().unwrap(), io.gen).len(), io.map().unwrap().volcanoes.len(), "and each of them erupts");
        // Europa's sea: under the thin ice, full of water that is no ice though the ground is at -160 C, warm on its floor
        let eu = &w.bodies[at[1]];
        // (the dry cracks of her shell are caves too, with tests of their own)
        let seas: Vec<_> = eu.broken_ice().iter().map(|d| eu.locate(*d)).map(|(f, i, j)| (f as u8, i as i32, j as i32)).collect();
        assert!(seas.len() >= 12, "{} places on thin ice", seas.len());
        let mut roofs = Vec::new();
        for &(f, i, j) in &seas {
            let run = eu.ground_water_col(f, i, j);
            assert!(!run.is_empty() && run.iter().any(|r| r.2 > 0), "a dry place: {f} {i} {j} {run:?}");
            roofs.push(eu.col_height(f, i, j) - eu.layer_r(run[0].1 as f64 / crate::liquid::U as f64));
            let t = eu.heat(f, i, j, run[0].0 as f64 / crate::liquid::U as f64 + 1.0).unwrap();
            assert!((0.0..8.0).contains(&t), "its water at {t} C");
        }
        // most of the chimneys' lumps show in its floor, and most of their ore is still rock, not water
        let (mut shown, mut left, mut all) = (0, 0, 0);
        for o in &eu.ores {
            let reach = o.a.max(o.b).ceil() as i32 + 1;
            let (ci, cj) = (o.at.x as i32, o.at.y as i32);
            let mut shows = false;
            for (i, j) in (-reach..=reach).flat_map(|a| (-reach..=reach).map(move |c| (ci + a, cj + c))) {
                let ground = eu.col_height(o.face, i, j);
                let Some((lo, hi)) = o.span(eu, i, j, ground) else { continue };
                let hollow = eu.col_caves(o.face, i, j);
                let rock = (lo..hi).filter(|z| !hollow.iter().any(|s| (s.0..s.1).contains(z))).count();
                (left, all) = (left + rock, all + (hi - lo) as usize);
                shows |= rock > 0 && hollow.iter().any(|s| s.0 > lo && s.0 <= hi);
            }
            shown += shows as usize;
        }
        eprintln!("Europa: {shown} of {} lumps show in the sea's floor, {left} of {all} blocks are there", eu.ores.len());
        assert!(2 * shown >= eu.ores.len() && 2 * left >= all, "{shown} of {} lumps show, {left} of {all} blocks", eu.ores.len());
        roofs.sort_by(f64::total_cmp);
        let cold = eu.heat(seas[0].0, seas[0].1, seas[0].2, eu.layer_of(eu.col_height(seas[0].0, seas[0].1, seas[0].2) - 1.0)).unwrap();
        eprintln!("Europa: the ice over its sea {:.1} / {:.1} / {:.1} m, the ground {cold:.0} C", roofs[0], roofs[roofs.len() / 2], roofs[roofs.len() - 1]);
        assert!(roofs[0] > 5.0 && roofs[roofs.len() / 2] < 25.0 && cold < -80.0, "{roofs:?} {cold}");
    }

    /// Where to stand for a picture (`run=stand at=`): the direction of the first few patches of every kind of ground, by the map.
    #[test]
    #[ignore]
    fn where_to_stand() {
        let (w, at) = moons_of(crate::bodies::NEW_TERRA);
        for i in at {
            let (b, m) = (&w.bodies[i], w.bodies[i].map().unwrap());
            let dir = |c: usize| { let at = |x: usize| (x as f64 + 0.5) * b.n as f64 / m.m as f64; let (x, y) = b.unwarp_col(at(c % m.m as usize), at(c / m.m as usize % m.m as usize)); b.dir(c / (m.m * m.m) as usize, x, y) };
            for v in m.volcanoes.iter().take(3) {
                eprintln!("{} pit {:.3} lake {:?}", b.name, dir(v.cell as usize), (v.radius, v.summit, v.crater, v.depth));
            }
            let mut kinds: Vec<u8> = m.biome.clone();
            kinds.sort_unstable();
            kinds.dedup();
            for k in kinds {
                // (the middle of the widest patch: a cell whose neighbourhood is all of the kind)
                let side = m.m as usize;
                let all = |c: usize, r: usize| { let (x, y) = (c % side, c / side % side); x >= r && y >= r && x + r < side && y + r < side && (0..9).all(|n| m.biome[c + (n % 3) * r - r + (n / 3) * r * side - r * side] == k) };
                let spots: Vec<_> = [12, 8, 4, 2, 0].iter().filter_map(|&r| (0..m.biome.len()).step_by(7).find(|&c| all(c, r)).map(|c| (r, format!("{:.3}", dir(c))))).take(1).collect();
                eprintln!("{} {}: {spots:?}", b.name, crate::biomes::ROWS.biomes[k as usize].name);
            }
        }
    }

    /// The patches' coarse index answers as asking every middle does.
    #[test]
    fn the_coarse_index_finds_the_nearest_patches() {
        let mut rng = crate::bake::land::Rng::new(5);
        let quick = super::Patches::new(300, &mut rng);
        let slow = super::Patches::of(quick.c.clone());
        for _ in 0..20_000 {
            let d = rng.dir();
            assert_eq!(quick.at(d), slow.at(d));
        }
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
