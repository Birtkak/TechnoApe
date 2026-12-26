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

/// A belt, which the overview leaves out, says what it needs where it lies still: a cable, more power, a tunnel's other end. One that runs says nothing.
#[test]
fn a_still_belt_says_that_it_needs_power() {
    let (mut s, l) = server_with(1);
    let on = [
        (0, 0, 0, "conveyor"),
        (1, 0, 0, "conveyor"),
        (4, 0, 0, "conveyor"),
        (4, 1, 0, "electric flywheel"),
        (8, 0, 0, "sorter"),
        (12, 0, 0, "belt tunnel"),
        // (a fast one by a flywheel; a tunnel with both its ends and no power)
        (16, 0, 0, "fast conveyor"),
        (16, 1, 0, "electric flywheel"),
        (0, 4, 0, "belt tunnel"),
        (4, 4, 0, "belt tunnel out"),
    ];
    let b = machines_at(&mut s, &l[0], &on);
    wait(&mut s, 2.0);
    assert_eq!([6, 8, 9].map(|k| s.stands_still(b[k]).map(|w| w.0)), [None, Some(Why::NoPower), Some(Why::NoPower)]);
    let why = |s: &Server| [0, 1, 2, 4, 5].map(|k| s.stands_still(b[k]).map(|w| w.0));
    assert_eq!(why(&s), [Some(Why::NoPower), Some(Why::NoPower), None, Some(Why::NoPower), Some(Why::NoEnd)]);
    assert!(engine::belt::speed(&s.world, b[2]).is_some_and(|v| v > 0.0), "the one by the flywheel runs");
    // on a part of its power: at four fifths it runs at half pace, and says so
    for (share, says) in [(0.95, None), (0.8, Some(Why::Slow)), (0.3, Some(Why::Slow)), (0.1, Some(Why::Slow))] {
        let slow = engine::belt::level(share, 0, false);
        s.world.turning.insert(b[2], slow);
        assert_eq!(s.stands_still(b[2]).map(|w| w.0), says, "on {share} of its power");
        let fast = engine::belt::level(share, 0, true);
        s.world.turning.insert(b[6], fast);
        assert_eq!(s.stands_still(b[6]).map(|w| w.0), says, "a fast one on {share} of its power");
    }
}

/// A machine on a shaft no engine is on asks for one; joined to a boiler without steam it sends to the boiler. Once the shaft turns neither is said.
#[test]
fn a_joined_machine_asks_for_steam_and_not_for_a_shaft() {
    let (mut s, l) = server_with(1);
    // (a line that is joined, one whose shaft lies across, a gap; a dynamo with a cold boiler)
    let on = [
        (0, 0, 0, "portable boiler"),
        (1, 0, 0, "wooden shaft"),
        (2, 0, 0, "trip hammer"),
        (6, 0, 0, "portable boiler"),
        (7, 0, 0, "wooden shaft 1"),
        (8, 0, 0, "trip hammer"),
        (0, 4, 0, "portable boiler"),
        (2, 4, 0, "trip hammer"),
        (6, 4, 0, "portable boiler"),
        (7, 4, 0, "dynamo"),
    ];
    let b = machines_at(&mut s, &l[0], &on);
    turn_with(&mut s, &b);
    for k in [2, 5, 7] {
        s.furnaces.insert(key(b[k]), holding(&[(IN, "iron ingot", 5)]));
    }
    // (the network is reckoned once a second)
    wait(&mut s, 2.0);
    let why = |s: &Server| [2, 5, 7, 9].map(|k| s.stands_still(b[k]).map(|w| w.0));
    assert_eq!(why(&s), [Some(Why::NoSteam), Some(Why::NoShaft), Some(Why::NoShaft), Some(Why::NoSteam)]);
    // lit: until steam is up its machines still wait for it
    for k in [0, 8] {
        s.furnaces.insert(key(b[k]), Furnace { burn: 100.0, flame: 600.0, heat: 20.0, ..holding(&[(IN, "water bucket", 1), (FUEL, "log", 5)]) });
    }
    wait(&mut s, 0.5);
    assert_eq!(why(&s), [Some(Why::NoSteam), Some(Why::NoShaft), Some(Why::NoShaft), Some(Why::NoSteam)]);
    for k in [0, 8] {
        s.furnaces.insert(key(b[k]), Furnace { burn: 100.0, flame: 600.0, heat: 400.0, ..holding(&[(IN, "water bucket", 1), (FUEL, "log", 5)]) });
    }
    wait(&mut s, 2.0);
    assert_eq!(why(&s), [None, Some(Why::NoShaft), Some(Why::NoShaft), None]);
}

