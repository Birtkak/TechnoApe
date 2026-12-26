//! What a long trip is spent with (`server::voyage`): seats and pods aboard, the ship's own time while its crew sleeps, what breaks and is
//! mended, the garden and the telescope.
use super::dangers::{chat, crossing, join, oxygen, run, L};
use super::*;
use engine::dangers::{Broken, Strain, DANGERS};
use engine::voyage::VOYAGE;
use glam::IVec3;

/// A cell of the ship's cabin by its step from the cockpit, as `ships::built` counts them.
fn cell(s: &Server, x: i32, y: i32, z: i32) -> IVec3 {
    let k = &s.ships[0];
    k.helm + IVec3::new(x, if k.flip { -y } else { y }, z)
}

fn set(s: &mut Server, at: IVec3, name: &str) {
    let id = s.ships[0].body;
    s.world.rigid.set_cells(id, &[(at, BLOCKS.id(name))]);
}

/// A sleeping pod with its foot in `at` and its head a step along y; the cell to use.
fn pod(s: &mut Server, at: IVec3) -> IVec3 {
    let flip = s.ships[0].flip;
    // (the grid's +j, whichever way the ship's cells run)
    let on = IVec3::new(0, if flip { -1 } else { 1 }, 0);
    set(s, at, "sleeping pod foot 1");
    set(s, at + on, "sleeping pod head 1");
    at
}

fn touch(s: &Server, l: &L, at: IVec3) {
    l.send(ToServer::Touch { id: s.ships[0].body, at: at.to_array() });
}

/// Up the way the client asks for it: from the helm by a use of the cockpit, out of a seat or pod by the key.
fn stand_up(s: &mut Server, l: &L) {
    let helm = s.ships[0].pilot.and_then(|p| s.clients.iter().find(|c| c.player.id == p)).is_some_and(|c| c.player.name == "ann");
    if helm {
        touch(s, l, s.ships[0].helm);
        return run(s, 0.4);
    }
    l.send(ToServer::Input(Input { down: true, ..Default::default() }));
    run(s, 0.2);
    l.send(ToServer::Input(Input::default()));
    run(s, 0.2);
}

/// Ann up from the helm, and both in pods.
fn both_lie(s: &mut Server, l: &[L]) -> [IVec3; 2] {
    let (a, b) = (cell(s, -1, 0, 0), cell(s, -2, 0, 0));
    let pods = [pod(s, a), pod(s, b)];
    stand_up(s, &l[0]);
    assert!(s.ships[0].pilot.is_none() && s.clients[0].seat.is_none(), "{:?}", chat(&l[0]));
    for k in 0..2 {
        touch(s, &l[k], pods[k]);
        run(s, 0.1);
    }
    pods
}

/// One in a pod waits for the other; with both in, the trip goes by quickly and the world's clock does not; before its end they are awake, and
/// each gets up beside the pod.
#[test]
fn a_crew_asleep_has_a_quick_trip() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 1200.0);
    let pods = [cell(&s, -1, 0, 0), cell(&s, -2, 0, 0)].map(|c| pod(&mut s, c));
    touch(&s, &l[1], pods[1]);
    run(&mut s, 3.0);
    let got = drain(&l[1]);
    assert!(got.iter().any(|m| matches!(m, ToClient::Berth(Some(b)) if b.lie.is_some())), "{got:?}");
    assert!(got.iter().any(|m| matches!(m, ToClient::Voyage { pods: [1, 2], pace, .. } if *pace == 1.0)), "{got:?}");
    assert_eq!(s.ships[0].trip.pace, 1.0, "ann is up");
    // the pod is bob's: ann gets the other
    stand_up(&mut s, &l[0]);
    touch(&s, &l[0], pods[1]);
    run(&mut s, 0.3);
    assert!(s.clients[0].berth.is_none() && chat(&l[0]).iter().any(|t| t.contains("Somebody is in it")));
    let (t0, gone0) = (s.world.time, s.ships[0].cross.unwrap().gone);
    touch(&s, &l[0], pods[0]);
    run(&mut s, 5.0);
    let gone = s.ships[0].cross.unwrap().gone;
    assert!(gone - gone0 > 100.0 && s.world.time - t0 < 6.0, "{} s of the trip in {} s", gone - gone0, s.world.time - t0);
    assert!(s.clients.iter().all(|c| c.aired && c.vitals.dead.is_none() && s.ships[0].riders.contains_key(&c.player.name)), "aboard and breathing");
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    for c in &s.clients {
        assert!(b.to_local(c.phys.pos).distance(c.berth.unwrap().at.as_dvec3() + 0.5) < 1.5, "carried along");
    }
    // up to the end, awake for it
    for _ in 0..60 {
        run(&mut s, 1.0);
        if s.ships[0].trip.pace == 1.0 {
            break;
        }
    }
    let c = s.ships[0].cross.expect("still on its way");
    assert!((20.0..=VOYAGE.pods.wake_s).contains(&(c.all - c.gone)), "woken {} s before the end", c.all - c.gone);
    let told = chat(&l[1]);
    assert!(told.iter().any(|t| t.contains("Everybody sleeps")) && told.iter().any(|t| t.contains("Good morning")), "{told:?}");
    stand_up(&mut s, &l[1]);
    let c = &s.clients[1];
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    assert!(c.berth.is_none() && c.seat.is_none() && c.aired, "up in the cabin: {:?} {:?} {} at {}, pods {pods:?}, cabin {:?}", c.berth, c.seat, c.aired, b.to_local(c.phys.pos), s.ships[0].cabin);
    assert!(drain(&l[1]).iter().any(|m| matches!(m, ToClient::Berth(None))));
}

