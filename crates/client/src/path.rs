//! Where a ship goes with its engines off, drawn in its pilot's sky (ADR 0642; `ship::Path` in words): a dotted line, green where it goes round and stays,
//! red where it comes down, a cross where it meets the ground, and a ring where to burn for the world it is bound for.
use crate::app::App;
use crate::hud::Paint;
use glam::{DQuat, DVec3, Mat4};

const GREEN: [f32; 4] = [0.45, 0.95, 0.55, 0.9];
const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 0.9];
const CYAN: [f32; 4] = [0.45, 0.85, 1.0, 1.0];
const RED: [f32; 4] = [1.0, 0.35, 0.25, 1.0];
/// Dots along the way, and the steps reckoned between two.
const DOTS: usize = 160;
const STEPS: usize = 6;
/// How far ahead it shows a way that does not come round, s.
const AHEAD: f64 = 600.0;
/// The last share of a fall drawn red.
const LAST: f64 = 0.25;

/// The way from `x` off a body's middle at `v` (against the stars), the body pulling with `mu`, `round` seconds of it: a dot each `STEPS` steps, and whether it
/// ends in the ground, `ground` from the middle. One that does is told as the ground turning at `w` sees it, so its end is the place it strikes.
fn way(x: DVec3, v: DVec3, mu: f64, ground: f64, round: f64, w: DVec3) -> (Vec<DVec3>, bool) {
    let pull = |x: DVec3| -x * (mu / x.length().powi(3));
    // (shorter steps low down, where it is fast: the size of a way that takes `round` is where they are longest)
    let size = (mu * (round / std::f64::consts::TAU).powi(2)).cbrt();
    let (mut x, mut v, mut t) = (x, v, 0.0);
    let mut dots = vec![(x, t)];
    for k in 1..=4 * DOTS * STEPS {
        let left = round - t;
        if left <= round * 1e-4 {
            break;
        }
        let dt = (round / (DOTS * STEPS) as f64 * (x.length() / size).powf(1.5).clamp(0.02, 1.0)).min(left);
        let was = x;
        let half = v + pull(x) * (dt / 2.0);
        x += half * dt;
        v = half + pull(x) * (dt / 2.0);
        t += dt;
        if x.length() <= ground {
            // (between the last two: where it goes through)
            let s = ((was.length() - ground) / (was.length() - x.length()).max(1e-9)).clamp(0.0, 1.0);
            dots.push((was.lerp(x, s), t - dt * (1.0 - s)));
            return (dots.into_iter().map(|(d, t)| DQuat::from_scaled_axis(-w * t) * d).collect(), true);
        }
        if k % STEPS == 0 {
            dots.push((x, t));
        }
    }
    (dots.into_iter().map(|d| d.0).collect(), false)
}

