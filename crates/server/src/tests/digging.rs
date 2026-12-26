use super::*;

#[test]
fn bad_edits_are_dropped() {
    let (mut s, links) = server_with(1);
    drain(&links[0]);
    let (pole, under) = on_land(&s);
    let before = s.world.block(under);
    let one = Shape::one(under);
    links[0].send(ToServer::Edit { seq: 1, shape: one, material: 0, put: None }); // player still at the origin: out of reach
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Edit { seq: 2, shape: one, material: 200, put: None }); // unknown material
    links[0].send(ToServer::Edit { seq: 3, shape: Shape { body: 9, ..one }, material: 0, put: None }); // no such body
    let far = Shape { max: one.min + glam::IVec3::new(0, 0, 40), ..one };
    links[0].send(ToServer::Edit { seq: 4, shape: far, material: 0, put: None }); // too long, and reaching the sky
    let wide = Shape { min: one.min - glam::IVec3::new(31, 31, 0), ..one };
    links[0].send(ToServer::Edit { seq: 5, shape: wide, material: 0, put: None }); // in size, but 22 m away at one corner
    links[0].send(ToServer::Edit { seq: 6, shape: one, material: BLOCKS.id("stone"), put: None }); // survival, nothing held
    s.tick();
    assert_eq!(s.world.block(under), before);
    assert_eq!(s.world.edit_count, 0);
    let got = drain(&links[0]);
    assert!(!got.iter().any(|m| matches!(m, ToClient::Edits(_))));
    for seq in 1..=6 {
        assert!(got.contains(&ToClient::Done { seq, ok: false }), "edit {seq} refused: {:?}", got.iter().filter(|m| matches!(m, ToClient::Done { .. })).collect::<Vec<_>>());
    }
}

#[test]
fn survival_digs_into_the_inventory_and_pays_for_what_it_places() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let ground = s.world.bodies[0].centre + DVec3::Z * s.world.bodies[0].height(DVec3::Z);
    let pole = ground + DVec3::Z;
    let deep = s.world.block_at(ground - DVec3::Z * 6.0); // below the dirt: stone
    let stone = BLOCKS.id("stone");
    assert_eq!(s.world.block(deep), stone);
    let brush = Shape { max: deep.pos + 1, ..Shape::one(deep) };
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    // held for the stone's time: dug into rubble (ADR 0093), and the rubble dug: bare hands take it, never the
    // stone itself (ADR 0034); stone is given instead
    let rubble = BLOCKS.id("stone rubble");
    for (seq, left) in [(1, rubble), (4, AIR)] {
        l.send(ToServer::Dig(Some(brush)));
        s.tick();
        let t = edit::dig_time(&s.world, &brush);
        wait(&mut s, t);
        l.send(ToServer::Edit { seq, shape: brush, material: AIR, put: None });
        s.tick();
        assert!(brush.cells().all(|b| s.world.block(b) == left));
    }
    assert_eq!((items::count(&s.clients[0].slots, stone), items::count(&s.clients[0].slots, rubble)), (0, 8));
    assert!(s.item_ledger().is_empty() && lying(&s).is_empty(), "into the slots, not a pile");
    s.clients[0].slots = items::ape();
    s.item_made.clear();
    l.send(ToServer::Chat("/give stone 8".into()));
    s.tick();
    let got = drain(l);
    assert!(invs(&got).contains(&vec![]), "sent on join");
    assert!(invs(&got).contains(&vec![(stone, 8)]));
    // eight dirt are not held, so none of them goes in; the eight stone are
    l.send(ToServer::Edit { seq: 2, shape: brush, material: BLOCKS.id("dirt"), put: None });
    l.send(ToServer::Edit { seq: 3, shape: brush, material: stone, put: None });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 2, ok: false }) && got.contains(&ToClient::Done { seq: 3, ok: true }));
    assert!(invs(&got).contains(&vec![]));
    assert!(brush.cells().all(|b| s.world.block(b) == stone));
    assert_eq!(s.world.edit_count, 8, "the world is as generated again, but the cells stay recorded");
}

#[test]
fn a_survival_dig_takes_its_time_and_stone_by_hand_gives_nothing() {
    let (mut s, links) = server_with(2);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let one = Shape::one(dirt);
    let need = edit::dig_time(&s.world, &one);
    // at once: refused, as is a dig held for 40 % of its time
    l.send(ToServer::Edit { seq: 1, shape: one, material: AIR, put: None });
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    wait(&mut s, need * 0.4);
    l.send(ToServer::Edit { seq: 2, shape: one, material: AIR, put: None });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: false }) && got.contains(&ToClient::Done { seq: 2, ok: false }), "{got:?}");
    assert_eq!(s.world.block(dirt), BLOCKS.id("dirt"));
    // the other player sees the cracks: the shape, how far it was and how fast it goes
    let id = s.clients[0].player.id;
    assert!(drain(&links[1]).iter().any(|m| matches!(m, ToClient::Digging { id: i, at: Some((sh, done, rate)) } if *i == id && *sh == one && *done == 0.0 && (*rate - 1.0 / need).abs() < 1e-6)));
    // held on for its time: dug, and the dirt falls to the ground as a pile (ADR 0074)
    wait(&mut s, need * 0.6);
    l.send(ToServer::Edit { seq: 3, shape: one, material: AIR, put: None });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 3, ok: true }), "{got:?}");
    assert_eq!(loose_in(&got), vec![Stack::new(BLOCKS.id("dirt"), 1)], "{got:?}");
    assert!(drain(&links[1]).contains(&ToClient::Digging { id, at: None }), "the cracks end with the dig");
    // stone by hand: slow, and it leaves rubble, not a pile (ADR 0093)
    let stone = Block { pos: dirt.pos - glam::IVec3::Z, ..dirt };
    s.world.set_block(stone, BLOCKS.id("stone"));
    let one = Shape::one(stone);
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    let t = edit::dig_time(&s.world, &one);
    wait(&mut s, t);
    l.send(ToServer::Edit { seq: 4, shape: one, material: AIR, put: None });
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 4, ok: true }) && s.world.block(stone) == BLOCKS.id("stone rubble"), "{got:?}");
    assert_eq!(items::count(&s.clients[0].slots, BLOCKS.id("stone")), 0);
    assert!(loose_in(&got).is_empty());
    // creative does not wait
    l.send(ToServer::Creative(true));
    let below = Block { pos: stone.pos - glam::IVec3::Z, ..stone };
    l.send(ToServer::Edit { seq: 5, shape: Shape::one(below), material: AIR, put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 5, ok: true }));
}

