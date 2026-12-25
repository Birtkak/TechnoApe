//! The bake of a planet with continents (worldgen.md stages 1 to 8, ADR 0042, 0043): plates, erosion, the
//! sea, rivers and lakes (`land`), the climate from the air grid (`air`), water on land, soil and biomes
//! (`life`). What the game keeps of it is a `Map`: per 8 m cell the height over the sea and the biome,
//! with mips of the heights for far chunks, and where players start. A bake is deterministic from (seed,
//! planet) on one machine; the server bakes or loads it, clients get it from the server (a local one shares
//! it in memory), and it is kept on disk by its hash.
use crate::same::Same;
pub mod air;
pub mod climate;
pub mod crusts;
pub mod dwarfs;
pub mod grid;
pub mod europa;
pub mod ganymede;
pub mod icy;
pub mod io;
pub mod jovian;
pub mod land;
mod lanes;
pub mod life;
pub mod luna;
pub mod mars;
pub mod venus;
pub mod mercury;
pub mod miranda;
pub mod outer;
pub mod pictures;
pub mod rivers;
pub mod rock;
pub mod rubble;
mod steps;
pub mod triton;
pub mod saturn;
pub mod small;
pub mod start;
pub mod swamp;
pub mod titan;
pub mod ground;
pub mod volcano;

pub use climate::Climate;
pub use rivers::{Lines, Reach};
use crate::world::fold;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, Weak};

/// Changes whenever the bake's code or parameters change its output; a save names its map by hash. 3: climate over a
/// year with seasons (W3). 4: lakes and river flow (W5, ADR 0059). 5: rock provinces (W4, ADR 0063). 6: stretched peaks
/// (ADR 0105, `land::STRETCH_FROM`; `Map::bake_v5`). 7: polar caps (ADR 0107; `Map::bake_v6`). 8: real gravity's year
/// (ADR 0180, `world::REAL`, `world::year_of`; earlier worlds play on 7: `get_at`, `Map::bake_v7`). 9: volcanoes on the
/// arcs (`volcano`, draft 2026-11-23; before generation 10, plays on 8: `Map::bake_v8`). 10: water
/// table and springs (ADR 0190, `ground`; before generation 12, on 9: `Map::bake_v9`). 11:
/// coarse air year (ADR 0204; before generation 14, on 10: `Map::bake_v10`). 12: hill country (ADR
/// 0207: shields' rise, hills, stretch from 10 m, tree line at 150 m; generation 14 plays on 11: `Map::bake_v11`). 13:
/// gentle rise (draft gentle-rise, `land::rise`; generation 15 plays on 12: `Map::bake_v12`). 14: rest flow from air
/// runoff (ADR 0236 stage 3, `land::Params::rest_from_air`; before generation 22, on 13:
/// `Map::bake_v13`). 15: wind by forces (ADR 0264, `land::Params::wind_forces`; before generation 23,
/// on 14: `Map::bake_v14`). 16: 8 km and larger on 12 m cells, 24 fine steps (ADR 0292,
/// `land::Params::huge`; before generation 25, on 15: `Map::bake_v15`). 17: 10 m cells (ADR 0293;
/// generation 25 plays on 16: `Map::bake_v16`). 18: wider rivers (ADR 0295, `rivers::WIDE`; generation 26 plays on 17:
/// `Map::bake_v17`). 19: 8 km land scaled, 48 fine steps, rise as wide as the planet (ADR 0320,
/// `land::Params::rise_scaled`; generation 27 plays on 18: `Map::bake_v18`). 20: island chains (ADR 0328,
/// `land::Params::isles`; generation 28 plays on 19: `Map::bake_v19`) and later biomes (ADR 0329, `life::MORE`). 21:
/// swamp pools 1 to 4 m deep (`swamp`; generation 29 plays on 20: `Map::bake_v20`). 22: climate over half the year (ADR
/// 0456, `land::Params::half_year`; generation 30 plays on 21: `Map::bake_v21`). 23: relief softened in desert patches
/// before the water table (generation 31 plays on 22). 24: table solved coarse to fine (ADR 0465). 25: the same
/// bake with maths that rounds the same on every system (`crate::same`; generations 33 to 36 play on 24: `Map::bake_v24`). 26: the same bake, its steep rivers
/// falling over a lip into a gorge (`rivers::falls`; generation 37 plays on 25: `Map::bake_v25`).
/// 24 and older are baked with the system's own (`old`). Versions 1 to 17, and worlds before generation 27 on them, are
/// dropped (ADR 0470).
pub const VERSION: u32 = 26;
/// Terra's map before rivers fell in falls (`rivers::falls`): the same bake, its rivers' beds as they were.
pub const BEFORE_FALLS: u32 = 25;

/// Spawn's longitude reach from the +y meridian, radians (about 26 degrees: 9 am at world time 0 is then 7 to 11 am at
/// the spawn). shortcut: until the sky's clock takes the spawn's own longitude (sky.rs).
const SPAWN_LON: f64 = 0.45;

/// Where maps are kept, relative to the game's folder (next to the saves).
pub const DIR: &str = "saves/bakes";

#[derive(Serialize, Deserialize, Default)]
pub struct Map {
    pub version: u32,
    pub seed: i32,
    /// The planet's columns per face edge.
    pub n: i32,
    /// Cells per face edge; cell (f, i, j) is index (f * m + j) * m + i, on the engine's face axes.
    pub m: u32,
    /// Metres over the sea level: the ground (a lake's bed under its water, `lakes`).
    pub h: Vec<f32>,
    /// The biome (`life::ICE` .. `life::REEF`, the rows of `data/biomes.toml`).
    pub biome: Vec<u8>,
    /// Where players start: a unit direction from the centre (`spawn`).
    pub spawn: [f64; 3],
    /// The river cells (since version 2; ADR 0056), downstream first: a cell's `to` comes before it when it
    /// is a river cell too.
    pub rivers: Vec<Reach>,
    /// The lakes' cells and each one's level, metres over the sea, sorted (since version 4; ADR 0059). `h`
    /// holds the bed under the water; before version 4 a lake was a flat at its level and held none.
    pub lakes: Vec<(u32, f32)>,
    /// Air columns, the year's climate and air state at world time 0 (since version 3, W3); None on older maps.
    pub climate: Option<Climate>,
    /// Each cell's rock province (`rock::SHIELD` .. `rock::OCEAN`, the rows of `data/rocks.toml`; since
    /// version 5, ADR 0063); empty on an older map, whose rock is the biomes' plain stone.
    pub rock: Vec<u8>,
    /// The climate's air columns (`Climate::grid`), built on load.
    #[serde(skip)]
    pub air: Option<grid::Grid>,
    /// The rivers' lines and beds, from `rivers` and `h`.
    #[serde(skip)]
    pub lines: Lines,
    /// The heights halved again and again (2 x 2 means), for chunks whose columns are wider than a cell.
    #[serde(skip)]
    pub mips: Vec<Vec<f32>>,
    /// How rough each cell's ground is, metres of detail (`rough`, ADR 0058); empty on a map of version 1,
    /// whose ground keeps the uniform detail of ADR 0043.
    #[serde(skip)]
    pub rough: Vec<f32>,
    /// Luna's lava tubes (`luna::VERSION` maps only): balls of air as (cell, depth of the middle under the
    /// cell's ground, radius), metres. A Terra map's bytes do not hold the field.
    #[serde(skip)]
    pub tubes: Vec<(u32, f32, f32)>,
    /// Terra's volcanoes (version 9 on; written after the map, as Luna's tubes are).
    #[serde(skip)]
    pub volcanoes: Vec<volcano::Volcano>,
    /// The water table, metres over the sea a cell (`ground::DRY` on tight rock; version 10 on, written after the
    /// volcanoes): the rest of the ground's Darcy flow (ADR 0190). Empty on an older map: its world is dry.
    #[serde(skip)]
    pub table: Vec<f32>,
    /// How the table's solve ended (version 10 on, written after the table): its sweeps and its residual, metres
    /// (`ground::Aquifer::residual`). Settled when the sweeps are under `ground::SWEEPS`; a field not settled is kept.
    #[serde(skip)]
    pub solve: (u32, f32),
    /// FNV of the bytes it was read from or would be written as.
    #[serde(skip)]
    pub hash: u64,
    /// The flat world's map (`flat`): no cave, ore, plant or clutter stands on it. Made in memory, never kept.
    #[serde(skip)]
    pub flat: bool,
}

