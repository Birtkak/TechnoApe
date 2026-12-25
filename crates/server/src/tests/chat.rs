use super::*;

#[test]
fn chat_reaches_everyone_and_commands_answer_their_sender() {
    let (mut s, links) = server_of(2, 0);
    links[0].send(ToServer::hello("ape".into()));
    links[1].send(ToServer::hello("bot".into()));
    s.tick();
    let chat = |l: &Link<ToServer, ToClient>| -> Vec<String> {
        drain(l).into_iter().filter_map(|m| m.told()).collect()
    };
    assert!(chat(&links[1]).contains(&"ape joined".to_string()));
    chat(&links[0]);
    links[0].send(ToServer::Chat("hello there".into()));
    links[0].send(ToServer::Chat("/time set noon".into()));
    links[0].send(ToServer::Chat("/give Blue Lamp 5".into()));
    links[0].send(ToServer::Chat("/give stone".into()));
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Chat("/nope".into()));
    s.tick();
    let (a, b) = (chat(&links[0]), chat(&links[1]));
    assert_eq!(b, vec!["<ape> hello there".to_string()], "commands answer only their sender");
    assert_eq!(a.len(), 6, "{a:?}");
    assert!(a[1].starts_with("time set to 12:00 here on "), "{}", a[1]);
    assert_eq!((a[2].as_str(), a[3].as_str()), ("gave 5 blue lamp: 5 held", "gave 16 stone: 16 held"));
    assert!(a[5].starts_with("unknown command"));
    s.tick();
    assert!(s.world.time > 0.0 && s.world.time <= sky::DAY + 1.0, "the next noon here: {}", s.world.time);
    let c = &s.clients.iter().find(|c| c.player.name == "ape").unwrap();
    assert!(c.creative && items::count(&c.slots, BLOCKS.id("blue lamp")) == 5 && items::count(&c.slots, BLOCKS.id("stone")) == 16);
    // time runs on from where it was set, and survives a save
    assert!(s.snapshot().tick as f64 / TICK_HZ >= s.world.time - 0.1);
    links[0].send(ToServer::Chat("/time set 10".into()));
    links[0].send(ToServer::Chat("/time".into()));
    s.tick();
    let a = chat(&links[0]);
    assert!(a.iter().any(|l| l.contains("(day 1, 09:08 at the spawn")), "{a:?}");
    s.tick();
    assert!((s.world.time - 10.0).abs() < 0.2, "a time before the session's start: {}", s.world.time);
    // a season (ADR 0055): whole days on, so the hour stays; the summer solstice is 13.5 days in
    links[0].send(ToServer::Chat("/time set summer".into()));
    s.tick();
    let a = chat(&links[0]);
    assert!(a.iter().any(|l| l.contains("(day 14, 09:08 at the spawn")), "{a:?}");
    // and the season where the player stands (bugs/2026-11-25_20-12-18)
    s.tick();
    let me = s.clients.iter().find(|c| c.player.name == "ape").unwrap().phys.pos;
    let up = (me - s.world.bodies[0].centre).normalize();
    let season = sky::season_name(up, s.world.time, s.world.sky.year);
    assert!(a.iter().any(|l| l.contains(&format!("here on Terra, {season} (day 14"))), "{season}: {a:?}");
}

/// `/time` is the clock where the player stands, on any body: noon set on the far side of the home and on Luna is
/// noon there, by the sun.
#[test]
fn time_set_noon_is_noon_where_the_player_stands() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    drain(&links[0]);
    for (body, dir) in [(0, DVec3::new(-0.3, -0.8, 0.5)), (s.world.moon, DVec3::new(0.2, 0.9, -0.4))] {
        let up = dir.normalize();
        let (centre, radius, name) = (s.world.bodies[body].centre, s.world.bodies[body].radius, s.world.bodies[body].name.clone());
        s.clients[0].phys.pos = centre + up * (radius + 30.0);
        links[0].send(ToServer::Chat("/time set noon".into()));
        s.tick();
        let said: Vec<String> = drain(&links[0]).into_iter().filter_map(|m| m.told()).collect();
        assert!(said.iter().any(|l| l.starts_with(&format!("time set to 12:00 here on {name}"))), "{said:?}");
        let h = s.world.local_hour(body, s.world.time, up);
        assert!((h - 12.0).abs() < 0.1, "on {name} it is {h:.2} after noon was set");
    }
    // at a pole every hour is the same: no time is found there (the command takes the spawn's clock)
    assert!(s.world.next_local_hour(0, s.world.time, DVec3::Z, 12.0).is_none());
}

#[test]
fn timewarp_runs_the_clock_faster() {
    let (mut s, links) = server_with(1);
    s.tick();
    links[0].send(ToServer::Chat("/timewarp 100".into()));
    s.tick();
    let t0 = s.world.time;
    for _ in 0..10 {
        s.tick();
    }
    assert!((s.world.time - t0 - 10.0 * 100.0 / TICK_HZ).abs() < 1e-6, "{}", s.world.time - t0);
    let you = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::You { warp, .. } = m { Some(warp) } else { None }).next_back();
    assert_eq!(you, Some(100.0));
    links[0].send(ToServer::Chat("/timewarp up".into()));
    links[0].send(ToServer::Chat("/timewarp 0".into()));
    s.tick();
    assert_eq!(s.warp, 1000, "0 is refused, up is ten times");
}

