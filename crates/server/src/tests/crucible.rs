use super::*;

/// ADR 0283: fuel in a campfire waits unlit; the bow drill struck on it without tinder does nothing; with a tinder in
/// the pack it lights at one strike, the tinder used and the drill a use worn, the world told; tinder lying in the
/// fuel slot lights without one in the pack. The ledger is exact throughout.
#[test]
fn a_bow_drill_lights_a_campfire_with_tinder_and_wears() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    let tinder = ITEMS.named("tinder").unwrap();
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "stick", 2, FUEL as u16);
    wait(&mut s, 2.0);
    assert!(!furnace_of(&s, at).burning(), "unlit: it waits");
    let k = light(&mut s, l, 0, at, false);
    assert!(!furnace_of(&s, at).burning() && s.clients[0].slots[k].unwrap().payload == 0, "no tinder: no fire, no wear");
    drain(l);
    light(&mut s, l, 0, at, true);
    let f = furnace_of(&s, at);
    assert!(f.burning() && f.slots[FUEL].is_some_and(|t| t.n == 1), "lit: {f:?}");
    assert_eq!(items::count(&s.clients[0].slots, tinder), 0, "the tinder used");
    assert_eq!(s.clients[0].slots[k].unwrap().payload, 1, "the drill worn a use");
    assert!(drain(l).iter().any(|m| matches!(m, ToClient::Fires(v) if v.contains(&(at, true)))), "the world told");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // burnt out and cold (both sticks, then the embers): tinder in the fuel slot lights by itself, none in the pack
    burn_out(&mut s, at);
    burn_out(&mut s, at);
    wait(&mut s, 56.0);
    assert!(!furnace_of(&s, at).lit(), "{:?}", furnace_of(&s, at));
    feed(&mut s, l, 0, at, "tinder", 2, FUEL as u16);
    light(&mut s, l, 0, at, false);
    assert!(furnace_of(&s, at).burning() && furnace_of(&s, at).slots[FUEL] == Some(Stack::new(tinder, 1)));
    assert_eq!(s.clients[0].slots[k].unwrap().payload, 2);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// ADR 0283 (the review): a creative player lights a fire with the drill as well, and the drill does not wear; a
/// spectator's strike lights nothing.
#[test]
fn a_creative_player_lights_a_campfire_without_wear_and_a_spectator_cannot() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    feed(&mut s, l, 0, at, "stick", 2, FUEL as u16);
    l.send(ToServer::Chat("/give bow_drill 1".into()));
    l.send(ToServer::Chat("/give tinder 1".into()));
    s.tick();
    s.clients[0].spectator = true;
    light(&mut s, l, 0, at, false);
    assert!(!furnace_of(&s, at).burning(), "a spectator lights nothing");
    s.clients[0].spectator = false;
    s.clients[0].creative = true;
    let k = light(&mut s, l, 0, at, false);
    assert!(furnace_of(&s, at).burning(), "creative lights it: {:?}", furnace_of(&s, at));
    assert_eq!(s.clients[0].slots[k].unwrap().payload, 0, "no wear in creative");
}

/// ADR 0251: a cooking fire fed a log burns with nothing in it to cook; the world knows the cell burns (what the
/// felt temperature's rays see), and forgets it when the fire is out.
#[test]
fn a_campfire_burns_its_log_and_the_world_knows_it() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "stick", 1, FUEL as u16);
    light(&mut s, l, 0, at, true);
    assert!(furnace_of(&s, at).burning() && s.world.fires.contains(&at), "lit, and the world knows");
    burn_out(&mut s, at);
    wait(&mut s, 8.0);
    assert!(!furnace_of(&s, at).burning() && !s.world.fires.contains(&at), "burnt out");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// bugs/2026-11-30_19-47-34: a campfire is walked into, not stood on (it is not solid), and a lit one burns the feet
/// in it as fire that spreads does; out, it burns nothing.
#[test]
fn a_lit_campfire_is_walked_into_and_burns_the_feet_in_it() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    let centre = s.world.block_centre(at);
    let up = (centre - s.world.bodies[at.body as usize].centre).normalize();
    assert!(!phys::blocked(&s.world, centre), "a campfire is no wall");
    l.send(ToServer::Input(Input::default()));
    let hold = |s: &mut Server, secs: f64| {
        for _ in 0..(secs * TICK_HZ) as u32 {
            (s.clients[0].phys.pos, s.clients[0].phys.vel) = (centre - up * 0.45, DVec3::ZERO);
            s.tick();
        }
    };
    hold(&mut s, 1.0);
    assert_eq!(s.clients[0].vitals.health, vitals::MAX, "an unlit campfire burns nothing");
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "stick", 1, FUEL as u16);
    light(&mut s, l, 0, at, true);
    assert!(s.world.fires.contains(&at));
    hold(&mut s, 1.0);
    assert!(s.clients[0].vitals.health < vitals::MAX, "a lit one burns: {}", s.clients[0].vitals.health);
}

