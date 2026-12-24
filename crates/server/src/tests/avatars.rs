//! The player drones ([draft], `server::avatars`).
use super::*;
use engine::avatar;
use engine::drone::Order;
use engine::robots::REACH_M;

fn put(s: &mut Server, put: &[(Block, &str)]) {
    let edits: Vec<(Block, u16)> = put.iter().map(|(b, n)| (*b, BLOCKS.id(n))).collect();
    for &(b, m) in &edits {
        s.world.set_block(b, m);
    }
    s.note_power(&edits);
    s.note_robots(&edits);
    s.note_avatars(&edits);
}

fn shifted(b: Block, x: i32, y: i32) -> Block {
    Block { pos: b.pos + glam::IVec3::new(x, y, 0), ..b }
}

/// The cell `h` over the ground of Luna.
fn moon(s: &Server, h: f64) -> Block {
    let d = DVec3::new(0.3, 0.2, 0.93).normalize();
    let b = &s.world.bodies[1];
    s.world.block_at(b.centre + d * (b.top(d) + h))
}

/// A player beside a console with power on Terra, a pad on Luna and a robot station ten metres from it, with no power: the player's link,
/// the console and its flywheel, the pad and the station.
fn base() -> (Server, Link<ToServer, ToClient>, Block, Block, Block, Block) {
    let (mut s, mut links) = server_with(1);
    let l = links.remove(0);
    s.tick();
    let (feet, _) = on_land(&s);
    s.clients[0].phys.pos = feet;
    s.clients[0].player.name = "ape".into();
    let at = s.world.block_at(feet + phys::up(&s.world, feet));
    let (console, wheel) = (shifted(at, 1, 0), shifted(at, 2, 0));
    let pad = moon(&s, 0.5);
    let station = shifted(pad, -10, 0);
    put(&mut s, &[(console, "drone console"), (wheel, "electric flywheel"), (pad, avatar::PAD), (station, "robot station")]);
    s.restore_charges(&[(wheel, 9.0e6)]);
    for _ in 0..90 {
        s.tick();
    }
    drain(&l);
    (s, l, console, wheel, pad, station)
}

fn told(got: &[ToClient]) -> Vec<Option<avatar::Told>> {
    got.iter().filter_map(|m| if let ToClient::Avatar(t) = m { Some(t.clone()) } else { None }).collect()
}

fn place(s: &Server) -> engine::ship::Place {
    s.places().into_iter().find(|p| matches!(p.what, engine::ship::What::Avatar { .. })).expect("the drone is on the map")
}

/// Orders are taken a few a second.
fn look(s: &mut Server, l: &Link<ToServer, ToClient>) -> Vec<ToClient> {
    for _ in 0..4 {
        s.tick();
    }
    drain(l);
    l.send(ToServer::Drone(Order::Look(place(s).id)));
    s.tick();
    drain(l)
}

fn has(s: &Server, name: &str) -> u32 {
    s.clients[0].slots.iter().flatten().filter(|t| t.item == ITEMS.named(name).unwrap()).map(|t| t.n as u32).sum()
}

fn give(s: &mut Server, k: usize, name: &str, n: u16) {
    s.clients[0].slots[k] = Some(Stack::new(ITEMS.named(name).unwrap(), n));
}

/// Digs `b` with what is in hand slot `k`: whether it is another block now (stone breaks to rubble).
fn dig(s: &mut Server, l: &Link<ToServer, ToClient>, b: Block, k: u8) -> bool {
    let shape = Shape::one(b);
    let was = s.world.block(b);
    l.send(ToServer::Hand(k));
    l.send(ToServer::Dig(Some(shape)));
    wait(s, 8.0);
    l.send(ToServer::Edit { seq: 1, shape, material: 0, put: None });
    s.tick();
    s.world.block(b) != was
}

