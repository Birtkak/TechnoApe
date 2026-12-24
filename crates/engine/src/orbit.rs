//! Satellites ([draft]): where each is at any time, and what a rocket carries (`data/satellites.toml`, `PAYLOADS`).
//! A satellite's orbit is an ellipse with its body in one focus, worked out from the clock (as the bodies' own, `sky`): nothing steps it, and
//! server and client agree. It goes as fast as the pull there asks, quick at its low point and slow at its high one.
use crate::same::Same;
use crate::items::{Items, ITEMS};
use crate::world::World;
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
use std::sync::LazyLock;

/// Body `i`'s pull times its distance squared, m3/s2: what orbits round it go by.
pub fn mu(w: &World, i: usize) -> f64 {
    w.surface_g(i) * w.bodies[i].radius * w.bodies[i].radius
}

/// An ellipse round a body, in axes that do not turn with it, about its centre.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub body: u16,
    /// Half its long axis, from the body's centre, m (a circle's radius), and the seconds of one time round.
    pub r: f64,
    pub period: f64,
    /// Where its low point is, passed at `t0`, and which way it goes there: unit, square to each other.
    pub from: DVec3,
    pub toward: DVec3,
    pub t0: f64,
    /// How stretched it is: 0 a circle, under 1.
    pub ecc: f64,
}

/// The orbit a player picks for a satellite: its low and high point over the datum, m, its tilt against the equator, degrees (90 over both
/// poles), and whether the high point, where it lingers, is over the launch site instead of the low one.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub low: f64,
    pub high: f64,
    pub tilt: f64,
    pub linger: bool,
}

/// The heights a low or high point is set to, m, and the tilts, degrees.
pub const HEIGHTS: [f64; 9] = [600.0, 1800.0, 2400.0, 4000.0, 7000.0, 12_000.0, 20_000.0, 35_000.0, 60_000.0];
pub const TILTS: [f64; 7] = [0.0, 15.0, 30.0, 45.0, 60.0, 75.0, 90.0];
/// The ready-made shapes, by name.
pub const SHAPES: [(&str, Shape); 5] = [
    ("Over the poles", Shape { low: 1800.0, high: 1800.0, tilt: 90.0, linger: false }),
    ("Tilted", Shape { low: 1800.0, high: 1800.0, tilt: 45.0, linger: false }),
    ("Round the equator", Shape { low: 1800.0, high: 1800.0, tilt: 0.0, linger: false }),
    ("Stretched, lowest over here", Shape { low: 1800.0, high: 12_000.0, tilt: 90.0, linger: false }),
    ("Stretched, longest over here", Shape { low: 1800.0, high: 12_000.0, tilt: 60.0, linger: true }),
];

/// What the map's keys turn of a gantry's satellites' orbit, by their place here (`launches::Set::Knob`).
pub const KNOBS: [&str; 5] = ["path", "low", "high", "tilt", "linger"];
/// The least ore body a survey satellite makes out from its own height, blocks.
pub const SEEN_BLOCKS: u32 = 1000;
/// The id of the satellite that is not up but planned: its orbit, told to the one who looks at its gantry (`launches::Overview::plan`).
pub const PLANNED: u32 = 0;

/// The heights a satellite can have over body `i`: clear of its air and its peaks, and well within its reach.
pub fn heights(w: &World, i: usize) -> Vec<f64> {
    let b = &w.bodies[i];
    let least = if b.air || w.gases.get(i).is_some_and(|g| g.is_some_and(|g| g.pa > 0.0)) { crate::world::AIR_TOP_M } else { crate::world::AMP };
    let v: Vec<f64> = HEIGHTS.into_iter().filter(|h| *h > least && b.radius + h < w.soi(i) * 0.9).collect();
    if v.is_empty() { vec![least + 100.0] } else { v }
}

impl Shape {
    /// The shape as body `i` allows it: each height the nearest there is, the high point no lower than the low one.
    pub fn fit(self, w: &World, i: usize) -> Shape {
        let all = heights(w, i);
        let near = |h: f64| all.iter().copied().min_by(|a, b| (a - h).abs().total_cmp(&(b - h).abs())).unwrap_or(h);
        let low = near(self.low);
        Shape { low, high: near(self.high).max(low), tilt: self.tilt.clamp(0.0, 90.0), ..self }
    }

