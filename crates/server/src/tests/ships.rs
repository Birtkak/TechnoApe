//! Spaceships ([draft], `server::ships`): blocks on a launch pad lift off as one body, are flown by hand or by the autopilot, and settle
//! back into blocks with what they held.
use super::*;
use crate::space::Kept;
use engine::liftoff::FIRST_S;
use engine::ship::{self, Dock};
use glam::IVec3;

/// A ship of 5 x 5 x 5 on a pad high over the land of `s`: a hollow hull, an engine and tanks in its floor, a cockpit and a chest inside.
/// Its cockpit's cell; client 0 stands beside it, in creative.
pub(super) fn built(s: &mut Server) -> Block {
    let (_, air) = on_land(s);
    let b = |o: IVec3| Block { pos: air.pos + IVec3::new(0, 0, 12) + o, ..air };
    let id = |n: &str| BLOCKS.id(n);
    for x in -4..=4 {
        for y in -4..=4 {
            s.world.set_block(b(IVec3::new(x, y, -1)), id("launch pad"));
        }
    }
    for x in -2i32..=2 {
        for y in -2i32..=2 {
            for z in 0..5 {
                let wall = x.abs() == 2 || y.abs() == 2 || z == 1 || z == 4;
                let m = match (x, y, z) {
                    (0, 0, 0) => "ship engine",
                    (_, _, 0) if x.abs() == 1 && y.abs() == 1 => "fuel tank",
                    (_, _, 0) => continue,
                    _ if wall => "ship hull",
                    _ => continue,
                };
                s.world.set_block(b(IVec3::new(x, y, z)), id(m));
            }
        }
    }
    let helm = b(IVec3::new(1, 0, 2));
    s.world.set_block(helm, id("cockpit"));
    let chest = b(IVec3::new(-1, -1, 2));
    s.world.set_block(chest, id("chest"));
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[3] = Some(Stack::new(ITEMS.named("iron plate").unwrap(), 7));
    s.chests.insert(key(chest), slots);
    let up = phys::up(&s.world, s.world.block_centre(helm));
    for i in 0..s.clients.len() {
        // the pilot at the back wall; any other in the corner by the chest
        let at = s.world.block_centre(b(IVec3::new(0, if i == 0 { 0 } else { 1 }, 2))) - up * 0.49;
        (s.clients[i].phys.pos, s.clients[i].player.pos) = (at, at.to_array());
        s.clients[i].phys.vel = DVec3::ZERO;
        s.clients[i].creative = true;
    }
    helm
}

fn blocks(s: &Server) -> usize {
    s.snapshot().edits.iter().filter(|e| BLOCKS.get(e.1).is_some_and(|d| matches!(d.name.as_str(), "ship hull" | "chest" | "ship engine" | "fuel tank") || engine::ship::is_helm(d.id))).count()
}

pub(super) fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ) as usize {
        s.tick();
    }
}

/// What the checklist says is wrong with the ship.
fn faults(l: &Link<ToServer, ToClient>) -> Vec<String> {
    let lists = drain(l).into_iter().filter_map(|m| if let ToClient::LiftOff(engine::liftoff::Told::List(v)) = m { Some(v) } else { None });
    lists.flatten().filter(|c| c.go == engine::liftoff::Go::No).map(|c| c.say).collect()
}

pub(super) fn chat(l: &Link<ToServer, ToClient>) -> Vec<String> {
    drain(l).into_iter().filter_map(|m| m.told()).collect()
}

/// It lifts off as one body with the block round its pilot, one standing in its cabin goes along on its floor, and let down it stands as
/// the same blocks, the chest with what it held.
#[test]
fn a_ship_lifts_off_with_all_aboard_and_lands_as_blocks() {
    let (mut s, l) = server_with(2);
    let helm = built(&mut s);
    // (a switch by the chest, linked to that and to something that stays: the first link turns with the ship, the other ends)
    let sw = Block { pos: helm.pos + IVec3::new(-2, 0, 0), ..helm };
    s.world.set_block(sw, BLOCKS.id("automatic switch 3"));
    let mut set = engine::signal::Signal { starts: true, ..Default::default() };
    assert!(set.link(IVec3::new(0, -1, 0)) && set.link(IVec3::new(0, 20, 0)));
    s.chests.insert(key(sw), set.slots());
    // (the chest's name goes up and down with it)
    let chest = s.chests.keys().map(|k| unkey(*k)).find(|b| *b != sw).unwrap();
    assert_eq!(BLOCKS.get(s.world.block(chest)).unwrap().name, "chest");
    s.labels.cells.insert(key(chest), "Plates".into());
    let n = blocks(&s);
    chat(&l[0]);
    l[0].send(ToServer::Use(helm));
    s.tick();
    let lines = chat(&l[0]);
    assert_eq!(s.ships.len(), 1, "{lines:?}");
    assert_eq!(blocks(&s), 0, "all of it is the body");
    println!("{lines:?}");
    run(&mut s, 3.0);
    assert_eq!(s.ships.len(), 1, "it waits for its pilot");
    assert_eq!((s.labels.cells.len(), s.labels.aboard.values().map(String::as_str).collect::<Vec<_>>()), (0, vec!["Plates"]));
    let back = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!(back.labels, s.labels, "saved aboard too");
    let h0 = s.world.altitude(s.clients[0].phys.pos);
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    // (the count, then the climb)
    run(&mut s, FIRST_S as f64 + 10.0);
    let rose = s.world.altitude(s.clients[0].phys.pos) - h0;
    let apart = s.clients[0].phys.pos.distance(s.clients[1].phys.pos);
    println!("rose {rose:.1} m, {apart:.2} m apart, fuel {:.0}", s.ships[0].flight.fuel);
    assert!(rose > 50.0, "{rose}");
    assert!(apart < 3.0, "who stands aboard goes along: {apart} m");
    // across, by the look, then let go: it hovers
    let up = phys::up(&s.world, s.clients[0].phys.pos);
    l[0].send(ToServer::Input(Input { mv: [1.0, 0.0], fwd: up.any_orthonormal_vector().as_vec3().to_array(), ..Default::default() }));
    let p = s.clients[0].phys.pos;
    run(&mut s, 4.0);
    assert!(s.clients[0].phys.pos.distance(p) > 15.0);
    assert!(s.clients[0].phys.pos.distance(s.clients[1].phys.pos) < 3.5);
    l[0].send(ToServer::Input(Input::default()));
    // (without side thrusters it brakes by leaning alone)
    run(&mut s, 8.0);
    assert!(s.ships[0].flight.v.length() < 0.5, "let go it hovers: {}", s.ships[0].flight.v);
    l[0].send(ToServer::Input(Input { down: true, ..Default::default() }));
    let mut t = 0.0;
    while !s.ships.is_empty() && t < 180.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    println!("down in {t} s: {:?}", chat(&l[0]));
    assert!(s.ships.is_empty() && s.world.rigid.list.is_empty());
    assert_eq!(blocks(&s), n, "every block of it is back");
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].seat.is_none());
    let kept: Vec<_> = s.chests.values().filter_map(|c| c[3]).collect();
    assert_eq!(kept.iter().map(|x| x.n).collect::<Vec<_>>(), [7]);
    let named: Vec<_> = s.labels.cells.iter().map(|(k, n)| (BLOCKS.get(s.world.block(unkey(*k))).unwrap().name.as_str(), n.as_str())).collect();
    assert_eq!((named, s.labels.aboard.len()), (vec![("chest", "Plates")], 0));
    let (at, set) = s.chests.iter().map(|(k, v)| (unkey(*k), v)).find(|c| engine::signal::of(s.world.block(c.0)).is_some()).map(|(b, v)| (b, engine::signal::Signal::read(v))).expect("its switch");
    assert!(set.starts && set.links.len() == 1);
    assert_eq!(BLOCKS.get(s.world.block(Block { pos: at.pos + set.links[0], ..at })).unwrap().name, "chest");
    assert!(!phys::blocked(&s.world, s.clients[1].phys.pos), "nobody stands in a wall");
}

/// A wing that reaches past the launch pad stays behind, and the checklist says so before the lift-off; what else touches the ship is no part of it.
#[test]
fn a_part_off_the_launch_pad_is_told_of() {
    let line = |wing: std::ops::RangeInclusive<i32>, off: &str| {
        let (mut s, l) = server_with(1);
        let helm = built(&mut s);
        // (the hull's wall is three blocks from the helm on that side, the pad's edge five)
        for y in wing {
            s.world.set_block(Block { pos: helm.pos + IVec3::new(0, y, 0), ..helm }, BLOCKS.id(if y > 4 { off } else { "ship hull" }));
        }
        l[0].send(ToServer::Use(helm));
        run(&mut s, 0.2);
        assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
        let list = drain(&l[0]).into_iter().filter_map(|m| if let ToClient::LiftOff(engine::liftoff::Told::List(v)) = m { Some(v) } else { None }).next_back().unwrap();
        list.into_iter().find(|c| c.name == "Whole ship").map(|c| (c.go, c.say))
    };
    let (go, say) = line(3..=7, "ship hull").expect("told");
    assert!(go == engine::liftoff::Go::Care && say.starts_with("3 blocks next to it stand off the launch pad"), "{say}");
    assert_eq!(line(3..=4, "ship hull"), None, "all of it on the pad");
    assert_eq!(line(5..=7, "ship hull"), None, "not joined to it");
    assert_eq!(line(3..=7, "planks"), None, "the way up to it");
}

/// The autopilot takes it to Luna by itself in the trip's minutes, the ones aboard with it, and lands it; it is saved on the way.
#[test]
fn the_autopilot_flies_to_luna_and_lands() {
    // (the standard planet's size: Luna's reach on the tests' small one is under the ship's climb)
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let l: Vec<_> = (0..2)
        .map(|_| {
            let (c, sv) = local();
            tx.send(sv).unwrap();
            c
        })
        .collect();
    s.tick();
    let helm = built(&mut s);
    // a second storey of tanks on its roof
    let tank = BLOCKS.id("fuel tank");
    for x in -3..=1 {
        for y in -2..=2 {
            s.world.set_block(Block { pos: helm.pos + IVec3::new(x, y, 3), ..helm }, tank);
        }
    }
    for o in [IVec3::X, IVec3::Y, IVec3::NEG_X, IVec3::NEG_Y] {
        s.world.set_block(Block { pos: helm.pos + IVec3::new(-1, 0, -2) + o, ..helm }, BLOCKS.id("ship engine"));
    }
    let n = blocks(&s);
    l[0].send(ToServer::Use(helm));
    s.tick();
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    l[0].send(ToServer::Bound(Some(luna as u16)));
    let mut t = 0.0;
    let mut saved = false;
    while !s.ships.is_empty() && t < 900.0 {
        run(&mut s, 1.0);
        t += 1.0;
        if let Some(k) = s.ships.first() {
            let far = s.clients[0].phys.pos.distance(s.clients[1].phys.pos);
            assert!(far < 4.0, "the passenger is left behind at {t} s: {far} m, {k:?}");
            if t as i64 % 30 == 0 {
                println!("{t} s: {:.0} m up over {}, {:.0} m/s, fuel {:.0}, {:?}", s.world.altitude(s.clients[0].phys.pos), s.world.nearest(s.clients[0].phys.pos), k.flight.v.length(), k.flight.fuel, k.to);
            }
        }
        if t == 150.0 {
            // on the way the key that sinks the ship does nothing; its pilot gets up, walks to the chest, takes a plate out of it and puts it back
            // in another slot
            l[0].send(ToServer::Input(Input { down: true, ..Default::default() }));
            run(&mut s, 0.2);
            assert!(s.ships[0].pilot.is_some() && s.clients[0].seat.is_some(), "still in its seat");
            l[0].send(ToServer::Input(Input::default()));
            l[0].send(ToServer::Touch { id: s.ships[0].body, at: s.ships[0].helm.to_array() });
            run(&mut s, 2.0);
            let id = s.ships[0].body;
            assert!(s.ships[0].cross.is_some() && s.ships[0].pilot.is_none() && s.clients[0].seat.is_none() && s.clients[0].phys.on_ground, "up on its feet");
            let r = s.world.rigid.get(id).unwrap();
            let c = r.cells.iter().position(|m| *m == BLOCKS.id("chest")).unwrap() as i32;
            let c = IVec3::new(c % r.dims.x, c / r.dims.x % r.dims.y, c / r.dims.x / r.dims.y);
            drain(&l[0]);
            l[0].send(ToServer::Touch { id, at: c.to_array() });
            run(&mut s, 0.2);
            let told = drain(&l[0]);
            let at = told.iter().find_map(|m| if let ToClient::Opened { at, aboard: Some((b, _)), .. } = m { (*b == id).then_some(*at) } else { None }).expect("it opens");
            assert!(told.iter().all(|m| engine::net::fits(&s.world, m)));
            let slots = |v: &[ToClient]| v.iter().rev().find_map(|m| if let ToClient::Chest { slots, .. } = m { Some(slots.clone()) } else { None });
            assert_eq!(slots(&told).unwrap()[3].unwrap().n, 7);
            let feet = s.clients[0].phys.pos;
            assert!(s.items(0, (Holder::Chest(at), 3), (Holder::Ape, 0), 7) && s.ships[0].chests.is_empty());
            assert!(s.items(0, (Holder::Ape, 0), (Holder::Chest(at), 5), 7));
            assert_eq!(s.ships[0].chests[0].1[5].unwrap().n, 7);
            run(&mut s, 1.5);
            let told = drain(&l[0]);
            assert_eq!(slots(&told).unwrap()[5].unwrap().n, 7);
            assert!(told.iter().any(|m| matches!(m, ToClient::Voyage { to, eta, way, gone, .. } if *to == luna as u16 && *way == [0, luna as u16] && *eta > 10.0 && *gone > 0.0 && *gone < 1.0)), "how long yet");
            assert!(feet.distance(s.clients[0].phys.pos) > 1000.0, "all the while it flies");
        }
        if t == 60.0 {
            let back = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
            assert_eq!(back.ships, s.ships_file());
            assert_eq!(back.ships.flying.len(), 1);
            saved = true;
        }
    }
    let left = s.tanks.values().sum::<f64>();
    println!("{t} s, {left:.0} kg left: {:?}", chat(&l[0]));
    assert!(left > 0.0, "the fuel it said was enough was");
    assert!(saved && s.ships.is_empty());
    assert_eq!(s.world.nearest(s.clients[0].phys.pos), luna);
    assert_eq!(s.world.nearest(s.clients[1].phys.pos), luna);
    assert!((180.0..420.0).contains(&t), "five minutes: {t} s");
    assert_eq!(blocks(&s), n);
    assert!(s.clients.iter().all(|c| c.vitals.dead.is_none()));
}

/// A ship going round Terra just over her air, engines off, goes on doing so and burns nothing; without the speed for it, it falls.
#[test]
fn a_ship_over_the_air_stays_in_orbit() {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let helm = built(&mut s);
    l.send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    // (off the ground: a ship standing stays where it is put)
    l.send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 0.5);
    l.send(ToServer::Input(Input::default()));
    // (its count, and the climb it makes by itself)
    run(&mut s, 25.0);
    // (this world is made without its air)
    s.world.gases = s.world.rows.iter().map(|r| r.gases).collect();
    let c = s.world.bodies[0].centre;
    let up = (s.clients[0].phys.pos - c).normalize();
    assert!(s.air_at(c + up * (s.world.bodies[0].radius + 100.0)).unwrap().rho > 1.0);
    let r = s.world.bodies[0].radius + 2000.0;
    let start = |s: &mut Server, share: f64| {
        let p = c + up * r;
        // (the speed a circle takes against the stars, less what the ground turns by)
        let round = DVec3::Z.cross(up).normalize() * (s.world.gravity(p).length() * r).sqrt() * share;
        s.world.rigid.get_mut(s.ships[0].body).unwrap().pos = p;
        s.ships[0].flight.v = round - crate::ships::turning(&s.world, 0).cross(p - c);
        s.ships[0].flight.fuel
    };
    let fuel = start(&mut s, 1.0);
    // (about 220 s round: eight times)
    let (mut seen, mut far) = (s.clients[0].phys.pos, 0.0);
    for k in 1..=180 {
        run(&mut s, 10.0);
        far += seen.distance(s.clients[0].phys.pos) / (std::f64::consts::TAU * r);
        seen = s.clients[0].phys.pos;
        let h = s.world.altitude(s.clients[0].phys.pos);
        assert!((1980.0..2020.0).contains(&h), "{k}0 s: {h:.0} m up, {:.0} m/s", s.ships[0].flight.v.length());
    }
    assert_eq!(s.ships[0].flight.fuel, fuel);
    assert!(far > 7.0, "{far:.1} times round");
    // stretched, up to 9 km and down again at over 100 m/s: the landing computer leaves it alone, and the helm says so
    start(&mut s, 1.17);
    let mut most = 0.0f64;
    for k in 1..=150 {
        run(&mut s, 5.0);
        let h = s.world.altitude(s.clients[0].phys.pos);
        most = most.max(h);
        assert!(h > 1950.0, "{k}: {h:.0} m");
    }
    let told = drain(&l).into_iter().filter_map(|m| if let ToClient::Helm(Some(h)) = m { h.path } else { None }).last().expect("over the air it says where it goes");
    assert!(most > 7000.0 && told.stays() && (told.low - 2000.0).abs() < 60.0 && (told.high - most as f32).abs() < 150.0, "{most:.0} {told:?}");
    assert_eq!(s.ships[0].flight.fuel, fuel);
    start(&mut s, 0.5);
    let lacks = s.path(s.world.rigid.get(s.ships[0].body).unwrap().pos, s.ships[0].flight.v).unwrap();
    // (its pilot up from the seat, it goes on round; nobody aboard, it comes down)
    start(&mut s, 1.0);
    run(&mut s, 0.1);
    let id = s.ships[0].body;
    l.send(ToServer::Touch { id, at: s.ships[0].helm.to_array() });
    run(&mut s, 60.0);
    assert!(s.ships[0].pilot.is_none() && !s.ships[0].landing && s.ships[0].flight.fuel == fuel, "{:?}", chat(&l));
    let h = s.world.altitude(s.clients[0].phys.pos);
    assert!((1950.0..2050.0).contains(&h), "{h}");
    s.clients[0].spectator = true;
    run(&mut s, 30.0);
    assert!(!s.ships[0].landing && s.ships[0].cross.is_none(), "one just outside finds it still there");
    run(&mut s, 35.0);
    assert!(s.ships[0].landing || s.ships[0].cross.is_some());
    (s.clients[0].spectator, s.ships[0].landing, s.ships[0].cross) = (false, false, None);
    s.sit_helm(0, 0);
    start(&mut s, 0.5);
    assert!(!lacks.stays() && (150.0..200.0).contains(&lacks.lacks), "{lacks:?}");
    run(&mut s, 10.0);
    let h = s.world.altitude(s.clients[0].phys.pos);
    assert!(h < 1700.0, "half the speed does not hold it up: {h:.0} m");
}

/// Match speed: looking at another ship it goes as that one goes; looking at nothing, or asked with the other gone, it stands still over the
/// ground; asked again, a new hand on the stick or a trip lets go.
#[test]
fn a_ship_stops_beside_what_its_pilot_looks_at() {
    let (mut s, l) = server_with(1);
    let helm = built(&mut s);
    l[0].send(ToServer::Use(helm));
    s.tick();
    l[0].send(ToServer::Match);
    s.tick();
    assert!(s.ships[0].beside().is_none(), "not on the pad");
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 0.5);
    l[0].send(ToServer::Input(Input::default()));
    run(&mut s, 25.0);
    let c = s.world.bodies[0].centre;
    let up = (s.clients[0].phys.pos - c).normalize();
    let ahead = up.any_orthonormal_vector();
    let p = c + up * (s.world.bodies[0].radius + 3000.0);
    let mine = s.ships[0].body;
    s.world.rigid.get_mut(mine).unwrap().pos = p;
    s.ships[0].flight.v = ahead * -60.0;
    s.ships[0].flight.fuel = s.ships[0].craft.tank;
    // another ship 300 m ahead, passing at 50 m/s
    let v = ahead.cross(up) * 50.0;
    let (dims, cells) = { let b = s.world.rigid.get(mine).unwrap(); (b.dims, b.cells.clone()) };
    let other = s.world.rigid.spawn(dims, cells, p + ahead * 300.0, glam::DQuat::IDENTITY, false);
    let mut o = s.ships[0].clone();
    (o.body, o.pilot, o.flight.v) = (other, None, v);
    s.ships.push(o);
    // (the stick held as it is asked does not end it)
    l[0].send(ToServer::Input(Input { mv: [1.0, 0.0], fwd: ahead.as_vec3().to_array(), ..Default::default() }));
    s.tick();
    l[0].send(ToServer::Match);
    s.tick();
    assert_eq!(s.ships[0].beside(), Some(ship::Beside::Ship));
    l[0].send(ToServer::Input(Input { fwd: ahead.as_vec3().to_array(), ..Default::default() }));
    run(&mut s, 25.0);
    let (a, b) = (s.ships[0].flight.v, s.ships[1].flight.v);
    println!("{a:.2} beside {b:.2}");
    assert!(b.length() > 30.0 && a.distance(b) < 1.0, "{a} beside {b}");
    // the other gone, it is let go, and asked again it stands still over the ground
    s.world.rigid.list.retain(|b| b.id != other);
    run(&mut s, 0.1);
    assert_eq!(s.ships[0].beside(), None);
    l[0].send(ToServer::Match);
    run(&mut s, 15.0);
    assert_eq!(s.ships[0].beside(), Some(ship::Beside::Ground));
    assert!(s.ships[0].flight.v.length() < 0.5, "{}", s.ships[0].flight.v);
    let at = s.world.rigid.get(mine).unwrap().pos;
    run(&mut s, 5.0);
    assert!(s.world.rigid.get(mine).unwrap().pos.distance(at) < 3.0);
    // asked again it lets go, whatever it was beside, and a new hand on the stick ends it
    l[0].send(ToServer::Match);
    s.tick();
    assert_eq!(s.ships[0].beside(), None);
    l[0].send(ToServer::Match);
    run(&mut s, 0.2);
    assert!(s.ships[0].beside().is_some());
    l[0].send(ToServer::Input(Input { mv: [1.0, 0.0], ..Default::default() }));
    run(&mut s, 0.2);
    assert_eq!(s.ships[0].beside(), None);
}

