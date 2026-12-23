use super::*;

/// ADR 0117: a torch goes onto a floor or beside a wall, never into the open air or into water; a survival
/// player pays one for it, and its wall dug it drops as one torch in a pile, the items' ledger exact.
#[test]
fn a_torch_needs_a_floor_or_a_wall_and_drops_when_it_goes() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let (torch, stone) = (BLOCKS.id("torch"), BLOCKS.id("stone"));
    let at = |di: i32, dl: i32| Block { pos: dirt.pos + glam::IVec3::new(di, 0, dl), ..dirt };
    // a column of air two over, a stone floor at its foot and a stone wall beside it higher up
    for dl in 0..=6 {
        for di in 1..=3 {
            s.world.set_block(at(di, dl), AIR);
        }
    }
    s.world.set_block(at(2, 0), stone);
    s.world.set_block(at(3, 3), stone);
    l.send(ToServer::Chat("/give torch 3".into()));
    s.tick();
    drain(l);
    let (floor, wall, open) = (at(2, 1), at(2, 3), at(2, 5));
    for (seq, b) in [(1, floor), (2, wall), (3, open)] {
        l.send(ToServer::Edit { seq, shape: Shape::one(b), material: torch, put: None });
    }
    s.tick();
    let got = drain(l);
    for (seq, ok) in [(1, true), (2, true), (3, false)] {
        assert!(got.contains(&ToClient::Done { seq, ok }), "{seq}: {ok}");
    }
    assert_eq!((s.world.block(floor), s.world.block(wall), s.world.block(open)), (torch, torch, AIR));
    assert_eq!(items::count(&s.clients[0].slots, torch), 1, "two paid for, the third kept");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // the wall dug (creative, so it leaves no pile of its own): the torch on it drops as one torch
    l.send(ToServer::Creative(true));
    l.send(ToServer::Edit { seq: 4, shape: Shape::one(at(3, 3)), material: AIR, put: None });
    s.tick();
    let got = drain(l);
    assert_eq!(s.world.block(wall), AIR, "nothing holds it");
    assert_eq!(s.world.block(floor), torch, "the floor's stays");
    // the dig is the player's event, the torch's drop the world's (ADR 0149)
    let by = Some(s.clients[0].player.id);
    assert_eq!(events(&got), vec![Event::Edit { at: at(3, 3), was: stone, now: AIR, by }, Event::Edit { at: wall, was: torch, now: AIR, by: None }]);
    assert_eq!(loose_in(&got), vec![Stack::new(torch, 1)], "one torch lies");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A hanging lantern goes only under a solid block, never onto a floor; the block over it dug, it drops as one
/// lantern (it stayed in the air).
#[test]
fn a_hanging_lantern_hangs_from_a_roof_and_drops_when_it_goes() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let (lamp, stone) = (BLOCKS.id("hanging lantern"), BLOCKS.id("stone"));
    let at = |di: i32, dl: i32| Block { pos: dirt.pos + glam::IVec3::new(di, 0, dl), ..dirt };
    for dl in 0..=6 {
        for di in 1..=3 {
            s.world.set_block(at(di, dl), AIR);
        }
    }
    s.world.set_block(at(2, 0), stone);
    s.world.set_block(at(2, 5), stone);
    l.send(ToServer::Chat("/give hanging_lantern 2".into()));
    s.tick();
    drain(l);
    let (floor, roof) = (at(2, 1), at(2, 4));
    for (seq, b) in [(1, floor), (2, roof)] {
        l.send(ToServer::Edit { seq, shape: Shape::one(b), material: lamp, put: None });
    }
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: false }) && got.contains(&ToClient::Done { seq: 2, ok: true }), "on the floor refused, under the roof placed");
    assert_eq!((s.world.block(floor), s.world.block(roof)), (AIR, lamp));
    l.send(ToServer::Creative(true));
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(at(2, 5)), material: AIR, put: None });
    s.tick();
    let got = drain(l);
    assert_eq!(s.world.block(roof), AIR, "nothing holds it");
    assert_eq!(loose_in(&got), vec![Stack::new(lamp, 1)], "one lantern lies");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// ADR 0117 (review): a torch a falling block lands in, or that water covers, drops as one torch, the ledger
