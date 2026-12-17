//! Stages 5 to 8 of `docs/design/worldgen.md` on a finished land bake: climate from the air model run
//! to a steady day (`prototypes/air`, ADR 0010), water on land (discharge down the drainage, wetlands),
//! soil, and the biome from a Whittaker table plus soil, height and distance to water.
use super::land::{at, noise, upsample, Bake};
use super::grid::{Grid, NONE};
use rayon::prelude::*;
use std::collections::VecDeque;
use std::time::Instant;

pub const ICE: u8 = 0;
pub const TUNDRA: u8 = 1;
pub const COLD_FOREST: u8 = 2;
pub const TEMPERATE_FOREST: u8 = 3;
pub const GRASSLAND: u8 = 4;
pub const DRY_SCRUB: u8 = 5;
pub const DESERT: u8 = 6;
pub const SAVANNA: u8 = 7;
pub const RAIN_FOREST: u8 = 8;
pub const WETLAND: u8 = 9;
pub const ALPINE: u8 = 10;
pub const BEACH: u8 = 11;
pub const SHELF: u8 = 12;
pub const DEEP: u8 = 13;
pub const REEF: u8 = 14;
pub const LAND_BIOMES: u8 = 12;
/// Terra's later biomes (ADR 0329), after Luna's, Mars's and the icy moon's kinds (15 to 36): the wetland by its
/// heat (bog, swamp; the old wetland is the temperate marsh), warm and temperate salt coasts, the rain's and the
/// heat's in-between bands, and the green along rivers through dry land. All are land.
pub const BOG: u8 = 37;
pub const SWAMP: u8 = 38;
pub const MANGROVE: u8 = 39;
pub const DRY_FOREST: u8 = 40;
pub const STEPPE: u8 = 41;
pub const TEMPERATE_RAIN: u8 = 42;
pub const FOREST_TUNDRA: u8 = 43;
pub const MONTANE: u8 = 44;
pub const OASIS: u8 = 45;
pub const SALT_MARSH: u8 = 46;
/// Ground an impact melted (`world::Melt`), on any body: the last row of `data/biomes.toml`; no bake lays it.
pub const MOLTEN: u8 = 52;
/// The later biomes' names (`data/biomes.toml`'s rows from `BOG`) and map colours.
pub const MORE: [(&str, [u8; 3]); 10] = [
    ("bog", [120, 110, 70]),
    ("swamp", [40, 80, 50]),
    ("mangrove", [30, 110, 80]),
    ("dry forest", [130, 140, 50]),
    ("steppe", [190, 180, 120]),
    ("temperate rain forest", [20, 80, 55]),
    ("forest tundra", [100, 130, 100]),
    ("montane forest", [50, 100, 75]),
    ("oasis", [90, 170, 60]),
    ("salt marsh", [140, 160, 110]),
];
/// One past Terra's last biome: `shares`' length.
pub const ALL_BIOMES: usize = SALT_MARSH as usize + 1;

/// Whether biome `b` of Terra is land (every one but the sea's three); Luna's, Mars's and the icy moon's are not Terra's.
pub fn is_land(b: u8) -> bool {
    b < LAND_BIOMES || (BOG..=SALT_MARSH).contains(&b)
}

/// A Terra biome's name and map colour (the sea's too), None for another body's kind.
pub fn named(b: u8) -> Option<(&'static str, [u8; 3])> {
    match b {
        0..=14 => Some(BIOMES[b as usize]),
        BOG..=SALT_MARSH => Some(MORE[(b - BOG) as usize]),
        _ => None,
    }
}

/// Names and map colours (the sheets' legend; the look in play is the developer's pick).
pub const BIOMES: [(&str, [u8; 3]); 15] = [
    ("ice", [240, 246, 252]),
    ("tundra", [160, 170, 150]),
    ("cold forest", [40, 92, 70]),
    ("temperate forest", [52, 128, 48]),
    ("grassland", [150, 190, 80]),
    ("dry scrub", [176, 162, 96]),
    ("desert", [232, 206, 140]),
    ("savanna", [204, 186, 70]),
    ("rain forest", [18, 92, 30]),
    ("wetland", [70, 130, 120]),
    ("alpine", [130, 110, 100]),
    ("beach", [250, 236, 180]),
    ("shelf", [50, 120, 180]),
    ("deep sea", [16, 40, 100]),
    ("warm reef", [40, 200, 200]),
];

pub const SAND: u8 = 0;
pub const LOAM: u8 = 1;
pub const CLAY: u8 = 2;
pub const GRAVEL: u8 = 3;
pub const PEAT: u8 = 4;
pub const ROCK: u8 = 5;
pub const SOILS: [&str; 6] = ["sand", "loam", "clay", "gravel", "peat", "rock"];

