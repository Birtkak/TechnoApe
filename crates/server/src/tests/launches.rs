//! ADR 0657: Mission control on the map (`server::launches`): what a player is told of the gantries, and who may set one.
use super::space::{fill, pad, put, secs};
use super::*;
use engine::launches::{Can, Overview, Set, State, BRIEF};
use engine::orbit::{self, Does};

/// The last overview told on `l`.
fn last(l: &Link<ToServer, ToClient>) -> Option<Overview> {
    drain(l).into_iter().filter_map(|m| if let ToClient::Launches(o) = m { Some(o) } else { None }).last()
}

/// A mission control beside `b`, and a flywheel that lights it.
fn control(s: &mut Server, b: Block, lit: bool) -> Block {
    let c = Block { pos: b.pos + glam::IVec3::new(4, 0, 0), ..b };
    put(s, c, "mission control");
    if lit {
        let f = Block { pos: c.pos + glam::IVec3::X, ..c };
        put(s, f, "electric flywheel");
        s.restore_charges(&[(f, 9.0e6)]);
    }
    c
}

/// The player `m` metres over `b`.
fn stand(s: &mut Server, b: Block, m: f64) {
    let at = s.world.block_centre(b);
    s.clients[0].phys.pos = at + phys::up(&s.world, at) * m;
}

/// A gantry is set from the map by who stands at a lit mission control by it, or from anywhere with a relay satellite over that world; else the map
/// says why not, and what is asked all the same does nothing.
#[test]
fn a_gantry_is_set_at_mission_control_or_by_relay() {
    let (mut s, l, b) = pad(&[]);
    let mars = s.world.bodies.iter().position(|b| b.name == "Mars").unwrap() as u16;
    l[0].send(ToServer::Launches { open: true, at: Some(b) });
    let mut look = |s: &mut Server| {
        l[0].send(ToServer::Gantry(b, Set::Goal(mars)));
        s.tick();
        secs(s, 1);
        let can = last(&l[0]).expect("told once a second").gantries[0].can;
        (can, s.space.kept.bound.remove(&key(b)).is_some())
    };
    stand(&mut s, b, 1.5);
    assert_eq!(look(&mut s), (Can::Alone, false));
    let c = control(&mut s, b, false);
    stand(&mut s, c, 1.5);
    assert_eq!(look(&mut s), (Can::Dark, false));
    let f = Block { pos: c.pos + glam::IVec3::X, ..c };
    put(&mut s, f, "electric flywheel");
    s.restore_charges(&[(f, 9.0e6)]);
    secs(&mut s, 1);
    stand(&mut s, c, 1.5);
    assert_eq!(look(&mut s), (Can::Set, true));
    s.clients[0].creative = true;
    stand(&mut s, c, 40.0);
    assert_eq!(look(&mut s), (Can::Far, false));
    let o = orbit::Orbit::polar(&s.world, 0, s.world.block_centre(b), 1800.0, 0.0);
    s.space.kept.sats.push(orbit::Sat { id: 9, kind: Does::Relay, orbit: o, up: 0.0, until: f64::INFINITY });
    stand(&mut s, c, 40.0);
    assert_eq!(look(&mut s), (Can::Set, true));
}

