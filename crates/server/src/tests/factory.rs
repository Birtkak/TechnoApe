//! The factory overview (ADR 0592, `factory`): what it counts, and why a machine stands still.
use super::power::machines_at;
use super::*;
use crate::factory::Does::{self, Waits, Works};
use engine::factory::{Overview, Why};
use engine::furnace::{Furnace, FUEL, IN, OUT};

fn told(l: &Link<ToServer, ToClient>) -> Option<Overview> {
    drain(l).into_iter().filter_map(|m| if let ToClient::Factory(o) = m { Some(o) } else { None }).last()
}

fn item(n: &str) -> u16 {
    ITEMS.named(n).unwrap()
}

/// A furnace holding `n` of `what` in slot `k`, for each.
fn holding(put: &[(usize, &str, u16)]) -> Furnace {
    let mut f = Furnace::default();
    for &(k, what, n) in put {
        f.slots[k] = Some(Stack::new(item(what), n));
    }
    f
}

/// The shaft parts among `b` join their lines, as when a player sets them down.
fn turn_with(s: &mut Server, b: &[Block]) {
    let parts: Vec<(Block, u16)> = b.iter().map(|&b| (b, s.world.block(b))).collect();
    s.note_shafts(&parts);
}

/// What makes power with no shaft of its own never asks for one, and what only a shaft turns never for a cable.
#[test]
fn only_what_a_shaft_turns_asks_for_turning() {
    let (mut s, l) = server_with(1);
    let on = [(0, 0, 0, "rectenna"), (3, 0, 0, "radioisotope generator"), (6, 0, 0, "flux mast"), (9, 0, 0, "bellows"), (12, 0, 0, "pump"), (0, 4, 0, "dynamo"), (1, 4, 0, "gearbox"), (2, 4, 0, "portable boiler")];
    let b = machines_at(&mut s, &l[0], &on);
    turn_with(&mut s, &b);
    wait(&mut s, 1.0);
    let why: Vec<_> = b[..5].iter().map(|b| s.stands_still(*b).map(|w| w.0)).collect();
    assert_eq!(why, [None, None, None, Some(Why::NoTurn), Some(Why::NoTurn)]);
    assert!(s.shafts.led(&s.world, b[7]) && !s.shafts.led(&s.world, b[3]), "a boiler leads its own line, bellows alone none");
}

/// Looked at, a fire a hand feeds says what to do next, a step at a time, and a dynamo nothing turns that it needs turning.
#[test]
fn a_first_fire_tells_the_next_step() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "bloomery"), (3, 0, 0, "campfire"), (6, 0, 0, "dynamo"), (9, 0, 0, "portable boiler")]);
    turn_with(&mut s, &b);
    s.tick();
    let says = |s: &Server, k: usize| s.stands_still(b[k]).map(|(w, i)| w.needs((i != 0).then(|| ITEMS.name(i))));
    assert_eq!(says(&s, 0).as_deref(), Some("Needs something to work on"));
    assert_eq!(says(&s, 1).as_deref(), Some("Needs fuel"), "a campfire warms with nothing in it");
    assert_eq!(says(&s, 2).as_deref(), Some("Needs turning: join its shaft to an engine"));
    assert_eq!(says(&s, 3).as_deref(), Some("Needs water bucket"));
    let mut put = |s: &mut Server, k: usize, f: Furnace| _ = s.furnaces.insert(key(b[k]), f);
    put(&mut s, 0, holding(&[(IN, "bog iron", 5)]));
    assert_eq!(says(&s, 0).as_deref(), Some("Needs fuel"));
    put(&mut s, 0, holding(&[(IN, "bog iron", 5), (FUEL, "log", 5)]));
    assert_eq!(says(&s, 0).as_deref(), Some("Needs a hotter fire: burn charcoal"));
    put(&mut s, 0, holding(&[(IN, "bog iron", 5), (FUEL, "charcoal", 5)]));
    assert_eq!(says(&s, 0).as_deref(), Some("Needs lighting: use a bow drill on it"));
    // (a log still burns: the charcoal under it comes next)
    put(&mut s, 0, Furnace { burn: 100.0, flame: 1150.0, heat: 900.0, ..holding(&[(IN, "bog iron", 5), (FUEL, "charcoal", 5)]) });
    assert_eq!(says(&s, 0), None);
    put(&mut s, 0, holding(&[(IN, "iron pebble", 1), (FUEL, "charcoal", 5)]));
    assert_eq!(says(&s, 0).as_deref(), Some("Needs more iron pebble"));
    let mut cast = holding(&[(IN, "copper ingot", 2), (FUEL, "log", 5)]);
    cast.slots[engine::furnace::CRUCIBLE] = Some(Stack::new(item("crucible"), 1));
    put(&mut s, 1, cast);
    assert_eq!(says(&s, 1).as_deref(), Some("Needs a mould to cast this in"));
    put(&mut s, 0, Furnace { burn: 100.0, flame: 1300.0, heat: 1300.0, ..holding(&[(IN, "bog iron", 5), (FUEL, "charcoal", 5)]) });
    assert_eq!(says(&s, 0), None, "at work");
}

