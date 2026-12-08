//! The coarse land under the engine's air grid (ADR 0236 stage 3): the air's one `sea` term split into counted
//! stores. Per air column a ground-water store; per baked river cell a channel store; per baked lake its volume
//! over its bed, spilling over its outlet by the weir law; what is left of `Air::sea` is the sea itself.
//!
//! After each `Air::step` the land takes from the sea term what the air put there that is not the sea's: the
//! land's runoff, the rain on lakes; and gives it what the lakes evaporated. Every move is whole units
//! (4096 a m^3) in index order on one thread, so the air's ledger plus the land's stores never changes, and two runs
//! of the same steps give the same land to the unit.
//!
//! Built in `prototypes/water-cycle` (its README has the measured numbers); its pace is the air's, about 48 times
//! real, so the bake's rivers are its rest (ADR 0236 stage 3, the developer's call of 2026-11-26).
use crate::bake::air::{Air, LAYERS};
use crate::bake::grid::Grid;
use crate::bake::Map;
use crate::world::FxMap;

/// Units a cubic metre (`liquid::U` a block).
pub const U: f64 = 4096.0;
/// The share of a column's runoff that recharges its ground water; the rest runs straight to the channels
/// (weather.rs's `BASE`, the base flow's share at rest).
pub const BASE: f64 = 0.5;
/// The channels' sub-step, s: a river cell (about 8 m) holds its water 4 to 27 s at rest.
pub const DT_RIVER: f64 = 1.0;
/// Broad-crested weir, SI: Q = C B H^1.5.
const WEIR: f64 = 1.7;
/// The ground water's recession, game seconds: Dupuit's linear store S_y L^2 / (3 K b) over half a 128 m column
/// (L 64 m) in silty sand (K 1e-5 m/s, S_y 0.15, b 20 m) is 1.0e6 s real, at the calendar's pace (ADR 0190, x52.49).
/// shortcut: one aquifer everywhere, the column's rock rows (data/rocks.toml) when built.
pub const TAU_GROUND: f64 = 0.15 * 64.0 * 64.0 / (3.0 * 1e-5 * 20.0) / 52.49;

