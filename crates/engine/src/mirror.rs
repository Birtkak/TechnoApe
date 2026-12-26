//! Mirror building (ADR 0614; the developer, 2026-12-23): an upright plane through what a player builds, along its length; what goes down on one side
//! goes down on the other too, turned as a mirror shows it. The plane is told to the server, which places the second half (`Server::mirrored`).
use crate::blocks::BLOCKS;
use crate::edit::{Shape, TURNS};
use crate::robots::{has_turns, twin};
use crate::world::{Block, World};
use serde::{Deserialize, Serialize};

/// How far from where the plane was set it mirrors, blocks along each axis: the longest ship there and back.
pub const REACH: i32 = 64;

/// The plane: across the grid's axis `axis` (0 i, 1 j) through block `at`, or, `between`, through its side towards the next block that way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mirror {
    pub at: Block,
    pub axis: u8,
    pub between: bool,
}

impl Mirror {
    /// Along a look whose quarter turn is `turn` (`edit::look_turn`), through the middle of block `at`.
    pub fn along(at: Block, turn: usize) -> Mirror {
        Mirror { at, axis: 1 - (turn % 2) as u8, between: false }
    }

    /// Where `s` lies in the mirror; None: out of its reach, on another face, or its own other side.
    pub fn shape(&self, s: &Shape) -> Option<Shape> {
        let a = self.axis.min(1) as usize;
        let near = |p: glam::IVec3| p.checked_sub(self.at.pos).is_some_and(|d| d.max_element() <= REACH && d.min_element() >= -REACH);
        if (s.body, s.face) != (self.at.body, self.at.face) || !near(s.min) || !near(s.max) {
            return None;
        }
        let over = |x: i32| 2 * self.at.pos[a] + self.between as i32 - x;
        let mut m = *s;
        (m.min[a], m.max[a]) = (over(s.max[a]), over(s.min[a]));
        (m != *s).then_some(m)
    }

    /// Whether one at `pos` has left it behind: so far off that nothing within a hand's reach lies in it (the corner of its reach is some 120 m away,
    /// blocks being up to a tenth wider than a metre).
    pub fn left(&self, w: &World, pos: glam::DVec3) -> bool {
        self.at.body as usize >= w.bodies.len() || w.block_centre(self.at).distance(pos) > 2.5 * REACH as f64
    }

