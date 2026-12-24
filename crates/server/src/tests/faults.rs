//! The living crusts (`engine::quakes`): faults that slip and ice that cracks take the ground down inside their marks and nowhere else, and a
//! quake harms nothing.
use super::*;
use engine::vents::{Kind, LASTS_S, SPREADS};

/// A server of a new world of `n` columns, its moon of `moon`, with a creative player over the ground of the world `name`: wide enough that a
/// marked area is a small part of it.
fn over(name: &str, n: i32, moon: i32) -> (Server, Link<ToServer, ToClient>, usize) {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(n, moon, 3, 0.0, engine::world::GENERATION, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::Chat("/creative".into()));
    c.send(ToServer::Chat(format!("/goto {name}")));
    let b = engine::bodies::find(name).unwrap();
    let t0 = std::time::Instant::now();
    while !s.world.loaded(b) {
        assert!(t0.elapsed().as_secs() < 120, "{name} never came in");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.clients[0].creative = true;
    (0..20).for_each(|_| s.tick());
    drain(&c);
    (s, c, b)
}

/// What stands on a fault goes with it, no lava comes, and the ground outside the marks stays to the millimetre; a warning is said first.
fn goes_down_in_its_marks(name: &str, (n, moon): (i32, i32), kind: fn(Kind) -> bool, word: &str) {
    let (mut s, c, b) = over(name, n, moon);
    let (k, v) = s.world.vents(b).iter().copied().enumerate().find(|(_, v)| kind(v.kind)).expect("one of its kind");
    let body = s.world.bodies[b].clone();
    let e = v.eruption(body.map().unwrap().seed as u64, k, 5.0 * v.every());
    let pit = s.world.bodies[b].map().map(|m| v.pit(m.seed as u64, k, 0, body.radius)).unwrap();
    let (x, y) = v.dir.any_orthonormal_pair();
    let ring: Vec<DVec3> = (0..64).map(|i| (i as f64 * std::f64::consts::TAU / 64.0).sin_cos()).map(|(sin, cos)| (v.dir + (x * cos + y * sin) * ((v.reach + 2.0) / body.radius).tan()).normalize()).collect();
    // (the bodies are shared: `body` sinks with them)
    let (deep, round): (f64, Vec<f64>) = (body.height(pit.dir), ring.iter().map(|d| body.height(*d)).collect());
    let steel = BLOCKS.id("steel");
    let put = |s: &mut Server, d: DVec3| {
        let at = s.world.air_over_ground(b, d);
        s.world.set_block(at, steel);
        at
    };
    let (on, off) = (put(&mut s, pit.dir), put(&mut s, ring[0]));
    s.clients[0].vent = None;
    s.set_clock(e.start - 30.0);
    let stay = |s: &mut Server| {
        let at = &s.world.bodies[b];
        s.clients[0].phys.pos = at.centre + v.dir * (at.height(v.dir) + 30.0);
    };
    stay(&mut s);
    (0..30).for_each(|_| s.tick());
    let said: Vec<String> = drain(&c).into_iter().filter_map(|m| if let ToClient::Chat(l) = m { Some(l) } else { None }).collect();
    assert!(said.iter().any(|l| l.contains(word)), "{said:?}");
    assert_eq!((s.world.block(on), s.world.block(off)), (steel, steel), "nothing yet");
    for n in 1..=SPREADS {
        s.set_clock(e.start + LASTS_S * (n as f64 - 0.9) / SPREADS as f64);
        stay(&mut s);
        (0..30).for_each(|_| s.tick());
    }
    let now = &s.world.bodies[b];
    let down = deep - now.height(pit.dir);
    println!("{name}: {down:.2} m down of {:.2}", pit.depth);
    assert!(down > 0.8 * pit.depth, "{down} m down");
    assert!(s.world.block(on) != steel && s.world.block(off) == steel);
    assert!(ring.iter().zip(&round).all(|(d, h)| now.height(*d) == *h), "the ground outside moved");
    assert!(now.melts().is_empty(), "no lava");
    assert!(!drain(&c).iter().any(|m| matches!(m, ToClient::Chat(l) if l.contains("lava"))));
    // it goes on until it has gone all it goes: then it is neither marked nor warned of again
    for n in 0..v.pits() {
        assert!(s.world.vent_now(b, k).is_some() || n > 0, "spent after its first");
        s.fall_in(b, k);
    }
    assert!(s.world.vent_now(b, k).is_none() && s.world.vent_quiet(b, &v), "spent, and still going");
    assert_eq!(s.world.vents(b).iter().filter(|o| s.world.vent_quiet(b, o)).count(), 1, "the others go on");
}

#[test]
fn a_fault_slips_in_its_marks_alone() {
    goes_down_in_its_marks("luna", (256, 1024), |k| matches!(k, Kind::Slips(_)), "fault");
}

#[test]
fn the_ice_cracks_in_its_marks_alone() {
    goes_down_in_its_marks("europa", (1536, 64), |k| matches!(k, Kind::Cracks(_)), "ice");
}

/// `/quake` says when the next is, `/quake go` stands a creative player there; it comes at that time, and neither body nor block is hurt.
#[test]
fn a_quake_comes_when_it_is_said_and_harms_nothing() {
    let (mut s, c, b) = over("luna", 256, 1024);
    c.send(ToServer::Chat("/quake go".into()));
    s.tick();
    let (_, q) = [0, 1].into_iter().filter_map(|k| s.world.quake_in(b, k)).find(|(_, q)| q.start > s.world.time).unwrap();
    let said = drain(&c).into_iter().filter_map(|m| if let ToClient::Chat(l) = m { Some(l) } else { None }).last().unwrap();
    assert!(said.contains("moonquake strikes in"), "{said}");
    let at = s.clients[0].phys.pos;
    assert!((at - s.world.bodies[b].centre).normalize().dot(q.dir) > 0.999);
    let steel = BLOCKS.id("steel");
    let block = s.world.air_over_ground(b, q.dir);
    s.world.set_block(block, steel);
    s.clients[0].creative = false;
    let was = s.clients[0].vitals.health;
    s.set_clock(q.start - 1.0);
    assert_eq!(s.world.shakes(s.world.bodies[b].centre + q.dir * s.world.bodies[b].radius), 0.0);
    s.set_clock(q.start + 3.0);
    let shakes = s.world.shakes(s.world.bodies[b].centre + q.dir * s.world.bodies[b].radius);
    assert!((shakes - q.strength).abs() < 0.1 * q.strength, "{shakes} of {}", q.strength);
    (0..20).for_each(|_| s.tick());
    assert!(s.world.block(block) == steel && s.clients[0].vitals.health == was);
}
