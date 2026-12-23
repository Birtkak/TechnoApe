//! Gas near the ground (ADR 0191; the spike `prototypes/near-gas`, its store (i)): sparse 1 m gas cells only where
//! the air is off its rest, the rest of the air the body's own at rest. Each cell holds each species as whole mass
//! units (`MU_PER_KG` a kilogram, so a liquid unit of water is a whole number of them) and its sensible heat in
//! millijoules from 0 K.
//!
//! One rule moves it: on every open face the speed is sped up by the pressure across it and, on an upright face, by
//! gravity on the density against the air at rest (buoyancy), and slowed by a friction; whole units then move from
//! the upwind cell, the face's share by van Leer's limited reconstruction. The pressure is the ideal gas's over the
//! air at rest at the cell's place, stiffened to a slowed sound speed (`C_ART`) so a 20 Hz step is stable. Heavy gas
//! running downhill, a warm plume, and pressure through openings all come from that one line.
//!
//! The air at rest at a place (`Amb`) is the body's mix (`bodies::Gases`) at the world's temperature and pressure
//! there (`liquid::Ground::air`, leaned by the scale height). A cell is made by taking exactly that and dissolves by
//! giving back exactly what it holds; what the store took from the air at rest is counted (`lent`), and what
//! sources added (`made`), so per species `sum of the cells = lent + made` in whole units through every step. What air
//! moving up or down turns of its heat into height, or back (`climb`), is booked as made too.
use crate::same::Same;
use crate::liquid::{Col, Ground, OPEN};
use crate::world::FxMap;

/// The step, s: the server's tick (20 Hz).
pub const DT: f64 = 0.05;
/// Mass units a kilogram: 1/8 mg, so a liquid unit (1000 kg / 4096) is exactly `LIQ_UNIT_MU`.
pub const MU_PER_KG: i64 = 8_000_000;
pub const LIQ_UNIT_MU: i64 = 1_953_125;
const R: f64 = 8.314_462_618;
/// The slowed sound speed, m/s: the explicit step is stable while C_ART DT / 1 m < 1/sqrt(3).
/// shortcut: pressure waves run at 10 m/s, not 340; flows of a few m/s are right to Mach^2 (a few %), a burst from an
/// opened over-pressured room is slow; an implicit pressure solve if blasts must be fast.
pub const C_ART: f64 = 10.0;
/// A face loses this share of its speed a step. shortcut: a stand-in for turbulent drag (the liquid's `FRICTION`),
/// not derived; it decides how fast sloshing dies, not where gas goes.
pub const FRICTION: f64 = 1.0 / 64.0;
/// A cell gives at most this share of itself a step.
const OUT_MAX: f64 = 0.5;
/// Steps a cell a source gave to is kept, at rest or not (a second): a small steady source (a warm stone, a slow
/// leak) gathers in it until it is off the rest, instead of being given back each step.
const HOLD: u16 = 20;
/// A cell is at rest within these of the air at rest: temperature, K; pressure, a share; its faces' speeds, m/s. The
/// speed is what a parcel at `T_REST` keeps moving at on Terra (its buoyancy against `FRICTION`, about 0.03 m/s),
/// twice over, so a stratification inside the tolerance does not keep its cells. The pressure is 0.1 %, under what half a
/// kelvin makes in a shut room; a smaller one that matters moves a face. (At 0.03 % the waves that cells made and given
/// back at a plume's edge send out, each inside the tolerances, kept every cell they passed awake.)
const T_REST: f64 = 0.5;
const P_REST: f64 = 1e-3;
const V_REST: f64 = 0.05;
/// A species is at rest within this share of the rest's too, where that is more than `Species::tol`: what Terra's
/// nitrogen's kilograms are of it. Venus's air is 54 times as dense, and by the kilograms alone a cell of it 0.001 K off
/// its rest counted as off it.
const TOL_SHARE: f64 = 1e-3;
/// The cells the rest's tolerances above are for: a store of k times as many takes for at rest what is k^2 times as
/// far off it. A fire, a room or a leak stays under it and is as fine as ever; over a lava lake, the faint warm air high in the
/// plume is given back to the open air and the store settles at a few thousand cells, not at its cap.
const FINE_CELLS: usize = 2_000;
/// The most cells the store holds: past it no new cell is made, and the cells at its edge trade with the air at rest
/// through their faces (the ledger still closes). 20,000 cells are about 10 ms a step (0.5 us a cell-step), a fifth of
/// the server's tick; the slack over `FINE_CELLS` keeps a lava lake near half of it. shortcut: a cap, not a budget by distance from
/// players or a coarser cell far up a plume.
pub const MAX_CELLS: usize = 20_000;

/// The open air's stirring (`Gas::vent`), a share a second: the surface layer's eddy diffusivity K = kappa u* z (von
/// Karman's 0.4, the friction speed u* some 0.05 of the wind's) at 1 m up, over a 1 m cell's square: `W_MIX` a second
/// per m/s of wind; still air's own convection `STILL_MIX` (a cell's excess halved in about 70 s). At most `VENT_MAX` a
/// step. Tuned on `the_wind_carries_a_fires_remnant_away_but_not_out_of_a_shut_room`: at 0.04 a 3 m/s breeze left
/// about half the plume the overlay shows over a burning fire, at 0.02 nine tenths.
/// shortcut: the surface wind at every height (no log profile) and no advection: the plume does not drift downwind in
/// the store, it fades into the open air where it stands; the overlay and the breath read that.
const W_MIX: f64 = 0.02;
const STILL_MIX: f64 = 0.01;
const VENT_MAX: f64 = 0.5;
/// m/s: still air's own eddies, for a stable cell's Richardson number (`Gas::vent`).
const U_STILL: f64 = 0.3;

pub const NS: usize = 6;
pub const N2: usize = 0;
pub const O2: usize = 1;
pub const AR: usize = 2;
pub const CO2: usize = 3;
pub const H2O: usize = 4;
pub const SMOKE: usize = 5;

/// A gas species: the gas half of a substance row (ADR 0183).
pub struct Species {
    /// As a body's mix names it (`bodies::GASES`).
    pub name: &'static str,
    /// kg/mol; 0 for particles, which weigh but press nothing.
    pub molar: f64,
    /// J/(kg K) at constant pressure. shortcut: one value at every temperature.
    pub cp: f64,
    /// kg/m3 off the air at rest before a cell counts as off its rest.
    pub tol: f64,
}

pub const SPECIES: [Species; NS] = [
    Species { name: "n2", molar: 0.028_014, cp: 1040.0, tol: 1e-3 },
    Species { name: "o2", molar: 0.031_998, cp: 918.0, tol: 1e-3 },
    Species { name: "ar", molar: 0.039_948, cp: 520.0, tol: 1e-3 },
    Species { name: "co2", molar: 0.044_01, cp: 844.0, tol: 1e-4 },
    Species { name: "h2o", molar: 0.018_015, cp: 2010.0, tol: 1e-4 },
    Species { name: "smoke", molar: 0.0, cp: 710.0, tol: 1e-7 },
];

