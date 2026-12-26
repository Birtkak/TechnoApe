use super::*;

/// The live air (W3): a server on a baked map runs it, sends each player the air where it stands every
/// `AIR_EVERY` ticks, and a save carries it on to the same weather as the server that kept running.
#[test]
fn a_player_is_sent_the_live_air_and_a_save_carries_it_on() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    for _ in 0..engine::net::AIR_EVERY * 3 {
        s.tick();
    }
    let airs: Vec<engine::weather::Here> = drain(&c).into_iter().filter_map(|m| if let ToClient::Air(h) = m { h } else { None }).collect();
    assert_eq!(airs.len(), 3, "one at ticks 0, 40 and 80");
    assert!((-40.0..50.0).contains(&airs[0].temp) && (0.0..=1.0).contains(&airs[0].cover), "{:?}", airs[0]);
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert!(save.air.is_some());
    let mut back = Server::from_save(save, channel().1);
    for _ in 0..200 {
        s.tick();
        back.tick();
    }
    let view = |s: &Server| s.weather.as_ref().map(|w| (w.view().t, w.view().hash));
    assert_eq!(view(&back), view(&s));
    assert_eq!(view(&s).unwrap().0, 10.0, "the step to 10 s handed over at tick 200 and shown at 220");
    // the air at the player's height over the sea in metres, not over the sea's layer number (ADR 0072):
    // the one sent at tick 320 against where the player stands then
    s.tick();
    let sent = drain(&c).into_iter().filter_map(|m| if let ToClient::Air(h) = m { h } else { None }).next_back().unwrap();
    let b = &s.world.bodies[0];
    let pos = s.clients[0].phys.pos;
    let want = s.weather.as_ref().unwrap().here((pos - b.centre).normalize(), b.over_sea(pos).unwrap());
    assert!((sent.temp - want.temp).abs() < 0.05, "sent {} C, the air {} m over the sea is {} C", sent.temp, b.over_sea(pos).unwrap(), want.temp);
}

/// No air off the planet (bug 2026-12-09_19-42-20, "there is no wind on the moon"): a player on Luna, which has no
/// air grid, is told there is none, so the wind it last had on Terra does not blow its flags and chimes there.
#[test]
fn a_player_on_an_airless_body_is_sent_no_air() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&c);
    let luna = &s.world.bodies[1];
    s.clients[0].phys.pos = luna.centre + glam::DVec3::X * (luna.radius + 3.0);
    assert_ne!(s.world.frame_at(s.clients[0].phys.pos), 0);
    for _ in 0..engine::net::AIR_EVERY {
        s.tick();
    }
    let airs: Vec<Option<engine::weather::Here>> = drain(&c).into_iter().filter_map(|m| if let ToClient::Air(h) = m { Some(h) } else { None }).collect();
    assert_eq!(airs, vec![None], "told once a round that there is no air");
}

/// The live rain feeds the rivers (W5, ADR 0059; in the water cycle the coarse land, ADR 0236 stage 3): the air hands
/// its runoff on, and the air's ledger plus the water's stays whole every tick.
#[test]
fn the_live_rain_feeds_the_rivers_and_both_ledgers_hold() {
    // (seed 5: on hill country seed 7's small planet has its reaches under 3 air cells, none rained on in 400 ticks;
    // generation 14's had them under 8, one handed a single unit. Seed 5's has them under 24 and they take 2,951)
    let mut s = Server::baked(1536, 32, 5, channel().1);
    for _ in 0..400 {
        s.tick();
        assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0), "tick {}", s.tick);
    }
    // (in the water cycle, ADR 0236 stage 3, the runoff feeds the coarse land, not the reaches: stored water takes
    // from it only at a hand-over, `world::cycle_tests`)
    assert!(s.weather.as_ref().unwrap().land_state().is_some(), "the coarse land steps under the air");
}

/// A save mid-air-job carries on (W5): the loaded server lands that job when the running one does, with the same water
/// and air. (Until ADR 0470 on a generation 13 world, whose reaches were fed rain.)
#[test]
fn a_save_mid_rain_carries_on_to_the_same_water() {
    let mut s = Server::baked_warp(1536, 32, 7, 0.0, engine::world::GENERATION, channel().1);
    while s.tick < 400 || s.tick % 200 != 10 {
        s.tick();
    }
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let state = |s: &Server| {
        let w = &s.world.water;
        (postcard::to_allocvec(&(w.all(), w.sea_extra, &w.reach_extra, &w.rain_held, w.rained, w.cycle_in, w.cycle_out)).unwrap(), s.weather.as_ref().map(|w| (w.view().hash, w.ledger())))
    };
    for t in 0..400 {
        s.tick();
        back.tick();
        if t >= 12 && state(&back) != state(&s) {
            let (a, b) = (state(&back), state(&s));
            let (wa, wb) = (&back.world.water, &s.world.water);
            panic!("{t} ticks after the save (tick {} / {}): water {} air {:?} / {:?}; rained {} / {}, extra {} / {}, sea {} / {}, stored {} / {}", back.tick, s.tick, a.0 == b.0, a.1, b.1, wa.rained, wb.rained, wa.reach_extra.values().sum::<i64>(), wb.reach_extra.values().sum::<i64>(), wa.sea_extra, wb.sea_extra, wa.stored(), wb.stored());
        }
    }
    assert!(s.world.water.cycle_out != 0 || s.world.water.cycle_in != 0 || s.weather.as_ref().is_some_and(|w| w.land_state().is_some()), "the cycle ran");
    assert_eq!((back.air_ledger(), back.water_ledger()), (Some(0), 0));
}