/// `/heat <K>` warms (or with a minus cools) the whole planet's air by about K (bugs/2026-11-29_15-18-00: to see
/// what melts and what freezes); `/heat 0` gives the sun's own back.
#[test]
fn heat_warms_and_cools_the_whole_planet() {
    let (tx, rx) = channel();
    let mut s = Server::baked(256, 128, 5, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&c);
    let said = |s: &mut Server, line: &str| {
        c.send(ToServer::Chat(line.into()));
        s.tick();
        drain(&c).into_iter().filter_map(|m| m.told()).collect::<Vec<_>>().join("\n")
    };
    assert!(said(&mut s, "/heat").contains("the planet's air is as the sun leaves it"), "no heat laid on at first");
    assert!(said(&mut s, "/heat +20").contains("20 K warmer"));
    assert_eq!(s.weather.as_ref().unwrap().heat, 20.0);
    assert!(said(&mut s, "/heat -15").contains("15 K colder"));
    assert_eq!(s.weather.as_ref().unwrap().heat, -15.0);
    assert!(said(&mut s, "/heat hot").contains("usage"));
    assert!(said(&mut s, "/heat 0").contains("as the sun leaves it"));
    assert_eq!(s.weather.as_ref().unwrap().heat, 0.0);
}

/// /meteor's size and speed take a unit or none (the developer, 2026-12-03): a plain number is metres and m/s.
#[test]
fn meteor_numbers_take_their_units() {
    use super::commands::{with_unit, SIZE_UNITS, SPEED_UNITS};
    let size = |t: &str| with_unit(t, SIZE_UNITS);
    let speed = |t: &str| with_unit(t, SPEED_UNITS);
    assert_eq!((size("100"), size("1km"), size("1.5KM"), size("30cm"), size("2m"), size("500mm")), (Some(100.0), Some(1000.0), Some(1500.0), Some(0.3), Some(2.0), Some(0.5)));
    assert_eq!((speed("1000"), speed("1km/s"), speed("20km/s"), speed("3600km/h"), speed("250m/s")), (Some(1000.0), Some(1000.0), Some(20000.0), Some(1000.0), Some(250.0)));
    // a unit of the other kind, an unknown one, or none of a number: not taken
    assert_eq!((size("1km/s"), speed("1km"), size("1parsec"), size("km"), size(""), speed("fast")), (None, None, None, None, None, None));
}

#[test]
fn commands_complete_to_known_words() {
    // every line the completion list builds (engine::net::complete) is one the commands know
    let mut lines = vec!["/".to_string()];
    let mut full = Vec::new();
    while let Some(l) = lines.pop() {
        let (at, opts) = engine::net::complete(&l);
        // (the planet destroyer is never set off here, whatever the player's mode)
        if opts.is_empty() && !l.contains("destroyer") {
            full.push(l.trim_end().to_string());
        }
        lines.extend(opts.iter().map(|o| format!("{}{o} ", &l[..at])));
    }
    assert!(full.len() > 15, "{full:?}");
    let (mut s, links) = server_with(1);
    s.tick();
    drain(&links[0]);
    for l in &full {
        links[0].send(ToServer::Chat(l.clone()));
    }
    for _ in 0..full.len().div_ceil(MSGS_PER_TICK) {
        s.tick();
    }
    // (a ship start's probe lands on Luna meanwhile, told on a card: that answers no line)
    let answers: Vec<String> = drain(&links[0]).into_iter().filter_map(|m| if let ToClient::Chat(t) = m { Some(t) } else { None }).collect();
    assert_eq!(answers.len(), full.len(), "{answers:?}");
    for (l, a) in full.iter().zip(&answers) {
        assert!(!["unknown command", "no play mode", "no block", "not a", "no fluid"].iter().any(|bad| a.starts_with(bad)), "{l}: {a}");
    }
}

