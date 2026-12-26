//! How long the way from bare hands to the first rocket, to Luna and to the first fusion engine takes, worked out and not played: a shopping list a step
//! (`PLAN`), made from the recipes with the machines the steps before it gave.
//!   cargo run -p engine --example pace                a line a step: hands, machines, the clock so far
//!   cargo run -p engine --example pace -- machine-works     one step in full: what is dug, made and waited for
//!   cargo run -p engine --example pace -- upgrades          the small upgrades (`boosts`) as they open: when, and the minutes their things take
//! The recipes, dig times and machine times are the game's. The seconds a click, a placed block and a walk take are `HANDS`'s
//! guesses, and the ores' distances are `FAR`'s, from the bot's `survey=1` of a few worlds. It knows every recipe and place at once: it does not
//! read, search, plan, get lost, build a belt or die, and leaves
//! out the fuel its fires burn. An ore is walked to anew at every step that wants more of it.
use engine::{blocks::BLOCKS, boosts::BOOSTS, bodies::BODIES, costs, costs::COSTS, items::ITEMS, items::Stack, journal::JOURNAL, recipes::RECIPES};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Seconds: a block dug beside its dig (turning, stepping on), a recipe laid out or picked, a block placed, a machine seen to (a
/// load in, a load out, the walk there), a thing off the ground, a new ore struck and dug down to. Metres a second over land.
struct Hands { dig: f64, craft: f64, place: f64, load: f64, pick: f64, strike: f64, walk: f64 }
const HANDS: Hands = Hands { dig: 0.6, craft: 4.0, place: 1.5, load: 10.0, pick: 5.0, strike: 60.0, walk: 5.0 };

/// Metres to the nearest of an ore and down to it: the mean of four worlds (seeds 295543968, 10, 7 and 42 at 12,288 columns, `survey=1`,
/// 2026-12-23), the rest a guess; all else is 40 m off.
const FAR: &[(&str, f64, f64)] = &[
    ("copper gravel", 52.0, 0.0), ("malachite rubble", 1030.0, 1.0), ("tin gravel", 830.0, 0.0), ("cassiterite rubble", 790.0, 0.0),
    ("bog iron", 755.0, 0.0), ("hematite rubble", 2250.0, 41.0), ("galena rubble", 455.0, 26.0), ("coal lump", 540.0, 12.0),
    ("bauxite", 350.0, 0.0), ("fluorite rubble", 845.0, 36.0), ("gold quartz rubble", 720.0, 50.0), ("quartzite rubble", 500.0, 0.0),
    ("quartz-veined rock rubble", 3000.0, 20.0), ("limestone rubble", 200.0, 0.0), ("latex", 500.0, 0.0), ("hide", 200.0, 0.0),
    ("chalcopyrite rubble", 1940.0, 24.0), ("gold nugget", 730.0, 0.0), ("lead pebble", 455.0, 0.0), ("tin pebble", 790.0, 0.0), ("iron pebble", 1500.0, 0.0),
    ("copper nugget", 52.0, 0.0), ("meteoric iron", 5000.0, 0.0), ("taenite", 5000.0, 0.0), ("diamond", 1435.0, 610.0),
    // (a derrick's: it stands there)
    ("crude oil bucket", 0.0, 0.0),
];
const HAUL: f64 = 48.0;

/// The journal's main steps to the fusion engine and what a player makes at each to go on: a multiblock by its formed block, whole.
const PLAN: &[(&str, &[(&str, f64)])] = &[
    ("workbench", &[("workbench", 1.0)]),
    ("flint-tools", &[("flint pick", 1.0), ("flint axe", 1.0), ("flint shovel", 1.0), ("flint knife", 1.0)]),
    ("campfire", &[("campfire", 1.0), ("cooked meat", 4.0)]),
    ("fire-making", &[("bow drill", 1.0), ("tinder", 6.0)]),
    ("crucible", &[("crucible", 1.0)]),
    ("copper", &[("copper ingot", 1.0)]),
    ("copper-tools", &[("pick head mould", 1.0), ("axe head mould", 1.0), ("hammer head mould", 1.0), ("saw blade mould", 1.0), ("copper pick", 1.0), ("copper axe", 1.0), ("copper hammer", 1.0), ("copper saw", 1.0)]),
    ("planks", &[("chest", 2.0), ("planks", 16.0)]),
    ("charcoal", &[("charcoal", 48.0)]),
    ("bucket", &[("bucket", 2.0)]),
    ("bronze", &[("bronze ingot", 4.0)]),
    ("bloomery", &[("bloomery", 2.0)]),
    ("iron-tools", &[("iron pick", 1.0), ("iron axe", 1.0), ("iron shovel", 1.0), ("iron hammer", 1.0)]),
    ("glass", &[("glass", 8.0)]),
    ("portable-boiler", &[("portable boiler", 1.0)]),
    ("shafts", &[("wooden shaft", 8.0), ("gearbox", 1.0)]),
    ("trip-hammer", &[("trip hammer", 1.0), ("step gear", 1.0)]),
    ("crusher", &[("crusher", 1.0)]),
    ("pressure-gear", &[("copper pipe", 12.0), ("pump", 1.0)]),
    ("wire-drawer", &[("wire drawer", 1.0)]),
    ("leather", &[("leather cap", 1.0), ("leather chestpiece", 1.0), ("leather pants", 1.0), ("leather boots", 1.0)]),
    ("bellows", &[("bellows", 1.0)]),
    ("blast-furnace", &[("blast furnace", 1.0), ("sawmill", 1.0)]),
    ("steel-boiler", &[("steel boiler", 1.0), ("boiler intake", 1.0), ("safety valve", 1.0), ("shaft outlet", 1.0)]),
    ("dynamo", &[("dynamo", 1.0)]),
    ("vacuum-pump", &[("vacuum pump", 1.0)]),
    ("circuit", &[("circuit", 1.0)]),
    ("copper-cable", &[("copper cable", 16.0)]),
    ("electric-lamp", &[("electric lamp", 4.0)]),
    ("chemical-reactor", &[("chemical reactor", 1.0), ("steam turbine", 1.0), ("thick cable", 8.0)]),
    ("lead-acid-battery", &[("lead-acid battery", 1.0)]),
    ("mining-drill", &[("mining drill", 1.0)]),
    ("machine-shop", &[("lathe", 1.0), ("milling machine", 1.0), ("arc welder", 1.0)]),
    ("oil-derrick", &[("oil derrick", 1.0), ("bucket", 4.0)]),
    ("refinery-column", &[("steel boiler", 1.0), ("steam turbine", 1.0), ("boiler intake", 1.0), ("refinery column", 1.0), ("bus bar", 8.0)]),
    ("diesel-generator", &[("diesel generator", 3.0), ("diesel", 32.0), ("electric furnace", 2.0)]),
    ("aluminium", &[("aluminium smelter", 1.0), ("bus bar", 12.0), ("aluminium ingot", 64.0)]),
    ("arc-furnace", &[("arc furnace", 1.0), ("radiator", 8.0), ("copper pipe", 16.0), ("silicon", 1.0)]),
    ("assembler", &[("assembler", 2.0)]),
    ("machine-works", &[("machine works", 1.0), ("conveyor", 32.0), ("mining drill", 1.0)]),
    ("crystal-puller", &[("crystal puller", 1.0), ("vacuum pump", 1.0)]),
    ("chip-fab", &[("chip fab", 1.0), ("vacuum pump", 1.0), ("air filter", 4.0), ("glass", 32.0)]),
    ("compute-box", &[("compute box", 1.0)]),
    ("induction-furnace", &[("induction furnace", 1.0), ("bus bar", 8.0)]),
    ("batch-shaping", &[("hydraulic press", 1.0), ("extruder", 1.0)]),
    ("electrolyser", &[("electrolyser", 1.0)]),
    ("duralumin", &[("duralumin plate", 32.0)]),
    ("graphite", &[("graphite", 8.0)]),
    ("machining-centre", &[("machining centre", 1.0)]),
    ("composites", &[("autoclave", 1.0)]),
    ("turbopump", &[("turbopump", 4.0)]),
    ("rocket-works", &[("rocket works", 1.0), ("bus bar", 8.0), ("diesel generator", 2.0)]),
    ("engine-core", &[("engine core", 1.0)]),
    ("cockpit-parts", &[("guidance unit", 1.0)]),
    ("propellant-canister", &[("cryocooler", 1.0), ("propellant canister", 8.0)]),
    ("first-launch", &[("launch gantry", 1.0), ("mission control", 1.0), ("carrier rocket", 1.0), ("survey satellite", 1.0)]),
    ("space-station", &[("carrier rocket", 1.0), ("station module", 1.0), ("propellant canister", 16.0)]),
    ("space-suit", &[("space suit", 1.0), ("oxygen tank", 3.0)]),
    ("first-flight", &[("carrier rocket", 1.0), ("crew capsule", 1.0), ("propellant canister", 12.0)]),
    ("luna-probe", &[("carrier rocket", 1.0), ("luna probe", 1.0), ("propellant canister", 24.0)]),
    ("spaceship", &[("launch pad", 30.0), ("cockpit", 1.0), ("ship engine", 1.0), ("fuel tank", 23.0), ("ship hull", 38.0), ("ship window", 3.0), ("airlock hatch", 1.0), ("ship life support", 1.0), ("propellant canister", 92.0)]),
    ("luna-landing", &[("propellant canister", 92.0), ("oxygen tank", 2.0), ("regolith harvester", 1.0), ("helium extractor", 1.0)]),
    // (flights are not counted. The huge ship is the smallest that crosses to Jupiter: one small engine under more tanks than it could lift
    // off the ground with; one round a large engine, 650 tanks and 500 hull, takes some 30 to 47 hours more with one smelter)
    ("solar-panel", &[("silicon", 8.0), ("solar panel", 8.0)]),
    ("titanium", &[("mining drill", 1.0), ("titanium ingot", 64.0)]),
    ("superconductors", &[("superconducting tape", 32.0), ("superconducting cable", 8.0)]),
    ("space-elevator", &[("wire drawer", 7.0), ("induction furnace", 3.0), ("space elevator", 1.0), ("tether spool", 165.0), ("tether deployer", 1.0), ("climber car", 1.0)]),
    ("pod-pads", &[("pod pad", 1.0)]),
    ("huge-ship", &[("ship engine", 1.0), ("cockpit", 1.0), ("fuel tank", 90.0), ("ship hull", 393.0), ("ship window", 12.0), ("airlock hatch", 1.0), ("ship life support", 1.0), ("docking clamp", 1.0), ("propellant canister", 360.0)]),
    ("mars-landing", &[("propellant canister", 92.0), ("oxygen tank", 4.0)]),
    ("sabatier-reactor", &[("sabatier reactor", 1.0)]),
    ("methalox", &[("methane tank", 16.0)]),
    ("mirror-suit", &[("mirror suit", 1.0)]),
    ("mercury-landing", &[("propellant canister", 92.0), ("oxygen tank", 4.0)]),
    ("solar-furnace", &[("solar furnace", 2.0)]),
    ("samarium-cobalt-magnet", &[("samarium-cobalt magnet", 512.0), ("sulfide ceramic", 128.0)]),
    ("cargo-robots", &[("robot station", 1.0), ("cargo robot", 4.0)]),
    ("builder-robots", &[("builder robot", 2.0)]),
    ("callisto-landing", &[("propellant canister", 600.0), ("oxygen tank", 4.0)]),
    ("shocked-iron", &[("iridium", 65.0)]),
    ("isotope-column", &[("isotope column", 1.0), ("deuterium", 864.0)]),
    ("magnetic-nozzle", &[("magnetic nozzle", 1.0)]),
    ("fusion-drive", &[("fusion drive core", 4.0)]),
    ("fusion-engine", &[("fusion ship engine", 1.0), ("fusion cell", 27.0)]),
];
/// The world a step lands on: what lies there is to be had from it on.
const LANDS: &[(&str, &str)] = &[("luna-landing", "Luna"), ("mars-landing", "Mars"), ("mercury-landing", "Mercury"), ("callisto-landing", "Callisto"), ("isotope-column", "Ganymede")];

/// A thing's ways: how many of it a make gives and takes, and where: a machine's block, or a fire of so many degrees.
#[derive(Clone)]
struct Way { takes: Vec<(u16, f64)>, gives: f64, also: Vec<(u16, f64)>, at: At, secs: f64 }
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum At { Hand, Machine(u16), Fire(u16, bool) }

fn id(n: &str) -> u16 {
    ITEMS.named(n).unwrap_or_else(|| panic!("no '{n}'"))
}
/// Metres to a raw thing, and down to it.
fn far(i: u16) -> (f64, f64) {
    FAR.iter().find(|f| f.0 == name(i)).map_or((40.0, 0.0), |f| (f.1, f.2))
}
fn name(i: u16) -> &'static str {
    ITEMS.name(i)
}

