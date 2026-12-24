//! Dials you place (ADR 0615, `server::dials`): on a wall and aboard they read the same things, and everyone is told.
use super::ships::built;
use super::*;
use engine::dials::Reading;
use glam::IVec3;

/// What each client was told of the dials since it was last read.
fn told(l: &Link<ToServer, ToClient>) -> (Vec<(u32, Option<Reading>)>, Vec<(Block, Option<(f32, u8)>)>) {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for m in drain(l) {
        if let ToClient::Dials { ships, walls } = m {
            a.extend(ships);
            b.extend(walls);
        }
    }
    (a, b)
}

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ) as usize {
        s.tick();
    }
}

/// `m` set in cell `b` as a player's edit is.
fn set(s: &mut Server, b: Block, m: &str) {
    s.world.set_block(b, BLOCKS.id(m));
    s.note_dials(&[(b, BLOCKS.id(m))]);
}

/// A gauge reads what it hangs on: a chest by its slots, a joined tank, a battery; the other dials read the air and the height where they hang.
#[test]
fn a_dial_on_a_wall_reads_what_is_there() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&mut s);
    let at = |x: i32, y: i32| Block { pos: air.pos + IVec3::new(x, y, 3), ..air };
    let last = |l: &Link<ToServer, ToClient>, b: Block| told(l).1.into_iter().rfind(|w| w.0 == b).and_then(|w| w.1).map(|v| v.0);
    // (turned to +x, it hangs on the block there)
    s.world.set_block(at(1, 0), BLOCKS.id("chest"));
    let mut slots = vec![None; items::CHEST_SLOTS];
    let plate = ITEMS.named("iron plate").unwrap();
    slots.iter_mut().take(items::CHEST_SLOTS / 2).for_each(|s| *s = Some(Stack::new(plate, ITEMS.stack(plate))));
    s.chests.insert(key(at(1, 0)), slots);
    set(&mut s, at(0, 0), "gauge");
    run(&mut s, 1.1);
    assert_eq!(last(&l[0], at(0, 0)), Some(0.5), "half its slots");
    // two tanks as one, a quarter full
    let kg = engine::ship::SHIPS.of(BLOCKS.id("fuel tank")).unwrap().fuel;
    s.world.set_block(at(1, 2), BLOCKS.id("fuel tank"));
    s.world.set_block(at(2, 2), BLOCKS.id("fuel tank"));
    s.tanks.insert(key(at(2, 2)), kg / 2.0);
    set(&mut s, at(0, 2), "gauge");
    set(&mut s, at(0, 4), "height dial");
    set(&mut s, at(0, 6), "air dial");
    run(&mut s, 1.1);
    let (_, w) = told(&l[0]);
    let of = |b: Block| w.iter().rfind(|w| w.0 == b).and_then(|w| w.1).map(|v| v.0);
    assert_eq!(of(at(0, 2)), Some(0.25));
    assert!((of(at(0, 4)).unwrap() as f64 - s.world.altitude(s.world.block_centre(at(0, 4)))).abs() < 1.0);
    assert_eq!(of(at(0, 6)), Some(1.0), "fit to breathe");
    assert_eq!(of(at(0, 0)), None, "nothing changed there: nothing told");
    // one taken away is told gone
    set(&mut s, at(0, 6), "air");
    run(&mut s, 1.1);
    assert_eq!(told(&l[0]).1, [(at(0, 6), None)]);
}

/// Aboard, every player is told how high, how fast and how full, not the pilot alone; and one who joins later too. Landed, the ship's are gone.
#[test]
fn everyone_aboard_reads_the_same_dials() {
    let (mut s, l) = server_with(2);
    let helm = built(&mut s);
    let wall = Block { pos: helm.pos + IVec3::new(-2, 1, 1), ..helm };
    s.world.set_block(wall, BLOCKS.id("gauge"));
    l[0].send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1);
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, engine::liftoff::FIRST_S as f64 + 8.0);
    let (a, b) = (told(&l[0]).0, told(&l[1]).0);
    assert!(!b.is_empty() && a.last() == b.last(), "{:?} {:?}", a.last(), b.last());
    let (body, Some(r)) = *b.last().unwrap() else { panic!("in flight") };
    let ship = &s.ships[0];
    assert_eq!(body, ship.body);
    assert!((r.high as f64 - s.world.altitude(s.world.rigid.get(body).unwrap().pos)).abs() < 8.0 && r.speed > 1.0, "{r:?}");
    assert!((r.fuel.unwrap() as f64 - ship.flight.fuel / ship.craft.tank).abs() < 0.02 && r.air == Some(1.0) && r.to == Some(0), "{r:?}");
    let Some(ToClient::Dials { ships, .. }) = s.dials_told() else { panic!("one who joins is told") };
    assert_eq!(ships.len(), 1);
}

