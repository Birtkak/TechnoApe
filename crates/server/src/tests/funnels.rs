//! ADR 0613 Funnels: what a chest gives to a belt and takes from one goes by them alone (`server::chutes`, `engine::belt::Funnel`).
use super::machines::wired;
use super::*;
use glam::IVec3;

/// The belts among `cells` that start or end at a chest get their funnels, as those of an old save do.
pub(super) fn fit(s: &mut Server, cells: &[Block]) {
    let edits: Vec<(Block, u16)> = cells.iter().map(|&b| (b, s.world.block(b))).collect();
    s.find_old_ends(&edits);
}

/// `put` in the air over land, wired from a wheel at `wheel`; the way to a cell of it.
fn stand(s: &mut Server, wheel: (i32, i32, i32), put: &[(i32, i32, i32, &str)]) -> impl Fn(i32, i32, i32) -> Block + use<> {
    let (_, air) = on_land(s);
    let at = move |i: i32, j: i32, z: i32| Block { pos: air.pos + IVec3::new(i, j, 6 + z), ..air };
    let edits: Vec<(Block, u16)> = put.iter().map(|&(i, j, z, n)| (at(i, j, z), BLOCKS.id(n))).collect();
    edits.iter().for_each(|&(b, m)| s.world.set_block(b, m));
    s.note_chutes(&edits);
    wired(s, at(wheel.0, wheel.1, wheel.2), &edits);
    at
}

fn fill(s: &mut Server, b: Block, v: &[(&str, u16)]) {
    let slots = v.iter().map(|(n, k)| Some(Stack::new(ITEMS.named(n).unwrap(), *k))).chain(std::iter::repeat(None)).take(items::CHEST_SLOTS).collect();
    s.chests.insert(key(b), slots);
}

fn has(s: &Server, b: Block, n: &str) -> u32 {
    let id = ITEMS.named(n).unwrap();
    s.chests.get(&key(b)).into_iter().flatten().flatten().filter(|t| t.item == id).map(|t| t.n as u32).sum()
}

const LINE: [(i32, i32, i32, &str); 5] = [(0, 0, 0, "chest"), (1, 0, 0, "conveyor"), (2, 0, 0, "conveyor"), (3, 0, 0, "conveyor"), (4, 0, 0, "chest")];

/// A chest behind a belt and one before it pass nothing by themselves; with a funnel over the belt's start and one over its end all goes over. The
/// place button turns one round: then nothing more leaves.
#[test]
fn a_chest_and_a_belt_need_a_funnel() {
    let (mut s, l) = server_with(1);
    let at = stand(&mut s, (2, 1, 0), &LINE);
    fill(&mut s, at(0, 0, 0), &[("log", 30)]);
    wait(&mut s, 6.0);
    assert_eq!((has(&s, at(0, 0, 0), "log"), s.world.belts.stacks().count()), (30, 0), "the belt takes nothing by itself");
    s.world.belts.put(at(1, 0, 0), 0, engine::belt::Item::new(Stack::new(ITEMS.named("planks").unwrap(), 1), 0.0, 0));
    wait(&mut s, 6.0);
    assert_eq!((has(&s, at(4, 0, 0), "planks"), s.world.belts.stacks().count()), (0, 1), "nor gives");
    // (turn 0's back is towards +i, turn 2's towards -i)
    let funnels = [(at(1, 0, 1), BLOCKS.id("funnel 2")), (at(3, 0, 1), BLOCKS.id("funnel in"))];
    funnels.iter().for_each(|&(b, m)| s.world.set_block(b, m));
    s.note_chutes(&funnels);
    wait(&mut s, 12.0);
    assert_eq!((has(&s, at(0, 0, 0), "log"), has(&s, at(4, 0, 0), "log"), has(&s, at(4, 0, 0), "planks")), (0, 30, 1));
    // turned round, both
    s.clients[0].phys.pos = s.world.block_centre(at(2, -1, 1));
    fill(&mut s, at(0, 0, 0), &[("log", 30)]);
    l[0].send(ToServer::Use(funnels[0].0));
    s.tick();
    assert_eq!(s.world.block(funnels[0].0), BLOCKS.id("funnel in 2"));
    wait(&mut s, 5.0);
    assert_eq!(has(&s, at(0, 0, 0), "log"), 30, "it fills now: none leaves");
}

