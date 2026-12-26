//! A step of an item's plan laid out ([draft], the plan's "Lay out" in the map's Factory view): so many machines of one kind as a blueprint, with the chests,
//! funnels, belts and sorters that feed and empty them and the recipe set. Everything in it touches, so one cable to any of it powers it all, and nothing is
//! under the ground. The player holds it as a copied one, sets it down as ghosts, and fills the chests or runs their own belts to them.
use crate::blocks::BLOCKS;
use crate::blueprint::{self, Blueprint, Cell, Sets, SIDE};
use crate::cooling;
use crate::items::ITEMS;
use crate::megafactory::{funnels, machine, EAST, NORTH, SOUTH};
use crate::needs::Need;
use crate::power::{Kind, MACHINES};
use crate::recipes::{FurnaceDef, Work, RECIPES};
use glam::IVec3;

/// What one lane of a conveyor carries, things a minute: 2 m/s of them `belt::GAP` apart.
const LANE: f32 = 480.0;
/// More different things than a belt has lanes: each machine has a chest of its own, and there are at most `CHESTS` of those to fill.
const LANES: usize = 2;
const CHESTS: i32 = 16;

/// Whether work `w` in machines of kind `f` can be laid out: what runs by wire, wherever it stands and with nothing built round it (a vacuum pump pumps for
/// itself). Nor what mixes a bucket with two more things: which of them a belt may bring has no bound (`Furnace::wants_brought`).
fn lays(w: &Work, f: &FurnaceDef) -> bool {
    let wired = matches!(MACHINES.of(f.block).map(|r| r.kind), Some(Kind::Use { .. }));
    let alone = !cooling::needs_loop(f.block) && (cooling::pressure(f.block).is_none() || f.block == BLOCKS.id("vacuum pump"));
    let mixes = w.inputs().count() > LANES && crate::furnace::of_a_bucket(w);
    wired && alone && !mixes && w.air.is_empty() && !f.open && !f.generates && f.suns <= 0.0 && f.stands.is_none()
}

/// How many of the machines of `n` one line holds, at most the `wants` missing ones: as many as its belts can feed and empty, and as fit in a blueprint.
/// 0: this step can't be laid out.
pub fn holds(n: &Need, wants: u32) -> u32 {
    let Some((w, f)) = crate::needs::work(n).filter(|w| lays(w.0, w.1)) else { return 0 };
    let (_, _, size) = machine(placed(f));
    let times = w.a_minute(f.speed);
    let ins: Vec<u16> = w.inputs().map(|i| i.1).collect();
    let most = if ins.len() > LANES {
        CHESTS.min(SIDE / size.y)
    } else {
        let lanes = (LANES / ins.len()) as f32;
        let fed = ins.iter().map(|n| lanes * LANE / (times * *n as f32)).fold(f32::MAX, f32::min);
        // (what comes from the side goes onto the near lane alone)
        let emptied = LANE / (times * (w.outputs().map(|o| o.1).sum::<u16>() + w.leaves.is_some() as u16) as f32);
        ((SIDE - 5) / step(size)).min(fed.min(emptied).max(1.0) as i32)
    };
    wants.min(most as u32)
}

/// `n` machines of step `of` of a plan in a line, and all that feeds and empties them; None where it can't be (`holds`).
pub fn lay(of: &Need, n: u32) -> Option<Blueprint> {
    let n = holds(of, n);
    let (w, f) = crate::needs::work(of).filter(|_| n > 0)?;
    let ins = w.inputs().count();
    let mut line = Line { cells: Vec::new(), machine: placed(f), make: f.assembles.then(|| named(w)).flatten() };
    if ins > LANES { line.each(n as i32) } else { line.row(n as i32, ins) }
    let blocks: Vec<(IVec3, u16)> = line.cells.iter().map(|c| (IVec3::from(c.at.map(|v| v as i32)), c.block)).collect();
    line.cells.extend(funnels(&blocks).into_iter().map(|(at, block)| Cell { at: at.as_i16vec3().to_array(), block, sets: None }));
    let name = ITEMS.name(of.item);
    let made = format!("{}{} x {n}", name[..1].to_uppercase(), &name[1..]);
    Some(Blueprint::of(&blueprint::named(&made), line.cells, Vec::new()))
}

/// The block machine `f` is put down as: of a multiblock its interface.
fn placed(f: &FurnaceDef) -> u16 {
    crate::multiblocks::formed(f.block).map_or(f.block, |p| p.cells[0].1[0].placed(0))
}

/// The recipe an assembler is set to for work `w`.
fn named(w: &Work) -> Option<String> {
    RECIPES.assembly.iter().find(|(_, v)| v.iter().any(|x| std::ptr::eq(x, w))).map(|(n, _)| n.clone())
}

/// From one machine of a row to the next: a small one leaves room to walk between.
fn step(size: IVec3) -> i32 {
    size.x + (size.x == 1) as i32
}

struct Line {
    cells: Vec<Cell>,
    machine: u16,
    make: Option<String>,
}

impl Line {
    fn put(&mut self, x: i32, y: i32, block: u16) {
        self.cells.push(Cell { at: [x as i16, y as i16, 0], block, sets: None });
    }

