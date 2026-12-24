//! The camera drones ([draft], `server::drones`).
use super::*;
use engine::drone::{self, Order, Told};

fn put(s: &mut Server, put: &[(Block, &str)]) {
    let edits: Vec<(Block, u16)> = put.iter().map(|(b, n)| (*b, BLOCKS.id(n))).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    s.note_drones(&edits);
}

/// The cell over the ground of body `b` at `d`.
fn ground(s: &Server, b: usize, d: DVec3) -> Block {
    let b = &s.world.bodies[b];
    s.world.block_at(b.centre + d * (b.top(d) + 0.5))
}

/// A player beside a console with power on Terra and `n` docks on Luna: the player's link, the console and the docks.
fn base(n: i32) -> (Server, Link<ToServer, ToClient>, Block, Vec<Block>) {
    let (mut s, mut links) = server_with(1);
    s.tick();
    let (feet, _) = on_land(&s);
    s.clients[0].phys.pos = feet;
    let at = s.world.block_at(feet + phys::up(&s.world, feet));
    let side = |x: i32| Block { pos: at.pos + glam::IVec3::new(x, 0, 0), ..at };
    let moon = ground(&s, 1, DVec3::new(0.3, 0.2, 0.93).normalize());
    let docks: Vec<Block> = (0..n).map(|x| Block { pos: moon.pos + glam::IVec3::new(4 * x, 0, 0), ..moon }).collect();
    put(&mut s, &[(side(1), "drone console"), (side(2), "electric flywheel")]);
    for &d in &docks {
        put(&mut s, &[(d, "drone dock")]);
    }
    s.restore_charges(&[(side(2), 9.0e6)]);
    for _ in 0..90 {
        s.tick();
    }
    let l = links.remove(0);
    drain(&l);
    (s, l, side(1), docks)
}

fn told(l: &Link<ToServer, ToClient>) -> Vec<Told> {
    drain(l).into_iter().filter_map(|m| if let ToClient::Drone(t) = m { Some(t) } else { None }).collect()
}

fn fly(l: &Link<ToServer, ToClient>, dock: Block, pos: DVec3) {
    l.send(ToServer::Drone(Order::Fly { dock, pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 }));
}

/// From Terra the drone on Luna is flown: what stands there is its pilot's to see, the pilot's body stays at the console; a jump, a
/// way through the ground and one past the range are put back; leaving leaves the drone hanging, and it is taken up there again.
#[test]
fn a_drone_on_luna_is_flown_from_terra() {
    let (mut s, l, console, docks) = base(1);
    let feet = s.clients[0].phys.pos;
    s.use_console(0, console);
    let got = told(&l);
    let Some(Told::Link(f)) = got.first() else { panic!("{got:?}") };
    assert_eq!((f.dock, f.nth, f.name.as_str()), (docks[0], (1, 1), "Luna 1"));
    let (home, up) = (DVec3::from_array(f.pos), phys::up(&s.world, DVec3::from_array(f.pos)));
    assert!(s.clients[0].near(home, 50.0) && s.clients[0].near(feet, 50.0), "both places are sent");
    // up in small steps at its own speed
    let mut at = home;
    for _ in 0..20 {
        s.tick();
        at += up * 0.5;
        fly(&l, docks[0], at);
    }
    s.tick();
    assert!(s.clients[0].drone.unwrap().pos.distance(at) < 1e-9, "flown");
    assert!(s.clients[0].phys.pos.distance(feet) < 3.0, "the pilot stays");
    assert!(!told(&l).iter().any(|t| matches!(t, Told::At { .. })), "never put back");
    for bad in [at + up * 300.0, home - up * 6.0] {
        for _ in 0..8 {
            s.tick();
        }
        fly(&l, docks[0], bad);
        s.tick();
        assert!(told(&l).iter().any(|t| matches!(t, Told::At { pos, .. } if DVec3::from_array(*pos).distance(at) < 1e-9)), "put back");
    }
    l.send(ToServer::Drone(Order::Leave));
    s.tick();
    assert!(s.clients[0].drone.is_none() && matches!(told(&l)[..], [Told::Off(None)]));
    s.use_console(0, console);
    assert!(matches!(&told(&l)[..], [Told::Link(f)] if DVec3::from_array(f.pos).distance(at) < 1e-9), "it hung there");
    l.send(ToServer::Drone(Order::Home));
    s.tick();
    assert!(s.clients[0].drone.unwrap().pos.distance(home) < 1e-9);
}

/// A relay satellite over the drone's body lets it out three times as far; down again, the drone may come nearer but not go on.
#[test]
fn a_relay_satellite_lets_a_drone_fly_farther() {
    let (mut s, l, console, docks) = base(1);
    s.use_console(0, console);
    let base = s.world.block_centre(docks[0]);
    let up = phys::up(&s.world, base);
    let out = |s: &mut Server, m: f64| {
        // (as if flown there: only the last metre is asked for)
        let c = s.clients[0].drone.as_mut().unwrap();
        c.pos = base + up * (m - 1.0);
        for _ in 0..8 {
            s.tick();
        }
        fly(&l, docks[0], base + up * m);
        s.tick();
        (s.clients[0].drone.unwrap().pos.distance(base) - m).abs() < 0.01
    };
    assert!(out(&mut s, drone::RANGE) && !out(&mut s, drone::RANGE + 2.5));
    let t = s.world.time;
    let orbit = engine::orbit::Orbit::polar(&s.world, 1, base, 900.0, t);
    s.space.kept.sats.push(engine::orbit::Sat { id: 1, kind: engine::orbit::Does::Relay, orbit, up: t, until: t + 1000.0 });
    assert!(out(&mut s, drone::RANGE + 2.5) && out(&mut s, drone::RELAYED) && !out(&mut s, drone::RELAYED + 2.5));
    s.space.kept.sats.clear();
    for (m, held) in [(902.0, false), (899.0, true)] {
        s.clients[0].drone.as_mut().unwrap().pos = base + up * 900.0;
        for _ in 0..8 {
            s.tick();
        }
        fly(&l, docks[0], base + up * m);
        s.tick();
        assert_eq!((s.clients[0].drone.unwrap().pos.distance(base) - m).abs() < 0.01, held, "{m}");
    }
}

