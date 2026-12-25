//! Simple farming (ADR 0285): tilling with a hoe, planting a crop's item on farmland, the crops' growth, what breaking one gives, and a save keeping a crop's stage.
use super::*;
use engine::farm;

/// A survival player on dry land over a grass cell (made grass, the cell over it air), and the cell.
fn over_grass(s: &mut Server, l: &Link<ToServer, ToClient>) -> Block {
    let cell = over_dirt(s, l);
    s.world.set_block(cell, BLOCKS.id("grass"));
    s.world.set_block(up(cell), AIR);
    cell
}

fn up(b: Block) -> Block {
    Block { pos: b.pos + glam::IVec3::Z, ..b }
}

/// Puts `item` (given one) in hand and strikes it on `at`, a tick.
fn use_on(s: &mut Server, l: &Link<ToServer, ToClient>, item: &str, at: Block) -> usize {
    let id = ITEMS.named(item).unwrap();
    if items::count(&s.clients[0].slots, id) == 0 {
        l.send(ToServer::Chat(format!("/give {} 1", item.replace(' ', "_"))));
        s.tick();
    }
    let k = (0..items::HOTBAR).find(|&k| s.clients[0].slots[k].is_some_and(|t| t.item == id)).unwrap();
    l.send(ToServer::Hand(k as u8));
    l.send(ToServer::Strike(at));
    s.tick();
    k
}

/// Of `item`, what the player holds and what lies in piles.
fn found(s: &Server, item: u16) -> u32 {
    items::count(&s.clients[0].slots, item) + lying(s).iter().flatten().filter(|t| t.item == item).map(|t| t.n as u32).sum::<u32>()
}

/// The world's clock set to the middle of the season the cell has as `q` (0 spring .. 3 winter), and the crops
/// looked at `looks` times, the clock moving on a look's seconds each.
fn looks(s: &mut Server, b: Block, q: u8, looks: u32) {
    looks_warped(s, b, q, looks, 1.0)
}

/// `looks` with the world's clock running `warp` times as fast as the looks (a time warp).
fn looks_warped(s: &mut Server, b: Block, q: u8, looks: u32, warp: f64) {
    let year = s.world.sky.year;
    let every = (farm::EVERY_S * TICK_HZ) as u64;
    let body = &s.world.bodies[b.body as usize];
    let d = body.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5);
    // (near the equator every time is as good)
    let is = |t: f64| [q, engine::clutter::NO_SEASON].contains(&engine::clutter::season(d, t, year));
    let start = (0..8).map(|k| k as f64 * year / 8.0 + year / 16.0).find(|&t| is(t)).unwrap();
    // (the server's clock is tick0 + tick: tick0 moved so that sum lands on a look)
    let now = s.tick0.wrapping_add(s.tick);
    if !is(now as f64 / TICK_HZ) {
        s.tick0 = (((start * TICK_HZ) as u64 / every) * every).wrapping_sub(s.tick);
    } else {
        s.tick0 = s.tick0.wrapping_add(every - now % every);
    }
    // (then the clock moved as the server moves it, the server's `warp` ticks a tick, the crops asked each tick)
    let step = s.warp.max(1);
    for _ in 0..looks as u64 * every * warp as u64 / step {
        s.world.time = s.tick0.wrapping_add(s.tick) as f64 / TICK_HZ;
        let mut changed = Vec::new();
        s.grow(&mut changed);
        s.note_crops(&changed);
        s.tick0 += step;
    }
}

/// A hoe on grass or dirt with its top open tills it into farmland and wears a use; with a block on top, or on
/// stone, nothing changes and nothing wears.
#[test]
fn a_hoe_tills_open_grass_and_dirt_into_farmland_and_wears() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_grass(&mut s, l);
    let farmland = BLOCKS.id(farm::FARMLAND);
    // a block on top: refused
    s.world.set_block(up(cell), BLOCKS.id("stone"));
    let k = use_on(&mut s, l, "flint hoe", cell);
    assert_eq!((s.world.block(cell), s.clients[0].slots[k].unwrap().payload), (BLOCKS.id("grass"), 0), "covered: not tilled");
    s.world.set_block(up(cell), AIR);
    use_on(&mut s, l, "flint hoe", cell);
    assert_eq!((s.world.block(cell), s.clients[0].slots[k].unwrap().payload), (farmland, 1), "grass tilled, a use worn");
    let dirt = Block { pos: cell.pos + glam::IVec3::X, ..cell };
    s.world.set_block(dirt, BLOCKS.id("dirt"));
    s.world.set_block(up(dirt), AIR);
    use_on(&mut s, l, "flint hoe", dirt);
    assert_eq!(s.world.block(dirt), farmland, "dirt too");
    let stone = Block { pos: cell.pos - glam::IVec3::X, ..cell };
    s.world.set_block(stone, BLOCKS.id("stone"));
    s.world.set_block(up(stone), AIR);
    use_on(&mut s, l, "flint hoe", stone);
    assert_eq!((s.world.block(stone), s.clients[0].slots[k].unwrap().payload), (BLOCKS.id("stone"), 2), "stone is not tilled");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A potato on farmland plants it, one used: its first stage over the farmland. On grass, or on farmland
