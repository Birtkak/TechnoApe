//! The solid world as the water sees it (`liquid::Ground`).
use super::*;

/// The solid world as the water sees it (`liquid::Ground`): terrain from the seed plus the edits.
pub struct Solid<'a> {
    pub bodies: &'a [Arc<Body>],
    pub edits: &'a FxMap<Key, FxMap<IVec3, u16>>,
    /// The planet's sea at its tide (ADR 0067): the whole second of world time it was taken at and the tide
    /// then; None, the mean sea.
    pub tide: Option<(i64, Tide)>,
    /// The air water's phases go by (`liquid::phases`; `World::cool_fluids`): None, `Ground::air`'s default.
    pub air: Option<Air<'a>>,
    /// Each body's air at rest now (`World::gases`, ADR 0333); empty, or None for a body: its row's.
    pub gases: &'a [Option<crate::bodies::Gases>],
    /// Each body without air's sun now (`World::suns`): its direction in the body's frame and S, W/m2; empty, or
    /// None for a body: no sun asked (`Ground::sun` none).
    pub suns: &'a [Option<(DVec3, f64)>],
    /// Each column's gaps once asked (`Ground::gaps`), where the caller keeps them (`World::cool_fluids_turn`): the
    /// world is borrowed for as long as this lives, so they cannot change. None: made at every ask.
    pub kept: Option<std::cell::RefCell<FxMap<Col, Vec<(i32, i32)>>>>,
}

/// How far down a hollow the open air's reach runs, m: the air there is 1 - exp(-depth / this) the rock's (2 m down
/// 6 %, 100 m down 96 %). Air in a hole open upward trades with the sky by convection far deeper than the rock's own
/// seasonal wave (2.9 m), so a pond in a pit or a quarry keeps the open air's weather.
/// shortcut: one length standing in for the shaft's convection with the open air; a rule of the hollow's width and
/// depth once near-ground gas (ADR 0191) is built.
const AIR_REACH_M: f64 = 30.0;

/// The air over the ground at a moment, for water's phases: the sky (its sun the season and the hour), and the temperature at a place where a live air grid gives it (the server's weather), else
/// the baked climate's year with the season and the hour on top (`sky::temperature`).
#[derive(Clone, Copy)]
pub struct Air<'a> {
    pub sky: &'a Sky,
    pub t: f64,
    pub temp: Option<&'a dyn Fn(Col, f64) -> Option<f64>>,
    /// The air's humidity at a place (`Ground::humidity`, the live air grid's); None or None from it: not followed.
    pub humid: Option<&'a dyn Fn(Col, f64) -> Option<f64>>,
}