/// Flown by hand (bugs/2026-12-23, "cant really fly since i cant controll yaw and pitch"): the keys turn the ship and let go it stays so; held
/// retrograde it turns round and a burn brakes it; a turn by hand ends the hold; near the ground, or falling too fast to stop, the computer has it back.
#[test]
fn a_pilot_turns_the_ship_by_hand_and_holds_retrograde() {
    use engine::attitude::Hold;
    let (mut s, l) = server_with(1);
    let helm = built(&mut s);
    let l = &l[0];
    l.send(ToServer::Use(helm));
    s.tick();
    l.send(ToServer::Steer(Some(Hold::Still)));
    s.tick();
    assert_eq!(s.ships[0].steer, None, "not on the pad");
    l.send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 0.5);
    l.send(ToServer::Input(Input::default()));
    run(&mut s, 25.0);
    let (c, id) = (s.world.bodies[0].centre, s.ships[0].body);
    let up = (s.clients[0].phys.pos - c).normalize();
    let r = s.world.bodies[0].radius + 4000.0;
    let p = c + up * r;
    let ahead = DVec3::Z.cross(up).normalize();
    s.world.rigid.get_mut(id).unwrap().pos = p;
    s.ships[0].flight.v = ahead * 100.0 - crate::ships::turning(&s.world, 0).cross(p - c);
    s.ships[0].flight.fuel = s.ships[0].craft.tank;
    l.send(ToServer::Steer(Some(Hold::Still)));
    run(&mut s, 1.0);
    let axis = |s: &Server| s.world.rigid.get(id).unwrap().rot * DVec3::Z;
    let up_at = |s: &Server| (s.world.rigid.get(id).unwrap().pos - c).normalize();
    assert!(axis(&s).angle_between(up_at(&s)) < 0.1, "nothing asked, it stays as it was");
    // tipped by hand over a radian, then still there (its horizon turns under it)
    l.send(ToServer::Input(Input { mv: [1.0, 0.0], ..Default::default() }));
    run(&mut s, 4.0);
    l.send(ToServer::Input(Input::default()));
    run(&mut s, 2.0);
    let left = axis(&s);
    assert!(left.angle_between(up_at(&s)) > 0.8, "{}", left.angle_between(up_at(&s)));
    let look = s.clients[0].phys.fwd;
    assert!(look.dot(left).abs() < 0.1, "the pilot's look goes with the ship: {}", look.dot(left));
    run(&mut s, 3.0);
    assert!(axis(&s).angle_between(left) < 0.02);
    // retrograde: about, and the engines brake it
    let way = |s: &Server| s.path_speed(0);
    l.send(ToServer::Steer(Some(Hold::Retrograde)));
    run(&mut s, 12.0);
    assert!(axis(&s).angle_between(-way(&s)) < 0.05, "{}", axis(&s).angle_between(-way(&s)));
    let told = drain(l).into_iter().filter_map(|m| if let ToClient::Helm(Some(h)) = m { Some(h) } else { None }).last().unwrap();
    assert!(told.steer == Some(Hold::Retrograde) && (DVec3::from_array(told.way.map(|x| x as f64)) - way(&s)).length() < 5.0);
    let (v, fuel) = (way(&s).length(), s.ships[0].flight.fuel);
    l.send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 1.0);
    l.send(ToServer::Input(Input::default()));
    s.tick();
    println!("{v:.0} m/s braked to {:.0}", way(&s).length());
    assert!(way(&s).length() < v - 15.0 && s.ships[0].flight.fuel < fuel);
    l.send(ToServer::Input(Input { mv: [0.0, 1.0], ..Default::default() }));
    run(&mut s, 0.2);
    assert_eq!(s.ships[0].steer, Some(Hold::Still), "a turn by hand ends the hold");
    // left alone it falls, upside down or not: the computer takes it back in time and it comes down whole
    l.send(ToServer::Input(Input::default()));
    s.world.rigid.get_mut(id).unwrap().pos = c + up_at(&s) * (s.world.bodies[0].radius + 1200.0);
    s.ships[0].flight.v = up_at(&s) * -60.0;
    s.ships[0].flight.fuel = s.ships[0].craft.tank;
    let mut fell = 0.0f64;
    for _ in 0..600 {
        run(&mut s, 0.1);
        fell = fell.max(s.ships.first().map_or(0.0, |x| x.flight.v.length()));
        if s.ships.first().is_none_or(|x| x.steer.is_none()) {
            break;
        }
    }
    println!("fell at {fell:.0} m/s");
    assert!(s.ships[0].steer.is_none() && fell > 50.0, "{fell}");
    assert!(chat(l).iter().any(|c| c.contains("The computer")));
    l.send(ToServer::Input(Input { down: true, ..Default::default() }));
    run(&mut s, 60.0);
    assert!(s.clients[0].vitals.dead.is_none() && s.ships.first().is_none_or(|x| x.flight.v.length() < 6.0));
}

/// A fast crash (the developer, 2026-12-23): the ship breaks into pieces, more the harder it strikes, that come to rest as blocks with none lost; its
/// cargo lies about, a crater is dug and told; its pilot, who survives in creative, stands clear of it. A rough landing does none of it.
#[test]
fn a_fast_crash_breaks_the_ship_and_loses_nothing() {
    for (speed, broken, landing) in [(12.0, false, false), (25.0, true, false), (90.0, true, false), (30.0, false, true)] {
        let (mut s, l) = server_with(1);
        let helm = built(&mut s);
        let l = &l[0];
        l.send(ToServer::Use(helm));
        s.tick();
        l.send(ToServer::Input(Input { jump: true, ..Default::default() }));
        run(&mut s, 0.5);
        l.send(ToServer::Input(Input::default()));
        run(&mut s, 25.0);
        let id = s.ships[0].body;
        let up = (s.clients[0].phys.pos - s.world.bodies[0].centre).normalize();
        // (away from the pad, out of propellant, a few metres up)
        let to = s.world.rigid.get(id).unwrap().pos + up.any_orthonormal_vector() * 60.0;
        let under = engine::edit::aim(&s.world, to, -up, 500.0).map(|h| s.world.block_centre(h.0)).unwrap();
        let keel = { let b = s.world.rigid.get(id).unwrap(); engine::ship::shell(b).iter().map(|c| (b.to_world(*c) - b.pos).dot(up)).fold(0.0, f64::min) };
        s.world.rigid.get_mut(id).unwrap().pos = under + up * (3.0 - keel);
        let b = s.world.rigid.get(id).unwrap().clone();
        let mut had = std::collections::BTreeMap::new();
        b.cells.iter().filter(|m| **m != AIR).for_each(|m| *had.entry(*m).or_insert(0i64) += 1);
        let count = |s: &Server, m: u16| s.world.edits.iter().flat_map(|e| e.1.values()).filter(|x| **x == m).count() as i64;
        let before: Vec<(u16, i64)> = had.keys().map(|m| (*m, count(&s, *m))).collect();
        // (landing itself with propellant left it never breaks, whatever it meets)
        s.ships[0].landing = landing;
        if !landing {
            s.ships[0].flight.fuel = 0.0;
        }
        s.ships[0].flight.v = up * -speed;
        let iron = engine::items::ITEMS.named("iron ingot").unwrap();
        let chest = (0..b.cells.len()).find(|k| b.cells[*k] != AIR).map(|k| IVec3::new(k as i32 % b.dims.x, k as i32 / b.dims.x % b.dims.y, k as i32 / (b.dims.x * b.dims.y))).unwrap();
        s.ships[0].chests.push((chest, vec![Some(engine::items::Stack::new(iron, 40))]));
        // (and something that lay on its floor)
        let copper = engine::items::ITEMS.named("copper ingot").unwrap();
        let floor = s.world.rigid.get(id).unwrap().to_world((s.ships[0].helm - IVec3::X).as_dvec3() + 0.5);
        s.let_go(floor, DVec3::ZERO, vec![engine::items::Stack::new(copper, 7)], (9, u64::MAX), 0);
        drain(l);
        let mut slow = 0.0f64;
        for _ in 0..1200 {
            let t = std::time::Instant::now();
            s.tick();
            slow = slow.max(t.elapsed().as_secs_f64() * 1000.0);
        }
        let told = drain(l).into_iter().filter_map(|m| if let ToClient::Events(e) = m { Some(e) } else { None }).flatten().find_map(|e| if let engine::events::Event::Crash { at, speed, .. } = e { Some((at, speed)) } else { None });
        println!("{speed} m/s: told {told:?}, slowest tick {slow:.0} ms, {} bodies left", s.world.rigid.list.iter().filter(|b| b.loose.is_none()).count());
        assert_eq!(told.is_some(), broken, "{speed}");
        assert_eq!(s.ships.is_empty() && told.is_some(), broken);
        if !broken {
            continue;
        }
        for (m, was) in before {
            let lying = s.world.rigid.list.iter().filter(|b| b.loose.is_none()).flat_map(|b| b.cells.iter()).filter(|c| **c == m).count() as i64;
            // (what gives way to nothing under it drops as its item)
            let dropped: i64 = s.world.rigid.loose().iter().filter(|x| x.1.stack.item == BLOCKS.get(m).and_then(|d| d.drops).unwrap_or(m)).map(|x| x.1.stack.n as i64).sum();
            assert!(count(&s, m) - was + lying + dropped == had[&m], "{speed} m/s: {} {} + {lying} + {dropped} of {}", BLOCKS.get(m).unwrap().name, count(&s, m) - was, had[&m]);
        }
        let drawn = |m: &u16| engine::ship::let_down(*m) != *m;
        assert!(!s.world.edits.iter().flat_map(|e| e.1.values()).any(drawn) && !s.world.rigid.list.iter().flat_map(|b| &b.cells).any(drawn), "its legs lie there let down");
        assert!(s.world.rigid.loose().iter().any(|x| x.1.stack.item == iron && x.1.stack.n == 40), "its cargo lies there");
        let lies = s.world.rigid.list.iter().find(|b| b.loose.is_some_and(|x| x.stack.item == copper)).expect("what lay loose in it is not lost").pos;
        assert!(lies.distance(under) < 25.0 && !BLOCKS.solid(s.world.block(s.world.block_at(lies))), "{speed} m/s: {} m from the wreck", lies.distance(under));
        assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].seat.is_none());
        assert!(!phys::blocked(&s.world, s.clients[0].phys.pos), "its pilot stands free");
    }
}

/// What a crash of the largest ship costs: `cargo test --release -p server a_big_wreck -- --ignored --nocapture`.
#[test]
#[ignore]
fn a_big_wreck_costs() {
    let (mut s, l) = server_with(1);
    let helm = built(&mut s);
    l[0].send(ToServer::Use(helm));
    s.tick();
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 0.5);
    l[0].send(ToServer::Input(Input::default()));
    run(&mut s, 25.0);
    let old = s.world.rigid.get(s.ships[0].body).unwrap().clone();
    let d = IVec3::new(20, 20, 36);
    let stone = BLOCKS.id("iron");
    let edge = |c: IVec3| (0..3).any(|a| c[a] == 0 || c[a] == d[a] - 1) || c.z % 9 == 0;
    let cells: Vec<u16> = (0..d.x * d.y * d.z).map(|k| IVec3::new(k % d.x, k / d.x % d.y, k / (d.x * d.y))).map(|c| if edge(c) { stone } else { AIR }).collect();
    let n = cells.iter().filter(|c| **c != AIR).count();
    let up = (old.pos - s.world.bodies[0].centre).normalize();
    let id = s.world.rigid.spawn(d, cells, old.pos + up.any_orthonormal_vector() * 60.0 + up * 20.0, old.rot, false);
    s.world.rigid.remove(old.id);
    (s.ships[0].body, s.ships[0].flight.fuel, s.ships[0].flight.v) = (id, 0.0, up * -90.0);
    s.ships[0].shell = engine::ship::shell(s.world.rigid.get(id).unwrap());
    let mut all = Vec::new();
    for _ in 0..800 {
        let t = std::time::Instant::now();
        s.tick();
        all.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let left = s.world.rigid.list.iter().filter(|b| b.debris).count();
    let slow = all.iter().filter(|t| **t > 25.0).count();
    all.sort_by(f64::total_cmp);
    println!("{n} blocks: slowest ticks {:.0?} ms, {slow} over 25 ms, {left} pieces still moving", &all[all.len() - 5..]);
    assert!(s.ships.is_empty());
}

/// What was dropped in a ship before it lifts off lies on its floor in the air, and in its cabin where it stands again.
#[test]
fn what_lies_in_a_ship_is_in_it_still_where_it_lands() {
    let (mut s, l) = server_with(1);
    let helm = built(&mut s);
    let iron = engine::items::ITEMS.named("iron ingot").unwrap();
    let cell = Block { pos: helm.pos - IVec3::X, ..helm };
    s.lay(cell, vec![engine::items::Stack::new(iron, 9)], (9, u64::MAX));
    run(&mut s, 1.0);
    l[0].send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
    s.ships[0].launch = Default::default();
    let lies = |s: &Server| s.world.rigid.list.iter().find(|b| b.loose.is_some_and(|x| x.stack.item == iron)).map(|b| b.pos);
    let from = s.world.rigid.get(s.ships[0].body).unwrap().to_local(lies(&s).unwrap());
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 6.0);
    let up = s.world.rigid.get(s.ships[0].body).unwrap().to_local(lies(&s).unwrap());
    assert!(up.distance(from) < 0.5 && s.world.altitude(lies(&s).unwrap()) > 10.0, "{from} then {up}, {} m up", s.world.altitude(lies(&s).unwrap()));
    s.clients[0].vitals.dead = Some("a test".into());
    let mut t = 0;
    while !s.ships.is_empty() && t < 180 {
        run(&mut s, 1.0);
        t += 1;
    }
    run(&mut s, 3.0);
    let (at, seat) = (lies(&s).unwrap(), s.clients[0].phys.pos);
    let under = s.world.block(s.world.block_at(at - phys::up(&s.world, at) * 0.5));
    assert!(s.ships.is_empty() && at.distance(seat) < 5.0, "landed after {t} s: {} m off", at.distance(seat));
    assert!(BLOCKS.get(under).is_some_and(|d| d.name.contains("hull")), "on the cabin's floor: {:?}", BLOCKS.get(under).map(|d| &d.name));
}

/// The review of 2026-12-22: a ship too wide is refused, not a crash; one who leaves the server in flight comes back aboard; a battery keeps
/// its charge; a dead pilot's helm is let go and the ship lands; a tank that stands alone takes its propellant with it.
#[test]
fn a_ship_keeps_its_people_and_its_charge_and_lands_without_its_pilot() {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(256, 32, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let join = |s: &mut Server, name: &str| {
        let (c, sv) = local();
        tx.send(sv).unwrap();
        c.send(ToServer::hello(name.into()));
        run(s, 0.2);
        c
    };
    let (ann, bob) = (join(&mut s, "ann"), join(&mut s, "bob"));
    let helm = built(&mut s);
    let b = |x: i32, y: i32, z: i32| Block { pos: helm.pos + IVec3::new(x, y, z), ..helm };
    s.world.set_block(b(0, 1, 0), BLOCKS.id("lead-acid battery"));
    s.elec.stored.insert(key(b(0, 1, 0)), 1000.0);
    // a beam out of both sides: under 64 steps from the cockpit each way, over 64 m in all
    let beam: Vec<Block> = (-42..=40).filter(|x| !(-4..=2).contains(x)).chain([-4, 2]).map(|x| b(x, 0, 0)).collect();
    for c in &beam {
        s.world.set_block(*c, BLOCKS.id("ship hull"));
        s.world.set_block(Block { pos: IVec3::new(c.pos.x, c.pos.y, helm.pos.z - 3), ..*c }, BLOCKS.id("launch pad"));
    }
    chat(&ann);
    ann.send(ToServer::Use(helm));
    s.tick();
    let said = faults(&ann);
    assert!(s.ships.is_empty() && said.iter().any(|t| t.contains("at most 64 m")), "{said:?}");
    for c in &beam {
        s.world.set_block(*c, AIR);
    }
    run(&mut s, 0.6);
    ann.send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&ann));
    ann.send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 6.0);
    drop(bob);
    run(&mut s, 5.0);
    assert!(s.absent.contains_key("bob") && s.ships[0].riders.contains_key("bob"));
    let bob = join(&mut s, "bob");
    let i = s.clients.iter().position(|c| c.player.name == "bob").unwrap();
    let ship = s.world.rigid.get(s.ships[0].body).unwrap();
    assert!(ship.aboard(ship.to_local(s.clients[i].phys.pos)), "back aboard: {:?}", ship.to_local(s.clients[i].phys.pos));
    let a = s.clients.iter().position(|c| c.player.name == "ann").unwrap();
    s.clients[a].vitals.dead = Some("a test".into());
    drain(&ann);
    s.tick();
    assert!(drain(&ann).iter().any(|m| matches!(m, ToClient::Helm(None))), "told the helm is let go");
    assert!(s.ships[0].pilot.is_none());
    let mut t = 0;
    while !s.ships.is_empty() && t < 180 {
        run(&mut s, 1.0);
        t += 1;
    }
    assert!(s.ships.is_empty(), "nobody at the helm, it lands");
    assert_eq!(s.elec.stored.values().copied().collect::<Vec<_>>(), [1000.0]);
    let tank = *s.tanks.keys().next().unwrap();
    let at = Block { body: tank.0, face: tank.1, pos: IVec3::new(tank.2, tank.3, tank.4) };
    s.note_ships(&[(at, AIR)]);
    assert!(s.tanks.contains_key(&tank), "it still stands");
    s.world.set_block(at, AIR);
    s.note_ships(&[(at, AIR)]);
    assert!(!s.tanks.contains_key(&tank));
    drop(bob);
}

/// Tanks that touch are one tank (the developer, 2026-12-23): its fuel lies at its bottom, and a block dug out of it leaves its fuel to the rest,
/// as far as that has room.
#[test]
fn tanks_that_touch_hold_as_one() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&s);
    let b = |x: i32, y: i32, z: i32| Block { pos: air.pos + IVec3::new(x, y, 12 + z), ..air };
    let tank = BLOCKS.id("fuel tank");
    // an L of two storeys, six blocks
    let cells: Vec<Block> = (0..2).flat_map(|z| [b(0, 0, z), b(1, 0, z), b(0, 1, z)]).collect();
    for c in &cells {
        s.world.set_block(*c, tank);
    }
    s.clients[0].phys.pos = s.world.block_centre(b(1, 1, 0));
    let can = ITEMS.named("propellant canister").unwrap();
    (s.clients[0].slots[0], s.clients[0].hand) = (Some(Stack::new(can, 16)), 0);
    s.fill_tank(0, b(1, 0, 1));
    let has = |s: &Server, c: Block| s.tanks.get(&key(c)).copied().unwrap_or(0.0);
    let storey = |k: usize| cells[k * 3..k * 3 + 3].iter().map(|c| has(&s, *c)).sum::<f64>();
    assert_eq!((storey(0), storey(1)), (3000.0, 1000.0), "the lowest first");
    let mut dig = |c: Block| {
        s.world.set_block(c, AIR);
        s.note_ships(&[(c, AIR)]);
        s.tanks.values().sum::<f64>()
    };
    assert_eq!(dig(b(0, 1, 0)), 4000.0, "the rest of the tank takes it");
    assert_eq!(dig(b(0, 1, 1)), 4000.0);
    assert_eq!(dig(b(0, 0, 1)), 3000.0, "three blocks hold no more");
    assert_eq!(dig(b(0, 0, 0)), 2000.0);
    assert_eq!((dig(b(1, 0, 0)), dig(b(1, 0, 1))), (1000.0, 0.0), "the last one takes its own with it");
    // two of a row gone in one tick, a blast's: the far one's fuel too goes to the rest
    let row = [0, 1, 2, 3].map(|x| b(x, 0, 0));
    row.iter().for_each(|c| s.world.set_block(*c, tank));
    (s.tanks.insert(key(row[0]), 700.0), s.tanks.insert(key(row[1]), 600.0));
    let gone = [(row[0], AIR), (row[1], AIR)];
    gone.iter().for_each(|c| s.world.set_block(c.0, AIR));
    s.note_ships(&gone);
    assert_eq!(s.tanks.values().sum::<f64>(), 1300.0);
}

/// A large engine and a large tank form out of their pieces, tanks that touch fill as one from a stack, and the ship they lift stands on
/// them still formed after it turned in flight.
#[test]
fn large_parts_form_fill_and_fly() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    let b = |o: IVec3| Block { pos: air.pos + IVec3::new(0, 0, 12) + o, ..air };
    let id = |n: &str| BLOCKS.id(n);
    let mut placed = Vec::new();
    for x in -4i32..=4 {
        for y in -4i32..=4 {
            s.world.set_block(b(IVec3::new(x, y, -1)), id("launch pad"));
            let wide = x.abs().max(y.abs());
            for z in 0..10 {
                let m = match z {
                    0..3 if wide <= 1 => if (x, y, z) == (0, 0, 0) { "large ship engine interface" } else { "engine frame" },
                    3..6 if wide <= 1 => if (x, y, z) == (0, 0, 3) { "large fuel tank interface" } else { "tank plate" },
                    6 | 9 if wide <= 2 => "ship hull",
                    7..9 if wide == 2 => "ship hull",
                    _ => continue,
                };
                placed.push((b(IVec3::new(x, y, z)), id(m)));
            }
        }
    }
    for (at, m) in &placed {
        s.world.set_block(*at, *m);
    }
    s.boilers(&mut placed);
    let count = |s: &Server, n: &str| s.snapshot().edits.iter().filter(|e| e.1 == id(n)).count();
    let formed = |s: &Server| ["large ship engine", "large ship engine frame", "large fuel tank", "large fuel tank wall"].map(|n| count(s, n));
    assert_eq!(formed(&s), [1, 26, 1, 26]);
    let helm = b(IVec3::new(1, 0, 7));
    s.world.set_block(helm, id("cockpit"));
    // the pad under a side of the engine gone, it would be cut in two: no lift-off (a gap of one block alone is taken for pad)
    let gap = [IVec3::new(0, 1, -1), IVec3::new(1, 1, -1)].map(b);
    gap.iter().for_each(|c| s.world.set_block(*c, AIR));
    s.clients[0].creative = true;
    s.clients[0].phys.pos = s.world.block_centre(b(IVec3::new(0, 0, 7)));
    run(&mut s, 0.6);
    chat(&l[0]);
    l[0].send(ToServer::Use(helm));
    s.tick();
    let lines = faults(&l[0]);
    assert!(s.ships.is_empty() && lines.iter().any(|t| t.contains("not all aboard")), "{lines:?}");
    gap.iter().for_each(|c| s.world.set_block(*c, id("launch pad")));
    run(&mut s, 0.6);
    // a stack poured on one side of the tank
    s.clients[0].phys.pos = s.world.block_centre(b(IVec3::new(2, 0, 4)));
    let can = ITEMS.named("propellant canister").unwrap();
    (s.clients[0].slots[0], s.clients[0].hand) = (Some(Stack::new(can, 16)), 0);
    s.fill_tank(0, b(IVec3::new(1, 0, 4)));
    let empty = Stack::new(ITEMS.named("empty canister").unwrap(), 16);
    assert_eq!((s.clients[0].slots[0], s.tanks.values().sum::<f64>()), (Some(empty), 4000.0));
    s.clients[0].phys.pos = s.world.block_centre(b(IVec3::new(0, 0, 7)));
    s.clients[0].creative = true;
    run(&mut s, 0.6);
    chat(&l[0]);
    l[0].send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
    assert!((s.ships[0].craft.thrust, s.ships[0].craft.tank) == (7770e3, 27000.0));
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, FIRST_S as f64 + 3.0);
    // a quarter turn of the body on its own up
    let id_of = s.ships[0].body;
    let body = s.world.rigid.get_mut(id_of).unwrap();
    body.rot *= glam::DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2);
    l[0].send(ToServer::Input(Input { down: true, ..Default::default() }));
    for _ in 0..120 {
        run(&mut s, 0.5);
        if s.ships.is_empty() {
            break;
        }
    }
    assert!(s.ships.is_empty(), "it never settled: {:?}", chat(&l[0]));
    run(&mut s, 0.3);
    assert_eq!(formed(&s), [1, 26, 1, 26]);
}

