//! The craft that dive in a gas planet (`rovers::fly_rover`, `engine::depths::fly`): let go from a ship, down to what there is to catch, and back aboard.
use super::*;
use engine::depths;
use engine::rover::{Order, KINDS};
use glam::DVec3;

type L = Link<ToServer, ToClient>;

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ).round() as usize {
        s.tick();
    }
}

fn told(l: &L) -> String {
    drain(l).into_iter().filter_map(|m| m.told()).collect::<Vec<_>>().join("\n")
}

/// `ships::built`'s ship hanging 300 m under the clouds of Uranus with player 0 on its roof, a craft of kind `k` in hand.
fn at_uranus(k: usize) -> (Server, L, usize) {
    at_giant("uranus", k)
}

fn at_giant(name: &str, k: usize) -> (Server, L, usize) {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let helm = super::ships::built(&mut s);
    run(&mut s, 1.0);
    l.send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{}", told(&l));
    s.ships[0].launch = Default::default();
    l.send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, 3.0);
    l.send(ToServer::Input(Input::default()));
    let uranus = s.world.find(name).unwrap();
    let way = DVec3::new(0.8, 0.5, 0.3).normalize();
    let p = s.world.bodies[uranus].centre + way * (s.world.bodies[uranus].radius - 300.0);
    let v = s.world.deep_at(p).unwrap().vel;
    let id = s.ships[0].body;
    s.ships[0].flight.v = v;
    s.world.rigid.get_mut(id).unwrap().pos = p;
    s.clients[0].creative = true;
    s.clients[0].phys.pos = p;
    run(&mut s, 1.0);
    // up on the roof
    let c = &mut s.clients[0];
    (c.seat, c.rides) = (None, false);
    s.ships[0].pilot = None;
    on_roof(&mut s);
    let c = &mut s.clients[0];
    (c.slots[0], c.hand) = (Some(Stack::new(ITEMS.named(KINDS[k].item).unwrap(), 1)), 0);
    told(&l);
    (s, l, uranus)
}

fn on_roof(s: &mut Server) {
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    let mid = b.dims.as_dvec3() * 0.5;
    let at = b.to_world(DVec3::new(mid.x, mid.y, b.dims.z as f64 + 0.05));
    s.clients[0].phys.pos = at;
    s.clients[0].phys.vel = DVec3::ZERO;
}

/// Aside, a little up: over the edge of the roof.
fn out(s: &Server) -> DVec3 {
    let up = phys::up(&s.world, s.clients[0].phys.pos);
    (up.any_orthonormal_vector() + up * 0.4).normalize()
}

fn steer(s: &mut Server, l: &L, id: u32, rise: i8, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ) as usize {
        l.send(ToServer::Rover(Order::Steer { id, go: 0, left: 0, rise, lamp: true }));
        s.tick();
    }
}

fn crate_of(s: &Server, id: u32, item: &str) -> u32 {
    let item = ITEMS.named(item).unwrap();
    s.chests.get(&key(engine::rover::rack(id))).map_or(0, |v| v.iter().flatten().filter(|t| t.item == item).map(|t| t.n as u32).sum())
}

