use super::*;
use engine::net::local;
use std::sync::mpsc::channel;

mod looks;
mod bad_input;
mod dials;
mod ships;
mod cargo;
mod cabins;
mod sites;
mod airships;
mod launches;
mod liftoff;
mod lineup;
mod spectator;
mod starts;
mod stores;
mod boosts;
mod tally;
mod street;
mod bodies;
mod melts;
mod finds;
mod fire;
mod farm;
mod devtools;
mod factory;
mod alarms;
mod lights;
mod overlay;
mod power;
mod lightning;
mod dangers;
mod rocks;
mod copilot;
mod voyage;
mod radiation;
mod machines;
mod elevator;
mod outposts;
mod yard;
mod instruments;
mod bigpower;
mod diggers;
mod goods;
mod signals;
mod funnels;
mod oil;
mod cooling;
mod luna;
mod mars;
mod jupiter;
mod dives;
mod europa;
mod mercury;
mod geysers;
mod wind;
mod leaves;
mod building;
mod saves;
mod crowd;
mod pipe_liquids;
mod ticks;
mod titan;
mod falling;
mod faults;
mod tide;
mod weight;
mod weather;
mod joining;
mod animals;
mod digging;
mod placing;
mod inventory;
mod fluids;
mod moving;
mod chat;
mod travel;
mod venus;
mod harm;
mod dying;
mod telling;
mod crucible;
mod meteorites;
mod space;
mod avatars;
mod remote;
mod drones;
mod rovers;
mod robots;
mod blueprints;
mod route;
mod swarm;
mod friends;
mod worlds;

fn server_with(n: usize) -> (Server, Vec<Link<ToServer, ToClient>>) {
    server_of(n, engine::world::GENERATION)
}

/// `server_with` on a world of generation `gen`: a test whose numbers were taken from generation 0's sky, air or
/// ground names it (`World::new` makes the newest since 2026-12-05).
fn server_of(n: usize, gen: u8) -> (Server, Vec<Link<ToServer, ToClient>>) {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(256, 32, 1, None, None, 0.0, gen), 1, rx);
    let links = (0..n)
        .map(|_| {
            let (c, sv) = local();
            tx.send(sv).unwrap();
            c
        })
        .collect();
    s.tick();
    (s, links)
}

/// Each item and how many of it the slots hold, by id (an ape's grid cells not counted, as `items::count`).
fn held(slots: &[Slot]) -> Vec<(u16, u32)> {
    let mut ids: Vec<u16> = slots.iter().take(items::APE_SLOTS).flatten().map(|s| s.item).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter().map(|m| (m, items::count(slots, m))).collect()
}

/// What every `Inventory` among `got` held (`held`).
fn invs(got: &[ToClient]) -> Vec<Vec<(u16, u32)>> {
    got.iter().filter_map(|m| if let ToClient::Inventory { slots, .. } = m { Some(held(slots)) } else { None }).collect()
}

/// The lines `s` takes on a card, whose lines have 33 letters and which shows four.
fn card_lines(s: &str) -> usize {
    let mut at = 0;
    1 + s.split(' ').filter(|w| {
        let next = at > 0 && at + 1 + w.len() > 33;
        at = if next || at == 0 { w.len() } else { at + 1 + w.len() };
        next
    }).count()
}

fn drain(l: &Link<ToServer, ToClient>) -> Vec<ToClient> {
    let mut v = Vec::new();
    while let Recv::Msg(m) = l.try_recv() {
        v.push(m);
    }
    v
}

/// The events among `got`, in order (ADR 0149).
fn events(got: &[ToClient]) -> Vec<Event> {
    got.iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().collect()
}

/// Where the bake put the start, its own on a world without a map: the ground the tests that need seasons, or a place with nothing in the way, were
/// written on. A new world's start (`bake::start`) is another.
fn old_start(b: &engine::world::Body) -> DVec3 {
    b.map().map_or(b.spawn, |m| DVec3::from_array(m.spawn))
}

