//! The air and the rock read and worked ([draft]): the weather station's reading and its forecast, the geothermal well's draw on
//! the rock under it, the air liquefier's split of the planet's air and a cold liquid's boil-off. The numbers alone; the server keeps
//! their state (`server::instruments`) and a screen or the machine's own panel shows them (`power::Reading::panels`).
use crate::same::Same;
use crate::interior::{HEAT_PACE, LIGHT};
use crate::liquid::U;
use crate::sky::DAY;
use serde::{Deserialize, Serialize};

/// What a panel shows: a weather station's air, a geothermal well's rock and steam, an air liquefier's tanks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Panel {
    Station(Station),
    Well(Well),
    Liquefier(Liquefier),
    /// Mission control's ([draft], the satellites) and the space elevator's desk's: its sheets under each other.
    Space(Vec<Sheet>),
}

/// A titled list of lines on a panel, each with its tone (0 plain, 1 good, 2 heed, 3 bad); the title by its place in `SHEETS`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Sheet {
    pub title: u8,
    pub rows: Vec<(String, u8)>,
}
pub const SHEETS: [&str; 8] = ["Launch gantry", "In orbit", "Trips", "Space weather", "What a rocket can carry", "Orbit for the next satellite", "The elevator", "For the next stage"];

impl Panel {
    /// Whether a panel off the wire is one a server makes: every number finite.
    pub fn fits(&self) -> bool {
        let fin = |v: &[f32]| v.iter().all(|x| x.is_finite());
        match self {
            Panel::Station(s) => fin(&[s.temp, s.pa, s.trend.unwrap_or(0.0), s.wind[0], s.wind[1], s.rain, s.rain_hour, s.smog]),
            Panel::Well(w) => fin(&[w.rock, w.rest, w.heat, w.water, w.half_days.unwrap_or(0.0)]) && (0..=DEEPEST).contains(&w.depth),
            Panel::Space(s) => s.len() <= SHEETS.len() && s.iter().all(|s| (s.title as usize) < SHEETS.len() && s.rows.len() <= 40 && s.rows.iter().all(|r| r.0.len() <= 200 && r.1 <= 3)),
            Panel::Liquefier(l) => fin(&[l.share]) && l.tanks.iter().all(|&u| (0..=TANK).contains(&u)),
        }
    }
}

/// How deep a drill head bores at most, m (taste: 512 m in some 13 minutes).
pub const DEEPEST: i32 = 512;

/// A weather station's reading of the air grid at its place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Station {
    /// The air, C, and its pressure, Pa; the pressure's change over the last `TREND_S` (none until it has been there that long), Pa.
    pub temp: f32,
    pub pa: f32,
    pub trend: Option<f32>,
    /// The surface wind, east and north, m/s.
    pub wind: [f32; 2],
    /// Rain now, mm an hour, and what fell over the last game hour, mm.
    pub rain: f32,
    pub rain_hour: f32,
    /// The column's dust and smoke as an optical depth (`Air::tau`): 0 clear, 1 a thick haze.
    pub smog: f32,
    /// Lightning strikes within `STRIKES_M` over the last game hour ([draft], `lightning`).
    pub strikes: u32,
}

/// How far from a weather station its strike counter counts, m.
pub const STRIKES_M: f64 = 2000.0;

/// A game hour, s (a day is `sky::DAY`), and the span a barometer's trend is read over: three hours, as the weather services' tendency.
pub const HOUR: f64 = DAY / 24.0;
pub const TREND_S: f64 = 3.0 * HOUR;
/// A fall faster than this over `TREND_S` warns of rain, Pa (1 hPa in three hours: "falling", the Met Office's word for it).
pub const FALLING_PA: f32 = -100.0;
/// Seconds between a station's samples, and how many it keeps (the trend's span and one more).
pub const SAMPLE_S: f64 = HOUR / 5.0;
pub const SAMPLES: usize = (TREND_S / SAMPLE_S) as usize + 1;

impl Station {
    /// What the station forecasts: rain now, rain coming on a falling glass, fair on a rising one, else as it is.
    pub fn forecast(&self) -> &'static str {
        match self.trend {
            _ if self.rain > 0.5 => "Raining",
            None => "Reading the trend: three hours",
            Some(t) if t <= FALLING_PA => "Rain likely: the glass is falling",
            Some(t) if t >= -FALLING_PA => "Fair: the glass is rising",
            Some(_) => "Steady",
        }
    }
}

