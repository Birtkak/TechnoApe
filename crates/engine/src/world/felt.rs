//! The temperature felt at a point (draft 2026-11-24, "Felt temperature"): the operative temperature of ASHRAE 55 and
//! ISO 7726, the air's and the mean radiant temperature's mean weighted by how a person loses heat to each; the mean
//! radiant temperature from what a fixed set of rays from the eye meets. And the temperatures the look-at panel shows:
//! a block's and a fluid's at its cell. Read by the client a few rays a frame, never in one frame; nothing here changes
//! the simulation.
use crate::same::{turn_z, Same};
use super::*;

/// Stefan-Boltzmann's constant, W/m2K4.
pub const SIGMA: f64 = 5.670_374_419e-8;
/// A person's convective coefficient in still air, W/m2K (ASHRAE Handbook, Fundamentals, ch. 9 "Thermal comfort":
/// h_c = 3.1 for a person at rest in air under 0.2 m/s). None on a body without air.
pub const H_C: f64 = 3.1;
/// A clothed person's emissivity (ASHRAE Fundamentals ch. 9: 0.95), in h_r = 4 eps sigma T_m^3.
pub const SKIN_EPS: f64 = 0.95;
/// The rays from the eye: directions evenly over the sphere, each 1/`RAYS` of a globe's view.
pub const RAYS: usize = 384;
/// How far a ray looks, m.
/// shortcut: a hot surface farther than this is not seen: a crater's lake beyond 48 m adds about 2 C (the lake rule
/// before rays read 17 C at 60 m from a lake's edge in air at 15 C); a longer reach or a coarser far march when a
/// glowing sight farther off matters.
pub const RAY_REACH: f64 = 48.0;
/// The stretch of a ray taken as straight in the grid, m (`World::ray`).
const LEG: f64 = 4.0;
/// The emissivity a burning open fire's cell is seen with (ADR 0251): a wood fire's flame and embers fill little of
/// its cell and its flame is thin, so a cell of it radiates about a third of a black body at the fire's heat.
pub const FLAME_EPS: f64 = 0.3;
/// The share of a wood fire's heat release that leaves as radiation (SFPE Handbook, Tewarson: about 0.3 for wood and
/// most solid fuels; the rest rises with the hot gas). An open furnace's flame radiates no more than this share of its
/// `hrr`: the campfire's 40 kW sends out 12 kW (at `FLAME_EPS` its cell at 600 C sent out 50 kW, ADR 0471).
pub const RADIANT_FRACTION: f64 = 0.3;
/// The faces of a flame's cell standing on the ground that radiate, m2 (its top and four sides).
pub const FLAME_AREA: f64 = 5.0;
/// Where a standing ape's felt temperature is taken, m over its feet (ADR 0471): the body's middle, ISO 7726's and
/// ASHRAE 55's 1.1 m for a standing person (the abdomen), not the eye's 1.6 m: a fire on the ground warms the trunk and
/// legs, which a point at the head sees at half the flux.
pub const FELT_AT: f64 = 1.1;
/// The cells one ray looks at, at most (48 m across the grid's three axes takes up to 83).
pub const RAY_CELLS: u64 = 96;
/// The cells the client's rays look at in one frame, at most (`World::march`): a full set takes a few dozen frames.
pub const FRAME_PROBES: u64 = 400;

/// Sunlight at the home's distance from the sun, W/m2 (the air model's `bake::air::Params::s0`, the solar constant).
pub const S0: f64 = 1361.0;
/// The Bond albedo of an airless body's dust (the Moon's, 0.12) and its emissivity (lunar regolith, 0.95).
pub const DUST_ALBEDO: f64 = crate::regolith::ALBEDO;
pub const DUST_EPS: f64 = crate::regolith::EPS;
/// The dust's night, K, only for the few frames before its body's day is solved (`regolith::cycle`, on a worker):
/// the Moon's equatorial dawn, Diviner's about 95 K.
pub const DUST_NIGHT_K: f64 = 95.0;

/// A body's dust at one moment (`World::dust`): the sun's direction in the body's frame, which way the hour turns
/// (+1 or -1), the sunlight, W/m2, and its regolith's day once solved (`regolith::Cycle`; before it, the bare balance
/// over `DUST_NIGHT_K`).
#[derive(Clone)]
pub struct Dust {
    pub to_sun: DVec3,
    pub sign: f64,
    pub s: f64,
    pub cycle: Option<std::sync::Arc<crate::regolith::Cycle>>,
}

impl Dust {
    /// The dust's temperature on the top of the column over unit direction `up` (the body's frame), C: its day at the
    /// column's latitude from the sun's path and its hour from local noon (`World::dust_temp`).
    pub fn at(&self, up: DVec3) -> f64 {
        let d = self.to_sun;
        let hour = (d.x * up.y - d.y * up.x).atan2_same(d.x * up.x + d.y * up.y);
        let lat = up.z.clamp(-1.0, 1.0).asin_same() - d.z.clamp(-1.0, 1.0).asin_same();
        match &self.cycle {
            Some(c) => c.at(lat, hour * self.sign) - 273.15,
            None => ((1.0 - DUST_ALBEDO) * self.s * up.dot(d).max(0.0) / (DUST_EPS * SIGMA) + DUST_NIGHT_K.powi_same(4)).powf_same(0.25) - 273.15,
        }
    }

    /// `at`'s mean over a whole day at the column over `up`, C, by 48 hours of it: the sun turns about the axis, so every hour
    /// is at one latitude under one sunlight (the sun found again for each hour was 6 us a cell of a melted Luna).
    pub fn mean(&self, up: DVec3) -> f64 {
        const N: usize = 48;
        let turn = |k: usize| std::f64::consts::TAU * k as f64 / N as f64;
        let sum: f64 = match &self.cycle {
            Some(c) => {
                let d = self.to_sun;
                let hour = (d.x * up.y - d.y * up.x).atan2_same(d.x * up.x + d.y * up.y) * self.sign;
                let lat = up.z.clamp(-1.0, 1.0).asin_same() - d.z.clamp(-1.0, 1.0).asin_same();
                (0..N).map(|k| c.at(lat, hour + turn(k)) - 273.15).sum()
            }
            None => (0..N).map(|k| Dust { to_sun: turn_z(turn(k)) * self.to_sun, sign: self.sign, s: self.s, cycle: None }.at(up)).sum(),
        };
        sum / N as f64
    }
}

/// A column as the felt temperature's rays read it, kept for a march: its ground's height (`World::column_height`) and,
/// once a ray asks, its generated water and other fluids (`Ground::generated`, `generated_other`).
struct Column {
    h: f64,
    gen: Option<((i64, i64), Vec<(i64, i64, i64, u8)>)>,
}

/// What a cell is to a felt temperature's ray (`World::seen`).
#[derive(Clone, Copy)]
enum Seen {
    Glow(f64, f64),
    Wall,
    Through,
}

/// The temperature felt at a point, C: the air there, the mean radiant temperature, and the operative temperature
/// of the two (`operative`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Felt {
    pub air: f64,
    pub mrt: f64,
    pub temp: f64,
}

/// A set of rays marched from an eye, whole or begun (`World::march`): how many, the sum of the emissivities of the
/// hot surfaces they met and of each emissivity times its temperature^4 (kelvin), and the cells looked at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rays {
    pub done: usize,
    pub eps: f64,
    pub eps_t4: f64,
    pub probes: u64,
}

impl Rays {
    /// The mean radiant temperature, C, of a whole set in surroundings at `surr` C (ISO 7726, a globe's): each ray is
    /// 1/N of the sphere's view, so T_mrt^4 = T_s^4 + (1/N) sum over hits of eps (T_hit^4 - T_s^4). A ray that meets
    /// a solid block or nothing sees the surroundings. View factors, what hides what, a hemisphere's 0.5 and a sum
    /// at or under 1 all follow from the count.
    pub fn mrt(&self, surr: f64) -> f64 {
        let ts4 = (surr + 273.15).powi_same(4);
        let n = RAYS as f64;
        (ts4 * (1.0 - self.eps / n) + self.eps_t4 / n).max(0.0).powf_same(0.25) - 273.15
    }
}

/// Ray k's direction: a Fibonacci lattice over the sphere, fixed in the world's frame (a still eye's value is
/// still).
pub fn ray_dir(k: usize) -> DVec3 {
    let z = 1.0 - (2.0 * k as f64 + 1.0) / RAYS as f64;
    let r = (1.0 - z * z).max(0.0).sqrt();
    let a = k as f64 * PI * (3.0 - 5f64.sqrt());
    DVec3::new(r * a.cos_same(), r * a.sin_same(), z)
}

/// The operative temperature, C, in air at `surr` C with mean radiant temperature `mrt` C, `air`: whether there is
/// air to carry heat by convection: (h_c T_air + h_r T_mrt) / (h_c + h_r), h_r = 4 eps sigma T_m^3 at the mean of the
/// two (kelvin), h_c `H_C` with air and 0 without (then it is the mean radiant temperature).
pub fn operative(surr: f64, air: bool, mrt: f64) -> Felt {
    let (ts, tm) = (surr + 273.15, mrt + 273.15);
    let hr = 4.0 * SKIN_EPS * SIGMA * ((tm + ts) / 2.0).powi_same(3);
    let hc = if air { H_C } else { 0.0 };
    let temp = (hc * ts + hr * tm) / (hc + hr);
    // (+ 0.0: no "-0.00" in the JSON)
    Felt { air: surr, mrt: mrt + 0.0, temp: temp - 273.15 + 0.0 }
}

