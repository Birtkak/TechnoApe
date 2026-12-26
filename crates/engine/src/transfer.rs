//! The way between two worlds as real orbits give it, on a faster clock (ADR draft, "Trips go by way of orbits"): out of an orbit round the first world along
//! the curve a burn there throws a ship on, and in along the curve that ends beside an orbit round the goal. A real coast to Luna takes three
//! hours; the developer's trips take minutes, so between the two ends the ship runs along these curves faster than it would, and at the ends as
//! fast as it does: nothing jumps where the real flight begins and ends.
use crate::same::Same;
use crate::world::World;
use glam::DVec3;
use serde::{Deserialize, Serialize};

/// The ends of a crossing (`ship::Crossing`) that begins and ends in an orbit, in axes that do not turn. A crossing without them (an old save's, or
/// from and to worlds too small to go round) goes straight up from the one and straight down on the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ends {
    /// The way it goes where it has burnt, square to the way up there; zero: straight up.
    pub go: DVec3,
    /// Where it comes to, from the goal's middle, and the way it comes from there, square to that; zero: straight down.
    pub to: DVec3,
    pub came: DVec3,
}

/// The least angle between where a ship leaves its orbit and where it is bound, as its cosine (130 degrees): nearer to the goal's side the burn is dear.
pub const WIDE: f64 = -0.642_787_609_686_539_4;
/// A world is gone round at this speed or more, m/s.
const SLOW: f64 = 35.0;
/// The share of a crossing over which it passes from the first world's curve to the goal's.
const JOIN: (f64, f64) = (0.25, 0.75);

/// Whether a ship `gone` of `all` seconds on its way still is on the first world's curve alone: where it comes in can be changed and it does not jump.
pub fn leaving(gone: f64, all: f64) -> bool {
    gone < all * JOIN.0
}

/// How stretched the curve is that has its low point `r` m from a world's middle and comes `d` m from it at the angle whose cosine is `aim`.
fn stretch(r: f64, d: f64, aim: f64) -> f64 {
    ((d - r) / (r - d * aim.min(WIDE))).max(0.01)
}

/// The speed a ship needs at `r` m from the middle of a world of `mu`, going level, to be thrown `d` m out at the angle whose cosine is `aim` (-1:
/// the far side, the cheapest), m/s; also the speed it comes in with from there.
pub fn speed(mu: f64, r: f64, d: f64, aim: f64) -> f64 {
    (mu * (1.0 + stretch(r, d, aim)) / r).sqrt()
}

/// Where a ship is `t` of `all` seconds after it left `off` from the middle of a world of `mu` along `go`, bound `d` m away in the direction whose cosine
/// with `off` is `aim`: at first as fast as it really goes, then ever faster.
fn arm(mu: f64, off: DVec3, go: DVec3, d: f64, aim: f64, t: f64, all: f64) -> DVec3 {
    let r = off.length();
    let up = off.normalize_or(DVec3::Z);
    let x = (t / all).clamp(0.0, 1.0);
    let late = (x * x * x) * (x * x * x);
    if go == DVec3::ZERO {
        return up * (r + (d - r) * late);
    }
    let e = stretch(r, d, aim);
    let (v, k) = (speed(mu, r, d, aim), e * mu / (r * r));
    // (how much further out it is by its own fall: as its curve begins, and never faster than it left)
    let own = |t: f64| 0.5 * k * t * t / (1.0 + 0.5 * k * t / v);
    let share = (0.8 * (d - r) / own(all)).min(1.0);
    let at = r + share * own(t) + (d - r - share * own(all)) * late;
    // (the angle the curve has that far out)
    let less = ((1.0 + e) * (at - r) / (at * e)).clamp(0.0, 2.0);
    up * (at * (1.0 - less)) + go * (at * (less * (2.0 - less)).sqrt())
}

/// Where a ship is after `t` of `all` seconds between the worlds with their middles at `a` and `b` and of `mu.0` and `mu.1`, having left `off` from `a`.
pub fn at(ends: &Ends, mu: (f64, f64), off: DVec3, a: DVec3, b: DVec3, t: f64, all: f64) -> DVec3 {
    let (d, way) = (a.distance(b), (b - a).normalize_or(DVec3::X));
    let out = a + arm(mu.0, off, ends.go, d, off.normalize_or(way).dot(way), t, all);
    let back = b + arm(mu.1, ends.to, ends.came, d, -ends.to.normalize_or(-way).dot(way), all - t, all);
    let k = ((t / all - JOIN.0) / (JOIN.1 - JOIN.0)).clamp(0.0, 1.0);
    out + (back - out) * (k * k * k * (k * (k * 6.0 - 15.0) + 10.0))
}

/// Whether a ship goes round body `b` where crossings begin: a small moon close to its planet holds nothing that far out (past half its Hill sphere), and round a
/// world where that is slower than `SLOW` once round takes a quarter of an hour.
pub fn rounds(w: &World, b: usize) -> bool {
    let m = &w.bodies[b];
    if crate::orbit::mu(w, b) < SLOW * SLOW * (m.radius + crate::ship::CLEAR) {
        return false;
    }
    m.parent == crate::world::INERTIAL || m.radius + crate::ship::CLEAR < m.orbit * (m.interior.mass / (3.0 * w.bodies[m.parent].interior.mass)).cbrt_same() * 0.5
}

