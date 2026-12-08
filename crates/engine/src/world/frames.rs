//! World: its bodies, the ore ledger, frames of reference and gravity.
use super::*;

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
        World::with_grid(planet_n, moon_n, seed, Some(crate::bake::get_at(seed, planet_n, gen)), Some(crate::bake::luna::get_at(seed, moon_n, gen)), warp, gen)
    }
    /// The planet on `map` when one is given (its seed and size must be these), else on the noise land; Luna
    /// on its hills.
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
            .map(|(i, n)| (n, if i == 0 { map.clone() } else if Some(i) == moon { luna.clone() } else { map.as_ref().and_then(|_| Some(rows[i].bake.as_ref()?.get_at(seed, n, gen))) }))
            .enumerate()
            .map(|(i, (n, m))| match m {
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
        let (home_mass, moon_mass) = (Interior::new(rows[0].makeup_at(gen), r0, 0.0, None).mass, Interior::new(rows[moon].makeup_at(gen), sky.moon_radius, 0.0, None).mass);
        sky.sun_mass = if real {
            rows[0].sun_density.unwrap_or(crate::bodies::SUN_DENSITY) * 4.0 / 3.0 * std::f64::consts::PI * sky.sun_radius.powi(3)
        } else {
            // what Kepler's law needs for the hand-set year
            (std::f64::consts::TAU / sky.year).powi(2) * sky.sun_dist.powi(3) / big_g - home_mass
        };
        // the home's tide from its moon's mass and the sun's, at their distances (`sky::tide_rise`), in every world
        // (ADR 0236 stage 2: the hand-set metre of the worlds before real gravity went); every other raiser's is
        // under a micrometre (gravity_tests)
        (sky.tide_moon, sky.tide_sun) = (crate::sky::tide_rise(moon_mass, home_mass, r0, sky.moon_orbit), crate::sky::tide_rise(sky.sun_mass, home_mass, r0, sky.sun_dist));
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
            let (b, l) = make_body(rows, i, n, map, if rows[i].gas() { GAS_AT } else { MOON_AT } * i as f64, &bodies, &sky, seed, warp, gen);
            if laps {
                eprintln!("[world] {} ({} columns): {:.2} s", rows[i].name, n, t.elapsed().as_secs_f64());
            }
            bodies.push(b);
            lazy[i] = l;
        }
        let sky = if real {
            sky.real(bodies[0].period, bodies[moon].period)
        } else {
            sky
        };
        debug_assert_eq!(sky.moon_orbit.to_bits(), bodies[moon].orbit.to_bits());
        World {
            bodies: Arc::new(bodies),
            rows: rows.to_vec(),
            fragments: Vec::new(),
            free: vec![None; rows.len()],
            seed,
            sky,
            moon,
            time: 0.0,
            edits: FxMap::default(),
            edit_count: 0,
            lights: FxMap::default(),
            lights_rev: 0,
            models: FxMap::default(),
            fires: Default::default(),
            gases: Vec::new(),
            warm_air: Default::default(),
            dev_hot: Default::default(),
            told_heat: Default::default(),
            turning: Default::default(),
            water: Liquids::default(),
            snow: Default::default(),
            ore_left: None,
            far: None,
            lazy,
            rigid: Default::default(),
            fall_jobs: Vec::new(),
        }
    }
    /// A new world on this one's bodies, shared, as `of_sources` made it: no edits, lights, models, water or
    /// ledger, at time 0. What another player in this process starts from without building the bodies again
    /// (run=sim's bots).
    pub fn fresh(&self) -> World {
        World {
            bodies: self.bodies.clone(),
            rows: self.rows.clone(),
            fragments: self.fragments.clone(),
            free: self.free.clone(),
            seed: self.seed,
            sky: self.sky,
            moon: self.moon,
            time: 0.0,
            edits: FxMap::default(),
            edit_count: 0,
            lights: FxMap::default(),
            lights_rev: 0,
            models: FxMap::default(),
            fires: Default::default(),
            gases: Vec::new(),
            warm_air: Default::default(),
            dev_hot: Default::default(),
            told_heat: Default::default(),
            turning: Default::default(),
            water: Liquids::default(),
            snow: Default::default(),
            ore_left: None,
            far: None,
            lazy: self.lazy.clone(),
            rigid: Default::default(),
            fall_jobs: Vec::new(),
        }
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
    /// Ground of body `i` melted, or cooled a stage (`Body::set_melt`), its generated water asked again.
    pub fn set_melt(&mut self, i: usize, m: Melt) {
        self.bodies[i].set_melt(m);
        self.water.forget_generated(i as u16);
    }
    /// A cell taken out of body `i` when it broke (step 4a of ADR 0340's 4b, `Body::remove`), its generated water
    /// asked again, as `add_scar`'s.
    pub fn remove_cell(&mut self, i: usize, cell: Cell) {
        self.bodies[i].remove(cell);
        self.water.forget_generated(i as u16);
    }
    /// Body `i` to change, in a test or as it is made: shared with no one yet.
    pub fn body_mut(&mut self, i: usize) -> &mut Body {
        Arc::get_mut(&mut Arc::get_mut(&mut self.bodies).expect("the bodies are not shared yet")[i]).expect("the body is not shared yet")
    }
    /// Adds fragment `f` as the last body (ADR 0357): its row `Row::fragment`, generated from the seed, a moon of the
    /// body it came from posed as any moon, its grid on -x (`MOON_AT` times its index the other way: the rows' grids
    /// run along +x, a gas body's ten times as far, so the two never meet). Every per-body list grows with it.
    /// Err when the world is full (`bodies::MAX`) or `f` is not a fragment of a rocky body here (`Fragment::check`).
    pub fn add_fragment(&mut self, f: crate::bodies::Fragment) -> Result<usize, String> {
        self.push_fragment(f, None)
    }
    /// `add_fragment`, a piece's body built already (`shatter` builds them on every core).
    pub(super) fn push_fragment(&mut self, f: crate::bodies::Fragment, built: Option<Body>) -> Result<usize, String> {
        f.check(&self.rows)?;
        let i = self.bodies.len();
        let b = match (&f.cut, built) {
            (Some(_), Some(b)) => {
                self.rows.push(Row::fragment(&self.rows, &f));
                Arc::new(b)
            }
            (Some(c), None) => {
                let b = Arc::new(self.cut_body(i, &f, c));
                self.rows.push(Row::fragment(&self.rows, &f));
                b
            }
            (None, _) => {
                self.rows.push(Row::fragment(&self.rows, &f));
                let n = crate::bodies::sizes(&self.rows, self.bodies[0].n, self.bodies[self.moon].n)[i];
                make_body(&self.rows, i, n, Source::Now(None), -MOON_AT * i as f64, &self.bodies, &self.sky, self.seed, self.bodies[0].warp, self.bodies[0].gen).0
            }
        };
        // one a player on it would stand outside of its own frame in is refused: its Hill sphere short of its parent's
        // ground (ADR 0358, `room_of`) holds its radius (`reframe` would hand them to its parent)
        // (a piece of a break starts where it was, in its parent: `soi_of` holds its own ground)
        let soi = self.room_of(&b, i);
        if f.cut.is_none() && b.radius > soi {
            self.rows.pop();
            return Err(format!("fragment '{}': {:.0} m across does not fit in its sphere of influence ({:.0} m): make it smaller or farther out", f.name, 2.0 * b.radius, soi));
        }
        Arc::make_mut(&mut self.bodies).push(b);
        self.lazy.push(None);
        if !self.gases.is_empty() {
            self.gases.push(None);
        }
        if let Some(left) = self.ore_left.as_mut() {
            left.extend(crate::ore::count(&self.bodies[i]).into_iter().map(|h| h.blocks as i64));
        }
        // (a piece of a break is given its motion by the break, `shatter`, or by the save or the server)
        let cut = f.cut.is_some();
        self.fragments.push(f);
        self.free.push(None);
        if !cut {
            self.start_free(i);
        }
        Ok(i)
    }
    /// Fragment `f`'s body as body i when it is a piece of a break (`Body::from_cell` of its parent): its grid on -x
    /// as any fragment's, its row's name and the parent's ground, its interior of its row's make-up at its own size
    /// (its mass is its free state's), a moon of the parent at the distance it was cut from.
    pub(super) fn cut_body(&self, i: usize, f: &crate::bodies::Fragment, c: &crate::bodies::Cut) -> Body {
        let parent = self.bodies[f.from as usize].clone();
        let mut b = Body::of_cell(parent.clone(), c.cell.clone(), c.t, c.far, c.scars as usize);
        let row = Row::fragment(&self.rows, f);
        (b.centre, b.name, b.air, b.ground, b.warp, b.gen) = (-MOON_AT * i as f64, row.name.clone(), false, parent.ground, parent.warp, parent.gen);
        b.parent = f.from as usize;
        b.orbit = c.t.inverse().translation.length().max(1.0);
        b.interior = Interior::new(row.makeup_at(b.gen), b.radius, 0.0, Some(&self.bodies[0].interior));
        b.period = std::f64::consts::TAU * (b.orbit.powi(3) / (self.big_g() * (parent.interior.mass + b.interior.mass))).sqrt();
        b.year = self.bodies[0].period;
        b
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
        let (row, seed, n, hash) = (self.rows[i].clone(), l.seed, self.bodies[i].n, l.hash);
        let build = self.builder(i)?;
        Some(move || {
            let bake = row.bake.as_ref().expect("a lazy body has a bake");
            let map = bake.for_hash(seed, n, hash).ok_or_else(|| format!("this world was played on another map of {} of seed {seed} (map version {}): it stays out of reach", row.name, bake.version()))?;
            // (the walk's ceiling made here, off the frame thread: a few tens of ms on the 4 km planet)
            let b = build(map);
            b.ceiling();
            Ok(b)
        })
    }
    /// Body `i`'s ground in now, on this thread, when it is a stub (`loader` and `put`): a server's at its start before
    /// the pieces of a save are cut from it (the bug hunt's T2). Whether it came in now. Never a frame thread's: a
    /// client cuts pieces from a stub and has them cut again when its map comes in off the frame (`put`).
    pub fn load_now(&mut self, i: usize) -> Result<bool, String> {
        let Some(load) = self.loader(i) else { return Ok(false) };
        let b = load()?;
        self.put(i, b);
        Ok(true)
    }
    /// The pieces of the breaks of body `i` (its fragments with a cut).
    pub fn pieces_of(&self, i: usize) -> Vec<usize> {
        let first = self.bodies.len() - self.fragments.len();
        self.fragments.iter().enumerate().filter(|(_, f)| f.from as usize == i && f.cut.is_some()).map(|(k, _)| first + k).collect()
    }
    /// The bodies loaded on approach that have pieces, in order: their pieces' ground is their maps' (a client keeps
    /// them in).
    pub fn cut_parents(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.fragments.iter().filter(|f| f.cut.is_some()).map(|f| f.from as usize).filter(|&b| self.lazy.get(b).is_some_and(Option::is_some)).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    /// The body whose map body `i`'s ground is of: a piece's parent, else itself.
    pub fn land_of(&self, i: usize) -> usize {
        let first = self.bodies.len() - self.fragments.len();
        i.checked_sub(first).and_then(|k| self.fragments.get(k)).filter(|f| f.cut.is_some()).map_or(i, |f| f.from as usize)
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
        assert!(body.map().is_some_and(|m| m.hash == l.hash), "the body of its hash");
        // (a load that was on its way when a break loaded it, `load_now`: it is in already)
        if l.loaded {
            return;
        }
        l.loaded = true;
        // (the scars made while it was a stub, ADR 0351)
        for s in self.bodies[i].scars() {
            body.add_scar(s);
        }
        for m in self.bodies[i].melts() {
            body.set_melt(m);
        }
        // and the cells it lost (a save's, a late client's `Removed`: the bug hunt's T1, the cap came back)
        for c in self.bodies[i].removed() {
            body.remove(c);
        }
        let at = self.ore_base(i);
        Arc::make_mut(&mut self.bodies)[i] = body;
        self.water.forget_generated(i as u16);
        // its pieces cut while it was a stub (a joining client's, a far break's) are cut again from its map, as the
        // server's were (the review of T2), keeping what was done to them since
        for j in self.pieces_of(i) {
            if self.bodies[j].piece.as_ref().is_some_and(|p| p.parent.map().is_none()) {
                let f = self.fragments[j + self.fragments.len() - self.bodies.len()].clone();
                let b = self.cut_body(j, &f, f.cut.as_ref().expect("a piece has its cut"));
                for s in self.bodies[j].scars() {
                    b.add_scar(s);
                }
                for c in self.bodies[j].removed() {
                    b.remove(c);
                }
                Arc::make_mut(&mut self.bodies)[j] = Arc::new(b);
                self.water.forget_generated(j as u16);
            }
        }
        // the ledger (the server's) takes the body's ore bodies in as opened, less its cells edited before (a
        // save's): as `open_ledger` and `tally` would have had them with the body in from the start
        if self.ore_left.is_some() {
            let mut add: Vec<i64> = crate::ore::count(&self.bodies[i]).into_iter().map(|h| h.blocks as i64).collect();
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
        let removed = self.bodies[i].removed();
        for c in removed.into_iter().skip(stub.removed().len()) {
            stub.remove(c);
        }
        Arc::make_mut(&mut self.bodies)[i] = stub;
        self.water.forget_generated(i as u16);
    }
    /// Opens the ore ledger: every ore body of every body (world body by world body, each's in its order) as
    /// generated (`ore::count`), before any edit.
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
    /// The frame a position (shared coordinates) is in: a body's, near its grid, or the inertial one.
    pub fn frame_at(&self, p: DVec3) -> usize {
        // past the sphere of influence, so a position keeps its frame until `reframe` moves it
        (0..self.bodies.len()).find(|&i| (p - self.bodies[i].centre).length() < 1.5 * self.soi(i)).unwrap_or(INERTIAL)
    }
    /// A body's sphere of influence: within it, a position belongs to the body's frame.
    pub fn soi(&self, i: usize) -> f64 {
        self.soi_of(&self.bodies[i], i)
    }
    /// `soi` of body `b` as body `i` (`add_fragment` asks it of one not in the list yet).
    fn soi_of(&self, b: &Body, i: usize) -> f64 {
        // a moon of the home a quarter of its orbit; a moon of another body by Laplace's rule against its parent, at
        // most that (the giant's icy moon's 16 km, inside the giant's); one that circles the sun the home's, or by
        // Laplace's rule from its mass and orbit against the home's where that is larger (the giant's 7.5 Mm;
        // Mars's would be 0.65 of the home's)
        // a fragment's its Hill sphere round the body its state is relative to, at its distance now (ADR 0358: a big
        // piece beside its parent keeps a frame its size), short of that body's ground but holding its own
        // (`room_of`), at most a quarter of the grids' spacing so frames never meet. shortcut: a piece within 2 AMP
        // of its parent's ground (resting on it) has a sphere that reaches into that ground; a player there is the
        // piece's; split the ground between them when standing beside a resting piece matters.
        // shortcut: a row's body keeps its sphere when it is free; give it its Hill sphere when frames should follow
        // a moved planet
        if self.is_fragment(i) {
            return (self.room_of(b, i).max(b.radius + AMP)).min(0.25 * MOON_AT.x);
        }
        if b.parent == 0 {
            return b.orbit * 0.25;
        }
        if b.parent != INERTIAL {
            return (b.orbit * (b.interior.mass / self.bodies[b.parent].interior.mass).powf(0.4)).min(b.orbit * 0.25);
        }
        let home = self.sky.moon_orbit * 0.6;
        if i == 0 {
            return home;
        }
        let h = &self.bodies[0];
        home.max(home * b.orbit / h.orbit * (b.interior.mass / h.interior.mass).powf(0.4))
    }
    /// Fragment `b` (as body i)'s Hill sphere round the body its state is relative to, at their distance now, ended
    /// `AMP` short of that body's ground so a player on it is never handed to the piece (ADR 0358). `soi_of` keeps
    /// at least the piece's own ground (one resting on the home), `add_fragment` refuses one this does not hold.
    fn room_of(&self, b: &Body, i: usize) -> f64 {
        let s = self.free.get(i).copied().flatten();
        let (d, around) = s.map_or((b.orbit, b.parent as u16), |s| (s.p.length(), s.around));
        let m = s.map_or(b.interior.mass, |s| s.m);
        // (its highest ground: a map's AMP, the noise land's NOISE_AMP; a stub's its map's, loaded or not, so a server
        // and a client agree, W2)
        let ground = match self.bodies.get(around as usize) {
            Some(a) => d - a.radius - if self.map_hash(around as usize).is_some() { AMP } else { NOISE_AMP },
            None => f64::INFINITY,
        };
        (d * (m / (3.0 * self.mass_of(around))).cbrt()).min(ground)
    }
    /// Frame `f`'s pose at time t: its coordinates to the inertial frame. A free body (ADR 0358) is where its state
    /// has it (`centre_at`: away from the state's time on its two-body orbit), a fragment turning at its spin, a row's
    /// body as its row turns it; any other on its analytic orbit (`rail_pose`).
    pub fn pose(&self, f: usize, t: f64) -> Pose {
        match self.free.get(f).copied().flatten() {
            Some(_) => Pose { centre: self.centre_at(f as u16, t), rot: self.turn(f, t) },
            None => self.rail_pose(f, t),
        }
    }
    /// `pose`'s turning alone: a free body's centre (its two-body orbit, solved) is not asked for it.
    pub(super) fn turn(&self, f: usize, t: f64) -> DQuat {
        match self.free.get(f).copied().flatten() {
            Some(s) if self.is_fragment(f) => s.base * DQuat::from_rotation_z(s.angle + s.spin * (t - s.t)),
            _ => self.rail_pose(f, t).rot,
        }
    }
    /// Body f's pose on its analytic orbit, posed on its parent's pose down the rows (0163-n-bodies): the home by the
    /// sky, a moon on its circle around its parent, one that circles the sun not home on its ring (`Sky::round_sun`).
    fn rail_pose(&self, f: usize, t: f64) -> Pose {
        let Some(b) = self.bodies.get(f) else { return Pose { centre: DVec3::ZERO, rot: DQuat::IDENTITY } };
        match (f, b.parent) {
            (0, _) => self.sky.planet(t),
            (_, INERTIAL) => self.sky.round_sun(b.orbit, b.period, b.day, t),
            (_, p) => self.sky.circle(self.pose(p, t).centre, b.orbit, b.period, t),
        }
    }
    /// The local sun time on body `f` at body-frame direction `up` at time t, hours 0 to 24: 12 when Sol stands due
    /// south or north. Every body spins about its own +z (`Sky::planet`, `round_sun`, `circle`), so the hour angle
    /// is about that axis on any of them.
    pub fn local_hour(&self, f: usize, t: f64, up: DVec3) -> f64 {
        let p = self.pose(f, t);
        let s = p.rot.inverse() * (self.sky.sun(t) - p.centre);
        let ha = (s.x * up.y - s.y * up.x).atan2(s.x * up.x + s.y * up.y);
        (12.0 + ha / std::f64::consts::TAU * 24.0).rem_euclid(24.0)
    }
    /// The first time from t on when `local_hour` there shows `hour` (to a few seconds): a body's sun day is its own
    /// length (Luna's a month), so the clock's rate is found where it runs, not taken as the home's. A body that
    /// spins slower than it circles the sun has its clock run back (the sun rises in the west), and that is followed
    /// too; None where the hour does not move (a pole, where every hour is the same).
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
        // (a piece keeps whoever is within its sphere: a break's pieces overlap as spheres where they were cut, and the
        // one ridden is not handed to its neighbour; ADR 0340 4b; a `/fragment` hands on to one inside it, as a moon)
        if f != INERTIAL && self.kin(f).is_some() && inside(f, 1.0) {
            return None;
        }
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
                    let g = d / r * b.surface_g * b.pull(r / b.radius);
                    // (a mass set since, ADR 0358: its pull with it)
                    match self.free[i] {
                        Some(s) if s.m != b.mass => g * (s.m / b.mass),
                        _ => g,
                    }
                })
                .sum()
        };
        let g = pull_at(p);
        // (one on rails round the sun falls round nothing that pulls; a free one falls with what pulls it, ADR 0358, W3)
        if f == INERTIAL || self.bodies[f].parent == INERTIAL && self.free[f].is_none() {
            return g;
        }
        let k = 1.0 - smooth01(((p - self.nominal(f)).length() / self.soi(f) - 0.5) / 0.47);
        g - pull_at(self.nominal(f)) * k
    }
    /// Body i's pull at its radius (ADR 0037; `Interior::surface_g`): `interior::G` on the first (Terra) whatever
    /// its size, and on another its mass over the square of its radius; Luna, of Terra's makeup and 3.7 times
    /// smaller, pulls 3.7 times less and a jump there is about 4.6 m.
    /// The sun's mass, kg (`Sky::sun_mass`).
    pub fn sun_mass(&self) -> f64 {
        self.sky.sun_mass
    }
    pub fn surface_g(&self, i: usize) -> f64 {
        self.bodies[i].interior.surface_g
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

/// Body `i` of `rows` (`World::of_sources`' every body, `add_fragment`'s new one): of `n` columns on `map`, its grid at
/// `at`, its orbit, month and spin reckoned against `bodies`, those before it; with its `Lazy` when it comes later.
#[allow(clippy::too_many_arguments)]
fn make_body(rows: &[Row], i: usize, n: i32, map: Source, at: DVec3, bodies: &[Arc<Body>], sky: &Sky, seed: i32, warp: f64, gen: u8) -> (Arc<Body>, Option<Lazy>) {
    let row = &rows[i];
    let moon = crate::bodies::moon(rows).expect("the home has a moon (bodies::parse)");
    let real = gen >= REAL;
    // every body's interior from its row, its pull scaled by the first's (0162-planet-interior)
    let first = bodies.first().map(|b| &b.interior);
    let r0 = bodies.first().map_or(Body::radius_of(n), |b| b.radius);
    let big_g = crate::interior::constant(rows[0].makeup_at(gen), r0);
    let kepler = |a: f64, mass: f64| crate::sky::period_in(std::f64::consts::TAU * (a.powi(3) / (big_g * mass)).sqrt(), crate::sky::REPEAT);
    let repeat = if real { crate::sky::REPEAT } else { crate::sky::PERIOD };
    let mut b = Body::new(at, n, seed + i as i32);
    (b.name, b.air, b.ground, b.warp, b.gas, b.icy) = (row.name.clone(), row.air, row.ground, warp, row.gas(), row.makeup.kind == crate::bodies::Kind::Icy);
    b.parent = row.parent.unwrap_or(INERTIAL);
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
            let dens = |b: &Body| b.interior.mass / b.radius.powi(3);
            b.period = if real {
                // (real gravity: sidereal, the two masses about each other)
                kepler(b.orbit, bodies[p].interior.mass + own)
            } else {
                crate::sky::period(if i == moon { crate::sky::MONTH } else { crate::sky::MONTH * (mine / luna).powf(1.5) * (dens(&bodies[0]) / dens(&bodies[p])).sqrt() })
            };
            Some(b.period)
        }
        _ => {
            b.orbit = b.radius * row.sun.expect("a body that circles the sun has its distance (bodies::parse)");
            b.period = if real {
                kepler(b.orbit, sky.sun_mass + own)
            } else if i == 0 {
                crate::sky::YEAR
            } else {
                crate::sky::period(crate::sky::YEAR * (b.orbit / bodies[0].orbit).powf(1.5))
            };
            None
        }
    };
    // (one that circles the sun and is not home turns only with a `day`: its pose does not, 0163's ring)
    let spin = if row.parent.is_none() && !row.home { row.day.map_or(0.0, |d| 1.0 / (d * crate::sky::DAY)) } else { crate::interior::spin(month, if real { f64::INFINITY } else { crate::sky::YEAR }, if i == 0 { b.period } else { bodies[0].period }) };
    // its pose turns too (F9 "mars does not rotate"); shortcut: the giant's bands take their own angle in the
    // client (frame.rs `far_lights`), so its pose stays still until that angle is read from here
    if row.parent.is_none() && !row.home && !row.gas() {
        b.day = row.day.map_or(0.0, |d| crate::sky::period_in(d * crate::sky::DAY, repeat));
    }
    b.year = if i == 0 { b.period } else { bodies[0].period };
    b.interior = Interior::new(row.makeup_at(gen), b.radius, spin, first);
    // every body is of the world's generation (from 4 Luna's rock field asks it); the home's grid goes down
    // through the mantle from 1, every body's with blocks from DEEP_BODIES (one too small for the deep crust
    // gets none, as a small home)
    b.gen = gen;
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
        match (map, &row.bake, row.generator) {
            (Some(m), Some(k), _) if k.plates() => self.with_map(m),
            (Some(m), Some(_), _) => self.with_luna(m),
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
