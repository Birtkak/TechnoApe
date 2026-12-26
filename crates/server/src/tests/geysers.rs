//! ADR 0652 The machines of Neptune's and Uranus's moons: the geyser turbine (`server::geysers`) and the ammonia radiator (`cooling`).
use super::power::machines_at;
use engine::furnace::{Furnace, IN, OUT};
use super::*;

/// A geyser turbine gives its 200 kW in a geyser's mouth, through its rests too; a second one on it takes half; one beside it nothing.
#[test]
fn turbines_share_the_geyser_they_stand_on() {
    let put = [(0, 0, 0, "geyser turbine"), (1, 0, 0, "geyser turbine"), (9, 0, 0, "geyser turbine")];
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &put);
    assert_eq!(b.iter().map(|b| s.geyser_share(*b)).collect::<Vec<_>>(), [0.0; 3], "no geyser at home");
    let r = s.world.block_centre(b[0]) - s.world.bodies[0].centre;
    let mouth = r.normalize();
    let jet = engine::geysers::Jet { mouth, foot: r.length() - 0.5, wind: mouth.any_orthonormal_vector(), lean: 0.1, wide: 5.0, flare: 0.09, high: 160.0, speed: 26.0, period: 75.0, blow: 30.0, phase: 0.0 };
    // the same place in a world with a geyser under it
    let mut world = World::new(256, 32, 1);
    world.body_mut(0).jets = [jet].into();
    let (tx, rx) = channel();
    let mut s = Server::with_world(world, 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    assert_eq!(machines_at(&mut s, &l, &put), b);
    assert_eq!(b.iter().map(|b| s.geyser_share(*b)).collect::<Vec<_>>(), [0.5, 0.5, 0.0]);
    assert_eq!(b.iter().map(|b| s.stands_still(*b).map(|w| w.0)).collect::<Vec<_>>(), [None, None, Some(engine::factory::Why::NoGeyser)], "one off it says what it needs");
    // what it stands for on the wire: a heater beside it runs at full power, blow or rest
    let h = Block { pos: b[0].pos - glam::IVec3::X, ..b[0] };
    s.world.set_block(h, BLOCKS.id("electric heater"));
    s.note_power(&[(h, BLOCKS.id("electric heater"))]);
    for _ in 0..4 {
        wait(&mut s, 20.0);
        assert_eq!(s.elec.share(key(h)), 1.0, "at {} s", s.world.time);
    }
}

