use super::*;

/// Rigid bodies (ADR 0226): `/body` drops one ahead; the player is told it whole, then its poses as it falls; debris
/// at rest goes into the grid as edits and is gone, a build stays a body and is kept in the save.
#[test]
fn a_body_falls_debris_snaps_into_the_grid_and_a_build_is_saved() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/body 1 sand".into()));
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/body 1 stone".into()));
    links[0].send(ToServer::Chat("/body 2 dirt build".into()));
    links[0].send(ToServer::Chat("/body 9".into()));
    for _ in 0..600 {
        s.tick();
    }
    let got = drain(&links[0]);
    let said: Vec<String> = got.iter().filter_map(|m| m.told()).collect();
    assert!(said.iter().any(|t| t.starts_with("body 0: 1x1x1 stone")) && said.iter().any(|t| t.contains("usage: /body")), "{said:?}");
    assert!(said.iter().any(|t| t.contains("/body is creative's")), "survival makes no blocks from nothing: {said:?}");
    let rigid: Vec<_> = got.iter().filter_map(|m| if let ToClient::Rigid { full, poses, gone, .. } = m { Some((full.clone(), poses.clone(), gone.clone())) } else { None }).collect();
    assert!(rigid.iter().any(|(f, _, _)| f.iter().any(|b| b.id == 0)), "told the debris whole");
    assert!(rigid.iter().filter(|(_, p, _)| p.iter().any(|(id, _, _)| *id == 0)).count() > 10, "and its poses as it fell");
    assert!(rigid.iter().any(|(_, _, g)| g.contains(&0)), "and that it is gone");
    let stone = BLOCKS.id("stone");
    let placed = got.iter().filter_map(|m| if let ToClient::Edits(v) = m { Some(v.clone()) } else { None }).flatten().any(|(b, m)| m == stone && s.world.block(b) == stone && (s.world.block_centre(b) - pole).length() < 12.0);
    assert!(placed, "the debris's block is in the grid near the player");
    assert_eq!(s.world.rigid.list.len(), 1, "the build stays a body");
    assert!(s.world.rigid.list[0].asleep, "asleep on the ground");
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.rigid.list, s.world.rigid.list, "kept in the save");
}

/// The meteorite playtest (ADR 0230): `/meteor ahead` is told to the player as it comes, strikes
/// `METEOR_S` later, digs its crater as edits (the impactor's iron-nickel in the floor) and throws ejecta as bodies.
#[test]
fn a_meteorite_strikes_digs_its_crater_and_throws_ejecta() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/meteor ahead".into()));
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/meteor ahead 200000".into()));
    links[0].send(ToServer::Chat("/meteor ahead".into()));
    for _ in 0..(crate::commands::METEOR_S * TICK_HZ) as usize + 30 {
        s.tick();
    }
    let got = drain(&links[0]);
    let said: Vec<String> = got.iter().filter_map(|m| m.told()).collect();
    assert!(said.iter().any(|t| t.contains("/meteor is a playtest's")), "survival makes no iron from nothing: {said:?}");
    assert!(said.iter().any(|t| t.contains("usage: /meteor")), "{said:?}");
    assert!(said.iter().any(|t| t.starts_with("meteorite: 1.9 m of meteoric iron")), "{said:?}");
    let struck = said.iter().find(|t| t.starts_with("meteorite struck")).unwrap_or_else(|| panic!("{said:?}"));
    let events: Vec<Event> = got.iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    assert!(events.iter().any(|e| matches!(e, Event::Meteoroid { secs, .. } if (*secs - crate::commands::METEOR_S as f32).abs() < 0.2)));
    let Some(Event::Impact { at, radius, .. }) = events.iter().find(|e| matches!(e, Event::Impact { .. })) else { panic!("no impact told") };
    assert!((10.0..20.0).contains(radius), "{radius}: {struck}");
    let edits: Vec<(Block, u16)> = got.iter().filter_map(|m| if let ToClient::Edits(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    let iron = BLOCKS.id(engine::impact::IMPACTOR);
    assert!(edits.iter().filter(|e| e.1 == AIR).count() > 1000, "the bowl dug: {struck}");
    assert!(edits.iter().any(|e| e.1 == iron && s.world.block(e.0) == iron && (s.world.block_centre(e.0) - s.world.block_centre(*at)).length() < 12.0), "iron-nickel in its floor");
    let thrown: usize = struck.split(" thrown").next().and_then(|t| t.rsplit(' ').next()).and_then(|n| n.parse().ok()).unwrap();
    // (the rubble's yields are loose stacks, ADR 0341: not ejecta)
    let born: usize = got.iter().filter_map(|m| if let ToClient::Rigid { full, loose, .. } = m { Some(full.len() - loose.len()) } else { None }).sum();
    assert!(thrown > 50 && born == thrown, "{thrown} thrown, {born} bodies told: {struck}");
    assert!((50.0..72.0).contains(&(s.world.block_centre(*at) - pole).length()), "60 m ahead");
}

/// bugs/2026-11-30_19-28-58 and 19-04-25: a deer where a meteorite strikes is killed, one far off is not; a strike at
/// 12 km/s (about the least one arrives at) melts enough ground to lie in the crater floor as lava.
#[test]
fn a_meteorite_kills_what_stands_in_its_blast_and_leaves_its_crater_hot() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/meteor ahead 1 12000".into()));
    for _ in 0..3 {
        s.tick();
    }
    let hit = s.meteors[0].0;
    let c = s.world.block_centre(hit);
    let d = (c - s.world.bodies[0].centre).normalize();
    let fwd = phys::tangent(DVec3::X, d, DVec3::Y);
    let r = s.world.bodies[0].radius;
    let near = s.herds.add(&s.world, "deer", (d + fwd * 4.0 / r).normalize(), DVec3::X, s.herds.clock).unwrap();
    let far = s.herds.add(&s.world, "deer", (d + fwd * 200.0 / r).normalize(), DVec3::X, s.herds.clock).unwrap();
    let lava = engine::fluids::FLUIDS.now().kind("lava");
    for _ in 0..(crate::commands::METEOR_S * TICK_HZ) as usize + 30 {
        s.tick();
    }
    let got = drain(&links[0]);
    let struck = got.iter().find_map(|m| if let ToClient::Chat(t) = m { t.starts_with("meteorite struck").then(|| t.clone()) } else { None }).expect("no strike told");
    let events: Vec<Event> = got.into_iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v) } else { None }).flatten().collect();
    assert!(s.herds.find(near).is_none(), "the deer in the blast lives");
    assert!(events.iter().any(|e| matches!(e, Event::Killed { id, .. } if *id == near)), "its death not told");
    assert!(s.herds.find(far).is_some(), "a deer 200 m off died");
    let near_hit = |dx: i32, dy: i32, dz: i32| s.world.block_centre(Block { pos: hit.pos + glam::IVec3::new(dx, dy, dz), ..hit });
    let cells: Vec<DVec3> = (-10..=10).flat_map(|x| (-10..=10).flat_map(move |y| (-16..=4).map(move |z| (x, y, z)))).map(|(x, y, z)| near_hit(x, y, z)).collect();
    let hot = cells.iter().filter(|&&p| s.world.fluid_at(p) == lava).count();
    assert!(hot >= 10, "{hot} cells of melt in the crater's floor: {struck}");
}

