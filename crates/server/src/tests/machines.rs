//! The first machines (ADR 0374): a water wheel turns a shaft that drives a crusher, and
//! chutes carry ore from a chest through the crusher and a crucible's fire into another chest, no hand touching it.
use super::*;
use engine::furnace::{Furnace, CRUCIBLE, FUEL, IN, OUT};

/// The line, stacked on land: a chest of `ore` chalcopyrite rubble, a chute, the crusher (a shaft along +i, a wheel
/// past it), a chute, a campfire with a crucible, charcoal and hot embers, a chute, a chest at the bottom. Each wheel
/// is given `stream` (speed, depth). Returns the top chest, crusher, wheel, campfire and bottom chest.
fn line(s: &mut Server, ore: u16, stream: (f64, f64)) -> (Block, Block, Block, Block, Block) {
    let (_, air) = on_land(s);
    let at = |di: i32, dz: i32| Block { pos: air.pos + glam::IVec3::new(di, 0, dz), ..air };
    let (bottom, fire, crusher, top) = (at(0, 0), at(0, 2), at(0, 4), at(0, 6));
    let (shaft, wheel) = (at(1, 4), at(2, 4));
    let edits = [
        (bottom, BLOCKS.id("chest")),
        (at(0, 1), BLOCKS.id("chute")),
        (fire, BLOCKS.id("campfire")),
        (at(0, 3), BLOCKS.id("chute")),
        (crusher, BLOCKS.id("crusher")),
        (at(0, 5), BLOCKS.id("chute")),
        (top, BLOCKS.id("chest")),
        // (turn 0 runs along the grid's +i, `edit::TURNS`)
        (shaft, BLOCKS.id("wooden shaft")),
        (wheel, BLOCKS.id("water wheel")),
    ];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    s.note_chutes(&edits);
    s.shafts.stream = Some(stream);
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut chest = vec![None; items::CHEST_SLOTS];
    chest[0] = Some(Stack::new(id("chalcopyrite rubble"), ore));
    s.chests.insert(key(top), chest);
    let mut f = Furnace { heat: 1100.0, ..Default::default() };
    f.slots[CRUCIBLE] = Some(Stack::new(id("crucible"), 1));
    f.slots[FUEL] = Some(Stack::new(id("charcoal"), 32));
    s.furnaces.insert(key(fire), f);
    (top, crusher, wheel, fire, bottom)
}

fn count(slots: &[Slot], item: &str) -> u32 {
    let id = ITEMS.named(item).unwrap();
    slots.iter().flatten().filter(|s| s.item == id).map(|s| s.n as u32).sum()
}

/// A wheel in a brisk stream spins the line up; the three rubble blocks go down the chutes, are crushed into four
/// sacks and each sack melted into an ingot, which comes down into the bottom chest: a third more copper than the
/// rubble gave by hand (ADR 0415). The shaft's work balances, and every player is told the wheel turns.
#[test]
fn a_wheel_driven_line_turns_ore_into_ingots_untouched() {
    let (mut s, links) = server_with(1);
    let (top, crusher, wheel, fire, bottom) = line(&mut s, 3, engine::shaft::stream(2.0, 0.002));
    wait(&mut s, 2.0);
    assert!(s.shaft_speed(wheel) > 0.1 && s.shaft_speed(crusher) == s.shaft_speed(wheel), "turning {}", s.shaft_speed(wheel));
    let told = drain(&links[0]).into_iter().any(|m| matches!(&m, ToClient::Turning(v) if [wheel, crusher].iter().all(|b| v.iter().any(|t| t.0 == *b && t.1 > 0))));
    assert!(told, "the turning parts told");
    wait(&mut s, 120.0);
    let got = s.chests.get(&key(bottom)).cloned().unwrap_or_default();
    assert_eq!(count(&got, "copper ingot"), 4, "{got:?}; the fire {:?}", s.furnaces.get(&key(fire)));
    assert_eq!(count(&s.chests.get(&key(top)).cloned().unwrap_or_default(), "chalcopyrite rubble"), 0);
    let f = s.furnaces.get(&key(fire)).cloned().unwrap_or_default();
    assert!(f.slots[OUT].is_none() && s.furnaces.get(&key(crusher)).is_none_or(|c| c.slots.iter().all(Option::is_none)), "nothing left on the way");
    let l = s.shaft_ledger();
    assert!(l.put > 0.0 && (l.put - l.used - l.friction - l.spin).abs() < 1e-6 * l.put, "{l:?}");
}

/// The same line with still water under the wheel: nothing turns, the ore the chute brought waits in the crusher
/// uncrushed, and nothing reaches the fire.
#[test]
fn a_line_with_no_stream_crushes_nothing() {
    let (mut s, _l) = server_with(0);
    let (_, crusher, wheel, fire, _) = line(&mut s, 3, (0.0, 0.0));
    wait(&mut s, 20.0);
    assert_eq!(s.shaft_speed(wheel), 0.0);
    let c = s.furnaces.get(&key(crusher)).cloned().unwrap_or_default();
    assert!(count(&c.slots, "chalcopyrite rubble") > 0 && count(&c.slots, "crushed chalcopyrite") == 0, "{c:?}");
    assert_eq!(count(&s.furnaces.get(&key(fire)).cloned().unwrap_or_default().slots, "copper ingot"), 0);
}