/// The emissivity a flame's cell at t C is seen with so that it sends out no more than `RADIANT_FRACTION` of its heat
/// release `hrr` W over `FLAME_AREA`, at most `FLAME_EPS`.
fn flame_eps(t: f64, hrr: f64) -> f64 {
    (RADIANT_FRACTION * hrr / (SIGMA * (t + 273.15).powi_same(4) * FLAME_AREA)).min(FLAME_EPS)
}

/// A lit furnace's flame as the rays see it, C and emissivity: an open one's at its top; none for one that burns
/// nothing (`hrr` 0, driven or electric), which would be a glow of no light hiding what is behind it.
fn furnace_flame(f: &crate::recipes::FurnaceDef) -> Option<(f64, f64)> {
    let t = f.top as f64;
    Some((t, flame_eps(t, f.hrr))).filter(|x| f.open && x.1 > 0.0)
}

/// Whether grid point g lies by a corner of a face `n` columns wide, within a twelfth of it both ways: there the warped grid
/// bends, a `LEG`'s middle up to 1.6 columns off the straight line between its ends (0.04 past it).
fn bent(n: i32, g: DVec3) -> bool {
    let (n, by) = (n as f64, n as f64 / 12.0);
    g.x.min(n - g.x) < by && g.y.min(n - g.y) < by
}

impl World {
    /// The temperature felt at world point p (an eye), its rays all marched at once (`felt_of`), for a run's last line,
    /// a bot's report and tests. `live`: the weather's air there (the server's `Air`), None for the baked climate's.
    pub fn felt(&self, p: DVec3, live: Option<f64>) -> Felt {
        let mut r = Rays::default();
        self.march(p, &mut r, u64::MAX);
        self.felt_of(p, live, &r)
    }

    /// The felt temperature at p from a set of rays marched from about there (none met: the air's). In a glowing
    /// fluid (lava) it is the fluid's own temperature, not its crust's. Else the air: `Ground::air` at p's cell (above
    /// ground the live air; under it the rock's blended in with depth); on a body without air the surroundings are the
    /// ground's temperature at the surface under p (`rest_heat` at the column's top cell; `liquid::AMBIENT` without a
    /// map) and the felt temperature is the mean radiant one.
    pub fn felt_of(&self, p: DVec3, live: Option<f64>, r: &Rays) -> Felt {
        let (bi, _, g) = self.grid_at(p);
        let b = &self.bodies[bi];
        if let Some(air) = self.deep_at(p) {
            return Felt { air: air.t, mrt: air.t, temp: air.t };
        }
        if b.gas || !self.loaded(bi) {
            let air = live.unwrap_or(crate::liquid::AMBIENT as f64);
            return Felt { air, mrt: air, temp: air };
        }
        let cell = self.block_at(p);
        if let Some(k) = self.fluid_at(p).filter(|&k| crate::fluids::FLUIDS.now().get(k).glows()) {
            let t = self.fluid_temp(cell, k, live);
            return Felt { air: t, mrt: t, temp: t };
        }
        if let Some(t) = self.room_air(cell) {
            return Felt { air: t, mrt: t, temp: t };
        }
        // (the air over lava the near gas warmed, ADR 0257, by `air_in`)
        let air = self.air_in(cell, g.z, live);
        operative(air, b.air, r.mrt(air))
    }

    /// Marches set r's next rays from p, whole rays only, while the cells looked at in this call stay within
    /// `budget` (`FRAME_PROBES` a frame for the client, `u64::MAX` for all at once).
    pub fn march(&self, p: DVec3, r: &mut Rays, budget: u64) {
        let bi = self.nearest(p);
        if self.bodies[bi].gas || !self.loaded(bi) {
            r.done = RAYS;
            return;
        }
        let g = self.ground();
        let rows = crate::fluids::FLUIDS.now();
        let start = r.probes;
        // each column's ground and generated fluid, worked out once a call: the rays cross the same columns
        let mut seen = FxMap::default();
        while r.done < RAYS && (r.probes - start).saturating_add(RAY_CELLS) <= budget {
            if let Some((t, eps)) = self.ray(&g, rows, p, ray_dir(r.done), &mut r.probes, Some(&mut seen), Some(bi)) {
                r.eps += eps;
                r.eps_t4 += eps * (t + 273.15).powi_same(4);
            }
            r.done += 1;
        }
    }

    /// What one ray from p along dir meets within `RAY_REACH`: the temperature (C) and emissivity of the first
    /// glowing fluid's surface, or None (a solid, opaque block first, or nothing). Cell to cell: the grid is taken as
    /// straight over a centimetre to find the nearest wall the ray crosses, so each cell is looked at once. Water,
    /// glass, leaves and plants let it through.
    /// shortcut: a wall blocks all radiant heat and passes none by conduction, until blocks' rows carry conductivity,
    /// heat capacity and emissivity.
    /// In body `bi`'s grid, the one nearest its start (None asks `nearest` at each step: the reference).
    #[allow(clippy::too_many_arguments)]
    fn ray(&self, g: &Solid<'_>, rows: &crate::fluids::Fluids, p: DVec3, dir: DVec3, probes: &mut u64, mut seen: Option<&mut FxMap<Col, Column>>, bi: Option<usize>) -> Option<(f64, f64)> {
        let place = |t: f64| self.grid_in(bi.unwrap_or_else(|| self.nearest(p + dir * t)), p + dir * t);
        // placing a point is the dear part, and over a leg the grid is straight to some hundredths of a column: only the
        // legs' ends are placed, but over a face's edge, by a cube corner, where the grid bends (`bent`), and within 64 m of
        // a body's middle (the reference places all)
        let first = place(0.0);
        let all = bi.is_none_or(|b| (p - self.bodies[b].centre).length() < 64.0 || bent(self.bodies[b].n, first.2));
        let mut leg = (0, first, if all { first } else { place(LEG) });
        let mut grid_at = |t: f64| {
            if all {
                return place(t);
            }
            let k = (t / LEG) as u32;
            if k != leg.0 {
                let from = if k == leg.0 + 1 { leg.2 } else { place(k as f64 * LEG) };
                leg = (k, from, place((k + 1) as f64 * LEG));
            }
            let (_, (b, f, from), (_, to_f, to)) = leg;
            if f == to_f { (b, f, from.lerp(to, t / LEG - k as f64)) } else { place(t) }
        };
        let mut here = first;
        let mut cell = self.block_of(here);
        let (mut t, mut looked, mut steps) = (0.0, 0, 0);
        while t < RAY_REACH && looked < RAY_CELLS && steps < 4 * RAY_CELLS {
            steps += 1;
            let (_, f0, g0) = here;
            let (_, f1, g1) = grid_at(t + 0.01);
            let wall = if f0 == f1 {
                let d = (g1 - g0) / 0.01;
                let exit = |g: f64, d: f64| if d > 1e-9 { (g.floor() + 1.0 - g) / d } else if d < -1e-9 { (g - g.floor()) / -d } else { f64::INFINITY };
                exit(g0.x, d.x).min(exit(g0.y, d.y)).min(exit(g0.z, d.z)).clamp(0.0, 2.0)
            } else {
                0.0
            };
            t += wall + 1e-3;
            here = grid_at(t);
            let next = self.block_of(here);
            if next == cell {
                continue;
            }
            cell = next;
            looked += 1;
            *probes += 1;
            match self.seen(g, rows, cell, seen.as_deref_mut()) {
                Seen::Glow(t, eps) => return Some((t, eps)),
                Seen::Wall => return None,
                Seen::Through => {}
            }
        }
        None
    }

    /// What cell b is to a ray of `ray`: a glow (a flame's or a glowing fluid's surface, C and emissivity), a wall (a
    /// solid, opaque block) or nothing to it. With `cols`, its column's ground and generated fluid kept there (or
    /// worked out and kept); without, `World::block` and `Liquids::kind_at` asked (the reference).
    fn seen(&self, g: &Solid<'_>, rows: &crate::fluids::Fluids, cell: Block, cols: Option<&mut FxMap<Col, Column>>) -> Seen {
        let c = World::col(cell);
        let col = cols.map(|cols| cols.entry(c).or_insert_with(|| Column { h: self.column_height(cell), gen: None }));
        let m = match &col {
            // `block`, its column's height kept
            Some(col) => if self.bodies[cell.body as usize].gas || !self.loaded(cell.body as usize) { AIR } else { self.edit(cell).unwrap_or_else(|| self.generated_under(cell, col.h)) },
            None => self.block(cell),
        };
        // a burning open fire's flame (ADR 0251), at its furnace's top heat
        if let Some((t, eps)) = self.flame_heat(cell, m) {
            return Seen::Glow(t, eps);
        }
        // a burning cell's flame (fire that spreads, ADR 0286)
        if let Some(t) = BLOCKS.get(m).map(|d| d.radiates).filter(|&t| t > 0.0) {
            return Seen::Glow(t as f64, FLAME_EPS);
        }
        if BLOCKS.solid(m) {
            return if BLOCKS.opaque(m) { Seen::Wall } else { Seen::Through };
        }
        // (any fluid in the cell: the bottom of it, so a cell part full counts; `kind_at`, its column's generated
        // fluid kept)
        let layer = cell.pos.z as f64 + 0.05;
        let k = match col {
            Some(col) if !self.water.is_stored(c) => {
                let (gen, other) = col.gen.get_or_insert_with(|| (g.generated(c), g.generated_other(c)));
                crate::liquid::generated_kind(layer, *gen, other)
            }
            _ => self.water.kind_at(g, c, layer),
        };
        let Some(k) = k else { return Seen::Through };
        let row = rows.get(k);
        if !row.glows() {
            return Seen::Through;
        }
        let heat = row.heat.as_ref();
        let temp = heat.filter(|h| h.surface != 0.0).map_or_else(|| self.fluid_temp(cell, k, None), |h| h.surface as f64);
        Seen::Glow(temp, heat.map_or(0.95, |h| h.emissivity as f64))
    }