/// Frozen lava short of a block survives a save (the review of the two constants): a sheet of half a block frozen
/// through, with no lava beside it, is a column's remainder, booked, that a save and a load keep.
#[test]
fn a_frozen_sheet_short_of_a_block_survives_a_save() {
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    let mut s = Server::baked(1536, 32, 7, channel().1);
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let z0 = b.layer_of(b.col_height(f, i, j)).floor() as i32 - 3;
    for z in 0..3 {
        s.world.set_block(Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z0 + z) }, AIR);
    }
    let col = engine::liquid::Col::new(0, f, i, j);
    {
        let World { bodies, edits, water, time, .. } = &mut s.world;
        let g = engine::world::Solid::at(bodies, edits, *time);
        assert!(water.pour_kind(&g, col, z0, U / 2, lava));
    }
    for _ in 0..3600 {
        s.world.cool_fluids(1.0, |_| false);
        if s.world.water.total_of(lava) == 0 {
            break;
        }
    }
    assert_eq!(s.world.water.total_of(lava), 0, "it froze through");
    let held = s.world.water.crust.clone();
    assert_eq!(held.values().map(|x| x.1).sum::<i64>(), s.world.water.froze[&lava], "what froze is held, short of a block: {held:?}");
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.water.crust, held, "through the save");
}

/// Lava's heat survives a save (lava basics, draft): poured lava cooled a minute keeps its temperature and what froze,
/// as bytes after the layout; a water-only world writes the very same bytes.
#[test]
fn poured_lavas_heat_survives_a_save_and_water_alone_writes_the_bytes_it_did() {
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    for kind in [lava, engine::fluids::WATER] {
        let mut s = Server::baked(1536, 32, 7, channel().1);
        let b = s.world.bodies[0].clone();
        let (f, i0, j0) = b.locate(b.spawn);
        let (f, i0, j0) = (f as u8, i0 as i32, j0 as i32);
        let z_of = |i: i32, j: i32| b.layer_of(b.col_height(f, i, j)).floor() as i32 - 3;
        // (a hole under the table near the spawn: the land decides where the table stands, so it is looked for)
        let (i, j) = (0..64 * 64)
            .map(|k| (i0 + k % 64 - 32, j0 + k / 64 - 32))
            .find(|&(i, j)| b.aquifer(f, i, j).is_some() && b.table_at(f, i, j).is_some_and(|t| t > z_of(i, j) as f64 + 0.5))
            .expect("a column near the spawn whose table stands in a 3 m hole");
        let z0 = z_of(i, j);
        for z in 0..3 {
            s.world.set_block(Block { body: 0, face: f, pos: glam::IVec3::new(i, j, z0 + z) }, AIR);
        }
        let col = engine::liquid::Col::new(0, f, i, j);
        {
            let World { bodies, edits, water, time, .. } = &mut s.world;
            let g = engine::world::Solid::at(bodies, edits, *time);
            assert!(water.pour_kind(&g, col, z0, U / 2, kind));
        }
        // (a minute: on the world's heat, 2026-11-24, half a block of lava freezes through in minutes)
        for _ in 0..60 {
            s.world.cool_fluids(1.0, |_| false);
        }
        let snap = s.snapshot();
        let bytes = snap.to_bytes();
        if kind == engine::fluids::WATER {
            // (the hole lies under the table: its water trades with the aquifer, ADR 0190, whose tail is the last)
            assert!(snap.ground != save::GroundTail::default(), "the dug hole's water touched the aquifer");
            // (and its stored columns' generated shares, the tail after it: kept so a load counts the water as it was)
            assert_eq!(snap.gens.len(), snap.water.len(), "a generated share a stored column");
            // (and what the hole's blocks weighed, a tail of its own)
            assert_eq!(snap.weight.1.len(), 3, "the three dug cells wait to be weighed");
            let snap = Save { ground: Default::default(), gens: Vec::new(), land: None, weight: Default::default(), ..snap };
            assert!(snap.heat == save::Heat::default() && snap.to_bytes() == postcard::to_allocvec(&snap).unwrap(), "water alone: the layout's bytes");
            continue;
        }
        let t = s.world.water.temp_at(col, z0).expect("the lava's heat");
        assert!(t < 1150.0, "cooled from its pour: {t} C");
        let back = Server::from_save(Save::from_bytes(&bytes).unwrap(), channel().1);
        assert_eq!(back.world.water.temp_at(col, z0), Some(t), "its heat through the save");
        assert_eq!(back.world.water.froze, s.world.water.froze, "what froze through the save");
        assert_eq!(back.world.water.counted_of(lava), s.world.water.counted_of(lava));
        // a short or corrupt heat tail loads the save without it, and the lava takes its pour heat again rather
        // than lying liquid for ever with none
        let layout = postcard::to_allocvec(&snap).unwrap();
        // (one cut in the last tail, the heats' fluids, keeps the heats: a save before them names none, lava's)
        let cut = Server::from_save(Save::from_bytes(&bytes[..bytes.len() - 1]).unwrap(), channel().1);
        assert_eq!(cut.world.water.temp_at(col, z0), Some(t), "its heat without the fluids' tail");
        let heat = postcard::to_allocvec(&snap.heat).unwrap();
        for bad in [[layout.clone(), heat[..heat.len() - 1].to_vec()].concat(), [layout.clone(), vec![0xff; 3]].concat()] {
            let back = Server::from_save(Save::from_bytes(&bad).expect("loads without the heat"), channel().1);
            assert_eq!(back.world.water.temp_at(col, z0), Some(1150.0), "the pour heat on a lava with none");
            assert_eq!(back.world.water.counted_of(lava), s.world.water.counted_of(lava));
        }
    }
}

