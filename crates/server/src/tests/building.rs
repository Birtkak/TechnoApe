//! Building and decorating (ADR 0419): fences and openings.
use super::*;

/// A gate and a trapdoor go down turned (by the server's own facing, or as the client drew it), the place button swings
/// each into its open twin of the same turn and back, a save keeps them as they stand, and dug open each gives its
/// item once.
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
