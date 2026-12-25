//! World: blocks, generated ground, water steps, edits and hashes.
use super::*;

/// A fluid poured at this or hotter burns what is in it as lava does (`World::lava_at`), C: past scalding (water at
/// 60 C burns skin in seconds); molten tin's 300 C and every melt over it.
pub const BURNS_C: f64 = 200.0;

impl Body {
    /// The generated material of cell `pos` of `face` under a surface at radius `height` (its `col_height`).
    pub fn generated_under(&self, face: u8, pos: IVec3, height: f64) -> u16 {
        if let Some(m) = self.monolith_at(face, pos) {
            return m;
        }
        let r = self.layer_r(pos.z as f64 + 0.5);
        let depth = height - r;
        if let Some(c) = self.city.filter(|_| depth < 0.0) {
            // (as `plants_with` has it, the cell alone)
            return c.cell(face, pos.x, pos.y, pos.z - self.first_air(height), false).block();
        }
        if depth < 0.0 || self.gas {
            // over the ground: a plant's block, or air (a crown can hang over lower ground: `PLANT_TOP`)
            if self.baked.is_none() {
                return AIR;
            }
            if -depth > PLANT_TOP {
                // (only a sheet of ice or crust on the sea is that far over its floor)
                let sheet = self.lava_top().or(self.sea_level()).is_some_and(|s| s.floor() as i32 == pos.z);
                return if sheet { self.ice_sheet(face as usize, pos.x, pos.y).map_or(AIR, |p| p.1) } else { AIR };
            }
            return self.col_plants(face, pos.x, pos.y).iter().find(|p| p.0 == pos.z).map_or(AIR, |p| p.1);
        }
        if self.col_caves(face, pos.x, pos.y).iter().any(|&(lo, hi)| (lo..hi).contains(&pos.z)) {
            return AIR;
        }
        if let Some(k) = self.ore_at(face, pos.x, pos.y, pos.z, height) {
            return self.ore_block(k);
        }
        let ground = self.col_ground(face, pos.x, pos.y, Some(height));
        if pos.z < 0 {
            return ground[2];
        }
        if depth >= 4.0 {
            // under the band: the rock, by the rule the mesher's fill asks too, altered round a body (ADR 0095)
            if let Some((k, g)) = self.halo_at(face, pos.x, pos.y, pos.z) {
                return self.halo_block(k, g);
            }
            let r = r as f32;
            return self.rock(self.col_rock(face, pos.x, pos.y), r, ground[2]);
        }
        material(depth, &ground)
    }
    /// The generated material of cell `pos` of `face`.
    pub fn generated(&self, face: u8, pos: IVec3) -> u16 {
        self.generated_under(face, pos, self.col_height(face, pos.x, pos.y))
    }
}

/// How many of the last edits `World::edited_since` can name.
const EDITS_KEPT: usize = 1024;