    /// Its ready-made name, if it is one as body `i` allows it.
    pub fn name(self, w: &World, i: usize) -> Option<&'static str> {
        SHAPES.iter().find(|s| s.1.fit(w, i) == self).map(|s| s.0)
    }
}

/// The speed a rocket needs from the ground of body `i` to an orbit with half its long axis `r`, m/s, its climb out of the pull and its way round.
pub fn effort(w: &World, i: usize, r: f64) -> f64 {
    (2.0 * mu(w, i) * (1.0 / w.bodies[i].radius - 0.5 / r)).max(0.0).sqrt()
}

impl Orbit {
    /// Over both of body `i`'s poles at height `height`, over the ground point `p` (the body's frame) at time `t`.
    pub fn polar(w: &World, i: usize, p: DVec3, height: f64, t: f64) -> Orbit {
        let (pose, b) = (w.pose(i, t), &w.bodies[i]);
        let axis = pose.rot * DVec3::Z;
        let from = (pose.rot * (p - b.centre)).normalize_or(DVec3::X);
        // (from a pole itself any way over is over the other)
        let toward = (axis - from * axis.dot(from)).try_normalize().unwrap_or_else(|| from.any_orthonormal_vector());
        let r = b.radius + height;
        Orbit { body: i as u16, r, period: TAU * (r.powi_same(3) / mu(w, i)).sqrt(), from, toward, t0: t, ecc: 0.0 }
    }

    /// Round body `i` in shape `s`, launched from the ground point `p` at time `t`: over it, where the tilt allows that, else over the nearest
    /// place it does; eastward, and from the low point, or the high one with `linger`.
    pub fn shaped(w: &World, i: usize, p: DVec3, s: Shape, t: f64) -> Orbit {
        let (pose, b) = (w.pose(i, t), &w.bodies[i]);
        let axis = pose.rot * DVec3::Z;
        let d = (pose.rot * (p - b.centre)).normalize_or(DVec3::X);
        let flat = d.reject_from(axis).try_normalize().unwrap_or_else(|| axis.any_orthonormal_vector());
        let tilt = s.tilt.to_radians();
        let lat = d.dot(axis).clamp(-1.0, 1.0).asin_same().clamp(-tilt, tilt);
        let here = flat * lat.cos_same() + axis * lat.sin_same();
        let east = (tilt.cos_same() / lat.cos_same().max(1e-9)).clamp(0.0, 1.0);
        let way = axis.cross(flat) * east + (axis * lat.cos_same() - flat * lat.sin_same()) * (1.0 - east * east).sqrt();
        let (lo, hi) = (b.radius + s.low, b.radius + s.high);
        let r = (lo + hi) / 2.0;
        let period = TAU * (r.powi_same(3) / mu(w, i)).sqrt();
        let (from, toward, t0) = if s.linger { (-here, -way, t - period / 2.0) } else { (here, way, t) };
        Orbit { body: i as u16, r, period, from, toward, t0, ecc: (hi - lo) / (hi + lo) }
    }

    /// Over one place on body `i`'s equator for good, the one due north or south of `p`: once round in exactly the body's own turn.
    /// None where the body turns too slowly for it (its pull ends first).
    pub fn still(w: &World, i: usize, p: DVec3, t: f64) -> Option<Orbit> {
        let turn = turn_s(w, i, t)?;
        let r = (mu(w, i) * (turn / TAU).powi_same(2)).cbrt_same();
        if r > w.soi(i) || r < w.bodies[i].radius {
            return None;
        }
        let d = p - w.bodies[i].centre;
        let flat = DVec3::new(d.x, d.y, 0.0).normalize_or(DVec3::X);
        let rot = w.pose(i, t).rot;
        Some(Orbit { body: i as u16, r, period: turn, from: rot * flat, toward: rot * DVec3::Z.cross(flat), t0: t, ecc: 0.0 })
    }