/// covered, nothing is planted and nothing used.
#[test]
fn planting_a_potato_on_farmland_uses_it() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_grass(&mut s, l);
    let potato = ITEMS.named("potato").unwrap();
    l.send(ToServer::Chat("/give potato 3".into()));
    s.tick();
    use_on(&mut s, l, "potato", cell);
    assert_eq!((s.world.block(up(cell)), items::count(&s.clients[0].slots, potato)), (AIR, 3), "on grass: nothing");
    use_on(&mut s, l, "flint hoe", cell);
    use_on(&mut s, l, "potato", cell);
    let first = ITEMS.get(potato).unwrap().crop.as_ref().unwrap().stages[0];
    assert_eq!((s.world.block(up(cell)), items::count(&s.clients[0].slots, potato)), (first, 2), "planted, one used");
    use_on(&mut s, l, "potato", cell);
    assert_eq!(items::count(&s.clients[0].slots, potato), 2, "the cell over it is taken: nothing used");
    assert!(s.crops.contains(&key(up(cell))), "on the list the growth looks at");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Under a time warp a crop grows by the world's time, not the looks' (bugs/2026-11-29_15-23-40: no growth at
/// 10,000x): at 50x a potato planted in spring is ripe after 20 looks, 10,000 s of its season, where it takes about
/// a day (1,800 s).
#[test]
fn a_crop_grows_by_the_worlds_time_under_a_time_warp() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_grass(&mut s, l);
    use_on(&mut s, l, "flint hoe", cell);
    use_on(&mut s, l, "potato", cell);
    let stages = ITEMS.named("potato").map(|p| ITEMS.get(p).unwrap().crop.as_ref().unwrap().stages.clone()).unwrap();
    assert_eq!(s.world.block(up(cell)), stages[0]);
    s.warp = 50;
    looks_warped(&mut s, up(cell), 0, 20, 50.0);
    assert_eq!(s.world.block(up(cell)), *stages.last().unwrap(), "ripe after 10,000 s of spring");
}

/// A sleep's warp is no multiple of a look's ticks (8 hours over 5 s is 120x): a crop grows by the world's time through
/// it, a look for each look's seconds the clock passes (review: most sleeps grew nothing, the rest 40 times too much).
#[test]
fn a_crop_grows_by_the_worlds_time_under_a_warp_that_is_no_multiple_of_a_look() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_grass(&mut s, l);
    use_on(&mut s, l, "flint hoe", cell);
    use_on(&mut s, l, "potato", cell);
    let at = up(cell);
    let stages = ITEMS.named("potato").map(|p| ITEMS.get(p).unwrap().crop.as_ref().unwrap().stages.clone()).unwrap();
    looks(&mut s, at, 0, 1);
    s.warp = 120;
    let step = |s: &mut Server, n: u32| {
        for _ in 0..n {
            s.tick0 += 120;
            s.world.time = s.tick0.wrapping_add(s.tick) as f64 / TICK_HZ;
            let mut changed = Vec::new();
            s.grow(&mut changed);
            s.note_crops(&changed);
        }
    };
    step(&mut s, 50);
    assert_ne!(s.world.block(at), *stages.last().unwrap(), "300 s of spring: not yet ripe (about 1,800 s)");
    step(&mut s, 1650);
    assert_eq!(s.world.block(at), *stages.last().unwrap(), "ripe after 10,000 s of spring");
}