/// What needs hands wakes them, and it goes on once that is mended; a robot aboard lets them sleep.
#[test]
fn trouble_wakes_a_crew_without_a_robot() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 4000.0);
    both_lie(&mut s, &l);
    run(&mut s, 1.0);
    assert!(s.ships[0].trip.pace > 5.0, "{:?}", chat(&l[0]));
    let n = Strain { at: 0.0, roll: 0.0, seed: 5 };
    s.breaks(0, &n, Some(Broken::Coolant));
    s.tick();
    assert_eq!(s.ships[0].trip.pace, 1.0);
    let at = IVec3::from_array(s.ships[0].hurts.faults[0].at);
    let told = chat(&l[0]);
    assert!(!s.ships[0].hurts.faults.is_empty() && told.iter().any(|t| t.contains("No sleep")), "{told:?}");
    // half the way in the same time
    let gone = |s: &Server| s.ships[0].cross.unwrap().gone;
    let g0 = gone(&s);
    run(&mut s, 4.0);
    assert!((gone(&s) - g0 - 4.0 * DANGERS.fault.slow).abs() < 0.01, "{}", gone(&s) - g0);
    // a robot in its station
    let to = cell(&s, -1, -1, 0);
    set(&mut s, to, "robot station");
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[0] = Some(Stack::new(engine::robots::item_of(engine::robots::Kind::Builder), 1));
    s.ships[0].chests.push((to, slots));
    run(&mut s, 1.0);
    assert!(s.ships[0].trip.pace > 3.0, "asleep again");
    run(&mut s, 8.0);
    assert!(s.ships[0].hurts.faults.is_empty(), "mended by itself, by the ship's own time: {at}");
}

/// By hand it takes many presses, with the part on you few; and one who sleeps can't.
#[test]
fn a_fault_is_mended_by_hand_and_quicker_with_the_part() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 4000.0);
    let f = &DANGERS.fault;
    let mend = |s: &mut Server| {
        let mut n = 0;
        while let Some(f) = s.ships[0].hurts.faults.first().copied() {
            touch(s, &l[1], IVec3::from_array(f.at));
            run(s, 0.25);
            n += 1;
            assert!(n < 40, "{:?}", chat(&l[1]));
        }
        n
    };
    s.breaks(0, &Strain { at: 0.0, roll: 0.0, seed: 9 }, Some(Broken::Coolant));
    assert_eq!(mend(&mut s), f.by_hand as usize);
    assert!(chat(&l[0]).iter().any(|t| t.contains("The leak is mended") && t.contains("bob")));
    s.breaks(0, &Strain { at: 0.0, roll: 0.0, seed: 9 }, Some(Broken::Short));
    s.clients[1].slots[3] = Some(Stack::new(Broken::Short.part_id(), 2));
    assert_eq!(mend(&mut s), f.with_part as usize);
    assert_eq!(s.clients[1].slots[3].map(|s| s.n), Some(1), "one part used");
    assert!(drain(&l[1]).iter().rev().any(|m| matches!(m, ToClient::Danger(None))));
}

/// A short circuit leaves two minutes of air; mended, the cabin fills again; a second life support takes over at once.
#[test]
fn a_short_circuit_stops_the_air_later() {
    let (mut s, l, _tx) = crossing(&["ann"], 4000.0);
    s.clients[0].creative = true;
    s.breaks(0, &Strain { at: 0.0, roll: 0.0, seed: 9 }, Some(Broken::Short));
    run(&mut s, 5.0);
    assert!(!s.ships[0].cabin.is_empty());
    s.ships[0].hurts.faults[0].age = DANGERS.fault.air_s;
    run(&mut s, 1.5);
    assert!(s.ships[0].cabin.is_empty() && chat(&l[0]).iter().any(|t| t.contains("wiring burnt out")));
    let to = cell(&s, -1, -1, 0);
    set(&mut s, to, "ship life support");
    let slots = s.ships[0].chests.iter().find(|c| crate::luna::has_oxygen(&c.1)).unwrap().1.clone();
    s.ships[0].chests.push((to, slots));
    run(&mut s, 1.5);
    assert!(!s.ships[0].cabin.is_empty() && oxygen(&s) > 0.0, "the other takes over");
    assert!(s.wakes(0).is_none(), "and lets them sleep");
}

/// Thrust to spare makes leaks rarer, never short circuits; nothing breaks for somebody who logged off, or with no cabin.
#[test]
fn a_ship_with_thrust_to_spare_has_fewer_leaks() {
    let (mut s, _l, _tx) = crossing(&["ann"], 4000.0);
    let kg = s.ships[0].craft.dry + s.ships[0].craft.tank;
    let half = Strain { at: 0.0, roll: DANGERS.fault.chance * 0.6, seed: 3 };
    s.ships[0].craft.thrust = kg * 9.81 * 2.0;
    s.breaks(0, &half, Some(Broken::Coolant));
    assert!(s.ships[0].hurts.faults.is_empty());
    s.ships[0].craft.thrust = kg * 9.81;
    s.breaks(0, &half, Some(Broken::Coolant));
    assert_eq!(s.ships[0].hurts.faults.len(), 1);
    // saved, and back as it was
    let mut back = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!(back.faults, s.faults_file());
    back.faults[0].1[0].at = [0, 0, 0];
    s.ships[0].hurts.faults.clear();
    s.load_faults(&back.faults);
    assert!(s.ships[0].hurts.faults.is_empty(), "no block there");
    s.ships[0].cabin.clear();
    s.breaks(0, &Strain { roll: 0.0, ..half }, None);
    assert!(s.ships[0].hurts.faults.is_empty());
}

/// Planted from the hand, grown by the ship's own time, picked and sown again.
#[test]
fn a_garden_grows_aboard() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 40_000.0);
    let bed = cell(&s, -1, -1, 0);
    set(&mut s, bed, "garden bed");
    let potato = ITEMS.named("potato").unwrap();
    s.clients[1].slots = vec![None; items::SLOTS];
    s.clients[1].slots[0] = Some(Stack::new(potato, 2));
    let grown = |s: &Server| s.world.rigid.get(s.ships[0].body).unwrap().cell(bed + IVec3::Z);
    let crop = ITEMS.get(potato).unwrap().crop.as_ref().unwrap();
    touch(&s, &l[1], bed);
    run(&mut s, 0.5);
    assert_eq!((grown(&s), s.clients[1].slots[0].unwrap().n), (crop.stages[0], 1));
    s.ships[0].trip.pace = 1.0;
    // (as many looks as three stages take, most of them)
    for _ in 0..400 {
        s.ships[0].trip.pace = 200.0;
        s.grow_aboard(0);
        s.tick();
    }
    assert_eq!(grown(&s), *crop.stages.last().unwrap());
    touch(&s, &l[1], bed);
    run(&mut s, 0.5);
    let n: u32 = items::count(&s.clients[1].slots, potato);
    assert!((2..=4).contains(&n) && grown(&s) == crop.stages[0], "{n} in the pack, one sown again");
}

