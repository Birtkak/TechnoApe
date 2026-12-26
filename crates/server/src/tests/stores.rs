use super::*;
use engine::stores::{Found, Told};

fn told(l: &Link<ToServer, ToClient>) -> Told {
    drain(l).into_iter().filter_map(|m| if let ToClient::Stores(t) = m { Some(t) } else { None }).last().expect("an answer")
}

/// The chests of the player's world counted together, and one item's chests, the nearest first; a sign's text, what a request chest asks for
/// and what lies on another world are none of them. A machine that holds some is found with them.
#[test]
fn the_stores_are_counted_and_an_item_is_found_the_nearest_first() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let feet = s.world.block_at(pole);
    let at = |d: i32| Block { pos: feet.pos + glam::IVec3::new(d, 0, 6), ..feet };
    let (stick, flint) = (ITEMS.named("stick").unwrap(), ITEMS.named("flint").unwrap());
    let full = |v: &[Stack]| -> Vec<Slot> { v.iter().copied().map(Some).chain(std::iter::repeat(None)).take(items::CHEST_SLOTS).collect() };
    for (d, block, v) in [(9, "chest", vec![Stack::new(stick, 5), Stack::new(stick, 2)]), (3, "chest", vec![Stack::new(flint, 9), Stack::new(stick, 4)]), (5, "request chest", vec![Stack::new(stick, 1)])] {
        s.world.set_block(at(d), BLOCKS.id(block));
        s.chests.insert(key(at(d)), full(&v));
    }
    s.world.set_block(at(7), BLOCKS.id("wooden sign"));
    s.chests.insert(key(at(7)), full(&engine::signs::slots(BLOCKS.id("wooden sign"), &engine::signs::lines("no|thing")).into_iter().flatten().collect::<Vec<_>>()));
    // one on another world
    let far = Block { body: 1, face: 0, pos: glam::IVec3::new(4, 4, 40) };
    s.world.set_block(far, BLOCKS.id("chest"));
    s.chests.insert(key(far), full(&[Stack::new(stick, 30)]));
    // and one stands on a shelf, which has no window
    s.world.set_block(at(8), BLOCKS.id("wall shelf"));
    s.chests.insert(key(at(8)), vec![Some(Stack::new(stick, 1)), None, None]);
    // a machine holds some too: found, but not in the list of what the chests hold
    s.world.set_block(at(6), BLOCKS.id("bloomery"));
    let mut fire = engine::furnace::Furnace::default();
    fire.slots[0] = Some(Stack::new(stick, 6));
    s.furnaces.insert(key(at(6)), fire);
    l.send(ToServer::Stores(None));
    (0..5).for_each(|_| s.tick());
    let all = told(l);
    assert_eq!(all, Told::All { body: feet.body, items: vec![(stick, 12), (flint, 9)] });
    assert!(engine::net::fits(&s.world, &ToClient::Stores(all)));
    l.send(ToServer::Stores(Some(stick)));
    (0..5).for_each(|_| s.tick());
    let found = told(l);
    assert_eq!(found, Told::Found(Found { item: stick, spots: vec![(at(3), 4), (at(6), 6), (at(8), 1), (at(9), 7)], chests: 4, n: 18, away: vec![(1, 30)], aboard: 0 }));
    assert!(engine::net::fits(&s.world, &ToClient::Stores(found)));
    // an item there is not: no answer, and no harm
    drain(l);
    l.send(ToServer::Stores(Some(u16::MAX)));
    (0..5).for_each(|_| s.tick());
    assert!(!drain(l).iter().any(|m| matches!(m, ToClient::Stores(_))));
}

/// What signs, switches and request chests keep in their slots is no thing to be found, in the world or aboard a ship.
#[test]
fn what_blocks_note_in_their_slots_is_no_thing() {
    let iron = ITEMS.named("iron plate").unwrap();
    let n = |block: &str, v: &[Slot]| crate::stores::things(BLOCKS.id(block), v).filter(|s| s.item == iron).map(|s| s.n).sum::<u16>();
    let mut v = vec![Some(Stack::new(iron, 7)); 1];
    v.resize(items::CHEST_SLOTS, None);
    assert_eq!((n("chest", &v), n("request chest", &v)), (7, 0));
    v[engine::robots::ASKS] = Some(Stack::new(iron, 20));
    assert_eq!(n("request chest", &v), 20);
    let set = engine::signal::Signal { goods: vec![(iron, 5)], ..Default::default() }.slots();
    assert!(set.iter().flatten().any(|s| s.item == iron), "the switch keeps the good as a slot");
    assert_eq!(n("automatic switch", &set), 0);
}

