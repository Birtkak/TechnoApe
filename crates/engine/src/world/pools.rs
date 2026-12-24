//! Small lakes on the floors of the home's caves, from generation `CAVE_LAKES` on: a pit dug where a cave's floor is level,
//! full of still water to just under the floor round it. Every side and the bottom is rock, so the water lies at rest as
//! generated: the server stores and steps nothing until somebody digs into it.
use super::{mix, unit, Body, FxMap, Melt, CS};
use crate::caves::CAVES;
use crate::fluids::WATER;
use crate::liquid::U;
use glam::IVec3;
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The deepest pit, layers.
const DEEP: i32 = 4;
/// A lake's reach from its middle, columns: least and most.
const REACH: [f32; 2] = [4.5, 11.0];
/// The fewest columns that make a lake.
const LEAST: usize = 14;
/// How much rock is left over the cave's roof, layers.
const ROOF: i32 = 4;
/// Under melted ground a lake nearer than this to the top boils away, layers.
const MELT_DEEP: i32 = 8;
/// Columns tried a footprint.
const TRIES: usize = 6;
/// The water stands this far under the floor round it, `liquid::U`.
const UNDER: i64 = U / 8;

/// A lake as found: its columns with their pits' floors, and the layer its banks' floor is.
struct Pool {
    face: u8,
    level: i32,
    cols: BTreeMap<(i32, i32), i32>,
}

/// A body's cave lakes by level-0 footprint.
#[derive(Default)]
pub(super) struct Pools {
    /// Each footprint's columns (di + dj CS, sorted), the pit's floor and the lake it is of.
    cols: FxMap<(u8, i32, i32), Vec<(u16, i32, u32)>>,
    lakes: Vec<Pool>,
    /// Which lakes lost their water with the ground over them, as asked at this scar epoch and count of melts (`drained`).
    drained: std::sync::Mutex<(u64, usize, FxMap<u32, bool>)>,
    /// The layers [lo, hi) dug in or a column beside each footprint: a chunk there looks at its cells (`generate`).
    dug: FxMap<(u8, i32, i32), (i32, i32)>,
}

const SIDES: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

fn hash(seed: u64, face: u8, p: IVec3) -> u64 {
    [p.x, p.y, p.z].iter().fold(mix(seed ^ (face as u64) << 40), |h, &v| mix(h ^ v as u32 as u64))
}

impl Body {
    /// The body with the lakes dug in its caves, last of all: its map, caves and monolith are in.
    pub(super) fn with_pools(mut self) -> Self {
        let Some(seed) = self.baked_seed().filter(|_| !self.flat()) else { return self };
        let mut feet: Vec<_> = self.cave_cols.keys().copied().collect();
        feet.sort_unstable();
        let found: Vec<Pool> = feet.par_iter().with_min_len(16).filter_map(|&(f, x, y)| self.pool_in(seed ^ 0x1a_ce5, f, x, y)).collect();
        let mut pools = Pools::default();
        // one at a time, in order: a lake that would touch an earlier one is not dug (their waters stand at two heights)
        let mut taken: BTreeSet<(u8, i32, i32)> = BTreeSet::new();
        for p in found {
            let rim = |&(i, j): &(i32, i32)| SIDES.iter().map(move |s| (i + s.0, j + s.1)).chain([(i, j)]);
            if p.cols.keys().flat_map(rim).any(|(i, j)| taken.contains(&(p.face, i, j))) {
                continue;
            }
            let id = pools.lakes.len() as u32;
            for (&(i, j), &lo) in &p.cols {
                taken.insert((p.face, i, j));
                let foot = |i: i32, j: i32| (p.face, i.div_euclid(CS), j.div_euclid(CS));
                let k = foot(i, j);
                let col = (i - k.1 * CS + (j - k.2 * CS) * CS) as u16;
                pools.cols.entry(k).or_default().push((col, lo, id));
                self.cave_cols.get_mut(&k).unwrap().dig(col, lo, p.level);
                for (a, b) in [(-1, -1), (-1, 1), (1, -1), (1, 1)] {
                    let z = pools.dug.entry(foot(i + a, j + b)).or_insert((lo, p.level));
                    *z = (z.0.min(lo), z.1.max(p.level));
                }
            }
            pools.lakes.push(p);
        }
        pools.cols.values_mut().for_each(|v| v.sort_unstable());
        self.pools = pools;
        // (what grows was asked for while the caves were dry)
        self.tiles.grottos.lock().unwrap().clear();
        self.tiles.grown.lock().unwrap().clear();
        self
    }

