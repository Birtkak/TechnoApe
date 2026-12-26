use super::*;

#[test]
fn edit_reaches_the_other_player_and_a_late_joiner() {
    let (mut s, links) = server_with(2);
    for l in &links {
        assert!(matches!(drain(l)[0], ToClient::Welcome { seed: 1, ref bodies, .. } if bodies[0].0 == 256));
    }
    // stand on the +z pole and toggle the block under the feet
    let (pole, under) = on_land(&s);
    let stone = BLOCKS.id("stone");
    let m = if s.world.block(under) == stone { AIR } else { stone };
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Creative(true));
    links[0].send(ToServer::Edit { seq: 1, shape: Shape::one(under), material: m, put: None });
    s.tick();
    assert!(drain(&links[0]).contains(&ToClient::Done { seq: 1, ok: true }));
    assert_eq!(s.world.block(under), m);
    assert!(drain(&links[1]).contains(&ToClient::Edits(vec![(under, m)])));
    // a third player joining later gets the edit in the initial sync
    let (tx, rx) = channel();
    let mut s2 = Server { accept: rx, ..s };
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s2.tick();
    assert!(drain(&c).contains(&ToClient::Edits(vec![(under, m)])));
}

/// ADR 0117 (review): taking a torch into the hand sends the roster at once, not at the next second.
#[test]
fn a_change_of_hand_is_sent_at_once() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::Chat("/give torch 1".into()));
    s.tick();
    let k = s.clients[0].slots.iter().position(|x| x.is_some_and(|st| st.item == BLOCKS.id("torch"))).unwrap();
    // first an empty slot in hand
    let empty = (0..items::HOTBAR).find(|&j| s.clients[0].slots[j].is_none()).unwrap();
    l.send(ToServer::Hand(empty as u8));
    s.tick();
    while s.tick % TICK_HZ as u64 != 1 {
        s.tick();
    }
    drain(l);
    assert!(k < items::HOTBAR, "the torch is on the hotbar");
    l.send(ToServer::Hand(k as u8));
    s.tick();
    let hands: Vec<u16> = drain(l).iter().filter_map(|m| if let ToClient::Players(v) = m { Some(v[0].hand) } else { None }).collect();
    assert_eq!(hands, vec![BLOCKS.id("torch")], "sent in the tick the hand changed");
}

/// A player that leaves before it has a name has no save to keep its things in: they lie where it stood.
#[test]
fn an_unnamed_leaver_leaves_its_things_lying() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/give dirt 20".into()));
    s.tick();
    drop(links);
    s.tick();
    assert!(s.clients.is_empty() && s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    assert_eq!(counted(lying(&s).iter()), [(BLOCKS.id("dirt"), 20)].into());
}

/// Two clients of one name are two saved players; a second `Hello` changes nothing; a name is cleaned.
#[test]
fn equal_names_are_kept_apart_and_a_second_hello_changes_nothing() {
    let (mut s, links) = server_with(3);
    s.absent.insert("bob".into(), saved(&s.clients[0]));
    links[0].send(ToServer::hello("ape".into()));
    links[0].send(ToServer::Chat("/give stone 1".into()));
    links[1].send(ToServer::hello("ape".into()));
    links[1].send(ToServer::Chat("/give dirt 2".into()));
    links[0].send(ToServer::hello("bob".into()));
    links[2].send(ToServer::hello("a\npe\u{7}".into()));
    s.tick();
    let names: Vec<&str> = s.clients.iter().map(|c| c.player.name.as_str()).collect();
    assert_eq!(names, ["ape", "ape-2", "ape-3"]);
    assert!(s.absent.contains_key("bob"), "a second Hello took nobody's saved state");
    drop(links);
    s.tick();
    let inv = |n: &str| held(&s.absent[n].slots);
    assert_eq!((inv("ape"), inv("ape-2")), (vec![(BLOCKS.id("stone"), 1)], vec![(BLOCKS.id("dirt"), 2)]));
}