/// The pack's rows go into the chests round about that hold the same, the nearest first, as far as they have room; what is in no chest, the
/// hotbar, a request chest and a chest too far stay as they were, and nothing is lost.
#[test]
fn the_pack_is_put_away_into_the_chests_that_hold_the_same() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let feet = s.world.block_at(s.clients[0].phys.pos);
    let at = |d: i32| Block { pos: feet.pos + glam::IVec3::new(d, 0, 6), ..feet };
    let [stick, flint, twig] = ["stick", "flint", "twig"].map(|n| ITEMS.named(n).unwrap());
    let most = ITEMS.stack(stick);
    let chest = |v: &[Stack], n: usize| -> Vec<Slot> { v.iter().copied().map(Some).chain(std::iter::repeat(None)).take(n).collect() };
    // the nearest has room for one stick more
    let mut full = vec![Some(Stack::new(flint, 1)); items::CHEST_SLOTS];
    full[0] = Some(Stack::new(stick, most - 1));
    for (d, block, v) in [(2, "chest", full), (5, "iron chest", chest(&[Stack::new(stick, 4)], items::CHEST_SLOTS)), (3, "request chest", chest(&[Stack::new(stick, 1)], items::CHEST_SLOTS)), (30, "chest", chest(&[Stack::new(twig, 1)], items::CHEST_SLOTS))] {
        s.world.set_block(at(d), BLOCKS.id(block));
        s.chests.insert(key(at(d)), v);
    }
    let c = &mut s.clients[0].slots;
    c[0] = Some(Stack::new(stick, 7));
    c[items::ROWS_AT] = Some(Stack::new(stick, 10));
    c[items::ROWS_AT + 3] = Some(Stack::new(twig, 6));
    let n = |s: &Server, d: i32| s.chests[&key(at(d))].iter().flatten().filter(|s| s.item == stick).map(|s| s.n).sum::<u16>();
    drain(l);
    l.send(ToServer::Stash);
    s.tick();
    assert_eq!((n(&s, 2), n(&s, 5), n(&s, 3)), (most, 4 + 9, 1));
    let c = &s.clients[0].slots;
    assert_eq!((c[0].map(|s| s.n), c[items::ROWS_AT], c[items::ROWS_AT + 3].map(|s| s.n)), (Some(7), None, Some(6)));
    let card = drain(l).into_iter().find_map(|m| if let ToClient::Notice(n) = m { Some(n) } else { None }).expect("a card");
    assert_eq!((card.title.as_str(), card.todo.as_str()), ("Put into 2 chests", "10 stick"));
    // nothing more to put away; the item list, asked for in the same tick, does not swallow the press
    (0..5).for_each(|_| s.tick());
    l.send(ToServer::Stores(None));
    l.send(ToServer::Stash);
    s.tick();
    assert!(drain(l).into_iter().any(|m| matches!(m, ToClient::Notice(n) if n.title == "Nothing put away" && n.todo.chars().count() <= engine::notice::TODO)));
    // chests that hold the same, but full
    for d in [2, 5] {
        s.chests.insert(key(at(d)), vec![Some(Stack::new(stick, most)); items::CHEST_SLOTS]);
    }
    s.clients[0].slots[items::ROWS_AT] = Some(Stack::new(stick, 3));
    (0..5).for_each(|_| s.tick());
    l.send(ToServer::Stash);
    s.tick();
    assert!(drain(l).into_iter().any(|m| matches!(m, ToClient::Notice(n) if n.todo.contains("are full"))));
    assert_eq!(s.clients[0].slots[items::ROWS_AT].map(|s| s.n), Some(3));
}

