//! Body: construction, the baked map's lookups, ground, plants' feet, caves and ores.
use crate::same::Same;
use super::*;

#[cfg(test)]
thread_local! {
    /// Columns' heat parts made on this thread (`Body::heat_part_made`): what a test bounds.
    pub(crate) static PARTS_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How hot the top of a wholly molten core is over the ground, C, and a body's by the molten share of its core's radius (Terra's
/// 0.65: some 3000); and how thick the layer over it is that takes this heat, a share of the body's radius (`Body::geotherm`).
const CORE_HOT: f64 = 4600.0;
const CORE_LAYER: f64 = 0.01;

impl Body {
    /// The radius of a body of `n` columns per face edge, m: 6 n^2 columns cover 4 pi R^2.
    pub fn radius_of(n: i32) -> f64 {
        n as f64 * BLOCK / (2.0 * PI / 3.0).sqrt()
    }
    pub fn new(centre: DVec3, n: i32, seed: i32) -> Self {
        assert!(n > 0 && n % CS == 0, "columns per face edge must be a multiple of {CS}");
        let mut noise = FastNoiseLite::with_seed(seed);
        noise.set_noise_type(Some(NoiseType::OpenSimplex2));
        noise.set_fractal_type(Some(FractalType::FBm));
        noise.set_fractal_octaves(Some(4));
        noise.set_fractal_lacunarity(Some(2.0));
        noise.set_fractal_gain(Some(0.5));
        noise.set_frequency(Some(1.0 / 120.0));
        let radius = Body::radius_of(n);
        let lnq = (1.0 + BLOCK / radius).ln_same();
        // small bodies keep half their radius; the deep ground lies under the old floor, layer for layer
        let r0 = (radius - CRUST.min(radius * 0.5)) * (-lnq * deep_layers(n) as f64).exp_same();
        let layers = (((radius + AMP + BUILD_HEADROOM) / r0).ln_same() / lnq).ceil() as i32;
        Body { name: String::new(), air: false, gas: false, icy: false, parent: INERTIAL, orbit: 0.0, period: 0.0, year: crate::sky::YEAR, day: 0.0, tumble: None, lean: 0.0, centre, radius, n, root_level: (n / CS).trailing_zeros() as u8, r0, lnq, warp: 0.0, layers, mantle: 0, gen: 0, noise, sea: None, core: None, interior: Interior::new(&BODIES[0].makeup, radius, crate::interior::spin(None, crate::sky::YEAR, crate::sky::YEAR), None), land: None, spawn: DVec3::Y, ground: *GEN, caves: Vec::new(), cave_tiles: FxMap::default(), cave_cols: FxMap::default(), shell_sea: None, thin: Default::default(), pools: Default::default(), ores: Vec::new(), ore_tiles: FxMap::default(), ore_z: Vec::new(), tiles: HeightCache::default(), jets: Default::default(), lakes: None, monolith: None, city: None, scars: Default::default(), melts: Default::default(), baked: None }
    }
    /// The body as it was before its map (step 6b): a stub of a body whose ground is not in, and what `World::loader`
    /// gives its map to, its noise made again of its seed `seed`. Only for a body not yet on a map (its land is none).
    pub(crate) fn stub(&self, seed: i32) -> Body {
        assert!(self.baked.is_none() && self.land.is_none(), "a stub is of a body before its map");
        Body {
            name: self.name.clone(),
            noise: Body::new(self.centre, self.n, seed).noise,
            interior: self.interior.clone(),
            caves: Vec::new(),
            cave_tiles: FxMap::default(),
            cave_cols: FxMap::default(),
            shell_sea: None,
            thin: Default::default(),
            pools: Default::default(),
            ores: Vec::new(),
            ore_tiles: FxMap::default(),
            ore_z: Vec::new(),
            tiles: HeightCache::default(),
            jets: Default::default(),
            lakes: None,
            scars: Default::default(),
            melts: Default::default(),
            baked: None,
            land: None,
            ..*self
        }
    }
    /// The body on the deep grid (ADR 0152, step 1): the same grid carried on down `mantle_layers` more, layer 0
    /// at about R/sqrt 2; every layer above keeps its radius and gains that in index. Set before its map.
    pub fn with_mantle(mut self) -> Self {
        assert!(self.baked.is_none() && self.caves.is_empty() && self.ores.is_empty(), "the mantle goes in before the map");
        let k = mantle_layers(self.n, self.interior.core_share());
        self.r0 *= (-self.lnq * k as f64).exp_same();
        (self.layers, self.mantle) = (self.layers + k, k);
        // the liquid outer core under it (draft the metal sea): one level, at the floor until metal is taken
        self.core = (k > 0 && self.interior.liquid > 0.0).then_some(0.0);
        self
    }
    /// The rock at radius r of a column of rock `rock`, `fallback` the biome's (ADR 0063): the one rule the
    /// mesher's fill and `generated_under` ask. On a body with a mantle, under about 192 m the mantle's rock
    /// that has formed there (ADR 0158): by the pressure and heat of the column at sea level
    /// (isostasy: the same at a radius under hill and sea), the province's heat under the column's air, each
    /// boundary moved by the column's wobble.
    /// Layer 0 over a solid core (a deep body with no metal sea, `World::closed_floor`) is the core's metal; an icy
    /// body's core is rock (its row's), so its floor is stone.
    pub fn rock(&self, rock: Rock, r: f32, fallback: u16) -> u16 {
        if self.mantle > 0 && (r as f64) < self.interior.moho() + MANTLE_LIFT {
            if self.core.is_none() && (r as f64) < self.layer_r(1.0) {
                return if self.icy { GEN[2] } else { *CORE_METAL };
            }
            let sea = self.radius - SEA_DEPTH;
            let heat = rock.air + self.conduction(ROCKS.provinces.get(rock.province as usize).map_or(0.0, |p| p.heat), sea, r as f64);
            let p = ATM + self.rock_weight(sea, r as f64 - rock.wobble as f64);
            if let Some(m) = ROCKS.deep(p as f32, heat) {
                return m;
            }
        }
        ROCKS.at(rock, r, fallback)
    }
    /// The weight of the rock between radius r and the ground at radius `ground` over it, MPa (`Interior::rock_weight`).
    pub fn rock_weight(&self, ground: f64, r: f64) -> f64 {
        self.interior.rock_weight(ground, r)
    }
    /// The pressure at layer z of column (face, i, j), MPa (ADR 0158): the weight of what lies above as generated, and
    /// 1 atmosphere at the top. None without a map, as `heat`; a dig does not change it.
    pub fn pressure(&self, face: u8, i: i32, j: i32, z: f64) -> Option<f32> {
        self.baked.as_ref()?;
        let (ground, r) = (self.col_height(face, i, j), self.layer_r(z));
        let top = self.water_at(face, i, j).map_or(ground, |w| self.layer_r(w.0).max(ground));
        let water = WATER_DENSITY * self.interior.weight_g * 1e-6 * (top - r.max(ground)).max(0.0);
        Some((ATM + water + self.rock_weight(ground, r)) as f32)
    }
    /// The body on a baked map (ADR 0043): its heights, biomes, ground and plants, and its spawn.
    pub fn with_map(mut self, map: Arc<Map>) -> Self {
        assert_eq!(map.n, self.n, "a map of another planet size");
        let mut detail = FastNoiseLite::with_seed(map.seed ^ 0x6e7a);
        detail.set_noise_type(Some(NoiseType::OpenSimplex2));
        detail.set_fractal_type(Some(FractalType::FBm));
        detail.set_fractal_octaves(Some(2));
        detail.set_frequency(Some(1.0 / 12.0));
        let mut jitter = FastNoiseLite::with_seed(map.seed ^ 0x1f7e);
        jitter.set_noise_type(Some(NoiseType::OpenSimplex2));
        jitter.set_frequency(Some(1.0 / 24.0));
        let mut fold = FastNoiseLite::with_seed(map.seed ^ 0x0f01);
        fold.set_noise_type(Some(NoiseType::OpenSimplex2));
        fold.set_fractal_type(Some(FractalType::FBm));
        fold.set_fractal_octaves(Some(2));
        fold.set_frequency(Some(1.0));
        // (Terra's, whose maps are versions 1 to `VERSION`: a kinder start than the bake's from `KIND_START` on)
        let t = std::time::Instant::now();
        let kind = if self.gen >= KIND_START && map.version <= crate::bake::VERSION && !map.flat { crate::bake::start::kind(&map, self.radius) } else { None };
        let spawn = kind.unwrap_or(DVec3::from_array(map.spawn));
        if kind.is_some() && std::env::var_os("WORLD_LAPS").is_some() {
            eprintln!("[world]   {}: a kind start: {:.2} s", self.name, t.elapsed().as_secs_f64());
        }
        // each flow's cut: the noise's value over which its share of 4096 directions spread over the sphere lie
        let flow_cut = ROCKS
            .provinces
            .iter()
            .map(|p| {
                let Some(f) = p.flow else { return f32::INFINITY };
                let k = self.radius / f.width as f64;
                let mut v: Vec<f32> = (0..4096).map(|n| flow_noise_of(&fold, fibonacci(n, 4096) * k)).collect();
                v.sort_by(f32::total_cmp);
                v[((1.0 - f.share as f64) * 4095.0).round() as usize]
            })
            .collect();
        let vents = crate::vents::on(&self.name, &map, self.gen);
        let grid = crate::bake::grid::Grid::bare(map.m as usize, 1.0);
        let live = map.volcanoes.iter().filter(|v| v.alive).map(|v| {
            let (f, i, j) = grid.fij(v.cell);
            grid.dir_at(f, i as f64 + 0.5, j as f64 + 0.5)
        });
        let faults = if vents.is_empty() { live.collect() } else { vents.iter().map(|v| v.dir).collect() };
        self.baked = Some(Box::new(Baked { faults, seed: map.seed as u32 as u64, map: map.clone(), detail, jitter, fold, flow_cut, craters: Vec::new(), vents, floods: Default::default(), swell: Default::default(), spots: Default::default(), levels: Default::default() }));
        // WORLD_LAPS=1: the parts of a body's build, as the bake's BAKE_LAPS does for a map
        let laps = std::env::var_os("WORLD_LAPS").is_some();
        let mut t = std::time::Instant::now();
        // the volcanoes on the ground as generated (a map of version 9 on), before the plants and caves ask for them
        let craters = self.craters_of(&map);
        self.baked.as_mut().unwrap().craters = craters;
        self.sea = Some(self.layer_of(self.radius - SEA_DEPTH).floor() + 0.875);
        if laps {
            eprintln!("[world]   {}: its baked maps and sea: {:.2} s", self.name, t.elapsed().as_secs_f64());
            t = std::time::Instant::now();
        }
        // (its standing shapes ask whether it is an airless body: known before the spawn keeps clear of them)
        if self.gen >= LANDMARKS && self.map().is_some_and(|m| m.crust()) {
            self.sea = None;
        }
        // the scored spawn, moved to the nearest column with no plant within a step
        let (f, x, y) = self.locate(spawn);
        let (i0, j0) = (x as i32, y as i32);
        // (also a column a block and a half over the sea: on hill country the nearest clear column
        // of a forest by the shore was the beach, 0.6 m over the water on the 512 planet of seed 5)
        let dry = |i: i32, j: i32| self.sea.is_none_or(|sea| self.first_air(self.col_height(f as u8, i, j)) as f64 > sea + 1.5);
        let clear = |i: i32, j: i32| dry(i, j) && (-1..=1).all(|a| (-1..=1).all(|b| self.col_plants(f as u8, i + a, j + b).is_empty()));
        let at = (0..=12).flat_map(|r| (-r..=r).flat_map(move |a| (-r..=r).map(move |b| (a, b))).filter(move |(a, b): &(i32, i32)| a.abs().max(b.abs()) == r)).find(|(a, b)| clear(i0 + a, j0 + b));
        let (a, b) = at.unwrap_or((0, 0));
        self.spawn = self.dir(f, (i0 + a) as f64 + 0.5, (j0 + b) as f64 + 0.5);
        if let Some(c) = self.city {
            let (i, j) = c.column(super::city::ARRIVE.0, super::city::ARRIVE.1);
            self.spawn = self.dir(City::FACE as usize, i as f64 + 0.5, j as f64 + 0.5);
        }
        if laps {
            eprintln!("[world]   {}: its spawn: {:.2} s", self.name, t.elapsed().as_secs_f64());
            t = std::time::Instant::now();
        }
        // an airless body has no sea: its caves and ores ask no water and no shore (the ocean above keeps its old sea)
        if self.map().is_some_and(|m| m.crust()) {
            self.sea = None;
        }
        // the caves are most of a body's build (and the bar's window for it, `bake::part`): they report from
        // `caves::make` as their walks end
        crate::bake::part("the caves", 0.0);
        // (the flat world has none, nor ores: nothing in the way, `bake::flat`)
        let flat = map.flat;
        let mut caves = if flat { Vec::new() } else { crate::caves::make_cached(&self, self.baked.as_ref().unwrap().seed) };
        crate::bake::part("the caves", 1.0);
        // a volcano's foot holds its own hollows alone: its lava lies in them and nowhere else
        let craters = self.craters().to_vec();
        if !craters.is_empty() {
            caves.retain(|k| !craters.iter().any(|c| c.face == k.face && (k.at.x - c.at.0).hypot_same(k.at.y - c.at.1) < c.v.radius as f64 + k.r + 2.0));
            caves.extend(craters.iter().flat_map(|c| self.crater_caves(c)));
        }
        // on the warped grid a column is not a metre: a cave's reach sideways is counted in the columns of its
        // place, its height stays in layers (near a corner a tube was a third as wide as it was high; the review
        // of generation 13). The old grid's caves are as they were, to the bit.
        if self.warp != 0.0 {
            use rayon::prelude::*;
            caves.par_iter_mut().with_min_len(1024).for_each(|c| c.r /= self.col_m(c.face as usize, c.at.x, c.at.y));
        }
        self.set_caves(caves);
        self.shell_sea = shell_sea::ShellSea::of(&self);
        if laps {
            eprintln!("[world]   {}: its caves: {:.2} s", self.name, t.elapsed().as_secs_f64());
            t = std::time::Instant::now();
        }
        let ores = if flat { Vec::new() } else { crate::ore::place(&self, self.baked.as_ref().unwrap().seed) };
        self.set_ores(ores);
        if laps {
            eprintln!("[world]   {}: its ores: {:.2} s", self.name, t.elapsed().as_secs_f64());
        }
        let mut jets = crate::geysers::of_map(&map);
        jets.iter_mut().for_each(|j| j.foot = self.height(j.mouth));
        self.jets = jets.into();
        self.lakes = crate::bake::crusts::lakes(map.version).map(|(f, h)| (self.layer_of(self.radius + h), crate::fluids::FLUIDS.kind(f).expect("a lake's fluid (data/fluids.toml)")));
        // (read off the map here, where a body is built off the frame's thread, not where the drawing first asks)
        (self.floods(), self.swell());
        // plants were looked at for the spawn before the caves were in
        self.baked.as_ref().unwrap().spots.lock().unwrap().clear();
        self.tiles.plants.lock().unwrap().clear();
        self
    }
    /// The map it was baked from, if it was.
    pub fn map(&self) -> Option<&Arc<Map>> {
        self.baked.as_ref().map(|b| &b.map)
    }
    /// Whether it stands on the flat world's map (`bake::flat`): nothing grows or lies on it.
    pub fn flat(&self) -> bool {
        self.map().is_some_and(|m| m.flat)
    }
    /// Whether it is Callisto of a world of generation `PLANETS` on, whose ice holds ore (`bake::icy::province`): her older worlds are ice
    /// alone, and so are the other moons her bake makes.
    fn ringed(&self, m: &Map) -> bool {
        self.gen >= super::PLANETS && crate::bake::icy::is(m.version) && self.name == "Callisto"
    }
    /// Whether `rock_at` answers a province here: a map with a rock layer, Luna's (0165-bake-stages), Mars's or Mercury's. Without one no ore body or cave by rock is made.
    pub fn rock_field(&self) -> bool {
        self.map().is_some_and(|m| self.ringed(m) || !m.rock.is_empty() || crate::bake::luna::is(m.version) || crate::bake::mars::is(m.version) || crate::bake::venus::is(m.version) || crate::bake::mercury::is(m.version) || crate::bake::crusts::of(m.version).is_some_and(|c| !c.provinces.is_empty()))
    }
    /// The row of `data/bodies.toml` whose provinces its rock field names (`Map::rock`): a mineral or cave kind is made
    /// only on the body its provinces are of.
    pub fn rock_body(&self) -> usize {
        match self.map() {
            Some(m) if crate::bake::luna::is(m.version) => crate::bodies::moon(&BODIES).unwrap_or(0),
            // (more than one moon bakes on Callisto's ice)
            Some(m) if crate::bake::icy::is(m.version) => BODIES.iter().position(|r| r.name == self.name).unwrap_or(0),
            // shortcut: the first row whose bake makes a map of this version; a second such row needs its index in the body
            Some(m) if m.version > crate::bake::VERSION => BODIES.iter().position(|r| r.bake.as_ref().is_some_and(|b| b.makes(m.version))).unwrap_or(0),
            _ => 0,
        }
    }
    /// The face of direction d and its point there in columns (i = 3.5 is the middle of column 3).
    pub fn locate(&self, d: DVec3) -> (usize, f64, f64) {
        let a = d.abs();
        let f = if a.x >= a.y && a.x >= a.z { (d.x < 0.0) as usize } else if a.y >= a.z { 2 + (d.y < 0.0) as usize } else { 4 + (d.z < 0.0) as usize };
        let [nn, s, t] = AX[f].map(|v| v.as_dvec3());
        let dn = d.dot(nn);
        let col = |w: f64| ((w / dn).atan_same() / FRAC_PI_2 * 2.0 + 1.0) * 0.5 * self.n as f64;
        if self.warp == 0.0 {
            return (f, col(d.dot(s)), col(d.dot(t)));
        }
        let (i, j) = self.unwarp_col(col(d.dot(s)), col(d.dot(t)));
        (f, i, j)
    }
    /// Face point (i, j) of the block grid in columns as the equi-angular grid's columns: where `dir` lays it, and
    /// where the baked map (which is equi-angular by direction) is read for it. Itself with no warp.
    pub fn warp_col(&self, i: f64, j: f64) -> (f64, f64) {
        if self.warp == 0.0 {
            return (i, j);
        }
        let h = self.n as f64 * 0.5;
        let v = crate::warp::value((i - h) / h, (j - h) / h);
        (i + self.warp * h * v[0], j + self.warp * h * v[1])
    }
    /// `warp_col`'s inverse: the block grid's point at the equi-angular grid's point (i, j).
    pub fn unwarp_col(&self, i: f64, j: f64) -> (f64, f64) {
        if self.warp == 0.0 {
            return (i, j);
        }
        let h = self.n as f64 * 0.5;
        let (a, b) = crate::warp::unwarp((i - h) / h, (j - h) / h, self.warp);
        (h + a * h, h + b * h)
    }
    /// Block-grid face point (i, j) as a point of the baked map's cells (`s` its cells a column).
    pub(crate) fn map_xy(&self, s: f64, i: f64, j: f64) -> (f64, f64) {
        let (x, y) = self.warp_col(i, j);
        (x * s, y * s)
    }
    /// The water generation puts over column (i, j) (W5, ADR 0059): its top as a layer coordinate, the account it books
    /// against (`liquid::Ground::reach`), and for a river its flow per column of width, its surface's fall and the
    /// runoff it gathers. The sea is where no river or lake is, or where theirs would stand under it.
    pub fn water_at(&self, face: u8, i: i32, j: i32) -> Option<(f64, u32, Option<(f64, f64, f64)>)> {
        self.water_under(face, i, j, self.sea_level())
    }
    /// `water_at` with the sea at its rest, whatever its tide (`tide`): what the generated blocks go by (beds, sills, plants,
    /// caves), so none changes as the sea moves.
    pub fn rest_water_at(&self, face: u8, i: i32, j: i32) -> Option<(f64, u32, Option<(f64, f64, f64)>)> {
        self.water_under(face, i, j, self.sea)
    }
    fn water_under(&self, face: u8, i: i32, j: i32, sea: Option<f64>) -> Option<(f64, u32, Option<(f64, f64, f64)>)> {
        let sea = sea.filter(|_| !self.sea_gone(face, i, j)).map(|s| (s, crate::liquid::SEA, None));
        match self.land_water(face, i, j) {
            Some(w) if !sea.is_some_and(|s| s.0 >= w.0) => Some(w),
            _ => sea,
        }
    }
    /// Whether the account `reach` (`water_at`'s) is a lake's.
    pub fn lake(&self, reach: u32) -> bool {
        self.baked.as_ref().is_some_and(|b| b.map.lines.reaches.get(reach as usize).is_some_and(|r| r.lake))
    }
    /// The sea's top over column (i, j), as a layer coordinate; None where none is generated.
    pub fn sea_top(&self, face: u8, i: i32, j: i32) -> Option<f64> {
        self.sea_level().filter(|_| !self.sea_gone(face, i, j))
    }
    /// Whether a strike keeps the sea out of column (i, j): its bowl, or its lava.
    fn sea_gone(&self, face: u8, i: i32, j: i32) -> bool {
        let d = || self.dir(face as usize, i as f64 + 0.5, j as f64 + 0.5);
        self.sea.is_some() && self.struck() && (self.scar_dry(face, i, j) || self.lava_level(d()).is_some())
    }
    /// The sea a melt turned to lava over column (i, j) (ADR 0437): its level as a layer coordinate and how far it has
    /// cooled there; None where no melt took it or it has given it back. The caller asks whether its floor is under it.
    pub fn lava_sea(&self, face: u8, i: i32, j: i32) -> Option<(f64, u8)> {
        if self.sea.is_none() || !self.struck() {
            return None;
        }
        // (the melt first: a scarred world with none asks no scar)
        let sea = self.lava_level(self.dir(face as usize, i as f64 + 0.5, j as f64 + 0.5))?;
        (!self.scar_dry(face, i, j)).then_some(sea)
    }
    /// The level and stage of the lava a melt over unit direction `d` holds in the low ground: a melted planet's
    /// `LAVA_RISE` over the old sea, also under a younger crater's floor or a spared disc, a lone crater's floor's at the
    /// sea's. None where none lies or the last has cooled: the sea is back then.
    fn lava_level(&self, d: DVec3) -> Option<(f64, u8)> {
        let sea = self.sea?;
        let v = self.melts.read().unwrap_or_else(|e| e.into_inner());
        let mut top = None;
        for m in v.iter().rev().filter(|m| m.over(d, self.radius)) {
            if m.is_whole(self.radius) {
                let own = || m.stage_on(self.radius, 0.0, self.patch(d));
                return (!m.done(self.radius)).then(|| (sea + LAVA_RISE, top.unwrap_or_else(own)));
            }
            top.get_or_insert(m.stage);
        }
        top.filter(|&s| s < COLD).map(|s| (sea, s))
    }
    /// The highest level a melt's lava stands at now (`lava_level`), None where no melt holds any.
    pub fn lava_top(&self) -> Option<f64> {
        let sea = self.sea.filter(|_| self.struck())?;
        let v = self.melts.read().unwrap_or_else(|e| e.into_inner());
        v.iter().filter(|m| !m.done(self.radius)).map(|m| if m.is_whole(self.radius) { sea + LAVA_RISE } else { sea }).max_by(f64::total_cmp)
    }
    /// Metres ground at radius `h` stands over a melted planet's lava seas.
    fn over_lava(&self, h: f64) -> f64 {
        h - self.sea.map_or(self.radius, |s| self.layer_r(s + LAVA_RISE))
    }
    /// Which patch of a cooling crust unit direction `d` is in, -1 to 1 (`Melt::stage_on`), some 300 m wide.
    fn patch(&self, d: DVec3) -> f64 {
        self.baked.as_ref().map_or(0.0, |b| {
            let p = d * (self.radius * 24.0 / 300.0);
            b.jitter.get_noise_3d(p.x as f32, p.y as f32, p.z as f32) as f64
        })
    }
    /// Whether column (i, j) lies in the bowl of a scar struck on land (ADR 0351): the sea is not there. shortcut: a
    /// scar's middle decides for its whole bowl, its rim taken to hold the sea out; upgrade with the rim's lowest point
    /// against the sea.
    pub fn scar_dry(&self, face: u8, i: i32, j: i32) -> bool {
        if !self.struck() || self.sea.is_none() {
            return false;
        }
        self.scars_offset(self.dir(face as usize, i as f64 + 0.5, j as f64 + 0.5), true) < -1.0
    }
    /// The river or lake generation puts over column (i, j), the sea left out.
    pub fn land_water(&self, face: u8, i: i32, j: i32) -> Option<(f64, u32, Option<(f64, f64, f64)>)> {
        let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
        let b = self.baked.as_ref()?;
        // (the one bit first: most columns are dry)
        let (mx, my) = self.map_xy(b.map.m as f64 / self.n as f64, ci, cj);
        if !b.map.maybe_wet(face as usize, mx, my) {
            return None;
        }
        // (no river or lake stands where a scar lowered its ground: its level was the old ground's; ADR 0351)
        let d = self.dir(face as usize, ci, cj);
        if self.scar_offset(d) < -1.0 || self.melt(d).is_some() {
            return None;
        }
        let w = b.map.water(face as usize, mx, my, d)?;
        let top = self.layer_of(self.radius - SEA_DEPTH + w.level as f64);
        // a lake stands at a whole layer, the top of the sill that holds it (`sill`)
        let top = if b.map.lines.reaches.get(w.reach as usize).is_some_and(|r| r.lake) { top.floor() } else { top };
        // generation carries the dry-weather base of the flow; the rain brings the rest (W5, ADR 0059)
        let (u, q) = (U as f64, U as f64 / 60.0 * crate::weather::BASE);
        let river = (w.q > 0.0).then_some((w.q as f64 * q, w.fall as f64 * u, w.gain as f64 * q));
        Some((top, w.reach, river))
    }
    /// The river over column (i, j) as the map has it: its flow per metre of width (m2/s, the dry weather's) and its
    /// surface's fall; None off a river, on a lake or where a scar lowered the ground (the water wheel's read, ADR
    /// 0374). shortcut: the rain's extra flow (`Liquids::reach_flow`) is not added.
    pub fn river_at(&self, face: u8, i: i32, j: i32) -> Option<crate::bake::rivers::Water> {
        let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
        let b = self.baked.as_ref()?;
        let d = self.dir(face as usize, ci, cj);
        if self.scar_offset(d) < -1.0 || self.melt(d).is_some() {
            return None;
        }
        let s = b.map.m as f64 / self.n as f64;
        let (mx, my) = self.map_xy(s, ci, cj);
        if !b.map.maybe_wet(face as usize, mx, my) {
            return None;
        }
        b.map.water(face as usize, mx, my, self.dir(face as usize, ci, cj)).filter(|w| w.q > 0.0)
    }
    /// The surface radius at face point (i, j) in columns, d its direction, for chunks of `level`: from the
    /// map's mip whose cells are about as wide as the columns, plus the detail; or the noise land.
    pub(crate) fn height_at(&self, face: usize, i: f64, j: f64, d: DVec3, level: u8) -> f64 {
        if self.baked.is_none() {
            return self.height(d);
        }
        if let Some(h) = self.monolith_height(face, i, j, level) {
            return h;
        }
        let h = self.height_raw(face, i, j, d, level);
        if level == 0 {
            let (i, j) = (i.floor() as i32, j.floor() as i32);
            // (most columns: no lake in their map cell or round it, `Lines::wet_cell`, so no sill and no face under one)
            if !self.by_lake(face, i, j) {
                return h;
            }
            if let Some((top, drop)) = self.sill(face, i, j, h) {
                // a lip over a fall is ragged: 0 to 2 blocks over the lake, so it spills through its notches
                // (every third column along a lip is a notch, so a narrow outlet always spills)
                let bump = if drop && (i + j).rem_euclid(3) != 0 { (self.sill_noise(face, i, j, 7.0, 503.0) * 2.5).floor().max(0.0) } else { 0.0 };
                return h.max(self.layer_r(top + bump));
            }
            if let Some(f) = self.sill_face(face, i, j, h) {
                return h.max(f);
            }
        }
        h
    }
    /// False where column (i, j) surely holds no lake and lies in no map cell beside one: `sill` and `sill_face` are None.
    fn by_lake(&self, face: usize, i: i32, j: i32) -> bool {
        let Some(b) = &self.baked else { return false };
        let m = b.map.m as i32;
        let (x, y) = self.map_xy(m as f64 / self.n as f64, i as f64 + 0.5, j as f64 + 0.5);
        let (cx, cy) = (x.floor() as i32, y.floor() as i32);
        !(0..m).contains(&cx) || !(0..m).contains(&cy) || b.map.lines.wet_cell(((face as i32 * m + cy) * m + cx) as u32)
    }
    /// A lake column's sill (ADR 0236 stage 1): where a lake's water stands over column (i, j) of
    /// `face`, its ground at radius `h`, and a neighbour neither holds that lake nor has ground as high as its top (a
    /// lower shore, a river's bed in or out, the sea's floor), the column is raised to the lake's top (a layer), so no
    /// lake stands over a rim that would not hold it: stored and stepped, it keeps its level. `drop`: a neighbour lies
    /// `FALL_M` or more under it, the sill is the lip of a fall. shortcut: a neighbour across a face's seam is not
    /// looked at; a lake at a seam may leak there.
    fn sill(&self, face: usize, i: i32, j: i32, h: f64) -> Option<(f64, bool)> {
        let b = self.baked.as_ref()?;
        let wet = |i: i32, j: i32, h: f64| self.rest_water_at(face as u8, i, j).filter(|w| w.0 > self.first_air(h) as f64);
        let (top, acct, _) = wet(i, j, h)?;
        if !b.map.lines.reaches.get(acct as usize).is_some_and(|r| r.lake) {
            return None;
        }
        let mut low: Option<f64> = None;
        for (x, y) in [(i - 1, j), (i + 1, j), (i, j - 1), (i, j + 1)] {
            if !(0..self.n).contains(&x) || !(0..self.n).contains(&y) {
                continue;
            }
            let (ci, cj) = (x as f64 + 0.5, y as f64 + 0.5);
            let hn = self.height_raw(face, ci, cj, self.dir(face, ci, cj), 0);
            // (by its ground alone: a river's water does not hold a lake, it runs off once stored)
            if wet(x, y, hn).is_some_and(|w| w.1 == acct) {
                continue;
            }
            let g = self.first_air(hn) as f64;
            if g < top {
                low = Some(low.map_or(g, |l| l.min(g)));
            }
        }
        low.map(|l| (top, top - l >= crate::world::falls::FALL_M))
    }
    /// The face under a fall's lip (the developer, 2026-11-26: "make it look like natural rock"): a dry column within
    /// `FACE_REACH` columns of a lip (`sill` with a drop) and under it is raised to a ragged, stepped slope down from
    /// the lip, `d` columns out 2 to 6 m a column lower with a metre and a half of wobble, so the face weathers back in
    /// ledges and meets the canyon's walls; it stays under the lake's top, so the lake still holds and spills over the
    /// steps. Its rock is the ground's own at that height. None elsewhere (one bit and a few river lines away from a lake).
    fn sill_face(&self, face: usize, i: i32, j: i32, h: f64) -> Option<f64> {
        let b = self.baked.as_ref()?;
        let s = b.map.m as f64 / self.n as f64;
        let (x, y) = self.map_xy(s, i as f64 + 0.5, j as f64 + 0.5);
        let (cx, cy) = (x.floor() as i32, y.floor() as i32);
        // (a lake's cells round it standing over it: a river's bank is never a fall's face)
        let m = b.map.m as i32;
        let l = &b.map.lines;
        // a map cell with no lake among its eight (not wet, `Lines::wet_cell`) has none: its nine lookups were half of
        // every baked height's cost
        if (0..m).contains(&cx) && (0..m).contains(&cy) && !l.wet_cell(((face as i32 * m + cy) * m + cx) as u32) {
            return None;
        }
        let hi = (cx - 1..=cx + 1).flat_map(|x| (cy - 1..=cy + 1).map(move |y| (x, y))).filter_map(|(x, y)| {
            let (f, x, y) = fold(face, x, y, m);
            l.lake_of.get(&((f as u32 * b.map.m + y as u32) * b.map.m + x as u32)).map(|&k| l.lake_level[k as usize])
        }).fold(f32::MIN, f32::max);
        if (hi as f64) < h - (self.radius - SEA_DEPTH) + 1.0 {
            return None;
        }
        if self.rest_water_at(face as u8, i, j).is_some_and(|w| w.0 > self.first_air(h) as f64) {
            return None;
        }
        for d in 1..=FACE_REACH {
            for (dx, dy) in (-d..=d).flat_map(|a| (-d..=d).map(move |e| (a, e))).filter(|&(a, e)| a.abs().max(e.abs()) == d) {
                let (x, y) = (i + dx, j + dy);
                if !(0..self.n).contains(&x) || !(0..self.n).contains(&y) {
                    continue;
                }
                let (ci, cj) = (x as f64 + 0.5, y as f64 + 0.5);
                let hx = self.height_raw(face, ci, cj, self.dir(face, ci, cj), 0);
                if let Some((top, true)) = self.sill(face, x, y, hx) {
                    let slope = 4.0 + 2.0 * self.sill_noise(face, i, j, 11.0, 601.0);
                    let wobble = 0.75 * (1.0 + self.sill_noise(face, i, j, 3.0, 709.0));
                    let t = self.layer_r(top) - d as f64 * slope - wobble;
                    return (t > h).then_some(t);
                }
            }
        }
        None
    }
    /// Whether the column at face point (i, j), d its direction, its ground at radius `h`, is a lake's sill or a fall's
    /// face: its ground raised over its own (`height_raw`). Bare rock, no plant. One bit away from water.
    pub(crate) fn lip(&self, face: usize, i: f64, j: f64, d: DVec3, h: f64) -> bool {
        let Some(b) = &self.baked else { return false };
        let (x, y) = self.map_xy(b.map.m as f64 / self.n as f64, i, j);
        b.map.maybe_wet(face, x, y) && h > self.height_raw(face, i.floor() + 0.5, j.floor() + 0.5, d, 0) + 0.01
    }
    /// The jitter noise (24 m) at column (i, j) read at wavelength `w` metres, offset `k` so each is its own field.
    fn sill_noise(&self, face: usize, i: i32, j: i32, w: f64, k: f32) -> f64 {
        let Some(b) = &self.baked else { return 0.0 };
        let p = self.dir(face, i as f64 + 0.5, j as f64 + 0.5) * self.radius;
        b.jitter.get_noise_3d((p.x * 24.0 / w) as f32 + k, (p.y * 24.0 / w) as f32 - k, (p.z * 24.0 / w) as f32 + 2.0 * k) as f64
    }
    /// The marked places where its crust erupts (`World::vents` leaves out the home's).
    pub(crate) fn vents(&self) -> &[crate::vents::Vent] {
        self.baked.as_ref().map_or(&[], |b| &b.vents)
    }
    /// The places its crust moves at (`quakes`): its marked areas, on the home its live volcanoes.
    pub fn faults(&self) -> &[DVec3] {
        self.baked.as_ref().map_or(&[], |b| &b.faults)
    }
    /// Its valleys that flood (`floods`); None on a body without lakes.
    pub(crate) fn floods(&self) -> Option<&crate::floods::Floods> {
        let b = self.baked.as_ref().filter(|_| self.lakes.is_some())?;
        Some(b.floods.get_or_init(|| crate::floods::of(&b.map)))
    }
    /// How high the waves of its lakes may run (`swell`); None on a body without lakes.
    pub fn swell(&self) -> Option<&crate::swell::Swell> {
        let b = self.baked.as_ref().filter(|_| self.lakes.is_some())?;
        let level = crate::bake::crusts::lakes(b.map.version)?.1;
        b.swell.get_or_init(|| crate::swell::Swell::of(self, level)).as_ref()
    }
    /// The scars on it (ADR 0351).
    pub fn scars(&self) -> Vec<Scar> {
        self.scars.read().unwrap_or_else(|e| e.into_inner()).iter().map(|s| s.0).collect()
    }
    /// A scar on its land (ADR 0351): every height made from now on has it; the heights, plant feet and water
    /// levels made before are dropped, so whatever is built again is built on it.
    /// One it has already changes nothing: in singleplayer the client's bodies are the server's own, and hear of it twice.
    pub fn add_scar(&self, s: Scar) {
        if self.scars().contains(&s) {
            return;
        }
        // dry when the ground at its middle stood over the sea before it (`scar_dry`): looked at once, here, as the
        // ground before a scar is a map's uncached heights (per column it held the frame thread for minutes)
        let (f, i, j) = self.locate(s.dir);
        let before = if self.baked.is_some() { self.height_unscarred(f, i, j, s.dir, 0) } else { self.height(s.dir) - self.scar_offset(s.dir) };
        let dry = self.sea.is_some_and(|sea| before > self.layer_r(sea));
        self.scars.write().unwrap_or_else(|e| e.into_inner()).push((s, dry));
        // (only what lies within its blanket: a vent's ground sinks again and again, and the whole planet's heights made anew each time
        // would hold whoever plays on it)
        self.reshaped(self.ring(s.dir, 0.0, s.reach()));
    }
    /// The ground impacts melted.
    pub fn melts(&self) -> Vec<Melt> {
        self.melts.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// Ground melted by a strike, or the same melt cooled a stage: whatever is made from now on has it. A whole body's
    /// melt takes the older ones with it. It only goes on, never back: in singleplayer the client's bodies are the
    /// server's own, and it hears of each step after the server made it, or the next.
    pub fn set_melt(&self, m: Melt) {
        let whole = m.reach >= self.radius * std::f64::consts::PI;
        // (a planet's step by step cooling, its front round it: the heights stay, only what turns is made again)
        let mut cooled = None;
        let mut v = self.melts.write().unwrap_or_else(|e| e.into_inner());
        let mut from = 0.0;
        let taken = v.iter().any(|o| o.born > m.born && !o.done(self.radius) && o.reach >= self.radius * std::f64::consts::PI);
        // (one a younger sheet, still hot, lies wholly over: in singleplayer the client hears of an old sheet's last stage after the server, on
        // this same body, dropped it below)
        let gone = v.iter().any(|o| o.born > m.born && !o.done(self.radius) && self.covers(o, &m));
        match v.iter_mut().find(|o| o.dir == m.dir && o.born == m.born) {
            Some(o) if o.reach >= m.reach && o.stage >= m.stage => return,
            Some(o) => {
                if o.stage == m.stage {
                    from = o.reach;
                } else if o.reach == m.reach && m.is_whole(self.radius) && !m.done(self.radius) {
                    cooled = Some(o.stage);
                }
                *o = m
            }
            // one a younger whole melt took, told late (a cold one takes none: after the clock is set back a new strike is
            // the older by its hour)
            None if taken => return,
            None if gone => return,
            None => v.push(m),
        }
        // (vents erupt for as long as the world runs: what a younger sheet lies wholly over is gone, once cold)
        v.retain(|o| o.born >= m.born || !o.done(self.radius) || o.is_whole(self.radius) || !self.covers(&m, o));
        if whole {
            // (those before it in the list: a younger one lies on it)
            let k = v.iter().position(|o| *o == m).unwrap_or(0);
            v.drain(..k);
        }
        drop(v);
        if let Some(was) = cooled {
            self.cooled(m, was);
            return;
        }
        // only what lies on the ring that changed: the whole planet's heights made again held the server a second a step
        self.reshaped(self.ring(m.dir, from, m.reach));
    }
    /// Whether melted ground `a` lies over all of `b`. (A centimetre's grace: two sheets of one place are some 1e-8 rad apart by the
    /// rounding of their directions' product.)
    fn covers(&self, a: &Melt, b: &Melt) -> bool {
        a.dir.dot(b.dir).clamp(-1.0, 1.0).acos_same() * self.radius + b.reach <= a.reach + 0.01
    }
    /// Whether tile (face, level, x, y) has any ground from `from` to `to` m round unit direction `up`.
    fn ring(&self, up: DVec3, from: f64, to: f64) -> impl Fn(u8, u8, i32, i32) -> bool + '_ {
        let size = self.radius * std::f64::consts::FRAC_PI_2 / self.n as f64;
        move |face, level, x, y| {
            let (s, half) = ((1 << level) as f64, CS as f64 / 2.0);
            let d = self.dir(face as usize, (x as f64 * CS as f64 + half) * s, (y as f64 * CS as f64 + half) * s);
            let (far, rad) = (d.dot(up).clamp(-1.0, 1.0).acos_same() * self.radius, 2.5 * (half + 2.0) * s * size + 16.0);
            far < to + rad && far > from - rad
        }
    }
    /// The melt over unit direction `d`, the last strike's there; None where none melted it.
    pub fn melt(&self, d: DVec3) -> Option<Melt> {
        if !self.struck() {
            return None;
        }
        let v = self.melts.read().unwrap_or_else(|e| e.into_inner());
        v.iter().rev().find(|m| m.over(d, self.radius)).copied()
    }
    /// How far the melted ground at unit direction `d` has cooled (`MAGMA`, `CRUSTED`, `COLD`); None where none melted it.
    pub fn melt_stage(&self, d: DVec3) -> Option<u8> {
        self.melt(d).map(|m| self.stage_of(&m, d, if m.is_whole(self.radius) { self.height(d) } else { 0.0 }))
    }
    /// Melt `m`'s stage at unit direction `d`, whose ground is at radius `h`.
    fn stage_of(&self, m: &Melt, d: DVec3, h: f64) -> u8 {
        if m.is_whole(self.radius) { m.stage_on(self.radius, self.over_lava(h), self.patch(d)) } else { m.stage.min(COLD) }
    }
    /// How much of its whole surface still blazes (`Melt::blaze`), 0 on a planet never melted or gone cold.
    pub fn blaze(&self) -> f64 {
        if !self.struck() {
            return 0.0;
        }
        self.melts.read().unwrap_or_else(|e| e.into_inner()).iter().map(|m| m.blaze(self.radius)).fold(0.0, f64::max)
    }
    /// Whether layers `lo` to `hi` may hold ground that turns as whole melt `m` cools from step `was` to its own.
    pub fn turns_in(&self, m: &Melt, was: u8, lo: i32, hi: i32) -> bool {
        // (the band is 4 m deep under the ground it goes by)
        m.turns_between(was, self.over_lava(self.layer_r((lo - 1) as f64)), self.over_lava(self.layer_r(hi as f64)) + 5.0)
    }
    /// Whether its melted ground is ice's: slush at most, which burns nothing (Titan, whose rock is ice and whose volcanoes are cold).
    pub fn cold_melt(&self) -> bool {
        self.map().is_some_and(|m| crate::bake::titan::is(m.version))
    }
    /// What its melted ground is made of: running, crusted, cold.
    pub fn molten(&self) -> [u16; 3] {
        if self.cold_melt() { *SLUSH } else { *MOLTEN }
    }
    /// The block a crust of `stage` over the lava sea shows at unit direction `d`: glowing cracks between plates.
    pub(crate) fn crust(&self, stage: u8, d: DVec3) -> u16 {
        let [magma, crust, _] = self.molten();
        let top = self.melt_ground(stage, d, false)[0];
        if top == magma { crust } else { top }
    }
    /// The ground (top, band) melted ground of `stage` shows at unit direction `d`: a magma sea with plates of crust
    /// adrift, a basalt crust with glowing rivers and cracks over magma, cold basalt. The plates and rivers some hundreds
    /// of metres apart show from orbit; the small ones only near (`far`: a cell of many of them).
    fn melt_ground(&self, stage: u8, d: DVec3, far: bool) -> [u16; 2] {
        let [magma, crust, basalt] = self.molten();
        let wave = |w: f64| self.baked.as_ref().map_or(0.3, |b| {
            let p = d * (self.radius * 24.0 / w);
            b.jitter.get_noise_3d(p.x as f32, p.y as f32, p.z as f32).abs()
        });
        match stage {
            // (a plate is crust to its foot: with magma under it every step of a slope showed a glowing stripe)
            0 => [if wave(400.0) > 0.42 || (!far && wave(40.0) > 0.5) { crust } else { magma }; 2],
            1 if wave(400.0) < 0.05 => [magma, magma],
            1 => [if !far && wave(30.0) < 0.1 { crust } else { basalt }, magma],
            _ => [basalt, basalt],
        }
    }
    /// Drops the tiles in which ground turns as whole melt `m` cools from step `was`, and the plants (a lava sea's crust is
    /// one of them, `ice_sheet`). The heights are as they were.
    fn cooled(&self, m: Melt, was: u8) {
        use std::sync::atomic::Ordering::SeqCst;
        // (the epoch under each cache's lock, as `reshaped`)
        let _tiles: Vec<_> = {
            let mut t = self.tiles.map.lock().unwrap_or_else(|e| e.into_inner());
            self.tiles.epoch.fetch_add(1, SeqCst);
            // (a far tile's crust stands up to half a cell over the lava)
            t.extract_if(|k, e| m.turns_between(was, self.over_lava(e.0.min as f64) - (1 << k.1) as f64 - 1.0, self.over_lava(e.0.max as f64))).collect()
        };
        let _plants = {
            let mut p = self.tiles.plants.lock().unwrap_or_else(|e| e.into_inner());
            self.tiles.epoch.fetch_add(1, SeqCst);
            std::mem::take(&mut *p)
        };
    }
    /// Drops what was made of its heights before a scar or melt, on the tiles (face, level, x, y) `on` says: tiles, plant
    /// spots, water levels, the rock's heat.
    fn reshaped(&self, on: impl Fn(u8, u8, i32, i32) -> bool) {
        use std::sync::atomic::Ordering::SeqCst;
        // (the spots and the heat are many to a tile: each tile is asked once)
        let mut asked = FxMap::default();
        let mut on = |k: (u8, u8, i32, i32)| *asked.entry(k).or_insert_with(|| on(k.0, k.1, k.2, k.3));
        // (the epoch moves under each cache's lock, so a worker that began before it does not put back what it made;
        // the heat parts under the tiles' lock too: `col_height` asks them after its tile, and would read a height from
        // before the scar in the new epoch; a part made before it is either dropped here or not kept, `heat_part`)
        // (what goes is freed after the locks: the frame thread's physics takes them per column. The heat, up to a million
        // columns, is taken whole rather than gone through)
        self.tiles.struck.store(true, SeqCst);
        let _freed = {
            let mut m = self.tiles.map.lock().unwrap_or_else(|e| e.into_inner());
            self.tiles.epoch.fetch_add(1, SeqCst);
            let tiles: Vec<_> = m.extract_if(|k, _| on(*k)).collect();
            let heat = std::mem::take(&mut *self.tiles.heat.lock().unwrap_or_else(|e| e.into_inner()));
            let heights = std::mem::take(&mut *self.tiles.heights.lock().unwrap_or_else(|e| e.into_inner()));
            (tiles, heat, heights)
        };
        if let Some(b) = &self.baked {
            let at = |c: i32| (c * crate::biomes::SPACING).div_euclid(CS);
            let _spots: Vec<_> = b.spots.lock().unwrap_or_else(|e| e.into_inner()).extract_if(|k, _| on((k.0, 0, at(k.1), at(k.2)))).collect();
            let _levels: Vec<_> = b.levels.lock().unwrap_or_else(|e| e.into_inner()).extract_if(|k, _| on(*k)).collect();
        }
        // (after the spots they are made from, and the epoch once more under their lock: plants made from a spot of before
        // the scar are dropped here or not kept, `col_plants`)
        let _plants = {
            let mut m = self.tiles.plants.lock().unwrap_or_else(|e| e.into_inner());
            self.tiles.epoch.fetch_add(1, SeqCst);
            std::mem::take(&mut *m)
        };
        let _grottos = {
            let mut m = self.tiles.grottos.lock().unwrap_or_else(|e| e.into_inner());
            self.tiles.epoch.fetch_add(1, SeqCst);
            std::mem::take(&mut *m)
        };
        let _grown = {
            let mut m = self.tiles.grown.lock().unwrap_or_else(|e| e.into_inner());
            self.tiles.epoch.fetch_add(1, SeqCst);
            std::mem::take(&mut *m)
        };
    }
    /// Whether a scar or a melt was ever laid on it: none, the fast way.
    pub(super) fn struck(&self) -> bool {
        self.tiles.struck.load(std::sync::atomic::Ordering::SeqCst)
    }
    /// The scars' epoch (`HeightCache::epoch`): read before making what a cache keeps, kept only if unchanged.
    pub(super) fn scar_epoch(&self) -> u64 {
        self.tiles.epoch.load(std::sync::atomic::Ordering::SeqCst)
    }
    /// What the scars add to the ground at unit direction `d`, m.
    pub fn scar_offset(&self, d: DVec3) -> f64 {
        if !self.struck() {
            return 0.0;
        }
        self.scars_offset(d, false)
    }
    /// `scar_offset` of every scar, or of the dry ones only.
    fn scars_offset(&self, d: DVec3, dry_only: bool) -> f64 {
        let s = self.scars.read().unwrap_or_else(|e| e.into_inner());
        s.iter()
            .filter(|c| (c.1 || !dry_only) && d.dot(c.0.dir) > (3.0 * c.0.radius.max(1.0) / self.radius).min(std::f64::consts::PI).cos_same())
            .map(|c| c.0.offset(self.radius * d.dot(c.0.dir).clamp(-1.0, 1.0).acos_same()))
            .sum()
    }
    /// Surface radius `h` at unit direction `d` with the scars on it, kept within the heights generation's
    /// early-outs know (`AMP` over and under the radius: a bowl no deeper).
    pub(super) fn scarred(&self, h: f64, d: DVec3) -> f64 {
        if !self.struck() {
            return h;
        }
        (h + self.scar_offset(d)).clamp(self.radius - AMP + 8.0, self.radius + AMP - 8.0 - TALLEST as f64)
    }
    /// `height_at` without the lakes' sills.
    fn height_raw(&self, face: usize, i: f64, j: f64, d: DVec3, level: u8) -> f64 {
        // (the noise land's `height` has its scars)
        if self.baked.is_none() {
            return self.height(d);
        }
        let h = self.height_unscarred(face, i, j, d, level);
        self.scarred(h, d)
    }
    fn height_unscarred(&self, face: usize, i: f64, j: f64, d: DVec3, level: u8) -> f64 {
        let Some(b) = &self.baked else { return self.height(d) };
        let s = b.map.m as f64 / self.n as f64;
        let k = (level as i32 - (1.0 / s).log2_same().round() as i32).max(0) as usize;
        let p = d * self.radius;
        // (below, i and j only say where the map is read)
        let (i, j) = self.warp_col(i, j);
        let noise = || b.detail.get_noise_3d(p.x as f32, p.y as f32, p.z as f32) as f64;
        let (mut h, smooth) = if k.min(b.map.mips.len()) > 0 {
            // far columns wider than a cell: the mip alone (worldgen.md, "far chunks")
            let h = b.map.height(face, i * s, j * s, k) as f64;
            (h, h)
        } else {
            debug_assert!(!b.map.rough.is_empty(), "a map of version {} without its roughness", b.map.version);
            let (h, a) = b.map.height_rough(face, i * s, j * s);
            (h as f64 + detail(a as f64, noise()), h as f64)
        };
        // the coast's cliff, before the river beds so a river cuts its gorge through it
        h += self.cliff_raise(b, face, i * s, j * s, d, smooth);
        // the river beds (ADR 0056), after the detail so a bed's line is the bed to the bit
        if let Some(c) = b.map.river(face, i * s, j * s, d, (1u32 << level) as f32) {
            h = h.min(c.cut as f64).max(c.floor as f64);
        }
        self.held_ground(b, h)
    }
    /// The radius of ground `h` metres over the sea's datum, held within what the body's layers leave it.
    pub(super) fn held_ground(&self, b: &Baked, h: f64) -> f64 {
        // maps from before ADR 0105's peaks keep the clamp of AMP 140, so their worlds keep their ground to the bit
        let amp = if (6..=crate::bake::VERSION).contains(&b.map.version) || crate::bake::mars::is(b.map.version) || crate::bake::venus::is(b.map.version) || crate::bake::mercury::is(b.map.version) || crate::bake::crusts::is(b.map.version) { AMP } else { 140.0 };
        self.radius - SEA_DEPTH + h.clamp(-FLOOR, amp - SEA_DEPTH - 2.0 - TALLEST as f64)
    }
    /// What the coast's cliff adds to a column whose smooth ground stands `smooth` m over the sea, at map point (x, y),
    /// direction `d` (ADR 0222, 0224): a natural face whose height wanders along the coast, in two tiers with a ledge
    /// between, and scree at its foot.
    fn cliff_raise(&self, b: &Baked, face: usize, x: f64, y: f64, d: DVec3, smooth: f64) -> f64 {
        // (the lowest a foot wanders to, less the scree's reach)
        if smooth <= 0.0 {
            return 0.0;
        }
        let c = self.cliff(b, face, x, y, d);
        if c <= 0.0 {
            return 0.0;
        }
        // the jitter noise (24 m) read at other scales: wavelength w metres, offset k so each is its own field
        let p = d * self.radius;
        let n = |w: f64, k: f32| b.jitter.get_noise_3d((p.x * 24.0 / w) as f32 + k, (p.y * 24.0 / w) as f32 - k, (p.z * 24.0 / w) as f32 + 2.0 * k) as f64;
        let c = c * (0.7 + 0.3 * n(60.0, 101.0));
        let foot = (CLIFF_FOOT + 0.45 * n(9.0, 211.0)).max(0.05);
        let bench = foot + 0.15 + 0.4 * n(14.0, 307.0).abs();
        let low = 0.4 + 0.25 * n(30.0, 401.0);
        if smooth > bench {
            c
        } else if smooth > foot {
            c * low
        } else {
            // scree: up to a sixth of the face against its foot, falling off over half a metre of the smooth ground
            let t = ((smooth - (foot - SCREE)) / SCREE).max(0.0);
            c * low * 0.35 * t * t
        }
    }
    /// How much a column whose smooth ground (the map's, without the detail) stands over `CLIFF_FOOT` is raised
    /// at map point (x, y) in cells, d its direction (ADR 0222): its provinces' `cliff` (bilinear over the four
    /// cells round it, so a border is no step), times how open the sea is round it: the map's height blurred over
    /// `CLIFF_BLUR` m, 1 at `CLIFF_SEA` and under (a headland), 0 at `CLIFF_LAND` and over (a bay, or inland: the
    /// raise eases out over a blur's width behind the cliff). The face stands where the smooth ground crosses the
    /// foot, so the beach under it is the land the foot leaves. Not on a crust's map, nor under a lake.
    fn cliff(&self, b: &Baked, face: usize, x: f64, y: f64, d: DVec3) -> f64 {
        if b.map.crust() || b.map.rock.is_empty() {
            return 0.0;
        }
        // (inland first: it ends here for most columns)
        let k = (CLIFF_BLUR * b.map.m as f64 / self.n as f64).log2_same().round().max(0.0) as usize;
        let blur = b.map.height(face, x, y, k) as f64;
        let t = ((CLIFF_LAND - blur) / (CLIFF_LAND - CLIFF_SEA)).clamp(0.0, 1.0);
        if t == 0.0 {
            return 0.0;
        }
        let (x0, y0) = ((x - 0.5).floor(), (y - 0.5).floor());
        let (fx, fy) = (x - 0.5 - x0, y - 0.5 - y0);
        let c = |dx: f64, dy: f64| b.map.rock(face, x0 + dx + 0.5, y0 + dy + 0.5).and_then(|p| ROCKS.provinces.get(p as usize)).map_or(0.0, |p| p.cliff as f64);
        let top = (c(0.0, 0.0) * (1.0 - fx) + c(1.0, 0.0) * fx) * (1.0 - fy) + (c(0.0, 1.0) * (1.0 - fx) + c(1.0, 1.0) * fx) * fy;
        if top <= 0.0 {
            return 0.0;
        }
        // shortcut: a lake by the sea keeps its bed and level (its shore is raised round it); a lake's level that
        // follows the cliff when one is found walled in a pit
        if b.map.maybe_wet(face, x, y) && b.map.water(face, x, y, d).is_some_and(|w| w.q == 0.0) {
            return 0.0;
        }
        top * t * t * (3.0 - 2.0 * t)
    }
    /// Face point (i, j) moved by the jitter noise at d, in columns: biome borders and patches wander.
    pub(super) fn jittered(&self, b: &Baked, i: f64, j: f64, d: DVec3) -> (f64, f64) {
        let p = d * self.radius;
        let (x, y, z) = (p.x as f32, p.y as f32, p.z as f32);
        (i + JITTER * b.jitter.get_noise_3d(x, y, z) as f64, j + JITTER * b.jitter.get_noise_3d(x + 517.0, y - 311.0, z + 97.0) as f64)
    }
    /// The seed of its map, None on a planet with no map.
    pub fn baked_seed(&self) -> Option<u64> {
        self.baked.as_ref().map(|b| b.seed)
    }
    /// The biome at face point (i, j) in columns (its direction d), None on a planet with no map.
    pub fn biome_at(&self, face: usize, i: f64, j: f64, d: DVec3) -> Option<u8> {
        let b = self.baked.as_ref()?;
        if self.melt(d).is_some() && !self.cold_melt() {
            return Some(life::MOLTEN);
        }
        let (x, y) = self.jittered(b, i, j, d);
        let s = b.map.m as f64 / self.n as f64;
        let (x, y) = self.map_xy(s, x, y);
        Some(b.map.biome(face, x, y))
    }
    /// The baked year's climate at face point (i, j) in columns (`bake::Map::climate_at`): potential
    /// temperature C, day swing K, rain mm a day; None without a map that keeps one.
    pub fn climate_at(&self, face: usize, i: f64, j: f64) -> Option<(f32, f32, f32)> {
        let b = self.baked.as_ref()?;
        let s = b.map.m as f64 / self.n as f64;
        let (x, y) = self.map_xy(s, i, j);
        b.map.climate_at(face, x, y)
    }
    /// `climate_at`'s mean and swing and `sea_share` at the middle of column (face, i, j), kept.
    pub(super) fn col_climate(&self, face: u8, i: i32, j: i32) -> Option<(f32, f32, f32)> {
        let key = (face, i, j);
        if let Some(&c) = self.tiles.climate.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return c;
        }
        let (f, fi, fj) = (face as usize, i as f64 + 0.5, j as f64 + 0.5);
        let c = self.climate_at(f, fi, fj).map(|(theta, swing, _)| (theta, swing, self.sea_share(f, fi, fj).unwrap_or(0.0)));
        let mut m = self.tiles.climate.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() >= 1 << 18 {
            m.clear();
        }
        // (none before its map comes: asked again)
        if c.is_some() {
            m.insert(key, c);
        }
        c
    }
    /// The share of open water round face point (i, j) in columns (`bake::Map::sea_share`); None without a map
    /// that keeps a climate.
    pub fn sea_share(&self, face: usize, i: f64, j: f64) -> Option<f32> {
        let b = self.baked.as_ref()?;
        let (x, y) = self.map_xy(b.map.m as f64 / self.n as f64, i, j);
        b.map.sea_share(face, x, y)
    }
    /// The baked year's mean air at the ground of column (face, i, j), C: what the bake chose the biome by
    /// (`bake::Map::temp`). None without a map that keeps a climate.
    pub fn year_air(&self, face: usize, i: i32, j: i32) -> Option<f32> {
        let b = self.baked.as_ref()?;
        let s = b.map.m as f64 / self.n as f64;
        let (x, y) = self.map_xy(s, i as f64 + 0.5, j as f64 + 0.5);
        b.map.temp(face, x, y)
    }
    /// How much warmer than its top the rock at radius r is by the province's heat alone, under a top at radius `top`, in a
    /// province warming `g` C a metre at the top: the steady conduction of a sphere, T = a + b / r, held at the core top's value
    /// under the core. What the rock and its minerals formed by, so made worlds keep theirs.
    pub fn conduction(&self, g: f32, top: f64, r: f64) -> f32 {
        let r = r.min(top).max(self.interior.zones[crate::interior::OUTER_CORE].outer).max(1.0);
        (g as f64 * top * (top - r) / r) as f32
    }
    /// How much warmer than its top the rock at radius r is now: `conduction`, and over a core still molten it warms to the core's own heat (`CORE_HOT`) in a thin layer, as the Earth's lowest mantle does
    /// (bugs/2026-12-23_14-33-15); a few hundred metres up nothing of it is left.
    pub fn geotherm(&self, g: f32, top: f64, r: f64) -> f32 {
        let [inner, core] = [crate::interior::INNER_CORE, crate::interior::OUTER_CORE].map(|z| self.interior.zones[z].outer);
        let far = self.conduction(g, top, r);
        let up = (r.min(top) - core).max(0.0) / (CORE_LAYER * top);
        if core <= 0.0 || up > 12.0 {
            return far;
        }
        let hot = CORE_HOT * (1.0 - inner / core);
        (far as f64 + (hot - far as f64).max(0.0) * (-up).exp_same()) as f32
    }
    /// The rock's temperature at layer z of column (face, i, j), C (ADR 0063): the year's mean air at the
    /// ground, and under it `geotherm` by the province's `heat`. None without a map's climate and rock.
    pub fn heat(&self, face: u8, i: i32, j: i32, z: f64) -> Option<f32> {
        self.heats(face, i, j, [z]).map(|[t]| t)
    }
    /// The radius the water of a sea under this body's ice stands at (`bake::crusts::sea_under`); None: no such sea.
    pub fn sea_under(&self) -> Option<f64> {
        crate::bake::crusts::sea_under(self.map()?.version).map(|h| self.radius - SEA_DEPTH + h)
    }
    /// The heat at radius r under ground of radius `top` and heat `air` on a body with a sea under its ice, C: water just over
    /// its freezing point up to the sea's level, and from there an even fall through the ice to the cold ground (steady
    /// conduction through a shell). None on any other body.
    fn under_ice(&self, air: f32, top: f64, r: f64) -> Option<f32> {
        /// The sea's heat, C.
        const SEA_C: f32 = 1.0;
        let sea = self.sea_under()?;
        Some(if r <= sea { SEA_C } else { SEA_C + (air - SEA_C) * ((r - sea) / (top - sea).max(1.0)).min(1.0) as f32 })
    }
    /// The heat the minerals at layer z of column (face, i, j) formed at, C: `heat` without what a molten core adds.
    pub fn formed_heat(&self, face: u8, i: i32, j: i32, z: f64) -> Option<f32> {
        let (air, heat, h) = self.heat_part(face, i, j)?;
        let far = air + self.conduction(heat, self.rock_top(face, i, j, h), self.layer_r(z));
        Some(if self.craters().is_empty() { far } else { self.volcano_heat(self.dir(face as usize, i as f64 + 0.5, j as f64 + 0.5) * self.layer_r(z), far) })
    }
    /// `heat` at several layers of one column, its column's part (the map's air, the rock, the height) asked once.
    pub fn heats<const N: usize>(&self, face: u8, i: i32, j: i32, zs: [f64; N]) -> Option<[f32; N]> {
        let b = self.baked.as_ref()?;
        let (air, heat, h) = self.heat_part(face, i, j)?;
        let h = self.rock_top(face, i, j, h);
        Some(zs.map(|z| {
            let far = self.under_ice(air, h, self.layer_r(z)).unwrap_or_else(|| air + self.geotherm(heat, h, self.layer_r(z)));
            if b.craters.is_empty() {
                return far;
            }
            // a live volcano's chamber and conduit warm the rock round them (generation 10's map)
            self.volcano_heat(self.dir(face as usize, i as f64 + 0.5, j as f64 + 0.5) * self.layer_r(z), far)
        }))
    }
    /// Column (face, i, j)'s part of `heats`: the map's air, its province's heat flow and its height. Kept until the
    /// land is reshaped (`reshaped`): a scar's lava pool asked it of every node once a second, its heights uncached,
    /// 360-585 ms (docs/perf-debt.md).
    fn heat_part(&self, face: u8, i: i32, j: i32) -> Option<(f32, f32, f64)> {
        let key = (face, i, j);
        if let Some(&p) = self.tiles.heat.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return p;
        }
        let epoch = self.scar_epoch();
        let p = self.heat_part_made(face, i, j);
        let mut m = self.tiles.heat.lock().unwrap_or_else(|e| e.into_inner());
        if self.scar_epoch() == epoch {
            // (a column a key: some 40 MB before it starts again)
            if m.len() >= 1 << 20 {
                m.clear();
            }
            m.insert(key, p);
        }
        p
    }
    /// Column (face, i, j)'s height as `heat_part` keeps it, if it does.
    pub(super) fn kept_height(&self, face: u8, i: i32, j: i32) -> Option<f64> {
        self.tiles.heat.lock().unwrap_or_else(|e| e.into_inner()).get(&(face, i, j)).copied().flatten().map(|p| p.2)
    }
    /// `heats` with its column's part made afresh (the reference of `heat_part`'s keeping).
    #[cfg(test)]
    pub(crate) fn heats_made<const N: usize>(&self, face: u8, i: i32, j: i32, zs: [f64; N]) -> Option<[f32; N]> {
        let b = self.baked.as_ref()?;
        let (air, heat, h) = self.heat_part_made(face, i, j)?;
        let h = self.rock_top(face, i, j, h);
        Some(zs.map(|z| {
            let far = self.under_ice(air, h, self.layer_r(z)).unwrap_or_else(|| air + self.geotherm(heat, h, self.layer_r(z)));
            if b.craters.is_empty() {
                return far;
            }
            self.volcano_heat(self.dir(face as usize, i as f64 + 0.5, j as f64 + 0.5) * self.layer_r(z), far)
        }))
    }
    /// `heat_part` made afresh.
    pub(crate) fn heat_part_made(&self, face: u8, i: i32, j: i32) -> Option<(f32, f32, f64)> {
        #[cfg(test)]
        PARTS_MADE.with(|n| n.set(n.get() + 1));
        let b = self.baked.as_ref()?;
        let s = b.map.m as f64 / self.n as f64;
        let (x, y) = self.map_xy(s, i as f64 + 0.5, j as f64 + 0.5);
        let air = b.map.temp(face as usize, x, y).or_else(|| crate::bake::crusts::ground_c(b.map.version))?;
        let p = ROCKS.provinces.get(self.col_rock(face, i, j).province as usize)?;
        Some((air, p.heat, self.col_height(face, i, j)))
    }
    /// The rock at face point (i, j) in columns, d its direction (ADR 0063): the province of the map cell, its
    /// border wandering as the biomes' do, and its layers' top, folded. `Rock::NONE` without a map's rock.
    pub fn rock_at(&self, face: usize, i: f64, j: f64, d: DVec3) -> Rock {
        let Some(b) = &self.baked else { return Rock::NONE };
        self.rock_from(b, face, i, j, d, self.map_point(b, i, j, d))
    }
    /// `rock_at` from the column's `map_point` (a body that has rock).
    pub(super) fn rock_from(&self, b: &Baked, face: usize, i: f64, j: f64, d: DVec3, (_, _, mx, my): (f64, f64, f64, f64)) -> Rock {
        let s = b.map.m as f64 / self.n as f64;
        let Some(p) = b.map.rock(face, mx, my).or_else(|| self.ringed(&b.map).then(|| crate::bake::icy::province(b.map.biome(face, mx, my)))) else { return Rock::NONE };
        let [amp, width] = ROCKS.provinces[p as usize].fold;
        let q = d * (self.radius / width as f64);
        let wave = b.fold.get_noise_3d(q.x as f32, q.y as f32, q.z as f32);
        let top = (self.radius - SEA_DEPTH + ROCKS.datum as f64 + (amp * wave) as f64) as f32;
        let flow = self.flow(b, face, p, s, i, j, d);
        if self.mantle == 0 {
            return Rock { province: p, top, flow, ..Rock::NONE };
        }
        // the mantle's: the year's air over the column's middle, as `heat` reads it, and a slow wave of its own
        let (ax, ay) = self.map_xy(s, i, j);
        let q = d * (self.radius / WOBBLE_M);
        let wobble = ROCKS.wobble * b.fold.get_noise_3d(q.x as f32 + 911.0, q.y as f32 - 377.0, q.z as f32 + 143.0);
        Rock { province: p, top, air: b.map.temp(face, ax, ay).unwrap_or(0.0), wobble, flow }
    }
    /// Where province p's lava flow (`rock::Flow`) lies over face point (i, j), the radius of its foot: its
    /// `thick` metres under the map's ground there; 0 where none lies or in a province without one. Its fields are where a slow noise of the seed is over the cut that leaves `share`.
    #[allow(clippy::too_many_arguments)]
    fn flow(&self, b: &Baked, face: usize, p: u8, s: f64, i: f64, j: f64, d: DVec3) -> f32 {
        let Some(f) = ROCKS.provinces[p as usize].flow else { return 0.0 };
        if flow_noise(b, d * (self.radius / f.width as f64)) < b.flow_cut[p as usize] {
            return 0.0;
        }
        let (mx, my) = self.map_xy(s, i, j);
        let h = b.map.height(face, mx, my, 0) as f64;
        // the coast's cliff raises the ground the flow lies on
        let h = h + self.cliff_raise(b, face, mx, my, d, h);
        (self.radius - SEA_DEPTH + h - f.thick as f64) as f32
    }
    /// The rock of level-0 column (i, j): from its tile when one is cached, else computed (as `col_height`).
    pub fn col_rock(&self, face: u8, i: i32, j: i32) -> Rock {
        if self.baked.is_none() {
            return Rock::NONE;
        }
        let (x, y) = (i.div_euclid(CS), j.div_euclid(CS));
        if let Some(e) = self.tiles.map.lock().unwrap().get(&(face, 0, x, y)) {
            return e.0.rock[(i - x * CS + 1) as usize + (j - y * CS + 1) as usize * P];
        }
        let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
        self.rock_at(face as usize, ci, cj, self.dir(face as usize, ci, cj))
    }
    /// The ground (`material`) at face point (i, j) in columns, d its direction, `h` its surface radius.
    pub(super) fn ground_at(&self, face: usize, i: f64, j: f64, d: DVec3, h: f64) -> [u16; 3] {
        self.ground_biome_at(face, i, j, d, h).0
    }
    /// `ground_at` and the biome it is of (0 on a planet with no map).
    pub(crate) fn ground_biome_at(&self, face: usize, i: f64, j: f64, d: DVec3, h: f64) -> ([u16; 3], u8) {
        let Some(b) = &self.baked else {
            let g = self.ground;
            return (self.melt(d).map_or(g, |m| { let [top, band] = self.melt_ground(self.stage_of(&m, d, h), d, false); [top, band, g[2]] }), 0);
        };
        self.ground_biome_from(b, face, i, j, d, h, self.map_point(b, i, j, d), true, false)
    }
    /// The jittered point of face point (i, j) in columns and in the map's cells: what the ground's and the
    /// rock's lookups both start from (two noise reads and a look at the grid's warp).
    pub(super) fn map_point(&self, b: &Baked, i: f64, j: f64, d: DVec3) -> (f64, f64, f64, f64) {
        let (x, y) = self.jittered(b, i, j, d);
        let (mx, my) = self.map_xy(b.map.m as f64 / self.n as f64, x, y);
        (x, y, mx, my)
    }
    /// `ground_biome_at` from the column's `map_point`.
    /// `fine`: `h` is the column's level-0 height (a far tile's is its mip's). `area`: the column is a far cell
    /// of many patches, its top their commonest block (far colour's spike).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ground_biome_from(&self, b: &Baked, face: usize, i: f64, j: f64, d: DVec3, h: f64, (x, y, mx, my): (f64, f64, f64, f64), fine: bool, area: bool) -> ([u16; 3], u8) {
        let biome = b.map.biome(face, mx, my);
        if let Some(c) = &self.city {
            return (c.ground(face as u8, i.floor() as i32, j.floor() as i32), biome);
        }
        if let Some(m) = self.melt(d) {
            let [top, band] = self.melt_ground(self.stage_of(&m, d, h), d, area);
            return ([top, band, ROWS.biomes[biome as usize].ground[2]], if self.cold_melt() { biome } else { life::MOLTEN });
        }
        // a live volcano's upper cone is bare basalt (`volcano::BARE`)
        if !b.craters.is_empty() && self.bare_cone(face as u8, i.floor() as i32, j.floor() as i32) {
            return ([*super::volcano::BASALT; 3], biome);
        }
        let row = &ROWS.biomes[biome as usize];
        let ground = row.ground.map(|m| self.struck_iron(m));
        let cell = ((x / PATCH).floor() as i64 as u64) ^ ((y / PATCH).floor() as i64 as u64).wrapping_mul(0x9e3779b97f4a7c15);
        let roll = unit(mix(b.seed ^ cell ^ (face as u64) << 56));
        if let Some(bed) = self.bed(b, face, i, j, d, h, biome, ground) {
            return ([bed[0], bed[1], ground[2]], biome);
        }
        // a lake's sill and a fall's face are the province's rock, its strata, to the top (at full detail: a far
        // tile's mip height is not the column's)
        if fine && self.lip(face, i, j, d, h) {
            let rock = self.rock_at(face, i, j, d);
            return ([ROCKS.at(rock, (h - 0.5) as f32, ground[2]), ROCKS.at(rock, (h - 2.0) as f32, ground[2]), ground[2]], biome);
        }
        // the heights' crags are bare rock (ADR 0327)
        if biome == life::ALPINE && b.map.slope(face, mx, my) as f64 > ALPINE_CRAG {
            let rock = self.rock_at(face, i, j, d);
            return ([ROCKS.at(rock, (h - 0.5) as f32, ground[2]), ROCKS.at(rock, (h - 2.0) as f32, ground[2]), ground[2]], biome);
        }
        let over = (h - (self.radius - SEA_DEPTH)) as f32;
        // (a warm reef's bed too has its clay, under the biome's own sand and coral)
        let reef = biome == life::REEF && self.gen >= CLAY_BEDS;
        let band = self.cliff_band(b, face, i, j, d, h, if reef { [ground[0], BED[1], ground[2]] } else { ground });
        ([if area { row.top_far(over) } else { row.top(roll, over) }, band, ground[2]], biome)
    }
    /// The soil band of a dry column (ADR 0224): the biome's, but on a natural cliff (raised 2 m or
    /// more) the province's rock at the band's middle, so a cliff's face is rock under its top block, not a stripe of
    /// soil 4 m deep along each tier.
    #[allow(clippy::too_many_arguments)]
    fn cliff_band(&self, b: &Baked, face: usize, i: f64, j: f64, d: DVec3, h: f64, ground: [u16; 3]) -> u16 {
        let (x, y) = self.map_xy(b.map.m as f64 / self.n as f64, i, j);
        let smooth = b.map.height(face, x, y, 0) as f64;
        if self.cliff_raise(b, face, x, y, d, smooth) < 2.0 {
            return ground[1];
        }
        ROCKS.at(self.rock_at(face, i, j, d), (h - 2.0) as f32, ground[2])
    }
    /// The bed under standing or running water (ADR 0086), top and band, where the column's top lies under the water;
    /// None on dry ground. Steep ground is bare rock; a river lays gravel where it runs fast, sand where gentle, clay
    /// where slow or deep; a lake sand in its shallows, clay in the middle; the sea sand on the beach and shelf, mud
    /// further out; a warm reef keeps coral; a pond's thin edge and a small stream lie on dirt. From `CLAY_BEDS` on clay
    /// lies under the sand and the dirt.
    #[allow(clippy::too_many_arguments)]
    fn bed(&self, b: &Baked, face: usize, i: f64, j: f64, d: DVec3, h: f64, biome: u8, ground: [u16; 3]) -> Option<[u16; 2]> {
        let [sand, clay, mud, gravel, dirt] = *BED;
        let soil = ground[1] == dirt;
        let (top, reach, river) = self.rest_water_at(face as u8, i.floor() as i32, j.floor() as i32)?;
        let depth = self.layer_r(top) - h;
        if depth <= 0.0 {
            return None;
        }
        let sea = river.is_none() && reach == crate::liquid::SEA;
        if sea && biome == life::REEF {
            return None;
        }
        // the slope of the map's cell: the ground's lie, not a column's step
        let s = b.map.m as f64 / self.n as f64;
        let (mx, my) = self.map_xy(s, i, j);
        let slope = b.map.slope(face, mx, my) as f64;
        let bed = if slope > BED_STEEP || (!sea && river.is_none() && biome == life::ALPINE) {
            // the biome's rock where there is no province, as `generated_under` has it under the band
            let rock = ROCKS.at(self.rock_at(face, i, j, d), h as f32, ground[2]);
            return Some([rock, rock]);
        } else if let Some((q, fall, _)) = river {
            // the flow per metre of width as the bake has it (`water_at` scaled it into units)
            let q = q / (U as f64 / 60.0 * crate::weather::BASE);
            match fall / U as f64 {
                f if f >= BED_RAPID => gravel,
                _ if q < BED_STREAM && depth < BED_SOIL && soil => dirt,
                f if f < BED_SLOW || depth >= BED_DEEP_RIVER => clay,
                _ => sand,
            }
        } else if sea {
            if depth >= BED_SHELF {
                return Some([mud, clay]);
            }
            sand
        } else if depth < BED_SOIL && soil {
            dirt
        } else if depth < BED_SHALLOW_LAKE {
            sand
        } else {
            clay
        };
        // (what water lays down is finest at the bottom: clay for the first crucible under any sand or soil)
        Some([bed, if self.gen >= CLAY_BEDS && (bed == sand || bed == dirt) { clay } else { bed }])
    }
    /// The plant at candidate spot (cx, cy) of a face (one each `SPACING` x `SPACING` columns), if one grows
    /// there: on a baked planet, over the sea, its foot inside the face (its crown may reach over the seam, ADR 0100).
    pub fn candidate(&self, face: usize, cx: i32, cy: i32) -> Option<Foot> {
        self.candidate_of(face, cx, cy, false, |_| true)
    }
    /// `candidate` of the trees alone (`candidate(..).filter(trunk)`, to the bit): a spot that grows no tree is
    /// turned down before its ground is looked at (the far tiles' canopy, ADR 0100, 0102).
    pub fn tree_candidate(&self, face: usize, cx: i32, cy: i32) -> Option<Foot> {
        self.candidate_of(face, cx, cy, true, |_| true)
    }
    /// `candidate` (`trees`: `tree_candidate`). `want`: asked with the plant (its layer not known yet) before its ground is looked at, the dear part; false: None.
    pub(super) fn candidate_of(&self, face: usize, cx: i32, cy: i32, trees: bool, want: impl FnOnce(&Foot) -> bool) -> Option<Foot> {
        let b = self.baked.as_ref().filter(|b| !b.map.flat)?;
        // a world without a sea has no plants, but formations of stone and ice from `LANDMARKS` on
        let bare = self.sea.is_none();
        if bare && self.gen < LANDMARKS {
            return None;
        }
        let r = mix(b.seed.wrapping_mul(0x2545f4914f6cdd1d) ^ (face as u64) << 58 ^ (cx as u32 as u64) << 29 ^ cy as u32 as u64);
        let (i, j) = (cx * SPACING + (r % SPACING as u64) as i32, cy * SPACING + ((r >> 8) % SPACING as u64) as i32);
        if i < 0 || j < 0 || i >= self.n || j >= self.n {
            return None;
        }
        if self.by_monolith(face as u8, i, j, REACH + 2) {
            return None;
        }
        let roll = unit(mix(r ^ 0x5eed));
        if bare && roll >= ROWS.stone_rolls {
            return None;
        }
        // nor a tree in a clearing: one patch of four by four spots in eight, by the hash, so sun reaches a
        // forest's floor (ADR 0092)
        let clearing = !bare && mix(b.seed.wrapping_mul(0x9e3779b97f4a7c15) ^ (face as u64) << 58 ^ (cx.div_euclid(4) as u32 as u64) << 29 ^ cy.div_euclid(4) as u32 as u64).is_multiple_of(8);
        // trees alone: a clearing's, or a roll that picks a tree in no biome, is none before the biome is asked
        if trees && (clearing || !ROWS.may_tree(roll)) {
            return None;
        }
        let d = self.dir(face, i as f64 + 0.5, j as f64 + 0.5);
        let row = &ROWS.biomes[self.biome_at(face, i as f64 + 0.5, j as f64 + 0.5, d)? as usize];
        let plant = row.plant(&ROWS.plants, roll, self.gen)?;
        let tree = ROWS.plants[plant].stem() != 0;
        if trees && !tree || clearing && tree {
            return None;
        }
        let [lo, hi] = ROWS.plants[plant].height;
        let foot = Foot { plant, h: lo + ((r >> 16) % (hi - lo + 1) as u64) as i32, v: mix(r ^ 0x7ee5) as u32, i, j, z: 0 };
        if !want(&foot) {
            return None;
        }
        let h = self.height_at(face, i as f64 + 0.5, j as f64 + 0.5, d, 0);
        let z = self.first_air(h);
        if self.sea.is_some_and(|sea| z as f64 <= sea) {
            return None;
        }
        // nor on a lake's sill or a fall's face: bare rock
        if self.lip(face, i as f64 + 0.5, j as f64 + 0.5, d, h) {
            return None;
        }
        // nor in a river or a lake (W5)
        // (a lake's top is a whole layer: the cell at it is dry)
        if self.rest_water_at(face as u8, i, j).is_some_and(|w| (z as f64) < w.0) {
            return None;
        }
        // nor in a volcano's crater, nor with its crown over it (a map of version 9 on): its lava lies in the gaps
        // generation leaves, which a plant would split
        if self.in_crater(face as u8, i, j, ROWS.plants[plant].radius) {
            return None;
        }
        // nor on a live volcano's upper cone
        if !b.craters.is_empty() && self.bare_cone(face as u8, i, j) {
            return None;
        }
        // nor over a cave's open mouth (a skylight, a slot), on a planet with the mantle
        if self.mantle > 0 && self.col_caves(face as u8, i, j).iter().any(|&(lo, hi)| (lo..hi).contains(&(z - 1))) {
            return None;
        }
        // nor a plant whose crown hangs over a cave's open mouth: a skylight is seen from the
        // sky (ADR 0160-generation-number-and-arc-basalt). Columns without a cave cost a tile lookup.
        let crown = ROWS.plants[plant].radius;
        if self.over_cave(face, i, j, crown) {
            return None;
        }
        // a palm only where the year is warm (ADR 0092)
        if ROWS.plants[plant].warm.is_some_and(|t| self.year_air(face, i, j).is_none_or(|a| a < t)) {
            return None;
        }
        // nor a tree whose crown would hang over a river: a river stays open to swim and wade along (the
        // crown's rim and half way in, sixteen columns)
        let p = &ROWS.plants[plant];
        if p.trunk != 0 && p.radius >= 2 {
            let over = |di: i32, dj: i32| {
                let (g, a, c) = fold(face, i + di, j + dj, self.n);
                self.rest_water_at(g as u8, a, c).is_some_and(|w| w.2.is_some())
            };
            for (di, dj) in p.rim() {
                if over(di, dj) || over(di / 2, dj / 2) {
                    return None;
                }
            }
        }
        if !p.shape.stone() {
            return Some(Foot { z, ..foot });
        }
        // on a slope a formation's foot goes down to the lowest ground under it, so that none of it hangs; where it is steeper
        // than that takes, nothing so wide stands
        let mut z = z - crate::biomes::SUNK;
        if self.gen >= KIND_START {
            let ground = |(di, dj): (i32, i32)| {
                let (g, a, c) = fold(face, i + di, j + dj, self.n);
                let (a, c) = (a as f64 + 0.5, c as f64 + 0.5);
                self.first_air(self.height_at(g, a, c, self.dir(g, a, c), 0))
            };
            let under = p.foot(foot.h, foot.v);
            let low = under.iter().copied().map(ground).min().unwrap_or(z).min(z);
            // (nor one whose foot would come through a cave's roof)
            let cave = |&(di, dj): &(i32, i32)| {
                let (g, a, c) = fold(face, i + di, j + dj, self.n);
                self.col_caves(g as u8, a, c).iter().any(|&(lo, hi)| lo < z + crate::biomes::SUNK && hi > low)
            };
            if z - low > crate::biomes::SUNK || under.iter().any(cave) {
                return None;
            }
            z = low;
        }
        Some(Foot { z, ..foot })
    }
    /// The layers [lo, hi) of column (face, i, j) a cave hollows, at layer 0 and up: under the ground they are
    /// air (`World::generated_under`, `generate` at level 0, `Solid::gaps`), over it they change nothing.
    /// shortcut: a cave's ball lies in its face's grid, so one across a seam is cut there; fine while caves
    /// stay clear of the seams (step 2 of W4 places them).
    /// The spans are each cave's merged into sorted, disjoint ones: every reader asks only which layers are hollow.
    pub fn col_caves(&self, face: u8, i: i32, j: i32) -> Spans<'_> {
        if let Some(sea) = &self.shell_sea {
            return self.sea_col(sea, face, i, j);
        }
        let (x, y) = (i.div_euclid(CS), j.div_euclid(CS));
        Spans::Kept(self.cave_cols.get(&(face, x, y)).map_or(&[], |t| t.get(((i - x * CS) + (j - y * CS) * CS) as u16)))
    }
    /// The columns of level-0 footprint (x, y) of `face` that a cave hollows, each with its lowest hollow layer, in a fixed order.
    pub fn cave_columns(&self, face: u8, x: i32, y: i32) -> Vec<IVec3> {
        if self.shell_sea.is_some() {
            return (0..CS * CS).map(|k| (x * CS + k % CS, y * CS + k / CS)).filter_map(|(i, j)| Some(IVec3::new(i, j, self.col_caves(face, i, j).first()?.0))).collect();
        }
        let Some(t) = self.cave_cols.get(&(face, x, y)) else { return Vec::new() };
        // (the last entry is an end mark)
        t.cols[..t.cols.len() - 1].iter().map(|&(k, s)| IVec3::new(x * CS + k as i32 % CS, y * CS + k as i32 / CS, t.spans[s as usize].0)).collect()
    }
    /// Footprint `k`'s grotto spots as kept, else as `make` finds them: made outside the lock, two threads may both, to the
    /// same result.
    pub(crate) fn kept_spots(&self, k: (u8, i32, i32), make: impl FnOnce() -> crate::grotto::Spots) -> crate::grotto::Spots {
        if let Some(s) = self.tiles.grottos.lock().unwrap().get(&k) {
            return *s;
        }
        let epoch = self.scar_epoch();
        let s = make();
        let mut m = self.tiles.grottos.lock().unwrap();
        if self.scar_epoch() == epoch {
            if m.len() >= 1 << 14 {
                m.clear();
            }
            m.insert(k, s);
        }
        s
    }
    /// `grown`, kept, for what asks a column again and again (`grotto::at`).
    pub(crate) fn kept_grown(&self, face: u8, i: i32, j: i32) -> Arc<[crate::grotto::Grown]> {
        if let Some(g) = self.tiles.grown.lock().unwrap().get(&(face, i, j)) {
            return g.clone();
        }
        let epoch = self.scar_epoch();
        let g: Arc<[crate::grotto::Grown]> = self.grown(face, i, j).into();
        let mut m = self.tiles.grown.lock().unwrap();
        if self.scar_epoch() == epoch {
            if m.len() >= 1 << 14 {
                m.clear();
            }
            m.insert((face, i, j), g.clone());
        }
        g
    }
    /// `col_caves` as it was before the merged table: each cave's span in the cave order (the test's reference).
    #[cfg(test)]
    pub(crate) fn col_caves_slow(&self, face: u8, i: i32, j: i32) -> Vec<(i32, i32)> {
        self.tile_caves(face, i.div_euclid(CS), j.div_euclid(CS)).filter_map(|c| c.span(i, j)).collect()
    }
    /// Whether a cave's open mouth lies under the square of `r` columns round (i, j) of `face` (a crown's,
    /// ADR 0160-generation-number-and-arc-basalt): a column of it whose top generated block is hollow. Inside the
    /// face only the hollow columns of the square's footprints are looked at; one over a seam asks each column.
    pub(crate) fn over_cave(&self, face: usize, i: i32, j: i32, r: i32) -> bool {
        let open = |g: usize, a: i32, c: i32, caves: &[(i32, i32)]| {
            let (ci, cj) = (a as f64 + 0.5, c as f64 + 0.5);
            let top = self.first_air(self.height_at(g, ci, cj, self.dir(g, ci, cj), 0)) - 1;
            caves.iter().any(|&(lo, hi)| (lo..hi).contains(&top))
        };
        if !(i - r >= 0 && j - r >= 0 && i + r < self.n && j + r < self.n) {
            return (-r..=r).flat_map(|a| (-r..=r).map(move |c| (a, c))).any(|(di, dj)| {
                let (g, a, c) = fold(face, i + di, j + dj, self.n);
                let caves = self.col_caves(g as u8, a, c);
                !caves.is_empty() && open(g, a, c, &caves)
            });
        }
        let tiles = |v: i32| (v - r).div_euclid(CS)..=(v + r).div_euclid(CS);
        tiles(i).any(|x| {
            tiles(j).any(|y| {
                let Some(t) = self.cave_cols.get(&(face as u8, x, y)) else { return false };
                t.cols.windows(2).any(|w| {
                    let (a, c) = (x * CS + (w[0].0 as i32 % CS), y * CS + (w[0].0 as i32 / CS));
                    (a - i).abs() <= r && (c - j).abs() <= r && open(face, a, c, &t.spans[w[0].1 as usize..w[1].1 as usize])
                })
            })
        })
    }
    /// `over_cave` as `candidate` asked it before: every column of the square (the test's reference).
    #[cfg(test)]
    pub(crate) fn over_cave_slow(&self, face: usize, i: i32, j: i32, r: i32) -> bool {
        let inside = i - r >= 0 && j - r >= 0 && i + r < self.n && j + r < self.n;
        let tiles = |v: i32| (v - r).div_euclid(CS)..=(v + r).div_euclid(CS);
        if inside && tiles(i).all(|x| tiles(j).all(|y| self.tile_caves(face as u8, x, y).next().is_none())) {
            return false;
        }
        for (di, dj) in (-r..=r).flat_map(|a| (-r..=r).map(move |c| (a, c))) {
            let (g, a, c) = fold(face, i + di, j + dj, self.n);
            let caves = self.col_caves_slow(g as u8, a, c);
            if caves.is_empty() {
                continue;
            }
            let (ci, cj) = (a as f64 + 0.5, c as f64 + 0.5);
            let top = self.first_air(self.height_at(g, ci, cj, self.dir(g, ci, cj), 0)) - 1;
            if caves.iter().any(|&(lo, hi)| (lo..hi).contains(&top)) {
                return true;
            }
        }
        false
    }
    /// Asserts `over_cave` is `over_cave_slow` round every cave (every square radius up to 7, at its middle and
    /// its rim), at the seams and over the faces; the squares over a mouth found.
    #[cfg(test)]
    pub(crate) fn check_over_cave(&self) -> usize {
        let mut at: Vec<(usize, i32, i32)> = Vec::new();
        for (k, c) in self.caves.iter().enumerate().filter(|(k, _)| k % 3 == 0) {
            let (ci, cj, e) = (c.at.x.floor() as i32, c.at.y.floor() as i32, c.r.ceil() as i32 + 2);
            at.extend([(0, 0), (e, 0), (-e, 1), (1, e), (-e, -e), (e + 3, -2)].map(|(a, b)| (c.face as usize, ci + a + k as i32 % 2, cj + b)));
        }
        for f in 0..6 {
            for k in (0..self.n).step_by(11) {
                at.extend([(f, 0, k), (f, 3, k), (f, self.n - 2, k), (f, k, 1), (f, k, self.n - 5), (f, k, (k * 7) % self.n)]);
            }
        }
        let mut found = 0;
        for (n, &(f, i, j)) in at.iter().enumerate() {
            for r in [n as i32 % 8, (n as i32 + 3) % 8] {
                let slow = self.over_cave_slow(f, i, j, r);
                found += slow as usize;
                assert_eq!(self.over_cave(f, i, j, r), slow, "face {f} ({i}, {j}) radius {r}");
            }
        }
        found
    }
    /// Asserts `col_caves` is `col_caves_slow`'s union on the columns round every cave (a ring past its reach),
    /// both sides of every seam on a band, and a spread over each face; the columns with a cave checked.
    #[cfg(test)]
    pub(crate) fn check_col_caves(&self) -> usize {
        let union = |mut v: Vec<(i32, i32)>| {
            v.sort_unstable();
            let mut out: Vec<(i32, i32)> = Vec::new();
            for (lo, hi) in v {
                match out.last_mut() {
                    Some(l) if lo <= l.1 => l.1 = l.1.max(hi),
                    _ => out.push((lo, hi)),
                }
            }
            out
        };
        let mut cols: Vec<(u8, i32, i32)> = Vec::new();
        for c in &self.caves {
            let r = c.r.ceil() as i32 + 3;
            let (ci, cj) = (c.at.x.floor() as i32, c.at.y.floor() as i32);
            cols.extend((ci - r..=ci + r).flat_map(|i| (cj - r..=cj + r).map(move |j| (c.face, i, j))));
        }
        for f in 0..6u8 {
            for k in (0..self.n).step_by(7) {
                cols.extend([(f, -1, k), (f, 0, k), (f, self.n - 1, k), (f, self.n, k), (f, k, -1), (f, k, self.n)]);
                cols.extend((0..self.n).step_by(13).map(|j| (f, k, j)));
            }
        }
        cols.sort_unstable();
        cols.dedup();
        let mut hollow = 0;
        for (f, i, j) in cols {
            let mut slow = self.col_caves_slow(f, i, j);
            // (a lake's pit runs up to the floor it was dug in: at its banks' or a step over it)
            slow.extend(self.pool(f, i, j).map(|(lo, l)| (lo, if slow.iter().any(|s| s.0 == l) { l } else { l + 1 })));
            hollow += !slow.is_empty() as usize;
            assert_eq!(*self.col_caves(f, i, j), *union(slow), "column ({f}, {i}, {j})");
        }
        hollow
    }
    /// The caves that reach level-0 footprint (x, y) of a face.
    pub(super) fn tile_caves(&self, face: u8, x: i32, y: i32) -> impl Iterator<Item = &Cave> {
        self.cave_tiles.get(&(face, x, y)).into_iter().flatten().map(|&k| &self.caves[k as usize])
    }
    /// Puts these caves in the ground, in place of any before.
    pub fn set_caves(&mut self, caves: Vec<Cave>) {
        self.cave_tiles.clear();
        // (the lakes were dug in the old ones, and what grew stood on them)
        self.pools = Default::default();
        self.tiles.grottos.lock().unwrap().clear();
        self.tiles.grown.lock().unwrap().clear();
        for (k, c) in caves.iter().enumerate() {
            let span = |v: f64| ((v - c.r - 2.0).floor() as i32).div_euclid(CS)..=((v + c.r + 2.0).floor() as i32).div_euclid(CS);
            for x in span(c.at.x) {
                for y in span(c.at.y) {
                    self.cave_tiles.entry((c.face, x, y)).or_default().push(k as u32);
                }
            }
        }
        // each footprint's columns' spans of the caves that reach it, merged: footprint by footprint on the pool (a span
        // needs |i + 0.5 - x| < r: inside the footprints `cave_tiles` gives it)
        use rayon::prelude::*;
        let tiles: Vec<_> = self.cave_tiles.iter().collect();
        self.cave_cols = tiles.into_par_iter().filter_map(|(&k, on)| Some((k, CaveCols::of(k.1, k.2, on.iter().map(|&c| &caves[c as usize]))?))).collect::<Vec<_>>().into_iter().collect();
        self.caves = caves;
    }
    /// Puts these ore bodies in the ground, in place of any before.
    pub fn set_ores(&mut self, ores: Vec<crate::ore::OreBody>) {
        self.ore_tiles.clear();
        // a body's halo reaches past it (ADR 0095)
        let reach = |o: &crate::ore::OreBody| crate::ore::MINERALS.kinds[o.kind as usize].halo_m * (1.0 + crate::ore::FRAY);
        for (k, o) in ores.iter().enumerate() {
            // and its samples' spread on the ground over it
            let r = o.a.max(o.b).max(crate::ore::SAMPLE_SPREAD_M) + 2.0 + reach(o);
            let span = |v: f64| ((v - r).floor() as i32).div_euclid(CS)..=((v + r).floor() as i32).div_euclid(CS);
            for x in span(o.at.x) {
                for y in span(o.at.y) {
                    self.ore_tiles.entry((o.face, x, y)).or_default().push(k as u32);
                }
            }
        }
        self.ore_z = ores
            .iter()
            .map(|o| if crate::ore::MINERALS.kinds[o.kind as usize].shape.follows_ground() { (self.layer_of((self.radius - AMP - o.at.z - o.h).max(self.r0)) - 1.0, self.layer_of(self.radius + AMP) + 1.0) } else { (o.at.z - o.h - 1.0 - reach(o), o.at.z + o.h + 1.0 + reach(o)) })
            .collect();
        self.ores = ores;
    }
    /// The ore bodies that reach level-0 footprint (x, y) of a face, by index.
    pub(crate) fn tile_ores(&self, face: u8, x: i32, y: i32) -> &[u32] {
        self.ore_tiles.get(&(face, x, y)).map_or(&[], |v| v.as_slice())
    }
    /// The ore spans [lo, hi) of column (face, i, j), whose ground is at radius `ground`, and their bodies,
    /// first body first. A cell in one is ore only where it is ground: not over the ground, not a cave.
    pub fn col_ores(&self, face: u8, i: i32, j: i32, ground: f64) -> Vec<(i32, i32, u32)> {
        let mut out = Vec::new();
        for &k in self.tile_ores(face, i.div_euclid(CS), j.div_euclid(CS)) {
            if let Some((lo, hi)) = self.ores[k as usize].span(self, i, j, ground) {
                out.push((lo, hi, k));
            }
        }
        out
    }
    /// The ore body whose ore generated layer z of column (face, i, j) is, under ground at radius `ground`:
    /// the one rule `World::generated_under`, `generate` and the ledger's count share.
    pub fn ore_at(&self, face: u8, i: i32, j: i32, z: i32, ground: f64) -> Option<u32> {
        if z < 0 || self.in_monolith(face, i, j) || self.tile_ores(face, i.div_euclid(CS), j.div_euclid(CS)).is_empty() || ground < self.layer_r(z as f64 + 0.5) {
            return None;
        }
        // (`col_ores`'s first match, without its list)
        let k = self.tile_ores(face, i.div_euclid(CS), j.div_euclid(CS)).iter().copied().find(|&k| self.ores[k as usize].span(self, i, j, ground).is_some_and(|(lo, hi)| (lo..hi).contains(&z)))?;
        (!self.col_caves(face, i, j).iter().any(|&(lo, hi)| (lo..hi).contains(&z))).then_some(k)
    }
    /// The halo of altered rock that layer z of column (face, i, j) is (ADR 0095), as (body, grade): the
    /// highest grade any body's halo gives the cell, the first body on a tie. The one rule `generated_under`,
    /// `generate` and the report share; they ask it only of rock under the soil band that is no ore or cave.
    pub fn halo_at(&self, face: u8, i: i32, j: i32, z: i32) -> Option<(u32, usize)> {
        let mut best: Option<(u32, usize)> = None;
        for &k in self.tile_ores(face, i.div_euclid(CS), j.div_euclid(CS)) {
            // (its fraying hashed by the layer of the grid without a mantle: the same halo on either)
            if let Some(g) = self.ores[k as usize].halo_grade(face, i, j, z, self.mantle) {
                if best.is_none_or(|(_, b)| g > b) {
                    best = Some((k, g));
                }
            }
        }
        best
    }
    /// The block of grade g of body k's halo.
    pub fn halo_block(&self, k: u32, g: usize) -> u16 {
        crate::ore::MINERALS.kinds[self.ores[k as usize].kind as usize].halo[g]
    }
    /// The ore block of body k.
    pub fn ore_block(&self, k: u32) -> u16 {
        self.ore_of(&self.ores[k as usize])
    }
    /// The ore block of a body `o` of it.
    pub fn ore_of(&self, o: &crate::ore::OreBody) -> u16 {
        self.struck_iron(crate::ore::MINERALS.kinds[o.kind as usize].block)
    }
    /// Block `m` of an iron crater's ground, as this world has it: before `IRON_CRATERS` it was the core's metal, which no tool takes.
    fn struck_iron(&self, m: u16) -> u16 {
        if self.gen < crate::world::IRON_CRATERS && super::FALLEN_IRON.contains(&m) { *super::CORE_METAL } else { m }
    }
}

/// The lava flows' noise at q (`Body::flow`): the folds' noise, moved off them.
fn flow_noise(b: &Baked, q: DVec3) -> f32 {
    flow_noise_of(&b.fold, q)
}

fn flow_noise_of(fold: &FastNoiseLite, q: DVec3) -> f32 {
    fold.get_noise_3d(q.x as f32 - 263.0, q.y as f32 + 721.0, q.z as f32 - 449.0)
}

/// Direction k of n spread evenly over the sphere (a Fibonacci lattice).
pub(crate) fn fibonacci(k: usize, n: usize) -> DVec3 {
    let z = 1.0 - (2.0 * k as f64 + 1.0) / n as f64;
    let a = k as f64 * PI * (3.0 - 5f64.sqrt());
    let s = (1.0 - z * z).sqrt();
    DVec3::new(s * a.cos_same(), s * a.sin_same(), z)
}
