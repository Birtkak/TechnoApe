//! The steel boiler (ADR 0402), the first machine built of many blocks: 26 casings round a steel firebox, 3 x 3 x 3 with the
//! firebox in the middle of the bottom layer. Whole, its blocks turn into formed ones: the boiler in the firebox's cell (the furnace, the
//! engine and the whole look), a shaft's end in the two cells along its axle, walls that draw nothing for the rest. The
//! casing on top of the middle may be a safety valve. One piece gone, the others turn back into what was placed.
//! Its heat over `STEAM` is its pressure: steam made and not used raises it, and at `BURST` it bursts.
//! shortcut: on one face of the planet's grid only, as the shafts are.
use crate::blocks::BLOCKS;
use crate::world::{Block, World};
use glam::IVec3;
use std::sync::LazyLock;

/// C: its working heat (10 bar), where a safety valve opens and holds it, and where it bursts (20 bar).
pub const STEAM: f32 = 180.0;
pub const VALVE: f32 = 190.0;
pub const BURST: f32 = 212.0;
/// C a second its heat climbs over `STEAM` with water in it, and dry over a fire.
const CLIMB: f32 = 0.3;
const CLIMB_DRY: f32 = 1.5;

struct Ids {
    casing: u16,
    firebox: [u16; 2],
    valve: u16,
    wall: u16,
    axle: [u16; 2],
    boiler: [u16; 2],
    blowing: u16,
}

static IDS: LazyLock<Ids> = LazyLock::new(|| {
    let id = |n: &str| BLOCKS.id(n);
    let two = |n: &str| [id(n), id(&format!("{n} 1"))];
    Ids { casing: id("boiler casing"), firebox: two("steel firebox"), valve: id("safety valve"), wall: id("boiler wall"), axle: two("boiler axle"), boiler: two("steel boiler"), blowing: id("boiler valve") }
});

/// The cell of the safety valve, from the boiler's.
pub const TOP: IVec3 = IVec3::new(0, 0, 2);

/// The steps from the boiler's cell to its 27, its own first.
pub fn cells() -> impl Iterator<Item = IVec3> {
    let all = (0..3).flat_map(|z| (-1..=1).flat_map(move |y| (-1..=1).map(move |x| IVec3::new(x, y, z))));
    std::iter::once(IVec3::ZERO).chain(all.filter(|d| *d != IVec3::ZERO))
}

/// Whether `m` is the heart of a boiler: its firebox, or the formed boiler.
pub fn heart(m: u16) -> bool {
    IDS.firebox.contains(&m) || formed(m)
}

/// Whether `m` is the formed boiler itself.
pub fn formed(m: u16) -> bool {
    IDS.boiler.contains(&m)
}

/// What the cell `d` from a boiler's heart turned `t` is placed as and formed into.
fn piece(d: IVec3, t: usize, valve: bool) -> (u16, u16) {
    let i = &*IDS;
    let a = IVec3::new(crate::edit::TURNS[t][0], crate::edit::TURNS[t][1], 0);
    match d {
        IVec3::ZERO => (i.firebox[t], i.boiler[t]),
        TOP if valve => (i.valve, i.blowing),
        d if d == a || d == -a => (i.casing, i.axle[t]),
        _ => (i.casing, i.wall),
    }
}

/// The blocks to set for the boiler whose heart is, or was, at `b` to be as it stands: formed when a firebox has all its pieces, every
/// formed piece left turned back when one is gone; none when nothing changes.
pub fn settle(w: &World, b: Block) -> Vec<(Block, u16)> {
    let i = &*IDS;
    let at = |d: IVec3| Block { pos: b.pos + d, ..b };
    let is = |d: IVec3| w.edit(at(d)).unwrap_or(crate::blocks::AIR);
    let valve = [i.valve, i.blowing].contains(&is(TOP));
    let m = is(IVec3::ZERO);
    if let Some(t) = i.firebox.iter().position(|f| *f == m) {
        if cells().all(|d| is(d) == piece(d, t, valve).0) {
            return cells().map(|d| (at(d), piece(d, t, valve).1)).collect();
        }
    } else if let Some(t) = i.boiler.iter().position(|f| *f == m) {
        if cells().all(|d| is(d) == piece(d, t, valve).1) {
            return Vec::new();
        }
    }
    let loose = |m: u16| {
        let back = |two: [u16; 2], to: [u16; 2]| two.iter().position(|x| *x == m).map(|t| to[t]);
        back(i.boiler, i.firebox).or(back(i.axle, [i.casing; 2])).or((m == i.wall).then_some(i.casing)).or((m == i.blowing).then_some(i.valve))
    };
    // (a firebox put against a formed boiler, or under it, has that one's pieces in its own 27: they stay)
    cells().filter(|d| of(w, at(*d)).is_none_or(|h| h == b)).filter_map(|d| loose(is(d)).map(|to| (at(d), to))).collect()
}