/// The 3D gas overlay's kinds (ADR 0337): a species by its index, or vacuum.
pub const VACUUM: usize = NS;
/// What a species must be over the air at rest in a cell to show on the overlay (`seen`), kg in its 1 m3: N2 and O2
/// about 1 % of Terra's air's, Ar 6 %, CO2 about 1,100 ppm, steam, smoke. Far over the store's own rest tolerances
/// (`Species::tol`), which lit a fire's whole surroundings (the first film).
pub const SEEN: [f32; NS] = [1e-2, 1e-2, 1e-3, 2e-3, 2e-3, 1e-5];
/// A cell holding under this share of its air at rest shows as vacuum.
pub const SEEN_EMPTY: f32 = 0.1;
/// The most cells a player is sent for the overlay, the nearest.
pub const SENT_MAX: usize = 4096;

/// What the 3D gas overlay shows of a cell (ADR 0337) from its excess over the air at rest (`Gas::excess`) and the
/// air at rest's kg there: `VACUUM` when it holds under `SEEN_EMPTY` of that, else the species most over its `SEEN`
/// and by how many times; None when none is (a cell off only in heat, or a species short).
pub fn seen(m: &[f32; NS], rest: f32) -> Option<(usize, f32)> {
    if rest > 0.0 && rest + m.iter().sum::<f32>() < SEEN_EMPTY * rest {
        return Some((VACUUM, 10.0));
    }
    (0..NS).map(|s| (s, m[s] / SEEN[s])).filter(|w| w.1 >= 1.0).max_by(|a, b| a.1.total_cmp(&b.1))
}

/// A near-gas cell as a player is sent it for the overlay (`ToClient::Gas`): each species' kg over the air at rest
/// there (`SPECIES` order), the air at rest's kg there, and the cell's own pressure, Pa.
pub type Sent = (crate::world::Block, [f32; NS], f32, f32);

/// The air at rest at one place, as a 1 m3 cell would hold it.
#[derive(Clone, Copy, Default, Debug)]
pub struct Amb {
    pub m: [i64; NS],
    pub e: i64,
    pub rho: f64,
    /// K and Pa.
    pub t: f64,
    pub p: f64,
}

pub fn heat_cap(m: &[i64; NS]) -> f64 {
    (0..NS).map(|s| m[s] as f64 / MU_PER_KG as f64 * SPECIES[s].cp).sum()
}
pub fn moles(m: &[i64; NS]) -> f64 {
    (0..NS).filter(|&s| SPECIES[s].molar > 0.0).map(|s| m[s] as f64 / MU_PER_KG as f64 / SPECIES[s].molar).sum()
}
pub fn mass(m: &[i64; NS]) -> f64 {
    m.iter().sum::<i64>() as f64 / MU_PER_KG as f64
}
pub fn temp(m: &[i64; NS], e: i64) -> f64 {
    e as f64 / 1000.0 / heat_cap(m)
}

/// The oxygen in a block of gas `m` at `t` K by its own pressure, in atmospheres: at one atmosphere its share by moles (0.21), and less in a
/// thinner air, however large its share of it.
fn o2_of(m: &[i64; NS], t: f64) -> f64 {
    // (an emptied cell has no temperature)
    if m[O2] == 0 {
        return 0.0;
    }
    m[O2] as f64 / MU_PER_KG as f64 / SPECIES[O2].molar * R * t / crate::liquid::phases::ATM
}
impl Amb {
    pub fn o2(&self) -> f64 {
        o2_of(&self.m, self.t)
    }
}

/// The air at rest in layer `z` of column `c`: the body's mix at the world's air there; None where there is none.
/// shortcut: dry (no vapour at rest: the weather's humidity not read), so steam lingers till it is under `tol`.
pub fn amb(g: &dyn Ground, c: Col, z: i32) -> Option<Amb> {
    let gases = g.gases(c.body())?;
    let (tc, p) = g.air(c, z as f64 + 0.5);
    if !(p > 0.0) {
        return None;
    }
    let t = tc + 273.15;
    // mole shares to mass: rho = p M / (R T), each species its x M / M of it
    let rho = p * gases.molar / (R * t);
    let mut a = Amb { t, ..Default::default() };
    for s in 0..4 {
        a.m[s] = (gases.mix[s] * SPECIES[s].molar / gases.molar * rho * MU_PER_KG as f64) as i64;
    }
    a.e = (heat_cap(&a.m) * t * 1000.0) as i64;
    a.rho = mass(&a.m);
    a.p = moles(&a.m) * R * t;
    Some(a)
}

/// Free convection off a hot surface facing up into still air, W/(m2 K): McAdams' turbulent hot plate, Nu = 0.15
/// Ra^(1/3), so h = 0.15 k (g beta dT / (nu alpha))^(1/3), whatever the plate's size; the air's conductivity,
/// viscosity and diffusivity at the film's heat (power laws through their values at 300 K: k 0.0262 W/(m K), nu 1.57e-5
/// and alpha 2.22e-5 m2/s), beta one over the film's heat. Surface `ts` and air `ta`, K; `g` the pull, m/s2.
pub fn h_free(ts: f64, ta: f64, g: f64) -> f64 {
    if ts <= ta {
        return 0.0;
    }
    let tf = 0.5 * (ts + ta);
    let r = tf / 300.0;
    let (k, nu, alpha) = (0.0262 * r.powf_same(0.8), 1.57e-5 * r.powf_same(1.7), 2.22e-5 * r.powf_same(1.8));
    0.15 * k * (g * (ts - ta) / tf / (nu * alpha)).cbrt_same()
}

const SOLID: u32 = u32::MAX;
const BG: u32 = u32::MAX - 1;
/// An air at rest a cell has not asked for (`Cell::ai`).
const ASK: u32 = u32::MAX;
/// Slots: the four columns as `Ground::neighbours` gives them ([-i, +i, -j, +j], `k ^ 1` straight on from `k`),
/// then up and down; `d ^ 1` is the opposite slot.
const UP: usize = 4;
const DOWN: usize = 5;

pub type Pos = (Col, i32);
/// Columns' air runs (`Ground::gaps`) asked once and kept while nothing is edited: a batch's.
pub type Runs = FxMap<Col, Vec<(i32, i32)>>;

#[derive(Clone, Debug)]
pub struct Cell {
    pub p: Pos,
    pub m: [i64; NS],
    pub e: i64,
    /// The speed out of this cell through each face, m/s; a face between two cells is the same on both sides, its
    /// sign turned.
    v: [f64; 6],
    /// What lies through each face: a cell, `SOLID` or `BG` (the air at rest); and the place there.
    nb: [u32; 6],
    np: [Option<Pos>; 6],
    /// The slot of the cell through each face that faces back here.
    back: [u8; 6],
    /// Steps left that a source keeps it (`HOLD`).
    hold: u16,
    /// Its air at rest and that through each face onto it, in `Gas::ambs` (`ASK`: not asked yet).
    ai: u32,
    bi: [u32; 6],
    /// Whether it lies in its column's open run, nothing solid over it to the sky (`vent`).
    sky: bool,
}

/// What a cell holds, as a reader sees it.
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    /// K, Pa (the ideal gas's), kg/m3, and each species' share by mass.
    pub t: f64,
    pub p: f64,
    pub rho: f64,
    pub share: [f64; NS],
}