/// From Terra a player works on Luna: the drone digs and builds there with slots of its own, the body stays by the console and is
/// seen there, and each has its own things when it is taken up again.
#[test]
fn a_player_works_on_luna_from_terra() {
    let (mut s, l, _, _, pad, _) = base();
    give(&mut s, 5, "iron ingot", 7);
    let (feet, vitals) = (s.clients[0].phys.pos, s.clients[0].vitals.health);
    assert_eq!((place(&s).body, place(&s).pilot.as_str(), place(&s).what), (1, "", engine::ship::What::Avatar { home: true, covered: true }));
    let got = look(&mut s, &l);
    let link = told(&got).pop().flatten().unwrap_or_else(|| panic!("{:?}", chats(&got)));
    assert_eq!((link.pad, link.name.as_str(), link.posts.len(), link.console), (pad, "Luna 1", 1, true));
    let me = s.clients[0].player.name.clone();
    assert_eq!(place(&s).pilot, me);
    let home = avatar::home(&s.world, pad);
    assert!(s.clients[0].phys.pos.distance(home) < 0.5);
    assert_eq!((has(&s, avatar::ARM), has(&s, "iron ingot")), (1, 0), "its own slots");
    // it hangs, breathes nothing and hungers for nothing
    wait(&mut s, 3.0);
    assert!(s.clients[0].phys.pos.distance(home) < 0.5 && s.clients[0].vitals.dead.is_none() && s.clients[0].breath == vitals::Breath::default());
    // everybody sees the body where it stands
    let body = drain(&l).into_iter().rev().find_map(|m| if let ToClient::Players(v) = m { Some(v) } else { None }).unwrap();
    assert!(DVec3::from_array(body[0].pos).distance(feet) < 1.0, "{:?}", body[0].pos);
    // rock dug with its arm, and a wall put up
    let rock = shifted(pad, 0, 2);
    s.world.set_block(rock, BLOCKS.id("stone"));
    assert!(dig(&mut s, &l, rock, 0), "dug: {:?} {} m", BLOCKS.get(s.world.block(rock)).map(|d| &d.name), s.world.block_centre(rock).distance(s.clients[0].phys.pos));
    assert_eq!(has(&s, avatar::ARM), 1);
    let rock = shifted(pad, 0, -2);
    s.world.set_block(rock, 0);
    give(&mut s, 1, "planks", 4);
    l.send(ToServer::Hand(1));
    l.send(ToServer::Edit { seq: 2, shape: Shape::one(rock), material: BLOCKS.id("planks"), put: None });
    s.tick();
    assert_eq!((s.world.block(rock), has(&s, "planks")), (BLOCKS.id("planks"), 3), "{:?}", chats(&drain(&l)));
    // back in the body, with what that had
    l.send(ToServer::Drone(Order::Leave));
    s.tick();
    assert_eq!(told(&drain(&l)), [None]);
    assert!(s.clients[0].phys.pos.distance(feet) < 1.0);
    assert_eq!((has(&s, avatar::ARM), has(&s, "planks"), has(&s, "iron ingot"), s.clients[0].vitals.health), (0, 0, 7, vitals));
    look(&mut s, &l);
    assert_eq!((has(&s, avatar::ARM), has(&s, "planks"), has(&s, "iron ingot")), (1, 3, 0), "it kept its things");
}