/// ADR 0332: a meteorite into a pond boils its water with its heat: the steam goes into the near gas, water's
/// ledger holds (the steam counted), and lava boiling water off puts its steam there too.
#[test]
fn a_meteorite_boils_a_pond_into_the_air() {
    let (mut s, links) = server_with(1);
    let (pole, top) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    // a pond 5 x 5 x 2 at the strike
    for (di, dj, dz) in (-2..=2).flat_map(|i| (-2..=2).flat_map(move |j| [(i, j, 1), (i, j, 2)])) {
        let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -dz), ..top };
        s.world.set_block(c, 0);
        s.world.regap(c);
    }
    let hit = Block { pos: top.pos - glam::IVec3::Z * 3, ..top };
    {
        let engine::world::World { bodies, edits, water, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, *time);
        for (di, dj) in (-2..=2).flat_map(|i| (-2..=2).map(move |j| (i, j))) {
            let c = Block { pos: top.pos + glam::IVec3::new(di, dj, -2), ..top };
            assert!(water.pour(&g, engine::world::World::col(c), c.pos.z, 2 * U));
        }
    }
    let ledger = s.water_ledger();
    let d = (s.world.block_centre(hit) - s.world.bodies[0].centre).normalize();
    s.meteor_strike(hit, -d, &engine::impact::DEFAULT, s.tick, None);
    s.tick();
    let steam = s.world.water.vapour.get(&engine::fluids::WATER).copied().unwrap_or(0);
    // the pond's share of the default strike's heat (about 4 GJ, the pond a few % of the bowl) boils some of it
    assert!(steam > 0 && steam < 2 * U, "{} m³ of the pond's 50 boiled", steam as f64 / U as f64);
    assert_eq!(s.water_ledger(), ledger, "the steam counted");
    s.tick();
    let h2o = s.gas.made[engine::gas::H2O] as f64 / engine::gas::MU_PER_KG as f64;
    assert!((h2o - steam as f64 / U as f64 * 1000.0).abs() < 1.0, "{h2o} kg of steam in the air for {steam} units");
    assert!(s.gas.closes());
}

/// A creative player on land who has sent for a meteoroid by `chat`.
fn meteor_sent(chat: &str) -> (Server, Vec<Link<ToServer, ToClient>>) {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat(chat.into()));
    s.tick();
    (s, links)
}

