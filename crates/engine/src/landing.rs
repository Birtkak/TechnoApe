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
    /// The first free layer over it: over the liquid's surface where there is one.
    pub z: i32,
    /// Water, or another cold liquid (Titan's methane).
    pub water: bool,
    /// A liquid that burns what comes near (Io's lava lakes).
    pub lava: bool,
}

/// What a place is to a ship that comes down on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Even,
    /// Its ground rises and falls by this many layers.
    Uneven(i32),
    /// Water, or another cold liquid, under some of it: a ship floats there, but stands on nothing.
    Water,
    /// Lava under some of it.
    Lava,
}

/// The top of the column that holds world point `p`, seen from no higher than `p`: under a roof the ship is under too.
pub fn top(world: &World, p: DVec3) -> Top {
    let b = world.block_at(p);
    let ground = world.bodies[b.body as usize].first_air(world.column_height(b));
    let from = b.pos.z.min(ground + OVER);
    let at = |z: i32| Block { pos: IVec3::new(b.pos.x, b.pos.y, z), ..b };
    let z = (ground - PIT..from).rev().find(|z| *z < 0 || BLOCKS.solid(world.block(at(*z)))).unwrap_or(ground - PIT - 1) + 1;
    let p = world.block_centre(at(z));
    match world.fluid_surface(p) {
        // (a radius: the layer it lies in is the liquid's still)
        Some((r, _)) => {
            let lava = world.lava_at(p);
            Top { z: world.bodies[b.body as usize].layer_of(r).ceil() as i32, water: !lava, lava }
        }
        None => Top { z, water: false, lava: false },
    }
}

/// What the columns looked at so far make of a footprint: the first liquid among them, else the lowest and the highest.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    wet: Option<Spot>,
    span: Option<(i32, i32)>,
}

impl Seen {
    pub fn add(&mut self, t: Top) {
        if t.lava || t.water {
            self.wet = self.wet.or(Some(if t.lava { Spot::Lava } else { Spot::Water }));
        }
        let (lo, hi) = self.span.unwrap_or((t.z, t.z));
        self.span = Some((lo.min(t.z), hi.max(t.z)));
    }

    pub fn spot(&self) -> Spot {
        let rise = self.span.map_or(0, |(lo, hi)| hi - lo);
        self.wet.unwrap_or(if rise > EVEN { Spot::Uneven(rise) } else { Spot::Even })
    }
}

/// What `tops`, those under a ship's footprint, are to it.
pub fn spot(tops: impl IntoIterator<Item = Top>) -> Spot {
    let mut all = Seen::default();
    tops.into_iter().for_each(|t| all.add(t));
    all.spot()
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
        assert_eq!(top(&w, w.block_centre(at(0, 0, 20))), Top { z: g + 1, water: false, lava: false });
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

    /// What lies in Titan's seas is a liquid a ship floats on, and what fills Io's pits is lava: neither is the even ground of its bed.
    #[test]
    fn no_sea_of_methane_or_lava_is_even_ground() {
        for (name, what) in [("Titan", Spot::Water), ("Io", Spot::Lava)] {
            let n = 1536;
            let mut w = World::baked_lazy(n, crate::bodies::moon_columns(n), 5, 1.0, crate::world::GENERATION, true);
            let i = w.find(name).unwrap();
            let body = w.loader(i).unwrap()().unwrap();
            w.put(i, body);
            let b = w.bodies[i].clone();
            let over = |d: DVec3| b.centre + d * (b.radius + crate::world::AMP);
            let wet = (0..20_000).map(|k| {
                let (z, a) = (1.0 - k as f64 / 10_000.0, k as f64 * 2.399_963);
                DVec3::new((1.0 - z * z).sqrt() * a.cos(), (1.0 - z * z).sqrt() * a.sin(), z).normalize()
            }).filter(|d| w.fluid_surface(b.centre + *d * (b.height(*d) + 0.5)).is_some());
            let all: Vec<Spot> = wet.map(|d| spot([top(&w, over(d))])).collect();
            assert!(!all.is_empty() && all.iter().all(|s| *s == what), "{name}: {} places, not {what:?}: {:?}", all.len(), all.iter().find(|s| **s != what));
        }
    }
}
