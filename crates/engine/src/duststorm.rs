//! Dust storms (`data/duststorms.toml`): the weather of a dry body with thin air, Mars. A schedule of the seed and the world's
//! clock alone, as the solar storms' (`radiation::storm`), so the server and the clients each work it out: how thick the
//! dust is now, what it leaves of the sunlight and what it does to a suit's filters.
use crate::world::World;
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub body: String,
    pub every_days: f64,
    pub hours: f64,
    pub rise_s: f64,
    pub warn_s: f64,
    pub dims: f64,
    pub clogs: f64,
    pub jams: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    storm: Vec<Row>,
}

impl Row {
    fn window(&self) -> f64 {
        self.every_days * crate::sky::DAY
    }
    /// How long a storm is, s.
    pub fn length(&self) -> f64 {
        self.hours * crate::sky::DAY / 24.0
    }
    /// The storm of window `k` starts (s): in its window whole, and late enough to be told of in it.
    pub fn start(&self, seed: u64, k: u64) -> f64 {
        start(seed ^ 0x4455_5354, self.window(), self.length(), self.warn_s, k)
    }
    /// Where the storms stand at time `t`.
    pub fn at(&self, seed: u64, t: f64) -> Storm {
        phase(seed ^ 0x4455_5354, self.window(), self.length(), self.rise_s, self.warn_s, t)
    }
}

/// The storm of window `k` (`window` s each) of a weather that lasts `length` and is told `warn` s ahead starts (s): a schedule of `seed`, which each kind of
/// weather salts its own way.
fn start(seed: u64, window: f64, length: f64, warn: f64, k: u64) -> f64 {
    let mut h = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    let u = ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64;
    k as f64 * window + warn + u * (window - length - warn)
}

/// Seconds from time `t` until such a weather begins next.
pub fn until(seed: u64, window: f64, length: f64, warn: f64, t: f64) -> f64 {
    let k = (t.max(0.0) / window) as u64;
    let s = start(seed, window, length, warn, k);
    if s > t { s - t } else { start(seed, window, length, warn, k + 1) - t }
}

/// Where such a weather stands at time `t`, `rise` s of it its coming and as much its going.
pub fn phase(seed: u64, window: f64, length: f64, rise: f64, warn: f64, t: f64) -> Storm {
    let k = (t.max(0.0) / window) as u64;
    let s = start(seed, window, length, warn, k);
    if (s..s + length).contains(&t) {
        let x = ((t - s).min(s + length - t) / rise).clamp(0.0, 1.0);
        Storm::On { thick: x * x * (3.0 - 2.0 * x), left: s + length - t }
    } else if (s - warn..s).contains(&t) {
        Storm::Warn(s - t)
    } else {
        Storm::Calm
    }
}

pub fn parse(text: &str) -> Result<Vec<Row>, String> {
    let f: File = toml::from_str(text).map_err(|e| format!("data/duststorms.toml: {e}"))?;
    for (i, r) in f.storm.iter().enumerate() {
        let bad = |why: &str| Err(format!("data/duststorms.toml: '{}': {why}", r.body));
        if !crate::bodies::BODIES.iter().any(|b| b.name == r.body && b.gases.is_some()) || f.storm[..i].iter().any(|o| o.body == r.body) {
            return bad("a body with air, once");
        }
        if [r.every_days, r.hours, r.rise_s, r.warn_s].iter().any(|x| !(x.is_finite() && *x > 0.0)) || !(0.0..1.0).contains(&r.dims) || !(r.clogs >= 1.0 && r.clogs.is_finite()) {
            return bad("times over 0, dims 0 up to 1, clogs 1 or more");
        }
        if !(r.jams > 0.0 && r.jams <= 1.0) {
            return bad("jams over 0 to 1");
        }
        if r.length() + r.warn_s >= r.window() || 2.0 * r.rise_s > r.length() {
            return bad("a storm and its warning fit in its window, its rise and its fall in the storm");
        }
    }
    Ok(f.storm)
}

pub static STORMS: LazyLock<Vec<Row>> = LazyLock::new(|| parse(include_str!("../../../data/duststorms.toml")).unwrap_or_else(|e| panic!("{e}")));

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Storm {
    Calm,
    /// It comes in this many seconds.
    Warn(f64),
    /// It is on: how thick the dust is, 0 to 1 at its height, and the seconds left.
    On { thick: f64, left: f64 },
}