/// Life support keeps the closed cabin's air in flight out of its oxygen tank; a hole in the wall loses it, and landed the cabin is still
/// full, not filled anew.
#[test]
fn life_support_keeps_the_cabin_in_flight() {
    let (mut s, l) = server_with(1);
    let helm = built(&mut s);
    let unit = Block { pos: helm.pos + IVec3::new(0, -1, 0), ..helm };
    s.world.set_block(unit, BLOCKS.id("ship life support"));
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[0] = Some(Stack::new(ITEMS.named("oxygen tank").unwrap(), 1));
    s.chests.insert(key(unit), slots);
    run(&mut s, 2.0);
    // 3 x 3 x 2 cells less the cockpit, the chest and the unit
    assert_eq!(s.rooms.get(&key(unit)).map(|r| r.len()), Some(15));
    let filled = s.chests[&key(unit)][0].unwrap().payload;
    chat(&l[0]);
    l[0].send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 3.0);
    let lines = chat(&l[0]);
    assert!(s.clients[0].aired && lines.iter().any(|t| t.contains("The cabin has air")), "{lines:?}");
    // one who is not creative breathes: half a kilogram in 20 minutes
    s.clients[0].creative = false;
    let left = |s: &Server| s.ships[0].chests.iter().find_map(|c| c.1.first().copied().flatten().filter(|t| ITEMS.name(t.item) == "oxygen tank")).unwrap().payload;
    let from = left(&s);
    assert_eq!(from, filled, "the cabin's air came along");
    l[0].send(ToServer::Input(Input::default()));
    for _ in 0..120 {
        s.ships[0].flight.fuel = 3000.0;
        run(&mut s, 1.0);
    }
    assert_eq!(left(&s) - from, 50);
    s.clients[0].creative = true;
    chat(&l[0]);
    // a hole beside the cabin
    let id = s.ships[0].body;
    let body = s.world.rigid.get_mut(id).unwrap();
    let hole = IVec3::new(0, body.dims.y / 2, body.dims.z - 2);
    let wall = body.cell(hole);
    assert_eq!(wall, BLOCKS.id("ship hull"));
    body.set_cell(hole, AIR);
    run(&mut s, 1.5);
    assert!(!s.clients[0].aired && chat(&l[0]).iter().any(|t| t.to_lowercase().contains("the cabin has a hole")));
    s.world.rigid.get_mut(id).unwrap().set_cell(hole, wall);
    run(&mut s, 1.5);
    assert!(s.clients[0].aired);
    // as a save just loaded has it (its cabin is not in the file), the cabin is not filled anew
    let from = left(&s);
    s.ships[0].cabin.clear();
    run(&mut s, 1.1);
    assert_eq!((s.ships[0].cabin.len(), left(&s)), (15, from));
    l[0].send(ToServer::Input(Input { down: true, ..Default::default() }));
    for _ in 0..80 {
        run(&mut s, 0.5);
        if s.ships.is_empty() {
            break;
        }
    }
    assert!(s.ships.is_empty());
    run(&mut s, 2.0);
    let (at, room) = s.rooms.iter().next().map(|(k, r)| (*k, r.len())).expect("the landed cabin is a room");
    assert_eq!((room, s.chests[&at][0].unwrap().payload), (15, filled * 2 + 50), "filled twice: at first, and after the hole");
}

/// A fusion engine takes fusion cells and nothing else, flies no ship with a kerosene tank, and crosses to Jupiter and lands there.
#[test]
fn a_fusion_ship_reaches_jupiter() {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let (_, air) = on_land(&s);
    let b = |o: IVec3| Block { pos: air.pos + IVec3::new(0, 0, 12) + o, ..air };
    let id = |n: &str| BLOCKS.id(n);
    let mut placed = Vec::new();
    for (x, y) in (-4i32..=4).flat_map(|x| (-4i32..=4).map(move |y| (x, y))) {
        s.world.set_block(b(IVec3::new(x, y, -1)), id("launch pad"));
        for z in 0..7 {
            let m = match (z, x.abs().max(y.abs())) {
                (0..3, 0..=1) => if (x, y, z) == (0, 0, 0) { "fusion ship engine interface" } else { "engine frame" },
                (3 | 6, 0..=2) | (4..6, 2) => "ship hull",
                _ => continue,
            };
            placed.push((b(IVec3::new(x, y, z)), id(m)));
        }
    }
    for (at, m) in &placed {
        s.world.set_block(*at, *m);
    }
    s.boilers(&mut placed);
    let (helm, tank) = (b(IVec3::new(1, 0, 4)), b(IVec3::new(-1, 0, 4)));
    s.world.set_block(helm, id("cockpit"));
    s.world.set_block(tank, id("fuel tank"));
    // cells poured in on any side of it; canisters are not for it
    let hold = |s: &mut Server, n: &str, k: u16| (s.clients[0].slots[0], s.clients[0].hand) = (Some(Stack::new(ITEMS.named(n).unwrap(), k)), 0);
    s.clients[0].phys.pos = s.world.block_centre(b(IVec3::new(2, 0, 1)));
    let side = b(IVec3::new(1, 0, 1));
    hold(&mut s, "propellant canister", 4);
    s.fill_tank(0, side);
    assert_eq!(s.tanks.values().sum::<f64>(), 0.0);
    run(&mut s, 0.6);
    for _ in 0..3 {
        hold(&mut s, "fusion cell", 9);
        s.fill_tank(0, side);
        assert_eq!(s.clients[0].slots[0].map(|t| (ITEMS.name(t.item), t.n)), Some(("empty fusion cell", 9)));
        run(&mut s, 0.6);
    }
    assert_eq!(s.tanks.values().sum::<f64>(), 324.0);
    s.clients[0].phys.pos = s.world.block_centre(b(IVec3::new(0, 0, 4)));
    chat(&l);
    l.send(ToServer::Use(helm));
    s.tick();
    assert!(s.ships.is_empty() && faults(&l).iter().any(|t| t.contains("two kinds")));
    s.world.set_block(tank, AIR);
    run(&mut s, 0.6);
    l.send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    let jupiter = s.world.rows.iter().position(|r| r.name == "Jupiter").unwrap();
    s.clients[0].creative = true;
    l.send(ToServer::Bound(Some(jupiter as u16)));
    let over = |s: &Server| (s.world.nearest(s.clients[0].phys.pos), s.world.altitude(s.clients[0].phys.pos));
    let mut t = 0.0;
    while (s.ships[0].cross.is_some() || s.ships[0].auto.is_some() || t < 60.0) && t < 1200.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    assert!((820.0..980.0).contains(&t) && over(&s).0 == jupiter, "15 minutes: {t} s, {:?}", chat(&l));
    // there it circles over the clouds for ten minutes, its engines off
    let fuel = s.ships[0].flight.fuel;
    for k in 0..60 {
        // (as when nobody is at the helm)
        s.ships[0].landing = k > 30;
        run(&mut s, 10.0);
        let (b, h) = over(&s);
        assert!(b == jupiter && (2000.0..5000.0).contains(&h), "{k}0 s: {h} m over {b}");
    }
    assert_eq!(s.ships[0].flight.fuel, fuel);
    // without fuel it sinks to where the air bears its hull, and nobody aboard is hurt by the stop
    let air = |s: &Server| s.world.deep_at(s.world.rigid.list[0].pos).unwrap().vel;
    let up = (s.world.rigid.list[0].pos - s.world.bodies[jupiter].centre).normalize();
    let ship = s.ships[0].body;
    let at = s.world.bodies[jupiter].centre + up * (s.world.bodies[jupiter].radius + s.world.hull_floor(jupiter) + 500.0);
    s.world.rigid.list.iter_mut().find(|b| b.id == ship).unwrap().pos = at;
    s.clients[0].phys.pos = at;
    (s.ships[0].landing, s.ships[0].flight.fuel, s.ships[0].flight.v) = (false, 0.0, air(&s) - up * 40.0);
    s.tick();
    s.clients[0].creative = false;
    let mut fast: f64 = 0.0;
    for _ in 0..(20.0 * TICK_HZ) as usize {
        s.tick();
        let sinks = -s.ships[0].flight.v.dot(up);
        if over(&s).1 < s.world.hull_floor(jupiter) + 60.0 && sinks.abs() < 1.0 {
            break;
        }
        fast = fast.max(sinks);
    }
    s.clients[0].creative = true;
    let told = chat(&l);
    println!("{fast:.0} m/s down to {:.0} m, health {}, {told:?}", over(&s).1, s.clients[0].vitals.health);
    assert!(fast > 20.0 && s.clients[0].vitals.dead.is_none() && !told.iter().any(|t| t.contains("crashed")), "{told:?}");
    let high = s.world.bodies[jupiter].centre + up * (s.world.bodies[jupiter].radius + 1400.0);
    s.world.rigid.list.iter_mut().find(|b| b.id == ship).unwrap().pos = high;
    s.clients[0].phys.pos = high;
    // down into its clouds, as deep as the hull holds and no deeper; let go there it hangs in the wind that carries it round
    s.ships[0].flight.fuel = s.ships[0].craft.tank;
    l.send(ToServer::Input(Input { down: true, ..Default::default() }));
    t = 0.0;
    let floor = s.world.hull_floor(jupiter);
    while over(&s).1 > floor + 60.0 && t < 900.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    let told = chat(&l);
    println!("{t} s down to {:.0} m of {floor:.0}, {:.0} kg left: {told:?}", over(&s).1, s.ships[0].flight.fuel);
    assert!(over(&s).1 < floor + 60.0 && told.iter().any(|t| t.starts_with("The hull groans")));
    run(&mut s, 20.0);
    assert!(over(&s).1 > floor - 20.0, "{:?}", over(&s));
    l.send(ToServer::Input(Input::default()));
    run(&mut s, 10.0);
    let (p, v) = (s.world.rigid.list[0].pos, s.ships[0].flight.v);
    let past = (v - s.world.deep_at(p).unwrap().vel).length();
    assert!(v.length() > 200.0 && past < 25.0, "{} m/s, {past} through the air", v.length());
    // and out again by its own engines
    l.send(ToServer::Input(Input { jump: true, ..Default::default() }));
    t = 0.0;
    while over(&s).1 < engine::world::AIR_TOP_M && t < 600.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    println!("{t} s up, {:.0} kg left of {:.0}", s.ships[0].flight.fuel, s.ships[0].craft.tank);
    assert!(over(&s).1 >= engine::world::AIR_TOP_M, "{:?} {:?}", over(&s), chat(&l));
    s.ships[0].flight.fuel = s.ships[0].flight.fuel.max(fuel);
    l.send(ToServer::Input(Input::default()));
    run(&mut s, 0.6);
    // and on to its moon, on what is left
    let callisto = s.world.rows.iter().position(|r| r.name == "Callisto").unwrap();
    l.send(ToServer::Bound(Some(callisto as u16)));
    t = 0.0;
    while !s.ships.is_empty() && t < 1200.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    assert!(s.ships.is_empty() && over(&s).0 == callisto, "{t} s, {:?}: {:?}", over(&s), chat(&l));
    println!("{fuel:.0} kg over Jupiter, {:.0} on Callisto", s.tanks.values().sum::<f64>());
}

/// The ready-made ship as a survival player flies it (tanks and life support filled by hand, no space suit): to Luna, a minute there, and back,
/// unharmed; and what the autopilot says of the way back holds.
#[test]
fn the_ready_made_ship_flies_a_survival_player_to_luna_and_back() {
    to_luna_and_back(|s, l, air| {
        s.clients[0].phys.pos = s.world.block_centre(air);
        l.send(ToServer::Chat("/structure ship".into()));
    });
}

/// The small ship the guide `first-ship` builds, block for block, does the same: what the guide shows a player flies.
#[test]
fn the_guide_s_first_ship_flies_to_luna_and_back() {
    to_luna_and_back(guide_ship);
}

/// And to the two planets the journal sends a player to after Luna, on the same engine.
#[test]
fn the_guide_s_first_ship_flies_to_mars_and_back() {
    there_and_back("Mars", guide_ship);
}
#[test]
fn the_guide_s_first_ship_flies_to_mercury_and_back() {
    there_and_back("Mercury", guide_ship);
}

fn guide_ship(s: &mut Server, _: &Link<ToServer, ToClient>, air: Block) {
    let (all, _) = engine::guides::Guides::load(&std::path::Path::new(&s.data).join("guides"), &BLOCKS);
    let g = all.named("first-ship").unwrap();
    for (c, (m, _)) in g.scene(g.steps.len() - 1, f32::INFINITY).cells {
        s.world.set_block(Block { pos: air.pos + IVec3::new(c[2], c[0], c[1] + 6), ..air }, m);
    }
}

fn to_luna_and_back(build: impl Fn(&mut Server, &Link<ToServer, ToClient>, Block)) {
    there_and_back("Luna", build);
}

/// A ship `build` stands near the cell of air it is given: filled by hand and flown as above.
fn there_and_back(world: &str, build: impl Fn(&mut Server, &Link<ToServer, ToClient>, Block)) {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    let (_, air) = on_land(&s);
    s.clients[0].creative = true;
    build(&mut s, &l, air);
    run(&mut s, 0.5);
    let edits = s.snapshot().edits;
    let all = |n: &str| edits.iter().filter(|e| e.1 == BLOCKS.id(n)).map(|e| e.0).collect::<Vec<_>>();
    let helm = edits.iter().find(|e| engine::ship::is_helm(e.1)).unwrap_or_else(|| panic!("{:?}", chat(&l))).0;
    for t in all("fuel tank") {
        s.tanks.insert(key(t), 1000.0);
    }
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[0] = Some(Stack::new(ITEMS.named("oxygen tank").unwrap(), 1));
    s.chests.insert(key(all("ship life support")[0]), slots);
    let up = phys::up(&s.world, s.world.block_centre(helm));
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: helm.pos - IVec3::X, ..helm }) - up * 0.49;
    s.clients[0].creative = false;
    run(&mut s, 2.0);
    let luna = s.world.rows.iter().position(|r| r.name == world).unwrap();
    // (no map of Luna, no autopilot there, until a probe stands on her)
    if world == "Luna" {
        l.send(ToServer::Use(helm));
        s.tick();
        chat(&l);
        l.send(ToServer::Bound(Some(luna as u16)));
        s.tick();
        let lines = chat(&l);
        assert!(lines.iter().any(|t| t.contains("Luna: No map yet")) && s.ships[0].to.is_none(), "{lines:?}");
        s.space.kept.probe = Some(s.world.block_at(s.world.bodies[luna].centre + DVec3::Z * s.world.bodies[luna].radius));
        l.send(ToServer::Use(helm));
        s.tick();
        run(&mut s, 1.0);
    }
    let (mut helm, mut more) = (helm, 0.0);
    for to in [luna, 0] {
        l.send(ToServer::Use(helm));
        s.tick();
        assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
        chat(&l);
        l.send(ToServer::Bound(Some(to as u16)));
        s.tick();
        let lines = chat(&l);
        assert!(s.ships[0].to.is_some() && lines.iter().any(|t| t.starts_with(&s.world.rows[to].name)), "told to take {more}, {lines:?}");
        more = lines.iter().find_map(|t| t.split("bring ").nth(1)?.split(' ').next()?.parse::<f64>().ok()).unwrap_or(0.0);
        assert!(more > 0.0 || !lines.iter().any(|t| t.contains("One way")), "{lines:?}");
        // (landing it falls and brakes late, and it leaves from right across from its goal without turning to and fro: 61 from Mars and 132 for the ready-made
        // ship before, and Mercury's went up in dithering)
        assert!(more <= 40.0, "{more} canisters more for the way back from {world}");
        assert!(to != 0 || !lines.iter().any(|t| t.contains("One way")), "nobody needs a way back from home: {lines:?}");
        let mut t = 0.0;
        while !s.ships.is_empty() && t < 1800.0 {
            run(&mut s, 1.0);
            t += 1.0;
            // (a meteoroid in the cabin is no matter of the ship's: `tests::dangers`)
            s.ships.iter_mut().for_each(|k| k.hurts = Default::default());
            let v = &s.clients[0].vitals;
            assert!(v.dead.is_none() && v.health == engine::vitals::MAX, "{t} s to {to}: {v:?}, {:?}, {:?}", s.clients[0].felt, chat(&l));
        }
        let c = &s.clients[0];
        assert!(s.ships.is_empty() && s.world.nearest(c.phys.pos) == to, "{t} s, {:?}", chat(&l));
        run(&mut s, 60.0);
        let c = &s.clients[0];
        println!("to {to} in {t} s: take {more} along, {:.0} kg left, {:?} C, core {:?}, health {}", s.tanks.values().sum::<f64>(), c.felt, c.core, c.vitals.health);
        assert!(c.vitals.dead.is_none() && c.vitals.health == engine::vitals::MAX, "{:?}", chat(&l));
        // (not on one load: it said what to take along, and with that in the tanks it flies back)
        let kg = s.tanks.values().sum::<f64>() + more * 250.0;
        if let Some(t) = s.tanks.keys().next().copied().filter(|_| more > 0.0) {
            s.tanks.clear();
            s.tanks.insert(t, kg);
        }
        helm = s.snapshot().edits.iter().find(|e| engine::ship::is_helm(e.1)).unwrap().0;
    }
}

/// The ready-made ship from the pad to Luna or Mars, its engines boosted whenever they can be, by a pilot who keeps out of the red: there in far less time than
/// without, unharmed. With `short` it sets out with little more than the landing takes, boosts that down to the last it may, and still lands softly.
fn boosted_there(world: &str, boost: bool, short: bool) -> (f64, f64) {
    let (mut s, l, luna) = ship_for_luna();
    let to = s.world.rows.iter().position(|r| r.name == world).unwrap();
    if to != luna {
        s.clients[0].creative = true;
    }
    l.send(ToServer::Bound(Some(to as u16)));
    s.tick();
    s.clients[0].creative = false;
    assert!(s.ships[0].to.is_some(), "{:?}", chat(&l));
    let (mut t, mut across, mut dry) = (0.0, false, false);
    while !s.ships.is_empty() && t < 2400.0 {
        let k = &s.ships[0];
        let b = k.trip.boost;
        let on = k.cross.is_some_and(|c| c.from != c.to);
        if on && !across && short {
            let need = |fuel: f64| k.craft.dry * ((s.arrives(&k.craft, k.craft.dry + fuel, to) * 1.3 / (k.craft.thrust / k.craft.flow)).exp() - 1.0);
            let fuel = (0..20).fold(500.0, |f, _| need(f)) + 60.0;
            println!("sets out with {fuel:.0} of {:.0} kg", k.flight.fuel);
            s.ships[0].flight.fuel = fuel.min(s.ships[0].flight.fuel);
        }
        across |= on;
        dry |= s.ships[0].trip.shut == Some(engine::boost::Shut::Dry);
        l.send(ToServer::Input(Input { jump: boost && on && b.heat < b.red() - 0.08, ..Default::default() }));
        run(&mut s, 0.2);
        t += 0.2;
        s.ships.iter_mut().for_each(|k| k.hurts = Default::default());
    }
    let c = &s.clients[0];
    let left = s.tanks.values().sum::<f64>();
    println!("{world}, boost {boost}, short {short}: {t:.0} s, {left:.0} kg left, dry {dry}");
    assert!(s.ships.is_empty() && s.world.nearest(c.phys.pos) == to, "{t} s, {:?}", chat(&l));
    assert!(c.vitals.dead.is_none() && c.vitals.health == engine::vitals::MAX && left > 0.0 && dry == short, "{:?}", chat(&l));
    (t, left)
}

#[test]
fn a_boosted_ship_is_on_luna_sooner() {
    let (t, left) = boosted_there("Luna", false, false);
    let (hot, less) = boosted_there("Luna", true, false);
    assert!(hot < t - 60.0 && less < left && less > 0.5 * left, "{hot} of {t} s, {less} of {left} kg");
}
#[test]
fn a_boosted_ship_is_on_mars_in_half_the_time() {
    assert!(boosted_there("Mars", true, false).0 < 700.0);
}
#[test]
fn a_boost_leaves_what_the_landing_takes() {
    boosted_there("Luna", true, true);
}

/// Venus's air is 90 times Terra's: the ready-made fusion ship climbs out of it slowly, and comes back as the autopilot said it would.
#[test]
fn a_fusion_ship_comes_back_from_venus() {
    venus_and_back(false);
}

/// Boosted all the way there and back as well, its tanks small for what it weighs: sooner, on hardly more.
#[test]
fn a_boosted_fusion_ship_comes_back_from_venus() {
    let (t, left) = venus_and_back(true);
    let (slow, more) = venus_and_back(false);
    assert!(t < slow - 60.0 && left > 0.9 * more, "{t} of {slow} s, {left} of {more} kg left");
}

/// The seconds in flight, both ways, and the propellant left at home.
fn venus_and_back(boost: bool) -> (f64, f64) {
    let mut both = 0.0;
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    let (_, air) = on_land(&s);
    s.clients[0].creative = true;
    s.clients[0].phys.pos = s.world.block_centre(air);
    l.send(ToServer::Chat("/structure fusion-ship".into()));
    run(&mut s, 0.5);
    let venus = s.world.rows.iter().position(|r| r.name == "Venus").unwrap();
    for to in [venus, 0] {
        let helm = s.snapshot().edits.iter().find(|e| engine::ship::is_helm(e.1)).unwrap().0;
        let up = phys::up(&s.world, s.world.block_centre(helm));
        // (full in creative on Terra, then as a survival player)
        s.clients[0].creative = to == venus;
        if to == venus {
            s.clients[0].phys.pos = s.world.block_centre(Block { pos: helm.pos - IVec3::X, ..helm }) - up * 0.49;
        }
        l.send(ToServer::Use(helm));
        s.tick();
        assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
        s.clients[0].creative = false;
        chat(&l);
        l.send(ToServer::Bound(Some(to as u16)));
        s.tick();
        let lines = chat(&l);
        assert!(s.ships[0].to.is_some() && (to == 0 || !lines.iter().any(|t| t.contains("One way"))), "{lines:?}");
        let mut t = 0.0;
        while !s.ships.is_empty() && t < 1500.0 {
            for _ in 0..5 {
                let hot = |k: &crate::ships::Ship| k.cross.is_some() && k.trip.boost.heat < k.trip.boost.red() - 0.08;
                if boost {
                    l.send(ToServer::Input(Input { jump: s.ships.first().is_some_and(hot), ..Default::default() }));
                }
                run(&mut s, 0.2);
            }
            t += 1.0;
            // (as above: no meteoroids)
            s.ships.iter_mut().for_each(|k| k.hurts = Default::default());
            // (bug 2026-12-25_23-39-32: it turned its nose at the ground to brake, on its way up and at its burn's end)
            if let Some((k, way)) = s.ships.first().and_then(|k| Some((k, k.auto.filter(|a| matches!(a.leg, engine::ship::Leg::Rise | engine::ship::Leg::Burn))?.want?))) {
                let q = s.world.rigid.get(k.body).unwrap().pos;
                let dip = way.dot((q - s.world.bodies[s.world.near(q)].centre).normalize());
                assert!(dip > -0.05, "{t} s to {to}: its nose {:.0} degrees under the horizon", -dip.asin().to_degrees());
            }
        }
        let c = &s.clients[0];
        println!("to {to} in {t} s: {:.0} kg left, rho {:?}, {:?} C, health {}", s.tanks.values().sum::<f64>(), s.air_at(c.phys.pos).map(|a| a.rho), c.felt, c.vitals.health);
        assert!(s.ships.is_empty() && s.world.nearest(c.phys.pos) == to && c.vitals.health == engine::vitals::MAX, "{t} s, {:?}", chat(&l));
        both += t;
    }
    (both, s.tanks.values().sum())
}

