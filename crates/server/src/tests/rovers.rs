//! The rovers (ADR 0627, `server::rovers`).
use super::*;
use engine::rover::{self, Drive, Order, Seen, Stick};
use engine::items::Holder;
use glam::IVec3;

type L = Link<ToServer, ToClient>;

fn item() -> u16 {
    ITEMS.named(rover::ITEM).unwrap()
}

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ) as usize {
        s.tick();
    }
}

/// A floor of stone high over the land with `n` players on it, each with a rover in hand: the floor's middle cell, which is over it.
fn floor(n: usize) -> (Server, Vec<L>, Block) {
    let (mut s, l) = server_with(n);
    s.tick();
    let (_, air) = on_land(&s);
    let at = Block { pos: air.pos + IVec3::Z * 12, ..air };
    for x in -20..=20 {
        for y in -20..=20 {
            s.world.set_block(Block { pos: at.pos + IVec3::new(x, y, -1), ..at }, BLOCKS.id("stone"));
        }
    }
    for i in 0..n {
        stand(&mut s, i, Block { pos: at.pos + IVec3::new(-3, i as i32, 0), ..at });
        let c = &mut s.clients[i];
        (c.slots[0], c.hand) = (Some(Stack::new(item(), 1)), 0);
    }
    *s.item_made.entry(item()).or_default() += n as i64;
    l.iter().for_each(|l| _ = drain(l));
    (s, l, at)
}

fn stand(s: &mut Server, i: usize, b: Block) {
    let mid = s.world.block_centre(b);
    let feet = mid - phys::up(&s.world, mid) * 0.49;
    let ahead = s.world.block_centre(Block { pos: b.pos + IVec3::X, ..b }) - mid;
    let c = &mut s.clients[i];
    (c.phys.pos, c.phys.vel, c.phys.fwd, c.player.pos) = (feet, DVec3::ZERO, ahead.normalize(), feet.to_array());
}

fn under(b: Block) -> Block {
    Block { pos: b.pos - IVec3::Z, ..b }
}

fn seen(l: &L) -> Vec<Seen> {
    drain(l).into_iter().filter_map(|m| if let ToClient::Rovers { seen, .. } = m { Some(seen) } else { None }).flatten().collect()
}

fn chat(l: &L) -> String {
    drain(l).into_iter().filter_map(|m| m.told()).collect::<Vec<_>>().join("\n")
}

/// A driver's client for `secs`: the server's own steps between its words, as `rovers.rs` of the client does. Where it is at the end.
fn drive(s: &mut Server, l: &L, id: u32, mut at: Drive, stick: Stick, secs: f64) -> Drive {
    for _ in 0..(secs * TICK_HZ) as usize {
        for _ in 0..3 {
            rover::step(&s.world, &mut at, stick, 1.0 / (3.0 * TICK_HZ));
        }
        l.send(ToServer::Rover(Order::Drive { id, at, lamp: true, up: false }));
        s.tick();
    }
    at
}

const GO: Stick = Stick { go: 1.0, left: 0.0, rise: 0.0, brake: false, empty: false };

