use super::*;

/// A spot on dry land away from the spawn, 2 m over a column's middle, and the air cell on the ground under it. Animals
/// (ADR 0083): a real one spawned by command reaches the player near it as a delta, goes when the player leaves, is
/// kept beside the save.
#[test]
fn animals_reach_the_player_near_them_and_keep_beside_the_save() {
    let (mut s, links) = server_with(1);
    let (pole, _) = on_land(&s);
    links[0].send(ToServer::hello("a".into()));
    links[0].send(ToServer::Move { pos: pole.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    links[0].send(ToServer::Chat("/spawn deer live".into()));
    links[0].send(ToServer::Chat("/spawn unicorn live".into()));
    for _ in 0..10 {
        s.tick();
    }
    let got = drain(&links[0]);
    let said: Vec<String> = got.iter().filter_map(|m| m.told()).collect();
    assert!(said.iter().any(|t| t.starts_with("a deer")) && said.iter().any(|t| t.contains("no creature 'unicorn'")), "{said:?}");
    let kinds = got.iter().find_map(|m| if let ToClient::Kinds(k) = m { Some(k.clone()) } else { None }).expect("kinds on join");
    let seen: Vec<engine::net::Animal> = got.iter().filter_map(|m| if let ToClient::Animals { seen, .. } = m { Some(seen.clone()) } else { None }).flatten().collect();
    let deer = seen.iter().find(|a| kinds[a.kind as usize] == "deer" && (DVec3::from_array(a.pos) - pole).length() < 6.0).expect("the spawned deer is seen");
    // only deltas: a standing deer is not sent again every tick
    assert!(seen.iter().filter(|a| a.id == deer.id).count() < 10);
    // under /timewarp the herds' clock still counts ticks: their looks ahead and minds keep their pace
    let c0 = s.herds.clock;
    links[0].send(ToServer::Chat("/timewarp 100".into()));
    s.tick();
    s.tick();
    assert_eq!(s.herds.clock, c0 + 2);
    let far = s.world.bodies[0].centre - (pole - s.world.bodies[0].centre);
    links[0].send(ToServer::Move { pos: far.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    s.tick();
    s.tick();
    assert!(drain(&links[0]).iter().any(|m| matches!(m, ToClient::Animals { gone, .. } if gone.contains(&deer.id))));
    // kept beside the save, and replayed from it
    let dir = std::env::temp_dir().join(format!("technoape-herds-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("w.sav");
    s.autosave = Some((path.clone(), u64::MAX));
    s.save_now();
    let (tx, rx) = channel();
    let mut back = Server::from_save(Save::read(&path).unwrap(), rx);
    back.read_herds(&path);
    assert_eq!(back.herds.to_bytes(), s.herds.to_bytes());
    assert!(back.herds.all().any(|a| a.id == deer.id));
    let rec = dir.join("w.rec");
    back.record(&rec).unwrap();
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::hello("a".into()));
    for _ in 0..60 {
        back.tick();
        drain(&c);
    }
    let r = replay(&rec, Some(60)).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!((r.diverged, r.checks), (None, 2));
    assert_eq!(r.server.herds.to_bytes(), back.herds.to_bytes());
}

/// ADR 0298: a killed deer leaves its hide beside its meat (half its meat), the ledger exact; clothes go into their
/// part's slot and nowhere else, and a save from before the clothes slots loads with none worn.
#[test]
fn a_deer_leaves_a_hide_and_clothes_go_on_their_part() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let feet = s.clients[0].phys.pos;
    let d = (feet - s.world.bodies[0].centre).normalize();
    let fwd = phys::tangent(DVec3::X, d, DVec3::Y);
    let deer = s.herds.add(&s.world, "deer", (d + fwd * 2.0 / s.world.bodies[0].radius).normalize(), DVec3::X, s.herds.clock).unwrap();
    let meat_n = s.herds.kinds[s.herds.find(deer).unwrap().kind as usize].meat as u16;
    let hand = s.clients[0].hand as usize;
    let axe = ITEMS.named("flint pick").unwrap();
    // (wounded to one point short of death: the blow that kills is the one looked at)
    let health = s.herds.kinds[s.herds.find(deer).unwrap().kind as usize].health;
    s.herds.wounds.insert(deer, engine::herds::Wound { taken: health - 1, hit: 0, bite: 0 });
    s.clients[0].slots[hand] = Some(items::Stack::new(axe, 1));
    *s.item_made.entry(axe).or_default() += 1;
    l.send(ToServer::Hit(deer));
    s.tick();
    assert!(s.herds.find(deer).is_none(), "the deer died");
    let laid = |item: u16| lying(&s).iter().flatten().filter(|st| st.item == item).map(|st| st.n).sum::<u16>();
    let hide = ITEMS.named("hide").unwrap();
    assert!(meat_n >= 2 && laid(hide) == meat_n / 2, "{} hides for {meat_n} meat", laid(hide));
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    drain(l);
    // a fibre cap onto the head: taken; leather boots onto the head: refused; onto the feet: taken
    l.send(ToServer::Chat("/give fibre cap".into()));
    l.send(ToServer::Chat("/give leather boots".into()));
    s.tick();
    let at = |s: &Server, n: &str| s.clients[0].slots.iter().position(|x| x.is_some_and(|x| x.item == ITEMS.named(n).unwrap())).unwrap() as u16;
    let (cap, boots) = (at(&s, "fibre cap"), at(&s, "leather boots"));
    let mv = |seq, from, to, n| ToServer::Items { seq, from, to, n };
    l.send(mv(1, (Holder::Ape, cap), (Holder::Ape, items::WEAR_AT as u16), 1));
    l.send(mv(2, (Holder::Ape, boots), (Holder::Ape, items::WEAR_AT as u16 + 1), 1));
    l.send(mv(3, (Holder::Ape, boots), (Holder::Ape, items::WEAR_AT as u16 + 3), 1));
    s.tick();
    let got = drain(l);
    for (seq, ok) in [(1, true), (2, false), (3, true)] {
        assert!(got.contains(&ToClient::Done { seq, ok }), "move {seq}");
    }
    let w = items::warmth(&s.clients[0].slots);
    assert!((w - (ITEMS.get(ITEMS.named("fibre cap").unwrap()).unwrap().warmth + ITEMS.get(ITEMS.named("leather boots").unwrap()).unwrap().warmth) as f64).abs() < 1e-6, "{w}");
    // a save of before: its slots end at the grid's cells; loaded, the clothes slots are there and empty
    let mut old = s.snapshot();
    old.players[0].slots.truncate(items::WEAR_AT);
    let back = Server::from_save(old, channel().1);
    let got = &back.absent["ape"].slots;
    assert!(got.len() == items::SLOTS && got[items::WEAR_AT..].iter().all(Option::is_none) && items::count(got, ITEMS.named("fibre cap").unwrap()) == 0);
}

/// ADR 0211: `Hit` with the flint pick kills a hare in one blow, its meat laid in a pile, the ledger exact and
/// the axe worn; out of reach or too soon after the last, nothing; a fist on a deer only hurts it.
#[test]
fn a_hare_hit_with_the_flint_pick_dies_and_leaves_meat() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let feet = s.clients[0].phys.pos;
    let d = (feet - s.world.bodies[0].centre).normalize();
    let fwd = phys::tangent(DVec3::X, d, DVec3::Y);
    let hare = s.herds.add(&s.world, "hare", (d + fwd * 2.0 / s.world.bodies[0].radius).normalize(), DVec3::X, s.herds.clock).unwrap();
    let far = s.herds.add(&s.world, "deer", (d + fwd * 30.0 / s.world.bodies[0].radius).normalize(), DVec3::X, s.herds.clock).unwrap();
    let hand = s.clients[0].hand as usize;
    let axe = ITEMS.named("flint pick").unwrap();
    s.clients[0].slots[hand] = Some(items::Stack::new(axe, 1));
    *s.item_made.entry(axe).or_default() += 1;
    l.send(ToServer::Hit(far));
    s.tick();
    assert!(s.herds.find(far).is_some() && s.herds.wounds.is_empty(), "out of reach: nothing");
    l.send(ToServer::Hit(hare));
    s.tick();
    assert!(s.herds.find(hare).is_none(), "one blow of 4 kills a hare");
    // ADR 0231: the players near are told where it fell
    let killed = events(&drain(l)).into_iter().find_map(|e| if let Event::Killed { id, kind, .. } = e { Some((id, kind)) } else { None });
    assert_eq!(killed.map(|k| (k.0, s.herds.kinds[k.1 as usize].name.as_str())), Some((hare, "hare")), "the kill is an event");
    let meat = ITEMS.named("raw meat").unwrap();
    let laid: u16 = lying(&s).iter().flatten().filter(|st| st.item == meat).map(|st| st.n).sum();
    assert_eq!(laid, 1, "a hare's meat lies there");
    assert!(s.clients[0].slots[hand].is_some_and(|st| st.payload == 1), "the axe wore a use");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
    // a fist on a deer near: hurt, not killed, and a second hit at once is too soon
    let deer = s.herds.add(&s.world, "deer", (d + fwd * 2.0 / s.world.bodies[0].radius).normalize(), DVec3::X, s.herds.clock).unwrap();
    s.clients[0].slots[hand] = None;
    for _ in 0..10 {
        s.tick();
    }
    l.send(ToServer::Hit(deer));
    l.send(ToServer::Hit(deer));
    s.tick();
    assert_eq!(s.herds.wounds.get(&deer).map(|w| w.taken), Some(1), "a fist is a point, once");
    // ADR 0229: the players are told how hurt it is
    let health = s.herds.kinds[s.herds.find(deer).unwrap().kind as usize].health;
    s.tick();
    let told = drain(l).iter().rev().find_map(|m| if let ToClient::Animals { seen, .. } = m { seen.iter().find(|a| a.id == deer).copied() } else { None });
    assert_eq!(told.map(|a| a.hurt), Some(engine::net::hurt_share(1, health)), "the deer's hurt is sent");
}

/// bugs/2026-12-12_09-26-31: a blow throws the one it hits off it, the animal a player strikes and the player a wolf
/// bites; a point of health lost to anything else throws nobody.
#[test]
fn a_blow_knocks_back_the_one_it_hits() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    for _ in 0..20 {
        s.tick();
    }
    let feet = s.clients[0].phys.pos;
    let d = (feet - s.world.bodies[0].centre).normalize();
    let fwd = phys::tangent(DVec3::X, d, DVec3::Y);
    let clock = s.herds.clock;
    let at = |m: f64| (d + fwd * m / s.world.bodies[0].radius).normalize();
    let (near, by) = (at(2.0), at(1.0));
    let deer = s.herds.add(&s.world, "deer", near, DVec3::X, clock).unwrap();
    l.send(ToServer::Hit(deer));
    // where it stands, not how fast it goes: a step used to throw the push away. Struck it would flee; held still here
    let stood = s.herds.find(deer).unwrap().p.pos;
    let kinds = s.herds.kinds.clone();
    s.herds.kinds.iter_mut().for_each(|k| k.run = 0.0);
    for _ in 0..20 {
        s.tick();
    }
    let off = (s.herds.find(deer).unwrap().p.pos - stood).dot(fwd);
    assert!(off > 0.6, "the deer is thrown {off} m off");
    s.herds.kinds = kinds;
    s.herds.remove_where(|_| true);
    s.clients[0].vitals.hurt(1, || "hunger".into());
    s.tick();
    assert!(s.clients[0].phys.vel.length() < 0.5, "hunger throws nobody: {}", s.clients[0].phys.vel);
    let wolf = s.herds.add(&s.world, "wolf", by, -fwd, s.herds.clock).unwrap();
    s.herds.strike(&s.world, wolf, 1, feet, s.herds.clock);
    let thrown = (0..60).map(|_| { s.tick(); (feet - s.clients[0].phys.pos).dot(fwd) }).fold(0.0, f64::max);
    assert!(s.clients[0].vitals.health < vitals::MAX - 1, "bitten");
    assert!(thrown > 0.8, "the player is thrown {thrown} m off the wolf");
}

/// A player whose game still loads, which has not said yet where it is, is not bitten; the same wolf bites it once it has.
#[test]
fn a_player_still_loading_is_not_bitten() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    for _ in 0..20 {
        s.tick();
    }
    let mut charged = |s: &mut Server| {
        s.herds.remove_where(|_| true);
        let feet = s.clients[0].phys.pos;
        let d = (feet - s.world.bodies[0].centre).normalize();
        let fwd = phys::tangent(DVec3::X, d, DVec3::Y);
        let wolf = s.herds.add(&s.world, "wolf", (d + fwd / s.world.bodies[0].radius).normalize(), -fwd, s.herds.clock).unwrap();
        s.herds.strike(&s.world, wolf, 1, feet, s.herds.clock);
        for _ in 0..60 {
            s.tick();
        }
        s.clients[0].vitals.health
    };
    assert_eq!(charged(&mut s), vitals::MAX, "bitten while it loads");
    l.send(ToServer::Input(Input::default()));
    s.tick();
    assert!(charged(&mut s) < vitals::MAX - 1, "bitten once it plays");
}

/// Fish (the developer, 2026-11-29): a killed fish leaves its row's `meat_item`, raw fish, not raw meat.
#[test]
fn a_killed_fish_leaves_raw_fish() {
    let (mut s, links) = server_with(1);
    let l = &links[0];
    l.send(ToServer::hello("ape".into()));
    l.send(ToServer::Input(Input::default()));
    s.tick();
    let feet = s.clients[0].phys.pos;
    let d = (feet - s.world.bodies[0].centre).normalize();
    let fwd = phys::tangent(DVec3::X, d, DVec3::Y);
    // no deep water by the test spawn: a hare made there becomes a fish, which lies on land as one out of water does
    let id = s.herds.add(&s.world, "hare", (d + fwd * 2.0 / s.world.bodies[0].radius).normalize(), DVec3::X, s.herds.clock).unwrap();
    let fish = s.herds.kinds.iter().position(|k| k.name == "fish").unwrap() as u16;
    s.herds.sites.values_mut().flat_map(|h| h.animals.iter_mut()).find(|a| a.id == id).unwrap().kind = fish;
    let hand = s.clients[0].hand as usize;
    let axe = ITEMS.named("flint pick").unwrap();
    s.clients[0].slots[hand] = Some(items::Stack::new(axe, 1));
    *s.item_made.entry(axe).or_default() += 1;
    l.send(ToServer::Hit(id));
    s.tick();
    assert!(s.herds.find(id).is_none(), "one blow kills a fish");
    let laid = |name: &str| lying(&s).iter().flatten().filter(|st| st.item == ITEMS.named(name).unwrap()).map(|st| st.n).sum::<u16>();
    assert_eq!((laid("raw fish"), laid("raw meat")), (1, 0), "a fish leaves raw fish");
    assert!(s.item_ledger().is_empty(), "{:?}", s.item_ledger());
}
