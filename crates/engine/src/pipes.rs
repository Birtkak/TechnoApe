//! Pipes (ADR 0418; `docs/design/networks.md` "Pipes"): counted water in pipe blocks on the water's own scheme
//! (`liquid.rs`, ADR 0020), every pipe block a node (`prototypes/pipe-links`, the cells way). A node holds units of
//! water; its head is its height and its fill, rising steeply once it is over full (the water's stiffness `K`). Each
//! half-link to a pipe on a face holds a speed that is never negative; every flow is taken from the old state and
//! then moved, one scaling a node so none goes under zero. Integers only and the cells sorted: the same cells in any
//! order give the same steps, and no unit is made or lost.
use crate::liquid::{CG, K, U, UB, VF, VMAX, VSTOP};
use crate::world::Block;
use glam::IVec3;
use std::collections::HashMap;

/// Units in a full block of pipe: its bore a quarter block high and wide, a sixteenth of a block's face.
pub const FULL: i64 = U / 16;
/// The head of a full pipe over its own floor, units.
const BORE_H: i64 = U / 4;
/// A link loses 1/2^DRAG of its speed a step: a narrow bore drags its water far more than open water does (`FRICTION`,
/// 9). At the water's own a column fed at 10 blocks of head rang up past 11 (a ram) and held it there.
const DRAG: u32 = 4;

struct Link {
    to: u32,
    v: i32,
    frac: i32,
    out: i32,
}

/// The pipes of a world and the water in them.
#[derive(Default)]
pub struct Pipes {
    cells: Vec<Block>,
    water: Vec<i64>,
    head: Vec<i64>,
    /// Cell a's half-links are `links[first[a]..first[a + 1]]`.
    first: Vec<u32>,
    links: Vec<Link>,
    at: HashMap<Block, usize>,
}

/// The head of `w` units in the pipe at `b`: its height and its fill, units (`U` a block).
fn head(b: Block, w: i64) -> i64 {
    b.pos.z as i64 * U + if w <= FULL { w * BORE_H / FULL } else { BORE_H + (w - FULL) * K * U / FULL }
}

