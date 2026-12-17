//! A meteorite's impact (ADR 0230): the crater from the impactor's size, speed and angle by the
//! scaling of Collins, Melosh and Marcus (2005), dug as a bowl; the impactor's own matter left in its floor; what was
//! dug thrown out, a share as bodies on ballistic arcs, the rest laid as the rim and blanket, nearer for what lay
//! deeper (the overturned flap). Matter is counted: every solid block dug lands somewhere.
//! ADR 0319: the impact's heat melts some of the ground (`melt`), poured in the floor as lava; what stands within `LETHAL`
//! radii is killed (bugs/2026-11-30_19-04-25, 19-28-58).
//! ADR 0332: the heat boils the bowl's water first (`boil`), the melt takes what is left; the shock (`shock`) drives a
//! block's gas off where it passes the block's pressure (carbonates' CO2, `blocks.toml`'s `gas`): the block gone,
//! its gas in the air.
//! ADR 0338: past `ROCK_VAPOUR` the ground is vaporised, past `IRON_VAPOUR` the impactor too: what condenses from the
//! vapour, and a gassed carbonate's lime, is fine dust (`Crater::dust`) the server lofts into the air grid.
//! shortcut: a plant or other non-solid block in the bowl is blown away uncounted.
use crate::blocks::{AIR, BLOCKS};
use crate::world::{fold, Block, World, CS};
use glam::{DVec3, IVec3};
use rayon::prelude::*;
use std::collections::HashSet;

/// A strike: the impactor's diameter (m), speed (m/s) and angle over the horizon (degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strike {
    pub size: f64,
    pub speed: f64,
    pub angle: f64,
}

/// The playtest's meteorite: an iron 1.9 m across at 1 km/s, 30 degrees up (low enough to be seen coming from where
/// F10's row watches): a crater of about 11 m in Terra's stone, some 20 m in dirt (ADR 0345).
pub const DEFAULT: Strike = Strike { size: 1.9, speed: 1000.0, angle: 30.0 };
/// What the impactor is made of, and its density and the ground's (kg/m³): meteoric iron ([draft] the meteorite falls;
/// was the core's iron-nickel, which no tool of the Steam Age takes).
pub const IMPACTOR: &str = "meteoric iron";
const IMPACTOR_RHO: f64 = 7800.0;
const GROUND_RHO: f64 = crate::rigid::BLOCK_KG;
/// Craters this wide or less are dug on the server's tick as the meteorite strikes; a wider one on a worker while
/// it comes in (ADR 0338), its edits applied a share a tick.
pub const ONE_TICK: f64 = 40.0;
/// The largest crater dug in blocks, m across: a larger one is a record, the land worked out from it (`scar`, and
/// `world::Melt` for its glowing floor), at no cost to the tick however large it is.
pub const MAX_DIAMETER: f64 = 100.0;
/// The planet destroyer: an iron 0.37 of the body's radius across at 49 times the home's escape speed from that
/// radius (20 km/s on the 4 km planet), 60 degrees up. It breaks the home by Leinhardt and Stewart's law with a third
/// to spare on every planet size (the world's G goes as 1 / radius, so the ratio does not change): Q_R some 1.3
/// Q_RD*, a third of the mass left in Terra. (ADR 0338's dinosaurs' impactor at the body's size, 6.7 m on the 4 km
/// planet, was some 1e-12 of the energy that breaks it.)
pub fn destroyer(radius: f64) -> Strike {
    Strike { size: 0.37 * radius, speed: 49.0 * (2.0 * crate::interior::G * radius).sqrt(), angle: 60.0 }
}
/// Blocks thrown as bodies at most; the rest is laid at once. 500 ejecta cost the solver 3.5 ms a tick (ADR 0226).
pub const THROWN: usize = 160;
/// A simple crater's depth over its diameter (its bowl, rim to floor).
const DEPTH: f64 = 0.2;
/// The blanket reaches this many crater radii; its thickness falls as the cube of the distance.
const BLANKET: f64 = 3.0;

/// Creatures within this many crater radii of the strike die in it: the bowl and the rim's thick blanket.
pub const LETHAL: f64 = 2.0;
/// The share of the impactor's kinetic energy left as heat in the ground (O'Keefe and Ahrens: about a third to a
/// half of it for a strike into rock; the lower end).
const HEAT_SHARE: f64 = 0.3;

/// The heat strike `s` leaves in the ground, J: its share of the impactor's kinetic energy.
pub fn heat(s: &Strike) -> f64 {
    let mass = IMPACTOR_RHO * std::f64::consts::PI / 6.0 * s.size.powi(3);
    HEAT_SHARE * 0.5 * mass * s.speed * s.speed
}

/// The ground `joules` melt, m³: over what a cubic metre of rock takes to be lava (warmed from the air's heat to
/// lava's pour heat, then its latent heat; `data/fluids.toml`'s lava row). None past what the heat melts (ADR
/// 0345: a rock at 40 m/s warms its pit, it pours no lava; was a whole one at least).
pub fn melt(joules: f64) -> f64 {
    let row = crate::fluids::FLUIDS.now();
    let h = row.kind("lava").and_then(|k| row.get(k).heat.clone()).expect("data/fluids.toml's lava has its heat");
    let per_m3 = h.capacity as f64 * GROUND_RHO * (h.pour as f64 - crate::liquid::AMBIENT as f64) + h.latent as f64 * GROUND_RHO;
    joules.max(0.0) / per_m3
}

/// Linear shock speeds U = C + S u (m/s and none; Melosh 1989, table AII.2): iron for the impactor, granite for the ground.
const IRON_US: (f64, f64) = (3570.0, 1.92);
const ROCK_US: (f64, f64) = (3680.0, 1.24);
/// The exponent n the peak pressure falls by, as (a/r)^n past the impactor's radius a: Pierazzo, Vickery and Melosh
/// (1997)'s fit to the speed, n = -1.84 + 2.61 log10(v km/s), held to 1.5..3 outside the 10-50 km/s it was fit on.
pub fn decay(s: &Strike) -> f64 {
    (-1.84 + 2.61 * (s.speed / 1000.0).max(1e-3).log10()).clamp(1.5, 3.0)
}
/// The peak pressure at distance `r` m from the strike, Pa.
pub fn shock_at(s: &Strike, r: f64) -> f64 {
    shock(s) * (s.size / 2.0 / r).min(1.0).powf(decay(s))
}
/// The pressures past which the ground's rock and the impactor's iron are vaporised, Pa (incipient vaporisation:
/// Pierazzo et al. 1997, about 100 GPa for silicates; Ahrens and O'Keefe, about 200 GPa for iron).
const ROCK_VAPOUR: f64 = 100e9;
const IRON_VAPOUR: f64 = 200e9;
/// The heat of a gas the shock drives off, K. shortcut: one value (about a melt's), not the shock's own heating.
pub const GAS_K: f64 = 1500.0;

/// The peak shock pressure of strike `s` at contact, Pa: the planar impedance match of the impactor on the ground,
/// along the vertical part of its speed (Melosh 1989, ch. 4).
pub fn shock(s: &Strike) -> f64 {
    let v = s.speed * s.angle.to_radians().sin();
    let p = |rho: f64, (c, k): (f64, f64), u: f64| rho * (c + k * u) * u;
    // the ground's particle speed u: its pressure equals the impactor's at v - u (both rise with their speed)
    let (mut lo, mut hi) = (0.0, v);
    for _ in 0..60 {
        let u = 0.5 * (lo + hi);
        if p(GROUND_RHO, ROCK_US, u) < p(IMPACTOR_RHO, IRON_US, v - u) {
            lo = u;
        } else {
            hi = u;
        }
    }
    p(GROUND_RHO, ROCK_US, lo)
}

/// The strike's kinetic energy, J: the impactor's iron-nickel sphere at its speed.
pub fn energy(s: &Strike) -> f64 {
    0.5 * impactor_kg(s) * s.speed * s.speed
}

/// The impactor's mass, kg: its iron-nickel sphere.
pub fn impactor_kg(s: &Strike) -> f64 {
    IMPACTOR_RHO * std::f64::consts::PI / 6.0 * s.size.powi(3)
}

/// Leinhardt and Stewart (2012)'s c* for strengthless (gravity-held) bodies, 1.9 +- 0.3.
pub const C_STAR: f64 = 1.9;
/// Their mass-ratio exponent 2 / (3 mu-bar) - 1 for mu-bar 0.36: 0.852.
pub const RATIO_EXP: f64 = 0.852;

/// What a strike does to a whole body by Leinhardt and Stewart (2012): the specific energy in the centre-of-mass
/// frame `q_r` (J/kg), the catastrophic threshold for this mass ratio `q_rd` (J/kg, the strike that leaves half the
/// mass in the largest remnant), and the largest remnant's share of the two bodies' mass `lr`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Disruption {
    pub q_r: f64,
    pub q_rd: f64,
    pub lr: f64,
}

impl Disruption {
    /// Whether the body breaks: past the catastrophic threshold (the developer, 2026-12-02).
    pub fn breaks(&self) -> bool {
        self.q_r > self.q_rd
    }
}

/// An impactor of `m_imp` kg at `v` m/s into a body of `m_tar` kg and `r_tar` m, under the world's `big_g`:
/// Q_R = mu V^2 / 2 / M_tot (mu the reduced mass), Q_RD* = c* (3/5) G M_tot / R_C ((gamma + 1)^2 / (4 gamma))^0.852
/// (R_C the radius of both masses at the target's density, gamma = m_imp / m_tar), and the largest remnant's share
/// 1 - Q_R / (2 Q_RD*) up to 1.8 Q_RD*, 0.24 (Q_R / Q_RD*)^-1.5 past it. shortcut: head-on (their oblique strike's
/// smaller interacting mass is not taken); upgrade when a grazing strike should do less.
pub fn disruption(m_tar: f64, r_tar: f64, m_imp: f64, v: f64, big_g: f64) -> Disruption {
    let m_tot = m_tar + m_imp;
    let mu = m_tar * m_imp / m_tot;
    let q_r = 0.5 * mu * v * v / m_tot;
    let gamma = m_imp / m_tar;
    let r_c = r_tar * (m_tot / m_tar).cbrt();
    let q_rd = C_STAR * 0.6 * big_g * m_tot / r_c * ((gamma + 1.0).powi(2) / (4.0 * gamma)).powf(RATIO_EXP);
    let k = q_r / q_rd;
    let lr = if k < 1.8 { 1.0 - 0.5 * k } else { 0.24 * k.powf(-1.5) };
    Disruption { q_r, q_rd, lr }
}

/// Its energy as tonnes of TNT (4.184 GJ a tonne).
pub fn tnt_t(joules: f64) -> f64 {
    joules / 4.184e9
}

/// The radius of the fireball of an explosion of `joules`, m: Glasstone and Dolan's 66 m x (kilotons)^0.4 (an
/// impact's vapour plume is such a fireball; ADR 0340).
pub fn fireball_m(joules: f64) -> f64 {
    66.0 * (tnt_t(joules) / 1000.0).max(0.0).powf(0.4)
}

/// How high the hot cloud of an explosion of `joules` rises, m: a buoyant plume's top grows as its energy to the
/// quarter (Morton, Taylor and Turner), 3 km x (kilotons)^0.25 (a megaton some 17 km; ADR 0340).
pub fn cloud_m(joules: f64) -> f64 {
    3000.0 * (tnt_t(joules) / 1000.0).max(0.0).powf(0.25)
}