/// A ship with no dial aboard costs no message.
#[test]
fn a_ship_without_dials_tells_nothing() {
    let (mut s, l) = server_with(1);
    let helm = built(&mut s);
    l[0].send(ToServer::Use(helm));
    run(&mut s, 2.0);
    assert_eq!(s.ships.len(), 1);
    assert_eq!(told(&l[0]), (vec![], vec![]));
}

/// The place button gives a gauge its rules one after another. Its alarm rings once as the tank runs low, for those near, not again while it stays
/// low; a switch on it closes meanwhile, and dug, no rule lies on the ground.
#[test]
fn a_gauge_rings_as_the_tank_runs_low() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&mut s);
    let at = |x: i32| Block { pos: air.pos + IVec3::new(x, 1, 1), ..air };
    let kg = engine::ship::SHIPS.of(BLOCKS.id("fuel tank")).unwrap().fuel;
    s.world.set_block(at(1), BLOCKS.id("fuel tank"));
    s.tanks.insert(key(at(1)), kg);
    set(&mut s, at(0), "gauge");
    s.world.set_block(at(-1), BLOCKS.id("automatic switch off"));
    s.autos.insert(key(at(-1)));
    let p = s.world.block_centre(at(0));
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (p, p.to_array());
    let heard = |l: &Link<ToServer, ToClient>| {
        let all = drain(l);
        (all.iter().filter(|m| matches!(m, ToClient::Alarm(_))).count(), all.iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t.clone()) } else { None }).collect::<Vec<_>>())
    };
    heard(&l[0]);
    l[0].send(ToServer::Use(at(0)));
    run(&mut s, 2.1);
    let (rings, lines) = heard(&l[0]);
    assert!(rings == 0 && lines.iter().any(|t| t.contains("Alarm under 20%")), "{rings} {lines:?}");
    s.tanks.insert(key(at(1)), kg * 0.1);
    run(&mut s, 12.0);
    let (rings, lines) = heard(&l[0]);
    assert_eq!((rings, lines), (engine::dials::RINGS as usize, vec!["Alarm: fuel tank under 20%".to_string()]));
    assert_eq!(engine::signal::of(s.world.block(at(-1))), Some(true), "the switch on it closed");
    s.tanks.insert(key(at(1)), kg);
    run(&mut s, 2.1);
    assert_eq!(engine::signal::of(s.world.block(at(-1))), Some(false));
    // the rule is saved with the world, as a sign's text is, and the save loads
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.chests.get(&key(at(0))), s.chests.get(&key(at(0))));
    assert!(back.chests.contains_key(&key(at(0))) && back.dials.at.contains_key(&key(at(0))));
    set(&mut s, at(0), "air");
    run(&mut s, 0.2);
    assert!(!s.chests.contains_key(&key(at(0))) && s.piles.is_empty(), "gone with it, nothing laid down");
}