#[derive(Default)]
struct Step { hands: BTreeMap<&'static str, f64>, dug: BTreeMap<u16, f64>, made: BTreeMap<u16, f64>, at: BTreeMap<At, f64>, runs: BTreeMap<(u16, usize), f64>, crafts: usize, loads: f64 }

struct Run { lands: HashSet<usize>, ways: HashMap<u16, Vec<Way>>, stock: HashMap<u16, f64>, owned: HashMap<u16, f64>, tools: HashSet<u16>, seen: HashSet<u16>, cost: HashMap<u16, (f64, Option<usize>)>, step: Step, missing: Vec<String> }

impl Run {
    fn new() -> Run {
        let mut ways: HashMap<u16, Vec<Way>> = HashMap::new();
        let assembler = id("assembler");
        for r in &RECIPES.rows {
            let takes: Vec<_> = r.cells.iter().zip(&r.kept).filter(|x| !x.1).filter_map(|(c, _)| Some((*c.as_ref()?.first()?, 1.0))).collect();
            let kept = r.cells.iter().zip(&r.kept).filter(|x| *x.1).filter_map(|(c, _)| Some((*c.as_ref()?.first()?, 0.0)));
            let (at, secs) = if r.assembler { (At::Machine(assembler), RECIPES.assembly.get(&r.name).and_then(|w| w.first()).map_or(4.0, |w| w.secs as f64)) } else { (At::Hand, 0.0) };
            ways.entry(r.out.0).or_default().push(Way { takes: takes.into_iter().chain(kept).collect(), gives: r.out.1 as f64, also: vec![], at, secs });
        }
        for w in &RECIPES.works {
            let at = w.machine.map_or(At::Fire(w.heat as u16, w.crucible), At::Machine);
            let mut takes: Vec<_> = w.inputs().map(|(i, n)| (i, n as f64)).collect();
            takes.extend(w.mould.map(|m| (m, 0.0)));
            let outs: Vec<(u16, f64)> = w.outputs().map(|o| (o.0, o.1 as f64)).chain(w.leaves.map(|l| (l, 1.0))).collect();
            for (k, o) in outs.iter().enumerate() {
                let also = outs.iter().enumerate().filter(|x| x.0 != k).map(|x| *x.1).collect();
                ways.entry(o.0).or_default().push(Way { takes: takes.clone(), gives: o.1, also, at, secs: w.secs as f64 });
            }
        }
        Run { lands: HashSet::new(), ways, stock: HashMap::new(), owned: HashMap::new(), tools: HashSet::new(), seen: HashSet::new(), cost: HashMap::new(), step: Step::default(), missing: vec![] }
    }