#[derive(Default)]
pub struct Gas {
    cells: Vec<Cell>,
    at: FxMap<Pos, u32>,
    /// Mass units and mJ the store took from the air at rest (less what it gave back), and what sources added.
    pub lent: [i64; NS],
    pub lent_e: i64,
    pub made: [i64; NS],
    pub made_e: i64,
    pub steps: u64,
    /// Cells made and dissolved, for the stats.
    pub made_cells: u64,
    pub gone_cells: u64,
    /// The air at rest at the cells and their neighbours, and the step that last asked for it: the last step's (and
    /// earlier ones' while `amb_key` holds): where in `ambs` each place's is. A cell keeps the numbers of its own and its
    /// faces', so a step whose air is kept asks the map for none but new ones.
    amb: FxMap<Pos, u32>,
    ambs: Vec<(Amb, u64)>,
    /// The key last given (`key`); whether it changed since the last step (then only the last step's air at rest is
    /// read until the next step asks it all anew); and the places whose air at rest is a cell's own stand-in (asked
    /// again each step).
    amb_key: Option<(u16, u64)>,
    amb_stale: bool,
    amb_stand: Vec<Pos>,
    /// Cells the store holds at most (tests: a full store of a few hundred; 0: `MAX_CELLS`).
    #[cfg(test)]
    pub(crate) most: usize,
    /// (tests: `FINE_CELLS`, 0 the real one)
    #[cfg(test)]
    pub(crate) fine: usize,
}

/// The value at a face from the cell behind the donor, the donor and the cell the flow goes to, at a Courant number
/// c: the donor's, plus van Leer's limited slope (second order where smooth, first at a front).
fn face(behind: f64, donor: f64, to: f64, c: f64) -> f64 {
    let (a, b) = (donor - behind, to - donor);
    let slope = if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) };
    donor + 0.5 * (1.0 - c) * slope
}

/// The heat, mJ, that `m` gives to rise a layer (1 m) against a pull of `g` m/s2 where the air at rest cools by `lapse`
/// K over it, and has back as it sinks one: its weight's work, as the air's heat is its enthalpy (g / cp a metre, 20 K a
/// kilometre on Terra), or the resting air's own cooling where that is more. The game's air cools 100 K a kilometre (its
/// mountains are low, `bake::air::Params::cool`) and yet rests: without this every parcel that rose was warmer than the
/// air round it and rose on, so one fire's stirring fed itself until the store was full, and never died.
/// The resting air's cooling counts up to the world's own lapse (`bake::air::Params::lapse`): steeper is a cave's warm
/// air under the cold open air (a draught that must rise) or a body without air, whose stand-ins are each cell's own heat.
fn climb(m: &[i64; NS], g: f64, lapse: f64) -> i64 {
    ((mass(m) * g).max(heat_cap(m) * lapse.min(LAPSE_MAX)) * 1000.0).round() as i64
}

/// K a metre: the game's air's cooling with height near the ground (`bake::air::Params::default().lapse`).
const LAPSE_MAX: f64 = 0.1;

/// x times f in whole units, down.
fn part(x: i64, f: f64) -> i64 {
    (x as f64 * f).floor() as i64
}

/// Whether layer z of a column with these air runs lies in its open one, under the sky.
fn sky(gaps: &[(i32, i32)], z: i32) -> bool {
    gaps.last().is_some_and(|&(f, c)| c == OPEN && z >= f)
}

/// Whether what is let out at place (c, z) is gone to the sky at once: the layer over it lies under the open sky, and the air
/// on two sides of it at least does (not the bottom of a pit or a shaft, where it lingers).
pub fn airy(g: &dyn Ground, c: Col, z: i32) -> bool {
    sky(&g.gaps(c), z + 1) && g.neighbours(c)[..4].iter().flatten().filter(|&&n| sky(&g.gaps(n), z)).count() >= 2
}

/// Whether layer z of column c is open (in one of its air runs).
fn open(gaps: &[(i32, i32)], z: i32) -> bool {
    gaps.iter().any(|&(f, c)| z >= f && (c == OPEN || z < c))
}