/// A chute gives a fuel to a furnace's fuel slot and anything else to its input, by its rules: charcoal under a
/// chest goes to the campfire's fire, dirt (which no work takes) stays in the chest; none goes into a crusher's fuel.
#[test]
fn a_chute_puts_fuel_in_the_fire_and_refuses_what_a_furnace_cannot_work() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |dz: i32| Block { pos: air.pos + glam::IVec3::new(5, 0, dz), ..air };
    let edits = [(at(0), BLOCKS.id("crusher")), (at(1), BLOCKS.id("chute")), (at(2), BLOCKS.id("chest"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_chutes(&edits);
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut chest = vec![None; items::CHEST_SLOTS];
    (chest[0], chest[1]) = (Some(Stack::new(id("charcoal"), 4)), Some(Stack::new(BLOCKS.id("dirt"), 4)));
    s.chests.insert(key(at(2)), chest.clone());
    wait(&mut s, 3.0);
    assert_eq!(s.chests.get(&key(at(2))), Some(&chest), "a crusher takes neither charcoal nor dirt");
    s.world.set_block(at(0), BLOCKS.id("campfire"));
    wait(&mut s, 3.0);
    let f = s.furnaces.get(&key(at(0))).cloned().unwrap_or_default();
    assert_eq!(f.slots[FUEL], Some(Stack::new(id("charcoal"), 4)), "{f:?}");
    assert_eq!(count(&s.chests[&key(at(2))], "dirt"), 4);
}

/// The portable boiler (ADR 0384): water and logs in it, fire lit, it gets up steam and turns the crusher on its shaft
/// at full rate; the bucket boils away, the empty one lies in Out, its water booked as gone, and the line stands.
#[test]
fn a_portable_boiler_turns_a_crusher_until_its_bucket_is_dry() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |di: i32| Block { pos: air.pos + glam::IVec3::new(di, 0, 4), ..air };
    let (boiler, crusher) = (at(0), at(2));
    assert!(engine::recipes::RECIPES.furnace(BLOCKS.id("portable boiler 1")).is_some(), "turned, it is a boiler too");
    let edits = [(boiler, BLOCKS.id("portable boiler")), (at(1), BLOCKS.id("wooden shaft")), (crusher, BLOCKS.id("crusher"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut c = Furnace::default();
    c.slots[IN] = Some(Stack::new(id("malachite rubble"), 10));
    s.furnaces.insert(key(crusher), c);
    let mut f = Furnace::default();
    // (half a bucket: 5 minutes of steam)
    let half = engine::liquid::U / 2;
    f.slots[IN] = Some(Stack { payload: half as u64, ..Stack::new(id("water bucket"), 1) });
    f.slots[FUEL] = Some(Stack::new(id("log"), 64));
    s.furnaces.insert(key(boiler), f);
    let gone = s.removed;
    wait(&mut s, 5.0);
    assert_eq!(s.shaft_speed(crusher), 0.0, "no fire, no steam");
    let def = engine::recipes::RECIPES.furnace(BLOCKS.id("portable boiler")).unwrap();
    assert!(s.furnaces.get_mut(&key(boiler)).unwrap().kindle(def, &engine::recipes::RECIPES, &mut Vec::new()));
    wait(&mut s, 2.0);
    assert_eq!(s.shaft_speed(crusher), 0.0, "the water does not boil yet");
    wait(&mut s, 120.0);
    assert!(s.shaft_speed(crusher) >= 0.5, "full rate, {}", s.shaft_speed(crusher));
    // three rubble a work: nine of the ten crushed into twelve, one waiting for two more
    assert_eq!(count(&s.furnaces[&key(crusher)].slots, "crushed malachite"), 12);
    // taken out now, the bucket is as empty as it was boiled: one bucket does not run it for ever
    let left = s.furnaces[&key(boiler)].slots[IN].unwrap().payload as i64;
    assert!(left < half * 3 / 4 && left > half / 2 && s.removed - gone == half - left, "{left} units of {half} left, {} gone", s.removed - gone);
    wait(&mut s, 300.0);
    let f = s.furnaces[&key(boiler)].clone();
    assert!(f.slots[IN].is_none() && count(&f.slots, "bucket") == 1, "{f:?}");
    assert_eq!(s.removed - gone, half, "the water left as steam");
    // (ADR 0414: a log's 37 MJ in this 75 kW fire is 8 minutes, so one log boiled the half bucket and burns on a while)
    let logs = count(&f.slots, "log");
    assert_eq!(logs, 63, "{logs} logs left");
    assert_eq!(s.shaft_speed(crusher), 0.0, "dry, it stands");
    burn_out(&mut s, boiler);
    wait(&mut s, 58.0);
    let f = &s.furnaces[&key(boiler)];
    assert!(!f.burning() && count(&f.slots, "log") == logs, "a dry boiler lights no log more: {f:?}");
    let l = s.shaft_ledger();
    assert!(l.put > 0.0 && (l.put - l.used - l.friction - l.spin).abs() < 1e-6 * l.put, "{l:?}");
    // a bucket `/give` made holds no counted water: it boils all the same, and nothing is booked
    let f = s.furnaces.get_mut(&key(boiler)).unwrap();
    (f.heat, f.slots[IN]) = (180.0, Some(Stack::new(id("water bucket"), 1)));
    wait(&mut s, 5.0);
    assert!(s.furnaces[&key(boiler)].slots[IN].is_some_and(|s| s.item == id("water bucket")), "not empty at once");
    assert_eq!(s.removed - gone, half);
}

/// A wheel drives a sawmill round a corner through a gearbox: every wood's log becomes as many
/// planks as by the hand saw, no hand on it. The gearbox dug out, the sawmill stands.
#[test]
fn a_gearbox_drives_a_sawmill_round_a_corner() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |di: i32, dj: i32| Block { pos: air.pos + glam::IVec3::new(di, dj, 4), ..air };
    let (gearbox, saw) = (at(0, 0), at(0, 2));
    let edits = [(at(2, 0), BLOCKS.id("water wheel")), (at(1, 0), BLOCKS.id("wooden shaft")), (gearbox, BLOCKS.id("gearbox")), (at(0, 1), BLOCKS.id("wooden shaft 1")), (saw, BLOCKS.id("sawmill"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    s.shafts.stream = Some(engine::shaft::stream(2.0, 0.002));
    let by_hand = engine::recipes::RECIPES.rows.iter().find(|r| r.name == "planks").unwrap().out.1;
    let air0 = s.atmos_mut(0).expect("Terra has air").gases().mix;
    for log in ["log", "birch log", "oak log", "pine log", "willow log", "palm log", "rubber log"] {
        let mut f = Furnace::default();
        f.slots[IN] = Some(Stack::new(ITEMS.named(log).unwrap(), 2));
        s.furnaces.insert(key(saw), f);
        wait(&mut s, 30.0);
        let f = s.furnaces.get(&key(saw)).cloned().unwrap_or_default();
        assert!(count(&f.slots, "planks") == 2 * by_hand as u32 && f.slots[IN].is_none(), "{log}: {f:?}");
    }
    // sawn, not burnt: a log is a fuel too, and the air has lost no oxygen to it
    assert_eq!(s.atmos_mut(0).expect("Terra has air").gases().mix, air0);
    assert!(s.shaft_speed(saw) > 0.0);
    let dug = [(gearbox, engine::blocks::AIR)];
    s.world.set_block(gearbox, engine::blocks::AIR);
    s.note_shafts(&dug);
    wait(&mut s, 30.0);
    assert!(s.shaft_speed(saw) == 0.0 && s.shaft_speed(at(1, 0)) > 0.0);
}

/// On a turning shaft a trip hammer beats each metal's ingots into as many plates, and a wire drawer pulls a copper plate
/// into two coils of wire, no hand on them (ADR 0399); the wheel gone, what is in stays.
#[test]
fn a_trip_hammer_and_a_wire_drawer_work_metal() {
    let ours = [("trip hammer", "copper ingot", "copper plate", 2), ("trip hammer", "bronze ingot", "bronze plate", 2), ("trip hammer", "iron ingot", "iron plate", 2), ("trip hammer", "iron plate", "iron rivet", 16), ("wire drawer", "copper plate", "copper wire", 4)];
    for (machine, from, to, n) in ours {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let at = |di: i32| Block { pos: air.pos + glam::IVec3::new(di, 0, 4), ..air };
        let edits = [(at(2), BLOCKS.id("water wheel")), (at(1), BLOCKS.id("wooden shaft")), (at(0), BLOCKS.id(machine))];
        for &(b, m) in &edits {
            s.world.set_block(b, m);
        }
        s.note_shafts(&edits);
        s.shafts.stream = Some(engine::shaft::stream(2.0, 0.002));
        let work = |s: &mut Server| {
            let mut f = Furnace::default();
            f.slots[IN] = Some(Stack::new(ITEMS.named(from).unwrap(), 2));
            s.furnaces.insert(key(at(0)), f);
            wait(s, 30.0);
            let f = s.furnaces.get(&key(at(0))).cloned().unwrap_or_default();
            (count(&f.slots, from), count(&f.slots, to))
        };
        assert_eq!(work(&mut s), (0, n), "{machine}: {from}");
        s.world.set_block(at(2), engine::blocks::AIR);
        s.note_shafts(&[(at(2), engine::blocks::AIR)]);
        wait(&mut s, 60.0);
        assert_eq!(work(&mut s), (2, 0), "{machine}: no shaft turning, no {to}");
    }
}

/// A blast furnace (ADR 0399, 0475) on coke with bellows turning beside it passes iron's melting point and makes steel; with the
/// shaft gone its fire falls back to the coke's own heat and it makes none. The bellows take power only while they blow a fire.
#[test]
fn bellows_blow_a_blast_furnace_hot_enough_for_steel() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |di: i32, dj: i32| Block { pos: air.pos + glam::IVec3::new(di, dj, 4), ..air };
    let (furnace, bellows, wheel) = (at(0, 1), at(0, 0), at(2, 0));
    let edits = [(wheel, BLOCKS.id("water wheel")), (at(1, 0), BLOCKS.id("wooden shaft")), (bellows, BLOCKS.id("bellows")), (furnace, BLOCKS.id("blast furnace"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    s.shafts.stream = Some(engine::shaft::stream(2.0, 0.002));
    let load = |s: &mut Server| {
        let mut f = Furnace { heat: 1000.0, ..Default::default() };
        f.slots[IN] = Some(Stack::new(ITEMS.named("iron ingot").unwrap(), 2));
        f.slots[FUEL] = Some(Stack::new(ITEMS.named("coke").unwrap(), 32));
        s.furnaces.insert(key(furnace), f);
    };
    wait(&mut s, 20.0);
    let free = (s.shaft_speed(bellows), s.shaft_ledger().used);
    assert!(free.0 > 0.0 && free.1 == 0.0, "no fire to blow: no work {free:?}");
    load(&mut s);
    wait(&mut s, 60.0);
    let f = s.furnaces[&key(furnace)].clone();
    assert!(count(&f.slots, "steel ingot") == 2 && s.shaft_ledger().used > 0.0, "{f:?}");
    s.world.set_block(wheel, engine::blocks::AIR);
    s.note_shafts(&[(wheel, engine::blocks::AIR)]);
    wait(&mut s, 60.0);
    load(&mut s);
    wait(&mut s, 60.0);
    let f = &s.furnaces[&key(furnace)];
    assert!(count(&f.slots, "coke") == 32 && count(&f.slots, "iron ingot") == 2, "not blown: no coke burned for nothing: {f:?}");
}

/// The cost row of docs/perf-debt.md: 20 lines side by side (each a wheel, a shaft, a crusher and three chutes), the
/// shafts' and the chutes' part of 600 ticks timed. Prints; asserts nothing but that the lines run.
#[test]
fn twenty_lines_cost() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let mut edits = Vec::new();
    for n in 0..20 {
        let at = |di: i32, dz: i32| Block { pos: air.pos + glam::IVec3::new(di, 3 * n, dz), ..air };
        edits.extend([(at(0, 1), BLOCKS.id("chute")), (at(0, 3), BLOCKS.id("chute")), (at(0, 5), BLOCKS.id("chute")), (at(0, 4), BLOCKS.id("crusher")), (at(1, 4), BLOCKS.id("wooden shaft")), (at(2, 4), BLOCKS.id("water wheel"))]);
    }
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    s.note_chutes(&edits);
    s.shafts.stream = Some(engine::shaft::stream(2.0, 0.002));
    let t = std::time::Instant::now();
    for _ in 0..600 {
        s.shafts();
        s.chutes();
        s.tick += 1;
    }
    let us = t.elapsed().as_secs_f64() * 1e6 / 600.0;
    println!("{{\"lines\":20,\"shafts_and_chutes_us_a_tick\":{us:.1}}}");
    assert!(s.shaft_speed(edits[5].0) > 0.0);
}

/// ADR 0402: a jetpack lifts its player on the server while its steam lasts, is told to who sees it, and fills again beside a boiler
/// with steam up, for some of its water; a cold boiler fills nothing.
#[test]
fn a_jetpack_burns_its_steam_and_fills_at_a_boiler() {
    let (mut s, l) = server_with(1);
    let (feet, air) = on_land(&s);
    let boiler = Block { pos: air.pos + glam::IVec3::new(1, 0, 0), ..air };
    let edits = [(boiler, BLOCKS.id("portable boiler"))];
    s.world.set_block(boiler, edits[0].1);
    s.note_shafts(&edits);
    let id = |n: &str| ITEMS.named(n).unwrap();
    s.clients[0].slots[items::WORN] = Some(Stack::new(id("steam jetpack"), 1));
    s.clients[0].phys.pos = feet;
    let up = phys::up(&s.world, feet);
    s.clients[0].input = Some(Input { jump: true, ..Default::default() });
    drain(&l[0]);
    wait(&mut s, 6.0);
    let (high, left) = ((s.clients[0].phys.pos - feet).dot(up), items::steam_worn(&s.clients[0].slots).unwrap().1);
    assert!(high > 10.0 && high < 21.0 && left > 0.35 && left < 0.65, "{high:.1} m up, {left:.2} of the steam left");
    let by = s.clients[0].player.id;
    assert!(events(&drain(&l[0])).contains(&Event::Jet { by }), "told");
    wait(&mut s, 8.0);
    assert!(!items::jets(&s.clients[0].slots), "empty");
    // back down beside the boiler, cold, then with steam up
    let c = &mut s.clients[0];
    (c.phys.pos, c.phys.vel, c.input) = (feet, DVec3::ZERO, Some(Default::default()));
    c.vitals = Default::default();
    c.was = DVec3::ZERO;
    let mut f = Furnace::default();
    let full = engine::liquid::U;
    f.slots[IN] = Some(Stack { payload: full as u64, ..Stack::new(id("water bucket"), 1) });
    f.slots[FUEL] = Some(Stack::new(id("log"), 64));
    s.furnaces.insert(key(boiler), f);
    wait(&mut s, 10.0);
    assert!(!items::jets(&s.clients[0].slots), "a cold boiler gives no steam");
    let def = engine::recipes::RECIPES.furnace(BLOCKS.id("portable boiler")).unwrap();
    assert!(s.furnaces.get_mut(&key(boiler)).unwrap().kindle(def, &engine::recipes::RECIPES, &mut Vec::new()));
    let gone = s.removed;
    s.clients[0].spectator = true;
    wait(&mut s, 30.0);
    assert!(!items::jets(&s.clients[0].slots), "a spectator takes nothing (ADR 0202)");
    s.clients[0].spectator = false;
    s.clients[0].phys.pos = feet;
    wait(&mut s, 12.0);
    assert_eq!(items::steam_worn(&s.clients[0].slots).unwrap().1, 1.0, "full");
    let left = s.furnaces[&key(boiler)].slots[IN].unwrap().payload as i64;
    assert!(s.removed - gone == full - left && full - left > full / 10 && full - left < full / 5, "{left} of {full} left");
}

/// ADR 0402: the grapple gun's hook pulls its player from the step it was fired at, on the steam worn, is told to who sees it, and does
/// nothing with another thing in hand or no steam.
#[test]
fn a_grapple_gun_pulls_its_player_on_steam() {
    let (mut s, l) = server_with(1);
    let (feet, air) = on_land(&s);
    let up = phys::up(&s.world, feet);
    let over = Block { pos: air.pos + glam::IVec3::new(0, 0, 14), ..air };
    for k in 0..14 {
        s.world.set_block(Block { pos: air.pos + glam::IVec3::new(0, 0, k), ..air }, AIR);
    }
    s.world.set_block(over, BLOCKS.id("granite"));
    let id = |n: &str| ITEMS.named(n).unwrap();
    s.clients[0].phys.pos = feet;
    s.clients[0].slots[0] = Some(Stack::new(id("grapple gun"), 1));
    let mut next = s.clients[0].acked + 1;
    let mut fire = |s: &mut Server, from: u32, secs: f64| {
        l[0].send(ToServer::Hook { from: next + from, at: Some(over) });
        for _ in 0..(secs * TICK_HZ) as usize {
            l[0].send(ToServer::steps(next, vec![Input { t: s.world.time, ..Default::default() }; 3]));
            next += 3;
            s.tick();
        }
        (s.clients[0].phys.pos - feet).dot(up)
    };
    assert!(fire(&mut s, 0, 1.0) < 0.5, "no steam worn");
    s.clients[0].slots[items::WORN] = Some(Stack::new(id("steam tank"), 1));
    s.clients[0].hand = 1;
    assert!(fire(&mut s, 0, 1.0) < 0.5, "not in hand");
    s.clients[0].hand = 0;
    drain(&l[0]);
    // told ahead: nothing till its step comes
    assert!(fire(&mut s, 30, 0.4) < 0.5, "before its step");
    let high = fire(&mut s, 0, 3.0);
    let left = items::steam_worn(&s.clients[0].slots).unwrap().1;
    assert!(high > 10.0 && left < 0.98 && left > 0.85, "{high:.1} m up, {left:.2} of the steam left");
    let by = s.clients[0].player.id;
    assert!(events(&drain(&l[0])).contains(&Event::Hook { at: over, by }), "told");
    fire(&mut s, 0, 2.0);
    assert!((items::steam_worn(&s.clients[0].slots).unwrap().1 - left).abs() < 0.01, "hanging takes none");
    s.clients[0].slots[items::WORN] = None;
    assert!(fire(&mut s, 0, 0.5) < high - 1.0, "no steam: it falls");
    // a block off its face is refused, and a fall is no softer for a hook fired at the ground just over it
    s.clients[0].slots[items::WORN] = Some(Stack::new(id("steam tank"), 1));
    l[0].send(ToServer::Hook { from: 0, at: Some(Block { pos: glam::IVec3::new(10_000_000, 5, 100), ..air }) });
    s.tick();
    let ground = Block { pos: air.pos + glam::IVec3::new(0, 0, 2), ..air };
    s.world.set_block(ground, BLOCKS.id("granite"));
    let low = s.world.block_centre(ground) + up * 1.3;
    let c = &mut s.clients[0];
    (c.phys.pos, c.phys.vel, c.was, c.vitals) = (low, up * -40.0, up * -40.0, Default::default());
    let full = c.vitals.health;
    l[0].send(ToServer::Hook { from: 0, at: Some(ground) });
    let next = s.clients[0].acked + 1;
    l[0].send(ToServer::steps(next, vec![Input { t: s.world.time, ..Default::default() }; 12]));
    wait(&mut s, 0.5);
    assert!(s.clients[0].vitals.health < full, "{} of {full}", s.clients[0].vitals.health);
}

/// The steel boiler's 27 pieces placed by edits round `heart`, its interface turned `turn`, the last one by the server's own tick; a
/// safety valve with `valve`; with `intakes` its two intakes (ADR 0430), each inlet holding a full block of water. Its fire burns logs at 170 C.
fn steel_boiler(s: &mut Server, heart: Block, valve: bool, intakes: bool, turn: usize) {
    let (v, i) = (BLOCKS.id("safety valve"), BLOCKS.id("boiler intake"));
    steel_boiler_with(s, heart, turn, |_, m| m == v && valve || m == i && intakes);
}

/// The steel boiler of `steel_boiler`, each port's cell (its step from the heart) taking the piece `take` says, else a casing.
pub(super) fn steel_boiler_with(s: &mut Server, heart: Block, turn: usize, take: impl Fn(glam::IVec3, u16) -> bool) {
    // (each cell takes a casing first; a valve on top, intakes on its front's sides, and a shaft outlet low in the middle of each side)
    let [i, j] = engine::edit::TURNS[turn];
    let take = |d: glam::IVec3, m: u16| take(d, m) && match BLOCKS.get(m).unwrap().name.as_str() {
        "safety valve" => d == glam::IVec3::new(0, 0, 2),
        "boiler intake" => d.z == 1 && d.x.abs() + d.y.abs() == 1 && d.x * i + d.y * j == 0,
        _ => true,
    };
    let outlet = |d: glam::IVec3| d.z == 0 && d.x * i + d.y * j == 1 && (d.y * i - d.x * j).abs() == 1;
    let p = engine::multiblocks::MULTIBLOCKS.named("steel boiler").unwrap();
    let place: Vec<(Block, u16)> = p.cells(turn).map(|(d, ps)| (Block { pos: heart.pos + d, ..heart }, ps.iter().rev().find(|q| take(d, q.placed(turn))).or(ps.iter().find(|q| outlet(d) && q.placed(turn) == BLOCKS.id("shaft outlet"))).unwrap_or(&ps[0]).placed(turn))).collect();
    let mut changed = place.clone();
    for (b, m) in place {
        s.world.set_block(b, m);
    }
    s.boilers(&mut changed);
    s.note_power(&changed);
    s.note_shafts(&changed);
    s.note_pipes(&changed);
    assert!(engine::boiler::formed(s.world.block(heart)), "formed");
    s.pipe_net();
    for c in engine::boiler::inlets(&s.world, heart) {
        assert!(s.pipes.net.add(c, engine::pipes::TANK), "an inlet is a cell of the pipes");
    }
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut f = Furnace { heat: 170.0, burn: 200.0, flame: 900.0, ..Default::default() };
    f.slots[FUEL] = Some(Stack::new(id("log"), 64));
    s.furnaces.insert(key(heart), f);
}

/// What the inlets of the steel boiler at `heart` hold, units.
fn inlets_hold(s: &Server, heart: Block) -> i64 {
    engine::boiler::inlets(&s.world, heart).iter().map(|c| s.pipes.net.units(*c).unwrap_or(0)).sum()
}

/// The steam the world's water ledger books in the air, units.
fn in_the_air(s: &Server) -> i64 {
    s.world.water.vapour.get(&engine::fluids::WATER).copied().unwrap_or(0)
}

/// ADR 0430: a burning steel boiler boils 91 units a second out of its inlets, its fire's 300 kW; with no pipe on it all of it goes to
/// the air's water, the ledger exact every second, and its shaft turns while it boils.
#[test]
fn a_steel_boiler_boils_its_inlets_water_into_the_air() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
    steel_boiler(&mut s, heart, true, true, 0);
    assert_eq!(engine::boiler::inlets(&s.world, heart).len(), 2);
    let (ledger, held, steam) = (s.water_ledger(), inlets_hold(&s, heart), in_the_air(&s));
    assert_eq!(held, 2 * engine::liquid::U);
    for _ in 0..30 {
        wait(&mut s, 1.0);
        assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
        assert_eq!(held - inlets_hold(&s, heart), in_the_air(&s) - steam, "what it boiled is in the air");
    }
    let boiled = held - inlets_hold(&s, heart);
    assert!(boiled % 91 == 0 && (29..=31).contains(&(boiled / 91)), "{boiled} units in 30 s");
    assert!(s.shaft_speed(heart) > 0.1, "its shaft turns while it boils: {} rad/s", s.shaft_speed(heart));
    assert_eq!(s.boilers_told().iter().find(|t| t.0 == heart).map(|t| t.1), Some(100), "everyone told it boils all its fire could");
}

/// The wooden shaft that lies along the grid's j.
fn shaft_along_j() -> u16 {
    ["wooden shaft", "wooden shaft 1"].map(|n| BLOCKS.id(n)).into_iter().find(|m| engine::shaft::axis(*m) == Some(glam::IVec3::Y)).unwrap()
}

/// `k` blocks from the middle of the bottom of the steel boiler at `heart` (of turn 0) out of its side: 1 in it, 2 the first outside.
fn beside(heart: Block, k: i32) -> Block {
    Block { pos: heart.pos + glam::IVec3::new(1, k, 0), ..heart }
}

/// The steel boiler at `heart` with a crusher at work on the outlet in each of its sides, a wooden shaft between.
fn loaded(s: &mut Server, heart: Block) {
    let out = BLOCKS.id("boiler outlet");
    let mut edits = Vec::new();
    for a in engine::multiblocks::cells_of(&s.world, heart).into_iter().filter(|c| s.world.block(*c) == out) {
        let d = a.pos - heart.pos - glam::IVec3::X;
        edits.extend([(Block { pos: a.pos + d, ..a }, shaft_along_j()), (Block { pos: a.pos + 2 * d, ..a }, BLOCKS.id("crusher"))]);
    }
    assert_eq!(edits.len(), 4, "two outlets");
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    for &(b, _) in edits.iter().skip(1).step_by(2) {
        let mut c = Furnace::default();
        c.slots[IN] = Some(Stack::new(ITEMS.named("malachite rubble").unwrap(), 64));
        s.furnaces.insert(key(b), c);
    }
}

/// ADR 0430: a steel boiler's shaft gets the share of its fire's steam that it boiled and no pipe took: fed about half of what its fire
/// boils, or with a pipe line on its wall taking steam, it turns its loaded shaft clearly slower than one with full inlets and no pipe.
#[test]
fn a_steel_boiler_short_of_steam_turns_its_shaft_slower() {
    let run = |feed: Option<i64>, wall: bool| {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
        steel_boiler(&mut s, heart, true, true, 0);
        loaded(&mut s, heart);
        if wall {
            let edits: Vec<(Block, u16)> = (3..23).map(|z| (Block { pos: heart.pos + glam::IVec3::new(1, 1, z), ..heart }, BLOCKS.id("copper pipe"))).collect();
            for &(b, m) in &edits {
                s.world.set_block(b, m);
            }
            s.note_pipes(&edits);
        }
        let inlets = engine::boiler::inlets(&s.world, heart);
        // (its slowest second after the first three, and the least share it was told)
        let (mut slowest, mut least) = (f64::MAX, 100);
        for k in 0..20 {
            if let Some(n) = feed {
                s.pipe_net();
                for (i, c) in inlets.iter().enumerate() {
                    let u = s.pipes.net.units(*c).unwrap();
                    s.pipes.net.add(*c, if i == 0 { n - u } else { -u });
                }
            }
            wait(&mut s, 1.0);
            if k >= 3 {
                slowest = slowest.min(s.shaft_speed(heart));
                least = least.min(s.boilers_told().iter().find(|t| t.0 == heart).map_or(100, |t| t.1));
            }
        }
        eprintln!("feed {feed:?} wall {wall}: slowest {slowest} rad/s, told {least} %, pipes took {}", s.pipes.boiled);
        (slowest, least)
    };
    let (full, told) = run(None, false);
    assert_eq!(told, 100, "full: told it gets all its steam");
    // (two crushers are a light load for it, 640 of its 8000 N m: at half its torque it slows by a tenth)
    let (half, told) = run(Some(45), false);
    assert!(half < 0.95 * full, "half fed {half} rad/s, full {full}");
    assert!((45..=55).contains(&told), "told {told} % of its steam");
    let (piped, told) = run(None, true);
    assert!(piped < full && told < 100, "a pipe line on its wall: {piped} rad/s, full {full}, told {told} %");
}

/// ADR 0434: a steel boiler with a generator low in one side (with `both`, in each), `lamps` electric lamps on a cable at each one's outer
/// face; each second for 40 s its inlets topped up to `feed` units (the first, the other empty; None: both full). The watts all gave by wire
/// over the last 10 s, and the work its shaft's loads took; the server and its boiler's heart and first generator's cells after. Over the
/// whole run the wire never got more than the shaft gave its generators, less a sixth (2500 of 2970 W).
fn generator_run(lamps: i32, feed: Option<i64>, both: bool) -> (f64, f64, Server, Block, Block) {
    generator_line(lamps, 1, feed, both)
}

/// A boiler with a generator that feeds a lamp over one cable: its heart and the lamp.
pub(super) fn fed_by_boiler() -> (Server, Block, Block) {
    let (_, _, s, heart, _) = generator_run(1, None, false);
    let lamp = beside(heart, 3);
    (s, heart, lamp)
}

/// `generator_run` with `cable` m of cable between each generator and its lamps.
fn generator_line(lamps: i32, cable: i32, feed: Option<i64>, both: bool) -> (f64, f64, Server, Block, Block) {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
    let (gen, v, i) = (BLOCKS.id("generator"), BLOCKS.id("safety valve"), BLOCKS.id("boiler intake"));
    let at = |k: i32| beside(heart, k);
    steel_boiler_with(&mut s, heart, 0, |d, m| m == gen && (d == at(1).pos - heart.pos || both && d == at(-1).pos - heart.pos) || m == v || m == i);
    assert_eq!(s.world.block(at(1)), BLOCKS.id("boiler generator"), "formed");
    let sides: &[i32] = if both { &[1, -1] } else { &[1] };
    let edits: Vec<(Block, u16)> = sides.iter().flat_map(|&sd| (2..2 + cable + lamps).map(move |k| (at(sd * k), BLOCKS.id(if k < 2 + cable { "copper cable" } else { "electric lamp" })))).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    let inlets = engine::boiler::inlets(&s.world, heart);
    let (mut made, mut used) = (0.0, 0.0);
    for k in 0..40 {
        s.pipe_net();
        for (n, c) in inlets.iter().enumerate() {
            let u = s.pipes.net.units(*c).unwrap();
            s.pipes.net.add(*c, feed.map_or(engine::pipes::TANK, |f| if n == 0 { f } else { 0 }) - u);
        }
        if k == 30 {
            (made, used) = (s.power_ledger().made, s.shaft_ledger().used);
        }
        wait(&mut s, 1.0);
    }
    let (watts, work) = ((s.power_ledger().made - made) / 10.0, s.shaft_ledger().used - used);
    eprintln!("lamps {lamps} feed {feed:?} both {both}: {watts} W by wire, {} rad/s, shaft loads took {work} J in 10 s", s.shaft_speed(heart));
    let (wire, shaft) = (s.power_ledger().made, s.shaft_ledger().used);
    assert!(wire <= shaft * 2500.0 / 2970.0 * 1.005 + 10.0, "{wire} J by wire of {shaft} J by shaft");
    (watts, work, s, heart, at(1))
}

/// ADR 0434: a full steel boiler's generator with 50 lamps (3000 W) asking gives its 2500 W, its boiler at its best point (half its
/// speed); with only a cable on it nothing asks, and it is no load on the shaft. Its load follows its speed, so fed half its water it
/// still turns and gives a share (about 1100 W at 0.5 rad/s), and a generator at each end, both asked, share the boiler.
#[test]
fn a_steel_boilers_generator_gives_2500_w_by_wire() {
    let (watts, work, s, heart, _) = generator_run(50, None, false);
    assert!((watts - 2500.0).abs() < 0.02 * 2500.0, "{watts} W");
    // (ADR 0438: past its full rate it takes only the power it gives, so it settles a little past its best point)
    assert!((s.shaft_speed(heart) - 0.79).abs() < 0.02, "near its best point: {} rad/s", s.shaft_speed(heart));
    assert!(work > 0.0);
    let (watts, work, ..) = generator_run(0, None, false);
    assert_eq!((watts, work), (0.0, 0.0), "nothing asks: no load");
    let (half, ..) = generator_run(50, Some(45), false);
    assert!((900.0..1300.0).contains(&half), "half fed: {half} W");
    let (two, _, s, heart, _) = generator_run(50, None, true);
    assert!(two > 2.0 * 500.0 && two <= 2500.0, "two generators: {two} W together at {} rad/s", s.shaft_speed(heart));
}

/// The steam turbine ([draft]): a steel boiler with a turbine low in one side and `lamps` electric lamps on thick cable beyond it; its inlets
/// topped up to `feed` each second as `generator_run`'s. The watts it gave by wire over the last 10 s, and the server and heart after.
fn turbine_run(lamps: i32, feed: Option<i64>) -> (f64, Server, Block) {
    turbines_run(lamps, feed, false)
}

/// `turbine_run` with a turbine and its lamps in each side if `two`.
fn turbines_run(lamps: i32, feed: Option<i64>, two: bool) -> (f64, Server, Block) {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
    let (tur, v, i) = (BLOCKS.id("steam turbine"), BLOCKS.id("safety valve"), BLOCKS.id("boiler intake"));
    let at = |k: i32| beside(heart, k);
    steel_boiler_with(&mut s, heart, 0, |d, m| m == tur && (d == at(1).pos - heart.pos || two && d == at(-1).pos - heart.pos) || m == v || m == i);
    assert_eq!(s.world.block(at(1)), BLOCKS.id("boiler turbine"), "formed");
    // (a row of lamps out from a cable, ten a row, each row touching the next)
    let mut edits = Vec::new();
    for sd in if two { vec![1, -1] } else { vec![1] } {
        edits.push((at(2 * sd), BLOCKS.id("thick cable")));
        edits.extend((0..lamps).map(|k| (Block { pos: at(3 * sd).pos + glam::IVec3::new(k % 10, sd * (k / 10), 0), ..heart }, BLOCKS.id("electric lamp"))));
    }
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    let inlets = engine::boiler::inlets(&s.world, heart);
    let mut made = 0.0;
    for k in 0..40 {
        s.pipe_net();
        for (n, c) in inlets.iter().enumerate() {
            let u = s.pipes.net.units(*c).unwrap();
            s.pipes.net.add(*c, feed.map_or(engine::pipes::TANK, |f| if n == 0 { f } else { 0 }) - u);
        }
        if k == 30 {
            made = s.power_ledger().made;
        }
        wait(&mut s, 1.0);
    }
    let watts = (s.power_ledger().made - made) / 10.0;
    eprintln!("turbine, lamps {lamps} feed {feed:?}: {watts} W by wire, the shaft {} rad/s", s.shaft_speed(heart));
    (watts, s, heart)
}

/// The steam turbine ([draft]): asked for more than it has (300 lamps, 18 kW), a full boiler's turbine gives its 15 kW by wire, six times the
/// generator's, and leaves its shaft no steam; fed half its water, half that; with nothing asking, the shaft keeps all its steam.
#[test]
fn a_steam_turbine_gives_several_times_the_generators_power_by_its_steam() {
    let (watts, s, heart) = turbine_run(300, None);
    assert!((watts - 15000.0).abs() < 0.03 * 15000.0, "{watts} W");
    assert!(s.boilers_told().iter().find(|t| t.0 == heart).is_some_and(|t| t.1 < 10), "its shaft gets little steam: {:?}", s.boilers_told());
    let (half, ..) = turbine_run(300, Some(45));
    assert!((half - 0.45 * 15000.0).abs() < 0.15 * 0.45 * 15000.0, "half fed: {half} W");
    let (none, s, heart) = turbine_run(0, None);
    assert_eq!(none, 0.0);
    assert!(s.boilers_told().iter().find(|t| t.0 == heart).is_some_and(|t| t.1 == 100), "nothing asks: the shaft's steam {:?}", s.boilers_told());
    // (the review: two turbines on one boiler share its steam, so they give no more than one)
    let (two, ..) = turbines_run(300, None, true);
    assert!(two <= 15000.0 * 1.01, "two turbines: {two} W");
}

/// The review of ADR 0438: a generator lighting 38 lamps (2280 W) through 100 m of thin cable (about 100 W lost, more than the
/// share's margin) keeps them lit through the seconds after a machine is put down elsewhere, which builds every network again.
#[test]
fn a_rebuild_elsewhere_leaves_a_long_lines_lamps_lit() {
    let (_, _, mut s, heart, _) = generator_line(38, 100, None, false);
    let lamps: Vec<Block> = (102..140).map(|k| beside(heart, k)).collect();
    let lit = BLOCKS.id("electric lamp lit");
    assert!(lamps.iter().all(|b| s.world.block(*b) == lit), "lit before");
    let far = Block { pos: heart.pos + glam::IVec3::new(9, 0, 0), ..heart };
    s.world.set_block(far, BLOCKS.id("electric lamp"));
    s.note_power(&[(far, BLOCKS.id("electric lamp"))]);
    for k in 0..4 {
        wait(&mut s, 1.0);
        assert!(lamps.iter().all(|b| s.world.block(*b) == lit), "a lamp dark {} s after the rebuild", k + 1);
    }
}

/// ADR 0438: the network asks its dynamo for a share: with five lamps (300 W) on it, a full steel boiler's generator gives about what
/// they draw, not its 2500 W, its shaft's work about 6/5 of that, and its shaft turns faster than under full load.
#[test]
fn a_generator_asked_for_a_share_gives_what_its_lamps_draw() {
    let (full, _, s, heart, _) = generator_run(50, None, false);
    let fast = s.shaft_speed(heart);
    let (watts, work, s, heart, _) = generator_run(5, None, false);
    let spin = s.shaft_speed(heart);
    eprintln!("five lamps: {watts} W by wire, {} W of shaft work, {spin} rad/s (full load {full} W at {fast} rad/s)", work / 10.0);
    assert!((watts - 300.0).abs() < 10.0, "{watts} W");
    assert!((work / 10.0 / watts - 1.2).abs() < 0.06, "{} W of shaft work for {watts} W", work / 10.0);
    assert!(spin > fast + 0.1, "{spin} rad/s against {fast} under full load");
}

/// ADR 0438: the same for a plain dynamo behind a step gear on a portable boiler: one lamp (60 W) asks for less than its 200 W, so it
/// gives about 60 W, its shaft's work about 6/5 of that, and turns faster than with four lamps (240 W) asking for all of it.
#[test]
fn a_dynamo_asked_for_a_share_gives_what_its_lamp_draws() {
    let run = |lamps: i32| {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let at = |i: i32| Block { pos: air.pos + glam::IVec3::new(i, 0, 3), ..air };
        let mut edits: Vec<(Block, u16)> = [(at(1), "step gear"), (at(2), "dynamo"), (at(3), "copper cable")].map(|(b, n)| (b, BLOCKS.id(n))).to_vec();
        edits.extend((4..4 + lamps).map(|i| (at(i), BLOCKS.id("electric lamp"))));
        for &(b, m) in &edits {
            s.world.set_block(b, m);
        }
        fired(&mut s, at(0));
        s.note_shafts(&edits);
        s.note_power(&edits);
        wait(&mut s, 30.0);
        let (made, used) = (s.power_ledger().made, s.shaft_ledger().used);
        wait(&mut s, 10.0);
        let (watts, work) = ((s.power_ledger().made - made) / 10.0, (s.shaft_ledger().used - used) / 10.0);
        eprintln!("{lamps} lamps: {watts} W by wire, {work} W of shaft work, {} rad/s", s.shaft_speed(at(2)));
        (watts, work, s.shaft_speed(at(2)))
    };
    let (_, _, slow) = run(4);
    let (watts, work, fast) = run(1);
    assert!((watts - 60.0).abs() < 3.0, "{watts} W");
    assert!((work / watts - 1.2).abs() < 0.06, "{work} W of shaft work for {watts} W");
    assert!(fast > slow, "{fast} rad/s against {slow} under full load");
}

/// ADR 0434: the boiler parted, its generator is a generator piece again, no part of a shaft or the wires: its lamps get nothing.
#[test]
fn a_parted_boiler_leaves_its_generator_and_no_power() {
    let (_, _, mut s, heart, gen) = generator_run(50, None, false);
    let corner = Block { pos: heart.pos + glam::IVec3::new(2, 1, 0), ..heart };
    s.world.set_block(corner, AIR);
    let mut changed = vec![(corner, AIR)];
    s.boilers(&mut changed);
    s.note_power(&changed);
    s.note_shafts(&changed);
    s.note_pipes(&changed);
    assert_eq!(s.world.block(gen), BLOCKS.id("generator"));
    wait(&mut s, 2.0);
    let made = s.power_ledger().made;
    wait(&mut s, 5.0);
    assert_eq!(s.power_ledger().made, made, "no power");
}

/// What a steel boiler's second of boiling costs (`boil`: its pattern's cells looked at, its inlets taken from, its shares told), a call.
/// `cargo test -p server --lib --release -- machines::the_boil_costs --ignored --nocapture`
#[test]
#[ignore]
fn the_boil_costs() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
    steel_boiler(&mut s, heart, true, true, 0);
    let inlet = engine::boiler::inlets(&s.world, heart)[0];
    let n = 10_000;
    let t = std::time::Instant::now();
    for _ in 0..n {
        let left = s.boil();
        s.pipes.net.add(inlet, left.values().sum());
    }
    eprintln!("boil: {:.2} us a boiler a second", t.elapsed().as_secs_f64() * 1e6 / n as f64);
    // (its burst point, looked up twice a tick a boiler: its 75 cells read, ADR 0506)
    let t = std::time::Instant::now();
    let held: f32 = (0..n).map(|_| engine::boiler::burst(&s.world, heart)).sum();
    eprintln!("burst: {:.2} us a call ({held})", t.elapsed().as_secs_f64() * 1e6 / n as f64);
}

/// Timing, by hand (ADR 0445): 10,000 pipes of hot water in the open on a baked Terra with its weather, a second's cooling through the
/// server's own air (`cool_pipes`, `World::block_temp` with the live air), ms.
/// `cargo test -p server --lib --release -- machines::the_pipes_cooling_costs --ignored --nocapture`
#[test]
#[ignore]
fn the_pipes_cooling_costs() {
    let (_tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    assert!(s.weather.is_some());
    let (_, air) = on_land(&s);
    let edits: Vec<(Block, u16)> = (0..10_000).map(|k| (Block { pos: air.pos + glam::IVec3::new(k % 100 - 50, k / 100 - 50, 20), ..air }, BLOCKS.id("copper pipe"))).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_pipes(&edits);
    s.pipe_net();
    for &(b, _) in &edits {
        s.pipes.net.add(b, engine::pipes::FULL / 2);
        s.pipes.net.set_heat(b, engine::pipes::FULL / 2 * 90);
    }
    let n = 20;
    let t = std::time::Instant::now();
    for _ in 0..n {
        s.cool_pipes();
    }
    eprintln!("cooling 10,000 pipes of hot water: {:.2} ms a second", t.elapsed().as_secs_f64() * 1e3 / n as f64);
}

/// ADR 0430: a steel boiler with empty inlets, or with no intake, boils nothing and is dry: it climbs as fast as a dry one did, and its
/// shaft gets no steam; with water it climbs as a wet one.
#[test]
fn a_steel_boiler_with_no_water_in_its_inlets_is_dry() {
    for intakes in [true, false] {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
        steel_boiler(&mut s, heart, true, intakes, 0);
        s.furnaces.get_mut(&key(heart)).unwrap().heat = 185.0;
        let def = engine::recipes::RECIPES.furnace(s.world.block(heart)).unwrap();
        let climbs = |s: &Server| s.pressed(heart, def).unwrap().rise;
        wait(&mut s, 1.5);
        let first = climbs(&s);
        for c in engine::boiler::inlets(&s.world, heart) {
            let n = s.pipes.net.units(c).unwrap();
            s.pipes.net.add(c, -n);
        }
        wait(&mut s, 1.0);
        let dry = climbs(&s);
        assert!(dry > 1.0 && (!intakes || first < dry), "intakes {intakes}: wet {first}, dry {dry} C/s");
        assert_eq!(dry, engine::boiler::climbs(185.0, 0.0, true, true, def.rise, engine::boiler::BURST).1);
        assert_eq!(s.boilers_told().iter().find(|t| t.0 == heart).map(|t| t.1), Some(0), "everyone told its water holds it back");
    }
}

/// ADR 0430: a pipe on the boiler's wall takes steam out of what it boiled, the rest goes to the air; a feed pipe on an inlet takes none,
/// nor does an inlet; the ledger exact.
#[test]
fn a_pipe_on_its_wall_takes_steam_and_its_feed_pipe_none() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
    steel_boiler(&mut s, heart, true, true, 0);
    let at = |d: glam::IVec3| Block { pos: heart.pos + d, ..heart };
    let (wall, feed) = (at(glam::IVec3::new(1, 1, 3)), at(glam::IVec3::new(0, -2, 1)));
    let edits = [(wall, BLOCKS.id("copper pipe")), (feed, BLOCKS.id("copper pipe"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_pipes(&edits);
    let (ledger, held, steam) = (s.water_ledger(), inlets_hold(&s, heart), in_the_air(&s));
    for _ in 0..5 {
        wait(&mut s, 1.0);
        assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
    }
    assert!(s.pipes.net.steam(wall).unwrap() > 0, "the pipe on its wall has steam");
    assert_eq!(s.pipes.net.steam(feed), Some(0), "its feed pipe none");
    assert!(engine::boiler::inlets(&s.world, heart).iter().all(|c| s.pipes.net.steam(*c) == Some(0)), "nor its inlets");
    let boiled = held - inlets_hold(&s, heart) - s.pipes.net.units(feed).unwrap();
    assert_eq!(boiled, in_the_air(&s) - steam + s.pipes.boiled, "what it boiled is in the air and the pipe on its wall");
}

/// ADR 0430 as amended: the boiler parted, its inlets turn back into intakes, which are tank cells too and keep their water; an
/// intake dug then pours its water out where it stood, the ledger exact.
#[test]
fn a_parted_boilers_intakes_keep_their_water_until_dug() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
    steel_boiler(&mut s, heart, true, true, 0);
    let inlets = engine::boiler::inlets(&s.world, heart);
    let (ledger, removed, held, counted) = (s.water_ledger(), s.removed, inlets_hold(&s, heart), s.world.water.counted());
    let corner = Block { pos: heart.pos + glam::IVec3::new(1, 1, 0), ..heart };
    s.world.set_block(corner, AIR);
    let mut changed = vec![(corner, AIR)];
    s.boilers(&mut changed);
    s.note_pipes(&changed);
    s.pipe_net();
    assert!(inlets.iter().all(|c| s.world.block(*c) == BLOCKS.id("boiler intake")), "intakes again");
    let kept: i64 = inlets.iter().map(|c| s.pipes.net.units(*c).unwrap()).sum();
    assert!(held > 0 && kept == held, "they keep their water: {held} then {kept}");
    assert_eq!((s.water_ledger(), s.removed, s.world.water.counted()), (ledger, removed, counted), "and none of it poured");
    let dug: Vec<(Block, u16)> = inlets.iter().map(|c| (*c, AIR)).collect();
    for &(b, m) in &dug {
        s.world.set_block(b, m);
    }
    s.note_pipes(&dug);
    s.pipe_net();
    assert!(s.pipes.net.cells().all(|c| !inlets.contains(&c.0)), "dug, none left in the net");
    assert_eq!((s.water_ledger(), s.removed), (ledger, removed), "their water lies where they stood");
    assert_eq!(s.world.water.counted() - counted, held, "the world's water rose by what they held");
}

/// ADR 0430: joined lines share their steam. A pipe on the wall joined to the feed pipe carries steam into the feed and the inlet,
/// where it comes back as condensate (a return loop): for a minute the ledger is exact every second and the boiler boils on.
#[test]
fn a_wall_pipe_joined_to_the_feed_line_returns_its_steam() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
    steel_boiler(&mut s, heart, true, true, 0);
    let at = |d: glam::IVec3| Block { pos: heart.pos + d, ..heart };
    // (the feed pipe on the inlet at (0, -1, 1), and beside it one on the wall at (1, -1, 1))
    let (feed, wall) = (at(glam::IVec3::new(0, -2, 1)), at(glam::IVec3::new(1, -2, 1)));
    let edits = [(feed, BLOCKS.id("copper pipe")), (wall, BLOCKS.id("copper pipe"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_pipes(&edits);
    let (ledger, mut held) = (s.water_ledger(), inlets_hold(&s, heart));
    let mut fed = false;
    for k in 0..60 {
        wait(&mut s, 1.0);
        assert_eq!(s.water_ledger(), ledger, "{k} s: no unit made or lost");
        assert!(s.boils_now(key(heart)), "{k} s: it boils on");
        let now = inlets_hold(&s, heart);
        assert!(now < held, "{k} s: its inlets boiled from, {now} of {held}");
        held = now;
        fed |= s.pipes.net.steam(feed).is_some_and(|g| g > 0);
    }
    assert!(s.pipes.boiled > 0 && fed, "the wall pipe took steam and its line carried some into the feed pipe");
}

/// ADR 0430: a steam suit fills at a steel boiler only from an inlet that holds its whole take: with a few units in each, none.
#[test]
fn a_steel_boiler_with_less_than_a_take_in_its_inlets_fills_no_suit() {
    let (mut s, _l) = server_with(1);
    let (feet, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(3, 0, 0), ..air };
    steel_boiler(&mut s, heart, true, true, 0);
    let inlets = engine::boiler::inlets(&s.world, heart);
    // (its first second boils 91 and leaves 3 in the second inlet, its steam up the next second)
    s.pipes.net.add(inlets[0], -engine::pipes::TANK);
    s.pipes.net.add(inlets[1], 94 - engine::pipes::TANK);
    let c = &mut s.clients[0];
    c.slots[items::WORN] = Some(Stack::new(ITEMS.named("steam jetpack").unwrap(), 1));
    items::use_steam(&mut c.slots, 1.0);
    (c.phys.pos, c.input) = (feet, Some(Default::default()));
    let (empty, removed) = (items::steam_worn(&s.clients[0].slots).unwrap().1, s.removed);
    // (half a second past its first boil: its steam up and the 3 units still there)
    for _ in 0..3 * TICK_HZ as u32 / 2 {
        s.tick();
    }
    assert!(s.boils_now(key(heart)), "its steam up");
    assert_eq!(s.pipes.net.units(inlets[1]), Some(3), "the inlet keeps its 3 units");
    assert_eq!(items::steam_worn(&s.clients[0].slots).unwrap().1, empty, "no fill from 3 units");
    assert_eq!(s.removed, removed, "nothing taken for it");
}

/// ADR 0430: a save and its load keep what each inlet holds, and the ledger.
#[test]
fn a_steel_boilers_inlets_keep_their_water_through_a_save() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
    steel_boiler(&mut s, heart, true, true, 0);
    wait(&mut s, 3.0);
    let inlets = engine::boiler::inlets(&s.world, heart);
    let units = |s: &Server| inlets.iter().map(|c| s.pipes.net.units(*c)).collect::<Vec<_>>();
    let (held, ledger) = (units(&s), s.water_ledger());
    assert!(held.iter().all(|u| u.is_some_and(|u| u > 0)) && held[0] != held[1], "{held:?}");
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    back.pipe_net();
    assert_eq!(units(&back), held, "each inlet holds what it did");
    assert_eq!(back.water_ledger(), ledger, "the ledger the same");
}

/// ADR 0445: a steel boiler whose inlets hold water at 100 C boils more in a minute than one fed at 20 C, by about water's heat
/// (103 to 91 a second).
#[test]
fn a_steel_boiler_fed_hot_water_boils_more() {
    let boiled = |feed: i64| {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
        steel_boiler(&mut s, heart, true, true, 0);
        let inlets = engine::boiler::inlets(&s.world, heart);
        let mut n = 0;
        for _ in 0..60 {
            for c in &inlets {
                let u = s.pipes.net.units(*c).unwrap();
                s.pipes.net.set_heat(*c, u * feed);
            }
            wait(&mut s, 1.0);
            n += s.boilers.boiled.get(&key(heart)).map_or(0, |r| r.0);
        }
        n
    };
    let (cold, hot) = (boiled(20), boiled(100));
    eprintln!("a minute boiled {cold} units fed at 20 C, {hot} at 100 C");
    assert!(cold > 0 && (hot * 91 - cold * 103).abs() <= cold * 103 / 50, "{cold} cold, {hot} hot");
}

/// ADR 0445: a save keeps the temperature of a pipe's water; one written without it loads its water at `pipes::COLD`.
#[test]
fn a_save_keeps_the_heat_of_the_water_in_the_pipes() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let pipes = lay_pipes(&mut s, |dj| Block { pos: air.pos + glam::IVec3::new(0, dj, 4), ..air }, 1);
    s.pipe_net();
    assert!(s.pipes.net.add(pipes[0], 100) && s.pipes.net.set_heat(pipes[0], 100 * 90));
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.pipes.net.temp(pipes[0]), Some(90));
    let mut old = s.snapshot();
    old.pipe_heat.clear();
    let back = Server::from_save(Save::from_bytes(&old.to_bytes()).unwrap(), channel().1);
    assert_eq!((back.pipes.net.units(pipes[0]), back.pipes.net.temp(pipes[0])), (Some(100), Some(engine::pipes::COLD)));
    assert_eq!(back.water_ledger(), s.water_ledger());
}

/// ADR 0430: a pump on a water wheel's shaft lifts water through a pipe into a cold steel boiler's inlet, every unit counted; a pump
/// beside a steel boiler fills nothing of it but a pipe.
#[test]
fn a_pipe_joins_a_boiler_intake_while_it_is_being_built() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let intake = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
    let pipe = Block { pos: intake.pos + glam::IVec3::X, ..intake };
    let edits = [(intake, BLOCKS.id("boiler intake")), (pipe, BLOCKS.id("copper pipe"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_pipes(&edits);
    s.pipe_net();
    assert!(s.pipes.net.add(intake, engine::liquid::U / 2));
    for _ in 0..32 {
        s.pipes.net.step();
    }
    assert!(s.pipes.net.units(pipe).unwrap() > 0, "water flows from the intake into its pipe");
}

#[test]
fn a_pump_fills_a_steel_boiler_through_a_pipe_into_its_inlet() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |di: i32, dj: i32, dk: i32| Block { pos: air.pos + glam::IVec3::new(di, dj, 4 + dk), ..air };
    let pump = at(0, 0, 0);
    let edits = [(at(2, 0, 0), BLOCKS.id("water wheel")), (at(1, 0, 0), BLOCKS.id("wooden shaft")), (pump, BLOCKS.id("pump"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    s.shafts.stream = Some(engine::shaft::stream(2.0, 0.002));
    // (its inlet over the fire door at -j, at the far end of three pipes)
    let heart = at(0, 5, -1);
    steel_boiler(&mut s, heart, true, true, 0);
    let inlet = engine::boiler::inlets(&s.world, heart)[0];
    assert_eq!(inlet, at(0, 4, 0));
    // (cold, an empty bucket in it: once a bucket to fill)
    let f = s.furnaces.get_mut(&key(heart)).unwrap();
    (f.burn, f.heat, f.slots[FUEL], f.slots[OUT]) = (0.0, 20.0, None, Some(Stack::new(ITEMS.named("bucket").unwrap(), 1)));
    let n = s.pipes.net.units(inlet).unwrap();
    s.pipes.net.add(inlet, -n);
    lay_pipes(&mut s, |k| at(0, k, 0), 3);
    assert!(s.thirsty(at(0, 3, 0), &super::pipes::FACES).is_none(), "nothing beside a steel boiler drinks as a bucket");
    let pool = Block { pos: pump.pos - glam::IVec3::Z * 3, ..pump };
    for d in [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y, -glam::IVec3::Z] {
        s.world.set_block(Block { pos: pool.pos + d, ..pool }, BLOCKS.id("stone"));
    }
    {
        let World { bodies, edits, water, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, *time);
        assert!(water.pour_kind(&g, World::col(pool), pool.pos.z, 2 * engine::liquid::U, engine::fluids::WATER));
    }
    let ledger = s.water_ledger();
    for _ in 0..45 {
        wait(&mut s, 1.0);
        assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
    }
    assert!(s.pipes.net.units(inlet).unwrap() > engine::liquid::U / 4, "the inlet holds {}", s.pipes.net.units(inlet).unwrap());
}

/// ADR 0402: a steel boiler drives a crusher off the end of its shaft; its steam hardly used it bursts, hurting who stands by, half its casings
/// left, its logs laid, every item counted; with a safety valve it goes on at the valve's pressure, dry too.
#[test]
fn a_steel_boiler_bursts_unless_it_has_a_safety_valve() {
    for valve in [false, true] {
        let (mut s, l) = server_with(1);
        let (feet, air) = on_land(&s);
        let heart = Block { pos: air.pos + glam::IVec3::new(0, 3, 0), ..air };
        steel_boiler(&mut s, heart, valve, true, 0);
        let crusher = beside(heart, 2);
        s.world.set_block(crusher, BLOCKS.id("crusher"));
        s.note_shafts(&[(crusher, BLOCKS.id("crusher"))]);
        let sand = Block { pos: heart.pos + glam::IVec3::new(1, 1, 3), ..heart };
        s.world.set_block(sand, BLOCKS.id("sand"));
        s.clients[0].phys.pos = feet;
        s.clients[0].input = Some(Default::default());
        drain(&l[0]);
        wait(&mut s, 60.0);
        assert!(s.shaft_speed(crusher) > 0.5, "valve {valve}: {} rad/s", s.shaft_speed(crusher));
        assert_eq!(s.clients[0].vitals.health, vitals::MAX, "not yet");
        wait(&mut s, 80.0);
        let at = |d: glam::IVec3| s.world.block(Block { pos: heart.pos + d, ..heart });
        let told = events(&drain(&l[0])).contains(&Event::Burst { at: Block { pos: heart.pos + glam::IVec3::new(1, 0, 1), ..heart } });
        if valve {
            assert!(engine::boiler::formed(at(glam::IVec3::ZERO)) && !told);
            assert_eq!(s.furnaces[&key(heart)].heat, engine::boiler::VALVE);
            for c in engine::boiler::inlets(&s.world, heart) {
                let n = s.pipes.net.units(c).unwrap();
                s.pipes.net.add(c, -n);
            }
            wait(&mut s, 60.0);
            assert!(engine::boiler::formed(s.world.block(heart)), "dry, its valve saves it");
            continue;
        }
        assert_ne!(s.world.block(sand), BLOCKS.id("sand"), "what lay on it falls");
        assert!(told && engine::multiblocks::MULTIBLOCKS.named("steel boiler").unwrap().cells(0).map(|c| c.0).filter(|d| at(*d) != BLOCKS.id("sand")).all(|d| at(d) == AIR), "burst");
        assert!(s.clients[0].vitals.health < vitals::MAX || s.clients[0].vitals.dead.is_some(), "hurt");
        assert!(!s.furnaces.contains_key(&key(heart)));
        assert_eq!(s.shaft_speed(crusher), 0.0);
        // (those lying, and those who stood by took up)
        let left = s.world.rigid.list.iter().filter_map(|b| b.loose.as_ref()).map(|l| l.stack).chain(s.clients[0].slots.iter().flatten().copied());
        let casings: u32 = left.filter(|t| ["boiler casing", "boiler intake", "shaft outlet"].iter().any(|n| t.item == BLOCKS.id(n))).map(|t| t.n as u32).sum();
        assert_eq!(casings, 13, "half its casings and parts");
    }
}

/// ADR 0452: a part works wherever it stands on the boiler: an outlet in a side's corner turns the crusher on its shaft, and a
/// generator in a top corner gives its power by wire.
#[test]
fn a_boilers_parts_work_in_any_casings_place() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(0, 3, 6), ..air };
    let at = |x: i32, y: i32, z: i32| Block { pos: heart.pos + glam::IVec3::new(x, y, z), ..heart };
    let (out, gen, v, i) = (BLOCKS.id("shaft outlet"), BLOCKS.id("generator"), BLOCKS.id("safety valve"), BLOCKS.id("boiler intake"));
    steel_boiler_with(&mut s, heart, 0, |d, m| m == out && d == glam::IVec3::new(1, 1, 1) || m == gen && d == glam::IVec3::new(2, -1, 2) || m == v || m == i);
    let mut edits = vec![(at(1, 2, 1), shaft_along_j()), (at(1, 3, 1), BLOCKS.id("crusher"))];
    edits.extend((0..20).map(|k| (at(2, -2 - k, 2), BLOCKS.id("electric lamp"))));
    edits.iter().for_each(|&(b, m)| {
        let _: () = s.world.set_block(b, m);
        drop(())
    });
    s.note_shafts(&edits);
    s.note_power(&edits);
    wait(&mut s, 15.0);
    let made = s.power_ledger().made;
    wait(&mut s, 5.0);
    assert!(s.shaft_speed(at(1, 3, 1)) > 0.3, "the crusher: {} rad/s", s.shaft_speed(at(1, 3, 1)));
    let watts = (s.power_ledger().made - made) / 5.0;
    assert!(watts > 800.0, "the lamps: {watts} W");
}

/// A steel boiler of a turned interface (`steel boiler interface 1`) forms behind it, the other way, and its burst clears its 27
/// cells and nothing else.
#[test]
fn a_turned_steel_boiler_forms_and_bursts_whole() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(0, 3, 6), ..air };
    let at = |d: glam::IVec3| Block { pos: heart.pos + d, ..heart };
    let around = at(glam::IVec3::new(0, -1, 0));
    s.world.set_block(around, BLOCKS.id("stone"));
    steel_boiler(&mut s, heart, false, true, 1);
    assert_eq!(s.world.block(at(glam::IVec3::new(1, 0, 1))), BLOCKS.id("boiler inlet 1"), "its intakes on its sides");
    assert_eq!(s.world.block(heart), BLOCKS.id("steel boiler 1"));
    for d in [glam::IVec3::new(1, 1, 0), glam::IVec3::new(-1, 1, 0)] {
        assert_eq!(s.world.block(at(d)), BLOCKS.id("boiler outlet"), "{d}");
    }
    assert_eq!(s.world.block(at(glam::IVec3::X)), BLOCKS.id("boiler wall"));
    let cells: Vec<Block> = engine::multiblocks::cells_of(&s.world, heart);
    assert_eq!(cells.len(), 27);
    s.strained(heart, engine::boiler::BURST + 1.0);
    let mut changed = Vec::new();
    s.bursts(&mut changed);
    assert!(cells.iter().all(|c| s.world.block(*c) == AIR), "its 27 cells gone");
    let gone: std::collections::BTreeSet<_> = changed.iter().filter(|c| c.1 == AIR).map(|c| key(c.0)).collect();
    assert_eq!(gone, cells.iter().map(|c| key(*c)).collect(), "and nothing else");
    assert_eq!(s.world.block(around), BLOCKS.id("stone"));
}

/// Two steel boilers lit side by side with one wall, and the wall's inlet, the only one.
fn two_boilers(s: &mut Server) -> ([Block; 2], Block) {
    let (_, air) = on_land(s);
    let a = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
    steel_boiler_with(s, a, 0, |d, m| m == BLOCKS.id("boiler intake") && d.y == 1);
    let b = Block { pos: a.pos + glam::IVec3::new(0, 2, 0), ..a };
    let p = engine::multiblocks::MULTIBLOCKS.named("steel boiler").unwrap();
    let mut changed: Vec<(Block, u16)> = p.cells(0).map(|(d, ps)| (Block { pos: b.pos + d, ..b }, ps[0].placed(0))).filter(|c| s.world.block(c.0) == AIR).collect();
    assert_eq!(changed.len(), 18, "the wall's nine stand already");
    changed.iter().for_each(|&(c, m)| {
        s.world.set_block(c, m);
        drop(())
    });
    s.boilers(&mut changed);
    s.note_shafts(&changed);
    s.note_pipes(&changed);
    assert!([a, b].iter().all(|h| engine::boiler::formed(s.world.block(*h))), "both formed");
    let inlets = engine::boiler::inlets(&s.world, a);
    assert!(inlets.len() == 1 && inlets == engine::boiler::inlets(&s.world, b), "one inlet, in the wall");
    s.furnaces.insert(key(b), s.furnaces[&key(a)].clone());
    s.pipe_net();
    ([a, b], inlets[0])
}

/// ADR 0477: a second boiler built onto the first's side shares its wall: both stand, and burn on the one inlet in it, no water made or
/// lost; a casing of that wall dug parts both.
#[test]
fn two_boilers_run_with_one_wall() {
    let (mut s, _l) = server_with(0);
    let ([a, b], inlet) = two_boilers(&mut s);
    let p = engine::multiblocks::MULTIBLOCKS.named("steel boiler").unwrap();
    let (held, ledger) = (s.pipes.net.units(inlet).unwrap(), s.water_ledger());
    wait(&mut s, 10.0);
    let left = s.pipes.net.units(inlet).unwrap();
    assert!(left < held && s.water_ledger() == ledger, "{held} to {left}, the ledger {ledger} to {}", s.water_ledger());
    assert!([a, b].iter().all(|h| s.boils_now(key(*h))), "both boil");
    let wall = Block { pos: a.pos + glam::IVec3::new(1, 1, 2), ..a };
    s.world.set_block(wall, AIR);
    s.boilers(&mut vec![(wall, AIR)]);
    for h in [a, b] {
        assert!(p.cells(0).all(|(d, _)| engine::multiblocks::formed(s.world.block(Block { pos: h.pos + d, ..h })).is_none()), "both apart");
    }
}

/// Review of ADR 0477: a wall's inlet with less water than both fires boil is shared between them: neither is dry (and bursts).
#[test]
fn two_boilers_share_a_thin_feed() {
    let (mut s, _l) = server_with(0);
    let (hearts, inlet) = two_boilers(&mut s);
    for k in 0..6 {
        let held = s.pipes.net.units(inlet).unwrap();
        s.pipes.net.add(inlet, 60 - held);
        wait(&mut s, 1.0);
        assert!(hearts.iter().all(|h| s.boils_now(key(*h))), "second {k}: {:?}", hearts.map(|h| s.boils_now(key(h))));
    }
}

/// Review of ADR 0477: a pipe on a wall two boilers share takes the steam of whichever has some.
#[test]
fn a_pipe_on_a_shared_wall_takes_steam_from_the_lit_boiler() {
    for cold in [0, 1] {
        let (mut s, _l) = server_with(0);
        let (hearts, _) = two_boilers(&mut s);
        s.furnaces.remove(&key(hearts[cold]));
        let pipe = Block { pos: hearts[0].pos + glam::IVec3::new(1, 1, 3), ..hearts[0] };
        s.world.set_block(pipe, BLOCKS.id("copper pipe"));
        s.note_pipes(&[(pipe, BLOCKS.id("copper pipe"))]);
        wait(&mut s, 5.0);
        assert!(s.pipes.net.steam(pipe).unwrap() > 0, "boiler {cold} cold");
    }
}

/// ADR 0402: a pump on a portable boiler's own shaft keeps its bucket full out of the water under it, every unit counted, and stands idle
/// without water. (The steel boiler drinks by pipe only, ADR 0430.)
#[test]
fn a_pump_keeps_a_boiler_full() {
    for wet in [true, false] {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
        boiler_burning(&mut s, heart, engine::liquid::U);
        let a = engine::shaft::axis(s.world.block(heart)).unwrap();
        let pump = Block { pos: heart.pos + a, ..heart };
        s.world.set_block(pump, BLOCKS.id("pump"));
        s.note_shafts(&[(pump, BLOCKS.id("pump"))]);
        // a tank of water three under it
        let pool = Block { pos: pump.pos - glam::IVec3::Z * 3, ..pump };
        for d in [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y, -glam::IVec3::Z] {
            s.world.set_block(Block { pos: pool.pos + d, ..pool }, BLOCKS.id("stone"));
        }
        let u = engine::liquid::U;
        if wet {
            let World { bodies, edits, water, time, .. } = &mut s.world;
            let g = engine::world::Solid::at(bodies, edits, *time);
            assert!(water.pour_kind(&g, World::col(pool), pool.pos.z, u, engine::fluids::WATER));
        }
        let left = |s: &Server| s.furnaces[&key(heart)].slots[IN].map_or(0, |s| s.payload as i64);
        let gone = s.removed;
        wait(&mut s, 120.0);
        let boiled = s.removed - gone;
        assert!(boiled > u / 8, "{boiled}");
        if wet {
            assert!(left(&s) > u * 9 / 10, "{} of {u} left", left(&s));
        } else {
            assert_eq!(left(&s), u - boiled, "nothing to lift");
        }
    }
}

/// A well walled in stone under `top`, open from 1 to `deep` cells under it, with water from `from` to `deep` under it, a unit a cell.
fn well(s: &mut Server, top: Block, from: i32, deep: i32) {
    let cell = |d: i32| Block { pos: top.pos - glam::IVec3::Z * d, ..top };
    for d in 1..=deep + 1 {
        for w in [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y] {
            s.world.set_block(Block { pos: cell(d).pos + w, ..top }, BLOCKS.id("stone"));
        }
        s.world.set_block(cell(d), if d > deep { BLOCKS.id("stone") } else { engine::blocks::AIR });
    }
    let World { bodies, edits, water, time, .. } = &mut s.world;
    let g = engine::world::Solid::at(bodies, edits, *time);
    for d in (from..=deep).rev() {
        assert!(water.pour_kind(&g, World::col(cell(d)), cell(d).pos.z, engine::liquid::U, engine::fluids::WATER));
    }
}

/// A pump over land, unturned: its server, its cell and its intake's.
fn offshore_pump() -> (Server, Vec<Link<ToServer, ToClient>>, Block, Block) {
    let (mut s, l) = server_with(0);
    let (_, air) = on_land(&s);
    let base = Block { pos: air.pos + glam::IVec3::new(0, 0, 2), ..air };
    let pump = BLOCKS.id("pump");
    let (intake, hid) = engine::edit::other_half(&s.world, base, pump).expect("an intake");
    s.world.set_block(base, pump);
    s.world.set_block(intake, hid);
    (s, l, base, intake)
}

/// [draft] offshore pump: a pump on the shore draws from the water under its intake, one cell on along its turn, and follows it down as
/// the well drains, layer after layer, past the old pump's 8 blocks.
#[test]
fn an_offshore_pump_follows_the_water_down() {
    let (mut s, _l, base, intake) = offshore_pump();
    well(&mut s, intake, 3, 16);
    let mut seen = Vec::new();
    while let Some(wet) = s.pump_water(base).filter(|_| seen.len() < 30) {
        seen.push(intake.pos.z - wet.pos.z);
        let World { bodies, edits, water, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, *time);
        assert!(water.scoop(&g, World::col(wet), wet.pos.z, engine::liquid::U) > 0);
    }
    assert_eq!(seen, (3..=16).collect::<Vec<_>>(), "layer after layer, to the well's floor");
}

/// [draft] offshore pump: a lake frozen over still feeds it: its hose goes down through the ice to the water under it.
#[test]
fn an_offshore_pump_draws_under_the_ice() {
    let (mut s, _l, base, intake) = offshore_pump();
    well(&mut s, intake, 4, 8);
    s.world.set_block(Block { pos: intake.pos - glam::IVec3::Z * 3, ..intake }, BLOCKS.id("ice"));
    assert_eq!(s.pump_water(base).map(|w| intake.pos.z - w.pos.z), Some(4), "the water under the ice");
}

/// [draft] offshore pump: one turned on a water wheel's shaft lifts water from 10 under its intake into a pipe to a boiler, every unit
/// counted (and a one-cell pump of an older save still does from under itself: `a_pump_fills_a_boiler_through_pipes`).
#[test]
fn an_offshore_pump_fills_a_boiler_through_pipes_from_deep() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |di: i32, dj: i32| Block { pos: air.pos + glam::IVec3::new(di, dj, 4), ..air };
    let (base, boiler) = (at(0, 0), at(0, 4));
    let put = BLOCKS.placeable().find(|d| d.faces == Some(BLOCKS.id("pump")) && d.turn == 2).unwrap().id;
    let (intake, hid) = engine::edit::other_half(&s.world, base, put).unwrap();
    assert_eq!(intake, at(-1, 0), "its intake one cell along its turn");
    let edits = [(at(2, 0), BLOCKS.id("water wheel")), (at(1, 0), BLOCKS.id("wooden shaft")), (base, put), (intake, hid), (boiler, BLOCKS.id("portable boiler"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    s.shafts.stream = Some(engine::shaft::stream(2.0, 0.002));
    lay_pipes(&mut s, |k| at(0, k), 3);
    well(&mut s, intake, 10, 12);
    let u = engine::liquid::U;
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack { payload: (u / 2) as u64, ..Stack::new(ITEMS.named("water bucket").unwrap(), 1) });
    s.furnaces.insert(key(boiler), f);
    let left = |s: &Server| s.furnaces[&key(boiler)].slots[IN].map_or(0, |s| s.payload as i64);
    let ledger = s.water_ledger();
    for _ in 0..45 {
        wait(&mut s, 1.0);
        assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
    }
    assert!(left(&s) > u * 5 / 8, "{} of {u} in the boiler", left(&s));
}

/// [draft] electric pump: the offshore pump by wire, on a charged flywheel, lifts from under its intake into a pipe to a boiler; with no
/// power it stands, and the boiler gets nothing.
#[test]
fn an_electric_pump_draws_water_with_power_and_stands_without() {
    for powered in [true, false] {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let at = |di: i32, dj: i32| Block { pos: air.pos + glam::IVec3::new(di, dj, 4), ..air };
        let (base, boiler) = (at(0, 0), at(0, 4));
        let put = BLOCKS.placeable().find(|d| d.faces == Some(BLOCKS.id("electric pump")) && d.turn == 2).unwrap().id;
        let (intake, hid) = engine::edit::other_half(&s.world, base, put).unwrap();
        let mut edits = vec![(base, put), (intake, hid), (boiler, BLOCKS.id("portable boiler"))];
        if powered {
            edits.push((at(0, -1), BLOCKS.id("electric flywheel")));
        }
        for &(b, m) in &edits {
            s.world.set_block(b, m);
        }
        s.note_power(&edits);
        s.note_shafts(&edits);
        if powered {
            s.restore_charges(&[(at(0, -1), 9.0e6)]);
        }
        lay_pipes(&mut s, |k| at(0, k), 3);
        well(&mut s, intake, 3, 6);
        let u = engine::liquid::U;
        let mut f = Furnace::default();
        f.slots[IN] = Some(Stack { payload: (u / 2) as u64, ..Stack::new(ITEMS.named("water bucket").unwrap(), 1) });
        s.furnaces.insert(key(boiler), f);
        let left = |s: &Server| s.furnaces[&key(boiler)].slots[IN].map_or(0, |s| s.payload as i64);
        wait(&mut s, 30.0);
        if powered {
            assert!(left(&s) > u * 3 / 4, "{} of {u} in the boiler", left(&s));
            assert!(s.elec.share(key(base)) > 0.9, "it draws its power: {}", s.elec.share(key(base)));
        } else {
            assert_eq!(left(&s), u / 2, "no power: it stands");
        }
    }
}

/// Copper pipes at `at(1)` to `at(n)`, set and noted.
fn lay_pipes(s: &mut Server, at: impl Fn(i32) -> Block, n: i32) -> Vec<Block> {
    lay(s, at, n, "copper pipe")
}

/// `n` pipes of block `kind` at `at(1)..=at(n)`, noted.
fn lay(s: &mut Server, at: impl Fn(i32) -> Block, n: i32, kind: &str) -> Vec<Block> {
    let pipes: Vec<(Block, u16)> = (1..=n).map(|k| (at(k), BLOCKS.id(kind))).collect();
    for &(b, m) in &pipes {
        s.world.set_block(b, m);
    }
    s.note_pipes(&pipes);
    pipes.into_iter().map(|p| p.0).collect()
}

/// ADR 0418: a pump on a water wheel's shaft lifts the water under it into three copper pipes, and a portable boiler past
/// their far end drinks from them; no unit of water is made or lost on the way.
#[test]
fn a_pump_fills_a_boiler_through_pipes() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |di: i32, dj: i32| Block { pos: air.pos + glam::IVec3::new(di, dj, 4), ..air };
    let (pump, boiler) = (at(0, 0), at(0, 4));
    let edits = [(at(2, 0), BLOCKS.id("water wheel")), (at(1, 0), BLOCKS.id("wooden shaft")), (pump, BLOCKS.id("pump")), (boiler, BLOCKS.id("portable boiler"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    s.shafts.stream = Some(engine::shaft::stream(2.0, 0.002));
    let pipes = lay_pipes(&mut s, |k| at(0, k), 3);
    // a tank of water three under the pump
    let pool = Block { pos: pump.pos - glam::IVec3::Z * 3, ..pump };
    for d in [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y, -glam::IVec3::Z] {
        s.world.set_block(Block { pos: pool.pos + d, ..pool }, BLOCKS.id("stone"));
    }
    let u = engine::liquid::U;
    {
        let World { bodies, edits, water, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, *time);
        assert!(water.pour_kind(&g, World::col(pool), pool.pos.z, 2 * u, engine::fluids::WATER));
    }
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack { payload: (u / 2) as u64, ..Stack::new(ITEMS.named("water bucket").unwrap(), 1) });
    s.furnaces.insert(key(boiler), f);
    let left = |s: &Server| s.furnaces[&key(boiler)].slots[IN].map_or(0, |s| s.payload as i64);
    let ledger = s.water_ledger();
    for _ in 0..45 {
        wait(&mut s, 1.0);
        assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
    }
    assert!(left(&s) > u * 3 / 4, "{} of {u} in the boiler, the pipes {:?}", left(&s), pipes.iter().map(|p| s.pipes.net.units(*p)).collect::<Vec<_>>());
}

/// ADR 0418: a pipe dug while it holds water pours it out where it lay: nothing booked as removed, the ledger exact.
#[test]
fn a_pipe_dug_gives_its_water_back() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 1), ..air };
    let pipes = lay_pipes(&mut s, at, 3);
    s.pipe_net();
    assert!(s.pipes.net.add(pipes[1], 3 * engine::pipes::FULL));
    let (ledger, removed) = (s.water_ledger(), s.removed);
    s.world.set_block(pipes[1], engine::blocks::AIR);
    s.note_pipes(&[(pipes[1], engine::blocks::AIR)]);
    assert_eq!((s.water_ledger(), s.removed), (ledger, removed), "the water lies where the pipe was");
    wait(&mut s, 2.0);
    assert_eq!(s.water_ledger(), ledger);
    assert_eq!(s.pipes.net.units(pipes[1]), None);
}

/// ADR 0418: a save keeps each pipe's water, and the ledger with it.
#[test]
fn a_save_keeps_the_water_in_the_pipes() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let pipes = lay_pipes(&mut s, |dj| Block { pos: air.pos + glam::IVec3::new(0, dj, 4), ..air }, 3);
    s.pipe_net();
    assert!(s.pipes.net.add(pipes[0], 3 * engine::pipes::FULL));
    wait(&mut s, 0.5);
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let water = |s: &Server| s.pipes.net.cells().collect::<Vec<_>>();
    assert_eq!(water(&back), water(&s));
    assert_eq!(back.water_ledger(), s.water_ledger());
}

/// A pressure tank set at `b` and noted, holding a full block of water (ADR 0421).
fn full_tank(s: &mut Server, b: Block) {
    let tank = [(b, BLOCKS.id("pressure tank"))];
    s.world.set_block(b, tank[0].1);
    s.note_pipes(&tank);
    s.pipe_net();
    assert!(s.pipes.net.add(b, engine::pipes::TANK), "the tank is on the network");
}

/// ADR 0421: a full pressure tank, a pipe, a portable boiler past it: the boiler's bucket fills from the tank, which
/// goes down by what the bucket took, and no unit is made or lost.
#[test]
fn a_tank_fills_a_boiler_through_a_pipe() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 4), ..air };
    let (tank, boiler) = (at(0), at(2));
    s.world.set_block(boiler, BLOCKS.id("portable boiler"));
    let pipe = lay_pipes(&mut s, at, 1)[0];
    full_tank(&mut s, tank);
    let u = engine::liquid::U;
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack { payload: (u / 2) as u64, ..Stack::new(ITEMS.named("water bucket").unwrap(), 1) });
    s.furnaces.insert(key(boiler), f);
    let left = |s: &Server| s.furnaces[&key(boiler)].slots[IN].map_or(0, |s| s.payload as i64);
    let ledger = s.water_ledger();
    for _ in 0..30 {
        wait(&mut s, 1.0);
        assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
    }
    let (now, held) = (s.pipes.net.units(tank).unwrap(), s.pipes.net.units(pipe).unwrap());
    assert!(left(&s) > u * 9 / 10, "{} of {u} in the boiler, the tank {now}, the pipe {held}", left(&s));
    assert_eq!(engine::pipes::TANK - now - held, left(&s) - u / 2, "the tank went down by what the bucket took");
}

