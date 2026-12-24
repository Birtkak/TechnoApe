//! A body's whole air (ADR 0333): the kilograms of each gas over the whole body, started from its row's mix and
//! pressure (`bodies::Gases`) and changed by what burns, oxygen to carbon dioxide mole for mole. Its mix and its
//! pressure at the datum are the air at rest the world takes (`World::gases`: the near gas, a fire's breath, water's
//! phases), and its CO2 over the row's warms the planet's weather (`warming`). The server keeps it and saves it.
use crate::same::Same;
use crate::bodies::Gases;
use crate::gas::{CO2, O2, SPECIES};
use serde::{Deserialize, Serialize};

/// K the planet warms for each doubling of its CO2 at rest (the equilibrium climate sensitivity, IPCC AR6's best
/// estimate, 3 K): the forcing 5.35 ln(C/C0) W/m^2 at about 0.8 K a W/m^2.
pub const K_PER_DOUBLING: f64 = 3.0;
/// The share of a fuel's mass that is carbon, burnt to CO2. shortcut: dry wood's (about half) for every fuel; charcoal
/// is nearer 0.9, a row's own share when fuels differ enough to matter.
pub const FUEL_CARBON: f64 = 0.5;
/// Game seconds of a real day's work in one: what smokes all day fouls the air at the day clock (`docs/design/reactive-world.md`,
/// "Three clocks"), so a works' smoke is its real one times this. A wildfire is watched as it burns, at real speed: 1.
pub const DAY_PACE: f64 = 86_400.0 / crate::sky::DAY;
/// Grams of smoke a megajoule of burning wood gives, a wildfire's (Andreae 2019: 7 to 18 g of fine smoke a kg burnt).
pub const WOOD_SMOKE: f64 = 0.5;
const M_C: f64 = 0.012_011;
/// Seconds between the server's `Totals` to everyone.
pub const SEND_S: u64 = 5;

/// kg of smoke from `joules` of a fuel that gives `g_mj` grams a megajoule (`recipes::Fuel::smoke`).
pub fn smoke_kg(joules: f64, g_mj: f64) -> f64 {
    joules * 1e-6 * g_mj * 1e-3
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Atmos {
    /// Kilograms of each gas over the whole body its row started it with, in `bodies::GASES`' order (n2, o2, ar,
    /// co2), and its row's pressure at the datum, Pa.
    pub kg0: [f64; 4],
    pub pa0: f64,
    /// Kilograms of each gas made (taken: less) since: kept apart from `kg0` so a tick's grams are not lost in its
    /// hundred billion (an f64 holds 16 digits).
    pub change: [f64; 4],
}

impl Atmos {
    /// The air of a body whose row is `row`, `area` m^2 at its datum and its pull there `g` m/s^2: a column of the
    /// row's pressure over every square metre, by mass `pa / g`, shared by the mix's mass shares.
    pub fn new(row: &Gases, area: f64, g: f64) -> Atmos {
        let total = row.pa * area / g;
        let kg = std::array::from_fn(|s| total * row.mix[s] * SPECIES[s].molar / row.molar);
        Atmos { kg0: kg, pa0: row.pa, change: [0.0; 4] }
    }

    /// Kilograms of each gas over the whole body now.
    pub fn kg(&self) -> [f64; 4] {
        std::array::from_fn(|s| self.kg0[s] + self.change[s])
    }

    /// `o2` kg of oxygen burnt with carbon: taken out, its moles back as CO2 (C + O2 -> CO2); never more than there is.
    pub fn burn(&mut self, o2: f64) {
        let o2 = o2.clamp(0.0, self.kg()[O2]);
        self.change[O2] -= o2;
        self.change[CO2] += o2 / SPECIES[O2].molar * SPECIES[CO2].molar;
    }

    /// This air while its planet's surface blazes (`Body::blaze`, 0 to 1): all that burned took up to a sixth of its
    /// oxygen for CO2 and the molten iron rusting a sixth more, so both starve and choke, in minutes together
    /// (`vitals::gas_level`), until the blaze is nearly out. Nothing is kept of it: the air clears as the rock cools.
    /// shortcut: no life brings the oxygen back, the clock does.
    pub fn fouled(mut self, blaze: f64) -> Atmos {
        if blaze > 0.0 {
            let took = (1.5 * blaze).min(1.0) / 6.0 * self.kg()[O2];
            self.burn(took);
            self.add(O2, -took);
        }
        self
    }

    /// `kg` of gas `s` (`bodies::GASES`' order) let into the air from outside it (a meteorite's shock drives CO2 out of
    /// carbonate rock, ADR 0335); less where taken, never past none.
    pub fn add(&mut self, s: usize, kg: f64) {
        self.change[s] += kg.max(-self.kg()[s]);
    }

    /// `kg` of fuel burnt (a furnace's): its carbon's oxygen (`FUEL_CARBON`).
    pub fn burn_fuel(&mut self, kg: f64) {
        self.burn(kg * FUEL_CARBON / M_C * SPECIES[O2].molar);
    }

    /// The air at rest it makes: its mix by moles, its pressure at the datum by its mass against the row's (the
    /// weight of the column over each square metre).
    pub fn gases(&self) -> Gases {
        let pa = self.pa0 * (1.0 + self.change.iter().sum::<f64>() / self.kg0.iter().sum::<f64>());
        Gases::of_kg(pa, self.kg())
    }

    /// K the planet's air is warmer than its row's for the CO2 it holds by moles over the row's (`K_PER_DOUBLING`);
    /// 0 with no CO2 in the row.
    pub fn warming(&self) -> f64 {
        let (x, x0) = (self.gases().mix[CO2], Gases::of_kg(self.pa0, self.kg0).mix[CO2]);
        if x0 > 0.0 && x > 0.0 { K_PER_DOUBLING * (x / x0).log2_same() } else { 0.0 }
    }
}

/// What a body holds as the server last counted it (`ToClient::Totals`): its whole air, None when airless, and its
/// liquids by kind (`data/fluids.toml`'s row), m^3.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Totals {
    pub body: u16,
    pub air: Option<Atmos>,
    pub liquids: Vec<(u8, f64)>,
}