    /// The orbit of what is at `x` from the middle of body `i` going at `v`, m/s, at time `t`, both in axes that do not turn, with its engines off
    /// and no pull but the body's. None: it is too fast to come round again, or falls straight down.
    pub fn through(w: &World, i: usize, x: DVec3, v: DVec3, t: f64) -> Option<Orbit> {
        let (mu, d) = (mu(w, i), x.length());
        let r = 1.0 / (2.0 / d - v.length_squared() / mu);
        let turn = x.cross(v);
        if !(r.is_finite() && r > 0.0) || turn.length() < 1e-6 * d {
            return None;
        }
        // (the way to the low point, as long as the orbit is stretched; a circle's is as good as any: here)
        let e = v.cross(turn) / mu - x / d;
        let ecc = e.length();
        let from = if ecc > 1e-9 { e / ecc } else { x / d };
        let toward = turn.normalize().cross(from).normalize();
        let flat = (1.0 - ecc * ecc).max(0.0).sqrt();
        let a = (x.dot(toward) / flat.max(1e-9)).atan2_same(x.dot(from) + r * ecc);
        let period = TAU * (r.powi_same(3) / mu).sqrt();
        let o = Orbit { body: i as u16, r, period, from, toward, t0: t - (a - ecc * a.sin_same()) / TAU * period, ecc };
        o.whole().then_some(o)
    }

    /// Where it is at time `t` from its body's centre, in axes that do not turn.
    pub fn rel(&self, t: f64) -> DVec3 {
        let m = TAU * ((t - self.t0) / self.period).rem_euclid(1.0);
        // (Kepler's equation, m = a - ecc sin a, by Newton; from half round it converges for every ellipse. A circle needs none)
        let mut a = if self.ecc > 0.0 { std::f64::consts::PI } else { m };
        for _ in 0..if self.ecc > 0.0 { 30 } else { 0 } {
            let step = (a - self.ecc * a.sin_same() - m) / (1.0 - self.ecc * a.cos_same());
            a -= step;
            if step.abs() < 1e-12 {
                break;
            }
        }
        let (s, c) = a.sin_cos_same();
        (self.from * (c - self.ecc) + self.toward * (s * (1.0 - self.ecc * self.ecc).sqrt())) * self.r
    }

    /// How fast it goes at time `t` against the stars, m/s.
    pub fn speed(&self, w: &World, t: f64) -> f64 {
        (mu(w, self.body as usize) * (2.0 / self.rel(t).length() - 1.0 / self.r)).max(0.0).sqrt()
    }

    /// Its low and high point over its body's datum, m.
    pub fn ends(&self, w: &World) -> (f64, f64) {
        let b = w.bodies[self.body as usize].radius;
        (self.r * (1.0 - self.ecc) - b, self.r * (1.0 + self.ecc) - b)
    }

    /// How far north and south of the equator it sees ground, radians, seeing `wide(height)` to either side.
    pub fn reach(&self, w: &World, wide: impl Fn(f64) -> f64) -> (f64, f64) {
        let axis = w.pose(self.body as usize, self.t0).rot * DVec3::Z;
        let b = w.bodies[self.body as usize].radius;
        // (by equal turns, not equal times: near its low point it passes a pole between two moments)
        let (n, s) = (0..360).fold((0.0f64, 0.0f64), |(n, s), k| {
            let (sin, cos) = (TAU * k as f64 / 360.0).sin_cos_same();
            let lat = (self.from * cos + self.toward * sin).dot(axis).clamp(-1.0, 1.0).asin_same();
            let wide = wide(self.r * (1.0 - self.ecc * self.ecc) / (1.0 + self.ecc * cos) - b);
            (n.max(lat + wide), s.max(wide - lat))
        });
        (n.min(std::f64::consts::FRAC_PI_2), s.min(std::f64::consts::FRAC_PI_2))
    }

    /// Whether every number in it makes an ellipse.
    pub fn whole(&self) -> bool {
        self.r.is_finite() && self.r > 0.0 && self.period.is_finite() && self.period > 0.0 && self.t0.is_finite() && self.from.is_normalized() && self.toward.is_normalized() && (0.0..0.9999).contains(&self.ecc)
    }

    /// Where it is at time `t` in its body's frame: the world's coordinates, as a player's position is.
    pub fn at(&self, w: &World, t: f64) -> DVec3 {
        let i = self.body as usize;
        w.bodies[i].centre + w.pose(i, t).rot.inverse() * self.rel(t)
    }
}