/// A planet big enough for a scar, one player on it: up at a spot on land, and the block of ground there.
fn big_planet() -> (std::sync::mpsc::Sender<ServerLink>, Server, Link<ToServer, ToClient>, DVec3, Block) {
    let (tx, rx) = channel();
    let mut s = Server::new(2048, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    s.tick();
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let (hit, _) = engine::edit::aim(&s.world, pole + up * 50.0, -up, 200.0).expect("ground");
    (tx, s, c, up, hit)
}

/// ADR 0343: a meteoroid is a body in flight: a pillar built where it was foreseen to strike, after it was sent, is
/// what it strikes, not the ground under it.
#[test]
fn a_meteoroid_strikes_a_pillar_built_in_its_path() {
    let (mut s, links) = meteor_sent("/meteor ahead 1 1000 90");
    let hit = s.meteors[0].0;
    let top = Block { pos: hit.pos + glam::IVec3::Z * 8, ..hit };
    for z in 1..=8 {
        s.world.set_block(Block { pos: hit.pos + glam::IVec3::Z * z, ..hit }, BLOCKS.id("stone"));
    }
    for _ in 0..(crate::commands::METEOR_S * TICK_HZ) as usize + 30 {
        s.tick();
    }
    assert!(s.meteors.is_empty());
    let events = events(&drain(&links[0]));
    let Some(Event::Impact { at, .. }) = events.iter().find(|e| matches!(e, Event::Impact { .. })) else { panic!("no impact told") };
    assert_eq!(*at, top, "struck the pillar's top, not {hit:?}");
}

/// ADR 0343 review: the cell it was foreseen to strike dug out while it flies, it strikes the cell under; that is
/// near enough to make the crater foreseen (a big one's dug on its worker), told at the foreseen cell.
#[test]
fn a_meteoroid_striking_next_to_its_foreseen_cell_makes_the_crater_foreseen() {
    let (mut s, links) = meteor_sent("/meteor ahead 1 1000 90");
    let (hit, due) = (s.meteors[0].0, s.meteors[0].2);
    s.world.set_block(hit, AIR);
    while !s.meteors.is_empty() {
        assert!(s.tick <= due + 1, "struck by the tick after its foreseen {due} (its cell gone, the next under)");
        s.tick();
    }
    let events = events(&drain(&links[0]));
    let Some(Event::Impact { at, .. }) = events.iter().find(|e| matches!(e, Event::Impact { .. })) else { panic!("no impact told") };
    assert_eq!(*at, hit);
}

/// ADR 0345: one contact rule. A 1 m iron rock dropped at 5 m/s meets the ground whole and goes on as a body of
/// iron-nickel, the ground untouched; at 30 m/s it crushes a pit and lodges in it; neither makes a blast.
#[test]
fn a_slow_meteorite_rests_whole_a_faster_one_crushes_a_pit() {
    for (speed, pit) in [(5.0, false), (30.0, true)] {
        let (mut s, links) = server_with(1);
        let (pole, _) = on_land(&s);
        links[0].send(ToServer::hello("a".into()));
        links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        links[0].send(ToServer::Chat("/playmode creative".into()));
        let bodies = s.world.rigid.list.len();
        links[0].send(ToServer::Chat(format!("/meteor ahead 1 {speed} 90")));
        s.tick();
        let first = drain(&links[0]);
        let Some(Event::Meteoroid { at: hit, secs, .. }) = first.iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().find(|e| matches!(e, Event::Meteoroid { .. })) else { panic!("{first:?}") };
        let fall = speed * speed / (2.0 * 9.81 * 2.0);
        assert!(secs >= 0.05 || speed < 4.0, "{speed} m/s: dropped from some {fall:.1} m, {secs} s");
        let was = s.world.block(hit);
        let iron = BLOCKS.id(engine::impact::IMPACTOR);
        for _ in 0..(crate::commands::METEOR_S * TICK_HZ) as usize + 10 {
            s.tick();
        }
        assert!(s.meteors.is_empty());
        let got = [first, drain(&links[0])].concat();
        let said: Vec<String> = got.iter().filter_map(|m| m.told()).collect();
        let events: Vec<Event> = got.iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().collect();
        assert!(!events.iter().any(|e| matches!(e, Event::Impact { .. })), "{speed} m/s: no blast");
        // (a body still, or at rest laid in the grid as a block of iron-nickel near where it met the ground)
        let c = s.world.block_centre(hit);
        let laid = (-3..=3).any(|x| (-3..=3).any(|y| (-3..=3).any(|z| s.world.block(s.world.block_at(c + DVec3::new(x as f64, y as f64, z as f64))) == iron)));
        assert!(laid || s.world.rigid.list.iter().any(|b| b.cells.contains(&iron)), "{speed} m/s: the rock goes on as a body ({bodies} before)");
        if pit {
            assert!(said.iter().any(|t| t.contains("crushed a pit")), "{said:?}");
            assert!(was != iron && [AIR, iron].contains(&s.world.block(hit)), "the cell it met crushed, the rock lodged there or near");
        } else {
            assert!(said.iter().any(|t| t.contains("met the ground whole")), "{said:?}");
            assert_eq!(s.world.block(hit), was, "the ground untouched");
        }
    }
}

/// ADR 0345 review: a rock met in the cell it is already in (a slow one dropped from under half a cell, a corner
/// its path's 5 cm steps clipped) is made a body in the open cell over it, not in the ground.
#[test]
fn a_rock_met_inside_its_cell_is_made_over_it() {
    let (mut s, _links) = server_with(1);
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let (hit, _) = engine::edit::aim(&s.world, pole + up * 20.0, -up, 100.0).expect("ground");
    let m = engine::impact::Meteoroid { p: s.world.block_centre(hit), v: -up * 3.0, size: 1.0 };
    let before = s.world.rigid.list.len();
    let mut changed = Vec::new();
    s.meteor_contact(hit, hit, m, None, None, &mut changed);
    let b = s.world.rigid.list.last().filter(|_| s.world.rigid.list.len() > before).expect("the rock a body");
    assert!(!BLOCKS.solid(s.world.block(s.world.block_at(b.pos))), "made in the ground at {:?}", s.world.block_at(b.pos));
}

/// ADR 0338: a crater too wide to dig in a tick is dug on a worker while its meteorite comes in, and forms over
/// ticks, `FORM_EDITS` a tick, the bowl first: every edit of its dig is in the world when it is told.
#[test]
fn a_wide_crater_is_dug_on_a_worker_and_forms_over_ticks() {
    let (tx, rx) = channel();
    let mut s = Server::new(2048, 32, 1, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let (pole, _) = on_land(&s);
    c.send(ToServer::hello("a".into()));
    c.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    c.send(ToServer::Chat("/playmode creative".into()));
    c.send(ToServer::Chat("/meteor ahead 6 1400 60".into()));
    s.tick();
    assert_eq!((s.digs.len(), s.meteors.len()), (1, 1), "dug on a worker: {:?}", drain(&c));
    while !s.meteors.is_empty() {
        s.tick();
    }
    assert_eq!((s.digs.len(), s.forming.len()), (0, 1), "struck and forming");
    let f = &s.forming[0];
    let (all, ticks) = (f.c.edits.clone(), f.c.edits.len().div_ceil(crate::commands::FORM_EDITS));
    assert!(ticks >= 3 && f.next == crate::commands::FORM_EDITS, "{} edits, {} in", all.len(), f.next);
    for _ in 1..ticks {
        assert_eq!(s.forming.len(), 1);
        s.tick();
    }
    assert!(s.forming.is_empty(), "formed in {ticks} ticks");
    let mut last = FxMap::default();
    for &(b, m) in &all {
        last.insert(b, m);
    }
    let off = last.iter().filter(|(b, m)| s.world.block(**b) != **m).count();
    assert!(off * 1000 < all.len(), "{off} of {} cells not as dug", all.len());
    let said: Vec<String> = drain(&c).into_iter().filter_map(|m| m.told()).collect();
    assert!(said.iter().any(|t| t.starts_with("meteorite struck")), "{said:?}");
}

/// bugs/2026-11-29_15-27-54 ("I cannot even see it arrive on the moon"): a meteorite's fireball and its impact are
/// seen from afar, as an eruption's plume is: a watcher who moved 400 m off to see it pass is told both.
#[test]
fn a_meteorite_is_seen_coming_from_afar() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/meteor ahead".into()));
    let up = phys::up(&s.world, pole);
    let side = up.cross(DVec3::X).normalize();
    links[0].send(ToServer::Move { pos: (pole + side * 400.0 + up * 60.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    for _ in 0..(crate::commands::METEOR_S * TICK_HZ) as usize + 30 {
        s.tick();
    }
    let events: Vec<Event> = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v) } else { None }).flatten().collect();
    assert!(events.iter().any(|e| matches!(e, Event::Meteoroid { .. })), "the fireball not told 400 m off");
    assert!(events.iter().any(|e| matches!(e, Event::Impact { .. })), "the impact not told 400 m off");
}

/// A player in space is in no body's frame (`INERTIAL`): the planet destroyer asked for there is refused in words, and
/// ice carried there is left alone, neither takes the server down.
#[test]
fn a_player_in_space_is_on_no_body_for_the_destroyer_and_its_ice() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::Creative(true));
    l.send(ToServer::Chat("/give ice 5".into()));
    s.tick();
    let w = &s.world;
    let (pc, mc) = (w.sky.planet(w.time).centre, w.sky.moon(w.time).centre);
    let (pos, f) = w.locate(pc + (pc - mc).normalize() * w.sky.moon_orbit);
    assert_eq!(f, engine::world::INERTIAL);
    l.send(ToServer::Move { pos: pos.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    drain(l);
    l.send(ToServer::Chat("/meteor destroyer".into()));
    s.tick();
    assert!(drain(l).iter().any(|m| m.told().is_some_and(|c| c.contains("stand on a body"))));
    assert!(s.meteors.is_empty());
    // in survival the ice is looked at every AIR_EVERY ticks
    s.clients[0].creative = false;
    for _ in 0..2 * engine::net::AIR_EVERY {
        s.clients[0].phys.pos = pos;
        s.tick();
    }
    assert_eq!(s.world.frame_at(s.clients[0].phys.pos), engine::world::INERTIAL);
    assert_eq!(items::count(&s.clients[0].slots, BLOCKS.id("ice")), 5);
}

/// ADR 0396: a thrown block that comes down in water far from every player sinks unseen: no crater, no body, the water
/// not stored or woken (a lake 750 m off ran for the rest of the run, 2026-12-08); beside one it is there.
#[test]
fn ejecta_far_off_sink_without_waking_the_water() {
    for near in [false, true] {
        let (tx, rx) = channel();
        let mut s = Server::new(1536, 32, 1, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        s.tick();
        let b = &s.world.bodies[0];
        let (centre, sea) = (b.centre, b.layer_r(b.sea.unwrap()));
        let d = (0..4000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 2000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).min_by(|a, c| b.height(*a).total_cmp(&b.height(*c))).unwrap();
        let side = d.any_orthonormal_vector();
        let at = centre + (if near { (d * 1000.0 + side * 20.0).normalize() } else { -d }) * (sea + 1.0);
        l.send(ToServer::Creative(true));
        l.send(ToServer::Move { pos: at.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        s.tick();
        let id = s.throw_body(&engine::impact::Thrown { block: BLOCKS.id("stone"), pos: centre + d * (sea + 30.0), v: -d * 100.0, w: DVec3::ZERO });
        s.flying.push((id, s.tick));
        let stored = s.world.water.stored();
        for _ in 0..400 {
            s.tick();
            if s.flying.is_empty() {
                break;
            }
        }
        assert!(s.flying.is_empty(), "it met the floor");
        let there = !s.world.rigid.list.is_empty() || !s.forming.is_empty() || s.world.water.stored() > stored;
        assert_eq!(there, near, "{} bodies, {} forming, {} columns stored", s.world.rigid.list.len(), s.forming.len(), s.world.water.stored() - stored);
    }
}

/// ADR 0396: a small meteorite called down on the sea is slowed by it and still arrives (the review: it ran out of the
/// time it was foreseen in, "it would miss the ground").
#[test]
fn a_small_meteorite_is_foreseen_through_the_sea() {
    let (tx, rx) = channel();
    let mut s = Server::new(1536, 32, 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let b = &s.world.bodies[0];
    let sea = b.layer_r(b.sea.unwrap());
    let d = (0..4000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 2000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) }).min_by(|a, c| b.height(*a).total_cmp(&b.height(*c))).unwrap();
    let at = b.centre + d * (sea + 2.0);
    l.send(ToServer::Creative(true));
    l.send(ToServer::Move { pos: at.to_array(), fwd: d.any_orthonormal_vector().as_vec3().to_array(), pitch: 0.0 });
    s.tick();
    l.send(ToServer::Chat("/meteor ahead 0.3 300 10".into()));
    s.tick();
    assert_eq!(s.meteors.len(), 1, "{:?}", drain(&l).iter().filter(|m| matches!(m, ToClient::Chat(_))).collect::<Vec<_>>());
}

#[test]
fn many_strikes_throw_no_more_blocks_than_the_tick_can_move() {
    let (mut s, _links) = server_with(1);
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let t = engine::impact::Thrown { block: BLOCKS.id("stone"), pos: pole + up * 5.0, v: up * 60.0, w: DVec3::ZERO };
    for _ in 0..3 {
        s.throw_ejecta(vec![t.clone(); 100]);
    }
    assert_eq!((s.world.rigid.list.len(), s.flying.len()), (160, 160), "bugs/2026-12-25_23-44-35: a tick of 102 ms");
}

/// ADR 0350: ejecta faster than the solver holds fly by gravity alone until they meet the ground, where the contact
/// rule makes a body or crater of their own matter, never the meteorite's iron (review: craters bred craters).
#[test]
fn fast_ejecta_fly_by_gravity_and_meet_the_ground_as_their_own_matter() {
    let (mut s, _links) = server_with(1);
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let stone = BLOCKS.id("stone");
    let t = engine::impact::Thrown { block: stone, pos: pole + up * 5.0, v: up * 60.0, w: DVec3::new(1.0, 0.0, 0.0) };
    let id = s.throw_body(&t);
    s.flying.push((id, s.tick));
    // on the path by gravity alone a client draws (`impact::flight`), not the solver's
    let path = engine::impact::flight(&s.world, t.pos, t.v, engine::impact::block_size(), 1.0 / TICK_HZ, 20);
    for _ in 0..20 {
        s.tick();
    }
    let b = s.world.rigid.list.iter().find(|b| b.id == id).expect("still flying");
    assert!(b.pos.distance(path[20]) < 0.1, "a second up: {:.2} m off its path", b.pos.distance(path[20]));
    for _ in 0..2000 {
        s.tick();
        if s.flying.is_empty() {
            break;
        }
    }
    assert!(s.flying.is_empty() && s.world.rigid.list.iter().all(|b| b.id != id), "it met the ground");
    let iron = BLOCKS.id(engine::impact::IMPACTOR);
    // (on this small, weakly pulling planet a block at 60 m/s craters its dirt: its floor gets its stone)
    let body = s.world.rigid.list.iter().any(|b| b.cells.contains(&stone));
    let crater = s.forming.iter().any(|f| f.block == Some(stone) && f.c.edits.iter().all(|e| e.1 != iron) && f.c.thrown.is_empty());
    assert!(body || crater, "a body of its stone, or a crater of its own: {} forming", s.forming.len());
    assert!(s.world.rigid.list.iter().all(|b| !b.cells.contains(&iron)), "no meteorite's iron");
}

/// ADR 0351: a strike whose crater would pass the blocks' limit reshapes the land itself: a scar on the body's heights,
/// nothing dug, its bowl's ground thrown, every client told, and the scar kept by a save.
#[test]
fn a_strike_past_the_blocks_limit_reshapes_the_land() {
    let (_tx, mut s, c, up, hit) = big_planet();
    let d = (s.world.block_centre(hit) - s.world.bodies[0].centre).normalize();
    let h0 = s.world.bodies[0].height(d);
    let m = engine::impact::Meteoroid { p: s.world.block_centre(hit) + up * 5.0, v: -up * 20_000.0, size: 40.0 };
    let g = s.world.gravity(s.world.block_centre(hit)).length();
    let full = engine::impact::crater_full(&m.strike(&s.world, hit).0, g, engine::impact::ground_strength(&s.world, hit));
    assert!(full > engine::impact::MAX_DIAMETER, "{full:.0} m");
    drain(&c);
    let mut changed = Vec::new();
    let lava0 = s.world.water.erupted;
    s.meteor_contact(hit, hit, m, None, None, &mut changed);
    assert_eq!(s.world.bodies[0].scars().len(), 1, "a scar");
    // its melt is its floor, a record too: no live lava (`world::Melt`)
    let melts = s.world.bodies[0].melts();
    assert!(melts.len() == 1 && melts[0].reach > 50.0 && melts[0].reach < full / 2.0, "{melts:?}");
    let floor = s.world.air_over_ground(0, d);
    assert!(BLOCKS.get(s.world.block(Block { pos: floor.pos - glam::IVec3::Z, ..floor })).unwrap().radiates > 0.0, "its floor glows");
    assert!(s.pouring.is_empty() && s.world.water.erupted == lava0);
    // (at 20 km/s its iron is vaporised: none laid in the floor)
    assert!(s.forming.is_empty() && changed.is_empty(), "nothing dug in blocks");
    let h1 = s.world.bodies[0].height(d);
    assert!(h1 < h0 - 50.0, "the middle lowered: {h0:.0} -> {h1:.0}");
    assert!(!s.flying.is_empty(), "its ground thrown, flying");
    assert!(drain(&c).iter().any(|m| matches!(m, ToClient::Scars(v) if v.len() == 1)), "told");
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.bodies[0].scars(), s.world.bodies[0].scars(), "kept by a save");
}

/// Sea stored before a strike reshaped its bed loads as the sea there (`Liquids::level_reshaped`), the count held: it
/// stood over the raised bed as a mound, and ran out over the sea (the report's world, 2026-12-08).
#[test]
fn the_sea_over_a_scar_loads_level() {
    use engine::liquid::{Col, Ground, U};
    let mut s = Server::new(2048, 32, 1, channel().1);
    let b = s.world.bodies[0].clone();
    let c = {
        let g = s.world.ground();
        (0..6u8).flat_map(|f| (1..20).flat_map(move |i| (1..20).map(move |j| Col::new(0, f, i * 100, j * 100)))).find(|&c| {
            let (lo, hi) = g.generated(c);
            hi - lo > 12 * U && g.gaps(c).len() == 1
        }).expect("deep sea")
    };
    let cols: Vec<Col> = (-12..=12).flat_map(|x| (-12..=12).map(move |y| Col::new(0, c.face(), c.i() + x, c.j() + y))).collect();
    for &c in &cols {
        let World { bodies, edits, water, time, .. } = &mut s.world;
        water.materialize(&engine::world::Solid::at(bodies, edits, *time), c);
    }
    let stored = s.world.water.stored();
    s.world.add_scar(0, engine::world::Scar { dir: b.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5), radius: 8.0, depth: 5.0, rim: 2.0 });
    let was = s.world.water.counted();
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let (g, w) = (back.world.ground(), &back.world.water);
    let off: Vec<i64> = cols.iter().filter_map(|&c| Some(w.column(c)?.last()?.surface() - g.generated(c).1)).filter(|d| d.abs() > U / 64).collect();
    assert!(off.is_empty(), "{} columns off the sea's level: {off:?}", off.len());
    assert!(w.stored() < stored, "those over the moved bed are the sea's again: {} of {stored} stored", w.stored());
    assert_eq!(w.counted(), was);
}

/// Columns stored before a strike reshaped the land under them (a deep sea, and dry ones dug on land) lie on the new ground at
/// once, as a load would lay them, the count held: until something dug there their floors were the old land's (the soak's
/// seeds 68043 and 303, a dry column on Luna).
#[test]
fn stored_water_follows_the_land_a_strike_reshapes() {
    use engine::liquid::{Col, Ground, U};
    let mut s = Server::new(2048, 32, 1, channel().1);
    let b = s.world.bodies[0].clone();
    let find = |want: &dyn Fn(i64, i64) -> bool| {
        let g = s.world.ground();
        (0..6u8).flat_map(|f| (1..20).flat_map(move |i| (1..20).map(move |j| Col::new(0, f, i * 100, j * 100)))).find(|&c| {
            let (lo, hi) = g.generated(c);
            want(lo, hi) && g.gaps(c).len() == 1
        }).expect("such a column")
    };
    for (c, dry) in [(find(&|lo, hi| hi - lo > 12 * U), false), (find(&|lo, hi| lo >= hi), true)] {
        let cols: Vec<Col> = (-12..=12).flat_map(|x| (-12..=12).map(move |y| Col::new(0, c.face(), c.i() + x, c.j() + y))).collect();
        for &c in &cols {
            let World { bodies, edits, water, time, .. } = &mut s.world;
            water.materialize(&engine::world::Solid::at(bodies, edits, *time), c);
        }
        let floors = |s: &Server| cols.iter().filter_map(|&c| Some(s.world.water.column(c)?.map(|n| n.floor).collect::<Vec<_>>())).collect::<Vec<_>>();
        let (old, was) = (floors(&s), s.world.water.counted());
        let scar = engine::world::Scar { dir: b.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5), radius: 8.0, depth: 5.0, rim: 2.0 };
        s.world.add_scar(0, scar);
        s.world.follow_land(0, scar.dir, scar.reach());
        assert_ne!(floors(&s), old, "the land moved under them");
        assert_eq!(s.world.water.counted(), was, "dry: {dry}");
        let g = s.world.ground();
        for &c in &cols {
            let Some(n) = s.world.water.column(c) else { continue };
            assert_eq!(n.map(|n| (n.floor, n.ceil)).collect::<Vec<_>>(), g.gaps(c), "dry: {dry}");
            if !dry {
                let off = s.world.water.column(c).unwrap().last().unwrap().surface() - g.generated(c).1;
                assert!(off.abs() <= U / 64, "{off} units off the sea's level");
            }
        }
        let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
        assert_eq!(back.world.water.all(), s.world.water.all(), "dry: {dry}");
    }
}

