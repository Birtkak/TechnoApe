//! Ships and the rocks between the worlds ([draft] solid rocks, `server::rocks`): one flown into a rock bounces off with holes in its hull, nobody dies of it, a
//! rock ahead is told, and a crossing goes round them.
use super::dangers::{chat, crossing, run, L};
use super::*;
use engine::rocks::{self, Near};

/// The solid rocks within `m` of ship 0, and where it is and how it goes against the stars.
fn about(s: &Server, m: f64) -> (Vec<Near>, DVec3, DVec3) {
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    let f = s.world.frame_at(b.pos);
    let (x, v) = (s.world.to_inertial(b.pos), s.world.pose(f, s.world.time).rot * s.ships[0].flight.v + s.world.frame_vel(f, b.pos));
    let mut l = Vec::new();
    rocks::along(&s.world, x, v, |_, _| [m; 3], &mut l);
    (l, x, v)
}

/// `crossing`'s ship with ann at the helm, taken out of its trip and put 150 m before a rock of the asteroid belt, going at it at `speed`.
fn at_a_rock(names: &[&str], speed: f64) -> (Server, Vec<L>, std::sync::mpsc::Sender<Link<ToClient, ToServer>>) {
    let (mut s, l, tx) = crossing(names, 1200.0);
    let (by, _) = s.before_rock(0, 150.0, speed).expect("a rock");
    s.clients.iter_mut().for_each(|c| c.phys.pos += by);
    l.iter().for_each(|l| drop(drain(l)));
    (s, l, tx)
}

/// How fast ship 0 goes beside the rocks next to it.
fn beside(s: &Server) -> f64 {
    let (l, _, v) = about(s, 400.0);
    l.iter().map(|r| (v - r.vel).length()).fold(f64::MAX, f64::min)
}

/// A ship that drifts into a rock at 40 m/s: its pilot is told of it before, it bounces off with holes and a coolant leak, both aboard are hurt and live, and it
/// flies on as the ship it was.
#[test]
fn a_ship_that_hits_a_rock_is_holed_and_bounces_off() {
    let (mut s, l, _tx) = at_a_rock(&["ann", "bob"], 40.0);
    let body = s.ships[0].body;
    let blocks = s.world.rigid.get(body).unwrap().cells.iter().filter(|m| **m != AIR).count();
    let mut told = Vec::new();
    let mut hit = None;
    for i in 0..(8.0 * TICK_HZ) as usize {
        s.tick();
        told.extend(chat(&l[0]));
        if hit.is_none() && !s.ships[0].hurts.holes.is_empty() {
            hit = Some(i);
        }
    }
    assert!(hit.is_some(), "{told:?}, {:.0} m/s", beside(&s));
    let (ahead, struck) = (told.iter().position(|t| t.contains("Rock ahead")), told.iter().position(|t| t.contains("You hit a rock")));
    assert!(ahead.is_some() && ahead < struck, "{told:?}");
    assert!((1..=3).contains(&s.ships[0].hurts.holes.len()) && s.ships[0].hurts.faults.len() == 1, "{:?}", s.ships[0].hurts);
    assert!(s.clients.iter().all(|c| c.vitals.dead.is_none() && c.vitals.health < 20 && c.vitals.health > 0), "{:?}", s.clients.iter().map(|c| c.vitals.health).collect::<Vec<_>>());
    assert!(beside(&s) < 30.0, "{:.0} m/s", beside(&s));
    assert_eq!((s.ships.len(), s.world.rigid.get(body).unwrap().cells.iter().filter(|m| **m != AIR).count()), (1, blocks));
    assert!(s.clients.iter().all(|c| c.phys.pos.distance(s.world.rigid.get(body).unwrap().pos) < 10.0), "both still aboard");
}

/// A touch harms nothing, and a hard blow kills nobody.
#[test]
fn a_touch_is_harmless_and_no_blow_kills() {
    let (mut s, l, _tx) = at_a_rock(&["ann"], 4.0);
    run(&mut s, 45.0);
    assert!(s.ships[0].hurts.holes.is_empty() && s.clients[0].vitals.health == 20, "{:?}", chat(&l[0]));
    assert!(beside(&s) < 4.0, "it never struck: {:.1} m/s", beside(&s));
    let (mut s, l, _tx) = at_a_rock(&["ann"], 400.0);
    run(&mut s, 1.0);
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].vitals.health >= 1 && s.ships.len() == 1, "{:?}", chat(&l[0]));
    assert_eq!(s.ships[0].hurts.holes.len(), engine::dangers::DANGERS.leak.most);
}

/// With someone aboard logged off a rock stops the ship as ever and damages nothing.
#[test]
fn a_rock_harms_no_ship_someone_has_logged_off_from() {
    let (mut s, mut l, _tx) = at_a_rock(&["ann", "bob"], 40.0);
    drop(l.pop());
    run(&mut s, 7.0);
    assert!(s.clients.len() == 1 && beside(&s) < 35.0, "{:.0} m/s", beside(&s));
    assert!(s.ships[0].hurts.holes.is_empty() && s.ships[0].hurts.faults.is_empty() && s.clients[0].vitals.health == 20, "{:?}", chat(&l[0]));
}

/// A trip through the thick of the asteroid belt and out to Jupiter passes no rock nearer than its own radius, and nothing of the rocks harms the ship.
#[test]
fn a_crossing_through_the_belt_strikes_nothing() {
    let (mut s, l, _tx) = crossing(&["ann"], 1200.0);
    let jupiter = s.world.rows.iter().position(|r| r.name == "Jupiter").unwrap() as u16;
    let c = s.ships[0].cross.unwrap();
    s.ships[0].to = Some(jupiter);
    s.ships[0].cross = Some(engine::ship::Crossing { to: jupiter, all: 825.0, gone: 100.0, ..c });
    let hull = s.world.rigid.get(s.ships[0].body).unwrap().reach();
    let (mut passed, mut near) = (0, f64::MAX);
    let mut was: Option<(DVec3, Vec<(engine::belts::Id, DVec3)>)> = None;
    while s.ships[0].cross.is_some_and(|c| c.gone < 780.0) {
        s.tick();
        // (as one aboard sees it: at the speed it goes from tick to tick)
        let x = s.world.to_inertial(s.world.rigid.get(s.ships[0].body).unwrap().pos);
        let Some((y, last)) = was.take() else { was = Some((x, Vec::new())); continue };
        let v = (x - y) * TICK_HZ;
        let mut l = Vec::new();
        rocks::along(&s.world, x, v, |side, _| [side; 3], &mut l);
        for r in l.iter().filter(|r| r.shown > 0.1 && r.id.belt != engine::ringrocks::RING) {
            // (between two ticks too)
            let u = v - r.vel;
            let k = (r.off.dot(u) / u.length_squared().max(1e-9)).clamp(-1.0 / TICK_HZ, 0.0);
            near = near.min(((r.off - u * k).length() - hull) / r.radius);
            passed += last.iter().all(|o| o.0 != r.id) as u32;
        }
        was = Some((x, l.iter().map(|r| (r.id, r.off)).collect()));
    }
    println!("{passed} rocks passed, the nearest at {near:.2} radii");
    assert!(passed > 100 && near > 1.5, "{passed} {near}");
    assert!(chat(&l[0]).iter().all(|t| !t.contains("rock")));
}