impl<'a> Solid<'a> {
    /// The solid world of `bodies` and `edits` with the sea at its tide at world time t, taken at the whole
    /// second: generation's water steps once a second (3 mm at most), so the water's caches hold for one.
    pub fn at(bodies: &'a [Arc<Body>], edits: &'a FxMap<Key, FxMap<IVec3, u16>>, sky: &Sky, t: f64) -> Solid<'a> {
        let s = t.floor();
        let tide = bodies.first().filter(|b| b.sea.is_some()).map(|b| (s as i64, sky.tide(s, &b.ocean)));
        Solid { bodies, edits, tide, air: None, gases: &[], suns: &[], kept: None }
    }
    /// The air at layer z of column c, C and Pa (`Ground::air`): over the ground the weather's (`open_air`); in a
    /// hollow under it the rock's round it (`Body::heat`), blended from the open air's by depth under the column's
    /// generated ground, 1 - exp(-depth / `AIR_REACH_M`). The pressure is the open air's at that height.
    pub(super) fn air_at(&self, a: &Air, c: Col, z: f64) -> (f64, f64) {
        let (t, p) = self.open_air(a, c, z);
        let b = &self.bodies[c.body() as usize];
        let under = b.col_height(c.face(), c.i(), c.j()) - b.layer_r(z);
        if !b.air || under <= 0.0 {
            return (t, p);
        }
        b.heat(c.face(), c.i(), c.j(), z).map_or((t, p), |rock| (t + (rock as f64 - t) * (1.0 - (-under / AIR_REACH_M).exp()), p))
    }
    /// The open air at layer z of column c, C and Pa: the weather's, or the baked climate's (the air at every layer
    /// before ADR 0195's open water on held rock, 2026-11-24).
    pub(super) fn open_air(&self, a: &Air, c: Col, z: f64) -> (f64, f64) {
        let b = &self.bodies[c.body() as usize];
        let (face, fi, fj) = (c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5);
        let ground = || b.heat(c.face(), c.i(), c.j(), z).map_or(crate::liquid::AMBIENT, |t| t) as f64;
        let Some(gases) = self.gases(c.body()) else {
            // no air: the ground's own heat, nothing to hold a liquid
            return (ground(), 0.0);
        };
        let over = b.layer_r(z) - b.sea.map_or(b.radius, |s| b.layer_r(s));
        let t = match a.temp.and_then(|f| f(c, z)) {
            Some(t) => t,
            // the planet's baked year (the biome's band on an older map), the season and the hour; elsewhere its rock
            None if c.body() == 0 => {
                let d = b.dir(face, fi, fj);
                let ap = crate::bake::air::Params::default();
                let year = b.col_climate(c.face(), c.i(), c.j());
                let clim = match year {
                    Some((theta, swing, _)) => Some(((theta - ap.cool(over.max(0.0) as f32)) as f64, swing as f64)),
                    None => b.biome_at(face, fi, fj, d).map(crate::sky::biome_climate),
                };
                match clim {
                    Some((mean, swing)) => {
                        let lag = crate::sky::season_lag(year.map_or(0.0, |y| y.2) as f64, a.sky.year);
                        crate::sky::temperature(mean, swing, d.z.clamp(-1.0, 1.0).asin(), a.sky.declination(a.t - lag), a.sky.hour_angle(a.t, d))
                    }
                    None => ground(),
                }
            }
            None => ground(),
        };
        (t, crate::liquid::phases::pressure(&gases, over, t, self.g(c.body())))
    }
    fn water(&self, c: Col) -> Option<(f64, u32, Option<(f64, f64, f64)>)> {
        let tide = if c.body() == 0 { self.tide.as_ref().map(|t| &t.1) } else { None };
        self.bodies[c.body() as usize].water_tide(c.face(), c.i(), c.j(), tide)
    }
}

impl Solid<'_> {
    /// The first generated air layer of column c.
    pub(super) fn gen_floor(&self, c: Col) -> i32 {
        let b = &self.bodies[c.body() as usize];
        // the same test as `generated_under`, so the two never disagree by a layer
        b.first_air(b.col_height(c.face(), c.i(), c.j()))
    }
    /// The generated water's top over column c (radius), its lake's or river's `land` given; None where it has none.
    fn water_top(&self, c: Col, land: Option<f64>) -> Option<f64> {
        let tide = if c.body() == 0 { self.tide.as_ref().map(|t| &t.1) } else { None };
        let sea = self.bodies[c.body() as usize].sea_tide(c.face(), c.i(), c.j(), tide);
        // (as `Body::water_tide`: the sea's where it stands at or over the river's or lake's top)
        match land {
            Some(t) if !sea.is_some_and(|s| s >= t) => Some(t),
            _ => sea,
        }
    }
}