    /// Block `m` as the mirror shows it: the twin that faces the other way across the plane.
    pub fn block(&self, m: u16) -> u16 {
        let Some(d) = BLOCKS.get(m).filter(|_| has_turns(m)) else { return m };
        // (a rail goes by where its ends come out: a curve joins two of the grid's ways)
        if let Some(ends) = crate::rail::ends(m) {
            let over = ends.map(|e| if self.axis == 0 { e.with_x(-e.x) } else { e.with_y(-e.y) });
            let of = |e: [glam::IVec3; 2]| BLOCKS.placeable().find(|r| r.model == d.model && crate::rail::ends(r.id) == Some(e)).map(|r| r.id);
            return of(over).or_else(|| of([over[1], over[0]])).unwrap_or(m);
        }
        // (a corner of a hull lies between two of the grid's ways, so other twins change places)
        let t = match (d.diagonal, self.axis) {
            (true, 0) => (5 - d.turn) % 4,
            (true, _) => 3 - d.turn % 4,
            (false, a) if TURNS[d.turn as usize % 4][a.min(1) as usize] != 0 => (d.turn + 2) % 4,
            _ => d.turn,
        };
        twin(crate::edit::turned_of(m), m, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;

    /// Through a block the middle row stays itself and the rest changes sides; between two there is no middle; twice is back where it was.
    #[test]
    fn a_place_goes_to_the_other_side_and_back() {
        let b = |x, y, z| Block { body: 0, face: 2, pos: IVec3::new(x, y, z) };
        let m = Mirror::along(b(10, 20, 5), 0);
        assert_eq!(m.axis, 1, "a look along i mirrors across j");
        assert_eq!(m.shape(&Shape::one(b(13, 18, 9))), Some(Shape::one(b(13, 22, 9))));
        assert_eq!(m.shape(&Shape::one(b(13, 20, 9))), None, "on the plane");
        let half = Mirror { between: true, ..m };
        assert_eq!(half.shape(&Shape::one(b(10, 20, 5))), Some(Shape::one(b(10, 21, 5))));
        let wide = Shape::between(b(1, 14, 5), b(4, 17, 6)).unwrap();
        assert_eq!(m.shape(&wide), Shape::between(b(1, 23, 5), b(4, 26, 6)));
        assert_eq!(m.shape(&m.shape(&wide).unwrap()), Some(wide));
        assert_eq!(m.shape(&Shape::one(b(10, 20 + REACH + 1, 5))), None);
        assert_eq!(m.shape(&Shape::one(Block { face: 3, ..b(13, 18, 9) })), None);
        assert_eq!(m.shape(&Shape::one(b(i32::MIN, 18, 9))), None);
    }

    /// It is left behind only where nothing a hand reaches can lie in it.
    #[test]
    fn it_stays_as_far_as_it_works() {
        let w = World::new(256, 32, 1);
        let at = Block { body: 0, face: 2, pos: IVec3::new(128, 128, 20) };
        let (m, eye) = (Mirror::along(at, 0), w.block_centre(at));
        let up = (eye - w.bodies[0].centre).normalize();
        assert!(!m.left(&w, eye));
        assert!(!m.left(&w, eye + up * (REACH as f64 * 3f64.sqrt() * 1.1 + 8.0)));
        assert!(m.left(&w, eye + up * 165.0));
    }

    /// Every block with turned twins comes back as it was from the mirror twice; a slope and a side thruster look the other way across it and the same
    /// way along it; the corners of a hull, whose solid corner is towards -i and -j at turn 0, change places in pairs.
    #[test]
    fn a_block_is_turned_as_a_mirror_shows_it() {
        let at = Block { body: 0, face: 0, pos: IVec3::splat(9) };
        let (over_i, over_j) = (Mirror { at, axis: 0, between: false }, Mirror { at, axis: 1, between: false });
        for d in BLOCKS.placeable() {
            for m in [over_i, over_j] {
                assert_eq!(m.block(m.block(d.id)), d.id, "{}", d.name);
            }
        }
        let id = |n: &str| BLOCKS.id(n);
        for n in ["ship hull slope", "side thruster", "conveyor"] {
            assert_eq!([&over_i, &over_j].map(|m| m.block(id(n))), [id(&format!("{n} 2")), id(n)], "{n}");
            assert_eq!([&over_i, &over_j].map(|m| m.block(id(&format!("{n} 1")))), [id(&format!("{n} 1")), id(&format!("{n} 3"))], "{n}");
        }
        for n in ["ship hull edge", "ship hull corner", "dark ship hull edge"] {
            let t = |k: u8| if k == 0 { id(n) } else { id(&format!("{n} {k}")) };
            assert_eq!([0, 1, 2, 3].map(|k| over_i.block(t(k))), [t(1), t(0), t(3), t(2)], "{n}");
            assert_eq!([0, 1, 2, 3].map(|k| over_j.block(t(k))), [t(3), t(2), t(1), t(0)], "{n}");
        }
        assert_eq!(over_i.block(id("ship hull")), id("ship hull"));
        // a rail's ends come out where the mirror shows them
        for r in BLOCKS.placeable().filter_map(|d| Some((d.id, crate::rail::ends(d.id)?))) {
            let set = |e: [IVec3; 2]| std::collections::HashSet::from(e);
            assert_eq!(set(crate::rail::ends(over_i.block(r.0)).unwrap()), set(r.1.map(|e| e.with_x(-e.x))), "{}", BLOCKS.get(r.0).unwrap().name);
            assert_eq!(set(crate::rail::ends(over_j.block(r.0)).unwrap()), set(r.1.map(|e| e.with_y(-e.y))), "{}", BLOCKS.get(r.0).unwrap().name);
        }
    }
}