/// The review of bugs/2026-11-30_19-47-34: a campfire not solid lets water into its cell, and water there puts a lit
/// one out (as it does a torch), its embers cold, so it neither cooks, lights nor burns a swimmer.
#[test]
fn water_in_a_campfires_cell_puts_it_out() {
    use engine::furnace::FUEL;
    let (mut s, links, at, _) = at_crucible(1);
    s.world.set_block(at, BLOCKS.id("campfire"));
    let l = &links[0];
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "log", 1, FUEL as u16);
    light(&mut s, l, 0, at, true);
    assert!(furnace_of(&s, at).burning());
    // walled in, so the water poured stays in its cell
    for d in [glam::IVec3::X, glam::IVec3::NEG_X, glam::IVec3::Y, glam::IVec3::NEG_Y, glam::IVec3::NEG_Z] {
        s.world.set_block(Block { pos: at.pos + d, ..at }, BLOCKS.id("stone"));
    }
    {
        let c = engine::liquid::Col::new(at.body, at.face, at.pos.x, at.pos.y);
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        water.regap(&g, c);
        assert!(water.pour_kind(&g, c, at.pos.z, U / 2, engine::fluids::WATER));
    }
    assert!(s.world.water_surface(s.world.block_centre(at) - (s.world.block_centre(at) - s.world.bodies[0].centre).normalize() * 0.4).is_some(), "water in the campfire's cell");
    s.tick();
    assert!(!furnace_of(&s, at).lit() && !s.world.fires.contains(&at), "put out and cold");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A crucible used and fed malachite rubble and a log melts it at 1085 C into ingots, the open window told the heat
/// as it rises, everyone told the fire; a mould and a cast chosen make a pick head and keep the mould. The
/// items' ledger is exact at every step; the fire goes out and the heat falls when the work is done.
#[test]
fn a_crucible_melts_gravel_and_casts_a_head_with_the_ledger_exact() {
    use engine::furnace::{FUEL, IN, MOULD, OUT};
    let (mut s, links, at, _) = at_crucible(2);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    l.send(ToServer::Use(at));
    s.tick();
    assert_eq!(s.clients[0].furnace, Some(at));
    feed(&mut s, l, 0, at, "malachite rubble", 2, IN as u16);
    drain(&links[1]);
    assert!(!furnace_of(&s, at).burning(), "no fuel, no fire");
    // the log in: the fire is lit and everyone hears of it; the window's heat rises
    feed(&mut s, l, 0, at, "oak log", 2, FUEL as u16);
    assert!(!furnace_of(&s, at).burning(), "unlit");
    light(&mut s, l, 0, at, true);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    let got = drain(&links[1]);
    assert!(got.iter().any(|m| matches!(m, ToClient::Fires(v) if v.contains(&(at, true)))));
    // the heat to everyone as it rises, in steps (ADR 0276): the other player hears it warm
    wait(&mut s, 3.0);
    let heats: Vec<u16> = drain(&links[1]).into_iter().filter_map(|m| if let ToClient::Heats(v) = m { v.into_iter().find(|h| h.0 == at).map(|h| h.1) } else { None }).collect();
    assert!(heats.len() >= 2 && heats.windows(2).all(|w| w[1] > w[0]) && heats.iter().all(|h| h % 25 == 0 || h % 2 == 0 && *h as f32 > engine::boiler::STEAM - 7.0), "{heats:?}");
    assert!(events(&got).contains(&Event::Fire { at, on: true }), "a fire lit is an event (ADR 0149)");
    drain(l);
    wait(&mut s, 5.0);
    let heats: Vec<f32> = drain(l).iter().filter_map(|m| if let ToClient::Furnace { at: b, f } = m { (*b == at).then_some(f.heat) } else { None }).collect();
    assert!(heats.len() > 50 && heats.windows(2).all(|w| w[1] > w[0]) && heats[0] < 1085.0, "{heats:?}");
    // two ingots by 17.8 + 2 x 8 s (a campfire heats 60 C a second, ADR 0324), the next log not yet lit
    wait(&mut s, 30.0);
    let f = furnace_of(&s, at);
    assert_eq!((f.slots[IN], f.slots[OUT], f.slots[FUEL]), (None, Some(Stack::new(id("copper ingot"), 2)), Some(Stack::new(id("oak log"), 1))), "{f:?}");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // the ingots back into the input, the pick head's mould (ADR 0323: the mould is the shape): one head, the mould kept
    l.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), OUT as u16), to: (Holder::Furnace(at), IN as u16), n: 2 });
    s.tick();
    l.send(ToServer::Chat("/give pick_head_mould 1".into()));
    s.tick();
    let m = (0..9).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == id("pick head mould"))).unwrap();
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, m as u16), to: (Holder::Furnace(at), MOULD as u16), n: 1 });
    wait(&mut s, 6.0);
    let f = furnace_of(&s, at);
    assert_eq!((f.slots[IN], f.slots[OUT], f.slots[MOULD]), (None, Some(Stack::new(id("copper pick head"), 1)), Some(Stack::new(id("pick head mould"), 1))), "{f:?}");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // the head taken out; nothing put into the output; the fire out and the heat back at the air's in time
    l.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), OUT as u16), to: (Holder::Ape, 8), n: 1 });
    s.tick();
    assert_eq!(s.clients[0].slots[8], Some(Stack::new(id("copper pick head"), 1)));
    l.send(ToServer::Items { seq: 1, from: (Holder::Ape, 8), to: (Holder::Furnace(at), OUT as u16), n: 1 });
    s.tick();
    assert_eq!(furnace_of(&s, at).slots[OUT], None);
    drain(&links[1]);
    // (each log burns half an hour in the campfire under it, ADR 0414, and an open fire burns on with nothing to work)
    burn_out(&mut s, at);
    burn_out(&mut s, at);
    wait(&mut s, 120.0);
    let f = furnace_of(&s, at);
    assert!(!f.burning() && f.heat == engine::furnace::AIR_C, "{f:?}");
    assert!(drain(&links[1]).iter().any(|m| matches!(m, ToClient::Fires(v) if v.contains(&(at, false)))));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Draft ADR tin-and-bronze: over the wire, copper ingots into the second input and tin into the first melt
