//! The planet's coarse air grid (ADR 0010, `docs/design/air.md`): columns on the cube-sphere, four layers
//! each, one step = sun and ground, wind, carry, lift, water and land. Moved from `prototypes/air`; the bake
//! runs it over a year for its climate (worldgen stage 5) and the server runs it live (`crate::weather`, W3).
//! The sun is the sky's own (`crate::sky`: its tilt, day and year), so the bake's year is the live one.
//!
//! - **Water is integer** (units of 1/4096 of a block, ADR 0020) and only ever moved, so the ledger
//!   (vapour + cloud + soil + snow + `sea`) is exactly constant. Pollutant (`dirt`) the same.
//! - **Heat and wind are f32** in a fixed order: deterministic on one machine (only the server runs it),
//!   not bit-equal across machines. Heat is not a conserved ledger.
//! - **Rayon only maps cells to values;** every cell reads the old state, so the result does not depend on
//!   the thread count.
use super::grid as cube;
use super::lanes::{D4, F4};

use glam::DVec3;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::array::from_fn;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const LAYERS: usize = 4;
/// grams of water in one unit (1/4096 of a 1 m block)
pub const G_PER_UNIT: f64 = 1.0e6 / 4096.0;
pub const DAY: f64 = crate::sky::DAY;
/// kg of fine dust in one unit of `dirt` (ADR 0339): a cell holds at most `CELL_MAX` units, 2.7e8 kg, so 1e10 kg
/// spread over a 4 km planet's 27,648 upper cells is some 3.6e5 a cell, a thousandth of what one can hold; a kilogram
/// over one of its columns (128 m a side) is already an optical depth of 0.2.
pub const KG_PER_DIRT: f64 = 1.0;
/// The mass extinction coefficient of fine (about 1 um) silicate dust and soot, m^2 per kg: 3 m^2/g, the accumulation
/// mode's (Seinfeld and Pandis, Atmospheric Chemistry and Physics, ch. 15; Toon et al. 1997's impact dust): a column's
/// optical depth is its dust's kg/m^2 times this.
pub const DUST_EXT: f64 = 3000.0;
/// The most water or dirt a cell holds, units (`restore` refuses more: a step's sums of a column and its neighbours stay
/// in a u32).
pub const CELL_MAX: u32 = 1 << 28;

/// Every constant of the model (air.md: tuning, later `data/air.toml`). Rates are per second.
#[derive(Clone, Debug)]
pub struct Params {
    /// top of each layer above the ground (surface) or above the sea (the others), metres
    pub tops: [f32; LAYERS],
    /// sunlight at the subsolar point, W/m^2
    pub s0: f32,
    /// outgoing heat A + B T (Budyko), W/m^2 and W/m^2/K
    pub olr_a: f32,
    pub olr_b: f32,
    pub alb_sea: f32,
    pub alb_land: f32,
    pub alb_snow: f32,
    /// share of sunlight full cloud cover takes, and share of outgoing heat it keeps in
    pub cloud_shade: f32,
    pub cloud_trap: f32,
    /// cloud per m^2 of column (units) that makes half cover
    pub cover_half: f32,
    /// ground heat capacity, J/m^2/K
    pub cap_land: f32,
    pub cap_sea: f32,
    /// ground to surface air, W/m^2/K
    pub exchange: f32,
    /// air's heat capacity per metre of layer, J/m^3/K
    pub cap_air: f32,
    /// K per metre the air cools with height near the ground (compressed: a 120 m hill is 12 K colder, a 350 m
    /// peak 18 K, ADR 0105),
    /// and above 150 m
    pub lapse: f32,
    pub lapse_up: f32,
    /// each upper layer cools by radiation toward the column's radiative balance plus this per layer, K
    /// (a fixed reference: relaxing toward the layer below instead ratchets the planet warmer through
    /// the sinking air)
    pub stable: f32,
    pub relax_up: f32,
    /// mixing rate between layers when the lower one is warmer than the upper (convection)
    pub convect: f32,
    /// wind bands, m/s: east-west amplitude and north-south amplitude per layer. The north-south ones
    /// must balance over the column (sum of thickness times v near 0), or air piles up aloft and its
    /// vapour rains out where the air should sink.
    pub band_u: [f32; LAYERS],
    pub band_v: [f32; LAYERS],
    /// the seasons (ADR 0060): the bands' latitudes move this share of the sun's declination toward it (the
    /// jet and the trades' meeting follow the sun)...
    pub season_shift: f32,
    /// ...and blow `1 - season_wind * sin(lat) * sin(declination)` as hard: harder in the winter hemisphere
    pub season_wind: f32,
    /// seconds the upper air's balance and the bands lag the sun (the oceans' heat; a month on Earth)
    pub season_lag: f64,
    /// m/s of breeze per K of difference toward the warmer column (surface; the low layer returns half)
    pub thermal: f32,
    /// a height step of this many metres halves the surface wind across it
    pub block_m: f32,
    /// the wind's approach to its target
    pub wind_relax: f32,
    /// vapour: saturation g/m^3 = sat0 * exp(sat_k * T)
    pub sat0: f32,
    pub sat_k: f32,
    /// evaporation toward saturation, and its gain per m/s of wind
    pub evap: f32,
    pub evap_wind: f32,
    /// cloud over this, g/m^3, falls at `rain` of the excess per second
    pub cloud_max: f32,
    pub rain: f32,
    /// soil holds this much water, metres; it seeps to the rivers at `seep`
    pub soil_m: f32,
    pub seep: f32,
    /// K a layer warms per g/m^3 of vapour that condenses (and cools per g/m^3 of cloud that evaporates)
    pub latent: f32,
    /// snow melts at this share per K per second
    pub melt: f32,
    /// rain washes this share of a layer's dirt down per second while it rains
    pub washout: f32,
    /// The wind from its forces (ADR 0264) instead of the bands: the pressure gradient of the layers' heat, the
    /// spin's Coriolis, mixing between layers and the ground's drag (`momentum`).
    pub momentum: bool,
    /// The pull, m/s2, and the spin, rad/s, the momentum step goes by. shortcut: Terra's (the grid runs on her alone).
    pub g: f32,
    pub spin: f32,
    /// Roughness lengths of open water and of land, m (Charnock's sea at a few m/s; open country, the standard 0.03 of
    /// a weather station's site), and the
    /// turbulent viscosity that mixes momentum between layers, m2/s.
    pub z0_sea: f32,
    pub z0_land: f32,
    pub k_mix: f32,
    /// The turbulent viscosity that mixes momentum sideways between columns, m2/s (`momentum`): without it a column's
    /// heat jitter drives wind no neighbour evens out, worse the finer the grid (the neighbours' difference as large as
    /// the wind; the sea's mean 3.5, 6 and 12.5 m/s on grids of 24, 48 and 96 columns a face edge); at 50 the three
    /// agree within a tenth. About Smagorinsky's for cells of a hundred metres.
    pub k_side: f32,
    /// The pressure push's share of the real one (ADR 0264): the world's equator and pole are 6 km apart, not Earth's
    /// 10,000 km, so their contrast pushes the air about a thousand times harder than Earth's; at the real push the
    /// sea's wind is held at the 30 m/s clamp. Stated for the 4 km planet's radius (`PUSH_AT`) and scaled with the body's,
    /// so every size feels the same push (the developer, 2026-11-27); 0.0335 gives the 8 km planet's sea 4.9 m/s mean
    /// (p95 11), its poles colder than the bands left them. A declared rule of the world, as the heat's pace is.
    pub push_scale: f32,
    /// A warming laid on the whole planet, K at rest (the `/heat` dev command; 0 is the sun's own): the ground takes
    /// `olr_b` W/m^2 more a K, as a brighter sun or a thicker greenhouse would give, and the upper air's balance
    /// rises with it.
    pub heat: f32,
}

impl Params {
    /// K the air `h` metres over the sea is colder than its potential temperature: `lapse` up to 150 m,
    /// `lapse_up` above (the grid's layers and every read-out of the air at a height share it)
    pub fn cool(&self, h: f32) -> f32 {
        self.lapse * h.clamp(0.0, 150.0) + self.lapse_up * (h - 150.0).max(0.0)
    }
}

impl Default for Params {
    fn default() -> Params {
        Params {
            tops: [30.0, 150.0, 500.0, 1500.0],
            s0: 1361.0,
            olr_a: 190.0,
            olr_b: 4.0,
            alb_sea: 0.08,
            alb_land: 0.25,
            alb_snow: 0.65,
            cloud_shade: 0.5,
            cloud_trap: 0.25,
            cover_half: 120.0,
            cap_land: 6.0e3,
            cap_sea: 6.0e4,
            exchange: 25.0,
            cap_air: 400.0,
            lapse: 0.1,
            lapse_up: 0.015,
            stable: 1.5,
            relax_up: 1.0 / 2400.0,
            convect: 1.0 / 300.0,
            band_u: [3.0, 4.0, 6.0, 8.0],
            band_v: [1.5, 0.6, -0.09, -0.09],
            season_shift: 0.4,
            season_wind: 1.0,
            season_lag: 0.0,
            thermal: 0.25,
            block_m: 12.0,
            wind_relax: 1.0 / 120.0,
            sat0: 5.0,
            sat_k: 0.0625,
            evap: 1.0 / 900.0,
            evap_wind: 0.3,
            cloud_max: 0.1,
            rain: 1.0 / 40.0,
            soil_m: 0.2,
            seep: 1.0 / 3600.0,
            latent: 2.0,
            melt: 1.0 / 20000.0,
            washout: 1.0 / 300.0,
            momentum: true,
            g: 19.62,
            spin: (std::f64::consts::TAU / crate::sky::DAY) as f32,
            z0_sea: 2e-4,
            z0_land: 0.03,
            k_mix: 5.0,
            k_side: 50.0,
            push_scale: 0.0335,
            heat: 0.0,
        }
    }
}

struct Edge {
    a: u32,
    b: u32,
    /// the shared boundary's normal from a to b
    normal: DVec3,
    /// the shared face's width and the distance between the centres, metres
    width: f32,
    /// the boundary's latitude, and the east and north components of its normal: the bands' wind along it
    phi: f32,
    east: f32,
    north: f32,
    /// how much of the band wind per layer the ground lets through
    gate: [f32; LAYERS],
    /// the thinner of its two columns' layers, per layer (`carry`'s face height)
    t: [f32; LAYERS],
}

/// An edge as one of its columns sees it: the column over it, whether this column is the edge's first (its `a`), the
/// boundary's normal out of this column, its width, and the weight of the winds' mixing across it (`Air::side`).
struct Side {
    edge: u32,
    to: u32,
    first: bool,
    width: f32,
    out: [f64; 3],
    mix: f64,
}

/// A column's vectors per layer, the x, y and z of all its layers each side by side.
type V3 = [[f64; LAYERS]; 3];

/// A run of columns `Air::step_forces` takes through its second sweep in one go, with its own working arrays: its edges
/// (`own_edges`, those whose first column is its own, then `edges`, the others of its columns and of the ring of
/// columns round it), and `near`, each column's `Side`s by the places of their edge and column in those arrays
/// (column i's from `near_at[i]`; the ring's columns after its own).
struct Tile {
    columns: std::ops::Range<usize>,
    own_edges: std::ops::Range<usize>,
    edges: Vec<u32>,
    near: Vec<Near>,
    near_at: Vec<u32>,
    wind: Vec<[f32; LAYERS]>,
    frac: Vec<[f32; LAYERS]>,
    scale: Vec<[f32; LAYERS]>,
}
struct Near {
    edge: u32,
    to: u32,
    first: bool,
}

/// A tile and its columns' part of each array the second sweep writes.
struct Part<'a> {
    tile: &'a mut Tile,
    wind: &'a mut [f32],
    th: &'a mut [f32],
    v: &'a mut [u32],
    cl: &'a mut [u32],
    di: &'a mut [u32],
    soil: &'a mut [u32],
    snow: &'a mut [u32],
    fell: &'a mut [u32],
    runoff: &'a mut [u32],
    down: &'a mut [u32],
    tg: &'a mut [f32],
    over: &'a mut [[f32; LAYERS]],
    conv: &'a mut [f32],
    sums: Option<&'a mut [Sum]>,
}

/// The next step's sun, its season, the step and the days by latitude (`Scratch::days`), where the step that ends runs
/// the next one's first sweep.
type Next<'a> = Option<(DVec3, f32, f32, &'a [AtomicU32])>;

impl Tile {
    /// The sides of its i-th column.
    #[inline(always)]
    fn near(&self, i: usize) -> &[Near] {
        &self.near[self.near_at[i] as usize..self.near_at[i + 1] as usize]
    }
    /// `Air::speed_at` of its i-th column.
    #[inline(always)]
    fn speed(&self, i: usize) -> f32 {
        let near = self.near(i);
        near.iter().map(|s| self.wind[s.edge as usize][0].abs()).sum::<f32>() * 2.0 / near.len().max(1) as f32
    }
}

/// Column c's layers in an array of every column's.
#[inline(always)]
fn four_of<T>(v: &[T], c: usize) -> &[T; LAYERS] {
    v[c * LAYERS..c * LAYERS + LAYERS].try_into().unwrap()
}
#[inline(always)]
fn four<T>(v: &mut [T]) -> &mut [T; LAYERS] {
    v.try_into().unwrap()
}

pub struct Air {
    pub p: Params,
    pub m: usize,
    pub n: usize,
    pub r: f64,
    pub dir: Vec<DVec3>,
    pub lat: Vec<f32>,
    /// `lat`'s sine and cosine (`f32::sin_cos`), made once: the sun's day took them every step
    lat_sc: Vec<(f32, f32)>,
    /// each column's latitude among the grid's distinct ones (by its bits; the cube's faces share most), and whether
    /// the column is that latitude's first: the sun's day is the same function of it on each (`Scratch::days`)
    lat_at: Vec<u32>,
    lat_first: Vec<bool>,
    pub area: Vec<f32>,
    /// mean land height, metres (0 over water), and the share of open water
    pub ground: Vec<f32>,
    pub water: Vec<f32>,
    /// The share of each column under ice, sheet or sea ice (`set_ice`, the map's ice; 0 where none is told): it
    /// reflects as snow and is held at its melting point, the sun's surplus going into melt (an ice sheet metres
    /// thick outlasts any summer; bugs/2026-11-29_15-16-03).
    pub ice: Vec<f32>,
    edges: Vec<Edge>,
    /// cell to its edges (CSR)
    adj_at: Vec<u32>,
    adj: Vec<u32>,
    /// `adj`'s edges as their columns see them
    sides: Vec<Side>,
    /// layer thickness and volume per cell, column-major (c * 4 + k)
    thick: Vec<f32>,
    vol: Vec<f32>,
    /// K the air of each layer is colder than its potential temperature (the lapse to its middle)
    cool: Vec<f32>,
    /// potential temperature (sea level), C, per cell
    pub theta: Vec<f32>,
    pub vap: Vec<u32>,
    pub cloud: Vec<u32>,
    pub dirt: Vec<u32>,
    /// wind along each edge a to b per layer, m/s (e * 4 + k)
    pub wind: Vec<f32>,
    /// The momentum step's own state (ADR 0264): each column's wind per layer, east and north on its `basis`, m/s
    /// ((c * 4 + k) * 2). The edges' winds are drawn from it (`draw`); the saved state keeps it in place of the edges
    /// (the cube grid has two edges a column, so it is the same size), so a load steps on to the bit.
    vel: Vec<f32>,
    /// ground potential temperature, C
    pub tg: Vec<f32>,
    pub soil: Vec<u32>,
    pub snow: Vec<u32>,
    /// dirt that came down
    pub dirt_down: Vec<u32>,
    /// the water outside the grid: sea, lakes and rivers (rain on water and runoff go here)
    pub sea: i64,
    pub t: f64,
    /// this step's rain and snow per column, and the runoff to the rivers
    pub fell: Vec<u32>,
    pub runoff: Vec<u32>,
    /// volume each cell-layer gained by convergence in this step's carry, m^3
    conv: Vec<f32>,
    /// the spin axis's lean (`sky::TILT`), and a held point of the year: Some(y) keeps the sun on the day at
    /// world time y (its declination) while the hour still turns with `t` (the bake's spin-up)
    pub tilt: f64,
    /// The year its sun goes round in, seconds (`sky::Sky::year`): the bake's is its world's (`life::LifeParams::year`).
    pub year: f64,
    pub hold: Option<f64>,
    /// Each column's `basis` and each edge's sideways-mixing weight (width over the distance between its columns'
    /// middles), made once: the wind's step asked for them about 20 times a column a step (the bake's year was half
    /// that; the same numbers, so the same bits)
    axes: Vec<(DVec3, DVec3)>,
    side: Vec<f64>,
    /// Each column's surface drag coefficient, and the spin's turn through a step of `rot.0` seconds (cos, sin) a
    /// column: made once as `axes` (four logs and a sine and cosine a column a step; the 8 km bake's year 81.9 -> 76.7 s,
    /// one run each; the same numbers, so the same bits)
    drag: Vec<f64>,
    rot: (f32, Vec<(f64, f64)>),
    /// The fused step's buffers, kept between steps (`step_forces`): no state, sized on first use.
    scratch: Scratch,
}

/// `Air::step_forces`'s working arrays, kept so a step allocates nothing.
#[derive(Default)]
struct Scratch {
    over: Vec<[f32; LAYERS]>,
    vel: Vec<f32>,
    /// `vel` as each column's vectors per layer, east * u + north * v, made by the step that made `vel`; `v3_ok` while they are `vel`'s (`draw`, which
    /// follows any other write of `vel`, clears it)
    v3: Vec<V3>,
    v3_new: Vec<V3>,
    v3_ok: bool,
    /// the second sweep's tiles, and the pool's threads they were laid out for
    tiles: (usize, Vec<Tile>),
    theta: Vec<f32>,
    vap: Vec<u32>,
    cloud: Vec<u32>,
    dirt: Vec<u32>,
    /// The year's sums per column while `counting` (`Air::year`): taken in the step's last sweep.
    sums: Vec<Sum>,
    counting: bool,
    /// `Some(dt)`: the next step is of `dt` and nothing comes between (the bake's year), so this step's last sweep
    /// runs the next one's first on each column too; `pre`: this step's first sweep was so run.
    ahead: Option<f32>,
    pre: Option<f32>,
    /// `day_sun` per distinct latitude (`Air::lat_at`), as bits, at the declination's sine and the sunlight `Params::s0` whose bits are `days_sd`:
    /// made by each latitude's first column in the wind's sweep for the next step's sun, so each sun sweep reads it
    /// in place of an `acos` and a `sin` a column
    days: Vec<AtomicU32>,
    days_sd: Option<(u32, u32)>,
}

/// A column's sums over the year's counted steps (`Air::year`): its surface air's potential temperature, rain and
/// snow, runoff, and the day's coldest and warmest surface air.
#[derive(Clone, Copy)]
struct Sum {
    th: f64,
    rain: f64,
    ran: f64,
    lo: f32,
    hi: f32,
}

impl Sum {
    /// Adds a step's column c (after its rain) to the sums, as `Air::year`'s own pass does.
    fn add(&mut self, th: f32, fell: u32, runoff: u32, t: f32) {
        self.th += th as f64;
        self.rain += fell as f64;
        self.ran += runoff as f64;
        self.lo = self.lo.min(t);
        self.hi = self.hi.max(t);
    }
}

/// What a running grid is beyond its ground: the state a save, and the map for a new world, keep.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct State {
    pub t: f64,
    pub theta: Vec<f32>,
    pub vap: Vec<u32>,
    pub cloud: Vec<u32>,
    pub dirt: Vec<u32>,
    pub wind: Vec<f32>,
    pub tg: Vec<f32>,
    pub soil: Vec<u32>,
    pub snow: Vec<u32>,
    pub dirt_down: Vec<u32>,
    pub sea: i64,
}

/// A column's east and north at its middle `up` (east along x at a pole).
fn basis(up: DVec3) -> (DVec3, DVec3) {
    let e = DVec3::Z.cross(up).try_normalize().unwrap_or(DVec3::X);
    (e, up.cross(e))
}

/// The radius, m, `Params::push_scale` is stated for (the 4 km planet's).
const PUSH_AT: f64 = 3900.0;
/// The momentum step's reference temperature, K (`Air::momentum`).
const MOMENTUM_T0: f32 = 288.0;
/// The air's density at the ground a barometer reads its pressure by, kg/m3 (sea-level air at 15 C).
const RHO0: f64 = 1.225;