fn on_land(s: &Server) -> (DVec3, Block) {
    let b = &s.world.bodies[0];
    let start = old_start(b);
    let sea = b.layer_r(b.sea.unwrap());
    let d = (10..400).map(|t| (start + DVec3::X * 0.02 * t as f64).normalize()).find(|d| b.height(*d) > sea + 1.0).unwrap();
    let k = s.world.block_at(b.centre + d * b.radius);
    let d = b.dir(k.face as usize, k.pos.x as f64 + 0.5, k.pos.y as f64 + 0.5);
    let h = b.height(d);
    (b.centre + d * (h + 2.0), s.world.block_at(b.centre + d * (h + 0.6)))
}

/// `n` directions spread evenly over the sphere, from its top down.
fn spread(n: usize) -> impl Iterator<Item = DVec3> {
    (0..n).map(move |k| {
        let z = 1.0 - 2.0 * (k as f64 + 0.5) / n as f64;
        let t = k as f64 * 2.4;
        DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
    })
}
/// Every thread of rayon's global pool in a task that waits until the guard is dropped.
fn hold_pool() -> std::sync::RwLockWriteGuard<'static, ()> {
    let gate: &'static std::sync::RwLock<()> = Box::leak(Box::default());
    let held = gate.write().unwrap();
    let threads = rayon::current_num_threads();
    let (started_tx, started) = channel();
    for _ in 0..threads {
        let started_tx = started_tx.clone();
        rayon::spawn(move || {
            started_tx.send(()).unwrap();
            drop(gate.read().unwrap());
        });
    }
    (0..threads).for_each(|_| started.recv().unwrap());
    held
}
/// Ticks for `s` seconds.
fn wait(s: &mut Server, secs: f32) {
    for _ in 0..(secs as f64 * TICK_HZ).round() as u32 {
        s.tick();
    }
}

/// The fuel item burning in the furnace at `at` has a second left, and that second passes: a twig burns six minutes in a
/// campfire and a log eight in a boiler (ADR 0414), which no test waits out.
fn burn_out(s: &mut Server, at: Block) {
    s.furnaces.get_mut(&key(at)).unwrap().burn = 1.0;
    wait(s, 2.0);
}

/// A survival player on dry land over a dirt cell (made dirt), and the cell.
fn over_dirt(s: &mut Server, l: &Link<ToServer, ToClient>) -> Block {
    let (pole, under) = on_land(s);
    let cell = Block { pos: under.pos - glam::IVec3::Z, ..under };
    s.world.set_block(cell, BLOCKS.id("dirt"));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    cell
}

/// The loose stacks `got`'s `Rigid` messages made (ADR 0341), in order.
fn loose_in(got: &[ToClient]) -> Vec<Stack> {
    got.iter().flat_map(|m| if let ToClient::Rigid { loose, .. } = m { loose.iter().map(|(_, l)| l.stack).collect() } else { Vec::new() }).collect()
}

/// Every loose stack lying in `s` (ADR 0341): its body's id, the cell its centre is in, its stack.
fn loose_at(s: &Server) -> Vec<(u32, Block, Stack)> {
    s.world.rigid.list.iter().filter_map(|b| Some((b.id, s.world.block_at(b.pos), b.loose?.stack))).collect()
}

/// Moves `n` from slot `a` to slot `b` of the ape, as the client sends it, and a tick.
fn shift(s: &mut Server, l: &Link<ToServer, ToClient>, a: usize, b: usize, n: u16) {
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, a as u16), to: (Holder::Ape, b as u16), n });
    s.tick();
}

fn under_of(b: Block) -> Block {
    Block { pos: b.pos - glam::IVec3::Z, ..b }
}

/// What clutter a column holds at time 0, for the plant tests (ADR 0147): its air cell over the ground, a
/// pick-up lying there now, whether a pick-up that gives something lies there in any season, and the plant at the most Vegetation. Columns within `r` of the spawn, near first.
struct Col0 {
    at: Block,
    now: Option<engine::clutter::Thing>,
    any: bool,
    plant: Option<engine::clutter::Thing>,
}

