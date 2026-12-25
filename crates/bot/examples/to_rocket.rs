//! From the first circuit to the first rocket and on to the fusion engine (one of each thing, at home), played by a bot by the survival rules on the player protocol: every machine crafted from raw
//! things, stood on one busway, loaded and emptied through its window, and waited for.
//!   to_rocket [seed=1337] [planet=1536]     as fast as the PC goes, a JSON line a step in game time
//!   to_rocket keep=1, then from=out/to_rocket-5     saves after each step, and carries on after the fifth
//! What the land gives (`RAW`: ores, ingots of the Steam Age's metals, wood, crude) is handed out by `/give` and counted, and so is the Steam
//! Age's workshop (`HAD`): `playthrough` plays that part. Nothing else is given. It walks by teleports charged at walking speed.
//! A machine that stands still for longer than its work takes ends the run with what its window says.

// the engine's prints, which outlive their reader (std's abort the process when the pipe closes)
#[macro_use(println)]
extern crate engine;

use bot::{Bot, Cmd};
use engine::blocks::BLOCKS;
use engine::furnace::{Furnace, CRUCIBLE, FUEL, INS, MOULD, OUTS};
use engine::items::{Slot, CRAFT_AT, HOTBAR, ITEMS, WORN};
use engine::multiblocks::{self, MULTIBLOCKS};
use engine::net::{ToServer, TICK_HZ};
use engine::phys;
use engine::recipes::RECIPES;
use engine::world::{Block, World};
use glam::{DVec3, IVec3};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::mpsc::channel;

/// What is dug, tapped, pumped or was smelted by the hundred before this age.
const RAW: &[&str] = &[
    "copper ingot", "iron ingot", "steel ingot", "tin ingot", "lead ingot", "gold nugget", "bauxite", "fluorite rubble", "galena rubble", "quartzite rubble", "coal lump", "charcoal", "coke", "bronze ingot", "bronze cog", "latex", "oak log",
    "stick", "clay", "sand", "loose stone", "plant fibre", "leather", "hide", "water bucket", "crude oil bucket", "stone rubble", "flint", "solder", "bucket", "limestone rubble", "water tank",
];
/// The workshop the Steam Age leaves, and the first generator with its fuel.
const HAD: &[(&str, u16)] = &[
    ("workbench", 1), ("blast furnace", 1), ("trip hammer", 1), ("crusher", 1), ("sawmill", 1), ("wire drawer", 1), ("vacuum pump", 1), ("bloomery", 1), ("campfire", 1), ("bow drill", 1), ("tinder", 32),
    ("steel hammer", 2), ("copper saw", 2), ("crucible", 2), ("chest", 24), ("diesel generator", 1), ("diesel", 32), ("steel pick", 1), ("cooked meat", 32), ("copper wrench", 1),
];
/// The journal's main steps from here to the rocket, and what is made at each.
const PLAN: &[(&str, &[(&str, u16)])] = &[
    ("copper-cable", &[("copper cable", 6)]),
    ("electric-lamp", &[("electric lamp", 1)]),
    ("chemical-reactor", &[("chemical reactor", 1)]),
    ("lead-acid-battery", &[("lead-acid battery", 1)]),
    ("mining-drill", &[("mining drill", 1)]),
    ("machine-shop", &[("lathe", 1), ("milling machine", 1), ("arc welder", 1)]),
    ("oil-derrick", &[("oil derrick", 1)]),
    ("refinery-column", &[("refinery column", 1), ("bitumen", 1)]),
    ("diesel-generator", &[("diesel generator", 3), ("electric furnace", 1)]),
    ("aluminium", &[("aluminium smelter", 1), ("aluminium ingot", 32)]),
    ("arc-furnace", &[("arc furnace", 1), ("silicon", 1)]),
    ("assembler", &[("assembler", 1)]),
    ("machine-works", &[("machine works", 1)]),
    ("crystal-puller", &[("crystal puller", 1), ("silicon wafer", 16)]),
    ("chip-fab", &[("chip fab", 1), ("chip", 16)]),
    ("compute-box", &[("compute box", 1)]),
    ("induction-furnace", &[("induction furnace", 1), ("steel ingot", 32)]),
    ("batch-shaping", &[("hydraulic press", 1), ("extruder", 1)]),
    ("electrolyser", &[("electrolyser", 1)]),
    ("duralumin", &[("duralumin plate", 8)]),
    ("graphite", &[("graphite", 6)]),
    ("machining-centre", &[("machining centre", 1)]),
    ("composites", &[("autoclave", 1)]),
    ("turbopump", &[("turbopump", 1)]),
    ("rocket-works", &[("rocket works", 1)]),
    ("engine-core", &[("engine core", 1)]),
    ("cockpit-parts", &[("guidance unit", 1)]),
    ("propellant-canister", &[("cryocooler", 1), ("propellant canister", 8)]),
    ("first-launch", &[("launch gantry", 1), ("mission control", 1), ("carrier rocket", 1), ("survey satellite", 1)]),
    // From here on one of each thing: what a step takes a hundred of is worked once, and the rest given (`SPARE`).
    ("satellites", &[("mapping satellite", 1), ("weather satellite", 1), ("power satellite", 1), ("relay satellite", 1), ("rectenna", 1)]),
    ("space-station", &[("station module", 1)]),
    ("space-suit", &[("space suit", 1), ("oxygen tank", 3)]),
    ("first-flight", &[("carrier rocket", 1), ("crew capsule", 1)]),
    ("luna-probe", &[("luna probe", 1)]),
    ("spaceship", &[("launch pad", 2), ("cockpit", 1), ("ship engine", 1), ("fuel tank", 1), ("ship hull", 4), ("ship window", 1), ("airlock hatch", 1), ("ship life support", 1), ("fuel loader", 1)]),
    ("luna-landing", &[("regolith harvester", 1), ("helium extractor", 1), ("habitat air unit", 1)]),
    ("solar-panel", &[("solar panel", 1)]),
    ("rare-earth-magnet", &[("rare earth magnet", 1), ("solar tracker", 1)]),
    ("titanium", &[("titanium plate", 8), ("titanium plating", 1)]),
    ("superconductors", &[("superconducting cable", 1)]),
    ("thorium-reactor", &[("thorium reactor interface", 1), ("shielded casing", 1), ("thorium fuel rod", 1)]),
    ("lunar-armour", &[("lunar armour", 1)]),
    ("mass-driver", &[("mass driver interface", 1), ("driver coil", 1), ("cargo catcher", 1)]),
    ("space-elevator", &[("space elevator interface", 1), ("anchor footing", 4), ("elevator desk", 1), ("elevator cabin", 1), ("tether spool", 2), ("tether deployer", 1), ("climber car", 1)]),
    ("pod-pads", &[("pod pad", 1), ("docking clamp", 1)]),
    ("huge-ship", &[("large ship engine interface", 1), ("engine frame", 8)]),
    ("sabatier-reactor", &[("sabatier reactor interface", 1), ("bus casing", 1), ("air intake", 1)]),
    ("methalox", &[("methalox propellant", 1), ("solid booster charge", 4), ("empty methane rocket", 1), ("storm suit", 1)]),
    ("mirror-suit", &[("mirror suit", 1)]),
    ("solar-furnace", &[("solar furnace", 1), ("solar dish", 1)]),
    ("samarium-cobalt-magnet", &[("samarium-cobalt magnet", 8), ("magnet motor", 1)]),
    ("cargo-robots", &[("robot station", 1), ("cargo robot", 1), ("supply chest", 1), ("request chest", 1)]),
    ("builder-robots", &[("builder robot", 1)]),
    ("shocked-iron", &[("iridium", 9), ("iridium mining drill", 1)]),
    ("isotope-column", &[("isotope column", 1), ("deuterium", 32)]),
    ("fusion-reactor", &[("fusion cell", 1), ("fusion reactor interface", 1), ("fusion casing", 2)]),
    ("magnetic-nozzle", &[("magnetic nozzle", 1), ("radiator panel", 4)]),
    ("fusion-drive", &[("fusion drive core", 1)]),
    ("fusion-engine", &[("plasma injector", 1), ("fusion engine core", 1), ("fusion ship engine interface", 1)]),
];
/// What another world gives, from the step that lands there on: dug there, or worked by its own sun or air (hydrogen: what is left of the
/// water the suit's oxygen was made of).
const FAR: &[(&str, &[&str])] = &[
    ("luna-landing", &["regolith", "mare regolith", "ilmenite rubble", "merrillite rubble", "helium-3", "taenite", "pitchblende rubble", "hydrogen tank"]),
    ("sabatier-reactor", &["perchlorate salt", "methane tank"]),
    ("solar-furnace", &["samarium", "cobalt", "hollow dust", "oldhamite rubble", "sulfide ceramic"]),
    ("shocked-iron", &["shocked iron rubble"]),
    ("isotope-column", &["heavy ice"]),
];
/// Of a step's parts by the dozen, made one after another by the same work: all but these many are given.
const SPARE: &[(&str, u32)] = &[("fusion casing", 2), ("field coil", 2), ("fusion drive core", 1), ("magnetic nozzle", 1), ("plasma injector", 1), ("superconducting tape", 16), ("samarium-cobalt magnet", 8), ("titanium plate", 8)];
/// Where the bus bars end, cells from the yard's corner.
const BUS: i32 = 74;
/// What the chip fab's room is walled with.
const WALL: &str = "planks";

