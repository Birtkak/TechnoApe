//! [draft] The yards in orbit (`server::yard`): built on, a ship taken out, flown and set down again.
use super::elevator::{anchor, high, stack};
use super::*;
use engine::rigid::Rigid;
use engine::ship::{self, Dock};
use engine::tether::RULES;
use glam::IVec3;

/// A world with one player in the yard over a first stage elevator: the server, its link, the anchor and the yard's body.
fn in_orbit() -> (Server, Link<ToServer, ToClient>, Block, u32) {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let at = high(&s, 0.0);
    anchor(&mut s, at);
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 1;
    s.clients[0].creative = true;
    run(&mut s, 1.1);
    let (p, look) = s.yard_stand(at).expect("a yard stands");
    s.put(0, p, look);
    run(&mut s, 0.5);
    let id = s.lifters.yards[&key(at)].body;
    (s, l, at, id)
}

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ) as usize {
        s.tick();
    }
}

fn chat(l: &Link<ToServer, ToClient>) -> Vec<String> {
    drain(l).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect()
}

fn count(b: &Rigid, n: &str) -> usize {
    b.cells.iter().filter(|m| **m == BLOCKS.id(n)).count()
}

/// A hull `long` m long in the berth of yard `id`, hollow, with walls every 8 m, its fusion engines under its tail: put there as the builder's
/// blocks. Its cockpit's cell in the yard.
fn build(s: &mut Server, id: u32, long: i32, wide: i32, high: i32) -> IVec3 {
    let r = s.world.rigid.get_mut(id).unwrap();
    // (the porch is 7 m, the rail 1; the yard's box is its own yet)
    let o = IVec3::new(7, 2, 4);
    r.set_cell(o + IVec3::new(long - 1, wide - 1, high - 1), BLOCKS.id("ship hull"));
    let put = |r: &mut Rigid, c: IVec3, m: &str| {
        let k = ((c.z * r.dims.y + c.y) * r.dims.x + c.x) as usize;
        r.cells[k] = BLOCKS.id(m);
    };
    for z in 0..high {
        for y in 0..wide {
            for x in 0..long {
                if x % 8 == 0 || x == long - 1 || y == 0 || y == wide - 1 || z == 0 || z == high - 1 {
                    put(r, o + IVec3::new(x, y, z), "ship hull");
                }
            }
        }
    }
    let p = engine::multiblocks::MULTIBLOCKS.named("fusion ship engine").unwrap();
    for x in [1, 5] {
        for (d, _) in p.cells(0) {
            put(r, o + IVec3::new(x + 1, 3, -3) + d, if d == IVec3::ZERO { "fusion ship engine" } else { "fusion ship engine frame" });
        }
    }
    let helm = o + IVec3::new(long / 2 + 1, 2, 1);
    put(r, helm, "cockpit");
    let com = r.shape().com;
    r.shape = None;
    let now = r.shape().com;
    r.pos += r.rot * (now - com);
    s.world.rigid.changed(id);
    helm
}