fn columns_near_spawn(s: &Server, r: i32) -> Vec<Col0> {
    use engine::clutter::{pick, pickup_at, plant, CLUTTER, VEGETATION, WADE};
    let w = &s.world;
    let b = &w.bodies[0];
    let seed = b.baked_seed().unwrap();
    let (f, si, sj) = b.locate(old_start(b));
    let (f, si, sj) = (f as u8, si as i32, sj as i32);
    let mut cells: Vec<(i32, i32)> = (-r..=r).flat_map(|a| (-r..=r).map(move |c| (si + a, sj + c))).collect();
    cells.sort_by_key(|&(i, j)| (i - si).pow(2) + (j - sj).pow(2));
    cells
        .into_iter()
        .filter_map(|(i, j)| {
            let tile = b.tile(f, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
            let (z, top, biome) = engine::clutter::ground_under(b, &tile, f, i, j, WADE)?;
            let at = Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
            // the first air over the generated ground (not a trunk's cell)
            if w.block(at) != 0 || w.block(Block { pos: at.pos - glam::IVec3::Z, ..at }) != top {
                return None;
            }
            let wet = b.water_at(f, i, j).is_some_and(|w| z as f64 <= w.0);
            let any = !wet && (0..4).any(|k| pick(b, seed, f, i, j, biome, top, k, &tile.trees).is_some_and(|t| CLUTTER[t.row].gives.is_some()));
            let up = b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5);
            let plant = plant(seed, f, i, j, biome, top, engine::clutter::season(up, 0.0, b.year), VEGETATION[2], &tile.trees).filter(|g| !wet || CLUTTER[g.row].wades);
            Some(Col0 { at, now: pickup_at(w, at, 0.0), any, plant })
        })
        .collect()
}

/// A server with one player standing beside air cell `at`, and that player's link.
fn beside(at_of: impl Fn(&Server) -> Block) -> (Server, Link<ToServer, ToClient>, Block) {
    beside_in(7, |s| Some(at_of(s))).unwrap()
}

/// As `beside` on the world of `seed`, None when `at_of` finds nothing there.
fn beside_in(seed: i32, at_of: impl Fn(&Server) -> Option<Block>) -> Option<(Server, Link<ToServer, ToClient>, Block)> {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, seed, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let at = at_of(&s)?;
    let b = &s.world.bodies[0];
    let up = b.dir(at.face as usize, at.pos.x as f64 + 0.5, at.pos.y as f64 + 0.5);
    let pos = b.centre + up * (b.layer_r(at.pos.z as f64) + 0.5) + up.any_orthonormal_vector() * 1.5;
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(&l);
    Some((s, l, at))
}

/// A take, a tick: whether the server took or cut, and whether it sent an edit.
fn take_once(s: &mut Server, l: &Link<ToServer, ToClient>, seq: u32, at: Block) -> (bool, bool) {
    l.send(ToServer::Take { seq, at });
    s.tick();
    let got = drain(l);
    (got.contains(&ToClient::Done { seq, ok: true }), got.iter().any(|m| matches!(m, ToClient::Edits(v) if v.iter().any(|e| e.0 == at))))
}

/// How many of `item` lie on the ground, with none of it in the first player's slots.
fn fallen(s: &Server, item: u16) -> u32 {
    assert_eq!(items::count(&s.clients[0].slots, item), 0, "in the slots at once");
    lying(s).iter().flatten().filter(|st| st.item == item).map(|st| st.n as u32).sum()
}