/// The store a column's open water belongs to, as `liquid::Ground::coarse` names it: river cell `seg` (`Map::rivers`'
/// order, one to a segment), its lake if the cell lies in one; else lake `reach` is of; else the sea (`liquid::SEA`).
pub fn key(map: &Map, seg: u32, reach: u32) -> u32 {
    let (nr, lines) = (map.rivers.len() as u32, &map.lines);
    if let Some(r) = map.rivers.get(seg as usize) {
        return lines.lake_of.get(&r.cell).map_or(seg, |&l| nr + l);
    }
    if reach >= lines.lake_reach && ((reach - lines.lake_reach) as usize) < lines.lake_level.len() {
        return nr + reach - lines.lake_reach;
    }
    crate::liquid::SEA
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum To {
    River(u32),
    Lake(u32),
    Sea,
}

/// The land's stores, as a save keeps them.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Default)]
pub struct State {
    pub ground: Vec<i64>,
    pub s: Vec<i64>,
    pub lakes: Vec<i64>,
    /// what the land ran into the stores the stored water owns, not yet handed (`Land::handed`)
    pub handed: Vec<(u32, i64)>,
    /// the stores the stored water owns (`Land::own`'s keys), so a loaded land does not step them before the first trade
    pub owned: Vec<u32>,
}

pub struct Lake {
    /// its cells' beds, sorted, and their prefix sums
    beds: Vec<f64>,
    pre: Vec<f64>,
    /// m^2 a cell
    pub cell_a: f64,
    pub spill: f64,
    /// where it spills and the outlet's width, m; None: no river leaves it
    pub outlet: Option<(To, f64)>,
    pub v: i64,
    pub rest: i64,
    pub cells: u32,
}

impl Lake {
    /// units of water over the beds at `level`
    pub fn vol(&self, level: f64) -> i64 {
        let k = self.beds.partition_point(|&b| b < level);
        ((level * k as f64 - self.pre[k]) * self.cell_a * U) as i64
    }
    pub fn level(&self, v: i64) -> f64 {
        let w = v as f64 / U / self.cell_a;
        // the k lowest cells wet: level = (w + sum of their beds) / k, the first k whose level stays under bed k
        let n = self.beds.len();
        for k in 1..=n {
            let l = (w + self.pre[k]) / k as f64;
            if k == n || l <= self.beds[k] {
                return l;
            }
        }
        self.beds[0]
    }
    pub fn area(&self) -> f64 {
        self.beds.len() as f64 * self.cell_a
    }
}

pub struct Land {
    /// per river cell (`Map::rivers`' order): water units, holding time s, where it goes, the bake's flow m^3/s,
    /// whether it is a channel (a cell inside a lake is the lake's)
    pub s: Vec<i64>,
    pub tau: Vec<f64>,
    pub to: Vec<To>,
    pub q_rest: Vec<f32>,
    pub channel: Vec<bool>,
    pub lakes: Vec<Lake>,
    /// per air column: ground water, units; its runoff's targets in 1/65536; its lakes and their share of its water
    pub ground: Vec<i64>,
    split: Vec<Vec<(To, u32)>>,
    lake_share: Vec<Vec<(u32, f64)>>,
    /// units each river cell let out since `clear`, and the seconds counted
    pub out: Vec<i64>,
    pub counted: f64,
    pending: Vec<i64>,
    /// The stores the stored water owns (`own`), by key (`key`: river cells, then lakes): not stepped, their store kept
    /// as it was; what the land runs into them waits in `to_stored` for the stored water to take (`handed`).
    owned: Vec<bool>,
    /// each river cell's store at the bake's rest (what generation's stored water holds of it)
    s_rest: Vec<i64>,
    to_stored: std::collections::BTreeMap<u32, i64>,
    /// the share of the land that drains to a pit of the map (no river, lake or sea below it: routed to the sea)
    pub pit_share: f64,
    frac: Vec<f64>,
}

impl Land {
    pub fn new(map: &Map, air: &Air) -> Land {
        let m = map.m;
        let r = map.radius();
        let grid = map.air.as_ref().expect("a map with a climate");
        let cells = Grid::bare(m as usize, 1.0);
        let col_of = |cell: u32| {
            let (f, i, j) = ((cell / (m * m)) as usize, (cell % m) as f64, ((cell / m) % m) as f64);
            grid.locate(cells.dir_at(f, i + 0.5, j + 0.5)) as usize
        };
        let cell_area = |cell: u32| {
            let (f, i, j) = ((cell / (m * m)) as usize, (cell % m) as f64, ((cell / m) % m) as f64);
            let (p, a, b) = (cells.dir_at(f, i, j), cells.dir_at(f, i + 1.0, j), cells.dir_at(f, i, j + 1.0));
            (a - p).cross(b - p).length() * r * r
        };
        let lines = &map.lines;
        let river_of: FxMap<u32, u32> = map.rivers.iter().enumerate().map(|(k, rv)| (rv.cell, k as u32)).collect();
        let lake_at = |cell: u32| lines.lake_of.get(&cell).copied();
        let resolve = |cell: u32| match (lake_at(cell), river_of.get(&cell)) {
            (Some(l), _) => To::Lake(l),
            (None, Some(&k)) => To::River(k),
            _ => To::Sea,
        };
        // the lakes: their cells' beds, and the outlet (the river cell in it whose receiver lies outside it, the
        // one draining most)
        let nl = lines.lake_level.len();
        let mut beds: Vec<Vec<f64>> = vec![Vec::new(); nl];
        let mut area_sum = vec![0f64; nl];
        // (in the cells' order: float sums in a hash map's order could differ by a unit between a baked map and a loaded one)
        let mut lake_cells: Vec<(u32, u32)> = lines.lake_of.iter().map(|(&c, &l)| (c, l)).collect();
        lake_cells.sort_unstable();
        for &(cell, l) in &lake_cells {
            beds[l as usize].push(map.h[cell as usize] as f64);
            area_sum[l as usize] += cell_area(cell);
        }
        // a swamp's pool (`bake::swamp`) has no river to leave by: it stands at its level, outside the cycle, and what
        // runs down to it runs on through, or it would fill for as long as the world runs
        let pool: Vec<bool> = {
            let mut p = vec![map.version >= 21; nl];
            for &(cell, l) in &lake_cells {
                p[l as usize] &= matches!(map.biome[cell as usize], crate::bake::life::SWAMP | crate::bake::life::WETLAND);
            }
            map.rivers.iter().filter_map(|rv| lake_at(rv.cell)).for_each(|l| p[l as usize] = false);
            p
        };
        let mut outlet: Vec<Option<(To, f64, f32)>> = vec![None; nl];
        let mut q_out = vec![0f32; nl];
        for (k, rv) in map.rivers.iter().enumerate() {
            if let Some(l) = lake_at(rv.cell) {
                if lake_at(rv.to) != Some(l) && outlet[l as usize].map_or(true, |o| o.2 < rv.area) {
                    outlet[l as usize] = Some((resolve(rv.to), (2.0 * lines.segs[k].hw[0] as f64).max(1.0), rv.area));
                    q_out[l as usize] = rv.flow;
                }
            }
        }
        let lakes: Vec<Lake> = (0..nl)
            .map(|l| {
                let mut b = std::mem::take(&mut beds[l]);
                b.sort_by(f64::total_cmp);
                let mut pre = vec![0.0];
                for &x in &b {
                    pre.push(pre.last().unwrap() + x);
                }
                let cell_a = area_sum[l] / b.len().max(1) as f64;
                let mut lake = Lake { cells: b.len() as u32, beds: b, pre, cell_a, spill: lines.lake_level[l] as f64, outlet: outlet[l].map(|o| (o.0, o.1)), v: 0, rest: 0 };
                lake.rest = lake.vol(lake.spill);
                // at the bake's rest a lake with an outlet stands over its spill by the weir head that passes its
                // outlet's baked flow (Q = WEIR B H^1.5), so a lake stored running is handed that head (`own`)
                let head = outlet[l].map_or(0.0, |o| (q_out[l] as f64 / (WEIR * o.1)).max(0.0).powf(2.0 / 3.0));
                lake.v = lake.vol(lake.spill + head);
                lake
            })
            .collect();
        // the channels: holding time from the bake's rest (length over Manning's speed at the rest depth)
        let nr = map.rivers.len();
        let (mut s, mut tau, mut to, mut channel) = (vec![0i64; nr], vec![0f64; nr], vec![To::Sea; nr], vec![false; nr]);
        for (k, rv) in map.rivers.iter().enumerate() {
            let g = &lines.segs[k];
            let len = (g.b - g.a).length().max(1.0);
            let (w, d) = (2.0 * g.hw[0] as f64, g.fill[0] as f64);
            let v = if d > 0.0 { rv.flow as f64 / (w * d) } else { 0.3 }.clamp(0.3, 2.0);
            tau[k] = (len / v).max(DT_RIVER);
            to[k] = resolve(rv.to);
            channel[k] = lake_at(rv.cell).is_none();
            if channel[k] {
                s[k] = (rv.flow as f64 * tau[k] * U) as i64;
            }
        }
        // a column's runoff: each map cell of its land runs down its steepest descent to the first river cell,
        // lake or sea it meets (the bake's rivers are its drainage's lines, so the hillslope between them drains to
        // them); the column hands each target its cells' share of its land
        let mg = Grid::new(m as usize, r);
        let nc = mg.n();
        const OPEN: u32 = u32::MAX;
        const PIT: u32 = u32::MAX - 1;
        // a target as a u32: river k, lake NR + l, the sea NR + NL, a pit PIT
        let (nr0, nl0) = (map.rivers.len() as u32, lines.lake_level.len() as u32);
        let sea_t = nr0 + nl0;
        let mut tgt = vec![OPEN; nc];
        for (k, rv) in map.rivers.iter().enumerate() {
            tgt[rv.cell as usize] = k as u32;
        }
        for (&cell, &l) in lines.lake_of.iter().filter(|x| !pool[*x.1 as usize]) {
            tgt[cell as usize] = nr0 + l;
        }
        for c in 0..nc {
            if tgt[c] == OPEN && map.h[c] < 0.0 {
                tgt[c] = sea_t;
            }
        }
        // a pit of the 8 m heights fills and spills over its lowest neighbour not yet on the path (the bake's
        // drainage was filled the same way); a path that runs out of new cells ends in a pit
        let mut path = Vec::new();
        let mut on = vec![0u32; nc];
        for c0 in 0..nc as u32 {
            let mut c = c0;
            let stamp = c0 + 1;
            while tgt[c as usize] == OPEN {
                path.push(c);
                on[c as usize] = stamp;
                let h = map.h[c as usize];
                let low = |d: &u32| on[*d as usize] != stamp;
                let down = mg.around(c).filter(|&d| map.h[d as usize] < h).min_by(|&a, &b| map.h[a as usize].total_cmp(&map.h[b as usize]));
                let next = down.filter(low).or_else(|| mg.around(c).filter(low).min_by(|&a, &b| map.h[a as usize].total_cmp(&map.h[b as usize])));
                match next {
                    Some(d) if path.len() < 20_000 => c = d,
                    _ => {
                        tgt[c as usize] = PIT;
                        break;
                    }
                }
            }
            let t = tgt[c as usize];
            for x in path.drain(..) {
                tgt[x as usize] = t;
            }
        }
        let n = air.n;
        let mut per: Vec<std::collections::BTreeMap<u32, f64>> = vec![Default::default(); n];
        let mut col_land = vec![0f64; n];
        let (mut pit_a, mut land_a) = (0f64, 0f64);
        for c in 0..nc as u32 {
            let t = tgt[c as usize];
            if t == sea_t && map.h[c as usize] < 0.0 || (t >= nr0 && t < sea_t && lines.lake_of.contains_key(&c)) {
                continue; // the sea and lakes themselves: water in the air's share
            }
            let a = mg.area(c) as f64;
            let col = grid.locate(mg.d(c)) as usize;
            col_land[col] += a;
            land_a += a;
            if t == PIT {
                pit_a += a;
            } else if t != sea_t {
                *per[col].entry(t).or_default() += a;
            }
        }
        let split = per
            .into_iter()
            .enumerate()
            .map(|(c, rs)| {
                let land = col_land[c].max(1.0);
                rs.into_iter()
                    .map(|(t, a)| {
                        let to = if t < nr0 {
                            if lake_at(map.rivers[t as usize].cell).is_some() { To::Lake(lake_at(map.rivers[t as usize].cell).unwrap()) } else { To::River(t) }
                        } else {
                            To::Lake(t - nr0)
                        };
                        (to, ((a / land).min(1.0) * 65536.0) as u32)
                    })
                    .filter(|x| x.1 > 0)
                    .collect()
            })
            .collect();
        let pit_share = pit_a / land_a.max(1.0);
        let mut lake_in_col: Vec<FxMap<u32, f64>> = vec![FxMap::default(); n];
        for &(cell, l) in lake_cells.iter().filter(|x| !pool[x.1 as usize]) {
            *lake_in_col[col_of(cell)].entry(l).or_default() += cell_area(cell);
        }
        let lake_share = lake_in_col
            .into_iter()
            .enumerate()
            .map(|(c, ls)| {
                let wa = (air.area[c] as f64 * air.water[c] as f64).max(1.0);
                let mut v: Vec<(u32, f64)> = ls.into_iter().map(|(l, a)| (l, (a / wa).min(1.0))).collect();
                v.sort_by_key(|x| x.0);
                v
            })
            .collect();
        // the ground water at the rest of the bake's recharge: the column's share of BASE of its rain less evaporation
        let p = &air.p;
        let clim = map.climate.as_ref().unwrap();
        let ground = (0..n)
            .map(|c| {
                let land = air.area[c] as f64 * (1.0 - air.water[c] as f64).max(0.0);
                let temp = clim.theta[c] - p.cool(clim.ground[c]);
                let mm_day = (clim.rain[c] - 0.02 * temp.max(0.0)).max(0.1 * clim.rain[c]) as f64;
                let per_s = mm_day * 1e-3 * land / crate::bake::air::DAY;
                (BASE * per_s * TAU_GROUND * U) as i64
            })
            .collect();
        let frac = tau.iter().map(|&t| 1.0 - (-DT_RIVER / t).exp()).collect();
        let owned = vec![false; nr + nl];
        let s_rest = s.clone();
        Land { s_rest, s, tau, to, q_rest: map.rivers.iter().map(|r| r.flow).collect(), channel, lakes, ground, split, lake_share, out: vec![0; nr], counted: 0.0, pit_share, pending: vec![0; nr], owned, to_stored: Default::default(), frac }
    }

    /// The share of each column's land its rivers and lakes drain, summed over the planet: (drained, land), m^2.
    pub fn drained(&self, air: &Air) -> (f64, f64) {
        (0..air.n).fold((0.0, 0.0), |(d, l), c| {
            let land = air.area[c] as f64 * (1.0 - air.water[c] as f64).max(0.0);
            (d + land * self.split[c].iter().map(|x| x.1 as f64).sum::<f64>() / 65536.0, l + land)
        })
    }
    /// Every unit the land holds, what waits for the stored water among it.
    pub fn held(&self) -> i128 {
        self.s.iter().map(|&x| x as i128).sum::<i128>()
            + self.lakes.iter().map(|l| l.v as i128).sum::<i128>()
            + self.ground.iter().map(|&x| x as i128).sum::<i128>()
            + self.to_stored.values().map(|&x| x as i128).sum::<i128>()
    }

    /// The stores the stored water owns from now (keys, `key`): every other is the land's again. A store it takes
    /// hands it what it holds over its rest (generation's stored water is the rest; negative: what it lacks, owed back),
    /// so a lake stored running stands at the head its inflow gives it; it keeps the rest until it is the land's again.
    pub fn own(&mut self, keys: &[u32]) {
        let was = std::mem::replace(&mut self.owned, vec![false; self.to.len() + self.lakes.len()]);
        let nr = self.s.len();
        for &k in keys {
            let k = k as usize;
            if k >= self.owned.len() {
                continue;
            }
            self.owned[k] = true;
            if !was[k] {
                let x = if k < nr {
                    std::mem::replace(&mut self.s[k], self.s_rest[k]) - self.s_rest[k]
                } else {
                    let l = &mut self.lakes[k - nr];
                    std::mem::replace(&mut l.v, l.rest) - l.rest
                };
                if x != 0 {
                    *self.to_stored.entry(k as u32).or_default() += x;
                }
            }
        }
    }
    /// What the land ran into the stores the stored water owns since the last call, by key: out of the land.
    pub fn handed(&mut self) -> std::collections::BTreeMap<u32, i64> {
        std::mem::take(&mut self.to_stored)
    }
    /// Units the stored water gave store `key` (negative: took from it), into it, the sea's into the air's sea term.
    /// Water given to a store the stored water owns has left the stored region at its edge: it goes on down to the
    /// first store the land steps (kept for the stored water, `handed`, only where that way ends in owned stores, as a
    /// lake without an outlet).
    pub fn take_in(&mut self, air: &mut Air, mut key: u32, x: i64) {
        let nr = self.s.len() as u32;
        for _ in 0..self.owned.len() {
            if self.owned.get(key as usize) != Some(&true) {
                break;
            }
            let down = if key < nr { Some(self.to[key as usize]) } else { self.lakes[(key - nr) as usize].outlet.map(|o| o.0) };
            match down {
                Some(t) => key = self.key_of(t).unwrap_or(crate::liquid::SEA),
                None => break,
            }
        }
        if self.owned.get(key as usize) == Some(&true) {
            *self.to_stored.entry(key).or_default() += x;
        } else if key < nr {
            self.s[key as usize] += x;
        } else if let Some(l) = self.lakes.get_mut((key - nr) as usize) {
            l.v += x;
        } else {
            air.sea += x;
        }
    }
    fn key_of(&self, to: To) -> Option<u32> {
        match to {
            To::River(k) => Some(k),
            To::Lake(l) => Some(self.s.len() as u32 + l),
            To::Sea => None,
        }
    }

    pub fn clear(&mut self) {
        self.out.iter_mut().for_each(|x| *x = 0);
        self.counted = 0.0;
    }

    /// Each river cell's mean flow since `clear`, m^3/s (`Map::rivers`' order; 0 for a cell inside a lake).
    pub fn flows(&self) -> Vec<f32> {
        self.out.iter().map(|&x| (x as f64 / U / self.counted.max(1e-9)) as f32).collect()
    }

    /// What a save keeps: the stores, which every other field follows from the map.
    pub fn state(&self) -> State {
        State { ground: self.ground.clone(), s: self.s.clone(), lakes: self.lakes.iter().map(|l| l.v).collect(), handed: self.to_stored.iter().map(|(&k, &x)| (k, x)).collect(), owned: (0..self.owned.len() as u32).filter(|&k| self.owned[k as usize]).collect() }
    }
    /// The stores of a save made on the same map; refused when its sizes are another map's.
    pub fn restore(&mut self, st: &State) -> Result<(), String> {
        if st.ground.len() != self.ground.len() || st.s.len() != self.s.len() || st.lakes.len() != self.lakes.len() || st.owned.iter().any(|&k| k as usize >= self.owned.len()) || st.handed.iter().any(|&(k, _)| k as usize >= self.owned.len()) {
            return Err(format!("the land's state is for another map: {} columns, {} river cells, {} lakes", st.ground.len(), st.s.len(), st.lakes.len()));
        }
        self.ground.clone_from(&st.ground);
        self.s.clone_from(&st.s);
        for (l, &v) in self.lakes.iter_mut().zip(&st.lakes) {
            l.v = v;
        }
        self.to_stored = st.handed.iter().copied().collect();
        self.owned.iter_mut().for_each(|o| *o = false);
        for &k in &st.owned {
            self.owned[k as usize] = true;
        }
        Ok(())
    }
    /// FNV of the stores: the soak's state hash.
    pub fn hash(&self) -> u64 {
        let mut h = crate::world::FNV0;
        for v in self.ground.iter().chain(&self.s).chain(self.lakes.iter().map(|l| &l.v)).chain(self.to_stored.values()) {
            h = crate::world::fnv(h, &v.to_le_bytes());
        }
        h
    }

    fn give(&mut self, air: &mut Air, to: To, x: i64) {
        if let Some(k) = self.key_of(to).filter(|&k| self.owned[k as usize]) {
            *self.to_stored.entry(k).or_default() += x;
            return;
        }
        match to {
            To::River(k) => self.pending[k as usize] += x,
            To::Lake(l) => self.lakes[l as usize].v += x,
            To::Sea => air.sea += x,
        }
    }

    /// One air step of `dt` s has just run, the sea term `sea_before` before it: take the land's water out of the
    /// sea term, then step the channels and lakes.
    pub fn step(&mut self, air: &mut Air, sea_before: i64, dt: f64) {
        let n = air.n;
        // the air's water over the step, by its own rule: rain on the column's water share, the runoff, and
        // (what is left of the sea's change) evaporation from open water
        let mut rain_w = vec![0i64; n];
        let mut rain_total = 0i64;
        let mut run_total = 0i64;
        for c in 0..n {
            let rain = air.fell[c] as i64;
            let w = air.water[c];
            rain_w[c] = rain - (rain as f64 * (1.0 - w) as f64) as i64;
            rain_total += rain_w[c];
            run_total += air.runoff[c] as i64;
        }
        let evap_total = (rain_total + run_total - (air.sea - sea_before)).max(0);
        // its share by column, as the air weighs it: toward saturation at the ground's temperature, faster in wind
        let p = air.p.clone();
        let weight: Vec<f64> = (0..n)
            .map(|c| {
                if air.water[c] <= 0.0 {
                    return 0.0;
                }
                let t = (air.tg[c] - p.lapse * air.ground[c].max(0.0)).clamp(-60.0, 50.0);
                let sat = p.sat0 as f64 * (p.sat_k * t).exp() as f64 * p.tops[0] as f64 * air.area[c] as f64 / (1.0e6 / 4096.0);
                let deficit = (sat - air.vap[c * LAYERS] as f64).max(0.0);
                let (e, nn) = air.surface_wind(c);
                deficit * (1.0 + p.evap_wind as f64 * (e as f64).hypot(nn as f64)) * air.water[c] as f64
            })
            .collect();
        let wsum: f64 = weight.iter().sum::<f64>().max(1e-30);
        for c in 0..n {
            if self.lake_share[c].is_empty() {
                continue;
            }
            let e_c = evap_total as f64 * weight[c] / wsum;
            for i in 0..self.lake_share[c].len() {
                let (l, share) = self.lake_share[c][i];
                let rain = (rain_w[c] as f64 * share) as i64;
                let want = (e_c * share) as i64;
                air.sea -= rain;
                self.give(air, To::Lake(l), rain);
                // (a lake dry under its column's evaporation evaporates only what it has; one the stored water owns
                // holds its rest here, its water is the stored water's)
                if self.owned[self.s.len() + l as usize] {
                    continue;
                }
                let lake = &mut self.lakes[l as usize];
                let evap = want.min(lake.v.max(0));
                lake.v -= evap;
                air.sea += evap;
            }
        }
        // the runoff: BASE of it recharges the ground water, the rest and the ground's recession run to the channels
        let fg = 1.0 - (-dt / TAU_GROUND).exp();
        for c in 0..n {
            let r = air.runoff[c] as i64;
            air.sea -= r;
            let g = (r as f64 * BASE) as i64;
            self.ground[c] += g;
            let release = (self.ground[c] as f64 * fg) as i64;
            self.ground[c] -= release;
            let x = r - g + release;
            let mut left = x;
            for i in 0..self.split[c].len() {
                let (to, share) = self.split[c][i];
                let y = ((x as i128 * share as i128) >> 16) as i64;
                left -= y;
                self.give(air, to, y);
            }
            air.sea += left;
        }
        // the channels and lakes, DT_RIVER at a time: what each lets out arrives at the next sub-step
        let subs = (dt / DT_RIVER).round().max(1.0) as usize;
        for _ in 0..subs {
            for l in 0..self.lakes.len() {
                let lake = &self.lakes[l];
                let Some((to, b)) = lake.outlet.filter(|_| !self.owned[self.s.len() + l]) else { continue };
                let over = lake.v - lake.rest;
                if over <= 0 {
                    continue;
                }
                let h = lake.level(lake.v) - lake.spill;
                let q = WEIR * b * h.max(0.0).powf(1.5);
                let x = ((q * DT_RIVER * U) as i64).min(over);
                self.lakes[l].v -= x;
                self.give(air, to, x);
            }
            for k in 0..self.s.len() {
                if !self.channel[k] || self.owned[k] {
                    continue;
                }
                // (a store the stored water took more from than it held runs nothing until it is back over 0)
                let x = (self.s[k].max(0) as f64 * self.frac[k]) as i64;
                self.s[k] -= x;
                self.out[k] += x;
                let to = self.to[k];
                self.give(air, to, x);
            }
            for k in 0..self.s.len() {
                let x = std::mem::take(&mut self.pending[k]);
                if x != 0 {
                    // a river cell inside a lake is never a target: `resolve` and the split name its lake
                    debug_assert!(self.channel[k]);
                    self.s[k] += x;
                }
            }
        }
        self.counted += dt;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bake::air::Air;

    const DT: f32 = 10.0;

    fn start(map: &Map) -> (Air, Land) {
        let mut air = map.climate.as_ref().unwrap().air().unwrap();
        (air.year, air.t) = (map.year(), 0.0);
        let land = Land::new(map, &air);
        (air, land)
    }
    fn step(air: &mut Air, land: &mut Land) {
        let sea = air.sea;
        air.step(DT);
        land.step(air, sea, DT as f64);
    }

    /// Every unit is kept over a year: the air's ledger (vapour, cloud, soil, snow, the sea) plus the land's stores
    /// (ground water, channels, lakes) never changes, with a lake drained a quarter in so the year counts a refill.
    #[test]
    fn every_unit_is_kept_over_a_year() {
        let map = crate::bake::shared(5, 1536);
        let (mut air, mut land) = start(&map);
        assert!(land.lakes.iter().any(|l| l.outlet.is_some() && l.rest > 0), "the test map has a lake with an outlet");
        let ledger = |a: &Air, l: &Land| a.ledger() + l.held();
        let at0 = ledger(&air, &land);
        let steps = (air.year / DT as f64).round() as usize;
        for s in 0..steps {
            if s == steps / 4 {
                let l = land.lakes.iter().position(|l| l.outlet.is_some() && l.rest > 0).unwrap();
                air.sea += land.lakes[l].v;
                land.lakes[l].v = 0;
            }
            step(&mut air, &mut land);
            if s % 500 == 0 {
                assert_eq!(ledger(&air, &land), at0, "at step {s}");
            }
        }
        assert_eq!(ledger(&air, &land), at0);
        assert!(land.out.iter().sum::<i64>() > 0, "the rivers ran");
    }

    /// Over a year from the bake's turn: (to the sea, the bake's flow at the mouths, m^3/s; the middle river cell's flow
    /// over its baked flow, and the 10th and 90th; the flow-weighted mean |ln| of that).
    fn year_against_the_bake(map: &Map) -> (f64, f64, [f64; 3], f64) {
        let (mut air, mut land) = start(map);
        for _ in 0..(air.year / DT as f64).round() as usize {
            step(&mut air, &mut land);
        }
        let q = land.flows();
        let mouths: Vec<usize> = (0..q.len()).filter(|&k| land.to[k] == To::Sea && land.channel[k]).collect();
        let (got, baked) = mouths.iter().fold((0f64, 0f64), |(g, b), &k| (g + q[k] as f64, b + land.q_rest[k] as f64));
        let cells: Vec<usize> = (0..q.len()).filter(|&k| land.channel[k] && land.q_rest[k] > 0.01).collect();
        let mut ratio: Vec<f64> = cells.iter().map(|&k| q[k] as f64 / land.q_rest[k] as f64).collect();
        ratio.sort_by(f64::total_cmp);
        let wlog = cells.iter().map(|&k| land.q_rest[k] as f64 * (q[k] as f64 / land.q_rest[k] as f64).max(1e-6).ln().abs()).sum::<f64>() / cells.iter().map(|&k| land.q_rest[k] as f64).sum::<f64>();
        let r = |f: f64| ratio[((ratio.len() - 1) as f64 * f) as usize];
        let out = (got, baked, [r(0.5), r(0.1), r(0.9)], wlog);
        eprintln!("to the sea {got:.3} against {baked:.3} m^3/s; a cell's flow over the bake's q50 {:.3} q10 {:.3} q90 {:.3}; weighted |ln| {wlog:.3}; {} cells", out.2[0], out.2[1], out.2[2], ratio.len());
        out
    }

    /// The bake's rivers are the coarse land's rest (ADR 0236 stage 3, ADR 0177: the formula as the simulation's rest):
    /// over a year from the bake's turn, the rivers carry to the sea the bake's flow at their mouths, and the middle river
    /// cell its baked flow. With the formula's rest (rain less evaporation by the degree) the middle cell ran 1.095 of it
    /// on this planet; from the air's runoff, 1.026.
    #[test]
    fn the_bakes_rivers_are_the_lands_year() {
        // (the wind by the bands: the forces' small planet is not offered, ADR 0265, and its coarse air too rough)
        let map = Map::bake_with(5, 1536, &crate::bake::land::Params { rest_from_air: true, ..crate::bake::land::Params::before_forces() });
        let (got, baked, q, _) = year_against_the_bake(&map);
        assert!((got / baked - 1.0).abs() < 0.08 && (q[0] - 1.0).abs() < 0.05, "to the sea {got:.2} m^3/s against the bake's {baked:.2}; the middle cell {:.3} of its baked flow", q[0]);
    }

    /// The same on the 4 km planet, where the rivers are many: `cargo test --release -p engine --lib -- --ignored
    /// --nocapture rivers_on_the_4km`. The formula's rest (the spike, map version 13): to the sea 38.7 against 38.13, q10 /
    /// q50 / q90 0.66 / 1.02 / 1.53, weighted |ln| 0.215.
    #[test]
    #[ignore]
    fn the_bakes_rivers_on_the_4km_planet() {
        let map = Map::bake_with(303036600, 6144, &crate::bake::land::Params { rest_from_air: true, ..Default::default() });
        year_against_the_bake(&map);
    }

    /// The land's step against the air's on the 4 km planet (docs/perf-debt.md): one thread, a game day of steps.
    #[test]
    #[ignore = "needs seed 303036600's 4 km bake of map version 14"]
    fn land_step_cost() {
        let map = crate::bake::get_at(303036600, 6144, crate::world::WATER_CYCLE);
        let (mut air, mut land) = start(&map);
        let (mut ta, mut tl) = (0.0, 0.0);
        let n = (1800.0 * 48.0 / DT as f64) as usize;
        for _ in 0..n {
            let sea = air.sea;
            let t = std::time::Instant::now();
            air.step(DT);
            ta += t.elapsed().as_secs_f64();
            let t = std::time::Instant::now();
            land.step(&mut air, sea, DT as f64);
            tl += t.elapsed().as_secs_f64();
        }
        eprintln!("{n} steps: air {:.3} ms, land {:.3} ms a step ({} cells, {} lakes)", ta * 1e3 / n as f64, tl * 1e3 / n as f64, land.to.len(), land.lakes.len());
    }

    /// Water the stored water gives a store it owns left the stored region at its edge: it goes on to the store below,
    /// not back to the stored water's own inlet (the review of stage 3).
    #[test]
    fn water_leaving_an_owned_store_goes_down() {
        let map = crate::bake::shared(5, 1536);
        let (mut air, mut land) = start(&map);
        let k = (0..land.s.len()).find(|&k| land.channel[k] && matches!(land.to[k], To::River(d) if land.channel[d as usize])).unwrap();
        let To::River(d) = land.to[k] else { unreachable!() };
        land.own(&[k as u32]);
        let _ = land.handed();
        let (before, held) = (land.s[d as usize], land.held());
        land.take_in(&mut air, k as u32, 1000);
        assert!(land.handed().is_empty(), "nothing kept for the stored water");
        assert_eq!(land.s[d as usize] - before, 1000, "into the cell below");
        assert_eq!(land.held() - held, 1000);
    }

    /// A swamp's pools have no outlet, so the cycle must not fill them (review, 2026-12-07): after a year each stands at
    /// its level.
    #[test]
    fn a_swamps_pools_stand_at_their_level_over_a_year() {
        let map = crate::bake::shared(5, 1536);
        let (mut air, mut land) = start(&map);
        let swamp = |l: usize| map.lines.lake_of.iter().filter(|x| *x.1 as usize == l).all(|x| matches!(map.biome[*x.0 as usize], crate::bake::life::SWAMP | crate::bake::life::WETLAND));
        let pools: Vec<usize> = (0..land.lakes.len()).filter(|&l| land.lakes[l].outlet.is_none() && swamp(l)).collect();
        assert!(pools.len() > 3, "{} pools on the test map", pools.len());
        for _ in 0..(air.year / DT as f64) as usize {
            step(&mut air, &mut land);
        }
        for l in pools.into_iter().map(|l| &land.lakes[l]) {
            assert_eq!(l.v, l.rest, "a pool of {} cells at {} m stands at {} m", l.cells, l.spill, l.level(l.v));
        }
    }

    /// A saved land's `handed` names a store the map has (as its `owned` does): a key past them would be poured
    /// into the sea when the stored water came for it, so the state is refused as one of another map.
    #[test]
    fn a_land_state_that_names_no_store_is_refused() {
        let map = crate::bake::shared(5, 1536);
        let (_, mut land) = start(&map);
        let mut st = land.state();
        st.handed = vec![(u32::MAX, 1000)];
        assert!(land.restore(&st).is_err(), "a store that is not there");
    }

    /// A lake's volume and level are each other's inverse over its sorted beds.
    #[test]
    fn a_lakes_level_and_volume_agree() {
        let map = crate::bake::shared(5, 1536);
        let (_, land) = start(&map);
        for l in land.lakes.iter().filter(|l| l.rest > 0) {
            assert!((l.level(l.rest) - l.spill).abs() < 1e-3, "spill {} back {}", l.spill, l.level(l.rest));
            assert!((l.vol(l.spill + 1.0) - l.rest - (l.area() * U) as i64).abs() <= 2, "a metre over the spill is the whole area");
        }
    }

    /// The land drains where the map's heights say, to the rivers and lakes or the coast, little to pits (on the 1536
    /// planet 21.5 % to rivers and lakes, 2.2 % to pits; on the 6144 planet 72.5 % and 0.3 %: a small planet is more coast).
    #[test]
    fn the_land_drains_down_the_map() {
        let map = crate::bake::shared(5, 1536);
        let (air, land) = start(&map);
        let (d, l) = land.drained(&air);
        assert!(d / l > 0.15 && land.pit_share < 0.05, "drained {:.3}, pits {:.3}", d / l, land.pit_share);
    }

    /// A saved land, restored on the same map, steps on to the same stores as the one that kept running.
    #[test]
    fn a_saved_land_steps_on_as_the_one_that_ran() {
        let map = crate::bake::shared(5, 1536);
        let (mut air, mut land) = start(&map);
        for _ in 0..200 {
            step(&mut air, &mut land);
        }
        // (with a river cell owned by stored water: a loaded land must not step it either)
        let k = (0..land.s.len()).find(|&k| land.channel[k]).unwrap() as u32;
        land.own(&[k]);
        let (st, ast) = (land.state(), air.state());
        let (mut air2, mut land2) = start(&map);
        air2.restore(&ast).unwrap();
        land2.restore(&st).unwrap();
        assert_eq!(land2.hash(), land.hash());
        for _ in 0..200 {
            step(&mut air, &mut land);
            step(&mut air2, &mut land2);
        }
        assert_eq!(land2.hash(), land.hash());
        assert_ne!(land.state(), st, "it moved");
        assert!(land2.restore(&State::default()).is_err(), "another map's state is refused");
    }
}
