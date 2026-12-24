use super::*;
use crate::caves::{walked, CAVES};
use crate::world::{Body, World, LANDMARKS};

/// The worlds of a small new system with a cave of this file's, their maps made (`World::later_map`).
fn bodies(n: i32, seed: i32, gen: u8) -> World {
    let mut w = World::baked_lazy(n, crate::bodies::moon_columns(n), seed, 1.0, gen, true);
    let only: Option<String> = std::env::var("ONLY").ok();
    for i in 0..w.bodies.len() {
        if only.as_ref().is_some_and(|o| !o.split(',').any(|o| o == w.bodies[i].name)) {
            continue;
        }
        if let Some(l) = w.loader(i) {
            let t = std::time::Instant::now();
            let b = l().unwrap();
            eprintln!("{}: built in {:.2} s", b.name, t.elapsed().as_secs_f64());
            std::sync::Arc::make_mut(&mut w.bodies)[i] = b.into();
        }
    }
    w
}

/// Every drawn kind makes caves on each of its worlds that has a map; a player walks in at the door and reaches most of the floor;
/// every column's roof holds or lies open; and nothing is dug in a rock that is not the kind's, or by a lake or a vent.
#[test]
fn every_other_world_has_its_caves() {
    let w = bodies(3072, 5, LANDMARKS);
    let mut made: BTreeMap<&str, usize> = BTreeMap::new();
    for b in w.bodies.iter() {
        let Some(seed) = b.baked_seed() else { continue };
        for (k, kind) in CAVES.kinds.iter().enumerate().filter(|(_, k)| k.shape.drawn() && walked(b, k)) {
            // (the planets here are half their size: twice the starts)
            let dense = Kind { spacing: (kind.spacing / 2).max(24), ..kind.clone() };
            let mut out = Vec::new();
            for f in 0..6 {
                crate::caves::walk_face(b, seed, k, &dense, f, None, false, &mut out);
            }
            *made.entry(&kind.name).or_default() += out.len();
            for s in out.iter().take(12) {
                check(b, kind, s);
            }
        }
    }
    println!("{made:?}");
    // (a moon with no ground of its own yet has no caves; Mars's two are too small here, `hollows_made` sees them full size)
    let there = |k: &Kind| !k.whole() || k.bodies.iter().any(|&i| w.bodies[i].baked_seed().is_some() && w.bodies[i].radius > 100.0);
    let none: Vec<&String> = CAVES.kinds.iter().filter(|k| k.shape.drawn() && there(k) && !made.get(k.name.as_str()).is_some_and(|&n| n > 0)).map(|k| &k.name).collect();
    assert!(none.is_empty(), "no {none:?} on any world: {made:?}");
}

fn check(b: &Body, kind: &Kind, s: &System) {
    let name = format!("{} on {}", kind.name, b.name);
    let cols: BTreeMap<(i32, i32), (i32, i32)> = s.balls.iter().map(|c| {
        let at = (c.at.x as i32, c.at.y as i32);
        // one ball a column, and its neighbours' no part of it, at either end of a column's width on the warped grid
        for r in [c.r / 1.2, c.r / 0.75] {
            let c = Cave { r, ..*c };
            assert!(c.span(at.0, at.1) == s.balls.iter().find(|o| o.at == c.at).unwrap().span(at.0, at.1) && c.span(at.0 + 1, at.1).is_none(), "{name}");
        }
        (at, c.span(at.0, at.1).unwrap())
    }).collect();
    assert_eq!(cols.len(), s.balls.len(), "{name}: a ball a column");
    let top = |(i, j): (i32, i32)| b.first_air(b.col_height(s.face, i, j));
    let mut p = Probe::new(b, s.face, None, false);
    p.vents = crate::caves::vents_on(b, s.face);
    for (&at, &(lo, hi)) in &cols {
        assert!(hi >= top(at) || hi + 3 <= top(at), "{name}: a roof of {} layers", top(at) - hi);
        assert!(lo < top(at) && p.vents.iter().all(|v| (v.0 - at.0 as f64).hypot_same(v.1 - at.1 as f64) >= VENT), "{name}");
        if !kind.whole() {
            // (looked at every 2 m: a layer at a bed's edge may be the next one's)
            let other = (lo..hi.min(top(at) - 6)).filter(|&z| !kind.hosts.contains(&b.rock(b.col_rock(s.face, at.0, at.1), b.layer_r(z as f64 + 0.5) as f32, 0))).count();
            assert!(other <= 2, "{name}: {other} layers of another rock at {at:?}");
        }
    }
    let door = (s.mouths[0].0.x as i32, s.mouths[0].0.y as i32);
    let side = |(i, j): (i32, i32)| [(i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)];
    assert!(side(door).into_iter().any(|n| (top(n) - cols[&door].0).abs() <= 1), "{name}: a step down at its door");
    let mut seen = BTreeSet::from([door]);
    let mut todo = vec![door];
    while let Some(q) = todo.pop() {
        for n in side(q) {
            if cols.get(&n).is_some_and(|o| (o.0 - cols[&q].0).abs() <= 1 && o.1.min(cols[&q].1) - o.0.max(cols[&q].0) >= 2) && seen.insert(n) {
                todo.push(n);
            }
        }
    }
    println!("{name}: {:.0}% of {} columns from its first door", 100.0 * seen.len() as f64 / cols.len() as f64, cols.len());
}