/// The overview follows a launch: an empty gantry, what is missing, a satellite's planned orbit, the count, a pod under way and its cargo. It is what the
/// wire takes, its lines are short, and it stops with the view.
#[test]
fn the_map_shows_a_launch_from_start_to_end() {
    let (mut s, l, b) = pad(&[]);
    let c = control(&mut s, b, true);
    stand(&mut s, c, 1.5);
    l[0].send(ToServer::Launches { open: true, at: Some(b) });
    let see = |s: &mut Server, n: usize| {
        secs(s, n);
        let o = last(&l[0]).expect("told");
        assert!(o.fits(s.world.bodies.len()));
        for t in o.gantries.iter().flat_map(|g| &g.lacks).chain(o.weather.iter().map(|w| &w.0)).chain(&o.station) {
            assert!(t.chars().count() <= BRIEF, "{t}");
        }
        o
    };
    let o = see(&mut s, 1);
    assert_eq!((o.gantries[0].state, o.gantries[0].n, o.plan.is_none()), (State::Empty, 1, true));
    let luna = s.world.bodies.iter().position(|b| b.name == "Luna").unwrap() as u16;
    assert!(o.goals.iter().any(|g| g.to == luna) && o.goals.iter().all(|g| g.to != 0 && g.fuel > 0));
    fill(&mut s, b, &[("survey satellite", 1)]);
    let o = see(&mut s, 1);
    assert_eq!((o.gantries[0].state, o.gantries[0].load), (State::Lacks, Some(Does::Survey)));
    assert!(o.gantries[0].lacks.len() == 2 && o.plan.is_some_and(|p| p.id == orbit::PLANNED));
    l[0].send(ToServer::Gantry(b, Set::Knob(0)));
    assert!(see(&mut s, 1).gantries[0].shape.is_some());
    // (what a weather satellite says)
    let w = orbit::Orbit::polar(&s.world, 0, s.world.block_centre(b), 1800.0, 0.0);
    s.space.kept.sats.push(orbit::Sat { id: 9, kind: Does::Weather, orbit: w, up: 0.0, until: f64::INFINITY });
    assert!(!see(&mut s, 1).weather.is_empty());
    // a pod to a probe on Luna
    let probe = Block { body: luna, ..b };
    s.world.set_block(probe, BLOCKS.id("luna probe lander"));
    s.space.kept.probe = Some(probe);
    fill(&mut s, b, &[("supply pod", 1), ("carrier rocket", 1), ("propellant canister", 24), ("steel plate", 5)]);
    let o = see(&mut s, 3);
    assert!(matches!(o.gantries[0].state, State::Counts(1..=10)), "{:?}", o.gantries[0]);
    let o = see(&mut s, 12);
    let f = o.flights.first().expect("under way");
    assert!(f.from == b && f.to == luna && f.stacks == 1 && f.lands > s.world.time && f.lands - s.world.time < f.all as f64, "{f:?}");
    // (said too late, nothing waits any more: the next rocket still fills)
    l[0].send(ToServer::Gantry(b, Set::Now));
    s.tick();
    assert!(s.space.hand.is_empty());
    l[0].send(ToServer::Launches { open: false, at: None });
    s.tick();
    drain(&l[0]);
    secs(&mut s, 2);
    assert!(last(&l[0]).is_none());
}

/// A cargo route is picked and stopped on the map: its pods go to the pad picked though another has more room, wait while that is full, and go to any once it is
/// dug up; stopped, it stands ready and nothing leaves until it is let go. Both are in the save.
#[test]
fn a_route_is_stopped_and_its_pad_picked() {
    let (mut s, l, b) = pad(&[]);
    let c = control(&mut s, b, true);
    stand(&mut s, c, 1.5);
    let luna = s.world.bodies.iter().position(|b| b.name == "Luna").unwrap() as u16;
    let pads = [0, 5].map(|x| Block { body: luna, pos: b.pos + glam::IVec3::X * x, ..b });
    for p in pads {
        put(&mut s, p, "landing pad");
    }
    // (the first the emptier)
    let full = |s: &mut Server, p: Block, n: usize| fill(s, p, &vec![("stone", 1); n]);
    full(&mut s, pads[1], 5);
    // (the control's power comes up)
    secs(&mut s, 2);
    l[0].send(ToServer::Launches { open: true, at: Some(b) });
    let mut set = |s: &mut Server, x: Set| {
        l[0].send(ToServer::Gantry(b, x));
        secs(s, 1);
        last(&l[0]).unwrap()
    };
    // (no pad of another world, nor one that is not there)
    set(&mut s, Set::Pad(Some(b)));
    assert!(s.space.kept.to_pad.is_empty());
    set(&mut s, Set::Pause(true));
    let load = [("supply pod", 1), ("carrier rocket", 1), ("propellant canister", 24), ("stone", 64)];
    fill(&mut s, b, &load);
    let o = set(&mut s, Set::Pad(Some(pads[1])));
    assert_eq!((o.gantries[0].state, o.gantries[0].pad, o.pads.len()), (State::Paused, Some(pads[1]), 2));
    assert_eq!(crate::space::Kept::from_bytes(&s.space.kept.to_bytes()).unwrap(), s.space.kept);
    secs(&mut s, 15);
    assert_eq!(s.space.kept.launched, 0);
    set(&mut s, Set::Pause(false));
    set(&mut s, Set::Now);
    secs(&mut s, 12);
    assert_eq!(s.space.kept.launched, 1);
    let o = last(&l[0]).unwrap();
    assert_eq!((o.pads.iter().map(|p| p.coming).collect::<Vec<_>>(), o.gantries[0].route.is_some_and(|r| !r.stopped)), (vec![0, 1], true));
    let t = s.world.time;
    s.space.kept.flights[0].lands = t;
    secs(&mut s, 1);
    let held = |s: &Server, p: Block| s.chests.get(&key(p)).map_or(0, |v| v.iter().flatten().count());
    assert_eq!(pads.map(|p| held(&s, p)), [0, 7], "the pod and its rocket, and the stones on those there");
    // full, it waits for that one; dug up, any will do
    full(&mut s, pads[1], 20);
    fill(&mut s, b, &load);
    assert!(matches!(s.ready(b), crate::space::Ready::Lacks(_, w) if w[0].contains("Room on the landing pad")));
    s.note_space(&[(pads[1], AIR)]);
    assert!(s.space.kept.to_pad.is_empty() && matches!(s.ready(b), crate::space::Ready::Go(_)));
}

