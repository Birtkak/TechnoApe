//! Whether a ship can stand on the ground under it (ADR 0614; the developer, 2026-12-23): how high each column stands, trees and what is built on it
//! with it, and what that makes of the place a ship's footprint covers. Plain sums on the world, for the pilot's landing view and the map alike.
use crate::blocks::BLOCKS;
use crate::world::{Block, World};
use glam::{DVec3, IVec3};

/// The most a footprint's ground may rise and fall for a landing to be even, layers.
pub const EVEN: i32 = 2;
/// How far over the ground a column is looked down from, layers: over any tree and most of what is built, and how far down into a pit.
const OVER: i32 = 48;
const PIT: i32 = 32;

/// What a column has at its top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Top {
    /// The first free layer over it: over the water's surface where it is water.
    pub z: i32,
    pub water: bool,
}

/// What a place is to a ship that comes down on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Even,
    /// Its ground rises and falls by this many layers.
    Uneven(i32),
    /// Water under some of it: a ship floats there, but stands on nothing.
    Water,
}

/// The top of the column that holds world point `p`, seen from no higher than `p`: under a roof the ship is under too.
pub fn top(world: &World, p: DVec3) -> Top {
    let b = world.block_at(p);
    let ground = world.bodies[b.body as usize].first_air(world.column_height(b));
    let from = b.pos.z.min(ground + OVER);
    let at = |z: i32| Block { pos: IVec3::new(b.pos.x, b.pos.y, z), ..b };
    let z = (ground - PIT..from).rev().find(|z| *z < 0 || BLOCKS.solid(world.block(at(*z)))).unwrap_or(ground - PIT - 1) + 1;
    match world.water_surface(world.block_centre(at(z))) {
        // (a radius: the layer it lies in is water's still)
        Some(r) => Top { z: world.bodies[b.body as usize].layer_of(r).ceil() as i32, water: true },
        None => Top { z, water: false },
    }
}

/// What `tops`, those under a ship's footprint, are to it.
pub fn spot(tops: impl IntoIterator<Item = Top>) -> Spot {
    let (mut lo, mut hi) = (i32::MAX, i32::MIN);
    for t in tops {
        if t.water {
            return Spot::Water;
        }
        (lo, hi) = (lo.min(t.z), hi.max(t.z));
    }
    if hi.saturating_sub(lo) > EVEN && hi > lo { Spot::Uneven(hi - lo) } else { Spot::Even }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A level floor is even, a wall on it or a pit in it is not, and from under a roof the floor is seen, not the roof.
    #[test]
    fn a_floor_is_even_until_something_stands_on_it() {
        let mut w = World::new(12288, 256, 1);
        let c = w.block_at(w.bodies[0].spawn_point());
        let g = w.bodies[0].first_air(w.column_height(c)) + 10;
        let at = |x: i32, y: i32, z: i32| Block { pos: IVec3::new(c.pos.x + x, c.pos.y + y, g + z), ..c };
        for x in -3..=3 {
            for y in -3..=3 {
                w.set_block(at(x, y, 0), BLOCKS.id("stone"));
            }
        }
        let look = |w: &World, up: i32| spot((-3..=3).flat_map(|x| (-3..=3).map(move |y| (x, y))).map(|(x, y)| top(w, w.block_centre(at(x, y, up)))));
        assert_eq!(top(&w, w.block_centre(at(0, 0, 20))), Top { z: g + 1, water: false });
        assert_eq!(look(&w, 20), Spot::Even);
        for z in 1..=5 {
            w.set_block(at(1, 1, z), BLOCKS.id("stone"));
        }
        assert_eq!(look(&w, 20), Spot::Uneven(5));
        // (a torch is no wall)
        w.set_block(at(1, 2, 1), BLOCKS.id("torch"));
        assert_eq!(look(&w, 20), Spot::Uneven(5));
        w.set_block(at(0, 0, 12), BLOCKS.id("stone"));
        assert_eq!(top(&w, w.block_centre(at(0, 0, 9))).z, g + 1, "under the roof");
        assert_eq!(top(&w, w.block_centre(at(0, 0, 20))).z, g + 13);
    }
}
