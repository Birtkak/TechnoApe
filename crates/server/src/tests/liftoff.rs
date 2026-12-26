//! The lift-off ([draft], `server::liftoff`): the checklist, the count and what stops it, and who hears of it.
use super::*;
use engine::liftoff::{Check, Go, Told, Unfit, AGAIN_S, FIRST_S};
use glam::IVec3;

fn told(l: &Link<ToServer, ToClient>) -> (Vec<Told>, Vec<String>) {
    let (mut t, mut chat) = (Vec::new(), Vec::new());
    for m in drain(l) {
        match m {
            ToClient::LiftOff(x) => t.push(x),
            ToClient::Chat(x) => chat.push(x),
            ToClient::Notice(n) => chat.push(n.line()),
            _ => {}
        }
    }
    (t, chat)
}

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ).round() as usize {
        s.tick();
    }
}

fn keys(jump: bool, down: bool) -> ToServer {
    ToServer::Input(Input { jump, down, ..Default::default() })
}

fn last_list(t: &[Told]) -> Vec<Check> {
    t.iter().rev().find_map(|t| if let Told::List(v) = t { Some(v.clone()) } else { None }).expect("a list")
}

fn counts(t: &[Told]) -> Vec<u8> {
    t.iter().filter_map(|t| if let Told::Count { left, .. } = t { Some(*left) } else { None }).collect()
}

fn line<'a>(v: &'a [Check], name: &str) -> &'a Check {
    v.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no {name} in {v:?}"))
}

/// The developer, 2026-12-25: "remove all the planet name clutter in mission control".
#[test]
fn the_worlds_in_reach_are_counted_not_named() {
    let said = |back, there| { let c = crate::liftoff::reach((back, there)); (c.go, c.say) };
    assert_eq!(said(0, 0), (Go::Care, "no other world on this much fuel".into()));
    assert_eq!(said(1, 0), (Go::Go, "1 world and back".into()));
    assert_eq!(said(0, 2), (Go::Care, "2 worlds, but not back".into()));
    assert_eq!(said(32, 1), (Go::Go, "32 worlds and back, 1 more one way".into()));
}

/// Client 1 put `m` m over the ground away from client 0, out of the count's hearing.
fn far_off(s: &mut Server) {
    let up = phys::up(&s.world, s.clients[1].phys.pos);
    let p = s.clients[1].phys.pos + up * 900.0;
    (s.clients[1].phys.pos, s.clients[1].player.pos, s.clients[1].spectator) = (p, p.to_array(), true);
}

