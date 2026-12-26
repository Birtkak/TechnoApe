//! [draft] Simple signals (`server::signals`): machines, belts, funnels and rockets told by an automatic switch when to run.
use super::power::machines_at;
use super::*;
use engine::items::CHEST_SLOTS;
use engine::orbit;
use engine::signal::{Ask, Signal, Told};
use glam::IVec3;

fn id(n: &str) -> u16 {
    ITEMS.named(n).unwrap()
}

fn chest(v: &[(&str, u16)]) -> Vec<Slot> {
    v.iter().map(|&(n, k)| Some(Stack::new(id(n), k))).chain(std::iter::repeat(None)).take(CHEST_SLOTS).collect()
}

fn has(s: &Server, b: Block, n: &str) -> u32 {
    s.chests.get(&key(b)).into_iter().flatten().flatten().filter(|t| t.item == id(n)).map(|t| t.n as u32).sum()
}

/// `put` stood and known to all that finds blocks by their edits.
fn stand(s: &mut Server, l: &Link<ToServer, ToClient>, put: &[(i32, i32, i32, &str)]) -> Vec<Block> {
    let b = machines_at(s, l, put);
    let edits: Vec<(Block, u16)> = b.iter().map(|&c| (c, s.world.block(c))).collect();
    s.note_chutes(&edits);
    b
}