impl Solid<'_> {
    /// Pipes remain collidable to players but leave their bore open to world fluids and gases.
    fn fluid_solid(m: u16) -> bool {
        BLOCKS.solid(m) && !crate::pipes::is_pipe(m)
    }

    /// Column c's gaps (`Ground::gaps`) made afresh.
    pub(super) fn gaps_made(&self, c: Col) -> Vec<(i32, i32)> {
        let zs = self.gen_floor(c);
        let b = &self.bodies[c.body() as usize];
        let (i, j) = (c.i(), c.j());
        let mut edits: Vec<(i32, bool)> = Vec::new();
        for zc in 0..=(b.layers + CS) / CS {
            let k = Key { body: c.body(), face: c.face(), level: 0, pos: IVec3::new(i.div_euclid(CS), j.div_euclid(CS), zc) };
            if let Some(cells) = self.edits.get(&k) {
                for z in zc * CS..(zc + 1) * CS {
                    if let Some(m) = cells.get(&IVec3::new(i, j, z)) {
                        edits.push((z, Self::fluid_solid(*m)));
                    }
                }
            }
        }
        // the plants over the ground, as solid as edits, where no edit is (ADR 0043)
        let n_edits = edits.len();
        for (z, m) in b.col_plants(c.face(), i, j) {
            if z >= zs && !edits[..n_edits].iter().any(|e| e.0 == z) {
                edits.push((z, Self::fluid_solid(m)));
            }
        }
        edits.sort_unstable_by_key(|e| e.0);
        let caves = b.col_caves(c.face(), i, j);
        let lo = edits.first().map_or(zs, |e| e.0.min(zs)).min(caves.iter().map(|c| c.0).min().unwrap_or(zs)).max(0);
        let hi = edits.last().map_or(zs, |e| (e.0 + 1).max(zs));
        let made = |z: i32| z < zs && !caves.iter().any(|&(a, b)| (a..b).contains(&z));
        let mut out = Vec::new();
        let mut start = None;
        // (the edits walked with the layers, sorted and one a layer: a find each layer was 0.17 ms a column of 437
        // edits over 1,900 layers, most of a melted world's s_cool, bugs/2026-12-09_19-45-46)
        let mut e = edits.iter().peekable();
        for z in lo..hi {
            while e.next_if(|x| x.0 < z).is_some() {}
            let s = match e.peek() {
                Some(&&(ez, m)) if ez == z => {
                    e.next();
                    m
                }
                _ => made(z),
            };
            #[cfg(test)]
            assert_eq!(s, edits.iter().find(|e| e.0 == z).map_or(made(z), |e| e.1), "the walked edits as a find's, layer {z}");
            match (s, start) {
                (false, None) => start = Some(z),
                (true, Some(s)) => {
                    out.push((s, z));
                    start = None;
                }
                _ => {}
            }
        }
        out.push((start.unwrap_or(hi), OPEN));
        out
    }
}