/// In line, a chest, a funnel, belts, a funnel and a chest, all at one level; and a funnel between two holders with no belt, as slow as a chute.
#[test]
fn a_funnel_stands_in_line_too() {
    let (mut s, _l) = server_with(0);
    let put = [(0, 0, 0, "chest"), (1, 0, 0, "funnel 2"), (2, 0, 0, "conveyor"), (3, 0, 0, "conveyor"), (4, 0, 0, "funnel in"), (5, 0, 0, "chest"), (0, 5, 0, "chest"), (1, 5, 0, "funnel 2"), (2, 5, 0, "chest")];
    let at = stand(&mut s, (2, 1, 0), &put);
    fill(&mut s, at(0, 0, 0), &[("log", 30)]);
    fill(&mut s, at(0, 5, 0), &[("log", 30)]);
    wait(&mut s, 10.0);
    assert_eq!((has(&s, at(0, 0, 0), "log"), has(&s, at(5, 0, 0), "log")), (0, 30));
    assert!((18..=21).contains(&has(&s, at(2, 5, 0), "log")), "two a second: {}", has(&s, at(2, 5, 0), "log"));
}

/// Beside a belt that runs by: one puts logs onto the lane on its side, the next takes all that comes, planks from up the line too; once its chest is
/// full they go on past it into the crate at the end.
#[test]
fn a_funnel_serves_a_belt_that_runs_by() {
    let (mut s, _l) = server_with(0);
    let mut put: Vec<(i32, i32, i32, &str)> = (0..6).map(|i| (i, 0, 0, "conveyor")).collect();
    // (turn 1's back is towards +j, the left of the belts' run; turn 3's towards -j)
    put.extend([(1, 0, 1, "funnel 1"), (1, 1, 1, "chest"), (3, 0, 1, "funnel in 3"), (3, -1, 1, "chest"), (5, 0, 1, "funnel in"), (6, 0, 0, "chest")]);
    let at = stand(&mut s, (0, 1, 0), &put);
    fill(&mut s, at(1, 1, 1), &[("log", 20)]);
    wait(&mut s, 1.0);
    for _ in 0..10 {
        s.tick();
        let b = &s.world.belts.cells;
        assert!(b.values().all(|c| c[1].is_empty()), "the left lane alone");
    }
    s.world.belts.put(at(0, 0, 0), 1, engine::belt::Item::new(Stack::new(ITEMS.named("planks").unwrap(), 1), 0.0, 0));
    wait(&mut s, 8.0);
    assert_eq!((has(&s, at(3, -1, 1), "log"), has(&s, at(3, -1, 1), "planks"), has(&s, at(6, 0, 0), "log")), (20, 1, 0));
    s.chests.insert(key(at(3, -1, 1)), vec![Some(Stack::new(BLOCKS.id("stone"), 64)); items::CHEST_SLOTS]);
    fill(&mut s, at(1, 1, 1), &[("log", 20)]);
    wait(&mut s, 10.0);
    assert_eq!(has(&s, at(6, 0, 0), "log"), 20, "past the full one");
}

/// A machine gives to a belt and takes from one with no funnel, and what a funnel puts on a belt to a machine is only what that takes.
#[test]
fn a_machine_needs_no_funnel() {
    let (mut s, _l) = server_with(0);
    let at = stand(&mut s, (2, 1, 0), &[(0, 0, 0, "chest"), (1, 0, 1, "funnel 2"), (1, 0, 0, "conveyor"), (2, 0, 0, "conveyor"), (3, 0, 0, "crusher")]);
    fill(&mut s, at(0, 0, 0), &[("dirt", 9), ("cassiterite rubble", 9)]);
    wait(&mut s, 8.0);
    let got = s.furnaces.get(&key(at(3, 0, 0))).map_or(0, |f| f.slots.iter().flatten().map(|t| t.n).sum::<u16>());
    assert_eq!((has(&s, at(0, 0, 0), "dirt"), got), (9, 9));
}

