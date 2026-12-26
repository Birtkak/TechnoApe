//! Ships on a cargo run ([draft], `server::cargo`): with nobody aboard they carry goods from pad to pad.
use super::ships::{by_station, chat, run};
use super::*;
use engine::ship;
use glam::{DQuat, IVec3};

/// Runs `s` till `done`, at most `most` seconds; the seconds that took.
fn until(s: &mut Server, most: f64, what: &str, mut done: impl FnMut(&Server) -> bool) -> f64 {
    let mut t = 0.0;
    while !done(s) {
        assert!(t < most, "{what}: not after {t} s; {}", state(s));
        run(s, 0.5);
        t += 0.5;
    }
    t
}

fn state(s: &Server) -> String {
    let standing: Vec<_> = s.runs.iter().map(|(k, r)| (k.0, r.run.on, r.says.clone())).collect();
    let flying: Vec<_> = s.ships.iter().map(|k| (k.to, k.landing, k.cross.is_some(), k.flight.fuel, k.goes.is_some(), k.flight.v.length(), s.world.rigid.get(k.body).map(|b| s.world.altitude(b.pos)))).collect();
    format!("standing {standing:?}, flying {flying:?}")
}

fn helms(s: &Server) -> Vec<Block> {
    s.snapshot().edits.iter().filter(|e| ship::is_helm(e.1)).map(|e| e.0).collect()
}

/// The cells of the ship round `helm`, each as it stands.
fn hull(s: &Server, helm: Block) -> Vec<(Block, u16)> {
    s.hull(helm).unwrap().iter().map(|o| Block { pos: helm.pos + *o, ..helm }).map(|b| (b, s.world.block(b))).collect()
}

/// The player at the helm at `at`, sitting in it.
fn sits(s: &mut Server, l: &Link<ToServer, ToClient>, at: Block) {
    let up = phys::up(&s.world, s.world.block_centre(at));
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: at.pos - IVec3::X, ..at }) - up * 0.49;
    run(s, 0.6);
    chat(l);
    l.send(ToServer::Use(at));
    s.tick();
    assert!(s.ships.iter().any(|k| k.pilot.is_some()), "{:?}", chat(l));
}

/// Out of the seat and 40 m over `pad`, with the ship left as blocks.
fn goes_off(s: &mut Server, pad: Block) {
    let to = s.world.block_centre(pad) + phys::up(&s.world, s.world.block_centre(pad)) * 40.0;
    for k in 0..s.ships.len() {
        s.ships[k].pilot = None;
    }
    s.clients[0].seat = None;
    s.clients[0].rides = false;
    s.clients[0].phys.pos = to;
}

/// Launch pads under the ship round `helm` and one row beside it, and `what` against the edge of them, in order along it.
fn pads(s: &mut Server, helm: Block, what: &[&str]) -> Vec<Block> {
    let steps = s.joined(helm, true).unwrap();
    let low = steps.iter().map(|o| o.z).min().unwrap();
    let (x0, x1) = (steps.iter().map(|o| o.x).min().unwrap(), steps.iter().map(|o| o.x).max().unwrap());
    let (y0, y1) = (steps.iter().map(|o| o.y).min().unwrap(), steps.iter().map(|o| o.y).max().unwrap());
    let b = |x: i32, y: i32, z: i32| Block { pos: helm.pos + IVec3::new(x, y, z), ..helm };
    let mut edits = Vec::new();
    for x in x0 - 1..=x1 + 1 {
        for y in y0 - 1..=y1 + 1 {
            edits.push((b(x, y, low - 1), BLOCKS.id("launch pad")));
        }
    }
    edits.iter().for_each(|(b, m)| s.world.set_block(*b, *m));
    // (the ship's own pad may be wider than these)
    let over = s.pad_from(edits[0].0);
    let far = over.iter().map(|c| c.0).max().unwrap();
    let side: Vec<i32> = over.iter().filter(|c| c.0 == far).map(|c| c.1).collect();
    let at: Vec<Block> = (0..what.len()).map(|k| Block { pos: IVec3::new(far + 1, side[2 * k], edits[0].0.pos.z), ..helm }).collect();
    edits.extend(at.iter().zip(what).map(|(b, n)| (*b, BLOCKS.id(n))));
    edits.iter().for_each(|(b, m)| s.world.set_block(*b, *m));
    s.note_loaders(&edits);
    s.note_chutes(&edits);
    at
}

