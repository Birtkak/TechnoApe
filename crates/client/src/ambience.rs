//! The sounds that answer the world (ADR 0268): birds by day and crickets on warm nights where things grow,
//! quiet in rain, cold, caves and airless places; the wind's gusts and its lull under cover; footsteps louder
//! the faster, crunching on snow.

use glam::DVec3;

/// A walk's speed, m/s: its footsteps play at their row's own gain.
const WALK: f64 = 4.3;

/// Bird calls a second round the head. Inputs: `day` sun light 0..1; `temp` C; `rain` mm/h; `life` growing ground
/// about, 0..1; `air` carry; `room` closedness (`audio::room`, 1 in a cave).
pub fn birds(day: f32, temp: f32, rain: f32, life: f32, air: f32, room: f32) -> f32 {
    let chorus = day + 1.5 * 4.0 * day * (1.0 - day);
    0.2 * chorus * ramp(temp, 0.0, 8.0) * dry(rain) * life * air * (1.0 - room.clamp(0.0, 1.0))
}

/// The crickets' loudness (the held row `crickets`): warm nights over growing ground.
pub fn crickets(day: f32, temp: f32, rain: f32, life: f32, air: f32, room: f32) -> f32 {
    0.5 * (1.0 - ramp(day, 0.1, 0.5)) * ramp(temp, 10.0, 18.0) * dry(rain) * life * air * (1.0 - room.clamp(0.0, 1.0))
}

/// The monolith's hum (the held row `monolith.hum`), `off` m from its nearest side: whole at its foot, gone 400 m off by day and
/// 700 m off by night, when little else is heard.
pub fn monolith(off: f64, day: f32, air: f32) -> f32 {
    let far = 700.0 - 300.0 * day.clamp(0.0, 1.0);
    let k = 1.0 - (off as f32 / far).clamp(0.0, 1.0);
    k * k * air
}

/// A waterfall `high` m high, `off` m away (the held row `water.fall`): the higher the louder and the farther heard.
pub fn waterfall(off: f64, high: f64, air: f32) -> f32 {
    let far = 40.0 + 8.0 * high.min(20.0);
    let k = (1.0 - off / far).clamp(0.0, 1.0) as f32;
    (0.4 + 0.03 * high.min(20.0) as f32) * k * k * air
}

/// Gusts: 1 when calm, swinging round 1 as `blow` (m/s) rises; never under half or over half again. `t` seconds.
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

/// How much longer a stride is than a walk's at `speed` m/s: running steps lengthen (stride ~ speed^0.6, as `body`), so a sprint's
/// footsteps don't crowd each other (bugs/2026-12-23_14-08-15).
pub fn stretch(speed: f64) -> f64 {
    (speed / WALK).max(1.0).powf(0.6)
}

/// No step sounds within this many seconds of the last: a small landing just after one (`frame/eye.rs`).
pub const STEP_GAP_S: f64 = 0.25;

#[test]
fn a_sprints_footsteps_come_little_quicker_than_a_walks() {
    let every = |v: f64| crate::app::STEP_M * stretch(v) / v;
    let sprint = WALK * engine::phys::SPRINT;
    assert!((every(WALK) - 0.42).abs() < 0.01 && every(sprint) > 0.34 && every(sprint) < every(WALK), "{} s, {} s", every(WALK), every(sprint));
    assert_eq!(stretch(1.0), 1.0);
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

// --- the rows ADR 0446 left waiting, played (ADR 0447) ---

/// Drips a second in a cave (`Ambience::drip`).
pub const DRIP_RATE: f64 = 0.2;

/// What a cell round the head sounds of (`near`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cell {
    Air,
    /// grass, a plant or leaves: what the wind rustles
    Plant,
    /// still water (a lake, the sea)
    Calm,
    /// a river's water
    Flow,
    Lava,
}

/// Water, lava, plants near the head (`near`): nearest of each in metres (`f64::MAX`: none); plant share.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Near {
    pub flow: f64,
    pub calm: f64,
    pub lava: f64,
    pub plants: f32,
}

impl Default for Near {
    fn default() -> Near {
        Near { flow: f64::MAX, calm: f64::MAX, lava: f64::MAX, plants: 0.0 }
    }
}

