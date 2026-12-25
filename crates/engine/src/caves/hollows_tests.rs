use super::*;
use crate::caves::{walked, CAVES};
use glam::IVec3;
use crate::world::{Block, Body, World, KIND_START, LANDMARKS};

/// The worlds of a small new system with a cave of this file's, their maps made (`World::later_map`).
fn bodies(n: i32, seed: i32, gen: u8) -> World {
    bodies_of(n, seed, gen, &std::env::var("ONLY").unwrap_or_default())
}

/// `bodies` with the maps of those named in `only` alone, by commas; all when it names none.
fn bodies_of(n: i32, seed: i32, gen: u8, only: &str) -> World {
    let mut w = World::baked_lazy(n, crate::bodies::moon_columns(n), seed, 1.0, gen, true);
    for i in 0..w.bodies.len() {
        if !only.is_empty() && !only.split(',').any(|o| o == w.bodies[i].name) {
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

/// Every drawn kind makes caves on each of its worlds that has a map; a player walks in at the door and reaches at least `FIRST` of the floor;
/// every column's roof holds or lies open; and nothing is dug in a rock that is not the kind's, or by a lake or a vent.
#[test]
fn every_other_world_has_its_caves() {
    let mut w = bodies(3072, 5, LANDMARKS);
    let (old, _) = made_on(&w);
    // (the ground is the same from there on: the caves alone are asked again)
    for b in std::sync::Arc::make_mut(&mut w.bodies).iter_mut() {
        if b.baked_seed().is_some() {
            std::sync::Arc::get_mut(b).expect("no other holds it").gen = KIND_START;
        }
    }
    let (new, systems) = made_on(&w);
    assert!(old > 20, "{old} pieces of roof hung in the air");
    assert_eq!(new, 0, "pieces of roof that nothing holds, in {systems} caves");
}

/// The pieces of roof with nothing to hold them, of the caves of these systems on one face: rock over a cave that joins, side by side,
/// neither rock that goes down nor a roof that does.
fn floating(b: &Body, face: u8, systems: &[System]) -> usize {
    let mut cols: BTreeMap<(i32, i32), Vec<(i32, i32)>> = BTreeMap::new();
    for c in systems.iter().filter(|s| s.face == face).flat_map(|s| &s.balls) {
        let at = (c.at.x as i32, c.at.y as i32);
        cols.entry(at).or_default().extend(c.span(at.0, at.1));
    }
    // each column's rock, from below: the first of it goes down for ever
    let mut rock: BTreeMap<(i32, i32), Vec<(i32, i32)>> = BTreeMap::new();
    for (&at, air) in &mut cols {
        air.sort_unstable();
        let (top, mut from, mut out) = (b.first_air(b.col_height(face, at.0, at.1)), i32::MIN, Vec::new());
        for &(lo, hi) in air.iter() {
            if from == i32::MIN || lo > from {
                out.push((from, lo.min(top)));
            }
            from = from.max(hi);
        }
        out.push((from, top));
        rock.insert(at, out.into_iter().filter(|r| r.0 < r.1).collect());
    }
    let (mut seen, mut pieces) = (BTreeSet::new(), 0);
    for (&at, own) in &rock {
        for &r in own.iter().filter(|r| r.0 != i32::MIN) {
            if !seen.insert((at, r)) {
                continue;
            }
            let (mut todo, mut held) = (vec![(at, r)], false);
            while let Some(((i, j), r)) = todo.pop() {
                for n in [(i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)] {
                    match rock.get(&n) {
                        None => held |= r.0 < b.first_air(b.col_height(face, n.0, n.1)),
                        Some(v) => for &o in v.iter().filter(|o| o.0 < r.1 && r.0 < o.1) {
                            held |= o.0 == i32::MIN;
                            if o.0 != i32::MIN && seen.insert((n, o)) {
                                todo.push((n, o));
                            }
                        },
                    }
                }
            }
            pieces += !held as usize;
        }
    }
    pieces
}

/// Every kind's caves on `w`, each looked over (`check`): the loose pieces of roof in them, and how many caves there are.
fn made_on(w: &World) -> (usize, usize) {
    let mut made: BTreeMap<&str, usize> = BTreeMap::new();
    let mut loose = 0;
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
            loose += (0..6).map(|f| floating(b, f, &out)).sum::<usize>();
            for s in out.iter() {
                check(b, kind, s);
            }
        }
    }
    println!("{made:?}");
    // (a moon with no ground of its own yet has no caves; Mars's two are too small here, and Titan's ice volcanoes, which erupt since they are
    // marked and keep caves off their mouths: `hollows_made` sees them full size, 16 tubes on Titan at 12288)
    let there = |k: &Kind| k.name != "cold lava tube" && (!k.whole() || k.bodies.iter().any(|&i| w.bodies[i].baked_seed().is_some() && w.bodies[i].radius > 100.0));
    let none: Vec<&String> = CAVES.kinds.iter().filter(|k| k.shape.drawn() && there(k) && !made.get(k.name.as_str()).is_some_and(|&n| n > 0)).map(|k| &k.name).collect();
    assert!(none.is_empty() || std::env::var("ONLY").is_ok(), "no {none:?} on any world: {made:?}");
    (loose, made.values().sum())
}

/// No formation of ice or stone hangs over the slope it stands on: every column of its foot goes into the ground there.
#[test]
fn a_formation_stands_in_its_slope() {
    let hang = |gen: u8| {
        let w = bodies_of(1536, 5, gen, "Rhea,Luna,Callisto,Europa");
        let (mut stood, mut hung) = (0, 0);
        for b in w.bodies.iter().filter(|b| b.baked_seed().is_some() && b.sea.is_none()) {
            let spots = b.n / crate::biomes::SPACING;
            for (cx, cy) in (2..spots - 2).flat_map(|x| (2..spots - 2).map(move |y| (x, y))) {
                let Some(f) = b.candidate(2, cx, cy) else { continue };
                let p = &crate::biomes::ROWS.plants[f.plant];
                assert!(p.shape.stone(), "{} on {}", p.name, b.name);
                let on = |c: i32| (0..b.n).contains(&c);
                stood += 1;
                let hollow = p.foot(f.h, f.v).iter().any(|&(x, y)| on(f.i + x) && on(f.j + y) && b.col_caves(2, f.i + x, f.j + y).iter().any(|&(lo, hi)| lo < f.z + 1 && hi > f.z));
                assert!(gen < KIND_START || !hollow, "{} on {} stands in a cave", p.name, b.name);
                hung += p.foot(f.h, f.v).iter().any(|&(x, y)| on(f.i + x) && on(f.j + y) && b.first_air(b.col_height(2, f.i + x, f.j + y)) < f.z) as usize;
            }
        }
        (stood, hung)
    };
    let (old, new) = (hang(LANDMARKS), hang(KIND_START));
    println!("{old:?} then {new:?}");
    assert!(old.1 > 0 && new.0 > old.0 / 2 && new.1 == 0, "(stood, hung): {old:?}, then {new:?}");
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
        assert!(lo < top(at) && p.vents.iter().all(|v| (v.0 - at.0 as f64).hypot_same(v.1 - at.1 as f64) >= v.2), "{name}");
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
    let share = seen.len() as f64 / cols.values().filter(|c| c.1 - c.0 >= ROOM).count() as f64;
    assert!(share >= FIRST, "{name}: {:.0}% of {} columns walked from its first door", 100.0 * share, cols.len());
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

/// Where to stand for a picture of each world's caves: the longest look with the most growing in it and daylight ahead; by hand:
/// ONLY=Io N=3072 SEED=1337 cargo test -p engine --profile play --lib hollow_views -- --ignored --nocapture prints
/// `run=stand` arguments for `planet=N seed=SEED`.
#[test]
#[ignore]
fn hollow_views() {
    let num = |k: &str, d: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let w = bodies(num("N", 3072), num("SEED", 1337), LANDMARKS);
    for (bi, b) in w.bodies.iter().enumerate() {
        let Some(seed) = b.baked_seed() else { continue };
        for (k, kind) in CAVES.kinds.iter().enumerate().filter(|(_, k)| k.shape.drawn() && walked(b, k)) {
            let mut out = Vec::new();
            for f in 0..6 {
                crate::caves::walk_face(b, seed, k, kind, f, None, false, &mut out);
            }
            let mut best: Vec<(f64, String)> = Vec::new();
            for s in out.iter().take(10) {
                let cols: BTreeMap<(i32, i32), (i32, i32)> = s.balls.iter().map(|c| { let at = (c.at.x as i32, c.at.y as i32); (at, c.span(at.0, at.1).unwrap()) }).collect();
                let at = |p: DVec3| { let c = w.block_at(p); (c.body as usize == bi && c.face == s.face).then(|| cols.get(&(c.pos.x, c.pos.y)).filter(|o| c.pos.z >= o.0 && c.pos.z < o.1).map(|o| b.layer_r(o.1 as f64) >= b.ground_r(s.face as usize, c.pos.x as f64 + 0.5, c.pos.y as f64 + 0.5))).flatten() };
                let mut top = (0.0, String::new());
                for (&(i, j), &(lo, hi)) in cols.iter().step_by(1 + cols.len() / 60).filter(|c| c.1 .1 - c.1 .0 >= 3) {
                    let foot = w.block_centre(Block { body: bi as _, face: s.face, pos: IVec3::new(i, j, lo) });
                    let up = (foot - b.centre).normalize();
                    let eye = foot + up * 1.2;
                    let ahead = { let r = if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y }; (r - up * r.dot(up)).normalize() };
                    for turn in (0..360).step_by(20) {
                        let look = |a: f64, e: f64| { let a = (turn as f64 + a).to_radians(); (ahead * a.cos() + up.cross(ahead) * a.sin() + up * e).normalize() };
                        let (mut score, mut grown) = (0.0, BTreeSet::new());
                        for a in [-30.0, -15.0, 0.0, 15.0, 30.0] {
                            for e in [-0.15, 0.0, 0.2, 0.45] {
                                let d = look(a, e);
                                let mut n = 1;
                                while n < 60 && at(eye + d * n as f64).is_some_and(|sky| !sky || n < 4) { n += 1 }
                                // (daylight at the look's end is a fine thing, once)
                                score += (n as f64).sqrt() * 2.0 + if (6..25).contains(&n) && at(eye + d * n as f64) == Some(true) { 12.0 } else { 0.0 };
                                let hit = w.block_at(eye + d * (n as f64 - 1.0)).pos;
                                for (x, y) in (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y))) {
                                    grown.extend(b.grown(s.face, hit.x + x, hit.y + y).into_iter().filter(|_| n < 30).map(|g| (g.at.to_array(), g.th.row)));
                                }
                            }
                        }
                        // (a lamp near by lights the picture, and so does a hole in the roof)
                        let lamps = grown.iter().filter(|g| crate::clutter::CLUTTER[g.1].cave.as_ref().is_some_and(|c| c.light != [0.0; 3])).map(|g| (w.block_centre(Block { body: bi as _, face: s.face, pos: IVec3::from_array(g.0) }) - eye).length()).filter(|d| (3.0..9.0).contains(d)).count();
                        score += [0.0, 90.0, 130.0][lamps.min(2)];
                        let kinds: BTreeSet<usize> = grown.iter().map(|g| g.1).collect();
                        score += (grown.len() as f64).min(40.0) + 8.0 * kinds.len() as f64;
                        if score > top.0 {
                            let names: Vec<&str> = kinds.iter().map(|&r| crate::clutter::CLUTTER[r].name.as_str()).collect();
                            top = (score, format!("body={bi} at={:.6},{:.6},{:.6} eye={:.2} yaw={turn} # {} high, {} things {names:?}", up.x, up.y, up.z, (eye - b.centre).length() - b.top(up), hi - lo, grown.len()));
                        }
                    }
                }
                best.push(top);
            }
            best.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (q, s) in best.iter().take(2) {
                println!("{} | {} | {q:.0}: {s}", b.name, kind.name);
            }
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