/// Aboard, in flight: an air dial set to it shuts the hatch beside it as the air runs out, and the rule goes with the ship as it lands.
#[test]
fn a_dial_aboard_shuts_the_hatch_beside_it() {
    let (mut s, l) = server_with(2);
    let helm = built(&mut s);
    // (in the wall's doorway a hatch, and a dial on the wall by it)
    let (hatch, dial) = (Block { pos: helm.pos + IVec3::new(-1, 2, 0), ..helm }, Block { pos: helm.pos + IVec3::new(-2, 1, 1), ..helm });
    let door = BLOCKS.id("airlock hatch");
    let open = BLOCKS.get(door).unwrap().opens.unwrap();
    s.world.set_block(hatch, open);
    s.world.set_block(dial, BLOCKS.id("height dial"));
    l[0].send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1);
    let id = s.ships[0].body;
    let find = |s: &Server, m: u16| s.world.rigid.get(id).unwrap().cells.iter().position(|c| *c == m);
    let (d, dims) = (find(&s, BLOCKS.id("height dial")).unwrap() as i32, s.world.rigid.get(id).unwrap().dims);
    let c = IVec3::new(d % dims.x, d / dims.x % dims.y, d / dims.x / dims.y);
    // the one who stands aboard sets it: at the second use it shuts the doors over 1,400 m
    let p = s.world.rigid.get(id).unwrap().to_world(c.as_dvec3() + 0.5);
    assert!(s.clients[1].phys.pos.distance(p) < items::BENCH_REACH);
    for _ in 0..2 {
        l[1].send(ToServer::Touch { id, at: c.to_array() });
        run(&mut s, 1.1);
    }
    assert!(drain(&l[1]).iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("Shuts the doors"))));
    assert!(find(&s, open).is_some(), "low down it stays open");
    // (the hand finds the dial, though one walks through it)
    let b = s.world.rigid.get(id).unwrap();
    let eye = b.to_world(c.as_dvec3() + DVec3::new(1.5, 0.5, 0.5));
    assert_eq!(b.aim(eye, (b.to_world(c.as_dvec3() + 0.5) - eye).normalize(), 3.0).map(|h| h.1), Some(c));
    // someone in the doorway: it waits
    let h = find(&s, open).unwrap() as i32;
    let way = IVec3::new(h % dims.x, h / dims.x % dims.y, h / dims.x / dims.y);
    let kept = s.clients[1].phys.pos;
    let up = phys::up(&s.world, p);
    s.world.rigid.get_mut(id).unwrap().pos += up * 1450.0;
    let in_it = |s: &mut Server| {
        let p = s.world.rigid.get(id).unwrap().to_world(way.as_dvec3() + DVec3::new(0.5, 0.5, 0.05));
        s.clients[1].phys.pos = p;
    };
    for _ in 0..(1.5 * TICK_HZ) as usize {
        in_it(&mut s);
        s.tick();
    }
    assert!(find(&s, open).is_some(), "it does not shut on who stands in it");
    s.clients[1].phys.pos = kept;
    run(&mut s, 2.1);
    assert!(find(&s, open).is_none() && find(&s, door).is_some(), "shut");
    assert_eq!(s.ships[0].chests.iter().filter(|c| c.1.iter().flatten().any(engine::signs::is_text)).count(), 1);
}

/// A rule for doors leaves a switch and a clutch beside the dial alone.
#[test]
fn a_rule_for_doors_moves_no_switch() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&mut s);
    let at = |x: i32, y: i32| Block { pos: air.pos + IVec3::new(x, y, 20), ..air };
    set(&mut s, at(0, 0), "height dial");
    for (x, m) in [(-1, "switch"), (0, "clutch"), (1, "wooden trapdoor")] {
        s.world.set_block(at(x, 1), BLOCKS.id(m));
    }
    let (_, low) = super::super::dials::next(BLOCKS.id("height dial"), engine::dials::Kind::Height, 2);
    assert!(low.contains("Opens the doors"), "{low}");
    s.swing_beside_test(at(0, 0), true);
    let name = |x: i32| BLOCKS.get(s.world.block(at(x, 1))).unwrap().name.clone();
    assert_eq!([name(-1), name(0), name(1)], ["switch", "clutch", "open wooden trapdoor"]);
}

/// What a factory full of dials costs the tick.
#[test]
#[ignore]
fn cost_of_dials() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&mut s);
    for k in 0..500 {
        let b = Block { pos: air.pos + IVec3::new(k % 25, k / 25, 6), ..air };
        set(&mut s, b, ["gauge", "air dial", "height dial", "speed dial"][k as usize % 4]);
    }
    // (and a tank of 1,000 blocks with a gauge on each of 100 of them)
    for k in 0..1000 {
        s.world.set_block(Block { pos: air.pos + IVec3::new(1 + k % 10, 30 + k / 10 % 10, 2 + k / 100), ..air }, BLOCKS.id("fuel tank"));
    }
    for k in 0..100 {
        set(&mut s, Block { pos: air.pos + IVec3::new(0, 30 + k % 10, 2 + k / 10), ..air }, "gauge");
    }
    run(&mut s, 1.0);
    let mut all = Vec::new();
    for _ in 0..200 {
        let t = std::time::Instant::now();
        s.tick += 1;
        s.read_dials(&mut Vec::new());
        all.push(t.elapsed().as_secs_f64() * 1e3);
    }
    all.sort_by(f64::total_cmp);
    println!("600 dials on walls: p50 {:.3} ms, worst {:.3}", all[100], all[199]);
}