/// A potato by the equator, where there are no seasons, makes two stages in two stages' time all year; one further north only one out of its
/// seasons.
#[test]
fn a_crop_in_the_tropics_grows_at_full_speed_all_year() {
    let (mut s, _links) = server_with(1);
    let stages = ITEMS.get(ITEMS.named("potato").unwrap()).unwrap().crop.as_ref().unwrap().stages.clone();
    let year = s.world.sky.year;
    let body = s.world.bodies[0].clone();
    let step = (2.0 * farm::STAGE_S * TICK_HZ) as u64;
    let grown = |s: &mut Server, up_at: glam::DVec3, t: f64| {
        let ground = s.world.block_at(body.centre + up_at * (body.height(up_at) - 0.5));
        let soil = Block { pos: ground.pos + glam::IVec3::Z * 3, ..ground };
        let at = up(soil);
        s.world.set_block(soil, BLOCKS.id(farm::FARMLAND));
        s.world.set_block(at, stages[0]);
        s.world.warm_air.insert(at, 15.0);
        s.crops.clear();
        s.note_crops(&[(at, stages[0])]);
        // one look, as long as two stages take
        s.warp = step;
        s.tick0 = (((t * TICK_HZ) as u64 / step + 1) * step).wrapping_sub(s.tick);
        s.world.time = t;
        s.grow(&mut Vec::new());
        stages.iter().position(|&m| m == s.world.block(at)).unwrap()
    };
    let north = glam::DVec3::new(0.6, 0.0, 0.8);
    // the middles of spring, summer, autumn and winter: two stages in the best (spring, autumn), one in the rest
    for (q, best) in [(0u8, true), (1, false), (2, true), (3, false)] {
        let t = q as f64 * year / 4.0 + 1.0;
        assert_eq!(grown(&mut s, glam::DVec3::X, t), 2, "the equator in the north's season {q}");
        assert_eq!(farm::season(north, t, year), Some(q), "the north has seasons");
        assert_eq!(grown(&mut s, north, t), if best { 2 } else { 1 }, "the north in season {q}");
    }
}

/// A potato planted grows a stage at a time to ripe, in its season (spring) and out of it (summer), and waits out a
/// frost; broken ripe it gives 2 to 4 potatoes, unripe the one planted, dead nothing.
#[test]
fn a_crop_grows_in_any_season_waits_out_a_frost_and_gives_by_its_stage() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_grass(&mut s, l);
    let potato = ITEMS.named("potato").unwrap();
    let stages = ITEMS.get(potato).unwrap().crop.as_ref().unwrap().stages.clone();
    use_on(&mut s, l, "flint hoe", cell);
    use_on(&mut s, l, "potato", cell);
    let at = up(cell);
    s.world.warm_air.insert(at, -3.0);
    looks(&mut s, at, 0, 2000);
    assert_eq!(s.world.block(at), stages[0], "frost: it waits, alive");
    s.world.warm_air.insert(at, 15.0);
    // in spring, every stage seen on the way to ripe, in about a day (three stages of STAGE_S)
    let (mut seen, mut took) = (vec![stages[0]], None);
    for k in 1..2000 {
        looks(&mut s, at, 0, 1);
        if *seen.last().unwrap() != s.world.block(at) {
            seen.push(s.world.block(at));
        }
        if s.world.block(at) == stages[3] {
            took = Some(k as f64 * farm::EVERY_S);
            break;
        }
    }
    assert_eq!(seen, stages, "a stage at a time");
    let took = took.expect("ripe");
    assert!(took > 0.2 * 1800.0 && took < 5.0 * 1800.0, "ripe after {took} s");
    looks(&mut s, at, 0, 50);
    assert_eq!(s.world.block(at), stages[3], "ripe stays ripe");
    // broken ripe: 2 to 4 potatoes, in a pile where it stood
    let before = found(&s, potato);
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(at), material: AIR, put: None });
    s.tick();
    let got = found(&s, potato) - before;
    assert!((2..=4).contains(&got), "ripe gave {got}");
    // replanted and broken unripe: the one planted back
    use_on(&mut s, l, "potato", cell);
    let before = found(&s, potato);
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(at), material: AIR, put: None });
    s.tick();
    assert_eq!(found(&s, potato), before + 1, "unripe: its seed back");
    // planted again in summer, out of its season: ripe all the same
    use_on(&mut s, l, "potato", cell);
    looks(&mut s, at, 1, 2000);
    assert_eq!(s.world.block(at), stages[3], "summer grows it too");
    // a dead crop (an old save's), broken, gives nothing
    s.world.set_block(at, BLOCKS.id(farm::DEAD));
    let before = found(&s, potato);
    l.send(ToServer::Edit { seq: 3, shape: Shape::one(at), material: AIR, put: None });
    s.tick();
    assert_eq!((s.world.block(at), found(&s, potato)), (AIR, before), "dead: nothing");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A save keeps a crop's stage (it is a block), and after the load the crop is looked at again and grows on.
