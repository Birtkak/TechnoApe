//! The sky's mechanics (ADR 0022): the planet's spin, the moon's orbit and the sun, as pure functions of the
//! world's time in seconds, the same on every machine. Orbits are circles on rails.
//!
//! The inertial frame is centred on the sun. The ecliptic is its xy plane: the planet circles the sun in it
//! once a year, and spins about its body +z, which leans TILT from the ecliptic's +z toward the sun's place at
//! a quarter year (ADR 0055, seasons): world time 0 is the northern spring equinox. The moon circles the planet. A body's pose maps its own frame (its grid at its nominal centre, as
//! `world::Body` has it) to the inertial frame.
use glam::{DMat3, DQuat, DVec3};
use std::f64::consts::TAU;

/// The solar day (ADR 0008): 30 minutes (ADR 0041; was 20).
pub const DAY: f64 = 1800.0;
/// From new moon to new moon.
pub const MONTH: f64 = 16.0 * DAY;
/// Once around the sun: the planet's orbit, which carries the sun along the ecliptic. Not a whole number of months, so the new
/// moons meet the eclipse seasons at different places each year.
pub const YEAR: f64 = 54.0 * DAY;
/// The moon's orbit against the ecliptic: 2 degrees, so about one total eclipse of the sun and one blood moon a
/// year come somewhere (the developer, ADR 0041; 40 degrees made them years apart once Luna moved out to 60 radii).
pub const INCLINATION: f64 = 2.0 * TAU / 360.0;
/// The sky repeats after this: 432 days are 27 months and 8 years, and the spin's sidereal turns are whole too.
/// The poses take the time modulo it, so a world billions of seconds old keeps its angles to the nanoradian.
/// YEAR, MONTH and PERIOD are the sky of the worlds before real gravity (`world::REAL`); from it, `Sky::real`.
pub const PERIOD: f64 = 432.0 * DAY;
/// The sky's repeat under real gravity (`world::REAL`): 432,000 days, so every period rounded to a whole fraction
/// of it (`period_in`) is within 0.5 % of Kepler's (the giant's 3,700-day year the longest), and a world's angles
/// still keep to the micrometre at the bodies' distances.
pub const REPEAT: f64 = 432_000.0 * DAY;
/// How much smaller the sun looks than the moon from the ground right under the moon: 5 %, as the Moon on a total
/// eclipse is 3 to 6 % bigger than the Sun, so totality lasts about 2 s on the 4 km Terra (ADR 0041; 0.995 gave 0.2 s).
pub const SUN_UNDER_MOON: f64 = 0.95;
/// The lean of the planet's spin axis from the ecliptic's pole: 25 degrees (the developer tried it over the design's 20 for stronger seasons, ADR 0060; worldgen.md;
/// an open taste call, ADR 0055). 0 is the sky before the seasons.
pub const TILT: f64 = 25.0 * TAU / 360.0;
/// How much warmer than its yearly mean a place is per unit of sin(latitude) sin(declination): 40 K makes the
/// 45-degree latitudes swing some 10 K either way of the mean over the year at TILT (ADR 0055, open to taste).
pub const SEASON_K: f64 = 40.0;
/// The day's warmest hour after local noon (the ground keeps warming while the sun still gives more than it
/// loses): 2 hours.
const WARMEST: f64 = 2.0 / 24.0 * TAU;
/// Where the planet's spin starts: the spawn (near body +y) has the sun 45 degrees up in the morning.
const SPIN0: f64 = -0.375 * TAU;
/// Where the moon starts on its orbit, from its ascending node: a first quarter in the evening sky.
const MOON0: f64 = 0.25 * TAU;

/// An orbit's period near `kepler` seconds that the sky still repeats after: PERIOD over a whole number, so
/// Luna's MONTH (PERIOD / 27) and the YEAR (PERIOD / 8) come back exactly.
pub fn period(kepler: f64) -> f64 {
    period_in(kepler, PERIOD)
}

/// `period` in a sky that repeats after `repeat` seconds.
pub fn period_in(kepler: f64, repeat: f64) -> f64 {
    repeat / (repeat / kepler).round().max(1.0)
}

/// The clock at the spawn (ADR 0023): world time 0 is 9 am there and a day is DAY seconds. The day (the
/// first is 1) and the hour, 0 to 24.
pub fn clock(t: f64) -> (u64, f64) {
    let h = 9.0 + 24.0 * t / DAY;
    ((h / 24.0).floor().max(0.0) as u64 + 1, h.rem_euclid(24.0))
}

/// The first world time from `t` on when the spawn's clock shows `hour`.
pub fn next_hour(t: f64, hour: f64) -> f64 {
    t + (hour - clock(t).1).rem_euclid(24.0) / 24.0 * DAY
}

/// The sky of one world: the sizes it needs from the world's bodies.
#[derive(Clone, Copy, Debug)]
pub struct Sky {
    pub planet_radius: f64,
    pub moon_radius: f64,
    /// The moon's orbit radius: its nominal centre's distance from the planet's (`world::World::new`).
    pub moon_orbit: f64,
    /// The planet's orbit around the sun.
    pub sun_dist: f64,
    /// The sun's radius: from the moon's size, so that a total eclipse is a perfect one (`Sky::new`).
    pub sun_radius: f64,
    /// The spin axis's lean, radians (`TILT`).
    pub tilt: f64,
    /// The home's year and its first moon's period (`world::Body::period`), seconds; the year a moon's period is
    /// reckoned against (`circle`: the home's YEAR before real gravity, a month from new moon to new moon;
    /// infinite from it, a sidereal period); the time after which the sky repeats.
    pub year: f64,
    pub month: f64,
    pub against: f64,
    pub repeat: f64,
    /// The sun's mass, kg: its row's density in `sun_radius` under real gravity; before it, the mass Kepler's law
    /// needs for the hand-set YEAR (`world::World::of_sources`).
    pub sun_mass: f64,
    /// The home's tide (`Tide`): the equilibrium rise its first moon and the sun raise, metres (`tide_rise`, from
    /// their masses and distances, `world::World::of_sources`; 0 until it sets them).
    pub tide_moon: f64,
    pub tide_sun: f64,
}

/// Where a body is and how it is turned at a moment: its frame to the inertial frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub centre: DVec3,
    pub rot: DQuat,
}

impl Pose {
    /// A point in the body's frame (relative to its nominal centre `nominal`) in the inertial frame.
    pub fn to_inertial(&self, nominal: DVec3, p: DVec3) -> DVec3 {
        self.centre + self.rot * (p - nominal)
    }
    pub fn from_inertial(&self, nominal: DVec3, p: DVec3) -> DVec3 {
        nominal + self.rot.inverse() * (p - self.centre)
    }
}

