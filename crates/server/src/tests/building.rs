//! Building and decorating (ADR 0419): fences and openings.
use super::*;

/// A gate and a trapdoor go down turned (the server's facing, or as drawn); the place button swings each into its open
/// twin of the same turn; a save keeps them; dug open, each gives its item once.
#[test]
fn a_gate_and_a_trapdoor_go_down_turned_swing_and_are_kept() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| BLOCKS.id(n);
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let at = |dj: i32| Block { pos: under.pos + glam::IVec3::new(2, dj, 1), ..under };
    for dj in [0, 2] {
        s.world.set_block(under_of(at(dj)), id("stone"));
        for dz in 0..3 {
            s.world.set_block(Block { pos: at(dj).pos + glam::IVec3::Z * dz, ..at(dj) }, AIR);
        }
    }
    let (gate, hatch) = (id("wooden gate"), id("wooden trapdoor"));
    l.send(ToServer::Chat("/give wooden_gate 1".into()));
    l.send(ToServer::Chat("/give wooden_trapdoor 1".into()));
    s.tick();
    let want = edit::facing(&s.world, at(0), gate, s.clients[0].phys.fwd, None);
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(at(0)), material: gate, put: None });
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(at(2)), material: hatch, put: Some(id("wooden trapdoor 3")) });
    s.tick();
    assert_eq!((s.world.block(at(0)), s.world.block(at(2))), (want, id("wooden trapdoor 3")));
    assert_eq!(BLOCKS.get(want).unwrap().faces, Some(gate), "a turn of the gate");
    assert_eq!((items::count(&s.clients[0].slots, gate), items::count(&s.clients[0].slots, hatch)), (0, 0), "each taken from the slots");
    // another item's twin is no turn of this one: it goes down by the look instead
    l.send(ToServer::Chat("/give wooden_gate 1".into()));
    s.tick();
    let beside = Block { pos: at(0).pos + glam::IVec3::Z, ..at(0) };
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(beside), material: gate, put: Some(id("open wooden trapdoor 2")) });
    s.tick();
    assert_eq!(s.world.block(beside), want);
    s.world.set_block(beside, AIR);
    for b in [at(0), at(2)] {
        let shut = s.world.block(b);
        let open = BLOCKS.get(shut).unwrap().opens.unwrap();
        l.send(ToServer::Use(b));
        s.tick();
        assert_eq!(s.world.block(b), open);
        assert!(!BLOCKS.solid(open) && BLOCKS.get(open).unwrap().turn == BLOCKS.get(shut).unwrap().turn);
        l.send(ToServer::Use(b));
        s.tick();
        assert_eq!(s.world.block(b), shut);
        l.send(ToServer::Use(b));
        s.tick();
    }
    // a save keeps them open and turned as they stand
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    for b in [at(0), at(2)] {
        assert_eq!(back.world.block(b), s.world.block(b));
        assert!(!BLOCKS.solid(back.world.block(b)));
    }
    // dug open, each gives its item, once
    for (k, b) in [at(0), at(2)].into_iter().enumerate() {
        l.send(ToServer::Dig(Some(Shape::one(b))));
        s.tick();
        let t = edit::dig_time(&s.world, &Shape::one(b));
        wait(&mut s, t * 1.05);
        l.send(ToServer::Edit { seq: 10 + k as u32, shape: Shape::one(b), material: AIR, put: None });
        s.tick();
        assert_eq!(s.world.block(b), AIR);
    }
    let mut got: Vec<(u16, u16)> = lying(&s).iter().flatten().map(|x| (x.item, x.n)).chain(s.clients[0].slots.iter().flatten().map(|x| (x.item, x.n))).collect();
    got.sort();
    assert_eq!(got, vec![(gate, 1), (hatch, 1)]);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Family 2: a door of each kind is two blocks tall and faces the look it was placed along, the place button on either