/// The switch at `at` set by its page, from beside `near`.
fn ask(s: &mut Server, l: &Link<ToServer, ToClient>, near: Block, at: Block, a: Ask) {
    let c = s.world.block_centre(near);
    l.send(ToServer::Move { pos: (c + phys::up(&s.world, c) * 1.0).to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
    wait(s, 0.3);
    l.send(ToServer::Signal(at, a));
    wait(s, 0.2);
}

fn told(l: &Link<ToServer, ToClient>) -> (Option<Told>, Vec<(Block, bool)>, Vec<String>) {
    let (mut t, mut held, mut chat) = (None, Vec::new(), Vec::new());
    for m in drain(l) {
        match m {
            ToClient::Signal(x) => t = Some(x),
            ToClient::Held(v) => held.extend(v),
            ToClient::Chat(_) | ToClient::Notice(_) => chat.extend(m.told()),
            _ => {}
        }
    }
    (t, held, chat)
}

/// A line from a chest to a chest: the funnel or the belt a switch on the second is linked to stands still while that is full, though both keep their
/// wire, and goes again at half; the page tells what goes on.
#[test]
fn a_belt_and_a_funnel_stop_when_a_chest_is_full() {
    for linked in [1, 2, 3] {
        let (mut s, l) = server_with(1);
        let put = [(0, 0, 0, "chest"), (1, 0, 1, "funnel 2"), (2, 0, 0, "conveyor"), (3, 0, 1, "funnel in"), (4, 0, 0, "chest"), (5, 0, 0, "automatic switch 2"), (1, 0, 0, "conveyor"), (3, 0, 0, "conveyor"), (2, 1, 0, "electric flywheel")];
        let b = stand(&mut s, &l[0], &put);
        s.chests.insert(key(b[0]), chest(&[("log", 64), ("log", 64)]));
        ask(&mut s, &l[0], b[4], b[5], Ask::Count(id("dirt"), 1));
        ask(&mut s, &l[0], b[linked], b[5], Ask::Link(b[linked]));
        let (t, held, chat) = told(&l[0]);
        let t = t.expect("its page is told");
        assert!(t.at == b[5] && t.on == BLOCKS.id("chest") && t.runs && t.full == 0.0 && t.set.links == [b[linked].pos - b[5].pos] && held.is_empty() && chat.is_empty(), "{t:?} {chat:?}");
        wait(&mut s, 5.0);
        let went = has(&s, b[4], "log");
        assert!(went > 3, "it runs: {went}");
        s.chests.get_mut(&key(b[4])).unwrap()[12] = Some(Stack::new(id("dirt"), ITEMS.stack(id("dirt"))));
        // (what is past the stop still comes in)
        wait(&mut s, 8.0);
        let (t, held, _) = told(&l[0]);
        assert_eq!((t.map(|t| (t.runs, t.full)), held), (Some((false, 1.0)), vec![(b[linked], true)]));
        let was = has(&s, b[4], "log");
        wait(&mut s, 6.0);
        assert_eq!(has(&s, b[4], "log"), was, "{linked}: it stands still");
        s.chests.get_mut(&key(b[4])).unwrap()[12].as_mut().unwrap().n /= 2;
        wait(&mut s, 6.0);
        assert!(has(&s, b[4], "log") > was + 3, "{linked}: it goes again");
        assert_eq!(told(&l[0]).1, [(b[linked], false)]);
    }
}

/// A machine by wire, one by a shaft: stopped by a full chest neither works, draws nor counts as trouble; the lamp on the same wire burns on.
#[test]
fn a_machine_told_to_wait_draws_nothing_and_is_no_trouble() {
    let (mut s, l) = server_with(1);
    let put = [(0, 0, 0, "electric furnace"), (1, 0, 0, "electric flywheel"), (2, 0, 0, "electric lamp"), (0, 4, 0, "chest"), (1, 4, 0, "automatic switch 2"), (6, 0, 0, "electric flywheel"), (6, 1, 0, "electric motor"), (8, 1, 0, "crusher"), (7, 1, 0, "wooden shaft")];
    let b = stand(&mut s, &l[0], &put);
    let edits: Vec<(Block, u16)> = b.iter().map(|&c| (c, s.world.block(c))).collect();
    s.note_shafts(&edits);
    for k in [0, 7] {
        ask(&mut s, &l[0], b[k], b[4], Ask::Link(b[k]));
    }
    let load = |s: &mut Server| {
        s.furnaces.entry(key(b[0])).or_default().slots[engine::furnace::INS[0]] = Some(Stack::new(id("hematite rubble"), 30));
        s.furnaces.entry(key(b[7])).or_default().slots[engine::furnace::INS[0]] = Some(Stack::new(id("chalcopyrite rubble"), 30));
    };
    load(&mut s);
    wait(&mut s, 5.0);
    assert!(s.elec.share(key(b[0])) > 0.9 && s.shafts.drive(key(b[7])) > 0.0, "{} {}", s.elec.share(key(b[0])), s.shafts.drive(key(b[7])));
    s.chests.insert(key(b[3]), vec![Some(Stack::new(id("dirt"), 1)); CHEST_SLOTS]);
    wait(&mut s, 3.0);
    let ins = |s: &Server, k: usize| s.furnaces[&key(b[k])].slots[engine::furnace::INS[0]].map(|s| s.n);
    let was = (ins(&s, 0), ins(&s, 7));
    wait(&mut s, 5.0);
    assert_eq!((s.elec.share(key(b[0])), s.shafts.drive(key(b[7])), s.elec.share(key(b[6]))), (0.0, 0.0, 0.0), "the motor's line has no work");
    assert_eq!((ins(&s, 0), ins(&s, 7)), was);
    assert_eq!(s.world.block(b[2]), BLOCKS.id("electric lamp lit"));
    let why: Vec<_> = s.look_over(b[0].body).into_iter().filter(|w| w.0 == b[0] || w.0 == b[7]).map(|w| w.1).collect();
    assert_eq!(why, [crate::factory::Does::Waits(engine::factory::Why::Held, 0); 2]);
    // the other way round: they run while it is full, till nothing is left
    ask(&mut s, &l[0], b[4], b[4], Ask::Starts(true));
    load(&mut s);
    wait(&mut s, 4.0);
    assert!(s.elec.share(key(b[0])) > 0.9 && s.shafts.drive(key(b[7])) > 0.0);
    s.chests.get_mut(&key(b[3])).unwrap()[1..].fill(None);
    wait(&mut s, 3.0);
    assert!(s.elec.share(key(b[0])) > 0.9, "one is left");
    s.chests.remove(&key(b[3]));
    wait(&mut s, 3.0);
    assert_eq!(s.elec.share(key(b[0])), 0.0, "empty");
    // the switch dug: what it held runs
    s.world.set_block(b[4], AIR);
    load(&mut s);
    wait(&mut s, 4.0);
    assert!(s.elec.share(key(b[0])) > 0.9 && !s.chests.contains_key(&key(b[4])) && s.signals.held.is_empty());
    assert!(s.world.rigid.list.iter().all(|r| r.loose.as_ref().is_none_or(|l| l.stack.payload == 0)), "its settings are no things to lie there");
}

/// What cannot be linked is said, what is too far or not there does nothing; a second click lets go; an older switch's real stacks come back.
#[test]
fn a_link_is_refused_in_words_and_undone_by_a_second_click() {
    let (mut s, l) = server_with(1);
    let put = [(0, 0, 0, "chest"), (1, 0, 0, "automatic switch 2"), (2, 0, 0, "bloomery"), (2, 1, 0, "electric lamp"), (3, 0, 0, "conveyor")];
    let b = stand(&mut s, &l[0], &put);
    let mut old = vec![None; CHEST_SLOTS];
    old[0] = Some(Stack::new(id("iron plate"), 3));
    s.chests.insert(key(b[1]), old);
    wait(&mut s, 1.5);
    assert!(s.chests.contains_key(&key(b[1])), "an older setting stays");
    told(&l[0]);
    let mut say = |s: &mut Server, at: Block, a: Ask| {
        ask(s, &l[0], b[1], at, a);
        told(&l[0]).2.join("|")
    };
    let had = s.clients[0].slots.iter().flatten().filter(|x| x.item == id("iron plate")).map(|x| x.n).sum::<u16>();
    assert!(say(&mut s, b[1], Ask::Link(b[2])).contains("A fire cannot be stopped"));
    assert_eq!(Signal::read(&s.chests[&key(b[1])]).goods, [(id("iron plate"), 3)], "kept as a setting");
    assert_eq!(s.clients[0].slots.iter().flatten().filter(|x| x.item == id("iron plate")).map(|x| x.n).sum::<u16>(), had + 3, "and given back once");
    assert!(say(&mut s, b[1], Ask::Link(b[3])).contains("A switch cannot stop this"));
    assert_eq!(say(&mut s, b[1], Ask::Link(b[4])), "");
    assert_eq!(Signal::read(&s.chests[&key(b[1])]).links.len(), 1);
    assert_eq!(say(&mut s, b[1], Ask::Link(b[4])), "");
    say(&mut s, b[1], Ask::Count(id("iron plate"), 0));
    assert!(!s.chests.contains_key(&key(b[1])), "nothing set, nothing kept");
    // no switch, an item that is none, a machine out of reach
    say(&mut s, b[0], Ask::Link(b[4]));
    say(&mut s, b[1], Ask::Count(65_000, 1));
    say(&mut s, b[1], Ask::Link(Block { pos: b[4].pos + IVec3::X * 40, ..b[4] }));
    assert!(!s.chests.contains_key(&key(b[1])) && !s.chests.contains_key(&key(b[0])));
}

/// The settings are saved with the switch, and what it holds is held again after a load.
#[test]
fn a_saved_signal_still_holds() {
    let (mut s, l) = server_with(1);
    let put = [(0, 0, 0, "chest"), (1, 0, 0, "automatic switch 2"), (3, 0, 0, "conveyor"), (3, 1, 0, "electric flywheel")];
    let b = stand(&mut s, &l[0], &put);
    ask(&mut s, &l[0], b[2], b[1], Ask::Link(b[2]));
    ask(&mut s, &l[0], b[1], b[1], Ask::Count(id("log"), 2));
    s.chests.insert(key(b[0]), chest(&[("log", ITEMS.stack(id("log"))), ("log", ITEMS.stack(id("log")))]));
    wait(&mut s, 2.0);
    assert!(s.signals.held.contains(&key(b[2])));
    let mut t = Server::from_save(crate::save::Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    wait(&mut t, 2.0);
    assert!(t.signals.held.contains(&key(b[2])));
    assert_eq!(Signal::read(&t.chests[&key(b[1])]), Signal::read(&s.chests[&key(b[1])]));
    // (more stacks counted than the chest under it has slots, of things that don't stack)
    let mut set = Signal { starts: true, ..Signal::default() };
    assert!(ITEMS.stack(id("basket")) == 1 && set.count(id("basket"), 16) && set.count(id("hide pack"), 16) && set.link(IVec3::X));
    s.chests.insert(key(b[1]), set.slots());
    let t = Server::from_save(crate::save::Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(Signal::read(&t.chests[&key(b[1])]), set);
    assert!(t.world.rigid.list.iter().all(|r| r.loose.is_none()), "nothing lies there");
}

/// A switch on a launch gantry: the rocket stays past its five minutes until the cargo it counts is there, says what is missing, and leaves then by
/// itself; belts bring no more of each than is counted.
#[test]
fn a_rocket_leaves_when_its_cargo_is_complete() {
    let (mut s, l, b) = super::space::pad(&[]);
    let sw = Block { pos: b.pos + IVec3::X, ..b };
    s.world.set_block(sw, BLOCKS.id("automatic switch 2"));
    s.note_chutes(&[(sw, s.world.block(sw))]);
    // (a probe has landed on Luna: a pod finds its way)
    let luna = s.moon(0) as u16;
    let probe = Block { body: luna, pos: IVec3::new(5, 5, b.pos.z.min(60)), ..b };
    s.world.set_block(probe, BLOCKS.id("luna probe lander"));
    s.space.kept.probes.insert(luna, probe);
    ask(&mut s, &l[0], sw, sw, Ask::Count(id("steel plate"), 2));
    ask(&mut s, &l[0], sw, sw, Ask::Count(id("circuit"), 1));
    told(&l[0]);
    ask(&mut s, &l[0], sw, sw, Ask::Count(id("log"), 9));
    assert!(told(&l[0]).2.join("").contains("Too much for one supply pod"));
    // (its own parts are no cargo, and it cannot be told to wait by the switch that sends it off)
    ask(&mut s, &l[0], sw, sw, Ask::Count(id(orbit::FUEL), 1));
    assert!(told(&l[0]).2.join("").contains("That is no cargo"));
    ask(&mut s, &l[0], sw, sw, Ask::Link(b));
    assert!(told(&l[0]).2.join("").contains("Its rocket waits already"));
    let n = |x: &str| ITEMS.stack(id(x));
    for x in ["supply pod", "carrier rocket"] {
        s.fill(b, Stack::new(id(x), 1));
    }
    s.fill(b, Stack::new(id(orbit::FUEL), 64));
    assert_eq!(999 - s.fill(b, Stack::new(id("steel plate"), 999)), 2 * n("steel plate"), "no more than it counts");
    wait(&mut s, 20.0);
    for _ in 0..400 {
        s.gantry(key(b));
    }
    assert!(s.space.kept.flights.is_empty(), "it waits");
    let crate::space::Ready::Lacks(_, why) = s.ready(b) else { panic!("ready") };
    assert_eq!(why, [format!("The rest of its cargo: circuit 0 of {}", n("circuit"))]);
    s.fill(b, Stack::new(id("circuit"), n("circuit")));
    wait(&mut s, 14.0);
    assert_eq!(s.space.kept.flights.len(), 1, "it left");
    // a switch elsewhere, linked, keeps the next one there
    s.signals.held.insert(key(b));
    assert_eq!(s.signal_lack(b, orbit::Does::Survey).as_deref(), Some("A switch holds its rockets back"));
}

/// The chest a full switch watched dug: what it held goes again, and its links can still be undone. Counts of things that don't stack are kept.
#[test]
fn a_switch_on_nothing_holds_nothing() {
    let (mut s, l) = server_with(1);
    let b = stand(&mut s, &l[0], &[(0, 0, 0, "chest"), (1, 0, 0, "automatic switch 2"), (3, 0, 0, "conveyor")]);
    s.chests.insert(key(b[0]), vec![Some(Stack::new(id("dirt"), 1)); CHEST_SLOTS]);
    ask(&mut s, &l[0], b[1], b[1], Ask::Link(b[2]));
    wait(&mut s, 2.0);
    assert!(s.told_to_wait(key(b[2])));
    s.chests.remove(&key(b[0]));
    s.world.set_block(b[0], AIR);
    wait(&mut s, 2.0);
    assert!(!s.told_to_wait(key(b[2])));
    ask(&mut s, &l[0], b[1], b[1], Ask::Unlink);
    assert!(s.signal_at(b[1]).links.is_empty());
}

/// What 200 switches with every link cost: `cargo test -p server --profile play signals_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn signals_cost() {
    let (mut s, l) = server_with(1);
    let mut put = Vec::new();
    for k in 0..200 {
        let (x, y) = (k % 20 * 3 - 30, k / 20 * 3 - 15);
        put.extend([(x, y, 0, "chest"), (x + 1, y, 0, "automatic switch 2")]);
    }
    let b = stand(&mut s, &l[0], &put);
    for (k, two) in b.chunks(2).enumerate() {
        let mut set = Signal::default();
        (0..engine::signal::LINKS as i32).for_each(|j| assert!(set.link(IVec3::new(j - 40, k as i32 % 50, 20))));
        s.chests.insert(key(two[1]), set.slots());
    }
    let time = |s: &mut Server| {
        while !s.tick.is_multiple_of(TICK_HZ as u64) {
            s.tick += 1;
        }
        let (t, mut changed) = (std::time::Instant::now(), Vec::new());
        s.auto_switches(&mut changed);
        (t.elapsed().as_secs_f64() * 1e3, changed.len())
    };
    println!("all run {:.3} ms ({} turned)", time(&mut s).0, time(&mut s).1);
    b.chunks(2).for_each(|two| drop(s.chests.insert(key(two[0]), vec![Some(Stack::new(id("dirt"), 1)); CHEST_SLOTS])));
    let turned = time(&mut s);
    println!("all turned over at once {:.3} ms ({} turned), after that {:.3} ms, {} held", turned.0, turned.1, time(&mut s).0, s.signals.held.len());
    assert_eq!(turned.1, 200);
    let (t, k) = (std::time::Instant::now(), key(b[0]));
    let n = (0..1_000_000u32).filter(|_| s.told_to_wait(std::hint::black_box(k))).count();
    println!("a machine's question {:.1} ns ({n})", t.elapsed().as_secs_f64() * 1e3);
}
