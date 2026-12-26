//! Where a ship goes with its engines off, drawn in its pilot's sky (ADR 0642; `ship::Path` in words): a line, green where it goes round and stays,
//! red where it comes down, with a cross where it meets the ground, its highest and lowest point, and a ring where to burn for the world it is bound
//! for; that world too has its name in the sky.
//! The server tells a ship's speed four times a second and the ship goes on between (`Track`): drawn from the last word alone the far end of the line
//! jumped tens of metres each time (the developer on a film of 2026-12-24: "jittery and unclear").
use crate::app::App;
use crate::hud::{self, Paint};
use engine::ship::Goal;
use engine::world::World;
use glam::{DQuat, DVec3, Mat4};
use std::time::Instant;

const GREEN: [f32; 4] = [0.45, 0.95, 0.55, 0.95];
const AMBER: [f32; 4] = [1.0, 0.78, 0.35, 0.95];
const CYAN: [f32; 4] = [0.45, 0.85, 1.0, 1.0];
const RED: [f32; 4] = [1.0, 0.35, 0.25, 1.0];
const WHITE: [f32; 4] = [0.95, 0.96, 0.98, 0.95];
/// Points along the way, the steps reckoned between two, and how many of the first steps are points themselves: near the ship they show.
const DOTS: usize = 160;
const STEPS: usize = 6;
const NEAR: usize = 60;
/// How far ahead it shows a way that does not come round, s.
const AHEAD: f64 = 600.0;
/// The last share of a fall drawn red.
const LAST: f64 = 0.25;
/// The line's width, px, and how far off the ship it begins to show and is all there, m: it would lie over the hull.
const WIDE: f32 = 3.0;
const FROM: f64 = 50.0;
const FULL: f64 = 300.0;
/// How long what a word of the helm changes takes to show, s: as long as from one to the next.
const EASE: f64 = 0.25;
/// The most a ship's engines are taken to push it, m/s2: more is a jump of another kind.
const PUSH: f64 = 100.0;
/// A way's highest and lowest point are named when they are this far apart, m.
const APART: f64 = 300.0;

/// How a ship goes, as its helm last told, from the middle of the body it goes round in the frame that turns with it; `v` against the stars, `push`
/// what its engines add to that, m/s2. `off` and the mark's second are what it was drawn as then less what it was told as: they fade, so no word
/// makes a jump.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Track {
    ship: u32,
    on: usize,
    x: DVec3,
    v: DVec3,
    push: DVec3,
    off: DVec3,
    /// Where to burn, and whether it is over the air, where it goes on round the body.
    mark: Option<(DVec3, DVec3)>,
    falls: bool,
    mu: f64,
    turns: DVec3,
    at: Instant,
}

impl Track {
    /// This word of the helm after `was`, the one before, of the same ship at the same body or not. Its `push` and what fades are worked out here.
    fn after(mut self, was: Option<Track>, burns: bool) -> Track {
        let Some(was) = was.filter(|t| (t.ship, t.on, t.falls) == (self.ship, self.on, self.falls)) else { return self };
        let now = self.at;
        let dt = was.since(now);
        // (what gravity does not explain of its new speed is its engines': without it the line came a word behind all through a burn)
        if burns && (0.1..=3.0 * EASE).contains(&dt) {
            let push = (self.v - Track { push: DVec3::ZERO, ..was }.gone(dt).1) / dt;
            self.push = push.clamp_length_max(PUSH);
        }
        let (v, mark) = was.state(now);
        self.off = v - self.v;
        // (another place to burn altogether: no sliding there)
        if let (Some((at, off)), Some(was)) = (self.mark.as_mut(), mark) {
            *off = Some(was - *at).filter(|o| o.length() < 0.1).unwrap_or_default();
        }
        self
    }

