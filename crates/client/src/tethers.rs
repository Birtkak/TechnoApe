//! Client: the space elevators as they are drawn ([draft], `engine::tether`): on the anchor a claw of four jointed arms that holds a tower of
//! eight sides, which goes up round the ribbon to its far end; ring stations on it, one more each stage, and one at the balance height where the
//! cabin stands; the climbers that carry the pods up its side, and the cabin with its rider; and what falls out of the sky onto a
//! pad, let go by a climber or come from another world (`engine::pods`). The server says what hangs and when a pod leaves; where each is follows
//! from the clock.
use engine::pods::{Away, Falling, What};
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
/// How many times its item's size a falling pod is drawn, and a rocket.
const POD_BIG: f64 = 3.0;
const ROCKET_BIG: f64 = 7.0;
/// One let go at the far end is slung off this fast, m/s, and drawn so long, s.
const SLUNG: f64 = 260.0;
const SLUNG_S: f64 = 15.0;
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

/// The sound of what climbs the tower, and how far off it is gone, m.
pub(crate) const CLIMB: &str = "climber.run";
const CLIMB_M: f32 = 200.0;
/// A climber gathers its speed over this long, s, and has then come as far as one at full speed all the way (`Away::lets_go` counts on it).
const GATHER_S: f64 = 20.0;

/// How high a climber is `gone` seconds after it left, m, one that lets go after `ends`.
fn climbed(gone: f64, ends: f64) -> f64 {
    let over = GATHER_S.min(ends).max(1e-3);
    if gone >= over { gone * CLIMBS } else { CLIMBS * gone * gone * (2.0 * over - gone) / (over * over) }
}

