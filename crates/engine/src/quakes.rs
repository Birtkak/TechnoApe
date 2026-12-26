//! Quakes (`data/quakes.toml`; the developer, 2026-12-24: every world its real tectonics): each living world shakes at times and places that follow
//! from its map's seed and the world's clock alone, as the dust storms' (`duststorm`): nothing is saved or sent, and the server does no work for
//! them. They shake the view and are heard; they never harm anything. What does change the ground lies in marked areas (`vents::Kind::Slips`
//! and `Cracks`, whose number and depth are this table's too).
use crate::same::Same;
use crate::world::World;
use glam::DVec3;
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub body: String,
    pub name: String,
    pub every_s: f64,
    pub strength: [f64; 2],
    pub reach_m: f64,
    pub lasts_s: f64,
    #[serde(default)]
    pub slips: usize,
    #[serde(default)]
    pub slip_m: f64,
    #[serde(default)]
    pub cracks: usize,
    #[serde(default)]
    pub crack_m: f64,
    /// How many more slips and cracks a world has from generation `world::HARSH` on.
    #[serde(default)]
    pub more: [usize; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    quake: Vec<Row>,
}

pub fn parse(text: &str) -> Result<Vec<Row>, String> {
    let f: File = toml::from_str(text).map_err(|e| format!("data/quakes.toml: {e}"))?;
    for (i, r) in f.quake.iter().enumerate() {
        let bad = |why: &str| Err(format!("data/quakes.toml: '{}': {why}", r.body));
        if !crate::bodies::BODIES.iter().any(|b| b.name == r.body && !b.gas()) {
            return bad("no such body with ground in data/bodies.toml");
        }
        if f.quake[..i].iter().any(|o| o.body == r.body) {
            return bad("it is there twice");
        }
        if !(r.every_s >= 60.0 && r.every_s.is_finite()) || !(r.reach_m > 0.0 && r.reach_m.is_finite()) || !(r.lasts_s > 0.0 && r.lasts_s * DIES <= r.every_s) {
            return bad("every_s is 60 or more, reach_m over 0, and a quake has died away before the next is due");
        }
        if !(r.strength[0] > 0.0 && r.strength[0] <= r.strength[1] && r.strength[1] <= 1.0) || r.name.is_empty() {
            return bad("strength is the weakest and the strongest, over 0 to 1, and it has a name");
        }
        if r.slips + r.more[0] > 24 || r.cracks + r.more[1] > 24 || r.slips == 0 && r.more[0] > 0 || r.cracks == 0 && r.more[1] > 0 || r.slips > 0 && !(0.5..=6.0).contains(&r.slip_m) || r.cracks > 0 && !(2.0..=12.0).contains(&r.crack_m) {
            return bad("at most 24 slips and cracks, 0.5 to 6 m and 2 to 12 m deep");
        }
    }
    Ok(f.quake)
}

pub static QUAKES: LazyLock<Vec<Row>> = LazyLock::new(|| parse(include_str!("../../../data/quakes.toml")).unwrap_or_else(|e| panic!("{e}")));

/// A quake is over after this many of its `lasts_s`.
const DIES: f64 = 5.0;
/// How long it takes to come up to its full strength, s.
const RISES_S: f64 = 2.0;

/// The row of the world of this name; None: a dead one.
pub fn row(name: &str) -> Option<&'static Row> {
    QUAKES.iter().find(|r| r.body == name)
}

/// One quake: when, where over the ground and how strong.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quake {
    pub start: f64,
    pub dir: DVec3,
    /// 0 to 1.
    pub strength: f64,
}

