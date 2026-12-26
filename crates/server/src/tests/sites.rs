//! A ship brought down on the place its pilot picked on the map (ADR 0641, `server::sites`).
use super::ships::built;
use super::*;
use engine::landing::Spot;
use engine::site::Search;
use engine::ship::{Can, Way};
use engine::site::Told;

/// A ship at its cockpit on a full-size planet, its pilot in creative.
fn seated() -> (Server, Link<ToServer, ToClient>) {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(12288, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let helm = built(&mut s);
    l.send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1);
    // (its four tanks alone do not lift it far)
    s.ships[0].craft.tank *= 6.0;
    s.ships[0].flight.fuel = s.ships[0].craft.tank;
    (s, l)
}

/// Dry land some `far` m from the ship round body `b`, and where even ground is by it.
fn land(s: &Server, b: usize, from: DVec3, far: f64) -> (DVec3, DVec3) {
    let e = from.any_orthonormal_vector();
    (0..360)
        .map(|k| (glam::DQuat::from_axis_angle(from, k as f64 * 0.3) * glam::DQuat::from_axis_angle(e, far * (1.0 + k as f64 * 0.01) / s.world.bodies[b].radius)) * from)
        .find_map(|d| {
            let (at, what) = Search::new(b, d, engine::site::reach(glam::IVec3::splat(5))).step(&s.world, usize::MAX)?;
            (what == Spot::Even).then_some((d, at))
        })
        .expect("some even land")
}

/// Flies on until the ship is blocks again; the seconds it took.
fn down(s: &mut Server) -> f64 {
    let mut t = 0.0;
    while !s.ships.is_empty() && t < 900.0 {
        s.tick();
        t += 1.0 / TICK_HZ;
    }
    assert!(s.ships.is_empty(), "down after {t:.0} s");
    t
}

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ) as usize {
        s.tick();
    }
}

fn up(s: &Server) -> DVec3 {
    (s.clients[0].phys.pos - s.world.bodies[0].centre).normalize()
}

/// What its pilot was told of places since.
fn told(l: &Link<ToServer, ToClient>) -> (Vec<Option<(u16, DVec3)>>, Vec<Way>) {
    let (mut aims, mut ways) = Default::default();
    for m in drain(l) {
        match m {
            ToClient::Site(Told::Aim(a)) => Vec::push(&mut aims, a.map(|(b, d)| (b, DVec3::from_array(d)))),
            ToClient::Site(Told::Way(_, w)) => Vec::push(&mut ways, w),
            _ => {}
        }
    }
    (aims, ways)
}

/// From the ground to a place over the hill: down on the even ground by it, on its own fuel, and its pilot knows that place and that it is let go.
#[test]
fn a_ship_lands_where_its_pilot_pointed() {
    let (mut s, l) = seated();
    s.clients[0].creative = false;
    let r = s.world.bodies[0].radius;
    let (d, at) = land(&s, 0, up(&s), 1500.0);
    drain(&l);
    l.send(ToServer::Land { body: 0, dir: d.to_array(), go: true });
    run(&mut s, 5.0);
    assert_eq!(s.ships[0].to, Some(0));
    let aim = told(&l).0.last().copied().flatten().unwrap();
    assert!(aim.0 == 0 && aim.1.distance(at) * r < 0.01, "{} m", aim.1.distance(at) * r);
    let t = down(&mut s);
    s.tick();
    println!("{t:.0} s, {:.1} m off", up(&s).distance(at) * r);
    assert!(up(&s).distance(at) * r < 8.0 && s.sites.is_empty());
    assert_eq!(told(&l).0.last(), Some(&None));
}