/// Every threshold of stages 6 to 8 (tuning; the biome list and looks are the developer's).
#[derive(Clone, Debug)]
pub struct LifeParams {
    /// air columns are about this many metres across (air.md: 128)
    pub air_cell_m: f64,
    /// the air model's step for the bake, and when its day counts as repeating
    pub air_dt: f32,
    /// days the air settles at the spring equinox before the year it is measured over (`Air::year`)
    pub air_spin: usize,
    /// How many times as coarse as the live air grid the bake runs its year (`air_cells`): 2 from map version 11
    /// (generation 14), 1 before. Its steps are as many times as long, the same share of a cell a step.
    pub air_coarse: usize,
    /// Days the live grid then runs at its own size into the year's turn, from the coarse year's end laid on it.
    pub air_settle: usize,
    /// The share of the year the bake's air runs, its seasons that much faster (ADR 0456: 0.5 from map version 22;
    /// 1 before). The year's means are the same within a few hundredths of a degree and a hundredth of the rain
    /// (docs/perf-debt.md, "The bake, 2026-12-12"), and the year is most of a bake.
    pub air_year: f64,
    /// the year the air is run over, seconds (`sky::Sky::year`: real gravity's from bake version 8, ADR 0180)
    pub year: f64,
    /// mm a day that evaporates per C over 0 (what rain must beat to run off or wet the ground)
    pub pet_per_c: f32,
    /// a wetland: ground flatter than this, water at least this many m^3/s through it, a lake within
    /// `wet_lake_m` or a low coast within `wet_coast_m` (a marsh), and rain over this many times the
    /// evaporation
    pub wet_slope: f32,
    pub wet_flow: f32,
    /// The rivers' rest flow from the air's own runoff over the year (`Means::runoff`, ADR 0236 stage 3: the coarse
    /// land's year in the mean, map version 14 on); false: rain less `pet_per_c` a degree, a tenth of the rain at least.
    pub rest_from_air: bool,
    /// The year's wind from its forces (`air::Params::momentum`, ADR 0264); false: the bands (maps of version 14 and
    /// older).
    pub air_forces: bool,
    pub wet_humid: f32,
    pub wet_lake_m: f32,
    pub wet_coast_m: f32,
    /// borders blend: the climate is jittered by noise this many metres across, this strong
    pub blend_m: f64,
    pub blend_t: f32,
    pub blend_rain: f32,
    /// biome temperature bounds, C: ice under, tundra under, cold under, warm from
    pub t_ice: f32,
    pub t_tundra: f32,
    pub t_cold: f32,
    pub t_warm: f32,
    /// rain bounds, mm a day: cold (tundra, grassland, forest), temperate (desert, scrub, grass, forest),
    /// warm (desert, scrub, savanna, rain forest)
    pub r_cold: [f32; 2],
    /// the polar caps (ADR 0107): the air model's poles are a few degrees under 0 the year round (its sea keeps
    /// them mild and it has no ice to brighten them), so for ice the year's mean counts `polar_k` K colder at
    /// the pole, nothing equatorward of `polar_from` degrees (linear between); land under `t_ice` so counted is
    /// an ice sheet, sea under `t_sea_ice` carries sea ice. `polar_k` 0 and `t_sea_ice` -inf: no caps (version 6).
    pub polar_from: f32,
    pub polar_k: f32,
    pub t_sea_ice: f32,
    pub r_temp: [f32; 3],
    pub r_warm: [f32; 3],
    /// alpine over this height, metres; beach within this many metres of the sea and under this height
    pub alpine_m: f32,
    pub beach_m: f32,
    pub beach_h: f32,
    /// sea: deeper than this is deep sea; a reef is warmer than this, shallower than that
    pub shelf_m: f32,
    pub reef_t: f32,
    pub reef_m: f32,
    /// the later biomes (ADR 0329): wetland by heat, salt coasts, the in-between bands, oases; false: the maps
    /// before them (version 19 and older), the 15 of before
    pub more: bool,
    /// a salt coast lies within this many metres of the sea; montane forest this many metres under `alpine_m`; an
    /// oasis this many metres from a river; a forest tundra this many K over `t_tundra`
    pub salt_m: f32,
    pub montane_m: f32,
    pub oasis_m: f32,
    pub forest_tundra_k: f32,
}

impl Default for LifeParams {
    fn default() -> LifeParams {
        LifeParams {
            air_cell_m: 128.0,
            air_dt: 10.0,
            air_spin: 18,
            air_coarse: 2,
            air_settle: 2,
            air_year: 0.5,
            year: crate::sky::YEAR,
            pet_per_c: 0.02,
            wet_slope: 0.045,
            wet_flow: 0.003,
            rest_from_air: true,
            air_forces: true,
            wet_humid: 1.0,
            wet_lake_m: 40.0,
            wet_coast_m: 64.0,
            blend_m: 40.0,
            blend_t: 1.2,
            blend_rain: 0.25,
            t_ice: -13.0,
            t_tundra: -7.0,
            t_cold: 5.0,
            t_warm: 15.0,
            r_cold: [0.06, 0.12],
            polar_from: 55.0,
            polar_k: 20.0,
            t_sea_ice: -8.0,
            r_temp: [0.08, 0.16, 0.32],
            r_warm: [0.12, 0.25, 0.7],
            alpine_m: 58.0,
            beach_m: 24.0,
            beach_h: 3.5,
            shelf_m: 22.0,
            reef_t: 21.0,
            reef_m: 12.0,
            more: true,
            salt_m: 48.0,
            montane_m: 35.0,
            oasis_m: 24.0,
            forest_tundra_k: 4.0,
        }
    }
}

impl LifeParams {
    /// The rules before the polar caps (bake versions up to 6, ADR 0107).
    pub fn capless() -> LifeParams {
        LifeParams { polar_k: 0.0, t_sea_ice: f32::NEG_INFINITY, ..LifeParams::default() }
    }
}