impl Sky {
    /// The sky of a planet and its moon, the moon `orbit` and the sun `sun` planet radii away, centre to centre.
    /// The sun's size follows (the developer's rule, ADR 0041): seen from the ground right under the moon at a
    /// new moon, the sun is SUN_UNDER_MOON of the moon's size, so every total eclipse just covers it.
    pub fn new(planet_radius: f64, moon_radius: f64, orbit: f64, sun: f64) -> Sky {
        let (moon_orbit, sun_dist) = (planet_radius * orbit, planet_radius * sun);
        assert!(moon_radius < moon_orbit - planet_radius, "the moon touches or holds the planet's ground");
        let moon_seen = (moon_radius / (moon_orbit - planet_radius)).asin();
        let sun_radius = (sun_dist - planet_radius) * (SUN_UNDER_MOON * moon_seen).sin();
        Sky { planet_radius, moon_radius, moon_orbit, sun_dist, sun_radius, tilt: TILT, year: YEAR, month: MONTH, against: YEAR, repeat: PERIOD, sun_mass: 0.0, tide_moon: 0.0, tide_sun: 0.0 }
    }
    /// This sky under real gravity (`world::REAL`): the home's `year` and its moon's sidereal `month` by Kepler's
    /// law (whole fractions of `REPEAT`).
    pub fn real(self, year: f64, month: f64) -> Sky {
        Sky { year, month, against: f64::INFINITY, repeat: REPEAT, ..self }
    }
    /// A sky that only turns the home (the bake's air, `bake::air`): a sun of no size `year` long.
    pub fn bare(tilt: f64, year: f64) -> Sky {
        Sky { planet_radius: 1.0, moon_radius: 0.0, moon_orbit: 0.0, sun_dist: 1.0, sun_radius: 0.0, tilt, year, month: MONTH, against: YEAR, repeat: if year == YEAR { PERIOD } else { REPEAT }, sun_mass: 0.0, tide_moon: 0.0, tide_sun: 0.0 }
    }
    /// The sun's centre: the inertial origin.
    pub fn sun(&self, _t: f64) -> DVec3 {
        DVec3::ZERO
    }
    /// The planet: on its circle around the sun once a year, spinning once a sidereal day.
    pub fn planet(&self, t: f64) -> Pose {
        let t = t.rem_euclid(self.repeat);
        let a = TAU * t / self.year;
        let spin = SPIN0 + TAU * t * (1.0 / DAY + 1.0 / self.year);
        // the axis leans toward +y, where the sun stands from the planet a quarter year on: the northern summer
        let rot = DQuat::from_rotation_z(spin);
        Pose { centre: -DVec3::new(a.cos(), a.sin(), 0.0) * self.sun_dist, rot: if self.tilt == 0.0 { rot } else { DQuat::from_rotation_x(-self.tilt) * rot } }
    }
    /// The direction to the sun in the planet's body frame (its +z the spin axis, north).
    pub fn sun_dir(&self, t: f64) -> DVec3 {
        let p = self.planet(t);
        p.rot.inverse() * (self.sun(t) - p.centre).normalize()
    }
    /// The sun's declination: its angle north of the planet's equator, radians; +tilt at the northern summer
    /// solstice (a quarter year after world time 0), -tilt at the winter one.
    pub fn declination(&self, t: f64) -> f64 {
        self.sun_dir(t).z.clamp(-1.0, 1.0).asin()
    }
    /// The sun's hour angle at the place `up` (body frame): 0 at its local noon, growing a turn a day, a
    /// quarter turn (PI / 2) at 18:00 local; -PI..PI.
    pub fn hour_angle(&self, t: f64, up: DVec3) -> f64 {
        let s = self.sun_dir(t);
        (s.x * up.y - s.y * up.x).atan2(s.x * up.x + s.y * up.y)
    }
    /// The moon: on its inclined circle once a sidereal month, the same face (its body -x) to the planet.
    pub fn moon(&self, t: f64) -> Pose {
        self.circle(self.planet(t).centre, self.moon_orbit, self.month, t)
    }
    /// A moon at `radius` around a parent whose centre is `around` now (0163-n-bodies): the moon's inclined
    /// circle once a sidereal `month` (a whole fraction of PERIOD, `period`), its body -x to the parent.
    pub fn circle(&self, around: DVec3, radius: f64, month: f64, t: f64) -> Pose {
        let t = t.rem_euclid(self.repeat);
        let u = MOON0 + TAU * t * (1.0 / month + 1.0 / self.against);
        let (s, c, si, ci) = (u.sin(), u.cos(), INCLINATION.sin(), INCLINATION.cos());
        let e1 = DVec3::new(c, s * ci, s * si);
        let e2 = DVec3::new(-s, c * ci, c * si);
        let rot = DQuat::from_mat3(&glam::DMat3::from_cols(e1, e2, e1.cross(e2)));
        Pose { centre: around + e1 * radius, rot }
    }
    /// A body that circles the sun and is not the home (0163-n-bodies, until real orbits): in the ecliptic at
    /// `dist`, once a `year` (`period`), starting where the home starts, turning on the ecliptic's pole once a
    /// sidereal `day` (seconds, a whole fraction of PERIOD; 0: never turning).
    pub fn round_sun(&self, dist: f64, year: f64, day: f64, t: f64) -> Pose {
        let t = t.rem_euclid(self.repeat);
        let a = TAU * t / year;
        let rot = if day > 0.0 { DQuat::from_rotation_z(TAU * t / day) } else { DQuat::IDENTITY };
        Pose { centre: -DVec3::new(a.cos(), a.sin(), 0.0) * dist, rot }
    }
    /// The share of the sun's disc the moon hides, seen from inertial point p: 0 none, 1 total.
    pub fn eclipse(&self, t: f64, p: DVec3) -> f64 {
        self.covered(t, p, self.moon(t).centre, self.moon_radius)
    }
    /// The share of the sun's disc a sphere at `c` of radius `r` hides, seen from inertial point p: the moon
    /// over the planet (`eclipse`), or the planet over the moon (a lunar eclipse, which dims the moonlight).
    pub fn covered(&self, t: f64, p: DVec3, c: DVec3, r: f64) -> f64 {
        let (s, m) = (self.sun(t) - p, c - p);
        let (rs, rm) = ((self.sun_radius / s.length()).asin(), (r / m.length()).min(1.0).asin());
        let d = s.cross(m).length().atan2(s.dot(m));
        if d >= rs + rm {
            return 0.0;
        }
        if d <= rm - rs {
            return 1.0;
        }
        if d <= rs - rm {
            return (rm / rs).powi(2);
        }
        // two discs in the small-angle plane: the lens they share
        let lens = |a: f64, b: f64| a * a * ((d * d + a * a - b * b) / (2.0 * d * a)).clamp(-1.0, 1.0).acos();
        let k = ((-d + rs + rm) * (d + rs - rm) * (d - rs + rm) * (d + rs + rm)).max(0.0).sqrt() * 0.5;
        ((lens(rs, rm) + lens(rm, rs) - k) / (std::f64::consts::PI * rs * rs)).clamp(0.0, 1.0)
    }
}

/// The equilibrium tide a raiser of `raiser` kg at `dist` m raises on a body of `mass` kg and `radius` m, metres
/// (ADR 0180; `prototypes/tide-force`): h = (M_k / M) (R / d)^3 R, the bulge under the raiser standing 1.5 h over
/// the ring 90 degrees off it. The general term every body with a sea sums over its raisers under real gravity.
pub fn tide_rise(raiser: f64, mass: f64, radius: f64, dist: f64) -> f64 {
    raiser / mass * (radius / dist).powi(3) * radius
}

/// The sea's tide at one moment (ADR 0067): Luna's and the sun's directions in the planet's body frame and the
/// level that keeps the ocean's volume. `at` is a dozen multiplications, so the physics, the water and the
/// shader (`vs_sea`, its port) all ask it per place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tide {
    pub luna: DVec3,
    pub sun: DVec3,
    /// Metres everywhere: minus the bulges' mean over the ocean, so the sea moves water and makes none.
    pub base: f64,
    /// Luna's and the sun's rise, metres (`Sky::tide_moon`, `tide_sun`).
    pub h_luna: f64,
    pub h_sun: f64,
}