/// A plume catcher fills a tank with water by a jet's blow alone, with no wire; two on one jet take twice as long, one beside it does nothing.
#[test]
fn a_plume_catcher_fills_tanks_on_a_jet_alone() {
    let run = |put: &[(i32, i32, i32, &str)], secs: f32| {
        let (mut s, l) = server_with(1);
        let b = machines_at(&mut s, &l[0], put);
        let r = s.world.block_centre(b[0]) - s.world.bodies[0].centre;
        let mouth = r.normalize();
        let jet = engine::geysers::Jet { mouth, foot: r.length() - 0.5, wind: mouth.any_orthonormal_vector(), lean: 0.1, wide: 5.0, flare: 0.09, high: 300.0, speed: 33.0, period: 90.0, blow: 62.0, phase: 0.0 };
        // the same place in a world with a jet under it
        let mut world = World::new(256, 32, 1);
        world.body_mut(0).jets = [jet].into();
        let (tx, rx) = channel();
        let mut s = Server::with_world(world, 1, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        l.send(ToServer::hello("ape".into()));
        s.tick();
        assert_eq!(machines_at(&mut s, &l, put), b);
        for b in &b {
            s.furnaces.insert(key(*b), tanks(4));
        }
        wait(&mut s, secs);
        b.iter().map(|b| s.furnaces[&key(*b)].slots[OUT].map_or(0, |o| o.n)).collect::<Vec<_>>()
    };
    let (one, by, two) = ((0, 0, 0, "plume catcher"), (9, 0, 0, "plume catcher"), (1, 0, 0, "plume catcher"));
    assert_eq!(run(&[one, by], 18.0), [1, 0]);
    assert_eq!(run(&[one, two], 18.0), [0, 0]);
    assert_eq!(run(&[one, two], 34.0), [1, 1]);
}

/// A methane pump with power fills tanks where liquid methane touches it, and stands idle on dry ground.
#[test]
fn a_methane_pump_drinks_from_a_lake() {
    let put = [(0, 0, 0, "methane pump"), (1, 0, 0, "copper cable"), (2, 0, 0, "electric flywheel")];
    let run = |lake: bool| {
        let (mut s, mut l) = server_with(1);
        let b = machines_at(&mut s, &l[0], &put);
        let methane = engine::fluids::FLUIDS.now().kind("methane").unwrap();
        if lake {
            // the same place in a world whose low ground is a lake that reaches over the pump
            let mut world = World::new(256, 32, 1);
            world.body_mut(0).lakes = Some((b[0].pos.z as f64 + 2.0, methane));
            let (tx, rx) = channel();
            s = Server::with_world(world, 1, rx);
            let (link, sv) = local();
            tx.send(sv).unwrap();
            link.send(ToServer::hello("ape".into()));
            s.tick();
            l = vec![link];
            assert_eq!(machines_at(&mut s, &l[0], &put), b);
        }
        s.furnaces.insert(key(b[0]), tanks(4));
        let full: Vec<(Block, f64)> = b[2..].iter().map(|c| (*c, 9.0e6)).collect();
        s.restore_charges(&full);
        let over = Block { pos: b[0].pos + glam::IVec3::Z, ..b[0] };
        for _ in 0..80 {
            if !lake {
                // (a bucket's worth poured on it is no lake)
                let World { bodies, edits, water, time, .. } = &mut s.world;
                let g = engine::world::Solid::at(bodies, edits, *time);
                water.regap(&g, World::col(over));
                water.pour_kind(&g, World::col(over), over.pos.z, engine::liquid::U / 2, methane);
            }
            wait(&mut s, 0.5);
        }
        let f = &s.furnaces[&key(b[0])];
        f.slots[OUT].map_or(0, |o| o.n)
    };
    assert_eq!(run(false), 0);
    assert_eq!(run(true), 1, "a full tank fills its slot");
}

/// Titan's two works: the fuel works by a methane lake makes sixteen canisters a load from ice, the plastic works 32 plastic from soot sand,
/// each on power alone; on dry ground the fuel works stands idle.
#[test]
fn titans_works_make_a_fleets_fuel_and_plastic() {
    let put = [(0, 0, 0, "fuel works"), (2, 0, 0, "plastic works"), (1, 0, 0, "geyser turbine")];
    let run = |lake: bool| {
        let (mut s, l) = server_with(1);
        let b = machines_at(&mut s, &l[0], &put);
        let mut world = World::new(256, 32, 1);
        let r = s.world.block_centre(b[2]) - s.world.bodies[0].centre;
        let mouth = r.normalize();
        world.body_mut(0).jets = [engine::geysers::Jet { mouth, foot: r.length() - 0.5, wind: mouth.any_orthonormal_vector(), lean: 0.1, wide: 5.0, flare: 0.09, high: 160.0, speed: 26.0, period: 75.0, blow: 30.0, phase: 0.0 }].into();
        if lake {
            world.body_mut(0).lakes = Some((b[0].pos.z as f64 + 2.0, engine::fluids::FLUIDS.now().kind("methane").unwrap()));
        }
        let (tx, rx) = channel();
        let mut s = Server::with_world(world, 1, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        l.send(ToServer::hello("ape".into()));
        s.tick();
        assert_eq!(machines_at(&mut s, &l, &put), b);
        let load = |things: &[(&str, u16)]| {
            let mut f = Furnace::default();
            for (k, (n, m)) in things.iter().enumerate() {
                f.slots[engine::furnace::INS[k]] = Some(Stack::new(ITEMS.named(n).unwrap(), *m));
            }
            f
        };
        s.furnaces.insert(key(b[0]), load(&[("stained ice", 1), ("empty canister", 16)]));
        s.furnaces.insert(key(b[1]), load(&[("soot sand", 4)]));
        wait(&mut s, 60.0);
        [0, 1].map(|k| s.furnaces[&key(b[k])].slots[OUT].map_or((String::new(), 0), |o| (ITEMS.name(o.item).to_string(), o.n)))
    };
    let plastic = ("plastic".to_string(), 64);
    assert_eq!(run(false), [(String::new(), 0), plastic.clone()]);
    assert_eq!(run(true), [("propellant canister".to_string(), 16), plastic]);
}

/// A geyser whose mouth is at `at`, blowing 30 s in every 75 from `wait` s from now, its gas `speed` m/s fast.
fn geyser(s: &mut Server, at: DVec3, speed: f64, wait: f64) -> engine::geysers::Jet {
    let r = at - s.world.bodies[0].centre;
    let mouth = r.normalize();
    let jet = engine::geysers::Jet { mouth, foot: r.length(), wind: mouth.any_orthonormal_vector(), lean: 0.06, wide: 6.5, flare: 0.12, high: 160.0, speed, period: 75.0, blow: 30.0, phase: 0.0 };
    let jet = engine::geysers::Jet { phase: -(s.world.time + wait), ..jet };
    // (a worker may still hold the body)
    for _ in 0..200 {
        if std::sync::Arc::strong_count(&s.world.bodies) == 1 && std::sync::Arc::strong_count(&s.world.bodies[0]) == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    s.world.body_mut(0).jets = [jet].into();
    jet
}

/// What lies in a geyser's mouth, asleep, is thrown high up as it blows and comes down clear of it; what lies beside it stays.
#[test]
fn a_geyser_throws_what_lies_in_it() {
    let (mut s, _l) = server_with(1);
    let (p, _) = on_land(&s);
    let up = phys::up(&s.world, p);
    let side = up.any_orthonormal_vector();
    // (a floor of stone, level)
    let mid = s.world.block_at(p + up * 12.0);
    for (x, y) in (-24..=24).flat_map(|x| (-24..=24).map(move |y| (x, y))) {
        s.world.set_block(Block { pos: mid.pos + glam::IVec3::new(x, y, -1), ..mid }, BLOCKS.id("stone"));
    }
    let floor = s.world.block_centre(mid) - up * 0.5;
    let dirt = |n| Stack::new(BLOCKS.id("dirt"), n);
    let put = |s: &mut Server, off: f64| s.let_go(floor + side * off + up * 0.6, DVec3::ZERO, vec![dirt(3)], (0, 0), 0)[0];
    let (inside, beside) = (put(&mut s, 2.5), put(&mut s, 14.0));
    wait(&mut s, 6.0);
    assert!([inside, beside].iter().all(|i| s.world.rigid.get(*i).unwrap().asleep), "they lie");
    let jet = geyser(&mut s, floor, 40.0, 5.0);
    let place = |s: &Server, i: u32| jet.place(s.world.rigid.get(i).unwrap().pos - s.world.bodies[0].centre);
    wait(&mut s, 4.0);
    assert!(place(&s, inside).1 < 1.0, "it waits for the blow");
    let was = s.world.rigid.get(beside).unwrap().pos;
    let mut top = 0.0f64;
    for _ in 0..40 {
        wait(&mut s, 1.0);
        top = top.max(place(&s, inside).1);
    }
    let (r, up_m) = place(&s, inside);
    println!("{top:.0} m up, down {r:.0} m from the middle");
    assert!(top > 12.0 && r > 8.0 && up_m < 5.0, "{top:.0} m up, {r:.1} m off, {up_m:.1} m");
    assert_eq!(s.world.rigid.get(beside).unwrap().pos, was, "what lies beside it stays");
}

/// A ship that came down on a mouth stays one body, its crew are warned, and the blow throws it, pilot or not; it comes down whole beside it.
#[test]
fn a_geyser_throws_a_ship() {
    for manned in [true, false] {
        let (mut s, l) = server_with(2);
        let helm = super::ships::built(&mut s);
        let floor = s.world.block_centre(helm);
        let up = phys::up(&s.world, floor);
        let floor = floor - up * 2.5;
        l[0].send(ToServer::Use(helm));
        s.tick();
        assert_eq!(s.ships.len(), 1);
        // (one that has landed: no lift-off waits, and it would settle)
        let k = &mut s.ships[0];
        (k.flew, k.launch, k.still) = (true, Default::default(), 0.05);
        // (strong enough for this ship at Terra's pull)
        let jet = geyser(&mut s, floor, 90.0, 6.0);
        drain(&l[0]);
        wait(&mut s, 5.0);
        assert_eq!(s.ships.len(), 1, "it does not settle on a mouth");
        let told: Vec<String> = drain(&l[0]).into_iter().filter_map(|m| m.told()).collect();
        assert!(told.iter().any(|t| t.contains("geyser")), "{told:?}");
        if !manned {
            s.ships[0].pilot = None;
        }
        let mut top = 0.0f64;
        for _ in 0..30 {
            wait(&mut s, 1.0);
            // (down again beside the mouth, one with nobody at its helm turns to blocks as any other)
            let Some(k) = s.ships.first() else { break };
            let b = s.world.rigid.get(k.body).unwrap();
            top = top.max(jet.place(b.pos - s.world.bodies[0].centre).1);
        }
        println!("manned {manned}: {top:.0} m up, {} ships", s.ships.len());
        assert!(manned || s.ships.is_empty(), "it stands beside the geyser");
        assert!(top > 25.0, "manned {manned}: {top:.0} m");
        assert!(s.clients.iter().all(|c| c.vitals.dead.is_none()));
    }
}

/// A machine with `n` empty tanks to fill.
fn tanks(n: u16) -> Furnace {
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(ITEMS.named("empty tank").unwrap(), n));
    f
}