fn put_in(s: &mut Server, b: Block, name: &str, stacks: usize) -> u32 {
    let item = ITEMS.named(name).unwrap();
    let slots = s.chests.entry(key(b)).or_insert_with(|| vec![None; items::CHEST_SLOTS]);
    slots.iter_mut().filter(|s| s.is_none()).take(stacks).for_each(|s| *s = Some(Stack::new(item, ITEMS.stack(item))));
    stacks as u32 * ITEMS.stack(item) as u32
}

fn held(s: &Server, b: Block, name: &str) -> u32 {
    s.chests.get(&key(b)).into_iter().flatten().flatten().filter(|t| ITEMS.name(t.item) == name).map(|t| t.n as u32).sum()
}

/// Everything of `name` in chests, standing or aboard.
fn all(s: &Server, name: &str) -> u32 {
    let aboard = s.ships.iter().flat_map(|k| k.cargo().flatten().flatten());
    s.chests.values().flatten().flatten().chain(aboard).filter(|t| ITEMS.name(t.item) == name).map(|t| t.n as u32).sum()
}

fn full(s: &mut Server) {
    let tanks: Vec<(PileKey, f64)> = s.snapshot().edits.iter().filter_map(|e| ship::SHIPS.of(e.1).filter(|p| p.fuel > 0.0).map(|p| (key(e.0), p.fuel))).collect();
    s.tanks.extend(tanks);
}

/// Level dry ground some `far` m from `from`.
fn level(s: &Server, from: DVec3, far: f64) -> DVec3 {
    let (c, r) = (s.world.bodies[0].centre, s.world.bodies[0].radius);
    let d = (from - c).normalize();
    (0..6000)
        .map(|k| (DQuat::from_axis_angle(d, k as f64 * 0.7) * DQuat::from_axis_angle(d.any_orthonormal_vector(), (far + k as f64 * 0.2) / r) * d).normalize())
        .find(|p| {
            let e = p.any_orthonormal_vector();
            let h = |x: f64, y: f64| s.world.bodies[0].height((*p * r + e * x + p.cross(e) * y).normalize());
            let all: Vec<f64> = (-3..=3).flat_map(|x| (-3..=3).map(move |y| (x, y))).map(|(x, y)| h(3.0 * x as f64, 3.0 * y as f64)).collect();
            all.iter().all(|a| (a - all[0]).abs() < 0.8) && s.world.fluid_surface(c + *p * (r + all[0] + 0.5)).is_none()
        })
        .expect("level ground")
}

/// A ship flown once from pad to pad, its run on and its pilot gone: where its helm stood on the first and stands on the second.
fn taught(s: &mut Server, l: &Link<ToServer, ToClient>, helm: Block, to: impl Fn(&mut Server)) -> (Block, Block) {
    sits(s, l, helm);
    s.match_speed(0);
    assert!(chat(l).iter().any(|t| t.contains("No cargo run yet")));
    to(s);
    until(s, 30.0, "off", |s| s.ships.first().is_some_and(|k| k.flew));
    until(s, 900.0, "down", |s| s.ships.is_empty());
    run(s, 1.0);
    let b = helms(s)[0];
    (helm, b)
}