/// It flies at its own two speeds whatever is asked, and no farther than a robot station reaches, power or none; one with no station by
/// its pad is not taken up, and the last station gone it is let go.
#[test]
fn a_drone_flies_where_the_robots_do() {
    let (mut s, l, _, _, pad, station) = base();
    look(&mut s, &l);
    let (start, mid) = (s.clients[0].phys.pos, s.world.block_centre(station));
    let up = phys::up(&s.world, start);
    let mut seq = 0;
    let mut fly = |s: &mut Server, secs: usize, fly: f32| {
        for _ in 0..secs * TICK_HZ as usize {
            let n = (1.0 / (phys::DT * TICK_HZ as f64)).round() as usize;
            l.send(ToServer::steps(seq, vec![Input { jump: true, fly, ..Default::default() }; n]));
            seq += n as u32;
            s.tick();
        }
    };
    fly(&mut s, 1, 400.0);
    let rose = (s.clients[0].phys.pos - start).dot(up);
    assert!((avatar::FAST * 0.7..avatar::FAST * 1.2).contains(&rose), "{rose} m in a second");
    fly(&mut s, 6, 400.0);
    let end = s.clients[0].phys.pos;
    assert!((end.distance(mid) - REACH_M).abs() < 0.1, "{} m from the station", end.distance(mid));
    // (what a robot does not reach is not its to work on)
    assert!(s.avatar_reaches(0, station) && !s.avatar_reaches(0, s.world.block_at(mid + up * (REACH_M + 2.0))));
    // (nor is a blueprint laid out past it: a mast that reaches out of it goes up as far as they come)
    use engine::blueprint::{Blueprint, Cell, Order as Plan};
    let mast = Blueprint::of("Mast", (0..30).map(|z| Cell { at: [0, 0, z], block: BLOCKS.id("planks"), sets: None }).collect(), Vec::new());
    let foot = s.world.block_at(mid + up * (REACH_M - 10.0));
    l.send(ToServer::Plan(Plan::Hold(mast)));
    l.send(ToServer::Plan(Plan::Stamp { to: foot, turn: 0, flip: false, lift: 0, force: false }));
    wait(&mut s, 1.0);
    // (a layer is higher than 1 m up there on so small a world: what they reach is asked, not counted)
    let cells: Vec<Block> = (0..30).map(|z| Block { pos: foot.pos + glam::IVec3::new(0, 0, z), ..foot }).collect();
    let laid: Vec<bool> = cells.iter().map(|b| s.bots.plans.contains_key(&key(*b)) || s.world.block(*b) != AIR).collect();
    let near: Vec<bool> = cells.iter().map(|b| s.world.block_centre(*b).distance(mid) <= REACH_M).collect();
    assert_eq!(laid, near);
    assert!(laid[0] && !laid[29], "{laid:?}");
    put(&mut s, &[(station, "air")]);
    drain(&l);
    wait(&mut s, 1.5);
    let got = drain(&l);
    assert!(s.clients[0].avatar.is_none() && chats(&got).iter().any(|t| t.contains("No robots by")), "{:?}", chats(&got));
    assert_eq!(place(&s).what, engine::ship::What::Avatar { home: false, covered: false });
    let got = look(&mut s, &l);
    assert!(s.clients[0].avatar.is_none() && chats(&got).iter().any(|t| t.contains("No robots by")));
    // a new one elsewhere by the pad: it is called back over its pad, being out of that one's reach
    put(&mut s, &[(shifted(pad, 8, 0), "robot station")]);
    look(&mut s, &l);
    assert!(s.clients[0].phys.pos.distance(start) < 0.5, "{}", s.clients[0].phys.pos.distance(start));
}

/// The console dark, or no console and no relay: not taken up, or let go; over a relay it needs no console. The pad beside you needs neither.
#[test]
fn a_drone_needs_a_console_or_a_relay() {
    let (mut s, l, _, wheel, pad, _) = base();
    look(&mut s, &l);
    assert!(s.clients[0].avatar.is_some());
    put(&mut s, &[(wheel, "air")]);
    wait(&mut s, 2.0);
    assert!(s.clients[0].avatar.is_none() && chats(&drain(&l)).iter().any(|t| t.contains("is dark")));
    let got = look(&mut s, &l);
    assert!(s.clients[0].avatar.is_none() && chats(&got).iter().any(|t| t.contains("150 W")));
    let orbit = engine::orbit::Orbit::polar(&s.world, 1, s.world.block_centre(pad), 900.0, s.world.time);
    s.space.kept.sats.push(engine::orbit::Sat { id: 1, kind: engine::orbit::Does::Relay, orbit, up: 0.0, until: 1e12 });
    let got = look(&mut s, &l);
    assert!(told(&got).pop().flatten().is_some_and(|t| !t.console));
    s.space.kept.sats.clear();
    s.tick();
    assert!(s.clients[0].avatar.is_none());
    // beside its pad
    let beside = avatar::home(&s.world, pad) + phys::up(&s.world, s.world.block_centre(pad)) * 0.5;
    s.clients[0].phys.pos = beside;
    let mut changed = Vec::new();
    s.use_block(0, pad, &mut changed);
    wait(&mut s, 1.0);
    assert!(s.clients[0].avatar.is_some(), "{:?}", chats(&drain(&l)));
}

