//! What things really cost ([draft], the space age's balance): the raw materials behind any item, down every recipe and
//! furnace work, and the worlds a player must have landed on before it can be made. Read by the tests that keep the
//! journal's guide in an order that can be played, and by `cargo run -p engine --example costs`.
use crate::blocks::BLOCKS;
use crate::items::ITEMS;
use crate::recipes::RECIPES;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

/// One way to make a thing: its inputs, how many come out, where, and its seconds of machine time.
#[derive(Clone, Debug)]
pub struct Way {
    pub takes: Vec<(u16, f64)>,
    pub gives: f64,
    /// The machine it is made in (a multiblock's pieces are what is made); None: the grid or a fire.
    pub machine: Option<u16>,
    pub secs: f64,
}

pub struct Costs {
    ways: HashMap<u16, Vec<Way>>,
    /// Raw things in one of the item, by the cheapest way.
    total: HashMap<u16, f64>,
    best: HashMap<u16, usize>,
    worlds: HashMap<u16, BTreeSet<usize>>,
}

/// The things dug on other bodies and nowhere at home, and which bodies have each: ores by their kind's body, rock by
/// its province's, and dust by the body's row and its kinds of ground.
fn foreign() -> HashMap<u16, BTreeSet<usize>> {
    let mut on: HashMap<u16, BTreeSet<usize>> = HashMap::new();
    let mut put = |block: u16, body: usize| {
        let Some(d) = BLOCKS.get(block) else { return };
        let rubble = d.rubble.and_then(|r| BLOCKS.get(r));
        let given = d.yields.as_ref().or(rubble.and_then(|r| r.yields.as_ref())).and_then(|y| ITEMS.named(&y.0));
        for i in [Some(block), d.rubble, d.drops, given].into_iter().flatten() {
            on.entry(i).or_default().insert(body);
        }
    };
    for k in &crate::ore::MINERALS.kinds {
        put(k.block, k.body);
    }
    for p in &crate::rock::ROCKS.provinces {
        for l in &p.layers {
            put(l.0, p.body);
        }
    }
    for (i, b) in crate::bodies::BODIES.iter().enumerate().filter(|(_, b)| !b.gas()) {
        for g in b.ground {
            put(g, i);
        }
    }
    let body = |name: &str| crate::bodies::BODIES.iter().position(|b| b.name == name).unwrap_or(0);
    for (k, b) in crate::biomes::ROWS.biomes.iter().enumerate() {
        // the bake's ids (bake/luna.rs, mars.rs, icy.rs, venus.rs). shortcut: a later body's kinds count as the home's until they
        // have a line here, so its dust is then taken for something found at home; its ores and rock are not
        let i = match k {
            15..=21 | 47..=51 => body("Luna"),
            22..=32 => body("Mars"),
            33..=36 => body("Callisto"),
            53..=60 => body("Venus"),
            k if crate::bake::mercury::KINDS.contains(&b.name.as_str()) => body("Mercury"),
            _ => 0,
        };
        for g in b.ground.iter().copied().chain(b.patches.iter().map(|p| p.0)) {
            put(g, i);
        }
    }
    on.retain(|_, v| !v.contains(&0));
    on
}

/// The pieces a formed multiblock is built of, by the item; None for any other block.
fn pieces(block: u16) -> Option<Vec<(u16, f64)>> {
    let p = crate::multiblocks::formed(block)?;
    let mut v: Vec<(u16, f64)> = Vec::new();
    for (_, any) in p.cells(0) {
        // (a cell that takes several pieces: the first is the plain casing)
        let i = any.first()?.placed(0);
        match v.iter_mut().find(|x| x.0 == i) {
            Some(x) => x.1 += 1.0,
            None => v.push((i, 1.0)),
        }
    }
    Some(v)
}