    fn since(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.at).as_secs_f64()
    }

    /// Its place and speed `t` s after the word, or before it, in the ground's frame as it has turned by then.
    fn gone(&self, t: f64) -> (DVec3, DVec3) {
        let (mut x, mut v) = (self.x, self.v);
        let pull = |x: DVec3| self.push - if self.falls { x * (self.mu / x.length().powi(3)) } else { DVec3::ZERO };
        let dt = t / 4.0;
        for _ in 0..4 {
            let half = v + pull(x) * (dt / 2.0);
            x += half * dt;
            v = half + pull(x) * (dt / 2.0);
        }
        let q = DQuat::from_scaled_axis(-self.turns * t);
        (q * x, q * v)
    }

    /// Its velocity at `now`, and the way to where to burn.
    fn state(&self, now: Instant) -> (DVec3, Option<DVec3>) {
        let t = self.since(now);
        let fades = 1.0 - (t / EASE).min(1.0);
        let t = t.min(2.0 * EASE);
        let q = DQuat::from_scaled_axis(-self.turns * t);
        (self.gone(t).1 + self.off * fades, self.mark.map(|(at, off)| (q * at + off * fades).normalize_or(at)))
    }

    /// The velocity that goes with place `x`, where the ship is drawn at `now`: a tick or so behind the word, by as much as the news is late.
    fn there(&self, now: Instant, x: DVec3) -> DVec3 {
        let t = self.since(now).min(2.0 * EASE);
        let (to, v) = self.gone(t);
        let behind = ((to - x).dot(v) / v.length_squared().max(1.0)).clamp(-EASE, EASE);
        self.gone(t - behind).1 + self.off * (1.0 - (self.since(now) / EASE).min(1.0))
    }
}

/// How body `on` turns against the stars, rad/s, about its axis in its own frame.
fn turning(w: &World, on: usize) -> DVec3 {
    let q = |s: f64| w.pose(on, w.time + s).rot;
    (q(-0.5).inverse() * q(0.5)).to_scaled_axis()
}

impl App {
    /// A word of the helm taken up once the place the ship had then is in as well: the server tells the one just before the other.
    pub(crate) fn track_told(&mut self) {
        let Some(h) = self.helm.filter(|_| self.track_due) else { return };
        let Some(b) = self.world.rigid.get(h.body) else { return };
        self.track_due = false;
        let on = self.world.frame_at(b.pos);
        let Some(o) = self.world.bodies.get(on) else {
            self.track = None;
            return;
        };
        let now = self.posed_at;
        let (v, x) = (DVec3::from_array(h.way.map(f64::from)), b.pos - o.centre);
        let mark = h.mark.filter(|m| m.left > 0.0).map(|m| (DVec3::from_array(m.at.map(f64::from)), DVec3::ZERO));
        let (mu, turns) = (engine::orbit::mu(&self.world, on), turning(&self.world, on));
        let told = Track { ship: h.body, on, x, v, push: DVec3::ZERO, off: DVec3::ZERO, mark, falls: h.path.is_some(), mu, turns, at: now };
        self.track = Some(told.after(self.track, h.burn > 0));
    }

    /// The velocity ship `id` is steered by as it is drawn now, m/s (`Helm::way`).
    pub(crate) fn track_way(&self, id: u32) -> Option<DVec3> {
        self.track.filter(|t| t.ship == id).map(|t| t.state(self.posed_at).0)
    }
}

/// The way from `x` off a body's middle at `v` (against the stars), the body pulling with `mu`, `round` seconds of it: a point each `STEPS` steps, and whether it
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
        if k % STEPS == 0 || k <= NEAR {
            dots.push((x, t));
        }
    }
    (dots.into_iter().map(|d| d.0).collect(), false)
}

/// The place on the way `dots` that lies in direction `at` from the middle: between two of them, so it stands still while they go by.
fn towards(dots: &[DVec3], at: DVec3) -> Option<DVec3> {
    let n = dots.first()?.cross(*dots.get(1)?).try_normalize()?;
    let side = |d: DVec3| d.cross(at).dot(n);
    dots.windows(2).find(|w| side(w[0]) > 0.0 && side(w[1]) <= 0.0 && w[0].dot(at) > 0.0).map(|w| {
        let (a, b) = (side(w[0]), side(w[1]));
        w[0].lerp(w[1], a / (a - b))
    })
}

