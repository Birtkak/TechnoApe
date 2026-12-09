//! The steel boiler (ADR 0402), the first machine built of many blocks: its shape is its row of data/multiblocks.toml (ADR 0429),
//! formed and parted by `multiblocks`; here is what is its own. Its heat over `STEAM` is its pressure: steam made and not used
//! raises it, and at `BURST` it bursts, unless its port on top holds a safety valve.
use crate::blocks::BLOCKS;
use crate::multiblocks;
use crate::world::{Block, World};
use std::sync::LazyLock;

/// C: its working heat (10 bar), where a safety valve opens and holds it, and where it bursts (20 bar).
pub const STEAM: f32 = 180.0;
pub const VALVE: f32 = 190.0;
pub const BURST: f32 = 212.0;
/// C a second its heat climbs over `STEAM` with water in it, and dry over a fire.
const CLIMB: f32 = 0.3;
const CLIMB_DRY: f32 = 1.5;

/// Its row of data/multiblocks.toml, and the block its safety valve is formed into.
const NAME: &str = "steel boiler";
static ROW: LazyLock<&multiblocks::Pattern> = LazyLock::new(|| multiblocks::MULTIBLOCKS.named(NAME).unwrap_or_else(|| panic!("data/multiblocks.toml has no '{NAME}'")));
static BLOWING: LazyLock<u16> = LazyLock::new(|| BLOCKS.id("boiler valve"));

/// Whether `m` is the formed steel boiler itself: its heart.
pub fn formed(m: u16) -> bool {
    multiblocks::heart(m).is_some_and(|(p, _, f)| f && std::ptr::eq(p, *ROW))
}

/// Whether `m` is any formed block of a steel boiler: the boiler, a wall, an axle or its blowing valve.
pub fn part(m: u16) -> bool {
    multiblocks::formed(m).is_some_and(|p| std::ptr::eq(p, *ROW))
}

/// The cell of the steel boiler whose heart, placed or formed, is at `b` that may hold its safety valve: its pattern's port for one.
pub fn valve_cell(w: &World, b: Block) -> Option<Block> {
    let (p, t, _) = multiblocks::heart(w.edit(b)?).filter(|h| std::ptr::eq(h.0, *ROW))?;
    p.cells(t).find(|(_, ps)| ps.iter().any(|q| q.formed.contains(&BLOWING))).map(|(d, _)| Block { pos: b.pos + d, ..b })
}

/// Whether the formed boiler at `b` has a safety valve.
pub fn safe(w: &World, b: Block) -> bool {
    valve_cell(w, b).is_some_and(|c| w.edit(c) == Some(*BLOWING))
}

/// The heat its fire drives it to and how fast (C, C/s), at `heat` now: `STEAM` with all its steam used (`used` 0..1 of its best power), up
/// to 40 C over it with none; with no water (`dry`) past `BURST`; a safety valve holds it at `VALVE` either way.
pub fn climbs(heat: f32, used: f32, dry: bool, safe: bool, rise: f32) -> (f32, f32) {
    let to = if dry { BURST + 20.0 } else { STEAM + 40.0 * (1.0 - used.clamp(0.0, 1.0)) };
    let by = if heat < STEAM { rise } else if dry { CLIMB_DRY } else { CLIMB };
    (if safe { to.min(VALVE) } else { to }, by)
}

/// The pressure of steam at `t` C, bar (water's vapour pressure by the old engineers' fourth power, within a tenth from 100 to 220 C).
pub fn bar(t: f32) -> f32 {
    (t.max(0.0) / 100.0).powi(4)
}

/// The heat of steam at `bar`, C: `bar`'s other way.
pub fn heat_of(bar: f32) -> f32 {
    100.0 * bar.max(0.0).powf(0.25)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The formed steel boiler is the one formed heart it names, a safety valve in its port makes it safe, and its shaft runs out of
    /// it along the firebox's axle; it is a furnace and a shaft's engine.
    #[test]
    fn a_formed_steel_boiler_is_a_furnace_an_engine_and_safe_with_its_valve() {
        let p = multiblocks::MULTIBLOCKS.named(NAME).unwrap();
        for (t, k) in [(0, 0), (1, 1)] {
            let mut w = World::new(768, 256, 7);
            let b = w.block_at(w.bodies[0].centre + glam::DVec3::new(0.1, 0.2, 0.97).normalize() * (w.bodies[0].radius + 60.0));
            let at = |d: glam::IVec3| Block { pos: b.pos + d, ..b };
            for (d, ps) in p.cells(t) {
                w.set_block(at(d), ps[k.min(ps.len() - 1)].placed(t));
            }
            for (c, m) in multiblocks::settle(&w, b) {
                w.set_block(c, m);
            }
            assert!(formed(w.block(b)) && part(w.block(at(glam::IVec3::Z))) && !formed(w.block(at(glam::IVec3::Z))));
            assert_eq!((safe(&w, b), valve_cell(&w, b)), (k == 1, Some(at(glam::IVec3::new(0, 0, 2)))));
            let a = crate::shaft::axis(w.block(b)).unwrap();
            assert_eq!(a, glam::IVec3::new(crate::edit::TURNS[t][0], crate::edit::TURNS[t][1], 0));
            assert!(crate::shaft::linked(w.block(b), w.block(at(a)), a) && crate::shaft::linked(w.block(at(a)), w.block(b), -a), "its shaft runs out of it");
            assert!(crate::recipes::RECIPES.furnace(w.block(b)).is_some() && crate::shaft::SHAFTS.of(w.block(b)).is_some());
        }
    }

    /// Well used it stays under its bursting heat, left idle or dry it passes it, and a valve keeps it under either way.
    #[test]
    fn unused_steam_bursts_it_and_a_valve_does_not_let_it() {
        assert!(climbs(STEAM, 0.3, false, false, 4.0).0 < BURST && climbs(STEAM, 0.0, false, false, 4.0).0 > BURST);
        assert!(climbs(STEAM, 1.0, true, false, 4.0).0 > BURST);
        assert!(climbs(STEAM, 0.0, true, true, 4.0).0 == VALVE && climbs(STEAM, 1.0, false, true, 4.0).0 == STEAM);
        assert!((bar(180.0) - 10.0).abs() < 1.0 && (bar(BURST) - 20.0).abs() < 1.0);
    }

    #[test]
    fn heat_of_is_bars_other_way() {
        assert!((heat_of(bar(150.0)) - 150.0).abs() < 0.01 && (heat_of(10.0) - 177.8).abs() < 0.1);
    }
}