/// On another world the ground is looked at once it is there: the ship stands on even ground, though the place pointed at is not.
#[test]
fn a_ship_lands_on_even_ground_of_another_world() {
    let (mut s, l) = seated();
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    let pick = DVec3::new(0.6, -0.8, 0.1).normalize();
    l.send(ToServer::Land { body: luna as u16, dir: pick.to_array(), go: true });
    s.tick();
    assert_eq!(s.ships[0].to, Some(luna as u16), "{:?}", drain(&l).last());
    down(&mut s);
    // (the place it was told last; looked for now, the ship itself stands in the way)
    let at = told(&l).0.into_iter().flatten().last().expect("a place").1;
    assert!(at.distance(pick) * s.world.bodies[luna].radius < engine::site::ROUND as f64 * 1.5);
    let here = s.clients[0].phys.pos - s.world.bodies[luna].centre;
    assert_eq!(s.world.nearest(s.clients[0].phys.pos), luna);
    let off = here.normalize().distance(at) * s.world.bodies[luna].radius;
    assert!(off < 8.0, "{off:.0} m off");
}

/// A trip on which nobody picked a place ends on even ground too: the nearest to where the ship comes in, though that is a slope.
#[test]
fn a_ship_nobody_gave_a_place_lands_on_even_ground() {
    let (mut s, l) = seated();
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    let b = s.world.bodies[luna].clone();
    let look = |s: &Server, d: DVec3| Search::new(luna, d, engine::site::reach(glam::IVec3::splat(5))).step(&s.world, usize::MAX).unwrap();
    let off = |a: DVec3, d: DVec3| a.distance(d) * b.radius;
    // a place that is no ground to stand on, with some by it
    let steep = (0..2000).map(|k| DVec3::new((k as f64 * 0.37).cos(), (k as f64 * 0.37).sin(), (k as f64 * 0.61).sin()).normalize()).find(|d| { let (at, what) = look(&s, *d); what == Spot::Even && off(at, *d) > 15.0 }).expect("a slope");
    let ship = s.ships[0].body;
    // (from as high as a trip to a world ends)
    let high = engine::ship::CLEAR - 500.0;
    let at = b.centre + steep * (b.radius + high);
    let by = at - std::mem::replace(&mut s.world.rigid.get_mut(ship).unwrap().pos, at);
    s.clients[0].phys.pos += by;
    (s.ships[0].landing, s.ships[0].flight.v, s.ships[0].launch, s.ships[0].flew, s.ships[0].still) = (true, DVec3::ZERO, Default::default(), true, 0.0);
    run(&mut s, 1.0);
    let (from, even) = { let (h, d) = s.ships[0].aim.expect("a place to land on"); (h, d) };
    assert_eq!(from as usize, luna);
    // (it falls with its engines as good as off, and nobody is shown a fire; braking they burn)
    run(&mut s, 8.0);
    assert!(s.ships[0].flight.burn < 0.05 && s.burns.is_empty(), "{} {:?}", s.ships[0].flight.burn, s.burns);
    let mut lit = false;
    while !s.ships.is_empty() && !lit {
        s.tick();
        lit = !s.burns.is_empty();
    }
    assert!(lit, "it came down without its engines");
    down(&mut s);
    let here = (s.clients[0].phys.pos - b.centre).normalize();
    println!("{:.0} m from where it came in, {:.1} m off", off(here, steep), off(here, even));
    assert!(off(here, even) < 8.0 && look(&s, even).1 != Spot::Lava, "{:?}", told(&l).0);
}