/// One boiler with more on its shaft than it can turn: they say so. A line that a motor or a mill turns lacks nothing when it rests.
#[test]
fn a_shaft_with_too_much_on_it_says_so() {
    let (mut s, l) = server_with(1);
    let mut on = vec![(0, 0, 0, "portable boiler")];
    on.extend((1..7).map(|i| (i, 0, 0, "trip hammer")));
    on.extend([(0, 4, 0, "electric motor"), (1, 4, 0, "bellows"), (5, 4, 0, "windmill bearing"), (6, 4, 0, "bellows")]);
    let b = machines_at(&mut s, &l[0], &on);
    turn_with(&mut s, &b);
    for k in 1..7 {
        s.furnaces.insert(key(b[k]), holding(&[(IN, "iron ingot", 5)]));
    }
    s.furnaces.insert(key(b[0]), Furnace { burn: 100.0, flame: 600.0, heat: 400.0, ..holding(&[(IN, "water bucket", 1), (FUEL, "log", 5)]) });
    wait(&mut s, 3.0);
    let why: Vec<_> = b[1..].iter().map(|b| s.stands_still(*b).map(|w| w.0)).collect();
    assert_eq!(why[..6], [Some(Why::Heavy); 6]);
    assert!(s.shafts.led(&s.world, b[8]), "the bellows are on the motor's line");
    assert_eq!([why[7], why[9]], [None, None], "at rest");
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
    // (the pump stands on dry land, where no engine would help it)
    assert_eq!(why, [Some(Why::NoBeam), None, Some(Why::NoField), Some(Why::NoTurn), Some(Why::NoIntake)]);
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
    put(&mut s, 0, holding(&[(IN, "hematite rubble", 5)]));
    assert_eq!(says(&s, 0).as_deref(), Some("Needs fuel"));
    put(&mut s, 0, holding(&[(IN, "hematite rubble", 5), (FUEL, "log", 5)]));
    assert_eq!(says(&s, 0).as_deref(), Some("Needs a hotter fire: burn charcoal"));
    put(&mut s, 0, holding(&[(IN, "hematite rubble", 5), (FUEL, "charcoal", 5)]));
    assert_eq!(says(&s, 0).as_deref(), Some("Needs ignition: use a bow drill on it"));
    // (a log still burns: the charcoal under it comes next)
    put(&mut s, 0, Furnace { burn: 100.0, flame: 1150.0, heat: 900.0, ..holding(&[(IN, "hematite rubble", 5), (FUEL, "charcoal", 5)]) });
    assert_eq!(says(&s, 0), None);
    put(&mut s, 0, holding(&[(IN, "iron pebble", 1), (FUEL, "charcoal", 5)]));
    assert_eq!(says(&s, 0).as_deref(), Some("Needs more iron pebble"));
    // (a try at steel, copper with no crucible, coke among the iron: what to do, as the window says it)
    put(&mut s, 0, holding(&[(IN, "iron ingot", 5), (FUEL, "charcoal", 5)]));
    assert_eq!(says(&s, 0).as_deref(), Some("Needs a hotter fire: put this in a blast furnace"));
    put(&mut s, 1, holding(&[(IN, "malachite rubble", 5), (FUEL, "log", 5)]));
    assert_eq!(says(&s, 1).as_deref(), Some("Needs a crucible: a campfire has a slot for one"));
    put(&mut s, 1, holding(&[(IN, "coal lump", 5)]));
    assert_eq!(says(&s, 1).as_deref(), Some("Needs coal lump moved to its fuel slot"));
    let mut cast = holding(&[(IN, "copper ingot", 2), (FUEL, "log", 5)]);
    cast.slots[engine::furnace::CRUCIBLE] = Some(Stack::new(item("crucible"), 1));
    put(&mut s, 1, cast);
    assert_eq!(says(&s, 1).as_deref(), Some("Needs a mould to cast this in"));
    put(&mut s, 0, Furnace { burn: 100.0, flame: 1300.0, heat: 1300.0, ..holding(&[(IN, "hematite rubble", 5), (FUEL, "charcoal", 5)]) });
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
    put(1, holding(&[(IN, "hematite rubble", 60)]));
    put(2, holding(&[(IN, "hematite rubble", 5), (OUT, "iron ingot", stack)]));
    // (another thing's metal in the way out)
    put(6, holding(&[(IN, "hematite rubble", 5), (OUT, "copper ingot", 1)]));
    put(5, Furnace { choice: Some("chute".into()), ..Default::default() });
    put(7, holding(&[(IN, "hematite rubble", 5)]));
    put(8, holding(&[(IN, "hematite rubble", 5)]));
    put(9, holding(&[(IN, "hematite rubble", 5)]));
    put(10, holding(&[(IN, "hematite rubble", 5), (FUEL, "charcoal", 5)]));
    // (coal is too cold for iron too: charcoal laid by would take the fire over)
    put(18, Furnace { burn: 100.0, flame: 600.0, heat: 600.0, ..holding(&[(IN, "hematite rubble", 5), (FUEL, "coal lump", 5)]) });
    put(19, holding(&[(IN, "chalcopyrite rubble", 6)]));
    put(20, holding(&[(IN, "hematite rubble", 60)]));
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
    assert_eq!(o.stuck[0].n, o.stuck.iter().filter(|r| !r.why.rests()).map(|r| r.n).max().unwrap(), "the most first");
}

