//! Leaf decay (`leaves.rs`; the developer, 2026-12-09: "leaf decay like mc").
use super::*;

/// Leaves more than `crate::leaves::REACH` steps through leaves from any wood fall within `crate::leaves::WAIT_S` of a change beside
/// them: a branch cut off falls, the crown stays while its trunk stands, and goes once the trunk is cut down.
#[test]
fn leaves_cut_off_from_wood_fall() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, over) = on_land(&s);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let at = |x: i32, y: i32, z: i32| Block { pos: over.pos + glam::IVec3::new(4 + x, y, z), ..over };
    let (log, leaf) = (BLOCKS.id("oak log"), BLOCKS.id("oak leaves"));
    let trunk: Vec<Block> = (0..4).map(|z| at(0, 0, z)).collect();
    let crown: Vec<Block> = (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y))).filter(|&(x, y)| (x, y) != (0, 0)).map(|(x, y)| at(x, y, 3))
        .chain((-1..=1).flat_map(|x| (-1..=1).map(move |y| at(x, y, 4)))).collect();
    let branch: Vec<Block> = (3..=10).map(|x| at(x, 0, 3)).collect();
    trunk.iter().for_each(|b| s.world.set_block(*b, log));
    crown.iter().chain(&branch).for_each(|b| s.world.set_block(*b, leaf));
    let stand = |s: &Server, v: &[Block]| v.iter().filter(|b| s.world.block(**b) == leaf).count();
    wait(&mut s, 1.0);
    assert_eq!((stand(&s, &crown), stand(&s, &branch)), (crown.len(), branch.len()), "nothing changed, nothing falls");
    // the branch cut at its third leaf: the five past it fall, the two before stay
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(branch[2]), material: AIR, put: None });
    s.tick();
    wait(&mut s, crate::leaves::WAIT_S as f32 + 0.5);
    assert_eq!(branch.iter().map(|b| s.world.block(*b) == leaf).collect::<Vec<_>>(), [true, true, false, false, false, false, false, false]);
    assert_eq!(stand(&s, &crown), crown.len(), "the crown stays on its trunk");
    // the trunk cut down: the crown and the rest of the branch fall
    for (k, b) in trunk.iter().enumerate() {
        l.send(ToServer::Edit { seq: 2 + k as u32, shape: Shape::one(*b), material: AIR, put: None });
    }
    s.tick();
    wait(&mut s, crate::leaves::WAIT_S as f32 + 0.5);
    assert_eq!((stand(&s, &crown), stand(&s, &branch)), (0, 0), "all fell");
}

