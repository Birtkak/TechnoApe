//! The first-person hand's swing and bob (ADR 0115, 0172): `data/hand.toml`'s numbers and the maths the client
//! draws the held item, the held block and the bare arm by, here so the Studio can read and measure them too.
//! Presentation only: the server never reads it.
use glam::{DMat4, DVec3};
use serde::{Deserialize, Serialize};

pub const HAND_TOML: &str = include_str!("../../../data/hand.toml");

/// What the hand did: one swing's numbers are the dig's unless the file overrides them (`[place]` and the rest).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Swing {
    /// A dig, a hit on a body, a swing at the air: the file's own numbers.
    #[default]
    Dig,
    Place,
    Strike,
    Take,
    Drop,
    /// A dig with a steam drill: it shakes against the rock.
    Drill,
}

/// One swing's numbers, the dig's with the action's own laid over (what the client turns the hand by).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub seconds: f64,
    pub snap: f64,
    pub reach: f64,
    pub chop: f64,
    pub lift: f64,
    pub roll: f64,
}

/// An action's own numbers: absent, the dig's (the file's `[place]` and the rest).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tweak {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reach: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chop: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lift: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roll: Option<f64>,
}

impl Tweak {
    fn over(&self, m: Motion) -> Motion {
        Motion {
            seconds: self.seconds.unwrap_or(m.seconds),
            snap: self.snap.unwrap_or(m.snap),
            reach: self.reach.unwrap_or(m.reach),
            chop: self.chop.unwrap_or(m.chop),
            lift: self.lift.unwrap_or(m.lift),
            roll: self.roll.unwrap_or(m.roll),
        }
    }
}

/// The swing's numbers (the file's comments say what each is).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hand {
    pub seconds: f64,
    pub snap: f64,
    pub reach: f64,
    pub aim: f64,
    pub chop: f64,
    pub lift: f64,
    pub roll: f64,
    pub arm_hand: [f64; 3],
    pub arm_way: [f64; 3],
    pub block_yaw: f64,
    pub block_pitch: f64,
    pub bob_up: f64,
    pub bob_side: f64,
    pub bob_roll: f64,
    pub sway: f64,
    pub idle: f64,
    pub idle_s: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Tweak>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strike: Option<Tweak>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take: Option<Tweak>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drop: Option<Tweak>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drill: Option<Tweak>,
}

/// Every scalar's range, for the checks and the Studio's sliders: (name, min, max, unit).
pub const RANGES: [(&str, f32, f32, &str); 15] = [
    ("seconds", 0.05, 2.0, "s"),
    ("snap", 1.0, 6.0, "x"),
    ("reach", 0.0, 1.0, "share"),
    ("aim", 0.5, 4.0, "x"),
    ("chop", 0.0, 1.6, "rad"),
    ("lift", -0.5, 0.5, "m"),
    ("roll", -1.6, 1.6, "rad"),
    ("block_yaw", 0.0, 90.0, "deg"),
    ("block_pitch", 0.0, 90.0, "deg"),
    ("bob_up", 0.0, 0.1, "m"),
    ("bob_side", 0.0, 0.1, "m"),
    ("bob_roll", 0.0, 0.5, "rad"),
    ("sway", 0.0, 0.1, "m"),
    ("idle", 0.0, 0.05, "m"),
    ("idle_s", 1.0, 15.0, "s"),
];

/// The numbers in force: the compiled-in file until the client reads `data/hand.toml` again.
pub static HAND: crate::live::Live<Hand> = crate::live::Live::new(|| Hand::parse(HAND_TOML).unwrap_or_else(|e| panic!("{e}")));