impl Tide {
    /// No tide: the sea at its mean everywhere.
    pub const NONE: Tide = Tide { luna: DVec3::ZERO, sun: DVec3::ZERO, base: 0.0, h_luna: 0.0, h_sun: 0.0 };
    /// The sea's height over its mean, metres, at body-frame direction `up` (a unit vector): the classic bulge
    /// (3 cos^2 a - 1) / 2 under and opposite Luna and the sun; its -1/2 is in `base`, with the ocean's.
    pub fn at(&self, up: DVec3) -> f64 {
        let (l, s) = (up.dot(self.luna), up.dot(self.sun));
        1.5 * (self.h_luna * l * l + self.h_sun * s * s) + self.base
    }
}

impl Sky {
    /// The direction to the moon in the planet's body frame.
    pub fn moon_dir(&self, t: f64) -> DVec3 {
        let p = self.planet(t);
        p.rot.inverse() * (self.moon(t).centre - p.centre).normalize()
    }
    /// The tide at world time t over an ocean whose area's second moment is `ocean` (the mean of d d^T over
    /// the sea's directions d, trace 1; a third of the identity for a sea all around): its mean over the ocean is
    /// then exactly 0, so the rise under Luna is water from the low ring, not water made.
    pub fn tide(&self, t: f64, ocean: &DMat3) -> Tide {
        let (luna, sun) = (self.moon_dir(t), self.sun_dir(t));
        let (h_luna, h_sun) = (self.tide_moon, self.tide_sun);
        let base = -1.5 * (h_luna * luna.dot(*ocean * luna) + h_sun * sun.dot(*ocean * sun));
        Tide { luna, sun, base, h_luna, h_sun }
    }
}

/// How long the sun's centre stays up in a day at latitude `lat` when its declination is `decl` (radians):
/// seconds, 0 to DAY; DAY / 2 on the equator or at an equinox.
pub fn day_length(lat: f64, decl: f64) -> f64 {
    (-lat.tan() * decl.tan()).clamp(-1.0, 1.0).acos() / std::f64::consts::PI * DAY
}

/// The season names `/time set` takes: 0 the northern spring equinox, 1 its summer solstice, 2 autumn, 3 winter.
pub fn season(name: &str) -> Option<u32> {
    SEASONS.iter().position(|&n| n == name).map(|q| q as u32)
}
pub const SEASONS: [&str; 4] = ["spring", "summer", "autumn", "winter"];

/// The season's name where the home's body-frame up is `up` at world time t (`season_at`'s quarter); "no season"
/// within 10 degrees of the equator, where `season_at` gives none.
pub fn season_name(up: DVec3, t: f64, year: f64) -> &'static str {
    match season_at(up, t, year) {
        (_, s) if s <= 0.0 => "no season",
        (q, _) => SEASONS[q as usize % 4],
    }
}

/// The first world time from `t` on, whole days later so the clock shows the same hour, nearest the start of
/// season `q` (`season`) of a `year` (`Sky::year`): within half a day of it, as a year is not a whole number of
/// quarter days.
pub fn next_season(t: f64, q: u32, year: f64) -> f64 {
    let ahead = (q as f64 / 4.0 * year - t).rem_euclid(year);
    let days = (ahead / DAY).round();
    // a round up to a whole year: the season's start is under half a day behind, so stay
    t + if days * DAY >= year { 0.0 } else { days * DAY }
}

/// The season a block's look takes (docs/design/seasonal-looks.md) where the planet's body-frame up is `up`, at
/// world time t: the year's phase in quarter turns, 0..4 (0 spring, 1 summer, 2 autumn, 3 winter; the south
/// half a year on), and how much of a season the place has, 0 near the equator to 1 from the mid latitudes on
/// (a smooth step from 10 to 35 degrees, taken on the latitude's sine). shader.wgsl `season` is its port.
/// shortcut: latitude stands in for the climate and the sun for the temperature that trails it; upgrade to the
/// baked climate's summer-to-winter swing and a fixed lag when a warm coast turning with a cold peak looks wrong.
pub fn season_at(up: DVec3, t: f64, year: f64) -> (f64, f64) {
    let s = ((up.z.abs() - SEASON_FROM) / (SEASON_FULL - SEASON_FROM)).clamp(0.0, 1.0);
    ((t / year * 4.0 + if up.z < 0.0 { 2.0 } else { 0.0 }).rem_euclid(4.0), s * s * (3.0 - 2.0 * s))
}
/// The sines of the latitudes where a look's seasons begin (10 degrees) and are whole (35).
const SEASON_FROM: f64 = 0.1736;
const SEASON_FULL: f64 = 0.5736;
/// A stagger of `days` (a block row's, `blocks::Def::stagger`) in the look table's unit: 1/1024 quarter turn of
/// a `year`.
pub fn stagger_units(days: f32, year: f64) -> u32 {
    (days as f64 * DAY / (year / 4.0) * 1024.0).round() as u32
}

/// The depth of the sea's mixed layer, m, the water the year's sunlight warms and cools (the real one's 20 to 100 m),
/// and its heat capacity a cubic metre, J/(m^3 K) (sea water's 1025 kg/m3 at 3990 J/(kg K)).
const MIXED_M: f64 = 50.0;
const SEA_RHO_C: f64 = 1025.0 * 3990.0;

/// How long the season's temperature trails the sun at a place whose share of open water is `sea` (0 land to 1
/// sea), seconds of a `year` (ADR 0248, the developer's "derived per place"): the phase of a column's answer to the
/// year's sunlight, arg(B + sea i w C + (1 - sea) e sqrt(i w)) / w, with w the year's frequency, B the air model's
/// outgoing heat a kelvin (`bake::air::Params::olr_b`), C the sea's mixed layer and e the rock's effusivity (its
/// conduction into the ground, the year's skin), all on the world's heat (`interior::HEAT_PACE` on the flows,
/// `LIGHT` under the stored heat). On the standard year: 12.7 days at sea, 1.3 inland.
pub fn season_lag(sea: f64, year: f64) -> f64 {
    use crate::interior::{HEAT_PACE, LIGHT};
    let w = TAU / year;
    let b = crate::bake::air::Params::default().olr_b as f64 * HEAT_PACE;
    let (c, e) = (MIXED_M * SEA_RHO_C / LIGHT, crate::liquid::effusivity());
    let sea = sea.clamp(0.0, 1.0);
    let ground = (1.0 - sea) * e * (w / 2.0).sqrt();
    (sea * w * c + ground).atan2(b + ground) / w
}

/// The air's temperature at the ground, C: the place's yearly mean `mean` and its day's swing `swing` (K,
/// warmest to coldest) from the baked climate, with the season (latitude `lat` and the sun's declination
/// `decl`, radians: the sun's `season_lag` ago, which the caller takes) and the hour (the sun's hour angle `hour`,
/// `Sky::hour_angle`) on top.
/// shortcut: no live air (W3's air grid in play will replace the season and day terms with its own surface layer);
/// the season's swing is `SEASON_K` everywhere, though the same answer damps it at sea (B / |B + i w C|, to a tenth).
pub fn temperature(mean: f64, swing: f64, lat: f64, decl: f64, hour: f64) -> f64 {
    mean + SEASON_K * lat.sin() * decl.sin() + swing / 2.0 * (hour - WARMEST).cos()
}