/// Ground that melts takes its trees and stones with it: the columns stored there have the gaps it has then at once.
#[test]
fn stored_columns_follow_ground_that_melts() {
    use engine::liquid::{Col, Ground};
    let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::GENERATION, channel().1);
    let b = s.world.bodies[0].clone();
    let gaps = |s: &Server, c: Col| s.world.water.column(c).map(|n| n.map(|n| (n.floor, n.ceil)).collect::<Vec<_>>());
    let mut moved = 0;
    for (f, i, j) in (0..6u8).flat_map(|f| (1..8).flat_map(move |i| (1..8).map(move |j| (f, i * 32, j * 32)))) {
        let cols: Vec<Col> = (-8..=8).flat_map(|x| (-8..=8).map(move |y| Col::new(0, f, i + x, j + y))).collect();
        {
            let World { bodies, edits, water, time, .. } = &mut s.world;
            let g = engine::world::Solid::at(bodies, edits, *time);
            // (dry land with something growing on it)
            if cols.iter().any(|&c| { let (lo, hi) = g.generated(c); lo < hi }) || cols.iter().all(|&c| g.gaps(c).len() == 1) {
                continue;
            }
            cols.iter().for_each(|&c| water.materialize(&g, c));
        }
        let old: Vec<_> = cols.iter().map(|&c| gaps(&s, c)).collect();
        s.lay_melt_sheet(0, engine::world::Melt::sheet(b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5), 8.0, s.world.time));
        moved += cols.iter().zip(&old).filter(|(c, o)| gaps(&s, **c) != **o).count();
        let g = s.world.ground();
        for &c in &cols {
            assert!(gaps(&s, c).is_none_or(|n| n == g.gaps(c)), "{c:?}: {:?} in place of {:?}", gaps(&s, c), g.gaps(c));
        }
        if moved > 0 {
            return;
        }
    }
    panic!("no melt moved a stored column");
}