pub struct Life {
    /// mean air temperature at the ground, C; its day swing, K
    pub temp: Vec<f32>,
    pub swing: Vec<f32>,
    /// rain and snow, mm a day
    pub rain: Vec<f32>,
    /// water flowing out of the cell, m^3/s
    pub flow: Vec<f32>,
    pub wet: Vec<bool>,
    pub soil: Vec<u8>,
    pub biome: Vec<u8>,
    /// the air model: days to a repeating day, its last change, columns
    /// the air columns, their year's means and the grid's state at its end (the map keeps it)
    pub climate: super::climate::Climate,
    pub times: Vec<(&'static str, f64)>,
}

impl Life {
    pub fn hash(&self, mut h: u64) -> u64 {
        use super::land::fnv;
        for v in self.temp.iter().chain(&self.rain).chain(&self.flow) {
            h = fnv(h, &v.to_bits().to_le_bytes());
        }
        h = fnv(h, &self.soil);
        fnv(h, &self.biome)
    }
}

/// The sea floor this near the land (and shallower than the shelf) is sand, metres.
const SHELF_SAND_M: f32 = 400.0;

/// `distance` out to `cap` metres: a cell within it gets `distance`'s bits (its shortest path's every step lies
/// within it too, the steps adding up from 0), one beyond it infinity. The bake only asks whether a cell lies within
/// some tens of metres, and the whole planet's search was most of the life stage.
pub(super) fn distance_within(g: &Grid, source: impl Fn(usize) -> bool, cap: f32) -> Vec<f32> {
    let n = g.n();
    let mut d = vec![f32::INFINITY; n];
    let mut q = VecDeque::new();
    for c in 0..n {
        if source(c) {
            d[c] = 0.0;
            q.push_back(c as u32);
        }
    }
    while let Some(c) = q.pop_front() {
        for o in g.around(c) {
            let nd = d[c as usize] + g.dist(c, o);
            if nd < d[o as usize] && nd <= cap {
                d[o as usize] = nd;
                q.push_back(o);
            }
        }
    }
    d
}

/// Metres per step from cells to the nearest source cell (breadth first over the 8 neighbours): `distance_within`'s
/// reference.
#[cfg(test)]
pub(super) fn distance(g: &Grid, source: impl Fn(usize) -> bool) -> Vec<f32> {
    let n = g.n();
    let mut d = vec![f32::INFINITY; n];
    let mut q = VecDeque::new();
    for c in 0..n {
        if source(c) {
            d[c] = 0.0;
            q.push_back(c as u32);
        }
    }
    while let Some(c) = q.pop_front() {
        for o in g.around(c) {
            let nd = d[c as usize] + g.dist(c, o);
            if nd < d[o as usize] {
                d[o as usize] = nd;
                q.push_back(o);
            }
        }
    }
    d
}

/// The ground's slope over about 24 m, m/m: the heights smoothed twice over the 8 neighbours, then the
/// mean drop to a neighbour. (The steepest drop between 8 m cells is the bake's fine detail: its median
/// on land is 0.47 and almost nothing is flat, measured.)
pub(super) fn slope(b: &Bake) -> Vec<f32> {
    let g = &b.g;
    let blur = |v: &Vec<f32>| -> Vec<f32> {
        (0..g.n() as u32)
            .into_par_iter()
            .map(|c| {
                let (mut s, mut k) = (v[c as usize], 1.0);
                for o in g.around(c) {
                    s += v[o as usize];
                    k += 1.0;
                }
                s / k
            })
            .collect()
    };
    let h0: Vec<f32> = b.h.iter().map(|v| v.max(0.0)).collect();
    let h = blur(&blur(&h0));
    (0..g.n() as u32)
        .into_par_iter()
        .map(|c| {
            let (mut s, mut k) = (0.0, 0.0);
            for o in g.around(c) {
                s += (h[c as usize] - h[o as usize]).abs() / g.dist(c, o);
                k += 1.0;
            }
            s / k
        })
        .collect()
}

/// The `climate` and `life` stages as one call (stages 5 to 8 of worldgen.md).
pub fn life(b: &Bake, seed: u64, p: &LifeParams) -> Life {
    life_of(b, seed, p, climate(b, p))
}

/// The year's climate on the cells (the bake's `climate` stage, 0165-bake-stages): the air model run to a
/// repeating day, its means on the fine cells.
pub struct Year {
    ma: usize,
    ground: Vec<f32>,
    water: Vec<f32>,
    air: super::air::Air,
    m: super::air::Means,
    rain: Vec<f32>,
    /// the air's runoff on the cells, mm a day of land
    runoff: Vec<f32>,
    swing: Vec<f32>,
    temp: Vec<f32>,
    times: Vec<(&'static str, f64)>,
    t: Instant,
}

fn lap_at(name: &'static str, times: &mut Vec<(&'static str, f64)>, t: &mut Instant) {
    times.push((name, t.elapsed().as_secs_f64()));
    *t = Instant::now();
    super::lap(name);
}

/// The air grids of a planet of `planet_n` columns, cells a face edge: the live one (a cell `cell_m` wide, 8 at
/// least) and the bake's, `coarse` times as coarse (8 at least: a small planet's are the same grid).
pub fn air_cells(planet_n: f64, cell_m: f64, coarse: usize) -> (usize, usize) {
    let ma = ((planet_n / cell_m).round() as usize).max(8);
    (ma, (ma / coarse.max(1)).max(8))
}

/// The `climate` stage (stage 5).
pub fn climate(b: &Bake, p: &LifeParams) -> Year {
    let (mut times, mut t) = (Vec::new(), Instant::now());
    let mut lap = |name: &'static str, times: &mut Vec<(&'static str, f64)>| lap_at(name, times, &mut t);
    let g = &b.g;
    let n = g.n();
    let planet_n = g.m as f64 * 8.0;
    let (ma, mb) = air_cells(planet_n, p.air_cell_m, p.air_coarse);
    let ga = Grid::new(ma, g.r);
    // stage 5: the air columns' mean land height and water share, the model run to a repeating day
    let (mut sum, mut land, mut all) = (vec![0f64; ga.n()], vec![0u32; ga.n()], vec![0u32; ga.n()]);
    let col: Vec<u32> = (0..n as u32).into_par_iter().map(|c| ga.locate(g.d(c))).collect();
    for c in 0..n {
        let a = col[c] as usize;
        all[a] += 1;
        if b.land(c) && !b.lake(c) {
            land[a] += 1;
            sum[a] += b.h[c].max(0.0) as f64;
        }
    }
    let ground: Vec<f32> = (0..ga.n()).map(|a| if land[a] > 0 { (sum[a] / land[a] as f64) as f32 } else { 0.0 }).collect();
    let water: Vec<f32> = (0..ga.n()).map(|a| 1.0 - land[a] as f32 / all[a].max(1) as f32).collect();
    let air_p = super::air::Params { momentum: p.air_forces, ..Default::default() };
    let mut air = super::air::Air::new(ma, g.r, ground.clone(), water.clone(), air_p.clone());
    air.year = p.year;
    let (m, theta, rain, swing, runoff) = if mb == ma {
        // (this grid is the live one too: after its short year it stands at the whole year's turn, where it starts)
        air.year = p.year * p.air_year;
        let m = air.year(p.air_dt, p.air_spin);
        (air.year, air.t) = (p.year, (p.year / super::air::DAY).round() * super::air::DAY);
        lap("climate (air model)", &mut times);
        // to the fine cells: smooth, then the lapse by the cell's own height
        let (theta, rain, swing) = (upsample(&ga, g, &m.theta), upsample(&ga, g, &m.rain), upsample(&ga, g, &m.swing));
        let runoff = upsample(&ga, g, &m.runoff);
        (m, theta, rain, swing, runoff)
    } else {
        // The year on a grid `air_coarse` times as coarse, in steps as many times as long: a year's means are
        // smooth over hundreds of metres and are smoothed onto the cells below either way, and the year is most of
        // a bake (real gravity's is 334 days on the 4 km planet, 472 on the 8 km one). The coarse columns' ground
        // and water as the live grid's are made, from the cells.
        let gb = Grid::new(mb, g.r);
        let (mut sum, mut land, mut all) = (vec![0f64; gb.n()], vec![0u32; gb.n()], vec![0u32; gb.n()]);
        let colb: Vec<u32> = (0..n as u32).into_par_iter().map(|c| gb.locate(g.d(c))).collect();
        for c in 0..n {
            let a = colb[c] as usize;
            all[a] += 1;
            if b.land(c) && !b.lake(c) {
                land[a] += 1;
                sum[a] += b.h[c].max(0.0) as f64;
            }
        }
        let groundb: Vec<f32> = (0..gb.n()).map(|a| if land[a] > 0 { (sum[a] / land[a] as f64) as f32 } else { 0.0 }).collect();
        let waterb: Vec<f32> = (0..gb.n()).map(|a| 1.0 - land[a] as f32 / all[a].max(1) as f32).collect();
        let mut airb = super::air::Air::new(mb, g.r, groundb, waterb, air_p.clone());
        airb.year = p.year * p.air_year;
        let mc = airb.year(p.air_dt * (ma / mb) as f32, p.air_spin);
        // the live grid at the year's turn: each of its columns takes its coarse column's air, ground heat, soil
        // and snow (what is counted by its share of the area), then the grid runs `air_settle` days at its own
        // size into world time 0, so its winds and its own columns' land and water are its own
        let parent: Vec<usize> = (0..ga.n() as u32).map(|c| gb.locate(ga.d(c)) as usize).collect();
        // what lies on the ground (soil water, snow, dirt come down) is laid by the square metre of land: a live
        // column's land holds what its coarse column's land held on as much ground, so soil a year left full is full.
        // (By area alone a column of land beside the sea began drier than that; by the coarse column's share among
        // the live columns whose middles lie in it, the 1536 planet's 12 cells on 8 left half its land short of
        // full, and soil short of full gives the rivers no runoff: the save-mid-rain test waited 50 minutes of
        // rain for none.)
        for c in 0..ga.n() {
            let k = parent[c];
            let share = (air.area[c] / airb.area[k]) as f64;
            let part = |v: u32| (v as f64 * share) as u32;
            let (mine, its) = (air.area[c] as f64 * (1.0 - air.water[c] as f64), airb.area[k] as f64 * (1.0 - airb.water[k] as f64));
            let land = if its > 0.0 { mine / its } else { 0.0 };
            let lies = |v: u32| (v as f64 * land) as u32;
            air.tg[c] = airb.tg[k];
            (air.soil[c], air.snow[c], air.dirt_down[c]) = (lies(airb.soil[k]), lies(airb.snow[k]), lies(airb.dirt_down[k]));
            for l in 0..super::air::LAYERS {
                let (i, j) = (c * super::air::LAYERS + l, k * super::air::LAYERS + l);
                air.theta[i] = airb.theta[j];
                (air.vap[i], air.cloud[i], air.dirt[i]) = (part(airb.vap[j]), part(airb.cloud[j]), part(airb.dirt[j]));
            }
        }
        // the shares are cut to whole units (and on grids that do not nest, the 1536 planet's 12 cells on 8, do
        // not add up to their coarse column): the sea takes the difference, so the water's count is the year's
        // and the coarse year's wind (ADR 0264: the forces' wind, else nothing)
        air.take_wind(&airb, &parent);
        air.sea = airb.sea;
        air.sea += (airb.ledger() - air.ledger()) as i64;
        (air.hold, air.t) = (None, -(p.air_settle as f64) * super::air::DAY);
        air.steps(p.air_settle * (super::air::DAY / p.air_dt as f64).round() as usize, p.air_dt);
        air.t = 0.0;
        lap("climate (air model)", &mut times);
        // to the fine cells from the coarse year: smooth, then the lapse by the cell's own height; and to the
        // live grid's columns, what the map's climate keeps
        let (theta, rain, swing) = (upsample(&gb, g, &mc.theta), upsample(&gb, g, &mc.rain), upsample(&gb, g, &mc.swing));
        let runoff = upsample(&gb, g, &mc.runoff);
        let m = super::air::Means { theta: upsample(&gb, &ga, &mc.theta), swing: upsample(&gb, &ga, &mc.swing), rain: upsample(&gb, &ga, &mc.rain), runoff: upsample(&gb, &ga, &mc.runoff) };
        (m, theta, rain, swing, runoff)
    };
    let temp: Vec<f32> = (0..n).map(|c| theta[c] - air_p.cool(b.h[c])).collect();
    lap("climate to cells", &mut times);
    drop(lap);
    Year { ma, ground, water, air, m, rain, runoff, swing, temp, times, t }
}

