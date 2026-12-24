//! The body felt through the eye (ADR 0263): the head bobs a little at each step and sways once a stride, dips
//! when the feet land from a fall, and shivers in the cold. Only the first-person camera moves: aiming, digging and
//! the shadow stay the eye's. The setting "Head bob and sway" scales it, 0 none.

/// Stride on Terra at 4.3 m/s: 0.75 m a step, longer running (stride ~ speed^0.6, Alexander's similarity).
const STEP: f64 = 0.75;
const WALK: f64 = 4.3;
/// The head's rise and fall over a step at the walk, and its sway to a side over a stride, in metres.
const BOB: f64 = 0.022;
const SWAY: f64 = 0.012;
/// Landing spring (1/s): dip/(m/s) past `DIP_FROM`, max `DIP_MAX`; 1 m step at 5.5 m/s dips 7 cm, jump 10.
const SPRING: f64 = 11.0;
const DIP_PER: f64 = 0.03;
const DIP_MAX: f64 = 0.22;
/// A fall under this lands without a dip.
const DIP_FROM: f64 = 3.0;
/// The pant: after this many seconds of sprint, breaths a second, and the chest's heave on the camera (m).
const PANT_AFTER: f64 = 10.0;
const PANT_HZ: f64 = 2.0;
const PANT_HEAVE: f64 = 0.006;
/// A resting breath: seconds a breath, and the head's rise and fall, m (ADR 0270).
const REST_BREATH_S: f64 = 4.2;
const REST_HEAVE: f64 = 0.0025;
/// The limp of a hurt ape (m): every other step lands this much heavier, leaning a share of it aside (2026-11-28).
const LIMP: f64 = 0.025;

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
    /// Seconds sprinted (less what rest won back), how tired (0..1) and the pant's breaths so far.
    sprint_t: f64,
    tired: f64,
    pant_ph: f64,
    /// Seconds to the shiver's next chatter of teeth.
    chatter_in: f64,
    /// The resting breath's clock, seconds (ADR 0270).
    rest_t: f64,
    /// No breath now: dead, the head under water, or no air (the review of 0270).
    pub(crate) breathless: bool,
    /// How hurt the ape is, 0 to 1 (`hurt`): it limps.
    pub(crate) hurt: f64,
}

/// How hurt an ape at `health` of `engine::vitals::MAX` feels, 0 to 1: nothing from 40 % up, full at 10 % and under.
/// It limps, its heart is heard and the screen's edge darkens red (the developer's pick of diegetic ideas, 2026-11-28).
pub(crate) fn hurt(health: u8) -> f64 {
    let f = health as f64 / engine::vitals::MAX as f64;
    ((0.4 - f) / 0.3).clamp(0.0, 1.0)
}

impl Body {
    /// The steps' phase (radians: `PI` times the metres walked on the ground, as the bob's) and the bob's pace
    /// (0 standing, 1 at the walk, past it running): what the hand's own bob keeps step with (2026-12-06).
    pub(crate) fn gait(&self) -> (f64, f64) {
        (std::f64::consts::PI * self.walked, self.amp)
    }