/// A line that stands before a full machine is asked again soon: room made, the next goes in within half a second, and then as fast as they come.
#[test]
fn a_full_machine_is_asked_again() {
    let (mut s, _l) = server_with(0);
    let at = stand(&mut s, (2, 1, 0), &[(0, 0, 0, "chest"), (1, 0, 1, "funnel 2"), (1, 0, 0, "conveyor"), (2, 0, 0, "conveyor"), (3, 0, 0, "bloomery")]);
    let k = key(at(3, 0, 0));
    let log = ITEMS.named("log").unwrap();
    let most = ITEMS.stack(log);
    let holds = |s: &Server| s.furnaces.get(&k).map_or(0, |f| f.slots.iter().flatten().filter(|t| t.item == log).map(|t| t.n).sum::<u16>());
    fill(&mut s, at(0, 0, 0), &[("log", most), ("log", most), ("log", most)]);
    wait(&mut s, 40.0);
    let full = holds(&s);
    assert!(full >= most && s.world.belts.stacks().count() >= 8, "{full}");
    for take in [1, 1, 6] {
        let f = s.furnaces.get_mut(&k).unwrap();
        f.slots.iter_mut().flatten().find(|t| t.item == log).unwrap().n -= take;
        wait(&mut s, 0.5 + take as f32 * 0.2);
        assert_eq!(holds(&s), full);
    }
}

/// A save of before funnels: its belts go on as they did, a funnel standing over each end at a chest within a second; one with something over it goes on
/// without, through a save too, until that is gone. Belts laid since at a chest get none.
#[test]
fn an_old_factory_goes_on_and_gets_its_funnels() {
    let (mut s, _l) = server_with(0);
    let mut put = LINE.to_vec();
    put.push((3, 0, 1, "stone"));
    let at = stand(&mut s, (2, 1, 0), &put);
    fill(&mut s, at(0, 0, 0), &[("log", 40)]);
    let old = Save { version: 28, ..s.snapshot() };
    let load = |v: Save| Server::from_save(Save::from_bytes(&v.to_bytes()).unwrap(), channel().1);
    let mut t = load(old);
    wait(&mut t, 2.0);
    assert_eq!((t.world.block(at(1, 0, 1)), t.world.block(at(3, 0, 1))), (BLOCKS.id("funnel 2"), BLOCKS.id("stone")));
    let mut t = load(t.snapshot());
    wait(&mut t, 12.0);
    assert_eq!(has(&t, at(4, 0, 0), "log"), 40, "all of it over");
    t.world.set_block(at(3, 0, 1), AIR);
    wait(&mut t, 1.0);
    assert_eq!((t.world.block(at(3, 0, 1)), t.old_ends.len()), (BLOCKS.id("funnel in"), 0));
    let mut t = load(s.snapshot());
    wait(&mut t, 4.0);
    assert_eq!((t.world.block(at(1, 0, 1)), has(&t, at(0, 0, 0), "log")), (AIR, 40), "a save of today's rules");
}