/// The seconds body `i` takes to turn once against the stars, from its pose; None: it does not turn.
fn turn_s(w: &World, i: usize, t: f64) -> Option<f64> {
    let (a, b) = (w.pose(i, t).rot, w.pose(i, t + 1.0).rot);
    let angle = (a.inverse() * b).normalize().to_scaled_axis().length();
    (angle > 1e-9).then(|| {
        // (the home's exactly, so what stands over a place never drifts off it; any other's as its pose turns)
        if i == 0 { 1.0 / (1.0 / crate::sky::DAY + 1.0 / w.sky.year) } else { TAU / angle }
    })
}

/// How high `sat` stands over the horizon seen from `p`, both in one body's frame about its centre `c`: the sine, 1 straight up, under 0 hidden.
pub fn height_over(c: DVec3, p: DVec3, sat: DVec3) -> f64 {
    (sat - p).normalize_or_zero().dot((p - c).normalize_or_zero())
}

/// What a payload does once it is where it goes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Does {
    Survey,
    Map,
    Weather,
    Power,
    Probe,
    Supply,
    Station,
    Lab,
    /// Carries what cameras see and radios say between planets (`Server::relayed`).
    Relay,
    /// Takes a player up to the station.
    Crew,
    /// Brings ships' fuel to the station's tanks.
    Fuel,
}

/// Where it flies.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Polar,
    Still,
    Luna,
    /// To the space station over the gantry.
    Station,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    item: String,
    kind: Does,
    fuel: u16,
    orbit: Way,
    #[serde(default)]
    height: f64,
    days: Option<f64>,
    #[serde(default)]
    swath: f64,
    #[serde(default)]
    watts: f64,
    #[serde(default)]
    trip: f64,
    does: String,
    #[serde(default)]
    brief: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    payload: Vec<Raw>,
    #[serde(default)]
    planet: Vec<Far>,
}

/// A planet the carrier rocket flies to from another one (a `[[planet]]` row): the trip's seconds and the canisters a launch burns. One without a row is
/// out of its reach; between two of them the longer trip counts.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Far {
    pub name: String,
    pub trip: f64,
    pub fuel: u16,
}

/// The trip's seconds and the canisters from the planet named `a`, or a moon of it, to `b`'s, `home` the planet the rows count from; None out of reach or the same one.
pub fn far(home: &str, a: &str, b: &str) -> Option<(f64, u16)> {
    if a == b {
        return None;
    }
    [a, b].into_iter().filter(|n| *n != home).try_fold((0.0, 0), |(t, f), n| FARS.iter().find(|x| x.name == n).map(|x| (x.trip.max(t), x.fuel.max(f))))
}

/// A row of `data/satellites.toml`.
#[derive(Clone, Debug, PartialEq)]
pub struct Payload {
    pub item: u16,
    pub name: String,
    pub kind: Does,
    pub fuel: u16,
    pub way: Way,
    pub height: f64,
    pub days: Option<f64>,
    pub swath: f64,
    pub watts: f64,
    pub trip: f64,
    pub does: String,
    /// The same for the map's card, in a few words; empty for what stays in no orbit.
    pub brief: String,
}

impl Payload {
    /// How far round its body a satellite of it sees from `high` m over the datum, radians either side: `swath` from its own height, wider the
    /// higher, never past the horizon.
    pub fn sees(&self, high: f64, radius: f64) -> f64 {
        let edge = (radius / (radius + high.max(1.0))).acos_same() * 0.9;
        (self.swath / radius * (high / self.height).max(0.1)).min(edge)
    }

    /// The least ore body it makes out from `high` m, of the `least` blocks it does from its own height or lower: the farther, the larger.
    pub fn makes_out(&self, high: f64, least: u32) -> u32 {
        (least as f64 * (high / self.height).max(1.0)) as u32
    }
}