/// Holsapple's crater scaling for rock-like ground (Holsapple 1993; Holsapple and Housen 2007): the exponents mu and
/// nu, the volume's K1 and the strength term's K2, and the transient radius over the volume's cube root, Kr.
/// shortcut: one set for every ground, only its strength told apart (`strength`).
const MU: f64 = 0.55;
const NU: f64 = 0.4;
const K1: f64 = 0.2;
const K2: f64 = 0.75;
const KR: f64 = 1.1;
/// Stone's strength, Pa (`strength` of stone): the ground `diameter` assumes.
pub const ROCK_Y: f64 = 15e6;

/// A block's strength against an impact, Pa. shortcut: its hardness (the seconds a bare hand digs it, ADR 0034)
/// times 2 MPa (stone 15 MPa against Holsapple's hard rock's 18, dirt 1.5, sand 0.9), until blocks carry their own.
pub fn strength(block: u16) -> f64 {
    BLOCKS.get(block).map_or(0.0, |d| d.hardness as f64) * 2e6
}

/// The final crater's diameter (m) of strike `s` into ground of strength `y` Pa pulling `g` m/s² (ADR 0345): one law
/// from a pebble's dent to a planet's scar, Holsapple's pi-scaling with the strength and the gravity regimes in one
/// sum. The volume pi_V = rho_t V / m = K1 [pi2 r^((6nu-2-mu)/3mu) + (K2 pi3 r^((6nu-2)/3mu))^((2+mu)/2)]^(-3mu/(2+mu)),
/// pi2 = g a / U², pi3 = Y / (rho_t U²), r = rho_t / rho_i, U the speed into the ground, a the impactor's radius; the
/// transient crater 2 Kr V^(1/3) across, the final 1.25 times it (Collins et al. 2005). Small strikes are held by the
/// ground's strength, large ones by gravity; at most `MAX_DIAMETER`.
pub fn crater_m(s: &Strike, g: f64, y: f64) -> f64 {
    crater_full(s, g, y).min(MAX_DIAMETER)
}

/// `crater_m` without its cap (ADR 0351): past `MAX_DIAMETER` the crater is a scar on the land (`scar`).
pub fn crater_full(s: &Strike, g: f64, y: f64) -> f64 {
    let u = s.speed * s.angle.to_radians().sin().max(0.0);
    if u <= 0.0 || s.size <= 0.0 {
        return 0.0;
    }
    let r = GROUND_RHO / IMPACTOR_RHO;
    let mass = IMPACTOR_RHO * std::f64::consts::PI / 6.0 * s.size.powi(3);
    let pi2 = g * s.size / 2.0 / (u * u);
    let pi3 = y / (GROUND_RHO * u * u);
    let sum = pi2 * r.powf((6.0 * NU - 2.0 - MU) / (3.0 * MU)) + (K2 * pi3 * r.powf((6.0 * NU - 2.0) / (3.0 * MU))).powf((2.0 + MU) / 2.0);
    let volume = K1 * sum.powf(-3.0 * MU / (2.0 + MU)) * mass / GROUND_RHO;
    1.25 * 2.0 * KR * volume.cbrt()
}

/// The scar of a crater `diameter` m across at unit direction `up` from the body's centre (ADR 0351): the bowl `DEPTH`
/// of its width deep, the rim 0.036 of it high (Pike's simple craters), the blanket out to `BLANKET` radii.
pub fn scar(up: DVec3, diameter: f64) -> crate::world::Scar {
    crate::world::Scar { dir: up.normalize(), radius: diameter / 2.0, depth: DEPTH * diameter, rim: 0.036 * diameter }
}


/// Points a scar's bowl is sampled at for its water and rock (`scar_heat`).
const SCAR_SAMPLES: usize = 2048;
/// The most iron cells a scar's floor is given (`scar_lens`): a lens of some 21 m.
const LENS_MAX: f64 = 20_000.0;

/// What a scar's strike does with its heat and its rock (ADR 0351), as `dig` and `boil` do for a crater of blocks,
/// reckoned from `SCAR_SAMPLES` points over its bowl before it is reshaped: the water there boiled first by its share of
/// what the bowl held, the rest of the heat melting rock (at most the bowl); the gas each kind of block gives off where
/// the shock passes its pressure (and the lime left as dust); the impactor's iron left unless it was vaporised.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScarHeat {
    pub water_m3: f64,
    pub steam_kg: f64,
    pub melt_m3: f64,
    /// (`gas::SPECIES`, kg)
    pub gas: Vec<(usize, f64)>,
    /// The dust it lofts, kg: the rock its shock vaporises (a half sphere out to where it falls to `ROCK_VAPOUR`,
    /// within the bowl) and the impactor past `IRON_VAPOUR`, less the gas-bearing rock's share driven off as gas,
    /// plus that rock's residue.
    pub dust: f64,
    pub iron_m3: f64,
}

pub fn scar_heat(world: &World, hit: Block, s: &Strike, radius: f64, depth: f64, seed: u64) -> ScarHeat {
    let mut rng = Rng(seed);
    let body = &world.bodies[hit.body as usize];
    let up = (world.block_centre(hit) - body.centre).normalize();
    let (e1, e2) = (up.any_orthonormal_vector(), up.cross(up.any_orthonormal_vector()));
    let g0 = world.ground();
    let (mut water_m, mut kinds) = (0.0, std::collections::HashMap::<u16, usize>::new());
    for _ in 0..SCAR_SAMPLES {
        let (x, a) = (radius * rng.f().sqrt(), rng.f() * std::f64::consts::TAU);
        let q = (up * (x / body.radius).cos() + (e1 * a.cos() + e2 * a.sin()) * (x / body.radius).sin()).normalize();
        let top = world.air_over_ground(hit.body as usize, q);
        let (lo, hi) = crate::liquid::Ground::generated(&g0, World::col(top));
        water_m += (hi - lo).max(0) as f64 / crate::liquid::U as f64;
        // shortcut: the rock's kinds are the ground's top blocks (a soil cap hides limestone under it); upgrade by
        // sampling down the bowl's depth
        *kinds.entry(world.block(Block { pos: top.pos - IVec3::Z, ..top })).or_default() += 1;
    }
    let area = std::f64::consts::PI * radius * radius;
    let water_m3 = water_m / SCAR_SAMPLES as f64 * area;
    let bowl = area * depth / 2.0;
    let rows = crate::fluids::FLUIDS.now();
    let wr = rows.get(crate::fluids::WATER);
    let h = wr.heat.as_ref().expect("data/fluids.toml's water has its heat");
    let j_kg = h.capacity as f64 * (wr.boil.as_ref().map_or(100.0, |b| b.at as f64) - h.pour as f64).max(0.0) + h.vaporise as f64;
    let joules = heat(s);
    let steam_kg = (water_m3 * wr.density as f64).min(joules * water_m3 / (water_m3 + bowl).max(1.0) / j_kg);
    let melt_m3 = melt(joules - steam_kg * j_kg).min(bowl);
    // the gas: each kind's share of the samples, out to where the shock falls to its pressure
    let (p0, a, n) = (shock(s), s.size / 2.0, decay(s));
    // (each shell within the bowl: a strike larger than its scar's cap drives off no more than the bowl held)
    let shell = |p: f64| if p0 > p { 2.0 / 3.0 * std::f64::consts::PI * ((a * (p0 / p).powf(1.0 / n)).min(radius).powi(3) - a.min(radius).powi(3)).max(0.0) } else { 0.0 };
    let iron_gone = p0 >= IRON_VAPOUR;
    let (mut gas, mut dust) = (Vec::new(), shell(ROCK_VAPOUR) * GROUND_RHO + if iron_gone { IMPACTOR_RHO * std::f64::consts::PI / 6.0 * s.size.powi(3) } else { 0.0 });
    let mut kinds: Vec<(u16, usize)> = kinds.into_iter().collect();
    kinds.sort();
    for (m, k) in kinds {
        let Some((name, share, at)) = BLOCKS.get(m).and_then(|d| d.gas.as_ref()) else { continue };
        let f = k as f64 / SCAR_SAMPLES as f64;
        let kg = f * shell(*at as f64 * 1e9) * GROUND_RHO;
        if kg <= 0.0 {
            continue;
        }
        let sp = crate::gas::SPECIES.iter().position(|x| x.name == *name).expect("blocks.rs checks a gas's species");
        gas.push((sp, kg * *share as f64));
        // (its rock inside the vapour's shell counted there as dust: gassed instead, its lime the dust)
        dust += kg * (1.0 - *share as f64) - f * shell(ROCK_VAPOUR) * GROUND_RHO;
    }
    let iron_m3 = if iron_gone { 0.0 } else { std::f64::consts::PI / 6.0 * s.size.powi(3) };
    ScarHeat { water_m3, steam_kg, melt_m3, gas, dust: dust.max(0.0), iron_m3 }
}

/// The impactor's iron in a scar's floor (ADR 0351): a half sphere of `m3` (at most `LENS_MAX` cells) under the ground
/// at unit direction `up` on body `bi`, as it is after the scar, `iron` in each cell.
pub fn scar_lens(world: &World, bi: usize, up: DVec3, m3: f64, iron: u16) -> Vec<(Block, u16)> {
    let rho = (3.0 * m3.min(LENS_MAX) / std::f64::consts::TAU).cbrt();
    let mut out = Vec::new();
    for (top, r) in disc(world, bi, up, rho) {
        for dz in 1..=((rho * rho - r * r).sqrt().round() as i32).max(1) {
            let b = Block { pos: top.pos - IVec3::Z * dz, ..top };
            if b.pos.z >= 0 {
                out.push((b, iron));
            }
        }
    }
    out
}

/// The most of a scar's melt poured as live lava (`scar_pool`): the pool `a_scar_pools_cost` timed. The rest is left
/// as the scar's floor, its melt sheet frozen at once: poured, a 1 km meteorite's 133 million m3 spread over its 3.7 km
/// bowl and held the tick at half a second (ADR 0369; bugs/2026-12-03_14-40-19).
pub const LIVE_MELT: f64 = 180_000.0;

/// How far from its middle `m3` of melt reaches, standing as a pool in the paraboloid bowl of `scar`, m.
pub fn pool_radius(scar: &crate::world::Scar, m3: f64) -> f64 {
    let (r, d) = (scar.radius.max(1.0), (scar.depth + scar.rim).max(1.0));
    let h = (2.0 * d * m3.max(0.0) / (std::f64::consts::PI * r * r)).sqrt().min(d);
    (r * (h / d).sqrt()).max(1.0)
}

/// Where a scar's melt of `m3` is poured (ADR 0351): all of it, as a pool stands in its paraboloid bowl `scar`, its
/// level h over the floor's middle where pi R^2 h^2 / (2 D) holds it (D the bowl's depth to its rim's top), each column
/// as deep as the level over its floor; as (a cell of the column, its layer not its ground's, m3), the middle first
/// (`pour_column` finds its ground). Its whole width, so it lies as it ends (ADR 0390): poured deeper over 10,000 columns
/// in its middle it flowed for minutes.
pub fn scar_pool(world: &World, bi: usize, scar: &crate::world::Scar, m3: f64) -> Vec<(Block, i64)> {
    let m3 = m3.min(LIVE_MELT);
    let wide = pool_radius(scar, m3);
    let mut cols = disc_cols(world, bi, scar.dir, wide);
    cols.sort_by(|a, b| a.1.total_cmp(&b.1).then(key(a.0).cmp(&key(b.0))));
    // each column's share of the lens (as deep as the level over its floor), scaled so all of `m3` is poured
    let share: Vec<f64> = cols.iter().map(|&(_, x)| (1.0 - (x / wide).powi(2)).max(0.0) + 0.05).collect();
    let sum: f64 = share.iter().sum::<f64>().max(1e-9);
    let (mut want, mut poured) = (0.0, 0);
    let mut out: Vec<(Block, i64)> = Vec::with_capacity(cols.len());
    for (&(top, _), s) in cols.iter().zip(&share) {
        // (what rounding leaves goes to the next column)
        want += m3 * s / sum;
        let m = want.round() as i64 - poured;
        if m > 0 {
            out.push((top, m));
            poured += m;
        }
    }
    out
}

