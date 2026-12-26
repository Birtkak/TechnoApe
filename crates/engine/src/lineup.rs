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
use crate::stores;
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

/// Lines of one layout at most.
const LINES: usize = 24;

/// A step of a plan and its machines, and the missing steps that make what it takes: what their lines give, its line takes.
#[derive(Clone, Debug)]
pub struct Tree {
    pub of: Need,
    pub n: u32,
    /// The line before it, and with two made things the one that comes from behind.
    pub from: Vec<Tree>,
}

/// Step `k` of `plan` with all that is missing before it, as far back as fits in a blueprint, and that blueprint. `missing`: how many more machines a step wants.
/// What gives a second thing beside its own is no line's feeder: that would stop the next one's belt.
pub fn tree(plan: &[Need], k: usize, missing: impl Fn(&Need) -> u32) -> Option<(Tree, Blueprint)> {
    let of = plan.get(k)?;
    let n = holds(of, missing(of));
    let mut deep = if n > 0 { LINES } else { 0 };
    while deep > 0 {
        let mut lines = LINES;
        if let Some(mut t) = grown(plan, of, n, deep, &mut lines, &missing) {
            // (one that ends before that is the same however deep it may go)
            deep = deep.min(t.deep());
            t.settle();
            t.trim(t.n);
            if let Some(b) = t.lay().filter(Blueprint::sound) {
                return Some((t, b));
            }
        }
        deep -= 1;
    }
    None
}

