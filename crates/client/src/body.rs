//! The body felt through the eye (ADR 0263): the head bobs a little at each step and sways once a stride, dips
//! when the feet land from a fall, and shivers in the cold. Only the first-person camera moves: aiming, digging and
//! the shadow stay the eye's. The setting "Head bob and sway" scales it, 0 none.

/// A player's walking stride on Terra at the walk (4.3 m/s): about a body height's 0.75 m a step, longer as it runs
/// (stride ~ speed^0.6 for one leg and gravity, Alexander's dynamic similarity, as the figures' walk).
const STEP: f64 = 0.75;
const WALK: f64 = 4.3;
/// The head's rise and fall over a step at the walk, and its sway to a side over a stride, in metres.
const BOB: f64 = 0.022;
const SWAY: f64 = 0.012;
/// The landing's spring: stiffness (1/s, critically damped) and the dip per m/s of the fall past `DIP_FROM`, at most
/// `DIP_MAX`: a 1 m block stepped down (about 5.5 m/s under Terra's pull) dips 7 cm, a jump's landing about 10.
const SPRING: f64 = 11.0;
const DIP_PER: f64 = 0.03;
const DIP_MAX: f64 = 0.22;
/// A fall under this lands without a dip.
const DIP_FROM: f64 = 3.0;

/// The camera's offset from the eye: along the eye's up and to its right, in metres.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Offset {
    pub up: f64,
    pub side: f64,
}

#[derive(Default)]
pub(crate) struct Body {
    /// Metres walked on the ground: the steps' phase.
    walked: f64,
    /// The bob's size, eased toward the walking speed's so a stop settles rather than snaps.
    amp: f64,
    /// The landing spring: its offset (m) and speed (m/s).
    dip: f64,
    dip_v: f64,
    was_ground: bool,
    /// The last frame's speed along up (m/s), the fall a landing ends.
    fall: f64,
    /// Seconds of shivering, its tremor's clock.
    t: f64,
}

impl Body {
    /// One frame: the speed over the ground and along up (m/s), whether the feet are down, the felt temperature (C,
    /// none when not known), the frame's seconds and the setting's scale.
    pub(crate) fn step(&mut self, ground: f64, along_up: f64, on_ground: bool, felt: Option<f64>, dt: f64, scale: f64) -> Offset {
        let dt = dt.clamp(0.0, 0.1);
        let speed = if on_ground { ground } else { 0.0 };
        let step = STEP * (speed.max(0.1) / WALK).powf(0.6);
        self.walked += speed * dt / step;
        let want = (speed / WALK).min(1.6);
        self.amp += (want - self.amp) * (1.0 - (-dt * 8.0).exp());
        // a landing from a fall kicks the spring down; the spring brings the head back up
        if on_ground && !self.was_ground && -self.fall > DIP_FROM {
            // a critically damped spring kicked at v peaks at v / (e w): the kick that dips the wanted depth
            self.dip_v -= ((-self.fall - DIP_FROM) * DIP_PER).min(DIP_MAX) * SPRING * std::f64::consts::E;
        }
        self.was_ground = on_ground;
        self.fall = along_up;
        // the critically damped spring's exact step, the same dip at any frame rate
        let (x, v, w) = (self.dip, self.dip_v, SPRING);
        let e = (-w * dt).exp();
        self.dip = (x + (v + w * x) * dt) * e;
        self.dip_v = (v - w * (v + w * x) * dt) * e;
        let phase = std::f64::consts::PI * self.walked;
        let mut up = BOB * self.amp * (phase.sin().powi(2) - 0.5) + self.dip;
        let mut side = SWAY * self.amp * phase.sin();
        // a shiver from 2 C down, full at -13 C: a few millimetres at about 16 Hz, uneven
        let cold = felt.map_or(0.0, |c| ((-2.0 - c) / 15.0).clamp(0.0, 1.0));
        if cold > 0.0 {
            self.t += dt;
            let w = std::f64::consts::TAU * self.t;
            up += 0.004 * cold * ((16.0 * w).sin() * 0.7 + (23.0 * w).sin() * 0.3);
            side += 0.003 * cold * ((19.0 * w).sin() * 0.6 + (11.0 * w).sin() * 0.4);
        }
        let k = scale.clamp(0.0, 1.0);
        Offset { up: up * k, side: side * k }
    }
}

/// Seconds between two breaths seen in the cold: calmer standing, quicker running.
pub(crate) fn breath_every(ground: f64) -> f64 {
    3.6 / (1.0 + ground / WALK)
}

