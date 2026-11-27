//! The dust of a body without air through its day (ADR 0250): the regolith's heat conducted down by day and given
//! back by night, the lunar thermal model of Hayne et al. 2017 (JGR Planets 122, "Global regolith thermophysical
//! properties of the Moon from the Diviner Lunar Radiometer Experiment"): density and contact conductivity rising
//! with depth over an e-folding `H`, radiative conductivity through the pores as T^3, heat capacity by temperature,
//! the sun on top and the body's own heat flow from below. Its day's periodic rest state is solved once per latitude
//! (implicit steps, a few days spun up) and kept as a table; `Cycle::at` reads it.
//!
//! The world's heat (`interior::HEAT_PACE` on flows, `LIGHT` under stored heat) runs a block's heat 300 times real,
//! so a day of `period` world seconds is the real model's day of `period * HEAT_PACE * LIGHT`: the same
//! temperatures, at the world's pace.

/// The dust's Bond albedo and emissivity (the Moon's 0.12, and lunar regolith's 0.95).
pub const ALBEDO: f64 = 0.12;
pub const EPS: f64 = 0.95;
const SIGMA: f64 = 5.670_374_419e-8;
/// Hayne 2017 table A1: density at the surface and deep, kg/m3, its e-folding depth, m; contact conductivity at the
/// surface and deep, W/(m K); the radiative term's share at 350 K; the heat flow from below, W/m2.
const RHO_S: f64 = 1100.0;
const RHO_D: f64 = 1800.0;
const H_M: f64 = 0.07;
const K_S: f64 = 7.4e-4;
const K_D: f64 = 3.4e-3;
const CHI: f64 = 2.7;
const Q_BELOW: f64 = 0.018;

/// The regolith's heat capacity at T K, J/(kg K) (Hayne 2017 eq. A6, Ledlow and others' fit).
fn heat_capacity(t: f64) -> f64 {
    (-3.6125 + 2.7431 * t + 2.3616e-3 * t * t - 1.2340e-5 * t.powi(3) + 8.9093e-9 * t.powi(4)).max(20.0)
}

/// The cells of the column: thickness, m, from 2 mm at the top growing by 15 % a cell, about 1.2 m deep (the
/// day's wave dies within some centimetres; the year's is not followed).
fn cells() -> Vec<(f64, f64)> {
    let (mut z, mut dz, mut out) = (0.0, 0.002, Vec::new());
    while z < 1.2 {
        out.push((z + dz / 2.0, dz));
        z += dz;
        dz *= 1.15;
    }
    out
}

/// One latitude's day: the surface's temperature, K, at `STEPS` even times from local midnight.
const STEPS: usize = 384;

/// The dust's day at `lats` latitudes from the equator to the pole, under sunlight `flux` W/m2 at the sun's
/// distance and a day of `period` real seconds (the sun crossing the sky with no declination: a body with little
/// tilt).
pub struct Cycle {
    pub period: f64,
    days: Vec<Vec<f64>>,
}

impl Cycle {
    /// Solves each latitude (`n` of them, the equator to the pole) to its periodic rest state.
    pub fn solve(n: usize, flux: f64, period: f64) -> Cycle {
        use rayon::prelude::*;
        let days = (0..n).into_par_iter().map(|k| day(k as f64 / (n - 1) as f64 * std::f64::consts::FRAC_PI_2, flux, period)).collect();
        Cycle { period, days }
    }
    /// The surface's temperature, K, at latitude `lat` (radians, either side) and `hour` (radians from local noon).
    pub fn at(&self, lat: f64, hour: f64) -> f64 {
        let n = self.days.len();
        let x = (lat.abs() / std::f64::consts::FRAC_PI_2).min(1.0) * (n - 1) as f64;
        let (i, fi) = ((x.floor() as usize).min(n - 2), x - x.floor().min((n - 2) as f64));
        let y = ((hour / std::f64::consts::TAU + 0.5).rem_euclid(1.0)) * STEPS as f64;
        let (j, fj) = (y.floor() as usize % STEPS, y - y.floor());
        let row = |d: &Vec<f64>| d[j] + (d[(j + 1) % STEPS] - d[j]) * fj;
        row(&self.days[i]) + (row(&self.days[i + 1]) - row(&self.days[i])) * fi
    }
}

/// Latitudes a body's table holds, the equator to the pole.
const LATS: usize = 19;

type Key = (usize, i64, i64);
/// The tables solved so far, by (body, its sunlight and its day each to 1 %): None while one is being solved.
static CYCLES: std::sync::LazyLock<std::sync::Mutex<crate::world::FxMap<Key, Option<std::sync::Arc<Cycle>>>>> = std::sync::LazyLock::new(Default::default);

fn key(body: usize, flux: f64, period: f64) -> Key {
    (body, (flux.ln() * 100.0).round() as i64, (period.ln() * 100.0).round() as i64)
}