/// into bronze; the pick head's mould casts a bronze head from it (ADR 0323). The ledger is exact throughout.
#[test]
fn a_crucible_alloys_bronze_from_both_inputs_and_casts_it_by_its_mould() {
    use engine::furnace::{FUEL, IN, IN2, MOULD, OUT};
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    l.send(ToServer::Use(at));
    s.tick();
    feed(&mut s, l, 0, at, "copper ingot", 3, IN2 as u16);
    feed(&mut s, l, 0, at, "oak log", 1, FUEL as u16);
    wait(&mut s, 30.0);
    assert!(!furnace_of(&s, at).burning() && furnace_of(&s, at).slots[OUT].is_none(), "copper alone: nothing");
    feed(&mut s, l, 0, at, "tin ingot", 1, IN as u16);
    light(&mut s, l, 0, at, true);
    wait(&mut s, 30.0);
    let f = furnace_of(&s, at);
    assert_eq!((f.slots[IN], f.slots[IN2], f.slots[OUT]), (None, None, Some(Stack::new(id("bronze ingot"), 4))), "{f:?}");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // the window told the second input as it changed
    assert!(drain(l).iter().any(|m| matches!(m, ToClient::Furnace { f, .. } if f.slots[IN2] == Some(Stack::new(id("copper ingot"), 3)))));
    l.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), OUT as u16), to: (Holder::Furnace(at), IN as u16), n: 4 });
    feed(&mut s, l, 0, at, "pick head mould", 1, MOULD as u16);
    feed(&mut s, l, 0, at, "oak log", 1, FUEL as u16);
    wait(&mut s, 30.0);
    let f = furnace_of(&s, at);
    assert_eq!((f.slots[IN], f.slots[OUT]), (Some(Stack::new(id("bronze ingot"), 2)), Some(Stack::new(id("bronze pick head"), 1))), "{f:?}");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// The cost of 200 burning crucibles on the server's tick, once (principle 14): `cargo test --release -p server