/// ADR 0421: a pressure tank dug while full pours its block of water out where it lay; the ledger stays exact.
#[test]
fn a_tank_dug_gives_its_water_back() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 1), ..air };
    lay_pipes(&mut s, at, 2);
    let tank = at(0);
    full_tank(&mut s, tank);
    let ledger = s.water_ledger();
    s.world.set_block(tank, engine::blocks::AIR);
    s.note_pipes(&[(tank, engine::blocks::AIR)]);
    assert_eq!(s.water_ledger(), ledger, "the water lies where the tank was, or is booked removed");
    wait(&mut s, 2.0);
    assert_eq!(s.water_ledger(), ledger);
    assert_eq!(s.pipes.net.units(tank), None);
}

/// ADR 0421: a save keeps a tank's block of water, more than a pipe holds, and the ledger with it.
#[test]
fn a_save_keeps_the_water_in_a_tank() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 4), ..air };
    lay_pipes(&mut s, at, 2);
    full_tank(&mut s, at(0));
    wait(&mut s, 0.5);
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let water = |s: &Server| s.pipes.net.cells().collect::<Vec<_>>();
    assert!(back.pipes.net.units(at(0)).unwrap() > engine::pipes::FULL, "{:?}", water(&back));
    assert_eq!(water(&back), water(&s));
    assert_eq!(back.water_ledger(), s.water_ledger());
}

