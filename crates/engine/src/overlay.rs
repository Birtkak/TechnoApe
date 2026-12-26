//! What a player chooses to see drawn over the world ([draft], docs/design/overlays.md): power, turning shafts, pipes, belts, how machines do, gases,
//! heat. The server says how each cable, shaft, pipe and belt near a player who asked does (`Mark`); the gases, the warm air and the machines'
//! lights every client is told anyway. A colour means one thing on every overlay (`Tone`).
use crate::world::Block;
use serde::{Deserialize, Serialize};

/// The overlays, in the order they are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Layer {
    Power,
    Shafts,
    Pipes,
    Belts,
    Machines,
    Gases,
    Heat,
}

pub const LAYERS: [Layer; 7] = [Layer::Power, Layer::Shafts, Layer::Pipes, Layer::Belts, Layer::Machines, Layer::Gases, Layer::Heat];

impl Layer {
    pub fn bit(self) -> u8 {
        1 << self as u8
    }

    /// Whether the server works it out for who asks (`ToServer::Overlays`).
    pub fn asked(self) -> bool {
        matches!(self, Layer::Power | Layer::Shafts | Layer::Pipes | Layer::Belts)
    }
}

/// How the thing in a cell does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tone {
    /// Nothing asked of it, or nothing in it.
    Idle,
    /// Served, turning, moving.
    Good,
    /// Short of what it wants, near its limit, standing full.
    Care,
    /// Without, over its limit, about to burst.
    Bad,
    /// It gives: a generator, a panel, an engine on a shaft.
    Gives,
    /// It stores, `Mark::level` full.
    Stores,
    Steam,
    /// It holds this liquid (a `fluids` kind).
    Holds(u8),
}

/// A cell's mark: how it does and how much, 0 to `FULL`: a cable's load, a pipe's or a battery's fill, a shaft's speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Mark {
    pub tone: Tone,
    pub level: u8,
}

/// The steps of a level: few, so a steady factory is told of once.
pub const FULL: u8 = 8;

impl Mark {
    /// `share` of full; anything over nothing shows as one step at least.
    pub fn new(tone: Tone, share: f64) -> Mark {
        let l = (share.clamp(0.0, 1.0) * FULL as f64).round() as u8;
        Mark { tone, level: if share > 0.0 { l.max(1) } else { 0 } }
    }
}

/// How far from the player the marks reach, m, and the most of all overlays together, the nearest.
pub const REACH: f64 = 48.0;
pub const MOST: usize = 6000;

/// A cable is near its limit from this share of it.
pub const NEAR: f64 = 0.75;
/// A pipe is about to burst from this share of its pressure: over what a safety valve holds a pipe at.
pub const TIGHT: f64 = 0.9;

/// The mark of a cable, or of a line between poles, at `load` of its limit.
pub fn wire(load: f64) -> Mark {
    Mark::new(if load > 1.0 { Tone::Bad } else if load >= NEAR { Tone::Care } else { Tone::Good }, load)
}

/// The mark of a machine that gets `share` of the power or the turning it wants.
pub fn user(share: f64) -> Mark {
    Mark::new(if share >= crate::factory::SLOW as f64 { Tone::Good } else if share > 0.01 { Tone::Care } else { Tone::Bad }, share)
}

/// The network of the cable or machine the player looks at, W, its batteries' charge as a share where it has any, and whether it is short.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub made: f32,
    pub used: f32,
    pub stored: Option<f32>,
    pub short: bool,
}

/// What a client is told (`ToClient::Overlay`): the marks that changed (None: gone), and the network looked at.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub marks: Vec<(Layer, Block, Option<Mark>)>,
    pub line: Option<Line>,
}

impl Told {
    pub fn fits(&self) -> bool {
        // (one message may take away all there were and bring as many)
        let kind = |m: &Mark| m.level <= FULL && !matches!(m.tone, Tone::Holds(k) if k as usize >= crate::fluids::FLUIDS.now().rows.len());
        let whole = |l: &Line| [l.made, l.used, l.stored.unwrap_or(0.0)].iter().all(|x| x.is_finite());
        self.marks.len() <= 2 * MOST && self.marks.iter().all(|m| m.0.asked() && m.2.as_ref().is_none_or(kind)) && self.line.as_ref().is_none_or(whole)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_says_how_much_and_how_it_does() {
        assert_eq!([0.0, 0.01, 0.5, 1.0, 7.0].map(|s| Mark::new(Tone::Good, s).level), [0, 1, 4, 8, 8]);
        assert_eq!([0.2, 0.8, 1.0, 1.2].map(|l| wire(l).tone), [Tone::Good, Tone::Care, Tone::Care, Tone::Bad]);
        assert_eq!([1.0, 0.4, 0.0].map(|s| user(s).tone), [Tone::Good, Tone::Care, Tone::Bad]);
        // a line held by its safety valve is not about to burst
        assert!((crate::pipes::VALVE_BAR as f64) < TIGHT * crate::pipes::BURST_PIPE as f64);
        assert_eq!(LAYERS.iter().fold(0, |a, l| a | l.bit()), 127);
    }
}
