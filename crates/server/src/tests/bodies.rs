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

/// Lava bombs (bugs/2026-11-26_14-53-31): an eruption throws glowing bombs from its crater as bodies; they fly on
/// arcs under the planet's gravity, cool to scoria as they go and land as blocks (a hot one as a splash of lava);
/// none is left flying, and few fly at once.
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
        if s.world.rigid.list.iter().any(|b| is_bomb(b)) { with.push(ms) } else { without.push(ms) }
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
    assert!(got.iter().any(|m| matches!(m, ToClient::Rigid { full, .. } if full.iter().any(|f| f.id == id && f.cells == b.cells))), "told whole again");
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

/// A survival break of a body's block takes the block's dig time (`edit::block_time`): the first `Body` starts it,
/// one sent again before its time is refused, one after it breaks the block; loose dirt goes into the slots.
#[test]
fn a_survival_break_of_a_body_takes_its_dig_time() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let ground = phys::open_ground(&s.world, pole).expect("land");
    let at = ground + up * 1.5;
    let (turn, _) = engine::rigid::cell_turn(&s.world, s.world.block_at(at));
    let dirt = BLOCKS.id("dirt");
    let id = s.world.rigid.spawn(glam::IVec3::splat(3), vec![dirt; 27], at, turn, false);
    for _ in 0..100 {
        s.tick();
    }
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    l.send(ToServer::Move { pos: (ground + t * 4.0).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    s.tick();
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
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let ground = phys::open_ground(&s.world, pole).expect("land");
    let at = ground + up * 1.5;
    let (turn, _) = engine::rigid::cell_turn(&s.world, s.world.block_at(at));
    let coal = BLOCKS.id("coal");
    let id = s.world.rigid.spawn(glam::IVec3::splat(3), vec![coal; 27], at, turn, false);
    for _ in 0..100 {
        s.tick();
    }
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    l.send(ToServer::Move { pos: (ground + t * 4.0).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    s.tick();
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

/// Lane C: a tool wears a use on a body's block as on the ground's (ADR 0047): a flint shovel that breaks a
/// dirt cell has one use less; its last use leaves the stick and the ledger books the shovel worn away.
#[test]
fn a_tool_wears_breaking_a_body() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let ground = phys::open_ground(&s.world, pole).expect("land");
    let at = ground + up * 1.5;
    let (turn, _) = engine::rigid::cell_turn(&s.world, s.world.block_at(at));
    let dirt = BLOCKS.id("dirt");
    let id = s.world.rigid.spawn(glam::IVec3::splat(3), vec![dirt; 27], at, turn, false);
    for _ in 0..100 {
        s.tick();
    }
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    l.send(ToServer::Move { pos: (ground + t * 4.0).to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    s.tick();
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
    assert_eq!(s.clients[0].slots[hand].map(|st| st.item), ITEMS.named("stick"), "worn away, the stick left");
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

/// /fragment (ADR 0357): a creative player's makes a moon of the body it stands on, every client is told it, one that
/// joins later has it in its welcome, and a save keeps it (version 23): the server that carries on from it has it
/// again, the same body to the bit.
#[test]
fn a_fragment_is_told_to_everyone_welcomed_and_saved() {
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, 1, rx);
    let join = || {
        let (c, sv) = local();
        tx.send(sv).unwrap();
        c
    };
    let links = [join(), join()];
    s.tick();
    let n = s.world.bodies.len();
    links[0].send(ToServer::Chat("/fragment".into()));
    s.tick();
    assert_eq!(s.world.bodies.len(), n, "survival's is refused");
    links[0].send(ToServer::Creative(true));
    links[0].send(ToServer::Chat("/fragment 16".into()));
    s.tick();
    s.tick();
    let f = engine::bodies::Fragment { name: "Terra fragment 1".into(), from: 0, size: 16.0, orbit: (3.0, 0.0), cut: None };
    assert_eq!((s.world.bodies.len(), &s.world.fragments), (n + 1, &vec![f.clone()]));
    for l in &links {
        assert!(drain(l).contains(&ToClient::Fragment(f.clone())), "every client is told");
    }
    let later = join();
    s.tick();
    let (bodies, fragments, gen) = drain(&later).into_iter().find_map(|m| if let ToClient::Welcome { bodies, fragments, gen, .. } = m { Some((bodies, fragments, gen)) } else { None }).unwrap();
    assert_eq!((bodies.len(), &fragments), (n + 1, &vec![f.clone()]));
    assert!(engine::bodies::known_bodies(bodies.len(), gen, fragments.len()).is_ok());
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!((save.version, save.bodies.len(), &save.fragments), (crate::save::VERSION, n + 1, &vec![f]));
    let back = Server::from_save(save, channel().1);
    let (a, b) = (&s.world.bodies[n], &back.world.bodies[n]);
    assert_eq!((&b.name, b.n, b.centre, b.orbit.to_bits(), b.period.to_bits()), (&a.name, a.n, a.centre, a.orbit.to_bits(), a.period.to_bits()));
    assert_eq!((&back.world.rows, back.world.pose(n, 1234.5)), (&s.world.rows, s.world.pose(n, 1234.5)));
}

/// A fragment moves by live gravity on the server (ADR 0358): every client is told its free state once a second and
/// one that joins right after its welcome, a client stepping it on its own stays with the server's over a second, a
/// save keeps the state (version 24) and one without states (a 23's) starts it on its circle at its time, and /goto
/// knows it by name.
#[test]
fn a_free_fragment_moves_is_told_saved_and_gone_to() {
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, 1, rx);
    let join = || {
        let (c, sv) = local();
        tx.send(sv).unwrap();
        c
    };
    let link = join();
    s.tick();
    let n = s.world.bodies.len();
    link.send(ToServer::Creative(true));
    link.send(ToServer::Chat("/fragment 16".into()));
    s.tick();
    s.tick();
    assert!(s.world.free[n].is_some_and(|f| f.t == s.world.time), "it moves on the server's clock");
    let start = s.world.pose(n, s.world.time).centre;
    drain(&link);
    let told = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Free(v) = m { Some(v) } else { None }).last();
    let mut got = None;
    for _ in 0..TICK_HZ as usize {
        s.tick();
        got = got.or(told(&link));
    }
    let v = got.expect("told once a second");
    assert!(v.iter().any(|(i, _)| *i as usize == n));
    assert!((s.world.pose(n, s.world.time).centre - start).length() > 1.0, "it moved");
    // a client of the state told, stepping on its own a second of frames, stays with the server's
    let mut c = s.world.fresh();
    c.time = s.world.time;
    c.set_free(s.world.free_states());
    for _ in 0..TICK_HZ as usize {
        s.tick();
    }
    for _ in 0..60 {
        c.time += 1.0 / 60.0;
        let t = c.time;
        c.free_to(t);
    }
    let off = (c.pose(n, s.world.time).centre - s.world.pose(n, s.world.time).centre).length();
    assert!(off < 3.0, "the client's fragment {off:.2} m off the server's");
    let later = join();
    s.tick();
    let msgs = drain(&later);
    let w = msgs.iter().position(|m| matches!(m, ToClient::Welcome { .. })).unwrap();
    assert!(msgs[w..].iter().any(|m| matches!(m, ToClient::Free(_))), "a joining client is told");
    // saved and carried on (24)
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!(save.free, s.world.free_states());
    let back = Server::from_save(save.clone(), channel().1);
    assert_eq!(back.world.free[n], s.world.free[n]);
    // a save with the free state of a body it has not, or not finite, is refused, not a panic
    let (i0, f0) = save.free[0];
    for bad in [(99, f0), (i0, engine::bodies::Free { p: glam::DVec3::NAN, ..f0 })] {
        let e = Save::from_bytes(&Save { free: vec![bad], ..save.clone() }.to_bytes()).err().expect("refused");
        assert!(e.contains("free state"), "{e}");
    }
    // one without the states starts on its circle at its time
    let old = Server::from_save(Save { version: 23, free: Vec::new(), ..save }, channel().1);
    let (w, f) = (&old.world, &old.world.bodies[n]);
    let circle = w.sky.circle(w.pose(0, w.time).centre, f.orbit, f.period, w.time);
    assert!(w.free[n].is_some_and(|s| s.t == w.time) && (w.pose(n, w.time).centre - circle.centre).length() < 1e-3);
    // /goto by its name
    link.send(ToServer::Chat("/goto Terra fragment 1".into()));
    s.tick();
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), n, "{:?}", drain(&link).into_iter().filter(|m| matches!(m, ToClient::Chat(_))).collect::<Vec<_>>());
}

/// ADR 0340 4b: the destroyer struck past Terra's binding energy breaks it in one tick: the cap out, Terra lighter, its
/// pieces fragments flying off, one standing in a piece's cell riding that piece, every client told, and a save keeps
/// it all.
#[test]
fn the_destroyer_breaks_terra_and_one_on_a_piece_rides_it() {
    let (tx, rx) = channel();
    let mut s = Server::new(768, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    s.tick();
    let (hit, m) = destroyer_at_spawn(&s);
    // the cells the strike will cut, to stand the player in one of its pieces
    let (strike, dir) = m.strike(&s.world, hit);
    let site = s.world.block_centre(hit) - s.world.bodies[0].centre;
    let plan = s.world.plan_break(0, site, &strike, dir, s.break_seed(), engine::world::PER_BREAK).expect("it breaks");
    let q = plan.pieces[0].0.cut.as_ref().unwrap().t.inverse().translation;
    let (n0, m0) = (s.world.bodies.len(), s.world.mass(0));
    drain(&c);
    let mut changed = Vec::new();
    let t0 = std::time::Instant::now();
    s.meteor_contact(hit, hit, m, None, None, &mut changed);
    eprintln!("the strike's tick part: {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0);
    assert_eq!(s.world.bodies.len(), n0, "the break planned on a worker, not in the tick");
    let at = s.breaking.as_ref().expect("a break on its way").tick;
    while s.tick < at {
        s.tick();
    }
    // one standing in a piece's cell as it breaks
    s.clients[0].phys.pos = s.world.bodies[0].centre + q;
    s.clients[0].phys.vel = DVec3::ZERO;
    let t0 = std::time::Instant::now();
    s.tick();
    let tick_ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!("the break of {} pieces: its tick {tick_ms:.0} ms, the applying {:.1} ms", plan.pieces.len(), s.last_break_ms);
    // (a debug build: the play build's applying is a few ms)
    assert!(s.last_break_ms < 250.0, "the applying took {:.0} ms", s.last_break_ms);
    assert!(s.breaking.is_none());
    assert_eq!(s.world.bodies.len(), n0 + plan.pieces.len(), "every piece a body");
    assert!(s.world.mass(0) < m0, "Terra lost the mass that flew off");
    assert_eq!(s.world.bodies[0].removed().len(), 1);
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), n0, "the player rides its piece");
    let told = drain(&c);
    let sent = told.iter().find_map(|m| if let ToClient::Shatter(p) = m { Some(p.clone()) } else { None }).expect("every client told");
    assert_eq!(sent.pieces.iter().map(|p| p.0.cut.as_ref().map(|c| c.cell.clone())).collect::<Vec<_>>(), plan.pieces.iter().map(|p| p.0.cut.as_ref().map(|c| c.cell.clone())).collect::<Vec<_>>(), "the cells foreseen");
    assert_eq!(sent.t, s.world.time, "planned for the tick it lands on");
    // the piece flies and the player with it
    for _ in 0..20 {
        s.tick();
    }
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), n0);
    // a save keeps the break
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.bodies.len(), s.world.bodies.len());
    assert_eq!(back.world.bodies[0].removed(), s.world.bodies[0].removed());
    assert_eq!(back.world.free_states(), s.world.free_states());
    assert_eq!(back.world.fragments, s.world.fragments);
    // and a client joining after it is sent the cells
    let (late, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    assert!(drain(&late).iter().any(|m| matches!(m, ToClient::Removed(v) if v.len() == 1)));
}

