//! Airships (ADR 0612, `server::airships`): a bag of cloth over a burner lifts the blocks that hang under it, drifts, is pushed by propellers, and
//! stands as blocks again where it comes down.
use super::*;
use engine::ship;
use glam::IVec3;

/// An airship on a floor of stone high over the land of `s`, so that nothing is in its way: a deck of 11 x 3 planks, two posts, a bag of 9 x 7 x 7 m inside with its
/// mouth 3 m over the deck, and the `more` blocks. Its wheel's cell, at one end of the deck, the nose along +x to the burner in the middle.
/// Client 0 stands beside it, client 1 at the far end; nobody in creative.
fn moored(s: &mut Server, more: &[(IVec3, &str)]) -> Block {
    let (_, air) = on_land(s);
    let b = |o: IVec3| Block { pos: air.pos + IVec3::new(0, 0, 14) + o, ..air };
    let mut set = |o: IVec3, n: &str| s.world.set_block(b(o), BLOCKS.id(n));
    for x in -14..=14 {
        for y in -14..=14 {
            set(IVec3::new(x, y, -1), "stone");
        }
    }
    for x in -5..=5 {
        for y in -4..=4i32 {
            if y.abs() <= 1 {
                set(IVec3::new(x, y, 0), "planks");
            }
            for z in 4..=11 {
                if x.abs() == 5 || y.abs() == 4 || z == 11 {
                    set(IVec3::new(x, y, z), "balloon cloth");
                }
            }
        }
    }
    for x in [-5, 5] {
        for z in 1..4 {
            set(IVec3::new(x, 0, z), "wooden fence");
        }
    }
    let wheel = b(IVec3::new(-3, 0, 1));
    set(IVec3::new(-3, 0, 1), "airship wheel");
    set(IVec3::new(0, 0, 1), "balloon burner");
    more.iter().for_each(|(o, n)| set(*o, n));
    let up = phys::up(&s.world, s.world.block_centre(wheel));
    for (i, x) in [-4, 3].into_iter().enumerate().take(s.clients.len()) {
        let at = s.world.block_centre(b(IVec3::new(x, 0, 1))) - up * 0.49;
        (s.clients[i].phys.pos, s.clients[i].player.pos) = (at, at.to_array());
        s.clients[i].phys.vel = DVec3::ZERO;
    }
    wheel
}

/// Of the cell `o` from the middle of the deck, from the wheel's.
fn at(wheel: Block, o: IVec3) -> Block {
    Block { pos: wheel.pos + o + IVec3::new(3, 0, -1), ..wheel }
}

const BURNER: IVec3 = IVec3::new(0, 0, 1);

fn blocks(s: &Server) -> usize {
    s.snapshot().edits.iter().filter(|e| BLOCKS.get(e.1).is_some_and(|d| d.name != "stone" && d.name != "air")).count()
}

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ) as usize {
        s.tick();
    }
}

fn chat(l: &Link<ToServer, ToClient>) -> Vec<String> {
    drain(l).into_iter().filter_map(|m| m.told()).collect()
}

/// What the wheel's checklist says is wrong.
fn faults(l: &Link<ToServer, ToClient>) -> String {
    let lists = drain(l).into_iter().filter_map(|m| if let ToClient::LiftOff(engine::liftoff::Told::List(v)) = m { Some(v) } else { None });
    lists.flatten().filter(|c| c.go == engine::liftoff::Go::No).map(|c| c.say).collect::<Vec<_>>().join(" ")
}

fn put_in(s: &mut Server, b: Block, name: &str, n: u16) {
    let slots = s.chests.entry(key(b)).or_insert_with(|| vec![None; items::CHEST_SLOTS]);
    let k = slots.iter().position(|x| x.is_none()).unwrap();
    slots[k] = Some(Stack::new(ITEMS.named(name).unwrap(), n));
}

fn held(s: &Server, name: &str) -> u32 {
    let i = ITEMS.named(name).unwrap();
    s.chests.values().chain(s.ships.iter().flat_map(|s| s.chests.iter().map(|c| &c.1))).flatten().flatten().filter(|t| t.item == i).map(|t| t.n as u32).sum()
}