/// Puts player 0 `metres` over the ground at `on_land`'s spot, walking (an empty input), and ticks until
/// it has stood still on the ground for a second; its health then.
fn drop_from(s: &mut Server, l: &Link<ToServer, ToClient>, metres: f64) -> u8 {
    let (pole, _) = on_land(s);
    let up = phys::up(&s.world, pole);
    l.send(ToServer::Move { pos: (pole + up * (metres - 2.0)).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Input(Input::default()));
    for _ in 0..140 {
        s.tick();
    }
    assert!(s.clients[0].phys.on_ground, "landed");
    s.clients[0].vitals.health
}

/// Drops `n` layers of sand on a survival player standing on the ground (the developer, 2026-11-13: sand
/// buries and hurts, ADR 0079) and waits `secs`; its health then and the sand's cells.
fn bury(n: i32, secs: f64) -> (u8, Option<String>, Vec<u16>) {
    bury_in(BLOCKS.id("sand"), n, secs)
}

/// `bury` with layers of block `sand`.
fn bury_in(sand: u16, n: i32, secs: f64) -> (u8, Option<String>, Vec<u16>) {
    let (mut s, links) = server_with(1);
    drop_from(&mut s, &links[0], 0.0);
    let pos = s.clients[0].phys.pos;
    let up = phys::up(&s.world, pos);
    let feet = s.world.block_at(pos + up * 0.5);
    // a slab 3 x 3 wide (a single column two high would slide off itself, to its angle of rest)
    for k in 0..n {
        for (di, dj) in (-1..=1).flat_map(|i| (-1..=1).map(move |j| (i, j))) {
            let b = Block { pos: feet.pos + glam::IVec3::new(di, dj, 4 + k), ..feet };
            s.world.set_block(b, sand);
            s.falls.poke(b);
        }
    }
    for _ in 0..(secs * 20.0) as usize {
        s.tick();
    }
    let cells = (0..3).map(|k| s.world.block(Block { pos: feet.pos + glam::IVec3::Z * k, ..feet })).collect();
    (s.clients[0].vitals.health, s.clients[0].vitals.dead.clone(), cells)
}

fn vitals_of(got: &[ToClient]) -> Vec<(u8, u8, Option<String>)> {
    got.iter().filter_map(|m| if let ToClient::Vitals { health, hunger, dead, .. } = m { Some((*health, *hunger, dead.clone())) } else { None }).collect()
}

fn chats(got: &[ToClient]) -> Vec<String> {
    got.iter().filter_map(|m| m.told()).collect()
}

/// The crucible's tests (ADR 0141): `n` survival players on land beside a campfire two cells off
/// (within `BENCH_REACH`) with a crucible in it (ADR 0324), and its cell.
fn at_crucible(n: usize) -> (Server, Vec<Link<ToServer, ToClient>>, Block, DVec3) {
    at_crucible_of(n, engine::world::GENERATION)
}

/// `at_crucible` on a world of generation `gen` (`server_of`).
fn at_crucible_of(n: usize, gen: u8) -> (Server, Vec<Link<ToServer, ToClient>>, Block, DVec3) {
    let (mut s, links) = server_of(n, gen);
    let (pole, under) = on_land(&s);
    for l in &links {
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    }
    let at = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    s.world.set_block(at, BLOCKS.id("campfire"));
    let mut f = engine::furnace::Furnace::default();
    f.slots[engine::furnace::CRUCIBLE] = Some(Stack::new(ITEMS.named("crucible").unwrap(), 1));
    s.furnaces.insert(key(at), f);
    *s.item_made.entry(ITEMS.named("crucible").unwrap()).or_default() += 1;
    s.tick();
    (s, links, at, pole)
}

/// Gives player `i` n of `item` (/give) and moves them into slot k of the furnace at `at`.
fn feed(s: &mut Server, l: &Link<ToServer, ToClient>, i: usize, at: Block, item: &str, n: u16, k: u16) {
    let id = ITEMS.named(item).unwrap();
    l.send(ToServer::Chat(format!("/give {} {n}", item.replace(' ', "_"))));
    s.tick();
    let a = (0..items::APE_SLOTS).find(|&a| s.clients[i].slots[a].is_some_and(|t| t.item == id && t.n >= n)).unwrap();
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, a as u16), to: (Holder::Furnace(at), k), n });
    s.tick();
}

fn furnace_of(s: &Server, at: Block) -> engine::furnace::Furnace {
    s.furnaces.get(&key(at)).cloned().unwrap_or_default()
}

/// Player i takes a bow drill in hand (given one, and a tinder when `tinder`) and strikes it on the furnace at `at`
/// (ADR 0283); returns the drill's slot.
fn light(s: &mut Server, l: &Link<ToServer, ToClient>, i: usize, at: Block, tinder: bool) -> usize {
    let drill = ITEMS.named("bow drill").unwrap();
    if !s.clients[i].slots.iter().flatten().any(|t| t.item == drill) {
        l.send(ToServer::Chat("/give bow_drill 1".into()));
    }
    if tinder {
        l.send(ToServer::Chat("/give tinder 1".into()));
    }
    s.tick();
    let k = (0..items::HOTBAR).find(|&k| s.clients[i].slots[k].is_some_and(|t| t.item == drill)).unwrap();
    l.send(ToServer::Hand(k as u8));
    l.send(ToServer::Strike(at));
    s.tick();
    k
}

