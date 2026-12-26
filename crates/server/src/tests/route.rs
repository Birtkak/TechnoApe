//! The guide's first hour played by hand, as the journal's pages tell it: only what lies on the ground is given, all else is made at the
//! grid and in lit fires, with the fuels a new player has by then.
use super::*;
use engine::furnace::{CRUCIBLE, FUEL, IN, IN2, MOULD, OUT};
use engine::recipes::RECIPES;

struct Player {
    s: Server,
    l: Vec<Link<ToServer, ToClient>>,
    under: Block,
    /// The cells in reach built on so far.
    built: i32,
    bench: Option<Block>,
}

fn id(n: &str) -> u16 {
    ITEMS.named(n).unwrap_or_else(|| panic!("no item {n}"))
}

impl Player {
    fn new() -> Player {
        let (mut s, l) = server_with(1);
        let (pole, under) = on_land(&s);
        l[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        s.tick();
        Player { s, l, under, built: 0, bench: None }
    }

    fn send(&mut self, m: ToServer) {
        self.l[0].send(m);
        self.s.tick();
    }

    /// What lies on the ground or grows: no recipe may make it, or it would hide a step.
    fn found(&mut self, item: &str, n: u16) {
        assert!(RECIPES.making(id(item)).is_none() || item == "flint", "{item} is made, not found");
        self.send(ToServer::Chat(format!("/give {} {n}", item.replace(' ', "_"))));
    }

    fn has(&self, any: &[u16]) -> Option<usize> {
        (0..items::APE_SLOTS).find(|&a| self.s.clients[0].slots[a].is_some_and(|t| any.contains(&t.item)))
    }

    /// `n` of `item` at the grid, one make after another, in the pack or at the workbench.
    fn craft(&mut self, item: &str, times: u16) {
        let r = RECIPES.making(id(item)).unwrap_or_else(|| panic!("nothing makes {item}"));
        if let Some(b) = self.bench {
            self.send(ToServer::Use(b));
        }
        for _ in 0..times {
            for (k, c) in r.cells.iter().enumerate() {
                let Some(any) = c.as_ref().filter(|c| !c.is_empty()) else { continue };
                let to = items::CRAFT_AT + k / r.w * 3 + k % r.w;
                if self.s.clients[0].slots[to].is_some() {
                    continue;
                }
                let from = self.has(any).unwrap_or_else(|| panic!("{item}: no {} left", ITEMS.name(any[0])));
                shift(&mut self.s, &self.l[0], from, to, 1);
            }
            let before = self.s.clients[0].slots.iter().flatten().filter(|t| t.item == id(item)).map(|t| t.n as u32).sum::<u32>();
            self.send(ToServer::Craft { recipe: r.name.clone(), n: 1 });
            let after = self.s.clients[0].slots.iter().flatten().filter(|t| t.item == id(item)).map(|t| t.n as u32).sum::<u32>();
            assert_eq!(after, before + r.out.1 as u32, "{item} at the grid: {:?}, said {:?}", self.s.clients[0].slots.iter().map(|x| x.map(|t| (ITEMS.name(t.item), t.n))).collect::<Vec<_>>(), chats(&drain(&self.l[0])));
        }
        // (a kept tool lies in its cell until the window closes)
        self.send(ToServer::Close);
    }

    /// Stands a block the player holds beside them.
    fn stand(&mut self, block: &str) -> Block {
        let a = self.has(&[id(block)]).unwrap_or_else(|| panic!("no {block} to place"));
        self.s.clients[0].slots[a] = None;
        self.built += 1;
        let at = Block { pos: self.under.pos + glam::IVec3::new(2, self.built - 2, 1), ..self.under };
        self.s.world.set_block(at, BLOCKS.id(block));
        self.s.tick();
        at
    }

    fn lay_in(&mut self, at: Block, item: &str, n: u16, k: usize) {
        let mut left = n;
        while left > 0 {
            let a = self.has(&[id(item)]).unwrap_or_else(|| panic!("no {item} for the fire"));
            let m = left.min(self.s.clients[0].slots[a].unwrap().n);
            self.send(ToServer::Items { seq: 1, from: (Holder::Ape, a as u16), to: (Holder::Furnace(at), k as u16), n: m });
            left -= m;
        }
        assert!(furnace_of(&self.s, at).slots[k].is_some_and(|t| t.item == id(item)), "{item} goes in slot {k}: {:?}", furnace_of(&self.s, at));
    }

    /// Works `puts` in the fire at `at` on `fuel` until `n` of `out` lie in it, and takes them; the seconds it took.
    fn fire(&mut self, at: Block, puts: &[(&str, u16, usize)], fuel: (&str, u16), out: (&str, u16)) -> f32 {
        self.send(ToServer::Use(at));
        for &(i, n, k) in puts {
            self.lay_in(at, i, n, k);
        }
        if fuel.1 > 0 {
            self.lay_in(at, fuel.0, fuel.1, FUEL);
        }
        if furnace_of(&self.s, at).burn <= 0.0 {
            let drill = self.has(&[id("bow drill")]).expect("a bow drill");
            assert!(self.has(&[id("tinder")]).is_some(), "tinder to light it");
            assert!(drill < items::HOTBAR);
            self.send(ToServer::Hand(drill as u8));
            self.send(ToServer::Strike(at));
        }
        let mut t = 0.0;
        while furnace_of(&self.s, at).slots[OUT].is_none_or(|x| x.item != id(out.0) || x.n < out.1) {
            assert!(t < 400.0, "{} never came of it: {:?}", out.0, furnace_of(&self.s, at));
            wait(&mut self.s, 1.0);
            t += 1.0;
        }
        self.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), OUT as u16), to: (Holder::Ape, self.free() as u16), n: out.1 });
        for &(i, _, k) in puts.iter().filter(|p| p.2 == MOULD) {
            self.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), k as u16), to: (Holder::Ape, self.free() as u16), n: 1 });
            assert!(self.has(&[id(i)]).is_some(), "the mould comes back");
        }
        assert!(self.has(&[id(out.0)]).is_some(), "{} taken: {:?} {:?} dead {:?}", out.0, furnace_of(&self.s, at).slots, held(&self.s.clients[0].slots), self.s.clients[0].vitals.dead);
        println!("{:>4} s  {} {}", t, out.1, out.0);
        t
    }

    /// Puts away in a chest what is not needed now: the open rows are full by the first bucket.
    fn store(&mut self, all: &[&str]) {
        for i in all {
            while let Some(a) = self.has(&[id(i)]) {
                self.s.clients[0].slots[a] = None;
            }
        }
    }

    fn free(&self) -> usize {
        items::usable(&self.s.clients[0].slots).find(|&a| self.s.clients[0].slots[a].is_none()).expect("room in the pack")
    }
}