/// shortcut: water or lava more than about 3.4 m under the feet (a cliff over the sea) is not heard; add a deeper
/// height if that is missed.
/// How far round the head `near` looks, metres: rings of twelve, and the head's own column.
const RINGS: [f64; 9] = [0.0, 1.5, 3.0, 5.0, 7.0, 10.0, 14.0, 19.0, 24.0];
/// Column heights, metres from the eye (feet 1.6 under): leaves over head, ground top, water or lava below.
const HEIGHTS: [f64; 4] = [1.0, -1.0, -2.5, -5.0];

/// Water, lava, plants round the eye (`cell`: what a point holds), once a second: 97 columns to 24 m, four heights
/// each, plants to 10 m. The game takes a ring a frame (`Scan`); this is its test reference.
#[cfg(test)]
pub fn near(eye: DVec3, up: DVec3, fwd: DVec3, cell: &dyn Fn(DVec3) -> Cell) -> Near {
    let (mut n, mut plants, mut looked) = (Near::default(), 0u32, 0u32);
    for k in 0..RINGS.len() {
        ring(k, eye, up, fwd, cell, &mut n, &mut plants, &mut looked);
    }
    n.plants = plants as f32 / looked as f32;
    n
}

/// One ring of `near` (the k-th of `RINGS`) into what is found so far.
#[allow(clippy::too_many_arguments)]
fn ring(k: usize, eye: DVec3, up: DVec3, fwd: DVec3, cell: &dyn Fn(DVec3) -> Cell, n: &mut Near, plants: &mut u32, looked: &mut u32) {
    let (fwd, side) = level(fwd, up);
    let r = RINGS[k];
    let dirs = if k == 0 { 1 } else { 12 };
    for a in 0..dirs {
        let t = a as f64 / dirs as f64 * std::f64::consts::TAU;
        let q = eye + (fwd * t.cos() + side * t.sin()) * r;
        for h in HEIGHTS {
            let p = q + up * h;
            let d = (p - eye).length();
            let c = cell(p);
            match c {
                Cell::Flow => n.flow = n.flow.min(d),
                Cell::Calm => n.calm = n.calm.min(d),
                Cell::Lava => n.lava = n.lava.min(d),
                Cell::Plant | Cell::Air => {}
            }
            if r <= 10.0 {
                *looked += 1;
                *plants += (c == Cell::Plant) as u32;
            }
        }
    }
}

/// `near` takes one ring a call (principle 8; whole look 0.7 ms): answer after the last ring, then restart.
#[derive(Default)]
pub struct Scan {
    ring: usize,
    n: Near,
    plants: u32,
    looked: u32,
}

impl Scan {
    /// Whether a look round is under way (rings left).
    pub fn busy(&self) -> bool {
        self.ring != 0
    }

    pub fn step(&mut self, eye: DVec3, up: DVec3, fwd: DVec3, cell: &dyn Fn(DVec3) -> Cell) -> Option<Near> {
        if self.ring == 0 {
            *self = Scan::default();
        }
        ring(self.ring, eye, up, fwd, cell, &mut self.n, &mut self.plants, &mut self.looked);
        self.ring = (self.ring + 1) % RINGS.len();
        (self.ring == 0).then(|| Near { plants: self.plants as f32 / self.looked as f32, ..self.n })
    }
}

/// `fwd` flat on the ground plane at `up`, and the head's side: rings stay level at any pitch (review of 0447).
fn level(fwd: DVec3, up: DVec3) -> (DVec3, DVec3) {
    let f = (fwd - up * fwd.dot(up)).try_normalize().unwrap_or_else(|| up.any_orthonormal_vector());
    (f, f.cross(up).normalize_or_zero())
}

/// A bed heard from its nearest cell `d` metres off: full at the cell, nothing from `reach` (as `fx::fire_loud`).
fn bed(d: f64, reach: f64) -> f32 {
    (1.0 - d / reach).max(0.0).powi(2) as f32
}