/// A player whose connection went quiet (a laptop asleep) and who joins again under its name takes itself
/// over, place and slots, instead of becoming `name-2`; the quiet connection is closed.
#[test]
fn a_hello_takes_over_its_own_quiet_ghost() {
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, 1, rx);
    let rec = std::env::temp_dir().join(format!("technoape-ghost-{}.rec", std::process::id()));
    s.record(&rec).unwrap();
    let links: Vec<Link<ToServer, ToClient>> = (0..2)
        .map(|_| {
            let (c, sv) = local();
            tx.send(sv).unwrap();
            c
        })
        .collect();
    s.tick();
    links[0].send(ToServer::hello("ape".into()));
    links[0].send(ToServer::Chat("/give stone 3".into()));
    s.tick();
    let at = s.clients[0].phys.pos;
    for _ in 0..GHOST_TICKS {
        s.tick();
    }
    links[1].send(ToServer::hello("ape".into()));
    s.tick();
    let names: Vec<&str> = s.clients.iter().map(|c| c.player.name.as_str()).collect();
    assert_eq!(names, ["ape"]);
    assert_eq!(s.clients[0].player.id, 2, "the new connection is the one kept");
    assert_eq!(held(&s.clients[0].slots), vec![(BLOCKS.id("stone"), 3)]);
    assert!((s.clients[0].phys.pos - at).length() < 1.0, "{} {}", s.clients[0].phys.pos, at);
    drain(&links[0]);
    assert!(matches!(links[0].try_recv(), Recv::Closed), "the ghost's link is closed");
    // the takeover is judged in ticks: its replay takes over the same way
    s.tick();
    let r = replay(&rec, Some(s.tick)).unwrap();
    std::fs::remove_file(&rec).unwrap();
    assert_eq!((r.diverged, r.server.clients.len(), r.server.hash()), (None, 1, s.hash()));
}

/// A takeover handles every other client once in its tick, whichever side of the ghost and the new
/// connection it stands: no one is read twice or skipped because someone else took over.
#[test]
fn a_takeover_neither_skips_nor_repeats_another_client() {
    // (the ghost's, the other's and the new connection's link)
    for (a, c, b) in [(0, 1, 2), (0, 2, 1)] {
        let (mut s, links) = server_with(3);
        links[a].send(ToServer::hello("ape".into()));
        links[c].send(ToServer::hello("cat".into()));
        s.tick();
        for _ in 0..GHOST_TICKS {
            links[c].send(ToServer::Hand(0));
            s.tick();
        }
        let cat = s.clients.iter().find(|x| x.player.name == "cat").unwrap().player.id;
        links[b].send(ToServer::hello("ape".into()));
        for _ in 0..200 {
            links[c].send(ToServer::Hand(0));
        }
        s.tick();
        let names: Vec<&str> = s.clients.iter().map(|x| x.player.name.as_str()).collect();
        assert!(names.len() == 2 && names.contains(&"ape") && names.contains(&"cat"), "{names:?}");
        let other = s.clients.iter().find(|x| x.player.id == cat).unwrap();
        let mut left = 0;
        while let Recv::Msg(_) = other.link.try_recv() {
            left += 1;
        }
        assert_eq!(200 - left, MSGS_PER_TICK, "messages taken from the other client, order {:?}", (a, c, b));
    }
}

/// A client gets each map once a connection, however often it asks: 64 asks a tick would queue a GB.
#[test]
fn a_map_is_sent_once_however_often_it_is_asked() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(1536, 32, 7, 0.0, engine::world::GENERATION, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let h = s.world.bodies[0].map().unwrap().hash;
    for _ in 0..3 {
        c.send(ToServer::Map(h));
    }
    s.tick();
    c.send(ToServer::Map(h));
    s.tick();
    let pieces = maps(&c, 1).len();
    assert_eq!(pieces, engine::net::map_pieces(s.world.bodies[0].map().unwrap()).len());
}

