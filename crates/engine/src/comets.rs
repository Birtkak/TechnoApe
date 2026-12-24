//! Comets and shooting stars (ADR 0633), light in the sky and nothing else: functions of the
//! world's clock alone, so every player sees the same ones. A comet goes round the sun by Kepler's laws
//! (`data/comets.toml`); a shooting star is a grain of the dust they leave, on some nights many (`SHOWERS`).
use crate::same::{self, Same};
use crate::sky::Sky;
use glam::DVec3;
use serde::Deserialize;
use std::f64::consts::TAU;
use std::sync::LazyLock;

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub name: String,
    pub period: f64,
    pub nearest: f64,
    pub tilt: f64,
    pub node: f64,
    pub turn: f64,
    pub start: f64,
    pub bright: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    comet: Vec<Row>,
}

pub fn parse(text: &str) -> Result<Vec<Row>, String> {
    let f: File = toml::from_str(text).map_err(|e| format!("data/comets.toml: {e}"))?;
    for r in &f.comet {
        let bad = |why: &str| Err(format!("data/comets.toml: '{}': {why}", r.name));
        if ![r.period, r.nearest, r.tilt, r.node, r.turn, r.start, r.bright].iter().all(|x| x.is_finite()) || r.period < 0.5 || r.bright <= 0.0 {
            return bad("numbers, a period of half a year or more and a brightness over 0");
        }
        if !(0.05..r.long()).contains(&r.nearest) {
            return bad("its nearest point 0.05 or more of the home's distance, and nearer than its orbit is wide");
        }
    }
    Ok(f.comet)
}

pub static COMETS: LazyLock<Vec<Row>> = LazyLock::new(|| parse(include_str!("../../../data/comets.toml")).unwrap_or_else(|e| panic!("{e}")));

impl Row {
    /// Half its orbit's length, in the home's distances from the sun: Kepler's third law.
    fn long(&self) -> f64 {
        self.period.powf_same(2.0 / 3.0)
    }
    /// Where it is at world time `t` and which way it flies (inertial, the sun at 0): metres, and a unit direction.
    pub fn at(&self, sky: &Sky, t: f64) -> (DVec3, DVec3) {
        let a = self.long();
        let e = 1.0 - self.nearest / a;
        let mean = ((t / (self.period * sky.year) + self.start).rem_euclid(1.0) - 0.5) * TAU + TAU / 2.0;
        // Kepler's equation for the angle from the orbit's middle, by halves: sure for any ellipse, and quick enough for a few
        let (mut lo, mut hi) = (0.0, TAU);
        for _ in 0..50 {
            let x = (lo + hi) / 2.0;
            if x - e * x.sin_same() < mean { lo = x } else { hi = x }
        }
        let x = (lo + hi) / 2.0;
        let b = (1.0 - e * e).sqrt();
        let turn = same::turn_z(self.node.to_radians()) * same::turn_x(self.tilt.to_radians()) * same::turn_z(self.turn.to_radians());
        let p = DVec3::new(x.cos_same() - e, x.sin_same() * b, 0.0) * a * sky.sun_dist;
        (turn * p, (turn * DVec3::new(-x.sin_same(), x.cos_same() * b, 0.0)).normalize())
    }
}

/// A comet as the eye has it: unit directions (inertial) to its head and to the ends of its tails, the thin blue one
/// straight away from the sun and the broad pale one bent back along its path, and how bright it is, 0 to some 3.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub row: usize,
    pub head: DVec3,
    pub gas: DVec3,
    pub dust: DVec3,
    pub bright: f64,
}

/// Under this a comet is a smudge no eye finds.
pub const FAINT: f64 = 0.12;

/// Comet `k` seen from inertial point `eye` at world time `t`.
pub fn seen(sky: &Sky, k: usize, eye: DVec3, t: f64) -> Seen {
    let row = &COMETS[k];
    let (p, way) = row.at(sky, t);
    let au = sky.sun_dist;
    let (r, d) = (p.length() / au, ((p - eye).length() / au).max(0.02));
    // the sun boils it: its light grows steeply as it nears, and falls off with its distance from the eye (to the
    // 0.4th power, as the eye sees it and the sky's points are drawn, `sky::point_light`)
    let bright = row.bright * (0.3 / (r.powi_same(4) * d * d)).powf_same(0.4);
    let bright = bright.min(3.0) * ((2.2 - r) / 0.8).clamp(0.0, 1.0);
    // its tails: up to half the home's distance from the sun, shorter further out
    let long = 0.30 * au * (row.bright.sqrt() / r.max(0.25)).min(2.0) * ((2.0 - r) / 0.8).clamp(0.0, 1.0);
    let off = p.normalize();
    let to = |end: DVec3| (end - eye).normalize();
    Seen { row: k, head: to(p), gas: to(p + off * long), dust: to(p + (off * 0.8 - way * 0.45) * long * 0.8), bright }
}

