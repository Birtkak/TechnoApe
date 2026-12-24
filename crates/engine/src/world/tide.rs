//! The sea stands where its water puts it (ADR 0660, a sea that rises with its water; worlds of generation `RISING_SEA` on). What it
//! has gained or lost since the map was baked (`Air::sea`) sets its level through the map's own basin; the level goes there in
//! steps of an eighth of a layer. The blocks go by the sea at rest (`Body::rest_water_at`), so none changes but the ice on it.
use super::*;
use std::sync::atomic::Ordering::SeqCst;

/// Steps of the tide a layer has: the level keeps to the stored water's own fine steps.
pub const STEPS_A_LAYER: i32 = 8;
/// The lowest and highest the sea goes, layers from its rest: past them the water is counted but not shown.
/// shortcut: a dry or drowned world would need the whole map's range; upgrade when something can boil a sea away for good.
pub const LOWEST: i32 = -60;
pub const HIGHEST: i32 = 20;

/// The water (units, `liquid::U`) the sea of a body has gained at each step of its tide, from `LOWEST` to `HIGHEST`.
pub struct Basin(Vec<i64>);

impl Basin {
    /// Of a body on its map: every cell under a level holds water up to it, as generation's sea stands (`Body::sea_top`).
    /// None without a map or a sea.
    pub fn of(b: &Body) -> Option<Basin> {
        let (map, sea) = (b.map()?, b.sea?);
        let r = b.layer_r(sea);
        let cell = 4.0 * std::f64::consts::PI * r * r / (6.0 * (map.m as f64).powi_same(2));
        let steps = LOWEST * STEPS_A_LAYER..=HIGHEST * STEPS_A_LAYER;
        let at: Vec<f64> = steps.map(|k| b.layer_r(sea + k as f64 / STEPS_A_LAYER as f64) - r).collect();
        // per step the cells it is the first to cover, and their heights together
        let mut new = vec![(0u64, 0f64); at.len()];
        for &h in &map.h {
            let k = at.partition_point(|&a| a <= h as f64);
            if let Some(n) = new.get_mut(k) {
                (n.0, n.1) = (n.0 + 1, n.1 + h as f64);
            }
        }
        let (mut n, mut sum) = (0, 0.0);
        let full: Vec<f64> = new
            .iter()
            .zip(&at)
            .map(|(x, a)| {
                (n, sum) = (n + x.0, sum + x.1);
                (a * n as f64 - sum) * cell
            })
            .collect();
        let rest = full[(-LOWEST * STEPS_A_LAYER) as usize];
        Some(Basin(full.iter().map(|v| ((v - rest) * U as f64) as i64).collect()))
    }
    /// The units the sea has gained over its rest standing at step `k`.
    pub fn units(&self, k: i32) -> i64 {
        self.0[(k - LOWEST * STEPS_A_LAYER).clamp(0, self.0.len() as i32 - 1) as usize]
    }
    /// The step whose water is nearest to `units` gained.
    pub fn step_of(&self, units: i64) -> i32 {
        let k = self.0.partition_point(|&v| v < units);
        let up = k.min(self.0.len() - 1);
        let k = if k > 0 && units - self.0[k - 1] <= self.0[up] - units { k - 1 } else { up };
        k as i32 + LOWEST * STEPS_A_LAYER
    }
    /// Where a sea at step `now` that has gained `units` goes next: it stays within three quarters of a step (so the air's to and
    /// fro never moves it), else an eighth of the way, a step at least.
    pub fn next(&self, now: i32, units: i64) -> i32 {
        let to = self.step_of(units);
        let far = (units - self.units(now)).abs();
        let step = (self.units(now + (to - now).signum()) - self.units(now)).abs();
        if to == now || far < step - step / 4 { now } else { now + (to - now).signum() * ((to - now).abs() / 8).max(1) }
    }
}