/// In a thick forest the crowns touch: a felled tree's leaves fall there too (over 4,096 joined leaves none did), and those
/// within the neighbours' reach stay.
#[test]
fn a_tree_felled_in_a_thick_forest_drops_its_leaves() {
    let (mut s, _links) = server_with(1);
    let (_, over) = on_land(&s);
    let at = |x: i32, y: i32, z: i32| Block { pos: over.pos + glam::IVec3::new(x, y, z), ..over };
    let (leaf, log) = (BLOCKS.id("oak leaves"), BLOCKS.id("oak log"));
    // one roof of 5,043 leaves on nine trunks, 10 apart
    let roof: Vec<Block> = (-20..=20).flat_map(|x| (-20..=20).flat_map(move |y| (30..33).map(move |z| at(x, y, z)))).collect();
    roof.iter().for_each(|b| s.world.set_block(*b, leaf));
    let trunks: Vec<Block> = [-10, 0, 10].iter().flat_map(|&x| [-10, 0, 10].map(|y| at(x, y, 30))).collect();
    trunks.iter().for_each(|b| s.world.set_block(*b, log));
    s.world.set_block(at(0, 0, 30), AIR);
    let t = std::time::Instant::now();
    s.note_leaves(&[(at(0, 0, 30), AIR)]);
    eprintln!("one log felled in the thick: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let fall = std::time::Instant::now();
    wait(&mut s, crate::leaves::WAIT_S as f32 + 5.0);
    eprintln!("and the 11 s in which they fall: {:.0} ms", fall.elapsed().as_secs_f64() * 1e3);
    let reach = crate::leaves::REACH as i32;
    let held = |b: &Block| trunks.iter().any(|t| *t != at(0, 0, 30) && (b.pos - t.pos).abs().max_element() <= reach);
    // (what the felled one alone held falls; what none ever held, at the roof's rim, is no matter)
    let its = |b: &&Block| (b.pos - at(0, 0, 30).pos).abs().max_element() <= reach && !trunks.contains(b);
    let wrong: Vec<_> = roof.iter().filter(its).filter(|b| (s.world.block(**b) == leaf) != held(b)).map(|b| b.pos - over.pos).collect();
    assert!(roof.iter().filter(its).any(held) && roof.iter().filter(its).any(|b| !held(b)), "some of each");
    assert!(wrong.is_empty(), "{} of its leaves are wrong: {:?}", wrong.len(), &wrong[..wrong.len().min(5)]);
}

/// Saplings (the developer, 2026-12-09: "saplings then"): leaves that decay drop their tree's sapling now and then,
/// and a sapling on dirt or grass grows into its tree in time; one on stone never does.
#[test]
fn decayed_leaves_drop_saplings_that_grow_into_their_tree() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, over) = on_land(&s);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let at = |x: i32, y: i32, z: i32| Block { pos: over.pos + glam::IVec3::new(x, y, z), ..over };
    let (leaf, sapling) = (BLOCKS.id("oak leaves"), BLOCKS.id("oak sapling"));
    // a floating crown of 200 leaves with one log, high up; the log dug, all of it falls
    let crown: Vec<Block> = (6..16).flat_map(|x| (-5..5).flat_map(move |y| (8..10).map(move |z| at(x, y, z)))).collect();
    crown.iter().for_each(|b| s.world.set_block(*b, leaf));
    let log = at(11, 0, 10);
    s.world.set_block(log, BLOCKS.id("oak log"));
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(log), material: AIR, put: None });
    s.tick();
    wait(&mut s, crate::leaves::WAIT_S as f32 + 4.0);
    assert!(crown.iter().all(|b| s.world.block(*b) != leaf), "the crown fell");
    let saplings: u32 = lying(&s).iter().flatten().filter(|t| t.item == sapling).map(|t| t.n as u32).sum();
    assert!((2..=30).contains(&saplings), "{saplings} saplings from 200 leaves");
    // two saplings: one on grass, one on stone
    let (grass, stone) = (at(-6, 0, 0), at(-6, 8, 0));
    for (b, under) in [(grass, "grass"), (stone, "stone")] {
        for dz in 0..=engine::biomes::TALLEST + 1 {
            for (dx, dy) in (-6..=6).flat_map(|x| (-6..=6).map(move |y| (x, y))) {
                s.world.set_block(Block { pos: b.pos + glam::IVec3::new(dx, dy, dz), ..b }, AIR);
            }
        }
        s.world.set_block(Block { pos: b.pos - glam::IVec3::Z, ..b }, BLOCKS.id(under));
        s.world.set_block(b, sapling);
        s.note_crops(&[(b, sapling)]);
    }
    let every = (engine::farm::EVERY_S * TICK_HZ) as u64;
    let mut changed = Vec::new();
    // (the clock on a look's tick, as the farm's tests put it)
    let now = s.tick0.wrapping_add(s.tick);
    s.tick0 = s.tick0.wrapping_add(every - now % every);
    for _ in 0..(crate::leaves::SAPLING_S * 6.0 / engine::farm::EVERY_S) as u64 {
        s.tick += every;
        s.grow(&mut changed);
    }
    assert_eq!(s.world.block(grass), BLOCKS.id("oak log"), "the sapling on grass is an oak's trunk");
    let leaves = (-6..=6).flat_map(|x| (-6..=6).flat_map(move |y| (0..=engine::biomes::TALLEST).map(move |z| (x, y, z)))).filter(|&(x, y, z)| s.world.block(Block { pos: grass.pos + glam::IVec3::new(x, y, z), ..grass }) == leaf).count();
    assert!(leaves > 10, "{leaves} oak leaves");
    assert_eq!(s.world.block(stone), sapling, "none grows on stone");
}

/// Every tree whose leaves decay has its sapling (`drop_leaves` names it by the plant).
#[test]
fn every_tree_with_leaves_has_a_sapling() {
    for p in engine::biomes::ROWS.plants.iter().filter(|p| BLOCKS.get(p.leaves).is_some_and(|d| d.name.ends_with(" leaves"))) {
        let id = BLOCKS.placeable().find(|d| d.name == format!("{} sapling", p.name)).map(|d| d.id);
        assert!(id.is_some_and(|m| crate::leaves::sapling_of(m).is_some_and(|q| q.name == p.name)), "{}", p.name);
    }
}