/// Ice blocks of the edits are followed again on load (water's phases): saved and restored twice, each is followed
/// once, the list grows by nothing, and water's ledger is exact.
#[test]
fn ice_edits_reloaded_twice_are_each_followed_once_and_the_ledger_holds() {
    let (mut s, _links) = server_with(1);
    let ice = engine::blocks::BLOCKS.id("ice");
    let b = s.world.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let top = b.layer_of(b.col_height(f, i, j)).ceil() as i32 + 2;
    let at = |k: i32| Block { body: 0, face: f, pos: glam::IVec3::new(i + k, j, top + 2) };
    for k in 0..3 {
        s.world.set_block(at(k), ice);
    }
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let again = Server::from_save(Save::from_bytes(&back.snapshot().to_bytes()).unwrap(), channel().1);
    let watched = |s: &Server| (0..3).filter(|&k| s.world.water.ice_melted(engine::world::World::col(at(k)), top + 2).is_some()).count();
    assert_eq!((watched(&back), back.world.water.watched_ice(), back.water_ledger()), (3, 3, 0));
    assert_eq!((watched(&again), again.world.water.watched_ice(), again.water_ledger()), (3, 3, 0));
}

/// Eruptions (draft): `/erupt` fills the nearest live chamber to bursting; the next heat step opens it and its lava
/// pours by the world's clock, told in chat; two servers of one seed erupt alike to the tick.
#[test]
fn an_eruption_on_the_server_comes_the_same_to_the_tick_twice() {
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    let run = || {
        let (tx, rx) = channel();
        let mut s = Server::baked(768, engine::bodies::moon_columns(768), 2, rx);
        let (l, sv) = local();
        tx.send(sv).unwrap();
        l.send(ToServer::Chat("/erupt".into()));
        let mut log = Vec::new();
        for _ in 0..120 * TICK_HZ as usize {
            s.tick();
            log.extend(drain(&l).into_iter().filter_map(|m| Some((s.tick, m.told()?))));
            log.push((s.tick, format!("{} {}", s.world.water.erupted, s.world.water.total_of(lava))));
        }
        (log, s.world.water.all(), s.world.water.erupted)
    };
    let (a, b) = (run(), run());
    let said: Vec<&(u64, String)> = a.0.iter().filter(|l| !l.1.starts_with(|c: char| c.is_ascii_digit())).collect();
    eprintln!("{said:?}, {} m3 poured", a.2 as f64 / U as f64);
    assert!(said.iter().any(|l| l.1.contains("chamber is full")) && said.iter().any(|l| l.1.starts_with("A volcano erupts")) && said.iter().any(|l| l.1.starts_with("The volcano is quiet again")), "{said:?}");
    assert!(a.2 > 10 * U, "lava poured: {}", a.2);
    assert!(a == b, "the same eruption twice");
}