/// A ship with a block over it gets no count, and its pilot is told why; the block gone, it rises. Shut in once it has left, it says so.
#[test]
fn a_ship_held_down_says_so() {
    let (mut s, l) = server_with(1);
    let helm = built(&mut s);
    // (its roof is two over the cockpit; a gap, or the stone is part of the ship)
    let over = Block { pos: helm.pos + IVec3::new(-1, 0, 4), ..helm };
    s.world.set_block(over, BLOCKS.id("granite"));
    s.tick();
    let from = s.world.altitude(s.clients[0].phys.pos);
    l[0].send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
    let jump = |j| ToServer::Input(Input { jump: j, ..Default::default() });
    l[0].send(jump(true));
    run(&mut s, FIRST_S as f64 + 2.0);
    let up = s.world.altitude(s.clients[0].phys.pos) - from;
    let lines: Vec<String> = drain(&l[0]).into_iter().filter_map(|m| if let ToClient::LiftOff(engine::liftoff::Told::Stopped { why, .. }) = m { Some(why) } else { None }).collect();
    assert!(up < 0.5 && lines.iter().filter(|t| t.contains("over the ship")).count() == 1, "{up} {lines:?}");
    s.world.set_block(over, AIR);
    l[0].send(jump(false));
    run(&mut s, 0.5);
    l[0].send(jump(true));
    run(&mut s, FIRST_S as f64 - 0.5);
    // (put there after the last look at the sky)
    s.world.set_block(over, BLOCKS.id("granite"));
    run(&mut s, 0.45);
    s.ships[0].launch = Default::default();
    run(&mut s, 2.0);
    let lines = chat(&l[0]);
    assert!(s.world.altitude(s.clients[0].phys.pos) - from < 2.5 && lines.iter().filter(|t| t.contains("Something holds the ship down")).count() == 1, "{lines:?}");
    s.world.set_block(over, AIR);
    run(&mut s, 3.0);
    assert!(s.world.altitude(s.clients[0].phys.pos) - from > 5.0);
}

/// What ships cost a tick (`cargo test -p server --lib -- --ignored --nocapture cost_of_ships`): the ready-made one's size and a hollow hull of
/// near 4,000 blocks, climbing, sinking and falling dry near the ground.
#[test]
#[ignore = "a measurement"]
fn cost_of_ships() {
    for side in [7, 26] {
        let (mut s, l) = server_with(1);
        let (_, air) = on_land(&s);
        let b = |o: IVec3| Block { pos: air.pos + IVec3::new(0, 0, 12) + o, ..air };
        for x in 0..side {
            for y in 0..side {
                s.world.set_block(b(IVec3::new(x, y, -1)), BLOCKS.id("launch pad"));
                for z in 0..side {
                    let rim = [x, y, z].iter().any(|v| *v == 0 || *v == side - 1);
                    let m = if (x, y, z) == (2, 2, 1) { "cockpit" } else if z == 0 && x % 4 == 0 && y % 4 == 0 { "ship engine" } else if z == side - 1 { "fuel tank" } else if rim { "ship hull" } else { continue };
                    s.world.set_block(b(IVec3::new(x, y, z)), BLOCKS.id(m));
                }
            }
        }
        let helm = b(IVec3::new(2, 2, 1));
        let at = s.world.block_centre(b(IVec3::new(3, 2, 1)));
        (s.clients[0].phys.pos, s.clients[0].creative) = (at, true);
        let took = |s: &mut Server, what: &str, n: usize| {
            let mut v: Vec<f64> = (0..n)
                .map(|_| {
                    let t = std::time::Instant::now();
                    s.tick();
                    t.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            v.sort_by(f64::total_cmp);
            let ship = s.ships.first().map(|k| (k.flight.v.length(), s.world.rigid.get(k.body).map_or(0, |b| b.cells.iter().filter(|c| **c != AIR).count())));
            println!("{side} m, {what}: p50 {:.2} ms, p90 {:.2}, max {:.2}; (m/s, blocks) {ship:?}", v[n / 2], v[n * 9 / 10], v[n - 1]);
        };
        took(&mut s, "still blocks", 40);
        l[0].send(ToServer::Use(helm));
        took(&mut s, "the lift-off tick", 1);
        println!("{:?}", chat(&l[0]));
        took(&mut s, "standing with its list", 60);
        s.ships[0].launch = Default::default();
        l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
        took(&mut s, "climbing", 400);
        l[0].send(ToServer::Input(Input::default()));
        took(&mut s, "hovering", 100);
        (s.ships[0].flight.fuel, s.ships[0].flight.v) = (0.0, DVec3::ZERO);
        while s.world.altitude(s.clients[0].phys.pos) > 60.0 {
            s.tick();
        }
        took(&mut s, "falling dry", 10);
        took(&mut s, "after", 60);
    }
}

/// A world of the standard size with one player in creative beside the ready-made ship `kind`, and a station of one module over a gantry near
/// it: the server, the player's link, its cockpit and the gantry.
pub(super) fn by_station(kind: &str) -> (Server, Link<ToServer, ToClient>, Block, Block) {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    let (_, air) = on_land(&s);
    s.clients[0].creative = true;
    s.clients[0].phys.pos = s.world.block_centre(air);
    let gantry = Block { pos: air.pos + IVec3::new(-20, 0, 0), ..air };
    s.world.set_block(gantry, BLOCKS.id("launch gantry"));
    println!("{}", s.dock(gantry));
    l.send(ToServer::Chat(format!("/structure {kind}")));
    run(&mut s, 0.5);
    let helm = s.snapshot().edits.iter().find(|e| engine::ship::is_helm(e.1)).unwrap_or_else(|| panic!("{:?}", chat(&l))).0;
    let up = phys::up(&s.world, s.world.block_centre(helm));
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: helm.pos - IVec3::X, ..helm }) - up * 0.49;
    (s, l, helm, gantry)
}

/// The player at `helm`, its ship's tanks as full as `share`, told to go to `to`; what it is told.
fn fly_to(s: &mut Server, l: &Link<ToServer, ToClient>, helm: Block, share: f64, to: u16) -> Vec<String> {
    l.send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(l));
    s.ships[0].flight.fuel = s.ships[0].craft.tank * share;
    s.clients[0].creative = false;
    s.clients[0].aired = true;
    chat(l);
    l.send(ToServer::Bound(Some(to)));
    s.tick();
    chat(l)
}

/// A ship flies to the station by itself, docks beside it, fills its tanks from the station's and no more than it takes from them; its pilot
/// steps into the station and back by the hatch; it is saved docked; and it comes down near the gantry on the same body.
#[test]
fn a_ship_docks_at_the_station_fills_up_and_comes_home() {
    let (mut s, l, helm, gantry) = by_station("ship");
    let kerosene = |s: &Server| s.space.kept.fuel.get("chemical").copied().unwrap_or(0.0);
    s.space.kept.fuel.insert("chemical".into(), 80_000.0);
    let lines = fly_to(&mut s, &l, helm, 0.85, ship::STATION);
    assert!(lines.iter().any(|t| t == "Space station. 2 min"), "{lines:?}");
    let mut t = 0.0;
    while s.ships[0].dock != Dock::Full && t < 300.0 {
        run(&mut s, 1.0);
        t += 1.0;
        assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    }
    let hull = s.world.rigid.get(s.ships[0].body).unwrap().clone();
    let crate::ships::Berth { over, at, .. } = s.berth(&s.ships[0], &hull).unwrap();
    let ship = &s.ships[0];
    println!("docked and full after {t} s, {:.0} m up: {:.0} kg aboard, {:.0} left", s.world.altitude(at), ship.flight.fuel, kerosene(&s));
    assert!((90.0..180.0).contains(&t) && over == 0, "{t} s: {:?}", chat(&l));
    assert!(hull.pos.distance(at) < 0.1);
    // (the developer, 2026-12-23: "it says docked at the space station but i only see a ship hanging in space")
    let st = s.world.rigid.get(s.space.kept.station.as_ref().unwrap().id).unwrap();
    let (mut touch, mut inside) = (0, 0);
    for c in &ship.shell {
        let near = |d: f64| st.solid(st.to_local(hull.to_world(*c) + st.rot * DVec3::X * d).floor().as_ivec3());
        touch += near(1.0) as usize;
        inside += near(0.0) as usize;
    }
    assert!(touch > 0 && inside == 0, "its hull is against the station's tunnel ({touch}) and not in it ({inside})");
    assert!((hull.rot * ship.nose).dot(st.rot * DVec3::X) > 0.999, "its nose is to the station");
    // put behind the station and to its side, it goes round to the tunnel, never through a wall or a wing
    let mut round = s.world.rigid.get(s.space.kept.station.as_ref().unwrap().id).map(|r| r.clone()).unwrap();
    round.shape();
    for from in [DVec3::new(45.0, 3.0, 4.0), DVec3::new(10.0, -20.0, -30.0)] {
        let mut b = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
        b.space.kept = Kept::from_bytes(&s.space.kept.to_bytes()).unwrap();
        let id = b.ships[0].body;
        b.world.rigid.get_mut(id).unwrap().pos = at + round.rot * from;
        let mut t = 0.0;
        while b.ships[0].dock == Dock::Away && t < 120.0 {
            run(&mut b, 0.25);
            t += 0.25;
            let hull = b.world.rigid.get(id).unwrap();
            assert!(!b.ships[0].shell.iter().any(|c| round.solid(round.to_local(hull.to_world(*c)).floor().as_ivec3())), "{t} s from {from}: through the station");
        }
        println!("from {from} docked after {t} s");
        assert!(b.ships[0].dock != Dock::Away);
    }
    let burnt = 80_000.0 - kerosene(&s);
    assert!(burnt > 0.15 * ship.craft.tank && burnt < ship.craft.tank, "what it was short of and what the climb burnt: {burnt}");
    let lines = chat(&l);
    // (that its tanks fill and are full stands in the pilot's strip, no card says it too)
    assert!(s.ships[0].dock == Dock::Full && lines.iter().all(|t| !t.contains("tanks full") && !t.contains("ift-off")), "{lines:?}");
    // a foot on the stick does not cast it off
    l.send(ToServer::Input(Input { mv: [1.0, 0.0], ..Default::default() }));
    run(&mut s, 1.0);
    l.send(ToServer::Input(Input::default()));
    assert_eq!(s.ships[0].dock, Dock::Full);
    // saved docked, it is docked in the world loaded
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    back.space.kept = Kept::from_bytes(&s.space.kept.to_bytes()).unwrap();
    assert_eq!(back.space.kept, s.space.kept);
    run(&mut back, 2.5);
    assert_eq!((back.ships.len(), back.ships[0].dock), (1, Dock::Full));
    // into the station, and by its hatch back into the seat
    run(&mut s, 0.5);
    l.send(ToServer::Bound(Some(ship::STATION)));
    run(&mut s, 2.0);
    let feet = s.clients[0].phys.pos;
    assert!(s.in_station(feet).is_some_and(|x| x.0) && s.clients[0].seat.is_none() && s.clients[0].aired, "{:?}", chat(&l));
    assert_eq!((s.ships[0].dock, s.ships[0].pilot), (Dock::Full, None), "it waits");
    let id = s.space.kept.station.as_ref().unwrap().id;
    let hatch = s.world.rigid.get(id).unwrap().to_world(DVec3::new(6.5, 18.5, 1.02));
    s.put(0, hatch, DVec3::X);
    run(&mut s, 8.0);
    assert!(s.ships[0].pilot.is_some() && s.clients[0].seat.is_some(), "{:?}", chat(&l));
    // home
    l.send(ToServer::Bound(Some(0)));
    t = 0.0;
    while !s.ships.is_empty() && t < 300.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    let c = &s.clients[0];
    let off = c.phys.pos.distance(s.world.block_centre(gantry));
    // the next one does not come down on it, though the ground is as level
    let r = 8.0;
    let spots = [s.way_down(0, at, r, true), s.way_down(0, at, r, false)].map(|d| s.world.bodies[0].centre + (d - s.world.bodies[0].centre).normalize() * s.world.bodies[0].radius);
    assert!(spots[0].distance(c.phys.pos) > 30.0 && spots[0].distance(s.world.block_centre(gantry)) < 500.0, "{} m from the ship", spots[0].distance(c.phys.pos));
    println!("home in {t} s, {off:.0} m from the gantry, {:.0} kg left: {:?}", s.tanks.values().sum::<f64>(), chat(&l));
    assert!(s.ships.is_empty() && t < 180.0 && off < 400.0 && s.tanks.values().sum::<f64>() > 0.0);
    assert!(c.vitals.dead.is_none() && c.vitals.health == engine::vitals::MAX);
}

/// A ship sent to a place on the body it stands on flies there and lands on it, also when it is saved on the way; sent to a place on Luna it lands on that. A hand
/// on the stick, or another trip, forgets the place; without the propellant it stays.
#[test]
fn a_ship_lands_on_the_place_its_pilot_picked() {
    let (mut s, l, helm, _) = by_station("ship");
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    let from = s.clients[0].phys.pos;
    let d = (from - s.world.bodies[0].centre).normalize();
    // level dry ground some 2 km off
    let place = (0..4000)
        .map(|k| (glam::DQuat::from_axis_angle(d, k as f64 * 0.7) * glam::DQuat::from_axis_angle(d.any_orthonormal_vector(), (1800.0 + k as f64 * 0.5) / s.world.bodies[0].radius) * d).normalize())
        .find(|p| {
            let h = |x: f64, y: f64| s.world.bodies[0].height((*p * s.world.bodies[0].radius + p.any_orthonormal_vector() * x + p.cross(p.any_orthonormal_vector()) * y).normalize());
            let all = [h(0.0, 0.0), h(8.0, 0.0), h(-8.0, 0.0), h(0.0, 8.0), h(0.0, -8.0)];
            all.iter().all(|a| (a - all[0]).abs() < 0.8) && s.world.fluid_surface(s.world.bodies[0].centre + *p * (s.world.bodies[0].radius + all[0] + 0.5)).is_none()
        })
        .expect("level ground");
    l.send(ToServer::Use(helm));
    s.tick();
    // (nearly empty: refused, and nothing is remembered)
    let tank = s.ships[0].craft.tank;
    s.ships[0].flight.fuel = tank * 0.01;
    assert_eq!(s.way_at(0, 0, place).map(|w| w.short), Some("Too little fuel".to_string()));
    s.bound_at(0, 0, place);
    assert!(s.ships[0].aim.is_none() && s.ships[0].to.is_none(), "{:?}", chat(&l));
    s.ships[0].flight.fuel = tank;
    // (one ask every few ticks is taken)
    run(&mut s, 0.2);
    assert_eq!(s.way_at(0, 0, place).map(|w| (w.to, w.can)), Some((0, engine::ship::Can::Go)));
    s.bound_at(0, 0, place);
    // (made a unit again on its way in: the last bit may differ)
    let aimed = |s: &Server| s.ships[0].to == Some(0) && s.ships[0].aim.is_some_and(|(b, d)| b == 0 && d.distance(place) < 1e-12);
    assert!(aimed(&s), "{:?}", chat(&l));
    // another trip forgets it
    run(&mut s, 0.2);
    s.clients[0].creative = true;
    s.bound(0, Some(luna as u16));
    assert_eq!(s.ships[0].aim, None, "{:?}", chat(&l));
    s.clients[0].creative = false;
    run(&mut s, 0.2);
    s.bound(0, None);
    run(&mut s, 0.2);
    s.bound_at(0, 0, place);
    let mut t = 0.0;
    while s.ships.first().is_some_and(|s| s.cross.is_none_or(|c| c.gone < 10.0)) && t < 200.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    // a save half way keeps the place
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    // (on the way up the search for even ground may have moved it a hair)
    let kept = s.ships[0].aim;
    assert!(back.ships[0].aim == kept && kept.is_some_and(|(b, p)| b == 0 && p.distance(place) < 1e-9), "{:?} of {kept:?}", back.ships[0].aim);
    let ends = |s: &mut Server, b: usize, dir: DVec3| {
        let mut t = 0.0;
        while !s.ships.is_empty() && t < 900.0 {
            run(s, 1.0);
            t += 1.0;
        }
        let (at, _) = s.snapshot().edits.iter().copied().find(|e| engine::ship::is_helm(e.1)).expect("it stands");
        let off = (s.world.block_centre(at) - s.world.bodies[b].centre).normalize().angle_between(dir) * s.world.bodies[b].radius;
        println!("on body {} after {t} s, {off:.1} m off", at.body);
        assert!(s.ships.is_empty() && at.body as usize == b && off < 15.0, "{off} m off on body {} after {t} s", at.body);
        at
    };
    ends(&mut back, 0, place);
    // (its pilot takes it back by getting up and sitting down: the place is forgotten, it does not fly back there later)
    let mut free = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    (free.ships[0].cross, free.ships[0].to, free.ships[0].landing) = (None, None, false);
    run(&mut free, 0.2);
    assert_eq!(free.ships[0].aim, None);
    let helm = ends(&mut s, 0, place);
    // on to a place on Luna, a quarter round from where trips end
    s.clients[0].creative = true;
    run(&mut s, 0.5);
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: helm.pos - IVec3::X, ..helm });
    l.send(ToServer::Use(helm));
    s.tick();
    let far = DVec3::new(0.3, 0.2, 0.93).normalize();
    s.bound_at(0, luna as u16, far);
    let far = s.ships[0].aim.filter(|a| a.0 as usize == luna && a.1.distance(far) < 1e-9).unwrap_or_else(|| panic!("{:?}", chat(&l))).1;
    let mut t = 0.0;
    while s.ships.first().is_some_and(|s| s.cross.is_none_or(|c| c.from != c.to)) && t < 700.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    let c = s.ships[0].cross.expect("the second hop begins by itself");
    assert_eq!((c.from, c.to), (luna as u16, luna as u16));
    // (the even ground by it, once that is looked at: `sites`)
    run(&mut s, 10.0);
    let (on, even) = s.ships[0].aim.unwrap();
    assert!(on as usize == luna && even.angle_between(far) * s.world.bodies[luna].radius < engine::site::ROUND as f64 + 1.0);
    let far = even;
    let end = s.world.bodies[luna].centre + far * s.world.bodies[luna].radius;
    while s.ships[0].cross.is_some() {
        run(&mut s, 1.0);
    }
    let hull = s.world.rigid.get(s.ships[0].body).unwrap().pos;
    assert!((hull - s.world.bodies[luna].centre).normalize().angle_between(far) * s.world.bodies[luna].radius < 20.0, "over {end}: {hull}");
    // a hand on the stick forgets it
    l.send(ToServer::Input(Input { mv: [1.0, 0.0], ..Default::default() }));
    run(&mut s, 0.5);
    assert!(s.ships[0].aim.is_none() && !s.ships[0].landing);
}

/// From the station a ship comes down on the place its pilot picked, not beside the gantry.
#[test]
fn a_docked_ship_comes_down_on_the_place_picked() {
    let (mut s, l, helm, gantry) = by_station("ship");
    s.space.kept.fuel.insert("chemical".into(), 80_000.0);
    fly_to(&mut s, &l, helm, 0.85, ship::STATION);
    let mut t = 0.0;
    while s.ships[0].dock != Dock::Full && t < 300.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    let d = (s.world.block_centre(gantry) - s.world.bodies[0].centre).normalize();
    let far = (d + d.any_orthonormal_vector() * 0.6).normalize();
    s.bound_at(0, 0, far);
    assert!(s.ships[0].aim.is_some_and(|a| a.0 == 0), "{:?}", chat(&l));
    while s.ships[0].cross.is_none_or(|c| c.gone < c.all - 1.0) && t < 600.0 {
        run(&mut s, 0.5);
        t += 0.5;
    }
    run(&mut s, 2.0);
    let hull = s.world.rigid.get(s.ships[0].body).unwrap().pos - s.world.bodies[0].centre;
    let off = hull.normalize().angle_between(far) * s.world.bodies[0].radius;
    assert!(s.ships[0].landing && off < 20.0, "{off} m off after {t} s: {:?}", chat(&l));
}

/// A trip the tanks do not reach goes by way of the station: it fills up there and flies on by itself. With nothing in the station's tanks it is
/// refused, and what to do is said.
#[test]
fn a_trip_too_long_for_the_tanks_stops_at_the_station() {
    let (mut s, l, helm, _) = by_station("ship");
    let venus = s.world.rows.iter().position(|r| r.name == "Venus").unwrap();
    let lines = fly_to(&mut s, &l, helm, 1.0, venus as u16);
    assert!(lines.iter().any(|t| t == "Venus: No fuel at station. Launch a fuel tanker"), "{lines:?}");
    s.space.kept.fuel.insert("chemical".into(), 80_000.0);
    run(&mut s, 0.5);
    l.send(ToServer::Bound(Some(venus as u16)));
    s.tick();
    let lines = chat(&l);
    assert!(lines.iter().any(|t| t.contains("Venus:") && t.contains("one stop")), "{lines:?}");
    let (mut t, mut docked) = (0.0, false);
    while !s.ships.is_empty() && t < 2000.0 {
        run(&mut s, 1.0);
        t += 1.0;
        docked |= s.ships.first().is_some_and(|x| x.dock == Dock::Filling);
    }
    println!("{t} s, {:.0} kg left: {:?}", s.tanks.values().sum::<f64>(), chat(&l));
    assert!(docked && s.ships.is_empty() && s.world.nearest(s.clients[0].phys.pos) == venus && t < 1600.0);
    assert!(s.tanks.values().sum::<f64>() > 0.0 && s.clients[0].vitals.dead.is_none());
}

/// Its pilot in the station, a ship that was to go on when full waits; one who came by capsule is not led into it by the hatch.
#[test]
fn a_docked_ship_waits_for_its_pilot() {
    let (mut s, l, helm, _) = by_station("ship");
    s.space.kept.fuel.insert("chemical".into(), 80_000.0);
    fly_to(&mut s, &l, helm, 1.0, ship::STATION);
    let mut t = 0;
    while s.ships[0].dock != Dock::Filling && t < 300 {
        run(&mut s, 0.5);
        t += 1;
    }
    let mars = s.world.rows.iter().position(|r| r.name == "Mars").unwrap() as u16;
    l.send(ToServer::Bound(Some(mars)));
    run(&mut s, 0.5);
    assert_eq!(s.ships[0].to, Some(ship::Goal::Via(mars).code()), "{:?}", chat(&l));
    l.send(ToServer::Bound(Some(ship::STATION)));
    run(&mut s, 30.0);
    assert!(s.ships[0].dock == Dock::Full && s.ships[0].cross.is_none(), "it waits: {:?}", chat(&l));
    assert!(s.came_by(0, 0));
    s.clients[0].player.name = "another".into();
    assert!(!s.came_by(0, 0), "a crew capsule brought this one");
}