/// The formed boiler the block in `b` is a piece of, itself too: its cell.
pub fn of(w: &World, b: Block) -> Option<Block> {
    let m = w.edit(b)?;
    if formed(m) {
        return Some(b);
    }
    if !formed_piece(m) {
        return None;
    }
    // (two boilers stand at least three apart, so a piece is in reach of one only)
    cells().map(|d| Block { pos: b.pos - d, ..b }).find(|c| w.edit(*c).is_some_and(formed))
}

/// Whether `m` is a formed boiler's wall, axle or blowing valve: a block `of` finds its boiler from.
pub fn formed_piece(m: u16) -> bool {
    let i = &*IDS;
    m == i.wall || m == i.blowing || i.axle.contains(&m)
}

/// Whether the formed boiler at `b` has a safety valve.
pub fn safe(w: &World, b: Block) -> bool {
    w.edit(Block { pos: b.pos + TOP, ..b }) == Some(IDS.blowing)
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
    use crate::blocks::AIR;

    fn small() -> (World, Block) {
        let w = World::new(768, 256, 7);
        let b = w.block_at(w.bodies[0].centre + glam::DVec3::new(0.1, 0.2, 0.97).normalize() * (w.bodies[0].radius + 60.0));
        (w, b)
    }

    fn set(w: &mut World, v: &[(Block, u16)]) {
        v.iter().for_each(|&(b, m)| drop(w.set_block(b, m)));
    }

    /// Every piece placed makes the boiler, whichever way its firebox lies, with or without its valve; one piece gone gives back all that was
    /// placed but that one.
    #[test]
    fn its_pieces_make_a_boiler_and_come_apart() {
        for (t, valve) in [(0, false), (1, true)] {
            let (mut w, b) = small();
            let at = |d: IVec3| Block { pos: b.pos + d, ..b };
            let placed: Vec<(Block, u16)> = cells().map(|d| (at(d), piece(d, t, valve).0)).collect();
            set(&mut w, &placed[..26]);
            assert!(settle(&w, b).is_empty(), "a casing short");
            set(&mut w, &placed[26..]);
            let made = settle(&w, b);
            assert_eq!(made.len(), 27);
            set(&mut w, &made);
            assert!(settle(&w, b).is_empty() && safe(&w, b) == valve);
            for d in cells() {
                assert_eq!(of(&w, at(d)), Some(b), "{d}");
            }
            assert_eq!(of(&w, at(IVec3::new(2, 0, 0))), None);
            let a = crate::shaft::axis(w.block(b)).unwrap();
            assert!(crate::shaft::linked(w.block(b), w.block(at(a)), a) && crate::shaft::linked(w.block(at(a)), w.block(b), -a), "its shaft runs out of it");
            assert!(crate::recipes::RECIPES.furnace(w.block(b)).is_some() && crate::shaft::SHAFTS.of(w.block(b)).is_some());
            // a corner, then the heart
            for gone in [IVec3::new(1, 1, 2), IVec3::ZERO] {
                w.set_block(at(gone), AIR);
                let back = settle(&w, b);
                assert_eq!(back.len(), 26, "{gone}");
                set(&mut w, &back);
                assert!(placed.iter().all(|&(c, m)| c == at(gone) || w.block(c) == m));
                w.set_block(at(gone), placed.iter().find(|p| p.0 == at(gone)).unwrap().1);
                let again = settle(&w, b);
                assert_eq!(again.len(), 27);
                set(&mut w, &again);
            }
        }
    }

    /// A firebox put against a formed boiler, or under it, takes none of its pieces.
    #[test]
    fn a_firebox_beside_a_boiler_leaves_it_whole() {
        let (mut w, b) = small();
        let at = |d: IVec3| Block { pos: b.pos + d, ..b };
        set(&mut w, &cells().map(|d| (at(d), piece(d, 0, false).1)).collect::<Vec<_>>());
        for d in [IVec3::new(2, 0, 0), IVec3::new(0, 0, -1), IVec3::new(0, 0, -2)] {
            w.set_block(at(d), IDS.firebox[0]);
            assert!(settle(&w, at(d)).is_empty() && settle(&w, b).is_empty(), "{d}");
        }
    }

    /// No player can put a formed piece down: it is no turn of what it drops.
    #[test]
    fn a_formed_piece_is_never_placed() {
        let i = &*IDS;
        for m in i.boiler.into_iter().chain(i.axle).chain([i.wall, i.blowing]) {
            assert!(!crate::edit::turns_into(BLOCKS.get(m).unwrap().drops.unwrap(), m), "{}", BLOCKS.get(m).unwrap().name);
        }
        assert!(crate::edit::turns_into(i.firebox[0], i.firebox[1]));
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