/// The place on the way `dots` that is highest (`sign` 1) or lowest (-1), between them as well; None: at an end of it.
fn end(dots: &[DVec3], sign: f64) -> Option<DVec3> {
    let h = |k: usize| dots[k].length() * sign;
    let k = (1..dots.len().saturating_sub(1)).max_by(|a, b| h(*a).total_cmp(&h(*b)))?;
    let (a, c) = (h(k) - h(k - 1), h(k) - h(k + 1));
    if a <= 0.0 || c < 0.0 {
        return None;
    }
    // (the top of the parabola through the three, `l` and `m` apart: near the ship the points stand closer)
    let (l, m) = (dots[k].distance(dots[k - 1]), dots[k].distance(dots[k + 1]));
    let s = 0.5 * (a * m * m - c * l * l) / (a * m + c * l);
    Some(if s < 0.0 { dots[k].lerp(dots[k - 1], -s / l) } else { dots[k].lerp(dots[k + 1], s / m) })
}

/// Whether the way from `a` to `b` goes through a box of `size` with its corner at nought, both outside it.
fn through(a: DVec3, b: DVec3, size: DVec3) -> bool {
    if a.cmpge(DVec3::ZERO).all() && a.cmple(size).all() {
        return false;
    }
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for k in 0..3 {
        let d = b[k] - a[k];
        if d.abs() < 1e-9 {
            if a[k] < 0.0 || a[k] > size[k] {
                return false;
            }
            continue;
        }
        let (s, t) = ((0.0 - a[k]) / d, (size[k] - a[k]) / d);
        (from, to) = (from.max(s.min(t)), to.min(s.max(t)));
    }
    from < to
}

/// A height as a pilot reads it.
fn high(m: f64) -> String {
    if m >= 10_000.0 { format!("{:.0} km", m / 1000.0) } else { format!("{:.1} km", m / 1000.0) }
}

/// A ring of `r` px on a dark edge.
fn ring(p: &mut Paint, (x, y): (f32, f32), r: f32, colour: [f32; 4]) {
    let at = |s: i32| {
        let (sin, cos) = (s as f32 / 24.0 * std::f32::consts::TAU).sin_cos();
        (x + cos * r, y + sin * r)
    };
    for (wide, c) in [(6.0, [0.0, 0.0, 0.0, 0.5]), (3.0, colour)] {
        (0..24).for_each(|s| p.line(at(s), at(s + 1), wide, c));
    }
}