/// Looked at, an idle vacuum pump says what it needs: a cable, then a tube to empty; beside a machine it makes a vacuum for, it only rests.
#[test]
fn an_idle_vacuum_pump_says_what_it_needs() {
    let (mut s, l) = server_with(1);
    let on = [(0, 0, 0, "vacuum pump"), (3, 0, 0, "electric flywheel"), (4, 0, 0, "vacuum pump"), (7, 0, 0, "electric flywheel"), (8, 0, 0, "vacuum pump"), (9, 0, 0, "crystal puller")];
    let b = machines_at(&mut s, &l[0], &on);
    wait(&mut s, 1.0);
    let why = |s: &Server, k: usize| s.stands_still(b[k]);
    assert_eq!(why(&s, 0), Some((Why::NoPower, 0)), "no cable at it");
    assert_eq!(why(&s, 2), Some((Why::NoInput, item("open tube"))), "powered, with nothing in it");
    assert_eq!(why(&s, 4), None, "a crystal puller's own pump");
    s.furnaces.insert(key(b[2]), holding(&[(IN, "open tube", 1)]));
    wait(&mut s, 1.0);
    assert_eq!(why(&s, 2), None, "at work");
    let mut secs = 0;
    while s.furnaces[&key(b[2])].slots[OUT].is_none() {
        wait(&mut s, 1.0);
        secs += 1;
        assert!(secs < 300, "no tube yet");
    }
    s.furnaces.remove(&key(b[2]));
    assert_eq!(why(&s, 2), None, "a tube just done, the next may be on its way");
    wait(&mut s, 12.0);
    assert_eq!(why(&s, 2), Some((Why::NoInput, item("open tube"))));
}

/// A body's power as one: two networks apart are added up, what takes the most stands first, and the energy goes into the line over time, which
/// is sent only to who asks for it.
#[test]
fn the_overview_tells_a_bodys_power() {
    use engine::output::POWER;
    let (mut s, l) = server_with(1);
    let on = [(0, 0, 0, "electric flywheel"), (1, 0, 0, "electric heater"), (0, 0, 1, "electric heater"), (8, 0, 0, "electric flywheel"), (9, 0, 0, "electric heater"), (14, 0, 0, "electric heater"), (18, 0, 0, "crusher")];
    let b = machines_at(&mut s, &l[0], &on);
    let of = |n: &str| match engine::power::MACHINES.of(BLOCKS.id(n)).unwrap().kind {
        engine::power::Kind::Use { watts, .. } => watts as f32,
        engine::power::Kind::Store { capacity, .. } => capacity as f32,
        _ => 0.0,
    };
    let (heater, room) = (of("electric heater"), of("electric flywheel"));
    // (a crusher for a shaft, with work and no cable: it asks for no power)
    s.furnaces.insert(key(b[6]), holding(&[(IN, "chalcopyrite rubble", 6)]));
    l[0].send(ToServer::Factory { open: true, body: Some(b[0].body), item: Some(POWER) });
    wait(&mut s, 12.0);
    let o = told(&l[0]).unwrap();
    let p = o.power.clone().expect("asked for");
    assert!(o.fits() && (p.used - 3.0 * heater).abs() < heater * 0.1, "{p:?}");
    assert!((p.wants - 4.0 * heater).abs() < heater * 0.1, "the one with no network asks too: {p:?}");
    assert_eq!((p.made, p.capacity, p.users.len(), p.users[0].0, p.users[0].1), (0.0, 2.0 * room, 1, BLOCKS.id("electric heater"), 3));
    assert!((p.charging + p.used).abs() < heater * 0.2 && p.stored < p.capacity && o.grid, "out of the flywheels: {p:?}");
    let g = o.graph.unwrap();
    let kj = p.used as f64 / 1e3 * 10.0;
    assert!(g.item == POWER && g.ever.0 == 0 && (g.ever.1 as f64) > kj * 0.8 && (g.ever.1 as f64) < kj * 1.3, "{} of some {kj} kJ", g.ever.1);
    assert!(o.rates.is_empty(), "power is no item");
    l[0].send(ToServer::Factory { open: true, body: Some(b[0].body), item: None });
    wait(&mut s, 2.0);
    let o = told(&l[0]).unwrap();
    assert!(o.power.is_none() && o.graph.is_none() && o.drawn > 0.0);
}