/// Held on the world ahead, the telescope puts one of its ores after another on the map; held beside it, none.
#[test]
fn the_telescope_aboard_finds_ores_ahead() {
    let (mut s, l, _tx) = crossing(&["ann"], 4000.0);
    let at = cell(&s, -1, -1, 1);
    set(&mut s, at, "star telescope");
    s.ships[0].cross.as_mut().unwrap().gone = 3000.0;
    stand_up(&mut s, &l[0]);
    // (the noise's Luna has no ores: three big bodies, and a small one not to be made out yet, under where the ship comes from)
    let big = engine::ore::MINERALS.kinds.iter().position(|k| k.blocks as f64 >= VOYAGE.telescope.far_blocks).unwrap() as u16;
    let small = engine::ore::MINERALS.kinds.iter().position(|k| (k.blocks as f64) < 300.0).unwrap() as u16;
    let from = s.clients[0].phys.pos;
    let b = &s.world.bodies[1];
    let d = engine::telescope::ahead_hit(&s.world, from, (s.world.place(1, s.world.frame_at(from)).1 - from).normalize(), 1).unwrap();
    let ground = s.world.block_at(b.centre + d * b.height(d)).pos.z as f64;
    let (face, x, y) = b.locate(d);
    let ores = [(small, 0.0), (big, 12.0), (big, 60.0), (big, 120.0)].map(|(kind, off)| engine::ore::OreBody { kind, face: face as u8, at: DVec3::new(x + off, y, if engine::ore::MINERALS.kinds[kind as usize].shape.follows_ground() { 20.0 } else { ground - 20.0 }), a: 9.0, b: 9.0, h: 9.0, angle: 0.0 });
    s.world.body_mut(1).set_ores(ores.to_vec());
    s.world.ore_left = None;
    // the look that meets Luna's middle
    let aim = |s: &mut Server, off: f64| {
        let c = &s.clients[0];
        let up = phys::up(&s.world, c.phys.pos);
        let eye = c.phys.pos + up * phys::EYE;
        let to = (s.world.place(1, s.world.frame_at(eye)).1 - eye).normalize();
        let fwd = phys::tangent(to, up, c.phys.fwd);
        let i = Input { fwd: fwd.as_vec3().to_array(), pitch: (to.dot(up).asin() + off) as f32, ..Default::default() };
        l[0].send(ToServer::Input(i));
    };
    l[0].send(ToServer::Sight(Some((s.ships[0].body, at.to_array()))));
    aim(&mut s, 0.5);
    run(&mut s, VOYAGE.telescope.find_s + 1.0);
    assert!(s.findings.is_empty(), "beside her");
    for _ in 0..VOYAGE.telescope.find_s as usize * 2 + 2 {
        aim(&mut s, 0.0);
        run(&mut s, 1.0);
    }
    assert_eq!(s.findings.len(), 2, "{:?}", chat(&l[0]));
    assert!(s.findings.iter().all(|f| f.at.body == 1 && f.by == "star telescope" && !f.ores.is_empty()));
}

/// A pod walled in on every side, in a ship that has lost its air: who lies in it still gets up, over the pods to the nearest floor.
#[test]
fn a_pod_between_others_lets_go_without_air() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 4000.0);
    let pods = both_lie(&mut s, &l);
    run(&mut s, 0.5);
    // (what is open beside the first pod's foot is walled up: the floor left is beside its head)
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    let open: Vec<IVec3> = [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y].map(|d| pods[0] + d).into_iter().filter(|c| b.cell(*c) == AIR).collect();
    open.into_iter().for_each(|c| set(&mut s, c, "ship hull"));
    for c in s.ships[0].chests.iter_mut() {
        c.1.iter_mut().for_each(|x| *x = None);
    }
    run(&mut s, 1.5);
    assert!(s.ships[0].cabin.is_empty(), "no air");
    stand_up(&mut s, &l[0]);
    let c = &s.clients[0];
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    assert!(c.berth.is_none() && c.seat.is_none() && b.aboard(b.to_local(c.phys.pos)), "{:?} at {}: {:?}", c.berth, b.to_local(c.phys.pos), chat(&l[0]));
}

/// A bed out in the open takes no crop from the hand; one dug up in flight gives its crop to who dug it.
#[test]
fn a_garden_bed_keeps_no_crop_it_can_not_grow() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 40_000.0);
    let potato = ITEMS.named("potato").unwrap();
    s.clients[1].slots = vec![None; items::SLOTS];
    s.clients[1].slots[0] = Some(Stack::new(potato, 2));
    let top = {
        let k = &s.ships[0];
        let b = s.world.rigid.get(k.body).unwrap();
        // (the ship's topmost block that bob reaches)
        (0..b.cells.len() as i32).map(|n| IVec3::new(n % b.dims.x, n / b.dims.x % b.dims.y, n / (b.dims.x * b.dims.y))).filter(|c| c.z == b.dims.z - 1 && b.cell(*c) != AIR).min_by(|p, q| p.distance_squared(k.helm).cmp(&q.distance_squared(k.helm))).unwrap()
    };
    set(&mut s, top, "garden bed");
    assert!(s.garden(1, 0, top));
    assert_eq!(items::count(&s.clients[1].slots, potato), 2, "{:?}", chat(&l[1]));
    let bed = cell(&s, -1, -1, 0);
    set(&mut s, bed, "garden bed");
    run(&mut s, 0.5);
    touch(&s, &l[1], bed);
    run(&mut s, 0.5);
    assert_eq!(items::count(&s.clients[1].slots, potato), 1);
    let id = s.ships[0].body;
    for _ in 0..60 {
        if s.world.rigid.get(id).unwrap().cell(bed) == AIR {
            break;
        }
        l[1].send(ToServer::Body { seq: 0, id, at: bed.to_array(), material: AIR });
        run(&mut s, 0.1);
    }
    let b = s.world.rigid.get(id).unwrap();
    assert_eq!((b.cell(bed), b.cell(bed + IVec3::Z)), (AIR, AIR), "{:?}", chat(&l[1]));
    assert_eq!(items::count(&s.clients[1].slots, potato), 2);
}

/// What a ship's crew, faults and garden cost a tick (docs/perf-debt.md).
#[test]
#[ignore]
fn voyage_cost() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 40_000.0);
    let time = |s: &mut Server, what: &str| {
        let t = std::time::Instant::now();
        for _ in 0..200 {
            s.ships(&mut Vec::new());
        }
        println!("{what}: {:.3} ms a tick", t.elapsed().as_secs_f64() * 5.0);
    };
    time(&mut s, "awake");
    both_lie(&mut s, &l);
    run(&mut s, 0.5);
    time(&mut s, "in pods");
    s.breaks(0, &Strain { at: 0.0, roll: 0.0, seed: 9 }, Some(Broken::Short));
    time(&mut s, "in pods, a fault");
}

