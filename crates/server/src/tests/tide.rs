//! The sea that follows its water (`tide`).
use super::*;
use engine::world::{PLANETS, RISING_SEA};

fn sea_server(gen: u8) -> (Server, Link<ToServer, ToClient>) {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(1536, 32, 5, 0.0, gen, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&c);
    (s, c)
}

/// `/sea 0.5` in a new world: the sea goes there in steps, every client told, both ledgers whole at every tick; a save made on
/// the way carries on from there, and one who joins is told where it stands.
#[test]
fn the_sea_goes_where_its_water_puts_it() {
    let (mut s, c) = sea_server(RISING_SEA);
    c.send(ToServer::Chat("/sea 0.5".into()));
    let (mut told, mut lines, mut saved) = (Vec::new(), String::new(), None);
    for _ in 0..1600 {
        s.tick();
        assert_eq!((s.air_ledger(), s.water_ledger()), (Some(0), 0), "tick {}", s.tick);
        for m in drain(&c) {
            match m {
                ToClient::Tide { body: 0, steps } => told.push(steps),
                m @ (ToClient::Chat(_) | ToClient::Notice(_)) => lines += &m.told().unwrap(),
                _ => {}
            }
        }
        if told.len() == 2 && saved.is_none() {
            saved = Some(Save::from_bytes(&s.snapshot().to_bytes()).unwrap());
        }
        if s.world.bodies[0].tide() == 4 {
            break;
        }
    }
    assert_eq!(told, [1, 2, 3, 4], "{lines}");
    assert!(lines.contains("into the sea") && lines.contains("The sea is rising. To 0.5 m over"), "{lines}");
    // (three landings more: it stays)
    for _ in 0..600 {
        s.tick();
    }
    assert_eq!(s.world.bodies[0].tide(), 4);
    let (tx, rx) = channel();
    let mut back = Server::from_save(saved.unwrap(), rx);
    assert_eq!(back.world.bodies[0].tide(), 2, "a save keeps where it stood");
    let (c, sv) = local();
    tx.send(sv).unwrap();
    back.tick();
    assert!(drain(&c).iter().any(|m| *m == ToClient::Tide { body: 0, steps: 2 }), "one who joins is told");
    assert_eq!((back.air_ledger(), back.water_ledger()), (Some(0), 0));
    for _ in 0..800 {
        back.tick();
    }
    assert_eq!(back.world.bodies[0].tide(), 4, "and it goes on");
}

/// A world from before keeps its sea where it is, whatever its water does.
#[test]
fn an_older_worlds_sea_keeps_its_level() {
    let (mut s, c) = sea_server(PLANETS);
    c.send(ToServer::Chat("/sea 5".into()));
    s.world.water.sea_extra += 1 << 40;
    s.made += 1 << 40;
    let mut lines = String::new();
    for _ in 0..600 {
        s.tick();
        for m in drain(&c) {
            match m {
                m @ (ToClient::Chat(_) | ToClient::Notice(_)) => lines += &m.told().unwrap(),
                ToClient::Tide { .. } => panic!("told of a tide"),
                _ => {}
            }
        }
    }
    assert!(lines.contains("keeps its level"), "{lines}");
    assert_eq!((s.world.bodies[0].tide(), s.water_ledger()), (0, 0));
}

/// COST: a large base on the shore, 300 x 300 columns built on: what the tick a step of the sea falls in costs.
#[test]
#[ignore]
fn tide_cost() {
    let (mut s, _c) = sea_server(RISING_SEA);
    let b = s.world.bodies[0].clone();
    let sea = b.sea.unwrap();
    let shore = |f: u8, i: i32, j: i32| (-1.0..3.0).contains(&(b.first_air(b.col_height(f, i, j)) as f64 - sea)) && b.land_water(f, i, j).is_none();
    let m = b.n / 100 - 3;
    let (_, f, i, j) = (0..6u8)
        .flat_map(|f| (0..m).flat_map(move |i| (0..m).map(move |j| (f, i * 100, j * 100))))
        .map(|(f, i, j)| ((0..300).step_by(20).flat_map(|x| (0..300).step_by(20).map(move |y| (x, y))).filter(|&(x, y)| shore(f, i + x, j + y)).count(), f, i, j))
        .max()
        .unwrap();
    let stone = BLOCKS.id("stone");
    for (x, y) in (0..300).flat_map(|x| (0..300).map(move |y| (x, y))) {
        let z = b.first_air(b.col_height(f, i + x, j + y));
        for z in z - 1..z + 3 {
            s.world.set_block(Block { body: 0, face: f, pos: glam::IVec3::new(i + x, j + y, z) }, if z % 2 == 0 { stone } else { AIR });
        }
    }
    let (mut worst, mut rows) = (0f64, Vec::new());
    for step in 1..=24 {
        let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1e3;
        let t = std::time::Instant::now();
        let cols = s.world.built_low(0, step);
        let mut moved = ms(t);
        for c in cols.chunks(2000) {
            let t = std::time::Instant::now();
            s.world.store_low(0, step, c);
            moved = moved.max(ms(t));
        }
        let t = std::time::Instant::now();
        s.world.move_tide(0, step);
        moved = moved.max(ms(t));
        let (mut most, mut sum) = (0f64, 0.0);
        for _ in 0..60 {
            let t = std::time::Instant::now();
            s.world.step_water();
            let ms = t.elapsed().as_secs_f64() * 1e3;
            (most, sum) = (most.max(ms), sum + ms);
        }
        worst = worst.max(moved);
        rows.push(format!("step {step}: the dearest tick {moved:.1} ms, then a water step {:.2} ms, most {most:.2}, stored {}", sum / 60.0, s.world.water.stored()));
    }
    println!("{}\nworst move {worst:.1} ms, edits {}", rows.join("\n"), s.world.edit_count);
}
