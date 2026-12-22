//! Client: the space elevators as they are drawn ([draft], `engine::tether`): the ribbon from the anchor to its far end, the climbers that carry
//! the pods up it, and the cabin with its rider. The server says what hangs and when a pod leaves; how high each is follows from the clock.
use engine::tether::{self, Hung, Reach, Tether, CLIMBS, RULES};
use engine::world::World;
use glam::{DMat3, DVec3};
use std::time::Instant;

const RIBBON: &str = "tether ribbon";
const CLIMBER: &str = "climber car";
const CABIN: &str = "elevator car";
/// How many times its item's size a climber on the ribbon is, and the cabin its model's metre.
const CLIMBER_BIG: f64 = 5.0;
const CABIN_BIG: f64 = 3.0;
/// The ribbon's width at its least, m, and at the last stage.
const WIDE: (f64, f64) = (0.6, 2.0);
/// Its foot over the middle of the anchor's heart, m: the anchor's roof.
const ROOF: f64 = 1.5;
/// Climbers and cabins are drawn this near, and a ribbon, m.
const CARS_M: f64 = 4000.0;
const RIBBON_M: f64 = 150_000.0;
/// A cabin is drawn on past its last word this long at the most, s (it is told each second).
const PAST_S: f64 = 1.5;

/// A model to draw: which, on which body, where the middle of its floor is, and its three sides, in the body's frame.
type Shown = (&'static str, usize, DVec3, DVec3, DVec3, DVec3);

#[derive(Default)]
pub struct Tethers {
    hung: Vec<Hung>,
    told: Option<Instant>,
    /// The climbers under way: whose, and when each left.
    cars: Vec<(engine::world::Block, Instant)>,
    /// This player and where its feet are, while it sits: the cabin it rides is drawn there, not where the last word had it.
    pub me: Option<(u32, DVec3)>,
}

impl Tethers {
    /// The server's word: a pod more sent from an anchor than it said last is a climber leaving now.
    pub fn told(&mut self, v: Vec<Hung>, now: Instant) {
        for h in &v {
            if self.hung.iter().any(|o| o.at == h.at && o.sent < h.sent) {
                self.cars.push((h.at, now));
            }
        }
        (self.hung, self.told) = (v, Some(now));
    }

    /// All there is to draw of them; `cams`: the camera on each body.
    pub fn shown(&mut self, w: &World, cams: &[(DVec3, DMat3)], now: Instant) -> Vec<Shown> {
        let mut out = Vec::new();
        let age = |t: Instant| now.duration_since(t).as_secs_f64();
        let hung = &self.hung;
        self.cars.retain(|c| hung.iter().any(|h| h.at == c.0));
        for h in hung {
            let body = h.at.body as usize;
            let (Some(b), Some(&(cam, _)), Some(stage), Ok(t)) = (w.bodies.get(body), cams.get(body), RULES.stages.get((h.stage as usize).wrapping_sub(1)), Tether::of(w, body)) else { continue };
            let heart = w.block_centre(h.at);
            let up = (heart - b.centre).normalize_or(DVec3::Z);
            let foot = heart + up * ROOF;
            let x = up.any_orthonormal_vector();
            let y = up.cross(x);
            let high = (cam - foot).dot(up);
            let side = (cam - foot - up * high).length();
            let long = t.length(&RULES, stage.reach);
            if side.hypot(high - high.clamp(0.0, long)) < RIBBON_M {
                let wide = WIDE.0 + (WIDE.1 - WIDE.0) * (h.stage - 1) as f64 / (RULES.stages.len() - 1).max(1) as f64;
                out.extend(tether::pieces(long, wide, high, side).into_iter().map(|(from, to, wide)| (RIBBON, body, foot + up * from, x * wide, up * (to - from), y * -wide)));
            }
            // (a pod for this body is let go at the balance height, one for another at the far end)
            let end = if stage.reach == Reach::Escape { long } else { t.balance - t.radius };
            self.cars.retain(|c| c.0 != h.at || age(c.1) * CLIMBS < end);
            for c in self.cars.iter().filter(|c| c.0 == h.at) {
                let at = foot + up * (age(c.1) * CLIMBS);
                if at.distance(cam) < CARS_M {
                    out.push((CLIMBER, body, at, x * CLIMBER_BIG, up * CLIMBER_BIG, y * -CLIMBER_BIG));
                }
            }
            if let Some(c) = h.cabin {
                let past = self.told.map_or(0.0, age).min(PAST_S);
                let feet = match self.me {
                    Some((id, feet)) if id == c.rider => feet,
                    _ => DVec3::from_array(c.from) + up * (c.up + c.speed * past).max(0.0),
                };
                if feet.distance(cam) < CARS_M {
                    // (its open side to the ribbon)
                    let z = (foot - feet).reject_from(up).normalize_or(y);
                    out.push((CABIN, body, feet, up.cross(z) * CABIN_BIG, up * CABIN_BIG, z * CABIN_BIG));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A climber leaves when the server's count goes up, not on the first word of a tether, and is gone at its end; the cabin stands under its own
    /// rider's feet.
    #[test]
    fn climbers_leave_by_the_count_and_the_cabin_follows_its_rider() {
        let w = World::with_grid(256, 32, 1, None, None, 0.0, engine::world::GENERATION);
        let at = w.block_at(w.bodies[0].centre + DVec3::X * (w.bodies[0].radius + 10.0));
        let cams: Vec<(DVec3, DMat3)> = w.bodies.iter().map(|_| (w.block_centre(at) + DVec3::Y * 20.0, DMat3::IDENTITY)).collect();
        let from = (w.block_centre(at) + DVec3::Y * 4.0).to_array();
        let hung = |sent, cabin| vec![Hung { at, stage: 1, sent, cabin }];
        let count = |v: &[Shown], n: &str| v.iter().filter(|s| s.0 == n).count();
        let (mut t, now) = (Tethers::default(), Instant::now());
        t.told(hung(7, None), now);
        let v = t.shown(&w, &cams, now);
        assert!(count(&v, RIBBON) > 3 && count(&v, CLIMBER) == 0);
        t.told(hung(8, Some(tether::Cabin { rider: 3, from, up: 50.0, speed: 10.0 })), now);
        let later = now + std::time::Duration::from_secs(1);
        let v = t.shown(&w, &cams, later);
        assert_eq!((count(&v, CLIMBER), count(&v, CABIN)), (1, 1));
        let cabin = v.iter().find(|s| s.0 == CABIN).unwrap().2;
        assert!((cabin.distance(DVec3::from_array(from)) - 60.0).abs() < 0.1);
        t.me = Some((3, DVec3::from_array(from)));
        assert_eq!(t.shown(&w, &cams, later).iter().find(|s| s.0 == CABIN).unwrap().2, DVec3::from_array(from));
        assert_eq!(count(&t.shown(&w, &cams, now + std::time::Duration::from_secs(3600)), CLIMBER), 0);
    }
}
