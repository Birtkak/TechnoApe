//! The sea under Europa's ice (`crate::europa`, `engine::depths`): hulls that give way, the turbine at a hot vent, dry rooms, holes that close and the way
//! up a craft melts.
use super::*;
use engine::rover::{Drive, Seen, Stick, KINDS};
use engine::world::{Cave, GENERATION};
use engine::{caves, depths, grotto, phys};
use glam::{DVec3, IVec3};

type L = Link<ToServer, ToClient>;

/// A server of the newest world with Europa's map alone, as large as by a 4 km Terra, one creative player in it, and her place in its bodies.
fn on_europa() -> (Server, L, usize) {
    let rows = engine::bodies::of(GENERATION);
    let at = rows.iter().position(|r| r.name == "Europa").unwrap();
    let list = rows.iter().enumerate().map(|(i, r)| { let n = engine::bodies::columns(i, 6144); (n, r.bake.as_ref().filter(|_| i == at).map(|b| b.get(1, n))) }).collect();
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::of(rows, list, 1, 0.0, GENERATION), 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    s.clients[0].creative = true;
    (s, c, at)
}

/// The cells just over the floors of her caves of `shape`, the highest first.
fn floors(s: &Server, at: usize, shape: caves::Shape) -> Vec<Block> {
    let mut all: Vec<&Cave> = s.world.bodies[at].caves.iter().filter(|c| caves::CAVES.kinds.get(c.kind as usize).is_some_and(|k| k.shape == shape)).collect();
    all.sort_by(|a, b| b.at.z.total_cmp(&a.at.z));
    all.into_iter().map(|c| Block { body: at as u16, face: c.face, pos: IVec3::new(c.at.x as i32, c.at.y as i32, c.at.z as i32) }).collect()
}

/// Player 0 kept at `p`, `secs` long.
fn stay(s: &mut Server, p: DVec3, secs: f64) {
    for _ in 0..(secs * TICK_HZ) as usize {
        s.clients[0].phys.pos = p;
        s.tick();
    }
}

/// Craft of kind `k` in the water at `p` with player 0 at its wheel.
fn craft(s: &mut Server, k: usize, p: DVec3) -> u32 {
    let id = 40 + k as u32;
    let at = depths::put(&s.world, p, DVec3::X).expect("room for it");
    s.rovers.list.push(crate::rovers::Rover::new(id, k as u8, at, KINDS[k].range));
    let me = s.clients[0].player.id;
    let r = s.rovers.list.last_mut().unwrap();
    r.seats[0] = Some(me);
    s.clients[0].rides = true;
    let k = s.rovers.list.len() - 1;
    s.rovers.list[k].heard = s.tick;
    s.seat_rover(k);
    id
}

/// The driver's client for `secs`; how the craft is at the end, None when it is gone.
fn drive(s: &mut Server, l: &L, id: u32, stick: Stick, secs: f64) -> Option<Seen> {
    let mut last = None;
    let mut at: Drive = s.rovers.list.iter().find(|r| r.id == id)?.at;
    for _ in 0..(secs * TICK_HZ) as usize {
        s.rovers.list.iter().find(|r| r.id == id)?;
        depths::step(&s.world, &mut at, stick, 1.0 / TICK_HZ);
        l.send(ToServer::Rover(engine::rover::Order::Drive { id, at, lamp: true, up: stick.rise > 0.0 }));
        s.tick();
        last = s.rovers.list.iter().find(|r| r.id == id).map(|r| r.seen());
    }
    last
}

/// A steel hull holds at 30 m and is crushed at 60 with who sits in it; one of nacre stays whole at the bottom.
#[test]
fn the_deep_crushes_a_hull_not_made_for_it() {
    let (mut s, l, at) = on_europa();
    let deep = *floors(&s, at, caves::Shape::Abyss).last().unwrap();
    let p = s.world.block_centre(deep);
    assert!(depths::at(&s.world, p).unwrap() > 60.0);
    let nacre = craft(&mut s, 3, p);
    s.clients[0].creative = false;
    let seen = drive(&mut s, &l, nacre, Stick::default(), 12.0).expect("whole");
    assert_eq!((seen.strain, s.clients[0].vitals.dead.is_some()), (0, false), "nacre holds");
    s.rovers.list.clear();
    s.clients[0].seat = None;
    let steel = craft(&mut s, 1, p);
    assert!(drive(&mut s, &l, steel, Stick::default(), 12.0).is_none(), "crushed");
    let why = s.clients[0].vitals.dead.clone().expect("who sat in it");
    assert!(why.contains("crushed"), "{why}");
}