/// Put down, got into by two and driven, its friend going along; a jump, a way through a wall and a stranger's word are not taken; got
/// out of beside it, and taken up with what its battery lost.
#[test]
fn a_rover_is_put_down_driven_and_taken_up() {
    let (mut s, l, mid) = floor(2);
    assert!(s.put_rover(0, under(mid)), "there is one in hand");
    let r = &s.rovers.list[0].at;
    assert!((s.world.block_centre(mid) - r.pos).dot(r.fwd) > 0.2, "its seats, not its crate, stand where one looked");
    assert!(s.clients[0].slots[0].is_none() && s.rovers.list.len() == 1, "{}", chat(&l[0]));
    s.tick();
    let r = seen(&l[1])[0];
    assert_eq!((r.seats, r.battery), ([None; 2], 100));
    // a second one does not stand in it
    s.put_rover(1, under(mid));
    assert!(s.rovers.list.len() == 1 && chat(&l[1]).contains("No room"));
    for i in 0..2 {
        l[i].send(ToServer::Rover(Order::Ride(r.id)));
        s.tick();
    }
    let ids = [0, 1].map(|i| Some(s.clients[i].player.id));
    assert_eq!(s.rovers.list[0].seats, ids);
    let from = s.rovers.list[0].at;
    run(&mut s, 0.5);
    let at = drive(&mut s, &l[0], r.id, from, GO, 1.5);
    let here = s.rovers.list[0].at;
    assert!(here.pos.distance(at.pos) < 0.01 && here.pos.distance(from.pos) > 5.0, "it went {} m, told {}", here.pos.distance(from.pos), at.pos.distance(from.pos));
    for (i, seat) in rover::SEATS.into_iter().enumerate() {
        assert!(s.clients[i].phys.pos.distance(here.point(seat)) < 0.01, "client {i} goes along");
    }
    assert!(s.rovers.list[0].lamp && s.rovers.list[0].battery < rover::RANGE - 2.0);
    // the friend does not drive, and nobody jumps
    let put = s.rovers.list[0].put;
    let far = Drive { pos: here.pos + here.fwd * 60.0, ..here };
    l[1].send(ToServer::Rover(Order::Drive { id: r.id, at, lamp: false, up: false }));
    s.tick();
    assert!(s.rovers.list[0].lamp && s.rovers.list[0].put == put);
    l[0].send(ToServer::Rover(Order::Drive { id: r.id, at: far, lamp: false, up: false }));
    s.tick();
    assert!(s.rovers.list[0].put != put && s.rovers.list[0].at.pos.distance(here.pos) < 1.0, "put back");
    // out, beside it, and the lamps off so it is seen
    for i in 0..2 {
        l[i].send(ToServer::Rover(Order::Leave));
    }
    s.tick();
    let now = s.rovers.list[0].at.pos;
    for i in 0..2 {
        let c = &s.clients[i];
        assert!(c.seat.is_none() && !phys::blocked(&s.world, c.phys.pos) && (0.5..4.0).contains(&c.phys.pos.distance(now)), "client {i}, {} m off", c.phys.pos.distance(now));
    }
    run(&mut s, 2.0);
    assert!(s.rovers.list[0].still > 0, "it stands");
    let left = s.rovers.list[0].battery;
    l[0].send(ToServer::Rover(Order::Take(r.id)));
    s.tick();
    let st = s.clients[0].slots.iter().flatten().find(|x| x.item == item()).copied().expect("in the pack again");
    assert!(s.rovers.list.is_empty() && (st.payload as f64 - (rover::RANGE - left)).abs() < 1.0);
    // and down again it has what it had
    let k = s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == item())).unwrap();
    s.clients[0].hand = k as u8;
    let near = s.world.block_at(s.clients[0].phys.pos);
    s.put_rover(0, Block { pos: near.pos + IVec3::new(3, 0, -1), ..near });
    assert!((s.rovers.list[0].battery - left).abs() < 1.0);
}

/// Its rack is opened as a chest, keeps what is put in, and holds the rover down until it is empty; all of it goes through a save.
#[test]
fn a_rack_keeps_its_things() {
    let (mut s, l, mid) = floor(1);
    s.put_rover(0, under(mid));
    s.tick();
    let id = s.rovers.list[0].id;
    l[0].send(ToServer::Rover(Order::Open(id)));
    s.tick();
    let got = drain(&l[0]);
    assert!(got.iter().any(|m| matches!(m, ToClient::Opened { at: b, .. } if *b == rover::rack(id))));
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[2] = Some(Stack::new(ITEMS.named("iron plate").unwrap(), 9));
    s.chests.insert(key(rover::rack(id)), slots.clone());
    run(&mut s, 0.5);
    assert!(s.clients[0].chest.is_some(), "it stays open beside it");
    l[0].send(ToServer::Rover(Order::Take(id)));
    s.tick();
    assert!(s.rovers.list.len() == 1 && chat(&l[0]).contains("Empty its rack"));
    let path = std::env::temp_dir().join(format!("rover-{}.save", std::process::id()));
    s.rovers.list[0].battery = 777.0;
    let was = s.snapshot();
    was.write(&path).unwrap();
    let back = Server::from_save(Save::read(&path).unwrap(), channel().1);
    _ = std::fs::remove_file(&path);
    let r = &back.rovers.list[0];
    assert_eq!((r.id, r.battery, r.at), (id, 777.0, s.rovers.list[0].at));
    assert_eq!(back.chests.get(&key(rover::rack(id))), Some(&slots));
    assert_eq!(back.snapshot().rovers, was.rovers);
    assert!(was.held.piles.iter().all(|c| rover::of_rack(c.0).is_none()), "the rack is kept with its rover");
    // walked away from, it closes
    stand(&mut s, 0, Block { pos: mid.pos + IVec3::new(-15, 0, 0), ..mid });
    run(&mut s, 0.5);
    assert!(s.clients[0].chest.is_none());
}