    /// Frame: ground and up speed (m/s), feet down, felt C (none if unknown), seconds, setting's scale.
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
        // hurt, every other step lands heavy and leans to that side
        if self.hurt > 0.0 {
            // a step's low is at a whole `walked`: cos(phase / 2)^2 is 1 at every other one, 0 between (the review
            // of 0276: a sine's half made it one step in four)
            let c = (0.5 * phase).cos().powi(2);
            up -= LIMP * self.hurt * self.amp * c;
            side += 0.4 * LIMP * self.hurt * self.amp * c;
        }
        // a shiver from 2 C down, full at -13 C: a few millimetres at about 16 Hz, uneven
        let cold = felt.map_or(0.0, |c| ((-2.0 - c) / 15.0).clamp(0.0, 1.0));
        if cold > 0.0 {
            self.t += dt;
            let w = std::f64::consts::TAU * self.t;
            up += 0.004 * cold * ((16.0 * w).sin() * 0.7 + (23.0 * w).sin() * 0.3);
            side += 0.003 * cold * ((19.0 * w).sin() * 0.6 + (11.0 * w).sin() * 0.4);
        }
        // Standing, the head rises and falls with a slow breath, a few mm; gone as the walk comes in (ADR 0270).
        let still = (1.0 - self.amp).clamp(0.0, 1.0);
        if still > 0.0 && on_ground && !self.breathless {
            self.rest_t += dt;
            let w = std::f64::consts::TAU * self.rest_t / REST_BREATH_S;
            up += REST_HEAVE * still * w.sin();
            side += REST_HEAVE * 0.3 * still * (0.5 * w).sin();
        }
        let k = scale.clamp(0.0, 1.0);
        Offset { up: up * k, side: side * k }
    }

    /// Breath: pants past `PANT_AFTER` s of sprint (10 s, 2026-11-27). Teeth chatter (bugs/2026-11-30_19-21-09): while
    /// shivering from -2 C felt, about every 3 s, sooner colder; none without air (`felt`).
    pub(crate) fn chatter(&mut self, felt: Option<f64>, dt: f64) -> bool {
        let cold = felt.map_or(0.0, |c| ((-2.0 - c) / 15.0).clamp(0.0, 1.0));
        if cold <= 0.0 {
            self.chatter_in = 0.8;
            return false;
        }
        self.chatter_in -= dt;
        let now = self.chatter_in <= 0.0;
        if now {
            self.chatter_in = 3.4 - 1.2 * cold;
        }
        now
    }

    pub(crate) fn pant(&mut self, sprinting: bool, dt: f64) -> Pant {
        let dt = dt.clamp(0.0, 0.1);
        // the sprint's seconds, won back twice as fast at rest: a moment's stop keeps the pant
        self.sprint_t = (self.sprint_t + if sprinting { dt } else { -2.0 * dt }).clamp(0.0, 2.0 * PANT_AFTER);
        self.tired = if self.sprint_t > PANT_AFTER { (self.tired + dt / 1.5).min(1.0) } else { (self.tired - dt / 6.0).max(0.0) };
        if self.tired == 0.0 {
            self.pant_ph = 0.0;
            return Pant::default();
        }
        let before = self.pant_ph;
        self.pant_ph += dt * PANT_HZ;
        // a breath goes out as the chest falls, half way round each breath
        let exhale = self.tired > 0.3 && (before - 0.5).floor() < (self.pant_ph - 0.5).floor();
        Pant { heave: PANT_HEAVE * self.tired * (std::f64::consts::TAU * self.pant_ph).sin(), exhale }
    }
}

/// A frame of panting: the chest's heave on the camera (m, along up) and whether a breath goes out this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Pant {
    pub heave: f64,
    pub exhale: bool,
}

/// Seconds between two breaths seen in the cold: calmer standing, quicker running.
pub(crate) fn breath_every(ground: f64) -> f64 {
    3.6 / (1.0 + ground / WALK)
}

/// Edge frost/glow of core `c` C, 0 to 1: from before `vitals::HYPO` and `vitals::STROKE`, full a degree past.
pub(crate) fn core_edge(c: f32) -> (f32, f32) {
    let (lo, hi) = (engine::vitals::HYPO as f32, engine::vitals::STROKE as f32);
    (((lo + 0.5 - c) / 1.5).clamp(0.0, 1.0), ((c - hi + 0.5) / 1.5).clamp(0.0, 1.0))
}

#[test]
fn the_screens_edge_waits_for_the_core() {
    for c in [35.6, 36.5, 37.0, 38.0, 39.4] {
        assert_eq!(core_edge(c), (0.0, 0.0), "{c}");
    }
    assert!(core_edge(34.9).0 > 0.0 && core_edge(40.1).1 > 0.0, "shown by the time it hurts");
    assert_eq!((core_edge(33.0), core_edge(42.0)), ((1.0, 0.0), (0.0, 1.0)));
}

/// The air cold enough to see a breath in (C): the felt temperature under it.
pub(crate) const BREATH_SEEN: f64 = 5.0;

/// Whether a breath is seen: it needs cold, air for it to hang in (`air`: `World::air_share`) and someone there to breathe it.
fn breath_seen(felt: Option<f64>, air: f64, spectator: bool) -> bool {
    !spectator && air > 0.5 && felt.is_some_and(|c| c < BREATH_SEEN)
}

use engine::blocks::BLOCKS;

#[cfg(test)]
mod tests {
    use super::*;

    fn run(b: &mut Body, secs: f64, ground: f64, up: f64, on: bool, felt: Option<f64>) -> Vec<Offset> {
        (0..(secs * 60.0) as usize).map(|_| b.step(ground, up, on, felt, 1.0 / 60.0, 1.0)).collect()
    }