/// From flint, twigs and fibre to iron tools, glass and the first boiler, in the order of the journal.
#[test]
fn the_first_hour_can_be_played_as_the_journal_tells_it() {
    let mut p = Player::new();
    for (i, n) in [("flint", 16), ("oak log", 60), ("twig", 40), ("plant fibre", 20)] {
        p.found(i, n);
    }
    p.craft("workbench", 1);
    p.bench = Some(p.stand("workbench"));
    p.craft("bow drill", 1);
    p.craft("tinder", 6);
    for t in ["flint pick", "flint axe", "flint shovel", "flint knife"] {
        p.craft(t, 1);
    }
    p.found("loose stone", 30);
    p.found("clay", 30);
    p.found("raw meat", 1);
    p.craft("campfire", 1);
    let fire = p.stand("campfire");
    p.fire(fire, &[("raw meat", 1, IN)], ("oak log", 2), ("cooked meat", 1));
    for t in ["raw crucible", "raw pick head mould", "raw saw blade mould", "raw hammer head mould"] {
        p.craft(t, 1);
    }
    for t in ["crucible", "pick head mould", "saw blade mould", "hammer head mould"] {
        p.fire(fire, &[(&format!("raw {t}"), 1, IN)], ("oak log", 1), (t, 1));
    }
    p.fire(fire, &[("oak log", 12, IN)], ("oak log", 6), ("charcoal", 12));
    p.found("malachite rubble", 30);
    p.found("cassiterite rubble", 2);
    p.lay_in(fire, "crucible", 1, CRUCIBLE);
    for n in [16, 8] {
        p.fire(fire, &[("malachite rubble", n, IN)], ("oak log", 3), ("copper ingot", n));
    }
    for (m, h, n) in [("pick head mould", "copper pick head", 2), ("saw blade mould", "copper saw blade", 2), ("hammer head mould", "copper hammer head", 2)] {
        let n = RECIPES.works.iter().find(|w| w.out.0 == id(h) && w.crucible).map_or(n, |w| w.input.1);
        p.fire(fire, &[(m, 1, MOULD), ("copper ingot", n, IN)], ("oak log", 1), (h, 1));
    }
    for t in ["copper pick", "copper saw", "copper hammer"] {
        p.craft(t, 1);
    }
    p.craft("planks", 5);
    p.craft("stick", 1);
    p.craft("chest", 1);
    p.stand("chest");
    p.store(&["pick head mould", "saw blade mould", "hammer head mould", "flint", "flint axe", "flint shovel", "cooked meat"]);
    p.craft("bucket", 1);
    p.fire(fire, &[("cassiterite rubble", 1, IN)], ("oak log", 1), ("tin ingot", 1));
    p.fire(fire, &[("copper ingot", 3, IN), ("tin ingot", 1, IN2)], ("oak log", 1), ("bronze ingot", 4));
    p.store(&["malachite rubble", "cassiterite rubble"]);
    p.craft("bloomery", 1);
    let bloomery = p.stand("bloomery");
    p.found("bog iron", 40);
    // (a stack of nuggets is seven ingots: twice)
    for _ in 0..2 {
        p.fire(bloomery, &[("bog iron", 18, IN)], ("charcoal", 4), ("iron nugget", 54));
        p.craft("iron ingot", 6);
    }
    p.craft("iron pick", 1);
    p.found("sand", 4);
    p.found("limestone rubble", 1);
    p.fire(bloomery, &[("sand", 4, IN), ("limestone rubble", 1, IN2)], ("charcoal", 4), ("glass", 3));
    p.found("stone rubble", 8);
    p.craft("portable boiler", 1);
}

