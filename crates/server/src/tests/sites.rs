//! A ship brought down on the place its pilot picked on the map ([draft], `server::sites`).
use super::ships::built;
use super::*;
use engine::landing::Spot;
use engine::site::Search;
use std::time::Duration;

/// A ship at its cockpit on a full-size planet, its pilot in creative.
fn seated() -> (Server, Link<ToServer, ToClient>) {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let helm = built(&mut s);
    l.send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1);
    (s, l)
}

/// Dry land some `far` m from the ship round body `b`, and where even ground is by it.
fn land(s: &Server, b: usize, from: DVec3, far: f64) -> (DVec3, DVec3) {
    let e = from.any_orthonormal_vector();
    (0..360)
        .map(|k| (glam::DQuat::from_axis_angle(from, k as f64 * 0.3) * glam::DQuat::from_axis_angle(e, far * (1.0 + k as f64 * 0.01) / s.world.bodies[b].radius)) * from)
        .find_map(|d| {
            let (at, what) = Search::new(b, d, engine::site::reach(glam::IVec3::splat(5))).step(&s.world, Duration::from_secs(60))?;
            (what == Spot::Even).then_some((d, at))
        })
        .expect("some even land")
}

/// Flies on until the ship is blocks again; the seconds it took.
fn down(s: &mut Server) -> f64 {
    let mut t = 0.0;
    while !s.ships.is_empty() && t < 900.0 {
        s.tick();
        t += 1.0 / TICK_HZ;
    }
    assert!(s.ships.is_empty(), "down after {t:.0} s");
    t
}

/// From the ground to a place over the hill: up, over, and down on the even ground by it, on what it said it takes.
#[test]
fn a_ship_lands_where_its_pilot_pointed() {
    let (mut s, l) = seated();
    let up = (s.clients[0].phys.pos - s.world.bodies[0].centre).normalize();
    let r = s.world.bodies[0].radius;
    let (d, at) = land(&s, 0, up, 1500.0);
    l.send(ToServer::Land { body: 0, dir: d.to_array() });
    s.tick();
    assert_eq!((s.ships[0].to, s.sites.len()), (Some(0), 1));
    let t = down(&mut s);
    s.tick();
    let here = (s.clients[0].phys.pos - s.world.bodies[0].centre).normalize();
    println!("{t:.0} s, {:.1} m off", here.distance(at) * r);
    assert!(here.distance(at) * r < 5.0 && t < 240.0 && s.sites.is_empty());
    assert!(s.clients[0].vitals.dead.is_none());
}

/// To a place on Luna: the trip as ever, then there, not under where the trip ends. A second pick on the way changes it.
#[test]
fn a_ship_lands_at_a_place_on_another_world() {
    let (mut s, l) = seated();
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    s.ships[0].craft.tank *= 4.0;
    s.ships[0].flight.fuel = s.ships[0].craft.tank;
    l.send(ToServer::Land { body: luna as u16, dir: [0.0, 1.0, 0.0] });
    s.tick();
    assert_eq!(s.ships[0].to, Some(luna as u16), "{:?}", drain(&l).last());
    while s.ships[0].cross.is_none() {
        s.tick();
    }
    let pick = DVec3::new(0.6, -0.8, 0.1).normalize();
    l.send(ToServer::Land { body: luna as u16, dir: pick.to_array() });
    down(&mut s);
    let c = s.world.bodies[luna].centre;
    let here = s.clients[0].phys.pos - c;
    assert_eq!(s.world.nearest(s.clients[0].phys.pos), luna);
    let off = here.normalize().distance(pick) * s.world.bodies[luna].radius;
    assert!(off < engine::site::ROUND as f64 + 8.0, "{off:.0} m off");
}

/// No place out of nowhere: another pick, a hand on the stick, a bad direction or nobody at a helm leaves none.
#[test]
fn a_place_is_let_go_with_the_autopilot() {
    let (mut s, l) = seated();
    for dir in [[f64::NAN, 0.0, 1.0], [0.0; 3], [1e300, 0.0, 0.0]] {
        l.send(ToServer::Land { body: 0, dir });
    }
    l.send(ToServer::Land { body: 9999, dir: [0.0, 0.0, 1.0] });
    s.tick();
    assert!(s.sites.is_empty() && s.ships[0].to.is_none());
    let up = (s.clients[0].phys.pos - s.world.bodies[0].centre).normalize();
    let pick = |s: &mut Server| {
        run(s, 0.2);
        l.send(ToServer::Land { body: 0, dir: land(s, 0, up, 900.0).0.to_array() });
        s.tick();
        assert_eq!((s.ships[0].to, s.sites.len()), (Some(0), 1));
    };
    pick(&mut s);
    run(&mut s, 0.2);
    l.send(ToServer::Bound(None));
    run(&mut s, 0.2);
    assert!(s.sites.is_empty() && s.ships[0].to.is_none());
    pick(&mut s);
    run(&mut s, 25.0);
    l.send(ToServer::Input(Input { mv: [1.0, 0.0], ..Default::default() }));
    run(&mut s, 0.2);
    assert!(s.sites.is_empty() && s.ships[0].to.is_none() && s.ships[0].cross.is_none());
}

/// A ship without the fuel to go there and land is told so and stays.
#[test]
fn a_place_too_far_for_the_tanks_is_not_flown_to() {
    let (mut s, l) = seated();
    s.clients[0].creative = false;
    let up = (s.clients[0].phys.pos - s.world.bodies[0].centre).normalize();
    s.ships[0].flight.fuel = 5.0;
    drain(&l);
    l.send(ToServer::Land { body: 0, dir: (-up).to_array() });
    s.tick();
    assert!(drain(&l).iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("Too little fuel"))));
    assert!(s.ships[0].to.is_none() && s.sites.is_empty());
}

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ) as usize {
        s.tick();
    }
}
