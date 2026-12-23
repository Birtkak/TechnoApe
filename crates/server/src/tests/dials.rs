//! Dials you place ([draft], `server::dials`): on a wall and aboard they read the same things, and everyone is told.
use super::ships::built;
use super::*;
use engine::dials::Reading;
use glam::IVec3;

/// What each client was told of the dials since it was last read.
fn told(l: &Link<ToServer, ToClient>) -> (Vec<(u32, Option<Reading>)>, Vec<(Block, Option<f32>)>) {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for m in drain(l) {
        if let ToClient::Dials { ships, walls } = m {
            a.extend(ships);
            b.extend(walls);
        }
    }
    (a, b)
}

fn run(s: &mut Server, seconds: f64) {
    for _ in 0..(seconds * TICK_HZ) as usize {
        s.tick();
    }
}

/// `m` set in cell `b` as a player's edit is.
fn set(s: &mut Server, b: Block, m: &str) {
    s.world.set_block(b, BLOCKS.id(m));
    s.note_dials(&[(b, BLOCKS.id(m))]);
}

/// A gauge reads what it hangs on: a chest by its slots, a joined tank, a battery; the other dials read the air and the height where they hang.
#[test]
fn a_dial_on_a_wall_reads_what_is_there() {
    let (mut s, l) = server_with(1);
    let (_, air) = on_land(&mut s);
    let at = |x: i32, y: i32| Block { pos: air.pos + IVec3::new(x, y, 3), ..air };
    let last = |l: &Link<ToServer, ToClient>, b: Block| told(l).1.into_iter().rfind(|w| w.0 == b).and_then(|w| w.1);
    // (turned to +x, it hangs on the block there)
    s.world.set_block(at(1, 0), BLOCKS.id("chest"));
    let mut slots = vec![None; items::CHEST_SLOTS];
    let plate = ITEMS.named("iron plate").unwrap();
    slots.iter_mut().take(items::CHEST_SLOTS / 2).for_each(|s| *s = Some(Stack::new(plate, ITEMS.stack(plate))));
    s.chests.insert(key(at(1, 0)), slots);
    set(&mut s, at(0, 0), "gauge");
    run(&mut s, 1.1);
    assert_eq!(last(&l[0], at(0, 0)), Some(0.5), "half its slots");
    // two tanks as one, a quarter full
    let kg = engine::ship::SHIPS.of(BLOCKS.id("fuel tank")).unwrap().fuel;
    s.world.set_block(at(1, 2), BLOCKS.id("fuel tank"));
    s.world.set_block(at(2, 2), BLOCKS.id("fuel tank"));
    s.tanks.insert(key(at(2, 2)), kg / 2.0);
    set(&mut s, at(0, 2), "gauge");
    set(&mut s, at(0, 4), "height dial");
    set(&mut s, at(0, 6), "air dial");
    run(&mut s, 1.1);
    let (_, w) = told(&l[0]);
    let of = |b: Block| w.iter().rfind(|w| w.0 == b).and_then(|w| w.1);
    assert_eq!(of(at(0, 2)), Some(0.25));
    assert!((of(at(0, 4)).unwrap() as f64 - s.world.altitude(s.world.block_centre(at(0, 4)))).abs() < 1.0);
    assert_eq!(of(at(0, 6)), Some(1.0), "fit to breathe");
    assert_eq!(of(at(0, 0)), None, "nothing changed there: nothing told");
    // one taken away is told gone
    set(&mut s, at(0, 6), "air");
    run(&mut s, 1.1);
    assert_eq!(told(&l[0]).1, [(at(0, 6), None)]);
}

/// Aboard, every player is told how high, how fast and how full, not the pilot alone; and one who joins later too. Landed, the ship's are gone.
#[test]
fn everyone_aboard_reads_the_same_dials() {
    let (mut s, l) = server_with(2);
    let helm = built(&mut s);
    let wall = Block { pos: helm.pos + IVec3::new(-2, 1, 1), ..helm };
    s.world.set_block(wall, BLOCKS.id("gauge"));
    l[0].send(ToServer::Use(helm));
    s.tick();
    assert_eq!(s.ships.len(), 1);
    l[0].send(ToServer::Input(Input { jump: true, ..Default::default() }));
    run(&mut s, engine::liftoff::FIRST_S as f64 + 8.0);
    let (a, b) = (told(&l[0]).0, told(&l[1]).0);
    assert!(!b.is_empty() && a.last() == b.last(), "{:?} {:?}", a.last(), b.last());
    let (body, Some(r)) = *b.last().unwrap() else { panic!("in flight") };
    let ship = &s.ships[0];
    assert_eq!(body, ship.body);
    assert!((r.high as f64 - s.world.altitude(s.world.rigid.get(body).unwrap().pos)).abs() < 8.0 && r.speed > 1.0, "{r:?}");
    assert!((r.fuel.unwrap() as f64 - ship.flight.fuel / ship.craft.tank).abs() < 0.02 && r.air == Some(1.0) && r.to == Some(0), "{r:?}");
    let Some(ToClient::Dials { ships, .. }) = s.dials_told() else { panic!("one who joins is told") };
    assert_eq!(ships.len(), 1);
}

/// A ship with no dial aboard costs no message.
#[test]
fn a_ship_without_dials_tells_nothing() {
    let (mut s, l) = server_with(1);
    let helm = built(&mut s);
    l[0].send(ToServer::Use(helm));
    run(&mut s, 2.0);
    assert_eq!(s.ships.len(), 1);
    assert_eq!(told(&l[0]), (vec![], vec![]));
}

/// What a factory full of dials costs the tick.
#[test]
#[ignore]
fn cost_of_dials() {
    let (mut s, _l) = server_with(1);
    let (_, air) = on_land(&mut s);
    for k in 0..500 {
        let b = Block { pos: air.pos + IVec3::new(k % 25, k / 25, 6), ..air };
        set(&mut s, b, ["gauge", "air dial", "height dial", "speed dial"][k as usize % 4]);
    }
    run(&mut s, 1.0);
    let mut all = Vec::new();
    for _ in 0..200 {
        let t = std::time::Instant::now();
        s.tick += 1;
        s.read_dials();
        all.push(t.elapsed().as_secs_f64() * 1e3);
    }
    all.sort_by(f64::total_cmp);
    println!("500 dials on walls: p50 {:.3} ms, worst {:.3}", all[100], all[199]);
}