    /// `march` with every cell worked out anew for each ray: the reference the kept cells are held to.
    #[cfg(test)]
    fn march_ref(&self, p: DVec3, r: &mut Rays, budget: u64) {
        let g = self.ground();
        let rows = crate::fluids::FLUIDS.now();
        let start = r.probes;
        while r.done < RAYS && (r.probes - start).saturating_add(RAY_CELLS) <= budget {
            if let Some((t, eps)) = self.ray(&g, rows, p, ray_dir(r.done), &mut r.probes, None, None) {
                r.eps += eps;
                r.eps_t4 += eps * (t + 273.15).powi_same(4);
            }
            r.done += 1;
        }
    }

    /// The heat of the air a habitat air unit holds in cell b, C, on a body with none of its own ([draft]): the only warm air there is there.
    fn room_air(&self, b: Block) -> Option<f64> {
        (!self.bodies[b.body as usize].air).then(|| self.warm_air.get(&b)).flatten().map(|t| *t as f64)
    }

    /// The air in cell b at layer z, C (`felt`'s air without the radiant heat).
    fn air_in(&self, b: Block, z: f64, live: Option<f64>) -> f64 {
        let body = &self.bodies[b.body as usize];
        if let Some(t) = self.room_air(b) {
            return t;
        }
        if !body.air {
            let first = body.first_air(body.col_height(b.face, b.pos.x, b.pos.y));
            // under the dust with something over it (a lava tube, a roofed base) the rock's own steady heat, not the
            // surface's swing; an open pit's floor is the sun's
            if self.in_ground(b) && (b.pos.z + 1..=first).any(|z| BLOCKS.solid(self.block(Block { pos: IVec3::new(b.pos.x, b.pos.y, z), ..b }))) {
                return self.ground_heat(b);
            }
            let top = first as f64 - 0.5;
            let sun = self.dust_temp(b, 0.0);
            // a live crater's lake where it is hotter: `rest_heat`'s own case, where it differs from the map's rock
            // (or the no-map default). A map's climate is never maxed in, so it puts no floor under the dust's night
            let rest = body.rest_heat(b.face, b.pos.x, b.pos.y, top);
            let lake = rest != body.heat(b.face, b.pos.x, b.pos.y, top).unwrap_or(crate::liquid::AMBIENT);
            return if lake { sun.max(rest as f64) } else { sun };
        }
        // deep under a blazing planet the rock's own heat, not the scorched air's
        if self.sheltered(b) {
            return self.ground_heat(b);
        }
        // the near gas's warm air over lava, where the server sent it (ADR 0257)
        if let Some(&t) = self.warm_air.get(&b) {
            return t as f64;
        }
        let f = move |_: Col, _: f64| live;
        let mut g = self.ground();
        g.air = Some(Air { sky: &self.sky, t: self.time, temp: Some(&f), humid: None });
        g.air(World::col(b), z).0
    }

    /// Whether cell b is a deep shelter on a planet still blazing from a melt: `SAFE_M` under the ground, with a roof over it.
    /// shortcut: any block over it in its column is a roof, a stair beside it lets nothing in; ask the near gas for the
    /// way out when doors should matter.
    pub fn sheltered(&self, b: Block) -> bool {
        let body = &self.bodies[b.body as usize];
        if body.blaze() <= 0.0 {
            return false;
        }
        // (a niche in the monolith's side is open)
        let first = body.first_air(body.rock_top(b.face, b.pos.x, b.pos.y, body.col_height(b.face, b.pos.x, b.pos.y)));
        b.pos.z + SAFE_M <= first && (b.pos.z + 1..=first).any(|z| BLOCKS.solid(self.block(Block { pos: IVec3::new(b.pos.x, b.pos.y, z), ..b })))
    }

