//! Client: the space elevators as they are drawn ([draft], `engine::tether`): on the anchor a claw of four jointed arms that holds a tower of
//! eight sides, which goes up round the ribbon to its far end; ring stations on it, one more each stage, and one at the balance height where the
//! cabin stands; the climbers that carry the pods up its side, and the cabin with its rider. The server says what hangs and when a pod
//! leaves; how high each is follows from the clock.
use engine::tether::{self, Hung, Reach, Tether, CLIMBS, RULES};
use engine::world::World;
use glam::{DMat3, DVec3};
use std::time::Instant;

const MAST: &str = "elevator mast";
const FAR: &str = "elevator mast far";
const HEAD: &str = "elevator mast head";
const CLAW: &str = "elevator claw";
const STATION: &str = "elevator station";
const CLIMBER: &str = "climber car";
const CABIN: &str = "elevator car";
/// How many times its item's size a climber is, the cabin its model's metre, and the tower's pieces theirs.
const CLIMBER_BIG: f64 = 5.0;
const CABIN_BIG: f64 = 3.0;
const BIG: f64 = engine::yardframe::BIG;
/// A length of the tower, m; how far from the eye they are drawn as they are, plainer pieces past that; and the tower's width.
const LENGTH: f64 = 12.0;
const NEAR_M: f64 = 144.0;
const WIDE: f64 = 2.75;
/// How high the drums the claw holds begin, m, and how far beside the tower's middle its climbers go.
const HEAD_UP: f64 = 28.5;
const CLIMBER_OUT: f64 = 2.6;
/// The ring stations over the ground, m, and how many times the model's size each is: one a stage, each seen over the one under it.
const STATIONS: [(f64, f64); 5] = [(330.0, 2.0), (720.0, 2.8), (1300.0, 3.8), (2200.0, 5.0), (3600.0, 6.5)];
/// The one at the balance height hangs this far over the anchor's roof there, m: its lit deck over the cabin's roof.
/// Climbers, cabins and the claw are drawn this near, m, a station as many times its size, and the tower.
const CARS_M: f64 = 4000.0;
const STATION_M: f64 = 12_000.0;
const TOWER_M: f64 = 150_000.0;
/// The shipyard is drawn this near, m; the ring station over it hangs this high over its floor, and is this many times its size.
const YARD_M: f64 = 12_000.0;
const OVER: (f64, f64) = (75.0, 1.8);
/// A cabin is drawn on past its last word this long at the most, s (it is told each second).
const PAST_S: f64 = 1.5;

/// A model to draw: which, on which body, where the middle of its floor is, and its three sides, in the body's frame.
pub type Shown = (&'static str, usize, DVec3, DVec3, DVec3, DVec3);

#[derive(Default)]
pub struct Tethers {
    hung: Vec<Hung>,
    told: Option<Instant>,
    /// The first word there was: what the yards' cranes go by.
    first: Option<Instant>,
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
        self.first.get_or_insert(now);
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
            let (foot, up, x) = tether::roof(w, h.at);
            let y_side = up.cross(x);
            let high = (cam - foot).dot(up);
            let side = (cam - foot - up * high).length();
            let long = t.length(&RULES, stage.reach);
            let top = t.balance - b.radius;
            if side.hypot(high - high.clamp(0.0, long)) < TOWER_M {
                // (whole lengths by the eye, plain pieces under and over them)
                let mut whole = (0.0, 0.0);
                if side < NEAR_M {
                    let cell = |h: f64| (h / LENGTH).floor().clamp(0.0, (long / LENGTH).floor()) * LENGTH;
                    whole = (cell(high - NEAR_M), cell(high + NEAR_M));
                    let n = ((whole.1 - whole.0) / LENGTH).round() as usize;
                    out.extend((0..n).map(|k| (MAST, body, foot + up * (whole.0 + k as f64 * LENGTH), x * BIG, up * BIG, y_side * -BIG)));
                }
                for (from, to, wide) in tether::pieces(long, WIDE, high, side) {
                    for (from, to) in [(from, to.min(whole.0)), (from.max(whole.1), to)].into_iter().filter(|p| p.0 < p.1) {
                        // (its model is a quarter metre a side)
                        out.push((FAR, body, foot + up * from, x * wide * 4.0, up * (to - from) * 4.0, y_side * -wide * 4.0));
                    }
                }
            }
            if foot.distance(cam) < CARS_M {
                out.push((HEAD, body, foot + up * HEAD_UP, x * BIG, up * BIG, y_side * -BIG));
                // (an arm over each corner of the anchor)
                for k in 0..4 {
                    let (s, c) = (std::f64::consts::FRAC_PI_4 + std::f64::consts::FRAC_PI_2 * k as f64).sin_cos();
                    let out_way = x * c + y_side * s;
                    out.push((CLAW, body, foot, out_way * BIG, up * BIG, out_way.cross(up) * BIG));
                }
            }
            for (at, big) in STATIONS.into_iter().take(h.stage as usize).filter(|s| s.0 < top * 0.8) {
                let at = foot + up * at;
                if at.distance(cam) < STATION_M * big {
                    out.push((STATION, body, at, x * BIG * big, up * BIG * big, y_side * -BIG * big));
                }
            }
            let y = tether::yard(w, h.at, t.balance);
            if crate::yards::heart(&y, stage.yard as f64).distance(cam) < YARD_M {
                // (where the tower goes past it)
                let by = y.middle - y.along * tether::YARD_OFF;
                out.extend(crate::yards::shown(body, &y, stage.yard as f64, self.first.map_or(0.0, age)));
                out.push((STATION, body, by + up * OVER.0, x * BIG * OVER.1, up * BIG * OVER.1, y_side * -BIG * OVER.1));
            }
            // (a pod for this body is let go at the balance height, one for another at the far end)
            let end = if stage.reach == Reach::Escape { long } else { top };
            self.cars.retain(|c| c.0 != h.at || age(c.1) * CLIMBS < end);
            for c in self.cars.iter().filter(|c| c.0 == h.at) {
                let at = foot + x * CLIMBER_OUT + up * (age(c.1) * CLIMBS);
                if at.distance(cam) < CARS_M {
                    out.push((CLIMBER, body, at, x * CLIMBER_BIG, up * CLIMBER_BIG, y_side * -CLIMBER_BIG));
                }
            }
            if let Some(c) = h.cabin {
                let past = self.told.map_or(0.0, age).min(PAST_S);
                let feet = match self.me {
                    Some((id, feet)) if id == c.rider => feet,
                    _ => DVec3::from_array(c.from) + up * (c.up + c.speed * past).max(0.0),
                };
                if feet.distance(cam) < CARS_M {
                    // (its open side to the tower)
                    let z = (foot - feet).reject_from(up).normalize_or(y_side);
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
        assert!(count(&v, FAR) > 3 && count(&v, MAST) > 5 && count(&v, CLIMBER) == 0);
        // (one ring station for the stage, one over the yard)
        assert_eq!((count(&v, CLAW), count(&v, HEAD), count(&v, STATION)), (4, 1, 2));
        // the tower goes up whole: every piece begins where the one under it ends
        let (foot, up, _) = tether::roof(&w, at);
        let mut ends: Vec<(f64, f64)> = v.iter().filter(|s| [MAST, FAR].contains(&s.0)).map(|s| ((s.2 - foot).dot(up), if s.0 == MAST { LENGTH } else { s.4.length() / 4.0 })).collect();
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(ends[0].0.abs() < 1e-6 && ends.windows(2).all(|w| (w[0].0 + w[0].1 - w[1].0).abs() < 1e-3), "{ends:?}");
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
