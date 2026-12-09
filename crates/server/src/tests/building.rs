//! Building and decorating (ADR 0417): fences and openings.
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
