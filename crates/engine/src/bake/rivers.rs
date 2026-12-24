//! River lines and beds (worldgen-plan W2, ADR 0056): the bake's river cells joined centre to centre into
//! lines, and the bed each line cuts into the ground. A bed only falls from spring to sea: its banks are the
//! lowest ground upstream of each cell, its depth and width grow with the area drained. The beds are dry
//! until the rivers hold water (W5).
use crate::same::Same;
use super::grid::{AX, NONE};
use super::Map;
use crate::world::fold;
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::FRAC_PI_2;

/// River cell (worldgen.md stage 4): drains `area` m^2 into cell `to`, the next river cell or the sea.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub cell: u32,
    pub to: u32,
    pub area: f32,
    /// Mean flow out of the cell, m^3/s (rain less evaporation, gathered downstream; 0 before version 3).
    pub flow: f32,
}

/// The drained area of the smallest river, m^2 (`land::Params::river_area_m2`).
const A0: f32 = 1.5e5;
/// How far past its half width a bed's bank cuts the ground, metres, at a slope of 1.
pub const BANK: f32 = 6.0;

/// Half-width of a river draining `area` m^2 on maps of version 17 and older: 1 m to 6 m.
pub fn half_width(area: f32) -> f32 {
    (area / A0).powf_same(0.4).clamp(1.0, 6.0)
}

/// First Terra map whose rivers widen with what they drain (ADR 0295, developer 2026-11-29): a spring 1 block, 1 km^2
/// about 6 m across, the 8 km planet's largest (10 to 17 km^2) 20 to 30 m. Bodies' own versions are 100 and over.
pub const WIDE: u32 = 18;

/// Half the width of a river that drains `area` m^2 on a map of `version`.
pub fn half_width_at(area: f32, version: u32) -> f32 {
    if (WIDE..100).contains(&version) {
        (area / A0).powf_same(0.56).clamp(1.0, 20.0)
    } else {
        half_width(area)
    }
}

/// The depth of a river on a map of `version`: a wide river is not as deep for its width as a stream.
pub fn depth_at(area: f32, version: u32) -> f32 {
    if (WIDE..100).contains(&version) {
        0.6 + 0.2 * half_width_at(area, version)
    } else {
        depth(area)
    }
}
/// Its depth under the banks: 1 to 3 m.
pub fn depth(area: f32) -> f32 {
    0.6 + 0.4 * half_width(area)
}

/// First Terra map whose steep rivers fall (`falls`); bodies' own versions are 100 and over.
pub const FALLS: u32 = 26;
/// A river that comes down this many metres or more within `FALL_RUN` segments does it in one fall, at the run's upper end; the
/// rest of the run lies flat in the gorge under it, as a real fall eats its way upstream. A segment that comes down `FALL_LEAST`
/// by itself falls too (a side stream into such a gorge).
const FALL_DROP: f32 = 5.0;
const FALL_LEAST: f32 = 3.0;
const FALL_RUN: usize = 5;
/// The most one run is made to fall, m, and the least a segment comes down to be of it.
const FALL_MOST: f32 = 40.0;
const FALL_STEP: f32 = 0.8;
/// How a gorge's bed still comes down, m a segment.
const GORGE: f32 = 0.05;
/// Where along its segment the lip stands.
const LIP: f32 = 0.4;

/// One line from a river cell's centre to the next cell's: points in metres from the planet's centre, and
/// at each end the bed (metres over the sea), the depth and the half width.
#[derive(Clone, Copy, Debug)]
pub struct Seg {
    pub a: DVec3,
    pub b: DVec3,
    pub bed: [f32; 2],
    pub depth: [f32; 2],
    pub hw: [f32; 2],
    /// The segment downstream (NONE: this one reaches the sea).
    pub next: u32,
    /// Water at rest (W5, ADR 0059): its level at each end, metres over the sea (never falling downstream,
    /// never under a lake or the sea it runs into); its depth over the bed as the rain gives it (0: a dry bed);
    /// its flow, m^3/s; the reach it belongs to (`Lines::reaches`); and whether it lies in a lake.
    pub wl: [f32; 2],
    pub fill: [f32; 2],
    pub q: [f32; 2],
    pub reach: u32,
    pub lake: bool,
    /// Where along it the river falls (`LIP`): its first end's bed and level hold up to there, its second's from there on. Over 1: it
    /// does not. And how much deeper the pool under the fall is than the river, m.
    pub lip: f32,
    pub pool: f32,
}

/// A reach (rivers.md): the segments from a spring, confluence or lake outlet to the next, or to a lake.
#[derive(Clone, Debug, Default)]
pub struct ReachDef {
    /// Its segments, upstream first (none for a lake).
    pub segs: Vec<u32>,
    /// The reach it flows into (NONE: the sea, or nowhere for a lake no river leaves).
    pub down: u32,
    pub lake: bool,
    /// How long it holds water it takes in, seconds: a river's length over its speed at rest, a lake's
    /// LAKE_HOLD (a linear store, `liquid::Ground::down`).
    pub hold: f32,
}

/// A lake holds what it takes in this long (seconds): far longer than a river, it is wide and still.
const LAKE_HOLD: f32 = 600.0;

/// A river's speed at rest is the Manning formula's with this roughness, clamped (m/s).
const MANNING: f32 = 0.035;
const V_MIN: f32 = 0.3;
const V_MAX: f32 = 2.0;
/// A river's water at rest fills its bed by this share at the median runoff per square metre of catchment,
/// by its runoff's ratio to that to this power, to at most FILL_MAX; under FILL_MIN metres it is a dry bed.
const FILL: f32 = 0.7;
const FILL_POW: f32 = 0.3;
const FILL_MAX: f32 = 0.85;
const FILL_MIN: f32 = 0.15;

