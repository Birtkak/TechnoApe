//! Acid rain (`data/acidrain.toml`): the weather of a world whose clouds are sulfuric acid, Venus. A schedule of the seed and the world's clock alone, as the dust
//! storms' (`duststorm`), so the server and the clients each work it out. What it does to players and machines is `server::acidrain`.
use crate::duststorm::{phase, Storm};
use crate::world::World;
use serde::Deserialize;
use std::sync::LazyLock;

/// What mends a machine the rain stopped.
pub const PLATE: &str = "steel plate";

/// How far over a body's grid it rains, m: no higher does it hurt, sound or show.
pub const FALLS: f64 = 60.0;

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub body: String,
    pub every_days: f64,
    pub hours: f64,
    pub rise_s: f64,
    pub warn_s: f64,
    pub hurts_s: f64,
    pub eats_s: f64,
    pub most: usize,
    pub near_m: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    rain: Vec<Row>,
}

impl Row {
    fn window(&self) -> f64 {
        self.every_days * crate::sky::DAY
    }
    /// How long a rain is, s.
    pub fn length(&self) -> f64 {
        self.hours * crate::sky::DAY / 24.0
    }
    /// Where the rains stand at time `t`.
    pub fn at(&self, seed: u64, t: f64) -> Storm {
        phase(seed ^ 0x4143_4944, self.window(), self.length(), self.rise_s, self.warn_s, t)
    }
}

pub fn parse(text: &str) -> Result<Vec<Row>, String> {
    let f: File = toml::from_str(text).map_err(|e| format!("data/acidrain.toml: {e}"))?;
    for (i, r) in f.rain.iter().enumerate() {
        let bad = |why: &str| Err(format!("data/acidrain.toml: '{}': {why}", r.body));
        if !crate::bodies::BODIES.iter().any(|b| b.name == r.body && b.gases.is_some() && !b.home && !b.gas()) || f.rain[..i].iter().any(|o| o.body == r.body) {
            return bad("another world with ground and air, once");
        }
        if [r.every_days, r.hours, r.rise_s, r.warn_s, r.hurts_s, r.eats_s, r.near_m].iter().any(|x| !(x.is_finite() && *x > 0.0)) {
            return bad("its numbers are over 0");
        }
        if r.length() + r.warn_s >= r.window() || 2.0 * r.rise_s > r.length() {
            return bad("a rain and its warning fit in its window, its coming and its going in the rain");
        }
    }
    Ok(f.rain)
}

pub static RAINS: LazyLock<Vec<Row>> = LazyLock::new(|| parse(include_str!("../../../data/acidrain.toml")).unwrap_or_else(|e| panic!("{e}")));

/// The row of world body `b`, if it rains acid there.
pub fn row(w: &World, b: usize) -> Option<&'static Row> {
    let name = &w.rows.get(b)?.name;
    RAINS.iter().find(|r| &r.body == name)
}

/// The rain on world body `b` at time `t`: a schedule of the home map's seed (0 in a world with no map).
pub fn at(w: &World, b: usize, t: f64) -> Storm {
    row(w, b).map_or(Storm::Calm, |r| r.at(w.bodies[0].baked_seed().unwrap_or(0), t))
}

/// Seconds from time `t` until the next acid rain on world body `b`, if it has any.
pub fn next_in(w: &World, b: usize, t: f64) -> Option<f64> {
    row(w, b).map(|r| crate::duststorm::until(w.bodies[0].baked_seed().unwrap_or(0) ^ 0x4143_4944, r.window(), r.length(), r.warn_s, t))
}

/// How hard it rains acid on body `b` at time `t`, 0 to 1.
pub fn hard(w: &World, b: usize, t: f64) -> f64 {
    if let Storm::On { thick, .. } = at(w, b, t) { thick } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads_and_refuses_nonsense() {
        let text = include_str!("../../../data/acidrain.toml");
        for (a, b) in [("\"Venus\"", "\"Terra\""), ("\"Venus\"", "\"Luna\""), ("hours = 2.0", "hours = 24.0"), ("rise_s = 12.0", "rise_s = 200.0"), ("hurts_s = 6.0", "hurts_s = 0.0")] {
            assert!(text.contains(a) && parse(&text.replacen(a, b, 1)).is_err(), "{b}");
        }
    }

    /// One rain a day, told in full before it, and never without a jump over its rise.
    #[test]
    fn one_rain_a_window_told_ahead() {
        let r = &RAINS[0];
        let days = 30;
        let secs = (0..(days as f64 * r.window()) as usize).map(|t| r.at(7, t as f64));
        let (mut warned, mut wet) = (0, 0);
        for s in secs {
            match s {
                Storm::Warn(_) => warned += 1,
                Storm::On { .. } => wet += 1,
                Storm::Calm => {}
            }
        }
        assert!((warned as f64 - days as f64 * r.warn_s).abs() <= days as f64 && (wet as f64 - days as f64 * r.length()).abs() <= days as f64, "{warned} {wet}");
    }
}