/// Leaving the game, or a save, while working through a drone: the player's things and place are the body's, the drone's are the
/// drone's, and both are there again.
#[test]
fn a_save_keeps_the_body_and_the_drone_apart() {
    let (mut s, l, _, _, pad, _) = base();
    give(&mut s, 5, "iron ingot", 7);
    let (feet, me) = (s.clients[0].phys.pos, s.clients[0].player.name.clone());
    look(&mut s, &l);
    give(&mut s, 1, "planks", 4);
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    let mine = |v: &[Saved]| {
        let p = v.iter().filter(|p| p.name == me).collect::<Vec<_>>();
        let drones = v.iter().filter(|p| p.name.starts_with('\u{1}')).collect::<Vec<_>>();
        assert_eq!((p.len(), drones.len()), (1, 1), "{:?}", v.iter().map(|p| &p.name).collect::<Vec<_>>());
        let n = |p: &Saved, i: &str| p.slots.iter().flatten().filter(|t| t.item == ITEMS.named(i).unwrap()).map(|t| t.n).sum::<u16>();
        assert!(DVec3::from_array(p[0].pos).distance(feet) < 1.0);
        assert_eq!((n(p[0], "iron ingot"), n(p[0], "planks"), n(drones[0], "planks"), n(drones[0], avatar::ARM)), (7, 0, 4, 1));
    };
    mine(&save.players);
    // read back: the pad is known, nobody flies the drone
    let back = Server::from_save(save, channel().1);
    assert_eq!((back.avatars.get(&key(pad)).copied(), place(&back).pilot.as_str()), (Some(None), ""));
    mine(&back.absent.values().cloned().collect::<Vec<_>>());
    // the player goes: the same
    drop(l);
    wait(&mut s, 1.0);
    assert!(s.clients.is_empty());
    mine(&s.absent.values().cloned().collect::<Vec<_>>());
    assert_eq!(s.avatars[&key(pad)], None);
}

/// The pad dug up: its pilot is back in their body, what the drone held lies there, but not its arm. The arm goes nowhere by hand.
#[test]
fn a_pad_taken_up_gives_back_what_its_drone_held() {
    let (mut s, l, _, _, pad, _) = base();
    look(&mut s, &l);
    give(&mut s, 1, "planks", 4);
    let (arm, iron) = (ITEMS.named(avatar::ARM).unwrap(), ITEMS.named("planks").unwrap());
    use items::Holder;
    for to in [(Holder::Ape, 9), (Holder::Ground, 0), (Holder::Ape, 1)] {
        l.send(ToServer::Items { seq: 3, from: (Holder::Ape, 0), to, n: 1 });
        s.tick();
        assert_eq!(s.clients[0].slots[0].map(|t| t.item), Some(arm), "{to:?}");
    }
    l.send(ToServer::Items { seq: 3, from: (Holder::Ape, 1), to: (Holder::Ape, 0), n: 4 });
    s.tick();
    assert_eq!((s.clients[0].slots[0].map(|t| t.item), s.clients[0].slots[1].map(|t| t.item)), (Some(arm), Some(iron)));
    drain(&l);
    put(&mut s, &[(pad, "air")]);
    assert!(s.clients[0].avatar.is_none() && s.avatars.is_empty() && !s.absent.keys().any(|k| k.starts_with('\u{1}')));
    assert!(chats(&drain(&l)).iter().any(|t| t.contains("pad is gone")));
    s.tick();
    assert_eq!((fallen(&s, iron), fallen(&s, arm)), (4, 0));
}

/// One drone has one pilot; a second is told, and takes it up once it is free.
#[test]
fn a_drone_has_one_pilot() {
    let (mut s, l, _, _, _, _) = base();
    look(&mut s, &l);
    let id = place(&s).id;
    let me = s.clients[0].player.id;
    let k = *s.avatars.keys().next().unwrap();
    l.send(ToServer::Drone(Order::Leave));
    wait(&mut s, 1.0);
    drain(&l);
    s.avatars.insert(k, Some(me + 1000));
    assert_eq!(place(&s).id, id);
    s.go_through(0, k);
    let said = chats(&drain(&l));
    assert!(said.iter().any(|t| t.contains("in use")), "{said:?}");
}