    /// The machine a way is worked at and how many of it there are; None while there is none.
    fn place(&self, at: At) -> Option<(At, f64)> {
        match at {
            At::Hand => Some((at, 1.0)),
            At::Machine(m) => self.owned.get(&m).map(|n| (at, *n)),
            At::Fire(heat, crucible) => {
                let hot = |f: &&engine::recipes::FurnaceDef| if crucible { f.crucible.map_or(0.0, |c| c.1) } else { f.top };
                let mut v: Vec<_> = RECIPES.furnaces.iter().filter(|f| hot(f) >= heat as f32 && !RECIPES.machine(f.block)).filter_map(|f| Some((At::Machine(f.block), *self.owned.get(&f.block)?))).collect();
                v.sort_by(|a, b| b.1.total_cmp(&a.1));
                // (every fire hot enough burns at once, counted at the kind there are most of)
                Some((v.first()?.0, v.iter().map(|f| f.1).sum()))
            }
        }
    }

    /// Seconds to dig or pick up one of a thing found at home, with the tools there are; None: it is only made.
    fn found(&self, i: u16) -> Option<f64> {
        if name(i) == "crude oil bucket" {
            return self.owned.contains_key(&id("oil derrick")).then_some(1.0);
        }
        let dig = |b: &engine::blocks::Def| self.tools.iter().filter_map(|t| engine::items::tool(Some(Stack::new(*t, 1)))).filter(|t| t.fits(b)).map(|t| engine::edit::block_time(b, Some(t)) as f64).fold(b.hardness as f64, f64::min) + HANDS.dig;
        if !COSTS.worlds(i).is_none_or(|w| w.iter().all(|b| self.lands.contains(b))) {
            return None;
        }
        let rubble = |r: u16| BLOCKS.get(r).and_then(|b| Some((b, BLOCKS.get(b.rubble_of?)?)));
        if let Some((r, rock)) = rubble(i) {
            return Some(dig(rock) + dig(r));
        }
        // what a rock's rubble gives in place of itself (coal)
        for b in (1..5000).filter_map(|b| BLOCKS.get(b)) {
            if let Some(y) = b.yields.as_ref().filter(|y| ITEMS.named(&y.0) == Some(i)) {
                return Some((dig(b) + b.rubble.and_then(|r| BLOCKS.get(r)).map_or(0.0, dig)) / y.1 as f64);
            }
        }
        match BLOCKS.get(i) {
            Some(b) if ["sand", "clay", "bog iron", "bauxite", "copper gravel", "tin gravel", "dirt", "gravel"].contains(&b.name.as_str()) || b.name.ends_with("log") => Some(dig(b)),
            _ if !self.ways.contains_key(&i) => Some(HANDS.pick),
            _ => None,
        }
    }