/// A client names any cell it likes: only the rover's own is its rack, and no other does harm.
#[test]
fn a_forged_rack_is_no_rack() {
    let (mut s, l, mid) = floor(1);
    s.put_rover(0, under(mid));
    let rack = rover::rack(s.rovers.list[0].id);
    s.clients[0].slots[4] = Some(Stack::new(ITEMS.named("iron plate").unwrap(), 9));
    let up = IVec3::Y;
    for b in [Block { body: 60000, ..rack }, Block { face: 3, ..rack }, Block { pos: rack.pos + up, ..rack }, rover::rack(99)] {
        l[0].send(ToServer::Items { seq: 1, from: (Holder::Ape, 4), to: (Holder::Chest(b), 0), n: 1 });
        run(&mut s, 0.2);
        assert!(s.chests.is_empty() && s.clients[0].slots[4].is_some_and(|x| x.n == 9), "{b:?}");
    }
    l[0].send(ToServer::Items { seq: 1, from: (Holder::Ape, 4), to: (Holder::Chest(rack), 0), n: 1 });
    run(&mut s, 0.2);
    assert_eq!(s.chests.get(&key(rack)).and_then(|c| c[0]).map(|x| x.n), Some(1));
}

/// Run out at full speed in the sun it rolls out and crawls on, and its driver is never put back for it.
#[test]
fn an_empty_battery_does_not_jerk() {
    let (mut s, l, mid) = floor(1);
    s.put_rover(0, under(mid));
    let id = s.rovers.list[0].id;
    l[0].send(ToServer::Rover(Order::Ride(id)));
    run(&mut s, 0.6);
    s.rovers.list[0].battery = 12.0;
    let (from, put) = (s.rovers.list[0].at, s.rovers.list[0].put);
    let mut at = from;
    for _ in 0..200 {
        let empty = s.rovers.list[0].empty;
        at = drive(&mut s, &l[0], id, at, Stick { empty, left: 0.7, ..GO }, 0.05);
        let r = &mut s.rovers.list[0];
        // (the sun's trickle)
        r.battery += 0.2;
        assert_eq!(r.put, put, "put back at {}", at.pos.distance(from.pos));
    }
    assert!(s.rovers.list[0].empty && (1.5..3.0).contains(&at.speed()), "{} m/s", at.speed());
}

/// A charger with power fills it in its time and draws no more after; without one the sun does, slowly; at an empty battery it crawls.
#[test]
fn a_battery_fills() {
    let (mut s, l, mid) = floor(1);
    s.put_rover(0, under(mid));
    let cell = |x: i32, y: i32| Block { pos: mid.pos + IVec3::new(x, y, 0), ..mid };
    let edits: Vec<(Block, u16)> = [(cell(0, 3), BLOCKS.id(rover::CHARGER)), (cell(0, 4), BLOCKS.id("electric flywheel"))].into();
    edits.iter().for_each(|e| s.world.set_block(e.0, e.1));
    s.note_power(&edits);
    s.note_rovers(&edits);
    s.rovers.list[0].battery = 0.0;
    run(&mut s, 3.0);
    let dead = s.rovers.list[0].battery;
    assert!(dead < 60.0 && !s.rovers.list[0].plugged, "no power, no charge: {dead}");
    s.restore_charges(&[(cell(0, 4), 9.0e6)]);
    run(&mut s, 10.0);
    let (got, want) = (s.rovers.list[0].battery, rover::RANGE / rover::CHARGE_S * 10.0);
    assert!((0.7 * want..1.2 * want).contains(&got), "{got} m in 10 s");
    assert!(s.charges_rover(cell(0, 3)));
    s.rovers.list[0].battery = rover::RANGE;
    run(&mut s, 2.0);
    assert!(!s.charges_rover(cell(0, 3)), "a full one draws nothing");
    // empty, its driver's word is held to a crawl
    s.world.set_block(cell(0, 3), engine::blocks::AIR);
    s.note_rovers(&[(cell(0, 3), engine::blocks::AIR)]);
    let id = s.rovers.list[0].id;
    l[0].send(ToServer::Rover(Order::Ride(id)));
    run(&mut s, 1.0);
    s.rovers.list[0].battery = 0.0;
    run(&mut s, 1.2);
    s.rovers.list[0].battery = 0.0;
    let from = s.rovers.list[0].at;
    let slow = drive(&mut s, &l[0], id, from, Stick { empty: true, ..GO }, 2.0);
    assert!(s.rovers.list[0].at.pos.distance(slow.pos) < 0.3 && slow.pos.distance(from.pos) > 2.0, "{}", slow.pos.distance(from.pos));
}