/// bugs/2026-11-30_20-32-19: coal dug in survival gives coal lumps, the fuel, and leaves no rubble; the coal rubble
/// in worlds from before gives them too. The items' ledger stays even.
#[test]
fn coal_dug_gives_coal_lumps_not_rubble() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    s.world.set_block(dirt, AIR);
    let lump = ITEMS.named("coal lump").unwrap();
    let lumps = |s: &Server| lying(s).iter().flatten().filter(|x| x.item == lump).map(|x| x.n as u32).sum::<u32>() + items::count(&s.clients[0].slots, lump);
    let mut seq = 0;
    for (k, block) in ["coal", "coal rubble"].into_iter().enumerate() {
        let cell = Block { pos: dirt.pos - glam::IVec3::Z * (k as i32 + 1), ..dirt };
        s.world.set_block(cell, BLOCKS.id(block));
        let one = Shape::one(cell);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        let t = edit::dig_time(&s.world, &one);
        wait(&mut s, t * 1.05);
        seq += 1;
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        let got = drain(l);
        assert!(got.contains(&ToClient::Done { seq, ok: true }), "{block}: {got:?}");
        assert_eq!(s.world.block(cell), AIR, "{block} leaves no rubble");
        assert_eq!(lumps(&s), 2 * (k as u32 + 1), "{block} gives two lumps");
        assert_eq!(items::count(&s.clients[0].slots, BLOCKS.id("coal rubble")), 0);
    }
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Granite dug in survival (ADR 0093, mining.md 4) leaves rubble that falls into the open cell under it; digging the
/// rubble puts it in the slots. Flint in gravel (ADR 0097): about one gravel cell in four holds a flint, given by a
/// survival dig; gravel put back in its cell gives none.
#[test]
fn generated_gravel_holds_flint_and_gravel_put_back_none() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let (gravel, flint) = (BLOCKS.id("gravel"), ITEMS.named("flint").unwrap());
    // the generated gravel at the top of columns over the sea (alpine ground, river beds)
    let cells: Vec<Block> = {
        let b = &s.world.bodies[0];
        let sea = b.sea.unwrap();
        (0..6u8)
            .flat_map(|f| (40..b.n - 40).step_by(3).flat_map(move |i| (40..b.n - 40).step_by(3).map(move |j| (f, i, j))))
            .filter_map(|(f, i, j)| {
                let top = s.world.air_over_ground(0, b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5));
                let c = Block { pos: top.pos - glam::IVec3::Z, ..top };
                (c.face == f && c.pos.x == i && c.pos.y == j && c.pos.z as f64 > sea && s.world.block(c) == gravel).then_some(c)
            })
            .take(400)
            .collect()
    };
    let with: Vec<Block> = cells.iter().copied().filter(|&c| edit::held(&s.world, c, gravel) == Some(flint)).collect();
    assert!(cells.len() >= 100, "{} gravel cells", cells.len());
    let share = with.len() as f64 / cells.len() as f64;
    assert!((0.15..0.35).contains(&share), "{share} of gravel holds flint");
    let without = *cells.iter().find(|c| !with.contains(c)).unwrap();
    let flints = |s: &Server| lying(s).iter().flatten().filter(|x| x.item == flint).map(|x| x.n as u32).sum::<u32>() + items::count(&s.clients[0].slots, flint);
    let mut seq = 0;
    let mut dig = |s: &mut Server, cell: Block| {
        let b = &s.world.bodies[0];
        let up = b.dir(cell.face as usize, cell.pos.x as f64 + 0.5, cell.pos.y as f64 + 0.5);
        let pos = b.centre + up * (b.layer_r(cell.pos.z as f64) + 2.5) + up.any_orthonormal_vector() * 1.5;
        l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        s.tick();
        let one = Shape::one(cell);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, edit::dig_time(&s.world, &one) * 1.05);
        seq += 1;
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        let got = drain(&l);
        assert!(got.contains(&ToClient::Done { seq, ok: true }), "{got:?}");
    };
    dig(&mut s, with[0]);
    assert_eq!(flints(&s), 1, "the flint's cell gives one");
    dig(&mut s, without);
    assert_eq!(flints(&s), 1, "the other cell none");
    s.world.set_block(with[0], gravel);
    dig(&mut s, with[0]);
    assert_eq!(flints(&s), 1, "gravel put back holds none");
    let mut ledger = s.item_ledger();
    ledger.retain(|x| x.0 != gravel);
    assert!(ledger.is_empty(), "{ledger:?}");
}

#[test]
fn a_survival_dig_leaves_rock_as_rubble_and_digging_that_takes_it() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_dirt(&mut s, l);
    let (granite, rubble) = (BLOCKS.id("granite"), BLOCKS.id("granite rubble"));
    let below = Block { pos: cell.pos - glam::IVec3::Z, ..cell };
    s.world.set_block(cell, granite);
    s.world.set_block(below, AIR);
    let dig = |s: &mut Server, b: Block, seq: u32| {
        let one = Shape::one(b);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, edit::dig_time(&s.world, &one) * 1.05);
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        drain(l)
    };
    let got = dig(&mut s, cell, 1);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }), "{got:?}");
    assert!(got.iter().any(|m| matches!(m, ToClient::Edits(v) if v.contains(&(cell, rubble)))), "the digger is told the rubble");
    assert_eq!(items::count(&s.clients[0].slots, granite) + items::count(&s.clients[0].slots, rubble), 0);
    assert!(lying(&s).is_empty());
    wait(&mut s, 1.0);
    assert_eq!((s.world.block(cell), s.world.block(below)), (AIR, rubble), "it fell into the open cell");
    assert!(edit::dig_time(&s.world, &Shape::one(below)) < 1.0, "rubble goes fast by hand");
    let got = dig(&mut s, below, 2);
    assert!(got.contains(&ToClient::Done { seq: 2, ok: true }) && s.world.block(below) == AIR, "{got:?}");
    assert_eq!(items::count(&s.clients[0].slots, rubble), 1);
    assert!(lying(&s).is_empty() && s.item_ledger().is_empty());
    // a full pack: the rubble is not dug, it stays a block (nothing lost, no pile; the developer, via the lead)
    let snow = BLOCKS.id("snow");
    let full = s.clients[0].slots.clone();
    for k in 0..items::open(&full) {
        s.clients[0].slots[k] = Some(Stack::new(snow, 64));
    }
    *s.item_made.entry(snow).or_default() += 64 * items::open(&full) as i64;
    s.item_made.remove(&rubble);
    s.world.set_block(below, rubble);
    let got = dig(&mut s, below, 9);
    assert!(got.contains(&ToClient::Done { seq: 9, ok: false }) && s.world.block(below) == rubble, "{got:?}");
    assert!(lying(&s).is_empty() && s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    s.world.set_block(below, AIR);
    // creative is unchanged: a dig takes the cell away
    l.send(ToServer::Creative(true));
    let deeper = Block { pos: below.pos - glam::IVec3::Z, ..below };
    s.world.set_block(deeper, granite);
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(deeper), material: AIR, put: None });
    s.tick();
    assert_eq!(s.world.block(deeper), AIR);
}

