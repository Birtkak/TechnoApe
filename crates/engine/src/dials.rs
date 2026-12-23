//! Dials you place (ADR 0615; the developer, 2026-12-23): height, speed, fuel and air on a wall, a ball that shows how far you lean and a table with a
//! globe of where you go. They work alike on a wall and aboard what flies: the server reads the numbers (`Reading`, `server::dials`) and tells
//! everyone, so everyone aboard sees the same needles. Which block shows what is its row's `dial` (data/blocks.toml).
use crate::same::Same;
use crate::blocks::BLOCKS;
use crate::world::{Block, FxMap};
use serde::{Deserialize, Serialize};

/// What a dial shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Height,
    Speed,
    Fuel,
    Air,
    /// A ball that stays level.
    Level,
    /// A globe of the world it is bound for, or of the one it stands on.
    Globe,
}

/// The numbers of one thing that flies, whatever carries it: what its dials read. A number it does not have is None, and its needle rests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// Over the sea, m, and how fast it goes, m/s.
    pub high: f32,
    pub speed: f32,
    /// The share of its fuel left, and of the air for those aboard, 0 to 1.
    pub fuel: Option<f32>,
    pub air: Option<f32>,
    /// The world it is bound for, by its row, or the one it is at.
    pub to: Option<u16>,
}

/// What the server last told of the dials: of each thing that flies by its rigid body, and of each dial on a wall its number.
#[derive(Clone, Debug, Default)]
pub struct Told {
    pub ships: FxMap<u32, Reading>,
    /// (and which of its rules it keeps, 0 for none)
    pub walls: FxMap<Block, (f32, u8)>,
}

/// The height at the end of the dial, m: where the air ends (`world::AIR_TOP_M`).
pub const HIGH: f32 = crate::world::AIR_TOP_M as f32;
/// The speed at its end, m/s; each of its four parts is ten times as fast as the one before.
pub const FAST: f32 = 10_000.0;
/// Under this share of fuel or air a dial's needle is in the red.
pub const LOW: f32 = 0.2;

/// What a dial does as its needle passes a mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// It rings, and says why to all who hear it.
    Alarm,
    /// It opens or shuts the doors and hatches that touch it, a corner too.
    Open,
    Shut,
}

/// The one simple rule a dial keeps: what it does once its number is over `at`, or under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub over: bool,
    pub at: f32,
    pub act: Act,
}

/// How long an alarm rings, s, and how far off it is heard, m.
pub const RINGS: u8 = 6;
pub const HEARD: f64 = 48.0;

/// The rules a dial can keep: the place button goes through them, and after the last it keeps none.
pub fn rules(k: Kind) -> &'static [Rule] {
    const fn r(over: bool, at: f32, act: Act) -> Rule {
        Rule { over, at, act }
    }
    const FUEL: &[Rule] = &[r(false, LOW, Act::Alarm), r(false, 0.5, Act::Alarm), r(true, 0.99, Act::Alarm)];
    const AIR: &[Rule] = &[r(false, LOW, Act::Alarm), r(false, LOW, Act::Shut)];
    const HEIGHT: &[Rule] = &[r(false, 100.0, Act::Alarm), r(true, 1400.0, Act::Shut), r(false, 1400.0, Act::Open)];
    const SPEED: &[Rule] = &[r(true, 20.0, Act::Alarm), r(true, 100.0, Act::Alarm)];
    match k {
        Kind::Fuel => FUEL,
        Kind::Air => AIR,
        Kind::Height => HEIGHT,
        Kind::Speed => SPEED,
        Kind::Level | Kind::Globe => &[],
    }
}

/// Rule `n` of a dial `k`, counted from 1; None: 0, or no such rule.
pub fn rule(k: Kind, n: u8) -> Option<&'static Rule> {
    rules(k).get((n as usize).checked_sub(1)?)
}

impl Rule {
    /// Whether it holds at `v`: once it does (`was`) it goes on until the number is well past the mark again, so a needle on it does not ring twice.
    pub fn holds(&self, v: f32, was: bool) -> bool {
        match (self.over, was) {
            (true, false) => v > self.at,
            (true, true) => v > self.at * 0.9,
            (false, false) => v < self.at,
            (false, true) => v < self.at * 1.1,
        }
    }

    /// Its mark in words: "under 20%".
    pub fn mark(&self, k: Kind) -> String {
        let at = match k {
            Kind::Height => format!("{:.0} m", self.at),
            Kind::Speed => format!("{:.0} m/s", self.at),
            _ => format!("{:.0}%", self.at * 100.0),
        };
        format!("{} {at}", if self.over { "over" } else { "under" })
    }

    /// The rule in words: "Alarm under 20%".
    pub fn words(&self, k: Kind) -> String {
        let act = match self.act {
            Act::Alarm => "Alarm",
            Act::Open => "Opens the doors beside it",
            Act::Shut => "Shuts the doors beside it",
        };
        format!("{act} {}", self.mark(k))
    }
}

/// The name of what it shows, for an alarm's words.
pub fn name(k: Kind) -> &'static str {
    match k {
        Kind::Height => "Height",
        Kind::Speed => "Speed",
        Kind::Fuel => "Fuel",
        Kind::Air => "Air",
        Kind::Level => "Lean",
        Kind::Globe => "Bound for",
    }
}