/// What else moves players leaves a drone be, and a drone moved all the same is put back over its pad; it works no farther than the
/// robots reach; and one asked for that cannot be had does not cost the one worked through.
#[test]
fn a_drone_is_not_taken_out_of_its_robots_reach() {
    let (mut s, l, _, _, pad, station) = base();
    look(&mut s, &l);
    let (home, up) = (avatar::home(&s.world, pad), phys::up(&s.world, s.world.block_centre(station)));
    // near the end of the reach: a block a little past it is refused (told now and then: not right after another ask)
    wait(&mut s, 2.5);
    let mid = s.world.block_centre(station);
    let at = mid + up * (REACH_M - 1.0);
    s.clients[0].phys.pos = at;
    s.clients[0].player.pos = at.to_array();
    give(&mut s, 1, "planks", 4);
    l.send(ToServer::Hand(1));
    let (past, short) = (s.world.block_at(mid + up * (REACH_M + 4.0)), s.world.block_at(mid + up * (REACH_M - 5.0)));
    for b in [past, short] {
        l.send(ToServer::Edit { seq: 5, shape: Shape::one(b), material: BLOCKS.id("planks"), put: None });
    }
    s.tick();
    assert_eq!((s.world.block(past), s.world.block(short)), (0, BLOCKS.id("planks")));
    assert!(chats(&drain(&l)).iter().any(|t| t.contains("Out of robot coverage")));
    // carried off
    s.clients[0].phys.pos = mid + up * 90.0;
    s.tick();
    assert!(s.clients[0].avatar.is_some() && s.clients[0].phys.pos.distance(home) < 0.5);
    // a second pad out of every station's reach: refused, and the first stays
    let far = s.world.block_at(mid + up * 70.0);
    s.avatars.insert(key(far), None);
    wait(&mut s, 2.5);
    drain(&l);
    s.go_through(0, key(far));
    let said = chats(&drain(&l));
    assert!(said.iter().any(|t| t.contains("No robots by")), "{said:?} {:?}", s.avatars);
    assert_eq!(s.clients[0].avatar.as_ref().map(|a| a.pad), Some(pad));
}

/// A passenger works through a drone while the ship flies on: the drone is not carried along, the body is, and the passenger is back in it
/// aboard, wherever the ship has got to; and a wreck throws the body clear, not the drone.
#[test]
fn a_passenger_works_while_the_ship_flies() {
    let (tx, rx) = channel();
    let mut s = Server::with_world(World::with_grid(256, 32, 1, None, None, 0.0, engine::world::GENERATION), 1, rx);
    let join = |s: &mut Server, name: &str| {
        let (c, sv) = local();
        tx.send(sv).unwrap();
        c.send(ToServer::hello(name.into()));
        wait(s, 0.2);
        c
    };
    let (ann, bob) = (join(&mut s, "ann"), join(&mut s, "bob"));
    let helm = super::ships::built(&mut s);
    let pad = moon(&s, 0.5);
    put(&mut s, &[(pad, avatar::PAD), (shifted(pad, 6, 0), "robot station")]);
    let orbit = engine::orbit::Orbit::polar(&s.world, 1, s.world.block_centre(pad), 900.0, s.world.time);
    s.space.kept.sats.push(engine::orbit::Sat { id: 1, kind: engine::orbit::Does::Relay, orbit, up: 0.0, until: 1e12 });
    wait(&mut s, 0.6);
    ann.send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1, "{:?}", chats(&drain(&ann)));
    ann.send(ToServer::Input(Input { jump: true, ..Default::default() }));
    wait(&mut s, 14.0);
    let b = s.clients.iter().position(|c| c.player.name == "bob").unwrap();
    let k = key(pad);
    drain(&bob);
    s.go_through(b, k);
    assert!(s.clients[b].avatar.is_some(), "{:?}", chats(&drain(&bob)));
    let home = avatar::home(&s.world, pad);
    let from = s.world.rigid.get(s.ships[0].body).unwrap().pos;
    wait(&mut s, 5.0);
    assert!(s.clients[b].phys.pos.distance(home) < 1.0, "the drone stays: {}", s.clients[b].phys.pos.distance(home));
    let ship = s.world.rigid.get(s.ships[0].body).unwrap().clone();
    assert!(ship.pos.distance(from) > 5.0 && s.ships[0].riders.contains_key("bob"), "{} m, {:?}", ship.pos.distance(from), s.ships[0].riders);
    assert!(ship.aboard(ship.to_local(s.body_at(b))), "seen aboard");
    s.drop_avatar(b, None);
    assert!(ship.aboard(ship.to_local(s.clients[b].phys.pos)), "back aboard: {:?}", ship.to_local(s.clients[b].phys.pos));
    // again, and the ship breaks
    wait(&mut s, 0.5);
    s.go_through(b, k);
    assert!(s.clients[b].avatar.is_some());
    let at = s.world.rigid.get(s.ships[0].body).unwrap().pos;
    s.wreck(0, 60.0, DVec3::ZERO, &mut Vec::new());
    assert!(s.clients[b].phys.pos.distance(home) < 1.0, "the drone is not thrown");
    s.drop_avatar(b, None);
    assert!(s.clients[b].phys.pos.distance(at) < 200.0, "{}", s.clients[b].phys.pos.distance(at));
}