/// The `life` stage on the year's climate: water on the land, soil and biomes (stages 6 to 8); the polar
/// caps where `p` has them (the `ice` stage on a body with air, ADR 0107).
pub fn life_of(b: &Bake, seed: u64, p: &LifeParams, y: Year) -> Life {
    let Year { ma, ground, water, air, m, rain, runoff, swing, temp, mut times, mut t } = y;
    let mut lap = |name: &'static str, times: &mut Vec<(&'static str, f64)>| lap_at(name, times, &mut t);
    let g = &b.g;
    let n = g.n();

    // stage 6: rain less evaporation runs down the receivers (an order upstream first)
    let pet = |c: usize| p.pet_per_c * temp[c].max(0.0);
    let mut indeg = vec![0u32; n];
    for c in 0..n {
        let r = b.recv[c];
        if r != NONE {
            indeg[r as usize] += 1;
        }
    }
    let mut q: Vec<u32> = (0..n as u32).filter(|&c| indeg[c as usize] == 0).collect();
    let mut flow = vec![0f64; n];
    let mut k = 0;
    while k < q.len() {
        let c = q[k] as usize;
        k += 1;
        if b.land(c) {
            // mm a day over the cell's area to m^3/s
            let mm = if p.rest_from_air { runoff[c].max(0.0) } else { (rain[c] - pet(c)).max(0.1 * rain[c]) };
            flow[c] += (mm as f64) * 1e-3 * g.area(c as u32) as f64 / 86400.0 * (86400.0 / super::air::DAY);
        }
        let r = b.recv[c];
        if r != NONE {
            flow[r as usize] += flow[c];
            indeg[r as usize] -= 1;
            if indeg[r as usize] == 0 {
                q.push(r);
            }
        }
    }
    let flow: Vec<f32> = flow.iter().map(|&v| v as f32).collect();
    let sl = slope(b);
    let lake: Vec<bool> = (0..n).map(|c| b.lake(c)).collect();
    // (only asked within these: the wet ground, the beach and the salt coast)
    let to_lake = distance_within(g, |c| lake[c], p.wet_lake_m);
    let sea_cap = p.wet_coast_m.max(p.beach_m).max(if p.more { p.salt_m } else { 0.0 });
    let to_sea = distance_within(g, |c| b.ocean[c], sea_cap);
    let by_lake: Vec<bool> = (0..n).map(|c| to_lake[c] <= p.wet_lake_m || (to_sea[c] <= p.wet_coast_m && b.h[c] < 2.0 * p.beach_h)).collect();
    let wet: Vec<bool> = (0..n)
        .into_par_iter()
        .map(|c| {
            b.land(c) && !lake[c] && temp[c] > p.t_tundra && sl[c] < p.wet_slope && (flow[c] > p.wet_flow || by_lake[c]) && rain[c] > p.wet_humid * pet(c)
        })
        .collect();
    if std::env::var("LIFEDBG").is_ok() {
        let l: Vec<usize> = (0..n).filter(|&c| b.land(c) && !lake[c]).collect();
        let share = |f: &dyn Fn(usize) -> bool| l.iter().filter(|&&c| f(c)).count() as f64 / l.len() as f64;
        eprintln!("land: warm {:.3} flat {:.3} flow {:.3} by lake {:.3} humid {:.3} flat+flow {:.3} flat+humid {:.3}",
            share(&|c| temp[c] > p.t_tundra), share(&|c| sl[c] < p.wet_slope), share(&|c| flow[c] > p.wet_flow), share(&|c| by_lake[c]),
            share(&|c| rain[c] > p.wet_humid * pet(c)), share(&|c| sl[c] < p.wet_slope && (flow[c] > p.wet_flow || by_lake[c])), share(&|c| sl[c] < p.wet_slope && rain[c] > p.wet_humid * pet(c)));
        let mut sv: Vec<f32> = l.iter().map(|&c| sl[c]).collect();
        sv.sort_by(f32::total_cmp);
        let mut fv: Vec<f32> = l.iter().map(|&c| flow[c]).collect();
        fv.sort_by(f32::total_cmp);
        let q = |v: &Vec<f32>, f: f64| v[((v.len() - 1) as f64 * f) as usize];
        for tb in (-20..30).step_by(3) {
            let mut r: Vec<f32> = l.iter().filter(|&&c| (tb as f32..tb as f32 + 3.0).contains(&temp[c])).map(|&c| rain[c]).collect();
            if r.is_empty() { continue; }
            r.sort_by(f32::total_cmp);
            let q = |f: f64| r[((r.len() - 1) as f64 * f) as usize];
            eprintln!("T {tb:>3}..{:>3}: land {:.3} rain p10 {:.3} p50 {:.3} p90 {:.3}", tb + 3, r.len() as f64 / l.len() as f64, q(0.1), q(0.5), q(0.9));
        }
        let wetc: Vec<usize> = l.iter().copied().filter(|&c| temp[c] > p.t_tundra && sl[c] < p.wet_slope && (flow[c] > p.wet_flow || by_lake[c])).collect();
        eprintln!("wet but for humidity: {:.3}, of which humid {:.3}", wetc.len() as f64 / l.len() as f64, wetc.iter().filter(|&&c| rain[c] > p.wet_humid * pet(c)).count() as f64 / wetc.len().max(1) as f64);
        eprintln!("slope p10 {:.3} p50 {:.3} p90 {:.3}; flow p50 {:.4} p90 {:.4} p99 {:.3}", q(&sv, 0.1), q(&sv, 0.5), q(&sv, 0.9), q(&fv, 0.5), q(&fv, 0.9), q(&fv, 0.99));
    }
    lap("water on land", &mut times);

    // stage 7: soil
    let to_land = distance_within(g, |c| b.land(c), SHELF_SAND_M);
    let soil: Vec<u8> = (0..n)
        .into_par_iter()
        .map(|c| {
            if !b.land(c) {
                return if -b.h[c] < p.shelf_m && to_land[c] < SHELF_SAND_M { SAND } else { CLAY };
            }
            let arid = rain[c] < 0.5 * pet(c) || rain[c] < 0.1;
            if sl[c] > 0.6 {
                ROCK
            } else if sl[c] > 0.35 || (b.h[c] > p.alpine_m && sl[c] > 0.2) {
                GRAVEL
            } else if to_sea[c] <= p.beach_m && b.h[c] < p.beach_h {
                SAND
            } else if wet[c] {
                if temp[c] < 8.0 { PEAT } else { CLAY }
            } else if lake[c] || (flow[c] > 5.0 * p.wet_flow && sl[c] < 0.02) {
                CLAY
            } else if arid {
                SAND
            } else {
                LOAM
            }
        })
        .collect();
    if std::env::var("LIFEDBG").is_ok() {
        let l: Vec<usize> = (0..n).filter(|&c| b.land(c) && !lake[c]).collect();
        let k: Vec<String> = (0..6).map(|s| format!("{} {:.3}", SOILS[s], l.iter().filter(|&&c| soil[c] == s as u8).count() as f64 / l.len() as f64)).collect();
        eprintln!("soil on land: {}", k.join(", "));
    }
    lap("soil", &mut times);

    // stage 8: the biome, the climate jittered so borders interfinger over tens of metres
    let nt = noise(seed as i32 ^ 0x51ed, 2);
    let nr = noise(seed as i32 ^ 0x7a11, 2);
    let f = g.r / p.blend_m;
    // the rivers the map draws, for the oases
    let mut river = vec![false; n];
    for rv in &b.rivers {
        river[rv.cell as usize] = true;
    }
    let to_river = if p.more { distance_within(g, |c| river[c], p.salt_m.max(p.oasis_m)) } else { Vec::new() };
    let biome: Vec<u8> = (0..n)
        .into_par_iter()
        .map(|c| {
            let d = g.d(c as u32);
            let tt = temp[c] + p.blend_t * at(&nt, d, f);
            // the year's mean as the ice counts it (ADR 0107)
            let lat = d.z.clamp(-1.0, 1.0).asin().to_degrees().abs() as f32;
            let cold = tt - p.polar_k * ((lat - p.polar_from) / (90.0 - p.polar_from)).max(0.0);
            if b.ocean[c] {
                if cold < p.t_sea_ice {
                    return ICE;
                }
                let depth = -b.h[c];
                return if depth > p.shelf_m {
                    DEEP
                } else if tt > p.reef_t && depth < p.reef_m && soil[c] == SAND {
                    REEF
                } else {
                    SHELF
                };
            }
            let rr = rain[c] * (p.blend_rain * at(&nr, d, f)).exp();
            let h = b.h[c];
            if p.more && cold >= p.t_ice {
                return more_biome(p, tt, rr, h, sl[c], soil[c], wet[c], to_sea[c], to_river[c]);
            }
            if cold < p.t_ice {
                ICE
            } else if h > p.alpine_m {
                ALPINE
            } else if tt < p.t_tundra {
                TUNDRA
            } else if soil[c] == SAND && to_sea[c] <= p.beach_m && h < p.beach_h {
                BEACH
            } else if wet[c] {
                WETLAND
            } else if tt < p.t_cold {
                // cold and dry: tundra under 0 C, a cold desert over it (Whittaker)
                if rr < p.r_cold[0] { if tt < 0.0 { TUNDRA } else { DESERT } } else if rr < p.r_cold[1] { GRASSLAND } else { COLD_FOREST }
            } else if tt < p.t_warm {
                let r = p.r_temp;
                if rr < r[0] { DESERT } else if rr < r[1] { DRY_SCRUB } else if rr < r[2] { GRASSLAND } else { TEMPERATE_FOREST }
            } else {
                let r = p.r_warm;
                if rr < r[0] { DESERT } else if rr < r[1] { DRY_SCRUB } else if rr < r[2] { SAVANNA } else { RAIN_FOREST }
            }
        })
        .collect();
    if std::env::var("LIFEDBG").is_ok() {
        // the year's mean air by latitude, land and sea apart, and the ice's share (ADR 0107)
        for lo in (0..90).step_by(10) {
            let band = |sea: bool| -> Vec<usize> { (0..n).filter(|&c| b.ocean[c] == sea && !lake[c] && (lo as f64..lo as f64 + 10.0).contains(&g.d(c as u32).z.clamp(-1.0, 1.0).asin().to_degrees().abs())).collect() };
            for sea in [false, true] {
                let cs = band(sea);
                let mut tv: Vec<f32> = cs.iter().map(|&c| temp[c]).collect();
                if tv.is_empty() { continue; }
                tv.sort_by(f32::total_cmp);
                let q = |f: f64| tv[((tv.len() - 1) as f64 * f) as usize];
                let ice = cs.iter().filter(|&&c| biome[c] == ICE).count() as f64 / cs.len() as f64;
                eprintln!("lat {lo:>2}..{:>2} {}: {} cells, T p10 {:.1} p50 {:.1} p90 {:.1}, ice {ice:.3}", lo + 10, if sea { "sea " } else { "land" }, cs.len(), q(0.1), q(0.5), q(0.9));
            }
        }
    }
    lap("biomes", &mut times);
    let climate = super::climate::Climate { m: ma as u32, r: g.r, ground, water, theta: m.theta, swing: m.swing, rain: m.rain, state: air.state(), forces: p.air_forces };
    Life { temp, swing, rain, flow, wet, soil, biome, climate, times }
}

