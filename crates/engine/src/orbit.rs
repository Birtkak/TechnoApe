//! Satellites ([draft]): where each is at any time, and what a rocket carries (`data/satellites.toml`, `PAYLOADS`).
//! A satellite's orbit is a circle that is a function of the clock (as the bodies' own, `sky`): nothing steps it, and server and client agree.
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

/// A circle round a body, in axes that do not turn with it, about its centre.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub body: u16,
    /// From the body's centre, m, and the seconds of one time round.
    pub r: f64,
    pub period: f64,
    /// Where it is at `t0` and which way it goes there: unit, square to each other.
    pub from: DVec3,
    pub toward: DVec3,
    pub t0: f64,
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
        Orbit { body: i as u16, r, period: TAU * (r.powi_same(3) / mu(w, i)).sqrt(), from, toward, t0: t }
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
        Some(Orbit { body: i as u16, r, period: turn, from: rot * flat, toward: rot * DVec3::Z.cross(flat), t0: t })
    }

    /// Where it is at time `t` from its body's centre, in axes that do not turn.
    pub fn rel(&self, t: f64) -> DVec3 {
        let (s, c) = (TAU * ((t - self.t0) / self.period).fract()).sin_cos_same();
        (self.from * c + self.toward * s) * self.r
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

/// The rocket every payload rides and what it burns.
pub const ROCKET: &str = "carrier rocket";
pub const FUEL: &str = "propellant canister";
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
    for n in [ROCKET, FUEL, BOOSTER] {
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
