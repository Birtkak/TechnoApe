//! The event list (journal.md, "What the engine needs"; ADR 0149): what happened in the world in a
//! tick, as small typed records. The server's systems push them in the tick's fixed order, so a replay makes
//! the same ones; each client is sent those it can perceive (`ToClient::Events`, before the tick's edits) and
//! its effects and sounds play from them instead of guessing what happened from the edits. The journal (step 2)
//! will listen to the same list.
use crate::world::Block;
use serde::{Deserialize, Serialize};

/// One thing that happened. On the wire: new kinds go at the end, a kind's fields never change (one exception,
/// `Impact`'s `joules`: client and server of one build only, the friends' build updates itself, ADR 0297).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Event {
    /// A cell's block changed from `was` to `now`: a player's dig, place or command (`by` its id), or the world
    /// (None: a torch left with nothing to hang on, or put out by water). A loose block's move is a `Fall`.
    Edit { at: Block, was: u16, now: u16, by: Option<u32> },
    /// A loose block moved one cell, falling or sliding (ADR 0079, 0106): `from` is air now, `to` holds `block`.
    Fall { from: Block, to: Block, block: u16 },
    /// The tool `item` in player `by`'s hand wore out (ADR 0110).
    Worn { item: u16, by: u32 },
    /// Player `by` took the pick-up lying in `at`, or cut the plant growing there: `row` of `clutter::CLUTTER`
    /// (ADR 0082, 0147).
    Taken { at: Block, row: u16, by: u32 },
    /// Player `by` crafted `recipe` (`recipes::RECIPES`' name) `n` times (ADR 0140).
    Craft { recipe: String, n: u32, by: u32 },
    /// The fire of the furnace at `at` was lit (`on`) or went out (ADR 0141).
    Fire { at: Block, on: bool },
    /// Player `by` died (ADR 0040).
    Died { by: u32 },
    /// What dead player `by` carried was laid where it died, at its respawn (needs.md "What death costs"): `at`
    /// the first cell of its piles, the death mark's.
    Laid { at: Block, by: u32 },
    /// Fluid `kind` (`data/fluids.toml`'s row) boiled off in cell `at` by a reaction (lava meeting water, liquids.md
    /// step 4): where its steam rises.
    Boil { at: Block, kind: u8 },
    /// The volcano whose crater's lake surface is at `at` is erupting: sent each second its conduit is open, to every
    /// client (a plume is seen from afar), which plays its ash, its fountain's glow and its rumble there.
    Erupt { at: Block },
    /// A meteorite on its way (ADR 0230): it strikes cell `at` in `secs` seconds, flying along unit
    /// `dir` (world) at `speed` m/s, `size` m across. The client draws its fireball coming in.
    Meteor { at: Block, dir: [f32; 3], speed: f32, secs: f32, size: f32 },
    /// It struck at `at`: a crater `radius` m. The flash, the dust and the boom.
    /// `joules`: its kinetic energy, which sizes its fireball and its cloud (ADR 0340).
    Impact { at: Block, radius: f32, joules: f32 },
    /// Animal `id` of kind `kind` (`ToClient::Kinds`' index) was killed with its feet at `pos` in cell `at`, looking
    /// along `fwd` (ADR 0231): where its body falls.
    Killed { id: u32, kind: u16, at: Block, pos: [f64; 3], fwd: [f32; 3] },
    /// A meteoroid on its way (ADR 0343; `Meteor` is no longer sent): it is at `from` metres from cell `at`'s
    /// centre flying at `v` m/s, `size` m across, and by its path (`impact::flight`) strikes `at` in `secs` s.
    Meteoroid { at: Block, from: [f32; 3], v: [f32; 3], secs: f32, size: f32 },
    /// Player `by`'s jetpack pushes (ADR 0402): sent a few times a second while it does, for its steam and its hiss.
    Jet { by: u32 },
    /// Player `by`'s grapple gun holds block `at` (ADR 0402): sent as `Jet` is, for its rope.
    Hook { at: Block, by: u32 },
    /// The steel boiler whose middle cell is `at`, or the pipe or tank there, burst (ADR 0402): its steam and its bang.
    Burst { at: Block },
    /// The cable at `at` is over its limit and hot (ADR 0440): sent each second it smokes, and once as it melts
    /// (`melted`), when the cell is air.
    Cable { at: Block, melted: bool },
    /// Lightning struck the cell `at` ([draft], `lightning`), from the clouds' base at `from` (m from its middle, the body's
    /// frame): its bolt, its flash and its thunder. Seen as far as an eruption.
    Strike { at: Block, from: [f32; 3] },
    /// A mass driver threw a pack out of its muzzle `at` along unit `dir` (its body's frame), or, `dir` nought, the cargo catcher `at`
    /// caught one ([draft], `luna`): the pack flying off or dropping in, its sparks and its sound.
    Shot { at: Block, dir: [f32; 3] },
    /// A ship struck the ground at `at` at `speed` m/s and broke (ADR 0640, `breakup`), `fuel` kg of propellant going up with it: its bang, its
    /// dust and its flash, and the shake of who is near.
    Crash { at: Block, speed: f32, fuel: f32 },
    /// The cargo catcher in cell `at` of the flying ship `ship` caught what a mass driver threw up from the world below ([draft], `works`): the pack
    /// coming up to it.
    Aboard { ship: u32, at: [i32; 3] },
    /// Player `by` ate one `item`: the others near hear it and see the crumbs.
    Ate { item: u16, by: u32 },
}

