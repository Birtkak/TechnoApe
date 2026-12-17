//! The hydrogen balloon ([draft]): a zero-pressure envelope a player rides. It is held up by the weight of the air it puts
//! aside: its gas's volume times the air's density, less what the balloon, its gas, its ballast and its rider weigh. The air
//! thins with height (`liquid::phases::pressure`, the world's isothermal column under its datum's pull, the column its air's
//! mass is reckoned by, `atmos::Atmos::new`; its temperature by the weather's lapse), the
//! gas swells with it until the envelope is full, and from there the overflow leaves by the open neck: so it climbs until the
//! full envelope's lift is its weight, and levels off there. What the neck let go on the way is lift lost: under its ceiling a
//! slack envelope's lift no longer changes with height, so a balloon that went past it sinks slowly until ballast is let go, as
//! a real one does. Venting at the crown lets gas out and it sinks. It is dragged by the air (a sphere's drag on its relative
//! speed), so it drifts with the wind.
use crate::bodies::Gases;
use glam::DVec3;

/// The envelope's volume full, m3 (a sphere about 7.7 m across): sized so a full one levels off under where the ape can
/// breathe (`world::AIR_TOP_M`), its ballast let go too.
pub const ENVELOPE: f64 = 240.0;
/// The envelope, its net and the basket, kg.
pub const DRY: f64 = 150.0;
/// Who rides it, kg.
pub const RIDER: f64 = 80.0;
/// The sand it carries to let go, kg.
pub const BALLAST: f64 = 10.0;
/// Hydrogen the crown valve lets out held open, and ballast let go a second, kg.
pub const VENT: f64 = 0.4;
pub const DROP: f64 = 1.0;
/// Hydrogen, kg/mol, and the gas constant, J/(mol K).
pub const M_H2: f64 = 0.002_016;
const R_GAS: f64 = 8.314_462;
/// A sphere's drag coefficient, and the share of the air it puts aside that moves with it (a sphere's added mass).
const CD: f64 = 0.5;
const ADDED: f64 = 0.5;

/// A balloon in the air: its hydrogen and its ballast, kg, and its velocity, m/s.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Flight {
    pub gas: f64,
    pub ballast: f64,
    pub v: DVec3,
}

/// The air where it is: pressure, Pa, temperature, C, density, kg/m3, and the wind, m/s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    pub pa: f64,
    pub t: f64,
    pub rho: f64,
    pub wind: DVec3,
}

/// The air of `gases` `over` m over its datum at `t` C (the weather's temperature at that height): the world's isothermal
/// column (`phases::pressure`, at the datum's temperature `t0` and its pull `g`, as the body's air's mass is reckoned), its
/// density p M / (R T) at `t`.
pub fn air(gases: &Gases, over: f64, t0: f64, t: f64, g: f64, wind: DVec3) -> Air {
    let pa = crate::liquid::phases::pressure(gases, over, t0, g);
    Air { pa, t, rho: pa * gases.molar / (R_GAS * (t + 273.15).max(1.0)), wind }
}

impl Flight {
    /// Filled from a tank of `kg` hydrogen at the ground; its ballast full.
    pub fn filled(kg: f64) -> Flight {
        Flight { gas: kg, ballast: BALLAST, v: DVec3::ZERO }
    }

    /// The hydrogen's volume in `air`, m3: what it holds swelled to the air's pressure, at most the envelope.
    pub fn volume(&self, air: &Air) -> f64 {
        (self.gas / gas_density(air)).min(ENVELOPE)
    }

    /// What it weighs all told with `rider` aboard, kg.
    pub fn mass(&self, rider: bool) -> f64 {
        DRY + self.gas + self.ballast + if rider { RIDER } else { 0.0 }
    }

    /// `dt` seconds on in `air` under the pull `g` (m/s2, down): the overflow leaves the full envelope; the crown valve vents
    /// while `vent`, ballast goes while `drop`; then its velocity changes by lift, weight and drag. Its new velocity.
    pub fn step(&mut self, air: &Air, g: DVec3, rider: bool, vent: bool, drop: bool, dt: f64) -> DVec3 {
        self.gas = self.gas.min(ENVELOPE * gas_density(air));
        if vent {
            self.gas = (self.gas - VENT * dt).max(0.0);
        }
        if drop {
            self.ballast = (self.ballast - DROP * dt).max(0.0);
        }
        let v = self.volume(air);
        let m = self.mass(rider);
        // the air put aside pushes up (against the pull) as much as it weighs
        let force = g * m - g * (air.rho * v);
        let rel = self.v - air.wind;
        // (slack or full, its cloth is the envelope's across: emptied, it comes down under it as under a parachute)
        let area = std::f64::consts::PI * (3.0 * ENVELOPE / (4.0 * std::f64::consts::PI)).powf(2.0 / 3.0);
        let drag = -rel * (0.5 * air.rho * CD * area * rel.length());
        // semi-implicit in the drag (a light balloon in a gust would overshoot): its share of the speed
        let inert = m + ADDED * air.rho * v;
        let k = 0.5 * air.rho * CD * area * rel.length() / inert;
        self.v = (self.v + (force + drag + rel * (k * inert)) / inert * dt + air.wind * (k * dt)) / (1.0 + k * dt);
        self.v
    }
}