/// The pressure's change over the samples (oldest first, every `SAMPLE_S`), Pa, once they span `TREND_S`; and the rain that fell over the
/// last hour, mm, from the samples' rain in mm an hour.
pub fn trend(samples: &[(f32, f32)]) -> (Option<f32>, f32) {
    let span = (TREND_S / SAMPLE_S) as usize;
    let trend = samples.len().checked_sub(span + 1).map(|i| samples[samples.len() - 1].0 - samples[i].0);
    let hour = (HOUR / SAMPLE_S) as usize;
    // (the rate is mm a real hour of the world's seconds; a game hour is `HOUR` of them)
    let rain = samples.iter().rev().take(hour).map(|s| s.1 as f64 * SAMPLE_S / 3600.0).sum::<f64>();
    // (+ 0.0: a sum of no rain is -0.0, shown "-0.00")
    (trend, (rain.max(0.0) + 0.0) as f32)
}

/// A geothermal well's reading: how deep its bore is, its rock's heat now and before it was drawn on, C, the heat it draws, W,
/// the share of its steam its water lets it make, and the days until it gives half of what it gives now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Well {
    pub depth: i32,
    pub rock: f32,
    pub rest: f32,
    pub heat: f32,
    pub water: f32,
    pub half_days: Option<f32>,
}

/// Water boils in the well's exchanger at this, C; the rock at `FULL_AT` C or hotter gives it its full `FULL_W` (the steel boiler's
/// fire, ADR 0430: its steam turns the same engine), in between in proportion (an exchanger's flow goes as the difference).
pub const BOIL_C: f64 = 100.0;
pub const FULL_AT: f64 = 250.0;
pub const FULL_W: f64 = 300_000.0;
/// The side of the cube of rock a well draws from, m (taste: the rock within some 4 m of its bottom); the store keeps what each such
/// cube has lost (`server::instruments`).
pub const REACH: i32 = 8;

/// The heat a well whose rock is at `rock` C draws, W.
pub fn draw(rock: f64) -> f64 {
    (FULL_W * (rock - BOIL_C) / (FULL_AT - BOIL_C)).clamp(0.0, FULL_W)
}

/// The heat that warms the well's cube of rock a kelvin, J/K: its volume times rock's (data/thermal.toml), over the world's `LIGHT`
/// (ADR 0361: every block stores that many times less heat than real, so the heat of the world runs that much quicker).
pub fn rock_capacity() -> f64 {
    (REACH as f64).powi_same(3) * crate::thermal::THERMAL.of(crate::blocks::BLOCKS.id("stone")).1 / LIGHT
}

/// The rock of a cube at `rest` C that has lost `taken` J, C.
pub fn rock_now(rest: f64, taken: f64) -> f64 {
    rest - taken / rock_capacity()
}

/// The conductance from a worked cube of rock to the rock around it, W/K at the world's pace: a sphere of the cube's volume in rock
/// without end (4 pi k r), at the stone's conductivity (data/thermal.toml: basalt and granite's 2-3 W/(m K)), sped as every block's heat.
pub fn rock_conductance() -> f64 {
    let r = (3.0 * (REACH as f64).powi_same(3) / (4.0 * std::f64::consts::PI)).cbrt_same();
    4.0 * std::f64::consts::PI * crate::thermal::THERMAL.of(crate::blocks::BLOCKS.id("stone")).0 * r * HEAT_PACE
}

/// What a cube that had lost `taken` J still lacks after `secs` s of the rock around it warming it back.
pub fn recovered(taken: f64, secs: f64) -> f64 {
    taken * (-rock_conductance() * secs / rock_capacity()).exp_same()
}

/// Days until a well drawing `heat` W, on rock at `rock` C that rested at `rest` C, gives half of that: it keeps drawing what it
/// draws now while the rock allows (`draw`), and the rock around warms its cube back (`rock_conductance`). None when it draws
/// nothing, or when the warming back holds its rock where it still gives half or more for ever ("steady").
pub fn half_days(rest: f64, rock: f64, heat: f64) -> Option<f64> {
    if heat <= 0.0 {
        return None;
    }
    let (c, g) = (rock_capacity(), rock_conductance());
    // steady: where the warming back meets its draw, the rock still gives half or more
    let at = |t: f64| heat.min(draw(t));
    if at(rest - heat / g) >= heat / 2.0 {
        return None;
    }
    // else stepped an hour at a time (120 days at the most: past that it reads steady)
    let dt = DAY / 24.0;
    let (mut t, mut s) = (rock, 0.0);
    while s < 120.0 * DAY {
        if at(t) <= heat / 2.0 {
            return Some(s / DAY);
        }
        t += (g * (rest - t) - at(t)) * dt / c;
        s += dt;
    }
    None
}