    /// The dust's temperature on the top of column b of a body without air, C, its sun turned `turn` radians on
    /// about the body's spin axis (+z) from now: its regolith's day (`regolith::Cycle`, ADR 0252) at the column's
    /// latitude from the sun's path and its hour from local noon, under S, the solar constant over the square of the
    /// distance in the home's, and the body's solar day (from its pose a minute on) at the world's heat pace.
    /// shortcut: the open sky's sun (a hill's or a wall's shade and Terra over the sun are not asked) and the sun's
    /// declination taken off the latitude (`Cycle` crosses the equator: a body with little tilt, Luna's).
    fn dust_temp(&self, b: Block, turn: f64) -> f64 {
        self.dust_temp_wait(b, turn, false)
    }
    /// `dust_temp`, its body's day solved here if it is not yet (`wait`; tests).
    pub(crate) fn dust_temp_wait(&self, b: Block, turn: f64, wait: bool) -> f64 {
        let bi = b.body as usize;
        self.dust(bi, turn, wait).at(self.bodies[bi].dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5))
    }

    /// Every body without air's sun now, for `Solid::suns`: its direction in the body's frame and S, W/m2 (as `dust`'s);
    /// None for a body with air, a gas body, or one not loaded.
    pub fn suns(&self) -> Vec<Option<(DVec3, f64)>> {
        let sun = self.sky.sun(self.time);
        let home = (self.pose(0, self.time).centre - sun).length();
        (0..self.bodies.len())
            .map(|bi| {
                let b = &self.bodies[bi];
                (!b.air && !b.gas && self.loaded(bi)).then(|| {
                    let pose = self.pose(bi, self.time);
                    let to = pose.rot.inverse() * (sun - pose.centre);
                    (to.normalize(), S0 * (home / to.length()).powi_same(2))
                })
            })
            .collect()
    }

    /// Body bi's dust now (its sun turned `turn` on), for `Dust::at` over any column: the map's heat mode on a body
    /// without air (bugs/2026-11-28_22-41-54) asks it of every texel, on a worker.
    pub fn dust(&self, bi: usize, turn: f64, wait: bool) -> Dust {
        let sun_at = |t: f64| {
            let (pose, sun) = (self.pose(bi, t), self.sky.sun(t));
            turn_z(turn) * (pose.rot.inverse() * (sun - pose.centre))
        };
        let to_sun = sun_at(self.time);
        let sun = self.sky.sun(self.time);
        let s = S0 * ((self.pose(0, self.time).centre - sun).length() / to_sun.length()).powi_same(2);
        // how fast the hour turns (a minute on): the sun's longitude's change, the same under every column
        let lon = |d: DVec3| d.y.atan2_same(d.x);
        let turned = (lon(to_sun) - lon(sun_at(self.time + 60.0)) + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        let day = std::f64::consts::TAU / (turned.abs() / 60.0).max(1e-12);
        // (one that tumbles has no steady day: its spin's, or a table would be solved anew every hour)
        let day = if self.bodies[bi].tumble.is_some() { self.bodies[bi].day.abs() } else { day };
        use crate::interior::{HEAT_PACE, LIGHT};
        Dust { to_sun: to_sun.normalize(), sign: turned.signum(), s, cycle: crate::regolith::cycle(bi, s, day * HEAT_PACE * LIGHT, wait) }
    }

    /// The rock's temperature in cell b, C: `Body::rest_heat`; on a body without air or a map's rock heat, the dust's
    /// mean over a whole day at the column (`dust_temp`): the rest state the heat conducted down from the top
    /// reaches under the day's swing.
    /// shortcut: no geotherm under it, a few K over the first kilometre on Luna.
    fn ground_heat(&self, b: Block) -> f64 {
        let body = &self.bodies[b.body as usize];
        let z = b.pos.z as f64 + 0.5;
        if body.air || body.heat(b.face, b.pos.x, b.pos.y, z).is_some() {
            return body.rest_heat(b.face, b.pos.x, b.pos.y, z) as f64;
        }
        self.dust(b.body as usize, 0.0, false).mean(body.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5))
    }

    /// Whether rain or snow falling at world point p boils off (ADR 0205, hot ground): p is in a
    /// glowing fluid (lava, stored or generated) or over lava lying on the open ground of its column, so none lands
    /// on lava, or anywhere over a live crater's lake, however high, so none falls through the hot air over it.
    /// The lake by the lava that is there now, at its
    /// surface's level in p's column (none where it was built over or is gone), and by p's distance from the
    /// crater's middle (so over a face's seam too).
    /// shortcut: lava alone; rock near a chamber reads over 100 C at its top cell while the air on it is cool, so
    /// the ground's own heat is not asked until the heat field takes the surface as a boundary (`volcano::BARE`).
    pub fn boils_rain(&self, p: DVec3) -> bool {
        let bi = self.block_at(p).body as usize;
        let b = &self.bodies[bi];
        let d = (p - b.centre).normalize();
        let glows = |q: DVec3| self.fluid_at(q).is_some_and(|k| crate::fluids::FLUIDS.now().get(k).glows());
        // a live crater's lake: by the lava there now at its surface's level, whatever lies under a roof built on it
        let near = |k: &&Crater| k.lake.is_some() && (d - k.top.normalize()).length() * k.top.length() < k.v.crater as f64 + 1.0;
        if let Some(k) = b.craters().iter().find(near) {
            let lake = k.lake.expect("found with one");
            let at = b.centre + d * b.layer_r(lake as f64 - 0.5);
            // (a lid laid on the lake's surface, in the cell over it, keeps the rain off too)
            let over = b.centre + d * b.layer_r(lake as f64 + 0.5);
            return glows(p) || (!BLOCKS.solid(self.block(self.block_at(over))) && !BLOCKS.solid(self.block(self.block_at(at))) && glows(at));
        }
        // elsewhere: in lava, or over lava lying on the ground of p's column (a drop made high over it is not yet
        // in the lava it will land in). shortcut: the ground as `air_over_ground` finds it from the terrain up, so
        // lava under a roof someone built keeps the rain off the roof; from the sky down when roofs over lava are built
        glows(p) || glows(b.centre + d * (b.layer_r(self.air_over_ground(bi, d).pos.z as f64) + 0.02))
    }

    /// The fluid at world point p, if p is in one (stored, or as generation gives it).
    pub fn fluid_at(&self, p: DVec3) -> Option<u8> {
        let (_, _, g) = self.grid_at(p);
        self.water.kind_at(&self.ground(), World::col(self.block_at(p)), g.z)
    }

    /// Whether cell b lies in the ground as generated under its top cell: the top cell, in the sun and the wind,
    /// reads the air over it, not the rock's year-round mean.
    fn in_ground(&self, b: Block) -> bool {
        let body = &self.bodies[b.body as usize];
        b.pos.z < body.first_air(body.col_height(b.face, b.pos.x, b.pos.y)) - 1
    }

    /// The heat of the flame on cell b holding block m, C, while it burns (`World::fires`): an open fire's furnace top
    /// (ADR 0251), or a spreading fire cell's (it keeps its block, ADR 0286); a closed furnace none. Its emissivity is
    /// the open furnace's, at most `RADIANT_FRACTION` of `hrr` over `FLAME_AREA`.
    fn flame_heat(&self, b: Block, m: u16) -> Option<(f64, f64)> {
        if self.fires.is_empty() || !self.fires.contains(&b) {
            return None;
        }
        match crate::recipes::RECIPES.furnace(m) {
            Some(f) => furnace_flame(f),
            None => {
                let t = BLOCKS.get(crate::fire::id()).map_or(800.0, |d| d.radiates as f64);
                Some((t, flame_eps(t, crate::fire::HRR)))
            }
        }
    }

    /// The place's own temperature at cell b, C: in the ground the rock's (`ground_heat`), over it the air's.
    pub fn rest_temp(&self, b: Block, live: Option<f64>) -> f64 {
        if let Some(t) = self.room_air(b) {
            return t;
        }
        if self.in_ground(b) { self.ground_heat(b) } else { self.air_in(b, b.pos.z as f64 + 0.5, live) }
    }

    /// The temperature of the block in cell b, C (the look-at panel): its flame's while it burns (`flame_heat`); in the ground the rock's (`Body::rest_heat`:
    /// the geotherm, a volcano's heat; `ground_heat`), over it the air's there; a fluid's frozen block (ice) at most
    /// its freeze point.
    pub fn block_temp(&self, b: Block, live: Option<f64>) -> f64 {
        let m = self.block(b);
        if let Some((t, _)) = self.flame_heat(b, m) {
            return t;
        }
        let hot = self.dev_hot.get(&b).copied();
        // a hot block is at its own heat, until the server's heat map holds it (ADR 0436: one that cools)
        if let Some(d) = BLOCKS.get(m).filter(|d| d.radiates > 0.0 && (d.cools.is_none() || hot.is_none())) {
            return d.radiates as f64;
        }
        // what the server's heat map holds over the place's rest, as the server told it
        let t = self.rest_temp(b, live) + hot.unwrap_or(0.0) as f64;
        let freeze = crate::fluids::FLUIDS.now().rows.iter().filter_map(|r| r.freeze.as_ref()).find(|f| BLOCKS.id(&f.into) == m).map(|f| f.at as f64);
        freeze.map_or(t, |f| t.min(f))
    }

    /// The temperature of fluid `kind` in cell b, C (the look-at panel): its node's heat where the world keeps it
    /// (the server's); water by the place (the rock's in the ground, else the air's), not under its freeze point; a
    /// generated fluid by `rest_heat` (a crater's lake its chamber's heat); other stored fluid its row's pour heat.
    pub fn fluid_temp(&self, b: Block, kind: u8, live: Option<f64>) -> f64 {
        let c = World::col(b);
        if let Some(t) = self.water.temp_at(c, b.pos.z) {
            return t;
        }
        let row = crate::fluids::FLUIDS.now().get(kind).clone();
        let body = &self.bodies[b.body as usize];
        if kind == crate::fluids::WATER {
            let t = if self.in_ground(b) { self.ground_heat(b) } else { self.air_in(b, b.pos.z as f64 + 0.5, live) };
            return row.freeze.as_ref().map_or(t, |f| t.max(f.at as f64));
        }
        if self.water.column(c).is_none() {
            return body.rest_heat(b.face, b.pos.x, b.pos.y, b.pos.z as f64 + 0.5) as f64;
        }
        // shortcut: a client holds no node's heat (the server's simulation does): the row's pour heat
        row.heat.as_ref().map_or(crate::liquid::AMBIENT, |h| h.pour) as f64
    }

    /// How deep fluid `kind` is under its surface over cell b, m: down from the surface to the first cell without
    /// it, 64 cells at most. None for a generated fluid other than water (a crater's lake runs on down its conduit).
    pub fn fluid_depth(&self, b: Block, kind: u8) -> Option<f64> {
        let body = &self.bodies[b.body as usize];
        let c = World::col(b);
        if kind != crate::fluids::WATER && self.water.column(c).is_none() {
            return None;
        }
        let g = self.ground();
        let Some((top, _)) = self.water.fluid_surface_at(&g, c, b.pos.z as f64 + 0.5) else { return Some(0.0) };
        let mut z = b.pos.z;
        while z > 0 && b.pos.z - z < 64 && self.water.kind_at(&g, c, z as f64 - 0.5) == Some(kind) {
            z -= 1;
        }
        Some(body.layer_r(top) - body.layer_r(z as f64))
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    /// The rays see a hot disk by its solid angle (the patch law, ISO 7726's globe: F = Omega / 4 pi, for a disk of
    /// radius R at h, (1 - h / sqrt(h^2 + R^2)) / 2): the share of the 384 directions that meet it, facing any way, is
    /// within 5 rays of that (the lattice is even to about 1 % of the view: 135 rays where 131.3 are owed is the worst
    /// here, a disk round the X axis); a whole half space is 192 within 3. (A square metre at 10 m is 1 / (4 pi 100)
    /// of the view, a third of one ray: one patch is not a test of rays, a disk is.)
    #[test]
    fn the_rays_see_a_disk_by_its_solid_angle() {
        let n = RAYS as f64;
        for up in [DVec3::X, DVec3::Y, DVec3::Z, DVec3::ONE.normalize(), DVec3::new(-0.3, 0.8, 0.52).normalize()] {
            let half = (0..RAYS).filter(|&k| ray_dir(k).dot(up) < 0.0).count();
            assert!(half.abs_diff(RAYS / 2) <= 3, "{up}: {half}");
            for (h, r) in [(1.0, 1.0), (1.0, 3.0), (2.0, 10.0), (3.0, 1.5), (0.5, 50.0)] {
                let hits = (0..RAYS)
                    .filter(|&k| {
                        let d = ray_dir(k);
                        let c = -d.dot(up);
                        c > 0.0 && (d * (h / c) + up * h).length() <= r
                    })
                    .count() as f64;
                let want = (1.0 - h / (h * h + r * r).sqrt()) / 2.0;
                assert!((hits / n - want).abs() <= 5.0 / n,"{up}, h {h} r {r}: {hits} rays, {} by hand", want * n);
            }
        }
    }

    /// The mean radiant and operative temperatures by hand (ASHRAE 55): half the rays meeting lava's crust at 375 C,
    /// eps 0.95, in air at 15 C: T_mrt^4 = 288.15^4 + 0.5 x 0.95 x (648.15^4 - 288.15^4), 270.649 C; h_r = 4 x 0.95 sigma
    /// T_m^3 at the mean of T_mrt and the air's, felt (3.1 T_air + h_r T_mrt) / (3.1 + h_r) = 228.062 C. All of them:
    /// 367.070 and 322.796 C, under the crust's 375; without air felt is the mean radiant. None: the air's.
    #[test]
    fn the_mean_radiant_and_operative_temperatures_by_hand() {
        let set = |hits: usize| Rays { done: RAYS, eps: 0.95 * hits as f64, eps_t4: 0.95 * hits as f64 * 648.15f64.powi(4), probes: 0 };
        let (half, all) = (set(RAYS / 2), set(RAYS));
        assert!(near(half.mrt(15.0), 270.649, 0.005) && near(operative(15.0, true, half.mrt(15.0)).temp, 228.062, 0.005), "{}", half.mrt(15.0));
        assert!(near(all.mrt(15.0), 367.070, 0.005) && near(operative(15.0, true, all.mrt(15.0)).temp, 322.796, 0.005));
        assert!(near(operative(15.0, false, all.mrt(15.0)).temp, 367.070, 0.005));
        assert!(all.mrt(15.0) < 375.0);
        assert!(near(set(0).mrt(15.0), 15.0, 1e-9) && near(operative(15.0, true, 15.0).temp, 15.0, 1e-9));
    }

    /// The client's rays (`march`, `FRAME_PROBES` a frame) at a lava lake's edge and in the open look at no more
    /// cells in a frame than the cap, finish a set in under 100 frames, and give what one march of all of them gives.
    #[test]
    fn the_client_marches_a_set_in_frames_under_the_cap() {
        let w = volcano_world();
        let b = &w.bodies[0];
        let c = b.craters().iter().find(|c| c.lake.is_some()).expect("a lake").clone();
        let ej = c.at.1 as i32;
        let edge = c.lake_cols.iter().filter(|q| q.1 == ej).map(|q| q.0).max().unwrap() + 1;
        let up = b.dir(c.face as usize, edge as f64 + 0.5, ej as f64 + 0.5);
        let shore = b.centre + up * (b.layer_r(b.first_air(b.col_height(c.face, edge, ej)) as f64) + 1.6);
        let open = b.centre + b.spawn * (b.height(b.spawn) + 1.6);
        for p in [shore, open] {
            let mut r = Rays::default();
            let (mut frames, mut most) = (0, 0);
            while r.done < RAYS {
                let before = r.probes;
                w.march(p, &mut r, FRAME_PROBES);
                most = most.max(r.probes - before);
                frames += 1;
            }
            let mut all = Rays::default();
            w.march(p, &mut all, u64::MAX);
            eprintln!("a set of rays: {frames} frames, at most {most} cells a frame, {} in all, {} of 384 met lava", r.probes, r.eps / 0.95);
            assert!(most <= FRAME_PROBES && frames < 100, "{frames} frames, {most} a frame");
            assert_eq!(r, all);
        }
    }


    /// The cells a march keeps for its rays give the reference's sets: on a live crater's lava shore (rays
    /// that meet lava) and on open ground, whole and a frame's budget at a time.
    #[test]
    fn the_kept_cells_give_the_reference_rays() {
        let w = volcano_world();
        let b = &w.bodies[0];
        let c = b.craters().iter().find(|c| c.lake.is_some()).expect("a lake").clone();
        let ej = c.at.1 as i32;
        let edge = c.lake_cols.iter().filter(|q| q.1 == ej).map(|q| q.0).max().unwrap() + 1;
        let up = b.dir(c.face as usize, edge as f64 + 0.5, ej as f64 + 0.5);
        let shore = b.centre + up * (b.layer_r(b.first_air(b.col_height(c.face, edge, ej)) as f64) + 1.6);
        let open = b.centre + b.spawn * (b.height(b.spawn) + 1.6);
        for p in [shore, open] {
            for budget in [u64::MAX, FRAME_PROBES] {
                same_rays(&w, p, budget);
            }
            let mut r = Rays::default();
            w.march(p, &mut r, u64::MAX);
            eprintln!("{} of 384 rays met a glow, {} cells looked at", r.eps.signum() as i32 * (r.eps / 0.95).round() as i32, r.probes);
        }
    }

    /// A march's rays read their start's body's grid and give the reference's
    /// sets (`nearest` asked at every step).
    #[test]
    fn rays_in_one_bodys_grid_give_the_reference_rays() {
        let w = volcano_world();
        let b = &w.bodies[0];
        let p = b.centre + b.spawn * (b.height(b.spawn) + 1.6);
        same_rays(&w, p, FRAME_PROBES);
    }

    /// Where `ray` takes its legs as straight, a leg's middle is within 0.04 of a column of where the grid has it, on every
    /// size of body; by a corner it is not.
    #[test]
    fn a_leg_is_straight_but_by_a_corner() {
        for n in [768, 3328, 6144, 12288] {
            let w = World::with_grid(n, crate::bodies::moon_columns(n), 1, None, None, 1.0, 0);
            let b = &w.bodies[0];
            let half = n as f64 / 2.0;
            // (0 straight, 1 bent)
            let mut worst = [0.0f64; 2];
            for k in 0..100_000u32 {
                let r = |s: u32| (k.wrapping_mul(s) >> 8) as f64 / (1u32 << 24) as f64;
                // (denser towards the corner)
                let (i, j) = (half.powf(r(2_654_435_761)), half.powf(r(1_597_334_677)));
                let (p, d) = (b.centre + b.dir(0, i, j) * b.radius, ray_dir((k % RAYS as u32) as usize));
                let [a, m, z] = [0.0, LEG / 2.0, LEG].map(|t| w.grid_in(0, p + d * t));
                if a.1 == z.1 && a.1 == m.1 {
                    let at = &mut worst[bent(b.n, a.2) as usize];
                    *at = at.max((a.2.lerp(z.2, 0.5) - m.2).abs().max_element());
                }
            }
            assert!(worst[0] < 0.04 && worst[1] > 0.5, "n {n}: {worst:?}");
        }
    }

    /// A set from p, `budget` cells a call, is the reference's: every ray meets the same but one or two that only graze a
    /// cell, for a ray's legs are straight in the grid (`LEG`) where the reference places each step.
    fn same_rays(w: &World, p: DVec3, budget: u64) {
        let (mut kept, mut reference) = (Rays::default(), Rays::default());
        while kept.done < RAYS {
            w.march(p, &mut kept, budget);
        }
        while reference.done < RAYS {
            w.march_ref(p, &mut reference, budget);
        }
        eprintln!("legs {kept:?}, reference {reference:?}");
        assert!((kept.eps - reference.eps).abs() < 2.5 && (kept.mrt(15.0) - reference.mrt(15.0)).abs() < 1.0 && kept.probes.abs_diff(reference.probes) * 100 <= reference.probes, "{kept:?} {reference:?}");
    }

    fn near(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() < tol
    }

    /// In the open air far from any source the felt temperature is the air's: the live air given, and without it
    /// the air rule's own.
    #[test]
    fn open_air_far_from_any_source_feels_as_the_air() {
        let w = World::with_grid(768, crate::bodies::moon_columns(768), 1, None, None, 0.0, 0);
        let b = &w.bodies[0];
        let eye = b.centre + b.spawn * (b.height(b.spawn) + 1.6);
        let f = w.felt(eye, Some(12.5));
        assert!(near(f.temp, 12.5, 1e-9) && near(f.mrt, 12.5, 1e-9), "{f:?}");
        let f = w.felt(eye, None);
        assert!(near(f.temp, w.air_in(w.block_at(eye), w.grid_at(eye).2.z, None), 1e-9));
    }

    /// `Dust::mean` is the mean of `World::dust` found again at each of the day's 48 hours (the slow way it replaced), with the
    /// regolith's day solved and before it.
    #[test]
    fn the_dusts_mean_is_its_days_hours_averaged() {
        let w = World::new(192, 96, 1);
        let bi = (0..w.bodies.len()).find(|&i| !w.bodies[i].air && !w.bodies[i].gas).expect("a body without air");
        for wait in [false, true] {
            w.dust(bi, 0.0, wait);
            for up in [DVec3::X, DVec3::new(0.3, -0.5, 0.7).normalize(), DVec3::new(-0.2, 0.1, -0.97).normalize()] {
                let now = w.dust(bi, 0.0, wait);
                // (both asked with the day solved, or both without)
                let slow = (0..48).map(|k| Dust { cycle: now.cycle.clone(), ..w.dust(bi, std::f64::consts::TAU * k as f64 / 48.0, wait) }.at(up)).sum::<f64>() / 48.0;
                assert!((now.mean(up) - slow).abs() < 1e-6, "{up}: {} against {slow}", now.mean(up));
            }
        }
    }

    /// On a body without air the felt temperature is its ground's at the surface under the point, whatever the
    /// weather says: the dust in the balance of the sunlight it takes and the heat it radiates, hot under the sun and
    /// cold at night (bug 2026-11-25_20-10-39: Luna read a fixed 15 C), the rock under it at the day's mean.
    #[test]
    fn on_a_body_without_air_it_is_the_dusts_balance_with_the_sun() {
        let w = World::with_grid(768, crate::bodies::moon_columns(768), 1, None, None, 0.0, 0);
        let b = &w.bodies[1];
        assert!(!b.air);
        let pose = w.pose(1, w.time);
        let sun = (pose.rot.inverse() * (w.sky.sun(w.time) - pose.centre)).normalize();
        let (noon, night) = ((sun + DVec3::Z * 1e-3).normalize(), -sun);
        let eye = |d: DVec3| b.centre + d * (b.height(d) + 1.6);
        // her regolith's day solved first (a client's first ask solves it on a worker)
        w.dust_temp_wait(w.block_at(eye(noon)), 0.0, true);
        let (hot, cold) = (w.felt(eye(noon), Some(30.0)).temp, w.felt(eye(night), Some(30.0)).temp);
        // the subsolar point near the Moon's 390 K; her midnight the regolith's, colder than the real Moon's 100 K
        // (her day at the world's heat pace is 3.4 times the real one)
        eprintln!("Luna: noon {hot:.1} C, midnight {cold:.1} C");
        assert!((100.0..125.0).contains(&hot), "under the sun: {hot}");
        assert!((-195.0..-175.0).contains(&cold), "at night: {cold}");
        // the dust cools on through the night, by the world's own clock (so the hour's sign is the body's spin's,
        // whichever way it turns): before dawn colder than midnight, and that colder than just after dusk
        let dark = w.block_at(eye(night));
        let at = |w: &World, b: Block| w.dust_temp_wait(b, 0.0, true);
        let mut then = World::with_grid(768, crate::bodies::moon_columns(768), 1, None, None, 0.0, 0);
        let hour = crate::sky::MONTH / 24.0;
        then.time = w.time + 5.5 * hour;
        let dawn = at(&then, dark);
        then.time = w.time - 5.5 * hour;
        let dusk = at(&then, dark);
        eprintln!("Luna's night: dusk {dusk:.1} C, midnight {cold:.1}, dawn {dawn:.1}");
        assert!(dawn < cold - 2.0 && cold < dusk - 2.0, "dusk {dusk}, midnight {cold}, dawn {dawn}");
        // the look-at panel: the top block as the felt, a block 3 m down at the day's mean, between the two
        let top = w.block_at(eye(noon) - noon * 2.1);
        let deep = Block { pos: top.pos - glam::IVec3::Z * 3, ..top };
        let (t_top, t_deep) = (w.block_temp(top, None), w.block_temp(deep, None));
        assert!(t_top > 90.0 && (cold + 20.0..hot - 20.0).contains(&t_deep), "top {t_top}, 3 m down {t_deep}");
    }

    /// Under the dust of a body without air (a lava tube, a dug base) the felt temperature is the rock's there, the
    /// day's mean, not the surface's swing: the same at noon and at midnight, between the two (Luna features 5).
    #[test]
    fn under_an_airless_bodys_ground_it_is_the_rocks_steady_heat() {
        let w = World::with_grid(768, crate::bodies::moon_columns(768), 1, None, None, 0.0, 0);
        let b = &w.bodies[1];
        let pose = w.pose(1, w.time);
        let sun = (pose.rot.inverse() * (w.sky.sun(w.time) - pose.centre)).normalize();
        let (noon, night) = ((sun + DVec3::Z * 1e-3).normalize(), -sun);
        // a point 5 m under the top in each column (the felt's air rule there: no rays meet a glowing thing)
        let under = |d: DVec3| b.centre + d * (b.height(d) - 5.0);
        w.dust_temp_wait(w.block_at(under(noon)), 0.0, true);
        let air = |p: DVec3| w.air_in(w.block_at(p), w.grid_at(p).2.z, Some(30.0));
        let (hot, cold) = (air(under(noon)), air(under(night)));
        let open = |d: DVec3| air(b.centre + d * (b.height(d) + 1.6));
        eprintln!("Luna 5 m down: noon {hot:.1} C, midnight {cold:.1} C; the open {:.1} and {:.1}", open(noon), open(night));
        assert!(open(noon) - open(night) > 200.0);
        assert!(hot > open(night) + 50.0 && hot < open(noon) - 50.0, "noon's under {hot}");
        assert!(cold > open(night) + 50.0 && cold < open(noon) - 50.0, "midnight's under {cold}");
    }

    /// An open pit dug in the sun is the sun's dust's heat at its floor (nothing over it); roofed over, the rock's.
    #[test]
    fn an_open_pit_on_an_airless_body_is_the_suns_until_roofed() {
        let mut w = World::with_grid(768, crate::bodies::moon_columns(768), 1, None, None, 0.0, 0);
        let pose = w.pose(1, w.time);
        let sun = (pose.rot.inverse() * (w.sky.sun(w.time) - pose.centre)).normalize();
        let noon = (sun + DVec3::Z * 1e-3).normalize();
        let b = w.bodies[1].clone();
        let top = w.block_at(b.centre + noon * (b.height(noon) + 0.5));
        w.dust_temp_wait(top, 0.0, true);
        let cell = |dz: i32| Block { pos: top.pos + IVec3::Z * dz, ..top };
        for dz in -4..=-1 {
            w.set_block(cell(dz), AIR);
        }
        let floor = cell(-4);
        let open = w.air_in(cell(0), cell(0).pos.z as f64 + 0.5, None);
        let pit = w.air_in(floor, floor.pos.z as f64 + 0.5, None);
        assert!((pit - open).abs() < 1.0, "the open pit's floor {pit} against the open {open}");
        w.set_block(cell(0), BLOCKS.id("basalt"));
        let roofed = w.air_in(floor, floor.pos.z as f64 + 0.5, None);
        assert!(roofed < open - 50.0, "roofed {roofed} against the open {open}");
    }

    fn volcano_world() -> World {
        let (seed, map) = crate::bake::volcano::tests::live_seed();
        World::with_grid(768, crate::bodies::moon_columns(768), seed, Some(map), None, 0.0, GENERATION)
    }

    /// Ground made for lava round the spawn of `w`'s home: `pad` columns about the rectangle of offsets `is` x `js`
    /// from the spawn column, cleared to stone three cells deep under the top layer and open air eight layers over it,
    /// then stored lava poured one cell deep. Returns the spawn column and that top layer.
    fn lava(w: &mut World, is: std::ops::Range<i32>, js: std::ops::Range<i32>, pad: i32) -> (Block, i32) {
        let kind = crate::fluids::FLUIDS.now().kind("lava").unwrap();
        let b = w.bodies[0].clone();
        let (f, i, j) = b.locate(b.spawn);
        let (f, i, j) = (f as u8, i as i32, j as i32);
        let top = b.first_air(b.col_height(f, i, j));
        let cell = |di: i32, dj: i32, z: i32| Block { body: 0, face: f, pos: IVec3::new(i + di, j + dj, z) };
        for di in is.start - pad..is.end + pad {
            for dj in js.start - pad..js.end + pad {
                for z in top - 3..top + 8 {
                    let lake = is.contains(&di) && js.contains(&dj) && z == top - 1;
                    w.set_block(cell(di, dj, z), if z < top && !lake { BLOCKS.id("stone") } else { AIR });
                }
            }
        }
        let World { bodies, edits, water, time, .. } = w;
        let g = Solid::at(bodies, edits, *time);
        for di in is.clone() {
            for dj in js.clone() {
                let c = World::col(cell(di, dj, 0));
                water.regap(&g, c);
                assert!(water.pour_kind(&g, c, top - 1, U, kind));
            }
        }
        (cell(0, 0, top), top)
    }

    /// The eye `h` m over the ground (the bottom of layer `top`) at the column `di`, `dj` from `at`'s.
    fn eye(w: &World, at: Block, di: i32, dj: i32, h: f64) -> DVec3 {
        let c = Block { pos: IVec3::new(at.pos.x + di, at.pos.y + dj, at.pos.z), ..at };
        let up = (w.block_centre(c) - w.bodies[0].centre).normalize();
        w.block_centre(c) - up * 0.5 + up * h
    }

    /// ADR 0251: a burning cooking fire warms who sits by it, its flame seen by the rays at the fire's top heat; out,
    /// it is a stone like any other. Two metres off it is felt (a 40 kW fire's 12 kW of light: some degrees), ten off hardly.
    #[test]
    fn a_burning_campfire_warms_who_sits_by_it() {
        let mut w = lava_world();
        let b = w.bodies[0].clone();
        let (f, i, j) = b.locate(b.spawn);
        let fire = Block { body: 0, face: f as u8, pos: IVec3::new(i as i32, j as i32, b.first_air(b.col_height(f as u8, i as i32, j as i32))) };
        w.set_block(fire, BLOCKS.id("campfire"));
        let by = |w: &World, d: i32| w.felt(eye(w, fire, d, 0, 1.0), Some(10.0)).temp;
        let (cold2, cold10) = (by(&w, 2), by(&w, 10));
        w.fires.insert(fire);
        let (warm2, warm10) = (by(&w, 2), by(&w, 10));
        let time = |w: &World| { let t0 = std::time::Instant::now(); for _ in 0..20 { by(w, 10); } t0.elapsed().as_secs_f64() / 20.0 * 1e6 };
        let lit = time(&w);
        let fire_set = std::mem::take(&mut w.fires);
        let out = time(&w);
        w.fires = fire_set;
        eprintln!("by a campfire: 2 m {cold2:.1} -> {warm2:.1} C, 10 m {cold10:.1} -> {warm10:.1} C; a whole felt {out:.0} us, {lit:.0} us with a fire burning");
        assert!(warm2 - cold2 > 2.0 && warm2 - cold2 < 10.0, "two metres off: {cold2} -> {warm2}");
        assert!(warm10 - cold10 < 2.0, "ten off: {cold10} -> {warm10}");
    }

    /// The developer, 2026-12-15 (ADR 0471): ten minutes 1.6 m from a campfire gave heat stroke. The felt temperature
    /// at the body's middle (`FELT_AT`), d m from the fire along the ground, an hour exposed: a bare ape a metre off in
    /// -16 C holds its core; 1.6 m off in 10 C feels warm; half a metre off in mild air hurts within minutes; four
    /// metres off in frost it cools.
    #[test]
    fn standing_by_a_campfire_keeps_warm_in_frost_and_never_harms_at_a_working_distance() {
        let mut w = lava_world();
        let b = w.bodies[0].clone();
        let (f, i, j) = b.locate(b.spawn);
        let fire = Block { body: 0, face: f as u8, pos: IVec3::new(i as i32, j as i32, b.first_air(b.col_height(f as u8, i as i32, j as i32))) };
        w.set_block(fire, BLOCKS.id("campfire"));
        w.fires.insert(fire);
        let (c0, c1) = (eye(&w, fire, 0, 0, FELT_AT), eye(&w, fire, 1, 0, FELT_AT));
        let hour = |felt: f64| {
            let (mut v, mut k) = (crate::vitals::Vitals::default(), crate::vitals::Core::default());
            let mut hurt_at = None;
            for s in 0..(3600.0 / crate::phys::DT) as usize {
                v.expose(&mut k, Some(felt), 0.0, "ape");
                if hurt_at.is_none() && v.health < crate::vitals::MAX {
                    hurt_at = Some(s as f64 * crate::phys::DT);
                }
            }
            (k.c, hurt_at)
        };
        // (air C, m, felt C, core C after an hour, first hurt s)
        let rows: Vec<(f64, f64, f64, f64, Option<f64>)> = [-16.0, 10.0]
            .iter()
            .flat_map(|&air| [0.5, 1.0, 1.6, 4.0].map(|d| (air, d)))
            .map(|(air, d)| { let felt = w.felt(c0 + (c1 - c0) * d, Some(air)).temp; let (c, t) = hour(felt); (air, d, felt, c, t) })
            .collect();
        eprintln!("by a campfire, an hour (air C, m, felt C, core C, first hurt s): {rows:.1?}");
        let row = |air: f64, d: f64| *rows.iter().find(|r| r.0 == air && r.1 == d).unwrap();
        assert!(row(-16.0, 1.0).3 >= 36.5 && row(-16.0, 1.0).4.is_none(), "a metre off in a hard frost holds the core: {rows:.1?}");
        assert!(row(10.0, 1.6).4.is_none() && (20.0..=30.0).contains(&row(10.0, 1.6).2), "1.6 m off in mild air warm, never harmed: {rows:.1?}");
        assert!(row(10.0, 0.5).4.is_some_and(|t| t < 300.0), "half a metre off hurts within minutes: {rows:.1?}");
        assert!(row(-16.0, 4.0).3 < 36.5, "four metres off in the frost it cools: {rows:.1?}");
        assert!(rows.windows(2).filter(|w| w[0].0 == w[1].0).all(|w| w[0].2 > w[1].2), "warmer the nearer: {rows:.1?}");
    }

    /// An open furnace that burns nothing (`hrr` 0: driven or electric) sends out no light, and its cell is no glow
    /// that hides what is behind it.
    #[test]
    fn an_open_furnace_that_burns_nothing_is_no_flame() {
        let mut f = crate::recipes::RECIPES.furnace(BLOCKS.id("campfire")).unwrap().clone();
        assert!(furnace_flame(&f).is_some_and(|x| x.1 > 0.0));
        f.hrr = 0.0;
        assert_eq!(furnace_flame(&f), None);
    }

    /// A cell of spreading fire burns at `fire::HRR` (500 kW, a fully involved cubic metre of wood), a third of it
    /// light: within the `FLAME_EPS` cap. Ten minutes at a distance from one burning log, felt at the body's middle, air 10 C.
    #[test]
    fn a_burning_log_is_dangerous_close_up_and_safe_farther_off() {
        let mut w = lava_world();
        let b = w.bodies[0].clone();
        let (f, i, j) = b.locate(b.spawn);
        let log = Block { body: 0, face: f as u8, pos: IVec3::new(i as i32, j as i32, b.first_air(b.col_height(f as u8, i as i32, j as i32))) };
        w.set_block(log, BLOCKS.id("log"));
        w.fires.insert(log);
        let (c0, c1) = (eye(&w, log, 0, 0, FELT_AT), eye(&w, log, 1, 0, FELT_AT));
        let rows: Vec<(f64, f64, f64, u8)> = [1.0, 2.0, 4.0, 8.0]
            .iter()
            .map(|&d| {
                let felt = w.felt(c0 + (c1 - c0) * d, Some(10.0)).temp;
                let (mut v, mut k) = (crate::vitals::Vitals::default(), crate::vitals::Core::default());
                for _ in 0..(600.0 / crate::phys::DT) as usize {
                    v.expose(&mut k, Some(felt), 0.0, "ape");
                }
                (d, felt, k.c, v.health)
            })
            .collect();
        eprintln!("by a burning log, ten minutes (m, felt C, core C, health): {rows:.1?}");
        assert!(rows[0].3 < crate::vitals::MAX, "a metre from a burning log hurts: {rows:.1?}");
        assert!(rows[3].3 == crate::vitals::MAX, "eight metres off it does not: {rows:.1?}");
    }

    /// bugs/2026-11-30_19-02-41: a burning log read the night air's 3 C on the look-at panel; a cell alight reads its
    /// flame's heat, an open fire's its furnace's top, and out again the air's.
    #[test]
    fn a_burning_cell_reads_its_flames_heat() {
        let mut w = lava_world();
        let b = w.bodies[0].clone();
        let (f, i, j) = b.locate(b.spawn);
        let at = |m: &str, w: &mut World| { let c = Block { body: 0, face: f as u8, pos: IVec3::new(i as i32, j as i32, b.first_air(b.col_height(f as u8, i as i32, j as i32)) + 2) }; w.set_block(c, BLOCKS.id(m)); c };
        let log = at("log", &mut w);
        let cold = w.block_temp(log, Some(3.0));
        w.fires.insert(log);
        assert_eq!(w.block_temp(log, Some(3.0)), BLOCKS.get(crate::fire::id()).unwrap().radiates as f64, "was {cold}");
        w.fires.clear();
        let camp = at("campfire", &mut w);
        w.fires.insert(camp);
        assert_eq!(w.block_temp(camp, Some(3.0)), crate::recipes::RECIPES.furnace(BLOCKS.id("campfire")).unwrap().top as f64);
        w.fires.clear();
        assert_eq!(w.block_temp(camp, Some(3.0)), cold);
    }

    /// ADR 0436: magma reads its own heat until the server's heat map holds its cell; then the place's rest and the
    /// heat held over it, as any cell (it has cooled, or warmed what it touches).
    #[test]
    fn a_hot_block_held_by_the_heat_map_reads_its_held_heat() {
        let mut w = lava_world();
        let b = w.bodies[0].clone();
        let (f, i, j) = b.locate(b.spawn);
        let c = Block { body: 0, face: f as u8, pos: IVec3::new(i as i32, j as i32, b.first_air(b.col_height(f as u8, i as i32, j as i32)) + 2) };
        w.set_block(c, BLOCKS.id("magma"));
        assert_eq!(w.block_temp(c, Some(3.0)), 1100.0);
        w.dev_hot.insert(c, 600.0);
        assert!((w.block_temp(c, Some(3.0)) - (w.rest_temp(c, Some(3.0)) + 600.0)).abs() < 1e-6);
    }

    fn lava_world() -> World {
        World::with_grid(768, crate::bodies::moon_columns(768), 1, None, None, 0.0, 0)
    }

    /// Over a floor of lava filling the whole lower half of the view (104 x 104 m, the eye half a metre over its
    /// middle) the mean radiant temperature is the hemisphere's by hand, F 0.5 at the crust's 375 C, eps 0.95:
    /// T_mrt^4 = 288.15^4 + 0.5 x 0.95 x (648.15^4 - 288.15^4), 270.6 C; within a few percent (the planet's curve
    /// takes the floor's far edge under the rays nearest the horizon) and never over it.
    #[test]
    fn a_lava_floor_under_the_whole_view_gives_the_hemispheres_heat() {
        let mut w = lava_world();
        let (at, _) = lava(&mut w, -52..52, -52..52, 2);
        let f = w.felt(eye(&w, at, 0, 0, 0.5), Some(15.0));
        eprintln!("half a metre over a 104 m floor of lava: {f:?} (the hemisphere by hand: 270.6 C)");
        assert!(f.mrt <= 270.65 && f.mrt > 0.95 * 270.65, "{f:?}");
    }

    /// Along the shore of a floor of lava wider than 100 m, the eye 1.6 m over the stone one column out, ten points a
    /// metre apart read hot (not the air's) and within 10 % of each other.
    #[test]
    fn the_shore_of_a_wide_lava_floor_is_hot_and_even() {
        let mut w = lava_world();
        let (at, _) = lava(&mut w, -52..52, -52..52, 2);
        let f: Vec<f64> = (-5..5).map(|dj| w.felt(eye(&w, at, 52, dj, 1.6), Some(15.0)).temp).collect();
        let (lo, hi) = (f.iter().cloned().fold(f64::MAX, f64::min), f.iter().cloned().fold(f64::MIN, f64::max));
        let mean = f.iter().sum::<f64>() / f.len() as f64;
        eprintln!("the shore of a 104 m floor of lava, 1.6 m up, ten points a metre apart: {f:.1?}");
        assert!(lo > 60.0, "hot at the shore: {f:?}");
        assert!(hi - lo < 0.1 * mean, "even along the shore: {f:?}");
    }

    /// An eye in lava feels the lava's own temperature (its pour heat on a client), not its crust's or the air's.
    #[test]
    fn an_eye_in_lava_feels_the_lava() {
        let mut w = lava_world();
        let (at, top) = lava(&mut w, -1..2, -1..2, 2);
        let pour = crate::fluids::FLUIDS.now().get(crate::fluids::FLUIDS.now().kind("lava").unwrap()).heat.as_ref().unwrap().pour as f64;
        let inside = w.block_centre(Block { pos: IVec3::new(at.pos.x, at.pos.y, top - 1), ..at });
        let f = w.felt(inside, Some(15.0));
        assert!(near(f.temp, pour, 1e-9) && near(f.mrt, pour, 1e-9), "{f:?}");
    }

    /// Radiant heat adds up over the hot surface in view. 2 columns beside a lava stream 1 wide and 10 long (this small
    /// planet's columns are about 1.085 m, 1.178 m2 a cell), the eye 1.6 m over the ground: by hand, F = sum 1.178 x 1.6
    /// / (4 pi r^3) over its ten cells (r 2.66 to 4.82 m) = 0.042, T_mrt^4 = 288.15^4 + 0.042 x 0.95 x (648.15^4 -
    /// 288.15^4) so T_mrt 69 C, felt 52 C; by rays 0.042 is 16 of 384, a ray each 2 to 3 C, so within 10 C at the
    /// stream's side, and the eye one column either way along it about the same.
    #[test]
    fn radiant_heat_adds_up_over_the_hot_surface_in_view() {
        let mut w = lava_world();
        let (at, _) = lava(&mut w, 0..1, 0..10, 4);
        let f: Vec<Felt> = (3..7).map(|dj| w.felt(eye(&w, at, 2, dj, 1.6), Some(15.0))).collect();
        eprintln!("2 columns beside a 1 x 10 lava stream, the eye along it at 3..7: {f:?}");
        assert!(f.iter().all(|f| near(f.temp, 52.0, 10.0)), "the stream, by hand 52 C: {f:?}");
    }

    /// A lava pool 4 x 6 seen from 2 columns off reads warm; a stone wall 4 high between stops its heat and the air's
    /// is felt.
    #[test]
    fn a_stone_block_between_stops_the_lavas_heat() {
        let mut w = lava_world();
        let (at, top) = lava(&mut w, -4..0, -3..3, 4);
        let p = eye(&w, at, 2, 0, 1.6);
        let open = w.felt(p, Some(15.0));
        assert!(open.temp > 20.0, "2 columns from lava in the open: {open:?}");
        for dj in -6..6 {
            for z in top..top + 4 {
                w.set_block(Block { pos: IVec3::new(at.pos.x + 1, at.pos.y + dj, z), ..at }, BLOCKS.id("stone"));
            }
        }
        let walled = w.felt(p, Some(15.0));
        eprintln!("by a lava pool: open {open:?}, walled {walled:?}");
        assert!(near(walled.temp, 15.0, 1e-9), "behind stone: {walled:?}");
    }

    /// Down a shaft dug under the small planet's spawn the air takes the rock's heat by the air rule's blend, by hand:
    /// T = T_open + (T_rock - T_open)(1 - exp(-depth / 30 m)), the rock's `Body::heat` at the eye's layer, the open
    /// air 30 C (live); nothing hot in sight, so felt is that air. 10 m and 40 m down.
    #[test]
    fn the_felt_temperature_takes_the_rocks_heat_down_a_shaft() {
        let mut w = volcano_world();
        let b = w.bodies[0].clone();
        let (f, i, j) = b.locate(b.spawn);
        let (f, i, j) = (f as u8, i as i32, j as i32);
        let top = b.first_air(b.col_height(f, i, j));
        for z in top - 45..top {
            w.set_block(Block { body: 0, face: f, pos: IVec3::new(i, j, z) }, AIR);
        }
        let felt: Vec<(f64, f64, f64)> = [10.0, 40.0]
            .into_iter()
            .map(|down| {
                let p = b.centre + b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5) * (b.col_height(f, i, j) - down);
                let z = w.grid_at(p).2.z;
                let rock = b.heat(f, i, j, z).expect("a baked map's rock heat") as f64;
                let hand = 30.0 + (rock - 30.0) * (1.0 - (-down / 30.0f64).exp());
                (down, hand, w.felt(p, Some(30.0)).temp)
            })
            .collect();
        eprintln!("down a dug shaft (m down, by hand, felt): {felt:?}");
        assert!(felt.iter().all(|x| near(x.1, x.2, 0.05)), "{felt:?}");
        assert!((felt[1].2 - 30.0).abs() > 1.0, "40 m down is not the open air's: {felt:?}");
    }

    /// From a live crater's lake outward along its face's i, the eye 1.6 m over the ground or, where the rim would
    /// hide the lake, raised until its edge is in sight (and one column either way along the shore): hot at the edge,
    /// falling with distance, never over the crust's 375 C; just behind the rim at the ground; 3 m over its middle.
    /// From 30 m out the eye is raised 54 m to see past the rim, over `RAY_REACH` from the lake: the air's.
    #[test]
    fn a_lava_lakes_felt_falls_with_distance_under_its_crust() {
        // (on the land it was written for: on hill country seed 2's lake sits in a crater so deep that 20 m out the
        // eye must rise 47 m to see its rim, and the felt is the air's from there on)
        let (seed, map) = crate::bake::volcano::tests::live_seed_v11();
        let w = World::with_grid(768, crate::bodies::moon_columns(768), seed, Some(map), None, 0.0, 14);
        let b = &w.bodies[0];
        let c = b.craters().iter().find(|c| c.lake.is_some()).expect("a lake").clone();
        let ej = c.at.1 as i32;
        let edge = c.lake_cols.iter().filter(|q| q.1 == ej).map(|q| q.0).max().expect("a lake row through its middle");
        let lake_r = b.layer_r(c.lake.unwrap() as f64);
        let edge_at = b.centre + b.dir(c.face as usize, edge as f64 + 0.5, ej as f64 + 0.5) * lake_r;
        let column = |d: i32, dj: i32| {
            let up = b.dir(c.face as usize, (edge + d) as f64 + 0.5, (ej + dj) as f64 + 0.5);
            (up, b.layer_r(b.first_air(b.col_height(c.face, edge + d, ej + dj)) as f64))
        };
        let open = |a: DVec3, b: DVec3| {
            let n = ((b - a).length() / 0.25) as i32;
            (1..n).all(|k| {
                let m = w.block(w.block_at(a + (b - a) * (k as f64 / n as f64)));
                !(BLOCKS.solid(m) && BLOCKS.opaque(m))
            })
        };
        let in_sight = |d: i32, dj: i32| {
            let (up, ground) = column(d, dj);
            let mut h = 1.6;
            while !open(b.centre + up * (ground + h), edge_at + up * 0.05) {
                h += 1.0;
            }
            (h, w.felt(b.centre + up * (ground + h), Some(15.0)).temp)
        };
        let f: Vec<(i32, f64, f64, f64, f64)> = [2, 5, 10, 20, 30]
            .into_iter()
            .map(|d| {
                let (h, t) = in_sight(d, 0);
                let side: Vec<f64> = [-1, 1].iter().map(|&dj| in_sight(d, dj).1).collect();
                (d, h, t, side[0].min(side[1]).min(t), side[0].max(side[1]).max(t))
            })
            .collect();
        eprintln!("felt by the lake in sight (m out, eye over the ground, felt, the least and most a column either way): {f:.1?}");
        assert!(f.iter().all(|x| x.4 <= 375.0), "{f:?}");
        assert!(f.windows(2).all(|p| p[0].2 > p[1].2), "falls with distance: {f:?}");
        assert!(f[0].2 > 40.0 && f[3].2 > 15.0 && near(f[4].2, 15.0, 1e-9), "{f:?}");
        if let Some(d) = (1..40).find(|&d| {
            let (up, ground) = column(d, 0);
            !open(b.centre + up * (ground + 1.6), edge_at + up * 0.05)
        }) {
            let (up, ground) = column(d, 0);
            eprintln!("just behind the rim, {d} m out: {:?}", w.felt(b.centre + up * (ground + 1.6), Some(15.0)));
        }
        let mid = b.dir(c.face as usize, c.at.0, c.at.1);
        let over = w.felt(b.centre + mid * (lake_r + 3.0), Some(15.0));
        eprintln!("3 m over the lake's middle: {over:?}");
        assert!(over.temp > 150.0 && over.mrt <= 375.0, "{over:?}");
    }

    /// Bug 2026-11-24_18-46-31 (rain inside the volcano, falling onto 1150 C lava): no drop lands on lava, a crater's
    /// lake or lava poured anywhere; beside it and on the plain land it rains as ever.
    #[test]
    fn rain_boils_off_over_lava_and_falls_elsewhere() {
        let w = volcano_world();
        let b = &w.bodies[0];
        let c = b.craters().iter().find(|c| c.lake.is_some()).expect("a live crater with a lake");
        let (i, j) = c.lake_cols[c.lake_cols.len() / 2];
        let d = b.dir(c.face as usize, i as f64 + 0.5, j as f64 + 0.5);
        let bed = b.layer_r(b.first_air(b.col_height(c.face, i, j)) as f64);
        assert!(w.lava_at(b.centre + d * (bed + 0.1)), "the lake over its bed");
        assert!(w.boils_rain(b.centre + d * (bed + 0.1)), "onto the lake's bed, through the lava");
        assert!(w.boils_rain(b.centre + d * (b.layer_r(c.lake.unwrap() as f64) + 30.0)), "in the air 30 m over the lake");
        // the review: by the lava that is there now, not the lake as baked: a column of the lake built over with
        // stone down through its surface has rain again
        let mut roofed = volcano_world();
        for z in c.lake.unwrap() - 3..c.lake.unwrap() + 1 {
            let cell = Block { body: 0, face: c.face, pos: IVec3::new(i, j, z) };
            roofed.set_block(cell, BLOCKS.id("stone"));
            roofed.regap(cell);
        }
        assert!(!roofed.boils_rain(b.centre + d * (b.layer_r(c.lake.unwrap() as f64) + 30.0)), "over a lake column filled with stone");
        // a lid laid on the lake's surface (the cell over the top water, not through it) keeps the rain off too
        let mut lid = volcano_world();
        let top = Block { body: 0, face: c.face, pos: IVec3::new(i, j, c.lake.unwrap()) };
        lid.set_block(top, BLOCKS.id("stone"));
        lid.regap(top);
        assert!(!lid.boils_rain(b.centre + d * (b.layer_r(c.lake.unwrap() as f64) + 30.0)), "over a lake with a stone lid");
        let land = b.centre + b.spawn * (b.layer_r(b.first_air(b.height(b.spawn)) as f64) + 0.1);
        assert!(!w.boils_rain(land), "on the land at the spawn");
        // lava poured on cold ground: none onto it, rain beside it
        let mut w = lava_world();
        let (at, top) = lava(&mut w, 0..3, 0..3, 2);
        assert!(w.boils_rain(eye(&w, Block { pos: IVec3::new(at.pos.x, at.pos.y, top - 1), ..at }, 1, 1, 0.1)), "onto poured lava");
        assert!(w.boils_rain(eye(&w, at, 1, 1, 14.0)), "14 m over poured lava, where a drop is made");
        assert!(!w.boils_rain(eye(&w, at, 30, 30, 0.1)) && !w.boils_rain(eye(&w, at, 30, 30, 14.0)), "30 columns from it");
    }
}
