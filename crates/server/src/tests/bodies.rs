//! Players and rigid bodies (ADR 0226; bugs/2026-11-26_14-51-04: a player fell through a body and could neither
//! break it nor build on it).
use super::*;

/// A 3 x 3 x 3 stone build resting on the open ground under `pole` (asleep): its id and that ground.
fn build(s: &mut Server, pole: DVec3) -> (u32, DVec3) {
    let up = phys::up(&s.world, pole);
    let ground = phys::open_ground(&s.world, pole).expect("land");
    let at = ground + up * 1.5;
    let (turn, _) = engine::rigid::cell_turn(&s.world, s.world.block_at(at));
    let id = s.world.rigid.spawn(glam::IVec3::splat(3), vec![BLOCKS.id("stone"); 27], at, turn, false);
    for _ in 0..100 {
        s.tick();
    }
    assert!(s.world.rigid.get(id).is_some_and(|b| b.asleep), "the build rests");
    (id, ground)
}

/// Lava bombs (bugs/2026-11-26_14-53-31): an eruption throws glowing bombs as bodies; they arc under gravity, cool to
/// scoria and land as blocks (a hot one as a lava splash); none is left flying, and few fly at once.
#[test]
fn an_eruption_throws_lava_bombs_that_land_as_blocks() {
    let (tx, rx) = channel();
    let mut s = Server::baked(768, engine::bodies::moon_columns(768), 2, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::Chat("/erupt".into()));
    let (bomb, scoria) = (BLOCKS.id("lava bomb"), BLOCKS.id("scoria"));
    let is_bomb = |b: &engine::rigid::Rigid| b.cells.iter().all(|&m| m == bomb || m == scoria);
    let mut born: std::collections::BTreeMap<u32, DVec3> = Default::default();
    let (mut far, mut peak, mut glowed, mut splashed) = (0.0f64, 0, false, 0);
    let mut hot_before: Vec<u32> = Vec::new();
    // (the tick's time with bombs flying and without, for docs/perf-debt.md)
    let (mut with, mut without) = (Vec::new(), Vec::new());
    for _ in 0..150 * TICK_HZ as usize {
        let poured = s.world.water.erupted;
        let t0 = std::time::Instant::now();
        s.tick();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        if s.world.rigid.list.iter().any(&is_bomb) { with.push(ms) } else { without.push(ms) }
        drain(&l);
        // a hot bomb gone in a tick is a splash (or the pour of that second, which is far more than a cubic metre)
        let gone = hot_before.iter().filter(|id| s.world.rigid.get(**id).is_none()).count();
        if gone > 0 && s.world.water.erupted - poured == gone as i64 * engine::liquid::U {
            splashed += gone;
        }
        hot_before = s.world.rigid.list.iter().filter(|b| b.cells.contains(&bomb)).map(|b| b.id).collect();
        let flying: Vec<_> = s.world.rigid.list.iter().filter(|b| is_bomb(b)).collect();
        peak = peak.max(flying.len());
        for b in flying {
            glowed |= b.cells.contains(&bomb);
            let p0 = *born.entry(b.id).or_insert(b.pos);
            far = far.max((b.pos - p0).length());
        }
    }
    let laid = s.world.edits.values().flat_map(|m| m.values()).filter(|&&m| m == scoria).count();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let max = |v: &[f64]| v.iter().copied().fold(0.0, f64::max);
    eprintln!("{} bombs, {peak} at once, flew {far:.0} m at most, {laid} scoria laid, {splashed} splashed; tick {:.3} ms mean, {:.2} max over {} ticks with bombs, {:.3} / {:.2} over {} without", born.len(), mean(&with), max(&with), with.len(), mean(&without), max(&without), without.len());
    assert!(born.len() >= 10 && glowed, "bombs thrown: {}", born.len());
    assert!(far > 20.0, "they fly: {far}");
    assert!(peak <= crate::commands::MAX_BOMBS, "few at once: {peak}");
    assert!(s.world.rigid.list.iter().all(|b| !is_bomb(b)), "every bomb landed");
    assert!(laid >= born.len() / 3, "laid as blocks: {laid} of {}", born.len());
    assert!(splashed >= 1, "a short one lands hot and splashes: {splashed}");
}

