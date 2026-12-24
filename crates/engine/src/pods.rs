//! What comes down out of the sky with cargo in it ([draft]), as it is seen: a pod the space elevator let go, on its way to its `pod pad`
//! (`tether`), and a rocket on its way to its landing pad (`launches`). The server says once that one is under way (`Away`); where it is
//! follows from the clock, so hundreds of them cost no word more. The cargo is the server's alone: nothing here moves it.
use crate::world::{Block, World};
use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};

/// A pod for the elevator's own world goes up with its climber this long, s, is let go there, and falls this long.
pub const CLIMB_S: f64 = 25.0;
pub const FALL_S: f64 = 35.0;
/// It stands on its pad this long, s, before it is gone.
pub const STANDS_S: f64 = 4.0;
/// One from another world comes in this high over its pad, m, and this far round the world from it, degrees.
const SKY_M: f64 = 9000.0;
const SKY_DEG: f64 = 40.0;
/// The share of its fall in which it gets over its pad: the rest is straight down, over whatever stands round it.
const OVER: f64 = 0.7;
/// The last seconds of its fall its engine burns.
const BURNS_S: f64 = 9.0;
/// The speeds, m/s, at which thick air begins to glow round it and at which it is all fire.
const GLOWS: (f64, f64) = (120.0, 500.0);
/// How many times as high as the air that can be breathed the air goes that still glows.
const THIN: f64 = 4.0;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum What {
    /// The elevator's cargo pod.
    Pod,
    /// One for the elevator's own yard: it goes up with its climber and never falls.
    Lift,
    /// A supply pod's rocket, and a methane one.
    Rocket,
    Methane,
}

/// One under way: the anchor whose tether it goes up (none: only its fall is seen), the pad it comes down on, how long its whole way is and how
/// much of it is left, s.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Away {
    pub what: What,
    pub from: Option<Block>,
    pub pad: Block,
    pub secs: f64,
    pub left: f64,
}

/// One in the air: where the middle of its floor is and how fast it goes there, m and m/s in its pad's body's frame; how hard its
/// engine burns and how hot the air round it is, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Falling {
    pub at: DVec3,
    pub v: DVec3,
    pub burn: f64,
    pub heat: f64,
}