/// Knapping is retired (the flint pick is a recipe): flint struck on hard rock stays flint, however often.
#[test]
fn flint_struck_on_rock_stays_flint() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_dirt(&mut s, l);
    let flint = ITEMS.named("flint").unwrap();
    l.send(ToServer::Chat("/give flint 2".into()));
    l.send(ToServer::Hand(0));
    s.tick();
    s.world.set_block(cell, BLOCKS.id("granite"));
    for _ in 0..6 {
        l.send(ToServer::Strike(cell));
        wait(&mut s, 0.5);
    }
    assert_eq!(held(&s.clients[0].slots), vec![(flint, 2)]);
}

/// The flint pick (ADR 0110) digs in `hardness / speed`, which bare hands cannot; it takes blocks hands only break
/// (dolomite: no rubble, a pile) but not one over its grade (copper). Each dig costs a use; the last leaves nothing,
/// ledger exact. Creative: an instant dig, no wear.
#[test]
fn the_flint_pick_digs_faster_takes_more_and_wears_out() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_dirt(&mut s, l);
    let axe = ITEMS.named("flint pick").unwrap();
    let t = ITEMS.get(axe).unwrap().tool.clone().unwrap();
    l.send(ToServer::Chat("/give flint_pick".into()));
    s.tick();
    let (mut seq, mut seen) = (0, Vec::new());
    let mut dig = |s: &mut Server, b: Block, secs: f32| {
        seq += 1;
        let one = Shape::one(b);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, secs);
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        l.send(ToServer::Dig(None));
        let got = drain(l);
        seen.extend(events(&got));
        got.contains(&ToClient::Done { seq, ok: true })
    };
    let granite = BLOCKS.id("granite");
    s.world.set_block(cell, granite);
    let one = Shape::one(cell);
    let (hand, with) = (edit::dig_time(&s.world, &one), edit::dig_time_with(&s.world, &one, Some(&t)));
    assert!((with - hand / t.speed).abs() < 1e-4 && with < hand, "{with} s against {hand} s");
    // in hand slot 1 (empty): bare hands, too soon
    l.send(ToServer::Hand(1));
    assert!(!dig(&mut s, cell, with * 1.1), "bare hands in the axe's time");
    // the half-dug cell's kept seconds run out first
    wait(&mut s, edit::DIG_KEEP_S + 1.0);
    l.send(ToServer::Hand(0));
    assert!(dig(&mut s, cell, with * 1.1) && s.world.block(cell) == BLOCKS.id("granite rubble"), "the axe in its time, and rock leaves its rubble");
    let used = |s: &Server| s.clients[0].slots[0].map(|x| x.payload);
    assert_eq!(used(&s), Some(1));
    // a block hands only break: the axe takes it whole
    let dolomite = BLOCKS.id("dolomite");
    s.world.set_block(cell, dolomite);
    let n = edit::dig_time_with(&s.world, &one, Some(&t)) * 1.1;
    assert!(dig(&mut s, cell, n));
    let piled = |s: &Server, m: u16| lying(s).iter().flatten().filter(|x| x.item == m).count();
    assert_eq!(piled(&s, dolomite), 1, "dolomite lies dug");
    // over its grade: broken, nothing
    let copper = BLOCKS.id("copper");
    s.world.set_block(cell, copper);
    let n = edit::dig_time_with(&s.world, &one, Some(&t)) * 1.1;
    assert!(dig(&mut s, cell, n) && s.world.block(cell) == AIR);
    assert_eq!(piled(&s, copper), 0, "copper wants grade 2");
    assert_eq!(used(&s), Some(3));
    // the last use: gone, leaving its twig, and the ledger knows
    s.clients[0].slots[0].as_mut().unwrap().payload = t.uses as u64 - 1;
    s.world.set_block(cell, BLOCKS.id("stone"));
    let n = edit::dig_time_with(&s.world, &one, Some(&t)) * 1.1;
    assert!(dig(&mut s, cell, n));
    assert_eq!(s.clients[0].slots[0], Some(Stack::new(ITEMS.named("twig").unwrap(), 1)), "worn away to its twig");
    assert!(s.item_ledger().iter().all(|x| x.0 != axe), "{:?}", s.item_ledger());
    // the wear is an event, once, at the last use (ADR 0149: the client's snap plays from it)
    let worn: Vec<&Event> = seen.iter().filter(|e| matches!(e, Event::Worn { .. })).collect();
    assert_eq!(worn, vec![&Event::Worn { item: axe, by: s.clients[0].player.id }]);
    // creative: instant, and its axe wears nothing
    l.send(ToServer::Chat("/give flint_pick".into()));
    l.send(ToServer::Creative(true));
    s.tick();
    s.world.set_block(cell, granite);
    seq += 1;
    l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
    s.tick();
    assert_eq!((s.world.block(cell), used(&s)), (AIR, Some(0)));
}

/// A shape dug at once (the build hammer's) wears the tool a use for every cell it fits (the review of ADR 0110).
#[test]
fn a_shape_dug_with_a_tool_costs_a_use_a_cell() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_dirt(&mut s, l);
    let next = Block { pos: cell.pos + glam::IVec3::X, ..cell };
    s.world.set_block(next, BLOCKS.id("dirt"));
    l.send(ToServer::Chat("/give flint_shovel".into()));
    s.tick();
    let shape = Shape { min: cell.pos, max: next.pos, ..Shape::one(cell) };
    let t = ITEMS.get(ITEMS.named("flint shovel").unwrap()).unwrap().tool.clone().unwrap();
    l.send(ToServer::Dig(Some(shape)));
    s.tick();
    let need = edit::dig_time_with(&s.world, &shape, Some(&t)) * 1.1;
    wait(&mut s, need);
    l.send(ToServer::Edit { seq: 1, shape, material: AIR, put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }));
    assert_eq!(s.clients[0].slots[0].map(|x| x.payload), Some(2), "two cells, two uses");
}