/// `/grow <tree>` (the developer, 2026-12-09) stands that tree, grown, on the ground five blocks ahead; `/grow` alone
/// grows every sapling within `GROW_M` now.
#[test]
fn grow_stands_a_tree_ahead_and_grows_the_saplings_near() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, over) = on_land(&s);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    let near = |s: &Server, m: u16, at: Block| (-8..=8).flat_map(|x| (-8..=8).flat_map(move |y| (-2..=20).map(move |z| (x, y, z)))).filter(|&(x, y, z)| s.world.block(Block { pos: at.pos + glam::IVec3::new(x, y, z), ..at }) == m).count();
    let ahead = s.world.block_at(s.clients[0].phys.pos + s.clients[0].phys.fwd * 5.0);
    l.send(ToServer::Chat("/grow rubber tree".into()));
    s.tick();
    assert!(near(&s, BLOCKS.id("rubber log"), ahead) >= 6 && near(&s, BLOCKS.id("rubber leaves"), ahead) > 10, "{:?}", chats(&drain(l)));
    l.send(ToServer::Chat("/grow nothing".into()));
    s.tick();
    assert!(chats(&drain(l)).iter().any(|t| t.contains("oak")), "the trees named");
    // a sapling a few blocks off, on grass: /grow alone grows it
    let b = Block { pos: over.pos + glam::IVec3::new(-6, 3, 0), ..over };
    (0..=engine::biomes::TALLEST).for_each(|z| s.world.set_block(Block { pos: b.pos + glam::IVec3::new(0, 0, z), ..b }, AIR));
    s.world.set_block(Block { pos: b.pos - glam::IVec3::Z, ..b }, BLOCKS.id("grass"));
    s.world.set_block(b, BLOCKS.id("birch sapling"));
    s.note_crops(&[(b, BLOCKS.id("birch sapling"))]);
    l.send(ToServer::Chat("/grow".into()));
    s.tick();
    assert_eq!(s.world.block(b), BLOCKS.id("birch log"), "{:?}", chats(&drain(l)));
    // a spectator grows nothing (the review)
    l.send(ToServer::Chat("/playmode spectator".into()));
    l.send(ToServer::Chat("/grow oak".into()));
    s.tick();
    assert!(chats(&drain(l)).iter().any(|t| t.contains("spectator changes nothing")));
}

/// A trunk burnt out leaves ash, not air (`fire.rs`): its crown falls all the same (it hung on for good: only a cell
/// turned to air was looked round).
#[test]
fn a_crown_falls_when_its_trunk_burns_to_ash() {
    let (mut s, _links) = server_with(1);
    let (_, over) = on_land(&s);
    let at = |x: i32, y: i32, z: i32| Block { pos: over.pos + glam::IVec3::new(x, y, z), ..over };
    let (leaf, log) = (BLOCKS.id("oak leaves"), BLOCKS.id("oak log"));
    let ash = BLOCKS.get(log).and_then(|d| d.ash).expect("a log burns to ash");
    let crown: Vec<Block> = (6..12).flat_map(|x| (-3..3).map(move |y| at(x, y, 9))).collect();
    crown.iter().for_each(|b| s.world.set_block(*b, leaf));
    let trunk = at(9, 0, 10);
    s.world.set_block(trunk, log);
    s.world.set_block(trunk, ash);
    s.note_leaves(&[(trunk, ash)]);
    wait(&mut s, crate::leaves::WAIT_S as f32 + 2.0);
    assert!(crown.iter().all(|b| s.world.block(*b) != leaf), "the crown fell");
}

/// Fruit (2026-12-23): the place button on a fruit tree's ripe leaves puts the fruit in the pack and leaves the block unripe,
/// so a second press gives nothing; the fruit is back in time where it is mild, never in the cold.
#[test]
fn fruit_is_picked_by_hand_and_grows_back() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, over) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let (ripe, unripe, apple) = (BLOCKS.id("ripe apple leaves"), BLOCKS.id("unripe apple leaves"), ITEMS.named("apple").unwrap());
    let tree = Block { pos: over.pos + glam::IVec3::new(2, 0, 1), ..over };
    let far = Block { pos: over.pos + glam::IVec3::new(20, 0, 4), ..over };
    [tree, far].iter().for_each(|b| s.world.set_block(*b, ripe));
    let held = |s: &Server| s.clients[0].slots.iter().flatten().filter(|t| t.item == apple).map(|t| t.n as u32).sum::<u32>();
    for b in [tree, tree, far] {
        l.send(ToServer::Use(b));
        s.tick();
    }
    assert_eq!((held(&s), s.world.block(tree), s.world.block(far)), (1, unripe, ripe), "one apple, once, within reach");
    assert!(s.unripe.contains(&key(tree)), "it waits for its fruit");
    // one picked in the mild, one in the frost
    let (mild, cold) = (tree, far);
    s.world.set_block(cold, unripe);
    s.note_crops(&[(cold, unripe)]);
    s.world.warm_air.insert(mild, 15.0);
    s.world.warm_air.insert(cold, -3.0);
    let every = (engine::farm::EVERY_S * TICK_HZ) as u64;
    let now = s.tick0.wrapping_add(s.tick);
    s.tick0 = s.tick0.wrapping_add(every - now % every);
    let mut changed = Vec::new();
    for _ in 0..(crate::leaves::FRUIT_S * 8.0 / engine::farm::EVERY_S) as u64 {
        s.tick += every;
        s.ripen(1, &mut changed);
    }
    assert_eq!((s.world.block(mild), s.world.block(cold)), (ripe, unripe));
    assert!(changed.contains(&(mild, ripe)) && !s.unripe.contains(&key(mild)));
}