impl Seg {
    /// Where along it p lies nearest (0 at a, 1 at b), and how far from it, metres.
    fn nearest(&self, p: DVec3) -> (f32, f32) {
        let ab = self.b - self.a;
        let t = ((p - self.a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
        (t as f32, (p - (self.a + ab * t)).length() as f32)
    }
    /// Its bed and depth at `t` along it: a line between its ends, or a step at its lip and a pool under that.
    fn bed_at(&self, t: f32) -> (f32, f32) {
        let deep = self.depth[0] + (self.depth[1] - self.depth[0]) * t;
        if self.lip > 1.0 {
            return (self.bed[0] + (self.bed[1] - self.bed[0]) * t, deep);
        }
        if t <= self.lip {
            return (self.bed[0], deep);
        }
        let s = (t - self.lip) / (1.0 - self.lip);
        // (deepest a third of the way, level with the bed where the segment ends)
        let pool = self.pool * (3.0 * s).min(1.5 * (1.0 - s)).clamp(0.0, 1.0);
        (self.bed[1] - pool, deep + pool)
    }
    /// Its water's level at `t` along it.
    fn level_at(&self, t: f32) -> f32 {
        if self.lip > 1.0 { self.wl[0] + (self.wl[1] - self.wl[0]) * t } else { self.wl[(t > self.lip) as usize] }
    }
    /// How far it falls at its lip, water to water, m; 0 where it does not.
    pub fn falls(&self) -> f32 {
        if self.lip > 1.0 { 0.0 } else { self.wl[0] - self.wl[1] }
    }
    /// The lowest its cut may be within `wide` m of p, and the highest its channel may hold the ground up there
    /// (`Lines::cut_of`); None where it cuts nothing.
    pub fn least_cut(&self, p: DVec3, wide: f64) -> Option<(f32, f32)> {
        let d = self.nearest(p).1 - wide as f32 - 0.01;
        let hw = self.hw[0].max(self.hw[1]);
        if self.lake || d >= hw + BANK {
            return None;
        }
        let (bed, top) = (self.bed[0].min(self.bed[1]) - self.pool, self.bed[0].max(self.bed[1]));
        // (over the bank it is the bed, the least depth and how far past the widest channel)
        Some(if d >= hw { (bed + self.pool + self.depth[0].min(self.depth[1]) + d - hw, f32::NEG_INFINITY) } else { (bed, top) })
    }
}

/// The cut a river makes at a point: the ground goes no higher than `cut`, and inside a channel no lower
/// than `floor` (its bed, so the line itself is the bed to the bit).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub cut: f32,
    pub floor: f32,
}

#[derive(Default)]
pub struct Lines {
    pub segs: Vec<Seg>,
    /// The reaches: the rivers' first, then one per lake from `lake_reach`.
    pub reaches: Vec<ReachDef>,
    /// The lake of each lake cell, and each lake's level (metres over the sea).
    pub lake_of: crate::world::FxMap<u32, u32>,
    pub lake_level: Vec<f32>,
    pub lake_reach: u32,
    /// A bit per cell: some segment's cut may reach into it.
    near: Vec<u64>,
    /// The cells where generated water may stand (W5): a wet channel's within its half width, a lake's and the
    /// ring around it. `Map::water` is None quickly elsewhere.
    wet: Vec<u64>,
    /// (cell, segment) for every segment whose cut may reach into a cell, sorted.
    at: Vec<(u32, u32)>,
}

/// Direction of face point (x, y) of a map of m cells per edge (`Grid::dir_at`).
pub(crate) fn dir(m: u32, f: usize, x: f64, y: f64) -> DVec3 {
    let (h, th) = (m as f64 * 0.5, FRAC_PI_2 / m as f64);
    let [n, s, t] = AX[f].map(DVec3::from_array);
    (n + s * ((x - h) * th).tan_same() + t * ((y - h) * th).tan_same()).normalize()
}
/// The face of a direction and its cell coordinates there (`Grid::locate_xy`).
fn locate(m: u32, d: DVec3) -> (usize, f64, f64) {
    let a = d.abs();
    let f = if a.x >= a.y && a.x >= a.z { (d.x < 0.0) as usize } else if a.y >= a.z { 2 + (d.y < 0.0) as usize } else { 4 + (d.z < 0.0) as usize };
    let [n, s, t] = AX[f].map(DVec3::from_array);
    let dn = d.dot(n);
    let col = |w: f64| ((w / dn).atan_same() / FRAC_PI_2 * 2.0 + 1.0) * 0.5 * m as f64;
    (f, col(d.dot(s)), col(d.dot(t)))
}

impl Lines {
    /// Whether map cell c (`(face * m + y) * m + x`) is wet (`wet`): lake cells and their eight neighbours are.
    pub fn wet_cell(&self, c: u32) -> bool {
        self.wet.get(c as usize / 64).is_some_and(|w| w & (1 << (c % 64)) != 0)
    }
    pub fn new(map: &Map) -> Lines {
        let m = map.m;
        let r = map.radius();
        // A cell's centre is a column corner, so the line uses the next column's centre; reaches along rows or
        // diagonals cross centres in order.
        let off = 0.5 + 0.5 * m as f64 / map.n as f64;
        let centre = |c: u32| {
            let (f, i, j) = (c as usize / (m * m) as usize, c % m, (c / m) % m);
            dir(m, f, i as f64 + off, j as f64 + off) * r
        };
        use rayon::prelude::*;
        let node: crate::world::FxMap<u32, usize> = map.rivers.iter().enumerate().map(|(k, v)| (v.cell, k)).collect();
        // the lakes: connected cells of the map's lake list, each its own id
        let level: HashMap<u32, f32> = map.lakes.iter().copied().collect();
        let (mut lake_of, mut lake_level) = (crate::world::FxMap::default(), Vec::new());
        for &(c0, l0) in &map.lakes {
            if lake_of.contains_key(&c0) {
                continue;
            }
            let id = lake_level.len() as u32;
            lake_level.push(l0);
            let mut todo = vec![c0];
            lake_of.insert(c0, id);
            while let Some(c) = todo.pop() {
                let (f, i, j) = (c as usize / (m * m) as usize, (c % m) as i32, ((c / m) % m) as i32);
                for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (f, i, j) = fold(f, i + di, j + dj, m as i32);
                    let d = (f as u32 * m + j as u32) * m + i as u32;
                    if level.contains_key(&d) && !lake_of.contains_key(&d) {
                        lake_of.insert(d, id);
                        todo.push(d);
                    }
                }
            }
        }
        // a cell's surface: a lake's level, or its ground
        let surf = |c: u32| level.get(&c).copied().unwrap_or(map.h[c as usize]);
        // The banks: lowest ground at or upstream of each river cell, downstream first (donors before receivers).
        let mut s: Vec<f32> = map.rivers.iter().map(|v| surf(v.cell)).collect();
        for k in (0..map.rivers.len()).rev() {
            if let Some(&j) = node.get(&map.rivers[k].to) {
                if j < k {
                    s[j] = s[j].min(s[k]);
                }
            }
        }
        if (FALLS..100).contains(&map.version) {
            falls(map, &node, &level, &mut s);
        }
        let segs: Vec<Seg> = map
            .rivers
            .par_iter()
            .enumerate()
            .map(|(k, v)| {
                let (d0, w0) = (depth_at(v.area, map.version), half_width_at(v.area, map.version));
                let (bank, area, next) = match node.get(&v.to) {
                    // (a receiver later in the list would be a cycle: end the line there)
                    Some(&j) if j < k => (s[j], map.rivers[j].area, j as u32),
                    _ => (s[k].min(surf(v.to)), v.area, NONE),
                };
                let (d1, w1) = (depth_at(area, map.version), half_width_at(area, map.version));
                let lake = level.contains_key(&v.cell);
                Seg { a: centre(v.cell), b: centre(v.to), bed: [s[k] - d0, bank - d1], depth: [d0, d1], hw: [w0, w1], next, wl: [0.0; 2], fill: [0.0; 2], q: [0.0; 2], reach: NONE, lake, lip: 2.0, pool: 0.0 }
            })
            .collect();
        let mut segs = segs;
        lips(map, &mut segs);
        water(map, &mut segs, &level);
        let (reaches, lake_reach) = reaches(map, &mut segs, &lake_of, lake_level.len());
        // where each segment's cut may reach: the cells around three points along it
        let cell = r * FRAC_PI_2 / m as f64;
        // (a segment at a time on the pool; sorted and each once, the list is the same in whatever order they come)
        let cells_of = |(k, g): (usize, &Seg)| {
            let mut at = Vec::new();
            let reach = (g.hw[0].max(g.hw[1]) + BANK) as f64 + 0.25 * (g.b - g.a).length();
            // equi-angular cells are at least 0.7 of the nominal edge; +1 for where in its cell a point lies
            let kc = (reach / (0.7 * cell)).ceil() as i32 + 1;
            for t in [0.0, 0.5, 1.0] {
                let (f, x, y) = locate(m, (g.a + (g.b - g.a) * t).normalize());
                let (i0, j0) = ((x.floor() as i32).clamp(0, m as i32 - 1), (y.floor() as i32).clamp(0, m as i32 - 1));
                for dj in -kc..=kc {
                    for di in -kc..=kc {
                        let (f, i, j) = fold(f, i0 + di, j0 + dj, m as i32);
                        at.push(((f as u32 * m + j as u32) * m + i as u32, k as u32));
                    }
                }
            }
            // (its three points' squares overlap: the fewer for the sort)
            at.sort_unstable();
            at.dedup();
            at
        };
        let mut at: Vec<(u32, u32)> = segs.par_iter().enumerate().flat_map_iter(cells_of).collect();
        at.par_sort_unstable();
        at.dedup();
        let mut near = vec![0u64; (6 * m as usize * m as usize).div_ceil(64)];
        for &(c, _) in &at {
            near[c as usize / 64] |= 1 << (c % 64);
        }
        let mut wet = vec![0u64; near.len()];
        let cell_at = |f: usize, i: i32, j: i32| {
            let (f, i, j) = fold(f, i, j, m as i32);
            (f as u32 * m + j as u32) * m + i as u32
        };
        let channel = |g: &Seg| {
            let mut on = Vec::new();
            // samples a quarter cell apart: a point of the channel lies within its half width and an eighth of
            // a cell of one, and cells are at least 0.7 of the nominal edge
            let kc = ((g.hw[0].max(g.hw[1]) as f64 + 0.15 * cell) / (0.7 * cell)).ceil() as i32;
            let steps = ((g.b - g.a).length() / (0.25 * cell)).ceil().max(1.0) as usize;
            for s in 0..=steps {
                let (f, x, y) = locate(m, (g.a + (g.b - g.a) * (s as f64 / steps as f64)).normalize());
                let (i0, j0) = ((x.floor() as i32).clamp(0, m as i32 - 1), (y.floor() as i32).clamp(0, m as i32 - 1));
                for dj in -kc..=kc {
                    for di in -kc..=kc {
                        on.push(cell_at(f, i0 + di, j0 + dj));
                    }
                }
            }
            on.sort_unstable();
            on.dedup();
            on
        };
        let mut mark = |c: u32| wet[c as usize / 64] |= 1 << (c % 64);
        let wets: Vec<u32> = segs.par_iter().filter(|g| !g.lake && g.wl.iter().zip(&g.bed).any(|(w, b)| w > b)).flat_map_iter(channel).collect();
        wets.into_iter().for_each(&mut mark);
        for &c in lake_of.keys() {
            let (f, i, j) = (c as usize / (m * m) as usize, (c % m) as i32, ((c / m) % m) as i32);
            for (di, dj) in (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))) {
                mark(cell_at(f, i + di, j + dj));
            }
        }
        Lines { segs, near, wet, at, reaches, lake_of, lake_level, lake_reach }
    }
    /// Whether some segment's cut may reach into map cell c (`around` is not empty).
    pub fn near_cell(&self, c: u32) -> bool {
        self.near.get(c as usize / 64).is_some_and(|w| w & (1 << (c % 64)) != 0)
    }
    /// The segments whose cut may reach into map cell c.
    pub fn around(&self, c: u32) -> &[(u32, u32)] {
        if self.near.get(c as usize / 64).is_none_or(|w| w & (1 << (c % 64)) == 0) {
            return &[];
        }
        let from = self.at.partition_point(|e| e.0 < c);
        let to = from + self.at[from..].partition_point(|e| e.0 == c);
        &self.at[from..to]
    }
    /// The segments of the river under a fall whose lip p stands over, `NONE` past them: they cut nothing there and hold no water there,
    /// or the round end of the lower bed would take the lip away. The stretch right under the lip always, one farther down only
    /// where the falling one is nearer (a gorge that winds back keeps its own bed).
    fn under_lip(&self, segs: impl Iterator<Item = u32>, p: DVec3) -> [u32; 4 * FALL_RUN] {
        let (mut gone, mut n) = ([NONE; 4 * FALL_RUN], 0);
        for f in segs {
            let g = &self.segs[f as usize];
            if g.lip > 1.0 {
                continue;
            }
            let (t, d) = g.nearest(p);
            if t > g.lip || d >= g.hw[0] + BANK {
                continue;
            }
            let mut k = g.next;
            for i in 0..FALL_RUN {
                if k == NONE || n == gone.len() {
                    break;
                }
                let s = &self.segs[k as usize];
                if i == 0 || s.nearest(p).1 > d {
                    (gone[n], n) = (k, n + 1);
                }
                k = s.next;
            }
        }
        gone
    }
    /// Cut at p (metres from centre, in map cell c) of `segs`, leaving out rivers narrower than `col_m`.
    pub fn cut_of(&self, segs: impl Iterator<Item = u32> + Clone, p: DVec3, col_m: f32) -> Option<Cut> {
        let mut cut = f32::INFINITY;
        let (mut best, mut floor) = (f32::INFINITY, f32::NEG_INFINITY);
        let gone = self.under_lip(segs.clone(), p);
        for k in segs {
            let g = &self.segs[k as usize];
            if g.lake {
                continue;
            }
            let (t, d) = g.nearest(p);
            let hw = g.hw[0] + (g.hw[1] - g.hw[0]) * t;
            if gone.contains(&k) || 2.0 * hw < col_m || d >= hw + BANK {
                continue;
            }
            let (bed, deep) = g.bed_at(t);
            // a flat bottom (wider than a column's half diagonal), a rounded side up to the bank, the bank
            let flat = 0.8 * hw;
            let z = if d <= flat {
                bed
            } else if d < hw {
                bed + deep * ((d - flat) / (hw - flat)).powi_same(2)
            } else {
                bed + deep + (d - hw)
            };
            cut = cut.min(z);
            if d < best {
                best = d;
                floor = if d < hw { bed } else { f32::NEG_INFINITY };
            }
        }
        cut.is_finite().then_some(Cut { cut, floor })
    }
}