/// The heat over each layer's middle of a column (its layers' `th` and `thick`), sum of (theta - T0) h: the lid's
/// pressure less this, times g / T0 (`Air::momentum`).
fn heat_over(th: &[f32], thick: &[f32]) -> [f32; LAYERS] {
    const T0: f32 = MOMENTUM_T0;
    let mut s = [0f32; LAYERS];
    let mut above = 0f32;
    for k in (0..LAYERS).rev() {
        // the heat over T0's, which the pressure's hydrostatic part (g z, dropped) balances: over any other
        // reference a column's thinner surface layer on high ground would push it along the slope
        let (t, h) = (th[k] - (T0 - 273.15), thick[k]);
        s[k] = above + 0.5 * t * h;
        above += t * h;
    }
    s
}

fn sat_g(p: &Params, t: f32) -> f32 {
    p.sat0 * (p.sat_k * t.clamp(-60.0, 50.0)).exp()
}

/// `sat_g` of `N` temperatures side by side.
#[inline(always)]
fn sats<const N: usize>(p: &Params, t: [f32; N]) -> [f32; N] {
    let mut x = t;
    for x in &mut x {
        *x = p.sat_k * (if *x < -60.0 { -60.0 } else if *x > 50.0 { 50.0 } else { *x });
    }
    exps(x).map(|e| p.sat0 * e)
}

/// `f32::exp` of `N` numbers of at most some 80 either way, side by side and to the bit of the Windows C library's, which is this very rule
/// (2^(j/64) from a table times a cubic, in f64; `the_exps_side_by_side_are_the_librarys` tries every f32): the five a
/// column a step were most of the rain's sweep. Elsewhere the library's own: glibc rounds a few otherwise, and a map
/// keeps its hash where it was baked.
#[cfg(not(windows))]
#[inline(always)]
fn exps<const N: usize>(x: [f32; N]) -> [f32; N] {
    x.map(f32::exp)
}
#[cfg(windows)]
#[inline(always)]
fn exps<const N: usize>(x: [f32; N]) -> [f32; N] {
    // 2^(j / 64), the bits of the nearest f64: written out, as a library's powf may be a bit off in another build and
    // give a seed another map
    const POWERS: [u64; 64] = [
        0x3ff0000000000000, 0x3ff02c9a3e778061, 0x3ff059b0d3158574, 0x3ff0874518759bc8,
        0x3ff0b5586cf9890f, 0x3ff0e3ec32d3d1a2, 0x3ff11301d0125b51, 0x3ff1429aaea92de0,
        0x3ff172b83c7d517b, 0x3ff1a35beb6fcb75, 0x3ff1d4873168b9aa, 0x3ff2063b88628cd6,
        0x3ff2387a6e756238, 0x3ff26b4565e27cdd, 0x3ff29e9df51fdee1, 0x3ff2d285a6e4030b,
        0x3ff306fe0a31b715, 0x3ff33c08b26416ff, 0x3ff371a7373aa9cb, 0x3ff3a7db34e59ff7,
        0x3ff3dea64c123422, 0x3ff4160a21f72e2a, 0x3ff44e086061892d, 0x3ff486a2b5c13cd0,
        0x3ff4bfdad5362a27, 0x3ff4f9b2769d2ca7, 0x3ff5342b569d4f82, 0x3ff56f4736b527da,
        0x3ff5ab07dd485429, 0x3ff5e76f15ad2148, 0x3ff6247eb03a5585, 0x3ff6623882552225,
        0x3ff6a09e667f3bcd, 0x3ff6dfb23c651a2f, 0x3ff71f75e8ec5f74, 0x3ff75feb564267c9,
        0x3ff7a11473eb0187, 0x3ff7e2f336cf4e62, 0x3ff82589994cce13, 0x3ff868d99b4492ed,
        0x3ff8ace5422aa0db, 0x3ff8f1ae99157736, 0x3ff93737b0cdc5e5, 0x3ff97d829fde4e50,
        0x3ff9c49182a3f090, 0x3ffa0c667b5de565, 0x3ffa5503b23e255d, 0x3ffa9e6b5579fdbf,
        0x3ffae89f995ad3ad, 0x3ffb33a2b84f15fb, 0x3ffb7f76f2fb5e47, 0x3ffbcc1e904bc1d2,
        0x3ffc199bdd85529c, 0x3ffc67f12e57d14b, 0x3ffcb720dcef9069, 0x3ffd072d4a07897c,
        0x3ffd5818dcfba487, 0x3ffda9e603db3285, 0x3ffdfc97337b9b5f, 0x3ffe502ee78b3ff6,
        0x3ffea4afa2a490da, 0x3ffefa1bee615a27, 0x3fff50765b6e4540, 0x3fffa7c1819e90d8,
    ];
    // (the lowest bits of a number near 1.5 * 2^52 are its whole part)
    const WHOLE: f64 = 6755399441055744.0;
    let (mut poly, mut n) = ([0f64; N], [0u64; N]);
    for i in 0..N {
        let x = x[i] as f64;
        let k = x * (64.0 / std::f64::consts::LN_2) + WHOLE;
        n[i] = k.to_bits();
        let r = x - (k - WHOLE) * (std::f64::consts::LN_2 / 64.0);
        poly[i] = r + r * r * (0.5 + r * (1.0 / 6.0));
    }
    let mut t = [0f64; N];
    for i in 0..N {
        t[i] = f64::from_bits(POWERS[(n[i] & 63) as usize]);
    }
    let mut out = [0f32; N];
    for i in 0..N {
        // times 2^(n / 64), laid on the exponent
        let t = f64::from_bits(t[i].to_bits().wrapping_add((n[i] >> 6) << 52));
        out[i] = (t + t * poly[i]) as f32;
    }
    out
}

impl Air {
    /// `m` columns per face edge on a body of radius `r`; `ground` and `water` per column.
    pub fn new(m: usize, r: f64, ground: Vec<f32>, water: Vec<f32>, p: Params) -> Air {
        let g = cube::Grid::new(m, r);
        let n = g.n();
        assert_eq!(ground.len(), n);
        let dir: Vec<DVec3> = (0..n as u32).map(|c| g.d(c)).collect();
        let lat: Vec<f32> = dir.iter().map(|d| d.z.clamp(-1.0, 1.0).asin() as f32).collect();
        let area: Vec<f32> = (0..n as u32).map(|c| g.area(c)).collect();
        // the four neighbours, past a seam the cell the extended face's point falls in; each edge keeps its
        // shared boundary (two cell corners on the sphere), so the faces of a column close exactly
        let mut pairs: Vec<(u32, u32, [i64; 4], usize)> = Vec::new();
        for c in 0..n as u32 {
            let (f, i, j) = g.fij(c);
            let (i, j) = (i as i64, j as i64);
            for (di, dj, seg) in [(1i64, 0i64, [i + 1, j, i + 1, j + 1]), (-1, 0, [i, j, i, j + 1]), (0, 1, [i, j + 1, i + 1, j + 1]), (0, -1, [i, j, i + 1, j])] {
                let (ii, jj) = (i + di, j + dj);
                let o = if (0..m as i64).contains(&ii) && (0..m as i64).contains(&jj) {
                    g.idx(f, ii as usize, jj as usize)
                } else {
                    g.locate(g.dir_at(f, ii as f64 + 0.5, jj as f64 + 0.5))
                };
                if o != c && c < o {
                    pairs.push((c, o, seg, f));
                } else if o != c {
                    pairs.push((o, c, [i64::MIN; 4], f));
                }
            }
        }
        // keep each edge once, with the boundary as seen from its first cell
        pairs.sort_by_key(|p| (p.0, p.1, p.2[0] == i64::MIN));
        pairs.dedup_by_key(|p| (p.0, p.1));
        assert!(pairs.iter().all(|p| p.2[0] != i64::MIN), "every edge seen from both sides");
        // per cell: layer thickness, volume, and the lapse to the layer's middle
        let mut thick = vec![0f32; n * LAYERS];
        let mut cool = vec![0f32; n * LAYERS];
        for c in 0..n {
            let gz = ground[c].max(0.0);
            let mut bottom = gz;
            for k in 0..LAYERS {
                let top = if k == 0 { gz + p.tops[0] } else { p.tops[k].max(bottom + 30.0) };
                thick[c * LAYERS + k] = top - bottom;
                let mid = 0.5 * (top + bottom);
                cool[c * LAYERS + k] = p.cool(mid);
                bottom = top;
            }
        }
        let vol: Vec<f32> = (0..n * LAYERS).map(|i| thick[i] * area[i / LAYERS]).collect();
        let east_north = |d: DVec3| {
            let e = DVec3::Z.cross(d).try_normalize().unwrap_or(DVec3::X);
            (e, d.cross(e))
        };
        let edges: Vec<Edge> = pairs
            .iter()
            .map(|&(a, b, seg, f)| {
                let (p0, p1) = (g.dir_at(f, seg[0] as f64, seg[1] as f64), g.dir_at(f, seg[2] as f64, seg[3] as f64));
                let mid = (p0 + p1).normalize();
                // the boundary's normal, pointing from a to b
                let mut along = p0.cross(p1).normalize();
                if along.dot(dir[b as usize] - dir[a as usize]) < 0.0 {
                    along = -along;
                }
                let (e, nn) = east_north(mid);
                let phi = mid.z.asin();
                let width = ((p1 - p0).length() * r) as f32;
                let mut gate = [1f32; LAYERS];
                let (ga, gb) = (ground[a as usize].max(0.0), ground[b as usize].max(0.0));
                gate[0] = 1.0 / (1.0 + (ga - gb).abs() / p.block_m);
                let (ta, tb) = (thick[a as usize * LAYERS + 1], thick[b as usize * LAYERS + 1]);
                gate[1] = (ta.min(tb) / (p.tops[1] - p.tops[0])).clamp(0.2, 1.0);
                let t = std::array::from_fn(|k| thick[a as usize * LAYERS + k].min(thick[b as usize * LAYERS + k]));
                Edge { a, b, normal: along, width, phi: phi as f32, east: e.dot(along) as f32, north: nn.dot(along) as f32, gate, t }
            })
            .collect();
        let mut deg = vec![0u32; n + 1];
        for e in &edges {
            deg[e.a as usize + 1] += 1;
            deg[e.b as usize + 1] += 1;
        }
        for c in 0..n {
            deg[c + 1] += deg[c];
        }
        let mut fill = deg.clone();
        let mut adj = vec![0u32; edges.len() * 2];
        for (k, e) in edges.iter().enumerate() {
            for c in [e.a, e.b] {
                adj[fill[c as usize] as usize] = k as u32;
                fill[c as usize] += 1;
            }
        }
        // a first guess: the ground at its daily-mean balance at the equinox
        let tg: Vec<f32> = (0..n).map(|c| balance(&p, lat[c].sin_cos(), water[c], 0.0, 0.0)).collect();
        let mut theta = vec![0f32; n * LAYERS];
        let mut vap = vec![0u32; n * LAYERS];
        for c in 0..n {
            for k in 0..LAYERS {
                let i = c * LAYERS + k;
                theta[i] = tg[c] + p.stable * k as f32;
                vap[i] = (0.6 * sat_g(&p, theta[i] - cool[i]) as f64 * vol[i] as f64 / G_PER_UNIT) as u32;
            }
        }
        let soil: Vec<u32> = (0..n).map(|c| (0.5 * p.soil_m as f64 * area[c] as f64 * 4096.0 * (1.0 - water[c]) as f64) as u32).collect();
        let ne = edges.len();
        let (mut lat_at, mut lat_first, mut seen) = (Vec::with_capacity(n), Vec::with_capacity(n), std::collections::HashMap::new());
        for l in &lat {
            let k = seen.len() as u32;
            let at = *seen.entry(l.to_bits()).or_insert(k);
            lat_at.push(at);
            lat_first.push(at == k);
        }
        let axes: Vec<(DVec3, DVec3)> = dir.iter().map(|&d| basis(d)).collect();
        let side: Vec<f64> = edges.iter().map(|e| e.width as f64 / ((dir[e.b as usize] - dir[e.a as usize]).length() * r)).collect();
        let drag: Vec<f64> = (0..n)
            .map(|c| {
                let (h0, w) = (thick[c * LAYERS] as f64, water[c] as f64);
                let z0 = ((p.z0_sea as f64).ln() * w + (p.z0_land as f64).ln() * (1.0 - w)).exp();
                (0.4 / (0.5 * h0 / z0).max(1.5).ln()).powi(2)
            })
            .collect();
        let mut sides = Vec::with_capacity(adj.len());
        for c in 0..n {
            for &k in &adj[deg[c] as usize..deg[c + 1] as usize] {
                let e = &edges[k as usize];
                let first = e.a as usize == c;
                let (to, out) = if first { (e.b, e.normal) } else { (e.a, -e.normal) };
                sides.push(Side { edge: k, to, first, width: e.width, out: out.to_array(), mix: side[k as usize] });
            }
        }
        Air {
            p,
            m,
            n,
            r,
            dir,
            lat_sc: lat.iter().map(|l| l.sin_cos()).collect(),
            lat_at,
            lat_first,
            lat,
            area,
            ice: vec![0.0; ground.len()],
            ground,
            water,
            edges,
            adj_at: deg,
            adj,
            sides,
            thick,
            vol,
            cool,
            theta,
            vap,
            cloud: vec![0; n * LAYERS],
            dirt: vec![0; n * LAYERS],
            wind: vec![0.0; ne * LAYERS],
            vel: vec![0.0; n * LAYERS * 2],
            tg,
            soil,
            snow: vec![0; n],
            dirt_down: vec![0; n],
            sea: 1_000_000_000_000_000,
            t: 0.0,
            fell: vec![0; n],
            runoff: vec![0; n],
            conv: vec![0.0; n * LAYERS],
            tilt: crate::sky::TILT,
            year: crate::sky::YEAR,
            hold: None,
            axes,
            side,
            drag,
            rot: (f32::NAN, Vec::new()),
            scratch: Scratch::default(),
        }
    }

    /// The state to keep (`restore` takes it back).
    pub fn state(&self) -> State {
        State {
            t: self.t,
            theta: self.theta.clone(),
            vap: self.vap.clone(),
            cloud: self.cloud.clone(),
            dirt: self.dirt.clone(),
            wind: if self.p.momentum { self.vel.clone() } else { self.wind.clone() },
            tg: self.tg.clone(),
            soil: self.soil.clone(),
            snow: self.snow.clone(),
            dirt_down: self.dirt_down.clone(),
            sea: self.sea,
        }
    }

    /// Takes a kept state back; one of another grid's size, or with a value that is not a number, is refused
    /// (it comes from a file or a server).
    pub fn restore(&mut self, s: &State) -> Result<(), String> {
        let (c, k, e) = (self.n, self.n * LAYERS, self.wind.len());
        let sizes = [s.theta.len(), s.vap.len(), s.cloud.len(), s.dirt.len(), s.wind.len(), s.tg.len(), s.soil.len(), s.snow.len(), s.dirt_down.len()];
        if sizes != [k, k, k, k, e, c, c, c, c] {
            return Err(format!("an air state of sizes {sizes:?} for a grid of {c} columns and {e} edge layers"));
        }
        if !s.t.is_finite() || !s.theta.iter().chain(&s.wind).chain(&s.tg).all(|v| v.is_finite()) {
            return Err("an air state with a value that is not a number".into());
        }
        // water and dirt a cell holds, units: what a step's sums of a column and its neighbours keep in a u32
        // (a column of Terra's soil holds some 13 million)
        if s.vap.iter().chain(&s.cloud).chain(&s.dirt).chain(&s.soil).chain(&s.snow).chain(&s.dirt_down).any(|&x| x > CELL_MAX) {
            return Err("an air state holding more water or dirt than a cell can".into());
        }
        self.t = s.t;
        self.theta.clone_from(&s.theta);
        self.vap.clone_from(&s.vap);
        self.cloud.clone_from(&s.cloud);
        self.dirt.clone_from(&s.dirt);
        if self.p.momentum {
            self.vel.clone_from(&s.wind);
            self.draw();
        } else {
            self.wind.clone_from(&s.wind);
        }
        self.tg.clone_from(&s.tg);
        self.soil.clone_from(&s.soil);
        self.snow.clone_from(&s.snow);
        self.dirt_down.clone_from(&s.dirt_down);
        self.sea = s.sea;
        Ok(())
    }

    /// Zonal means per 10 degrees of latitude and layer: relative humidity, cloud g/m^3, convergence
    /// (share of the layer per step), potential temperature (debugging the circulation).
    pub fn debug_zonal(&self) -> Vec<String> {
        let mut out = Vec::new();
        for b in 0..9 {
            let lo = b as f32 * 10.0;
            let cs: Vec<usize> = (0..self.n).filter(|&c| (lo..lo + 10.0).contains(&self.lat[c].to_degrees().abs())).collect();
            let mut row = format!("{lo:>3}:");
            for k in 0..LAYERS {
                let (mut rh, mut cl, mut cv, mut th) = (0f64, 0f64, 0f64, 0f64);
                for &c in &cs {
                    let i = c * LAYERS + k;
                    let qs = sat_g(&self.p, self.theta[i] - self.cool[i]) as f64 * self.vol[i] as f64 / G_PER_UNIT;
                    rh += self.vap[i] as f64 / qs;
                    cl += self.cloud[i] as f64 * G_PER_UNIT / self.vol[i] as f64;
                    cv += self.conv[i] as f64 / self.vol[i] as f64;
                    th += self.theta[i] as f64;
                }
                let k = cs.len() as f64;
                row += &format!(" | rh {:.2} cl {:.3} cv {:+.4} th {:.1}", rh / k, cl / k, cv / k, th / k);
            }
            out.push(row);
        }
        out
    }

    pub fn edges(&self) -> usize {
        self.edges.len()
    }

    /// The sun's direction in the body frame now: the sky's (`Sky::sun_dir`, its tilt and seasons), at the
    /// held day of the year while `hold` is set.
    pub fn sun_now(&self) -> DVec3 {
        let sky = crate::sky::Sky::bare(self.tilt, self.year);
        sky.sun_dir(self.hold.map_or(self.t, |y| y + self.t.rem_euclid(DAY)))
    }

    /// The sine of the declination the seasons answer to: the sun's `season_lag` ago, or the held day's.
    pub fn season(&self) -> f32 {
        let sky = crate::sky::Sky::bare(self.tilt, self.year);
        sky.sun_dir(self.hold.unwrap_or(self.t - self.p.season_lag)).z as f32
    }

    /// The air's pressure at column c's mean ground, Pa (liquids.md "Gases", step 6; ADR 0245): the body's own air
    /// (`gases`, pull `g`) thinned by its scale height H = R T / (M g), T the surface air's (an isothermal column; the
    /// layers' own would differ by under 3 % over a 1500 m column), over the ground (`phases::pressure`), and the
    /// tide's equilibrium rise there on top: the air's isobars follow the equipotentials as the sea does, so
    /// dp = p rise / H. `tide` is the whole sphere's (`Sky::tide` with a third of the identity), body frame. Nothing
    /// reads it yet (a machine, a balloon, a boiling point will); Terra's half-millimetre tide is about 0.01 Pa.
    pub fn pressure(&self, c: usize, gases: &crate::bodies::Gases, g: f64, tide: &crate::sky::Tide) -> f64 {
        let t = self.surface_t(c) as f64;
        let p = crate::liquid::phases::pressure(gases, self.ground[c] as f64, t, g);
        p * (1.0 + tide.at(self.dir[c]) * gases.molar * g / (crate::liquid::phases::R_GAS * (t + 273.15)))
    }

    /// Each column's surface pressure over the planet's mean, Pa ([draft], a weather station's barometer): what the momentum step pushes
    /// the wind by (`momentum`), the air's density at the ground (`RHO0`) times -(g / T0) x the push's share (`push_k`) times the heat over
    /// the surface layer's middle; its area mean taken off, as the lid's. A warm column's is low, a cold one's high.
    pub fn surface_lows(&self) -> Vec<f32> {
        let k = RHO0 * self.push_k();
        let p: Vec<f64> = (0..self.n).map(|c| -k * heat_over(&self.theta[c * LAYERS..c * LAYERS + LAYERS], &self.thick[c * LAYERS..c * LAYERS + LAYERS])[0] as f64).collect();
        let area: f64 = self.area.iter().map(|&a| a as f64).sum();
        let mean = (0..self.n).map(|c| p[c] * self.area[c] as f64).sum::<f64>() / area;
        p.into_iter().map(|x| (x - mean) as f32).collect()
    }