/// The air cell over the ground of `col`'s column (ADR 0351: a scar's pool poured a column a time).
pub fn pour_column(world: &World, col: Block) -> Block {
    let body = &world.bodies[col.body as usize];
    world.air_over_ground(col.body as usize, (world.block_centre(col) - body.centre).normalize())
}

/// The columns of body `bi` within `rho` m along the ground of unit direction `up`: (the air cell over each one's
/// ground, its distance, m).
fn disc(world: &World, bi: usize, up: DVec3, rho: f64) -> Vec<(Block, f64)> {
    disc_cols(world, bi, up, rho).into_iter().map(|(c, r)| (pour_column(world, c), r)).collect()
}

/// `disc` without each column's ground: a cell of each, at the middle's layer.
fn disc_cols(world: &World, bi: usize, up: DVec3, rho: f64) -> Vec<(Block, f64)> {
    let body = &world.bodies[bi];
    if rho < 0.5 {
        return Vec::new();
    }
    let mid = world.air_over_ground(bi, up);
    let k = (rho / 0.6).ceil() as i32 + 1;
    let mut out = Vec::new();
    for di in -k..=k {
        for dj in -k..=k {
            let (f, i, j) = fold(mid.face as usize, mid.pos.x + di, mid.pos.y + dj, body.n);
            let col = Block { body: mid.body, face: f as u8, pos: IVec3::new(i, j, mid.pos.z) };
            let d = (world.block_centre(col) - body.centre).normalize();
            let r = d.dot(up).clamp(-1.0, 1.0).acos() * body.radius;
            if r < rho {
                out.push((col, r));
            }
        }
    }
    // (near a cube's corner `fold` gives some columns twice: each once; shortcut: the third face's wedge there is
    // left out)
    out.sort_by_key(|(b, _)| (b.face, b.pos.x, b.pos.y));
    out.dedup_by_key(|(b, _)| (b.face, b.pos.x, b.pos.y));
    out
}

/// The blocks a scar's strike throws (ADR 0351), `THROWN` of them from its bowl's ground before the land is reshaped:
/// each the top block of a point spread evenly over the bowl `radius` m round `hit`, as `dig`'s by Housen's speeds
/// from where it lay, at least enough to land past the rim, 45 degrees up and outward.
pub fn scar_ejecta(world: &World, hit: Block, s: &Strike, dir: DVec3, radius: f64, seed: u64) -> Vec<Thrown> {
    let mut rng = Rng(seed);
    let body = &world.bodies[hit.body as usize];
    let up = (world.block_centre(hit) - body.centre).normalize();
    let g = world.gravity(world.block_centre(hit)).length().max(0.1);
    let ahead = (dir - up * dir.dot(up)).normalize_or_zero();
    let fastest = s.speed * s.angle.to_radians().sin().max(0.0) / 2.0;
    let (e1, e2) = (up.any_orthonormal_vector(), up.cross(up.any_orthonormal_vector()));
    let mut out = Vec::new();
    for _ in 0..THROWN {
        // (within 0.9 radii: past it the rim has risen over where it lay)
        let (x, a) = (0.9 * radius * rng.f().sqrt(), rng.f() * std::f64::consts::TAU);
        let side = e1 * a.cos() + e2 * a.sin();
        let q = (up * (x / body.radius).cos() + side * (x / body.radius).sin()).normalize();
        let top = world.air_over_ground(hit.body as usize, q);
        let ground = Block { pos: top.pos - IVec3::Z, ..top };
        let m = world.block(ground);
        if !BLOCKS.solid(m) {
            continue;
        }
        let housen = 0.55 * (g * radius).sqrt() * (x.max(s.size / 2.0) / radius).powf(-1.0 / MU);
        let speed = housen.min(fastest).max((1.2 * g * radius).sqrt());
        let flat = (side + ahead * 0.3).normalize();
        let lift = (40.0 + 10.0 * rng.f()).to_radians();
        let w = DVec3::new(rng.f() - 0.5, rng.f() - 0.5, rng.f() - 0.5) * 8.0;
        out.push(Thrown { block: m, pos: world.block_centre(ground), v: (flat * lift.cos() + q * lift.sin()) * speed, w });
    }
    out
}

/// How many speeds an impact's plume is split into (`plume`).
pub const PLUME_BINS: usize = 6;

/// Where an impact's dust and vapour come down (ADR 0346): its plume split into `PLUME_BINS` speeds, each a share of
/// the mass and the reach, m along the ground, it falls within on a body of radius `body_r` pulling `g`. The slowest
/// leaves the rim of a crater of radius `crater_r` at sqrt(g r) (the gravity regime's ejecta, Housen and Holsapple
/// 2011), the fastest at half the speed into the ground; the mass faster than v falls as v^(-3 mu). Each flies
/// ballistic at 45 degrees on the sphere (`thrown`), at least the crater's radius; past escape speed the whole sky.
/// shortcut: what leaves past escape speed is all counted as coming down over the whole body (a large impact's
/// spherules did), and no drag: until the air slows a plume.
pub fn plume(s: &Strike, g: f64, body_r: f64, crater_r: f64) -> [(f64, f64); PLUME_BINS] {
    let lo = (g * crater_r).max(1e-6).sqrt();
    let hi = (s.speed * s.angle.to_radians().sin().max(0.0) / 2.0).max(lo);
    let faster = |v: f64| (v / lo).powf(-3.0 * MU).min(1.0);
    let k = (hi / lo).powf(1.0 / PLUME_BINS as f64);
    std::array::from_fn(|i| {
        let (a, b) = (lo * k.powi(i as i32), lo * k.powi(i as i32 + 1));
        let share = if i + 1 == PLUME_BINS { faster(a) } else { faster(a) - faster(b) };
        (share, thrown((a * b).sqrt(), g, body_r).max(crater_r))
    })
}

/// How far along the ground, m, a body of radius `r` pulling `g` throws what leaves at `v` 45 degrees up (`plume`):
/// tan(theta/2) = (nu/2)/(1 - nu/2), nu = v²/(g r), the reach r theta; past escape speed (nu >= 2) everywhere,
/// `f64::INFINITY`.
fn thrown(v: f64, g: f64, r: f64) -> f64 {
    let nu = v * v / (g * r);
    if nu >= 2.0 {
        return f64::INFINITY;
    }
    r * 2.0 * (nu / 2.0).atan2(1.0 - nu / 2.0)
}

/// The final crater's diameter (m) on stone pulling `g` m/s² (`crater_m`).
pub fn diameter(s: &Strike, g: f64) -> f64 {
    crater_m(s, g, ROCK_Y)
}

/// What a meteoroid's contact with the ground makes (ADR 0345), by `crater_m` alone: a crater no wider than the
/// rock is none (it stays whole and goes on as a body: it bounces or comes to rest); one under `PIT_M` a pit
/// crushed in the ground, the rock lodged in it; a wider one a crater, with its blast, ejecta, heat and gas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Contact {
    Rest,
    Pit(f64),
    Crater(f64),
}
/// Craters narrower than this (m) are pits: a few cells crushed, no blast.
pub const PIT_M: f64 = 3.0;

/// The contact strike `s` makes with ground of strength `y` Pa pulling `g` m/s².
pub fn contact(s: &Strike, g: f64, y: f64) -> Contact {
    match crater_m(s, g, y) {
        d if d <= s.size.max(0.5) => Contact::Rest,
        d if d < PIT_M => Contact::Pit(d),
        d => Contact::Crater(d),
    }
}

/// A block thrown out: its block, where it starts (world), its velocity and spin.
#[derive(Clone, Debug, PartialEq)]
pub struct Thrown {
    pub block: u16,
    pub pos: DVec3,
    pub v: DVec3,
    pub w: DVec3,
}

/// What an impact does: the cells changed (each once, with its new block), the blocks thrown, the counts.
#[derive(Clone, Debug, Default)]
pub struct Crater {
    pub radius: f64,
    pub depth: f64,
    pub edits: Vec<(Block, u16)>,
    pub thrown: Vec<Thrown>,
    /// Solid blocks dug out of the bowl (the ground and what stood on it), of those laid in the rim and blanket, and
    /// of the impactor left in the floor. What stood on the blanket is flattened and lies under it, uncounted here.
    pub dug: usize,
    pub laid: usize,
    pub impactor: usize,
    /// Blocks the shock drove off as gas (`dug = laid + thrown + gassed`), and their gas: (cell, `gas::SPECIES`, kg).
    pub gassed: usize,
    pub gas: Vec<(Block, usize, f64)>,
    /// Blocks the shock vaporised (`dug = laid + thrown + gassed + vaporised`), and the fine dust, kg, that their
    /// vapour, a gassed block's residue and a vaporised impactor condense to (ADR 0338).
    pub vaporised: usize,
    pub dust: f64,
    /// How many of `edits` are the bowl's (the rest the rim and blanket), each part nearest the strike first after
    /// `in_order`: a crater applied over ticks opens its bowl before its blanket lands.
    pub bowl: usize,
}

impl Crater {
    /// Its edits put in the order a crater forms, from `hit`: the bowl from its middle out, then the blanket from
    /// the rim out (ejecta landing further later), a column at a time from its top down. For a crater applied over
    /// ticks: a column's cells in one tick, so the water finds its gaps once (by the cells' own distance each tick
    /// touched a shell of thousands of columns, and their regaps took 1.3 s a tick; ADR 0338).
    pub fn in_order(&mut self, world: &World, hit: Block) {
        let p = world.block_centre(hit);
        // (a distance is never negative, so its bits order as it does; each cell's worked out once)
        let key = |e: &(Block, u16)| {
            let b = e.0;
            let axis = world.block_centre(Block { pos: IVec3::new(b.pos.x, b.pos.y, hit.pos.z), ..b });
            ((axis - p).length_squared().to_bits(), b.face, b.pos.x, b.pos.y, -b.pos.z)
        };
        let (bowl, blanket) = self.edits.split_at_mut(self.bowl);
        bowl.par_sort_by_cached_key(key);
        blanket.par_sort_by_cached_key(key);
    }
}

/// An order of cells for ties, so the same strike digs the same everywhere.
fn key(b: Block) -> (u8, i32, i32, i32) {
    (b.face, b.pos.x, b.pos.y, b.pos.z)
}

/// `n` whole blocks shared by `weight`, the largest remainders taking what the floors leave, so they add up to n.
fn share(weight: &[f64], n: usize) -> Vec<usize> {
    let total: f64 = weight.iter().sum();
    let exact: Vec<f64> = weight.iter().map(|w| w / total * n as f64).collect();
    let mut count: Vec<usize> = exact.iter().map(|e| e.floor() as usize).collect();
    let mut order: Vec<usize> = (0..weight.len()).collect();
    order.sort_by(|&a, &b| (exact[b] - exact[b].floor()).total_cmp(&(exact[a] - exact[a].floor())).then(a.cmp(&b)));
    for &k in order.iter().take(n - count.iter().sum::<usize>()) {
        count[k] += 1;
    }
    count
}

