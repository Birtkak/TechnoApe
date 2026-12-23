//! ADR 0616 The yards in orbit (`server::yard`): built on, a ship taken out, flown and set down again.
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

/// The plates in the longest berth's floor: all but its two striped edges and the 13 striped lines across it.
const FLOOR_5: usize = 200 * 40 - 2 * 200 - 13 * 38;

/// It hangs at the balance height; whoever is on it stands, breathes and is drawn back when they fall; a block placed is taken from the store, and told alone; the
/// yard's own blocks stay; and the elevator fills the store with what lies in it.
#[test]
fn a_yard_is_built_on_from_its_store() {
    let (mut s, l, at, id) = in_orbit();
    let t = s.stands(at).unwrap();
    let r = s.world.rigid.get(id).unwrap().clone();
    assert!((s.clients[0].phys.pos.distance(s.world.bodies[0].centre) - t.balance).abs() < 5.0);
    assert_eq!((count(&r, "titanium plating"), r.dims.x), (64 * 40 - 2 * 64 - 4 * 38, 71));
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
    assert!(got.iter().any(|m| matches!(m, ToClient::Opened(b, p) if *b == under && DVec3::from(*p).distance(s.clients[0].phys.pos) < 3.0)) && got.iter().any(|m| matches!(m, ToClient::Chest { at, .. } if *at == under)));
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
    // nothing is built where its floor is to grow, nor by who has nothing to pay with
    assert!(s.yard_forbids(id, IVec3::new(7 + 64, 20, 0), hull).is_some() && s.yard_forbids(id, IVec3::new(7 + 64, 20, 1), hull).is_none());
    assert!(!s.body_edit(0, id, deck + IVec3::Z * 2, BLOCKS.id("planks")));
    drain(&l);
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
    // what its screen of worlds offers there
    drain(&l);
    s.ships[0].asked = 0;
    l.send(ToServer::Ways);
    run(&mut s, 0.1);
    let ways = drain(&l).into_iter().find_map(|m| if let ToClient::Ways(w) = m { Some(w) } else { None }).expect("asked for");
    assert_eq!((ways[0].short.as_str(), ways[1].short.as_str(), ways[1].can), ("Set it down", "Too big to land", ship::Can::No), "{ways:?}");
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

/// Its way ends over the smallest rock in the moon's own frame, and it goes on round it there: from as high as over Luna
/// Phobos let it slide off to Mars.
#[test]
fn a_huge_ship_stays_with_the_smallest_moon() {
    let (mut s, l, _, id) = in_orbit();
    s.clients[0].aired = true;
    let helm = build(&mut s, id, 64, 20, 12);
    let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
    s.put(0, p, DVec3::X);
    s.touch(0, id, helm);
    run(&mut s, 3.0);
    let to = s.world.find("Phobos").unwrap();
    l.send(ToServer::Bound(Some(to as u16)));
    run(&mut s, 5.0);
    assert!(s.ships[0].cross.is_some() || s.ships[0].to.is_some(), "{:?}", chat(&l));
    let mut t = 0.0;
    while (s.ships[0].cross.is_some() || s.ships[0].to.is_some()) && t < 600.0 {
        run(&mut s, 5.0);
        t += 5.0;
    }
    let at = |s: &Server| {
        let p = s.world.rigid.get(s.ships[0].body).unwrap().pos;
        (s.world.frame_at(p), s.world.altitude(p))
    };
    println!("there in {t} s: {:?}, {:?}", at(&s), chat(&l));
    for _ in 0..10 {
        run(&mut s, 30.0);
        let (f, up) = at(&s);
        assert!(f == to && up > 0.0 && up < 1000.0, "{} {up:.0} m up", s.world.bodies[f].name);
    }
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
    assert_eq!((r.dims.x, count(r, "titanium plating")), (7 + RULES.stages[4].yard, FLOOR_5));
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

/// A ship set down keeps its fuel with its cockpit moved, its unit's oxygen comes out of the yard's store, what a chest of it holds goes there,
/// and who logged out aboard stands in the yard again.
#[test]
fn what_a_ship_held_is_kept_when_it_is_set_down() {
    let (mut s, l, at, id) = in_orbit();
    s.clients[0].aired = true;
    let helm = build(&mut s, id, 24, 8, 6);
    let unit = helm + IVec3::new(2, 0, 0);
    s.world.rigid.set_cells(id, &[(unit, BLOCKS.id("ship life support"))]);
    let store = s.world.block_at(s.world.block_centre(Block { pos: IVec3::new(at.pos.x, at.pos.y, s.world.bodies[0].layers - 1), ..at }));
    assert!(s.is_store(store));
    s.fill(store, stack("oxygen tank", 1));
    s.fill(store, stack("oxygen tank", 1));
    s.fill(store, stack("fusion cell", 9));
    s.clients[0].creative = false;
    let seat = |s: &mut Server, helm: IVec3| {
        let p = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
        s.put(0, p, DVec3::X);
        s.touch(0, id, helm);
    };
    seat(&mut s, helm);
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    run(&mut s, 4.0);
    let tank = ITEMS.named("oxygen tank").unwrap();
    let tanks = |v: &[Slot]| v.iter().flatten().filter(|t| t.item == tank).map(|t| t.n as u32).sum::<u32>();
    assert_eq!((s.ships[0].chests.iter().map(|c| tanks(&c.1)).sum::<u32>(), tanks(&s.chests[&key(store)])), (1, 1), "{:?}", chat(&l));
    let fuel = s.ships[0].flight.fuel;
    assert!(fuel > 0.0);
    // (one who left the server two blocks from the cockpit)
    let aboard = s.ships[0].helm.as_dvec3() + DVec3::new(2.5, 0.5, 0.0);
    s.ships[0].riders.insert("bo".into(), aboard);
    s.clients[0].player.name = "ape".into();
    let mut bo = s.snapshot().players.first().cloned().expect("the one here");
    (bo.name, bo.pos) = ("bo".into(), [0.0; 3]);
    s.absent.insert("bo".into(), bo);
    l.send(ToServer::Bound(Some(ship::STATION)));
    run(&mut s, 0.2);
    assert!(s.ships.is_empty(), "{:?}", chat(&l));
    let r = s.world.rigid.get(id).unwrap();
    assert!(DVec3::from_array(s.absent["bo"].pos).distance(r.to_world(helm.as_dvec3() + DVec3::new(2.5, 0.5, 0.0))) < 0.1);
    // the unit still holds a tank: not to be dug before that is out
    s.clients[0].creative = true;
    s.clients[0].phys.pos = r.to_world(unit.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02));
    assert!(!s.body_edit(0, id, unit, engine::blocks::AIR));
    s.touch(0, id, unit);
    assert_eq!(tanks(&s.chests[&key(store)]), 2, "{:?}", chat(&l));
    assert!(s.body_edit(0, id, unit, engine::blocks::AIR), "{:?}", chat(&l));
    s.clients[0].creative = false;
    // the cockpit one block on: the same fuel
    let to = helm + IVec3::X;
    s.world.rigid.set_cells(id, &[(helm, engine::blocks::AIR), (to, BLOCKS.id("cockpit"))]);
    seat(&mut s, to);
    assert_eq!((s.ships.len(), s.ships[0].flight.fuel), (1, fuel), "{:?}", chat(&l));
    assert!(s.lifters.yards.values().all(|y| y.laid.is_empty()));
}

/// Half an engine over the berth's edge is no ship's; and nothing is built so far out that the yard could not grow to its longest any more.
#[test]
fn a_yard_refuses_what_would_break_it() {
    let (mut s, l, at, id) = in_orbit();
    let helm = build(&mut s, id, 24, 8, 6);
    let p = engine::multiblocks::MULTIBLOCKS.named("large ship engine").unwrap();
    // (its middle on the berth's last row, one row of it over the rail; joined to the hull by a wall)
    let mid = IVec3::new(12, 1, 2);
    let mut set: Vec<(IVec3, u16)> = p.cells(0).map(|(d, _)| (mid + d, BLOCKS.id(if d == IVec3::ZERO { "large ship engine" } else { "large ship engine frame" }))).collect();
    set.push((mid + IVec3::new(0, 1, 2), BLOCKS.id("ship hull")));
    set.retain(|c| c.0.z > 0);
    s.world.rigid.set_cells(id, &set);
    let r = s.world.rigid.get(id).unwrap();
    s.put(0, r.to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02)), DVec3::X);
    chat(&l);
    s.touch(0, id, helm);
    assert!(s.ships.is_empty() && chat(&l).iter().any(|t| t.contains("not all over the berth")));
    let hull = BLOCKS.id("ship hull");
    assert!(s.yard_forbids(id, IVec3::new(20, 60, 0), hull).is_some() && s.yard_forbids(id, IVec3::new(20, 48, 0), hull).is_none());
    assert!(s.yard_forbids(id, IVec3::new(20, 44, 0), BLOCKS.id("elevator control desk")).is_some());
    // built to every corner that is let, it still grows
    for c in [IVec3::new(-7, -7, -7), IVec3::new(213, 48, 32)] {
        assert!(s.yard_forbids(id, c, hull).is_none(), "{c}");
        let low = -s.world.rigid.get(id).unwrap().dims.min(IVec3::ZERO);
        let c = if c.x > 0 { c + 7 } else { c } + low;
        assert!(s.world.rigid.set_cell(id, c, hull), "{c}");
    }
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 5;
    run(&mut s, 1.1);
    let r = s.world.rigid.get(id).unwrap();
    assert_eq!((count(r, "titanium plating"), r.dims), (FLOOR_5, IVec3::new(221, 56, 40)));
}