    /// The surface air's humidity in column c: its vapour over what it holds saturated (over water, `sat_g`), 0 to 1.
    pub fn humidity(&self, c: usize) -> f32 {
        let i = c * LAYERS;
        let qs = sat_g(&self.p, self.theta[i] - self.cool[i]) as f64 * self.vol[i] as f64 / G_PER_UNIT;
        (self.vap[i] as f64 / qs).clamp(0.0, 1.0) as f32
    }

    /// The surface air's temperature at the column's mean ground, C.
    pub fn surface_t(&self, c: usize) -> f32 {
        self.theta[c * LAYERS] - self.cool[c * LAYERS]
    }

    /// A column's cloud as a share of what its layers hold at `cloud_max` (where it rains), for pictures
    /// (ADR 0076): `cover_half` makes the sun pass's cover a hundredth at most on Terra.
    pub fn cloud_share(&self, c: usize) -> f32 {
        let ctot: u32 = self.cloud[c * LAYERS..c * LAYERS + LAYERS].iter().sum();
        let full: f64 = (0..LAYERS).map(|k| self.p.cloud_max as f64 * (self.thick[c * LAYERS + k] * self.area[c]) as f64 / G_PER_UNIT).sum();
        (ctot as f64 / full.max(1e-9)) as f32
    }
    /// The surface wind at a column, east and north, m/s (the mean over its edges, for pictures).
    pub fn surface_wind(&self, c: usize) -> (f32, f32) {
        self.layer_wind(c, 0)
    }
    /// The wind of layer `l` (under `Params::tops[l]`) at a column, east and north, m/s.
    pub fn layer_wind(&self, c: usize, l: usize) -> (f32, f32) {
        if self.p.momentum {
            return (self.vel[(c * LAYERS + l) * 2], self.vel[(c * LAYERS + l) * 2 + 1]);
        }
        let d = self.dir[c];
        let (e, nn) = basis(d);
        let mut v = DVec3::ZERO;
        let (lo, hi) = (self.adj_at[c] as usize, self.adj_at[c + 1] as usize);
        for &k in &self.adj[lo..hi] {
            v += self.edges[k as usize].normal * self.wind[k as usize * LAYERS + l] as f64;
        }
        v *= 2.0 / (hi - lo).max(1) as f64;
        (v.dot(e) as f32, v.dot(nn) as f32)
    }

    /// Every unit of water the planet holds: it never changes by itself.
    pub fn ledger(&self) -> i128 {
        let s = |v: &Vec<u32>| v.iter().map(|&x| x as i128).sum::<i128>();
        s(&self.vap) + s(&self.cloud) + s(&self.soil) + s(&self.snow) + self.sea as i128
    }

    pub fn dirt_total(&self) -> u128 {
        self.dirt.iter().chain(&self.dirt_down).map(|&x| x as u128).sum()
    }

    /// Column c's optical depth: its dust in the air, kg/m^2, times `DUST_EXT` (ADR 0339).
    pub fn tau(&self, c: usize) -> f32 {
        self.tau_of(c, &self.dirt[c * LAYERS..c * LAYERS + LAYERS])
    }
    /// exp(-`tau`) of the column with dirt `dirt`: 1 without dust (exp(-0) to the bit), which spares the bake's air
    /// an exp a column a step.
    fn dimmed(&self, c: usize, dirt: &[u32]) -> f32 {
        if dirt.iter().all(|&x| x == 0) { 1.0 } else { (-self.tau_of(c, dirt)).exp() }
    }
    /// `tau` with the column's dirt given.
    fn tau_of(&self, c: usize, dirt: &[u32]) -> f32 {
        let units: u64 = dirt.iter().map(|&x| x as u64).sum();
        (units as f64 * KG_PER_DIRT / self.area[c] as f64 * DUST_EXT) as f32
    }

    /// Lays `kg` of fine dust into the upper two layers of the columns within `reach_m` of unit direction `at` (body
    /// frame), nearer columns more (the column holding `at` alone when none is that near). Returns the units laid: a
    /// cell takes no more than `CELL_MAX`, the rest is not laid. `dirt_total` grows by exactly that.
    pub fn loft_dirt(&mut self, at: DVec3, kg: f64, reach_m: f64) -> u64 {
        let spread = self.spread(at, kg / KG_PER_DIRT, reach_m);
        put(&mut self.dirt, &spread)
    }

    /// As `loft_dirt` for `kg` of water vapour: the ledger grows by exactly the units it returns.
    pub fn loft_vap(&mut self, at: DVec3, kg: f64, reach_m: f64) -> u64 {
        let spread = self.spread(at, kg * 1000.0 / G_PER_UNIT, reach_m);
        put(&mut self.vap, &spread)
    }

    /// `units` shared over the columns within `reach_m` of `at`, weighted 1 - distance / reach, in whole units (largest
    /// remainders).
    fn spread(&self, at: DVec3, units: f64, reach_m: f64) -> Vec<(usize, u64)> {
        let units = if units.is_finite() { units.max(0.0).round() as u64 } else { 0 };
        let at = at.normalize_or(DVec3::Z);
        let near = (0..self.n).max_by(|&a, &b| self.dir[a].dot(at).total_cmp(&self.dir[b].dot(at))).unwrap_or(0);
        let mut w: Vec<(usize, f64)> = (0..self.n)
            .filter_map(|c| {
                let d = self.r * self.dir[c].dot(at).clamp(-1.0, 1.0).acos();
                (d < reach_m).then(|| (c, 1.0 - d / reach_m))
            })
            .collect();
        if w.is_empty() {
            w.push((near, 1.0));
        }
        let sum: f64 = w.iter().map(|x| x.1).sum();
        let share: Vec<f64> = w.iter().map(|&(_, x)| units as f64 * x / sum).collect();
        let mut out: Vec<(usize, u64)> = w.iter().zip(&share).map(|(&(c, _), s)| (c, s.floor() as u64)).collect();
        // what the floors left, a unit each to the largest remainders (a thin dust stays thin, not piled on one column)
        let left = units.saturating_sub(out.iter().map(|x| x.1).sum());
        let mut by: Vec<usize> = (0..out.len()).collect();
        by.sort_by(|&a, &b| (share[b] - share[b].floor()).total_cmp(&(share[a] - share[a].floor())).then(a.cmp(&b)));
        for &i in by.iter().cycle().take(left as usize) {
            out[i].1 += 1;
        }
        out
    }

    /// One step of `dt` seconds (air.md: 1 s live, the bake's longer).
    pub fn step(&mut self, dt: f32) {
        if self.p.momentum {
            return self.step_forces(dt);
        }
        self.step_by_passes(dt);
    }

    /// `step` pass by pass, each over the whole grid: the bands' step, and the fused step's reference.
    fn step_by_passes(&mut self, dt: f32) {
        self.sun_ground(dt);
        self.winds(dt);
        self.carry(dt);
        self.lift(dt);
        self.rain_and_land(dt);
        self.t += dt as f64;
    }

    /// `step` with the forces' wind, its passes fused: two sweeps of the pool a step in place of twelve (the hand-offs
    /// cost as much as the work on the 4 km bake's grid). The first is each column's wind, from its neighbours' heat
    /// and wind; the second all the rest of the step, a tile of columns at a time (`Tile`), each working out for
    /// itself the edges and the neighbours' caps it reads. Each value is the same operations on the same inputs as
    /// `step_by_passes`'s, the four layers side by side, so the same bits.
    fn step_forces(&mut self, dt: f32) {
        let (n, sun, sd) = (self.n, self.sun_now(), self.season());
        // the next step's sun, for its sweep run ahead on each column here, where it follows with nothing between
        let (sun_next, sd_next) = {
            let t = self.t;
            self.t += dt as f64;
            let next = (self.sun_now(), self.season());
            self.t = t;
            next
        };
        self.turn(dt);
        let gk = self.push_k();
        let mut sc = std::mem::take(&mut self.scratch);
        if sc.days.len() != n {
            sc.days = (0..n).map(|_| AtomicU32::new(0)).collect();
        }
        let threads = rayon::current_num_threads();
        if sc.tiles.0 != threads {
            sc.tiles = (threads, self.tiles(if threads == 1 { n } else { n.div_ceil(threads * TILES).max(SPLIT) }));
        }
        // the sun and the ground, then each column's heat over its layers (the pressure); done already when the step
        // before ran it on each column after its rain
        let pre = sc.pre.take();
        // (a step of another length cannot undo the sun already laid on its ground: a wrong `ahead` is a bug)
        assert!(pre.is_none() || pre == Some(dt), "the step before ran the sun for a step of {pre:?}, this one is {dt}");
        if pre.is_none() {
            let (mut tg, mut theta) = (std::mem::take(&mut self.tg), std::mem::take(&mut self.theta));
            sc.over.resize(n, [0.0; LAYERS]);
            {
                let (me, days) = (&*self, (sc.days_sd == Some((sd.to_bits(), self.p.s0.to_bits()))).then_some(&sc.days[..]));
                tg.par_iter_mut().zip(theta.par_chunks_mut(LAYERS)).zip(sc.over.par_iter_mut()).enumerate().with_min_len(SPLIT).for_each(|(c, ((tg, th), o))| {
                    let r = c * LAYERS..c * LAYERS + LAYERS;
                    me.sun_column_of(c, sun, sd, dt, tg, th, &me.cloud[r.clone()], me.snow[c], &me.dirt[r], days);
                    *o = heat_over(th, &me.thick[c * LAYERS..c * LAYERS + LAYERS]);
                });
            }
            (self.tg, self.theta) = (tg, theta);
        }
        // each column's wind by its forces
        sc.days_sd = None;
        sc.vel.resize(n * LAYERS * 2, 0.0);
        sc.v3_new.resize(n, [[0.0; LAYERS]; 3]);
        if !sc.v3_ok {
            sc.v3 = (0..n).map(|c| std::array::from_fn(|i| std::array::from_fn(|k| self.vel_at(c, k)[i]))).collect();
        }
        {
            let (me, over, v3, days) = (&*self, &sc.over, &sc.v3, &sc.days);
            sc.vel.par_chunks_mut(4 * LAYERS * 2).zip(sc.v3_new.par_chunks_mut(4)).enumerate().with_min_len(SPLIT / 4).for_each(|(i, (v, v3n))| {
                for c in (i * 4..me.n).take(4).filter(|&c| me.lat_first[c]) {
                    days[me.lat_at[c] as usize].store(day_sun(&me.p, me.lat_sc[c], sd_next).to_bits(), Relaxed);
                }
                me.four_winds(i * 4, over, v3, gk, dt, v, v3n);
            });
        }
        sc.days_sd = Some((sd_next.to_bits(), self.p.s0.to_bits()));
        std::mem::swap(&mut self.vel, &mut sc.vel);
        std::mem::swap(&mut sc.v3, &mut sc.v3_new);
        // the rest, a tile at a time: the carry into the other buffers, which become the state
        sc.theta.resize(n * LAYERS, 0.0);
        for b in [&mut sc.vap, &mut sc.cloud, &mut sc.dirt] {
            b.resize(n * LAYERS, 0);
        }
        let ahead = sc.ahead.take();
        let mut wind = std::mem::take(&mut self.wind);
        let (mut conv, mut tg) = (std::mem::take(&mut self.conv), std::mem::take(&mut self.tg));
        let (mut soil, mut snow) = (std::mem::take(&mut self.soil), std::mem::take(&mut self.snow));
        let (mut fell, mut runoff, mut dirt_down) = (std::mem::take(&mut self.fell), std::mem::take(&mut self.runoff), std::mem::take(&mut self.dirt_down));
        let to_sea: i64 = {
            let me = &*self;
            let dusty = me.dirt.iter().fold(0, |a, &d| a | d) != 0;
            let (v3, days) = (&sc.v3, &sc.days);
            let size = sc.tiles.1[0].columns.len();
            let mut winds = &mut wind[..];
            // (each tile's own slices of the arrays: the edges' are of uneven lengths)
            let mut parts = Vec::with_capacity(sc.tiles.1.len());
            let mut sums = sc.counting.then(|| sc.sums.chunks_mut(size));
            let columns = sc.theta.chunks_mut(size * LAYERS).zip(sc.vap.chunks_mut(size * LAYERS)).zip(sc.cloud.chunks_mut(size * LAYERS).zip(sc.dirt.chunks_mut(size * LAYERS)));
            let land = soil.chunks_mut(size).zip(snow.chunks_mut(size)).zip(fell.chunks_mut(size).zip(runoff.chunks_mut(size)).zip(dirt_down.chunks_mut(size)));
            let heat = tg.chunks_mut(size).zip(sc.over.chunks_mut(size)).zip(conv.chunks_mut(size * LAYERS));
            for (((tile, ((th, v), (cl, di))), ((soil, snow), ((fell, runoff), down))), ((tg, over), conv)) in sc.tiles.1.iter_mut().zip(columns).zip(land).zip(heat) {
                let (w, rest) = winds.split_at_mut(tile.own_edges.len() * LAYERS);
                winds = rest;
                let sums = sums.as_mut().map(|s| s.next().expect("a tile's sums"));
                parts.push(Part { tile, wind: w, th, v, cl, di, soil, snow, fell, runoff, down, tg, over, conv, sums });
            }
            let next = ahead.map(|dt2| (sun_next, sd_next, dt2, &days[..]));
            parts.into_par_iter().with_max_len(1).map(|p| me.step_tile(p, v3, dusty, dt, next)).sum()
        };
        self.sea += to_sea;
        (self.wind, self.conv, self.tg) = (wind, conv, tg);
        (self.soil, self.snow) = (soil, snow);
        (self.fell, self.runoff, self.dirt_down) = (fell, runoff, dirt_down);
        std::mem::swap(&mut self.theta, &mut sc.theta);
        std::mem::swap(&mut self.vap, &mut sc.vap);
        std::mem::swap(&mut self.cloud, &mut sc.cloud);
        std::mem::swap(&mut self.dirt, &mut sc.dirt);
        sc.pre = ahead;
        sc.v3_ok = true;
        self.scratch = sc;
        self.t += dt as f64;
    }

    /// The grid in tiles of `size` columns (`Tile`).
    fn tiles(&self, size: usize) -> Vec<Tile> {
        let mut first_edge = 0;
        (0..self.n)
            .step_by(size)
            .map(|c0| {
                let columns = c0..(c0 + size).min(self.n);
                // (the edges lie in the order of their first columns)
                let end = first_edge + self.edges[first_edge..].partition_point(|e| (e.a as usize) < columns.end);
                let own_edges = std::mem::replace(&mut first_edge, end)..end;
                let sides = |c: usize| &self.sides[self.adj_at[c] as usize..self.adj_at[c + 1] as usize];
                let mut ring: Vec<u32> = columns.clone().flat_map(|c| sides(c).iter().map(|s| s.to)).filter(|&o| !columns.contains(&(o as usize))).collect();
                ring.sort_unstable();
                ring.dedup();
                let mut edges: Vec<u32> = columns.clone().chain(ring.iter().map(|&o| o as usize)).flat_map(|c| sides(c).iter().map(|s| s.edge)).filter(|&e| !own_edges.contains(&(e as usize))).collect();
                edges.sort_unstable();
                edges.dedup();
                let edge_at = |e: u32| if own_edges.contains(&(e as usize)) { e as usize - own_edges.start } else { own_edges.len() + edges.binary_search(&e).unwrap() } as u32;
                let column_at = |c: u32| if columns.contains(&(c as usize)) { c as usize - columns.start } else { columns.len() + ring.binary_search(&c).unwrap() } as u32;
                let (mut near, mut near_at) = (Vec::new(), vec![0]);
                for c in columns.clone().chain(ring.iter().map(|&o| o as usize)) {
                    // (a ring column's neighbours past the ring are not read)
                    let own = columns.contains(&c);
                    near.extend(sides(c).iter().map(|s| Near { edge: edge_at(s.edge), to: if own { column_at(s.to) } else { 0 }, first: s.first }));
                    near_at.push(near.len() as u32);
                }
                let (ne, nc) = (own_edges.len() + edges.len(), columns.len() + ring.len());
                Tile { columns, own_edges, edges, near, near_at, wind: vec![[0.0; LAYERS]; ne], frac: vec![[0.0; LAYERS]; ne], scale: vec![[0.0; LAYERS]; nc] }
            })
            .collect()
    }

    /// `step_forces`' second sweep of a tile: its edges' wind and the share of its donor each moves, its columns' and
    /// their neighbours' caps on what they give, then column by column the carry, the lift, the rain and the land, the
    /// year's sums, and the next step's sun (`next`: the sun, its season, the step, the days by latitude). The water
    /// the sea gains.
    fn step_tile(&self, mut p: Part, v3: &[V3], dusty: bool, dt: f32, next: Next) -> i64 {
        let t = &mut *p.tile;
        for (i, e) in t.own_edges.clone().chain(t.edges.iter().map(|&e| e as usize)).enumerate() {
            (t.wind[i], t.frac[i]) = self.edge_lanes(&self.edges[e], v3, dt);
        }
        p.wind.copy_from_slice(t.wind[..t.own_edges.len()].as_flattened());
        for (i, near) in t.near_at.windows(2).enumerate() {
            // no cell gives more than 90 % of itself in a step (`give_scale`)
            let (mut out, zero) = (F4::all(0.0), F4::all(0.0));
            for s in &t.near[near[0] as usize..near[1] as usize] {
                let gives = F4::of(&t.wind[s.edge as usize]).ge(zero).same(s.first);
                out = out + gives.and(F4::of(&t.frac[s.edge as usize]));
            }
            t.scale[i] = out.gt(F4::all(0.9)).pick(F4::all(0.9) / out, F4::all(1.0)).get();
        }
        p.di.fill(0);
        let (n, mut sea) = (t.columns.len(), 0);
        for i in (0..n / 4 * 4).step_by(4) {
            sea += if dusty { self.four_columns::<3>(&mut p, i, dt, next) } else { self.four_columns::<2>(&mut p, i, dt, next) };
        }
        for i in n / 4 * 4..n {
            sea += self.one_column(&mut p, i, dt, next);
        }
        sea
    }

    /// `step_tile`'s work on its i-th column alone, by the reference's passes: those left over from its fours.
    fn one_column(&self, p: &mut Part, i: usize, dt: f32, next: Next) -> i64 {
        let (c, r) = (p.tile.columns.start + i, i * LAYERS..i * LAYERS + LAYERS);
        let (heat, held, conv) = self.carry_lanes::<3>(c, i, p.tile);
        let (th, v, cl, di, cv) = (four(&mut p.th[r.clone()]), four(&mut p.v[r.clone()]), four(&mut p.cl[r.clone()]), four(&mut p.di[r.clone()]), four(&mut p.conv[r]));
        (*th, *cv) = (heat.get(), conv.get());
        [*v, *cl, *di] = held.map(D4::to_units);
        lift_column(&self.p, &self.vol, cv, c, dt, th, v, cl, di);
        let sea = self.rain_column(c, p.tile.speed(i), dt, p.tg[i], th, v, cl, di, &mut p.soil[i], &mut p.snow[i], &mut p.fell[i], &mut p.runoff[i], &mut p.down[i]);
        if let Some(s) = &mut p.sums {
            s[i].add(th[0], p.fell[i], p.runoff[i], th[0] - self.cool[c * LAYERS]);
        }
        if let Some((sun, sd, dt2, days)) = next {
            self.sun_column_of(c, sun, sd, dt2, &mut p.tg[i], th, cl, p.snow[i], di, Some(days));
            p.over[i] = heat_over(th, &self.thick[c * LAYERS..c * LAYERS + LAYERS]);
        }
        sea
    }