impl World {
    /// The block of the nearest body that holds world point p.
    pub fn block_at(&self, p: DVec3) -> Block {
        self.block_of(self.grid_at(p))
    }
    /// The block that holds a point `grid_at` placed.
    pub fn block_of(&self, (bi, face, g): (usize, usize, DVec3)) -> Block {
        let n = self.bodies[bi].n;
        let col = |c: f64| (c.floor() as i32).clamp(0, n - 1);
        // (a layer far out in space stops short of i32's end, so its neighbours' numbers still fit)
        Block { body: bi as u16, face: face as u8, pos: IVec3::new(col(g.x), col(g.y), g.z.floor().clamp(-1e9, 1e9) as i32) }
    }
    /// Where world point p lies in the grid of the nearest body: (body, face, (column i, column j, layer)) with
    /// fractions, so column 3.5 is the middle of column 3. The columns are not clamped to the face.
    pub fn grid_at(&self, p: DVec3) -> (usize, usize, DVec3) {
        self.grid_in(self.nearest(p), p)
    }
    /// `grid_at` in body bi's grid (one known nearest: a felt ray's steps, `nearest` a walk over every body).
    pub(crate) fn grid_in(&self, bi: usize, p: DVec3) -> (usize, usize, DVec3) {
        let b = &self.bodies[bi];
        let v = p - b.centre;
        let a = v.abs();
        let face = if a.x >= a.y && a.x >= a.z {
            (v.x < 0.0) as usize
        } else if a.y >= a.z {
            2 + (v.y < 0.0) as usize
        } else {
            4 + (v.z < 0.0) as usize
        };
        // `Body::locate`'s columns (the same bits as this worked out for itself before the warp, ADR 0131)
        let (_, i, j) = b.locate(v);
        (bi, face, DVec3::new(i, j, b.layer_of(v.length())))
    }
    /// World position of the middle of a block.
    pub fn block_centre(&self, b: Block) -> DVec3 {
        let body = &self.bodies[b.body as usize];
        let p = b.pos.as_dvec3() + 0.5;
        body.centre + body.dir(b.face as usize, p.x, p.y) * body.layer_r(p.z)
    }
    pub fn generated_block(&self, b: Block) -> u16 {
        self.generated_under(b, self.column_height(b))
    }
    /// The terrain's surface radius over block b's column: the costly part of `generated_block`, the same for every
    /// layer of a column. Also the first air cell over the ground along direction d from body `bi`'s centre, where a
    /// model, effect or structure stands: walked up to air, then down onto the ground, 16 at most.
    pub fn air_over_ground(&self, bi: usize, d: DVec3) -> Block {
        let pl = &self.bodies[bi];
        let mut c = self.block_at(pl.centre + d * (pl.height(d) + 0.1));
        let at = |c: Block, dz: i32| self.block(Block { pos: c.pos + IVec3::Z * dz, ..c });
        for _ in 0..16 {
            if at(c, 0) == AIR {
                break;
            }
            c.pos.z += 1;
        }
        for _ in 0..16 {
            if at(c, -1) != AIR || c.pos.z <= 0 {
                break;
            }
            c.pos.z -= 1;
        }
        c
    }
    pub fn column_height(&self, b: Block) -> f64 {
        self.bodies[b.body as usize].kept_col_height(b.face, b.pos.x, b.pos.y)
    }
    /// The generated material of block b under a surface at radius `height` (its `column_height`): `Body::generated_under`.
    pub fn generated_under(&self, b: Block, height: f64) -> u16 {
        self.bodies[b.body as usize].generated_under(b.face, b.pos, height)
    }
    /// Whether `generated_under` is solid, without asking rock or ore under the soil band (always solid): the
    /// physics' question, per cell.
    pub fn generated_solid_under(&self, b: Block, height: f64) -> bool {
        let body = &self.bodies[b.body as usize];
        let solid = if body.gas {
            false
        } else if let Some(m) = body.monolith_at(b.face, b.pos) {
            // (its sides are carved: air deep under its columns' heights)
            BLOCKS.solid(m)
        } else if height - body.layer_r(b.pos.z as f64 + 0.5) < 4.0 {
            BLOCKS.solid(self.generated_under(b, height))
        } else {
            !body.col_caves(b.face, b.pos.x, b.pos.y).iter().any(|&(lo, hi)| (lo..hi).contains(&b.pos.z))
        };
        debug_assert_eq!(solid, BLOCKS.solid(self.generated_under(b, height)), "{b:?}");
        solid
    }
    /// The column that holds block b.
    pub fn col(b: Block) -> Col {
        Col::new(b.body, b.face, b.pos.x, b.pos.y)
    }
    /// The solid world as the water sees it.
    pub fn ground(&self) -> Solid<'_> {
        Solid { gases: &self.gases, ..Solid::at(&self.bodies, &self.edits, self.time) }
    }
    /// `ground`, each column's gaps kept once asked, those of `kept` among them: for a caller that asks about many cells of few
    /// columns while nothing is edited. It takes them back out of `Solid::kept` for its next ask.
    pub fn ground_kept(&self, kept: Gaps) -> Solid<'_> {
        Solid { kept: Some(std::cell::RefCell::new(kept)), ..self.ground() }
    }
    /// Fills the water's aquifer cache for every stored column before the first tick (the first `seep` otherwise
    /// asks the map for a big strike's thousands of columns on the tick: 2.9 s). A load may
    /// wait; the tick may not.
    pub fn warm_aquifers(&mut self) {
        let World { bodies, edits, time, water, gases, .. } = self;
        let mut g = Solid::at(bodies, edits, *time);
        g.gases = gases;
        water.warm_aquifers(&g);
    }
    /// Steps the water once (1/60 s).
    pub fn step_water(&mut self) {
        let World { bodies, edits, water, time, .. } = self;
        water.step(&Solid::at(bodies, edits, *time));
    }
    /// `step_water` within the players' reach and the cap (`Liquids::budget`, ADR 0468): water of a tile whose centre
    /// lies over `reach` m from every point of `at` sleeps until one comes near, and past `cap` awake nodes the farthest
    /// wait. A tile's rank is its distance in whole metres.
    pub fn step_water_near(&mut self, at: &[DVec3], reach: f64, cap: usize) {
        let bodies = &self.bodies;
        let rank = |t: Col| {
            let b = bodies.get(t.body() as usize)?;
            let mid = TILE as f64 * 0.5;
            let p = b.centre + b.dir(t.face() as usize, (t.i() * TILE) as f64 + mid, (t.j() * TILE) as f64 + mid) * b.radius;
            let d = at.iter().map(|q| q.distance(p)).fold(f64::INFINITY, f64::min);
            (d <= reach).then_some(d as u32)
        };
        self.water.budget(rank, cap);
        self.step_water();
    }
    /// The water cycle's trade at a landing of the weather (ADR 0236 stage 3, `Weather::tick_world`): what the stored water
    /// gave the coarse land's stores goes into them, what the land ran into the stores the stored water owns is poured at
    /// their inlets, and the land is told which stores the stored water owns now. Whole units, so nothing is lost.
    pub fn trade_water(&mut self, sim: &mut crate::weather::Sim) {
        let World { bodies, edits, water, time, .. } = self;
        let g = Solid::at(bodies, edits, *time);
        let Some(land) = sim.land.as_mut() else { return };
        let given = water.hand();
        for (&k, &x) in &given {
            land.take_in(&mut sim.air, k, x);
        }
        let owned = water.own(&g);
        land.own(&owned);
        let handed = land.handed();
        water.take(handed);
    }
    /// Block b changed: its column's water finds its new gaps.
    pub fn regap(&mut self, b: Block) {
        let World { bodies, edits, water, time, .. } = self;
        water.regap(&Solid::at(bodies, edits, *time), World::col(b));
    }
    /// The stream through block b, its speed and depth (m/s, m; `shaft::stream`), where water stands in the block's
    /// lower half; None in still water, a lake or the dry (ADR 0374).
    pub fn stream(&self, b: Block) -> Option<(f64, f64)> {
        let w = self.bodies.get(b.body as usize)?.river_at(b.face, b.pos.x, b.pos.y)?;
        let c = self.block_centre(b);
        self.water_surface(c - crate::phys::up(self, c) * 0.25)?;
        Some(crate::shaft::stream(w.q as f64, w.fall as f64))
    }
    /// Whether the middle of a cell beside b is under water, as `water_surface` has it; the columns' generated water kept in `made`.
    pub fn water_beside(&self, b: Block, made: &mut FxMap<Col, crate::liquid::MadeWater>) -> bool {
        let g = self.ground();
        crate::fire::beside(self, b).any(|c| self.water.surface_kept(&g, World::col(c), c.pos.z as f64 + 0.5, made).is_some())
    }
    /// The radius of the water surface over world point p, if p is under water.
    pub fn water_surface(&self, p: DVec3) -> Option<f64> {
        let at = self.grid_at(p);
        let ((bi, _, g), b) = (at, self.block_of(at));
        let l = self.water.surface_at(&self.ground(), World::col(b), g.z)?;
        Some(self.bodies[bi].layer_r(l))
    }
    /// Whether a flame (`blocks::Def::flame`: a torch, a candle, a fireplace) in cell b is out: under water, or with less oxygen than a fire burns
    /// in (`fire::MIN_O2`), over the air or on a body without any. A room a habitat air unit keeps has it (`in_room`).
    /// Asked anew each time and never stored: such a light stays where it is and burns again as air comes.
    // shortcut: a shut room whose oxygen a fire used up puts out the fire, not its torches; when a client is told the near gas's oxygen
    pub fn flame_out(&self, b: Block) -> bool {
        if self.water_surface(self.block_centre(b)).is_some() {
            return true;
        }
        let body = &self.bodies[b.body as usize];
        // (full air first: nearly every torch there is)
        let o2 = self.gases.get(b.body as usize).copied().flatten().map_or(0.0, |g| g.mix[crate::gas::O2]);
        if o2 >= crate::fire::MIN_O2 && body.layer_r(b.pos.z as f64 + 0.5) - body.radius <= AIR_WHOLE_M {
            return false;
        }
        crate::gas::amb(&self.ground(), World::col(b), b.pos.z).map_or(0.0, |a| a.o2()) < crate::fire::MIN_O2
            && !self.in_room(b)
    }
    /// Whether cell b is in or beside a room a habitat air unit keeps (`rooms`): what burns there has oxygen, on Luna and over the air too.
    pub fn in_room(&self, b: Block) -> bool {
        !self.rooms.is_empty() && (self.rooms.contains(&b) || crate::fire::beside(self, b).any(|c| self.rooms.contains(&c)))
    }
    /// `flame_out` for a flame held at world point p: aboard a ship or the station (within its box, not under water) it burns.
    // shortcut: on a ship's open deck in space too, until a client is told which cabins hold air
    pub fn held_flame_out(&self, p: DVec3) -> bool {
        self.flame_out(self.block_at(p))
            && (self.water_surface(p).is_some() || !self.rigid.list.iter().filter(|r| r.loose.is_none()).any(|r| r.pos.distance(p) < 200.0 && { let c = r.to_local(p); c.cmpge(DVec3::ZERO).all() && c.cmplt(r.dims.as_dvec3()).all() }))
    }
    /// Whether world point p is in a fluid that burns (lava, a molten metal: a row poured over `BURNS_C`): stored, or as
    /// generation gives it (a volcano's).
    pub fn lava_at(&self, p: DVec3) -> bool {
        let at = self.grid_at(p);
        let kind = self.water.kind_at(&self.ground(), World::col(self.block_of(at)), at.2.z);
        kind.is_some_and(|k| crate::fluids::FLUIDS.now().get(k).heat.as_ref().is_some_and(|h| h.pour as f64 >= BURNS_C))
    }
    /// The radius of the surface of the fluid over world point p and its kind, if p is in one (`water_surface` is
    /// water's alone): what holds a body up (`phys::step`).
    pub fn fluid_surface(&self, p: DVec3) -> Option<(f64, u8)> {
        let at = self.grid_at(p);
        let (bi, _, g) = at;
        let still = self.water.fluid_surface_at(&self.ground(), World::col(self.block_of(at)), g.z).map(|(l, kind)| (self.bodies[bi].layer_r(l), kind));
        match self.bodies[bi].lakes {
            Some(lake) => self.heaved(p, bi, lake, still),
            None => still,
        }
    }
    /// `fluid_surface` on a body of lakes: `still`, the fluid as it would stand at rest, with their waves and floods on it (`World::heave`),
    /// which no store holds. A flood fills everything under its line but a hollow with no way up out of the ground.
    fn heaved(&self, p: DVec3, bi: usize, (level, kind): (f64, u8), still: Option<(f64, u8)>) -> Option<(f64, u8)> {
        let body = &self.bodies[bi];
        let (rel, rest) = (p - body.centre, body.layer_r(level));
        let r = rel.length();
        // (what was poured, higher or lower than the lakes, lies as it lies)
        if r > rest + crate::floods::MOST.max(crate::swell::MOST) || still.is_some_and(|(top, k)| k != kind || (top - rest).abs() > 1.0) {
            return still;
        }
        let d = rel / r;
        let flood = self.flood_at(bi, d);
        let ground = body.height(d);
        let wave = if ground < rest { self.swell_at(bi, d) } else { 0.0 };
        if let Some((top, k)) = still {
            return Some((top + wave + flood, k)).filter(|s| r < s.0);
        }
        let firm = |p: DVec3| BLOCKS.solid(self.block(self.block_at(p)));
        let top = rest + wave + flood;
        if r >= top || flood <= 0.0 && r < rest || firm(p) {
            return None;
        }
        // (dug into the ground: open upwards, or dry)
        let open = (0..).map(|n| r + n as f64).take_while(|h| *h < ground.min(top)).all(|h| !firm(body.centre + d * h));
        open.then_some((top, kind))
    }
    /// `dt` seconds of stored fluids' heat (`Liquids::cool`; the server's, once a second): every cell that froze
    /// through becomes its fluid's `freeze` block and its column finds its gaps again (a second one for a cell lies on
    /// the first), unless the cell is taken (a block there, or `busy`: a player in it), when the block waits, booked
    /// frozen, and tries again the next time. Returned as (cell, what was there, the block) for the edits.
    /// Water's phases go by the air (`liquid::phases`): the baked climate with the season and the hour; the server's
    /// live air through `cool_fluids_in`. An ice block that melted through is air again with its water poured there.
    pub fn cool_fluids(&mut self, dt: f64, busy: impl Fn(Block) -> bool) -> Vec<(Block, u16, u16)> {
        self.cool_fluids_in(dt, busy, None)
    }
    /// `cool_fluids` with the air's temperature at a place (column, layer) given by `temp` (the live air grid's).
    /// None from `temp`: the baked climate's there.
    pub fn cool_fluids_in(&mut self, dt: f64, busy: impl Fn(Block) -> bool, temp: Option<&dyn Fn(Col, f64) -> Option<f64>>) -> Vec<(Block, u16, u16)> {
        self.cool_fluids_with(dt, busy, temp, None)
    }
    /// `cool_fluids_in` with the air's humidity at a place given by `humid` (the live air grid's, ADR 0249): what
    /// ice sublimates into. None: dry.
    pub fn cool_fluids_with(&mut self, dt: f64, busy: impl Fn(Block) -> bool, temp: Option<&dyn Fn(Col, f64) -> Option<f64>>, humid: Option<&dyn Fn(Col, f64) -> Option<f64>>) -> Vec<(Block, u16, u16)> {
        self.cool_fluids_turn(dt, 0, 1, busy, temp, humid)
    }
    /// `cool_fluids_with` as call `k` of `of` a second (`Liquids::cool_turn`; the server's, a tick each): the ground
    /// water's seep on call 0.
    pub fn cool_fluids_turn(&mut self, dt: f64, k: u32, of: u32, busy: impl Fn(Block) -> bool, temp: Option<&dyn Fn(Col, f64) -> Option<f64>>, humid: Option<&dyn Fn(Col, f64) -> Option<f64>>) -> Vec<(Block, u16, u16)> {
        // (the sun on airless ice: Luna's dug out into her day)
        let suns = self.suns();
        let cells = {
            let World { bodies, edits, water, sky, time, gases, .. } = self;
            let mut g = Solid::at(bodies, edits, *time);
            g.gases = gases;
            g.suns = &suns;
            g.air = Some(Air { sky, t: *time, temp, humid });
            // (a column's gaps kept for the call: a node's heat asks its four neighbours', a melted lake's some 11 us
            // each, and its neighbours' nodes ask them again)
            g.kept = Some(Default::default());
            // ground water at the same pace (ADR 0190): wells and caves trade with their cells
            if k == 0 {
                water.seep(&g, dt);
            }
            water.cool_turn(&g, dt, k, of)
        };
        let rows = crate::fluids::FLUIDS.now();
        let mut out = Vec::new();
        for (c, z, kind) in cells {
            let Some(f) = rows.get(kind).freeze.as_ref() else { continue };
            let m = BLOCKS.id(&f.into);
            // the cell, or the first over the blocks of its rock set there already (skins frozen at one cell while a
            // coarse step held the flow still), up to the gap's ceiling: another block there, and the block waits
            let at = |z: i32| Block { body: c.body(), face: c.face(), pos: IVec3::new(c.i(), c.j(), z) };
            let b = (z..).map(at).find(|&b| self.block(b) != m).expect("the sky is air");
            let was = self.block(b);
            if was != AIR || busy(b) {
                self.water.unfreeze(c, z, kind);
                continue;
            }
            self.set_block(b, m);
            self.regap(b);
            if kind == crate::fluids::WATER {
                self.water.watch_ice(c, b.pos.z);
            }
            out.push((b, was, m));
        }
        // ice melted through: its cell is air and its units water poured there (none where it sublimated)
        for (c, z, units) in std::mem::take(&mut self.water.thawed) {
            let b = Block { body: c.body(), face: c.face(), pos: IVec3::new(c.i(), c.j(), z) };
            let was = self.block(b);
            self.set_block(b, AIR);
            self.regap(b);
            let poured = units == 0 || {
                let World { bodies, edits, water, time, .. } = self;
                water.pour(&Solid::at(bodies, edits, *time), c, z, units)
            };
            if !poured {
                // its water has no place (the gap at its most layers): it stays ice and tries again the next second
                self.water.refreeze(c, z, units);
                self.set_block(b, was);
                self.regap(b);
                continue;
            }
            out.push((b, was, AIR));
        }
        out
    }
    /// Ice blocks at cell b and the six beside it are followed from now on (`Liquids::watch_ice`): an edit there
    /// (placed, or a neighbour dug or set) exposes them to the air.
    pub fn watch_ice_near(&mut self, b: Block) {
        let Some(f) = crate::fluids::FLUIDS.now().get(crate::fluids::WATER).freeze.as_ref() else { return };
        let ice = BLOCKS.id(&f.into);
        for d in [IVec3::ZERO, IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            let n = b.pos + d;
            // (a neighbour over a face's edge is not followed: shortcut, until an ice block on a seam is seen keep)
            if n.x < 0 || n.y < 0 || n.x >= self.bodies[b.body as usize].n || n.y >= self.bodies[b.body as usize].n || n.z < 0 {
                continue;
            }
            let c = Block { pos: n, ..b };
            if self.block(c) == ice {
                self.water.watch_ice(World::col(c), n.z);
            }
        }
    }
    /// The cells where fluid boiled off since the last call (`Liquids::react`, `phases`), its kind and units: the
    /// steam's places.
    pub fn take_boils(&mut self) -> Vec<(Block, u8, i64)> {
        std::mem::take(&mut self.water.boils).into_iter().map(|(c, z, k, u)| (Block { body: c.body(), face: c.face(), pos: IVec3::new(c.i(), c.j(), z) }, k, u)).collect()
    }
    /// The lamps of glowing fluids (`data/fluids.toml`'s `light`) within `reach` m of each body's camera `cams`, as a
    /// lamp block's (`lights`): a stored one's surface's top cells, one lamp per 2 x 2 columns' patch at its row's
    /// light, from the tiles round the camera on every face within reach (over a seam too, ADR 0250); a live crater's
    /// lake by its own few lamps (`Crater::lamps`).
    pub fn fluid_lamps(&self, cams: &[DVec3], reach: f64) -> Vec<(u16, DVec3, [f32; 3])> {
        let rows = crate::fluids::FLUIDS.now();
        let mut out = Vec::new();
        for (bi, body) in self.bodies.iter().enumerate() {
            let Some(&cam) = cams.get(bi) else { continue };
            let lakes: Vec<&super::volcano::Crater> = body.craters().iter().filter(|c| c.lake.is_some()).collect();
            if self.water.stored() > 0 && !body.gas {
                // the columns within reach on each face: the box of the camera's and 8 points round it at reach
                let up = (cam - body.centre).normalize_or(DVec3::Y);
                let (a, b) = (up.any_orthonormal_vector(), up.cross(up.any_orthonormal_vector()));
                let mut boxes: [Option<(i32, i32, i32, i32)>; 6] = [None; 6];
                for (da, db) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x as f64, y as f64))) {
                    let (f, i, j) = body.locate(up + (a * da + b * db) * (reach / body.radius));
                    let (i, j) = (i.floor() as i32, j.floor() as i32);
                    let o = boxes[f].get_or_insert((i, j, i, j));
                    *o = (o.0.min(i), o.1.min(j), o.2.max(i), o.3.max(j));
                }
                let mut tiles = Vec::new();
                for (f, o) in boxes.iter().enumerate() {
                    let Some((i0, j0, i1, j1)) = *o else { continue };
                    // a tile's width over: the reach's points miss what lies past them on a face they barely touch
                    let (i0, j0) = ((i0 - crate::liquid::TILE).max(0), (j0 - crate::liquid::TILE).max(0));
                    tiles.extend(self.water.wet_tiles(bi as u16, f as u8, i0, j0, (i1 - i0).max(j1 - j0) + 2 * crate::liquid::TILE));
                }
                let mut cells: std::collections::BTreeMap<(u8, i32, i32), (Block, u8)> = Default::default();
                for (c, z, kind) in self.water.glowing_in(&tiles) {
                    if lakes.iter().any(|l| l.face == c.face() && l.lake_cols.binary_search(&(c.i(), c.j())).is_ok()) {
                        continue;
                    }
                    cells.entry((c.face(), c.i().div_euclid(2), c.j().div_euclid(2))).or_insert((Block { body: c.body(), face: c.face(), pos: IVec3::new(c.i(), c.j(), z) }, kind));
                }
                out.extend(cells.into_values().map(|(b, kind)| (b.body, self.block_centre(b), rows.get(kind).light)));
            }
            if let Some(lava) = rows.kind("lava") {
                let light = rows.get(lava).light;
                out.extend(lakes.iter().flat_map(|c| &c.lamps).map(|&(x, n)| (bi as u16, body.centre + x, light.map(|l| l * n))));
            }
        }
        self.monolith_lamps(cams, reach, &mut out);
        out.retain(|(bi, x, _)| (*x - cams[*bi as usize]).length() < reach);
        out
    }
    /// Whether the water in cell b is the sea's, salt (ADR 0145): the generated sea is; the bake's
    /// rivers and lakes and water poured on land are fresh.
    /// shortcut: told from generation, not carried by the water, so sea water led or poured inland is fresh;
    /// a bit on the water's columns once water is carried far (pipes, the pot) or mixes
    pub fn salt(&self, b: Block) -> bool {
        let (g, c) = (self.ground(), World::col(b));
        let (lo, hi) = g.generated(c);
        lo < hi && g.reach(c) == crate::liquid::SEA
    }
    pub fn edit(&self, b: Block) -> Option<u16> {
        self.edits.get(&b.chunk()).and_then(|m| m.get(&b.pos)).copied()
    }
    pub fn block(&self, b: Block) -> u16 {
        // (a body whose ground is not in yet, step 6b, has none: no noise land to stand on or dig)
        if self.bodies[b.body as usize].gas || !self.loaded(b.body as usize) {
            return AIR;
        }
        self.edit(b).unwrap_or_else(|| self.generated_block(b))
    }
    /// The light cell b gives holding m: its block's, or, a layer-0 cell open down to the metal sea, its glow.
    fn light_of(&self, b: Block, m: u16) -> [f32; 3] {
        let light = BLOCKS.get(m).map_or([0.0; 3], |d| d.light);
        if light == [0.0; 3] && b.pos.z == 0 && self.bodies[b.body as usize].core.is_some() && !BLOCKS.solid(m) {
            return CORE_LIGHT;
        }
        light
    }
    /// Whether cell b is a closed floor (ADR 0179): layer 0 of a body with no metal sea under it, which nothing digs or
    /// edits. From generation 9 (`DEEP_BODIES`) on a deep-grid body it is the top of its solid core (iron-nickel,
    /// `Body::rock`); on a smaller body, or in an older world, the old rock floor. And any of the monolith's cells, and the
    /// sky over where blocks end (`Body::built_to`).
    pub fn closed_floor(&self, b: Block) -> bool {
        let body = &self.bodies[b.body as usize];
        b.pos.z == 0 && body.core.is_none() || body.monolith.is_some() && (body.monolith_at(b.face, b.pos).is_some() || b.pos.z >= body.built_to(b.face, b.pos.x, b.pos.y))
    }
    /// The cells from `lo` to `hi` with an edit that left a block in them, in no order: by the edits' chunks, not by the cells.
    pub fn built_between(&self, lo: Block, hi: Block) -> Vec<(Block, u16)> {
        let (a, z) = (lo.chunk(), hi.chunk());
        let mut v = Vec::new();
        for (x, y, z) in (a.pos.z..=z.pos.z).flat_map(|k| (a.pos.y..=z.pos.y).flat_map(move |j| (a.pos.x..=z.pos.x).map(move |i| (i, j, k)))) {
            let Some(c) = self.edits.get(&Key { pos: IVec3::new(x, y, z), ..a }) else { continue };
            let inside = |p: &IVec3| p.cmpge(lo.pos).all() && p.cmple(hi.pos).all();
            v.extend(c.iter().filter(|(p, m)| **m != AIR && inside(p)).map(|(p, m)| (Block { pos: *p, ..lo }, *m)));
        }
        v
    }
    /// The cells edited since `seen` (0, 0 at first), and the mark to ask with the next time: for one who keeps what he works out of
    /// the placed blocks. None: all of them may have changed (another world, new block rows, more edits than are remembered).
    pub fn edited_since(&self, seen: (u64, u64)) -> (Option<impl Iterator<Item = Block> + '_>, (u64, u64)) {
        let (n, last) = &self.edit_log;
        let new = n.checked_sub(seen.1).filter(|new| seen.0 == self.id && *new <= last.len() as u64);
        (new.map(|new| last.iter().rev().take(new as usize).copied()), (self.id, *n))
    }
    fn log_edit(&mut self, b: Block) {
        let (n, last) = &mut self.edit_log;
        *n += 1;
        if last.len() == EDITS_KEPT {
            last.pop_front();
        }
        last.push_back(b);
    }
    pub fn set_block(&mut self, b: Block, m: u16) {
        // gas has no blocks (step 6a): nothing is placed or dug there; nor on a closed floor (a save's edit from before
        // is dropped, so its hole closes)
        if self.bodies[b.body as usize].gas || self.closed_floor(b) {
            return;
        }
        self.log_edit(b);
        self.tally(b, m);
        let old = self.edits.entry(b.chunk()).or_default().insert(b.pos, m);
        self.touched.insert(b.chunk());
        if let Some(w) = &mut self.weigh {
            w.edited(b, old, Some(m), &self.cuts);
        }
        if old.is_none() {
            self.edit_count += 1;
        }
        self.far_edit(b, old, Some(m));
        let light = self.light_of(b, m);
        let changed = if light != [0.0; 3] { self.lights.insert(b, light) != Some(light) } else { self.lights.remove(&b).is_some() };
        self.lights_rev += changed as u64;
        if BLOCKS.get(m).is_some_and(|d| d.model.is_some()) {
            self.models.insert(b, m);
        } else {
            self.models.remove(&b);
        }
        let (was, is) = (old.is_some_and(crate::lines::pole), crate::lines::pole(m));
        if was || is {
            self.note_pole(b, was, is);
        }
    }
    /// The lamps a city is made with (`City::lamps`) and their light: nobody placed them, so no edit lists them.
    fn city_lights(&self) -> impl Iterator<Item = (Block, [f32; 3])> + '_ {
        let b = &self.bodies[0];
        let street = if b.city.is_some() { b.street() } else { 0 };
        b.city.map(|c| c.lamps()).into_iter().flat_map(|l| l.iter()).filter_map(move |(p, m)| {
            let b = Block { body: 0, face: City::FACE, pos: *p + IVec3::Z * street };
            Some((b, self.light_of(b, *m))).filter(|l| l.1 != [0.0; 3])
        })
    }
    /// This world, its city's own lamps lit.
    pub(super) fn with_city_lights(mut self) -> World {
        self.lights = self.city_lights().collect();
        self
    }
    /// The block rows changed under a running world (`live::apply`, ADR 0134): what `set_block` derived from
    /// them per placed block, its light and whether it is drawn as a model, is derived again.
    /// shortcut: every edit is walked on the caller's thread (about a millisecond per 50,000 edits); on a
    /// worker when a reload must not cost a frame.
    pub fn refresh_defs(&mut self) {
        let (mut lights, mut models) = (FxMap::default(), FxMap::default());
        for (k, cells) in &self.edits {
            for (p, &m) in cells {
                let Some(d) = BLOCKS.get(m) else { continue };
                let b = Block { body: k.body, face: k.face, pos: *p };
                let light = self.light_of(b, m);
                if light != [0.0; 3] {
                    lights.insert(b, light);
                }
                if d.model.is_some() {
                    models.insert(b, m);
                }
            }
        }
        self.city_lights().filter(|(b, _)| self.edit(*b).is_none()).for_each(|(b, l)| _ = lights.insert(b, l));
        if lights != self.lights {
            self.lights = lights;
            self.lights_rev += 1;
        }
        self.models = models;
        self.edit_log.0 += 1;
        self.edit_log.1.clear();
        self.refresh_poles();
    }
    /// Puts back what `edit` returned: an edit, or (None) the generated block with no edit recorded.
    pub fn put_edit(&mut self, b: Block, e: Option<u16>) {
        match e {
            Some(m) => self.set_block(b, m),
            None => {
                if self.edit(b).is_some() {
                    let g = self.generated_block(b);
                    self.tally(b, g);
                }
                let k = b.chunk();
                if let Some(cells) = self.edits.get_mut(&k) {
                    let old = cells.remove(&b.pos);
                    if cells.is_empty() {
                        self.edits.remove(&k);
                    }
                    if old.is_some() {
                        self.log_edit(b);
                        if let Some(w) = &mut self.weigh {
                            w.edited(b, old, None, &self.cuts);
                        }
                        self.touched.insert(k);
                        self.edit_count -= 1;
                        self.lights_rev += self.lights.remove(&b).is_some() as u64;
                        if self.bodies[b.body as usize].city.is_some() {
                            let light = self.light_of(b, self.generated_block(b));
                            if light != [0.0; 3] {
                                self.lights.insert(b, light);
                                self.lights_rev += 1;
                            }
                        }
                        self.models.remove(&b);
                        self.far_edit(b, old, None);
                        if old.is_some_and(crate::lines::pole) {
                            self.note_pole(b, true, false);
                        }
                    }
                }
            }
        }
    }
    /// One hash per level 0 chunk that holds edits, in chunk order: two worlds from the same seed agree where
    /// these agree, and the first difference names the chunk where they part.
    pub fn chunk_hashes(&self) -> Vec<(Key, u64)> {
        let mut v: Vec<(Key, u64)> = self
            .edits
            .iter()
            .map(|(k, cells)| {
                let mut c: Vec<(&IVec3, &u16)> = cells.iter().collect();
                c.sort_unstable_by_key(|(p, _)| (p.x, p.y, p.z));
                // an id under 256 hashes as its one byte, so recordings made with 8-bit ids still replay
                (*k, c.iter().fold(FNV0, |h, (p, m)| fnv(fnv_ivec(h, **p), &m.to_le_bytes()[..1 + (**m > 255) as usize])))
            })
            .collect();
        v.sort_unstable_by_key(|(k, _)| (k.body, k.face, k.level, k.pos.x, k.pos.y, k.pos.z));
        v
    }
    /// The whole world's state as one number.
    pub fn hash(&self) -> u64 {
        self.chunk_hashes().iter().fold(FNV0, |h, (k, c)| fnv(fnv_ivec(fnv(h, &[k.body as u8, k.face | ((k.body >> 8) as u8) << 4, k.level]), k.pos), &c.to_le_bytes()))
    }
    /// The edits a chunk's padded cells show, as (padded cell index, material): at level 0 the edits, coarser
    /// each cell's pick (ADR 0109). Mesh jobs take `far_snap` and gather on the worker.
    pub fn edits_for(&self, k: Key) -> Vec<(u32, u16)> {
        self.far_snap(k).edits()
    }
}