/// Each biome's share: of the land (lakes left out) for the land biomes, of the sea for the sea's.
pub fn shares(b: &Bake, l: &Life) -> [f64; ALL_BIOMES] {
    let mut a = [0f64; ALL_BIOMES];
    let (mut land, mut sea) = (0f64, 0f64);
    for c in 0..b.g.n() {
        if b.lake(c) {
            continue;
        }
        let ar = b.g.area(c as u32) as f64;
        // sea ice (ICE over the sea, ADR 0107) is no land biome's share
        if !(b.ocean[c] && l.biome[c] == ICE) {
            a[l.biome[c] as usize] += ar;
        }
        if b.ocean[c] { sea += ar } else { land += ar }
    }
    for (k, v) in a.iter_mut().enumerate() {
        *v /= if is_land(k as u8) { land } else { sea };
    }
    a
}

/// The land biome of a cell over the ice's line by ADR 0329's table: the heights, then the coast (a salt marsh or
/// mangrove where it is low, flat and sheltered: by a river's mouth or wet; else a beach on sand), then wet ground by its heat (bog, marsh, swamp), then
/// Whittaker's table by heat and rain with the bands between (steppe, forest tundra, temperate rain forest, dry
/// forest), montane forest under the tree line, and an oasis where a dry biome lies by a river. `tt` the jittered
/// mean temperature, `rr` the jittered rain, `h` the height, `sl` the slope.
#[allow(clippy::too_many_arguments)]
fn more_biome(p: &LifeParams, tt: f32, rr: f32, h: f32, sl: f32, soil: u8, wet: bool, to_sea: f32, to_river: f32) -> u8 {
    if h > p.alpine_m {
        return ALPINE;
    }
    if tt < p.t_tundra {
        return TUNDRA;
    }
    // a sheltered low coast: a river's mouth or wet ground by the sea (the soil there is the beach's sand)
    let low_coast = to_sea <= p.salt_m && h < p.beach_h && sl < p.wet_slope && (wet || to_river <= p.salt_m);
    if low_coast && tt >= p.t_cold {
        return if tt >= p.t_warm { MANGROVE } else { SALT_MARSH };
    }
    if soil == SAND && to_sea <= p.beach_m && h < p.beach_h {
        return BEACH;
    }
    if wet {
        return if tt < p.t_cold { BOG } else if tt < p.t_warm { WETLAND } else { SWAMP };
    }
    let base = if tt < p.t_cold {
        let r = p.r_cold;
        if rr < 0.5 * r[0] {
            if tt < 0.0 { TUNDRA } else { DESERT }
        } else if rr < r[0] {
            STEPPE
        } else if rr < r[1] {
            GRASSLAND
        } else if tt < p.t_tundra + p.forest_tundra_k {
            FOREST_TUNDRA
        } else {
            COLD_FOREST
        }
    } else if tt < p.t_warm {
        let r = p.r_temp;
        if rr < r[0] { DESERT } else if rr < r[1] { DRY_SCRUB } else if rr < r[2] { GRASSLAND } else if rr < 2.5 * r[2] { TEMPERATE_FOREST } else { TEMPERATE_RAIN }
    } else {
        let r = p.r_warm;
        if rr < r[0] { DESERT } else if rr < r[1] { DRY_SCRUB } else if rr < 0.5 * (r[1] + r[2]) { SAVANNA } else if rr < r[2] { DRY_FOREST } else { RAIN_FOREST }
    };
    match base {
        DESERT | DRY_SCRUB | SAVANNA | STEPPE if to_river <= p.oasis_m => OASIS,
        TEMPERATE_FOREST | GRASSLAND | TEMPERATE_RAIN | DRY_FOREST | RAIN_FOREST if h > p.alpine_m - p.montane_m => MONTANE,
        b => b,
    }
}