/// Hydrogen's density in `air`, kg/m3: at its pressure and temperature.
fn gas_density(air: &Air) -> f64 {
    air.pa * M_H2 / (R_GAS * (air.t + 273.15).max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terra() -> Gases {
        Gases { pa: 101_325.0, molar: 0.028_96, cp: 1005.0, mix: [0.78, 0.21, 0.01, 0.0] }
    }

    /// The 8 km Terra's datum, m from its centre (12,288 columns a face's edge): the pull falls over it as the distance squared.
    const R: f64 = 4.0 * 12_288.0 / std::f64::consts::TAU;

    /// The air `h` m up, the weather's 6.5 K a km cooler from 15 C (no colder than the air grid's top, -50 C).
    fn at(h: f64, wind: DVec3) -> Air {
        air(&terra(), h, 15.0, (15.0 - 0.0065 * h).max(-50.0), crate::interior::G, wind)
    }

    /// Where a full envelope's lift is its weight, m: the ceiling, by halving.
    fn ceiling(rider: bool) -> f64 {
        let f = Flight::filled(0.0);
        let (mut lo, mut hi) = (0.0, 20_000.0);
        for _ in 0..60 {
            let h = (lo + hi) / 2.0;
            let a = at(h, DVec3::ZERO);
            let net = ENVELOPE * (a.rho - gas_density(&a)) - f.mass(rider);
            if net > 0.0 {
                lo = h;
            } else {
                hi = h;
            }
        }
        lo
    }

    /// Filled from a hydrogen tank at the ground, it climbs to where its full envelope's lift is its weight (a few km up on Terra)
    /// and no higher; drifts with the wind there; the gas it let go past its ceiling lost, it sinks no faster than a walk; ballast let
    /// go climbs it again; vented, it comes down, slowly enough to land.
    #[test]
    fn a_balloon_climbs_to_its_ceiling_and_vents_down() {
        let up = DVec3::Z;
        let g = |h: f64| -up * crate::interior::G * (R / (R + h)).powi(2);
        let mut f = Flight::filled(100.8);
        let (top, landed) = (std::cell::Cell::new(0.0f64), std::cell::Cell::new(0.0));
        let mut h = 0.0;
        let fly = |f: &mut Flight, h: &mut f64, s: f64, wind: DVec3, vent: bool, drop: bool| {
            for _ in 0..(s * 20.0) as usize {
                let v = f.step(&at(*h, wind), g(*h), true, vent, drop, 0.05);
                *h = (*h + v.z * 0.05).max(0.0);
                top.set(top.get().max(*h));
                if *h == 0.0 {
                    landed.set(f.v.z);
                    f.v.z = f.v.z.max(0.0);
                }
            }
        };
        fly(&mut f, &mut h, 1.0, DVec3::ZERO, false, false);
        assert!(f.v.z > 1.0, "it lifts off: {:?}", f.v);
        assert!(f.gas < 0.1 * ENVELOPE && f.gas > 0.07 * ENVELOPE, "a full envelope at the ground, the rest let go: {}", f.gas);
        fly(&mut f, &mut h, 300.0, DVec3::ZERO, false, false);
        let ceiling = ceiling(true);
        let a = at(ceiling, DVec3::ZERO);
        println!("ceiling {ceiling:.0} m: {:.1} kPa, {:.1} C, {:.3} kg/m3; reached {:.0} m, now {h:.0} m at {:.2} m/s", a.pa / 1000.0, a.t, a.rho, top.get(), f.v.z);
        assert!((top.get() - ceiling).abs() < 0.03 * ceiling, "levelled at its ceiling: {:.0} against {ceiling:.0}", top.get());
        // under where the ape can breathe (`AIR_TOP_M`), with what its ballast lets it climb more
        assert!((400.0..crate::world::AIR_TOP_M - 300.0).contains(&ceiling), "under the breath line: {ceiling:.0}");
        assert!(f.v.z.abs() < 1.5, "it hangs or sinks slowly: {:?}", f.v);
        fly(&mut f, &mut h, 180.0, DVec3::new(6.0, 0.0, 0.0), false, false);
        assert!((f.v.x - 6.0).abs() < 0.3, "drifts with the wind: {:?}", f.v);
        let was = h;
        fly(&mut f, &mut h, 20.0, DVec3::ZERO, false, true);
        fly(&mut f, &mut h, 60.0, DVec3::ZERO, false, false);
        assert!(h > was + 100.0 && top.get() > ceiling, "ballast let go climbs it: {h:.0} from {was:.0}");
        assert!(top.get() < crate::world::AIR_TOP_M, "and still where it breathes: {:.0}", top.get());
        fly(&mut f, &mut h, 15.0, DVec3::ZERO, true, false);
        fly(&mut f, &mut h, 3600.0, DVec3::ZERO, false, false);
        assert!(h == 0.0 && landed.get() > -8.0, "vented, it came down at {:.1} m/s", landed.get());
    }
}
