//! Titan's rain (ADR 0653): showers of methane that come and go by a schedule of the seed and the world's clock alone, as the dust
//! storms' (`duststorm`), so the client works it out with no word on the wire. A few hang over her at any time, most of them
//! by the poles, where her seas lie. The drops are great and slow: her pull is weak and her air thick.
use crate::same::Same;
use crate::world::World;
use glam::DVec3;

/// How many showers there are at a time, how long each lasts, s, and how wide it is, m.
const SHOWERS: u64 = 14;
const LASTS: f64 = 540.0;
const WIDE: f64 = 850.0;
/// How fast a drop falls, m/s (a centimetre wide, as Titan's are thought to: 1.6).
pub const FALLS: f64 = 1.8;

fn hash(seed: u64, k: u64, i: u64) -> [f64; 3] {
    let mut h = seed ^ k.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ i.wrapping_mul(0xd6e8_feb8_6659_fd93) ^ 0x4d45_5448;
    std::array::from_fn(|_| {
        h = h.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    })
}

/// How hard it rains methane at direction `d` on a ball of radius `r` m at world time `t`: 0 none, 1 the middle of a shower.
pub fn shower(seed: u64, d: DVec3, r: f64, t: f64) -> f64 {
    (0..SHOWERS).fold(0.0, |most: f64, i| {
        // (each its own time to begin, so they never change all at once)
        let at = t / LASTS + i as f64 / SHOWERS as f64;
        let [lon, lat, _] = hash(seed, at.floor() as i64 as u64, i);
        // (two in three past 50 degrees, north and south)
        let z = if i % 3 == 0 { 1.5 * lat - 0.75 } else { (0.77 + 0.23 * lat) * if i % 3 == 1 { 1.0 } else { -1.0 } };
        let (s, c) = (lon * std::f64::consts::TAU).sin_cos_same();
        let mid = DVec3::new(c * (1.0 - z * z).sqrt(), s * (1.0 - z * z).sqrt(), z);
        let off = (d - mid).length() * r / WIDE;
        let x = at.fract();
        let edge = |v: f64| { let v = v.clamp(0.0, 1.0); v * v * (3.0 - 2.0 * v) };
        most.max(edge((1.0 - off) / 0.35) * edge(x.min(1.0 - x) / 0.12))
    })
}

/// How hard it rains methane at `p` (shared coordinates): 0 on every world without lakes of it.
pub fn rain(w: &World, p: DVec3) -> f64 {
    // (between two worlds it is in the frame of none)
    let Some(b) = w.bodies.get(w.frame_at(p)).filter(|b| b.lakes.is_some() && b.air) else { return 0.0 };
    let r = p - b.centre;
    // (it falls from haze some 600 m up)
    if r.length() > b.radius + 600.0 {
        return 0.0;
    }
    // (the storm that fills a valley, `floods`, over the showers)
    shower(w.bodies[0].baked_seed().unwrap_or(0), r.normalize(), b.radius, w.time).max(w.flood_rain(w.frame_at(p), r.normalize())).max(crate::hurricane::rain(w, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Showers come and go without a jump, wet a small part of the world at a time, and more of it by the poles.
    #[test]
    fn showers_come_and_go() {
        let r = 3000.0;
        let dirs: Vec<DVec3> = (0..2000).map(|k| {
            let z: f64 = 1.0 - 2.0 * (k as f64 + 0.5) / 2000.0;
            let a = k as f64 * 2.399963;
            DVec3::new(a.cos() * (1.0 - z * z).sqrt(), a.sin() * (1.0 - z * z).sqrt(), z)
        }).collect();
        let (mut pole, mut belt, mut n) = (0.0, 0.0, 0.0);
        for k in 0..60 {
            let t = k as f64 * 97.0;
            for d in &dirs {
                let v = shower(7, *d, r, t);
                assert!((shower(7, *d, r, t + 1.0) - v).abs() < 0.05, "no jump");
                if d.z.abs() > 0.77 { pole += v } else if d.z.abs() < 0.5 { belt += v }
                n += (v > 0.0) as u32 as f64;
            }
        }
        let share = n / (60.0 * dirs.len() as f64);
        assert!((0.05..0.4).contains(&share), "{share} of the world is wet");
        assert!(pole / 0.23 > 3.0 * belt / 0.5, "poles {pole}, belt {belt}");
    }
    /// Between two worlds, in no world's frame, there is no rain (and no crash: bugs/2026-12-24_04-18-49-crash).
    #[test]
    fn no_rain_between_the_worlds() {
        let w = World::new(64, 32, 5);
        let far = w.bodies[0].centre + DVec3::Y * 1e7;
        assert_eq!(w.frame_at(far), crate::world::INERTIAL);
        assert_eq!(rain(&w, far), 0.0);
    }
}
