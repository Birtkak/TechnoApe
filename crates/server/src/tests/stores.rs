use super::*;
use engine::stores::{Found, Told};

fn told(l: &Link<ToServer, ToClient>) -> Told {
    drain(l).into_iter().filter_map(|m| if let ToClient::Stores(t) = m { Some(t) } else { None }).last().expect("an answer")
}

/// The chests of the player's world counted together, and one item's chests, the nearest first; a sign's text, what a request chest asks for
/// and what lies on another world are none of them.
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
    l.send(ToServer::Stores(None));
    (0..5).for_each(|_| s.tick());
    let all = told(l);
    assert_eq!(all, Told::All { body: feet.body, items: vec![(stick, 11), (flint, 9)] });
    assert!(engine::net::fits(&s.world, &ToClient::Stores(all)));
    l.send(ToServer::Stores(Some(stick)));
    (0..5).for_each(|_| s.tick());
    let found = told(l);
    assert_eq!(found, Told::Found(Found { item: stick, spots: vec![(at(3), 4), (at(9), 7)], chests: 2, n: 11, away: vec![(1, 30)], aboard: 0 }));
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