/// A model to draw: which, on which body, where the middle of its floor is, and its three sides, in the body's frame.
pub type Shown = (&'static str, usize, DVec3, DVec3, DVec3, DVec3);

#[derive(Default)]
pub struct Tethers {
    hung: Vec<Hung>,
    told: Option<Instant>,
    /// The first word there was: what the yards' cranes go by.
    first: Option<Instant>,
    /// The pods and rockets under way, as told, and when.
    pub aways: Vec<(Away, Instant)>,
    /// This player and where its feet are, while it sits: the cabin it rides is drawn there, not where the last word had it.
    pub me: Option<(u32, DVec3)>,
    /// What climbs now, as it was last drawn: on which body, where, and the share of the full speed it goes at.
    cars: Vec<(usize, DVec3, f32)>,
    /// The share of the full speed the cabin this player rides goes at.
    pub(crate) ride: f32,
}

impl Tethers {
    /// The climbers and cabins on their way up or down the tower, as `ear` on `body` hears them.
    pub(crate) fn heard(&self, body: usize, ear: DVec3, hall: &mut crate::models::Hall) {
        for (_, at, pace) in self.cars.iter().filter(|c| c.0 == body && c.2 > 0.0) {
            hall.add_at(CLIMB, *at - ear, CLIMB_M, *pace);
        }
    }

    /// The server's word on the pods and rockets that set out.
    pub fn away(&mut self, v: Vec<Away>, now: Instant) {
        self.aways.extend(v.into_iter().map(|a| (a, now)));
    }

    /// Those in the air now, or just down: which, and where it is (`Away::falls`).
    pub fn falling(&self, w: &World, now: Instant) -> Vec<(Away, Falling, f64)> {
        let one = |(a, told): &(Away, Instant)| {
            let left = a.left - now.duration_since(*told).as_secs_f64();
            // (what is still far off is not worked out)
            let falls = a.what != What::Lift && left < engine::pods::FALL_S;
            let foot = a.from.filter(|f| falls && f.body == a.pad.body).and_then(|f| {
                let (foot, up, x) = tether::roof(w, f);
                Some((foot + x * CLIMBER_OUT, up, Tether::of(w, f.body as usize).ok()?.balance - w.bodies[f.body as usize].radius))
            });
            Some((*a, a.falls(w, left, foot).filter(|_| falls)?, left))
        };
        self.aways.iter().filter_map(one).collect()
    }

    /// The server's word on what hangs.
    pub fn told(&mut self, v: Vec<Hung>, now: Instant) {
        self.first.get_or_insert(now);
        (self.hung, self.told) = (v, Some(now));
    }

    /// All there is to draw of them; `cams`: the camera on each body.
    pub fn shown(&mut self, w: &World, cams: &[(DVec3, DMat3)], now: Instant) -> Vec<Shown> {
        let mut out = Vec::new();
        let age = |t: Instant| now.duration_since(t).as_secs_f64();
        self.cars.clear();
        self.ride = 0.0;
        let hung = &self.hung;
        self.aways.retain(|a| age(a.1) < a.0.left + engine::pods::STANDS_S);
        for (a, f, _) in self.falling(w, now) {
            let body = a.pad.body as usize;
            let Some(&(cam, _)) = cams.get(body) else { continue };
            if f.at.distance(cam) < CARS_M {
                let up = (f.at - w.bodies[body].centre).normalize_or(DVec3::Z);
                let x = up.any_orthonormal_vector();
                let (name, big) = match a.what {
                    What::Rocket => ("carrier rocket", ROCKET_BIG),
                    What::Methane => ("methane rocket", ROCKET_BIG),
                    _ => ("cargo pod", POD_BIG),
                };
                out.push((name, body, f.at, x * big, up * big, x.cross(up) * big));
            }
        }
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
            // (a pod for this body is let go low down, one for the yard goes up to it, and one for another world to the far end, to be slung off)
            for (a, told) in self.aways.iter().filter(|a| a.0.from == Some(h.at)) {
                let gone = a.secs - a.left + age(*told);
                let ends = a.lets_go(top, long);
                let up_m = climbed(gone, ends / CLIMBS);
                let at = foot + x * CLIMBER_OUT + up * up_m.min(ends);
                let flung = gone - ends / CLIMBS;
                let slung = a.what == What::Pod && a.pad.body != h.at.body && (0.0..SLUNG_S).contains(&flung);
                if up_m < ends && at.distance(cam) < CARS_M {
                    self.cars.push((body, at, 1.0));
                    out.push((CLIMBER, body, at, x * CLIMBER_BIG, up * CLIMBER_BIG, y_side * -CLIMBER_BIG));
                } else if slung {
                    // (on along the way the tether swings, and out)
                    let at = at + (DVec3::Z.cross(up).normalize_or(x) + up * 0.4) * SLUNG * flung;
                    if at.distance(cam) < CARS_M {
                        out.push(("cargo pod", body, at, x * POD_BIG, up * POD_BIG, y_side * -POD_BIG));
                    }
                }
            }
            if let Some(c) = h.cabin {
                let past = self.told.map_or(0.0, age).min(PAST_S);
                let feet = match self.me {
                    Some((id, feet)) if id == c.rider => feet,
                    _ => DVec3::from_array(c.from) + up * (c.up + c.speed * past).max(0.0),
                };
                if feet.distance(cam) < CARS_M {
                    // (it stands where its rider got in and at the top: no sound then)
                    let pace = ((c.speed.abs() / CLIMBS).min(1.0) as f32).sqrt();
                    self.cars.push((body, feet, pace));
                    if self.me.is_some_and(|m| m.0 == c.rider) {
                        self.ride = pace;
                    }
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

    /// A climber goes up as a pod sets out, lets it go where it falls from, and the pod stands on its pad and is gone; the cabin stands under its own
    /// rider's feet.
    #[test]
    fn climbers_leave_with_their_pods_and_the_cabin_follows_its_rider() {
        let w = World::with_grid(256, 32, 1, None, None, 0.0, engine::world::GENERATION);
        let at = w.block_at(w.bodies[0].centre + DVec3::X * (w.bodies[0].radius + 10.0));
        let cams: Vec<(DVec3, DMat3)> = w.bodies.iter().map(|_| (w.block_centre(at) + DVec3::Y * 20.0, DMat3::IDENTITY)).collect();
        let from = (w.block_centre(at) + DVec3::Y * 4.0).to_array();
        let hung = |cabin| vec![Hung { at, stage: 1, cabin }];
        let count = |v: &[Shown], n: &str| v.iter().filter(|s| s.0 == n).count();
        let (mut t, now) = (Tethers::default(), Instant::now());
        t.told(hung(None), now);
        let v = t.shown(&w, &cams, now);
        assert!(count(&v, FAR) > 3 && count(&v, MAST) > 5 && count(&v, CLIMBER) == 0);
        // (one ring station for the stage, one over the yard)
        assert_eq!((count(&v, CLAW), count(&v, HEAD), count(&v, STATION)), (4, 1, 2));
        // the tower goes up whole: every piece begins where the one under it ends
        let (foot, up, _) = tether::roof(&w, at);
        let mut ends: Vec<(f64, f64)> = v.iter().filter(|s| [MAST, FAR].contains(&s.0)).map(|s| ((s.2 - foot).dot(up), if s.0 == MAST { LENGTH } else { s.4.length() / 4.0 })).collect();
        ends.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(ends[0].0.abs() < 1e-6 && ends.windows(2).all(|w| (w[0].0 + w[0].1 - w[1].0).abs() < 1e-3), "{ends:?}");
        t.away(vec![Away { what: What::Pod, from: Some(at), pad: at, secs: 60.0, left: 60.0 }], now);
        t.told(hung(Some(tether::Cabin { rider: 3, from, up: 50.0, speed: 10.0 })), now);
        let later = now + std::time::Duration::from_secs(1);
        let v = t.shown(&w, &cams, later);
        assert_eq!((count(&v, CLIMBER), count(&v, CABIN)), (1, 1));
        let cabin = v.iter().find(|s| s.0 == CABIN).unwrap().2;
        assert!((cabin.distance(DVec3::from_array(from)) - 60.0).abs() < 0.1);
        // both are heard, the cabin by one beside it alone, and neither on another body
        let heard = |t: &Tethers, body: usize, ear: DVec3| { let mut h = crate::models::Hall::default(); t.heard(body, ear, &mut h); h.heard(&[]).iter().map(|h| h.1).sum::<f32>() };
        let (by, far, away) = (heard(&t, 0, cabin), heard(&t, 0, cabin + up * 1000.0), heard(&t, 1, cabin));
        assert!(by > 0.1 && far == 0.0 && away == 0.0, "{by} {far} {away}");
        t.me = Some((3, DVec3::from_array(from)));
        assert_eq!(t.shown(&w, &cams, later).iter().find(|s| s.0 == CABIN).unwrap().2, DVec3::from_array(from));
        // (what one rides oneself is felt; a cabin that stands is silent, and so is the tower once the climber let go)
        assert!(t.ride > 0.1, "{}", t.ride);
        let ears = |t: &Tethers| t.cars.iter().map(|c| heard(t, 0, c.1)).sum::<f32>();
        assert!(ears(&t) > 0.1);
        let mut stands = Tethers::default();
        stands.away(vec![Away { what: What::Pod, from: Some(at), pad: at, secs: 60.0, left: 60.0 }], now);
        stands.told(hung(Some(tether::Cabin { rider: 3, from, up: 50.0, speed: 0.0 })), now);
        stands.me = t.me;
        stands.shown(&w, &cams, now + std::time::Duration::from_secs(40));
        assert_eq!((ears(&stands), stands.ride), (0.0, 0.0));
        // a climber starts from rest, never goes back, and is where it lets go in time
        assert!(climbed(1.0, 25.0) < 20.0 && (climbed(24.0, 25.0) - 24.0 * CLIMBS).abs() < 1e-9 && (climbed(3.0, 3.0) - 3.0 * CLIMBS).abs() < 1e-9);
        assert!((0..250).all(|k| climbed(k as f64 * 0.1, 25.0) < climbed(k as f64 * 0.1 + 0.1, 25.0)));
        let mut then = |s: f64| { let v = t.shown(&w, &cams, now + std::time::Duration::from_secs_f64(s)); (count(&v, CLIMBER), v.iter().find(|s| s.0 == "cargo pod").map(|s| s.2)) };
        // (as high as this small world's tether carries it, if that is lower)
        let ends = Away { what: What::Pod, from: Some(at), pad: at, secs: 60.0, left: 60.0 }.lets_go(Tether::of(&w, 0).unwrap().balance - w.bodies[0].radius, f64::MAX);
        let (before, let_go) = (then(ends / CLIMBS - 0.1), then(25.1));
        assert_eq!((before.0, before.1, let_go.0), (1, None, 0));
        assert!((let_go.1.unwrap().distance(foot) - ends).abs() < 30.0, "{let_go:?}");
        assert!(then(61.0).1.unwrap().distance(w.block_centre(at)) < 0.6);
        assert_eq!(then(65.0), (0, None));
    }

    /// Three hundred pods in the air at once are worked out in a small part of a frame.
    #[test]
    fn three_hundred_pods_cost_little_a_frame() {
        let w = World::with_grid(256, 32, 1, None, None, 0.0, engine::world::GENERATION);
        let c = w.bodies[0].centre;
        let cams: Vec<(DVec3, DMat3)> = w.bodies.iter().map(|b| (b.centre + DVec3::X * (b.radius + 20.0), DMat3::IDENTITY)).collect();
        let (mut t, now) = (Tethers::default(), Instant::now());
        let pad = |k: usize| w.block_at(c + DVec3::new(1.0, k as f64 * 0.002, k as f64 * 0.001).normalize() * (w.bodies[0].radius + 5.0));
        t.away((0..300).map(|k| Away { what: What::Pod, from: None, pad: pad(k), secs: 60.0, left: 1.0 + k as f64 * 0.1 }).collect(), now);
        let start = Instant::now();
        for _ in 0..20 {
            // (worked out twice a frame, once for the models and once for the fires; only the near ones are drawn)
            assert!(t.falling(&w, now).len() == 300 && t.shown(&w, &cams, now).len() > 100);
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / 20.0;
        println!("300 pods: {ms:.3} ms a frame");
        assert!(ms < 5.0, "{ms:.3} ms a frame");
    }
}