/// The storm row of world body `b`, if it has storms.
pub fn row(w: &World, b: usize) -> Option<&'static Row> {
    let name = &w.rows.get(b)?.name;
    STORMS.iter().find(|r| &r.body == name)
}

/// The storm on world body `b` at time `t`: a schedule of the home map's seed (0 in a world with no map).
pub fn at(w: &World, b: usize, t: f64) -> Storm {
    row(w, b).map_or(Storm::Calm, |r| r.at(w.bodies[0].baked_seed().unwrap_or(0), t))
}

/// Seconds from time `t` until the next storm on world body `b`, if it has storms.
pub fn next_in(w: &World, b: usize, t: f64) -> Option<f64> {
    row(w, b).map(|r| until(w.bodies[0].baked_seed().unwrap_or(0) ^ 0x4455_5354, r.window(), r.length(), r.warn_s, t))
}

/// How thick the dust is on body `b` at time `t`, 0 to 1.
pub fn thick(w: &World, b: usize, t: f64) -> f64 {
    if let Storm::On { thick, .. } = at(w, b, t) { thick } else { 0.0 }
}

/// Whether the dust on body `b` jams machines under the open sky at time `t`.
pub fn jams(w: &World, b: usize, t: f64) -> bool {
    row(w, b).is_some_and(|r| thick(w, b, t) >= r.jams)
}

/// Whether a roof keeps the dust off the machine at `at`: a whole block, glass or not, within `fire::ROOF` cells over it that is no part of the machine
/// itself. A pipe, a cable or a chest over it is none.
pub fn roofed(w: &World, at: crate::world::Block) -> bool {
    use crate::blocks::BLOCKS;
    (1..=crate::fire::ROOF).any(|dz| {
        let c = crate::world::Block { pos: at.pos + glam::IVec3::Z * dz, ..at };
        BLOCKS.get(w.block(c)).is_some_and(|d| d.solid && d.model.is_none()) && crate::multiblocks::of(w, c) != Some(at)
    })
}

/// The share of the sunlight that reaches the ground of body `b` at time `t`.
pub fn light(w: &World, b: usize, t: f64) -> f64 {
    row(w, b).map_or(1.0, |r| 1.0 - r.dims * thick(w, b, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_parses_and_its_ranges_hold() {
        let text = include_str!("../../../data/duststorms.toml");
        assert!(parse(text).unwrap().iter().any(|r| r.body == "Mars"));
        for (a, b) in [("dims = 0.92", "dims = 1.5"), ("\"Mars\"", "\"Luna\""), ("every_days = 2.0", "every_days = 0.1"), ("rise_s = 60.0", "rise_s = 6000.0"), ("clogs = 3.0", "clogs = nan"), ("jams = 0.5", "jams = 2.0")] {
            assert!(text.contains(a) && parse(&text.replace(a, b)).is_err(), "{b}");
        }
    }

    /// Every window has its one storm, whole in it and warned of; it comes and goes smoothly; the clock alone says it.
    #[test]
    fn one_storm_a_window_told_ahead() {
        let r = &STORMS[0];
        for seed in [1u64, 7, 1337] {
            for k in 0..50 {
                let s = r.start(seed, k);
                assert!(s - r.warn_s >= k as f64 * r.window() && s + r.length() <= (k + 1) as f64 * r.window(), "{seed} {k}");
                assert!(matches!(r.at(seed, s - 1.0), Storm::Warn(x) if (x - 1.0).abs() < 1e-6));
                assert!(matches!(r.at(seed, s + r.length() * 0.5), Storm::On { thick, .. } if thick == 1.0));
                assert!(matches!(r.at(seed, s + 1.0), Storm::On { thick, .. } if thick < 0.01));
                assert_eq!(r.at(seed, s + r.length() + 1.0), Storm::Calm);
                let next = |t: f64| t + until(seed ^ 0x4455_5354, r.window(), r.length(), r.warn_s, t);
                assert!((next(s - 5.0) - s).abs() < 1e-6 && (next(s + 5.0) - r.start(seed, k + 1)).abs() < 1e-6, "{seed} {k}");
            }
        }
        assert_ne!(r.start(1, 3), r.start(2, 3), "another world, another weather");
    }
}