pub(crate) fn draw(app: &App, p: &mut Paint, vp: &Mat4, eye: DVec3) {
    let Some(h) = app.helm.as_ref() else { return };
    let (w, me) = (&app.world, app.world.frame_at(eye));
    let (pw, ph) = (p.w, p.h);
    let clip = |at: DVec3| *vp * (at - eye).as_vec3().extend(1.0);
    let px = |c: glam::Vec4| ((c.x / c.w * 0.5 + 0.5) * pw, (0.5 - c.y / c.w * 0.5) * ph);
    let seen = |at: DVec3| Some(clip(at)).filter(|c| c.w > 0.01 && c.x.abs() < c.w && c.y.abs() < c.w).map(px);
    // the world it is bound for, while it is too small to be known by its looks
    if let Some(b) = h.mark.map(|m| m.to).or(h.to).and_then(|t| Goal::of(t).body()).map(usize::from).filter(|b| *b != me && *b < w.bodies.len()) {
        let at = w.place(b, me).1;
        let hidden = w.bodies.get(me).is_some_and(|o| engine::sky::hidden(eye, at, &[(o.centre, o.radius * 0.99)]));
        if let Some((x, y)) = seen(at).filter(|_| !hidden && w.bodies[b].radius / at.distance(eye) < 0.06) {
            ring(p, (x, y), 16.0 + (w.bodies[b].radius / at.distance(eye)) as f32 * ph, WHITE);
            let name = &w.rows[b].name;
            p.text(x - hud::text_width(name) / 2.0, y + 24.0 + (w.bodies[b].radius / at.distance(eye)) as f32 * ph, name, WHITE);
        }
    }
    // (none at the station's door, nor of a ship that comes to its berth in a yard or on a huge ship)
    let Some(path) = h.path.filter(|_| h.dock == engine::ship::Dock::Away && !app.docks() && !app.berths(h)).filter(|_| h.eta <= 0.0 || h.leg.is_some()) else { return };
    let (Some(t), Some(ship)) = (app.track.filter(|t| t.ship == h.body && t.falls && t.on == me), app.rigid.get(&h.body)) else { return };
    let b = &w.bodies[t.on];
    // (as the ship is drawn: the line begins at it in every frame)
    let x = ship.pose(app.posed_at).0 - b.centre;
    let (v, mark) = (t.there(app.posed_at, x), t.state(app.posed_at).1);
    // (its own time round, not the one last told, which is of a moment ago)
    let long = 1.0 / (2.0 / x.length() - v.length_squared() / t.mu);
    let round = if path.round > 0.0 && long > 0.0 { std::f64::consts::TAU * (long.powi(3) / t.mu).sqrt() } else { AHEAD };
    let (dots, falls) = way(x, v, t.mu, b.radius, round, t.turns);
    let n = dots.len();
    // (behind the ship as well, seen from outside: drawn over the hull it seemed to come towards the eye)
    let (at, rot) = ship.pose(app.posed_at);
    let (size, com) = (ship.body.dims.as_dvec3(), ship.body.shape.as_ref().map_or(ship.body.dims.as_dvec3() / 2.0, |s| s.com));
    let own = |p: DVec3| rot.inverse() * (p - at) + com;
    let from = own(eye);
    let hidden = |at: DVec3| engine::sky::hidden(eye, at, &[(b.centre, b.radius * 0.99)]) || through(from, own(at), size);
    // (a piece that goes out of sight ends right there, at the body's edge or the picture's: ended at a point it hopped as they went by)
    let shown = |at: DVec3| Some(clip(at)).filter(|c| c.w > 0.01 && c.x.abs() < 2.0 * c.w && c.y.abs() < 2.0 * c.w && !hidden(at)).map(px);
    let at: Vec<_> = dots.iter().map(|d| (b.centre + *d, shown(b.centre + *d))).collect();
    let pieces: Vec<_> = (1..n).filter_map(|k| {
        let (a, z) = (at[k - 1], at[k]);
        let cut = |mut on: (DVec3, (f32, f32)), mut off: DVec3| {
            for _ in 0..8 {
                let half = on.0.lerp(off, 0.5);
                match shown(half) {
                    Some(p) => on = (half, p),
                    None => off = half,
                }
            }
            on.1
        };
        match (a.1, z.1) {
            (Some(p), Some(q)) => Some((k, p, q)),
            (Some(p), None) => Some((k, p, cut((a.0, p), z.0))),
            (None, Some(q)) => Some((k, cut((z.0, q), a.0), q)),
            _ => None,
        }
    }).collect();
    // (on a dark edge, or it is lost before the lit ground)
    for dark in [true, false] {
        for &(k, a, z) in &pieces {
            // (come round again it ends well behind the ship: there a second line beside the first said nothing)
            let (from, full) = if k > n / 2 { (FULL, 5.0 * FULL) } else { (FROM, FULL) };
            let shows = ((dots[k].distance(x) - from) / (full - from)).clamp(0.0, 1.0) as f32;
            if shows <= 0.0 || a == z {
                continue;
            }
            let colour = if path.stays() { GREEN } else if falls && k as f64 >= n as f64 * (1.0 - LAST) { RED } else { AMBER };
            let c = if dark { [0.0, 0.0, 0.0, 0.5] } else { colour };
            p.line(a, z, if dark { WIDE + 3.0 } else { WIDE }, [c[0], c[1], c[2], c[3] * shows]);
        }
    }
    let on_it = |d: DVec3| Some(b.centre + d).filter(|at| !hidden(*at)).and_then(seen);
    if let Some((x, y)) = dots.last().filter(|_| falls).and_then(|d| on_it(*d)) {
        // the cross where it strikes
        for (wide, c) in [(7.0, [0.0, 0.0, 0.0, 0.5]), (4.0, RED)] {
            p.line((x - 11.0, y - 11.0), (x + 11.0, y + 11.0), wide, c);
            p.line((x - 11.0, y + 11.0), (x + 11.0, y - 11.0), wide, c);
        }
        p.text(x + 22.0, y - 9.0, "Hits the ground here", RED);
    }
    // where to burn: told in the strip too, with how long yet
    if let Some((x, y)) = mark.filter(|_| path.stays()).and_then(|at| towards(&dots, at)).and_then(on_it) {
        ring(p, (x, y), 15.0, CYAN);
        let left = h.mark.map_or(0.0, |m| m.left);
        p.text(x + 26.0, y - 9.0, &format!("Burn here in {}", crate::ways::clock(left)), CYAN);
    }
    // its ends, where nothing else is asked of the pilot
    if h.mark.is_none() && path.high.is_finite() && (path.high - path.low) as f64 > APART {
        for (sign, word) in [(1.0, "Highest"), (-1.0, "Lowest")] {
            let Some(d) = end(&dots, sign).filter(|d| d.distance(x) > FULL) else { continue };
            let Some((x, y)) = on_it(d) else { continue };
            ring(p, (x, y), 6.0, WHITE);
            p.text(x + 16.0, y - 9.0, &format!("{word} {}", high(d.length() - b.radius)), WHITE);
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
        assert!(!falls && dots.len().abs_diff(DOTS + 1 + NEAR - NEAR / STEPS) < 2);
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

    /// A ship going round is told of four times a second and drawn sixty times, a tick late: its line's far side stands still, and so does the ring
    /// where to burn, also while the points between go by. (With the last word's speed and the nearest point both jumped by hundreds of metres.)
    #[test]
    fn the_line_and_its_ring_stand_still_between_two_words() {
        let (r, mu) = (6500.0, 9.8 * 4000.0 * 4000.0);
        let (fast, turns) = (f64::sqrt(mu / r), DVec3::Z * 0.0035);
        let rate = fast / r;
        // (against the stars; the ground's frame turns under it)
        let ground = |t: f64| DQuat::from_scaled_axis(-turns * t);
        let ship = |t: f64| (ground(t) * DVec3::new((rate * t).cos(), (rate * t).sin(), 0.0) * r, ground(t) * DVec3::new(-(rate * t).sin(), (rate * t).cos(), 0.0) * fast);
        let place = DVec3::new(-0.6, 0.8, 0.0);
        let t0 = Instant::now();
        let mut track: Option<Track> = None;
        let mut most = (0.0f64, 0.0f64);
        for f in 0..240 {
            let (t, now) = (f as f64 / 60.0, t0 + std::time::Duration::from_secs_f64(f as f64 / 60.0));
            if f % 15 == 0 {
                let (x, v) = ship(t);
                let told = Track { ship: 0, on: 0, x, v, push: DVec3::ZERO, off: DVec3::ZERO, mark: Some((ground(t) * place, DVec3::ZERO)), falls: true, mu, turns, at: now };
                track = Some(told.after(track, false));
            }
            let track = track.unwrap();
            // (drawn 50 to 90 ms behind, as the news comes)
            let x = ship(t - 0.05 - 0.01 * (f % 5) as f64).0;
            let (dots, _) = way(x, track.there(now, x), mu, 4000.0, std::f64::consts::TAU * r / fast, turns);
            let there = towards(&dots, track.state(now).1.unwrap()).expect("it comes by there");
            // (the far side: where the whole of an error in the speed shows)
            let far = dots.iter().map(|d| d.length()).fold(0.0f64, |a, d| a.max((d - r).abs()));
            most = (most.0.max(there.distance(ground(t) * place * r)), most.1.max(far));
        }
        assert!(most.0 < 3.0 && most.1 < 3.0, "{most:?} m off");
    }

    /// While its engines burn the speed drawn keeps up with the ship's own, and goes no further once they stop.
    #[test]
    fn a_burn_shows_as_it_goes() {
        let t0 = Instant::now();
        let mu = 9.8 * 4000.0 * 4000.0;
        let v = |t: f64| DVec3::Y * (300.0 + 20.0 * t.min(2.0));
        let mut track: Option<Track> = None;
        for f in 0..240 {
            let (t, now) = (f as f64 / 60.0, t0 + std::time::Duration::from_secs_f64(f as f64 / 60.0));
            if f % 15 == 0 {
                // (so far out that nothing pulls)
                let told = Track { ship: 0, on: 0, x: DVec3::X * 1e9, v: v(t), push: DVec3::ZERO, off: DVec3::ZERO, mark: None, falls: true, mu, turns: DVec3::ZERO, at: now };
                track = Some(told.after(track, t < 2.0));
            }
            let off = track.unwrap().state(now).0.distance(v(t));
            assert!(off < if t < 0.5 || (2.0..2.3).contains(&t) { 5.1 } else { 0.01 }, "{off} m/s off at {t}");
        }
    }

    /// The ends of a stretched way are found between its points.
    #[test]
    fn the_highest_and_lowest_point_are_where_they_are() {
        let mu = 9.8 * 4000.0 * 4000.0;
        let (low, long) = (6000.0, 9000.0);
        let v = f64::sqrt(mu * (2.0 / low - 1.0 / long));
        let (dots, falls) = way(DVec3::X * low, DVec3::Y * v, mu, 4000.0, std::f64::consts::TAU * f64::sqrt(long.powi(3) / mu), DVec3::ZERO);
        assert!(!falls && end(&dots, 1.0).unwrap().distance(DVec3::NEG_X * 12_000.0) < 30.0, "{:?}", end(&dots, 1.0));
        // (also where the points begin to stand further apart, some way ahead of the ship)
        for back in 40..80 {
            let from = dots[dots.len() - 1 - back];
            let speed = f64::sqrt(mu * (2.0 / from.length() - 1.0 / long));
            // (as fast as it goes there, the way the points lie)
            let e = DVec3::X * (1.0 - low / long);
            let h = DVec3::Z * f64::sqrt(mu * long * (1.0 - (1.0 - low / long).powi(2)));
            let v = h.cross(e + from.normalize()) * (mu / h.length_squared());
            assert!((v.length() - speed).abs() < 0.5);
            let (dots, _) = way(from, v, mu, 4000.0, std::f64::consts::TAU * f64::sqrt(long.powi(3) / mu), DVec3::ZERO);
            let at = end(&dots, -1.0).unwrap();
            assert!(at.distance(DVec3::X * low) < 15.0, "{back}: {at}");
        }
        assert_eq!((high(2500.0), high(23_400.0)), ("2.5 km".to_string(), "23 km".to_string()));
    }

    /// The line is hidden by the hull it goes on behind, not from the seat inside it nor beside it.
    #[test]
    fn the_hull_hides_what_is_behind_it() {
        let size = DVec3::new(9.0, 9.0, 16.0);
        let mid = size / 2.0;
        let behind = mid + DVec3::X * 40.0;
        assert!(through(mid - DVec3::X * 40.0, behind, size));
        assert!(!through(mid, behind, size), "from the seat");
        assert!(!through(mid - DVec3::X * 40.0 + DVec3::Y * 30.0, behind + DVec3::Y * 30.0, size), "past it");
        assert!(!through(mid - DVec3::X * 40.0, mid - DVec3::X * 20.0, size), "before it");
    }
}
