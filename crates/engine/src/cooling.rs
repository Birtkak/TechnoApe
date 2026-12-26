//! Cooling, vacuum and the clean room ([draft], progression.md Electric steps 9 and 10; the server's `cooling`): a working machine's
//! casing warms by the share of its power it wastes and slows past `HOT`, stopping at `CUT`; water in a pipe on its face takes its heat,
//! a radiator gives that to the air and a cooling tower boils a share off into the sky. A vacuum pump pumps down from the air's
//! pressure toward its own floor and leaks back when it stops. A chip fab makes good chips by how few particles its air holds: a
//! sealed room with air filters holds a clean room's few, the open air its dust and smog.
//! Steady temperatures and pressures are the real ones; how fast they come is a play time (`C_CASE`, `PUMP_S`).
use crate::same::Same;
use serde::{Deserialize, Serialize};

/// The share of a machine's draw its casing must shed as heat (the rest leaves in its work and its product). A default waiting on play.
pub const WASTE: f64 = 0.5;
/// What a machine's casing gives the air, W per K over it: natural convection and radiation off a cubic metre's box (some 6 m2 at
/// 10 W/m2K).
pub const G_AIR: f64 = 60.0;
/// What a face touching water in a pipe or tank gives it, W per K (a water jacket, about 1 kW/m2K over a quarter of a face).
pub const G_WATER: f64 = 300.0;
/// The most ammonia radiators that cool one machine (ADR 0652): `casing` steps a second at a time, and more would overshoot it.
pub const AMMONIA_MAX: usize = 32;
/// A radiator's fins give the air 1/RADIATES of its water's heat over the air's a second: sixteen times a bare pipe's share
/// (`pipes::Pipes::cool`, 1/128: the pipes' own play rule, which a radiator's must outdo).
pub const RADIATES: i64 = 8;
/// A casing's heat capacity, J/K: a play time of minutes, not a ton of steel's hour (taste: the arc furnace hot in some 4 minutes).
pub const C_CASE: f64 = 25_000.0;
/// A casing hotter than this, C, slows its machine, to nothing at `CUT` (a thermal cut-out).
pub const HOT: f64 = 60.0;
pub const CUT: f64 = 120.0;
/// Water's heat, J per unit (`liquid::U` a cubic metre) per K, and its heat of boiling, J a unit.
pub const WATER_J_K: f64 = 1000.0 / crate::liquid::U as f64 * 4186.0;
pub const WATER_BOIL_J: f64 = 1000.0 / crate::liquid::U as f64 * 2.257e6;
/// The most a cooling tower sheds, W (a small natural-draught tower's; taste default).
pub const TOWER_W: f64 = 100_000.0;

/// The pump's floor, Pa (a two-stage rotary vane pump's), its pumping speed over the volume it pumps, a second, and how fast a stopped
/// one's pressure grows, of itself a second: its valve shuts, so a chamber at the floor stays good for a tube or a chip some ten minutes, and
/// one batch after another does not wait for the air to go out again; the air is all back in an hour (a default waiting on play).
pub const PUMP_FLOOR: f64 = 0.1;
pub const PUMP_S: f64 = 0.08;
pub const LEAK: f64 = std::f64::consts::LN_10 / 600.0;
/// What each machine needs, Pa: a tube sealed at 1 Pa is a good one; a crystal grown under 2 kPa (Czochralski's, in argon at a few
/// kPa); a chip's films laid down at 1 Pa (sputtering's).
pub const TUBE_PA: f64 = 1.0;
pub const PULLER_PA: f64 = 2000.0;
pub const FAB_PA: f64 = 1.0;
/// The helium extractor's ([draft]): the gas a retort gives off is caught only in a rough vacuum.
pub const RETORT_PA: f64 = 1000.0;
/// What a thorium reactor's casing must shed of what it gives (its salt loop takes the rest to its turbine; a real one sheds twice its
/// electricity) and a fusion reactor's (helium-3's charged products give their power as current): play defaults ([draft]).
pub const THORIUM_WASTE: f64 = 1.0;
pub const FUSION_WASTE: f64 = 0.1;
/// Where there is no air ([draft], Luna): what a machine under a roof sheds its heat to, C (her ground's mean a metre down, near -20), and
/// how high over it the roof may stand, m.
pub const SHADE_C: f64 = -20.0;
pub const ROOF_M: i32 = 24;

