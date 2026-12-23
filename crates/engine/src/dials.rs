//! Dials you place ([draft]; the developer, 2026-12-23): height, speed, fuel and air on a wall, a ball that shows how far you lean and a table with a
//! globe of where you go. They work alike on a wall and aboard what flies: the server reads the numbers (`Reading`, `server::dials`) and tells
//! everyone, so everyone aboard sees the same needles. Which block shows what is its row's `dial` (data/blocks.toml).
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
    pub walls: FxMap<Block, f32>,
}

/// The height at the end of the dial, m: where the air ends (`world::AIR_TOP_M`).
pub const HIGH: f32 = crate::world::AIR_TOP_M as f32;
/// The speed at its end, m/s; each of its four parts is ten times as fast as the one before.
pub const FAST: f32 = 10_000.0;
/// Under this share of fuel or air a dial's needle is in the red.
pub const LOW: f32 = 0.2;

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
        Kind::Speed => (1.0 + v.max(0.0)).log10() / FAST.log10(),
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