impl Hand {
    pub fn get(&self, name: &str) -> f32 {
        (match name {
            "seconds" => self.seconds,
            "snap" => self.snap,
            "reach" => self.reach,
            "aim" => self.aim,
            "chop" => self.chop,
            "lift" => self.lift,
            "roll" => self.roll,
            "block_yaw" => self.block_yaw,
            "block_pitch" => self.block_pitch,
            "bob_up" => self.bob_up,
            "bob_side" => self.bob_side,
            "bob_roll" => self.bob_roll,
            "sway" => self.sway,
            "idle" => self.idle,
            "idle_s" => self.idle_s,
            _ => 0.0,
        }) as f32
    }
    pub fn set(&mut self, name: &str, v: f32) {
        let v = v as f64;
        match name {
            "seconds" => self.seconds = v,
            "snap" => self.snap = v,
            "reach" => self.reach = v,
            "aim" => self.aim = v,
            "chop" => self.chop = v,
            "lift" => self.lift = v,
            "roll" => self.roll = v,
            "block_yaw" => self.block_yaw = v,
            "block_pitch" => self.block_pitch = v,
            "bob_up" => self.bob_up = v,
            "bob_side" => self.bob_side = v,
            "bob_roll" => self.bob_roll = v,
            "sway" => self.sway = v,
            "idle" => self.idle = v,
            "idle_s" => self.idle_s = v,
            _ => {}
        }
    }

    /// Reads the file's text; a value outside its range is refused by name.
    pub fn parse(text: &str) -> Result<Hand, String> {
        let h: Hand = toml::from_str(text).map_err(|e| format!("data/hand.toml: {e}"))?;
        for (n, lo, hi, _) in RANGES {
            let v = h.get(n);
            if !(lo..=hi).contains(&v) {
                return Err(format!("data/hand.toml: {n} = {v} is outside {lo}..{hi}"));
            }
        }
        for (n, v) in [("arm_hand", h.arm_hand), ("arm_way", h.arm_way)] {
            if !v.iter().all(|x| x.is_finite()) || v.iter().all(|x| x.abs() < 1e-6) {
                return Err(format!("data/hand.toml: {n} = {v:?} is three finite numbers, not all 0"));
            }
        }
        // an action's own numbers are held to the same ranges
        for (kind, t) in [("place", &h.place), ("strike", &h.strike), ("take", &h.take), ("drop", &h.drop), ("drill", &h.drill)] {
            let Some(t) = t else { continue };
            for (n, v) in [("seconds", t.seconds), ("snap", t.snap), ("reach", t.reach), ("chop", t.chop), ("lift", t.lift), ("roll", t.roll)] {
                let Some(v) = v else { continue };
                let (_, lo, hi, _) = RANGES.iter().find(|r| r.0 == n).copied().unwrap();
                if !((lo as f64)..=(hi as f64)).contains(&v) {
                    return Err(format!("data/hand.toml: {kind}.{n} = {v} is outside {lo}..{hi}"));
                }
            }
        }
        Ok(h)
    }

    /// The file's text of these numbers (without its comments).
    pub fn write(&self) -> String {
        toml::to_string(self).expect("the hand always serialises")
    }

    /// The dig's swing, what a figure's arm is drawn by (`looks::swing_at`).
    pub fn curve(&self, age: f64) -> f32 {
        self.curve_at(Swing::Dig, age)
    }

    /// How far through its swing the hand is `age` seconds after a dig, place, strike or pick-up: 0 at rest and
    /// at its end, 1 once, early (a quick strike, an eased return).
    pub fn curve_at(&self, kind: Swing, age: f64) -> f32 {
        let m = self.motion(kind);
        let x = age / m.seconds;
        if !(0.0..1.0).contains(&x) {
            return 0.0;
        }
        (std::f64::consts::PI * (1.0 - (1.0 - x).powf(m.snap))).sin() as f32
    }

    /// `kind`'s numbers: the file's own, the action's laid over them.
    pub fn motion(&self, kind: Swing) -> Motion {
        let base = Motion { seconds: self.seconds, snap: self.snap, reach: self.reach, chop: self.chop, lift: self.lift, roll: self.roll };
        let t = match kind {
            Swing::Dig => None,
            Swing::Place => self.place,
            Swing::Strike => self.strike,
            Swing::Take => self.take,
            Swing::Drop => self.drop,
            Swing::Drill => self.drill,
        };
        t.map_or(base, |t| t.over(base))
    }

    /// The bare arm's hand end in the eye's frame (`fwd`, `right`, `up` the eye's axes).
    pub fn hand_at(&self, fwd: DVec3, right: DVec3, up: DVec3) -> DVec3 {
        let v = self.arm_hand;
        fwd * v[0] + right * v[1] + up * v[2]
    }