/// One taken out of a seat aboard (a teleport) stays out of it, also when another sits down in that same tick.
#[test]
fn who_is_moved_out_of_a_seat_as_another_sits_down_is_out() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 1200.0);
    let (chair, bed) = (cell(&s, -1, 1, 0), cell(&s, -2, 0, 0));
    set(&mut s, chair, "chair");
    let bed = pod(&mut s, bed);
    stand_up(&mut s, &l[0]);
    touch(&s, &l[0], chair);
    run(&mut s, 0.2);
    assert!(s.clients[0].berth.is_some(), "{:?}", chat(&l[0]));
    let away = s.clients[0].phys.pos + DVec3::splat(40.0);
    l[0].send(ToServer::Move { pos: away.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    touch(&s, &l[1], bed);
    s.tick();
    let c = &s.clients[0];
    assert!(c.berth.is_none() && c.seat.is_none(), "{:?} {:?}", c.berth, c.seat);
    assert!(s.clients[1].berth.is_some());
}

/// What lies loose aboard goes with the ship: all that one who died between two worlds carried, and what was dropped, on the cabin's floor, over a restart too.
#[test]
fn what_lies_in_a_ship_between_two_worlds_goes_along() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 1200.0);
    let iron = engine::items::ITEMS.named("iron ingot").unwrap();
    s.clients[0].slots.fill(None);
    s.clients[0].slots[0] = Some(engine::items::Stack::new(iron, 9));
    let away = |s: &Server| -> Vec<f64> {
        let ship = s.world.rigid.get(s.ships[0].body).unwrap();
        s.world.rigid.list.iter().filter(|b| b.loose.is_some_and(|x| x.stack.item == iron)).map(|b| {
            let at = ship.to_local(b.pos);
            let floor = ship.solid(IVec3::new(at.x.floor() as i32, at.y.floor() as i32, at.z.floor() as i32 - 1));
            if floor && at.z.fract() < 0.6 { at.distance(s.ships[0].helm.as_dvec3() + 0.5) } else { f64::INFINITY }
        }).collect()
    };
    s.clients[0].vitals.dead = Some("a test".into());
    run(&mut s, 0.2);
    l[0].send(ToServer::Respawn);
    run(&mut s, 2.0);
    assert!(s.world.nearest(s.clients[0].phys.pos) == 0 && s.world.altitude(s.clients[0].phys.pos) < 100.0, "awake at the start");
    assert!(matches!(away(&s)[..], [d] if d < 3.0), "{:?}", away(&s));
    run(&mut s, 30.0);
    assert!(matches!(away(&s)[..], [d] if d < 3.0), "half a minute on: {:?}", away(&s));
    assert!(!s.clients[0].marks.death.is_empty(), "still marked");
    let mut again = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    run(&mut again, 5.0);
    assert!(matches!(away(&again)[..], [d] if d < 3.0), "after a restart: {:?}", away(&again));
    // bob takes it up where it lies
    let at = s.world.rigid.list.iter().find(|b| b.loose.is_some_and(|x| x.stack.item == iron)).unwrap().pos;
    s.clients[1].phys.pos = at;
    s.pick_up();
    assert!(away(&s).is_empty() && s.clients[1].slots.iter().flatten().any(|t| t.item == iron && t.n == 9));
}

/// Aboard between two worlds, where no block is, a ping is on the ship's own cell and goes along with it; none on a cell with nothing in it, on no
/// ship there is, or on a ship far off.
#[test]
fn a_ping_aboard_is_on_the_ship() {
    use engine::net::PingAt;
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 1200.0);
    let (ship, helm) = (s.ships[0].body, s.ships[0].helm);
    assert!(!s.exists(s.world.block_at(s.clients[1].phys.pos)), "out where no block is");
    let ping = |s: &mut Server, at: PingAt| -> Vec<Option<PingAt>> {
        run(s, 0.6);
        l.iter().for_each(|l| drop(drain(l)));
        l[1].send(ToServer::Ping(at));
        run(s, 0.1);
        l.iter().map(|l| drain(l).into_iter().find_map(|m| if let ToClient::Ping { at, .. } = m { Some(at) } else { None })).collect()
    };
    let at = PingAt::Ship(ship, helm.to_array());
    assert_eq!(ping(&mut s, at), vec![Some(at); 2]);
    let air = cell(&s, -1, 0, 0);
    assert_eq!(s.world.rigid.get(ship).unwrap().cell(air), AIR);
    assert_eq!(ping(&mut s, PingAt::Ship(ship, air.to_array())), vec![None; 2], "nothing is there");
    assert_eq!(ping(&mut s, PingAt::Ship(ship, [i32::MAX, -1, i32::MIN])), vec![None; 2], "outside it");
    assert_eq!(ping(&mut s, PingAt::Ship(u32::MAX, helm.to_array())), vec![None; 2], "no such ship");
    let far = s.clients[1].phys.pos + DVec3::X * 2000.0;
    let other = s.world.rigid.spawn(IVec3::ONE, vec![BLOCKS.id("stone")], far, glam::DQuat::IDENTITY, false);
    assert_eq!(ping(&mut s, PingAt::Ship(other, [0; 3])), vec![None; 2], "too far to see");
}

