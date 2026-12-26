//! What it takes to make so many of an item a minute ([draft], the plan on an item's page in the map's Factory view): each thing it is made of, by which
//! machine, how many of those, down to what is dug or brought. The server works it out as things are made on that planet (`needs`); the client multiplies
//! by the number wished for.
use crate::blocks::BLOCKS;
use crate::recipes::{FurnaceDef, Work, RECIPES};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

/// One thing that is needed, for one of the item a minute.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Need {
    pub item: u16,
    /// The machine that makes it, as `Last` names it; 0: it is brought, or picked up.
    pub machine: u16,
    /// How many of it a minute, and how many of that machine, always at work; 0 machines: it is dug, or
    /// comes along (`comes_along`).
    pub items: f32,
    pub busy: f32,
    /// The machines that make it there now.
    pub have: u32,
    /// By which of the ways to make it (`work`), where `busy` is not 0.
    pub way: u16,
}

/// Rows of a plan at most.
pub const NEEDS: usize = 200;

impl Need {
    pub fn fits(&self) -> bool {
        let n = |x: f32| x.is_finite() && x >= 0.0;
        crate::items::ITEMS.known(self.item) && (self.machine == 0 || BLOCKS.get(self.machine).is_some()) && n(self.items) && n(self.busy) && (self.busy <= 0.0 || work(self).is_some())
    }

    /// Another row's machines give enough of it beside what they are there for.
    pub fn comes_along(&self) -> bool {
        self.busy <= 0.0 && RECIPES.furnace(self.machine).is_some()
    }

    /// How many machines make it for `rate` of the item a minute: whole ones.
    pub fn count(&self, rate: f32) -> u32 {
        // (a hair over a whole number is that number)
        if self.busy > 0.0 { ((self.busy * rate - 1e-3).ceil() as u32).max(1) } else { 0 }
    }
}

/// Who makes an item somewhere now: the kind of machine, what it took for it last, and how many there are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Maker {
    pub machine: u16,
    pub used: Vec<u16>,
    pub n: u32,
}

/// One way to make an item: a work and the machine for it.
#[derive(Clone, Copy)]
struct Way {
    work: &'static Work,
    by: &'static FurnaceDef,
    /// It is packed out of what is only made of it (an ingot out of nuggets).
    packs: bool,
    /// Its place among the item's ways.
    k: u16,
}

/// Every way to make each item, in the order of the machines in the data (the first of the game first). A crucible's and a cast's work needs a hand each
/// time, and a boiler that empties a bucket makes no bucket: they are none.
fn ways() -> &'static HashMap<u16, Vec<Way>> {
    static WAYS: LazyLock<HashMap<u16, Vec<Way>>> = LazyLock::new(|| {
        let r = &*RECIPES;
        let mut of: HashMap<u16, Vec<Way>> = HashMap::new();
        let mut names: Vec<&String> = r.assembly.keys().collect();
        names.sort_unstable();
        for by in r.furnaces.iter().filter(|f| !f.open && !f.generates) {
            let own = r.machine(by.block).then_some(by.block);
            let works: Vec<&Work> = if by.assembles { names.iter().flat_map(|n| &r.assembly[*n]).collect() } else { r.works_of(own).collect() };
            for work in works.into_iter().filter(|w| w.heat <= by.top && !w.crucible && w.mould.is_none() && !crate::furnace::empties(w)) {
                for o in work.outputs() {
                    let v = of.entry(o.0).or_default();
                    v.push(Way { work, by, packs: false, k: v.len() as u16 });
                }
            }
        }
        let made: HashMap<u16, Vec<&Work>> = of.iter().map(|(i, v)| (*i, v.iter().filter(|w| w.work.out.0 == *i).map(|w| w.work).collect())).collect();
        for (item, v) in &mut of {
            for w in v {
                // (put together again out of what it alone is taken apart into, though that be made of an ore too: an iron nugget)
                w.packs = w.work.inputs().any(|i| made.get(&i.0).is_some_and(|m| !m.is_empty() && (m.iter().all(|x| x.inputs().any(|y| y.0 == *item)) || m.iter().any(|x| x.inputs().all(|y| y.0 == *item)))));
            }
        }
        of
    });
    &WAYS
}