/// A portable boiler at `boiler` with its fire burning on charcoal, at 170 C, its bucket holding `units`.
fn boiler_burning(s: &mut Server, boiler: Block, units: i64) {
    s.world.set_block(boiler, BLOCKS.id("portable boiler"));
    s.note_shafts(&[(boiler, BLOCKS.id("portable boiler"))]);
    let mut f = Furnace { heat: 170.0, burn: 200.0, flame: 900.0, ..Default::default() };
    f.slots[IN] = Some(Stack { payload: units as u64, ..Stack::new(ITEMS.named("water bucket").unwrap(), 1) });
    f.slots[FUEL] = Some(Stack::new(ITEMS.named("charcoal").unwrap(), 16));
    s.furnaces.insert(key(boiler), f);
}

/// ADR 0425: a portable boiler with steam up fills the three pipes beside it with steam out of its bucket; the steam
/// condenses, and its water runs back into the pipe beside the boiler, which drinks it: no unit made or lost.
#[test]
fn a_boiler_fills_pipes_with_steam_and_drinks_it_back() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 4), ..air };
    let boiler = at(0);
    let u = engine::liquid::U;
    boiler_burning(&mut s, boiler, u / 2);
    let pipes = lay_pipes(&mut s, at, 3);
    let left = |s: &Server| s.furnaces[&key(boiler)].slots[IN].map_or(0, |s| s.payload as i64);
    let ledger = s.water_ledger();
    for _ in 0..20 {
        wait(&mut s, 1.0);
        assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
    }
    let bars: Vec<i64> = pipes.iter().map(|p| s.pipes.net.steam_bar(*p).unwrap()).collect();
    assert!(bars.iter().all(|&b| b > 100), "steam in every pipe: {bars:?}");
    assert!(left(&s) < u / 2 && s.pipes.boiled > 0, "{} of {}, {} boiled", left(&s), u / 2, s.pipes.boiled);
    for _ in 0..120 {
        wait(&mut s, 1.0);
        assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
    }
    assert!(s.furnaces[&key(boiler)].burning());
    // (what the pipes hold is what was boiled into them less what the boiler drank back)
    let back = s.pipes.boiled - s.pipes.net.held();
    eprintln!("{} boiled into the pipes, {back} drunk back, {} left in the bucket; the pipes {bars:?}", s.pipes.boiled, left(&s));
    assert!(back > 0, "the water came back to the boiler: {} boiled, {} in the pipes", s.pipes.boiled, s.pipes.net.held());
}

/// ADR 0445: a line of lagged pipe from a burning boiler holds more steam at its far end than the same line bare, after the same
/// seconds; the ledger exact.
#[test]
fn a_lagged_line_holds_more_steam_at_its_far_end() {
    let far = |kind: &str| {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 4), ..air };
        boiler_burning(&mut s, at(0), engine::liquid::U / 2);
        let pipes = lay(&mut s, at, 20, kind);
        let ledger = s.water_ledger();
        for _ in 0..60 {
            wait(&mut s, 1.0);
        }
        assert_eq!(s.water_ledger(), ledger, "{kind}: no unit made or lost");
        s.pipes.net.steam_bar(pipes[19]).unwrap()
    };
    let (bare, lagged) = (far("copper pipe"), far("lagged pipe"));
    eprintln!("far end: bare {bare}, lagged {lagged} hundredths of a bar");
    assert!(lagged > bare + 50, "bare {bare}, lagged {lagged}");
}

/// ADR 0425: a pipe between two burning boilers takes steam from the one that has water to give, whichever face it is on.
#[test]
fn a_pipe_takes_steam_from_the_boiler_that_has_some() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 4), ..air };
    // (the one on the face looked at first holds no counted water)
    boiler_burning(&mut s, at(2), 0);
    boiler_burning(&mut s, at(0), engine::liquid::U / 2);
    let pipe = lay_pipes(&mut s, at, 1)[0];
    wait(&mut s, 3.0);
    assert!(s.pipes.net.steam_bar(pipe).unwrap() > 100, "steam from the boiler with water");
}

/// ADR 0425: a pipe holding steam and dew dug pours it out as water; the ledger stays exact.
#[test]
fn a_pipe_dug_with_steam_in_it_gives_it_back() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 1), ..air };
    let pipes = lay_pipes(&mut s, at, 3);
    s.pipe_net();
    assert!(s.pipes.net.add_steam(pipes[1], 20 * engine::pipes::GRAIN));
    wait(&mut s, 3.5);
    assert!(s.pipes.net.steam(pipes[1]).unwrap() % engine::pipes::GRAIN != 0, "grains short of a unit");
    let ledger = s.water_ledger();
    s.world.set_block(pipes[1], engine::blocks::AIR);
    s.note_pipes(&[(pipes[1], engine::blocks::AIR)]);
    assert_eq!(s.water_ledger(), ledger, "the water lies where the pipe was");
    wait(&mut s, 2.0);
    assert_eq!(s.water_ledger(), ledger);
    assert_eq!(s.pipes.net.steam(pipes[1]), None);
}

/// Three copper pipes a block over the ground with `units` of steam put into the middle one and left to level out.
fn steamed_pipes(s: &mut Server, at: impl Fn(i32) -> Block, units: i64) -> Vec<Block> {
    let pipes = lay_pipes(s, at, 3);
    s.pipe_net();
    assert!(s.pipes.net.add_steam(pipes[1], units * engine::pipes::GRAIN));
    for _ in 0..240 {
        s.pipes.net.step();
    }
    pipes
}

/// ADR 0430: the cell picked to burst each second is one that can: an inlet further over than a pipe, which does not burst, does not
/// hide the pipe.
#[test]
fn an_inlet_over_its_pressure_hides_no_pipe_that_bursts() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
    steel_boiler(&mut s, heart, true, true, 0);
    let inlet = engine::boiler::inlets(&s.world, heart)[0];
    s.pipes.net.add(inlet, -engine::pipes::TANK / 2);
    let grains = s.pipes.net.steam_room(inlet, 6000).unwrap();
    assert!(s.pipes.net.add_steam(inlet, grains / engine::pipes::GRAIN * engine::pipes::GRAIN));
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(4, dj, 1), ..air };
    let pipes = steamed_pipes(&mut s, at, 180);
    assert!(s.pipes.net.over(inlet) > s.pipes.net.over(pipes[0]), "the inlet the worst: {:?} {:?}", s.pipes.net.over(inlet), s.pipes.net.over(pipes[0]));
    wait(&mut s, 2.0);
    assert!(pipes.iter().any(|p| s.world.block(*p) == AIR), "a pipe burst");
    assert_eq!(s.world.block(inlet), BLOCKS.id("boiler inlet"), "the inlet stands");
}

/// Steam squeezed by water since the last second's cooling condenses in it, also when the network was built again in between (a wrench, a
/// pipe laid on the line): it burst the pipe beside the one wrenched (2026-12-14).
#[test]
fn a_network_built_again_bursts_no_squeezed_steam() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(4, dj, 1), ..air };
    let pipe = lay_pipes(&mut s, at, 1)[0];
    s.pipe_net();
    let grains = s.pipes.net.steam_room(pipe, 1000).unwrap() / engine::pipes::GRAIN * engine::pipes::GRAIN;
    assert!(s.pipes.net.add_steam(pipe, grains));
    s.cool_pipes();
    assert!(s.pipes.net.add(pipe, engine::pipes::FULL * 3 / 4));
    let clear = BLOCKS.id("clear copper pipe");
    s.world.set_block(pipe, clear);
    s.note_pipes(&[(pipe, clear)]);
    s.pipe_net();
    s.cool_pipes();
    assert_eq!(s.pipes.net.over(pipe), None, "{:?} hundredths of a bar", s.pipes.net.steam_bar(pipe));
}

/// The copper pipes lying loose anywhere.
fn pipes_lying(s: &Server) -> u32 {
    s.world.rigid.list.iter().filter_map(|b| b.loose.as_ref()).filter(|l| l.stack.item == BLOCKS.id("copper pipe")).map(|l| l.stack.n as u32).sum()
}

/// ADR 0427: three pipes of steam at about 18 bar burst one a second: each left lying where it stood, its water
/// spilt, everyone told; the ledger exact. At about 12 bar they stand.
#[test]
fn pipes_over_sixteen_bar_burst() {
    for (units, bursts) in [(180, true), (116, false)] {
        let (mut s, l) = server_with(1);
        let (_, air) = on_land(&s);
        let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 1), ..air };
        let pipes = steamed_pipes(&mut s, at, units);
        let bars: Vec<i64> = pipes.iter().map(|p| s.pipes.net.steam_bar(*p).unwrap()).collect();
        assert!(bars.iter().all(|&b| if bursts { b > 1600 } else { b < 1250 }), "{bars:?}");
        let ledger = s.water_ledger();
        drain(&l[0]);
        let pipe = BLOCKS.id("copper pipe");
        let gone = |s: &Server| pipes.iter().filter(|p| s.world.block(**p) == AIR).count();
        if !bursts {
            for _ in 0..10 {
                wait(&mut s, 1.0);
                assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
            }
            assert!(pipes.iter().all(|p| s.world.block(*p) == pipe) && pipes_lying(&s) == 0, "{units} units stand");
            continue;
        }
        // one a second, the worst first: the first within a second, then each of the others a second on
        for _ in 0..2 * TICK_HZ as u32 {
            if gone(&s) > 0 {
                break;
            }
            s.tick();
        }
        assert_eq!(gone(&s), 1, "one burst first");
        for n in 2..=3 {
            wait(&mut s, 1.0);
            assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
            assert_eq!(gone(&s), n, "one more a second");
        }
        let told = events(&drain(&l[0]));
        assert!(pipes.iter().all(|p| s.world.block(*p) == AIR), "burst");
        assert!(pipes.iter().all(|p| told.contains(&Event::Burst { at: *p })), "{told:?}");
        assert_eq!(pipes_lying(&s), 3);
        assert_eq!(s.pipes.net.held(), 0);
    }
}

/// ADR 0445: three pipes of steam at about 15 bar with a safety valve beside the middle one: the valve lets out what is over 13
/// bar to the air, the line stands, the ledger exact, everyone told the pressure it blew at. At about
/// 12 bar it lets nothing out. (A valve lets out only its own cell's steam: a line already past 16 bar bursts at its far cells.)
#[test]
fn a_safety_valve_on_a_line_lets_steam_out() {
    for (units, lets) in [(150, true), (116, false)] {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 1), ..air };
        let valve = Block { pos: at(2).pos + glam::IVec3::X, ..at(2) };
        s.world.set_block(valve, BLOCKS.id("safety valve"));
        let pipes = steamed_pipes(&mut s, at, units);
        let (ledger, steam) = (s.water_ledger(), in_the_air(&s));
        let mut told = 0;
        for _ in 0..5 {
            wait(&mut s, 1.0);
            assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
            told = told.max(s.pipes.told.get(&key(pipes[1])).map_or(0, |t| t.2));
        }
        assert!(pipes.iter().all(|p| s.world.block(*p) == BLOCKS.id("copper pipe")), "{units} units: none burst");
        assert!(pipes.iter().all(|p| s.pipes.net.over(*p).is_none()));
        assert_eq!(in_the_air(&s) > steam, lets, "{units} units: let out to the air");
        assert_eq!(told as i64 > engine::pipes::VALVE_BAR, lets, "told {told}");
    }
}

/// ADR 0427: a pressure tank of steam at 20 bar stands, one at 26 bursts; the ledger exact.
#[test]
fn a_tank_over_twenty_five_bar_bursts() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 1), ..air };
    let tank = BLOCKS.id("pressure tank");
    let (low, high) = (at(0), at(4));
    let tanks = [(low, tank), (high, tank)];
    for (b, m) in tanks {
        s.world.set_block(b, m);
    }
    s.note_pipes(&tanks);
    s.pipe_net();
    // (an empty tank's 20 bar is 1024 units of steam, 26 bar 1332)
    assert!(s.pipes.net.add_steam(low, 1024 * engine::pipes::GRAIN) && s.pipes.net.add_steam(high, 1332 * engine::pipes::GRAIN));
    let ledger = s.water_ledger();
    for _ in 0..3 {
        wait(&mut s, 1.0);
        assert_eq!(s.water_ledger(), ledger, "no unit made or lost");
    }
    assert_eq!((s.world.block(low), s.world.block(high)), (tank, AIR));
    let lying: u32 = s.world.rigid.list.iter().filter_map(|b| b.loose.as_ref()).filter(|l| l.stack.item == tank).map(|l| l.stack.n as u32).sum();
    assert_eq!(lying, 1);
}

/// ADR 0427: a boiler's feed pipe holding its steam, topped up with water to nearly full each second (as a pump
/// does): the steam squeezed condenses, the pipe stands, the ledger exact but for the water put in.
#[test]
fn a_feed_pipe_topped_up_with_water_stands() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 4), ..air };
    boiler_burning(&mut s, at(0), engine::liquid::U / 2);
    let pipe = lay_pipes(&mut s, at, 1)[0];
    wait(&mut s, 3.0);
    assert!(s.pipes.net.steam_bar(pipe).unwrap() > 100, "steam in the pipe");
    let (ledger, mut added) = (s.water_ledger(), 0);
    drain(&l[0]);
    for _ in 0..10 {
        let n = engine::pipes::FULL - s.pipes.net.units(pipe).expect("the pipe stands") - 3;
        if n > 0 {
            assert!(s.pipes.net.add(pipe, n));
            added += n;
        }
        wait(&mut s, 1.0);
        assert_eq!(s.water_ledger(), ledger + added, "no unit made or lost");
    }
    assert_eq!(s.world.block(pipe), BLOCKS.id("copper pipe"), "stands: {:?} bar", s.pipes.net.steam_bar(pipe));
    assert!(!events(&drain(&l[0])).iter().any(|e| matches!(e, Event::Burst { .. })));
}

/// ADR 0427: who stands beside a bursting pipe is hurt; who stands 6 m off is not.
#[test]
fn a_bursting_pipe_hurts_who_stands_beside_it() {
    let (mut s, _l) = server_with(2);
    let (feet, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 1), ..air };
    let far = s.world.block_centre(at(-6));
    for (c, p) in [(0, feet), (1, far)] {
        s.clients[c].phys.pos = p;
        s.clients[c].input = Some(Default::default());
    }
    steamed_pipes(&mut s, at, 180);
    wait(&mut s, 4.0);
    assert!((1..=3).all(|k| s.world.block(at(k)) == AIR), "burst");
    assert!(s.clients[0].vitals.health < vitals::MAX, "beside it: {}", s.clients[0].vitals.health);
    assert_eq!(s.clients[1].vitals.health, vitals::MAX, "6 m off");
}

/// ADR 0425: a save keeps the pipes' steam and loose grains, and the ledger with them.
#[test]
fn a_save_keeps_the_steam_in_the_pipes() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |dj: i32| Block { pos: air.pos + glam::IVec3::new(0, dj, 4), ..air };
    let pipes = lay_pipes(&mut s, at, 4);
    s.pipe_net();
    assert!(s.pipes.net.add_steam(pipes[0], 30 * engine::pipes::GRAIN));
    wait(&mut s, 2.5);
    // (one taken away: grains short of a unit left loose)
    s.world.set_block(pipes[3], engine::blocks::AIR);
    s.note_pipes(&[(pipes[3], engine::blocks::AIR)]);
    wait(&mut s, 0.5);
    let steam = |s: &Server| s.pipes.net.cells().map(|c| (c.0, c.1, s.pipes.net.steam(c.0).unwrap())).collect::<Vec<_>>();
    assert!(steam(&s).iter().all(|c| c.2 > 0) && s.pipes.net.loose > 0, "{:?} loose {}", steam(&s), s.pipes.net.loose);
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((steam(&back), back.pipes.net.loose), (steam(&s), s.pipes.net.loose));
    assert_eq!(back.water_ledger(), s.water_ledger());
}