/// A funnel that picks out of a mixed belt at full pace lets nothing of its own by: an all but full chest takes the iron and not the stone.
#[test]
fn a_funnel_misses_nothing_on_a_mixed_belt() {
    let (mut s, _l) = server_with(0);
    let mut put: Vec<(i32, i32, i32, &str)> = (0..6).map(|i| (i, 0, 0, "conveyor")).collect();
    put.extend([(3, 0, 1, "funnel in 3"), (3, -1, 1, "chest"), (5, 0, 1, "funnel in"), (6, 0, 0, "chest")]);
    let at = stand(&mut s, (0, 1, 0), &put);
    let full = |s: &mut Server| {
        let mut slots = vec![Some(Stack::new(BLOCKS.id("dirt"), 64)); items::CHEST_SLOTS];
        slots[0] = Some(Stack::new(ITEMS.named("log").unwrap(), 1));
        s.chests.insert(key(at(3, -1, 1)), slots);
    };
    full(&mut s);
    wait(&mut s, 2.0);
    let mut logs = 0;
    for k in 0..200 {
        // (twelve of stone, then one log)
        let n = if k % 13 == 12 { "log" } else { "stone" };
        let i = Stack::new(ITEMS.named(n).unwrap(), 1);
        let mut ticks = 0;
        while !s.world.belts.put(at(0, 0, 0), 0, engine::belt::Item::new(i, 0.0, 0)) {
            s.tick();
            ticks += 1;
            assert!(ticks < 100, "item {k} stands: {:?}", s.world.belts.cells);
        }
        logs += (n == "log") as u32;
    }
    wait(&mut s, 6.0);
    assert_eq!((has(&s, at(3, -1, 1), "log"), has(&s, at(6, 0, 0), "log")), (1 + logs, 0));
}

/// A funnel over the last belt does not starve the machine that belt runs into: once its chest is full, what the machine takes still comes.
#[test]
fn a_full_side_chest_does_not_starve_the_machine_at_the_end() {
    let (mut s, _l) = server_with(0);
    let at = stand(&mut s, (2, 1, 0), &[(0, 0, 0, "chest"), (1, 0, 1, "funnel 2"), (1, 0, 0, "conveyor"), (2, 0, 0, "conveyor"), (2, 0, 1, "funnel in 3"), (2, -1, 1, "chest"), (3, 0, 0, "crusher")]);
    s.chests.insert(key(at(2, -1, 1)), vec![Some(Stack::new(BLOCKS.id("stone"), 64)); items::CHEST_SLOTS]);
    fill(&mut s, at(0, 0, 0), &[("cassiterite rubble", 9)]);
    wait(&mut s, 8.0);
    assert_eq!(has(&s, at(0, 0, 0), "cassiterite rubble"), 0);
}

/// A funnel between two holders keeps what a belt's start keeps: a pod pad's last of a thing, its standing order.
#[test]
fn a_funnel_leaves_a_pod_pad_its_last() {
    let (mut s, _l) = server_with(0);
    let at = stand(&mut s, (2, 3, 0), &[(0, 0, 0, "pod pad"), (1, 0, 0, "funnel 2"), (2, 0, 0, "chest"), (2, 2, 0, "conveyor")]);
    fill(&mut s, at(0, 0, 0), &[("log", 5)]);
    wait(&mut s, 6.0);
    assert_eq!((has(&s, at(0, 0, 0), "log"), has(&s, at(2, 0, 0), "log")), (1, 4));
}

/// A chute and a bucket elevator keep what a funnel keeps: a pod pad's last of a thing, what a request chest asks for (and that hides nothing
/// it can give).
#[test]
fn a_chute_and_a_bucket_elevator_leave_what_a_funnel_leaves() {
    let (mut s, _l) = server_with(0);
    let put = [(0, 0, 2, "pod pad"), (0, 0, 1, "chute"), (0, 0, 0, "chest"), (4, 0, 0, "request chest"), (4, 0, 1, "bucket elevator"), (4, 0, 2, "chest")];
    let at = stand(&mut s, (2, 3, 0), &put);
    fill(&mut s, at(0, 0, 2), &[("log", 5)]);
    fill(&mut s, at(4, 0, 0), &[("log", 1)]);
    wait(&mut s, 6.0);
    assert_eq!((has(&s, at(0, 0, 2), "log"), has(&s, at(0, 0, 0), "log")), (1, 4), "the pad's last is its standing order");
    assert!(!s.passes(at(4, 0, 0), at(4, 0, 2)), "a request is no goods");
    s.chests.get_mut(&key(at(4, 0, 0))).unwrap()[engine::robots::asks(BLOCKS.id("request chest"))] = Some(Stack::new(ITEMS.named("planks").unwrap(), 2));
    assert!(s.passes(at(4, 0, 0), at(4, 0, 2)) && s.pass(at(4, 0, 0), at(4, 0, 2)));
    assert_eq!((has(&s, at(4, 0, 2), "planks"), has(&s, at(4, 0, 2), "log")), (1, 0));
}