/// The wheel goes round the docks; a dock dug up, a battery run out, a pilot hurt or walked off gives the player their own eyes back, and
/// an empty drone charges at its dock.
#[test]
fn the_picture_ends_when_it_must() {
    let (mut s, l, console, docks) = base(2);
    s.use_console(0, console);
    l.send(ToServer::Drone(Order::Next(true)));
    s.tick();
    let flown = |s: &Server| s.clients[0].drone.map(|f| f.dock);
    assert!(matches!(&told(&l)[..], [Told::Link(a), Told::Link(b), ..] if a.dock != b.dock && b.name == "Luna 2"));
    let now = flown(&s).unwrap();
    let mut off = |s: &mut Server, why: &str| {
        s.tick();
        let got = told(&l);
        assert!(s.clients[0].drone.is_none() && got.iter().any(|t| matches!(t, Told::Off(Some(w)) if w.contains(why))), "{why}: {got:?}");
    };
    put(&mut s, &[(now, "air")]);
    off(&mut s, "dock is gone");
    let left = *docks.iter().find(|d| **d != now).unwrap();
    s.use_console(0, console);
    assert_eq!(flown(&s), Some(left));
    s.drones.docks.get_mut(&key(left)).unwrap().battery = 0.01;
    s.tick();
    off(&mut s, "battery ran out");
    // (no power by its dock: it stays empty; the battery is the test's to fill)
    s.drones.docks.get_mut(&key(left)).unwrap().battery = drone::BATTERY_S;
    s.use_console(0, console);
    s.clients[0].vitals.health -= 1;
    off(&mut s, "hurt");
    s.use_console(0, console);
    let up = phys::up(&s.world, s.clients[0].phys.pos);
    s.clients[0].phys.pos += up * 40.0;
    off(&mut s, "Away from");
}

/// A console with no power, and one with no drone to call, say so.
#[test]
fn a_console_says_why_it_shows_nothing() {
    let (mut s, l, console, _) = base(0);
    s.use_console(0, console);
    let said = |l: &Link<ToServer, ToClient>, w: &str| drain(l).iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains(w)));
    assert!(said(&l, "No drone answers"));
    let wheel = Block { pos: console.pos + glam::IVec3::X, ..console };
    put(&mut s, &[(wheel, "air")]);
    for _ in 0..90 {
        s.tick();
    }
    drain(&l);
    s.use_console(0, console);
    assert!(said(&l, "150 W") && s.clients[0].drone.is_none());
}

/// The map tells each drone, and one is looked through from there: at a lit console, or from anywhere once a relay satellite is over its world, until that is gone.
#[test]
fn a_drone_is_looked_through_from_the_map() {
    use engine::ship::What;
    let (mut s, l, console, docks) = base(2);
    let on = |s: &Server| s.places().into_iter().filter(|p| matches!(p.what, What::Drone { .. })).collect::<Vec<_>>();
    let v = on(&s);
    assert_eq!(v.iter().map(|p| (p.body, p.what, p.pilot.as_str())).collect::<Vec<_>>(), [(1, What::Drone { battery: 100, home: true }, ""); 2]);
    assert!(v[0].id != v[1].id && s.world.bodies[1].centre.distance(s.craft_at(key(docks[0])).0) > 1.0);
    let mut look = |s: &mut Server, id: u64| {
        for _ in 0..3 {
            s.tick();
        }
        drain(&l);
        l.send(ToServer::Drone(Order::Look(id)));
        s.tick();
        drain(&l)
    };
    let second = s.drones.docks.keys().position(|k| *k == key(docks[1])).unwrap();
    assert!(look(&mut s, v[second].id).iter().any(|m| matches!(m, ToClient::Drone(Told::Link(f)) if f.dock == docks[1] && f.console == Some(console))));
    assert_eq!(on(&s)[second].pilot, s.clients[0].player.name);
    l.send(ToServer::Drone(Order::Leave));
    // away from the console: no, and not a drone that is not there
    let up = phys::up(&s.world, s.clients[0].phys.pos);
    s.clients[0].phys.pos += up * 9.0;
    let said = look(&mut s, v[second].id);
    assert!(s.clients[0].drone.is_none() && said.iter().any(|m| matches!(m, ToClient::Chat(t) if t.contains("relay satellite"))), "{said:?}");
    assert!(look(&mut s, 7).is_empty() || s.clients[0].drone.is_none());
    // a relay over Luna
    let orbit = engine::orbit::Orbit::polar(&s.world, 1, s.world.block_centre(docks[0]), 900.0, s.world.time);
    s.space.kept.sats.push(engine::orbit::Sat { id: 1, kind: engine::orbit::Does::Relay, orbit, up: 0.0, until: 1e12 });
    look(&mut s, v[second].id);
    assert!(s.clients[0].drone.is_some_and(|f| f.console.is_none() && f.dock == docks[1]));
    // (the next one of the wheel stays among those it reaches)
    l.send(ToServer::Drone(Order::Next(true)));
    s.tick();
    assert_eq!(s.clients[0].drone.unwrap().dock, docks[0]);
    s.space.kept.sats.clear();
    s.tick();
    assert!(s.clients[0].drone.is_none());
}
