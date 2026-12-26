//! The engine boost of a ship between two worlds (`data/voyage.toml` `[boost]`; the server's part is crates/server/src/voyage.rs): its pilot holds a
//! key and the engines get hot, the hotter the faster the ship goes; over a red edge that wanders they do not bear it for long.
use crate::same::Same;
use crate::voyage::VOYAGE;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Boosts {
    pub most: f64,
    pub heat_s: f64,
    pub cool_s: f64,
    pub red: [f64; 2],
    pub bear_s: f64,
    pub rest_s: f64,
    pub gain_s: f64,
    pub ebb_s: f64,
    pub quiet_s: f64,
    pub spend: f64,
}

impl Boosts {
    /// What is wrong with these numbers, if anything is.
    pub fn wrong(&self) -> Option<&'static str> {
        let all = [self.most, self.heat_s, self.cool_s, self.red[0], self.red[1], self.bear_s, self.rest_s, self.gain_s, self.ebb_s, self.spend];
        if all.iter().any(|x| !x.is_finite() || *x <= 0.0) || !(1.0..=20.0).contains(&self.most) {
            return Some("every number of [boost] is above 0, most in 1..=20");
        }
        if self.red[0] >= self.red[1] || self.red[1] >= 1.0 {
            return Some("the red edge of [boost] goes from less to more, under 1");
        }
        // (the coolest engines there are, `eased`, must still get over the edge, or there is nothing to balance)
        if self.cool_s / (self.heat_s * eased(f64::INFINITY)) <= 1.0 {
            return Some("[boost] heats less than it cools");
        }
        // (the ship is braked to its own speed over the last quarter of the time before that)
        (!(self.quiet_s.is_finite() && self.quiet_s >= 30.0)).then_some("quiet_s of [boost] is 30 or more")
    }
}

/// How much slower engines with `spare` times the thrust the ship needs get hot: up to 1.45 at four times.
fn eased(spare: f64) -> f64 {
    1.0 + (spare.clamp(1.0, 4.0) - 1.0) * 0.15
}

/// The seconds the valve takes from shut to open.
const VALVE_S: f64 = 0.4;
/// Colder and slower than this it is over.
const OVER: f64 = 0.01;

/// The boost of one ship.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boost {
    /// How far the engines' valves are open, how hot they are, and how much of the time they bear the red is gone, all 0 to 1.
    pub flow: f64,
    pub heat: f64,
    pub strain: f64,
    /// How many times its own speed the ship goes.
    pub pace: f64,
    /// The seconds until they start again, after they were too hot.
    pub rest: f64,
    /// Its own clock, s, by which the red edge wanders.
    pub age: f64,
}

impl Default for Boost {
    fn default() -> Boost {
        Boost { flow: 0.0, heat: 0.0, strain: 0.0, pace: 1.0, rest: 0.0, age: 0.0 }
    }
}

impl Shown {
    /// Whether the engines are hot, or the ship still fast from it: else it is only offered.
    pub fn on(&self) -> bool {
        self.heat >= OVER as f32 || self.pace >= 1.0 + OVER as f32
    }
}

impl Boost {
    /// Where the red begins now: wandering as the ship turns through the sunlight, never by a rhythm one can hold to with the eyes shut.
    pub fn red(&self) -> f64 {
        let (r, t) = (&VOYAGE.boost.red, self.age);
        let k = 0.5 + 0.3 * (t * 0.17).sin_same() + 0.2 * (t * 0.45 + 1.0).sin_same();
        r[0] + (r[1] - r[0]) * k
    }

    /// Whether nothing of it is left.
    pub fn over(&self) -> bool {
        self.flow <= 0.0 && self.heat < OVER && self.pace < 1.0 + OVER && self.rest <= 0.0
    }

    /// `dt` seconds on, the key `held` or not, on engines with `spare` times the thrust the ship needs. True when they were too hot for too long: they stop
    /// for `rest_s`, and what else breaks is the server's.
    pub fn step(&mut self, dt: f64, held: bool, spare: f64) -> bool {
        let b = &VOYAGE.boost;
        self.age += dt;
        self.rest = (self.rest - dt).max(0.0);
        let want = if held && self.rest <= 0.0 { 1.0 } else { 0.0 };
        self.flow += (want - self.flow).clamp(-dt / VALVE_S, dt / VALVE_S);
        self.heat = (self.heat + (self.flow / (b.heat_s * eased(spare)) - self.heat / b.cool_s) * dt).clamp(0.0, 1.0);
        // (only engines that burn wear out: who lets go in the red is safe, and one who taps there is not)
        let worn = match self.heat > self.red() && self.rest <= 0.0 {
            true if self.flow > 0.0 => dt,
            true => 0.0,
            false => -2.0 * dt,
        };
        self.strain = (self.strain + worn / b.bear_s).clamp(0.0, 1.0);
        let to = if self.rest > 0.0 { 1.0 } else { 1.0 + (b.most - 1.0) * self.heat * self.heat };
        // (stopped engines give it back at once, or it would pay to run into the red)
        let over = if self.rest > 0.0 { 1.0 } else if to > self.pace { b.gain_s } else { b.ebb_s };
        self.pace += (to - self.pace) * (dt / over).min(1.0);
        let broke = self.strain >= 1.0;
        if broke {
            (self.flow, self.strain, self.rest) = (0.0, 0.0, b.rest_s);
        }
        if self.over() {
            *self = Boost { age: self.age, ..Default::default() };
        }
        broke
    }