#[cfg(test)]
mod more_tests {
    use super::*;

    /// The capped search gives every cell within its cap the whole search's bits, and infinity past it: on a coast
    /// of noise over the seams, a few sources, none.
    #[test]
    fn the_distance_within_a_cap_is_the_whole_search_to_the_bit() {
        let g = Grid::new(48, 500.0);
        let land = noise(5, 3);
        let sources: [Box<dyn Fn(usize) -> bool>; 3] =
            [Box::new(|c| at(&land, g.d(c as u32), 3.0) > 0.0), Box::new(|c| c % 997 == 0), Box::new(|_| false)];
        for s in &sources {
            let all = distance(&g, s);
            for cap in [24.0, 64.0, 400.0, 1e9] {
                let part = distance_within(&g, s, cap);
                for c in 0..g.n() {
                    let want = if all[c] <= cap { all[c] } else { f32::INFINITY };
                    assert_eq!(part[c].to_bits(), want.to_bits(), "cell {c} cap {cap}: {} against {}", part[c], all[c]);
                }
            }
        }
    }

    /// ADR 0329's table: each later biome where its heat and water put it, and the old ones keep their places.
    #[test]
    fn the_later_biomes_lie_where_their_heat_and_water_put_them() {
        let p = LifeParams { alpine_m: 150.0, ..LifeParams::default() };
        let far = 1e9;
        // (temperature, rain, height, slope, soil, wet, to the sea, to a river) -> biome
        let at = |tt, rr, h, sl, soil, wet, sea, river| more_biome(&p, tt, rr, h, sl, soil, wet, sea, river);
        assert_eq!(at(0.0, 1.0, 20.0, 0.01, PEAT, true, far, far), BOG);
        assert_eq!(at(10.0, 1.0, 20.0, 0.01, CLAY, true, far, far), WETLAND, "the marsh");
        assert_eq!(at(25.0, 1.0, 20.0, 0.01, CLAY, true, far, far), SWAMP);
        assert_eq!(at(25.0, 1.0, 1.0, 0.01, SAND, false, 10.0, 20.0), MANGROVE, "a warm river mouth");
        assert_eq!(at(10.0, 1.0, 1.0, 0.01, SAND, true, 10.0, far), SALT_MARSH, "wet ground by a mild sea");
        assert_eq!(at(10.0, 1.0, 1.0, 0.01, SAND, false, 10.0, far), BEACH, "an open sandy coast stays a beach");
        assert_eq!(at(25.0, 0.5, 20.0, 0.1, LOAM, false, far, far), DRY_FOREST);
        assert_eq!(at(25.0, 0.3, 20.0, 0.1, LOAM, false, far, far), SAVANNA);
        assert_eq!(at(25.0, 1.0, 20.0, 0.1, LOAM, false, far, far), RAIN_FOREST);
        assert_eq!(at(2.0, 0.04, 20.0, 0.1, LOAM, false, far, far), STEPPE);
        assert_eq!(at(2.0, 0.01, 20.0, 0.1, SAND, false, far, far), DESERT);
        assert_eq!(at(10.0, 1.0, 20.0, 0.1, LOAM, false, far, far), TEMPERATE_RAIN);
        assert_eq!(at(10.0, 0.4, 20.0, 0.1, LOAM, false, far, far), TEMPERATE_FOREST);
        assert_eq!(at(-5.0, 0.5, 20.0, 0.1, LOAM, false, far, far), FOREST_TUNDRA);
        assert_eq!(at(2.0, 0.5, 20.0, 0.1, LOAM, false, far, far), COLD_FOREST);
        assert_eq!(at(10.0, 0.4, 130.0, 0.1, LOAM, false, far, far), MONTANE);
        assert_eq!(at(10.0, 0.4, 160.0, 0.1, LOAM, false, far, far), ALPINE);
        assert_eq!(at(25.0, 0.01, 20.0, 0.1, SAND, false, far, 10.0), OASIS, "a river through the desert");
        assert_eq!(at(25.0, 0.01, 20.0, 0.1, SAND, false, far, 100.0), DESERT);
        assert!((0..=255u8).filter(|&b| is_land(b)).count() == 22 && named(OASIS).unwrap().0 == "oasis");
    }
}