/// Each machine says why it stands still, with the thing it waits for; the same reasons go to the player in rows.
#[test]
fn a_machine_tells_why_it_stands_still() {
    let (mut s, l) = server_with(1);
    // (the first row on a charged flywheel, the others on no network of their own)
    let on: Vec<(i32, i32, i32, &str)> = vec![
        (0, 0, 0, "electric flywheel"),
        (1, 0, 0, "electric furnace"),
        (2, 0, 0, "electric furnace"),
        (3, 0, 0, "electric furnace"),
        (4, 0, 0, "assembler"),
        (5, 0, 0, "assembler"),
        (6, 0, 0, "electric furnace"),
        (0, 4, 0, "electric furnace"),
        (2, 4, 0, "electric furnace"),
        (4, 4, 0, "bloomery"),
        (6, 4, 0, "bloomery"),
        (8, 4, 0, "crusher"),
        (10, 4, 0, "campfire"),
        (0, 9, 0, "electric flywheel"),
        (0, 8, 0, "mining drill 2"),
        (1, 8, 0, "chest"),
        (-1, 8, 0, "stone"),
        (0, 10, 0, "mining drill 2"),
        // (18: a fire too cold; 19: a shaft's machine with nothing at it; 20: a melt its casing's heat holds back; 21, 22: a heater on and off the network)
        (12, 4, 0, "bloomery"),
        (14, 4, 0, "crusher"),
        (7, 0, 0, "electric furnace"),
        (0, 1, 0, "electric heater"),
        (4, 8, 0, "electric heater"),
    ];
    let b = machines_at(&mut s, &l[0], &on);
    let stack = ITEMS.stack(item("iron ingot"));
    let mut put = |k: usize, f: Furnace| _ = s.furnaces.insert(key(b[k]), f);
    put(1, holding(&[(IN, "bog iron", 60)]));
    put(2, holding(&[(IN, "bog iron", 5), (OUT, "iron ingot", stack)]));
    // (another thing's metal in the way out)
    put(6, holding(&[(IN, "bog iron", 5), (OUT, "copper ingot", 1)]));
    put(5, Furnace { choice: Some("chute".into()), ..Default::default() });
    put(7, holding(&[(IN, "bog iron", 5)]));
    put(8, holding(&[(IN, "bog iron", 5)]));
    put(9, holding(&[(IN, "bog iron", 5)]));
    put(10, holding(&[(IN, "bog iron", 5), (FUEL, "charcoal", 5)]));
    // (coal is too cold for iron too: charcoal laid by would take the fire over)
    put(18, Furnace { burn: 100.0, flame: 600.0, heat: 600.0, ..holding(&[(IN, "bog iron", 5), (FUEL, "coal lump", 5)]) });
    put(19, holding(&[(IN, "chalcopyrite rubble", 6)]));
    put(20, holding(&[(IN, "bog iron", 60)]));
    s.cool.heat.insert(key(b[20]), (engine::cooling::HOT * 3.0 + engine::cooling::CUT) / 4.0);
    let dirt = BLOCKS.id("dirt");
    s.chests.insert(key(b[15]), vec![Some(Stack::new(dirt, ITEMS.stack(dirt))); engine::items::CHEST_SLOTS]);
    wait(&mut s, 2.0);
    let all: HashMap<Block, Does> = s.look_over(b[0].body).into_iter().collect();
    let planks = engine::recipes::RECIPES.assembly["chute"][0].inputs().next().unwrap().0;
    let rubble = Waits(Why::Full, crate::drills::mined(BLOCKS.id("stone")).0);
    let want = [
        (1, Works),
        (2, Waits(Why::Full, item("iron ingot"))),
        (3, Waits(Why::NoInput, 0)),
        (4, Waits(Why::NoRecipe, 0)),
        (5, Waits(Why::NoInput, planks)),
        (6, Waits(Why::Full, item("copper ingot"))),
        (7, Waits(Why::NoPower, 0)),
        (8, Waits(Why::NoPower, 0)),
        (9, Waits(Why::NoFuel, 0)),
        (10, Waits(Why::NotLit, 0)),
        (14, rubble),
        (17, Waits(Why::Done, 0)),
        (18, Waits(Why::Cold, 0)),
        (19, Waits(Why::NoShaft, 0)),
        (20, Waits(Why::Hot, 0)),
        (21, Works),
        (22, Waits(Why::NoPower, 0)),
    ];
    for (k, does) in want {
        assert_eq!(all.get(&b[k]), Some(&does), "{} at {k}", on[k].3);
    }
    // (no shaft and no wire near it, nothing in it: it is on no list at all until something is; a campfire never is)
    for k in [0, 12, 13, 15] {
        assert!(!all.contains_key(&b[k]), "{} is no machine of the list", on[k].3);
    }
    drain(&l[0]);
    l[0].send(ToServer::Factory { open: true, body: None, item: None });
    s.tick();
    let o = told(&l[0]).expect("told at once");
    assert!(engine::net::fits(&s.world, &ToClient::Factory(o.clone())), "{o:?}");
    assert_eq!((o.working, o.machines as usize, o.body, o.spots.len()), (2, all.len(), b[0].body, all.len() - 2), "{o:?}");
    let row = o.stuck.iter().find(|r| r.why == Why::NoPower).unwrap();
    assert_eq!((row.n, row.machine), (3, 0), "one row for every kind: {row:?}");
    assert!([b[7], b[8], b[22]].contains(&row.at));
    assert_eq!(o.stuck.iter().map(|r| r.n).sum::<u32>() + o.working, o.machines);
    assert_eq!(o.stuck[0].n, o.stuck.iter().map(|r| r.n).max().unwrap(), "the most first");
}

