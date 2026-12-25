//! What a prospecting drill finds (ADR 0475): the ore bodies within `REACH` of its hole and the rock it went through. The server reads a finding when
//! a hole is done (`crates/server/src/drills.rs`); a saved one is everyone's, drawn on the map.
use crate::same::Same;
use crate::blocks::{AIR, BLOCKS};
use crate::items::ITEMS;
use crate::ore::MINERALS;
use crate::world::{Block, World};
use glam::IVec3;
use serde::{Deserialize, Serialize};

/// How deep a hole goes, and how far from it an ore body is found, metres.
pub const DEEP: i32 = 64;
pub const REACH: f64 = 16.0;
/// The columns of a hole, from the drill's own cell.
pub const HOLE: [IVec3; 4] = [IVec3::ZERO, IVec3::X, IVec3::Y, IVec3::new(1, 1, 0)];

/// An ore body found: its element, the ore's block, how deep under the drill the hole comes nearest to it, how far off that is, and the blocks left in it
/// to one figure.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Ore {
    pub gives: String,
    pub block: u16,
    pub depth: u16,
    pub off: u8,
    pub blocks: u32,
}

/// A hole's finding: the drill's cell, who saved it (empty until it is), the ores by depth, the rock from the top down as (block, metres), and whether
/// someone marked it mined out.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Finding {
    pub at: Block,
    pub by: String,
    pub ores: Vec<Ore>,
    pub layers: Vec<(u16, u16)>,
    pub mined: bool,
}

/// Whether block `m` is an ore: what a drill leaves as it is.
pub fn is_ore(m: u16) -> bool {
    // (and the nickel of Luna's iron craters as worlds before `world::IRON_CRATERS` have it)
    MINERALS.kinds.iter().any(|k| k.block == m && !k.gives.is_empty()) || m == *crate::world::CORE_METAL
}

/// Whether a drill cracks block `m`: rock (what digs into rubble), no ore.
pub fn cracks(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.rubble.is_some()) && !is_ore(m)
}

/// `n` to one figure, as a survey knows it.
fn about(n: u32) -> u32 {
    let p = 10u32.pow(n.max(1).ilog10());
    (n + p / 2) / p * p
}

/// What a hole `DEEP` down under the drill at `at` finds in `w`.
pub fn read(w: &World, at: Block) -> Finding {
    let b = &w.bodies[at.body as usize];
    let under = |k: i32| Block { pos: at.pos - IVec3::Z * k, ..at };
    let deepest = DEEP.min(at.pos.z);
    let mut ores = Vec::new();
    for (k, o) in b.ores.iter().enumerate() {
        let kind = &MINERALS.kinds[o.kind as usize];
        let left = w.ore_left.as_ref().and_then(|l| l.get(w.ore_base(at.body as usize) + k)).map_or(kind.blocks as i64, |n| *n);
        if kind.gives.is_empty() || left <= 0 {
            continue;
        }
        // on the drill's face in its grid; over a seam about its middle (as `ore::prospect`)
        let same = o.face == at.face;
        let wide = o.a.max(o.b).max(o.h) + REACH;
        let far = if same { (at.pos.x as f64 + 0.5 - o.at.x).hypot_same(at.pos.y as f64 + 0.5 - o.at.y) > wide } else { (o.middle(b) + b.centre).distance(w.block_centre(at)) > wide + DEEP as f64 };
        if far {
            continue;
        }
        let off = |k: i32| if same { o.distance(b, at.pos.x, at.pos.y, at.pos.z - k) } else { o.distance_from(b, w.block_centre(under(k)) - b.centre) };
        let near = (1..=deepest).map(|k| (k, off(k))).min_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((depth, d)) = near.filter(|n| n.1 <= REACH) {
            ores.push(Ore { gives: kind.gives.clone(), block: b.ore_block(k as u32), depth: depth as u16, off: d.round() as u8, blocks: about(left as u32) });
        }
    }
    ores.sort_by(|x, y| (x.depth, &x.gives).cmp(&(y.depth, &y.gives)));
    let mut layers: Vec<(u16, u16)> = Vec::new();
    for k in 1..=deepest {
        let m = w.generated_block(under(k));
        match layers.last_mut() {
            Some(l) if l.0 == m => l.1 += 1,
            _ => layers.push((m, 1)),
        }
    }
    Finding { at, by: String::new(), ores, layers, mined: false }
}

impl Finding {
    /// Its ores in words, a line each.
    pub fn ore_lines(&self) -> Vec<String> {
        if self.ores.is_empty() {
            return vec![format!("No ore within {REACH:.0} m of the hole")];
        }
        let off = |o: &Ore| if o.off == 0 { "in the hole".to_string() } else { format!("{} m beside it", o.off) };
        self.ores.iter().map(|o| format!("{}: {} m down, {}, about {} blocks", ITEMS.name(o.block), o.depth, off(o), o.blocks)).collect()
    }
    /// Its rock from the top down in words, a line each, thin beds too.
    pub fn layer_lines(&self) -> Vec<String> {
        let mut top = 0;
        self.layers
            .iter()
            .map(|&(m, n)| {
                let from = top;
                top += n;
                format!("{from} to {top} m: {}", if m == AIR { "cave" } else { ITEMS.name(m) })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_survey_counts_to_one_figure() {
        assert_eq!([0, 7, 14, 15, 349, 96, 110_000].map(about), [0, 7, 10, 20, 300, 100, 100_000]);
    }

    /// ADR 0475: rock cracks, its ore, soil and what is cracked already do not.
    #[test]
    fn a_drill_cracks_rock_and_leaves_ore() {
        let id = |n: &str| BLOCKS.id(n);
        assert!(["stone", "granite", "bleached rock"].iter().all(|n| cracks(id(n))));
        assert!(["coal", "chalcopyrite", "dirt", "cracked stone", "chest"].iter().all(|n| !cracks(id(n))));
    }
}