/// The map pieces (piece, pieces, bytes) that come down link `l` till `n` maps are whole, and any more within a tenth of a second.
pub(super) fn maps(l: &Link<ToServer, ToClient>, n: usize) -> Vec<(u32, u32, Vec<u8>)> {
    let (mut got, mut whole) = (Vec::new(), 0);
    loop {
        match l.rx.recv_timeout(std::time::Duration::from_millis(if whole < n { 60_000 } else { 100 })) {
            Ok(ToClient::Map { piece, pieces, bytes }) => {
                whole += (piece + 1 == pieces) as usize;
                got.push((piece, pieces, bytes));
            }
            Ok(_) => {}
            Err(_) => return got,
        }
    }
}

/// A map asked for holds nobody up: the tick only hands it to the thread that packs and copies it (`lazy::map_post`; on the tick that took 157 ms at the
/// first join after a start). Two asked for at once come one after the other, whole.
#[test]
fn a_map_is_packed_beside_the_tick() {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(1536, 256, 7, 0.0, engine::world::GENERATION, rx);
    s.load_all();
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let two = [0, 1].map(|b| s.world.bodies[b].map().unwrap().clone());
    // (the thread's place taken, to see what the tick gives it)
    let (post, given) = channel();
    s.map_post = Some(post);
    two.iter().for_each(|m| c.send(ToServer::Map(m.hash)));
    s.tick();
    assert!(!drain(&c).iter().any(|m| matches!(m, ToClient::Map { .. })), "the tick itself sends none");
    let given: Vec<_> = given.try_iter().collect();
    assert!(given.iter().map(|g| g.0.hash).eq(two.iter().map(|m| m.hash)));
    let post = lazy::map_post();
    given.into_iter().for_each(|g| post.send(g).unwrap());
    let got = maps(&c, 2);
    assert!(got.iter().flat_map(|p| &p.2).eq(two.iter().flat_map(|m| m.to_bytes()).collect::<Vec<_>>().iter()), "the first map whole, then the second");
}

/// ADR 0109: the far cells' summary is the client's (its far chunks); the server's World keeps none, and
/// its state hash is the one a world with the summary has.
#[test]
fn the_server_world_keeps_no_far_summary() {
    let (mut s, _links) = server_with(0);
    let mut client = World::new(256, 32, 1);
    client.open_far();
    for z in 0..8 {
        let b = Block { body: 0, face: 0, pos: glam::IVec3::new(100, 98, 3000 + z) };
        s.world.set_block(b, BLOCKS.id("lamp"));
        client.set_block(b, BLOCKS.id("lamp"));
    }
    assert!(s.world.far.is_none(), "the server keeps no far summary");
    assert!(client.far.as_ref().is_some_and(|f| !f.is_empty()));
    assert_eq!(s.world.hash(), client.hash());
}

/// A world of more edited cells than one `Edits` part carries reaches a joining client whole, in parts
/// that each stay under the TCP frame limit.
#[test]
fn a_join_to_a_world_of_many_edits_receives_them_all_in_parts() {
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, 1, rx);
    for k in 0..EDITS_PART as i32 + 5 {
        s.world.set_block(Block { body: 0, face: 0, pos: glam::IVec3::new(k % 256, (k / 256) % 256, 200 + k / 65536) }, BLOCKS.id("stone"));
    }
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    let parts: Vec<usize> = drain(&c).into_iter().filter_map(|m| if let ToClient::Edits(v) = m { Some(v.len()) } else { None }).collect();
    assert!(parts.len() > 1 && parts.iter().all(|n| *n <= EDITS_PART), "{parts:?}");
    assert_eq!(parts.iter().sum::<usize>(), s.world.edit_count);
}

/// The player list goes out when it changes (a join, a name, a leave), not every tick.
#[test]
fn the_player_list_is_sent_when_it_changes_only() {
    let (mut s, mut links) = server_with(2);
    let lists = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter_map(|m| if let ToClient::Players(v) = m { Some(v.len()) } else { None }).collect::<Vec<_>>();
    assert_eq!(lists(&links[1]), [2], "the join");
    for _ in 0..5 {
        s.tick();
    }
    assert_eq!(lists(&links[1]), [0usize; 0], "nothing changed");
    links[0].send(ToServer::hello("ape".into()));
    s.tick();
    assert_eq!(lists(&links[1]), [2], "a name");
    drop(links.remove(0));
    s.tick();
    s.tick();
    assert_eq!(lists(&links[0]), [1], "a leave");
}

