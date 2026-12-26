//! What things really cost ([draft], the space age's balance): the raw materials behind any item, down every recipe and
//! furnace work, and the worlds a player must have landed on before it can be made. Read by the tests that keep the
//! journal's guide in an order that can be played, and by `cargo run -p engine --example costs`.
use crate::bake::crusts::CRUSTS;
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
            k if k <= u8::MAX as usize && CRUSTS.iter().any(|c| c.has(k as u8)) => CRUSTS.iter().find(|c| c.has(k as u8)).map_or(0, |c| body(c.body)),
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
pub fn pieces(block: u16) -> Option<Vec<(u16, f64)>> {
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
        assert_eq!(raw, BTreeMap::from([(id("flint"), 6.0), (id("plant fibre"), 2.0), (id("twig"), 2.0)]));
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

    /// What every world's factory makes comes together in the fusion engine, at over twice the 840 raw things of the first one (five times
    /// from 2026-12-24 to 2026-12-25, when the developer shortened it), and what it and the reactor burn waits for Jupiter's moons; the lunar armour does not.
    #[test]
    fn fusion_takes_a_factory_on_every_world() {
        let raw = COSTS.total(id("fusion ship engine interface"));
        assert!((1700.0..2200.0).contains(&raw), "{raw:.0}");
        let has = |n: &str, w: &[&str]| w.iter().for_each(|x| assert!(worlds(n).contains(x), "{n} needs {:?}, not {x}", worlds(n)));
        has("fusion ship engine interface", &["Luna", "Mercury", "Callisto"]);
        has("fusion cell", &["Luna", "Ganymede"]);
        assert_eq!(worlds("lunar armour"), ["Luna"]);
    }

    /// Nothing is made out of nothing round a loop of recipes: everything costs something.
    #[test]
    fn no_loop_of_recipes_makes_a_thing_cheaper_than_nothing() {
        for (i, t) in &COSTS.total {
            assert!(*t > 1e-6, "{} costs {t}", ITEMS.name(*i));
        }
    }

    /// The dead-end check (the developer, 2026-12-23): from bare hands to lift-off, page by page of the guide's main path, something each page asks
    /// for can be made with what the pages up to it give: its ore dug by a tool had, its fire hot enough, its machine built, a multiblock of all its
    /// pieces, and power for it. A thing a later page introduces counts as not had.
    #[test]
    fn every_step_to_lift_off_can_be_made_with_what_came_before() {
        use crate::journal::{Trigger, JOURNAL};
        let named = |e: &crate::journal::Entry| e.known_by.iter().filter_map(|t| if let Trigger::Have(i) = *t { Some(i) } else { None }).collect::<Vec<u16>>();
        let end = JOURNAL.entries.iter().position(|e| e.name == "spaceship").unwrap();
        let path: Vec<_> = JOURNAL.entries[..=end].iter().filter(|e| e.main).collect();
        let mut have = HashSet::new();
        let mut stuck = Vec::new();
        for (k, e) in path.iter().enumerate() {
            let late: HashSet<u16> = path[k + 1..].iter().flat_map(|e| named(e)).filter(|i| !path[..=k].iter().any(|e| named(e).contains(i))).collect();
            grow(&mut have, &late, &foreign());
            let asks = named(e);
            if !asks.is_empty() && !asks.iter().any(|i| have.contains(i)) {
                stuck.push(format!("{}: {:?}", e.name, asks.iter().map(|&i| lacks(i, &have, &late)).collect::<Vec<_>>()));
            }
        }
        assert!(stuck.is_empty(), "{}", stuck.join("\n"));
        for n in ["launch pad", "ship hull", "ship engine", "cockpit", "fuel tank", "ship life support", "airlock hatch", "propellant canister", "launch gantry", "mission control", "carrier rocket", "luna probe", "space suit", "oxygen tank"] {
            assert!(have.contains(&id(n)), "at lift-off: {}", lacks(id(n), &have, &HashSet::new()));
        }
    }

    /// The journal's main path from there to the fusion engine has no dead end either: each step's thing can be made of what the worlds landed on
    /// by then give. What only falls from the sky, some four times a year, is nobody's to wait for (Mars's reactor asked for nickel, and
    /// Luna's was in a metal no tool takes).
    #[test]
    fn every_step_to_the_fusion_engine_can_be_made_with_what_came_before() {
        use crate::journal::{Place, Trigger, JOURNAL};
        let sky = ["meteoric iron", "taenite"].map(id);
        let mut foreign = foreign();
        for i in sky {
            foreign.entry(i).or_insert_with(|| BTreeSet::from([usize::MAX]));
        }
        let end = JOURNAL.entries.iter().position(|e| e.name == "fusion-engine").unwrap();
        // (made of a world's air, not dug: the sabatier reactor's work and its rival's)
        let (mut have, mut stuck) = (HashSet::new(), Vec::new());
        for e in JOURNAL.entries[..=end].iter().filter(|e| e.main) {
            for t in &e.known_by {
                if let Trigger::At(Place::Body(b)) = t {
                    foreign.retain(|_, on| !on.contains(b));
                }
            }
            grow(&mut have, &HashSet::new(), &foreign);
            let asks: Vec<u16> = e.known_by.iter().filter_map(|t| if let Trigger::Have(i) = *t { Some(i) } else { None }).collect();
            if !asks.is_empty() && !asks.iter().any(|i| have.contains(i)) {
                stuck.push(format!("{}: {:?}", e.name, asks.iter().map(|&i| lacks(i, &have, &HashSet::new())).collect::<Vec<_>>()));
            }
        }
        assert!(stuck.is_empty(), "{}", stuck.join("\n"));
        for n in ["fusion engine core", "fusion ship engine interface", "fusion cell", "space elevator interface", "tether deployer", "climber car", "large ship engine interface", "docking clamp", "sabatier reactor interface", "isotope column", "mirror suit"] {
            assert!(have.contains(&id(n)), "at the fusion engine: {}", lacks(id(n), &have, &HashSet::new()));
        }
    }

    /// What a small upgrade costs can be had by the page of the journal that opens it, as a step of the main path can: nothing a later page
    /// introduces, nothing of a world not landed on yet.
    #[test]
    fn every_upgrade_can_be_made_when_it_opens() {
        use crate::boosts::BOOSTS;
        use crate::journal::{Place, Trigger, JOURNAL};
        let named = |k: usize| JOURNAL.entries[k].known_by.iter().filter_map(|t| if let Trigger::Have(i) = *t { Some(i) } else { None }).collect::<Vec<u16>>();
        let end = BOOSTS.iter().flat_map(|b| &b.steps).map(|s| s.after).max().unwrap();
        let path: Vec<usize> = (0..=end).filter(|&k| JOURNAL.entries[k].main).collect();
        let (mut have, mut foreign, mut bad) = (HashSet::new(), foreign(), Vec::new());
        for (k, &e) in path.iter().enumerate() {
            for t in &JOURNAL.entries[e].known_by {
                if let Trigger::At(Place::Body(b)) = t {
                    foreign.retain(|_, on| !on.contains(b));
                }
            }
            let late: HashSet<u16> = path[k + 1..].iter().flat_map(|&e| named(e)).filter(|i| !path[..=k].iter().any(|&e| named(e).contains(i))).collect();
            grow(&mut have, &late, &foreign);
            for (b, s) in BOOSTS.iter().flat_map(|b| b.steps.iter().map(move |s| (b, s))).filter(|x| x.1.after == e) {
                bad.extend(s.cost.iter().filter(|c| !have.contains(&c.0)).map(|c| format!("{} at {}: {}", b.name, JOURNAL.entries[e].name, lacks(c.0, &have, &late))));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Every ore a pick can be set to on another world is taken by some tool and good for something, as those at home are.
    #[test]
    fn every_ore_of_another_world_can_be_dug_and_used() {
        let used: HashSet<u16> = RECIPES.rows.iter().flat_map(|r| r.cells.iter().flatten().flatten().copied()).chain(RECIPES.works.iter().flat_map(|w| w.inputs().map(|i| i.0))).collect();
        let bad: Vec<String> = crate::ore::MINERALS.kinds.iter().filter(|k| k.body != 0 && !k.gives.is_empty()).filter_map(|k| {
            let d = BLOCKS.get(k.block)?;
            let got = crate::edit::yields(d.id).map_or(d.rubble.or(d.drops).unwrap_or(d.id), |y| y.0);
            (d.later || !used.contains(&got)).then(|| format!("{}: {} (no tool: {}, used: {})", k.name, ITEMS.name(got), d.later, used.contains(&got)))
        }).collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// No recipe asks for a thing that cannot be had on any world.
    #[test]
    fn every_recipe_can_be_made_somewhere() {
        // (what is found or made in another way than dug, by a recipe or in a fire)
        let mut have: HashSet<u16> = ["berries", "cut block", "diamond", "iron pebble", "lead pebble", "nacre", "raw fish", "shells", "space-grown crystal", "spent uranium rod", "tin pebble", "wheat grain"].map(id).into();
        grow(&mut have, &HashSet::new(), &HashMap::new());
        let rows = RECIPES.rows.iter().filter_map(|r| Some((&r.name, r.cells.iter().flatten().find(|any| !any.iter().any(|i| have.contains(i)))?[0])));
        let works = RECIPES.works.iter().filter_map(|w| Some((&w.name, w.inputs().map(|i| i.0).chain(w.mould).chain(w.machine).find(|i| !have.contains(i) && pieces(*i).is_none())?)));
        let bad: Vec<String> = rows.chain(works).map(|(n, i)| format!("{n} asks for {}", ITEMS.name(i))).collect();
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Every ore of the home world is good for something once dug (a pick set to Gold led to gold gravel, which no recipe took), and its
    /// tooltip, in the ground and as rubble, says what it is.
    #[test]
    fn every_ore_at_home_is_of_use_and_says_what_it_is() {
        let used: HashSet<u16> = RECIPES.rows.iter().flat_map(|r| r.cells.iter().flatten().flatten().copied()).chain(RECIPES.works.iter().flat_map(|w| w.inputs().map(|i| i.0))).collect();
        // (the oil field's rock is no ore to dig: a derrick pumps it)
        for k in crate::ore::MINERALS.kinds.iter().filter(|k| k.body == 0 && !k.gives.is_empty() && k.gives != "oil") {
            let d = BLOCKS.get(k.block).unwrap();
            let got = crate::edit::yields(d.id).map_or(d.rubble.or(d.drops).unwrap_or(d.id), |y| y.0);
            assert!(used.contains(&got), "{}: no recipe takes {}", k.name, ITEMS.name(got));
            assert!(!ITEMS.tip(d.id).is_empty() && !ITEMS.tip(got).is_empty(), "{}: {} or {} has no tip", k.name, d.name, ITEMS.name(got));
        }
        assert_eq!(ITEMS.tip(id("galena rubble")), ITEMS.tip(id("galena")), "rubble says what its rock says");
    }

    /// What of `i` is missing: each way to it, and what that way lacks.
    fn lacks(i: u16, have: &HashSet<u16>, late: &HashSet<u16>) -> String {
        let no = |v: &mut dyn Iterator<Item = u16>| v.filter(|x| !have.contains(x)).map(|x| ITEMS.name(x).to_string()).collect::<Vec<_>>().join(", ");
        let grid = RECIPES.rows.iter().filter(|r| r.out.0 == i).map(|r| no(&mut r.cells.iter().flatten().filter(|any| !any.iter().any(|x| have.contains(x))).map(|any| any[0])));
        let work = RECIPES.works.iter().filter(|w| w.outputs().any(|o| o.0 == i)).map(|w| format!("{} (in {})", no(&mut w.inputs().map(|x| x.0)), w.machine.map_or("a fire", |m| ITEMS.name(m))));
        format!("{}{} lacks [{}]", ITEMS.name(i), if late.contains(&i) { " (later)" } else { "" }, grid.chain(work).collect::<Vec<_>>().join(" | "))
    }

    /// `have` and all that can be made of it, dug or found, without what is in `late` or lies on a world of `foreign`.
    fn grow(have: &mut HashSet<u16>, late: &HashSet<u16>, foreign: &HashMap<u16, BTreeSet<usize>>) {
        let made: HashSet<u16> = RECIPES.rows.iter().map(|r| r.out.0).chain(RECIPES.works.iter().flat_map(|w| w.outputs().map(|o| o.0))).collect();
        let cast: Vec<&str> = crate::fluids::FLUIDS.rows.iter().filter(|f| f.name.starts_with("molten")).filter_map(|f| Some(f.freeze.as_ref()?.into.as_str())).collect();
        loop {
            let before = have.len();
            let had = |h: &HashSet<u16>, n: &str| h.contains(&id(n));
            // the ground's: every block no recipe makes, with a tool that takes it (a block a molten metal freezes into is no ground:
            // the launch gantry took blocks of steel, which nothing makes)
            for d in BLOCKS.placeable().filter(|d| !made.contains(&d.id) && !cast.contains(&d.name.as_str()) && !foreign.contains_key(&d.id) && d.model.is_none() && !d.drops.is_some_and(|i| made.contains(&i))) {
                let tool = d.loose || d.tool.is_none() || have.iter().any(|t| ITEMS.get(*t).and_then(|t| t.tool.as_ref()).is_some_and(|t| t.kind == d.tool && t.grade >= d.grade));
                if tool && !late.contains(&d.id) {
                    let (i, _) = crate::edit::yields(d.id).unwrap_or((d.rubble.or(d.drops).unwrap_or(d.id), 1));
                    have.insert(i);
                }
            }
            // what no recipe makes and no block gives: beasts, plants, water and oil
            for n in FOUND {
                have.insert(id(n));
            }
            if had(have, "bucket") {
                have.insert(id("water bucket"));
                if had(have, "oil derrick") {
                    have.insert(id("crude oil bucket"));
                }
            }
            for r in &RECIPES.rows {
                let bench = !r.bench() || had(have, "workbench");
                let by = !r.assembler || had(have, "assembler");
                if bench && by && !late.contains(&r.out.0) && r.cells.iter().flatten().all(|any| any.iter().any(|i| have.contains(i))) {
                    have.insert(r.out.0);
                }
            }
            let shaft = had(have, "wooden shaft") && (had(have, "portable boiler") || had(have, "water wheel"));
            let wire = shaft && had(have, "dynamo") && (had(have, "copper cable") || had(have, "bare wire"));
            for w in &RECIPES.works {
                let place = match w.machine {
                    Some(m) => {
                        let built = pieces(m).map_or(vec![m], |p| p.into_iter().map(|x| x.0).collect()).iter().all(|i| have.contains(i));
                        // (a machine a shaft turns runs by it; the rest wait for wire)
                        let by_shaft = ["crusher", "sawmill", "trip hammer", "wire drawer"].iter().any(|n| id(n) == m);
                        built && (wire || shaft && by_shaft || !RECIPES.furnace(m).is_some_and(|f| f.driven || f.powered))
                    }
                    None => RECIPES.furnaces.iter().filter(|f| !RECIPES.machine(f.block) && have.contains(&f.block)).any(|f| {
                        let top = if w.crucible { f.crucible.filter(|c| have.contains(&c.0)).map(|c| c.1) } else { Some(f.top) };
                        let blown = f.blast.filter(|b| have.contains(&b.0) && shaft).map_or(0.0, |b| b.1);
                        let fuel = if f.powered { if wire { f32::MAX } else { 0.0 } } else { RECIPES.fuels.iter().filter(|x| x.only.is_empty() && have.contains(&x.item)).map(|x| x.heat).fold(0.0, f32::max) };
                        top.is_some_and(|t| t.min(fuel + blown) >= w.heat)
                    }),
                };
                if place && w.mould.is_none_or(|m| have.contains(&m)) && w.inputs().all(|i| have.contains(&i.0)) {
                    have.extend(w.outputs().map(|o| o.0).chain(w.leaves).filter(|o| !late.contains(o)));
                }
            }
            if have.len() == before {
                return;
            }
        }
    }

    /// (latex: a knife on a rubber tree)
    const FOUND: [&str; 8] = ["flint", "plant fibre", "twig", "loose stone", "raw meat", "hide", "copper nugget", "latex"];
}
