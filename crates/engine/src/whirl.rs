//! Whirlwinds ([draft] fog, rainbows and comets): the dust devils of hot, dry, sunny ground, on Terra's deserts and
//! Mars. A sight: they move no block, no machine and no player. Functions of the world's clock and the place alone, so
//! every player sees the same ones; the client draws their dust (`client::weather`).
use crate::world::Body;
use glam::DVec3;

/// The ground is cut in squares of this many columns, and time in slots of `SLOT` seconds: each square may have one a
/// slot, which lives its whole life in it.
pub const CELL: i32 = 160;
pub const SLOT: f64 = 120.0;
/// How many squares round the eye's are looked at: two each way, some 350 m.
const AROUND: i32 = 2;
/// The chance of one in a square a slot where the ground is as hot and dry as it gets.
const CHANCE: f64 = 0.11;

/// One of them now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Whirl {
    /// its foot's column, and its direction from the body's centre
    pub face: u8,
    pub col: [i32; 2],
    pub dir: DVec3,
    /// its foot's radius and its height, m
    pub wide: f32,
    pub tall: f32,
    /// 0 to 1: it gathers and dies away
    pub strength: f32,
    /// which way it turns, 1 or -1
    pub turn: f32,
}

/// How fit the air and the ground are for one, 0 to 1: `sun` the sine of the sun's height, `temp` C, `heat` and `wet`
/// the place's climate (`clutter::climate`), `cover` the clouds, `rain` mm an hour, `wind` m/s.
pub fn fit(sun: f32, temp: f32, heat: f32, wet: f32, cover: f32, rain: f32, wind: f32) -> f32 {
    let up = |a: f32, b: f32, x: f32| ((x - a) / (b - a)).clamp(0.0, 1.0);
    if rain > 0.0 { 0.0 } else { up(0.35, 0.6, sun) * up(20.0, 28.0, temp) * up(0.4, 0.65, heat) * (1.0 - up(0.3, 0.5, wet)) * (1.0 - up(0.4, 0.7, cover)) * (1.0 - up(7.0, 11.0, wind)) }
}

/// The whirlwinds round unit direction `at` of body `b` at world time `t`; `fit` says how fit a column is (0 to 1).
pub fn round(b: &Body, seed: u64, at: DVec3, t: f64, fit: impl Fn(u8, i32, i32) -> f32) -> Vec<Whirl> {
    let (face, i, j) = b.locate(at);
    let slot = (t / SLOT).floor();
    let mut out = Vec::new();
    for (di, dj) in (-AROUND..=AROUND).flat_map(|x| (-AROUND..=AROUND).map(move |y| (x, y))) {
        let (ci, cj) = ((i as i32).div_euclid(CELL) + di, (j as i32).div_euclid(CELL) + dj);
        let mut h = seed ^ 0x5748_4952_4c00_0000 ^ (slot as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ ((face as u64) << 48 | (ci as u32 as u64 & 0xffff) << 16 | cj as u32 as u64 & 0xffff).wrapping_mul(0xd6e8_feb8_6659_fd93);
        let mut rnd = || {
            h = h.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let x = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            let x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((x ^ (x >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        };
        let roll = rnd();
        if roll >= CHANCE {
            continue;
        }
        let life = SLOT * (0.45 + 0.5 * rnd());
        let age = (t - slot * SLOT - rnd() * (SLOT - life)) / life;
        if !(0.0..1.0).contains(&age) {
            continue;
        }
        // a slow winding walk that stays in its square
        let (x, y) = (0.3 + 0.4 * rnd(), 0.3 + 0.4 * rnd());
        let (way, bend) = (rnd() * std::f64::consts::TAU, rnd() * 6.0);
        let walk = (age - 0.5) * life * 1.4 / CELL as f64;
        let sway = 0.06 * (age * 9.0 + bend).sin();
        let c = |k: i32, v: f64| ((k as f64 + v) * CELL as f64).floor() as i32;
        let (pi, pj) = ((x + walk * way.cos() - sway * way.sin()) * CELL as f64, (y + walk * way.sin() + sway * way.cos()) * CELL as f64);
        let col = [c(ci, pi / CELL as f64), c(cj, pj / CELL as f64)];
        // (none past the face's edge)
        if col.iter().any(|&k| k < 0 || k >= b.n) {
            continue;
        }
        let good = fit(face as u8, col[0], col[1]) as f64;
        if roll >= CHANCE * good {
            continue;
        }
        let big = rnd();
        let strength = (age / 0.2).min(1.0) * ((1.0 - age) / 0.25).min(1.0);
        out.push(Whirl {
            face: face as u8,
            col,
            dir: b.dir(face, (ci * CELL) as f64 + pi, (cj * CELL) as f64 + pj),
            wide: (0.8 + 2.2 * big * big) as f32,
            tall: (12.0 + 45.0 * big) as f32,
            strength: strength as f32,
            turn: if rnd() < 0.5 { -1.0 } else { 1.0 },
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Some are about on hot dry ground and none where it is not fit; each walks slowly, a step at a time, gathers from
    /// nothing and dies away; the clock and the place alone say where.
    #[test]
    fn they_walk_slowly_over_hot_ground_and_die_away() {
        let w = crate::world::World::new(1536, 32, 1);
        let b = &w.bodies[0];
        let at = b.dir(2, 768.0, 768.0);
        let (mut seen, mut all) = (0, 0);
        let mut last: Vec<Whirl> = Vec::new();
        for k in 0..36_000 {
            let t = k as f64 * 0.1;
            let now = round(b, 7, at, t, |_, _, _| 1.0);
            assert!(round(b, 7, at, t, |_, _, _| 0.0).is_empty());
            all += 1;
            seen += !now.is_empty() as u32;
            for x in &now {
                // (the same one a tenth of a second ago: the nearest)
                match last.iter().map(|y| (y.dir.distance(x.dir) * b.radius, y)).min_by(|a, b| a.0.total_cmp(&b.0)) {
                    Some((d, y)) if d < 3.0 => assert!(d < 0.5 && (x.strength - y.strength).abs() < 0.03, "{d} m in a tenth of a second"),
                    _ => assert!(x.strength < 0.03, "one stands there at once, {}", x.strength),
                }
            }
            last = now;
        }
        let share = seen as f64 / all as f64;
        assert!((0.3..1.0).contains(&share), "one about {share:.2} of the time");
        assert!(fit(0.9, 34.0, 0.9, 0.1, 0.1, 0.0, 3.0) > 0.9);
        for bad in [fit(0.1, 34.0, 0.9, 0.1, 0.1, 0.0, 3.0), fit(0.9, 12.0, 0.9, 0.1, 0.1, 0.0, 3.0), fit(0.9, 34.0, 0.9, 0.8, 0.1, 0.0, 3.0), fit(0.9, 34.0, 0.9, 0.1, 0.1, 1.0, 3.0)] {
            assert_eq!(bad, 0.0);
        }
    }
}