/// The cost of lava bombs alone (docs/perf-debt.md): `MAX_BOMBS` thrown from the crater with no eruption (no lava
/// pouring), the server's tick timed while they fly and land, against the same server's ticks before.
#[test]
#[ignore]
fn bomb_cost() {
    let (tx, rx) = channel();
    let mut s = Server::baked(768, engine::bodies::moon_columns(768), 2, rx);
    drop(tx);
    let time = |s: &mut Server, n: usize| {
        let v: Vec<f64> = (0..n).map(|_| { let t0 = std::time::Instant::now(); s.tick(); t0.elapsed().as_secs_f64() * 1000.0 }).collect();
        (v.iter().sum::<f64>() / n as f64, v.iter().copied().fold(0.0, f64::max))
    };
    let k = (0..s.world.bodies[0].craters().len()).find(|&k| s.world.bomb_from(k).is_some()).expect("a live volcano");
    let quiet = time(&mut s, 5 * TICK_HZ as usize);
    // (thrown as an eruption throws them, `BOMBS` a second, until `MAX_BOMBS`)
    let mut flying = Vec::new();
    for n in 0..12u64 {
        if n < crate::commands::MAX_BOMBS as u64 / engine::world::BOMBS as u64 {
            for t in s.world.bombs(k, n) {
                s.throw_body(&t);
            }
        }
        flying.push(time(&mut s, TICK_HZ as usize));
    }
    let (mean, max) = (flying.iter().map(|f| f.0).sum::<f64>() / flying.len() as f64, flying.iter().map(|f| f.1).fold(0.0, f64::max));
    let left = |s: &Server| (s.world.rigid.list.len(), s.world.rigid.awake());
    let at12 = left(&s);
    let mut settled = 12.0;
    while s.world.rigid.awake() > 0 && settled < 120.0 {
        time(&mut s, TICK_HZ as usize);
        settled += 1.0;
    }
    eprintln!("bodies (all, awake) at 12 s {at12:?}, at {settled} s {:?}; awake ones: {:?}", left(&s), s.world.rigid.list.iter().filter(|b| !b.asleep).map(|b| (b.cells.clone(), b.v.length())).collect::<Vec<_>>());
    eprintln!("tick {:.3} ms mean, {:.2} max quiet; {mean:.3} / {max:.2} with {} bombs thrown over 6 s, flying and landing; each second's mean {:?}", quiet.0, quiet.1, crate::commands::MAX_BOMBS, flying.iter().map(|f| (f.0 * 100.0).round() / 100.0).collect::<Vec<_>>());
}

