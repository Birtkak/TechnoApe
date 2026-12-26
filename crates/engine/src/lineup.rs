//! A step of an item's plan laid out ([draft], the plan's "Lay out" in the map's Factory view): so many machines of one kind as a blueprint, with the chests,
//! funnels, belts and sorters that feed and empty them and the recipe set. Everything in it touches, so one cable to any of it powers it all, and nothing is
//! under the ground. The player holds it as a copied one, sets it down as ghosts, and fills the chests or runs their own belts to them.
use crate::blocks::BLOCKS;
use crate::blueprint::{self, Blueprint, Cell, Sets, SIDE};
use crate::cooling;
use crate::items::ITEMS;
use crate::megafactory::{funnels, machine, EAST, NORTH, SOUTH, WEST};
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

/// Step `k` of `plan` and those before it that are missing too, the first to work first, each with its machines: what one line gives, the next takes. `missing`:
/// how many more machines a step wants. Of two things missing the one more machines make, the first of two alike; the other is brought. What gives a second thing beside its own
/// ends the chain: that would stop the next line's belt.
pub fn chain(plan: &[Need], k: usize, missing: impl Fn(&Need) -> u32) -> Vec<(Need, u32)> {
    let mut steps = Vec::new();
    let Some(mut at) = plan.get(k).copied() else { return steps };
    let mut n = holds(&at, missing(&at));
    let mut deep = 0;
    while n > 0 {
        steps.push((at, n));
        let Some((w, f)) = crate::needs::work(&at).filter(|w| w.0.inputs().count() <= LANES) else { break };
        deep += depth(f);
        // (as many as keep this line at work, not the whole plan's)
        let before = w.inputs().filter_map(|(item, each)| {
            let of = plan.iter().find(|r| r.item == item)?;
            let (v, by) = crate::needs::work(of).filter(|v| v.0.inputs().count() <= LANES && v.0.also.is_empty() && v.0.leaves.is_none() && v.0.out.0 == item)?;
            let wants = up(n as f32 * w.a_minute(f.speed) * each as f32 / (v.a_minute(by.speed) * v.out.1 as f32));
            // (some of them stand, and what they make has no way into this line: a chest for it then)
            let missing = missing(of);
            let n = if of.have > 0 && missing < wants { 0 } else { holds(of, wants.min(missing)) };
            (n > 0 && deep + depth(by) < SIDE).then_some((*of, n))
        });
        let Some(next) = before.min_by_key(|b| std::cmp::Reverse(b.1)) else { break };
        (at, n) = next;
    }
    steps.reverse();
    // (a line has no more machines than the one before it feeds, by one lane, nor that one more than it needs)
    for k in 1..steps.len() {
        let (gives, takes) = handed(&steps[k - 1].0, &steps[k].0);
        steps[k].1 = steps[k].1.min(up((gives * steps[k - 1].1 as f32).min(LANE) / takes));
    }
    for k in (1..steps.len()).rev() {
        let (gives, takes) = handed(&steps[k - 1].0, &steps[k].0);
        steps[k - 1].1 = steps[k - 1].1.min(up(takes * steps[k].1 as f32 / gives));
    }
    steps
}

/// So many whole machines, at least one (a hair over a whole number is that number).
fn up(n: f32) -> u32 {
    ((n - 1e-3).ceil() as u32).max(1)
}

/// How much one machine of step `of` gives a minute, and how much of that one of step `to` takes.
fn handed(of: &Need, to: &Need) -> (f32, f32) {
    let (Some((v, by)), Some((w, f))) = (crate::needs::work(of), crate::needs::work(to)) else { return (1.0, 1.0) };
    let each = w.inputs().find(|i| i.0 == of.item).map_or(1, |i| i.1);
    (v.a_minute(by.speed) * v.out.1 as f32, w.a_minute(f.speed) * each as f32)
}

/// How far a line of machines `f` reaches from the one before it, cells, at most.
fn depth(f: &FurnaceDef) -> i32 {
    machine(placed(f)).2.y.max(2) + 4
}

/// What the chests of `steps` (`chain`) are to be filled with, from the first line on.
pub fn brought(steps: &[(Need, u32)]) -> Vec<u16> {
    let ins = |k: usize| crate::needs::work(&steps[k].0).into_iter().flat_map(|w| w.0.inputs()).map(|i| i.0);
    (0..steps.len()).flat_map(|k| ins(k).filter(move |i| k == 0 || steps[k - 1].0.item != *i)).collect()
}

/// `n` machines of step `of` of a plan in a line, and all that feeds and empties them; None where it can't be (`holds`).
pub fn lay(of: &Need, n: u32) -> Option<Blueprint> {
    lay_all(&[(*of, holds(of, n))])
}

