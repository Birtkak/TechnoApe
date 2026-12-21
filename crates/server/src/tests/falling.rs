use super::*;

/// The review of the event list: a falling stack of three (the lowest moves first, each above it into the
/// cell the one under it left, `Falls::step`), through the protocol: every move is a `Fall` sent before its
/// edits, and the edit that brings its block to its cell comes after the edit that emptied the cell.
#[test]
fn a_falling_stack_is_a_fall_for_each_move_before_its_edits() {
    let (mut s, links) = server_with(2);
    let (pole, under) = on_land(&s);
    let shelf = Block { pos: under.pos + glam::IVec3::new(3, 0, 5), ..under };
    let at = |k: i32| Block { pos: shelf.pos + glam::IVec3::Z * k, ..shelf };
    let (stone, sand, gravel) = (BLOCKS.id("stone"), BLOCKS.id("sand"), BLOCKS.id("gravel"));
    s.world.set_block(shelf, stone);
    for (k, m) in [(1, sand), (2, sand), (3, gravel)] {
        s.world.set_block(at(k), m);
    }
    links[0].send(ToServer::Creative(true));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(&links[1]);
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(shelf), material: AIR, put: None });
    let mut got = Vec::new();
    for _ in 0..80 {
        s.tick();
        got.extend(drain(&links[1]));
    }
    let falls: Vec<(usize, Block, Block, u16)> = got.iter().enumerate().filter_map(|(i, m)| if let ToClient::Events(v) = m { Some((i, v.clone())) } else { None }).flat_map(|(i, v)| v.into_iter().filter_map(move |e| if let Event::Fall { from, to, block } = e { Some((i, from, to, block)) } else { None })).collect();
    assert!(falls.iter().any(|f| f.3 == gravel) && falls.iter().filter(|f| f.3 == sand).count() >= 2, "every block of the stack fell: {falls:?}");
    // in the first tick of the fall, the three move together: the stack's cells each emptied and filled
    let first: Vec<_> = falls.iter().filter(|f| f.0 == falls[0].0).collect();
    assert_eq!(first.iter().map(|f| (f.1, f.2, f.3)).collect::<Vec<_>>(), vec![(at(1), shelf, sand), (at(2), at(1), sand), (at(3), at(2), gravel)], "lowest first");
    for &(i, from, to, block) in &falls {
        // the edits after the event's message, up to the next events
        let edits: Vec<(Block, u16)> = got[i + 1..].iter().take_while(|m| !matches!(m, ToClient::Events(_))).filter_map(|m| if let ToClient::Edits(v) = m { Some(v.clone()) } else { None }).flatten().collect();
        let left = edits.iter().position(|e| *e == (from, AIR)).unwrap_or_else(|| panic!("{from:?} left: {edits:?}"));
        let came = edits.iter().position(|e| *e == (to, block)).unwrap_or_else(|| panic!("{to:?} came: {edits:?}"));
        assert_eq!(came, left + 1, "a move's two edits side by side: {from:?} -> {to:?}");
    }
}