/// Naming a world alone brings a ship back to where its pilot last set off from there, after a load too; before that beside its probe; and a place
/// pointed at is what counts all the same.
#[test]
fn a_trip_without_a_place_ends_at_ones_base_or_probe() {
    let (mut s, l) = seated();
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap() as u16;
    let probe = s.world.air_over_ground(luna as usize, DVec3::new(-0.9, 0.3, 0.2).normalize());
    s.world.set_block(probe, BLOCKS.id("luna probe lander"));
    s.space.kept.probe = Some(probe);
    let there = |s: &Server, b: Block| (s.world.block_centre(b) - s.world.bodies[b.body as usize].centre).normalize();
    let go = |s: &mut Server, m: ToServer| {
        run(s, 0.3);
        drain(&l);
        l.send(m);
        s.tick();
        (s.ships[0].aim, chats(&drain(&l)))
    };
    let (aim, said) = go(&mut s, ToServer::Bound(Some(luna)));
    assert_eq!(aim.map(|a| a.0), Some(luna));
    assert!((aim.unwrap().1.distance(there(&s, probe)) * s.world.bodies[luna as usize].radius - 24.0).abs() < 1.0 && said.iter().any(|t| t.contains("beside the probe")), "{said:?}");
    // (it sets off from home, and that is remembered)
    let left = up(&s);
    assert!(s.known_place(0, 0).is_none());
    while !s.ships[0].launch.rising() {
        run(&mut s, 0.5);
    }
    let home = s.known_place(0, 0).expect("where it set off from").0;
    assert!(home.angle_between(left) * s.world.bodies[0].radius < 20.0);
    let base = DVec3::new(-0.2, 0.9, 0.3).normalize();
    s.left.insert((s.clients[0].player.name.clone(), luna), base);
    let (aim, said) = go(&mut s, ToServer::Bound(Some(luna)));
    assert!(aim == Some((luna, base)) && said.iter().any(|t| t.contains("where you left from")), "{aim:?} {said:?}");
    let pick = DVec3::new(0.6, -0.8, 0.1).normalize();
    assert!(go(&mut s, ToServer::Land { body: luna, dir: pick.to_array(), go: true }).0.unwrap().1.distance(pick) < 0.03);
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.left, s.left);
}

/// Asked first, the map knows what a place takes before the ship goes: minutes, or too little fuel, and nothing flies. Sent there all the same it stays.
#[test]
fn a_place_too_far_for_the_tanks_is_told_before() {
    let (mut s, l) = seated();
    s.clients[0].creative = false;
    let far = (-up(&s)).to_array();
    let near = land(&s, 0, up(&s), 900.0).0.to_array();
    drain(&l);
    let mut ask = |s: &mut Server, dir| {
        l.send(ToServer::Land { body: 0, dir, go: false });
        run(s, 0.3);
        told(&l).1.pop().expect("an answer")
    };
    let w = ask(&mut s, near);
    println!("{w:?}");
    assert!(w.can == Can::Go && w.short.contains("min"), "{w:?}");
    s.ships[0].flight.fuel = 5.0;
    let w = ask(&mut s, far);
    println!("{w:?}");
    assert!(w.can == Can::No && w.short == "Too little fuel" && w.say.len() <= 40, "{w:?}");
    assert!(s.ships[0].to.is_none() && s.ships[0].aim.is_none());
    l.send(ToServer::Land { body: 0, dir: far, go: true });
    run(&mut s, 0.3);
    assert!(s.ships[0].to.is_none() && s.sites.is_empty() && told(&l).0.is_empty());
}

/// No place out of nowhere: another trip, a hand on the stick, a bad direction or nobody at a helm leaves none.
#[test]
fn a_place_is_let_go_with_the_autopilot() {
    let (mut s, l) = seated();
    for dir in [[f64::NAN, 0.0, 1.0], [0.0; 3], [1e300, 0.0, 0.0]] {
        l.send(ToServer::Land { body: 0, dir, go: true });
    }
    l.send(ToServer::Land { body: 9999, dir: [0.0, 0.0, 1.0], go: true });
    s.tick();
    assert!(s.sites.is_empty() && s.ships[0].to.is_none());
    let pick = |s: &mut Server| {
        run(s, 0.3);
        l.send(ToServer::Land { body: 0, dir: land(s, 0, up(s), 900.0).0.to_array(), go: true });
        s.tick();
        assert_eq!((s.ships[0].to, s.sites.len()), (Some(0), 1));
    };
    pick(&mut s);
    run(&mut s, 0.3);
    l.send(ToServer::Bound(None));
    run(&mut s, 0.3);
    assert!(s.sites.is_empty() && s.ships[0].to.is_none());
    pick(&mut s);
    run(&mut s, 25.0);
    l.send(ToServer::Input(Input { mv: [1.0, 0.0], ..Default::default() }));
    run(&mut s, 0.2);
    assert!(s.sites.is_empty() && s.ships[0].to.is_none() && s.ships[0].cross.is_none());
}
