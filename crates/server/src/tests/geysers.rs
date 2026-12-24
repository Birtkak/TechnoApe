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
    let put = [(0, 0, 0, "fuel works"), (0, 1, 0, "plastic works"), (1, 0, 0, "copper cable"), (1, 1, 0, "copper cable"), (2, 0, 0, "geyser turbine")];
    let run = |lake: bool| {
        let (mut s, l) = server_with(1);
        let b = machines_at(&mut s, &l[0], &put);
        let mut world = World::new(256, 32, 1);
        let r = s.world.block_centre(b[4]) - s.world.bodies[0].centre;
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
                f.slots[IN + k] = Some(Stack::new(ITEMS.named(n).unwrap(), *m));
            }
            f
        };
        s.furnaces.insert(key(b[0]), load(&[("stained ice", 2), ("empty canister", 32)]));
        s.furnaces.insert(key(b[1]), load(&[("soot sand", 4)]));
        wait(&mut s, 60.0);
        for k in [0, 1] {
            println!("lake {lake}: share {} turbine {} {:?}", s.elec.share(key(b[k])), s.geyser_share(b[4]), s.furnaces[&key(b[k])]);
        }
        [0, 1].map(|k| s.furnaces[&key(b[k])].slots[OUT].map_or((String::new(), 0), |o| (ITEMS.name(o.item).to_string(), o.n)))
    };
    let plastic = ("plastic".to_string(), 64);
    assert_eq!(run(false), [(String::new(), 0), plastic.clone()]);
    assert_eq!(run(true), [("propellant canister".to_string(), 32), plastic]);
}

/// A machine with `n` empty tanks to fill.
fn tanks(n: u16) -> Furnace {
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(ITEMS.named("empty tank").unwrap(), n));
    f
}