/// `/goto <friend>` in creative: beside them, aboard the ship they sit in and gone along with it; not in survival, not to a dead one or to oneself.
#[test]
fn going_to_a_friend_leads_aboard_their_ship() {
    let (mut s, l, tx) = crossing(&["ann", "bob"], 1200.0);
    let cy = join(&mut s, &tx, "cy lee");
    let ship = |s: &Server| s.world.rigid.get(s.ships[0].body).unwrap().pos;
    let far = |s: &Server, k: usize| s.clients[k].phys.pos.distance(ship(s));
    let say = |s: &mut Server, l: &L, t: &str| {
        drain(l);
        l.send(ToServer::Chat(t.into()));
        s.tick();
        chat(l).join(" ")
    };
    assert!(far(&s, 2) > 100.0);
    let told = say(&mut s, &cy, "/goto ann");
    assert!(told.contains("creative") && far(&s, 2) > 100.0, "{told}");
    say(&mut s, &cy, "/playmode creative");
    // (ann sits at the helm)
    let told = say(&mut s, &cy, "/goto Ann");
    assert!(told.contains("gone to ann"), "{told}");
    run(&mut s, 5.0);
    assert!(s.ships[0].riders.contains_key("cy lee") && s.clients[2].seat.is_none() && far(&s, 2) < 10.0, "{} m off", far(&s, 2));
    assert!(!phys::blocked(&s.world, s.clients[2].phys.pos), "in a wall");
    assert!(s.ships[0].pilot == Some(s.clients[0].player.id), "ann keeps the helm");
    assert!(say(&mut s, &cy, "/goto cy lee").contains("that is you"));
    // (to one who stands, a name with a space in it)
    say(&mut s, &l[1], "/playmode creative");
    assert!(say(&mut s, &l[1], "/goto CY lee").contains("gone to cy lee"));
    let apart = s.clients[1].phys.pos - s.clients[2].phys.pos;
    assert!((0.7..2.0).contains(&apart.length()), "beside them, not in their face: {apart}");
    assert!(s.clients[1].phys.fwd.dot(-apart.normalize()) > 0.8, "looking at them");
    assert!(!phys::blocked(&s.world, s.clients[1].phys.pos) && s.world.rigid.deck(s.clients[1].phys.pos).is_some(), "aboard too");
    // (to one in a jump, on the roof as well: aboard too, or the ship goes on without them)
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    let d = b.dims;
    let jumps: Vec<IVec3> = (0..d.x * d.y * (d.z + 1)).map(|k| IVec3::new(k % d.x, k / d.x % d.y, k / (d.x * d.y))).filter(|c| b.aboard(c.as_dvec3() + DVec3::new(0.5, 0.5, 0.9))).collect();
    let mut tried = 0;
    for c in jumps {
        let b = s.world.rigid.get(s.ships[0].body).unwrap();
        let p = b.to_world(c.as_dvec3() + DVec3::new(0.5, 0.5, 0.9));
        if phys::blocked(&s.world, p) || s.world.rigid.deck(p).is_none() {
            continue;
        }
        for look in [DVec3::X, DVec3::Y] {
            let Some(to) = s.next_to(p, s.world.rigid.get(s.ships[0].body).unwrap().rot * look) else { continue };
            tried += 1;
            assert!(s.world.rigid.deck(to).is_some(), "over the edge from {c}");
        }
    }
    assert!(tried > 20, "{tried}");
    say(&mut s, &l[1], "/playmode survival");
    say(&mut s, &l[1], "/hurt 100");
    let told = say(&mut s, &cy, "/goto bob");
    assert!(told.contains("bob is dead"), "{told}");
    assert!(say(&mut s, &cy, "/goto nobody").contains("friend"));
}

/// A friend named as a world is found by `/goto friend`, and one who looks on from inside the rock is met on the ground over it.
#[test]
fn going_to_a_friend_named_luna_or_in_the_rock() {
    let (mut s, l) = server_with(2);
    s.tick();
    s.clients[1].player.name = "Luna".into();
    (s.clients[0].creative, s.clients[1].spectator) = (true, true);
    let feet = s.clients[1].phys.pos;
    let up = phys::up(&s.world, feet);
    s.clients[1].phys.pos = feet - up * 6.0;
    l[0].send(ToServer::Chat("/goto friend luna".into()));
    s.tick();
    let me = s.clients[0].phys.pos;
    assert!(me.distance(feet) < 20.0 && !phys::blocked(&s.world, me), "{} m off", me.distance(feet));
    l[0].send(ToServer::Chat("/goto friend nobody".into()));
    s.tick();
    assert!(chat(&l[0]).join(" ").contains("who plays now"));
}

/// What a client is told of the one beside it aboard agrees with where it is told the ship is, the whole trip long: at a crossing's speed a
/// tick between the two is a hundred metres.
#[test]
fn a_friend_aboard_is_told_where_the_ship_is_told() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 1200.0);
    let ship = s.ships[0].body;
    let b = s.world.rigid.get(ship).unwrap();
    let (mut at, mut worst, mut seen, bob) = ((b.pos, b.rot), 0.0f64, 0, s.clients[1].player.id);
    let mid = b.to_local(b.pos);
    drain(&l[0]);
    let mut last = None;
    for t in 0..20 * 400 {
        for l in &l {
            l.send(ToServer::Input(Input::default()));
        }
        s.tick();
        drain(&l[1]);
        for m in drain(&l[0]) {
            match m {
                ToClient::Rigid { full, poses, .. } => {
                    for b in full.iter().filter(|b| b.id == ship) {
                        at = (b.pos, b.rot);
                    }
                    for p in poses.iter().filter(|p| p.0 == ship) {
                        at = (DVec3::from_array(p.1), glam::DQuat::from_array(p.2));
                    }
                }
                ToClient::Near(v) => {
                    for m in v.iter().filter(|m| m.id == bob) {
                        let p = at.1.inverse() * (DVec3::from_array(m.pos) - at.0) + mid;
                        let d = last.map_or(0.0, |q: DVec3| q.distance(p));
                        (worst, seen, last) = (worst.max(d), seen + 1, Some(p));
                    }
                }
                _ => {}
            }
        }
        if s.ships.is_empty() {
            break;
        }
    }
    assert!(seen > 100 && worst < 4.0, "{seen} seen, {worst:.1} m off");
}

/// Ann at the helm keeps the engines hot and out of the red for up to `seconds`, or to the end of the crossing; the seconds it took.
fn boosted(s: &mut Server, l: &L, seconds: f64) -> f64 {
    let mut t = 0.0;
    while t < seconds && s.ships[0].cross.is_some() {
        let b = &s.ships[0].trip.boost;
        l.send(ToServer::Input(Input { jump: b.heat < b.red() - 0.08, ..Default::default() }));
        run(s, 0.1);
        t += 0.1;
    }
    l.send(ToServer::Input(Input::default()));
    t
}