#[cfg(test)]
mod air_tests {
    use super::*;

    /// A new world's air starts from the bake's year with its wind (ADR 0264): the live grid at the map's state blows as
    /// the coarse year it was handed blew, not as two days from rest (the forces take about ten to stir up).
    #[test]
    fn the_maps_live_air_blows_as_its_year() {
        // the 8 km planet new worlds are (ADR 0265; the ice caps' test bakes it too)
        let map = crate::bake::get_at(1337, crate::bodies::NEW_TERRA, crate::world::GENERATION);
        let a = map.climate.as_ref().unwrap().air().unwrap();
        let sea: Vec<usize> = (0..a.n).filter(|&c| a.water[c] == 1.0).collect();
        let mean = sea.iter().map(|&c| { let (e, n) = a.surface_wind(c); (e * e + n * n).sqrt() }).sum::<f32>() / sea.len() as f32;
        eprintln!("the map's live sea wind {mean} m/s");
        assert!(mean > 4.0, "the map's live sea wind {mean} m/s (2.4 from two days of rest)");
    }

    /// Other lengths of the bake's climate on one seed's land, by hand: each `share of the year:days before it:step` of
    /// TRIALS against the first (the second by default is the first a day longer in its start: the weather's chance
    /// alone), their seconds, means, biomes' shares of the land, cells of another biome, and a picture each in out/
    /// (BAKE_SEED=, BAKE_N=; cargo test -p engine --profile play --lib climate_trials -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn climate_trials() {
        let env = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
        let (seed, n): (u64, u32) = (env("BAKE_SEED", "4242").parse().unwrap(), env("BAKE_N", "12288").parse().unwrap());
        let lp = crate::bake::land::Params::default().on(n as i32);
        let b = crate::bake::land::erosion(crate::bake::land::crust(n, seed, &lp), n, seed, &lp);
        let year = crate::world::year_of(n as i32, crate::world::REAL);
        let mut first: Option<(Life, [f64; ALL_BIOMES])> = None;
        for trial in env("TRIALS", "0.5:18:10;0.5:19:10").split(';') {
            let [share, spin, dt]: [f64; 3] = trial.split(':').map(|x| x.parse().unwrap()).collect::<Vec<_>>().try_into().unwrap();
            let p = LifeParams { year, alpine_m: 150.0, air_year: share, air_spin: spin as usize, air_dt: dt as f32, ..LifeParams::default() };
            let t = Instant::now();
            let y = climate(&b, &p);
            let secs = t.elapsed().as_secs_f64();
            let l = life_of(&b, seed, &p, y);
            let (c, s) = (&l.climate, shares(&b, &l));
            let mean = |v: &[f32]| v.iter().map(|&x| x as f64).sum::<f64>() / v.len() as f64;
            let land: Vec<usize> = (0..b.g.n()).filter(|&c| b.land(c)).collect();
            let ice = |l: &Life| (0..b.g.n()).filter(|&c| l.biome[c] == ICE).count() as f64 * 100.0 / b.g.n() as f64;
            eprintln!("trial {trial}: {secs:.2} s; air {:.2} C, day swing {:.2} K, rain {:.3} mm a day, ice {:.2} % of the planet", mean(&c.theta), mean(&c.swing), mean(&c.rain), ice(&l));
            if let Some((l0, s0)) = &first {
                let other = land.iter().filter(|&&c| l.biome[c] != l0.biome[c]).count() as f64 * 100.0 / land.len() as f64;
                let rms = |a: &[f32], b: &[f32]| (land.iter().map(|&c| ((a[c] - b[c]) as f64).powi(2)).sum::<f64>() / land.len() as f64).sqrt();
                let mut d: Vec<(f64, u8)> = (0..ALL_BIOMES).filter(|&k| is_land(k as u8)).map(|k| ((s[k] - s0[k]) * 100.0, k as u8)).collect();
                d.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
                let d: Vec<String> = d[..5].iter().map(|&(d, k)| format!("{} {:.2}{d:+.2}", named(k).unwrap().0, s0[k as usize] * 100.0)).collect();
                eprintln!("    {other:.2} % of land cells another biome; rms temp {:.3} C, rain {:.3} mm; shares moved most: {}", rms(&l.temp, &l0.temp), rms(&l.rain, &l0.rain), d.join(", "));
            }
            let (w, h) = (1600usize, 800usize);
            let mut img = crate::bake::pictures::Img { w, h, px: vec![[0; 3]; w * h] };
            for (k, px) in img.px.iter_mut().enumerate() {
                let (lon, lat) = (((k % w) as f64 + 0.5) / w as f64 * std::f64::consts::TAU, (0.5 - ((k / w) as f64 + 0.5) / h as f64) * std::f64::consts::PI);
                *px = named(l.biome[b.g.locate(glam::DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin())) as usize]).unwrap().1;
            }
            img.save(&format!("{}/../../out/climate-{seed}-{n}-{}.png", env!("CARGO_MANIFEST_DIR"), trial.replace(':', "-"))).unwrap();
            if first.is_none() {
                first = Some((l, s));
            }
        }
    }

    /// The bake runs its air twice as coarse as the live grid from generation 14 (a year of weather was 147 s of
    /// the 4 km planet's 187, 531 of the 8 km one's): half the cells a face edge on the real planets, the same
    /// grid where the live one is already at its least.
    #[test]
    fn the_bakes_air_is_half_the_live_grids_cells_a_face_edge() {
        assert_eq!(air_cells(6144.0, 128.0, 2), (48, 24));
        assert_eq!(air_cells(12288.0, 128.0, 2), (96, 48));
        assert_eq!(air_cells(1536.0, 128.0, 2), (12, 8));
        assert_eq!(air_cells(768.0, 128.0, 2), (8, 8));
        assert_eq!(air_cells(6144.0, 128.0, 1), (48, 48));
    }
}