    /// The lake of the caves under footprint (x, y), if one fits.
    fn pool_in(&self, seed: u64, face: u8, x: i32, y: i32) -> Option<Pool> {
        let r = hash(seed, face, IVec3::new(x, y, 0));
        let most = CAVES.kinds.iter().map(|k| k.lake).fold(0.0, f64::max) as f32;
        if unit(r) >= most {
            return None;
        }
        let mut on: Vec<(u64, IVec3)> = self.cave_columns(face, x, y).into_iter().map(|c| (hash(r, face, c), c)).collect();
        on.sort_unstable_by_key(|c| c.0);
        on.into_iter().take(TRIES).find_map(|(h, c)| {
            let spans = self.col_caves(face, c.x, c.y);
            let (lo, hi) = spans[(h >> 8) as usize % spans.len()];
            // by the kind of cave it is
            let ball = self.tile_caves(face, x, y).find(|b| b.span(c.x, c.y).is_some_and(|s| s.0 < hi && s.1 > lo))?;
            let share = CAVES.kinds.get(ball.kind as usize).map_or(0.0, |k| k.lake) as f32;
            if unit(r) >= share {
                return None;
            }
            self.pool_at(h, face, c.x, c.y, lo)
        })
    }

    /// The span of column (i, j) a lake with its banks' floor at `level` can lie in: its floor there or a step over it, room
    /// over the water, rock over the roof and under the pit.
    fn pool_span(&self, face: u8, i: i32, j: i32, level: i32) -> Option<(i32, i32)> {
        let edge = 8..self.n - 8;
        if !edge.contains(&i) || !edge.contains(&j) {
            return None;
        }
        let spans = self.col_caves(face, i, j);
        let s = *spans.iter().find(|s| (level..=level + 1).contains(&s.0))?;
        let clear = s.1 - s.0 >= 2 && spans.iter().all(|o| o.0 >= level || o.1 < level - DEEP);
        (clear && s.1 + ROOF <= self.first_air(self.col_height(face, i, j)) && self.lava_col(face, i, j).is_empty()).then_some(s)
    }

    /// Whether column (i, j) of `face` holds back a lake whose banks' floor is `level`: rock at the water's height.
    fn banks(&self, face: u8, i: i32, j: i32, level: i32) -> bool {
        !self.col_caves(face, i, j).iter().any(|s| (s.0..s.1).contains(&(level - 1))) && self.first_air(self.col_height(face, i, j)) > level && self.lava_col(face, i, j).is_empty()
    }

    fn pool_at(&self, h: u64, face: u8, i0: i32, j0: i32, level: i32) -> Option<Pool> {
        if level <= DEEP + 1 {
            return None;
        }
        // the level floor round the middle, its rim ragged
        let reach = REACH[0] + (REACH[1] - REACH[0]) * unit(mix(h));
        let near = |i: i32, j: i32| {
            let r = reach - 1.6 * unit(hash(h, face, IVec3::new(i.div_euclid(2), j.div_euclid(2), 1)));
            ((i - i0).pow(2) + (j - j0).pow(2)) as f32 <= r * r
        };
        let mut cols: BTreeMap<(i32, i32), i32> = BTreeMap::new();
        let mut seen: BTreeSet<(i32, i32)> = [(i0, j0)].into_iter().collect();
        let mut next = VecDeque::from([(i0, j0)]);
        while let Some((i, j)) = next.pop_front() {
            if !near(i, j) || self.pool_span(face, i, j, level).is_none() {
                continue;
            }
            cols.insert((i, j), 0);
            next.extend(SIDES.iter().map(|s| (i + s.0, j + s.1)).filter(|&c| seen.insert(c)));
        }
        // a column beside a drop lets the water out: it stays dry, and so may the next one be a bank in turn
        let leaks: Vec<(i32, i32)> = cols.keys().copied().filter(|&(i, j)| SIDES.iter().any(|s| !cols.contains_key(&(i + s.0, j + s.1)) && !self.banks(face, i + s.0, j + s.1, level))).collect();
        leaks.iter().for_each(|c| {
            cols.remove(c);
        });
        if cols.len() < LEAST {
            return None;
        }
        // deeper by the way to the bank
        let mut next: VecDeque<((i32, i32), i32)> = cols.keys().filter(|c| SIDES.iter().any(|s| !cols.contains_key(&(c.0 + s.0, c.1 + s.1)))).map(|&c| (c, 1)).collect();
        while let Some(((i, j), d)) = next.pop_front() {
            let Some(at) = cols.get_mut(&(i, j)).filter(|at| **at == 0) else { continue };
            *at = d;
            next.extend(SIDES.iter().map(|s| ((i + s.0, j + s.1), d + 1)));
        }
        cols.values_mut().for_each(|d| *d = level - (*d + 1).div_euclid(2).min(DEEP));
        Some(Pool { face, level, cols })
    }