/// How `item` is made: as `by` makes it now; else by a work that is meant for it, in the best kind of machine there is (`stands`) that can, else in the first
/// the game has. Not out of what `on` are being made (a ring).
fn way(item: u16, by: Option<&Maker>, stands: &HashSet<u16>, on: &[u16]) -> Option<Way> {
    let all = ways().get(&item)?;
    let free = |w: &&Way| w.work.inputs().all(|i| !on.contains(&i.0));
    if let Some(m) = by {
        let takes = |w: &&Way| !m.used.is_empty() && w.work.inputs().all(|i| m.used.contains(&i.0));
        let its = || all.iter().filter(|w| w.by.block == m.machine).filter(free);
        // (of two that take what it took, the one that takes most of it)
        if let Some(w) = its().filter(takes).max_by_key(|w| w.work.inputs().count()).or(its().next()) {
            return Some(*w);
        }
    }
    // (nor does one plan on the sun, unless it is used)
    let rank = |(n, w): &(usize, &Way)| {
        let there = stands.contains(&w.by.block);
        (w.packs, w.work.out.0 != item, !there, if there { -(*n as isize) } else { *n as isize })
    };
    // (of a machine's own works the first: its place is the machine's)
    let place = |w: &Way| all.iter().position(|x| x.by.block == w.by.block).unwrap_or(0);
    all.iter().filter(|w| w.by.suns <= 0.0).filter(free).map(|w| (place(w), w)).min_by_key(rank).map(|w| *w.1)
}

/// The work row `n` is reckoned by, and its machine; None of what is dug, brought or comes along.
pub fn work(n: &Need) -> Option<(&'static Work, &'static FurnaceDef)> {
    let w = ways().get(&n.item)?.get(n.way as usize)?;
    (n.busy > 0.0 && w.by.block == n.machine).then_some((w.work, w.by))
}