/// A tap of jump counts ten down, the engines light at the end, the ship climbs clear by itself and hovers; everyone hears of it, the count
/// only those near. Down again and up once more it counts five, and only those near hear of it.
#[test]
fn a_tap_of_jump_counts_down_and_everyone_hears_of_the_first_flight() {
    let (mut s, l) = server_with(2);
    let helm = super::ships::built(&mut s);
    far_off(&mut s);
    l[0].send(ToServer::Use(helm));
    run(&mut s, 2.0);
    let (t, _) = told(&l[0]);
    let list = last_list(&t);
    assert!(list.iter().all(|c| c.go != Go::No) && line(&list, "Engines").go == Go::Go && counts(&t).is_empty(), "{list:?}");
    told(&l[1]);
    l[0].send(keys(true, false));
    s.tick();
    l[0].send(keys(false, false));
    let h0 = s.world.altitude(s.clients[0].phys.pos);
    run(&mut s, FIRST_S as f64 - 1.5);
    assert!(s.ships[0].flight.burn > 0.3 && (s.world.altitude(s.clients[0].phys.pos) - h0).abs() < 0.1, "lit and still on the pad");
    run(&mut s, 12.0);
    let (t, _) = told(&l[0]);
    assert_eq!(counts(&t), (1..=FIRST_S).rev().collect::<Vec<_>>());
    assert!(t.iter().any(|t| matches!(t, Told::Off { line, .. } if line.contains("first flight"))) && last_list(&t).is_empty(), "{t:?}");
    let rose = s.world.altitude(s.clients[0].phys.pos) - h0;
    assert!((25.0..80.0).contains(&rose) && s.ships[0].flight.v.length() < 0.5, "clear of the pad it waits for its pilot: {rose} m");
    let (t, chat) = told(&l[1]);
    assert!(counts(&t).is_empty() && t.iter().any(|t| matches!(t, Told::Off { .. })) && chat.iter().any(|c| c.starts_with("Lift-off from Terra")), "{t:?} {chat:?}");
    // down, and up again: a hop is no news
    l[0].send(keys(false, true));
    for _ in 0..120 {
        run(&mut s, 1.0);
    }
    assert!(s.ships.is_empty(), "down as blocks");
    l[0].send(keys(false, false));
    run(&mut s, 0.5);
    let helm = s.snapshot().edits.iter().find(|e| engine::ship::is_helm(e.1)).unwrap().0;
    l[0].send(ToServer::Use(helm));
    s.tick();
    (told(&l[0]), told(&l[1]));
    l[0].send(keys(true, false));
    run(&mut s, AGAIN_S as f64 + 2.0);
    let ((t, _), (far, chat)) = (told(&l[0]), told(&l[1]));
    assert_eq!(counts(&t), (1..=AGAIN_S).rev().collect::<Vec<_>>());
    assert!(far.is_empty() && !chat.iter().any(|c| c.contains("ift-off")), "{far:?} {chat:?}");
}

/// Who holds jump on through the lift-off keeps the autopilot: it took that for a hand on the stick 30 m up, and the trip was gone. Let go and pressed
/// again, it takes over.
#[test]
fn jump_held_through_the_lift_off_keeps_the_trip() {
    let (mut s, l, luna) = super::ships::ship_for_luna();
    let up = |s: &Server| s.world.altitude(s.clients[0].phys.pos);
    let h0 = up(&s);
    l.send(ToServer::Bound(Some(luna as u16)));
    l.send(keys(true, false));
    let mut t = 0.0;
    while up(&s) < h0 + 100.0 && t < 60.0 {
        run(&mut s, 0.5);
        t += 0.5;
    }
    let (_, said) = told(&l);
    assert!(t < 60.0 && s.ships[0].to == Some(luna as u16), "{t} s, {said:?}");
    // (nor does it break off a landing)
    (s.ships[0].to, s.ships[0].landing) = (None, true);
    run(&mut s, 0.5);
    assert!(s.ships[0].landing, "{:?}", told(&l).1);
    (s.ships[0].to, s.ships[0].landing) = (Some(luna as u16), false);
    l.send(keys(false, false));
    run(&mut s, 0.5);
    assert!(s.ships[0].to.is_some());
    l.send(keys(true, false));
    run(&mut s, 0.5);
    assert!(s.ships[0].to.is_none() && told(&l).1.iter().any(|c| c.starts_with("Autopilot off")));
}