impl Event {
    /// Where it happened, a cell; None when it happened to a player (`by`), where that player is.
    pub fn cell(&self) -> Option<Block> {
        match self {
            Event::Edit { at, .. } | Event::Taken { at, .. } | Event::Fire { at, .. } | Event::Laid { at, .. } | Event::Boil { at, .. } | Event::Erupt { at } | Event::Meteor { at, .. } | Event::Impact { at, .. } | Event::Killed { at, .. } | Event::Meteoroid { at, .. } | Event::Hook { at, .. } | Event::Burst { at } | Event::Cable { at, .. } | Event::Strike { at, .. } | Event::Shot { at, .. } | Event::Crash { at, .. } => Some(*at),
            Event::Fall { to, .. } => Some(*to),
            Event::Worn { .. } | Event::Craft { .. } | Event::Died { .. } | Event::Jet { .. } | Event::Aboard { .. } | Event::Ate { .. } => None,
        }
    }
    /// The player it happened to or who caused it.
    pub fn by(&self) -> Option<u32> {
        match self {
            Event::Edit { by, .. } => *by,
            Event::Worn { by, .. } | Event::Taken { by, .. } | Event::Craft { by, .. } | Event::Died { by } | Event::Jet { by } | Event::Laid { by, .. } | Event::Hook { by, .. } | Event::Ate { by, .. } => Some(*by),
            Event::Fall { .. } | Event::Fire { .. } | Event::Boil { .. } | Event::Erupt { .. } | Event::Meteor { .. } | Event::Impact { .. } | Event::Killed { .. } | Event::Meteoroid { .. } | Event::Burst { .. } | Event::Cable { .. } | Event::Strike { .. } | Event::Shot { .. } | Event::Crash { .. } | Event::Aboard { .. } => None,
        }
    }
}