/// ADR 0402: a clutch opened by hand parts the line: the crusher past it stands while the boiler turns on; shut again it turns, the spin
/// shared out and the work balanced. Past a step gear the crusher turns twice as fast as the boiler, and everyone is told its pace.
#[test]
fn a_clutch_parts_a_line_and_a_step_gear_doubles_its_speed() {
    let (mut s, l) = server_with(1);
    let (feet, air) = on_land(&s);
    let at = |i: i32| Block { pos: air.pos + glam::IVec3::new(i, 2, 0), ..air };
    let edits = [(at(0), "portable boiler"), (at(1), "clutch"), (at(2), "step gear"), (at(3), "crusher"), (at(-1), "flywheel")].map(|(b, n)| (b, BLOCKS.id(n)));
    for (b, m) in edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut f = Furnace { heat: 100.0, ..Default::default() };
    f.slots[IN] = Some(Stack { payload: engine::liquid::U as u64, ..Stack::new(id("water bucket"), 1) });
    f.slots[FUEL] = Some(Stack::new(id("log"), 64));
    s.furnaces.insert(key(at(0)), f);
    s.clients[0].phys.pos = feet;
    wait(&mut s, 2.0);
    let early = s.shaft_speed(at(0));
    wait(&mut s, 38.0);
    let w = s.shaft_speed(at(0));
    assert!(w > 1.0 && early < 0.6, "the flywheel takes its time: {early}, then {w}");
    assert_eq!(s.shaft_speed(at(3)), 2.0 * w);
    assert!(s.world.turning[&at(3)] == s.world.turning[&at(0)] + 1, "{:?}", s.world.turning);
    let use_it = |s: &mut Server| {
        let mut changed = Vec::new();
        s.use_block(0, at(1), &mut changed);
        assert_eq!(changed.len(), 1);
        s.note_shafts(&changed);
    };
    use_it(&mut s);
    assert_eq!(s.world.block(at(1)), BLOCKS.id("open clutch"));
    drain(&l[0]);
    wait(&mut s, 60.0);
    assert!(s.shaft_speed(at(0)) > 1.0 && s.shaft_speed(at(3)) == 0.0, "{} {}", s.shaft_speed(at(0)), s.shaft_speed(at(3)));
    assert!(drain(&l[0]).into_iter().any(|m| matches!(&m, ToClient::Turning(v) if v.contains(&(at(3), 0)))));
    use_it(&mut s);
    wait(&mut s, 0.1);
    assert!(s.shaft_speed(at(3)) > 1.5);
    let e = s.shaft_ledger();
    assert!((e.put - e.used - e.friction - e.spin).abs() < 1e-6 * e.put, "{e:?}");
}

/// A portable boiler with steam up at `b`, its shaft along the grid's i.
fn fired(s: &mut Server, b: Block) {
    let id = |n: &str| ITEMS.named(n).unwrap();
    s.world.set_block(b, BLOCKS.id("portable boiler"));
    let mut f = Furnace { heat: 100.0, ..Default::default() };
    f.slots[IN] = Some(Stack { payload: engine::liquid::U as u64, ..Stack::new(id("water bucket"), 1) });
    f.slots[FUEL] = Some(Stack::new(id("log"), 64));
    s.furnaces.insert(key(b), f);
    s.note_shafts(&[(b, BLOCKS.id("portable boiler"))]);
}

/// An electric flywheel, full, at `b`: what runs every belt that touches it, and those they touch.
pub(super) fn wired(s: &mut Server, b: Block, edits: &[(Block, u16)]) {
    let wheel = (b, BLOCKS.id("electric flywheel"));
    s.world.set_block(b, wheel.1);
    s.note_power(edits);
    s.note_power(&[wheel]);
    s.restore_charges(&[(b, 9.0e6)]);
}

/// ADR 0559: a line of belts with a flywheel at one of them: all run at 2 m/s and draw 10 W each; without it they stand, and no shaft turns them.
#[test]
fn one_wired_belt_runs_the_whole_line() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32| Block { pos: air.pos + glam::IVec3::new(i, j, 6), ..air };
    let edits: Vec<(Block, u16)> = (0..12).map(|i| (at(i, 0), BLOCKS.id(if i == 6 { "sorter" } else { "conveyor" }))).chain([(at(11, 1), BLOCKS.id("conveyor 1"))]).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_shafts(&edits);
    s.note_power(&edits);
    fired(&mut s, at(12, 0));
    wait(&mut s, 5.0);
    assert!(edits.iter().all(|e| !s.world.turning.contains_key(&e.0)), "{:?}", s.world.turning);
    wired(&mut s, at(-1, 0), &[]);
    wait(&mut s, 3.0);
    assert!(edits.iter().all(|e| s.world.turning.get(&e.0) == Some(&(engine::shaft::LEVEL1 + 1))), "{:?}", s.world.turning);
    let (a, t) = (s.power_ledger().used, s.world.time);
    wait(&mut s, 10.0);
    let w = (s.power_ledger().used - a) / (s.world.time - t);
    assert!((w / 130.0 - 1.0).abs() < 0.15, "{w} W");
    s.world.set_block(at(-1, 0), AIR);
    s.note_power(&[(at(-1, 0), AIR)]);
    wait(&mut s, 3.0);
    assert!(edits.iter().all(|e| !s.world.turning.contains_key(&e.0)));
}

/// What a big factory's wired belts cost the server: 3,000 in lines of 30, all one network, empty. Numbers, no bound.
#[test]
#[ignore = "a measurement"]
fn cost_of_three_thousand_wired_belts() {
    for (n, name) in [(0, ""), (3000, "conveyor"), (3000, "fast conveyor"), (3000, "sorter")] {
        let (mut s, _l) = server_with(1);
        let (_, air) = on_land(&s);
        let edits: Vec<(Block, u16)> = (0..n).map(|k| (Block { pos: air.pos + glam::IVec3::new(k % 30 - 15, k / 30 - 50, 20), ..air }, BLOCKS.id(name))).collect();
        for &(b, m) in &edits {
            s.world.set_block(b, m);
        }
        wired(&mut s, Block { pos: air.pos + glam::IVec3::new(-16, -50, 20), ..air }, &edits);
        // (more than a flywheel gives, for the fast ones)
        let more = (Block { pos: air.pos + glam::IVec3::new(-16, -49, 20), ..air }, BLOCKS.id("dev generator"));
        s.world.set_block(more.0, more.1);
        s.note_power(&[more]);
        wait(&mut s, 3.0);
        let mut ms: Vec<f64> = (0..200).map(|_| {
            let t = std::time::Instant::now();
            s.tick();
            t.elapsed().as_secs_f64() * 1000.0
        }).collect();
        ms.sort_by(f64::total_cmp);
        eprintln!("{n} belts {name} ({} running): a tick p50 {:.2} ms, p90 {:.2}, max {:.2}", s.world.turning.len(), ms[100], ms[180], ms[199]);
    }
}

/// ADR 0402: conveyors carry a chest's logs round a corner into a chest at their end, none lost; a chest there that fills up stops them on the belt.
#[test]
fn conveyors_carry_from_chest_to_chest() {
    for full in [false, true] {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let at = |i: i32, j: i32| Block { pos: air.pos + glam::IVec3::new(i, j, 6), ..air };
        // (turn 0 runs along +i, turn 1 along +j)
        let edits = [(at(0, 0), "chest"), (at(1, 0), "conveyor"), (at(2, 0), "conveyor"), (at(3, 0), "conveyor 1"), (at(3, 1), "conveyor 1"), (at(3, 2), "conveyor 1"), (at(3, 3), "chest")].map(|(b, n)| (b, BLOCKS.id(n)));
        for (b, m) in edits {
            s.world.set_block(b, m);
        }
        wired(&mut s, at(4, 1), &edits);
        s.find_old_ends(&edits);
        let log = ITEMS.named("log").unwrap();
        let mut from = vec![None; items::CHEST_SLOTS];
        from[3] = Some(Stack::new(log, 30));
        s.chests.insert(key(at(0, 0)), from);
        if full {
            // (full once the first stacks are on their way)
            for _ in 0..400 {
                wait(&mut s, 0.1);
                if !s.world.belts.is_empty() {
                    break;
                }
            }
            s.chests.insert(key(at(3, 3)), vec![Some(Stack::new(BLOCKS.id("stone"), 64)); items::CHEST_SLOTS]);
        }
        wait(&mut s, 40.0);
        let lying = s.world.belts.stacks().filter(|l| l.item == log).count() as u32;
        let (left, there) = (count(&s.chests[&key(at(0, 0))], "log"), count(&s.chests[&key(at(3, 3))], "log"));
        assert_eq!(left + there + lying, 30, "{left} {there} {lying}");
        if full {
            assert!(lying > 0 && there == 0);
            // a save keeps them where they lie; a belt dug, its own fall beside it
            let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
            assert_eq!(back.world.belts.stacks().count() as u32, lying);
            let held = s.held_now()[&log];
            s.world.set_block(at(3, 2), BLOCKS.id("air"));
            wait(&mut s, 1.0);
            assert!(s.world.rigid.list.iter().any(|b| b.loose.is_some_and(|l| l.stack.item == log)), "{held} {:?}", s.world.belts);
            assert_eq!(s.held_now()[&log], held);
        } else {
            assert_eq!(there, 30, "{left} {lying}");
        }
    }
}

/// A belt takes from a chest only what the machine at its end takes, and never the bucket a boiler behind it holds for its pump.
#[test]
fn a_conveyor_brings_a_machine_only_what_it_takes() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |i: i32| Block { pos: air.pos + glam::IVec3::new(i, 0, 6), ..air };
    let edits = [(at(0), "chest"), (at(1), "conveyor"), (at(2), "conveyor"), (at(3), "crusher")].map(|(b, n)| (b, BLOCKS.id(n)));
    for (b, m) in edits {
        s.world.set_block(b, m);
    }
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut from = vec![None; items::CHEST_SLOTS];
    (from[0], from[1]) = (Some(Stack::new(id("dirt"), 9)), Some(Stack::new(id("cassiterite rubble"), 9)));
    s.chests.insert(key(at(0)), from);
    assert_eq!(s.draw(at(0), 8, Some(at(3))), Some(Stack::new(id("cassiterite rubble"), 8)));
    assert_eq!(s.draw(at(0), 8, None), Some(Stack::new(id("dirt"), 8)));
    fired(&mut s, at(8));
    s.furnaces.get_mut(&key(at(8))).unwrap().slots[engine::furnace::OUT] = Some(Stack::new(id("bucket"), 1));
    assert_eq!(s.draw(at(8), 8, None), None);
}

/// ADR 0475: a prospecting drill on stone and a shaft, a steel bit used on it, cracks the 2 x 2 under itself 64 deep and takes nothing, ore and what is
/// built left as they are; its bit is worn out, and its page saves the ore about the hole to everyone's map, which a save keeps.
#[test]
fn a_prospecting_drill_cracks_its_hole_and_finds_the_ore_beside_it() {
    let (mut s, l) = server_with(2);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32, z: i32| Block { pos: air.pos + glam::IVec3::new(i, j, z), ..air };
    let hole = |z: i32| (0..4).map(move |k| at(k % 2, k / 2, -z));
    let (stone, cracked, coal, dirt) = (BLOCKS.id("stone"), BLOCKS.id("cracked stone"), BLOCKS.id("coal"), BLOCKS.id("dirt"));
    for b in (1..=66).flat_map(hole) {
        s.world.set_block(b, stone);
    }
    s.world.set_block(at(0, 0, -5), coal);
    s.world.set_block(at(1, 1, -1), dirt);
    // a body of coal 10 m beside the hole, 30 m down, and one out of reach
    let kind = engine::ore::MINERALS.kinds.iter().position(|k| k.name == "lead pocket").unwrap() as u16;
    let body = |di: f64, dz: f64| engine::ore::OreBody { kind, face: air.face, at: glam::DVec3::new(air.pos.x as f64 + 0.5 + di, air.pos.y as f64 + 0.5, air.pos.z as f64 + 0.5 - dz), a: 4.0, b: 4.0, h: 4.0, angle: 0.0 };
    // (the first tick's jobs may still hold the body)
    while std::sync::Arc::strong_count(&s.world.bodies[air.body as usize]) > 1 {
        std::thread::yield_now();
    }
    s.world.body_mut(air.body as usize).set_ores(vec![body(14.0, 30.0), body(40.0, 30.0)]);
    s.world.ore_left = None;
    let edits = [(at(0, 0, 0), BLOCKS.id("prospecting drill"))];
    s.world.set_block(edits[0].0, edits[0].1);
    s.note_shafts(&edits);
    fired(&mut s, at(-1, 0, 0));
    for c in &mut s.clients {
        c.phys.pos = s.world.block_centre(at(0, -1, 0));
        c.creative = true;
    }
    let told = |l: &Link<ToServer, ToClient>| drain(l).into_iter().rev().find_map(|m| if let ToClient::Drill { line, found, saved, .. } = m { Some((line, found, saved)) } else { None });
    let bits = |s: &Server| count(&s.clients[0].slots, "steel drill bit");
    s.clients[0].slots[0] = Some(Stack::new(ITEMS.named("steel drill bit").unwrap(), 2));
    s.clients[0].hand = 0;
    s.use_drill(0, at(0, 0, 0));
    assert!(told(&l[0]).unwrap().0.contains("bare stone"), "dirt under one foot");
    wait(&mut s, 10.0);
    assert!(!s.drills_now(at(0, 0, 0)) && s.world.block(at(0, 0, -1)) == stone, "it does not bore from dirt");
    s.world.set_block(at(1, 1, -1), stone);
    assert_eq!(bits(&s), 1, "the bit is in it");
    s.use_drill(0, at(0, 0, 0));
    assert_eq!(bits(&s), 1, "it takes one");
    wait(&mut s, 60.0);
    let deep = (1..=64).take_while(|z| hole(*z).all(|b| [cracked, coal].contains(&s.world.block(b)))).count();
    assert!((10..=21).contains(&deep), "{deep} layers in a minute");
    assert!(s.world.block(at(0, 0, -5)) == coal && s.chests.is_empty() && s.piles.is_empty(), "nothing taken");
    // what someone built stops it until it is gone
    let chest = at(1, 0, -30);
    s.world.set_block(chest, BLOCKS.id("chest"));
    wait(&mut s, 240.0);
    assert_eq!((s.world.block(chest), s.world.block(at(0, 0, -30))), (BLOCKS.id("chest"), stone));
    s.use_drill(0, at(0, 0, 0));
    let (line, found, _) = told(&l[0]).unwrap();
    assert!(line.contains("29 of 64") && line.contains("in the way") && found.is_none(), "{line}");
    s.save_finding(0, at(0, 0, 0));
    assert!(s.findings.is_empty(), "no finding before the hole is done");
    s.world.set_block(chest, stone);
    wait(&mut s, 240.0);
    assert!(s.world.block(at(1, 1, -64)) == cracked && s.world.block(at(0, 0, -65)) == stone, "64 down, no deeper");
    s.use_drill(0, at(0, 0, 0));
    let (_, found, saved) = told(&l[0]).unwrap();
    let found = found.expect("the hole is done");
    assert!(!saved && found.ores.len() == 1 && found.ores[0].gives == "lead", "{found:?}");
    assert!((29..=31).contains(&found.ores[0].depth) && (9..=11).contains(&found.ores[0].off), "{found:?}");
    assert_eq!(found.layers.iter().map(|l| l.1).sum::<u16>(), 64);
    // saved, everyone has it; marked mined out, everyone sees that
    drain(&l[1]);
    s.save_finding(0, at(0, 0, 0));
    s.mark_mined(0, at(0, 0, 0), true);
    let seen: Vec<bool> = drain(&l[1]).into_iter().filter_map(|m| if let ToClient::Findings(v) = m { Some(v[0].mined) } else { None }).collect();
    assert_eq!(seen, [false, true]);
    // saved again (another page open before the mark), the mark stays (the review)
    s.save_finding(0, at(0, 0, 0));
    assert!(s.findings.len() == 1 && s.findings[0].mined);
    // kept beside the save
    let dir = std::env::temp_dir().join(format!("technoape-survey-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("w.sav");
    Server::write_herds(&s.beside(), &path).unwrap();
    let (mut t, _l) = server_with(0);
    t.read_herds(&path);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(t.findings == s.findings && t.drills == s.drills && t.findings[0].mined);
    // taken up, the worn out bit is gone
    s.world.set_block(at(0, 0, 0), AIR);
    s.tick();
    assert!(s.drills.is_empty() && s.piles.is_empty());
}

/// ADR 0402: an ore cart stands under a conveyor and is filled by it, runs down its line with all it carries and stops over a chute, which empties it into
/// a chest; taken up, it spills what is left. A save keeps the carts and what they carry.
#[test]
fn an_ore_cart_carries_from_a_conveyor_to_a_chute() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32, z: i32| Block { pos: air.pos + glam::IVec3::new(i, j, 6 + z), ..air };
    let log = ITEMS.named("log").unwrap();
    // a chest and two belts to the line's head, two blocks down, and its end over a chute and a chest
    let mut edits = vec![(at(0, -3, 2), BLOCKS.id("chest")), (at(0, -2, 2), BLOCKS.id("conveyor 1")), (at(0, -1, 2), BLOCKS.id("conveyor 1"))];
    let line: Vec<Block> = [2, 2, 1, 0, 0, 0, 0].iter().enumerate().map(|(k, z)| at(k as i32, 0, *z)).collect();
    edits.extend(line.iter().map(|b| (Block { pos: b.pos - glam::IVec3::Z, ..*b }, BLOCKS.id("stone"))));
    edits.extend([(at(6, 0, -1), BLOCKS.id("chute")), (at(6, 0, -2), BLOCKS.id("chest"))]);
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_chutes(&edits);
    for b in &line {
        s.world.set_block(*b, BLOCKS.id("rail"));
        let mut changed = vec![(*b, BLOCKS.id("rail"))];
        s.rails(&mut changed);
    }
    wired(&mut s, at(1, -2, 2), &edits);
    s.find_old_ends(&edits);
    let mut from = vec![None; items::CHEST_SLOTS];
    from[0] = Some(Stack::new(log, 24));
    s.chests.insert(key(at(0, -3, 2)), from);
    // put there by hand
    let cart = ITEMS.named("ore cart").unwrap();
    s.clients[0].creative = false;
    s.clients[0].slots[0] = Some(Stack::new(cart, 1));
    s.clients[0].hand = 0;
    s.clients[0].phys.pos = s.world.block_centre(at(0, 1, 2));
    l[0].send(ToServer::Strike(line[0]));
    s.tick();
    assert_eq!((s.carts.len(), s.clients[0].slots[0]), (1, None));
    wait(&mut s, 30.0);
    assert_eq!(s.chests.get(&key(line[0])).map(|c| count(c, "log")), Some(24), "filled where it stands");
    // a save has it all
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!((&back.carts, back.chests.get(&key(line[0]))), (&s.carts, s.chests.get(&key(line[0]))));
    // pushed off
    s.carts[0].v = 2.0 * (engine::rail::ends(s.world.block(line[0])).unwrap()[1].x as f64);
    wait(&mut s, 6.0);
    assert_eq!((s.carts[0].at, s.carts[0].v), (line[6], 0.0), "{:?}", s.carts);
    let there = |s: &Server| s.chests.get(&key(at(6, 0, -2))).map_or(0, |c| count(c, "log"));
    let some = there(&s);
    assert!((4..24).contains(&some) && s.chests.get(&key(line[0])).is_none(), "{some}");
    // taken up half empty: the cart and the rest lie there
    let id = s.carts[0].id;
    s.clients[0].phys.pos = s.world.block_centre(at(6, 1, 0));
    s.use_cart(0, id, true);
    assert!(s.carts.is_empty());
    s.tick();
    let lying = |s: &Server, i: u16| s.world.rigid.list.iter().filter_map(|b| b.loose.as_ref()).filter(|l| l.stack.item == i).map(|l| l.stack.n as u32).sum::<u32>() + s.clients[0].slots.iter().flatten().filter(|t| t.item == i).map(|t| t.n as u32).sum::<u32>();
    assert_eq!((lying(&s, cart), lying(&s, log) + there(&s)), (1, 24));
    assert_eq!(s.item_made.get(&cart).copied().unwrap_or(0), 0, "put down and taken up: none made");
}

/// ADR 0402: a minecart is ridden where it goes and left by the jump, where it is; its rail dug, it lies there and its rider stands.
#[test]
fn a_minecart_takes_its_rider_along() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |i: i32| Block { pos: air.pos + glam::IVec3::new(i, 0, 6), ..air };
    for i in 0..20 {
        s.world.set_block(Block { pos: at(i).pos - glam::IVec3::Z, ..air }, BLOCKS.id("stone"));
        s.world.set_block(at(i), BLOCKS.id("rail"));
    }
    s.carts.push(engine::rail::Cart { id: 7, ore: false, at: at(1), s: 0.5, v: 0.0, rider: None });
    s.clients[0].phys.pos = s.world.block_centre(at(2));
    l[0].send(ToServer::Cart { id: 7, take: false });
    s.tick();
    assert_eq!(s.carts[0].rider, Some(s.clients[0].player.id));
    s.carts[0].v = 4.0;
    wait(&mut s, 2.0);
    let p = engine::rail::place(&s.world, s.carts[0].at, s.carts[0].s).unwrap().0;
    assert!(s.carts[0].at.pos.x > at(6).pos.x && s.clients[0].phys.pos.distance(p) < 0.5, "it rides: {:?}", s.carts);
    s.use_cart(0, 7, true);
    assert_eq!(s.carts.len(), 1, "none takes a cart that is ridden");
    let jump = Input { jump: true, fwd: s.clients[0].phys.fwd.as_vec3().to_array(), ..Default::default() };
    l[0].send(ToServer::Input(jump));
    s.tick();
    s.tick();
    assert!(s.carts[0].rider.is_none() && s.clients[0].seat.is_none() && !s.clients[0].rides);
    assert!(s.clients[0].phys.pos.distance(p) < 1.5, "it stands where the cart was, not where it got in");
    // in again, and the rail goes
    l[0].send(ToServer::Input(Input { jump: false, ..jump }));
    s.tick();
    s.carts[0].v = 0.0;
    s.clients[0].phys.pos = s.world.block_centre(s.carts[0].at);
    s.use_cart(0, 7, false);
    s.tick();
    assert!(s.clients[0].rides);
    s.world.set_block(s.carts[0].at, AIR);
    s.tick();
    assert!(s.carts.is_empty() && s.clients[0].seat.is_none());
}

/// The review of the carts: an ore cart taken up in the tick another rolls into its cell loses nothing; a rail turned under a moving cart does not
/// turn the cart round, and one at rest there is told again; a rider who becomes a spectator, or sits on a chair, has left the cart.
#[test]
fn a_cart_taken_turned_under_or_left_for_a_chair() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32| Block { pos: air.pos + glam::IVec3::new(i, 6 + j, 0), ..air };
    for (i, j) in (0..12).map(|i| (i, 0)).chain([(5, 1), (12, 0), (12, 1)]) {
        s.world.set_block(Block { pos: at(i, j).pos - glam::IVec3::Z, ..air }, BLOCKS.id("stone"));
    }
    (0..12).for_each(|i| s.world.set_block(at(i, 0), BLOCKS.id("rail")));
    let cart = |id: u32, ore: bool, i: i32, s: f64, v: f64| engine::rail::Cart { id, ore, at: at(i, 0), s, v, rider: None };
    let way = engine::rail::ends(BLOCKS.id("rail")).unwrap()[1].x as f64;
    let id = |n: &str| ITEMS.named(n).unwrap();
    s.carts = vec![cart(1, true, 5, 0.5, 0.0), cart(2, true, 4, if way > 0.0 { 0.99 } else { 0.01 }, 4.0 * way)];
    for (i, item) in [(5, "log"), (4, "charcoal")] {
        let mut slots = vec![None; items::CHEST_SLOTS];
        slots[0] = Some(Stack::new(id(item), 9));
        s.chests.insert(key(at(i, 0)), slots);
    }
    s.clients[0].phys.pos = s.world.block_centre(at(5, 1));
    s.use_cart(0, 1, true);
    s.carts();
    assert_eq!(s.carts[0].at, at(5, 0), "rolled in");
    assert_eq!(count(&s.chests[&key(at(5, 0))], "charcoal"), 9);
    s.chests();
    let lies: u32 = s.world.rigid.list.iter().filter_map(|b| b.loose.as_ref()).filter(|l| l.stack.item == id("log")).map(|l| l.stack.n as u32).sum();
    assert_eq!(lies, 9, "what the one taken up held");
    // the line's last rail turned to one laid beside it
    s.chests.clear();
    s.carts = vec![cart(3, false, 11, 0.5, 2.0 * way)];
    s.carts();
    let go = |s: &Server| engine::rail::place(&s.world, s.carts[0].at, s.carts[0].s).unwrap().1 * s.carts[0].v;
    for (b, v) in [(at(11, 1), 0.5), (at(11, -1), -0.5)] {
        s.world.set_block(at(11, 0), BLOCKS.id("rail"));
        s.world.set_block(b, BLOCKS.id("rail"));
        s.carts = vec![cart(3, false, 11, 0.5, v)];
        s.carts_sent = s.carts.clone();
        let was = go(&s);
        let mut changed = vec![(b, BLOCKS.id("rail"))];
        s.rails(&mut changed);
        assert!(changed.iter().any(|c| c.0 == at(11, 0)), "turned");
        assert!(go(&s).dot(was) > 0.0, "it goes on as it went");
        assert!(s.carts != s.carts_sent, "told again");
        s.world.set_block(b, AIR);
    }
    s.carts = vec![cart(4, false, 2, 0.5, 0.0)];
    let board = |s: &mut Server| {
        s.clients[0].phys.pos = s.world.block_centre(at(2, 1));
        s.use_cart(0, 4, false);
        s.tick();
        assert!(s.clients[0].rides && s.carts[0].rider.is_some());
    };
    board(&mut s);
    s.clients[0].spectator = true;
    s.tick();
    assert!(!s.clients[0].rides && s.clients[0].seat.is_none() && s.carts[0].rider.is_none(), "a spectator rides nothing");
    s.clients[0].spectator = false;
    board(&mut s);
    s.world.set_block(at(2, 2), BLOCKS.id("chair"));
    s.use_block(0, at(2, 2), &mut Vec::new());
    s.tick();
    assert!(!s.clients[0].rides && s.clients[0].seat.is_some() && s.carts[0].rider.is_none(), "it sits on the chair");
    drop(l);
}