/// Particles of 0.5 um and more in the open air, per m3 (ISO class 9, the outdoors), and in a room shut from it with no filter (about a
/// third, settled and kept out); what a filtered room keeps of the open air's (HEPA's 99.97 % over many air changes); the room a filter
/// cleans, m3 (a fan filter unit's); smoke's particles per kg; and the count at which half the chips are good.
pub const OPEN_AIR: f64 = 3.52e7;
pub const SHUT: f64 = 0.3;
pub const FILTERED: f64 = 1e-4;
pub const FILTER_M3: f64 = 64.0;
pub const SMOKE_N: f64 = 7e16;
pub const HALF_GOOD: f64 = 1e6;

/// In air of this pressure or more, Pa (Venus's 92 bar; Titan has 1.5), nothing gets away from the air's own heat: machines set down in it are built for
/// that, and a casing's heat counts over the air's as if that were `HOME_C`.
pub const DENSE_PA: f64 = 1.0e6;
pub const HOME_C: f64 = 20.0;

/// How fast a machine works at casing heat `t`, C: whole up to `HOT`, nothing at `CUT`.
pub fn speed(t: f64) -> f64 {
    ((CUT - t) / (CUT - HOT)).clamp(0.0, 1.0)
}

/// A casing at `t` C in air at `air` C, wasting `waste` W, over `dt` s, touching water at `water` C: its heat after, and the J each
/// water took (an explicit step: `dt` x the conductances stays far under `C_CASE`).
pub fn casing(t: f64, air: f64, waste: f64, water: &[f64], dt: f64) -> (f64, Vec<f64>) {
    let to_water: Vec<f64> = water.iter().map(|w| G_WATER * (t - w) * dt).collect();
    let out = G_AIR * (t - air) * dt + to_water.iter().sum::<f64>();
    (t + (waste * dt - out) / C_CASE, to_water)
}

/// A pump's pressure after `dt` s: pumped toward its floor at the share `share` of its power it gets, else leaking back toward the air's
/// `air` Pa.
pub fn pump(pa: f64, air: f64, share: f64, dt: f64) -> f64 {
    if share > 0.0 {
        let floor = PUMP_FLOOR.min(air);
        floor + (pa - floor) * (-PUMP_S * share * dt).exp_same()
    } else {
        (pa.max(PUMP_FLOOR) * (LEAK * dt).exp_same()).min(air)
    }
}

/// The particles per m3 at a machine: in the open air, `open` times smog over the clear sky's (1 under a clear sky), with `smoke` kg/m3
/// of the near air's smoke; in a sealed room of `room` m3 with `filters` air filters at work, the share they clean at `FILTERED` and the
/// rest at `SHUT`, smoke the same.
pub fn particles(sealed: Option<(f64, f64)>, smog: f64, smoke: f64) -> f64 {
    let (outside, smoke) = (OPEN_AIR * smog.max(1.0), smoke.max(0.0) * SMOKE_N);
    match sealed {
        None => outside + smoke,
        Some((room, filters)) => {
            let clean = (filters * FILTER_M3 / room.max(1.0)).min(1.0);
            (outside + smoke) * (clean * FILTERED + (1.0 - clean) * SHUT)
        }
    }
}

/// Share of chips good in air of `n` particles per m3 (Murphy's yield). Whole units of `x` paid now, the short
/// remainder carried in `rest` (a heat too small to pay each second is not lost).
pub fn whole(rest: &mut f64, x: f64) -> i64 {
    *rest += x;
    let n = rest.round();
    *rest -= n;
    n as i64
}