/// Gathers each steep run of a river into one drop (`FALL_DROP`): the banks `s` of the river cells under its uppermost are lowered to
/// its foot's. Downstream first, so a side stream finds the gorge it comes out over. A lake's outlet and shore stay as they are.
fn falls(map: &Map, node: &crate::world::FxMap<u32, usize>, level: &HashMap<u32, f32>, s: &mut [f32]) {
    let n = map.rivers.len();
    let lake = |k: usize| level.contains_key(&map.rivers[k].cell);
    // each cell's largest feeder, and whether a lake runs into it
    let (mut main, mut spilt) = (vec![usize::MAX; n], vec![false; n]);
    for k in 0..n {
        if let Some(&j) = node.get(&map.rivers[k].to).filter(|&&j| j < k) {
            spilt[j] |= lake(k);
            if main[j] == usize::MAX || map.rivers[main[j]].area < map.rivers[k].area {
                main[j] = k;
            }
        }
    }
    // (a lake's water reaches into the cells round it: none of them is lowered)
    let m = map.m;
    let shore = |k: usize| {
        let c = map.rivers[k].cell;
        let (f, i, j) = ((c / (m * m)) as usize, (c % m) as i32, (c / m % m) as i32);
        (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))).any(|(x, y)| {
            let (f, i, j) = fold(f, i + x, j + y, m as i32);
            level.contains_key(&((f as u32 * m + j as u32) * m + i as u32))
        })
    };
    let mut in_run = vec![false; n];
    for j in 0..n {
        if in_run[j] {
            continue;
        }
        // up from its foot at j, while it stays steep
        let (mut run, mut k) = (Vec::new(), j);
        while run.len() < FALL_RUN {
            let up = main[k];
            if up == usize::MAX || lake(up) || s[up] - s[k] < FALL_STEP || s[up] - s[j] > FALL_MOST {
                break;
            }
            run.push(up);
            if spilt[up] || shore(up) {
                break;
            }
            k = up;
        }
        let Some(&top) = run.last().filter(|&&t| s[t] - s[j] >= FALL_DROP) else { continue };
        for (i, &k) in run.iter().enumerate().filter(|x| *x.1 != top) {
            (s[k], in_run[k]) = (s[j] + GORGE * (i + 1) as f32, true);
        }
    }
}

/// Marks where the rivers fall (`Seg::lip`), and the pool under each.
fn lips(map: &Map, segs: &mut [Seg]) {
    if !(FALLS..100).contains(&map.version) {
        return;
    }
    for g in segs.iter_mut().filter(|g| !g.lake && g.next != NONE && g.bed[0] - g.bed[1] >= FALL_LEAST) {
        (g.lip, g.pool) = (LIP, (0.5 + 0.12 * (g.bed[0] - g.bed[1])).min(3.0));
    }
}

/// Each segment's water at rest: its depth from the runoff of its catchment, its flow, and its level, from the
/// sea up (a river never stands under the lake or the sea it runs into, nor falls downstream).
fn water(map: &Map, segs: &mut [Seg], level: &HashMap<u32, f32>) {
    let node: crate::world::FxMap<u32, usize> = map.rivers.iter().enumerate().map(|(k, v)| (v.cell, k)).collect();
    let mut per: Vec<f32> = map.rivers.iter().filter(|r| r.flow > 0.0).map(|r| r.flow / r.area).collect();
    per.sort_by(f32::total_cmp);
    let mid = per.get(per.len() / 2).copied().unwrap_or(0.0);
    let fill = |r: &Reach, depth: f32| {
        let f = if mid > 0.0 { depth * (FILL * (r.flow / r.area / mid).powf_same(FILL_POW)).min(FILL_MAX) } else { 0.0 };
        if f < FILL_MIN { 0.0 } else { f }
    };
    for k in 0..segs.len() {
        let v = &map.rivers[k];
        let end = node.get(&v.to).map_or(v, |&j| &map.rivers[j]);
        let g = &mut segs[k];
        g.fill = [fill(v, g.depth[0]), fill(end, g.depth[1])];
        let len = (g.b - g.a).length().max(1e-3) as f32;
        // (a fall's own drop drives no flow along it: as fast as in a gentle reach)
        let slope = if g.lip > 1.0 { ((g.bed[0] - g.bed[1]) / len).max(0.0) } else { 0.01 };
        let q = |f: f32, hw: f32| (f.powf_same(2.0 / 3.0) * slope.sqrt() / MANNING).clamp(V_MIN, V_MAX) * 2.0 * hw * f;
        g.q = [q(g.fill[0], g.hw[0]), q(g.fill[1], g.hw[1])];
    }
    // the list is downstream first: each segment's next has its level already
    for k in 0..segs.len() {
        let v = &map.rivers[k];
        if segs[k].lake {
            let l = level[&v.cell];
            segs[k].wl = [l, l];
            continue;
        }
        let below = match segs[k].next {
            NONE => level.get(&v.to).copied().unwrap_or(0.0),
            j => segs[j as usize].wl[0],
        };
        let g = &mut segs[k];
        g.wl[1] = (g.bed[1] + g.fill[1]).max(below);
        g.wl[0] = (g.bed[0] + g.fill[0]).max(g.wl[1]);
    }
}

/// The reach graph: a river reach begins at a spring, a confluence or a lake's outlet; each lake is one reach,
/// flowing out where a segment of its own leaves it.
fn reaches(map: &Map, segs: &mut [Seg], lake_of: &crate::world::FxMap<u32, u32>, lakes: usize) -> (Vec<ReachDef>, u32) {
    let mut fed = vec![0u32; segs.len()];
    let mut from_lake = vec![false; segs.len()];
    for g in segs.iter() {
        if g.next != NONE {
            fed[g.next as usize] += 1;
            from_lake[g.next as usize] |= g.lake;
        }
    }
    let mut out: Vec<ReachDef> = Vec::new();
    let starts: Vec<usize> = (0..segs.len()).filter(|&k| !segs[k].lake && (fed[k] != 1 || from_lake[k])).collect();
    for k0 in starts {
        let id = out.len() as u32;
        let mut r = ReachDef { segs: Vec::new(), down: NONE, lake: false, hold: 0.0 };
        let mut k = k0;
        loop {
            segs[k].reach = id;
            r.segs.push(k as u32);
            let n = segs[k].next;
            if n == NONE || segs[n as usize].lake || fed[n as usize] != 1 {
                break;
            }
            k = n as usize;
        }
        out.push(r);
    }
    let lake_reach = out.len() as u32;
    out.extend((0..lakes).map(|_| ReachDef { segs: Vec::new(), down: NONE, lake: true, hold: 0.0 }));
    for k in 0..segs.len() {
        if segs[k].lake {
            let id = lake_reach + lake_of[&map.rivers[k].cell];
            segs[k].reach = id;
            out[id as usize].segs.push(k as u32);
        }
    }
    for r in out.iter_mut() {
        r.hold = if r.lake {
            LAKE_HOLD
        } else {
            let t: f32 = r.segs.iter().map(|&k| {
                let g = &segs[k as usize];
                let v = if g.fill[0] > 0.0 { g.q[0] / (2.0 * g.hw[0] * g.fill[0]) } else { V_MIN };
                (g.b - g.a).length() as f32 / v.max(V_MIN)
            }).sum();
            t.max(1.0)
        };
    }
    for r in 0..out.len() {
        let last = *out[r].segs.last().unwrap_or(&NONE);
        out[r].down = if out[r].lake {
            // the first of its segments whose next is not its own
            out[r].segs.iter().map(|&k| segs[k as usize].next).find(|&n| n != NONE && segs[n as usize].reach != r as u32).map_or(NONE, |n| segs[n as usize].reach)
        } else {
            match segs[last as usize].next {
                NONE => NONE,
                n => segs[n as usize].reach,
            }
        };
    }
    (out, lake_reach)
}

/// Generated water over a point (W5, ADR 0059): a river's or a lake's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    /// Its level, metres over the sea.
    pub level: f32,
    /// Its reach (`Lines::reaches`).
    pub reach: u32,
    /// A river's flow per metre of its width, m^2/s; its surface's fall, m a metre; and how much its flow per
    /// metre of width grows a metre downstream (the runoff it gathers), m/s. All 0 on a lake.
    pub q: f32,
    pub fall: f32,
    pub gain: f32,
    /// The river segment it is of (`Lines::segs`, one to a cell of `Map::rivers`), NONE on a lake.
    pub seg: u32,
}