/// A small deterministic stream (splitmix64).
struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The crater strike `s` makes with its centre on cell `hit` (the first solid cell it meets, or the ground's top
/// under it when that is a tree), coming along `dir`
/// (its unit direction of flight, world). Nothing is changed: the caller applies `edits` and throws `thrown`.
/// The ground a crater striking `hit` is dug in: the cell itself, or under a tree's crown or a build over the
/// generated surface the ground's top cell in its column (what stands over it is flattened by the blast).
pub fn ground_under(world: &World, hit: Block) -> Block {
    let body = &world.bodies[hit.body as usize];
    let at = |z: i32| Block { pos: IVec3::new(hit.pos.x, hit.pos.y, z), ..hit };
    let mut z = (body.layer_of(world.column_height(at(0))) - 0.5).floor() as i32;
    while z > 0 && !BLOCKS.solid(world.block(at(z))) {
        z -= 1;
    }
    at(hit.pos.z.min(z))
}

/// The strength of the ground a strike at `hit` meets (`strength` of `ground_under`'s block): what `contact` and
/// `dig` both size it by.
pub fn ground_strength(world: &World, hit: Block) -> f64 {
    strength(world.block(ground_under(world, hit)))
}

pub fn dig(world: &World, hit: Block, s: &Strike, dir: DVec3, seed: u64) -> Crater {
    dig_with(world, hit, s, dir, seed, BLOCKS.id(IMPACTOR), THROWN)
}

/// The diameter of the iron sphere of a 1 m block's mass, m: a block flying as a meteoroid (ADR 0350) strikes as that,
/// the impact's law being for an iron impactor.
pub fn block_size() -> f64 {
    (6.0 / std::f64::consts::PI * GROUND_RHO / IMPACTOR_RHO).cbrt()
}

/// `dig` by an impactor of `matter` (laid in its floor), throwing at most `throw_max` blocks as bodies, the rest laid
/// (ADR 0350: a block's own crater throws none, so craters do not breed craters).
pub fn dig_with(world: &World, hit: Block, s: &Strike, dir: DVec3, seed: u64, matter: u16, throw_max: usize) -> Crater {
    let mut rng = Rng(seed);
    let body = &world.bodies[hit.body as usize];
    let n = body.n;
    // the ground's top cell in a column: what stands over it (a tree, a build) is flattened by the blast; under the
    // generated surface where that was dug (a pit, an earlier crater: the review)
    let ground = |face: u8, i: i32, j: i32| {
        let at = |z: i32| Block { body: hit.body, face, pos: IVec3::new(i, j, z) };
        let mut z = (body.layer_of(world.column_height(at(0))) - 0.5).floor() as i32;
        while z > 0 && !BLOCKS.solid(world.block(at(z))) {
            z -= 1;
        }
        z
    };
    // a meteorite goes through a tree's crown to the ground
    let hit = ground_under(world, hit);
    let p = world.block_centre(hit);
    let up = (p - body.centre).normalize();
    let g = world.gravity(p).length().max(0.1);
    let radius = crater_m(s, g, strength(world.block(hit))) / 2.0;
    let depth = DEPTH * 2.0 * radius;
    // over the bowl everything in the way goes too (trees), up to this height: walked up from the ground until `GAP`
    // open cells in a row (a crown over its trunk is reached, the empty sky is not walked: ADR 0338)
    let clear = radius.max(12.0);
    const GAP: i32 = 4;
    let column = |di: i32, dj: i32| {
        let (f, i, j) = fold(hit.face as usize, hit.pos.x + di, hit.pos.y + dj, n);
        (f as u8, i, j)
    };
    // the height over the hit and the distance from its axis, of a point
    let place = |c: DVec3| {
        let q = c - p;
        let h = q.dot(up);
        (h, (q - up * h).length())
    };
    // a column's height tile built before its cells are read: without one a baked planet works out the column's
    // height, ground, rock and plants again for every cell (the 610 m dig on the 8 km map took 98 s; ADR 0338)
    let warm = |cols: &mut dyn Iterator<Item = (u8, i32, i32)>| {
        let tiles: HashSet<(u8, i32, i32)> = cols.map(|(f, i, j)| (f, i.div_euclid(CS), j.div_euclid(CS))).collect();
        tiles.into_par_iter().for_each(|(f, x, y)| {
            body.tile(f, 0, x, y);
        });
    };
    // columns are 0.7 to 1 m wide (ADR 0033)
    let reach = |r: f64| (r / 0.6).ceil() as i32 + 2;
    // the ground dug (cell, block, height over the hit, distance from the axis), and what stood over it, a column
    // at a time on every core (ADR 0338), each column once (past a cube's corner two offsets fold onto one)
    let mut solid: Vec<(Block, u16, f64, f64)> = Vec::new();
    let mut standing: Vec<u16> = Vec::new();
    let mut edits: Vec<(Block, u16)> = Vec::new();
    let k = reach(radius);
    let mut seen = HashSet::new();
    let bowl_cols: Vec<(u8, i32, i32)> = (-k..=k).flat_map(|di| (-k..=k).map(move |dj| (di, dj))).map(|(di, dj)| column(di, dj)).filter(|c| seen.insert(*c)).collect();
    warm(&mut bowl_cols.iter().copied());
    let per: Vec<_> = bowl_cols
        .par_iter()
        .map(|&(face, i, j)| {
            let (mut solid, mut standing, mut edits) = (Vec::new(), Vec::new(), Vec::new());
            let at = |z: i32| Block { body: hit.body, face, pos: IVec3::new(i, j, z) };
            // (a column whose axis distance at the hit's layer is a cell past the radius holds none of the bowl)
            if place(world.block_centre(at(hit.pos.z))).1 >= radius + 1.0 {
                return (solid, standing, edits);
            }
            let top = ground(face, i, j);
            // the bowl from the ground down to its floor, then what stands over the ground up to `clear`
            let mut take = |b: Block, above: bool| -> Option<bool> {
                if b.pos.z < 0 || world.closed_floor(b) {
                    return Some(false);
                }
                let (h, r) = place(world.block_centre(b));
                // (walking down, a cell over `clear` or outside the rim is passed, not an end: the columns close in
                // on the axis with depth, and a cliff's foot is still in the bowl; the review)
                if !above && h > -depth * (1.0 - (r / radius).min(1.0).powi(2)) && (r >= radius || h > clear) {
                    return Some(false);
                }
                if r >= radius || (!above && h <= -depth * (1.0 - (r / radius).powi(2))) || h > clear {
                    return None;
                }
                let m = world.block(b);
                if m == AIR {
                    return Some(false);
                }
                if BLOCKS.solid(m) && above {
                    standing.push(m);
                } else if BLOCKS.solid(m) {
                    solid.push((b, m, h, r));
                }
                edits.push((b, AIR));
                Some(true)
            };
            let mut z = top;
            while z >= 0 && take(at(z), false).is_some() {
                z -= 1;
            }
            let (mut z, mut open) = (top + 1, 0);
            while open < GAP {
                match take(at(z), true) {
                    None => break,
                    Some(true) => open = 0,
                    Some(false) => open += 1,
                }
                z += 1;
            }
            (solid, standing, edits)
        })
        .collect();
    for (a, b, c) in per {
        solid.extend(a);
        standing.extend(b);
        edits.extend(c);
    }
    let dug = solid.len() + standing.len();
    // the impactor's own matter (a sphere of its size, a block at least) in the deepest cells near the axis
    let iron = matter;
    // (vaporised past `IRON_VAPOUR`: none of it is left, it is dust)
    let iron_gone = shock(s) >= IRON_VAPOUR;
    let impactor = if iron_gone { 0 } else { ((std::f64::consts::PI / 6.0 * s.size.powi(3)).round() as usize).max(1) };
    let mut floor: Vec<usize> = (0..solid.len()).collect();
    floor.par_sort_by(|&a, &b| (solid[a].2 + solid[a].3).total_cmp(&(solid[b].2 + solid[b].3)));
    let floor_cells: HashSet<Block> = floor.iter().take(impactor).map(|&k| solid[k].0).collect();
    for e in edits.iter_mut() {
        if floor_cells.contains(&e.0) {
            e.1 = iron;
        }
    }
    // the shock drives a block's gas off where it passes the block's pressure, and vaporises any block past
    // `ROCK_VAPOUR` (not the impactor's cells): the block gone, its gas left in its cell, the rest of it dust
    let (p0, a, n_dec) = (shock(s), s.size / 2.0, decay(s));
    let mut gas = Vec::new();
    let (mut vaporised, mut dust) = (0, if iron_gone { IMPACTOR_RHO * std::f64::consts::PI / 6.0 * s.size.powi(3) } else { 0.0 });
    solid.retain(|&(b, m, h, r)| {
        if floor_cells.contains(&b) {
            return true;
        }
        let p = p0 * (a / (h * h + r * r).sqrt()).min(1.0).powf(n_dec);
        if let Some((name, share, _)) = BLOCKS.get(m).and_then(|d| d.gas.as_ref()).filter(|g| p >= g.2 as f64 * 1e9) {
            let sp = crate::gas::SPECIES.iter().position(|x| x.name == name).expect("blocks.rs checks a gas's species");
            gas.push((b, sp, *share as f64 * GROUND_RHO));
            dust += (1.0 - *share as f64) * GROUND_RHO;
            return false;
        }
        if p >= ROCK_VAPOUR {
            vaporised += 1;
            dust += GROUND_RHO;
            return false;
        }
        true
    });
    let gassed = gas.len();
    // what lay highest flies furthest: shallow first, then outward
    solid.par_sort_by(|a, b| b.2.total_cmp(&a.2).then(b.3.total_cmp(&a.3)).then(key(a.0).cmp(&key(b.0))));
    // a share of the ground thrown as bodies, picked evenly through the layers
    let every = (solid.len() / throw_max.max(1)).max(1);
    let mut thrown = Vec::new();
    let mut lay: Vec<u16> = Vec::new();
    // sideways along the flight's own heading, a little (an oblique strike throws more downrange)
    let ahead = (dir - up * dir.dot(up)).normalize_or_zero();
    // the fastest leave at half the speed into the ground (`plume`)
    let fastest = s.speed * s.angle.to_radians().sin().max(0.0) / 2.0;
    for (k, &(b, m, _, r)) in solid.iter().enumerate() {
        // (not from the impactor's cells, whose iron a body would start inside: the review)
        if k % every == 0 && thrown.len() < throw_max && !floor_cells.contains(&b) {
            let c = world.block_centre(b);
            let side = (c - p) - up * (c - p).dot(up);
            let out = if side.length() > 0.3 {
                side.normalize()
            } else {
                let a = rng.f() * std::f64::consts::TAU;
                let s0 = up.any_orthonormal_vector();
                s0 * a.cos() + up.cross(s0) * a.sin()
            };
            let out = (out + ahead * 0.3).normalize();
            // from near the middle the fastest (Housen: speed falls with the launch distance), landing 1.2 to 3 radii off
            let range = radius * (1.2 + 1.8 * (1.0 - r / radius) * (0.6 + 0.4 * rng.f()));
            let lift = (40.0 + 20.0 * rng.f()).to_radians();
            let speed = (g * range / (2.0 * lift).sin()).sqrt();
            // and from nearer the middle faster still, as Housen and Holsapple's v = C1 sqrt(g R) (x/R)^(-1/mu) (C1
            // 0.55), from the impactor's radius out, at most `fastest` (ADR 0350: a large strike's past orbit)
            let housen = 0.55 * (g * radius).sqrt() * (r.max(s.size / 2.0) / radius).powf(-1.0 / MU);
            let speed = speed.max(housen.min(fastest));
            let v = (out * lift.cos() + up * lift.sin()) * speed;
            let w = DVec3::new(rng.f() - 0.5, rng.f() - 0.5, rng.f() - 0.5) * 8.0;
            thrown.push(Thrown { block: m, pos: c, v, w });
        } else {
            lay.push(m);
        }
    }
    let bowl = edits.len();
    // the rim and blanket: thickness as (R/r)^3 from the rim out to BLANKET radii, the furthest columns first
    let k2 = reach(radius * BLANKET);
    let mut cols: Vec<((u8, i32, i32), f64)> = Vec::new();
    let mut seen_col = HashSet::new();
    for di in -k2..=k2 {
        for dj in -k2..=k2 {
            let (face, i, j) = column(di, dj);
            if !seen_col.insert((face, i, j)) {
                continue;
            }
            let (_, r) = place(world.block_centre(Block { body: hit.body, face, pos: IVec3::new(i, j, hit.pos.z) }));
            if (radius..radius * BLANKET).contains(&r) {
                cols.push(((face, i, j), r));
            }
        }
    }
    cols.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    // (a crater of 0.6 m or more always has columns round it; none would lose what was dug)
    debug_assert!(!cols.is_empty());
    let weight: Vec<f64> = cols.iter().map(|c| (radius / c.1).powi(3)).collect();
    let (on_ground, buried) = (share(&weight, lay.len()), share(&weight, standing.len()));
    // where each column's share starts in what lay and what stood, so the columns are built on every core
    let starts = |n: &[usize]| n.iter().scan(0, |a, &x| { let s = *a; *a += x; Some(s) }).collect::<Vec<usize>>();
    let (from_lay, from_under) = (starts(&on_ground), starts(&buried));
    warm(&mut cols.iter().map(|c| c.0));
    let per: Vec<(Vec<(Block, u16)>, usize)> = cols.par_iter().enumerate().map(|(c, &((face, i, j), _))| {
        let mut edits = Vec::new();
        // what stood here is flattened and lies under the blanket, with the bowl's trees allotted here, then the
        // ground thrown out over it
        let top = ground(face, i, j);
        let at = |z: i32| Block { body: hit.body, face, pos: IVec3::new(i, j, z) };
        // (walked up as the bowl's: until `GAP` open cells in a row)
        let (mut flat, mut last, mut z) = (Vec::new(), 0, top + 1);
        while z - top - last as i32 <= GAP && z <= top + 1 + clear.ceil() as i32 {
            let m = world.block(at(z));
            if BLOCKS.solid(m) {
                flat.push(m);
                last = (z - top) as usize;
            }
            z += 1;
        }
        let pile: Vec<u16> = flat.iter().copied().chain(standing[from_under[c]..][..buried[c]].iter().copied()).chain(lay[from_lay[c]..][..on_ground[c]].iter().copied()).collect();
        let height = pile.len().max(last);
        for n in 0..height {
            let b = at(top + 1 + n as i32);
            let now = pile.get(n).copied().unwrap_or(AIR);
            // (a plant's cell under a block is overwritten; one over the pile stays)
            if now != world.block(b) && (now != AIR || BLOCKS.solid(world.block(b))) {
                edits.push((b, now));
            }
        }
        (edits, pile.len() - flat.len())
    }).collect();
    let mut laid = 0;
    for (e, n) in per {
        edits.extend(e);
        laid += n;
    }
    Crater { radius, depth, edits, thrown, dug, laid, impactor, gassed, gas, vaporised, dust, bowl }
}

/// Boils the water in the bowl of crater `c` struck at `hit` (on `world`, its edits applied) with its share of
/// `joules` (the water's cells over them and the solid blocks dug), nearest the strike first: each kg warmed from its pour heat to its boil and boiled (`data/fluids.toml`'s water
/// row), booked in the water's `vapour`. The steam's cells and kg, and the joules taken.
pub fn boil(world: &mut World, hit: Block, c: &Crater, joules: f64) -> (Vec<(Block, f64)>, f64) {
    let rows = crate::fluids::FLUIDS.now();
    let wr = rows.get(crate::fluids::WATER);
    let h = wr.heat.as_ref().expect("data/fluids.toml's water has its heat");
    let tb = wr.boil.as_ref().map_or(100.0, |b| b.at as f64);
    let kg_unit = wr.density as f64 / crate::liquid::U as f64;
    let j_unit = kg_unit * (h.capacity as f64 * (tb - h.pour as f64).max(0.0) + h.vaporise as f64);
    let body = &world.bodies[hit.body as usize];
    let (n, p) = (body.n, world.block_centre(hit));
    let up = (p - body.centre).normalize();
    // the bowl's cells, from its floor to as high as `dig` clears, within its radius of the axis
    let k = (c.radius / 0.6).ceil() as i32 + 2;
    let mut cells = Vec::new();
    let g0 = world.ground();
    for di in -k..=k {
        for dj in -k..=k {
            let (f, i, j) = fold(hit.face as usize, hit.pos.x + di, hit.pos.y + dj, n);
            // (a column with no stored water and no sea, river or lake of its own has none to boil: not walked)
            let col = crate::liquid::Col::new(hit.body, f as u8, i, j);
            // (nor a stored one that is dry, as most of a dug bowl's are: each layer of them walked was 7 s of a 376 m crater's
            // tick, 2026-12-07)
            // (its water's layers, units)
            let (lo, hi) = match world.water.column(col) {
                Some(n) => n.filter(|n| n.water > 0 && n.kind == crate::fluids::WATER).fold((i64::MAX, i64::MIN), |(lo, hi), n| (lo.min(n.floor as i64 * crate::liquid::U), hi.max(n.surface()))),
                None => crate::liquid::Ground::generated(&g0, col),
            };
            if hi <= lo {
                continue;
            }
            let (lo, hi) = (lo.div_euclid(crate::liquid::U) as i32 - hit.pos.z, hi.div_euclid(crate::liquid::U) as i32 + 1 - hit.pos.z);
            for dl in (-(c.depth.ceil() as i32 + 3)).max(lo)..=(c.radius.max(12.0).ceil() as i32 + 2).min(hi) {
                let b = Block { body: hit.body, face: f as u8, pos: IVec3::new(i, j, hit.pos.z + dl) };
                let q = world.block_centre(b) - p;
                let (h, r) = (q.dot(up), (q - up * q.dot(up)).length());
                // over the bowl's floor (a cell under it, as `dig`'s): water in a cave below is not reached (the review)
                if b.pos.z >= 0 && r < c.radius && h > -c.depth * (1.0 - (r / c.radius).powi(2)) - 1.0 {
                    cells.push((q.length(), b));
                }
            }
        }
    }
    cells.sort_by(|a, b| a.0.total_cmp(&b.0).then(key(a.1).cmp(&key(b.1))));
    let World { bodies, edits, water, sky, time, .. } = world;
    let g = crate::world::Solid::at(bodies, edits, sky, *time);
    cells.retain(|&(_, b)| water.kind_in(&g, World::col(b), b.pos.z) == Some(crate::fluids::WATER));
    // the water takes the heat by its share of what the bowl held, the rock dug the rest (a strike on a shore does
    // not spend all of it on the sea)
    let share = cells.len() as f64 / (cells.len() + c.dug).max(1) as f64;
    let (mut steam, mut left) = (Vec::new(), (joules * share / j_unit).floor() as i64);
    for (_, b) in cells {
        if left <= 0 {
            break;
        }
        let col = World::col(b);
        let took = water.scoop(&g, col, b.pos.z, left);
        if took > 0 {
            left -= took;
            *water.vapour.entry(crate::fluids::WATER).or_default() += took;
            steam.push((b, took as f64 * kg_unit));
        }
    }
    let used = steam.iter().map(|s| s.1).sum::<f64>() / kg_unit * j_unit;
    (steam, used)
}

/// A meteoroid (ADR 0343): a rock in flight, `size` m of iron-nickel at `p` (the shared coordinates `World::gravity`
/// and `block_centre` use) moving at `v` m/s. It falls by every body's gravity and strikes the first solid cell its
/// path meets, whatever made it (the ground, a build); nothing about its path is scripted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meteoroid {
    pub p: DVec3,
    pub v: DVec3,
    pub size: f64,
}