/// The items as (item, count) over some slots.
/// Every stack lying in the world: in the old piles and loose (ADR 0341).
fn lying(s: &Server) -> Vec<Slot> {
    let loose = s.world.rigid.list.iter().filter_map(|b| b.loose.map(|l| Some(l.stack)));
    s.piles.values().flat_map(|p| p.slots.iter().copied()).filter(|x| x.is_some()).chain(loose).collect()
}

/// The loose stacks' bodies stepped `secs` seconds (only them, not the rest of a tick).
fn settle(s: &mut Server, secs: f64) {
    for _ in 0..(secs * TICK_HZ) as usize {
        let mut r = std::mem::take(&mut s.world.rigid);
        r.tick(&s.world);
        s.world.rigid = r;
    }
}

fn counted<'a>(slots: impl Iterator<Item = &'a Slot>) -> std::collections::BTreeMap<u16, u32> {
    let mut m = std::collections::BTreeMap::new();
    for st in slots.flatten() {
        *m.entry(st.item).or_insert(0) += st.n as u32;
    }
    m
}

/// Client i's slots emptied by the test's own hand, the items' ledger told.
fn empty_hands(s: &mut Server, i: usize) {
    for st in s.clients[i].slots.iter_mut().filter_map(Option::take) {
        *s.item_made.entry(st.item).or_default() -= st.n as i64;
    }
    s.clients[i].inv_dirty = true;
}

/// The last marks a client was told of.
fn marks_of(got: &[ToClient]) -> Option<(Option<Block>, Option<Block>)> {
    got.iter().filter_map(|m| if let ToClient::Marks { death, home } = m { Some((*death, *home)) } else { None }).next_back()
}

/// The journal changes among `got` (ADR 0150), one list a message.
fn journals(got: &[ToClient]) -> Vec<Vec<(String, engine::journal::State)>> {
    got.iter().filter_map(|m| if let ToClient::Journal(v) = m { Some(v.clone()) } else { None }).collect()
}

/// Pours a fresh U into each land column of a square `r` columns round the first land off the spawn.
fn flood(s: &mut Server, r: i32) {
    let (_, k) = on_land(s);
    for (di, dj) in (-r..=r).flat_map(|a| (-r..=r).map(move |c| (a, c))) {
        let b = &s.world.bodies[0];
        let d = b.dir(k.face as usize, (k.pos.x + di) as f64 + 0.5, (k.pos.y + dj) as f64 + 0.5);
        let at = s.world.block_at(b.centre + d * (b.height(d) + 0.6));
        let World { bodies, edits, water, time, .. } = &mut s.world;
        water.pour(&engine::world::Solid::at(bodies, edits, *time), World::col(at), at.pos.z, 4 * engine::liquid::U);
    }
}

/// Lays three eighths on every live column of `s` with a place, taken from its air column's account as a snowfall
/// takes them (the test's stand-in for an hour's heavy snow at a cold place).
fn snow_on(s: &mut Server) -> Vec<Col> {
    let e = 3 * engine::snow::EIGHTH;
    let cols: Vec<Col> = s.world.snow.cols.iter().filter(|(_, l)| l.floor != engine::snow::NOWHERE).map(|(c, _)| *c).collect();
    for &k in &cols {
        let l = s.world.snow.cols.get_mut(&k).unwrap();
        l.units += e;
        let cell = l.cell;
        s.world.snow.lent += e;
        s.world.snow.owed.entry(cell).or_default().0 += e;
    }
    cols
}

/// The 256 planet of seed 5 as the newest generation bakes it (map version 24, its label true: land, rivers and pools
/// today's) but for its year's wind by the bands, as generation 22's was (ADR 0470 dropped that generation): under the
/// forces (ADR 0264) this small air is near calm, so the wind sea's tests stand on this.
fn banded(accept: Receiver<ServerLink>) -> Server {
    use std::sync::{Arc, LazyLock};
    static MAP: LazyLock<Arc<engine::bake::Map>> = LazyLock::new(|| Arc::new(engine::bake::Map::bake_with(5, 256, &engine::bake::land::Params { wind_forces: false, ..Default::default() })));
    let gen = engine::world::GENERATION;
    Server::with_world(World::with_grid_lazy(256, 128, 5, Some(MAP.clone()), Some(engine::bake::luna::get_at(5, 128, gen)), 0.0, gen, true), 5, accept)
}
