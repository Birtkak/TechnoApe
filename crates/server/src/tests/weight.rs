//! A body's mass counts what is dug (`weight`).
use super::*;
use engine::world::{COUNTED_MASS, PLANETS};

fn server(gen: u8) -> (Server, Link<ToServer, ToClient>) {
    let (tx, rx) = channel();
    let mut s = Server::baked_warp(1536, 32, 5, 0.0, gen, rx);
    let (c, sv) = local();
    tx.send(sv).unwrap();
    s.tick();
    drain(&c);
    (s, c)
}

/// Digs a box of `n` cells' half width through the middle of body `i`'s face 0, `deep` layers from its top; how many.
fn dig(s: &mut Server, i: usize, n: i32, deep: i32) -> usize {
    let b = s.world.bodies[i].clone();
    let mid = b.n / 2;
    let top = b.col_height(0, mid, mid);
    let z = b.layer_of(top) as i32;
    let mut dug = 0;
    for (x, y, z) in (-n..n).flat_map(|x| (-n..n).flat_map(move |y| (z - deep..=z).map(move |z| (x, y, z)))) {
        let c = Block { body: i as u16, face: 0, pos: glam::IVec3::new(mid + x, mid + y, z) };
        if z > 0 && s.world.block(c) != engine::blocks::AIR {
            s.world.set_block(c, engine::blocks::AIR);
            dug += 1;
        }
    }
    dug
}

/// Half a small moon's side dug away: it pulls less, every client is told what the server goes by, and so is one who joins; a save made
/// while cells still wait to be weighed ends at the same mass.
#[test]
fn a_small_moon_dug_away_pulls_less() {
    let (mut s, c) = server(COUNTED_MASS);
    let i = (1..s.world.bodies.len()).filter(|&i| s.world.loaded(i) && s.world.bodies[i].orbit > 0.0).min_by(|&a, &b| s.world.bodies[a].radius.total_cmp(&s.world.bodies[b].radius)).unwrap();
    let g = s.world.surface_g(i);
    let dug = dig(&mut s, i, 12, 12);
    assert!(dug > 1000, "{dug} on {}", s.world.bodies[i].name);
    for _ in 0..5 {
        s.tick();
    }
    let save = Save::from_bytes(&s.snapshot().to_bytes()).unwrap();
    assert!(!save.weight.1.is_empty(), "saved on the way");
    let mut told = Vec::new();
    for _ in 0..dug / 60 + 200 {
        s.tick();
        told.extend(drain(&c).into_iter().filter_map(|m| if let ToClient::Mass { body, kg } = m { Some((body, kg)) } else { None }));
    }
    let left = s.world.bodies[i].mass_left();
    println!("{}: {dug} blocks, {left:.4} of its mass, {g:.4} to {:.4} m/s2", s.world.bodies[i].name, s.world.surface_g(i));
    assert!(left < 0.9999 && s.world.surface_g(i) == g * left);
    assert_eq!(told.len(), 1, "told once, when every cell is weighed: {told:?}");
    assert_eq!(told.last(), Some(&(i as u16, s.world.bodies[i].gone())));
    assert_eq!(s.masses_now().len(), 1);

    let (_tx, rx) = channel();
    let mut again = Server::from_save(save, rx);
    for _ in 0..dug / 60 + 200 {
        again.tick();
    }
    assert_eq!(again.world.weigh.as_ref().unwrap().kg, s.world.weigh.as_ref().unwrap().kg);
    // (a save without the weights, as one of a build before: weighed from its edits)
    let mut bare = again.snapshot();
    bare.weight = Default::default();
    let (_tx, rx) = channel();
    let mut third = Server::from_save(bare, rx);
    for _ in 0..dug / 60 + 200 {
        third.tick();
    }
    assert_eq!(third.world.weigh.as_ref().unwrap().kg, s.world.weigh.as_ref().unwrap().kg);
}

/// A world in use keeps every body's pull whatever is dug.
#[test]
fn an_older_worlds_bodies_weigh_as_made() {
    let (mut s, _c) = server(COUNTED_MASS - 1);
    assert!(s.world.weigh.is_none());
    dig(&mut s, 0, 8, 8);
    for _ in 0..200 {
        s.tick();
    }
    assert!(s.world.bodies.iter().all(|b| b.gone() == 0) && PLANETS < COUNTED_MASS);
}

/// `cargo test … -- --ignored weight_cost --nocapture`: what a tick of weighing costs, beside a mine of 30,000 cells and the edits themselves.
#[test]
#[ignore]
fn weight_cost() {
    let (mut s, _c) = server(COUNTED_MASS);
    // (in a crater, whose heights are the dearest)
    let b = s.world.bodies[0].clone();
    s.world.add_scar(0, engine::world::Scar { dir: b.dir(0, b.n as f64 / 2.0, b.n as f64 / 2.0), radius: 60.0, depth: 15.0, rim: 4.0 });
    let t = std::time::Instant::now();
    let n = dig(&mut s, 0, 40, 6);
    let with = t.elapsed();
    let mut worst = 0.0f64;
    let (mut all, mut ticks) = (0.0, 0);
    while !s.world.weigh.as_ref().unwrap().due.is_empty() {
        let t = std::time::Instant::now();
        s.weigh();
        let ms = t.elapsed().as_secs_f64() * 1e3;
        (worst, all, ticks) = (worst.max(ms), all + ms, ticks + 1);
    }
    let t = std::time::Instant::now();
    (0..1000).for_each(|_| s.weigh());
    println!("{n} cells dug in {with:?}; weighed over {ticks} ticks, {:.3} ms a tick, worst {worst:.3}; at rest {:?} a tick", all / ticks as f64, t.elapsed() / 1000);
}