/// Beside a hot vent a turbine makes its full power, two share it, one farther off makes none.
#[test]
fn a_turbine_runs_by_a_hot_vent() {
    let (mut s, _l, at) = on_europa();
    let halls = floors(&s, at, caves::Shape::Under);
    let vents: Vec<Block> = halls.iter().filter_map(|h| {
        let (x, y) = (h.pos.x.div_euclid(engine::world::CS), h.pos.y.div_euclid(engine::world::CS));
        grotto::vent_of(&s.world, at, h.face, x, y).map(|pos| Block { pos, ..*h })
    }).collect();
    println!("{} of {} halls' footprints hold a hot vent", vents.len(), halls.len());
    assert!(vents.len() * 5 > halls.len(), "vents are no rare thing");
    let v = vents[0];
    let m = BLOCKS.id("vent turbine");
    let by = |x: i32, z: i32| Block { pos: v.pos + IVec3::new(x, 0, z), ..v };
    for b in [by(1, 0), by(5, 0), by(-2, 1)] {
        s.world.set_block(b, m);
        s.note_power(&[(b, m)]);
        let want = if b == by(5, 0) { 0.0 } else if b == by(1, 0) { 1.0 } else { 0.5 };
        assert_eq!(s.vent_share(b), want, "{:?}", b.pos - v.pos);
        assert_eq!(s.stands_still(b).map(|w| w.0), (want == 0.0).then_some(engine::factory::Why::NoVent), "it says what it needs");
    }
}

/// The rooms an air unit keeps are pumped dry and stay so; the sea round them stays.
#[test]
fn a_room_in_the_sea_is_pumped_dry() {
    let (mut s, _l, at) = on_europa();
    let hall = *floors(&s, at, caves::Shape::Under).iter().find(|h| {
        let free = |x: i32, y: i32, z: i32| !BLOCKS.solid(s.world.block(Block { pos: h.pos + IVec3::new(x, y, z), ..**h }));
        (-4..=4).all(|x| (-4..=4).all(|y| (1..=6).all(|z| free(x, y, z))))
    }).expect("a wide hall");
    let on = |x: i32, y: i32, z: i32| Block { pos: hall.pos + IVec3::new(x, y, z), ..hall };
    let steel = BLOCKS.id("steel");
    let (mut walls, mut room) = (Vec::new(), std::collections::HashSet::new());
    for x in -3i32..=3 {
        for y in -3i32..=3 {
            for z in 1..=5 {
                if x.abs() == 3 || y.abs() == 3 || z == 1 || z == 5 { walls.push((on(x, y, z), steel)) } else { _ = room.insert(on(x, y, z)) }
            }
        }
    }
    for &(b, m) in &walls {
        s.world.set_block(b, m);
    }
    for &(b, _) in &walls {
        s.world.regap(b);
    }
    let wet = |s: &Server, b: Block| s.world.fluid_surface(s.world.block_centre(b)).is_some();
    let beside = s.world.block_centre(on(4, 0, 3));
    stay(&mut s, beside, 0.5);
    let before = room.iter().filter(|b| wet(&s, **b)).count();
    assert!(before * 2 > room.len(), "{before} of {} wet", room.len());
    for _ in 0..30 * TICK_HZ as usize {
        s.clients[0].phys.pos = s.world.block_centre(on(4, 0, 3));
        s.tick();
        s.rooms.insert(key(on(0, 0, 2)), room.clone());
        s.dry_rooms();
    }
    assert_eq!(room.iter().filter(|b| wet(&s, **b)).count(), 0, "dry");
    assert!(wet(&s, on(4, 0, 3)) && wet(&s, on(0, 4, 2)), "the sea is there still");
    assert!(depths::at(&s.world, s.world.block_centre(on(0, 0, 3))).is_none(), "no pressure in it");
}