/// A strike that reshapes the land buries what lies loose within its lethal reach (bugs/2026-12-03_14-40-19: 1,605
/// stacks woke in the new rock, thrown out at up to 486 m/s, holding the tick half a second); stacks beyond stay.
#[test]
fn a_scar_buries_the_loose_stacks_near_it() {
    let (_tx, mut s, _c, up, hit) = big_planet();
    let mid = s.world.block_centre(hit);
    let dirt = Stack::new(BLOCKS.id("dirt"), 4);
    let near = s.let_go(mid + up * 3.0, DVec3::ZERO, vec![dirt; 5], (0, 0), 0);
    let far_at = s.world.bodies[0].centre - (mid - s.world.bodies[0].centre);
    let far = s.let_go(far_at, DVec3::ZERO, vec![dirt; 2], (0, 0), 0);
    let m = engine::impact::Meteoroid { p: mid + up * 5.0, v: -up * 2_500.0, size: 60.0 };
    s.meteor_contact(hit, hit, m, None, None, &mut Vec::new());
    assert_eq!(s.world.bodies[0].scars().len(), 1, "a scar");
    assert!(near.iter().all(|id| s.world.rigid.get(*id).is_none()), "the stacks at its middle buried");
    assert!(far.iter().all(|id| s.world.rigid.get(*id).is_some()), "the stacks round the planet left");
}