    /// The cheapest way to every thing with the machines there are: seconds of hands, and a third of the machines'.
    fn price(&mut self) {
        self.cost.clear();
        let all: HashSet<u16> = self.ways.iter().flat_map(|(o, w)| w.iter().flat_map(|w| w.takes.iter().map(|t| t.0)).chain([*o])).collect();
        for &i in &all {
            if let Some(s) = self.found(i) {
                // (its way there, shared by a haul)
                self.cost.insert(i, (s + 2.0 * far(i).0 / HANDS.walk / HAUL, None));
            }
        }
        loop {
            let mut moved = false;
            for (&out, ways) in &self.ways {
                for (k, w) in ways.iter().enumerate() {
                    let Some((_, n)) = self.place(w.at) else { continue };
                    let Some(sum) = w.takes.iter().map(|t| Some(self.cost.get(&t.0)?.0 * t.1)).sum::<Option<f64>>() else { continue };
                    let c = (sum + w.secs / n / 3.0 + 0.2) / w.gives;
                    if self.cost.get(&out).is_none_or(|old| c < old.0 - 1e-9) {
                        self.cost.insert(out, (c, Some(k)));
                        moved = true;
                    }
                }
            }
            if !moved {
                return;
            }
        }
    }

    fn hand(&mut self, what: &'static str, s: f64) {
        *self.step.hands.entry(what).or_default() += s;
    }