/// The down key, getting up, and a block put over the ship each stop the count; the ship stays, and its next flight is still its first.
#[test]
fn a_count_is_stopped() {
    let (mut s, l) = server_with(1);
    let helm = super::ships::built(&mut s);
    let stopped = |l: &Link<ToServer, ToClient>| told(l).0.into_iter().find_map(|t| if let Told::Stopped { why, .. } = t { Some(why) } else { None });
    l[0].send(ToServer::Use(helm));
    s.tick();
    let h0 = s.world.altitude(s.clients[0].phys.pos);
    let begin = |s: &mut Server| {
        l[0].send(keys(false, false));
        run(s, 0.2);
        l[0].send(keys(true, false));
        run(s, 3.0);
    };
    begin(&mut s);
    l[0].send(keys(false, true));
    run(&mut s, 0.2);
    assert_eq!(stopped(&l[0]).as_deref(), Some("the pilot stopped it"));
    begin(&mut s);
    let over = Block { pos: helm.pos + IVec3::new(-1, 0, 5), ..helm };
    s.world.set_block(over, BLOCKS.id("granite"));
    run(&mut s, 1.1);
    let why = stopped(&l[0]).unwrap();
    assert!(why.contains("over the ship"), "{why}");
    s.world.set_block(over, AIR);
    begin(&mut s);
    let (id, at) = (s.ships[0].body, s.world.rigid.get(s.ships[0].body).unwrap().cells.iter().position(|m| engine::ship::is_helm(*m)).unwrap() as i32);
    let d = s.world.rigid.get(id).unwrap().dims;
    l[0].send(ToServer::Touch { id, at: [at % d.x, at / d.x % d.y, at / (d.x * d.y)] });
    run(&mut s, FIRST_S as f64);
    assert_eq!(stopped(&l[0]).as_deref(), Some("nobody is at the helm"));
    assert!(s.ships.is_empty(), "left alone it is blocks again");
    assert!((s.world.altitude(s.clients[0].phys.pos) - h0).abs() < 4.0);
    l[0].send(ToServer::Use(helm));
    s.tick();
    assert!(s.ships[0].launch.first, "it has not flown yet");
}

/// A ship that cannot fly names all that is wrong with it at once.
#[test]
fn the_list_names_every_fault_at_once() {
    let (mut s, l) = server_with(1);
    let helm = super::ships::built(&mut s);
    s.clients[0].creative = false;
    let engine = Block { pos: helm.pos + IVec3::new(-1, 0, -2), ..helm };
    s.world.set_block(engine, AIR);
    l[0].send(ToServer::Use(helm));
    s.tick();
    let list = last_list(&told(&l[0]).0);
    assert!(s.ships.is_empty());
    assert!(list.iter().all(|c| c.name != "Ship"), "the line of the engines says it: {list:?}");
    assert_eq!([line(&list, "Engines").go, line(&list, "Fuel").go, line(&list, "Life support").go], [Go::No, Go::No, Go::Care], "{list:?}");
}

/// With the list of a ship that cannot fly goes what it looks like, as it would be with its pilot in it, and which blocks are at fault: empty tanks, a second
/// seat, or what stands where the launch pad is missing; nothing where a part is not there.
#[test]
fn a_ship_that_cannot_fly_is_shown_with_its_fault() {
    let (mut s, l) = server_with(1);
    let helm = super::ships::built(&mut s);
    s.clients[0].creative = false;
    let list = std::cell::RefCell::new(Vec::new());
    let look = |s: &mut Server| {
        run(s, 0.6);
        told(&l[0]);
        l[0].send(ToServer::Use(helm));
        s.tick();
        let t = told(&l[0]).0;
        *list.borrow_mut() = last_list(&t);
        t.into_iter().find_map(|t| if let Told::Unfit(u) = t { Some(*u) } else { None })
    };
    let names = |u: &Unfit| -> Vec<String> {
        let at = |c: &[u8; 3]| u.cells.iter().find(|x| x.0 == *c).map(|x| BLOCKS.get(x.1).unwrap().name.clone()).expect("a block of the ship");
        u.at.iter().map(at).collect()
    };
    let dry = look(&mut s).expect("its look");
    assert!(dry.wrong == "No fuel" && !dry.floats && names(&dry).iter().all(|n| n == "fuel tank") && !dry.at.is_empty(), "{} {:?}", dry.wrong, names(&dry));
    assert!(line(&list.borrow(), "Fuel").say.contains("propellant canisters") && list.borrow().iter().all(|c| c.name != "Ship"), "{list:?}");
    let beside = Block { pos: helm.pos + IVec3::Z, ..helm };
    let was = s.world.block(beside);
    s.world.set_block(beside, s.world.block(helm));
    let two = look(&mut s).unwrap();
    assert!(two.wrong == "Two seats" && two.at.len() == 2, "{} {:?}", two.wrong, names(&two));
    s.world.set_block(beside, was);
    let engine = Block { pos: helm.pos + IVec3::new(-1, 0, -2), ..helm };
    let had = s.world.block(engine);
    s.world.set_block(engine, AIR);
    let none = look(&mut s).unwrap();
    assert!(none.at.is_empty() && none.wrong.is_empty() && none.cells.len() + 1 == dry.cells.len(), "what is not there is nowhere");
    s.world.set_block(engine, had);
    // off its pad: what touches the ground
    let pads: Vec<Block> = s.snapshot().edits.iter().filter(|e| e.1 == *engine::ship::PAD_ID).map(|e| e.0).collect();
    pads.iter().for_each(|b| s.world.set_block(*b, AIR));
    let bare = look(&mut s).unwrap();
    assert!(bare.wrong == "No pad" && !bare.at.is_empty() && bare.at.iter().all(|c| c[2] == 0), "{} {:?}", bare.wrong, names(&bare));
    // in creative its tanks are full: it flies, and is a body with the same blocks the same way round
    pads.iter().for_each(|b| s.world.set_block(*b, *engine::ship::PAD_ID));
    s.clients[0].creative = true;
    assert!(look(&mut s).is_none());
    let b = s.world.rigid.get(s.ships[0].body).unwrap();
    assert!(b.dims.to_array().map(|v| v as u8) == dry.dims && dry.cells.iter().all(|(c, m)| b.cell(IVec3::new(c[0] as i32, c[1] as i32, c[2] as i32)) == *m));
    assert_eq!([dry.nose[0] as f64, dry.nose[1] as f64], [s.ships[0].nose.x, s.ships[0].nose.y]);
}