/// Held rows `[water.flow, water.calm, lava, underwater]` from `near` and eye-under-water: river heard to 24 m, shore
/// to 16 m, lava to 24 m; underwater its own loop, no shore. Quiet rows at most 0.6 (ADR 0446).
pub fn beds(n: &Near, under: bool) -> [f32; 4] {
    let out = if under { 0.0 } else { 0.6 };
    [out * bed(n.flow, 24.0), out * bed(n.calm, 16.0), 0.6 * bed(n.lava, 24.0), if under { 0.6 } else { 0.0 }]
}

/// Leaves and grass in the wind (held row `rustle`): by plant share near (`Near::plants`; a meadow about a quarter),
/// real wind `blow` m/s (a breath at 1 to full at 12), and air (none in a vacuum, ADR 0431).
pub fn rustle(plants: f32, blow: f32, air: f32) -> f32 {
    0.5 * (plants * 3.0).min(1.0) * ramp(blow, 1.0, 12.0) * air
}

/// Desert-likeness 0..1 (`clutter::climate`: heat 0.5 = 15 C, 0.7 = 23 C; wetness 0.25 = 0.4 mm/day, 0.4 about 1).
pub fn arid(heat: f32, wet: f32) -> f32 {
    ramp(heat, 0.5, 0.7) * (1.0 - ramp(wet, 0.25, 0.4))
}

/// Wind level (`audio::wind_mix`'s strong share) split into `(wind, wind.dry)` by aridity, by equal power.
pub fn wind_dry(wind: f32, arid: f32) -> (f32, f32) {
    let a = arid.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    ((wind * a.cos()).max(0.0), wind * a.sin())
}

/// Cave air (`cave`): under `covered`, 3 m under the top to full at 12 m (`depth`); `room` adds (0 without a card).
pub fn cave(depth: f64, covered: bool, room: f32) -> f32 {
    if !covered {
        return 0.0;
    }
    0.4 * ramp(depth as f32, 3.0, 12.0) * (0.6 + 0.4 * room.clamp(0.0, 1.0))
}

/// Whether `was` to `now` places a fire (ADR 0117 `flame`): then plays `torch.light` with the place sound.
pub fn lit(was: u16, now: u16) -> bool {
    // (not the spreading fire's own block: a forest fire would whoosh a cell at a time, the review)
    was != now && now != engine::fire::id() && !engine::edit::swings(was, now) && !engine::edit::breaks(was, now) && engine::blocks::BLOCKS.get(now).is_some_and(|d| d.flame)
}

/// An animal's new call plays its `<kind>.growl` when it charges (`act`, `herds::Mind`: a wolf that hunts calls once as
/// it starts, ADR 0402) and the bank has it; else its voice.
pub fn call_row<'a>(voice: &'a str, growl: &'a str, act: u8, has: impl Fn(&str) -> bool) -> &'a str {
    if act == engine::herds::Mind::Charge as u8 && has(growl) {
        growl
    } else {
        voice
    }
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
    /// seconds to the next cave drip
    drip_next: f64,
    /// steps taken with a lantern in hand (`rattle`)
    steps: u32,
    /// Last look (`near`), cave depth (`cave`), aridity (`arid`), time taken (seconds), longest take (microseconds).
    pub near: Near,
    pub cave: f32,
    pub arid: f32,
    pub near_at: f64,
    pub near_us: u32,
    /// the look round under way, a ring a frame
    pub scan: Scan,
}

impl Ambience {
    /// Once a second, whether the ground underfoot grows; the share follows over about half a minute.
    pub fn feel(&mut self, growing: bool) {
        let g = if growing { 1.0 } else { 0.0 };
        self.life = if self.known { self.life + (g - self.life) * 0.035 } else { g };
        self.known = true;
    }

    /// Whether a bird calls this frame at `rate`/s (`birds`), 10 to 30 m off, a few m up; `up`, `fwd` the head's.
    pub fn bird(&mut self, rate: f32, dt: f64, ear: DVec3, up: DVec3, fwd: DVec3) -> Option<DVec3> {
        let mut next = self.next;
        let due = self.due(&mut next, rate, dt);
        self.next = next;
        if !due {
            return None;
        }
        let a = self.rnd() * std::f64::consts::TAU;
        let (fwd, side) = level(fwd, up);
        let d = 10.0 + 20.0 * self.rnd();
        Some(ear + (fwd * a.cos() + side * a.sin()) * d + up * (2.0 + 6.0 * self.rnd()))
    }