impl Body {
    /// The steps (`STEPS_A_LAYER`) its sea stands over its rest.
    pub fn tide(&self) -> i32 {
        self.tiles.tide.load(SeqCst)
    }
    /// The level its sea stands at now, as a layer coordinate; None on a body without one. `sea` is its rest.
    pub fn sea_level(&self) -> Option<f64> {
        self.sea.map(|s| s + self.tide() as f64 / STEPS_A_LAYER as f64)
    }
    /// The layer coordinate step `to` of its tide stands at.
    fn level_at(&self, to: i32) -> f64 {
        self.sea.unwrap_or(0.0) + to.clamp(LOWEST * STEPS_A_LAYER, HIGHEST * STEPS_A_LAYER) as f64 / STEPS_A_LAYER as f64
    }
    /// Its sea goes to step `to` of its tide. The ice on it lies in the layer of its level (`ice_sheet`): past a layer's edge the
    /// tiles with sea ice are made again.
    pub(super) fn set_tide(&self, to: i32) {
        let to = to.clamp(LOWEST * STEPS_A_LAYER, HIGHEST * STEPS_A_LAYER);
        let Some(was) = self.sea_level() else { return };
        self.tiles.tide.store(to, SeqCst);
        let now = self.sea_level().unwrap();
        if !self.ices() || was.floor() == now.floor() {
            return;
        }
        let top = self.layer_r(was.max(now) + 1.0) as f32;
        // (a near tile holds its columns' own biomes; a far one's ice is looked up at its coarse columns' middles)
        let ice = |k: &(u8, u8, i32, i32), t: &HeightTile| t.min < top && (t.biome.contains(&crate::bake::life::ICE) || k.1 > 0 && self.ice_near(k.0, k.2 * (CS << k.1), k.3 * (CS << k.1), CS << k.1));
        // (asked outside the lock, which physics takes a column; a tile that came meanwhile goes too)
        let held: Vec<_> = self.tiles.map.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(&k, e)| (k, e.0.clone())).collect();
        let clear: FxMap<_, ()> = held.iter().filter(|(k, t)| !ice(k, t)).map(|(k, _)| (*k, ())).collect();
        // (the epoch under each cache's lock, as `reshaped`)
        let tiles: Vec<_> = {
            let mut t = self.tiles.map.lock().unwrap_or_else(|e| e.into_inner());
            self.tiles.epoch.fetch_add(1, SeqCst);
            t.extract_if(|k, _| !clear.contains_key(k)).collect()
        };
        let plants = {
            let mut p = self.tiles.plants.lock().unwrap_or_else(|e| e.into_inner());
            self.tiles.epoch.fetch_add(1, SeqCst);
            std::mem::take(&mut *p)
        };
        // (up to 262,144 columns' plants: freed off the frame thread)
        std::thread::spawn(move || drop((held, tiles, plants)));
    }
    /// Whether a sheet of ice may lie on its sea (`ice_sheet`).
    fn ices(&self) -> bool {
        self.map().is_some_and(|m| (7..100).contains(&m.version))
    }
    /// Whether the map has ice within the biomes' jitter of the `span` columns a side from (i, j): a look each 8 columns, 17 a side at most.
    fn ice_near(&self, face: u8, i: i32, j: i32, span: i32) -> bool {
        let Some(b) = &self.baked else { return false };
        let s = b.map.m as f64 / self.n as f64;
        let n = (span / 8).clamp(2, 16);
        let at = |c: i32, d: i32| c as f64 - JITTER + (span as f64 + 2.0 * JITTER) * d as f64 / n as f64;
        (0..=n).any(|u| {
            (0..=n).any(|v| {
                let (mx, my) = self.map_xy(s, at(i, u), at(j, v));
                b.map.biome(face as usize, mx, my) == crate::bake::life::ICE
            })
        })
    }
}

