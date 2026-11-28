//! Animals watch the player (ADR 0269): a calm one near this player turns its neck (or head) after them, eased,
//! as far as a neck goes. Drawn only: the server's minds are unchanged.

use glam::DVec3;

/// How near a player is watched, m.
pub const WATCH_M: f64 = 14.0;
/// The most a neck turns either way, radians (70 degrees).
pub const MAX_TURN: f32 = 1.22;
/// How fast the turn follows, a second (most of the way in half a second).
const EASE: f64 = 4.0;

/// The turn a calm animal's neck wants (radians, towards its right positive, as the model's `+x` from `+z`):
/// `act` is `herds::Mind` as a number (stand, graze and wander watch; flee, sleep and charge do not), `rel`
/// the player from its feet, `up` and `fwd` its own. 0 when out of `WATCH_M`, or straight behind it.
pub fn target(act: u8, rel: DVec3, up: DVec3, fwd: DVec3) -> f32 {
    if !matches!(act, 0..=2) || rel.length() > WATCH_M {
        return 0.0;
    }
    let z = (fwd - up * fwd.dot(up)).normalize_or_zero();
    let x = up.cross(z);
    let a = rel.dot(x).atan2(rel.dot(z)) as f32;
    // straight behind: it does not wring its neck round, it lets them go
    if a.abs() > 2.4 {
        return 0.0;
    }
    a.clamp(-MAX_TURN, MAX_TURN)
}

/// An idle animal's glance (ADR 0270): with nobody to watch, a standing one looks about now and then. Held turns,
/// each 3 to 8 s long, half of them straight ahead and the rest 0.3 to 0.9 radians either way, from a hash of its
/// `id` and the hold's number, so it needs no state and each animal keeps its own time. `t` seconds.
pub fn glance(id: u32, t: f64) -> f32 {
    let h = |k: u64| {
        let mut x = (id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ k.wrapping_mul(0xD1B5_4A32_D192_ED03);
        x ^= x >> 31;
        x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        (x ^ (x >> 29)) as f64 / u64::MAX as f64
    };
    // the holds are 5.5 s apart on the mean, each its own length round that
    let k = (t / 5.5).floor().max(0.0) as u64;
    let start = k as f64 * 5.5 + h(2 * k) * 2.5;
    let k = if t < start { k.saturating_sub(1) } else { k };
    let r = h(2 * k + 1);
    if r < 0.5 {
        0.0
    } else {
        let side = if r < 0.75 { 1.0 } else { -1.0 };
        side * (0.3 + 0.6 * h(4 * k + 7)) as f32
    }
}

/// The turn now, eased from `was` towards `want` over `dt` seconds.
pub fn ease(was: f32, want: f32, dt: f64) -> f32 {
    was + (want - was) * (1.0 - (-EASE * dt).exp()) as f32
}

/// The part a model's watch turns: its `neck` under a parent other than its head, else a `head` that has a parent
/// (a snake's head is its root: it has none to turn).
pub fn part(names: &[(&str, &str)]) -> Option<usize> {
    names.iter().position(|(n, p)| *n == "neck" && !p.is_empty() && *p != "head").or_else(|| names.iter().position(|(n, p)| *n == "head" && !p.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calm_animal_turns_after_a_player_near() {
        let (up, fwd) = (DVec3::Y, DVec3::Z);
        // a player 5 m off to its right (+x): a right turn, as far as the neck goes
        assert!((target(0, DVec3::new(5.0, 0.0, 0.0), up, fwd) - MAX_TURN).abs() < 1e-5);
        // ahead and a bit left: a small left turn
        let t = target(1, DVec3::new(-1.0, 0.0, 5.0), up, fwd);
        assert!(t < -0.15 && t > -0.25, "{t}");
        // far, behind, or running or asleep: none
        assert_eq!(target(0, DVec3::new(20.0, 0.0, 0.0), up, fwd), 0.0);
        assert_eq!(target(0, DVec3::new(0.3, 0.0, -5.0), up, fwd), 0.0);
        assert_eq!(target(3, DVec3::new(5.0, 0.0, 0.0), up, fwd), 0.0);
        assert_eq!(target(4, DVec3::new(5.0, 0.0, 0.0), up, fwd), 0.0);
    }

    #[test]
    fn an_idle_one_looks_about_now_and_then() {
        // over five minutes: about half the time ahead, the rest held turns both ways, within a neck's reach
        let g: Vec<f32> = (0..3000).map(|i| glance(7, i as f64 * 0.1)).collect();
        let ahead = g.iter().filter(|x| **x == 0.0).count();
        assert!((900..2100).contains(&ahead), "{ahead}");
        assert!(g.iter().any(|x| *x > 0.3) && g.iter().any(|x| *x < -0.3));
        assert!(g.iter().all(|x| x.abs() <= 0.9 + 1e-6));
        // held: it changes a few dozen times, not every frame
        let changes = g.windows(2).filter(|w| w[0] != w[1]).count();
        assert!((10..90).contains(&changes), "{changes}");
        // each its own time
        assert_ne!((0..300).map(|i| glance(8, i as f64)).collect::<Vec<_>>(), (0..300).map(|i| glance(7, i as f64)).collect::<Vec<_>>());
    }

    #[test]
    fn the_turn_follows_smoothly() {
        let mut y = 0.0;
        for _ in 0..30 {
            y = ease(y, 1.0, 1.0 / 60.0);
        }
        // half a second: most of the way, not all
        assert!(y > 0.8 && y < 0.95, "{y}");
    }

    #[test]
    fn the_neck_or_else_the_head() {
        assert_eq!(part(&[("body", ""), ("neck", "body"), ("head", "neck")]), Some(1));
        assert_eq!(part(&[("body", ""), ("head", "body")]), Some(1));
        assert_eq!(part(&[("head", ""), ("neck", "head"), ("middle", "neck")]), None);
    }
}
