//! Spaceships ([draft], `server::ships`): blocks on a launch pad lift off as one body, are flown by hand or by the autopilot, and settle
//! back into blocks with what they held.
use super::*;
use glam::IVec3;

/// A ship of 5 x 5 x 5 on a pad high over the land of `s`: a hollow hull, an engine and tanks in its floor, a cockpit and a chest inside.
/// Its cockpit's cell; client 0 stands beside it, in creative.
fn built(s: &mut Server) -> Block {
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
                    (0, 0, 0) => "rocket engine",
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
    s.snapshot().edits.iter().filter(|e| BLOCKS.get(e.1).is_some_and(|d| matches!(d.name.as_str(), "ship hull" | "chest" | "rocket engine" | "fuel tank") || engine::ship::is_helm(d.id))).count()
}

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ) as usize {
        s.tick();
    }
}

fn chat(l: &Link<ToServer, ToClient>) -> Vec<String> {
    drain(l).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect()
}

/// It lifts off as one body with the block round its pilot, one standing in its cabin goes along on its floor, and let down it stands as
/// the same blocks, the chest with what it held.
#[test]
fn a_ship_lifts_off_with_all_aboard_and_lands_as_blocks() {
    let (mut s, l) = server_with(2);
    let helm = built(&mut s);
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
    let h0 = s.world.altitude(s.clients[0].phys.pos);
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 10.0);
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
    run(&mut s, 6.0);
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
    assert!(!phys::blocked(&s.world, s.clients[1].phys.pos), "nobody stands in a wall");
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
        s.world.set_block(Block { pos: helm.pos + IVec3::new(-1, 0, -2) + o, ..helm }, BLOCKS.id("rocket engine"));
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