/// Nobody holds it on a slope or in the air: put over a hole it falls, and rests.
#[test]
fn it_falls_and_rests() {
    let (mut s, _l, mid) = floor(1);
    s.put_rover(0, under(mid));
    let up = phys::up(&s.world, s.rovers.list[0].at.pos);
    s.rovers.list[0].at.pos += up * 4.0;
    run(&mut s, 4.0);
    let b = s.world.block_at(s.rovers.list[0].at.pos + s.rovers.list[0].at.up * 0.3);
    assert!(b.pos.z == mid.pos.z && s.rovers.list[0].still >= 20, "{:?}", b.pos - mid.pos);
}

/// In a ship's cabin as it lifts off it goes along on the floor, nobody drives it there, and it stands in the cabin again after.
#[test]
fn a_rover_goes_along_in_a_ship() {
    let (mut s, l) = server_with(2);
    let helm = ships::built(&mut s);
    let floor = Block { pos: helm.pos + IVec3::new(-2, 0, 0), ..helm };
    let mid = s.world.block_centre(floor);
    let at = Drive::at(&s.world, mid - phys::up(&s.world, mid) * 0.49, s.world.block_centre(Block { pos: floor.pos + IVec3::Y, ..floor }) - mid);
    let used = Stack { payload: 100, ..Stack::new(item(), 1) };
    s.clients[1].slots[0] = Some(used);
    // (set in by hand: the test's cabin is smaller than a player would take one in)
    s.load_rovers(&[crate::rovers::RoverFile { id: 5, at, battery: 500.0, lamp: false, aboard: None, rack: vec![] }], &[]);
    l[0].send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1);
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, engine::liftoff::FIRST_S as f64 + 6.0);
    let r = &s.rovers.list[0];
    assert!(r.aboard.is_some() && r.at.pos.distance(s.clients[0].phys.pos) < 3.5, "{} m from its pilot", r.at.pos.distance(s.clients[0].phys.pos));
    let told = seen(&l[1]);
    assert!(told.last().is_some_and(|t| t.aboard.is_some()));
    l[1].send(ToServer::Rover(Order::Ride(5)));
    s.tick();
    assert!(s.rovers.list[0].seats == [None; 2]);
    let kept = s.snapshot().rovers;
    assert!(kept[0].aboard.is_some());
    l[0].send(ToServer::Input(Input { down: true, ..Default::default() }));
    let mut t = 0.0;
    while !s.ships.is_empty() && t < 180.0 {
        run(&mut s, 1.0);
        t += 1.0;
    }
    run(&mut s, 2.0);
    let r = &s.rovers.list[0];
    let on = s.world.block_at(r.at.pos - r.at.up * 0.5);
    assert!(s.ships.is_empty() && r.aboard.is_none());
    assert_eq!(s.world.block(on), BLOCKS.id("ship hull"), "on the cabin's floor");
}

/// What the rovers cost a tick (run with `--ignored --nocapture --release`).
#[test]
#[ignore = "a measurement"]
fn cost_of_rovers() {
    let (mut s, l, mid) = floor(1);
    let base = Drive::at(&s.world, s.world.block_centre(mid), s.clients[0].phys.fwd);
    let files: Vec<_> = (0..64).map(|k| rover_file(k + 1, Drive { pos: s.world.block_centre(Block { pos: mid.pos + IVec3::new(k as i32 % 8 * 4 - 16, k as i32 / 8 * 4 - 16, 0), ..mid }), ..base })).collect();
    s.load_rovers(&files, &[]);
    let mut time = |name: &str, s: &mut Server| {
        let t = std::time::Instant::now();
        for _ in 0..200 {
            s.rovers();
        }
        println!("{name}: {:.1} us a tick for 64", t.elapsed().as_secs_f64() * 5e3);
    };
    time("rolling out", &mut s);
    time("at rest", &mut s);
    let mut at = base;
    let t = std::time::Instant::now();
    for _ in 0..6000 {
        rover::step(&s.world, &mut at, Stick { left: 1.0, ..GO }, 1.0 / 60.0);
    }
    println!("a driver's step: {:.1} us", t.elapsed().as_secs_f64() * 1e6 / 6000.0);
    drop(l);
}