/// A recipe's missing parts come out of the chests round about, one make's worth and no more than the pack lacks; with one of them nowhere, or
/// only in a request chest or too far, nothing moves.
#[test]
fn a_recipes_parts_come_out_of_the_chests() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let feet = s.world.block_at(s.clients[0].phys.pos);
    let at = |d: i32| Block { pos: feet.pos + glam::IVec3::new(d, 0, 6), ..feet };
    // two flint over two logs of any kind
    let [flint, log, oak, stick] = ["flint", "log", "oak log", "stick"].map(|n| ITEMS.named(n).unwrap());
    let put = |s: &mut Server, d: i32, block: &str, v: Stack| {
        s.world.set_block(at(d), BLOCKS.id(block));
        let mut slots = vec![None; items::CHEST_SLOTS];
        slots[3] = Some(v);
        s.chests.insert(key(at(d)), slots);
    };
    put(&mut s, 2, "chest", Stack::new(oak, 9));
    put(&mut s, 3, "request chest", Stack::new(flint, 5));
    put(&mut s, 30, "chest", Stack::new(flint, 5));
    s.clients[0].slots.fill(None);
    let ask = |s: &mut Server| {
        (0..5).for_each(|_| s.tick());
        drain(l);
        l.send(ToServer::Fetch("workbench".into()));
        s.tick();
        drain(l).into_iter().find_map(|m| if let ToClient::Notice(n) = m { Some((n.title, n.todo)) } else { None })
    };
    let held = |s: &Server, i: u16| items::count(&s.clients[0].slots, i);
    let left = |s: &Server, d: i32| s.chests[&key(at(d))][3].unwrap().n;
    assert_eq!(ask(&mut s).unwrap(), ("Not in the chests near you".into(), "2 flint".into()));
    assert_eq!((held(&s, oak), left(&s, 2)), (0, 9), "nothing moved");
    // one log of another kind and one flint in the pack: one of each comes
    put(&mut s, 5, "iron chest", Stack::new(flint, 5));
    s.clients[0].slots[0] = Some(Stack::new(log, 1));
    s.clients[0].slots[1] = Some(Stack::new(flint, 1));
    assert_eq!(ask(&mut s).unwrap().0, "Out of the chests near you");
    assert_eq!((held(&s, log), held(&s, oak), held(&s, flint)), (1, 1, 2));
    assert_eq!((left(&s, 2), left(&s, 5)), (8, 4));
    assert_eq!(ask(&mut s), None, "all there: nothing more comes");
    // both logs come off one stack; two flint in one cell of the grid are enough for its two
    s.clients[0].slots.fill(None);
    s.clients[0].slots[items::CRAFT_AT] = Some(Stack::new(flint, 2));
    assert_eq!(ask(&mut s).unwrap().1, "2 oak log");
    assert_eq!((held(&s, oak), left(&s, 2), left(&s, 5)), (2, 6, 4));
    // one free slot, and a stone in the grid that has to go back into it: no room
    s.clients[0].slots.fill(None);
    for k in items::usable(&s.clients[0].slots.clone()).skip(1) {
        s.clients[0].slots[k] = Some(Stack::new(stick, ITEMS.stack(stick)));
    }
    s.clients[0].slots[items::CRAFT_AT] = Some(Stack::new(ITEMS.named("granite").unwrap(), 1));
    assert_eq!(ask(&mut s).unwrap().0, "Your pack is full");
    assert_eq!((left(&s, 2), left(&s, 5)), (6, 4), "nothing moved");
}

/// Looking at a chest tells its player what is in it, at once and again as it changes; not from far off, and nobody else.
#[test]
fn a_chest_looked_at_says_what_it_holds() {
    let (mut s, links) = server_with(2);
    let (pole, _) = on_land(&s);
    for l in &links {
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    }
    s.tick();
    let feet = s.world.block_at(s.clients[0].phys.pos);
    let at = Block { pos: feet.pos + glam::IVec3::new(2, 0, 1), ..feet };
    let far = Block { pos: feet.pos + glam::IVec3::new(40, 0, 6), ..feet };
    let flint = ITEMS.named("flint").unwrap();
    for b in [at, far] {
        s.world.set_block(b, BLOCKS.id("chest"));
    }
    let told = |l: &engine::net::Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Inside { at, inside } = m { Some((at, inside.words())) } else { None }).collect::<Vec<_>>();
    links.iter().for_each(|l| _ = told(l));
    links[0].send(ToServer::Look(Some(at)));
    s.tick();
    assert_eq!(told(&links[0]), [(at, "Empty".to_string())], "a chest nobody put anything in");
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[3] = Some(Stack::new(flint, 7));
    s.chests.insert(key(at), slots);
    (0..TICK_HZ as u32 + 1).for_each(|_| s.tick());
    let news = told(&links[0]);
    assert_eq!(news.len(), 1, "{news:?}");
    assert!(news[0].1.starts_with("7 flint, "));
    (0..TICK_HZ as u32 + 1).for_each(|_| s.tick());
    assert!(told(&links[0]).is_empty(), "told again only as it changes");
    links[0].send(ToServer::Look(Some(far)));
    (0..TICK_HZ as u32 + 1).for_each(|_| s.tick());
    assert!(told(&links[0]).is_empty(), "too far");
    // (the same one, stood beside; then another that holds the same)
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: far.pos + glam::IVec3::X, ..far });
    links[0].send(ToServer::Look(None));
    links[0].send(ToServer::Look(Some(far)));
    s.tick();
    assert_eq!(told(&links[0]), [(far, "Empty".to_string())]);
    let next = Block { pos: far.pos + glam::IVec3::Z, ..far };
    s.world.set_block(next, BLOCKS.id("chest"));
    links[0].send(ToServer::Look(Some(next)));
    s.tick();
    assert_eq!(told(&links[0]), [(next, "Empty".to_string())]);
    assert!(told(&links[1]).is_empty(), "the other looked at nothing");
}