/// Gantries that picked a pad and ones that did not share the room: no more leave than all pads take, and a pod whose place is gone lands on any with room.
#[test]
fn picked_and_other_pods_share_the_room_of_the_pads() {
    let (mut s, _l, b) = pad(&[]);
    let luna = s.world.bodies.iter().position(|b| b.name == "Luna").unwrap() as u16;
    let pads = [0, 5].map(|x| Block { body: luna, pos: b.pos + glam::IVec3::X * x, ..b });
    let two = Block { pos: b.pos + glam::IVec3::X * 6, ..b };
    put(&mut s, two, "launch gantry");
    for p in pads {
        put(&mut s, p, "landing pad");
    }
    let load = [("supply pod", 1), ("carrier rocket", 1), ("propellant canister", 24), ("stone", 64)];
    fill(&mut s, pads[1], &[("stone", 1); 18]);
    fill(&mut s, two, &load);
    s.pick_pad(two, Some(pads[0]));
    let ok = |s: &Server| matches!(s.ready(two), crate::space::Ready::Go(_));
    assert!(ok(&s));
    let away = |s: &mut Server, g: Block| {
        let t = s.world.time;
        s.space.kept.flights.push(crate::space::Flight { kind: orbit::Does::Supply, gantry: g, to: luna, lands: t + 1e6, cargo: Vec::new() });
    };
    away(&mut s, b);
    assert!(!ok(&s), "the one that picked none has the only place");
    // one more all the same, as when a pad filled up with them on the way: whichever comes first lands there, and so does the next
    away(&mut s, two);
    let rockets = |s: &Server| s.chests.get(&key(pads[0])).map_or(0, |v| v.iter().flatten().filter(|s| Some(s.item) == ITEMS.named(orbit::ROCKET)).map(|s| s.n).sum::<u16>());
    for n in 1..3 {
        s.space.kept.flights[0].lands = s.world.time;
        secs(&mut s, 1);
        assert_eq!(rockets(&s), n);
    }
}

/// Every line a gantry can lack is short, whatever the world's name.
#[test]
fn what_a_gantry_lacks_fits_a_line() {
    let (mut s, _l, b) = pad(&[]);
    for load in orbit::PAYLOADS.iter() {
        for to in 0..s.world.bodies.len() as u16 {
            s.aim_gantry(b, to);
            fill(&mut s, b, &[(ITEMS.name(load.item), 1)]);
            let crate::space::Ready::Lacks(_, why) = s.ready(b) else { panic!("nothing in it") };
            for t in why {
                assert!(t.chars().count() <= BRIEF, "{t}");
            }
        }
    }
}

/// What the overview costs with a hundred gantries, all loaded: a second's look at them, for one player.
#[test]
#[ignore = "a measurement"]
fn a_hundred_gantries_cost() {
    let (mut s, _l, b) = pad(&[]);
    control(&mut s, b, true);
    for k in 0..100 {
        let g = Block { pos: b.pos + glam::IVec3::new(k % 10 * 3 - 15, k / 10 * 3 - 15, 0), ..b };
        put(&mut s, g, "launch gantry");
        fill(&mut s, g, &[("supply pod", 1), ("carrier rocket", 1), ("steel plate", 5)]);
    }
    let mut v: Vec<f64> = (0..20)
        .map(|_| {
            s.tick += 10;
            let t = std::time::Instant::now();
            s.see_launches(0, true, Some(b));
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    v.sort_by(f64::total_cmp);
    println!("{} gantries: {:.2} ms a look, {:.2} at the most", s.space.gantries.len(), v[10], v[19]);
}