/// With a block put over its middle its driver still gets out from under it, by the server's word too.
#[test]
fn a_rover_gets_out_from_under_a_block() {
    let (mut s, l, mid) = floor(1);
    assert!(s.put_rover(0, under(mid)));
    let id = s.rovers.list[0].id;
    l[0].send(ToServer::Rover(Order::Ride(id)));
    run(&mut s, 0.5);
    let r = s.rovers.list[0].at;
    let over = s.world.block_at(r.pos + phys::up(&s.world, r.pos) * 1.5);
    s.world.set_block(over, BLOCKS.id("stone"));
    let put = s.rovers.list[0].put;
    let at = drive(&mut s, &l[0], id, r, GO, 1.0);
    let r2 = s.rovers.list[0].at;
    assert!(s.rovers.list[0].put == put && r2.pos.distance(at.pos) < 0.01 && r2.pos.distance(r.pos) > 0.7, "{:.2} m", r2.pos.distance(r.pos));
}

/// A driver's word that it goes up through the air is not taken, however it is told: steadily, slowly, faster and faster, or along a wall.
#[test]
fn a_rover_does_not_fly() {
    for (first, more, wall) in [(0.06, 0.0, false), (0.06, 0.05, false), (0.04, 0.0, false), (0.4, 0.0, true), (0.39, -0.004, false)] {
        let (mut s, l, mid) = floor(1);
        assert!(s.put_rover(0, under(mid)));
        let id = s.rovers.list[0].id;
        l[0].send(ToServer::Rover(Order::Ride(id)));
        s.tick();
        let up = phys::up(&s.world, s.rovers.list[0].at.pos);
        let from = s.rovers.list[0].at.pos;
        let ahead = s.rovers.list[0].at.fwd;
        if wall {
            for (a, h) in (-3..=3).flat_map(|a| (0..40).map(move |h| (a, h))) {
                let at = from + ahead * 3.2 + ahead.cross(up) * a as f64 + up * (h as f64 + 0.5);
                let b = s.world.block_at(at);
                s.world.set_block(b, BLOCKS.id("stone"));
            }
        }
        let (mut climb, mut top) = (first, 0.0f64);
        for _ in 0..200 {
            let r = s.rovers.list[0].at;
            let at = Drive { pos: r.pos + r.fwd * if wall { (1.2 - (r.pos - from).dot(ahead)).clamp(0.0, 0.3) } else { 0.3 } + up * climb, vel: r.fwd * 15.0 + up * 100.0, on: false, ..r };
            climb += more;
            l[0].send(ToServer::Rover(Order::Drive { id, at, lamp: false, up: false }));
            s.tick();
            top = top.max((s.rovers.list[0].at.pos - from).dot(up));
        }
        assert!(top < 4.5, "it got {top:.1} m up, {first} m a tick, wall {wall}");
    }
}

fn rover_file(id: u32, at: Drive) -> crate::rovers::RoverFile {
    crate::rovers::RoverFile { id, at, battery: 5000.0, lamp: false, aboard: None, rack: vec![] }
}