/// A felled fruit tree's fruit is not lost: its ripe leaves drop it as they decay.
#[test]
fn a_felled_fruit_tree_drops_its_fruit() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, over) = on_land(&s);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let at = |x: i32, z: i32| Block { pos: over.pos + glam::IVec3::new(4 + x, 0, z), ..over };
    s.world.set_block(at(0, 3), BLOCKS.id("log"));
    for x in 1..=3 {
        s.world.set_block(at(x, 3), BLOCKS.id("ripe cherry leaves"));
    }
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(at(0, 3)), material: AIR, put: None });
    s.tick();
    wait(&mut s, crate::leaves::WAIT_S as f32 + 1.0);
    let cherries = ITEMS.named("cherries").unwrap();
    assert_eq!(lying(&s).iter().flatten().filter(|t| t.item == cherries).map(|t| t.n as u32).sum::<u32>(), 3);
}

/// Berries and mushrooms picked are back within days, in their season; a pebble taken stays gone.
#[test]
fn forage_grows_back_in_days() {
    use engine::clutter::{pickup_at, BACK, CLUTTER};
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&l);
    let year = s.world.sky.year;
    // the first cell near the spawn that holds one of the rows `is` picks, at a time it lies there
    let find = |is: &dyn Fn(&engine::clutter::Row) -> bool, seasons: &[f64]| {
        let b = &s.world.bodies[0];
        let (f, si, sj) = b.locate(old_start(b));
        let (f, si, sj) = (f as u8, si as i32, sj as i32);
        (-200..=200).flat_map(|a| (-200..=200).map(move |c| (si + a, sj + c))).find_map(|(i, j)| {
            let tile = b.tile(f, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
            let (z, _, _) = engine::clutter::ground(b, &tile, f, i, j)?;
            let at = Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
            seasons.iter().map(|k| k * year / 4.0).find(|&t| pickup_at(&s.world, at, t).is_some_and(|th| is(&CLUTTER[th.row]))).map(|t| (at, t))
        })
    };
    let (bush, t) = find(&|r| r.soon && r.seasons != 15, &[0.1, 1.1, 2.1, 3.1]).expect("something to forage near the spawn");
    let (stone, _) = find(&|r| !r.regrow, &[t * 4.0 / year]).expect("a pebble near the spawn");
    let off = [0.1, 1.1, 2.1, 3.1].map(|k| k * year / 4.0).into_iter().find(|&t| pickup_at(&s.world, bush, t).is_none()).expect("a season without it");
    let this = engine::clutter::year(t, year);
    [bush, stone].iter().for_each(|b| drop(s.taken.insert(key(*b), this)));
    let every = (engine::farm::EVERY_S * TICK_HZ) as u64;
    let days = |s: &mut Server, t: f64, n: f64| {
        s.world.time = t;
        for _ in 0..(crate::leaves::FORAGE_S * n / engine::farm::EVERY_S) as u64 {
            s.tick += every;
            s.regrow(1);
        }
    };
    days(&mut s, off, 8.0);
    assert!(s.taken.contains_key(&key(bush)), "not out of its season");
    days(&mut s, t, 8.0);
    assert!(!s.taken.contains_key(&key(bush)) && s.taken.contains_key(&key(stone)), "the bush is back, the pebble is not");
    assert_eq!(s.taken_changed, [(bush, BACK)], "and everyone is told");
    // the client's side: the mark goes, and with it what hid the bush
    let mut st = engine::stream::Streamer::new(&s.world, 1 << 10, engine::stream::Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 1 });
    st.take(&s.world, bush, this);
    st.take(&s.world, bush, BACK);
    assert!(st.taken.is_empty());
}