/// A pilot who keeps the engines hot is there in far less time, at the ship's own speed at the end, for some propellant, with enough left to land; nothing
/// breaks, and the world's clock goes as ever. The strip shows it.
#[test]
fn a_boosted_trip_is_much_shorter() {
    let (mut s, l, _tx) = crossing(&["ann"], 900.0);
    let left = |s: &Server| s.ships[0].cross.map_or(0.0, |c| c.all - c.gone);
    let (was, fuel, t0) = (left(&s), s.ships[0].flight.fuel, s.world.time);
    // a boost asks for a key let go first: one held on from a burn by hand is none
    let t = boosted(&mut s, &l[0], 40.0);
    let got = drain(&l[0]);
    let seen: Vec<_> = got.iter().filter_map(|m| if let ToClient::Helm(Some(h)) = m { h.boost.map(|b| (b, h.eta)) } else { None }).collect();
    assert!(seen.len() > 200 && seen.iter().any(|b| b.0.pace > 3.0) && seen.last().unwrap().1 < 0.6 * left(&s) as f32, "{:?}", seen.last());
    assert!((s.world.time - t0 - t).abs() < 0.2);
    let mut all = t;
    // (what the crossing itself burns comes at its end: only the boost's is counted here)
    let burnt = fuel - s.ships[0].flight.fuel;
    let tank = s.ships[0].craft.tank;
    println!("40 s of boost: {:.0} of {was:.0} s flown, {burnt:.1} of {tank:.0} kg", was - left(&s));
    assert!(burnt > 0.0 && burnt < 0.05 * tank, "{burnt} of {tank}");
    while left(&s) > 1.0 {
        all += boosted(&mut s, &l[0], 1.0);
        if left(&s) < 40.0 {
            assert_eq!(s.ships[0].trip.boost.pace, 1.0, "at its own speed near the end");
        }
    }
    println!("{was:.0} s of way in {all:.0} s");
    assert!(all < was * 0.5 && s.ships[0].hurts.faults.is_empty(), "{all} of {was}");
}

/// Held into the red a coolant pipe bursts, no boost before it is mended; nobody at the helm, or a tank with only the landing in it, and there is none either.
#[test]
fn too_hot_breaks_and_a_landing_is_never_burnt() {
    let (mut s, l, _tx) = crossing(&["ann"], 4000.0);
    let hold = |on: bool| l[0].send(ToServer::Input(Input { jump: on, ..Default::default() }));
    hold(true);
    let mut t = 0.0;
    while s.ships[0].hurts.faults.is_empty() && t < 60.0 {
        run(&mut s, 0.1);
        t += 0.1;
    }
    assert!((5.0..30.0).contains(&t) && s.ships[0].hurts.faults[0].what == Broken::Coolant, "after {t} s");
    run(&mut s, 30.0);
    let b = s.ships[0].trip.boost;
    assert!(b.heat < 0.1 && b.pace < 1.05 && s.ships[0].trip.shut == Some(engine::boost::Shut::Leaks), "{b:?}");
    assert_eq!(s.ships[0].hurts.faults.len(), 1);
    // mended it goes again, and lets go by itself when its pilot gets up
    s.ships[0].hurts.faults.clear();
    run(&mut s, 4.0);
    assert!(s.ships[0].trip.boost.heat > 0.3);
    hold(false);
    s.tick();
    hold(true);
    stand_up(&mut s, &l[0]);
    run(&mut s, 60.0);
    assert!(s.ships[0].trip.boost.over() && s.ships[0].hurts.faults.is_empty(), "{:?}", s.ships[0].trip);
    // the pilot is told once when what is left no longer brings it back
    let helm = s.ships[0].helm;
    touch(&s, &l[0], helm);
    run(&mut s, 0.5);
    assert!(s.ships[0].pilot.is_some());
    hold(true);
    run(&mut s, 2.0);
    assert!(s.ships[0].trip.boost.heat > 0.1);
    // (more than its tanks hold: enough to come back with)
    s.ships[0].flight.fuel = 40e3;
    let mut told = 0;
    while s.ships[0].trip.shut.is_none() && s.ships[0].flight.fuel > 1.0 {
        s.ships[0].flight.fuel *= 0.97;
        hold(s.ships[0].trip.boost.heat < 0.5);
        run(&mut s, 0.1);
        told += chat(&l[0]).iter().filter(|t| t.contains("way back")).count();
    }
    assert_eq!(told, 1);
    // and almost dry
    hold(true);
    s.ships[0].flight.fuel = 1.0;
    let fuel = s.ships[0].flight.fuel;
    run(&mut s, 5.0);
    assert!(s.ships[0].trip.shut == Some(engine::boost::Shut::Dry) && s.ships[0].flight.fuel == fuel);
    // one that lands nowhere finds no propellant there: what brings it back is kept
    let k = &s.ships[0];
    let back = s.way_back(&engine::ship::Craft { orbit: true, ..k.craft.clone() }, 0, 1);
    s.ships[0].craft.orbit = true;
    s.ships[0].flight.fuel = back;
    run(&mut s, 1.0);
    assert!(s.ships[0].trip.shut == Some(engine::boost::Shut::Dry) && s.ships[0].flight.fuel == back, "{back} kg");
    s.ships[0].flight.fuel = 40e3;
    run(&mut s, 1.0);
    assert!(s.ships[0].trip.shut.is_none(), "{:?}", s.ships[0].trip);
}

/// The key held on from a burn by hand heats nothing, and a real trip of the ready-made ship boosted all the way still lands.
#[test]
fn a_key_held_on_is_no_boost() {
    let (mut s, l, _tx) = crossing(&["ann"], 900.0);
    let c = s.ships[0].cross.unwrap();
    s.ships[0].trip = Default::default();
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    s.tick();
    s.ships[0].trip = Default::default();
    run(&mut s, 5.0);
    assert!(s.ships[0].trip.boost.over() && (s.ships[0].cross.unwrap().gone - c.gone - 5.0).abs() < 0.2);
}

/// Two in a narrow cabin all the way to Luna and down: who stands close to the wall is not lifted out through the roof as the ship turns, and
/// the pilot gets up beside the cockpit, not on top of it with their head in the hull; both breathe the cabin's air after landing.
#[test]
fn a_crew_in_a_narrow_cabin_lands_alive() {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 300.0);
    let id = s.ships[0].body;
    let at = |s: &Server| s.world.rigid.get(id).map(|b| b.to_local(s.clients[1].phys.pos));
    let stood = at(&s).unwrap();
    let mut down = 0;
    for t in 0..20 * 420 {
        for l in &l {
            l.send(ToServer::Input(Input::default()));
            drain(l);
        }
        s.tick();
        if let Some(p) = at(&s) {
            assert!(p.distance(stood) < 0.3, "tick {t}: from {stood} to {p}");
        }
        down += s.ships.is_empty() as u32;
        if down > 20 * 30 {
            break;
        }
    }
    assert!(down > 20 * 30, "landed");
    for c in &s.clients {
        assert!(c.seat.is_none() && !phys::blocked(&s.world, c.phys.pos), "{} stands free", c.player.name);
        assert!(c.vitals.dead.is_none() && c.vitals.health == engine::vitals::MAX, "{}: {}", c.player.name, c.vitals.health);
    }
}