/// It hangs at the balance height; whoever is on it stands, breathes and is drawn back when they fall; a block placed is taken from the store, and told alone; the
/// yard's own blocks stay; and the elevator fills the store with what lies in it.
#[test]
fn a_yard_is_built_on_from_its_store() {
    let (mut s, l, at, id) = in_orbit();
    let t = s.stands(at).unwrap();
    let r = s.world.rigid.get(id).unwrap().clone();
    assert!((s.clients[0].phys.pos.distance(s.world.bodies[0].centre) - t.balance).abs() < 5.0);
    assert_eq!((count(&r, "launch pad"), r.dims.x), (64 * 40, 71));
    s.clients[0].creative = false;
    let feet = s.clients[0].phys.pos;
    for _ in 0..60 {
        l.send(ToServer::Input(Default::default()));
        s.tick();
    }
    let c = &s.clients[0];
    assert!(c.phys.on_ground && c.aired && c.phys.pos.distance(feet) < 0.2 && c.vitals.dead.is_none(), "{:?} {}", c.phys.on_ground, c.phys.pos.distance(feet));
    // the store opened by its block
    let store = IVec3::new(2, 24, 1);
    assert_eq!(r.cell(store), BLOCKS.id("pod pad"));
    s.clients[0].phys.pos = r.to_world(store.as_dvec3() + DVec3::new(2.0, 0.5, 0.02));
    drain(&l);
    s.touch(0, id, store);
    s.tick();
    let under = s.clients[0].chest.expect("open");
    let got = drain(&l);
    assert!(got.iter().any(|m| matches!(m, ToClient::Opened(b) if *b == under)) && got.iter().any(|m| matches!(m, ToClient::Chest { at, .. } if *at == under)));
    // one of a thing asks for more
    let hull = BLOCKS.id("ship hull");
    assert_eq!(s.fill(under, Stack::new(hull, 1)), 0);
    s.fill(at, Stack::new(hull, 64));
    s.fill(at, stack("cargo pod", 2));
    s.lifters.list.get_mut(&key(at)).unwrap().charge = 1e12;
    run(&mut s, (t.balance - t.radius) / engine::tether::CLIMBS + 5.0);
    let held = |s: &Server| s.chests[&key(under)].iter().flatten().filter(|x| x.item == hull).map(|x| x.n).sum::<u16>();
    assert_eq!(held(&s), 65, "{:?}", s.lifters.pods);
    // built from it, nothing in the pack; the last one stays
    let deck = IVec3::new(8, 21, 0);
    s.clients[0].phys.pos = r.to_world(DVec3::new(6.0, 21.5, 1.02));
    drain(&l);
    assert!(s.body_edit(0, id, deck + IVec3::Z, hull), "{:?}", chat(&l));
    assert_eq!(held(&s), 64);
    s.tick();
    let told = drain(&l);
    assert!(told.iter().any(|m| matches!(m, ToClient::Cells(v) if v == &vec![(id, (deck + IVec3::Z).to_array(), hull)])) && !told.iter().any(|m| matches!(m, ToClient::Rigid { full, .. } if full.iter().any(|b| b.id == id))));
    // the client that sets the same cell has the same body
    let mut mine = r.clone();
    mine.set_cell(deck + IVec3::Z, hull);
    let now = s.world.rigid.get(id).unwrap();
    assert!(mine.cells == now.cells && mine.pos == now.pos);
    // its own floor cannot be dug
    s.clients[0].creative = true;
    assert!(!s.body_edit(0, id, deck, engine::blocks::AIR));
    s.clients[0].creative = false;
    // off it, the line draws back
    let down = r.rot * DVec3::Z;
    s.clients[0].phys.pos = r.to_world(DVec3::new(20.0, 20.0, 0.0)) - down * 30.0;
    run(&mut s, 1.5);
    assert!(s.clients[0].phys.pos.distance(s.yard_stand(at).unwrap().0) < 3.0, "{:?}", chat(&l));
    // and down by the door
    let door = IVec3::new(2, 21, 1);
    s.touch(0, id, door);
    assert_eq!(s.lifters.rides.len(), 1, "{:?}", chat(&l));
}

/// Pieces of a large engine placed one by one aboard form it, and one dug parts it again.
#[test]
fn a_large_engine_forms_in_a_yard() {
    let (mut s, l, _, id) = in_orbit();
    let p = engine::multiblocks::MULTIBLOCKS.named("large ship engine").unwrap();
    let mid = IVec3::new(10, 20, 1);
    let mut cells: Vec<IVec3> = p.cells(0).map(|c| mid + c.0).collect();
    cells.sort_by_key(|c| c.z);
    for c in &cells {
        s.clients[0].phys.pos = s.world.rigid.get(id).unwrap().to_world(DVec3::new(6.0, 20.5, 1.02));
        assert!(s.body_edit(0, id, *c, BLOCKS.id(if *c == mid { "large ship engine interface" } else { "engine frame" })), "{c} {:?}", chat(&l));
    }
    let r = s.world.rigid.get(id).unwrap();
    assert_eq!((count(r, "large ship engine"), count(r, "large ship engine frame")), (1, 26));
    assert!(s.body_edit(0, id, mid + IVec3::new(-1, 0, 0), engine::blocks::AIR));
    let r = s.world.rigid.get(id).unwrap();
    assert_eq!((count(r, "large ship engine"), count(r, "engine frame"), count(r, "elevator control desk")), (0, 25, 1));
}

