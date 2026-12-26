//! Methane hurricanes (`data/hurricanes.toml`): the weather of Titan's polar seas. Each has an eye that goes slowly round its pole, a wind that runs round the
//! eye and rain over all of it; while one blows her seas run as high as they can (`World::sea_runs`). A schedule of the seed and the world's clock alone, as the
//! dust storms' (`duststorm`), so the server and the clients each work it out. It pushes who walks, jumps, flies or sails in it, and breaks nothing.
use crate::duststorm::{phase, Storm};
use crate::same::Same;
use crate::world::World;
use glam::DVec3;
use serde::Deserialize;
use std::sync::LazyLock;

/// How much of the wind takes along one who walks, one in a liquid, and one in the air: less than a walk goes, so one can always go against it.
pub const WALKS: f64 = 0.13;
pub const WADES: f64 = 0.1;
pub const JUMPS: f64 = 0.28;
/// How fast it takes a boat along, a share of the wind's speed over it a second: across its keel, and along it.
pub const ACROSS: f64 = 0.35;
pub const ALONG: f64 = 0.12;
/// It blows up to this far over the ground at datum, m.
pub const HIGH: f64 = 600.0;

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub body: String,
    pub every_days: f64,
    pub hours: f64,
    pub rise_s: f64,
    pub warn_s: f64,
    pub reach_m: f64,
    pub moves: f64,
    pub wind: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    hurricane: Vec<Row>,
}

/// One hurricane at a time: how it stands and its eye's unit direction (while it is told of, where it will begin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Now {
    pub storm: Storm,
    pub eye: DVec3,
}

impl Row {
    fn window(&self) -> f64 {
        self.every_days * crate::sky::DAY
    }
    /// How long one is, s.
    pub fn length(&self) -> f64 {
        self.hours * crate::sky::DAY / 24.0
    }
    /// The hurricane by the north (0) or the south pole (1) of a ball of radius `r` m at time `t`; None between two.
    pub fn at(&self, seed: u64, pole: u64, r: f64, t: f64) -> Option<Now> {
        let seed = seed ^ 0x4855_5252 ^ (pole << 40);
        let storm = phase(seed, self.window(), self.length(), self.rise_s, self.warn_s, t);
        let gone = match storm {
            Storm::Calm => return None,
            Storm::Warn(_) => 0.0,
            Storm::On { left, .. } => self.length() - left,
        };
        // (its place by the window it is in: a hash of its own, not the start's)
        let k = (t.max(0.0) / self.window()) as u64;
        let mut h = seed.rotate_left(17) ^ k.wrapping_mul(0xd6e8_feb8_6659_fd93);
        let mut u = || {
            h = h.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        };
        let (z, lon) = (0.80 + 0.14 * u(), u() * std::f64::consts::TAU);
        let flat = (1.0 - z * z).sqrt();
        let (s, c) = (lon + self.moves * gone / (r * flat)).sin_cos_same();
        Some(Now { storm, eye: DVec3::new(c * flat, s * flat, if pole == 0 { z } else { -z }) })
    }
}

pub fn parse(text: &str) -> Result<Vec<Row>, String> {
    let f: File = toml::from_str(text).map_err(|e| format!("data/hurricanes.toml: {e}"))?;
    for (i, r) in f.hurricane.iter().enumerate() {
        let bad = |why: &str| Err(format!("data/hurricanes.toml: '{}': {why}", r.body));
        if !crate::bodies::BODIES.iter().any(|b| b.name == r.body && b.gases.is_some() && !b.home && !b.gas()) || f.hurricane[..i].iter().any(|o| o.body == r.body) {
            return bad("another world with ground and air, once");
        }
        if [r.every_days, r.hours, r.rise_s, r.warn_s, r.reach_m, r.wind].iter().any(|x| !(x.is_finite() && *x > 0.0)) || !(0.0..=20.0).contains(&r.moves) || r.wind > 40.0 {
            return bad("its numbers are over 0, its eye goes 20 m/s at most and its wind 40");
        }
        if r.warn_s > r.length() || r.length() + r.warn_s >= r.window() || 2.0 * r.rise_s > r.length() {
            return bad("a hurricane and its warning fit in its window, its coming and its going in it");
        }
    }
    Ok(f.hurricane)
}

pub static HURRICANES: LazyLock<Vec<Row>> = LazyLock::new(|| parse(include_str!("../../../data/hurricanes.toml")).unwrap_or_else(|e| panic!("{e}")));

/// The row of world body `b`, if it has hurricanes.
pub fn row(w: &World, b: usize) -> Option<&'static Row> {
    let name = &w.rows.get(b)?.name;
    HURRICANES.iter().find(|r| &r.body == name)
}

/// The hurricanes of body `b` told of or blowing at time `t`, by pole.
pub fn all(w: &World, b: usize, t: f64) -> [Option<Now>; 2] {
    let Some(r) = row(w, b) else { return [None; 2] };
    let seed = w.bodies[0].baked_seed().unwrap_or(0);
    [0, 1].map(|p| r.at(seed, p, w.bodies[b].radius, t))
}