/// An old belt that was filled from a chest over the belt behind it is too.
#[test]
fn an_old_chest_over_the_belt_behind_goes_on() {
    let (mut s, _l) = server_with(0);
    let at = stand(&mut s, (2, 1, 0), &[(0, 0, 0, "conveyor"), (0, 0, 1, "chest"), (1, 0, 0, "conveyor"), (2, 0, 0, "conveyor"), (3, 0, 0, "crusher")]);
    fill(&mut s, at(0, 0, 1), &[("cassiterite rubble", 9)]);
    fit(&mut s, &[at(0, 0, 0), at(0, 0, 1), at(1, 0, 0), at(2, 0, 0)]);
    wait(&mut s, 8.0);
    assert_eq!((s.world.block(at(1, 0, 1)), has(&s, at(0, 0, 1), "cassiterite rubble")), (BLOCKS.id("funnel 2"), 0));
}

/// What 2,000 funnels cost a tick: 1,000 lines of three belts from a chest into a chest, running and then stuck full. Numbers, no bound.
#[test]
#[ignore = "a measurement"]
fn cost_of_two_thousand_funnels() {
    for with in [false, true] {
        let (mut s, _l) = server_with(0);
        let mut put = Vec::new();
        for k in 0..1000 {
            let (x, y, z) = (k % 20 * 6 - 60, k / 20 % 25 * 2 - 25, k / 500 * 3);
            put.extend(LINE.map(|(i, _, _, n)| (x + i, y, z, n)));
            if with {
                put.extend([(x + 1, y, z + 1, "funnel 2"), (x + 3, y, z + 1, "funnel in")]);
            }
        }
        let at = stand(&mut s, (100, 0, 0), &put);
        for c in put.iter().filter(|c| c.3 == "conveyor") {
            s.world.turning.insert(at(c.0, c.1, c.2), engine::shaft::LEVEL1);
        }
        if !with {
            // (as it was before funnels: every end by itself)
            fit(&mut s, &put.iter().map(|c| at(c.0, c.1, c.2)).collect::<Vec<_>>());
        }
        for c in put.iter().filter(|c| c.3 == "chest") {
            fill(&mut s, at(c.0, c.1, c.2), &[("log", 64), ("log", 64), ("log", 64)]);
        }
        for what in ["running", "stuck"] {
            if what == "stuck" {
                for c in put.iter().filter(|c| c.3 == "chest").skip(1).step_by(2) {
                    s.chests.insert(key(at(c.0, c.1, c.2)), vec![Some(Stack::new(BLOCKS.id("stone"), 64)); items::CHEST_SLOTS]);
                }
            }
            let mut ms: Vec<f64> = (0..200).map(|_| {
                s.tick += 1;
                let t = std::time::Instant::now();
                s.chutes();
                s.conveyors();
                t.elapsed().as_secs_f64() * 1e3
            }).collect();
            ms.sort_by(f64::total_cmp);
            eprintln!("funnels {with}, {what}: p50 {:.2} ms, p90 {:.2}, max {:.2}; {} on the belts", ms[100], ms[180], ms[199], s.world.belts.stacks().count());
        }
    }
}