/// Switched on at its second pad, the ship empties there and flies back alone, stands on the very cells it left from, fills, and comes again: nothing is
/// lost on the way, nobody is told of each trip, and it goes on from a save.
#[test]
fn a_ship_carries_cargo_between_two_pads_by_itself() {
    let (mut s, l, a, _) = by_station("ship");
    s.clients[0].creative = true;
    let was = hull(&s, a);
    let place = level(&s, s.world.block_centre(a), 500.0);
    let here = pads(&mut s, a, &["cargo loader", "fuel loader"]);
    let (a, b) = taught(&mut s, &l, a, |s| s.bound_at(0, 0, place));
    let there = pads(&mut s, b, &["cargo unloader", "fuel loader"]);
    let stood = hull(&s, b);
    let sent = put_in(&mut s, here[0], "iron plate", 8);
    for b in [there[1], here[1]] {
        put_in(&mut s, b, "propellant canister", 12);
    }
    sits(&mut s, &l, b);
    assert_eq!(s.ships[0].run.ends.iter().map(|e| e.0).collect::<Vec<_>>(), [a, b]);
    s.match_speed(0);
    assert!(s.ships[0].run.on, "{:?}", chat(&l));
    goes_off(&mut s, b);
    s.clients[0].creative = true;
    until(&mut s, 5.0, "blocks again", |s| s.ships.is_empty());
    s.clients[0].spectator = true;
    full(&mut s);
    s.clients[0].phys.pos += DVec3::X * 60.0;
    chat(&l);
    let t = until(&mut s, 60.0, "leaves the second pad", |s| s.ships.first().is_some_and(|k| k.flew));
    // (it goes all day: its engines light, and nobody gets a count or a line on the screen)
    let told: Vec<_> = drain(&l).into_iter().filter(|m| matches!(m, ToClient::LiftOff(_)) || m.told().is_some()).collect();
    assert!(matches!(told[..], [ToClient::LiftOff(engine::liftoff::Told::Lit { .. })]), "{told:?}");
    println!("off after {t} s, {}", state(&s));
    let t = until(&mut s, 400.0, "lands on the first", |s| s.ships.is_empty());
    println!("there after {t} s");
    assert_eq!(hull(&s, a), was, "the same cells");
    until(&mut s, 90.0, "is loaded", |s| held(s, here[0], "iron plate") == 0);
    println!("{}", state(&s));
    until(&mut s, 90.0, "leaves again", |s| s.ships.first().is_some_and(|k| k.flew));
    run(&mut s, 20.0);
    assert_eq!(all(&s, "iron plate"), sent);
    // (a save on the way)
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert!(save.runs == s.runs_file() && save.runs.flying.len() == 1);
    let mut s = Server::from_save(save, channel().1);
    until(&mut s, 400.0, "lands on the second", |s| s.ships.is_empty());
    assert_eq!(hull(&s, b), stood, "the same cells there too");
    until(&mut s, 60.0, "is emptied", |s| held(s, there[0], "iron plate") == sent);
    until(&mut s, 60.0, "goes for more", |s| s.ships.first().is_some_and(|k| k.flew));
    let told = chat(&l);
    assert!(!told.iter().any(|t| t.contains("left")), "{told:?}");
}

/// The ship at its second pad `b`, its run on and its pilot away, with what stands beside both pads.
fn sent(ground: &[&str]) -> (Server, Link<ToServer, ToClient>, (Block, Vec<Block>), (Block, Vec<Block>)) {
    let (mut s, l, a, _) = by_station("ship");
    s.clients[0].creative = true;
    let place = level(&s, s.world.block_centre(a), 500.0);
    let here = pads(&mut s, a, &["cargo loader", "fuel loader"]);
    let (a, b) = taught(&mut s, &l, a, |s| s.bound_at(0, 0, place));
    let there = pads(&mut s, b, ground);
    sits(&mut s, &l, b);
    s.match_speed(0);
    goes_off(&mut s, b);
    until(&mut s, 5.0, "blocks again", |s| s.ships.is_empty());
    s.clients[0].spectator = true;
    full(&mut s);
    chat(&l);
    (s, l, (a, here), (b, there))
}

