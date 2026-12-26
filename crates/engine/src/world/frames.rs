//! World: its bodies, the ore ledger, frames of reference and gravity.
use crate::same::Same;
use super::*;

/// What a moon's sphere of influence holds over four of its radii, metres (`World::soi`).
const SHIP_ROOM: f64 = 4000.0;

impl World {
    /// The bodies of `data/bodies.toml` in a world of the newest generation (`GENERATION`, the developer 2026-12-05),
    /// on the noise land, with `planet_n` and `moon_n` columns per face edge.
    pub fn new(planet_n: i32, moon_n: i32, seed: i32) -> Self {
        World::with_map(planet_n, moon_n, seed, None)
    }
    /// The world of a new game: the planet and Luna baked (ADR 0043, 0070), from memory, the disk or baked now.
    pub fn baked(planet_n: i32, moon_n: i32, seed: i32) -> Self {
        World::baked_warp(planet_n, moon_n, seed, 0.0, GENERATION)
    }
    /// `baked`, the planet of generation `gen` (`with_grid`), every body's block grid warped by `warp` or by the
    /// generation's (`grid_warp`), the more of the two.
    pub fn baked_warp(planet_n: i32, moon_n: i32, seed: i32, warp: f64, gen: u8) -> Self {
        World::baked_lazy(planet_n, moon_n, seed, warp, gen, false)
    }
    /// `baked_warp`, with `lazy` as `with_grid_lazy`'s: every body's map is read (or baked) side by side first, and held
    /// while the world takes them from memory.
    pub fn baked_lazy(planet_n: i32, moon_n: i32, seed: i32, warp: f64, gen: u8, lazy: bool) -> Self {
        let rows = crate::bodies::of(gen);
        let t = std::time::Instant::now();
        let todo = crate::bodies::sizes(rows, planet_n, moon_n).into_iter().zip(rows).enumerate().filter(|(i, _)| !(lazy && unmade_row(rows, *i))).filter_map(|(_, (n, r))| Some((r.bake.clone()?, seed, n))).collect();
        let maps = crate::bodies::get_all(todo, gen);
        if std::env::var_os("WORLD_LAPS").is_some() {
            eprintln!("[world] the maps read side by side: {:.2} s", t.elapsed().as_secs_f64());
        }
        // (the home's is the first; its moon's after those of the rows before it)
        let luna = crate::bodies::moon(rows).map(|m| maps[rows[..m].iter().filter(|r| r.bake.is_some()).count()].clone());
        World::with_grid_lazy(planet_n, moon_n, seed, Some(maps[0].clone()), luna, warp, gen, lazy)
    }
    /// The planet on `map` when one is given (its seed and size must match), else on the noise land; Luna on its hills.
    pub fn with_map(planet_n: i32, moon_n: i32, seed: i32, map: Option<Arc<Map>>) -> Self {
        World::with_maps(planet_n, moon_n, seed, map, None)
    }
    /// `with_map`, and Luna on `luna` when one is given (`bake::luna`).
    pub fn with_maps(planet_n: i32, moon_n: i32, seed: i32, map: Option<Arc<Map>>, luna: Option<Arc<Map>>) -> Self {
        World::with_maps_warp(planet_n, moon_n, seed, map, luna, 0.0)
    }
    /// `with_maps` with every body's block grid warped by `warp` (ADR 0131), of the newest generation.
    pub fn with_maps_warp(planet_n: i32, moon_n: i32, seed: i32, map: Option<Arc<Map>>, luna: Option<Arc<Map>>, warp: f64) -> Self {
        World::with_grid(planet_n, moon_n, seed, map, luna, warp, GENERATION)
    }
    /// `with_maps_warp`, the planet of generation `gen` (`Body::gen`): from 1 its grid goes down through the
    /// mantle (ADR 0152; generation 0, a save from before, keeps its 192 m floor); every other body with blocks from
    /// `DEEP_BODIES`, before it its old floor. A body too small for a deep crust keeps its floor.
    /// The bodies are the rows of generation `gen` (`bodies::of`: Mars from 5); one after the home's moon is on
    /// its own bake when the home is on a map (a baked world), else on the seed's noise.
    pub fn with_grid(planet_n: i32, moon_n: i32, seed: i32, map: Option<Arc<Map>>, luna: Option<Arc<Map>>, warp: f64, gen: u8) -> Self {
        World::with_grid_lazy(planet_n, moon_n, seed, map, luna, warp, gen, false)
    }
    /// `with_grid`; with `lazy` every body `lazy_row` names stands on its map later (`Source::Later`: its map is
    /// got once for its hash and let go).
    #[allow(clippy::too_many_arguments)]
    pub fn with_grid_lazy(planet_n: i32, moon_n: i32, seed: i32, map: Option<Arc<Map>>, luna: Option<Arc<Map>>, warp: f64, gen: u8, lazy: bool) -> Self {
        let rows = crate::bodies::of(gen);
        let moon = crate::bodies::moon(rows);
        let t = std::time::Instant::now();
        let list = crate::bodies::sizes(rows, planet_n, moon_n)
            .into_iter()
            .enumerate()
            .map(|(i, n)| (n, if lazy && unmade_row(rows, i) { None } else if i == 0 { map.clone() } else if Some(i) == moon { luna.clone() } else { map.as_ref().and_then(|_| Some(rows[i].bake.as_ref()?.get_at(seed, n, gen))) }))
            .enumerate()
            .map(|(i, (n, m))| match m {
                None if lazy && map.is_some() && unmade_row(rows, i) => (n, Source::Later(UNMADE)),
                Some(m) if lazy && lazy_row(rows, i) => (n, Source::Later(m.hash)),
                m => (n, Source::Now(m)),
            })
            .collect();
        if std::env::var_os("WORLD_LAPS").is_some() {
            eprintln!("[world] the maps (from memory or the disk): {:.2} s", t.elapsed().as_secs_f64());
        }
        crate::bake::report("reading the maps", 0.02);
        World::of_sources(rows, list, seed, warp, gen)
    }
    /// The world of `rows` (`data/bodies.toml`'s, or a test's), each body of the columns and map given in row
    /// order (0163-n-bodies). A body's grid lies at its nominal centre: the home's at the origin, the k-th
    /// other's k times MOON_AT out, so a position names its frame by where it is (ADR 0022).
    pub fn of(rows: &[Row], list: Vec<(i32, Option<Arc<Map>>)>, seed: i32, warp: f64, gen: u8) -> Self {
        World::of_sources(rows, list.into_iter().map(|(n, m)| (n, Source::Now(m))).collect(), seed, warp, gen)
    }
    /// `of`, a body given as `Source::Later` a stub until its ground is loaded (step 6b: `loader`, `put`).
    pub fn of_sources(rows: &[Row], list: Vec<(i32, Source)>, seed: i32, warp: f64, gen: u8) -> Self {
        assert_eq!(rows.len(), list.len(), "a size and a map for every body");
        assert!(rows.len() <= crate::bodies::MAX, "{} bodies; a world holds at most {}", rows.len(), crate::bodies::MAX);
        assert!((0.0..=1.0).contains(&warp), "warp= is 0 to 1");
        // the grid follows from the generation (CONFORMAL); `warp` only warps a world of an earlier one (a test's)
        let warp = warp.max(grid_warp(gen));
        let moon = crate::bodies::moon(rows).expect("the home has a moon (bodies::parse)");
        // the sun is the home's `sun` radii away and as big as its first moon lets a total eclipse be perfect
        // (ADR 0041); under real gravity (ADR 0180) it has its row's density, and every period is Kepler's from the
        // masses and distances with the one G, a whole fraction of the sky's repeat (`sky::period_in`)
        let r0 = Body::radius_of(list[0].0);
        let (k, min) = rows[moon].orbit.expect("a moon has an orbit (bodies::parse)");
        let mut sky = Sky::new(r0, Body::radius_of(list[moon].0), (r0 * k).max(min) / r0, rows[0].sun.expect("the home has the sun's distance"));
        let real = gen >= REAL;
        let big_g = crate::interior::constant(rows[0].makeup_at(gen), r0);
        let home_mass = Interior::new(rows[0].makeup_at(gen), r0, 0.0, None).mass;
        sky.sun_mass = if real {
            rows[0].sun_density.unwrap_or(crate::bodies::SUN_DENSITY) * 4.0 / 3.0 * std::f64::consts::PI * sky.sun_radius.powi_same(3)
        } else {
            // what Kepler's law needs for the hand-set year
            (std::f64::consts::TAU / sky.year).powi_same(2) * sky.sun_dist.powi_same(3) / big_g - home_mass
        };
        let mut bodies: Vec<Arc<Body>> = Vec::with_capacity(rows.len());
        let mut lazy = vec![None; rows.len()];
        let laps = std::env::var_os("WORLD_LAPS").is_some();
        // the load's bar: the bodies are most of it, and each body's own parts move it within its window (the caves
        // are most of a body's work, so they report from `caves::make`)
        let count = list.len().max(1);
        let step = 0.75 / count as f32;
        crate::bake::window(0.05, 0.8);
        for (i, (n, map)) in list.into_iter().enumerate() {
            crate::bake::window(0.05 + step * i as f32, 0.05 + step * (i + 1) as f32);
            crate::bake::part("building the world", 0.0);
            let t = std::time::Instant::now();
            let (b, l) = make_body(rows, i, n, map, grid_at(&rows[i], i), &bodies, &sky, seed, warp, gen);
            if laps {
                eprintln!("[world] {} ({} columns): {:.2} s", rows[i].name, n, t.elapsed().as_secs_f64());
            }
            bodies.push(b);
            lazy[i] = l;
        }
        // (a body that keeps one side to its moon turns once in that moon's month, `Row::faces`)
        for (i, row) in rows.iter().enumerate() {
            if let Some(m) = row.faces {
                let month = bodies[m].period;
                // (its loader builds on the stub, `Lazy`, the same Arc: let go of while the day goes in)
                let later = lazy[i].take().map(|l| (l.hash, l.seed, l.loaded));
                Arc::get_mut(&mut bodies[i]).expect("one owner").day = month;
                lazy[i] = later.map(|(hash, seed, loaded)| Lazy { hash, seed, loaded, stub: bodies[i].clone() });
            }
        }
        let sky = if real {
            sky.real(bodies[0].period, bodies[moon].period)
        } else {
            sky
        };
        let sky = if gen == CITY { sky.held() } else { sky };
        debug_assert_eq!(sky.moon_orbit.to_bits(), bodies[moon].orbit.to_bits());
        World::bare(Arc::new(bodies), rows.to_vec(), sky, moon, lazy).with_city_lights()
    }
    /// A world of these bodies with nothing done in it, at time 0.
    fn bare(bodies: Arc<Vec<Arc<Body>>>, rows: Vec<Row>, sky: Sky, moon: usize, lazy: Vec<Option<Lazy>>) -> World {
        World {
            id: next_id(),
            bodies,
            rows,
            sky,
            moon,
            time: 0.0,
            edits: FxMap::default(),
            edit_count: 0,
            edit_log: Default::default(),
            touched: Default::default(),
            lights: Default::default(),
            models: FxMap::default(),
            cuts: Default::default(),
            lines: Default::default(),
            frames: Default::default(),
            fires: Default::default(),
            gases: Vec::new(),
            warm_air: Default::default(),
            rooms: Default::default(),
            dev_hot: Default::default(),
            told_heat: Default::default(),
            told_pipes: Default::default(),
            told_dials: Default::default(),
            told_boilers: Default::default(),
            told_cable: None,
            told_gauge: None,
            told_needs: None,
            told_inside: None,
            meter: false,
            turning: Default::default(),
            belts: Default::default(),
            water: Liquids::default(),
            snow: Default::default(),
            ore_left: None,
            weigh: None,
            far: None,
            lazy,
            rigid: Default::default(),
            bumps: Vec::new(),
            bumps_me: 0,
            quiet: Default::default(),
            fall_jobs: Vec::new(),
        }
    }
    /// A new world on this one's bodies, shared, as `of_sources` made it: no edits, lights, models, water or ledger, at
    /// time 0. What another player in this process starts from (run=sim's bots).
    pub fn fresh(&self) -> World {
        World::bare(self.bodies.clone(), self.rows.clone(), self.sky, self.moon, self.lazy.clone()).with_city_lights()
    }
    /// A world to read the ground round `at` from on another thread (a big crater's dig, ADR 0338): this one's
    /// bodies, shared, its clock, and its edits in the chunks within `reach` m of `at`; nothing else.
    pub fn view_near(&self, at: Block, reach: f64) -> World {
        let p = self.block_centre(at);
        let mut w = self.fresh();
        w.time = self.time;
        let near = |k: &Key| {
            let mid = Block { body: k.body, face: k.face, pos: k.pos * CS + IVec3::splat(CS / 2) };
            k.body == at.body && (self.block_centre(mid) - p).length() < reach + 2.0 * CS as f64
        };
        w.edits = self.edits.iter().filter(|(k, _)| near(k)).map(|(k, v)| (*k, v.clone())).collect();
        w.edit_count = w.edits.values().map(|c| c.len()).sum();
        w
    }
    /// A scar on body `i`'s land (ADR 0351, `Body::add_scar`), its generated water asked again.
    pub fn add_scar(&mut self, i: usize, s: Scar) {
        self.bodies[i].add_scar(s);
        self.water.forget_generated(i as u16);
    }
    /// The stored water of body `i` follows its land, changed without an edit within `reach` m of unit direction `up` (a scar, a
    /// sheet of melt): a server's (a client is sent it).
    pub fn follow_land(&mut self, i: usize, up: DVec3, reach: f64) {
        // the widest crown past it: a tree at its edge moves with it
        const CROWN_M: f64 = 16.0;
        let World { bodies, edits, water, time, .. } = self;
        let b = &bodies[i];
        let near = ((reach + CROWN_M) / b.radius).min(std::f64::consts::PI).cos_same();
        let mut cols = water.stored_on(i as u16, |c| b.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5).dot(up) >= near);
        cols.sort_unstable();
        water.reshaped(&Solid::at(bodies, edits, *time), &cols);
    }
    /// Ground of body `i` melted, or cooled a stage (`Body::set_melt`), its generated water asked again.
    pub fn set_melt(&mut self, i: usize, m: Melt) {
        self.bodies[i].set_melt(m);
        self.water.forget_generated(i as u16);
    }
    /// Body `i` to change, in a test or as it is made: shared with no one yet.
    pub fn body_mut(&mut self, i: usize) -> &mut Body {
        self.id = next_id();
        Arc::get_mut(&mut Arc::get_mut(&mut self.bodies).expect("the bodies are not shared yet")[i]).expect("the body is not shared yet")
    }
    /// The body named `w` (any case; a row's name or word): `/goto`'s.
    pub fn find(&self, w: &str) -> Option<usize> {
        self.rows.iter().position(|r| r.named(w))
    }
    /// The one G of real gravity (ADR 0180), m3/(kg s2), as `make_body` reckons it.
    pub fn big_g(&self) -> f64 {
        crate::interior::constant(self.rows[0].makeup_at(self.bodies[0].gen), self.bodies[0].radius)
    }
    /// Body i's mass, kg.
    pub fn mass(&self, i: usize) -> f64 {
        self.bodies[i].interior.mass * self.bodies[i].mass_left()
    }
    /// Whether body `i`'s ground is in: every body but one loaded on approach that is not (step 6b).
    pub fn loaded(&self, i: usize) -> bool {
        self.lazy.get(i).and_then(Option::as_ref).is_none_or(|l| l.loaded)
    }
    /// The hash of the map body `i` stands on, None for the noise; one not loaded yet says the hash it will be on.
    pub fn map_hash(&self, i: usize) -> Option<u64> {
        match self.lazy.get(i).and_then(Option::as_ref) {
            Some(l) => Some(l.hash),
            None => self.bodies[i].map().map(|m| m.hash),
        }
    }
    /// What builds body `i`'s ground off the frame thread and the tick (step 6b), None when it is in or never
    /// lazy: its map of the hash (from memory, the disk, or baked again) and everything made from it, `World::of`'s
    /// own steps on the same stub, so it comes out bit for bit as at the start. The closure answers Err when this
    /// build bakes another map than the hash's; the body then stays a stub.
    pub fn loader(&self, i: usize) -> Option<impl FnOnce() -> Result<Body, String> + Send + 'static> {
        let l = self.lazy.get(i).and_then(Option::as_ref).filter(|l| !l.loaded)?;
        let (name, version, seed) = (self.rows[i].name.clone(), self.rows[i].bake.as_ref().expect("a lazy body has a bake").version(), l.seed);
        let map = self.later_map(i)?;
        let (build, ledger) = (self.builder(i)?, self.ore_left.is_some());
        Some(move || {
            let map = map().ok_or_else(|| format!("this world was played on another map of {name} of seed {seed} (map version {version}): it stays out of reach"))?;
            // (the walk's ceiling made here, off the frame thread: a few tens of ms on the 4 km planet)
            let b = build(map);
            b.ceiling();
            // (where `/goto europa` lands)
            b.broken_ice();
            if ledger {
                b.ore_blocks();
            }
            Ok(b)
        })
    }
    /// What gets the map of body `i`, not loaded yet, from memory or the disk, else bakes it: the one of its hash (None when this build
    /// bakes another), or for one nobody has made yet (`UNMADE`) the one its world's generation bakes.
    pub fn later_map(&self, i: usize) -> Option<impl FnOnce() -> Option<Arc<Map>> + Send + 'static> {
        let l = self.lazy.get(i).and_then(Option::as_ref).filter(|l| !l.loaded)?;
        let (bake, seed, hash) = (self.rows[i].bake.clone()?, l.seed, l.hash);
        let (n, gen) = (self.bodies[i].n, self.bodies[i].gen);
        Some(move || if hash == UNMADE { Some(bake.get_at(seed, n, gen)) } else { bake.for_hash(seed, n, hash) })
    }
    /// `loader`'s second half: body `i` built on `map`.
    pub fn builder(&self, i: usize) -> Option<impl FnOnce(Arc<Map>) -> Body + Send + 'static> {
        let l = self.lazy.get(i).and_then(Option::as_ref).filter(|l| !l.loaded)?;
        let (row, seed, stub) = (self.rows[i].clone(), l.seed + i as i32, l.stub.stub(l.seed + i as i32));
        Some(move |map| stub.on(&row, Some(map), seed))
    }
    /// Body `i`'s ground, built by its `loader`, goes in (or one another world of this process has, shared).
    pub fn put(&mut self, i: usize, body: impl Into<Arc<Body>>) {
        let body = body.into();
        let l = self.lazy[i].as_mut().expect("a lazy body");
        let hash = body.map().expect("a body on its map").hash;
        assert!(l.hash == UNMADE || l.hash == hash, "the body of its hash");
        l.hash = hash;
        l.loaded = true;
        // (the scars made while it was a stub, ADR 0351)
        for s in self.bodies[i].scars() {
            body.add_scar(s);
        }
        for m in self.bodies[i].melts() {
            body.set_melt(m);
        }
        body.set_tide(self.bodies[i].tide());
        body.set_gone(self.bodies[i].gone());
        let at = self.ore_base(i);
        self.id = next_id();
        Arc::make_mut(&mut self.bodies)[i] = body;
        self.water.forget_generated(i as u16);
        // the ledger (the server's) takes the body's ore bodies in as opened, less its cells edited before (a
        // save's): as `open_ledger` and `tally` would have had them with the body in from the start
        if self.ore_left.is_some() {
            let mut add: Vec<i64> = self.bodies[i].ore_blocks().to_vec();
            for (key, cells) in self.edits.iter().filter(|(k, _)| k.body as usize == i) {
                for (pos, &m) in cells {
                    if let Some(k) = self.ore_cell(Block { body: key.body, face: key.face, pos: *pos }) {
                        add[k as usize] -= (m != self.bodies[i].ore_block(k)) as i64;
                    }
                }
            }
            self.ore_left.as_mut().unwrap().splice(at..at, add);
        }
    }
    /// Body `i`'s ground goes out again (the client, when it has left it far behind): back to its stub, its map
    /// and tables freed once no job holds them.
    pub fn unload(&mut self, i: usize) {
        assert!(self.ore_left.is_none(), "a world with a ledger keeps what it loaded");
        let Some(l) = self.lazy[i].as_mut().filter(|l| l.loaded) else { return };
        l.loaded = false;
        // (the scars made while it was loaded go onto its stub, shared with `lazy`: ADR 0351)
        let (scars, stub) = (self.bodies[i].scars(), l.stub.clone());
        for m in self.bodies[i].melts() {
            stub.set_melt(m);
        }
        for s in scars.into_iter().skip(stub.scars().len()) {
            stub.add_scar(s);
        }
        stub.set_tide(self.bodies[i].tide());
        stub.set_gone(self.bodies[i].gone());
        self.id = next_id();
        Arc::make_mut(&mut self.bodies)[i] = stub;
        self.water.forget_generated(i as u16);
    }
    /// Opens the ore ledger: every ore body of every body, as generated (`ore::count`), before any edit.
    pub fn open_ledger(&mut self) {
        assert!(self.edits.is_empty(), "the ledger opens on the generated ground");
        self.ore_left = Some(self.bodies.iter().flat_map(|b| crate::ore::count(b).into_iter().map(|h| h.blocks as i64)).collect());
    }
    /// Where world body `body`'s ore bodies start in the ledger (`ore_left`, `ore_recount`): the bodies'
    /// before it.
    pub fn ore_base(&self, body: usize) -> usize {
        self.bodies[..body.min(self.bodies.len())].iter().map(|b| b.ores.len()).sum()
    }
    /// The ore body of its own body whose generated ore block b is (an index into that body's `ores`).
    pub fn ore_cell(&self, b: Block) -> Option<u32> {
        let body = &self.bodies[b.body as usize];
        // (no body over the column, no ore, without its height: a scarred column's is 58 us, its tile's heights gone;
        // bugs/2026-12-05_23-04-35: a scar's 15,000 iron edits a tick asked it, 0.9 s)
        if !body.tile_ores(b.face, b.pos.x.div_euclid(CS), b.pos.y.div_euclid(CS)).iter().any(|&k| body.ores[k as usize].across(b.pos.x, b.pos.y).is_some()) {
            return None;
        }
        body.ore_at(b.face, b.pos.x, b.pos.y, b.pos.z, body.col_height(b.face, b.pos.x, b.pos.y))
    }
    /// Block b becomes `new`: its body's ore goes down when its own ore leaves the cell, up when it comes back.
    pub(super) fn tally(&mut self, b: Block, new: u16) {
        if self.ore_left.is_none() {
            return;
        }
        let Some(k) = self.ore_cell(b) else { return };
        let ore = self.bodies[b.body as usize].ore_block(k);
        let was = self.edit(b).unwrap_or(ore) == ore;
        let at = self.ore_base(b.body as usize) + k as usize;
        self.ore_left.as_mut().unwrap()[at] += (new == ore) as i64 - was as i64;
    }
    /// The ledger again from the edits alone, for the soak: each body's opening blocks less its cells whose
    /// edit is not its ore. Equal to `ore_left` when no block was lost or made.
    pub fn ore_recount(&self, open: &[i64]) -> Vec<i64> {
        let mut left = open.to_vec();
        for (key, cells) in &self.edits {
            for (pos, &m) in cells {
                let b = Block { body: key.body, face: key.face, pos: *pos };
                if let Some(k) = self.ore_cell(b) {
                    left[self.ore_base(b.body as usize) + k as usize] -= (m != self.bodies[b.body as usize].ore_block(k)) as i64;
                }
            }
        }
        left
    }
    /// The seed its home's map was baked from, everyone's the same; 1 for a world on plain noise.
    pub fn seed(&self) -> u64 {
        self.bodies[0].baked_seed().unwrap_or(1)
    }
    /// The frame a position (shared coordinates) is in: a body's, near its grid, or the inertial one.
    pub fn frame_at(&self, p: DVec3) -> usize {
        // past the sphere of influence, so a position keeps its frame until `reframe` moves it
        (0..self.bodies.len()).find(|&i| (p - self.bodies[i].centre).length() < 1.5 * self.soi(i)).unwrap_or(INERTIAL)
    }
    /// A body's sphere of influence: within it, a position belongs to the body's frame.
    pub fn soi(&self, i: usize) -> f64 {
        let b = &self.bodies[i];
        // a moon of the home a quarter of its orbit; a moon of another body by Laplace's rule against its parent, at
        // most that (the giant's icy moon's 16 km, inside the giant's); one that circles the sun the home's, or by
        // Laplace's rule from its mass and orbit against the home's where that is larger (the giant's 7.5 Mm;
        // Mars's would be 0.65 of the home's)
        if b.parent == 0 {
            return b.orbit * 0.25;
        }
        if b.parent != INERTIAL {
            let own = b.orbit * (b.interior.mass / self.bodies[b.parent].interior.mass).powf_same(0.4);
            // (the small moons' own spheres end at their ground or under it: from `PLANETS` one holds the room a ship
            // flies, waits and lands in round it)
            let room = if b.gen >= PLANETS { 4.0 * b.radius + SHIP_ROOM } else { 0.0 };
            return own.max(room).min(b.orbit * 0.25);
        }
        let home = self.sky.moon_orbit * 0.6;
        if i == 0 {
            return home;
        }
        let h = &self.bodies[0];
        home.max(home * b.orbit / h.orbit * (b.interior.mass / h.interior.mass).powf_same(0.4))
    }
    /// Frame `f`'s pose at time t: its coordinates to the inertial frame. A body is on its analytic orbit, posed on its
    /// parent's pose down the rows (0163-n-bodies): the home by the sky, a moon on its circle around its parent, one that
    /// circles the sun not home on its ring (`Sky::round_sun`).
    pub fn pose(&self, f: usize, t: f64) -> Pose {
        if t.to_bits() != self.time.to_bits() || f >= self.bodies.len() {
            return self.pose_worked(f, t);
        }
        // (now's of every body are kept from the first asked for on, a thread's own: a pull asks them all, and everything that moves
        // asks a pull every tick)
        type Kept = (u64, u64, Vec<Pose>);
        thread_local!(static NOW: std::cell::RefCell<Kept> = const { std::cell::RefCell::new((0, 0, Vec::new())) });
        NOW.with_borrow_mut(|(id, at, poses)| {
            if (*id, *at) != (self.id, t.to_bits()) {
                poses.clear();
                poses.extend((0..self.bodies.len()).map(|i| self.pose_worked(i, t)));
                (*id, *at) = (self.id, t.to_bits());
            }
            poses[f]
        })
    }
    fn pose_worked(&self, f: usize, t: f64) -> Pose {
        let Some(b) = self.bodies.get(f) else { return Pose { centre: DVec3::ZERO, rot: DQuat::IDENTITY } };
        match (f, b.parent) {
            (0, _) => self.sky.planet(t),
            (_, INERTIAL) => self.sky.round_sun(b.orbit, b.period, b.day, b.lean, t),
            (_, p) => {
                let at = self.sky.circle(self.pose_worked(p, t).centre, b.orbit, b.period, b.lean, t);
                // (a moon with a day of its own)
                if b.day == 0.0 { at } else { crate::sky::Pose { rot: self.sky.free(b.day, b.tumble, t), ..at } }
            }
        }
    }
    /// The local sun time on body `f` at body-frame direction `up` at time t, hours 0 to 24: 12 when Sol stands due
    /// south or north. Every body spins about its own +z (`Sky::planet`, `round_sun`, `circle`).
    pub fn local_hour(&self, f: usize, t: f64, up: DVec3) -> f64 {
        let p = self.pose(f, t);
        let s = p.rot.inverse() * (self.sky.sun(t) - p.centre);
        let ha = (s.x * up.y - s.y * up.x).atan2_same(s.x * up.x + s.y * up.y);
        (12.0 + ha / std::f64::consts::TAU * 24.0).rem_euclid(24.0)
    }
    /// The first time from t on when `local_hour` there shows `hour` (to a few seconds): a body's sun day is its own
    /// length, so the clock's rate is found where it runs. A body spinning slower than it circles has its clock run
    /// back; None where the hour does not move (a pole).
    pub fn next_local_hour(&self, f: usize, t: f64, up: DVec3, hour: f64) -> Option<f64> {
        // hours a second, over a minute (the sun day is far longer than that on every body)
        let rate = ((self.local_hour(f, t + 60.0, up) - self.local_hour(f, t, up) + 12.0).rem_euclid(24.0) - 12.0) / 60.0;
        if rate.abs() < 1e-9 {
            return None;
        }
        let mut at = t + ((hour - self.local_hour(f, t, up)) * rate.signum()).rem_euclid(24.0) / rate.abs();
        for _ in 0..4 {
            at += ((hour - self.local_hour(f, at, up) + 12.0).rem_euclid(24.0) - 12.0) / rate;
        }
        Some(at.max(t))
    }
    /// Where frame `f`'s pose is anchored in the shared coordinates: its body's grid centre.
    pub fn nominal(&self, f: usize) -> DVec3 {
        if f == INERTIAL {
            INERTIAL_AT
        } else {
            self.bodies[f].centre
        }
    }
    /// A position (shared coordinates) in the inertial frame, now.
    pub fn to_inertial(&self, p: DVec3) -> DVec3 {
        let f = self.frame_at(p);
        self.pose(f, self.time).to_inertial(self.nominal(f), p)
    }
    /// How high point p (shared coordinates) is over the nearest body with air (data/bodies.toml), metres over
    /// its radius, now; f64::MAX with no such body. The air ends `AIR_TOP_M` up.
    pub fn over_air(&self, p: DVec3) -> f64 {
        let x = self.to_inertial(p);
        (0..self.bodies.len()).filter(|&i| self.bodies[i].air).map(|i| (x - self.pose(i, self.time).centre).length() - self.bodies[i].radius).fold(f64::MAX, f64::min)
    }
    /// An inertial position in frame `f`'s shared coordinates, now.
    pub fn from_inertial(&self, f: usize, x: DVec3) -> DVec3 {
        self.pose(f, self.time).from_inertial(self.nominal(f), x)
    }
    /// How frame `from`'s coordinates lie in frame `to`'s, now: x_to = rot * (x - nominal(from)) + off.
    pub fn place(&self, from: usize, to: usize) -> (DQuat, DVec3) {
        if from == to {
            return (DQuat::IDENTITY, self.nominal(from));
        }
        let (a, b) = (self.pose(from, self.time), self.pose(to, self.time));
        (b.rot.inverse() * a.rot, b.from_inertial(self.nominal(to), a.centre))
    }
    /// The inertial velocity of a point at rest at p in frame f.
    pub fn frame_vel(&self, f: usize, p: DVec3) -> DVec3 {
        let (n, h) = (self.nominal(f), 0.05);
        (self.pose(f, self.time + h).to_inertial(n, p) - self.pose(f, self.time - h).to_inertial(n, p)) / (2.0 * h)
    }
    /// The velocity of a camera over the ground it streams (ADR 0163), from its last place to this one: the shared
    /// coordinates turn with their body, so it is the step in them; nothing across a change of frame.
    pub fn ground_vel(&self, was: DVec3, pos: DVec3, dt: f64) -> DVec3 {
        if dt <= 0.0 || self.frame_at(was) != self.frame_at(pos) {
            return DVec3::ZERO;
        }
        (pos - was) / dt
    }
    /// Moves a position and velocity into the frame their real place belongs to (ADR 0022): out of a body's
    /// sphere of influence into the inertial frame, or into one. The velocity keeps the old frame's motion,
    /// so a jump off the moon carries its orbit. Returns the rotation from the old frame to the new one.
    pub fn reframe(&self, pos: &mut DVec3, vel: &mut DVec3) -> Option<DQuat> {
        let f = self.frame_at(*pos);
        let x = self.to_inertial(*pos);
        let t = self.time;
        let inside = |i: usize, k: f64| (x - self.pose(i, t).centre).length() < self.soi(i) * k;
        // the innermost sphere that holds it: a moon's comes after its parent's in the rows (a moon of the giant lies
        // in the giant's), and the frame it is in keeps it to its whole sphere, another takes it inside 0.97 of its
        let g = (0..self.bodies.len()).rev().find(|&i| inside(i, if i == f { 1.0 } else { 0.97 })).unwrap_or(INERTIAL);
        if g == f {
            return None;
        }
        let (pf, pg) = (self.pose(f, t), self.pose(g, t));
        let v = pf.rot * *vel + self.frame_vel(f, *pos);
        let np = self.from_inertial(g, x);
        *vel = pg.rot.inverse() * (v - self.frame_vel(g, np));
        *pos = np;
        Some(pg.rot.inverse() * pf.rot)
    }
    /// An inertial position in the shared coordinates of the frame it lies in (a body's sphere of influence,
    /// or the inertial frame), and that frame.
    pub fn locate(&self, x: DVec3) -> (DVec3, usize) {
        let t = self.time;
        // (the innermost: a moon's sphere is inside its parent's and after it in the rows)
        let f = (0..self.bodies.len()).rev().find(|&i| (x - self.pose(i, t).centre).length() < self.soi(i)).unwrap_or(INERTIAL);
        (self.from_inertial(f, x), f)
    }
    /// The height over the nearest body's sea-level sphere, where the bodies really are now.
    pub fn altitude(&self, p: DVec3) -> f64 {
        let x = self.to_inertial(p);
        (0..self.bodies.len())
            .map(|i| (x - self.pose(i, self.time).centre).length() - self.bodies[i].radius)
            .fold(f64::MAX, f64::min)
    }
    /// Gravity at a position (ADR 0024, 0037), m/s^2 in its frame's coordinates: every body pulls towards its
    /// centre where it is now, the square of the distance less with height, so down turns smoothly from one
    /// body to the other and fades out in deep space. At its radius a body pulls with `surface_g`; under it
    /// less, by the radius over its radius (ADR 0152), so nothing at its centre.
    /// Near a moon its own fall around the planet cancels the planet's pull, so only the tide is left (Terra
    /// pulls only G/3600 at Luna, 60 of its radii out, ADR 0041); that fades out by the edge of the moon's
    /// sphere of influence, so gravity stays the same across the hand-over between frames.
    pub fn gravity(&self, p: DVec3) -> DVec3 {
        let f = self.frame_at(p);
        // (the frame's own pose once, not once a body: this is asked for every body that moves, every tick)
        let (pf, nf) = (self.pose(f, self.time), self.nominal(f));
        // (on the stack for up to 16 bodies, the heap past them: an array of `bodies::MAX` would be 6 KB cleared on
        // every call, and a Vec for every call an allocation)
        let (mut few, mut many) = ([DVec3::ZERO; 16], Vec::new());
        let centre: &mut [DVec3] = if self.bodies.len() <= few.len() {
            &mut few[..self.bodies.len()]
        } else {
            many.resize(self.bodies.len(), DVec3::ZERO);
            &mut many
        };
        for (i, c) in centre.iter_mut().enumerate() {
            *c = if i == f { nf } else { pf.from_inertial(nf, self.pose(i, self.time).centre) };
        }
        let pull_at = |x: DVec3| -> DVec3 {
            (0..self.bodies.len())
                .map(|i| {
                    let d = centre[i] - x;
                    let r = d.length().max(1e-6);
                    let b = &self.bodies[i].interior;
                    d / r * self.surface_g(i) * b.pull(r / b.radius)
                })
                .sum()
        };
        let g = pull_at(p);
        if f == INERTIAL || self.bodies[f].parent == INERTIAL {
            return g;
        }
        let k = 1.0 - smooth01(((p - self.nominal(f)).length() / self.soi(f) - 0.5) / 0.47);
        g - pull_at(self.nominal(f)) * k
    }
    /// Body i's pull at its radius (ADR 0037; `Interior::surface_g`): `interior::G` on Terra whatever its size, else
    /// its mass over the square of its radius. Luna, of Terra's makeup and 3.7 times smaller, pulls 3.7 times less; a
    /// jump there is about 4.6 m. The sun's mass is `Sky::sun_mass`.
    pub fn sun_mass(&self) -> f64 {
        self.sky.sun_mass
    }
    pub fn surface_g(&self, i: usize) -> f64 {
        self.bodies[i].interior.surface_g * self.bodies[i].mass_left()
    }
    /// Body b's magnetic field now, over the home's at the start (0164-magnetic-field): its interior's, the
    /// liquid core and the spin from its row (Terra 1, Luna about 0.012). Every reader asks here, so this is the
    /// one place core mining will lower it, by the liquid metal taken over the liquid metal at the start.
    pub fn field(&self, b: usize) -> f64 {
        self.bodies[b].interior.field
    }
    /// Up at a position: away from the body whose frame it is in; in deep space, away from the nearest body.
    pub fn up_at(&self, p: DVec3) -> DVec3 {
        let f = self.frame_at(p);
        if f == INERTIAL {
            // away from the nearest body where it really is; the inertial frame is not turned
            let x = p - INERTIAL_AT;
            let c = (0..self.bodies.len())
                .map(|i| self.pose(i, self.time).centre)
                .min_by(|a, b| a.distance(x).total_cmp(&b.distance(x)))
                .unwrap_or(DVec3::ZERO);
            return (x - c).normalize_or(DVec3::Y);
        }
        (p - self.nominal(f)).normalize_or(DVec3::Y)
    }
    /// The body p is at and where it is from that body's centre, in its frame: the one whose frame p is in; between them the one whose ground is
    /// nearest where they really are now (`nearest` compares shared coordinates, which mean nothing out there).
    pub fn whereabouts(&self, p: DVec3) -> (usize, DVec3) {
        let f = self.frame_at(p);
        if f != INERTIAL {
            return (f, p - self.bodies[f].centre);
        }
        let x = self.to_inertial(p);
        let far = |i: usize| (x - self.pose(i, self.time).centre).length() - self.bodies[i].radius;
        let i = (0..self.bodies.len()).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap_or(0);
        (i, self.from_inertial(i, x) - self.bodies[i].centre)
    }
    /// The body p is at, or really nearest to between them (`whereabouts`).
    pub fn near(&self, p: DVec3) -> usize {
        self.whereabouts(p).0
    }
    /// The geyser that blows at `p` now, the hardest there, and `p` from its body's centre; none: no gas there.
    pub fn jet_at(&self, p: DVec3) -> Option<(&crate::geysers::Jet, DVec3)> {
        // (which body is asked only in a world that has geysers at all)
        if self.bodies.iter().all(|b| b.jets.is_empty()) {
            return None;
        }
        let b = &self.bodies[self.nearest(p)];
        let r = p - b.centre;
        let gas = |j: &crate::geysers::Jet| j.gas(r, self.time);
        b.jets.iter().map(|j| (gas(j), j)).filter(|j| j.0 > 0.0).max_by(|a, b| a.0.total_cmp(&b.0)).map(|j| (j.1, r))
    }
    /// The geyser whose mouth is within `r` m under `p`, and `p` from its body's centre: blowing or not.
    pub fn mouth_under(&self, p: DVec3, r: f64) -> Option<(&crate::geysers::Jet, DVec3)> {
        if self.bodies.iter().all(|b| b.jets.is_empty()) {
            return None;
        }
        let b = &self.bodies[self.nearest(p)];
        let d = p - b.centre;
        b.jets.iter().find(|j| (d - j.mouth * d.dot(j.mouth)).length() < r && (-2.0..40.0).contains(&(d.dot(j.mouth) - j.foot))).map(|j| (j, d))
    }
    /// The body whose grid p lies nearest to in the shared coordinates: for cells. Where something is, between two bodies too, is `near`.
    pub fn nearest(&self, p: DVec3) -> usize {
        let mut best = 0;
        let mut bd = f64::MAX;
        for (i, b) in self.bodies.iter().enumerate() {
            let d = (p - b.centre).length() - b.radius;
            if d < bd {
                bd = d;
                best = i;
            }
        }
        best
    }
}