/// A press turns the rows by what the server holds, whole; a dead player's turns nothing.
#[test]
fn the_rows_turn_on_the_server() {
    let (mut s, links) = server_with(1);
    s.tick();
    let [flint, log] = ["flint", "log"].map(|n| ITEMS.named(n).unwrap());
    s.clients[0].slots.fill(None);
    (s.clients[0].slots[0], s.clients[0].slots[items::ROWS_AT]) = (Some(Stack::new(flint, 7)), Some(Stack::new(log, 3)));
    let was = s.clients[0].slots.clone();
    drain(&links[0]);
    links[0].send(ToServer::Rows { back: false });
    s.tick();
    assert_eq!(s.clients[0].slots[0], Some(Stack::new(log, 3)));
    assert!(drain(&links[0]).into_iter().any(|m| matches!(m, ToClient::Inventory { slots, .. } if slots == s.clients[0].slots)), "told");
    links[0].send(ToServer::Rows { back: true });
    s.tick();
    assert_eq!(s.clients[0].slots, was);
    s.clients[0].vitals.dead = Some(Default::default());
    links[0].send(ToServer::Rows { back: false });
    s.tick();
    assert_eq!(s.clients[0].slots, was, "dead");
}

/// Restock: the hotbar's stacks are filled up out of the chests round about, no fuller than a stack, not into empty slots, nor the pack's rows,
/// nor out of a request chest or one too far; what is told is what came.
#[test]
fn the_hotbar_is_filled_up_out_of_the_chests() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let feet = s.world.block_at(s.clients[0].phys.pos);
    let at = |d: i32| Block { pos: feet.pos + glam::IVec3::new(d, 0, 6), ..feet };
    let [flint, log, stick] = ["flint", "log", "stick"].map(|n| ITEMS.named(n).unwrap());
    for (d, block, held) in [(2, "chest", vec![(log, 20), (flint, 3)]), (4, "iron chest", vec![(log, 64), (stick, 9)]), (3, "request chest", vec![(flint, 9); 12]), (30, "chest", vec![(flint, 16)])] {
        s.world.set_block(at(d), BLOCKS.id(block));
        let mut slots = vec![None; items::CHEST_SLOTS];
        held.iter().enumerate().for_each(|(k, h)| slots[k] = Some(Stack::new(h.0, h.1)));
        s.chests.insert(key(at(d)), slots);
    }
    let ask = |s: &mut Server| {
        (0..5).for_each(|_| s.tick());
        drain(l);
        l.send(ToServer::Restock);
        s.tick();
        drain(l).into_iter().find_map(|m| if let ToClient::Notice(n) = m { Some((n.title, n.todo)) } else { None }).unwrap()
    };
    let all = |s: &Server| [flint, log, stick].map(|i| items::count(&s.clients[0].slots, i) + s.chests.values().flatten().flatten().filter(|t| t.item == i).map(|t| t.n as u32).sum::<u32>());
    s.clients[0].slots.fill(None);
    assert_eq!(ask(&mut s).0, "Nothing to fill up");
    s.clients[0].slots[0] = Some(Stack::new(log, 14));
    s.clients[0].slots[5] = Some(Stack::new(flint, 1));
    s.clients[0].slots[items::ROWS_AT] = Some(Stack::new(stick, 1));
    let was = all(&s);
    assert_eq!(ask(&mut s), ("Out of the chests near you".into(), "50 log, 3 flint".into()));
    assert_eq!((s.clients[0].slots[0], s.clients[0].slots[5]), (Some(Stack::new(log, 64)), Some(Stack::new(flint, 4))));
    assert_eq!(s.clients[0].slots[items::ROWS_AT], Some(Stack::new(stick, 1)), "the pack's rows stay");
    assert_eq!(s.clients[0].slots.iter().flatten().count(), 3, "no empty slot filled");
    assert_eq!(all(&s), was, "nothing made or lost");
    assert!(!s.chests.contains_key(&key(at(2))) && s.chests[&key(at(4))][0] == Some(Stack::new(log, 34)), "the nearest first, emptied");
    assert_eq!(ask(&mut s).0, "Nothing to fill up with", "no more flint near");
}