/// two_hundred_crucibles -- --ignored --nocapture`. Prints ms per tick without and with them.
#[test]
#[ignore]
fn two_hundred_crucibles_cost() {
    use engine::furnace::{FUEL, IN};
    let (mut s, _links, at, _) = at_crucible(1);
    let time = |s: &mut Server| {
        let t = std::time::Instant::now();
        for _ in 0..600 {
            s.tick();
        }
        t.elapsed().as_secs_f64() * 1e3 / 600.0
    };
    let bare = time(&mut s);
    for k in 0..200 {
        let b = Block { pos: at.pos + glam::IVec3::new(k % 20, 0, 3 + k / 20), ..at };
        s.world.set_block(b, BLOCKS.id("campfire"));
        let mut f = engine::furnace::Furnace::default();
        f.slots[engine::furnace::CRUCIBLE] = Some(Stack::new(ITEMS.named("crucible").unwrap(), 1));
        f.slots[IN] = Some(Stack::new(ITEMS.named("malachite rubble").unwrap(), 16));
        f.slots[FUEL] = Some(Stack::new(ITEMS.named("oak log").unwrap(), 64));
        f.kindle(engine::recipes::RECIPES.furnace(BLOCKS.id("campfire")).unwrap(), &engine::recipes::RECIPES, &mut Vec::new());
        s.furnaces.insert(key(b), f);
    }
    s.tick();
    let burning = s.furnaces.values().filter(|f| f.burning()).count();
    let with = time(&mut s);
    println!("{{\"crucibles\":{burning},\"tick_ms_bare\":{bare:.4},\"tick_ms_with\":{with:.4},\"per_crucible_us\":{:.3}}}", (with - bare) * 1e3 / burning as f64);
    assert_eq!(burning, 200);
}

/// Two players at one crucible: both may fill it and take from it, and each open window sees the other's move.
#[test]
fn two_players_work_one_crucible() {
    let (mut s, links, at, _) = at_crucible(2);
    for l in &links {
        l.send(ToServer::Use(at));
    }
    s.tick();
    feed(&mut s, &links[0], 0, at, "copper gravel", 2, 0);
    feed(&mut s, &links[1], 1, at, "copper gravel", 3, 0);
    let gravel = Stack::new(ITEMS.named("copper gravel").unwrap(), 5);
    assert_eq!(furnace_of(&s, at).slots[0], Some(gravel));
    for l in &links {
        let seen = drain(l).into_iter().filter_map(|m| if let ToClient::Furnace { f, .. } = m { Some(f.slots[0]) } else { None }).next_back();
        assert_eq!(seen, Some(Some(gravel)));
    }
    links[1].send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), 0), to: (Holder::Ape, 5), n: 5 });
    s.tick();
    assert_eq!((furnace_of(&s, at).slots[0], s.clients[1].slots[5]), (None, Some(gravel)));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A campfire with a crucible (ADR 0324) dug with all six slots full drops everything it held and itself; nothing is