/// Let go from its ship it hangs there; got into it dives through the diamond rain, where its crate fills, to the black ice, breaks some off, and climbs again; got
/// out of by the ship its rider stands aboard and the craft hangs on the hull, and its battery fills.
#[test]
fn a_diamond_craft_brings_black_ice_home() {
    let (mut s, l, uranus) = at_uranus(7);
    // up over its roof there is only gas ahead
    let fwd = out(&s);
    l.send(ToServer::Rover(Order::Launch { fwd }));
    s.tick();
    assert_eq!(s.rovers.list.len(), 1, "{}", told(&l));
    let id = s.rovers.list[0].id;
    let ship = s.ships[0].body;
    assert_eq!(s.rovers.list[0].aboard.map(|a| a.0), Some(ship), "it hangs on the ship");
    run(&mut s, 5.0);
    on_roof(&mut s);
    let near = s.rovers.list[0].at.pos.distance(s.clients[0].phys.pos);
    assert!(near < depths::REACH, "it goes where the ship goes: {near}");
    l.send(ToServer::Rover(Order::Ride(id)));
    s.tick();
    assert!(s.clients[0].rides && s.rovers.list[0].aboard.is_none(), "{}", told(&l));
    s.clients[0].creative = false;
    steer(&mut s, &l, id, -100, 185.0);
    let say = told(&l);
    let r = &s.rovers.list[0];
    let down = |s: &Server| -s.world.deep_at(s.rovers.list[0].at.pos).unwrap().over;
    assert!(r.at.on && (down(&s) - 5800.0).abs() < 2.0, "{} m down", down(&s));
    let gems = crate_of(&s, id, "diamond");
    assert!((3..12).contains(&gems) && say.contains("Diamond in the crate") && say.contains("Hot black ice"), "{gems} {say}");
    steer(&mut s, &l, id, 0, 20.0);
    assert!((4..9).contains(&crate_of(&s, id, "black ice")), "{}", crate_of(&s, id, "black ice"));
    let c = &s.clients[0];
    assert!(c.vitals.dead.is_none() && c.vitals.health == vitals::MAX && s.rovers.list[0].strain == 0.0, "whole, its rider too");
    assert!(s.world.deep_at(c.phys.pos).is_some_and(|a| a.body == uranus));
    steer(&mut s, &l, id, 100, 175.0);
    assert!(down(&s) < 400.0, "up again: {}", down(&s));
    let left = s.rovers.list[0].battery;
    assert!((0.6..0.95).contains(&(left / KINDS[7].range)), "{left} m of battery left");
    // by the ship
    let b = s.world.rigid.get(ship).unwrap();
    let by = b.to_world(DVec3::new(b.dims.x as f64 + 3.0, b.dims.y as f64 * 0.5, 2.0));
    s.rovers.list[0].at.pos = by;
    s.rovers.list[0].at.vel = depths::carried(&s.world, by);
    l.send(ToServer::Rover(Order::Leave));
    s.tick();
    let deck = s.world.rigid.deck(s.clients[0].phys.pos).map(|b| b.id);
    assert!(!s.clients[0].rides && deck == Some(ship) && s.rovers.list[0].aboard.is_some(), "{} {deck:?}", told(&l));
    let b = s.world.rigid.get(ship).unwrap();
    let l = (b.to_local(s.clients[0].phys.pos) + DVec3::Z * 0.3).floor().as_ivec3();
    let roof = |c: glam::IVec3| (c.z + 2..b.dims.z).any(|z| b.solid(glam::IVec3::new(c.x, c.y, z)));
    assert!(roof(l) && !b.solid(l), "in under its roof: {l} of {}", b.dims);
    // (this ship has no life support)
    s.clients[0].creative = true;
    run(&mut s, 30.0);
    assert!(s.rovers.list[0].battery > left && s.clients[0].vitals.dead.is_none(), "the ship fills it");
}

/// A nacre hull holds down to the glowing seas and is crushed in them with who is in it, and not before its rider was told.
#[test]
fn a_weaker_hull_is_crushed_in_the_seas() {
    let (mut s, l, _) = at_uranus(3);
    let fwd = out(&s);
    l.send(ToServer::Rover(Order::Launch { fwd }));
    s.tick();
    let id = s.rovers.list[0].id;
    l.send(ToServer::Rover(Order::Ride(id)));
    s.tick();
    s.clients[0].creative = false;
    let holds = depths::press(&s.world, s.rovers.list[0].at.pos, depths::NACRE_M).unwrap().hold;
    let down = |s: &Server| -s.world.deep_at(s.rovers.list[0].at.pos).unwrap().over;
    while down(&s) < holds - 200.0 {
        steer(&mut s, &l, id, -100, 1.0);
    }
    assert!(told(&l).contains("The hull creaks") && s.rovers.list[0].strain == 0.0);
    steer(&mut s, &l, id, -100, 30.0);
    assert!(s.rovers.list.is_empty() && s.clients[0].vitals.dead.is_some(), "{}", told(&l));
}