/// exact; a survival player's click takes one at once, as itself.
#[test]
fn a_torch_is_knocked_off_by_sand_and_water_and_taken_by_hand() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let (torch, stone, sand) = (BLOCKS.id("torch"), BLOCKS.id("stone"), BLOCKS.id("sand"));
    let at = |di: i32, dl: i32| Block { pos: dirt.pos + glam::IVec3::new(di, 0, dl), ..dirt };
    for dl in 0..=6 {
        for di in 1..=3 {
            s.world.set_block(at(di, dl), AIR);
        }
    }
    s.world.set_block(at(2, 0), stone);
    s.world.set_block(at(3, 0), stone);
    l.send(ToServer::Chat("/give torch 2".into()));
    s.tick();
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(at(2, 1)), material: torch, put: None });
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(at(3, 1)), material: torch, put: None });
    s.tick();
    assert_eq!((s.world.block(at(2, 1)), s.world.block(at(3, 1))), (torch, torch));
    // sand over the first falls into its cell: the torch is knocked off and lies as one
    s.world.set_block(at(2, 4), sand);
    s.falls.wake(&s.world, at(2, 4));
    for _ in 0..40 {
        s.tick();
    }
    assert_eq!(s.world.block(at(2, 1)), sand);
    let lying = |s: &Server| lying(s).iter().flatten().filter(|st| st.item == torch).map(|st| st.n as u32).sum::<u32>();
    assert_eq!(lying(&s), 1, "the knocked-off torch lies");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a survival click on the second takes it at once (no time held), as one torch
    drain(l);
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(at(3, 1)), material: AIR, put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 3, ok: true }));
    assert_eq!(s.world.block(at(3, 1)), AIR);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a torch under the sea (put there, as a flood would) pops off within a second
    let b = &s.world.bodies[0];
    let sea = b.layer_r(b.sea.unwrap());
    let d = (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    let wet = s.world.block_at(b.centre + d * (sea - 1.5));
    s.world.set_block(Block { pos: wet.pos - glam::IVec3::Z, ..wet }, stone);
    s.world.set_block(wet, torch);
    for _ in 0..TICK_HZ as u32 {
        s.tick();
    }
    assert_eq!(s.world.block(wet), AIR, "out of the water");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// ADR 0117: a torch is never placed in water, held up by a floor or not.
#[test]
fn a_torch_is_never_placed_in_water() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = &s.world.bodies[0];
    let sea = b.layer_r(b.sea.unwrap());
    // (a spiral of directions over the whole planet, the first over deep sea)
    let d = (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    let wet = s.world.block_at(b.centre + d * (sea - 1.5));
    assert!(s.world.water_surface(s.world.block_centre(wet)).is_some(), "the cell is under water");
    s.world.set_block(Block { pos: wet.pos - glam::IVec3::Z, ..wet }, BLOCKS.id("stone"));
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: (s.world.block_centre(wet) + d * 3.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(wet), material: BLOCKS.id("torch"), put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: false }));
    assert_eq!(s.world.block(wet), AIR);
}