/// The water a body's map lays in its seas and lakes, m^3, on a body whose datum radius is `r` m: each cell under the
/// sea its depth, each lake cell its level over its bed, over a sixth of the sphere's area shared by `m * m` cells.
/// shortcut: every cell the same area (the cube-sphere's cells differ by about a quarter between a face's middle and its
/// corners); a cell's own area when a share must be closer than a few percent.
pub fn sea_m3(map: &crate::bake::Map, r: f64) -> f64 {
    let cell = 4.0 * std::f64::consts::PI * r * r / (6.0 * (map.m as f64).powi_same(2));
    let sea: f64 = map.h.iter().map(|&h| (-h).max(0.0) as f64).sum();
    let lakes: f64 = map.lakes.iter().map(|&(c, l)| (l - map.h[c as usize]).max(0.0) as f64).sum();
    (sea + lakes) * cell
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bodies::BODIES;

    fn terra() -> Atmos {
        // the 4 km planet's datum and pull
        Atmos::new(&BODIES[0].gases.unwrap(), 4.0 * std::f64::consts::PI * 3912.0f64.powi(2), 19.62)
    }

    #[test]
    fn a_new_air_is_its_rows_mix_and_pressure() {
        let a = terra();
        let (g, row) = (a.gases(), BODIES[0].gases.unwrap());
        assert!((g.pa - row.pa).abs() < 1e-6 && (0..4).all(|s| (g.mix[s] - row.mix[s]).abs() < 1e-12), "{g:?} {row:?}");
        // 101325 Pa over g is 5164 kg over each square metre
        let per_m2 = a.kg().iter().sum::<f64>() / (4.0 * std::f64::consts::PI * 3912.0f64.powi(2));
        assert!((per_m2 - 101325.0 / 19.62).abs() < 1e-6, "{per_m2}");
        assert_eq!(a.warming(), 0.0);
    }

    #[test]
    fn burning_trades_oxygen_for_co2_mole_for_mole_and_warms() {
        let mut a = terra();
        let moles = |a: &Atmos| (0..4).map(|s| a.kg()[s] / SPECIES[s].molar).sum::<f64>();
        let (m0, o0, c0) = (moles(&a), a.kg()[O2], a.kg()[CO2]);
        // as much CO2 again as the air holds: one doubling, 3 K
        a.burn(c0 / SPECIES[CO2].molar * SPECIES[O2].molar);
        assert!((moles(&a) - m0).abs() / m0 < 1e-12, "moles kept");
        assert!((a.kg()[CO2] - 2.0 * c0).abs() / c0 < 1e-9 && a.kg()[O2] < o0);
        assert!((a.warming() - 3.0).abs() < 1e-3, "{}", a.warming());
        assert!(a.gases().pa > a.pa0, "heavier CO2 for O2 weighs a little more");
        // never more oxygen than there is
        a.burn(1e30);
        assert_eq!(a.kg()[O2], 0.0);
    }

    #[test]
    fn a_ticks_grams_are_kept_in_a_planets_air() {
        // a 0.5 MW fire's tick, 1.9 g of oxygen, a hundred thousand times: 191 kg, not lost in the 1e11
        let mut a = terra();
        let g = 500e3 / 13.1e6 / 20.0;
        for _ in 0..100_000 {
            a.burn(g);
        }
        assert!((-a.change[O2] - g * 1e5).abs() < 1e-6, "{}", -a.change[O2]);
    }

    #[test]
    fn a_maps_sea_is_its_depths_and_its_lakes_over_their_beds() {
        // one cell a face edge: six cells, each a sixth of the sphere
        let map = crate::bake::Map { m: 1, h: vec![-2.0, -1.0, 0.0, 3.0, 5.0, -0.5], lakes: vec![(3, 4.0)], ..Default::default() };
        let cell = 4.0 * std::f64::consts::PI / 6.0;
        assert!((sea_m3(&map, 1.0) - 4.5 * cell).abs() < 1e-9, "{}", sea_m3(&map, 1.0));
    }

    #[test]
    fn gas_let_in_is_added_and_never_taken_past_none() {
        let mut a = terra();
        a.add(CO2, 1e6);
        assert_eq!(a.change[CO2], 1e6);
        assert!(a.warming() > 0.0);
        a.add(CO2, -1e30);
        assert_eq!(a.kg()[CO2], 0.0);
    }

    #[test]
    fn a_kilogram_of_fuel_takes_its_carbons_oxygen() {
        let mut a = terra();
        a.burn_fuel(12.0);
        // 12 kg of wood is 6 kg of carbon, half a kilomole: 16 kg of oxygen
        assert!((-a.change[O2] - 6.0 / M_C * 0.031_998).abs() < 1e-9, "{}", a.change[O2]);
    }
}