/// An air liquefier's reading: the share of its power it gets, and what it holds of liquid nitrogen, oxygen and argon, units.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Liquefier {
    pub share: f32,
    pub tanks: [i64; 3],
}

/// The liquid air an air liquefier makes a minute at its full draw, m3 (a play amount, ADR 0490: about a hundred times what its
/// 20 kW would liquefy on the real Linde cycle, some 0.4 kWh a kilogram), and what each tank holds at most, units (four buckets).
pub const LIQUID_A_MIN: f64 = 0.2;
pub const TANK: i64 = 4 * U;
/// The gases it liquefies, in `bodies::GASES`' order (n2, o2, ar): its tanks' fluids. Carbon dioxide freezes out on its cold
/// end as dry ice and is let back into the air (shortcut: it is not taken).
pub const LIQUIDS: [&str; 3] = ["liquid nitrogen", "liquid oxygen", "liquid argon"];

/// `m3` of liquid air split by the air's mix (mole fractions, n2 o2 ar co2) into each liquid's m3 (densities `rho`, kg/m3): each gas's
/// moles as the air holds them, its liquid's volume by its molar mass over its density.
pub fn split(mix: [f64; 4], m3: f64, rho: [f64; 3]) -> [f64; 3] {
    let molar = crate::gas::SPECIES.map(|s| s.molar);
    // m3 of each liquid a mole of the air gives, and how many moles make `m3`
    let per: [f64; 3] = std::array::from_fn(|s| mix[s] * molar[s] / rho[s]);
    let all: f64 = per.iter().sum();
    if all <= 0.0 {
        return [0.0; 3];
    }
    per.map(|v| v / all * m3)
}

/// A bucket's heat leak, W a kelvin between the air and what it holds (real: a lidded steel pail), and a fridge's cabinet's, W
/// (real: a good one's).
pub const BUCKET_W_K: f64 = 2.0;
pub const FRIDGE_W: f64 = 50.0;