fn key_down(l: &Link<ToServer, ToClient>, i: Input) {
    l.send(ToServer::Input(i));
}

fn high(s: &Server) -> f64 {
    s.world.altitude(s.world.rigid.get(s.ships[0].body).unwrap().pos)
}

fn up() -> Input {
    Input { jump: true, ..Default::default() }
}

fn down() -> Input {
    Input { down: true, ..Default::default() }
}

/// Down until it stands as blocks; the seconds it took.
fn land(s: &mut Server) -> f64 {
    let mut t = 0.0;
    while !s.ships.is_empty() && t < 300.0 {
        run(s, 1.0);
        t += 1.0;
    }
    assert!(s.ships.is_empty() && s.world.rigid.list.is_empty(), "still up after {t} s");
    t
}

/// It lifts off its fire with everyone aboard, climbs while asked, hangs still when let go, burns its coal, and down it is the same blocks.
#[test]
fn an_airship_lifts_hangs_and_lands_as_blocks() {
    let (mut s, l) = server_with(2);
    let wheel = moored(&mut s, &[]);
    let n = blocks(&s);
    put_in(&mut s, at(wheel, BURNER), "coal lump", 40);
    let booked = s.item_made.get(&ITEMS.named("coal lump").unwrap()).copied().unwrap_or(0);
    chat(&l[0]);
    l[0].send(ToServer::Use(wheel));
    s.tick();
    let lines = chat(&l[0]);
    println!("{lines:?}");
    assert_eq!(s.ships.len(), 1, "{lines:?}");
    assert_eq!(blocks(&s), 0, "all of it is the body");
    let vol = s.bags[&s.ships[0].body].rig.bag.volume;
    assert_eq!(vol, 9.0 * 7.0 * 7.0);
    run(&mut s, 25.0);
    let h0 = high(&s);
    assert!(s.ships[0].still > 0.0, "it waits for its pilot");
    key_down(&l[0], up());
    run(&mut s, 20.0);
    let h1 = high(&s);
    assert!(h1 - h0 > 50.0, "its bag was hot: up at once, {} m", h1 - h0);
    key_down(&l[0], Input::default());
    run(&mut s, 8.0);
    let h2 = high(&s);
    run(&mut s, 20.0);
    let (h3, coal) = (high(&s), held(&s, "coal lump"));
    println!("{:.1} m up, hangs from {h2:.1} to {h3:.1}, {coal} coal left", h1 - h0);
    assert!((h3 - h2).abs() < 1.0, "{h2} {h3}");
    assert!((36..40).contains(&coal));
    assert_eq!(s.item_made[&ITEMS.named("coal lump").unwrap()] - booked, coal as i64 - 40, "what burnt is booked");
    let apart = s.clients[0].phys.pos.distance(s.clients[1].phys.pos);
    assert!((4.0..8.0).contains(&apart), "who stands aboard goes along: {apart} m");
    // the strip's numbers
    let helm = drain(&l[0]).into_iter().rev().find_map(|m| if let ToClient::Helm(h) = m { h } else { None }).unwrap();
    let bag = helm.bag.unwrap();
    println!("{helm:?}");
    assert!((40..100).contains(&bag.full) && !bag.hydrogen && !bag.leaks && bag.left.unwrap() > 1000.0 && helm.lift > 1.08);
    key_down(&l[0], down());
    println!("down in {} s: {:?}", land(&mut s), chat(&l[0]));
    assert_eq!(blocks(&s), n, "every block of it is back");
    assert!(held(&s, "coal lump") > 30);
    assert!(s.clients.iter().all(|c| c.vitals.dead.is_none() && c.vitals.health == Vitals::default().health && c.seat.is_none()));
    assert!(s.bags.is_empty() && s.moored.len() == 1);
    assert!(s.moored.values().next().unwrap().kept.float.hot > 0.3, "still warm");
}

