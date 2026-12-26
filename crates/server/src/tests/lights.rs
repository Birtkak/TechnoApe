//! The machines' signal lights ([draft], `lights`): what each shows, told as it changes and to who joins.
use super::power::machines_at;
use super::*;
use engine::factory::Sign;
use engine::furnace::{Furnace, IN};

/// All that was told since, the last word on each block; how many times.
fn told(l: &Link<ToServer, ToClient>) -> (HashMap<PileKey, Option<Sign>>, usize) {
    let v: Vec<_> = drain(l).into_iter().filter_map(|m| if let ToClient::Signs(v) = m { Some(v) } else { None }).collect();
    (v.iter().flatten().map(|(b, s)| (key(*b), *s)).collect(), v.len())
}

fn ore() -> Furnace {
    let mut f = Furnace::default();
    f.slots[IN] = Some(Stack::new(ITEMS.named("hematite rubble").unwrap(), 60));
    f
}

/// Green at work, amber with nothing to do, red without power; a lamp and a cable carry none. Told once, then only as it changes; gone with its machine.
#[test]
fn a_machine_shows_how_it_does() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "electric flywheel"), (1, 0, 0, "electric furnace"), (0, 1, 0, "electric furnace"), (6, 5, 0, "electric furnace"), (2, 0, 0, "lamp")]);
    for f in [b[1], b[3]] {
        s.furnaces.insert(key(f), ore());
    }
    wait(&mut s, 4.0);
    let (v, _) = told(&l[0]);
    // (`machines_at` drains what the first tick told: the server's own list is whole)
    let all: HashMap<PileKey, Option<Sign>> = s.lights.all().into_iter().map(|(b, s)| (key(b), s)).collect();
    let shows = |k: usize| all.get(&key(b[k])).copied().flatten();
    assert_eq!(shows(0), Some(Sign::Works), "a flywheel that holds charge");
    assert_eq!([1, 2, 3, 4].map(shows), [Some(Sign::Works), Some(Sign::Waits), Some(Sign::Stuck), None], "{v:?}");
    assert!(engine::net::fits(&s.world, &ToClient::Signs(s.lights.all())));
    wait(&mut s, 5.0);
    assert_eq!(told(&l[0]).1, 0, "nothing changed");
    s.elec.stored.insert(key(b[0]), 0.0);
    wait(&mut s, 3.0);
    let (v, _) = told(&l[0]);
    assert_eq!(v.get(&key(b[1])), Some(&Some(Sign::Stuck)), "its power is gone: {v:?}");
    assert_eq!(v.get(&key(b[0])), Some(&Some(Sign::Waits)), "the flywheel is empty: {v:?}");
    s.world.set_block(b[3], engine::blocks::AIR);
    s.furnaces.remove(&key(b[3]));
    wait(&mut s, 3.0);
    assert_eq!(told(&l[0]).0.get(&key(b[3])), Some(&None), "taken away");
}

/// What the lights cost with ten thousand machines: a tick's share, and a round's messages when nothing changes.
#[test]
#[ignore = "a measurement"]
fn ten_thousand_lights_cost() {
    let (mut s, l) = server_with(1);
    let names = ["electric furnace", "assembler", "arc furnace", "electric furnace"];
    let cells: Vec<(i32, i32, i32, &str)> = (0..10_000).map(|k| (k % 50, k / 50 % 50, k / 2500, names[(k % 4) as usize])).collect();
    let b = machines_at(&mut s, &l[0], &cells);
    for at in b.iter().step_by(4) {
        s.furnaces.insert(key(*at), ore());
    }
    wait(&mut s, 2.0);
    drain(&l[0]);
    let mut us: Vec<f64> = (0..60)
        .map(|_| {
            let t = std::time::Instant::now();
            s.lights();
            t.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    us.sort_by(f64::total_cmp);
    println!("10,000 machines: a tick {:.0} us, the one that begins a round {:.0} us; {} messages with nothing changed", us[30], us[59], told(&l[0]).1);
}

/// Every machine set moving by its light (tools/model-motion.py, and the big ones of tools/crown-models.py) carries one, or its model would never play; a store of electricity too; what only keeps things, warms or lights has none.
#[test]
fn what_moves_by_its_light_carries_one() {
    let tool = include_str!("../../../../tools/model-motion.py");
    let table = &tool[tool.find("MOVES = {").unwrap()..tool.find("def number").unwrap()];
    let mut names: Vec<&str> = table.lines().filter(|l| l.contains("\": dict(") && !l.contains("old=True")).map(|l| l.split('"').nth(1).unwrap()).collect();
    let tool = include_str!("../../../../tools/crown-models.py");
    let crowns = tool[tool.find("CROWNS = {").unwrap()..].lines().filter(|l| l.starts_with("    \"")).map(|l| l.split('"').nth(1).unwrap());
    names.extend(crowns.filter(|n| !n.ends_with(" interface")));
    assert!(names.len() > 20 && names.contains(&"fusion reactor"), "{names:?}");
    // (a bucket elevator is a belt: the client turns it as one)
    let dark: Vec<&&str> = names.iter().filter(|n| !crate::lights::carries(BLOCKS.id(n))).collect();
    assert!(dark.is_empty(), "no light, so never at work: {dark:?}");
    for n in ["lead-acid battery", "nickel-iron battery", "battery rack", "electric flywheel"] {
        assert!(crate::lights::carries(BLOCKS.id(n)), "{n}");
    }
    for n in ["lamp", "campfire", "chest", "copper cable", "conveyor", "solar panel", "electric heater"] {
        assert!(!crate::lights::carries(BLOCKS.id(n)), "{n}");
    }
}

/// A flywheel that a generator fills turns from amber to green as it charges.
#[test]
fn a_flywheel_turns_green_as_it_charges() {
    let (mut s, l) = server_with(1);
    let b = machines_at(&mut s, &l[0], &[(0, 0, 0, "dev generator"), (1, 0, 0, "thick cable"), (2, 0, 0, "electric flywheel")]);
    s.elec.stored.insert(key(b[2]), 0.0);
    let shows = |s: &Server| s.lights.all().into_iter().find(|x| x.0 == b[2]).and_then(|x| x.1);
    wait(&mut s, 3.0);
    assert_eq!(shows(&s), Some(Sign::Waits), "empty");
    let need = 0.12 * 9.0e6 / 10_000.0;
    wait(&mut s, need + 10.0);
    assert_eq!(shows(&s), Some(Sign::Works), "{} J in it", s.elec.stored[&key(b[2])]);
}