/// ADR 0402: a boiler turns a dynamo, whose cable lights a lamp and, through a step gear, runs a vacuum pump that empties a tube; the dynamo
/// loads its shaft only while something wants its power, the pump is told working, and with the fire's line cut the lamp goes out. (The
/// pump pumps down to 1 Pa before it seals a tube, [draft]: `cooling`.)
#[test]
fn a_dynamo_lights_a_lamp_and_runs_a_vacuum_pump() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |i: i32| Block { pos: air.pos + glam::IVec3::new(i, 0, 3), ..air };
    let edits = [(at(1), "step gear"), (at(2), "dynamo"), (at(3), "copper cable"), (at(4), "vacuum pump")].map(|(b, n)| (b, BLOCKS.id(n)));
    for (b, m) in edits {
        s.world.set_block(b, m);
    }
    fired(&mut s, at(0));
    s.note_shafts(&edits);
    s.note_power(&edits);
    let id = |n: &str| ITEMS.named(n).unwrap();
    wait(&mut s, 20.0);
    let (free, used) = (s.shaft_speed(at(2)), s.shaft_ledger().used);
    assert_eq!((used, s.power_ledger().made), (0.0, 0.0), "nothing wants it");
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(id("open tube"), 2));
    s.furnaces.insert(key(at(4)), f);
    drain(&l[0]);
    wait(&mut s, 5.0);
    assert!(s.shaft_speed(at(2)) < free && s.shaft_ledger().used > 0.0, "it loads its shaft");
    assert!(drain(&l[0]).into_iter().any(|m| matches!(&m, ToClient::Turning(v) if v.iter().any(|t| t.0 == at(4) && t.1 > 0))), "the pump is told working");
    wait(&mut s, 200.0);
    let f = s.furnaces.get(&key(at(4))).cloned().unwrap_or_default();
    assert_eq!((count(&f.slots, "vacuum tube"), count(&f.slots, "open tube")), (2, 0), "{f:?}");
    wait(&mut s, 2.0);
    assert!(!s.world.turning.contains_key(&at(4)), "no work, no draw");
    let e = s.power_ledger();
    assert!(e.used > 1500.0 && (e.made + e.drawn - e.used - e.lost - e.charged - e.spilled).abs() < 1e-6 * e.made, "{e:?}");
    assert!(e.made < s.shaft_ledger().used, "no more by wire than by shaft");
    // a lamp in the pump's place, and one machine at work beside it: both run off one dynamo
    let pump = [(at(3), BLOCKS.id("vacuum pump"))];
    s.world.set_block(at(3), pump[0].1);
    s.note_power(&pump);
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(id("open tube"), 8));
    s.furnaces.insert(key(at(3)), f);
    let lamp = [(at(4), BLOCKS.id("electric lamp"))];
    s.world.set_block(at(4), lamp[0].1);
    s.note_power(&lamp);
    wait(&mut s, 4.0);
    assert_eq!(s.world.block(at(4)), BLOCKS.id("electric lamp lit"));
    assert_eq!(s.cool.drawn.get(&key(at(3))).copied(), Some(1.0));
    let cut = [(at(1), AIR)];
    s.world.set_block(at(1), AIR);
    s.note_shafts(&cut);
    wait(&mut s, 60.0);
    assert_eq!(s.world.block(at(4)), BLOCKS.id("electric lamp"), "its dynamo stands");
}

/// The world's first circuit is told to everyone (docs/design/progression.md), the second is not, nor one made when all before it are used up.
#[test]
fn the_first_circuit_ends_the_steam_age() {
    let (mut s, l) = server_with(2);
    let bench = s.world.block_at(s.clients[0].phys.pos);
    let bench = Block { pos: bench.pos + glam::IVec3::X, ..bench };
    s.world.set_block(bench, BLOCKS.id("workbench"));
    s.clients[0].bench = Some(bench);
    let id = |n: &str| ITEMS.named(n).unwrap();
    for (k, n) in ["vacuum tube", "copper wire", "vacuum tube", "copper wire", "solder", "copper wire", "planks", "planks", "planks"].into_iter().enumerate() {
        s.clients[0].slots[items::CRAFT_AT + k] = Some(Stack::new(id(n), 2));
    }
    let told = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter(|m| m.told().is_some_and(|t| t.starts_with("The Steam Age is over"))).count();
    s.craft(0, "circuit", 1);
    assert_eq!((count(&s.clients[0].slots, "circuit"), told(&l[0]), told(&l[1])), (1, 1, 1));
    s.craft(0, "circuit", 1);
    assert_eq!((count(&s.clients[0].slots, "circuit"), told(&l[0]), told(&l[1])), (2, 0, 0));
    // all of them built into something, or the server started again: the next is not the first
    wait(&mut s, 2.0);
    s.clients[0].slots.iter_mut().filter(|x| x.is_some_and(|x| x.item == id("circuit"))).for_each(|x| *x = None);
    s.item_made.clear();
    for (k, n) in ["vacuum tube", "copper wire", "vacuum tube", "copper wire", "solder", "copper wire", "planks", "planks", "planks"].into_iter().enumerate() {
        s.clients[0].slots[items::CRAFT_AT + k] = Some(Stack::new(id(n), 1));
    }
    s.clients[0].bench = Some(bench);
    told(&l[0]);
    s.craft(0, "circuit", 1);
    assert_eq!((count(&s.clients[0].slots, "circuit"), told(&l[0]), told(&l[1])), (1, 0, 0));
}

/// The review: in a warped step (a sleep) the world's clock runs ahead of the boiler's fire and the pump's work, so a dynamo charges no store and a
/// pump draws no more than in the second that passed for them; a lamp stays lit.
#[test]
fn a_warped_step_makes_no_free_power() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |i: i32| Block { pos: air.pos + glam::IVec3::new(i, 0, 3), ..air };
    let edits = [(at(1), "step gear"), (at(2), "dynamo"), (at(3), "electric flywheel"), (at(4), "electric lamp"), (at(5), "vacuum pump")].map(|(b, n)| (b, BLOCKS.id(n)));
    for (b, m) in edits {
        s.world.set_block(b, m);
    }
    fired(&mut s, at(0));
    s.note_shafts(&edits);
    s.note_power(&edits);
    wait(&mut s, 20.0);
    let warp = |s: &mut Server| {
        let (e, l) = (s.stored_energy(), s.power_ledger());
        s.elec.t -= 1800.0;
        wait(s, 1.0);
        (s.stored_energy() - e, s.power_ledger().used - l.used)
    };
    let (gained, _) = warp(&mut s);
    assert!(gained > 0.0 && gained < 250.0, "{gained} J in a second");
    assert_eq!(s.world.block(at(4)), BLOCKS.id("electric lamp lit"));
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(ITEMS.named("open tube").unwrap(), 8));
    s.furnaces.insert(key(at(5)), f);
    wait(&mut s, 3.0);
    let (_, used) = warp(&mut s);
    assert!((60.0 * 1801.0 - 1.0..60.0 * 1801.0 + 110.0).contains(&used), "the lamp's all night, the pump's a second: {used}");
}

/// The tick's parts in a working base (TICK_LAPS, `Laps`): 20 campfires smelting, a steel boiler with a generator at each axle and
/// 200 m of cable in two networks to 40 lamps and 4 vacuum pumps at work, a pump on a wheel's shaft into 200 pipes and a burning
/// boiler's steam in 100 more, four wheel-driven lines of 7 shaft parts with their crushers fed by chutes and a fifth chute into a
/// fire, 20 piles and 2 survival players among it: 600 ticks, the `tick_laps` line on stderr. Run:
/// `cargo test --profile play -p server the_ticks_cost_in_a_base -- --ignored --nocapture`.
#[test]
#[ignore]
fn the_ticks_cost_in_a_base() {
    let (mut s, _l) = server_with(2);
    let (_, air) = on_land(&s);
    let at = |di: i32, dj: i32, dz: i32| Block { pos: air.pos + glam::IVec3::new(di, dj, dz), ..air };
    let id = |n: &str| ITEMS.named(n).unwrap();
    let mut edits: Vec<(Block, u16)> = Vec::new();
    // the campfires, smelting crushed ore in a crucible
    let fires: Vec<Block> = (0..20).map(|k| at(2 * k - 20, -12, 2)).collect();
    for &b in &fires {
        edits.push((b, BLOCKS.id("campfire")));
        let mut f = Furnace { heat: 1100.0, ..Default::default() };
        f.slots[CRUCIBLE] = Some(Stack::new(id("crucible"), 1));
        f.slots[FUEL] = Some(Stack::new(id("charcoal"), 64));
        f.slots[IN] = Some(Stack::new(id("crushed chalcopyrite"), 16));
        s.furnaces.insert(key(b), f);
    }
    // a chute feeding the first one charcoal from a chest
    edits.extend([(at(-20, -12, 3), BLOCKS.id("chute")), (at(-20, -12, 4), BLOCKS.id("chest"))]);
    let mut chest = vec![None; items::CHEST_SLOTS];
    chest[0] = Some(Stack::new(id("charcoal"), 64));
    s.chests.insert(key(at(-20, -12, 4)), chest);
    // four lines: a crusher, five shafts and a wheel along +i, a chute from a chest of rubble over the crusher
    let mut crushers = Vec::new();
    for n in 0..4 {
        let j = -20 - 3 * n;
        crushers.push(at(-20, j, 2));
        edits.push((at(-20, j, 2), BLOCKS.id("crusher")));
        edits.extend((1..6).map(|i| (at(-20 + i, j, 2), BLOCKS.id("wooden shaft"))));
        edits.extend([(at(-14, j, 2), BLOCKS.id("water wheel")), (at(-20, j, 3), BLOCKS.id("chute")), (at(-20, j, 4), BLOCKS.id("chest"))]);
        let mut chest = vec![None; items::CHEST_SLOTS];
        chest[0] = Some(Stack::new(id("malachite rubble"), 64));
        s.chests.insert(key(at(-20, j, 4)), chest);
    }
    // a pump on a wheel's shaft over a pool, into 200 pipes laid in rows joined at their ends
    let pump = at(-20, 12, 4);
    edits.extend([(pump, BLOCKS.id("pump")), (at(-19, 12, 4), BLOCKS.id("wooden shaft")), (at(-18, 12, 4), BLOCKS.id("water wheel"))]);
    let rows = |di: i32, dj: i32, dz: i32, len: i32, n: usize| -> Vec<Block> {
        let mut v = Vec::new();
        for r in 0.. {
            let row: Vec<i32> = if r % 2 == 0 { (0..len).collect() } else { (0..len).rev().collect() };
            v.extend(row.iter().map(|&i| at(di + i, dj + 2 * r, dz)));
            v.push(at(di + if r % 2 == 0 { len - 1 } else { 0 }, dj + 2 * r + 1, dz));
            if v.len() >= n {
                break;
            }
        }
        v.truncate(n);
        v
    };
    let water_pipes = rows(-20, 13, 4, 40, 200);
    edits.extend(water_pipes.iter().map(|&b| (b, BLOCKS.id("copper pipe"))));
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    let pool = Block { pos: pump.pos - glam::IVec3::Z * 3, ..pump };
    for d in [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y, -glam::IVec3::Z] {
        s.world.set_block(Block { pos: pool.pos + d, ..pool }, BLOCKS.id("stone"));
    }
    {
        let World { bodies, edits, water, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, *time);
        assert!(water.pour_kind(&g, World::col(pool), pool.pos.z, 2 * engine::liquid::U, engine::fluids::WATER));
    }
    s.note_shafts(&edits);
    s.note_chutes(&edits);
    s.note_pipes(&edits);
    s.shafts.stream = Some(engine::shaft::stream(2.0, 0.002));
    for &b in &crushers {
        let mut c = Furnace::default();
        c.slots[IN] = Some(Stack::new(id("malachite rubble"), 64));
        s.furnaces.insert(key(b), c);
    }
    // a burning boiler's steam in 100 pipes
    boiler_burning(&mut s, at(0, 30, 4), engine::liquid::U);
    let steam: Vec<(Block, u16)> = rows(0, 31, 4, 25, 100).into_iter().map(|b| (b, BLOCKS.id("copper pipe"))).collect();
    for &(b, m) in &steam {
        s.world.set_block(b, m);
    }
    s.note_pipes(&steam);
    // the steel boiler, a generator in each side, each with 25 m of cable and 25 branches of 3 m: 20 lamps and 2 pumps at their ends
    let heart = at(0, 0, 8);
    let (gen, v, i) = (BLOCKS.id("generator"), BLOCKS.id("safety valve"), BLOCKS.id("boiler intake"));
    steel_boiler_with(&mut s, heart, 0, |d, m| m == gen && d.x == 1 && d.y.abs() == 1 && d.z == 0 || m == v || m == i);
    let p = glam::IVec3::X;
    let mut wires = Vec::new();
    let mut pumps = Vec::new();
    for sd in [1, -1] {
        for k in 2..27 {
            let c = beside(heart, sd * k).pos;
            wires.push((Block { pos: c, ..heart }, BLOCKS.id("copper cable")));
            wires.extend((1..4).map(|q| (Block { pos: c + p * q, ..heart }, BLOCKS.id("copper cable"))));
            let end = Block { pos: c + p * 4, ..heart };
            match k {
                2..22 => wires.push((end, BLOCKS.id("electric lamp"))),
                22 | 23 => {
                    wires.push((end, BLOCKS.id("vacuum pump")));
                    pumps.push(end);
                }
                _ => {}
            }
        }
    }
    for &(b, m) in &wires {
        s.world.set_block(b, m);
    }
    s.note_power(&wires);
    for &b in &pumps {
        let mut f = Furnace::default();
        f.slots[IN] = Some(Stack::new(id("open tube"), 64));
        s.furnaces.insert(key(b), f);
    }
    // 20 piles of logs, and the two players standing among it all
    for k in 0..20 {
        s.piles.insert(key(at(2 * k - 20, -5, 0)), Pile { slots: vec![Some(Stack::new(id("log"), 5))], wait: (0, 0) });
    }
    for n in 0..2 {
        assert!(!s.clients[n].creative);
        s.clients[n].phys.pos = s.world.block_centre(at(-4 + 8 * n as i32, -8, 1));
    }
    let inlets = engine::boiler::inlets(&s.world, heart);
    let top = |s: &mut Server| {
        s.pipe_net();
        for c in &inlets {
            let u = s.pipes.net.units(*c).unwrap();
            s.pipes.net.add(*c, engine::pipes::TANK - u);
        }
    };
    // (the networks found and the steam up first)
    for _ in 0..10 {
        top(&mut s);
        wait(&mut s, 1.0);
    }
    s.laps = Some(Laps::default());
    for t in 0..600 {
        if t % 20 == 0 {
            top(&mut s);
        }
        s.tick();
    }
    let lit = wires.iter().filter(|w| [BLOCKS.id("electric lamp lit"), BLOCKS.id("electric lamp dim")].contains(&s.world.block(w.0))).count();
    let burning = fires.iter().filter(|f| s.furnaces.get(&key(**f)).is_some_and(|f| f.burning())).count();
    let steamed = steam.iter().filter(|p| s.pipes.net.steam_bar(p.0).is_some_and(|b| b > 0)).count();
    let watered = water_pipes.iter().filter(|p| s.pipes.net.units(**p).is_some_and(|u| u > 0)).count();
    let turning = edits.iter().filter(|e| s.shaft_speed(e.0) > 0.0).count();
    let working = pumps.iter().chain(&crushers).filter(|b| s.world.turning.contains_key(*b)).count();
    eprintln!("power made {:.0} J, near gas cells {}", s.power_ledger().made, s.gas.len());
    eprintln!("lamps lit or dim {lit} of 40, fires burning {burning} of 20, pipes with steam {steamed} of 100, with water {watered} of 200, shaft parts turning {turning}, pumps and crushers told working {working} of 8, piles {}, players {}", s.piles.len(), s.clients.len());
    drop(s.laps.take());
}

/// The sorter ([draft]): the place button with planks in hand sets its filter (one plank shown on it); on a turning line it sends
/// the planks off its side into the chest there and carries the logs straight on into the chest at the end; the choice is saved.
#[test]
fn a_sorter_sends_its_chosen_item_aside_and_the_rest_straight_on() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32| Block { pos: air.pos + glam::IVec3::new(i, j, 6), ..air };
    let sorter = at(2, 0);
    // (turn 0 runs along +i; its side, the tray's, is +j; the flywheel runs the line)
    let edits = [(at(0, 0), "chest"), (at(1, 0), "conveyor"), (sorter, "sorter"), (at(3, 0), "conveyor"), (at(4, 0), "chest"), (at(2, 1), "chest"), (at(3, -1), "conveyor 1")].map(|(b, n)| (b, BLOCKS.id(n)));
    for (b, m) in edits {
        s.world.set_block(b, m);
    }
    wired(&mut s, at(4, -1), &edits);
    s.find_old_ends(&edits);
    let (log, planks) = (ITEMS.named("log").unwrap(), ITEMS.named("planks").unwrap());
    let c = &mut s.clients[0];
    c.phys.pos = s.world.block_centre(at(2, -1));
    (c.hand, c.slots[0]) = (0, Some(Stack::new(planks, 3)));
    l[0].send(ToServer::Use(sorter));
    s.tick();
    assert_eq!(s.shown(sorter).unwrap()[0], Some(Stack::new(planks, 1)), "the filter set from the hand");
    // (and gone, so it picks up nothing the belts carry)
    s.clients.clear();
    let mut from = vec![None; items::CHEST_SLOTS];
    (from[0], from[1]) = (Some(Stack::new(log, 16)), Some(Stack::new(planks, 16)));
    s.chests.insert(key(at(0, 0)), from);
    wait(&mut s, 60.0);
    let (aside, ahead) = (s.chests.get(&key(at(2, 1))).cloned().unwrap_or_default(), s.chests.get(&key(at(4, 0))).cloned().unwrap_or_default());
    assert_eq!((count(&aside, "planks"), count(&aside, "log")), (16, 0), "aside: {aside:?}");
    assert_eq!((count(&ahead, "planks"), count(&ahead, "log")), (0, 16), "ahead: {ahead:?}");
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.shown(sorter).unwrap()[0], Some(Stack::new(planks, 1)), "the filter is saved");
}

/// [draft] One chest of all the parts over one belt keeps an assembler going: no part fills the line while another is wanted, though the first alone
/// would fill it four times over; and what stood in the way of it, an ape's own stack of another wood, is left.
#[test]
fn one_belt_of_mixed_parts_never_jams_an_assembler() {
    let (mut s, l) = server_with(1);
    let b = super::power::machines_at(&mut s, &l[0], &[(4, 0, 1, "electric flywheel"), (0, 0, 0, "chest"), (1, 0, 0, "conveyor"), (2, 0, 0, "conveyor"), (3, 0, 0, "conveyor"), (4, 0, 0, "assembler"), (5, 0, 0, "conveyor"), (6, 0, 0, "chest")]);
    super::funnels::fit(&mut s, &b);
    for k in [2, 3, 4, 6] {
        assert!(engine::belt::runs(s.world.block(b[k])).is_some());
    }
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: b[5].pos + glam::IVec3::Y * 2, ..b[5] });
    l[0].send(ToServer::Choose { at: b[5], cast: Some("conveyor".into()) });
    let mut chest = vec![None; items::CHEST_SLOTS];
    for (k, (n, c)) in [("iron plate", 64), ("iron plate", 64), ("leather", 6), ("copper wire", 12), ("wooden shaft", 6)].into_iter().enumerate() {
        chest[k] = Some(Stack::new(ITEMS.named(n).unwrap(), c));
    }
    s.chests.insert(key(b[1]), chest);
    s.tick();
    let secs = engine::recipes::RECIPES.assembly["conveyor"][0].secs as usize;
    for _ in 0..(6 * secs + 20) * TICK_HZ as usize {
        s.tick();
    }
    let got = s.chests.get(&key(b[7])).cloned().unwrap_or_default();
    assert_eq!(count(&got, "conveyor"), 24, "{got:?}; {:?}; {:?}", s.furnaces.get(&key(b[5])), s.world.belts);
}

/// [draft] A sorter with no filter splits: one aside, one straight on; where one way is full all of it goes the other. What it lets by waits on neither.
#[test]
fn a_sorter_without_a_filter_splits_evenly() {
    let (mut s, _l) = server_with(1);
    s.clients.clear();
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32| Block { pos: air.pos + glam::IVec3::new(i, j, 6), ..air };
    for (b, n) in [(at(0, 0), "chest"), (at(1, 0), "conveyor"), (at(2, 0), "sorter"), (at(3, 0), "conveyor"), (at(4, 0), "chest"), (at(2, 1), "conveyor 1"), (at(2, 2), "chest")] {
        s.world.set_block(b, BLOCKS.id(n));
        if n != "chest" {
            s.world.turning.insert(b, engine::shaft::LEVEL1);
        }
    }
    super::funnels::fit(&mut s, &[at(0, 0), at(1, 0), at(3, 0), at(4, 0), at(2, 1), at(2, 2)]);
    let log = ITEMS.named("log").unwrap();
    let mut from = vec![None; items::CHEST_SLOTS];
    from[0] = Some(Stack::new(log, 40));
    s.chests.insert(key(at(0, 0)), from.clone());
    let run = |s: &mut Server, secs: f64| (0..(secs * TICK_HZ) as usize).for_each(|_| {
        s.tick += 1;
        s.conveyors();
    });
    let got = |s: &Server, b: Block| s.chests.get(&key(b)).map_or(0, |c| count(c, "log"));
    // eight a second at this pace, and four metres to go
    run(&mut s, 10.0);
    assert_eq!((got(&s, at(4, 0)), got(&s, at(2, 2))), (20, 20));
    s.chests.insert(key(at(2, 2)), vec![Some(Stack::new(BLOCKS.id("stone"), 64)); items::CHEST_SLOTS]);
    s.chests.insert(key(at(0, 0)), from);
    run(&mut s, 25.0);
    let waits = s.world.belts.stacks().count() as u32;
    assert!((6..=8).contains(&waits), "{waits} on the full side");
    assert_eq!(got(&s, at(4, 0)), 60 - waits);
    // (and the other way: with the chest at the end full too long, the line past the sorter filled up, the side is still served)
    let stone = vec![Some(Stack::new(BLOCKS.id("stone"), 64)); items::CHEST_SLOTS];
    s.world.belts = Default::default();
    s.chests.insert(key(at(4, 0)), stone);
    s.chests.insert(key(at(2, 2)), vec![None; items::CHEST_SLOTS]);
    let mut from = vec![None; items::CHEST_SLOTS];
    from[0] = Some(Stack::new(log, 64));
    s.chests.insert(key(at(0, 0)), from);
    run(&mut s, 30.0);
    // (what lies on the belt past the sorter and on it stays: eight and two a lane)
    let side = got(&s, at(2, 2));
    assert!(side >= 64 - 8 - 4, "{side} of 64");
}

/// [draft] A shredder at the left of a sorter with nothing set destroys only what has no room further on, so the line runs on when its chest is full; with
/// no power it takes nothing and the line waits. What it took is counted, on a slow line and a fast one.
#[test]
fn a_shredder_takes_only_what_has_no_room_further_on() {
    for belt in ["conveyor", "fast conveyor"] {
        let (mut s, l) = server_with(1);
        let b = super::power::machines_at(&mut s, &l[0], &[(1, -1, 0, "electric flywheel"), (0, 0, 0, "chest"), (1, 0, 0, belt), (2, 0, 0, "sorter"), (3, 0, 0, belt), (4, 0, 0, "chest"), (2, 1, 0, "shredder")]);
        super::funnels::fit(&mut s, &b);
        s.clients.clear();
        let log = ITEMS.named("log").unwrap();
        let (from, to, shredder) = (key(b[1]), key(b[5]), b[6]);
        s.chests.insert(from, (0..items::CHEST_SLOTS).map(|k| (k < 3).then(|| Stack::new(log, 64))).collect());
        // (room for 100 more)
        let mut slots = vec![Some(Stack::new(BLOCKS.id("stone"), 64)); items::CHEST_SLOTS];
        (slots[0], slots[1]) = (None, Some(Stack::new(log, 28)));
        s.chests.insert(to, slots);
        let (m, got) = (s.matter(), |s: &Server, k: PileKey| s.chests.get(&k).map_or(0, |c| count(c, "log")));
        let gone = |s: &Server| (s.matter_out.get("shredded").copied().unwrap_or(0.0) / engine::recipes::mass(log)).round() as u32;
        // while there is room nothing goes aside, though the line is dense
        while got(&s, to) < 120 {
            s.tick();
            assert_eq!(gone(&s), 0, "{belt}: {} in the chest", got(&s, to));
            assert!(s.tick < 60 * TICK_HZ as u64);
        }
        wait(&mut s, 30.0);
        let lies = s.world.belts.stacks().count() as u32;
        assert_eq!((got(&s, from), got(&s, to)), (0, 128), "{belt}");
        assert!(lies <= 18 && gone(&s) == 192 - 100 - lies, "{belt}: {} gone, {lies} on the belts", gone(&s));
        assert!((s.matter() - m).abs() < 1e-6 * m, "{} was {m}", s.matter());
        assert!(s.elec.share(key(shredder)) > 0.9);
        let ledger = s.item_ledger();
        assert!(ledger.iter().any(|&(i, held, made)| i == log && held == made + 192 + 28), "what was put in by hand alone is not booked: {ledger:?}");
        assert_eq!(s.does(shredder), Some(crate::factory::Does::Works));
        // no power: it takes nothing, and says so
        s.world.set_block(b[0], AIR);
        wait(&mut s, 2.0);
        assert!(!s.takes_one(shredder, Stack::new(log, 1)));
        assert_eq!(s.fill(shredder, Stack::new(log, 5)), 5);
        assert_eq!(s.stands_still(shredder), Some((engine::factory::Why::NoPower, 0)));
    }
}