/// A wooden door (ADR 0213, ADR 0215; bug 2026-11-25_20-00-42): one item, placed two blocks tall where that cell is
/// free; the place button on either half swings both, never shut on a player; digging either half drops one door.
#[test]
fn a_wooden_door_is_two_high_swings_as_one_and_digs_as_one() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let id = |n: &str| BLOCKS.id(n);
    let (door, top, open, open_top) = (id("wooden door"), id("wooden door top"), id("open wooden door"), id("open wooden door top"));
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let low = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    let high = Block { pos: low.pos + glam::IVec3::Z, ..low };
    let over = |b: Block| Block { pos: b.pos + glam::IVec3::Z, ..b };
    for b in [low, high, over(high)] {
        s.world.set_block(b, AIR);
    }
    s.world.set_block(under_of(low), BLOCKS.id("stone"));
    l.send(ToServer::Chat("/give wooden_door 2".into()));
    s.tick();
    // placed: two high, one door taken (as the client drew it; by the look alone it faces that, tests/building.rs)
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(low), material: door, put: Some(door) });
    s.tick();
    assert_eq!((s.world.block(low), s.world.block(high)), (door, top));
    assert_eq!(items::count(&s.clients[0].slots, door), 1);
    // the place button on the top half swings both, on the lower both back
    l.send(ToServer::Use(high));
    s.tick();
    assert_eq!((s.world.block(low), s.world.block(high)), (open, open_top));
    l.send(ToServer::Use(low));
    s.tick();
    assert_eq!((s.world.block(low), s.world.block(high)), (door, top));
    // not where the cell over it is taken
    let beside = Block { pos: low.pos + glam::IVec3::new(0, 2, 0), ..low };
    for b in [beside, over(beside)] {
        s.world.set_block(b, AIR);
    }
    s.world.set_block(under_of(beside), BLOCKS.id("stone"));
    s.world.set_block(over(beside), BLOCKS.id("stone"));
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(beside), material: door, put: None });
    s.tick();
    assert_eq!(s.world.block(beside), AIR, "no room for its top half");
    // dug open by its top half: both go, one door drops
    l.send(ToServer::Use(low));
    s.tick();
    assert_eq!(s.world.block(high), open_top);
    // held for its time: open, it digs as the shut door (bugs/2026-11-30_20-26-26)
    l.send(ToServer::Dig(Some(Shape::one(high))));
    s.tick();
    let t = edit::dig_time(&s.world, &Shape::one(high));
    assert_eq!(t, BLOCKS.get(door).unwrap().hardness);
    wait(&mut s, t * 1.05);
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(high), material: AIR, put: None });
    s.tick();
    assert_eq!((s.world.block(low), s.world.block(high)), (AIR, AIR));
    let dropped: Vec<(u16, u16)> = lying(&s).iter().flatten().map(|x| (x.item, x.n)).collect();
    assert_eq!(dropped, vec![(door, 1)], "one door drops");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // an open door where the player stands stays open
    let p = s.clients[0].phys.pos;
    let feet = s.world.block_at(p + engine::phys::up(&s.world, p) * 0.5);
    s.world.set_block(feet, open);
    l.send(ToServer::Use(feet));
    s.tick();
    assert_eq!(s.world.block(feet), open, "it would shut on the player");
}

