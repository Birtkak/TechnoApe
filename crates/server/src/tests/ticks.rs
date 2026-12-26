use super::*;

/// A tick never waits on rayon's global pool: in a game's own server it is the client's, full of chunk jobs and cave
/// walks (50 bots held the tick 100 to 600 ms). With every pool thread held, a tick with many players (the water pass
/// side by side from 8) and a flood (from 2048 awake nodes) still ends.
#[test]
fn a_tick_does_not_wait_on_the_global_pool() {
    let (mut s, _links) = server_with(9);
    // and a flood: the water steps side by side from 2048 awake nodes
    flood(&mut s, 25);
    s.world.step_water();
    assert!(s.world.water.awake() > 2048, "{} awake", s.world.water.awake());
    let held = hold_pool();
    let (done_tx, done) = channel();
    let t = std::thread::spawn(move || {
        s.tick();
        done_tx.send(()).unwrap();
    });
    // generous: a tick here is about a millisecond; one that needs the pool never ends while it is held
    let ended = done.recv_timeout(std::time::Duration::from_secs(10)).is_ok();
    drop(held);
    t.join().unwrap();
    assert!(ended, "the tick waited on rayon's global pool");
}

/// The event list (ADR 0149): a dig is an event, with what was there and who dug, sent to every player
/// before the edit that shows it, far ones too; a death is told only within `PERCEIVE`.
#[test]
fn a_dig_is_an_event_for_every_player_before_its_edit_and_a_death_only_near() {
    let (mut s, links) = server_with(3);
    let (pole, over) = on_land(&s);
    let under = Block { pos: over.pos - glam::IVec3::Z, ..over };
    let b = &s.world.bodies[0];
    // high over the pole, in the air
    let far = b.centre + (pole - b.centre) * 2.0;
    for (l, p) in links.iter().zip([pole, pole + DVec3::X * 3.0, far]) {
        l.send(ToServer::Creative(true));
        l.send(ToServer::Move { pos: p.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    }
    s.tick();
    links.iter().for_each(|l| drop(drain(l)));
    assert!(s.clients[2].phys.pos.distance(pole) > engine::events::PERCEIVE + 10.0);
    let was = s.world.block(under);
    assert_ne!(was, AIR);
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(under), material: AIR, put: None });
    s.tick();
    let dug = Event::Edit { at: under, was, now: AIR, by: Some(s.clients[0].player.id) };
    for (k, l) in links.iter().enumerate() {
        let got = drain(l);
        let edit = got.iter().position(|m| matches!(m, ToClient::Edits(v) if v.contains(&(under, AIR)))).expect("everyone is sent the edit");
        let told = got.iter().position(|m| matches!(m, ToClient::Events(v) if v.contains(&dug)));
        // (the review: an edit's and a fall's event go wherever their edit goes, far too, as before the list
        // every edit played for every client)
        assert!(told.is_some_and(|e| e < edit), "{k}: the event before its edit: {got:?}");
    }
    // the other kinds only within PERCEIVE: a death near the pole is not told high over it
    let id = s.clients[0].player.id;
    s.send_events(&[Event::Died { by: id }]);
    let told: Vec<bool> = links.iter().map(|l| !events(&drain(l)).is_empty()).collect();
    assert_eq!(told, vec![true, true, false]);
}

/// The review of the event list: a tick's events, more than one message holds, come in parts of at most
/// `EDITS_PART`, in order, every one of them.
#[test]
fn many_events_come_in_parts_in_order() {
    let (s, links) = server_with(1);
    let at = |k: i32| Block { body: 0, face: 0, pos: glam::IVec3::new(k % 256, (k / 256) % 256, 200) };
    let ev: Vec<Event> = (0..EDITS_PART as i32 + 5).map(|k| Event::Edit { at: at(k), was: AIR, now: 1, by: None }).collect();
    drain(&links[0]);
    s.send_events(&ev);
    let parts: Vec<Vec<Event>> = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::Events(v) = m { Some(v) } else { None }).collect();
    assert!(parts.len() > 1 && parts.iter().all(|p| p.len() <= EDITS_PART), "{:?}", parts.iter().map(Vec::len).collect::<Vec<_>>());
    assert_eq!(parts.concat(), ev);
}

