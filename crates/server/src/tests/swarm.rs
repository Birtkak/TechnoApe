//! Random factories, run hard: belts, sorters, funnels, chutes, chests and robots laid at random, changed as they run, saved and loaded. No thing is
//! lost and none comes twice.
use super::*;
use glam::IVec3;
use std::collections::BTreeMap;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn n(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn one<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.n(v.len() as u64) as usize]
    }
}

/// What is held of each thing beyond what was made of it.
fn drift(s: &Server) -> BTreeMap<u16, i64> {
    s.item_ledger().into_iter().map(|(k, held, made)| (k, held - made)).collect()
}

fn named(v: &BTreeMap<u16, i64>, w: &BTreeMap<u16, i64>) -> Vec<(String, i64)> {
    v.keys().chain(w.keys()).collect::<std::collections::BTreeSet<_>>().into_iter().map(|k| (ITEMS.name(*k).to_string(), w.get(k).unwrap_or(&0) - v.get(k).unwrap_or(&0))).filter(|d| d.1 != 0).collect()
}

const FLOOR: [&str; 30] = [
    "conveyor", "conveyor 1", "conveyor 2", "conveyor 3", "conveyor", "conveyor 1", "conveyor 2", "conveyor 3", "fast conveyor", "fast conveyor 1", "fast conveyor 2", "fast conveyor 3", "sorter", "sorter 1", "sorter 2", "sorter 3", "chest", "chest", "silo", "crusher", "assembler", "electric furnace", "electric flywheel", "supply chest", "request chest", "storage chest", "chute", "fridge", "bucket elevator", "pod pad",
];
const TOP: [&str; 14] = ["funnel", "funnel 1", "funnel 2", "funnel 3", "funnel in", "funnel in 1", "funnel in 2", "funnel in 3", "chute", "chest", "conveyor", "sorter 1", "robot station", "air"];
const THINGS: [&str; 10] = ["log", "planks", "iron ingot", "copper ingot", "bog iron", "cassiterite rubble", "dirt", "stone", "iron pick", "bucket"];
const SIDE: i32 = 9;
const ROBOTS: [(i32, i32, &str); 9] = [(-2, 0, "robot station"), (-2, 1, "electric flywheel"), (-2, 2, "robot station"), (-2, 4, "supply chest"), (-2, 5, "supply chest"), (-2, 6, "storage chest"), (-2, 7, "request chest"), (-2, 8, "request chest"), (-2, 9, "storage chest")];

struct Yard {
    s: Server,
    l: Link<ToServer, ToClient>,
    _tx: std::sync::mpsc::Sender<Link<ToClient, ToServer>>,
    low: Block,
    r: Rng,
}

fn id(n: &str) -> u16 {
    if n == "air" { AIR } else { BLOCKS.id(n) }
}