/// Where the grid of body `i` of `rows` lies (ADR 0022): a gas body's `GAS_AT` apart, the others' `MOON_AT`; those of `PLANETS` on
/// in a row of their own, since thirty of them in the first would reach the giants' spheres.
fn grid_at(row: &Row, i: usize) -> DVec3 {
    match row.gas() {
        true => GAS_AT * i as f64,
        false if row.since >= PLANETS => ROW2_AT + MOON_AT * i as f64,
        false => MOON_AT * i as f64,
    }
}

/// Body `i` of `rows` (`World::of_sources`): of `n` columns on `map`, its grid at
/// `at`, its orbit, month and spin reckoned against `bodies`, those before it; with its `Lazy` when it comes later.
#[allow(clippy::too_many_arguments)]
fn make_body(rows: &[Row], i: usize, n: i32, map: Source, at: DVec3, bodies: &[Arc<Body>], sky: &Sky, seed: i32, warp: f64, gen: u8) -> (Arc<Body>, Option<Lazy>) {
    let make = || make_body_now(rows, i, n, map, at, bodies, sky, seed, warp, gen);
    if gen < SAME_MATHS { crate::bake::old(make) } else { make() }
}

#[allow(clippy::too_many_arguments)]
fn make_body_now(rows: &[Row], i: usize, n: i32, map: Source, at: DVec3, bodies: &[Arc<Body>], sky: &Sky, seed: i32, warp: f64, gen: u8) -> (Arc<Body>, Option<Lazy>) {
    let row = &rows[i];
    let moon = crate::bodies::moon(rows).expect("the home has a moon (bodies::parse)");
    let real = gen >= REAL;
    // every body's interior from its row, its pull scaled by the first's (0162-planet-interior)
    let first = bodies.first().map(|b| &b.interior);
    let r0 = bodies.first().map_or(Body::radius_of(n), |b| b.radius);
    let big_g = crate::interior::constant(rows[0].makeup_at(gen), r0);
    let kepler = |a: f64, mass: f64| crate::sky::period_in(std::f64::consts::TAU * (a.powi_same(3) / (big_g * mass)).sqrt(), crate::sky::REPEAT);
    let repeat = if real { crate::sky::REPEAT } else { crate::sky::PERIOD };
    let mut b = Body::new(at, n, seed + i as i32);
    (b.name, b.air, b.ground, b.warp, b.gas, b.icy) = (row.name.clone(), row.air, row.ground, warp, row.gas(), row.makeup.kind == crate::bodies::Kind::Icy);
    b.parent = row.parent.unwrap_or(INERTIAL);
    b.lean = crate::bodies::lean(rows, i, gen);
    let own = Interior::new(row.makeup_at(gen), b.radius, 0.0, first).mass;
    // a moon `orbit` radii of its parent out (Luna 60, the Moon's), never nearer than orbit_min, once
    // a month by Kepler's law against the home's first moon's, by the root of the home's mean density over
    // its parent's (1 for the home's moons, to the bit; the giant's moon 2.1 times slower; `sky::period`);
    // one that circles the sun once a year by Kepler's law against the home's distance
    let month = match (row.parent, row.orbit) {
        (Some(p), Some((k, min))) => {
            // (orbits in parent radii; the home's moon's from its row, which may come later)
            let q = |r: f64, (k, min): (f64, f64)| (r * k).max(min) / r;
            let r = bodies[p].radius;
            let mine = q(r, (k, min));
            b.orbit = r * mine;
            let luna = q(bodies[0].radius, rows[moon].orbit.expect("a moon has an orbit (bodies::parse)"));
            let dens = |b: &Body| b.interior.mass / b.radius.powi_same(3);
            b.period = if real {
                // (real gravity: sidereal, the two masses about each other)
                kepler(b.orbit, bodies[p].interior.mass + own)
            } else {
                crate::sky::period(if i == moon { crate::sky::MONTH } else { crate::sky::MONTH * (mine / luna).powf_same(1.5) * (dens(&bodies[0]) / dens(&bodies[p])).sqrt() })
            };
            Some(b.period)
        }
        _ => {
            b.orbit = b.radius * row.sun.expect("a body that circles the sun has its distance (bodies::parse)");
            b.period = if real {
                // (one that turns in step with its year: an even count of years, so its half turns repeat with the sky)
                let a = b.orbit;
                let year = std::f64::consts::TAU * (a.powi_same(3) / (big_g * (sky.sun_mass + own))).sqrt();
                if row.turns.is_some() { crate::sky::period_in(year, crate::sky::REPEAT / 2.0) } else { kepler(a, sky.sun_mass + own) }
            } else if i == 0 {
                crate::sky::YEAR
            } else {
                crate::sky::period(crate::sky::YEAR * (b.orbit / bodies[0].orbit).powf_same(1.5))
            };
            None
        }
    };
    // (one that circles the sun and is not home turns only with a `day`: its pose does not, 0163's ring)
    let spin = if row.parent.is_none() && !row.home { row.turns.map_or(row.day.map_or(0.0, |d| 1.0 / (d * crate::sky::DAY)), |k| k / b.period) } else { crate::interior::spin(month, if real { f64::INFINITY } else { crate::sky::YEAR }, if i == 0 { b.period } else { bodies[0].period }) };
    // its pose turns too (F9 "mars does not rotate"); shortcut: the giant's bands take their own angle in the
    // client (frame.rs `far_lights`), so its pose stays still until that angle is read from here
    if row.parent.is_none() && !row.home && !row.gas() {
        b.day = row.turns.map_or(row.day.map_or(0.0, |d| crate::sky::period_in(d.abs() * crate::sky::DAY, repeat) * d.signum()), |k| b.period / k);
    }
    if let Some(d) = row.own_day(gen) {
        let whole = |d: f64| crate::sky::period_in(d.abs() * crate::sky::DAY, repeat) * d.signum();
        b.day = whole(d);
        b.tumble = row.later.and_then(|l| l.tumble).map(|[a, d]| [a.to_radians(), whole(d)]);
    }
    b.year = if i == 0 { b.period } else { bodies[0].period };
    b.interior = Interior::new(row.makeup_at(gen), b.radius, spin, first);
    // Every body is of the world's generation (from 4 Luna's rock field asks it); the home's grid goes down through the
    // mantle from 1, every body's with blocks from DEEP_BODIES (one too small for the deep crust gets none).
    b.gen = gen;
    b.city = (row.home && gen == CITY).then_some(City { n });
    if row.home && gen >= 1 || gen >= DEEP_BODIES && !row.gas() {
        b = b.with_mantle();
    }
    match map {
        Source::Now(map) => (Arc::new(b.on(row, map, seed + i as i32)), None),
        Source::Later(hash) => {
            assert!(row.bake.is_some(), "body '{}' has no bake, so no map", row.name);
            let b = Arc::new(b);
            let l = Lazy { hash, seed, loaded: false, stub: b.clone() };
            (b, Some(l))
        }
    }
}

