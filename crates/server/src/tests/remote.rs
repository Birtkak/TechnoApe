//! Factories worked from a ship on its way ([draft], `server::remote`).
use super::dangers::{chat, crossing, run, L};
use super::*;
use engine::avatar;
use engine::dangers::{Broken, Strain};
use engine::drone::{Order, Told};

fn put(s: &mut Server, put: &[(Block, &str)]) {
    let edits: Vec<(Block, u16)> = put.iter().map(|(b, n)| (*b, BLOCKS.id(n))).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    s.note_robots(&edits);
    s.note_drones(&edits);
    s.note_avatars(&edits);
}

/// The open cell over the ground of body `b`, `x` cells aside.
fn ground(s: &Server, b: usize, x: i32) -> Block {
    let d = DVec3::new(0.3, 0.2, 0.93).normalize();
    let body = &s.world.bodies[b];
    let at = s.world.block_at(body.centre + d * (body.top(d) + 0.5));
    Block { pos: at.pos + glam::IVec3::new(x, 0, 3), ..at }
}

/// A player drone's pad with a robot station by it on Terra, no power anywhere and no satellite.
fn pad(s: &mut Server) -> Block {
    let pad = ground(s, 0, 0);
    put(s, &[(pad, avatar::PAD), (ground(s, 0, 6), "robot station")]);
    pad
}

fn dock(s: &mut Server) -> Block {
    let dock = ground(s, 0, 12);
    put(s, &[(dock, engine::drone::DOCK)]);
    dock
}

fn ask(s: &mut Server, l: &L, o: Order) {
    run(s, 0.3);
    l.send(ToServer::Drone(o));
    run(s, 0.1);
}

fn at_helm(s: &Server) -> bool {
    let c = &s.clients[0];
    s.ships[0].pilot == Some(c.player.id) && c.rides && c.seat.is_some() && s.world.rigid.get(s.ships[0].body).unwrap().aboard(s.world.rigid.get(s.ships[0].body).unwrap().to_local(c.phys.pos))
}

/// The pilot of a ship between two worlds, alone in it, works through a player drone at a base with no console, power or satellite; the ship
/// flies on meanwhile, and they are back at its helm when they leave the drone.
#[test]
fn a_pilot_works_at_a_base_while_the_ship_flies() {
    let (mut s, l, _tx) = crossing(&["ann"], 1200.0);
    ask(&mut s, &l[0], Order::Call);
    assert!(at_helm(&s) && chat(&l[0]).iter().any(|t| t.contains("Place a drone dock")), "no drone anywhere: it says what to do");
    let pad = pad(&mut s);
    let gone = s.ships[0].cross.unwrap().gone;
    ask(&mut s, &l[0], Order::Call);
    let got = drain(&l[0]);
    assert!(s.clients[0].avatar.is_some(), "{got:?}");
    assert!(got.iter().any(|m| matches!(m, ToClient::Helm(None))) && got.iter().any(|m| matches!(m, ToClient::Avatar(Some(t)) if t.pad == pad && !t.console)));
    run(&mut s, 5.0);
    let home = avatar::home(&s.world, pad);
    assert!(s.clients[0].avatar.is_some() && s.clients[0].phys.pos.distance(home) < 1.0, "the drone stays by its pad");
    let c = s.ships[0].cross.expect("still on its way");
    assert!(c.gone - gone > 5.0 && s.ships[0].to == Some(1) && !s.ships[0].landing && s.ships[0].pilot.is_none());
    assert!(!drain(&l[0]).iter().any(|m| matches!(m, ToClient::Helm(Some(_)))));
    // who is at a drone is not asleep, and the way there is told on
    assert_eq!(s.ships[0].trip.pace, 1.0);
    ask(&mut s, &l[0], Order::Leave);
    assert!(s.clients[0].avatar.is_none() && at_helm(&s), "{:?}", chat(&l[0]));
    run(&mut s, 1.0);
    assert!(drain(&l[0]).iter().any(|m| matches!(m, ToClient::Helm(Some(_)))) && at_helm(&s));
}