/// half swings both into the open twins of the same turn, and dug it gives one door; a window and a shutter swing
/// open to be climbed through, a pane and bars do not.
#[test]
fn a_door_of_each_kind_is_two_high_turned_and_swings_as_one() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| BLOCKS.id(n);
    let def = |b: u16| BLOCKS.get(b).unwrap();
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [0.0, 1.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let low = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    let high = Block { pos: low.pos + glam::IVec3::Z, ..low };
    for (k, name) in ["wooden door", "iron door", "sliding door"].into_iter().enumerate() {
        s.world.set_block(under_of(low), id("stone"));
        for dz in 0..3 {
            s.world.set_block(Block { pos: low.pos + glam::IVec3::Z * dz, ..low }, AIR);
        }
        let door = id(name);
        l.send(ToServer::Chat(format!("/give {} 1", name.replace(' ', "_"))));
        s.tick();
        let want = edit::facing(&s.world, low, door, s.clients[0].phys.fwd, None);
        assert!(def(want).faces == Some(door) && def(door).decor == (name != "wooden door"), "{name}");
        l.send(ToServer::Edit { seq: k as u32 * 2 + 1, shape: Shape::one(low), material: door, put: None });
        s.tick();
        let top = def(want).above.unwrap();
        assert_eq!((s.world.block(low), s.world.block(high)), (want, top), "{name}");
        assert_eq!(def(top).turn, def(want).turn, "{name}: its top half faces as it does");
        for b in [high, low] {
            let (was_low, was_high) = (s.world.block(low), s.world.block(high));
            l.send(ToServer::Use(b));
            s.tick();
            assert_eq!((s.world.block(low), s.world.block(high)), (def(was_low).opens.unwrap(), def(was_high).opens.unwrap()), "{name}");
        }
        assert_eq!(s.world.block(low), want, "{name}: swung open and shut again");
        l.send(ToServer::Use(low));
        s.tick();
        assert!(!BLOCKS.solid(s.world.block(low)) && !BLOCKS.solid(s.world.block(high)) && def(s.world.block(high)).turn == def(want).turn, "{name}");
        l.send(ToServer::Dig(Some(Shape::one(high))));
        s.tick();
        let t = edit::dig_time(&s.world, &Shape::one(high));
        wait(&mut s, t * 1.05);
        l.send(ToServer::Edit { seq: k as u32 * 2 + 2, shape: Shape::one(high), material: AIR, put: None });
        s.tick();
        assert_eq!((s.world.block(low), s.world.block(high)), (AIR, AIR), "{name}");
        let got: u16 = lying(&s).iter().flatten().chain(s.clients[0].slots.iter().flatten()).filter(|x| x.item == door).map(|x| x.n).sum();
        assert_eq!(got, 1, "{name}: one door back");
    }
    // a window and a shutter swing open (walked through), turned as they were placed
    for name in ["wooden window", "wooden shutter"] {
        let b = id(name);
        l.send(ToServer::Chat(format!("/give {} 1", name.replace(' ', "_"))));
        s.tick();
        let want = edit::facing(&s.world, low, b, s.clients[0].phys.fwd, None);
        l.send(ToServer::Edit { seq: 20 + b as u32, shape: Shape::one(low), material: b, put: None });
        s.tick();
        assert_eq!(s.world.block(low), want, "{name}");
        l.send(ToServer::Use(low));
        s.tick();
        let open = s.world.block(low);
        assert!(open == def(want).opens.unwrap() && !BLOCKS.solid(open) && def(open).drops == Some(b), "{name}");
        s.world.set_block(low, AIR);
    }
    // a pane and bars do not swing
    for name in ["glass pane", "iron bars"] {
        assert!(def(id(name)).opens.is_none() && def(id(name)).decor && BLOCKS.solid(id(name)), "{name}");
    }
}