/// A belt tunnel under a wall takes a line and its power through: a wire at the start alone, and all the logs come out of the far end, some of them
/// saved and loaded under the ground; dug up at the far end, they wait, and go on once it has another. The way in dug up spills what it holds.
#[test]
fn a_belt_tunnel_goes_under_a_wall() {
    let (mut s, _l) = server_with(0);
    let mut put = vec![(0, 0, 0, "chest"), (1, 0, 1, "funnel 2"), (1, 0, 0, "conveyor"), (2, 0, 0, "belt tunnel"), (8, 0, 0, "belt tunnel out"), (9, 0, 0, "conveyor"), (9, 0, 1, "funnel in"), (10, 0, 0, "chest")];
    put.extend((3..8).map(|i| (i, 0, 0, "stone")));
    let at = stand(&mut s, (1, 1, 0), &put);
    let on = |s: &Server| [1, 2, 8, 9].map(|i| s.world.turning.contains_key(&at(i, 0, 0)));
    fill(&mut s, at(0, 0, 0), &[("log", 60)]);
    wait(&mut s, 3.0);
    assert_eq!(on(&s), [true; 4], "the power goes through");
    let under = |s: &Server| s.world.belts.cells.get(&at(2, 0, 0)).map_or(0, |c| c.iter().map(Vec::len).sum::<usize>());
    assert!(under(&s) >= 6, "{}", under(&s));
    let n = under(&s);
    let mut s = Server::from_save(Save::from_bytes(&s.snapshot().to_bytes()).unwrap(), channel().1);
    assert_eq!(under(&s), n);
    let set = |s: &mut Server, i: i32, m: u16| {
        s.world.set_block(at(i, 0, 0), m);
        s.note_chutes(&[(at(i, 0, 0), m)]);
        s.note_power(&[(at(i, 0, 0), m)]);
    };
    let why = |s: &Server| s.stands_still(at(2, 0, 0)).map(|w| w.0);
    assert_eq!(why(&s), None);
    set(&mut s, 8, AIR);
    wait(&mut s, 5.0);
    assert_eq!(why(&s), Some(engine::factory::Why::NoEnd));
    let (held, there) = (under(&s), has(&s, at(10, 0, 0), "log"));
    assert!(held > 0 && there < 60);
    wait(&mut s, 3.0);
    assert_eq!((under(&s), has(&s, at(10, 0, 0), "log")), (held, there), "nothing goes nowhere");
    set(&mut s, 8, BLOCKS.id("belt tunnel out"));
    wait(&mut s, 25.0);
    assert_eq!((has(&s, at(0, 0, 0), "log"), has(&s, at(10, 0, 0), "log")), (0, 60));
    // a funnel and a chest before the way in get nothing of it; turned away and back, the ends part and join
    for (i, m) in [(3, "funnel in"), (4, "chest")] {
        set(&mut s, i, BLOCKS.id(m));
    }
    fill(&mut s, at(0, 0, 0), &[("log", 40)]);
    wait(&mut s, 15.0);
    assert_eq!((has(&s, at(4, 0, 0), "log"), has(&s, at(10, 0, 0), "log")), (0, 100));
    set(&mut s, 8, BLOCKS.id("belt tunnel out 1"));
    wait(&mut s, 2.0);
    assert_eq!(on(&s)[2..], [false; 2]);
    set(&mut s, 8, BLOCKS.id("belt tunnel out"));
    wait(&mut s, 2.0);
    assert_eq!(on(&s), [true; 4]);
    // the way in is taken up with things under the ground
    fill(&mut s, at(0, 0, 0), &[("log", 64)]);
    wait(&mut s, 2.5);
    let held = under(&s) as u32;
    let loose = |s: &Server| s.world.rigid.list.iter().filter_map(|r| r.loose.as_ref()).map(|l| l.stack.n as u32).sum::<u32>();
    let was = loose(&s);
    assert!(held >= 6, "{held}");
    set(&mut s, 2, AIR);
    // (what lies on a belt that is gone is looked for four times a second)
    wait(&mut s, 0.25);
    assert_eq!(loose(&s) - was, held);
}