impl Costs {
    fn new() -> Costs {
        let r = &*RECIPES;
        let mut ways: HashMap<u16, Vec<Way>> = HashMap::new();
        for x in &r.rows {
            // (a cell's first choice; a tool that stays is no cost)
            let takes = x.cells.iter().zip(&x.kept).filter(|(_, kept)| !**kept).filter_map(|(c, _)| Some((*c.as_ref()?.first()?, 1.0))).collect();
            ways.entry(x.out.0).or_default().push(Way { takes, gives: x.out.1 as f64, machine: None, secs: 0.0 });
        }
        for w in &r.works {
            for o in w.outputs() {
                let takes = w.inputs().map(|(i, n)| (i, n as f64)).collect();
                ways.entry(o.0).or_default().push(Way { takes, gives: o.1 as f64, machine: w.machine, secs: w.secs as f64 });
            }
        }
        let mut c = Costs { ways, total: HashMap::new(), best: HashMap::new(), worlds: HashMap::new() };
        let foreign = foreign();
        // from what is found up to what is made of it, until nothing gets cheaper or nearer. A thing found at home costs
        // one even where it can be made (sand from a crusher)
        let all: BTreeSet<u16> = c.ways.iter().flat_map(|(o, w)| w.iter().flat_map(|w| w.takes.iter().map(|t| t.0)).chain([*o])).collect();
        for &i in &all {
            if !c.ways.contains_key(&i) || foreign.contains_key(&i) {
                c.total.insert(i, 1.0);
                c.worlds.insert(i, foreign.get(&i).and_then(|v| v.iter().min()).into_iter().copied().collect());
            }
        }
        for _ in 0..all.len() {
            let mut moved = false;
            for (&out, ways) in &c.ways {
                for (k, w) in ways.iter().enumerate() {
                    let Some(sum) = w.takes.iter().map(|t| Some(c.total.get(&t.0)? * t.1)).sum::<Option<f64>>() else { continue };
                    let cost = sum / w.gives;
                    if c.total.get(&out).is_none_or(|old| cost < old - 1e-9) {
                        c.total.insert(out, cost);
                        c.best.insert(out, k);
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }
        for _ in 0..all.len() {
            let mut moved = false;
            for (&out, ways) in &c.ways {
                for w in ways {
                    let Some(v) = c.reach(w) else { continue };
                    if c.worlds.get(&out).is_none_or(|old| (v.len(), &v) < (old.len(), old)) {
                        c.worlds.insert(out, v);
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }
        c
    }

    /// The worlds a way needs: its inputs' and its machine's; None while one of them cannot be made yet.
    fn reach(&self, w: &Way) -> Option<BTreeSet<usize>> {
        let mut v = BTreeSet::new();
        let machine: Vec<u16> = match w.machine {
            Some(m) => pieces(m).map_or(vec![m], |p| p.into_iter().map(|x| x.0).collect()),
            None => Vec::new(),
        };
        for i in w.takes.iter().map(|t| t.0).chain(machine) {
            match self.worlds.get(&i) {
                Some(x) => v.extend(x),
                // a machine or part no recipe names, neither made nor used elsewhere: found
                None if !self.ways.contains_key(&i) => {}
                None => return None,
            }
        }
        Some(v)
    }

    /// Raw things one of the item takes, by the cheapest way; a found thing 1.
    pub fn total(&self, item: u16) -> f64 {
        self.total.get(&item).copied().unwrap_or(1.0)
    }

    /// The bodies (rows of data/bodies.toml) beyond home that must be landed on before the item can be made or found;
    /// None: nothing makes it.
    pub fn worlds(&self, item: u16) -> Option<BTreeSet<usize>> {
        match pieces(item) {
            Some(p) => p.into_iter().map(|x| self.worlds.get(&x.0)).try_fold(BTreeSet::new(), |v, w| Some(&v | w?)),
            None => self.worlds.get(&item).cloned(),
        }
    }

    /// The machines the cheapest way to the item goes through, its parts' too (a multiblock's formed block).
    pub fn machines(&self, item: u16) -> BTreeSet<u16> {
        let (mut on, mut seen, mut v) = (vec![item], HashSet::new(), BTreeSet::new());
        while let Some(i) = on.pop() {
            if let Some(&k) = self.best.get(&i).filter(|_| seen.insert(i)) {
                let w = &self.ways[&i][k];
                v.extend(w.machine);
                on.extend(w.takes.iter().map(|t| t.0));
            }
        }
        v
    }

    /// What `n` of the item come down to: raw things by the item, and the machine seconds, by the cheapest way. A
    /// multiblock's formed block stands for its pieces.
    pub fn raw(&self, item: u16, n: f64) -> (BTreeMap<u16, f64>, f64) {
        let (mut out, mut secs) = (BTreeMap::new(), 0.0);
        for (i, k) in pieces(item).unwrap_or(vec![(item, 1.0)]) {
            self.add(i, k * n, &mut out, &mut secs, &mut HashSet::new());
        }
        (out, secs)
    }

    fn add(&self, item: u16, n: f64, out: &mut BTreeMap<u16, f64>, secs: &mut f64, on: &mut HashSet<u16>) {
        match self.best.get(&item) {
            Some(&k) if on.insert(item) => {
                let w = &self.ways[&item][k];
                *secs += n / w.gives * w.secs;
                for &(i, each) in &w.takes {
                    self.add(i, n * each / w.gives, out, secs, on);
                }
                on.remove(&item);
            }
            _ => *out.entry(item).or_default() += n,
        }
    }
}

pub static COSTS: LazyLock<Costs> = LazyLock::new(Costs::new);

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: &str) -> u16 {
        ITEMS.named(n).unwrap_or_else(|| panic!("no item '{n}'"))
    }

    fn worlds(n: &str) -> Vec<&'static str> {
        COSTS.worlds(id(n)).unwrap_or_else(|| panic!("'{n}' cannot be made")).into_iter().map(|b| crate::bodies::BODIES[b].name.as_str()).collect()
    }

    #[test]
    fn a_tool_costs_what_its_recipe_takes() {
        let (raw, secs) = COSTS.raw(id("flint pick"), 2.0);
        assert_eq!(raw, BTreeMap::from([(id("flint"), 6.0), (id("plant fibre"), 2.0), (id("stick"), 2.0)]));
        assert_eq!((secs, COSTS.total(id("flint pick")), COSTS.total(id("flint"))), (0.0, 5.0, 1.0));
    }

    #[test]
    fn a_thing_needs_the_worlds_its_parts_and_machines_come_from() {
        assert!(worlds("steel ingot").is_empty() && worlds("compute box").is_empty(), "home alone");
        assert_eq!(worlds("ilmenite rubble"), ["Luna"], "an ore of hers");
        assert_eq!(worlds("titanium ingot"), ["Luna"], "smelted from one");
        assert_eq!(worlds("fusion casing"), ["Luna"], "made of that");
        assert_eq!(worlds("fusion reactor"), ["Luna"], "a multiblock by its pieces");
    }

    /// Nothing is made out of nothing round a loop of recipes: everything costs something.
    #[test]
    fn no_loop_of_recipes_makes_a_thing_cheaper_than_nothing() {
        for (i, t) in &COSTS.total {
            assert!(*t > 1e-6, "{} costs {t}", ITEMS.name(*i));
        }
    }
}