/// What a furnace takes and gives is counted a minute, the player is told once a second while the overview is open and not after, and a machine
/// that only just ran dry is no trouble yet.
#[test]
fn the_overview_counts_a_minute_and_stops_when_closed() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "electric furnace")]);
    s.furnaces.insert(key(b[1]), holding(&[(IN, "hematite rubble", 2)]));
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
    assert_eq!(s.look_over(b[1].body)[0].1, Waits(Why::NoInput, item("hematite rubble")), "dry for longer");
    drain(&l[0]);
    wait(&mut s, 2.0);
    assert!(told(&l[0]).is_none(), "nobody asked");
    l[0].send(ToServer::Factory { open: true, body: None, item: None });
    wait(&mut s, 3.0);
    let got = drain(&l[0]).into_iter().filter_map(|m| if let ToClient::Factory(o) = m { Some(o) } else { None }).collect::<Vec<_>>();
    assert!((3..=5).contains(&got.len()), "once a second: {}", got.len());
    let r = got.last().unwrap().rates.clone();
    let of = |n: &str| r.iter().find(|r| r.item == item(n)).copied().unwrap_or_else(|| panic!("{n}: {r:?}"));
    let (iron, ore) = (of("iron ingot"), of("hematite rubble"));
    assert!(iron.made > 0.0 && iron.used == 0.0 && ore.used > 0.0 && ore.made == 0.0, "{r:?}");
    assert!((iron.made / ore.used - 1.0).abs() < 1e-3, "one for one: {r:?}");
    l[0].send(ToServer::Factory { open: false, body: None, item: None });
    s.tick();
    drain(&l[0]);
    wait(&mut s, 3.0);
    assert!(told(&l[0]).is_none(), "closed");
}