/// The cost of a scar's iron laid over ticks (bugs/2026-12-05_23-04-35: 100 m of iron-nickel at 1000 m/s held the
/// tick at 1.5 s for 30 ticks: each edit asked its scarred column's height for nothing): the strike's ticks timed
/// until its iron is in and its melt poured. Run: `cargo test --profile play -p server scar_iron_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn scar_iron_cost() {
    let (tx, rx) = channel();
    // `SCAR_SAVE=<save>` strikes in that world instead (its bake read from the repository's root), over
    // `SCAR_CELL=face,i,j` (the bug's: its world.sav, `SCAR_CELL=2,2942,6635`)
    let save = std::env::var("SCAR_SAVE").ok();
    let mut s = match &save {
        Some(p) => {
            std::env::set_current_dir("../..").unwrap();
            Server::from_save(Save::read(std::path::Path::new(p)).unwrap(), rx)
        }
        None => Server::new(2048, 32, 1, rx),
    };
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello("a".into()));
    s.tick();
    let pole = match std::env::var("SCAR_CELL") {
        Ok(v) => {
            let d: Vec<i32> = v.split(',').map(|x| x.parse().unwrap()).collect();
            let c = Block { body: 0, face: d[0] as u8, pos: glam::IVec3::new(d[1], d[2], 0) };
            let b = &s.world.bodies[0];
            b.centre + (s.world.block_centre(c) - b.centre).normalize() * (b.radius + 600.0)
        }
        Err(_) => on_land(&s).0,
    };
    let up = phys::up(&s.world, pole);
    let (hit, _) = engine::edit::aim(&s.world, pole + up * 50.0, -up, 2000.0).expect("ground");
    let m = engine::impact::Meteoroid { p: s.world.block_centre(hit) + up * 5.0, v: -up * 1_000.0, size: 100.0 };
    s.meteor_contact(hit, hit, m, None, None, &mut Vec::new());
    let iron: usize = s.forming.iter().map(|f| f.c.edits.len()).sum();
    // (the ticks laying its iron, then those pouring its melt: the melt's spread is perf-debt's "A scar's strike and
    // its heat")
    let (mut laying, mut pour) = (Vec::new(), Vec::new());
    while (!s.forming.is_empty() || !s.pouring.is_empty()) && laying.len() + pour.len() < 3000 {
        let forming = !s.forming.is_empty();
        let t0 = std::time::Instant::now();
        s.tick();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        if forming { laying.push(ms) } else { pour.push(ms) }
    }
    let stats = |v: &[f64]| (v.len(), v.iter().sum::<f64>() / v.len().max(1) as f64, v.iter().copied().fold(0.0, f64::max));
    let (l, p) = (stats(&laying), stats(&pour));
    eprintln!("{iron} iron edits laid over {} ticks, {:.1} ms mean, {:.1} max; melt poured over {} ticks, {:.1} ms mean, {:.1} max", l.0, l.1, l.2, p.0, p.1, p.2);
    // (the bug's world: a mean of 814 ms before, 107 after; each edit asked its scarred column's height, 58 us, the
    // ore ledger's and the water's, where neither needed it)
    assert!(l.1 < 4.0 * 1000.0 / TICK_HZ, "laying its iron, a tick within four of its time: {:.1} ms mean", l.1);
}

/// ADR 0351: a slower scar's iron is left in its floor, laid over ticks (at most `LENS_MAX` of it).
#[test]
fn a_scars_iron_lies_in_its_floor() {
    let (_tx, mut s, _c, up, hit) = big_planet();
    let m = engine::impact::Meteoroid { p: s.world.block_centre(hit) + up * 5.0, v: -up * 2_500.0, size: 60.0 };
    let mut changed = Vec::new();
    s.meteor_contact(hit, hit, m, None, None, &mut changed);
    assert_eq!(s.world.bodies[0].scars().len(), 1, "a scar");
    assert!(!s.forming.is_empty(), "its iron forming");
    for _ in 0..200 {
        if s.forming.is_empty() {
            break;
        }
        s.form(&mut changed);
    }
    let iron = BLOCKS.id(engine::impact::IMPACTOR);
    let n = changed.iter().filter(|e| e.1 == iron).count() as f64;
    let want = 20_000.0;
    assert!((n - want).abs() < want * 0.25, "{n} iron cells for {want:.0} m3");
    let d = (s.world.block_centre(hit) - s.world.bodies[0].centre).normalize();
    let floor = s.world.air_over_ground(0, d);
    assert_eq!(s.world.block(Block { pos: floor.pos - glam::IVec3::Z, ..floor }), iron, "iron under its middle");
    // its bowl under the sea's level stays dry: no sea in it
    let body = &s.world.bodies[0];
    assert!(body.sea.is_some_and(|sea| (floor.pos.z as f64) < sea), "the floor under the sea's level ({} against {:?})", floor.pos.z, body.sea);
    assert_eq!(body.sea_top(floor.face, floor.pos.x, floor.pos.y), None, "no sea in the bowl");
}