/// Told a minute before the end and at the helm again while there is still time; right before the end nobody goes.
#[test]
fn the_pilot_is_back_before_the_ship_arrives() {
    for camera in [false, true] {
        let (mut s, l, _tx) = crossing(&["ann"], 4000.0);
        if camera { dock(&mut s) } else { pad(&mut s) };
        ask(&mut s, &l[0], Order::Call);
        let away = |s: &Server| s.clients[0].avatar.is_some() || s.clients[0].drone.is_some();
        assert!(away(&s), "{:?}", chat(&l[0]));
        let c = s.ships[0].cross.as_mut().unwrap();
        c.gone = c.all - crate::remote::WARN_S - 2.0;
        run(&mut s, 1.0);
        assert!(away(&s) && !chat(&l[0]).iter().any(|t| t.contains("in a minute")));
        run(&mut s, 3.0);
        assert!(away(&s));
        assert_eq!(chat(&l[0]).iter().filter(|t| t.contains("Luna in a minute")).count(), 1);
        let c = s.ships[0].cross.as_mut().unwrap();
        c.gone = c.all - crate::remote::BACK_S - 1.0;
        run(&mut s, 2.0);
        assert!(!away(&s) && at_helm(&s) && s.ships[0].cross.is_some());
        assert!(chat(&l[0]).iter().any(|t| t.contains("right ahead")));
        ask(&mut s, &l[0], Order::Call);
        assert!(!away(&s), "a click too many");
        run(&mut s, 2.0);
        ask(&mut s, &l[0], Order::Call);
        assert!(!away(&s) && at_helm(&s), "too late to go");
        assert!(chat(&l[0]).iter().any(|t| t.contains("Too late")));
    }
}

/// What breaks aboard calls them back; what was broken as they went does not.
#[test]
fn trouble_aboard_calls_the_pilot_back() {
    let (mut s, l, _tx) = crossing(&["ann"], 4000.0);
    pad(&mut s);
    ask(&mut s, &l[0], Order::Call);
    assert!(s.clients[0].avatar.is_some());
    s.breaks(0, &Strain { at: 0.0, roll: 0.0, seed: 5 }, Some(Broken::Coolant));
    assert_eq!(s.ships[0].hurts.faults.len(), 1);
    run(&mut s, 0.1);
    assert!(s.clients[0].avatar.is_none() && at_helm(&s));
    assert!(chat(&l[0]).iter().any(|t| t.contains("The ship needs you")));
    ask(&mut s, &l[0], Order::Call);
    assert!(at_helm(&s), "a click meant for the base is no wish to go back");
    run(&mut s, 2.0);
    ask(&mut s, &l[0], Order::Call);
    run(&mut s, 2.0);
    assert!(s.clients[0].avatar.is_some(), "it may wait: that is theirs to choose");
}

/// A camera drone looked through from the helm: the ship is still its pilot's, who holds nothing of it meanwhile; a blueprint is laid out where
/// it looks, and nothing is built or set by hand through it.
#[test]
fn a_blueprint_is_laid_out_through_a_camera_drone() {
    use engine::blueprint::{Blueprint, Cell, Order as Plan};
    let (mut s, l, _tx) = crossing(&["ann"], 1200.0);
    let dock = dock(&mut s);
    ask(&mut s, &l[0], Order::Call);
    let got = drain(&l[0]);
    assert!(got.iter().any(|m| matches!(m, ToClient::Drone(Told::Link(f)) if f.dock == dock && f.console.is_none())), "{got:?}");
    assert!(got.iter().any(|m| matches!(m, ToClient::Helm(None))));
    let to = Block { pos: dock.pos + glam::IVec3::new(3, 0, 0), ..dock };
    l[0].send(ToServer::Plan(Plan::Hold(Blueprint::of("Wall", vec![Cell { at: [0, 0, 0], block: BLOCKS.id("planks"), sets: None }], Vec::new()))));
    l[0].send(ToServer::Plan(Plan::Stamp { to, turn: 0, flip: false, lift: 0, force: false }));
    run(&mut s, 1.0);
    assert!(s.bots.plans.contains_key(&key(to)), "{:?}", chat(&l[0]));
    s.clients[0].slots[1] = Some(Stack::new(ITEMS.named("planks").unwrap(), 4));
    l[0].send(ToServer::Plan(Plan::Fill(to)));
    run(&mut s, 1.0);
    assert_eq!(s.world.block(to), AIR, "it has no hands");
    assert!(!drain(&l[0]).iter().any(|m| matches!(m, ToClient::Helm(Some(_)))));
    ask(&mut s, &l[0], Order::Leave);
    run(&mut s, 0.5);
    assert!(at_helm(&s) && drain(&l[0]).iter().any(|m| matches!(m, ToClient::Helm(Some(_)))));
}