#[test]
fn a_save_keeps_a_crops_stage_and_it_grows_on_after_the_load() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_grass(&mut s, l);
    let carrot = ITEMS.named("carrot").unwrap();
    let stages = ITEMS.get(carrot).unwrap().crop.as_ref().unwrap().stages.clone();
    let at = up(cell);
    s.world.set_block(cell, BLOCKS.id(farm::FARMLAND));
    s.world.set_block(at, stages[1]);
    s.note_crops(&[(at, stages[1])]);
    drop(links);
    s.tick();
    let path = std::env::temp_dir().join(format!("technoape-crop-{}.sav", std::process::id()));
    s.snapshot().write(&path).unwrap();
    let mut back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(back.world.block(at), stages[1], "the stage kept");
    assert!(back.crops.contains(&key(at)), "found again among the edits");
    back.world.warm_air.insert(at, 12.0);
    looks(&mut back, at, 0, 2000);
    assert_eq!(back.world.block(at), stages[3], "and it grows on");
}

/// Review: no crop is planted under water, where no block that hangs is placed either.
#[test]
fn a_crop_is_never_planted_under_water() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let b = &s.world.bodies[0];
    let sea = b.layer_r(b.sea.unwrap());
    let d = (0..20000)
        .map(|k| {
            let z = 1.0 - (k as f64 + 0.5) / 10000.0;
            let a = k as f64 * 2.399963;
            let r = (1.0 - z * z).sqrt();
            DVec3::new(r * a.cos(), r * a.sin(), z)
        })
        .find(|d| b.height(*d) < sea - 4.0)
        .expect("a sea");
    let wet = s.world.block_at(b.centre + d * (sea - 1.5));
    assert!(s.world.water_surface(s.world.block_centre(wet)).is_some(), "the cell is under water");
    let floor = Block { pos: wet.pos - glam::IVec3::Z, ..wet };
    s.world.set_block(floor, BLOCKS.id(farm::FARMLAND));
    l.send(ToServer::Move { pos: (s.world.block_centre(wet) + d * 2.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    use_on(&mut s, l, "potato", floor);
    assert_eq!((s.world.block(wet), items::count(&s.clients[0].slots, ITEMS.named("potato").unwrap())), (AIR, 1), "nothing planted, nothing used");
}

/// Review: a crop stands on its farmland alone, a wall beside it holds nothing; the farmland dug, the crop
/// drops as a dug one does (unripe: the one planted).
#[test]
fn a_crop_whose_farmland_goes_drops_even_beside_a_wall() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let cell = over_grass(&mut s, l);
    let potato = ITEMS.named("potato").unwrap();
    use_on(&mut s, l, "flint hoe", cell);
    use_on(&mut s, l, "potato", cell);
    let at = up(cell);
    assert!(farm::crop_of(s.world.block(at)).is_some());
    s.world.set_block(Block { pos: at.pos + glam::IVec3::X, ..at }, BLOCKS.id("stone"));
    let before = found(&s, potato);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(cell), material: AIR, put: None });
    s.tick();
    assert_eq!((s.world.block(at), found(&s, potato)), (AIR, before + 1), "knocked off as its seed");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Review: a hoe does not till under a pick-up lying there (it would be lost); nothing wears.
#[test]
fn a_hoe_does_not_till_under_a_pick_up() {
    // (the old noise land lays nothing: the baked map, as the take's tests have it)
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    let (l, sv) = engine::net::local();
    tx.send(sv).unwrap();
    s.tick();
    let l = &l;
    let b = &s.world.bodies[0];
    let (f, si, sj) = b.locate(b.spawn);
    let (f, si, sj) = (f as u8, si as i32, sj as i32);
    let mut any = 0;
    let at = (-80..=80)
        .flat_map(|a| (-80..=80).map(move |c| (si + a, sj + c)))
        .find_map(|(i, j)| {
            let tile = b.tile(f, 0, i.div_euclid(engine::world::CS), j.div_euclid(engine::world::CS));
            let (z, _, _) = engine::clutter::ground(b, &tile, f, i, j)?;
            let at = Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z) };
            engine::clutter::pickup_at(&s.world, at, s.world.time)?;
            any += 1;
            farm::tillable(s.world.block(Block { pos: at.pos - glam::IVec3::Z, ..at })).then_some(at)
        });
    let at = at.unwrap_or_else(|| panic!("a pick-up on grass or dirt ({any} pick-ups on other ground)"));
    let d = b.dir(at.face as usize, at.pos.x as f64 + 0.5, at.pos.y as f64 + 0.5);
    let pos = s.world.block_centre(at) + d * 1.5 + d.any_orthonormal_vector() * 1.5;
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    let ground = Block { pos: at.pos - glam::IVec3::Z, ..at };
    let was = s.world.block(ground);
    let k = use_on(&mut s, l, "flint hoe", ground);
    assert_eq!((s.world.block(ground), s.clients[0].slots[k].unwrap().payload), (was, 0), "not tilled, not worn");
    assert!(engine::clutter::pickup_at(&s.world, at, s.world.time).is_some(), "it still lies there");
}