/// An item's page says which kinds of machines make and use it, how much each and where the nearest stands; that only more machines help while all that
/// make it work and another waits for it; and nothing of machines taken away.
#[test]
fn an_items_page_says_who_makes_and_uses_it() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "assembler"), (6, 0, 0, "electric furnace"), (20, 0, 0, "electric furnace"), (6, 4, 0, "arc furnace"), (6, 8, 0, "crusher")]);
    s.furnaces.insert(key(b[1]), Furnace { choice: Some("chute".into()), ..Default::default() });
    wait(&mut s, 1.0);
    let Some(Waits(Why::NoInput, what)) = s.does(b[1]) else { panic!("{:?}", s.does(b[1])) };
    let work = |s: &mut Server, of: &[usize]| {
        for k in of {
            let m = s.world.block(b[*k]);
            s.factory.note(s.tick, key(b[*k]), m, &[(what, [0, -56, 30, 10, 20, 7][*k])]);
        }
    };
    l[0].send(ToServer::Factory { open: true, body: Some(b[0].body), item: Some(what) });
    // (the assembler used it, and waits again)
    work(&mut s, &[1]);
    wait(&mut s, 11.0);
    work(&mut s, &[2, 3, 4]);
    wait(&mut s, 6.0);
    let o = told(&l[0]).unwrap();
    let rate = o.rates.iter().find(|r| r.item == what).unwrap();
    let named: Vec<_> = o.parts.made.iter().map(|p| (p.machine, p.n)).collect();
    assert_eq!(named, [(BLOCKS.id("electric furnace"), 2), (BLOCKS.id("arc furnace"), 1)]);
    assert!((o.parts.made[0].rate - rate.made * 2.0 / 3.0).abs() < 0.01 && o.fits(), "{:?} of {rate:?}", o.parts);
    let far = |k: usize| s.world.block_centre(b[k]).distance(s.clients[0].phys.pos);
    assert_eq!(o.parts.made[0].at, if far(2) < far(3) { b[2] } else { b[3] });
    assert_eq!(o.parts.used.iter().map(|p| (p.machine, p.n, p.at)).collect::<Vec<_>>(), [(BLOCKS.id("assembler"), 1, b[1])]);
    assert!((o.parts.used[0].rate - rate.used).abs() < 0.01 && o.parts.short, "{:?}", o.parts);
    // the plan of a thing they do make: by the kind most of them are, how many there are, and out of what they took; and it comes with the page
    let (iron, ore) = (item("iron ingot"), item("hematite rubble"));
    for k in [2, 3, 4] {
        let m = s.world.block(b[k]);
        s.factory.note(s.tick, key(b[k]), m, &[(ore, -1), (iron, 1)]);
    }
    let plan = s.needs_of(iron, &s.look_over(b[0].body));
    assert_eq!(plan.iter().map(|n| (n.item, n.machine, n.have)).collect::<Vec<_>>(), [(iron, BLOCKS.id("electric furnace"), 2), (ore, 0, 0)]);
    assert_eq!(o.needs[0].item, what);
    // (more than is used: the assembler is only not reached)
    work(&mut s, &[2, 3, 4, 4]);
    wait(&mut s, 6.0);
    assert!(!told(&l[0]).unwrap().parts.short);
    // the furnaces stand: more of them would stand too
    work(&mut s, &[1, 1]);
    wait(&mut s, 10.0);
    assert!(!told(&l[0]).unwrap().parts.short);
    s.world.set_block(b[4], engine::blocks::AIR);
    wait(&mut s, 1.5);
    assert_eq!(told(&l[0]).unwrap().parts.made.len(), 1);
    // later, nobody
    s.tick += 700 * TICK_HZ as u64;
    wait(&mut s, 6.0);
    assert!(told(&l[0]).unwrap().parts.made.is_empty());
}