/// `n` machines of step `of` with what feeds them, at most `deep` steps back; None with more than `lines` lines.
fn grown(plan: &[Need], of: &Need, n: u32, deep: usize, lines: &mut usize, missing: &dyn Fn(&Need) -> u32) -> Option<Tree> {
    *lines = lines.checked_sub(1)?;
    let mut t = Tree { of: *of, n, from: Vec::new() };
    let Some((w, _)) = crate::needs::work(of).filter(|w| deep > 1 && w.0.inputs().count() <= LANES) else { return Some(t) };
    for (item, _) in w.inputs() {
        let Some(before) = plan.iter().find(|r| r.item == item) else { continue };
        let hands = |v: &Work| v.inputs().count() <= LANES && v.also.is_empty() && v.leaves.is_none() && v.out.0 == item;
        if !crate::needs::work(before).is_some_and(|v| hands(v.0)) {
            continue;
        }
        // (as many as keep this line at work, not the whole plan's)
        let (gives, takes) = handed(before, of);
        let wants = up(n as f32 * takes / gives);
        // (some of them stand, and what they make has no way into this line: a chest for it then)
        let missing_ = missing(before);
        let n = if before.have > 0 && missing_ < wants { 0 } else { holds(before, wants.min(missing_)) };
        if n > 0 {
            t.from.push(grown(plan, before, n, deep - 1, lines, missing)?);
        }
    }
    // (the longer way comes in straight, the shorter one from behind)
    t.from.sort_by_key(|t| std::cmp::Reverse(t.lines()));
    Some(t)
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

impl Tree {
    pub fn lines(&self) -> usize {
        1 + self.from.iter().map(Tree::lines).sum::<usize>()
    }

    /// The steps of its longest way.
    fn deep(&self) -> usize {
        1 + self.from.iter().map(Tree::deep).max().unwrap_or(0)
    }

    /// No line has more machines than those before it feed, by one lane each.
    fn settle(&mut self) {
        for t in &mut self.from {
            t.settle();
            let (gives, takes) = handed(&t.of, &self.of);
            self.n = self.n.min(up((gives * t.n as f32).min(LANE) / takes));
        }
    }

    /// Down to `n` machines, and none before it that would have nothing to do.
    fn trim(&mut self, n: u32) {
        self.n = n;
        for t in &mut self.from {
            let (gives, takes) = handed(&t.of, &self.of);
            t.trim(t.n.min(up(takes * n as f32 / gives)));
        }
    }

    /// What its own line takes out of chests, and not from another line.
    fn own(&self) -> Vec<u16> {
        let ins = crate::needs::work(&self.of).into_iter().flat_map(|w| w.0.inputs()).map(|i| i.0);
        ins.filter(|i| self.from.iter().all(|t| t.of.item != *i)).collect()
    }

    /// What its chests are to be filled with, from the first line on. Each of a line's chests is named for it, unless it takes more than `LANES` things.
    pub fn brought(&self) -> Vec<u16> {
        let mut all = self.from.first().map_or(Vec::new(), Tree::brought);
        all.extend(self.own());
        all.extend(self.from.get(1).map_or(Vec::new(), Tree::brought));
        all
    }

    /// Its lines as a blueprint, no belt over another.
    fn lay(&self) -> Option<Blueprint> {
        let mut line = Line { cells: Vec::new(), machine: 0, make: None };
        line.tree(self, 0, true)?;
        let low = line.cells.iter().map(|c| c.at[0]).min()?;
        line.cells.iter_mut().for_each(|c| c.at[0] -= low);
        let blocks: Vec<(IVec3, u16)> = line.cells.iter().map(|c| (IVec3::from(c.at.map(|v| v as i32)), c.block)).collect();
        line.cells.extend(funnels(&blocks).into_iter().map(|(at, block)| Cell { at: at.as_i16vec3().to_array(), block, sets: None }));
        let name = ITEMS.name(self.of.item);
        let made = format!("{}{} x {}", name[..1].to_uppercase(), &name[1..], self.n);
        Some(Blueprint::of(&blueprint::named(&made), line.cells, Vec::new()))
    }
}

/// `n` machines of step `of` of a plan in a line, and all that feeds and empties them; None where it can't be (`holds`).
pub fn lay(of: &Need, n: u32) -> Option<Blueprint> {
    let n = holds(of, n);
    Tree { of: *of, n, from: Vec::new() }.lay().filter(|_| n > 0)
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

/// Where what a line makes goes: into a chest at its end, back west for the next line, or on east, round the lines behind it.
enum End {
    Chest,
    Back,
    Round,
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

    /// A chest with the name of what goes in it.
    fn chest(&mut self, x: i32, y: i32, item: u16) {
        let text = stores::letters(&stores::name(ITEMS.name(item)));
        self.cells.push(Cell { at: [x as i16, y as i16, 0], block: BLOCKS.id("chest"), sets: Some(Box::new(Sets { text, ..Sets::default() })) });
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

    /// The lines of `t` from `y0` on. What the last of them makes ends in a chest (`last`), or runs west along the row this gives, up to x = 2.
    /// With two lines before it the second stands behind it: what that one makes comes back down the west side, what this one makes goes round by the east.
    fn tree(&mut self, t: &Tree, y0: i32, last: bool) -> Option<i32> {
        let (w, f) = crate::needs::work(&t.of)?;
        let y1 = match t.from.first() {
            Some(before) => self.tree(before, y0, false)?,
            None => y0,
        };
        let ins = w.inputs().count();
        (self.machine, self.make) = (placed(f), f.assembles.then(|| named(w)).flatten());
        if ins > LANES {
            self.each(t.n as i32, t.of.item);
            return Some(0);
        }
        let Some(behind) = t.from.get(1) else { return Some(self.row(t, y1, if last { End::Chest } else { End::Back })) };
        let own = self.cells.len();
        let out = self.row(t, y1, if last { End::Chest } else { End::Round });
        let (of, y) = (self.cells.len(), y1 + 4);
        let top = self.tree(behind, out + 2, false)?;
        let wide = |c: &[Cell]| (c.iter().map(|c| c.at[0]).min().unwrap_or(0) as i32, c.iter().map(|c| c.at[0]).max().unwrap_or(0) as i32);
        // (a cell clear of the lines it goes round: what their last sorters let past would run onto it)
        let (west, east) = (wide(&self.cells[of..]).0.min(1) - 1, wide(&self.cells[own..]).1 + 2);
        (west + 1..2).for_each(|x| self.belt(x, top, WEST));
        (y + 1..=top).for_each(|y| self.belt(west, y, SOUTH));
        (west..1).for_each(|x| self.belt(x, y, EAST));
        self.belt(1, y, SOUTH);
        if last {
            return Some(top);
        }
        let from = 3 + t.n as i32 * step(machine(placed(f)).2);
        (from..east).for_each(|x| self.belt(x, out, EAST));
        (out..=top).for_each(|y| self.belt(east, y, NORTH));
        (2..=east).for_each(|x| self.belt(x, top + 1, WEST));
        Some(top + 1)
    }

    /// The machines of `t` along one belt from `y0` on, a sorter before each, and behind them a belt that takes what they make away (`end`): the row that one
    /// runs along. Of two things each has a lane of its own, and a chest, unless a line of `t.from` brings it: the first of those to `y0`, the second from behind.
    fn row(&mut self, t: &Tree, y0: i32, end: End) -> i32 {
        let (_, _, size) = machine(self.machine);
        let (n, step, own, fed) = (t.n as i32, step(size), t.own(), !t.from.is_empty());
        let ins = own.len() + t.from.len();
        let y = y0 + if ins == 2 || fed { 2 } else { 0 };
        if ins == 2 {
            if t.from.len() < 2 {
                self.chest(1, y + 2, own[own.len() - 1]);
            }
            self.belt(1, y + 1, SOUTH);
        }
        if fed || ins == 2 {
            self.belt(1, y - 1, NORTH);
        }
        if fed {
            self.belt(1, y0, NORTH);
        } else {
            self.chest((ins == 2) as i32, y0, own[0]);
        }
        (1..3).for_each(|x| self.belt(x, y, EAST));
        // (clear of the second chest: that one would empty into the next line too)
        let back = matches!(end, End::Back);
        let out = y + if back && ins == 2 { size.y.max(2) } else { size.y } + 2;
        for k in 0..n {
            let x = 3 + k * step;
            self.stand(x, y + 1);
            self.put(x, y, BLOCKS.id("sorter"));
            (1..step).for_each(|dx| self.belt(x + dx, y, EAST));
            (y + size.y + 1..out).for_each(|y| self.belt(x, y, NORTH));
            (0..step).for_each(|dx| self.belt(x + dx, out, if back { WEST } else { EAST }));
        }
        match end {
            End::Chest => self.chest(3 + n * step, out, t.of.item),
            End::Back => self.belt(2, out, WEST),
            End::Round => {}
        }
        out
    }

    /// `n` machines side by side, each with a chest of all it takes before it and one for the `item` it makes behind.
    fn each(&mut self, n: i32, item: u16) {
        let (_, _, size) = machine(self.machine);
        let chest = BLOCKS.id("chest");
        for k in 0..n {
            let y = self.stand(2, k * size.y).y;
            self.put(0, y, chest);
            self.belt(1, y, EAST);
            self.belt(2 + size.x, y, EAST);
            self.chest(3 + size.x, y, item);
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
        let (mut most, mut both) = (0, 0);
        for n in ["steel plate", "steel ingot", "copper wire", "carrier rocket", "compute box", "titanium ingot", "chip", "electric motor", "aluminium ingot", "circuit board", "duralumin billet", "boiler casing", "aluminium case", "pressure tank"] {
            let plan = plan(n);
            for k in 0..plan.len() {
                for rate in [1.0, 60.0, 480.0] {
                    let Some((t, b)) = tree(&plan, k, |r| r.count(rate)) else { assert_eq!(holds(&plan[k], 1), 0); continue };
                    let who = said(&t);
                    assert!(b.sound(), "{who}: {:?}", b.size());
                    assert_eq!(t.of.item, plan[k].item);
                    if crate::needs::work(&t.of).unwrap().0.inputs().count() > LANES {
                        continue;
                    }
                    let blocks = |n: &str| b.cells.iter().filter(|c| BLOCKS.get(c.block).unwrap().name.starts_with(n)).count();
                    // (each chest at one belt: none empties into the line behind it too)
                    assert_eq!((blocks("chest"), blocks("funnel")), (t.brought().len() + 1, t.brought().len() + 1), "{who}");
                    works(&t);
                    dead_ends(&b, &who);
                    both += t.from.len() / 2;
                    if t.lines() > most {
                        most = t.lines();
                        println!("{who} {:?} {:?}", b.size(), t.brought().iter().map(|i| ITEMS.name(*i)).collect::<Vec<_>>());
                    }
                }
            }
        }
        assert!(most >= 6 && both > 0, "{most} {both}");
        let plan = plan("steel ingot");
        let iron = ITEMS.named("iron ingot").unwrap();
        let there = tree(&plan, 0, |r| if r.item == iron { 0 } else { r.count(60.0) }).unwrap().0;
        assert!(there.from.iter().all(|s| s.of.item != iron) && there.brought().contains(&iron));
        // (some of the saws stand: the planks of all come in a chest, not from the one that is missing alone)
        let mut plan = self::plan("chest");
        let planks = ITEMS.named("planks").unwrap();
        let saws = plan.iter().find(|r| r.item == planks).unwrap().count(60.0);
        plan.iter_mut().filter(|r| r.item == planks).for_each(|r| r.have = saws - 1);
        let some = tree(&plan, 0, |r| r.count(60.0).saturating_sub(r.have)).unwrap().0;
        assert!(saws > 1 && some.brought() == [planks], "{saws}");
    }

    fn said(t: &Tree) -> String {
        let from: Vec<_> = t.from.iter().map(said).collect();
        format!("{} {} ({})", t.n, ITEMS.name(t.of.item), from.join(", "))
    }

    /// What the last sorter of a line lets past waits there: its belt goes straight on to an empty cell, and into no other belt.
    fn dead_ends(b: &Blueprint, who: &str) {
        let runs: HashMap<IVec3, IVec3> = b.cells.iter().filter_map(|c| Some((IVec3::from(c.at.map(|v| v as i32)), crate::belt::runs(c.block)?))).collect();
        for c in b.cells.iter().filter(|c| c.block == BLOCKS.id("sorter")) {
            let mut at = IVec3::from(c.at.map(|v| v as i32));
            let way = runs[&at];
            while let Some(d) = runs.get(&at) {
                assert_eq!(*d, way, "{who}: the belt past {:?} runs into another at {at}", c.at);
                at += way;
            }
        }
    }

    /// Each line takes what those before it give, and none has a machine that never works.
    fn works(t: &Tree) {
        for b in &t.from {
            assert!(crate::needs::work(&t.of).unwrap().0.inputs().any(|i| i.0 == b.of.item), "{}", said(t));
            let (gives, takes) = handed(&b.of, &t.of);
            assert!((gives * b.n as f32).min(LANE) > takes * (t.n - 1) as f32 && takes * t.n as f32 > gives * (b.n - 1) as f32, "{}", said(t));
            works(b);
        }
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