/// With the station gone from under it, on the way or docked, a ship comes down by itself; a second ship is told the berth is taken; docked at
/// empty tanks it says so, and its hatch leads home by capsule when the ship could not land.
#[test]
fn a_station_that_is_gone_or_empty_leaves_no_ship_stranded() {
    let (mut s, l, helm, _) = by_station("ship");
    let lines = fly_to(&mut s, &l, helm, 0.65, ship::STATION);
    assert!(s.ships[0].to.is_none() && lines.iter().any(|t| t.contains("No fuel there")), "{lines:?}");
    s.space.kept.fuel.insert("chemical".into(), 12_000.0);
    run(&mut s, 0.5);
    l.send(ToServer::Bound(Some(ship::STATION)));
    s.tick();
    let lines = chat(&l);
    assert!(s.ships[0].to.is_some(), "{lines:?}");
    run(&mut s, 50.0);
    assert!(s.ships[0].cross.is_some());
    run(&mut s, 20.0);
    let body = s.ships[0].body;
    assert!(s.berth_taken(body + 1) && !s.berth_taken(body));
    run(&mut s, 100.0);
    run(&mut s, 1.0);
    let lines = chat(&l);
    assert!(s.ships[0].dock == Dock::Dry && lines.iter().any(|t| t.contains("No fuel for this ship here") && t.contains("fuel tanker")), "{lines:?}");
    assert_eq!(s.hatch_ship(), Some(0));
    let fuel = std::mem::replace(&mut s.ships[0].flight.fuel, 10.0);
    assert_eq!(s.hatch_ship(), None);
    s.ships[0].flight.fuel = fuel;
    let id = s.space.kept.station.as_ref().unwrap().id;
    s.world.rigid.remove(id);
    let mut t = 0.0;
    while !s.ships.is_empty() && t < 400.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    println!("down in {t} s: {:?}", chat(&l));
    assert!(s.ships.is_empty() && s.clients[0].vitals.dead.is_none() && s.world.nearest(s.clients[0].phys.pos) == 0);
}

/// The ready-made ships stand even over their engines: they lose nothing of their handling. Nothing of their hull stays behind on the pad.
#[test]
fn the_ready_made_ships_stand_even() {
    for kind in ["ship", "large-ship", "fusion-ship"] {
        let (mut s, l, helm, _) = by_station(kind);
        l.send(ToServer::Use(helm));
        s.tick();
        assert_eq!(s.ships.len(), 1, "{kind}: {:?}", chat(&l));
        let t = s.ships[0].craft.trim;
        let left: Vec<_> = s.snapshot().edits.iter().filter(|e| BLOCKS.get(e.1).is_some_and(|d| d.name.contains("ship hull"))).map(|e| e.0.pos - helm.pos).collect();
        assert!(left.is_empty(), "{kind} leaves {left:?}");
        assert!(t.even > 0.999, "{kind}: {t:?}");
    }
}

/// What a fuel stop saves the ready-made ships: the change of speed each trip asks, from the ground and from the station.
#[test]
#[ignore]
fn what_the_station_gains() {
    for kind in ["ship", "large-ship", "fusion-ship"] {
        let (mut s, l, helm, _) = by_station(kind);
        fly_to(&mut s, &l, helm, 1.0, 0);
        let sh = &s.ships[0];
        let b = s.world.rigid.get(sh.body).unwrap();
        let at = s.berth(sh, b).unwrap().at;
        let c = &sh.craft;
        let full = c.dry + c.tank;
        println!("== {kind}: dry {:.0} tank {:.0} reach {:.0}; station {:.0} m up; cost up {:.0}, home from it {:.0}", c.dry, c.tank, ship::reach(c, c.tank), s.world.altitude(at), s.cost_up(c, full, b.pos, 0, at), s.cost(c, full, at, 0));
        for t in 1..s.world.bodies.len() {
            println!("   {} ground {:.0} station {:.0}", s.world.rows[t].name, s.cost(c, full, b.pos, t), s.cost(c, full, at, t));
        }
    }
}

/// `n` items of `name` in slot `k` of the chest at `b`.
fn put_in(s: &mut Server, b: Block, k: usize, name: &str, n: u16) {
    s.chests.entry(key(b)).or_insert_with(|| vec![None; items::CHEST_SLOTS])[k] = Some(Stack::new(ITEMS.named(name).unwrap(), n));
}

fn in_chest(s: &Server, b: Block, name: &str) -> u32 {
    s.chests.get(&key(b)).into_iter().flatten().flatten().filter(|t| ITEMS.name(t.item) == name).map(|t| t.n as u32).sum()
}

/// The blocks `edits` stood in the world and told to the server, as a player's would be.
fn stand(s: &mut Server, edits: &[(Block, &str)]) {
    let edits: Vec<(Block, u16)> = edits.iter().map(|(b, n)| (*b, BLOCKS.id(n))).collect();
    edits.iter().for_each(|(b, m)| s.world.set_block(*b, *m));
    s.note_loaders(&edits);
    s.note_chutes(&edits);
}

/// A belt brings a loader at the pad's edge canisters, and only those; the ship's tanks fill to the brim, a second belt takes the empties
/// alone, not one item is lost, and the ship flies on it.
#[test]
fn belts_fuel_the_ship_on_the_pad() {
    let (mut s, l) = server_with(1);
    let helm = built(&mut s);
    // (the pad's cells are at -1 of `o`, four each way from the engine)
    let o = |x: i32, y: i32, z: i32| Block { pos: helm.pos + IVec3::new(x - 1, y, z - 2), ..helm };
    let tanks = [(-1, -1), (-1, 1), (1, -1), (1, 1)].map(|(x, y)| o(x, y, 0));
    let (from, loader, to) = (o(8, 0, -1), o(5, 0, -1), o(5, 3, -1));
    s.note_loaders(&tanks.map(|t| (t, BLOCKS.id("fuel tank"))));
    stand(&mut s, &[(from, "chest"), (o(7, 0, -1), "conveyor 2"), (o(6, 0, -1), "conveyor 2"), (loader, "fuel loader"), (o(5, 1, -1), "conveyor 1"), (o(5, 2, -1), "conveyor 1"), (to, "chest")]);
    super::funnels::fit(&mut s, &[from, o(7, 0, -1), o(5, 2, -1), to]);
    put_in(&mut s, from, 0, "propellant canister", 16);
    put_in(&mut s, from, 1, "propellant canister", 8);
    chat(&l[0]);
    super::machines::wired(&mut s, o(7, 1, -1), &[(o(7, 0, -1), BLOCKS.id("conveyor 2")), (o(6, 0, -1), BLOCKS.id("conveyor 2"))]);
    super::machines::wired(&mut s, o(6, 2, -1), &[(o(5, 1, -1), BLOCKS.id("conveyor 1")), (o(5, 2, -1), BLOCKS.id("conveyor 1"))]);
    run(&mut s, 60.0);
    let has: f64 = tanks.iter().filter_map(|t| s.tanks.get(&key(*t))).sum();
    let count = |n: &str| [from, loader, to].map(|b| in_chest(&s, b, n));
    println!("{has} kg, full {:?}, empty {:?}", count("propellant canister"), count("empty canister"));
    assert_eq!(has, 4000.0);
    assert_eq!(count("propellant canister").iter().sum::<u32>(), 8, "sixteen of them fill it, eight wait");
    assert_eq!(count("empty canister"), [0, 0, 16]);
    assert_eq!(in_chest(&s, to, "propellant canister"), 0, "fuel does not leave by the belt");
    let full = chat(&l[0]);
    assert_eq!(full.iter().filter(|t| t.contains("full, 4000 kg")).count(), 1, "{full:?}");
    s.clients[0].creative = false;
    l[0].send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
    assert!(s.ships[0].flight.fuel > 3990.0);
    // it is gone from the pad: the loader waits
    run(&mut s, 2.0);
    assert!(s.loader_line(loader).contains("no fuel tank stands over"), "{}", s.loader_line(loader));
}

/// A loader takes no fuel of the other kind, says what is missing, and with no room for an empty it waits and loses nothing.
#[test]
fn a_loader_says_what_it_lacks() {
    let (mut s, _l) = server_with(1);
    let helm = built(&mut s);
    let o = |x: i32, y: i32, z: i32| Block { pos: helm.pos + IVec3::new(x - 1, y, z - 2), ..helm };
    let tank = o(1, 1, 0);
    // away from the pad, then on the ground beside one laid flush with it
    let (far, near) = (o(7, 0, 0), o(5, 2, 0));
    stand(&mut s, &[(tank, "fuel tank"), (far, "fuel loader"), (near, "fuel loader")]);
    assert!(s.loader_line(far).contains("Needs a launch pad beside it"));
    assert!(s.loader_line(near).contains("0 of 1000 kg aboard. Bring propellant canisters"), "{}", s.loader_line(near));
    assert!(!s.takes_one(near, Stack::new(ITEMS.named("iron plate").unwrap(), 1)) && s.takes_one(near, Stack::new(ITEMS.named("fusion cell").unwrap(), 1)));
    put_in(&mut s, near, 0, "fusion cell", 4);
    run(&mut s, 3.0);
    assert_eq!((in_chest(&s, near, "fusion cell"), s.tanks.get(&key(tank))), (4, None));
    // full of canisters: no slot for the first empty
    for k in 0..items::CHEST_SLOTS {
        put_in(&mut s, near, k, "propellant canister", 16);
    }
    run(&mut s, 3.0);
    assert_eq!((in_chest(&s, near, "propellant canister"), s.tanks.get(&key(tank))), (16 * items::CHEST_SLOTS as u32, None));
    assert!(s.loader_line(near).contains("No room for the empties"), "{}", s.loader_line(near));
    // a tank near full takes one canister more, as from the hand
    s.chests.get_mut(&key(near)).unwrap()[3] = None;
    s.tanks.insert(key(tank), 900.0);
    run(&mut s, 3.0);
    assert_eq!((s.tanks[&key(tank)], in_chest(&s, near, "empty canister")), (1000.0, 1));
    assert!(s.loader_line(near).contains("full"));
    // the belts leave slots for the empties
    s.chests.remove(&key(near));
    assert_eq!(s.fill(near, Stack::new(ITEMS.named("propellant canister").unwrap(), 400)), 400 - 16 * 12);
    // a chute under it takes the empties alone too, and so would a bucket elevator
    let under = |z: i32| Block { pos: near.pos + IVec3::Z * z, ..near };
    stand(&mut s, &[(under(-1), "chute"), (under(-2), "chest")]);
    put_in(&mut s, near, 4, "empty canister", 3);
    run(&mut s, 3.0);
    assert_eq!((in_chest(&s, under(-2), "empty canister"), in_chest(&s, under(-2), "propellant canister")), (3, 0));
    assert!(!s.passes(near, under(-2)), "only fuel left in it");
    // one full of fuel with room in a stack of empties is not stuck
    s.tanks.clear();
    (0..items::CHEST_SLOTS).for_each(|k| put_in(&mut s, near, k, "propellant canister", 16));
    put_in(&mut s, near, 17, "empty canister", 3);
    assert!(s.loader_line(near).contains("filling"), "{}", s.loader_line(near));
    // a save knows its loaders again
    let mut t = Server::from_save(s.snapshot(), channel().1);
    t.tanks.clear();
    run(&mut t, 4.0);
    assert_eq!(t.tanks.get(&key(tank)), Some(&1000.0));
}

/// What loaders cost a tick on the widest pad there is, with fuel left over a full ship: ten of them, each looking once a second.
#[test]
#[ignore = "a measurement"]
fn cost_of_loaders() {
    let (mut s, _l) = server_with(0);
    let (_, air) = on_land(&s);
    let o = |x: i32, y: i32, z: i32| Block { pos: air.pos + IVec3::new(x, y, 12 + z), ..air };
    for (x, y) in (0..64).flat_map(|x| (0..64).map(move |y| (x, y))) {
        s.world.set_block(o(x, y, 0), BLOCKS.id("launch pad"));
    }
    let tanks: Vec<(Block, &str)> = (0..2000).map(|k| (o(k % 20, k / 20 % 20, 1 + k / 400), "fuel tank")).collect();
    stand(&mut s, &tanks);
    let loaders: Vec<(Block, &str)> = (0..10).map(|k| (o(-1, k, 0), "fuel loader")).collect();
    for full in [false, true] {
        for n in [0, 10] {
            let mut v: Vec<f64> = Vec::new();
            stand(&mut s, &loaders[..n]);
            for l in &loaders[..n] {
                (0..12).for_each(|k| put_in(&mut s, l.0, k, "propellant canister", 16));
            }
            if full {
                tanks.iter().for_each(|t| drop(s.tanks.insert(key(t.0), 1000.0)));
            }
            for _ in 0..200 {
                let t = std::time::Instant::now();
                s.fuel_loaders();
                v.push(t.elapsed().as_secs_f64() * 1e3);
                s.tick += 1;
            }
            v.sort_by(f64::total_cmp);
            println!("full {full}, {n} loaders: p50 {:.3} ms, p90 {:.3}, max {:.3}", v[100], v[180], v[199]);
        }
    }
}

/// Everyone's map is told of the station and every ship, whoever they are: one that stands where it landed, one with a pilot, in flight and
/// back; nothing while nothing moves; and one who joins later is told them all.
#[test]
fn the_map_is_told_of_the_ships_and_the_station() {
    use engine::ship::What;
    let (mut s, l, helm, _) = by_station("ship");
    let told = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Places(v) = m { Some(v) } else { None }).last();
    let kinds = |v: &[ship::Place]| v.iter().map(|p| (p.what, p.pilot.clone())).collect::<Vec<_>>();
    run(&mut s, 1.1);
    let v = told(&l).expect("the station is told");
    assert_eq!(kinds(&v), [(What::Station, String::new())], "a ship nobody has flown is blocks yet");
    s.flown.insert(key(helm));
    run(&mut s, 1.1);
    let v = told(&l).expect("a ship that has landed is told");
    assert_eq!(kinds(&v), [(What::Station, String::new()), (What::Stands, String::new())]);
    let at = glam::IVec3::from_array(v[1].at).as_dvec3() + s.world.bodies[0].centre;
    assert!(v[1].body == 0 && at.distance(s.world.block_centre(helm)) < 1.0);
    run(&mut s, 2.1);
    assert_eq!(told(&l), None, "nothing moved");
    s.clients[0].player.name = "ape".into();
    l.send(ToServer::Use(helm));
    s.tick();
    s.ships[0].flight.fuel = s.ships[0].craft.tank;
    run(&mut s, 1.1);
    assert_eq!(kinds(&told(&l).unwrap())[1..], [(What::Stands, "ape".to_string())], "on its pad, one ship and not two");
    l.send(ToServer::Bound(Some(ship::STATION)));
    run(&mut s, 25.0);
    let v = told(&l).unwrap();
    assert_eq!(kinds(&v)[1..], [(What::Flies, "ape".to_string())]);
    assert!(v.iter().map(|p| p.id).collect::<std::collections::HashSet<_>>().len() == 2);
}

/// A ship between two worlds is told at the world really nearest it, not by coordinates that mean nothing out there.
#[test]
fn a_ship_between_worlds_is_nearest_the_right_one() {
    let (s, _l) = server_with(0);
    let w = &s.world;
    let mars = w.rows.iter().position(|r| r.name == "Mars").unwrap();
    let (a, b) = (w.pose(0, w.time).centre, w.pose(mars, w.time).centre);
    for (share, want) in [(0.35, 0), (0.65, mars)] {
        let (p, f) = w.locate(a.lerp(b, share));
        assert_eq!(f, engine::world::INERTIAL, "out of every body's reach");
        let (body, rel) = w.whereabouts(p);
        assert!(body == want || w.bodies[body].parent == want, "{share} of the way: {}", w.rows[body].name);
        assert!((rel.length() - (w.to_inertial(p) - w.pose(body, w.time).centre).length()).abs() < 1.0);
    }
    let p = w.bodies[mars].centre + DVec3::X * (w.bodies[mars].radius + 5.0);
    assert_eq!(w.whereabouts(p), (mars, p - w.bodies[mars].centre));
}

/// A ship flown by hand out between two worlds is told the world really nearest it ("Land here"), and when its pilot asks to
/// land there it comes down on that world.
#[test]
fn a_ship_flown_out_between_worlds_lands_on_the_near_one() {
    let n = engine::bodies::NEW_TERRA;
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(n, engine::bodies::moon_columns(n), 3, None, None, 0.0, engine::world::GENERATION), 1, rx);
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let (_, air) = on_land(&s);
    s.clients[0].creative = true;
    s.clients[0].phys.pos = s.world.block_centre(air);
    l.send(ToServer::Chat("/structure fusion-ship".into()));
    run(&mut s, 0.5);
    let helm = s.snapshot().edits.iter().find(|e| engine::ship::is_helm(e.1)).unwrap().0;
    let up = phys::up(&s.world, s.world.block_centre(helm));
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: helm.pos - IVec3::X, ..helm }) - up * 0.49;
    l.send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    l.send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, FIRST_S as f64 + 3.0);
    l.send(ToServer::Input(Input::default()));
    s.tick();
    // two thirds of the way to Mars, drifting
    let mars = s.world.rows.iter().position(|r| r.name == "Mars").unwrap();
    let (a, b) = (s.world.pose(0, s.world.time).centre, s.world.pose(mars, s.world.time).centre);
    let (p, f) = s.world.locate(a.lerp(b, 0.65));
    assert_eq!(f, engine::world::INERTIAL, "out of every body's reach");
    let near = s.world.near(p);
    assert!(near == mars || s.world.bodies[near].parent == mars, "{}", s.world.rows[near].name);
    let ship = s.world.rigid.get_mut(s.ships[0].body).unwrap();
    let by = p - std::mem::replace(&mut ship.pos, p);
    s.clients[0].phys.pos += by;
    s.ships[0].flight.v = DVec3::ZERO;
    s.tick();
    drain(&l);
    l.send(ToServer::Ways);
    s.tick();
    let ways = drain(&l).into_iter().find_map(|m| if let ToClient::Ways(w) = m { Some(w) } else { None }).expect("an answer");
    let here: Vec<usize> = ways.iter().filter(|w| w.short == "Land here").map(|w| w.to as usize).collect();
    assert_eq!(here, [near], "{:?}", ways.iter().map(|w| (w.to, &w.short)).collect::<Vec<_>>());
    // sent to land, it does
    l.send(ToServer::Bound(Some(near as u16)));
    let mut t = 0.0;
    while !s.ships.is_empty() && s.ships[0].still == 0.0 && t < 900.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    let at = s.clients[0].phys.pos;
    assert!(s.world.frame_at(at) == near && s.world.altitude(at) < 400.0, "{t} s: {:.0} m over {}, {:?}", s.world.altitude(at), s.world.rows[s.world.near(at)].name, chat(&l));
}