impl Gas {
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
    pub fn len(&self) -> usize {
        self.cells.len()
    }
    /// Every cell's place and what it holds.
    pub fn cells(&self) -> impl Iterator<Item = (Pos, Probe)> + '_ {
        self.cells.iter().map(|c| (c.p, probe(c)))
    }
    /// What layer z of column c holds, if it is a cell.
    pub fn probe(&self, c: Col, z: i32) -> Option<Probe> {
        self.at.get(&(c, z)).map(|&i| probe(&self.cells[i as usize]))
    }
    /// Units of species s in the store, and its heat, mJ.
    pub fn total(&self, s: usize) -> i64 {
        self.cells.iter().map(|c| c.m[s]).sum()
    }
    pub fn energy(&self) -> i64 {
        self.cells.iter().map(|c| c.e).sum()
    }
    /// Whether every ledger closes: each species' units and the heat in the cells are what was lent and made.
    pub fn closes(&self) -> bool {
        (0..NS).all(|s| self.total(s) == self.lent[s] + self.made[s]) && self.energy() == self.lent_e + self.made_e
    }

    /// Puts `kg` of species `s` at `t` K into layer z of column c (made a cell if it is not), booked as made; false
    /// where it cannot be (solid, no air at rest).
    pub fn release(&mut self, g: &dyn Ground, c: Col, z: i32, s: usize, kg: f64, t: f64) -> bool {
        self.release_in(g, c, z, s, kg, t, &mut Runs::default())
    }
    /// `release`, the columns' air runs kept in `runs` for a batch of releases while nothing is edited (a melted
    /// world's second of steam, a thousand releases, asked some 0.3 ms a scarred column seven times each).
    #[allow(clippy::too_many_arguments)]
    pub fn release_in(&mut self, g: &dyn Ground, c: Col, z: i32, s: usize, kg: f64, t: f64, runs: &mut Runs) -> bool {
        let Some(i) = self.activate_in(g, (c, z), runs) else { return false };
        let units = (kg * MU_PER_KG as f64).round() as i64;
        let e = (kg * SPECIES[s].cp * t * 1000.0).round() as i64;
        let cell = &mut self.cells[i as usize];
        cell.m[s] += units;
        cell.e += e;
        cell.hold = HOLD;
        self.made[s] += units;
        self.made_e += e;
        true
    }
    /// What an ape breathes in layer z of column c where the store holds a cell (ADR 0335): its pressure, Pa, the shares
    /// by moles of n2, o2, ar and co2 of all its gas, and its smoke, kg/m3; None where there is no cell (the air at
    /// rest is the body's).
    pub fn breath_at(&self, c: Col, z: i32) -> Option<(f64, [f64; 4], f64)> {
        let cell = &self.cells[*self.at.get(&(c, z))? as usize];
        let n = moles(&cell.m);
        let mix = std::array::from_fn(|s| if n > 0.0 { cell.m[s] as f64 / MU_PER_KG as f64 / SPECIES[s].molar / n } else { 0.0 });
        Some((n * R * temp(&cell.m, cell.e), mix, cell.m[SMOKE] as f64 / MU_PER_KG as f64))
    }
    /// The oxygen in the air in layer z of column c (`Amb::o2`): the cell's where there is one, else the air at rest's;
    /// None where there is no air (solid, a body without air, or over it). `porous`: the place holds a block the air goes through
    /// (leaves, plants), read as the air at rest's.
    pub fn o2_share(&self, g: &dyn Ground, c: Col, z: i32, porous: bool) -> Option<f64> {
        if let Some(&i) = self.at.get(&(c, z)) {
            let c = &self.cells[i as usize];
            return Some(o2_of(&c.m, temp(&c.m, c.e)));
        }
        if !porous && !open(&g.gaps(c), z) {
            return None;
        }
        amb(g, c, z).map(|a| a.o2())
    }
    /// Takes up to `kg` of oxygen out of layer z of column c (made a cell if it is not; a fire breathing), its heat with
    /// it so the cell's temperature stays, booked as made (less); the kg taken, 0 where there is no air.
    pub fn take_o2(&mut self, g: &dyn Ground, c: Col, z: i32, kg: f64) -> f64 {
        let Some(i) = self.activate(g, (c, z)) else { return 0.0 };
        let cell = &mut self.cells[i as usize];
        let units = ((kg * MU_PER_KG as f64).round() as i64).clamp(0, cell.m[O2]);
        let e = (units as f64 / MU_PER_KG as f64 * SPECIES[O2].cp * temp(&cell.m, cell.e) * 1000.0).round() as i64;
        cell.m[O2] -= units;
        cell.e -= e;
        cell.hold = HOLD;
        self.made[O2] -= units;
        self.made_e -= e;
        units as f64 / MU_PER_KG as f64
    }
    /// Puts `joules` of heat into layer z of column c, booked as made.
    pub fn heat(&mut self, g: &dyn Ground, c: Col, z: i32, joules: f64) -> bool {
        let Some(i) = self.activate(g, (c, z)) else { return false };
        let e = (joules * 1000.0).round() as i64;
        self.cells[i as usize].e += e;
        self.cells[i as usize].hold = HOLD;
        self.made_e += e;
        true
    }

    /// Pushes `share` (0 to 1) of what the cell at `from` holds over the air at rest there into `to`, made a cell if it is not
    /// ([draft]: a vent fan): each species' units over (or short of) the rest's, with the heat they carry at `from`'s
    /// temperature, then that share of `from`'s heat still over the rest's. Units and heat move between cells, so every
    /// ledger closes. False where `from` is no cell or `to` is shut.
    pub fn blow(&mut self, g: &dyn Ground, from: Pos, to: Pos, share: f64) -> bool {
        let Some(&i) = self.at.get(&from) else { return false };
        let Some(a) = self.amb_at(g, from) else { return false };
        let Some(j) = self.activate(g, to).filter(|&j| j != i) else { return false };
        let (i, j, f) = (i as usize, j as usize, share.clamp(0.0, 1.0));
        let [ti, tj] = [i, j].map(|k| temp(&self.cells[k].m, self.cells[k].e));
        for s in 0..NS {
            let d = part(self.cells[i].m[s] - a.m[s], f).clamp(-self.cells[j].m[s], self.cells[i].m[s]);
            // (what comes back from j where i is short comes at j's heat)
            let t = if d < 0 { tj } else { ti };
            let e = (d as f64 / MU_PER_KG as f64 * SPECIES[s].cp * t * 1000.0).round() as i64;
            (self.cells[i].m[s], self.cells[j].m[s]) = (self.cells[i].m[s] - d, self.cells[j].m[s] + d);
            (self.cells[i].e, self.cells[j].e) = (self.cells[i].e - e, self.cells[j].e + e);
        }
        let over = part(self.cells[i].e - (heat_cap(&self.cells[i].m) * a.t * 1000.0).round() as i64, f).max(0);
        (self.cells[i].e, self.cells[j].e) = (self.cells[i].e - over, self.cells[j].e + over);
        (self.cells[i].hold, self.cells[j].hold) = (HOLD, HOLD);
        true
    }

    /// A surface at `ts` C (a lava's) under layer z of column c gives one step's free convection (`h_free`, 1 m2)
    /// to the air there, made a cell if it is not; returns the W. Booked as made.
    /// shortcut: the surface at the fluid's own heat (a lake's crust is cooler) and the heat not taken from the fluid
    /// (`Liquids::cool` reckons the fluid's own loss to the air apart); the flux real, not at the world's heat pace,
    /// as the air moves at its real pace.
    pub fn hot_surface(&mut self, g: &dyn Ground, c: Col, z: i32, ts: f64) -> f64 {
        let ta = match self.at.get(&(c, z)) {
            Some(&i) => temp(&self.cells[i as usize].m, self.cells[i as usize].e),
            None => match amb(g, c, z) {
                Some(a) => a.t,
                None => return 0.0,
            },
        };
        let ts = ts + 273.15;
        let w = h_free(ts, ta, g.g(c.body())) * (ts - ta);
        if w > 0.0 && self.heat(g, c, z, w * DT) { w } else { 0.0 }
    }

    /// Gives back to the air at rest every cell whose place `keep` refuses (what is far from every player).
    pub fn retain(&mut self, keep: impl Fn(Pos) -> bool) {
        for i in (0..self.cells.len()).rev() {
            if !keep(self.cells[i].p) {
                self.dissolve(i as u32);
            }
        }
    }

    /// Each cell's way off its rest (the 3D gas overlay, ADR 0337): each species' kg over the air at rest there (a
    /// cell is 1 m3), negative where it has less, the air at rest's kg there, and the cell's pressure, Pa.
    pub fn excess(&self) -> Vec<(Pos, [f32; NS], f32, f32)> {
        self.cells
            .iter()
            .filter_map(|c| {
                let a = self.amb_of(&c.p)?;
                Some((c.p, std::array::from_fn(|s| ((c.m[s] - a.m[s]) as f64 / MU_PER_KG as f64) as f32), a.rho as f32, (moles(&c.m) * R * temp(&c.m, c.e)) as f32))
            })
            .collect()
    }
    /// The cells over `min` K warmer than the air at rest at their place (as of the last step), and by how much.
    pub fn warm(&self, min: f64) -> Vec<(Pos, f64)> {
        self.cells.iter().filter_map(|c| Some((c.p, temp(&c.m, c.e) - self.amb_of(&c.p)?.t))).filter(|&(_, dt)| dt > min).collect()
    }

    /// Layer z of column c was edited (a block placed or dug): a cell there that is now solid gives what it holds back
    /// to the air at rest (the block displaced it), and the cells beside it see it shut or open.
    pub fn edited(&mut self, g: &dyn Ground, c: Col, z: i32) {
        self.edited_all(g, &[(c, z)]);
    }

    /// `edited` for a tick's edits at once: one scan of the cells however many there are (a crater's thousands), and
    /// a column's gaps asked only where a cell is or faces the place.
    pub fn edited_all(&mut self, g: &dyn Ground, places: &[(Col, i32)]) {
        if self.cells.is_empty() || places.is_empty() {
            return;
        }
        // each place's shut, None until asked
        let mut shut: FxMap<Pos, Option<bool>> = places.iter().map(|&p| (p, None)).collect();
        let ask = |p: Pos, shut: &mut FxMap<Pos, Option<bool>>| -> Option<bool> {
            let s = shut.get_mut(&p)?;
            Some(*s.get_or_insert_with(|| !open(&g.gaps(p.0), p.1)))
        };
        for &p in places {
            if let Some(&i) = self.at.get(&p) {
                if ask(p, &mut shut) == Some(true) {
                    self.dissolve(i);
                }
            }
        }
        // a roof put on or taken off: the sky over the cells of an edited column, its runs asked once
        let mut runs: FxMap<Col, Option<Vec<(i32, i32)>>> = places.iter().map(|p| (p.0, None)).collect();
        for cell in &mut self.cells {
            if let Some(r) = runs.get_mut(&cell.p.0) {
                cell.sky = sky(r.get_or_insert_with(|| g.gaps(cell.p.0)), cell.p.1);
            }
            for d in 0..6 {
                if cell.nb[d] >= BG {
                    if let Some(s) = cell.np[d].and_then(|p| ask(p, &mut shut)) {
                        cell.nb[d] = if s { SOLID } else { BG };
                        cell.v[d] = 0.0;
                    }
                }
            }
        }
    }

    /// The air at rest at p: kept, or asked of the world. Inside a step (`fill`) it is marked as this step's; between
    /// steps, after a new key, only the last step's is kept (as the store read before it kept any longer).
    fn amb_at(&mut self, g: &dyn Ground, p: Pos) -> Option<Amb> {
        self.amb_in(g, p, false).map(|k| self.ambs[k as usize].0)
    }
    /// `amb_at`, as its number in `ambs`.
    fn amb_in(&mut self, g: &dyn Ground, p: Pos, fill: bool) -> Option<u32> {
        let last = self.steps.wrapping_sub(1);
        if let Some(&k) = self.amb.get(&p) {
            let e = &mut self.ambs[k as usize];
            if fill {
                e.1 = self.steps;
                return Some(k);
            }
            if !self.amb_stale || e.1 == last {
                return Some(k);
            }
        }
        let a = amb(g, p.0, p.1)?;
        Some(self.amb_put(p, a, if fill { self.steps } else { last }))
    }
    fn amb_put(&mut self, p: Pos, a: Amb, step: u64) -> u32 {
        let k = self.ambs.len() as u32;
        self.ambs.push((a, step));
        self.amb.insert(p, k);
        k
    }
    /// The air at rest last asked for at p.
    fn amb_of(&self, p: &Pos) -> Option<&Amb> {
        self.amb.get(p).map(|&k| &self.ambs[k as usize].0)
    }
    /// Every cell asks for its air at rest again.
    fn ask_all(&mut self) {
        self.cells.iter_mut().for_each(|c| (c.ai, c.bi) = (ASK, [ASK; 6]));
    }

    /// The body its cells are on (the first one's; None: it is empty).
    pub fn body(&self) -> Option<u16> {
        self.cells.first().map(|c| c.p.0.body())
    }
    /// The key of the air at rest (`step_keyed`), given before anything makes cells in a tick (a source's heat), so a
    /// new key is seen by them too.
    pub fn key(&mut self, key: Option<(u16, u64)>) {
        if key.is_none() || key != self.amb_key {
            self.amb_stale = true;
        }
        self.amb_key = key;
    }

    /// Makes the open place p a cell (it takes the air at rest there), or finds it.
    fn activate(&mut self, g: &dyn Ground, p: Pos) -> Option<u32> {
        self.activate_in(g, p, &mut Runs::default())
    }
    /// `activate`, each column's air runs asked of the world once and kept in `runs` (while nothing is edited: a
    /// scarred column's runs were some 0.3 ms, and a cell made asked seven, bugs/2026-12-09_19-45-46).
    fn activate_in(&mut self, g: &dyn Ground, p: Pos, runs: &mut Runs) -> Option<u32> {
        if let Some(&i) = self.at.get(&p) {
            return Some(i);
        }
        let mut open_at = |q: Pos| open(runs.entry(q.0).or_insert_with(|| g.gaps(q.0)), q.1);
        if self.cells.len() >= self.most() || !open_at(p) {
            return None;
        }
        let a = self.amb_at(g, p)?;
        let n = self.cells.len() as u32;
        let hz = g.neighbours(p.0);
        let mut np = [None; 6];
        for k in 0..4 {
            np[k] = hz[k].map(|c| (c, p.1));
        }
        (np[UP], np[DOWN]) = (Some((p.0, p.1 + 1)), Some((p.0, p.1 - 1)));
        let mut c = Cell { p, m: a.m, e: a.e, v: [0.0; 6], nb: [SOLID; 6], np, back: [0; 6], hold: 0, ai: ASK, bi: [ASK; 6], sky: false };
        for d in 0..6 {
            let Some(q) = np[d] else { continue };
            if let Some(&o) = self.at.get(&q) {
                let oc = &mut self.cells[o as usize];
                let Some(b) = (0..6).find(|&b| oc.np[b] == Some(p)) else { continue };
                // o's face to the air at rest here is ours now, turned
                (c.nb[d], c.back[d], c.v[d]) = (o, b as u8, -oc.v[b]);
                (oc.nb[b], oc.back[b]) = (n, d as u8);
            } else if open_at(q) {
                c.nb[d] = BG;
            }
        }
        c.sky = sky(&runs[&p.0], p.1);
        for s in 0..NS {
            self.lent[s] += a.m[s];
        }
        self.lent_e += a.e;
        self.cells.push(c);
        self.at.insert(p, n);
        self.made_cells += 1;
        Some(n)
    }

    /// Cells the store holds at most: `MAX_CELLS` (a test's fewer).
    fn most(&self) -> usize {
        #[cfg(test)]
        if self.most > 0 {
            return self.most;
        }
        MAX_CELLS
    }

    /// Gives cell i back to the air at rest.
    fn dissolve(&mut self, i: u32) {
        let c = self.cells[i as usize].clone();
        for s in 0..NS {
            self.lent[s] -= c.m[s];
        }
        self.lent_e -= c.e;
        for d in 0..6 {
            if c.nb[d] < BG {
                self.cells[c.nb[d] as usize].nb[c.back[d] as usize] = BG;
            }
        }
        self.at.remove(&c.p);
        let last = self.cells.len() as u32 - 1;
        self.cells.swap_remove(i as usize);
        if i != last {
            let moved = self.cells[i as usize].clone();
            self.at.insert(moved.p, i);
            for d in 0..6 {
                if moved.nb[d] < BG {
                    self.cells[moved.nb[d] as usize].nb[moved.back[d] as usize] = i;
                }
            }
        }
        self.gone_cells += 1;
    }

    /// One step of `DT`: the faces' speeds, whole units upwind, then the cells made and dissolved. Costs nothing
    /// while the store is empty.
    pub fn step(&mut self, g: &dyn Ground) {
        self.step_keyed(g, None);
    }

    /// `step` with `key`, a body and a value that changes when its resting air may (the weather's view): while it holds
    /// and every cell is on that body, each place's resting air is kept between steps.
    pub fn step_keyed(&mut self, g: &dyn Ground, key: Option<(u16, u64)>) {
        self.step_within(g, key, &|_| true, &|_| 0.0);
    }

    /// `step_keyed`: cells grow only where `within` says; past it gas trades with resting air through edge faces, as a
    /// full store does. `wind`: surface wind speed over a column, m/s (`vent`).
    pub fn step_within(&mut self, g: &dyn Ground, key: Option<(u16, u64)>, within: &dyn Fn(Pos) -> bool, wind: &dyn Fn(Col) -> f64) {
        if self.cells.is_empty() {
            return;
        }
        self.key(key);
        let keep = !self.amb_stale && key.is_some_and(|(b, _)| self.ambs.len() <= 4 * MAX_CELLS && self.cells.iter().all(|c| c.p.0.body() == b));
        self.amb_stale = false;
        if keep && !self.amb_stand.is_empty() {
            for p in std::mem::take(&mut self.amb_stand) {
                self.amb.remove(&p);
            }
            self.ask_all();
        }
        let ca = self.fill_amb(g, !keep);
        self.transport(g, &ca);
        self.vent(g, &ca, wind);
        self.rest(g, &ca, within);
        self.steps += 1;
    }

    /// The air at rest at every cell and every open place beside one; the cells', in their order. Asked `anew`, a cell
    /// moves with it: the sun and the weather that warm or thin the resting air do so to the cell's, so it keeps what it
    /// is off it by (booked as lent). (A cell kept its old air while the day warmed the rest round it by 0.5 K a minute:
    /// cells at rest were off it soon, and a fire long out left the store full.)
    fn fill_amb(&mut self, g: &dyn Ground, anew: bool) -> Vec<Amb> {
        if anew {
            let (mut old, olds) = (std::mem::take(&mut self.amb), std::mem::take(&mut self.ambs));
            self.ask_all();
            for p in std::mem::take(&mut self.amb_stand) {
                old.remove(&p);
            }
            for i in 0..self.cells.len() {
                let p = self.cells[i].p;
                let (Some(&was), Some(now)) = (old.get(&p), self.amb_in(g, p, true)) else { continue };
                let (was, now) = (olds[was as usize].0, self.ambs[now as usize].0);
                let c = &mut self.cells[i];
                let mut left = now.e - was.e + c.e > 0;
                for s in 0..NS {
                    left &= now.m[s] - was.m[s] + c.m[s] >= 0;
                }
                // (an emptied cell has nothing to give)
                if left {
                    for s in 0..NS {
                        c.m[s] += now.m[s] - was.m[s];
                        self.lent[s] += now.m[s] - was.m[s];
                    }
                    c.e += now.e - was.e;
                    self.lent_e += now.e - was.e;
                }
            }
        }
        let mut ca = Vec::with_capacity(self.cells.len());
        for i in 0..self.cells.len() {
            let p = self.cells[i].p;
            let mut k = self.cells[i].ai;
            if k != ASK {
                self.ambs[k as usize].1 = self.steps;
            } else {
                k = match self.amb_in(g, p, true) {
                    Some(k) => k,
                    None => {
                        // shortcut: the world's air went at a cell (a body without air); its last at-rest air stands in
                        let c = &self.cells[i];
                        let a = Amb { m: c.m, e: c.e, rho: mass(&c.m), t: temp(&c.m, c.e), p: moles(&c.m) * R * temp(&c.m, c.e) };
                        self.amb_stand.push(p);
                        self.amb_put(p, a, self.steps)
                    }
                };
                self.cells[i].ai = k;
            }
            ca.push(self.ambs[k as usize].0);
            for d in 0..6 {
                if self.cells[i].nb[d] != BG {
                    continue;
                }
                let j = self.cells[i].bi[d];
                if j != ASK {
                    self.ambs[j as usize].1 = self.steps;
                } else if let Some(q) = self.cells[i].np[d] {
                    self.cells[i].bi[d] = match self.amb_in(g, q, true) {
                        Some(j) => j,
                        None => {
                            self.amb_stand.push(q);
                            self.amb_put(q, self.ambs[k as usize].0, self.steps)
                        }
                    };
                }
            }
        }
        ca
    }

    /// The reference `step`: the air at rest asked anew each step and the transport as first written.
    #[cfg(test)]
    pub(crate) fn step_ref(&mut self, g: &dyn Ground) {
        if self.cells.is_empty() {
            return;
        }
        (self.amb_key, self.amb_stale) = (None, false);
        let ca = self.fill_amb(g, true);
        self.transport_ref(g);
        self.vent(g, &ca, &|_| 0.0);
        self.rest_ref(g);
        self.steps += 1;
    }

    /// The pressure of cell i over the air at rest at its place, stiffened to `C_ART`, Pa.
    #[cfg(test)]
    fn over(&self, i: usize) -> f64 {
        over(&self.cells[i], self.amb_of(&self.cells[i].p).unwrap())
    }

    /// Faces' speeds and units across them (`transport_ref`'s numbers), once a step per cell, not per face.
    fn transport(&mut self, g: &dyn Ground, ca: &[Amb]) {
        let n = self.cells.len();
        let sh: Vec<([f64; NS], f64)> = self.cells.iter().map(|c| share(&c.m, c.e)).collect();
        let rho: Vec<f64> = self.cells.iter().map(|c| mass(&c.m)).collect();
        let pp: Vec<f64> = (0..n).map(|i| over(&self.cells[i], &ca[i])).collect();
        // (cell, slot, the other side: a cell or BG, speed out of the cell, its air at rest's number in `ambs` or ASK)
        let mut faces: Vec<(u32, usize, u32, f64, u32)> = Vec::with_capacity(n * 3);
        for a in 0..n {
            let pa = self.cells[a].p;
            for d in 0..6 {
                let o = self.cells[a].nb[d];
                // a face between two cells is stepped once, by the cell first in place order
                if o == SOLID || (o != BG && self.cells[o as usize].p < pa) {
                    continue;
                }
                let k = if o == BG { self.cells[a].bi[d] } else { ASK };
                let (rb, pb, rq) = if o == BG { (self.ambs[k as usize].0.rho, 0.0, self.ambs[k as usize].0.rho) } else { (rho[o as usize], pp[o as usize], ca[o as usize].rho) };
                let r = 0.5 * (rho[a] + rb);
                let mut f = pp[a] - pb;
                if d >= UP {
                    // gravity on the density over the air at rest's: up a face takes it against the pull
                    let r_amb = 0.5 * (ca[a].rho + rq);
                    f -= if d == UP { 1.0 } else { -1.0 } * (r - r_amb) * g.g(pa.0.body());
                }
                let v = &mut self.cells[a].v[d];
                *v += DT * f / r;
                *v -= *v * FRICTION;
                let w = *v;
                if o != BG {
                    let b = self.cells[a].back[d] as usize;
                    self.cells[o as usize].v[b] = -w;
                }
                faces.push((a as u32, d, o, w, k));
            }
        }
        // a cell gives at most OUT_MAX of itself a step
        let mut out = vec![0.0; n];
        for &(a, _, o, w, _) in &faces {
            let donor = if w > 0.0 { a } else { o };
            if donor < BG {
                out[donor as usize] += w.abs() * DT;
            }
        }
        let mut dm = vec![[0i64; NS]; n];
        let mut de = vec![0i64; n];
        let (mut lent, mut lent_e) = ([0i64; NS], 0i64);
        for &(a, d, o, w, k) in &faces {
            // the donor, the slot it gives through, the receiver
            let (donor, dd, to) = if w > 0.0 { (a, d, o) } else { (o, self.cells[a as usize].back[d] as usize, a) };
            let mut f = w.abs() * DT;
            let (m, e) = if donor == BG {
                (self.ambs[k as usize].0.m, self.ambs[k as usize].0.e)
            } else {
                let i = donor as usize;
                f *= (OUT_MAX / out[i]).min(1.0);
                (self.cells[i].m, self.cells[i].e)
            };
            let mut mv = [0i64; NS];
            let ev = if donor == BG {
                for s in 0..NS {
                    mv[s] = part(m[s], f);
                }
                part(e, f)
            } else {
                // each species' share (and the heat a unit) at the face from the donor's and its neighbours' on the
                // line of the flow, van Leer limited; whole units still leave the donor
                let i = donor as usize;
                let dc = &self.cells[i];
                let (qd, hd) = sh[i];
                let (qb, hb) = match dc.nb[dd ^ 1] {
                    SOLID => sh[i],
                    BG => {
                        let x = &self.ambs[dc.bi[dd ^ 1] as usize].0;
                        share(&x.m, x.e)
                    }
                    o => sh[o as usize],
                };
                // (the receiver is the air at rest only through the donor's own face, this face)
                let (qt, ht) = if to == BG { share(&self.ambs[k as usize].0.m, self.ambs[k as usize].0.e) } else { sh[to as usize] };
                let units = f * m.iter().sum::<i64>() as f64;
                for s in 0..NS {
                    // (none of a species the donor holds none of: its cap, `part(0, 2 f)`, is 0)
                    if m[s] != 0 {
                        mv[s] = ((face(qb[s], qd[s], qt[s], f) * units).floor() as i64).clamp(0, part(m[s], 2.0 * f));
                    }
                }
                ((face(hb, hd, ht, f) * units).floor() as i64).clamp(0, part(e, 2.0 * f))
            };
            // up a layer it pays for the height out of its heat, down one it has it back
            if d >= UP && to != BG {
                let lapse = (ca[a as usize].t - if o == BG { self.ambs[k as usize].0.t } else { ca[o as usize].t }) * if d == UP { 1.0 } else { -1.0 };
                let work = climb(&mv, g.g(self.cells[a as usize].p.0.body()), lapse) * if (d == UP) == (w > 0.0) { 1 } else { -1 };
                de[to as usize] -= work;
                self.made_e -= work;
            }
            for (side, sign) in [(donor, -1), (to, 1)] {
                if side == BG {
                    // the air at rest gives (or takes) it: booked as lent
                    for s in 0..NS {
                        lent[s] -= sign * mv[s];
                    }
                    lent_e -= sign * ev;
                } else {
                    for s in 0..NS {
                        dm[side as usize][s] += sign * mv[s];
                    }
                    de[side as usize] += sign * ev;
                }
            }
        }
        for i in 0..n {
            let c = &mut self.cells[i];
            for s in 0..NS {
                c.m[s] += dm[i][s];
            }
            c.e += de[i];
        }
        for s in 0..NS {
            self.lent[s] += lent[s];
        }
        self.lent_e += lent_e;
    }

    #[cfg(test)]
    fn transport_ref(&mut self, g: &dyn Ground) {
        let n = self.cells.len();
        let rho: Vec<f64> = self.cells.iter().map(|c| mass(&c.m)).collect();
        let pp: Vec<f64> = (0..n).map(|i| self.over(i)).collect();
        // (cell, slot, the other side: a cell or BG, speed out of the cell)
        let mut faces: Vec<(u32, usize, u32, f64)> = Vec::with_capacity(n * 3);
        for a in 0..n {
            for d in 0..6 {
                let o = self.cells[a].nb[d];
                // a face between two cells is stepped once, by the cell first in place order
                if o == SOLID || (o != BG && self.cells[o as usize].p < self.cells[a].p) {
                    continue;
                }
                let q = self.cells[a].np[d].unwrap();
                let (ra, rb, pb) = if o == BG { (rho[a], self.amb_of(&q).unwrap().rho, 0.0) } else { (rho[a], rho[o as usize], pp[o as usize]) };
                let r = 0.5 * (ra + rb);
                let mut f = pp[a] - pb;
                if d >= UP {
                    // gravity on the density over the air at rest's: up a face takes it against the pull
                    let r_amb = 0.5 * (self.amb_of(&self.cells[a].p).unwrap().rho + self.amb_of(&q).unwrap().rho);
                    f -= if d == UP { 1.0 } else { -1.0 } * (r - r_amb) * g.g(self.cells[a].p.0.body());
                }
                let v = &mut self.cells[a].v[d];
                *v += DT * f / r;
                *v -= *v * FRICTION;
                let w = *v;
                if o != BG {
                    let b = self.cells[a].back[d] as usize;
                    self.cells[o as usize].v[b] = -w;
                }
                faces.push((a as u32, d, o, w));
            }
        }
        // a cell gives at most OUT_MAX of itself a step
        let mut out = vec![0.0; n];
        for &(a, d, o, w) in &faces {
            let donor = if w > 0.0 { a } else { o };
            let _ = d;
            if donor < BG {
                out[donor as usize] += w.abs() * DT;
            }
        }
        let mut dm = vec![[0i64; NS]; n];
        let mut de = vec![0i64; n];
        let (mut lent, mut lent_e) = ([0i64; NS], 0i64);
        for &(a, d, o, w) in &faces {
            // the donor, the slot it gives through, the receiver
            let (donor, dd, to) = if w > 0.0 { (a, d, o) } else { (o, self.cells[a as usize].back[d] as usize, a) };
            let mut f = w.abs() * DT;
            let (m, e) = if donor == BG {
                let x = self.amb_of(&self.cells[a as usize].np[d].unwrap()).unwrap();
                (x.m, x.e)
            } else {
                let i = donor as usize;
                f *= (OUT_MAX / out[i]).min(1.0);
                (self.cells[i].m, self.cells[i].e)
            };
            let mut mv = [0i64; NS];
            let mut ev = part(e, f);
            for s in 0..NS {
                mv[s] = part(m[s], f);
            }
            if donor != BG {
                // each species' share (and the heat a unit) at the face from the donor's and its neighbours' on the
                // line of the flow, van Leer limited; whole units still leave the donor
                let i = donor as usize;
                let dc = &self.cells[i];
                let share = |side: u32, at: Option<Pos>| -> ([f64; NS], f64) {
                    let (m, e) = match side {
                        SOLID => (dc.m, dc.e),
                        BG => {
                            let x = at.and_then(|q| self.amb_of(&q)).unwrap_or(self.amb_of(&dc.p).unwrap());
                            (x.m, x.e)
                        }
                        o => (self.cells[o as usize].m, self.cells[o as usize].e),
                    };
                    let t = m.iter().sum::<i64>() as f64;
                    (m.map(|x| x as f64 / t), e as f64 / t)
                };
                let (qd, hd) = share(donor, None);
                let (qb, hb) = share(dc.nb[dd ^ 1], dc.np[dd ^ 1]);
                let (qt, ht) = share(to, dc.np[dd]);
                let units = f * m.iter().sum::<i64>() as f64;
                for s in 0..NS {
                    mv[s] = ((face(qb[s], qd[s], qt[s], f) * units).floor() as i64).clamp(0, part(m[s], 2.0 * f));
                }
                ev = ((face(hb, hd, ht, f) * units).floor() as i64).clamp(0, part(e, 2.0 * f));
            }
            // up a layer it pays for the height out of its heat, down one it has it back
            if d >= UP && to != BG {
                let lapse = (self.amb_of(&self.cells[a as usize].p).unwrap().t - self.amb_of(&self.cells[a as usize].np[d].unwrap()).unwrap().t) * if d == UP { 1.0 } else { -1.0 };
                let work = climb(&mv, g.g(self.cells[a as usize].p.0.body()), lapse) * if (d == UP) == (w > 0.0) { 1 } else { -1 };
                de[to as usize] -= work;
                self.made_e -= work;
            }
            for (side, sign) in [(donor, -1), (to, 1)] {
                if side == BG {
                    // the air at rest gives (or takes) it: booked as lent
                    for s in 0..NS {
                        lent[s] -= sign * mv[s];
                    }
                    lent_e -= sign * ev;
                } else {
                    for s in 0..NS {
                        dm[side as usize][s] += sign * mv[s];
                    }
                    de[side as usize] += sign * ev;
                }
            }
        }
        for i in 0..n {
            let c = &mut self.cells[i];
            for s in 0..NS {
                c.m[s] += dm[i][s];
            }
            c.e += de[i];
        }
        for s in 0..NS {
            self.lent[s] += lent[s];
        }
        self.lent_e += lent_e;
    }

    /// Open-sky stirring: each cell under sky (`Cell::sky`) and no source (`hold`) trades a share of its offset from
    /// resting air, `(W_MIX wind + STILL_MIX) open DT` a step (`open`: side faces not onto solid). `wind`: surface wind
    /// over a column, m/s. Shut rooms and caves trade nothing. A cell heavier than its rest is stirred less, by 1 + g
    /// (drho / rho) 1 m / (U^2 + `U_STILL`^2).
    fn vent(&mut self, g: &dyn Ground, ca: &[Amb], wind: &dyn Fn(Col) -> f64) {
        let mut at: FxMap<Col, f64> = FxMap::default();
        let (mut lent, mut lent_e) = ([0i64; NS], 0i64);
        for (c, a) in self.cells.iter_mut().zip(ca) {
            let open = c.nb[..4].iter().filter(|&&o| o != SOLID).count() as f64 / 4.0;
            // Nor a cell a source keeps (`hold`): its state is its source's, and the wind takes what leaves it. 43 C
            // over a pool came to 33 (`lava_beside_a_player_warms_the_air_it_feels`).
            if !c.sky || open == 0.0 || c.hold > 0 {
                continue;
            }
            let u = *at.entry(c.p.0).or_insert_with(|| wind(c.p.0));
            let ri = g.g(c.p.0.body()) * (mass(&c.m) / a.rho - 1.0).max(0.0) / (u * u + U_STILL * U_STILL);
            let f = ((W_MIX * u + STILL_MIX) * open / (1.0 + ri) * DT).min(VENT_MAX);
            // Moves at least a unit towards rest, at most all of it; a cell ends between what it held and its rest.
            let to = |x: i64| match (x as f64 * f) as i64 {
                0 => x.signum(),
                d => d,
            };
            for s in 0..NS {
                let d = to(c.m[s] - a.m[s]);
                c.m[s] -= d;
                lent[s] -= d;
            }
            let d = to(c.e - a.e);
            c.e -= d;
            lent_e -= d;
        }
        for s in 0..NS {
            self.lent[s] += lent[s];
        }
        self.lent_e += lent_e;
    }

    /// How much wider than the tolerances of the rest a store this full takes it (`FINE_CELLS`), 1 or more.
    fn slack(&self) -> f64 {
        #[cfg(test)]
        if self.fine > 0 {
            return (self.cells.len() as f64 / self.fine as f64).max(1.0).powi_same(2);
        }
        (self.cells.len() as f64 / FINE_CELLS as f64).max(1.0).powi_same(2)
    }

    /// Cell i is off the air at rest by more than `k` tolerances: a species, its temperature, its pressure, or a face moving.
    fn off(&self, i: usize, a: &Amb, k: f64) -> bool {
        let c = &self.cells[i];
        // (a species' tolerance in kilograms is Terra's; in denser air a share of the rest's own, `TOL_SHARE`)
        if (0..NS).any(|s| ((c.m[s] - a.m[s]) as f64 / MU_PER_KG as f64).abs() > SPECIES[s].tol.max(a.m[s] as f64 / MU_PER_KG as f64 * TOL_SHARE) * k) {
            return true;
        }
        let t = temp(&c.m, c.e);
        (t - a.t).abs() > T_REST * k || (moles(&c.m) * R * t / a.p - 1.0).abs() > P_REST * k || c.v.iter().zip(c.nb).any(|(v, o)| o != SOLID && v.abs() > V_REST * k)
    }

    /// Dissolves cells at rest among cells at rest; grows cells into the air at rest beside cells off it.
    fn rest(&mut self, g: &dyn Ground, ca: &[Amb], within: &dyn Fn(Pos) -> bool) {
        let n = self.cells.len();
        let k = self.slack();
        let off: Vec<bool> = (0..n).map(|i| self.off(i, &ca[i], k)).collect();
        let (mut gone, mut grow) = (Vec::new(), Vec::new());
        for i in 0..n {
            let c = &mut self.cells[i];
            c.hold = c.hold.saturating_sub(1);
            let c = &self.cells[i];
            if off[i] {
                grow.extend((0..6).filter(|&d| c.nb[d] == BG).filter_map(|d| c.np[d]));
            } else if c.hold == 0 && c.nb.iter().all(|&o| o >= BG || !off[o as usize]) {
                gone.push(i as u32);
            }
        }
        for &i in gone.iter().rev() {
            self.dissolve(i);
        }
        // (a full store grows nothing: `activate` finds what is there or is refused)
        if self.cells.len() < self.most() {
            let mut runs = Runs::default();
            for q in grow {
                if !self.at.contains_key(&q) && within(q) {
                    self.activate_in(g, q, &mut runs);
                }
            }
        }
    }

    /// `rest` as first written (tests: the reference): each cell's air at rest looked up, every growth tried.
    #[cfg(test)]
    fn rest_ref(&mut self, g: &dyn Ground) {
        let n = self.cells.len();
        let k = self.slack();
        let off: Vec<bool> = (0..n).map(|i| self.off(i, self.amb_of(&self.cells[i].p).unwrap(), k)).collect();
        let (mut gone, mut grow) = (Vec::new(), Vec::new());
        for i in 0..n {
            let c = &mut self.cells[i];
            c.hold = c.hold.saturating_sub(1);
            let c = &self.cells[i];
            if off[i] {
                grow.extend((0..6).filter(|&d| c.nb[d] == BG).filter_map(|d| c.np[d]));
            } else if c.hold == 0 && c.nb.iter().all(|&o| o >= BG || !off[o as usize]) {
                gone.push(i as u32);
            }
        }
        for &i in gone.iter().rev() {
            self.dissolve(i);
        }
        for q in grow {
            self.activate(g, q);
        }
    }
}

/// The pressure of cell c over its air at rest a, stiffened to `C_ART`, Pa. By the denser of the two: by the cell's own
/// mass alone a cell near vacuum pulled with next to nothing, and a room of 1 bar opened to Venus's 92 ran empty and
/// cold instead of filling (`a_breached_room_on_venus_fills`).
fn over(c: &Cell, a: &Amb) -> f64 {
    mass(&c.m).max(a.rho) * C_ART * C_ART * (moles(&c.m) * R * temp(&c.m, c.e) / a.p - 1.0)
}

/// Each species' share of a cell's units, and its heat a unit.
fn share(m: &[i64; NS], e: i64) -> ([f64; NS], f64) {
    let t = m.iter().sum::<i64>() as f64;
    (m.map(|x| x as f64 / t), e as f64 / t)
}

fn probe(c: &Cell) -> Probe {
    let (t, total) = (temp(&c.m, c.e), c.m.iter().sum::<i64>() as f64);
    Probe { t, p: moles(&c.m) * R * t, rho: mass(&c.m), share: c.m.map(|x| x as f64 / total) }
}

#[cfg(test)]
#[path = "gas_tests.rs"]
mod tests;