/// The best place to leave an orbit from, going from `up` along `go`: how far round it is, radians (0 to pi), with the world bound for at `way`; all
/// three from the world's middle, of length 1. Just past it nearly a whole turn is left.
pub fn round(up: DVec3, go: DVec3, way: DVec3) -> f64 {
    // (where it stands from the far side of the goal, in the plane it goes round in)
    let (x, y) = (-way.dot(up), -way.dot(go));
    y.atan2_same(x).rem_euclid(std::f64::consts::TAU)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ship::Crossing;

    /// From an orbit round every world to one round every other: it leaves and comes as fast and the same way as the real curves do, never jumps,
    /// and stays over every ground.
    #[test]
    fn a_crossing_between_orbits_joins_the_real_curves_and_hits_nothing() {
        let n = crate::bodies::NEW_TERRA;
        let w = World::with_grid(n, crate::bodies::moon_columns(n), 3, None, None, 0.0, crate::world::GENERATION);
        let ball: Vec<(DVec3, f64, f64)> = (0..w.bodies.len()).map(|b| (w.pose(b, w.time).centre, w.bodies[b].radius, crate::orbit::mu(&w, b))).collect();
        let (mut low, mut off) = (f64::MAX, 0.0f64);
        for (i, j) in (0..ball.len()).flat_map(|i| (0..ball.len()).map(move |j| (i, j))).filter(|(i, j)| i != j && rounds(&w, *i) && rounds(&w, *j)) {
            for (turn, all) in [(130.0f64, 100.0f64), (155.0, 225.0), (180.0, 1000.0)] {
                // (a trip between a planet and its moon takes minutes, no more: longer than the real way takes, its speed at the ends would not be the real one)
                let all = if ball[i].0.distance(ball[j].0) < 1e7 { all.min(225.0) } else { all };
                let ((a, r, mu), (b, rb, mub)) = (ball[i], ball[j]);
                let way = (b - a).normalize();
                let side = way.any_orthonormal_vector();
                let (s, c) = turn.to_radians().sin_cos();
                let (up, go) = (way * c - side * s, way * s + side * c);
                let (up2, came) = (-way * c - side * s, -way * s + side * c);
                let high = 2000.0;
                let ends = Ends { go, to: up2 * (rb + high), came };
                let x = Crossing { from: i as u16, to: j as u16, off: up * (r + high), gone: 0.0, all };
                let at = |t: f64| x.way(&w, t, 0.0, Some(&ends));
                assert!(at(0.0).distance(a + x.off) < 0.01 && at(all).distance(b + ends.to) < 0.01, "{i} to {j}");
                let (v0, v1) = ((at(0.1) - at(0.0)) / 0.1, (at(all) - at(all - 0.1)) / 0.1);
                let (e0, e1) = (go * speed(mu, r + high, a.distance(b), c), -came * speed(mub, rb + high, a.distance(b), c));
                off = off.max((v0 - e0).length() / e0.length()).max((v1 - e1).length() / e1.length());
                // (bent round a world it passes, it turns within a few metres of the way at such speeds: smooth is the way before that)
                let plain = |t: f64| super::at(&ends, (mu, mub), x.off, a, b, t, all);
                let mut v = v0;
                for k in 1..=2000 {
                    let (t0, t1) = (all * (k - 1) as f64 / 2000.0, all * k as f64 / 2000.0);
                    let (now, q) = ((plain(t1) - plain(t0)) / (all / 2000.0), at(t1));
                    // (nowhere does its speed change in a two thousandth of the way by more than a twentieth of what the way takes)
                    assert!((now - v).length() < 0.05 * a.distance(b) / all + 25.0, "{} to {} at {k}: {} then {}", w.bodies[i].name, w.bodies[j].name, v.length(), now.length());
                    v = now;
                    for (m, (c, r, _)) in ball.iter().enumerate() {
                        let h = q.distance(*c) - r;
                        assert!(h > crate::world::AMP, "{} to {}: {h:.0} m over {}", w.bodies[i].name, w.bodies[j].name, w.bodies[m].name);
                        low = low.min(h);
                    }
                }
            }
        }
        println!("lowest {low:.0} m, the ends' speed off by {off:.4}");
        assert!(off < 0.15);
    }

    /// The far side is the cheapest place to leave from, and from a low orbit less is asked than from a standstill there.
    #[test]
    fn leaving_from_the_far_side_of_an_orbit_is_cheapest() {
        let (mu, r, d) = (1.5e8, 5900.0, 234_000.0);
        let v = |deg: f64| speed(mu, r, d, deg.to_radians().cos());
        assert!(v(180.0) < v(160.0) && v(160.0) < v(140.0));
        let (round, away) = ((mu / r).sqrt(), (2.0 * mu / r).sqrt());
        assert!(v(180.0) < away && v(180.0) - round < 0.45 * round, "{} {round} {away}", v(180.0));
    }

    #[test]
    fn the_burn_is_told_ahead() {
        let deg = |a: f64| DVec3::new(a.to_radians().cos(), a.to_radians().sin(), 0.0);
        for (at, left) in [(180.0, 0.0), (90.0, 90.0), (270.0, 270.0), (0.0, 180.0)] {
            let far = round(deg(at), deg(at + 90.0), DVec3::X).to_degrees();
            assert!((far - left).abs() < 1e-6 || (far - left).abs() > 359.99, "{at}: {far}");
        }
    }
}
