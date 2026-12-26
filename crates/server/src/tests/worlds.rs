//! Every other world played (the developer, 2026-12-25: "that each planet is visitable, its doable to set up and gather resources"): on its own
//! made ground a player in the suit its journal page names stays alive by noon and by night, a drill takes its ore, a furnace melts, and the way home is there.
use super::*;
use engine::items::{self, Stack, ITEMS};
use engine::ore::{self, MINERALS};
use engine::vitals;

/// The worlds of a new solar system round a Terra of `n` columns, each made when it is first gone to, and a player in creative.
fn sky(n: i32, seed: i32) -> (Server, Link<ToServer, ToClient>) {
    let (tx, rx) = channel();
    let w = World::baked_lazy(n, engine::bodies::moon_columns(n), seed, 1.0, engine::world::GENERATION, true);
    let mut s = Server::with_world(w, seed, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    c.send(ToServer::Chat("/playmode creative".into()));
    s.tick();
    (s, c)
}

/// Its ground made and in, by the loader a server uses.
fn bring(s: &mut Server, i: usize) {
    if !s.world.loaded(i) {
        let b = s.world.loader(i).unwrap()().unwrap();
        s.world.put(i, b);
    }
}

/// The suit its page in the journal says to bring; a world with no page of its own, a space suit (Amalthea, as near to Jupiter as Io, a belt suit).
pub(super) fn suit_for(world: &str) -> u16 {
    let page = format!("{}-landing", world.to_lowercase());
    let told = engine::journal::JOURNAL.entries.iter().find(|e| e.name == page);
    told.map_or_else(
        || ITEMS.named(if world == "Amalthea" { "belt suit" } else { "space suit" }).unwrap(),
        |e| e.bring.iter().map(|b| b.0).find(|&i| ITEMS.get(i).is_some_and(|d| d.suit.is_some())).unwrap_or_else(|| panic!("{page} lists no suit")),
    )
}

/// The ground's lowest free cell where the sun of body `i` stands highest (`noon`) or lowest, on the levellest of some places round it.
fn place(s: &Server, i: usize, noon: bool) -> Block {
    let (sun, _) = engine::power::sun_at(&s.world, i, s.world.time);
    let up = if noon { sun } else { -sun };
    let mut look = engine::site::Search::new(i, up, 4.0);
    let (d, _) = look.step(&s.world, usize::MAX).unwrap();
    s.world.air_over_ground(i, d)
}

/// The player set down in `b`, well, in `suit`, out of creative; the health it has left after `secs`, and what it died of.
fn stays(s: &mut Server, c: &Link<ToServer, ToClient>, b: Block, suit: u16, secs: usize) -> (f64, Option<String>) {
    s.put(0, s.world.block_centre(b) - phys::up(&s.world, s.world.block_centre(b)) * 0.49, DVec3::X);
    s.clients[0].slots[items::WEAR_AT + 1] = Some(Stack::new(suit, 1));
    // (by a post it put up: what is built keeps the meteorites off, who walks out has `who_walks_out_of_the_rings_lives`)
    s.world.set_block(Block { pos: b.pos + glam::IVec3::new(3, 0, 0), ..b }, BLOCKS.id("steel"));
    s.clients[0].creative = false;
    s.clients[0].vitals = vitals::Vitals::default();
    let mut died = None;
    for _ in 0..secs * TICK_HZ as usize {
        c.send(ToServer::Input(Input::default()));
        s.tick();
        if let Some(d) = &s.clients[0].vitals.dead {
            died = Some(format!("{d:?}"));
            break;
        }
    }
    let left = s.clients[0].vitals.health;
    s.clients[0].vitals = vitals::Vitals::default();
    s.clients[0].creative = true;
    (left as f64, died)
}

/// The blocks of `put` round `at` (cells from it), wired, its flywheels full.
pub(super) fn set_up(s: &mut Server, at: Block, put: &[(i32, i32, i32, &str)]) -> Vec<Block> {
    let edits: Vec<(Block, u16)> = put.iter().map(|&(x, y, z, n)| (Block { pos: at.pos + glam::IVec3::new(x, y, z), ..at }, BLOCKS.id(n))).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    let wheels: Vec<(Block, f64)> = edits.iter().filter(|e| e.1 == BLOCKS.id("electric flywheel")).map(|e| (e.0, 9.0e6)).collect();
    s.restore_charges(&wheels);
    edits.into_iter().map(|e| e.0).collect()
}

fn in_chest(s: &Server, b: Block) -> Vec<(String, u16)> {
    s.chests.get(&key(b)).map_or(Vec::new(), |c| c.iter().flatten().map(|t| (ITEMS.name(t.item).to_string(), t.n)).collect())
}

/// Each world in turn, on a Terra of WORLDS_N columns (1536; 12288 is a new world's) of WORLDS_SEED, those of WORLDS_ONLY alone.
#[test]
fn every_world_can_be_lived_and_worked_on() {
    let ask = |k: &str, or: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let only = std::env::var("WORLDS_ONLY").unwrap_or_default();
    let n = ask("WORLDS_N", 1536);
    let (mut s, c) = sky(n, ask("WORLDS_SEED", 1));
    let mut bad = Vec::new();
    for i in 1..s.world.bodies.len() {
        let name = s.world.bodies[i].name.clone();
        if s.world.rows[i].deep.is_some() || s.world.bodies[i].gas || !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        bring(&mut s, i);
        let mut wrong = |what: String| {
            println!("  !! {name}: {what}");
            bad.push(format!("{name}: {what}"));
        };
        // five minutes in the open by day, and by night
        for noon in [true, false] {
            let at = place(&s, i, noon);
            let (left, died) = stays(&mut s, &c, at, suit_for(&name), 300);
            let when = if noon { "noon" } else { "midnight" };
            println!("{name}, {when}: {left:.0} of {} left {died:?}, {:?} C", vitals::MAX, s.clients[0].felt);
            if left < vitals::MAX as f64 * 0.5 {
                wrong(format!("five minutes at {when} in a {} leave {left:.0} of {}, {died:?}", ITEMS.name(suit_for(&name)), vitals::MAX));
            }
        }
        // (where dust storms blow it works through one, under its roof)
        let storm = engine::duststorm::row(&s.world, i).map(|_| {
            let jams = |t: f64| engine::duststorm::jams(&s.world, i, t);
            (1..).map(|k| s.world.time + k as f64 * 30.0).find(|t| jams(*t) && jams(t + 90.0)).unwrap()
        });
        if let Some(t) = storm {
            s.set_clock(t);
            s.tick();
        }
        // (at noon Luna's and Mercury's heat stops a machine in the open: set up by night)
        let at = place(&s, i, false);
        let up = |b: Block, z: i32| Block { pos: b.pos + glam::IVec3::Z * z, ..b };
        // a furnace and a lamp on a charged flywheel, over the ground, under a roof: Mars's dust storms and Venus's rain stop them without
        let base = up(at, 6);
        s.put(0, s.world.block_centre(up(base, 6)), DVec3::X);
        let on = set_up(&mut s, base, &[(0, 0, 0, "electric flywheel"), (0, 1, 0, "electric furnace"), (0, -1, 0, "electric lamp"), (1, 0, 0, "chest"), (0, 0, 2, "glass"), (0, 1, 2, "glass"), (0, -1, 2, "glass")]);
        let mut f = engine::furnace::Furnace::default();
        f.slots[engine::furnace::IN] = Some(Stack::new(ITEMS.named("hematite rubble").unwrap(), 4));
        s.furnaces.insert(key(on[1]), f);
        wait(&mut s, 60.0);
        if s.world.block(on[2]) != BLOCKS.id("electric lamp lit") {
            wrong("a lamp on a flywheel stays dark".into());
        }
        let hot = s.furnaces.get(&key(on[1])).map_or(0.0, |f| f.heat);
        println!("{name}: furnace {hot:.0} C");
        if hot < 400.0 {
            wrong(format!("an electric furnace gets no hotter than {hot:.0} C"));
        }
        // its ores: the drill set beside the first cell of a body, headed for it
        for (k, kind) in MINERALS.kinds.iter().enumerate().filter(|(_, k)| k.body == i) {
            let b = s.world.bodies[i].clone();
            let of: Vec<usize> = (0..b.ores.len()).filter(|&o| b.ores[o].kind as usize == k).collect();
            let Some((o, cell)) = of.iter().find_map(|&o| {
                let cells = ore::cells(&b, o);
                let mid = cells.get(cells.len() / 2).copied()?;
                // (the drill comes from +i: the last cell of its row that way)
                let edge = cells.iter().filter(|c| (c.y, c.z) == (mid.y, mid.z)).max_by_key(|c| c.x).copied()?;
                (edge.x + 3 < b.n).then_some((o, edge))
            }) else {
                // (a tenth of a world's ground may lack the few places a kind keeps to)
                if n >= 6144 {
                    wrong(format!("no {} anywhere ({} bodies)", kind.name, of.len()));
                }
                continue;
            };
            let ore = Block { body: i as u16, face: b.ores[o].face, pos: cell };
            let found = BLOCKS.get(s.world.block(ore)).map_or("", |d| d.name.as_str());
            if found != BLOCKS.get(kind.block).unwrap().name {
                wrong(format!("{}: its cell holds {found}", kind.name));
            }
            s.put(0, s.world.block_centre(ore), DVec3::X);
            let on = set_up(&mut s, ore, &[(1, 0, 0, "mining drill 2"), (2, 0, 0, "chest"), (1, 1, 0, "electric flywheel")]);
            wait(&mut s, 40.0);
            let got = in_chest(&s, on[1]);
            println!("{name}: {} by a drill in 40 s: {got:?}", kind.name);
            if got.is_empty() {
                wrong(format!("a mining drill takes no {}", kind.name));
            }
        }
        c.send(ToServer::Input(Input::default()));
        drain(&c);
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The first probe on Luna comes down with her ilmenite, her merrillite or her nickel within its look, on ground a base can stand on, on every seed.
#[test]
fn a_probe_lands_where_there_is_something_to_map() {
    for seed in [1, 2, 3] {
        let (mut s, _c) = sky(1536, seed);
        let i = s.world.find("Luna").unwrap();
        bring(&mut s, i);
        let at = s.landing_site(i);
        let b = &s.world.bodies[i];
        let d = (at - b.centre).normalize();
        let near: std::collections::BTreeSet<&str> = b.ores.iter().filter(|o| o.middle(b).normalize().angle_between(d) * b.radius < 800.0).map(|o| MINERALS.kinds[o.kind as usize].name.as_str()).collect();
        let (off, spot) = engine::site::Search::new(i, d, 4.0).step(&s.world, usize::MAX).unwrap();
        println!("seed {seed}: {near:?}, {spot:?} {:.0} m off", off.distance(d) * b.radius);
        assert!(near.len() >= 2 && spot == engine::landing::Spot::Even, "seed {seed}: {near:?} {spot:?}");
    }
}

/// The two ready-made ships, from the ground of a Terra as a new world has it, reach every world between them on their own tanks, and those tanks,
/// filled there from what was brought along, bring them home: there is no world a ship is stranded on.
#[test]
fn every_world_can_be_left_again() {
    let n = engine::bodies::NEW_TERRA;
    let mut reached: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (kind, item) in [("ship", "propellant canister"), ("fusion-ship", "fusion cell")] {
        let (tx, rx) = channel();
        let mut s = Server::with_world(World::with_grid(n, engine::bodies::moon_columns(n), 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
        s.tick();
        s.clients[0].creative = true;
        s.clients[0].phys.pos = s.world.block_centre(s.world.air_over_ground(0, s.world.bodies[0].spawn));
        l.send(ToServer::Chat(format!("/structure {kind}")));
        wait(&mut s, 1.0);
        let helm = s.snapshot().edits.iter().find(|e| engine::ship::is_helm(e.1)).expect("its helm").0;
        let beside = s.world.block_centre(Block { pos: helm.pos - glam::IVec3::X, ..helm });
        s.put(0, beside - phys::up(&s.world, beside) * 0.49, DVec3::X);
        l.send(ToServer::Use(helm));
        s.tick();
        assert_eq!(s.ships.len(), 1, "{:?}", chats(&drain(&l)));
        s.ships[0].flight.fuel = s.ships[0].craft.tank;
        let (ship, body) = (&s.ships[0], s.world.rigid.get(s.ships[0].body).unwrap());
        let c = &ship.craft;
        let kg = engine::ship::SHIPS.fuel.iter().find(|f| f.item == item).unwrap().kg;
        let engines: Vec<u16> = body.cells.iter().copied().filter(|m| engine::ship::SHIPS.of(*m).is_some_and(|p| p.thrust > 0.0)).collect();
        for t in (1..s.world.bodies.len()).filter(|t| crate::ships::crossing(&s.world, &engines, 0, *t, c.orbit).is_some()) {
            if engine::ship::reach(c, c.tank) < s.cost(c, c.dry + c.tank, body.pos, t) {
                continue;
            }
            let (name, home) = (&s.world.rows[t].name, s.way_back(c, 0, t));
            println!("{kind} to {name}: home on {:.0} {item}s, its tanks hold {:.0}", home / kg, c.tank / kg);
            if home <= c.tank {
                reached.entry(name.clone()).or_default().push(kind.into());
            }
        }
    }
    let lost: Vec<&str> = engine::bodies::BODIES.iter().skip(1).filter(|r| r.deep.is_none() && !r.gas() && !reached.contains_key(&r.name)).map(|r| r.name.as_str()).collect();
    assert!(lost.is_empty(), "no way there and home: {lost:?}");
    for near in ["Luna", "Mars", "Mercury"] {
        assert!(reached[near].contains(&"ship".to_string()), "{near} on the first ship: {:?}", reached[near]);
    }
}

/// A ship sent down in the middle of Titan's sea of methane floats on it, as on water: it came to rest on the bed, its crew under the liquid.
#[test]
fn a_ship_floats_on_a_sea_of_methane() {
    let (mut s, c) = sky(1536, 5);
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    let i = s.world.find("Titan").unwrap();
    bring(&mut s, i);
    let b = s.world.bodies[i].clone();
    let deep = |s: &Server, d: DVec3| s.world.fluid_surface(b.centre + d * (b.height(d) + 0.5)).map_or(0.0, |f| f.0 - b.height(d));
    let ways = |k: usize| { let (z, a) = (1.0 - k as f64 / 10_000.0, k as f64 * 2.399_963); DVec3::new((1.0 - z * z).sqrt() * a.cos(), (1.0 - z * z).sqrt() * a.sin(), z).normalize() };
    let sea = (0..20_000).map(ways).max_by(|x, y| deep(&s, *x).total_cmp(&deep(&s, *y))).unwrap();
    assert!(deep(&s, sea) > 6.0, "{:.1} m deep", deep(&s, sea));
    let shore = place(&s, i, true);
    s.put(0, s.world.block_centre(shore), DVec3::X);
    c.send(ToServer::Chat("/structure ship".into()));
    wait(&mut s, 1.0);
    let helm = s.snapshot().edits.iter().rfind(|e| engine::ship::is_helm(e.1)).expect("its helm").0;
    let beside = s.world.block_centre(Block { pos: helm.pos - glam::IVec3::X, ..helm });
    s.put(0, beside - phys::up(&s.world, beside) * 0.49, DVec3::X);
    c.send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chats(&drain(&c)));
    let id = s.ships[0].body;
    let at = b.centre + sea * (b.radius + 150.0);
    let by = at - std::mem::replace(&mut s.world.rigid.get_mut(id).unwrap().pos, at);
    s.clients[0].phys.pos += by;
    (s.ships[0].landing, s.ships[0].flight.v, s.ships[0].launch, s.ships[0].flew) = (true, DVec3::ZERO, Default::default(), true);
    wait(&mut s, 90.0);
    let top = b.height(sea) + deep(&s, sea);
    let keel = s.world.rigid.get(id).map(|r| r.pos.distance(b.centre) - r.dims.z as f64 / 2.0);
    println!("{:.1} m of methane; its keel {:?} m over the surface", deep(&s, sea), keel.map(|k| k - top));
    assert!(keel.is_none_or(|k| k > top - 2.0) && s.clients[0].phys.pos.distance(b.centre) > top, "sunk");
}

/// A small base on each world, left running with a player beside it: nothing of it is broken or gone after BASE_MIN minutes of play, whatever the world
/// does meanwhile. (Slow: run by hand; WORLDS_N, WORLDS_SEED and WORLDS_ONLY as above.)
#[test]
#[ignore]
fn a_base_stands_on_every_world() {
    let ask = |k: &str, or: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let only = std::env::var("WORLDS_ONLY").unwrap_or_default();
    let (mut s, c) = sky(ask("WORLDS_N", 1536), ask("WORLDS_SEED", 1));
    let mut bad = Vec::new();
    for i in 1..s.world.bodies.len() {
        let name = s.world.bodies[i].name.clone();
        if s.world.rows[i].deep.is_some() || s.world.bodies[i].gas || !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        bring(&mut s, i);
        let at = place(&s, i, false);
        s.put(0, s.world.block_centre(at), DVec3::X);
        // (a floor, and on it a chest, a workbench, a flywheel with a lamp and a furnace, and a wall of glass and steel)
        let mut put: Vec<(i32, i32, i32, &str)> = (-3..=3).flat_map(|x| (-3..=3).map(move |y| (x, y, 0, "steel"))).collect();
        put.extend([(2, 0, 1, "chest"), (2, 1, 1, "workbench"), (0, 2, 1, "electric flywheel"), (0, 3, 1, "electric lamp"), (1, 2, 1, "electric furnace")]);
        put.extend((-3..=3).flat_map(|y| (1..4).map(move |z| (-3, y, z, if z == 2 { "glass" } else { "steel" }))));
        let on = set_up(&mut s, at, &put);
        s.put(0, s.world.block_centre(Block { pos: at.pos + glam::IVec3::Z, ..at }), DVec3::X);
        let was: Vec<u16> = on.iter().map(|b| s.world.block(*b)).collect();
        let mut said: BTreeMap<String, u32> = BTreeMap::new();
        for _ in 0..ask("BASE_MIN", 60) {
            wait(&mut s, 60.0);
            // (counted without how far off each is)
            for t in drain(&c).into_iter().filter_map(|m| m.told()) {
                *said.entry(t.split(". ").filter(|p| !p.contains(" m from here")).collect::<Vec<_>>().join(". ")).or_default() += 1;
            }
        }
        // (a lamp goes out as its flywheel runs down)
        let lost: Vec<String> = on.iter().zip(&was).filter(|(b, w)| { let n = s.world.block(**b); n != **w && !BLOCKS.get(**w).unwrap().name.starts_with("electric lamp") }).map(|(b, w)| format!("{} -> {}", BLOCKS.get(*w).unwrap().name, BLOCKS.get(s.world.block(*b)).map_or("air", |d| d.name.as_str()))).collect();
        println!("{name}: {} of {} blocks lost {lost:?}; told {said:?}", lost.len(), on.len());
        if !lost.is_empty() {
            bad.push(name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// A mine left behind on every world at once (an ore, a drill beside it, a chest, a charged flywheel) goes on filling its chest with nobody there, and after a save and a restart
/// with nobody ever there again; nothing of it is lost. WORLDS_N, WORLDS_SEED and WORLDS_ONLY as above.
#[test]
fn a_mine_left_behind_works_on() {
    let ask = |k: &str, or: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let only = std::env::var("WORLDS_ONLY").unwrap_or_default();
    let (mut s, c) = sky(ask("WORLDS_N", 1536), ask("WORLDS_SEED", 1));
    let home = s.clients[0].phys.pos;
    let mut mines: Vec<(String, Vec<Block>)> = Vec::new();
    for i in 1..s.world.bodies.len() {
        let name = s.world.bodies[i].name.clone();
        if s.world.rows[i].deep.is_some() || s.world.bodies[i].gas || !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        bring(&mut s, i);
        // (the ground's own rock where a world has no ore: a drill takes that too)
        let b = s.world.bodies[i].clone();
        let ore = (0..b.ores.len()).find_map(|o| {
            let cells = ore::cells(&b, o);
            let mid = cells.get(cells.len() / 2).copied()?;
            let edge = cells.iter().filter(|c| (c.y, c.z) == (mid.y, mid.z)).max_by_key(|c| c.x).copied()?;
            (edge.x + 3 < b.n).then_some(Block { body: i as u16, face: b.ores[o].face, pos: edge })
        });
        let at = ore.unwrap_or_else(|| {
            let g = place(&s, i, false);
            Block { pos: g.pos - glam::IVec3::Z * 6, ..g }
        });
        s.put(0, s.world.block_centre(at), DVec3::X);
        let on = set_up(&mut s, at, &[(1, 0, 0, "mining drill 2"), (2, 0, 0, "chest"), (1, 1, 0, "electric flywheel")]);
        mines.push((name, on));
    }
    c.send(ToServer::Input(Input::default()));
    s.put(0, home, DVec3::X);
    wait(&mut s, 5.0);
    let count = |s: &Server| -> Vec<u32> { mines.iter().map(|m| in_chest(s, m.1[1]).iter().map(|t| t.1 as u32).sum()).collect() };
    // (short waits: a drill is done with its tunnel in a minute and a half)
    let left = count(&s);
    wait(&mut s, 15.0);
    let away = count(&s);
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    drop(s);
    let mut s = Server::from_save(save, channel().1);
    let again = count(&s);
    let t0 = std::time::Instant::now();
    while !mines.iter().all(|m| s.world.loaded(m.1[0].body as usize)) && t0.elapsed().as_secs() < 100 {
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    wait(&mut s, 15.0);
    let end = count(&s);
    let mut bad = Vec::new();
    for (k, (name, on)) in mines.iter().enumerate() {
        let whole = [("mining drill 2", 0), ("chest", 1), ("electric flywheel", 2)].iter().all(|(n, j)| BLOCKS.get(s.world.block(on[*j])).is_some_and(|d| d.name.starts_with(n)));
        println!("{name}: {} left behind, {} a while later, {} in the save, {} a while after the restart; whole {whole}, loaded {}", left[k], away[k], again[k], end[k], s.world.loaded(on[0].body as usize));
        if away[k] <= left[k] || again[k] != away[k] || end[k] <= again[k] || !whole {
            bad.push(name.clone());
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Robots at work on every world at once with nobody there (a charged station, chests, a glass wall laid out): they build the wall and bring what a request chest asks for, a save and a
/// restart halfway lose nothing, a block of the wall lost to nobody's hand is built again, and all of them lie in their station at the end. WORLDS_N, WORLDS_SEED and WORLDS_ONLY as above.
#[test]
fn robots_work_on_every_world_with_nobody_there() {
    use super::robots::put;
    use crate::robots::{Plan, Want};
    let ask = |k: &str, or: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let only = std::env::var("WORLDS_ONLY").unwrap_or_default();
    let (mut s, _c) = sky(ask("WORLDS_N", 1536), ask("WORLDS_SEED", 1));
    let glass = BLOCKS.id("glass");
    let home = s.clients[0].phys.pos;
    let mut yards: Vec<(String, Vec<Block>)> = Vec::new();
    for i in 1..s.world.bodies.len() {
        let name = s.world.bodies[i].name.clone();
        if s.world.bodies[i].gas || !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        bring(&mut s, i);
        let g = place(&s, i, false);
        // (all of it on one side of the grid: the smallest moons are a few dozen blocks wide)
        let last = s.world.bodies[i].n - 11;
        let at = Block { pos: glam::IVec3::new(g.pos.x.min(last), g.pos.y.min(last), g.pos.z + 6), ..g };
        s.put(0, s.world.block_centre(at), DVec3::X);
        // (where the ground rises into it)
        (0..10 * 10 * 4).for_each(|k| s.world.set_block(Block { pos: at.pos + glam::IVec3::new(k % 10, k / 10 % 10, k / 100), ..at }, AIR));
        let on = set_up(&mut s, at, &[(0, 0, 0, "robot station"), (1, 0, 0, "electric flywheel"), (6, 0, 0, "supply chest"), (6, 4, 0, "storage chest"), (2, 9, 0, "request chest")]);
        let edits: Vec<(Block, u16)> = on.iter().map(|b| (*b, s.world.block(*b))).collect();
        s.note_robots(&edits);
        put(&mut s, on[0], 0, "cargo robot", 2);
        put(&mut s, on[0], 1, "builder robot", 2);
        put(&mut s, on[2], 0, "iron ingot", 64);
        put(&mut s, on[2], 1, "glass", 20);
        put(&mut s, on[4], 0, "iron ingot", 1);
        let cells: Vec<_> = (0..12).map(|k| ([0, k % 4, k / 4], Want { block: glass, choice: None })).collect();
        s.bots.drawn_as(i as u64, Plan { cells, look: 0 });
        let said = s.lay_out(Block { pos: at.pos + glam::IVec3::new(9, 0, -1), ..at }, i as u64, 0);
        assert!(said.starts_with("Laid out: 12"), "{name}: {said}");
        assert!(on.iter().all(|b| s.world.block(*b) != AIR), "{name}: {} blocks wide", s.world.bodies[i].n);
        yards.push((name, on));
    }
    s.put(0, home, DVec3::X);
    // (on the first robots' way)
    wait(&mut s, 4.0);
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    let flying = s.robots_line("");
    drop(s);
    let mut s = Server::from_save(save, channel().1);
    let t0 = std::time::Instant::now();
    while !yards.iter().all(|m| s.world.loaded(m.1[0].body as usize)) && t0.elapsed().as_secs() < 100 {
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    println!("saved with {flying}; after it {}", s.robots_line(""));
    let wall = |on: &[Block], k: i32| Block { pos: on[0].pos + glam::IVec3::new(9, k % 4, k / 4), ..on[0] };
    let n = |s: &Server, b: Block, item: &str| in_chest(s, b).iter().filter(|t| t.0 == item).map(|t| t.1 as u32).sum::<u32>();
    let state = |s: &Server| -> Vec<[u32; 6]> {
        yards.iter().map(|(_, on)| [(0..12).filter(|k| s.world.block(wall(on, *k)) == glass).count() as u32, n(s, on[4], "iron ingot"), n(s, on[2], "iron ingot") + n(s, on[3], "iron ingot"), n(s, on[2], "glass") + n(s, on[3], "glass"), n(s, on[0], "cargo robot"), n(s, on[0], "builder robot")]).collect()
    };
    let mut bad = Vec::new();
    for (round, panes) in [("built", 8), ("mended", 7)] {
        let want = [12, 65, 0, panes, 2, 2];
        s.restore_charges(&yards.iter().map(|y| (y.1[1], 9.0e6)).collect::<Vec<_>>());
        let mut t = 0;
        while state(&s).iter().any(|x| *x != want) && t < 120 {
            wait(&mut s, 1.0);
            t += 1;
        }
        println!("{round} after {t} s");
        for ((name, on), x) in yards.iter().zip(state(&s)) {
            if x != want {
                println!("  !! {name}, {round}: {x:?}, not {want:?}; loaded {}, power {}", s.world.loaded(on[0].body as usize), s.elec.share(key(on[0])));
                bad.push(format!("{name} {round}"));
            }
            s.world.set_block(wall(on, 5), AIR);
            s.events.push(Event::Edit { at: wall(on, 5), was: glass, now: AIR, by: None });
        }
        s.tick();
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// At Mercury's noon a furnace in the open is too hot to work, and stays stopped: it does not start again for every other second. Under a roof it works.
#[test]
fn a_machine_in_the_open_at_mercurys_noon_stays_stopped() {
    let (mut s, _c) = sky(1536, 1);
    let i = engine::bodies::find("mercury").unwrap();
    bring(&mut s, i);
    for (roof, works) in [("electric lamp", false), ("glass", true)] {
        let g = place(&s, i, true);
        let at = Block { pos: g.pos + glam::IVec3::Z * 6, ..g };
        s.put(0, s.world.block_centre(at), DVec3::X);
        let on = set_up(&mut s, at, &[(0, 0, 0, "electric flywheel"), (0, 1, 0, "electric furnace"), (0, 1, 3, roof)]);
        let mut f = engine::furnace::Furnace::default();
        f.slots[engine::furnace::IN] = Some(Stack::new(ITEMS.named("hematite rubble").unwrap(), 64));
        s.furnaces.insert(key(on[1]), f);
        wait(&mut s, 120.0);
        let m = s.world.block(on[1]);
        let on_s = (0..60).filter(|_| { wait(&mut s, 1.0); s.drawn_share(on[1], m) > 0.0 }).count();
        assert_eq!(on_s, if works { 60 } else { 0 }, "{on_s} of 60 s at work, {roof} over it, {:?} C", s.cool.heat.get(&key(on[1])));
    }
}

/// Three small bases left alone on every world for HOURS (2) hours: 20 kW of heaters on a thorium reactor with 8 rods and no water, a lamp on a radioisotope generator, and a lamp on
/// four solar panels and a battery. The reactor and the generator keep theirs going all the time; what the sun gives is told. By hand: some minutes.
#[test]
#[ignore]
fn the_power_lasts_for_hours_on_every_world() {
    let ask = |k: &str, or: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let only = std::env::var("WORLDS_ONLY").unwrap_or_default();
    let (mut s, c) = sky(ask("WORLDS_N", 1536), ask("WORLDS_SEED", 1));
    let home = s.clients[0].phys.pos;
    let p = engine::multiblocks::MULTIBLOCKS.named("thorium reactor").unwrap();
    // (the world, the reactor's heart, the three lamps)
    let mut bases: Vec<(String, Block, [Block; 3], [u32; 3], f64)> = Vec::new();
    for i in 1..s.world.bodies.len() {
        let name = s.world.bodies[i].name.clone();
        if s.world.rows[i].deep.is_some() || s.world.bodies[i].gas || !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        bring(&mut s, i);
        // (by day, the hardest on what gets hot; the night comes as it does)
        let g = place(&s, i, true);
        let at = Block { pos: g.pos + glam::IVec3::Z * 6, ..g };
        s.put(0, s.world.block_centre(at), DVec3::X);
        let mut put: Vec<(i32, i32, i32, &str)> = p.cells(0).map(|(d, _)| (d.x, d.y + 2, d.z, if d == glam::IVec3::ZERO { "thorium reactor" } else { "shielded wall" })).collect();
        let heart = put.iter().position(|q| q.3 == "thorium reactor").unwrap();
        // (against its front wall)
        put.extend((-1..=1).flat_map(|x| (0..3).map(move |z| (x, 0, z, if (x, z) == (0, 0) { "electric lamp" } else { "electric heater" }))));
        let lamp = put.iter().position(|q| q.3 == "electric lamp").unwrap();
        let n = put.len();
        put.extend([(12, 0, 0, "electric lamp"), (12, 1, 0, "radioisotope generator"), (18, 0, 0, "electric lamp"), (18, 1, 0, "lead-acid battery")]);
        put.extend((2..6).map(|y| (18, y, 0, "solar panel")));
        // (a roof over the reactor: Luna's and Mercury's noon stops what has none)
        put.extend((-3..=3).flat_map(|x| (-1..=7).map(move |y| (x, y, 6, "steel"))));
        let on = set_up(&mut s, at, &put);
        let mut f = engine::furnace::Furnace::default();
        f.slots[engine::furnace::IN] = Some(Stack::new(ITEMS.named("thorium fuel rod").unwrap(), 8));
        s.furnaces.insert(key(on[heart]), f);
        bases.push((name, on[heart], [on[lamp], on[n], on[n + 2]], [0; 3], f64::MIN));
    }
    c.send(ToServer::Input(Input::default()));
    s.put(0, home, DVec3::X);
    wait(&mut s, 10.0);
    drain(&c);
    let looks = ask("HOURS", 2) as u32 * 360;
    for _ in 0..looks {
        wait(&mut s, 10.0);
        for (_, heart, lamps, lit, hot) in &mut bases {
            (0..3).for_each(|k| lit[k] += (s.world.block(lamps[k]) == BLOCKS.id("electric lamp lit")) as u32);
            *hot = hot.max(s.cool.heat.get(&key(*heart)).map_or(f64::MIN, |h| *h as f64));
        }
    }
    let told: Vec<String> = drain(&c).into_iter().filter_map(|m| m.told()).collect();
    let mut bad = Vec::new();
    for (name, heart, _, lit, hot) in &bases {
        let share = lit.map(|n| n * 100 / looks);
        let rods = s.furnaces.get(&key(*heart)).and_then(|f| f.slots[engine::furnace::IN]).map_or(0, |t| t.n);
        println!("{name}: reactor {} % of the time, {hot:.0} C at most, {rods} rods left; generator {} %; sun {} %", share[0], share[1], share[2]);
        if share[0] < 100 || share[1] < 100 {
            bad.push(name.clone());
        }
    }
    println!("told {told:?}");
    assert!(bad.is_empty(), "{bad:?}");
}

/// What is mined on each world gets home whole: by a supply pod with its rocket from a gantry there to a landing pad on Terra where a rocket reaches, over a save and restart on the way; else by
/// a mass driver to a cargo catcher where there is no air. (From Titan, Triton and Pluto only a ship brings it: `a_ship_tours_the_worlds`.) A gantry nobody set names a world a rocket can land on, or says that there is none.
#[test]
fn what_is_mined_gets_home_from_every_world() {
    use super::space::{fill, put, secs};
    let only = std::env::var("WORLDS_ONLY").unwrap_or_default();
    let (mut s, _c) = sky(1536, 1);
    let g = place(&s, 0, false);
    let base = Block { pos: g.pos + glam::IVec3::Z * 6, ..g };
    let pad = base;
    let catcher = Block { pos: base.pos + glam::IVec3::X * 4, ..base };
    let wheel = set_up(&mut s, catcher, &[(0, 0, 0, "cargo catcher"), (1, 0, 0, "electric flywheel")])[1];
    let pod = engine::orbit::payload(ITEMS.named("supply pod").unwrap()).unwrap();
    let holds = |s: &Server, b: Block, n: &str| s.chests.get(&key(b)).map_or(0, |v| v.iter().flatten().filter(|t| t.item == ITEMS.named(n).unwrap()).map(|t| t.n as u32).sum::<u32>());
    let mut bad = Vec::new();
    for i in 1..s.world.bodies.len() {
        let name = s.world.bodies[i].name.clone();
        if s.world.rows[i].deep.is_some() || s.world.bodies[i].gas || !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        bring(&mut s, i);
        let g = place(&s, i, false);
        let at = Block { pos: g.pos + glam::IVec3::Z * 6, ..g };
        put(&mut s, at, "launch gantry");
        let to = s.bound_for(at) as usize;
        let first = s.world.bodies[to].name.clone();
        fill(&mut s, at, &[("luna probe", 1)]);
        let crate::space::Ready::Lacks(_, lacks) = s.ready(at) else { panic!("{name}: ready without a rocket") };
        // (from Ceres no rocket reaches any world, and its gantry says so)
        let sense = s.leg(pod, i as u16, to as u16).is_some() != (name == "Ceres" && lacks[0] == "A world in a rocket's reach");
        put(&mut s, pad, "landing pad");
        s.chests.remove(&key(pad));
        s.aim_gantry(at, 0);
        let leg = s.leg(pod, i as u16, 0);
        let mut by = "ship alone".to_string();
        let mut ok = ["Titan", "Triton", "Pluto"].contains(&name.as_str());
        if let Some((trip, fuel)) = leg {
            let mut load = vec![("supply pod", 1), ("carrier rocket", 1), ("titanium ingot", 30)];
            load.extend([("propellant canister", fuel.div_ceil(4)); 4]);
            fill(&mut s, at, &load);
            s.space.hand.insert(key(at));
            secs(&mut s, 13);
            let n = s.space.kept.flights.len();
            s.space.kept = crate::space::Kept::from_bytes(&s.space.kept.to_bytes()).unwrap();
            let t = s.world.time;
            s.space.kept.flights.iter_mut().for_each(|f| f.lands = t);
            secs(&mut s, 2);
            let got = (holds(&s, pad, "titanium ingot"), holds(&s, pad, "supply pod"), holds(&s, pad, "carrier rocket"));
            ok = n == 1 && got == (30, 1, 1);
            by = format!("rocket, {:.0} min, {fuel} canisters: {n} flight, {got:?} home", trip / 60.0);
        }
        s.world.set_block(at, AIR);
        s.space.gantries.remove(&key(at));
        s.chests.remove(&key(at));
        if leg.is_none() && s.air_pa(at) < engine::cooling::FAB_PA {
            let mut line: Vec<(i32, i32, i32, &str)> = vec![(0, 0, 4, "mass driver")];
            line.extend((1..=8).flat_map(|x| [(x, 0, 4, "driver rail"), (x, 1, 4, "electric flywheel"), (x, -1, 4, "electric flywheel")]));
            let on = set_up(&mut s, at, &line);
            let wheels: Vec<(Block, f64)> = on.iter().filter(|b| s.world.block(**b) == BLOCKS.id("electric flywheel")).chain([&wheel]).map(|b| (*b, 9.0e6)).collect();
            fill(&mut s, on[0], &[("titanium ingot", 30)]);
            fill(&mut s, catcher, &[]);
            let mut took = 0;
            while took < 60 && holds(&s, catcher, "titanium ingot") == 0 {
                s.restore_charges(&wheels);
                wait(&mut s, 1.0);
                took += 1;
            }
            let got = holds(&s, catcher, "titanium ingot");
            ok = got == 30;
            by = format!("mass driver, {took} s: {got} home, says {:?}", s.doing(on[0]));
            on.iter().for_each(|b| s.world.set_block(*b, AIR));
            s.chests.remove(&key(on[0]));
        }
        println!("{name}: {by}; an unset gantry is for {first}");
        if !ok || !sense {
            bad.push(name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Air to breathe from each world's own ground or air: every one has a way to an oxygen tank, of what its top 24 layers and ores give to a pick, and of its air.
#[test]
fn every_world_gives_oxygen() {
    let (mut s, _c) = sky(1536, 1);
    let tank = ITEMS.named("oxygen tank").unwrap();
    let mut bad = Vec::new();
    for i in 1..s.world.bodies.len() {
        if s.world.bodies[i].gas {
            continue;
        }
        bring(&mut s, i);
        let name = s.world.bodies[i].name.clone();
        let mut found: std::collections::BTreeMap<u16, u32> = Default::default();
        let mut places: std::collections::BTreeMap<u16, std::collections::BTreeSet<i32>> = Default::default();
        for k in 0..400 {
            let z = 1.0 - (2.0 * k as f64 + 1.0) / 400.0;
            let (r, a) = ((1.0 - z * z).sqrt(), 2.399963 * k as f64);
            let top = s.world.air_over_ground(i, DVec3::new(r * a.cos(), r * a.sin(), z));
            for d in 1..=24 {
                let m = s.world.block(Block { pos: top.pos - glam::IVec3::Z * d, ..top });
                *found.entry(crate::drills::mined(m).0).or_default() += 1;
                places.entry(crate::drills::mined(m).0).or_default().insert(k);
            }
        }
        // (in one place of a hundred, or more)
        let mut has: std::collections::BTreeSet<u16> = places.iter().filter(|f| f.1.len() >= 4).map(|f| *f.0).collect();
        for o in &s.world.bodies[i].ores {
            has.insert(crate::drills::mined(MINERALS.kinds[o.kind as usize].block).0);
        }
        let tanks = ["empty tank"].map(|n| ITEMS.named(n).unwrap());
        has.extend(tanks);
        let gases = s.world.rows[i].gases;
        // (what each work makes of what is there, until nothing new comes)
        let mut by: Vec<String> = Vec::new();
        loop {
            let n = has.len();
            for w in &engine::recipes::RECIPES.works {
                let air = w.air.iter().all(|a| a.1 < 0.0 || a.0 == "CO2" && gases.is_some_and(|g| g.mix[3] > 0.5));
                let ins = std::iter::once(w.input).chain(w.with).chain(w.more.iter().copied());
                if air && ins.into_iter().all(|x| has.contains(&x.0)) {
                    if [Some(w.out.0), w.leaves].contains(&Some(tank)) && !by.contains(&w.name) {
                        by.push(w.name.clone());
                    }
                    has.extend(w.also.iter().map(|a| a.0).chain([w.out.0]).chain(w.leaves));
                }
            }
            if has.len() == n {
                break;
            }
        }
        let mut top: Vec<(u32, &str)> = found.iter().map(|f| (*f.1 / 96, ITEMS.name(*f.0))).collect();
        top.sort_by(|a, b| b.cmp(a));
        println!("{name}: {by:?}; ground, in 100: {:?}", &top[..top.len().min(6)]);
        if by.is_empty() {
            bad.push(name);
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// A home on each world, by its noon and by its midnight: in a closed room of steel with a habitat air unit an ape with no suit stays whole for 40 s and feels no worse than
/// at home, and there it is fit for wheat, on farmland and on a garden bed.
#[test]
fn a_closed_room_is_a_home_on_every_world() {
    let only = std::env::var("WORLDS_ONLY").unwrap_or_default();
    let (mut s, c) = sky(1536, 1);
    let wheat = ITEMS.get(ITEMS.named("wheat grain").unwrap()).unwrap().crop.as_ref().unwrap().stages[0];
    let mut bad = Vec::new();
    for i in 1..s.world.bodies.len() {
        let name = s.world.bodies[i].name.clone();
        if s.world.bodies[i].gas || !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        bring(&mut s, i);
        for noon in [true, false] {
            let g = place(&s, i, noon);
            // (all of it on one side of the grid: where it folds no room seals)
            let last = s.world.bodies[i].n - 5;
            let feet = Block { pos: glam::IVec3::new(g.pos.x.clamp(4, last), g.pos.y.clamp(4, last), g.pos.z + 4), ..g };
            let mut put: Vec<(i32, i32, i32, &str)> = Vec::new();
            for k in 0..125 {
                let (x, y, z) = (k % 5 - 2, k / 5 % 5 - 2, k / 25 - 1);
                put.push((x, y, z, if x.abs() == 2 || y.abs() == 2 || z == -1 || z == 3 { "steel" } else { "air" }));
            }
            put.extend([(2, 0, 1, "habitat air unit"), (3, 0, 1, "electric flywheel"), (1, 1, -1, "farmland"), (1, -1, -1, "garden bed")]);
            let on = set_up(&mut s, feet, &put);
            let unit = on[125];
            s.chests.insert(key(unit), vec![Some(Stack::new(ITEMS.named("oxygen tank").unwrap(), 1)); items::CHEST_SLOTS]);
            let crops = [(1, 1), (1, -1)].map(|(x, y)| Block { pos: feet.pos + glam::IVec3::new(x, y, 0), ..feet });
            crops.iter().for_each(|b| s.world.set_block(*b, wheat));
            // (in creative until the room is full)
            s.put(0, s.world.block_centre(feet) - phys::up(&s.world, s.world.block_centre(feet)) * 0.49, DVec3::X);
            wait(&mut s, 3.0);
            s.clients[0].slots[items::WEAR_AT + 1] = None;
            s.clients[0].creative = false;
            s.clients[0].vitals = vitals::Vitals::default();
            let full = s.clients[0].vitals.health;
            for _ in 0..40 * TICK_HZ as usize {
                c.send(ToServer::Input(Input::default()));
                s.tick();
            }
            let v = &s.clients[0].vitals;
            let (health, dead, felt) = (v.health, v.dead.as_ref().map(|d| format!("{d:?}")), s.clients[0].felt);
            let warm = s.world.block_temp(crops[0], None);
            let grows = [engine::farm::grow(wheat, None, warm, 0.0, 1e6).is_some(), !s.world.flame_out(crops[1])];
            println!("{name}, noon {noon}: {health} of {full}, feels {felt:?}, crops at {warm:.0} C grow {grows:?}, {:?}, {dead:?}", s.doing(unit));
            if dead.is_some() || health < full || grows != [true; 2] {
                bad.push(format!("{name} noon {noon}"));
            }
            s.clients[0].creative = true;
            s.clients[0].vitals = vitals::Vitals::default();
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Dying far from home, on every world with ground: what was carried lies where it fell ten minutes on, still marked, and one wakes on one's bed there and lives
/// while its room holds air. The room holed, the bed would only kill again and again: one wakes at the start, told so, and the bed stays home until it is mended.
#[test]
fn who_dies_on_any_world_wakes_where_there_is_air_and_finds_its_things() {
    let only = std::env::var("WORLDS_ONLY").unwrap_or_default();
    let (mut s, c) = sky(1536, 1);
    let iron = ITEMS.named("iron ingot").unwrap();
    let mut bad = Vec::new();
    for i in 1..s.world.bodies.len() {
        let name = s.world.bodies[i].name.clone();
        if s.world.bodies[i].gas || !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        bring(&mut s, i);
        let g = place(&s, i, true);
        let last = s.world.bodies[i].n - 5;
        let feet = Block { pos: glam::IVec3::new(g.pos.x.clamp(4, last - 14), g.pos.y.clamp(4, last), g.pos.z + 4), ..g };
        let mut put: Vec<(i32, i32, i32, &str)> = Vec::new();
        for k in 0..125 {
            let (x, y, z) = (k % 5 - 2, k / 5 % 5 - 2, k / 25 - 1);
            put.push((x, y, z, if x.abs() == 2 || y.abs() == 2 || z == -1 || z == 3 { "steel" } else { "air" }));
        }
        put.extend([(2, 0, 1, "habitat air unit"), (3, 0, 1, "electric flywheel"), (1, 1, 0, "bed")]);
        let on = set_up(&mut s, feet, &put);
        let (unit, bed) = (on[125], on[127]);
        s.chests.insert(key(unit), vec![Some(Stack::new(ITEMS.named("oxygen tank").unwrap(), 1)); items::CHEST_SLOTS]);
        s.put(0, s.world.block_centre(feet) - phys::up(&s.world, s.world.block_centre(feet)) * 0.49, DVec3::X);
        wait(&mut s, 3.0);
        c.send(ToServer::Use(bed));
        wait(&mut s, 0.2);
        s.clients[0].seat = None;
        if s.clients[0].marks.home != Some(bed) {
            bad.push(format!("{name}: the bed is no home"));
        }
        // out in the open, 12 blocks off, in its suit, ore in its pack
        let out = s.world.air_over_ground(i, (s.world.block_centre(Block { pos: feet.pos + glam::IVec3::new(12, 0, 0), ..feet }) - s.world.bodies[i].centre).normalize());
        let die = |s: &mut Server, at: Block| {
            s.clients[0].creative = false;
            s.put(0, s.world.block_centre(at) - phys::up(&s.world, s.world.block_centre(at)) * 0.49, DVec3::X);
            c.send(ToServer::Chat("/hurt 40".into()));
            s.tick();
            assert!(s.clients[0].vitals.dead.is_some(), "dead");
            drain(&c);
            c.send(ToServer::Respawn);
            s.tick();
            drain(&c).iter().filter_map(|m| m.told()).collect::<Vec<_>>()
        };
        let mend = |s: &mut Server, m: u16| {
            s.world.set_block(Block { pos: feet.pos + glam::IVec3::new(0, 0, 3), ..feet }, m);
            wait(s, 1.5);
        };
        s.clients[0].slots.fill(None);
        s.clients[0].slots[items::WEAR_AT + 1] = Some(Stack::new(suit_for(&name), 1));
        s.clients[0].slots[0] = Some(Stack::new(iron, 9));
        if !die(&mut s, out).iter().any(|t| t.contains("You have no suit on")) {
            bad.push(format!("{name}: not told to put a suit on"));
        }
        let woke = s.clients[0].phys.pos.distance(vitals::wake_at(&s.world, bed));
        let mut ids: Vec<u32> = s.world.rigid.list.iter().filter(|b| b.loose.is_some()).map(|b| b.id).collect();
        ids.sort_unstable();
        let mut died = None;
        for t in 0..600 * TICK_HZ as usize {
            s.tick();
            if s.clients[0].vitals.dead.is_some() {
                died = Some(format!("after {} s: {:?}", t / TICK_HZ as usize, s.clients[0].vitals.dead));
                break;
            }
        }
        let far = ids.iter().filter_map(|id| s.world.rigid.get(*id)).map(|b| b.pos.distance(s.world.block_centre(out))).fold(0.0, f64::max);
        let left = ids.iter().filter(|id| s.world.rigid.get(**id).is_some()).count();
        let marked = !s.clients[0].marks.death.is_empty();
        println!("{name}: woke {woke:.1} m from the bed, died there {died:?}; {left} of {} stacks, at most {far:.1} m off, marked {marked}", ids.len());
        if woke > 0.1 || died.is_some() || left != 2 || ids.len() != 2 || far > 8.0 || !marked {
            bad.push(format!("{name}: wakes {woke:.1} m off, {died:?}, {left} stacks, {far:.1} m, {marked}"));
        }
        // a hole in the roof
        mend(&mut s, AIR);
        s.clients[0].vitals = vitals::Vitals::default();
        let told = die(&mut s, out);
        let start = s.clients[0].phys.pos.distance(s.spawn());
        if start > 0.1 || s.clients[0].marks.home != Some(bed) || !told.iter().any(|t| t.contains("no air to breathe at your bed")) {
            bad.push(format!("{name}, holed: {start:.1} m from the start, {told:?}"));
        }
        if !s.home_line(bed).contains("there is no air") {
            bad.push(format!("{name}, holed: a home like any"));
        }
        // and mended
        mend(&mut s, BLOCKS.id("steel"));
        die(&mut s, out);
        let woke = s.clients[0].phys.pos.distance(vitals::wake_at(&s.world, bed));
        if woke > 0.1 {
            bad.push(format!("{name}, mended: wakes {woke:.1} m off"));
        }
        s.clients[0].creative = true;
        s.clients[0].vitals = vitals::Vitals::default();
        s.world.rigid.list.retain(|b| b.loose.is_none());
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A server that starts again with somebody dead far from home: they wake in their room there though it was not looked at yet, and not where it has no oxygen.
#[test]
fn a_restart_while_dead_takes_no_room_away() {
    for tanks in [1, 0] {
        let (mut s, c) = sky(1536, 1);
        c.send(ToServer::hello("ape".into()));
        s.tick();
        bring(&mut s, 1);
        let g = place(&s, 1, true);
        let feet = Block { pos: g.pos + glam::IVec3::Z * 4, ..g };
        let mut put: Vec<(i32, i32, i32, &str)> = Vec::new();
        for k in 0..125 {
            let (x, y, z) = (k % 5 - 2, k / 5 % 5 - 2, k / 25 - 1);
            put.push((x, y, z, if x.abs() == 2 || y.abs() == 2 || z == -1 || z == 3 { "steel" } else { "air" }));
        }
        put.extend([(2, 0, 1, "habitat air unit"), (3, 0, 1, "electric flywheel"), (1, 1, 0, "bed")]);
        let on = set_up(&mut s, feet, &put);
        let (unit, bed) = (on[125], on[127]);
        s.chests.insert(key(unit), vec![Some(Stack::new(ITEMS.named("oxygen tank").unwrap(), 1)); items::CHEST_SLOTS]);
        wait(&mut s, 2.0);
        s.clients[0].creative = false;
        s.clients[0].marks.home = Some(bed);
        s.clients[0].vitals.dead = Some("a test".into());
        if tanks == 0 {
            s.chests.insert(key(unit), vec![None; items::CHEST_SLOTS]);
        }
        let (tx, rx) = channel();
        let mut s = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), rx);
        bring(&mut s, 1);
        let (c, sv) = local();
        tx.send(sv).unwrap();
        c.send(ToServer::hello("ape".into()));
        s.tick();
        assert!(s.clients[0].vitals.dead.is_some(), "still dead");
        assert!(s.world.rooms.is_empty(), "no room looked at yet");
        c.send(ToServer::Respawn);
        s.tick();
        let woke = s.clients[0].phys.pos.distance(vitals::wake_at(&s.world, bed));
        assert_eq!(woke < 0.1, tanks > 0, "{woke} m from the bed");
        assert_eq!(s.clients[0].marks.home, Some(bed));
    }
}

/// A rover put down, got into and driven on the made ground of every world, by day and by night, by a driver who backs off and turns away where it stops: it gets
/// somewhere, the server takes its driver's word, it hurts nobody, and it stands where it was left after a save and a restart. WORLDS_N, WORLDS_SEED and WORLDS_ONLY as above.
#[test]
fn a_rover_gets_about_on_every_world() {
    use engine::rover::{self, Order, Stick};
    let ask = |k: &str, or: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let only = std::env::var("WORLDS_ONLY").unwrap_or_default();
    let (mut s, c) = sky(ask("WORLDS_N", 1536), ask("WORLDS_SEED", 1));
    let item = ITEMS.named(rover::ITEM).unwrap();
    let (mut bad, mut left) = (Vec::new(), Vec::new());
    for i in 0..s.world.bodies.len() {
        let name = s.world.bodies[i].name.clone();
        if s.world.rows[i].deep.is_some() || s.world.bodies[i].gas || !only.is_empty() && !only.split(',').any(|o| o == name) {
            continue;
        }
        bring(&mut s, i);
        for noon in [true, false] {
            let b = place(&s, i, noon);
            let mid = s.world.block_centre(b);
            let up = phys::up(&s.world, mid);
            s.put(0, mid - up * 0.49, up.any_orthonormal_vector());
            c.send(ToServer::Input(Input::default()));
            s.tick();
            s.clients[0].slots[0] = Some(Stack::new(item, 1));
            s.clients[0].hand = 0;
            let had = s.rovers.list.len();
            // (the first of the blocks round one that has room, as a player looks for it)
            let near = [(2, 0), (0, 2), (-2, 0), (0, -2), (3, 3), (-3, -3), (3, -3), (-3, 3)].into_iter().find(|(x, y)| {
                let d = s.world.block_centre(Block { pos: b.pos + glam::IVec3::new(*x, *y, 0), ..b });
                let over = s.world.air_over_ground(i, (d - s.world.bodies[i].centre).normalize());
                s.clients[0].phys.fwd = phys::tangent(d - mid, up, up);
                s.put_rover(0, Block { pos: over.pos - glam::IVec3::Z, ..over });
                s.rovers.list.len() > had
            });
            if near.is_none() {
                bad.push(format!("{name}: no room to put one down"));
                continue;
            }
            let k = had;
            let (id, from) = (s.rovers.list[k].id, s.rovers.list[k].at.pos);
            c.send(ToServer::Rover(Order::Ride(id)));
            s.tick();
            if s.rovers.list[k].seats[0].is_none() {
                bad.push(format!("{name}: no getting into it"));
                continue;
            }
            let (mut at, mut put, mut off) = (s.rovers.list[k].at, s.rovers.list[k].put, 0);
            let (mut far, mut way, mut high, mut slow, mut back, mut stops, mut worst, mut quick) = (0.0f64, 0.0, 0.0f64, 0, 0, 0, 0.0f64, 0.0f64);
            for t in 0..40 * TICK_HZ as usize {
                // (back with the wheels one way, on with them the other, then straight)
                let side = if stops % 6 < 3 { 1.0 } else { -1.0 };
                let (go, turn) = if back > 30 { (-1.0, side) } else if back > 0 { (1.0, -side) } else { (1.0, 0.0) };
                let stick = Stick { go, left: turn, ..Default::default() };
                back = (back - 1i32).max(0);
                let was = at.pos;
                for _ in 0..3 {
                    worst = worst.max(rover::step(&s.world, &mut at, stick, 1.0 / (3.0 * TICK_HZ)).1);
                }
                way += at.pos.distance(was);
                let (up, g) = phys::pull(&s.world, at.pos);
                quick = quick.max(at.vel.reject_from(up).length() / (g * (at.pos - s.world.bodies[i].centre).length()).sqrt());
                slow = if back <= 30 && at.pos.distance(was) < 0.04 { slow + 1 } else { 0 };
                if slow > 20 {
                    (slow, back, stops) = (0, 60, stops + 1);
                }
                c.send(ToServer::Rover(Order::Drive { id, at, lamp: true, up: false }));
                c.send(ToServer::Input(Input::default()));
                s.tick();
                let _ = drain(&c);
                let r = &s.rovers.list[k];
                if r.put != put {
                    if off < 6 {
                        println!("  {name} put back at {t}: {:.2} m off, {:.3} m up, on {}, over ground {}, way clear {}", at.pos.distance(r.at.pos), (at.pos - r.at.pos).dot(phys::up(&s.world, r.at.pos)), at.on, rover::over_ground(&s.world, &at), rover::clear(&s.world, r.at.pos, at.pos));
                    }
                    (put, off, at) = (r.put, off + 1, r.at);
                }
                far = far.max(at.pos.distance(from));
                let ground = s.world.air_over_ground(i, (at.pos - s.world.bodies[i].centre).normalize());
                high = high.max((at.pos - s.world.block_centre(ground)).dot(phys::up(&s.world, at.pos)));
            }
            let when = if noon { "noon" } else { "night" };
            println!("{name} {when}: {far:.0} m off after {way:.0} m, {stops} stops, {off} times put back, {high:.1} m over the ground, struck at {worst:.0} m/s");
            // (at 1.4 of that speed it would leave a moon for good)
            if far < 5.0 || off > 2 || quick > 1.0 {
                bad.push(format!("{name} {when}: {far:.0} m, put back {off}, at {quick:.2} of the speed the ground falls away at"));
            }
            c.send(ToServer::Rover(Order::Leave));
            wait(&mut s, 3.0);
            if s.clients[0].seat.is_some() || phys::blocked(&s.world, s.clients[0].phys.pos) {
                bad.push(format!("{name} {when}: not well out of it"));
            }
            left.push((name.clone(), id));
        }
    }
    let was: Vec<_> = left.iter().map(|l| s.rovers.list.iter().find(|r| r.id == l.1).map(|r| r.at.pos)).collect();
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    drop(s);
    let mut s = Server::from_save(save, channel().1);
    wait(&mut s, 5.0);
    for ((name, id), was) in left.iter().zip(was) {
        let now = s.rovers.list.iter().find(|r| r.id == *id).map(|r| r.at.pos);
        if was.zip(now).is_none_or(|(a, b)| a.distance(b) > 0.5) {
            bad.push(format!("{name}: at {was:?}, after the restart {now:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// A derrick over the middle of each of Terra's oil fields bores down to it, whatever lies between, and pumps, before and after a restart. By hand, for a small Terra has no
/// field: 100 s with WORLDS_N=12288.
#[test]
#[ignore = "at full size alone"]
fn a_derrick_reaches_every_oil_field_of_terra() {
    let ask = |k: &str, or: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (mut s, _c) = sky(ask("WORLDS_N", 1536), ask("WORLDS_SEED", 1));
    let b = s.world.bodies[0].clone();
    let oil = BLOCKS.id("oil-bearing limestone");
    let mut wells: Vec<(Block, i32)> = Vec::new();
    for o in (0..b.ores.len()).filter(|o| MINERALS.kinds[b.ores[*o].kind as usize].block == oil) {
        let cells = ore::cells(&b, o);
        let Some(mid) = cells.get(cells.len() / 2).copied() else { continue };
        let top = s.world.air_over_ground(0, (s.world.block_centre(Block { body: 0, face: b.ores[o].face, pos: mid }) - b.centre).normalize());
        // (dry land, two levels free)
        if s.world.fluid_surface(s.world.block_centre(top)).is_some() || wells.len() >= ask("WELLS", 12) as usize {
            continue;
        }
        let on = set_up(&mut s, top, &[(0, 0, 0, "oil derrick"), (1, 0, 0, "electric flywheel"), (0, 1, 0, "electric flywheel")]);
        s.note_instruments(&[(on[0], BLOCKS.id("oil derrick"))]);
        wells.push((on[0], top.pos.z - mid.z));
    }
    assert!(wells.len() >= 3, "{} fields under dry land", wells.len());
    let pump = |s: &mut Server, secs: usize| {
        for _ in 0..secs / 60 {
            let full: Vec<(Block, f64)> = wells.iter().flat_map(|w| [(1, 0), (0, 1)].map(|(x, y)| (Block { pos: w.0.pos + glam::IVec3::new(x, y, 0), ..w.0 }, 9.0e6))).collect();
            s.restore_charges(&full);
            wait(s, 60.0);
        }
    };
    pump(&mut s, 1200);
    let crude: Vec<f64> = wells.iter().map(|w| s.crude(key(w.0))).collect();
    let mut bad = Vec::new();
    for (w, c) in wells.iter().zip(&crude) {
        let foot = Block { pos: w.0.pos - glam::IVec3::Z * (s.bore(w.0) + 1), ..w.0 };
        let what = BLOCKS.get(s.world.block(foot)).map_or("air", |d| d.name.as_str());
        println!("field {} m down: {} The next block is {what}, wet {}", w.1, s.derrick_panel(w.0), s.world.fluid_surface(s.world.block_centre(foot)).is_some());
        if *c <= 0.0 {
            bad.push(format!("{:?}: field {} m down, {} next {what}", w.0, w.1, s.derrick_panel(w.0)));
        }
        // (room in its tank to go on after the restart)
        s.ins.tanks.entry(key(w.0)).or_default()[0] = 0.0;
    }
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    drop(s);
    let mut s = Server::from_save(save, channel().1);
    pump(&mut s, 60);
    for (w, c) in wells.iter().zip(&crude) {
        if *c > 0.0 && s.crude(key(w.0)) <= 0.0 {
            bad.push(format!("{:?}: nothing after the restart: {}", w.0, s.derrick_panel(w.0)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// A methane pump set on dry ground at the edge of each of Titan's liquids fills its tank there.
#[test]
fn a_methane_pump_drinks_at_titans_shores() {
    let ask = |k: &str, or: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (mut s, _c) = sky(ask("WORLDS_N", 1536), ask("WORLDS_SEED", 1));
    let i = s.world.bodies.iter().position(|b| b.name == "Titan").unwrap();
    bring(&mut s, i);
    let wet = |s: &Server, b: Block| s.world.fluid_surface(s.world.block_centre(b)).is_some();
    let mut pumps = Vec::new();
    for k in 0..4000 {
        let z = 1.0 - (2.0 * k as f64 + 1.0) / 4000.0;
        let (r, a) = ((1.0 - z * z).sqrt(), 2.399963 * k as f64);
        let mut b = s.world.air_over_ground(i, DVec3::new(r * a.cos(), r * a.sin(), z));
        // (from dry ground on until the next column is wet)
        for _ in 0..60 {
            let on = Block { pos: b.pos + glam::IVec3::X, ..b };
            let next = s.world.air_over_ground(i, (s.world.block_centre(on) - s.world.bodies[i].centre).normalize());
            if wet(&s, b) || next.face != b.face {
                break;
            }
            if wet(&s, next) || wet(&s, Block { pos: next.pos - glam::IVec3::Z, ..next }) {
                pumps.push(b);
                break;
            }
            b = next;
        }
        if pumps.len() >= 8 {
            break;
        }
    }
    assert!(pumps.len() >= 3, "{} shores", pumps.len());
    let (mut bad, mut none) = (Vec::new(), 0);
    for b in &pumps {
        let on = set_up(&mut s, *b, &[(0, 0, 0, "methane pump"), (0, 1, 0, "electric flywheel")]);
        s.furnaces.insert(key(on[0]), engine::furnace::Furnace::default());
        s.furnaces.get_mut(&key(on[0])).unwrap().slots[engine::furnace::IN] = Some(Stack::new(ITEMS.named("empty tank").unwrap(), 2));
    }
    s.put(0, s.world.block_centre(pumps[0]), DVec3::X);
    wait(&mut s, 60.0);
    for b in &pumps {
        let got = s.furnaces[&key(*b)].slots[engine::furnace::OUT].map_or(0, |o| o.n);
        let near: Vec<i32> = [(1, 0), (-1, 0), (0, -1)].into_iter().flat_map(|(x, y)| (-4..=0).rev().map(move |z| (x, y, z))).filter(|(x, y, z)| wet(&s, Block { pos: b.pos + glam::IVec3::new(*x, *y, *z), ..*b })).map(|c| c.2).collect();
        println!("shore {b:?}: {got} tanks, liquid beside it at {near:?}");
        // (a cliff higher over the lake than its hose is no shore)
        none += near.is_empty() as usize;
        if got == 0 && !near.is_empty() {
            bad.push(format!("{b:?}: liquid at {near:?}"));
        }
    }
    assert!(bad.is_empty() && none < pumps.len() / 2, "{none} cliffs, {bad:#?}");
}

/// By the edge of a cube's face a methane pump's hose goes by what was dug and built on the next face too.
#[test]
fn a_methane_pumps_hose_goes_over_a_faces_edge() {
    let mut w = World::new(256, 32, 1);
    let methane = engine::fluids::FLUIDS.now().kind("methane").unwrap();
    let drive = |w: &World, b: Block| engine::recipes::Stands::Methane.drive(w, b).is_some();
    let low = w.bodies[0].clone();
    // (a column on an edge, and over it one whose ground is at least two lower)
    let (b, next) = (0..low.n).flat_map(|y| (0..6u8).map(move |face| (face, y))).find_map(|(face, y)| {
        let b = w.air_over_ground(0, (w.block_centre(Block { body: 0, face, pos: glam::IVec3::new(0, y, 60) }) - low.centre).normalize());
        let next = [0, -1, -2].map(|z| w.block_at(w.block_centre(Block { pos: b.pos + glam::IVec3::new(-1, 0, z), ..b })));
        next.iter().all(|c| c.face != b.face && !BLOCKS.solid(w.block(*c))).then_some((b, next))
    }).expect("a drop over an edge");
    drop(low);
    // walled in but for that side, a lake up to a block under it
    for d in [glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y] {
        w.set_block(Block { pos: b.pos + d, ..b }, BLOCKS.id("stone"));
    }
    w.body_mut(0).lakes = Some((b.pos.z as f64 - 1.0, methane));
    let wet = w.fluid_at(w.block_centre(next[2])) == Some(methane);
    assert!(wet && drive(&w, b), "wet {wet}, {b:?} over {next:?}");
    w.set_block(next[1], BLOCKS.id("stone"));
    assert!(!drive(&w, b), "a wall over the edge stops the hose");
}

/// In the mouth of every jet and geyser a plume catcher fills a tank and a geyser turbine turns, set on its floor.
#[test]
fn every_jet_feeds_what_stands_in_its_mouth() {
    let ask = |k: &str, or: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (mut s, _c) = sky(ask("WORLDS_N", 1536), ask("WORLDS_SEED", 1));
    let (mut bad, mut worlds) = (Vec::new(), Vec::new());
    for i in 0..s.world.bodies.len() {
        if s.world.bodies[i].name == "Europa" {
            continue;
        }
        bring(&mut s, i);
        let (name, jets, centre) = (s.world.bodies[i].name.to_string(), s.world.bodies[i].jets.to_vec(), s.world.bodies[i].centre);
        if jets.is_empty() {
            continue;
        }
        let mut works = Vec::new();
        for j in jets.iter().take(12) {
            let b = s.world.air_over_ground(i, j.mouth);
            let (side, high) = j.place(s.world.block_centre(b) - centre);
            let on = set_up(&mut s, b, &[(0, 0, 0, "plume catcher"), (1, 0, 0, "geyser turbine")]);
            let mut f = engine::furnace::Furnace::default();
            f.slots[engine::furnace::IN] = Some(Stack::new(ITEMS.named("empty tank").unwrap(), 4));
            s.furnaces.insert(key(on[0]), f);
            works.push((on[0], on[1], side, high));
        }
        s.put(0, s.world.block_centre(works[0].0) + DVec3::X * 40.0, DVec3::X);
        wait(&mut s, 150.0);
        for (c, t, side, high) in &works {
            let got = s.furnaces[&key(*c)].slots[engine::furnace::OUT].map_or(0, |o| o.n);
            let share = s.geyser_share(*t);
            println!("JET {name}: {got} tanks, turbine {share}, {side:.1} m off its middle, {high:.1} m over its floor");
            if got == 0 || share <= 0.0 {
                bad.push(format!("{name} {c:?}: {got} tanks, turbine {share}, {side:.1} m aside, {high:.1} m high"));
            }
        }
        worlds.push((name, jets.len()));
    }
    println!("JETS {worlds:?}");
    assert!(bad.is_empty() && worlds.len() >= 2, "{worlds:?} {bad:#?}");
}

/// Water wheels in Terra's own rivers turn, at once or, where the river is too shallow, with its bed dug a block deeper, and until then say so.
#[test]
fn a_water_wheel_turns_in_every_river_of_terra() {
    let ask = |k: &str, or: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (mut s, _c) = sky(ask("WORLDS_N", 1536), ask("WORLDS_SEED", 1));
    bring(&mut s, 0);
    let (n, wheel) = (s.world.bodies[0].n, BLOCKS.id("water wheel"));
    let (mut x, mut deep, mut shallow) = (12345u64, Vec::new(), Vec::new());
    for _ in 0..4_000_000 {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let (face, i, j) = (((x >> 60) % 6) as u8, ((x >> 40) as u32 % n as u32) as i32, ((x >> 20) as u32 % n as u32) as i32);
        if s.world.bodies[0].river_at(face, i, j).is_none() {
            continue;
        }
        let at = |z: i32| Block { body: 0, face, pos: glam::IVec3::new(i, j, z) };
        let out = s.world.block_centre(at(60)) - s.world.bodies[0].centre;
        let top = s.world.air_over_ground(0, out.normalize());
        // (water on its bed, if only a little)
        let up = (s.world.block_centre(top) - s.world.bodies[0].centre).normalize();
        let damp = s.world.water_surface(s.world.block_centre(top) - up * 0.48).is_some();
        // (the highest cell of the column a stream goes through)
        match (0..8).rev().map(|z| at(top.pos.z + z)).find(|b| !BLOCKS.solid(s.world.block(*b)) && s.world.stream(*b).is_some()) {
            Some(b) if deep.len() < 20 => deep.push(b),
            None if damp && shallow.len() < 20 && top.face == face && (top.pos.x, top.pos.y) == (i, j) => shallow.push(top),
            _ => {}
        }
        if deep.len() + shallow.len() == 40 {
            break;
        }
    }
    let set = |s: &mut Server, b: Block| {
        s.world.set_block(b, wheel);
        s.note_shafts(&[(b, wheel)]);
    };
    for b in deep.iter().chain(&shallow) {
        set(&mut s, *b);
    }
    wait(&mut s, 3.0);
    let why = |s: &Server, b: Block| s.stands_still(b).map(|w| w.0);
    let mut bad: Vec<String> = deep.iter().filter(|b| why(&s, **b).is_some()).map(|b| format!("deep {b:?}: {:?}", why(&s, *b))).collect();
    bad.extend(shallow.iter().filter(|b| why(&s, **b) != Some(engine::factory::Why::NoStream)).map(|b| format!("shallow {b:?}: {:?}", why(&s, *b))));
    // the bed dug out a block, and the wheel set down in there
    let low: Vec<Block> = shallow.iter().map(|b| Block { pos: b.pos - glam::IVec3::Z, ..*b }).collect();
    for (b, l) in shallow.iter().zip(&low) {
        s.world.set_block(*b, engine::blocks::AIR);
        s.world.regap(*b);
        s.world.set_block(*l, engine::blocks::AIR);
        s.world.regap(*l);
        s.put(0, s.world.block_centre(*b) + DVec3::X * 3.0, DVec3::X);
        wait(&mut s, 5.0);
    }
    for l in &low {
        set(&mut s, *l);
    }
    wait(&mut s, 3.0);
    bad.extend(low.iter().filter(|b| why(&s, **b).is_some()).map(|b| format!("dug {b:?}: {:?}", why(&s, *b))));
    println!("{} deep, {} shallow, {bad:#?}", deep.len(), shallow.len());
    assert!(bad.is_empty() && deep.len() >= 5 && !shallow.is_empty(), "{} deep, {} shallow, {bad:#?}", deep.len(), shallow.len());
}

/// A pump on the shore of Terra's own seas, lakes and rivers finds the water under its intake; one on dry land says what it needs.
#[test]
fn a_pump_finds_water_at_terras_shores() {
    let ask = |k: &str, or: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (mut s, _c) = sky(ask("WORLDS_N", 1536), ask("WORLDS_SEED", 1));
    bring(&mut s, 0);
    let wet = |s: &Server, b: Block| s.world.water_surface(s.world.block_centre(b)).is_some();
    let put = BLOCKS.placeable().filter(|d| d.faces == Some(BLOCKS.id("pump"))).map(|d| d.id);
    let (mut shores, mut land) = (Vec::new(), None);
    for k in 0..4000 {
        let z = 1.0 - (2.0 * k as f64 + 1.0) / 4000.0;
        let (r, a) = ((1.0 - z * z).sqrt(), 2.399963 * k as f64);
        let mut b = s.world.air_over_ground(0, DVec3::new(r * a.cos(), r * a.sin(), z));
        for step in 0..60 {
            let on = Block { pos: b.pos + glam::IVec3::X, ..b };
            let next = s.world.air_over_ground(0, (s.world.block_centre(on) - s.world.bodies[0].centre).normalize());
            if wet(&s, b) || next.face != b.face {
                break;
            }
            if wet(&s, next) {
                shores.push((b, next.pos.z - b.pos.z));
                break;
            }
            if step == 59 {
                land = Some(b);
            }
            b = next;
        }
        if shores.len() >= 24 {
            break;
        }
    }
    let put = put.collect::<Vec<_>>().into_iter().find(|m| engine::edit::other_half(&s.world, shores[0].0, *m).is_some_and(|h| h.0.pos - shores[0].0.pos == glam::IVec3::X)).expect("a turn along x");
    let (mut bad, mut cliffs) = (Vec::new(), 0);
    for (b, _) in shores.iter().copied().chain(land.map(|b| (b, 0))) {
        // (where the bank stands higher beside it there is no room for the intake)
        let (intake, hid) = engine::edit::other_half(&s.world, b, put).unwrap();
        if BLOCKS.solid(s.world.block(intake)) {
            continue;
        }
        s.world.set_block(b, put);
        s.world.set_block(intake, hid);
        let (found, why) = (s.pump_water(b), s.stands_still(b).map(|w| w.0));
        // (a cliff higher over its water than the hose is long is no shore)
        let dry = Some(b) == land || (1..=24).all(|d| !wet(&s, Block { pos: intake.pos - glam::IVec3::Z * d, ..intake }));
        println!("{} {b:?}: water {:?} lower, {why:?}", if dry { "land" } else { "shore" }, found.map(|w| b.pos.z - w.pos.z));
        cliffs += (dry && Some(b) != land) as usize;
        if found.is_some() == dry || (why == Some(engine::factory::Why::NoIntake)) != dry {
            bad.push(format!("{b:?} dry {dry}: {found:?}, {why:?}"));
        }
    }
    assert!(bad.is_empty() && shores.len() >= 10 + cliffs && land.is_some(), "{} shores, {cliffs} cliffs, {bad:#?}", shores.len());
}

/// A windmill on a world without wind stands still and says that there is none; on Terra it asks for more of it.
#[test]
fn a_windmill_says_which_worlds_have_no_wind() {
    let (mut s, _c) = sky(1536, 1);
    for (name, why) in [("Luna", engine::factory::Why::Windless), ("Mars", engine::factory::Why::Windless), ("Terra", engine::factory::Why::Calm)] {
        let i = s.world.bodies.iter().position(|b| b.name == name).unwrap();
        bring(&mut s, i);
        let at = s.world.air_over_ground(i, DVec3::new(0.7, 0.2, 0.4).normalize());
        let bearing = Block { pos: at.pos + glam::IVec3::Z * 12, ..at };
        let mut put = vec![(0, 0, 0, "windmill bearing"), (1, 0, 0, "windmill hub")];
        put.extend((1..5).flat_map(|z| [(1, 0, z, "windmill blade"), (1, 0, -z, "windmill blade")]));
        set_up(&mut s, bearing, &put);
        s.note_shafts(&[(bearing, BLOCKS.id("windmill bearing"))]);
        assert_eq!(s.stands_still(bearing).map(|w| w.0), Some(engine::factory::Why::NoRotor), "{name}");
        s.force = Some(engine::weather::Force { wind: 1.0, ..engine::weather::Force::named("clear").unwrap().unwrap() });
        let m = s.start_mill(bearing, &mut Vec::new()).unwrap();
        assert_eq!((m.blades, s.stands_still(bearing).map(|w| w.0)), (8, Some(why)), "{name}");
    }
}