    /// The way from the hand's end to the shoulder in the eye's frame, a unit vector.
    pub fn way(&self, fwd: DVec3, right: DVec3, up: DVec3) -> DVec3 {
        let v = self.arm_way;
        (fwd * v[0] + right * v[1] + up * v[2]).normalize()
    }

    /// The swing `sw` (0 at rest, 1 at its peak) in the eye's frame: the hand thrust toward the aim (a point
    /// ahead on the look), lifted, chopped down about itself and rolled about the look.
    pub fn turn(&self, sw: f64, kind: Swing, fwd: DVec3, right: DVec3, up: DVec3) -> DMat4 {
        let m = self.motion(kind);
        let hand_at = self.hand_at(fwd, right, up);
        let aim = fwd * self.arm_hand[0] * self.aim;
        let p = hand_at + (aim - hand_at) * m.reach * sw + up * m.lift * sw;
        DMat4::from_translation(p) * DMat4::from_axis_angle(right, -m.chop * sw) * DMat4::from_axis_angle(fwd, m.roll * sw) * DMat4::from_translation(-hand_at)
    }

    /// The hand's own bob at a step's `phase` (radians, the body's) and pace `amp` (0 standing, 1 at a walk, past
    /// it running) and `t` seconds for the resting breath: (side, up) metres in the eye's frame, and its roll in
    /// radians. (The camera already bobs with the body; this is the hand's share, its own rhythm.)
    pub fn bob(&self, phase: f64, amp: f64, t: f64) -> ([f64; 2], f64) {
        let amp = amp.max(0.0);
        let side = self.bob_side * amp * phase.sin();
        // (in step with the body's own rise and fall: `BOB * (sin^2 - 0.5)` is `-cos(2 phi) / 2`, so the hand's
        // rise is the same shape, not a quarter step off it)
        let up = -self.bob_up * amp * (2.0 * phase).cos();
        let still = (1.0 - amp).clamp(0.0, 1.0);
        let breath = self.idle * still * (std::f64::consts::TAU * t / self.idle_s).sin();
        (boff(side, up + breath), self.bob_roll * amp * phase.sin())
    }
}

