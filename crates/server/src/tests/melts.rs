//! Ground that impacts melted (`melts.rs`): the planet killer, its cooling, the save.
use super::*;
use engine::world::{COLD_S, CRUSTS_S, FRONT_S};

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
        let World { bodies, edits, water, sky, time, .. } = &mut s.world;
        assert!(water.pour(&engine::world::Solid::at(bodies, edits, sky, *time), col, far.pos.z + z, units), "poured at {z}");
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
    for (t, stage) in [(CRUSTS_S, 1), (COLD_S, 2)] {
        s.world.time = born + t;
        s.run_melts();
        assert_eq!(s.world.bodies[0].melts()[0].stage, stage);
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
            (BLOCKS.get(top).unwrap().radiates > 0.0) == (stage < 2)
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
    s.clients[0].vitals = Default::default();
    assert_eq!(hurt(&mut s, 2), 0, "cold rock");
}

/// Whether the ground under feet `p` still glows from a melt: the top of its column.
fn glows_under(s: &Server, p: DVec3) -> bool {
    let b = &s.world.bodies[0];
    let a = s.world.air_over_ground(0, (p - b.centre).normalize());
    BLOCKS.get(s.world.block(Block { pos: a.pos - glam::IVec3::Z, ..a })).unwrap().radiates > 0.0
}

/// One who dies with no sleeping place while the spawn glows wakes on the nearest cold ground; while the whole planet is
/// still a magma sea it stays dead, told why, and wakes once it has crusted over.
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
    // the whole planet a magma sea: the spawn cools at once, wide enough that no glow is within the felt heat's reach
    let born = s.world.time;
    s.lay_melt_sheet(0, engine::world::Melt::whole(up, r, 60.0, born));
    die(&mut s);
    assert!(s.clients[0].vitals.dead.is_none(), "woke at once");
    let p = s.clients[0].phys.pos;
    let cold_round = |s: &Server| {
        let (x, y) = (up.any_orthonormal_vector(), up.cross(up.any_orthonormal_vector()));
        (0..8).all(|j| {
            let t = std::f64::consts::TAU * j as f64 / 8.0;
            let d = (up + (x * t.cos() + y * t.sin()) * ((engine::world::RAY_REACH + 2.0) / r)).normalize();
            !glows_under(s, s.world.bodies[0].centre + d * r)
        })
    };
    assert!(!glows_under(&s, p) && p.distance(s.spawn()) < 3.0, "on cold rock at the spawn");
    assert!(cold_round(&s), "no glow within reach");
    // and it stays so as the front runs round and the sea crusts
    for t in [FRONT_S + 1.0, CRUSTS_S] {
        s.world.time = born + t;
        s.run_melts();
        assert!(!glows_under(&s, s.spawn()) && cold_round(&s), "at {t} s");
        if t < CRUSTS_S {
            assert!(glows_under(&s, s.world.bodies[0].centre - up * r), "the far side a magma sea");
        }
    }
}
