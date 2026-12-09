//! Pipes (ADR 0418; `docs/design/networks.md` "Pipes"): counted water in pipe blocks on the water's own scheme
//! (`liquid.rs`, ADR 0020), every pipe block a node (`prototypes/pipe-links`, the cells way). A node holds units of
//! water; its head is its height and its fill, rising steeply once it is over full (the water's stiffness `K`). Each
//! half-link to a pipe on a face holds a speed that is never negative; every flow is taken from the old state and
//! then moved, one scaling a node so none goes under zero. Integers only and the cells sorted: the same cells in any
//! order give the same steps, and no unit is made or lost. A pressure tank is a node too (ADR 0421): a block of
//! water a block high, joined to its neighbours through a pipe's bore.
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
    /// Whether each cell is a tank rather than a pipe.
    tank: Vec<bool>,
    head: Vec<i64>,
    /// Cell a's half-links are `links[first[a]..first[a + 1]]`.
    first: Vec<u32>,
    links: Vec<Link>,
    at: HashMap<Block, usize>,
}

/// Units in a full pressure tank: a block of water, standing a block high.
pub const TANK: i64 = U;

/// The head of `w` units in the pipe or tank at `b`: its height and its fill, units (`U` a block).
fn head(b: Block, w: i64, tank: bool) -> i64 {
    let (full, h) = if tank { (TANK, U) } else { (FULL, BORE_H) };
    b.pos.z as i64 * U + if w <= full { w * h / full } else { h + (w - full) * K * U / full }
}

impl Pipes {
    /// The pipes and tanks at `cells`, each holding its units and whether it is a tank (each cell once); a cell joins those on
    /// its six faces, a tank through a pipe's bore on each.
    pub fn new(cells: &[(Block, i64, bool)]) -> Pipes {
        let mut cells = cells.to_vec();
        cells.sort_unstable_by_key(|(b, ..)| (b.body, b.face, b.pos.to_array()));
        let at: HashMap<Block, usize> = cells.iter().enumerate().map(|(k, c)| (c.0, k)).collect();
        let (mut first, mut links) = (vec![0u32], Vec::new());
        for (b, ..) in &cells {
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                if let Some(&j) = at.get(&Block { pos: b.pos + d, ..*b }) {
                    links.push(Link { to: j as u32, v: 0, frac: 0, out: 0 });
                }
            }
            first.push(links.len() as u32);
        }
        let head = cells.iter().map(|c| head(c.0, c.1, c.2)).collect();
        Pipes { water: cells.iter().map(|c| c.1).collect(), tank: cells.iter().map(|c| c.2).collect(), cells: cells.into_iter().map(|c| c.0).collect(), head, first, links, at }
    }

    /// One step of 1/60 s.
    pub fn step(&mut self) {
        for (((h, b), w), t) in self.head.iter_mut().zip(&self.cells).zip(&self.water).zip(&self.tank) {
            *h = head(*b, *w, *t);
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

    /// The head of the pipe or tank at `b` now, units (`U` a block over the body's layer 0).
    pub fn head(&self, b: Block) -> Option<i64> {
        self.at.get(&b).map(|&k| head(b, self.water[k], self.tank[k]))
    }

    /// The units the pipe or tank at `b` holds full (`FULL` or `TANK`); None where there is none.
    pub fn full(&self, b: Block) -> Option<i64> {
        self.at.get(&b).map(|&k| if self.tank[k] { TANK } else { FULL })
    }

    /// The units the pipe or tank at `b` takes before its head reaches `top` (0 at or past it); None where there is none. A
    /// unit over full is a sixteenth of a block of head in a pipe, so a feed tops up to its head rather than pour a dose past it.
    pub fn room(&self, b: Block, top: i64) -> Option<i64> {
        let &k = self.at.get(&b)?;
        let (full, h) = if self.tank[k] { (TANK, U) } else { (FULL, BORE_H) };
        let f = top - b.pos.z as i64 * U;
        let w = if f <= h { f * full / h } else { full + (f - h) * full / (K * U) };
        Some((w - self.water[k]).max(0))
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
                cells.push((at(x, (x * z) % 3, z), (x as i64 * 97 + z as i64 * 31) % (3 * FULL), false));
            }
        }
        cells.push((at(0, 0, -1), 5 * FULL, false));
        // (and a tank three times over full beside it)
        cells.push((at(1, 0, -1), 3 * TANK, true));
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
        let cells: Vec<(Block, i64, bool)> = (0..10).map(|x| (at(x, 0, 3), if x == 0 { 10 * FULL } else { 0 }, false)).collect();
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
            let mut p = Pipes::new(&(0..tall).map(|z| (at(0, 0, z), 0, false)).collect::<Vec<_>>());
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

    /// Two tanks on a level, one full, a pipe between: they level out, the same in each, and no unit is made or lost.
    #[test]
    fn two_tanks_level_out() {
        let (a, b) = (at(0, 0, 3), at(2, 0, 3));
        let mut p = Pipes::new(&[(a, TANK, true), (at(1, 0, 3), 0, false), (b, 0, true)]);
        for _ in 0..60 * 120 {
            p.step();
            assert_eq!(p.held(), TANK);
        }
        let (wa, wb) = (p.units(a).unwrap(), p.units(b).unwrap());
        assert!((wa - wb).abs() <= 16 && wb > TANK / 2 - FULL, "{wa} and {wb} of {TANK}");
    }

    /// A tank two blocks over another, joined by pipes, drains into the lower one.
    #[test]
    fn a_high_tank_drains_into_a_low_one() {
        let (high, low) = (at(0, 0, 5), at(2, 0, 3));
        let mut p = Pipes::new(&[(high, TANK, true), (at(1, 0, 5), 0, false), (at(1, 0, 4), 0, false), (at(1, 0, 3), 0, false), (low, 0, true)]);
        for _ in 0..60 * 120 {
            p.step();
        }
        let (wh, wl) = (p.units(high).unwrap(), p.units(low).unwrap());
        assert!(wh < FULL && wl > TANK - 3 * FULL, "high {wh}, low {wl} of {TANK}");
        assert_eq!(p.held(), TANK);
    }

    /// A tank's room at a head: a block of head a block of water, then as stiff as a pipe's over full.
    #[test]
    fn a_tanks_room_at_a_head() {
        let b = at(0, 0, 2);
        let p = Pipes::new(&[(b, U / 4, true)]);
        assert_eq!(p.full(b), Some(TANK));
        assert_eq!(p.room(b, 2 * U), Some(0));
        assert_eq!(p.room(b, 2 * U + U / 2), Some(U / 4));
        assert_eq!(p.room(b, 3 * U + K * U), Some(2 * TANK - U / 4));
    }

    /// The same cells given in another order step to the same water.
    #[test]
    fn the_order_of_the_cells_does_not_matter() {
        // (cell 5 a tank)
        let cells: Vec<(Block, i64, bool)> = (0..12).map(|k| (at(k % 4, k / 4, k / 8), (k as i64 * 53) % (2 * FULL), k == 5)).collect();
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