    /// Whether an event at `rate`/s falls this frame (exponential wait in `next`, max 30 s; none the frame it wakes).
    fn due(&mut self, next: &mut f64, rate: f32, dt: f64) -> bool {
        if !(rate > 0.001) {
            *next = 0.0;
            return false;
        }
        *next = next.min(30.0) - dt;
        if *next > 0.0 {
            return false;
        }
        // at random, `rate` a second on the mean (an exponential wait)
        let first = *next == -dt;
        *next = -(1.0 - self.rnd()).ln() / rate as f64;
        !first
    }

    /// Drip this frame in a cave (`cave` over 0.05, `DRIP_RATE`/s), and where: half a metre under the first solid cell
    /// above a point 2 to 8 m off (`solid`, 1 m steps to 12 m); None if none or in rock.
    pub fn drip(&mut self, cave: f32, dt: f64, ear: DVec3, up: DVec3, fwd: DVec3, solid: &dyn Fn(DVec3) -> bool) -> Option<DVec3> {
        let mut next = self.drip_next;
        let due = self.due(&mut next, if cave > 0.05 { DRIP_RATE as f32 } else { 0.0 }, dt);
        self.drip_next = next;
        if !due {
            return None;
        }
        let a = self.rnd() * std::f64::consts::TAU;
        let (fwd, side) = level(fwd, up);
        let foot = ear + (fwd * a.cos() + side * a.sin()) * (2.0 + 6.0 * self.rnd()) + up * 0.5;
        if solid(foot) {
            return None;
        }
        (1..=12).map(|k| foot + up * k as f64).find(|p| solid(*p)).map(|p| p - up * 0.5)
    }