/// Why one does not fly, in words that say what to do.
#[test]
fn it_says_why_it_cannot_fly() {
    let (mut s, l) = server_with(1);
    let wheel = moored(&mut s, &[]);
    let mut ask = |s: &mut Server| {
        chat(&l[0]);
        run(s, 1.0);
        l[0].send(ToServer::Use(wheel));
        s.tick();
        assert!(s.ships.is_empty());
        faults(&l[0])
    };
    let line = ask(&mut s);
    assert!(line.contains("burner is empty"), "{line}");
    put_in(&mut s, at(wheel, BURNER), "coal lump", 4);
    // a floor of lead blocks
    for x in -4..=4 {
        for y in [-3, -2, 2, 3] {
            s.world.set_block(at(wheel, IVec3::new(x, y, 0)), BLOCKS.id("lead"));
        }
    }
    let line = ask(&mut s);
    println!("{line}");
    assert!(line.contains("too heavy") && line.contains("lead") && line.contains("m3 bigger"), "{line}");
    for x in -4..=4 {
        for y in -3..=3 {
            s.world.set_block(at(wheel, IVec3::new(x, y, 11)), AIR);
        }
    }
    let line = ask(&mut s);
    assert!(line.contains("nothing holds the hot air"), "{line}");
    s.world.set_block(at(wheel, BURNER), AIR);
    let line = ask(&mut s);
    assert!(line.contains("no balloon burner"), "{line}");
}

/// Left by its pilot it hangs in the wind while someone is aboard, and comes down when nobody is.
#[test]
fn it_hangs_while_anyone_is_aboard() {
    let (mut s, l) = server_with(1);
    let wheel = moored(&mut s, &[]);
    put_in(&mut s, at(wheel, BURNER), "coal lump", 40);
    l[0].send(ToServer::Use(wheel));
    s.tick();
    key_down(&l[0], up());
    run(&mut s, 40.0);
    key_down(&l[0], Input::default());
    run(&mut s, 5.0);
    let (id, helm) = (s.ships[0].body, s.ships[0].helm);
    l[0].send(ToServer::Touch { id, at: helm.to_array() });
    run(&mut s, 5.0);
    assert!(s.ships[0].pilot.is_none(), "{:?}", chat(&l[0]));
    let h = high(&s);
    run(&mut s, 20.0);
    assert!((high(&s) - h).abs() < 1.5, "it hangs: {h} to {}", high(&s));
    // fuel from the hand goes into the burner in flight
    s.clients[0].slots[0] = Some(Stack::new(ITEMS.named("coal lump").unwrap(), 5));
    s.clients[0].hand = 0;
    let had = held(&s, "coal lump");
    let mid = s.world.rigid.get(id).unwrap().to_world(helm.as_dvec3() + DVec3::new(2.5, 0.5, 0.01));
    s.clients[0].phys.pos = mid;
    l[0].send(ToServer::Touch { id, at: (helm + IVec3::X * 3).to_array() });
    run(&mut s, 0.3);
    println!("{:?}", chat(&l[0]));
    assert!(held(&s, "coal lump") >= had + 4 && s.clients[0].slots[0].is_none());
    // off it goes: nobody aboard
    let up = phys::up(&s.world, mid);
    s.clients[0].phys.pos = mid - up * 60.0;
    s.clients[0].creative = true;
    let h = high(&s);
    run(&mut s, 15.0);
    assert!(s.ships.is_empty() || high(&s) < h - 15.0, "it comes down");
}

