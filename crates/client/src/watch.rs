//! Animals watch the player (ADR 0269): a calm one near this player turns its neck (or head) after them, eased,
//! as far as a neck goes; and a body comes round to its heading in a moment, never at once (`turn_to`). Drawn only:
//! the server's minds are unchanged.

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

/// How fast a drawn body comes round to its heading, a second, and the most it turns, radians a second.
const TURN: f64 = 9.0;
const TURN_MAX: f64 = 7.0;

/// The angle from heading `z` (a unit tangent) to `want` about `up`, towards the right positive.
pub fn angle(z: DVec3, want: DVec3, up: DVec3) -> f64 {
    want.dot(up.cross(z)).atan2(want.dot(z))
}

/// The heading drawn now: `was` brought round towards `want` about `up` over `dt` seconds, the short way. The server's
/// animals turn at once, a player as fast as the mouse.
pub fn turn_to(was: DVec3, want: DVec3, up: DVec3, dt: f64) -> DVec3 {
    let z = was.reject_from(up).normalize_or_zero();
    let want = want.reject_from(up).normalize_or_zero();
    if z == DVec3::ZERO || want == DVec3::ZERO {
        return want;
    }
    let a = angle(z, want, up);
    let step = (a * (1.0 - (-TURN * dt).exp())).clamp(-TURN_MAX * dt, TURN_MAX * dt);
    z * step.cos() + up.cross(z) * step.sin()
}

/// A figure's body after its look: as `turn_to`, and never further behind than its head turns, so a fast spin drags it
/// along and it never goes back the other way round.
pub fn follow(was: DVec3, look: DVec3, up: DVec3, dt: f64) -> DVec3 {
    let z = turn_to(was, look, up, dt);
    let a = angle(z, look, up);
    let over = a - a.clamp(-MAX_TURN as f64, MAX_TURN as f64);
    z * over.cos() + up.cross(z) * over.sin()
}

/// Where the body of player `id` is turned on body `body` (`follow`'s last word in `turned`), its look `fwd` until one is known: what its
/// figure, its shadow and its fall go by.
pub fn facing(turned: &std::collections::HashMap<u32, (usize, DVec3)>, id: u32, body: usize, fwd: DVec3) -> DVec3 {
    // (a heading in another body's frame says nothing in this one)
    turned.get(&id).filter(|t| t.0 == body).map_or(fwd, |t| t.1)
}

/// The part a model's watch turns: its `neck` under a parent other than its head, else a `head` that has a parent
/// (a snake's head is its root: it has none to turn).
pub fn part(names: &[(&str, &str)]) -> Option<usize> {
    names.iter().position(|(n, p)| *n == "neck" && !p.is_empty() && *p != "head").or_else(|| names.iter().position(|(n, p)| *n == "head" && !p.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-16: an animal's heading changes by a quarter or a half turn in one tick; its body comes round to it.
    #[test]
    fn a_body_comes_round_to_its_heading_the_short_way() {
        let up = DVec3::Y;
        let at = |deg: f64| DVec3::new(deg.to_radians().sin(), 0.0, deg.to_radians().cos());
        for (from, to) in [(0.0, 90.0), (170.0, -170.0), (0.0, 180.0), (20.0, -60.0)] {
            let (mut z, want) = (at(from), at(to));
            let mut left = angle(z, want, up).abs();
            assert!((turn_to(z, want, up, 1.0 / 120.0).angle_between(z)) < 0.06, "no jump in a frame, {from} to {to}");
            for _ in 0..120 {
                z = turn_to(z, want, up, 1.0 / 120.0);
                let now = angle(z, want, up).abs();
                assert!(now <= left + 1e-9 && (z.length() - 1.0).abs() < 1e-6, "never away from it");
                left = now;
            }
            assert!(left < 0.02, "there within a second, {from} to {to}: {left}");
        }
        // the frame rate does not change the turn; and looking straight up has no heading to give
        let run = |n: usize| (0..n).fold(at(0.0), |z, _| turn_to(z, at(40.0), up, 0.2 / n as f64));
        assert!(run(6).angle_between(run(48)) < 0.02);
        assert!(turn_to(at(0.0), up, up, 0.01).is_finite());
        // a spin of 360 degrees in 0.3 s: the body goes round after it, always the same way, its head never off its neck
        let mut z = at(0.0);
        for k in 1..=36 {
            let look = at(10.0 * k as f64);
            let now = follow(z, look, up, 1.0 / 120.0);
            assert!(angle(z, now, up) > 0.0 && angle(now, look, up).abs() <= MAX_TURN as f64 + 1e-9, "frame {k}");
            z = now;
        }
    }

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