/// A volcano's eruption is told to who can see its plume: not to one far off, then once as they come near, and that it is over to who heard it.
#[test]
fn a_volcano_is_told_to_who_sees_it() {
    use engine::world::Stage;
    let (tx, rx) = channel();
    let mut s = Server::baked(768, engine::bodies::moon_columns(768), 2, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let body = s.world.bodies[0].clone();
    let (k, c) = body.craters().iter().enumerate().find(|(_, c)| c.lake.is_some()).expect("a live one");
    let d = body.dir(c.face as usize, c.at.0, c.at.1);
    s.world.water.chambers = vec![(0.0, false); body.craters().len()];
    drain(&l);
    let mut hears = |up: f64, open: bool, stages: &[(usize, Stage)]| {
        s.clients[0].phys.pos = body.centre + d * (body.radius + up);
        s.world.water.chambers[k].1 = open;
        s.tell_volcanoes(stages);
        drain(&l).into_iter().filter_map(|m| m.told()).filter(|t| t.contains("volcano")).collect::<Vec<_>>()
    };
    let far = engine::events::ERUPT_SEEN + 500.0;
    assert!(hears(far, false, &[(k, Stage::Stirs)]).is_empty() && hears(far, true, &[(k, Stage::Erupts)]).is_empty());
    let near = hears(100.0, true, &[]);
    assert!(near.len() == 1 && near[0].starts_with("A volcano erupts"), "{near:?}");
    assert!(hears(100.0, true, &[]).is_empty(), "once");
    assert!(hears(100.0, false, &[(k, Stage::Ends)])[0].starts_with("The volcano is quiet again"));
    assert!(hears(100.0, false, &[(k, Stage::Stirs)])[0].starts_with("A volcano is about to erupt"));
}

/// An eruption is an event (bugs/2026-11-25_20-16-52, ADR 0220): each second its conduit is open
/// every client within `events::ERUPT_SEEN` (beyond `PERCEIVE`) is told of it at its crater's lake (`Event::Erupt`, its plume, glow and rumble), and
/// its lava pours fast enough to run down the cone while one watches (tens of cubic metres a second, not one).
#[test]
fn an_eruption_tells_the_clients_in_sight_each_second_and_pours_fast() {
    let (tx, rx) = channel();
    let mut s = Server::baked(768, engine::bodies::moon_columns(768), 2, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    let k = s.world.force_eruption(s.world.bodies[0].centre).expect("a live volcano");
    let c = s.world.bodies[0].craters()[k].clone();
    let lake = engine::world::Block { body: 0, face: c.face, pos: glam::IVec3::new(c.at.0.floor() as i32, c.at.1.floor() as i32, c.lake.unwrap()) };
    let (mut told, mut open_s, mut poured_5s) = (0, 0, None);
    for _ in 0..30 * TICK_HZ as usize {
        s.tick();
        for m in drain(&l) {
            if let ToClient::Events(v) = m {
                told += v.iter().filter(|e| **e == engine::events::Event::Erupt { at: lake }).count();
            }
        }
        if s.tick.is_multiple_of(TICK_HZ as u64) && s.world.water.chambers[k].1 {
            open_s += 1;
            if open_s == 5 {
                poured_5s = Some(s.world.water.erupted);
            }
        }
    }
    let far = s.world.block_centre(lake).distance(s.clients[0].phys.pos);
    assert!(far > engine::events::PERCEIVE, "the client stands {far:.0} m off");
    assert!(open_s > 0 && told >= open_s, "told {told} times over {open_s} open seconds");
    // (a chamber spent within five seconds poured faster still)
    assert!(poured_5s.map_or(open_s < 5, |n| n >= 50 * U), "five seconds poured {poured_5s:?}");
    // and a client beyond `ERUPT_SEEN` (on another body) is not told (the review of ADR 0220: Luna heard Terra's)
    while s.world.water.chambers[k].1 {
        s.tick();
        drain(&l);
    }
    s.world.force_eruption(s.world.bodies[0].centre).unwrap();
    let (mut away, mut open) = (0, 0);
    for _ in 0..5 * TICK_HZ as usize {
        s.clients[0].phys.pos = s.world.bodies[0].centre + glam::DVec3::X * 1e7;
        s.tick();
        open += s.world.water.chambers[k].1 as usize;
        away += drain(&l).iter().map(|m| if let ToClient::Events(v) = m { v.iter().filter(|e| matches!(e, engine::events::Event::Erupt { .. })).count() } else { 0 }).sum::<usize>();
    }
    assert!(open > 0 && away == 0, "told {away} times from {} m off", 1e7);
}

/// A recording started from a save taken mid-eruption replays to the same hash: the recording carries the save's
/// tails (the chambers, the heats, what was booked), so the replay's chamber is open and pours as the recorded one.
#[test]
fn a_recording_from_a_save_taken_mid_eruption_replays_to_the_same_hash() {
    let mut s = Server::baked(768, engine::bodies::moon_columns(768), 2, channel().1);
    let k = s.world.force_eruption(s.world.bodies[0].centre).expect("a live volcano");
    while !(s.world.water.chambers[k].1 && s.world.water.erupted > 4 * U && s.tick.is_multiple_of(TICK_HZ as u64)) {
        s.tick();
        assert!(s.tick < 60 * TICK_HZ as u64, "it erupted");
    }
    let mut back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    let dir = std::env::temp_dir().join(format!("technoape-erupt-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let rec = dir.join("e.rec");
    back.record(&rec).unwrap();
    for _ in 0..40 * TICK_HZ as usize {
        back.tick();
    }
    let r = replay(&rec, None).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(r.checks >= 39 && r.diverged.is_none(), "{} checks, diverged {:?}", r.checks, r.diverged);
    assert_eq!((r.server.hash(), r.server.world.water.erupted), (back.hash(), back.world.water.erupted));
}

/// Chambers through a save (draft): saved mid-eruption, the loaded server carries on the fill, open conduit and lava; a
/// save without the tail loads each chamber where the seed starts it; no live volcano, no chamber saved.
#[test]
fn a_chamber_survives_a_save_and_a_save_without_it_loads() {
    let lava = engine::fluids::FLUIDS.now().kind("lava").unwrap();
    let mut s = Server::baked(768, engine::bodies::moon_columns(768), 2, channel().1);
    let k = s.world.force_eruption(s.world.bodies[0].centre).expect("a live volcano");
    // (saved on a second, so the loaded server's heat steps, from its tick 0, fall where the running one's do)
    while !(s.world.water.chambers[k].1 && s.world.water.erupted > 4 * U && s.tick.is_multiple_of(TICK_HZ as u64)) {
        s.tick();
        assert!(s.tick < 60 * TICK_HZ as u64, "it erupted");
    }
    let snap = s.snapshot();
    let bytes = snap.to_bytes();
    let mut back = Server::from_save(Save::from_bytes(&bytes).unwrap(), channel().1);
    // (the chambers to the bit, and lava's ledger whole in both: where a loaded server's stored lava runs after a load
    // is the liquid save's, not this)
    let state = |s: &Server| {
        let w = &s.world.water;
        let booked = w.counted_of(lava) + w.froze.get(&lava).copied().unwrap_or(0) + w.vapour.get(&lava).copied().unwrap_or(0);
        (w.chambers.iter().map(|c| (c.0.to_bits(), c.1)).collect::<Vec<_>>(), w.erupted, booked - w.erupted)
    };
    assert_eq!(state(&back), state(&s), "through the save");
    // (an eruption of 83 % of the chamber pours some 67 s on this planet: ADR 0236 stage 4)
    for _ in 0..120 * TICK_HZ as usize {
        s.tick();
        back.tick();
        assert_eq!(state(&back), state(&s), "carried on, tick {}", s.tick);
        if !s.world.water.chambers[k].1 {
            break;
        }
    }
    assert!(!s.world.water.chambers[k].1, "and ended");
    let tail = postcard::to_allocvec(&snap.chambers).unwrap();
    // (an old save ends before the chambers: without the stored columns' generated shares, the bodies (the lava
    // bombs in flight), the coarse land or the vents that never erupt, later tails, either)
    let bytes = Save { gens: Vec::new(), rigid: Default::default(), land: None, quiet: Vec::new(), ..snap }.to_bytes();
    let old = Server::from_save(Save::from_bytes(&bytes[..bytes.len() - tail.len()]).unwrap(), channel().1);
    assert!(old.world.water.chambers.is_empty() && old.world.water.erupted == 0, "an old save: no chambers");
    assert_eq!(old.world.chamber(k).map(|c| c.fill), Server::baked(768, engine::bodies::moon_columns(768), 2, channel().1).world.chamber(k).map(|c| c.fill), "where the seed starts it");
    let mut quiet = Server::new(256, 32, 1, channel().1);
    for _ in 0..5 * TICK_HZ as usize {
        quiet.tick();
    }
    let snap = quiet.snapshot();
    assert!(snap.chambers == save::Chambers::default() && snap.to_bytes() == postcard::to_allocvec(&snap).unwrap(), "no live volcano: the layout's bytes");
}

/// Snow in eighths (ADR 0189): columns round a player go live, get three eighths sent, survive save and load, and
/// return to the air on an empty server; two runs of one seed agree; both ledgers hold; digging under it takes the
/// snow.
#[test]
fn live_snow_is_sent_saved_reloaded_and_replays_to_the_same_hash() {
    let start = || {
        let (tx, rx) = channel();
        let mut s = Server::baked(1536, 32, 7, rx);
        // (the snow's own mechanics: its second on every live column, whatever the air)
        s.snow_always = true;
        let (c, sv) = local();
        tx.send(sv).unwrap();
        for _ in 0..TICK_HZ as u64 + 1 {
            s.tick();
        }
        (s, c)
    };
    let (mut s, c) = start();
    assert_eq!(s.world.snow.cols.len(), 33 * 33, "the live square round the player");
    let cols = snow_on(&mut s);
    drain(&c);
    s.tick();
    while s.tick % TICK_HZ as u64 != 1 {
        s.tick();
    }
    assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0));
    let sent: Vec<_> = drain(&c).into_iter().filter_map(|m| if let ToClient::Layers(v) = m { Some(v) } else { None }).flatten().collect();
    assert!(sent.len() >= cols.len() * 9 / 10 && sent.iter().all(|(_, x)| x.is_some_and(|x| x.eighths >= 2)), "{} of {} columns sent", sent.len(), cols.len());
    let snap = s.snapshot();
    assert!(snap.snow != engine::snow::State::default() && snap.to_bytes().len() > postcard::to_allocvec(&snap).unwrap().len(), "a tail");
    let mut back = Server::from_save(Save::from_bytes(&snap.to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.snow.state(), s.world.snow.state(), "the snow through the save");
    assert_eq!(back.world.snow.seen, s.world.snow.seen, "and what it shows");
    assert_eq!((back.air_ledger(), back.water_ledger()), (Some(0), 0));
    for _ in 0..3 * TICK_HZ as u64 {
        back.tick();
        assert_eq!((back.air_ledger(), back.water_ledger()), (Some(0), 0), "tick {}", back.tick);
    }
    assert!(back.world.snow.cols.is_empty() && back.world.snow.lent == back.world.snow.owing(), "no player: all of it given back");
    // two runs of one seed agree
    let (mut again, _c2) = start();
    snow_on(&mut again);
    while again.tick < s.tick {
        again.tick();
    }
    for _ in 0..30 * TICK_HZ as u64 {
        s.tick();
        again.tick();
        assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0), "tick {}", s.tick);
    }
    assert_eq!((again.hash(), again.world.snow.state()), (s.hash(), s.world.snow.state()), "two runs of one seed");
    // a dig of the ground under three eighths takes the snow, not the block
    let me = s.world.block_at(s.clients[0].phys.pos);
    let (&k, l) = s.world.snow.cols.iter().filter(|(_, l)| l.units >= engine::snow::EIGHTH).min_by_key(|(k, _)| (k.i() - me.pos.x).abs() + (k.j() - me.pos.y).abs() + 1000 * (k.i() == me.pos.x && k.j() == me.pos.y) as i32).expect("snow left after 30 s");
    let b = Block { body: 0, face: k.face(), pos: glam::IVec3::new(k.i(), k.j(), l.floor - 1) };
    let was = s.world.block(b);
    let mut changed = Vec::new();
    assert!(s.edit(0, &engine::edit::Shape::one(b), AIR, None, &mut changed));
    assert_eq!((s.world.block(b), s.world.snow.cols[&k].units, changed.len()), (was, 0, 0), "the snow went, the block stayed");
    assert_eq!(s.water_ledger(), 0);
}

/// A snapshot early in a snowfall, when the columns hold only parts of a unit, keeps them (the review: a bare save
/// dropped `Lay::part`, so a reload parted from the run): the snow through the save is the snow.
#[test]
fn a_save_keeps_the_snow_short_of_a_unit() {
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    // (the snow's own mechanics: its second on every live column, whatever the air)
    s.snow_always = true;
    let (_c, sv) = local();
    tx.send(sv).unwrap();
    for _ in 0..TICK_HZ as u64 + 1 {
        s.tick();
    }
    let k = *s.world.snow.cols.keys().next().expect("live columns");
    s.world.snow.cols.get_mut(&k).unwrap().part = 0.5;
    let back = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(back.world.snow.state(), s.world.snow.state(), "the part of a unit through the save");
}

/// Snow through `Server::tick` (review; the developer's call 2026-11-24): `/weather snow` at a time warp lays eighths
/// round a player until a plant's column is snow; the plant is not drawn while buried; a torch's cell and the player's
/// feet keep seven eighths. Saved, loaded and joined while buried, then warm air melts it back: the plant returns (no
/// edit). Both ledgers hold.
#[test]
fn snow_buries_a_plant_through_a_save_and_melts_back_to_the_same_plant() {
    use engine::clutter::{thing_at, VEGETATION};
    let (tx, rx) = channel();
    let mut s = Server::baked(1536, 32, 7, rx);
    // (the snow's own mechanics: its second on every live column, whatever the air)
    s.snow_always = true;
    let (c, sv) = local();
    tx.send(sv).unwrap();
    for _ in 0..TICK_HZ as u64 + 1 {
        s.tick();
    }
    let me = s.world.block_at(s.clients[0].phys.pos + engine::phys::up(&s.world, s.clients[0].phys.pos) * 0.2);
    let plant = |s: &Server, b: Block| thing_at(&s.world, b, 0.0, VEGETATION[2], false, |_, _| true).map(|t| (t.row, t.h));
    let cols: Vec<(Col, Block)> = (-12..=12)
        .flat_map(|i| (-12..=12).map(move |j| (i, j)))
        .filter(|&(i, j)| i * i + j * j <= 144 && (i, j) != (0, 0))
        .filter_map(|(i, j)| {
            let k = Col::new(0, me.face, me.pos.x + i, me.pos.y + j);
            let z = s.world.snow.cols.get(&k)?.floor;
            let b = Block { body: 0, face: me.face, pos: glam::IVec3::new(k.i(), k.j(), z) };
            (z != engine::snow::NOWHERE && s.world.block(b) == AIR && s.world.edit(b).is_none()).then_some((k, b))
        })
        .collect();
    let &(green, green_b) = cols.iter().find(|(_, b)| plant(&s, *b).is_some()).expect("a column with a plant");
    let grows = plant(&s, green_b);
    let mut bare = cols.iter().filter(|(k, _)| *k != green);
    let (lit, lit_b) = *bare.next().unwrap();
    let (mine, mine_b) = *bare.next().unwrap();
    let torch = BLOCKS.id("torch");
    s.world.set_block(lit_b, torch);
    // the player stands on another open column, feet in its floor's cell
    let up = engine::phys::up(&s.world, s.world.block_centre(mine_b));
    s.clients[0].phys.pos = s.world.block_centre(mine_b) - up * 0.45;
    for _ in 0..TICK_HZ as u64 {
        s.tick();
    }
    assert_eq!(s.world.block_at(s.clients[0].phys.pos + up * 0.2), mine_b, "the feet stand in the floor's cell");
    c.send(ToServer::Chat("/weather snow".into()));
    c.send(ToServer::Chat("/timewarp 10000".into()));
    let snow = BLOCKS.id("snow");
    let mut t = 0;
    while s.world.block(green_b) != snow && t < 120 * TICK_HZ as u64 {
        s.tick();
        t += 1;
        assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0), "tick {}", s.tick);
    }
    assert_eq!((s.world.block(green_b), plant(&s, green_b)), (snow, None), "a block of snow over the plant, the plant not drawn");
    for _ in 0..20 * TICK_HZ as u64 {
        s.tick();
    }
    let l = |s: &Server, k: Col| s.world.snow.cols[&k];
    assert_eq!((s.world.block(lit_b), l(&s, lit).units), (torch, engine::snow::BLOCK - 1), "the torch kept, the snow at seven eighths");
    assert_eq!((l(&s, mine).floor, l(&s, mine).units, s.world.block(mine_b)), (mine_b.pos.z, engine::snow::BLOCK - 1, AIR), "no one buried");
    assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0));
    // saved and loaded while buried; a player joins the loaded world
    let (tx, rx) = channel();
    let mut s = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), rx);
    assert_eq!((s.world.block(green_b), s.world.snow.packed.get(&(green, green_b.pos.z)).map(|p| p.1)), (snow, Some(true)), "buried through the save");
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&c);
    // warm air melts it back
    s.force = Some(engine::weather::Force { temp: Some(20.0), ..engine::weather::Force::named("clear").unwrap().unwrap() });
    c.send(ToServer::Chat("/timewarp 10000".into()));
    let mut t = 0;
    // (blocks packed out of this player's live square stay blocks: only live columns melt)
    while s.world.block(green_b) != AIR && t < 60 * TICK_HZ as u64 {
        s.tick();
        t += 1;
        assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0), "tick {}", s.tick);
    }
    // (and a second on: each column steps at its own turn of the second, `snow::turn`)
    for _ in 0..TICK_HZ as u64 {
        s.tick();
        assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0), "tick {}", s.tick);
    }
    assert!(drain(&c).iter().any(|m| matches!(m, ToClient::Unedit(v) if v.contains(&green_b))), "the client is told the cell is generation's again");
    assert_eq!((s.world.block(green_b), s.world.edit(green_b), plant(&s, green_b)), (AIR, None, grows), "melted back, the same plant there");
    assert_eq!((s.world.block(lit_b), s.world.snow.cols[&lit].units), (torch, 0), "the torch still there, its snow melted");
}