/// What a furnace takes and gives is counted a minute, the player is told once a second while the overview is open and not after, and a machine
/// that only just ran dry is no trouble yet.
#[test]
fn the_overview_counts_a_minute_and_stops_when_closed() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "electric furnace")]);
    s.furnaces.insert(key(b[1]), holding(&[(IN, "bog iron", 2)]));
    let ingots = |s: &Server| s.furnaces.get(&key(b[1])).and_then(|f| f.slots[OUT]).map_or(0, |o| o.n);
    let mut secs = 0;
    while ingots(&s) < 2 {
        wait(&mut s, 1.0);
        secs += 1;
        assert!(secs < 200, "it smelts");
    }
    wait(&mut s, 1.0);
    assert_eq!(s.look_over(b[1].body), vec![(b[1], Works)], "dry for a second");
    wait(&mut s, 12.0);
    assert_eq!(s.look_over(b[1].body)[0].1, Waits(Why::NoInput, 0), "dry for longer");
    drain(&l[0]);
    wait(&mut s, 2.0);
    assert!(told(&l[0]).is_none(), "nobody asked");
    l[0].send(ToServer::Factory { open: true, body: None, item: None });
    wait(&mut s, 3.0);
    let got = drain(&l[0]).into_iter().filter_map(|m| if let ToClient::Factory(o) = m { Some(o) } else { None }).collect::<Vec<_>>();
    assert!((3..=5).contains(&got.len()), "once a second: {}", got.len());
    let r = got.last().unwrap().rates.clone();
    let of = |n: &str| r.iter().find(|r| r.item == item(n)).copied().unwrap_or_else(|| panic!("{n}: {r:?}"));
    let (iron, ore) = (of("iron ingot"), of("bog iron"));
    assert!(iron.made > 0.0 && iron.used == 0.0 && ore.used > 0.0 && ore.made == 0.0, "{r:?}");
    assert!((iron.made / ore.used - 1.0).abs() < 1e-3, "one for one: {r:?}");
    l[0].send(ToServer::Factory { open: false, body: None, item: None });
    s.tick();
    drain(&l[0]);
    wait(&mut s, 3.0);
    assert!(told(&l[0]).is_none(), "closed");
}