fn share(seed: u64, k: u64, salt: u64) -> f64 {
    let mut h = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ salt.wrapping_mul(0xd6e8_feb8_6659_fd93) ^ 0x5155_414b;
    for m in [0xbf58_476d_1ce4_e5b9u64, 0x94d0_49bb_1331_11eb] {
        h = (h ^ (h >> 30)).wrapping_mul(m);
    }
    ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

impl Row {
    /// The quake of window `k` of a world whose map's seed is `seed`, two in three of them within a tenth of a turn of one of `faults`, the
    /// places its crust moves at.
    pub fn quake(&self, seed: u64, k: u64, faults: &[DVec3]) -> Quake {
        let u = |salt| share(seed, k, salt);
        let start = k as f64 * self.every_s + (u(1) * (self.every_s - self.lasts_s * DIES)).floor();
        let (z, a) = (2.0 * u(2) - 1.0, std::f64::consts::TAU * u(3));
        let any = DVec3::new((1.0 - z * z).sqrt() * a.cos_same(), (1.0 - z * z).sqrt() * a.sin_same(), z);
        let dir = match faults.get((u(4) * faults.len() as f64) as usize) {
            Some(f) if u(5) < 0.67 => (*f + any * 0.3).normalize(),
            _ => any,
        };
        // (many weak ones, few strong)
        Quake { start, dir, strength: self.strength[0] + (self.strength[1] - self.strength[0]) * u(6).powi_same(3) }
    }
    /// How hard the ground shakes `far` m along it from quake `q` at world time `t`, 0 to 1.
    pub fn felt(&self, q: &Quake, far: f64, t: f64) -> f64 {
        let s = t - q.start;
        if !(0.0..self.lasts_s * DIES).contains(&s) {
            return 0.0;
        }
        let swell = if s < RISES_S { s / RISES_S } else { (-(s - RISES_S) / self.lasts_s).exp_same() };
        q.strength * swell * (1.0 - far / self.reach(q)).clamp(0.0, 1.0)
    }
    /// How far off it is felt, m.
    pub fn reach(&self, q: &Quake) -> f64 {
        self.reach_m * (q.strength / self.strength[1]).sqrt()
    }
}

impl World {
    /// The quake of the window now on body `b`, over or still to come, with its table row; None on a dead world or one whose ground is not here.
    pub fn quake_now(&self, b: usize) -> Option<(&'static Row, Quake)> {
        self.quake_in(b, 0)
    }
    /// The one `ahead` windows on.
    pub fn quake_in(&self, b: usize, ahead: u64) -> Option<(&'static Row, Quake)> {
        self.quake_of(b, |k| Some(k + ahead))
    }
    /// The one of the window before; None in the first.
    pub fn quake_before(&self, b: usize) -> Option<(&'static Row, Quake)> {
        self.quake_of(b, |k| k.checked_sub(1))
    }
    fn quake_of(&self, b: usize, window: impl Fn(u64) -> Option<u64>) -> Option<(&'static Row, Quake)> {
        let body = self.bodies.get(b)?;
        let row = row(&body.name)?;
        let seed = body.map()?.seed as u64;
        Some((row, row.quake(seed, window((self.time.max(0.0) / row.every_s) as u64)?, body.faults())))
    }
    /// How hard the ground shakes under `p` now, 0 to 1.
    pub fn shakes(&self, p: DVec3) -> f64 {
        let b = self.frame_at(p);
        let Some((row, q)) = self.quake_now(b) else { return 0.0 };
        let body = &self.bodies[b];
        row.felt(&q, (p - body.centre).normalize_or_zero().dot(q.dir).clamp(-1.0, 1.0).acos_same() * body.radius, self.time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads_and_refuses_nonsense() {
        assert!(row("Luna").is_some() && row("Callisto").is_none() && row("Jupiter").is_none());
        let text = include_str!("../../../data/quakes.toml");
        for (a, b) in [("body = \"Luna\"", "body = \"Jupiter\""), ("body = \"Luna\"", "body = \"Mars\""), ("every_s = 2700.0", "every_s = 100.0"), ("strength = [0.05, 0.45]", "strength = [0.5, 0.45]"), ("slip_m = 2.0", "slip_m = 20.0")] {
            assert!(text.contains(a) && parse(&text.replacen(a, b, 1)).is_err(), "{b}");
        }
    }

    /// One in each window, whole within it; many weak ones and few strong; most of them near the faults; felt less the farther off and the later.
    #[test]
    fn a_quake_a_window_mostly_weak_and_near_a_fault() {
        for r in QUAKES.iter() {
            let faults = [DVec3::X, DVec3::Z];
            let all: Vec<Quake> = (0..600).map(|k| r.quake(7, k, &faults)).collect();
            for (k, q) in all.iter().enumerate() {
                assert!((k as f64 * r.every_s..=(k + 1) as f64 * r.every_s - r.lasts_s * DIES).contains(&q.start) && q.dir.is_normalized());
                assert!((r.strength[0]..=r.strength[1]).contains(&q.strength));
                let at = |far: f64, s: f64| r.felt(q, far, q.start + s);
                assert!(at(0.0, -1.0) == 0.0 && at(0.0, r.lasts_s * DIES) == 0.0 && at(r.reach(q), 3.0) == 0.0);
                assert!((at(0.0, RISES_S) - q.strength).abs() < 1e-9 && at(0.0, 3.0) > at(0.5 * r.reach(q), 3.0) && at(0.0, 3.0) > at(0.0, 3.0 + r.lasts_s));
            }
            let mid = 0.5 * (r.strength[0] + r.strength[1]);
            let strong = all.iter().filter(|q| q.strength > mid).count();
            let near = all.iter().filter(|q| faults.iter().any(|f| f.dot(q.dir) > 0.9)).count();
            assert!((60..200).contains(&strong) && near > 380, "{}: {strong} strong, {near} near a fault", r.body);
        }
    }
}