/// Where it cannot snow (no snow held or lying round any player, air over freezing), the second is passed over: no live
/// columns are made, and the rest matches the full step to the hash (`snow_due`). 54,000 columns a second with 50
/// players, each stepped once a second at its turn (`snow::turn`).
#[test]
fn the_snows_second_is_passed_over_in_warm_air_to_the_same_hash() {
    let run = |always: bool| {
        let (tx, rx) = channel();
        let mut s = Server::baked(1536, 32, 7, rx);
        s.snow_always = always;
        let (_c, sv) = local();
        tx.send(sv).unwrap();
        for _ in 0..3 * TICK_HZ as u64 + 1 {
            s.tick();
        }
        (s.hash(), s.world.snow.cols.len())
    };
    let (slow, fast) = (run(true), run(false));
    assert_eq!(slow.1, 33 * 33, "the reference steps the live square");
    assert_eq!(fast, (slow.0, 0), "the same world, and no column stepped");
}

/// Fire's lava heat (`fire::by_lava`, once a second) asks the air only of cells that can catch: a scar's pool held its
/// second's tick 30-42 ms, every cell round 1,800 surfaces breathing seven cells' air (docs/perf-debt.md). What it gives
/// is the slow path's (every cell round the surfaces with air enough) that can catch, which is all `Fires::heat` lights.
#[test]
fn fires_lava_heat_asks_the_air_only_of_what_can_catch() {
    let (tx, rx) = channel();
    let mut s = Server::baked(768, 256, 2, rx);
    let c = s.world.bodies[0].craters().iter().find(|c| c.lake.is_some()).expect("a live crater with a lake").clone();
    let (lake, (i, j)) = (c.lake.unwrap(), c.lake_cols[c.lake_cols.len() / 2]);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    s.clients[0].phys.pos = s.world.block_centre(Block { body: 0, face: c.face, pos: glam::IVec3::new(i, j, lake + 2) });
    let sources = s.lava_near();
    // logs over the surfaces' edges, where lava's heat reaches them
    let log = BLOCKS.id("oak log");
    for &(col, z, _) in sources.iter().step_by(7) {
        let b = Block { body: col.body(), face: col.face(), pos: glam::IVec3::new(col.i(), col.j(), z) };
        if s.world.block(b) == AIR {
            s.world.set_block(b, log);
        }
    }
    let w = &s.world;
    let mut slow: Vec<Block> = sources
        .iter()
        .flat_map(|&(c, z, _)| {
            let over = Block { body: c.body(), face: c.face(), pos: glam::IVec3::new(c.i(), c.j(), z) };
            let lava = Block { pos: over.pos - glam::IVec3::Z, ..over };
            engine::fire::beside(w, lava).chain(engine::fire::beside(w, over).filter(move |b| b.pos.z == over.pos.z)).collect::<Vec<_>>()
        })
        .collect();
    slow.sort_by_key(|b| (b.body, b.face, b.pos.x, b.pos.y, b.pos.z));
    slow.dedup();
    let near = slow.len();
    slow.retain(|&b| crate::fire::breath(w, &s.gas, b) >= engine::fire::MIN_O2 && engine::fire::catches(w.block(b)) > 0.0);
    let fast = crate::fire::by_lava(w, &s.gas, &sources);
    eprintln!("{} surfaces, {near} cells round them, {} can catch", sources.len(), fast.len());
    assert!(!slow.is_empty(), "logs by the lava");
    assert_eq!(fast, slow);
}

