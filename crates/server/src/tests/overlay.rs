//! What the overlays a player chose show ([draft], `overlay`): told to who asked only, each thing by how it does, and only as it changes.
use super::power::machines_at;
use super::*;
use engine::furnace::{Furnace, IN};
use engine::overlay::{Layer, Mark, Tone, Told, FULL, MOST, REACH};

fn told(l: &Link<ToServer, ToClient>) -> Vec<Told> {
    drain(l).into_iter().filter_map(|m| if let ToClient::Overlay(t) = m { Some(t) } else { None }).collect()
}

/// The marks of overlay `on` after all that was told, on top of `now`.
fn marks(now: &mut HashMap<(Layer, Block), Mark>, v: &[Told]) {
    for (l, b, m) in v.iter().flat_map(|t| &t.marks) {
        match m {
            Some(m) => now.insert((*l, *b), *m),
            None => now.remove(&(*l, *b)),
        };
    }
}

fn ore() -> Furnace {
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(ITEMS.named("hematite rubble").unwrap(), 60));
    f
}

/// A battery's charge, a cable, a furnace at work, one with nothing to do and one on no network; told once, then as it changes, to who has it on.
#[test]
fn the_power_overlay_shows_who_has_power() {
    let (mut s, l) = server_with(2);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "thick cable"), (2, 0, 0, "thick cable"), (3, 0, 0, "electric furnace"), (1, 1, 0, "electric furnace"), (6, 5, 0, "electric furnace")]);
    for f in [b[3], b[5]] {
        s.furnaces.insert(key(f), ore());
    }
    let cap = engine::power::MACHINES.of(BLOCKS.id("electric flywheel")).map(|m| if let engine::power::Kind::Store { capacity, .. } = m.kind { capacity } else { 0.0 }).unwrap();
    s.elec.stored.insert(key(b[0]), cap);
    l[0].send(ToServer::Overlays(Layer::Power.bit() | Layer::Gases.bit()));
    wait(&mut s, 3.0);
    let (mine, others) = (told(&l[0]), told(&l[1]));
    assert!(others.is_empty(), "told to who asked only");
    let mut now = HashMap::new();
    marks(&mut now, &mine);
    let of = |now: &HashMap<(Layer, Block), Mark>, k: usize| now.get(&(Layer::Power, b[k])).map(|m| m.tone);
    assert_eq!(now[&(Layer::Power, b[0])].tone, Tone::Stores);
    assert!(now[&(Layer::Power, b[0])].level >= FULL - 1, "still charged: {:?}", now[&(Layer::Power, b[0])]);
    assert_eq!([1, 2, 3, 4, 5].map(|k| of(&now, k)), [Tone::Good, Tone::Good, Tone::Good, Tone::Idle, Tone::Bad].map(Some));
    assert!(mine.iter().all(|t| engine::net::fits(&s.world, &ToClient::Overlay(t.clone()))));
    // the battery runs dry: the furnace is without, the cables are dead
    s.elec.stored.insert(key(b[0]), 0.0);
    wait(&mut s, 3.0);
    marks(&mut now, &told(&l[0]));
    assert_eq!([0, 1, 3].map(|k| of(&now, k)), [Tone::Stores, Tone::Idle, Tone::Bad].map(Some));
    assert_eq!(now[&(Layer::Power, b[0])].level, 0);
    wait(&mut s, 5.0);
    assert!(told(&l[0]).is_empty(), "nothing changed");
    // switched off: no word more
    l[0].send(ToServer::Overlays(0));
    s.elec.stored.insert(key(b[0]), cap);
    wait(&mut s, 3.0);
    assert!(told(&l[0]).is_empty(), "off");
    // and on again: all of it anew, for the client forgot it
    l[0].send(ToServer::Overlays(Layer::Power.bit()));
    wait(&mut s, 1.0);
    let mut again = HashMap::new();
    marks(&mut again, &told(&l[0]));
    assert_eq!(again.len(), now.len());
}

/// The network of what is looked at, in watts; a thin cable past its limit is red.
#[test]
fn the_network_looked_at_is_told_and_a_cable_over_its_limit_is_red() {
    let (mut s, l) = server_with(1);
    let mut cells = vec![(0, 0, 0, "electric flywheel"), (1, 0, 0, "copper cable"), (2, 0, 0, "copper cable")];
    cells.extend([(3, 0, 0), (3, 1, 0), (3, 2, 0), (3, 3, 0)].map(|(i, j, z)| (i, j, z, "electric furnace")));
    let b = machines_at(&mut s, &l[0], &cells);
    for f in &b[3..] {
        s.furnaces.insert(key(*f), ore());
    }
    s.elec.stored.insert(key(b[0]), 1e6);
    l[0].send(ToServer::Overlays(Layer::Power.bit()));
    l[0].send(ToServer::Look(Some(b[1])));
    wait(&mut s, 2.0);
    let v = told(&l[0]);
    let mut now = HashMap::new();
    marks(&mut now, &v);
    assert_eq!(now[&(Layer::Power, b[1])].tone, Tone::Bad, "{:?} of {:?}", s.cable_flow(b[1]), now[&(Layer::Power, b[1])]);
    let line = v.last().unwrap().line.expect("the network looked at");
    assert!(line.used > 3600.0 && line.made == 0.0 && line.stored.is_some_and(|c| c > 0.0) && !line.short, "{line:?}");
}