impl Map {
    /// Bakes Terra's planet of `n` columns per face edge from `seed` (her stages, `Stage::TERRA`). Seconds: 22 for
    /// the 4 km planet on 8 threads.
    pub fn bake(seed: i32, n: i32) -> Map {
        Map::bake_with(seed, n, &land::Params::default())
    }
    /// `bake` with other land parameters (tests: smaller rivers on a small planet).
    pub fn bake_with(seed: i32, n: i32, p: &land::Params) -> Map {
        run_with(&Stage::TERRA, seed, n, p, crate::world::year_of(n, crate::world::REAL))
    }
    /// The map of version `v`, 18 to 24, baked from `p` as it was: with the system's own maths (`old`).
    fn bake_old(seed: i32, n: i32, v: u32, p: &land::Params) -> Map {
        old_map(v, || run_with(&Stage::TERRA, seed, n, p, crate::world::year_of(n, crate::world::REAL)))
    }
    /// The map of version 25, before its rivers fell in falls: the worlds of generation 37.
    pub fn bake_v25(seed: i32, n: i32) -> Map {
        // (the same land as 26: its map read back and relabelled, never baked twice)
        let mut m = Map::from_bytes(&get(seed, n).to_bytes()).expect("a map of this version reads back");
        m.version = BEFORE_FALLS;
        m.finish(&m.to_bytes());
        m
    }
    /// The map of version 24, before maths that rounds the same everywhere: the worlds of generations 33 to 36.
    pub fn bake_v24(seed: i32, n: i32) -> Map {
        Map::bake_old(seed, n, 24, &land::Params::default())
    }
    /// The map of version 23, its water table solved on the finest grid alone (before ADR-to-come's nested solve).
    pub fn bake_v23(seed: i32, n: i32) -> Map {
        Map::bake_old(seed, n, 23, &land::Params::before_nested_water())
    }
    /// The map of version 22, before desert hills were softened.
    pub fn bake_v22(seed: i32, n: i32) -> Map {
        Map::bake_old(seed, n, 22, &land::Params::before_desert_hills())
    }
    /// The bake of version 21, its climate over the whole year: the map of the worlds of generation 30.
    pub fn bake_v21(seed: i32, n: i32) -> Map {
        Map::bake_old(seed, n, 21, &land::Params::before_half_year())
    }
    /// The bake of version 20, before the swamps stood in water: the map of the worlds of generation 29.
    pub fn bake_v20(seed: i32, n: i32) -> Map {
        Map::bake_old(seed, n, 20, &land::Params::before_swamps())
    }
    /// The bake of version 19, before the island chains (ADR 0328): the map of the worlds of generation 28.
    pub fn bake_v19(seed: i32, n: i32) -> Map {
        Map::bake_old(seed, n, 19, &land::Params::before_isles())
    }
    /// Bake of version 18, before the 8 km planet's land was scaled (ADR 0320): the map of generation 27 worlds.
    pub fn bake_v18(seed: i32, n: i32) -> Map {
        // (up to 4 km the same land as 19: its map read back and relabelled, never baked twice)
        if n <= 6144 {
            let mut m = Map::from_bytes(&get_at(seed, n, crate::world::SCALED_LAND).to_bytes()).expect("a map of this version reads back");
            m.version = 18;
            m.finish(&m.to_bytes());
            return m;
        }
        Map::bake_old(seed, n, 18, &land::Params::before_scaled())
    }
    /// The year its climate was baked over, seconds: real gravity's on Terra's maps from version 8, else the hand-set
    /// YEAR (a test's land labelled 7, baked over it: `world::baked_tests`'s `MAP_1536`).
    pub fn year(&self) -> f64 {
        if (8..=VERSION).contains(&self.version) { crate::world::year_of(self.n, crate::world::REAL) } else { crate::sky::YEAR }
    }
    /// The map of a bake on plates once its `life` stage has run (`run_with`).
    fn of_life(seed: i32, n: i32, swamps: bool, version: u32, mut b: land::Bake, l: life::Life, volcanoes: Vec<volcano::Volcano>, (table, solve): (Vec<f32>, (u32, f32)), t: std::time::Instant) -> Map {
        let mut h = b.h.clone();
        let mut lakes: Vec<(u32, f32)> = (0..b.g.n()).filter(|&c| b.lake(c)).map(|c| (c as u32, b.lvl[c])).collect();
        let flow = l.flow.clone();
        let spawn = spawn(&b, &l);
        b.life = Some(l);
        let biome = std::mem::take(&mut b.life.as_mut().unwrap().biome);
        let climate = Some(b.life.as_ref().unwrap().climate.clone());
        let rivers = b.rivers.iter().filter(|r| b.land(r.cell as usize)).map(|r| Reach { cell: r.cell, to: r.to, area: r.area, flow: flow[r.cell as usize] }).collect();
        let rivers: Vec<Reach> = rivers;
        if swamps {
            swamp::pools(seed, b.g.m as u32, &mut h, &biome, &rivers, &mut lakes);
        }
        let rock = std::mem::take(&mut b.rock);
        let version = if table.is_empty() { 9 } else { version };
        let mut map = Map { version, seed, n, m: b.g.m as u32, h, biome, spawn, rivers, lakes, climate, rock, volcanoes, table, solve, ..Map::empty() };
        map.finish(&map.to_bytes());
        eprintln!("[bake] seed {seed} planet {n}: {:.1} s", t.elapsed().as_secs_f64());
        map
    }
    /// A map with nothing in it, for `..Map::empty()`.
    pub fn empty() -> Map {
        Map { version: VERSION, spawn: [0.0, 1.0, 0.0], ..Map::default() }
    }
    /// Its bytes in the layout of its version (an older map as it was read, so its hash holds).
    pub fn to_bytes(&self) -> Vec<u8> {
        match self.version {
            v if luna::is(v) || mars::is(v) => postcard::to_stdvec(&(self, &self.tubes)),
            v if crusts::is(v) => postcard::to_stdvec(&(self, &self.tubes, &self.volcanoes)),
            VERSION | BEFORE_FALLS | 24 | 23 | 22 | 21 | 20 | 19 | 18 => postcard::to_stdvec(&(self, &self.volcanoes, &self.table, self.solve)),
            _ => postcard::to_stdvec(self),
        }
        .expect("a map serialises")
    }
    /// A map of this version or of 18 to 24 (Terra's), or Luna's, Mars's or an icy body's: a save carries on on the
    /// ground it was played on. Terra's versions 1 to 17 are no longer read (ADR 0470).
    pub fn from_bytes(b: &[u8]) -> Result<Map, String> {
        let version = postcard::take_from_bytes::<u32>(b).map_err(|e| format!("not a map: {e}"))?.0;
        let mut m: Map = match version {
            v if icy::is(v) || mercury::is(v) || venus::is(v) => postcard::from_bytes::<Map>(b).map_err(|e| format!("not a map: {e}"))?,
            VERSION | BEFORE_FALLS | 24 | 23 | 22 | 21 | 20 | 19 | 18 => {
                let (m, rest) = postcard::take_from_bytes::<Map>(b).map_err(|e| format!("not a map: {e}"))?;
                let (volcanoes, rest) = postcard::take_from_bytes(rest).map_err(|e| format!("not a map's volcanoes: {e}"))?;
                let (table, solve) = postcard::from_bytes(rest).map_err(|e| format!("not a map's water table: {e}"))?;
                Map { volcanoes, table, solve, ..m }
            }
            v if luna::is(v) || mars::is(v) => {
                let (m, rest) = postcard::take_from_bytes::<Map>(b).map_err(|e| format!("not a map: {e}"))?;
                Map { tubes: postcard::from_bytes(rest).map_err(|e| format!("not a map's tubes: {e}"))?, ..m }
            }
            v if crusts::is(v) => {
                let (m, rest) = postcard::take_from_bytes::<Map>(b).map_err(|e| format!("not a map: {e}"))?;
                let (tubes, volcanoes) = postcard::from_bytes(rest).map_err(|e| format!("not a map's tubes and volcanoes: {e}"))?;
                Map { tubes, volcanoes, ..m }
            }
            v => return Err(format!("a map of version {v} that does not read")),
        };
        // a planet the engine can make (`Body::new`), its cells' indices within u32: the largest real planet,
        // 12288 columns, has m = 1536
        if !(1..=4096).contains(&m.m) || !(1..=32768).contains(&m.n) || m.n % crate::world::CS != 0 {
            return Err(format!("a map of {} columns and {} cells per face edge", m.n, m.m));
        }
        let cells = 6 * m.m as usize * m.m as usize;
        if let Some(c) = &mut m.climate {
            (c.forces, c.hot, c.cold) = (m.version < 100 || venus::is(m.version) || titan::is(m.version), venus::is(m.version), titan::is(m.version));
            c.check()?;
        }
        let known = (18..=VERSION).contains(&m.version) || luna::is(m.version) || mars::is(m.version) || icy::is(m.version) || mercury::is(m.version) || venus::is(m.version) || crusts::is(m.version);
        // a river drains into a neighbouring cell (bytes from a server: a far one would build a huge index)
        let mm = m.m as i32;
        let next_to = |r: &Reach| {
            let (f, i, j) = ((r.cell / (m.m * m.m)) as usize, (r.cell % m.m) as i32, ((r.cell / m.m) % m.m) as i32);
            (-1..=1).any(|dj| (-1..=1).any(|di| {
                let (f, i, j) = fold(f, i + di, j + dj, mm);
                (f as u32 * m.m + j as u32) * m.m + i as u32 == r.to
            }))
        };
        let bad = m.rivers.iter().any(|r| r.cell as usize >= cells || r.to as usize >= cells || !(r.area.is_finite() && r.area > 0.0) || !(r.flow.is_finite() && r.flow >= 0.0) || !next_to(r))
            || m.lakes.iter().any(|&(c, l)| c as usize >= cells || !l.is_finite())
            || m.lakes.windows(2).any(|w| w[0].0 >= w[1].0)
            || m.tubes.iter().any(|&(c, d, r)| c as usize >= cells || !(d.is_finite() && d.abs() < 64.0) || !(r > 0.0 && r < 16.0))
            || m.volcanoes.iter().any(|v| !v.sane(cells))
            || (18..=VERSION).contains(&m.version) != (m.table.len() == cells)
            || m.table.iter().any(|t| !t.is_finite())
            // (heights a generation reads, biomes an index into `biomes::ROWS`, a spawn a unit direction)
            || m.h.iter().any(|h| !h.is_finite())
            || m.biome.iter().any(|&b| b as usize >= crate::biomes::ROWS.biomes.len())
            || !m.spawn.iter().all(|c| c.is_finite()) || (m.spawn.iter().map(|c| c * c).sum::<f64>().sqrt() - 1.0).abs() > 1e-3;
        // Luna's maps (`luna::VERSION`) hold no rock provinces (her rock is her kinds', `Map::rock`); Terra's are
        // Terra's; a planet's crust (`mars::VERSION`) and an icy body's (`icy::VERSION`) have none yet.
        let rocks = if !m.crust() { m.rock.len() == cells && m.rock.iter().all(|&r| r <= rock::OCEAN) } else { m.rock.is_empty() };
        let kinds = match m.version {
            v if mars::is(v) => m.biome.iter().all(|k| (mars::HIGHLAND..=mars::FROST).contains(k)),
            v if venus::is(v) => m.biome.iter().all(|k| (venus::PLAIN..=venus::CRATER).contains(k)) && m.climate.is_some(),
            v if mercury::is(v) => m.biome.iter().all(|&k| k >= mercury::FIRST && ((k - mercury::FIRST) as usize) < mercury::KINDS.len()),
            v if icy::is(v) => m.biome.iter().all(|k| (icy::PLAIN..=icy::FROST).contains(k)) && m.tubes.is_empty(),
            v => crusts::of(v).is_none_or(|c| m.biome.iter().all(|&k| c.has(k))),
        };
        if !known || bad || !rocks || !kinds || m.h.len() != cells || m.biome.len() != cells {
            return Err(format!("a map of version {} with {} cells, not {VERSION} and {cells}", m.version, m.h.len()));
        }
        m.finish(b);
        Ok(m)
    }
    fn finish(&mut self, bytes: &[u8]) {
        // (byte after byte, so on one thread: beside the rest)
        let (hash, ()) = rayon::join(
            || crate::world::fnv(crate::world::FNV0, bytes),
            // (an older map's roughness by the system's maths, baked or read from its file: from 1e-5 m of height a cave goes
            // another way, once in some thousand walks)
            || if same_maths(self.version) { crate::same::on_this_thread(false, || self.derive()) } else { crate::same::system(|| self.derive()) },
        );
        self.hash = hash;
    }
    /// What is made of a map's own cells: its mips, its lines, its roughness and its air's grid.
    fn derive(&mut self) {
        self.mips.clear();
        let mut m = self.m as usize;
        while m.is_multiple_of(2) && m > 2 {
            let src = self.mips.last().unwrap_or(&self.h);
            let h = m / 2;
            let next: Vec<f32> = (0..6 * h * h)
                .into_par_iter()
                .map(|c| {
                    let (f, i, j) = (c / (h * h), c % h, (c / h) % h);
                    let at = |a: usize, b: usize| src[(f * m + 2 * j + b) * m + 2 * i + a];
                    (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25
                })
                .collect();
            self.mips.push(next);
            m = h;
        }
        self.lines = Lines::new(self);
        self.rough = self.roughs();
        self.air = self.climate.as_ref().map(Climate::grid);
    }
    /// Year's climate at face point (x, y), in cells: surface air's potential temperature (C at sea level, less
    /// `air::Params::lapse` a metre over sea), day swing (K), rain (mm a day); None before the climate.
    pub fn climate_at(&self, face: usize, x: f64, y: f64) -> Option<(f32, f32, f32)> {
        let (c, g) = (self.climate.as_ref()?, self.air.as_ref()?);
        Some(c.at(g, grid::Grid::bare(self.m as usize, c.r).dir_at(face, x, y)))
    }
    /// The share of open water round face point (x, y), 0 to 1 (`Climate::water_at`): what sets how long the
    /// season trails the sun there (`sky::season_lag`). None on a map from before the climate.
    pub fn sea_share(&self, face: usize, x: f64, y: f64) -> Option<f32> {
        let (c, g) = (self.climate.as_ref()?, self.air.as_ref()?);
        Some(c.water_at(g, grid::Grid::bare(self.m as usize, c.r).dir_at(face, x, y)).clamp(0.0, 1.0))
    }
    /// The baked year's mean temperature at the ground of the cell that holds face point (x, y), C: what the
    /// bake chose the biome by (`life::Life::temp`, a lake's cell at its level).
    pub fn temp(&self, face: usize, x: f64, y: f64) -> Option<f32> {
        self.climate.as_ref()?;
        let m = self.m as usize;
        let (i, j) = ((x.floor().max(0.0) as usize).min(m - 1), (y.floor().max(0.0) as usize).min(m - 1));
        // (the temperature alone: `climate_at` smooths the swing and the rain too, and this is asked a column)
        let (c, g) = (self.climate.as_ref()?, self.air.as_ref()?);
        let theta = c.theta_at(g, grid::Grid::bare(self.m as usize, c.r).dir_at(face, i as f64 + 0.5, j as f64 + 0.5));
        Some(theta - c.params().cool(self.h[(face * m + j) * m + i]))
    }
    /// The slope (rise over run) of cell (f, i, j), from its four neighbours (across the seams too).
    fn cell_slope(&self, f: usize, i: i32, j: i32) -> f32 {
        let m = self.m as i32;
        let at = |i: i32, j: i32| {
            let (f, i, j) = fold(f, i, j, m);
            self.h[(f * m as usize + j as usize) * m as usize + i as usize]
        };
        (at(i + 1, j) - at(i - 1, j)).hypot_same(at(i, j + 1) - at(i, j - 1)) / (2.0 * self.n as f32 / m as f32)
    }
    /// The slope of the cell that holds face point (x, y) in cells: the ground's lie (a bed under water, ADR 0086).
    pub fn slope(&self, face: usize, x: f64, y: f64) -> f32 {
        let m = self.m as i32;
        self.cell_slope(face, (x.floor() as i32).clamp(0, m - 1), (y.floor() as i32).clamp(0, m - 1))
    }
    /// Every cell's `rough`, from its slope.
    fn roughs(&self) -> Vec<f32> {
        let m = self.m as i32;
        (0..self.h.len())
            .into_par_iter()
            .map(|c| {
                let (f, i, j) = (c / (m * m) as usize, c as i32 % m, (c as i32 / m) % m);
                rough(self.cell_slope(f, i, j), self.biome[c], self.h[c])
            })
            .collect()
    }
    /// The heights of mip `k` (0 the cells themselves) and its cells per face edge.
    fn level(&self, k: usize) -> (&[f32], i32) {
        let k = k.min(self.mips.len());
        (if k == 0 { &self.h } else { &self.mips[k - 1] }, (self.m >> k) as i32)
    }
    /// Metres over the sea at face point (x, y) in cells of mip `k` (x = 0.5 the middle of cell 0), a
    /// Catmull-Rom spline through the 4 x 4 cells around it; cells past the face fold over its seam.
    pub fn height(&self, face: usize, x: f64, y: f64, k: usize) -> f32 {
        self.spline::<false>(face, x, y, k).0
    }
    /// `height` at mip 0 with the ground's roughness there (`rough`), on the same spline: no step at a cell's
    /// border. Only on a map with `rough` (version 2 on).
    pub fn height_rough(&self, face: usize, x: f64, y: f64) -> (f32, f32) {
        self.spline::<true>(face, x, y, 0)
    }
    fn spline<const R: bool>(&self, face: usize, x: f64, y: f64, k: usize) -> (f32, f32) {
        let (h, m) = self.level(k);
        let (x, y) = (x / (1u32 << k.min(self.mips.len())) as f64 - 0.5, y / (1u32 << k.min(self.mips.len())) as f64 - 0.5);
        let (i0, j0) = (x.floor() as i32, y.floor() as i32);
        let (tx, ty) = ((x - i0 as f64) as f32, (y - j0 as f64) as f32);
        let w = |t: f32| [((-0.5 * t + 1.0) * t - 0.5) * t, (1.5 * t - 2.5) * t * t + 1.0, ((-1.5 * t + 2.0) * t + 0.5) * t, (0.5 * t - 0.5) * t * t];
        let (wx, wy) = (w(tx), w(ty));
        let (mut s, mut r) = (0.0, 0.0);
        // inside the face no cell of the 16 folds over a seam (the same cells in the same order)
        let inside = i0 >= 1 && j0 >= 1 && i0 + 2 < m && j0 + 2 < m;
        for (b, wb) in wy.iter().enumerate() {
            let (mut row, mut rr) = (0.0, 0.0);
            for (a, wa) in wx.iter().enumerate() {
                let (f, i, j) = if inside { (face, i0 - 1 + a as i32, j0 - 1 + b as i32) } else { fold(face, i0 - 1 + a as i32, j0 - 1 + b as i32, m) };
                let c = (f * m as usize + j as usize) * m as usize + i as usize;
                row += wa * h[c];
                if R {
                    rr += wa * self.rough[c];
                }
            }
            s += wb * row;
            r += wb * rr;
        }
        // the spline overshoots a little next to a calm cell
        (s, r.max(0.0))
    }
    /// Whether it is an airless crust's map, Luna's, a planet's (Mars's, Venus's) or an icy body's: no sea on it.
    pub fn crust(&self) -> bool {
        let v = self.version;
        luna::is(v) || mars::is(v) || icy::is(v) || venus::is(v) || mercury::is(v) || crusts::is(v)
    }
    /// The rock province of the cell that holds face point (x, y), in cells; None on a map from before the rock.
    /// Mars's from her kinds (`mars::province`), Mercury's from its, Luna's from hers (`luna::province`; a world asks it from generation 4, `Body::rock_at`).
    pub fn rock(&self, face: usize, x: f64, y: f64) -> Option<u8> {
        if luna::is(self.version) {
            return Some(luna::province(self.biome(face, x, y)));
        }
        if mars::is(self.version) {
            return Some(mars::province(self.biome(face, x, y)));
        }
        if venus::is(self.version) {
            return Some(venus::province(self.biome(face, x, y)));
        }
        if mercury::is(self.version) {
            return Some(mercury::province(self.biome(face, x, y)));
        }
        if let Some(c) = crusts::of(self.version) {
            return c.rock(self.biome(face, x, y));
        }
        if self.rock.is_empty() {
            return None;
        }
        let m = self.m as i32;
        let (f, i, j) = fold(face, x.floor() as i32, y.floor() as i32, m);
        Some(self.rock[(f * m as usize + j as usize) * m as usize + i as usize])
    }
    /// The cell index that holds face point (x, y), in cells (folded over the seams).
    pub fn cell(&self, face: usize, x: f64, y: f64) -> usize {
        let m = self.m as i32;
        let (f, i, j) = fold(face, x.floor() as i32, y.floor() as i32, m);
        (f * m as usize + j as usize) * m as usize + i as usize
    }
    /// The water table at face point (x, y) in cells, metres over the sea (ADR 0190): bilinear between the four cells'
    /// middles round it, the nearest cell's where one of them is on tight rock; None there, or on a map without one.
    pub fn table_at(&self, face: usize, x: f64, y: f64) -> Option<f32> {
        if self.table.is_empty() {
            return None;
        }
        let near = self.table[self.cell(face, x, y)];
        if near == ground::DRY {
            return None;
        }
        let (x0, y0) = ((x - 0.5).floor(), (y - 0.5).floor());
        let (fx, fy) = ((x - 0.5 - x0) as f32, (y - 0.5 - y0) as f32);
        let t = |dx: f64, dy: f64| self.table[self.cell(face, x0 + dx + 0.5, y0 + dy + 0.5)];
        let c = [t(0.0, 0.0), t(1.0, 0.0), t(0.0, 1.0), t(1.0, 1.0)];
        if c.contains(&ground::DRY) {
            return Some(near);
        }
        Some((c[0] * (1.0 - fx) + c[1] * fx) * (1.0 - fy) + (c[2] * (1.0 - fx) + c[3] * fx) * fy)
    }
    /// The biome of the cell that holds face point (x, y), in cells.
    pub fn biome(&self, face: usize, x: f64, y: f64) -> u8 {
        let m = self.m as i32;
        let (f, i, j) = fold(face, x.floor() as i32, y.floor() as i32, m);
        self.biome[(f * m as usize + j as usize) * m as usize + i as usize]
    }
}

/// A stage of the one bake (0165-bake-stages; planet-model.md section 3): a body's row lists its stages in order
/// (`data/bodies.toml` `stages`); `run` calls each on what came before. Crusts: `plates` (Terra's) and `crust` (Luna's,
/// no plates); `check` says which stage needs which.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Plates,
    Crust,
    Impacts,
    Volcanism,
    Erosion,
    Ice,
    Climate,
    Life,
}