/// The comet that shows best from `eye` at `t`, if the eye finds any: bright, off the sun, and over the horizon of one who stands
/// with `up` overhead (ZERO: no ground in the way). Only one is drawn; as another comes to outshine it, it fades and the other
/// grows, so neither jumps.
pub fn brightest(sky: &Sky, eye: DVec3, up: DVec3, t: f64) -> Option<Seen> {
    let to_sun = (sky.sun(t) - eye).normalize();
    let mut best: Option<(f64, Seen)> = None;
    let mut second = 0.0f64;
    for k in 0..COMETS.len() {
        let s = seen(sky, k, eye, t);
        let over = if up == DVec3::ZERO { 1.0 } else { (s.head.dot(up) / 0.05 + 1.0).clamp(0.0, 1.0) };
        let shows = s.bright * (0.05 + 0.95 * off_sun(&s, to_sun)) * over;
        if best.as_ref().is_none_or(|b| shows > b.0) {
            second = best.map_or(0.0, |b| b.0);
            best = Some((shows, s));
        } else {
            second = second.max(shows);
        }
    }
    let (first, s) = best?;
    let lead = if first > 0.0 { ((first - second) / (0.2 * first)).min(1.0) } else { 0.0 };
    Some(Seen { bright: s.bright * lead, ..s }).filter(|s| s.bright > FAINT)
}

/// How clear of the sun's glare it stands, 0 to 1.
fn off_sun(s: &Seen, to_sun: DVec3) -> f64 {
    let off = s.head.dot(to_sun).clamp(-1.0, 1.0).acos_same().to_degrees();
    ((off - 25.0) / 20.0).clamp(0.0, 1.0)
}

/// The next world time from `from` on when a comet is at its best from the home: bright, and well off the sun. Looked
/// for a day at a time over `years`. One already past its best is passed over, so asking again from there finds the next.
pub fn next(sky: &Sky, from: f64, years: f64) -> Option<(f64, Seen)> {
    let show = |t: f64| {
        let c = sky.planet(t).centre;
        brightest(sky, c, DVec3::ZERO, t).map_or((0.0, None), |s| (s.bright * off_sun(&s, -c.normalize()), Some(s)))
    };
    let day = crate::sky::DAY;
    let mut t = from;
    let mut was = show(t).0;
    let mut rose = false;
    while t < from + years * sky.year {
        let now = show(t + day).0;
        // (the first top over a fair brightness: the day before it began to fade)
        if rose && was > 0.6 && now < was {
            return show(t).1.map(|s| (t, s));
        }
        rose = now > was || rose && now == was;
        (t, was) = (t + day, now);
    }
    None
}

/// One shooting star may fall every `SLOT` seconds of the sky's clock.
pub const SLOT: f64 = 3.0;
/// Its chance on a plain night: over the whole sky some one in 25 s, half of them under the horizon.
const PLAIN: f64 = 0.12;
/// The nights of many, when the home crosses a comet's dust, a dozen a year as Earth has (a big home's year is over 400 days
/// long): the share of the year, and the point of the sky they all come from, as (degrees along the planets' plane, degrees
/// out of it).
pub const SHOWERS: [(f64, f64, f64); 12] = [
    (0.025, 40.0, 58.0), (0.11, 250.0, 25.0), (0.19, 130.0, 70.0), (0.27, 310.0, 10.0),
    (0.36, 75.0, 35.0), (0.44, 190.0, 48.0), (0.52, 20.0, -15.0), (0.61, 285.0, 62.0),
    (0.69, 155.0, 20.0), (0.78, 340.0, 40.0), (0.86, 100.0, 5.0), (0.94, 215.0, 75.0),
];
/// How long a shower lasts either side of its height, days.
const SHOWER_DAYS: f64 = 1.2;