/// Propellers along its nose push it and let it turn, off a steam engine's coal or off batteries; one across pushes nothing.
#[test]
fn propellers_push_and_turn_it() {
    let far = |more: &[(IVec3, &str)], stock: bool, charge: f64| {
        let (mut s, l) = server_with(1);
        let wheel = moored(&mut s, more);
        put_in(&mut s, at(wheel, BURNER), "coal lump", 40);
        for (o, n) in more {
            match *n {
                "airship engine" if stock => put_in(&mut s, at(wheel, *o), "coal lump", 10),
                "lead-acid battery" => {
                    s.elec.stored.insert(key(at(wheel, *o)), charge);
                }
                _ => {}
            }
        }
        l[0].send(ToServer::Use(wheel));
        s.tick();
        assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
        key_down(&l[0], up());
        run(&mut s, 40.0);
        let id = s.ships[0].body;
        let nose = |s: &Server| s.world.rigid.get(id).unwrap().rot * s.ships[0].nose;
        let (p, n0) = (s.world.rigid.get(id).unwrap().pos, nose(&s));
        key_down(&l[0], Input { mv: [1.0, 0.0], ..Default::default() });
        run(&mut s, 15.0);
        let went = (s.world.rigid.get(id).unwrap().pos - p).dot(n0);
        let n0 = nose(&s);
        key_down(&l[0], Input { mv: [0.0, 1.0], ..Default::default() });
        run(&mut s, 3.0);
        let up = phys::up(&s.world, p);
        let turned = -n0.cross(nose(&s)).dot(up).asin();
        println!("{more:?}: {went:.1} m in 15 s, turned {turned:.2} rad, {:?}", s.ships[0].charge);
        (went, turned)
    };
    let (a, b, e) = (IVec3::new(-4, 1, 1), IVec3::new(-4, -1, 1), IVec3::new(2, 1, 1));
    let both = [(a, "airship propeller"), (b, "airship propeller"), (e, "airship engine")];
    let (went, turned) = far(&both, true, 0.0);
    assert!(went > 40.0 && turned > 0.5, "{went} {turned}");
    let (went, turned) = far(&both, false, 0.0);
    assert!(went.abs() < 20.0 && turned.abs() < 0.05, "no fuel in the engine: {went} {turned}");
    let (went, _) = far(&[(a, "airship propeller 1"), (e, "airship engine")], true, 0.0);
    assert!(went.abs() < 20.0, "it stands across: {went}");
    let wired = [(a, "airship propeller"), (e, "electric motor"), (IVec3::new(3, 1, 1), "lead-acid battery")];
    let (went, _) = far(&wired, false, 1e7);
    assert!(went > 25.0, "{went}");
}

/// On hydrogen it lifts for no fuel; with the steam engine's fire beside it, one day it burns, and it sinks and hurts nobody.
#[test]
fn hydrogen_lifts_it_and_a_fire_ends_it() {
    let (mut s, l) = server_with(1);
    let wheel = moored(&mut s, &[(BURNER, "hydrogen valve"), (IVec3::new(-4, 1, 1), "airship propeller"), (IVec3::new(2, 1, 1), "airship engine")]);
    put_in(&mut s, at(wheel, BURNER), "hydrogen tank", 1);
    put_in(&mut s, at(wheel, IVec3::new(2, 1, 1)), "coal lump", 60);
    chat(&l[0]);
    l[0].send(ToServer::Use(wheel));
    s.tick();
    let lines = chat(&l[0]);
    assert!(s.ships.len() == 1 && lines.iter().any(|t| t.contains("can light the hydrogen")), "{lines:?}");
    // (and all of it is on its card)
    assert!(lines.iter().filter_map(|t| t.strip_prefix("Aboard. ")).all(|t| card_lines(t) <= 4), "{lines:?}");
    // (its keys stand on the screen as long as it flies: no card says them)
    assert!(!lines.iter().any(|t| t.contains("climbs") || t.contains("get up")), "{lines:?}");
    key_down(&l[0], up());
    run(&mut s, 40.0);
    key_down(&l[0], Input::default());
    run(&mut s, 60.0);
    let (h, coal) = (high(&s), held(&s, "coal lump"));
    assert_eq!((coal, held(&s, "hydrogen tank"), held(&s, "empty tank")), (60, 0, 1), "nothing burns while nothing turns");
    // (its pilot reads that the engine turns the propeller, but not where its coal cannot burn)
    let turned = |burns| s.bags[&s.ships[0].body].reading(&s.ships[0], 1.0, burns, false).turned;
    assert_eq!((turned(true), turned(false)), (1, 0));
    run(&mut s, 60.0);
    assert!((high(&s) - h).abs() < 5.0);
    key_down(&l[0], Input { mv: [0.0, 1.0], ..Default::default() });
    let mut t = 0;
    while !s.ships.is_empty() && s.bags[&s.ships[0].body].kept.float.gas > 0.0 && t < 600 {
        run(&mut s, 1.0);
        t += 1;
    }
    println!("alight after {t} s: {:?}", chat(&l[0]));
    // (its cloth has holes now, too many to hold anything or not)
    let bag = s.bags[&s.ships[0].body].rig.bag;
    assert!(t < 600 && (bag.leaks > 0.0 || bag.volume < 441.0), "{bag:?}");
    key_down(&l[0], down());
    land(&mut s);
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].vitals.health == Vitals::default().health, "it sank, it did not drop");
}