/// A geyser throws a rover, driven or not, and its driver's word is taken all the way up and down again.
#[test]
fn a_geyser_throws_a_rover() {
    let (mut s, l, mid) = floor(1);
    assert!(s.put_rover(0, under(mid)));
    let (id, at) = (s.rovers.list[0].id, s.rovers.list[0].at);
    let r = at.pos - s.world.bodies[0].centre;
    let mouth = r.normalize();
    let jet = engine::geysers::Jet { mouth, foot: r.length(), wind: mouth.any_orthonormal_vector(), lean: 0.06, wide: 6.5, flare: 0.12, high: 160.0, speed: 30.0, period: 75.0, blow: 20.0, phase: -s.world.time };
    // (a worker may still read the ground)
    let blow = |s: &mut Server, jet| {
        while std::sync::Arc::strong_count(&s.world.bodies) > 1 || std::sync::Arc::strong_count(&s.world.bodies[0]) > 1 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        s.world.body_mut(0).jets = [jet].into();
    };
    blow(&mut s, jet);
    let high = |s: &Server| jet.place(s.rovers.list[0].at.pos - s.world.bodies[0].centre).1;
    let mut top = 0.0f64;
    for _ in 0..24 {
        run(&mut s, 0.5);
        top = top.max(high(&s));
    }
    assert!(top > 15.0, "nobody in it: {top:.0} m");
    // off its middle too, in the pull of a small world as well as here
    let aside = r.normalize().any_orthonormal_vector();
    s.rovers.list[0].at = at;
    let phase = -s.world.time;
    blow(&mut s, engine::geysers::Jet { mouth: (r + aside * 3.5).normalize(), phase, ..jet });
    (s.rovers.list[0].still, top) = (0, 0.0);
    for _ in 0..24 {
        run(&mut s, 0.5);
        top = top.max(high(&s));
    }
    assert!(top > 2.0, "off its middle: {top:.0} m");
    // with a driver at the wheel, whose client steps it alike
    s.rovers.list[0].at = at;
    let phase = -s.world.time - 1.0;
    blow(&mut s, engine::geysers::Jet { phase, ..jet });
    let feet = s.world.block_centre(Block { pos: mid.pos + IVec3::new(0, 2, 0), ..mid });
    s.clients[0].phys.pos = feet;
    l[0].send(ToServer::Rover(Order::Ride(id)));
    s.tick();
    assert_eq!(s.rovers.list[0].seats[0], Some(s.clients[0].player.id));
    let (mut there, mut top) = (s.rovers.list[0].at, 0.0f64);
    let put = s.rovers.list[0].put;
    for _ in 0..50 {
        there = drive(&mut s, &l[0], id, there, Stick::default(), 0.5);
        top = top.max(high(&s));
    }
    assert!(top > 15.0 && s.rovers.list[0].put == put, "driven: {top:.0} m, put back {} times", s.rovers.list[0].put.wrapping_sub(put));
    assert!(s.rovers.list[0].at.pos.distance(there.pos) < 0.1);
}

/// Two on one spot drift apart, softly; one walks past another who stands in the way; and nobody is pushed off an edge.
#[test]
fn players_shoulder_each_other_aside() {
    let (mut s, l, at) = floor(2);
    ready(&mut s);
    let spot = |x: i32, y: i32| Block { pos: at.pos + IVec3::new(x, y, 0), ..at };
    (0..2).for_each(|i| stand(&mut s, i, spot(0, 0)));
    run(&mut s, 1.0);
    let apart = |s: &Server| s.clients[0].phys.pos.distance(s.clients[1].phys.pos);
    assert!((0.5..0.75).contains(&apart(&s)), "{} m", apart(&s));
    // (through the other, straight on)
    stand(&mut s, 0, spot(-3, 0));
    stand(&mut s, 1, spot(0, 0));
    let (from, way) = (s.clients[0].phys.pos, s.clients[0].phys.fwd);
    l[0].send(ToServer::Input(Input { mv: [1.0, 0.0], fwd: way.as_vec3().to_array(), ..Default::default() }));
    run(&mut s, 2.0);
    let went = (s.clients[0].phys.pos - from).dot(way);
    assert!(went > 6.0, "held up: {went} m");
    l[0].send(ToServer::Input(Input::default()));
    // (at the floor's edge)
    stand(&mut s, 0, spot(20, 0));
    stand(&mut s, 1, spot(20, 0));
    let out = way * 0.4;
    s.clients[1].phys.pos += out;
    s.clients[0].phys.pos += out - way * 0.2;
    run(&mut s, 2.0);
    assert!((0..2).all(|i| s.clients[i].phys.on_ground && phys::blocked(&s.world, s.clients[i].phys.pos - phys::up(&s.world, s.clients[i].phys.pos) * 0.2)), "one fell off");
}