/// A tumbling rock's drag coefficient in a liquid (a cube's, about 1).
const FORM_DRAG: f64 = 1.0;
/// Higher than this over every body's sea a path is not swept for cells (no land stands that high), m.
const CLEAR_M: f64 = 3000.0;

impl Meteoroid {
    /// Its flight for `dt` s by gravity alone: a leapfrog step (half a kick, the drift, half a kick), which run
    /// with -dt retraces it, so `aimed`'s path flown backward is the one flown forward.
    pub fn fly(&mut self, world: &World, dt: f64) {
        self.v += world.gravity(self.p) * (dt * 0.5);
        self.p += self.v * dt;
        self.v += world.gravity(self.p) * (dt * 0.5);
    }

    /// One tick's flight, its path swept for the first solid cell: that cell and the open one it came from.
    pub fn step(&mut self, world: &World, dt: f64) -> Option<(Block, Block)> {
        let from = self.p;
        self.fly(world, dt);
        let d = self.p - from;
        let len = d.length();
        if len == 0.0 || world.altitude(from).min(world.altitude(self.p)) > CLEAR_M {
            return None;
        }
        let hit = crate::edit::aim(world, from, d / len, len);
        let at = hit.map_or(self.p, |h| world.block_centre(h.1));
        self.drag(world, at, d / len, at.distance(from).min(len));
        hit
    }

    /// The liquid it came through to `at`, at most `len` m of it along `dir`, slows it as it does a sphere (form drag,
    /// a factor e every 4 rho D / (3 C rho_liquid) m: some 8 m for a thrown block, 600 m for a 60 m meteorite).
    /// shortcut: the liquid's depth at `at` taken over its whole path; the air slows nothing.
    fn drag(&mut self, world: &World, at: DVec3, dir: DVec3, len: f64) {
        let Some((top, kind)) = world.fluid_surface(at) else { return };
        let up = crate::phys::up(world, at);
        let depth = top - at.distance(world.bodies[world.nearest(at)].centre);
        let wet = (depth / (-dir.dot(up)).max(0.05)).clamp(0.0, len);
        let per_m = 0.75 * FORM_DRAG * crate::fluids::FLUIDS.now().get(kind).density as f64 / (IMPACTOR_RHO * self.size.max(0.01));
        self.v *= (-per_m * wet).exp();
    }

    /// The path that meets the point `at` at velocity `v` after `secs` s of flight: flown backward from there,
    /// stopping early where further back it would have been rising (a slow rock was dropped from there, at rest:
    /// one at 5 m/s from some 0.6 m) or in the ground.
    pub fn aimed(world: &World, at: DVec3, v: DVec3, size: f64, secs: f64, dt: f64) -> Meteoroid {
        let mut m = Meteoroid { p: at, v, size };
        let aim = world.block_at(at);
        for _ in 0..(secs / dt).round() as usize {
            let mut back = m;
            back.fly(world, -dt);
            // (the cell aimed at itself is not in the way: a slow rock's first steps back are still in it)
            let cell = world.block_at(back.p);
            let rising = back.v.dot(crate::phys::up(world, back.p)) > 0.0;
            if rising || world.altitude(back.p) < CLEAR_M && cell != aim && BLOCKS.solid(world.block(cell)) {
                break;
            }
            m = back;
        }
        m
    }

    /// Where it strikes flying on from here as `step` flies it: after how many ticks, the cell, and its velocity
    /// then; None if it meets nothing within `ticks`.
    pub fn predict(&self, world: &World, dt: f64, ticks: usize) -> Option<(usize, Block, DVec3)> {
        let mut m = *self;
        (1..=ticks).find_map(|k| m.step(world, dt).map(|(b, _)| (k, b, m.v)))
    }

    /// The strike it makes meeting `hit` at its velocity: its size and speed, and how steeply it comes in, degrees
    /// over the ground's level there; with the direction it flies.
    pub fn strike(&self, world: &World, hit: Block) -> (Strike, DVec3) {
        let dir = self.v.normalize_or_zero();
        let up = crate::phys::up(world, world.block_centre(hit));
        let angle = (-dir.dot(up)).clamp(0.0, 1.0).asin().to_degrees().max(1.0);
        (Strike { size: self.size, speed: self.v.length(), angle }, dir)
    }
}