/// Saved in flight and standing, its bag is as full as it was; and the floor of planks it came down on stays there when it leaves.
#[test]
fn a_save_keeps_its_bag_and_a_floor_stays_behind() {
    let (mut s, l) = server_with(1);
    let wheel = moored(&mut s, &[]);
    put_in(&mut s, at(wheel, BURNER), "coal lump", 40);
    l[0].send(ToServer::Use(wheel));
    s.tick();
    // a floor of planks where it stood
    for x in -14..=14 {
        for y in -14..=14 {
            s.world.set_block(at(wheel, IVec3::new(x, y, -1)), BLOCKS.id("planks"));
        }
    }
    let floor = blocks(&s);
    key_down(&l[0], up());
    run(&mut s, 25.0);
    let back = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!(back.airships, s.airships_file());
    let again = Server::from_save(back, channel().1);
    let (a, b) = (&s.bags[&s.ships[0].body], &again.bags[&again.ships[0].body]);
    assert!(a.kept.float.hot > 0.1 && a.kept == b.kept && a.rig == b.rig, "{a:?} {b:?}");
    key_down(&l[0], down());
    land(&mut s);
    let back = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert_eq!((back.airships.moored.len(), &back.airships), (1, &s.airships_file()));
    let mut again = Server::from_save(back, channel().1);
    assert!(again.moored == s.moored);
    // (dug away, a block of that floor is forgotten: what is built there next is the airship's)
    let by = again.moored.values().next().unwrap().shore[0];
    again.world.set_block(by, AIR);
    again.note_ships(&[(by, AIR)]);
    assert!(!again.moored.values().next().unwrap().shore.contains(&by));
    let wheel = s.moored.keys().map(|k| Block { body: k.0, face: k.1, pos: IVec3::new(k.2, k.3, k.4) }).next().unwrap();
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: wheel.pos + IVec3::Z, ..wheel });
    key_down(&l[0], Input::default());
    run(&mut s, 1.0);
    chat(&l[0]);
    l[0].send(ToServer::Use(wheel));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
    assert_eq!(blocks(&s), floor, "the floor is still there");
    assert!(s.moored.is_empty());
    // a damaged save's numbers are made whole
    let mut bad = s.airships_file();
    bad.aloft[0].1.float.hot = f64::NAN;
    bad.aloft[0].1.fire = -1.0;
    bad.check(|_| true);
    assert_eq!((bad.aloft[0].1.float.hot, bad.aloft[0].1.fire), (0.0, 0.0));
}

/// A round bag's cloth touches corner to corner where it steps in: it is all one, and holds.
#[test]
fn a_round_bag_is_all_of_one_piece() {
    let (mut s, l) = server_with(1);
    let wheel = moored(&mut s, &[]);
    let r = |x: i32, y: i32, z: i32| (x as f64 / 5.9).powi(2) + (y as f64 / 5.4).powi(2) + ((z as f64 - 8.0) / 4.9).powi(2) <= 1.0;
    let mut n = 0;
    for x in -7..=7 {
        for y in -7..=7i32 {
            for z in 4..=14 {
                let skin = r(x, y, z) && !(r(x + 1, y, z) && r(x - 1, y, z) && r(x, y + 1, z) && r(x, y - 1, z) && r(x, y, z + 1));
                s.world.set_block(at(wheel, IVec3::new(x, y, z)), if skin { BLOCKS.id("red balloon cloth") } else { AIR });
                n += skin as usize;
            }
        }
    }
    let rim = (0..8).rev().find(|x| r(*x, 0, 4)).unwrap();
    // (the posts reach its rim)
    for x in (rim.min(5)..=5).flat_map(|x| [x, -x]) {
        s.world.set_block(at(wheel, IVec3::new(x, 0, 3)), BLOCKS.id("planks"));
    }
    put_in(&mut s, at(wheel, BURNER), "coal lump", 40);
    l[0].send(ToServer::Use(wheel));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chat(&l[0]));
    let body = s.world.rigid.get(s.ships[0].body).unwrap();
    assert_eq!(body.cells.iter().filter(|m| **m == BLOCKS.id("red balloon cloth")).count(), n);
    let bag = s.bags[&s.ships[0].body].rig.bag;
    assert!(bag.volume > 300.0 && bag.leaks == 0.0, "{bag:?}");
}

