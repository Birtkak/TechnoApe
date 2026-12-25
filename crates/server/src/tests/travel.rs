use super::*;

#[test]
fn goto_takes_a_player_to_the_bodies_and_the_sun() {
    let (mut s, links) = server_with(1);
    let me = |s: &Server| s.clients[0].phys.pos;
    for (to, body) in [("Luna", 1), ("home", 0), ("luna", 1), ("terra", 0)] {
        links[0].send(ToServer::Chat(format!("/goto {to}")));
        s.tick();
        let b = &s.world.bodies[body];
        let r = (me(&s) - b.centre).length();
        assert!((r - b.top((me(&s) - b.centre) / r)).abs() < 3.0, "{to}: {r}");
        assert!(!phys::inside(&s.world, &s.clients[0].phys));
    }
    links[0].send(ToServer::Chat("/goto sun".into()));
    s.tick();
    assert!(me(&s).distance(s.world.bodies[0].spawn_point()) < 3.0, "survival stays");
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/goto sun".into()));
    s.tick();
    let x = s.world.to_inertial(me(&s));
    let d = (x - s.world.sky.sun(s.world.time)).length() / s.world.sky.sun_radius;
    assert!((d - SUN_VIEW).abs() < 0.1, "{d} sun radii away");
    let got: Vec<ToClient> = drain(&links[0]);
    for line in ["gone to the sun", "gone to Luna", "gone to Terra"] {
        assert!(got.iter().any(|m| m.told().is_some_and(|t| t == line)), "{line}");
    }
}

/// Where `/goto` comes down on an airless moon is wherever the sun stands well: a standing shape there is stood on, not in.
#[test]
fn goto_a_moon_stands_on_its_boulders_not_in_them() {
    let mut s = server_with(1).0;
    let i = engine::bodies::find("puck").unwrap();
    s.load_all();
    let mut on = 0;
    for k in 0..400 {
        s.world.time = 37.0 * k as f64;
        let (p, _) = s.goto("puck").unwrap();
        assert!(!phys::blocked(&s.world, p), "in the rock at time {}", s.world.time);
        let b = &s.world.bodies[i];
        on += ((p - b.centre).length() > b.top((p - b.centre).normalize()) + 1.5) as i32;
    }
    assert!(on > 0, "none of the 400 places had a shape on it");
}

/// Between two worlds a player is in no body's frame: /erupt answers there, and the server goes on.
#[test]
fn erupt_between_two_worlds_answers() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::Chat("/playmode creative".into()));
    s.tick();
    let x = |i: usize| s.world.pose(i, s.world.time).centre;
    let (p, f) = s.world.locate(x(0).lerp(x(2), 0.5));
    assert_eq!(f, engine::world::INERTIAL);
    s.put(0, p, DVec3::X);
    for to in ["/erupt", "/erupt go"] {
        links[0].send(ToServer::Chat(to.into()));
        s.tick();
        assert!(drain(&links[0]).iter().any(|m| m.told().is_some_and(|t| t.contains("nothing erupts"))), "{to}");
    }
}

/// Far over a world, still in its frame, there are no cells to put a wind turbine in: /windmill says so (it stopped the server).
#[test]
fn windmill_far_over_a_world_answers() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::Chat("/playmode creative".into()));
    s.tick();
    let x = |i: usize| s.world.pose(i, s.world.time).centre;
    let (p, f) = s.world.locate(x(0).lerp(x(1), 0.5));
    assert_eq!(f, 0, "half way to Luna is still Terra's");
    s.put(0, p, DVec3::X);
    drain(&l);
    l.send(ToServer::Chat("/windmill".into()));
    s.tick();
    assert!(drain(&l).iter().any(|m| m.told().is_some_and(|t| t.contains("oo high up"))));
}

/// /goto x,y,z (bugs/2026-11-25_20-15-07, a click on a place in the chat): creative stands on Terra's ground
/// over that direction; survival stays.
#[test]
fn goto_a_place_stands_creative_on_the_ground_there() {
    let (mut s, links) = server_with(1);
    let me = |s: &Server| s.clients[0].phys.pos;
    let d = (s.world.bodies[0].spawn + s.world.bodies[0].spawn.any_orthonormal_vector() * 0.05).normalize();
    let to = format!("/goto {:.3},{:.3},{:.3}", d.x, d.y, d.z);
    links[0].send(ToServer::Chat(to.clone()));
    s.tick();
    let b = &s.world.bodies[0];
    assert!(((me(&s) - b.centre).normalize() - b.spawn.normalize()).length() < 0.01, "survival stays");
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat(to));
    s.tick();
    let b = &s.world.bodies[0];
    let r = me(&s) - b.centre;
    assert!((r.normalize() - d).length() < 1e-3, "{r}");
    assert!((r.length() - b.top(r.normalize())).abs() < 3.0, "on the ground: {}", r.length() - b.top(r.normalize()));
    assert!(!phys::inside(&s.world, &s.clients[0].phys));
    let got: Vec<ToClient> = drain(&links[0]);
    assert!(got.iter().any(|m| m.told().is_some_and(|t| t.starts_with("going to a place is creative's"))));
    assert!(got.iter().any(|m| m.told().is_some_and(|t| t.starts_with("gone to ") && t.ends_with("on Terra"))));
}