/// The lines of `steps` (`chain`) one behind the other, the belt that empties one feeding the next.
pub fn lay_all(steps: &[(Need, u32)]) -> Option<Blueprint> {
    let (of, n) = *steps.last()?;
    let mut line = Line { cells: Vec::new(), machine: 0, make: None };
    let mut y = 0;
    for (k, (of, n)) in steps.iter().enumerate() {
        let (w, f) = crate::needs::work(of).filter(|_| *n > 0)?;
        let ins = w.inputs().count();
        (line.machine, line.make) = (placed(f), f.assembles.then(|| named(w)).flatten());
        if ins > LANES {
            line.each(*n as i32);
        } else {
            y = line.row(*n as i32, ins, y, k > 0, k + 1 < steps.len());
        }
    }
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
    /// a lane of its own. From `y0` on; `fed`: the line before brings one of its things there instead of a chest; `on`: the belt behind goes back to the
    /// start, for the next line, which begins at the `y` this gives.
    fn row(&mut self, n: i32, ins: usize, y0: i32, fed: bool, on: bool) -> i32 {
        let (_, _, size) = machine(self.machine);
        let (step, chest) = (step(size), BLOCKS.id("chest"));
        let y = y0 + if ins == 2 || fed { 2 } else { 0 };
        if ins == 2 {
            self.put(1, y + 2, chest);
            self.belt(1, y + 1, SOUTH);
        }
        if fed || ins == 2 {
            self.belt(1, y - 1, NORTH);
        }
        if !fed {
            self.put((ins == 2) as i32, y0, chest);
        }
        (1..3).for_each(|x| self.belt(x, y, EAST));
        // (clear of the second chest: that one would empty into the next line too)
        let out = y + if on && ins == 2 { size.y.max(2) } else { size.y } + 2;
        for k in 0..n {
            let x = 3 + k * step;
            self.stand(x, y + 1);
            self.put(x, y, BLOCKS.id("sorter"));
            (1..step).for_each(|dx| self.belt(x + dx, y, EAST));
            (y + size.y + 1..out).for_each(|y| self.belt(x, y, NORTH));
            (0..step).for_each(|dx| self.belt(x + dx, out, if on { WEST } else { EAST }));
        }
        if on {
            self.belt(2, out, WEST);
            self.belt(1, out, NORTH);
        } else {
            self.put(3 + n * step, out, chest);
        }
        out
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

    /// Every plan's missing steps in one: sound, one line feeding the next, ending in what was asked for; what there is already is not laid out again.
    #[test]
    fn a_chain_joins_the_steps_before() {
        let mut most = 0;
        for n in ["steel plate", "steel ingot", "copper wire", "carrier rocket", "compute box", "titanium ingot", "chip", "electric motor", "aluminium ingot", "circuit board", "duralumin billet", "boiler casing", "aluminium case", "pressure tank"] {
            let plan = plan(n);
            for k in 0..plan.len() {
                for rate in [1.0, 60.0, 480.0] {
                    let steps = chain(&plan, k, |r| r.count(rate));
                    let Some(b) = lay_all(&steps) else { assert!(steps.is_empty()); continue };
                    let who: Vec<_> = steps.iter().map(|s| (ITEMS.name(s.0.item), s.1)).collect();
                    assert!(b.sound(), "{who:?}: {:?}", b.size());
                    assert_eq!(steps.last().unwrap().0.item, plan[k].item);
                    assert!(steps.windows(2).all(|s| crate::needs::work(&s[1].0).unwrap().0.inputs().any(|i| i.0 == s[0].0.item)), "{who:?}");
                    let chests = b.cells.iter().filter(|c| c.block == BLOCKS.id("chest")).count();
                    assert!(steps.len() == 1 || chests == brought(&steps).len() + 1, "{who:?}: {chests}");
                    // (each chest at one belt: none empties into the line behind it too)
                    if steps.len() > 1 {
                        let f = b.cells.iter().filter(|c| BLOCKS.get(c.block).unwrap().name.starts_with("funnel")).count();
                        assert_eq!(f, chests, "{who:?}");
                    }
                    for s in steps.windows(2) {
                        let (gives, takes) = handed(&s[0].0, &s[1].0);
                        assert!((gives * s[0].1 as f32).min(LANE) > takes * (s[1].1 - 1) as f32, "{who:?}: machines that never work");
                    }
                    if steps.len() > most {
                        most = steps.len();
                        println!("{who:?} {:?} {:?}", b.size(), brought(&steps).iter().map(|i| ITEMS.name(*i)).collect::<Vec<_>>());
                    }
                }
            }
        }
        assert!(most >= 3, "{most}");
        let plan = plan("steel ingot");
        let iron = ITEMS.named("iron ingot").unwrap();
        let there = chain(&plan, 0, |r| if r.item == iron { 0 } else { r.count(60.0) });
        assert!(there.iter().all(|s| s.0.item != iron) && brought(&there).contains(&iron));
        // (some of the saws stand: the planks of all come in a chest, not from the one that is missing alone)
        let mut plan = self::plan("chest");
        let planks = ITEMS.named("planks").unwrap();
        let saws = plan.iter().find(|r| r.item == planks).unwrap().count(60.0);
        plan.iter_mut().filter(|r| r.item == planks).for_each(|r| r.have = saws - 1);
        let some = chain(&plan, 0, |r| r.count(60.0).saturating_sub(r.have));
        assert!(saws > 1 && brought(&some) == [planks], "{saws}");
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