/// The two-cell bed (the developer, 2026-11-28): the foot goes in the aimed cell, turned as the player looks, the head
/// one cell on; refused when the head's cell is taken; lain on from either half; digging either half drops one bed.
#[test]
fn a_bed_is_two_cells_placed_along_the_look_and_dug_as_one() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let bed = BLOCKS.id("bed");
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let foot = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    let at = |b: Block, d: glam::IVec3| Block { pos: b.pos + d, ..b };
    // room all round, two cells high, on stone
    for di in -1..=1 {
        for dj in -1..=1 {
            for dl in 0..3 {
                s.world.set_block(at(foot, glam::IVec3::new(di, dj, dl)), AIR);
            }
            s.world.set_block(at(foot, glam::IVec3::new(di, dj, -1)), BLOCKS.id("stone"));
        }
    }
    l.send(ToServer::Chat("/give bed 2".into()));
    s.tick();
    let put = engine::edit::facing(&s.world, foot, bed, s.clients[0].phys.fwd, None);
    let (head, hid) = engine::edit::other_half(&s.world, foot, put).expect("a head half");
    assert_ne!(put, bed, "a two-cell bed's foot, not the old one-cell bed");
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(foot), material: bed, put: None });
    s.tick();
    assert_eq!((s.world.block(foot), s.world.block(head)), (put, hid), "foot and head");
    assert_eq!(items::count(&s.clients[0].slots, bed), 1, "one bed taken");
    // lain on from its foot: on the head half, and Home
    l.send(ToServer::Use(foot));
    s.tick();
    let seat = s.clients[0].seat.expect("lying").0;
    assert_eq!(s.world.block_at(seat), head);
    assert_eq!(s.clients[0].marks.home, Some(foot));
    l.send(ToServer::Steps { first: 1, inputs: vec![Input { jump: true, t: s.world.time + phys::DT, ..Default::default() }] });
    s.tick();
    s.tick();
    // dug by its head: both go, one bed drops
    l.send(ToServer::Dig(Some(Shape::one(head))));
    s.tick();
    let need = edit::dig_time(&s.world, &Shape::one(head));
    wait(&mut s, need * 1.05);
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(head), material: AIR, put: None });
    s.tick();
    assert_eq!((s.world.block(foot), s.world.block(head)), (AIR, AIR));
    let dropped: Vec<(u16, u16)> = lying(&s).iter().flatten().map(|x| (x.item, x.n)).collect();
    assert_eq!(dropped, vec![(bed, 1)], "one bed drops");
    // refused where the head's cell is taken
    s.world.set_block(head, BLOCKS.id("stone"));
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(foot), material: bed, put: None });
    s.tick();
    assert_eq!(s.world.block(foot), AIR, "no room for its head");
}

/// [draft] offshore pump: the pump places its base in the aimed cell turned the way the player looks and its intake one cell on (over the
/// water), one pump taken; refused when the intake's cell is taken; digging the intake takes both and drops one pump.
#[test]
fn an_offshore_pump_is_two_cells_and_refused_without_room_for_its_intake() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let pump = BLOCKS.id("pump");
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    empty_hands(&mut s, 0);
    let base = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    let at = |b: Block, d: glam::IVec3| Block { pos: b.pos + d, ..b };
    for di in -1..=1 {
        for dj in -1..=1 {
            for dl in 0..3 {
                s.world.set_block(at(base, glam::IVec3::new(di, dj, dl)), AIR);
            }
            s.world.set_block(at(base, glam::IVec3::new(di, dj, -1)), BLOCKS.id("stone"));
        }
    }
    l.send(ToServer::Chat("/give pump 2".into()));
    s.tick();
    let put = engine::edit::facing(&s.world, base, pump, s.clients[0].phys.fwd, None);
    let (intake, hid) = engine::edit::other_half(&s.world, base, put).expect("an intake");
    // (the client's turned pump is taken as it drew it, every turn)
    for d in BLOCKS.placeable().filter(|d| d.faces == Some(pump)) {
        assert!(engine::edit::turns_into(pump, d.id), "{}", d.name);
    }
    // refused where the intake's cell is taken
    s.world.set_block(intake, BLOCKS.id("stone"));
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(base), material: pump, put: Some(put) });
    s.tick();
    assert_eq!(s.world.block(base), AIR, "no room for its intake");
    s.world.set_block(intake, AIR);
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(base), material: pump, put: Some(put) });
    s.tick();
    assert_eq!((s.world.block(base), s.world.block(intake)), (put, hid), "base and intake");
    assert_eq!(items::count(&s.clients[0].slots, pump), 1, "one pump taken");
    // dug by its intake: both go, one pump drops
    l.send(ToServer::Dig(Some(Shape::one(intake))));
    s.tick();
    let need = edit::dig_time(&s.world, &Shape::one(intake));
    wait(&mut s, need * 1.05);
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(intake), material: AIR, put: None });
    s.tick();
    assert_eq!((s.world.block(base), s.world.block(intake)), (AIR, AIR));
    let dropped: Vec<(u16, u16)> = lying(&s).iter().flatten().map(|x| (x.item, x.n)).collect();
    assert_eq!(dropped, vec![(pump, 1)], "one pump drops");
}

