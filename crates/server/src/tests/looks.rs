//! The players' looks and their figures' places (ADR 0212): a look per player kept by the server, `/look`, and
//! `ToClient::Near` to those within `SEE`.
use super::*;
use engine::net::{look_of, Mover, NEAR_EVERY, SEE};

/// The looks of data/models as the server lists them (`ape <species> <colour>`), five species of five colours.
fn list() -> Vec<String> {
    let mut v: Vec<String> = ["chimp", "gorilla", "mandrill", "orangutan", "bonobo"]
        .iter()
        .flat_map(|s| ["black", "blue", "brown", "ginger", "white"].map(|c| format!("ape {s} {c}")))
        .collect();
    v.sort();
    v
}

/// A server of seed `seed` with the looks of `list`, no player yet, and its door.
fn with_looks(seed: i32) -> (Server, std::sync::mpsc::Sender<ServerLink>) {
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, seed, rx);
    s.looks = list();
    s.tick();
    (s, tx)
}

/// A player named `name` joins: its link, after the tick that took its name.
fn join(s: &mut Server, tx: &std::sync::mpsc::Sender<ServerLink>, name: &str) -> Link<ToServer, ToClient> {
    let (c, sv) = local();
    tx.send(sv).unwrap();
    c.send(ToServer::hello(name.into()));
    s.tick();
    c
}

/// The last `Looks` among `got`.
fn looks_in(got: &[ToClient]) -> Option<Vec<(u32, String)>> {
    got.iter().rev().find_map(|m| if let ToClient::Looks(v) = m { Some(v.clone()) } else { None })
}

/// The last `Near` among `got`.
fn near_in(got: &[ToClient]) -> Option<Vec<Mover>> {
    got.iter().rev().find_map(|m| if let ToClient::Near(v) = m { Some(v.clone()) } else { None })
}

fn id(s: &Server, name: &str) -> u32 {
    s.clients.iter().find(|c| c.player.name == name).unwrap().player.id
}

/// A first join is given the look `look_of` names, told to everyone; the same name back in the same world has
/// it again; most names have another in another universe.
#[test]
fn a_first_join_gets_the_look_its_name_and_seed_give() {
    let (mut s, tx) = with_looks(1);
    let looks = list();
    let want = |seed: i32, name: &str| looks[look_of(seed, name, looks.len())].clone();
    let anna = join(&mut s, &tx, "anna");
    let bo = join(&mut s, &tx, "bo");
    let (a, b) = (id(&s, "anna"), id(&s, "bo"));
    let told = looks_in(&drain(&anna)).expect("Looks sent on a join");
    assert!(told.contains(&(a, want(1, "anna"))) && told.contains(&(b, want(1, "bo"))), "{told:?}");
    assert_eq!(looks_in(&drain(&bo)), Some(told));
    // anna leaves and comes back: the same look
    drop(anna);
    s.tick();
    let anna = join(&mut s, &tx, "anna");
    let a = id(&s, "anna");
    assert!(looks_in(&drain(&anna)).unwrap().contains(&(a, want(1, "anna"))));
    // another seed: another look for most of twenty names
    let (mut t, tx2) = with_looks(2);
    let names: Vec<String> = (0..20).map(|k| format!("ape{k}")).collect();
    let links: Vec<_> = names.iter().map(|n| join(&mut t, &tx2, n)).collect();
    let other = names.iter().filter(|n| t.worn.get(*n) != Some(&want(1, n))).count();
    assert!(other >= 15, "{other} of 20 differ");
    assert!(names.iter().all(|n| t.worn.get(n) == Some(&want(2, n))));
    drop(links);
}

/// No looks at all (a build made without them): none given, none sent.
#[test]
fn without_looks_none_is_given_or_sent() {
    let (tx, rx) = channel();
    let mut s = Server::new(256, 32, 1, rx);
    s.looks.clear();
    s.tick();
    let l = join(&mut s, &tx, "anna");
    assert_eq!(looks_in(&drain(&l)), None);
    assert!(s.worn.is_empty());
}