impl Ground for Solid<'_> {
    fn gaps(&self, c: Col) -> Vec<(i32, i32)> {
        let Some(kept) = &self.kept else { return self.gaps_made(c) };
        if let Some(g) = kept.borrow().get(&c) {
            return g.clone();
        }
        let g = self.gaps_made(c);
        kept.borrow_mut().insert(c, g.clone());
        g
    }
    fn generated(&self, c: Col) -> (i64, i64) {
        // the floor found only under water: a dry column (no lake, no sea) holds none whatever it is, and a scarred
        // column's floor is 26 us (bugs/2026-12-05_23-04-35: a scar's 15,000 iron edits a tick asked it, 0.7 s)
        let land = self.bodies[c.body() as usize].land_water(c.face(), c.i(), c.j()).map(|w| w.0);
        match self.water_top(c, land) {
            Some(t) => (self.gen_floor(c) as i64 * U, (t * U as f64) as i64),
            None => (0, 0),
        }
    }
    fn still(&self, c: Col) -> crate::liquid::Still {
        let b = &self.bodies[c.body() as usize];
        crate::liquid::Still { lo: self.gen_floor(c) as i64 * U, land: b.land_water(c.face(), c.i(), c.j()).map(|w| w.0) }
    }
    fn at_tide(&self, c: Col, s: crate::liquid::Still) -> (i64, i64) {
        self.water_top(c, s.land).map_or((0, 0), |t| (s.lo, (t * U as f64) as i64))
    }
    fn grown(&self, c: Col) -> Vec<i32> {
        let b = &self.bodies[c.body() as usize];
        let (i, j, zs) = (c.i(), c.j(), self.gen_floor(c));
        let edited = |z: i32| self.edits.get(&Key { body: c.body(), face: c.face(), level: 0, pos: IVec3::new(i, j, z).div_euclid(IVec3::splat(CS)) }).is_some_and(|m| m.contains_key(&IVec3::new(i, j, z)));
        let mut out: Vec<i32> = b.col_plants(c.face(), i, j).into_iter().filter(|&(z, m)| z >= zs && Self::fluid_solid(m) && !edited(z)).map(|p| p.0).collect();
        out.sort_unstable();
        out
    }
    fn generated_other(&self, c: Col) -> Vec<(i64, i64, i64, u8)> {
        let b = &self.bodies[c.body() as usize];
        let mut out = b.lava_col(c.face(), c.i(), c.j());
        if out.is_empty() {
            out = b.melt_sea_col(c.face(), c.i(), c.j());
        }
        if out.is_empty() {
            out = b.ground_water_col(c.face(), c.i(), c.j());
        }
        out
    }
    fn ground_water(&self) -> bool {
        self.bodies.first().and_then(|b| b.baked.as_ref()).is_some_and(|b| !b.map.table.is_empty())
    }
    fn calendar(&self) -> f64 {
        self.air.as_ref().map_or(1.0, |a| crate::liquid::REAL_YEAR / a.sky.year)
    }
    fn aquifer(&self, c: Col) -> Option<crate::liquid::Aq> {
        let mut a = self.bodies[c.body() as usize].aquifer(c.face(), c.i(), c.j())?;
        a.cell |= crate::liquid::body_word(c.body());
        a.nb = a.nb.map(|n| n | crate::liquid::body_word(c.body()));
        Some(a)
    }
    fn dry_cave(&self, c: Col, floor: i32) -> bool {
        let b = &self.bodies[c.body() as usize];
        b.gen >= super::DEEP_TABLE && b.col_caves(c.face(), c.i(), c.j()).iter().any(|&(lo, hi)| (lo..hi).contains(&floor))
    }
    fn aquifer_cell(&self, cell: u64) -> Option<crate::liquid::Aq> {
        let body = crate::liquid::word_body(cell);
        let mut a = self.bodies.get(body as usize)?.aquifer_cell(cell & ((1 << 52) - 1))?;
        a.cell = cell;
        a.nb = a.nb.map(|n| n | crate::liquid::body_word(body));
        Some(a)
    }
    fn heat(&self, c: Col, z: f64) -> f32 {
        self.bodies[c.body() as usize].rest_heat(c.face(), c.i(), c.j(), z)
    }
    fn heats(&self, c: Col, zs: [f64; 2]) -> [f32; 2] {
        self.bodies[c.body() as usize].rest_heats(c.face(), c.i(), c.j(), zs)
    }
    fn heat_of(&self, c: Col, z: f64, kind: u8) -> f32 {
        let b = &self.bodies[c.body() as usize];
        if kind == super::volcano::lava().0 { b.fluid_heat(c.face(), c.i(), c.j(), z) } else { b.rest_heat(c.face(), c.i(), c.j(), z) }
    }
    fn held(&self, c: Col, z: i32) -> bool {
        // generated ground only: a block placed over it, a plant or ice is not held at the rock's heat
        z < self.gen_floor(c) && !self.ice(c, z)
    }
    fn air(&self, c: Col, z: f64) -> (f64, f64) {
        match &self.air {
            Some(a) => self.air_at(a, c, z),
            None => (crate::liquid::AMBIENT as f64, crate::liquid::phases::ATM),
        }
    }
    fn gases(&self, body: u16) -> Option<crate::bodies::Gases> {
        // (the file's row of that name: a test's rows are not the file's)
        self.gases.get(body as usize).copied().flatten().or_else(|| crate::bodies::BODIES.get(body as usize).filter(|r| self.bodies.get(body as usize).is_some_and(|b| b.name == r.name)).and_then(|r| r.gases))
    }
    fn humidity(&self, c: Col, z: f64) -> Option<f64> {
        // shortcut: not followed where no live air gives it (the baked year keeps no humidity: Mars, Luna, a world
        // without weather) and a hollow under the ground takes the open air's over it
        self.air.as_ref().and_then(|a| a.humid).and_then(|f| f(c, z))
    }
    fn ice(&self, c: Col, z: i32) -> bool {
        let Some(f) = crate::fluids::FLUIDS.now().get(crate::fluids::WATER).freeze.as_ref() else { return false };
        // (by the block's name: looking the id up walked every block's name a call)
        let ice = |m: u16| BLOCKS.get(m).is_some_and(|d| d.name == f.into);
        let k = Key { body: c.body(), face: c.face(), level: 0, pos: IVec3::new(c.i().div_euclid(CS), c.j().div_euclid(CS), z.div_euclid(CS)) };
        match self.edits.get(&k).and_then(|cells| cells.get(&IVec3::new(c.i(), c.j(), z))) {
            Some(&m) => ice(m),
            // the bake's: its sea ice and the plants over the ground; on a body without air its ground's band too
            // (Luna's polar ice, dug out into her day)
            None => {
                let b = &self.bodies[c.body() as usize];
                b.col_plants(c.face(), c.i(), c.j()).iter().any(|&(zz, m)| zz == z && ice(m)) || !b.air && {
                    let h = b.col_height(c.face(), c.i(), c.j());
                    let depth = h - b.layer_r(z as f64 + 0.5);
                    (0.0..4.0).contains(&depth) && ice(material(depth, &b.col_ground(c.face(), c.i(), c.j(), Some(h))))
                }
            }
        }
    }
    fn sun(&self, c: Col, z: i32) -> f64 {
        let Some(&Some((to_sun, s))) = self.suns.get(c.body() as usize) else { return 0.0 };
        let b = &self.bodies[c.body() as usize];
        let (fi, fj) = (c.i() as f64 + 0.5, c.j() as f64 + 0.5);
        let up = b.dir(c.face() as usize, fi, fj);
        let high = up.dot(to_sun);
        // under the horizon, roofed (a solid cell anywhere over it), or on a polar crater's floor the sun never reaches
        // (the bake's polar shadow). shortcut: a pit's or a hill's walls cast no shade; a march toward the sun when a
        // base's walls should shade its ice
        if high <= 0.0 || self.gaps(c).last().is_none_or(|g| g.0 > z + 1) || b.biome_at(c.face() as usize, fi, fj, up) == Some(crate::bake::luna::SHADOW) {
            return 0.0;
        }
        s * high
    }
    fn reach(&self, c: Col) -> u32 {
        self.water(c).map_or(crate::liquid::SEA, |w| w.1)
    }
    fn river(&self, c: Col) -> Option<(f64, f64, f64)> {
        self.water(c).and_then(|w| w.2)
    }
    fn moment(&self) -> i64 {
        self.tide.map_or(0, |t| t.0)
    }
    fn tide_key(&self) -> Option<(i64, u64)> {
        // `water_top` reads the tide (its whole second) and the scars and melts (each moves its body's epoch)
        // (each body's own, mixed in order: a sum let a body put back at epoch 0 cancel another's bump)
        Some((self.moment(), self.bodies.iter().fold(self.bodies.len() as u64, |h, b| (h ^ b.scar_epoch()).wrapping_mul(0x9E37_79B9_7F4A_7C15))))
    }
    fn tide(&self, c: Col) -> i64 {
        // the home's sea alone has a tide (`Solid::at`); in the units its generated sea stands on it (`water_tide`)
        let Some((_, t)) = self.tide.as_ref().filter(|_| c.body() == 0) else { return 0 };
        let b = &self.bodies[0];
        (b.tide_layers(t, b.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5)) * U as f64).round() as i64
    }
    fn tile_tide(&self, t: Col) -> Option<i64> {
        // one number at its four corner columns is one all over it, to a unit at the very crest: the tide is a wave round the
        // whole planet, a tile 16 m
        use crate::liquid::TILE;
        let at = |a: i32, b: i32| self.tide(Col::new(t.body(), t.face(), t.i() * TILE + a, t.j() * TILE + b));
        let x = at(0, 0);
        [(TILE - 1, 0), (0, TILE - 1), (TILE - 1, TILE - 1)].iter().all(|&(a, b)| at(a, b) == x).then_some(x)
    }
    fn g(&self, body: u16) -> f64 {
        // `step` asks for every slot up to `bodies::MAX`, more than a world may have
        match self.bodies.get(body as usize) {
            Some(b) if b.gen >= crate::world::REAL => b.interior.surface_g,
            _ => crate::liquid::EARTH_G,
        }
    }
    fn down(&self, acct: u32) -> (u32, f64) {
        // reaches are Terra's baked map's (Luna has none); the map's NONE (to the sea) is the sea's account
        let r = self.bodies[0].baked.as_ref().and_then(|b| b.map.lines.reaches.get(acct as usize));
        r.map_or((crate::liquid::SEA, 0.0), |r| (r.down, r.hold as f64))
    }
    fn base(&self, acct: u32) -> f64 {
        // a river reach's generated flow where it leaves (its last segment's), the dry-weather base, units a second
        let Some(l) = self.bodies[0].baked.as_ref().map(|b| &b.map.lines) else { return 0.0 };
        let q = l.reaches.get(acct as usize).filter(|r| !r.lake).and_then(|r| r.segs.last()).map_or(0.0, |&k| l.segs[k as usize].q[1] as f64);
        q * crate::weather::BASE * U as f64
    }
    fn cycle(&self) -> bool {
        self.bodies[0].gen >= crate::world::WATER_CYCLE && self.bodies[0].baked.is_some()
    }
    fn coarse(&self, c: Col) -> u32 {
        self.coarse_of(c, self.generated(c))
    }
    fn coarse_of(&self, c: Col, (lo, hi): (i64, i64)) -> u32 {
        // Terra's map's water at the column's middle (Luna has no rivers): its river cell, else its lake
        let b = &self.bodies[c.body() as usize];
        let Some(bk) = b.baked.as_ref().filter(|_| c.body() == 0) else { return crate::liquid::SEA };
        // the sea where it stands over a river's or a lake's top at its tide: `water` gives the sea's (SEA, no river)
        // (a river with flow always has its river part, so a reach id of NONE, SEA's value, is not mistaken for it)
        // and a column generation leaves dry is no store's (bugs/2026-11-29_15-12-19: a hole dug beside the sea in a river's
        // map cell took the river's store, its water poured into that one hole)
        if lo >= hi || matches!(self.water(c), None | Some((_, crate::liquid::SEA, None))) {
            return crate::liquid::SEA;
        }
        let (ci, cj) = (c.i() as f64 + 0.5, c.j() as f64 + 0.5);
        let (mx, my) = b.map_xy(bk.map.m as f64 / b.n as f64, ci, cj);
        let face = c.face() as usize;
        let Some(w) = bk.map.water(face, mx, my, b.dir(face, ci, cj)) else { return crate::liquid::SEA };
        crate::hydro::key(&bk.map, w.seg, w.reach)
    }
    fn real_water(&self, c: Col) -> bool {
        self.bodies[c.body() as usize].gen >= crate::world::LAKE_SILLS
    }
    fn neighbours(&self, c: Col) -> [Option<Col>; 4] {
        let n = self.bodies[c.body() as usize].n;
        let (i, j) = (c.i(), c.j());
        [(i - 1, j), (i + 1, j), (i, j - 1), (i, j + 1)].map(|(a, b)| {
            let (f, a, b) = fold(c.face() as usize, a, b, n);
            Some(Col::new(c.body(), f as u8, a, b))
        })
    }
}