/// The server stopping and starting again every quarter minute, down to the ground: each of the crew is back in their place in the ship, the pilot
/// at the helm, whoever is back first.
#[test]
fn a_crew_flies_and_lands_through_restarts() {
    let names = ["ann", "bob"];
    let (mut s, mut l, mut tx) = crossing(&names, 300.0);
    let id = s.ships[0].body;
    let place = |s: &Server, n: &str| {
        let c = s.clients.iter().find(|c| c.player.name == n)?;
        s.world.rigid.get(id).map(|b| b.to_local(c.phys.pos))
    };
    let stood = names.map(|n| place(&s, n).unwrap());
    let (mut down, mut round) = (0, 0);
    for t in 1..20 * 420 {
        if t % (20 * 15 + 7) == 0 {
            round += 1;
            let bytes = s.snapshot().to_bytes();
            let (a, rx) = channel();
            (s, tx) = (Server::from_save(Save::from_bytes(&bytes).unwrap(), rx), a);
            let mut who = names;
            if round % 2 == 1 {
                who.reverse();
            }
            l = who.iter().map(|n| join(&mut s, &tx, n)).collect();
        }
        for l in &l {
            l.send(ToServer::Input(Input::default()));
            drain(l);
        }
        s.tick();
        let flies = !s.ships.is_empty();
        for (n, stood) in names.iter().zip(stood) {
            if let (true, Some(p)) = (flies, place(&s, n)) {
                assert!(p.distance(stood) < 0.3, "tick {t}, restart {round}, {n}: from {stood} to {p}, {:?}", s.ships[0].cross);
            }
        }
        assert!(!flies || s.ships[0].pilot == s.clients.iter().find(|c| c.player.name == "ann").map(|c| c.player.id), "tick {t}, restart {round}: ann flies it");
        down += !flies as u32;
        if down > 20 * 60 {
            break;
        }
    }
    assert!(down > 20 * 60, "landed");
    for c in &s.clients {
        assert!(!phys::blocked(&s.world, c.phys.pos), "{} stands free", c.player.name);
        assert!(c.vitals.dead.is_none() && c.vitals.health == engine::vitals::MAX, "{}: {}", c.player.name, c.vitals.health);
    }
}