/// A player dropped over a body lands on its top, 3 m over the ground, and stands there.
#[test]
fn a_player_lands_on_a_body() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    let (_, ground) = build(&mut s, pole);
    let up = phys::up(&s.world, pole);
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    l.send(ToServer::Move { pos: (ground + up * 8.0).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    l.send(ToServer::Input(Input { fwd: t.as_vec3().to_array(), ..Default::default() }));
    wait(&mut s, 3.0);
    let h = (s.clients[0].phys.pos - ground).dot(up);
    assert!((h - 3.0).abs() < 0.3, "on the body's top: {h} m over the ground");
    assert!(s.clients[0].phys.on_ground, "standing");
}

/// A body's block is broken and one placed on it (`ToServer::Body`), aimed at as the client aims (`Bodies::aim`):
/// not where a player stands, the box growing to hold it, every other block staying where it is; survival pays.
#[test]
fn a_body_is_broken_and_built_on() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    let (id, ground) = build(&mut s, pole);
    let up = phys::up(&s.world, pole);
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    let top = ground + up * 3.0;
    l.send(ToServer::Move { pos: top.to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    l.send(ToServer::Chat("/playmode creative".into()));
    s.tick();
    drain(l);
    let (hit_id, _, hit, before) = s.world.rigid.aim(top + up * 1.6, -up, 6.0).expect("the body under the eye");
    assert_eq!(hit_id, id);
    let corner = s.world.rigid.get(id).unwrap().to_world(glam::DVec3::ZERO);
    let body = |msg: u32, at: glam::IVec3, m: u16| ToServer::Body { seq: msg, id, at: at.to_array(), material: m };
    // the cell over its top is where the player stands: refused; the top's block breaks
    let stone = BLOCKS.id("stone");
    // and under its bottom is the ground: refused too (the review: the solver would throw it out)
    let under = hit - (before - hit) * 3;
    l.send(body(1, before, stone));
    l.send(body(7, under, stone));
    l.send(body(2, hit, AIR));
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 1, ok: false }) && got.contains(&ToClient::Done { seq: 7, ok: false }) && got.contains(&ToClient::Done { seq: 2, ok: true }), "{got:?}");
    let b = s.world.rigid.get(id).unwrap();
    assert_eq!((b.cell(hit), b.cells.iter().filter(|&&m| m == stone).count()), (AIR, 26));
    assert!(got.contains(&ToClient::Cells(vec![(id, hit.to_array(), AIR)])), "told the one cell: {got:?}");
    // away from it, a block over a top block beside the broken one: the box grows, the rest stays put
    let side = [glam::IVec3::X, glam::IVec3::Y, glam::IVec3::Z].into_iter().find(|a| a.dot(before - hit) == 0).unwrap();
    let before = before + side;
    l.send(ToServer::Move { pos: (ground + t * 5.0).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    l.send(body(3, before, stone));
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 3, ok: true }));
    let b = s.world.rigid.get(id).unwrap();
    let low = before.min(glam::IVec3::ZERO);
    assert!(b.dims.cmpgt(glam::IVec3::splat(3)).any() && b.cells.iter().filter(|&&m| m == stone).count() == 27);
    assert!((b.to_world(-low.as_dvec3()) - corner).length() < 0.01, "the old corner stays (it woke and settled a hair): {} m", (b.to_world(-low.as_dvec3()) - corner).length());
    // survival: a place it cannot pay is refused, one it can takes the block; bare hands break stone into nothing
    l.send(ToServer::Chat("/playmode survival".into()));
    let up_cell = before + (before - side - hit);
    l.send(body(4, up_cell, stone));
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 4, ok: false }));
    l.send(ToServer::Chat("/give stone 1".into()));
    l.send(body(5, up_cell, stone));
    l.send(body(6, before, AIR));
    s.tick();
    let got = drain(l);
    assert!(got.contains(&ToClient::Done { seq: 5, ok: true }) && got.contains(&ToClient::Done { seq: 6, ok: false }), "begun: {got:?}");
    wait(&mut s, engine::edit::block_time(BLOCKS.get(stone).unwrap(), None));
    l.send(body(8, before, AIR));
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 8, ok: true }), "broken once held");
    assert_eq!(items::count(&s.clients[0].slots, stone), 0);
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A body of 3 x 3 x 3 `m` at rest on land, the player 4 m from it: its id, the ground under it, up there.
fn beside_a_body(s: &mut Server, l: &Link<ToServer, ToClient>, m: u16) -> (u32, DVec3, DVec3) {
    let (pole, _) = on_land(s);
    let up = phys::up(&s.world, pole);
    let ground = phys::open_ground(&s.world, pole).expect("land");
    let at = ground + up * 1.5;
    let (turn, _) = engine::rigid::cell_turn(&s.world, s.world.block_at(at));
    let id = s.world.rigid.spawn(glam::IVec3::splat(3), vec![m; 27], at, turn, false);
    for _ in 0..100 {
        s.tick();
    }
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    l.send(ToServer::Move { pos: (ground + t * 4.0).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    s.tick();
    (id, ground, up)
}

/// A survival break of a body's block takes the block's dig time (`edit::block_time`): the first `Body` starts it,
/// one sent again before its time is refused, one after it breaks the block; loose dirt goes into the slots.
#[test]
fn a_survival_break_of_a_body_takes_its_dig_time() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = BLOCKS.id("dirt");
    let (id, ground, up) = beside_a_body(&mut s, l, dirt);
    let (_, _, hit, _) = s.world.rigid.aim(ground + up * 6.0, -up, 8.0).expect("the body");
    let need = engine::edit::block_time(BLOCKS.get(dirt).unwrap(), None) as f64;
    assert!(need > 0.3, "dirt takes a while by hand: {need} s");
    let body = |seq| ToServer::Body { seq, id, at: hit.to_array(), material: AIR };
    l.send(body(1));
    s.tick();
    l.send(body(2));
    s.tick();
    wait(&mut s, need as f32);
    l.send(body(3));
    s.tick();
    let got = drain(l);
    let done: Vec<(u32, bool)> = got.iter().filter_map(|m| if let ToClient::Done { seq, ok } = m { Some((*seq, *ok)) } else { None }).collect();
    assert_eq!(done, [(1, false), (2, false), (3, true)], "started, too soon, broken");
    assert_eq!((s.world.rigid.get(id).unwrap().cell(hit), items::count(&s.clients[0].slots, dirt)), (AIR, 1));
}

/// The review of bugs/2026-11-30_20-32-19: coal broken out of a body gives its two lumps, as coal dug in the ground.
#[test]
fn coal_broken_out_of_a_body_gives_lumps() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let coal = BLOCKS.id("coal");
    let (id, ground, up) = beside_a_body(&mut s, l, coal);
    let (_, _, hit, _) = s.world.rigid.aim(ground + up * 6.0, -up, 8.0).expect("the body");
    let body = |seq| ToServer::Body { seq, id, at: hit.to_array(), material: AIR };
    l.send(body(1));
    s.tick();
    wait(&mut s, engine::edit::block_time(BLOCKS.get(coal).unwrap(), None));
    l.send(body(2));
    s.tick();
    assert!(drain(l).contains(&ToClient::Done { seq: 2, ok: true }));
    let lump = engine::items::ITEMS.named("coal lump").unwrap();
    assert_eq!((items::count(&s.clients[0].slots, lump), items::count(&s.clients[0].slots, coal)), (2, 0));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Coal broken out of a body with room for one of its two lumps is refused and gives nothing: it kept the lump and the
/// block, to be broken again for another.
#[test]
fn coal_from_a_body_with_no_room_for_all_of_it_gives_nothing() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let coal = BLOCKS.id("coal");
    let (id, ground, up) = beside_a_body(&mut s, l, coal);
    let (_, _, hit, _) = s.world.rigid.aim(ground + up * 6.0, -up, 8.0).expect("the body");
    let lump = ITEMS.named("coal lump").unwrap();
    // every slot full of lumps but one short of a single lump
    let full = ITEMS.stack(lump);
    let at: Vec<usize> = items::usable(&s.clients[0].slots).collect();
    for &k in &at {
        s.clients[0].slots[k] = Some(items::Stack::new(lump, full));
    }
    s.clients[0].slots[at[0]] = Some(items::Stack::new(lump, full - 1));
    let had = items::count(&s.clients[0].slots, lump);
    *s.item_made.entry(lump).or_default() += had as i64;
    for seq in [1, 2] {
        l.send(ToServer::Body { seq, id, at: hit.to_array(), material: AIR });
        s.tick();
        wait(&mut s, engine::edit::block_time(BLOCKS.get(coal).unwrap(), None));
    }
    assert_eq!((s.world.rigid.get(id).unwrap().cell(hit), items::count(&s.clients[0].slots, lump)), (coal, had));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// Lane C: a tool wears a use on a body's block as on the ground's (ADR 0047): a flint shovel that breaks a
/// dirt cell has one use less; its last use leaves the twig and the ledger books the shovel worn away.
#[test]
fn a_tool_wears_breaking_a_body() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let dirt = BLOCKS.id("dirt");
    let (id, ground, up) = beside_a_body(&mut s, l, dirt);
    let shovel = ITEMS.named("flint shovel").unwrap();
    let hand = s.clients[0].hand as usize;
    *s.item_made.entry(shovel).or_default() += 1;
    s.clients[0].slots[hand] = Some(items::Stack::new(shovel, 1));
    let need = engine::edit::block_time(BLOCKS.get(dirt).unwrap(), s.clients[0].tool()) as f32;
    let mut seq = 0;
    let mut brk = |s: &mut Server| {
        let (_, _, hit, _) = s.world.rigid.aim(ground + up * 6.0, -up, 8.0).expect("the body");
        for _ in 0..2 {
            seq += 1;
            l.send(ToServer::Body { seq, id, at: hit.to_array(), material: AIR });
            s.tick();
            wait(s, need + 0.1);
        }
        s.world.rigid.get(id).unwrap().cell(hit) == AIR
    };
    assert!(brk(&mut s));
    let uses = items::left(s.clients[0].slots[hand]).expect("a tool");
    assert_eq!(uses + 1, items::tool(s.clients[0].slots[hand]).unwrap().uses, "one use worn");
    let all = items::tool(s.clients[0].slots[hand]).unwrap().uses;
    s.clients[0].slots[hand].as_mut().unwrap().payload = all as u64 - 1; // (every use but the last had)
    assert_eq!(items::left(s.clients[0].slots[hand]), Some(1));
    assert!(brk(&mut s));
    assert_eq!(s.clients[0].slots[hand].map(|st| st.item), ITEMS.named("twig"), "worn away, the twig left");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}