/// An item's graph is told while it is asked for, and what was ever made goes on after a save, in the list though nothing makes it now.
#[test]
fn what_was_made_is_kept_with_the_world() {
    let (mut s, l) = server_with(1);
    let iron = item("iron ingot");
    let at = key(machines_at(&mut s, &l[0], &[(0, 0, 0, "electric furnace")])[0]);
    for _ in 0..4 {
        s.factory.note(s.tick, at, &[(iron, 500)]);
        wait(&mut s, 5.0);
    }
    s.factory.note(s.tick, at, &[(iron, 7)]);
    let save = crate::save::Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    drop((s, l));
    let (tx, rx) = channel();
    let mut s = Server::from_save(save, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    l.send(ToServer::Factory { open: true, body: Some(at.0), item: Some(iron) });
    wait(&mut s, 1.5);
    let o = told(&l).expect("told");
    assert!(o.rates.iter().any(|r| r.item == iron), "{:?}", o.rates);
    let g = o.graph.expect("its graph");
    assert_eq!((g.item, g.ever), (iron, (2007, 0)), "what was made just before the save too");
}

/// What the overview costs with 10,000 machines: a second's look at them all, against one tick of the machines' own work, and the count.
#[test]
#[ignore = "a measurement"]
fn ten_thousand_machines_cost() {
    use std::time::Instant;
    let (mut s, l) = server_with(1);
    let names = ["electric furnace", "assembler", "arc furnace", "electric furnace"];
    let cells: Vec<(i32, i32, i32, &str)> = (0..10_000).map(|k| (k % 50, k / 50 % 50, k / 2500, names[(k % 4) as usize])).collect();
    let b = machines_at(&mut s, &l[0], &cells);
    for (k, at) in b.iter().enumerate() {
        let f = match k % 4 {
            0 => holding(&[(IN, "bog iron", 60)]),
            1 => Furnace { choice: Some("chute".into()), ..Default::default() },
            _ => continue,
        };
        s.furnaces.insert(key(*at), f);
    }
    wait(&mut s, 1.0);
    let us = |n: u32, mut f: Box<dyn FnMut() + '_>| {
        let t = Instant::now();
        (0..n).for_each(|_| f());
        t.elapsed().as_secs_f64() * 1e6 / n as f64
    };
    let work = us(20, Box::new(|| s.furnaces()));
    let look = us(20, Box::new(|| assert_eq!(s.look_over(b[0].body).len(), 10_000)));
    l[0].send(ToServer::Factory { open: true, body: None, item: None });
    s.tick();
    s.tick = s.tick.next_multiple_of(20) + 20;
    let all = us(20, Box::new(|| s.factory()));
    let mut f = crate::factory::Factory::default();
    let iron = item("iron ingot");
    let note = us(1_000_000, Box::new(|| f.note(1, key(b[3]), &[(iron, 1), (iron + 1, -1)])));
    println!("10,000 machines: a tick of their work {work:.0} us; the look {look:.0} us, with the message {all:.0} us, once a second while open; a make counted {note:.3} us");
}