/// A client that floods the server gets MSGS_PER_TICK messages handled a tick, the rest on later ticks in
/// order; its leave is still seen once they are done.
#[test]
fn a_flood_of_messages_is_handled_a_part_a_tick_in_order() {
    let (mut s, mut links) = server_with(2);
    for k in 0..1000 {
        links[0].send(ToServer::Chat(format!("{k}")));
    }
    drop(links.remove(0));
    drain(&links[0]);
    s.tick();
    let mut got = chats(&drain(&links[0]));
    assert_eq!(got.len(), MSGS_PER_TICK);
    while s.players() == 2 {
        s.tick();
    }
    got.extend(chats(&drain(&links[0])));
    let want: Vec<String> = (0..1000).map(|k| format!("<?> {k}")).collect();
    assert_eq!(got, want);
    assert_eq!(s.tick, 1 + 1000_u64.div_ceil(MSGS_PER_TICK as u64));
}

#[test]
fn a_closed_link_removes_the_player() {
    let (mut s, mut links) = server_with(2);
    drop(links.remove(0));
    s.tick();
    assert_eq!(s.players(), 1);
}

/// The wire's version (ADR [number at merge, 2026-12-03], the bug hunt of 2026-12-02's N1): a client's Hello of
/// another version is answered with the reason, and the client let go; its Welcome named the server's version.
#[test]
fn a_client_of_another_wire_version_is_told_why_and_let_go() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::Hello { name: "ape".into(), version: engine::net::PROTOCOL + 1 });
    s.tick();
    let got = drain(&links[0]);
    assert!(matches!(got.first(), Some(ToClient::Welcome { version, .. }) if *version == engine::net::PROTOCOL), "{:?}", got.first());
    let why = format!("server is version {}, client {}: update", engine::net::PROTOCOL, engine::net::PROTOCOL + 1);
    assert!(got.contains(&ToClient::Chat(why)), "told why");
    assert!(s.clients.is_empty(), "let go");
    assert!(matches!(links[0].try_recv(), Recv::Closed), "its link closed");
}