/// A gale on its bag carries it off while it sinks, and still its deck holds on the ground it comes down on; nobody aboard is hurt when it
/// is blown against a wall.
#[test]
fn a_gale_neither_keeps_it_from_landing_nor_hurts() {
    let (mut s, l) = server_with(1);
    let wheel = moored(&mut s, &[]);
    put_in(&mut s, at(wheel, BURNER), "coal lump", 40);
    // a wall right across the end of the floor
    for y in -14..=14 {
        for z in 0..=20 {
            s.world.set_block(at(wheel, IVec3::new(13, y, z)), BLOCKS.id("stone"));
        }
    }
    l[0].send(ToServer::Use(wheel));
    key_down(&l[0], up());
    run(&mut s, 3.0);
    let along = s.world.rigid.get(s.ships[0].body).unwrap().rot * s.ships[0].nose;
    s.ships[0].flight.v += along * 25.0;
    key_down(&l[0], down());
    let mut t = 0;
    while !s.ships.is_empty() && t < 1200 {
        // (2 m/s2: a storm's push)
        s.ships[0].flight.v += along * 0.1;
        s.tick();
        t += 1;
    }
    assert!(s.ships.is_empty(), "still up after {t} ticks: {:?} {:?}, {:?}", s.ships[0].still, s.ships[0].flight.v, chat(&l[0]));
    assert!(s.clients[0].vitals.dead.is_none() && s.clients[0].vitals.health == Vitals::default().health);
}

/// A wheel joined to more than a body holds is told so, as is propellant that would be lost, and neither takes the server down.
#[test]
fn what_cannot_be_an_airship_is_told_so() {
    let (mut s, l) = server_with(1);
    let wheel = moored(&mut s, &[(IVec3::new(4, 0, 1), "fuel tank")]);
    put_in(&mut s, at(wheel, BURNER), "coal lump", 40);
    s.tanks.insert(key(at(wheel, IVec3::new(4, 0, 1))), 500.0);
    l[0].send(ToServer::Use(wheel));
    s.tick();
    let line = faults(&l[0]);
    assert!(s.ships.is_empty() && line.contains("fuel tank aboard still holds"), "{line}");
    assert_eq!(s.tanks.values().sum::<f64>(), 500.0);
    s.world.set_block(at(wheel, IVec3::new(4, 0, 1)), AIR);
    // arms of planks out both ways along each axis
    for k in 6..=58 {
        for o in [IVec3::X * k, IVec3::X * -k, IVec3::Y * k, IVec3::Y * -k] {
            s.world.set_block(at(wheel, o), BLOCKS.id("planks"));
        }
    }
    for k in 2..6 {
        s.world.set_block(at(wheel, IVec3::Y * k), BLOCKS.id("planks"));
        s.world.set_block(at(wheel, IVec3::Y * -k), BLOCKS.id("planks"));
    }
    run(&mut s, 1.0);
    l[0].send(ToServer::Use(wheel));
    s.tick();
    let list = drain(&l[0]).into_iter().find_map(|m| if let ToClient::LiftOff(engine::liftoff::Told::List(v)) = m { Some(v) } else { None }).unwrap();
    assert!(s.ships.is_empty() && list[0].say.contains("too big to fly") && list[0].name == engine::airship::WHOLE, "{list:?}");
}