/// A rover that stands is solid to who walks into it, one that drives throws who is in its way and does not hurt them, and another rover stops it.
#[test]
fn a_rover_is_solid_and_throws_who_is_in_its_way() {
    let (mut s, l, at) = floor(3);
    ready(&mut s);
    let spot = |x: i32, y: i32| Block { pos: at.pos + IVec3::new(x, y, 0), ..at };
    let ahead = (s.world.block_centre(spot(1, 0)) - s.world.block_centre(spot(0, 0))).normalize();
    let feet = |s: &Server, b: Block| s.world.block_centre(b) - phys::up(&s.world, s.world.block_centre(b)) * 0.49;
    let mut add = |s: &mut Server, x: i32, y: i32| {
        let (id, p) = (s.rovers.list.len() as u32 + 1, feet(s, spot(x, y)));
        s.rovers.list.push(crate::rovers::Rover::new(id, 0, Drive::at(&s.world, p, ahead), rover::RANGE));
        id
    };
    let (mine, parked) = (add(&mut s, -14, 0), add(&mut s, 12, 0));
    let walk = |fwd: DVec3| ToServer::Input(Input { mv: [1.0, 0.0], fwd: fwd.as_vec3().to_array(), ..Default::default() });
    stand(&mut s, 2, spot(8, 0));
    l[2].send(walk(ahead));
    run(&mut s, 3.0);
    let gap = (s.rovers.list[1].at.pos - s.clients[2].phys.pos).dot(ahead);
    assert!(gap > 1.6, "walked into it: {gap} m from its middle");
    l[2].send(ToServer::Input(Input::default()));
    stand(&mut s, 2, spot(-18, 10));
    // (ann drives at bob)
    stand(&mut s, 0, spot(-14, 2));
    stand(&mut s, 1, spot(-3, 0));
    l[0].send(ToServer::Rover(Order::Ride(mine)));
    s.tick();
    assert_eq!(s.rovers.list[0].seats[0], Some(s.clients[0].player.id));
    let (was, health) = (s.clients[1].phys.pos, s.clients[1].vitals.health);
    let (mut d, mut thrown, mut struck) = (s.rovers.list[0].at, 0f64, 0f64);
    for _ in 0..(6.0 * TICK_HZ) as usize {
        for _ in 0..3 {
            let before = d;
            rover::step(&s.world, &mut d, Stick { go: 1.0, ..Default::default() }, 1.0 / (3.0 * TICK_HZ));
            struck = struck.max(engine::bump::halt(&s.world, mine, 0, &before, &mut d, 1.0 / (3.0 * TICK_HZ)));
        }
        l[0].send(ToServer::Rover(Order::Drive { id: mine, at: d, lamp: false, up: false }));
        s.tick();
        thrown = thrown.max((s.clients[1].phys.pos - was).length());
    }
    assert!(thrown > 1.0, "thrown {thrown} m");
    assert!(s.clients[1].vitals.health == health && s.clients[1].vitals.dead.is_none(), "not hurt by a friend");
    let gap = (s.rovers.list[1].at.pos - s.rovers.list[0].at.pos).dot(ahead);
    assert!((2.7..4.0).contains(&gap) && struck > 3.0, "stopped {gap} m from it, struck at {struck} m/s");
}

/// An animal gives way to who walks at it, and one a rover drives into is thrown and hurt, or dies and leaves its meat.
#[test]
fn a_rover_runs_down_an_animal() {
    let (mut s, l, at) = floor(1);
    ready(&mut s);
    let spot = |x: i32, y: i32| Block { pos: at.pos + IVec3::new(x, y, 0), ..at };
    let ahead = (s.world.block_centre(spot(1, 0)) - s.world.block_centre(spot(0, 0))).normalize();
    let p = s.world.block_centre(spot(0, 0));
    let up = phys::up(&s.world, p);
    let d = (p - s.world.bodies[0].centre).normalize();
    let id = s.herds.add(&s.world, "bison", d, ahead, s.herds.clock).expect("a bison");
    let put = |s: &mut Server, at: DVec3| {
        let a = s.herds.sites.values_mut().flat_map(|h| h.animals.iter_mut()).find(|a| a.id == id).unwrap();
        (a.p.pos, a.p.vel) = (at, DVec3::ZERO);
    };
    put(&mut s, p - up * 0.49);
    stand(&mut s, 0, spot(0, 0));
    run(&mut s, 0.5);
    let far = s.herds.find(id).unwrap().p.pos.distance(s.clients[0].phys.pos);
    assert!(far > 0.4, "stands in the bison: {far} m");
    stand(&mut s, 0, spot(-10, 5));
    let mut r = crate::rovers::Rover::new(1, 0, Drive::at(&s.world, s.world.block_centre(spot(-2, 0)) - up * 0.49, ahead), rover::RANGE);
    (r.at.vel, r.seats[0]) = (ahead * 12.0, Some(s.clients[0].player.id));
    s.rovers.list.push(r);
    (s.clients[0].rides, s.clients[0].seat) = (true, Some((DVec3::ZERO, DVec3::INFINITY)));
    put(&mut s, p - up * 0.49 - ahead * 0.4);
    drain(&l[0]);
    s.note_bumps();
    s.rovers();
    assert_eq!(s.herds.wounds.get(&id).map(|w| w.taken), Some(4), "hurt once");
    s.rovers();
    assert_eq!(s.herds.wounds.get(&id).map(|w| w.taken), Some(4), "and not again at once");
    let v = s.herds.find(id).unwrap().p.vel;
    assert!(v.dot(ahead) > 2.0, "thrown ahead: {v}");
}

