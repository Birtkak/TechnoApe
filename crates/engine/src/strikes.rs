//! Showers of meteorites on the worlds without air (`data/strikes.toml`; the developer, 2026-12-26: "is environment on alien worlds harsh enough"). When one
//! comes to a walker, and where round them its meteorites land, is worked out from the world's seed, the walker and the clock. The flight and the crater
//! are `/meteor`'s (`impact`), sent and judged by `server::skyfall`; the home's own rare falls are `meteorites`.
use crate::impact::{self, Strike};
use crate::same::Same;
use crate::world::{Block, World};
use glam::DVec3;
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub warn_s: f64,
    pub apart_s: f64,
    pub first_m: [f64; 2],
    pub rest_m: [f64; 2],
    pub crater_m: [f64; 2],
    pub hurts: u8,
    pub reach: f64,
    pub clear_m: f64,
    world: Vec<Row>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub body: String,
    pub every_s: f64,
    pub most: u64,
}

/// The most meteorites of one shower: each is a flight on the tick.
const MOST: u64 = 6;

impl Params {
    pub fn parse(text: &str) -> Result<Params, String> {
        let p: Params = toml::from_str(text).map_err(|e| format!("data/strikes.toml: {e}"))?;
        let span = |r: [f64; 2]| r[0] > 0.0 && r[0] <= r[1] && r[1].is_finite();
        if ![p.first_m, p.rest_m, p.crater_m].into_iter().all(span) || p.crater_m[0] < impact::PIT_M || p.crater_m[1] >= impact::ONE_TICK {
            return Err("data/strikes.toml: first_m, rest_m and crater_m are the least and the most, over 0; a crater 3 m to under 40".into());
        }
        if !(5.0..=120.0).contains(&p.warn_s) || !(0.5..=30.0).contains(&p.apart_s) || !(1.0..=6.0).contains(&p.reach) || !(p.clear_m >= p.reach * p.crater_m[1] / 2.0) {
            return Err("data/strikes.toml: warn_s 5 to 120, apart_s 0.5 to 30, reach 1 to 6, and clear_m farther than a strike reaches".into());
        }
        for (i, r) in p.world.iter().enumerate() {
            let bad = |why: &str| Err(format!("data/strikes.toml: '{}': {why}", r.body));
            if !crate::bodies::BODIES.iter().any(|b| b.name == r.body && !b.home && !b.gas() && !b.air) || p.world[..i].iter().any(|o| o.body == r.body) {
                return bad("a world with ground and without air, once");
            }
            if !(r.every_s >= 120.0 && r.every_s.is_finite()) || !(1..=MOST).contains(&r.most) {
                return bad("every_s 120 or more, most 1 to 6");
            }
        }
        Ok(p)
    }
}

pub static STRIKES: LazyLock<Params> = LazyLock::new(|| Params::parse(include_str!("../../../data/strikes.toml")).unwrap_or_else(|e| panic!("{e}")));

/// The row of the world of this name; None where none fall.
pub fn row(name: &str) -> Option<&'static Row> {
    STRIKES.world.iter().find(|r| r.body == name)
}

/// One meteorite of a shower: how far from the walker and which way (radians east of north) it lands, the way it comes from, how wide its crater is, as a
/// share of the way from the least to the most, and the s after the warning's end it strikes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rock {
    pub far: f64,
    pub way: f64,
    pub from: f64,
    pub wide: f64,
    pub speed: f64,
    pub angle: f64,
    pub after: f64,
}