/// [draft] Battery tools on the server: the electric drill digs granite in its own time with a pack carried, its watts for that time out
/// of the pack; with the pack empty it is too slow in that time. The pack's charge goes with it moved to another slot, and a save keeps it.
#[test]
fn an_electric_drill_digs_on_its_pack_and_the_pack_keeps_its_charge() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    let cell = over_dirt(&mut s, l);
    l.send(ToServer::Chat("/give electric_drill".into()));
    l.send(ToServer::Chat("/give battery_pack".into()));
    s.tick();
    let pack = ITEMS.named("battery pack").unwrap();
    let at = |s: &Server| s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == pack)).unwrap();
    let k = at(&s);
    let t = ITEMS.get(ITEMS.named("electric drill").unwrap()).unwrap().tool.clone().unwrap();
    let granite = BLOCKS.id("granite");
    let one = Shape::one(cell);
    let mut seq = 0;
    let mut dig = |s: &mut Server, secs: f32| {
        seq += 1;
        s.world.set_block(cell, granite);
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, secs);
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        l.send(ToServer::Dig(None));
        s.tick();
        let ok = drain(l).contains(&ToClient::Done { seq, ok: true });
        wait(s, edit::DIG_KEEP_S + 1.0);
        ok
    };
    s.world.set_block(cell, granite);
    let with = edit::dig_time_with(&s.world, &one, Some(&t));
    assert!(with < 0.5 * edit::dig_time(&s.world, &one), "{with} s");
    assert!(dig(&mut s, with * 1.1 + edit::DIG_LAG_S), "the drill in its time");
    let left = items::charge_left(s.clients[0].slots[k].unwrap()).unwrap();
    let drawn = 300_000.0 - left;
    assert!((drawn - t.watts * with as f64).abs() < 1.0, "{drawn} J for {with} s at {} W", t.watts);
    // moved to another slot, it keeps its charge
    shift(&mut s, l, k, items::ROWS_AT + 5, 1);
    assert_eq!(s.clients[0].slots[items::ROWS_AT + 5].and_then(items::charge_left), Some(left), "moved");
    s.clients[0].slots[items::ROWS_AT + 5].as_mut().unwrap().payload = 300_000;
    assert!(!dig(&mut s, with * 1.1 + edit::DIG_LAG_S), "an empty pack: too slow in the drill's time");
    // a save keeps it
    s.clients[0].slots[items::ROWS_AT + 5].as_mut().unwrap().payload = 12_345;
    drop(links);
    s.tick();
    let path = std::env::temp_dir().join(format!("technoape-pack-{}.sav", std::process::id()));
    s.snapshot().write(&path).unwrap();
    let back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(back.absent["ape"].slots[items::ROWS_AT + 5].and_then(items::charge_left), Some(300_000.0 - 12_345.0), "saved");
}

/// Each copper tool (draft ADR recipe-list-and-copper-tools) digs its kind in `hardness / speed`, wears a use, and
/// takes copper (grade 2) whole; its last use leaves a stick in its slot, ledger exact.
#[test]
fn copper_tools_dig_their_kind_take_copper_and_leave_a_stick() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    let cell = over_dirt(&mut s, l);
    let one = Shape::one(cell);
    let mut seq = 0;
    let mut dig = |s: &mut Server, secs: f32| {
        seq += 1;
        l.send(ToServer::Dig(Some(one)));
        s.tick();
        wait(s, secs);
        l.send(ToServer::Edit { seq, shape: one, material: AIR, put: None });
        s.tick();
        l.send(ToServer::Dig(None));
        drain(l).contains(&ToClient::Done { seq, ok: true })
    };
    let kinds = [("copper pick", "granite"), ("copper axe", "log"), ("copper shovel", "dirt"), ("copper knife", "shrub")];
    for (tool, _) in kinds {
        l.send(ToServer::Chat(format!("/give {}", tool.replace(' ', "_"))));
    }
    s.tick();
    for (k, (tool, block)) in kinds.into_iter().enumerate() {
        let t = ITEMS.get(ITEMS.named(tool).unwrap()).unwrap().tool.clone().unwrap();
        l.send(ToServer::Hand(k as u8));
        s.world.set_block(cell, BLOCKS.id(block));
        let (hand, with) = (edit::dig_time(&s.world, &one), edit::dig_time_with(&s.world, &one, Some(&t)));
        assert!((with - hand / 4.0).abs() < 1e-4, "{tool} on {block}: {with} s against {hand} s");
        assert!(dig(&mut s, with * 1.1) && s.world.block(cell) != BLOCKS.id(block), "{tool} digs {block} in its time");
        assert_eq!(s.clients[0].slots[k].map(|x| (x.item, x.payload)), Some((ITEMS.named(tool).unwrap(), 1)), "{tool} wore a use");
        s.world.set_block(cell, AIR);
    }
    // the pick takes copper whole, and its last use leaves a stick
    let pick = ITEMS.get(ITEMS.named("copper pick").unwrap()).unwrap().tool.clone().unwrap();
    l.send(ToServer::Hand(0));
    let copper = BLOCKS.id("copper");
    s.world.set_block(cell, copper);
    let need = edit::dig_time_with(&s.world, &one, Some(&pick)) * 1.1;
    assert!(dig(&mut s, need));
    let piled = lying(&s).iter().flatten().filter(|x| x.item == copper).count();
    assert_eq!(piled, 1, "copper lies dug");
    s.clients[0].slots[0].as_mut().unwrap().payload = pick.uses as u64 - 1;
    s.world.set_block(cell, BLOCKS.id("granite"));
    let need = edit::dig_time_with(&s.world, &one, Some(&pick)) * 1.1;
    assert!(dig(&mut s, need));
    let stick = ITEMS.named("stick").unwrap();
    assert_eq!(s.clients[0].slots[0], Some(Stack::new(stick, 1)), "worn away, the stick left");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a save keeps the tools and their wear
    let kept: Vec<Slot> = s.clients[0].slots.clone();
    drop(links);
    s.tick();
    let path = std::env::temp_dir().join(format!("technoape-copper-{}.sav", std::process::id()));
    s.snapshot().write(&path).unwrap();
    let back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(back.absent["ape"].slots, kept);
}

#[test]
fn a_half_dug_block_waits_five_seconds_for_its_digger() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = over_dirt(&mut s, l);
    let one = Shape::one(dirt);
    let need = edit::dig_time(&s.world, &one);
    let other = Shape::one(Block { pos: dirt.pos + glam::IVec3::X, ..dirt });
    // half, a look elsewhere for 2 s, back for the other half: dug
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    wait(&mut s, need * 0.5);
    l.send(ToServer::Dig(Some(other)));
    s.tick();
    wait(&mut s, 2.0);
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    wait(&mut s, need * 0.5);
    l.send(ToServer::Edit { seq: 1, shape: one, material: AIR, put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 1, ok: true }));
    // half, let go for longer than DIG_KEEP_S: it starts over
    let below = Block { pos: dirt.pos - glam::IVec3::Z, ..dirt };
    s.world.set_block(below, BLOCKS.id("dirt"));
    let next = Shape::one(below);
    l.send(ToServer::Dig(Some(next)));
    s.tick();
    wait(&mut s, need * 0.6);
    l.send(ToServer::Dig(None));
    s.tick();
    wait(&mut s, edit::DIG_KEEP_S + 1.0);
    l.send(ToServer::Dig(Some(next)));
    s.tick();
    wait(&mut s, need * 0.4);
    l.send(ToServer::Edit { seq: 2, shape: next, material: AIR, put: None });
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 2, ok: false }));
}