    /// `one_column` of four columns side by side, the tile's i-th on: the carry a column at a time over its layers,
    /// then each layer over the columns, both ways of a branch worked out and the column's own taken. `T` is 2, or 3
    /// where the air holds dust. Whole units are f64s throughout, exact far past a cell's most.
    #[inline(always)]
    fn four_columns<const T: usize>(&self, q: &mut Part, i: usize, dt: f32, next: Next) -> i64 {
        let (p, t, f, d) = (&self.p, &*q.tile, F4::all, D4::all);
        let c = t.columns.start + i;
        let of = |v: &[f32]| F4::of(v[c..c + 4].try_into().unwrap());
        let layers = |v: &[f32]| F4::turned(from_fn(|j| F4::of(four_of(v, c + j))));
        let (vol, cool) = (layers(&self.vol), layers(&self.cool));
        let carried: [_; 4] = from_fn(|j| self.carry_lanes::<T>(c + j, i + j, t));
        for (conv, x) in q.conv[i * LAYERS..].as_chunks_mut::<LAYERS>().0.iter_mut().zip(&carried) {
            conv.copy_from_slice(&x.2.get());
        }
        let (mut th, conv) = (F4::turned(from_fn(|j| carried[j].0)), F4::turned(from_fn(|j| carried[j].2)));
        // (vapour, cloud, dirt; a layer; the columns)
        let mut w: [[D4; LAYERS]; T] = from_fn(|x| D4::turned(from_fn(|j| carried[j].1[x])));

        // `lift_column`
        let mut net = f(0.0);
        for k in 0..LAYERS - 1 {
            net = conv[k] + net;
            let up = (net / vol[k]).min(f(0.5));
            exchange_lanes(&mut th, &mut w, &vol, k, k + 1, up, up * vol[k], up.gt(f(0.0)));
            let down = ((f(0.0) - net) / vol[k + 1]).min(f(0.5));
            exchange_lanes(&mut th, &mut w, &vol, k + 1, k, down, down * vol[k + 1], down.gt(f(0.0)));
        }
        let top = conv[LAYERS - 1] + net;
        let share = (top / vol[LAYERS - 1]).min(f(0.5));
        exchange_lanes(&mut th, &mut w, &vol, LAYERS - 1, LAYERS - 2, share, share * vol[LAYERS - 1], top.gt(f(0.0)));
        let mix = f((p.convect * dt).min(0.5));
        for k in 0..LAYERS - 1 {
            let on = th[k].gt(th[k + 1]);
            let x = mix * vol[k].min(vol[k + 1]);
            exchange_lanes(&mut th, &mut w, &vol, k, k + 1, x / vol[k], x, on);
            exchange_lanes(&mut th, &mut w, &vol, k + 1, k, x / vol[k + 1], x, on);
        }

        // `evaporate`
        let four_of_mine = |v: &[f32]| F4::of(v[i..i + 4].try_into().unwrap());
        let units = |v: &[u32]| D4::units(v[i..i + 4].try_into().unwrap());
        let (none, per, volume) = (d(0.0), d(G_PER_UNIT), vol.map(F4::wide));
        let (area, water) = (of(&self.area), of(&self.water));
        let dry = f(1.0) - water;
        let mut tg = four_of_mine(q.tg);
        let t_ground = tg - f(p.lapse) * of(&self.ground).max(f(0.0));
        let speed = F4::of(&from_fn(|j| t.speed(i + j)));
        let sat = |t: F4| F4::of(&sats(p, t.get())).wide();
        let cap = (d(p.soil_m as f64) * area.wide() * d(4096.0) * dry.wide()).trunc();
        let mut soil = units(q.soil);
        let deficit = ((sat(t_ground) * volume[0] / per).trunc() - w[0][0]).max(none);
        let rate = (f(p.evap) * (f(1.0) + f(p.evap_wind) * speed) * f(dt)).wide().min(d(1.0));
        let from_sea = (deficit * rate * water.wide()).trunc();
        let from_soil = (deficit * rate * dry.wide() * (soil / cap.max(d(1.0))).min(d(1.0))).trunc().min(soil);
        w[0][0] = w[0][0] + (from_sea + from_soil);
        soil = soil - from_soil;
        // `rain_column`
        let mut rain = none;
        let (falls, washes) = (d((p.rain * dt).min(1.0) as f64), d((p.washout * dt).min(1.0) as f64));
        for k in 0..LAYERS {
            let holds = (sat(th[k] - cool[k]) * volume[k] / per).trunc();
            let room = holds - w[0][k];
            let to_cloud = none.gt(room).pick(none - room, none - w[1][k].min(room));
            let cloud = w[1][k] + to_cloud;
            th[k] = th[k] + f(p.latent) * (to_cloud * per / volume[k]).narrow();
            let over = cloud - (d(p.cloud_max as f64) * volume[k] / per).trunc();
            let rained = (over * falls).trunc().only(over.gt(none));
            (w[0][k], w[1][k]) = (w[0][k] - to_cloud, cloud - rained);
            rain = rain + rained;
            if T > 2 {
                let wash = (w[2][k] * washes).trunc().only(over.gt(none));
                w[2][k] = w[2][k] - wash;
                let down = units(q.down) + wash;
                q.down[i..i + 4].copy_from_slice(&down.to_units());
            }
        }
        // `land`
        let surface = th[0] - cool[0];
        let on_land = (rain * dry.wide()).trunc();
        let freezes = f(0.0).gt(surface).mask();
        let mut snow = units(q.snow) + on_land.only(freezes);
        let mut s = soil + freezes.pick(none, on_land);
        let melt = (snow * (f(p.melt) * t_ground * f(dt)).wide().min(d(1.0))).ceil().min(snow).only(t_ground.gt(f(0.0)).mask());
        snow = snow - melt;
        s = s + melt;
        let seep = (s * d((p.seep * dt).min(1.0) as f64)).trunc();
        let ran = seep + (s - seep - cap).max(none);
        q.fell[i..i + 4].copy_from_slice(&rain.to_units());
        q.runoff[i..i + 4].copy_from_slice(&ran.to_units());
        q.soil[i..i + 4].copy_from_slice(&(s - ran).to_units());
        q.snow[i..i + 4].copy_from_slice(&snow.to_units());
        let sea: f64 = ((rain - on_land) + ran - from_sea).get().iter().sum();

        if let Some(sums) = &mut q.sums {
            let (th, t) = (th[0].get(), surface.get());
            for (j, s) in sums[i..i + 4].iter_mut().enumerate() {
                s.add(th[j], q.fell[i + j], q.runoff[i + j], t[j]);
            }
        }
        // `sun_column_of`, the next step's
        if let Some((sun, _, dt, days)) = next {
            let per_m2 = (w[1][0] + w[1][1] + w[1][2] + w[1][3]).narrow() / area;
            let cover = per_m2 / (per_m2 + f(p.cover_half));
            let (ice, ones) = (of(&self.ice), f(1.0));
            let land = (snow.narrow() / area).gt(f(20.0)).pick(f(p.alb_snow), f(p.alb_land));
            let alb = ice * f(p.alb_snow) + (ones - ice) * (water * f(p.alb_sea) + dry * land);
            let dir = |x: fn(&DVec3) -> f64| D4::of(&from_fn(|j| x(&self.dir[c + j])));
            let cos = (dir(|v| v.x) * d(sun.x) + dir(|v| v.y) * d(sun.y) + dir(|v| v.z) * d(sun.z)).max(none).narrow();
            let dimmed = if T > 2 {
                let dirt = D4::turned(w[2]).map(D4::to_units);
                F4::of(&from_fn(|j| self.dimmed(c + j, &dirt[j])))
            } else {
                ones
            };
            let s_abs = f(p.s0) * cos * (ones - alb) * (ones - f(p.cloud_shade) * cover) * dimmed + f(p.olr_b * p.heat);
            let olr = (f(p.olr_a) + f(p.olr_b) * tg) * (ones - f(p.cloud_trap) * cover);
            let h = f(p.exchange) * (tg - th[0]);
            let heat = water * f(p.cap_sea) + dry * f(p.cap_land);
            tg = tg + f(dt) * (s_abs - olr - h) / heat;
            // (`on_ice`, `balance_of`)
            let icy = ice.gt(f(0.0));
            tg = icy.pick(ice * tg.min(f(p.lapse) * of(&self.ground).max(f(0.0))) + (ones - ice) * tg, tg);
            q.tg[i..i + 4].copy_from_slice(&tg.get());
            let thick = layers(&self.thick);
            th[0] = th[0] + f(dt) * h / (f(p.cap_air) * thick[0]);
            let day = F4::of(&from_fn(|j| f32::from_bits(days[self.lat_at[c + j] as usize].load(Relaxed))));
            let open = water * f(p.alb_sea) + dry * f(p.alb_land);
            let alb = icy.pick(ice * f(p.alb_snow) + (ones - ice) * open, open);
            let eq = (day * (ones - alb) * f(0.8) - f(p.olr_a)) / f(p.olr_b);
            let re = f(0.6) * eq + f(0.4 * 10.0) + f(p.heat);
            for k in 1..LAYERS {
                th[k] = th[k] + (re + f(p.stable * k as f32) - th[k]) * f(dt * p.relax_up);
            }
            // `heat_over`
            let (mut over, mut above) = ([f(0.0); LAYERS], f(0.0));
            for k in (0..LAYERS).rev() {
                let t = th[k] - f(MOMENTUM_T0 - 273.15);
                over[k] = above + f(0.5) * t * thick[k];
                above = above + t * thick[k];
            }
            for (o, x) in q.over[i..i + 4].iter_mut().zip(F4::turned(over)) {
                *o = x.get();
            }
        }

        let r = i * LAYERS..(i + 4) * LAYERS;
        for (to, x) in q.th[r.clone()].as_chunks_mut::<LAYERS>().0.iter_mut().zip(F4::turned(th)) {
            to.copy_from_slice(&x.get());
        }
        for (to, x) in [&mut *q.v, &mut *q.cl, &mut *q.di].into_iter().zip(w) {
            for (to, x) in to[r.clone()].as_chunks_mut::<LAYERS>().0.iter_mut().zip(D4::turned(x)) {
                to.copy_from_slice(&x.to_units());
            }
        }
        sea as i64
    }

    /// `edge_wind` and `frac_of` of an edge, its layers side by side.
    #[inline(always)]
    fn edge_lanes(&self, e: &Edge, v3: &[V3], dt: f32) -> ([f32; LAYERS], [f32; LAYERS]) {
        let (a, b, n) = (&v3[e.a as usize], &v3[e.b as usize], e.normal.to_array());
        let along = |i: usize| D4::all(0.5) * (D4::of(&a[i]) + D4::of(&b[i])) * D4::all(n[i]);
        let w = (along(0) + along(1) + along(2)).narrow();
        let u = w * F4::of(&e.gate);
        let vol = u.ge(F4::all(0.0)).pick(F4::of(four_of(&self.vol, e.a as usize)), F4::of(four_of(&self.vol, e.b as usize)));
        (w.get(), (u.abs() * F4::all(dt) * F4::all(e.width) * F4::of(&e.t) / vol).get())
    }

    /// `carried` of column c (its tile's i-th), its layers side by side: its heat, its vapour, cloud and (`T` 3) dirt
    /// in whole units, and the volume it gained.
    #[inline(always)]
    fn carry_lanes<const T: usize>(&self, c: usize, i: usize, t: &Tile) -> (F4, [D4; T], F4) {
        let amounts: [&[u32]; T] = from_fn(|x| [&self.vap[..], &self.cloud, &self.dirt][x]);
        let (zero, vol, theta, own_scale) = (F4::all(0.0), F4::of(four_of(&self.vol, c)), F4::of(four_of(&self.theta, c)), F4::of(&t.scale[i]));
        let own = amounts.map(|a| D4::units(four_of(a, c)));
        let (mut held, mut vout, mut vin, mut heat_in) = (own, zero, zero, zero);
        for (s, side) in t.near(i).iter().zip(&self.sides[self.adj_at[c] as usize..]) {
            let (o, e) = (side.to as usize, s.edge as usize);
            let gives = F4::of(&t.wind[e]).ge(zero).same(s.first);
            let x = F4::of(&t.frac[e]) * gives.pick(own_scale, F4::of(&t.scale[s.to as usize]));
            vout = vout + gives.and(x * vol);
            let comes = gives.pick(zero, x * F4::of(four_of(&self.vol, o)));
            vin = vin + comes;
            heat_in = heat_in + comes * F4::of(four_of(&self.theta, o));
            let (x, gives) = (x.wide(), gives.mask());
            for (j, amount) in amounts.iter().enumerate() {
                let moved = (gives.pick(own[j], D4::units(four_of(amount, o))) * x).trunc();
                held[j] = held[j] + gives.pick(D4::all(0.0) - moved, moved);
            }
        }
        let stay = vol - vout;
        ((theta * stay + heat_in) / (stay + vin), held, vin - vout)
    }