/// Sand on a shelf in the air, the shelf dug out from under it: it falls to the ground, and the other
/// player is told each move as two edits (ADR 0079).
#[test]
fn sand_dug_from_under_falls_and_every_player_sees_it() {
    let (mut s, links) = server_with(2);
    let (pole, under) = on_land(&s);
    let shelf = Block { pos: under.pos + glam::IVec3::new(3, 0, 5), ..under };
    let over = Block { pos: shelf.pos + glam::IVec3::Z, ..shelf };
    let (stone, sand) = (BLOCKS.id("stone"), BLOCKS.id("sand"));
    s.world.set_block(shelf, stone);
    s.world.set_block(over, sand);
    links[0].send(ToServer::Creative(true));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(&links[1]);
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(shelf), material: AIR, put: None });
    let mut got = Vec::new();
    for _ in 0..80 {
        s.tick();
        got.extend(drain(&links[1]));
    }
    assert_eq!(s.world.block(over), AIR, "it fell");
    // where it lies: the one edit that made sand (it may have slid down the slope it landed on)
    let lands: Vec<Block> = s.world.edits.iter().flat_map(|(k, c)| c.iter().map(move |(p, m)| (Block { body: k.body, face: k.face, pos: *p }, *m))).filter(|(b, m)| *m == sand && s.world.generated_block(*b) != sand).map(|(b, _)| b).collect();
    assert_eq!(lands.len(), 1, "one sand: {lands:?}");
    let rest = lands[0];
    assert!(rest.pos.z < shelf.pos.z && (rest.pos - shelf.pos).abs().max_element() < 8, "under the shelf: {rest:?}");
    assert!(BLOCKS.solid(s.world.block(Block { pos: rest.pos - glam::IVec3::Z, ..rest })), "on the ground");
    assert_eq!(s.falls.awake(), 0, "and asleep");
    let edits: Vec<(Block, u16)> = got.iter().filter_map(|m| if let ToClient::Edits(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    assert!(edits.contains(&(over, AIR)) && edits.contains(&(rest, sand)), "{edits:?}");
    // the events (ADR 0149): the shelf's dig, then every move a fall, from the sand's cell to where it lies
    let ev = events(&got);
    assert_eq!(ev.first(), Some(&Event::Edit { at: shelf, was: stone, now: AIR, by: Some(s.clients[0].player.id) }), "{ev:?}");
    let falls: Vec<(Block, Block, u16)> = ev.iter().filter_map(|e| if let Event::Fall { from, to, block } = *e { Some((from, to, block)) } else { None }).collect();
    assert!(falls.first().is_some_and(|f| f.0 == over) && falls.last().is_some_and(|f| f.1 == rest) && falls.iter().all(|f| f.2 == sand), "{falls:?}");
    assert!(falls.windows(2).all(|w| w[0].1 == w[1].0), "one cell to the next: {falls:?}");
    assert_eq!(ev.len(), falls.len() + 1, "nothing else: {ev:?}");
}

#[test]
fn sand_over_the_head_takes_breath_then_health() {
    let sand = BLOCKS.id("sand");
    let (health, _, cells) = bury(2, 25.0);
    assert_eq!(cells, [sand, sand, AIR], "the sand settles in the player's cells, feet and head");
    assert!(health < vitals::MAX, "buried to the eyes for 25 s hurts: health {health}");
    let (early, _, _) = bury(2, 5.0);
    assert_eq!(early, vitals::MAX, "a breath held: the first seconds cost nothing");
    let (_, dead, _) = bury(2, 60.0);
    assert!(dead.is_some_and(|d| d.contains("buried")), "staying under kills, by burial");
}

/// ADR 0094 (mining.md 2: a drop hurts who is under it): rock falling through a player's head hits it once, by
/// `ROCK_HIT`; one layer then lies at the feet, which costs no breath. Sand hits nothing (it only buries).
#[test]
fn falling_rock_hits_the_head_it_falls_through() {
    let rubble = BLOCKS.id("granite rubble");
    let (health, _, cells) = bury_in(rubble, 1, 5.0);
    assert_eq!(cells[..2], [rubble, AIR], "it fell through the head to the feet");
    assert_eq!(health, vitals::MAX - ROCK_HIT);
}

/// ADR 0094: a survival dig of granite on a joint loosens 2 to 5 more of it along the joint into rubble; a dig off
/// every crack takes the one block.
#[test]
fn a_dig_on_a_crack_drops_rubble_along_it() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    let granite = BLOCKS.id("granite");
    let rubble = BLOCKS.get(granite).unwrap().rubble.unwrap();
    // the ground under the player (whose feet are in `under`) made a granite floor three deep
    let cell = |di: i32, dj: i32, dl: i32| Block { pos: under.pos + glam::IVec3::new(di, dj, -dl), ..under };
    let near: Vec<Block> = (-6..=6).flat_map(|di| (-6..=6).flat_map(move |dj| (1..=3).map(move |dl| cell(di, dj, dl)))).collect();
    for &b in &near {
        s.world.set_block(b, granite);
    }
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let mut seq = 0;
    let mut dig = |s: &mut Server, b: Block| {
        seq += 1;
        let one = Shape::one(b);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, edit::dig_time(&s.world, &one) * 1.05);
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        assert!(drain(l).contains(&ToClient::Done { seq, ok: true }), "dug {b:?}");
    };
    let reach = |b: &&Block| s.world.block_centre(**b).distance(pole) < 6.0 && b.pos.z == under.pos.z - 1;
    let on = *near.iter().filter(reach).find(|b| engine::crack::of(&s.world, **b) & engine::crack::HIT != 0).expect("a joint near");
    let off = *near.iter().filter(reach).find(|b| engine::crack::of(&s.world, **b) & engine::crack::HIT == 0).expect("solid rock near");
    let loose = engine::crack::drop(&s.world, on, granite);
    assert!((2..=5).contains(&loose.len()));
    dig(&mut s, on);
    let count = |s: &Server| near.iter().filter(|b| s.world.block(**b) == rubble).count();
    assert_eq!(count(&s), 1 + loose.len(), "the dug block and its neighbours along the joint");
    assert!(loose.iter().all(|b| s.world.block(*b) == rubble));
    if !loose.contains(&off) {
        dig(&mut s, off);
        assert_eq!(count(&s), 2 + loose.len(), "off the cracks: the one block");
    }
    assert!(s.item_ledger().is_empty());
}