/// The destroyer aimed at the spawn of `s`'s home: the block it strikes and the meteoroid.
fn destroyer_at_spawn(s: &Server) -> (Block, engine::impact::Meteoroid) {
    let r = s.world.bodies[0].radius;
    let d = s.world.bodies[0].spawn;
    let (hit, _) = engine::edit::aim(&s.world, s.world.bodies[0].centre + d * (r + 300.0), -d, 600.0).expect("ground");
    let up = (s.world.block_centre(hit) - s.world.bodies[0].centre).normalize();
    let st = engine::impact::destroyer(r);
    (hit, engine::impact::Meteoroid { p: s.world.block_centre(hit) + up * 5.0, v: -up * st.speed, size: st.size })
}

/// A break lands at its tick however long its worker takes (ADR 0362): two runs of the same strike, one whose tick
/// waits for the worker and one whose worker was long done, give the same bodies, as a replay must.
#[test]
fn a_break_is_the_same_whenever_its_worker_finishes() {
    let run = |wait_first: bool| {
        let mut s = Server::new(768, 32, 1, channel().1);
        s.tick();
        let (hit, m) = destroyer_at_spawn(&s);
        s.meteor_contact(hit, hit, m, None, None, &mut Vec::new());
        let at = s.breaking.as_ref().unwrap().tick;
        if wait_first {
            assert!(s.breaking.as_ref().unwrap().plan().is_some());
        }
        // (the other run's first tick after the strike may find the worker busy: it does not wait before `at`)
        while s.tick <= at + 5 {
            s.tick();
        }
        (s.world.fragments.clone(), s.world.free_states(), s.world.mass(0), s.world.bodies.len())
    };
    let (a, b) = (run(true), run(false));
    assert!(a.0.len() > 1);
    assert_eq!(a, b);
}