/// Body `body`'s table under sunlight `flux` W/m2 and a day of `period` real seconds, if solved: a first ask solves it
/// on a worker (some tens of ms, never on the frame thread) and gives None till then; `wait` solves it here.
pub fn cycle(body: usize, flux: f64, period: f64, wait: bool) -> Option<std::sync::Arc<Cycle>> {
    let k = key(body, flux, period);
    let mut all = CYCLES.lock().unwrap();
    match all.get(&k) {
        Some(Some(c)) => return Some(c.clone()),
        Some(None) if !wait => return None,
        _ => {}
    }
    if wait {
        drop(all);
        let c = std::sync::Arc::new(Cycle::solve(LATS, flux, period));
        CYCLES.lock().unwrap().insert(k, Some(c.clone()));
        return Some(c);
    }
    all.insert(k, None);
    rayon::spawn(move || {
        let c = std::sync::Arc::new(Cycle::solve(LATS, flux, period));
        CYCLES.lock().unwrap().insert(k, Some(c));
    });
    None
}

/// The column's day at latitude `lat`: implicit (backward Euler) steps of the heat equation, the conductivity and
/// heat capacity at the last step's temperature and the radiation linearised about it, spun up until a day ends
/// where it began, at the top and at the bottom (within 0.05 K and 0.005 K a day, at most 400 days: the deep column
/// settles over a hundred days or so).
fn day(lat: f64, flux: f64, period: f64) -> Vec<f64> {
    let cs = cells();
    let n = cs.len();
    let rho: Vec<f64> = cs.iter().map(|&(z, _)| RHO_D - (RHO_D - RHO_S) * (-z / H_M).exp()).collect();
    let kc: Vec<f64> = rho.iter().map(|&r| K_D - (K_D - K_S) * (RHO_D - r) / (RHO_D - RHO_S)).collect();
    let k = |i: usize, t: f64| kc[i] * (1.0 + CHI * (t / 350.0).powi(3));
    let dt = period / STEPS as f64;
    // a start near the day's mean: the noon balance's mean over the day, a quarter of it
    let noon = ((1.0 - ALBEDO) * flux * lat.cos() / (EPS * SIGMA)).powf(0.25);
    let mut t = vec![0.7 * noon.max(60.0); n];
    let mut out = vec![0.0; STEPS];
    let (mut a, mut b, mut c, mut d) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
    for days in 0..400 {
        let (start, deep) = (t[0], t[n - 1]);
        for s in 0..STEPS {
            let hour = (s as f64 + 1.0) / STEPS as f64 * std::f64::consts::TAU - std::f64::consts::PI;
            let sun = (1.0 - ALBEDO) * flux * (lat.cos() * hour.cos()).max(0.0);
            for i in 0..n {
                let cap = rho[i] * heat_capacity(t[i]) * cs[i].1 / dt;
                let up = if i > 0 { 2.0 / (cs[i - 1].1 / k(i - 1, t[i - 1]) + cs[i].1 / k(i, t[i])) } else { 0.0 };
                let down = if i + 1 < n { 2.0 / (cs[i].1 / k(i, t[i]) + cs[i + 1].1 / k(i + 1, t[i + 1])) } else { 0.0 };
                (a[i], b[i], c[i], d[i]) = (-up, cap + up + down, -down, cap * t[i]);
            }
            // the top: sunlight in, radiation out linearised about the last step (e s T0^4 + 4 e s T0^3 (T - T0))
            let r = EPS * SIGMA * t[0].powi(3);
            b[0] += 4.0 * r;
            d[0] += sun + 3.0 * r * t[0];
            d[n - 1] += Q_BELOW;
            // Thomas's algorithm
            for i in 1..n {
                let m = a[i] / b[i - 1];
                b[i] -= m * c[i - 1];
                d[i] -= m * d[i - 1];
            }
            t[n - 1] = d[n - 1] / b[n - 1];
            for i in (0..n - 1).rev() {
                t[i] = (d[i] - c[i] * t[i + 1]) / b[i];
            }
            out[(s + 1) % STEPS] = t[0];
        }
        if days > 2 && (t[0] - start).abs() < 0.05 && (t[n - 1] - deep).abs() < 0.005 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real Moon's day (a synodic month, 2.55e6 s, at 1361 W/m2) against Diviner (Williams and others 2017,
    /// Hayne 2017): about 390 K at the equator's noon and about 95 K at its dawn; colder nights toward the poles;
    /// a longer day, a colder night.
    #[test]
    fn the_moons_dust_has_diviners_day_and_night() {
        let moon = Cycle::solve(10, 1361.0, 2.551e6);
        let dawn_h = -std::f64::consts::FRAC_PI_2 - 0.01;
        let (noon, dawn) = (moon.at(0.0, 0.0), moon.at(0.0, dawn_h));
        eprintln!("equator: noon {noon:.1} K, dawn {dawn:.1} K; 60 deg: noon {:.1}, dawn {:.1}", moon.at(1.047, 0.0), moon.at(1.047, dawn_h));
        assert!((380.0..400.0).contains(&noon), "noon {noon} K");
        assert!((85.0..105.0).contains(&dawn), "dawn {dawn} K");
        assert!(moon.at(1.047, dawn_h) < dawn && moon.at(1.047, 0.0) < noon && moon.at(0.0, -3.0) > dawn, "the night cools on");
        let long = Cycle::solve(4, 1361.0, 4.0 * 2.551e6);
        assert!(long.at(0.0, dawn_h) < dawn - 5.0, "a four times longer night: {} K", long.at(0.0, dawn_h));
    }
}
