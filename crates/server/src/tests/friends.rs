//! Friends on one server: seeded players come and go, die, share chests and machines and dig in each other's camp, through restarts.
use super::*;
use std::collections::BTreeMap;

type L = Link<ToServer, ToClient>;

/// What a client knows of the world from what it was told: two clients of one server know the same, however long each is there.
#[derive(Default)]
struct View {
    me: u32,
    told: BTreeMap<&'static str, BTreeMap<String, String>>,
    edits: std::collections::HashMap<Block, u16>,
    bodies: BTreeMap<u32, engine::rigid::Rigid>,
    slots: Vec<Slot>,
    chest: Option<(Block, Vec<Slot>)>,
    dead: bool,
    /// What it asked for and got, and what was refused.
    did: (u32, u32),
}

impl View {
    fn set(&mut self, what: &'static str, k: impl std::fmt::Debug, v: Option<String>) {
        let m = self.told.entry(what).or_default();
        match v {
            Some(v) => m.insert(format!("{k:?}"), v),
            None => m.remove(&format!("{k:?}")),
        };
    }
    fn all(&mut self, what: &'static str, v: String) {
        self.told.insert(what, [("all".to_string(), v)].into());
    }

    /// Takes everything `l` was sent.
    fn read(&mut self, l: &L) {
        for m in drain(l) {
            match m {
                ToClient::Welcome { id, .. } => self.me = id,
                ToClient::Edits(v) => self.edits.extend(v),
                ToClient::Unedit(v) => v.iter().for_each(|b| drop(self.edits.remove(b))),
                ToClient::Rigid { mut full, poses, gone, loose } => {
                    engine::rigid::with_loose(&mut full, &loose);
                    self.bodies.extend(full.into_iter().map(|b| (b.id, b)));
                    for (id, p, r) in poses {
                        if let Some(b) = self.bodies.get_mut(&id) {
                            (b.pos, b.rot) = (DVec3::from_array(p), glam::DQuat::from_array(r));
                        }
                    }
                    gone.iter().for_each(|id| drop(self.bodies.remove(id)));
                }
                ToClient::Cells(v) => {
                    let mut all = engine::rigid::Bodies::default();
                    all.list = std::mem::take(&mut self.bodies).into_values().collect();
                    for (id, c, m) in v {
                        all.set_cell(id, glam::IVec3::from_array(c), m);
                    }
                    self.bodies = all.list.into_iter().map(|b| (b.id, b)).collect();
                }
                ToClient::Players(v) => {
                    self.told.remove("players");
                    v.iter().for_each(|p| self.set("players", p.id, Some(format!("{} {} {:?} {}", p.name, p.hand, p.wear, p.off))));
                }
                ToClient::Piles(v) => v.iter().for_each(|(b, s)| self.set("piles", b, s.iter().any(Option::is_some).then(|| format!("{s:?}")))),
                ToClient::Taken(v) => v.iter().for_each(|(b, y)| self.set("taken", b, Some(format!("{y}")).filter(|_| *y != engine::clutter::BACK))),
                ToClient::Fires(v) => v.iter().for_each(|(b, on)| self.set("fires", b, on.then(String::new))),
                ToClient::Pots(v) => v.iter().for_each(|(b, on)| self.set("pots", b, on.then(String::new))),
                ToClient::Held(v) => v.iter().for_each(|(b, on)| self.set("held", b, on.then(String::new))),
                ToClient::Heats(v) => v.iter().for_each(|(b, h)| self.set("heats", b, (*h > 0).then(|| h.to_string()))),
                ToClient::Turning(v) => v.iter().for_each(|(b, h)| self.set("turning", b, (*h > 0).then(|| h.to_string()))),
                ToClient::Boilers(v) => v.iter().for_each(|(b, x, y)| self.set("boilers", b, (*x != 100 || *y != 100).then(|| format!("{x} {y}")))),
                ToClient::Pipes(v) => v.iter().for_each(|(b, f, p, s, t, w, k)| self.set("pipes", b, (*f > 0 || *p > 0 || *s > 0).then(|| format!("{f} {p} {s} {t} {w:?} {k}")))),
                ToClient::Carts { seen, gone } => {
                    seen.iter().for_each(|c| self.set("carts", c.id, Some(format!("{c:?}"))));
                    gone.iter().for_each(|id| self.set("carts", id, None));
                }
                ToClient::Robots { seen, gone, plans } => {
                    seen.iter().for_each(|r| self.set("robots", r.id, Some(String::new())));
                    gone.iter().for_each(|id| self.set("robots", id, None));
                    plans.iter().for_each(|(b, m)| self.set("plans", b, m.map(|m| m.to_string())));
                }
                ToClient::Signs(v) => v.iter().for_each(|(b, s)| self.set("signs", b, s.map(|s| format!("{s:?}")))),
                ToClient::Layers(v) => v.iter().for_each(|(c, s)| self.set("layers", c, s.map(|s| format!("{s:?}")))),
                ToClient::Dials { ships, walls } => {
                    ships.iter().for_each(|(b, r)| self.set("ship dials", b, r.as_ref().map(|r| format!("{r:?}"))));
                    walls.iter().for_each(|(b, r)| self.set("wall dials", b, r.map(|r| format!("{r:?}"))));
                }
                ToClient::Findings(v) => v.iter().for_each(|f| self.set("findings", f.at, Some(format!("{f:?}")))),
                ToClient::Looks(v) => {
                    self.told.remove("looks");
                    v.iter().for_each(|(id, s)| self.set("looks", id, Some(s.clone())));
                }
                ToClient::Spans(v) => self.all("spans", format!("{v:?}")),
                ToClient::Satellites(v) => self.all("satellites", format!("{v:?}")),
                ToClient::Tethers(v) => self.all("tethers", format!("{v:?}")),
                ToClient::Places(v) => self.all("places", format!("{v:?}")),
                ToClient::Alarms(v) => self.all("alarms", format!("{v:?}")),
                ToClient::QuietVents(v) => self.all("quiet vents", format!("{v:?}")),
                ToClient::Slipway { body, cells, .. } => self.set("slipways", body, (!cells.is_empty()).then(|| format!("{cells:?}"))),
                ToClient::Tide { body, steps } => self.set("tide", body, Some(steps.to_string())),
                ToClient::Mass { body, kg } => self.set("mass", body, Some(kg.to_string())),
                ToClient::Inventory { slots, .. } => self.slots = slots,
                ToClient::Chest { at, slots } => self.chest = Some((at, slots)),
                ToClient::Done { ok, .. } => (self.did.0, self.did.1) = (self.did.0 + ok as u32, self.did.1 + !ok as u32),
                ToClient::Vitals { dead, .. } => self.dead = dead.is_some(),
                _ => {}
            }
        }
    }