#[test]
fn a_dig_held_on_nothing_gathers_no_time_and_a_leaver_s_cracks_end() {
    let (mut s, mut links) = server_with(2);
    let dirt = over_dirt(&mut s, &links[0]);
    let air = Block { pos: dirt.pos + glam::IVec3::Z, ..dirt };
    assert_eq!(s.world.block(air), AIR);
    // held on the air, then a block lands there: it takes its whole time from then
    links[0].send(ToServer::Dig(Some(Shape::one(air))));
    s.tick();
    wait(&mut s, 2.0);
    s.world.set_block(air, BLOCKS.id("dirt"));
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(air), material: AIR, put: None });
    s.tick();
    assert!(drain(&links[0]).contains(&ToClient::Done { seq: 1, ok: false }));
    // the other player sees a dig, and its end when the digger leaves
    links[0].send(ToServer::Dig(Some(Shape::one(dirt))));
    s.tick();
    let id = s.clients[0].player.id;
    assert!(drain(&links[1]).iter().any(|m| matches!(m, ToClient::Digging { id: d, at: Some(_) } if *d == id)));
    drop(links.remove(0));
    s.tick();
    assert!(drain(&links[0]).contains(&ToClient::Digging { id, at: None }));
}

/// A player digs an ore body out (ADR 0063, ore-budget.md "Checks"): its ledger goes from the count to zero,
/// and the recount from the edits (the soak's check) agrees.
#[test]
fn a_player_digs_an_ore_body_out_and_its_ledger_reaches_zero() {
    use engine::ore::{OreBody, MINERALS};
    let mut world = World::new(256, 32, 1);
    let b0 = &world.bodies[0];
    let top = world.air_over_ground(0, DVec3::Z);
    let ground = b0.centre + b0.dir(top.face as usize, top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5) * b0.col_height(top.face, top.pos.x, top.pos.y);
    let kind = MINERALS.kinds.iter().position(|k| k.name == "lead pocket").unwrap() as u16;
    let lump = OreBody { kind, face: top.face, at: DVec3::new(top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5, top.pos.z as f64 - 6.0), a: 2.5, b: 2.5, h: 2.0, angle: 0.0 };
    world.body_mut(0).set_ores(vec![lump]);
    let (tx, rx) = channel();
    let mut s = Server::with_world(world, 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let cells = engine::ore::cells(&s.world.bodies[0], 0);
    assert!(s.ore_open == vec![cells.len() as i64] && cells.len() > 20, "{:?} for {} cells", s.ore_open, cells.len());
    l.send(ToServer::hello("miner".into()));
    l.send(ToServer::Move { pos: (ground + (ground - s.world.bodies[0].centre).normalize()).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Creative(true));
    // from the top down, so every cell is reached through the hole over it
    let mut order = cells.clone();
    order.sort_by_key(|c| -c.z);
    for (k, c) in order.iter().enumerate() {
        l.send(ToServer::Edit { seq: k as u32 + 1, shape: Shape::one(Block { body: 0, face: top.face, pos: *c }), material: AIR, put: None });
    }
    s.tick();
    assert_eq!((s.world.ore_left.clone(), s.ore_ledger()), (Some(vec![0]), vec![]), "dug out");
}

/// The developer, 2026-12-26: a flint pick's strike finds copper gravel and bog iron alone, a hammer on the same rock the malachite and tin too.
#[test]
fn a_flint_pick_finds_copper_gravel_and_no_other_copper() {
    use engine::ore::{OreBody, MINERALS};
    let mut world = World::new(256, 32, 1);
    let b0 = &world.bodies[0];
    let top = world.air_over_ground(0, DVec3::Z);
    let ground = b0.centre + b0.dir(top.face as usize, top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5) * b0.col_height(top.face, top.pos.x, top.pos.y);
    let body = |name: &str, di: f64, z: f64| {
        let kind = MINERALS.kinds.iter().position(|k| k.name == name).unwrap() as u16;
        OreBody { kind, face: top.face, at: DVec3::new(top.pos.x as f64 + 0.5 + di, top.pos.y as f64 + 0.5, z), a: 4.0, b: 4.0, h: 1.5, angle: 0.0 }
    };
    let ores = vec![body("tin vein", 0.0, top.pos.z as f64 - 6.0), body("copper cap", 12.0, 1.5), body("copper gravel", 40.0, 1.5)];
    world.body_mut(0).set_ores(ores);
    let (tx, rx) = channel();
    let mut s = Server::with_world(world, 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::hello("prospector".into()));
    l.send(ToServer::Move { pos: (ground + (ground - s.world.bodies[0].centre).normalize()).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    let cell = Block { pos: top.pos - glam::IVec3::Z, ..top };
    s.world.set_block(cell, BLOCKS.id("granite"));
    let mut seek = |tool: &str, slot: u8, ore: &str| {
        l.send(ToServer::Chat(format!("/give {tool} 1")));
        l.send(ToServer::Hand(slot));
        wait(&mut s, 1.1);
        drain(&l);
        l.send(if ore.is_empty() { ToServer::Strike(cell) } else { ToServer::Seek(cell, ore.into()) });
        s.tick();
        let told = drain(&l).into_iter().find_map(|m| if let ToClient::Prospect { finds, .. } = m { Some(finds) } else { None });
        told.expect("an answer").iter().map(|f| (f.ore.clone(), f.way.map_or(0, |w| w.1) > 24)).collect::<Vec<_>>()
    };
    let far = vec![("copper".to_string(), true)];
    assert_eq!(seek("flint_pick", 0, ""), far, "the gravel, not the malachite nearer by, nor the tin underfoot");
    assert_eq!(seek("flint_pick", 0, "copper"), far);
    assert_eq!(seek("flint_pick", 0, "tin"), []);
    let all = seek("copper_hammer", 3, "");
    assert!(all.contains(&("tin".into(), false)) && all.contains(&("copper".into(), false)), "{all:?}");
}

/// Prospecting (ADR 0138): a copper hammer on rock over a lead lump 3.5 m down answers "lead: strong" and costs a use; a
/// strike within a second of the last is unanswered and free; soil and creative answer nothing.
#[test]
fn a_prospecting_strike_hears_the_ore_below_and_costs_a_use() {
    use engine::ore::{OreBody, MINERALS};
    let mut world = World::new(256, 32, 1);
    let b0 = &world.bodies[0];
    let top = world.air_over_ground(0, DVec3::Z);
    let ground = b0.centre + b0.dir(top.face as usize, top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5) * b0.col_height(top.face, top.pos.x, top.pos.y);
    let kind = MINERALS.kinds.iter().position(|k| k.name == "lead pocket").unwrap() as u16;
    let lump = OreBody { kind, face: top.face, at: DVec3::new(top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5, top.pos.z as f64 - 6.0), a: 2.5, b: 2.5, h: 2.0, angle: 0.0 };
    world.body_mut(0).set_ores(vec![lump]);
    let (tx, rx) = channel();
    let mut s = Server::with_world(world, 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::hello("prospector".into()));
    l.send(ToServer::Move { pos: (ground + (ground - s.world.bodies[0].centre).normalize()).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    let cell = Block { pos: top.pos - glam::IVec3::Z, ..top };
    s.world.set_block(cell, BLOCKS.id("granite"));
    l.send(ToServer::Chat("/give copper_hammer 1".into()));
    l.send(ToServer::Hand(0));
    s.tick();
    drain(&l);
    let hammer = ITEMS.named("copper hammer").unwrap();
    let uses = ITEMS.get(hammer).unwrap().tool.as_ref().unwrap().uses;
    let strike = |s: &mut Server| {
        l.send(ToServer::Strike(cell));
        s.tick();
        drain(&l).into_iter().filter_map(|m| if let ToClient::Prospect { finds, .. } = m { Some(finds.iter().map(|f| f.ore.clone()).collect::<Vec<_>>()) } else { None }).collect::<Vec<_>>()
    };
    let lead = vec!["lead".to_string()];
    assert_eq!(strike(&mut s), vec![lead.clone()]);
    wait(&mut s, 0.5);
    assert!(strike(&mut s).is_empty(), "a second strike within the second is not answered");
    wait(&mut s, 0.6);
    assert_eq!(strike(&mut s), vec![lead]);
    let left = |s: &Server| items::left(s.clients[0].slots.iter().flatten().copied().find(|x| x.item == hammer));
    assert_eq!(left(&s), Some(uses - 2), "a use a strike answered");
    s.world.set_block(cell, BLOCKS.id("dirt"));
    wait(&mut s, 1.1);
    assert!(strike(&mut s).is_empty(), "soil is not struck");
    s.world.set_block(cell, BLOCKS.id("granite"));
    s.world.ore_left = Some(vec![s.ore_open[0] / 2 - 1]);
    wait(&mut s, 1.1);
    assert_eq!(strike(&mut s), vec![vec!["lead".to_string()]], "half mined it is still found");
    // set to one ore: that alone, with the reach it was sought in; an unknown one is no strike
    let seek = |s: &mut Server, ore: &str| {
        wait(s, 1.1);
        l.send(ToServer::Seek(cell, ore.into()));
        s.tick();
        drain(&l).into_iter().filter_map(|m| if let ToClient::Prospect { ore, reach, finds } = m { Some((ore, reach, finds.iter().map(|f| f.text()).collect::<Vec<_>>())) } else { None }).collect::<Vec<_>>()
    };
    let found = seek(&mut s, "lead");
    assert!(found.len() == 1 && found[0].0 == "lead" && found[0].1 == 2880 && found[0].2.len() == 1 && found[0].2[0].ends_with("m DOWN"), "{found:?}");
    assert_eq!(seek(&mut s, "iron"), vec![("iron".to_string(), 2880, vec![])]);
    assert!(seek(&mut s, "cheese").is_empty());
    s.world.ore_left = Some(vec![0]);
    wait(&mut s, 1.1);
    assert_eq!(strike(&mut s), vec![Vec::<String>::new()], "dug out: the rock rings empty");
    l.send(ToServer::Creative(true));
    wait(&mut s, 1.1);
    // (bugs/2026-12-23_14-36-46)
    assert_eq!(strike(&mut s), vec![Vec::<String>::new()], "creative prospects too");
    assert_eq!(seek(&mut s, "lead"), vec![("lead".to_string(), 2880, vec![])], "for one ore as well");
    assert_eq!(left(&s), Some(uses - 6), "at no use of the hammer's");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Rubber (the developer, 2026-12-09): a knife struck on a standing rubber tree's log taps a latex into the pack and
/// wears a use; the tree stays; one tap every `items::TAP_WAIT_S`; another log, or another tool, gives nothing.
#[test]
fn a_knife_taps_latex_from_a_rubber_log() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::hello("tapper".into()));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    let log = Block { pos: under.pos + glam::IVec3::X, ..under };
    s.world.set_block(log, BLOCKS.id("rubber log"));
    l.send(ToServer::Chat("/give flint_knife 1".into()));
    l.send(ToServer::Hand(0));
    s.tick();
    let (knife, latex) = (ITEMS.named("flint knife").unwrap(), ITEMS.named("latex").unwrap());
    let uses = ITEMS.get(knife).unwrap().tool.as_ref().unwrap().uses;
    let tap = |s: &mut Server| {
        l.send(ToServer::Strike(log));
        s.tick();
        items::count(&s.clients[0].slots, latex)
    };
    assert_eq!(tap(&mut s), 1, "a latex");
    assert_eq!(s.world.block(log), BLOCKS.id("rubber log"), "the tree stays");
    assert_eq!(tap(&mut s), 1, "not again at once");
    wait(&mut s, items::TAP_WAIT_S as f32 + 0.1);
    assert_eq!(tap(&mut s), 2);
    let left = items::left(s.clients[0].slots.iter().flatten().copied().find(|x| x.item == knife));
    assert_eq!(left, Some(uses - 2), "a use a tap");
    s.world.set_block(log, BLOCKS.id("oak log"));
    wait(&mut s, items::TAP_WAIT_S as f32 + 0.1);
    assert_eq!(tap(&mut s), 2, "an oak gives none");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Ore samples (ADR 0138): a sample lying over a body is taken by hand like any
/// pick-up, once; the ore ledger does not move, and the items' ledger counts the sample as made.
#[test]
fn an_ore_sample_is_taken_once_and_the_ore_ledger_holds() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let open = s.world.ore_left.clone();
    let (at, row) = {
        let b = &s.world.bodies[0];
        b.ores.iter().filter_map(|o| Some((o, engine::clutter::SAMPLES[o.kind as usize]?))).find_map(|(o, row)| {
            o.columns().find_map(|(i, j)| {
                let tile = b.tile(o.face, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
                let (z, _, _) = engine::clutter::ground(b, &tile, o.face, i, j)?;
                let at = Block { body: 0, face: o.face, pos: glam::IVec3::new(i, j, z) };
                engine::clutter::pickup_at(&s.world, at, 0.0).filter(|t| t.row == row).map(|_| (at, row))
            })
        }).expect("a sample over a body")
    };
    let item = engine::clutter::CLUTTER[row].item().unwrap().0;
    let b = &s.world.bodies[0];
    let up = b.dir(at.face as usize, at.pos.x as f64 + 0.5, at.pos.y as f64 + 0.5);
    let pos = b.centre + up * (b.layer_r(at.pos.z as f64) + 0.5) + up.any_orthonormal_vector() * 1.5;
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    l.send(ToServer::Take { seq: 1, at });
    l.send(ToServer::Take { seq: 2, at });
    s.tick();
    let got = drain(&l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }) && got.contains(&ToClient::Done { seq: 2, ok: false }), "{got:?}");
    assert_eq!(items::count(&s.clients[0].slots, item), 1);
    assert_eq!(s.world.ore_left, open, "a sample holds no ore");
    assert!(s.ore_ledger().is_empty() && s.item_ledger().is_empty(), "{:?} {:?}", s.ore_ledger(), s.item_ledger());
}

/// Fallen leaves are broken by hand (the developer, 2026-12-01): a take removes them for the year, saved as taken
/// as a pick-up is, and gives nothing.
#[test]
fn fallen_leaves_break_and_give_nothing() {
    use engine::clutter::{pickup_at, CLUTTER};
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let leaves = CLUTTER.iter().position(|r| r.name == "fallen leaves").unwrap();
    let year = s.world.sky.year;
    let found = {
        let b = &s.world.bodies[0];
        let (f, si, sj) = b.locate(old_start(b));
        let (f, si, sj) = (f as u8, si as i32, sj as i32);
        (-200..=200).flat_map(|a| (-200..=200).map(move |c| (si + a, sj + c))).find_map(|(i, j)| {
            let tile = b.tile(f, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
            let (z, _, _) = engine::clutter::ground(b, &tile, f, i, j)?;
            let at = Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
            // an autumn time of this column's hemisphere
            let t = (0..8).map(|k| (k as f64 + 0.5) * year / 8.0).find(|&t| engine::clutter::season(b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5), t, year) == 2)?;
            // (no grass on the column: that is cut by the next take, ADR 0385)
            let bare = engine::clutter::thing_at(&s.world, at, t, engine::clutter::VEGETATION[2], true, |_, _| false).is_none();
            pickup_at(&s.world, at, t).filter(|th| th.row == leaves && bare).map(|_| (at, t))
        })
    };
    let (at, t) = found.expect("fallen leaves near the spawn in autumn");
    s.world.time = t;
    let b = &s.world.bodies[0];
    let up = b.dir(at.face as usize, at.pos.x as f64 + 0.5, at.pos.y as f64 + 0.5);
    let pos = b.centre + up * (b.layer_r(at.pos.z as f64) + 0.5) + up.any_orthonormal_vector() * 1.5;
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let before = s.clients[0].slots.clone();
    l.send(ToServer::Take { seq: 1, at });
    l.send(ToServer::Take { seq: 2, at });
    s.tick();
    let got = drain(&l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }) && got.contains(&ToClient::Done { seq: 2, ok: false }), "broken once: {got:?}");
    assert_eq!(s.clients[0].slots, before, "fallen leaves give nothing");
    assert!(s.taken.contains_key(&key(at)), "saved as taken");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Review of the crafting grid (2026-11-16): a client names a block; one on no body, no face or outside the grid
/// must be refused, not indexed (a made-up `Use` or `Take` took the server down).
#[test]
fn a_block_that_does_not_exist_is_refused_not_indexed() {
    let (mut s, links) = server_with(1);
    let (pole, under) = on_land(&s);
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    for bad in [Block { body: 9, ..under }, Block { face: 7, ..under }, Block { pos: glam::IVec3::new(-1, 0, 1 << 20), ..under }] {
        links[0].send(ToServer::Use(bad));
        links[0].send(ToServer::Take { seq: 1, at: bad });
        s.tick();
        assert!(s.clients[0].bench.is_none());
    }
}

/// Mantle (ADR 0152): a player in a hollow at the floor, hundreds of metres down, digs and is sent the cell back; a dig
/// under the floor is refused. Saves keep the deep grid; older ones load on their 192 m floor.
#[test]
fn a_player_digs_at_the_mantles_floor_and_not_under_it() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let b = &s.world.bodies[0];
    assert!(b.mantle > 0, "a new world's planet has a mantle");
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let at = |di: i32, z: i32| Block { body: 0, face: f, pos: glam::IVec3::new(i + di, j, z) };
    let feet = b.centre + b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5) * (b.layer_r(1.0) + 0.05);
    let depth = b.radius - b.layer_r(1.0);
    for z in 1..5 {
        s.world.set_block(at(0, z), AIR);
    }
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&c);
    c.send(ToServer::Move { pos: feet.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    c.send(ToServer::Creative(true));
    let (wall, under) = (at(1, 2), at(0, -1));
    assert!(BLOCKS.solid(s.world.block(wall)), "the hollow's wall is rock");
    c.send(ToServer::Edit { seq: 1, shape: Shape::one(wall), material: AIR, put: None });
    c.send(ToServer::Edit { seq: 2, shape: Shape::one(under), material: AIR, put: None });
    s.tick();
    let got = drain(&c);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: true }) && got.contains(&ToClient::Edits(vec![(wall, AIR)])), "{depth:.0} m down: {:?}", got.iter().filter(|m| matches!(m, ToClient::Done { .. })).collect::<Vec<_>>());
    assert!(got.contains(&ToClient::Done { seq: 2, ok: false }), "a dig under the floor is refused");
    assert!(depth > 300.0, "{depth} m");
    // the save keeps the deep grid (one from before the mantle, generation 0, is no longer played: ADR 0470)
    let snap = s.snapshot();
    let back = Server::from_save(Save::from_bytes(&snap.to_bytes()).unwrap(), channel().1);
    assert_eq!((back.world.bodies[0].mantle, back.world.block(wall)), (s.world.bodies[0].mantle, AIR));
}