/// What to mend first stands on top: a drill that ran dry holds up the furnaces that worked its ore and the assembler behind them, a generator out of fuel
/// the machines on its own network; and all of it is known after a load too, though nothing works any more.
#[test]
fn what_holds_the_others_up_comes_first() {
    let (mut s, l) = server_with(1);
    let on = [
        // a line with power but for its ore: 1 to 3 smelt, 4 builds
        (0, 0, 0, "electric flywheel"),
        (1, 0, 0, "electric furnace"),
        (2, 0, 0, "electric furnace"),
        (3, 0, 0, "electric furnace"),
        (4, 0, 0, "assembler"),
        (0, 1, 0, "mining drill 2"),
        // a network with no other power (7, 8), and a machine on none
        (0, 9, 0, "diesel generator"),
        (1, 9, 0, "electric furnace"),
        (2, 9, 0, "electric furnace"),
        (9, 9, 0, "electric furnace"),
    ];
    let b = machines_at(&mut s, &l[0], &on);
    let (ore, copper) = (item("hematite rubble"), item("copper ingot"));
    s.furnaces.insert(key(b[4]), Furnace { choice: Some("chute".into()), ..Default::default() });
    for k in [7, 8, 9] {
        s.furnaces.insert(key(b[k]), holding(&[(IN, "hematite rubble", 5)]));
    }
    let planks = engine::recipes::RECIPES.assembly["chute"][0].inputs().next().unwrap().0;
    let note = |s: &mut Server, k: usize, moved: &[(u16, i64)]| {
        let m = s.world.block(b[k]);
        s.factory.note(s.tick, key(b[k]), m, moved);
    };
    note(&mut s, 5, &[(ore, 2)]);
    for k in 1..4 {
        note(&mut s, k, &[(ore, -2), (planks, 1)]);
    }
    let look = |s: &mut Server, l: &Link<ToServer, ToClient>| {
        l.send(ToServer::Factory { open: true, body: Some(b[0].body), item: None });
        wait(s, 12.0);
        let o = told(l).expect("told");
        assert!(o.fits());
        o.stuck.iter().map(|r| (r.why, r.item, r.n, r.holds, r.held)).collect::<Vec<_>>()
    };
    let want = [(Why::Done, 0, 1, 4, false), (Why::NoPower, 0, 3, 0, false), (Why::NoFuel, 0, 1, 2, false), (Why::NoInput, ore, 3, 1, true), (Why::NoInput, planks, 1, 0, true)];
    assert_eq!(look(&mut s, &l[0]), want);
    // (a machine of another kind where the drill stood knows nothing of its ore; what is only full of copper is told last)
    let save = crate::save::Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    drop((s, l));
    let (tx, rx) = channel();
    let mut s = Server::from_save(save, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    assert_eq!(look(&mut s, &l), want, "after a load");
    s.furnaces.insert(key(b[2]), holding(&[(IN, "hematite rubble", 5), (OUT, "copper ingot", 1)]));
    s.world.set_block(b[5], BLOCKS.id("crusher"));
    let now = look(&mut s, &l);
    assert!(now.contains(&(Why::Full, copper, 1, 1, false)), "it made what the assembler waits for: {now:?}");
    assert!(now.contains(&(Why::NoInput, ore, 2, 1, false)), "{now:?}");
}

/// The rows of what stands still on `body`, in the order they are told: why, how many, how many wait on them, and whether they wait.
fn rows(s: &Server, body: u16) -> Vec<(Why, u32, u32, bool)> {
    let mut r = crate::causes::Rows::default();
    for (at, does) in s.look_over(body) {
        let m = s.world.block(at);
        let Waits(why, item) = does else {
            r.works(at, m);
            continue;
        };
        let k = r.rows.iter().position(|x: &engine::factory::Stuck| (x.why, x.item, x.machine) == (why, item, if why.shared() { 0 } else { m })).unwrap_or_else(|| {
            r.rows.push(engine::factory::Stuck { machine: if why.shared() { 0 } else { m }, why, item, n: 0, at, holds: 0, held: false });
            r.rows.len() - 1
        });
        r.rows[k].n += 1;
        r.stands(k, at, m);
    }
    s.causes(r).iter().map(|x| (x.why, x.n, x.holds, x.held)).collect()
}

/// A dry coal drill is what leaves a base dark, by way of the generator that burnt its coal, not one of the drills when most of them still work; a generator
/// has only its own network; and its fuel is no work's input.
#[test]
fn a_dry_drill_is_followed_through_the_generator() {
    let (mut s, l) = server_with(1);
    let on = [
        (0, 0, 0, "diesel generator"),
        (1, 0, 0, "electric furnace"),
        (2, 0, 0, "electric furnace"),
        (0, 6, 0, "fusion reactor"),
        (1, 6, 0, "electric furnace"),
        (0, 9, 0, "mining drill 2"),
    ];
    let b = machines_at(&mut s, &l[0], &on);
    let fuel = item("coal lump");
    for k in [1, 2, 4] {
        s.furnaces.insert(key(b[k]), holding(&[(IN, "hematite rubble", 5)]));
    }
    s.factory.note(1, key(b[5]), s.world.block(b[5]), &[(fuel, 1)]);
    s.factory.burnt(key(b[0]), s.world.block(b[0]), fuel);
    wait(&mut s, 12.0);
    let got = rows(&s, b[0].body);
    assert_eq!(got, [(Why::Done, 1, 3, false), (Why::NoFuel, 1, 1, false), (Why::NoPower, 3, 0, true), (Why::NoFuel, 1, 2, true)], "{:?}", s.look_over(b[0].body));
    // (what a fire burnt in the step its work was done is not what it worked)
    let bloomery = BLOCKS.id("bloomery");
    s.factory.burnt(key(b[5]), bloomery, item("charcoal"));
    s.factory.note(2, key(b[5]), bloomery, &[(item("charcoal"), -1), (item("hematite rubble"), -2), (item("iron ingot"), 1)]);
    let last = s.factory.last(key(b[5]), bloomery).unwrap().clone();
    assert_eq!((last.made.clone(), last.used.clone(), last.fuel), (vec![item("iron ingot")], vec![item("hematite rubble")], item("charcoal")));
    // (items a newer game names otherwise, or no more)
    let mut l = last.clone();
    assert!(l.check(|i| (i != item("hematite rubble")).then_some(i + 1)) && l.made == [item("iron ingot") + 1] && l.used.is_empty());
    assert!(!l.check(|_| None), "nothing left of it");
}

/// A steel boiler out of fuel is why the machines on its generator's wire have no power.
#[test]
fn a_cold_boiler_holds_up_what_its_generator_fed() {
    let (mut s, heart, end) = super::machines::fed_by_boiler();
    s.world.set_block(end, BLOCKS.id("electric furnace"));
    s.note_power(&[(end, BLOCKS.id("electric furnace"))]);
    s.furnaces.insert(key(end), holding(&[(IN, "hematite rubble", 5)]));
    let f = s.furnaces.get_mut(&key(heart)).unwrap();
    (f.slots[FUEL], f.burn) = (None, 0.0);
    wait(&mut s, 120.0);
    let got = rows(&s, heart.body);
    let boiler = got.iter().find(|r| r.0 == Why::NoFuel).unwrap_or_else(|| panic!("{got:?}"));
    assert!(boiler.2 >= 1 && got[0] == *boiler, "{got:?}");
}

/// An item's graph is told while it is asked for, and what was ever made goes on after a save, in the list though nothing makes it now.
#[test]
fn what_was_made_is_kept_with_the_world() {
    let (mut s, l) = server_with(1);
    let iron = item("iron ingot");
    let at = key(machines_at(&mut s, &l[0], &[(0, 0, 0, "electric furnace")])[0]);
    for _ in 0..4 {
        s.factory.note(s.tick, at, BLOCKS.id("electric furnace"), &[(iron, 500)]);
        wait(&mut s, 5.0);
    }
    s.factory.note(s.tick, at, BLOCKS.id("electric furnace"), &[(iron, 7)]);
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

/// Everyone hears it when the machines have made 1,000 things, and ten times that, once each: not again after a load, and what they use is no part of it.
#[test]
fn a_thousand_things_made_are_told_once() {
    let (mut s, l) = server_with(2);
    let at = key(machines_at(&mut s, &l[0], &[(0, 0, 0, "electric furnace")])[0]);
    let furnace = BLOCKS.id("electric furnace");
    let heard = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Notice(n) = m { (n.about == "made").then_some(n.title) } else { None }).collect::<Vec<_>>();
    let made = |s: &mut Server, n: i64| {
        s.factory.note(s.tick, at, furnace, &[(item("iron ingot"), n), (item("hematite rubble"), -5000)]);
        wait(s, 5.0);
    };
    made(&mut s, 999);
    assert!(heard(&l[0]).is_empty());
    made(&mut s, 1);
    assert_eq!([heard(&l[0]), heard(&l[1])], [["1 000 things made and dug"], ["1 000 things made and dug"]]);
    made(&mut s, 8_999);
    assert!(heard(&l[0]).is_empty());
    let save = crate::save::Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    drop((s, l));
    let (tx, rx) = channel();
    let mut s = Server::from_save(save, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    wait(&mut s, 6.0);
    assert!(heard(&l).is_empty(), "not again after a load");
    // (passed while nobody is there: who comes next hears it)
    drop(l);
    wait(&mut s, 1.0);
    assert!(s.clients.is_empty());
    made(&mut s, 1);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    wait(&mut s, 5.0);
    assert_eq!(heard(&l), ["10 000 things made and dug"]);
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
            0 => holding(&[(IN, "hematite rubble", 60)]),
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
    let page = item("iron ingot");
    for k in (0..10_000).step_by(2) {
        s.factory.note(s.tick, key(b[k]), s.world.block(b[k]), &[(page, 1), (page + 1, -1)]);
    }
    l[0].send(ToServer::Factory { open: true, body: None, item: Some(page) });
    s.tick();
    s.tick = s.tick.next_multiple_of(20) + 20;
    let of_item = us(20, Box::new(|| s.factory()));
    let mut f = crate::factory::Factory::default();
    let iron = item("iron ingot");
    let m = s.world.block(b[3]);
    let note = us(1_000_000, Box::new(|| f.note(1, key(b[3]), m, &[(iron, 1), (iron + 1, -1)])));
    println!("10,000 machines: a tick of their work {work:.0} us; the look {look:.0} us, with the message {all:.0} us, on an item's page {of_item:.0} us, once a second while open; a make counted {note:.3} us");
}

/// Every machine that needs power, set down with no cable, says so when it is looked at; one on a live network does not, and one on a dead network does.
#[test]
fn what_no_cable_reaches_says_so() {
    let names = ["electric lamp", "floodlight", "screen", "lift", "fridge", "compute box", "charging bench", "sorter", "conveyor", "electric motor", "rover charger", "bucket elevator"];
    let mut on: Vec<(i32, i32, i32, &str)> = Vec::new();
    // (three rows: alone; beside a charged flywheel; beside an empty battery)
    for (k, n) in names.iter().enumerate() {
        let x = k as i32 * 4;
        // (a lift's shaft goes down through the air under it)
        on.extend([(x, 0, -1, "stone"), (x, 8, -1, "stone"), (x, 16, -1, "stone")]);
        on.extend([(x, 0, 0, *n), (x, 8, 0, *n), (x + 1, 8, 0, "electric flywheel"), (x, 16, 0, *n), (x + 1, 16, 0, "lead-acid battery")]);
    }
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &on);
    wait(&mut s, 2.0);
    for (k, n) in names.iter().enumerate() {
        let why = |j: usize| s.stands_still(b[k * 8 + 3 + j]).map(|w| w.0);
        assert_eq!(why(0), Some(Why::NoPower), "{n} alone");
        assert_eq!(why(1), None, "{n} with power");
        // (those that ask only while there is work for them have nothing to say)
        let always = !["charging bench", "electric motor", "rover charger", "bucket elevator"].contains(n);
        assert_eq!(why(3), always.then_some(Why::NoPower), "{n} on an empty battery");
        assert!(engine::factory::asks(s.world.block(b[k * 8 + 3])), "{n} is asked after");
    }
}

/// A screen on a network a little short of power asks for more of it, not for a cable, and a fridge that liquid nitrogen keeps cold for nothing.
#[test]
fn a_screen_short_of_power_asks_for_more_and_a_cold_fridge_for_none() {
    let (mut s, l) = server_with(1);
    // (8000 W of heaters, 50 W of screen and 30 W of box on what one battery gives)
    let mut on = vec![(0, 0, 0, "lead-acid battery"), (0, 1, 0, "screen"), (0, -1, 0, "compute box"), (9, 0, 0, "fridge")];
    on.extend((1..5).map(|x| (x, 0, 0, "electric heater")));
    let b = machines_at(&mut s, &l[0], &on);
    s.restore_charges(&[(b[0], 1.0e6)]);
    let cold = Stack { payload: engine::items::bucket_payload(engine::fluids::FLUIDS.now().kind("liquid nitrogen").unwrap(), engine::liquid::U, -196.0), ..Stack::new(item("bucket"), 1) };
    s.chests.insert(key(b[3]), vec![Some(cold)]);
    wait(&mut s, 2.0);
    let why = |k: usize| s.stands_still(b[k]).map(|w| w.0);
    assert_eq!([why(1), why(2), why(3)], [Some(Why::Slow), Some(Why::Slow), None]);
}