pub fn good(n: f64) -> f64 {
    1.0 / (1.0 + n / HALF_GOOD)
}

/// The ISO 14644 class of air of `n` particles of 0.5 um and more per m3 (class N allows 10^N x 0.0352), 1 at least.
pub fn iso(n: f64) -> f64 {
    (n / 0.0352).log10_same().max(1.0)
}

/// A cooling tower's second: of `units` of water at `t` C in air at `air` C, the units boiled off and the J taken from the rest, its water
/// cooled to the air's heat at most and by `TOWER_W` x `dt` at most.
pub fn tower(units: f64, t: f64, air: f64, dt: f64) -> (f64, f64) {
    let shed = (units * WATER_J_K * (t - air)).clamp(0.0, TOWER_W * dt);
    (shed / WATER_BOIL_J, shed)
}

/// What the look-at panel shows of a machine ([draft]): its casing's heat, C, and the share of its speed that leaves it; the vacuum it has
/// or is served, Pa; and of a chip fab its air's ISO class and the share of good chips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Gauge {
    pub heat: f32,
    pub speed: f32,
    pub pa: Option<f32>,
    pub air: Option<(f32, f32)>,
}

impl Gauge {
    /// Whether a gauge off the wire is one a server makes.
    pub fn fits(&self) -> bool {
        let air = self.air.is_none_or(|(iso, good)| iso.is_finite() && (0.0..=1.0).contains(&good));
        self.heat.is_finite() && (0.0..=1.0).contains(&self.speed) && self.pa.is_none_or(|p| p.is_finite() && p >= 0.0) && air
    }
}

/// Whether the machine `m` needs a cooling loop: the arc furnace, whose walls and roof are water-cooled panels as a real one's. The
/// aluminium smelter is air-cooled: water is kept from molten aluminium.
pub fn needs_loop(m: u16) -> bool {
    crate::blocks::BLOCKS.get(m).is_some_and(|d| matches!(d.name.as_str(), "arc furnace" | "uranium reactor"))
}