/// ADR 0112 (mining.md 2, undercut and drop): a survival player who digs the last cell of a 3 x 3 room under shale
/// (span 1) brings the slab over its centre down as rubble; in creative the roof stays.
#[test]
fn digging_out_a_room_under_shale_drops_its_roof() {
    for creative in [false, true] {
        let (mut s, links) = server_with(1);
        let l = &links[0];
        let (pole, under) = on_land(&s);
        let shale = BLOCKS.id("shale");
        let rubble = BLOCKS.get(shale).unwrap().rubble.unwrap();
        // under the ground beside the player: shale 6 deep, a room at its 5th layer dug out but for one corner
        let cell = |di: i32, dj: i32, dl: i32| Block { pos: under.pos + glam::IVec3::new(di, dj, -dl), ..under };
        let near: Vec<Block> = (2..=8).flat_map(|di| (-3..=3).flat_map(move |dj| (1..=6).map(move |dl| cell(di, dj, dl)))).collect();
        for &b in &near {
            let room = b.pos.z == under.pos.z - 5 && (b.pos.x - under.pos.x - 5).abs() <= 1 && (b.pos.y - under.pos.y).abs() <= 1;
            s.world.set_block(b, if room { AIR } else { shale });
        }
        let last = cell(4, -1, 5);
        s.world.set_block(last, shale);
        if creative {
            l.send(ToServer::Chat("/playmode creative".into()));
        }
        l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        s.tick();
        let loose = engine::crack::drop(&s.world, last, shale);
        let slab = engine::crack::undercut(&s.world, &[last], &loose);
        assert!(!slab.is_empty() && slab.iter().all(|b| (b.pos.x, b.pos.y) == (cell(5, 0, 0).pos.x, cell(5, 0, 0).pos.y)), "{slab:?}");
        let one = Shape::one(last);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        let t = edit::dig_time(&s.world, &one) * 1.05;
        wait(&mut s, t);
        l.send(ToServer::Edit { seq: 1, shape: one, material: AIR, put: None });
        s.tick();
        assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }));
        let count = near.iter().filter(|b| s.world.block(**b) == rubble).count();
        if creative {
            assert_eq!(count, 0, "creative takes the one block");
            assert!(slab.iter().all(|b| s.world.block(*b) == shale), "and the roof stays");
        } else {
            assert_eq!(count, 1 + loose.len() + slab.len(), "the dug block, its crack's and the slab, as rubble");
            assert!(s.item_ledger().is_empty());
        }
    }
}

#[test]
fn sand_at_the_feet_only_does_not_hurt() {
    let (health, _, cells) = bury(1, 25.0);
    assert_eq!(cells[..2], [BLOCKS.id("sand"), AIR], "one block settles at the feet");
    assert_eq!(health, vitals::MAX);
}

/// ADR 0341 review: a loose stack over a body whose ground is not in yet (Mars before anyone goes) is held where it
/// is, not let fall through the missing ground; and a player walks through loose stacks.
#[test]
fn a_loose_stack_over_an_unloaded_body_waits_for_its_ground_and_never_bars_a_walk() {
    let (_tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    assert!(!s.world.loaded(2), "Mars is not in");
    let m = &s.world.bodies[2];
    let p = m.centre + DVec3::X * (m.radius + 2.0);
    let r0 = (p - m.centre).length();
    let id = s.let_go(p, DVec3::ZERO, vec![Stack::new(BLOCKS.id("dirt"), 3)], (0, 0), 0)[0];
    settle(&mut s, 3.0);
    let b = s.world.rigid.get(id).expect("still there");
    let r = (b.pos - s.world.bodies[2].centre).length();
    assert!((r - r0).abs() < 0.01, "held: {r} m from Mars's centre, was {r0}");
    assert!(!b.asleep, "held, not at rest: asleep it would hang there once the ground is in");
    assert!(!engine::phys::in_a_body(&s.world, b.pos - DVec3::X * 0.05), "walked through");
}

/// [draft] Meteorites fall by themselves from the seed and clock (`data/bodies.toml` `falls`), seen coming
/// `meteorites::COMING_S` out, never within `CLEAR_M` of a home or built block (such places pass to the slot's next);
/// the crater gets meteoric iron, nothing is said to everyone, and each player who saw it is told where it fell.
#[test]
fn a_fall_passed_over_is_not_told_to_its_asker_later() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/playmode creative".into()));
    // four meteors in the air: the slot's fall is passed over
    for _ in 0..4 {
        links[0].send(ToServer::Chat("/meteor ahead".into()));
    }
    links[0].send(ToServer::Chat("/fall".into()));
    for _ in 0..(2.0 * TICK_HZ) as usize {
        s.tick();
    }
    assert_eq!(s.meteors.len(), 4);
    assert_eq!(s.fall_asker, None, "the asker kept for a later fall");
}