/// What is let go in the giant's air sinks out of sight and is gone, and a dead player is told; nothing is poured there.
#[test]
fn a_death_in_the_giants_air_takes_its_things_down() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    l.send(ToServer::Chat("/goto jupiter".into()));
    l.send(ToServer::Chat("/playmode survival".into()));
    for _ in 0..60 {
        s.tick();
    }
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), 3);
    l.send(ToServer::Chat("/give oak_log 5".into()));
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    assert!(s.clients[0].vitals.dead.is_some(), "dead");
    l.send(ToServer::Respawn);
    s.tick();
    let pile = |s: &Server| s.world.rigid.list.iter().find_map(|b| b.loose.and(s.world.deep_at(b.pos))).map(|a| a.over);
    let from = pile(&s).expect("a pile in the giant's air");
    wait(&mut s, 2.0);
    assert!(pile(&s).unwrap() < from - 20.0, "it sinks: {from} to {:?}", pile(&s));
    drain(&l);
    wait(&mut s, 80.0);
    assert_eq!(pile(&s), None);
    assert!(drain(&l).iter().any(|m| m.told().is_some_and(|t| t.contains("It sank into Jupiter"))));
    assert_eq!(s.item_ledger(), [], "what sank is booked as gone");
    l.send(ToServer::Chat("/playmode creative".into()));
    l.send(ToServer::Chat("/goto jupiter".into()));
    s.tick();
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), 3);
    let at = s.world.block_at(s.clients[0].phys.pos);
    let made = s.made;
    assert!(!s.bucket(0, at, false), "no water is poured on a gas body");
    assert_eq!(s.made, made);
}

/// A new world welcomes with the giant; /goto jupiter lets the player go over its clouds, in its frame, and it sinks into them; nothing
/// can be dug or placed there; the save keeps the giant as columns and no map, and loads again with the player where it was.
#[test]
fn goto_jupiter_sinks_into_its_clouds_and_saves() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let welcome = drain(&c).into_iter().find_map(|m| if let ToClient::Welcome { bodies, gen, .. } = m { Some((bodies, gen)) } else { None }).unwrap();
    assert_eq!(welcome.0[3], (256 * 11, None), "the giant: its columns' worth of radius and no map");
    assert!(engine::bodies::known_bodies(welcome.0.len(), welcome.1).is_ok());
    c.send(ToServer::Chat("/goto jupiter".into()));
    c.send(ToServer::Input(Input::default())); // walking, so the server steps the fall
    let over = |s: &Server| s.world.deep_at(s.clients[0].phys.pos).unwrap().over;
    s.tick();
    let first = over(&s);
    wait(&mut s, 2.0);
    let got = drain(&c);
    assert!(got.iter().any(|m| m.told().is_some_and(|t| t == "gone to Jupiter")), "{got:?}");
    assert!((250.0..310.0).contains(&first) && over(&s) < first - 50.0 && !s.clients[0].phys.on_ground, "{first} to {}", over(&s));
    wait(&mut s, 10.0);
    assert!(over(&s) < 0.0, "in the clouds: {}", over(&s));
    let got = drain(&c);
    assert!(got.iter().any(|m| m.told().is_some_and(|t| t.starts_with("Clouds of ammonia ice"))));
    // nothing to dig or place: /place under the feet does nothing
    c.send(ToServer::Chat("/place stone".into()));
    s.tick();
    assert_eq!(s.world.edit_count, 0);
    let save = s.snapshot();
    assert_eq!((save.gen, save.bodies.len(), save.bodies[3]), (engine::world::GENERATION, welcome.0.len(), (256 * 11, None)));
    let back = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.bodies.len(), welcome.0.len());
    for p in &save.players {
        let at = glam::DVec3::from_array(p.pos);
        assert_eq!(back.world.frame_at(at), 3, "{}", p.name);
        assert!(!phys::blocked(&back.world, at));
    }
}