/// How strong a shower is at time `t`, 0 to 1, and where its stars come from (inertial).
pub fn shower(sky: &Sky, t: f64) -> (f64, DVec3) {
    let part = (t / sky.year).rem_euclid(1.0);
    SHOWERS
        .iter()
        .map(|&(at, lon, lat)| {
            let off = ((part - at + 0.5).rem_euclid(1.0) - 0.5) * sky.year / crate::sky::DAY / SHOWER_DAYS;
            let (lon, lat) = (lon.to_radians(), lat.to_radians());
            ((-off * off).exp_same(), DVec3::new(lon.cos_same() * lat.cos_same(), lon.sin_same() * lat.cos_same(), lat.sin_same()))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or((0.0, DVec3::Z))
}

/// A shooting star now: unit directions (inertial) to its bright end and to the end of its trail, and its light, 0 to 1
/// (a rare fireball up to 3).
#[derive(Clone, Copy, Debug)]
pub struct Streak {
    pub head: DVec3,
    pub tail: DVec3,
    pub bright: f64,
}

/// The shooting star in the sky at world time `t`, if one falls.
pub fn streak(sky: &Sky, t: f64) -> Option<Streak> {
    let slot = (t / SLOT).floor();
    let mut h = (slot as i64 as u64) ^ 0x5354_4152_4641_4c4c;
    let mut rnd = || {
        h = h.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let x = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((x ^ (x >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    let (many, from) = shower(sky, t);
    let roll = rnd();
    if roll >= PLAIN + (0.85 - PLAIN) * many {
        return None;
    }
    let life = 0.45 + 0.7 * rnd();
    let age = (t - slot * SLOT - rnd() * (SLOT - 1.4)) / life;
    if !(0.0..1.0).contains(&age) {
        return None;
    }
    // where it lights up, and the way it goes: away from the shower's point, a plain night's any way
    let z = rnd() * 2.0 - 1.0;
    let a = rnd() * TAU;
    let at = DVec3::new((1.0 - z * z).sqrt() * a.cos_same(), (1.0 - z * z).sqrt() * a.sin_same(), z);
    let of_shower = roll >= PLAIN;
    let away = if of_shower { at * at.dot(from) - from } else { at.any_orthonormal_vector() * (rnd() * TAU).cos_same() + at.cross(at.any_orthonormal_vector()) * (rnd() * TAU).sin_same() };
    let way = away.normalize_or(at.any_orthonormal_vector());
    // (one near the shower's point comes nearly at the eye: a short one)
    let long = (6.0 + 18.0 * rnd()).to_radians() * if of_shower { at.cross(from).length().max(0.15) } else { 1.0 };
    let big = rnd();
    let bright = (0.35 + 0.65 * rnd()) * if big > 0.95 { 3.0 } else { 1.0 };
    let on = |s: f64| (at + way * (long * s).tan_same()).normalize();
    let fade = (age / 0.15).min(1.0) * ((1.0 - age) / 0.35).min(1.0);
    Some(Streak { head: on(age), tail: on((age - 0.45).max(0.0)), bright: bright * fade })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::DAY;

    /// The sky of a new world, whose year is some 472 days.
    fn sky() -> Sky {
        Sky::new(4000.0, 1100.0, 60.0, 23500.0).real(crate::world::year_of(crate::bodies::NEW_TERRA, crate::world::REAL), 9.0 * DAY)
    }

    #[test]
    fn the_data_parses_and_its_ranges_hold() {
        let text = include_str!("../../../data/comets.toml");
        assert!(parse(text).unwrap().len() >= 3);
        for (a, b) in [("period = 2.61", "period = 0.1"), ("nearest = 0.42", "nearest = 9.0"), ("bright = 0.9", "bright = 0.0"), ("start = 0.789", "start = nan")] {
            assert!(text.contains(a) && parse(&text.replace(a, b)).is_err(), "{b}");
        }
    }

    /// Kepler's laws: each comes back after its period, is nearest at the distance its row says, sweeps the same area in
    /// the same time, and its tail points away from the sun.
    #[test]
    fn each_comet_keeps_keplers_laws() {
        let sky = sky();
        for r in COMETS.iter() {
            let whole = r.period * sky.year;
            assert!(r.at(&sky, 1000.0).0.distance(r.at(&sky, 1000.0 + whole).0) < sky.sun_dist * 1e-6, "{}", r.name);
            let near = (1.0 - r.start) * whole;
            assert!((r.at(&sky, near).0.length() / sky.sun_dist - r.nearest).abs() < 1e-6, "{}", r.name);
            let sweep = |t: f64| r.at(&sky, t).0.cross(r.at(&sky, t + 10.0).0).length();
            let (a, b) = (sweep(near), sweep(near + whole * 0.4));
            assert!((a / b - 1.0).abs() < 1e-3, "{}: {a} {b}", r.name);
            let (p, way) = r.at(&sky, 5000.0);
            assert!(((r.at(&sky, 5001.0).0 - p).normalize()).dot(way) > 0.9999, "{}: it flies the way it says", r.name);
        }
    }

    /// Something to see: in a new world's first 800 days a comet comes every few months and stands bright and off the
    /// sun for some weeks, and the sky has none on most nights. (`--nocapture`: when, and which.)
    #[test]
    fn a_comet_comes_every_few_months() {
        let sky = sky();
        let mut nights = 0;
        let mut shows = Vec::new();
        let mut on = false;
        for d in 0..800 {
            let t = d as f64 * DAY;
            let c = sky.planet(t).centre;
            let s = brightest(&sky, c, DVec3::ZERO, t);
            let off = s.map_or(0.0, |s| s.head.dot(-c.normalize()).acos().to_degrees());
            let good = s.is_some_and(|s| s.bright > 0.45) && off > 28.0;
            nights += good as u32;
            if good && !on {
                shows.push(d);
            }
            on = good;
            if let Some(s) = s.filter(|_| good) {
                eprintln!("day {d}: {} bright {:.2}, {off:.0} degrees off the sun, tail {:.0} degrees", COMETS[s.row].name, s.bright, s.head.dot(s.gas).acos().to_degrees());
            }
        }
        eprintln!("{} shows, {nights} nights of 800: {shows:?}", shows.len());
        assert!((5..=40).contains(&shows.len()), "{} shows", shows.len());
        assert!((80..480).contains(&nights), "{nights} nights");
        assert!(shows[0] < 30, "a new world sees one in its first weeks");
        let (t, s) = next(&sky, 0.0, 3.0).expect("one within three years");
        assert!(s.bright > 0.6 && t < 90.0 * DAY, "day {}", t / DAY);
        // asked again from there, the next show and not the same one, and on to the great one
        let (t2, _) = next(&sky, t, 3.0).unwrap();
        assert!(t2 > t + 2.0 * DAY, "day {} after {}", t2 / DAY, t / DAY);
        let mut at = 0.0;
        let names: Vec<_> = (0..8).map_while(|_| next(&sky, at, 3.0).map(|(t, s)| { at = t; s.row })).collect();
        assert!((0..COMETS.len()).all(|k| names.contains(&k)), "{names:?}: each comes up");
    }

    /// The one drawn does not jump from one comet to another: its light goes to nothing between.
    #[test]
    fn one_comet_fades_as_another_outshines_it() {
        let sky = sky();
        let mut was: Option<Seen> = None;
        let mut changes = 0;
        for k in 0..(1500 * 24) {
            let t = k as f64 * DAY / 24.0;
            let now = brightest(&sky, sky.planet(t).centre, DVec3::ZERO, t);
            if let (Some(a), Some(b)) = (was, now) {
                if a.row != b.row {
                    changes += 1;
                    assert!(a.bright < 0.3 && b.bright < 0.3, "day {}: {} to {}", t / DAY, a.bright, b.bright);
                }
            }
            was = now;
        }
        assert!(changes < 40, "{changes}");
        // under the horizon it leaves the sky to the others
        let t = 150.0 * DAY;
        let c = sky.planet(t).centre;
        let s = brightest(&sky, c, DVec3::ZERO, t).unwrap();
        assert!(brightest(&sky, c, -s.head, t).is_none_or(|o| o.row != s.row));
    }

    /// Shooting stars: one now and then on a plain night, many at a shower's height, each under two seconds, moving on
    /// smoothly, and the shower's all from one point.
    #[test]
    fn stars_fall_now_and_then_and_in_showers() {
        let sky = sky();
        let count = |t0: f64| {
            let (mut n, mut on, mut last) = (0, false, None::<Streak>);
            for k in 0..(900 * 50) {
                let s = streak(&sky, t0 + k as f64 / 50.0);
                n += (s.is_some() && !on) as u32;
                if let (Some(a), Some(b)) = (last, s) {
                    assert!(a.head.dot(b.head).acos() < 0.05, "it jumps");
                }
                (on, last) = (s.is_some(), s);
            }
            n
        };
        let (plain, many) = (count(0.07 * sky.year), count(SHOWERS[0].0 * sky.year));
        assert!((15..60).contains(&plain), "{plain} on a plain night");
        assert!(many > 4 * plain, "{many} in a shower, {plain} on a plain night");
        let (k, from) = shower(&sky, SHOWERS[1].0 * sky.year);
        assert!(k > 0.99);
        let back = (0..45_000).filter_map(|k| streak(&sky, SHOWERS[1].0 * sky.year + k as f64 / 50.0)).filter(|s| s.tail.distance(s.head) > 0.02);
        let (mut of, mut all) = (0, 0);
        for s in back {
            // the great circle back along the trail passes through the point
            all += 1;
            of += (s.head.cross(s.tail).normalize().dot(from).abs() < 0.02) as u32;
        }
        assert!(of * 10 > all * 7, "{of} of {all} from the shower's point");
    }
}