/// A chair is sat on (ADR 0216, bug 2026-11-25_20-00-56): the place button on one within reach
/// puts the feet on its seat and tells the client; walking moves it nowhere; the jump stands it up where it stood.
#[test]
fn a_chair_is_sat_on_and_the_jump_stands_up() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let chair = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    s.world.set_block(chair, BLOCKS.id("chair"));
    // (a step first: it steps by `Steps` from here)
    let t0 = s.world.time;
    let inp = |k: u32, jump: bool| Input { mv: [1.0, 0.0], jump, fwd: [1.0, 0.0, 0.0], t: t0 + k as f64 * phys::DT, ..Default::default() };
    l.send(ToServer::Steps { first: 1, inputs: vec![inp(1, false)] });
    s.tick();
    let stood = s.clients[0].phys.pos;
    drain(l);
    l.send(ToServer::Use(chair));
    s.tick();
    let seat = phys::seat_at(&s.world, chair);
    assert!(s.clients[0].phys.pos.distance(seat) < 1e-9, "on the seat");
    assert!(drain(l).contains(&ToClient::Seat(Some((seat.to_array(), stood.to_array())))), "told it sits");
    l.send(ToServer::Steps { first: 2, inputs: (2..40).map(|k| inp(k, false)).collect() });
    for _ in 0..16 {
        s.tick();
    }
    assert_eq!(s.clients[0].acked, 39);
    assert!(s.clients[0].phys.pos.distance(seat) < 1e-9, "walking moves it nowhere");
    l.send(ToServer::Steps { first: 40, inputs: vec![inp(40, true)] });
    s.tick();
    s.tick();
    assert!(s.clients[0].phys.pos.distance(stood) < 1e-9, "stood up where it stood");
    assert!(drain(l).contains(&ToClient::Seat(None)));
}