/// A server that never waits for its air (`air_ready`, the running loops') lands each job on the first tick it is
/// back by and records it (`Ev::Air`); its replay lands each on the same tick and comes to the same hash and weather.
#[test]
fn a_late_air_job_is_recorded_and_replays_to_the_same_hash() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    s.air_ready = true;
    let rec = std::env::temp_dir().join(format!("technoape-test-{}-air.rec", std::process::id()));
    s.record(&rec).unwrap();
    let (_c, sv) = local();
    tx.send(sv).unwrap();
    assert!(s.weather.is_some(), "a baked planet keeps a climate");
    // (ticks run faster than real time: past 30 s of them, they wait a little for the air's thread, which a
    // busy PC may hold back)
    let lands = loop {
        s.tick();
        if s.tick > 30 * TICK_HZ as u64 {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        if s.tick.is_multiple_of(100) {
            let lands: Vec<u64> = crate::read_recording(&rec).unwrap().iter().filter_map(|e| if let Ev::Air { tick } = e { Some(*tick) } else { None }).collect();
            if lands.len() >= 2 || s.tick > 300 * TICK_HZ as u64 {
                break lands;
            }
        }
    };
    assert!(lands.len() >= 2, "jobs landed at {lands:?}");
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert!(r.checks > 0);
    assert_eq!(r.diverged, None);
    assert_eq!((r.server.hash(), r.server.weather.as_ref().map(|w| w.view().hash)), (s.hash(), s.weather.as_ref().map(|w| w.view().hash)));
    // Saved with a late job back (review: it landed at a loaded server's tick 0, before the recording's head), its
    // recording replays too (the test planet's job is too quick to be late alone).
    let mut snap = loop {
        s.tick();
        if s.weather.as_ref().unwrap().busy() {
            let snap = s.snapshot();
            if snap.rain.1.is_some() {
                break snap;
            }
        }
        assert!(s.tick < 200 * TICK_HZ as u64, "no job back at a save");
    };
    snap.rain.1.as_mut().unwrap().0 = 0;
    let mut b = Server::from_save(Save::from_bytes(&snap.to_bytes()).unwrap(), channel().1);
    b.air_ready = true;
    b.record(&rec).unwrap();
    for _ in 0..15 * TICK_HZ as u64 {
        b.tick();
    }
    let r = replay(&rec, None).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert_eq!((r.diverged, r.server.hash()), (None, b.hash()));
}