/// Family 3: the place button on a holder puts one of what is in hand on it, and with the hand empty (or the holder
/// full) takes the last one back; every client is told what it shows, as a pile's slots under its cell; it is no pile
/// (nobody walking by picks it up); a save keeps it; with the holder gone, what it held lies there.
#[test]
fn a_holder_takes_shows_and_gives_back() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| BLOCKS.id(n);
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let at = |dj: i32| Block { pos: under.pos + glam::IVec3::new(2, dj, 1), ..under };
    let (shelf, pot) = (at(0), at(1));
    for (b, name) in [(shelf, "wall shelf 2"), (pot, "flower pot")] {
        s.world.set_block(under_of(b), id("stone"));
        s.world.set_block(Block { pos: b.pos + glam::IVec3::Z, ..b }, AIR);
        s.world.set_block(b, id(name));
    }
    let stick = ITEMS.named("stick").unwrap();
    l.send(ToServer::Chat("/give stick 4".into()));
    s.tick();
    let hand = s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == stick)).unwrap();
    l.send(ToServer::Hand(hand as u8));
    s.tick();
    drain(l);
    let held = |s: &Server| s.clients[0].slots[hand].map_or(0, |x| x.n);
    let told = |l: &Link<ToServer, ToClient>, b: Block| drain(l).into_iter().filter_map(|m| if let ToClient::Piles(v) = m { v.into_iter().find(|p| p.0 == b).map(|p| p.1) } else { None }).next_back();
    let one = Some(Stack::new(stick, 1));
    // one at a time onto the shelf, each told to the client
    for n in 1..=3u16 {
        l.send(ToServer::Use(shelf));
        s.tick();
        let want: Vec<Slot> = (0..3).map(|k| (k < n).then(|| Stack::new(stick, 1))).collect();
        assert_eq!((s.shown(shelf), told(l, shelf), held(&s)), (Some(want.clone()), Some(want), 4 - n));
    }
    // full, with one more in hand: the place button takes the last one back
    l.send(ToServer::Use(shelf));
    s.tick();
    assert_eq!((s.shown(shelf), held(&s)), (Some(vec![one, one, None]), 2));
    // a pot holds one; the hand empty takes it back
    l.send(ToServer::Use(pot));
    s.tick();
    assert_eq!((s.shown(pot), held(&s)), (Some(vec![one]), 1));
    l.send(ToServer::Use(pot));
    s.tick();
    assert_eq!((s.shown(pot), told(l, pot), held(&s)), (Some(vec![None]), Some(Vec::new()), 2), "taken back: nothing shown, the client told so");
    // no pile: a player standing on it for a while picks nothing up
    assert!(!s.piles.contains_key(&key(shelf)));
    for _ in 0..40 {
        s.tick();
    }
    assert_eq!(s.shown(shelf), Some(vec![one, one, None]));
    // a save keeps it, and one who joins is told
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.shown(shelf), Some(vec![one, one, None]));
    assert_eq!(back.all_shown(), vec![(shelf, vec![one, one, None])]);
    // swung or turned it still holds; gone, what it held lies there and nothing is shown
    s.world.set_block(shelf, id("wall shelf"));
    s.tick();
    assert_eq!(s.shown(shelf), Some(vec![one, one, None]));
    s.world.set_block(shelf, AIR);
    s.tick();
    assert_eq!(s.shown(shelf), None);
    let n: u16 = lying(&s).iter().flatten().filter(|x| x.item == stick).map(|x| x.n).sum();
    assert_eq!((n, held(&s)), (2, 2));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Family 4: `/sign a|b` writes the sign ahead of the look, within reach: four lines of sixteen plain characters,