    /// Has `n` of a thing: from the chest, dug, or made.
    fn need(&mut self, i: u16, n: f64) {
        let have = self.stock.get(&i).copied().unwrap_or(0.0);
        let short = n - have;
        if short <= 1e-6 {
            return;
        }
        let Some(&(_, way)) = self.cost.get(&i) else {
            self.missing.push(name(i).into());
            self.stock.insert(i, n);
            return;
        };
        let Some(k) = way else { return self.dig(i, short) };
        let w = self.ways[&i][k].clone();
        let times = (short / w.gives).ceil();
        for &(t, each) in &w.takes {
            self.need(t, (times * each).max(1.0));
            // (made one after another: what one part used of another's is made again)
            *self.stock.entry(t).or_default() -= times * each;
        }
        *self.stock.entry(i).or_default() += times * w.gives;
        for &(a, each) in &w.also {
            *self.stock.entry(a).or_default() += times * each;
        }
        *self.step.made.entry(i).or_default() += times * w.gives;
        *self.step.runs.entry((i, k)).or_default() += times;
        if let Some((at, count)) = self.place(w.at).filter(|p| p.0 != At::Hand) {
            *self.step.at.entry(at).or_default() += times * w.secs / count;
        }
    }

    /// The hands' share of a step, once it is known what it takes in all: a recipe is laid out once and an ore gone for once, not once
    /// for every part that wants it.
    fn work(&mut self) {
        for ((i, k), times) in self.step.runs.clone() {
            let w = &self.ways[&i][k];
            if w.at == At::Hand {
                self.step.crafts += 1;
                self.hand("crafting", HANDS.craft + times * 0.2);
                continue;
            }
            let loads = w.takes.iter().map(|t| times * t.1 / ITEMS.stack(t.0) as f64).fold(times * w.gives / ITEMS.stack(i) as f64, f64::max).ceil();
            self.step.loads += loads;
            self.hand("feeding machines", loads * HANDS.load);
        }
        for (i, n) in self.step.dug.clone() {
            self.hand("walking", 2.0 * far(i).0 / HANDS.walk * (n / 1024.0).ceil());
        }
    }