/// Who left the server in its craft deep down sits in it again when back, on Jupiter too, whose air goes far faster than any rover may; one who only fell
/// there does not.
#[test]
fn one_who_comes_back_sits_in_the_craft_again() {
    let (mut s, l, _) = at_giant("jupiter", 7);
    let fwd = out(&s);
    l.send(ToServer::Rover(Order::Launch { fwd }));
    s.tick();
    let id = s.rovers.list[0].id;
    l.send(ToServer::Rover(Order::Ride(id)));
    s.tick();
    s.clients[0].creative = false;
    steer(&mut s, &l, id, -100, 60.0);
    assert!(s.rovers.list[0].at.vel.length() > 200.0);
    let mut save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    let (tx, rx) = channel();
    let other = save.players[0].clone();
    save.players.push(crate::save::Saved { name: "faller".into(), pos: (DVec3::from_array(other.pos) + DVec3::X * 40.0).to_array(), ..other });
    let mut back = Server::from_save(save, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    run(&mut back, 3.0);
    assert!(back.clients[0].rides && back.rovers.list[0].seats[0] == Some(back.clients[0].player.id) && back.clients[0].vitals.dead.is_none(), "{}", told(&l));
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("faller".into()));
    run(&mut back, 0.5);
    assert!(!back.clients[1].rides);
}

/// A craft hung under a ship's side is not left in the ground the ship lands on, and one in its hold is not got into on the way.
#[test]
fn a_hung_craft_is_set_down_where_it_fits() {
    let (mut s, l, _) = at_uranus(7);
    let fwd = out(&s);
    l.send(ToServer::Rover(Order::Launch { fwd }));
    s.tick();
    let (ship, d) = s.rovers.list[0].aboard.unwrap();
    // (its foot three blocks under the middle of the hull's floor, where the pad's rock is)
    let (_, air) = on_land(&s);
    let ground = Block { pos: air.pos - glam::IVec3::Z * 4, ..air };
    let low = s.world.block_centre(ground);
    for (x, y, z) in (-3..=3).flat_map(|x| (-3..=3).flat_map(move |y| (-1..=3).map(move |z| (x, y, z)))) {
        s.world.set_block(Block { pos: ground.pos + glam::IVec3::new(x, y, z), ..ground }, BLOCKS.id("stone"));
    }
    s.rovers.list[0].aboard = Some((ship, d));
    s.unload_rovers(ship, |_| low, glam::DQuat::IDENTITY);
    let at = s.rovers.list[0].at.pos;
    assert!(s.rovers.list[0].aboard.is_none() && depths::fits(&s.world, at) && (3.0..12.0).contains(&at.distance(low)), "{} m up", at.distance(low));
    // in the hold
    let b = s.world.rigid.get(ship).unwrap();
    let inside = engine::rover::Drive { pos: DVec3::new(2.5, 2.5, 2.0), up: DVec3::Z, fwd: DVec3::X, vel: DVec3::ZERO, steer: 0.0, on: true };
    let there = inside.out_of(b);
    let r = &mut s.rovers.list[0];
    (r.aboard, r.at) = (Some((ship, inside)), there);
    let id = r.id;
    on_roof(&mut s);
    l.send(ToServer::Rover(Order::Ride(id)));
    s.tick();
    assert!(!s.clients[0].rides && s.rovers.list[0].aboard.is_some(), "{}", told(&l));
}

/// Let go with no ship near, a craft would be off with the wind before its owner could climb in: it takes them in at once.
#[test]
fn one_let_go_far_from_a_ship_takes_its_owner_in() {
    let (mut s, l, uranus) = at_uranus(7);
    let b = &s.world.bodies[uranus];
    let at = b.centre + DVec3::new(-0.6, 0.7, 0.2).normalize() * (b.radius - 4900.0);
    s.clients[0].phys.pos = at;
    let fwd = engine::phys::up(&s.world, at).any_orthonormal_vector();
    l.send(ToServer::Rover(Order::Launch { fwd }));
    s.tick();
    assert_eq!(s.rovers.list.len(), 1, "{}", told(&l));
    let r = &s.rovers.list[0];
    assert!(r.aboard.is_none() && r.seats[0] == Some(s.clients[0].player.id) && s.clients[0].rides, "{:?}", r.seats);
    run(&mut s, 3.0);
    assert!(s.clients[0].phys.pos.distance(s.rovers.list[0].at.pos) < 3.0);
}