type Res<T = ()> = Result<T, String>;

fn id(n: &str) -> u16 {
    ITEMS.named(n).unwrap_or_else(|| panic!("no '{n}'"))
}
fn name(m: u16) -> &'static str {
    if m == 0 { "air" } else { ITEMS.name(m) }
}

/// One way to a thing: by hand (`at` None) or in a machine.
#[derive(Clone)]
struct Way { name: String, takes: Vec<(u16, u16)>, kept: Vec<u16>, gives: u16, at: Option<u16>, choice: bool, secs: f32, heat: f32, row: Option<usize> }

struct Run {
    s: server::Server,
    b: Bot,
    ticks: u64,
    ways: HashMap<u16, Vec<Way>>,
    cost: HashMap<u16, (f64, Option<usize>)>,
    /// The yard's corner: the bus runs along +i from it, machines of one block on its -j side, multiblocks on its +j side.
    yard: Block,
    /// Machines standing, by the block that works.
    stands: HashMap<u16, Vec<Block>>,
    /// The next free places along both sides.
    small: i32,
    large: i32,
    chests: Vec<(Block, Vec<Slot>)>,
    given: BTreeMap<&'static str, u64>,
    /// Seconds waited at each machine, and this step's.
    waits: BTreeMap<&'static str, f64>,
    walked: f64,
    crafts: u32,
    last: f64,
    /// The steps done, and whether each is saved (`keep=1`).
    step: usize,
    keep: bool,
}

