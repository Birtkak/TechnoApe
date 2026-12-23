//! [draft] The machines of Neptune's and Uranus's moons: the geyser turbine (`server::geysers`) and the ammonia radiator (`cooling`).
use super::power::machines_at;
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