/// Its path for `ticks` ticks of `dt` from `p` at `v`, `size` m, by gravity and a liquid's drag (as `Meteoroid::step`,
/// unswept), one point a tick from the start: what a client draws it along.
pub fn flight(world: &World, p: DVec3, v: DVec3, size: f64, dt: f64, ticks: usize) -> Vec<DVec3> {
    let mut m = Meteoroid { p, v, size };
    std::iter::once(p).chain((0..ticks).map(|_| {
        let from = m.p;
        m.fly(world, dt);
        let (d, len) = ((m.p - from).normalize_or_zero(), m.p.distance(from));
        if world.altitude(m.p) < CLEAR_M {
            m.drag(world, m.p, d, len);
        }
        m.p
    })).collect()
}

#[cfg(test)]
mod flight_tests {
    use super::*;

    const DT: f64 = 1.0 / 20.0;

    /// A cell on the ground and the way down there.
    fn ground(w: &World) -> (Block, DVec3) {
        let d = DVec3::new(0.3, 0.5, 0.8).normalize();
        let top = w.air_over_ground(0, d);
        let hit = Block { pos: top.pos - IVec3::Z, ..top };
        (hit, -crate::phys::up(w, w.block_centre(hit)))
    }

    /// ADR 0343: a rock aimed at a cell comes in on a path gravity bends, starts where it would have been `secs`
    /// before, and flown forward strikes that cell (or the one in front) at the speed it was aimed with.
    #[test]
    fn an_aimed_meteoroid_falls_by_gravity_onto_its_cell() {
        let w = World::new(512, 32, 5);
        let (hit, down) = ground(&w);
        let side = down.any_orthonormal_vector();
        let v = (down * 0.5 + side * 0.866).normalize() * 300.0;
        let at = w.block_centre(hit);
        let m = Meteoroid::aimed(&w, at, v, 1.9, 2.0, DT);
        // bent by gravity: not where a straight line back would put it
        let straight = at - v * 2.0;
        assert!(m.p.distance(straight) > 10.0, "{:.1} m off the straight line", m.p.distance(straight));
        assert!(w.altitude(m.p) > 200.0, "it starts high: {:.0} m", w.altitude(m.p));
        let (ticks, b, vs) = m.predict(&w, DT, 80).expect("it strikes");
        assert!((ticks as i64 - 40).abs() <= 1, "{ticks} ticks");
        assert!(w.block_centre(b).distance(at) < 3.0, "struck {b:?}, aimed {hit:?}");
        assert!((vs - v).length() < 1.0, "{vs} against {v}");
        let (s, dir) = Meteoroid { v: vs, ..m }.strike(&w, b);
        assert!((s.angle - 30.0).abs() < 2.0 && (s.speed - 300.0).abs() < 1.0 && dir.dot(v.normalize()) > 0.999, "{s:?}");
    }

    /// Water slows a rock by its size (ADR 0396): a thrown block loses more than half its speed in 9 m of sea, and on a
    /// slant, its way through it longer, digs no crater, where it dug one as if the sea were air (a strike's
    /// ejecta, 2026-12-08: their waves ran for a minute); a big meteorite hardly notices.
    #[test]
    fn the_sea_stops_a_thrown_block_and_not_a_big_meteorite() {
        let w = World::new(512, 32, 5);
        let b = &w.bodies[0];
        let sea = b.layer_r(b.sea.expect("a sea"));
        let d = (0..20_000).map(|k| DVec3::new((k as f64 * 0.7).sin(), (k as f64 * 0.013).cos(), (k as f64 * 0.31).cos()).normalize()).min_by(|a, c| b.height(*a).total_cmp(&b.height(*c))).unwrap();
        assert!(sea - b.height(d) > 8.0, "the sea is {:.0} m deep", sea - b.height(d));
        let met = |size: f64, v: DVec3| {
            let mut m = Meteoroid { p: b.centre + d * (sea + 5.0), v, size };
            let (hit, _) = (0..2000).find_map(|_| m.step(&w, DT)).expect("it meets the floor");
            (m.v.length(), contact(&m.strike(&w, hit).0, 9.81, ground_strength(&w, hit)))
        };
        let (v, _) = met(block_size(), -d * 120.0);
        assert!((20.0..60.0).contains(&v), "a block straight down at {v:.0} m/s");
        let (v, c) = met(block_size(), (d.any_orthonormal_vector() - d * 0.25).normalize() * 120.0);
        assert!(v < 20.0 && !matches!(c, Contact::Crater(_)), "a block on a slant at {v:.0} m/s: {c:?}");
        // and the path a client draws is slowed as the rock is, not flown on into the floor
        let m = Meteoroid { p: b.centre + d * (sea + 5.0), v: -d * 120.0, size: block_size() };
        let (ticks, _, _) = m.predict(&w, DT, 2000).expect("it meets the floor");
        let end = *flight(&w, m.p, m.v, m.size, DT, ticks).last().unwrap();
        assert!((end - b.centre).length() > b.height(d) - 4.0, "drawn {:.0} m under the floor", b.height(d) - (end - b.centre).length());
        let (v, c) = met(60.0, -d * 300.0);
        assert!(v > 290.0 && matches!(c, Contact::Crater(_)), "a 60 m rock at {v:.0} m/s: {c:?}");
    }

    /// ADR 0343: it strikes whatever is first in its way: a pillar built in its path, not the ground behind it.
    #[test]
    fn a_meteoroid_strikes_a_build_in_its_path() {
        let mut w = World::new(512, 32, 5);
        let (hit, down) = ground(&w);
        let v = down * 300.0;
        let m = Meteoroid::aimed(&w, w.block_centre(hit), v, 1.0, 5.0, DT);
        let top = Block { pos: hit.pos + IVec3::Z * 6, ..hit };
        for z in 1..=6 {
            w.set_block(Block { pos: hit.pos + IVec3::Z * z, ..hit }, BLOCKS.id("stone"));
        }
        let (_, b, _) = m.predict(&w, DT, 200).expect("it strikes");
        assert_eq!(b, top);
    }

    /// ADR 0345 (filmed: foretold 11 m, dug 5 m): a strike on a build or a crown over the ground is sized by the ground
    /// under it, the same in the foresight (`contact` with `ground_strength`) and in the dig.
    #[test]
    fn a_strike_on_a_build_is_sized_by_the_ground_under_it() {
        let mut w = World::new(512, 32, 5);
        let (hit, down) = ground(&w);
        for z in 1..=3 {
            w.set_block(Block { pos: hit.pos + IVec3::Z * z, ..hit }, BLOCKS.id("planks"));
        }
        let top = Block { pos: hit.pos + IVec3::Z * 3, ..hit };
        let s = Strike { size: 1.0, speed: 600.0, angle: 80.0 };
        let g = w.gravity(w.block_centre(hit)).length().max(0.1);
        let d = crater_m(&s, g, ground_strength(&w, top));
        assert!((dig(&w, top, &s, down, 1).radius * 2.0 - d).abs() < 1e-6 && d != crater_m(&s, g, strength(w.block(top))), "{d:.2} m");
    }