/// The look survives a save and its load; a save without looks (before them) loads with none and gives the
/// first look again; a saved look no longer listed is given anew.
#[test]
fn a_look_survives_a_save_and_an_old_save_loads() {
    let (mut s, tx) = with_looks(1);
    let l = join(&mut s, &tx, "anna");
    l.send(ToServer::Chat("/look gorilla white".into()));
    s.tick();
    assert_eq!(s.worn.get("anna").map(String::as_str), Some("ape gorilla white"));
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!(save.looks, vec![("anna".to_string(), "ape gorilla white".to_string())]);
    let (tx2, rx2) = channel();
    let mut back = Server::from_save(save.clone(), rx2);
    back.looks = list();
    back.tick();
    let l2 = join(&mut back, &tx2, "anna");
    let a = id(&back, "anna");
    assert!(looks_in(&drain(&l2)).unwrap().contains(&(a, "ape gorilla white".into())));
    // a save from before the looks: its bytes have no tail of them, and it loads with none
    let old = Save { looks: Vec::new(), ..save.clone() };
    let bytes = old.to_bytes();
    assert!(bytes.len() < save.to_bytes().len());
    let read = Save::from_bytes(&bytes).unwrap();
    assert!(read.looks.is_empty());
    let (tx3, rx3) = channel();
    let mut older = Server::from_save(read, rx3);
    older.looks = list();
    older.tick();
    let _l3 = join(&mut older, &tx3, "anna");
    assert_eq!(older.worn.get("anna"), Some(&list()[look_of(1, "anna", list().len())]));
    // a look the list no longer has is given anew
    let gone = Save { looks: vec![("anna".into(), "ape yeti grey".into())], ..save };
    let (tx4, rx4) = channel();
    let mut moved = Server::from_save(Save::from_bytes(&gone.to_bytes()).unwrap(), rx4);
    moved.looks = list();
    moved.tick();
    let _l4 = join(&mut moved, &tx4, "anna");
    assert_eq!(moved.worn.get("anna"), Some(&list()[look_of(1, "anna", list().len())]));
}

/// `/look` lists, sets (with `ape ` or without), refuses one not listed, and gives another at random, the same
/// on a replay; everyone is told a change.
#[test]
fn look_sets_refuses_and_lists() {
    let (mut s, tx) = with_looks(1);
    let anna = join(&mut s, &tx, "anna");
    let bo = join(&mut s, &tx, "bo");
    drain(&anna);
    drain(&bo);
    let say = |s: &mut Server, l: &Link<ToServer, ToClient>, t: &str| {
        l.send(ToServer::Chat(t.into()));
        s.tick();
        drain(l).into_iter().filter_map(|m| m.told()).collect::<Vec<_>>().join("\n")
    };
    let a = id(&s, "anna");
    let answer = say(&mut s, &anna, "/look");
    assert!(answer.contains(s.worn["anna"].trim_start_matches("ape ")) && answer.contains("mandrill ginger"), "{answer}");
    let answer = say(&mut s, &anna, "/look chimp blue");
    assert!(answer.contains("chimp blue"), "{answer}");
    assert_eq!(s.worn["anna"], "ape chimp blue");
    assert!(looks_in(&drain(&bo)).unwrap().contains(&(a, "ape chimp blue".into())), "bo is told");
    say(&mut s, &anna, "/look ape Gorilla black");
    assert_eq!(s.worn["anna"], "ape gorilla black");
    let answer = say(&mut s, &anna, "/look yeti grey");
    assert_eq!(s.worn["anna"], "ape gorilla black", "refused");
    assert!(answer.contains("yeti grey") && answer.contains("bonobo white"), "{answer}");
    drain(&bo);
    say(&mut s, &anna, "/look random");
    let r = s.worn["anna"].clone();
    assert!(r != "ape gorilla black" && list().contains(&r), "{r}");
    assert!(looks_in(&drain(&bo)).is_some());
    // its own page's way: no words back; a look unknown here leaves it as it was, and it is told so
    anna.send(ToServer::Appear("ape mandrill ginger".into()));
    s.tick();
    let got = drain(&anna);
    assert_eq!(s.worn["anna"], "ape mandrill ginger");
    assert!(looks_in(&drain(&bo)).unwrap().contains(&(a, "ape mandrill ginger".into())), "bo is told");
    assert!(got.into_iter().all(|m| m.told().is_none()), "nothing in the chat");
    anna.send(ToServer::Appear("ape yeti grey".into()));
    s.tick();
    assert_eq!(s.worn["anna"], "ape mandrill ginger", "refused");
    assert!(looks_in(&drain(&anna)).unwrap().contains(&(a, "ape mandrill ginger".into())), "and told what it wears");
    // dead, it still changes its look
    anna.send(ToServer::Chat("/playmode survival".into()));
    say(&mut s, &anna, "/hurt 40");
    say(&mut s, &anna, "/look chimp white");
    assert_eq!(s.worn["anna"], "ape chimp white");
}