    /// A step taken (`holding`: with a lantern in a hand): whether it rattles, every other one; never without.
    pub fn rattle(&mut self, holding: bool) -> bool {
        self.steps = if holding { self.steps + 1 } else { 0 };
        holding && self.steps.is_multiple_of(2)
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
    fn a_high_fall_is_heard_from_farther_than_a_low_one() {
        assert!(waterfall(5.0, 15.0, 1.0) > waterfall(5.0, 4.0, 1.0) && waterfall(5.0, 4.0, 1.0) > 0.25);
        assert!(waterfall(90.0, 15.0, 1.0) > 0.0 && waterfall(90.0, 4.0, 1.0) == 0.0 && waterfall(5.0, 15.0, 0.0) == 0.0);
    }

    #[test]
    fn the_monolith_hums_louder_near_and_farther_by_night() {
        assert_eq!(monolith(0.0, 1.0, 1.0), 1.0);
        assert!(monolith(50.0, 1.0, 1.0) > monolith(200.0, 1.0, 1.0));
        assert_eq!(monolith(500.0, 1.0, 1.0), 0.0);
        assert!(monolith(500.0, 0.0, 1.0) > 0.0);
        assert_eq!((monolith(900.0, 0.0, 1.0), monolith(0.0, 1.0, 0.0), monolith(f64::INFINITY, 0.0, 1.0)), (0.0, 0.0, 0.0));
    }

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

    // ADR 0447: each waiting row's trigger starts it and stops it

    /// A flat world round an eye at z 1.6: ground at z < 0, and what `what` puts at a point.
    fn look(what: impl Fn(DVec3) -> Cell) -> Near {
        near(DVec3::new(0.0, 0.0, 1.6), DVec3::Z, DVec3::X, &what)
    }

    #[test]
    fn water_flow_and_calm_by_the_nearest_water() {
        // a river 6 m off at the feet: water.flow, louder nearer; nothing of the calm
        let river = |d: f64| look(move |p| if p.x > d && p.z < 0.5 { Cell::Flow } else { Cell::Air });
        let (n6, n18) = (river(6.0), river(18.0));
        assert!(n6.flow > 5.0 && n6.flow < 9.0, "{n6:?}");
        let [flow, calm, lava, under] = beds(&n6, false);
        assert!(flow > 0.1 && flow <= 0.6 && calm == 0.0 && lava == 0.0 && under == 0.0, "{flow} {calm}");
        assert!(beds(&n18, false)[0] < flow && beds(&n18, false)[0] > 0.0, "fainter further off");
        assert_eq!(beds(&look(|_| Cell::Air), false), [0.0; 4], "dry land: none");
        // a lake shore: water.calm, gone 16 m off
        let lake = |d: f64| look(move |p| if p.x > d && p.z < 0.5 { Cell::Calm } else { Cell::Air });
        assert!(beds(&lake(3.0), false)[1] > 0.1);
        assert_eq!(beds(&lake(20.0), false)[1], 0.0);
    }

    #[test]
    fn the_scan_spread_over_frames_finds_what_the_whole_scan_does() {
        // (principle 8: the whole look round took up to 0.64 ms of one frame; a ring a frame finds the same)
        let world = |p: DVec3| if p.x > 6.0 && p.z < 0.5 { Cell::Flow } else if p.y < -13.0 && p.z < 0.0 { Cell::Lava } else if p.z < 0.0 && p.y > 2.0 { Cell::Plant } else { Cell::Air };
        let (eye, fwd) = (DVec3::new(0.0, 0.0, 1.6), DVec3::new(0.6, 0.8, 0.0));
        let whole = near(eye, DVec3::Z, fwd, &world);
        let mut s = Scan::default();
        for round in 0..2 {
            let got: Vec<Near> = (0..RINGS.len()).filter_map(|_| s.step(eye, DVec3::Z, fwd, &world)).collect();
            assert_eq!(got, vec![whole], "round {round}: one answer after the last ring, the whole scan's");
        }
    }

    #[test]
    fn the_look_up_or_down_does_not_move_what_is_near() {
        // (the review of 0447: the camera's fwd carries its pitch)
        let river = |p: DVec3| if p.x > 6.0 && p.z < 0.5 { Cell::Flow } else if p.z < 0.0 { Cell::Plant } else { Cell::Air };
        let eye = DVec3::new(0.0, 0.0, 1.6);
        let level = near(eye, DVec3::Z, DVec3::X, &river);
        let down = near(eye, DVec3::Z, DVec3::new(0.5, 0.0, -0.866), &river);
        assert_eq!(level, down);
        let roof = |p: DVec3| p.z > 6.0 || p.z < 0.0;
        let mut a = Ambience::default();
        let n = (0..60 * 300).filter_map(|_| a.drip(0.3, 1.0 / 60.0, eye, DVec3::Z, DVec3::new(0.3, 0.0, -0.954), &roof)).inspect(|p| assert!(p.z > 5.0 && p.z <= 6.0, "{p}")).count();
        assert!(n > 30, "looking down still drips: {n}");
    }

    #[test]
    fn lava_near_and_the_eye_under_water() {
        let sea = look(|p| if p.y > 8.0 && p.z < 0.0 { Cell::Lava } else { Cell::Air });
        assert!(sea.lava < 12.0, "{sea:?}");
        assert!(beds(&sea, false)[2] > 0.05);
        // the eye under water: the underwater bed, and no shore or river heard over it
        let wet = look(|p| if p.z < 3.0 { Cell::Calm } else { Cell::Air });
        let [flow, calm, _, under] = beds(&wet, true);
        assert!(under > 0.1 && under <= 0.6 && calm == 0.0 && flow == 0.0);
        assert_eq!(beds(&wet, false)[3], 0.0, "out of the water: none");
    }

    #[test]
    fn rustle_by_the_plants_and_the_real_wind() {
        let wood = look(|p| if p.z < 0.0 || (p.z > 2.0 && p.x.abs() < 6.0) { Cell::Plant } else { Cell::Air });
        assert!(wood.plants > 0.2, "{}", wood.plants);
        assert!(rustle(wood.plants, 8.0, 1.0) > 0.1);
        assert_eq!(rustle(wood.plants, 0.0, 1.0), 0.0, "no wind, no rustle");
        assert_eq!(rustle(wood.plants, 8.0, 0.0), 0.0, "nothing moves in a vacuum");
        assert_eq!(rustle(look(|_| Cell::Air).plants, 8.0, 1.0), 0.0, "bare rock");
        assert!(rustle(wood.plants, 15.0, 1.0) > rustle(wood.plants, 4.0, 1.0));
    }

    #[test]
    fn a_desert_wind_over_the_strong_wind() {
        // a hot dry climate (heat 0.8: 27 C; wet 0.1: 0.06 mm a day) against a cold wet one
        let (desert, north) = (arid(0.8, 0.1), arid(0.2, 0.6));
        assert!(desert > 0.9 && north == 0.0, "{desert} {north}");
        let (wind, dry) = wind_dry(0.6, desert);
        assert!(dry > wind && (wind * wind + dry * dry - 0.36).abs() < 1e-4, "equal power: {wind} {dry}");
        assert_eq!(wind_dry(0.6, north), (0.6, 0.0));
        assert_eq!(wind_dry(0.0, desert), (0.0, 0.0), "no wind: neither");
    }

    #[test]
    fn a_cave_under_a_ceiling_at_depth() {
        assert!(cave(20.0, true, 1.0) > 0.2 && cave(20.0, true, 1.0) <= 0.4);
        assert_eq!(cave(20.0, false, 0.0), 0.0, "a deep pit open to the sky");
        assert_eq!(cave(1.0, true, 1.0), 0.0, "a hut on the ground");
        assert!(cave(20.0, true, 0.0) > 0.0, "a ceiling without the reverb's rays (no card)");
    }

    #[test]
    fn drips_from_the_ceiling_only_in_caves() {
        let (ear, up, fwd) = (DVec3::new(0.0, 0.0, 1.6), DVec3::Z, DVec3::X);
        let roof = |p: DVec3| p.z > 6.0 || p.z < 0.0;
        let mut a = Ambience::default();
        let mut n = 0;
        for _ in 0..60 * 300 {
            if let Some(p) = a.drip(0.3, 1.0 / 60.0, ear, up, fwd, &roof) {
                assert!(p.z > 5.0 && p.z <= 6.0 && (p - ear).length() < 16.0, "under the ceiling: {p}");
                n += 1;
            }
        }
        // 300 s at DRIP_RATE
        assert!((n as f64 - 300.0 * DRIP_RATE).abs() < 300.0 * DRIP_RATE * 0.35, "{n}");
        let mut b = Ambience::default();
        assert!((0..60 * 300).all(|_| b.drip(0.0, 1.0 / 60.0, ear, up, fwd, &roof).is_none()), "out of a cave");
        assert!((0..60 * 300).all(|_| b.drip(0.3, 1.0 / 60.0, ear, up, fwd, &|p| p.z < 0.0).is_none()), "no ceiling");
    }

    #[test]
    fn a_torch_placed_lights_once() {
        let id = |n| engine::blocks::BLOCKS.id(n);
        assert!(lit(engine::blocks::AIR, id("torch")) && lit(engine::blocks::AIR, id("coal torch")));
        assert!(!lit(id("torch"), engine::blocks::AIR), "dug");
        assert!(!lit(id("torch"), id("torch")), "no change");
        assert!(!lit(engine::blocks::AIR, id("dirt")));
        assert!(!lit(id("oak leaves"), engine::fire::id()), "a spreading fire's cells: no whoosh each (the review)");
    }

    #[test]
    fn a_lantern_rattles_every_other_step_in_hand() {
        let mut a = Ambience::default();
        let n = (0..10).filter(|_| a.rattle(true)).count();
        assert_eq!(n, 5);
        assert!((0..10).all(|_| !a.rattle(false)), "none without one");
    }

    #[test]
    fn a_hunting_wolf_growls() {
        let has = |r: &str| r == "wolf.growl" || r == "wolf.howl";
        let charge = engine::herds::Mind::Charge as u8;
        assert_eq!(call_row("wolf.howl", "wolf.growl", charge, has), "wolf.growl");
        assert_eq!(call_row("wolf.howl", "wolf.growl", engine::herds::Mind::Wander as u8, has), "wolf.howl");
        assert_eq!(call_row("boar.grunt", "boar.growl", charge, has), "boar.grunt", "no growl row: its voice");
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