/// cleaned by the server; every client is told, a save keeps it, one who joins is told; an empty text wipes it; dug,
/// the sign gives one sign and its text is no thing lying about.
#[test]
fn a_sign_is_written_cleaned_told_and_kept() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| BLOCKS.id(n);
    let (pole, under) = on_land(&s);
    // (the look along the grid's i, at the cell two ahead)
    let mid = |di: i32| s.world.block_centre(Block { pos: under.pos + glam::IVec3::new(di, 0, 2), ..under });
    let look = (mid(2) - mid(0)).normalize().as_vec3().to_array();
    l.send(ToServer::Move { pos: pole.to_array(), fwd: look, pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    // (at the eye's height: the look is a ray, the review of family 4)
    let at = |di: i32, dj: i32| Block { pos: under.pos + glam::IVec3::new(di, dj, 3), ..under };
    // two signs in reach: the one the look goes to is the one written
    let ahead = at(2, 0);
    let behind = Block { pos: under.pos * 2 - ahead.pos + glam::IVec3::new(0, 0, 6), ..under };
    for b in [ahead, behind] {
        s.world.set_block(under_of(b), id("stone"));
        s.world.set_block(b, id("wooden sign 1"));
    }
    drain(l);
    let told = |l: &Link<ToServer, ToClient>, b: Block| drain(l).into_iter().filter_map(|m| if let ToClient::Piles(v) = m { v.into_iter().find(|p| p.0 == b).map(|p| p.1) } else { None }).next_back();
    l.send(ToServer::Chat(format!("/sign Mine  shaft|keep{}out! {}|a line that is far too long|4|5", char::from(9u8), char::from_u32(0xe9).unwrap())));
    s.tick();
    let want = ["Mine  shaft".to_string(), "keepout!".into(), "a line that is f".into(), "4".into()];
    assert_eq!((s.sign(ahead), s.sign(behind)), (Some(want.clone()), Some(Default::default())));
    assert_eq!(told(l, ahead).map(|v| engine::signs::read(&v)), Some(want.clone()));
    assert!(!s.piles.contains_key(&key(ahead)), "no pile to pick up");
    // kept by a save, told to one who joins
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.sign(ahead), Some(want.clone()));
    assert_eq!(back.all_shown().into_iter().map(|p| (p.0, engine::signs::read(&p.1))).collect::<Vec<_>>(), vec![(ahead, want.clone())]);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // the place button on a sign takes nothing from the hand (it is no holder)
    l.send(ToServer::Chat("/give stick 1".into()));
    l.send(ToServer::Use(ahead));
    s.tick();
    assert_eq!(s.sign(ahead), Some(want.clone()));
    // its page names the cell: written with the look elsewhere, not from far off, and a line of chat says nothing of it
    l.send(ToServer::Move { pos: pole.to_array(), fwd: look, pitch: 1.2 });
    s.tick();
    drain(l);
    l.send(ToServer::Sign(ahead, "|Page".into()));
    s.tick();
    assert_eq!((s.sign(ahead).unwrap()[1].as_str(), s.sign(behind)), ("Page", Some(Default::default())));
    assert!(drain(l).iter().all(|m| !matches!(m, ToClient::Chat(_) | ToClient::Notice(_))));
    let off = Block { pos: ahead.pos + glam::IVec3::X * 12, ..ahead };
    s.world.set_block(off, id("wooden sign 1"));
    l.send(ToServer::Sign(off, "far".into()));
    l.send(ToServer::Sign(Block { pos: under.pos, ..ahead }, "no sign".into()));
    s.tick();
    assert_eq!(s.sign(off), Some(Default::default()));
    let told_why: Vec<_> = drain(l).into_iter().filter_map(|m| if let ToClient::Notice(n) = m { Some(n.title) } else { None }).collect();
    assert_eq!(told_why, ["The sign is too far away", "The sign is gone"]);
    s.world.set_block(off, AIR);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: look, pitch: 0.0 });
    l.send(ToServer::Sign(ahead, want.join("|")));
    s.tick();
    // the look's pitch chooses between two in one heading (the review): the one over it, looked up at
    let over = Block { pos: ahead.pos + glam::IVec3::Z, ..ahead };
    s.world.set_block(over, id("wooden sign 1"));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: look, pitch: 0.5 });
    s.tick();
    l.send(ToServer::Chat("/sign up".into()));
    s.tick();
    assert_eq!((s.sign(over).unwrap()[0].as_str(), s.sign(ahead)), ("up", Some(want.clone())));
    s.world.set_block(over, AIR);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: look, pitch: 0.0 });
    s.tick();
    // anyone writes a sign, not only an operator (the review); a text of nothing but bars wipes and says so
    s.admin_all = false;
    drain(l);
    l.send(ToServer::Chat("/sign |".into()));
    s.tick();
    assert!(drain(l).iter().any(|m| m.told().is_some_and(|t| t == "the sign is wiped")));
    assert_eq!(s.sign(ahead), Some(Default::default()));
    l.send(ToServer::Chat("/sign Mine".into()));
    s.tick();
    assert_eq!(s.sign(ahead).unwrap()[0], "Mine");
    // wiped by an empty text; told so
    l.send(ToServer::Chat("/sign".into()));
    s.tick();
    assert_eq!((s.sign(ahead), told(l, ahead)), (Some(Default::default()), Some(Vec::new())));
    // out of reach: nothing is written
    l.send(ToServer::Chat("/sign again".into()));
    s.tick();
    assert_eq!(s.sign(ahead).unwrap()[0], "again");
    l.send(ToServer::Move { pos: (pole + (pole - s.world.bodies[0].centre).normalize().any_orthonormal_vector() * 30.0).to_array(), fwd: look, pitch: 0.0 });
    s.tick();
    l.send(ToServer::Chat("/sign far".into()));
    s.tick();
    assert_eq!(s.sign(ahead).unwrap()[0], "again");
    // gone: its text is no thing (nothing lies there), the cell told empty
    drain(l);
    s.world.set_block(ahead, AIR);
    s.tick();
    assert_eq!((s.sign(ahead), told(l, ahead)), (None, Some(Vec::new())));
    assert!(lying(&s).iter().flatten().all(|x| BLOCKS.get(x.item).is_none_or(|d| d.sign.is_none())), "{:?}", lying(&s));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// The review of family 4: a cell that changes kind within a tick never turns a sign's text into things, nor
