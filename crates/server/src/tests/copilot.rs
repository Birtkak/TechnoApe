//! The copilot's seat (`ship::is_mate`, `server::voyage`): who sits in it reads all the pilot reads and flies nothing.
use super::dangers::{run, L};
use super::*;
use engine::liftoff::{Told, FIRST_S};
use engine::ship::Helm;
use glam::IVec3;

fn helms(l: &L) -> Vec<Option<Helm>> {
    drain(l).into_iter().filter_map(|m| if let ToClient::Helm(h) = m { Some(h) } else { None }).collect()
}

/// `ships::built` with a copilot's seat beside its cockpit; the seat's block.
fn built(s: &mut Server) -> [Block; 2] {
    let helm = super::ships::built(s);
    let seat = Block { pos: helm.pos + IVec3::new(0, 1, 0), ..helm };
    s.world.set_block(seat, BLOCKS.id("copilot seat 2"));
    [helm, seat]
}

/// One who sat down before the pilot is still in the seat when the ship is a body, reads the checklist and the instruments in the air, moves nothing
/// by any key or word of the pilot's, and is still seated when the ship has landed as blocks.
#[test]
fn a_copilot_reads_all_and_flies_nothing() {
    let (mut s, l) = server_with(2);
    let [helm, seat] = built(&mut s);
    l[1].send(ToServer::Use(seat));
    s.tick();
    assert!(s.clients[1].seat.is_some() && s.clients[1].berth.is_none(), "a chair while the ship is blocks");
    l.iter().for_each(|l| drop(drain(l)));
    l[0].send(ToServer::Use(helm));
    run(&mut s, 1.5);
    assert_eq!(s.ships.len(), 1);
    assert!(s.clients[1].berth.is_some() && s.clients[1].seat.is_some(), "still in it");
    let got = drain(&l[1]);
    let told = |f: &dyn Fn(&ToClient) -> bool| got.iter().any(f);
    assert!(told(&|m| matches!(m, ToClient::Helm(Some(h)) if h.mate && h.trim.is_some())) && told(&|m| matches!(m, ToClient::LiftOff(Told::List(v)) if !v.is_empty())), "{got:?}");
    let pilot = helms(&l[0]);
    assert!(!pilot.is_empty() && pilot.iter().all(|h| h.is_some_and(|h| !h.mate)));

    // the pilot's keys and words do nothing here
    let tries = |s: &mut Server| {
        l[1].send(ToServer::Input(Input { mv: [1.0, 1.0], roll: 1.0, ..Default::default() }));
        for m in [ToServer::Bound(Some(1)), ToServer::Match, ToServer::Steer(Some(Default::default())), ToServer::Land { body: 0, dir: [0.0, 0.0, 1.0], go: true }] {
            l[1].send(m);
        }
        run(s, 0.5);
        l[1].send(ToServer::Input(Input::default()));
    };
    tries(&mut s);
    let k = &s.ships[0];
    assert!(k.launch.stands() && k.to.is_none() && k.steer.is_none() && k.aim.is_none());

    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, FIRST_S as f64 + 8.0);
    l[0].send(ToServer::Input(Input::default()));
    run(&mut s, 4.0);
    let high = helms(&l[1]).into_iter().flatten().last().expect("told").high;
    assert!(high > 50.0, "{high}");
    tries(&mut s);
    run(&mut s, 1.0);
    let k = &s.ships[0];
    assert!(k.to.is_none() && k.steer.is_none() && k.beside().is_none() && k.flight.v.length() < 0.5, "{:?} at {}", k.to, k.flight.v);

    // both ask where it can go, in one tick as well: each gets an answer
    l.iter().for_each(|l| drop(drain(l)));
    l.iter().for_each(|l| l.send(ToServer::Ways));
    s.tick();
    let ways = l.iter().map(|l| drain(l).into_iter().find_map(|m| if let ToClient::Ways(v) = m { Some(v) } else { None }).expect("an answer")).collect::<Vec<_>>();
    assert!(!ways[0].is_empty() && ways[0] == ways[1]);

    // turned by hand, both looks go round with the ship
    l[0].send(ToServer::Steer(Some(engine::attitude::Hold::Still)));
    let looks = |s: &Server| {
        let r = s.world.rigid.get(s.ships[0].body).unwrap().rot.inverse();
        [0, 1].map(|i| r * s.clients[i].phys.fwd)
    };
    run(&mut s, 0.2);
    let was = looks(&s);
    l[0].send(ToServer::Input(Input { mv: [0.0, 1.0], ..Default::default() }));
    run(&mut s, 1.0);
    l[0].send(ToServer::Input(Input::default()));
    let is = looks(&s);
    assert!((0..2).all(|i| was[i].distance(is[i]) < 0.1), "{was:?} {is:?}");
    l[0].send(ToServer::Steer(None));

    l[0].send(ToServer::Input(Input { down: true, ..Default::default() }));
    drain(&l[1]);
    for _ in 0..180 {
        run(&mut s, 1.0);
        if s.ships.is_empty() {
            break;
        }
    }
    assert!(s.ships.is_empty());
    let c = &s.clients[1];
    let (at, up) = c.seat.expect("still seated");
    assert!(up.is_finite() && c.berth.is_none() && !c.rides && engine::ship::is_mate(s.world.block(s.world.block_at(at))), "{:?}", c.seat);
    assert_eq!(helms(&l[1]).last(), Some(&None), "no instruments of a ship that is blocks");
    // and up from it with the crouch key, as from a chair
    l[1].send(ToServer::Input(Input { down: true, ..Default::default() }));
    run(&mut s, 0.3);
    assert!(s.clients[1].seat.is_none() && !phys::blocked(&s.world, s.clients[1].phys.pos));
}