/// One with no suit and no life support is not flown to where nobody breathes.
#[test]
fn nobody_is_flown_to_another_world_without_air() {
    let (mut s, l) = server_with(1);
    let helm = super::ships::built(&mut s);
    l[0].send(ToServer::Use(helm));
    s.tick();
    s.clients[0].creative = false;
    let to = (1..s.world.bodies.len()).find(|b| *b != s.world.nearest(s.clients[0].phys.pos)).unwrap() as u16;
    s.ships[0].to = Some(to);
    s.tick();
    let (t, chat) = told(&l[0]);
    assert!(line(&last_list(&t), "Life support").go == Go::No && counts(&t).is_empty() && s.ships[0].to.is_none(), "{t:?}");
    let why = t.iter().find_map(|t| if let Told::Stopped { why, .. } = t { Some(why) } else { None }).expect("told why it stays");
    assert!(why.contains("space suit") && chat.is_empty(), "{why} {chat:?}");
}

/// Up on its last drops it falls back and stands as blocks again; told to land just after it left, it lands.
#[test]
fn a_ship_that_comes_down_early_settles() {
    for dry in [true, false] {
        let (mut s, l) = server_with(1);
        let helm = super::ships::built(&mut s);
        l[0].send(ToServer::Use(helm));
        s.tick();
        l[0].send(keys(true, false));
        s.tick();
        l[0].send(keys(false, false));
        run(&mut s, FIRST_S as f64 + 2.0);
        assert!(s.ships[0].flew && s.ships[0].launch.rising());
        if dry {
            s.ships[0].flight.fuel = 0.0;
        } else {
            l[0].send(ToServer::Bound(Some(s.world.nearest(s.clients[0].phys.pos) as u16)));
        }
        run(&mut s, 40.0);
        assert!(s.ships.is_empty(), "dry {dry}: it never settled");
    }
}