/// The parts of data/airships.toml weigh in data/ships.toml what they are given there, and its wheel is a helm.
#[test]
fn the_wheel_is_a_helm() {
    assert!(ship::is_helm(BLOCKS.id("airship wheel")) && engine::airship::is_wheel(BLOCKS.id("airship wheel 3")));
    assert!(!engine::airship::is_wheel(BLOCKS.id("cockpit")));
    assert_eq!(ship::weighs(BLOCKS.id("red balloon cloth")), 20.0);
}

/// The airship the guide `first-balloon` builds, block for block, flies: with the propeller of its last page it goes along its nose, and before
/// that it lifts on charcoal alone.
#[test]
fn the_guide_s_first_balloon_flies() {
    let (all, _) = engine::guides::Guides::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/guides")), &BLOCKS);
    let g = all.named("first-balloon").unwrap();
    for steered in [false, true] {
        let (mut s, l) = server_with(1);
        let (_, air) = on_land(&s);
        let b = |o: IVec3| Block { pos: air.pos + IVec3::new(0, 0, 14) + o, ..air };
        for x in -20..=28 {
            for y in -20..=26 {
                s.world.set_block(b(IVec3::new(x, y, -1)), BLOCKS.id("stone"));
            }
        }
        let cells = g.scene(g.steps.len() - if steered { 1 } else { 2 }, f32::INFINITY).cells;
        let at = |n: &str| cells.iter().find(|c| BLOCKS.get(c.1 .0).is_some_and(|d| d.name == n)).map(|(c, _)| b(IVec3::new(c[2], c[0], c[1])));
        cells.iter().filter(|c| !BLOCKS.get(c.1 .0).is_some_and(|d| d.name == "grass")).for_each(|(c, (m, _))| s.world.set_block(b(IVec3::new(c[2], c[0], c[1])), *m));
        put_in(&mut s, at("balloon burner").unwrap(), "charcoal", 8);
        if let Some(e) = at("airship engine") {
            put_in(&mut s, e, "charcoal", 8);
        }
        let wheel = at("airship wheel 2").unwrap();
        s.clients[0].phys.pos = s.world.block_centre(Block { pos: wheel.pos + IVec3::X, ..wheel }) - phys::up(&s.world, s.world.block_centre(wheel)) * 0.49;
        chat(&l[0]);
        l[0].send(ToServer::Use(wheel));
        s.tick();
        println!("{:?}", chat(&l[0]));
        assert_eq!(s.ships.len(), 1);
        let h = high(&s);
        key_down(&l[0], up());
        run(&mut s, 45.0);
        assert!(high(&s) > h + 60.0, "{h} to {}", high(&s));
        if steered {
            let body = |s: &Server| s.world.rigid.get(s.ships[0].body).unwrap().clone();
            let was = body(&s);
            key_down(&l[0], Input { mv: [1.0, 0.0], ..Default::default() });
            run(&mut s, 15.0);
            let went = (body(&s).pos - was.pos).dot(was.rot * s.ships[0].nose);
            println!("{went:.0} m along its nose in 15 s");
            assert!(went > 25.0);
        }
    }
}

/// What a big airship costs a tick, in the air and at its gathering: `cargo test --release -- airship_cost --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn airship_cost() {
    let (mut s, l) = server_with(1);
    let wheel = moored(&mut s, &[]);
    put_in(&mut s, at(wheel, BURNER), "coal lump", 60);
    let mean = |s: &mut Server| {
        let t = std::time::Instant::now();
        run(s, 20.0);
        t.elapsed().as_secs_f64() * 1e3 / (20.0 * TICK_HZ)
    };
    let before = mean(&mut s);
    l[0].send(ToServer::Use(wheel));
    let t = std::time::Instant::now();
    s.tick();
    let gathers = t.elapsed().as_secs_f64() * 1e3;
    key_down(&l[0], up());
    run(&mut s, 20.0);
    let low = mean(&mut s);
    println!("a tick {before:.3} ms without, {low:.3} ms with it in the air; gathered in {gathers:.1} ms");
}