/// What one `item` a minute takes, itself first and what is dug or brought last, each before what it is made of. `makers`: who makes what there now;
/// `stands`: the kinds of machines there.
pub fn needs(item: u16, makers: &HashMap<u16, Maker>, stands: &HashSet<u16>) -> Vec<Need> {
    struct Walk<'a> {
        makers: &'a HashMap<u16, Maker>,
        stands: &'a HashSet<u16>,
        seen: HashSet<u16>,
        /// What the item looked at is for, from the first on.
        on: Vec<u16>,
        out: Vec<(u16, Option<Way>)>,
    }
    impl Walk<'_> {
        fn after(&mut self, item: u16) {
            if !self.seen.insert(item) {
                return;
            }
            self.on.push(item);
            let w = way(item, self.makers.get(&item), self.stands, &self.on);
            w.iter().flat_map(|w| w.work.inputs()).for_each(|i| self.after(i.0));
            self.on.pop();
            self.out.push((item, w));
        }
    }
    let mut walk = Walk { makers, stands, seen: HashSet::new(), on: Vec::new(), out: Vec::new() };
    walk.after(item);
    let mut flow: BTreeMap<u16, f64> = BTreeMap::from([(item, 1.0)]);
    // (how often each work is done already, for another of the things it gives)
    let mut done: HashMap<(&str, u16), f64> = HashMap::new();
    let mut rows = Vec::new();
    for (item, way) in walk.out.into_iter().rev() {
        let items = flow.get(&item).copied().unwrap_or(0.0);
        let by = makers.get(&item);
        let mut row = Need { item, machine: by.map_or(0, |m| m.machine), items: items as f32, busy: 0.0, have: by.map_or(0, |m| m.n), way: 0 };
        if let Some(Way { work: w, by: f, k, .. }) = way {
            row.way = k;
            let all = items / w.outputs().filter(|o| o.0 == item).map(|o| o.1 as f64).sum::<f64>().max(1.0);
            let had = done.entry((w.name.as_str(), f.block)).or_default();
            let times = (all - *had).max(0.0);
            *had += times;
            for (i, n) in w.inputs() {
                *flow.entry(i).or_default() += times * n as f64;
            }
            if row.machine != f.block {
                (row.machine, row.have) = (f.block, 0);
            }
            row.busy = (times / w.a_minute(f.speed) as f64) as f32;
        }
        rows.push(row);
    }
    // (what comes along with another thing stays among what is made)
    rows.sort_by_key(|r| r.busy <= 0.0 && !r.comes_along());
    rows.truncate(NEEDS);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::ITEMS;

    fn item(n: &str) -> u16 {
        ITEMS.named(n).unwrap()
    }

    /// The plan of `n` where `stand` stand and `makers` (what, by which machine, out of what, how many) work: what is made by what, and what is brought.
    fn plan(n: &str, stand: &[&str], makers: &[(&str, &str, &[&str], u32)]) -> Vec<Need> {
        let by = makers.iter().map(|m| (item(m.0), Maker { machine: BLOCKS.id(m.1), used: m.2.iter().map(|i| item(i)).collect(), n: m.3 })).collect();
        let v = needs(item(n), &by, &stand.iter().map(|n| BLOCKS.id(n)).collect());
        assert!(v.iter().all(Need::fits) && v[0].item == item(n));
        v
    }

    fn row(v: &[Need], n: &str) -> Need {
        *v.iter().find(|r| r.item == item(n)).unwrap_or_else(|| panic!("{n} in {:?}", v.iter().map(|r| ITEMS.name(r.item)).collect::<Vec<_>>()))
    }

    /// What a plan says is what the works give: the machines for all of it make as much as goes into the next, whichever way each is made.
    #[test]
    fn a_plan_adds_up() {
        let v = plan("iron ingot", &["ball mill", "flotation cell", "induction furnace", "assembler"], &[("iron ingot", "induction furnace", &["iron concentrate"], 2)]);
        assert_eq!((v[0].machine, v[0].items, v[0].have), (BLOCKS.id("induction furnace"), 1.0, 2));
        // 12 rubble make 16 crushed in 10 s
        let (mill, ore) = (row(&v, "crushed hematite"), row(&v, "hematite rubble"));
        assert!((ore.items - mill.items * 12.0 / 16.0).abs() < 1e-5 && (mill.busy - mill.items / 96.0).abs() < 1e-6, "{mill:?} {ore:?}");
        assert_eq!((mill.count(96.0 / mill.items), mill.count(97.0 / mill.items), mill.count(0.01)), (1, 2, 1));
        assert_eq!((ore.machine, ore.count(1e6), v.last()), (0, 0, Some(&ore)), "what is dug comes last");
        let v = plan("iron ingot", &["induction furnace"], &[("iron ingot", "electric furnace", &["hematite rubble"], 3), ("hematite rubble", "mining drill", &[], 2)]);
        assert_eq!((v[0].machine, v[0].have, v.len()), (BLOCKS.id("electric furnace"), 3, 2), "as it is made there now: {v:?}");
        assert_eq!((v[1].machine, v[1].have, v[1].busy, v[1].comes_along()), (BLOCKS.id("mining drill"), 2, 0.0, false));
        // (an industrial assembler does in one second what takes an assembler four)
        let of = |m: &str| plan("copper cable", &[], &[("copper cable", m, &[], 1)])[0].busy;
        assert!((of("assembler") / of("industrial assembler") - RECIPES.furnace(BLOCKS.id("industrial assembler")).unwrap().speed / RECIPES.furnace(BLOCKS.id("assembler")).unwrap().speed).abs() < 1e-3);
    }

    /// Each row says by which work it is reckoned: of five ores that smelt equally fast, the one that is planned under it.
    #[test]
    fn a_row_names_its_work() {
        let v = plan("iron ingot", &["crusher"], &[("iron ingot", "electric furnace", &["crushed hematite"], 1)]);
        assert_eq!(work(&v[0]).unwrap().0.input.0, item("crushed hematite"));
        for n in ["carrier rocket", "fusion ship engine interface", "ladder"] {
            let v = plan(n, &[], &[]);
            for r in v.iter().filter(|r| r.busy > 0.0) {
                assert!(work(r).unwrap().0.inputs().all(|i| v.iter().any(|x| x.item == i.0)), "{}", ITEMS.name(r.item));
            }
        }
    }

    /// A thing is planned by the work that is meant for it: not out of its own nuggets, not as what is left over of a rare ore.
    #[test]
    fn a_plan_takes_the_plain_way() {
        for stand in [&["electric furnace", "crusher", "assembler"][..], &["electric furnace", "chemical reactor"], &[]] {
            for (n, not) in [("copper ingot", ["copper nugget", "vent sulfide rubble", "copper plate"]), ("iron ingot", ["shocked iron rubble", "iron nugget", "iron plate"])] {
                let v = plan(n, stand, &[]);
                assert!(v.len() > 1 && v[1..].iter().all(|r| !not.contains(&ITEMS.name(r.item)) && r.item != v[0].item), "{n} with {stand:?}: {:?}", v.iter().map(|r| ITEMS.name(r.item)).collect::<Vec<_>>());
            }
        }
        assert_ne!(plan("bucket", &["portable boiler"], &[])[0].machine, BLOCKS.id("portable boiler"), "emptying one makes none");
    }

    /// What one work gives together takes its machine once, with the bucket it hands back none of it; and the most asked for sets how many.
    #[test]
    fn what_comes_along_takes_no_machine_of_its_own() {
        let v = plan("diesel", &["refinery column"], &[]);
        assert_eq!((v[0].machine, v[0].comes_along()), (BLOCKS.id("refinery column"), false), "a can of it is made, not dug");
        assert_eq!(row(&v, "crude oil bucket").items, 1.0);
        // (kerosene or plastic, lubricant and rubber all ask the one column for something)
        let all: HashSet<u16> = RECIPES.furnaces.iter().map(|f| f.block).collect();
        let mut along = 0;
        for i in ways().keys() {
            let v = needs(*i, &HashMap::new(), &all);
            for r in v.iter().filter(|r| r.comes_along()) {
                along += 1;
                assert!(v.iter().any(|x| x.machine == r.machine && x.busy > 0.0), "{} comes along with nothing", ITEMS.name(r.item));
            }
        }
        assert!(along > 0);
    }

    /// Of the things a recipe can be made of, what the assembler there takes: its sticks, not twigs.
    #[test]
    fn a_plan_goes_by_what_is_used() {
        let ways: Vec<&Way> = ways()[&item("ladder")].iter().filter(|w| w.by.block == BLOCKS.id("assembler")).collect();
        assert!(ways.len() > 1, "more than one way: {}", ways.len());
        for w in ways {
            let used: Vec<&str> = w.work.inputs().map(|i| ITEMS.name(i.0)).collect();
            let v = plan("ladder", &[], &[("ladder", "assembler", &used, 1)]);
            used.iter().for_each(|u| _ = row(&v, u));
        }
    }

    /// Every item of the game has a plan that ends, fits the wire and is short; nothing a machine can make is called dug but what would go round in a ring.
    #[test]
    fn every_item_has_a_plan() {
        let all: HashSet<u16> = RECIPES.furnaces.iter().map(|f| f.block).collect();
        let (mut longest, mut rings) = (0, HashSet::new());
        for &i in ways().keys() {
            for stands in [&all, &HashSet::new()] {
                let v = needs(i, &HashMap::new(), stands);
                assert!(!v.is_empty() && v.iter().all(Need::fits), "{}", ITEMS.name(i));
                longest = longest.max(v.len());
                rings.extend(v.iter().filter(|r| r.machine == 0 && ways().contains_key(&r.item)).map(|r| ITEMS.name(r.item)));
            }
        }
        println!("the longest plan has {longest} rows; made in a ring: {rings:?}");
        assert!(longest < NEEDS && rings.len() < 12, "none is cut: {longest}, {rings:?}");
    }

    /// The slowest plan of the game.
    #[test]
    #[ignore = "a measurement"]
    fn a_plan_costs() {
        let all: HashSet<u16> = RECIPES.furnaces.iter().map(|f| f.block).collect();
        needs(item("bucket"), &HashMap::new(), &all);
        let us = |i: u16| {
            let t = std::time::Instant::now();
            (0..20).for_each(|_| _ = std::hint::black_box(needs(i, &HashMap::new(), &all)));
            t.elapsed().as_secs_f64() * 1e6 / 20.0
        };
        let worst = ways().keys().map(|i| (us(*i), ITEMS.name(*i))).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        println!("the slowest plan: {:.0} us, {}", worst.0, worst.1);
    }
}