/// `Near` carries the others within `SEE` (not the receiver, not one beyond, never a spectator), every
/// `NEAR_EVERY` ticks, and nothing when nobody is near.
#[test]
fn near_carries_the_others_within_see_and_no_spectator() {
    let (mut s, tx) = with_looks(1);
    let names = ["a", "b", "far", "ghost"];
    let links: Vec<_> = names.iter().map(|n| join(&mut s, &tx, n)).collect();
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    let at = [pole, pole + t * 10.0, pole + up * (SEE + 20.0), pole + t * 5.0];
    for (l, p) in links.iter().zip(at) {
        l.send(ToServer::Move { pos: p.to_array(), fwd: t.as_vec3().to_array(), pitch: 0.3 });
    }
    links[3].send(ToServer::Chat("/playmode spectator".into()));
    s.tick();
    links[3].send(ToServer::Move { pos: at[3].to_array(), fwd: t.as_vec3().to_array(), pitch: 0.0 });
    s.tick();
    links.iter().for_each(|l| drop(drain(l)));
    for _ in 0..NEAR_EVERY {
        s.tick();
    }
    let got: Vec<Vec<ToClient>> = links.iter().map(drain).collect();
    let ids: Vec<u32> = names.iter().map(|n| id(&s, n)).collect();
    let seen = |k: usize| near_in(&got[k]).map(|v| v.iter().map(|m| m.id).collect::<Vec<_>>());
    assert_eq!(seen(0), Some(vec![ids[1]]), "a sees b only");
    assert_eq!(seen(1), Some(vec![ids[0]]), "b sees a only");
    assert_eq!(seen(2), None, "nobody within SEE of the far one: nothing sent");
    assert_eq!(seen(3), Some(vec![ids[0], ids[1]]), "a spectator sees the others");
    let b = near_in(&got[0]).unwrap()[0];
    assert!((DVec3::from_array(b.pos) - at[1]).length() < 1e-6, "{:?}", b.pos);
    // the body's look where it stands, level with the ground there
    let (fwd, up_b) = (DVec3::from(b.fwd.map(f64::from)), phys::up(&s.world, at[1]));
    assert!((b.pitch - 0.3).abs() < 1e-6 && (fwd - s.clients[1].phys.fwd).length() < 1e-5 && fwd.dot(up_b).abs() < 1e-3 && fwd.dot(t) > 0.9, "{b:?}");
    // one Near every NEAR_EVERY ticks
    let mut count = 0;
    for _ in 0..NEAR_EVERY * 5 {
        s.tick();
        count += drain(&links[0]).iter().filter(|m| matches!(m, ToClient::Near(_))).count();
    }
    assert_eq!(count, 5);
}