/// things into text: a chest where a sign stood is empty; a sign where a chest stood lays the chest's things down.
#[test]
fn a_signs_text_never_turns_into_things() {
    let (mut s, _links) = server_with(1);
    let id = |n: &str| BLOCKS.id(n);
    let (_, under) = on_land(&s);
    let at = |di: i32| Block { pos: under.pos + glam::IVec3::new(di, 0, 1), ..under };
    let full = |v: Vec<Slot>| v.into_iter().chain(std::iter::repeat(None)).take(engine::items::CHEST_SLOTS).collect::<Vec<Slot>>();
    let stick = Stack::new(ITEMS.named("stick").unwrap(), 3);
    s.world.set_block(at(2), id("wooden sign"));
    s.chests.insert(key(at(2)), full(engine::signs::slots(id("wooden sign"), &engine::signs::lines("no|thing"))));
    s.world.set_block(at(3), id("chest"));
    s.chests.insert(key(at(3)), full(vec![Some(stick)]));
    s.tick();
    assert_eq!(s.sign(at(2)).unwrap()[0], "no");
    // swapped between two ticks' checks
    s.world.set_block(at(2), id("chest"));
    s.world.set_block(at(3), id("wooden sign"));
    s.tick();
    assert!(s.chests.get(&key(at(2))).is_none_or(|v| v.iter().all(Option::is_none)), "{:?}", s.chests.get(&key(at(2))));
    assert_eq!(s.sign(at(3)), Some(Default::default()));
    assert_eq!(lying(&s).into_iter().flatten().collect::<Vec<_>>(), vec![stick]);
}