    fn belt(&mut self, x: i32, y: i32, way: usize) {
        self.put(x, y, BLOCKS.id(["conveyor", "conveyor 1", "conveyor 2", "conveyor 3"][way]));
    }

    /// A machine with its lowest corner at `x`, `y`; where its heart is.
    fn stand(&mut self, x: i32, y: i32) -> IVec3 {
        let (cells, heart, _) = machine(self.machine);
        for (d, block) in cells {
            let make = self.make.clone().filter(|_| d == heart);
            let sets = make.map(|m| Box::new(Sets { make: Some(m), ..Sets::default() }));
            self.cells.push(Cell { at: [(x + d.x) as i16, (y + d.y) as i16, d.z as i16], block, sets });
        }
        heart + IVec3::new(x, y, 0)
    }

    /// `n` machines along one belt, a sorter before each, and behind them a belt that takes what they make to a chest. Of two things each has a chest and
    /// a lane of its own.
    fn row(&mut self, n: i32, ins: usize) {
        let (_, _, size) = machine(self.machine);
        let (step, chest) = (step(size), BLOCKS.id("chest"));
        let y = if ins == 2 { 2 } else { 0 };
        if ins == 2 {
            for (at, belt, way) in [(0, 1, NORTH), (4, 3, SOUTH)] {
                self.put(1, at, chest);
                self.belt(1, belt, way);
            }
        } else {
            self.put(0, y, chest);
        }
        (1..3).for_each(|x| self.belt(x, y, EAST));
        let out = y + size.y + 2;
        for k in 0..n {
            let x = 3 + k * step;
            self.stand(x, y + 1);
            self.put(x, y, BLOCKS.id("sorter"));
            (1..step).for_each(|dx| self.belt(x + dx, y, EAST));
            self.belt(x, out - 1, NORTH);
            (0..step).for_each(|dx| self.belt(x + dx, out, EAST));
        }
        self.put(3 + n * step, out, chest);
    }

    /// `n` machines side by side, each with a chest of all it takes before it and one for what it makes behind.
    fn each(&mut self, n: i32) {
        let (_, _, size) = machine(self.machine);
        let chest = BLOCKS.id("chest");
        for k in 0..n {
            let y = self.stand(2, k * size.y).y;
            self.put(0, y, chest);
            self.belt(1, y, EAST);
            self.belt(2 + size.x, y, EAST);
            self.put(3 + size.x, y, chest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::needs::{needs, Maker};
    use std::collections::{HashMap, HashSet};

    fn plan(n: &str) -> Vec<Need> {
        needs(ITEMS.named(n).unwrap(), &HashMap::<u16, Maker>::new(), &["electric furnace", "industrial assembler", "induction furnace", "hydraulic press"].map(|n| BLOCKS.id(n)).into_iter().collect::<HashSet<_>>())
    }

    /// Every step of every plan that can be laid out is a blueprint a hand can hold, no two things in one cell, no more machines than asked for.
    #[test]
    fn every_line_is_a_sound_blueprint() {
        let (mut seen, mut can) = (HashSet::new(), 0);
        for n in ["carrier rocket", "survey satellite", "fusion ship engine interface", "compute box", "titanium ingot", "space elevator interface", "chip", "propellant canister"] {
            let plan = plan(n);
            for of in plan.iter().filter(|r| r.busy > 0.0 && seen.insert((r.item, r.machine))) {
                for wants in [1, 5, 1000] {
                    let n = holds(of, wants);
                    let Some(b) = lay(of, wants) else { assert_eq!(n, 0); continue };
                    let who = format!("{} by {n} x {}", ITEMS.name(of.item), BLOCKS.get(of.machine).unwrap().name);
                    assert!(b.sound(), "{who}: {:?}", b.size());
                    assert!((1..=wants).contains(&n), "{who}");
                    let heart = placed(RECIPES.furnace(of.machine).unwrap());
                    assert_eq!(b.cells.iter().filter(|c| c.block == heart).count() as u32, n, "{who}");
                    can += 1;
                }
            }
        }
        assert!(can > 150, "{can} lines of {} steps", seen.len());
    }

    /// What needs more than a cable is not offered: the sun, a pump, a clean room, water to cool it, air of one kind, a hand.
    #[test]
    fn what_a_cable_alone_does_not_run_is_not_laid_out() {
        let mut seen = HashSet::new();
        for f in &RECIPES.furnaces {
            for i in 0..=u16::MAX {
                let Some(row) = ITEMS.known(i).then(|| needs(i, &HashMap::from([(i, Maker { machine: f.block, used: Vec::new(), n: 1 })]), &HashSet::new())[0]) else { continue };
                if row.machine == f.block && row.busy > 0.0 && holds(&row, 3) == 0 {
                    seen.insert(BLOCKS.get(f.block).unwrap().name.as_str());
                }
            }
        }
        for m in ["chip fab", "crystal puller", "arc furnace", "helium extractor", "sabatier reactor", "bloomery"] {
            assert!(seen.contains(m), "{m} is not among {seen:?}");
        }
        assert!(!seen.contains("electric furnace") && !seen.contains("vacuum pump") && !seen.contains("electrolyser"), "{seen:?}");
    }
}