/// A saved world's tick, part by part (bugs/2026-12-09_19-45-46, "insane lag" in a melted world): `LAG_SAVE=<save>`
/// (its bake read from the repository's root), its first saved player joined where it stood, `LAG_TICKS=` ticks (60).
/// Run: `cargo test --profile play -p server saved_worlds_tick -- --ignored --nocapture`.
#[test]
#[ignore]
fn a_saved_worlds_tick_parts() {
    let (tx, rx) = channel();
    let p = std::env::var("LAG_SAVE").expect("LAG_SAVE");
    let n: usize = std::env::var("LAG_TICKS").ok().and_then(|v| v.parse().ok()).unwrap_or(60).max(1);
    std::env::set_current_dir("../..").unwrap();
    let save = Save::read(std::path::Path::new(&p)).unwrap();
    let name = save.players.first().map_or("a".to_string(), |p| p.name.clone());
    let mut s = Server::from_save(save, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    c.send(ToServer::hello(name));
    // (and every tick's parts, not only the slow ones: the `tick_laps` line on stderr at the end)
    s.laps = Some(Laps::default());
    let mut parts: BTreeMap<&'static str, Vec<f32>> = BTreeMap::new();
    let (mut total, mut edits) = (Vec::new(), Vec::new());
    for _ in 0..n {
        let t0 = std::time::Instant::now();
        s.tick();
        total.push(t0.elapsed().as_secs_f64() * 1000.0);
        for (_, lap) in s.slow.drain(..) {
            for (k, ms) in lap.parts {
                parts.entry(k).or_default().push(ms);
            }
        }
        // the edits sent a tick after the join's (a melt that never settles sends some every tick)
        let mut sent = 0;
        while let Recv::Msg(m) = c.try_recv() {
            if let ToClient::Edits(e) = m {
                sent += e.len();
            }
        }
        edits.push(sent);
    }
    eprintln!("edits sent a tick: {:?}", &edits[edits.len().min(5)..]);
    total.sort_by(f64::total_cmp);
    eprintln!("ticks {n}: median {:.1} ms, max {:.1}; gas cells {}, edits {}", total[n / 2], total[n - 1], s.gas.len(), s.world.edit_count);
    let r = &s.world.rigid;
    let awake: Vec<_> = r.list.iter().filter(|b| !b.asleep).collect();
    let big = awake.iter().map(|b| b.shape.as_ref().map_or(0, |s| s.count)).max().unwrap_or(0);
    eprintln!("bodies {}, awake {}, loose awake {}, most blocks in one awake {big}", r.list.len(), awake.len(), awake.iter().filter(|b| b.loose.is_some()).count());
    // (a part's mean over the ticks over `SLOW_MS`, the only ones whose parts are kept)
    let mut top: Vec<_> = parts.into_iter().map(|(k, v)| (k, v.iter().sum::<f32>() / v.len() as f32, v.iter().copied().fold(0.0, f32::max), v.len())).collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (k, mean, max, slow) in top.iter().take(8) {
        eprintln!("  {k}: {mean:.1} ms mean of {slow} slow ticks, max {max:.1}");
    }
}

/// TICK_LAPS (`Laps`): a few ticks give one line whose parts are named once each and add up to no more than the ticks.
#[test]
fn the_tick_laps_name_each_part_once_and_add_up() {
    let (mut s, _l) = server_with(1);
    s.laps = Some(Laps::default());
    wait(&mut s, 0.5);
    let l = s.laps.take().unwrap();
    assert_eq!(l.ticks.len(), 10);
    let names: BTreeSet<&str> = l.parts.iter().map(|p| p.0).collect();
    assert_eq!(names.len(), l.parts.len(), "{:?}", l.parts);
    assert!(names.contains("water") && names.contains("send_events"));
    let (all, parts) = (l.ticks.iter().map(|&t| t as f64).sum::<f64>(), l.parts.iter().map(|p| p.2).sum::<f64>());
    assert!(parts <= all * 1.0001 + 1e-6, "{parts} ms of parts in {all} ms of ticks");
    let line = l.line();
    assert!(line.starts_with("{\"tick_laps\":{\"ticks\":10,") && line.matches("\"name\"").count() == l.parts.len(), "{line}");
}

/// A disk that hangs (the home server's share under a big copy, 2026-12-25) never holds the tick: the data files are looked at beside
/// it, a change is put in force once it is read, and the looking ends with the server.
#[test]
fn a_hanging_disk_never_holds_the_tick() {
    let (mut s, links) = server_with(1);
    let (go, wait) = channel::<()>();
    let ended = std::sync::Arc::new(());
    let mine = ended.clone();
    s.live_data = true;
    s.defs = Some(state::Watch::new(move || {
        let _mine = &mine;
        wait.recv().ok()?;
        let [blocks, items, creatures] = [include_str!("../../../../data/blocks.toml"), include_str!("../../../../data/items.toml"), include_str!("../../../../data/creatures.toml")];
        // (no herds any more: a change of this server's own)
        Some((Ok([blocks.into(), items.into()]), Ok([creatures.into(), String::new()])))
    }));
    let kinds = || drain(&links[0]).iter().filter(|m| matches!(m, ToClient::Kinds(_))).count();
    kinds();
    // (would hang here)
    for _ in 0..3 * TICK_HZ as usize {
        s.tick();
    }
    assert_eq!(kinds(), 0, "nothing read yet");
    go.send(()).unwrap();
    let t0 = std::time::Instant::now();
    while kinds() == 0 {
        assert!(t0.elapsed().as_secs() < 20, "the change is put in force");
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    drop((s, go));
    let t0 = std::time::Instant::now();
    while std::sync::Arc::strong_count(&ended) > 1 {
        assert!(t0.elapsed().as_secs() < 20, "the looking ends with the server");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The look at the data files: all four's text the first time, nothing while they stay, a changed one's at the next look; a file that
/// cannot be read leaves the other pair's change standing, is told of once and read once it can be.
#[test]
fn the_data_files_are_read_when_they_change() {
    let dir = std::env::temp_dir().join(format!("technoape-defs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let put = |f: &str, t: &[u8]| std::fs::write(dir.join(f), t).unwrap();
    let mut look = state::changed_defs(dir.clone());
    assert!(look().is_none(), "no files");
    for f in ["blocks.toml", "items.toml", "creatures.toml", "herds.toml"] {
        put(f, f.as_bytes());
    }
    assert_eq!(look().unwrap(), (Ok(["blocks.toml".into(), "items.toml".into()]), Ok(["creatures.toml".into(), "herds.toml".into()])));
    assert!(look().is_none(), "as they were");
    put("blocks.toml", b"other blocks");
    // (not text: as good as a file held by another)
    put("herds.toml", &[0xff; 3]);
    let (ground, animals) = look().unwrap();
    assert_eq!(ground.unwrap()[0], "other blocks");
    assert!(animals.unwrap_err().contains("herds.toml"));
    assert!(look().is_none(), "told once");
    put("herds.toml", b"herds again");
    assert_eq!(look().unwrap().1.unwrap()[1], "herds again");
    std::fs::remove_dir_all(&dir).unwrap();
}
