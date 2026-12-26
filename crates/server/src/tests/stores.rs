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
    l.send(ToServer::Stash(0));
    s.tick();
    assert_eq!((n(&s, 2), n(&s, 5), n(&s, 3)), (most, 4 + 9, 1));
    let c = &s.clients[0].slots;
    assert_eq!((c[0].map(|s| s.n), c[items::ROWS_AT], c[items::ROWS_AT + 3].map(|s| s.n)), (Some(7), None, Some(6)));
    let card = drain(l).into_iter().find_map(|m| if let ToClient::Notice(n) = m { Some(n) } else { None }).expect("a card");
    assert_eq!((card.title.as_str(), card.todo.as_str()), ("Put into 2 chests", "10 stick"));
    // nothing more to put away; the item list, asked for in the same tick, does not swallow the press
    (0..5).for_each(|_| s.tick());
    l.send(ToServer::Stores(None));
    l.send(ToServer::Stash(0));
    s.tick();
    assert!(drain(l).into_iter().any(|m| matches!(m, ToClient::Notice(n) if n.title == "Nothing put away" && n.todo.chars().count() <= engine::notice::TODO)));
    // chests that hold the same, but full
    for d in [2, 5] {
        s.chests.insert(key(at(d)), vec![Some(Stack::new(stick, most)); items::CHEST_SLOTS]);
    }
    s.clients[0].slots[items::ROWS_AT] = Some(Stack::new(stick, 3));
    (0..5).for_each(|_| s.tick());
    l.send(ToServer::Stash(0));
    s.tick();
    assert!(drain(l).into_iter().any(|m| matches!(m, ToClient::Notice(n) if n.todo.contains("are full"))));
    // room again, but the place is locked: it stays, and the card says why
    s.chests.insert(key(at(2)), chest(&[Stack::new(stick, 1)], items::CHEST_SLOTS));
    (0..5).for_each(|_| s.tick());
    l.send(ToServer::Stash(1 << items::ROWS_AT));
    s.tick();
    assert!(drain(l).into_iter().any(|m| matches!(m, ToClient::Notice(n) if n.todo.contains("locked places") && n.todo.chars().count() <= engine::notice::TODO)));
    assert_eq!(s.clients[0].slots[items::ROWS_AT].map(|s| s.n), Some(3));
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
    let told = |l: &engine::net::Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Inside { at, inside } = m { Some((at, inside.items.first().map_or(inside.room(), |i| format!("{} {}", i.1, ITEMS.name(i.0))))) } else { None }).collect::<Vec<_>>();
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
    assert_eq!(news[0].1, "7 flint");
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

/// Who has a chest's window open names it; another at it and one who looks at it read the name, it is saved, and it goes with the chest.
#[test]
fn a_chest_is_named_by_who_has_it_open() {
    let (mut s, links) = server_with(2);
    let (pole, _) = on_land(&s);
    for l in &links {
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    }
    s.tick();
    let feet = s.world.block_at(s.clients[0].phys.pos);
    let at = |d: i32| Block { pos: feet.pos + glam::IVec3::new(2, d, 1), ..feet };
    s.world.set_block(at(0), BLOCKS.id("iron chest"));
    s.world.set_block(at(1), BLOCKS.id("robot station"));
    let named = |l: &engine::net::Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Doing { name, .. } = m { Some(name) } else { None }).next_back();
    // not while it is shut
    links[0].send(ToServer::Name(at(0), "Ores".into()));
    s.tick();
    assert!(s.labels.cells.is_empty());
    links.iter().for_each(|l| l.send(ToServer::Use(at(0))));
    s.tick();
    assert_eq!(named(&links[1]).as_deref(), Some(""), "open, with no name yet");
    links[0].send(ToServer::Name(at(0), "  Ores and other things that are long \n".into()));
    s.tick();
    for l in &links {
        assert_eq!(named(l).as_deref(), Some("Ores and other thing"), "both read it at once");
    }
    links[1].send(ToServer::Look(Some(at(0))));
    s.tick();
    let seen = drain(&links[1]).into_iter().find_map(|m| if let ToClient::Inside { inside, .. } = m { Some(inside.name) } else { None });
    assert_eq!(seen.as_deref(), Some("Ores and other thing"));
    let back = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!((back.labels.cells.len(), &back.labels), (1, &s.labels));
    // a machine that only opens such a window has none
    links[0].send(ToServer::Use(at(1)));
    s.tick();
    links[0].send(ToServer::Name(at(1), "Robots".into()));
    s.tick();
    assert_eq!(s.labels.cells.len(), 1);
    // another chest in its place keeps it; none there: gone
    s.world.set_block(at(0), BLOCKS.id("storage chest"));
    s.tick();
    assert_eq!(s.labels.cells.len(), 1);
    s.world.set_block(at(0), engine::blocks::AIR);
    s.tick();
    assert!(s.labels.cells.is_empty());
}