/// A client is sent every `Edit` and `Fall` (their edits go to everyone), an `Erupt`, `Meteor` or `Impact` within
/// `ERUPT_SEEN` (a plume or fireball is seen from afar; bugs/2026-11-29_15-27-54), and of the other kinds those within
/// this many metres (`net::SEE`, as the animals) and every one that happened to itself.
pub const PERCEIVE: f64 = crate::net::SEE;
/// How far an eruption's plume is seen, m: a client further off (on another body, or round the planet) is not told
/// (the review of ADR 0220: Luna heard Terra's). Its rumble carries `ERUPT_HEARD`.
pub const ERUPT_SEEN: f64 = 6000.0;
pub const ERUPT_HEARD: f64 = 3000.0;

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;

    /// The wire's bytes of each kind, pinned: a kind added at the end leaves these as they are, a field
    /// changed or a kind moved breaks them (and every client older than the change).
    #[test]
    fn each_kind_keeps_its_bytes_on_the_wire() {
        let at = Block { body: 0, face: 2, pos: IVec3::new(3, -4, 200) };
        let to = Block { pos: IVec3::new(3, -4, 199), ..at };
        let bytes = |e: Event| postcard::to_stdvec(&e).unwrap();
        let cases = [
            (Event::Edit { at, was: 5, now: 0, by: Some(7) }, vec![0, 0, 2, 6, 7, 144, 3, 5, 0, 1, 7]),
            (Event::Edit { at, was: 0, now: 5, by: None }, vec![0, 0, 2, 6, 7, 144, 3, 0, 5, 0]),
            (Event::Fall { from: at, to, block: 8 }, vec![1, 0, 2, 6, 7, 144, 3, 0, 2, 6, 7, 142, 3, 8]),
            (Event::Worn { item: 300, by: 7 }, vec![2, 172, 2, 7]),
            (Event::Taken { at, row: 12, by: 7 }, vec![3, 0, 2, 6, 7, 144, 3, 12, 7]),
            (Event::Craft { recipe: "cord".into(), n: 2, by: 7 }, vec![4, 4, b'c', b'o', b'r', b'd', 2, 7]),
            (Event::Fire { at, on: true }, vec![5, 0, 2, 6, 7, 144, 3, 1]),
            (Event::Died { by: 7 }, vec![6, 7]),
            (Event::Laid { at, by: 7 }, vec![7, 0, 2, 6, 7, 144, 3, 7]),
            (Event::Boil { at, kind: 0 }, vec![8, 0, 2, 6, 7, 144, 3, 0]),
            (Event::Erupt { at }, vec![9, 0, 2, 6, 7, 144, 3]),
            (Event::Jet { by: 7 }, vec![14, 7]),
            (Event::Hook { at, by: 7 }, vec![15, 0, 2, 6, 7, 144, 3, 7]),
            (Event::Burst { at }, vec![16, 0, 2, 6, 7, 144, 3]),
            (Event::Cable { at, melted: true }, vec![17, 0, 2, 6, 7, 144, 3, 1]),
            (Event::Strike { at, from: [0.0; 3] }, [vec![18, 0, 2, 6, 7, 144, 3], vec![0; 12]].concat()),
            (Event::Shot { at, dir: [0.0; 3] }, [vec![19, 0, 2, 6, 7, 144, 3], vec![0; 12]].concat()),
            (Event::Aboard { ship: 9, at: [1, -1, 0] }, vec![21, 9, 2, 1, 0]),
            (Event::Killed { id: 9, kind: 1, at, pos: [0.0; 3], fwd: [0.0; 3] }, [vec![12, 9, 1, 0, 2, 6, 7, 144, 3], vec![0; 36]].concat()),
        ];
        for (e, want) in cases {
            assert_eq!(bytes(e.clone()), want, "{e:?}");
            assert_eq!(postcard::from_bytes::<Event>(&want).unwrap(), e);
        }
        // the message's tag, 25, after Fires (22) and Marks (24): moved on from 20, 21, 22 as variants were since
        // put before them (2026-11-28); a new variant goes last
        let m = crate::net::ToClient::Events(vec![Event::Died { by: 7 }]);
        assert_eq!(postcard::to_stdvec(&m).unwrap(), vec![25, 1, 6, 7]);
        assert_eq!(postcard::to_stdvec(&crate::net::ToClient::Fires(vec![])).unwrap(), vec![22, 0]);
        assert_eq!(postcard::to_stdvec(&crate::net::ToClient::Marks { death: None, home: None }).unwrap(), vec![24, 0, 0]);
    }
}