fn share(seed: u64, k: u64) -> f64 {
    let mut h = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for m in [0xbf58_476d_1ce4_e5b9u64, 0x94d0_49bb_1331_11eb] {
        h = (h ^ (h >> 30)).wrapping_mul(m);
    }
    ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

impl Row {
    /// The window whose shower for walker `who` is told in the clock's step (t0, t1], if one is. A clock that jumped a window or more has none.
    pub fn due(&self, seed: i32, who: u32, t0: f64, t1: f64) -> Option<u64> {
        if !(t1 > t0 && t1 - t0 < self.every_s) {
            return None;
        }
        let k = (t1.max(0.0) / self.every_s) as u64;
        (k.saturating_sub(1)..=k).find(|&k| {
            let t = (k as f64 + share(salt(seed, who, k), 0)) * self.every_s;
            t > t0 && t <= t1
        })
    }
    /// The meteorites of walker `who`'s shower in window `k`.
    pub fn shower(&self, seed: i32, who: u32, k: u64) -> Vec<Rock> {
        let (p, s) = (&*STRIKES, salt(seed, who, k));
        let n = 1 + ((share(s, 1) * self.most as f64) as u64).min(self.most - 1);
        (0..n)
            .map(|n| {
                let u = |i: u64| share(s, 16 + n * 8 + i);
                let [least, most] = if n == 0 { p.first_m } else { p.rest_m };
                Rock {
                    far: least + (most - least) * u(0),
                    way: std::f64::consts::TAU * u(1),
                    from: std::f64::consts::TAU * u(2),
                    wide: u(3),
                    speed: 1200.0 + 800.0 * u(4),
                    angle: 40.0 + 35.0 * u(5),
                    after: n as f64 * p.apart_s,
                }
            })
            .collect()
    }
}

fn salt(seed: i32, who: u32, k: u64) -> u64 {
    (seed as u32 as u64) ^ ((who as u64) << 32) ^ k.wrapping_mul(0xd6e8_feb8_6659_fd93) ^ 0x5354_524b
}

impl Rock {
    /// The strike that digs its crater in ground of strength `y` Pa pulling `g` m/s2, on a world `radius` m in radius.
    pub fn strike(&self, g: f64, y: f64, radius: f64) -> Strike {
        let [least, most] = STRIKES.crater_m;
        let wide = (least + (most - least) * self.wide).min((0.05 * radius).max(least));
        let mut s = Strike { size: 1.0, speed: self.speed, angle: self.angle };
        // (a crater is nearly in proportion to the rock)
        for _ in 0..6 {
            s.size = (s.size * wide / impact::crater_m(&s, g, y).max(0.01)).clamp(0.1, 4.0);
        }
        s
    }
}

/// How far from its middle a strike whose crater is `radius` m in radius harms anyone, m.
pub fn reach(radius: f64) -> f64 {
    radius * STRIKES.reach
}

/// The health a strike `far` m off takes, its crater `radius` m in radius.
pub fn harm(far: f64, radius: f64) -> u8 {
    if far < radius {
        return crate::vitals::MAX;
    }
    let left = 1.0 - (far - radius) / (reach(radius) - radius);
    (STRIKES.hurts as f64 * left.max(0.0)).ceil() as u8
}

/// The radius of the crater a rock `size` m wide digs that meets the ground at `at` at velocity `v`, m: the ring drawn round where it will land.
pub fn crater(world: &World, at: Block, v: DVec3, size: f64) -> f64 {
    let up = crate::phys::up(world, world.block_centre(at));
    let angle = (-v.normalize_or_zero().dot(up)).clamp(0.0, 1.0).asin_same().to_degrees();
    let g = world.gravity(world.block_centre(at)).length().max(0.1);
    impact::crater_m(&Strike { size, speed: v.length(), angle }, g, impact::ground_strength(world, at)) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads_and_refuses_nonsense() {
        assert!(row("Luna").is_some() && row("Io").is_none() && row("Terra").is_none());
        let text = include_str!("../../../data/strikes.toml");
        for (a, b) in [("body = \"Luna\"", "body = \"Venus\""), ("body = \"Luna\"", "body = \"Terra\""), ("body = \"Luna\"", "body = \"Ceres\""), ("every_s = 1200.0", "every_s = 1.0"), ("most = 2", "most = 0"), ("clear_m = 50.0", "clear_m = 10.0"), ("crater_m = [6.0, 13.0]", "crater_m = [13.0, 6.0]")] {
            assert!(text.contains(a) && Params::parse(&text.replacen(a, b, 1)).is_err(), "{b}");
        }
    }

    /// One shower a window for each walker, at a time of their own, however the clock steps; none over a jump of the clock.
    #[test]
    fn a_shower_a_window_for_each_walker() {
        let r = row("Callisto").unwrap();
        let count = |who: u32, step: f64| (0..(40.0 * r.every_s / step) as u64).filter(|&n| r.due(7, who, n as f64 * step, (n + 1) as f64 * step).is_some()).count();
        assert_eq!((count(1, 1.0), count(1, 0.05), count(2, 1.0)), (40, 40, 40));
        let first = |who| (0..r.every_s as u64).find(|&n| r.due(7, who, n as f64, n as f64 + 1.0).is_some());
        assert_ne!(first(1), first(2));
        assert_eq!(r.due(7, 1, 0.0, 5.0 * r.every_s), None);
        let sizes: std::collections::BTreeSet<usize> = (0..200).map(|k| r.shower(7, 1, k).len()).collect();
        assert_eq!(sizes, (1..=r.most as usize).collect());
    }

    /// Whatever it meets, dust, ice or hard rock, on a moon or a planet, its crater is as wide as it was meant to be; what it harms ends well short of what is
    /// kept clear, and a walker has time to get out of it.
    #[test]
    fn its_crater_is_as_wide_as_meant_on_any_ground() {
        let p = &*STRIKES;
        for name in ["regolith", "ice", "basalt", "hard ice", "mercury regolith"] {
            let y = impact::strength(crate::blocks::BLOCKS.id(name));
            for (g, radius) in [(1.5, 90.0), (1.9, 2100.0), (8.1, 3300.0)] {
                for rock in (0..40).flat_map(|k| row("Ceres").unwrap().shower(3, 1, k)) {
                    let d = impact::crater_m(&rock.strike(g, y, radius), g, y);
                    let most = p.crater_m[1].min((0.05 * radius).max(p.crater_m[0]));
                    assert!((p.crater_m[0] * 0.9..=most * 1.1).contains(&d), "{name}, g {g}: {d}");
                    assert!(reach(d / 2.0) < p.clear_m);
                }
            }
        }
        assert!(reach(p.crater_m[1] / 2.0) < p.warn_s * 2.0, "out of it at a slow walk");
        assert!(harm(1.0, 5.0) == crate::vitals::MAX && harm(5.0, 5.0) == p.hurts && harm(10.0, 5.0) < p.hurts && harm(15.0, 5.0) == 0);
    }
}