/// A creative player goes as deep as they like, to the bed, and is told what they come to; a survival player may not jump there.
#[test]
fn a_creative_player_sees_every_layer() {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(6144, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let mut said = |s: &mut Server, m: &str| {
        l.send(ToServer::Chat(m.into()));
        l.send(ToServer::Input(Input { fly: 1.0, ..Input::default() }));
        wait(s, 1.0);
        drain(&l).into_iter().filter_map(|m| m.told()).collect::<Vec<_>>().join("\n")
    };
    said(&mut s, "/playmode survival");
    assert!(said(&mut s, "/goto jupiter -7900").contains("creative's") && said(&mut s, "/goto jupiter storm").contains("creative's"));
    for mode in ["creative", "spectator"] {
        said(&mut s, &format!("/playmode {mode}"));
        for (to, sees) in [("jupiter -7900", "Helium rain. "), ("jupiter -10000", "Metallic hydrogen. "), ("jupiter -99999", "The core. "), ("neptune -4400", "Diamond rain. "), ("uranus -99999", "Hot black ice. ")] {
            let got = said(&mut s, &format!("/goto {to}"));
            assert!(got.contains(sees) && got.contains("million bar"), "{mode}, {to}: {got}");
        }
        let (w, p) = (&s.world, s.clients[0].phys.pos);
        let uranus = w.find("uranus").unwrap();
        assert!((p.distance(w.bodies[uranus].centre) - w.gas_floor(uranus)).abs() < 5.0, "{mode}: on the ice");
        assert!(said(&mut s, "/goto jupiter storm").contains("the great storm of Jupiter"));
        let deep = s.world.deep_at(s.clients[0].phys.pos).unwrap();
        assert!(deep.body == 3 && deep.rage > 0.9 && s.world.storm_way(3).unwrap().dot((s.clients[0].phys.pos - s.world.bodies[3].centre).normalize()) > 0.99, "{mode}: {deep:?}");
        said(&mut s, "/goto jupiter");
    }
}

/// How long the giant's air leaves an ape: bare some seconds, in a space suit until it is crushed at what the suit holds, in a hard suit
/// far deeper.
#[test]
fn a_suit_says_how_deep_an_ape_gets() {
    let mut deep = Vec::new();
    for suit in [None, Some("space suit"), Some("hard suit")] {
        let (tx, rx) = channel();
        let mut s = Server::with_world(World::with_grid(6144, 256, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        l.send(ToServer::hello("ape".into()));
        s.tick();
        l.send(ToServer::Chat("/goto jupiter".into()));
        l.send(ToServer::Chat("/playmode survival".into()));
        l.send(ToServer::Input(Input::default()));
        s.clients[0].slots[engine::items::WEAR_AT + 1] = suit.map(|n| Stack::new(ITEMS.named(n).unwrap(), 1));
        let (mut t, mut last) = (0.0, 0.0);
        while s.clients[0].vitals.dead.is_none() && t < 600.0 {
            wait(&mut s, 0.5);
            t += 0.5;
            last = s.world.deep_at(s.clients[0].phys.pos).map_or(0.0, |a| a.pa / 1e5);
        }
        println!("{suit:?}: {t} s, {last:.1} bar, {:?}; {:?}", s.clients[0].vitals.dead, drain(&l).iter().filter_map(|m| m.told()).collect::<Vec<_>>());
        deep.push((t, last));
    }
    assert!(deep[0].0 < 30.0 && deep[0].1 < 3.0, "{deep:?}");
    assert!((40.0..200.0).contains(&deep[1].0) && deep[1].1 < 40.0, "{deep:?}");
    assert!(deep[2].0 > 1.5 * deep[1].0 && (40.0..200.0).contains(&deep[2].1), "{deep:?}");
}

/// Step 6b: on a new server Mars is a stub (its hash in the welcome, no map). `/goto mars` says its ground is loading;
/// ticks never wait, even with rayon's pool held; once the ground is in (on its own thread) the player stands on Mars.
/// The recording replays to the same hash.
#[test]
fn goto_mars_waits_for_its_ground_off_the_tick_and_replays() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let rec = std::env::temp_dir().join(format!("technoape-lazy-{}.rec", std::process::id()));
    s.record(&rec).unwrap();
    assert!(!s.world.loaded(2) && s.world.bodies[2].map().is_none() && s.world.loader(2).is_some(), "Mars a stub at the start");
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    let welcome = drain(&c).into_iter().find_map(|m| if let ToClient::Welcome { bodies, .. } = m { Some(bodies) } else { None }).unwrap();
    assert_eq!(welcome[2].1, s.world.map_hash(2), "the welcome says Mars's hash");
    assert!(welcome[2].1.is_some());
    let before = s.clients[0].phys.pos;
    // every pool thread waits on a gate while Mars loads: the ticks still end
    let held = hold_pool();
    c.send(ToServer::Chat("/goto mars".into()));
    let (done_tx, done) = channel();
    let t = std::thread::spawn(move || {
        for _ in 0..5 {
            s.tick();
        }
        done_tx.send(()).unwrap();
        s
    });
    let ended = done.recv_timeout(std::time::Duration::from_secs(10)).is_ok();
    drop(held);
    let mut s = t.join().unwrap();
    assert!(ended, "a tick waited on the global pool while Mars loaded");
    let got = drain(&c);
    assert!(got.iter().any(|m| m.told().is_some_and(|t| t == "going to Mars: its ground is loading")), "{got:?}");
    // (the ground loads on its own thread, not the gated pool: a fast load can land within these ticks and send the
    // player on, so "waits" holds only while Mars is still out)
    assert!(s.world.loaded(2) || s.clients[0].phys.pos.distance(before) < 1.0, "the player waits where it was");
    let t0 = std::time::Instant::now();
    while !s.world.loaded(2) {
        assert!(t0.elapsed().as_secs() < 120, "Mars never came in");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for _ in 0..60 {
        s.tick();
    }
    // (a fast load sends "gone" within the first ticks, in the drain above)
    let got: Vec<_> = got.into_iter().chain(drain(&c)).collect();
    assert!(got.iter().any(|m| m.told().is_some_and(|t| t == "gone to Mars")), "{got:?}");
    let (w, me) = (&s.world, s.clients[0].phys);
    let m = &w.bodies[2];
    let over = (me.pos - m.centre).length() - m.top((me.pos - m.centre).normalize());
    assert!(w.frame_at(me.pos) == 2 && over.abs() < 3.0 && !phys::inside(w, &me), "{over} m over Mars's ground");
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    // (its checkpoints, every CHECK_EVERY ticks, hash the players too: the last ones are on Mars)
    assert!(r.server.world.loaded(2), "the replay put Mars in");
    assert_eq!((r.diverged, r.server.world.hash()), (None, s.world.hash()));
    assert!(r.checks >= 3, "{} checks", r.checks);
    let at = |s: &Server| s.clients.iter().map(|c| s.world.frame_at(c.phys.pos)).collect::<Vec<_>>();
    assert_eq!(at(&r.server), vec![2], "the replayed player is on Mars too");
}

/// Step 6c: a generation 7 world welcomes with five bodies, the giant's icy moon a stub; `/goto callisto` waits for its
/// ground off the tick, then stands the player on it; a save keeps it. A generation 6 world still welcomes with four.
#[test]
fn goto_callisto_waits_for_its_ground_and_leaves_the_player_on_it() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    assert!(!s.world.loaded(4) && s.world.loader(4).is_some(), "the icy moon a stub at the start");
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    let welcome = drain(&c).into_iter().find_map(|m| if let ToClient::Welcome { bodies, gen, .. } = m { Some((bodies, gen)) } else { None }).unwrap();
    assert_eq!((welcome.0.len(), welcome.1), (ALL, engine::world::GENERATION));
    assert_eq!((welcome.0[4].0, welcome.0[4].1), (64, s.world.map_hash(4)));
    assert!(welcome.0[4].1.is_some() && engine::bodies::known_bodies(ALL, engine::world::GENERATION).is_ok());
    c.send(ToServer::Chat("/goto callisto".into()));
    s.tick();
    let got = drain(&c);
    assert!(got.iter().any(|m| m.told().is_some_and(|t| t == "going to Callisto: its ground is loading")) || s.world.loaded(4), "{got:?}");
    let t0 = std::time::Instant::now();
    while !s.world.loaded(4) {
        assert!(t0.elapsed().as_secs() < 120, "the icy moon never came in");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for _ in 0..60 {
        s.tick();
    }
    let got = drain(&c);
    assert!(got.iter().any(|m| m.told().is_some_and(|t| t == "gone to Callisto")), "{got:?}");
    let (w, me) = (&s.world, s.clients[0].phys);
    let b = &w.bodies[4];
    let over = (me.pos - b.centre).length() - b.top((me.pos - b.centre).normalize());
    // (as Mars's test: stood just over its ground, not in it; with no input sent the player is not stepped down)
    assert!(w.frame_at(me.pos) == 4 && over.abs() < 3.0 && !phys::inside(w, &me), "{over} m over its ground");
    let save = s.snapshot();
    assert_eq!((save.gen, save.bodies.len()), (engine::world::GENERATION, ALL));
    let back = Server::from_save(Save::from_bytes(&save.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.bodies.len(), ALL);
    assert!(save.players.iter().all(|p| back.world.frame_at(glam::DVec3::from_array(p.pos)) == 4));
    assert_eq!(engine::bodies::find("callisto"), Some(4));
}

/// The developer, 2026-12-24, of a /goto to a world nobody has made yet: a wait is fine, "if it's a couple minutes u can just return an
/// error world not created yet try again in a couple minutes".
#[test]
fn goto_a_world_slow_to_make_says_to_try_again() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let pluto = engine::bodies::find("pluto").unwrap();
    // (as a replay it starts no loader of its own: Pluto comes in when the test says so)
    s.loads.replaying = true;
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    let before = s.clients[0].phys.pos;
    let said = |c: &Link<ToServer, ToClient>| drain(c).into_iter().filter_map(|m| m.told()).collect::<Vec<_>>();
    let late = "Pluto isn't made yet: try again in a couple of minutes";
    c.send(ToServer::Chat("/goto pluto".into()));
    s.tick();
    let got = said(&c);
    assert!(got.iter().any(|t| t == "making Pluto for the first time: you go there in a few seconds") && !got.iter().any(|t| t == late), "{got:?}");
    // the minute passes: told once, and it waits no more
    s.tick += crate::lazy::GOTO_WAIT;
    s.tick();
    s.tick();
    assert_eq!(said(&c).iter().filter(|t| *t == late).count(), 1);
    assert!(s.loads.gotos.is_empty());
    // asked again while it is still being made: the same at once
    c.send(ToServer::Chat("/goto pluto".into()));
    s.tick();
    assert_eq!(said(&c).iter().filter(|t| *t == late).count(), 1);
    // made: nobody is moved who was told no, and the next /goto goes
    s.loads.replay.push(pluto);
    s.tick();
    assert!(s.world.loaded(pluto) && s.world.frame_at(s.clients[0].phys.pos) == s.world.frame_at(before), "left where it was");
    c.send(ToServer::Chat("/goto pluto".into()));
    s.tick();
    assert!(said(&c).iter().any(|t| t == "gone to Pluto"));
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), pluto);
}

/// Gone somewhere else while a world is being made, a player isn't pulled off to it when it is in.
#[test]
fn the_last_goto_counts() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let pluto = engine::bodies::find("pluto").unwrap();
    s.loads.replaying = true;
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    for to in ["pluto", "luna"] {
        c.send(ToServer::Chat(format!("/goto {to}")));
        s.tick();
    }
    s.loads.replay.push(pluto);
    s.tick();
    assert!(s.world.loaded(pluto));
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), 1, "on Luna still");
}