/// One ship and its pilot from world to world at true size, past planets, their moons and the space between; half way on every trip the server is
/// saved, started from that save and joined again, and the pilot, now standing in the ship, is there when it lands, with all that lay in its chest.
#[test]
fn a_ship_tours_the_worlds_through_a_restart_on_every_trip() {
    let n = engine::bodies::NEW_TERRA;
    let (mut tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(n, engine::bodies::moon_columns(n), 3, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let data: String = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    s.data = data.clone();
    let join = |s: &mut Server, tx: &std::sync::mpsc::Sender<_>| {
        let (l, sv) = local();
        tx.send(sv).unwrap();
        l.send(ToServer::hello("ape".into()));
        l.send(ToServer::Input(Input::default()));
        s.tick();
        s.tick();
        s.clients[0].creative = true;
        l
    };
    let mut l = join(&mut s, &tx);
    let (_, air) = on_land(&s);
    s.clients[0].phys.pos = s.world.block_centre(air);
    l.send(ToServer::Chat("/structure fusion-ship".into()));
    run(&mut s, 1.0);
    // (what it carries goes along on every trip, whole)
    let cargo = [("titanium ingot", 64), ("iron plate", 7)];
    let hold = s.snapshot().edits.iter().rfind(|e| BLOCKS.id("chest") == e.1).expect("a chest aboard").0;
    cargo.iter().enumerate().for_each(|(k, c)| put_in(&mut s, hold, k, c.0, c.1));
    let mut at = 0;
    for name in ["Dione", "Phobos", "Luna", "Venus", "Titan", "Pluto"] {
        let to = s.world.rows.iter().position(|r| r.name == name).unwrap();
        if s.ships.is_empty() {
            let helm = s.snapshot().edits.iter().rfind(|e| engine::ship::is_helm(e.1) && e.0.body as usize == at).expect("a cockpit").0;
            let up = phys::up(&s.world, s.world.block_centre(helm));
            s.put(0, s.world.block_centre(Block { pos: helm.pos - IVec3::X, ..helm }) - up * 0.49, DVec3::X);
            l.send(ToServer::Use(helm));
            s.tick();
        } else {
            // (it stands as it came, where the ground is too uneven for its blocks)
            s.sit_helm(0, 0);
        }
        assert_eq!(s.ships.len(), 1, "to {name}: {:?}", chat(&l));
        l.send(ToServer::Bound(Some(to as u16)));
        let (mut t, mut again) = (0.0, false);
        while !s.ships.is_empty() && !(again && s.ships[0].still > 0.0 && s.ships[0].cross.is_none()) {
            // (nobody mends its leaks: they halve its speed, `dangers`)
            assert!(t < 4800.0, "to {name}: still on its way, {:?}", chat(&l));
            run(&mut s, 0.5);
            t += 0.5;
            let Some(k) = s.ships.first() else { break };
            let (ship, me) = (s.world.rigid.get(k.body).unwrap().pos, s.clients[0].phys.pos);
            assert!(ship.distance(me) < 40.0, "to {name}, {t} s: the pilot is {:.0} m from the ship, {:?}", ship.distance(me), chat(&l));
            if !again && k.cross.is_some_and(|c| c.from != c.to && c.gone > c.all * 0.5) {
                again = true;
                let bytes = s.snapshot().to_bytes();
                let (tx2, rx2) = channel();
                (s, tx) = (Server::from_save(Save::from_bytes(&bytes).unwrap(), rx2), tx2);
                s.data = data.clone();
                assert_eq!(s.ships.len(), 1, "to {name}: the ship is in the save");
                l = join(&mut s, &tx);
            }
        }
        let me = &s.clients[0];
        assert!(again && s.world.near(me.phys.pos) == to && s.world.altitude(me.phys.pos) < 500.0 && me.vitals.dead.is_none(), "to {name}: {:?}", chat(&l));
        for (item, n) in cargo {
            let id = ITEMS.named(item).unwrap();
            let has: u32 = s.chests.values().chain(s.ships.iter().flat_map(|k| k.chests.iter().map(|c| &c.1))).flatten().flatten().filter(|t| t.item == id).map(|t| t.n as u32).sum();
            assert_eq!(has, n as u32, "{item} in the ship's chest on {name}");
        }
        at = to;
    }
}

/// A building plan used on a cockpit saves the whole ship: laid out on another pad its ghost stands there with every block, says what is missing, and
/// filled in by hand in the ghost's own turns it flies.
#[test]
fn a_ship_is_saved_on_a_plan_and_built_again_on_another_pad() {
    let (mut s, l) = server_with(1);
    let helm = built(&mut s);
    // (a block that turns, and one the plan has to turn with it)
    let slope = Block { pos: helm.pos + IVec3::new(0, 0, 3), ..helm };
    s.world.set_block(slope, BLOCKS.id("ship hull slope 1"));
    let n = s.hull(helm).unwrap().len();
    s.clients[0].slots[0] = Some(Stack::new(ITEMS.named("building plan").unwrap(), 1));
    s.clients[0].hand = 0;
    l[0].send(ToServer::Strike(helm));
    s.tick();
    let said = chat(&l[0]);
    assert!(said.iter().any(|t| t.starts_with("The ship is saved") && t.contains("ship hull") && t.contains("1 cockpit")), "{said:?}");
    let plan = s.clients[0].slots[0].unwrap();
    assert_eq!(ITEMS.name(plan.item), "drawn plan");
    // another pad, as high, 12 blocks on
    let pad = |x: i32, y: i32| Block { pos: helm.pos + IVec3::new(12 + x, y, -3), ..helm };
    for x in -5..=5 {
        for y in -5..=5 {
            s.world.set_block(pad(x, y), BLOCKS.id("launch pad"));
        }
    }
    let stand = s.world.block_centre(Block { pos: pad(-4, -4).pos + IVec3::Z, ..helm });
    (s.clients[0].phys.pos, s.clients[0].player.pos, s.clients[0].creative) = (stand, stand.to_array(), false);
    wait(&mut s, 1.0);
    drain(&l[0]);
    // (a quarter turn from the look it was drawn with: the ship turns with it)
    let turn = |s: &Server| engine::edit::look_turn(&s.world, pad(0, 0), s.clients[0].phys.fwd);
    let was = turn(&s);
    let up = phys::up(&s.world, stand);
    s.clients[0].phys.fwd = up.cross(s.clients[0].phys.fwd).normalize();
    let quarter = (4 + turn(&s) - was) % 4;
    assert!(quarter % 2 == 1);
    l[0].send(ToServer::Strike(pad(0, 0)));
    s.tick();
    let said = chat(&l[0]);
    assert!(said.iter().any(|t| t.starts_with(&format!("Laid out: {n} blocks.")) && t.contains("ou still need") && t.contains("ship hull")), "{said:?}");
    assert_eq!(s.bots.plans.len(), n);
    s.clients[0].creative = true;
    let mut want: Vec<_> = s.bots.plans.iter().map(|(k, w)| (unkey(*k), w.block)).collect();
    want.sort_by_key(|w| w.0.pos.z);
    for (seq, (b, w)) in want.iter().enumerate() {
        let up = s.world.block_centre(*b);
        s.clients[0].player.pos = up.to_array();
        assert!(s.edit(0, &Shape::one(*b), engine::robots::made_of(*w), Some(*w), &mut Vec::new()), "{seq}: {}", BLOCKS.get(*w).unwrap().name);
    }
    assert!(s.bots.plans.is_empty(), "every ghost filled: {}", s.bots.plans.len());
    let again = want.iter().find(|w| engine::ship::is_helm(w.1)).unwrap().0;
    assert_eq!(s.hull(again).unwrap().len(), n);
    assert_eq!(want.iter().filter(|w| w.1 == engine::robots::turned(BLOCKS.id("ship hull slope 1"), quarter as u8)).count(), 1, "its slope turned with it");
    // and it is a ship: its cockpit takes the pilot
    let beside = s.world.block_centre(again);
    (s.clients[0].phys.pos, s.clients[0].player.pos) = (beside, beside.to_array());
    wait(&mut s, 1.0);
    l[0].send(ToServer::Use(again));
    s.tick();
    assert_eq!((s.ships.len(), s.clients[0].seat.is_some()), (1, true), "{:?}", chat(&l[0]));
}

/// The developer, of the map's text: "too much text keep it concise". What a pilot is told of each world is a few words, on the pad, short of
/// fuel and docked; the time and the reason stand in the label.
#[test]
fn a_pilot_is_told_of_a_world_in_a_few_words() {
    let (mut s, l, helm, _) = by_station("ship");
    let ways = |s: &mut Server, l: &Link<ToServer, ToClient>| {
        run(s, 1.0);
        drain(l);
        l.send(ToServer::Ways);
        s.tick();
        let list = drain(l).into_iter().find_map(|m| if let ToClient::Ways(w) = m { Some(w) } else { None }).expect("an answer");
        for w in &list {
            println!("{:?} {} | {}", w.can, w.short, w.say);
            assert!(w.short.len() <= 18 && w.say.len() <= 40, "{w:?}");
            // (the list's colour says what the words do; a ship that fills has other words)
            assert!(w.can != ship::Can::Go || w.say.starts_with("Leaves") || w.back != w.say.contains("One way"), "{w:?}");
        }
        list
    };
    let lines = fly_to(&mut s, &l, helm, 0.3, ship::STATION);
    println!("{lines:?}");
    ways(&mut s, &l);
    s.space.kept.fuel.insert(ship::CHEMICAL.into(), 80_000.0);
    s.ships[0].flight.fuel = s.ships[0].craft.tank;
    // (a way there and back with fuel to spare is its minutes and no more)
    assert_eq!(ways(&mut s, &l)[0].say, "");
    s.space.kept.fuel.insert(ship::CHEMICAL.into(), 12_300.0);
    assert_eq!(ways(&mut s, &l)[0].say, "Only 12.3 t of fuel there.");
    s.space.kept.fuel.clear();
    assert_eq!(ways(&mut s, &l)[0].say, "No fuel for this ship there.");
    s.space.kept.fuel.insert(ship::CHEMICAL.into(), 80_000.0);
    l.send(ToServer::Bound(Some(ship::STATION)));
    let (mut t, mut said, mut fills) = (0, Vec::new(), None);
    while s.ships[0].dock != Dock::Full && t < 300 {
        run(&mut s, 1.0);
        t += 1;
        if s.ships[0].dock == Dock::Filling && fills.is_none() {
            said.extend(chat(&l));
            fills = Some(ways(&mut s, &l));
        }
    }
    assert!(s.ships[0].dock == Dock::Full, "docked");
    // (while it fills, a world is as it will be on full tanks)
    let backs = |v: Vec<ship::Way>| v.into_iter().filter(|w| w.can == ship::Can::Go).map(|w| (w.to, w.back)).collect::<Vec<_>>();
    said.extend(chat(&l));
    let (fills, full) = (backs(fills.expect("seen filling")), backs(ways(&mut s, &l)));
    assert!(fills == full && full.iter().any(|w| w.1) && full.iter().any(|w| !w.1), "{fills:?} {full:?}");
    assert!(said.iter().filter(|c| !c.contains("Mission control") && !c.contains("Lift-off")).all(|c| c.len() <= 80));
    ways(&mut s, &l);
    l.send(ToServer::Bound(Some(0)));
    s.tick();
    assert!(chat(&l).iter().any(|c| c == "Landing on Terra"));
}

/// Out of the hatch in flight (bugs/2026-12-23_20-17-40): between two worlds back beside the cockpit, else on with the ship's speed.
#[test]
fn who_leaves_a_ship_in_flight_is_not_left_behind() {
    let (mut s, l) = server_with(2);
    let helm = built(&mut s);
    // (riders go by name)
    (s.clients[0].player.name, s.clients[1].player.name) = ("ann".into(), "bob".into());
    l[0].send(ToServer::Use(helm));
    s.tick();
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, FIRST_S as f64 + 10.0);
    let out = |s: &mut Server| {
        let b = s.world.rigid.get(s.ships[0].body).unwrap();
        // (off its side, a metre and a half from the hull)
        let p = b.to_world(DVec3::new(-1.8, 2.5, 2.0));
        (s.clients[1].phys.pos, s.clients[1].phys.vel, s.clients[1].player.pos) = (p, DVec3::ZERO, p.to_array());
        s.ships[0].flight.v
    };
    assert!(s.ships[0].riders.len() == 2, "{:?}", s.ships[0].riders);
    let v = out(&mut s);
    assert!(v.length() > 5.0, "{v}");
    s.tick();
    assert!(!s.ships[0].riders.contains_key(&s.clients[1].player.name));
    assert!(s.clients[1].phys.vel.distance(v) < 2.0, "{} of {v}", s.clients[1].phys.vel);
    // back in, and out again on the way to Luna
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    let p = b.to_world(s.ships[0].helm.as_dvec3() + DVec3::new(-0.5, 0.5, 0.05));
    (s.clients[1].phys.pos, s.clients[1].phys.vel) = (p, DVec3::ZERO);
    let near = s.world.nearest(p) as u16;
    s.ships[0].cross = Some(engine::ship::Crossing { from: near, to: near, off: s.world.to_inertial(p) - s.world.pose(near as usize, s.world.time).centre, gone: 0.0, all: 600.0 });
    s.tick();
    assert!(s.ships[0].riders.contains_key(&s.clients[1].player.name));
    chat(&l[1]);
    out(&mut s);
    run(&mut s, 0.1);
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    assert!(s.ships[0].cross.is_some() && b.aboard(b.to_local(s.clients[1].phys.pos)), "{}", b.to_local(s.clients[1].phys.pos));
    assert!(chat(&l[1]).iter().any(|t| t.starts_with("Stay aboard")));
}

/// A ship in flight can be mined (bugs/2026-12-23_20-23-25): it flies on lighter, a chest dug gives what it held, and what it cannot fly
/// without stays.
#[test]
fn a_ship_in_flight_can_be_mined_but_for_what_flies_it() {
    let (mut s, l) = server_with(2);
    let helm = built(&mut s);
    l[0].send(ToServer::Use(helm));
    s.tick();
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, FIRST_S as f64 + 5.0);
    let id = s.ships[0].body;
    let of = |s: &Server, name: &str| {
        let b = s.world.rigid.get(id).unwrap();
        let k = b.cells.iter().position(|m| BLOCKS.get(*m).is_some_and(|d| d.name == name)).unwrap() as i32;
        IVec3::new(k % b.dims.x, k / b.dims.x % b.dims.y, k / (b.dims.x * b.dims.y))
    };
    let (dry, tank) = (s.ships[0].craft.dry, s.ships[0].craft.tank);
    let plates = |s: &Server| s.clients[1].slots.iter().flatten().filter(|x| x.item == ITEMS.named("iron plate").unwrap()).map(|x| x.n).sum::<u16>();
    let had = plates(&s);
    let c = of(&s, "chest");
    assert!(s.body_edit(1, id, c, AIR));
    assert_eq!(plates(&s) - had, 7, "what it held");
    assert!(s.ships[0].chests.iter().all(|x| x.0 != c) && s.ships[0].craft.dry < dry);
    let c = of(&s, "fuel tank");
    assert!(s.body_edit(1, id, c, AIR));
    assert!(s.ships[0].craft.tank < tank && s.ships[0].flight.fuel <= s.ships[0].craft.tank);
    for name in ["ship engine", "cockpit"] {
        let c = of(&s, name);
        assert!(!s.body_edit(1, id, c, AIR), "{name}");
    }
    assert!(!s.body_edit(1, id, c, BLOCKS.id("ship hull")), "none placed");
    // a sign's text is nobody's, and the life support gone the cabin's air is too
    let (sign, unit) = (ITEMS.named("wall sign"), BLOCKS.id("ship life support"));
    let b = s.world.rigid.get_mut(id).unwrap();
    let hulls: Vec<IVec3> = (0..b.cells.len() as i32).map(|k| IVec3::new(k % b.dims.x, k / b.dims.x % b.dims.y, k / (b.dims.x * b.dims.y))).filter(|c| b.cell(*c) == BLOCKS.id("ship hull")).take(2).collect();
    b.set_cells([(hulls[0], unit)]);
    s.ships[0].craft.air = true;
    s.ships[0].cabin.insert(hulls[1]);
    s.ships[0].chests.push((hulls[1], engine::signs::slots(sign.unwrap(), &engine::signs::lines("hello there, a long line on a sign"))));
    assert!(s.body_edit(1, id, hulls[0], AIR) && s.body_edit(1, id, hulls[1], AIR));
    assert!(s.ships[0].cabin.is_empty() && !s.ships[0].craft.air);
    assert_eq!(s.clients[1].slots.iter().flatten().filter(|x| Some(x.item) == sign).count(), 0);
    run(&mut s, 2.0);
    assert!(s.ships.len() == 1 && s.ships[0].pilot.is_some());
}

/// A ship's legs and the ladder down its side are drawn up over the land, and out again before it stands (bugs/2026-12-23_20-13-20).
#[test]
fn a_ship_draws_its_legs_up_and_lands_on_them() {
    let (mut s, l) = server_with(1);
    let helm = built(&mut s);
    let b = |x: i32, y: i32, z: i32| Block { pos: helm.pos + IVec3::new(x - 1, y, z - 2), ..helm };
    let id = |n: &str| BLOCKS.id(n);
    for x in [-3, 3] {
        s.world.set_block(b(x, 0, 2), id("ship hull"));
        s.world.set_block(b(x, 0, 1), id("landing leg"));
        s.world.set_block(b(x, 0, 0), id("landing foot"));
    }
    s.world.set_block(b(0, 3, 0), id("ladder"));
    s.world.set_block(b(0, 3, 1), id("ladder"));
    let n = blocks(&s);
    l[0].send(ToServer::Use(helm));
    s.tick();
    let count = |s: &Server, name: &str| s.world.rigid.list[0].cells.iter().filter(|m| **m == id(name)).count();
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, FIRST_S as f64 + 2.0);
    assert_eq!((count(&s, "landing foot"), count(&s, "ladder")), (2, 2), "out near the ground");
    let mut t = 0.0;
    while count(&s, "landing foot") > 0 && t < 60.0 {
        run(&mut s, 0.5);
        t += 0.5;
    }
    assert_eq!((count(&s, "folded landing leg"), count(&s, "stowed landing foot"), count(&s, "folded ladder"), count(&s, "stowed ladder")), (2, 2, 1, 1));
    // (saved and loaded they are known to be up)
    let file = s.ships_file();
    let ships = std::mem::take(&mut s.ships);
    s.load_ships(&file);
    assert!(s.ships[0].drawn);
    s.ships = ships;
    // (nobody at the helm, it lands)
    l[0].send(ToServer::Input(Input::default()));
    let (id0, at) = (s.ships[0].body, s.ships[0].helm);
    l[0].send(ToServer::Touch { id: id0, at: at.to_array() });
    t = 0.0;
    while !s.ships.is_empty() && t < 180.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    assert!(s.ships.is_empty(), "it stands again");
    assert_eq!(blocks(&s), n);
    let legs = |name: &str| s.snapshot().edits.iter().filter(|e| e.1 == id(name)).count();
    assert_eq!((legs("landing leg"), legs("landing foot"), legs("ladder")), (2, 2, 2));
}

/// `/stage pad` seats its player in a ship that is ready to go: a tap of jump, the count, and it climbs.
#[test]
fn a_ship_ready_to_lift_off_is_staged() {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    let (_, air) = on_land(&s);
    s.clients[0].phys.pos = s.world.block_centre(air);
    for line in ["/playmode creative", "/stage pad"] {
        l.send(ToServer::Chat(line.into()));
        run(&mut s, 0.3);
    }
    let up = |s: &Server| s.world.altitude(s.world.rigid.get(s.ships[0].body).unwrap().pos);
    let ground = up(&s);
    run(&mut s, 3.0);
    assert!((up(&s) - ground).abs() < 0.5 && s.ships[0].pilot == Some(s.clients[0].player.id), "it waits for its pilot");
    for jump in [true, false] {
        l.send(ToServer::Input(Input { jump, ..Default::default() }));
        run(&mut s, 0.3);
    }
    run(&mut s, 25.0);
    assert!(up(&s) > ground + 15.0, "{} m from {ground}: {:?}", up(&s), drain(&l).iter().filter_map(|m| m.told()).collect::<Vec<_>>());
}

/// `/stage` puts its player straight into a flight: one that goes round, one that comes down, one turned by hand; and lets a ship crash ahead of who looks on.
#[test]
fn a_flight_and_a_crash_are_staged() {
    for what in ["orbit", "fall", "hand", "burn", "auto", "trip", "entry", "crash", "streak", "huge"] {
        let (tx, rx) = channel();
        let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        s.tick();
        s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
        let (_, air) = on_land(&s);
        s.clients[0].phys.pos = s.world.block_centre(air);
        // (in survival its tanks would be empty: nothing is built)
        s.clients[0].creative = false;
        assert!(s.stage(0, what, None, &mut Vec::new()).contains("creative") && s.ships.is_empty());
        l.send(ToServer::Chat("/playmode creative".into()));
        run(&mut s, 0.2);
        drain(&l);
        l.send(ToServer::Chat(format!("/stage {what}")));
        run(&mut s, 0.3);
        let told = drain(&l);
        let lines: Vec<String> = told.iter().filter_map(|m| m.told()).collect();
        assert_eq!(s.ships.len(), 1, "{what}: {lines:?}");
        if what == "crash" {
            run(&mut s, 5.0);
            let struck = drain(&l).iter().find_map(|m| match m {
                ToClient::Events(e) => e.iter().find_map(|e| if let engine::events::Event::Crash { at, speed, .. } = e { Some((*at, *speed)) } else { None }),
                _ => None,
            });
            // (where the player looks, clear of the pad it was built on)
            let (at, speed) = struck.unwrap_or_else(|| panic!("no crash: {lines:?}"));
            assert!((speed - 45.0).abs() < 4.0, "{speed} m/s");
            let (c, at) = (&s.clients[0].phys, s.world.block_centre(at));
            assert!(s.ships.is_empty() && (at - c.pos).normalize().dot(c.fwd) > 0.8 && (25.0..70.0).contains(&at.distance(c.pos)), "{at} from {} looking {}", c.pos, c.fwd);
            assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].seat.is_none());
            continue;
        }
        if ["streak", "huge"].contains(&what) {
            // (it comes in hot, and down)
            let (mut hot, up) = (0.0f64, phys::up(&s.world, s.clients[0].phys.pos));
            for _ in 0..500 {
                let ship = s.ships.first().map(|x| (x.body, x.flight.v));
                hot = ship.and_then(|(id, v)| Some(engine::entry::heat(s.world.air_rho(s.world.rigid.get(id)?.pos), v, up))).map_or(hot, |h| hot.max(h));
                s.tick();
            }
            let bangs = drain(&l).iter().map(|m| if let ToClient::Events(e) = m { e.iter().filter(|e| matches!(e, engine::events::Event::Crash { .. })).count() } else { 0 }).sum::<usize>();
            assert!(hot > 0.25 && s.ships.is_empty() && bangs >= if what == "huge" { 5 } else { 1 }, "{what}: {hot} {bangs}");
            continue;
        }
        run(&mut s, 2.0);
        if what == "trip" {
            // up from the helm, into a pod: the only one aboard, so the trip goes by
            assert_eq!(s.world.rows[s.ships[0].cross.unwrap().to as usize].name, "Mars");
            l.send(ToServer::Touch { id: s.ships[0].body, at: s.ships[0].helm.to_array() });
            run(&mut s, 0.3);
            let b = s.world.rigid.get(s.ships[0].body).unwrap();
            let d = b.dims;
            let pod = (0..b.cells.len() as i32).map(|n| glam::IVec3::new(n % d.x, n / d.x % d.y, n / (d.x * d.y))).find(|c| engine::voyage::is_pod(b.cell(*c))).expect("a pod aboard");
            assert!(s.clients[0].seat.is_none() && s.clients[0].aired);
            l.send(ToServer::Touch { id: s.ships[0].body, at: pod.to_array() });
            run(&mut s, 2.0);
            assert!(s.ships[0].trip.pace > 5.0, "{:?}", drain(&l).iter().filter(|m| matches!(m, ToClient::Chat(_))).collect::<Vec<_>>());
            continue;
        }
        let told = drain(&l);
        // (how hard its engines burn, as everyone is told: braking they do, going round or falling with them off not a bit, and told again for who came later)
        let id = s.ships[0].body;
        let burns: Vec<u8> = told.iter().filter_map(|m| if let ToClient::Burns(b) = m { b.iter().find(|b| b.0 == id).map(|b| b.1) } else { None }).collect();
        match what {
            "entry" => assert!(burns.iter().any(|b| *b > 0), "{burns:?}"),
            "hand" => {}
            _ => assert!(burns.iter().all(|b| *b == 0), "{what}: {burns:?}"),
        }
        let h = told.into_iter().rev().find_map(|m| if let ToClient::Helm(Some(h)) = m { Some(h) } else { None }).expect("at the helm");
        if what == "entry" {
            assert!(h.high < 1700.0 && h.speed > 60.0, "{h:?}");
            // (held at one throttle: told again within `BURNS_ALL`; out: told once that it is)
            s.ships[0].flight.burn = 1.0;
            s.burns = [(id, 8)].into();
            let again = (0..45).any(|_| {
                s.tick += 1;
                s.tell_burns();
                drain(&l).iter().any(|m| matches!(m, ToClient::Burns(b) if b.contains(&(id, 8))))
            });
            assert!(again, "never told again");
            continue;
        }
        assert_eq!((h.path.unwrap().stays(), h.steer.is_some()), (["orbit", "burn", "auto"].contains(&what), ["hand", "burn"].contains(&what)), "{what}: {h:?}");
        assert!(h.climb.abs() < 60.0 || what == "fall" || what == "hand", "{what}: {h:?}");
    }
}

/// `/stage dock` leaves the last way to a station: it docks in half a minute and fills its tanks there.
#[test]
fn a_docking_is_staged() {
    let (mut s, l) = server_with(1);
    let l = &l[0];
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    let (_, air) = on_land(&s);
    s.clients[0].phys.pos = s.world.block_centre(air);
    l.send(ToServer::Chat("/playmode creative".into()));
    run(&mut s, 0.2);
    l.send(ToServer::Chat("/stage dock".into()));
    run(&mut s, 0.3);
    assert!(s.ships.len() == 1 && s.port().is_some(), "{:?}", chat(l));
    // (in survival it is filled from the station's)
    s.clients[0].creative = false;
    let had = s.space.kept.fuel["chemical"];
    let mut t = 0.0;
    while s.ships[0].dock == Dock::Away && t < 90.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    let fuel = s.ships[0].flight.fuel;
    run(&mut s, 5.0);
    println!("docked after {t} s: {:?}", chat(l));
    assert!((5.0..60.0).contains(&t) && s.ships[0].flight.fuel > fuel && s.space.kept.fuel["chemical"] < had, "{t} s, {fuel} kg");
    // a second one finds the door taken
    s.clients[0].creative = true;
    l.send(ToServer::Touch { id: s.ships[0].body, at: s.ships[0].helm.to_array() });
    run(&mut s, 0.5);
    s.clients[0].phys.pos = s.world.block_centre(air);
    assert!(s.stage(0, "dock", None, &mut Vec::new()).starts_with("a ship has the station") && s.ships.len() == 1);
}