/// What block `m` shows as a dial; None: it is none.
pub fn of(m: u16) -> Option<Kind> {
    BLOCKS.get(m)?.dial
}

impl Reading {
    /// The number the dial `k` shows.
    pub fn number(&self, k: Kind) -> Option<f32> {
        match k {
            Kind::Height => Some(self.high),
            Kind::Speed => Some(self.speed),
            Kind::Fuel => self.fuel,
            Kind::Air => self.air,
            Kind::Globe => self.to.map(|t| t as f32),
            Kind::Level => None,
        }
    }

    /// Whether one off the wire is one a server makes.
    pub fn fits(&self) -> bool {
        [Some(self.high), Some(self.speed), self.fuel, self.air].into_iter().flatten().all(f32::is_finite)
    }
}

/// How far round its dial the needle of `k` stands at `v`, 0 to 1: a height with more room for the last metres down, a speed by tens.
pub fn share(k: Kind, v: f32) -> f32 {
    let s = match k {
        Kind::Height => (v.max(0.0) / HIGH).sqrt(),
        Kind::Speed => (1.0 + v.max(0.0)).log10_same() / FAST.log10_same(),
        Kind::Fuel | Kind::Air => v,
        Kind::Level | Kind::Globe => 0.0,
    };
    s.clamp(0.0, 1.0)
}

/// What a dial on a wall reads at `v`, in words.
pub fn words(k: Kind, v: f32) -> String {
    match k {
        Kind::Height => format!("{v:.0} m over the sea"),
        Kind::Speed => format!("Wind {v:.0} m/s"),
        Kind::Fuel => format!("{:.0}% full", v * 100.0),
        Kind::Air if v <= 0.0 => "No air to breathe".into(),
        Kind::Air => format!("Air {:.0}%", v * 100.0),
        Kind::Level | Kind::Globe => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_needle_goes_from_its_start_to_its_end_and_no_further() {
        for (k, end) in [(Kind::Height, HIGH), (Kind::Speed, FAST), (Kind::Fuel, 1.0), (Kind::Air, 1.0)] {
            assert_eq!((share(k, 0.0), share(k, -5.0)), (0.0, 0.0), "{k:?}");
            assert!(share(k, end) > 0.99 && share(k, end * 50.0) == 1.0, "{k:?}");
            let all: Vec<f32> = (0..=20).map(|i| share(k, end * i as f32 / 20.0)).collect();
            assert!(all.windows(2).all(|w| w[0] < w[1]), "{k:?} {all:?}");
        }
        assert!(share(Kind::Height, 100.0) > 0.2, "the last 100 m down are told apart");
        assert!(share(Kind::Speed, 9.0) > 0.2 && share(Kind::Speed, 9.0) < 0.3, "a walk and a fall are told apart");
    }

    #[test]
    fn a_rule_holds_past_its_mark_and_does_not_flicker_on_it() {
        let low = rule(Kind::Air, 1).unwrap();
        assert!(!low.holds(0.2, false) && low.holds(0.19, false) && low.holds(0.21, true) && !low.holds(0.23, true));
        let high = rule(Kind::Height, 2).unwrap();
        assert!(!high.holds(1400.0, false) && high.holds(1401.0, false) && high.holds(1300.0, true) && !high.holds(1200.0, true));
        assert_eq!((low.words(Kind::Air), high.words(Kind::Height)), ("Alarm under 20%".into(), "Shuts the doors beside it over 1400 m".into()));
        assert!(rule(Kind::Air, 0).is_none() && rule(Kind::Air, 3).is_none() && rule(Kind::Level, 1).is_none());
        // (every rule comes to an end again, and none holds a resting needle's 0 for good but where low is the point)
        for k in [Kind::Height, Kind::Speed, Kind::Fuel, Kind::Air] {
            assert!(!rules(k).is_empty() && rules(k).iter().all(|r| r.holds(if r.over { f32::MAX } else { 0.0 }, false) && !r.holds(if r.over { 0.0 } else { 1.0e4 }, true)), "{k:?}");
        }
    }

    /// Every kind has its block, all four turns of it, and what a dial shows is its twins' too.
    #[test]
    fn each_kind_of_dial_is_a_block_and_so_are_its_turns() {
        for (name, k) in [("height dial", Kind::Height), ("speed dial", Kind::Speed), ("gauge", Kind::Fuel), ("air dial", Kind::Air), ("horizon ball", Kind::Level), ("nav table", Kind::Globe)] {
            let id = BLOCKS.id(name);
            assert_eq!(of(id), Some(k), "{name}");
            let twins = BLOCKS.placeable().filter(|d| d.id != id && crate::edit::turned_of(d.id) == id).inspect(|d| assert_eq!(d.dial, Some(k), "{}", d.name)).count();
            assert_eq!(twins, if matches!(k, Kind::Level | Kind::Globe) { 0 } else { 3 }, "{name}");
        }
        assert_eq!(of(BLOCKS.id("stone")), None);
    }
}