/// The rocket every payload rides and what it burns.
pub const ROCKET: &str = "carrier rocket";
pub const FUEL: &str = "propellant canister";
/// The rocket that carries a supply pod's cargo on methane it holds itself, no canister burnt, and what a landing pad gets back of it.
pub const METHANE: &str = "methane rocket";
pub const METHANE_SPENT: &str = "empty methane rocket";
/// The stacks a supply pod carries on a carrier rocket, and on a methane one: with the rocket and the pod it fills a gantry and a landing pad.
pub const POD: usize = 9;
pub const POD_METHANE: usize = 16;
/// What may stand in for some of it: a solid booster's charge, worth `BOOST` canisters, for up to half of a launch's fuel (the engine
/// still needs its own to steer and to finish the climb).
pub const BOOSTER: &str = "solid booster charge";
pub const BOOST: u16 = 2;

/// The canisters and the booster charges a launch of `fuel` burns with `charges` of them at hand: as many charges as it may.
pub fn burns(fuel: u16, charges: u32) -> (u16, u16) {
    let n = charges.min((fuel / 2 / BOOST) as u32) as u16;
    (fuel - n * BOOST, n)
}

fn parse(text: &str, items: &Items) -> Result<(Vec<Payload>, Vec<Far>), String> {
    let f: File = toml::from_str(text).map_err(|e| e.to_string())?;
    for n in [ROCKET, FUEL, BOOSTER, METHANE, METHANE_SPENT] {
        items.named(n).ok_or(format!("no item '{n}'"))?;
    }
    let mut rows: Vec<Payload> = Vec::new();
    for r in f.payload {
        let who = format!("payload '{}'", r.item);
        let item = items.named(&r.item).ok_or(format!("{who}: no such item"))?;
        if rows.iter().any(|o| o.item == item) {
            return Err(format!("{who}: twice"));
        }
        let ok = r.fuel > 0
            && r.days.is_none_or(|d| d > 0.0)
            && (r.height > 0.0) == (r.orbit == Way::Polar)
            && (r.trip > 0.0) == matches!(r.orbit, Way::Luna | Way::Station)
            && (r.swath > 0.0) == matches!(r.kind, Does::Survey | Does::Map)
            && (r.watts > 0.0) == (r.kind == Does::Power);
        if !ok {
            return Err(format!("{who}: fuel over 0, days over 0 or none, a height with polar, a trip with luna and station, a swath with survey and map, watts with power"));
        }
        if r.brief.is_empty() && matches!(r.orbit, Way::Polar | Way::Still) {
            return Err(format!("{who}: what stays in orbit has a brief, for the map's card"));
        }
        rows.push(Payload { item, name: r.item, kind: r.kind, fuel: r.fuel, way: r.orbit, height: r.height, days: r.days, swath: r.swath, watts: r.watts, trip: r.trip, does: r.does, brief: r.brief });
    }
    for (k, p) in f.planet.iter().enumerate() {
        if p.trip.is_nan() || p.trip <= 0.0 || p.fuel == 0 || f.planet[..k].iter().any(|o| o.name == p.name) {
            return Err(format!("planet '{}': a trip and fuel over 0, once", p.name));
        }
    }
    Ok((rows, f.planet))
}

static ROWS: LazyLock<(Vec<Payload>, Vec<Far>)> = LazyLock::new(|| parse(include_str!("../../../data/satellites.toml"), &ITEMS).unwrap_or_else(|e| panic!("data/satellites.toml: {e}")));
pub static PAYLOADS: LazyLock<&'static [Payload]> = LazyLock::new(|| &ROWS.0);
static FARS: LazyLock<&'static [Far]> = LazyLock::new(|| &ROWS.1);

/// Whether `item` goes into a launch itself, as its rocket, booster, propellant or payload: no cargo of it.
pub fn launch_part(item: u16) -> bool {
    payload(item).is_some() || [ROCKET, FUEL, BOOSTER, METHANE].iter().any(|n| ITEMS.named(n) == Some(item))
}

/// The payload item `item` is, if it is one.
pub fn payload(item: u16) -> Option<&'static Payload> {
    PAYLOADS.iter().find(|p| p.item == item)
}

/// The payload of kind `kind`.
pub fn of(kind: Does) -> &'static Payload {
    PAYLOADS.iter().find(|p| p.kind == kind).unwrap_or_else(|| panic!("data/satellites.toml has a {kind:?}"))
}