/// A biome's yearly mean temperature, C, and its day's swing, K: the middle of the band the bake chose it by
/// (`bake::life::LifeParams`' bounds) and a swing by how dry and how wet it is, in the bake's order ICE .. REEF.
/// shortcut: the baked map keeps the biome, not the climate it came from; when `bake::Map` keeps `life::Life`'s
/// `temp` and `swing` per cell (a bake format change), the F3 overlay reads those instead.
/// `biome_climate` reads it; ADR 0325's later biomes come from maps that keep their climate, so they take a neighbour's.
pub const BIOME_CLIMATE: [(f64, f64); 15] = [
    (-20.0, 6.0), (-10.0, 8.0), (0.0, 8.0), (10.0, 8.0), (12.0, 10.0), (18.0, 14.0), (24.0, 18.0), (24.0, 12.0),
    (26.0, 6.0), (12.0, 6.0), (-3.0, 10.0), (18.0, 6.0), (15.0, 2.0), (8.0, 1.0), (26.0, 2.0),
];

/// `BIOME_CLIMATE` of any biome: a later one (ADR 0325) the band it lies in, another body's kind a temperate one.
pub fn biome_climate(b: u8) -> (f64, f64) {
    use crate::bake::life::*;
    match b {
        0..=14 => BIOME_CLIMATE[b as usize],
        BOG | FOREST_TUNDRA => (-2.0, 8.0),
        STEPPE => (2.0, 14.0),
        SWAMP | MANGROVE | DRY_FOREST => (25.0, 8.0),
        TEMPERATE_RAIN | SALT_MARSH | MONTANE => (10.0, 6.0),
        OASIS => (24.0, 14.0),
        _ => (10.0, 8.0),
    }
}

/// The auroral oval round each spin pole (0164-magnetic-field): its colatitude from the pole, radians, and its
/// brightness, 0 for none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aurora {
    pub colat: f64,
    pub bright: f64,
}

/// The oval's colatitude at Terra's field: 20 degrees, so 70 degrees latitude.
pub const AURORA_COLAT: f64 = 20.0 * TAU / 360.0;
/// Under this field there is no aurora (Luna's is about 0.012).
pub const AURORA_MIN: f64 = 0.02;

/// The oval at a field (`World::field`, 1 Terra's at the start). A dipole's field line from colatitude θ reaches
/// out L radii with sin²θ = 1 / L, and the oval lies where the lines reach the edge of the field's bubble; the
/// bubble's size is taken as the field (exaggerated from the real cube root, so a drained core shows): sin²θ =
/// sin²(20°) / field, at most the equator, where the two ovals meet. 70° latitude at 1, 57° at 0.4, 40° at 0.2,
/// the equator under 0.117. Brightness the root of the field over AURORA_MIN: 1 at 1, 0 at and under AURORA_MIN.
pub fn aurora(field: f64) -> Aurora {
    let s2 = (AURORA_COLAT.sin().powi(2) / field.max(1e-9)).min(1.0);
    let bright = ((field - AURORA_MIN).max(0.0) / (1.0 - AURORA_MIN)).sqrt();
    Aurora { colat: s2.sqrt().asin(), bright }
}

/// A point's brightness at the light `POINT_F0` (the giant at opposition from Terra, about 5.5e-10 of the
/// sky), in the stars' units (their brightest layer reaches 4.2), and the most a point is.
pub const POINT_K: f64 = 5.0;
pub const POINT_F0: f64 = 5.0e-10;
pub const POINT_MAX: f64 = 8.0;
/// A body's disc takes over from its point between these many pixels across (`disc_share`).
pub const HAND_LO: f64 = 1.5;
pub const HAND_HI: f64 = 4.0;

/// A far body seen as a point of light (step 6a): how bright, 0 for none. `radius` and `dist` in metres, `sun`
/// the home's distance from the sun over the body's (its light falls with the square of it), `phase` the cosine
/// of the angle at the body between the sun and the eye (1 full, -1 new), `px` a pixel's width as an angle and
/// `dark` how dark the sky is here (1 night, 0 day: the stars' own, shader_sky_fx.wgsl `stars`). The light it
/// sends is the share of its disc that is lit, times its solid angle and its sunlight; seen as the stars are, the
/// 0.4th power of that (a magnitude's step is a fixed ratio), `POINT_K` at `POINT_F0`. It hands over to the disc as
/// the disc grows from `HAND_LO` to `HAND_HI` pixels across (`disc_share`), so no frame jumps.
pub fn point_light(radius: f64, dist: f64, sun: f64, phase: f64, px: f64, dark: f64) -> f64 {
    let lit = ((1.0 + phase.clamp(-1.0, 1.0)) * 0.5).max(0.0);
    let flux = (radius / dist).powi(2) * lit * sun * sun;
    (POINT_K * (flux / POINT_F0).powf(0.4)).min(POINT_MAX) * (1.0 - disc_share(radius, dist, px)) * dark.clamp(0.0, 1.0)
}