/// The bug hunt of 2026-12-02 (S1): a forged `Strike` with a fire tool on a cell of no body, face or column here
/// changes nothing; it indexed past the bodies and took the server (and singleplayer's game) down.
#[test]
fn a_strike_on_a_cell_that_does_not_exist_is_ignored() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    let ok = Block { body: 0, face: 0, pos: glam::IVec3::new(1, 1, 1) };
    for bad in [Block { body: 900, ..ok }, Block { face: 9, ..ok }, Block { pos: glam::IVec3::new(-1, 1, 1), ..ok }, Block { pos: glam::IVec3::new(1, 1, i32::MAX), ..ok }] {
        light(&mut s, &links[0], 0, bad, true);
    }
    assert_eq!(s.clients.len(), 1, "still served");
}

/// The BlockCutter (ADR 0420): a cut is refused away from a cutter, with an empty shape, or on an uncuttable block; at
/// the cutter the input is used up and a piece comes out, clients told. Designs are saved per player (`<save>.cuts`).
/// The piece goes down turned to the look; digging gives it back; ledger exact.
#[test]
fn the_blockcutter_cuts_a_piece_that_is_placed_and_dug_back() {
    use engine::cut::{Cut, Shape as Form};
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(256, 32, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let (pole, under) = on_land(&s);
    let fwd = [1.0, 0.0, 0.0];
    l.send(ToServer::Move { pos: pole.to_array(), fwd, pitch: 0.0 });
    let cutter = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    s.world.set_block(cutter, BLOCKS.id("blockcutter"));
    let granite = BLOCKS.id("granite");
    l.send(ToServer::Chat("/give granite 2".into()));
    l.send(ToServer::Chat("/give sand 1".into()));
    s.tick();
    let slot_of = |s: &Server, m: u16| (0..items::APE_SLOTS).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == m)).unwrap();
    let k = slot_of(&s, granite);
    shift(&mut s, &l, k, items::CRAFT_AT, 2);
    let stairs = Form::preset("stairs").unwrap();
    let pieces = |s: &Server| held(&s.clients[0].slots).into_iter().filter(|(m, _)| engine::cut::is(*m)).collect::<Vec<_>>();
    l.send(ToServer::Cut { shape: stairs });
    s.tick();
    assert!(pieces(&s).is_empty(), "no cutter open: nothing");
    l.send(ToServer::Use(cutter));
    l.send(ToServer::Cut { shape: Form::default() });
    s.tick();
    assert!(pieces(&s).is_empty(), "an empty shape: nothing");
    drain(&l);
    l.send(ToServer::Cut { shape: stairs });
    s.tick();
    let got = pieces(&s);
    assert_eq!(got.len(), 1, "one piece out");
    let piece = got[0].0;
    assert_eq!(s.world.cuts.get(piece), Some(&Cut { block: granite, turn: 0, shape: stairs }));
    assert_eq!(s.clients[0].slots[items::CRAFT_AT], Some(Stack::new(granite, 1)), "one block used up");
    assert!(drain(&l).iter().any(|m| matches!(m, ToClient::Cuts(v) if v.iter().any(|c| c.0 == piece))), "told of the entry");
    // sand falls: no piece of it
    let empty = (0..items::HOTBAR).find(|&k| s.clients[0].slots[k].is_none()).unwrap();
    shift(&mut s, &l, items::CRAFT_AT, empty, 1);
    let sand = slot_of(&s, BLOCKS.id("sand"));
    shift(&mut s, &l, sand, items::CRAFT_AT, 1);
    l.send(ToServer::Cut { shape: stairs });
    s.tick();
    assert_eq!(pieces(&s), vec![(piece, 1)], "sand is not cut");
    // a design kept for its player
    l.send(ToServer::Design { name: "steps".into(), shape: Some(stairs) });
    l.send(ToServer::Design { name: "".into(), shape: Some(stairs) });
    s.tick();
    assert!(drain(&l).contains(&ToClient::Designs(vec![("steps".into(), stairs)])));
    // placed in front of the cutter's side: turned by the look, colliding as stairs
    let at = Block { pos: under.pos + glam::IVec3::new(-2, 0, 1), ..under };
    s.world.set_block(at, AIR);
    s.world.set_block(Block { pos: at.pos + glam::IVec3::Z, ..at }, AIR);
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(at), material: piece, put: None });
    s.tick();
    let put = s.world.block(at);
    let turn = edit::look_turn(&s.world, at, s.clients[0].phys.fwd) as u8;
    assert_eq!(s.world.cuts.get(put), Some(&Cut { block: granite, turn, shape: stairs }), "down turned to the look");
    assert!(pieces(&s).is_empty(), "the piece paid");
    // dug: the same piece as it was cut
    let one = Shape::one(at);
    l.send(ToServer::Dig(Some(one)));
    s.tick();
    let t = edit::dig_time(&s.world, &one);
    wait(&mut s, t);
    l.send(ToServer::Edit { seq: 2, shape: one, material: AIR, put: None });
    s.tick();
    assert_eq!(s.world.block(at), AIR);
    assert_eq!(lying(&s), vec![Some(Stack::new(piece, 1))], "dug back as the piece that was cut, lying where it was");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // the table and the designs beside the save
    let path = std::env::temp_dir().join(format!("technoape-cuts-{}.sav", std::process::id()));
    s.autosave = Some((path.clone(), u64::MAX));
    s.save_now();
    let mut back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    back.read_herds(&path);
    for ext in ["sav", "cuts", "herds", "charts", "atmos"] {
        let _ = std::fs::remove_file(path.with_extension(ext));
    }
    assert_eq!(back.world.cuts.get(put), s.world.cuts.get(put));
    assert_eq!(back.designs.get("ape"), Some(&vec![("steps".to_string(), stairs)]));
}