/// A satellite: what it is, where it flies and until when it works (the world's clock, s; infinite: for good).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Sat {
    pub id: u32,
    pub kind: Does,
    pub orbit: Orbit,
    pub up: f64,
    pub until: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        World::with_grid(6144, crate::bodies::moon_columns(6144), 1, None, None, 0.0, crate::world::GENERATION)
    }

    #[test]
    fn booster_charges_stand_in_for_half_the_canisters_at_most() {
        assert_eq!([burns(8, 0), burns(8, 1), burns(8, 9), burns(10, 9), burns(1, 5)], [(8, 0), (6, 1), (4, 2), (6, 2), (1, 0)]);
    }

    #[test]
    fn a_still_satellite_stands_over_one_place_and_a_polar_one_passes_both_poles() {
        let w = world();
        let p = w.bodies[0].centre + DVec3::new(0.6, 0.5, 0.62).normalize() * w.bodies[0].radius;
        let s = Orbit::still(&w, 0, p, 1000.0).unwrap();
        let a = s.at(&w, 1000.0);
        for t in [1500.0, 9000.0, 60_000.0] {
            assert!(a.distance(s.at(&w, t)) < 1.0, "moved {} m by {t}", a.distance(s.at(&w, t)));
        }
        assert!(height_over(w.bodies[0].centre, p, a) > 0.5, "it stands high over who launched it");
        let o = Orbit::polar(&w, 0, p, 900.0, 0.0);
        let z: Vec<f64> = (0..200).map(|k| o.at(&w, k as f64 * o.period / 200.0).z / o.r).collect();
        assert!(z.iter().any(|z| *z > 0.99) && z.iter().any(|z| *z < -0.99));
        println!("polar {:.0} s round, still {:.0} m out", o.period, s.r);
    }

    /// Whatever its shape: it sets out over the gantry, or as near as its tilt goes, keeps between its low and high point and within its tilt, and
    /// moves as a thing let go there falls: stepped under the pull alone from any moment, it is where the formula says.
    #[test]
    fn a_shaped_orbit_is_what_falling_round_makes() {
        let w = world();
        let b = &w.bodies[0];
        let up = DVec3::new(0.6, 0.5, 0.62).normalize();
        let lat = up.z.asin().to_degrees();
        let p = b.centre + up * b.radius;
        for (low, high, tilt, linger) in [(1800.0, 1800.0, 90.0, false), (1800.0, 12_000.0, 60.0, true), (1800.0, 12_000.0, 90.0, false), (2400.0, 4000.0, 15.0, false), (1800.0, 60_000.0, 0.0, true)] {
            let o = Orbit::shaped(&w, 0, p, Shape { low, high, tilt, linger }, 500.0);
            assert!(o.whole());
            let g = (o.at(&w, 500.0) - b.centre).normalize();
            let off = (lat - tilt).max(0.0);
            assert!((g.angle_between(up).to_degrees() - off).abs() < 0.1, "{tilt}: {} degrees off", g.angle_between(up).to_degrees());
            let start = (o.rel(500.0).length() - b.radius - if linger { high } else { low }).abs();
            assert!(start < 1e-3, "{start}");
            let axis = w.pose(0, 0.0).rot * DVec3::Z;
            let (mut lo, mut hi, mut lean) = (f64::MAX, 0.0f64, 0.0f64);
            for k in 0..2000 {
                let q = o.rel(500.0 + o.period * k as f64 / 2000.0);
                (lo, hi, lean) = (lo.min(q.length()), hi.max(q.length()), lean.max(q.normalize().dot(axis).asin().to_degrees()));
            }
            let see = o.reach(&w, |_| 0.0);
            assert!((see.0.to_degrees() - lean).abs() < 1.0 && (see.1.to_degrees() - lean).abs() < 1.0);
            assert!((lo - b.radius - low).abs() < 1.0 && (hi - b.radius - high).abs() < 1.0 && (lean - tilt).abs() < 0.2, "{lo} {hi} {lean}");
            // eastward, with the ground
            assert!(o.from.cross(o.toward).dot(axis) >= -1e-9);
            // let fall from a fifth of the way round, a whole round on (velocity Verlet)
            let (t, dt) = (500.0 + o.period * 0.2, o.period / 40_000.0);
            let pull = |x: DVec3| -x * (mu(&w, 0) / x.length().powi(3));
            let mut x = o.rel(t);
            let mut v = (o.rel(t + 1e-3) - o.rel(t - 1e-3)) / 2e-3;
            assert!((v.length() / o.speed(&w, t) - 1.0).abs() < 1e-5, "{} {}", v.length(), o.speed(&w, t));
            // the same orbit back from its place and speed at a moment, whichever part of it that is
            for k in 0..10 {
                let t = 500.0 + o.period * (k as f64 + 0.3) / 10.0;
                let v = (o.rel(t + 1e-3) - o.rel(t - 1e-3)) / 2e-3;
                let q = Orbit::through(&w, 0, o.rel(t), v, t).expect("it comes round");
                let later = t + o.period * 0.37;
                assert!((q.ecc - o.ecc).abs() < 1e-5 && q.rel(t).distance(o.rel(t)) < 0.1 && q.rel(later).distance(o.rel(later)) < 2.0, "{q:?} {o:?}");
            }
            for k in 1..=40_000 {
                v += pull(x) * (dt / 2.0);
                x += v * dt;
                v += pull(x) * (dt / 2.0);
                if k % 10_000 == 0 {
                    let far = x.distance(o.rel(t + k as f64 * dt));
                    assert!(far < 5.0, "{far} m off after {k} steps of {low} {high}");
                }
            }
        }
    }

    #[test]
    fn what_goes_too_fast_or_straight_down_has_no_orbit() {
        let w = world();
        let x = DVec3::X * 20_000.0;
        let away = (2.0 * mu(&w, 0) / 20_000.0).sqrt();
        assert!(Orbit::through(&w, 0, x, DVec3::Y * away * 1.01, 0.0).is_none() && Orbit::through(&w, 0, x, DVec3::X * -50.0, 0.0).is_none());
        assert!(Orbit::through(&w, 0, x, DVec3::ZERO, 0.0).is_none() && Orbit::through(&w, 0, x, DVec3::Y * away * 0.9, 0.0).is_some());
    }

    #[test]
    fn a_shape_fits_its_body() {
        let w = world();
        for (_, s) in SHAPES {
            let f = s.fit(&w, 0);
            assert!(f.low > crate::world::AIR_TOP_M && f.high >= f.low, "{f:?}");
            assert_eq!(f.fit(&w, 0), f);
        }
        assert!(heights(&w, 1)[0] < crate::world::AIR_TOP_M, "Luna has no air to stay over");
        assert!(effort(&w, 0, 40_000.0) > effort(&w, 0, 9000.0));
        let p = of(Does::Survey);
        assert!(p.sees(p.height, 7800.0) * 7800.0 == p.swath && p.sees(1e6, 7800.0) < 1.42 && p.makes_out(p.height * 2.0, 1000) == 2000);
    }

    #[test]
    fn a_planet_is_as_far_as_its_row_and_one_without_is_out_of_reach() {
        let m = far("Terra", "Terra", "Mars").expect("Mars is in reach");
        assert_eq!((far("Terra", "Mars", "Terra"), far("Terra", "Mars", "Mars"), far("Terra", "Terra", "Jupiter"), far("Terra", "Mars", "Jupiter")), (Some(m), None, None, None));
        assert!(m.0 > of(Does::Supply).trip && m.1 > of(Does::Supply).fuel, "farther than the moon");
        for bad in ["trip = 0.0\nfuel = 1", "trip = 1.0\nfuel = 0"] {
            assert!(parse(&format!("payload = []\n[[planet]]\nname = \"Mars\"\n{bad}\n"), &ITEMS).unwrap_err().contains("Mars"));
        }
    }

    #[test]
    fn a_bad_payload_is_refused_by_name() {
        for bad in ["fuel = 0\norbit = \"polar\"\nheight = 1.0", "fuel = 1\norbit = \"still\"\nheight = 5.0", "fuel = 1\norbit = \"luna\""] {
            let e = parse(&format!("[[payload]]\nitem = \"rocket propellant\"\nkind = \"weather\"\ndoes = \"x\"\n{bad}\n"), &ITEMS).unwrap_err();
            assert!(e.contains("rocket propellant"), "{e}");
        }
    }
}