/// What the largest yard costs with a hull of its whole berth in it: `docs/perf-debt.md` has the numbers.
#[test]
#[ignore = "a measurement"]
fn cost_of_a_yard() {
    let (mut s, l, at, id) = in_orbit();
    s.lifters.list.get_mut(&key(at)).unwrap().stage = 5;
    run(&mut s, 1.1);
    let helm = build(&mut s, id, 192, 36, 28);
    let hull = BLOCKS.id("ship hull");
    let r = s.world.rigid.get(id).unwrap();
    println!("{} blocks in {} cells", r.cells.iter().filter(|m| **m != engine::blocks::AIR).count(), r.cells.len());
    s.put(0, r.to_world(helm.as_dvec3() + DVec3::new(-1.5, 0.5, 0.02)), DVec3::X);
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    assert!(s.body_edit(0, id, helm + IVec3::new(0, 0, 1), hull), "{:?}", chat(&l));
    println!("a block placed: {:.1} ms", ms(t));
    let t = std::time::Instant::now();
    (0..100).for_each(|_| s.tick());
    println!("a tick with it standing: {:.2} ms", ms(t) / 100.0);
    let t = std::time::Instant::now();
    s.touch(0, id, helm);
    println!("taken out: {:.1} ms", ms(t));
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l));
    let t = std::time::Instant::now();
    s.tick();
    println!("the tick that tells it whole: {:.1} ms", ms(t));
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    l.send(ToServer::Bound(Some(luna as u16)));
    let t = std::time::Instant::now();
    (0..400).for_each(|_| s.tick());
    println!("a tick with it under way: {:.2} ms", ms(t) / 400.0);
}