    /// Its pace no faster than leaves the ship at its own speed well before the end of a crossing with `left` of its seconds to go.
    pub fn brake(&mut self, left: f64) {
        let quiet = VOYAGE.boost.quiet_s;
        let most = 1.0 + (VOYAGE.boost.most - 1.0) * ((left - quiet) / (quiet / 3.0)).clamp(0.0, 1.0);
        self.pace = self.pace.min(most);
    }

    /// Whether a crossing with `left` of its seconds to go is still boosted: not while it is braked.
    pub fn may(left: f64) -> bool {
        left > VOYAGE.boost.quiet_s * 4.0 / 3.0
    }

    /// The seconds `left` of a crossing take at this pace: its end at the ship's own speed.
    pub fn takes(&self, left: f64) -> f64 {
        let slow = left.min(VOYAGE.boost.quiet_s);
        slow + (left - slow) / self.pace.max(1.0)
    }
}

/// Why the key does nothing now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shut {
    /// They were too hot, and stand still for a while.
    Rests,
    /// Their coolant leaks.
    Leaks,
    /// What is left in the tanks is for the rest of the way and the landing.
    Dry,
    /// The end is near.
    Near,
}

/// What its pilot is shown of it (`ship::Helm`): the heat and where the red begins, 0 to 1, and how many times its own speed the ship goes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    pub heat: f32,
    pub red: f32,
    pub pace: f32,
    pub shut: Option<Shut>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f64 = 1.0 / 20.0;

    /// Flies a crossing of `all` seconds, the key held where `hold` says so of what the pilot sees; the real seconds it took, the seconds its valves were
    /// open, and how often the engines stopped.
    fn flown(all: f64, spare: f64, hold: impl Fn(&Boost) -> bool) -> (f64, f64, u32) {
        let (mut b, mut left, mut out) = (Boost::default(), all, (0.0, 0.0, 0));
        while left > 0.0 {
            out.2 += b.step(DT, Boost::may(left) && hold(&b), spare) as u32;
            b.brake(left);
            left -= DT * b.pace;
            (out.0, out.1) = (out.0 + DT, out.1 + b.flow * DT);
        }
        assert!(b.pace < 1.001, "at its own speed at the end: {}", b.pace);
        out
    }

    /// Who keeps it hot and out of the red is there in well under half the time; who is careful wins some; who just holds the key runs into it again and
    /// again and gains little; who does nothing flies as ever.
    #[test]
    fn hot_and_out_of_the_red_is_much_sooner() {
        for (all, spare) in [(225.0, 1.3), (1125.0, 1.3), (1125.0, 4.0), (2400.0, 2.0)] {
            let idle = flown(all, spare, |_| false);
            let good = flown(all, spare, |b| b.heat < b.red() - 0.05);
            let mild = flown(all, spare, |b| b.heat < 0.45);
            let held = flown(all, spare, |_| true);
            println!("{all} s, thrust {spare}: idle {:.0}, good {:.0} s ({:.0} s of burn), mild {:.0}, held {:.0} with {} stops", idle.0, good.0, good.1, mild.0, held.0, held.2);
            assert!((idle.0 - all).abs() < 0.1 && idle.1 == 0.0, "{idle:?}");
            assert!(good.2 == 0 && good.0 < all * if all < 300.0 { 0.7 } else { 0.45 }, "{good:?}");
            assert!(mild.2 == 0 && mild.0 < all * 0.9 && mild.0 > good.0, "{mild:?}");
            assert!(held.2 >= 2 && held.0 > good.0 * 1.2, "{held:?}");
        }
    }

    /// One who looks at the edge half a second late still flies it without a stop.
    #[test]
    fn a_slow_hand_does_not_break_it() {
        let seen = std::cell::RefCell::new(std::collections::VecDeque::from(vec![(0.0, 1.0); 10]));
        let got = flown(1125.0, 1.3, |b| {
            let mut s = seen.borrow_mut();
            s.push_back((b.heat, b.red()));
            s.pop_front().is_some_and(|(heat, red)| heat < red - 0.05)
        });
        assert!(got.2 == 0 && got.0 < 600.0, "{got:?}");
    }

    #[test]
    fn it_cools_down_to_nothing_and_the_time_left_is_told_right() {
        let mut b = Boost::default();
        (0..100).for_each(|_| { b.step(DT, true, 1.3); });
        assert!(b.pace > 1.2 && !b.over());
        let left = 500.0;
        assert!(b.takes(left) < left && b.takes(VOYAGE.boost.quiet_s) == VOYAGE.boost.quiet_s);
        (0..3000).for_each(|_| { b.step(DT, false, 1.3); });
        assert!(b.over() && b.pace == 1.0, "{b:?}");
        assert_eq!(b.takes(left), left);
    }

    /// Who lets go in the red is safe; who taps on in it is not.
    #[test]
    fn letting_go_saves_them() {
        let red = |tap: bool| {
            let mut b = Boost::default();
            while b.strain < 0.8 {
                assert!(!b.step(DT, true, 1.3));
            }
            (0..400).any(|k| b.step(DT, tap && k % 20 < 14, 1.3))
        };
        assert!(!red(false) && red(true));
    }

    /// The edge stays where the numbers have it, and moves.
    #[test]
    fn the_red_edge_wanders() {
        let v: Vec<f64> = (0..2000).map(|k| Boost { age: k as f64 * 0.1, ..Default::default() }.red()).collect();
        let (lo, hi) = v.iter().fold((1.0f64, 0.0f64), |a, x| (a.0.min(*x), a.1.max(*x)));
        let r = VOYAGE.boost.red;
        assert!(lo >= r[0] - 1e-9 && hi <= r[1] + 1e-9 && hi - lo > 0.8 * (r[1] - r[0]), "{lo} {hi}");
    }
}