/// The review: while its chest has room a line destroys nothing, though it stands: where another belt joins it, where its next belt has no power, and
/// where a fast belt runs into a slow one. A belt to the shredder is as good as one beside the sorter; and with a second sorter on the way, only what
/// has stood for a while goes.
#[test]
fn a_line_that_only_waits_is_not_shredded() {
    let log = ITEMS.named("log").unwrap();
    let gone = |s: &Server| (s.matter_out.get("shredded").copied().unwrap_or(0.0) / engine::recipes::mass(log)).round() as u32;
    let run = |more: &[(i32, i32, i32, &str)], last: &str, full: bool, secs: f64, change: &dyn Fn(&mut Server, &[Block])| {
        let (mut s, l) = server_with(1);
        let mut put = vec![(1, -1, 0, "electric flywheel"), (0, 0, 0, "chest"), (1, 0, 0, "fast conveyor"), (2, 0, 0, "sorter"), (3, 0, 0, "conveyor"), (4, 0, 0, last), (5, 0, 0, "chest")];
        put.extend(more);
        let b = super::power::machines_at(&mut s, &l[0], &put);
        super::funnels::fit(&mut s, &b);
        s.clients.clear();
        let fill = |n: usize| (0..items::CHEST_SLOTS).map(|k| (k < n).then(|| Stack::new(log, 64))).collect::<Vec<_>>();
        for c in b.iter().filter(|c| s.world.block(**c) == BLOCKS.id("chest")).copied().collect::<Vec<_>>() {
            s.chests.insert(key(c), if c == b[6] { if full { fill(items::CHEST_SLOTS) } else { Vec::from([None; items::CHEST_SLOTS]) } } else { fill(4) });
        }
        for _ in 0..(secs * TICK_HZ) as usize {
            change(&mut s, &b);
            s.tick();
        }
        gone(&s)
    };
    let beside = (2, 1, 0, "shredder");
    let none = |_: &mut Server, _: &[Block]| {};
    assert_eq!(run(&[beside], "conveyor", false, 40.0, &none), 0, "fast into slow");
    assert_eq!(run(&[beside, (4, -1, 0, "fast conveyor 1"), (4, -2, 0, "chest")], "conveyor", false, 40.0, &none), 0, "another belt joins it");
    let held = |s: &mut Server, b: &[Block]| drop(s.world.turning.remove(&b[5]));
    assert_eq!(run(&[beside], "conveyor", false, 20.0, &held), 0, "a belt that stands");
    // full it is, by a belt to the shredder too
    let by_belt = [(2, 1, 0, "conveyor 1"), (2, 2, 0, "conveyor 1"), (2, 3, 0, "shredder")];
    assert_eq!(run(&by_belt, "conveyor", false, 10.0, &none), 0, "a belt to it");
    assert!(run(&by_belt, "conveyor", true, 40.0, &none) > 100, "a belt to it, the chest full");
    // two sorters in a row, neither set, each with its shredder
    let two = [beside, (4, 1, 0, "shredder")];
    assert_eq!(run(&two, "sorter", false, 40.0, &none), 0, "two sorters");
    let went = run(&two, "sorter", true, 40.0, &none);
    assert!(went > 100, "two sorters, the chest full: {went}");
}

/// [draft] A chute and a funnel feed a shredder too, and nothing comes out of it again.
#[test]
fn chutes_and_funnels_feed_a_shredder() {
    let (mut s, l) = server_with(1);
    let b = super::power::machines_at(&mut s, &l[0], &[(0, 0, 0, "shredder"), (1, 0, 0, "electric flywheel"), (0, 0, 1, "chute"), (0, 0, 2, "chest"), (0, 0, -1, "chest"), (-3, 0, 0, "chest"), (-2, 0, 0, "conveyor"), (-1, 0, 0, "conveyor"), (-1, 0, 1, "funnel in")]);
    s.clients.clear();
    s.note_chutes(&[(b[2], BLOCKS.id("chute"))]);
    let log = ITEMS.named("log").unwrap();
    super::funnels::fit(&mut s, &b[5..7]);
    for c in [b[3], b[5]] {
        s.chests.insert(key(c), vec![Some(Stack::new(log, 10)); 1]);
    }
    // (a funnel laid on the belt turns to the shredder)
    assert_eq!(engine::belt::funnel(engine::belt::lay_funnel(&s.world, b[8], 1, None)).map(|f| f.back), Some(b[0].pos - b[7].pos));
    wait(&mut s, 12.0);
    assert!(s.chests.get(&key(b[3])).is_none_or(|c| count(c, "log") == 0), "{:?}", s.chests.get(&key(b[3])));
    assert!((s.matter_out["shredded"] - 20.0 * engine::recipes::mass(log)).abs() < 1e-9);
    assert!(s.may_leave(b[0]).is_empty() && !s.pass(b[0], b[4]));
}

/// On a fast line a sorter with nothing set still sends all aside once the way on is full, one and a half times what a plain line brings, and
/// loses nothing.
#[test]
fn a_sorter_on_a_fast_line_keeps_up_and_never_jams() {
    let (mut s, _l) = server_with(1);
    s.clients.clear();
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32| Block { pos: air.pos + glam::IVec3::new(i, j, 6), ..air };
    for (b, n) in [(at(0, 0), "chest"), (at(1, 0), "fast conveyor"), (at(2, 0), "sorter"), (at(3, 0), "fast conveyor"), (at(4, 0), "chest"), (at(2, 1), "fast conveyor 1"), (at(2, 2), "chest")] {
        s.world.set_block(b, BLOCKS.id(n));
        if n != "chest" {
            s.world.turning.insert(b, engine::shaft::LEVEL1 + 2);
        }
    }
    super::funnels::fit(&mut s, &[at(0, 0), at(1, 0), at(3, 0), at(4, 0), at(2, 1), at(2, 2)]);
    let log = ITEMS.named("log").unwrap();
    let logs = |n: usize| (0..items::CHEST_SLOTS).map(|k| (k < n).then(|| Stack::new(log, 64))).collect::<Vec<_>>();
    let stone = vec![Some(Stack::new(BLOCKS.id("stone"), 64)); items::CHEST_SLOTS];
    let run = |s: &mut Server, secs: f64| (0..(secs * TICK_HZ) as usize).for_each(|_| {
        s.tick += 1;
        s.conveyors();
    });
    let got = |s: &Server, b: Block| s.chests.get(&key(b)).map_or(0, |c| count(c, "log"));
    let lies = |s: &Server| s.world.belts.stacks().count() as u32;
    // both ways full, then the side opens
    s.chests.insert(key(at(0, 0)), logs(8));
    s.chests.insert(key(at(4, 0)), stone.clone());
    s.chests.insert(key(at(2, 2)), stone);
    run(&mut s, 5.0);
    s.chests.insert(key(at(2, 2)), vec![None; items::CHEST_SLOTS]);
    run(&mut s, 10.0);
    let side = got(&s, at(2, 2));
    eprintln!("{} a second aside", side as f64 / 10.0);
    assert!(side > 240, "{side} in ten seconds");
    assert_eq!(got(&s, at(0, 0)) + side + lies(&s), 8 * 64);
}

/// The lift ([draft]): used without power it says so; powered, it carries the ape sitting on its floor up its shaft at 2 m/s to the
/// next stop (a floor beside the shaft four layers up), the platform block going with it, and stands it on the lift there; used
/// again it goes back down to the shaft's end.
#[test]
fn a_lift_carries_its_rider_to_the_next_floor_and_back() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32, k: i32| Block { pos: air.pos + glam::IVec3::new(i, j, k), ..air };
    for k in 0..10 {
        for (i, j) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            s.world.set_block(at(i, j, k), 0);
        }
    }
    s.world.set_block(at(0, 0, -1), BLOCKS.id("stone"));
    s.world.set_block(at(1, 0, 4), BLOCKS.id("stone"));
    let lift = at(0, 0, 0);
    s.world.set_block(lift, BLOCKS.id("lift"));
    let up = phys::up(&s.world, s.world.block_centre(lift));
    let on = |s: &mut Server, b: Block| {
        let p = s.world.block_centre(b) + up * 0.5;
        (s.clients[0].phys.pos, s.clients[0].player.pos) = (p, p.to_array());
    };
    on(&mut s, lift);
    l[0].send(ToServer::Use(lift));
    s.tick();
    assert!(s.clients[0].seat.is_none() && drain(&l[0]).iter().any(|m| m.told().is_some_and(|t| t.contains("no power"))));
    // (its power at the shaft's foot: a charged flywheel under it)
    let fly = [(at(0, 0, -1), BLOCKS.id("electric flywheel"))];
    s.world.set_block(fly[0].0, fly[0].1);
    s.note_power(&fly);
    s.restore_charges(&[(fly[0].0, 9.0e6)]);
    s.world.set_block(lift, BLOCKS.id("lift lit"));
    l[0].send(ToServer::Use(lift));
    s.tick();
    let h = |s: &Server| (s.clients[0].phys.pos - s.world.block_centre(lift)).dot(up);
    assert!(s.clients[0].seat.is_some(), "it sits on the lift");
    let h0 = h(&s);
    // (the rider's own steps keep it on the lift: a lift is no chair)
    l[0].send(ToServer::Steps { first: s.clients[0].acked + 1, inputs: vec![Input::default(); 20] });
    for _ in 0..20 {
        s.tick();
    }
    assert!(s.clients[0].seat.is_some(), "still riding");
    let rose = h(&s) - h0;
    assert!((rose - crate::lifts::SPEED).abs() < 0.3, "2 m in a second: {rose}");
    for _ in 0..40 {
        s.tick();
    }
    let top = at(0, 0, 4);
    assert!(crate::lifts::is_lift(s.world.block(top)) && !crate::lifts::is_lift(s.world.block(lift)), "the platform went up");
    assert!(s.clients[0].seat.is_none() && (h(&s) - 4.5).abs() < 0.3, "standing on it at the floor: {}", h(&s));
    on(&mut s, top);
    s.world.set_block(top, BLOCKS.id("lift lit"));
    l[0].send(ToServer::Use(top));
    for _ in 0..60 {
        s.tick();
    }
    assert!(crate::lifts::is_lift(s.world.block(lift)) && s.clients[0].seat.is_none(), "and down again");
}

/// The review: a lift neither rides into a player, nor carries its rider on through a block put in its way, nor
/// overwrites what stands in its shaft (a torch, a plant, water: it stops under any cell that is not air).
#[test]
fn a_lift_waits_for_a_player_stops_at_a_block_and_breaks_nothing() {
    let (mut s, l) = server_with(2);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32, k: i32| Block { pos: air.pos + glam::IVec3::new(i, j, k), ..air };
    let shaft = |s: &mut Server| {
        for k in 0..10 {
            for (i, j) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                s.world.set_block(at(i, j, k), 0);
            }
        }
        // (its power at the shaft's foot: a charged flywheel)
        let fly = [(at(0, 0, -1), BLOCKS.id("electric flywheel"))];
        s.world.set_block(fly[0].0, fly[0].1);
        s.note_power(&fly);
        s.restore_charges(&[(fly[0].0, 9.0e6)]);
        s.world.set_block(at(1, 0, 4), BLOCKS.id("stone"));
    };
    let up = phys::up(&s.world, s.world.block_centre(at(0, 0, 0)));
    let stand = |s: &mut Server, c: usize, b: Block| {
        let p = s.world.block_centre(b) + up * 0.5;
        (s.clients[c].phys.pos, s.clients[c].player.pos) = (p, p.to_array());
    };
    let go = |s: &mut Server, b: Block, ticks: usize| {
        s.world.set_block(b, BLOCKS.id("lift lit"));
        stand(s, 0, b);
        l[0].send(ToServer::Use(b));
        s.tick();
        l[0].send(ToServer::Steps { first: s.clients[0].acked + 1, inputs: vec![Input::default(); ticks] });
        for _ in 0..ticks {
            s.tick();
        }
    };
    let lift_at = |s: &Server| (-1..10).find(|&k| crate::lifts::is_lift(s.world.block(at(0, 0, k))));
    let h = |s: &Server| (s.clients[0].phys.pos - s.world.block_centre(at(0, 0, 0))).dot(up);
    // (3) a torch in the shaft: no ride through it, the torch kept
    shaft(&mut s);
    s.clients[1].phys.pos = s.world.block_centre(at(5, 5, 8));
    s.world.set_block(at(0, 0, 3), BLOCKS.id("torch"));
    go(&mut s, at(0, 0, 0), 60);
    assert_eq!((lift_at(&s), s.world.block(at(0, 0, 3))), (Some(0), BLOCKS.id("torch")), "stops under a torch, which stays");
    // (2) a block put at the stop mid-ride: the rider stands where the lift had come to, not in the block
    shaft(&mut s);
    go(&mut s, at(0, 0, 0), 12);
    assert!(s.clients[0].seat.is_some(), "riding");
    s.world.set_block(at(0, 0, 4), BLOCKS.id("stone"));
    for _ in 0..50 {
        s.tick();
    }
    let stop = lift_at(&s);
    assert!(s.clients[0].seat.is_none() && s.world.block(at(0, 0, 4)) == BLOCKS.id("stone"), "stopped, the stone kept");
    assert!(stop.is_some_and(|k| k < 4 && (h(&s) - (k as f64 + 0.5)).abs() < 0.3), "standing on the lift at layer {stop:?}: {}", h(&s));
    // (1) a player standing at the bottom of the shaft: the lift waits over it
    shaft(&mut s);
    s.world.set_block(at(0, 0, 0), 0);
    let feet = s.world.block_centre(at(0, 0, 0)) - up * 0.45;
    (s.clients[1].phys.pos, s.clients[1].player.pos) = (feet, feet.to_array());
    go(&mut s, at(0, 0, 4), 60);
    assert_eq!(lift_at(&s), Some(2), "waits over the player's head");
    assert!(s.clients[0].seat.is_some(), "still riding");
    s.clients[1].phys.pos = s.world.block_centre(at(5, 5, 8));
    l[0].send(ToServer::Steps { first: s.clients[0].acked + 1, inputs: vec![Input::default(); 30] });
    for _ in 0..30 {
        s.tick();
    }
    assert!(lift_at(&s) == Some(0) && s.clients[0].seat.is_none(), "and on down when it has gone");
}

/// [draft] A sorter's filter of a bucket picks by what it holds too: an empty bucket's takes no full one, a bucket of water's only
/// buckets of water (any amount), never one of molten tin.
#[test]
fn a_sorter_filter_of_a_bucket_picks_by_its_fluid() {
    let (mut s, _l) = server_with(1);
    s.clients.clear();
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32| Block { pos: air.pos + glam::IVec3::new(i, j, 6), ..air };
    let sorter = at(2, 0);
    for (b, n) in [(sorter, "sorter"), (at(3, 0), "conveyor"), (at(2, 1), "chest")] {
        s.world.set_block(b, BLOCKS.id(n));
    }
    for b in [sorter, at(3, 0)] {
        s.world.turning.insert(b, engine::shaft::LEVEL1);
    }
    let steel = ITEMS.named("steel bucket").unwrap();
    let fluids = engine::fluids::FLUIDS.now();
    let holding = |kind: &str, units: i64| Stack { payload: items::bucket_payload(fluids.kind(kind).unwrap(), units, 300.0), ..Stack::new(steel, 1) };
    let (empty, water, tin) = (Stack::new(steel, 1), holding("water", 4000), holding("molten tin", 100));
    let (mid, next) = (s.world.block_centre(sorter), s.world.block_centre(at(3, 0)));
    let up = phys::up(&s.world, mid);
    let aside = |s: &mut Server, filter: Stack, thrown: Stack| {
        s.chests.insert(key(sorter), vec![Some(filter)]);
        s.chests.insert(key(at(2, 1)), vec![None; items::CHEST_SLOTS]);
        s.world.rigid.list.clear();
        s.world.rigid.spawn_loose(crate::piles::loose_of(thrown, (0, 0), 0), mid - (next - mid) * 0.2 + up * 0.6, glam::DQuat::IDENTITY, DVec3::ZERO, DVec3::ZERO);
        s.world.belts = Default::default();
        s.tick = (s.tick / 1000 + 1) * 1000;
        (0..10).for_each(|_| {
            s.conveyors();
            s.tick += 1;
        });
        s.chests.get(&key(at(2, 1))).is_some_and(|c| c.iter().flatten().any(|st| st.item == steel))
    };
    assert!(aside(&mut s, empty, empty), "an empty one by an empty one's");
    assert!(!aside(&mut s, empty, water), "a full one not by an empty one's");
    assert!(aside(&mut s, holding("water", 50), water), "a bucket of water by a bucket of water's, any amount");
    assert!(!aside(&mut s, water, tin) && !aside(&mut s, water, empty), "nothing else by it");
}

/// [draft] Several inputs and outputs: a chute under a crusher takes from its second out slot as from its first, and a
/// chute over a crucible's fire fills its second input with what mixes with the first (tin beside copper: bronze), but
/// nothing that would stall it.
#[test]
fn chutes_take_from_every_output_and_fill_every_input() {
    let (mut s, _links) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |di: i32, dz: i32| Block { pos: air.pos + glam::IVec3::new(di, 0, dz), ..air };
    let id = |n: &str| ITEMS.named(n).unwrap();
    let edits = [(at(0, 0), BLOCKS.id("chest")), (at(0, 1), BLOCKS.id("chute")), (at(0, 2), BLOCKS.id("crusher")), (at(3, 0), BLOCKS.id("campfire")), (at(3, 1), BLOCKS.id("chute")), (at(3, 2), BLOCKS.id("chest"))];
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_chutes(&edits);
    let mut crusher = Furnace::default();
    crusher.slots[engine::furnace::OUT2] = Some(Stack::new(id("quartz"), 4));
    s.furnaces.insert(key(at(0, 2)), crusher);
    let mut fire = Furnace::default();
    fire.slots[CRUCIBLE] = Some(Stack::new(id("crucible"), 1));
    fire.slots[IN] = Some(Stack::new(id("copper ingot"), 3));
    s.furnaces.insert(key(at(3, 0)), fire);
    let mut chest = vec![None; items::CHEST_SLOTS];
    (chest[0], chest[1]) = (Some(Stack::new(id("copper gravel"), 1)), Some(Stack::new(id("tin ingot"), 1)));
    s.chests.insert(key(at(3, 2)), chest);
    wait(&mut s, 10.0);
    assert_eq!(count(&s.chests.get(&key(at(0, 0))).cloned().unwrap_or_default(), "quartz"), 4, "the crusher {:?}", s.furnaces.get(&key(at(0, 2))));
    let f = s.furnaces.get(&key(at(3, 0))).cloned().unwrap_or_default();
    assert_eq!((f.slots[engine::furnace::IN2], f.slots[engine::furnace::IN3]), (Some(Stack::new(id("tin ingot"), 1)), None), "{f:?}");
    assert_eq!(count(&s.chests.get(&key(at(3, 2))).cloned().unwrap_or_default(), "copper gravel"), 1, "copper gravel would stall the bronze");
}

/// [draft] A steam turbine in a wall two steel boilers share is turned by the steam of either: with one of them cold it still
/// gives power by wire, whichever is cold (it drew on the first boiler only).
#[test]
fn a_turbine_on_a_shared_wall_draws_on_both_boilers() {
    for cold in [0, 1] {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let a = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
        let tur = BLOCKS.id("steam turbine");
        let turbine = beside(a, 1);
        steel_boiler_with(&mut s, a, 0, |d, m| m == BLOCKS.id("boiler intake") && d.y == 1 || m == tur && d == turbine.pos - a.pos);
        let b = Block { pos: a.pos + glam::IVec3::new(0, 2, 0), ..a };
        let p = engine::multiblocks::MULTIBLOCKS.named("steel boiler").unwrap();
        let mut changed: Vec<(Block, u16)> = p.cells(0).map(|(d, ps)| (Block { pos: b.pos + d, ..b }, ps[0].placed(0))).filter(|c| s.world.block(c.0) == AIR).collect();
        changed.iter().for_each(|&(c, m)| {
            let _: () = s.world.set_block(c, m);
            drop(())
        });
        s.boilers(&mut changed);
        s.note_shafts(&changed);
        s.note_pipes(&changed);
        s.note_power(&changed);
        assert!([a, b].iter().all(|h| engine::boiler::formed(s.world.block(*h))), "both formed");
        assert_eq!(s.world.block(turbine), BLOCKS.id("boiler turbine"), "the turbine in the shared wall");
        s.furnaces.insert(key(b), s.furnaces[&key(a)].clone());
        s.furnaces.remove(&key([a, b][cold]));
        // lamps on thick cable out of the turbine's free side
        let side = [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y, -glam::IVec3::Z].into_iter().find(|d| s.world.block(Block { pos: turbine.pos + *d, ..turbine }) == AIR).expect("a free side");
        let out = Block { pos: turbine.pos + side, ..turbine };
        let mut edits = vec![(out, BLOCKS.id("thick cable"))];
        edits.extend((0..30).map(|k| (Block { pos: out.pos + side * (1 + k), ..out }, BLOCKS.id("electric lamp"))));
        for &(c, m) in &edits {
            s.world.set_block(c, m);
        }
        s.note_power(&edits);
        let inlets = engine::boiler::inlets(&s.world, a);
        let mut made = 0.0;
        for k in 0..40 {
            s.pipe_net();
            for c in &inlets {
                let u = s.pipes.net.units(*c).unwrap();
                s.pipes.net.add(*c, engine::pipes::TANK - u);
            }
            if k == 30 {
                made = s.power_ledger().made;
            }
            wait(&mut s, 1.0);
        }
        let watts = (s.power_ledger().made - made) / 10.0;
        assert!(watts > 1000.0, "boiler {cold} cold: {watts} W");
    }
}

/// The review of ADR 0492: a save handed to the server whole (a recording's `Loaded`, which skips the save's own load) keeps a
/// furnace of six slots as a furnace, padded to today's, not laid out as a pile.
#[test]
fn a_six_slot_furnace_in_a_replayed_save_stays_a_furnace() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let ingot = Some(Stack::new(ITEMS.named("lead ingot").unwrap(), 2));
    s.furnaces.insert(key(air), Furnace { slots: vec![ingot, None, None, None, None, None], ..Default::default() });
    let back = Server::from_save(s.snapshot(), std::sync::mpsc::channel().1);
    let f = back.furnaces.get(&key(air)).expect("still a furnace");
    assert_eq!((f.slots.len(), f.slots[IN]), (engine::furnace::SLOTS, ingot));
}

/// [draft] A boiler gone dry with a bucket in its out slot drinks again only if that bucket is empty: one that holds a fluid
/// (ADR 0494, its payload) is not filled over it.
#[test]
fn a_dry_boiler_takes_no_water_into_a_bucket_that_holds_a_fluid() {
    for holds in [false, true] {
        let (mut s, _l) = server_with(0);
        let (_, air) = on_land(&s);
        let heart = Block { pos: air.pos + glam::IVec3::new(0, 0, 6), ..air };
        boiler_burning(&mut s, heart, engine::liquid::U);
        let a = engine::shaft::axis(s.world.block(heart)).unwrap();
        let pump = Block { pos: heart.pos + a, ..heart };
        let payload = if holds { engine::items::bucket_payload(engine::fluids::WATER, 500, 15.0) } else { 0 };
        let f = s.furnaces.get_mut(&key(heart)).unwrap();
        f.slots[IN] = None;
        f.slots[OUT] = Some(Stack { payload, ..Stack::new(ITEMS.named("bucket").unwrap(), 1) });
        assert_eq!(s.thirsty(pump, &[-a]).is_some(), !holds, "a bucket holding a fluid: {holds}");
    }
}

/// [draft] The lift's power: standing it draws only a standby trickle and is lit while its network can give power; it draws
/// its 3 kW while it rides (a column of flywheels beside its shaft keeps it on the network all the way up).
#[test]
fn a_lift_draws_its_three_kilowatts_only_while_it_rides() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32, k: i32| Block { pos: air.pos + glam::IVec3::new(i, j, k), ..air };
    for k in 0..10 {
        for (i, j) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            s.world.set_block(at(i, j, k), 0);
        }
    }
    s.world.set_block(at(0, 0, -1), BLOCKS.id("stone"));
    s.world.set_block(at(1, 0, 4), BLOCKS.id("stone"));
    let lift = at(0, 0, 0);
    let mut put = vec![(lift, BLOCKS.id("lift"))];
    put.extend((0..5).map(|k| (at(-1, 0, k), BLOCKS.id("electric flywheel"))));
    // (a screen on a Compute Box on the same network, to read the ride listed once)
    put.extend([(at(-2, 0, 0), BLOCKS.id("compute box")), (at(-2, 0, 1), BLOCKS.id("screen"))]);
    for &(b, m) in &put {
        s.world.set_block(b, m);
    }
    s.note_power(&put);
    s.restore_charges(&put[1..].iter().map(|p| (p.0, 9.0e6)).collect::<Vec<_>>());
    let used0 = s.power_ledger().used;
    wait(&mut s, 4.0);
    let idle = s.power_ledger().used - used0;
    assert_eq!(s.world.block(lift), BLOCKS.id("lift lit"), "lit on a charged network");
    assert!(idle < 3000.0, "standing it draws a trickle: {idle} J in 4 s");
    let up = phys::up(&s.world, s.world.block_centre(lift));
    let p = s.world.block_centre(lift) + up * 0.5;
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (p, p.to_array());
    l[0].send(ToServer::Use(lift));
    let used1 = s.power_ledger().used;
    for t in 0..40 {
        s.tick();
        l[0].send(ToServer::Steps { first: s.clients[0].acked + 1, inputs: vec![Input::default(); 1] });
        if t == 25 {
            let r = s.screen_reading(at(-2, 0, 1)).expect("a reading");
            let lifts: Vec<_> = r.users.iter().filter(|u| u.0.starts_with("lift")).collect();
            assert!(lifts.len() == 1 && lifts[0].1 == 1, "the riding lift listed once: {:?}", r.users);
        }
    }
    let rode = s.power_ledger().used - used1;
    assert!(crate::lifts::is_lift(s.world.block(at(0, 0, 4))), "it rode up");
    assert!(rode > 3000.0, "riding it draws its 3 kW: {rode} J over the ride");
}