/// A ship too big for the ground is taken out of the yard, saved in its berth, set down again as the same blocks, and flown to Luna, where it circles; and home into
/// its place again.
#[test]
fn a_huge_ship_flies_to_luna_and_back_to_its_yard() {
    let (mut s, l, _, id) = in_orbit();
    s.clients[0].aired = true;
    let helm = build(&mut s, id, 64, 20, 12);
    let whole = s.world.rigid.get(id).unwrap().clone();
    let seat = |s: &mut Server| {
        let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
        s.put(0, p, DVec3::X);
        s.touch(0, id, helm);
    };
    seat(&mut s);
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    let n = s.world.rigid.get(s.ships[0].body).unwrap().cells.iter().filter(|m| **m != engine::blocks::AIR).count();
    println!("{n} blocks, {:.0} t, {:.1} times its weight at home", s.ships[0].craft.dry / 1000.0, s.ships[0].craft.thrust / (s.ships[0].craft.dry * s.world.surface_g(0)));
    assert!(n > ship::MOST && s.ships[0].craft.orbit && count(s.world.rigid.get(id).unwrap(), "ship hull") == 0);
    run(&mut s, 3.0);
    assert_eq!(s.ships[0].dock, Dock::Full, "{:?}", chat(&l));
    // saved in its berth
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.yards_file(), s.yards_file());
    run(&mut back, 2.0);
    assert!(back.ships[0].dock != Dock::Away && back.ships[0].craft.orbit);
    // set down and taken out again
    l.send(ToServer::Bound(Some(ship::STATION)));
    run(&mut s, 0.2);
    assert!(s.ships.is_empty(), "{:?}", chat(&l));
    let r = s.world.rigid.get(id).unwrap();
    assert!(r.cells == whole.cells && r.pos.distance(whole.pos) < 0.01, "{}", r.pos.distance(whole.pos));
    assert!(s.lifters.yards.values().all(|y| y.laid.len() == 1 && y.laid[0].fuel > 0.0));
    seat(&mut s);
    run(&mut s, 3.0);
    chat(&l);
    // to Luna, and it stays over it
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    l.send(ToServer::Bound(Some(luna as u16)));
    let t0 = std::time::Instant::now();
    run(&mut s, 200.0);
    println!("{:.2} ms a tick under way: {:?}", t0.elapsed().as_secs_f64() * 1000.0 / 4000.0, chat(&l));
    let p = s.world.rigid.get(s.ships[0].body).unwrap().pos;
    assert!(s.world.nearest(p) == luna && s.ships[0].cross.is_none() && !s.ships[0].landing, "{:?}", chat(&l));
    run(&mut s, 60.0);
    let p = s.world.rigid.get(s.ships[0].body).unwrap().pos;
    assert!(s.world.nearest(p) == luna && s.world.altitude(p) > 2000.0, "{} m up", s.world.altitude(p));
    // home
    l.send(ToServer::Bound(Some(ship::STATION)));
    let mut t = 0.0;
    while s.ships[0].dock == Dock::Away && t < 400.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    println!("home in {t} s: {:?}", chat(&l));
    run(&mut s, 5.0);
    l.send(ToServer::Bound(Some(ship::STATION)));
    run(&mut s, 0.2);
    assert!(s.ships.is_empty() && s.clients[0].vitals.dead.is_none(), "{:?}", chat(&l));
    assert!(s.world.rigid.get(id).unwrap().cells == whole.cells);
}

/// Each stage makes the berth longer, and what was built there stays where it was.
#[test]
fn a_yard_grows_with_its_elevator() {
    let (mut s, _l, at, id) = in_orbit();
    let helm = build(&mut s, id, 20, 8, 6);
    let was = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3());
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 5;
    let t0 = std::time::Instant::now();
    run(&mut s, 1.1);
    println!("{:.0} ms for the second it grew in", t0.elapsed().as_secs_f64() * 1000.0);
    let r = s.world.rigid.get(id).unwrap();
    assert_eq!((r.dims.x, count(r, "launch pad")), (7 + RULES.stages[4].yard, 200 * 40));
    assert!(r.to_world(helm.as_dvec3()).distance(was) < 0.01 && ship::is_helm(r.cell(helm)));
}

/// `/elevator 2` builds an anchor on dry ground at the equator and stands who asked in its yard; asked again with more it grows.
#[test]
fn a_command_builds_an_elevator_and_its_yard() {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::Chat("/elevator 2".into()));
    run(&mut s, 0.2);
    assert!(s.lifters.list.is_empty(), "a survival player builds none");
    s.clients[0].creative = true;
    for (stage, long) in [(2, 96), (5, 200), (1, 200)] {
        l.send(ToServer::Chat(format!("/elevator {stage}")));
        run(&mut s, 1.1);
        assert_eq!(s.lifters.list.len(), 1);
        let y = s.lifters.yards.values().next().expect("a yard");
        assert_eq!(y.long, long, "{:?}", chat(&l));
        assert!(s.yard_stand(y.at).unwrap().0.distance(s.clients[0].phys.pos) < 1.0);
    }
}