    #[test]
    fn a_hurt_ape_limps_on_every_other_step() {
        assert_eq!((hurt(engine::vitals::MAX), hurt(8), hurt(2)), (0.0, 0.0, 1.0));
        // walking, the lowest point of each step: even when well, every other one deeper when hurt
        let lows = |hurt: f64| {
            let mut b = Body { hurt, ..Default::default() };
            // each step's low where `walked` passes a whole number, after 2 s (the walk's amplitude settled)
            let mut v = Vec::new();
            for k in 0..600 {
                let before = b.walked;
                let o = b.step(WALK, 0.0, true, None, 1.0 / 120.0, 1.0);
                if k >= 240 && before.floor() < b.walked.floor() {
                    v.push(o.up);
                }
            }
            v
        };
        let spread = |v: Vec<f64>| v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min);
        assert!(spread(lows(0.0)) < 0.003, "well: the steps alike");
        assert!(spread(lows(1.0)) > 0.015, "hurt: a heavy step and a light one");
        // every other step, not one in four: about half the lows are the heavy ones
        let v = lows(1.0);
        let lo = v.iter().cloned().fold(f64::MAX, f64::min);
        let heavy = v.iter().filter(|&&x| x < lo + 0.5 * spread(v.clone())).count() as f64 / v.len() as f64;
        assert!((0.4..=0.6).contains(&heavy), "{heavy} of the steps heavy");
    }

    #[test]
    fn standing_still_in_mild_air_the_head_only_breathes() {
        // a slow breath of about 5 mm, a breath every 4 s or so (ADR 0270), and nothing more
        let mut b = Body::default();
        let o = run(&mut b, 8.4, 0.0, 0.0, true, Some(15.0));
        let (lo, hi) = o.iter().fold((f64::MAX, f64::MIN), |(l, h), o| (l.min(o.up), h.max(o.up)));
        assert!(hi - lo > 0.004 && hi - lo < 0.006, "{}", hi - lo);
        let cross = o.windows(2).filter(|w| (w[0].up < 0.0) != (w[1].up < 0.0)).count();
        assert!((3..=5).contains(&cross), "two breaths: {cross}");
        assert!(o.iter().all(|o| o.side.abs() < 1e-3));
        // and none without a breath (the review of 0270)
        b.breathless = true;
        let o = run(&mut b, 4.0, 0.0, 0.0, true, Some(15.0));
        assert!(o.iter().all(|o| o.up.abs() < 1e-9));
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
        assert!(o.iter().all(|o| o.up.abs() < 3e-3), "a step down is not a landing (the resting breath's millimetres aside)");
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

    fn sprint(b: &mut Body, secs: f64, on: bool) -> Vec<Pant> {
        (0..(secs * 60.0) as usize).map(|_| b.pant(on, 1.0 / 60.0)).collect()
    }

    #[test]
    fn ten_seconds_of_sprint_and_the_ape_pants_then_gets_its_breath_back() {
        let mut b = Body::default();
        let p = sprint(&mut b, 9.5, true);
        assert!(p.iter().all(|p| p.heave.abs() < 1e-4 && !p.exhale), "no pant before 10 s");
        let p = sprint(&mut b, 5.0, true);
        let last: Vec<&Pant> = p.iter().skip(180).collect();
        let heave = last.iter().map(|p| p.heave.abs()).fold(0.0, f64::max);
        assert!(heave > 0.003 && heave < 0.01, "a pant's heave of half a centimetre: {heave}");
        let outs = last.iter().filter(|p| p.exhale).count();
        assert!((3..=5).contains(&outs), "a breath out about twice a second: {outs} in 2 s");
        // a short stop does not undo a long sprint, a long rest does
        sprint(&mut b, 1.0, false);
        assert!(sprint(&mut b, 1.0, true).iter().any(|p| p.exhale), "still panting after a second's stop");
        let p = sprint(&mut b, 12.0, false);
        assert!(p.iter().skip(60 * 10).all(|p| p.heave.abs() < 5e-4 && !p.exhale), "breath back after 10 s rest");
    }

    /// The cold's sound (bugs/2026-11-30_19-21-09): a chatter of teeth now and then while shivering, never warm.
    #[test]
    fn a_shiver_chatters_now_and_then_only_in_the_cold() {
        let heard = |felt: Option<f64>| {
            let mut b = Body::default();
            (0..600).filter(|_| b.chatter(felt, 1.0 / 60.0)).count()
        };
        assert!((2..=5).contains(&heard(Some(-10.0))), "{}", heard(Some(-10.0)));
        assert_eq!(heard(Some(10.0)), 0);
        assert_eq!(heard(Some(-1.0)), 0, "a breath seen, no shiver yet");
        assert_eq!(heard(None), 0, "no air to breathe");
    }

    /// A camera by the shipyard, over the air, puffed a breath every 2.6 s (2026-12-23).
    #[test]
    fn no_breath_is_seen_in_space_nor_a_spectators() {
        assert!(breath_seen(Some(-10.0), 1.0, false));
        assert!(!breath_seen(Some(-10.0), 0.0, false) && !breath_seen(Some(-10.0), 1.0, true) && !breath_seen(Some(20.0), 1.0, false));
    }

    #[test]
    fn a_breath_comes_quicker_running() {
        assert!(breath_every(0.0) > 3.0 && breath_every(6.45) < 1.6);
    }
}