    fn dig(&mut self, i: u16, short: f64) {
        let (away, down) = far(i);
        let drill = self.owned.contains_key(&id("mining drill"));
        let n = if away > 200.0 && name(i) != "latex" { short.max(if drill { 3.0 * HAUL } else { HAUL }) } else { short.ceil() };
        if name(i) == "crude oil bucket" {
            *self.step.at.entry(At::Machine(id("oil derrick"))).or_default() += n * 30.0;
            self.hand("feeding machines", n * 3.0);
        } else {
            let first = self.seen.insert(i);
            if first && down > 0.0 {
                let rock = self.found(id("granite rubble")).unwrap_or(8.0);
                self.hand("finding ore", HANDS.strike + down * 2.0 * rock);
            }
            // a mining drill takes the big loads, at the server's three times a hand's speed; two cells in three of its tunnel are ore in a
            // vein or a seam two metres thick
            let each = self.found(i).unwrap_or(HANDS.pick);
            if drill && n > 64.0 && away > 200.0 {
                *self.step.at.entry(At::Machine(id("mining drill"))).or_default() += n * BLOCKS.get(i).and_then(|b| BLOCKS.get(b.rubble_of?)).map_or(5.0, |b| b.hardness as f64) / 3.0 * 1.5 / self.owned[&id("mining drill")];
                self.hand("digging", 90.0 * (n / 96.0).ceil());
            } else {
                self.hand("digging", n * each);
            }
        }
        *self.step.dug.entry(i).or_default() += n;
        *self.stock.entry(i).or_default() += n;
    }