/// How hard any blows on body `b` at time `t`, 0 to 1.
pub fn hard(w: &World, b: usize, t: f64) -> f64 {
    all(w, b, t).iter().flatten().fold(0.0, |most: f64, n| if let Storm::On { thick, .. } = n.storm { most.max(thick) } else { most })
}

/// How long until a hurricane reaches `p` (shared coordinates), s: 0 while one blows there, and none that takes longer than its warning. `over` m past its reach
/// still count.
pub fn comes(w: &World, p: DVec3, t: f64, over: f64) -> Option<f64> {
    let b = w.frame_at(p);
    let (r, body) = (row(w, b)?, &w.bodies[b]);
    let rel = p - body.centre;
    if rel.length() > body.radius + HIGH {
        return None;
    }
    let d = rel.normalize_or_zero();
    let there = |t: f64| all(w, b, t).iter().flatten().any(|n| matches!(n.storm, Storm::On { .. }) && (n.eye - d).length() * body.radius < r.reach_m + over);
    if there(t) {
        return Some(0.0);
    }
    // (none now and none by the warning's end: a hurricane is longer than that)
    if [t, t + r.warn_s].iter().all(|t| all(w, b, *t).iter().flatten().all(|n| !matches!(n.storm, Storm::On { .. }))) {
        return None;
    }
    (1..=r.warn_s as usize).map(|s| s as f64).find(|s| there(t + s))
}

fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The one that blows at `p` (shared coordinates): how hard there, 0 to 1, how far out of its eye `p` lies, 0 to 1 of its reach, its eye and its row.
fn here(w: &World, p: DVec3) -> Option<(f64, f64, DVec3, &'static Row)> {
    // (between two worlds it is in the frame of none)
    let b = w.frame_at(p);
    let body = w.bodies.get(b)?;
    let (r, rel) = (row(w, b)?, p - body.centre);
    if rel.length() > body.radius + HIGH {
        return None;
    }
    all(w, b, w.time).into_iter().flatten().find_map(|n| {
        let Storm::On { thick, .. } = n.storm else { return None };
        let off = (rel.normalize_or_zero() - n.eye).length() * body.radius / r.reach_m;
        (off < 1.0).then_some((thick, off, n.eye, r))
    })
}

/// How hard it rains of a hurricane at `p`, 0 to 1.
pub fn rain(w: &World, p: DVec3) -> f64 {
    here(w, p).map_or(0.0, |(thick, off, ..)| thick * ease((1.0 - off) / 0.4))
}

/// The wind of a hurricane at `p` under the open sky, m/s: round its eye against the clock in the north and with it in the south, none in the eye, hardest a
/// quarter of its reach out, in gusts.
pub fn wind(w: &World, p: DVec3) -> DVec3 {
    let Some((thick, off, eye, r)) = here(w, p) else { return DVec3::ZERO };
    let up = (p - w.bodies[w.frame_at(p)].centre).normalize_or_zero();
    let round = eye.cross(up).normalize_or_zero() * eye.z.signum();
    let fast = ease((off - 0.04) / 0.2) * ease((1.0 - off) / 0.7) * thick;
    let gust = 0.85 + 0.15 * (w.time * 0.9 + p.x * 0.02).sin_same() * (w.time * 0.37 + p.y * 0.015).cos_same();
    round * (r.wind * fast * gust)
}

/// `wind` as who is at `p` feels it: none under a roof, in a ship's hull or under the ground.
pub fn felt(w: &World, p: DVec3) -> DVec3 {
    let v = wind(w, p);
    if v == DVec3::ZERO || w.in_a_hull(p) || crate::duststorm::roofed(w, w.block_at(p + crate::phys::up(w, p) * 1.2)) {
        return DVec3::ZERO;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads_and_refuses_nonsense() {
        let text = include_str!("../../../data/hurricanes.toml");
        for (a, b) in [("\"Titan\"", "\"Terra\""), ("\"Titan\"", "\"Luna\""), ("hours = 4.0", "hours = 48.0"), ("rise_s = 40.0", "rise_s = 200.0"), ("wind = 14.0", "wind = 90.0")] {
            assert!(text.contains(a) && parse(&text.replacen(a, b, 1)).is_err(), "{b}");
        }
    }

    /// One a window by each pole, over the seas, told ahead where it will begin; its eye goes on without a jump.
    #[test]
    fn one_a_window_by_each_pole() {
        let (r, ball) = (&HURRICANES[0], 3100.0);
        for pole in [0, 1] {
            let (mut told, mut on, mut was) = (0, 0, None::<Now>);
            for t in 0..(10.0 * r.window()) as usize {
                let now = r.at(7, pole, ball, t as f64);
                if let Some(n) = now {
                    assert!((n.eye.length() - 1.0).abs() < 1e-9 && n.eye.z.abs() > 0.79 && (n.eye.z > 0.0) == (pole == 0));
                    if let Some(w) = was {
                        assert!((n.eye - w.eye).length() * ball < r.moves + 0.01, "no jump");
                    }
                    if matches!(n.storm, Storm::Warn(_)) { told += 1 } else { on += 1 }
                }
                was = now;
            }
            assert!((told as f64 - 10.0 * r.warn_s).abs() <= 10.0 && (on as f64 - 10.0 * r.length()).abs() <= 10.0, "{told} {on}");
        }
    }
}
