//! The sounds that answer the world (ADR 0268): birds by day and crickets on warm nights where things grow,
//! quiet in rain, cold, caves and airless places; the wind's gusts and its lull under cover; footsteps louder
//! the faster, crunching on snow.

use glam::DVec3;

/// A walk's speed, m/s: its footsteps play at their row's own gain.
const WALK: f64 = 4.3;

/// Bird calls a second round the head. `day`: the sun's light 0..1 (a twilight's half light sings most, the
/// dawn and dusk chorus); `temp` C; `rain` mm an hour; `life` the share of growing ground about (0..1);
/// `air` how much the air carries; `room` how closed in the head is (`audio::room`'s share, 1 in a cave).
pub fn birds(day: f32, temp: f32, rain: f32, life: f32, air: f32, room: f32) -> f32 {
    let chorus = day + 1.5 * 4.0 * day * (1.0 - day);
    0.2 * chorus * ramp(temp, 0.0, 8.0) * dry(rain) * life * air * (1.0 - room.clamp(0.0, 1.0))
}

/// The crickets' loudness (the held row `crickets`): warm nights over growing ground.
pub fn crickets(day: f32, temp: f32, rain: f32, life: f32, air: f32, room: f32) -> f32 {
    0.5 * (1.0 - ramp(day, 0.1, 0.5)) * ramp(temp, 10.0, 18.0) * dry(rain) * life * air * (1.0 - room.clamp(0.0, 1.0))
}

/// The wind's gusts: 1 in a calm, swinging slowly round 1 the harder it blows (`blow` m/s), never quieter than
/// half or louder than half again. `t` seconds.
pub fn gust(t: f64, blow: f32) -> f32 {
    let depth = (blow / 12.0).min(0.5);
    let w = ((t * 0.07 * std::f64::consts::TAU).sin() * 0.5 + (t * 0.13 * std::f64::consts::TAU + 1.3).sin() * 0.3 + (t * 0.31 * std::f64::consts::TAU + 2.1).sin() * 0.2) as f32;
    1.0 + depth * w
}

/// The wind under cover: a cave or a hut keeps most of it out (`room` as in `birds`).
pub fn shelter(room: f32) -> f32 {
    1.0 - 0.75 * room.clamp(0.0, 1.0)
}

/// A footstep's gain by the body's speed, m/s: a walk's 1, a creep's quieter, a sprint's louder.
pub fn step_gain(speed: f64) -> f32 {
    (0.55 + speed / WALK * 0.45).clamp(0.5, 1.35) as f32
}