impl Run {
    fn secs(&self) -> f64 {
        self.ticks as f64 / TICK_HZ
    }
    fn tick(&mut self) {
        self.b.tick();
        self.s.tick();
        self.ticks += 1;
        if let Some(why) = self.b.died.take() {
            println!("{{\"t\":{:.0},\"died\":{why:?}}}", self.secs());
            std::process::exit(1);
        }
    }
    fn wait(&mut self, s: f64) {
        (0..(s * TICK_HZ).ceil() as u64).for_each(|_| self.tick());
    }
    fn act(&mut self, c: Cmd) {
        self.b.exec(&c);
        self.tick();
        while self.b.busy() {
            self.tick();
        }
        self.wait(0.1);
    }
    fn say(&self, line: &str) {
        println!("{{\"t\":{:.0},\"say\":{line:?}}}", self.secs());
    }
    fn w(&self) -> &World {
        self.b.world.as_ref().expect("welcomed")
    }
    fn at(&self, b: Block) -> DVec3 {
        self.w().block_centre(b) - self.b.pos
    }
    fn cell(&self, x: i32, y: i32, z: i32) -> Block {
        Block { pos: self.yard.pos + IVec3::new(x, y, z), ..self.yard }
    }
    fn stands_in(&self, b: Block) -> &'static str {
        name(engine::edit::turned_of(self.w().block(b)))
    }

    /// To stand in `b`.
    fn go(&mut self, b: Block) {
        let w = self.w();
        let c = w.block_centre(b);
        let p = c - phys::up(w, c) * 0.45;
        let d = p.distance(self.b.pos);
        if d < 0.8 {
            return;
        }
        self.walked += d;
        self.wait(d / phys::WALK);
        self.b.exec(&Cmd::Spawn(p));
        self.wait(0.1);
        self.b.exec(&Cmd::Walk(DVec3::ZERO));
        self.wait(0.3);
    }
    /// Within reach of `b`, in the lane its side of the bus has.
    fn near(&mut self, b: Block) {
        let d = b.pos - self.yard.pos;
        let c = if d.y <= -8 { self.cell(d.x, -7, 0) } else if d.y < 0 { self.cell(d.x, -3, 0) } else { self.cell(d.x - if self.stands_in(b) == "chip fab" { 3 } else { 1 }, d.y, 0) };
        self.go(c);
    }

    fn pack(&self, i: u16) -> u32 {
        self.b.slots.iter().take(CRAFT_AT).flatten().filter(|s| s.item == i).map(|s| s.n as u32).sum()
    }
    fn stored(&self, i: u16) -> u32 {
        self.chests.iter().flat_map(|c| c.1.iter().flatten()).filter(|s| s.item == i).map(|s| s.n as u32).sum()
    }
    fn have(&self, i: u16) -> u32 {
        self.pack(i) + self.stored(i)
    }
    fn free(&self) -> Vec<usize> {
        engine::items::usable(&self.b.slots).filter(|&k| k != WORN && self.b.slots[k].is_none()).collect()
    }

    /// Room for `n` more stacks in the pack: what `keep` does not name goes in the yard's chests.
    fn tidy(&mut self, n: usize, keep: &[u16]) -> Res {
        if self.free().len() >= n {
            return Ok(());
        }
        self.act(Cmd::Close);
        for k in 0..CRAFT_AT {
            let Some(st) = self.b.slots[k].filter(|s| !keep.contains(&s.item) && s.payload == 0) else { continue };
            if k == WORN || ["bow drill", "tinder", "steel hammer", "copper saw", "steel pick"].contains(&name(st.item)) {
                continue;
            }
            let Some((c, slot)) = self.chests.iter().enumerate().find_map(|(c, (_, v))| Some((c, v.iter().position(Option::is_none)?))) else { return Err("all chests are full".into()) };
            let at = self.chests[c].0;
            self.near(at);
            self.act(Cmd::Put(k as u16, self.at(at), slot as u16, st.n));
            if self.b.slots[k].is_some() {
                return Err(format!("a chest refuses {} {}", st.n, name(st.item)));
            }
            self.chests[c].1[slot] = Some(st);
        }
        if self.free().len() < n { Err(format!("no room in the pack: {} slots free", self.free().len())) } else { Ok(()) }
    }

    /// `n` of `i` in the pack, out of the chests.
    fn fetch(&mut self, i: u16, n: u32) -> Res {
        while self.pack(i) < n {
            let (c, slot) = self.chests.iter().enumerate().find_map(|(c, (_, v))| Some((c, v.iter().position(|s| s.is_some_and(|s| s.item == i))?))).ok_or(format!("{} short: {} of {n}", name(i), self.pack(i)))?;
            let st = self.chests[c].1[slot].unwrap();
            let to = *self.free().first().ok_or("the pack is full")?;
            let at = self.chests[c].0;
            self.near(at);
            self.act(Cmd::Take(self.at(at), slot as u16, to as u16, st.n));
            if self.b.slots[to].is_none() {
                return Err(format!("a chest does not give {} {}", st.n, name(i)));
            }
            self.chests[c].1[slot] = None;
        }
        Ok(())
    }

    fn give(&mut self, n: &'static str, count: u32) -> Res {
        let i = id(n);
        *self.given.entry(n).or_default() += count as u64;
        let mut left = count;
        while left > 0 {
            let k = left.min(ITEMS.stack(i) as u32);
            self.tidy(3, &[i])?;
            let had = self.pack(i);
            self.act(Cmd::Say(format!("/give {n} {k}")));
            self.wait(0.2);
            if self.pack(i) != had + k {
                return Err(format!("/give {n} {k}: {had}, then {}", self.pack(i)));
            }
            left -= k;
        }
        Ok(())
    }

    fn hold(&mut self, i: u16) -> Res {
        self.fetch(i, 1)?;
        let k = self.b.slots.iter().position(|s| s.is_some_and(|s| s.item == i)).unwrap();
        let k = if k < HOTBAR { k } else {
            let to = (0..HOTBAR).find(|&h| self.b.slots[h].is_none()).unwrap_or(HOTBAR - 1);
            let n = self.b.slots[k].unwrap().n;
            self.act(Cmd::Shift(k as u16, to as u16, n));
            to
        };
        self.act(Cmd::Hold(k as u8));
        Ok(())
    }

    /// `i` stood in `b`, from the cell it stands in, looking along the bus.
    fn place(&mut self, i: u16, b: Block) -> Res {
        self.hold(i)?;
        let ahead = Block { pos: self.w().block_at(self.b.pos).pos + IVec3::X * 3, ..b };
        self.act(Cmd::Look(self.at(ahead)));
        self.act(Cmd::Place(self.at(b), i));
        self.wait(0.2);
        if self.w().block(b) == 0 { Err(format!("{} could not be placed", name(i))) } else { Ok(()) }
    }

    /// The machine `m` (a multiblock by its working block) built on the line of what the pack holds.
    fn build(&mut self, m: u16) -> Res {
        let at = if let Some(p) = MULTIBLOCKS.named(name(m)) {
            let cells: Vec<(IVec3, u16)> = p.cells(0).map(|(d, ps)| (d, ps[0].placed(0))).collect();
            let (lo, deep) = (cells.iter().map(|c| c.0.y).min().unwrap(), cells.iter().map(|c| c.0.x).max().unwrap() + 1);
            let (x, y) = (self.large, 1 - lo);
            self.large += deep + 3;
            if x + deep > BUS {
                return Err("the yard is full".into());
            }
            let heart = self.cell(x, y, 0);
            // (its front first, then the walls, from one step before it and from over it for the far ones)
            self.go(self.cell(x - 1, y, 0));
            self.place(cells.iter().find(|c| c.0 == IVec3::ZERO).unwrap().1, heart)?;
            for (d, i) in cells.iter().filter(|c| c.0 != IVec3::ZERO) {
                let b = Block { pos: heart.pos + *d, ..heart };
                if self.at(b).length() > 4.0 {
                    self.go(self.cell(x + d.x + 1, y - lo + 1, 0));
                }
                self.place(*i, b)?;
            }
            self.wait(0.5);
            let formed = self.w().block(heart);
            if !multiblocks::heart(formed).is_some_and(|h| h.2) {
                return Err(format!("the {} did not form: {}", name(m), name(formed)));
            }
            if name(m) == "refinery column" {
                self.go(self.cell(x - 1, y, 0));
                self.place(id("bus bar"), self.cell(x, 0, 1))?;
            }
            if name(m) == "arc furnace" {
                self.cooling(x, y)?;
            }
            heart
        } else if name(m) == "chip fab" {
            self.fab(m)?
        } else {
            let wide = if name(m) == "crystal puller" { 3 } else { 2 };
            let b = self.cell(self.small, -1, 0);
            self.small += wide;
            self.go(self.cell(b.pos.x - self.yard.pos.x, -3, 0));
            self.place(m, b)?;
            if self.stands_in(b) != name(m) {
                return Err(format!("{} placed, {} stands there", name(m), self.stands_in(b)));
            }
            if name(m) == "crystal puller" {
                self.place(id("vacuum pump"), Block { pos: b.pos + IVec3::X, ..b })?;
            }
            b
        };
        self.stands.entry(m).or_default().push(at);
        self.say(&format!("{} stands", name(m)));
        self.price();
        Ok(())
    }

    /// The chip fab in its sealed room as the guide has it: against the bus, a vacuum pump on its face and an air filter in the wall over the
    /// bus, both of them on it; the room is one step deep in front of the fab.
    fn fab(&mut self, m: u16) -> Res<Block> {
        let x = self.large + 2;
        self.large += 10;
        if x + 5 > BUS {
            return Err("the yard is full".into());
        }
        let b = self.cell(x, 2, 0);
        self.go(self.cell(x - 2, 2, 0));
        self.place(m, b)?;
        self.wait(0.5);
        if self.stands_in(self.cell(x + 3, 4, 3)) != "chip fab body" {
            return Err("the chip fab stands without its body".into());
        }
        self.place(id("vacuum pump"), self.cell(x - 1, 1, 0))?;
        self.place(id("air filter"), self.cell(x - 1, 0, 1))?;
        let wall = id(WALL);
        let sides = (-1..4).flat_map(|d| (1..4).map(move |z| (d, 0, z)).chain((0..4).map(move |z| (d, 5, z))));
        let ends = (1..5).flat_map(|y| (0..4).map(move |z| (4, y, z)));
        let roof = (-1..4).flat_map(|d| (1..5).map(move |y| (d, y, 4)));
        let front = (1..5).flat_map(|y| (0..4).map(move |z| (-2, y, z)));
        for (d, y, z) in sides.chain(ends).chain(roof).chain(front).filter(|c| *c != (-1, 0, 1)).collect::<Vec<_>>() {
            let from = match (d, y, z) {
                (_, _, 4) => (if d < 2 { d + 2 } else { d - 2 }, 2, 5),
                (_, 0, _) => (d, -2, 0),
                (_, 5, _) => (d, 7, 0),
                (4, ..) => (6, y, 0),
                _ => (-4, y, 0),
            };
            self.go(self.cell(x + from.0, from.1, from.2));
            self.place(wall, self.cell(x + d, y, z))?;
        }
        self.go(self.cell(x - 3, 2, 0));
        Ok(b)
    }

    /// The arc furnace's loop as the guide has it: pipes over its roof, radiators beside them, filled by the bucket.
    fn cooling(&mut self, x: i32, y: i32) -> Res {
        self.go(self.cell(x - 1, y, 0));
        for (dx, dy, what) in (0..3).flat_map(|dx| [(dx, -1, "copper pipe"), (dx, 0, "copper pipe"), (dx, 1, "copper pipe"), (dx, 2, "radiator")]) {
            let b = self.cell(x + dx, y + dy, 2);
            if self.at(b).length() > 4.0 {
                self.go(self.cell(x + dx + 1, y + 2, 0));
            }
            self.place(id(what), b)?;
        }
        // (poured into the cell over the line's first pipe)
        let b = self.cell(x, y - 1, 3);
        self.go(self.cell(x - 1, y, 0));
        for _ in 0..3 {
            if self.pack(id("water bucket")) == 0 {
                self.give("water bucket", 1)?;
            }
            self.go(self.cell(x - 1, y, 0));
            self.hold(id("water bucket"))?;
            let refused = self.b.refused;
            self.act(Cmd::Bucket(self.at(b), false));
            self.wait(0.5);
            self.say(&format!("water poured on the arc furnace's pipe: refused {}, {} water buckets left", self.b.refused - refused, self.pack(id("water bucket"))));
        }
        Ok(())
    }

    /// What the land gives, and the worlds reached by the step it is at.
    fn raws(&self) -> Vec<&'static str> {
        let at = |s: &str| PLAN.iter().position(|p| p.0 == s).unwrap();
        RAW.iter().chain(FAR.iter().filter(|f| self.step >= at(f.0)).flat_map(|f| f.1)).copied().collect()
    }

    /// The cheapest way to every thing with the machines that stand.
    fn price(&mut self) {
        let raws = self.raws();
        self.cost = raws.iter().map(|n| (id(n), (1.0, None))).collect();
        self.cost.insert(id("oak log"), (1.0, None));
        loop {
            let mut moved = false;
            for (&out, ways) in &self.ways {
                if raws.contains(&name(out)) {
                    continue;
                }
                for (k, w) in ways.iter().enumerate() {
                    if w.at.is_some_and(|m| !self.stands.contains_key(&m)) {
                        continue;
                    }
                    let Some(sum) = w.takes.iter().map(|t| Some(self.cost.get(&t.0)?.0 * t.1 as f64)).sum::<Option<f64>>() else { continue };
                    if w.kept.iter().any(|t| !self.cost.contains_key(t)) {
                        continue;
                    }
                    let c = (sum + w.secs as f64 / 30.0 + 0.1) / w.gives as f64;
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

    /// Has `n` of `i`: what it lacks given (`RAW`), crafted or worked, and what that takes first.
    fn need(&mut self, i: u16, n: u32, deep: usize) -> Res {
        self.eat()?;
        let have = self.have(i);
        if have >= n {
            return Ok(());
        }
        if deep > 24 {
            return Err(format!("no end to what {} takes", name(i)));
        }
        let first = PLAN.iter().position(|p| p.0 == "titanium").unwrap();
        if let Some((what, most)) = SPARE.iter().find(|s| self.step >= first && id(s.0) == i && n - have > s.1) {
            self.give(what, n - have - most)?;
            return self.need(i, n, deep + 1);
        }
        if let Some(raw) = self.raws().iter().find(|r| id(r) == i) {
            return self.give(raw, (n - have).next_multiple_of((ITEMS.stack(i) as u32).min(16)));
        }
        let Some(&(_, Some(k))) = self.cost.get(&i) else { return Err(format!("NO WAY to {} with the machines that stand: {:?}", name(i), self.ways.get(&i).map(|w| w.iter().map(|w| (&w.name, w.at.map(name), w.takes.iter().filter(|t| !self.cost.contains_key(&t.0)).map(|t| name(t.0)).collect::<Vec<_>>())).collect::<Vec<_>>()))) };
        let w = self.ways[&i][k].clone();
        let times = (n - have).div_ceil(w.gives as u32);
        self.takes(&w, times, deep)?;
        self.make(i, &w, times, deep)
    }
    /// Cooked meat when hungry.
    fn eat(&mut self) -> Res {
        if self.b.vitals.1 > 9 {
            return Ok(());
        }
        let meat = id("cooked meat");
        if self.have(meat) < 8 {
            self.give("cooked meat", 16)?;
        }
        self.fetch(meat, 1)?;
        self.hold(meat)?;
        for _ in 0..8 {
            if self.b.vitals.1 >= 18 {
                break;
            }
            self.act(Cmd::Eat);
            self.wait(1.0);
        }
        Ok(())
    }
    fn takes(&mut self, w: &Way, times: u32, deep: usize) -> Res {
        for _ in 0..12 {
            let short = w.takes.iter().map(|t| (t.0, t.1 as u32 * times)).chain(w.kept.iter().map(|t| (*t, 1))).find(|t| self.have(t.0) < t.1);
            let Some((i, n)) = short else { return Ok(()) };
            self.need(i, n, deep + 1).map_err(|e| format!("{e} < {}", w.name))?;
        }
        Err(format!("the parts of {} use each other up", w.name))
    }

    fn make(&mut self, i: u16, w: &Way, times: u32, deep: usize) -> Res {
        let mut left = times;
        while left > 0 {
            // (as many as a stack of each part and of what comes out)
            let most = w.takes.iter().map(|t| (ITEMS.stack(t.0) / t.1) as u32).chain([(ITEMS.stack(i) / w.gives) as u32]).min().unwrap().max(1);
            let n = left.min(most);
            let keep: Vec<u16> = w.takes.iter().map(|t| t.0).chain(w.kept.iter().copied()).chain([i]).collect();
            self.tidy(w.takes.len() + 5, &keep)?;
            for t in &w.takes {
                self.fetch(t.0, t.1 as u32 * n)?;
            }
            for t in &w.kept {
                self.fetch(*t, 1)?;
            }
            let had = self.pack(i);
            match w.at {
                None => self.craft(w, n)?,
                Some(_) => self.work(w, i, n, deep)?,
            }
            if self.pack(i) < had + n * w.gives as u32 {
                return Err(format!("{}: {} asked, {} came", w.name, n * w.gives as u32, self.pack(i) - had));
            }
            left -= n;
        }
        Ok(())
    }

    fn craft(&mut self, w: &Way, n: u32) -> Res {
        let r = &RECIPES.rows[w.row.unwrap()];
        self.crafts += 1;
        let bench = self.stands[&id("workbench")][0];
        self.near(bench);
        self.act(Cmd::Use(self.at(bench)));
        for (k, cell) in r.cells.iter().enumerate().filter_map(|(k, c)| Some((k, c.as_ref()?))) {
            let to = CRAFT_AT + k / r.w * 3 + k % r.w;
            let mut want = if r.kept[k] { 1 } else { n };
            while want > 0 {
                let from = (0..CRAFT_AT).find(|&s| self.b.slots[s].is_some_and(|s| cell.contains(&s.item))).ok_or(format!("{} short for {}", name(cell[0]), r.name))?;
                let st = self.b.slots[from].unwrap();
                let k = want.min(st.n as u32);
                self.act(Cmd::Shift(from as u16, to as u16, k as u16));
                want -= k;
            }
        }
        self.act(Cmd::Craft(n as u16));
        self.wait(0.2);
        self.act(Cmd::Close);
        self.wait(0.2);
        Ok(())
    }

    fn window(&mut self, b: Block) -> Res<Furnace> {
        self.act(Cmd::Use(self.at(b)));
        self.wait(0.3);
        self.b.furnace.as_ref().filter(|f| f.0 == b).map(|f| f.1.clone()).ok_or(format!("the window of the {} does not open", self.stands_in(b)))
    }
    fn put(&mut self, b: Block, slot: usize, i: u16, n: u32) -> Res {
        // (a bucket a line of pipes left part full is no machine's: thrown away for a full one)
        while let Some(s) = (0..CRAFT_AT).find(|&s| self.b.slots[s].is_some_and(|s| s.item == i && ITEMS.held_fluid(s).is_some_and(|h| h.1 > 0 && h.1 < engine::liquid::U))) {
            self.act(Cmd::Drop(s as u16, 1));
            self.wait(0.3);
            self.give(name(i), 1)?;
            self.near(b);
            self.window(b)?;
        }
        let mut left = n;
        while left > 0 {
            let from = (0..CRAFT_AT).find(|&s| self.b.slots[s].is_some_and(|s| s.item == i)).ok_or(format!("{} short for the {}", name(i), self.stands_in(b)))?;
            let k = left.min(self.b.slots[from].unwrap().n as u32);
            let had = self.pack(i);
            self.act(Cmd::Put(from as u16, self.at(b), slot as u16, k as u16));
            self.wait(0.1);
            if self.pack(i) + k != had {
                return Err(format!("the {} refuses {k} {} in slot {slot}: {:?}", self.stands_in(b), name(i), self.held(b)));
            }
            left -= k;
        }
        Ok(())
    }
    fn held(&self, b: Block) -> Vec<String> {
        self.b.furnace.iter().filter(|f| f.0 == b).flat_map(|f| f.1.slots.iter().enumerate()).filter_map(|(k, s)| s.map(|s| format!("{k}: {} {}", s.n, name(s.item)))).collect()
    }
    /// All of the slots `which` of the machine at `b` into the pack.
    fn empty(&mut self, b: Block, which: &[usize]) -> Res {
        for &k in which {
            while let Some(st) = self.b.furnace.as_ref().filter(|f| f.0 == b).and_then(|f| f.1.slots[k]) {
                let room = (0..CRAFT_AT).find(|&s| s != WORN && self.b.slots[s].is_some_and(|t| t.item == st.item && t.payload == st.payload && t.n + st.n <= ITEMS.stack(t.item)));
                let to = room.or(self.free().first().copied()).ok_or("the pack is full")?;
                let had = self.pack(st.item);
                self.act(Cmd::Take(self.at(b), k as u16, to as u16, st.n));
                self.wait(0.15);
                if self.pack(st.item) == had {
                    return Err(format!("the {} does not give {} {}", self.stands_in(b), st.n, name(st.item)));
                }
            }
        }
        Ok(())
    }

    /// The pipes of the yard with water in them: where, how full (percent) and how hot (C).
    fn water(&self) -> String {
        let mut v: Vec<_> = self.b.pipes.iter().map(|(b, p)| ((b.pos - self.yard.pos).to_array(), p.0, p.1)).collect();
        v.sort();
        format!("{v:?}")
    }

    /// What each generator holds, and how much of the line is left: a melted cable or an empty tank stops every machine.
    fn power(&mut self) -> Result<String, String> {
        let mut tanks = Vec::new();
        for b in self.stands.get(&id("diesel generator")).cloned().unwrap_or_default() {
            self.near(b);
            let f = self.window(b)?;
            tanks.push(format!("{} (lit: {})", f.slots[FUEL].map_or(0, |s| s.n), f.burning()));
        }
        let line = (0..BUS as i32).filter(|&x| self.stands_in(self.cell(x, 0, 0)) == "busway").count();
        Ok(format!("generators' cans {tanks:?}, {line} of {BUS} m of the line stand, notes {:?}", &self.b.notes[self.b.notes.len().saturating_sub(6)..]))
    }

    /// Diesel in every generator that runs low.
    fn refuel(&mut self) -> Res {
        for b in self.stands.get(&id("diesel generator")).cloned().unwrap_or_default() {
            self.near(b);
            let f = self.window(b)?;
            if f.slots[FUEL].is_none_or(|s| s.n < 8) {
                if self.have(id("diesel")) < 16 {
                    self.give("diesel", 32)?;
                    self.near(b);
                }
                self.fetch(id("diesel"), 8)?;
                self.near(b);
                self.window(b)?;
                self.put(b, FUEL, id("diesel"), 8)?;
            }
            self.act(Cmd::Close);
        }
        Ok(())
    }

    fn work(&mut self, w: &Way, i: u16, n: u32, _deep: usize) -> Res {
        let m = w.at.unwrap();
        if BLOCKS.get(m).is_some() && engine::power::MACHINES.of(m).is_some() {
            self.refuel()?;
        }
        let b = *self.stands[&m].last().unwrap();
        self.near(b);
        self.window(b)?;
        // (what another work left)
        let all: Vec<usize> = INS.iter().chain(&OUTS).chain(&[MOULD, CRUCIBLE]).copied().collect();
        self.empty(b, &all)?;
        if w.choice {
            self.b.link.send(ToServer::Choose { at: b, cast: Some(w.name.clone()) });
            self.wait(0.3);
        }
        for (k, t) in w.takes.iter().enumerate() {
            self.put(b, INS[k], t.0, t.1 as u32 * n)?;
        }
        let def = RECIPES.furnace(m).unwrap();
        if !def.driven && !def.powered {
            // a fire: charcoal or coke, lit with the bow drill
            let fuel = id(if def.blast.is_some() { "coke" } else { "charcoal" });
            if self.b.furnace.as_ref().unwrap().1.slots[FUEL].is_none() {
                self.act(Cmd::Close);
                self.need(fuel, 16, 0)?;
                self.fetch(fuel, 16)?;
                self.near(b);
                self.window(b)?;
                self.put(b, FUEL, fuel, 16)?;
            }
            self.wait(0.2);
            if !self.b.furnace.as_ref().unwrap().1.burning() {
                self.hold(id("bow drill"))?;
                self.near(b);
                self.act(Cmd::Look(self.at(b)));
                self.act(Cmd::Strike(self.at(b)));
                self.window(b)?;
            }
        }
        let goal = self.pack(i) + n * w.gives as u32;
        let (from, mut last, mut seen) = (self.secs(), self.secs(), (0.0f32, 0.0f32, 0u32));
        let limit = 60.0 + 4.0 * w.secs as f64 + w.heat as f64 / 10.0 + if name(m) == "crystal puller" || name(m) == "vacuum pump" { 200.0 } else { 0.0 };
        while self.pack(i) < goal {
            self.wait(1.0);
            // (a long wait makes hungry)
            if self.b.vitals.1 < 7 {
                self.act(Cmd::Close);
                self.eat()?;
                self.near(b);
                self.window(b)?;
            }
            // (every few seconds the window is opened again, as it closes when the bot walks)
            self.empty(b, &OUTS)?;
            let f = self.b.furnace.as_ref().filter(|f| f.0 == b).map(|f| f.1.clone()).ok_or("the window closed")?;
            let now = (f.work, f.heat, self.pack(i));
            if now != seen {
                (seen, last) = (now, self.secs());
            }
            // (a vacuum takes its time to pump, and a chip in a dusty room thirty times its own)
            let patience = if ["crystal puller", "chip fab", "vacuum pump"].contains(&name(m)) { 240.0 } else { 30.0 };
            if self.secs() - last > patience || self.secs() - from > limit * n as f64 + 300.0 {
                let still = format!("the {} stands still at '{}' {}/{n}: {:.0} of {:.0} C, {:.1} of {:.0} s, stuck {:?}, holds {:?}", name(m), w.name, self.pack(i), f.heat, w.heat, f.work, w.secs, f.stuck(def, &RECIPES), self.held(b));
                self.near(b);
                self.act(Cmd::Look(self.at(b)));
                self.wait(2.0);
                let still = format!("{still}, reads {:?}, {}", self.b.gauge, self.b.needs.map_or(String::new(), |(why, i)| why.needs((i != 0).then(|| name(i)))));
                let power = self.power()?;
                return Err(format!("{still}, pipes {}, {power}", self.water()));
            }
        }
        // (what is left in it: a kept tank, the second product)
        self.wait(0.2);
        self.empty(b, &all)?;
        self.act(Cmd::Close);
        let took = self.secs() - from;
        *self.waits.entry(name(m)).or_default() += took;
        let should = w.secs as f64 * n as f64;
        if took > should * 1.5 + 20.0 {
            self.say(&format!("SLOW: {} x{n} took {took:.0} s for {should:.0} s of work", w.name));
        }
        Ok(())
    }

    /// `n` of a step's thing: a machine is built on the line, all else lies in the pack or the chests.
    fn get(&mut self, what: &str, n: u16) -> Res {
        let multi = MULTIBLOCKS.named(what).is_some();
        let m = if multi { BLOCKS.id(what) } else { id(what) };
        let machine = multi || self.ways.values().flatten().any(|w| w.at == Some(m)) || ["diesel generator"].contains(&what);
        if !machine {
            return self.need(m, self.have(m) + n as u32, 0);
        }
        for _ in 0..n {
            let mut parts: Vec<(u16, u32)> = Vec::new();
            let mut add = |i: u16, n: u32| match parts.iter_mut().find(|p| p.0 == i) {
                Some(p) => p.1 += n,
                None => parts.push((i, n)),
            };
            match MULTIBLOCKS.named(what) {
                Some(p) => p.cells(0).for_each(|(_, ps)| add(ps[0].placed(0), 1)),
                None => add(m, 1),
            }
            match what {
                "refinery column" => add(id("bus bar"), 1),
                "crystal puller" => add(id("vacuum pump"), 1),
                "chip fab" => [("vacuum pump", 1), ("air filter", 1), (WALL, 90)].iter().for_each(|(n, k)| add(id(n), *k)),
                "arc furnace" => [("copper pipe", 9), ("radiator", 3)].iter().for_each(|(n, k)| add(id(n), *k)),
                _ => {}
            }
            for _ in 0..8 {
                let Some(&(i, k)) = parts.iter().find(|p| self.have(p.0) < p.1) else { break };
                self.need(i, k, 0)?;
            }
            let keep: Vec<u16> = parts.iter().map(|p| p.0).collect();
            self.tidy(parts.len() + 5, &keep)?;
            for &(i, k) in &parts {
                self.fetch(i, k)?;
            }
            self.build(m)?;
        }
        Ok(())
    }

    /// The first launch as its journal page tells it: the gantry under open sky, mission control near it, the rocket, its propellant and the
    /// satellite put in and the window closed; it counts down and flies by itself.
    fn lift_off(&mut self) -> Res {
        self.go(self.cell(8, -14, 0));
        let (gantry, control) = (self.cell(10, -14, 0), self.cell(10, -12, 0));
        for (what, b) in [("launch gantry", gantry), ("mission control", control)] {
            self.fetch(id(what), 1)?;
            self.place(id(what), b)?;
        }
        for (slot, (what, n)) in [("carrier rocket", 1), ("survey satellite", 1), ("propellant canister", 8)].iter().enumerate() {
            self.fetch(id(what), *n)?;
            self.go(self.cell(8, -14, 0));
            self.put(gantry, slot, id(what), *n)?;
        }
        self.act(Cmd::Close);
        let from = self.secs();
        while !self.b.notes.iter().any(|n| n.contains("Lift-off")) {
            self.wait(1.0);
            if self.secs() - from > 120.0 {
                return Err(format!("no lift-off two minutes after the gantry was closed; told: {:?}", self.b.notes));
            }
        }
        self.say(&format!("lift-off {:.0} s after the gantry was closed", self.secs() - from));
        Ok(())
    }

    fn play(&mut self) -> Res {
        if self.step == 0 {
            self.set_up()?;
        }
        self.price();
        self.last = self.secs();
        self.wait(2.0);
        self.say(&format!("pipes {}", self.water()));
        for (k, (step, list)) in PLAN.iter().enumerate().skip(self.step) {
            self.step = k;
            self.price();
            let (waits, walked, given) = (self.waits.clone(), self.walked, self.given.clone());
            let mut why = None;
            for (what, n) in *list {
                if let Err(e) = self.get(what, *n) {
                    why = Some(format!("{what}: {e}"));
                    break;
                }
            }
            if why.is_none() && *step == "first-launch" {
                why = self.lift_off().err();
            }
            let at: BTreeMap<_, _> = self.waits.iter().map(|(k, v)| (*k, (v - waits.get(k).unwrap_or(&0.0)).round())).filter(|x| x.1 >= 5.0).collect();
            let took: BTreeMap<_, _> = self.given.iter().map(|(k, v)| (*k, v - given.get(k).unwrap_or(&0))).filter(|x| x.1 > 0).collect();
            println!("{{\"step\":{step:?},\"done\":{},\"min\":{:.1},\"took\":{:.1},\"walked\":{:.0},\"waited_s\":{at:?},\"given\":{took:?}}}", why.is_none(), self.secs() / 60.0, (self.secs() - self.last) / 60.0, self.walked - walked);
            self.last = self.secs();
            self.wait(1.5);
            self.say(&format!("pipes {}", self.water()));
            // (each card and line of the chat once)
            let told: std::collections::BTreeSet<String> = self.b.notes.drain(..).filter(|n| !n.contains("/give") && !n.contains("gave up")).collect();
            told.iter().for_each(|n| println!("{n}"));
            if let Some(e) = why {
                return Err(format!("{step}: {e}"));
            }
            self.step = k + 1;
            if self.keep {
                self.save()?;
            }
        }
        Ok(())
    }

    /// The yard: its bus, its chests and the workshop the Steam Age leaves.
    fn set_up(&mut self) -> Res {
        for (n, k) in HAD {
            self.give(n, *k as u32)?;
        }
        self.wait(0.5);
        // (the bus, given, of a cable no machine here is too much for: 300 kW)
        self.give("busway", BUS as u32)?;
        for x in 0..BUS {
            let b = self.cell(x, 0, 0);
            if self.at(b).length() > 3.5 {
                self.go(self.cell(x + 2, -2, 0));
            }
            self.place(id("busway"), b)?;
        }
        for k in 0..24 {
            let b = self.cell(k * 2, -9, 0);
            self.near(b);
            self.place(id("chest"), b)?;
            self.chests.push((b, vec![None; engine::items::CHEST_SLOTS]));
        }
        for m in ["workbench", "diesel generator", "blast furnace", "trip hammer", "crusher", "sawmill", "wire drawer", "vacuum pump", "bloomery"] {
            self.build(id(m))?;
        }
        println!("{{\"t\":{:.0},\"yard\":\"stands\"}}", self.secs());
        Ok(())
    }

    /// The world and what the bot remembers of its yard, to carry on from (`from=`).
    fn save(&mut self) -> Res {
        let file = format!("out/to_rocket-{}", self.step);
        std::fs::create_dir_all("out").map_err(|e| e.to_string())?;
        self.act(Cmd::Close);
        self.s.autosave = Some((format!("{file}.sav").into(), u64::MAX));
        self.s.save_now();
        self.s.autosave = None;
        let cell = |b: &Block| format!("{} {} {}", b.pos.x, b.pos.y, b.pos.z);
        let mut t = format!("at {} {} {} {} {} {}\nyard {} {}\n", self.step, self.ticks, self.small, self.large, self.walked, self.crafts, self.yard.face, cell(&self.yard));
        self.stands.iter().for_each(|(m, v)| v.iter().for_each(|b| t += &format!("stands {} {}\n", cell(b), name(*m))));
        self.chests.iter().for_each(|(b, _)| t += &format!("chest {}\n", cell(b)));
        for (k, (_, v)) in self.chests.iter().enumerate() {
            v.iter().enumerate().filter_map(|(j, s)| Some((j, (*s)?))).for_each(|(j, s)| t += &format!("in {k} {j} {} {}\n", s.n, name(s.item)));
        }
        self.waits.iter().for_each(|(n, v)| t += &format!("wait {v} {n}\n"));
        self.given.iter().for_each(|(n, v)| t += &format!("given {v} {n}\n"));
        std::fs::write(format!("{file}.txt"), t).map_err(|e| e.to_string())
    }
    fn remember(&mut self, text: &str) {
        for l in text.lines() {
            let v: Vec<&str> = l.split(' ').collect();
            let n = |k: usize| v[k].parse::<f64>().unwrap_or_else(|_| panic!("'{l}' does not read"));
            let cell = |k: usize| IVec3::new(n(k) as i32, n(k + 1) as i32, n(k + 2) as i32);
            match v[0] {
                "at" => (self.step, self.ticks, self.small, self.large, self.walked, self.crafts) = (n(1) as usize, n(2) as u64, n(3) as i32, n(4) as i32, n(5), n(6) as u32),
                "yard" => self.yard = Block { body: 0, face: n(1) as u8, pos: cell(2) },
                "stands" => {
                    let what = v[4..].join(" ");
                    self.stands.entry(BLOCKS.id(&what)).or_default().push(Block { pos: cell(1), ..self.yard });
                }
                "chest" => self.chests.push((Block { pos: cell(1), ..self.yard }, vec![None; engine::items::CHEST_SLOTS])),
                "in" => self.chests[n(1) as usize].1[n(2) as usize] = Some(engine::items::Stack::new(id(&v[4..].join(" ")), n(3) as u16)),
                "wait" => { self.waits.insert(name(id(&v[2..].join(" "))), n(1)); }
                "given" => { self.given.insert(name(id(&v[2..].join(" "))), n(1) as u64); }
                _ => panic!("'{l}' does not read"),
            }
        }
    }
}

fn main() {
    let args: HashMap<String, String> = std::env::args().skip(1).filter_map(|a| a.split_once('=').map(|(k, v)| (k.into(), v.into()))).collect();
    let num = |k: &str, d: i32| args.get(k).map_or(d, |v| v.parse().unwrap_or_else(|_| panic!("{k}= takes a number")));
    let (planet, seed) = (num("planet", 1536), num("seed", 1337));
    let (tx, rx) = channel();
    let from = args.get("from");
    let mut s = match from {
        Some(f) => server::Server::from_save(server::save::Save::read(format!("{f}.sav").as_ref()).unwrap_or_else(|e| panic!("{f}.sav: {e}")), rx),
        None => server::Server::baked(planet, engine::bodies::moon_columns(planet), seed, rx),
    };
    // level ground for the yard by the spawn: the machines are what is tried, not the land
    let spawn = { let p = s.world.bodies[0].spawn_point(); s.world.block_at(p + phys::up(&s.world, p) * 0.5) };
    for (x, y) in (-6..BUS + 12).flat_map(|x| (-6..24).map(move |y| (x, y))).filter(|_| from.is_none()) {
        for z in -12..30 {
            s.world.set_block(Block { pos: spawn.pos + IVec3::new(x, y, z), ..spawn }, if z < 0 { BLOCKS.id("asphalt") } else { 0 });
        }
    }
    s.air_ready = true;
    let (c, l) = engine::net::local();
    tx.send(l).unwrap();
    let mut ways: HashMap<u16, Vec<Way>> = HashMap::new();
    for (row, r) in RECIPES.rows.iter().enumerate() {
        let mut takes: Vec<(u16, u16)> = Vec::new();
        // (of a cell that takes any of several, the one the land gives here, or the tool it has)
        let pick = |c: &Vec<u16>| *c.iter().find(|i| RAW.contains(&name(**i)) || HAD.iter().any(|h| h.0 == name(**i))).unwrap_or(&c[0]);
        for c in r.cells.iter().zip(&r.kept).filter(|x| !x.1).filter_map(|x| x.0.as_ref()) {
            let i = pick(c);
            match takes.iter_mut().find(|t| t.0 == i) {
                Some(t) => t.1 += 1,
                None => takes.push((i, 1)),
            }
        }
        let kept = r.cells.iter().zip(&r.kept).filter(|x| *x.1).filter_map(|x| x.0.as_ref()).map(pick).collect::<HashSet<_>>().into_iter().collect();
        let way = Way { name: r.name.clone(), takes, kept, gives: r.out.1, at: None, choice: false, secs: 0.0, heat: 0.0, row: Some(row) };
        if r.assembler {
            let secs = RECIPES.assembly.get(&r.name).and_then(|w| w.first()).map_or(4.0, |w| w.secs);
            ways.entry(r.out.0).or_default().push(Way { at: Some(id("assembler")), choice: true, secs, ..way });
        } else {
            ways.entry(r.out.0).or_default().push(way);
        }
    }
    for w in RECIPES.works.iter().filter(|w| w.mould.is_none() && !w.crucible && w.air.is_empty()) {
        // (a fire's work in the electric furnace, else the bloomery or the blast furnace, by its heat)
        let fires: &[&str] = if w.machine.is_some() { &[""] } else { &["electric furnace", "bloomery", "blast furnace"] };
        for f in fires {
            let at = w.machine.unwrap_or_else(|| id(f));
            if w.machine.is_none() && RECIPES.furnace(at).is_none_or(|d| d.top < w.heat) {
                continue;
            }
            for o in w.outputs() {
                ways.entry(o.0).or_default().push(Way { name: w.name.clone(), takes: w.inputs().collect(), kept: vec![], gives: o.1, at: Some(at), choice: false, secs: w.secs, heat: w.heat, row: None });
            }
        }
    }
    let b = Bot::new("bot", c);
    let yard = spawn;
    let mut r = Run { s, b, ticks: 0, ways, cost: HashMap::new(), yard, stands: HashMap::new(), small: 1, large: 3, chests: vec![], given: BTreeMap::new(), waits: BTreeMap::new(), walked: 0.0, crafts: 0, last: 0.0, step: 0, keep: num("keep", 0) == 1 };
    while r.b.world.is_none() || r.b.slots.is_empty() {
        r.tick();
    }
    r.act(Cmd::Say("/playmode survival".into()));
    r.act(Cmd::Walk(DVec3::ZERO));
    if let Some(f) = from {
        r.remember(&std::fs::read_to_string(format!("{f}.txt")).unwrap_or_else(|e| panic!("{f}.txt: {e}")));
    } else {
        r.yard = Block { pos: spawn.pos + IVec3::new(2, 11, 0), ..spawn };
        r.act(Cmd::Say("/give frame pack 1".into()));
    }
    if let Some(k) = r.b.slots.iter().position(|s| s.is_some_and(|s| name(s.item) == "frame pack")) {
        r.act(Cmd::Shift(k as u16, WORN as u16, 1));
    }
    let done = r.play();
    let waits: BTreeMap<_, _> = r.waits.iter().map(|(k, v)| (*k, format!("{:.1} min", v / 60.0))).collect();
    println!("{{\"done\":{:?},\"min\":{:.1},\"walked_m\":{:.0},\"crafts\":{},\"waits\":{waits:?},\"given\":{:?}}}", done.as_ref().err().map_or("the rocket", |e| e), r.secs() / 60.0, r.walked, r.crafts, r.given);
    std::process::exit(done.is_err() as i32);
}