/// A save made while an air job is back but not shown keeps that job's view whole: its winds aloft (a balloon's,
/// not serialized) come back from the job's air, so a save and a load leave the rain's pending view as it was.
#[test]
fn a_save_with_an_air_job_back_loads_its_winds_aloft() {
    let (_tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    s.air_ready = true;
    let snap = loop {
        s.tick();
        if s.weather.as_ref().unwrap().busy() {
            let snap = s.snapshot();
            if snap.rain.1.is_some() {
                break snap;
            }
        }
        assert!(s.tick < 200 * TICK_HZ as u64, "no job back at a save");
    };
    assert!(!snap.rain.1.as_ref().unwrap().1.aloft.is_empty());
    let b = Server::from_save(Save::from_bytes(&snap.to_bytes()).unwrap(), channel().1);
    assert!(b.snapshot().rain == snap.rain, "the pending view changed in a save and a load");
}

/// A wood on fire smokes into the air over it, and a fire on another world leaves Terra's air alone.
#[test]
fn a_wood_on_fire_smokes_into_the_air_over_it() {
    let smoke = |s: &Server| {
        let a = s.weather.as_ref().unwrap().state();
        a.dirt.iter().chain(&a.dirt_down).sum::<u32>()
    };
    let mut s = Server::baked(256, 128, 5, channel().1);
    let (_, under) = on_land(&s);
    let (seed, tick) = (s.seed, s.tick);
    for (x, y) in (0..6).flat_map(|x| (0..6).map(move |y| (x, y))) {
        let b = Block { pos: under.pos + glam::IVec3::new(x, y, 6), ..under };
        s.world.set_block(b, BLOCKS.id("log"));
        s.burning.light(&mut s.world, b, seed, tick);
    }
    s.smokes(Block { body: 1, ..under }, 1e6);
    wait(&mut s, 25.0);
    let n = smoke(&s);
    println!("{n} units of smoke");
    // 36 cells of half a megawatt at half a gram a megajoule: 9 g a second, 16 units a kilogram
    assert!((1..=4).contains(&n), "{n}");
}