/// 0 below `a`, 1 above `b`, smooth between.
fn ramp(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 1 when dry, nothing by a steady rain (4 mm an hour).
fn dry(rain: f32) -> f32 {
    1.0 - ramp(rain, 0.3, 4.0)
}

/// What the ambience keeps between frames.
#[derive(Default)]
pub struct Ambience {
    /// the share of growing ground under the feet, followed slowly (`feel`)
    pub life: f32,
    /// seconds to the next bird call
    next: f64,
    seed: u32,
    known: bool,
    /// when `feel` was last called, seconds
    pub felt_at: f64,
}

impl Ambience {
    /// Called once a second with whether the ground under the feet grows (grass, plants): the share follows
    /// it over about half a minute, so a walk out of the wood fades the birds.
    pub fn feel(&mut self, growing: bool) {
        let g = if growing { 1.0 } else { 0.0 };
        self.life = if self.known { self.life + (g - self.life) * 0.035 } else { g };
        self.known = true;
    }

    /// Whether a bird calls this frame at `rate` a second (`birds`), and where: 10 to 30 m off round the head,
    /// a few metres up (in the trees). `up` and `fwd` the head's.
    pub fn bird(&mut self, rate: f32, dt: f64, ear: DVec3, up: DVec3, fwd: DVec3) -> Option<DVec3> {
        if !(rate > 0.001) {
            self.next = 0.0;
            return None;
        }
        self.next = self.next.min(30.0) - dt;
        if self.next > 0.0 {
            return None;
        }
        // calls at random, `rate` a second on the mean (an exponential wait)
        let first = self.next == -dt;
        self.next = -(1.0 - self.rnd()).ln() / rate as f64;
        if first {
            return None;
        }
        let a = self.rnd() * std::f64::consts::TAU;
        let side = fwd.cross(up).normalize_or_zero();
        let d = 10.0 + 20.0 * self.rnd();
        Some(ear + (fwd * a.cos() + side * a.sin()) * d + up * (2.0 + 6.0 * self.rnd()))
    }

    fn rnd(&mut self) -> f64 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f64 / (1u32 << 24) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn birds_by_day_crickets_by_night() {
        // a mild dry day in a wood: birds, no crickets; a warm night: crickets, few birds
        assert!(birds(1.0, 15.0, 0.0, 1.0, 1.0, 0.0) > 0.15);
        assert!(crickets(1.0, 22.0, 0.0, 1.0, 1.0, 0.0) < 0.01);
        assert!(crickets(0.0, 22.0, 0.0, 1.0, 1.0, 0.0) > 0.4);
        assert!(birds(0.0, 22.0, 0.0, 1.0, 1.0, 0.0) < 0.01);
        // the dawn sings more than noon
        assert!(birds(0.5, 15.0, 0.0, 1.0, 1.0, 0.0) > birds(1.0, 15.0, 0.0, 1.0, 1.0, 0.0));
    }

    #[test]
    fn quiet_in_rain_cold_caves_space_and_barren_ground() {
        let day = |temp, rain, life, air, room| birds(1.0, temp, rain, life, air, room);
        assert!(day(15.0, 6.0, 1.0, 1.0, 0.0) < 0.01, "rain");
        assert!(day(-5.0, 0.0, 1.0, 1.0, 0.0) < 0.01, "cold");
        assert!(day(15.0, 0.0, 0.0, 1.0, 0.0) < 0.01, "rock and sand");
        assert!(day(15.0, 0.0, 1.0, 0.0, 0.0) < 0.01, "no air");
        assert!(day(15.0, 0.0, 1.0, 1.0, 1.0) < 0.01, "a cave");
        assert!(crickets(0.0, 8.0, 0.0, 1.0, 1.0, 0.0) < 0.01, "a cool night");
    }

    #[test]
    fn the_wind_gusts_only_when_it_blows() {
        let calm: Vec<f32> = (0..600).map(|i| gust(i as f64 * 0.1, 0.0)).collect();
        assert!(calm.iter().all(|g| (g - 1.0).abs() < 1e-6));
        let wild: Vec<f32> = (0..600).map(|i| gust(i as f64 * 0.1, 15.0)).collect();
        let (lo, hi) = wild.iter().fold((9.0f32, 0.0f32), |(a, b), &g| (a.min(g), b.max(g)));
        assert!(lo >= 0.5 && hi <= 1.5 && hi - lo > 0.4, "{lo} {hi}");
        assert!(shelter(1.0) < 0.3 && shelter(0.0) == 1.0);
    }

    #[test]
    fn steps_follow_the_speed() {
        assert!((step_gain(4.3) - 1.0).abs() < 0.01);
        assert!(step_gain(6.5) > 1.15 && step_gain(1.3) < 0.75);
    }

    #[test]
    fn birds_call_at_their_rate_round_the_head() {
        let mut a = Ambience::default();
        let (ear, up, fwd) = (DVec3::new(0.0, 0.0, 100.0), DVec3::Z, DVec3::X);
        let mut n = 0;
        for _ in 0..60 * 600 {
            if let Some(p) = a.bird(0.5, 1.0 / 60.0, ear, up, fwd) {
                let d = p - ear;
                let flat = (d - up * d.dot(up)).length();
                assert!((10.0..=30.01).contains(&flat) && d.dot(up) >= 2.0 && d.dot(up) <= 8.0, "{d}");
                n += 1;
            }
        }
        // 600 s at 0.5 a second
        assert!((240..360).contains(&n), "{n}");
        assert_eq!(a.bird(0.0, 1.0, ear, up, fwd), None);
        assert_eq!(a.bird(f32::NAN, 1.0, ear, up, fwd), None);
        // a wait drawn at a trickle is cut short once the birds wake (the review of 0268)
        let mut b = Ambience::default();
        b.bird(0.002, 0.1, ear, up, fwd);
        b.bird(0.002, 0.1, ear, up, fwd);
        assert!((0..60 * 40).any(|_| b.bird(1.0, 1.0 / 60.0, ear, up, fwd).is_some()));
    }

    #[test]
    fn life_follows_the_ground_slowly() {
        let mut a = Ambience::default();
        a.feel(true);
        assert_eq!(a.life, 1.0);
        for _ in 0..10 {
            a.feel(false);
        }
        assert!(a.life > 0.6 && a.life < 0.8, "{}", a.life);
    }
}
