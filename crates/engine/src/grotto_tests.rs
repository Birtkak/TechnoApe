use super::*;
use crate::clutter::{thing_at, Still, VEGETATION};
use std::collections::{BTreeMap, BTreeSet};

fn world() -> World {
    World::baked(1536, crate::bodies::moon_columns(1536), 7)
}

/// Every footprint with a cave of body `b`, in a fixed order.
fn footprints(b: &Body) -> Vec<(u8, i32, i32)> {
    let mut out: Vec<_> = b.caves.iter().map(|c| (c.face, (c.at.x.floor() as i32).div_euclid(CS), (c.at.y.floor() as i32).div_euclid(CS))).collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn all(b: &Body, step: usize) -> Vec<(u8, Grown)> {
    footprints(b).into_iter().step_by(step).flat_map(|(f, x, y)| b.cave_columns(f, x, y).into_iter().flat_map(move |c| b.grown(f, c.x, c.y)).map(move |g| (f, g))).collect()
}

/// What grows stands in the open air of a roofed cave on rock of its row's, one thing a cell, and the same again when asked
/// again; dripstone, crystals and a patch's heart are all met on Terra, and nothing alive on Luna.
#[test]
fn what_grows_stands_on_its_rock() {
    let w = world();
    let mut met: [BTreeMap<&str, usize>; 2] = Default::default();
    for (bi, met) in met.iter_mut().enumerate() {
        let b = &w.bodies[bi];
        let got = all(b, 3);
        let mut cells = BTreeSet::new();
        for (f, g) in &got {
            let row = &CLUTTER[g.th.row];
            let c = row.cave.as_ref().unwrap();
            *met.entry(row.name.as_str()).or_default() += 1;
            assert!(cells.insert((*f, g.at.to_array())), "two things in {g:?}");
            assert_eq!(b.generated(*f, g.at), crate::blocks::AIR, "{} in the open: {g:?}", row.name);
            let on = b.generated(*f, g.on);
            assert!(crate::blocks::BLOCKS.solid(on) && (row.on.is_empty() || row.on.contains(&on)), "{} on {on}: {g:?}", row.name);
            let side = g.on - g.at;
            assert_eq!(side, match c.at { At::Floor => -IVec3::Z, At::Roof => IVec3::Z, At::Wall => IVec3::new(side.x, side.y, 0) }, "{}", row.name);
            assert_eq!(side.length_squared(), 1);
            assert!(g.at.z < b.first_air(b.col_height(*f, g.at.x, g.at.y)), "under the ground");
            assert!(c.bodies.is_empty() || c.bodies.contains(&b.name), "{} on {}", row.name, b.name);
        }
        assert_eq!(got, all(b, 3), "asked again");
    }
    println!("{met:#?}");
    assert!(["stalactite", "long stalactite", "stalagmite", "lava drip", "glowing fungus", "great glowing fungus", "bracket fungus"].iter().all(|n| met[0].contains_key(n)), "{met:?}");
    assert!(met[0].keys().any(|n| n.starts_with("roof ")) && met[0].keys().any(|n| n.starts_with("wall ")), "{met:?}");
    assert!(met[1].keys().all(|n| !n.contains("fungus") && !n.contains("stalac")), "Luna's: {:?}", met[1]);
}

/// The mesh draws exactly what a click reaches: what grows by `at`, less what was taken and what an edit in its cells took.
#[test]
fn the_mesh_draws_what_a_click_reaches() {
    let mut w = world();
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let pal = crate::palette::Palette::parse(include_str!("../../../data/palette.toml")).unwrap();
    let still = Still::load(&data.join("models"), &data.join("plants"), &pal).0;
    let b = w.bodies[0].clone();
    let (f, x, y) = footprints(&b).into_iter().find(|&(f, x, y)| b.cave_columns(f, x, y).iter().flat_map(|c| b.grown(f, c.x, c.y)).filter(|g| g.at.z % CS != 0 && g.at.z % CS != CS - 1).count() > 40).expect("a footprint where much grows");
    let things: Vec<Grown> = b.cave_columns(f, x, y).iter().flat_map(|c| b.grown(f, c.x, c.y)).collect();
    let cell = |p: IVec3| Block { body: 0, face: f, pos: p };
    let drawn = |w: &World, taken: &[(IVec3, u32)]| -> BTreeSet<[i32; 3]> {
        let zs: BTreeSet<i32> = things.iter().map(|g| g.at.z.div_euclid(CS)).collect();
        zs.into_iter()
            .flat_map(|z| {
                let key = Key { body: 0, face: f, level: 0, pos: IVec3::new(x, y, z) };
                // the edits as a mesh job has them: the chunk's padded cells
                let base = key.pos * CS - 1;
                let edits: Vec<(u32, u16)> = (0..(P * P * P) as i32).filter_map(|k| Some((k as u32, w.edit(cell(base + IVec3::new(k % P as i32, k / P as i32 % P as i32, k / (P * P) as i32)))?))).collect();
                quads(&b, key, &edits, &still, 0, taken).into_iter().map(move |[lo, _]| (key.pos * CS + IVec3::new((lo & 63) as i32, (lo >> 6 & 63) as i32, (lo >> 12 & 63) as i32)).to_array())
            })
            .collect()
    };
    let reached = |w: &World| -> BTreeSet<[i32; 3]> { things.iter().filter(|g| thing_at(w, cell(g.at), 0.0, VEGETATION[2], false, |_, _| true) == Some(g.th)).map(|g| g.at.to_array()).collect() };
    let whole: BTreeSet<[i32; 3]> = things.iter().map(|g| g.at.to_array()).collect();
    assert_eq!(drawn(&w, &[]), whole);
    assert_eq!(reached(&w), whole);
    // one taken is not drawn, and a later year brings back only what regrows
    let g = things[0];
    assert!(!drawn(&w, &[(g.at, 0)]).contains(&g.at.to_array()));
    // a dig in the rock of one, a block in the cell of another
    let (dug, filled) = (things[1], things[things.len() / 2]);
    w.set_block(cell(dug.on), crate::blocks::AIR);
    w.set_block(cell(filled.at), crate::blocks::BLOCKS.id("planks"));
    let left = drawn(&w, &[]);
    assert!(!left.contains(&dug.at.to_array()) && !left.contains(&filled.at.to_array()) && left.len() < whole.len(), "{} of {}", left.len(), whole.len());
    assert_eq!(left, reached(&w));
}

/// A patch gives one lamp, at its heart, until that is taken or dug away; no two stand so close that more than a few reach
/// one place (past three, the rays of a surface's lamps leave a hard line); none for an eye high over the ground.
#[test]
fn a_patch_is_lit_by_its_heart_alone() {
    let mut w = world();
    let b = w.bodies[0].clone();
    let seed = b.baked_seed().unwrap();
    let hearts: Vec<Block> = footprints(&b).into_iter().filter_map(|(f, x, y)| Some(Block { body: 0, face: f, pos: b.grotto_spots(seed, f, x, y)[1]? })).filter(|&h| at(&w, h).is_some_and(|t| CLUTTER[t.row].name == "great glowing fungus")).collect();
    assert!(hearts.len() > 20, "{} patches", hearts.len());
    let lamps = |w: &World, eye: DVec3, lies: bool| {
        let mut out = Vec::new();
        w.grotto_lamps(&vec![eye; w.bodies.len()], 48.0, |_, _| lies, &mut out);
        out
    };
    let mut most = 0;
    for &h in &hearts {
        let c = w.block_centre(h);
        let l = lamps(&w, c, true);
        assert!(l.iter().any(|l| l.1 == c), "{h:?} is lit");
        most = most.max(l.iter().filter(|l| l.1.distance(c) < 24.0).count());
        assert!(lamps(&w, c, false).is_empty(), "all taken");
    }
    println!("{} patches in {} footprints, at most {most} lamps within 24 m of one", hearts.len(), footprints(&b).len());
    assert!(most <= 3, "{most} lamps reach one place");
    let c = w.block_centre(hearts[0]);
    let up = (c - b.centre).normalize();
    assert!(lamps(&w, b.centre + up * (b.height(up) + 8.0), true).iter().all(|l| l.1 != c), "not from over the ground");
    w.set_block(hearts[0], crate::blocks::BLOCKS.id("planks"));
    assert!(lamps(&w, c, true).iter().all(|l| l.1 != c), "a block in its place");
}

/// A model drawn standing is turned, never mirrored: a roof's hangs from the top of its cell, a wall's stands out of +x.
#[test]
fn a_standing_model_hangs_and_leans_out() {
    let cave = |at: At| Cave { at, way: Way::Pocket, share: 1.0, tall: 1, deep: 0.0, bodies: vec![], light: [0.0; 3], wet: false, under: 0.0, rooted: false, model: Some("x".into()) };
    let v = glam::Vec3::new;
    // a face at the foot, edges along x and up
    let face = vec![([v(0.5, 0.0, 0.5), v(0.1, 0.0, 0.0), v(0.0, 0.4, 0.0)], [0, 0, 1, 1])];
    for (at, foot, up) in [(At::Floor, v(0.5, 0.0, 0.5), v(0.0, 0.4, 0.0)), (At::Roof, v(0.5, 1.0, 0.5), v(0.0, -0.4, 0.0)), (At::Wall, v(1.0, 0.5, 0.5), v(-0.4, 0.0, 0.0))] {
        let [o, u, w] = cave(at).turned(face.clone())[0].0;
        assert!((o - foot).length() < 1e-6 && (w - up).length() < 1e-6, "{at:?}: {o} {w}");
        let n = cave(at).turned(vec![([v(0.0, 0.0, 0.0), v(0.0, 0.0, 1.0), v(0.0, 0.0, 0.0)], [0; 4])])[0].0[1];
        assert!((u.cross(w).normalize() - n).length() < 1e-5, "{at:?} is not mirrored");
    }
}

#[test]
fn a_broken_row_is_refused() {
    let row = |cave: &str| crate::clutter::parse(&format!("[[clutter]]\nname = \"x\"\nkind = \"pickup\"\non = []\ncave = {{ {cave} }}\n"));
    assert!(row("at = \"roof\", way = \"drip\", share = 0.5").is_ok());
    for bad in ["at = \"roof\", way = \"drip\", share = 1.5", "at = \"wall\", way = \"drip\", share = 0.5", "at = \"floor\", way = \"heart\", share = 1.0", "at = \"floor\", way = \"patch\", share = 1.0, light = [0.1, 0.1, 0.1]", "at = \"floor\", way = \"patch\", share = 1.0, bodies = [\"Moon\"]", "at = \"floor\", way = \"patch\", share = 1.0, tall = 3"] {
        assert!(row(bad).is_err(), "{bad}");
    }
}

/// What the caves' growth costs a chunk's mesh job, and where to stand to see it; by hand:
/// cargo test -p engine --release --lib grotto_cost -- --ignored --nocapture.
#[test]
#[ignore]
fn grotto_cost() {
    let w = world();
    for b in w.bodies.iter().filter(|b| !b.caves.is_empty()) {
        let seed = b.baked_seed().unwrap();
        let f = footprints(b);
        let t = std::time::Instant::now();
        let (mut n, mut cols) = (0, 0);
        for &(f, x, y) in &f {
            for c in b.cave_columns(f, x, y) {
                n += b.grown(f, c.x, c.y).len();
                cols += 1;
            }
        }
        println!("{}: {} footprints, {cols} columns, {n} things, {:.0} us a footprint", b.name, f.len(), t.elapsed().as_secs_f64() * 1e6 / f.len() as f64);
        for (k, what) in ["pocket", "patch"].iter().enumerate() {
            for &(f, x, y) in f.iter() {
                let Some(s) = b.grotto_spots(seed, f, x, y)[k] else { continue };
                let g: Vec<&str> = (-3..=3).flat_map(|i| (-3..=3).map(move |j| (i, j))).flat_map(|(i, j)| b.grown(f, s.x + i, s.y + j)).map(|g| CLUTTER[g.th.row].name.as_str()).collect();
                let kind = b.caves.iter().filter(|c| c.face == f).min_by(|p, q| p.at.distance(s.as_dvec3()).total_cmp(&q.at.distance(s.as_dvec3()))).map_or("", |c| crate::caves::CAVES.kinds.get(c.kind as usize).map_or("ball", |k| k.name.as_str()));
                let room = b.col_caves(f, s.x, s.y).iter().find(|r| (r.0..r.1).contains(&s.z)).map_or(0, |r| r.1 - r.0);
                println!("{what} {} face {f} {s} in a {kind}, {room} high, {} things: {}", b.name, g.len(), g.iter().collect::<BTreeSet<_>>().iter().take(4).map(|s| s.to_string()).collect::<Vec<_>>().join(", "));
            }
        }
    }
}

/// Where to stand to see the most of it, one line of `run=stand` arguments a kind of cave; by hand, as `grotto_cost`:
/// PLANET=1536 SEED=1337 cargo test -p engine --release --lib grotto_views -- --ignored --nocapture.
#[test]
#[ignore]
fn grotto_views() {
    let num = |k: &str, d: i32| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let (n, seed) = (num("PLANET", 1536), num("SEED", 1337));
    let w = World::baked_warp(n, crate::bodies::moon_columns(n), seed, 0.0, crate::world::GENERATION);
    for (bi, b) in w.bodies.iter().enumerate().filter(|(_, b)| !b.caves.is_empty()) {
        let mut best: BTreeMap<(&str, usize), (usize, String)> = BTreeMap::new();
        for (f, x, y) in footprints(b) {
            let things: Vec<(DVec3, usize)> = b.cave_columns(f, x, y).iter().flat_map(|c| b.grown(f, c.x, c.y)).map(|g| (w.block_centre(Block { body: bi as _, face: f, pos: g.at }), g.th.row)).collect();
            if things.len() < 12 {
                continue;
            }
            let air = |p: DVec3| { let c = w.block_at(p); c.body as usize == bi && b.generated(c.face, c.pos) == crate::blocks::AIR };
            for c in b.cave_columns(f, x, y).into_iter().step_by(7) {
                for r in b.col_caves(f, c.x, c.y).iter().filter(|r| r.1 - r.0 >= 3) {
                    let foot = w.block_centre(Block { body: bi as _, face: f, pos: IVec3::new(c.x, c.y, r.0) });
                    let up = (foot - b.centre).normalize();
                    let eye = foot + up * 1.2;
                    if !air(eye) {
                        continue;
                    }
                    let ahead = { let r = if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y }; (r - up * r.dot(up)).normalize() };
                    let seen: Vec<(DVec3, usize)> = things.iter().filter(|t| { let d = t.0 - eye; (2.0..12.0).contains(&d.length()) && (1..(d.length() * 2.0) as i32 - 1).all(|k| air(eye + d.normalize() * k as f64 * 0.5)) }).copied().collect();
                    // (a lake's water in sight counts too, under its own line)
                    let lake: Vec<DVec3> = (-9..=9).flat_map(|a| (-9..=9).map(move |k| (c.x + a, c.y + k))).filter_map(|(i, j)| Some((i, j, b.pool(f, i, j)?.1))).map(|(i, j, l)| w.block_centre(Block { body: bi as _, face: f, pos: IVec3::new(i, j, l) })).filter(|p| { let d = *p - eye; d.length() > 2.0 && (1..(d.length() * 2.0) as i32).all(|k| air(eye + d.normalize() * k as f64 * 0.5)) }).collect();
                    for turn in (0..360).step_by(30) {
                        let a = (turn as f64).to_radians();
                        let fwd = ahead * a.cos() + up.cross(ahead) * a.sin();
                        let inn: Vec<usize> = seen.iter().filter(|t| (t.0 - eye).normalize().dot(fwd) > 0.75).map(|t| t.1).collect();
                        let kinds: BTreeSet<usize> = inn.iter().copied().collect();
                        let near = b.caves.iter().filter(|c| c.face == f).min_by(|p, q| p.at.distance(IVec3::new(c.x, c.y, r.0).as_dvec3()).total_cmp(&q.at.distance(IVec3::new(c.x, c.y, r.0).as_dvec3())));
                        let kind = near.map_or("", |c| crate::caves::CAVES.kinds.get(c.kind as usize).map_or("ball", |k| k.name.as_str()));
                        let shore = lake.iter().filter(|p| (**p - eye).normalize().dot(fwd) > 0.75).count();
                        for (kind, score) in [((kind, 0), inn.len() + 4 * kinds.len()), (("a lake", (x + y) as usize % 8), if shore > 12 { 2 * shore + inn.len().min(30) + 4 * kinds.len() } else { 0 })] {
                            let at = best.entry(kind).or_default();
                            if score <= at.0 {
                                continue;
                            }
                            let names: BTreeSet<&str> = kinds.iter().map(|&k| CLUTTER[k].name.as_str()).collect();
                            *at = (score, format!("body={bi} at={:.6},{:.6},{:.6} eye={:.2} yaw={turn} # {} things: {names:?}", up.x, up.y, up.z, (eye - b.centre).length() - b.top(up), inn.len()));
                        }
                    }
                }
            }
        }
        for ((k, _), (_, s)) in best {
            println!("{} {k}: {s}", b.name);
        }
    }
}