    /// Where the two differ, a line each.
    fn unlike(&self, o: &View) -> Vec<String> {
        let mut v = Vec::new();
        let cells = self.edits.iter().filter(|(b, m)| o.edits.get(b) != Some(m)).chain(o.edits.iter().filter(|(b, _)| !self.edits.contains_key(b)));
        v.extend(cells.map(|(b, _)| format!("cell {b:?}: {:?} and {:?}", self.edits.get(b), o.edits.get(b))));
        for id in self.bodies.keys().chain(o.bodies.keys()) {
            let of = |x: &View| x.bodies.get(id).map(|b| (b.dims, b.cells.clone(), b.pos, b.loose.map(|l| l.stack)));
            if of(self) != of(o) {
                let short = |x: &View| x.bodies.get(id).map(|b| (b.dims, b.pos, b.loose.map(|l| l.stack)));
                v.push(format!("body {id}: {:?} and {:?}", short(self), short(o)));
            }
        }
        let empty = BTreeMap::new();
        for what in self.told.keys().chain(o.told.keys()).collect::<std::collections::BTreeSet<_>>() {
            let (a, b) = (self.told.get(what).unwrap_or(&empty), o.told.get(what).unwrap_or(&empty));
            // (a spectator is told of itself, and nobody else is)
            let me = |k: &String| matches!(*what, "players" | "looks") && [self.me, o.me].iter().any(|m| m.to_string() == *k);
            for k in a.keys().chain(b.keys()).filter(|k| !me(k) && a.get(*k) != b.get(*k)) {
                v.push(format!("{what} {k}: {:?} and {:?}", a.get(k), b.get(k)));
            }
        }
        v
    }
}

/// A small generator of its own: the same seed plays the same game.
struct Dice(u64);
impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}

struct Friend {
    name: String,
    link: Option<L>,
    view: View,
    /// Ticks in a row its open chest showed otherwise than it was: a machine that works after the windows are told shows a tick later.
    late: u32,
}

