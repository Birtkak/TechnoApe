//! Alarms from far factories ([draft], `alarms`): one line a trouble that lasts, its root alone.
use super::power::machines_at;
use super::*;
use engine::alarms::{Alarm, What};
use engine::factory::Why;
use engine::furnace::{Furnace, IN, OUT};

/// What was told last, if anything was; how many times.
fn told(l: &Link<ToServer, ToClient>) -> (usize, Option<Vec<Alarm>>) {
    let v: Vec<_> = drain(l).into_iter().filter_map(|m| if let ToClient::Alarms(v) = m { Some(v) } else { None }).collect();
    (v.len(), v.last().cloned())
}

fn item(n: &str) -> u16 {
    ITEMS.named(n).unwrap()
}

fn holding(k: usize, what: &str, n: u16) -> Furnace {
    let mut f = Furnace::default();
    f.slots[k] = Some(Stack::new(item(what), n));
    f
}

/// A network that ran and runs dry is told once, after its minute; a machine that never had power is not; with power again its line goes.
#[test]
fn a_body_without_power_is_told_once_it_lasts() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "electric furnace"), (0, 1, 0, "electric furnace"), (6, 5, 0, "electric furnace")]);
    for f in &b[1..] {
        s.furnaces.insert(key(*f), holding(IN, "hematite rubble", 60));
    }
    wait(&mut s, 10.0);
    assert_eq!(told(&l[0]).0, 0, "all is well but for one that is not joined yet");
    s.elec.stored.insert(key(b[0]), 0.0);
    wait(&mut s, 40.0);
    assert_eq!(told(&l[0]).0, 0, "not at once");
    wait(&mut s, 40.0);
    let (n, v) = told(&l[0]);
    let v = v.expect("told");
    assert_eq!((n, v.len()), (1, 1), "one line, once: {v:?}");
    assert_eq!((v[0].what, v[0].n, v[0].body), (What::Dark, 2, b[0].body), "{v:?}");
    assert!([b[1], b[2]].contains(&v[0].at));
    assert!(engine::net::fits(&s.world, &ToClient::Alarms(v)));
    assert!(s.alarms_now().is_some(), "one who joins hears it");
    s.elec.stored.insert(key(b[0]), 9.0e6);
    wait(&mut s, 10.0);
    assert_eq!(told(&l[0]).0, 0, "not taken back for a flicker");
    wait(&mut s, 40.0);
    assert_eq!(told(&l[0]), (1, Some(Vec::new())), "over");
}

/// A line that made its item by itself and stands still is told with what it waits for; what waits for that item in turn is not, nor a machine
/// that has made enough, nor one a hand feeds. It is known after a load; let go of, it stays away.
#[test]
fn a_line_that_stopped_is_told_by_its_root() {
    let (mut s, l) = server_with(1);
    let row = ["electric flywheel", "electric furnace", "electric furnace", "electric furnace", "electric furnace"];
    let on: Vec<_> = row.iter().enumerate().map(|(k, n)| (k as i32, 0, 0, *n)).collect();
    let b = machines_at(&mut s, &l[0], &on);
    let (iron, ore, steel, copper, glass) = (item("iron ingot"), item("hematite rubble"), item("steel ingot"), item("copper ingot"), item("glass"));
    let made = |s: &mut Server, k: usize, what: u16, of: u16| s.alarms.made(s.tick, key(b[k]), &[(what, 500), (of, -500)]);
    made(&mut s, 1, iron, ore);
    made(&mut s, 2, steel, iron);
    made(&mut s, 3, copper, ore);
    made(&mut s, 4, glass, ore);
    s.furnaces.insert(key(b[3]), {
        let mut f = holding(IN, "hematite rubble", 5);
        f.slots[OUT] = Some(Stack::new(iron, ITEMS.stack(iron)));
        f
    });
    s.alarms.touched(key(b[4]));
    wait(&mut s, 100.0);
    assert_eq!(told(&l[0]).0, 0, "a pause is no trouble");
    s.tick += 100 * TICK_HZ as u64;
    wait(&mut s, 5.0);
    let (_, v) = told(&l[0]);
    let want = Alarm { body: b[1].body, what: What::Stopped(iron), why: Why::NoInput, item: ore, n: 1, at: b[1] };
    assert_eq!(v, Some(vec![want]), "the root alone");
    // saved and loaded: still known, told again once it has waited its time
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    let (_tx, rx) = std::sync::mpsc::channel();
    let mut again = Server::from_save(save, rx);
    again.tick += 200 * TICK_HZ as u64;
    wait(&mut again, 5.0);
    assert_eq!(again.alarms_now(), Some(ToClient::Alarms(vec![want])));
    // let go of: nothing comes in its place, not after a load either, until it has worked again
    let (body, id) = want.id();
    l[0].send(ToServer::Hush(body, id));
    s.tick();
    assert_eq!(told(&l[0]), (1, Some(vec![])));
    s.tick += 400 * TICK_HZ as u64;
    wait(&mut s, 10.0);
    assert_eq!(told(&l[0]).0, 0, "nor what waits for it");
    assert_eq!(s.snapshot().alarms.2, vec![(body, id)]);
    // the root runs again: what waited has its own time to begin
    made(&mut s, 1, iron, ore);
    wait(&mut s, 10.0);
    assert_eq!(told(&l[0]).0, 0, "steel's iron is on its way");
    // (that ten minutes' stop is a pause it is known for now)
    s.tick += 1000 * TICK_HZ as u64;
    wait(&mut s, 5.0);
    assert_eq!(told(&l[0]).1, Some(vec![want]), "and stops again");
}