#[test]
fn heal_feed_and_hurt_try_the_overlay_and_the_death_screen() {
    let (mut s, links) = server_with(2);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    s.tick();
    drain(l);
    drain(&links[1]);
    for line in ["/hurt 5", "/hurt", "/hurt x", "/heal", "/hurt 7", "/playmode creative", "/hurt 3", "/heal", "/playmode survival"] {
        l.send(ToServer::Chat(line.into()));
    }
    s.clients[0].vitals.hunger = 3.0;
    l.send(ToServer::Chat("/feed".into()));
    s.tick();
    let got = drain(l);
    let a = chats(&got);
    assert_eq!(a[0], "took 5: health 15 of 20");
    assert!(a[1].starts_with("usage: /hurt") && a[2].starts_with("usage: /hurt"), "{a:?}");
    assert_eq!((a[3].as_str(), a[4].as_str()), ("health full", "took 7: health 13 of 20"));
    assert!(a[6].starts_with("creative has no health") && a[7].starts_with("creative has no health"), "{a:?}");
    assert_eq!(a[9], "hunger full");
    assert!(s.clients[0].vitals.health == 13 && s.clients[0].vitals.hunger > 19.99, "{:?}", s.clients[0].vitals);
    l.send(ToServer::Chat("/feed 0".into()));
    l.send(ToServer::Chat("/feed 21".into()));
    s.tick();
    let got = drain(l);
    assert_eq!(chats(&got), vec!["hunger 0 of 20".to_string(), "usage: /feed [0 to 20]".to_string()]);
    assert!(vitals_of(&got).contains(&(13, 0, None)), "{:?}", vitals_of(&got));
    l.send(ToServer::Chat("/hurt 40".into()));
    s.tick();
    assert_eq!(s.clients[0].vitals.dead.as_deref(), Some("ape was hurt by a command"));
    assert!(chats(&drain(&links[1])).contains(&"ape was hurt by a command".to_string()));
    assert!(vitals_of(&drain(l)).contains(&(0, 0, Some("ape was hurt by a command".into()))));
}

/// The bug hunt of 2026-12-02 (S2): `/time set` or `/time add` past any world's clock is held short of `T_MAX`,
/// and its save loads again. 1e12 itself was let through.
#[test]
fn the_clock_set_far_ahead_keeps_the_world_loadable() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    for cmd in ["/time set 1e12", "/time add 1e15", "/time set 99999999999999"] {
        links[0].send(ToServer::Chat(cmd.into()));
        s.tick();
        assert!(s.world.time < engine::bodies::T_MAX, "{cmd}: {}", s.world.time);
        assert!(Save::from_bytes(&s.snapshot().to_bytes()).is_ok(), "{cmd}: the save loads");
    }
}

/// Lane C roles (the developer's call): on a dedicated server with no default admin, a non-operator plays survival and
/// runs no world-changing command; console `op <name>` makes one, kept as `<save>.ops`; `deop` takes it back.
#[test]
fn only_an_operator_runs_the_creative_commands_and_the_ops_are_kept() {
    let (mut s, links) = server_with(1);
    let dir = std::env::temp_dir().join(format!("technoape-ops-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let save = dir.join("world.sav");
    s.autosave = Some((save.clone(), u64::MAX));
    s.admin_all = false;
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let said = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| m.told()).collect::<Vec<_>>().join("\n");
    drain(l);
    l.send(ToServer::Chat("/playmode creative".into()));
    l.send(ToServer::Chat("/give stick 5".into()));
    s.tick();
    assert!(!s.clients[0].creative && items::count(&s.clients[0].slots, ITEMS.named("stick").unwrap()) == 0, "refused");
    assert!(said(l).contains("operator"), "and told why");
    // nor by the creative switch's own message (the review: it went round the commands)
    l.send(ToServer::Creative(true));
    s.tick();
    assert!(!s.clients[0].creative, "no creative by its message either");
    l.send(ToServer::Chat("/help".into()));
    s.tick();
    assert!(!said(l).contains("operator"), "help is anyone's");
    assert!(s.console("op ape").contains("ape"));
    l.send(ToServer::Chat("/playmode creative".into()));
    s.tick();
    assert!(s.clients[0].creative, "an operator may");
    assert_eq!(std::fs::read_to_string(dir.join("world.ops")).unwrap().trim(), "ape", "kept beside the save");
    let (mut t, _) = server_with(0);
    (t.autosave, t.admin_all) = (Some((save.clone(), u64::MAX)), false);
    t.read_ops();
    assert!(t.ops.contains("ape"), "read again");
    s.console("deop ape");
    s.tick();
    assert!(!s.clients[0].creative, "no longer an operator: survival");
    assert!(std::fs::read_to_string(dir.join("world.ops")).unwrap().trim().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A name one letter off answered with every block and item there is, over a thousand names across the whole chat.
#[test]
fn a_name_that_is_not_there_is_answered_with_the_few_that_are_like_it() {
    let (mut s, links) = server_of(1, 0);
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    let mut ask = |line: &str| -> String {
        drain(&links[0]);
        links[0].send(ToServer::Chat(line.into()));
        s.tick();
        drain(&links[0]).into_iter().filter_map(|m| m.told()).collect::<Vec<_>>().join("\n")
    };
    for (line, like) in [("/give star telescop", "star telescope"), ("/give coper ingot", "copper ingot"), ("/place workbnch", "workbench"), ("/place", "/place <block>"), ("/give", "/give <block or item>"), ("/give qqqqqq", "no block or item 'qqqqqq'")] {
        let said = ask(line);
        assert!(said.contains(like), "{line}: {said}");
        assert!(said.len() < 300, "{line}: {} letters", said.len());
    }
}

/// The list is for players: no decision's number, no file of the game's.
#[test]
fn the_commands_list_speaks_to_a_player() {
    for l in engine::net::HELP {
        assert!(!["ADR", ".toml", "data/", "draft"].iter().any(|w| l.contains(w)), "{l}");
    }
}