/// The air cold enough to see a breath in (C): the felt temperature under it.
pub(crate) const BREATH_SEEN: f64 = 5.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn run(b: &mut Body, secs: f64, ground: f64, up: f64, on: bool, felt: Option<f64>) -> Vec<Offset> {
        (0..(secs * 60.0) as usize).map(|_| b.step(ground, up, on, felt, 1.0 / 60.0, 1.0)).collect()
    }

    #[test]
    fn standing_still_in_mild_air_the_head_is_still() {
        let mut b = Body::default();
        let o = run(&mut b, 2.0, 0.0, 0.0, true, Some(15.0));
        assert!(o.iter().all(|o| o.up.abs() < 1e-3 && o.side.abs() < 1e-3), "{:?}", o.last());
    }

    #[test]
    fn walking_bobs_each_step_and_sways_each_stride() {
        let mut b = Body::default();
        run(&mut b, 2.0, WALK, 0.0, true, None);
        let o = run(&mut b, 2.0, WALK, 0.0, true, None);
        let (lo, hi) = o.iter().fold((f64::MAX, f64::MIN), |(l, h), o| (l.min(o.up), h.max(o.up)));
        assert!(hi - lo > 0.015 && hi - lo < 0.03, "a step's bob of about 2 cm: {}", hi - lo);
        let side = o.iter().map(|o| o.side.abs()).fold(0.0, f64::max);
        assert!(side > 0.008 && side < 0.02, "a sway of about a centimetre: {side}");
        // the up crosses its middle twice as often as the side: a bob a step, a sway a stride
        let cross = |v: Vec<f64>| v.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        let (u, s) = (cross(o.iter().map(|o| o.up).collect()), cross(o.iter().map(|o| o.side).collect()));
        assert!(u >= 2 * s - 1 && u <= 2 * s + 1 && s >= 3, "up {u} crossings, side {s}");
    }

    #[test]
    fn a_landing_from_a_fall_dips_and_comes_back_and_a_step_down_does_not() {
        let mut b = Body::default();
        run(&mut b, 0.5, 0.0, -8.0, false, None);
        let o = run(&mut b, 1.0, 0.0, 0.0, true, None);
        let low = o.iter().map(|o| o.up).fold(0.0, f64::min);
        assert!(low < -0.13 && low > -0.17, "an 8 m/s landing dips 15 cm: {low}");
        assert!(o.last().unwrap().up.abs() < 0.005, "and comes back: {:?}", o.last());
        let mut b = Body::default();
        run(&mut b, 0.2, 0.0, -1.5, false, None);
        let o = run(&mut b, 0.5, 0.0, 0.0, true, None);
        assert!(o.iter().all(|o| o.up.abs() < 1e-3), "a step down is not a landing");
    }

    #[test]
    fn the_cold_shivers_and_the_setting_scales_it_all() {
        let mut b = Body::default();
        let o = run(&mut b, 1.0, 0.0, 0.0, true, Some(-15.0));
        let most = o.iter().map(|o| o.up.abs().max(o.side.abs())).fold(0.0, f64::max);
        assert!(most > 0.002 && most < 0.008, "a shiver of millimetres: {most}");
        let mut b = Body::default();
        let o: Vec<Offset> = (0..120).map(|_| b.step(WALK, 0.0, true, Some(-15.0), 1.0 / 60.0, 0.0)).collect();
        assert!(o.iter().all(|o| *o == Offset::default()), "the setting at 0 moves nothing");
    }

    #[test]
    fn a_breath_comes_quicker_running() {
        assert!(breath_every(0.0) > 3.0 && breath_every(6.45) < 1.6);
    }
}

impl crate::app::App {
    /// The first-person camera with the body's motion on it, and a breath seen ahead of the mouth in cold air.
    pub(crate) fn felt_camera(&mut self, eye: &crate::bench::Pose, dt: f64) -> crate::bench::Pose {
        let up = eye.up;
        let v = self.me.vel;
        let along = v.dot(up);
        let ground = (v - up * along).length();
        let on = self.me.on_ground && !self.flying;
        let felt = self.sensed.felt.map(|f| f.temp);
        let scale = self.settings.get(crate::settings::S::HeadBob) / 100.0;
        let o = self.body.step(ground, along, on, felt, dt, scale);
        let side = eye.fwd.cross(up).normalize_or_zero();
        self.breath_in -= dt;
        if felt.is_some_and(|c| c < BREATH_SEEN) && self.breath_in <= 0.0 {
            self.breath_in = breath_every(ground);
            let b = self.world.block_at(eye.pos);
            let c = self.world.bodies[b.body as usize].centre;
            let mouth = eye.pos - up * 0.18 + eye.fwd * 0.55;
            self.fx.play_named("breath", &crate::fx::At::point(b.body, mouth - c, v + eye.fwd * 0.4, 0.0));
        }
        crate::bench::Pose { pos: eye.pos + up * o.up + side * o.side, ..*eye }
    }
}