impl Pipes {
    /// The pipes at `cells`, each holding its units (each cell once); a pipe joins those on its six faces.
    pub fn new(cells: &[(Block, i64)]) -> Pipes {
        let mut cells = cells.to_vec();
        cells.sort_unstable_by_key(|(b, _)| (b.body, b.face, b.pos.to_array()));
        let at: HashMap<Block, usize> = cells.iter().enumerate().map(|(k, c)| (c.0, k)).collect();
        let (mut first, mut links) = (vec![0u32], Vec::new());
        for (b, _) in &cells {
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                if let Some(&j) = at.get(&Block { pos: b.pos + d, ..*b }) {
                    links.push(Link { to: j as u32, v: 0, frac: 0, out: 0 });
                }
            }
            first.push(links.len() as u32);
        }
        let head = cells.iter().map(|c| head(c.0, c.1)).collect();
        Pipes { water: cells.iter().map(|c| c.1).collect(), cells: cells.into_iter().map(|c| c.0).collect(), head, first, links, at }
    }

    /// One step of 1/60 s.
    pub fn step(&mut self) {
        for ((h, b), w) in self.head.iter_mut().zip(&self.cells).zip(&self.water) {
            *h = head(*b, *w);
        }
        // every flow from the old state
        for a in 0..self.cells.len() {
            let (ha, wa) = (self.head[a], self.water[a]);
            let mine = &mut self.links[self.first[a] as usize..self.first[a + 1] as usize];
            let mut total = 0i64;
            for l in mine.iter_mut() {
                let mut v = l.v as i64 + (((ha - self.head[l.to as usize]) * CG) >> UB);
                v -= (v >> DRAG).max(1);
                v = if v < VSTOP { 0 } else { v.min(VMAX) };
                let flow = v * FULL + l.frac as i64;
                (l.v, l.out, l.frac) = (v as i32, (flow >> VF) as i32, (flow & ((1 << VF) - 1)) as i32);
                total += l.out as i64;
            }
            if total > wa {
                for l in mine.iter_mut() {
                    l.out = (l.out as i64 * wa / total) as i32;
                }
            }
        }
        // then moved
        for a in 0..self.cells.len() {
            for l in &self.links[self.first[a] as usize..self.first[a + 1] as usize] {
                self.water[a] -= l.out as i64;
                self.water[l.to as usize] += l.out as i64;
            }
        }
    }

    /// The units the pipe at `b` holds; None where there is none.
    pub fn units(&self, b: Block) -> Option<i64> {
        self.at.get(&b).map(|&k| self.water[k])
    }

    /// The head of the pipe at `b` now, units (`U` a block over the body's layer 0).
    pub fn head(&self, b: Block) -> Option<i64> {
        self.at.get(&b).map(|&k| head(b, self.water[k]))
    }

    /// The units the pipe at `b` takes before its head reaches `top` (0 at or past it); None where there is none. A unit over
    /// full is a sixteenth of a block of head, so a feed tops up to its head rather than pour a dose past it.
    pub fn room(&self, b: Block, top: i64) -> Option<i64> {
        let f = top - b.pos.z as i64 * U;
        let w = if f <= BORE_H { f * FULL / BORE_H } else { FULL + (f - BORE_H) * FULL / (K * U) };
        self.units(b).map(|u| (w - u).max(0))
    }

    /// `units` put into the pipe at `b` (taken out, below 0); false where there is none.
    pub fn add(&mut self, b: Block, units: i64) -> bool {
        let Some(&k) = self.at.get(&b) else { return false };
        self.water[k] += units;
        true
    }

    /// Every pipe and the units it holds, in their order.
    pub fn cells(&self) -> impl Iterator<Item = (Block, i64)> + '_ {
        self.cells.iter().copied().zip(self.water.iter().copied())
    }

    /// The units all the pipes hold.
    pub fn held(&self) -> i64 {
        self.water.iter().sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32, z: i32) -> Block {
        Block { body: 0, face: 0, pos: IVec3::new(x, y, z) }
    }

    /// A tangle of pipes, some over full, steps thousands of times: no unit made or lost, no pipe under empty.
    #[test]
    fn no_unit_is_made_or_lost() {
        let mut cells = Vec::new();
        for x in 0..6 {
            for z in 0..4 {
                cells.push((at(x, (x * z) % 3, z), (x as i64 * 97 + z as i64 * 31) % (3 * FULL)));
            }
        }
        cells.push((at(0, 0, -1), 5 * FULL));
        let mut p = Pipes::new(&cells);
        let before = p.held();
        let mut moved = false;
        for _ in 0..5000 {
            let was: Vec<i64> = p.cells().map(|c| c.1).collect();
            p.step();
            moved |= p.cells().zip(&was).any(|(c, w)| c.1 != *w);
            assert_eq!(p.held(), before);
            assert!(p.cells().all(|c| c.1 >= 0));
        }
        assert!(moved, "the water moved");
    }

    /// Water put in one end of a level line of ten arrives at the other.
    #[test]
    fn water_runs_along_a_level_line() {
        let cells: Vec<(Block, i64)> = (0..10).map(|x| (at(x, 0, 3), if x == 0 { 10 * FULL } else { 0 })).collect();
        let mut p = Pipes::new(&cells);
        for _ in 0..60 * 30 {
            p.step();
        }
        let far = p.units(at(9, 0, 3)).unwrap();
        assert!(far > FULL / 2, "{far} of {FULL} at the far end");
    }

    /// A column fed at its foot while its head is under 10 blocks: one 8 tall fills its top, one 12 tall never does.
    #[test]
    fn ten_blocks_of_head_lift_water_eight_blocks_not_twelve() {
        for (tall, fills) in [(8, true), (12, false)] {
            let mut p = Pipes::new(&(0..tall).map(|z| (at(0, 0, z), 0)).collect::<Vec<_>>());
            let (foot, top) = (at(0, 0, 0), at(0, 0, tall - 1));
            for _ in 0..60 * 60 {
                let dose = p.room(foot, 10 * U).unwrap().min(FULL / 8);
                p.add(foot, dose);
                p.step();
            }
            let got = p.units(top).unwrap();
            assert_eq!(got >= FULL, fills, "{tall} tall: its top holds {got} of {FULL}");
            assert!(fills || got == 0, "{got}");
        }
    }

    /// The same cells given in another order step to the same water.
    #[test]
    fn the_order_of_the_cells_does_not_matter() {
        let cells: Vec<(Block, i64)> = (0..12).map(|k| (at(k % 4, k / 4, k / 8), (k as i64 * 53) % (2 * FULL))).collect();
        let mut back = cells.clone();
        back.reverse();
        back.swap(2, 7);
        let (mut a, mut b) = (Pipes::new(&cells), Pipes::new(&back));
        let moved = a.cells().collect::<Vec<_>>();
        for _ in 0..600 {
            a.step();
            b.step();
        }
        assert_ne!(a.cells().collect::<Vec<_>>(), moved, "the water moved");
        assert_eq!(a.cells().collect::<Vec<_>>(), b.cells().collect::<Vec<_>>());
    }
}