/// The radio is a ship's on its way: at a helm on the pad, or over a world, a drone is asked for in vain. And one called again is the one had last.
#[test]
fn only_a_ship_on_its_way_reaches_the_bases() {
    let (mut s, l, _tx) = crossing(&["ann"], 1200.0);
    let (pad, dock) = (pad(&mut s), dock(&mut s));
    ask(&mut s, &l[0], Order::Look(Server::drone_id(&key(dock))));
    assert!(s.clients[0].drone.is_some(), "{:?}", chat(&l[0]));
    ask(&mut s, &l[0], Order::Leave);
    ask(&mut s, &l[0], Order::Call);
    assert!(s.clients[0].drone.is_some_and(|f| f.dock == dock) && s.clients[0].avatar.is_none());
    // one built over is passed by
    let over = avatar::home(&s.world, pad);
    let over = s.world.block_at(over);
    ask(&mut s, &l[0], Order::Look(Server::drone_id(&key(pad))));
    ask(&mut s, &l[0], Order::Leave);
    s.world.set_block(over, BLOCKS.id("planks"));
    ask(&mut s, &l[0], Order::Call);
    assert!(s.clients[0].drone.is_some(), "{:?}", chat(&l[0]));
    s.world.set_block(over, AIR);
    // over to the other from there
    ask(&mut s, &l[0], Order::Look(Server::drone_id(&key(pad))));
    assert!(s.clients[0].drone.is_none() && s.clients[0].avatar.is_some());
    ask(&mut s, &l[0], Order::Leave);
    assert!(at_helm(&s));
    s.ships[0].cross = None;
    for o in [Order::Call, Order::Look(Server::drone_id(&key(pad))), Order::Look(Server::drone_id(&key(dock)))] {
        ask(&mut s, &l[0], o);
        assert!(s.clients[0].drone.is_none() && s.clients[0].avatar.is_none());
    }
}

/// A copilot goes to a base from the seat as the pilot does, and sits in it again after; not where someone took it meanwhile.
#[test]
fn a_copilot_works_at_a_base_and_sits_down_again() {
    for taken in [false, true] {
        let (mut s, l, _tx) = crossing(&["ann", "bob", "cy"], 4000.0);
        pad(&mut s);
        let (id, seat) = (s.ships[0].body, s.ships[0].helm + glam::IVec3::new(-1, 0, 0));
        s.world.rigid.set_cells(id, &[(seat, BLOCKS.id("copilot seat"))]);
        let sit = |l: &L| l.send(ToServer::Touch { id, at: seat.to_array() });
        let sits = |s: &Server, i: usize| s.clients[i].berth.is_some_and(|b| (b.body, b.at) == (id, seat));
        sit(&l[1]);
        run(&mut s, 0.5);
        assert!(sits(&s, 1), "{:?}", chat(&l[1]));
        ask(&mut s, &l[1], Order::Call);
        assert!(s.clients[1].avatar.is_some() && s.clients[1].berth.is_none(), "{:?}", chat(&l[1]));
        run(&mut s, 1.0);
        drain(&l[1]);
        run(&mut s, 1.0);
        assert!(!drain(&l[1]).iter().any(|m| matches!(m, ToClient::Helm(Some(_)))), "no instruments over the base");
        assert!(at_helm(&s), "the pilot stays");
        if taken {
            sit(&l[2]);
            run(&mut s, 0.5);
            assert!(sits(&s, 2));
        }
        ask(&mut s, &l[1], Order::Leave);
        run(&mut s, 0.5);
        assert!(s.clients[1].avatar.is_none());
        assert_eq!(sits(&s, 1), !taken);
        assert_eq!(drain(&l[1]).iter().any(|m| matches!(m, ToClient::Helm(Some(h)) if h.mate)), !taken);
    }
}