/// Step 6b review: with Mars's map on no disk its loader bakes it, and the bake runs on rayon's global pool; the
/// ticks still never wait for it (the pool held through five of them), and Mars comes in once the pool is free.
#[test]
fn a_mars_baked_on_arrival_does_not_hold_the_tick() {
    let seed = 4000 + (std::process::id() % 1000) as i32;
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, seed, 0.0, engine::world::GENERATION, rx);
    let file = engine::bodies::of(6)[2].bake.as_ref().unwrap().file(seed, s.world.bodies[2].n);
    let _ = std::fs::remove_file(&file);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    let held = hold_pool();
    c.send(ToServer::Chat("/goto mars".into()));
    let (done_tx, done) = channel();
    let t = std::thread::spawn(move || {
        for _ in 0..5 {
            s.tick();
        }
        done_tx.send(()).unwrap();
        s
    });
    let ended = done.recv_timeout(std::time::Duration::from_secs(10)).is_ok();
    std::thread::sleep(std::time::Duration::from_millis(200));
    drop(held);
    let mut s = t.join().unwrap();
    assert!(ended, "a tick waited on the pool while Mars's map was baked");
    let t0 = std::time::Instant::now();
    while !s.world.loaded(2) {
        assert!(t0.elapsed().as_secs() < 300, "Mars never came in");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    println!("Mars baked and in after {:.2} s with the pool free", t0.elapsed().as_secs_f64());
    let _ = std::fs::remove_file(&file);
}