/// No world of an earlier generation gets any of these.
#[test]
fn an_older_world_has_none_of_them() {
    let w = bodies(1536, 5, LANDMARKS - 1);
    for b in w.bodies.iter() {
        assert!(CAVES.kinds.iter().all(|k| !k.shape.drawn() || !walked(b, k)), "{}", b.name);
        assert!(b.caves.iter().all(|c| c.kind == Cave::BALL || !CAVES.kinds[c.kind as usize].shape.drawn()), "{}", b.name);
    }
}

/// What each kind makes on a whole system, and what its walk costs; by hand:
/// ONLY=Luna,Io N=6144 cargo test -p engine --profile play --lib hollows_made -- --ignored --nocapture.
#[test]
#[ignore]
fn hollows_made() {
    let n = std::env::var("N").ok().and_then(|v| v.parse().ok()).unwrap_or(6144);
    let w = bodies(n, 1, LANDMARKS);
    for b in w.bodies.iter() {
        let Some(seed) = b.baked_seed() else { continue };
        for (k, kind) in CAVES.kinds.iter().enumerate().filter(|(_, k)| k.shape.drawn() && walked(b, k)) {
            let t = std::time::Instant::now();
            let mut out = Vec::new();
            for f in 0..6 {
                crate::caves::walk_face(b, seed, k, kind, f, None, false, &mut out);
            }
            let s = t.elapsed().as_secs_f64();
            let mut sizes: Vec<usize> = out.iter().map(|s| s.balls.len()).collect();
            sizes.sort_unstable();
            if let Ok(dir) = std::env::var("PLANS") {
                for (q, s) in out.iter().enumerate().take(3) {
                    plan(b, s, &format!("{dir}/{} {} {q}", b.name, kind.name));
                }
            }
            println!("{} ({} columns): {} {}, columns {} in all, {:?} in the middle, {:?} at most, {:.2} s on one thread", b.name, b.n, out.len(), kind.name, sizes.iter().sum::<usize>(), sizes.get(sizes.len() / 2), sizes.last(), s);
        }
    }
}

/// A system seen from above, a pixel a column: rock black, a roofed floor blue and an open one yellow, the deeper the darker.
fn plan(b: &Body, s: &System, name: &str) {
    let at = |f: fn(f64, f64) -> f64, v: fn(&Cave) -> f64, z: f64| s.balls.iter().map(v).fold(z, f) as i32;
    let (x0, y0) = (at(f64::min, |c| c.at.x, f64::MAX) - 3, at(f64::min, |c| c.at.y, f64::MAX) - 3);
    let (w, h) = (at(f64::max, |c| c.at.x, 0.0) + 4 - x0, at(f64::max, |c| c.at.y, 0.0) + 4 - y0);
    let mut px = vec![0u8; (w * h * 3) as usize];
    for c in &s.balls {
        let (i, j) = (c.at.x as i32, c.at.y as i32);
        let ground = b.ground_r(s.face as usize, c.at.x, c.at.y);
        let (lo, hi) = c.span(i, j).unwrap();
        let v = (255.0 - 5.0 * (ground - b.layer_r(lo as f64))).clamp(50.0, 255.0) as u8;
        let o = ((i - x0 + (j - y0) * w) * 3) as usize;
        px[o..o + 3].copy_from_slice(&if b.layer_r(hi as f64) >= ground { [v, v, 40] } else { [30, v / 2, v] });
    }
    let mut f = format!("P6 {w} {h} 255\n").into_bytes();
    f.extend(px);
    std::fs::write(format!("{name}.ppm"), f).unwrap();
}