/// The destroyer struck at the spawn of a fresh server: the server, its break on the way.
fn struck() -> Server {
    let mut s = Server::new(768, 32, 1, channel().1);
    s.tick();
    let (hit, m) = destroyer_at_spawn(&s);
    s.meteor_contact(hit, hit, m, None, None, &mut Vec::new());
    assert!(s.breaking.is_some());
    s
}

/// A break under a warp or a clock set lands at the world time it was planned for (the review of 0a4f21d6: the warp
/// moved the clock past it, so the body broke as it stood seconds before).
#[test]
fn a_break_under_a_warp_lands_at_its_time() {
    let (tx, rx) = channel();
    let mut s = Server::new(768, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    s.tick();
    let (hit, m) = destroyer_at_spawn(&s);
    s.meteor_contact(hit, hit, m, None, None, &mut Vec::new());
    s.warp = 10;
    c.send(ToServer::Chat("/time add 600".into()));
    let t0 = s.world.time;
    while s.breaking.is_some() {
        s.tick();
    }
    let born = s.world.fragments.last().and_then(|f| f.cut.as_ref()).expect("it broke").born;
    assert_eq!(born, s.world.time, "planned for {born}, broke at {}", s.world.time);
    assert!(s.world.time < t0 + 600.0, "the clock set while the break came");
}

/// A fragment made while a break comes does not share a piece's name (the review of 0a4f21d6: the names were counted
/// at the strike).
#[test]
fn a_fragment_made_while_a_break_comes_does_not_share_its_name() {
    let mut s = struck();
    s.world.add_fragment(engine::bodies::Fragment { name: "Terra fragment 1".into(), from: 0, size: 8.0, orbit: (3.0, 0.0), cut: None }).unwrap();
    while s.breaking.is_some() {
        s.tick();
    }
    let mut names: Vec<String> = s.world.rows.iter().map(|r| r.name.clone()).collect();
    let n = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), n, "two bodies of one name");
}