/// In flight the seat is taken and left; the pilot up, the copilot reads on; and it is no second seat to fly from.
#[test]
fn a_copilot_sits_down_and_gets_up_in_flight() {
    let (mut s, l, _tx) = super::dangers::crossing(&["ann", "bob"], 1200.0);
    let k = &s.ships[0];
    let (id, helm, seat) = (k.body, k.helm, k.helm + IVec3::new(-1, 0, 0));
    s.world.rigid.set_cells(id, &[(seat, BLOCKS.id("copilot seat"))]);
    let touch = |l: &L, at: IVec3| l.send(ToServer::Touch { id, at: at.to_array() });
    let key = |s: &mut Server, l: &L| {
        l.send(ToServer::Input(Input { down: true, ..Default::default() }));
        run(s, 0.3);
        l.send(ToServer::Input(Input::default()));
        run(s, 0.3);
    };
    touch(&l[1], seat);
    run(&mut s, 0.5);
    let h = helms(&l[1]).into_iter().flatten().last().expect("told");
    assert!(h.mate && h.eta > 0.0 && h.seat[0].floor() as i32 == seat.x);
    // the pilot gets up: the trip goes on, and so does what the copilot reads
    touch(&l[0], helm);
    run(&mut s, 1.0);
    assert!(s.ships[0].pilot.is_none() && s.ships[0].cross.is_some());
    helms(&l[1]);
    run(&mut s, 0.5);
    let alone = helms(&l[1]);
    assert!(!alone.is_empty() && alone.iter().all(|h| h.is_some_and(|h| h.mate)), "still told with no pilot");
    assert!(helms(&l[0]).last().is_none_or(|h| h.is_none()));
    key(&mut s, &l[1]);
    let c = &s.clients[1];
    assert!(c.berth.is_none() && c.seat.is_none() && c.phys.pos.distance(s.clients[0].phys.pos) < 4.0);
    assert_eq!(helms(&l[1]).last(), Some(&None));
    // taken out of the seat by something else, the instruments go too
    touch(&l[1], seat);
    run(&mut s, 0.5);
    assert!(helms(&l[1]).last().is_some_and(|h| h.is_some()));
    s.clients[1].spectator = true;
    run(&mut s, 0.5);
    assert_eq!(helms(&l[1]).last(), Some(&None));
}