/// Two in the narrow cabin land on another world, get up, and walk out through a hole made in its wall, unhurt: on a few unlike ones, or on
/// those of `WORLDS_ONLY=Io,Pluto`, or on `all` with ground (half a minute).
#[test]
fn a_crew_walks_out_on_other_worlds() {
    let only = std::env::var("WORLDS_ONLY").unwrap_or("Venus,Amalthea,Hyperion,Titan,Phobos".into());
    let rows = &engine::bodies::BODIES;
    let mut wrong = Vec::new();
    for (to, row) in rows.iter().enumerate().skip(1).filter(|(_, r)| !r.gas() && r.deep.is_none() && (only == "all" || only.split(',').any(|n| n == r.name))) {
        if let Err(e) = lands_and_walks(to) {
            println!("{}: {e}", row.name);
            wrong.push(format!("{}: {e}", row.name));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn lands_and_walks(to: usize) -> Result<(), String> {
    let (mut s, l, _tx) = crossing(&["ann", "bob"], 300.0);
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    let id = s.ships[0].body;
    let all = 300.0;
    let k = &mut s.ships[0];
    (k.to, k.flight.fuel) = (Some(to as u16), k.craft.tank);
    k.cross = k.cross.map(|c| engine::ship::Crossing { to: to as u16, gone: all - 5.0, all, ..c });
    for c in &mut s.clients {
        c.slots[items::WEAR_AT + 1] = Some(Stack::new(super::worlds::suit_for(&s.world.rows[to].name), 1));
    }
    let hurt = |s: &Server| s.clients.iter().find(|c| c.vitals.dead.is_some() || c.vitals.health < engine::vitals::MAX).map(|c| format!("{} {:?} {}", c.player.name, c.vitals.dead, c.vitals.health));
    let mut last = DVec3::ZERO;
    let mut t = 0;
    while !s.ships.is_empty() {
        l.iter().for_each(|l| l.send(ToServer::Input(Input::default())));
        run(&mut s, 0.5);
        // (a meteoroid in the cabin is no matter of the landing, nor what it burns: Amalthea takes more than this ship holds)
        s.ships.iter_mut().for_each(|k| (k.hurts, k.flight.fuel) = (Default::default(), k.craft.tank));
        if let Some(b) = s.world.rigid.get(id) {
            last = b.pos;
        }
        t += 1;
        if let Some(h) = hurt(&s) {
            return Err(format!("{:.0} s after arriving, {:.0} m up: {h}", t as f64 / 2.0, s.world.altitude(last)));
        }
        if t > 2400 {
            return Err(format!("not down after 20 min: {:.0} m up, {:?}", s.world.altitude(last), chat(&l[0])));
        }
    }
    let near = s.world.near(s.clients[0].phys.pos);
    if near != to {
        return Err(format!("on {} instead", s.world.rows[near].name));
    }
    run(&mut s, 5.0);
    for c in &s.clients {
        if phys::blocked(&s.world, c.phys.pos) || c.phys.pos.distance(last) > 4.0 || c.seat.is_some() {
            return Err(format!("{} stands {:.1} m from the ship, in a wall: {}", c.player.name, c.phys.pos.distance(last), phys::blocked(&s.world, c.phys.pos)));
        }
    }
    // the wall on bob's side opened, out and on for 10 s
    let hull = BLOCKS.id("ship hull");
    let me = s.clients[1].phys.pos;
    let up = phys::up(&s.world, me);
    let feet = s.world.block_at(me + up * 0.5);
    let (dir, _) = [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y].into_iter().map(|d| (d, (1..4).find(|k| s.world.block(Block { pos: feet.pos + d * *k, ..feet }) != AIR))).filter_map(|(d, k)| Some((d, k?))).filter(|(d, k)| s.world.block(Block { pos: feet.pos + *d * *k, ..feet }) == hull).min_by_key(|x| x.1).ok_or("no wall beside")?;
    for k in 1..4 {
        for z in 0..2 {
            let b = Block { pos: feet.pos + dir * k + glam::IVec3::Z * z, ..feet };
            if s.world.block(b) == hull {
                s.world.set_block(b, AIR);
            }
        }
    }
    let ahead = s.world.block_centre(Block { pos: feet.pos + dir * 3, ..feet }) - s.world.block_centre(feet);
    let fwd = phys::tangent(ahead, up, ahead);
    s.put(1, me, fwd);
    for _ in 0..10 * TICK_HZ as usize {
        l[1].send(ToServer::Input(Input { mv: [1.0, 0.0], fwd: fwd.as_vec3().to_array(), ..Default::default() }));
        s.tick();
        if let Some(h) = hurt(&s) {
            return Err(format!("walking out: {h}"));
        }
    }
    let gone = s.clients[1].phys.pos.distance(me);
    if gone < 2.5 {
        return Err(format!("walked only {gone:.1} m, {:?}", chat(&l[1])));
    }
    Ok(())
}

/// Who sat in a pod or at the helm and comes back finds their seat again; one taken meanwhile stays with who took it, and they stand by it.
#[test]
fn who_comes_back_sits_where_they_sat() {
    let (mut s, l, tx) = crossing(&["ann", "bob"], 1200.0);
    let id = s.ships[0].body;
    let (helm, bed) = (s.ships[0].helm, s.world.rigid.get(id).unwrap().to_local(s.clients[1].phys.pos).floor().as_ivec3());
    let pod = (1..u16::MAX).find(|m| engine::voyage::is_pod(*m)).expect("a pod");
    s.world.rigid.get_mut(id).unwrap().set_cell(bed, pod);
    let mut l: Vec<L> = l;
    let who = |s: &Server, n: &str| s.clients.iter().position(|c| c.player.name == n).unwrap();
    let b = who(&s, "bob");
    assert!(s.sit_aboard(b, 0, bed) && s.clients[b].berth.is_some());
    run(&mut s, 0.5);
    // both off, both back
    l.clear();
    run(&mut s, 1.0);
    assert!(s.clients.is_empty() && s.ships[0].pilot.is_none());
    l.push(join(&mut s, &tx, "bob"));
    l.push(join(&mut s, &tx, "ann"));
    let (a, b) = (who(&s, "ann"), who(&s, "bob"));
    assert!(s.clients[b].berth.is_some_and(|x| x.at == bed) && s.ships[0].pilot == Some(s.clients[a].player.id));
    assert!(drain(&l[1]).iter().any(|m| matches!(m, ToClient::Helm(Some(_)))), "and is told so");
    // their connections lost without a word, and new ones made: the same
    for _ in 0..GHOST_TICKS {
        s.tick();
    }
    let fresh = ["bob", "ann"].map(|n| join(&mut s, &tx, n));
    let (a, b) = (who(&s, "ann"), who(&s, "bob"));
    assert!(s.clients.len() == 2 && s.clients[b].berth.is_some_and(|x| x.at == bed) && s.ships[0].pilot == Some(s.clients[a].player.id));
    l = fresh.into();
    // the pilot off, the other at the helm: they stand by it, inside
    l.pop();
    run(&mut s, 1.0);
    let b = who(&s, "bob");
    s.clients[b].berth = None;
    (s.clients[b].seat, s.clients[b].rides) = (None, false);
    s.sit_helm(b, 0);
    l.push(join(&mut s, &tx, "ann"));
    run(&mut s, 1.0);
    let (a, b) = (who(&s, "ann"), who(&s, "bob"));
    assert!(s.ships[0].pilot == Some(s.clients[b].player.id) && s.clients[a].seat.is_none());
    let body = s.world.rigid.get(id).unwrap();
    assert!(body.aboard(body.to_local(s.clients[a].phys.pos)) && !phys::blocked(&s.world, s.clients[a].phys.pos), "{helm}: {}", body.to_local(s.clients[a].phys.pos));
    // one who floated beside it is found aboard, and no pilot
    l.clear();
    s.ships[0].riders.insert("ann".into(), helm.as_dvec3() + crate::ships::BY_HELM);
    run(&mut s, 1.0);
    l.push(join(&mut s, &tx, "ann"));
    assert!(s.ships[0].pilot.is_none() && s.clients[0].seat.is_none());
}

/// Getting up on the ground: beside a seat that stands a block high, not on it; out of a pod among pods, over them, and never through a wall.
#[test]
fn getting_up_on_the_ground_stays_in_the_room() {
    let (mut s, _l, _tx) = crossing(&["ann"], 1200.0);
    let top = s.world.block_at(s.world.bodies[0].spawn_point());
    let at = |x: i32, y: i32, z: i32| Block { pos: top.pos + IVec3::new(x, y, z + 20), ..top };
    let (hull, pod, chair) = (BLOCKS.id("ship hull"), (1..u16::MAX).find(|m| engine::voyage::is_pod(*m) && BLOCKS.solid(*m)), BLOCKS.id("chair"));
    // a room of 5 x 5 x 4
    for (x, y, z) in (-3..=3).flat_map(|x| (-3..=3).flat_map(move |y| (-1..=4).map(move |z| (x, y, z)))) {
        let wall = i32::abs(x) == 3 || i32::abs(y) == 3 || z == -1 || z == 4;
        s.world.set_block(at(x, y, z), if wall { hull } else { AIR });
    }
    let stood = |s: &mut Server, b: Block| {
        s.stand_by(0, s.world.block_centre(b));
        let p = s.clients[0].phys.pos;
        assert!(!phys::blocked(&s.world, p));
        s.world.block_at(p + phys::up(&s.world, p) * 0.2).pos - at(0, 0, 0).pos
    };
    s.world.set_block(at(0, 0, 0), hull);
    s.world.set_block(at(0, 0, 1), chair);
    let p = stood(&mut s, at(0, 0, 1));
    assert!(p.z == 0 && p.x.abs().max(p.y.abs()) <= 2, "beside it on the floor: {p}");
    let Some(pod) = pod else { return };
    s.world.set_block(at(0, 0, 1), AIR);
    for (x, y) in (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y))) {
        s.world.set_block(at(x, y, 0), pod);
    }
    let p = stood(&mut s, at(-2, -2, 0));
    assert!((0..=1).contains(&p.z) && p.x.abs().max(p.y.abs()) <= 2, "over the pods, in the room: {p}");
}