/// Family 5: the place button seats a player on a stool, a bench and an armchair, turned ones too.
#[test]
fn the_new_seats_are_sat_on() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let seat = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    for name in ["stool", "bench", "bench 1", "armchair", "armchair 2"] {
        s.world.set_block(seat, BLOCKS.id(name));
        l.send(ToServer::Use(seat));
        s.tick();
        assert!(s.clients[0].seat.is_some(), "{name}");
        s.clients[0].seat = None;
    }
    s.world.set_block(seat, BLOCKS.id("bookshelf"));
    l.send(ToServer::Use(seat));
    s.tick();
    assert!(s.clients[0].seat.is_none());
}

/// A chest dug and a sign put in its cell in one tick, then written at once: the chest's things are laid down, not
/// written over (they were gone, the ledger short).
#[test]
fn a_sign_written_where_a_chest_stood_this_tick_keeps_its_things() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    let mid = |di: i32| s.world.block_centre(Block { pos: under.pos + glam::IVec3::new(di, 0, 2), ..under });
    let look = (mid(2) - mid(0)).normalize().as_vec3().to_array();
    l.send(ToServer::Move { pos: pole.to_array(), fwd: look, pitch: 0.0 });
    s.tick();
    let ahead = Block { pos: under.pos + glam::IVec3::new(2, 0, 3), ..under };
    s.world.set_block(under_of(ahead), BLOCKS.id("stone"));
    let stick = Stack::new(ITEMS.named("stick").unwrap(), 3);
    // (as the chest's dig and the sign's placing leave it within a tick: the chest's slots still under the sign)
    s.world.set_block(ahead, BLOCKS.id("wooden sign 1"));
    s.chests.insert(key(ahead), std::iter::once(Some(stick)).chain(std::iter::repeat(None)).take(engine::items::CHEST_SLOTS).collect());
    l.send(ToServer::Chat("/sign hi".into()));
    s.tick();
    assert_eq!(lying(&s).into_iter().flatten().collect::<Vec<_>>(), vec![stick], "the chest's things lie there");
}

/// Bug (the developer, 2026-12-09): aimed at the side of a shaft or a rail, thin models, the new piece goes in the cell
/// beside it (`edit::aim`'s cell before), as the client predicts; the server took it back and the item came home.
#[test]
fn a_shaft_or_rail_placed_beside_another_stays() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| BLOCKS.id(n);
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let at = |dj: i32| Block { pos: under.pos + glam::IVec3::new(2, dj, 1), ..under };
    for (k, item) in ["wooden shaft", "rail"].into_iter().enumerate() {
        let (a, b) = (at(3 * k as i32), at(3 * k as i32 + 1));
        for c in [a, b] {
            s.world.set_block(under_of(c), id("stone"));
            s.world.set_block(c, AIR);
            s.world.set_block(Block { pos: c.pos + glam::IVec3::Z, ..c }, AIR);
        }
        l.send(ToServer::Chat(format!("/give {} 2", item.replace(' ', "_"))));
        s.tick();
        drain(l);
        let m = id(item);
        l.send(ToServer::Edit { seq: 1 + 2 * k as u32, shape: Shape::one(a), material: m, put: None });
        s.tick();
        assert_ne!(s.world.block(a), AIR, "{item}: the first");
        // the client aims at its side: the cell before is the one beside it
        let eye = s.world.block_centre(b) + (s.world.block_centre(b) - s.world.block_centre(a)) * 1.5;
        let (hit, before) = edit::aim(&s.world, eye, (s.world.block_centre(a) - eye).normalize(), 5.0).expect("aimed");
        assert_eq!((hit, before), (a, b), "{item}: aimed at its side");
        l.send(ToServer::Edit { seq: 2 + 2 * k as u32, shape: Shape::one(before), material: m, put: Some(edit::facing(&s.world, before, m, s.clients[0].phys.fwd, Some(before.pos - hit.pos))) });
        s.tick();
        let got = drain(l);
        assert!(got.contains(&ToClient::Done { seq: 2 + 2 * k as u32, ok: true }), "{item}: refused: {got:?}");
        assert_eq!(items::count(&s.clients[0].slots, m), 0, "{item}: both used");
    }
}