    /// ADR 0343: a rock flying up and away meets nothing.
    #[test]
    fn a_meteoroid_flying_away_strikes_nothing() {
        let w = World::new(512, 32, 5);
        let (hit, down) = ground(&w);
        let m = Meteoroid { p: w.block_centre(hit) - down * 50.0, v: -down * 5000.0, size: 1.0 };
        assert_eq!(m.predict(&w, DT, 200), None);
        assert_eq!(flight(&w, m.p, m.v, m.size, DT, 3).len(), 4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A strike past the blocks' crater pours no more live lava than `LIVE_MELT` (bugs/2026-12-03_14-40-19: a 1 km
    /// meteorite's 133 million m3 spread over its 3.7 km bowl held the tick at half a second); a small one's pool is
    /// all of its melt.
    #[test]
    fn a_huge_scars_live_melt_is_capped() {
        let w = World::new(512, 32, 5);
        let scar = scar(w.bodies[0].spawn, 300.0);
        let poured = |m3: f64| scar_pool(&w, 0, &scar, m3).iter().map(|p| p.1).sum::<i64>();
        assert_eq!(poured(1.3e8), LIVE_MELT as i64);
        assert_eq!(poured(5_000.0), 5_000);
        // the rounding is spread, not piled on the pool's edge
        let last = scar_pool(&w, 0, &scar, 5_000.0).last().unwrap().1;
        assert!(last <= 2, "{last} m3 on the outermost column");
    }

    /// Leinhardt and Stewart (2012) as the research report reads them: equal masses need no ratio factor, a hundredth
    /// some 16 times the energy; a strike of the binding energy 3GM^2/5R leaves some 74% (its Q_R is 1 / 1.9 of
    /// Q_RD*), 1.9 times it half, and the super-catastrophic law takes over at 1.8 Q_RD* (3.4 binding energies)
    /// without a step.
    #[test]
    fn leinhardt_and_stewart_numbers() {
        let g = 1.0;
        // equal masses: Q_R = mu v^2 / 2 / M_tot = v^2 / 8; Q_RD* = 1.9 * 0.6 * 2 / 2^(1/3)
        let d = disruption(1.0, 1.0, 1.0, 2.0, g);
        assert!((d.q_r - 0.5).abs() < 1e-12, "{d:?}");
        assert!((d.q_rd - C_STAR * 0.6 * 2.0 / 2f64.cbrt()).abs() < 1e-12, "{d:?}");
        let factor = |gamma: f64| disruption(1.0, 1.0, gamma, 1.0, g).q_rd / (C_STAR * 0.6 * (1.0 + gamma) / (1.0 + gamma).cbrt());
        assert!((factor(1.0) - 1.0).abs() < 1e-12);
        assert!((factor(0.01) - 15.8).abs() < 0.1, "{}", factor(0.01));
        // at k binding energies per kg (the ratio factor in): its remnant
        let q = |gamma: f64, k: f64| {
            let d0 = disruption(1.0, 1.0, gamma, 1.0, g);
            let v = (k * d0.q_rd / C_STAR / d0.q_r).sqrt();
            disruption(1.0, 1.0, gamma, v, g)
        };
        assert!((q(1e-6, 1.0).lr - 0.737).abs() < 0.002, "{:?}", q(1e-6, 1.0));
        assert!((q(1e-6, 1.9).lr - 0.5).abs() < 1e-6);
        let (a, b) = (q(1e-6, 1.8 * 1.9 - 1e-6).lr, q(1e-6, 1.8 * 1.9 + 1e-6).lr);
        assert!((a - b).abs() < 1e-3 && (a - 0.1).abs() < 1e-3, "{a} {b}");
        assert!(!q(1e-6, 1.9 * 0.999).breaks() && q(1e-6, 1.9 * 1.001).breaks());
    }

    /// The destroyer row breaks the home with a margin on any planet size: Q_R about 1.3 Q_RD*, a third left.
    #[test]
    fn the_destroyer_breaks_the_home() {
        for n in [768, 1536] {
            let w = crate::world::World::new(n, 512.min(n), 7);
            let b = &w.bodies[0];
            let s = destroyer(b.radius);
            let d = disruption(w.mass(0), b.radius, impactor_kg(&s), s.speed, w.big_g());
            eprintln!("R {:.0} m: {:.0} m at {:.0} m/s, Q_R {:.3e} Q_RD* {:.3e} ({:.2}), remnant {:.3}", b.radius, s.size, s.speed, d.q_r, d.q_rd, d.q_r / d.q_rd, d.lr);
            assert!(d.breaks() && (1.2..1.5).contains(&(d.q_r / d.q_rd)), "{d:?}");
        }
        // on the 4 km planet at 20 km/s
        assert!((destroyer(4245.0).speed - 20_000.0).abs() < 50.0, "{:?}", destroyer(4245.0));
    }

    /// ADR 0346: a plume's reach follows its speed on its body. A slow rock's dust stays near; a fast one's reaches
    /// further; the destroyer's leaves past escape speed and darkens the whole sky. Every split keeps all the mass.
    #[test]
    fn a_plume_reaches_as_far_as_its_speed_throws_it() {
        let (g, r) = (19.6, 3900.0);
        let far = |p: &[(f64, f64); PLUME_BINS]| p.iter().map(|b| b.0 * b.1.min(1e9)).sum::<f64>();
        let slow = plume(&Strike { size: 1.9, speed: 100.0, angle: 90.0 }, g, r, 3.0);
        let fast = plume(&Strike { size: 1.9, speed: 1000.0, angle: 90.0 }, g, r, 6.0);
        let destroyer = plume(&Strike { size: 10_000.0, speed: 20_000.0, angle: 45.0 }, g, r, 250.0);
        for p in [&slow, &fast, &destroyer] {
            assert!((p.iter().map(|b| b.0).sum::<f64>() - 1.0).abs() < 1e-9, "{p:?}");
            assert!(p.windows(2).all(|w| w[0].1 <= w[1].1), "slower falls nearer: {p:?}");
        }
        assert!(slow.iter().all(|b| b.1 < 300.0), "a 50 m/s plume stays within a few hundred m: {slow:?}");
        assert!(far(&fast) > far(&slow) && fast[PLUME_BINS - 1].1 > 1000.0, "{fast:?} {slow:?}");
        let sky: f64 = destroyer.iter().filter(|b| b.1.is_infinite()).map(|b| b.0).sum();
        assert!(sky > 0.01, "{destroyer:?}");
        // a 45 degree throw at orbital speed lands a quarter of the way round; a slow one as on flat ground, v²/g
        assert!((thrown((g * r).sqrt(), g, r) - r * std::f64::consts::FRAC_PI_2).abs() < 1e-6);
        assert!((thrown(10.0, g, r) / (100.0 / g) - 1.0).abs() < 1e-3);
    }

    /// ADR 0345: one law for every strike. The playtest's into stone is held by the stone's strength (Collins's gravity
    /// law alone gave it 30 m); into dirt it is wider; the destroyer's is held by gravity, its ground's strength all
    /// but beside the point; and the contact's outcome follows: a slow rock rests, a faster one crushes a pit, a fast
    /// one craters.
    #[test]
    fn one_law_sizes_every_crater_from_a_dent_to_a_scar() {
        let g = 19.6;
        let d = diameter(&DEFAULT, g);
        assert!((8.0..16.0).contains(&d), "{d:.1} m");
        let dirt = crater_m(&DEFAULT, g, strength(BLOCKS.id("dirt")));
        assert!(dirt > d * 1.4, "dirt {dirt:.1} m, stone {d:.1} m");
        let big = Strike { size: 10.0, speed: 20_000.0, angle: 60.0 };
        let (hard, soft) = (crater_full(&big, g, ROCK_Y), crater_full(&big, g, ROCK_Y / 10.0));
        assert!(hard > 300.0 && soft < 500.0 && soft / hard < 1.25, "{hard:.0} m, {soft:.0} m");
        let rock = |v: f64| contact(&Strike { size: 1.0, speed: v, angle: 90.0 }, g, ROCK_Y);
        assert_eq!(rock(5.0), Contact::Rest);
        assert!(matches!(rock(30.0), Contact::Pit(_)), "{:?}", rock(30.0));
        assert!(matches!(rock(1000.0), Contact::Crater(_)), "{:?}", rock(1000.0));
    }

    #[test]
    fn a_crater_grows_with_speed_size_and_steepness_and_shrinks_with_gravity() {
        let d = diameter(&DEFAULT, 9.81 * 2.0);
        assert!(d > 0.0);
        // faster, bigger and steeper dig wider; stronger gravity narrower
        let wider = |s: Strike| diameter(&s, 19.6) > d;
        assert!(wider(Strike { speed: 2000.0, ..DEFAULT }) && wider(Strike { size: 2.0, ..DEFAULT }) && wider(Strike { angle: 90.0, ..DEFAULT }));
        assert!(diameter(&DEFAULT, 40.0) < d);
        assert_eq!(diameter(&Strike { size: 500.0, ..DEFAULT }, 19.6), MAX_DIAMETER);
    }

    /// Solid blocks over a patch of columns and layers around `hit`.
    fn solids(w: &World, hit: Block, k: i32, layers: std::ops::RangeInclusive<i32>) -> usize {
        let n = w.bodies[hit.body as usize].n;
        let mut seen = HashSet::new();
        let mut c = 0;
        for di in -k..=k {
            for dj in -k..=k {
                let (f, i, j) = fold(hit.face as usize, hit.pos.x + di, hit.pos.y + dj, n);
                for z in layers.clone() {
                    let b = Block { body: hit.body, face: f as u8, pos: IVec3::new(i, j, hit.pos.z + z) };
                    if seen.insert(b) && BLOCKS.solid(w.block(b)) {
                        c += 1;
                    }
                }
            }
        }
        c
    }

    /// ADR 0351 (the review): a scar's rock driven off as gas and dust is at most its bowl's half sphere, however
    /// large the strike (a 100 km rock's shells ran to hundreds of km, more than the planet).
    #[test]
    fn a_scars_gas_and_dust_come_from_its_bowl_only() {
        let w = World::new(512, 32, 5);
        let d = DVec3::new(0.3, 0.5, 0.8).normalize();
        let top = w.air_over_ground(0, d);
        let hit = Block { pos: top.pos - IVec3::Z, ..top };
        let s = Strike { size: 100_000.0, speed: 20_000.0, angle: 60.0 };
        let radius = 300.0;
        let h = scar_heat(&w, hit, &s, radius, radius * 0.4, 7);
        let iron = IMPACTOR_RHO * std::f64::consts::PI / 6.0 * s.size.powi(3);
        let rock = h.dust - iron + h.gas.iter().map(|g| g.1).sum::<f64>();
        let most = 2.0 / 3.0 * std::f64::consts::PI * radius.powi(3) * GROUND_RHO;
        assert!(rock.is_finite() && rock <= most * 1.0001, "{rock:.3e} kg of rock against a bowl of {most:.3e}");
    }

    /// ADR 0351: a scar reshapes the land itself, also where its heights were made before: its middle lowered by
    /// its depth, its rim raised, the land three radii out as it was.
    #[test]
    fn a_scar_lowers_its_bowl_raises_its_rim_and_leaves_the_land_beyond() {
        let mut w = World::new(512, 32, 5);
        let d = DVec3::new(0.3, 0.5, 0.8).normalize();
        let r = w.bodies[0].radius;
        let at = |w: &World, x: f64| {
            let side = d.any_orthonormal_vector();
            let q = (d * (x / r).cos() + side * (x / r).sin()).normalize();
            w.bodies[0].layer_r(w.air_over_ground(0, q).pos.z as f64)
        };
        let (s0, s1, s4) = (at(&w, 0.0), at(&w, 60.0), at(&w, 200.0));
        let scar = crate::world::Scar { dir: d, radius: 60.0, depth: 24.0, rim: 4.0 };
        w.add_scar(0, scar);
        let (t0, t1, t4) = (at(&w, 0.0), at(&w, 60.0), at(&w, 200.0));
        assert!((s0 - t0 - 24.0).abs() < 2.0, "the middle {s0:.1} -> {t0:.1}");
        assert!((t1 - s1 - 4.0).abs() < 2.0, "the rim {s1:.1} -> {t1:.1}");
        assert!((t4 - s4).abs() < 1.0, "beyond {s4:.1} -> {t4:.1}");
        assert_eq!(scar.offset(0.0), -24.0);
        assert!((scar.offset(60.0) - 4.0).abs() < 1e-9 && (scar.offset(60.0 - 1e-9) - 4.0).abs() < 1e-6, "no step at the rim");
        assert!(scar.offset(180.0).abs() < 1e-9);
    }

    #[test]
    fn a_crater_is_a_bowl_and_counts_its_matter() {
        let mut w = World::new(512, 32, 5);
        let d = DVec3::new(0.3, 0.5, 0.8).normalize();
        let top = w.air_over_ground(0, d);
        let hit = Block { pos: top.pos - IVec3::Z, ..top };
        let s = Strike { size: 1.5, speed: 3000.0, ..DEFAULT };
        let dir = -d;
        let c = dig(&w, hit, &s, dir, 7);
        assert!(c.radius > 4.0 && c.radius < 20.0, "{}", c.radius);
        assert_eq!(c, dig(&w, hit, &s, dir, 7), "the same from the same seed");
        assert!(c.thrown.len() <= THROWN && !c.thrown.is_empty());
        assert_eq!(c.dug, c.laid + c.thrown.len() + c.gassed + c.vaporised, "every block dug is thrown, laid, gassed or vaporised");
        assert_eq!((c.vaporised, c.dust), (0, 0.0), "a slow strike vaporises nothing");
        let k = (c.radius * BLANKET / 0.6) as i32 + 4;
        let layers = -(c.depth as i32 + 6)..=40;
        let before = solids(&w, hit, k, layers.clone());
        for &(b, m) in &c.edits {
            w.set_block(b, m);
        }
        let after = solids(&w, hit, k, layers);
        assert_eq!(after + c.thrown.len(), before + c.impactor, "nothing vanishes: what is thrown lands later");
        // the middle is open down to the floor, which holds the impactor
        let up = (w.block_centre(hit) - w.bodies[0].centre).normalize();
        let deep = w.block_at(w.block_centre(hit) - up * (c.depth * 0.5));
        assert_eq!(w.block(deep), AIR, "the bowl's middle is open half its depth down");
        assert!(c.edits.iter().any(|e| e.1 == BLOCKS.id(IMPACTOR)));
        // the rim stands over the ground it was laid on: just outside the crater more than far out
        let near = c.edits.iter().filter(|e| e.1 != AIR && e.1 != BLOCKS.id(IMPACTOR)).count();
        assert!(near >= c.laid, "the rim holds what was dug, over what stood there");
        // thrown blocks leave upward and outward
        for t in &c.thrown {
            assert!(t.v.dot(up) > 0.0 && (t.pos - w.block_centre(hit)).dot(t.v - up * t.v.dot(up)) >= -1.0);
        }
        // (ADR 0350) those from near the middle fastest, on this 326 m planet some past orbital speed, none past half
        // the speed into the ground
        let g = w.gravity(w.block_centre(hit)).length();
        let orbital = (g * w.bodies[0].radius).sqrt();
        let top = c.thrown.iter().map(|t| t.v.length()).fold(0.0, f64::max);
        let fast = c.thrown.iter().filter(|t| t.v.length() > orbital).count();
        assert!(fast > 0 && top <= s.speed * s.angle.to_radians().sin() / 2.0 + 1e-9, "{fast} past {orbital:.0} m/s, the fastest {top:.0}");
    }
}

impl PartialEq for Crater {
    fn eq(&self, o: &Self) -> bool {
        (self.radius, self.depth, &self.edits, &self.thrown, self.dug, self.laid, self.impactor, &self.gas) == (o.radius, o.depth, &o.edits, &o.thrown, o.dug, o.laid, o.impactor, &o.gas)
    }
}

#[cfg(test)]
mod review {
    use super::*;

    fn place(w: &World) -> (Block, DVec3) {
        let d = DVec3::new(0.3, 0.5, 0.8).normalize();
        let top = w.air_over_ground(0, d);
        (Block { pos: top.pos - IVec3::Z, ..top }, -d)
    }

    /// ADR 0332: the playtest's slow strike shocks the ground to a few GPa, far under what drives CO2 off a carbonate;
    /// a 20 km/s one passes it near the strike: there limestone is gone to CO2, every block still counted.
    #[test]
    fn a_fast_strike_drives_co2_off_limestone_a_slow_one_does_not() {
        assert!((1e9..1e10).contains(&shock(&DEFAULT)), "{:.2e} Pa", shock(&DEFAULT));
        let fast = Strike { size: 2.0, speed: 20_000.0, angle: 90.0 };
        assert!(shock(&fast) > 3e11, "{:.2e} Pa", shock(&fast));
        let mut w = World::new(512, 32, 5);
        let (hit, dir) = place(&w);
        let lime = BLOCKS.id("limestone");
        let n = w.bodies[0].n;
        for di in -8..=8 {
            for dj in -8..=8 {
                let (f, i, j) = fold(hit.face as usize, hit.pos.x + di, hit.pos.y + dj, n);
                for dl in -8..=0 {
                    let b = Block { face: f as u8, pos: IVec3::new(i, j, hit.pos.z + dl), ..hit };
                    if BLOCKS.solid(w.block(b)) {
                        w.set_block(b, lime);
                    }
                }
            }
        }
        let slow = dig(&w, hit, &DEFAULT, dir, 3);
        assert_eq!((slow.gassed, slow.gas.len()), (0, 0));
        let c = dig(&w, hit, &fast, dir, 3);
        assert!(c.gassed > 10, "{} blocks gassed", c.gassed);
        assert_eq!(c.dug, c.laid + c.thrown.len() + c.gassed + c.vaporised);
        let kg: f64 = c.gas.iter().map(|g| g.2).sum();
        // the lime left of each gassed block, and the vaporised impactor, are dust
        let iron = IMPACTOR_RHO * std::f64::consts::PI / 6.0 * 8.0;
        let want = c.gassed as f64 * 0.56 * GROUND_RHO + c.vaporised as f64 * GROUND_RHO + iron;
        assert!(c.impactor == 0 && (c.dust - want).abs() < 1.0, "{} kg of dust, {want} wanted", c.dust);
        assert!(c.gas.iter().all(|g| g.1 == crate::gas::CO2) && (kg - c.gassed as f64 * 0.44 * GROUND_RHO).abs() < 1.0, "{kg} kg");
        // a gassed cell is left open, never laid on
        let open: HashSet<Block> = c.edits.iter().filter(|e| e.1 == AIR).map(|e| e.0).collect();
        assert!(c.gas.iter().all(|g| open.contains(&g.0)));
    }

    /// ADR 0340: the blast by its energy alone: a kiloton's fireball 66 m, a megaton's some 1 km and its cloud
    /// some 17 km; the planet destroyer on the 8 km planet (13.3 m at 20 km/s) half a megaton, a fireball of some 770 m.
    #[test]
    fn the_blast_is_sized_by_the_energy_alone() {
        let kt = 4.184e12;
        assert!((fireball_m(kt) - 66.0).abs() < 0.01 && (fireball_m(1000.0 * kt) / 1000.0 - 1.05).abs() < 0.01);
        assert!((cloud_m(1000.0 * kt) / 1000.0 - 16.9).abs() < 0.1, "{}", cloud_m(1000.0 * kt));
        // (ADR 0338's dinosaurs' impactor at that size; the destroyer row breaks the planet since 4b)
        let j = energy(&Strike { size: 10_000.0 * 8491.0 / 6.371e6, speed: 20_000.0, angle: 60.0 });
        assert!((tnt_t(j) / 1e3 - 455.0).abs() < 20.0, "{} kt", tnt_t(j) / 1e3);
        assert!((700.0..850.0).contains(&fireball_m(j)), "{}", fireball_m(j));
        assert_eq!(fireball_m(0.0), 0.0);
    }

    /// ADR 0338: past 100 GPa the ground is vaporised, past 200 GPa the impactor: both dust, none of the iron left;
    /// the shock falls by the speed's exponent.
    #[test]
    fn a_fast_strike_vaporises_rock_and_itself_into_dust() {
        assert!((decay(&DEFAULT) - 1.5).abs() < 1e-9 && (decay(&Strike { speed: 20_000.0, ..DEFAULT }) - 1.556).abs() < 0.01);
        let w = World::new(512, 32, 5);
        let (hit, dir) = place(&w);
        let c = dig(&w, hit, &Strike { size: 2.0, speed: 20_000.0, angle: 90.0 }, dir, 3);
        assert!(c.vaporised > 20 && c.impactor == 0, "{} vaporised, {} iron", c.vaporised, c.impactor);
        assert!(!c.edits.iter().any(|e| e.1 == BLOCKS.id(IMPACTOR)), "no iron in the floor");
        assert_eq!(c.dug, c.laid + c.thrown.len() + c.gassed + c.vaporised);
        assert!(c.dust >= c.vaporised as f64 * GROUND_RHO, "{} kg", c.dust);
    }

    /// ADR 0332: the impact's heat boils the bowl's water, as much as it has heat for, booked as vapour.
    #[test]
    fn the_heat_boils_the_bowl_s_water() {
        let mut w = World::new(512, 32, 5);
        let (hit, dir) = place(&w);
        let c = dig(&w, hit, &Strike { size: 0.8, ..DEFAULT }, dir, 7);
        for &(b, m) in &c.edits {
            w.set_block(b, m);
        }
        let poured = 6 * crate::liquid::U;
        let top = Block { pos: hit.pos + IVec3::Z * 2, ..hit };
        {
            let World { bodies, edits, water, sky, time, .. } = &mut w;
            assert!(water.pour(&crate::world::Solid::at(bodies, edits, sky, *time), World::col(top), top.pos.z, poured));
        }
        let before = w.water.counted();
        // heat for two cubic metres: the water's share of it boils some, about 2.6 MJ a kilogram
        let j = 2.0 * 1000.0 * 2.62e6;
        let (steam, used) = boil(&mut w, hit, &c, j);
        let kg: f64 = steam.iter().map(|s| s.1).sum();
        assert!(kg > 1.0 && kg < 1000.0 && used < j / 2.0, "{kg} kg, {used:.3e} J");
        assert!((used / kg - 2.61e6).abs() < 1e4, "{} J/kg", used / kg);
        let boiled = (kg / 1000.0 * crate::liquid::U as f64).round() as i64;
        assert_eq!((before - w.water.counted(), w.water.vapour[&crate::fluids::WATER]), (boiled, boiled), "booked as vapour");
        // with heat to spare all of it goes
        let (rest, _) = boil(&mut w, hit, &c, 1e12);
        let all = kg + rest.iter().map(|s| s.1).sum::<f64>();
        assert!((all - 6000.0).abs() < 1.0, "{all} kg of 6000");
    }

    /// (the review) a large slow impactor's floor cells are many: none of them is thrown from, a body would start
    /// inside its iron
    #[test]
    fn nothing_is_thrown_from_the_impactor_s_cells() {
        let w = World::new(512, 32, 5);
        let (hit, dir) = place(&w);
        let c = dig(&w, hit, &Strike { size: 6.0, speed: 100.0, angle: 10.0 }, dir, 3);
        let iron = BLOCKS.id(IMPACTOR);
        let irons: HashSet<Block> = c.edits.iter().filter(|e| e.1 == iron).map(|e| e.0).collect();
        assert!(irons.len() > 20, "{}", irons.len());
        let from_iron = c.thrown.iter().filter(|t| irons.contains(&w.block_at(t.pos))).count();
        assert_eq!(from_iron, 0, "of {} thrown", c.thrown.len());
    }

    /// (the review) a blanket column dug before (a pit, an earlier crater) gets its pile on what is left of its
    /// ground, not hanging over the hole
    #[test]
    fn the_blanket_lies_on_ground_already_dug() {
        let mut w = World::new(512, 32, 5);
        let (hit, dir) = place(&w);
        let r = dig(&w, hit, &DEFAULT, dir, 3).radius;
        // a pit 4 deep over a ring of columns just outside the rim
        let n = w.bodies[0].n;
        let mut pits = Vec::new();
        for di in -(r as i32 + 4)..=(r as i32 + 4) {
            for dj in -(r as i32 + 4)..=(r as i32 + 4) {
                let (f, i, j) = fold(hit.face as usize, hit.pos.x + di, hit.pos.y + dj, n);
                let col = Block { body: 0, face: f as u8, pos: IVec3::new(i, j, 0) };
                let d = w.block_centre(Block { pos: IVec3::new(i, j, hit.pos.z), ..col }) - w.block_centre(hit);
                if (r * 1.1..r * 1.4).contains(&d.length()) {
                    let top = w.air_over_ground(0, w.bodies[0].dir(f, i as f64 + 0.5, j as f64 + 0.5));
                    for z in 1..=4 {
                        w.set_block(Block { pos: top.pos - IVec3::Z * z, ..top }, AIR);
                    }
                    pits.push(top);
                }
            }
        }
        let c = dig(&w, hit, &DEFAULT, dir, 3);
        for &(b, m) in &c.edits {
            w.set_block(b, m);
        }
        let floating = c.edits.iter().filter(|e| e.1 != AIR && w.block(Block { pos: e.0.pos - IVec3::Z, ..e.0 }) == AIR).count();
        assert!(!pits.is_empty());
        assert_eq!(floating, 0, "blocks laid over air");
    }
}

#[cfg(test)]
mod probe {
    use super::*;
    /// The planet destroyer's dig on the 4 km planet, timed (ADR 0338; perf-debt.md): `cargo test --profile play -p
    /// engine --lib destroyer_dig_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn destroyer_dig_cost() {
        let n = std::env::var("PLANET").ok().and_then(|p| p.parse().ok()).unwrap_or(6144);
        // (BAKED=1: the baked map of seed 1337, as the game plays; its bake kept under crates/engine/saves/bakes)
        let w = if std::env::var("BAKED").is_ok() { World::baked(n, crate::bodies::moon_columns(n), 1337) } else { World::new(n, 32, 1) };
        let d = DVec3::new(0.3, 0.5, 0.8).normalize();
        let top = w.air_over_ground(0, d);
        let hit = Block { pos: top.pos - IVec3::Z, ..top };
        let r = w.bodies[0].radius;
        let s = destroyer(r);
        let g = w.gravity(w.block_centre(hit)).length();
        eprintln!("R {r:.0} m, g {g:.1}, size {:.2} m, crater {:.0} m, layers {}", s.size, diameter(&s, g), w.bodies[0].layers);
        let t = std::time::Instant::now();
        let mut c = dig(&w, hit, &s, -d, 1);
        c.in_order(&w, hit);
        eprintln!("dig and order {:.0} ms: {} edits, dug {}, vaporised {}, dust {:.2e} kg, thrown {}", t.elapsed().as_secs_f64()*1000.0, c.edits.len(), c.dug, c.vaporised, c.dust, c.thrown.len());
        let orbital = (g * r).sqrt();
        let n = |k: f64| c.thrown.iter().filter(|t| t.v.length() > k * orbital).count();
        eprintln!("thrown past orbital speed ({orbital:.0} m/s) {}, past escape {}, over 40 m/s {}", n(1.0), n(2f64.sqrt()), c.thrown.iter().filter(|t| t.v.length() > 40.0).count());
        let mut w = w;
        let t = std::time::Instant::now();
        for &(b, m) in &c.edits { w.set_block(b, m); }
        eprintln!("set_block all {:.0} ms", t.elapsed().as_secs_f64()*1000.0);
    }
}