/// The state bits: a walker on the ground sprinting, a flyer, a swimmer, a held dig; and `swing` changes on a dig.
#[test]
fn near_says_walking_flying_swimming_digging_and_swings() {
    let (mut s, tx) = with_looks(1);
    let me = join(&mut s, &tx, "me");
    let you = join(&mut s, &tx, "you");
    let (pole, _) = on_land(&s);
    let up = phys::up(&s.world, pole);
    let t = phys::tangent(DVec3::X, up, DVec3::Z);
    let fwd = t.as_vec3().to_array();
    // the watcher stands still beside whatever `you` does (Move: no physics)
    let watch = |s: &mut Server, at: DVec3| {
        me.send(ToServer::Move { pos: (at + t * 3.0).to_array(), fwd, pitch: 0.0 });
        for _ in 0..NEAR_EVERY {
            s.tick();
        }
        drain(&you);
        *near_in(&drain(&me)).expect("you is near").last().unwrap()
    };
    // a walker sprints on the ground
    you.send(ToServer::Move { pos: pole.to_array(), fwd, pitch: 0.0 });
    you.send(ToServer::Input(Input { fwd, ..Default::default() }));
    wait(&mut s, 1.5);
    you.send(ToServer::Input(Input { mv: [1.0, 0.0], fwd, sprint: true, ..Default::default() }));
    s.tick();
    let at = s.clients[1].phys.pos;
    let m = watch(&mut s, at);
    assert_eq!(m.state & !Mover::DIGGING, Mover::GROUND | Mover::SPRINT, "{m:?}");
    // a flyer (creative)
    you.send(ToServer::Creative(true));
    you.send(ToServer::Input(Input { fwd, fly: 5.0, jump: true, ..Default::default() }));
    wait(&mut s, 0.5);
    let at = s.clients[1].phys.pos;
    let m = watch(&mut s, at);
    assert_eq!(m.state & Mover::FLYING, Mover::FLYING, "{m:?}");
    // a swimmer, survival, in the sea
    you.send(ToServer::Creative(false));
    let b = &s.world.bodies[0];
    let sea = b.radius - engine::world::SEA_DEPTH;
    let d = spread(2000)
        .find(|&d| b.height(d) < sea - 3.0)
        .expect("the planet has sea");
    let wet = b.centre + d * (sea - 1.0);
    you.send(ToServer::Move { pos: wet.to_array(), fwd, pitch: 0.0 });
    you.send(ToServer::Input(Input { fwd, ..Default::default() }));
    s.tick();
    let at = s.clients[1].phys.pos;
    let m = watch(&mut s, at);
    assert_eq!(m.state & (Mover::SWIMMING | Mover::FLYING | Mover::SPRINT), Mover::SWIMMING, "{m:?}");
    // a held dig in survival, then the dig done: the swing changes
    let dirt = over_dirt(&mut s, &you);
    you.send(ToServer::Input(Input { fwd, ..Default::default() }));
    you.send(ToServer::Chat("/playmode survival".into()));
    you.send(ToServer::Dig(Some(Shape::one(dirt))));
    s.tick();
    let at = s.clients[1].phys.pos;
    let m = watch(&mut s, at);
    assert_eq!(m.state & Mover::DIGGING, Mover::DIGGING, "{m:?}");
    let swing = m.swing;
    let need = edit::dig_time(&s.world, &Shape::one(dirt));
    wait(&mut s, need + 0.3);
    you.send(ToServer::Edit { seq: 1, shape: Shape::one(dirt), material: AIR, put: None });
    s.tick();
    assert_eq!(s.world.block(dirt), AIR, "dug");
    let at = s.clients[1].phys.pos;
    let m = watch(&mut s, at);
    assert_eq!(m.swing, swing.wrapping_add(1), "{m:?}");
    // ADR 0229: how hurt it is
    s.clients[1].vitals.hurt(5, String::new);
    let at = s.clients[1].phys.pos;
    let m = watch(&mut s, at);
    assert_eq!(m.hurt, engine::net::hurt_share(5, engine::vitals::MAX), "{m:?}");
}

/// The review of ADR 0212: the home server's image holds the binary alone, no `data/`; its looks are the build's.
#[test]
fn a_server_without_a_data_folder_has_the_builds_looks() {
    let v = looks_listed(std::path::Path::new("no/such/folder"));
    assert_eq!(v.len(), 20, "{v:?}");
    assert!(v.windows(2).all(|w| w[0] < w[1]) && v.iter().all(|n| n.starts_with(engine::net::LOOKS)));
    assert!(v.contains(&"ape chimp white".to_string()));
    // a folder with looks of its own is listed as it stands
    let own = looks_listed(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/models")));
    assert_eq!(own, v);
}

/// `/players` lists who is online (bugs/2026-11-30_19-46-31), anyone's to ask.
#[test]
fn players_lists_who_is_online() {
    let (mut s, tx) = with_looks(1);
    s.admin_all = false;
    let anna = join(&mut s, &tx, "anna");
    let _bo = join(&mut s, &tx, "bo");
    drain(&anna);
    anna.send(ToServer::Chat("/players".into()));
    s.tick();
    let answer = drain(&anna).into_iter().filter_map(|m| m.told()).collect::<Vec<_>>().join("\n");
    assert!(answer.contains("2 online") && answer.contains("anna") && answer.contains("bo"), "{answer}");
}
