//! What each player did, counted (`crate::tally`).
use super::*;

/// Digging, building, walking, dying and the time go to who did it, by name, and through a save; another's stay their own.
#[test]
fn what_a_player_did_is_counted_and_kept() {
    let (mut s, links) = server_with(2);
    for (k, name) in ["Anna", "Ben"].into_iter().enumerate() {
        s.clients[k].player.name = name.into();
    }
    let l = &links[0];
    let (pole, under) = on_land(&s);
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    wait(&mut s, 1.0);
    let had = s.tallies.get("Anna").cloned().unwrap_or_default();
    let cell = Block { pos: under.pos + glam::IVec3::new(2, 0, 1), ..under };
    l.send(ToServer::Creative(true));
    let mut put = |s: &mut Server, seq: u32, m: u16| {
        l.send(ToServer::Edit { seq, shape: Shape::one(cell), material: m, put: None });
        wait(s, 0.5);
    };
    put(&mut s, 1, BLOCKS.id("planks"));
    put(&mut s, 2, AIR);
    // a door is one, not its two halves
    put(&mut s, 3, BLOCKS.id("wooden door"));
    put(&mut s, 4, AIR);
    // rubble was counted as it broke
    let rubble = (1..u16::MAX).find(|m| BLOCKS.get(*m).is_some_and(|d| d.rubble_of.is_some())).unwrap();
    s.world.set_block(cell, rubble);
    put(&mut s, 5, AIR);
    assert_eq!(s.world.block(cell), AIR);
    // four steps of half a metre on the ground, then one of a hundred: a teleport is no walk
    let feet = s.clients[0].phys.pos;
    let along = phys::tangent(DVec3::X, phys::up(&s.world, feet), DVec3::Y);
    s.events.clear();
    s.events.push(Event::Craft { recipe: "chest".into(), n: 3, by: s.clients[0].player.id });
    s.count_tallies();
    s.events.clear();
    s.clients[0].trod = None;
    for d in [0.0, 0.5, 1.0, 1.5, 2.0, 102.0] {
        s.clients[0].phys.pos = feet + along * d;
        s.clients[0].phys.on_ground = true;
        s.count_tallies();
    }
    s.clients[0].phys.pos = feet;
    l.send(ToServer::Creative(false));
    l.send(ToServer::Chat("/hurt 40".into()));
    wait(&mut s, 0.5);
    let t = s.tallies["Anna"].clone();
    assert_eq!((t.placed - had.placed, t.dug - had.dug, t.deaths - had.deaths), (2, 2, 1), "{t:?}");
    assert_eq!(t.made - had.made, 3);
    assert!((1.99..4.0).contains(&(t.walked - had.walked)), "{t:?}");
    assert!((3.0..4.0).contains(&(t.secs - had.secs)), "{t:?}");
    let b = &s.tallies["Ben"];
    assert_eq!((b.placed, b.dug, b.deaths), (0, 0, 0));
    drain(l);
    l.send(ToServer::Tally);
    s.tick();
    assert!(drain(l).into_iter().any(|m| matches!(m, ToClient::Tally(t) if t.placed == s.tallies["Anna"].placed)));
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.tallies, s.tallies);
}