/// A drill that digs by turns ore and stone is known for both; a machine taken away is forgotten.
#[test]
fn mixed_ground_is_a_line_and_a_machine_gone_is_none() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (0, 4, 0, "mining drill 2")]);
    let (ore, stone) = (item("hematite rubble"), BLOCKS.id("stone"));
    for _ in 0..100 {
        s.alarms.made(s.tick, key(b[1]), &[(ore, 1)]);
        s.alarms.made(s.tick, key(b[1]), &[(stone, 1)]);
    }
    s.tick += 200 * TICK_HZ as u64;
    wait(&mut s, 5.0);
    let v = told(&l[0]).1.expect("told");
    assert!(v.iter().any(|a| a.what == What::Stopped(ore) && a.why == Why::Done && a.at == b[1]), "{v:?}");
    s.alarms.changed(&[(b[1], engine::blocks::AIR)]);
    wait(&mut s, 40.0);
    assert_eq!(told(&l[0]).1, Some(vec![]));
}

/// Two things that wait for each other are one line; a line that rests ten minutes between two rockets is no trouble at eleven.
#[test]
fn a_ring_is_one_line_and_a_known_pause_is_none() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "electric furnace"), (2, 0, 0, "electric furnace")]);
    let (iron, steel) = (item("iron ingot"), item("steel ingot"));
    let hz = TICK_HZ as u64;
    s.alarms.made(s.tick, key(b[1]), &[(iron, 500), (steel, -500)]);
    s.alarms.made(s.tick, key(b[2]), &[(steel, 500), (iron, -500)]);
    let t = s.tick;
    s.alarms.made(t + 600 * hz, key(b[1]), &[(iron, 500), (steel, -500)]);
    s.alarms.made(t + 600 * hz, key(b[2]), &[(steel, 500), (iron, -500)]);
    s.tick = t + 1200 * hz;
    wait(&mut s, 5.0);
    assert_eq!(told(&l[0]).0, 0, "ten minutes is its way");
    s.tick = t + 1600 * hz;
    wait(&mut s, 5.0);
    assert_eq!(told(&l[0]).1.expect("told").len(), 1);
}

/// What the look costs with 10,000 machines, at the body whose turn it is, and noting one made.
#[test]
#[ignore = "a measurement"]
fn ten_thousand_machines_alarms_cost() {
    use std::time::Instant;
    let (mut s, l) = server_with(1);
    let cells: Vec<(i32, i32, i32, &str)> = (0..10_000).map(|k| (k % 50, k / 50 % 50, k / 2500, "electric furnace")).collect();
    let b = machines_at(&mut s, &l[0], &cells);
    let (iron, ore) = (item("iron ingot"), item("hematite rubble"));
    for at in &b {
        s.furnaces.insert(key(*at), holding(IN, "hematite rubble", 60));
        s.alarms.made(s.tick, key(*at), &[(iron, 200), (ore, -200)]);
    }
    wait(&mut s, 1.0);
    let us = |n: u32, f: &mut dyn FnMut()| {
        let t = Instant::now();
        (0..n).for_each(|_| f());
        t.elapsed().as_secs_f64() * 1e6 / n as f64
    };
    s.tick = s.tick.next_multiple_of(40);
    let look = us(20, &mut || s.alarms());
    let note = us(1_000_000, &mut || s.alarms.made(1, key(b[3]), &[(iron, 1), (ore, -1)]));
    println!("10,000 machines: the look {look:.0} us, once in two seconds; a make noted {note:.3} us");
}