impl Stage {
    /// Terra's bake (ADR 0043): her ice is the polar caps, which the `life` stage lays (ADR 0107).
    pub const TERRA: [Stage; 5] = [Stage::Plates, Stage::Erosion, Stage::Climate, Stage::Ice, Stage::Life];
    /// Luna's bake (ADR 0070): her maria flood among the impacts when `volcanism` runs, which then lays the
    /// thorium province and the lava tubes; her ice is the polar shadow.
    pub const LUNA: [Stage; 4] = [Stage::Crust, Stage::Impacts, Stage::Ice, Stage::Volcanism];
    fn name(self) -> String {
        format!("{self:?}").to_lowercase()
    }
}

/// Whether a stage list can bake on a `moon`: it starts with a crust (`plates` or `crust`), names no stage twice, and
/// each stage has its needs before it. Today: plates need `erosion`, `climate`, `life`, with `ice` between `climate`
/// and `life`; a crust without plates needs `impacts`, `volcanism`, `ice`; on `mars` (circling the sun) also `erosion`.
/// Other pairs are not built yet.
pub fn check(stages: &[Stage], moon: bool) -> Result<(), String> {
    use Stage::*;
    let plates = match stages.first() {
        Some(Plates) => true,
        Some(Crust) => false,
        _ => return Err(format!("a bake starts with 'plates' or 'crust', not {:?}", stages.iter().map(|s| s.name()).collect::<Vec<_>>())),
    };
    for (k, &s) in stages.iter().enumerate() {
        let (before, after) = (&stages[..k], &stages[k + 1..]);
        if before.contains(&s) {
            return Err(format!("stage '{}' is listed twice", s.name()));
        }
        let need: &[Stage] = match (s, plates) {
            (Plates | Crust, _) if k > 0 => return Err(format!("stage '{}' is a crust: only the first stage", s.name())),
            (Plates | Crust, _) => &[],
            (Erosion, true) => &[Plates],
            (Climate, true) => &[Erosion],
            (Life, true) => &[Climate],
            (Ice, true) if !after.contains(&Life) => return Err("stage 'ice' on plates is the caps the 'life' stage lays: 'life' after it".into()),
            (Ice, true) => &[Climate],
            (Impacts, false) => &[Crust],
            (Volcanism | Ice, false) => &[Impacts],
            (Erosion, false) if !moon => &[Impacts],
            // a planet's thick air (bake/venus.rs), after everything that shapes the ground it lies on
            (Climate, false) if !moon => &[Impacts, Volcanism],
            (s, true) => return Err(format!("stage '{}' is not built yet on plates", s.name())),
            (Erosion, false) => return Err("stage 'erosion' is not built yet on a crust without plates of a moon (a planet's is bake/mars.rs)".into()),
            (s, false) => return Err(format!("stage '{}' is not built yet on a crust without plates", s.name())),
        };
        if let Some(n) = need.iter().find(|n| !before.contains(n)) {
            return Err(format!("stage '{}' needs '{}' before it", s.name(), n.name()));
        }
    }
    if plates && !stages.contains(&Life) {
        return Err("a bake on plates ends with 'life': its map's ground is the biomes".into());
    }
    Ok(())
}