/// In a hard icequake a hole dug through the ice grows shut, a lined one stays; a weak one does nothing.
#[test]
fn an_icequake_closes_a_hole_nobody_lined() {
    let (mut s, _l, at) = on_europa();
    let body = s.world.bodies[at].clone();
    let row = engine::quakes::row("Europa").unwrap();
    let seed = body.map().unwrap().seed as u64;
    let halls = floors(&s, at, caves::Shape::Under);
    let felt = |h: &Block, k: u64| {
        let q = row.quake(seed, k, body.faults());
        let far = body.dir(h.face as usize, h.pos.x as f64, h.pos.y as f64).dot(q.dir).clamp(-1.0, 1.0).acos() * body.radius;
        row.felt(&q, far, q.start + 3.0)
    };
    let (hall, k) = (0..400).flat_map(|k| halls.iter().step_by(9).map(move |h| (*h, k))).find(|(h, k)| felt(h, *k) > 0.25).expect("a hard one");
    let level = body.sea_under().unwrap();
    let top = body.first_air(body.col_height(hall.face, hall.pos.x, hall.pos.y));
    let steel = BLOCKS.id("steel");
    let hole = |x0: i32| -> Vec<Block> {
        let z0 = body.layer_of(level) as i32 + 1;
        (z0..top - 1).flat_map(|z| (0..9).map(move |n| IVec3::new(hall.pos.x + x0 + n % 3, hall.pos.y + n / 3, z))).map(|pos| Block { pos, ..hall }).collect()
    };
    let (bare, lined) = (hole(0), hole(8));
    for b in bare.iter().chain(&lined) {
        s.world.set_block(*b, AIR);
    }
    for z in lined.iter().map(|b| b.pos.z).collect::<std::collections::BTreeSet<_>>() {
        for x in -1..=3i32 {
            for y in -1..=3i32 {
                if x == -1 || y == -1 || x == 3 || y == 3 {
                    s.world.set_block(Block { pos: IVec3::new(hall.pos.x + 8 + x, hall.pos.y + y, z), ..hall }, steel);
                }
            }
        }
    }
    let open = |s: &Server, h: &[Block]| h.iter().filter(|b| s.world.block(**b) == AIR).count();
    let q = row.quake(seed, k, body.faults());
    let by = s.world.block_centre(Block { pos: hall.pos + IVec3::new(30, 0, 0), ..hall });
    s.set_clock(q.start - 5.0);
    stay(&mut s, by, 3.0);
    assert_eq!((open(&s, &bare), open(&s, &lined)), (bare.len(), lined.len()), "open before");
    s.set_clock(q.start);
    stay(&mut s, by, 30.0);
    println!("{} of {} blocks of the hole still open, {} m of ice", open(&s, &bare), bare.len(), bare.len() / 9);
    assert!(bare.len() >= 18 && open(&s, &bare) * 2 < bare.len(), "{} of {}", open(&s, &bare), bare.len());
    assert_eq!(open(&s, &lined), lined.len(), "the lined one");
}

/// A craft held up against the ice melts its way up in it, as far as the sea stands.
#[test]
fn a_craft_melts_its_way_up() {
    let (mut s, l, at) = on_europa();
    let level = s.world.bodies[at].sea_under().unwrap();
    let hall = floors(&s, at, caves::Shape::Under)[0];
    let p = s.world.block_centre(hall);
    let id = craft(&mut s, 1, p);
    let far = |s: &Server| level - (s.rovers.list[0].at.pos - s.world.bodies[at].centre).length();
    let roof = {
        drive(&mut s, &l, id, Stick { rise: 1.0, ..Default::default() }, 8.0);
        far(&s)
    };
    drive(&mut s, &l, id, Stick { rise: 1.0, ..Default::default() }, 25.0).expect("whole");
    println!("under the roof {roof:.1} m deep, after 25 s of melting {:.1} m", far(&s));
    assert!(far(&s) < roof - 1.0 && far(&s) > 1.0, "{roof} to {}", far(&s));
    assert!(phys::up(&s.world, s.rovers.list[0].at.pos).is_finite() && KINDS[1].hold.is_some());
}