impl World {
    /// Body `i`'s sea stands at step `to` of its tide, its generated water asked again: a client told so, or a world loaded.
    pub fn set_tide(&mut self, i: usize, to: i32) {
        self.bodies[i].set_tide(to);
        self.water.forget_generated(i as u16);
    }
    /// The columns of body `i` players built or dug in whose ground may lie between its sea's level and step `to`: what `store_low` is to
    /// look at before the sea rises there. Quick (a look a cell); none for a sea that falls.
    pub fn built_low(&self, i: usize, to: i32) -> Vec<Col> {
        let b = &self.bodies[i];
        let Some(was) = b.sea_level().filter(|_| to > b.tide()) else { return Vec::new() };
        let now = b.level_at(to);
        // (by footprint, a bit a column: a factory has millions of cells over some ten thousands of columns)
        let mut built: std::collections::BTreeMap<(u8, i32, i32), [u32; CS as usize]> = Default::default();
        let near = |t: &HeightTile| (t.min as f64) < b.layer_r(now + 1.0) && t.max as f64 >= b.layer_r(was - 1.0);
        for (k, cells) in self.edits.iter().filter(|(k, _)| k.body as usize == i) {
            if b.tile_if_built(k.face, 0, k.pos.x, k.pos.y).is_none_or(|t| near(&t)) {
                let bits = built.entry((k.face, k.pos.x, k.pos.y)).or_default();
                cells.keys().for_each(|p| bits[p.x.rem_euclid(CS) as usize] |= 1 << p.y.rem_euclid(CS));
            }
        }
        let cells = |bits: [u32; CS as usize]| (0..CS).flat_map(move |di| (0..CS).map(move |dj| (di, dj))).filter(move |&(di, dj)| bits[di as usize] >> dj & 1 != 0);
        built.into_iter().flat_map(|((face, x, y), bits)| cells(bits).map(move |(di, dj)| Col::new(i as u16, face, x * CS + di, y * CS + dj))).collect()
    }
    /// Of `cols` (`built_low`) those the sea comes over by step `to`, stored dry: it then runs in by their openings, and a shut room
    /// stays dry. Those it covers, to be made sure of just before it moves (a dry one is given back when still water beside it is).
    pub fn store_low(&mut self, i: usize, to: i32, cols: &[Col]) -> Vec<Col> {
        let World { bodies, edits, water, time, .. } = self;
        let (b, g) = (&bodies[i], Solid::at(bodies, edits, *time));
        let Some(was) = b.sea_level() else { return Vec::new() };
        let (now, mut low) = (b.level_at(to), Vec::new());
        for &c in cols {
            let floor = g.gen_floor(c) as f64;
            if floor < now && floor >= was && water.column(c).is_none() && b.sea_top(c.face(), c.i(), c.j()).is_some() {
                water.materialize(&g, c);
                low.push(c);
            }
        }
        low
    }
    /// `set_tide` in a running world, its `built_low` columns stored: the stored water it reaches wakes and finds the new level.
    /// shortcut: unbuilt low ground fills whether or not a dike lies before it, as generation's sea stands in every low column.
    pub fn move_tide(&mut self, i: usize, to: i32) {
        let b = self.bodies[i].clone();
        let Some(was) = b.sea_level() else { return };
        self.set_tide(i, to);
        let now = b.sea_level().unwrap();
        let top = (was.max(now).ceil() as i64) * U;
        let World { bodies, edits, water, time, .. } = self;
        let g = Solid::at(bodies, edits, *time);
        // the ice lies in another layer: the stored columns under it have other gaps
        let shifts = b.ices() && was.floor() != now.floor();
        let mut icy: FxMap<Col, bool> = FxMap::default();
        for c in water.reached(i as u16, top) {
            if b.sea_top(c.face(), c.i(), c.j()).is_some() {
                if shifts && *icy.entry(c.tile()).or_insert_with(|| b.ice_near(c.face(), c.tile().i() * TILE, c.tile().j() * TILE, TILE)) {
                    water.regapped(&g, c);
                }
                water.wake_col(c);
            }
        }
    }
}