    /// `column_wind` of the four columns from c on (past the grid's last, that one again), from the columns' vectors
    /// `v3`: the new wind into `out`, east and north a layer, and as vectors (`Scratch::v3`). The pushes over a column's
    /// sides a column at a time, its layers side by side; the rest, one long chain, a layer at a time over the columns.
    /// Each value by the reference's operations in their order.
    #[inline(always)]
    fn four_winds(&self, c: usize, over: &[[f32; LAYERS]], v3: &[V3], gk: f64, dt: f32, out: &mut [f32], new: &mut [V3]) {
        let (p, d) = (&self.p, D4::all);
        let at: [usize; 4] = from_fn(|j| (c + j).min(self.n - 1));
        let of = |x: &dyn Fn(usize) -> f64| D4::of(&at.map(x));
        let xyz = |v: &V3| [D4::of(&v[0]), D4::of(&v[1]), D4::of(&v[2])];
        let dot = |a: &[D4; 3], b: &[D4; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        // the push toward where the column over is warmer, (g / T0) grad(sum theta h), and the mixing sideways: the
        // Laplacian over the edges, each neighbour's wind laid on this column's plane
        let (mut push, mut lap, mut weights) = ([[d(0.0); 3]; 4], [[d(0.0); 3]; 4], [0f64; 4]);
        for (j, &c) in at.iter().enumerate() {
            let (here, up, v0) = (F4::of(&over[c]), self.dir[c].to_array().map(d), xyz(&v3[c]));
            let (mut pu, mut la) = (push[j], lap[j]);
            for s in &self.sides[self.adj_at[c] as usize..self.adj_at[c + 1] as usize] {
                let x = (F4::all(0.5) * (F4::of(&over[s.to as usize]) - here) * F4::all(s.width)).wide();
                let o = xyz(&v3[s.to as usize]);
                let (od, mix) = (dot(&o, &up), d(s.mix));
                for i in 0..3 {
                    pu[i] = pu[i] + d(s.out[i]) * x;
                    la[i] = la[i] + ((o[i] - up[i] * od) - v0[i]) * mix;
                }
                weights[j] += s.mix;
            }
            (push[j], lap[j]) = (pu, la);
        }
        // (from here x, y, z; a layer; the columns)
        let over_columns = |v: &[[D4; 3]; 4]| -> [[D4; LAYERS]; 3] { from_fn(|i| D4::turned(from_fn(|j| v[j][i]))) };
        let (push, lap, v0) = (over_columns(&push), over_columns(&lap), over_columns(&at.map(|c| xyz(&v3[c]))));
        let up = [of(&|c| self.dir[c].x), of(&|c| self.dir[c].y), of(&|c| self.dir[c].z)];
        let (area, step) = (of(&|c| self.area[c] as f64), d(dt as f64));
        let h = F4::turned(at.map(|c| F4::of(four_of(&self.thick, c)))).map(F4::wide);
        let g = d(gk) / area;
        let push: [[D4; 3]; LAYERS] = from_fn(|k| {
            let x: [D4; 3] = from_fn(|i| push[i][k] * g);
            let along = dot(&x, &up);
            from_fn(|i| x[i] - up[i] * along)
        });
        let (mut hs, mut mean) = (d(0.0), [d(0.0); 3]);
        for k in 0..LAYERS {
            hs = hs + h[k];
            mean = from_fn(|i| mean[i] + push[k][i] * h[k]);
        }
        let mean = mean.map(|x| x / hs);
        let (cs, sn) = (of(&|c| self.rot.1[c].0), of(&|c| self.rot.1[c].1));
        let mixed = if p.k_side > 0.0 { (d(p.k_side as f64 * dt as f64) / area).min(d(0.25) / D4::of(&weights).max(d(1e-9))) } else { d(0.0) };
        let mut v: [[D4; 3]; LAYERS] = from_fn(|k| {
            let x: [D4; 3] = from_fn(|i| v0[i][k] + (push[k][i] - mean[i]) * step);
            // -f up x V through the step
            from_fn(|i| {
                let (a, b) = ((i + 1) % 3, (i + 2) % 3);
                x[i] * cs - (up[a] * x[b] - x[a] * up[b]) * sn + lap[i][k] * mixed
            })
        });
        // mixing between layers
        let share = h.map(|h| step / h);
        for k in 0..LAYERS - 1 {
            let apart = d(0.5) * (h[k] + h[k + 1]);
            for i in 0..3 {
                let tau = d(p.k_mix as f64) * (v[k + 1][i] - v[k][i]) / apart;
                v[k][i] = v[k][i] + tau * share[k];
                v[k + 1][i] = v[k + 1][i] - tau * share[k + 1];
            }
        }
        // the ground's drag on the surface layer, implicit
        let s = d(1.0) + step * of(&|c| self.drag[c]) * dot(&v[0], &v[0]).sqrt() / h[0];
        v[0] = v[0].map(|x| x / s);
        let axis = |x: &dyn Fn(&(DVec3, DVec3)) -> DVec3| [of(&|c| x(&self.axes[c]).x), of(&|c| x(&self.axes[c]).y), of(&|c| x(&self.axes[c]).z)];
        let (ex, ey) = (axis(&|a| a.0), axis(&|a| a.1));
        let (mut us, mut ws, mut vs) = ([F4::all(0.0); LAYERS], [F4::all(0.0); LAYERS], [[d(0.0); LAYERS]; 3]);
        for k in 0..LAYERS {
            let len = d(30.0) / dot(&v[k], &v[k]).sqrt().max(d(30.0));
            let v = v[k].map(|x| x * len);
            (us[k], ws[k]) = (dot(&v, &ex).narrow(), dot(&v, &ey).narrow());
            let (u, w) = (us[k].wide(), ws[k].wide());
            for i in 0..3 {
                vs[i][k] = ex[i] * u + ey[i] * w;
            }
        }
        let (us, ws, vs) = (F4::turned(us), F4::turned(ws), vs.map(D4::turned));
        for (j, (out, new)) in out.as_chunks_mut::<{ LAYERS * 2 }>().0.iter_mut().zip(new).enumerate() {
            for (k, (u, w)) in us[j].get().into_iter().zip(ws[j].get()).enumerate() {
                (out[2 * k], out[2 * k + 1]) = (u, w);
            }
            *new = from_fn(|i| vs[i][j].get());
        }
    }

    /// The spin's turn through a step of `dt` (`rot`), made when the step changes.
    fn turn(&mut self, dt: f32) {
        if self.rot.0 != dt {
            let f = |c: usize| 2.0 * self.p.spin as f64 * self.dir[c].z;
            self.rot = (dt, (0..self.n).map(|c| ((f(c) * dt as f64).cos(), (f(c) * dt as f64).sin())).collect());
        }
    }

    /// The pressure's push per heat over a layer (`momentum`).
    fn push_k(&self) -> f64 {
        // the share is stated for a body of PUSH_AT m; a larger one's equator-to-pole contrast spreads over more ground
        (self.p.g / MOMENTUM_T0 * self.p.push_scale) as f64 * self.r / PUSH_AT
    }

    /// Passes 1 and 2: sunlight by the sun's height less cloud and reflection; the ground's balance; the
    /// ground warms the surface air; the upper layers relax toward a stable column.
    fn sun_ground(&mut self, dt: f32) {
        let (sun, sd) = (self.sun_now(), self.season());
        let (mut tg, mut theta) = (std::mem::take(&mut self.tg), std::mem::take(&mut self.theta));
        let me = &*self;
        tg.par_iter_mut().zip(theta.par_chunks_mut(LAYERS)).enumerate().for_each(|(c, (tg, th))| me.sun_column(c, sun, sd, dt, tg, th));
        (self.tg, self.theta) = (tg, theta);
    }

    /// `sun_ground` of column c: its ground heat `tg` and its layers' `th` (taken out of the grid).
    fn sun_column(&self, c: usize, sun: DVec3, sd: f32, dt: f32, tg: &mut f32, th: &mut [f32]) {
        let r = c * LAYERS..c * LAYERS + LAYERS;
        self.sun_column_of(c, sun, sd, dt, tg, th, &self.cloud[r.clone()], self.snow[c], &self.dirt[r], None);
    }

    /// `sun_column` with the column's cloud, snow and dirt given (taken out of the grid).
    #[allow(clippy::too_many_arguments)]
    /// `days`: the sun's day per latitude at `sd` (`Scratch::days`), else made here.
    fn sun_column_of(&self, c: usize, sun: DVec3, sd: f32, dt: f32, tg: &mut f32, th: &mut [f32], cloud: &[u32], snow: u32, dirt: &[u32], days: Option<&[AtomicU32]>) {
        let p = &self.p;
        let me = self;
        let (cover, alb) = me.cover_albedo_of(c, cloud, snow);
        let w = me.water[c];
        let cos = me.dir[c].dot(sun).max(0.0) as f32;
        // the dust aloft lets exp(-tau) of the sunlight through (ADR 0339): the rest it reflects or takes in.
        // shortcut: what it takes in is not given to the upper air, and its slant path is not longer at a low sun;
        // a warmed stratosphere and a dimmer dawn when the impact winter wants them
        let s_abs = p.s0 * cos * (1.0 - alb) * (1.0 - p.cloud_shade * cover) * me.dimmed(c, dirt) + p.olr_b * p.heat;
        let olr = (p.olr_a + p.olr_b * *tg) * (1.0 - p.cloud_trap * cover);
        let h = p.exchange * (*tg - th[0]);
        let cap = w * p.cap_sea + (1.0 - w) * p.cap_land;
        *tg = me.on_ice(c, *tg + dt * (s_abs - olr - h) / cap);
        th[0] += dt * h / (p.cap_air * me.thick[c * LAYERS]);
        let day = match days {
            Some(d) => f32::from_bits(d[me.lat_at[c] as usize].load(Relaxed)),
            None => day_sun(p, me.lat_sc[c], sd),
        };
        let re = balance_of(p, day, w, me.ice[c]) + p.heat;
        for k in 1..LAYERS {
            th[k] += (re + p.stable * k as f32 - th[k]) * (dt * p.relax_up);
        }
    }

    /// Column c's cloud cover (0 to 1) and its ground's albedo: sea, ice, lying snow or bare land by their shares.
    fn cover_albedo(&self, c: usize) -> (f32, f32) {
        self.cover_albedo_of(c, &self.cloud[c * LAYERS..c * LAYERS + LAYERS], self.snow[c])
    }

    /// `cover_albedo` with the column's cloud and snow given.
    fn cover_albedo_of(&self, c: usize, cloud: &[u32], snow: u32) -> (f32, f32) {
        let p = &self.p;
        let ctot: u32 = cloud.iter().sum();
        let per_m2 = ctot as f32 / self.area[c];
        let cover = per_m2 / (per_m2 + p.cover_half);
        let snowy = snow as f32 / self.area[c] > 20.0;
        let (w, ice) = (self.water[c], self.ice[c]);
        let open = w * p.alb_sea + (1.0 - w) * if snowy { p.alb_snow } else { p.alb_land };
        (cover, ice * p.alb_snow + (1.0 - ice) * open)
    }

    /// Ground potential temperature `tg` of column c with its ice held at its melting point: the ice's share of the
    /// column no warmer than the potential temperature of 0 C at its height (the surplus melts ice, as a sheet's
    /// surface stays at 0 C all summer).
    fn on_ice(&self, c: usize, tg: f32) -> f32 {
        let ice = self.ice[c];
        if ice <= 0.0 {
            return tg;
        }
        let melt = self.p.lapse * self.ground[c].max(0.0);
        ice * tg.min(melt) + (1.0 - ice) * tg
    }

    /// Sets each column's ice share (`ice`), 0 to 1.
    pub fn set_ice(&mut self, ice: Vec<f32>) {
        assert_eq!(ice.len(), self.n);
        self.ice = ice.into_iter().map(|x| x.clamp(0.0, 1.0)).collect();
    }

    /// Jumps the clock `span` seconds on without the full steps (a time warp faster than the steps keep up with),
    /// the heat following the sun over it: each column's heat runs on by its own passes (the sun at its day's mean,
    /// the hours of a long jump averaging out; the ground with its surface air, the upper layers toward their
    /// balance, the convection between them) twice, once with the sun going on through the jump and once with it
    /// held where the jump began, and the column takes the difference: what the season changed, the rest of its
    /// heat (the rain's, the carry's) as the steps left it. In substeps of `SKIP_DT` over the last `SKIP_MEMORY`
    /// seconds (the heat forgets what came before; the clock jumps over it). The wind and the water are left: the
    /// steps after the jump bring them on. `heat`: the heat laid on (`Params::heat`) from now, the held run keeping the
    /// one the grid had, so a heat changed is followed over the jump too (the review: it cancelled).
    pub fn skip(&mut self, span: f64, heat: f32) {
        if span <= 0.0 {
            return;
        }
        let (run, to) = (span.min(SKIP_MEMORY), self.t + span);
        let sd0 = self.season();
        self.t += span - run;
        let k = (run / SKIP_DT).ceil().max(1.0) as usize;
        let dt = (run / k as f64) as f32;
        let sds: Vec<f32> = (0..k)
            .map(|i| {
                self.t = to - run + i as f64 * dt as f64;
                self.season()
            })
            .collect();
        self.t = to;
        let (mut tg, mut theta) = (std::mem::take(&mut self.tg), std::mem::take(&mut self.theta));
        let heat_now = heat;
        let me = &*self;
        let p = &me.p;
        tg.par_iter_mut().zip(theta.par_chunks_mut(LAYERS)).enumerate().for_each(|(c, (tg, th))| {
            let (cover, alb) = me.cover_albedo(c);
            let w = me.water[c];
            let cap = w * p.cap_sea + (1.0 - w) * p.cap_land;
            let vl = &me.vol[c * LAYERS..c * LAYERS + LAYERS];
            // (the dust's dimming as `sun_ground`'s, held over the jump)
            let clear = (-me.tau(c)).exp();
            let heat = |sd: &mut dyn Iterator<Item = f32>, laid: f32| {
                let (mut g, mut t) = (*tg, [th[0], th[1], th[2], th[3]]);
                for sd in sd {
                    let s_abs = day_sun(p, me.lat_sc[c], sd) * (1.0 - alb) * (1.0 - p.cloud_shade * cover) * clear + p.olr_b * laid;
                    let olr = (p.olr_a + p.olr_b * g) * (1.0 - p.cloud_trap * cover);
                    let h = p.exchange * (g - t[0]);
                    g = me.on_ice(c, g + dt * (s_abs - olr - h) / cap);
                    t[0] += dt * h / (p.cap_air * me.thick[c * LAYERS]);
                    let re = balance(p, me.lat_sc[c], w, me.ice[c], sd) + laid;
                    for k in 1..LAYERS {
                        t[k] += (re + p.stable * k as f32 - t[k]) * (dt * p.relax_up);
                    }
                    // the convection of `lift`, its heat alone (the water stays where the steps left it)
                    for k in 0..LAYERS - 1 {
                        if t[k] > t[k + 1] {
                            let x = (p.convect * dt).min(0.5) * vl[k].min(vl[k + 1]);
                            t[k + 1] = (t[k + 1] * vl[k + 1] + t[k] * x) / (vl[k + 1] + x);
                            t[k] = (t[k] * vl[k] + t[k + 1] * x) / (vl[k] + x);
                        }
                    }
                }
                (g, t)
            };
            let (g1, t1) = heat(&mut sds.iter().copied(), heat_now);
            let (g0, t0) = heat(&mut std::iter::repeat_n(sd0, k), p.heat);
            *tg = me.on_ice(c, *tg + g1 - g0);
            for k in 0..LAYERS {
                th[k] += t1[k] - t0[k];
            }
        });
        (self.tg, self.theta) = (tg, theta);
        self.p.heat = heat;
    }

    /// Pass 3: the wind relaxes toward the bands plus a breeze toward warmer columns, gated by the ground.
    fn winds(&mut self, dt: f32) {
        if self.p.momentum {
            return self.momentum(dt);
        }
        let p = &self.p;
        let (edges, theta) = (&self.edges, &self.theta);
        let r = (dt * p.wind_relax).min(1.0);
        let sd = self.season();
        let dec = sd.asin();
        self.wind.par_chunks_mut(LAYERS).zip(edges.par_iter()).for_each(|(w, e)| {
            let d = theta[e.b as usize * LAYERS] - theta[e.a as usize * LAYERS];
            // trades, westerlies, polar easterlies, moved toward the sun (none at the poles) and harder in
            // winter; toward the equator in the tropics, poleward in the middle latitudes, back aloft
            let phi = e.phi - p.season_shift * dec * e.phi.cos();
            let s = 1.0 - p.season_wind * e.phi.sin() * sd;
            let (cu, sv) = (-(3.0 * phi).cos() * s * e.east, -(6.0 * phi).sin() * s * e.north);
            for k in 0..LAYERS {
                let breeze = match k {
                    0 => p.thermal * d,
                    1 => -0.5 * p.thermal * d,
                    _ => 0.0,
                };
                let band = p.band_u[k] * cu + p.band_v[k] * sv;
                let target = ((band + breeze) * e.gate[k]).clamp(-12.0, 12.0);
                w[k] += (target - w[k]) * r;
            }
        });
    }

    /// Takes a coarser grid's wind (ADR 0264): each column the wind of its `parent` column of `from`, laid on its own
    /// east and north; with the bands, nothing (their wind settles in minutes).
    pub fn take_wind(&mut self, from: &Air, parent: &[usize]) {
        if !(self.p.momentum && from.p.momentum) {
            return;
        }
        for c in 0..self.n {
            let (p, (ex, ey)) = (parent[c], self.axes[c]);
            let (px, py) = from.axes[p];
            for k in 0..LAYERS {
                let (i, j) = ((c * LAYERS + k) * 2, (p * LAYERS + k) * 2);
                let v = px * from.vel[j] as f64 + py * from.vel[j + 1] as f64;
                (self.vel[i], self.vel[i + 1]) = (v.dot(ex) as f32, v.dot(ey) as f32);
            }
        }
        self.draw();
    }

    /// Each edge's wind per layer, the mean of its two columns' (`vel`) along its normal: ungated, as the gate blocks
    /// what the wind carries (`carry`), not the wind's state, or a hillside would take its share every step.
    fn draw(&mut self) {
        self.scratch.v3_ok = false;
        let mut wind = std::mem::take(&mut self.wind);
        let me = &*self;
        wind.par_chunks_mut(LAYERS).enumerate().for_each(|(e, w)| w.copy_from_slice(&me.edge_wind(e)));
        self.wind = wind;
    }

    /// Column c's wind in layer k as a vector, east * u + north * v (`vel`).
    fn vel_at(&self, c: usize, k: usize) -> DVec3 {
        let (ex, ey) = self.axes[c];
        let i = (c * LAYERS + k) * 2;
        ex * self.vel[i] as f64 + ey * self.vel[i + 1] as f64
    }

    /// `draw` of edge e: its wind per layer from its columns' `vel`.
    fn edge_wind(&self, e: usize) -> [f32; LAYERS] {
        let e = &self.edges[e];
        std::array::from_fn(|k| (0.5 * (self.vel_at(e.a as usize, k) + self.vel_at(e.b as usize, k))).dot(e.normal) as f32)
    }

    /// Pass 3 by the wind's forces (ADR 0264). Each column's wind per layer, a vector (`vel`), is pushed by the
    /// pressure gradient, turned by the spin and mixed and dragged, then each edge's wind is the mean of its two columns' along its normal (the ground's gate lets through its share of what it
    /// carries, `carry`).
    /// - **Pressure:** hydrostatic under a rigid lid at the top of the grid: the pressure over the lid's at a layer's
    ///   middle, over the air's density, is -(g/T0) times the heat (theta over T0, K) the column holds over
    ///   it, sum of (theta - T0) h; so a warm column's surface air is low and air flows in at the bottom and out aloft. Its
    ///   column mean is taken off each column's push (the lid carries no flow of the whole column: the air does not
    ///   pile up). The gradient across a column is Green-Gauss over its edges.
    /// - **Coriolis:** -2 Omega x V turned exactly through the step (a rotation by f dt about the local up), stable at
    ///   any step.
    /// - **Mixing and drag:** momentum diffuses between layers at `k_mix` and between columns at `k_side`; the surface layer is dragged by C_d |V| / h
    ///   (implicit), C_d = (kappa / ln(z / z0))^2 at its middle, z0 by the column's open water (log-mean).
    /// shortcut: momentum is not carried by the wind (no advection of it), and the upper air's heat still relaxes to
    /// its radiative balance, so the overturning does not warm the air it sinks into.
    fn momentum(&mut self, dt: f32) {
        self.turn(dt);
        let gk = self.push_k();
        debug_assert_eq!(self.vel.len(), self.wind.len(), "two edges a column");
        // the heat over each layer's middle, sum of (theta - T0) h (the lid's pressure less this, times g / T0)
        let over: Vec<[f32; LAYERS]> = (0..self.n)
            .into_par_iter()
            .map(|c| heat_over(&self.theta[c * LAYERS..c * LAYERS + LAYERS], &self.thick[c * LAYERS..c * LAYERS + LAYERS]))
            .collect();
        let me = &*self;
        let new: Vec<[f32; LAYERS * 2]> = (0..self.n).into_par_iter().map(|c| me.column_wind(c, &over, gk, dt)).collect();
        // the wind kept as the columns' vectors, |V| at most 30 m/s: drawn to the edges each step, never fitted back
        // (the round trip with the spin's turn grew a pattern by about 1 % a step)
        self.vel = new.concat();
        self.draw();
    }

    /// `momentum`'s new wind of column c, east and north per layer, from every column's heat over its layers (`over`).
    fn column_wind(&self, c: usize, over: &[[f32; LAYERS]], gk: f64, dt: f32) -> [f32; LAYERS * 2] {
        let p = &self.p;
        let (edges, adj_at, adj, area, thick) = (&self.edges, &self.adj_at, &self.adj, &self.area, &self.thick);
        let (dir, axes, side, drag, rot) = (&self.dir, &self.axes, &self.side, &self.drag, &self.rot.1);
        let up = dir[c];
        let (lo, hi) = (adj_at[c] as usize, adj_at[c + 1] as usize);
        // the push toward where the column over is warmer: (g / T0) grad(sum theta h)
        let mut push = [DVec3::ZERO; LAYERS];
        for &e in &adj[lo..hi] {
            let ed = &edges[e as usize];
            let (o, out) = if ed.a as usize == c { (ed.b as usize, ed.normal) } else { (ed.a as usize, -ed.normal) };
            for k in 0..LAYERS {
                push[k] += out * (0.5 * (over[o][k] - over[c][k]) * ed.width) as f64;
            }
        }
        let (mut hs, mut mean) = (0f64, DVec3::ZERO);
        for k in 0..LAYERS {
            push[k] *= gk / area[c] as f64;
            push[k] -= up * push[k].dot(up);
            let h = thick[c * LAYERS + k] as f64;
            (hs, mean) = (hs + h, mean + push[k] * h);
        }
        let mean = mean / hs;
        let (cs, sn) = rot[c];
        let (ex, ey) = axes[c];
        let v0: [DVec3; LAYERS] = std::array::from_fn(|k| self.vel_at(c, k));
        let mut v = v0;
        for k in 0..LAYERS {
            let x = v[k] + (push[k] - mean) * dt as f64;
            // -f up x V through the step
            v[k] = x * cs - up.cross(x) * sn;
        }
        // mixing sideways: the Laplacian over the edges, each neighbour's wind laid on this column's plane
        if p.k_side > 0.0 {
            let mut lap = [DVec3::ZERO; LAYERS];
            for &e in &adj[lo..hi] {
                let ed = &edges[e as usize];
                let o = if ed.a as usize == c { ed.b as usize } else { ed.a as usize };
                let w = side[e as usize];
                for k in 0..LAYERS {
                    let vo = self.vel_at(o, k);
                    let vo = vo - up * vo.dot(up);
                    lap[k] += (vo - v0[k]) * w;
                }
            }
            // explicit, so held under its stability bound (the sum of the weights times k dt over the area under a
            // quarter): shortcut: a finer grid than about 30 m cells mixes less than k_side, then implicit
            let ws: f64 = adj[lo..hi].iter().map(|&e| side[e as usize]).sum();
            let kdt = (p.k_side as f64 * dt as f64 / area[c] as f64).min(0.25 / ws.max(1e-9));
            for k in 0..LAYERS {
                v[k] += lap[k] * kdt;
            }
        }
        // mixing between layers (explicit; dt k / (h d) is a few hundredths)
        for k in 0..LAYERS - 1 {
            let (h0, h1) = (thick[c * LAYERS + k] as f64, thick[c * LAYERS + k + 1] as f64);
            let tau = p.k_mix as f64 * (v[k + 1] - v[k]) / (0.5 * (h0 + h1));
            v[k] += tau * (dt as f64 / h0);
            v[k + 1] -= tau * (dt as f64 / h1);
        }
        // the ground's drag on the surface layer, implicit
        let h0 = thick[c * LAYERS] as f64;
        let cd = drag[c];
        v[0] /= 1.0 + dt as f64 * cd * v[0].length() / h0;
        let mut out = [0f32; LAYERS * 2];
        for k in 0..LAYERS {
            let v = v[k] * (30.0 / v[k].length().max(30.0));
            (out[2 * k], out[2 * k + 1]) = (v.dot(ex) as f32, v.dot(ey) as f32);
        }
        out
    }

    /// Pass 4: heat, vapour, cloud and dirt move with the wind between neighbours, upwind, in whole units.
    /// A cell gives `frac` of what it holds through an edge; the same number is computed from both sides.
    fn carry(&mut self, dt: f32) {
        let ne = self.edges.len();
        // the share of the donor's volume each edge moves, per layer
        let frac: Vec<f32> = (0..ne * LAYERS).into_par_iter().map(|i| self.frac_of(i / LAYERS, i % LAYERS, self.wind[i], dt)).collect();
        // no cell gives more than 90 % of itself in a step
        let scale: Vec<f32> = (0..self.n * LAYERS).into_par_iter().map(|ck| self.give_scale(&frac, ck)).collect();
        let out: Vec<(f32, u32, u32, u32, f32)> = (0..self.n * LAYERS).into_par_iter().map(|ck| self.carried(&frac, &scale, ck)).collect();
        // (laid back on the pool: on one thread this was a tenth of the step)
        self.theta
            .par_iter_mut()
            .zip(self.vap.par_iter_mut())
            .zip(self.cloud.par_iter_mut().zip(self.dirt.par_iter_mut()))
            .zip(self.conv.par_iter_mut().zip(out.par_iter()))
            .for_each(|(((th, v), (cl, di)), (cv, o))| (*th, *v, *cl, *di, *cv) = *o);
    }

    /// `carry`'s share of its donor's volume edge e moves in layer k, its wind there `wind`.
    fn frac_of(&self, e: usize, k: usize, wind: f32, dt: f32) -> f32 {
        let vol = &self.vol;
        let e = &self.edges[e];
        // the momentum step keeps the wind ungated: the ground's gate blocks its share here (the bands' is in the wind)
        let u = if self.p.momentum { wind * e.gate[k] } else { wind };
        let d = if u >= 0.0 { e.a } else { e.b } as usize;
        u.abs() * dt * e.width * e.t[k] / vol[d * LAYERS + k]
    }

    /// The column an edge layer's wind (index e * 4 + k) takes from.
    fn donor(&self, i: usize) -> usize {
        let e = &self.edges[i / LAYERS];
        if self.wind[i] >= 0.0 { e.a as usize } else { e.b as usize }
    }

    /// `carry`'s scale on what cell layer ck gives: no cell gives more than 90 % of itself in a step.
    fn give_scale(&self, frac: &[f32], ck: usize) -> f32 {
        let (adj_at, adj) = (&self.adj_at, &self.adj);
        let (c, k) = (ck / LAYERS, ck % LAYERS);
        let mut out = 0f32;
        for &e in &adj[adj_at[c] as usize..adj_at[c + 1] as usize] {
            let i = e as usize * LAYERS + k;
            if self.donor(i) == c {
                out += frac[i];
            }
        }
        if out > 0.9 { 0.9 / out } else { 1.0 }
    }

    /// `carry` of cell layer ck: its heat, vapour, cloud and dirt after the step's moves, and the volume it gained.
    fn carried(&self, frac: &[f32], scale: &[f32], ck: usize) -> (f32, u32, u32, u32, f32) {
        let (adj_at, adj, vol) = (&self.adj_at, &self.adj, &self.vol);
        let (theta, vap, cloud, dirt) = (&self.theta, &self.vap, &self.cloud, &self.dirt);
        let moved = |amount: &Vec<u32>, i: usize, d: usize, k: usize| -> u32 {
            (amount[d * LAYERS + k] as f64 * (frac[i] * scale[d * LAYERS + k]) as f64) as u32
        };
        let (c, k) = (ck / LAYERS, ck % LAYERS);
        let (mut v, mut cl, mut di) = (vap[ck] as i64, cloud[ck] as i64, dirt[ck] as i64);
        let (mut vout, mut vin, mut heat_in) = (0f32, 0f32, 0f32);
        for &e in &adj[adj_at[c] as usize..adj_at[c + 1] as usize] {
            let i = e as usize * LAYERS + k;
            let d = self.donor(i);
            let f = frac[i] * scale[d * LAYERS + k];
            let mv = (moved(vap, i, d, k) as i64, moved(cloud, i, d, k) as i64, moved(dirt, i, d, k) as i64);
            if d == c {
                v -= mv.0;
                cl -= mv.1;
                di -= mv.2;
                vout += f * vol[ck];
            } else {
                v += mv.0;
                cl += mv.1;
                di += mv.2;
                let vv = f * vol[d * LAYERS + k];
                vin += vv;
                heat_in += vv * theta[d * LAYERS + k];
            }
        }
        let stay = vol[ck] - vout;
        let th = (theta[ck] * stay + heat_in) / (stay + vin);
        (th, v as u32, cl as u32, di as u32, vin - vout)
    }

    /// Pass 5: air that piled up in a layer rises to the next and cools; air that left is replaced from
    /// above, which sinks and warms (the dry side of a range, the dry belts). Then convection mixes a
    /// layer with the one above where it is warmer.
    fn lift(&mut self, dt: f32) {
        let (p, vol, conv) = (&self.p, &self.vol, &self.conv);
        self.theta
            .par_chunks_mut(LAYERS)
            .zip(self.vap.par_chunks_mut(LAYERS))
            .zip(self.cloud.par_chunks_mut(LAYERS).zip(self.dirt.par_chunks_mut(LAYERS)))
            .enumerate()
            .for_each(|(c, ((th, v), (cl, di)))| lift_column(p, vol, four_of(conv, c), c, dt, th, v, cl, di));
    }
}

/// `Air::lift` of column c: its layers' heat, vapour, cloud and dirt, and the volume each gained (`conv`).
#[allow(clippy::too_many_arguments)]
fn lift_column(p: &Params, vol: &[f32], conv: &[f32; LAYERS], c: usize, dt: f32, th: &mut [f32], v: &mut [u32], cl: &mut [u32], di: &mut [u32]) {
    let vl = &vol[c * LAYERS..c * LAYERS + LAYERS];
    let mut push = 0f32;
    for k in 0..LAYERS - 1 {
        let net = conv[k] + push;
        let (from, to, f, vol_moved) = if net > 0.0 {
            let f = (net / vl[k]).min(0.5);
            (k, k + 1, f, f * vl[k])
        } else {
            let f = (-net / vl[k + 1]).min(0.5);
            (k + 1, k, f, f * vl[k + 1])
        };
        if f > 0.0 {
            exchange(th, v, cl, di, vl, from, to, f, vol_moved);
        }
        push = net;
    }
    // the top cannot rise: what piled up there sinks a layer
    let top = conv[LAYERS - 1] + push;
    if top > 0.0 {
        let f = (top / vl[LAYERS - 1]).min(0.5);
        exchange(th, v, cl, di, vl, LAYERS - 1, LAYERS - 2, f, f * vl[LAYERS - 1]);
    }
    for k in 0..LAYERS - 1 {
        if th[k] > th[k + 1] {
            let x = (p.convect * dt).min(0.5) * vl[k].min(vl[k + 1]);
            exchange(th, v, cl, di, vl, k, k + 1, x / vl[k], x);
            exchange(th, v, cl, di, vl, k + 1, k, x / vl[k + 1], x);
        }
    }
}

impl Air {
    /// Passes 6 and 7: water and soil give vapour; vapour over saturation becomes cloud; cloud over its
    /// limit falls as rain, or snow below freezing, washing dirt down; rain fills the soil, which seeps to
    /// the rivers; what it cannot hold runs off; snow melts in the warm.
    fn rain_and_land(&mut self, dt: f32) {
        let (mut theta, mut vap, mut cloud, mut dirt) = (std::mem::take(&mut self.theta), std::mem::take(&mut self.vap), std::mem::take(&mut self.cloud), std::mem::take(&mut self.dirt));
        let (mut soil, mut snow) = (std::mem::take(&mut self.soil), std::mem::take(&mut self.snow));
        let (mut fell, mut runoff, mut dirt_down) = (std::mem::take(&mut self.fell), std::mem::take(&mut self.runoff), std::mem::take(&mut self.dirt_down));
        let me = &*self;
        let to_sea: i64 = theta
            .par_chunks_mut(LAYERS)
            .zip(vap.par_chunks_mut(LAYERS))
            .zip(cloud.par_chunks_mut(LAYERS).zip(dirt.par_chunks_mut(LAYERS)))
            .zip(soil.par_iter_mut().zip(snow.par_iter_mut()))
            .zip(fell.par_iter_mut().zip(runoff.par_iter_mut().zip(dirt_down.par_iter_mut())))
            .enumerate()
            .map(|(c, ((((th, v), (cl, di)), (soil, snow)), (fell, (runoff, down))))| me.rain_column(c, me.speed_at(c), dt, me.tg[c], th, v, cl, di, soil, snow, fell, runoff, down))
            .sum();
        (self.theta, self.vap, self.cloud, self.dirt) = (theta, vap, cloud, dirt);
        (self.soil, self.snow) = (soil, snow);
        (self.fell, self.runoff, self.dirt_down) = (fell, runoff, dirt_down);
        self.sea += to_sea;
    }