/// Step 6b review: a body whose ground cannot be loaded does not hold a player for ever: the held one goes back to the
/// spawn, told why; a waiting /goto answers plainly that it cannot be loaded.
#[test]
fn a_body_that_cannot_be_loaded_lets_its_players_go() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    s.world.lazy[2].as_mut().unwrap().hash ^= 1;
    let rec = std::env::temp_dir().join(format!("technoape-failed-{}.rec", std::process::id()));
    s.record(&rec).unwrap();
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    drain(&c);
    let m = &s.world.bodies[2];
    let at = m.centre + DVec3::Y * (m.radius + engine::world::AMP + 50.0);
    c.send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    c.send(ToServer::Chat("/goto mars".into()));
    for _ in 0..400 {
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
        if s.loads.failed.contains(&2) {
            break;
        }
    }
    for _ in 0..3 {
        s.tick();
    }
    let said: Vec<String> = drain(&c).into_iter().filter_map(|m| m.told()).collect();
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), 0, "back at the spawn, not held: {said:?}");
    assert!(s.loads.gotos.is_empty() && said.iter().filter(|t| t.contains("Mars's ground cannot be loaded")).count() >= 2, "{said:?}");
    c.send(ToServer::Chat("/goto mars".into()));
    s.tick();
    let said: Vec<String> = drain(&c).into_iter().filter_map(|m| m.told()).collect();
    assert!(said.iter().any(|t| t.contains("Mars's ground cannot be loaded")) && s.loads.gotos.is_empty(), "{said:?}");
    for _ in 0..60 {
        s.tick();
    }
    // (the recording carries the hash this build cannot make: its replay fails at the same tick, `Ev::Body`)
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert_eq!((r.diverged, r.server.clients[0].phys.pos), (None, s.clients[0].phys.pos));
}

/// Step 6b review: a body whose ground is not in yet reads as air, as a gas body's; edits, buckets, pick-ups and items
/// to the ground are refused with a word why, so no hole or floating pile meets the real ground.
#[test]
fn nothing_is_changed_on_a_body_not_in_yet() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    c.send(ToServer::Creative(true));
    c.send(ToServer::Chat("/give stone 8".into()));
    s.tick();
    drain(&c);
    let deep = Block { body: 2, face: 0, pos: glam::IVec3::new(10, 10, 1) };
    assert_eq!(s.world.block(deep), AIR, "a stub's cells are air, not the seed's noise land");
    let m = &s.world.bodies[2];
    let at = m.centre + DVec3::Y * (m.radius + 2.0);
    let under = s.world.block_at(at - DVec3::Y * 1.5);
    c.send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    c.send(ToServer::Edit { seq: 1, shape: Shape::one(under), material: BLOCKS.id("stone"), put: None });
    c.send(ToServer::Edit { seq: 2, shape: Shape::one(under), material: AIR, put: None });
    c.send(ToServer::Items { seq: 3, from: (Holder::Ape, 0), to: (Holder::Ground, 0), n: 8 });
    c.send(ToServer::Bucket { seq: 4, at: under, fill: false });
    c.send(ToServer::Take { seq: 5, at: under });
    s.tick();
    let got = drain(&c);
    for seq in 1..=5 {
        assert!(got.contains(&ToClient::Done { seq, ok: false }), "{seq} refused: {:?}", got.iter().filter(|m| matches!(m, ToClient::Done { .. })).collect::<Vec<_>>());
    }
    assert!(got.iter().any(|m| m.told().is_some_and(|t| t.contains("Mars is still being made"))), "told why");
    assert!(s.world.edits.keys().all(|k| k.body != 2) && s.piles.keys().all(|b| b.0 != 2), "nothing left on the stub");
}

/// Step 6b review: a server with all bodies in from the start (`Server::baked`) records no `Ev::Lazy`, so its replay
/// has Mars in from the start too. (`goto_mars_waits_for_its_ground_off_the_tick_and_replays`.)
#[test]
fn an_eager_recording_with_a_player_on_mars_replays() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 64, 3, rx);
    assert!(s.world.loaded(2) && s.world.bodies[2].map().is_some(), "Mars in from the start");
    let rec = std::env::temp_dir().join(format!("technoape-eager-{}.rec", std::process::id()));
    s.record(&rec).unwrap();
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    c.send(ToServer::Chat("/goto mars".into()));
    for _ in 0..200 {
        s.tick();
    }
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), 2, "on Mars");
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert_eq!((r.diverged, r.server.world.hash(), r.server.clients[0].phys.pos), (None, s.world.hash(), s.clients[0].phys.pos));
}

/// Step 6b review: a map asked for again and again while its body loads is queued once and sent once; one whose
/// body cannot be loaded is dropped, not kept in the queue for ever.
#[test]
fn a_map_asked_for_a_loading_body_is_queued_and_sent_once() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    drain(&c);
    let h = s.world.map_hash(2).unwrap();
    for _ in 0..5 {
        c.send(ToServer::Map(h));
    }
    s.tick();
    assert_eq!(s.loads.maps.len(), 1, "one entry for five asks");
    let t0 = std::time::Instant::now();
    while !s.world.loaded(2) {
        assert!(t0.elapsed().as_secs() < 120, "Mars never came in");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    s.tick();
    c.send(ToServer::Map(h));
    s.tick();
    let firsts = drain(&c).into_iter().filter(|m| matches!(m, ToClient::Map { piece: 0, .. })).count();
    assert_eq!((firsts, s.loads.maps.len()), (1, 0), "the map sent once");
    // a body this build cannot load (another map's hash): its asks are dropped
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, rx);
    s.world.lazy[2].as_mut().unwrap().hash ^= 1;
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    s.tick();
    c.send(ToServer::Map(s.world.map_hash(2).unwrap()));
    for _ in 0..200 {
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
        if s.loads.failed.contains(&2) {
            break;
        }
    }
    s.tick();
    assert!(s.loads.failed.contains(&2) && s.loads.maps.is_empty(), "the failed body's asks are dropped: {:?}", s.loads.maps);
}