/// The one bake: `stages` (`check`ed) of the body of `n` columns from `seed`; `sun_high` is that body's sun at
/// its highest over its equator, radians, which an airless body's `ice` reads (`luna::sun_high` of its row).
pub fn run(stages: &[Stage], seed: i32, n: i32, sun_high: f64) -> Map {
    match stages.first() {
        Some(Stage::Crust) => luna::run(stages, seed, n, sun_high).0,
        _ => run_with(stages, seed, n, &land::Params::default(), crate::world::year_of(n, crate::world::REAL)),
    }
}

/// `run` of a list on plates (Terra's kind), with other land parameters, its climate over `year` seconds.
pub fn run_with(stages: &[Stage], seed: i32, n: i32, p: &land::Params, year: f64) -> Map {
    use Stage::*;
    check(stages, false).unwrap_or_else(|e| panic!("a bake of {stages:?}: {e}"));
    crate::zone!("bake");
    let _laps = crate::prof::laps(); // the Tracy profiler's zones at the `lap`s (ADR 0469)
    assert_eq!(stages[0], Plates, "run_with bakes on plates; a crust without them is `luna::run`");
    let p = &p.on(n);
    let (t, s) = (std::time::Instant::now(), seed as u32 as u64);
    let lp = if stages.contains(&Ice) { life::LifeParams::default() } else { life::LifeParams::capless() };
    let lp = life::LifeParams { year, air_coarse: if p.coarse_air { lp.air_coarse } else { 1 }, alpine_m: if p.hills > 0.0 { 150.0 } else { lp.alpine_m }, rest_from_air: p.rest_from_air, air_forces: p.wind_forces, more: p.more_biomes, air_year: if p.half_year { 0.5 } else { 1.0 }, ..lp };
    let (mut crust, mut plates, mut year, mut life, mut volcanoes) = (None, None, None, None, Vec::new());
    for &st in stages {
        match st {
            Plates => crust = Some(land::crust(n as u32, s, p)),
            Erosion => {
                let mut b = land::erosion(crust.take().expect("checked"), n as u32, s, p);
                // the cones on the land before the air and the life see it (map version 9 on)
                if p.volcanoes {
                    volcanoes = volcano::place(&mut b, n as u32, s);
                }
                plates = Some(b);
            }
            Climate => year = Some(life::climate(plates.as_ref().expect("checked"), &lp)),
            Life => life = Some(life::life_of(plates.as_ref().expect("checked"), s, &lp, year.take().expect("checked"))),
            // on plates, the caps the life stage lays by `lp`
            Ice => {}
            Crust | Impacts | Volcanism => unreachable!("checked: not built on plates"),
        }
    }
    let (mut b, l) = (plates.expect("checked"), life.expect("checked"));
    let soften_deserts = p.desert_hills && p.ground_water;
    if soften_deserts {
        land::soften_desert_hills(&mut b, &l.biome);
    }
    // the water table on the rivers, lakes, rain and rock, and the streams its springs start (map version 10 on)
    let table = if p.ground_water {
        let (table, springs, solve) = ground::table(&b, &l, n as u32, lp.pet_per_c, p.nested_water);
        let streams = ground::streams(&b, &springs);
        b.rivers.extend(streams);
        lap("ground water");
        (table, solve)
    } else {
        (Vec::new(), (0, 0.0))
    };
    Map::of_life(seed, n, p.swamps, if !soften_deserts { 22 } else if p.nested_water { VERSION } else { 23 }, b, l, volcanoes, table, t)
}

/// Cell ground roughness, metres of detail over the map's spline (ADR 0058), by slope (m/m), biome and height over sea
/// (`h`, m): steep ground rough, plains and beaches smooth, a lake's flat none. W4 passes the cell's rock instead of
/// the `high` factor: hard rock raises it (the crags of `World::height_at`), soft rock lowers it.
pub fn rough(slope: f32, biome: u8, h: f32) -> f32 {
    if slope == 0.0 {
        return 0.0;
    }
    let s = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let by_slope = 0.1 + 0.4 * s(slope / 0.2) + 2.5 * s((slope - 0.25) / 0.6);
    let high = 1.0 + 0.5 * s((h - 50.0) / 50.0);
    let calm = if h < 0.0 { 0.1 + 0.9 * s((-h - 4.0) / 12.0) } else { 1.0 };
    let kind = match biome {
        life::BEACH => 0.3,
        life::WETLAND | life::BOG | life::SWAMP | life::SALT_MARSH | life::MANGROVE => 0.4,
        life::DESERT => 0.6,
        life::GRASSLAND | life::SAVANNA | life::STEPPE | life::OASIS => 0.8,
        life::ICE | life::TUNDRA => 1.1,
        life::ALPINE => 1.3,
        _ => 1.0,
    };
    (by_slope * high * calm * kind).min(3.0)
}

/// Where players start (worldgen.md, "spawn by score"): gentle ground in grassland or temperate forest,
/// near the sea or a lake, the temperature nearest 14 C; the best-scored cell, ties to the lower index. It
/// keeps within `SPAWN_LON` of the +y meridian, where the sky's clock has 9 am at world time 0 (sky.rs).
fn spawn(b: &land::Bake, l: &life::Life) -> [f64; 3] {
    let g = &b.g;
    let slope = life::slope(b);
    // (only cells within 160 m of it are scored)
    let water = life::distance_within(g, |c| b.ocean[c] || b.lake(c), 160.0);
    let lon = |c: usize| {
        let d = g.d(c as u32);
        (d.y.atan2_same(d.x) - std::f64::consts::FRAC_PI_2).abs()
    };
    let mut best: Option<(f32, usize)> = None;
    for wide in [false, true] {
        for c in 0..g.n() {
            let ok = matches!(l.biome[c], life::GRASSLAND | life::TEMPERATE_FOREST) && !b.lake(c) && b.h[c] > 2.0 && slope[c] < 0.08 && water[c] < 160.0;
            if !ok || (!wide && lon(c) > SPAWN_LON) {
                continue;
            }
            let score = -(l.temp[c] - 14.0).abs() - 40.0 * slope[c] - water[c] / 80.0;
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, c));
            }
        }
        if best.is_some() {
            break;
        }
    }
    // no such cell (a tiny test planet): the land nearest the +y pole
    let c = best.map(|b| b.1).unwrap_or_else(|| {
        (0..g.n()).filter(|&c| b.h[c] > 2.0).max_by(|&a, &c| g.d(a as u32).y.total_cmp(&g.d(c as u32).y)).unwrap_or(0)
    });
    g.d(c as u32).to_array()
}