impl crate::app::App {
    /// Each played frame: body stepped (third-person landings not felt late), breath seen ahead of the mouth in cold or
    /// panting, pant heard; camera with the body's motion, or as it was.
    pub(crate) fn felt_camera(&mut self, eye: &crate::bench::Pose, cam: crate::bench::Pose, dt: f64) -> crate::bench::Pose {
        let up = eye.up;
        // Eye's real move since last frame, not body velocity: wall-held goes nowhere; a teleport's jump is cut.
        let v = if dt > 0.0 && self.last_pos != glam::DVec3::ZERO { (eye.pos - self.last_pos) / dt } else { glam::DVec3::ZERO };
        let along = v.dot(up).clamp(-60.0, 60.0);
        let ground = (v - up * v.dot(up)).length().min(12.0);
        let on = self.me.on_ground && !self.flying;
        let b = self.world.block_at(eye.pos);
        // Breath, shiver, pant need air: alive, head up; felt temp is ground glow airless, water under water.
        let c = self.world.bodies[b.body as usize].centre;
        let breathes = self.world.bodies[b.body as usize].air && self.dead.is_none() && crate::frame::eye_fog(&self.world, eye.pos) == 0.0;
        let felt = self.sensed.felt.map(|f| f.temp).filter(|_| breathes);
        let scale = self.settings.get(crate::settings::S::HeadBob) / 100.0;
        self.body.breathless = !breathes;
        self.body.hurt = if self.creative || self.spectator || self.dead.is_some() { 0.0 } else { hurt(self.vitals.0) };
        let o = self.body.step(ground, along, on, felt, dt, scale);
        // (a creative flight's sprint tires no one: bugs/2026-11-30_19-21-09 heard it as steps)
        let pant = self.body.pant(self.sprinted && !self.flying, dt);
        if self.body.chatter(felt.filter(|_| !self.creative && !self.spectator), dt) {
            self.audio.play("shiver", None, 1.0, 1.0, false);
        }
        if pant.exhale && breathes {
            self.audio.play("pant", None, 1.0, 1.0, false);
        }
        self.breath_in -= dt;
        let cold = breath_seen(felt, self.world.air_share(b.body as usize, (eye.pos - c).length()), self.spectator);
        if (cold && self.breath_in <= 0.0) || (cold && pant.exhale) {
            self.breath_in = breath_every(ground);
            let mouth = eye.pos - up * 0.18 + eye.fwd * 0.55;
            let m = self.world.block_at(mouth);
            // (not into a wall the face is against)
            if !(m.pos.z >= 0 && BLOCKS.solid(self.world.block(m))) {
                self.fx.play_named("breath", &crate::fx::At::point(b.body, mouth - c, self.me.vel + eye.fwd * 0.4, 0.0));
            }
        }
        // (the engines of a ship near and a vent about to erupt shake whoever is there, from behind too)
        let [rise, aside] = crate::liftoff::shake(self.liftoff.shakes(std::time::Instant::now()).max(self.tremor), self.start.elapsed().as_secs_f64() % 1000.0).map(|x| x * scale.clamp(0.0, 1.0));
        // (a gas planet's great storm throws the head about)
        let rage = self.world.deep_at(eye.pos).map_or(0.0, |a| a.rage);
        let rage = if rage > 0.0 && (self.dives() || self.world.in_a_hull(eye.pos)) { rage * crate::deep::HULL } else { rage };
        let thrown = |p: crate::bench::Pose| if rage > 0.0 { crate::deep::shaken(p, crate::deep::buffet(rage, self.start.elapsed().as_secs_f64()), scale.clamp(0.0, 1.0)) } else { p };
        if self.third() || self.spectator {
            return thrown(crate::bench::Pose { pos: cam.pos + cam.up * rise + cam.fwd.cross(cam.up).normalize_or_zero() * aside, ..cam });
        }
        let side = eye.fwd.cross(up).normalize_or_zero();
        thrown(crate::bench::Pose { pos: eye.pos + up * (o.up + pant.heave * scale.clamp(0.0, 1.0) + rise) + side * (o.side + aside), ..*eye })
    }
}