/// A copper wrench (the developer, 2026-12-13): turns one pipe segment clear and back, its water kept across the
/// change; refused with no wrench in hand, on a lagged pipe or from too far.
#[test]
fn a_copper_wrench_turns_one_pipe_segment_clear_and_back() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let at = Block { pos: under.pos + glam::IVec3::X, ..under };
    let (copper, clear) = (BLOCKS.id("copper pipe"), BLOCKS.id("clear copper pipe"));
    s.world.set_block(at, copper);
    s.note_pipes(&[(at, copper)]);
    s.tick();
    // no wrench: nothing
    l.send(ToServer::Wrench(at));
    s.tick();
    assert_eq!(s.world.block(at), copper, "bare hands turn nothing");
    // a wrench in hand: clear, then back, the water staying in the cell
    l.send(ToServer::Chat("/give copper_wrench 1".into()));
    s.tick();
    let k = (0..items::HOTBAR).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == ITEMS.named("copper wrench").unwrap())).unwrap();
    l.send(ToServer::Hand(k as u8));
    s.tick();
    s.pipe_net();
    s.pipes.net.add(at, 10);
    l.send(ToServer::Wrench(at));
    s.tick();
    assert_eq!(s.world.block(at), clear, "one segment clear");
    assert_eq!(s.pipes.net.units(at), Some(10), "its water stayed");
    l.send(ToServer::Wrench(at));
    s.tick();
    assert_eq!(s.world.block(at), copper, "and back");
    assert_eq!(s.pipes.net.units(at), Some(10), "still its water");
    // a lagged pipe is not a clear one and a clear pipe out of reach is left alone
    let lagged = BLOCKS.id("lagged pipe");
    s.world.set_block(at, lagged);
    l.send(ToServer::Wrench(at));
    s.tick();
    assert_eq!(s.world.block(at), lagged);
}