/// Where a bake or a map's download stands, for the title screen's bar: the stage's name and the fraction
/// done. The worker writes it a few dozen times; the frame thread reads it each frame.
#[derive(Default)]
pub struct Progress(Mutex<(&'static str, f32)>);

impl Progress {
    pub fn get(&self) -> (&'static str, f32) {
        *self.0.lock().unwrap()
    }
    /// (the fraction never falls, whatever order the reports come in; the client sets it from a bake in another
    /// process, `menu::Prebake`)
    pub fn set(&self, stage: &'static str, f: f32) {
        let mut s = self.0.lock().unwrap();
        *s = (stage, f.clamp(0.0, 1.0).max(s.1));
    }
}

/// The bake's stages in order (the `lap` names of `land::bake` and `life::life`, then `Map::bake`'s own end)
/// and each one's seconds in the 8 km bake the title makes (seed 4242, play build, 2026-12-12; the erosion 2026-12-16), so the bar moves at
/// the bake's pace. A lap of another name is passed over.
const STAGES: [(&str, f32); 15] = [
    ("grid", 0.1),
    ("plates and boundaries", 2.05),
    ("erosion, coarse", 3.79),
    ("refine", 0.34),
    ("erosion, fine", 7.25),
    ("sea and coast", 0.8),
    ("rivers and lakes", 0.07),
    ("gentle rise", 1.32),
    ("climate (air model)", 6.3),
    ("climate to cells", 0.3),
    ("water on land", 0.51),
    ("soil", 0.26),
    ("biomes", 0.19),
    ("ground water", 2.34),
    ("the spawn and the mips", 1.9),
];

thread_local! {
    /// The progress `reporting` writes on this thread, and the stage under way (an index into `STAGES`).
    static SINK: std::cell::RefCell<Option<(Arc<Progress>, usize)>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f` (a bake, `net::fetch_map`) on this thread with its progress written to `p`, which ends at 1.
pub fn reporting<T>(p: Arc<Progress>, f: impl FnOnce() -> T) -> T {
    SINK.with(|s| *s.borrow_mut() = Some((p.clone(), 0)));
    within(0.0);
    let out = f();
    SINK.with(|s| *s.borrow_mut() = None);
    p.set(p.get().0, 1.0);
    out
}

/// A report outside the bake's stages (the download): `stage` and its fraction.
pub fn report(stage: &'static str, f: f32) {
    SINK.with(|s| s.borrow().as_ref().map(|(p, _)| p.set(stage, f)));
}

thread_local!(static WINDOW: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, 1.0)) });

/// The bar this thread's work reports to, if any: for work it hands to other threads (the caves' walks on the pool),
/// which cannot see this thread's own sink.
pub fn sink() -> Option<Arc<Progress>> {
    SINK.with(|s| s.borrow().as_ref().map(|(p, _)| p.clone()))
}

/// The current [`window`], for the same reason: a part reported from another thread maps its fraction here itself.
pub fn window_now() -> (f32, f32) {
    WINDOW.with(|w| w.get())
}

/// The part of the bar the work of this thread takes: [`part`]'s fractions are mapped into it. The load sets it
/// around each body it builds, so the caves inside a body move the bar instead of jumping it at the end.
pub fn window(start: f32, end: f32) {
    WINDOW.with(|w| w.set((start, end)));
}

/// A report inside the current [`window`]: a phase's own fraction, mapped onto the bar (the bake's own stages use
/// `within`, which needs no window).
pub fn part(stage: &'static str, f: f32) {
    let (a, b) = WINDOW.with(|w| w.get());
    report(stage, a + (b - a) * f.clamp(0.0, 1.0));
}

/// Whether a map of version `v` was baked with maths that rounds the same on every system (`world::SAME_MATHS`).
fn same_maths(v: u32) -> bool {
    [VERSION, BEFORE_FALLS, luna::VERSION, mars::VERSION, icy::VERSION, icy::BEFORE_SPIRES, venus::VERSION, venus::BEFORE_PLUMES, mercury::VERSION].contains(&v) || crusts::is(v)
}

/// The map of version `v`, from before `world::SAME_MATHS`, that `f` bakes: with the system's own maths, as it was.
pub(crate) fn old_map(v: u32, f: impl FnOnce() -> Map + Send) -> Map {
    let mut m = old(f);
    m.version = v;
    m.finish(&m.to_bytes());
    m
}

/// `f` with the system's own maths (`same::system`); its laps move this thread's bar from the pool's. The spawn, caves and ores of
/// a world from before `world::SAME_MATHS` are laid within it too: a cave's walk goes another way from one last bit, once in
/// some thousand walks, and a base may stand in it.
pub(crate) fn old<R: Send>(f: impl FnOnce() -> R + Send) -> R {
    let (sink, window) = (SINK.take(), WINDOW.get());
    let (out, sink) = crate::same::system(move || {
        // (the pool's thread, or this one within another old bake)
        let was = (SINK.replace(sink), WINDOW.replace(window));
        let out = f();
        WINDOW.set(was.1);
        (out, SINK.replace(was.0))
    });
    SINK.set(sink);
    out
}

/// The bake's stage `name` has ended (its `lap`): the next one is under way.
pub(crate) fn lap(name: &str) {
    crate::prof::lap(name);
    // BAKE_LAPS=1: each stage's seconds on stderr, as it ends (what to speed up: `bake_laps`, ignored)
    thread_local!(static LAST: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) });
    if std::env::var_os("BAKE_LAPS").is_some() {
        let now = std::time::Instant::now();
        if let Some(t) = LAST.replace(Some(now)) {
            eprintln!("[bake] lap {name}: {:.2} s", (now - t).as_secs_f64());
        } else {
            eprintln!("[bake] lap {name} (the first: no time before it)");
        }
    }
    SINK.with(|s| {
        if let Some((_, k)) = s.borrow_mut().as_mut() {
            *k = STAGES.iter().position(|s| s.0 == name).map_or(*k, |i| (i + 1).min(STAGES.len() - 1));
        }
    });
    within(0.0);
}

/// BAKE_LAPS=1: a body's stage `name` took the seconds since `t` (the crusts bake beside Terra, on other threads,
/// where `lap` would move Terra's bar), and `t` starts again.
pub(crate) fn body_lap(body: &str, name: &str, t: &mut std::time::Instant) {
    if std::env::var_os("BAKE_LAPS").is_some() {
        eprintln!("[bake] {body} lap {name}: {:.2} s", t.elapsed().as_secs_f64());
    }
    *t = std::time::Instant::now();
}

/// The stage under way is `f` done (an erosion's steps).
pub(crate) fn within(f: f32) {
    SINK.with(|s| {
        if let Some((p, k)) = s.borrow().as_ref() {
            let total: f32 = STAGES.iter().map(|s| s.1).sum();
            let before: f32 = STAGES[..*k].iter().map(|s| s.1).sum();
            p.set(STAGES[*k].0, (before + f * STAGES[*k].1) / total);
        }
    });
}

/// Maps in memory, so a local server, its client and in-process bots share one.
static LOADED: LazyLock<Mutex<HashMap<(i32, i32, u32), Weak<Map>>>> = LazyLock::new(Mutex::default);

/// Where the map of (seed, n) is kept.
pub fn file(seed: i32, n: i32) -> PathBuf {
    file_v(seed, n, VERSION)
}
/// Where the map of a world of generation `gen` is kept (`get_at`).
pub fn file_at(seed: i32, n: i32, gen: u8) -> PathBuf {
    file_v(seed, n, version_at(gen))
}
/// Terra's map version of a world of generation `gen` (`world::OLDEST` and newer: an older one is refused on loading,
/// `world::known_generation`).
pub fn version_at(gen: u8) -> u32 {
    use crate::world::{DESERT_HILLS, ISLES, NESTED_WATER, PLANETS, SAME_MATHS, SCALED_LAND, SHORT_YEAR, SWAMPS};
    assert!(gen >= crate::world::OLDEST, "{}", crate::world::known_generation(gen).unwrap_err());
    if gen >= PLANETS { VERSION } else if gen >= SAME_MATHS { BEFORE_FALLS } else if gen >= NESTED_WATER { 24 } else if gen >= DESERT_HILLS { 23 } else if gen >= SHORT_YEAR { 22 } else if gen >= SWAMPS { 21 } else if gen >= ISLES { 20 } else if gen >= SCALED_LAND { 19 } else { 18 }
}
fn file_v(seed: i32, n: i32, v: u32) -> PathBuf {
    PathBuf::from(DIR).join(format!("seed-{seed}-planet-{n}-v{v}.map"))
}

/// The map of (seed, n) if it is in memory or on disk, and its hash is `hash` (any of this version, when
/// None; a save that names one of an older kept version gets that too).
pub fn find(seed: i32, n: i32, hash: Option<u64>) -> Option<Arc<Map>> {
    find_in(seed, n, hash, if hash.is_some() { &[VERSION, BEFORE_FALLS, 24, 23, 22, 21, 20, 19, 18, luna::VERSION, luna::BEFORE_SAME, luna::BEFORE_RIMS, luna::BEFORE_MORE] } else { &[VERSION] }).or_else(|| mars::find(seed, n, hash?))
}

/// `find` among maps of these versions.
fn find_in(seed: i32, n: i32, hash: Option<u64>, versions: &[u32]) -> Option<Arc<Map>> {
    let ok = |m: &Map| hash.is_none_or(|h| h == m.hash);
    for &v in versions {
        if let Some(m) = LOADED.lock().unwrap().get(&(seed, n, v)).and_then(Weak::upgrade).filter(|m| ok(m)) {
            return Some(m);
        }
        if let Some(m) = Map::from_bytes(&std::fs::read(file_v(seed, n, v)).unwrap_or_default()).ok().filter(|m| m.version == v && ok(m)) {
            let m = Arc::new(m);
            LOADED.lock().unwrap().insert((seed, n, v), Arc::downgrade(&m));
            return Some(m);
        }
    }
    None
}

/// Keeps a map in memory and on disk (a failed write only costs the next start a bake).
pub fn keep(map: Map) -> Arc<Map> {
    if mars::is(map.version) || icy::is(map.version) || mercury::is(map.version) || venus::is(map.version) || crusts::is(map.version) {
        return mars::keep_any(map);
    }
    write(&file_v(map.seed, map.n, map.version), &map);
    let m = Arc::new(map);
    LOADED.lock().unwrap().insert((m.seed, m.n, m.version), Arc::downgrade(&m));
    m
}

/// `keep` for a map a server sent of world body `body`: under that row's name, since worlds that share a bake tell theirs
/// apart by nothing else.
pub fn keep_for(map: Map, body: usize) -> Arc<Map> {
    match crate::bodies::BODIES.get(body).and_then(|r| r.bake.as_ref()) {
        Some(b) if b.makes(map.version) => mars::keep(&b.0, map.seed, map.n, b.2.as_ref().expect("it makes the version"), map),
        _ => keep(map),
    }
}

/// Writes a map's bytes to `path` through a temporary file (a failed write only costs the next start a bake).
fn write(path: &std::path::Path, map: &Map) {
    // one temporary file a process: two baking the same map never rename each other's half-written file
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let wrote = std::fs::create_dir_all(DIR).and_then(|_| std::fs::write(&tmp, map.to_bytes())).and_then(|_| std::fs::rename(&tmp, path));
    if let Err(e) = wrote {
        eprintln!("[bake] could not keep {}: {e}", path.display());
    }
}

/// One version of (seed, n) tried for `hash` (`for_hash`): baked, unless an earlier try this process found its hash
/// another, and kept whether it matches or not. Each version's hash is known after
/// its first bake: the test of every version asked for each in turn and baked 126 maps for 22 (2026-12-15).
fn try_version(seed: i32, n: i32, hash: u64, name: &'static str, bake: fn(i32, i32) -> Map) -> Option<Arc<Map>> {
    static SEEN: LazyLock<Mutex<HashMap<(i32, i32, &'static str), u64>>> = LazyLock::new(Mutex::default);
    if SEEN.lock().unwrap().get(&(seed, n, name)).is_some_and(|&h| h != hash) {
        return None;
    }
    let b = bake(seed, n);
    SEEN.lock().unwrap().insert((seed, n, name), b.hash);
    Some(keep(b)).filter(|b| b.hash == hash)
}

/// The map a save names by `hash`: from memory or disk, else baked now, of this version or an older one still played
/// (18 to 24); None if no bake makes it (a map of a dropped version, ADR 0470).
pub fn for_hash(seed: i32, n: i32, hash: u64) -> Option<Arc<Map>> {
    if let Some(m) = find(seed, n, Some(hash)) {
        return Some(m);
    }
    if let Some(f) = (18..=VERSION).rev().map(|v| flat_as(seed, n, v)).find(|f| f.hash == hash) {
        return Some(f);
    }
    if let Some(b) = try_version(seed, n, hash, "bake", Map::bake) {
        return Some(b);
    }
    if let Some(b) = try_version(seed, n, hash, "bake_v25", Map::bake_v25) {
        return Some(b);
    }
    if let Some(b) = try_version(seed, n, hash, "bake_v24", Map::bake_v24) {
        return Some(b);
    }
    if let Some(b) = try_version(seed, n, hash, "bake_v23", Map::bake_v23) {
        return Some(b);
    }
    if let Some(b) = try_version(seed, n, hash, "bake_v22", Map::bake_v22) {
        return Some(b);
    }
    if let Some(b) = try_version(seed, n, hash, "bake_v21", Map::bake_v21) {
        return Some(b);
    }
    if let Some(b) = try_version(seed, n, hash, "bake_v20", Map::bake_v20) {
        return Some(b);
    }
    if let Some(b) = try_version(seed, n, hash, "bake_v19", Map::bake_v19) {
        return Some(b);
    }
    try_version(seed, n, hash, "bake_v18", Map::bake_v18)
}

/// The map of (seed, n): from memory, from disk, else baked now and kept.
pub fn get(seed: i32, n: i32) -> Arc<Map> {
    find(seed, n, None).unwrap_or_else(|| keep(Map::bake(seed, n)))
}

/// `get` for a world of generation `gen` (`world::OLDEST` and newer): the map of its version (`version_at`).
pub fn get_at(seed: i32, n: i32, gen: u8) -> Arc<Map> {
    if gen == crate::world::FLAT || gen == crate::world::CITY {
        return flat(seed, n);
    }
    if gen >= crate::world::PLANETS {
        return get(seed, n);
    }
    if gen >= crate::world::SAME_MATHS {
        return find_in(seed, n, None, &[BEFORE_FALLS]).unwrap_or_else(|| keep(Map::bake_v25(seed, n)));
    }
    if gen >= crate::world::NESTED_WATER {
        return find_in(seed, n, None, &[24]).unwrap_or_else(|| keep(Map::bake_v24(seed, n)));
    }
    if gen >= crate::world::DESERT_HILLS {
        return find_in(seed, n, None, &[23]).unwrap_or_else(|| keep(Map::bake_v23(seed, n)));
    }
    if gen >= crate::world::SHORT_YEAR {
        return find_in(seed, n, None, &[22]).unwrap_or_else(|| keep(Map::bake_v22(seed, n)));
    }
    if gen >= crate::world::SWAMPS {
        return find_in(seed, n, None, &[21]).unwrap_or_else(|| keep(Map::bake_v21(seed, n)));
    }
    if gen >= crate::world::ISLES {
        return find_in(seed, n, None, &[20]).unwrap_or_else(|| keep(Map::bake_v20(seed, n)));
    }
    if gen >= crate::world::SCALED_LAND {
        return find_in(seed, n, None, &[19]).unwrap_or_else(|| keep(Map::bake_v19(seed, n)));
    }
    assert!(gen >= crate::world::OLDEST, "{}", crate::world::known_generation(gen).unwrap_err());
    find_in(seed, n, None, &[18]).unwrap_or_else(|| keep(Map::bake_v18(seed, n)))
}

/// One bake of (seed, n) for every test that only reads it: baked once per test run, kept in memory (never in
/// saves/bakes/); two sizes or seeds bake side by side. A test that changes its map copies it first. The gate's
/// runner names a folder for this very source (`TECHNOAPE_TEST_MAPS`, tools/partest.py) where it is kept on disk too.
#[cfg(test)]
pub(crate) fn shared(seed: i32, n: i32) -> Arc<Map> {
    static MAPS: LazyLock<Mutex<HashMap<(i32, i32), Arc<std::sync::OnceLock<Arc<Map>>>>>> = LazyLock::new(Mutex::default);
    let cell = MAPS.lock().unwrap().entry((seed, n)).or_default().clone();
    cell.get_or_init(|| Arc::new(kept_for_tests(&format!("{seed}-{n}"), || Map::bake(seed, n)))).clone()
}

/// A test's map `name` from the runner's folder, if it names one, else baked (and kept there). The folder is the
/// bake's own source and the data; the little the bake reads of the rest of the engine is held by a probe: one small
/// planet is baked now and its hash names the folder inside.
#[cfg(test)]
pub(crate) fn kept_for_tests(name: &str, bake: impl FnOnce() -> Map) -> Map {
    static DIR: LazyLock<Option<std::path::PathBuf>> = LazyLock::new(|| {
        let dir = std::path::PathBuf::from(std::env::var_os("TECHNOAPE_TEST_MAPS")?);
        // each engine's maps in a folder of their own, so two runs at once never clear one another's
        Some(dir.join(format!("{:016x}", Map::bake(5, 256).hash)))
    });
    let Some(dir) = DIR.as_ref() else { return bake() };
    let path = dir.join(format!("{name}.map"));
    std::fs::read(&path).ok().and_then(|b| Map::from_bytes(&b).ok()).unwrap_or_else(|| {
        let m = bake();
        std::fs::create_dir_all(dir).unwrap();
        write(&path, &m);
        m
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat world's save names its map by a hash its version is in: one made under any version still finds it, and today's
    /// stays that of the flat worlds made before the rivers fell.
    #[test]
    fn a_flat_worlds_map_is_found_whatever_version_it_was_made_under() {
        assert_eq!(flat(7, 768).version, 25);
        for v in 18..=VERSION {
            let hash = flat_as(7, 768, v).hash;
            assert!(for_hash(7, 768, hash).is_some_and(|m| m.flat && m.hash == hash), "version {v}");
        }
    }

    /// A load's parts map into the window set around them, and the bar never falls: caves' walks report inside the
    /// body's window (loading bar, bugs/2026-12-06: stuck on 0).
    #[test]
    fn a_loads_parts_move_the_bar_inside_its_window() {
        let p = std::sync::Arc::new(Progress::default());
        let q = p.clone();
        let bar = |p: &Progress, want: (&'static str, f32)| {
            let (stage, f) = p.get();
            assert_eq!(stage, want.0);
            assert!((f - want.1).abs() < 1e-4, "{f} for {}", want.1);
        };
        reporting(q, || {
            report("reading the maps", 0.02);
            bar(&p, ("reading the maps", 0.02));
            window(0.2, 0.6);
            part("the caves", 0.0);
            bar(&p, ("the caves", 0.2));
            part("the caves", 0.5);
            bar(&p, ("the caves", 0.4));
            // a part past its window is held at its end, and the bar never falls back
            part("the caves", 3.0);
            bar(&p, ("the caves", 0.6));
            part("the caves", 0.1);
            bar(&p, ("the caves", 0.6));
        });
        assert_eq!(p.get().1, 1.0, "the load ends at the bar's end");
    }

    /// A map of every version `for_hash` bakes back is kept on disk and read again by `find`: one that does not read
    /// is baked again on every start (the Tower, on a version 7 map, baked eleven maps a start; 2026-11-29).
    #[test]
    fn every_terra_version_reads_back_with_its_hash() {
        for v in [VERSION, BEFORE_FALLS, 24, 23, 22, 21, 20, 19, 18] {
            let mut m = Map { version: v, ..small() };
            m.finish(&m.to_bytes());
            let back = Map::from_bytes(&m.to_bytes()).unwrap_or_else(|e| panic!("version {v}: {e}"));
            assert_eq!((back.version, back.hash), (v, m.hash), "version {v}");
        }
    }

    /// The bake of version 20 still makes the map the worlds before the swamps' pools were made on, byte for byte (the
    /// hash is that build's). Windows only: Linux's maths library rounds otherwise and makes another map.
    #[cfg(windows)]
    #[test]
    fn the_map_before_the_swamps_is_baked_back() {
        assert_eq!(Map::bake_v20(77140, 256).hash, 0xf09e_0051_8add_718c);
    }

    /// Version 22's bake runs its climate over half the year (ADR 0456): another map of a seed than
    /// version 21's, which is still baked back byte for byte for the worlds of generation 30. On a small planet,
    /// whose year runs on the live grid itself, the air is left at the whole year's turn as before.
    #[test]
    fn the_climate_is_baked_over_half_a_year_and_the_map_before_is_baked_back() {
        const V21: u64 = 0x971b_9ff2_3c80_a853;
        let (new, old) = (Map::bake_v22(77140, 256), Map::bake_v21(77140, 256));
        assert_eq!(new.version, 22, "its hash {:016x}", new.hash);
        assert_ne!(new.hash, old.hash, "half a year's climate is another map");
        // (V21 is a Windows build's: Linux's maths library rounds otherwise and makes another map)
        if cfg!(windows) {
            assert_eq!(old.hash, V21, "{:016x}", old.hash);
        }
        let t = |m: &Map| m.climate.as_ref().unwrap().state.t;
        assert_eq!((t(&new), new.year()), (t(&old), old.year()), "the live grid starts at the turn of the whole year");
    }

    /// The half year's climate against the whole year's on one seed (ADR 0456), by hand: the year's means, each
    /// biome's share of the land and how much of the land is another biome (BAKE_SEED=, BAKE_N=; BAKE_LAPS=1 their
    /// times; cargo test -p engine --profile play --lib half_year_against_the_whole -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn half_year_against_the_whole() {
        let env = |k: &str, d: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
        let (seed, n) = (env("BAKE_SEED", 4243), env("BAKE_N", 6144));
        let (new, old) = (Map::bake(seed, n), Map::bake_v21(seed, n));
        let land: Vec<usize> = (0..old.biome.len()).filter(|&c| life::is_land(old.biome[c])).collect();
        for (name, m) in [("half a year", &new), ("the whole year", &old)] {
            let (c, mut shares) = (m.climate.as_ref().unwrap(), [0usize; 256]);
            land.iter().for_each(|&i| shares[m.biome[i] as usize] += 1);
            let mean = |v: &[f32]| v.iter().map(|&x| x as f64).sum::<f64>() / v.len() as f64;
            let top: Vec<String> = (0..256).filter(|&b| shares[b] * 200 > land.len()).map(|b| format!("{} {:.1}", life::named(b as u8).map_or("?", |n| n.0), shares[b] as f64 * 100.0 / land.len() as f64)).collect();
            eprintln!("{name}: air {:.2} C, day swing {:.2} K, rain {:.3} mm a day, {} rivers, {} lakes; of the land, %: {}", mean(&c.theta), mean(&c.swing), mean(&c.rain), m.rivers.len(), m.lakes.len(), top.join(", "));
        }
        let other = land.iter().filter(|&&c| new.biome[c] != old.biome[c]).count();
        eprintln!("{:.2} % of {} land cells another biome", other as f64 * 100.0 / land.len() as f64, land.len());
    }

    fn small() -> Map {
        let mut m = Map { seed: 1, n: 64, m: 8, h: (0..384).map(|c| (c % 8) as f32).collect(), biome: vec![3; 384], rock: vec![1; 384], table: (0..384).map(|c| (c % 8) as f32 - 1.0).collect(), ..Map::empty() };
        m.finish(&m.to_bytes());
        m
    }

    /// A map keeps its rock provinces (version 5, ADR 0063); a province past the list is refused, and a map of a
    /// dropped version (4, before the rock; ADR 0470) is refused.
    #[test]
    fn a_map_keeps_its_rock_and_a_dropped_version_is_refused() {
        let mut m = small();
        let back = Map::from_bytes(&m.to_bytes()).unwrap();
        assert_eq!((back.version, back.rock(0, 0.5, 0.5)), (VERSION, Some(1)));
        m.rock[5] = rock::NAMES.len() as u8;
        assert!(Map::from_bytes(&m.to_bytes()).is_err(), "a province past the list");
        m.rock[5] = rock::LUNA_HIGHLAND;
        assert!(Map::from_bytes(&m.to_bytes()).is_err(), "a province of Luna's on a Terra map");
        m.rock.clear();
        let v4 = postcard::to_stdvec(&(4u32, m.seed, m.n, m.m, &m.h, &m.biome, m.spawn, &m.rivers, &m.lakes, &m.climate)).unwrap();
        assert_eq!(Map::from_bytes(&v4).err(), Some("a map of version 4 that does not read".into()));
        m.version = 17;
        assert!(Map::from_bytes(&m.to_bytes()).is_err(), "version 17, the newest dropped");
    }

    #[test]
    fn the_spline_meets_every_cell_and_the_mips_keep_the_mean() {
        let m = small();
        // h rises by 1 a cell in i: the spline is exact on a line, at the centres and between them
        for (x, want) in [(2.5, 2.0), (3.0, 2.5), (4.75, 4.25)] {
            assert!((m.height(0, x, 4.5, 0) - want).abs() < 1e-5, "{x}: {}", m.height(0, x, 4.5, 0));
        }
        assert_eq!(m.mips.len(), 2);
        assert_eq!(m.mips[0][0], 0.5);
        assert!((m.height(0, 4.0, 4.0, 1) - 3.5).abs() < 1e-5, "mip 1: halfway between its cells 1 and 2");
    }

    #[test]
    fn a_map_reads_back_with_its_hash_and_a_short_one_is_refused() {
        let m = small();
        let back = Map::from_bytes(&m.to_bytes()).unwrap();
        assert_eq!((back.hash, back.h, back.mips.len()), (m.hash, m.h.clone(), 2));
        let mut short = small();
        short.h.pop();
        assert!(Map::from_bytes(&short.to_bytes()).is_err());
    }

    /// A bake that reports its progress: the fraction never falls and ends at 1, the stages are named as they
    /// come, and the map is the same to the bit as that of a bake that reports nothing.
    #[test]
    fn a_bake_reports_progress_and_makes_the_same_map() {
        let p = Arc::new(Progress::default());
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let watch = {
            let p = p.clone();
            std::thread::spawn(move || {
                let mut seen = Vec::new();
                while stopped.try_recv().is_err() {
                    seen.push(p.get());
                    std::thread::sleep(std::time::Duration::from_micros(200));
                }
                seen.push(p.get());
                seen
            })
        };
        let a = reporting(p.clone(), || Map::bake(5, 256));
        stop.send(()).unwrap();
        let seen = watch.join().unwrap();
        assert!(seen.windows(2).all(|w| w[1].1 >= w[0].1), "the fraction falls: {seen:?}");
        assert_eq!(seen.last().unwrap().1, 1.0);
        let mut stages: Vec<&str> = seen.iter().map(|s| s.0).collect();
        stages.dedup();
        assert!(stages.len() >= 5, "stages seen: {stages:?}");
        assert!(seen.iter().any(|s| s.1 > 0.3 && s.1 < 0.7), "the bar moves within the erosion: {stages:?}");
        assert_eq!(a.hash, shared(5, 256).hash);
    }

    /// Every map a save can still name (Terra's versions 18 to 25, and Luna's) is baked back by its hash when its file is
    /// gone; a hash no bake makes (a dropped version's, ADR 0470) is None.
    #[test]
    fn every_version_a_save_names_is_baked_back_without_its_file() {
        let (seed, n) = (-79, 256);
        let gone = || {
            for v in [18, 19, 20, 21, 22, 23, 24, BEFORE_FALLS, VERSION, luna::VERSION, luna::BEFORE_SAME] {
                let _ = std::fs::remove_file(file_v(seed, n, v));
                LOADED.lock().unwrap().remove(&(seed, n, v));
            }
        };
        gone();
        // (19 before 18: up to 4 km 18 is 19's map relabelled, read from its file)
        let layouts = [(VERSION, Map::bake(seed, n)), (BEFORE_FALLS, Map::bake_v25(seed, n)), (24, Map::bake_v24(seed, n)), (23, Map::bake_v23(seed, n)), (22, Map::bake_v22(seed, n)), (21, Map::bake_v21(seed, n)), (20, Map::bake_v20(seed, n)), (19, Map::bake_v19(seed, n)), (18, Map::bake_v18(seed, n))]
            .map(|(v, m)| (v, m.hash));
        for (v, h) in layouts {
            gone();
            assert_eq!(for_hash(seed, n, h).map(|m| (m.version, m.hash)), Some((v, h)), "version {v}");
        }
        gone();
        assert_eq!(for_hash(seed, n, layouts[7].1 ^ 1).map(|m| m.hash), None, "another map's hash");
        let l = luna::bake(seed, 64).hash;
        let _ = std::fs::remove_file(file_v(seed, 64, luna::VERSION));
        LOADED.lock().unwrap().remove(&(seed, 64, luna::VERSION));
        assert_eq!(luna::for_hash(seed, 64, l).map(|m| (m.version, m.hash)), Some((luna::VERSION, l)), "Luna's");
        gone();
        let _ = std::fs::remove_file(file_v(seed, 64, luna::VERSION));
        // her map of the worlds before `world::SAME_MATHS`
        let system = luna::bake_v104(seed, 64).hash;
        assert_eq!(luna::for_hash(seed, 64, system).map(|m| (m.version, m.hash)), Some((luna::BEFORE_SAME, system)), "Luna's by the system's maths");
        let _ = std::fs::remove_file(file_v(seed, 64, luna::BEFORE_SAME));
        // her map before the later kinds (ADR 0330), which a save of an older world names, is baked again by its hash
        let old = luna::bake_v102(seed, 64).hash;
        assert_ne!(old, l);
        LOADED.lock().unwrap().remove(&(seed, 64, luna::BEFORE_MORE));
        assert_eq!(luna::for_hash(seed, 64, old).map(|m| (m.version, m.hash)), Some((luna::BEFORE_MORE, old)), "Luna's before her later kinds");
        gone();
        let _ = std::fs::remove_file(file_v(seed, 64, luna::BEFORE_MORE));
        let _ = std::fs::remove_file(file_v(seed, 64, luna::VERSION));
    }

    /// Bytes from a server are checked before anything is built from them.
    #[test]
    fn a_map_with_a_far_river_or_a_broken_tail_is_refused() {
        let mut m = small();
        m.rivers = vec![Reach { cell: 9, to: 300, area: 2e5, flow: 0.0 }];
        assert!(Map::from_bytes(&m.to_bytes()).is_err(), "a river that jumps across the planet");
        m.rivers = vec![Reach { cell: 9, to: 10, area: f32::NAN, flow: 0.0 }];
        assert!(Map::from_bytes(&m.to_bytes()).is_err(), "an area that is not a number");
        m.rivers = vec![Reach { cell: 9, to: 10, area: 2e5, flow: 0.0 }];
        let b = m.to_bytes();
        assert!(Map::from_bytes(&b).is_ok());
        assert!(Map::from_bytes(&b[..b.len() - 3]).is_err(), "a map cut short");
    }

    /// A map's heights, biomes and spawn are checked: a non-number height poisons terrain reads, a biome past the rows
    /// panics a generation worker (`ground_biome_from`), a spawn that is no unit direction puts a player nowhere.
    #[test]
    fn a_map_with_a_bad_height_biome_or_spawn_is_refused() {
        let mut m = small();
        m.h[0] = f32::NAN;
        assert!(Map::from_bytes(&m.to_bytes()).is_err(), "a height that is not a number");
        let mut m = small();
        m.biome[0] = crate::biomes::ROWS.biomes.len() as u8;
        assert!(Map::from_bytes(&m.to_bytes()).is_err(), "a biome that is no row");
        let mut m = small();
        m.spawn = [f64::NAN, 0.0, 1.0];
        assert!(Map::from_bytes(&m.to_bytes()).is_err(), "a spawn that is not a number");
        let mut m = small();
        m.spawn = [0.0, 0.0, 0.0];
        assert!(Map::from_bytes(&m.to_bytes()).is_err(), "no direction at all");
        let mut m = small();
        m.spawn = [1e150, 0.0, 0.0];
        assert!(Map::from_bytes(&m.to_bytes()).is_err(), "a spawn no unit and past any world");
    }

    /// Version 3 keeps lakes (`h` holds the bed) and each river cell's mean flow; version 2 is refused (ADR 0470).
    #[test]
    fn lakes_and_flows_survive_and_a_version_2_map_is_refused() {
        let mut m = small();
        m.lakes = vec![(20, 5.5), (21, 5.5)];
        m.rivers = vec![Reach { cell: 9, to: 10, area: 2e5, flow: 0.3 }];
        let back = Map::from_bytes(&m.to_bytes()).unwrap();
        assert_eq!((back.lakes.clone(), back.rivers[0].flow), (m.lakes.clone(), 0.3));
        let v2 = postcard::to_stdvec(&(2u32, m.seed, m.n, m.m, &m.h, &m.biome, m.spawn, vec![(9u32, 10u32, 2e5f32)])).unwrap();
        assert!(Map::from_bytes(&v2).is_err(), "version 2 is dropped");
        m.lakes = vec![(9999, 1.0)];
        assert!(Map::from_bytes(&m.to_bytes()).is_err(), "a lake cell off the map");
    }

    /// Map sizes that cannot be built (no cells, index overflow) are refused, not a panic.
    #[test]
    fn a_map_of_an_impossible_size_is_refused() {
        let river = vec![Reach { cell: 9, to: 10, area: 2e5, flow: 0.0 }];
        for (n, mm) in [(64, 65536), (64, 0), (64, 4097), (0, 8), (-64, 8), (65, 8), (1 << 20, 8)] {
            let m = Map { n, m: mm, rivers: river.clone(), ..small() };
            assert!(Map::from_bytes(&m.to_bytes()).is_err(), "n {n}, m {mm}");
        }
        assert!(Map::from_bytes(&Map { rivers: river, ..small() }.to_bytes()).is_ok());
    }

    /// Map keeps each cell's baked temperature (W3): the climate gives back `life::Life::temp` at non-lake cells, after
    /// a byte round trip; a desert cell softened after the climate (version 23) is read at its old height.
    #[test]
    fn the_map_keeps_each_cells_baked_temperature() {
        let (seed, n) = (5, 256);
        let b = land::bake(n as u32, seed as u32 as u64, &land::Params::default());
        let map = Map::from_bytes(&shared(seed, n).to_bytes()).unwrap();
        let l = life::life(&b, seed as u32 as u64, &life::LifeParams { year: map.year(), ..life::LifeParams::default() });
        assert!(map.climate.is_some(), "a map of version {} keeps its climate", map.version);
        let m = map.m as usize;
        let mut seen = 0;
        for c in 0..map.h.len() {
            if b.lake(c) {
                continue;
            }
            let (f, i, j) = (c / (m * m), c % m, (c / m) % m);
            let mut t = map.temp(f, i as f64 + 0.5, j as f64 + 0.5).unwrap();
            if map.biome[c] == life::DESERT {
                let air = air::Params::default();
                t += air.cool(map.h[c]) - air.cool(b.h[c]);
            }
            assert!((t - l.temp[c]).abs() < 1e-4, "cell {c}: the map says {t} C, the bake {}", l.temp[c]);
            seen += 1;
        }
        assert!(seen > map.h.len() / 2);
    }

    /// ADR 0107: both poles carry a cap of ice (biome ICE) on land and on the sea. On a new world's planet, the 8 km
    /// one with the wind by its forces (ADR 0265), of two seeds (the developer's world's and the tests' 1337; a
    /// smaller planet's coarse air has no cold poles, and under the forces the 4 km one's north ran warm) it covers 4 to
    /// 14 % of the planet, nearly all of it poleward of 55 degrees, and most of each pole's last 10.
    #[test]
    fn both_poles_carry_an_ice_cap_on_land_and_sea() {
        for (seed, n) in [(933105400, crate::bodies::NEW_TERRA), (1337, crate::bodies::NEW_TERRA)] {
            let m = get(seed, n);
            let g = grid::Grid::new(m.m as usize, 1.0);
            let lakes: std::collections::HashSet<u32> = m.lakes.iter().map(|l| l.0).collect();
            let ocean = |c: usize| m.h[c] < 0.0 && !lakes.contains(&(c as u32));
            let lat = |c: usize| g.d(c as u32).z.clamp(-1.0, 1.0).asin().to_degrees();
            let area = |f: &dyn Fn(usize) -> bool| (0..g.n()).filter(|&c| f(c)).map(|c| g.area(c as u32) as f64).sum::<f64>();
            let all = area(&|_| true);
            let ice = |c: usize| m.biome[c] == life::ICE;
            let share = area(&ice) / all;
            assert!((0.04..0.14).contains(&share), "seed {seed} planet {n}: ice on {:.1} % of the planet", share * 100.0);
            let polar = area(&|c| ice(c) && lat(c).abs() > 55.0) / area(&ice);
            assert!(polar > 0.9, "seed {seed} planet {n}: {:.1} % of the ice poleward of 55 degrees", polar * 100.0);
            for pole in [1.0, -1.0] {
                let cap = area(&|c| ice(c) && lat(c) * pole > 80.0) / area(&|c| lat(c) * pole > 80.0);
                assert!(cap > 0.8, "seed {seed} planet {n}: the pole at {pole} is {:.0} % ice", cap * 100.0);
            }
            assert!(area(&|c| ice(c) && ocean(c)) > 0.0 && area(&|c| ice(c) && !ocean(c)) > 0.0, "seed {seed} planet {n}: ice on land and sea");
        }
    }

    /// Maps of version 2 or 3 (before climate and lakes) are refused (ADR 0470); so is a cut-short climate.
    #[test]
    fn a_version_2_or_3_map_and_a_cut_climate_are_refused() {
        let fresh = shared(5, 256);
        let rivers: Vec<(u32, u32, f32)> = fresh.rivers.iter().map(|r| (r.cell, r.to, r.area)).collect();
        let v2 = postcard::to_stdvec(&(2u32, fresh.seed, fresh.n, fresh.m, &fresh.h, &fresh.biome, fresh.spawn, &rivers)).unwrap();
        assert!(Map::from_bytes(&v2).is_err(), "version 2");
        let v3 = postcard::to_stdvec(&(3u32, fresh.seed, fresh.n, fresh.m, &fresh.h, &fresh.biome, fresh.spawn, &rivers, &fresh.climate)).unwrap();
        assert!(Map::from_bytes(&v3).is_err(), "version 3");
        let mut cut = Map::from_bytes(&fresh.to_bytes()).unwrap();
        cut.climate.as_mut().unwrap().state.vap.pop();
        assert!(Map::from_bytes(&cut.to_bytes()).is_err(), "a state that does not fit its grid");
        let mut nan = Map::from_bytes(&fresh.to_bytes()).unwrap();
        nan.climate.as_mut().unwrap().theta[3] = f32::NAN;
        assert!(Map::from_bytes(&nan.to_bytes()).is_err(), "a mean that is not a number");
    }

    /// The 4 km planet's highest peak reaches the clouds' base (250 m, clouds.wgsl `CL_BASE`) by 100 m or so.
    #[test]
    fn the_standard_planets_highest_peak_reaches_into_the_clouds() {
        let m = get(1337, 6144);
        let top = m.h.iter().fold(f32::MIN, |a, &h| a.max(h));
        assert!((320.0..380.0).contains(&top), "highest {top} m");
    }

    /// A lock taken on the code before the bake became stages (0165-bake-stages): Luna's map, to the bit (Terra's maps
    /// of then were versions 5 to 9, dropped by ADR 0470).
    #[test]
    fn the_stages_bake_luna_to_the_bit_as_before() {
        assert_eq!(format!("{:016x}", luna::bake_v102(7, 416).hash), "cb20ef2abc8ed3a7");
    }

    /// The whole bake twice on a small planet: the same map to the bit (the second the tests' shared one).
    #[test]
    fn a_small_planet_bakes_the_same_twice() {
        let (a, b) = (Map::bake(5, 256), shared(5, 256));
        assert_eq!(a.hash, b.hash);
        assert!(a.biome.iter().any(|&x| x < life::LAND_BIOMES) && a.h.iter().any(|&h| h < 0.0), "land and sea");
    }

    /// Coarse year and its hand-over to the live air (map version 11; 12 air cells a face edge on 8): same map to the
    /// bit on the pool and one thread (5 minutes; by hand; passed 2026-11-25).
    #[ignore]
    #[test]
    fn the_coarse_year_bakes_the_same_on_one_thread() {
        assert_ne!(life::air_cells(1536.0, life::LifeParams::default().air_cell_m, 2), (12, 12), "the coarse path");
        let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| Map::bake(5, 1536));
        assert_eq!(one.hash, shared(5, 1536).hash);
    }

    /// What is made of a map's cells is made with its own maths, baked or read from its file: an older one's with the system's.
    #[test]
    fn an_older_maps_ground_is_as_rough_as_it_was() {
        for (m, old) in [(Map::bake_v24(5, 256), true), (Map::bake(5, 256), false)] {
            let read = Map::from_bytes(&m.to_bytes()).unwrap();
            let (system, same) = (crate::same::system(|| m.roughs()), m.roughs());
            assert_ne!(system, same, "the two maths differ here, or this tests nothing");
            let want = if old { &system } else { &same };
            assert!(&m.rough == want && &read.rough == want, "version {}", m.version);
        }
    }

    /// A world of each generation is kept where its map is looked for: `file_at` names the version `get_at` gives; a
    /// generation before `world::OLDEST` has none (ADR 0470).
    #[test]
    fn a_generations_map_is_kept_under_its_own_version() {
        use crate::world::*;
        for (gen, v) in [(PLANETS, VERSION), (SAME_MATHS, BEFORE_FALLS), (NESTED_WATER, 24), (DESERT_HILLS, 23), (SHORT_YEAR, 22), (SWAMPS, 21), (ISLES, 20), (SCALED_LAND, 19), (WIDE_RIVERS, 18)] {
            let m = get_at(5, 256, gen);
            assert_eq!(m.version, v, "generation {gen}");
            assert!(file_at(5, 256, gen).to_str().unwrap().ends_with(&format!("-v{v}.map")), "{:?}", file_at(5, 256, gen));
        }
        assert!(std::panic::catch_unwind(|| file_at(5, 256, OLDEST - 1)).is_err(), "generation 26 is no longer played");
    }
}

#[cfg(test)]
mod probe {
    /// Terra map by numbers and as a picture (2026-11-30 report): land heights, biome shares, lake and river cells,
    /// PROBE_PNG (blue water, shaded slopes). PROBE_SEED, PROBE_N. `cargo test -p engine --profile play --lib
    /// probe_terra -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn probe_terra() {
        use super::*;
        let env = |k: &str, d: i64| std::env::var(k).ok().and_then(|v| v.parse::<i64>().ok()).unwrap_or(d);
        let (seed, n) = (env("PROBE_SEED", 968027000) as i32, env("PROBE_N", 12288) as i32);
        // PROBE_BAKE=1 bakes afresh with the land's parameters overridden (RISE_M, COARSE_ITERS, FINE_ITERS), kept nowhere
        let f = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f64>().ok());
        let map = if std::env::var("PROBE_BAKE").is_ok() {
            let d = land::Params::default();
            let p = land::Params { rise: (d.rise.0, f("RISE_M").unwrap_or(d.rise.1)), coarse_iters: f("COARSE_ITERS").map_or(d.coarse_iters, |v| v as usize), huge: (d.huge.0, f("FINE_ITERS").map_or(d.huge.1, |v| v as usize)), ..d };
            std::sync::Arc::new(Map::bake_with(seed, n, &p))
        } else {
            get(seed, n)
        };
        let m = map.m as usize;
        let lake: std::collections::HashSet<u32> = map.lakes.iter().map(|l| l.0).collect();
        let land: Vec<usize> = (0..map.h.len()).filter(|&c| map.h[c] > 0.0 && !lake.contains(&(c as u32))).collect();
        let mut hs: Vec<f32> = land.iter().map(|&c| map.h[c]).collect();
        hs.sort_by(f32::total_cmp);
        let q = |s: f32| hs[((hs.len() - 1) as f32 * s) as usize].round();
        println!("PROBE seed {seed} n {n} m {m} v{}: land cells {} lakes {} ({} lake cells, {:.2} % of land) river cells {} ({:.2} %)", map.version, land.len(), map.lakes.iter().map(|l| l.1.to_bits()).collect::<std::collections::HashSet<_>>().len(), lake.len(), lake.len() as f64 / land.len() as f64 * 100.0, map.rivers.len(), map.rivers.len() as f64 / land.len() as f64 * 100.0);
        println!("PROBE height m (10 25 50 75 90 99 %): {:?}", [0.1, 0.25, 0.5, 0.75, 0.9, 0.99].map(q));
        let shares: Vec<String> = (0..life::ALL_BIOMES).filter(|&b| life::is_land(b as u8)).map(|b| format!("{} {:.1}", life::named(b as u8).unwrap().0, land.iter().filter(|&&c| map.biome[c] as usize == b).count() as f64 / land.len() as f64 * 100.0)).collect();
        println!("PROBE biomes % of land: {}", shares.join(", "));
        // PROBE_ALPINE: stand lines over alpine land, a few heights up its range, at a cell 40 m under its highest neighbour within 6
        if std::env::var("PROBE_ALPINE").is_ok() {
            let g = grid::Grid::new(m, 1.0);
            let mut al: Vec<usize> = land.iter().copied().filter(|&c| map.biome[c] == life::ALPINE).collect();
            al.sort_by(|&a, &b| map.h[a].total_cmp(&map.h[b]));
            for q in [0.2, 0.5, 0.8, 0.97] {
                let c = al[((al.len() - 1) as f64 * q) as usize];
                let d = g.d(c as u32);
                println!("PROBE alpine {:.0} m: run=stand at={:.6},{:.6},{:.6} eye=30 pitch=-15", map.h[c], d.x, d.y, d.z);
            }
        }
        if let Ok(path) = std::env::var("PROBE_PNG") {
            let (w, h) = (1600usize, 800usize);
            let g = grid::Grid::new(m, 1.0);
            let cell = |x: usize, y: usize| {
                let (lat, lon) = ((0.5 - (y as f64 + 0.5) / h as f64) * std::f64::consts::PI, ((x as f64 + 0.5) / w as f64 - 0.5) * std::f64::consts::TAU);
                g.locate(glam::DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin())) as usize
            };
            let cells: Vec<usize> = (0..w * h).map(|k| cell(k % w, k / w)).collect();
            let mut img = pictures::Img { w, h, px: vec![[0; 3]; w * h] };
            for k in 0..w * h {
                let c = cells[k];
                let z = map.h[c];
                let rgb = if lake.contains(&(c as u32)) { [60, 120, 190] } else if z < 0.0 { [30, 70, 140] } else { life::named(map.biome[c]).map_or([128, 128, 128], |b| b.1) };
                let e = map.h[cells[(k / w) * w + (k + 1) % w]].max(0.0) - z.max(0.0);
                let s = (1.0 - e * 0.02).clamp(0.6, 1.3);
                img.px[k] = rgb.map(|v| (v as f32 * if z >= 0.0 { s } else { 1.0 }).clamp(0.0, 255.0) as u8);
            }
            for r in &map.rivers {
                let d = g.d(r.cell);
                let (lat, lon) = (d.z.clamp(-1.0, 1.0).asin(), d.y.atan2(d.x));
                let x = ((lon / std::f64::consts::TAU + 0.5) * w as f64) as i64;
                let y = ((0.5 - lat / std::f64::consts::PI) * h as f64) as i64;
                img.put(x, y, [50, 110, 200]);
            }
            img.save(&path).unwrap();
        }
    }
}

