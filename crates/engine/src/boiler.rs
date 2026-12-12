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

/// The cell the steel boiler whose heart, placed or formed, is at `b` blows off at: its highest safety valve (ADR 0452: one goes in any
/// casing's place), or with none the middle of its top.
pub fn valve_cell(w: &World, b: Block) -> Option<Block> {
    let (p, t, _) = multiblocks::heart(w.edit(b)?).filter(|h| std::ptr::eq(h.0, *ROW))?;
    let at = |d: glam::IVec3| Block { pos: b.pos + d, ..b };
    p.cells(t).map(|(d, _)| d).max_by_key(|d| (w.edit(at(*d)) == Some(*BLOWING), d.z, -d.x.abs() - d.y.abs())).map(at)
}

/// Whether the formed boiler at `b` has a safety valve.
pub fn safe(w: &World, b: Block) -> bool {
    valve_cell(w, b).is_some_and(|c| w.edit(c) == Some(*BLOWING))
}

/// Whether `m` is a formed boiler intake (ADR 0430): a cell of the pipes that holds a block of water, as a pressure tank does, the water its
/// boiler boils.
pub fn inlet(m: u16) -> bool {
    INLETS.contains(&m)
}
static INLETS: LazyLock<[u16; 2]> = LazyLock::new(|| [BLOCKS.id("boiler inlet"), BLOCKS.id("boiler inlet 1")]);

/// The inlets of the formed boiler whose heart is at `b`, in its pattern's order.
pub fn inlets(w: &World, b: Block) -> Vec<Block> {
    multiblocks::cells_of(w, b).into_iter().filter(|c| w.edit(*c).is_some_and(inlet)).collect()
}

/// What holds a steel boiler back of its fire, its water and its demand (ADR 0430), each the share of its full power it lets through:
/// the least under 1 (0 its fire, 1 its water, 2 its demand; the first on a tie) and that share; none at full power.
pub fn holds(shares: [f32; 3]) -> Option<(usize, f32)> {
    shares.into_iter().enumerate().filter(|s| s.1 < 1.0).min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The heat its fire drives it to and how fast (C, C/s), at `heat` now: `STEAM` with all its steam used (`used` 0..1 of its best power), up
/// to 40 C over it with none; with no water (`dry`) past `BURST`; a safety valve holds it at `VALVE` either way.
pub fn climbs(heat: f32, used: f32, dry: bool, safe: bool, rise: f32) -> (f32, f32) {
    let to = if dry { BURST + 20.0 } else { STEAM + 40.0 * (1.0 - used.clamp(0.0, 1.0)) };
    let by = if heat < STEAM { rise } else if dry { CLIMB_DRY } else { CLIMB };
    (if safe { to.min(VALVE) } else { to }, by)
}

/// The units a fire that boils `cold` units a second of water fed at 20 C boils of water fed at `feed` C (ADR 0445), capped to
/// 20..180 C: water's real heat, 4.19 kJ/kg a degree up to 180 C (10 bar), and steam's latent heat there, 2015 kJ/kg, so
/// 2685 kJ/kg from 20 C. 91 at 20 C, 103 at 100, 121 at 180.
pub fn boils_fed(cold: i64, feed: i64) -> i64 {
    cold * 2685 / (2015 + 419 * (180 - feed.clamp(20, 180)) / 100)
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

    /// The formed steel boiler is the one formed heart it names, a safety valve makes it safe, and its shaft runs out of
    /// it along the firebox's axle; it is a furnace and a shaft's engine.
    #[test]
    fn a_formed_steel_boiler_is_a_furnace_an_engine_and_safe_with_its_valve() {
        let p = multiblocks::MULTIBLOCKS.named(NAME).unwrap();
        for (t, k) in [(0, 0), (1, 1)] {
            let mut w = World::new(768, 256, 7);
            let b = w.block_at(w.bodies[0].centre + glam::DVec3::new(0.1, 0.2, 0.97).normalize() * (w.bodies[0].radius + 60.0));
            let at = |d: glam::IVec3| Block { pos: b.pos + d, ..b };
            for (d, ps) in p.cells(t) {
                let part = match d.to_array() {
                    [0, 0, 2] => "safety valve",
                    [x, y, 1] if x.abs() + y.abs() == 1 && d.dot(glam::IVec3::new(crate::edit::TURNS[t][0], crate::edit::TURNS[t][1], 0)) == 0 => "boiler intake",
                    _ => "boiler casing",
                };
                w.set_block(at(d), ps.iter().map(|q| q.placed(t)).find(|m| k == 1 && *m == BLOCKS.id(part)).unwrap_or(ps[0].placed(t)));
            }
            for (c, m) in multiblocks::settle(&w, b) {
                w.set_block(c, m);
            }
            assert!(formed(w.block(b)) && part(w.block(at(glam::IVec3::Z))) && !formed(w.block(at(glam::IVec3::Z))));
            assert_eq!((safe(&w, b), valve_cell(&w, b)), (k == 1, Some(at(glam::IVec3::new(0, 0, 2)))));
            // (its intakes in the middle layer across its axle, over its fire doors)
            let across = glam::IVec3::new(-crate::edit::TURNS[t][1], crate::edit::TURNS[t][0], 1);
            assert_eq!(inlets(&w, b), if k == 1 { vec![at(across * glam::IVec3::new(-1, -1, 1)), at(across)] } else { vec![] }, "turn {t}");
            assert!(inlets(&w, b).iter().all(|c| part(w.block(*c))));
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

    /// ADR 0430: the least of fire, water and demand under full holds it back, the fire first on a tie; none at full power.
    #[test]
    fn the_least_of_fire_water_and_demand_holds_it_back() {
        assert_eq!(holds([0.0, 0.0, 0.3]), Some((0, 0.0)), "no fire");
        assert_eq!(holds([1.0, 0.4, 0.7]), Some((1, 0.4)), "short of water");
        assert_eq!(holds([1.0, 1.0, 0.2]), Some((2, 0.2)), "its steam not all used");
        assert_eq!(holds([1.0, 0.5, 0.5]), Some((1, 0.5)), "water before demand on a tie");
        assert_eq!(holds([1.0, 1.0, 1.0]), None);
    }

    #[test]
    fn heat_of_is_bars_other_way() {
        assert!((heat_of(bar(150.0)) - 150.0).abs() < 0.01 && (heat_of(10.0) - 177.8).abs() < 0.1);
    }
}