/// The pilot gone in a count for the autopilot stops it, and the world is told both; earth left in the hull is seen before any count.
#[test]
fn an_empty_helm_stops_the_autopilot_too_and_a_held_ship_is_no_go() {
    let (mut s, l) = server_with(2);
    let helm = super::ships::built(&mut s);
    far_off(&mut s);
    let earth = Block { pos: helm.pos + IVec3::new(-1, 0, 1), ..helm };
    l[0].send(ToServer::Use(helm));
    s.tick();
    s.world.set_block(earth, BLOCKS.id("dirt"));
    l[0].send(keys(true, false));
    run(&mut s, 1.1);
    let (t, _) = told(&l[0]);
    assert!(line(&last_list(&t), "Way up").go == Go::No && counts(&t).is_empty(), "{t:?}");
    s.world.set_block(earth, AIR);
    s.ships[0].to = Some((1..s.world.bodies.len()).find(|b| *b != s.world.nearest(s.clients[0].phys.pos)).unwrap() as u16);
    run(&mut s, 2.0);
    assert!(!counts(&told(&l[0]).0).is_empty());
    assert!(s.ships_file().flying[0].to.is_none(), "saved on its pad it goes nowhere on the load");
    s.clients[0].vitals.dead = Some("a test".into());
    run(&mut s, FIRST_S as f64 + 2.0);
    assert!(s.ships.is_empty(), "it stays, as blocks");
    let said = told(&l[1]).1;
    assert!(said.iter().any(|c| c.contains("Lift-off from")) && said.iter().any(|c| c.contains("countdown is stopped")), "{said:?}");
}

/// `/start liftoff`, played by its sign: the ship filled from the hotbar, the checklist read, Luna picked, and it counts down and leaves
/// with its pilot unharmed once the probe is there.
#[test]
fn the_lift_off_camp_leads_to_a_lift_off() {
    let (mut s, l) = server_with(1);
    let (pole, _) = on_land(&s);
    s.put(0, pole, DVec3::X);
    l[0].send(ToServer::Chat("/start liftoff".into()));
    // (its probe lands 20 s on)
    run(&mut s, 30.0);
    let edits = s.snapshot().edits;
    let all = |n: &str| edits.iter().filter(|e| e.1 == BLOCKS.id(n)).map(|e| e.0).collect::<Vec<_>>();
    let up = phys::up(&s.world, s.clients[0].phys.pos);
    let tank = all("fuel tank")[0];
    let can = ITEMS.named("propellant canister").unwrap();
    s.clients[0].phys.pos = s.world.block_centre(tank) + up * 2.0;
    // (the four stacks in hand, then those of the chest)
    for k in 0..8 {
        s.clients[0].hand = k % 4;
        if k >= 4 {
            s.clients[0].slots[k as usize % 4] = Some(Stack::new(can, 64));
        }
        s.clients[0].helm_used = 0;
        s.fill_tank(0, tank);
    }
    let helm = edits.iter().find(|e| engine::ship::is_helm(e.1)).unwrap().0;
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: helm.pos - IVec3::X, ..helm }) - up * 0.49;
    run(&mut s, 1.0);
    let filled = told(&l[0]).1;
    l[0].send(ToServer::Use(helm));
    run(&mut s, 3.0);
    let (t, chat) = told(&l[0]);
    let list = last_list(&t);
    println!("{filled:?}\n{list:#?}");
    assert!(list.iter().all(|c| c.go != Go::No) && line(&list, "Map of Luna").go == Go::Go, "{list:?} {chat:?}");
    // (in words, not in weights and thrusts)
    assert_eq!((line(&list, "Engines").say.as_str(), line(&list, "Fuel").say.as_str()), ("4 engines, strong enough to lift off", "tanks full"));
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap();
    l[0].send(ToServer::Bound(Some(luna as u16)));
    run(&mut s, FIRST_S as f64 + 20.0);
    let (t, chat) = told(&l[0]);
    assert_eq!(counts(&t), (1..=FIRST_S).rev().collect::<Vec<_>>(), "{chat:?}");
    assert!(t.iter().any(|t| matches!(t, Told::Off { .. })) && s.ships[0].to == Some(luna as u16), "{chat:?}");
    assert!(s.world.altitude(s.clients[0].phys.pos) > 100.0 && s.clients[0].vitals.health == engine::vitals::MAX, "{chat:?}");
}