/// What keeps a ship on its pad is said in the loaders' windows, and told once when it lasts; mended, it leaves.
#[test]
fn what_keeps_a_cargo_ship_is_said() {
    let (mut s, l, (a, _), (b, there)) = sent(&["fuel loader", "chest", "chest"]);
    let says = |s: &Server| s.runs[&key(b)].says.clone();
    run(&mut s, 3.0);
    assert_eq!(says(&s), "Put a cargo loader or unloader beside its pad");
    // an unloader with no room, and iron aboard
    s.world.set_block(there[1], BLOCKS.id("cargo unloader"));
    put_in(&mut s, there[1], "stone", items::CHEST_SLOTS);
    let hold = hull(&s, b).into_iter().find(|c| engine::belt::stores(c.1)).expect("a chest aboard").0;
    put_in(&mut s, hold, "iron plate", 1);
    run(&mut s, 12.0);
    assert_eq!(says(&s), "The cargo unloader is full");
    assert_eq!(s.cargo_line(there[1]), "Ship to the other pad: The cargo unloader is full");
    assert_eq!(chat(&l).iter().filter(|t| t.contains("Cargo ship waits")).count(), 0);
    run(&mut s, 120.0);
    let told = chat(&l);
    assert_eq!(told.iter().filter(|t| t.contains("Cargo ship waits on Terra")).count(), 1, "{told:?}");
    // a wall built on its other pad, and somebody inside
    let wall = a;
    s.world.set_block(wall, BLOCKS.id("stone"));
    s.chests.insert(key(there[1]), vec![None; items::CHEST_SLOTS]);
    run(&mut s, 5.0);
    assert_eq!(says(&s), "Something stands on its pad: the other pad");
    s.world.set_block(wall, engine::blocks::AIR);
    let up = phys::up(&s.world, s.world.block_centre(b));
    let out = s.clients[0].phys.pos;
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: b.pos - IVec3::X, ..b }) - up * 0.49;
    s.clients[0].spectator = false;
    run(&mut s, 15.0);
    assert!(s.ships.is_empty() && says(&s) == "Someone is still in the ship", "{}", state(&s));
    s.clients[0].spectator = true;
    s.clients[0].phys.pos = out;
    // a lamp hung over it
    let over = Block { pos: b.pos + IVec3::new(0, 0, 40), ..b };
    s.world.set_block(over, BLOCKS.id("stone"));
    run(&mut s, 12.0);
    assert!(s.ships.is_empty() && says(&s).starts_with("Something is in its way"), "{}", state(&s));
    s.world.set_block(over, engine::blocks::AIR);
    // who climbs aboard in the count stops it, and is not flown off
    until(&mut s, 15.0, "counts", |s| !s.ships.is_empty());
    s.clients[0].phys.pos = s.world.block_centre(Block { pos: b.pos - IVec3::X, ..b }) - up * 0.49;
    s.clients[0].spectator = false;
    until(&mut s, 5.0, "blocks once more", |s| s.ships.is_empty());
    assert!(says(&s).starts_with("Crew: someone is in the ship"), "{}", state(&s));
    s.clients[0].spectator = true;
    s.clients[0].phys.pos = out;
    until(&mut s, 25.0, "goes at last", |s| s.ships.first().is_some_and(|k| k.flew));
    assert_eq!(s.cargo_line(there[1]), "Its ship is away");
    // brought down elsewhere it is no more on its run, and that is told
    chat(&l);
    until(&mut s, 60.0, "on its way", |s| s.ships[0].cross.is_some_and(|c| c.gone > 5.0));
    s.ships[0].cross = None;
    (s.ships[0].to, s.ships[0].aim, s.ships[0].landing) = (None, None, true);
    until(&mut s, 600.0, "down", |s| s.ships.is_empty());
    let told = chat(&l);
    assert!(told.iter().any(|t| t.contains("Cargo run off: Terra")) && s.runs.values().all(|r| !r.run.on), "{told:?}");
}

/// From Terra to Luna and back with nobody aboard, filled at both ends: the ground there is known, the way by orbits is flown, and it lands on its cells.
#[test]
fn a_cargo_ship_plies_between_worlds() {
    let (mut s, l, a, _) = by_station("ship");
    s.clients[0].creative = true;
    let was = hull(&s, a);
    let here = pads(&mut s, a, &["cargo unloader", "fuel loader"]);
    let luna = s.world.rows.iter().position(|r| r.name == "Luna").unwrap() as u16;
    let (a, b) = taught(&mut s, &l, a, |s| s.bound(0, Some(luna)));
    assert_eq!(b.body, luna);
    // (a probe made the map of Luna, as in survival)
    s.space.kept.probe = Some(Block { pos: b.pos + IVec3::new(60, 0, 0), ..b });
    let there = pads(&mut s, b, &["cargo loader", "fuel loader"]);
    let stood = hull(&s, b);
    let sent = put_in(&mut s, there[0], "iron plate", 30.min(items::CHEST_SLOTS));
    put_in(&mut s, there[1], "propellant canister", 12);
    put_in(&mut s, here[1], "propellant canister", 12);
    sits(&mut s, &l, b);
    s.match_speed(0);
    goes_off(&mut s, b);
    s.clients[0].spectator = true;
    until(&mut s, 5.0, "blocks again", |s| s.ships.is_empty());
    full(&mut s);
    chat(&l);
    until(&mut s, 200.0, "leaves Luna", |s| s.ships.first().is_some_and(|k| k.flew));
    let t = until(&mut s, 900.0, "is on Terra", |s| s.ships.is_empty());
    println!("home after {t} s, {}", state(&s));
    assert_eq!(hull(&s, a), was);
    until(&mut s, 200.0, "goes back", |s| s.ships.first().is_some_and(|k| k.flew));
    let t = until(&mut s, 900.0, "is on Luna", |s| s.ships.is_empty());
    println!("there after {t} s, {}", state(&s));
    assert_eq!(hull(&s, b), stood);
    assert_eq!(all(&s, "iron plate"), sent);
    assert!(held(&s, here[0], "iron plate") > 0);
    println!("{:?}", chat(&l));
}