    /// Column c's surface wind speed (`rain_and_land`'s evaporation).
    fn speed_at(&self, c: usize) -> f32 {
        let (lo, hi) = (self.adj_at[c] as usize, self.adj_at[c + 1] as usize);
        self.adj[lo..hi].iter().map(|&e| self.wind[e as usize * LAYERS].abs()).sum::<f32>() * 2.0 / (hi - lo).max(1) as f32
    }

    /// `rain_and_land` of column c (its state taken out of the grid): the water its sea gains.
    #[allow(clippy::too_many_arguments)]
    fn rain_column(&self, c: usize, speed: f32, dt: f32, tg: f32, th: &mut [f32], v: &mut [u32], cl: &mut [u32], di: &mut [u32], soil: &mut u32, snow: &mut u32, fell: &mut u32, runoff: &mut u32, down: &mut u32) -> i64 {
        let (p, vol, cool) = (&self.p, &self.vol, &self.cool);
        let units = |g: f32, k: usize| (g as f64 * vol[c * LAYERS + k] as f64 / G_PER_UNIT) as i64;
        let t_ground = self.t_ground(c, tg);
        let from_sea = self.evaporate(c, speed, dt, sat_g(p, t_ground), &mut v[0], soil);
        let mut rain = 0i64;
        for k in 0..LAYERS {
            let t = th[k] - cool[c * LAYERS + k];
            let qs = units(sat_g(p, t), k);
            let (mut vv, mut cc) = (v[k] as i64, cl[k] as i64);
            let to_cloud = if vv > qs { vv - qs } else { -cc.min(qs - vv) };
            cc += to_cloud;
            vv -= to_cloud;
            th[k] += p.latent * (to_cloud as f64 * G_PER_UNIT / vol[c * LAYERS + k] as f64) as f32;
            let over = cc - units(p.cloud_max, k);
            if over > 0 {
                let r = ((over as f64) * (p.rain * dt).min(1.0) as f64) as i64;
                cc -= r;
                rain += r;
                let wash = (di[k] as f64 * (p.washout * dt).min(1.0) as f64) as u32;
                di[k] -= wash;
                *down += wash;
            }
            v[k] = vv as u32;
            cl[k] = cc as u32;
        }
        self.land(c, dt, t_ground, th[0] - cool[c * LAYERS], rain, soil, snow, fell, runoff) - from_sea
    }

    /// The ground's temperature of column c at its own height, from its potential temperature `tg`.
    fn t_ground(&self, c: usize, tg: f32) -> f32 {
        tg - self.p.lapse * self.ground[c].max(0.0)
    }

    /// What column c's soil holds at most, units.
    fn soil_cap(&self, c: usize) -> i64 {
        (self.p.soil_m as f64 * self.area[c] as f64 * 4096.0 * (1.0 - self.water[c]) as f64) as i64
    }

    /// Evaporation from column c's water and `soil` into its surface layer's vapour `v`, toward the ground's
    /// saturation `sat`, g/m^3: what the sea gave.
    fn evaporate(&self, c: usize, speed: f32, dt: f32, sat: f32, v: &mut u32, soil: &mut u32) -> i64 {
        let (p, w) = (&self.p, self.water[c]);
        let deficit = ((sat as f64 * self.vol[c * LAYERS] as f64 / G_PER_UNIT) as i64 - *v as i64).max(0) as f64;
        let rate = ((p.evap * (1.0 + p.evap_wind * speed) * dt) as f64).min(1.0);
        let from_sea = (deficit * rate * w as f64) as i64;
        let from_soil = ((deficit * rate * (1.0 - w) as f64 * (*soil as f64 / self.soil_cap(c).max(1) as f64).min(1.0)) as i64).min(*soil as i64);
        *v += (from_sea + from_soil) as u32;
        *soil -= from_soil as u32;
        from_sea
    }

    /// `rain` on column c's land, or snow in surface air `t_air` below freezing; the snow's melt, the soil's seep and
    /// what runs off: the water the sea gains.
    #[allow(clippy::too_many_arguments)]
    fn land(&self, c: usize, dt: f32, t_ground: f32, t_air: f32, rain: i64, soil: &mut u32, snow: &mut u32, fell: &mut u32, runoff: &mut u32) -> i64 {
        let (p, w, cap) = (&self.p, self.water[c], self.soil_cap(c));
        *fell = rain as u32;
        let on_land = (rain as f64 * (1.0 - w) as f64) as i64;
        let mut to_sea = rain - on_land;
        let mut s = *soil as i64;
        if t_air < 0.0 {
            *snow += on_land as u32;
        } else {
            s += on_land;
        }
        if t_ground > 0.0 && *snow > 0 {
            let m = ((*snow as f64) * ((p.melt * t_ground * dt) as f64).min(1.0)).ceil() as u32;
            let m = m.min(*snow);
            *snow -= m;
            s += m as i64;
        }
        let seep = (s as f64 * (p.seep * dt).min(1.0) as f64) as i64;
        let over = (s - seep - cap).max(0);
        s -= seep + over;
        *soil = s as u32;
        *runoff = (seep + over) as u32;
        to_sea += seep + over;
        to_sea
    }

}

/// A year's means per column (worldgen stage 5).
pub struct Means {
    /// the surface air's potential temperature (at sea level), C
    pub theta: Vec<f32>,
    /// the surface air's day swing (warmest to coldest), K, the mean over the year's days
    pub swing: Vec<f32>,
    /// rain and snow, mm a day
    pub rain: Vec<f32>,
    /// what the soil ran off (`Air::runoff`), mm a day over the column's land (0 where it has none): the rivers' rest
    /// (ADR 0236 stage 3, the coarse land's year in the mean)
    pub runoff: Vec<f32>,
}

impl Air {
    /// The bake's climate (W3, `prototypes/air` README "The live grid's tick"): the last `spin` days of the
    /// year before from the first guess (so the soil and snow come into the counted year from their season),
    /// then one year of `dt` steps from world time 0, whose means it returns. It ends at the year's turn, so
    /// its state is the live grid's at world time 0.
    pub fn year(&mut self, dt: f32, spin: usize) -> Means {
        let per_day = (DAY / dt as f64).round() as usize;
        let days = (self.year / DAY).round() as usize;
        let n = self.n;
        let one = self.one_thread();
        (self.hold, self.t) = (None, -(spin as f64) * DAY);
        for d in 0..spin {
            super::within(d as f32 / (spin + days) as f32);
            on(&one, || {
                for k in 0..per_day {
                    // (the next step's first sweep in this one's last: not over the year's turn, where the clock is set)
                    self.scratch.ahead = (self.p.momentum && (k + 1 < per_day || d + 1 < spin)).then_some(dt);
                    self.step(dt);
                }
            });
        }
        self.t = 0.0;
        let (mut th, mut rain, mut swing, mut ran) = (vec![0f64; n], vec![0f64; n], vec![0f64; n], vec![0f64; n]);
        // the fused step (the forces' wind) adds each column to its sums in its last sweep; the bands' step is
        // followed by a sweep of its own
        let fused = self.p.momentum;
        self.scratch.sums = vec![Sum { th: 0.0, rain: 0.0, ran: 0.0, lo: f32::MAX, hi: f32::MIN }; if fused { n } else { 0 }];
        self.scratch.counting = fused;
        for d in 0..days {
            super::within((spin + d) as f32 / (spin + days) as f32);
            let (mut lo, mut hi) = (vec![f32::MAX; n], vec![f32::MIN; n]);
            self.scratch.sums.iter_mut().for_each(|s| (s.lo, s.hi) = (f32::MAX, f32::MIN));
            on(&one, || {
                for k in 0..per_day {
                    self.scratch.ahead = (fused && (k + 1 < per_day || d + 1 < days)).then_some(dt);
                    self.step(dt);
                    if fused {
                        continue;
                    }
                    // (each column's own sums, in the steps' order: on the pool as on one thread, to the bit)
                    let me = &*self;
                    th.par_iter_mut().zip(rain.par_iter_mut()).zip(ran.par_iter_mut().zip(lo.par_iter_mut().zip(hi.par_iter_mut()))).enumerate().for_each(|(c, ((th, rain), (ran, (lo, hi))))| {
                        *th += me.theta[c * LAYERS] as f64;
                        *rain += me.fell[c] as f64;
                        *ran += me.runoff[c] as f64;
                        let t = me.surface_t(c);
                        *lo = lo.min(t);
                        *hi = hi.max(t);
                    });
                }
            });
            if fused {
                for (c, s) in self.scratch.sums.iter().enumerate() {
                    (lo[c], hi[c]) = (s.lo, s.hi);
                }
            }
            for c in 0..n {
                swing[c] += (hi[c] - lo[c]) as f64;
            }
        }
        if fused {
            for (c, s) in self.scratch.sums.iter().enumerate() {
                (th[c], rain[c], ran[c]) = (s.th, s.rain, s.ran);
            }
        }
        self.scratch.counting = false;
        self.scratch.sums = Vec::new();
        Means {
            theta: th.iter().map(|&v| (v / (per_day * days) as f64) as f32).collect(),
            swing: swing.iter().map(|&v| (v / days as f64) as f32).collect(),
            rain: (0..n).map(|c| (rain[c] / days as f64 / 4096.0 / self.area[c] as f64 * 1000.0) as f32).collect(),
            runoff: (0..n)
                .map(|c| {
                    let land = self.area[c] as f64 * (1.0 - self.water[c] as f64);
                    if land > 1.0 { (ran[c] / days as f64 / 4096.0 / land * 1000.0) as f32 } else { 0.0 }
                })
                .collect(),
        }
    }
}

/// `Air::skip`'s substep, s: the ground's and the surface air's heat stay stable to about twice it.
pub const SKIP_DT: f64 = 100.0;
/// How much of a jump `Air::skip` runs, s: five of the upper air's relaxation times, after which the heat holds
/// under a hundredth of where it started.
pub const SKIP_MEMORY: f64 = 12_000.0;

/// Below this many columns a step's passes run on one thread: each pass is a few microseconds of work, and the
/// pool's hand-offs cost more than that (the 256 planet's year took 9.4 s on the pool and 3.5 s on one thread, and
/// with the tests' bakes side by side the pool's threads fought: 170 s). A step's only sum over columns is of whole
/// numbers, so the result is the same to the bit on any number of threads.
pub const ONE_THREAD_BELOW: usize = 2048;

/// The least columns (or edges) a pool's thread takes of a sweep at a time: left to itself the pool splits a sweep
/// down to single columns as its threads steal, and handing those out cost a tenth of the 4 km bake's year (3,456
/// columns: 413 -> 366 us a step with 16 to 96; 13,824: 1,350 -> 1,286; 288 was slower than none). Each column's
/// values are its own, so the same bits.
const SPLIT: usize = 48;
/// The tiles of a step's second sweep a thread of the pool (`Air::tiles`): more share the work out better, and work out more of the
/// edges between them twice.
const TILES: usize = 2;

/// Runs `f` on `pool` when there is one, else here.
fn on<R: Send>(pool: &Option<rayon::ThreadPool>, f: impl FnOnce() -> R + Send) -> R {
    match pool {
        Some(p) => p.install(f),
        None => f(),
    }
}

impl Air {
    /// A pool of one thread for a grid of fewer than `ONE_THREAD_BELOW` columns.
    fn one_thread(&self) -> Option<rayon::ThreadPool> {
        (self.n < ONE_THREAD_BELOW).then(|| rayon::ThreadPoolBuilder::new().num_threads(1).build().expect("a pool of one thread"))
    }
    /// `k` steps of `dt` seconds (`step`), a small grid's on one thread.
    pub fn steps(&mut self, k: usize, dt: f32) {
        let one = self.one_thread();
        on(&one, || {
            for _ in 0..k {
                self.step(dt);
            }
        });
    }
}

/// A column's radiative balance, C: the day's mean sunlight at latitude `lat` (its sine and cosine) with the sun's declination's
/// sine `sd` (cos(lat) / PI of the sun at the equinox), softened toward the mean for the carry of heat. The
/// upper layers cool toward it; it is the ground's first guess at the equinox.
fn balance(p: &Params, lat: (f32, f32), water: f32, ice: f32, sd: f32) -> f32 {
    balance_of(p, day_sun(p, lat, sd), water, ice)
}

/// `balance` with the day's mean sunlight `s` given (`day_sun`).
fn balance_of(p: &Params, s: f32, water: f32, ice: f32) -> f32 {
    let open = water * p.alb_sea + (1.0 - water) * p.alb_land;
    let alb = if ice > 0.0 { ice * p.alb_snow + (1.0 - ice) * open } else { open };
    let eq = (s * (1.0 - alb) * 0.8 - p.olr_a) / p.olr_b;
    0.6 * eq + 0.4 * 10.0
}

/// The day's mean sunlight at the top of the air at the latitude whose sine and cosine are given, the sun's declination's
/// sine `sd`, W/m^2.
fn day_sun(p: &Params, (sl, cl): (f32, f32), sd: f32) -> f32 {
    let cd = (1.0 - sd * sd).max(0.0).sqrt();
    // the sun's hour angle at sunset: 0 in polar night, PI in polar day
    let h0 = (-(sl * sd) / (cl * cd).max(1e-6)).clamp(-1.0, 1.0).acos();
    p.s0 / std::f32::consts::PI * (h0 * sl * sd + cl * cd * h0.sin())
}

/// `exchange` of four columns side by side where the mask `on` is set, over the layers' water and dirt `w`.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn exchange_lanes<const T: usize>(th: &mut [F4; LAYERS], w: &mut [[D4; LAYERS]; T], vol: &[F4; LAYERS], from: usize, to: usize, share: F4, moved: F4, on: F4) {
    for x in w {
        let m = (x[from] * share.wide()).trunc().only(on.mask());
        (x[from], x[to]) = (x[from] - m, x[to] + m);
    }
    th[to] = on.pick((th[to] * vol[to] + th[from] * moved) / (vol[to] + moved), th[to]);
}

/// Move share `f` of layer `from`'s water and dirt to layer `to`, and mix in its heat by volume.
#[allow(clippy::too_many_arguments)]
fn exchange(th: &mut [f32], v: &mut [u32], cl: &mut [u32], di: &mut [u32], vl: &[f32], from: usize, to: usize, f: f32, vol_moved: f32) {
    let mv = |x: &mut [u32]| {
        let m = (x[from] as f64 * f as f64) as u32;
        x[from] -= m;
        x[to] += m;
    };
    mv(v);
    mv(cl);
    mv(di);
    th[to] = (th[to] * vl[to] + th[from] * vol_moved) / (vl[to] + vol_moved);
}