/// The gravimeter ([draft]): the place button on it tells who used it the pull where it stands, against the planet's mean.
#[test]
fn a_gravimeter_tells_its_reading() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    s.world.set_block(air, BLOCKS.id("gravimeter"));
    let p = s.world.block_centre(air) + phys::up(&s.world, s.world.block_centre(air)) * 1.0;
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (p, p.to_array());
    drain(&l[0]);
    let said = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| m.told()).filter(|t| t.contains(" ground ") || t.contains(" below.")).collect::<Vec<_>>();
    // new ground: its columns are filled over ticks (no tick holds the whole sum), then it answers once
    l[0].send(ToServer::Use(air));
    s.tick();
    assert!(said(&l[0]).is_empty(), "not all in one tick");
    let mut ticks = 1;
    let line = loop {
        s.tick();
        ticks += 1;
        if let Some(t) = said(&l[0]).pop() {
            break t;
        }
        assert!(ticks < 40, "answered within two seconds");
    };
    assert!(line.contains(". "), "{line}");
    // read again there: its columns are kept, the answer comes on the tick
    l[0].send(ToServer::Use(air));
    s.tick();
    assert_eq!(said(&l[0]).len(), 1);
}

/// The hydrogen balloon ([draft]): the place button on the packed balloon without a hydrogen tank says what it needs; with one in hand
/// it is filled (the tank given back empty), the ape stands in its basket and it climbs, told once how it flies and as its
/// ballast goes; emptied of gas it comes down, and the ape out, it packs into its block where it stands.
#[test]
fn a_balloon_climbs_with_its_rider_and_packs_when_down() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    s.world.set_block(air, BLOCKS.id("balloon"));
    let up = phys::up(&s.world, s.world.block_centre(air));
    let p = s.world.block_centre(air) + up * 1.0 + (s.world.block_centre(Block { pos: air.pos + glam::IVec3::X, ..air }) - s.world.block_centre(air));
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (p, p.to_array());
    s.clients[0].creative = false;
    let said = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| m.told()).collect::<Vec<_>>();
    said(&l[0]);
    l[0].send(ToServer::Use(air));
    s.tick();
    assert!(said(&l[0]).iter().any(|t| t.contains("hydrogen tank")) && s.balloons.is_empty());
    let k = s.clients[0].hand as usize;
    s.clients[0].slots[k] = Some(Stack::new(ITEMS.named("hydrogen tank").unwrap(), 1));
    l[0].send(ToServer::Use(air));
    s.tick();
    assert_eq!(s.balloons.len(), 1, "filled");
    assert_eq!(s.clients[0].slots[k].map(|t| t.item), ITEMS.named("empty tank"));
    assert!(s.clients[0].seat.is_some() && s.world.block(air) == AIR);
    let h = |s: &Server| (s.clients[0].phys.pos - s.world.block_centre(air)).dot(up);
    for _ in 0..(10.0 * TICK_HZ) as usize {
        s.tick();
    }
    let rose = h(&s);
    let lines = said(&l[0]);
    println!("{rose:.1} m in 10 s; {lines:?}");
    assert!(rose > 40.0 && s.clients[0].seat.is_some(), "it climbs with its rider: {rose}");
    assert_eq!(lines.iter().filter(|t| t.contains("ballast")).count(), 1, "how it flies, once: {lines:?}");
    // half its ballast gone and all of it: a card each
    for (left, told) in [(4.0, "Half the ballast"), (0.0, "The ballast is gone")] {
        s.balloons[0].flight.ballast = left;
        (0..20).for_each(|_| s.tick());
        let lines = said(&l[0]);
        assert!(lines.iter().filter(|t| t.contains("allast")).count() == 1 && lines.iter().any(|t| t.starts_with(told)), "{lines:?}");
    }
    // emptied, it comes down under its cloth
    s.balloons[0].flight.gas = 0.0;
    let mut t = 0;
    while !s.balloons[0].landed && t < 120 * TICK_HZ as usize {
        s.tick();
        t += 1;
    }
    assert!(s.balloons[0].landed && h(&s) < 3.0, "down in {} s at {}", t as f64 / TICK_HZ, h(&s));
    let feet = s.clients[0].phys.pos;
    let down = s.world.block_at(feet - phys::up(&s.world, feet) * 0.5);
    s.clients[0].seat = None;
    s.tick();
    s.tick();
    assert!(s.balloons.is_empty() && s.world.rigid.list.is_empty(), "packed");
    assert_eq!(s.world.block(down), BLOCKS.id("balloon"), "into its block where it came down");
}

/// A balloon filled on `s`'s land by client 0 (creative: no tank asked), and its block's cell and the up there.
fn launched(s: &mut Server, l: &[Link<ToServer, ToClient>]) -> (Block, DVec3) {
    let (_, air) = on_land(s);
    s.world.set_block(air, BLOCKS.id("balloon"));
    let up = phys::up(&s.world, s.world.block_centre(air));
    let p = s.world.block_centre(air) + up * 1.0 + (s.world.block_centre(Block { pos: air.pos + glam::IVec3::X, ..air }) - s.world.block_centre(air));
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (p, p.to_array());
    s.clients[0].creative = true;
    l[0].send(ToServer::Use(air));
    s.tick();
    assert_eq!(s.balloons.len(), 1, "filled");
    (air, up)
}

/// [draft] A balloon's envelope meets the land, not only its basket: under a roof over its crown it cannot climb.
#[test]
fn a_balloon_under_a_roof_stays_under_it() {
    let (mut s, l) = server_with(1);
    let (air, up) = launched(&mut s, &l);
    // a stone roof 14 cells over the block, over the whole crown (the envelope reaches 12 over its floor)
    let stone = BLOCKS.id("stone");
    for i in -6..=6 {
        for j in -6..=6 {
            s.world.set_block(Block { pos: air.pos + glam::IVec3::new(i, j, 14), ..air }, stone);
        }
    }
    for _ in 0..(10.0 * TICK_HZ) as usize {
        s.tick();
    }
    let rose = (s.clients[0].phys.pos - s.world.block_centre(air)).dot(up);
    assert!(rose < 5.0, "held under the roof: {rose:.1} m");
    assert!(s.balloons[0].flight.v.dot(up).abs() < 0.1);
}

/// [draft] A balloon in flight is saved with the world: loaded, it flies on with its gas and ballast, and its rider, back
/// at its basket, is aboard again.
#[test]
fn a_balloon_in_flight_is_saved_and_its_rider_boards_again() {
    let (mut s, l) = server_with(1);
    launched(&mut s, &l);
    for _ in 0..(5.0 * TICK_HZ) as usize {
        s.tick();
    }
    let (flight, body) = (s.balloons[0].flight, s.balloons[0].body);
    let deck = s.clients[0].phys.pos;
    let (tx, rx) = channel();
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), rx);
    assert_eq!(back.balloons.len(), 1, "it is in the save");
    assert_eq!((back.balloons[0].flight, back.balloons[0].body), (flight, body));
    // it hangs where it was, its gas kept, however long its rider is away (the review: it drifted off in a minute and its
    // rider, back at the old spot, fell)
    let at = back.world.rigid.get(body).unwrap().pos;
    for _ in 0..(120.0 * TICK_HZ) as usize {
        back.tick();
    }
    assert!(back.balloons[0].flight.gas > 0.99 * flight.gas, "waiting, it keeps its gas: {:?} from {flight:?}", back.balloons[0].flight);
    assert!(back.world.rigid.get(body).unwrap().pos.distance(at) < 0.01, "held where it was");
    // its rider comes back where they stood
    let (c, sv) = local();
    tx.send(sv).unwrap();
    back.tick();
    (back.clients[0].phys.pos, back.clients[0].player.pos) = (deck, deck.to_array());
    back.tick();
    assert!(back.balloons[0].rider == Some(back.clients[0].player.id) && back.clients[0].seat.is_some(), "aboard again");
    drop(c);
}

/// [draft] The review: a balloon's gas and ballast are in the server's hash, so a replay that goes astray in one is seen.
#[test]
fn a_balloons_flight_is_in_the_hash() {
    let (mut s, l) = server_with(1);
    launched(&mut s, &l);
    let h = s.hash();
    s.balloons[0].flight.gas -= 1.0;
    assert_ne!(s.hash(), h);
}

/// [draft] The review: a balloon with no room to fill (a roof six cells over it, through its envelope) is refused before its tank is taken.
#[test]
fn a_balloon_without_room_is_not_filled() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    s.world.set_block(air, BLOCKS.id("balloon"));
    for i in -5..=5 {
        for j in -5..=5 {
            s.world.set_block(Block { pos: air.pos + glam::IVec3::new(i, j, 6), ..air }, BLOCKS.id("stone"));
        }
    }
    let p = s.world.block_centre(Block { pos: air.pos + glam::IVec3::X, ..air }) + phys::up(&s.world, s.world.block_centre(air)) * 1.0;
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (p, p.to_array());
    s.clients[0].creative = false;
    let tank = engine::items::ITEMS.named("hydrogen tank").unwrap();
    let k = s.clients[0].hand as usize;
    s.clients[0].slots[k] = Some(Stack::new(tank, 1));
    drain(&l[0]);
    l[0].send(ToServer::Use(air));
    s.tick();
    assert!(s.balloons.is_empty() && s.world.block(air) == BLOCKS.id("balloon"), "not filled");
    assert_eq!(s.clients[0].slots[k].map(|s| s.item), Some(tank), "the tank kept");
    let said: Vec<String> = drain(&l[0]).into_iter().filter_map(|m| m.told()).collect();
    assert!(said.iter().any(|c| c.contains("room")), "{said:?}");
}

/// [draft] The review: a gravimeter read waiting for one who left, or for an instrument taken up, is dropped at once.
#[test]
fn a_gravimeter_read_for_nobody_is_dropped() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&s);
    s.world.set_block(air, BLOCKS.id("gravimeter"));
    s.grav_wait.push_back((9999, air));
    s.grav_wait.push_back((s.clients[0].player.id, Block { pos: air.pos + glam::IVec3::X, ..air }));
    s.tick();
    assert!(s.grav_wait.is_empty(), "{:?}", s.grav_wait);
}

/// [draft] A lift rides on the power at its shaft's foot, its base (the cell it stands in at the bottom), not on the cells it
/// passes: a car lit by a flywheel beside an upper floor but with nothing at its base does not move; one whose base's store
/// runs short stops where it is and goes on when power comes back.
#[test]
fn a_lift_rides_on_the_power_at_its_base_and_waits_out_a_brown_out() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32, k: i32| Block { pos: air.pos + glam::IVec3::new(i, j, k), ..air };
    for k in 0..10 {
        for (i, j) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            s.world.set_block(at(i, j, k), 0);
        }
    }
    s.world.set_block(at(0, 0, -1), BLOCKS.id("stone"));
    s.world.set_block(at(1, 0, 4), BLOCKS.id("stone"));
    let up = phys::up(&s.world, s.world.block_centre(at(0, 0, 0)));
    let lift_at = |s: &Server| (-1..10).find(|&k| crate::lifts::is_lift(s.world.block(at(0, 0, k))));
    let put = |s: &mut Server, put: &[(Block, u16)], charge: f64| {
        for &(b, m) in put {
            s.world.set_block(b, m);
        }
        s.note_power(put);
        s.restore_charges(&put.iter().map(|p| (p.0, charge)).collect::<Vec<_>>());
    };
    let ride = |s: &mut Server, car: Block, secs: usize| {
        let p = s.world.block_centre(car) + up * 0.5;
        (s.clients[0].phys.pos, s.clients[0].player.pos) = (p, p.to_array());
        l[0].send(ToServer::Use(car));
        for _ in 0..secs * 20 {
            s.tick();
            l[0].send(ToServer::Steps { first: s.clients[0].acked + 1, inputs: vec![Input::default(); 1] });
        }
    };
    // the car at the upper floor, lit by a flywheel beside it; nothing at the shaft's foot
    put(&mut s, &[(at(0, 0, 4), BLOCKS.id("lift")), (at(-1, 0, 4), BLOCKS.id("electric flywheel"))], 9.0e6);
    wait(&mut s, 3.0);
    assert_eq!(s.world.block(at(0, 0, 4)), BLOCKS.id("lift"), "dark: lit by its base's network, not by the flywheel beside it");
    drain(&l[0]);
    ride(&mut s, at(0, 0, 4), 3);
    assert_eq!(lift_at(&s), Some(4), "no power at its base: it does not move");
    assert!(s.clients[0].seat.is_none() && drain(&l[0]).iter().any(|m| m.told().is_some_and(|t| t.contains("no power"))), "and says so");
    // the car at its base, a flywheel beside it with too little for the ride: the car stops on the way and waits
    put(&mut s, &[(at(-1, 0, 4), 0), (at(0, 0, 4), 0), (at(0, 0, 0), BLOCKS.id("lift")), (at(-1, 0, 0), BLOCKS.id("electric flywheel"))], 1500.0);
    wait(&mut s, 3.0);
    ride(&mut s, at(0, 0, 0), 3);
    let waited = lift_at(&s);
    assert!(waited.is_some_and(|k| k > 0 && k < 4) && s.clients[0].seat.is_some(), "stopped on the way up, riding: {waited:?}");
    s.restore_charges(&[(at(-1, 0, 0), 9.0e6)]);
    for _ in 0..80 {
        s.tick();
        l[0].send(ToServer::Steps { first: s.clients[0].acked + 1, inputs: vec![Input::default(); 1] });
    }
    assert!(lift_at(&s) == Some(4) && s.clients[0].seat.is_none(), "and on to the floor with power back: {:?}", lift_at(&s));
}

/// A lift shaft of `at`'s cells with its power at the foot (a charged flywheel under at(0, 0, 0)), a floor at layer 4.
fn lift_shaft(s: &mut Server, at: &dyn Fn(i32, i32, i32) -> Block) {
    for k in 0..10 {
        for (i, j) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            s.world.set_block(at(i, j, k), 0);
        }
    }
    let fly = [(at(0, 0, -1), BLOCKS.id("electric flywheel"))];
    s.world.set_block(fly[0].0, fly[0].1);
    s.note_power(&fly);
    s.restore_charges(&[(fly[0].0, 9.0e6)]);
    s.world.set_block(at(1, 0, 4), BLOCKS.id("stone"));
}

/// [draft] A lift is called: the place button on its shaft from a floor, the car elsewhere, brings it to that floor empty;
/// the caller is not moved.
#[test]
fn a_lift_is_called_to_the_floor_its_shaft_is_used_from() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32, k: i32| Block { pos: air.pos + glam::IVec3::new(i, j, k), ..air };
    lift_shaft(&mut s, &at);
    s.world.set_block(at(0, 0, 0), BLOCKS.id("lift lit"));
    let up = phys::up(&s.world, s.world.block_centre(at(0, 0, 0)));
    let feet = s.world.block_centre(at(1, 0, 5)) - up * 0.5;
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (feet, feet.to_array());
    l[0].send(ToServer::Use(at(0, 0, 5)));
    for _ in 0..60 {
        s.tick();
    }
    assert!(crate::lifts::is_lift(s.world.block(at(0, 0, 4))) && !crate::lifts::is_lift(s.world.block(at(0, 0, 0))), "the car came up to the floor");
    assert!(s.clients[0].seat.is_none() && (s.clients[0].phys.pos - feet).length() < 0.3, "the caller stays where it stood");
}

/// [draft] A lift saved on its way carries on after the load to the next stop, empty.
#[test]
fn a_lift_saved_on_its_way_goes_on_to_a_stop_after_a_load() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32, k: i32| Block { pos: air.pos + glam::IVec3::new(i, j, k), ..air };
    lift_shaft(&mut s, &at);
    s.world.set_block(at(0, 0, 2), BLOCKS.id("lift lit"));
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    wait(&mut back, 3.0);
    assert!(crate::lifts::is_lift(back.world.block(at(0, 0, 4))) && !crate::lifts::is_lift(back.world.block(at(0, 0, 2))), "on to the floor over it");
}

/// [draft] `/give <bucket> of <fluid>` gives a full bucket of that kind holding a block of the fluid at its pour heat: a
/// check's way to a lava or an oil bucket without a pit to scoop.
#[test]
fn give_makes_a_bucket_of_any_fluid() {
    let (mut s, l) = server_with(1);
    s.clients[0].slots = items::ape();
    l[0].send(ToServer::Chat("/give steel bucket of lava".into()));
    l[0].send(ToServer::Chat("/give bucket of oil 2".into()));
    s.tick();
    let f = engine::fluids::FLUIDS.now();
    let held: Vec<_> = s.clients[0].slots.iter().flatten().map(|st| (st.item, st.n, ITEMS.held_fluid(*st).map(|h| (h.0, h.1)))).collect();
    let (steel, copper) = (ITEMS.named("steel bucket").unwrap(), ITEMS.named("bucket").unwrap());
    let u = engine::liquid::U;
    assert!(held.contains(&(steel, 1, Some((f.kind("lava").unwrap(), u)))), "{held:?}");
    assert_eq!(held.iter().filter(|h| h.0 == copper && h.2 == Some((f.kind("oil").unwrap(), u))).map(|h| h.1).sum::<u16>(), 2, "{held:?}");
}

/// [draft] review: a car one cell over its base, alone on its own one-cell network, still rides on its base's: the match never
/// takes the car's own network (share 0, where it would wait for ever).
#[test]
fn a_lift_over_its_base_rides_on_the_base_not_on_its_own_network() {
    // (the flywheel under the base and on each side of it: the networks met in each order)
    for fly in [(0, 0, -1), (1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0)] {
        let (mut s, l) = server_with(1);
        let (_, air) = on_land(&s);
        let at = |i: i32, j: i32, k: i32| Block { pos: air.pos + glam::IVec3::new(i, j, k), ..air };
        lift_shaft(&mut s, &at);
        s.world.set_block(at(0, 0, -1), BLOCKS.id("stone"));
        let put = [(at(fly.0, fly.1, fly.2), BLOCKS.id("electric flywheel")), (at(0, 0, 1), BLOCKS.id("lift"))];
        for &(b, m) in &put {
            s.world.set_block(b, m);
        }
        s.note_power(&put);
        s.restore_charges(&[(put[0].0, 9.0e6)]);
        wait(&mut s, 1.0);
        let up = phys::up(&s.world, s.world.block_centre(at(0, 0, 1)));
        let p = s.world.block_centre(at(0, 0, 1)) + up * 0.5;
        (s.clients[0].phys.pos, s.clients[0].player.pos) = (p, p.to_array());
        l[0].send(ToServer::Use(at(0, 0, 1)));
        for _ in 0..60 {
            s.tick();
            l[0].send(ToServer::Steps { first: s.clients[0].acked + 1, inputs: vec![Input::default(); 1] });
        }
        assert!(crate::lifts::is_lift(s.world.block(at(0, 0, 4))), "flywheel at {fly:?}: it rode up to the floor");
    }
}

/// [draft] review: a lift whose car is dug is dropped; an empty called car that cannot go (a brown-out at its base) gives up
/// after `lifts::GIVE_UP` s and stands where it is, drawing nothing for a ride.
#[test]
fn a_lift_dug_or_waiting_empty_too_long_is_dropped() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32, k: i32| Block { pos: air.pos + glam::IVec3::new(i, j, k), ..air };
    lift_shaft(&mut s, &at);
    s.world.set_block(at(0, 0, 0), BLOCKS.id("lift lit"));
    let up = phys::up(&s.world, s.world.block_centre(at(0, 0, 0)));
    let feet = s.world.block_centre(at(1, 0, 5)) - up * 0.5;
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (feet, feet.to_array());
    l[0].send(ToServer::Use(at(0, 0, 5)));
    s.tick();
    assert_eq!(s.lifts.len(), 1, "called");
    let car = (0..5).map(|k| at(0, 0, k)).find(|&b| crate::lifts::is_lift(s.world.block(b))).unwrap();
    s.world.set_block(car, 0);
    s.tick();
    assert!(s.lifts.is_empty(), "its car dug, the lift is gone");
    // no network at its base (its flywheel taken; lit, it still sets off): the called car waits, then gives up
    s.world.set_block(at(0, 0, 0), BLOCKS.id("lift lit"));
    s.world.set_block(at(0, 0, -1), BLOCKS.id("stone"));
    s.note_power(&[(at(0, 0, -1), BLOCKS.id("stone"))]);
    l[0].send(ToServer::Use(at(0, 0, 5)));
    wait(&mut s, 3.0);
    let waiting = s.lifts.len();
    wait(&mut s, crate::lifts::GIVE_UP as f32 + 2.0);
    assert!(waiting == 1 && s.lifts.is_empty(), "waited ({waiting}), then gave up");
}

/// [draft] review: a rider saved mid-ride loads with its feet in the car's cell; the car going on after the load takes them as
/// its rider rather than waiting on them for ever, and stands them on it at the stop.
#[test]
fn a_lift_going_on_after_a_load_carries_the_rider_in_it() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&s);
    let at = |i: i32, j: i32, k: i32| Block { pos: air.pos + glam::IVec3::new(i, j, k), ..air };
    lift_shaft(&mut s, &at);
    s.world.set_block(at(0, 0, 2), BLOCKS.id("lift lit"));
    let up = phys::up(&s.world, s.world.block_centre(at(0, 0, 2)));
    let feet = s.world.block_centre(at(0, 0, 2)) - up * 0.4;
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (feet, feet.to_array());
    s.lift_goes_on(at(0, 0, 2));
    for _ in 0..80 {
        s.tick();
    }
    assert!(crate::lifts::is_lift(s.world.block(at(0, 0, 4))), "it went on to the floor");
    let top = s.world.block_centre(at(0, 0, 4)) + up * 0.5;
    assert!(s.clients[0].seat.is_none() && (s.clients[0].phys.pos - top).length() < 0.3, "its rider stands on it: {:?}", s.clients[0].phys.pos - top);
}

/// [draft] An assembler fed by a chute out of a chest makes the recipe chosen in it, by wire, and a chute under it takes what it
/// made: a factory's step with no hand on it. A choice from afar, of no recipe, or at another machine changes nothing; another
/// choice gives back what the new recipe does not take.
#[test]
fn an_assembler_fed_by_chutes_makes_the_chosen_recipe() {
    let (mut s, l) = server_with(1);
    let b = super::power::machines_at(&mut s, &l[0], &[(1, 0, 2, "electric flywheel"), (0, 0, 0, "chest"), (0, 0, 1, "chute"), (0, 0, 2, "assembler"), (0, 0, 3, "chute"), (0, 0, 4, "chest"), (1, 0, 0, "lathe")]);
    let edits: Vec<(Block, u16)> = b.iter().map(|&c| (c, s.world.block(c))).collect();
    s.note_chutes(&edits);
    let (at, id) = (b[3], |n: &str| ITEMS.named(n).unwrap());
    let choose = |s: &mut Server, at: Block, n: &str| {
        s.clients[0].phys.pos = s.world.block_centre(Block { pos: at.pos + glam::IVec3::Y * 2, ..at });
        l[0].send(ToServer::Choose { at, cast: Some(n.into()) });
        s.tick();
    };
    choose(&mut s, at, "no such recipe");
    choose(&mut s, at, "planks");
    choose(&mut s, b[6], "conveyor");
    assert!(s.furnaces.values().all(|f| f.choice.is_none()), "no recipe, one that keeps a saw, no assembler");
    choose(&mut s, at, "conveyor");
    assert_eq!(s.furnaces[&key(at)].choice.as_deref(), Some("conveyor"));
    // two makes' worth, with something no recipe wants among it
    let mut chest = vec![None; items::CHEST_SLOTS];
    for (k, (n, c)) in [("dirt", 3), ("iron plate", 4), ("leather", 2), ("copper wire", 4), ("wooden shaft", 2)].into_iter().enumerate() {
        chest[k] = Some(Stack::new(id(n), c));
    }
    s.chests.insert(key(b[5]), chest);
    wait(&mut s, 2.0 * engine::recipes::RECIPES.assembly["conveyor"][0].secs + 20.0);
    let got = s.chests.get(&key(b[1])).cloned().unwrap_or_default();
    assert_eq!(count(&got, "conveyor"), 8, "{got:?}; the assembler {:?}", s.furnaces.get(&key(at)));
    assert_eq!(count(&s.chests[&key(b[5])], "dirt"), 3, "the dirt stays");
    assert!(s.furnaces.contains_key(&key(at)), "its choice is kept while it is empty");
    // another choice: the leather comes back, the planks stay
    let f = s.furnaces.get_mut(&key(at)).unwrap();
    (f.slots[IN], f.slots[engine::furnace::IN2]) = (Some(Stack::new(id("planks"), 5)), Some(Stack::new(id("leather"), 3)));
    let had = count(&s.clients[0].slots, "leather");
    drain(&l[0]);
    choose(&mut s, at, "chute");
    assert!(drain(&l[0]).iter().any(|m| matches!(m, ToClient::Inventory { .. })), "told what it was given");
    let f = &s.furnaces[&key(at)];
    assert_eq!((count(&f.slots, "planks"), count(&f.slots, "leather"), count(&s.clients[0].slots, "leather")), (5, 0, had + 3), "{f:?}");
}