#[test]
fn goto_knows_the_bodies_by_name_only() {
    // bugs/2026-11-11_13-10-42: planet and moon are gone, Terra and Luna are the names
    let (mut s, links) = server_with(1);
    s.tick();
    drain(&links[0]);
    for to in ["planet", "moon"] {
        links[0].send(ToServer::Chat(format!("/goto {to}")));
    }
    links[0].send(ToServer::Chat("/help".into()));
    s.tick();
    let a: Vec<String> = drain(&links[0]).into_iter().filter_map(|m| m.told()).collect();
    assert!(a[0].starts_with("usage: /goto") && a[1].starts_with("usage: /goto"), "{a:?}");
    assert!(!a.iter().any(|l| l.contains("planet") || l.contains("moon")), "{a:?}");
    // the usage names this world's bodies, the help Mars too (a new world's)
    let names: Vec<String> = s.world.bodies.iter().map(|b| b.name.to_lowercase()).collect();
    assert!(a[0].starts_with(&format!("usage: /goto {}|sun\n", names.join("|"))), "{a:?}");
    assert!(a[2].contains("luna, mars"), "{a:?}");
}

/// The review of the volcano fixes: `/spawn <creature> live` onto lava (or a live volcano's hot ground) says so,
/// not "(water)".
#[test]
fn spawn_live_onto_lava_says_so() {
    {
        let gen = engine::world::GENERATION;
        let (tx, rx) = channel();
        let mut s = Server::baked_warp(256, 64, 3, 0.0, gen, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        s.tick();
        l.send(ToServer::hello("ape".into()));
        s.tick();
        // a pit a cell deep three metres ahead, a cell of lava in it
        let c = &s.clients[0];
        let d = (c.phys.pos + c.phys.fwd * 3.0 - s.world.bodies[0].centre).normalize();
        let top = s.world.air_over_ground(0, d);
        let pit = Block { pos: top.pos - glam::IVec3::Z, ..top };
        s.world.set_block(pit, AIR);
        s.world.regap(pit);
        {
            let engine::world::World { bodies, edits, water, time, .. } = &mut s.world;
            let g = engine::world::Solid::at(bodies, edits, *time);
            assert!(water.pour_kind(&g, engine::world::World::col(pit), pit.pos.z, engine::liquid::U, engine::fluids::FLUIDS.now().kind("lava").unwrap()));
        }
        drain(&l);
        l.send(ToServer::Chat("/spawn hare live".into()));
        s.tick();
        let said = chats(&drain(&l));
        assert!(said.iter().any(|t| t.contains("lava")) && !said.iter().any(|t| t.contains("(water)")), "generation {gen}: {said:?}");
    }
}

/// Ticks `s` till body `i` is in.
fn till_in(s: &mut Server, i: usize) {
    let t0 = std::time::Instant::now();
    while !s.world.loaded(i) {
        assert!(t0.elapsed().as_secs() < 300, "{} never came in", s.world.bodies[i].name);
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// `put` on body `i`, `k` cells along from one spot over its ground.
fn line_on(s: &mut Server, i: usize, put: &[(i32, &str)]) -> Vec<Block> {
    let b = &s.world.bodies[i];
    let d = DVec3::new(0.3, 0.2, 0.93).normalize();
    let at = s.world.block_at(b.centre + d * (b.top(d) + 3.5));
    let cells: Vec<Block> = put.iter().map(|p| Block { pos: at.pos + glam::IVec3::new(p.0, 0, 0), ..at }).collect();
    for (c, p) in cells.iter().zip(put) {
        s.world.set_block(*c, BLOCKS.id(p.1));
    }
    cells
}

/// A base on Mars runs on after the server starts again, with nobody in the game: Mars comes in by itself and its flywheel feeds the
/// drone console beside it. One with only a wall and a cable on it stays out.
#[test]
fn a_factory_on_mars_runs_from_the_servers_start() {
    let again = |put: &[(i32, &str)]| {
        let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, channel().1);
        s.load_all();
        let cells = line_on(&mut s, 2, put);
        (Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1), cells)
    };
    let (mut s, cells) = again(&[(0, "electric flywheel"), (1, "drone console")]);
    s.restore_charges(&[(cells[0], 9.0e6)]);
    assert!(!s.world.loaded(2), "a stub at the start");
    till_in(&mut s, 2);
    wait(&mut s, 3.0);
    assert!(s.elec.share(key(cells[1])) > 0.9, "it runs");
    assert!(!s.world.loaded(4), "Callisto, with nothing on it, stays out");
    let (mut s, _) = again(&[(0, "launch gantry")]);
    till_in(&mut s, 2);
    // (a fuel loader is known again with the tank it fills, though the ground was not in yet when the save was read)
    let (mut s, cells) = again(&[(0, "fuel loader"), (1, "launch pad"), (2, "fuel tank")]);
    till_in(&mut s, 2);
    assert!(s.fuelling.loaders.contains_key(&key(cells[0])) && s.fuelling.tanks.contains(&key(cells[2])));
    let (mut s, _) = again(&[(0, "copper cable"), (1, "chest")]);
    for _ in 0..40 {
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!s.world.loaded(2), "nothing runs there");
}

/// A pond dug on Mars is where it was after a load, though Mars's ground comes in late: poured into the stub's ground first, it
/// lay at another height than the pit.
#[test]
fn a_pond_on_mars_is_in_its_pit_after_a_load() {
    use engine::liquid::U;
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, channel().1);
    s.load_all();
    let b = s.world.bodies[2].clone();
    let over = s.world.air_over_ground(2, DVec3::new(0.3, 0.2, 0.93).normalize());
    assert!(!b.gas);
    let pit = Block { pos: over.pos - glam::IVec3::Z * 3, ..over };
    for z in 0..3 {
        s.world.set_block(Block { pos: pit.pos + glam::IVec3::Z * z, ..pit }, AIR);
    }
    s.world.regap(pit);
    {
        let engine::world::World { bodies, edits, water, time, .. } = &mut s.world;
        assert!(water.pour(&engine::world::Solid::at(bodies, edits, *time), engine::world::World::col(pit), pit.pos.z, 2 * U));
    }
    let was = s.world.water.all();
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    if !back.world.loaded(2) {
        back.want_body(2);
        till_in(&mut back, 2);
    }
    assert_eq!(back.world.water.all(), was);
}