/// Flat Terra (`world::FLAT`): every cell `FLAT_M` over sea, grassland on basin rock, no river, lake, volcano, water
/// table or climate; memory only (`LOADED`). shortcut: no climate, so plain air.
pub fn flat(seed: i32, n: i32) -> Arc<Map> {
    // (its version is in its hash, which its saves name: held, as nothing of a flat map changes with `VERSION`)
    flat_as(seed, n, BEFORE_FALLS)
}

/// The flat map with `version` in its bytes: a save made while it followed `VERSION` names that one's hash (`for_hash`).
fn flat_as(seed: i32, n: i32, version: u32) -> Arc<Map> {
    let key = u32::MAX - version;
    if let Some(m) = LOADED.lock().unwrap().get(&(seed, n, key)).and_then(Weak::upgrade) {
        return m;
    }
    // (coarse: one height needs few cells, and the giant planet's would be a quarter of a gigabyte at the bake's)
    let m = (n / 32).max(4) as u32;
    let cells = 6 * (m * m) as usize;
    let mut map = Map { version, seed, n, m, h: vec![FLAT_M; cells], biome: vec![life::GRASSLAND; cells], rock: vec![rock::BASIN; cells], ..Map::empty() };
    map.finish(&map.to_bytes());
    map.rough = vec![0.0; cells];
    map.flat = true;
    let map = Arc::new(map);
    LOADED.lock().unwrap().insert((seed, n, key), Arc::downgrade(&map));
    map
}

/// The flat world's ground over the sea, m: dry, with no water to fill.
pub const FLAT_M: f32 = 24.0;