/// The dev telescope (bugs/2026-11-29_15-30-09): a creative player's watch point makes what is near it near the
/// player too: another player standing there, 500 m off, is sent as a mover; in survival the point counts for nothing.
#[test]
fn a_watch_point_sends_what_is_near_it() {
    let (mut s, links) = server_with(2);
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let far = pole + up.cross(DVec3::X).normalize() * 500.0;
    for (k, l) in links.iter().enumerate() {
        l.send(ToServer::hello(format!("p{k}")));
    }
    links[0].send(ToServer::Chat("/playmode creative".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[1].send(ToServer::Chat("/playmode creative".into()));
    links[1].send(ToServer::Move { pos: far.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    let sees = |s: &mut Server| {
        for _ in 0..5 {
            s.tick();
        }
        let other = s.clients[1].player.id;
        drain(&links[1]);
        drain(&links[0]).iter().any(|m| matches!(m, ToClient::Near(v) if v.iter().any(|n| n.id == other)))
    };
    sees(&mut s); // (the first ticks: both still at the spawn until their moves are taken)
    assert!(!sees(&mut s), "500 m off, nothing is sent");
    links[0].send(ToServer::Watch(Some(far.to_array())));
    assert!(sees(&mut s), "watched, the player there is sent");
    links[0].send(ToServer::Chat("/playmode survival".into()));
    assert!(!sees(&mut s), "in survival the watch point counts for nothing");
}

/// The height tiles round a player are built for the server's physics (`warm_tiles`): from a built tile a step's
/// column look-ups are look-ups, not the bake worked out again (a walking step 13.3 against 4.4 us).
#[test]
fn the_tiles_round_a_player_are_built() {
    let (tx, rx) = channel();
    let mut s = Server::baked(768, 256, 2, rx);
    let (l, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    l.send(ToServer::hello("ape".into()));
    s.tick();
    let (bi, face, g) = s.world.grid_at(s.clients[0].phys.pos);
    let (x, y) = ((g.x.floor() as i32).div_euclid(engine::world::CS), (g.y.floor() as i32).div_euclid(engine::world::CS));
    let built = |s: &Server| s.world.bodies[bi].tile_if_built(face as u8, 0, x, y).is_some();
    for _ in 0..200 {
        if built(&s) {
            break;
        }
        s.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(built(&s), "the tile under the player");
}

/// What a player has charted on the map (bugs/2026-11-30_20-01-19: a survival player's map was blank again after a
/// rejoin on a remote server): kept by name beside the save (`<save>.charts`) and sent back when it joins again.
#[test]
fn a_players_charts_are_kept_beside_the_save_and_sent_on_join() {
    let (mut s, links) = server_with(1);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Charts(vec![1, 2, 3]));
    s.tick();
    s.tick();
    let dir = std::env::temp_dir().join(format!("technoape-charts-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("w.sav");
    s.autosave = Some((path.clone(), u64::MAX));
    s.save_now();
    let (tx, rx) = channel();
    let mut back = Server::from_save(Save::read(&path).unwrap(), rx);
    back.read_herds(&path);
    for ext in ["sav", "cuts", "herds", "charts", "atmos"] {
        let _ = std::fs::remove_file(path.with_extension(ext));
    }
    let (a, b) = (local(), local());
    tx.send(a.1).unwrap();
    tx.send(b.1).unwrap();
    a.0.send(ToServer::hello("a".into()));
    b.0.send(ToServer::hello("b".into()));
    back.tick();
    back.tick();
    assert!(drain(&a.0).contains(&ToClient::Charts(vec![1, 2, 3])), "its own charts back");
    assert!(!drain(&b.0).iter().any(|m| matches!(m, ToClient::Charts(_))), "another name has none");
}

/// Who comes back after hours is told once, a little after, what the factories made meanwhile and did not use up; who was never here, or a moment ago, is not.
#[test]
fn who_comes_back_is_told_what_was_made() {
    let (mut s, mut links) = server_with(4);
    let hello = |l: &Link<ToServer, ToClient>, n: &str| l.send(ToServer::Hello { name: n.into(), version: engine::net::PROTOCOL });
    let told = |l: &Link<ToServer, ToClient>| drain(l).into_iter().filter(|m| matches!(m, ToClient::Notice(n) if n.about == "away")).collect::<Vec<_>>();
    let id = |n: &str| ITEMS.named(n).unwrap();
    hello(&links[0], "Anna");
    hello(&links[3], "Ben");
    s.tick();
    let at = (0, 0, 0, 0, 0);
    // made as she left: no news
    s.factory.note(s.tick, at, BLOCKS.id("workbench"), &[(id("stick"), 7)]);
    drop(links.remove(0));
    wait(&mut s, 1.0);
    s.factory.note(s.tick, at, BLOCKS.id("workbench"), &[(id("copper ingot"), 40), (id("flint"), -3)]);
    wait(&mut s, engine::factory::BUCKET_S as f32 + 1.0);
    s.tick += 7200 * TICK_HZ as u64;
    hello(&links[0], "Anna");
    s.tick();
    assert!(told(&links[0]).is_empty(), "not while the ground loads");
    // gone before it was told: it is told the next time
    drop(links.remove(0));
    wait(&mut s, 21.0);
    hello(&links[0], "Anna");
    wait(&mut s, 21.0);
    let got = told(&links[0]);
    assert!(matches!(&got[..], [ToClient::Notice(n)] if n.todo == "In 2 h: 40 copper ingot"), "{got:?}");
    assert!(told(&links[1]).is_empty(), "Ben never left");
}