#[test]
fn a_meteorite_falls_by_itself_clear_of_homes_and_is_told_to_those_who_saw_it() {
    use engine::meteorites as mf;
    // the world up to the fall's coming, with a block put at `built` first: where it will strike
    let fall = |built: Option<(Block, &str)>| {
        let (mut s, links) = server_with(2);
        let (pole, _) = on_land(&s);
        for (k, l) in links.iter().enumerate() {
            l.send(ToServer::hello(format!("ape{k}")));
            l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        }
        s.tick();
        let per = mf::slot_s(s.world.rows[0].falls, s.world.bodies[0].year).expect("Terra has falls");
        let now = s.world.time;
        let k = mf::due(s.seed, now, now + 2.0 * per, per).expect("a fall within two slots");
        let first = mf::fall(s.seed, k, per, 0);
        // a home where its first place would strike, the second player on it, the first one round the far side
        let b = &s.world.bodies[0];
        let home = s.world.block_at(b.stand_point(first.dir));
        s.clients[0].marks.home = Some(home);
        let far = b.stand_point(-first.dir);
        links[0].send(ToServer::Move { pos: far.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        links[1].send(ToServer::Move { pos: b.stand_point(first.dir).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
        if let Some((at, block)) = built {
            s.world.set_block(at, BLOCKS.id(block));
        }
        // the clock to half a second before it
        s.tick0 = ((first.t - 0.5) * TICK_HZ).round() as u64 - s.tick;
        for _ in 0..(TICK_HZ as usize) {
            s.tick();
        }
        assert_eq!(s.meteors.len(), 1, "no fall came");
        let hit = s.meteors[0].0;
        let at = s.world.block_centre(hit);
        assert!(at.distance(s.world.block_centre(home)) > mf::CLEAR_M, "it fell {} m from a home", at.distance(s.world.block_centre(home)));
        (s, links, hit)
    };
    // a block built where it would strike (any built block is a base): it strikes elsewhere, clear of it
    let (_, _, was) = fall(None);
    // (a block no one makes, as a crater's ejecta lay, is no base: it strikes there all the same)
    assert_eq!(fall(Some((was, "stone"))).2, was, "a stone put counted as a base");
    let (mut s, links, hit) = fall(Some((was, "planks")));
    let at = s.world.block_centre(hit);
    assert!(at.distance(s.world.block_centre(was)) > mf::CLEAR_M, "it fell {} m from a built block", at.distance(s.world.block_centre(was)));
    let c0 = s.world.bodies[0].centre;
    assert!(s.world.fluid_surface(at + (at - c0).normalize()).is_none(), "it fell into a sea, where nothing is found");
    for _ in 0..((mf::COMING_S + 5.0) * TICK_HZ) as usize {
        s.tick();
    }
    assert!(s.meteors.is_empty(), "it never struck");
    let iron = BLOCKS.id("meteoric iron");
    let got: Vec<Vec<ToClient>> = links.iter().map(drain).collect();
    let said = |k: usize| got[k].iter().filter_map(|m| m.told()).collect::<Vec<_>>();
    let edits: Vec<(Block, u16)> = got.iter().flatten().filter_map(|m| if let ToClient::Edits(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    // (a small one's one cell of it may be taenite, `meteorites::RARE`)
    let taenite = BLOCKS.id("taenite");
    assert!(edits.iter().any(|e| [iron, taenite].contains(&e.1) && s.world.block(e.0) == e.1), "no meteoric iron in its floor");
    assert!(edits.iter().filter(|e| e.1 == 0).count() > 8, "no crater dug");
    let events: Vec<Event> = got.iter().flatten().filter_map(|m| if let ToClient::Events(v) = m { Some(v.clone()) } else { None }).flatten().collect();
    // (seen coming from as far out as it was flown back: `COMING_S`, or less where `Meteoroid::aimed` stopped early, as it
    // does some 9 km out over this small test world)
    assert!(events.iter().any(|e| matches!(e, Event::Meteoroid { secs, .. } if *secs > 5.0 && (*secs as f64) < mf::COMING_S + 1.0)), "not seen coming: {:?}", events.iter().filter(|e| matches!(e, Event::Meteoroid { .. })).collect::<Vec<_>>());
    for k in 0..2 {
        assert!(!said(k).iter().any(|t| t.starts_with("meteorite")), "a fall's numbers said to everyone: {:?}", said(k));
    }
    // who is told is told the way from where it stands
    let c = s.world.bodies[0].centre;
    for k in 0..2 {
        let eye = s.clients[k].phys.pos + phys::up(&s.world, s.clients[k].phys.pos) * phys::EYE;
        assert!(said(k).iter().filter(|t| t.starts_with("A meteorite fell")).all(|t| t.contains(&mf::way(c, eye, at))), "ape{k}: {:?}", said(k));
    }
    // (the two stand on opposite sides: one of them has it over the horizon)
    assert!((0..2).any(|k| said(k).iter().any(|t| t.starts_with("A meteorite fell"))), "nobody saw it: {:?} {:?}", said(0), said(1));
}

/// A cell a forming crater fills and that something later in the same tick empties again is told as it ends up: a block the
/// server no longer has stayed on every player's screen (the soak's seed 68043, a meadow grass that had fallen).
#[test]
fn a_cell_a_crater_lays_and_the_same_tick_empties_is_told_empty() {
    let (mut s, links) = server_with(1);
    let (pole, over) = on_land(&s);
    let l = &links[0];
    l.send(ToServer::hello("a".into()));
    l.send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    l.send(ToServer::Chat("/playmode creative".into()));
    s.tick();
    let ground = Block { pos: over.pos - glam::IVec3::Z, ..over };
    drain(l);
    // the crater lays a torch over the ground, which the player digs in that tick: nothing holds it, so it drops
    l.send(ToServer::Edit { seq: 1, shape: Shape::one(ground), material: AIR, put: None });
    let c = engine::impact::Crater { edits: vec![(over, BLOCKS.id("torch"))], ..Default::default() };
    s.forming.push(crate::commands::Forming { hit: ground, s: engine::impact::DEFAULT, c, next: 0, thrown: true, t0: std::time::Instant::now(), block: None, scar: true });
    s.tick();
    assert_eq!((s.world.block(ground), s.world.block(over)), (AIR, AIR));
    let told = drain(l).into_iter().filter_map(|m| if let ToClient::Edits(v) = m { Some(v) } else { None }).flatten().filter(|e| e.0 == over).last();
    assert_eq!(told, Some((over, AIR)), "the last the player is told of it");
}

/// A server of the worlds at their true size, with no maps, and one survival walker in a space suit on the ground of `body`; its ground was made flat by nobody.
fn walker_on(body: &str) -> (Server, Link<ToServer, ToClient>, usize) {
    use engine::bodies::{moon_columns, NEW_TERRA};
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(NEW_TERRA, moon_columns(NEW_TERRA), 3, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let b = s.world.find(body).unwrap();
    stand(&mut s, b, DVec3::new(0.3, 0.8, 0.52).normalize());
    let suit = ITEMS.named("space suit").unwrap();
    s.clients[0].slots[engine::items::wear_slot(1)] = Some(Stack::new(suit, 1));
    (0..TICK_HZ as usize * 2).for_each(|_| s.tick());
    assert!(s.clients[0].shade[1] > 0.2 && s.clients[0].vitals.dead.is_none(), "out under the sky");
    drain(&l);
    (s, l, b)
}

fn stand(s: &mut Server, b: usize, d: DVec3) {
    let at = s.world.air_over_ground(b, d);
    s.clients[0].phys.pos = s.world.block_centre(at);
    s.clients[0].phys.vel = DVec3::ZERO;
}

/// Runs a shower round the walker to its end: its cards and the craters it left.
fn shower(s: &mut Server, l: &Link<ToServer, ToClient>) -> (Vec<String>, Vec<(Block, f64)>) {
    s.shower_asker = Some(s.clients[0].player.id);
    let mut got = Vec::new();
    for _ in 0..((engine::strikes::STRIKES.warn_s + 25.0) * TICK_HZ) as usize {
        s.tick();
        got.extend(drain(l));
    }
    let hits = events(&got).into_iter().filter_map(|e| if let Event::Impact { at, radius, .. } = e { Some((at, radius as f64)) } else { None }).collect();
    (got.into_iter().filter_map(|m| m.told()).collect(), hits)
}

/// A shower on a world without air: told ahead with where it lands, who stands in a crater dies, who left lives, and nothing is thrown past its reach.
#[test]
fn a_shower_is_told_ahead_and_kills_who_stays() {
    let (mut s, l, b) = walker_on("Callisto");
    let before = s.world.rigid.list.len();
    let (said, hits) = shower(&mut s, &l);
    assert!(!hits.is_empty() && said.iter().any(|t| t.contains("in 25 s")), "{said:?}");
    assert!(s.meteors.is_empty() && s.world.rigid.list.len() == before, "no block flies off");
    for (at, r) in &hits {
        assert!(at.body as usize == b && (2.7..7.2).contains(r), "{r}");
    }
    // standing where one comes down, and well out of it
    for (off, dies) in [(1.0, true), (40.0, false)] {
        let (mut s, _l, b) = walker_on("Callisto");
        let hit = s.world.air_over_ground(b, DVec3::new(0.3, 0.8, 0.52).normalize());
        let mid = s.world.block_centre(hit) - phys::up(&s.world, s.world.block_centre(hit)) * off;
        let me = s.clients[0].player.id;
        s.struck_near(b, mid, 5.0, Some(&[me + 1]));
        assert!(s.clients[0].vitals.dead.is_none(), "nobody told them");
        s.struck_near(b, mid, 5.0, Some(&[me]));
        assert_eq!(s.clients[0].vitals.dead.is_some(), dies, "{off} m off");
    }
}

/// On every world that has showers who walks out of the rings from when they are told is not hurt, tiny moon or planet; who stays put is, now and then.
#[test]
fn who_walks_out_of_the_rings_lives() {
    let (mut s, l, _) = walker_on("Callisto");
    let (mut stood, mut all, mut bad) = (0, 0, Vec::new());
    for b in 1..s.world.bodies.len() {
        let name = s.world.bodies[b].name.clone();
        if engine::strikes::row(&name).is_none() {
            continue;
        }
        for d in [DVec3::new(0.3, 0.8, 0.52), DVec3::new(-0.6, 0.2, 0.77)] {
            for heeds in [false, true] {
                (s.meteors.clear(), s.quiet.clear(), s.warned.clear(), s.world.rigid.list.clear());
                s.clients[0].vitals = Default::default();
                // (a fresh suit, and none of the dose of the worlds before)
                s.clients[0].dose = Default::default();
                s.clients[0].slots[engine::items::wear_slot(1)] = Some(Stack::new(ITEMS.named("space suit").unwrap(), 1));
                stand(&mut s, b, d.normalize());
                s.shower_asker = Some(s.clients[0].player.id);
                let from = s.clients[0].phys.pos;
                let (mut least, mut went) = (u8::MAX, 0.0f64);
                for _ in 0..((engine::strikes::STRIKES.warn_s + 25.0) * TICK_HZ) as usize {
                    let feet = s.clients[0].phys.pos;
                    // (out of every ring it can see: straight away from the nearest it stands in)
                    let ring = |m: &(Block, engine::impact::Meteoroid, u64)| {
                        let at = s.world.block_centre(m.0);
                        (at.distance(feet) - engine::strikes::reach(engine::strikes::crater(&s.world, m.0, m.1.v, m.1.size)), at)
                    };
                    let inside = s.meteors.iter().map(ring).filter(|r| r.0 < 2.0).min_by(|a, b| a.0.total_cmp(&b.0));
                    let away = inside.map(|r| phys::tangent(feet - r.1, phys::up(&s.world, feet), DVec3::X)).filter(|_| heeds);
                    let walk = away.map_or(Input::default(), |w| Input { mv: [1.0, 0.0], fwd: w.as_vec3().to_array(), jump: s.clients[0].phys.on_ground && s.tick % 40 == 0, ..Default::default() });
                    l.send(ToServer::Input(walk));
                    s.tick();
                    drain(&l);
                    least = least.min(if s.clients[0].vitals.dead.is_some() { 0 } else { s.clients[0].vitals.health });
                    went = went.max(s.clients[0].phys.pos.distance(from));
                    if least == 0 {
                        break;
                    }
                }
                let hurt = least < vitals::MAX;
                if hurt {
                    println!("{name} {d}: {least} left, heeds {heeds}, went {went:.0} m, {:?}", s.clients[0].vitals.dead);
                }
                if heeds && hurt {
                    bad.push(format!("{name}: {least} left, went {went:.0} m, {:?}", s.clients[0].vitals.dead));
                }
                all += !heeds as u32;
                stood += (!heeds && hurt) as u32;
            }
        }
    }
    println!("{stood} of {all} who stood still were hurt");
    assert!(stood > 5 && bad.is_empty(), "{stood} {bad:#?}");
}

/// On every world that has showers, north and south, each meteorite flies as long as was told: a small moon's sphere ends a few km out, within its flight.
#[test]
fn every_shower_keeps_its_warning() {
    let (mut s, _l, _) = walker_on("Callisto");
    let id = s.clients[0].player.id;
    for b in 1..s.world.bodies.len() {
        let name = s.world.bodies[b].name.clone();
        let Some(row) = engine::strikes::row(&name) else { continue };
        for d in [DVec3::new(0.3, 0.8, 0.52), DVec3::new(0.3, -0.2, -0.9), DVec3::new(-0.5, 0.1, 0.9)] {
            stand(&mut s, b, d.normalize());
            (s.meteors.clear(), s.quiet.clear(), s.world.rigid.list.clear());
            let (feet, rocks) = (s.clients[0].phys.pos, (0..3).flat_map(|k| row.shower(5, id, k)).collect::<Vec<_>>());
            let mut n = 0;
            for r in &rocks {
                let sh = skyfall::Shower::at(id, b, feet, s.tick);
                let Some((hit, _)) = s.drop_rock(&sh, r) else { continue };
                let (_, _, due) = s.meteors.pop().unwrap();
                let secs = (due - s.tick) as f64 / TICK_HZ;
                assert!((secs - engine::strikes::STRIKES.warn_s - r.after).abs() < 1.5, "{name} {hit:?}: {secs} s");
                n += 1;
            }
            assert!(n * 2 >= rocks.len(), "{name} {d}: {n} of {} come down", rocks.len());
        }
    }
}

/// One flying is called off when a wall is put where it lands; by whoever did.
#[test]
fn a_shower_goes_by_what_was_put_there_since() {
    let (mut s, _l, b) = walker_on("Callisto");
    let id = s.clients[0].player.id;
    let row = engine::strikes::row("Callisto").unwrap();
    let sh = skyfall::Shower::at(id, b, s.clients[0].phys.pos, s.tick);
    let (hit, _) = (0..9).flat_map(|k| row.shower(5, id, k)).find_map(|r| s.drop_rock(&sh, &r)).unwrap();
    assert!(!s.spared(hit));
    s.world.set_block(Block { pos: hit.pos + glam::IVec3::new(9, 0, 1), ..hit }, BLOCKS.id("workbench"));
    assert!(s.spared(hit));
}

/// None comes near what somebody built, dug or parked, however often it is asked for; and none to who is under a roof or on a world with air.
#[test]
fn a_shower_spares_what_is_built() {
    let (mut s, l, b) = walker_on("Ceres");
    let at = s.world.block_at(s.clients[0].phys.pos);
    let wall = Block { pos: at.pos + glam::IVec3::new(4, 0, 0), ..at };
    s.world.set_block(wall, BLOCKS.id("steel"));
    let p = s.world.block_centre(wall);
    let mut n = 0;
    for _ in 0..4 {
        let (_, hits) = shower(&mut s, &l);
        for (hit, r) in hits {
            let far = s.world.block_centre(hit).distance(p);
            assert!(far > 45.0 && far - 3.0 * r > 20.0, "{far} m off");
            n += 1;
        }
        s.clients[0].vitals = Default::default();
    }
    assert!(n > 0, "and still they fall out in the open");
    assert_eq!(s.world.block(wall), BLOCKS.id("steel"));
    // by itself, once in its window, and none under a roof
    let every = engine::strikes::row("Ceres").unwrap().every_s;
    let id = s.clients[0].player.id;
    let t = (0..every as usize * 2).map(|k| s.world.time + k as f64).find(|t| engine::strikes::row("Ceres").unwrap().due(s.seed, id, *t, t + 1.0).is_some()).unwrap();
    for (shade, falls) in [([0.0; 2], false), ([1.0; 2], true)] {
        s.shower_t = Some(t);
        s.world.time = t + 1.0;
        s.clients[0].shade = shade;
        stand(&mut s, b, DVec3::new(-0.6, 0.2, 0.77).normalize());
        s.showers();
        s.showers();
        assert_eq!(!s.meteors.is_empty(), falls, "under the sky: {falls}");
    }
}

/// A solar storm bites some times as hard near the sun, and nowhere softer than at home's distance.
#[test]
fn a_solar_storm_is_worse_near_the_sun() {
    let (s, ..) = walker_on("Luna");
    let at = |n: &str| engine::radiation::near_sun(&s.world, s.world.find(n).unwrap());
    println!("Mercury {:.2} Venus {:.2} Luna {:.2} Mars {:.2}", at("Mercury"), at("Venus"), at("Luna"), at("Mars"));
    assert!(at("Mercury") > 2.0 && at("Mercury") <= 4.0 && (at("Luna") - 1.0).abs() < 0.1 && at("Pluto") == 1.0);
}