/// What a broken save has for names that no player could give is left out.
#[test]
fn only_sound_names_are_read() {
    let b = Block { body: 0, face: 0, pos: glam::IVec3::ONE };
    let mut l = crate::labels::Labels::default();
    l.cells.insert(key(b), "Ores".into());
    l.cells.insert(key(Block { body: 999, ..b }), "Ores".into());
    l.cells.insert(key(Block { face: 1, ..b }), "x".repeat(21));
    l.aboard.insert((3, [0; 3]), "\u{1}".into());
    let l = l.sound(|b| b.body == 0);
    assert_eq!((l.cells.len(), l.aboard.len()), (1, 0));
}

/// The bin holds the last thing put in, more of the same as far as a stack goes; another thing takes its place and is what comes back. What it
/// lost is booked as gone, what comes back as made, and it goes with nobody through a drone or a save.
#[test]
fn the_bin_gives_the_last_thing_back() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    s.tick();
    let [stick, flint] = ["stick", "flint"].map(|n| ITEMS.named(n).unwrap());
    s.clients[0].slots[0] = Some(Stack::new(stick, 10));
    s.clients[0].slots[1] = Some(Stack::new(flint, 3));
    let held = |s: &Server, i: u16| items::count(&s.clients[0].slots, i) as i64;
    let booked = |s: &Server, i: u16| s.item_made.get(&i).copied().unwrap_or(0);
    let was = [stick, flint].map(|i| held(&s, i) - booked(&s, i));
    // (and a full bucket, whose water goes with it)
    let bucket = Stack { payload: engine::liquid::U as u64, ..Stack::new(ITEMS.named("water bucket").unwrap(), 1) };
    s.clients[0].slots[2] = Some(bucket);
    let water = s.water_ledger();
    drain(l);
    let go = |s: &mut Server, from: (Holder, u16), to: (Holder, u16), n: u16| {
        l.send(ToServer::Items { seq: 1, from, to, n });
        s.tick();
        assert_eq!([stick, flint].map(|i| held(s, i) - booked(s, i)), was, "the books agree");
        assert_eq!(s.water_ledger(), water, "and the water's");
        drain(l).into_iter().filter_map(|m| if let ToClient::Bin(b) = m { Some(b.map(|b| (b.item, b.n))) } else { None }).last()
    };
    let bin = (Holder::Bin, 0);
    assert_eq!(go(&mut s, (Holder::Ape, 0), bin, 4), Some(Some((stick, 4))));
    assert_eq!(go(&mut s, (Holder::Ape, 0), bin, 6), Some(Some((stick, 10))), "more of the same lies with it");
    assert_eq!(go(&mut s, bin, (Holder::Ape, 0), 10), Some(None), "all of it back");
    assert_eq!(held(&s, stick), 10);
    go(&mut s, (Holder::Ape, 0), bin, 10);
    assert_eq!(go(&mut s, (Holder::Ape, 1), bin, 3), Some(Some((flint, 3))), "the sticks are gone");
    // refused: more than there is, a slot it has not, its own slot; it is told again what lies there
    for (from, to, n) in [((Holder::Ape, 1), bin, 1), (bin, (Holder::Ape, 0), 4), (bin, bin, 3), (bin, (Holder::Ape, 9999), 3), (bin, (Holder::Ape, 2), 3)] {
        assert_eq!(go(&mut s, from, to, n), Some(Some((flint, 3))), "{from:?} {to:?} {n}");
    }
    assert_eq!((held(&s, stick), held(&s, flint)), (0, 0));
    // a full bucket and back, and lost for good; more than a stack: what is over is lost
    for (from, to) in [((Holder::Ape, 2), bin), (bin, (Holder::Ape, 2)), ((Holder::Ape, 2), bin)] {
        go(&mut s, from, to, 1);
    }
    let most = ITEMS.stack(stick);
    (0..2).for_each(|k| s.clients[0].slots[k] = Some(Stack::new(stick, most)));
    let was = held(&s, stick) - booked(&s, stick);
    for k in 0..2 {
        l.send(ToServer::Items { seq: 1, from: (Holder::Ape, k), to: bin, n: most });
        s.tick();
    }
    assert_eq!((s.clients[0].bin, held(&s, stick) - booked(&s, stick)), (Some(Stack::new(stick, most)), was));
    assert_eq!(s.water_ledger(), water);
}