/// A body falls on the world's clock: a block let go falls g t^2 / 2 in the tick's time, not a third of the time.
#[test]
fn a_body_falls_in_the_world_s_time() {
    let (mut s, _links) = server_with(1);
    let (pole, _) = on_land(&s);
    let at = pole + phys::up(&s.world, pole) * 40.0;
    let id = s.world.rigid.spawn(glam::IVec3::ONE, vec![BLOCKS.id("stone")], at, glam::DQuat::IDENTITY, false);
    let g = s.world.gravity(at).length();
    wait(&mut s, 1.0);
    let fell = (s.world.rigid.get(id).unwrap().pos - at).length();
    assert!((fell - 0.5 * g).abs() < 0.05 * g, "fell {fell} m in a second at {g} m/s2");
}

/// A moving body carries a player standing on it and pushes one in its way (the player steps before the bodies do,
/// so it is moved by the body's own motion at its feet): the rider keeps its place on the body.
#[test]
fn a_moving_body_carries_its_rider() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    let (id, ground) = build(&mut s, pole);
    let up = phys::up(&s.world, pole);
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    l.send(ToServer::Move { pos: (ground + up * 3.0).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    l.send(ToServer::Input(Input { fwd: t.as_vec3().to_array(), ..Default::default() }));
    wait(&mut s, 0.5);
    let on = |s: &Server| s.world.rigid.get(id).unwrap().to_local(s.clients[0].phys.pos);
    let start = on(&s);
    let was = s.world.rigid.get(id).unwrap().pos;
    // shoved along the ground, turning: it slides and slows on its own friction
    let b = s.world.rigid.list.iter_mut().find(|b| b.id == id).unwrap();
    (b.v, b.w, b.asleep) = (t * 4.0, up * 0.5, false);
    // (a third of a second: it then stands tipped on a ledge of the ground 0.37 m on, and rocks back off it faster than
    // the rider falls, which shifts under its feet)
    wait(&mut s, 0.35);
    let moved = (s.world.rigid.get(id).unwrap().pos - was).length();
    assert!(moved > 0.2, "the body moved {moved} m");
    let off = (on(&s) - start).length();
    assert!(off < 0.1, "the rider kept its place on it: {off} m off (the body moved {moved} m)");
    assert!(!phys::in_a_body(&s.world, s.clients[0].phys.pos));
    // it rocks to rest with the rider still on top, never in it
    wait(&mut s, 1.5);
    assert!(s.world.rigid.get(id).unwrap().asleep, "the body rests");
    assert!((on(&s) - start).length() < 0.5 && !phys::in_a_body(&s.world, s.clients[0].phys.pos), "{} m off", (on(&s) - start).length());
}

/// bugs/2026-12-23_13-59-54: things thrown at a player or falling on one do not carry them about: a small push on at the most.
#[test]
fn a_thrown_stack_hardly_moves_the_player_it_hits() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    links[0].send(ToServer::Move { pos: (pole + up * 0.5).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    links[0].send(ToServer::Input(Input { fwd: t.as_vec3().to_array(), ..Default::default() }));
    wait(&mut s, 1.0);
    let was = s.clients[0].phys.pos;
    for k in 0..6 {
        let l = engine::rigid::Loose { stack: Stack::new(BLOCKS.id("stone"), 1), size: DVec3::splat(0.3), kg: 5.0, wait: (0, u64::MAX), mark: 0 };
        s.world.rigid.spawn_loose(l, was + up * (0.4 + 0.2 * k as f64) - t * 0.8, glam::DQuat::IDENTITY, t * 6.0, DVec3::ZERO);
    }
    let mut pushed = false;
    for _ in 0..20 {
        wait(&mut s, 0.05);
        pushed |= s.clients[0].phys.push != DVec3::ZERO;
    }
    let off = s.clients[0].phys.pos.distance(was);
    assert!(pushed && off < 0.3, "{off} m off, pushed: {pushed}");
}

/// Bug hunt S14: water a scar boils on Terra comes off her open sea's account; on any other body it does not (the
/// sea's account is Terra's alone, `atmos::totals`), and the water ledger holds either way.
#[test]
fn a_scars_boiled_water_leaves_only_its_own_bodys_sea() {
    let (mut s, _l) = server_with(0);
    let (sea0, ledger0) = (s.world.water.sea_extra, s.water_ledger());
    s.book_boiled(1, 100);
    assert_eq!((s.world.water.sea_extra, s.water_ledger()), (sea0, ledger0), "Luna's steam is not Terra's sea");
    s.book_boiled(0, 100);
    assert_eq!((s.world.water.sea_extra, s.water_ledger()), (sea0 - 100, ledger0), "Terra's is");
}

/// A boulder somebody puts a cockpit on is still held by the ground; dug at, it wakes.
#[test]
fn a_cockpit_on_a_loose_body_keeps_it_on_the_ground() {
    let (mut s, _links) = server_with(1);
    let (pole, _) = on_land(&s);
    let (id, ground) = build(&mut s, pole);
    let up = phys::up(&s.world, pole);
    let b = s.world.rigid.get(id).unwrap();
    let (low, top) = (b.to_world(DVec3::splat(1.5)), b.dims.z);
    assert!(s.world.rigid.set_cell(id, glam::IVec3::new(1, 1, top), BLOCKS.id("cockpit")));
    for _ in 0..60 {
        s.tick();
    }
    let b = s.world.rigid.get(id).unwrap();
    assert!((b.pos - ground).dot(up) > 0.5 && b.pos.distance(low) < 3.0, "{} m over the ground", (b.pos - ground).dot(up));
    s.world.rigid.get_mut(id).unwrap().asleep = true;
    s.world.rigid.set_cell(id, glam::IVec3::ZERO, AIR);
    assert!(!s.world.rigid.get(id).unwrap().asleep);
}