/// Units of a liquid boiled off in the `dt` s up to `t` by `watts` of real heat leaking in (`vaporise` J/kg, `density`
/// kg/m3), on the world's heat (`HEAT_PACE` x `LIGHT`: 300 times real): the whole units its running total passes in
/// that stretch; never more than `units`.
pub fn boiled(units: i64, watts: f64, t: f64, dt: f64, vaporise: f64, density: f64) -> i64 {
    let rate = watts.max(0.0) * HEAT_PACE / (vaporise / LIGHT) / density * U as f64;
    let n = (rate * t).floor() - (rate * (t - dt)).floor();
    (n as i64).clamp(0, units.max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A barometer's trend is the pressure over the last three hours; rain coming on a fall of 1 hPa, fair on a rise.
    #[test]
    fn a_falling_glass_warns_of_rain() {
        let rising: Vec<(f32, f32)> = (0..SAMPLES).map(|k| (100_000.0 + 20.0 * k as f32, 0.0)).collect();
        let falling: Vec<(f32, f32)> = (0..SAMPLES).map(|k| (100_000.0 - 20.0 * k as f32, 0.0)).collect();
        let (up, _) = trend(&rising);
        let (down, _) = trend(&falling);
        assert_eq!(up, Some(20.0 * (SAMPLES - 1) as f32));
        assert_eq!(down, Some(-20.0 * (SAMPLES - 1) as f32));
        assert_eq!(trend(&falling[..3]).0, None, "not three hours yet");
        let st = |trend, rain| Station { trend, rain, ..Default::default() };
        assert!(st(down, 0.0).forecast().starts_with("Rain likely"));
        assert!(st(up, 0.0).forecast().starts_with("Fair"));
        assert!(st(Some(-10.0), 0.0).forecast().starts_with("Steady"));
        assert!(st(down, 2.0).forecast().starts_with("Raining"));
        assert!(st(None, 0.0).forecast().starts_with("Reading"));
        // the rain over the last game hour: 5 samples of 12 mm a (real) hour, each a fifth of a game hour of 75 s, is 0.25 mm
        let wet: Vec<(f32, f32)> = (0..SAMPLES).map(|k| (100_000.0, if k + 5 >= SAMPLES { 12.0 } else { 0.0 })).collect();
        assert!((trend(&wet).1 - 12.0 * HOUR as f32 / 3600.0).abs() < 1e-4, "{}", trend(&wet).1);
    }

    /// A well draws nothing from rock under boiling, the steel boiler's fire from rock at 250 C or more; the rock it draws on cools by
    /// what it took over its heat capacity, so its heat fades: half in some days, and the heat taken is the rock's loss to the joule.
    #[test]
    fn a_rested_well_s_rock_warms_back_over_days() {
        let k = crate::thermal::THERMAL.of(crate::blocks::BLOCKS.id("stone")).0;
        assert!((1.5..4.0).contains(&k), "rock's conductivity {k} W/(m K)");
        let half = std::f64::consts::LN_2 * rock_capacity() / rock_conductance();
        assert!((5.0..60.0).contains(&(half / DAY as f64)), "half back in {} days", half / DAY as f64);
        assert!((recovered(1e9, half) - 0.5e9).abs() < 1e6 && recovered(1e9, 0.0) == 1e9 && recovered(0.0, 1e4) == 0.0);
        // a second at a time as a whole stretch
        let stepped = (0..3600).fold(1e9, |t, _| recovered(t, 1.0));
        assert!((stepped - recovered(1e9, 3600.0)).abs() < 1.0);
    }

    #[test]
    fn a_well_cools_its_rock_and_fades_over_days() {
        assert_eq!(draw(90.0), 0.0);
        assert_eq!(draw(400.0), FULL_W);
        assert!((draw(175.0) - FULL_W / 2.0).abs() < 1.0);
        // its full draw on rock at 220 C, a second at a time, the rock around warming it back: the heat taken is what the rock lost
        let (rest, mut taken) = (220.0, 0.0);
        let mut days = Vec::new();
        for s in 0..(12.0 * DAY) as usize {
            taken = recovered(taken, 1.0) + draw(rock_now(rest, taken));
            if s % DAY as usize == 0 {
                days.push(draw(rock_now(rest, taken)));
            }
        }
        assert!((rock_capacity() * (rest - rock_now(rest, taken)) - taken).abs() < 1e-3 * taken, "conserved");
        assert!(days.windows(2).all(|w| w[1] < w[0]), "fades every day: {days:?}");
        let half = half_days(220.0, 220.0, draw(220.0)).unwrap();
        assert!((2.0..10.0).contains(&half), "half in {half} days");
        // the half life holds against the stepped draw
        let k = half.round() as usize;
        assert!((days[k] / days[0] - 0.5).abs() < 0.08, "{} after {k} days", days[k] / days[0]);
        // drawing nothing it has none; a small draw the warming back outruns is steady
        assert_eq!(half_days(90.0, 90.0, 0.0), None);
        assert_eq!(half_days(220.0, 219.0, 2000.0), None, "steady");
        // part-way cooled to 150 C its 100 kW settles near 133 C, where the warming back meets its draw at 65 kW: steady, over half
        assert_eq!(half_days(220.0, 150.0, draw(150.0)), None, "steady");
        assert!(half_days(220.0, 190.0, draw(190.0)).is_some());
    }

    /// The liquefier splits the air by its mix: Terra's air is near four parts nitrogen to one oxygen and a little argon.
    #[test]
    fn liquid_air_splits_by_the_air_s_mix() {
        let mix = [0.7808, 0.2095, 0.0093, 0.0004];
        let rho = [808.0, 1141.0, 1395.0];
        let v = split(mix, 1.0, rho);
        assert!((v.iter().sum::<f64>() - 1.0).abs() < 1e-9, "{v:?}");
        assert!(v[0] > 3.0 * v[1] && v[1] > 10.0 * v[2] && v[2] > 0.0, "{v:?}");
        assert_eq!(split([1.0, 0.0, 0.0, 0.0], 1.0, rho), [1.0, 0.0, 0.0], "no argon where the air has none");
    }

    /// A bucket of liquid nitrogen in warm air boils away within a day or two; in a fridge it lasts several.
    #[test]
    fn a_cold_liquid_boils_off_by_its_heat_leak() {
        let (vap, rho) = (199_000.0, 808.0);
        let open = BUCKET_W_K * (20.0 + 195.8);
        let secs = |w: f64| {
            let (mut u, mut t) = (U, 0u64);
            while u > 0 && (t as f64) < 100.0 * DAY {
                t += 1;
                u -= boiled(u, w, t as f64, 1.0, vap, rho);
            }
            t as f64 / DAY
        };
        let (bucket, fridge) = (secs(open), secs(FRIDGE_W));
        assert!((0.3..2.0).contains(&bucket) && (3.0..20.0).contains(&fridge), "a bucket {bucket} days, a fridge's {fridge}");
        assert_eq!(boiled(10, 1e9, 7.0, 1.0, vap, rho), 10, "never more than it holds");
        // a time warp's minute boils a minute's worth, as sixty seconds do
        let one: i64 = (1..=60).map(|k| boiled(U, open, 600.0 + k as f64, 1.0, vap, rho)).sum();
        assert_eq!(boiled(U, open, 660.0, 60.0, vap, rho), one);
    }
}