/// The pressure machine `m` must have to work, Pa; None for one that wants none.
pub fn pressure(m: u16) -> Option<f64> {
    match crate::blocks::BLOCKS.get(m)?.name.as_str() {
        "vacuum pump" => Some(TUBE_PA),
        "crystal puller" => Some(PULLER_PA),
        "chip fab" => Some(FAB_PA),
        "helium extractor" => Some(RETORT_PA),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hot machine slows and stops: whole to 60 C, half at 90, nothing at 120.
    #[test]
    fn a_hot_casing_slows_its_machine_and_stops_it() {
        assert_eq!([20.0, 60.0, 90.0, 120.0, 200.0].map(speed), [1.0, 1.0, 0.5, 0.0, 0.0]);
    }

    /// A casing comes to where its waste meets what the air takes: the arc furnace's 10 kW of waste would hold it at 187 C, past its cut-out;
    /// water on two faces at 25 C holds it under 60 C.
    #[test]
    fn a_casing_settles_where_its_waste_meets_the_air_and_the_water() {
        let settle = |water: &[f64]| (0..20_000).fold(20.0, |t, _| casing(t, 20.0, 10_000.0, water, 1.0).0);
        assert!((settle(&[]) - (20.0 + 10_000.0 / G_AIR)).abs() < 0.5, "{}", settle(&[]));
        let cooled = settle(&[25.0, 25.0]);
        assert!(cooled < HOT && cooled > 25.0, "{cooled}");
        // (the heat the water took is what the casing lost to it)
        let (_, j) = casing(cooled, 20.0, 10_000.0, &[25.0, 25.0], 1.0);
        assert!((j.iter().sum::<f64>() + G_AIR * (cooled - 20.0) - 10_000.0).abs() < 50.0);
    }

    /// A pump at its full share gets a chamber from the air to under 1 Pa in some two and a half minutes, never under its floor; stopped,
    /// it holds for one batch after another and leaks back in time, and is soon down again.
    #[test]
    fn a_pump_pumps_down_to_its_floor_and_leaks_back_when_stopped() {
        let down = |secs: usize, share: f64| (0..secs).fold(101_325.0, |p, _| pump(p, 101_325.0, share, 1.0));
        assert!(down(120, 1.0) > TUBE_PA && down(180, 1.0) < TUBE_PA, "{} {}", down(120, 1.0), down(180, 1.0));
        assert!(down(3600, 1.0) >= PUMP_FLOOR && down(3600, 1.0) < 0.11);
        assert!(down(180, 0.5) > TUBE_PA, "half the power, half the speed");
        let back = |secs: usize| (0..secs).fold(PUMP_FLOOR, |p, _| pump(p, 101_325.0, 0.0, 1.0));
        assert!(back(480) < TUBE_PA && back(720) > TUBE_PA, "{} {}", back(480), back(720));
        assert!(back(3600) > PULLER_PA && back(4000) == 101_325.0, "a pump with its power cut lets a puller work an hour at most: {}", back(3600));
        let again = (0..60).fold(back(1200), |p, _| pump(p, 101_325.0, 1.0, 1.0));
        assert!(again < TUBE_PA, "twenty minutes' leak is gone in one: {again}");
        // (on a body with no air there is nothing to pump)
        assert_eq!(pump(0.0, 0.0, 1.0, 1.0), 0.0);
    }

    /// The open air makes few good chips, smog fewer; a sealed room with no filter some; a filtered one nearly all, too few filters
    /// for its room less. The classes are ISO's: 9 outdoors, 5 in the filtered room.
    #[test]
    fn a_filtered_sealed_room_makes_good_chips_and_smog_makes_fewer() {
        let open = particles(None, 1.0, 0.0);
        let [smoggy, shut, clean, big] = [particles(None, 3.0, 0.0), particles(Some((64.0, 0.0)), 1.0, 0.0), particles(Some((64.0, 1.0)), 1.0, 0.0), particles(Some((256.0, 1.0)), 1.0, 0.0)];
        assert!(good(open) < 0.05 && good(smoggy) < good(open), "{} {}", good(open), good(smoggy));
        assert!(good(shut) > good(open) && good(shut) < 0.2, "{}", good(shut));
        assert!(good(clean) > 0.99 && good(big) < 0.5, "{} {}", good(clean), good(big));
        assert_eq!((iso(open).round(), iso(clean).round()), (9.0, 5.0));
        // a fire's smoke in the room spoils it
        assert!(good(particles(Some((64.0, 1.0)), 1.0, 1e-4)) < 0.9);
    }

    /// A tower sheds the heat of its water over the air's, boiling 1 unit for each `WATER_BOIL_J`, at most `TOWER_W`; none from water at the
    /// air's heat.
    #[test]
    fn what_is_short_of_a_whole_unit_is_carried() {
        let mut rest = 0.0;
        assert_eq!((0..10).map(|_| whole(&mut rest, 0.44)).sum::<i64>(), 4);
        assert_eq!((0..10).map(|_| whole(&mut rest, -0.44)).sum::<i64>(), -4);
        assert!(rest.abs() < 1.0);
    }

    #[test]
    fn a_cooling_tower_boils_off_what_it_sheds() {
        let (boiled, shed) = tower(8.0, 30.0, 20.0, 1.0);
        assert!((shed - 8.0 * WATER_J_K * 10.0).abs() < 1.0 && (boiled * WATER_BOIL_J - shed).abs() < 1.0);
        assert_eq!(tower(4096.0, 90.0, 20.0, 1.0).1, TOWER_W);
        assert_eq!(tower(256.0, 20.0, 20.0, 1.0), (0.0, 0.0));
        // (the latent heat: 1 kg boiled cools 54 kg by 10 K)
        assert!((WATER_BOIL_J / WATER_J_K - 539.2).abs() < 1.0);
    }
}