/// Who gets up from a cockpit open to space finds the ship beside them (playtest film, 2026-12-24): it drifts with its engines off as they do, on an orbit or
/// on a path that comes down, and lands when it reaches the air. Nobody near, it lands after a minute; matching speed it holds its place.
#[test]
fn a_ship_waits_for_who_gets_out_in_space() {
    for what in ["orbit", "fall"] {
        let (mut s, l) = server_with(1);
        let (_, air) = on_land(&s);
        s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
        (s.clients[0].phys.pos, s.clients[0].creative) = (s.world.block_centre(air), true);
        s.clients[0].player.name = "ann".into();
        let told = s.stage(0, what, None, &mut Vec::new());
        assert!(told.starts_with("in flight"), "{told}");
        // (high enough to look on for a while)
        let c = s.world.bodies[0].centre;
        let b = s.world.rigid.get_mut(s.ships[0].body).unwrap();
        b.pos = c + (b.pos - c).normalize() * (s.world.bodies[0].radius + 8000.0);
        run(&mut s, 0.2);
        let (id, helm, fuel) = (s.ships[0].body, s.ships[0].helm, s.ships[0].flight.fuel);
        // in the closed cabin: up from the seat, carried along
        l[0].send(ToServer::Touch { id, at: helm.to_array() });
        run(&mut s, 0.2);
        let at = |s: &Server| s.world.rigid.get(id).unwrap().to_local(s.clients[0].phys.pos);
        let from = at(&s);
        run(&mut s, 15.0);
        assert!(s.ships[0].pilot.is_none() && !s.ships[0].landing && s.ships[0].flight.fuel == fuel, "{what}: {:?}", chat(&l[0]));
        assert!(s.ships[0].riders.contains_key("ann") && at(&s).distance(from) < 0.3, "{what}: {} from {from}", at(&s));
        // outside, off its side
        let b = s.world.rigid.get(id).unwrap();
        let p = b.to_world(DVec3::new(-3.0, b.dims.y as f64 / 2.0, b.dims.z as f64 / 2.0));
        (s.clients[0].phys.pos, s.clients[0].phys.vel, s.clients[0].player.pos) = (p, DVec3::ZERO, p.to_array());
        let from = at(&s);
        run(&mut s, 0.2);
        assert_eq!(s.clients[0].phys.beside, Some(id));
        run(&mut s, 20.0);
        assert!(!s.ships[0].landing && at(&s).distance(from) < 0.5, "{what}: {} from {from}", at(&s));
        // up beside it with jump, and to its top again by the walk
        l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
        run(&mut s, 1.0);
        l[0].send(ToServer::Input(Input::default()));
        run(&mut s, 0.2);
        let rose = (at(&s) - from).z;
        assert!((2.5..7.0).contains(&rose), "{what}: {rose} m");
        assert_eq!(s.clients[0].phys.beside, Some(id));
        // left and back on the server, it is aboard
        assert!(s.ships[0].riders.get("ann").is_some_and(|l| l.floor().as_ivec3() == helm && *l != helm.as_dvec3() + 0.5));
        let saved = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
        assert!(!saved.ships[0].landing && saved.ships[0].riders.contains_key("ann"));
        // it sets out to land: taken in first
        s.ships[0].landing = true;
        run(&mut s, 0.2);
        assert!(s.world.rigid.deck(s.clients[0].phys.pos).is_some_and(|b| b.id == id) && s.clients[0].phys.beside.is_none(), "{what}: {}", at(&s));
        (s.ships[0].landing, s.ships[0].cross) = (false, None);
        // far off it is on its own, and the ship goes on for a minute, then lands
        s.clients[0].spectator = true;
        run(&mut s, 50.0);
        assert!(!s.ships[0].landing, "{what}");
        run(&mut s, 15.0);
        assert!(s.ships[0].landing || s.ships[0].cross.is_some(), "{what}");
    }
}

/// With match speed on, a ship whose pilot got up holds its place over the ground while the tanks allow it, then lands by itself.
#[test]
fn a_ship_matching_speed_holds_its_place_with_its_seat_empty() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    (s.clients[0].phys.pos, s.clients[0].creative) = (s.world.block_centre(air), true);
    s.stage(0, "fall", None, &mut Vec::new());
    l[0].send(ToServer::Match);
    run(&mut s, 12.0);
    assert!(s.ships[0].beside().is_some() && s.ships[0].flight.v.length() < 1.0, "{} {:?}", s.ships[0].flight.v, chat(&l[0]));
    s.clients[0].creative = false;
    let (id, helm, high) = (s.ships[0].body, s.ships[0].helm, s.world.altitude(s.clients[0].phys.pos));
    l[0].send(ToServer::Touch { id, at: helm.to_array() });
    run(&mut s, 10.0);
    assert!(s.ships[0].pilot.is_none() && (s.world.altitude(s.clients[0].phys.pos) - high).abs() < 5.0, "{:?}", chat(&l[0]));
    s.ships[0].flight.fuel = s.ships[0].craft.tank * 0.29;
    let mut t = 0;
    while s.ships.first().is_some_and(|s| s.still == 0.0) && t < 200 {
        run(&mut s, 1.0);
        t += 1;
    }
    assert!(s.ships.first().is_none_or(|s| s.landing) && s.world.altitude(s.clients[0].phys.pos) < 300.0 && s.clients[0].vitals.dead.is_none(), "{:.0} m after {t} s: {:?}", s.world.altitude(s.clients[0].phys.pos), chat(&l[0]));
}

/// Who stands or jumps in the space station, or in any large body over the air, does not float beside a ship: one that docks takes nobody through a wall.
/// Another ship that passes takes nobody from the one they got out of.
#[test]
fn nobody_in_a_station_or_beside_another_ship_is_taken_along() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    (s.clients[0].phys.pos, s.clients[0].creative) = (s.world.block_centre(air), true);
    s.stage(0, "orbit", None, &mut Vec::new());
    run(&mut s, 0.2);
    let (id, helm) = (s.ships[0].body, s.ships[0].helm);
    let (mid, rot) = s.world.rigid.get(id).map(|b| (b.pos, b.rot)).unwrap();
    l[0].send(ToServer::Touch { id, at: helm.to_array() });
    run(&mut s, 0.1);
    // a hall of plates 20 m off, the player a metre over its floor
    let dims = IVec3::new(9, 9, 6);
    let hull = BLOCKS.id("ship hull");
    let cells: Vec<u16> = (0..dims.x * dims.y * dims.z).map(|k| { let c = IVec3::new(k % 9, k / 9 % 9, k / 81); if c.cmpeq(IVec3::ZERO).any() || c.cmpeq(dims - 1).any() { hull } else { AIR } }).collect();
    let hall = s.world.rigid.spawn(dims, cells, mid + rot * DVec3::X * 20.0, rot, true);
    let p = s.world.rigid.get(hall).unwrap().to_world(DVec3::new(4.5, 4.5, 2.0));
    assert!(!phys::afloat(&s.world, p));
    (s.clients[0].phys.pos, s.clients[0].phys.vel) = (p, DVec3::ZERO);
    s.tick();
    assert_eq!(s.clients[0].phys.beside, None);
    // out of the way with it; beside the ship again, a second one flies past, nearer
    s.world.rigid.list.retain(|b| b.id != hall);
    let b = s.world.rigid.get(id).unwrap();
    let p = b.to_world(DVec3::new(-6.0, 4.0, 4.0));
    (s.clients[0].phys.pos, s.clients[0].phys.vel, s.clients[0].phys.on_ground) = (p, DVec3::ZERO, false);
    s.tick();
    assert_eq!(s.clients[0].phys.beside, Some(id));
    let from = s.world.rigid.get(id).unwrap().to_local(s.clients[0].phys.pos);
    let mut other = s.ships[0].clone();
    let mut body = s.world.rigid.get(id).unwrap().clone();
    body.pos = p - rot * DVec3::X * 25.0;
    body.id = id + 1000;
    other.body = body.id;
    other.riders.clear();
    other.flight.v += rot * DVec3::Y * 40.0;
    s.world.rigid.list.push(body);
    s.ships.push(other);
    run(&mut s, 1.0);
    assert_eq!((s.clients[0].phys.beside, s.ships.len()), (Some(id), 2));
    let at = s.world.rigid.get(id).unwrap().to_local(s.clients[0].phys.pos);
    assert!(at.distance(from) < 0.5, "{at} from {from}");
}

/// A ship that drifts down past somebody floating beside it takes them in and comes down softly by itself, however fast its path.
#[test]
fn a_ship_left_to_drift_comes_down_softly_with_who_floated_beside_it() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    (s.clients[0].phys.pos, s.clients[0].creative) = (s.world.block_centre(air), true);
    s.stage(0, "fall", None, &mut Vec::new());
    run(&mut s, 0.2);
    let (id, helm) = (s.ships[0].body, s.ships[0].helm);
    l[0].send(ToServer::Touch { id, at: helm.to_array() });
    run(&mut s, 0.2);
    let b = s.world.rigid.get(id).unwrap();
    let p = b.to_world(DVec3::new(-3.0, b.dims.y as f64 / 2.0, b.dims.z as f64 / 2.0));
    (s.clients[0].phys.pos, s.clients[0].phys.vel, s.clients[0].player.pos) = (p, DVec3::ZERO, p.to_array());
    s.clients[0].creative = false;
    run(&mut s, 0.2);
    assert_eq!(s.clients[0].phys.beside, Some(id));
    let mut fast = 0.0f64;
    for _ in 0..600 {
        run(&mut s, 1.0);
        let Some(k) = s.ships.first() else { break };
        fast = fast.max(k.flight.v.length());
    }
    assert!(s.ships.is_empty() && s.clients[0].vitals.dead.is_none(), "{fast} m/s, {:?}", s.clients[0].vitals.dead);
    assert!(!chat(&l[0]).iter().any(|t| t.contains("crash")));
}

/// A ship over the air, its helm left, and "ann" floating at local `at` beside it.
fn floating(what: &str, at: DVec3) -> (Server, Vec<Link<ToServer, ToClient>>, u32, DVec3) {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&s);
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    (s.clients[0].phys.pos, s.clients[0].creative) = (s.world.block_centre(air), true);
    s.clients[0].player.name = "ann".into();
    s.stage(0, what, None, &mut Vec::new());
    run(&mut s, 0.2);
    let (id, helm) = (s.ships[0].body, s.ships[0].helm.as_dvec3() + 0.5);
    l[0].send(ToServer::Touch { id, at: s.ships[0].helm.to_array() });
    run(&mut s, 0.2);
    put(&mut s, id, at);
    s.tick();
    assert_eq!(s.clients[0].phys.beside, Some(id));
    (s, l, id, helm)
}

fn put(s: &mut Server, id: u32, at: DVec3) {
    let p = s.world.rigid.get(id).unwrap().to_world(at);
    (s.clients[0].phys.pos, s.clients[0].phys.vel, s.clients[0].player.pos) = (p, DVec3::ZERO, p.to_array());
}

/// Who floats back into the ship is aboard it: carried once a tick, not twice and out through the other wall (the review, 2026-12-24).
#[test]
fn who_floats_back_into_a_fast_ship_stays_in_it() {
    let (mut s, _l, id, helm) = floating("fall", DVec3::new(-3.0, 5.0, 5.0));
    s.ships[0].flight.v = s.ships[0].flight.v.normalize() * 300.0;
    s.tick();
    assert_eq!(s.clients[0].phys.beside, Some(id));
    let inside = helm + DVec3::new(0.0, 1.3, -0.5);
    put(&mut s, id, inside);
    for _ in 0..20 {
        s.tick();
        let at = s.world.rigid.get(id).unwrap().to_local(s.clients[0].phys.pos);
        assert!(at.distance(inside) < 1.0 && s.clients[0].phys.beside.is_none(), "{at} from {inside}");
    }
    assert!(s.ships[0].riders.contains_key("ann"));
}

/// Who floats under the ship comes to the air first, and is taken in, not dropped.
#[test]
fn who_floats_below_a_ship_is_taken_in_at_the_air() {
    let (mut s, _l, id, _) = floating("fall", DVec3::new(-3.0, 5.0, 5.0));
    let (c, r) = (s.world.bodies[0].centre, s.world.bodies[0].radius);
    let b = s.world.rigid.get_mut(id).unwrap();
    let up = (b.pos - c).normalize();
    b.pos = c + up * (r + 1540.0);
    let p = b.pos - up * 25.0;
    (s.clients[0].phys.pos, s.clients[0].phys.vel, s.clients[0].phys.beside) = (p, DVec3::ZERO, Some(id));
    s.ships[0].flight.v = up * -5.0;
    let mut under = false;
    for _ in 0..400 {
        s.tick();
        let c = &s.clients[0].phys;
        under |= c.beside.is_some();
        if c.beside.is_none() {
            break;
        }
    }
    assert!(under && s.world.rigid.deck(s.clients[0].phys.pos).is_some_and(|b| b.id == id), "left behind at {} m", s.world.altitude(s.clients[0].phys.pos));
}

/// Who steps out of one ship close to another with an empty helm stays with the one they came from.
#[test]
fn who_steps_out_near_another_ship_stays_with_their_own() {
    let (mut s, _l, id, helm) = floating("orbit", DVec3::new(-3.0, 5.0, 5.0));
    put(&mut s, id, helm + DVec3::new(0.0, 1.3, -0.5));
    run(&mut s, 0.2);
    assert!(s.ships[0].riders.contains_key("ann") && s.clients[0].phys.beside.is_none());
    let (mut other, mut body) = (s.ships[0].clone(), s.world.rigid.get(id).unwrap().clone());
    body.pos += body.rot * DVec3::X * -25.0;
    body.id = id + 1000;
    other.body = body.id;
    other.riders.clear();
    s.world.rigid.list.push(body);
    s.ships.insert(0, other);
    let from = DVec3::new(-3.0, 5.0, 5.0);
    put(&mut s, id, from);
    s.tick();
    assert_eq!(s.clients[0].phys.beside, Some(id));
    let at = s.world.rigid.get(id).unwrap().to_local(s.clients[0].phys.pos);
    assert!(at.distance(from) < 0.5, "{at}");
}

/// A ship on Terra with full tanks and good air, client 0 at its helm; and which world Luna is.
pub(super) fn ship_for_luna() -> (Server, Link<ToServer, ToClient>, usize) {
    let (s, mut l, luna) = ship_for_luna_of(1);
    (s, l.remove(0), luna)
}

/// The same with `n` players, the first of them at its helm and the others where they came in.
fn ship_for_luna_of(players: usize) -> (Server, Vec<Link<ToServer, ToClient>>, usize) {
    let n = engine::bodies::NEW_TERRA;
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(n, engine::bodies::moon_columns(n), 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    let links: Vec<_> = (0..players)
        .map(|_| {
            let (l, sv) = local();
            tx.send(sv).unwrap();
            l
        })
        .collect();
    let l = &links[0];
    s.tick();
    let (_, air) = on_land(&s);
    (s.clients[0].phys.pos, s.clients[0].creative) = (s.world.block_centre(air), true);
    l.send(ToServer::Chat("/structure ship".into()));
    run(&mut s, 1.0);
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    s.space.kept.probe = Some(s.world.block_at(s.world.bodies[luna].centre + DVec3::Z * s.world.bodies[luna].radius));
    let helm = s.snapshot().edits.iter().find(|e| engine::ship::is_helm(e.1)).unwrap().0;
    for e in s.snapshot().edits.iter().filter(|e| e.1 == BLOCKS.id("fuel tank")) {
        s.tanks.insert(key(e.0), 1000.0);
    }
    let vent = s.snapshot().edits.iter().find(|e| e.1 == BLOCKS.id("ship life support")).unwrap().0;
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[0] = Some(Stack::new(ITEMS.named("oxygen tank").unwrap(), 1));
    s.chests.insert(key(vent), slots);
    let up = phys::up(&s.world, s.world.block_centre(helm));
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: helm.pos - IVec3::X, ..helm }) - up * 0.49;
    s.clients[0].creative = false;
    run(&mut s, 2.0);
    l.send(ToServer::Use(helm));
    s.tick();
    (s, links, luna)
}

/// The end of a trip is told large to who is aboard, with what waits outside in what they wear, and in a card to who stayed; the first there hears so, also over a save,
/// and nobody after them.
#[test]
fn reaching_another_world_is_told_as_the_moment_it_is() {
    use engine::liftoff::{Go, Told};
    let (mut s, l, luna) = ship_for_luna_of(2);
    let far = on_land(&s).1;
    s.clients[1].phys.pos = s.world.block_centre(far) + phys::up(&s.world, s.world.block_centre(far)) * 60.0;
    let there = |s: &mut Server, to: usize| {
        l[0].send(ToServer::Bound(Some(to as u16)));
        let mut t = 0.0;
        while s.ships.first().is_some_and(|k| k.cross.is_none()) && t < 300.0 {
            run(s, 0.5);
            t += 0.5;
        }
        // (the crossing itself is another test's)
        let c = s.ships[0].cross.as_mut().expect("it crosses");
        c.gone = c.all - 3.0;
        l.iter().for_each(|l| drop(drain(l)));
        while !s.ships.is_empty() && t < 900.0 {
            run(s, 0.5);
            t += 0.5;
        }
        assert!(s.ships.is_empty(), "down");
    };
    let news = |l: &Link<ToServer, ToClient>| {
        let got = drain(l);
        let big: Vec<_> = got.iter().filter_map(|m| if let ToClient::LiftOff(Told::Arrived { world, line, outside, .. }) = m { Some((world.clone(), line.clone(), outside.clone())) } else { None }).collect();
        let cards: Vec<_> = got.iter().filter_map(|m| if let ToClient::Notice(n) = m { Some(format!("{}: {}", n.title, n.todo)) } else { None }).collect();
        (big, cards)
    };
    there(&mut s, luna);
    let ((big, cards), (none, told)) = (news(&l[0]), news(&l[1]));
    println!("{big:?} {cards:?} {told:?}");
    assert_eq!(big.len(), 1);
    assert_eq!((big[0].0.as_str(), big[0].1.as_str()), ("Luna", "Nobody has ever landed here before you"));
    let air = &big[0].2[0];
    assert!(air.name == "Air" && air.go == Go::No && air.say.starts_with("next to none: put on a space suit"), "{air:?}");
    assert!(big[0].2.iter().any(|c| c.name == "Weight"), "{:?}", big[0].2);
    assert!(!cards.iter().any(|c| c.starts_with("Landed on")), "said once: {cards:?}");
    assert!(none.is_empty() && told.iter().any(|c| c.starts_with("Landed on Luna: ") && c.ends_with("the first ever")), "{told:?}");
    // kept in the save, and the second to come is not the first, whoever's journal says what
    let back = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert!(back.reached.contains(&("Luna".to_string(), true)));
    // home, and there again: welcome home, and nobody is the first any more
    let again = |s: &mut Server, to: usize| {
        let on = s.world.frame_at(s.clients[0].phys.pos);
        let cells: Vec<_> = s.snapshot().edits.iter().filter(|e| e.0.body as usize == on).cloned().collect();
        for e in cells.iter().filter(|e| e.1 == BLOCKS.id("fuel tank")) {
            s.tanks.insert(key(e.0), 1000.0);
        }
        let helm = cells.iter().find(|e| engine::ship::is_helm(e.1)).unwrap().0;
        l[0].send(ToServer::Use(helm));
        s.tick();
        assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
        there(s, to);
        (news(&l[0]).0, news(&l[1]).1)
    };
    let (big, told) = again(&mut s, 0);
    assert_eq!((big[0].0.as_str(), big[0].1.as_str()), ("Terra", "Welcome home"), "{told:?}");
    let (big, told) = again(&mut s, luna);
    assert_eq!((big[0].0.as_str(), big[0].1.as_str()), ("Luna", "Touchdown"));
    assert!(told.iter().any(|c| c.starts_with("Landed on Luna")) && !told.iter().any(|c| c.contains("first")), "{told:?}");
    s.clients.iter_mut().for_each(|c| c.journal = engine::journal::JOURNAL.fresh());
    assert!(!s.untrodden(luna, true) && s.untrodden(s.world.rows.iter().position(|r| r.name == "Mars").unwrap(), true));
    // a world of before that note: the journals know it
    s.reached.clear();
    assert!(s.untrodden(luna, true));
    engine::journal::JOURNAL.been(&mut s.clients[1].journal, engine::journal::Place::Body(luna));
    assert!(!s.untrodden(luna, true));
}

/// On another world the ship says whether it gets home: as it lands, and on the checklist, with how many canisters it is short of; and so many are enough.
#[test]
fn a_ship_on_another_world_says_whether_it_gets_home() {
    use engine::liftoff::{Check, Go, Told};
    let (mut s, l, luna) = ship_for_luna_of(1);
    let l = &l[0];
    l.send(ToServer::Bound(Some(luna as u16)));
    let mut t = 0.0;
    let mut got = Vec::new();
    while !s.ships.is_empty() && t < 900.0 {
        if let Some(c) = s.ships[0].cross.as_mut().filter(|c| c.gone < c.all - 3.0) {
            c.gone = c.all - 3.0;
        }
        s.tick();
        got.extend(drain(l));
        t += s.dt;
    }
    let home = |v: &[Check]| v.iter().find(|c| c.name == "Way home").cloned();
    let told = got.iter().find_map(|m| if let ToClient::LiftOff(Told::Arrived { outside, .. }) = m { Some(home(outside)) } else { None });
    println!("{told:?}");
    // (its cabin's air comes down with it, in the same tick: nobody in it is told there is none)
    let p = s.clients[0].phys.pos;
    assert!(s.world.rooms.contains(&s.world.block_at(p + phys::up(&s.world, p) * phys::EYE)));
    run(&mut s, 2.0);
    got.extend(drain(l));
    assert!(!got.iter().any(|m| matches!(m, ToClient::Notice(n) if n.title == "There is no air here")));
    // (the ready-made ship flies there one way, as its pilot was told before)
    assert_eq!(told.expect("it landed").expect("and says so").go, Go::Care);
    let on = s.world.frame_at(s.clients[0].phys.pos);
    let cells: Vec<_> = s.snapshot().edits.iter().filter(|e| e.0.body as usize == on).cloned().collect();
    let helm = cells.iter().find(|e| engine::ship::is_helm(e.1)).unwrap().0;
    // sits down with `kg` in its tanks and up again: the lines of the list
    let mut sit = |kg: f64| {
        let mut kg = kg;
        for e in cells.iter().filter(|e| e.1 == BLOCKS.id("fuel tank")) {
            s.tanks.insert(key(e.0), kg.min(1000.0));
            kg = (kg - 1000.0).max(0.0);
        }
        drain(l);
        s.clients[0].phys.pos = s.world.block_centre(Block { pos: helm.pos - IVec3::X, ..helm });
        l.send(ToServer::Use(helm));
        run(&mut s, 1.5);
        assert_eq!(s.ships.len(), 1, "{:?}", chat(l));
        let list = drain(l).into_iter().rev().find_map(|m| if let ToClient::LiftOff(Told::List(v)) = m { Some(v) } else { None }).expect("a list");
        // the same ship on a world its engines have no way home from: no canister is asked for
        let mut far = s.world.rigid.get(s.ships[0].body).unwrap().clone();
        let far_off = s.world.rows.iter().position(|r| r.name == "Callisto").unwrap();
        far.pos = s.world.bodies[far_off].centre + DVec3::Z * (s.world.bodies[far_off].radius + 5.0);
        let lost = s.way_home(&s.ships[0], &far).unwrap();
        assert!(lost.go == Go::Care && lost.say.starts_with("this ship does not get to Terra") && !lost.say.contains("canister"), "{lost:?}");
        // (and its autopilot, asked to go, agrees)
        l.send(ToServer::Bound(Some(0)));
        s.tick();
        assert_eq!(s.ships[0].to.is_some(), home(&list).unwrap().say.starts_with("enough fuel"), "{list:?}");
        let (id, seat) = (s.ships[0].body, s.ships[0].helm);
        l.send(ToServer::Touch { id, at: seat.to_array() });
        run(&mut s, 5.0);
        assert!(s.ships.is_empty(), "up again");
        list
    };
    let list = sit(250.0);
    println!("{list:?}");
    let short = home(&list).unwrap();
    assert!(short.go == Go::Care && !list.iter().any(|c| c.name == "Reach"), "{list:?}");
    let n: f64 = short.say.split(' ').nth(1).unwrap().parse().expect("a number of canisters");
    assert!(short.say.contains("more propellant canisters to fly to Terra") && (2.0..296.0).contains(&n), "{short:?}");
    let list = sit(250.0 + n * 250.0);
    // (just enough for home itself, and it is said that a place picked there may ask more: nobody reads a line that is all right)
    let enough = home(&list).unwrap();
    assert!(enough.say.starts_with("enough fuel to fly to Terra") && (enough.go == Go::Care) == enough.say.contains("but not to a place"), "{enough:?}");
    assert!(!list.iter().any(|c| c.say.contains("not back")), "home is no way out without a way back: {list:?}");
    assert_eq!(home(&sit(250.0 + (n - 1.0) * 250.0)).unwrap().say, "needs 1 more propellant canister to fly to Terra");
}