/// How much of a body is drawn as its disc rather than its point (`point_light`): 0 under `HAND_LO` pixels
/// across, 1 over `HAND_HI`, smooth between.
pub fn disc_share(radius: f64, dist: f64, px: f64) -> f64 {
    let x = ((2.0 * radius / dist / px - HAND_LO) / (HAND_HI - HAND_LO)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Whether the sight line from `eye` to `at` passes through any of `balls` (centre, radius) nearer than `at`:
/// a far body under the horizon (its own body's, or another's in the way) shows no point.
pub fn hidden(eye: DVec3, at: DVec3, balls: &[(DVec3, f64)]) -> bool {
    let (v, far) = ((at - eye).normalize_or_zero(), (at - eye).length());
    balls.iter().any(|&(c, r)| {
        let along = (c - eye).dot(v);
        along > 0.0 && along < far && (c - eye).length_squared() - along * along < r * r
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The season trails the sun by what holds the place's heat (ADR 0248): the sea's mixed layer nearly a quarter
    /// turn of the year (12 to 13 of its 54 days), the rock's conduction a day or two, a coast between, and the
    /// warmest day at sea that long after the solstice.
    #[test]
    fn the_season_trails_the_sun_by_what_holds_its_heat() {
        let days = |sea: f64| season_lag(sea, YEAR) / DAY;
        eprintln!("lag, days: sea {:.2}, coast {:.2}, land {:.2}", days(1.0), days(0.5), days(0.0));
        assert!((12.0..13.5).contains(&days(1.0)) && (1.0..2.0).contains(&days(0.0)), "sea {} land {}", days(1.0), days(0.0));
        let coast: Vec<f64> = (0..=10).map(|k| days(k as f64 / 10.0)).collect();
        assert!(coast.windows(2).all(|w| w[0] < w[1]), "{coast:?}");
        let s = sky();
        let at = |t: f64| temperature(10.0, 0.0, 45f64.to_radians(), s.declination(t - season_lag(1.0, s.year)), 0.0);
        let warmest = (0..5400).map(|k| k as f64 * s.year / 5400.0).max_by(|&x, &y| at(x).total_cmp(&at(y))).unwrap();
        assert!(((warmest - s.year / 4.0) / DAY - days(1.0)).abs() < 0.2, "the warmest day {} days after the solstice", (warmest - s.year / 4.0) / DAY);
    }

    /// Step 6a's points: brighter as a body grows, nears, or shows more of its lit face; none by day or under the
    /// horizon; handed over to its disc without a jump; the planets among the brightest lights of Terra's night.
    #[test]
    fn a_far_body_is_a_point_by_its_size_distance_and_phase() {
        let px = 1.0e-3;
        let at = |r: f64, d: f64, ph: f64| point_light(r, d, 1.0, ph, px, 1.0);
        // monotonic while it is a point (its disc under a pixel) and under POINT_MAX
        let rs = [100.0, 300.0, 1000.0, 3000.0];
        assert!(rs.windows(2).all(|w| at(w[0], 1.0e9, 1.0) < at(w[1], 1.0e9, 1.0)), "with size");
        let ds = [1.0e8, 3.0e8, 1.0e9, 3.0e9];
        assert!(ds.windows(2).all(|w| at(2000.0, w[0], 1.0) > at(2000.0, w[1], 1.0)), "with distance");
        let ph = [-0.9, -0.3, 0.0, 0.5, 1.0];
        assert!(ph.windows(2).all(|w| at(2000.0, 1.0e8, w[0]) < at(2000.0, 1.0e8, w[1])), "with phase");
        assert!(point_light(2000.0, 1.0e8, 0.2, 1.0, px, 1.0) < at(2000.0, 1.0e8, 1.0), "farther from the sun, dimmer");
        assert_eq!(at(2000.0, 1.0e8, -1.0), 0.0, "new: nothing lit");
        assert_eq!(point_light(2000.0, 1.0e8, 1.0, 1.0, px, 0.0), 0.0, "by day");
        // handed over: nothing once the disc is HAND_HI across, and no step on the way there
        assert_eq!(at(3.0, 1.0, 1.0), 0.0);
        let (mut last, mut d) = (at(1.0, 1.0e7, 1.0), 1.0e7);
        while d > 1.0e3 {
            d *= 0.99;
            let now = at(1.0, d, 1.0);
            assert!((now - last).abs() < 0.2, "at {d} m: {now} after {last}");
            last = now;
        }
        for k in 0..100 {
            let r = 10.0 + k as f64 * 40.0;
            let s = disc_share(r, 1.0e6, px);
            assert!((0.0..=1.0).contains(&s) && (s == 0.0) == (2.0 * r / 1.0e6 / px <= HAND_LO), "{r}: {s}");
        }
        assert_eq!((disc_share(1.0, 1.0e7, px), disc_share(1.0e5, 1.0e7, px)), (0.0, 1.0));
        // the night sky of Terra (the 4 km planet, 1 AU some 1.0e8 m): the giant at opposition, 4 AU off, and
        // Mars at opposition among the brightest stars (shader_sky_fx.wgsl's brightest layer reaches 4.2)
        let au = 23500.0 * 4245.4;
        let jupiter = point_light(46_700.0, 4.0 * au, 0.2, 1.0, px, 1.0);
        let mars = point_light(2295.0, 0.5 * au, 1.0 / 1.5, 1.0, px, 1.0);
        let far_mars = point_light(2295.0, 2.5 * au, 1.0 / 1.5, 1.0, px, 1.0);
        assert!((4.0..8.0).contains(&jupiter) && (4.0..8.0).contains(&mars) && (1.0..4.0).contains(&far_mars), "{jupiter} {mars} {far_mars}");
        assert!(at(1.0e9, 1.0, 1.0) <= POINT_MAX);
    }

    #[test]
    fn a_point_under_the_horizon_is_hidden() {
        let ball = [(DVec3::ZERO, 100.0)];
        let eye = DVec3::new(0.0, 101.0, 0.0);
        assert!(!hidden(eye, DVec3::new(0.0, 1.0e6, 0.0), &ball), "overhead");
        assert!(hidden(eye, DVec3::new(0.0, -1.0e6, 0.0), &ball), "under the feet");
        assert!(!hidden(eye, DVec3::new(1.0e6, 120.0, 0.0), &ball), "over the horizon");
        // (from a metre up on a ball of 100 m the horizon dips 0.14 radians)
        assert!(!hidden(eye, DVec3::new(1.0e6, -1.0e5, 0.0), &ball), "just over it");
        assert!(hidden(eye, DVec3::new(1.0e6, -2.0e5, 0.0), &ball), "under it");
        assert!(!hidden(eye, DVec3::new(0.0, 50.5, 0.0) * 1.0, &[(DVec3::new(0.0, -1.0e6, 0.0), 10.0)]), "a ball past it");
    }

    #[test]
    fn the_oval_widens_and_dims_as_the_field_falls() {
        let lat = |f: f64| 90.0 - aurora(f).colat.to_degrees();
        let a = aurora(1.0);
        assert!((65.0..=75.0).contains(&lat(1.0)) && a.bright == 1.0, "{a:?}");
        let fields = [1.0, 0.8, 0.6, 0.4, 0.3, 0.2, 0.15];
        for w in fields.windows(2) {
            let (hi, lo) = (aurora(w[0]), aurora(w[1]));
            assert!(lo.colat > hi.colat && lo.bright < hi.bright && lo.bright > 0.0, "{} {hi:?} -> {} {lo:?}", w[0], w[1]);
        }
        // toward the equator, never past it: the two ovals meet there
        assert!(lat(0.4) < 62.0 && lat(0.2) < 45.0 && aurora(0.05).colat <= std::f64::consts::FRAC_PI_2, "{} {}", lat(0.4), lat(0.2));
        assert_eq!(aurora(0.0).bright, 0.0, "none without a field");
        assert_eq!(aurora(0.0119).bright, 0.0, "none on Luna");
        assert!(aurora(2.0).colat < a.colat && aurora(2.0).bright >= 1.0, "a stronger field: smaller and brighter");
    }

    fn sky() -> Sky {
        // the standard planet (ADR 0021) and the moon of `World::new`, by data/bodies.toml's rule, with a test tide a
        // thousand times Terra's derived one, so its shape can be measured: a metre at springs, the sun's a third
        Sky { tide_moon: TIDE_LUNA, tide_sun: TIDE_LUNA / 3.0, ..Sky::new(4244.0, 4244.0 / 3.7, 60.0, 23500.0) }
    }
    /// The test tide's Luna rise, metres, and the highest it stands over the mean anywhere.
    const TIDE_LUNA: f64 = 0.5;
    const TIDE_HIGH: f64 = 1.0;

    /// The sun and the moon from the planet's centre.
    fn sun(s: &Sky, t: f64) -> DVec3 {
        s.sun(t) - s.planet(t).centre
    }
    fn moon(s: &Sky, t: f64) -> DVec3 {
        s.moon(t).centre - s.planet(t).centre
    }

    /// The sun's height over a point fixed on the planet (body frame direction `up`).
    fn elevation(s: &Sky, t: f64, up: DVec3) -> f64 {
        let u = s.planet(t).rot * up;
        (u.dot(sun(&s, t).normalize())).asin().to_degrees()
    }

    #[test]
    fn a_day_is_thirty_minutes_and_starts_in_the_morning() {
        // the developer, 2026-11-11 (ADR 0041): 30 minutes, was 20
        assert_eq!(DAY, 1800.0);
        let s = sky();
        let e0 = elevation(&s, 0.0, DVec3::Y);
        assert!((e0 - 45.0).abs() < 0.5, "{e0}");
        assert!(elevation(&s, 1.0, DVec3::Y) > e0, "the sun rises");
        // a day later the same, but for the season's drift (the declination moves up to 2.3 degrees a day)
        assert!((elevation(&s, DAY, DVec3::Y) - e0).abs() < 2.5);
        let flat = Sky { tilt: 0.0, ..s };
        assert!((elevation(&flat, DAY, DVec3::Y) - elevation(&flat, 0.0, DVec3::Y)).abs() < 0.01);
        assert!(elevation(&s, DAY / 2.0, DVec3::Y) < -40.0, "night half a day later");
    }

    #[test]
    fn the_moon_keeps_its_face_and_its_orbit() {
        let s = sky();
        for t in [0.0, 1234.0, 5000.0] {
            let (m, c) = (s.moon(t), moon(&s, t));
            // its body -x looks at the planet
            assert!((m.rot * -DVec3::X).dot(-c.normalize()) > 0.999_999);
            assert!((c.length() - s.moon_orbit).abs() < 1e-6);
        }
    }

    #[test]
    fn eclipses_come_sometimes_and_some_are_total() {
        let s = sky();
        // over 10 years (30 new moons), each new moon: does the moon's penumbra touch the planet?
        let (mut solar, mut lunar, mut total, mut moons) = (0, 0, 0, 0);
        let mut t = 0.0;
        while t < 10.0 * YEAR {
            // the moment of new moon: the least sun-moon angle within this month
            let best = |from: f64, sign: f64| {
                let mut b = (f64::MAX, from);
                let mut x = from;
                while x < from + MONTH {
                    let a = (sun(&s, x).normalize() * sign).angle_between(moon(&s, x).normalize());
                    if a < b.0 {
                        b = (a, x);
                    }
                    x += 20.0;
                }
                b
            };
            let (_, tn) = best(t, 1.0);
            let (sn, mn) = (sun(&s, tn), moon(&s, tn));
            // the moon's distance from the sun-planet line, against the penumbra's reach
            let off = (mn - sn.normalize() * mn.dot(sn.normalize())).length();
            let reach = s.planet_radius + s.moon_radius + mn.length() * (s.sun_radius / s.sun_dist);
            if off < reach {
                solar += 1;
                // the centre of the shadow on the ground, if it falls on the planet: total there?
                let d = (mn - sn).normalize();
                let b = mn.dot(d);
                let disc = b * b - (mn.length_squared() - s.planet_radius.powi(2));
                if disc > 0.0 {
                    let p = mn + d * (-b - disc.sqrt());
                    if s.eclipse(tn, p + s.planet(tn).centre) > 0.999 {
                        total += 1;
                    }
                }
            }
            let (_, tf) = best(t, -1.0);
            let (sf, mf) = (sun(&s, tf), moon(&s, tf));
            if (mf - sf.normalize() * mf.dot(sf.normalize())).length() < s.planet_radius + s.moon_radius {
                lunar += 1;
            }
            moons += 1;
            t += MONTH;
        }
        eprintln!("{moons} new moons: {solar} solar eclipses ({total} total somewhere), {lunar} lunar");
        assert!((moons / 5..=moons * 3 / 5).contains(&solar), "{solar} of {moons}");
        assert!((moons / 5..=moons * 3 / 5).contains(&lunar), "{lunar} of {moons}");
        assert!(total > 0, "no total eclipse in 10 years");
    }

    /// Bug 2026-11-11_13-17-26 (ADR 0037): a blood moon, the moon in the planet's shadow, is an event: over
    /// the sky's whole period (8 years) it comes about once a year (ADR 0041: Luna's tilt is 2 degrees), each
    /// a few minutes long, as the Moon's are a few hours of a month.
    #[test]
    fn a_blood_moon_is_rare() {
        let s = sky();
        let (mut dark_s, mut runs, mut was) = (0.0, 0, false);
        let mut t = 0.0;
        while t < PERIOD {
            let dark = s.covered(t, s.moon(t).centre, s.planet(t).centre, s.planet_radius) > 0.5;
            (dark_s, runs, was) = (dark_s + 10.0 * dark as i32 as f64, runs + (dark && !was) as i32, dark);
            t += 10.0;
        }
        let years = PERIOD / YEAR;
        eprintln!("{years} years: {runs} blood moons, {dark_s} s in all");
        assert!(runs as f64 >= years / 2.0 && runs as f64 <= years * 3.0, "{runs} in {years} years");
        let each = dark_s / runs as f64;
        assert!(each > 30.0 && each < DAY / 4.0, "{dark_s} s in {runs}");
    }

    #[test]
    fn the_spawn_clock_has_the_sun_overhead_at_noon() {
        assert_eq!(clock(0.0), (1, 9.0));
        assert_eq!(clock(DAY), (2, 9.0));
        let noon = next_hour(0.0, 12.0);
        assert!((noon - DAY / 8.0).abs() < 1e-9 && next_hour(noon, 12.0) == noon);
        assert!((clock(next_hour(noon, 6.5)).1 - 6.5).abs() < 1e-9 && next_hour(noon, 6.5) > noon);
        // the spawn is near the planet's body +y, on the equator: the sun straight up at noon, down at midnight
        let s = sky();
        let height = |t: f64| {
            let p = s.planet(t);
            (p.rot * DVec3::Y).dot((s.sun(t) - p.centre).normalize())
        };
        assert!(height(noon) > 0.99, "{}", height(noon));
        assert!(height(next_hour(0.0, 0.0)) < -0.99);
        assert!(height(next_hour(0.0, 6.0)).abs() < 0.02 && height(next_hour(0.0, 18.0)).abs() < 0.02);
    }

    #[test]
    fn eclipse_shares() {
        let s = sky();
        let t = 0.0;
        // straight behind the moon, as seen from the sun: total; far to the side: none
        let (sn, mn) = (sun(&s, t), moon(&s, t));
        // behind, as far as the ground: the sun just fits behind the moon (ADR 0041), so totality is a few
        // metres wide there, and the partial shadow about the moon's diameter
        let behind = mn + (mn - sn).normalize() * (s.moon_orbit - s.planet_radius);
        assert_eq!(s.eclipse(t, behind + s.planet(t).centre), 1.0);
        assert_eq!(s.eclipse(t, mn + DVec3::Z * 5000.0 - sn.normalize() * 1000.0 + s.planet(t).centre), 0.0);
        // a little off the centre line: partial, and less the farther off
        let side = (mn - sn).normalize().any_orthonormal_vector();
        let at = |x: f64| s.eclipse(t, behind + side * x * s.moon_radius + s.planet(t).centre);
        let (a, b) = (at(0.3), at(1.3));
        assert!(a > b && b > 0.0 && a < 1.0 && at(2.2) == 0.0, "{a} {b}");
    }

    #[test]
    fn the_sky_repeats_and_an_old_world_keeps_its_precision() {
        // the developer's world was 2.4e11 s old (bug 2026-11-10_19-46-22): the same sky as at 1234.5 s, exactly
        let s = sky();
        let (t, old) = (1234.5, 1234.5 + 462_000.0 * PERIOD);
        for (a, b) in [(s.planet(t), s.planet(old)), (s.moon(t), s.moon(old))] {
            assert!(a.centre.distance(b.centre) < 1e-6 && (a.rot - b.rot).length() < 1e-12, "{a:?} {b:?}");
        }
        // and the period is the sky's own: without the wrap it agrees to the float's grain
        let p = |t: f64| (TAU * t / YEAR, TAU * t * (1.0 / DAY + 1.0 / YEAR), TAU * t * (1.0 / MONTH + 1.0 / YEAR));
        for x in [p(PERIOD).0, p(PERIOD).1, p(PERIOD).2] {
            assert!((x / TAU - (x / TAU).round()).abs() < 1e-9, "{}", x / TAU);
        }
    }

    #[test]
    fn the_planet_circles_the_sun_once_a_year() {
        let s = sky();
        for t in [0.0, 777.0, YEAR / 3.0] {
            assert!((s.planet(t).centre.length() - s.sun_dist).abs() < 1e-6);
        }
        assert!(s.planet(YEAR).centre.distance(s.planet(0.0).centre) < 1e-6);
        assert!(s.planet(YEAR / 2.0).centre.distance(-s.planet(0.0).centre) < 1e-6);
    }

    #[test]
    fn the_planet_hides_the_sun_from_the_moon_behind_it() {
        let s = sky();
        let t = 300.0;
        let (sun, p) = (s.sun(t), s.planet(t).centre);
        let away = (p - sun).normalize();
        assert_eq!(s.covered(t, p + away * s.moon_orbit, p, s.planet_radius), 1.0);
        let side = away.cross(DVec3::Z).normalize();
        assert_eq!(s.covered(t, p + side * s.moon_orbit, p, s.planet_radius), 0.0);
    }

    /// The sun's height at a place's local noon, `lat` degrees north, near world time `t` (searched over a
    /// day), and the declination then (it moves some 2 degrees a day near an equinox).
    fn noon_height(s: &Sky, t: f64, lat: f64) -> (f64, f64) {
        let up = DVec3::new(0.0, lat.to_radians().cos(), lat.to_radians().sin());
        let at = |k: i32| t - DAY / 2.0 + k as f64;
        let k = (0..1800).max_by(|&a, &b| elevation(s, at(a), up).total_cmp(&elevation(s, at(b), up))).unwrap();
        (elevation(s, at(k), up), s.declination(at(k)).to_degrees())
    }

    #[test]
    fn the_noon_sun_follows_latitude_and_season() {
        // ADR (seasons): the spin axis tilted TILT, t = 0 the northern spring equinox
        let s = sky();
        let e = s.tilt.to_degrees();
        assert!((e - 25.0).abs() < 1e-9, "the developer's tilt");
        for (t, decl) in [(0.0, 0.0), (YEAR / 4.0, e), (YEAR / 2.0, 0.0), (0.75 * YEAR, -e)] {
            assert!((s.declination(t).to_degrees() - decl).abs() < 0.05, "{t}: {}", s.declination(t).to_degrees());
            for lat in [0.0, 30.0, 60.0, -45.0] {
                let (got, d) = noon_height(&s, t, lat);
                assert!((d - decl).abs() < 2.5, "{d} at {t}");
                let want = 90.0 - (lat - d).abs();
                assert!((got - want).abs() < 0.2, "lat {lat} at {t}: {got} against {want}");
            }
        }
        // past the polar circle the summer sun never sets and the winter sun never rises
        let pole = DVec3::new(0.0, 0.1, 1.0).normalize();
        assert!((0..18).all(|k| elevation(&s, YEAR / 4.0 + k as f64 * 100.0, pole) > 0.0));
        assert!((0..18).all(|k| elevation(&s, 0.75 * YEAR + k as f64 * 100.0, pole) < 0.0));
    }

    #[test]
    fn the_day_is_longer_in_summer() {
        let s = sky();
        // counted: seconds of a day the sun's centre is up, against the formula
        let up_for = |t0: f64, lat: f64| {
            let up = DVec3::new(0.0, lat.to_radians().cos(), lat.to_radians().sin());
            (0..1800).filter(|&k| elevation(&s, t0 + k as f64, up) > 0.0).count() as f64
        };
        for t in [0.0, YEAR / 4.0, YEAR / 2.0, 0.75 * YEAR, YEAR / 9.0] {
            // (not near the poles: there the day's own drift of the declination moves sunset by minutes)
            for lat in [0.0, 40.0, -55.0, 62.0] {
                let (got, want) = (up_for(t - DAY / 2.0, lat), day_length(lat.to_radians(), s.declination(t)));
                assert!((got - want).abs() < 12.0, "lat {lat} at {t}: {got} against {want}");
            }
        }
        assert_eq!(day_length(0.5, 0.0), DAY / 2.0);
        // 46 degrees north: 15 of 24 hours in summer, 9 in winter
        assert!(day_length(0.8, s.tilt) > 0.6 * DAY && day_length(0.8, -s.tilt) < 0.4 * DAY);
        assert_eq!(day_length(1.5, s.tilt), DAY);
        assert_eq!(day_length(-1.5, s.tilt), 0.0);
    }

    #[test]
    fn a_looks_season_follows_the_year_and_the_hemisphere() {
        let at = |lat: f64| DVec3::new(lat.to_radians().cos(), 0.0, lat.to_radians().sin());
        for t in [0.0, 777.0, YEAR / 3.0, 5.6 * YEAR] {
            assert_eq!(season_at(at(0.0), t, YEAR).1, 0.0, "the equator has no seasons");
            assert_eq!(season_at(at(-8.0), t, YEAR).1, 0.0);
            assert_eq!((season_at(at(40.0), t, YEAR).1, season_at(at(-80.0), t, YEAR).1), (1.0, 1.0), "the mid latitudes on have them whole");
            let (n, s) = (season_at(at(50.0), t, YEAR).0, season_at(at(-50.0), t, YEAR).0);
            assert!((0.0..4.0).contains(&n) && ((s - n).rem_euclid(4.0) - 2.0).abs() < 1e-9, "the south is half a year on: {n} {s}");
        }
        let mid = season_at(at(22.0), 0.0, YEAR).1;
        assert!(mid > 0.2 && mid < 0.8, "between, a part: {mid}");
        // `/time set <season>` lands on that season's pure look: within half a day of its start
        for q in 0..4 {
            let p = season_at(at(50.0), next_season(100.0, q, YEAR), YEAR).0;
            let off = (p - q as f64 + 2.0).rem_euclid(4.0) - 2.0;
            assert!(off.abs() <= 0.5 * DAY / (YEAR / 4.0) + 1e-9, "season {q}: phase {p}");
        }
    }

    #[test]
    fn tilt_zero_is_the_old_sky() {
        // the sky before the tilt: the spin about the ecliptic's +z, as ADR 0022 had it
        let s = Sky { tilt: 0.0, ..sky() };
        for t in [0.0, 225.0, 1234.5, YEAR / 3.0, 0.7 * PERIOD] {
            let u = t.rem_euclid(PERIOD);
            let old = DQuat::from_rotation_z(SPIN0 + TAU * u * (1.0 / DAY + 1.0 / YEAR));
            assert_eq!(s.planet(t).rot, old);
            assert_eq!(s.declination(t), 0.0);
        }
    }

    #[test]
    fn the_tilt_moves_no_body_so_eclipses_stay_perfect() {
        // ADR 0041: the tilt turns only the planet about its centre; the sun, the planet's and the moon's
        // centres and the moon's turn are the same at any season, so every eclipse is too
        let (a, b) = (Sky { tilt: 0.0, ..sky() }, sky());
        let mut t = 0.0;
        while t < PERIOD {
            assert_eq!((a.planet(t).centre, a.moon(t)), (b.planet(t).centre, b.moon(t)));
            t += 997.0;
        }
    }

    #[test]
    fn a_season_is_reached_at_the_same_hour() {
        // (also just before and after the year's turn, and exactly on a season)
        for (t, q) in (0..4).map(|q| (5000.0, q)).chain([(YEAR - 0.3 * DAY, 0), (0.4 * DAY, 0), (YEAR / 2.0, 2), (YEAR / 4.0, 3)]) {
            let to = next_season(t, q, YEAR);
            assert!(to >= t && to < t + YEAR, "{q}: {to}");
            assert!((clock(to).1 - clock(t).1).abs() < 1e-6, "the hour stays");
            let off = (to / YEAR - q as f64 / 4.0).rem_euclid(1.0);
            assert!(off.min(1.0 - off) * YEAR <= DAY / 2.0 + 1e-6, "{q}: {off}");
        }
        assert_eq!(season("summer"), Some(1));
        assert_eq!(season("noon"), None);
    }

    #[test]
    fn temperature_by_season_and_hour() {
        let s = sky();
        let (mean, swing) = BIOME_CLIMATE[crate::bake::life::TEMPERATE_FOREST as usize];
        assert_eq!((mean, swing), (10.0, 8.0));
        assert!(BIOME_CLIMATE[crate::bake::life::ICE as usize].0 < BIOME_CLIMATE[crate::bake::life::DESERT as usize].0);
        let lat = 45f64.to_radians();
        let at = |t: f64, lat: f64, h: f64| temperature(mean, swing, lat, s.declination(t), h);
        // the year: warm in the northern summer, cold in its winter, the other way in the south; the equator
        // and the equinoxes keep the mean
        assert!(at(YEAR / 4.0, lat, 0.0) > at(0.75 * YEAR, lat, 0.0) + 15.0);
        assert!(at(YEAR / 4.0, -lat, 0.0) < at(0.75 * YEAR, -lat, 0.0) - 15.0);
        assert!((at(YEAR / 4.0, 0.0, 0.0) - at(0.75 * YEAR, 0.0, 0.0)).abs() < 1e-9);
        // the day: warmest after noon, coldest before dawn, `swing` apart
        let day: Vec<f64> = (0..240).map(|k| at(0.0, lat, (k as f64 / 240.0 - 0.5) * TAU)).collect();
        let (hi, lo) = (day.iter().copied().fold(f64::MIN, f64::max), day.iter().copied().fold(f64::MAX, f64::min));
        assert!((hi - lo - swing).abs() < 0.01 && ((hi + lo) / 2.0 - mean).abs() < 0.01);
        let warmest = day.iter().position(|&v| v == hi).unwrap() as f64 / 240.0 * 24.0 - 12.0;
        assert!((1.0..=3.0).contains(&warmest), "{warmest} h after noon");
        // tilt 0: no seasons
        let flat = Sky { tilt: 0.0, ..sky() };
        assert_eq!(temperature(mean, swing, lat, flat.declination(YEAR / 4.0), 0.0), temperature(mean, swing, lat, 0.0, 0.0));
        // the hour angle: 0 at local noon, a quarter turn at 18:00 local
        let up = DVec3::new(0.0, lat.cos(), lat.sin());
        let noon = next_hour(0.0, 12.0);
        assert!(s.hour_angle(noon, up).abs() < 0.05, "{}", s.hour_angle(noon, up));
        assert!((s.hour_angle(next_hour(0.0, 18.0), up) - TAU / 4.0).abs() < 0.05);
    }

    /// A sea all around, for the tide tests.
    const ROUND: DMat3 = DMat3::from_diagonal(DVec3::splat(1.0 / 3.0));

    /// The world times nearest a new moon and the first quarter after it, from t0: Luna nearest the sun, then
    /// nearest a right angle to it.
    fn phases(s: &Sky, t0: f64) -> (f64, f64) {
        let ts = (0..4000).map(|k| t0 + MONTH * k as f64 / 4000.0);
        let cos = |t: f64| s.moon_dir(t).dot(s.sun_dir(t));
        let new = ts.clone().max_by(|&a, &b| cos(a).total_cmp(&cos(b))).unwrap();
        let quarter = ts.filter(|&t| t > new && t < new + MONTH / 2.0).min_by(|&a, &b| cos(a).abs().total_cmp(&cos(b).abs())).unwrap();
        (new, quarter)
    }

    /// The tide's lowest and highest at `up` over a lunar day from t, and how many highs it has.
    fn tide_day(s: &Sky, t: f64, up: DVec3) -> (f64, f64, usize) {
        let lunar_day = 1.0 / (1.0 / DAY - 1.0 / MONTH);
        let h: Vec<f64> = (0..=960).map(|k| s.tide(t + lunar_day * k as f64 / 960.0, &ROUND).at(up)).collect();
        let highs = (1..h.len() - 1).filter(|&k| h[k] > h[k - 1] && h[k] >= h[k + 1]).count();
        (h.iter().copied().fold(f64::MAX, f64::min), h.iter().copied().fold(f64::MIN, f64::max), highs)
    }

    #[test]
    fn the_tide_is_a_metre_at_springs_half_at_neaps_and_twice_a_lunar_day() {
        let s = sky();
        let (new, quarter) = phases(&s, 3.0 * DAY);
        // on the equator: Luna's declination is at most the tilt and its inclination, so near the full bulge
        let up = DVec3::X;
        let (lo, hi, highs) = tide_day(&s, new - 0.5 * DAY, up);
        assert!((0.8..=1.0).contains(&(hi - lo)), "springs: {lo:.3} to {hi:.3} m");
        assert_eq!(highs, 2, "two high tides a lunar day");
        let (nlo, nhi, _) = tide_day(&s, quarter - 0.5 * DAY, up);
        assert!((0.4..=0.6).contains(&(nhi - nlo)), "neaps: {nlo:.3} to {nhi:.3} m");
        // never over TIDE_HIGH, anywhere, at springs
        for k in 0..200 {
            let t = new + k as f64 * 37.0;
            for d in [DVec3::X, DVec3::Y, DVec3::Z, DVec3::new(1.0, 1.0, 0.3).normalize()] {
                assert!(s.tide(t, &ROUND).at(d) <= TIDE_HIGH);
            }
        }
        // a pure function of the time: the same bits again, and the same a sky's period later
        assert_eq!(s.tide(new, &ROUND), s.tide(new, &ROUND));
        assert!((s.tide(new, &ROUND).at(up) - s.tide(new + PERIOD, &ROUND).at(up)).abs() < 1e-9);
    }

    #[test]
    fn the_tide_moves_water_and_makes_none() {
        let s = sky();
        // a Fibonacci sphere: even directions
        let dirs: Vec<DVec3> = (0..20000)
            .map(|k| {
                let z = 1.0 - (k as f64 + 0.5) / 10000.0;
                let a = k as f64 * 2.399963229728653;
                let r = (1.0 - z * z).sqrt();
                DVec3::new(r * a.cos(), r * a.sin(), z)
            })
            .collect();
        // and a lopsided ocean on about two thirds of it
        let ocean: Vec<DVec3> = dirs.iter().copied().filter(|d| d.z < 0.3 || d.x > 0.8).collect();
        let m = ocean.iter().fold(DMat3::ZERO, |m, d| m + DMat3::from_cols(*d * d.x, *d * d.y, *d * d.z)) * (1.0 / ocean.len() as f64);
        for k in 0..50 {
            let t = k as f64 * 431.0;
            let round = dirs.iter().map(|&d| s.tide(t, &ROUND).at(d)).sum::<f64>() / dirs.len() as f64;
            let own = ocean.iter().map(|&d| s.tide(t, &m).at(d)).sum::<f64>() / ocean.len() as f64;
            assert!(round.abs() < 1e-4 && own.abs() < 1e-9, "mean level {round} and {own} m at {t}");
            // and the bulges still move: the range at springs is not taken out
            let h: Vec<f64> = ocean.iter().map(|&d| s.tide(t, &m).at(d)).collect();
            let range = h.iter().copied().fold(f64::MIN, f64::max) - h.iter().copied().fold(f64::MAX, f64::min);
            assert!(range > 0.4, "{range} m across the ocean");
            assert!(h.iter().all(|&v| v <= TIDE_HIGH));
        }
    }
}