/// What forty ships on their runs cost the server while they stand and wait, and as one leaves: `cargo test -p server --lib cost_of_cargo_runs -- --ignored --nocapture`.
#[test]
#[ignore]
fn cost_of_cargo_runs() {
    let (mut s, _l, (a, _), (b, _)) = sent(&["cargo loader", "cargo unloader"]);
    let ship = hull(&s, b);
    let pad: Vec<(Block, u16)> = {
        let low = s.pad_under(b, IVec3::ZERO).or_else(|| s.pad_under(b, IVec3::X)).unwrap();
        s.pad_from(low).iter().map(|c| Block { pos: IVec3::new(c.0, c.1, low.pos.z), ..low }).flat_map(|b| [b, Block { pos: b.pos + IVec3::X, ..b }]).map(|b| (b, s.world.block(b))).filter(|c| c.1 != engine::blocks::AIR).collect()
    };
    let mut runs = s.runs_file();
    let run_of = s.runs[&key(b)].run.clone();
    for k in 1..40 {
        let up = |c: Block| Block { pos: c.pos + IVec3::new(40 * (k % 8), 40 * (k / 8), 60), ..c };
        let edits: Vec<(Block, u16)> = ship.iter().chain(&pad).map(|c| (up(c.0), c.1)).collect();
        edits.iter().for_each(|(b, m)| s.world.set_block(*b, *m));
        s.note_loaders(&edits);
        let ends = vec![run_of.ends[0], (up(b), run_of.ends[1].1)];
        runs.standing.push((up(b), crate::cargo::Run { ends, on: true, emptied: true }));
    }
    s.load_runs(&runs);
    full(&mut s);
    // (nothing to fly on yet: they wait with something aboard and an empty loader)
    let mut most = 0.0f64;
    let all = std::time::Instant::now();
    for _ in 0..20 * 30 {
        s.tick += 1;
        let t = std::time::Instant::now();
        s.cargo_runs(&mut Vec::new());
        most = most.max(t.elapsed().as_secs_f64() * 1e3);
    }
    println!("{} ships of {} blocks wait: {:.3} ms a tick, {most:.2} at most; {}", s.runs.len(), ship.len(), all.elapsed().as_secs_f64() * 1e3 / 600.0, s.runs[&key(b)].says);
    // one off
    s.runs.retain(|k, _| *k == key(b));
    let hold = ship.iter().find(|c| engine::belt::stores(c.1)).unwrap().0;
    s.chests.insert(key(hold), vec![None; items::CHEST_SLOTS]);
    put_in(&mut s, hold, "iron plate", 1);
    s.runs.get_mut(&key(b)).unwrap().run.ends[0].0 = a;
    let mut most = (0.0f64, false);
    for _ in 0..20 * 90 {
        let had = s.ships.len();
        s.tick += 1;
        let t = std::time::Instant::now();
        s.cargo_runs(&mut Vec::new());
        let ms = t.elapsed().as_secs_f64() * 1e3;
        if s.ships.len() > had || ms > most.0 {
            most = (ms, s.ships.len() > had);
        }
        if most.1 {
            break;
        }
    }
    println!("one leaves: {:.2} ms ({})", most.0, most.1);
}