/// A machine that has its power and waits on something else (a vacuum pump still emptying its chamber) is not one without power, nor is its network short.
#[test]
fn a_machine_waiting_on_its_vacuum_has_its_power() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "copper cable"), (2, 0, 0, "vacuum pump")]);
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(ITEMS.named("open tube").unwrap(), 4));
    s.furnaces.insert(key(b[2]), f);
    s.elec.stored.insert(key(b[0]), 1e6);
    l[0].send(ToServer::Overlays(Layer::Power.bit()));
    l[0].send(ToServer::Look(Some(b[1])));
    wait(&mut s, 2.0);
    let v = told(&l[0]);
    let mut now = HashMap::new();
    marks(&mut now, &v);
    assert_eq!(now[&(Layer::Power, b[2])].tone, Tone::Good);
    assert!(!v.last().unwrap().line.expect("the network looked at").short);
}

/// While cable is laid, and the networks are worked out anew each time, what was told stands: nothing goes dark, on nobody's turn to be told.
#[test]
fn building_does_not_blank_the_power_overlay() {
    let (mut s, l) = server_with(3);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "copper cable"), (2, 0, 0, "electric lamp")]);
    s.elec.stored.insert(key(b[0]), 9e6);
    let at = s.clients[0].phys.pos;
    for (i, l) in l.iter().enumerate() {
        s.clients[i].phys.pos = at;
        l.send(ToServer::Overlays(Layer::Power.bit()));
    }
    wait(&mut s, 3.0);
    let mut now = HashMap::new();
    marks(&mut now, &told(&l[0]));
    assert_eq!(now[&(Layer::Power, b[1])].tone, Tone::Good);
    l.iter().for_each(|l| _ = told(l));
    for k in 0..45 {
        let e = (Block { pos: b[0].pos + glam::IVec3::new(k % 9, 8 + k / 9, 0), ..b[0] }, BLOCKS.id("copper cable"));
        s.world.set_block(e.0, e.1);
        s.note_power(&[e]);
        s.tick();
    }
    for l in &l {
        let dark: Vec<_> = told(l).into_iter().flat_map(|t| t.marks).filter(|m| b.contains(&m.1) && m.2.is_none_or(|m| m.tone == Tone::Idle)).collect();
        assert!(dark.is_empty(), "{dark:?}");
    }
}

/// Belts: empty, carrying, standing full, without power. A full belt that moves is not one that stands.
#[test]
fn the_belt_overlay_tells_a_moving_belt_from_a_standing_one() {
    use engine::belt::Item;
    let (mut s, l) = server_with(1);
    let belts: Vec<_> = (1..7).map(|i| (i, 0, 0, "conveyor")).chain([(0, 0, 0, "electric flywheel"), (3, 6, 0, "conveyor")]).collect();
    let b = machines_at(&mut s, &l[0], &belts);
    s.elec.stored.insert(key(b[6]), 1e6);
    l[0].send(ToServer::Overlays(Layer::Belts.bit()));
    wait(&mut s, 3.0);
    let mut now = HashMap::new();
    marks(&mut now, &told(&l[0]));
    let of = |now: &HashMap<(Layer, Block), Mark>, k: usize| now[&(Layer::Belts, b[k])].tone;
    assert_eq!((of(&now, 0), of(&now, 7)), (Tone::Idle, Tone::Bad), "empty, and one with no power");
    // one thing travels: its belt is green while it does
    let first = (0..6).find(|&k| !(0..6).any(|j| b[j].pos + engine::belt::runs(s.world.block(b[j])).unwrap() == b[k].pos)).unwrap();
    s.world.belts.put(b[first], 0, Item::new(Stack::new(ITEMS.named("iron ingot").unwrap(), 1), 0.0, 0));
    let mut seen = Vec::new();
    for _ in 0..8 {
        wait(&mut s, 1.0);
        marks(&mut now, &told(&l[0]));
        seen.extend((0..6).map(|k| of(&now, k)).filter(|t| *t != Tone::Idle));
    }
    assert!(seen.contains(&Tone::Good), "it was seen on its way: {seen:?}");
}

/// Only what is near, the nearest when there is more than fits.
#[test]
fn only_what_is_near_is_told() {
    let (mut s, l) = server_with(1);
    let far = REACH as i32 + 30;
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "copper cable"), (far, 0, 0, "copper cable")]);
    l[0].send(ToServer::Overlays(Layer::Power.bit()));
    wait(&mut s, 2.0);
    let mut now = HashMap::new();
    marks(&mut now, &told(&l[0]));
    assert!(now.contains_key(&(Layer::Power, b[0])) && !now.contains_key(&(Layer::Power, b[1])));
}

/// What the overlays cost with thirty thousand cables and belts, a tick that tells (docs/perf-debt.md).
#[test]
#[ignore = "a measurement"]
fn thirty_thousand_cells_cost() {
    let (mut s, l) = server_with(1);
    let cells: Vec<(i32, i32, i32, &str)> = (0..30_000).map(|k| (k % 150, k / 150 % 100, k / 15_000, if k % 2 == 0 { "copper cable" } else { "conveyor" })).collect();
    machines_at(&mut s, &l[0], &cells);
    wait(&mut s, 2.0);
    l[0].send(ToServer::Overlays(127));
    wait(&mut s, 1.5);
    let first: usize = told(&l[0]).iter().map(|t| t.marks.len()).max().unwrap_or(0);
    assert!(first <= 2 * MOST);
    let mut ms: Vec<f64> = (0..20)
        .map(|_| {
            s.tick = s.tick.next_multiple_of(TICK_HZ as u64);
            let t = std::time::Instant::now();
            s.overlays();
            let x = t.elapsed().as_secs_f64() * 1e3;
            s.tick += 1;
            x
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    println!("{first} marks told at first; a round {:.2} ms median, {:.2} worst", ms[10], ms[19]);
}