pub(crate) fn draw(app: &App, p: &mut Paint, vp: &Mat4, eye: DVec3) {
    let Some((h, path)) = app.helm.as_ref().filter(|h| h.eta <= 0.0 || h.leg.is_some()).and_then(|h| Some((h, h.path?))) else { return };
    let (w, Some(ship)) = (&app.world, app.world.rigid.get(h.body)) else { return };
    let on = w.frame_at(ship.pos);
    let Some(b) = w.bodies.get(on).filter(|_| w.frame_at(eye) == on) else { return };
    let q = |s: f64| w.pose(on, w.time + s).rot;
    let turns = (q(-0.5).inverse() * q(0.5)).to_scaled_axis();
    let round = if path.round > 0.0 { path.round as f64 } else { AHEAD };
    let v = DVec3::from_array(h.way.map(f64::from));
    let (dots, falls) = way(ship.pos - b.centre, v, engine::orbit::mu(w, on), b.radius, round, turns);
    let n = dots.len();
    // where to burn: the dot nearest that way
    let burn = h.mark.filter(|m| m.left > 0.0 && path.stays()).and_then(|m| {
        let at = DVec3::from_array(m.at.map(f64::from));
        (1..n).max_by(|a, b| dots[*a].normalize_or_zero().dot(at).total_cmp(&dots[*b].normalize_or_zero().dot(at)))
    });
    for (k, d) in dots.iter().enumerate().skip(1) {
        let at = b.centre + *d;
        let clip = *vp * (at - eye).as_vec3().extend(1.0);
        let far = at.distance(eye);
        if clip.w < 0.01 || clip.x.abs() > clip.w || clip.y.abs() > clip.w || far < 30.0 || engine::sky::hidden(eye, at, &[(b.centre, b.radius * 0.99)]) {
            continue;
        }
        let (x, y) = ((clip.x / clip.w * 0.5 + 0.5) * p.w, (0.5 - clip.y / clip.w * 0.5) * p.h);
        let colour = if path.stays() { GREEN } else if falls && k as f64 >= n as f64 * (1.0 - LAST) { RED } else { AMBER };
        if falls && k == n - 1 {
            // the cross where it strikes
            for s in -5..=5 {
                for s2 in [s, -s] {
                    p.rect(x + s as f32 * 2.0 - 1.0, y + s2 as f32 * 2.0 - 1.0, 3.0, 3.0, RED, 0);
                }
            }
        } else if burn == Some(k) {
            // a ring, and its word beside it
            for s in 0..24 {
                let (sin, cos) = (s as f32 / 24.0 * std::f32::consts::TAU).sin_cos();
                p.rect(x + cos * 13.0 - 2.5, y + sin * 13.0 - 2.5, 5.0, 5.0, [0.0, 0.0, 0.0, 0.6], 0);
                p.rect(x + cos * 13.0 - 1.5, y + sin * 13.0 - 1.5, 3.0, 3.0, CYAN, 0);
            }
            p.text(x + 22.0, y - 9.0, "Burn here", CYAN);
        } else {
            // (on a dark edge, and larger than any star, or it is lost among them)
            p.rect(x - 3.5, y - 3.5, 7.0, 7.0, [0.0, 0.0, 0.0, 0.6], 0);
            p.rect(x - 2.5, y - 2.5, 5.0, 5.0, colour, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A circle comes back where it began and keeps its height; slower it strikes the ground, where the ground will then be.
    #[test]
    fn the_way_goes_round_or_ends_in_the_ground() {
        let (r, mu) = (6000.0, 9.8 * 4000.0 * 4000.0);
        let fast = f64::sqrt(mu / r);
        let period = std::f64::consts::TAU * r / fast;
        let (dots, falls) = way(DVec3::X * r, DVec3::Y * fast, mu, 4000.0, period, DVec3::ZERO);
        assert!(!falls && dots.len().abs_diff(DOTS + 1) < 2);
        assert!(dots.iter().all(|d| (d.length() - r).abs() < 5.0) && dots.last().unwrap().distance(dots[0]) < 250.0, "{}", dots.last().unwrap().distance(dots[0]));
        let (still, falls) = way(DVec3::X * r, DVec3::Y * fast * 0.4, mu, 4000.0, 600.0, DVec3::ZERO);
        let end = *still.last().unwrap();
        assert!(falls && (end.length() - 4000.0).abs() < 1.0 && end.y > 0.0);
        // (the ground turning the same way under it comes along: it strikes a place less far on)
        let (turning, _) = way(DVec3::X * r, DVec3::Y * fast * 0.4, mu, 4000.0, 600.0, DVec3::Z * 0.005);
        assert!(turning.last().unwrap().y < end.y && turning.len() == still.len());
        // from high up it strikes where the energy says: as reckoned in steps a hundred times as fine
        let (high, falls) = way(DVec3::X * 54_000.0, DVec3::Y * 20.0, mu, 4000.0, 5000.0, DVec3::ZERO);
        let (mut x, mut v) = (DVec3::X * 54_000.0, DVec3::Y * 20.0);
        while x.length() > 4000.0 {
            v -= x * (mu / x.length().powi(3)) * 0.01;
            x += v * 0.01;
        }
        assert!(falls && high.last().unwrap().distance(x) < 30.0, "{} m off", high.last().unwrap().distance(x));
    }
}