/// What one more body in costs a server with nobody on it: Mars at her own size on a small Terra, her map read from the disk (run twice:
/// the first bakes it). Memory, and the tick before, after, and with a hundred machines running there, then as many on Terra.
#[test]
#[ignore]
fn what_mars_costs_loaded() {
    let gen = engine::world::GENERATION;
    let rows = engine::bodies::of(gen);
    let sizes = engine::bodies::sizes(rows, 256, 64);
    let full = engine::bodies::sizes(rows, 6144, 1664);
    println!("full sizes {:?}", rows.iter().zip(&full).map(|(r, n)| (r.name.clone(), *n)).collect::<Vec<_>>());
    let n = full[2];
    // (the hash as a save would say it, the map let go again with the process that baked it)
    let note = std::env::temp_dir().join(format!("technoape-mars-{n}-{gen}"));
    let Ok(hash) = std::fs::read_to_string(&note) else {
        let m = rows[2].bake.as_ref().unwrap().get_at(3, n, gen);
        std::fs::write(&note, m.hash.to_string()).unwrap();
        println!("baked; run again to measure");
        return;
    };
    let small = Server::baked_warp(256, 64, 3, 0.0, gen, channel().1).snapshot().bodies;
    let mut bodies: Vec<(i32, Option<u64>)> = small.iter().zip(&sizes).map(|(b, _)| *b).collect();
    bodies[2] = (n, Some(hash.parse().unwrap()));
    let mut s = Server::on_map(&bodies, 3, gen, channel().1);
    // (as the running server: a tick never waits for the air's job)
    s.air_ready = true;
    let rss = || {
        let t = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let kb = |k: &str| t.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0;
        (kb("VmRSS:"), kb("VmHWM:"))
    };
    let ticks = |s: &mut Server, what: &str| {
        let mut ms: Vec<f64> = (0..600)
            .map(|_| {
                let t = std::time::Instant::now();
                s.tick();
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        let mean = ms.iter().sum::<f64>() / ms.len() as f64;
        let slow: Vec<(usize, u32)> = ms.iter().enumerate().filter(|m| *m.1 > 5.0).map(|m| (m.0, *m.1 as u32)).collect();
        println!("  ticks over 5 ms: {slow:?}");
        ms.sort_by(f64::total_cmp);
        println!("{what}: tick mean {mean:.3} ms, p50 {:.3}, p99 {:.3}, max {:.3}; memory {:.0} MB (peak {:.0})", ms[300], ms[594], ms[599], rss().0, rss().1);
    };
    s.tick();
    ticks(&mut s, "Mars out");
    s.want_body(2);
    let t = std::time::Instant::now();
    till_in(&mut s, 2);
    println!("in after {:.1} s", t.elapsed().as_secs_f64());
    ticks(&mut s, "Mars in");
    ticks(&mut s, "Mars in, still");
    let put: Vec<(i32, &str)> = (0..100).map(|k| (k, if k % 10 == 0 { "electric flywheel" } else { "electric heater" })).collect();
    for (body, what) in [(2, "100 machines on Mars"), (0, "100 more on Terra")] {
        let cells = line_on(&mut s, body, &put);
        let edits: Vec<(Block, u16)> = cells.iter().map(|c| (*c, s.world.block(*c))).collect();
        s.note_power(&edits);
        let wheels: Vec<(Block, f64)> = cells.iter().step_by(10).map(|c| (*c, 9.0e6)).collect();
        s.restore_charges(&wheels);
        ticks(&mut s, what);
    }
}

/// How many bodies a new world has.
const ALL: usize = 37;

/// Every world of the solar system is reached: `/goto` its name brings its ground in and stands the player on it, or on its cloud
/// tops, in its own frame.
#[test]
fn goto_reaches_every_world() {
    let (tx, rx) = channel();
    visit(Server::baked_warp(768, 224, 3, 0.0, engine::world::GENERATION, rx), tx, |_, _, _| {});
}

/// A jump on every world at its true size comes down on it again, soon enough to play on (the smallest rocks' `pull`).
#[test]
fn a_jump_on_every_world_comes_down_again() {
    let n = engine::bodies::NEW_TERRA;
    let (tx, rx) = channel();
    let s = Server::with_world(World::with_grid(n, engine::bodies::moon_columns(n), 3, None, None, 0.0, engine::world::GENERATION), 1, rx);
    visit(s, tx, |s, c, i| {
        let name = s.world.bodies[i].name.clone();
        let far = |s: &Server| (s.clients[0].phys.pos - s.world.bodies[i].centre).length();
        let (from, mut most, mut ticks) = (far(s), 0.0f64, 0);
        while !s.clients[0].phys.on_ground || ticks < 10 {
            c.send(ToServer::Input(Input { jump: ticks == 0, ..Input::default() }));
            s.tick();
            (ticks, most) = (ticks + 1, most.max(far(s) - from));
            assert!(s.world.frame_at(s.clients[0].phys.pos) == i, "{name}: a jump left it");
            assert!(ticks < 30 * engine::net::TICK_HZ as usize, "{name}: still {:.0} m up after 30 s", far(s) - from);
        }
        println!("{name}: {:.0} m in radius, a jump of {most:.1} m, {:.1} s", s.world.bodies[i].radius, ticks as f64 / engine::net::TICK_HZ);
        assert!((0.1..35.0).contains(&most), "{name}: a jump of {most} m");
    });
}

/// From every world with ground, at its true size, a ship rises to where its trip begins; with nobody at its helm it comes down from
/// there on the side of its planet, stands as blocks, and lifts off again. (Over the smallest moons their planet pulls harder than they
/// do well under that height; and a ship's flat floor stands in the blocks beside it where the ground curves.)
#[test]
fn a_ship_leaves_every_world_and_lands_on_it() {
    let n = engine::bodies::NEW_TERRA;
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(n, engine::bodies::moon_columns(n), 3, None, None, 0.0, engine::world::GENERATION), 1, rx);
    s.data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data").into();
    let bad = std::cell::RefCell::new(Vec::new());
    visit(s, tx, |s, c, i| {
        let name = s.world.bodies[i].name.clone();
        let secs = |t: usize| t / engine::net::TICK_HZ as usize;
        let high = |s: &Server| s.ships.first().and_then(|k| s.world.rigid.get(k.body)).map_or(0.0, |b| s.world.altitude(b.pos));
        let mut wrong = |s: &Server, what: &str| {
            let said: Vec<String> = drain(c).into_iter().filter_map(|m| m.told()).collect();
            bad.borrow_mut().push(format!("{name}: {what}, {:.0} m up, {said:?}", high(s)));
        };
        // the player at the helm of the ship that stands there
        let board = |s: &mut Server| {
            let helm = s.snapshot().edits.iter().rfind(|e| e.0.body as usize == i && engine::ship::is_helm(e.1)).map(|e| e.0);
            if let Some(helm) = helm {
                let beside = s.world.block_centre(Block { pos: helm.pos - glam::IVec3::X, ..helm });
                s.put(0, beside - phys::up(&s.world, beside) * 0.49, DVec3::X);
                c.send(ToServer::Use(helm));
                s.tick();
            }
            s.ships.len() == 1
        };
        // bound for Terra, till it is `m` up or its crossing begins, s
        let rise = |s: &mut Server, m: f64| {
            c.send(ToServer::Bound(Some(0)));
            let mut t = 0;
            while s.ships[0].cross.is_none() && high(s) < m && secs(t) < 400 {
                s.tick();
                t += 1;
            }
            (s.ships[0].cross.is_some() || high(s) >= m).then(|| secs(t))
        };
        drain(c);
        s.put(0, s.world.bodies[i].stand_point(DVec3::new(0.2, 0.1, 0.97).normalize()), DVec3::X);
        (0..20).for_each(|_| s.tick());
        c.send(ToServer::Chat("/structure fusion-ship".into()));
        (0..40).for_each(|_| s.tick());
        if !board(s) {
            return wrong(s, "no ship to board");
        }
        let up = rise(s, f64::MAX);
        if up.is_none() {
            wrong(s, "it never left");
        }
        // the trip is off and its helm empty, up there
        let parent = s.world.bodies[i].parent;
        let side = if parent == engine::world::INERTIAL { DVec3::X } else { (s.world.from_inertial(i, s.world.pose(parent, s.world.time).centre) - s.world.bodies[i].centre).normalize() };
        let k = &mut s.ships[0];
        (k.cross, k.to, k.landing, k.pilot, k.flight.v) = (None, None, true, None, DVec3::ZERO);
        let id = k.body;
        let at = s.world.bodies[i].centre + side * (s.world.bodies[i].radius + engine::ship::CLEAR);
        let b = s.world.rigid.get_mut(id).unwrap();
        let by = at - std::mem::replace(&mut b.pos, at);
        s.clients[0].phys.pos += by;
        let mut t = 0;
        while !s.ships.is_empty() && secs(t) < 90 {
            s.tick();
            t += 1;
        }
        // (where the ground is too uneven for its blocks it stands as it came)
        if s.ships.first().is_some_and(|k| k.still == 0.0) {
            wrong(s, "it never landed");
        } else {
            if s.ships.is_empty() {
                board(s);
            } else {
                s.sit_helm(0, 0);
            }
            if s.ships.len() != 1 || rise(s, 100.0).is_none() {
                wrong(s, "it never left again");
            }
        }
        println!("{name}: up in {up:?} s, down in {} s", secs(t));
        s.ships.clear();
        s.world.rigid.list.clear();
        s.clients[0].rides = false;
    });
    let bad = bad.into_inner();
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Sends one player to every body of `s` in turn and, once it stands there, does `then` with the body's number.
fn visit(mut s: Server, tx: std::sync::mpsc::Sender<Link<ToClient, ToServer>>, then: impl Fn(&mut Server, &Link<ToServer, ToClient>, usize)) {
    assert_eq!(s.world.bodies.len(), ALL);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::Input(Input::default()));
    c.send(ToServer::Chat("/playmode creative".into()));
    s.tick();
    for i in 1..ALL {
        if s.world.rows[i].deep.is_some() {
            // (a giant with real air has nothing to stand on: `deep`)
            continue;
        }
        let name = s.world.bodies[i].name.clone();
        c.send(ToServer::Chat(format!("/goto {}", name.to_lowercase())));
        let t0 = std::time::Instant::now();
        s.tick();
        while !s.world.loaded(i) || s.world.frame_at(s.clients[0].phys.pos) != i {
            assert!(t0.elapsed().as_secs() < 60, "{name} never came in: {:?}", drain(&c));
            s.tick();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        // (a planet of real gas has nothing to stand on: there it is enough to have come)
        if engine::bodies::BODIES[i].deep.is_some() {
            drain(&c);
            continue;
        }
        for _ in 0..200 {
            c.send(ToServer::Input(Input::default()));
            s.tick();
            if s.clients[0].phys.on_ground {
                break;
            }
        }
        let me = &s.clients[0].phys;
        assert!(me.on_ground && !phys::inside(&s.world, me), "{name}: {:?} {:?}", me.pos - s.world.bodies[i].centre, me.vel);
        then(&mut s, &c, i);
        drain(&c);
    }
}