/// lost, the ledger exact.
#[test]
fn a_crucible_dug_full_drops_all_it_held() {
    let (mut s, links, at, _) = at_crucible(1);
    let l = &links[0];
    let id = |n: &str| ITEMS.named(n).unwrap();
    // (flint and tin in: nothing to work, so no log burns while it is dug)
    let held: [(&str, u16); 6] = [("flint", 3), ("oak log", 2), ("pick head mould", 1), ("copper ingot", 4), ("tin ingot", 2), ("crucible", 1)];
    let mut f = engine::furnace::Furnace::default();
    for (k, (n, c)) in held.iter().enumerate() {
        f.slots[k] = Some(Stack::new(id(n), *c));
    }
    // (the crucible at_crucible put in is booked already)
    for (n, c) in &held[..5] {
        *s.item_made.entry(id(n)).or_default() += *c as i64;
    }
    s.furnaces.insert(key(at), f);
    assert!(s.item_ledger().is_empty());
    let one = Shape::one(at);
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    let need = edit::dig_time(&s.world, &one);
    wait(&mut s, need + 0.2);
    l.send(ToServer::Edit { seq: 1, shape: one, material: AIR, put: None });
    s.tick();
    assert_eq!(s.world.block(at), AIR);
    assert!(s.furnaces.is_empty());
    let all: Vec<(u16, u32)> = {
        let mut m: BTreeMap<u16, u32> = BTreeMap::new();
        for st in lying(&s).iter().flatten().chain(s.clients[0].slots.iter().flatten()) {
            *m.entry(st.item).or_default() += st.n as u32;
        }
        m.into_iter().collect()
    };
    for (n, c) in held.iter().chain(&[("campfire", 1)]) {
        assert!(all.contains(&(id(n), *c as u32)), "{n} x {c}: {all:?}");
    }
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A save mid-melt loads to the same furnace (slots, heat, fire, work) and both carry on alike; the ledger holds.
#[test]
fn a_save_mid_melt_carries_on() {
    let (mut s, links, at, _) = at_crucible(1);
    feed(&mut s, &links[0], 0, at, "copper nugget", 9, 0);
    feed(&mut s, &links[0], 0, at, "pine log", 1, 1);
    light(&mut s, &links[0], 0, at, true);
    wait(&mut s, 22.0);
    let f = furnace_of(&s, at);
    assert!(f.burning() && f.heat >= 1085.0 && f.work > 0.0 && f.slots[3].is_none(), "{f:?}");
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(furnace_of(&back, at), f);
    assert!(back.item_ledger().is_empty(), "{:?}", back.item_ledger());
    for _ in 0..200 {
        s.tick();
        back.tick();
    }
    assert_eq!(furnace_of(&back, at), furnace_of(&s, at));
    assert!(furnace_of(&back, at).slots[3].is_some_and(|o| o.n >= 1));
    assert!(back.item_ledger().is_empty(), "{:?}", back.item_ledger());
}

/// ADR 0325: a campfire's crucible is told to everyone (drawn in the fire) as it goes in and out; without it the
/// fire refuses tin in its input, with it takes it; the ledger holds.
#[test]
fn a_crucible_in_the_fire_is_told_and_decides_what_goes_in() {
    use engine::furnace::{CRUCIBLE, IN};
    let (mut s, links, at, _) = at_crucible(2);
    let pots = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Pots(v) = m { Some(v) } else { None }).flatten().collect::<Vec<_>>();
    assert_eq!(pots(&links[1]), [(at, true)], "the other player told of the crucible in the fire");
    let l = &links[0];
    l.send(ToServer::Use(at));
    s.tick();
    l.send(ToServer::Items { seq: 1, from: (Holder::Furnace(at), CRUCIBLE as u16), to: (Holder::Ape, 0), n: 1 });
    s.tick();
    assert!(furnace_of(&s, at).slots[CRUCIBLE].is_none() && s.clients[0].slots[0].is_some_and(|t| t.item == ITEMS.named("crucible").unwrap()));
    assert_eq!(pots(&links[1]), [(at, false)], "and of it taken out");
    l.send(ToServer::Chat("/give tin_pebble 4".into()));
    s.tick();
    let a = (0..items::APE_SLOTS).find(|&a| s.clients[0].slots[a].is_some_and(|t| t.item == ITEMS.named("tin pebble").unwrap())).unwrap();
    l.send(ToServer::Items { seq: 2, from: (Holder::Ape, a as u16), to: (Holder::Furnace(at), IN as u16), n: 4 });
    s.tick();
    assert!(furnace_of(&s, at).slots[IN].is_none(), "no tin in a fire without a crucible");
    l.send(ToServer::Items { seq: 3, from: (Holder::Ape, 0), to: (Holder::Furnace(at), CRUCIBLE as u16), n: 1 });
    l.send(ToServer::Items { seq: 4, from: (Holder::Ape, a as u16), to: (Holder::Furnace(at), IN as u16), n: 4 });
    s.tick();
    assert_eq!(furnace_of(&s, at).slots[IN].map(|t| t.n), Some(4), "with one, it goes in");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A furnace's slots and choice are reached only within `BENCH_REACH` of a crucible there: a use, a move or a
/// choice from 20 m, at a block that is no crucible, or at a made-up block, changes nothing and opens nothing.
#[test]
fn a_far_or_made_up_crucible_is_refused() {
    let (mut s, links, at, pole) = at_crucible(1);
    let l = &links[0];
    l.send(ToServer::Chat("/give copper_gravel 4".into()));
    s.tick();
    let near = s.clients[0].slots.clone();
    let tries = |s: &mut Server, b: Block| {
        l.send(ToServer::Use(b));
        l.send(ToServer::Items { seq: 1, from: (Holder::Ape, 0), to: (Holder::Furnace(b), 0), n: 4 });
        l.send(ToServer::Choose { at: b, cast: Some("cast pick head".into()) });
        s.tick();
    };
    let under = Block { pos: at.pos - glam::IVec3::Z, ..at };
    for b in [under, Block { body: 9, ..at }, Block { face: 7, ..at }, Block { pos: glam::IVec3::new(-1, 0, 1 << 20), ..at }] {
        tries(&mut s, b);
    }
    let away = pole + DVec3::X * 20.0;
    l.send(ToServer::Move { pos: away.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    tries(&mut s, at);
    assert!(s.furnaces.len() == 1 && furnace_of(&s, at).slots[..engine::furnace::CRUCIBLE].iter().all(Option::is_none) && s.clients[0].furnace.is_none() && s.clients[0].slots == near);
    // a cast that is no cast is refused at the crucible too
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Choose { at, cast: Some("copper from gravel".into()) });
    s.tick();
    assert!(furnace_of(&s, at).choice.is_none());
    // and walking away closes an open one
    l.send(ToServer::Use(at));
    s.tick();
    assert_eq!(s.clients[0].furnace, Some(at));
    l.send(ToServer::Move { pos: away.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    assert!(s.clients[0].furnace.is_none());
}