/// A spark that lights nothing says why, once: no fuel, nothing to work on in a closed fire, too little of it, no room for what it makes, no tinder.
#[test]
fn a_spark_that_lights_nothing_says_what_is_missing() {
    let mut p = Player::new();
    for (i, n) in [("oak log", 4), ("twig", 8), ("plant fibre", 4), ("bog iron", 1)] {
        p.found(i, n);
    }
    p.craft("bow drill", 1);
    let drill = p.has(&[id("bow drill")]).unwrap();
    p.send(ToServer::Hand(drill as u8));
    let at = Block { pos: p.under.pos + glam::IVec3::new(2, 0, 1), ..p.under };
    p.s.world.set_block(at, BLOCKS.id("bloomery"));
    drain(&p.l[0]);
    let mut strike = |p: &mut Player| {
        for _ in 0..10 {
            p.send(ToServer::Strike(at));
        }
        let said = chats(&drain(&p.l[0]));
        wait(&mut p.s, 4.0);
        said
    };
    let said = strike(&mut p);
    assert!(said.len() == 1 && said[0].starts_with("Nothing to burn"), "{said:?}");
    p.lay_in(at, "oak log", 2, FUEL);
    let said = strike(&mut p);
    assert!(said.len() == 1 && said[0].starts_with("Nothing to heat"), "{said:?}");
    // (sand alone makes no glass; then iron with glass still in its out slot)
    p.found("sand", 1);
    p.lay_in(at, "sand", 1, IN);
    drain(&p.l[0]);
    let said = strike(&mut p);
    assert!(said.len() == 1 && said[0].starts_with("It can't work on this"), "{said:?}");
    let f = p.s.furnaces.get_mut(&key(at)).unwrap();
    (f.slots[IN], f.slots[OUT]) = (None, Some(Stack { item: id("glass"), n: 1, payload: 0 }));
    p.lay_in(at, "bog iron", 1, IN);
    let said = strike(&mut p);
    assert!(said.len() == 1 && said[0].starts_with("It is full"), "{said:?}");
    p.s.furnaces.get_mut(&key(at)).unwrap().slots[OUT] = None;
    let said = strike(&mut p);
    assert!(said.len() == 1 && said[0].starts_with("No tinder"), "{said:?}");
    p.craft("tinder", 1);
    assert!(strike(&mut p).is_empty() && furnace_of(&p.s, at).burn > 0.0, "it burns");
}

/// What the journal says before there is any diesel: two steel boilers with a steam turbine each, joined by bus bars, run the refinery column.
/// One of them does not: the column stands warm and splits nothing.
#[test]
fn two_turbine_boilers_run_the_refinery_column() {
    for boilers in [2, 1] {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let at = |di: i32, dj: i32, dk: i32| Block { pos: air.pos + glam::IVec3::new(di, dj, 6 + dk), ..air };
        let mut inlets = Vec::new();
        for (heart, side) in [(at(0, 0, 0), 1), (at(0, 6, 0), -1)].into_iter().take(boilers) {
            let turbine = glam::IVec3::new(1, side, 0);
            super::machines::steel_boiler_with(&mut s, heart, 0, |d, m| m == BLOCKS.id("steam turbine") && d == turbine || m == BLOCKS.id("safety valve") || m == BLOCKS.id("boiler intake"));
            assert_eq!(s.world.block(Block { pos: heart.pos + turbine, ..heart }), BLOCKS.id("boiler turbine"));
            inlets.extend(engine::boiler::inlets(&s.world, heart));
        }
        let column = at(0, 3, 0);
        let mut edits: Vec<(Block, u16)> = [at(1, 2, 0), at(1, 3, 0), at(1, 4, 0), at(1, 3, 1)].map(|b| (b, BLOCKS.id("bus bar"))).to_vec();
        edits.push((column, BLOCKS.id("refinery column interface")));
        edits.extend((1..6).map(|k| (at(0, 3, k), BLOCKS.id("column section"))));
        for &(b, m) in &edits {
            s.world.set_block(b, m);
        }
        s.boilers(&mut edits);
        s.note_power(&edits);
        assert_eq!(s.world.block(column), BLOCKS.id("refinery column"), "formed");
        let mut f = engine::furnace::Furnace::default();
        f.slots[IN] = Some(Stack { payload: engine::liquid::U as u64, ..Stack::new(id("crude oil bucket"), 1) });
        s.furnaces.insert(key(column), f);
        for _ in 0..150 {
            s.pipe_net();
            for c in &inlets {
                let u = s.pipes.net.units(*c).unwrap();
                s.pipes.net.add(*c, engine::pipes::TANK - u);
            }
            wait(&mut s, 1.0);
        }
        let f = furnace_of(&s, column);
        assert_eq!(f.slots[OUT].map(|x| x.item), (boilers == 2).then(|| id("naphtha")), "{boilers} boilers: {f:?}");
    }
}