/// A save while a break comes keeps it, and the world loaded breaks on the same tick as the one saved (the review of
/// 0a4f21d6: the strike was lost).
#[test]
fn a_save_while_a_break_comes_keeps_it() {
    let mut s = struck();
    for _ in 0..5 {
        s.tick();
    }
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    while back.breaking.is_some() {
        back.tick();
    }
    while s.breaking.is_some() {
        s.tick();
    }
    assert!(!s.world.fragments.is_empty());
    assert_eq!(back.world.fragments, s.world.fragments);
    assert_eq!(back.world.time, s.world.time, "it broke on the same tick");
}

/// A break whose worker fails digs the strike's crater, and the server goes on (the review of 0a4f21d6).
#[test]
fn a_break_whose_worker_fails_digs_a_crater() {
    let mut s = Server::new(768, 32, 1, channel().1);
    s.tick();
    let scars = s.world.bodies[0].scars().len();
    let (hit, m) = destroyer_at_spawn(&s);
    let (tx, worker) = channel::<(engine::world::Shatter, f64)>();
    let _ = std::thread::spawn(move || {
        let _tx = tx;
        panic!("a worker that fails")
    })
    .join();
    let crater = Some(Crater { hit, dir: m.v.normalize(), strike: engine::impact::Strike { size: 2.0, speed: 1000.0, angle: 90.0 }, diameter: 12.0, block: None });
    s.breaking = Some(Breaking { tick: s.tick, body: 0, ratio: 1.0, lr: 0.5, m_tot: 1.0, crater, worker, done: Default::default() });
    s.tick();
    assert!(s.breaking.is_none());
    assert_eq!(s.world.bodies[0].scars().len(), scars + 1, "its crater dug");
}

/// The animals in a break's cap go with it (ADR 0362): left, they fell through the hole and their sweeps grew each
/// tick until one tick took 117 s (the film of 2026-12-02).
#[test]
fn a_breaks_cap_takes_its_animals() {
    let (tx, rx) = channel();
    let mut s = Server::new(768, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    for _ in 0..3 {
        s.tick();
    }
    let (hit, m) = destroyer_at_spawn(&s);
    s.meteor_contact(hit, hit, m, None, None, &mut Vec::new());
    let at = s.breaking.as_ref().unwrap().tick;
    while s.tick < at {
        s.tick();
        drain(&c);
    }
    let n = s.herds.all().count();
    s.tick();
    let cap = s.world.bodies[0].removed()[0].clone();
    let centre = s.world.bodies[0].centre;
    assert!(n > s.herds.all().count(), "herds round the spawn, in the cap");
    assert_eq!(s.herds.all().filter(|a| cap.inside(a.p.pos - centre)).count(), 0, "none left in the cap");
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