fn eased(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Away {
    /// Whether a client can draw it.
    pub fn fits(&self) -> bool {
        (0.0..1e6).contains(&self.secs) && (0.0..1e6).contains(&self.left)
    }

    /// Whether it falls to the world its tether stands on.
    fn home(&self) -> bool {
        self.from.is_some_and(|f| f.body == self.pad.body)
    }

    /// How high its climber lets it go, m over the anchor, on a tether whose own balance height is `top` and whose far end is `end`.
    pub fn lets_go(&self, top: f64, end: f64) -> f64 {
        match self.what {
            What::Lift => top,
            _ if self.home() => (CLIMB_S * crate::tether::CLIMBS).min(top),
            _ => end,
        }
    }

    /// Where it falls from, from its pad's body's centre, the tether's foot being `foot` (in the frame, as `tether::roof`) and its balance
    /// height `top` m over that.
    fn start(&self, w: &World, tether: Option<(DVec3, DVec3, f64)>) -> DVec3 {
        let c = w.bodies[self.pad.body as usize].centre;
        if let Some((foot, up, top)) = tether.filter(|_| self.home()) {
            return foot + up * self.lets_go(top, top) - c;
        }
        // (from the same side for the same pad, each pad from its own)
        let up = (w.block_centre(self.pad) - c).normalize_or(DVec3::Z);
        let turn = (self.pad.pos.x * 7 + self.pad.pos.y * 13) as f64;
        let axis = DQuat::from_axis_angle(up, turn) * up.any_orthonormal_vector();
        DQuat::from_axis_angle(axis, SKY_DEG.to_radians()) * up * (w.block_centre(self.pad) - c).length() + DQuat::from_axis_angle(axis, SKY_DEG.to_radians()) * up * SKY_M
    }

    /// It, `left` s before it is down (under 0: it stands there); `tether`: its anchor's roof's middle, the way up and the balance
    /// height over it, m. None before its fall, and when it is gone.
    pub fn falls(&self, w: &World, left: f64, tether: Option<(DVec3, DVec3, f64)>) -> Option<Falling> {
        if self.what == What::Lift || !(-STANDS_S..FALL_S).contains(&left) {
            return None;
        }
        let c = w.bodies[self.pad.body as usize].centre;
        let pad = w.block_centre(self.pad) - c;
        let to = pad + pad.normalize_or(DVec3::Z) * 0.5;
        let from = self.start(w, tether);
        let place = |left: f64| {
            let u = 1.0 - left.max(0.0) / FALL_S;
            // round the world to over its pad, and down as it goes: slow at first, and slow at the end
            let (a, b) = (from.normalize_or(DVec3::Z), to.normalize_or(DVec3::Z));
            let axis = a.cross(b).try_normalize().unwrap_or(a.any_orthonormal_vector());
            let dir = DQuat::from_axis_angle(axis, a.angle_between(b) * eased(u / OVER)) * a;
            dir * (to.length() + (from.length() - to.length()) * (1.0 - eased(u)))
        };
        let at = place(left);
        let v = if left <= 0.0 { DVec3::ZERO } else { (place((left - 0.05).max(0.0)) - place(left + 0.05)) / (0.05 + left.min(0.05)) };
        // (the air that can be breathed ends 1.5 km up: what is over it, too thin for anything else, is what glows)
        let low = w.bodies[self.pad.body as usize].radius;
        let air = w.air_share(self.pad.body as usize, low + (at.length() - low) / THIN).sqrt();
        let burn = if left <= 0.0 { 0.0 } else { ((BURNS_S - left) / 1.5).clamp(0.0, 1.0) * (left / 1.2 + 0.3).min(1.0) };
        Some(Falling { at: c + at, v, burn, heat: ((v.length() - GLOWS.0) / (GLOWS.1 - GLOWS.0)).clamp(0.0, 1.0) * air })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tether::{roof, CLIMBS};

    fn world() -> (World, Block) {
        let w = World::with_grid(256, 32, 1, None, None, 0.0, crate::world::GENERATION);
        let b = w.bodies[0].clone();
        let at = w.block_at(b.centre + DVec3::X * (b.radius + 10.0));
        (w, at)
    }

    /// A pod leaves its climber where that is, falls without a jump, comes straight down on its pad however far round the world that is, slow at the
    /// end, and stands there a moment.
    #[test]
    fn a_pod_falls_from_its_climber_to_its_pad() {
        let (w, anchor) = world();
        let c = w.bodies[0].centre;
        let (foot, up, _) = roof(&w, anchor);
        let top = 20_000.0;
        for dir in [DVec3::X + DVec3::Y * 0.02, DVec3::Y, DVec3::NEG_X, DVec3::new(-1.0, 0.3, 0.2)] {
            let pad = w.block_at(c + dir.normalize() * (w.bodies[0].radius + 5.0));
            let a = Away { what: What::Pod, from: Some(anchor), pad, secs: CLIMB_S + FALL_S, left: CLIMB_S + FALL_S };
            let falls = |left: f64| a.falls(&w, left, Some((foot, up, top)));
            assert_eq!(falls(FALL_S + 0.1), None, "still on its climber");
            let first = falls(FALL_S - 1e-6).unwrap();
            assert!(first.at.distance(foot + up * CLIMB_S * CLIMBS) < 1.0, "let go where the climber is");
            assert_eq!(a.lets_go(top, 27_000.0), CLIMB_S * CLIMBS);
            let floor = w.block_centre(pad) + (w.block_centre(pad) - c).normalize() * 0.5;
            let mut was = first;
            for k in 1..=(FALL_S / 0.05) as usize {
                let f = falls(FALL_S - k as f64 * 0.05).unwrap();
                let went = f.at.distance(was.at);
                assert!(went < 0.05 * (was.v.length().max(f.v.length()) + 5.0), "a jump of {went:.1} m, {k}");
                assert!((f.at - c).length() > (floor - c).length() - 1e-6, "never under its pad");
                if FALL_S - k as f64 * 0.05 < FALL_S * (1.0 - OVER) - 0.1 {
                    assert!((f.at - floor).reject_from((floor - c).normalize()).length() < 0.01, "over its pad");
                }
                was = f;
            }
            assert!(was.at.distance(floor) < 0.01 && falls(0.1).unwrap().v.length() < 5.0 && falls(3.0).unwrap().burn > 0.9);
            assert_eq!(falls(-1.0).map(|f| (f.at.distance(floor) < 0.01, f.v, f.burn, f.heat)), Some((true, DVec3::ZERO, 0.0, 0.0)));
            assert_eq!(falls(-STANDS_S - 0.1), None);
        }
    }

    /// One from another world comes in high out of the sky, hot where there is air and cold where there is none; one for the yard never falls.
    #[test]
    fn one_from_another_world_comes_out_of_the_sky() {
        let (w, anchor) = world();
        for body in [0u16, 1] {
            let b = &w.bodies[body as usize];
            let pad = w.block_at(b.centre + DVec3::Y * (b.radius + 5.0));
            assert_eq!(pad.body, body);
            let a = Away { what: What::Rocket, from: None, pad, secs: 480.0, left: 480.0 };
            assert_eq!(a.falls(&w, 100.0, None), None);
            let high = (a.falls(&w, FALL_S - 0.01, None).unwrap().at - b.centre).length() - b.radius;
            assert!((SKY_M - 50.0..SKY_M + 50.0).contains(&high), "{high}");
            let hot = (0..350).map(|k| a.falls(&w, k as f64 * 0.1, None).unwrap().heat).fold(0.0, f64::max);
            assert!(if body == 0 { (0.6..=1.0).contains(&hot) } else { hot == 0.0 }, "{body}: {hot}");
        }
        let lift = Away { what: What::Lift, from: Some(anchor), pad: anchor, secs: 100.0, left: 100.0 };
        assert!((0..100).all(|k| lift.falls(&w, k as f64, None).is_none()) && lift.lets_go(20_000.0, 27_000.0) == 20_000.0);
        assert!(lift.fits() && !Away { left: f64::NAN, ..lift }.fits());
    }
}