fn yard(seed: u64) -> Yard {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(256, 32, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let (_, air) = on_land(&s);
    let mut r = Rng(seed);
    let low = Block { pos: air.pos + IVec3::new(3, 0, 5), ..air };
    let mut edits = Vec::new();
    for x in 0..SIDE {
        for y in 0..SIDE {
            let at = |z: i32| Block { pos: low.pos + IVec3::new(x, y, z), ..low };
            edits.push((at(-1), BLOCKS.id("stone")));
            if r.n(8) > 0 {
                edits.push((at(0), id(r.one(&FLOOR))));
                if r.n(2) == 0 {
                    edits.push((at(1), id(r.one(&TOP))));
                    if r.n(3) == 0 {
                        edits.push((at(2), id(r.one(&["chest", "chute", "silo"]))));
                    }
                }
            }
        }
    }
    // (robots of its own beside it, with blocks to build and orders to fill)
    for (x, y, n) in ROBOTS {
        edits.push((Block { pos: low.pos + IVec3::new(x, y, 0), ..low }, BLOCKS.id(n)));
    }
    edits.retain(|e| e.1 != AIR);
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_chutes(&edits);
    s.note_power(&edits);
    s.note_robots(&edits);
    s.note_shafts(&edits);
    let mut y = Yard { s, l, _tx: tx, low, r };
    y.stock(60);
    y
}

impl Yard {
    fn cell(&mut self) -> Block {
        let o = IVec3::new(self.r.n(SIDE as u64) as i32, self.r.n(SIDE as u64) as i32, self.r.n(3) as i32);
        Block { pos: self.low.pos + o, ..self.low }
    }
    /// Full wheels, and things in the holders (the count begins anew).
    fn stock(&mut self, n: u32) {
        let mut wheels = Vec::new();
        for x in 0..SIDE {
            for y in 0..SIDE {
                for z in 0..3 {
                    let b = Block { pos: self.low.pos + IVec3::new(x, y, z), ..self.low };
                    let m = self.s.world.block(b);
                    if m == BLOCKS.id("electric flywheel") {
                        wheels.push((b, 9.0e6));
                    }
                    if engine::robots::is_station(m) && self.s.chests.get(&key(b)).is_none_or(|c| c.iter().flatten().count() < 3) {
                        super::robots::put(&mut self.s, b, 0, "cargo robot", 6);
                        super::robots::put(&mut self.s, b, 1, "builder robot", 6);
                    }
                    if BLOCKS.get(m).is_some_and(|d| d.name == "assembler") {
                        let pick = self.r.one(&["chest", "chute", "conveyor"]).to_string();
                        self.s.furnaces.entry(key(b)).or_default().choice = Some(pick);
                    }
                }
            }
        }
        for (x, y, name) in ROBOTS {
            let b = Block { pos: self.low.pos + IVec3::new(x, y, 0), ..self.low };
            let mut put = |k: usize, t: &str, n: u16| super::robots::put(&mut self.s, b, k, t, n);
            match name {
                "electric flywheel" => wheels.push((b, 9.0e6)),
                "robot station" => {
                    put(0, "cargo robot", 8);
                    put(1, "builder robot", 8);
                }
                "supply chest" => (0..items::CHEST_SLOTS).for_each(|k| put(k, ["conveyor", "fast conveyor", "chest", "sorter", "funnel", "supply chest", "chute", "iron ingot", "log", "crusher", "assembler", "silo", "request chest", "storage chest"][(k + y as usize) % 14], 16)),
                "request chest" => {
                    put(0, "iron ingot", 1);
                    put(1, "log", 1);
                    (engine::robots::ASKS..items::CHEST_SLOTS).for_each(|k| self.s.chests.get_mut(&key(b)).unwrap()[k] = None);
                }
                _ => {}
            }
        }
        self.s.restore_charges(&wheels);
        for _ in 0..n {
            let b = self.cell();
            let m = self.s.world.block(b);
            let thing = self.r.one(&THINGS);
            if !BLOCKS.get(m).is_some_and(|d| d.window.as_deref() == Some("chest")) && BLOCKS.get(m).is_none_or(|d| d.shows.is_empty()) {
                continue;
            }
            let full = ITEMS.stack(ITEMS.named(thing).unwrap()) as u64;
            let sorts = BLOCKS.get(m).is_some_and(|d| !d.shows.is_empty());
            let k = if sorts { 0 } else { self.r.n(items::CHEST_SLOTS as u64) as usize };
            let n = if sorts { 1 } else { 1 + self.r.n(full) as u16 };
            super::robots::put(&mut self.s, b, k, thing, n);
        }
    }
    /// Something a player does to it.
    fn act(&mut self) -> String {
        let b = self.cell();
        let c = self.s.world.block_centre(b);
        let up = phys::up(&self.s.world, c);
        self.l.send(ToServer::Creative(self.r.n(4) > 0));
        self.l.send(ToServer::Move { pos: (c + up * 2.5).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        let m = self.s.world.block(b);
        let shape = Shape::one(b);
        let put = if b.pos.z == self.low.pos.z { id(self.r.one(&FLOOR)) } else { id(self.r.one(&TOP)) };
        let hi = self.cell();
        match self.r.n(9) {
            0..=2 => {
                self.l.send(ToServer::Creative(true));
                self.l.send(ToServer::Edit { seq: 1, shape, material: if m == AIR { put } else { AIR }, put: None });
                format!("edit {:?} {:?}", b.pos - self.low.pos, BLOCKS.get(put).map(|d| &d.name))
            }
            3 => {
                self.l.send(ToServer::Use(b));
                format!("use {:?}", b.pos - self.low.pos)
            }
            4 => {
                self.l.send(ToServer::Plan(engine::blueprint::Order::Upgrade { a: b, b: hi, down: self.r.n(2) == 0 }));
                "upgrade".into()
            }
            5 => {
                self.l.send(ToServer::Plan(engine::blueprint::Order::Copy { a: b, b: hi, cut: self.r.n(4) == 0 }));
                let to = self.cell();
                self.l.send(ToServer::Plan(engine::blueprint::Order::Stamp { to, turn: self.r.n(4) as u8, flip: self.r.n(2) == 0, lift: 0, force: self.r.n(2) == 0 }));
                "copy and stamp".into()
            }
            6 => {
                self.l.send(ToServer::Plan(engine::blueprint::Order::Undo));
                "undo".into()
            }
            7 => {
                let to = if self.r.n(2) == 0 { Holder::Ape } else { Holder::Pile(b) };
                let from = if to == Holder::Ape { Holder::Pile(b) } else { Holder::Ape };
                let (i, j) = (self.r.n(items::CHEST_SLOTS as u64) as u16, self.r.n(items::CHEST_SLOTS as u64) as u16);
                self.l.send(ToServer::Items { seq: 2, from: (from, i), to: (to, j), n: 1 + self.r.n(64) as u16 });
                format!("move {:?}", b.pos - self.low.pos)
            }
            _ => {
                self.l.send(ToServer::Chat("/give conveyor 20".into()));
                "give".into()
            }
        }
    }
}

fn load(y: &mut Yard) -> Result<(), String> {
    let snap = y.s.snapshot();
    let held = y.s.held_now();
    let (tx, rx) = channel();
    let mut t = Server::from_save(Save::from_bytes(&snap.to_bytes()).map_err(|e| e.to_string())?, rx);
    let now = t.held_now();
    let d = named(&held, &now);
    if !d.is_empty() {
        return Err(format!("the load changed {d:?}"));
    }
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    t.tick();
    y.s = t;
    y.l = l;
    y._tx = tx;
    Ok(())
}

fn play(seed: u64, ticks: u32) -> Result<(), String> {
    let mut y = yard(seed);
    y.s.tick();
    let mut base = drift(&y.s);
    let mut last: std::collections::VecDeque<String> = Default::default();
    for t in 0..ticks {
        if t % 7 == 3 && y.r.n(3) == 0 {
            let a = y.act();
            last.push_back(format!("{t}: {a}"));
            if last.len() > 6 {
                last.pop_front();
            }
        }
        if t % 200 == 199 {
            load(&mut y).map_err(|e| format!("seed {seed} tick {t}: {e}; {last:?}"))?;
            y.stock(20);
            base = drift(&y.s);
        }
        y.s.tick();
        drain(&y.l);
        let now = drift(&y.s);
        if std::env::var("SWARM_SAY").is_ok() && t % 100 == 50 {
            eprintln!("seed {seed} {t}: turning {} on belts {} loaders {} takers {} air {} plans {} loose {}", y.s.world.turning.len(), y.s.world.belts.stacks().count(), y.s.loaders.len(), y.s.takers.len(), y.s.bots.flying(), y.s.bots.plans.len(), y.s.world.rigid.list.len());
        }
        if now != base {
            return Err(format!("seed {seed} tick {t}: {:?}; {last:?}", named(&base, &now)));
        }
    }
    Ok(())
}

#[test]
fn random_factories_lose_and_double_nothing() {
    let env = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (from, n, ticks) = (env("SWARM_FROM", 0), env("SWARM_N", 6), env("SWARM_TICKS", 1000));
    use rayon::prelude::*;
    // (threads of its own: other tests wait for work on the shared ones)
    let pool = rayon::ThreadPoolBuilder::new().build().unwrap();
    let bad: Vec<String> = pool.install(|| (from..from + n).into_par_iter().filter_map(|k| std::panic::catch_unwind(|| play(k, ticks as u32)).unwrap_or_else(|_| Err(format!("seed {k}: panic"))).err()).collect());
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.join("\n"));
}

/// The huge factory an hour on, saved and loaded on the way: what does every machine say it does, and what has it made?
#[test]
#[ignore = "a long look at a whole factory"]
fn the_huge_factory_looked_over() {
    let env = |k: &str, d: f64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(1536, 32, 1, None, None, 0.0, crate::gen_arg(-1, 1, 0)), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    l.send(ToServer::Chat(format!("/start factory {}", env("SIZE", 1.0))));
    s.tick();
    let mut base = drift(&s);
    let body = 0;
    let mut link = (l, tx);
    let mut alarms: Vec<String> = Vec::new();
    let mins = env("MINS", 20.0) as usize;
    for m in 0..mins {
        for _ in 0..1200 {
            s.tick();
            for g in drain(&link.0) {
                if let ToClient::Alarms(v) = g {
                    let said: Vec<String> = v.iter().map(|a| format!("{} ({})", a.says("Terra"), a.because().unwrap_or_default())).collect();
                    alarms.push(format!("min {m}: {said:?}"));
                }
            }
        }
        let now = drift(&s);
        if now != base {
            eprintln!("min {m}: count changed {:?}", named(&base, &now));
            base = now;
        }
        if m == mins / 2 && env("LOAD", 1.0) > 0.0 {
            let snap = s.snapshot();
            let mut t = Server::from_save(Save::from_bytes(&snap.to_bytes()).unwrap(), {
                let (tx, rx) = channel();
                let (l, sv) = local();
                tx.send(sv).unwrap();
                l.send(ToServer::hello("ape".into()));
                link = (l, tx);
                rx
            });
            t.tick();
            eprintln!("loaded; {:?}", named(&base, &drift(&t)));
            base = drift(&t);
            s = t;
        }
        if m % 5 == 4 {
            let all = s.look_over(body);
            let mut by: BTreeMap<String, u32> = BTreeMap::new();
            for (b, d) in &all {
                let n = BLOCKS.get(s.world.block(*b)).map_or("?", |d| &d.name).to_string();
                let last = s.factory.since_done(s.tick, key(*b));
                let what = match d {
                    crate::factory::Does::Works if last.is_none_or(|t| t > 120) => format!("{n}: says it works, made nothing for {last:?} s"),
                    crate::factory::Does::Works => "works".into(),
                    crate::factory::Does::Waits(w, i) => format!("{n}: {w:?} {}", if *i > 0 { ITEMS.name(*i) } else { "" }),
                };
                *by.entry(what).or_default() += 1;
            }
            eprintln!("== min {} machines {} air {} loose {} ==", m + 1, all.len(), s.bots.flying(), s.world.rigid.list.len());
            by.iter().for_each(|(k, n)| eprintln!("  {n} x {k}"));
        }
    }
    eprintln!("alarms: {alarms:#?}");
}

/// What two saves differ in, each part's first lines.
fn apart(a: &Save, b: &Save) -> Vec<String> {
    let mut out = Vec::new();
    macro_rules! part {
        ($($f:ident)*) => {
            $(if a.$f != b.$f {
                let [x, y] = [format!("{:#?}", a.$f), format!("{:#?}", b.$f)];
                let (x, y): (Vec<&str>, Vec<&str>) = (x.lines().collect(), y.lines().collect());
                let k = x.iter().zip(&y).take_while(|(p, q)| p == q).count();
                let cut = |v: &[&str]| v.iter().skip(k.saturating_sub(12)).take(24).map(|l| l.trim()).collect::<Vec<_>>().join(" ");
                out.push(format!("{} ({} and {} lines): {} >>> {}", stringify!($f), x.len(), y.len(), cut(&x), cut(&y)));
            })*
        };
    }
    part!(edits players water made removed sea_extra tick air reaches rain held dev_heat heat booked kinds chambers crust snow ground gens looks rigid land scars carts melts pipes steam charge cable_heat pipe_heat works balloons spans cooling pipe_kinds belts ships robots elevators holes airships old_ends yards quiet cranes rovers carried aims weight alarms marks crafts faults ends);
    out
}

/// A base of each age, run a while, saved and loaded: the loaded one's save is the save it came from.
#[test]
#[ignore = "a look at every camp"]
fn a_loaded_camp_saves_the_same() {
    let names = std::env::var("CAMPS").unwrap_or("steam iron electric compute space factory".into());
    for name in names.split(' ') {
        let (tx, rx) = channel();
        let mut s = Server::with_world(World::with_grid(1536, 32, 1, None, None, 0.0, crate::gen_arg(-1, 1, 0)), 1, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        l.send(ToServer::hello("ape".into()));
        s.tick();
        l.send(ToServer::Chat(format!("/start {name}")));
        for _ in 0..std::env::var("TICKS").ok().and_then(|v| v.parse().ok()).unwrap_or(2413) {
            s.tick();
        }
        let a = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
        let b = Server::from_save(a.clone(), channel().1).snapshot();
        let d = apart(&a, &b);
        eprintln!("== {name}: {} parts differ", d.len());
        d.iter().for_each(|l| eprintln!("  {l}"));
        // (and goes on as the one that was never saved)
        let mins = std::env::var("MINS").ok().and_then(|v| v.parse().ok()).unwrap_or(5);
        let (tx, rx) = channel();
        let mut t = Server::from_save(a, rx);
        let (m, sv) = local();
        tx.send(sv).unwrap();
        m.send(ToServer::hello("ape".into()));
        let made = |s: &Server| s.item_made.clone();
        let was = [made(&s), made(&t)];
        for _ in 0..mins * 1200 {
            s.tick();
            t.tick();
            drain(&l);
            drain(&m);
        }
        let now = [made(&s), made(&t)];
        for k in now[0].keys().chain(now[1].keys()).collect::<std::collections::BTreeSet<_>>() {
            let d = [0, 1].map(|i| now[i].get(k).unwrap_or(&0) - was[i].get(k).unwrap_or(&0));
            if (d[0] - d[1]).abs() as f64 > 3.0 + 0.1 * d[0].abs().max(d[1].abs()) as f64 {
                eprintln!("  {name}: {} {} without a load, {} with", ITEMS.name(*k), d[0], d[1]);
            }
        }
    }
}

/// Random pipes, tanks, pumps and boilers with water poured in and scooped out, cells laid and dug, saved and loaded: no unit of water is made or lost.
#[test]
fn random_plumbing_keeps_its_water() {
    let env = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let mut bad = Vec::new();
    for seed in env("SWARM_FROM", 0)..env("SWARM_FROM", 0) + env("SWARM_N", 4) {
        if let Err(e) = plumb(seed, env("SWARM_TICKS", 1000) as u32) {
            eprintln!("seed {seed}: {e}");
            bad.push(seed);
        }
    }
    assert!(bad.is_empty(), "seeds {bad:?}");
}

const PLUMB: [&str; 12] = ["copper pipe", "copper pipe", "copper pipe", "copper pipe", "clear copper pipe", "lagged pipe", "pressure tank", "welded pressure tank", "safety valve", "electric pump", "boiler inlet", "air"];

fn plumb(seed: u64, ticks: u32) -> Result<(), String> {
    let mut y = yard(seed ^ 0x9e37);
    // (a floor of its own over the first)
    let low = Block { pos: y.low.pos + IVec3::Z * 6, ..y.low };
    let size = [5u64, 4, 4];
    let cell = |r: &mut Rng| Block { pos: low.pos + IVec3::new(r.n(size[0]) as i32, r.n(size[1]) as i32, r.n(size[2]) as i32), ..low };
    let mut last: std::collections::VecDeque<String> = Default::default();
    let bucket = ITEMS.named("bucket").unwrap();
    let mut wettest = 0;
    for t in 0..ticks {
        let said = match y.r.n(12) {
            0..=2 => {
                let b = cell(&mut y.r);
                let m = id(y.r.one(&PLUMB));
                let m = if y.s.world.block(b) == AIR { m } else { AIR };
                let up = phys::up(&y.s.world, y.s.world.block_centre(b));
                y.l.send(ToServer::Creative(true));
                y.l.send(ToServer::Move { pos: (y.s.world.block_centre(low) + up * 5.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
                y.l.send(ToServer::Edit { seq: 1, shape: Shape::one(b), material: m, put: None });
                format!("{t}: lay {:?} {:?}", b.pos - low.pos, BLOCKS.get(m).map(|d| &d.name))
            }
            3 if !y.s.clients.is_empty() => {
                let b = cell(&mut y.r);
                let fill = y.r.n(3) == 0;
                let c = &mut y.s.clients[0];
                c.creative = false;
                c.phys.pos = y.s.world.block_centre(b);
                let k = c.hand as usize;
                // (a full bucket out of nothing: booked as made)
                if c.slots[k].is_none_or(|s| s.item != bucket) || c.slots[k].is_some_and(|s| s.payload == 0) && !fill {
                    c.slots[k] = Some(Stack { payload: engine::items::bucket_payload(engine::fluids::WATER, engine::liquid::U, 15.0), ..Stack::new(bucket, 1) });
                    c.water = 0;
                    y.s.made += y.s.water_ledger();
                }
                let did = y.s.bucket(0, b, fill);
                format!("{t}: bucket fill {fill} {:?} {did}", b.pos - low.pos)
            }
            _ => String::new(),
        };
        if !said.is_empty() {
            last.push_back(said);
            if last.len() > 6 {
                last.pop_front();
            }
        }
        y.s.tick();
        drain(&y.l);
        if t % 200 == 199 {
            let was = y.s.water_ledger();
            load(&mut y)?;
            if y.s.water_ledger() != was {
                return Err(format!("the load at {t}: {was} then {}", y.s.water_ledger()));
            }
        }
        let w = y.s.water_ledger();
        if w != 0 {
            return Err(format!("tick {t}: water is {w} off after {last:?}"));
        }
        wettest = wettest.max(y.s.pipes.net.held_water());
    }
    // (water did go in)
    if wettest < engine::liquid::U && ticks >= 1000 { Err(format!("a dry run: {wettest} units")) } else { Ok(()) }
}