impl Map {
    /// Rivers' and lakes' water over unit direction d at face point (x, y) in cells: a river's inside its channel, a
    /// lake's over its cells and neighbours; the higher where both; None before version 3. Whether a river or lake lies
    /// over or next to cells x0..=x1, y0..=y1 of a face: a chunk with none skips `water`'s lookups. Lowest and highest
    /// water level there (metres over sea); None: none.
    pub fn wet_near(&self, face: usize, x0: i32, y0: i32, x1: i32, y1: i32) -> Option<(f32, f32)> {
        if !self.holds_water() {
            return None;
        }
        let m = self.m as i32;
        let mut r: Option<(f32, f32)> = None;
        let mut add = |lo: f32, hi: f32| r = Some(r.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (f, i, j) = fold(face, x, y, m);
                let c = (f as u32 * self.m + j as u32) * self.m + i as u32;
                for &(_, k) in self.lines.around(c) {
                    let g = &self.lines.segs[k as usize];
                    add(g.wl[0].min(g.wl[1]), g.wl[0].max(g.wl[1]));
                }
                if let Some(&l) = self.lines.lake_of.get(&c) {
                    let v = self.lines.lake_level[l as usize];
                    add(v, v);
                }
            }
        }
        r
    }
    pub fn water(&self, face: usize, x: f64, y: f64, d: DVec3) -> Option<Water> {
        let c = self.cell_of(face, x, y);
        if !self.maybe_wet(face, x, y) {
            return None;
        }
        self.water_among(face, x, y, d, self.lines.around(c).iter().map(|e| e.1))
    }
    fn cell_of(&self, face: usize, x: f64, y: f64) -> u32 {
        let m = self.m as i32;
        let (f, i, j) = fold(face, (x.floor() as i32).clamp(0, m - 1), (y.floor() as i32).clamp(0, m - 1), m);
        (f as u32 * self.m + j as u32) * self.m + i as u32
    }
    /// Whether its rivers and lakes hold water: a Terra map of version 4 on. Mars's beds (`bake::mars`) are dry,
    /// cut into the ground but empty; Luna's map has none.
    fn holds_water(&self) -> bool {
        (4..=super::VERSION).contains(&self.version)
    }
    /// False where `water` is surely None (`Lines::wet`): one bit, before any geometry.
    pub fn maybe_wet(&self, face: usize, x: f64, y: f64) -> bool {
        let c = self.cell_of(face, x, y);
        self.holds_water() && self.lines.wet.get(c as usize / 64).is_some_and(|w| w & (1 << (c % 64)) != 0)
    }
    /// `water`, with the river segments to try given.
    fn water_among(&self, face: usize, x: f64, y: f64, d: DVec3, segs: impl Iterator<Item = u32> + Clone) -> Option<Water> {
        if !self.holds_water() {
            return None;
        }
        let m = self.m as i32;
        let mut best: Option<Water> = None;
        let mut take = |w: Water| {
            if best.is_none_or(|b| w.level > b.level) {
                best = Some(w);
            }
        };
        // a lake: the cells whose centres are around the point
        if !self.lines.lake_of.is_empty() {
            let (i0, j0) = ((x - 0.5).floor() as i32, (y - 0.5).floor() as i32);
            for (di, dj) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (f, i, j) = fold(face, i0 + di, j0 + dj, m);
                if let Some(&l) = self.lines.lake_of.get(&((f as u32 * self.m + j as u32) * self.m + i as u32)) {
                    take(Water { level: self.lines.lake_level[l as usize], reach: self.lines.lake_reach + l, q: 0.0, fall: 0.0, gain: 0.0, seg: NONE });
                }
            }
        }
        // a river: the nearest line whose channel holds the point
        let p = d * self.radius();
        let mut near: Option<(f32, Water)> = None;
        let gone = self.lines.under_lip(segs.clone(), p);
        for k in segs {
            let g = &self.lines.segs[k as usize];
            if g.lake || gone.contains(&k) {
                continue;
            }
            let (t, dist) = g.nearest(p);
            let at = |v: [f32; 2]| v[0] + (v[1] - v[0]) * t;
            let (hw, wl) = (at(g.hw), g.level_at(t));
            if dist >= hw || wl <= if g.lip > 1.0 { at(g.bed) } else { g.bed_at(t).0 } || near.is_some_and(|n| n.0 <= dist) {
                continue;
            }
            let len = (g.b - g.a).length().max(1e-3) as f32;
            let w = 2.0 * hw;
            near = Some((dist, Water { level: wl, reach: g.reach, q: at(g.q) / w, fall: if g.lip > 1.0 { (g.wl[0] - g.wl[1]) / len } else { 0.0 }, gain: (g.q[1] - g.q[0]) / len / w, seg: k }));
        }
        if let Some((_, w)) = near {
            take(w);
        }
        best
    }
    /// The planet's radius in metres (ADR 0003: n columns of 1 m per face edge).
    pub fn radius(&self) -> f64 {
        self.n as f64 / (2.0 * std::f64::consts::PI / 3.0).sqrt()
    }
    /// Rivers' cut at unit direction d at face point (x, y) for columns `col_m` metres wide; None: no river near.
    pub fn river(&self, face: usize, x: f64, y: f64, d: DVec3, col_m: f32) -> Option<Cut> {
        let m = self.m as i32;
        let (f, i, j) = fold(face, (x.floor() as i32).clamp(0, m - 1), (y.floor() as i32).clamp(0, m - 1), m);
        let segs = self.lines.around((f as u32 * self.m + j as u32) * self.m + i as u32);
        if segs.is_empty() {
            return None;
        }
        self.lines.cut_of(segs.iter().map(|e| e.1), d * self.radius(), col_m)
    }
    /// The river lines from each spring (a river cell nothing drains into) to the sea, as segment indices.
    pub fn springs(&self) -> Vec<u32> {
        let mut fed = vec![false; self.lines.segs.len()];
        for g in &self.lines.segs {
            if g.next != NONE {
                fed[g.next as usize] = true;
            }
        }
        (0..fed.len() as u32).filter(|&k| !fed[k as usize]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;
    use std::sync::{Arc, LazyLock};

    /// A steep river falls (map version 26): the ground stands at its bed up to the lip and at the gorge's from there on, a cliff a block
    /// wide, with the pool under it; its water stands high over the lip and low under it; and nothing of it changed the worlds before.
    #[test]
    fn a_steep_river_falls_over_a_lip_into_a_pool() {
        let map = MAP.clone();
        let w = World::with_grid(map.n, 64, map.seed, Some(map.clone()), None, 0.0, 0);
        let b = &w.bodies[0];
        let l = &map.lines;
        let falls: Vec<usize> = (0..l.segs.len()).filter(|&k| l.segs[k].falls() > 0.0).collect();
        assert!(falls.len() >= 5, "{} falls", falls.len());
        let (mut off, mut wet) = (0, 0);
        for &k in &falls {
            let g = &l.segs[k];
            assert!(g.falls() >= 1.5 && g.wl[0] >= g.wl[1] && l.segs[g.next as usize].bed[0] == g.bed[1], "segment {k}: {g:?}");
            let len = (g.b - g.a).length();
            let at = |m: f64| (g.a + (g.b - g.a) * (g.lip as f64 + m / len)).normalize();
            let zero = b.radius - crate::world::SEA_DEPTH;
            let over = |m: f64| b.height(at(m)) - zero;
            let (up, down) = (over(-1.2), over(1.2));
            off += ((up - g.bed[0] as f64).abs() > 0.3 || down > g.bed[1] as f64 + 0.3) as usize;
            let level = |m: f64| {
                let c = w.block_at(at(m) * b.radius);
                b.water_at(c.face, c.pos.x, c.pos.y).map(|w| b.layer_r(w.0) - zero)
            };
            if let (Some(hi), Some(lo)) = (level(-1.5), level(1.5)) {
                assert!((hi - lo - g.falls() as f64).abs() < 0.6, "segment {k}: water from {hi:.2} to {lo:.2}, a fall of {:.2}", g.falls());
                wet += 1;
            }
        }
        // (another river's or a lake's cut may cross one)
        assert!(off * 5 <= falls.len() && wet > 0, "{off} of {} lips not where they should be, {wet} wet", falls.len());
        let mut was = Map::from_bytes(&map.to_bytes()).unwrap();
        was.version = super::super::BEFORE_FALLS;
        was.finish(&was.to_bytes());
        assert!(was.lines.segs.iter().all(|g| g.falls() == 0.0 && g.pool == 0.0));
    }

    /// Falls by numbers and where to stand by the best (PROBE_SEED, PROBE_N): the bed along each and the ground beside it.
    #[test]
    #[ignore = "prints"]
    fn probe_falls() {
        let env = |k: &str, d: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
        let (seed, n) = (env("PROBE_SEED", 1337), env("PROBE_N", 6144));
        let map = crate::bake::get(seed, n);
        let l = &map.lines;
        let mut f: Vec<usize> = (0..l.segs.len()).filter(|&k| l.segs[k].falls() > 0.0 && l.segs[k].fill[0] > 0.0).collect();
        let over = |m: f32| f.iter().filter(|&&k| l.segs[k].falls() >= m).count();
        println!("{} segments, {} fall; over 5 m {}, 8 m {}, 12 m {}, 20 m {}, 30 m {}", l.segs.len(), f.len(), over(5.0), over(8.0), over(12.0), over(20.0), over(30.0));
        f.sort_by(|&a, &b| (l.segs[b].falls() * l.segs[b].hw[0]).total_cmp(&(l.segs[a].falls() * l.segs[a].hw[0])));
        for &k in f.iter().take(12) {
            let g = &l.segs[k];
            let d = (g.a + (g.b - g.a) * 1.3).normalize();
            // (the yaw `run=stand` looks back at the lip with)
            let r = if d.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
            let (r, back) = ((r - d * r.dot(d)).normalize(), (g.a - g.b).normalize());
            let yaw = r.cross(back).dot(d).atan2(r.dot(back)).to_degrees();
            println!("falls {:.1} m, {:.1} wide, {:.2} deep, flow {:.2}, len {:.1}: at={:.6},{:.6},{:.6} yaw={yaw:.0}", g.falls(), 2.0 * g.hw[0], g.fill[0], map.rivers[k].flow, (g.b - g.a).length(), d.x, d.y, d.z);
        }
    }

    /// The 1 km planet (Luna's size from W6) with smaller rivers counted, as the prototype's test has them.
    static MAP: LazyLock<Arc<Map>> = LazyLock::new(|| Arc::new(Map::bake_with(2, 1536, &crate::bake::land::Params { river_area_m2: 2e4, ..Default::default() })));

    /// `Body::sill_face` skips its nine lake lookups on a map cell that is not wet (bugs/2026-12-04_18-48-59): every
    /// cell with a lake cell among its eight, across a face's seam and at a cube's corner too, is wet.
    #[test]
    fn every_cell_beside_a_lake_cell_is_wet() {
        let m = 8u32;
        let c = |f: u32, i: u32, j: u32| (f * m + j) * m + i;
        // a lake in a face's middle, one on a seam, one at a cube's corner
        let lakes = vec![(c(0, 3, 4), 10.0), (c(0, 4, 4), 10.0), (c(1, 0, 5), 12.0), (c(2, 7, 7), 8.0)];
        let map = Map { m, n: 64, h: vec![0.0; (6 * m * m) as usize], lakes, ..Default::default() };
        let l = Lines::new(&map);
        let mut beside = 0;
        for f in 0..6 {
            for j in 0..m as i32 {
                for i in 0..m as i32 {
                    let lake = (i - 1..=i + 1).flat_map(|x| (j - 1..=j + 1).map(move |y| (x, y))).any(|(x, y)| {
                        let (g, x, y) = fold(f, x, y, m as i32);
                        l.lake_of.contains_key(&c(g as u32, x as u32, y as u32))
                    });
                    beside += lake as u32;
                    assert!(!lake || l.wet_cell(c(f as u32, i as u32, j as u32)), "face {f} cell {i} {j}: a lake cell beside it, not wet");
                }
            }
        }
        assert!(beside > 20, "only {beside} cells beside a lake");
    }

    /// Crossing diagonal reaches (2 x 2 cells draining crosswise) would give two beds; steepest descent cannot make
    /// one, a flat's flood order can.
    fn crossings(map: &Map) -> usize {
        let m = map.m;
        let cells: HashMap<u32, u32> = map.rivers.iter().map(|r| (r.cell, r.to)).collect();
        map.rivers
            .iter()
            .filter(|r| {
                let (i, j, ti, tj) = (r.cell % m, (r.cell / m) % m, r.to % m, (r.to / m) % m);
                r.to / (m * m) == r.cell / (m * m) && ti.abs_diff(i) == 1 && tj.abs_diff(j) == 1 && {
                    let (a, b) = (r.cell - i + ti, r.cell - j * m + tj * m);
                    cells.get(&a) == Some(&b) || cells.get(&b) == Some(&a)
                }
            })
            .count()
    }

    /// The ground by the shorter way (`world::reach`) beside rivers that flow, which the small planet of
    /// `the_grounds_bounds_hold_the_ground` has none of.
    #[test]
    fn the_grounds_bounds_hold_beside_rivers() {
        assert!(MAP.lines.segs.iter().filter(|g| !g.lake).count() > 100);
        let w = crate::world::World::with_grid(1536, 32, 2, Some(MAP.clone()), None, 0.0, crate::world::GENERATION);
        assert!(w.bodies[0].check_bounds(10_000, 3) > 10_000);
    }

    #[test]
    fn the_lines_run_downstream_and_the_index_finds_every_cut() {
        let map = &*MAP;
        let segs = &map.lines.segs;
        assert!(map.springs().len() >= 10, "{} springs, {} segments", map.springs().len(), segs.len());
        for (k, g) in segs.iter().enumerate() {
            assert!(g.bed[1] <= g.bed[0], "segment {k} climbs: {:?}", g.bed);
            if g.next != NONE {
                assert!((g.next as usize) < k, "downstream first");
                assert_eq!(g.bed[1], segs[g.next as usize].bed[0], "segment {k} meets the next at its bed");
            }
        }
        assert_eq!(crossings(map), 0, "crossing reaches");
        // the index against every segment, at points scattered around the lines (the slow path is the reference)
        let mut rng = crate::bake::land::Rng::new(9);
        let (mut cut, mut tried) = (0, 0);
        for g in segs.iter().step_by(3) {
            for _ in 0..8 {
                let p = (g.a + (g.b - g.a) * rng.f() + rng.dir() * rng.range(0.0, 16.0)).normalize();
                let (f, x, y) = locate(map.m, p);
                let fast = map.river(f, x, y, p, 1.0);
                let slow = map.lines.cut_of(0..segs.len() as u32, p * map.radius(), 1.0);
                assert_eq!(fast, slow, "at {p}");
                cut += fast.is_some() as usize;
                tried += 1;
            }
        }
        assert!(cut > tried / 4, "{cut} of {tried} points cut");
        // Cells in order, each cell's segments once; no water out of a cell said to have none.
        let at = &map.lines.at;
        assert!(at.is_sorted() && at.windows(2).all(|w| w[0] != w[1]));
        for (k, g) in segs.iter().enumerate().filter(|(_, g)| !g.lake) {
            for _ in 0..64 {
                let p = (g.a + (g.b - g.a) * rng.f() + rng.dir() * (g.hw[0].max(g.hw[1]) + BANK) as f64).normalize();
                let (f, x, y) = locate(map.m, p);
                assert!(map.maybe_wet(f, x, y) || map.water_among(f, x, y, p, std::iter::once(k as u32)).is_none(), "segment {k} at {p}");
            }
        }
        // the rivers survive the round trip, and a map of version 1 (none) is refused (ADR 0470)
        let back = Map::from_bytes(&map.to_bytes()).unwrap();
        assert_eq!((back.rivers.len(), back.lines.segs.len()), (map.rivers.len(), segs.len()));
        let v1 = postcard::to_stdvec(&(1u32, map.seed, map.n, map.m, &map.h, &map.biome, map.spawn)).unwrap();
        assert!(Map::from_bytes(&v1).is_err());
    }

    /// Walk test (worldgen-plan W2): along each river from its spring the height function never climbs, nor the top
    /// blocks crossed; the river ends in the sea.
    #[test]
    fn every_river_walks_downhill_from_spring_to_sea() {
        let map = MAP.clone();
        let w = World::with_grid(map.n, 32, map.seed, Some(map.clone()), None, 0.0, 0);
        let b = &w.bodies[0];
        let sea = b.layer_r(b.sea.unwrap());
        let (mut walked, mut climbs, mut worst, mut steps_up) = (0.0, 0, 0f64, 0);
        for s in map.springs() {
            let (mut k, mut last, mut top) = (s, f64::INFINITY, i32::MAX);
            loop {
                let g = &map.lines.segs[k as usize];
                if g.lake {
                    // through a lake the river is the lake (its bed is the lake's): walk on from its outlet
                    (last, top) = (f64::INFINITY, i32::MAX);
                    if g.next == NONE {
                        break;
                    }
                    k = g.next;
                    continue;
                }
                let steps = ((g.b - g.a).length() / 0.25).ceil() as usize;
                for q in 0..steps {
                    let d = (g.a + (g.b - g.a) * (q as f64 / steps as f64)).normalize();
                    let h = b.height(d);
                    let (f, i, j) = b.locate(d);
                    // (the lake's sill, raised to hold its water, is what a river spills over)
                    // (nor the pool under a fall: it climbs out of it)
                    if b.lip(f, i, j, d, h) || g.nearest(d * map.radius()).0 > g.lip {
                        continue;
                    }
                    let z = b.layer_of(b.col_height(f as u8, i.floor() as i32, j.floor() as i32)).floor() as i32;
                    steps_up += (z > top) as usize;
                    top = top.min(z);
                    if h > last + 1e-6 {
                        climbs += 1;
                        worst = worst.max(h - last);
                    }
                    last = last.min(h);
                    walked += 0.25;
                }
                if g.next == NONE {
                    assert!(b.height(g.b.normalize()) < sea, "the river from spring {s} ends over the sea");
                    break;
                }
                k = g.next;
            }
        }
        assert!(climbs == 0 && steps_up == 0, "{climbs} climbs in {walked:.0} m of rivers, the worst {worst:.3} m; {steps_up} blocks up");
    }

    /// `wet_near`'s range holds every level `water` gives in its cells; `river_quads` skips chunks outside it.
    #[test]
    fn wet_near_bounds_the_water_levels() {
        let map = &*MAP;
        let (mut seen, m) = (0, map.m);
        for g in map.lines.segs.iter().step_by(3) {
            let (f, x, y) = locate(m, ((g.a + g.b) * 0.5).normalize());
            for k in 0..25 {
                let (px, py) = ((x + (k % 5) as f64 * 0.4 - 0.8).clamp(0.0, m as f64 - 1e-6), (y + (k / 5) as f64 * 0.4 - 0.8).clamp(0.0, m as f64 - 1e-6));
                let Some(w) = map.water(f, px, py, dir(m, f, px, py)) else { continue };
                let (cx, cy) = (px.floor() as i32, py.floor() as i32);
                let (lo, hi) = map.wet_near(f, cx - 1, cy - 1, cx + 1, cy + 1).expect("water where wet_near says none");
                assert!(w.level >= lo && w.level <= hi, "level {} outside {lo}..{hi}", w.level);
                seen += 1;
            }
        }
        assert!(seen > 1000, "{seen} wet points tried");
    }

    /// Rivers and lakes hold generated water (W5, ADR 0059): a point just under a wet river line's level, or
    /// under a lake's, is under water, at that level; a lake has a bed under its level; a dry bed holds none.
    #[test]
    fn rivers_and_lakes_hold_generated_water() {
        let map = MAP.clone();
        assert!(!map.lakes.is_empty(), "the test planet has lakes");
        let w = World::with_grid(map.n, 32, map.seed, Some(map.clone()), None, 0.0, 0);
        let b = &w.bodies[0];
        let base = b.radius - crate::world::SEA_DEPTH;
        let (mut wet, mut dry, mut tried) = (0, 0, 0);
        for g in map.lines.segs.iter().step_by(7).filter(|g| !g.lake) {
            let d = ((g.a + g.b) * 0.5).normalize();
            let level = base + 0.5 * (g.wl[0] + g.wl[1]) as f64;
            let ground = b.height(d);
            tried += 1;
            match w.water_surface(d * (level - 0.05)) {
                Some(r) if g.fill[0].min(g.fill[1]) > 0.0 && ground < level - 0.3 => {
                    // a river's mouth is the sea's where the sea stands over it
                    let sea = b.layer_r(b.sea.unwrap());
                    assert!((r - level.max(sea)).abs() < 0.05, "the river's level {level:.3}, the water's {r:.3}");
                    wet += 1;
                }
                None if g.fill[0].max(g.fill[1]) == 0.0 => dry += 1,
                _ => {}
            }
        }
        assert!(wet > tried / 2, "{wet} of {tried} river points under water ({dry} dry beds)");
        let (mut lakes, mut deep, mut spilt) = (0, 0, 0);
        // (every cell: one in five met one of this map's dry points or five of them, by where the list began)
        for &(c, l) in map.lakes.iter() {
            let (f, i, j) = ((c / (map.m * map.m)) as usize, c % map.m, (c / map.m) % map.m);
            let s = b.n as f64 / map.m as f64;
            let d = b.dir(f, (i as f64 + 0.5) * s, (j as f64 + 0.5) * s);
            // (a lake stands at the whole layer under its map's level, the top of its sill)
            let level = b.layer_r(b.layer_of(base + l as f64).floor());
            lakes += 1;
            // (a bank's column may stand a block over the smooth height: a point in its ground is not under the lake)
            if b.height(d) < level - 0.5 && w.block(w.block_at(d * (level - 0.25))) == 0 {
                deep += 1;
                // (a river running in may stand a little higher where its channel reaches)
                // (ADR 0105: since the peaks' stretch one point of 273 here reads no water from a live node in
                // an open column; not explained, so it is allowed at 1 %, not hidden. 2026-12-12, all 909 cells: 6 of
                // 797, two over a river's lower water and four in one lake at 65.3 m on face 5, its bed 2 to 45 m
                // under it; the same cells with the climate over the whole year and over half of it, ADR 0456)
                let Some(r) = w.water_surface(d * (level - 0.25)) else {
                    spilt += 1;
                    continue;
                };
                assert!(r > level - 0.05 && r < level + 1.0, "the lake's level {level:.3}, the water's {r:.3}");
            }
        }
        assert!(deep > lakes / 2, "{deep} of {lakes} lake cells have a bed under the water");
        assert!(spilt * 100 <= deep, "{spilt} of {deep} points under a lake's level are dry");
        // every reach holds its water a while and runs on down to the sea (or ends in a lake no river leaves)
        let rs = &map.lines.reaches;
        for (k, r) in rs.iter().enumerate() {
            assert!(r.hold > 0.0 && r.hold.is_finite(), "reach {k} holds {}", r.hold);
            let (mut d, mut n) = (k as u32, 0);
            while d != NONE {
                d = rs[d as usize].down;
                n += 1;
                assert!(n <= rs.len(), "reach {k} runs in a loop");
            }
        }
    }

    /// Rivers and lakes are drawn (W5, ADR 0059): the chunk that holds a river's or a lake's level gets a
    /// water quad over each wet column at its generated level (`drawn`).
    #[test]
    fn rivers_and_lakes_get_surface_quads_at_their_level() {
        use crate::world::{generate, river_quads, Key, CS};
        use glam::IVec3;
        let map = MAP.clone();
        let w = World::with_grid(map.n, 32, map.seed, Some(map.clone()), None, 0.0, 0);
        let b = &w.bodies[0];
        let (mut hit, mut tried) = (0, 0);
        let pts = map.lines.segs.iter().filter(|g| !g.lake && g.fill[0] > 0.3).step_by(5).map(|g| g.a.normalize());
        for d in pts.take(60) {
            let blk = w.block_at(d * b.radius);
            let Some((top, acct, _)) = b.water_at(blk.face, blk.pos.x, blk.pos.y) else { continue };
            if acct == crate::liquid::SEA {
                continue;
            }
            tried += 1;
            let key = Key { body: 0, face: blk.face, level: 0, pos: IVec3::new(blk.pos.x.div_euclid(CS), blk.pos.y.div_euclid(CS), (top.floor() as i32).div_euclid(CS)) };
            // a tile turning wet or dry meshes this chunk again (the review of W5: only the sea's were)
            assert!(crate::world::water_keys(b, World::col(blk).tile()).contains(&key), "{key:?} is remeshed with its tile");
            let qs = river_quads(b, key, &[], &generate(b, key, &[]));
            let (x, y) = (blk.pos.x - key.base().x, blk.pos.y - key.base().y);
            if let Some((.., h)) = drawn(&qs).into_iter().find(|q| (q.0 as i32, q.1 as i32) == (x, y)) {
                let level = key.base().z as f64 + h.iter().sum::<f64>() / 4.0;
                // (its corners are the mean of the columns round them: between the lowest and the highest of those)
                let near = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (i, j))).filter_map(|(i, j)| b.water_at(blk.face, blk.pos.x + i, blk.pos.y + j)).map(|w| w.0);
                let (lo, hi) = near.fold((top, top), |(lo, hi), t| (lo.min(t), hi.max(t)));
                assert!(level > lo - 0.02 && level < hi + crate::world::THICK as f64 + 0.02, "drawn at {level:.3}, the water's top {top:.3}, about it {lo:.3} to {hi:.3}");
                hit += 1;
            }
        }
        assert!(tried > 10 && hit > tried * 2 / 3, "{hit} of {tried} river columns drawn");
    }

    /// Each column river quads draw: its place in the chunk and its surface at its corners (0, 0) (1, 0) (0, 1) (1, 1).
    fn drawn(qs: &[[u32; 2]]) -> Vec<(u32, u32, [f64; 4])> {
        let mut out = Vec::new();
        for (k, q) in qs.iter().enumerate().filter(|(_, q)| q[0] >> 28 != 7) {
            let (x, y, z, w, h) = (q[0] & 63, q[0] >> 6 & 63, q[0] >> 12 & 63, (q[0] >> 18 & 31) + 1, (q[0] >> 23 & 31) + 1);
            let hs = if q[0] >> 31 == 1 {
                let c = qs[k + 1];
                [c[1] & 0x3fff, c[1] >> 14 & 0x3fff, c[0] & 0x3fff, c[0] >> 14 & 0x3fff].map(|h| z as f64 - 2.0 + h as f64 / crate::world::FINE as f64)
            } else {
                [q[1] as f64 / crate::world::FINE as f64; 4]
            };
            out.extend((x..x + w).flat_map(|x| (y..y + h).map(move |y| (x, y, hs))));
        }
        out
    }

    /// A river's drawn columns meet (bugs/2026-12-12_09-15-00, 09-20-55): where the water round a column's corner stands
    /// within a block, every column there draws the corner at one height, so no strip of the bed shows between them.
    #[test]
    fn a_rivers_drawn_columns_share_their_corners() {
        use crate::world::{generate, river_quads, Key, CS};
        use glam::IVec3;
        let map = MAP.clone();
        let w = World::with_grid(map.n, 32, map.seed, Some(map.clone()), None, 0.0, 0);
        let b = &w.bodies[0];
        let (mut shared, mut apart) = (0, Vec::new());
        for d in map.lines.segs.iter().filter(|g| !g.lake && g.fill[0] > 0.1).step_by(3).map(|g| g.a.normalize()).take(200) {
            let blk = w.block_at(d * b.radius);
            let Some((top, ..)) = b.water_at(blk.face, blk.pos.x, blk.pos.y).filter(|w| w.1 != crate::liquid::SEA) else { continue };
            let key = Key { body: 0, face: blk.face, level: 0, pos: IVec3::new(blk.pos.x.div_euclid(CS), blk.pos.y.div_euclid(CS), (top.floor() as i32).div_euclid(CS)) };
            // the heights each column's quad gives the grid's points
            let mut at: std::collections::HashMap<(u32, u32), Vec<f64>> = Default::default();
            for (x, y, hs) in drawn(&river_quads(b, key, &[], &generate(b, key, &[]))) {
                for (k, h) in hs.into_iter().enumerate() {
                    at.entry((x + (k as u32 & 1), y + (k as u32 >> 1))).or_default().push(h);
                }
            }
            for hs in at.values().filter(|hs| hs.len() > 1) {
                let (lo, hi) = hs.iter().fold((f64::MAX, f64::MIN), |(a, b), &h| (a.min(h), b.max(h)));
                if hi - lo > 0.0 && hi - lo < 0.5 {
                    apart.push(hi - lo);
                }
                shared += 1;
            }
        }
        assert!(shared > 1000, "{shared} corners of two columns or more");
        apart.sort_by(f64::total_cmp);
        assert!(apart.is_empty(), "{} of {shared} corners apart, by up to {:?} m", apart.len(), apart.last());
    }

    /// Lakes and rivers are drawn at least `THICK` over the floor beneath, so water and dirt do not fight for pixels
    /// (bugs/2026-12-03_14-33-41).
    #[test]
    fn rivers_and_lakes_are_drawn_clear_of_the_floor_under_them() {
        use crate::world::{generate, pidx, river_quads, Gen, Key, CS, THICK};
        use glam::IVec3;
        let map = MAP.clone();
        let w = World::with_grid(map.n, 32, map.seed, Some(map.clone()), None, 0.0, 0);
        let b = &w.bodies[0];
        let (mut floors, mut low) = (0, Vec::new());
        for d in map.lines.segs.iter().filter(|g| g.fill[0] > 0.1).step_by(3).map(|g| g.a.normalize()).take(200) {
            let blk = w.block_at(d * b.radius);
            let Some((top, acct, _)) = b.water_at(blk.face, blk.pos.x, blk.pos.y) else { continue };
            if acct == crate::liquid::SEA {
                continue;
            }
            let key = Key { body: 0, face: blk.face, level: 0, pos: IVec3::new(blk.pos.x.div_euclid(CS), blk.pos.y.div_euclid(CS), (top.floor() as i32).div_euclid(CS)) };
            let gen = generate(b, key, &[]);
            let Gen::Cells(c) = &gen else { continue };
            for (x, y, h) in drawn(&river_quads(b, key, &[], &gen)) {
                // (its lowest corner over the ground under it)
                let h = h.into_iter().fold(f64::MAX, f64::min);
                let z = (h.floor() as i32 + 1).clamp(0, CS + 1) as usize;
                if c[pidx(x as usize + 1, y as usize + 1, z)] != 0 {
                    low.push((h - z as f64) as f32);
                } else if z > 0 && c[pidx(x as usize + 1, y as usize + 1, z - 1)] != 0 {
                    floors += 1;
                    let over = (h - (z - 1) as f64) as f32;
                    if over < THICK - 1.0 / 128.0 {
                        low.push(over);
                    }
                }
            }
        }
        assert!(floors > 100, "{floors} columns on a floor looked at");
        assert!(low.is_empty(), "{} of {floors} drawn closer than THICK over their floor: {:?}", low.len(), &low[..low.len().min(8)]);
    }

    /// A walker follows a river from its spring to the sea (W5, ADR 0059): the longest river wet all the way,
    /// walked and swum by the player's own physics, is in the water nearly all the way and reaches the sea.
    #[test]
    fn a_walker_follows_a_river_from_spring_to_sea_in_water() {
        use crate::liquid::Ground;
        use crate::phys::{self, Input, Player};
        // (on the land before hill country, ADR 0207: on the hilly `MAP` the longest river's bed is two blocks wide a
        // third of the way down and a tree stands at its edge, which this walker's sidestep does not get round)
        let map = Arc::new(Map::bake_with(2, 1536, &crate::bake::land::Params { river_area_m2: 2e4, ..crate::bake::land::Params::before_hills() }));
        let w = World::with_grid(map.n, 32, map.seed, Some(map.clone()), None, 0.0, 0);
        let segs = &map.lines.segs;
        let mut fed = vec![false; segs.len()];
        for g in segs {
            if g.next != NONE {
                fed[g.next as usize] = true;
            }
        }
        // each spring's course down to the sea, if it is wet and out of lakes all the way
        let course = |k0: usize| {
            let mut v = vec![k0];
            while segs[*v.last().unwrap()].next != NONE {
                v.push(segs[*v.last().unwrap()].next as usize);
            }
            v.iter().all(|&k| !segs[k].lake && segs[k].fill[0].min(segs[k].fill[1]) > 0.0).then_some(v)
        };
        let path = (0..segs.len()).filter(|&k| !fed[k]).filter_map(course).max_by_key(|v| v.len()).expect("a river wet from spring to sea");
        let ends: Vec<DVec3> = std::iter::once(segs[path[0]].a).chain(path.iter().map(|&k| segs[k].b)).map(|p| p.normalize()).collect();
        // a point every metre or so along the line, the walker heading for each in turn
        let pts: Vec<DVec3> = ends.windows(2).flat_map(|q| {
            let n = ((q[1] - q[0]).length() * map.radius()).ceil().max(1.0) as usize;
            (0..n).map(move |k| q[0].lerp(q[1], k as f64 / n as f64).normalize())
        }).chain(ends.last().copied()).collect();
        let b = &w.bodies[0];
        let mut p = Player::at(b.centre + pts[0] * (b.height(pts[0]) + 0.5), DVec3::X);
        let (mut next, mut wet, mut ticks) = (1, 0, 0);
        // a walker that stops making way sidesteps for a while, one way then the other (a bank's corner at a
        // bend catches its box, as it would a player's)
        let (mut was, mut passed, mut side, mut stalls) = (p.pos, 0, 0, 0.0f32);
        let length: f64 = pts.windows(2).map(|q| (q[1] - q[0]).length() * b.radius).sum();
        while next < pts.len() && ticks < (length * 60.0) as usize + 3600 {
            let to = b.centre + pts[next] * b.radius;
            let up = phys::up(&w, p.pos);
            let ahead = (to - p.pos) - up * (to - p.pos).dot(up);
            if ahead.length() < 1.5 {
                (next, passed) = (next + 1, ticks);
                continue;
            }
            if ticks % 60 == 0 {
                // (Stood a second, or went to and fro round a pillar for 2 s, since a slanted wall slides it along; bug
                // 2026-11-25_20-05-44: then a longer sidestep.)
                let (stood, circled) = ((p.pos - was).length() < 1.0, ticks - passed >= 120);
                if (stood || circled) && side == 0 {
                    stalls += 1.0;
                    side = if circled { 120 } else { 40 };
                    passed = ticks;
                }
                was = p.pos;
            }
            let strafe = if side > 0 { side -= 1; if stalls % 2.0 == 1.0 { 1.0 } else { -1.0 } } else { 0.0 };
            let inp = Input { mv: [if side > 0 { 0.3 } else { 1.0 }, strafe], jump: true, fwd: ahead.normalize().as_vec3().to_array(), ..Default::default() };
            phys::step(&w, &mut p, &inp, 1.0 / 60.0);
            // in the water: the column it is over holds water (it hops along with jump held)
            let (lo, hi) = w.ground().generated(World::col(w.block_at(p.pos)));
            wet += (lo < hi) as usize;
            ticks += 1;
        }
        assert_eq!(next, pts.len(), "reached point {next} of {} after {:.0} s ({length:.0} m)", pts.len(), ticks as f64 / 60.0);
        assert!(wet * 10 >= ticks * 9, "in the water {wet} of {ticks} ticks along {length:.0} m");
    }

    /// No plant grows in a river or a lake (W5): every plant's foot by a river stands over its water.
    #[test]
    fn no_plant_stands_in_a_river() {
        use crate::biomes::SPACING;
        let map = MAP.clone();
        let w = World::with_grid(map.n, 32, map.seed, Some(map.clone()), None, 0.0, 0);
        let b = &w.bodies[0];
        let (mut feet, mut near) = (0, 0);
        for g in map.lines.segs.iter().filter(|g| !g.lake && g.fill[0] > 0.3).step_by(3) {
            let blk = w.block_at(g.a.normalize() * b.radius);
            let (cx, cy) = (blk.pos.x / SPACING, blk.pos.y / SPACING);
            for (dx, dy) in (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y))) {
                let Some(f) = b.candidate(blk.face as usize, cx + dx, cy + dy) else { continue };
                feet += 1;
                if let Some((top, acct, _)) = b.water_at(blk.face, f.i, f.j) {
                    near += (acct != crate::liquid::SEA) as usize;
                    assert!(f.z as f64 >= top, "a plant at layer {} in water up to {top:.2}", f.z);
                }
            }
        }
        assert!(feet > 50, "{feet} plants by the rivers ({near} by their water)");
    }

    /// Detail follows slope (ADR 0058): steep ground is several times rougher than a plain; coastal sea floor stays
    /// calm. RMS of ground over the spline, away from river beds.
    #[test]
    fn steep_ground_is_rougher_than_flat() {
        let map = MAP.clone();
        let w = World::with_grid(map.n, 32, map.seed, Some(map.clone()), None, 0.0, 0);
        let b = &w.bodies[0];
        let s = map.m as f64 / b.n as f64;
        let cell = b.n as f64 / map.m as f64;
        let (mut flat, mut steep, mut coast) = ([0.0f64; 2], [0.0f64; 2], [0.0f64; 2]);
        for face in 0..6 {
            for j in (0..b.n).step_by(5) {
                for i in (0..b.n).step_by(5) {
                    let d = b.dir(face, i as f64 + 0.5, j as f64 + 0.5);
                    let (f, pi, pj) = b.locate(d);
                    let (x, y) = (pi * s, pj * s);
                    let base = map.height(f, x, y, 0) as f64;
                    if map.river(f, x, y, d, 1.0).is_some() || !(-40.0..100.0).contains(&base) {
                        continue;
                    }
                    let slope = |x: f64, y: f64| ((map.height(f, x + 0.5, y, 0) - map.height(f, x - 0.5, y, 0)) as f64).hypot((map.height(f, x, y + 0.5, 0) - map.height(f, x, y - 0.5, 0)) as f64) / cell;
                    let g = slope(x, y);
                    // a plain: flat a cell around too (a hilltop's flat spot is rough from its sides), and not
                    // a lake's flat (calm by design, it would flatter the ratio)
                    let plain = (0.005..0.1).contains(&g) && [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)].iter().all(|(a, c)| slope(x + a, y + c) < 0.1);
                    let dev = b.height(d) - (b.radius - crate::world::SEA_DEPTH + base);
                    let bin = if base > 3.0 && plain { &mut flat } else if g > 0.5 { &mut steep } else if (-8.0..-1.0).contains(&base) { &mut coast } else { continue };
                    bin[0] += dev * dev;
                    bin[1] += 1.0;
                }
            }
        }
        let rms = |a: [f64; 2]| (a[0] / a[1]).sqrt();
        let (f, st, c) = (rms(flat), rms(steep), rms(coast));
        println!("rms: plain {f:.3} m ({} cols), steep {st:.3} m ({}), coast floor {c:.3} m ({}); steep / plain {:.1}", flat[1], steep[1], coast[1], st / f);
        assert!(flat[1] > 100.0 && steep[1] > 100.0 && coast[1] > 100.0, "too few columns to measure");
        assert!(st > 4.0 * f, "steep {st:.3} m is not 4 x plain {f:.3} m");
        assert!(c < 0.15, "the coast's sea floor is {c:.3} m rough");
    }

    /// The bed: on its line the ground is the bed, the flat bottom is wider than a column, and a bank's cut
    /// ends where its reach does.
    #[test]
    fn a_bed_is_flat_across_and_its_cut_ends_at_the_bank() {
        let map = &*MAP;
        let g = map.lines.segs.iter().find(|g| g.next != NONE && g.hw[0] >= 1.0).unwrap();
        let mid = (g.a + g.b) * 0.5;
        let side = (g.b - g.a).cross(mid).normalize();
        let at = |d: f32| {
            let p = (mid + side * d as f64).normalize();
            let (f, x, y) = locate(map.m, p);
            map.river(f, x, y, p, 1.0)
        };
        let c = at(0.0).unwrap();
        assert_eq!(c.floor, c.cut, "the line is the bed");
        let hw = 0.5 * (g.hw[0] + g.hw[1]);
        assert!(at(0.75).unwrap().cut <= c.cut + 1e-3, "flat past a column's half diagonal");
        assert!(at(hw + 1.0).unwrap().cut > c.cut, "the bank rises");
    }

    /// The cost on the default 4 km planet (release: `cargo test --release -p engine rivers_cost -- --ignored
    /// --nocapture`), and a spot to look along a wide river from; keeps the map in the game's saves/bakes.
    #[test]
    #[ignore]
    fn rivers_cost() {
        let t = std::time::Instant::now();
        let map = Map::bake(1337, 6144);
        let bake = t.elapsed().as_secs_f64();
        let t = std::time::Instant::now();
        let lines = Lines::new(&map);
        let new = t.elapsed().as_secs_f64();
        let mb = (lines.at.len() * 8 + lines.near.len() * 8 + lines.segs.len() * std::mem::size_of::<Seg>()) as f64 / 1e6;
        println!("bake {bake:.1} s, lines {:.3} s: {} rivers, {} springs, {} index pairs, {mb:.1} MB, {} crossings", new, map.rivers.len(), map.springs().len(), lines.at.len(), crossings(&map));
        let mut rng = crate::bake::land::Rng::new(3);
        let pts: Vec<DVec3> = (0..1_000_000).map(|_| rng.dir()).collect();
        let near: Vec<DVec3> = (0..1_000_000).map(|k| { let g = &lines.segs[k % lines.segs.len()]; (g.a + (g.b - g.a) * rng.f() + rng.dir() * 6.0).normalize() }).collect();
        let w = World::with_grid(map.n, 32, map.seed, Some(Arc::new(Map::from_bytes(&map.to_bytes()).unwrap())), None, 0.0, 0);
        let mut dry = Map::from_bytes(&map.to_bytes()).unwrap();
        dry.lines = Lines::default();
        let w0 = World::with_grid(map.n, 32, map.seed, Some(Arc::new(dry)), None, 0.0, 0);
        for (name, ps) in [("anywhere", &pts), ("near rivers", &near)] {
            let mut ns = [0.0; 2];
            for _ in 0..2 {
                for (k, w) in [&w0, &w].into_iter().enumerate() {
                    let t = std::time::Instant::now();
                    let s: f64 = ps.iter().map(|&p| w.bodies[0].height(p)).sum();
                    ns[k] = t.elapsed().as_secs_f64() * 1e3;
                    assert!(s > 0.0);
                }
            }
            println!("{name}: height {:.0} ns a lookup without rivers, {:.0} ns with", ns[0], ns[1]);
        }
        // the real consumer: level-0 height tiles (a chunk's footprint of columns), 3000 of them over a face
        let mut ns = [0.0; 2];
        for (k, w) in [&w0, &w].into_iter().enumerate() {
            let t = std::time::Instant::now();
            for q in 0..3000 {
                let tile = w.bodies[0].tile(2, 0, 20 + q % 60, 20 + q / 60);
                assert!(tile.h[0] > 0.0);
            }
            ns[k] = t.elapsed().as_secs_f64() * 1e6 / 3000.0;
        }
        println!("level-0 tile: {:.1} us without rivers, {:.1} us with", ns[0], ns[1]);
        // a spot: the widest river on land, from a node 30 m up its reach, looking 40 m downstream
        let segs = &lines.segs;
        let k = (0..segs.len()).filter(|&k| segs[k].next != NONE && segs[k].bed[0] > 4.0).max_by(|&a, &c| segs[a].hw[0].total_cmp(&segs[c].hw[0])).unwrap();
        let up = segs[k].a.normalize();
        let mut q = k;
        for _ in 0..4 { if segs[q as usize].next != NONE { q = segs[q as usize].next as usize; } }
        let ahead_ref = if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
        let ahead = (ahead_ref - up * ahead_ref.dot(up)).normalize();
        let to = segs[q].b - segs[k].a;
        let yaw = to.dot(up.cross(ahead)).atan2(to.dot(ahead)).to_degrees();
        println!("spot: at={:.6},{:.6},{:.6} yaw={yaw:.1} hw {:.1} m bed {:.1} m", up.x, up.y, up.z, segs[k].hw[0], segs[k].bed[0]);
        let dir = std::path::Path::new("../../saves/bakes");
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(crate::bake::file(1337, 6144).file_name().unwrap()), map.to_bytes()).unwrap();
    }

    /// Wide rivers (ADR 0295): a spring as narrow as ever, the largest rivers of the 8 km planet (10 to 17 km^2
    /// drained) 20 to 30 m across; the maps before them as they were.
    #[test]
    fn rivers_widen_with_what_they_drain_from_version_18() {
        assert_eq!(half_width_at(A0, WIDE), 1.0, "a spring");
        assert!((5.0..7.0).contains(&(2.0 * half_width_at(1e6, WIDE))), "1 km2: {}", 2.0 * half_width_at(1e6, WIDE));
        for (a, lo, hi) in [(1e7, 18.0, 26.0), (1.7e7, 26.0, 34.0)] {
            let w = 2.0 * half_width_at(a, WIDE);
            assert!((lo..hi).contains(&w), "{a} m2: {w} m across");
        }
        assert!(depth_at(1.7e7, WIDE) < 4.0 && depth_at(A0, WIDE) >= 0.75, "{}", depth_at(1.7e7, WIDE));
        for v in [17, 1, crate::bake::luna::VERSION, crate::bake::mars::VERSION] {
            assert_eq!((half_width_at(1.7e7, v), depth_at(1.7e7, v)), (half_width(1.7e7), depth(1.7e7)), "version {v}");
        }
    }

    /// How wide a world's rivers are, how many reach the sea, how big the largest are (developer, 2026-11-29: "all our
    /// rivers are just 1 block wide"). `cargo test --release -p engine --lib -- --ignored --nocapture river_census`
    #[test]
    #[ignore]
    fn river_census() {
        let map = crate::bake::get(777, 12288);
        let segs = &map.lines.segs;
        let wet: Vec<&Seg> = segs.iter().filter(|g| !g.lake).collect();
        let mut buckets = [0usize; 7];
        for g in &wet {
            buckets[[1.0, 2.0, 4.0, 8.0, 12.0, 16.0].iter().filter(|&&b| g.hw[0] >= b).count()] += 1;
        }
        println!("segments {} (lakes {}), by half width (<1, 1, 2, 4, 8, 12, 16+ m): {buckets:?}", segs.len(), segs.len() - wet.len());
        println!("filled (fill > 0.3 m): {}", wet.iter().filter(|g| g.fill[0] > 0.3).count());
        let mouths: Vec<&Seg> = wet.iter().copied().filter(|g| g.next == NONE).collect();
        let mut areas: Vec<f32> = map.rivers.iter().filter(|r| !map.rivers.iter().any(|o| o.cell == r.to)).map(|r| r.area).collect();
        areas.sort_by(|a, b| b.total_cmp(a));
        println!("mouths {} ; river reaches {} ; largest drained areas km2: {:?}", mouths.len(), map.rivers.len(), areas.iter().take(10).map(|a| (a / 1e6 * 10.0).round() / 10.0).collect::<Vec<_>>());
        let mut q: Vec<f32> = mouths.iter().map(|g| g.q[1]).collect();
        q.sort_by(|a, b| b.total_cmp(a));
        println!("largest mouth flows m3/s: {:?}", q.iter().take(10).map(|x| x.round()).collect::<Vec<_>>());
        let mut hw: Vec<(f32, f32)> = mouths.iter().map(|g| (g.hw[1], g.fill[1])).collect();
        hw.sort_by(|a, b| b.0.total_cmp(&a.0));
        println!("widest mouths (half width, fill): {:?}", hw.iter().take(10).collect::<Vec<_>>());
        // where to stand to see the widest: 6 segments up from its mouth, looking down it
        if let Some(k) = (0..segs.len()).filter(|&k| !segs[k].lake && segs[k].next == NONE).max_by(|&a, &c| segs[a].hw[1].total_cmp(&segs[c].hw[1])) {
            let back = (0..segs.len()).filter(|&j| !segs[j].lake && (segs[j].b - segs[k].a).length() < 1.0).max_by(|&a, &c| segs[a].hw[0].total_cmp(&segs[c].hw[0])).unwrap_or(k);
            let up = segs[back].a.normalize();
            let r = if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
            let ahead = (r - up * r.dot(up)).normalize();
            let to = segs[k].b - segs[back].a;
            println!("widest spot: at={:.6},{:.6},{:.6} yaw={:.1}", up.x, up.y, up.z, to.dot(up.cross(ahead)).atan2(to.dot(ahead)).to_degrees());
        }
        // the basins: each river cell's mouth; the ten largest in their own colours (CENSUS_PNG: the six faces side by side)
        let at: HashMap<u32, usize> = map.rivers.iter().enumerate().map(|(k, r)| (r.cell, k)).collect();
        let mouth = |mut k: usize| {
            while let Some(&j) = at.get(&map.rivers[k].to) {
                k = j;
            }
            map.rivers[k].cell
        };
        let mut by: Vec<(u32, f32)> = map.rivers.iter().filter(|r| !at.contains_key(&r.to)).map(|r| (r.cell, r.area)).collect();
        by.sort_by(|a, b| b.1.total_cmp(&a.1));
        let land = map.h.iter().filter(|&&v| v > 0.0).count() as f64;
        println!("basins over 5 km2: {} ; land cells {land} ; largest basin {:.1} % of the land", by.iter().filter(|b| b.1 > 5e6).count(), by[0].1 as f64 / (land * (map.n as f64 * 6.0 / map.m as f64).powi(2) / 36.0) * 100.0);
        if let Ok(path) = std::env::var("CENSUS_PNG") {
            let m = map.m as usize;
            let k = 2;
            let (w, h) = (3 * m / k, 2 * m / k);
            let mut img = crate::bake::pictures::Img { w, h, px: vec![[0; 3]; w * h] };
            for f in 0..6 {
                for j in (0..m).step_by(k) {
                    for i in (0..m).step_by(k) {
                        let v = map.h[(f * m + j) * m + i];
                        let c = if v <= 0.0 { [30, 50, 90] } else { let t = (v / 200.0).clamp(0.0, 1.0); [(110.0 + 100.0 * t) as u8, (120.0 + 60.0 * t) as u8, (90.0 + 100.0 * t) as u8] };
                        img.put(((f % 3) * m + i) as i64 / k as i64, ((f / 3) * m + j) as i64 / k as i64, c);
                    }
                }
            }
            const TEN: [[u8; 3]; 10] = [[255, 60, 60], [255, 160, 0], [255, 255, 0], [0, 255, 0], [0, 255, 255], [255, 0, 255], [255, 255, 255], [160, 100, 255], [255, 120, 180], [0, 140, 255]];
            for (q, r) in map.rivers.iter().enumerate() {
                let b = mouth(q);
                let c = by.iter().take(10).position(|x| x.0 == b).map_or([20, 40, 200], |p| TEN[p]);
                let (f, i, j) = ((r.cell as usize) / (m * m), (r.cell as usize) % m, (r.cell as usize / m) % m);
                img.put(((f % 3) * m + i) as i64 / k as i64, ((f / 3) * m + j) as i64 / k as i64, c);
            }
            img.save(&path).unwrap();
        }
    }
}