/// Adds each column's units of `spread` to its upper two layers of `v`, half each, a cell to `CELL_MAX` at most; the
/// units laid.
fn put(v: &mut [u32], spread: &[(usize, u64)]) -> u64 {
    let mut laid = 0;
    for &(c, u) in spread {
        for (k, part) in [(LAYERS - 2, u / 2), (LAYERS - 1, u - u / 2)] {
            let x = &mut v[c * LAYERS + k];
            let take = part.min((CELL_MAX - (*x).min(CELL_MAX)) as u64);
            *x += take as u32;
            laid += take;
        }
    }
    laid
}

/// A body with land and sea for the tests and the cost runs: noise-free continents from a few caps.
pub fn test_world(m: usize, r: f64) -> (Vec<f32>, Vec<f32>) {
    let g = cube::Grid::new(m, r);
    let caps = [DVec3::new(1.0, 0.2, 0.3), DVec3::new(-0.5, 0.8, -0.2), DVec3::new(0.1, -0.7, 0.6)].map(|d| d.normalize());
    let mut ground = vec![0f32; g.n()];
    let mut water = vec![1f32; g.n()];
    for c in 0..g.n() as u32 {
        let d = g.d(c);
        let best = caps.iter().map(|k| k.dot(d)).fold(-1.0, f64::max);
        if best > 0.8 {
            water[c as usize] = 0.0;
            ground[c as usize] = ((best - 0.8) * 500.0) as f32;
        }
    }
    (ground, water)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small grid's steps (one thread, `steps`) are the pool's to the bit.
    #[test]
    fn a_small_grids_steps_on_one_thread_are_the_pools() {
        let (m, r) = (8, 2000.0);
        assert!(6 * m * m < ONE_THREAD_BELOW);
        let made = || {
            let (ground, water) = test_world(m, r);
            Air::new(m, r, ground, water, Params::default())
        };
        let (mut one, mut pool) = (made(), made());
        one.steps(300, 10.0);
        rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap().install(|| {
            for _ in 0..300 {
                pool.step(10.0);
            }
        });
        let bits = |a: &Air| (a.theta.iter().chain(&a.tg).chain(&a.wind).map(|v| v.to_bits()).collect::<Vec<_>>(), a.vap.clone(), a.cloud.clone(), a.soil.clone(), a.snow.clone(), a.sea);
        assert!(bits(&one) == bits(&pool), "one thread's steps differ from the pool's");
    }

    /// `exps` is `f32::exp` to the bit over all the saturation asks (|x| under 4.5): some of it here, every f32 with EXP_ALL=1
    /// (2 billion, seconds on the play profile).
    #[cfg(windows)]
    #[test]
    fn the_exps_side_by_side_are_the_librarys() {
        let step = if std::env::var_os("EXP_ALL").is_some() { 1 } else { 1009 };
        let off: usize = (0..=4.5f32.to_bits() / 4)
            .into_par_iter()
            .filter(|i| i % step == 0)
            .map(|i| {
                let x: [f32; 8] = std::array::from_fn(|k| f32::from_bits((i * 4 + k as u32 % 4) | ((k as u32 / 4) << 31)));
                exps(x).iter().zip(x).filter(|(e, x)| e.to_bits() != x.exp().to_bits()).count()
            })
            .sum();
        assert_eq!(off, 0, "of them differ");
    }

    /// The fused step of the forces' wind (`step_forces`) is the step pass by pass (`step_by_passes`) to the bit: on
    /// the pool and on one thread, with dust and vapour lofted, ice on some columns and a step that changes.
    #[test]
    fn the_fused_step_is_the_step_by_passes() {
        let r = 3000.0;
        let made = |m: usize| {
            let (ground, mut water) = test_world(m, r);
            // (coasts: a column part land, part sea)
            water.iter_mut().step_by(5).for_each(|w| *w = 0.37);
            let mut a = Air::new(m, r, ground, water, Params::default());
            a.set_ice((0..a.n).map(|c| if a.lat[c].abs() > 1.2 { 0.7 } else { 0.0 }).collect());
            a.loft_dirt(DVec3::new(0.3, 0.9, 0.1).normalize(), 5e9, 600.0);
            a.loft_vap(DVec3::new(-0.6, 0.2, 0.7).normalize(), 1e10, 900.0);
            a
        };
        let bits = |a: &Air| {
            let f = a.theta.iter().chain(&a.tg).chain(&a.wind).chain(&a.vel).chain(&a.conv).map(|v| v.to_bits()).collect::<Vec<_>>();
            (f, [&a.vap, &a.cloud, &a.dirt, &a.soil, &a.snow, &a.dirt_down, &a.fell, &a.runoff].map(|v| v.clone()), a.sea, a.t.to_bits())
        };
        // (5: the last tile is a short one, two columns over its fours; 9 cells a face edge: so is the grid; 25: without
        // the dust, whose steps are another path)
        for (threads, m) in [(1, 24), (4, 24), (5, 24), (12, 24), (1, 9), (4, 9), (5, 25)] {
            let [mut fused, mut ahead, mut passes] = [(); 3].map(|_| made(m));
            if m == 25 {
                [&mut fused, &mut ahead, &mut passes].map(|a| a.dirt.fill(0));
            }
            assert!(fused.p.momentum);
            let dt = |k: usize| if k < 300 { 20.0 } else { 10.0 };
            rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
                for k in 0..400 {
                    fused.step(dt(k));
                    // (told the next step's length but on the last: its first sweep run in this one's last)
                    ahead.scratch.ahead = (k + 1 < 400).then(|| dt(k + 1));
                    ahead.step(dt(k));
                    passes.step_by_passes(dt(k));
                }
            });
            assert!(bits(&fused) == bits(&passes), "the fused step differs from the passes on {threads} threads, {m} cells");
            assert!(bits(&ahead) == bits(&passes), "the fused step run ahead differs from the passes on {threads} threads");
        }
    }

    /// A step told the next one's length wrong has laid that one's sun already: it stops, not runs the sun twice.
    #[test]
    #[should_panic(expected = "the step before ran the sun")]
    fn a_wrong_ahead_stops_the_step() {
        let (ground, water) = test_world(8, 3000.0);
        let mut a = Air::new(8, 3000.0, ground, water, Params::default());
        a.scratch.ahead = Some(20.0);
        a.step(20.0);
        a.step(10.0);
    }

    /// The year's means with the sums the fused step takes are those of the steps pass by pass and a sweep of sums
    /// after each (the year before the fused step), to the bit.
    #[test]
    fn the_fused_years_means_are_the_passes() {
        // (9 cells a face edge: two columns over the fours)
        [24, 9].map(the_years_means);
    }

    fn the_years_means(m: usize) {
        let r = 3000.0;
        let made = || {
            let (ground, water) = test_world(m, r);
            let mut a = Air::new(m, r, ground, water, Params::default());
            a.year = 3.0 * DAY;
            a
        };
        let (dt, spin) = (20.0, 1);
        let mut f = made();
        let fused = f.year(dt, spin);
        // the reference: `year` as it was, by `step_by_passes`
        let mut a = made();
        let (per_day, days, n) = ((DAY / dt as f64).round() as usize, (a.year / DAY).round() as usize, a.n);
        a.t = -(spin as f64) * DAY;
        for _ in 0..spin * per_day {
            a.step_by_passes(dt);
        }
        a.t = 0.0;
        let (mut th, mut rain, mut swing, mut ran) = (vec![0f64; n], vec![0f64; n], vec![0f64; n], vec![0f64; n]);
        for _ in 0..days {
            let (mut lo, mut hi) = (vec![f32::MAX; n], vec![f32::MIN; n]);
            for _ in 0..per_day {
                a.step_by_passes(dt);
                for c in 0..n {
                    th[c] += a.theta[c * LAYERS] as f64;
                    rain[c] += a.fell[c] as f64;
                    ran[c] += a.runoff[c] as f64;
                    (lo[c], hi[c]) = (lo[c].min(a.surface_t(c)), hi[c].max(a.surface_t(c)));
                }
            }
            (0..n).for_each(|c| swing[c] += (hi[c] - lo[c]) as f64);
        }
        let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(&fused.theta), bits(&th.iter().map(|&v| (v / (per_day * days) as f64) as f32).collect::<Vec<_>>()));
        assert_eq!(bits(&fused.swing), bits(&swing.iter().map(|&v| (v / days as f64) as f32).collect::<Vec<_>>()));
        assert_eq!(bits(&fused.rain), bits(&(0..n).map(|c| (rain[c] / days as f64 / 4096.0 / a.area[c] as f64 * 1000.0) as f32).collect::<Vec<_>>()));
        let land = |c: usize| a.area[c] as f64 * (1.0 - a.water[c] as f64);
        assert_eq!(bits(&fused.runoff), bits(&(0..n).map(|c| if land(c) > 1.0 { (ran[c] / days as f64 / 4096.0 / land(c) * 1000.0) as f32 } else { 0.0 }).collect::<Vec<_>>()));
        assert!(fused.rain.iter().any(|&r| r > 0.0) && fused.swing.iter().any(|&s| s > 0.0), "a year with rain and days");
        assert!(f.state() == a.state() && f.vel == a.vel, "the year's end, as the passes left it");
    }

    /// What a step of the bake's air costs on the 4 km and 8 km planets' grids, on the pool and on one thread, and
    /// how many steps a bake's year is (cargo test -p engine --profile play --lib air_cost -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn air_cost() {
        // (256 and 1536: the small planets' grids, 8 and 12 a face edge; 3072: the 4 km bake's coarse one, 24)
        let planets: Vec<usize> = std::env::var("AIR_PLANETS").map(|v| v.split(',').map(|x| x.parse().unwrap()).collect()).unwrap_or(vec![256, 1536, 3072, 6144, 12288]);
        for planet in planets {
            let r = planet as f64 / (2.0 * std::f64::consts::PI / 3.0).sqrt();
            let m = (planet / 128).max(8);
            let year = crate::world::year_of(planet as i32, crate::world::REAL);
            let (days, per_day) = ((year / DAY).round() as usize, (DAY / 10.0).round() as usize);
            let runs: Vec<(usize, bool)> = std::env::var("AIR_THREADS").map(|v| v.split(',').map(|x| (x.parse().unwrap(), true)).collect()).unwrap_or(vec![(0, false), (0, true), (1, false), (1, true)]);
            for (threads, momentum) in runs {
                let (ground, water) = test_world(m, r);
                let mut a = Air::new(m, r, ground, water, Params { momentum, ..Params::default() });
                a.year = year;
                let mut run = || {
                    for _ in 0..200 {
                        a.step(10.0);
                    }
                    let t = std::time::Instant::now();
                    for _ in 0..1000 {
                        a.step(10.0);
                    }
                    t.elapsed().as_secs_f64() * 1e6 / 1000.0
                };
                let us = if threads == 0 { run() } else { rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(run) };
                println!("{{\"air_cost\":{{\"planet\":{planet},\"momentum\":{momentum},\"columns\":{},\"threads\":{threads},\"us_a_step\":{us:.0},\"days\":{days},\"steps_a_bake\":{},\"bake_s\":{:.1}}}}}", 6 * m * m, (days + 18) * per_day, (days + 18) as f64 * per_day as f64 * us / 1e6);
            }
        }
    }

    /// The air's whole state after 300 steps with the forces' wind, as one hash: a speed-up of the step must print the
    /// same as the code before it (AIR_N= the planet; cargo test -p engine --profile play --lib air_state_hash --
    /// --ignored --nocapture).
    #[test]
    #[ignore]
    fn air_state_hash() {
        use std::hash::{Hash, Hasher};
        let planet: usize = std::env::var("AIR_N").ok().and_then(|v| v.parse().ok()).unwrap_or(1536);
        let r = planet as f64 / (2.0 * std::f64::consts::PI / 3.0).sqrt();
        let m = (planet / 128).max(8);
        let (ground, water) = test_world(m, r);
        let mut a = Air::new(m, r, ground, water, Params { momentum: true, ..Params::default() });
        a.steps(300, 20.0);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for v in [&a.theta, &a.wind, &a.vel, &a.tg, &a.conv] {
            v.iter().for_each(|x| x.to_bits().hash(&mut h));
        }
        (&a.vap, &a.cloud, &a.dirt, &a.soil, &a.snow, &a.fell, &a.runoff, a.sea).hash(&mut h);
        println!("air_state_hash planet {planet}: {:016x}", h.finish());
    }

    /// `air_cost` by pass, on the pool (cargo test -p engine --profile play --lib air_passes -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn air_passes() {
        // (AIR_N= another planet; AIR_MOMENTUM=1 the wind from its forces, as the bakes of generation 23 on)
        let planet: usize = std::env::var("AIR_N").ok().and_then(|v| v.parse().ok()).unwrap_or(6144);
        let momentum = std::env::var_os("AIR_MOMENTUM").is_some();
        let r = planet as f64 / (2.0 * std::f64::consts::PI / 3.0).sqrt();
        let m = planet / 128;
        let (ground, water) = test_world(m, r);
        let mut a = Air::new(m, r, ground, water, Params { momentum, ..Params::default() });
        for _ in 0..200 {
            a.step(10.0);
        }
        let mut t = [0f64; 5];
        let n = 1000;
        for _ in 0..n {
            let mut lap = |k: usize, f: &mut dyn FnMut(&mut Air), a: &mut Air| {
                let s = std::time::Instant::now();
                f(a);
                t[k] += s.elapsed().as_secs_f64();
            };
            lap(0, &mut |a| a.sun_ground(10.0), &mut a);
            lap(1, &mut |a| a.winds(10.0), &mut a);
            lap(2, &mut |a| a.carry(10.0), &mut a);
            lap(3, &mut |a| a.lift(10.0), &mut a);
            lap(4, &mut |a| a.rain_and_land(10.0), &mut a);
            a.t += 10.0;
        }
        let us: Vec<String> = ["sun_ground", "winds", "carry", "lift", "rain_and_land"].iter().zip(&t).map(|(n2, v)| format!("{n2} {:.0}", v * 1e6 / n as f64)).collect();
        println!("air_passes us a step: {}", us.join(", "));
    }

    /// The air's pressure at a column's ground (liquids.md "Gases", step 6): the body's own air thinned by its own
    /// scale height over the ground, and the tide's equilibrium rise on top (dp = p rise / H), as the sea's.
    #[test]
    fn a_columns_pressure_falls_with_its_ground_and_rises_under_the_moon() {
        let a = small();
        let (terra, g) = (crate::bodies::BODIES[0].gases.unwrap(), 19.62);
        let c = (0..a.n).max_by(|&x, &y| a.ground[x].total_cmp(&a.ground[y])).unwrap();
        let t = a.surface_t(c) as f64;
        let still = a.pressure(c, &terra, g, &crate::sky::Tide::NONE);
        assert!(a.ground[c] > 10.0 && (still - crate::liquid::phases::pressure(&terra, a.ground[c] as f64, t, g)).abs() < 1e-9, "{still}");
        let tide = crate::sky::Tide { luna: a.dir[c], h_luna: 5e-4, ..crate::sky::Tide::NONE };
        let h = 8.314_462_618 * (t + 273.15) / (terra.molar * g);
        let lift = a.pressure(c, &terra, g, &tide) - still;
        assert!((lift - still * 1.5 * 5e-4 / h).abs() < 1e-9 && lift > 0.0, "under Luna {lift} Pa");
        // the whole sphere's tide (`Sky::tide` with a third of the identity: base -h / 2): high under and opposite
        // the body, low on the ring between, and no air made on the mean
        let sphere = crate::sky::Tide { sun: glam::DVec3::new(0.6, 0.0, 0.8), h_sun: 5e-4, base: -2.5e-4, ..crate::sky::Tide::NONE };
        let rise = |c: usize| a.pressure(c, &terra, g, &sphere) / a.pressure(c, &terra, g, &crate::sky::Tide::NONE) - 1.0;
        let under = |x: usize| a.dir[x].dot(sphere.sun).abs();
        let top = (0..a.n).max_by(|&x, &y| under(x).total_cmp(&under(y))).unwrap();
        let low = (0..a.n).min_by(|&x, &y| under(x).total_cmp(&under(y))).unwrap();
        assert!(rise(top) > 0.0 && rise(low) < 0.0 && (rise(top) + 2.0 * rise(low)).abs() < 0.2 * rise(top), "{} {}", rise(top), rise(low));
        let mean = (0..a.n).map(|x| sphere.at(a.dir[x]) * a.area[x] as f64).sum::<f64>() / a.area.iter().map(|&s| s as f64).sum::<f64>();
        assert!(mean.abs() < 0.02 * 5e-4, "the sphere's mean rise {mean}");
    }

    /// A new grid's air starts at 0.6 of saturation (`Air::new`), and its humidity reads that back.
    #[test]
    fn a_new_grids_humidity_is_its_starting_share_of_saturation() {
        let a = small();
        assert!((0..a.n).all(|c| (a.humidity(c) - 0.6).abs() < 0.01), "{:?}", (0..4).map(|c| a.humidity(c)).collect::<Vec<_>>());
    }

    fn small() -> Air {
        let (g, w) = test_world(16, 1000.0);
        Air::new(16, 1000.0, g, w, Params::default())
    }

    /// The sun's dimming by dust skips its exp without dust, to the bit, and the latitudes' kept sines are `sin_cos`'s.
    #[test]
    fn the_kept_dimming_and_latitudes_are_the_maths_to_the_bit() {
        let mut a = small();
        a.loft_dirt(a.dir[3], 5.0e6, 300.0);
        let dusty = (0..a.n).filter(|&c| a.dirt[c * LAYERS..c * LAYERS + LAYERS].iter().any(|&x| x > 0)).count();
        assert!(dusty > 0 && dusty < a.n, "{dusty} of {} columns dusty", a.n);
        for c in 0..a.n {
            let d = &a.dirt[c * LAYERS..c * LAYERS + LAYERS];
            assert_eq!(a.dimmed(c, d).to_bits(), (-a.tau_of(c, d)).exp().to_bits(), "column {c}");
            let (s, k) = a.lat[c].sin_cos();
            assert_eq!((a.lat_sc[c].0.to_bits(), a.lat_sc[c].1.to_bits()), (s.to_bits(), k.to_bits()), "column {c}");
        }
    }
    /// `small` with the wind by the bands (the maps before ADR 0264).
    fn bands() -> Air {
        let (g, w) = test_world(16, 1000.0);
        Air::new(16, 1000.0, g, w, Params { momentum: false, ..Params::default() })
    }

    /// Water's ledger over many steps: exactly constant, rain, rivers and all (air.md, question 4).
    /// Dirt released into the air is conserved too.
    #[test]
    fn water_and_dirt_are_never_made_or_lost() {
        let mut a = small();
        a.dirt[5 * LAYERS] = 1_000_000;
        let (w0, d0) = (a.ledger(), a.dirt_total());
        let mut fell = 0u64;
        for _ in 0..2400 {
            a.step(10.0);
            fell += a.fell.iter().map(|&x| x as u64).sum::<u64>();
            assert_eq!(a.ledger(), w0, "water at t {}", a.t);
        }
        assert!(fell > 0, "it rained");
        assert_eq!(a.dirt_total(), d0);
        assert!(a.dirt_down.iter().any(|&x| x > 0), "rain washed dirt down");
    }

    /// Dust lofted into the air (ADR 0339) is all counted: what `loft_dirt` laid is in `dirt_total`, and after a
    /// day of steps (the wind carrying it, the rain washing it down) still is. A day under its optical depth leaves the
    /// ground colder than the same day under a clear sky.
    #[test]
    fn dust_aloft_is_counted_and_cools_the_ground_under_it() {
        let (mut clear, mut dusty) = (small(), small());
        let d0 = dusty.dirt_total();
        // about 0.02 kg/m^2 over the whole small planet (r 1 km): an optical depth of some 60
        let laid = dusty.loft_dirt(DVec3::X, 2.5e5, 1e5);
        assert!((laid as f64 - 2.5e5 / KG_PER_DIRT).abs() < 1.0, "laid {laid}");
        assert_eq!(dusty.dirt_total(), d0 + laid as u128);
        assert!((0..dusty.n).all(|c| dusty.tau(c) > 10.0), "every column under thick dust");
        for _ in 0..(DAY / 10.0) as usize {
            clear.step(10.0);
            dusty.step(10.0);
        }
        assert_eq!(dusty.dirt_total(), d0 + laid as u128, "the dust's ledger after a day");
        let land: Vec<usize> = (0..clear.n).filter(|&c| clear.water[c] == 0.0).collect();
        let mean = |a: &Air| land.iter().map(|&c| a.tg[c] as f64).sum::<f64>() / land.len() as f64;
        assert!(mean(&dusty) < mean(&clear) - 2.0, "the land under dust {:.2} C, under a clear sky {:.2} C", mean(&dusty), mean(&clear));
        // a thin dust stays thin: 100 kg over the planet is a unit here and there, not 100 on one column
        let mut thin = small();
        assert_eq!(thin.loft_dirt(DVec3::X, 100.0, 1e5), 100);
        assert!((0..thin.n).all(|c| thin.dirt[c * LAYERS..c * LAYERS + LAYERS].iter().sum::<u32>() <= 1));
        // a cell never takes more than it can hold: the rest is not laid
        let mut full = small();
        let laid = full.loft_dirt(DVec3::Y, 1e12, 1.0);
        assert_eq!(laid, 2 * CELL_MAX as u64, "one column's two upper cells, full");
    }

    /// Every column has four edges (the corners too), and a flow that is the same
    /// everywhere moves nothing net into any column: the seams fold like the faces' insides.
    #[test]
    fn the_grid_folds_over_seams_with_four_edges_a_column() {
        let a = small();
        for c in 0..a.n {
            assert_eq!(a.adj_at[c + 1] - a.adj_at[c], 4, "column {c}");
        }
        // a uniform east wind (any steady field of one direction): the volume each column gains
        let gain: Vec<f32> = (0..a.n)
            .map(|c| {
                let mut v = 0f32;
                for &k in &a.adj[a.adj_at[c] as usize..a.adj_at[c + 1] as usize] {
                    let e = &a.edges[k as usize];
                    let mid = (a.dir[e.a as usize] + a.dir[e.b as usize]).normalize();
                    let east = DVec3::Z.cross(mid).try_normalize().unwrap_or(DVec3::X);
                    let u = east.dot(e.normal) as f32 * e.width;
                    v += if e.a as usize == c { -u } else { u };
                }
                v / a.area[c].sqrt()
            })
            .collect();
        // (near a pole the east field itself turns inside a cell: not the grid's error)
        let worst = gain.iter().enumerate().filter(|(c, _)| a.lat[*c].to_degrees().abs() < 75.0).fold((0, 0f32), |b, (c, &g)| if g.abs() > b.1.abs() { (c, g) } else { b });
        assert!(worst.1.abs() < 0.02, "column {} gains {} of its width a second", worst.0, worst.1);
    }

    /// The same start, the same state after a day, on any number of threads.
    #[test]
    fn the_same_world_runs_the_same_weather() {
        let run = |threads: usize| {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
            pool.install(|| {
                let mut a = small();
                for _ in 0..120 {
                    a.step(10.0);
                }
                let mut h = 0xcbf29ce484222325u64;
                for x in a.theta.iter().map(|v| v.to_bits()).chain(a.vap.iter().copied()).chain(a.wind.iter().map(|v| v.to_bits())) {
                    h = (h ^ x as u64).wrapping_mul(0x100000001b3);
                }
                h
            })
        };
        assert_eq!(run(1), run(4));
    }

    #[test]
    #[ignore]
    fn probe_operator() {
        let (g, w) = test_world(48, 3900.0);
        let mut p = Params::default();
        p.push_scale = 0.0;
        if std::env::var("NOSPIN").is_ok() { p.spin = 0.0; }
        if std::env::var("NOMIX").is_ok() { p.k_mix = 0.0; }
        let mut a = Air::new(48, 3900.0, g, w, p);
        let mut x = 12345u64;
        for v in a.vel.iter_mut() {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *v = ((x >> 33) as f32 / (1u64 << 31) as f32 - 0.5) * 0.02;
        }
        a.draw();
        for k in 0..2000 {
            if k % 250 == 0 {
                let rms = |l: usize| (a.wind.iter().skip(l).step_by(LAYERS).map(|v| v * v).sum::<f32>() / (a.wind.len() / LAYERS) as f32).sqrt();
                eprintln!("step {k}: rms by layer {:.2e} {:.2e} {:.2e} {:.2e}", rms(0), rms(1), rms(2), rms(3));
            }
            a.momentum(10.0);
        }
    }

    #[test]
    #[ignore]
    fn probe_momentum() {
        let m: usize = std::env::var("M").ok().and_then(|x| x.parse().ok()).unwrap_or(48);
        let dt: f32 = std::env::var("DT").ok().and_then(|x| x.parse().ok()).unwrap_or(10.0);
        let per = (1800.0 / dt) as usize;
        for mom in [false, true] {
            let (g, w) = test_world(m, 3900.0);
            let mut p = Params::default();
            p.momentum = mom;
            if mom { if let Some(x) = std::env::var("SCALE").ok().and_then(|x| x.parse().ok()) { p.push_scale = x; } }
            if let Some(x) = std::env::var("SIDE").ok().and_then(|x| x.parse().ok()) { p.k_side = x; }
            let mut a = Air::new(m, 3900.0, g, w, p);
            let days: usize = std::env::var("DAYS").ok().and_then(|x| x.parse().ok()).unwrap_or(10);
            let mut speeds: Vec<f32> = Vec::new();
            for s in 0..days * per {
                a.step(dt);
                if s >= days * per / 2 && s % (per / 10) == 0 {
                    speeds.extend((0..a.n).filter(|&c| a.water[c] == 1.0).map(|c| { let (e, n) = a.surface_wind(c); (e * e + n * n).sqrt() }));
                }
            }
            speeds.sort_by(|x, y| x.total_cmp(y));
            let mean = speeds.iter().sum::<f32>() / speeds.len() as f32;
            if mom {
                // how rough the surface wind is from column to column: the neighbours' difference over the wind
                let v = |c: usize| { let (ex, ey) = basis(a.dir[c]); ex * a.vel[c * LAYERS * 2] as f64 + ey * a.vel[c * LAYERS * 2 + 1] as f64 };
                let d2 = a.edges.iter().map(|e| (v(e.a as usize) - v(e.b as usize)).length_squared()).sum::<f64>() / a.edges.len() as f64;
                let v2 = (0..a.n).map(|c| v(c).length_squared()).sum::<f64>() / a.n as f64;
                let at30 = (0..a.n).filter(|&c| v(c).length() > 29.9).count();
                eprintln!("roughness: neighbours' rms difference {:.2} m/s against rms wind {:.2}; {at30} columns at the clamp", d2.sqrt(), v2.sqrt());
            }
            let q = |f: f64| speeds[((speeds.len() - 1) as f64 * f) as usize];
            eprintln!("momentum {mom}: sea surface speed mean {mean:.2} median {:.2} p95 {:.2} max {:.2}", q(0.5), q(0.95), q(1.0));
            for (lo, hi) in [(-90.0, -60.0), (-60.0, -35.0), (-35.0, -15.0), (-15.0, 0.0), (0.0, 15.0), (15.0, 35.0), (35.0, 60.0), (60.0, 90.0f32)] {
                let cs: Vec<usize> = (0..a.n).filter(|&c| (lo..hi).contains(&a.lat[c].to_degrees())).collect();
                let m = |f: &dyn Fn(usize) -> f32| cs.iter().map(|&c| f(c)).sum::<f32>() / cs.len() as f32;
                let land: Vec<usize> = cs.iter().copied().filter(|&c| a.water[c] == 0.0).collect();
                let lsp = land.iter().map(|&c| { let (e, n) = a.surface_wind(c); (e * e + n * n).sqrt() }).sum::<f32>() / land.len().max(1) as f32;
                eprintln!("  {lo:>4}..{hi:<4} east {:6.2} north {:6.2} speed {:5.2} land {:5.2} theta0 {:6.1} theta3 {:6.1}", m(&|c| a.surface_wind(c).0), m(&|c| a.surface_wind(c).1), m(&|c| { let (e, n) = a.surface_wind(c); (e * e + n * n).sqrt() }), lsp, m(&|c| a.theta[c * LAYERS]), m(&|c| a.theta[c * LAYERS + 3]));
            }
        }
    }

    /// The bands: easterlies at the equator, westerlies in the middle latitudes, after the wind settled.
    #[test]
    fn trades_blow_from_the_east_and_westerlies_from_the_west() {
        let mut a = bands();
        for _ in 0..200 {
            a.step(10.0);
        }
        let mean_east = |lo: f32, hi: f32| {
            let cs: Vec<usize> = (0..a.n).filter(|&c| a.water[c] == 1.0 && (lo..hi).contains(&a.lat[c].to_degrees().abs())).collect();
            cs.iter().map(|&c| a.surface_wind(c).0).sum::<f32>() / cs.len() as f32
        };
        assert!(mean_east(0.0, 15.0) < -1.0, "trades {}", mean_east(0.0, 15.0));
        assert!(mean_east(35.0, 55.0) > 1.0, "westerlies {}", mean_east(35.0, 55.0));
    }

    /// An ice sheet keeps its air within a few K of melting in the polar summer, as at a real sheet's margin in July
    /// (bugs/2026-11-29_15-16-03: 17.7 C over the ice at 80 N in late spring): it reflects as snow and the sun's
    /// surplus melts it rather than warming it. The same land bare reaches the twenties under the midnight sun.
    /// (5.6 C here: on a planet of 1 km the cap is a few columns wide among warm ones.)
    #[test]
    fn an_ice_sheet_keeps_the_polar_summer_near_melting() {
        let summer = |iced: bool| {
            let (m, r) = (16, 1000.0);
            let (mut g, mut w) = test_world(m, r);
            let polar = |a: &Air, c: usize| a.lat[c].to_degrees() > 70.0;
            let a = Air::new(m, r, g.clone(), w.clone(), Params::default());
            for c in (0..a.n).filter(|&c| polar(&a, c)) {
                (g[c], w[c]) = (30.0, 0.0);
            }
            let mut a = Air::new(m, r, g, w, Params::default());
            if iced {
                a.set_ice((0..a.n).map(|c| if polar(&a, c) { 1.0 } else { 0.0 }).collect());
            }
            a.t = 0.0;
            // from the spring equinox to past the northern solstice
            a.steps((0.3 * a.year / 10.0) as usize, 10.0);
            let cs: Vec<usize> = (0..a.n).filter(|&c| polar(&a, c)).collect();
            cs.iter().map(|&c| a.surface_t(c)).sum::<f32>() / cs.len() as f32
        };
        let (bare, ice) = (summer(false), summer(true));
        eprintln!("the polar summer's surface air: bare {bare:.1} C, iced {ice:.1} C");
        assert!(bare > 15.0, "bare polar land {bare:.1} C: the test has no teeth");
        assert!(ice < 8.0, "the ice sheet's air {ice:.1} C");
    }

    /// The `/heat` dev command's warming (bugs/2026-11-29_15-18-00): the whole planet's air settles about that many
    /// K warmer, as a brighter sun would leave it.
    #[test]
    fn a_heat_laid_on_is_followed_over_a_jump() {
        // (the review: the heat was laid on both runs of `skip` and cancelled, so a warp did not speed it)
        let mean = |a: &Air| (0..a.n).map(|c| a.surface_t(c) * a.area[c]).sum::<f32>() / a.area.iter().sum::<f32>();
        let mut a = small();
        a.steps(200, 10.0);
        let (mut warm, mut same) = (small(), small());
        (warm.tg, warm.theta, same.tg, same.theta) = (a.tg.clone(), a.theta.clone(), a.tg.clone(), a.theta.clone());
        (warm.t, same.t) = (a.t, a.t);
        warm.skip(20000.0, 20.0);
        same.skip(20000.0, 0.0);
        assert_eq!(warm.p.heat, 20.0);
        assert!(mean(&warm) - mean(&same) > 8.0, "the jump warms toward +20 K: {:.1} against {:.1}", mean(&warm), mean(&same));
    }

    #[test]
    fn a_heat_laid_on_warms_the_planet_by_about_as_much() {
        let mean = |heat: f32| {
            let mut a = small();
            a.p.heat = heat;
            a.steps(2000, 10.0);
            (0..a.n).map(|c| a.surface_t(c) * a.area[c]).sum::<f32>() / a.area.iter().sum::<f32>()
        };
        let (cold, warm, colder) = (mean(0.0), mean(20.0), mean(-20.0));
        eprintln!("the planet's surface air: {colder:.1} C at -20, {cold:.1} C, {warm:.1} C at +20");
        assert!((warm - cold - 20.0).abs() < 5.0 && (cold - colder - 20.0).abs() < 5.0, "{colder:.1} {cold:.1} {warm:.1}");
    }

    /// The seasons reach the whole column (the upper air's balance follows the sun's declination, not only
    /// the ground's), and the winds follow the sun: the westerlies blow harder in the winter hemisphere.
    #[test]
    fn summer_warms_the_whole_column_and_winter_drives_the_westerlies() {
        let held = |y: f64| {
            let mut a = bands();
            a.hold = Some(y);
            for _ in 0..1800 {
                a.step(10.0);
            }
            let band = |lo: f32, hi: f32| (0..a.n).filter(|&c| (lo..hi).contains(&a.lat[c].to_degrees())).collect::<Vec<usize>>();
            let (north, south) = (band(35.0, 55.0), band(-55.0, -35.0));
            let mean = |cs: &[usize], f: &dyn Fn(usize) -> f32| cs.iter().map(|&c| f(c)).sum::<f32>() / cs.len() as f32;
            let up = mean(&north, &|c| a.theta[c * LAYERS + 3]);
            let ground = mean(&north, &|c| a.surface_t(c));
            (up, ground, mean(&north, &|c| a.surface_wind(c).0), mean(&south, &|c| a.surface_wind(c).0))
        };
        let year = crate::sky::YEAR;
        let (summer, winter) = (held(0.25 * year), held(0.75 * year));
        eprintln!("45 N summer {summer:?} winter {winter:?}");
        assert!(summer.0 - winter.0 > 10.0, "the upper air at 45 N: summer {} winter {}", summer.0, winter.0);
        assert!(summer.1 - winter.1 > 8.0, "the surface air at 45 N: summer {} winter {}", summer.1, winter.1);
        // the north's westerlies in its winter, against its summer, and the south's the other way
        assert!(winter.2 > 1.3 * summer.2, "north westerlies: winter {} summer {}", winter.2, summer.2);
        assert!(summer.3 > 1.3 * winter.3, "south westerlies: its winter {} its summer {}", summer.3, winter.3);
    }

    /// A barometer's pressure ([draft]): a column warmer than the rest has a low at its ground, a colder one a high, and the planet's
    /// mean is none.
    #[test]
    fn a_warm_column_has_a_low_at_its_ground() {
        let (g, w) = test_world(24, 3900.0);
        let mut a = Air::new(24, 3900.0, g, w, Params::default());
        a.theta.iter_mut().for_each(|t| *t = 20.0);
        let (warm, cold) = (5, 300);
        a.theta[warm * LAYERS..warm * LAYERS + LAYERS].iter_mut().for_each(|t| *t += 10.0);
        a.theta[cold * LAYERS..cold * LAYERS + LAYERS].iter_mut().for_each(|t| *t -= 10.0);
        let p = a.surface_lows();
        let mean = (0..a.n).map(|c| p[c] as f64 * a.area[c] as f64).sum::<f64>() / a.area.iter().map(|&x| x as f64).sum::<f64>();
        assert!(p[warm] < -10.0 && p[cold] > 10.0 && mean.abs() < 1e-2, "warm {} cold {} mean {mean}", p[warm], p[cold]);
        println!("a column 10 K warm: {:.0} Pa", p[warm]);
    }

    /// Air of one heat over hills, the heat the pressure is reckoned from (T0), is pushed nowhere: a column's surface
    /// layer is thinner over high ground, and its heat over a reference that is not the air's own would push it
    /// along the slope (ADR 0264).
    #[test]
    fn air_at_the_reference_heat_rests_over_hills() {
        let (g, w) = test_world(48, 3900.0);
        assert!(g.iter().any(|&h| h > 50.0), "hills");
        let mut a = Air::new(48, 3900.0, g, w, Params::default());
        a.theta.iter_mut().for_each(|t| *t = 288.0 - 273.15);
        a.momentum(10.0);
        let most = a.vel.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(most < 1e-4, "pushed to {most} m/s in a step");
    }

    /// A fine grid handed a coarse one's wind (the bake's coarse year, ADR 0264) blows as the coarse one did, not from
    /// rest.
    #[test]
    fn a_fine_grid_takes_the_coarse_ones_wind() {
        let r = 3900.0;
        let (g, w) = test_world(24, r);
        let mut coarse = Air::new(24, r, g, w, Params::default());
        for _ in 0..12 * 90 {
            coarse.step(20.0);
        }
        let (g, w) = test_world(48, r);
        let mut fine = Air::new(48, r, g, w, Params::default());
        let gc = cube::Grid::new(24, r);
        let parent: Vec<usize> = (0..fine.n).map(|c| gc.locate(fine.dir[c]) as usize).collect();
        fine.take_wind(&coarse, &parent);
        let mean = |a: &Air| (0..a.n).map(|c| { let (e, n) = a.surface_wind(c); (e * e + n * n).sqrt() }).sum::<f32>() / a.n as f32;
        let (cm, fm) = (mean(&coarse), mean(&fine));
        assert!(cm > 2.0 && (fm / cm - 1.0).abs() < 0.1, "coarse {cm} m/s, fine {fm}");
    }

    /// The push's share scales with the radius (ADR 0264): the same heat from equator to pole pushes the air of a
    /// planet twice the size as hard, not half as hard, so every size's sea gets the same wind.
    #[test]
    fn a_larger_planets_air_is_pushed_as_hard() {
        let mean = |r: f64| {
            let (g, w) = test_world(24, r);
            let mut a = Air::new(24, r, g, w, Params::default());
            a.step(10.0);
            (0..a.n).map(|c| { let (e, n) = a.surface_wind(c); (e * e + n * n).sqrt() }).sum::<f32>() / a.n as f32
        };
        let (small, large) = (mean(3900.0), mean(7800.0));
        assert!(small > 0.0 && (large / small - 1.0).abs() < 0.1, "4 km {small} m/s after a step, 8 km {large}");
    }

    /// A grid restored from its kept state steps on as the one that ran, to the bit (a save, a recording's replay).
    #[test]
    fn a_restored_grid_steps_on_to_the_bit() {
        let mut a = small();
        for _ in 0..300 {
            a.step(10.0);
        }
        let (g, w) = test_world(16, 1000.0);
        let mut b = Air::new(16, 1000.0, g, w, Params::default());
        b.restore(&a.state()).unwrap();
        for _ in 0..50 {
            a.step(10.0);
            b.step(10.0);
        }
        assert!(a.state() == b.state(), "the restored grid's wind went its own way");
    }

    /// The wind by its forces (ADR 0264) blows over the sea as Earth's does, a few metres a second with storms
    /// (the bands gave 2 m/s, the sea's waves 5 to 25 cm), and the land's roughness slows it. From rest it takes about
    /// ten days to stir up; the bake runs a year.
    #[test]
    fn the_wind_by_its_forces_blows_over_the_sea_as_earths() {
        // on the 8 km planet's radius, new worlds' (ADR 0265; a smaller one's air blows weaker)
        let (g, w) = test_world(48, 7800.0);
        let mut a = Air::new(48, 7800.0, g, w, Params::default());
        let (mut sea, mut land) = (Vec::new(), Vec::new());
        let speed = |a: &Air, c: usize| {
            let (e, n) = a.surface_wind(c);
            (e * e + n * n).sqrt()
        };
        for s in 0..20 * 180 {
            a.step(10.0);
            if s >= 10 * 180 && s % 18 == 0 {
                sea.extend((0..a.n).filter(|&c| a.water[c] == 1.0).map(|c| speed(&a, c)));
                land.extend((0..a.n).filter(|&c| a.water[c] == 0.0).map(|c| speed(&a, c)));
            }
        }
        sea.sort_by(f32::total_cmp);
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
        let p95 = sea[(sea.len() - 1) * 95 / 100];
        eprintln!("sea mean {} p95 {p95} land mean {}", mean(&sea), mean(&land));
        assert!((4.0..9.0).contains(&mean(&sea)), "the sea's wind {} m/s", mean(&sea));
        assert!(p95 < 20.0, "the sea's p95 {p95} m/s");
        // (only just: the sideways mixing carries the sea's wind inland, 5.4 against 5.7 m/s)
        assert!(mean(&land) < mean(&sea), "land {} sea {}", mean(&land), mean(&sea));
    }
}