/// Each player's game has loaded and runs: from then on they bump into each other.
fn ready(s: &mut Server) {
    s.clients.iter_mut().for_each(|c| (c.falls_told, c.input) = (true, Some(Input::default())));
}

/// A craft that comes down on another slides off it and stands on the ground, and an empty one that rolls stops at one parked in its way.
#[test]
fn a_rover_neither_hangs_on_another_nor_rolls_through_it() {
    let (mut s, _l, at) = floor(1);
    ready(&mut s);
    let spot = |x: i32, y: i32| Block { pos: at.pos + IVec3::new(x, y, 0), ..at };
    let ahead = (s.world.block_centre(spot(1, 0)) - s.world.block_centre(spot(0, 0))).normalize();
    let foot = |s: &Server, b: Block| s.world.block_centre(b) - phys::up(&s.world, s.world.block_centre(b)) * 0.49;
    let up = phys::up(&s.world, foot(&s, spot(0, 0)));
    let mut add = |s: &mut Server, p: DVec3, vel: DVec3| {
        let mut r = crate::rovers::Rover::new(s.rovers.list.len() as u32 + 1, 0, Drive::at(&s.world, p, ahead), rover::RANGE);
        r.at.vel = vel;
        s.rovers.list.push(r);
    };
    let (a, b, c) = (foot(&s, spot(8, 0)), foot(&s, spot(8, 0)) + up * 3.0 + ahead * 0.4, foot(&s, spot(-6, 0)));
    add(&mut s, a, DVec3::ZERO);
    add(&mut s, b, DVec3::ZERO);
    add(&mut s, c, DVec3::ZERO);
    let d = foot(&s, spot(-11, 0));
    add(&mut s, d, ahead * 12.0);
    run(&mut s, 5.0);
    let p: Vec<DVec3> = s.rovers.list.iter().map(|r| r.at.pos).collect();
    assert!((p[1] - a).dot(up).abs() < 0.3, "hangs {} m up", (p[1] - a).dot(up));
    assert!(p[1].distance(p[0]) > 1.7, "in each other: {} m", p[1].distance(p[0]));
    let gap = (p[2] - p[3]).dot(ahead);
    assert!((2.5..4.5).contains(&gap), "{gap} m from the parked one");
}

/// A shove is no wall: who glides past a friend at speed is not hurt. And the client's own step agrees with the server's.
#[test]
fn a_shove_at_speed_hurts_nobody() {
    let (mut s, _l, at) = floor(2);
    ready(&mut s);
    let spot = |x: i32, y: i32| Block { pos: at.pos + IVec3::new(x, y, 0), ..at };
    let up = phys::up(&s.world, s.world.block_centre(at));
    stand(&mut s, 0, spot(0, 0));
    stand(&mut s, 1, spot(0, 0));
    let way = s.clients[0].phys.fwd;
    // (falling fast through one who hangs in the air)
    for (i, vel) in [(0, way * 40.0 - up * 2.0), (1, DVec3::ZERO)] {
        let c = &mut s.clients[i];
        c.phys.pos += up * 6.0 + if i == 0 { -way * 1.5 } else { DVec3::ZERO };
        (c.phys.vel, c.was) = (vel, vel);
    }
    let health = s.clients[0].vitals.health;
    s.tick();
    s.tick();
    assert_eq!(s.clients[0].vitals.health, health, "{:?}", s.clients[0].vitals.dead);
}
