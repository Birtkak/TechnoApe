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
    f.slots[IN] = Some(Stack::new(ITEMS.named("bog iron").unwrap(), 60));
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
    assert_eq!([1, 2, 3, 4].map(shows), [Some(Sign::Works), Some(Sign::Waits), Some(Sign::Stuck), None], "{v:?}");
    assert!(engine::net::fits(&s.world, &ToClient::Signs(s.lights.all())));
    wait(&mut s, 5.0);
    assert_eq!(told(&l[0]).1, 0, "nothing changed");
    s.elec.stored.insert(key(b[0]), 0.0);
    wait(&mut s, 3.0);
    let (v, _) = told(&l[0]);
    assert_eq!(v.get(&key(b[1])), Some(&Some(Sign::Stuck)), "its power is gone: {v:?}");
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

/// The blocks that carry a light, to see at a glance.
#[test]
#[ignore = "a list"]
fn the_blocks_with_a_light() {
    for d in BLOCKS.placeable().filter(|d| crate::lights::carries(BLOCKS.id(&d.name))) {
        println!("LIT {} | {}", d.name, d.model.as_deref().unwrap_or("(cube)"));
    }
}
