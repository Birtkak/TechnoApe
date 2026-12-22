//! Ground that impacts melted (`melts.rs`): the planet killer, its cooling, the save.
use super::*;
use engine::world::{COOL_S, FRONT_S, STEPS};

/// The destroyer aimed at the spawn of `s`'s home: the block it strikes and the meteoroid.
fn destroyer_at_spawn(s: &Server) -> (Block, engine::impact::Meteoroid) {
    let b = &s.world.bodies[0];
    let d = b.spawn;
    let (hit, _) = engine::edit::aim(&s.world, b.centre + d * (b.radius + 300.0), -d, 600.0).expect("ground");
    let up = (s.world.block_centre(hit) - b.centre).normalize();
    let st = engine::impact::destroyer(b.radius);
    (hit, engine::impact::Meteoroid { p: s.world.block_centre(hit) + up * 5.0, v: -up * st.speed, size: st.size })
}

/// The destroyer melts Terra and leaves it one planet: no new bodies, its mass kept, a build on the far side gone and a
/// cellar under it kept, stored water boiled and still counted, everyone told; it cools by the clock and a save keeps it.
#[test]
fn the_destroyer_melts_terra_and_it_cools() {
    let (tx, rx) = channel();
    let mut s = Server::new(768, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    s.tick();
    let far = s.world.air_over_ground(0, -s.world.bodies[0].spawn);
    let at = |dz: i32| Block { pos: far.pos + glam::IVec3::Z * dz, ..far };
    let wood = BLOCKS.id("planks");
    s.world.set_block(at(2), wood);
    s.world.set_block(at(-2), wood);
    s.world.set_block(at(-20), wood);
    // a cistern far under the ground, and a puddle on it
    s.world.set_block(at(-30), engine::blocks::AIR);
    let col = engine::liquid::Col::new(0, far.face, far.pos.x, far.pos.y);
    let stored = |s: &Server, deep: bool| s.world.water.column(col).map_or(0, |n| n.filter(|n| (n.floor < far.pos.z - 15) == deep).map(|n| n.water).sum::<i64>());
    for (z, units) in [(-30, engine::liquid::U / 2), (0, engine::liquid::U / 4)] {
        let World { bodies, edits, water, time, .. } = &mut s.world;
        assert!(water.pour(&engine::world::Solid::at(bodies, edits, *time), col, far.pos.z + z, units), "poured at {z}");
    }
    let counted = |s: &Server| s.world.water.counted() + s.world.water.vapour.get(&engine::fluids::WATER).copied().unwrap_or(0);
    let (bodies, mass, water) = (s.world.bodies.len(), s.world.mass(0), counted(&s));
    let (hit, m) = destroyer_at_spawn(&s);
    drain(&c);
    let t0 = std::time::Instant::now();
    s.meteor_contact(hit, hit, m, None, None, &mut Vec::new());
    eprintln!("the strike: {:.0} ms", t0.elapsed().as_secs_f64() * 1000.0);
    // the far side stands until the front is there
    for _ in 0..20 {
        s.tick();
    }
    assert_eq!(s.world.block(at(2)), wood, "not yet");
    s.tick0 += (FRONT_S * TICK_HZ) as u64;
    for _ in 0..20 {
        s.tick();
    }
    assert_eq!((s.world.bodies.len(), s.world.mass(0)), (bodies, mass), "Terra stays one planet");
    assert_eq!(counted(&s), water, "its water boiled, none lost");
    let melts = s.world.bodies[0].melts();
    assert_eq!(melts.len(), 1);
    assert!(drain(&c).iter().any(|m| matches!(m, ToClient::Melts(v) if *v == [(0, melts[0])])), "told");
    assert_eq!(s.world.block(at(2)), engine::blocks::AIR, "the build over the ground burned");
    assert_ne!(s.world.block(at(-2)), wood, "and what lay just under it");
    assert_eq!(s.world.block(at(-20)), wood, "the cellar kept");
    assert_eq!((stored(&s, true), stored(&s, false)), (engine::liquid::U / 2, 0), "the cistern kept, the puddle boiled");
    assert_eq!(s.herds.all().count(), 0, "no animal lives");
    // cooler by the clock, told each time
    let born = melts[0].born;
    for (t, stage) in [(COOL_S / 2.0, STEPS / 2), (COOL_S, STEPS)] {
        s.world.time = born + t;
        s.run_melts();
        assert_eq!(s.world.bodies[0].melts()[0].stage, stage);
        assert!(engine::net::fits(&s.world, &ToClient::Melts(s.melts())), "a client takes step {stage}");
        assert!(drain(&c).iter().any(|m| matches!(m, ToClient::Melts(v) if v[0].1.stage == stage)), "told at {t} s");
        s.run_melts();
        assert!(!drain(&c).iter().any(|m| matches!(m, ToClient::Melts(_))), "once");
    }
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.bodies[0].melts(), s.world.bodies[0].melts(), "kept by a save");
    // and one joining later is told
    let (late, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    assert!(drain(&late).iter().any(|m| matches!(m, ToClient::Melts(v) if v.len() == 1)));
}

/// Standing on ground that still glows burns; on its cold rock it does not.
#[test]
fn molten_ground_burns_the_feet_until_it_is_cold() {
    let (tx, rx) = channel();
    let mut s = Server::new(768, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    c.send(ToServer::Input(Input::default()));
    s.tick();
    s.clients[0].creative = false;
    let up = s.world.bodies[0].spawn;
    let m = engine::world::Melt::sheet(up, s.world.bodies[0].radius * 4.0, s.world.time);
    let hurt = |s: &mut Server, stage: u8| {
        s.lay_melt_sheet(0, engine::world::Melt { stage, ..m });
        // a column whose top glows, or is cold
        let b = s.world.bodies[0].clone();
        let d = (0..500).map(|k| (up + DVec3::new(0.0, 0.001 * k as f64, 0.0007 * k as f64)).normalize()).find(|d| {
            let a = s.world.air_over_ground(0, *d);
            let top = s.world.block(Block { pos: a.pos - glam::IVec3::Z, ..a });
            (BLOCKS.get(top).unwrap().radiates > 0.0) == (stage < STEPS)
        }).expect("such ground");
        let a = s.world.air_over_ground(0, d);
        let was = s.clients[0].vitals.health;
        for _ in 0..60 {
            s.clients[0].phys.pos = b.centre + (s.world.block_centre(a) - b.centre).normalize() * (b.layer_r(a.pos.z as f64) + 0.01);
            s.clients[0].phys.vel = DVec3::ZERO;
            s.tick();
        }
        was - s.clients[0].vitals.health
    };
    assert!(hurt(&mut s, 0) > 0, "molten ground");
    // (it only cools, `Body::set_melt`)
    let c = &mut s.clients[0];
    (c.vitals, c.air, c.core) = (Default::default(), Default::default(), Default::default());
    s.atmos_tick();
    assert_eq!(hurt(&mut s, STEPS), 0, "cold rock: {:?}", s.clients[0].vitals);
}

/// Whether the ground under feet `p` still glows from a melt: the top of its column.
fn glows_under(s: &Server, p: DVec3) -> bool {
    let b = &s.world.bodies[0];
    let a = s.world.air_over_ground(0, (p - b.centre).normalize());
    BLOCKS.get(s.world.block(Block { pos: a.pos - glam::IVec3::Z, ..a })).unwrap().radiates > 0.0
}

/// One who dies with no sleeping place while the spawn glows wakes on ground cooled for it; while the whole planet blazes
/// in a shelter dug deep under the high ground, out of the heat and the foul air, with a stair to the open.
#[test]
fn a_death_on_molten_ground_wakes_somewhere_safe() {
    let (tx, rx) = channel();
    let mut s = Server::new(768, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    c.send(ToServer::Input(Input::default()));
    s.tick();
    s.clients[0].creative = false;
    let (up, r) = (s.world.bodies[0].spawn, s.world.bodies[0].radius);
    let die = |s: &mut Server| {
        c.send(ToServer::Chat("/hurt 40".into()));
        s.tick();
        assert!(s.clients[0].vitals.dead.is_some());
        drain(&c);
        c.send(ToServer::Respawn);
        s.tick();
    };
    // a crater's glowing floor over the spawn
    s.lay_melt_sheet(0, engine::world::Melt::sheet(up, 60.0, s.world.time));
    assert!(glows_under(&s, s.spawn()), "the spawn glows");
    die(&mut s);
    assert!(s.clients[0].vitals.dead.is_none(), "woke");
    let p = s.clients[0].phys.pos;
    assert!(!glows_under(&s, p), "on cold ground");
    assert!(p.distance(s.spawn()) < 200.0, "near the spawn: {:.0} m", p.distance(s.spawn()));
    // the whole planet molten: a shelter, dug before the front is there
    s.lay_melt_sheet(0, engine::world::Melt::whole(up, r, 60.0, s.world.time));
    die(&mut s);
    assert!(drain(&c).iter().all(|m| engine::net::fits(&s.world, m)), "its edits are the grid's");
    let p = s.clients[0].phys.pos;
    let bed = s.world.block_at(p + (p - s.world.bodies[0].centre).normalize() * 0.5);
    let (room, (dx, dy), len) = s.shelter.unwrap().1.expect("a place for it");
    assert_eq!(bed, room);
    let blocked = |s: &Server| (1..=len).flat_map(|k| (0..2).map(move |h| (k, h))).filter(|&(k, h)| s.world.block(Block { pos: room.pos + glam::IVec3::new((2 + k) * dx, (2 + k) * dy, k + h), ..room }) != engine::blocks::AIR).count();
    assert_eq!(blocked(&s), 0, "a way up");
    // the front runs over it
    s.world.time += FRONT_S + 1.0;
    s.run_melts();
    for _ in 0..20 {
        s.tick();
    }
    die(&mut s);
    assert!(s.clients[0].vitals.dead.is_none(), "woke at once");
    assert!(s.clients[0].phys.pos.distance(p) < 1.0, "the same one the next time");
    assert_eq!(blocked(&s), 0, "the way up open again");
    assert!(s.world.sheltered(bed), "deep, under a roof");
    assert!(s.world.rest_temp(bed, None) < 45.0, "cool: {} C", s.world.rest_temp(bed, None));
    assert!(!s.world.sheltered(Block { pos: room.pos + glam::IVec3::new((2 + len) * dx, (2 + len) * dy, len), ..room }), "out at the top");
    for _ in 0..30 * TICK_HZ as u32 {
        s.tick();
    }
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].vitals.health >= 18, "it can wait there: {}", s.clients[0].vitals.health);
    // and one who is new there begins in it
    let (late, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    late.send(ToServer::hello("b".into()));
    s.tick();
    assert!(s.clients[1].phys.pos.distance(p) < 3.0, "a new one's shelter");
    // late in the cooling the air is good again but lava still stands under its crust: the shelter still
    let born = s.world.bodies[0].melts().iter().find(|m| m.is_whole(r)).unwrap().born;
    s.world.time = born + COOL_S * 0.9;
    s.run_melts();
    assert_eq!(s.world.bodies[0].blaze(), 0.0);
    die(&mut s);
    assert!(s.clients[0].phys.pos.distance(p) < 1.0, "the shelter until the sea is back");
    s.world.time = born + COOL_S;
    s.run_melts();
    die(&mut s);
    assert!(s.clients[0].phys.pos.distance(s.spawn()) < 3.0, "the spawn again");
}

/// A blazing planet's air starves and chokes, over minutes, and is good again when it has cooled.
#[test]
fn a_blazing_planets_air_is_foul_until_it_cools() {
    let (_tx, rx) = channel();
    let mut s = Server::new(768, 32, 1, rx);
    let o2 = |s: &mut Server| {
        s.atmos_tick();
        s.world.gases[0].expect("Terra has air").mix[engine::gas::O2]
    };
    let was = o2(&mut s);
    let (up, r) = (s.world.bodies[0].spawn, s.world.bodies[0].radius);
    s.lay_melt_sheet(0, engine::world::Melt { reach: r * 4.0, ..engine::world::Melt::whole(up, r, 60.0, s.world.time) });
    let foul = o2(&mut s);
    assert!(foul < 0.75 * was, "{foul} of {was}");
    let g = s.world.gases[0].unwrap();
    let harms = engine::vitals::harms(g.pa, g.mix, 0.0, true);
    assert!(harms.len() == 2 && harms.iter().all(|h| h.1 == engine::vitals::Level::Hard), "minutes, not seconds: {harms:?}");
    s.world.time += COOL_S;
    s.run_melts();
    assert!((o2(&mut s) - was).abs() < 0.01 * was);
}

/// The fresh crust on a lava sea breaks under one who stands still on it, not before two seconds, and not once it is cold.
#[test]
fn a_lava_seas_fresh_crust_breaks_under_who_stays() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    c.send(ToServer::Input(Input::default()));
    s.tick();
    s.clients[0].creative = false;
    let b = s.world.bodies[0].clone();
    // a column of the open sea
    let d = (0..5000).map(|k| DVec3::new((k as f64).cos(), (k as f64 * 1.7).sin(), (k as f64 * 0.3).cos()).normalize()).find(|d| b.height(*d) < b.layer_r(b.sea.unwrap() - 6.0)).expect("a sea");
    let whole = |stage| engine::world::Melt { reach: b.radius * 4.0, stage, ..engine::world::Melt::whole(b.spawn, b.radius, 60.0, s_time()) };
    fn s_time() -> f64 { 0.0 }
    let stand = |s: &mut Server, stage: u8, ticks: u32| {
        s.lay_melt_sheet(0, whole(stage));
        let z = s.world.bodies[0].lava_top().unwrap().floor() as i32;
        let (f, i, j) = b.locate(d);
        let crust = Block { body: 0, face: f as u8, pos: glam::IVec3::new(i as i32, j as i32, z) };
        s.world.set_block(Block { pos: crust.pos + glam::IVec3::Z, ..crust }, engine::blocks::AIR);
        assert!(BLOCKS.solid(s.world.block(crust)), "a crust to stand on: {:?} {:?} {:?}", s.world.bodies[0].lava_sea(f as u8, i as i32, j as i32), s.world.block(crust), s.world.bodies[0].melts());
        let mut changed = Vec::new();
        for _ in 0..ticks {
            s.clients[0].vitals = Default::default();
            s.clients[0].phys.pos = b.centre + (s.world.block_centre(crust) - b.centre).normalize() * (b.layer_r(z as f64 + 1.0) + 0.01);
            s.clients[0].phys.on_ground = true;
            s.thin_crust(&mut changed);
        }
        changed.len()
    };
    assert_eq!(stand(&mut s, 20, TICK_HZ as u32 * 2), 0, "it holds for two seconds");
    assert!(stand(&mut s, 20, TICK_HZ as u32) >= 4, "then it breaks");
    let mut s2 = Server::baked(256, 128, 5, channel().1);
    std::mem::swap(&mut s2.clients, &mut s.clients);
    assert_eq!(stand(&mut s2, 34, TICK_HZ as u32 * 4), 0, "cold rock holds");
}