/// Seated (review): a second sit keeps where it stood; the seat goes, and the player is saved standing, when the chair
/// is dug, moved, or it dies; Seat is told before the step's You; a stand point walled up stands it on the chair.
#[test]
fn a_seat_keeps_its_stand_point_and_ends_when_it_must() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode survival".into()));
    s.tick();
    let chair = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    // (room over the chair to stand on it: the land may rise there)
    for (di, dj, dl) in (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (1..=3).map(move |l| (i, j, l)))) {
        s.world.set_block(Block { pos: chair.pos + glam::IVec3::new(di, dj, dl), ..chair }, AIR);
    }
    s.world.set_block(chair, BLOCKS.id("chair"));
    let t0 = s.world.time;
    let inp = |k: u32, jump: bool| Input { fwd: [1.0, 0.0, 0.0], jump, t: t0 + k as f64 * phys::DT, ..Default::default() };
    let mut k = 1;
    let mut step = |s: &mut Server, jump: bool| {
        l.send(ToServer::Steps { first: k, inputs: vec![inp(k, jump)] });
        k += 1;
        s.tick();
    };
    step(&mut s, false);
    let stood = s.clients[0].phys.pos;
    l.send(ToServer::Use(chair));
    s.tick();
    l.send(ToServer::Use(chair));
    s.tick();
    assert_eq!(s.clients[0].seat.map(|x| x.1), Some(stood), "a second sit keeps where it stood");
    // saved seated: saved where it stood, not in the chair
    assert_eq!(saved(&s.clients[0]).pos, stood.to_array());
    // the jump: Seat(None) is told before the You that stands it
    drain(l);
    step(&mut s, true);
    let got = drain(l);
    let (seat_at, you_at) = (got.iter().position(|m| *m == ToClient::Seat(None)), got.iter().position(|m| matches!(m, ToClient::You { .. })));
    assert!(seat_at.is_some() && seat_at < you_at, "Seat before You: {seat_at:?} {you_at:?}");
    // the stand point walled up since: it stands on the chair
    l.send(ToServer::Use(chair));
    s.tick();
    let wall = s.world.block_at(stood + phys::up(&s.world, stood) * 0.5);
    s.world.set_block(wall, BLOCKS.id("stone"));
    step(&mut s, true);
    assert_eq!(s.clients[0].seat, None);
    let (_, _, g) = s.world.grid_at(s.clients[0].phys.pos);
    assert!(!phys::blocked(&s.world, s.clients[0].phys.pos) && (g.z - (chair.pos.z as f64 + 1.0)).abs() < 0.01, "on the chair, not in the stone: {g:?}");
    s.world.set_block(wall, AIR);
    // the chair dug while seated: it stands and falls as ever
    l.send(ToServer::Move { pos: stood.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Use(chair));
    s.tick();
    assert!(s.clients[0].seat.is_some());
    s.world.set_block(chair, AIR);
    step(&mut s, false);
    assert_eq!(s.clients[0].seat, None, "no chair, no seat");
    // put elsewhere (a teleport) while seated
    s.world.set_block(chair, BLOCKS.id("chair"));
    l.send(ToServer::Use(chair));
    s.tick();
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    assert_eq!(s.clients[0].seat, None, "put elsewhere, no seat");
    // dead while seated
    l.send(ToServer::Move { pos: stood.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Use(chair));
    s.tick();
    assert!(s.clients[0].seat.is_some());
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    step(&mut s, false);
    assert_eq!(s.clients[0].seat, None, "dead, no seat");
}

/// An open wooden door is knocked off by a falling block as one door, its other half with it (the review of
/// one-wooden-door: the top was knocked off, then the sand fell on into the lower half for a second door).
#[test]
fn an_open_door_knocked_off_by_sand_drops_one_door() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let (open, open_top, sand) = (BLOCKS.id("open wooden door"), BLOCKS.id("open wooden door top"), BLOCKS.id("sand"));
    let at = |dl: i32| Block { pos: dirt.pos + glam::IVec3::new(2, 0, dl), ..dirt };
    for dl in 1..=6 {
        s.world.set_block(at(dl), AIR);
    }
    s.world.set_block(at(0), BLOCKS.id("stone"));
    s.world.set_block(at(1), open);
    s.world.set_block(at(2), open_top);
    s.world.set_block(at(5), sand);
    s.falls.wake(&s.world, at(5));
    for _ in 0..60 {
        s.tick();
    }
    assert_eq!((s.world.block(at(1)), s.world.block(at(2))), (sand, AIR));
    let door = BLOCKS.id("wooden door");
    let lying: u32 = lying(&s).iter().flatten().filter(|st| st.item == door).map(|st| st.n as u32).sum();
    assert_eq!(lying, 1, "one door knocked off");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

#[test]
fn place_puts_a_block_under_the_player_or_where_it_is_told() {
    // bugs/2026-11-11_13-03-12
    let (mut s, links) = server_with(2);
    s.tick();
    drain(&links[0]);
    drain(&links[1]);
    let feet = s.clients[0].phys.pos;
    let under = s.world.block_at(feet - phys::up(&s.world, feet) * 0.5);
    let there = Block { pos: under.pos + glam::IVec3::new(3, 0, 4), ..under };
    let (p, q) = (under.pos, there.pos);
    links[0].send(ToServer::Chat("/place blue lamp".into()));
    links[0].send(ToServer::Chat(format!("/place copper {} {} {} {}", there.face, q.x, q.y, q.z)));
    links[0].send(ToServer::Chat("/place nothing".into()));
    links[0].send(ToServer::Chat(format!("/place stone {} {} {} {}", under.face, p.x, p.y, p.z + 1)));
    // (the review) a face that is none, a negative one too, and a place off the grid are refused
    for bad in ["-1 5 5 0", "6 5 5 0", "0 5 5 2000000000", "0 -5 5 0"] {
        links[0].send(ToServer::Chat(format!("/place stone {bad}")));
    }
    s.tick();
    assert_eq!((s.world.block(under), s.world.block(there)), (BLOCKS.id("blue lamp"), BLOCKS.id("copper")));
    let a: Vec<String> = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
    assert_eq!(a.len(), 8, "{a:?}");
    assert!(a[4..].iter().all(|t| t.starts_with("no such block on")), "{a:?}");
    assert!(a[0].starts_with("placed blue lamp at face") && a[1].starts_with("placed copper"), "{a:?}");
    assert!(a[2].starts_with("no block 'nothing'"), "{a:?}");
    assert!(a[3].starts_with("a player stands there"), "a solid block never traps a player: {a:?}");
    let edits: usize = drain(&links[1]).into_iter().map(|m| if let ToClient::Edits(e) = m { e.len() } else { 0 }).sum();
    assert_eq!(edits, 2, "everyone sees the blocks");
}

#[test]
fn structure_stands_a_structure_file_near_the_player_and_refuses_what_is_no_name() {
    let (mut s, links) = server_with(1);
    s.data = "../../data".into();
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    s.tick();
    drain(l);
    let log = BLOCKS.placeable().find(|d| d.name == "log").unwrap().id;
    let here = s.world.block_at(s.clients[0].phys.pos);
    let logs = |s: &Server| (-12..=12).flat_map(|i| (-12..=12).flat_map(move |j| (-4..=14).map(move |k| glam::IVec3::new(i, j, k)))).filter(|d| s.world.block(Block { pos: here.pos + *d, ..here }) == log).count();
    let before = logs(&s);
    for line in ["/structure oak 3", "/structure", "/structure ../Cargo", "/structure no_such", "/structure oak x", "/structure CON"] {
        l.send(ToServer::Chat(line.into()));
    }
    s.tick();
    let got = drain(l);
    let a = chats(&got);
    assert!(a[0].starts_with("placed oak: "), "{a:?}");
    assert!(logs(&s) >= before + 3, "an oak's trunk stands near: {} logs, {before} before", logs(&s));
    // the players are told of every block, as of any edit
    assert!(got.iter().any(|m| matches!(m, ToClient::Edits { .. })), "no edits were sent");
    assert!([1, 2, 4, 5].iter().all(|i| a[*i].starts_with("usage: /structure")), "{a:?}");
    assert!(a[3].starts_with("no structure 'no_such'"), "{a:?}");
}

/// A player sent to the spawn (a new one, a respawn with no home, a body let go) stands on what is there now:
/// the soak of 2026-11-25 put a bot that died back at the spawn inside a leaf block another bot had placed there.
#[test]
fn the_spawn_is_never_inside_what_was_built_on_it() {
    let (mut s, _links) = server_with(1);
    let at = s.spawn();
    assert!(!phys::blocked(&s.world, at), "the spawn as made is free");
    let up = phys::up(&s.world, at);
    for k in 0..2 {
        let b = s.world.block_at(at + up * (0.5 + k as f64));
        s.world.set_block(b, 3);
    }
    assert!(phys::blocked(&s.world, at), "built on");
    let now = s.spawn();
    assert!(!phys::blocked(&s.world, now), "standing in what was built on the spawn");
    // /goto terra goes there too
    assert_eq!(s.goto("terra").map(|g| g.0), Some(now));
    assert!((now - at).dot(up) > 1.9 && (now - at).reject_from(up).length() < 0.5, "on top of it: {:?} from {:?}", now, at);
}

/// A player the save remembers comes back where it left, or where someone built since, on that column's open ground
/// (`the_spawn_is_never_inside_what_was_built_on_it`); a free place is the same point to the bit.
#[test]
fn a_player_coming_back_where_someone_built_since_stands_free() {
    let (mut s, links) = server_with(2);
    let left = s.spawn();
    let up = phys::up(&s.world, left);
    s.absent.insert("free".into(), saved(&s.clients[0]));
    links[0].send(ToServer::hello("free".into()));
    s.tick();
    assert_eq!(s.clients[0].phys.pos, left, "nothing built: the same point");
    s.absent.insert("bob".into(), saved(&s.clients[0]));
    for k in 0..2 {
        let b = s.world.block_at(left + up * (0.5 + k as f64));
        s.world.set_block(b, 3);
    }
    assert!(phys::blocked(&s.world, left), "built on");
    links[1].send(ToServer::hello("bob".into()));
    s.tick();
    let now = s.clients[1].phys.pos;
    assert!(!phys::blocked(&s.world, now), "back inside what was built there");
    assert!((now - left).dot(up) > 1.9 && (now - left).reject_from(up).length() < 0.5, "on top of it: {now:?} from {left:?}");
    assert_eq!(DVec3::from_array(s.clients[1].player.pos), now, "the others are told the same place");
}

/// Mirror building: what a survival player places goes down on the other side too, turned as a mirror shows it and paid for; with nothing left for
/// the other side the first stands alone and the player is told; on the plane and with the mirror off there is one.
#[test]
fn a_mirror_places_the_other_side_too() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (_, air) = on_land(&s);
    let at = |x: i32, y: i32| Block { pos: air.pos + glam::IVec3::new(x, y, 4), ..air };
    let slope = |k: u8| if k == 0 { BLOCKS.id("ship hull slope") } else { BLOCKS.id(&format!("ship hull slope {k}")) };
    let stand = s.world.block_centre(at(-3, 0));
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (stand, stand.to_array());
    l.send(ToServer::Chat("/give ship_hull_slope 6".into()));
    s.tick();
    drain(l);
    let left = |s: &Server| items::count(&s.clients[0].slots, slope(0));
    assert_eq!(left(&s), 6);
    let place = |s: &mut Server, seq: u32, b: Block, k: u8| {
        l.send(ToServer::Edit { seq, shape: Shape::one(b), material: slope(0), put: Some(slope(k)) });
        s.tick();
        assert!(drain(l).contains(&ToClient::Done { seq, ok: true }), "{seq}");
    };
    l.send(ToServer::Mirror(Some(engine::mirror::Mirror::along(at(0, 0), 0))));
    place(&mut s, 1, at(1, 2), 1);
    assert_eq!((s.world.block(at(1, 2)), s.world.block(at(1, -2)), left(&s)), (slope(1), slope(3), 4));
    place(&mut s, 2, at(1, 0), 0);
    assert_eq!(left(&s), 3, "one on the plane");
    // (where something stands nothing goes down, on neither side)
    s.world.set_block(at(5, 2), BLOCKS.id("stone"));
    l.send(ToServer::Edit { seq: 9, shape: Shape::one(at(5, 2)), material: slope(0), put: None });
    s.tick();
    drain(l);
    assert_eq!((s.world.block(at(5, -2)), left(&s)), (AIR, 3));
    place(&mut s, 3, at(2, 1), 0);
    assert_eq!((s.world.block(at(2, -1)), left(&s)), (slope(0), 1));
    // (a second's wait between two words of the server)
    for _ in 0..60 {
        s.tick();
    }
    l.send(ToServer::Edit { seq: 4, shape: Shape::one(at(3, 1)), material: slope(0), put: None });
    s.tick();
    let got = drain(l);
    assert!(chats(&got).iter().any(|t| t.starts_with("Mirror: no more")), "{got:?}");
    assert_eq!((s.world.block(at(3, -1)), left(&s)), (AIR, 0));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    l.send(ToServer::Mirror(None));
    l.send(ToServer::Creative(true));
    place(&mut s, 5, at(4, 1), 0);
    assert_eq!(s.world.block(at(4, -1)), AIR);
}