impl Body {
    /// The body on its row's ground: the map given (a plates bake's or an airless crust's), else its seed's noise
    /// (the continents where the row says so). `World::of`'s last step, and a lazy body's `loader`'s.
    pub(crate) fn on(self, row: &Row, map: Option<Arc<Map>>, seed: i32) -> Body {
        // (an older world's spawn, caves and ores as its own system's maths laid them)
        if self.gen < SAME_MATHS && map.is_some() && !crate::same::is_system() {
            let mut b = crate::bake::old(|| self.on(row, map, seed));
            // (heights asked on the way go: play works each out itself, so a server that walked the caves and a client that
            // read them agree)
            b.tiles = HeightCache::default();
            return b;
        }
        match (map, &row.bake, row.generator) {
            (Some(m), Some(_), _) if row.home && self.gen >= MONOLITH => {
                let b = self.with_map(m).with_monolith();
                if b.gen >= super::CAVE_LAKES { b.with_pools() } else { b }
            }
            (Some(m), Some(_), _) => self.with_map(m),
            (Some(_), None, _) => panic!("body '{}' has no bake, so no map", row.name),
            (None, _, Generator::Continents) => self.with_continents(seed),
            _ => self,
        }
    }
}

/// Whether row i's body is loaded on approach where its world is (step 6b): one past the home's first moon with a
/// bake (Mars). The home and its moon are always in (Luna is some 5 pixels across from home: always streamed); a
/// gas body has no ground to load.
pub fn lazy_row(rows: &[Row], i: usize) -> bool {
    crate::bodies::moon(rows).is_some_and(|m| i > m) && !rows[i].gas() && rows[i].bake.is_some()
}

/// The hash of a map nobody has made yet (`unmade_row`): in a save and the welcome too, until its body first comes in.
pub const UNMADE: u64 = 0;

/// Whether a new world leaves row i's map for when something first wants it (a ship on its way, a /goto, the map screen): thirty of the
/// bodies `PLANETS` brought took longer to bake than all else in a new world. Every peer bakes the same map of the seed
/// (`crate::same`), so a peer told `UNMADE` makes its own.
pub fn unmade_row(rows: &[Row], i: usize) -> bool {
    rows[i].since >= PLANETS && lazy_row(rows, i)
}

/// A number no other world of this process has had (`World::id`).
pub(super) fn next_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