/// (side, up) as the array the callers pass on.
fn boff(side: f64, up: f64) -> [f64; 2] {
    [side, up]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shipped() -> Hand {
        Hand::parse(HAND_TOML).unwrap()
    }

    /// The constants the client had before the file (ADR 0115), and the numbers added for the hold's bob (2026-12-06).
    #[test]
    fn the_shipped_file_is_the_old_constants() {
        let h = shipped();
        let dig = h.motion(Swing::Dig);
        assert_eq!((dig.seconds, dig.snap, dig.reach, dig.chop), (0.25, 2.0, 0.45, 0.35));
        assert_eq!((h.aim, h.arm_hand), (1.4, [0.55, 0.30, -0.30]));
        assert_eq!(h.arm_way, [-0.75, 0.5, -0.45]);
        assert_eq!((dig.lift, dig.roll), (0.0, 0.0), "the dig is the plain chop it was");
        assert_eq!((h.block_yaw, h.block_pitch), (35.0, 25.0));
        assert_eq!((h.bob_up, h.bob_side, h.bob_roll), (0.012, 0.008, 0.02));
        assert_eq!((h.sway, h.idle, h.idle_s), (0.008, 0.004, 4.2));
        assert_eq!(HAND.now(), &h);
    }

    /// An action's own numbers override only what it names; the rest stay the dig's.
    #[test]
    fn an_action_lays_its_numbers_over_the_digs() {
        let h = shipped();
        let (dig, place, strike) = (h.motion(Swing::Dig), h.motion(Swing::Place), h.motion(Swing::Strike));
        assert_eq!((place.seconds, place.snap, place.reach, place.chop, place.lift, place.roll), (0.2, 1.7, 0.32, 0.12, 0.035, -0.18));
        assert_eq!((strike.seconds, strike.chop, strike.roll), (0.18, 0.5, 0.3));
        assert!(place.seconds < dig.seconds && place.reach < dig.reach, "a place is gentler");
        // an override names one number: the rest are the base's
        let mut t = h.clone();
        t.place = Some(Tweak { reach: Some(0.1), ..Default::default() });
        let m = t.motion(Swing::Place);
        assert_eq!((m.reach, m.seconds, m.chop), (0.1, dig.seconds, dig.chop));
        t.take = None;
        assert_eq!(t.motion(Swing::Take), dig, "no table, the dig's numbers");
    }

    #[test]
    fn a_value_out_of_range_is_refused_by_name() {
        let e = Hand::parse(&HAND_TOML.replace("snap = 2.0", "snap = 9")).unwrap_err();
        assert_eq!(e, "data/hand.toml: snap = 9 is outside 1..6");
        let e = Hand::parse(&HAND_TOML.replace("seconds = 0.25", "seconds = 0.01")).unwrap_err();
        assert!(e.contains("seconds = 0.01"), "{e}");
        assert!(Hand::parse(&format!("{HAND_TOML}\nwobble = 1\n")).unwrap_err().contains("wobble"));
        // an action's own number is refused by its table's name too
        let e = Hand::parse(&HAND_TOML.replace("reach = 0.32", "reach = 2.0")).unwrap_err();
        assert_eq!(e, "data/hand.toml: place.reach = 2 is outside 0..1");
        // and the new numbers have ranges
        assert!(Hand::parse(&HAND_TOML.replace("bob_up = 0.012", "bob_up = 0.4")).unwrap_err().contains("bob_up = 0.4"));
        assert!(Hand::parse(&HAND_TOML.replace("block_pitch = 25.0", "block_pitch = 120")).unwrap_err().contains("block_pitch"));
    }

    #[test]
    fn write_round_trips() {
        let mut h = shipped();
        assert_eq!(Hand::parse(&h.write()).unwrap(), h);
        h.set("chop", 0.5);
        h.set("bob_up", 0.02);
        h.set("block_yaw", 40.0);
        assert_eq!((h.get("chop"), h.get("bob_up"), h.get("block_yaw")), (0.5, 0.02, 40.0));
        assert_eq!(Hand::parse(&h.write()).unwrap(), h);
        assert!(h.write().contains("chop = 0.5\n") && h.write().contains("[place]\n"), "{}", h.write());
    }

    #[test]
    fn snap_two_is_the_old_curve() {
        let h = shipped();
        let old = |age: f64| {
            let x = age / 0.25;
            if !(0.0..1.0).contains(&x) {
                return 0.0;
            }
            (std::f64::consts::PI * (1.0 - (1.0 - x) * (1.0 - x))).sin() as f32
        };
        for age in [-1.0, 0.0, 0.01, 0.05, 0.073, 0.1, 0.125, 0.2, 0.249, 0.25, 9.0] {
            assert!((h.curve(age) - old(age)).abs() < 1e-6, "at {age}: {} against {}", h.curve(age), old(age));
        }
        assert!(h.curve(0.1) > 0.5, "a swing, not nothing");
        assert_eq!(h.curve(0.1), h.curve_at(Swing::Dig, 0.1));
        // a place's own seconds: its swing is over by the dig's peak
        assert!(h.curve_at(Swing::Place, 0.21) == 0.0 && h.curve(0.21) > 0.0);
    }

    #[test]
    fn a_larger_snap_peaks_earlier() {
        let peak = |h: &Hand, kind: Swing| {
            let m = h.motion(kind);
            (0..1000).map(|k| m.seconds * k as f64 / 1000.0).max_by(|a, b| h.curve_at(kind, *a).total_cmp(&h.curve_at(kind, *b))).unwrap()
        };
        let mut h = shipped();
        let at2 = peak(&h, Swing::Dig);
        h.snap = 4.0;
        assert!(peak(&h, Swing::Dig) < at2 - 0.01, "{} then {at2}", peak(&h, Swing::Dig));
        assert!(peak(&h, Swing::Place) < h.motion(Swing::Place).seconds * 0.5, "a place peaks early too");
    }

    /// The old matrix, as models.rs built it before the file.
    #[test]
    fn turn_is_the_old_matrix() {
        let h = shipped();
        let (fwd, up) = (DVec3::new(0.3, -0.2, 0.9).normalize(), DVec3::Y);
        let right = fwd.cross(up).normalize();
        let up = right.cross(fwd);
        let hand_at = fwd * 0.55 + right * 0.30 + up * -0.30;
        assert!((h.hand_at(fwd, right, up) - hand_at).length() < 1e-12);
        assert!((h.way(fwd, right, up) - (fwd * -0.75 + right * 0.5 + up * -0.45).normalize()).length() < 1e-12);
        for sw in [0.0, 0.4, 1.0] {
            let aim = fwd * 0.55 * 1.4;
            let old = DMat4::from_translation(hand_at + (aim - hand_at) * 0.45 * sw) * DMat4::from_axis_angle(right, -0.35 * sw) * DMat4::from_translation(-hand_at);
            assert!(h.turn(sw, Swing::Dig, fwd, right, up).abs_diff_eq(old, 1e-12), "at {sw}");
        }
        // a place lifts the hand where a dig does not, and rolls its wrist the other way
        let moved = |m: DMat4| m.transform_point3(hand_at) - hand_at;
        let mut plain = h.clone();
        plain.reach = 0.0;
        plain.chop = 0.0;
        plain.roll = 0.0;
        plain.place = Some(Tweak { lift: Some(0.1), ..Default::default() });
        plain.strike = Some(Tweak { reach: Some(0.0), chop: Some(0.0), roll: Some(0.0), lift: Some(0.0), ..Default::default() });
        assert_eq!(moved(plain.turn(1.0, Swing::Strike, fwd, right, up)), DVec3::ZERO, "no reach, no chop, no move");
        let lift = moved(plain.turn(1.0, Swing::Place, fwd, right, up));
        assert!((lift - up * 0.1).length() < 1e-9, "a place lifts along up: {lift:?}");
        plain.place = h.place;
        assert!(!h.turn(0.7, Swing::Place, fwd, right, up).abs_diff_eq(h.turn(0.7, Swing::Strike, fwd, right, up), 1e-6), "a wrist roll moves it");
    }

    /// The arm's vectors are directions: none 0 (`way` would be no number) and each finite.
    #[test]
    fn an_arm_without_a_direction_is_refused() {
        for (from, to) in [("arm_way = [-0.75, 0.5, -0.45]", "arm_way = [0.0, 0.0, 0.0]"), ("arm_hand = [0.55, 0.30, -0.30]", "arm_hand = [nan, 0.0, 0.0]")] {
            let text = HAND_TOML.replace(from, to);
            assert_ne!(text, HAND_TOML);
            assert!(Hand::parse(&text).unwrap_err().contains("arm_"), "{to}");
        }
    }

    /// The bob: no step, only the resting breath; a walk bobs and sways at its own phase; a stop settles.
    #[test]
    fn the_hand_bobs_with_the_steps_and_breathes_at_rest() {
        let h = shipped();
        let (rest, roll) = h.bob(0.0, 0.0, 0.0);
        assert_eq!((rest, roll), ([0.0, 0.0], 0.0), "no breath at t = 0");
        let (breathe, _) = h.bob(0.0, 0.0, h.idle_s * 0.25);
        assert!((breathe[1] - h.idle).abs() < 1e-12, "the breath's top: {breathe:?}");
        // (a step's low where the body's is: phi = 0, the hand low; phi = PI/2, high)
        let (a, ra) = h.bob(std::f64::consts::FRAC_PI_2, 1.0, 0.0);
        assert!((a[0] - h.bob_side).abs() < 1e-9 && (a[1] - h.bob_up).abs() < 1e-9 && ra > 0.0, "a step sways and rises: {a:?}");
        let (low, _) = h.bob(0.0, 1.0, 0.0);
        assert!((low[1] + h.bob_up).abs() < 1e-9, "low with the body at phi = 0: {low:?}");
        let (b, rb) = h.bob(std::f64::consts::PI * 1.5, 1.0, 0.0);
        assert!((a[0] + b[0]).abs() < 1e-9 && ra > rb, "the other side: {b:?}");
        let (slow, _) = h.bob(1.0, 0.25, 0.0);
        assert!(slow[0].abs() < a[0].abs(), "a slow walk bobs less");
        assert_eq!(h.bob(1.0, 0.0, 0.0).0[0], 0.0, "standing still does not sway");
        // the settings move the bob: a file with no bob does not bob at all
        let mut none = h.clone();
        none.bob_up = 0.0;
        none.bob_side = 0.0;
        none.idle = 0.0;
        assert_eq!(none.bob(1.0, 1.0, 2.0), ([0.0, 0.0], none.bob_roll * 1.0_f64.sin()));
    }
}