/// At a pad where it is emptied and filled, a restart or a pilot who sits down for a moment does not have it emptied again of what it is to take; a
/// request chest's samples are no cargo; and a pilot who takes the ship elsewhere has it land as any other.
#[test]
fn a_cargo_ship_keeps_what_it_is_to_take() {
    let (mut s, l, _, (b, there)) = sent(&["cargo unloader", "cargo loader"]);
    let hold = hull(&s, b).into_iter().find(|c| engine::belt::stores(c.1)).expect("a chest aboard").0;
    s.world.set_block(hold, BLOCKS.id("request chest"));
    let mut slots = vec![None; items::CHEST_SLOTS];
    slots[0] = Some(Stack::new(ITEMS.named("stone").unwrap(), 1));
    s.chests.insert(key(hold), slots);
    run(&mut s, 12.0);
    assert_eq!(s.runs[&key(b)].says, "Waiting for more cargo");
    put_in(&mut s, there[1], "iron plate", 2);
    until(&mut s, 5.0, "loaded", |s| held(s, there[1], "iron plate") == 0);
    let has = held(&s, hold, "iron plate");
    let mut s2 = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    run(&mut s2, 5.0);
    assert_eq!((held(&s2, there[0], "iron plate"), held(&s2, hold, "iron plate")), (0, has));
    s.clients[0].spectator = false;
    sits(&mut s, &l, b);
    let line = s.run_check(&s.ships[0]).unwrap();
    assert_eq!(line.say, "stop the cargo run");
    goes_off(&mut s, b);
    s.clients[0].spectator = true;
    until(&mut s, 5.0, "blocks", |s| s.ships.is_empty());
    run(&mut s, 5.0);
    assert_eq!((held(&s, there[0], "iron plate"), held(&s, hold, "iron plate")), (0, has));
    // off by itself, and taken over
    until(&mut s, 90.0, "leaves", |s| s.ships.first().is_some_and(|k| k.flew));
    s.clients[0].spectator = false;
    let id = s.clients[0].player.id;
    (s.ships[0].pilot, s.clients[0].rides) = (Some(id), true);
    s.tick();
    assert!(s.ships[0].goes.is_some(), "only sat down in: it goes on");
    s.ships[0].aim = Some((0, DVec3::Z));
    s.tick();
    assert!(s.ships[0].goes.is_none());
}

/// A world to look at in the game: a ship about to leave its second pad by itself, a player beside it. `SAVE_TO=/tmp/x.sav cargo test -p server --lib
/// a_cargo_run_to_look_at -- --ignored`, then `run=play save=/tmp/x.sav`.
#[test]
#[ignore]
fn a_cargo_run_to_look_at() {
    let Ok(to) = std::env::var("SAVE_TO") else { return };
    let (mut s, l, (_, here), (b, there)) = sent(&["cargo unloader", "fuel loader", "cargo loader"]);
    for (b, name, n) in [(there[2], "iron plate", 20), (here[0], "steel ingot", 20), (there[1], "propellant canister", 12), (here[1], "propellant canister", 12)] {
        if std::env::var("EMPTY").is_err() || name.contains("canister") {
            put_in(&mut s, b, name, n);
        }
    }
    if std::env::var("SEATED").is_ok() {
        s.clients[0].spectator = false;
        sits(&mut s, &l, b);
        s.match_speed(0);
    }
    s.clients[0].spectator = false;
    // (over the pad's near side, looking at the ship, and two more loaders on that side)
    let (at, up) = (s.world.block_centre(b), phys::up(&s.world, s.world.block_centre(b)));
    let from = at - DQuat::from_axis_angle(up, 0.8) * (DVec3::Y - up * up.y).normalize() * 15.0 + up * 1.5;
    let look = phys::tangent(at - from, up, DVec3::X);
    let z = there[0].pos.z;
    let pad = s.pad_from(Block { pos: there[1].pos - IVec3::X, ..b });
    let beside = pad.iter().flat_map(|c| [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|d| (c.0 + d.0, c.1 + d.1))).filter(|c| !pad.contains(c));
    let mut beside: Vec<Block> = beside.map(|c| Block { pos: IVec3::new(c.0, c.1, z), ..b }).collect();
    beside.sort_by(|a, b| s.world.block_centre(*a).distance(from).total_cmp(&s.world.block_centre(*b).distance(from)));
    beside.dedup();
    let more = [(beside[0], BLOCKS.id("cargo loader")), (beside[2], BLOCKS.id("cargo unloader"))];
    more.iter().for_each(|(b, m)| s.world.set_block(*b, *m));
    s.note_loaders(&more);
    let c = &mut s.clients[0];
    (c.phys.pos, c.phys.fwd) = (from, look);
    // (the game's own player, as it calls itself without a name)
    (c.player.name, c.player.pos, c.player.fwd) = ("player".into(), from.to_array(), look.as_vec3().to_array());
    std::fs::write(to, s.snapshot().to_bytes()).unwrap();
}