/// The autopilot flies to another world as real ships go: into an orbit, round to the far side, a burn along its way, and there a burn against it, some way
/// round, and down. What it burns stays within what the pilot was told.
#[test]
fn the_autopilot_goes_into_orbit_burns_and_is_caught() {
    use engine::ship::Leg;
    let (mut s, l, luna) = ship_for_luna();
    let (craft, fuel) = (s.ships[0].craft, s.ships[0].flight.fuel);
    let p = s.world.rigid.get(s.ships[0].body).unwrap().pos;
    let told = s.cost(&craft, craft.dry + fuel, p, luna);
    l.send(ToServer::Bound(Some(luna as u16)));
    s.tick();
    let said = chat(&l);
    assert!(s.ships[0].to.is_some(), "{fuel} kg, {said:?}");
    let (mut legs, mut t, mut last) = (Vec::new(), 0.0, fuel);
    while !s.ships.is_empty() && t < 900.0 {
        run(&mut s, 0.5);
        t += 0.5;
        let Some(k) = s.ships.first() else { break };
        let leg = (k.auto.map(|a| a.leg), k.cross.is_some(), k.landing);
        if legs.last() != Some(&leg) {
            let q = s.world.rigid.get(k.body).unwrap().pos;
            println!("{t} s: {leg:?}, {:.0} m up, {:.0} m/s, burnt {:.0} m/s of {told:.0}, path {:?}", s.world.altitude(q), s.path_speed(0).length(), engine::ship::reach(&craft, fuel) - engine::ship::reach(&craft, k.flight.fuel), s.path(q, k.flight.v));
            legs.push(leg);
        }
        // (bug 2026-12-25_23-39-32: too fast up, it turned its nose at the ground to brake)
        if let Some(way) = k.auto.filter(|a| a.leg == Leg::Rise).and_then(|a| a.want) {
            let q = s.world.rigid.get(k.body).unwrap().pos;
            let dip = way.dot((q - s.world.bodies[s.world.near(q)].centre).normalize());
            assert!(dip > -0.02, "{t} s: its nose {:.0} degrees under the horizon on its way up", -dip.asin().to_degrees());
        }
        last = k.flight.fuel;
        assert!(s.clients[0].vitals.dead.is_none());
    }
    let burnt = engine::ship::reach(&craft, fuel) - engine::ship::reach(&craft, last);
    println!("landed after {t} s, burnt {burnt:.0} m/s of {told:.0}");
    let seen: Vec<Leg> = legs.iter().filter_map(|l| l.0).collect();
    assert_eq!(seen, [Leg::Rise, Leg::Round, Leg::Burn, Leg::Catch, Leg::Down], "{legs:?}");
    assert!(s.ships.is_empty() && s.world.near(s.clients[0].phys.pos) == luna && s.clients[0].vitals.health == engine::vitals::MAX);
    assert!(burnt < told && t < 360.0);
}

/// By hand the same way: up, sideways into orbit, burnt where the mark says. It costs about what the computer burns, and Luna catches the ship and gives it back.
#[test]
fn a_pilot_flies_to_luna_by_hand_with_the_mark() {
    use engine::attitude::Hold;
    let (mut s, l, luna) = ship_for_luna();
    let (craft, fuel) = (s.ships[0].craft, s.ships[0].flight.fuel);
    l.send(ToServer::Bound(Some(luna as u16)));
    // (up and sideways by the computer, then by hand)
    let mut t = 0.0;
    while s.ships[0].auto.is_none_or(|a| a.leg != engine::ship::Leg::Round) && t < 120.0 {
        run(&mut s, 0.5);
        t += 0.5;
    }
    l.send(ToServer::Steer(Some(Hold::Prograde)));
    s.tick();
    assert_eq!((s.ships[0].to, s.ships[0].mark), (None, Some(luna as u16)), "{:?}", chat(&l));
    let mark = |s: &Server| s.mark(&s.ships[0], s.world.rigid.get(s.ships[0].body).unwrap().pos, luna);
    let m = mark(&s).unwrap();
    println!("{t} s: {m:?}");
    assert!(m.enough && m.more > 50.0);
    // past the place, engines off, it only goes round; a burn there makes that wider and does not send it off
    while mark(&s).unwrap().left < 60.0 && t < 300.0 {
        run(&mut s, 0.5);
        t += 0.5;
    }
    l.send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 0.5);
    l.send(ToServer::Input(Input::default()));
    run(&mut s, 3.0);
    let m = mark(&s).unwrap();
    println!("{t} s, past it: {m:?}");
    assert!(s.ships[0].cross.is_none() && m.left > 20.0 && m.more > 20.0);
    let wait = m.left as f64;
    let mut seen = Vec::new();
    while s.ships[0].cross.is_none() && t < 700.0 {
        let Some(m) = mark(&s) else { panic!("no mark at {t}") };
        l.send(ToServer::Input(Input { jump: m.left <= 1.0, ..Default::default() }));
        run(&mut s, 0.25);
        t += 0.25;
        seen.push((m.left, m.more));
    }
    let used = |s: &Server| engine::ship::reach(&craft, fuel) - engine::ship::reach(&craft, s.ships[0].flight.fuel);
    println!("off after {t} s, waited {wait:.0}, last {:?}, {:.0} m/s used", seen.last(), used(&s));
    assert!(s.ships[0].cross.is_some() && s.ships[0].ends.is_some());
    l.send(ToServer::Input(Input::default()));
    while (s.ships[0].cross.is_some() || s.ships[0].auto.is_some()) && t < 1200.0 {
        run(&mut s, 0.5);
        t += 0.5;
    }
    let q = s.world.rigid.get(s.ships[0].body).unwrap().pos;
    let path = s.path(q, s.ships[0].flight.v);
    println!("caught after {t} s, {:.0} m/s used, {path:?}, {:?}", used(&s), chat(&l));
    assert!(s.world.near(q) == luna && !s.ships[0].landing && path.is_some_and(|p| p.stays()), "it goes round Luna, and its pilot has it");
    assert_eq!((s.ships[0].mark, s.ships[0].pilot.is_some()), (None, true));
    assert!(used(&s) < 1700.0, "{:.0}", used(&s));
}

/// Saved in any stage of its way to Luna and loaded again, it goes on and lands there, its crew aboard.
#[test]
fn a_trip_goes_on_from_a_save_in_every_stage() {
    use engine::ship::Leg;
    let (mut s, l, luna) = ship_for_luna();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    l.send(ToServer::Bound(Some(luna as u16)));
    let (mut saves, mut t): (Vec<(Leg, Vec<u8>)>, f64) = (Vec::new(), 0.0);
    while !s.ships.is_empty() && t < 900.0 {
        run(&mut s, 0.25);
        t += 0.25;
        if let Some(a) = s.ships.first().and_then(|k| k.auto).filter(|a| saves.last().is_none_or(|x| x.0 != a.leg)) {
            saves.push((a.leg, s.snapshot().to_bytes()));
        }
    }
    assert_eq!(saves.len(), 5, "{:?}", chat(&l));
    for (leg, bytes) in saves {
        let (tx, rx) = channel();
        let mut s = Server::from_save(Save::from_bytes(&bytes).unwrap(), rx);
        s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
        let (l, sv) = local();
        tx.send(sv).unwrap();
        l.send(ToServer::hello("ape".into()));
        let mut t = 0.0;
        while !s.ships.is_empty() && t < 900.0 {
            run(&mut s, 0.5);
            t += 0.5;
            s.ships.iter_mut().for_each(|k| k.hurts = Default::default());
        }
        let me = &s.clients[0];
        println!("from {leg:?}: down after {t} s");
        assert!(t < 400.0 && s.world.near(me.phys.pos) == luna && s.world.altitude(me.phys.pos) < 500.0 && me.vitals.dead.is_none(), "{leg:?}: {t} s, {:?}", chat(&l));
    }
}

/// A trip begun on a path that falls goes up into an orbit first; one changed halfway for a place here, or out of fuel, leaves nothing of itself behind.
#[test]
fn a_trip_begun_low_or_changed_halfway_is_flown_from_where_it_is() {
    use engine::ship::Leg;
    let (mut s, l, luna) = ship_for_luna();
    s.ships[0].launch = Default::default();
    let id = s.ships[0].body;
    let r = s.world.bodies[0].radius;
    let throw = |s: &mut Server, high: f64, share: f64| {
        let mid = s.world.bodies[0].centre;
        let up = (s.world.rigid.get(id).unwrap().pos - mid).normalize();
        let p = mid + up * (r + high);
        s.world.rigid.get_mut(id).unwrap().pos = p;
        let round = (s.world.gravity(p).length() * (r + high)).sqrt();
        s.ships[0].flight.v = up.any_orthonormal_vector() * round * share - s.ship_frame(p);
        s.sit_helm(0, 0);
    };
    let leg = |s: &Server| s.ships[0].auto.map(|a| a.leg);
    throw(&mut s, 1600.0, 0.85);
    s.ships[0].to = Some(luna as u16);
    s.tick();
    assert_eq!(leg(&s), Some(Leg::Rise), "its path strikes the ground");
    let mut low = f64::MAX;
    for _ in 0..200 {
        run(&mut s, 0.5);
        low = low.min(s.world.altitude(s.world.rigid.get(id).unwrap().pos));
        if leg(&s) == Some(Leg::Round) {
            break;
        }
    }
    println!("lowest {low:.0} m");
    assert!(leg(&s) == Some(Leg::Round) && low > 1300.0, "{low} {:?}", s.ships[0].auto);
    // landed here instead, by the map
    l.send(ToServer::Bound(Some(0)));
    s.tick();
    s.tick();
    assert!(s.ships[0].to.is_none() && s.ships[0].landing && leg(&s).is_none(), "{:?}", chat(&l));
    // out of fuel as it is to burn
    throw(&mut s, 2500.0, 1.0);
    (s.ships[0].to, s.ships[0].landing, s.ships[0].cross) = (Some(luna as u16), false, None);
    s.tick();
    assert_eq!(leg(&s), Some(Leg::Round));
    s.ships[0].flight.fuel = 0.0;
    chat(&l);
    for _ in 0..400 {
        run(&mut s, 0.5);
        if s.ships[0].to.is_none() {
            break;
        }
    }
    let told = chat(&l);
    assert!(s.ships[0].cross.is_none_or(|c| c.to == 0) && told.iter().any(|t| t.contains("Too little fuel")), "{told:?}");
}

/// The pilot of a ship in orbit is told to land only when what is left just does it, and never at a dock.
#[test]
fn a_pilot_is_told_while_there_is_fuel_to_land() {
    let (mut s, _l, _) = ship_for_luna();
    s.ships[0].launch = Default::default();
    let id = s.ships[0].body;
    let mid = s.world.bodies[0].centre;
    let p = mid + (s.world.rigid.get(id).unwrap().pos - mid).normalize() * (s.world.bodies[0].radius + 2500.0);
    s.world.rigid.get_mut(id).unwrap().pos = p;
    let last = |s: &Server| s.last(&s.ships[0], p);
    assert!(!last(&s));
    let tank = s.ships[0].craft.tank;
    let share = (1..100).rev().find(|n| {
        s.ships[0].flight.fuel = tank * *n as f64 / 100.0;
        last(&s)
    });
    println!("told at {share:?} % of its tanks");
    assert!(share.is_some_and(|n| (3..40).contains(&n)));
    s.ships[0].dock = Dock::Filling;
    assert!(!last(&s));
}

/// Told to land with less in its tanks than that takes, a ship says so (it used to say only "Landing on Terra" and break up); with enough
/// it does not, and is down whole.
#[test]
fn a_landing_with_too_little_fuel_is_told() {
    for (share, short) in [(0.3, false), (0.1, true)] {
        let (mut s, l, helm, _) = by_station("ship");
        l.send(ToServer::Use(helm));
        s.tick();
        l.send(ToServer::Input(Input { jump: true, ..Default::default() }));
        run(&mut s, 25.0);
        l.send(ToServer::Input(Default::default()));
        run(&mut s, 0.2);
        let id = s.ships[0].body;
        let b = s.world.rigid.get(id).unwrap();
        let up = phys::up(&s.world, b.pos);
        s.world.rigid.get_mut(id).unwrap().pos = s.world.bodies[0].centre + up * (s.world.bodies[0].radius + 2500.0);
        s.ships[0].flight.v = DVec3::ZERO;
        s.ships[0].flight.fuel = s.ships[0].craft.tank * share;
        s.clients[0].creative = false;
        s.clients[0].aired = true;
        chat(&l);
        l.send(ToServer::Bound(Some(0)));
        run(&mut s, 60.0);
        let said = chat(&l);
        assert_eq!(said.iter().any(|t| t.contains("Too little fuel to come down softly")), short, "{share}: {said:?}");
        assert!(said.iter().any(|t| t.contains("broke")) == short && s.ships.is_empty(), "{share}: {said:?}");
    }
}

/// The autopilot switched off low over the ground: the ship hovers where it is, until its pilot first turns it or burns. With only what coming down
/// takes left in its tanks it says so and lands, whole. (Its engines went out at once and it fell.)
#[test]
fn it_hovers_when_the_autopilot_is_switched_off_low() {
    use engine::attitude::Hold;
    let up_at = |share: f64| {
        let (mut s, l, helm, _) = by_station("ship");
        l.send(ToServer::Use(helm));
        s.tick();
        l.send(ToServer::Input(Input { jump: true, ..Default::default() }));
        run(&mut s, 20.0);
        l.send(ToServer::Input(Default::default()));
        run(&mut s, 0.2);
        let (id, c, r) = (s.ships[0].body, s.world.bodies[0].centre, s.world.bodies[0].radius);
        let up = phys::up(&s.world, s.world.rigid.get(id).unwrap().pos);
        s.world.rigid.get_mut(id).unwrap().pos = c + up * (r + 600.0);
        (s.ships[0].flight.v, s.ships[0].flight.fuel) = (up * 60.0, s.ships[0].craft.tank * share);
        (s.clients[0].creative, s.clients[0].aired) = (false, true);
        let luna = s.world.find("Luna").unwrap() as u16;
        (s.ships[0].to, s.ships[0].landing) = (Some(luna), false);
        chat(&l);
        (s, l)
    };
    let high = |s: &Server| s.world.altitude(s.world.rigid.get(s.ships[0].body).unwrap().pos);
    let (mut s, l) = up_at(1.0);
    l.send(ToServer::Steer(Some(Hold::Still)));
    run(&mut s, 8.0);
    let at = high(&s);
    assert!(at > 550.0 && s.ships[0].to.is_none() && chat(&l).iter().any(|t| t.contains("hovers")), "{at}");
    run(&mut s, 10.0);
    assert!((high(&s) - at).abs() < 3.0 && s.ships[0].steer == Some(Hold::Still), "{at:.0} m, then {:.0}", high(&s));
    // a touch of the keys and it is the pilot's: with no burn it falls
    l.send(ToServer::Input(Input { mv: [0.0, 1.0], ..Default::default() }));
    run(&mut s, 0.2);
    l.send(ToServer::Input(Default::default()));
    run(&mut s, 3.0);
    assert!(high(&s) < at - 20.0, "{at:.0} m, then {:.0}", high(&s));
    // (hovering by hand or with the keys let go alike)
    for steer in [Some(Hold::Still), None] {
        let (mut s, l) = up_at(0.3);
        s.ships[0].to = None;
        l.send(ToServer::Steer(steer));
        let mut said = Vec::new();
        for k in 0..400 {
            run(&mut s, 1.0);
            said.extend(chat(&l));
            // (a touch of the keys on the way down: it lands on, and is not told again)
            if k % 5 == 0 && said.iter().any(|t| t.contains("to hover")) && s.ships.first().is_some_and(|x| x.flight.v.length() > 5.0) {
                l.send(ToServer::Input(Input { mv: [1.0, 0.0], ..Default::default() }));
                run(&mut s, 0.1);
                l.send(ToServer::Input(Default::default()));
            }
            if s.ships.is_empty() {
                break;
            }
        }
        assert_eq!(said.iter().filter(|t| t.contains("Too little fuel to hover")).count(), 1, "{said:?}");
        assert!(s.ships.is_empty() && !said.iter().any(|t| t.contains("broke")), "it stands on the ground whole: {said:?}");
    }
}

/// Getting up from a cockpit with nothing beside it, on top of a bare column: the pilot stands on it and rides along, low over the ground and
/// between two worlds; with a roof on it there is no room, and the pilot stays in the seat. (It let them fall off, and flew home without them.)
#[test]
fn an_open_cockpit_keeps_its_pilot_aboard() {
    let at = |z: i32| IVec3::new(0, 0, z);
    // (low, between two worlds, and on the way up to its crossing, over where a ship can wait)
    for roof in [false, true] {
        for (crosses, high) in [(false, 300.0), (true, 6000.0), (false, 2000.0)] {
            let (mut s, l) = server_with(1);
            s.clients[0].player.name = "ann".into();
            s.clients[0].creative = true;
            let (_, air) = on_land(&s);
            let b = |o: IVec3| Block { pos: air.pos + IVec3::new(0, 0, 12) + o, ..air };
            for k in 0..81 {
                s.world.set_block(b(IVec3::new(k % 9 - 4, k / 9 - 4, -1)), BLOCKS.id("launch pad"));
            }
            let parts = ["ship engine", "fuel tank", "fuel tank", "cockpit", "ship hull"];
            for (z, n) in parts.iter().take(if roof { 5 } else { 4 }).enumerate() {
                s.world.set_block(b(at(z as i32)), BLOCKS.id(n));
            }
            let helm = b(at(3));
            s.clients[0].phys.pos = s.world.block_centre(helm);
            s.tick();
            l[0].send(ToServer::Use(helm));
            s.tick();
            assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
            s.ships[0].launch = Default::default();
            (s.ships[0].flew, s.ships[0].still) = (true, 0.0);
            let (id, up) = (s.ships[0].body, phys::up(&s.world, s.clients[0].phys.pos));
            let (c, r) = (s.world.bodies[0].centre, s.world.bodies[0].radius);
            s.world.rigid.get_mut(id).unwrap().pos = c + up * (r + high);
            if high == 2000.0 {
                (s.ships[0].to, s.ships[0].flight.fuel) = (Some(1), s.ships[0].craft.tank);
            }
            if crosses {
                let off = s.world.to_inertial(c + up * (r + 6000.0)) - s.world.pose(0, s.world.time).centre;
                s.ships[0].cross = Some(ship::Crossing { from: 0, to: 0, off, gone: 5.0, all: 60.0 });
            }
            run(&mut s, 0.5);
            chat(&l[0]);
            let seat = s.ships[0].helm;
            l[0].send(ToServer::Touch { id, at: seat.to_array() });
            run(&mut s, 5.0);
            let (said, c) = (chat(&l[0]), &s.clients[0]);
            assert_eq!(c.seat.is_some(), roof, "{said:?}");
            assert_eq!(said.iter().any(|t| t.contains("No room to get up")), roof, "{said:?}");
            let q = s.world.rigid.get(id).unwrap().to_local(c.phys.pos) - seat.as_dvec3();
            assert!(q.length() < 2.0, "crosses {crosses}, {high} m up: {q} from the seat");
        }
    }
}

/// Getting up while the ship lands, over where it would else wait, the landing goes on; and one too fast to come round again is not told to
/// stay in orbit.
#[test]
fn getting_up_leaves_the_landing_on() {
    for (landing, speed) in [(true, 0.0), (false, 5000.0)] {
        let (mut s, l) = server_with(1);
        let helm = built(&mut s);
        s.tick();
        l[0].send(ToServer::Use(helm));
        s.tick();
        assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
        s.ships[0].launch = Default::default();
        (s.ships[0].flew, s.ships[0].still) = (true, 0.0);
        let (id, up) = (s.ships[0].body, phys::up(&s.world, s.clients[0].phys.pos));
        s.world.rigid.get_mut(id).unwrap().pos = s.world.bodies[0].centre + up * (s.world.bodies[0].radius + 2500.0);
        s.ships[0].flight.v = up * speed;
        s.ships[0].landing = landing;
        run(&mut s, 0.3);
        chat(&l[0]);
        let seat = s.ships[0].helm;
        l[0].send(ToServer::Touch { id, at: seat.to_array() });
        run(&mut s, 0.3);
        let said = chat(&l[0]);
        assert!(s.clients[0].seat.is_none() && s.ships[0].landing == landing, "{said:?}");
        let line = if landing { "The ship goes on landing by itself" } else { "The ship flies on, away into space" };
        assert!(said.iter().any(|t| t.contains(line)), "{said:?}");
    }
}

/// Who stood in the full cabin of a fast ship as the game was saved is back in the first tick after a load, before the ship moved once: on a free place
/// in the cabin, not through its hull, where it flew off without them.
#[test]
fn who_is_back_in_the_first_tick_after_a_load_is_aboard() {
    let (mut s, _l, _tx) = super::dangers::crossing(&["ann", "bob"], 900.0);
    (s.ships[0].cross, s.ships[0].to) = (None, None);
    let (helm, side) = (s.ships[0].helm, if s.ships[0].flip { -1 } else { 1 });
    let id = s.ships[0].body;
    let full = [((-1, 1), "chair"), ((-2, 0), "sleeping pod foot 1"), ((-2, 1), "sleeping pod head 1")];
    s.world.rigid.set_cells(id, &full.map(|((x, y), n)| (helm + IVec3::new(x, y * side, 0), BLOCKS.id(n))));
    run(&mut s, 0.5);
    let bytes = s.snapshot().to_bytes();
    let (tx, rx) = channel();
    let mut s = Server::from_save(Save::from_bytes(&bytes).unwrap(), rx);
    let (bob, sv) = local();
    tx.send(sv).unwrap();
    bob.send(ToServer::hello("bob".into()));
    bob.send(ToServer::Input(Input::default()));
    for t in 0..40 {
        s.tick();
        let b = s.world.rigid.get(s.ships[0].body).unwrap();
        let at = b.to_local(s.clients[0].phys.pos);
        assert!(b.aboard(at) && s.ships[0].riders.contains_key("bob"), "tick {t}: at {at} of a ship of {}", b.dims);
    }
}
