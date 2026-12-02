//! World: its bodies, the ore ledger, frames of reference and gravity.
use super::*;

impl World {
    /// The bodies of `data/bodies.toml` in a world of generation 0 (Terra and Luna), with `planet_n` and `moon_n`
    /// columns per face edge.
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
    /// `with_maps` with every body's block grid warped by `warp` (ADR 0131): 0 is today's grid.
    pub fn with_maps_warp(planet_n: i32, moon_n: i32, seed: i32, map: Option<Arc<Map>>, luna: Option<Arc<Map>>, warp: f64) -> Self {
        World::with_grid(planet_n, moon_n, seed, map, luna, warp, 0)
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
        for (i, (n, map)) in list.into_iter().enumerate() {
            let (b, l) = make_body(rows, i, n, map, if rows[i].gas() { GAS_AT } else { MOON_AT } * i as f64, &bodies, &sky, seed, warp, gen);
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
    /// Body `i` to change, in a test or as it is made: shared with no one yet.
    pub fn body_mut(&mut self, i: usize) -> &mut Body {
        Arc::get_mut(&mut Arc::get_mut(&mut self.bodies).expect("the bodies are not shared yet")[i]).expect("the body is not shared yet")
    }
    /// Adds fragment `f` as the last body (ADR 0357): its row `Row::fragment`, generated from the seed, a moon of the
    /// body it came from posed as any moon, its grid on -x (`MOON_AT` times its index the other way: the rows' grids
    /// run along +x, a gas body's ten times as far, so the two never meet). Every per-body list grows with it.
    /// Err when the world is full (`bodies::MAX`) or `f` is not a fragment of a rocky body here (`Fragment::check`).
    pub fn add_fragment(&mut self, f: crate::bodies::Fragment) -> Result<usize, String> {
        f.check(&self.rows)?;
        let i = self.bodies.len();
        self.rows.push(Row::fragment(&self.rows, &f));
        let n = crate::bodies::sizes(&self.rows, self.bodies[0].n, self.bodies[self.moon].n)[i];
        let (b, _) = make_body(&self.rows, i, n, Source::Now(None), -MOON_AT * i as f64, &self.bodies, &self.sky, self.seed, self.bodies[0].warp, self.bodies[0].gen);
        // one a player on it would stand outside of its own frame in is refused: its sphere of influence holds
        // its radius half again (`reframe` would hand them to its parent)
        let soi = self.soi_of(&b, i);
        if b.radius * 1.5 > soi {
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
        self.fragments.push(f);
        self.free.push(None);
        self.start_free(i);
        Ok(i)
    }
    /// Body `i`'s free state started on the analytic circle it is posed on now (ADR 0358): there, at the circle's
    /// speed and spin, so its pose does not jump (`add_fragment`; a save from before free states, at its time).
    pub fn start_free(&mut self, i: usize) {
        let (b, t) = (&self.bodies[i], self.time);
        let c = self.sky.circle(self.pose(b.parent, t).centre, b.orbit, b.period, t);
        // (the circle's rate, `Sky::circle`: its centre and its face turn together about its +z, the orbit's pole)
        let w = std::f64::consts::TAU * (1.0 / b.period + 1.0 / self.sky.against);
        let p = c.centre - self.pose(b.parent, t).centre;
        self.free[i] = Some(crate::bodies::Free { t, p, v: w * (c.rot * DVec3::Z).cross(p), base: c.rot, angle: 0.0, spin: w });
    }
    /// The body named `w` (any case; a row's name or word, or a fragment's name, ADR 0358): `/goto`'s.
    pub fn find(&self, w: &str) -> Option<usize> {
        self.rows.iter().position(|r| r.named(w))
    }
    /// The one G of real gravity (ADR 0180), m3/(kg s2), as `make_body` reckons it.
    pub fn big_g(&self) -> f64 {
        crate::interior::constant(self.rows[0].makeup_at(self.bodies[0].gen), self.bodies[0].radius)
    }
    /// Every free state (ADR 0358), by body: what a save keeps and `ToClient::Free` sends.
    pub fn free_states(&self) -> Vec<(u16, crate::bodies::Free)> {
        self.free.iter().enumerate().filter_map(|(i, s)| s.map(|s| (i as u16, s))).collect()
    }
    /// The free states the server sent (`ToClient::Free`, which `net::fits` checked), stepped on to this world's clock
    /// (ADR 0358: a client's, a bot's).
    pub fn set_free(&mut self, v: Vec<(u16, crate::bodies::Free)>) {
        for (i, s) in v {
            self.free[i as usize] = Some(s);
        }
        self.free_to(self.time);
    }
    /// The free states to `t` (`step_free` from where they are: the server's tick, a client's frame).
    pub fn free_to(&mut self, t: f64) {
        if let Some(t0) = self.free.iter().flatten().next().map(|s| s.t) {
            self.step_free(t - t0);
        }
    }
    /// Moves every free body `dt` seconds on (ADR 0358): velocity Verlet (kick, drift, kick) in substeps of at most
    /// dt/8 and 1 s, each pulled by every body and the sun where they are at the substep's time (relative to its
    /// parent's centre, so less the pull on the parent: the tides), then pushed out of any body of its parent it
    /// overlaps (`settle`). The rows' bodies stay on their analytic orbits: nothing a fragment does pushes them.
    /// A step of over `JUMP_S` (a clock set far, a client's first) is each body's Kepler orbit round its parent
    /// instead (`kepler`). shortcut: over such a jump free bodies neither pull nor touch each other; step them through
    /// when /time should play pieces' meetings.
    pub fn step_free(&mut self, dt: f64) {
        const JUMP_S: f64 = 3600.0;
        let ids: Vec<usize> = (0..self.free.len()).filter(|&i| self.free[i].is_some()).collect();
        if ids.is_empty() || dt == 0.0 || !dt.is_finite() {
            return;
        }
        let mut s: Vec<crate::bodies::Free> = ids.iter().map(|&i| self.free[i].unwrap()).collect();
        let g = self.big_g();
        let par: Vec<usize> = ids.iter().map(|&i| self.bodies[i].parent).collect();
        let gm: Vec<f64> = (0..ids.len()).map(|k| g * (self.bodies[par[k]].interior.mass + self.bodies[ids[k]].interior.mass)).collect();
        if dt.abs() > JUMP_S {
            for (f, gm) in s.iter_mut().zip(&gm) {
                (f.p, f.v) = kepler(f.p, f.v, *gm, dt);
            }
        } else {
            let nb = self.bodies.len();
            let m: Vec<f64> = self.bodies.iter().map(|b| b.interior.mass).collect();
            let mf: Vec<f64> = ids.iter().map(|&i| m[i]).collect();
            let r: Vec<f64> = ids.iter().map(|&i| self.bodies[i].radius).collect();
            let rp: Vec<f64> = par.iter().map(|&p| self.bodies[p].radius).collect();
            let t0 = s[0].t;
            // each parent's spin (rad/s about an axis), what its ground slides at under a piece resting on it
            let spin: Vec<DVec3> = par
                .iter()
                .map(|&p| {
                    let (axis, a) = (self.pose(p, t0 + 1.0).rot * self.pose(p, t0).rot.inverse()).to_axis_angle();
                    axis * a
                })
                .collect();
            let (sun, sun_m) = (self.sky.sun(t0), self.sky.sun_mass);
            let mut at = vec![DVec3::ZERO; nb];
            // every body's centre at time t in the inertial frame: the rows' from their poses, the free ones from
            // their parents' and their states (a parent is always an earlier body)
            let mut acc = |s: &[crate::bodies::Free], t: f64, a: &mut [DVec3]| {
                let mut k = 0;
                for j in 0..nb {
                    at[j] = if ids.get(k) == Some(&j) {
                        k += 1;
                        at[par[k - 1]] + s[k - 1].p
                    } else {
                        self.pose(j, t).centre
                    };
                }
                for (k, &i) in ids.iter().enumerate() {
                    let (ri, rp) = (at[i], at[par[k]]);
                    let p = s[k].p;
                    let mut x = -gm[k] * p / p.length().powi(3).max(1e-9);
                    let mut pull = |rj: DVec3, mj: f64| {
                        let (d, e) = (rj - ri, rj - rp);
                        x += g * mj * (d / d.length().powi(3).max(1e-9) - e / e.length().powi(3).max(1e-9));
                    };
                    for j in (0..nb).filter(|&j| j != i && j != par[k]) {
                        pull(at[j], m[j]);
                    }
                    pull(sun, sun_m);
                    a[k] = x;
                }
            };
            let n = (dt.abs().ceil() as usize).max(8);
            let h = dt / n as f64;
            let mut a = vec![DVec3::ZERO; s.len()];
            acc(&s, t0, &mut a);
            for step in 1..=n {
                for (f, a) in s.iter_mut().zip(&a) {
                    f.v += *a * (0.5 * h);
                    f.p += f.v * h;
                }
                let t = t0 + step as f64 * h;
                acc(&s, t, &mut a);
                for (f, a) in s.iter_mut().zip(&a) {
                    f.v += *a * (0.5 * h);
                }
                if settle(&mut s, &par, &mf, &r, &rp, &spin) {
                    acc(&s, t, &mut a);
                }
            }
        }
        for (k, &i) in ids.iter().enumerate() {
            let f = &mut s[k];
            f.t += dt;
            f.angle = (f.angle + f.spin * dt).rem_euclid(std::f64::consts::TAU);
            self.free[i] = Some(*f);
        }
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
        l.loaded = true;
        // (the scars made while it was a stub, ADR 0351)
        for s in self.bodies[i].scars() {
            body.add_scar(s);
        }
        let at = self.ore_base(i);
        Arc::make_mut(&mut self.bodies)[i] = body;
        self.water.forget_generated(i as u16);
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
        for s in scars.into_iter().skip(stub.scars().len()) {
            stub.add_scar(s);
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
        if body.ores.is_empty() || body.tile_ores(b.face, b.pos.x.div_euclid(CS), b.pos.y.div_euclid(CS)).is_empty() {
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
        // (a free body's distance from its parent now in place of its orbit, ADR 0358)
        let orbit = self.free.get(i).copied().flatten().map_or(b.orbit, |s| s.p.length());
        if b.parent == 0 {
            return orbit * 0.25;
        }
        if b.parent != INERTIAL {
            return (orbit * (b.interior.mass / self.bodies[b.parent].interior.mass).powf(0.4)).min(orbit * 0.25);
        }
        let home = self.sky.moon_orbit * 0.6;
        if i == 0 {
            return home;
        }
        let h = &self.bodies[0];
        home.max(home * b.orbit / h.orbit * (b.interior.mass / h.interior.mass).powf(0.4))
    }
    /// Frame `f`'s pose at time t: its coordinates to the inertial frame. A body is posed on its parent's pose,
    /// down the rows (0163-n-bodies): the home by the sky, a moon on its circle around its parent, one that
    /// circles the sun not home on its ring (`Sky::round_sun`).
    pub fn pose(&self, f: usize, t: f64) -> Pose {
        let Some(b) = self.bodies.get(f) else { return Pose { centre: DVec3::ZERO, rot: DQuat::IDENTITY } };
        match (f, b.parent) {
            (0, _) => self.sky.planet(t),
            (_, INERTIAL) => self.sky.round_sun(b.orbit, b.period, b.day, t),
            // a free body (ADR 0358) from its state: at its time where the live gravity has it, away from it on its
            // two-body orbit round its parent (`kepler`: a local hour's search, an eclipse, a prediction), its spin on
            (_, p) => match self.free.get(f) {
                Some(Some(s)) => {
                    let dt = t - s.t;
                    let mu = self.big_g() * (self.bodies[p].interior.mass + b.interior.mass);
                    Pose { centre: self.pose(p, t).centre + kepler(s.p, s.v, mu, dt).0, rot: s.base * DQuat::from_rotation_z(s.angle + s.spin * dt) }
                }
                _ => self.sky.circle(self.pose(p, t).centre, b.orbit, b.period, t),
            },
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
    fn frame_vel(&self, f: usize, p: DVec3) -> DVec3 {
        let (n, h) = (self.nominal(f), 0.05);
        (self.pose(f, self.time + h).to_inertial(n, p) - self.pose(f, self.time - h).to_inertial(n, p)) / (2.0 * h)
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
                    d / r * b.surface_g * b.pull(r / b.radius)
                })
                .sum()
        };
        let g = pull_at(p);
        // (one on rails round the sun falls round nothing that pulls)
        if f == INERTIAL || self.bodies[f].parent == INERTIAL {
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

/// Coulomb friction between touching pieces (ADR 0358): rock on rock.
const FRICTION: f64 = 0.6;

/// `step_free`'s contact (ADR 0358, how pieces settle): free bodies of one parent that overlap are pushed apart along
/// the line between their centres to just touching, each by the other's share of their mass, and one in its parent
/// out of it (the parent does not move); what they close at along that line goes (restitution 0), and what they slide
/// at along each other is slowed by Coulomb friction, `FRICTION` times what closing went, shared the same way (against
/// a parent, sliding over its turning ground, `spin`). Whether anything moved. Friction does not turn the pieces: a
/// piece's spin is about its own +z alone, which a push off that axis could not keep.
fn settle(s: &mut [crate::bodies::Free], par: &[usize], m: &[f64], r: &[f64], rp: &[f64], spin: &[DVec3]) -> bool {
    // the relative velocity `rel` of b over a along n, closing part and slide, and the change each takes (a's
    // share of it `wa`, b's the rest): what a contact removes
    let touch = |rel: DVec3, n: DVec3| -> DVec3 {
        let close = rel.dot(n).min(0.0);
        let slide = rel - n * rel.dot(n);
        let cut = slide.length().min(FRICTION * -close);
        n * close + slide.normalize_or_zero() * cut
    };
    let mut moved = false;
    for i in 0..s.len() {
        let d = s[i].p.length();
        if d < rp[i] + r[i] {
            let n = s[i].p.normalize_or(DVec3::X);
            s[i].p = n * (rp[i] + r[i]);
            // (the piece over its parent's ground there, which turns with it)
            let ground = spin[i].cross(n * rp[i]);
            s[i].v -= touch(s[i].v - ground, n);
            moved = true;
        }
        for k in i + 1..s.len() {
            let (dp, reach) = (s[k].p - s[i].p, r[i] + r[k]);
            if par[k] != par[i] || dp.length_squared() >= reach * reach {
                continue;
            }
            let n = dp.normalize_or(DVec3::X);
            let (wi, wk) = (m[k] / (m[i] + m[k]), m[i] / (m[i] + m[k]));
            let over = reach - dp.length();
            s[i].p -= n * over * wi;
            s[k].p += n * over * wk;
            let dv = touch(s[k].v - s[i].v, n);
            s[i].v += dv * wi;
            s[k].v -= dv * wk;
            moved = true;
        }
    }
    moved
}

/// Where a body on a two-body orbit round a centre of `mu` (G times both masses) is `dt` seconds on from `p`, `v`
/// (ADR 0358: universal variables, Curtis's algorithm 3.4, exact on any conic): a free body's pose away from its state's
/// time, and a jump of the clock.
pub fn kepler(p: DVec3, v: DVec3, mu: f64, dt: f64) -> (DVec3, DVec3) {
    let r0 = p.length();
    if dt == 0.0 || !(r0 > 0.0 && mu > 0.0) {
        return (p, v);
    }
    let sm = mu.sqrt();
    let alpha = 2.0 / r0 - v.length_squared() / mu;
    // (whole orbits off an ellipse's time: the root is then near)
    let dt = if alpha > 0.0 { dt % (std::f64::consts::TAU / (mu * alpha.powi(3)).sqrt()) } else { dt };
    let vr = p.dot(v) / r0;
    let stumpff = |z: f64| -> (f64, f64) {
        if z > 1e-3 {
            let q = z.sqrt();
            ((1.0 - q.cos()) / z, (q - q.sin()) / (q * q * q))
        } else if z < -1e-3 {
            let q = (-z).sqrt();
            ((q.cosh() - 1.0) / -z, (q.sinh() - q) / (q * q * q))
        } else {
            (0.5 - z / 24.0 + z * z / 720.0, 1.0 / 6.0 - z / 120.0 + z * z / 5040.0)
        }
    };
    // the time to universal anomaly x and its rate (r / sqrt(mu)), both rising with x
    let time = |x: f64| -> (f64, f64) {
        let z = alpha * x * x;
        let (c, s) = stumpff(z);
        let t = (r0 * vr / sm * x * x * c + (1.0 - alpha * r0) * x * x * x * s + r0 * x) / sm;
        let r = r0 * vr / sm * x * (1.0 - z * s) + (1.0 - alpha * r0) * x * x * c + r0;
        (t, r / sm)
    };
    // bracketed Newton: [lo, hi] holds the root, a Newton step that leaves it bisects
    let (mut lo, mut hi) = (0.0_f64, (sm * dt / r0).abs().max(1e-12) * dt.signum());
    while (time(hi).0 - dt) * dt.signum() < 0.0 {
        lo = hi;
        hi *= 2.0;
        if !hi.is_finite() || !time(hi).0.is_finite() {
            return (p + v * dt, v);
        }
    }
    let (mut lo, mut hi) = if lo < hi { (lo, hi) } else { (hi, lo) };
    let mut x = if alpha > 0.0 { (sm * alpha * dt).clamp(lo, hi) } else { 0.5 * (lo + hi) };
    // (Newton's step taken only while it at least halves the step before, as `rtsafe`: far out on a hyperbola it
    // crawls)
    let mut last = hi - lo;
    for _ in 0..200 {
        let (t, rate) = time(x);
        if t < dt {
            lo = x;
        } else {
            hi = x;
        }
        let mut next = x - (t - dt) / rate;
        if !(next > lo && next < hi) || (next - x).abs() > 0.5 * last {
            next = 0.5 * (lo + hi);
        }
        last = (next - x).abs();
        if (next - x).abs() <= 1e-13 * x.abs().max(1e-9) {
            x = next;
            break;
        }
        x = next;
    }
    let z = alpha * x * x;
    let (c, s) = stumpff(z);
    let (f, g) = (1.0 - x * x / r0 * c, dt - x * x * x / sm * s);
    let q = p * f + v * g;
    let r = q.length();
    let (fd, gd) = (sm / (r * r0) * (z * x * s - x), 1.0 - x * x / r * c);
    (q, p * fd + v * gd)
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