    /// The step's list made; machines and tools among it stand and are held from here on.
    fn go(&mut self, list: &[(&str, f64)]) -> Step {
        self.step = Step::default();
        self.price();
        for &(n, count) in list {
            let i = id(n);
            let parts = costs::pieces(i);
            let machine = parts.is_some() || self.ways.values().flatten().any(|w| w.at == At::Machine(i)) || RECIPES.furnaces.iter().any(|f| f.block == i) || ["mining drill", "oil derrick"].contains(&n);
            for (p, k) in parts.clone().unwrap_or(vec![(i, 1.0)]) {
                self.need(p, k * count);
                if n != "bucket" {
                    *self.stock.entry(p).or_default() -= k * count;
                }
                if machine || BLOCKS.get(p).is_some_and(|b| b.solid) {
                    self.hand("building", k * count * HANDS.place);
                }
            }
            if machine {
                *self.owned.entry(i).or_default() += count;
                self.price();
            }
            if engine::items::tool(Some(Stack::new(i, 1))).is_some() {
                self.tools.insert(i);
                self.stock.insert(i, 1.0);
                self.price();
            }
        }
        // (a ship hands back the canisters it is filled from; a gantry's rocket does not)
        if list.iter().any(|x| x.0 == "fuel tank") {
            let full = list.iter().find(|x| x.0 == "propellant canister").map_or(0.0, |x| x.1);
            *self.stock.entry(id("empty canister")).or_default() += full;
        }
        self.work();
        std::mem::take(&mut self.step)
    }
}

fn main() {
    let ask = std::env::args().nth(1);
    let mut r = Run::new();
    let (mut best, mut slow, mut pages) = (0.0, 0.0, 0);
    let (mut hands, mut machines): (BTreeMap<&str, f64>, BTreeMap<At, f64>) = Default::default();
    let mut dug = 0.0;
    println!("{:<20} {:>7} {:>8} {:>8} {:>7} {:>7} {:>6}  {:>13}  longest at a machine", "step", "hands m", "longest", "all mach", "dug", "crafts", "loads", "so far, h");
    for (step, list) in PLAN {
        assert!(JOURNAL.index(step).is_some(), "no journal page '{step}'");
        if let Some((_, b)) = LANDS.iter().find(|l| l.0 == *step) {
            r.lands.insert(BODIES.iter().position(|x| x.name == *b).unwrap());
        }
        let s = r.go(list);
        let (h, long, all) = (s.hands.values().sum::<f64>(), s.at.values().copied().fold(0.0, f64::max), s.at.values().sum::<f64>());
        let at = |a: &At| if let At::Machine(m) = a { name(*m) } else { "" };
        // the best hands work on while the machines run; the others stand by the step's slowest machine
        best += h.max(long);
        slow += h + long;
        pages += 1;
        dug += s.dug.values().sum::<f64>();
        s.hands.iter().for_each(|(k, v)| *hands.entry(k).or_default() += v);
        s.at.iter().for_each(|(k, v)| *machines.entry(*k).or_default() += v);
        let top = s.at.iter().max_by(|a, b| a.1.total_cmp(b.1)).map_or(String::new(), |(a, v)| format!("{} {:.0} min", at(a), v / 60.0));
        println!("{step:<20} {:>7.1} {:>8.1} {:>8.1} {:>7.0} {:>7} {:>6.0}  {:>5.1} to {:>4.1}  {top}", h / 60.0, long / 60.0, all / 60.0, s.dug.values().sum::<f64>(), s.crafts, s.loads, best / 3600.0, slow / 3600.0);
        if ask.as_deref() == Some("upgrades") {
            for (b, n, s) in BOOSTS.iter().flat_map(|b| b.steps.iter().enumerate().map(move |(n, s)| (b, n + 1, s))).filter(|x| JOURNAL.entries[x.2.after].name == *step) {
                let list: Vec<(&str, f64)> = s.cost.iter().map(|&(i, k)| (name(i), k as f64)).collect();
                let t = r.go(&list);
                let (h, long) = (t.hands.values().sum::<f64>(), t.at.values().copied().fold(0.0, f64::max));
                best += h.max(long);
                slow += h + long;
                println!("    + {} {n}: {}; {:.1} min of hands, {:.1} at a machine", b.title, b.says(n as u8), h / 60.0, long / 60.0);
            }
        }
        if ask.as_deref() == Some(step) {
            for (t, m) in [("dug", &s.dug), ("made", &s.made)] {
                let mut v: Vec<_> = m.iter().collect();
                v.sort_by(|a, b| b.1.total_cmp(a.1));
                println!("  {t}: {}", v.iter().map(|(i, n)| format!("{n:.0} {}", name(**i))).collect::<Vec<_>>().join(", "));
            }
            println!("  at machines, min: {}", s.at.iter().map(|(a, v)| format!("{} {:.1}", at(a), v / 60.0)).collect::<Vec<_>>().join(", "));
            println!("  hands, min: {}", s.hands.iter().map(|(a, v)| format!("{a} {:.1}", v / 60.0)).collect::<Vec<_>>().join(", "));
        }
    }
    println!("\n{pages} steps, {dug:.0} things dug; hands, h: {}", hands.iter().map(|(a, v)| format!("{a} {:.1}", v / 3600.0)).collect::<Vec<_>>().join(", "));
    println!("machines, h: {}", machines.iter().filter(|m| *m.1 > 300.0).map(|(a, v)| format!("{} {:.1}", if let At::Machine(m) = a { name(*m) } else { "" }, v / 3600.0)).collect::<Vec<_>>().join(", "));
    if !r.missing.is_empty() {
        println!("NO WAY with the machines there are: {}", r.missing.join(", "));
    }
}