    /// The lake in a cave of column (i, j) of `face`: its pit's floor and its banks'.
    pub fn pool(&self, face: u8, i: i32, j: i32) -> Option<(i32, i32)> {
        self.pool_of(face, i, j).map(|(lo, id)| (lo, self.pools.lakes[id as usize].level))
    }
    fn pool_of(&self, face: u8, i: i32, j: i32) -> Option<(i32, u32)> {
        let (x, y) = (i.div_euclid(CS), j.div_euclid(CS));
        let v = self.pools.cols.get(&(face, x, y))?;
        let k = (i - x * CS + (j - y * CS) * CS) as u16;
        v.binary_search_by_key(&k, |c| c.0).ok().map(|n| (v[n].1, v[n].2))
    }
    /// Whether lake `id` lost its water: an impact cut the rock over some of it, or melted the ground near over it. The whole
    /// lake at once, so no wall of water is left standing at the crater's rim.
    fn drained(&self, id: u32) -> bool {
        let (epoch, melts) = (self.scar_epoch(), self.melts().len());
        if epoch == 0 && melts == 0 {
            return false;
        }
        {
            let mut kept = self.pools.drained.lock().unwrap_or_else(|e| e.into_inner());
            if (kept.0, kept.1) != (epoch, melts) {
                *kept = (epoch, melts, FxMap::default());
            }
            if let Some(&d) = kept.2.get(&id) {
                return d;
            }
        }
        let p = &self.pools.lakes[id as usize];
        let over = |i: i32, j: i32| self.first_air(self.col_height(p.face, i, j)) - p.level;
        let dry = p.cols.keys().any(|&(i, j)| {
            let d = over(i, j);
            d < ROOF.min(3) || d < MELT_DEEP && {
                let up = self.dir(p.face as usize, i as f64 + 0.5, j as f64 + 0.5);
                self.melts().iter().any(|m| Melt { reach: m.end.max(m.reach), ..*m }.over(up, self.radius))
            }
        });
        let mut kept = self.pools.drained.lock().unwrap_or_else(|e| e.into_inner());
        if (kept.0, kept.1) == (epoch, melts) {
            kept.2.insert(id, dry);
        }
        dry
    }
    /// Its water as `ground_water_col` gives it.
    pub(super) fn pool_water(&self, face: u8, i: i32, j: i32) -> Vec<(i64, i64, i64, u8)> {
        let Some((lo, id)) = self.pool_of(face, i, j).filter(|p| !self.drained(p.1)) else { return Vec::new() };
        let level = self.pools.lakes[id as usize].level;
        vec![(lo as i64 * U, level as i64 * U - UNDER, 0, WATER)]
    }
    /// Whether a lake's pit reaches the layers [lo, hi) in or beside level-0 footprint (x, y).
    pub(super) fn pool_dug(&self, face: u8, x: i32, y: i32, lo: i32, hi: i32) -> bool {
        self.pools.dug.get(&(face, x, y)).is_some_and(|d| d.0 < hi && d.1 > lo)
    }
    /// How many columns hold a lake (reports, tests).
    pub fn pool_columns(&self) -> impl Iterator<Item = (u8, i32, i32, i32, i32)> + '_ {
        self.pools.cols.iter().flat_map(move |(&(f, x, y), v)| v.iter().map(move |&(k, lo, id)| (f, x * CS + k as i32 % CS, y * CS + k as i32 / CS, lo, self.pools.lakes[id as usize].level)))
    }
}