/// `ticks` of four friends in the camp of `/start <camp>`, the server started again from its save every `again` ticks: the first thing wrong.
fn play(seed: u64, camp: &str, ticks: u64, again: u64) -> Result<(u32, u32), String> {
    let (mut got, mut refused) = (0, 0);
    let (moved, took) = (&mut got, &mut refused);
    let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 77);
    let (mut tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(256, 32, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    // (chests and a fire of everybody's by the spawn, as a bare world has none)
    let (_, under) = on_land(&s);
    for (k, name) in ["chest", "chest", "campfire", "bed", "chair"].iter().enumerate() {
        let b = Block { pos: under.pos + glam::IVec3::new(k as i32 - 3, 2, 1), ..under };
        let m = BLOCKS.id(name);
        if s.world.block(b) == AIR {
            s.world.set_block(b, m);
        }
    }
    let join = |tx: &std::sync::mpsc::Sender<Link<ToClient, ToServer>>, name: &str| {
        let (c, sv) = local();
        tx.send(sv).unwrap();
        c.send(ToServer::hello(name.into()));
        c.send(ToServer::Input(Input::default()));
        c
    };
    let mut all: Vec<Friend> = (0..4).map(|k| Friend { name: format!("f{k}"), link: Some(join(&tx, &format!("f{k}"))), view: View::default(), late: 0 }).collect();
    s.tick();
    let (pole, _) = on_land(&s);
    s.put(0, pole, DVec3::X);
    if !camp.is_empty() {
        all[0].link.as_ref().unwrap().send(ToServer::Chat(format!("/start {camp}")));
        s.tick();
    }
    let mut cells: Vec<(Block, u16)> = Vec::new();
    let recipes: Vec<String> = engine::recipes::RECIPES.rows.iter().map(|r| r.name.clone()).collect();
    let mut log: std::collections::VecDeque<String> = Default::default();
    for t in 1..ticks {
        if t % 50 == 1 {
            cells = s.snapshot().edits.into_iter().filter(|e| e.1 != AIR).collect();
        }
        for f in &mut all {
            let Some(l) = &f.link else {
                if d.below(40) == 0 {
                    (f.link, f.view) = (Some(join(&tx, &f.name)), View::default());
                }
                continue;
            };
            if f.view.dead && d.below(10) == 0 {
                l.send(ToServer::Respawn);
                continue;
            }
            if d.below(3) > 0 || cells.is_empty() {
                continue;
            }
            let feet = s.clients.iter().find(|c| c.player.name == f.name).map_or(pole, |c| c.phys.pos);
            let near: Vec<(Block, u16)> = cells.iter().filter(|e| s.world.block_centre(e.0).distance(feet) < 5.5).copied().collect();
            let cell = |d: &mut Dice| if near.is_empty() { cells[d.below(cells.len())] } else { near[d.below(near.len())] };
            // (mostly things that hold something, and mostly what lies in them)
            let holds: Vec<(Holder, usize)> = near.iter().flat_map(|e| {
                let chest = s.chests.get(&key(e.0)).map(|v| (Holder::Chest(e.0), v.len())).or(BLOCKS.get(e.1).is_some_and(|d| d.name.ends_with("chest")).then_some((Holder::Chest(e.0), items::CHEST_SLOTS)));
                chest.into_iter().chain(s.furnaces.contains_key(&key(e.0)).then_some((Holder::Furnace(e.0), engine::furnace::SLOTS)))
            }).collect();
            let full = |h: Holder, k: usize| match h {
                Holder::Ape => f.view.slots.get(k).is_some_and(Option::is_some),
                Holder::Chest(b) => s.chests.get(&key(b)).is_some_and(|v| v.get(k).is_some_and(Option::is_some)),
                Holder::Furnace(b) => s.furnaces.get(&key(b)).is_some_and(|v| v.slots.get(k).is_some_and(Option::is_some)),
                _ => true,
            };
            let mut sent = Vec::new();
            match d.below(100) {
                0 => {
                    f.link = None;
                    continue;
                }
                1 => sent.push(ToServer::Chat("/hurt 40".into())),
                2 => sent.push(ToServer::Chat(["/give cobblestone 70", "/give chest 2", "/give oak_log 9", "/give water_bucket", "/give berries 7", "/give campfire 2", "/give steel_pick", "/give basket"][d.below(8)].into())),
                3 => sent.push(ToServer::Chat("/playmode survival".into())),
                4 => sent.push(ToServer::Chat(["/playmode creative", "/playmode spectator"][d.below(2)].into())),
                5..=16 => {
                    let b = cells[d.below(cells.len())].0;
                    let p = s.world.block_centre(b);
                    let p = p + phys::up(&s.world, p) * (0.6 + d.below(3) as f64);
                    if !phys::blocked(&s.world, p) {
                        sent.push(ToServer::Move { pos: p.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
                        sent.push(ToServer::Input(Input::default()));
                    }
                }
                17..=60 => {
                    let side = |d: &mut Dice| match d.below(8) {
                        0..=3 => (Holder::Ape, d.below(items::SLOTS) as u16),
                        4 | 5 => (Holder::Chest(cell(d).0), d.below(items::CHEST_SLOTS) as u16),
                        6 => (Holder::Furnace(cell(d).0), d.below(engine::furnace::SLOTS) as u16),
                        _ => (Holder::Ground, 0),
                    };
                    let held = |d: &mut Dice| match holds.is_empty() || d.below(2) == 0 {
                        true => (Holder::Ape, d.below(items::SLOTS) as u16),
                        false => {
                            let (h, n) = holds[d.below(holds.len())];
                            (h, d.below(n) as u16)
                        }
                    };
                    let (from, to) = match d.below(4) {
                        0 => (side(&mut d), side(&mut d)),
                        _ => ((0..30).map(|_| held(&mut d)).find(|(h, k)| full(*h, *k as usize)).unwrap_or((Holder::Ape, 0)), held(&mut d)),
                    };
                    sent.push(ToServer::Items { seq: t as u32, from, to, n: 1 + d.below(20) as u16 });
                }
                61..=75 => sent.push(ToServer::Use(cell(&mut d).0)),
                76 => sent.push(ToServer::Close),
                77 | 78 => sent.push(ToServer::Craft { recipe: recipes[d.below(recipes.len())].clone(), n: 1 + d.below(5) as u16 }),
                79..=84 => sent.push(ToServer::Edit { seq: t as u32, shape: Shape::one(cell(&mut d).0), material: AIR, put: None }),
                85..=90 => {
                    let b = cell(&mut d).0;
                    let k = d.below(items::HOTBAR);
                    sent.push(ToServer::Hand(k as u8));
                    if let Some(st) = f.view.slots.get(k).copied().flatten() {
                        sent.push(ToServer::Edit { seq: t as u32, shape: Shape::one(Block { pos: b.pos + glam::IVec3::new(d.below(3) as i32 - 1, 0, 1), ..b }), material: st.item, put: None });
                    }
                }
                91 => sent.push(ToServer::Strike(cell(&mut d).0)),
                92 => sent.push(ToServer::Eat),
                93 => sent.push(ToServer::Wrench(cell(&mut d).0)),
                94 => sent.push(ToServer::Choose { at: cell(&mut d).0, cast: Some(recipes[d.below(recipes.len())].clone()) }),
                95 => sent.push(ToServer::Choose { at: cell(&mut d).0, cast: None }),
                96 => sent.push(ToServer::Bucket { seq: t as u32, at: Block { pos: cell(&mut d).0.pos + glam::IVec3::Z, ..cell(&mut d).0 }, fill: d.below(2) == 0 }),
                97 => {
                    if let Some(b) = s.world.rigid.list.get(d.below(s.world.rigid.list.len())) {
                        sent.push(ToServer::Body { seq: t as u32, id: b.id, at: [d.below(3) as i32; 3], material: AIR });
                    }
                }
                98 => sent.push(ToServer::Cut { shape: engine::cut::Shape::default() }),
                _ => {
                    if let Some(c) = s.carts.first() {
                        sent.push(ToServer::Cart { id: c.id, take: d.below(2) == 0 });
                    }
                }
            }
            for m in sent {
                if !matches!(m, ToServer::Input(_)) {
                    log.push_back(format!("{t} {}: {m:?}", f.name));
                }
                l.send(m);
            }
            while log.len() > 14 {
                log.pop_front();
            }
        }
        let was = |log: &std::collections::VecDeque<String>| log.iter().map(|l| format!("\n    {l}")).collect::<String>();
        s.tick();
        if let Some((k, held, made)) = s.item_ledger().first() {
            return Err(format!("tick {t}: {held} {} held, {made} made{}", ITEMS.name(*k), was(&log)));
        }
        if s.water_ledger() != 0 {
            return Err(format!("tick {t}: {} units of water appeared{}", s.water_ledger(), was(&log)));
        }
        for f in &mut all {
            let Some(l) = &f.link else { continue };
            f.view.read(l);
            let Some(c) = s.clients.iter().find(|c| c.player.name == f.name) else { return Err(format!("tick {t}: {} is not there", f.name)) };
            (*moved, *took) = (*moved + f.view.did.0, *took + f.view.did.1);
            f.view.did = (0, 0);
            // (a battery is told by the kilojoule, a worn suit by the percent)
            let kj = |s: Option<&Slot>| s.map(|s| s.map(items::by_the_kilojoule));
            if (0..items::SLOTS).any(|k| kj(f.view.slots.get(k)) != kj(c.slots.get(k)) && (k < items::WEAR_AT || f.view.slots[k].map(|s| s.item) != c.slots[k].map(|s| s.item))) {
                let off: Vec<String> = (0..f.view.slots.len().max(c.slots.len())).filter(|k| f.view.slots.get(*k) != c.slots.get(*k)).map(|k| format!("{k}: {:?} and {:?}", f.view.slots.get(k), c.slots.get(k))).collect();
                return Err(format!("tick {t}: {} sees other slots than it has: {off:?}{}", f.name, was(&log)));
            }
            if let Some(b) = c.chest {
                let i = s.clients.iter().position(|c| c.player.name == f.name).unwrap();
                let kj = |v: Vec<Slot>| -> Vec<Slot> { v.iter().map(|s| s.map(items::by_the_kilojoule)).collect() };
                f.late = if f.view.chest.clone().map(|(b, v)| (b, kj(v))) != Some((b, kj(s.chest_slots(i, b)))) { f.late + 1 } else { 0 };
                if f.late > 2 {
                    let (sees, is) = (f.view.chest.clone(), s.chest_slots(i, b));
                    let off: Vec<String> = (0..is.len()).filter(|k| sees.as_ref().is_none_or(|v| v.1.get(*k) != is.get(*k))).map(|k| format!("{k}: {:?} and {:?}", sees.as_ref().map(|v| v.1.get(k)), is[k])).collect();
                    return Err(format!("tick {t}: {} sees another chest at {b:?}, {:?}, than there is: {off:?}{}", f.name, BLOCKS.get(s.world.block(b)).map(|d| &d.name), was(&log)));
                }
            }
        }
        if t % 100 == 0 {
            // one who comes in now sees what those see who have been there
            let l = join(&tx, "late");
            let mut late = View::default();
            for _ in 0..2 {
                s.tick();
                late.read(&l);
                all.iter_mut().for_each(|f| if let Some(l) = &f.link { f.view.read(l) });
            }
            for f in all.iter().filter(|f| f.link.is_some()) {
                let mut off = f.view.unlike(&late);
                if !off.is_empty() {
                    let n = off.len();
                    off.truncate(12);
                    return Err(format!("tick {t}: {} and one who comes in now see {n} things otherwise:\n  {}{}", f.name, off.join("\n  "), was(&log)));
                }
            }
            drop(l);
            s.tick();
// (gone again, unless it picked something up)
            if s.absent.get("late").is_some_and(|a| a.slots.iter().all(Option::is_none)) {
                s.absent.remove("late");
            }
            all.iter_mut().for_each(|f| if let Some(l) = &f.link { f.view.read(l) });
        }
        if t % again == 0 {
            // the server is started again from its save: nothing is lost, nothing doubled
            let mut snap = s.snapshot();
            let held = s.held_now();
            let save = crate::save::Save::from_bytes(&snap.to_bytes()).map_err(|e| format!("tick {t}: the save does not load: {e}{}", was(&log)))?;
            let (tx2, rx) = channel();
            let new = Server::from_save(save, rx);
            let now = new.held_now();
            let off: Vec<String> = held.keys().chain(now.keys()).filter(|k| held.get(k).unwrap_or(&0) != now.get(k).unwrap_or(&0)).map(|k| format!("{}: {:?} then {:?}", ITEMS.name(*k), held.get(k), now.get(k))).collect();
            if !off.is_empty() {
                return Err(format!("tick {t}: a restart changed what there is: {off:?}{}", was(&log)));
            }
            let mut back = new.snapshot();
            for x in [&mut snap, &mut back] {
                x.rigid.list.iter_mut().filter_map(|b| b.loose.as_mut()).for_each(|l| l.wait = (0, 0));
            }
            // (what weighs nothing yet is weighed anew)
            if snap.weight == Default::default() {
                back.weight = Default::default();
            }
            if back != snap {
                macro_rules! differ {
                    ($($f:ident)*) => { [$((stringify!($f), back.$f != snap.$f)),*] };
                }
                let off: Vec<&str> = differ!(edits players water made removed sea_extra tick air reaches rain held gen dev_heat heat booked kinds chambers crust snow ground gens looks rigid land scars carts melts pipes steam charge cable_heat pipe_heat works balloons spans cooling pipe_kinds belts ships robots elevators holes airships old_ends yards quiet cranes rovers carried aims weight alarms marks crafts faults ends).iter().filter(|f| f.1).map(|f| f.0).collect();
                eprintln!("seed {seed} {camp} tick {t}: a restart changed {off:?}");
                if back.rigid != snap.rigid {
                    let (a, b) = (&snap.rigid.list, &back.rigid.list);
                    eprintln!("  bodies {} then {}, the same but for {:?}", a.len(), b.len(), a.iter().filter(|x| !b.contains(x)).take(2).map(|x| (x.id, x.pos, b.iter().find(|y| y.id == x.id).map(|y| y.pos))).collect::<Vec<_>>());
                }
            }
            (s, tx) = (new, tx2);
            for f in &mut all {
                (f.link, f.view) = (Some(join(&tx, &f.name)), View::default());
            }
            log.push_back(format!("{t} the server started again"));
            s.tick();
            all.iter_mut().for_each(|f| if let Some(l) = &f.link { f.view.read(l) });
        }
    }
    Ok((got, refused))
}

/// A short game of each hunt below, so that they stay true: nothing lost or doubled, everybody sees the same, nobody left behind by the ship.
#[test]
fn friends_share_a_camp_and_a_ship() {
    for r in [play(1, "iron", 500, 160), crew(6, "space", 400).map(|_| (1, 0)), crew(3, "pad", 1200).map(|_| (1, 0))] {
        assert!(r.as_ref().is_ok_and(|n| n.0 > 0), "{}", r.unwrap_err());
    }
}

/// To hunt with: `FRIENDS=1,2,3 CAMPS=iron,space TICKS=3000 cargo test -p server -- --ignored --nocapture friends_hunt`.
#[test]
#[ignore = "a hunt, by hand"]
fn friends_hunt() {
    let var = |k: &str, or: &str| std::env::var(k).unwrap_or(or.into());
    let ticks = var("TICKS", "2000").parse().unwrap();
    for camp in var("CAMPS", ",steam,iron,electric,compute,space").split(',') {
        for seed in var("FRIENDS", "1,2,3,4").split(',') {
            let (seed, camp) = (seed.parse().unwrap(), camp.to_string());
            let r = std::thread::Builder::new().stack_size(64 << 20).spawn({ let camp = camp.clone(); move || play(seed, &camp, ticks, 330) }).unwrap().join();
            match r {
                Ok(Ok(n)) => println!("ok seed {seed} camp '{camp}': {n:?} done and refused"),
                Ok(Err(e)) => println!("WRONG seed {seed} camp '{camp}': {e}"),
                Err(_) => println!("PANIC seed {seed} camp '{camp}'"),
            }
        }
    }
}

/// Four friends on a real server over TCP, which is killed at a bad moment or stopped, again and again, on one world: each time the save loads and
/// its water adds up, and after a stop everybody has what they last saw. `SERVER=<technoape-server> ROUNDS=10 cargo test -p server -- --ignored --nocapture friends_over_tcp`.
#[test]
#[ignore = "a hunt, by hand: half a minute a round"]
fn friends_over_tcp() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let var = |k: &str, or: &str| std::env::var(k).unwrap_or(or.into());
    let exe = var("SERVER", "../../target/play/technoape-server");
    let dir = std::env::temp_dir().join(format!("technoape-friends-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("w.sav");
    if let Ok(old) = std::env::var("SAVE") {
        std::fs::copy(old, &path).unwrap();
    }
    let addr = format!("127.0.0.1:{}", var("PORT", "7801"));
    let mut d = Dice(var("SEED", "1").parse().unwrap());
    let camp = var("CAMP", "electric");
    let w = World::with_grid(768, engine::bodies::moon_columns(768), 1, None, None, 0.0, engine::world::GENERATION);
    for round in 0..var("ROUNDS", "10").parse::<usize>().unwrap() {
        // (`OLD`: an older build's server for the first three rounds, whose save the newer goes on with)
        let exe = std::env::var("OLD").ok().filter(|_| round < 3).unwrap_or(exe.clone());
        let mut child = Command::new(&exe).args(["flat=1", "planet=768", "seed=1", &format!("listen={addr}"), &format!("save={}", path.display())]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let join = |name: &str| {
            let t = Instant::now();
            let stream = loop {
                match std::net::TcpStream::connect(&addr) {
                    Ok(s) => break s,
                    Err(e) => assert!(t.elapsed() < Duration::from_secs(200), "no server: {e}"),
                }
                std::thread::sleep(Duration::from_millis(100));
            };
            let l = engine::net::join(stream).unwrap();
            l.send(ToServer::hello(name.into()));
            l.send(ToServer::Input(Input::default()));
            l
        };
        let mut all: Vec<Friend> = (0..4).map(|k| Friend { name: format!("f{k}"), link: Some(join(&format!("f{k}"))), view: View::default(), late: 0 }).collect();
        std::thread::sleep(Duration::from_secs(2));
        if round == 0 && std::env::var("SAVE").is_err() {
            all[0].link.as_ref().unwrap().send(ToServer::Chat(format!("/start {camp}")));
        }
        let (stops, t) = (round % 3 == 2, Instant::now());
        // (the autosave is due every 30 s: most kills fall about it)
        let end = Duration::from_millis(30_500 + d.below(3000) as u64);
        let (mut seq, mut did) = (0, (0, 0));
        let mut feet: Vec<Option<Block>> = vec![None; 4];
        while t.elapsed() < end {
            std::thread::sleep(Duration::from_millis(50));
            for (k, f) in all.iter_mut().enumerate() {
                let Some(l) = &f.link else {
                    if d.below(20) == 0 {
                        (f.link, f.view) = (Some(join(&f.name)), View::default());
                    }
                    continue;
                };
                f.view.read(l);
                (did.0, did.1, f.view.did) = (did.0 + f.view.did.0, did.1 + f.view.did.1, (0, 0));
                if d.below(150) == 0 {
                    f.link = None;
                    continue;
                }
                if f.view.dead {
                    l.send(ToServer::Respawn);
                }
                let mut holds: Vec<Block> = f.view.edits.iter().filter(|e| BLOCKS.get(*e.1).is_some_and(|d| d.name.contains("chest") || d.name.contains("furnace"))).map(|e| *e.0).collect();
                holds.sort_unstable_by_key(|b| key(*b));
                if holds.is_empty() {
                    continue;
                }
                seq += 1;
                l.send(ToServer::Input(Input::default()));
                // (beside a chest, and now and then beside another)
                if feet[k].is_none() || d.below(60) == 0 {
                    let b = holds[d.below(holds.len())];
                    feet[k] = Some(b);
                    let p = w.block_centre(b);
                    l.send(ToServer::Move { pos: (p + phys::up(&w, p) * 1.2).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
                }
                let near: Vec<Block> = holds.iter().filter(|b| feet[k].is_some_and(|f| f.face == b.face && (f.pos - b.pos).abs().max_element() < 4)).copied().collect();
                let side = |d: &mut Dice| match d.below(3) {
                    0 => (Holder::Ape, d.below(items::HOTBAR) as u16),
                    1 => (Holder::Chest(near[d.below(near.len())]), d.below(8) as u16),
                    _ => (Holder::Furnace(near[d.below(near.len())]), d.below(4) as u16),
                };
                let (from, to) = (side(&mut d), side(&mut d));
                l.send(match d.below(12) {
                    0 => ToServer::Chat(["/give cobblestone 70", "/give oak_log 9", "/give berries 7", "/hurt 40"][d.below(4)].into()),
                    1 => ToServer::Use(near[d.below(near.len())]),
                    2 => ToServer::Items { seq, from, to: (Holder::Ground, 0), n: 1 + d.below(20) as u16 },
                    3 => ToServer::Items { seq, from: (Holder::Ground, 0), to, n: 1 + d.below(20) as u16 },
                    _ => ToServer::Items { seq, from, to, n: 1 + d.below(20) as u16 },
                });
            }
        }
        if stops {
            // (hands off, so that what they see is what they have)
            std::thread::sleep(Duration::from_millis(1500));
            all.iter_mut().for_each(|f| if let Some(l) = &f.link { f.view.read(l) });
            child.stdin.take().unwrap().write_all(b"stop\n").unwrap();
        } else {
            child.kill().unwrap();
        }
        child.wait().unwrap();
        let mut s = Server::from_save(crate::save::Save::read(&path).unwrap_or_else(|e| panic!("round {round}: the save does not load: {e}")), channel().1);
        s.read_herds(&path);
        assert_eq!(s.water_ledger(), 0, "round {round}: water lost or doubled");
        if stops {
            for f in all.iter().filter(|f| f.link.is_some()) {
                let has = &s.absent.get(&f.name).unwrap_or_else(|| panic!("round {round}: {} is not in the save", f.name)).slots;
                let off: Vec<usize> = (0..items::WEAR_AT).filter(|k| has[*k].map(|s| (s.item, s.n)) != f.view.slots[*k].map(|s| (s.item, s.n))).collect();
                assert!(off.is_empty(), "round {round}: {} saw otherwise than the save has: {:?}", f.name, off.iter().map(|k| (k, f.view.slots[*k], has[*k])).collect::<Vec<_>>());
            }
        }
        println!("round {round}: {} after {:.1} s, {did:?} done and refused, {} players, {} kinds of things", if stops { "stopped" } else { "killed" }, t.elapsed().as_secs_f64(), s.absent.len(), s.held_now().len());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `ticks` of three friends in one ship: they take its helm, its chair and its pods from each other, fly it, get out, die, leave and come back, and the server
/// starts again from its save; `from` the pad, in space ("space") or half way to Luna ("way"). The first thing wrong.
fn crew(seed: u64, from: &str, ticks: u64) -> Result<String, String> {
    use glam::IVec3;
    let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 5);
    let names = ["ann", "bob", "cy"];
    let (mut s, l, mut tx) = if from == "pad" {
        let (tx, rx) = channel();
        let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
        let l: Vec<L> = names.iter().map(|n| super::dangers::join(&mut s, &tx, n)).collect();
        let helm = super::ships::built(&mut s);
        super::ships::run(&mut s, 1.0);
        l[0].send(ToServer::Use(helm));
        s.tick();
        (s, l, tx)
    } else {
        super::dangers::crossing(&names, 900.0)
    };
    let mut links: Vec<Option<L>> = l.into_iter().map(Some).collect();
    if from == "space" {
        s.ships[0].cross = None;
        s.ships[0].to = None;
    }
    let (helm, flip, id) = (s.ships[0].helm, s.ships[0].flip, s.ships[0].body);
    let cell = |x: i32, y: i32, z: i32| helm + IVec3::new(x, if flip { -y } else { y }, z);
    let (chair, pod) = (cell(-1, 1, 0), cell(-2, 0, 0));
    let on = IVec3::new(0, if flip { -1 } else { 1 }, 0);
    s.world.rigid.set_cells(id, &[(chair, BLOCKS.id("chair")), (pod, BLOCKS.id("sleeping pod foot 1")), (pod + on, BLOCKS.id("sleeping pod head 1"))]);
    let mut log: std::collections::VecDeque<String> = Default::default();
    // where each was aboard as it left: it comes back there
    let mut left: [Option<DVec3>; 3] = [None; 3];
    let (mut again, mut lands) = (0, 0);
    let mut held = s.held_now();
    s.item_made = held.clone();
    for t in 0..ticks {
        for k in 0..3 {
            if d.below(25) > 0 {
                continue;
            }
            let Some(l) = &links[k] else {
                if d.below(6) == 0 {
                    links[k] = Some(super::dangers::join(&mut s, &tx, names[k]));
                    log.push_back(format!("{t} {} is back", names[k]));
                    let me = s.clients.iter().find(|c| c.player.name == names[k]).unwrap();
                    if let (Some(_), Some(b)) = (left[k].take(), s.ships.first().and_then(|x| s.world.rigid.get(x.body))) {
                        if me.phys.pos.distance(b.pos) > 12.0 && s.ships[0].riders.contains_key(names[k]) {
                            return Err(format!("tick {t}: {} left aboard and is back {:.0} m from the ship: {log:?}", names[k], me.phys.pos.distance(b.pos)));
                        }
                    }
                }
                continue;
            };
            let body = s.ships.first().map(|x| x.body);
            let touch = |at: IVec3| body.map(|id| ToServer::Touch { id, at: at.to_array() });
            let look = DVec3::new(d.below(7) as f64 - 3.0, d.below(7) as f64 - 3.0, d.below(7) as f64 - 3.1).normalize().as_vec3().to_array();
            let m = match d.below(24) {
                0 => {
                    let me = s.clients.iter().find(|c| c.player.name == names[k]).unwrap();
                    left[k] = s.ships.first().filter(|x| x.riders.contains_key(names[k])).map(|_| me.phys.pos);
                    links[k] = None;
                    log.push_back(format!("{t} {} leaves", names[k]));
                    continue;
                }
                1 => Some(ToServer::Chat("/hurt 100".into())),
                2 | 3 => Some(ToServer::Respawn),
                4..=7 => match body {
                    Some(_) => touch(helm),
                    None => s.snapshot().edits.iter().find(|e| engine::ship::is_helm(e.1)).map(|e| ToServer::Use(e.0)),
                },
                8 | 9 => touch(chair),
                10 | 11 => touch(pod),
                12 | 13 => Some(ToServer::Bound(Some(1))),
                14 => Some(ToServer::Bound(None)),
                15 => Some(ToServer::Chat(["/playmode creative", "/playmode survival", "/playmode spectator"][d.below(3)].into())),
                16 => Some(ToServer::Input(Input { jump: true, ..Default::default() })),
                17 => Some(ToServer::Input(Input { down: true, ..Default::default() })),
                18 | 19 => Some(ToServer::Input(Input { mv: [1.0, d.below(3) as f32 - 1.0], fwd: look, ..Default::default() })),
                20 => body.map(|_| ToServer::Body { seq: t as u32, id: body.unwrap(), at: cell(d.below(5) as i32 - 3, d.below(5) as i32 - 2, d.below(4) as i32 - 1).to_array(), material: AIR }),
                // (into the ship by hand, as one who came up to it)
                21 => s.ships.first().and_then(|x| s.world.rigid.get(x.body)).filter(|_| s.ships[0].cross.is_none()).map(|b| ToServer::Move { pos: b.to_world(cell(-1, 0, 0).as_dvec3() + DVec3::new(0.5, 0.5, 0.05)).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 }),
                _ => Some(ToServer::Input(Input::default())),
            };
            if let Some(m) = m {
                if !matches!(&m, ToServer::Input(i) if *i == Input::default()) {
                    log.push_back(format!("{t} {}: {m:?}", names[k]));
                }
                l.send(m);
            }
            while log.len() > 16 {
                log.pop_front();
            }
        }
        let was: Vec<(u32, bool, bool)> = s.clients.iter().map(|c| (c.player.id, s.ships.first().is_some_and(|x| x.riders.contains_key(&c.player.name) && x.cross.is_some_and(|c| c.from != c.to)), c.vitals.dead.is_some())).collect();
        let (n, flying) = (s.ships.len(), s.ships.first().map(|x| x.body));
        s.tick();
        lands += (s.ships.len() < n) as u32;
        let out = |what: String| Err(format!("tick {t}: {what}\n    {}", log.iter().cloned().collect::<Vec<_>>().join("\n    ")));
        if let Some((k, h, m)) = s.item_ledger().first() {
            return out(format!("{h} {} held, {m} made", ITEMS.name(*k)));
        }
        for c in &s.clients {
            let name = &c.player.name;
            if !(c.phys.pos.is_finite() && c.phys.vel.is_finite()) || c.player.pos.iter().any(|x| !x.is_finite()) {
                return out(format!("{name} is nowhere: {} going {}", c.phys.pos, c.phys.vel));
            }
            if c.seat.is_some_and(|x| !x.1.is_finite()) != c.rides {
                return out(format!("{name}: a seat {:?} and rides {}", c.seat, c.rides));
            }
            // (between two worlds nobody is left behind)
            let Some(b) = s.ships.first().filter(|x| Some(x.body) == flying).and_then(|x| s.world.rigid.get(x.body)) else { continue };
            let gone = was.iter().any(|w| w.0 == c.player.id && w.1 && !w.2) && c.vitals.dead.is_none() && !c.spectator && s.ships[0].cross.is_some();
            if gone && c.phys.pos.distance(b.pos) > 15.0 {
                return out(format!("{name} is left {:.0} m behind the ship between two worlds", c.phys.pos.distance(b.pos)));
            }
        }
        let seats: Vec<(&str, DVec3)> = s.clients.iter().filter_map(|c| Some((c.player.name.as_str(), c.seat?.0))).collect();
        for (i, a) in seats.iter().enumerate() {
            if let Some(b) = seats[..i].iter().find(|b| b.1.distance(a.1) < 0.1) {
                return out(format!("{} and {} sit in one seat", a.0, b.0));
            }
        }
        if let Some(x) = s.ships.first() {
            if let Some(p) = x.pilot {
                if !s.clients.iter().any(|c| c.player.id == p && c.rides) {
                    return out("a pilot who does not sit".into());
                }
            }
        }
        links.iter().flatten().for_each(|l| drop(drain(l)));
        if d.below(600) == 0 {
            held = s.held_now();
            let at: Vec<(String, bool)> = s.clients.iter().map(|c| (c.player.name.clone(), s.ships.first().is_some_and(|x| x.riders.contains_key(&c.player.name)))).collect();
            let data = s.data.clone();
            let ships = s.ships.len();
            let (tx2, rx) = channel();
            let bytes = s.snapshot().to_bytes();
            (s, tx) = (Server::from_save(crate::save::Save::from_bytes(&bytes).map_err(|e| format!("tick {t}: {e}"))?, rx), tx2);
            s.data = data;
            if s.held_now() != held {
                return out("a restart changed what there is".into());
            }
            if s.ships.len() != ships {
                return out(format!("{ships} ships, {} after a restart", s.ships.len()));
            }
            log.push_back(format!("{t} the server started again"));
            again += 1;
            for (k, n) in names.iter().enumerate() {
                if links[k].is_some() {
                    links[k] = Some(super::dangers::join(&mut s, &tx, n));
                }
            }
            if let Some((x, b)) = s.ships.first().and_then(|x| Some((x, s.world.rigid.get(x.body)?))) {
                for c in s.clients.iter().filter(|c| c.vitals.dead.is_none() && at.iter().any(|a| a.0 == c.player.name && a.1)) {
                    if c.phys.pos.distance(b.pos) > 12.0 {
                        return Err(format!("tick {t}: {} was aboard and is {:.0} m from the ship after a restart (crossing: {}): {log:?}", c.player.name, c.phys.pos.distance(b.pos), x.cross.is_some()));
                    }
                }
            }
        }
    }
    // (in the end nobody is stuck in a wall)
    for c in s.clients.iter().filter(|c| c.seat.is_none() && !c.spectator && c.vitals.dead.is_none()) {
        if phys::blocked(&s.world, c.phys.pos) {
            return Err(format!("{} stands in a wall in the end: {log:?}", c.player.name));
        }
    }
    let _ = held;
    Ok(format!("{again} restarts, {lands} landings or wrecks, ship {}", s.ships.first().map_or("down".into(), |x| format!("flying, crossing {}", x.cross.is_some()))))
}

/// `CREWS=1,2,3 TICKS=6000 cargo test -p server -- --ignored --nocapture crew_hunt`
#[test]
#[ignore = "a hunt, by hand"]
fn crew_hunt() {
    let var = |k: &str, or: &str| std::env::var(k).unwrap_or(or.into());
    let ticks = var("TICKS", "6000").parse().unwrap();
    for seed in var("CREWS", "1,2,3,4").split(',') {
        for from in ["pad", "space", "way"] {
            let seed = seed.parse().unwrap();
            match std::thread::Builder::new().stack_size(64 << 20).spawn(move || crew(seed, from, ticks)).unwrap().join() {
                Ok(Ok(n)) => println!("ok seed {seed} from {from}: {n}"),
                Ok(Err(e)) => println!("WRONG seed {seed} from {from}: {e}"),
                Err(_) => println!("PANIC seed {seed} from {from}"),
            }
        }
    }
}

/// Three friends on three worlds (Terra, Luna and Mars, whose ground comes in later): the server starts again, and each is back where it stood, alive, with its
/// pack, its chest beside it and what it dropped; and one who comes in sees the same world as they do.
#[test]
fn friends_on_three_worlds_come_back_to_where_they_were() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 32, 3, 0.0, engine::world::GENERATION, rx);
    let mut tx = tx;
    let went = [("ann", "terra"), ("bob", "luna"), ("cy", "mars")];
    let join = |s: &mut Server, tx: &std::sync::mpsc::Sender<Link<ToClient, ToServer>>, name: &str| {
        let l = super::dangers::join(s, tx, name);
        l.send(ToServer::Input(Input::default()));
        l
    };
    let mut l: Vec<L> = went.iter().map(|w| join(&mut s, &tx, w.0)).collect();
    let loaded = |s: &mut Server, l: &[L]| {
        let t = std::time::Instant::now();
        while !(0..3).all(|b| s.world.loaded([0, 1, engine::bodies::find("mars").unwrap()][b])) {
            assert!(t.elapsed().as_secs() < 120, "Mars never came in: {:?}", drain(&l[2]).iter().filter_map(|m| m.told()).collect::<Vec<_>>());
            s.tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        (0..60).for_each(|_| s.tick());
    };
    l[2].send(ToServer::Chat("/goto mars".into()));
    l[1].send(ToServer::Chat("/goto luna".into()));
    loaded(&mut s, &l);
    // (put somewhere, one stays there till its next step)
    l.iter().for_each(|l| l.send(ToServer::Input(Input::default())));
    (0..100).for_each(|_| s.tick());
    assert!(s.clients.iter().all(|c| c.phys.on_ground), "all stand");
    let (iron, flint) = (ITEMS.named("iron ingot").unwrap(), ITEMS.named("flint").unwrap());
    let mut chests = Vec::new();
    for i in 0..3 {
        let c = s.clients.iter().position(|c| c.player.name == went[i].0).unwrap();
        assert_eq!(s.world.near(s.clients[c].phys.pos), engine::bodies::find(went[i].1).unwrap(), "{} is on {}", went[i].0, went[i].1);
        s.clients[c].slots[5] = Some(Stack::new(iron, 11 + i as u16));
        // (Mars and Luna kill who is on them without a suit: not what is asked here)
        s.clients[c].creative = true;
        let p = s.clients[c].phys.pos;
        let b = s.world.block_at(p + phys::up(&s.world, p).any_orthonormal_vector() * 2.5);
        s.world.set_block(b, BLOCKS.id("chest"));
        let mut v = vec![None; items::CHEST_SLOTS];
        v[2] = Some(Stack::new(iron, 21 + i as u16));
        s.chests.insert(key(b), v);
        chests.push(b);
        s.lay(Block { pos: b.pos + glam::IVec3::Z, ..b }, vec![Stack::new(flint, 3 + i as u16)], (0, 0));
    }
    (0..100).for_each(|_| s.tick());
    for round in 0..2 {
        let me = |s: &Server, n: &str| s.clients.iter().find(|c| c.player.name == n).map(|c| (c.phys.pos, c.slots.clone(), c.vitals.dead.clone())).unwrap();
        let was = went.map(|w| me(&s, w.0));
        let held = s.held_now();
        let bytes = s.snapshot().to_bytes();
        let (tx2, rx) = channel();
        (s, tx) = (Server::from_save(crate::save::Save::from_bytes(&bytes).unwrap(), rx), tx2);
        assert_eq!(s.held_now(), held, "round {round}");
        // (the one on Mars first: its ground is not in yet)
        l = [2, 0, 1].map(|i| join(&mut s, &tx, went[i].0)).into();
        l.rotate_left(1);
        loaded(&mut s, &l);
        for (w, was) in went.iter().zip(&was) {
            let now = me(&s, w.0);
            assert!(now.0.distance(was.0) < 1.0, "round {round}: {} on {} stood at {} and is at {}", w.0, w.1, was.0, now.0);
            assert_eq!((&now.1, &now.2), (&was.1, &was.2), "round {round}: {}", w.0);
        }
        for (i, b) in chests.iter().enumerate() {
            assert_eq!(s.chests[&key(*b)][2], Some(Stack::new(iron, 21 + i as u16)), "round {round}: {b:?}");
        }
        assert_eq!(s.held_now(), held, "round {round}: what lay there still does");
        // what they see is what one who comes in sees
        let late = join(&mut s, &tx, "");
        let mut v = View::default();
        v.read(&late);
        for (k, l) in l.iter().enumerate() {
            let mut mine = View::default();
            mine.read(l);
            let off = mine.unlike(&v);
            assert!(off.is_empty(), "round {round}: {} sees otherwise: {:?}", went[k].0, &off[..off.len().min(8)]);
        }
        drop(late);
        s.tick();
    }
}

/// One who stood on Mars is back on the spot after a restart, though Mars's ground comes in later than they do: not set on the rough land that stands in for
/// it, metres over the real one, to fall from there once it is in.
#[test]
fn who_stood_on_a_far_world_is_back_there_before_its_ground_is_in() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 32, 3, 0.0, engine::world::GENERATION, rx);
    let mars = engine::bodies::find("mars").unwrap();
    // (the same world before Mars is in)
    let stub = Server::baked_warp(256, 32, 3, 0.0, engine::world::GENERATION, channel().1);
    s.load_all();
    let _l = super::dangers::join(&mut s, &tx, "cy");
    let feet = (0..900)
        .map(|k| {
            let b = s.world.air_over_ground(mars, s.world.bodies[mars].dir(0, 4.5 + (k % 30) as f64 * 4.0, 4.5 + (k / 30) as f64 * 4.0));
            phys::open_ground(&s.world, s.world.block_centre(b)).unwrap()
        })
        .find(|p| !phys::blocked(&s.world, *p) && phys::blocked(&stub.world, *p) && phys::open_ground(&stub.world, *p).is_some_and(|q| q.distance(*p) > 3.0))
        .expect("the rough land is higher somewhere");
    s.put(0, feet, DVec3::X);
    let bytes = s.snapshot().to_bytes();
    let (tx, rx) = channel();
    let mut s = Server::from_save(crate::save::Save::from_bytes(&bytes).unwrap(), rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("cy".into()));
    assert!(!s.world.loaded(mars), "its ground comes later");
    s.tick();
    let t = std::time::Instant::now();
    while !s.world.loaded(mars) {
        assert!(t.elapsed().as_secs() < 120, "Mars never came in");
        l.send(ToServer::Input(Input::default()));
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let now = s.clients[0].phys.pos;
    assert!(now.distance(feet) < 0.5, "{:.1} m from where it was", now.distance(feet));
}
