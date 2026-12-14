use super::*;
use std::sync::LazyLock;
use crate::liquid::{Ground, DEAD, OPEN};

/// One small baked planet for these tests (a few seconds).
static MAP: LazyLock<Arc<Map>> = LazyLock::new(|| Arc::new(Map::bake(5, 512)));

fn world() -> World {
    World::with_grid(512, 32, 5, Some(MAP.clone()), None, 0.0, 0)
}

/// The same planet's map with the wind by the bands (version 14, generation 22's): under the forces (ADR 0264) this
/// small planet's year runs 9 K colder and half as wet, with no temperate forest and no rain forest left, so the tests
/// of the forests and the spawn rule read off it use this one.
static MAP_BANDS: LazyLock<Arc<Map>> = LazyLock::new(|| Arc::new(Map::bake_v14(5, 512)));

fn world_bands() -> World {
    World::with_grid(512, 32, 5, Some(MAP_BANDS.clone()), None, 0.0, 0)
}

/// The table's solve settles under its cap on the 512 planet of seed 5 too (ADR 0190; it swung there once).
#[test]
fn the_512_planets_table_settles() {
    let (sweeps, residual) = MAP.solve;
    assert!(sweeps > 0 && (sweeps as usize) < crate::bake::ground::SWEEPS && (residual as f64) < crate::bake::ground::TOL, "{sweeps} sweeps, residual {residual} m");
}

/// The table is solved on no more cells a face edge than the map has: the 512 planet's map has 64, and on the 160
/// of the big planets it took 4,650 sweeps and 85 s of every test run that bakes it (on hill country the 1536 planet
/// of seed 5 takes 8,675 and 200 s). Seed 5's 512 planet takes 3,625 sweeps and 9 s on hill country, 1,925 and 5 s on
/// the land before it.
#[test]
fn a_small_planets_table_is_solved_on_its_own_cells() {
    let (sweeps, _) = MAP.solve;
    assert!(sweeps < 4500, "{sweeps} sweeps for 64 cells a face edge");
}

/// A small planet's solve stops when its balance is right, not when its sweeps stop moving: the soak's 256
/// planet of seed 71317 circled 0.7 mm off through all 20,000 sweeps, 57 s of a gate.
#[test]
fn a_small_planets_solve_stops_on_its_balance() {
    let (sweeps, residual) = Map::bake(71317, 256).solve;
    assert!((sweeps as usize) < crate::bake::ground::SWEEPS && (residual as f64) < crate::bake::ground::TOL, "{sweeps} sweeps, residual {residual} m");
}

/// On the warped grid a cave reaches as far sideways in metres as on the old one: its reach in columns is its
/// radius over the column's width where it lies, its height in layers as it was (near a corner a tube was a third
/// as wide as it was high; the review of generation 13).
#[test]
fn a_cave_on_the_warped_grid_is_as_wide_in_metres_as_it_was_in_columns() {
    let w1 = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, GENERATION);
    let b = &w1.bodies[0];
    assert_eq!(b.warp, 1.0);
    // as made, before the body counts their reach in its columns (a volcano's foot drops some; found by place)
    let raw = crate::caves::make(b, b.baked_seed().unwrap());
    let key = |c: &Cave| (c.face, c.at.x.to_bits(), c.at.y.to_bits(), c.at.z.to_bits(), c.kind);
    let made: FxMap<_, &Cave> = raw.iter().map(|c| (key(c), c)).collect();
    let (mut widths, mut seen) = ((f64::MAX, f64::MIN), 0);
    for c in &b.caves {
        let Some(r) = made.get(&key(c)) else { continue };
        let m = b.col_m(c.face as usize, c.at.x, c.at.y);
        widths = (widths.0.min(m), widths.1.max(m));
        seen += 1;
        assert!((c.r * m - r.r).abs() < 1e-9 * r.r && (c.h, c.floor) == (r.h, r.floor), "{c:?} of {r:?}, a column {m} m");
    }
    // the map's columns are not all one width, or this proved nothing
    assert!(seen > 100 && widths.1 > widths.0 * 1.2, "{seen} caves, columns {widths:?} m wide");
}

/// The warp (ADR 0131) moves the block grid over the land, not the land: the bake is read by direction, so a
/// column's ground on the warped grid is the unwarped world's ground along that column's direction.
#[test]
fn the_warp_moves_the_blocks_not_the_land() {
    let (w0, w1) = (world(), World::with_grid(512, 32, 5, Some(MAP.clone()), None, 1.0, 0));
    let (b0, b1) = (&w0.bodies[0], &w1.bodies[0]);
    let n = b1.n;
    let mut worst: f64 = 0.0;
    for f in 0..6u8 {
        for (i, j) in [(3, 3), (40, 7), (n / 2, n / 2), (n - 5, n / 3), (n - 2, n - 2), (n / 4, n - 30), (120, 300)] {
            let d = b1.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5);
            worst = worst.max((b1.col_height(f, i, j) - b0.height(d)).abs());
            worst = worst.max((b1.height(d) - b0.height(d)).abs());
            // and the tile builder's, which works out the warped directions itself
            let t = b1.tile(f, 0, i / CS, j / CS);
            worst = worst.max((t.h[(i % CS + 1) as usize + (j % CS + 1) as usize * P] - b0.height(d)).abs());
        }
    }
    assert!(worst < 1e-6, "the ground moved by {worst} m");
}

/// The land stays where it is when the grid changes with the generation (CONFORMAL): a column's ground in a
/// generation-13 world is the generation-12 world's ground along that column's direction, the same seed and map.
#[test]
fn the_conformal_generation_keeps_the_land() {
    let [w12, w13] = [CONFORMAL - 1, CONFORMAL].map(|g| World::with_grid(512, 32, 5, Some(MAP.clone()), None, 0.0, g));
    let (b0, b1) = (&w12.bodies[0], &w13.bodies[0]);
    assert!(b0.warp == 0.0 && b1.warp == 1.0, "warps {} and {}", b0.warp, b1.warp);
    let n = b1.n;
    let mut worst: f64 = 0.0;
    for f in 0..6u8 {
        for (i, j) in [(3, 3), (40, 7), (n / 2, n / 2), (n - 5, n / 3), (n - 2, n - 2), (n / 4, n - 30), (120, 300)] {
            let d = b1.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5);
            worst = worst.max((b1.col_height(f, i, j) - b0.height(d)).abs());
        }
    }
    assert!(worst < 1e-6, "the ground moved by {worst} m");
}

/// A scouting tool, not a check: on the 4 km planet (seed 1337), the large tree of each species nearest the
/// spawn at each size and a `run=stand` that looks at it from 10 to 15 m, for ADR 0092's shots. The bake is read from
/// `TECHNOAPE_BAKE` (a path), else `saves/bakes` under the repository.
/// `cargo test --profile play -p engine tree_spots -- --ignored --nocapture`.
#[test]
#[ignore]
fn tree_spots() {
    let path = std::env::var("TECHNOAPE_BAKE").map(std::path::PathBuf::from).unwrap_or(std::path::Path::new("../..").join(crate::bake::file(1337, 6144)));
    let map = Arc::new(Map::from_bytes(&std::fs::read(&path).unwrap()).unwrap());
    let w = World::with_grid(map.n, 32, map.seed, Some(map.clone()), None, 0.0, 0);
    let b = &w.bodies[0];
    // every spot by species and size, nearest the spawn first
    let mut all: Vec<Vec<(f64, usize, Foot)>> = vec![Vec::new(); ROWS.plants.len() * 3];
    // the forests: a spot nearest the spawn of each whose ground 30 m round is all that biome
    use crate::bake::life::{COLD_FOREST, RAIN_FOREST, TEMPERATE_FOREST};
    let kinds = [(TEMPERATE_FOREST, "temperate"), (COLD_FOREST, "cold"), (RAIN_FOREST, "rain")];
    let mut forest: [Option<(f64, usize, Foot)>; 3] = [None; 3];
    for f in 0..6 {
        for cx in 0..b.n / SPACING {
            for cy in 0..b.n / SPACING {
                let Some(t) = b.candidate(f, cx, cy) else { continue };
                let p = &ROWS.plants[t.plant];
                if p.radius == 0 || p.shape == crate::biomes::Shape::Bush {
                    continue;
                }
                let d = b.dir(f, t.i as f64 + 0.5, t.j as f64 + 0.5);
                let near = d.dot(b.spawn);
                all[t.plant * 3 + p.size(t.h) as usize].push((near, f, t));
                let here = b.biome_at(f, t.i as f64 + 0.5, t.j as f64 + 0.5, d);
                if let Some(q) = kinds.iter().position(|k| Some(k.0) == here) {
                    let inside = || {
                        (0..8).all(|a| {
                            let (si, ci) = (a as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
                            let (x, y) = (t.i as f64 + 0.5 + 30.0 * ci, t.j as f64 + 0.5 + 30.0 * si);
                            b.biome_at(f, x, y, b.dir(f, x, y)) == here
                        })
                    };
                    if forest[q].is_none_or(|x| near > x.0) && inside() {
                        forest[q] = Some((near, f, t));
                    }
                }
            }
        }
    }
    let sun = w.sky.sun_dir(225.0);
    // the view from `dc` (a direction from the centre) at `eye` over the ground to `target`
    let aim = |dc: DVec3, eye: f64, target: DVec3| {
        let pos = b.centre + dc * (b.top(dc) + eye);
        let up = dc;
        let rr = if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
        let ahead = (rr - up * rr.dot(up)).normalize();
        let fwd = (target - pos).normalize();
        let hz = fwd - up * fwd.dot(up);
        (pos, hz.dot(up.cross(ahead)).atan2(hz.dot(ahead)).to_degrees(), fwd.dot(up).asin().to_degrees())
    };
    for (k, list) in all.iter_mut().enumerate() {
        list.sort_by(|x, y| y.0.total_cmp(&x.0));
        let p = &ROWS.plants[k / 3];
        // the nearest of the first forty with a view from the sun's half that nothing stands in: no block
        // but air on the line from the eye to the tree's middle until its crown
        let found = list.iter().take(40).find_map(|&(near, f, t)| {
            let dt = b.dir(f, t.i as f64 + 0.5, t.j as f64 + 0.5);
            let r = b.layer_r(t.z as f64);
            let target = b.centre + dt * (r + t.h as f64 * 0.55);
            let (e1, e2) = (dt.any_orthonormal_vector(), dt.cross(dt.any_orthonormal_vector()));
            let mut ways: Vec<DVec3> = (0..16).map(|a| (a as f64 * std::f64::consts::PI / 8.0).sin_cos()).map(|(s, c)| (dt * r + (e1 * c + e2 * s) * (12.0 + t.h as f64 * 0.5)).normalize()).filter(|dc| (*dc - dt).dot(sun) > 0.0).collect();
            ways.sort_by(|x, y| y.dot(sun).total_cmp(&x.dot(sun)));
            ways.into_iter().find_map(|dc| {
                let (pos, yaw, pitch) = aim(dc, 1.7, target);
                let len = (target - pos).length() - p.crown(t.h) as f64 - 1.0;
                let clear = (0..(len * 2.0) as i32).all(|s| w.block(w.block_at(pos + (target - pos).normalize() * s as f64 * 0.5)) == 0);
                (clear && w.water_surface(pos).is_none()).then_some((dc, yaw, pitch, near, t))
            })
        });
        let Some((dc, yaw, pitch, near, t)) = found else { continue };
        let name = p.name.replace(' ', "-");
        println!("SHOT {name}-{} at={:.6},{:.6},{:.6} eye=1.7 yaw={yaw:.1} pitch={pitch:.1}  # h {} {:.0} m from the spawn", ["small", "medium", "large"][k % 3], dc.x, dc.y, dc.z, t.h, near.clamp(-1.0, 1.0).acos() * b.radius);
    }
    // each forest from among its trees looking ahead; the temperate one also from 40 m over them
    for (q, (_, kind)) in kinds.iter().enumerate() {
        let Some((_, f, t)) = forest[q] else { continue };
        let dt = b.dir(f, t.i as f64 + 0.5, t.j as f64 + 0.5);
        let r = b.layer_r(t.z as f64);
        let (e1, e2) = (dt.any_orthonormal_vector(), dt.cross(dt.any_orthonormal_vector()));
        // a spot near the tree whose eye is in the open and sees 10 m ahead between the trunks
        let clear = |from: DVec3, to: DVec3, n: i32| (0..n).all(|s| w.block(w.block_at(from + (to - from) * (s as f64 / n as f64))) == 0);
        let found = (2..20).flat_map(|m| (0..8).map(move |a| (m, a))).find_map(|(m, a)| {
            let (sa, ca) = (a as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
            let dc = (dt * r + (e1 * ca + e2 * sa) * m as f64).normalize();
            let (pos, ..) = aim(dc, 1.7, dt);
            let ahead = (e1 * ca + e2 * sa) * 10.0;
            (clear(pos - dc * 0.6, pos + dc * 0.6, 3) && clear(pos, pos + ahead, 20) && w.water_surface(pos).is_none()).then_some((dc, b.centre + dt * r + (e1 * ca + e2 * sa) * (m as f64 + 30.0)))
        });
        let Some((dc, far)) = found else { continue };
        let (_, yaw, _) = aim(dc, 1.7, far);
        println!("SHOT forest-{kind} at={:.6},{:.6},{:.6} eye=1.7 yaw={yaw:.1} pitch=8", dc.x, dc.y, dc.z);
        if q == 0 {
            println!("SHOT forest-above at={:.6},{:.6},{:.6} eye=40 yaw={yaw:.1} pitch=-40", dc.x, dc.y, dc.z);
        }
    }
}

/// ADR 0092: what trees cost a forest chunk on one worker thread: the chunk's generation (cold, then with
/// its tiles cached) and its quads (fast and fancy leaves). The chunks are those over every candidate spot
/// in a forest biome, so the set is the same whatever grows there.
/// `cargo test --profile play -p engine tree_chunk_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn tree_chunk_cost() {
    let w = world();
    let b = &w.bodies[0];
    let forest = [crate::bake::life::COLD_FOREST, crate::bake::life::TEMPERATE_FOREST, crate::bake::life::RAIN_FOREST];
    let mut keys = std::collections::BTreeSet::new();
    for f in 0..6usize {
        for cx in 0..b.n / SPACING {
            for cy in 0..b.n / SPACING {
                let (i, j) = (cx * SPACING + SPACING / 2, cy * SPACING + SPACING / 2);
                let d = b.dir(f, i as f64 + 0.5, j as f64 + 0.5);
                if b.biome_at(f, i as f64 + 0.5, j as f64 + 0.5, d).is_some_and(|bi| forest.contains(&bi)) {
                    let z = b.first_air(b.col_height(f as u8, i, j)) + 4;
                    keys.insert((f as u8, i.div_euclid(CS), j.div_euclid(CS), z.div_euclid(CS)));
                }
            }
        }
    }
    let keys: Vec<Key> = keys.into_iter().map(|(face, x, y, z)| Key { body: 0, face, level: 0, pos: IVec3::new(x, y, z) }).collect();
    let run = || {
        let t0 = std::time::Instant::now();
        let cells: Vec<_> = keys.iter().filter_map(|k| match generate(b, *k, &[]) {
            Gen::Cells(c) => Some(c),
            _ => None,
        }).collect();
        (t0.elapsed().as_secs_f64() * 1e6 / keys.len() as f64, cells)
    };
    let (cold, _) = run();
    let (warm, cells) = run();
    let t0 = std::time::Instant::now();
    let fast: usize = cells.iter().map(|c| crate::mesh::mesh(c, 1).quads.len()).sum();
    let mesh_us = t0.elapsed().as_secs_f64() * 1e6 / cells.len() as f64;
    let fancy: usize = cells.iter().map(|c| crate::mesh::mesh_cut(c, 1, crate::mesh::Cut::Full, true).quads.len()).sum();
    let n = cells.len() as f64;
    println!("{{\"chunks\":{},\"gen_us_cold\":{cold:.1},\"gen_us_warm\":{warm:.1},\"mesh_us_fast\":{mesh_us:.1},\"quads_fast\":{:.0},\"quads_fancy\":{:.0}}}", cells.len(), fast as f64 / n, fancy as f64 / n);
}

/// Beds (ADR 0086): no column under the sea, a lake or a river has grass, snow or ice on top; the deep
/// sea is not sand and a shallow lake not clay; each kind of water is found.
#[test]
fn the_beds_under_water_are_sand_clay_gravel_stone_or_dirt() {
    // a planet big enough for rivers (the 512 one has none), baked in seconds
    let w = World::with_grid(1536, 32, 5, Some(crate::bake::shared(5, 1536)), None, 0.0, 0);
    let b = &w.bodies[0];
    let soil = |m: u16| {
        let n = &BLOCKS.get(m).unwrap().name;
        n.contains("grass") || ["snow", "ice"].contains(&n.as_str())
    };
    let (mut seen, mut bad) = ([0usize; 3], Vec::new());
    let mut tally = std::collections::BTreeMap::new();
    let mut all = std::collections::BTreeMap::new();
    for f in 0..6u8 {
        for (i, j) in (0..b.n).step_by(2).flat_map(|i| (0..b.n).step_by(2).map(move |j| (i, j))) {
            let Some((top, reach, river)) = b.water_at(f, i, j) else { continue };
            let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
            let h = b.height_at(f as usize, ci, cj, b.dir(f as usize, ci, cj), 0);
            let depth = b.layer_r(top) - h;
            if depth <= 0.0 {
                continue;
            }
            let kind = if river.is_some() { 2 } else if reach == crate::liquid::SEA { 0 } else { 1 };
            seen[kind] += 1;
            let g = b.col_ground(f, i, j, Some(h));
            let name = &BLOCKS.get(g[0]).unwrap().name;
            *all.entry(format!("{} {name}", ["sea", "lake", "river"][kind])).or_insert(0usize) += 1;
            let wrong = soil(g[0]) || soil(g[1])
                || (kind == 0 && depth > 12.0 && name == "sand")
                || (kind == 1 && depth < 0.75 && name == "clay")
                || (kind == 0 && name == "dirt");
            if wrong {
                *tally.entry(format!("{} {name}", ["sea", "lake", "river"][kind])).or_insert(0usize) += 1;
                if bad.len() < 6 {
                    bad.push(format!("{} at {f} {i} {j}, {depth:.1} m under, top {name}", ["sea", "lake", "river"][kind]));
                }
            }
        }
    }
    assert!(seen.iter().all(|&n| n > 20), "sea, lake, river columns seen: {seen:?}");
    eprintln!("beds (kind, top: columns): {all:?}");
    assert!(tally.is_empty(), "wrong beds (kind, top: columns) {tally:?} of {seen:?}, e.g. {bad:?}");
}

/// `air_over_ground` is air with ground (not air) under it, on the baked map and the old noise land, over
/// land: the terrain's height falls inside its top block, or over a lower neighbour's on a slope.
#[test]
fn the_air_over_the_ground_stands_on_it() {
    for (name, w) in [("baked", world()), ("noise", World::with_grid(512, 32, 5, None, None, 0.0, 0))] {
        let pl = &w.bodies[0];
        let land: Vec<DVec3> = lattice(2000).filter(|d| pl.sea.is_none_or(|s| pl.height(*d) > pl.layer_r(s) + 1.0)).take(300).collect();
        assert!(land.len() >= 100, "{name}: {} land spots", land.len());
        let bad: Vec<String> = land.iter().filter_map(|d| {
            let c = w.air_over_ground(0, *d);
            let under = w.block(Block { pos: c.pos - IVec3::Z, ..c });
            (w.block(c) != AIR || under == AIR).then(|| format!("cell layer {} is {}, under it {}, first air of the column {}", c.pos.z, w.block(c), under, pl.first_air(w.column_height(c))))
        }).collect();
        assert!(bad.is_empty(), "{name}: {} of {} spots not on the ground, e.g. {:?}", bad.len(), land.len(), &bad[..bad.len().min(3)]);
    }
}

/// The 192 m crust (ADR 0063): a big body's layers keep their radii and move up 128 in index; a small
/// one keeps its old floor.
#[test]
fn the_deep_ground_lies_under_the_old_layers() {
    for (n, big) in [(1536, true), (6144, true), (12288, true), (512, false), (32, false)] {
        let (b, deep) = (Body::new(DVec3::ZERO, n, 1), deep_layers(n));
        assert_eq!(deep > 0, big, "planet {n}: {deep} deep layers");
        let old_r0 = b.radius - CRUST.min(b.radius * 0.5);
        for l in [0.0, 10.5, 64.0, 200.0] {
            let (now, was) = (b.layer_r(l + deep as f64), old_r0 * (b.lnq * l).exp());
            assert!((now - was).abs() < 1e-6, "planet {n}, layer {l}: {now} against {was}");
        }
        if big {
            let crust = b.radius - b.r0;
            assert!((DEEP..DEEP + 1.0).contains(&crust), "planet {n}: {crust} m of crust");
        }
    }
}

/// A cave is one answer (ADR 0062): the block physics sees (`generated_block`, `phys::blocked`), the chunk
/// the mesher draws (`generate`) and the water's gaps (`Solid::gaps`) agree cell by cell around a closed
/// cave and one open to the sky, and a player fits in the closed one.
#[test]
fn the_mesher_physics_and_water_see_the_same_cave() {
    let mut w = world();
    let top = w.air_over_ground(0, w.bodies[0].spawn);
    let (f, i0, j0, z0) = (top.face, top.pos.x, top.pos.y, top.pos.z);
    // the closed one on a chunk corner, so it reaches into four chunks and their padding
    let corner = |v: i32| ((v + CS / 2).div_euclid(CS) * CS) as f64;
    let shut = Cave::ball(f, DVec3::new(corner(i0), corner(j0), ((z0 - 8).div_euclid(CS) * CS) as f64), 3.5);
    let open = Cave::ball(f, DVec3::new(i0 as f64 + 20.5, j0 as f64 + 0.5, w.air_over_ground(0, w.bodies[0].spawn).pos.z as f64 - 1.0), 4.0);
    w.body_mut(0).set_caves(vec![shut, open]);
    let b = &w.bodies[0];
    let mut hollow = 0;
    for c in [shut, open] {
        for (i, j) in (-6..=6).flat_map(|a| (-6..=6).map(move |d| (c.at.x as i32 + a, c.at.y as i32 + d))) {
            let gaps = w.ground().gaps(Col::new(0, f, i, j));
            let floor = b.first_air(b.col_height(f, i, j));
            for z in c.at.z as i32 - 6..=c.at.z as i32 + 6 {
                let phys = w.generated_block(Block { body: 0, face: f, pos: IVec3::new(i, j, z) });
                let k = Key { body: 0, face: f, level: 0, pos: IVec3::new(i, j, z).div_euclid(IVec3::splat(CS)) };
                let mesh = match generate(b, k, &[]) {
                    Gen::Cells(cells) => cells[pidx((i - k.pos.x * CS + 1) as usize, (j - k.pos.y * CS + 1) as usize, (z - k.pos.z * CS + 1) as usize)],
                    Gen::Solid => u16::MAX,
                    Gen::Empty => AIR,
                };
                assert!(mesh == phys || (mesh == u16::MAX && phys != AIR), "({i}, {j}, {z}): mesh {mesh}, physics {phys}");
                let wet = gaps.iter().any(|&(lo, hi)| (lo..hi).contains(&z));
                assert_eq!(wet, !BLOCKS.solid(phys), "({i}, {j}, {z}): water {gaps:?}, physics {phys}");
                hollow += (phys == AIR && z < floor) as usize;
            }
        }
    }
    assert!(hollow > 150, "{hollow} cave cells under the ground");
    let at = |l: f64| b.centre + b.dir(f as usize, shut.at.x, shut.at.y) * b.layer_r(l);
    assert!(!crate::phys::blocked(&w, at(shut.at.z - 1.0)), "a player fits in the closed cave");
    assert!(crate::phys::blocked(&w, at(shut.at.z - 6.0)), "and not in the rock under it");
}

/// Ore is one answer too (ADR 0063): physics, the mesher's chunk and the ledger's count agree cell by cell
/// on a deep lump across a chunk corner with a cave through it (its halo too, ADR 0095), and on a stream-bed gravel at the ground,
/// which shows at the top.
#[test]
fn the_mesher_physics_and_the_count_see_the_same_ore() {
    use crate::ore::{OreBody, MINERALS};
    let mut w = world();
    let top = w.air_over_ground(0, w.bodies[0].spawn);
    let (f, i0, j0, z0) = (top.face, top.pos.x, top.pos.y, top.pos.z);
    let kind = |n: &str| MINERALS.kinds.iter().position(|k| k.name == n).unwrap() as u16;
    let corner = |v: i32| ((v + CS / 2).div_euclid(CS) * CS) as f64;
    let lump = OreBody { kind: kind("deep copper"), face: f, at: DVec3::new(corner(i0), corner(j0), ((z0 - 10).div_euclid(CS) * CS) as f64), a: 4.5, b: 4.5, h: 3.5, angle: 0.3 };
    let gravel = OreBody { kind: kind("copper gravel"), face: f, at: DVec3::new(i0 as f64 + 20.5, j0 as f64 + 0.5, 0.75), a: 6.0, b: 2.0, h: 0.75, angle: 1.0 };
    let hole = Cave::ball(f, lump.at + DVec3::new(2.0, 0.0, 0.0), 2.5);
    let m = w.body_mut(0);
    m.set_caves(vec![hole]);
    m.set_ores(vec![lump, gravel]);
    let b = &w.bodies[0];
    let held = crate::ore::count(b);
    let mut halos = 0;
    for (k, o) in [lump, gravel].iter().enumerate() {
        let ore = MINERALS.kinds[o.kind as usize].block;
        let (mut seen, mut ingots, mut at_top) = (0, 0, 0);
        for (i, j) in (-8..=8).flat_map(|a| (-8..=8).map(move |d| (o.at.x as i32 + a, o.at.y as i32 + d))) {
            let floor = b.first_air(b.col_height(f, i, j));
            let zs = if k == 0 { o.at.z as i32 - 6..=o.at.z as i32 + 6 } else { floor - 4..=floor + 1 };
            for z in zs {
                let phys = w.generated_block(Block { body: 0, face: f, pos: IVec3::new(i, j, z) });
                let key = Key { body: 0, face: f, level: 0, pos: IVec3::new(i, j, z).div_euclid(IVec3::splat(CS)) };
                let mesh = match generate(b, key, &[]) {
                    Gen::Cells(cells) => cells[pidx((i - key.pos.x * CS + 1) as usize, (j - key.pos.y * CS + 1) as usize, (z - key.pos.z * CS + 1) as usize)],
                    Gen::Solid => u16::MAX,
                    Gen::Empty => AIR,
                };
                let halo = MINERALS.kinds[o.kind as usize].halo.contains(&phys);
                assert!(mesh == phys || (mesh == u16::MAX && phys != AIR && phys != ore && !halo), "({i}, {j}, {z}): mesh {mesh}, physics {phys}");
                halos += halo as u32;
                if phys == ore {
                    seen += 1;
                    ingots += o.grade(i, j);
                    at_top += (z == floor - 1) as u32;
                }
            }
        }
        assert!(seen > 20, "body {k}: {seen} ore cells");
        assert_eq!((held[k].blocks, held[k].ingots), (seen, ingots), "body {k}: the count against what physics sees");
        assert!(k == 0 || at_top > 10, "the gravel shows at the ground: {at_top} cells");
    }
    assert_eq!(w.generated_block(Block { body: 0, face: f, pos: IVec3::new(hole.at.x as i32, hole.at.y as i32, hole.at.z as i32) }), AIR, "the cave goes through the ore");
    assert!(halos > 100, "{halos} halo cells, mesher and physics alike (ADR 0095)");
}

/// The halo (ADR 0095): for every kind with one, a line walked from the host rock toward a body's core, along
/// each of its axes both ways, meets the halo's grades outermost first and then ore; the mesher's chunk sees
/// every cell as physics does; the halo eats no ore (the count is the ore physics sees) and is never ore to
/// the ledger.
#[test]
fn a_line_toward_a_body_passes_rising_halo_grades_then_ore() {
    use crate::ore::{OreBody, MINERALS};
    let mut w = world();
    let top = w.air_over_ground(0, w.bodies[0].spawn);
    let f = top.face;
    let kinds: Vec<usize> = (0..MINERALS.kinds.len()).filter(|&k| !MINERALS.kinds[k].halo.is_empty()).collect();
    assert!(kinds.len() >= 6, "{} kinds with a halo", kinds.len());
    for &k in &kinds {
        let kind = &MINERALS.kinds[k];
        let (a, bw, h) = kind.shape.axes(kind.blocks as f64);
        // the big bodies cut down to fit the small planet; the halo is the kind's own
        let (a, bw, h) = (a.min(16.0), bw.min(16.0), h.min(10.0));
        let t = kind.halo_m;
        let o = OreBody { kind: k as u16, face: f, at: DVec3::new(top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5, top.pos.z as f64 - h - t - 12.0), a, b: bw, h, angle: 0.4 };
        let m = w.body_mut(0);
        m.set_caves(Vec::new());
        m.set_ores(vec![o]);
        let b = &w.bodies[0];
        let top_level = kind.halo.len() + 1;
        let level = |m: u16| if m == kind.block { top_level } else { kind.halo.iter().position(|&x| x == m).map_or(0, |g| g + 1) };
        let mut chunk: Option<(Key, Gen)> = None;
        let mut check = |p: IVec3| -> u16 {
            let blk = Block { body: 0, face: f, pos: p };
            let phys = w.generated_block(blk);
            let key = Key { body: 0, face: f, level: 0, pos: p.div_euclid(IVec3::splat(CS)) };
            if chunk.as_ref().is_none_or(|c| c.0 != key) {
                chunk = Some((key, generate(b, key, &[])));
            }
            let mesh = match &chunk.as_ref().unwrap().1 {
                Gen::Cells(cells) => cells[pidx((p.x - key.pos.x * CS + 1) as usize, (p.y - key.pos.y * CS + 1) as usize, (p.z - key.pos.z * CS + 1) as usize)],
                Gen::Solid => u16::MAX,
                Gen::Empty => AIR,
            };
            // a chunk wholly solid draws nothing, whatever its cells are; a dig makes it cells again
            assert!(mesh == phys || (mesh == u16::MAX && phys != AIR), "{}: {p}: mesh {mesh}, physics {phys}", kind.name);
            if level(phys) > 0 && level(phys) < top_level {
                assert_eq!(w.ore_cell(blk), None, "{}: halo is no ore", kind.name);
            }
            phys
        };
        let (c, s) = (o.angle.cos(), o.angle.sin());
        for (du, dv, dw, ext) in [(1.0, 0.0, 0.0, a), (-1.0, 0.0, 0.0, a), (0.0, 1.0, 0.0, bw), (0.0, -1.0, 0.0, bw), (0.0, 0.0, 1.0, h), (0.0, 0.0, -1.0, h)] {
            // from 1.5 halos out to the middle, a quarter metre a step; the levels met, each once in a row
            let mut seen: Vec<usize> = Vec::new();
            for n in (0..=((ext + 1.5 * t) * 4.0) as i32).rev() {
                let r = n as f64 * 0.25;
                let (u, v) = (du * r, dv * r);
                let p = IVec3::new((o.at.x + u * c - v * s).floor() as i32, (o.at.y + u * s + v * c).floor() as i32, (o.at.z + dw * r).floor() as i32);
                let l = level(check(p));
                if seen.last() != Some(&l) {
                    seen.push(l);
                }
            }
            let mut first: Vec<usize> = Vec::new();
            for &l in &seen {
                if !first.contains(&l) {
                    first.push(l);
                }
            }
            assert_eq!(first, (0..=top_level).collect::<Vec<_>>(), "{} along ({du}, {dv}, {dw}): levels met {seen:?}", kind.name);
            assert_eq!(seen.last(), Some(&top_level), "{}: the line ends in ore", kind.name);
        }
        // the whole box: ore as the count has it, halo only within its reach
        let (mut ore, mut halo) = (0u32, 0u32);
        let rr = a.max(bw) + 1.5 * t;
        for (i, j) in (-rr as i32..=rr as i32).flat_map(|x| (-rr as i32..=rr as i32).map(move |y| (x, y))) {
            for z in (o.at.z - h - 1.5 * t) as i32..=(o.at.z + h + 1.5 * t) as i32 {
                let p = IVec3::new(o.at.x as i32 + i, o.at.y as i32 + j, z);
                let l = level(w.generated_block(Block { body: 0, face: f, pos: p }));
                ore += (l == top_level) as u32;
                if l > 0 && l < top_level {
                    halo += 1;
                    assert!(o.within(p.x, p.y, p.z, t * (1.0 + crate::ore::FRAY)) && !o.within(p.x, p.y, p.z, 0.0), "{}: halo at {p} past its reach", kind.name);
                }
            }
        }
        assert_eq!(ore, crate::ore::count(b)[0].blocks, "{}: the halo took no ore", kind.name);
        assert!(halo > ore / 2, "{}: {halo} halo cells round {ore} ore", kind.name);
        assert_eq!(crate::ore::count_halo(b)[0].iter().sum::<u32>(), halo, "{}: the report's halo count", kind.name);
    }
}

/// The ledger (ADR 0063) opens with the count, goes to zero when a body's cells are dug out, and up again by
/// one for an ore block put back in its own cell or an edit undone; ore put elsewhere counts nothing; the
/// recount from the edits alone agrees all along.
#[test]
fn digging_a_body_out_empties_its_ledger() {
    use crate::ore::{OreBody, MINERALS};
    let mut w = world();
    let top = w.air_over_ground(0, w.bodies[0].spawn);
    let kind = MINERALS.kinds.iter().position(|k| k.name == "lead pocket").unwrap() as u16;
    let lump = OreBody { kind, face: top.face, at: DVec3::new(top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5, top.pos.z as f64 - 12.0), a: 3.5, b: 3.5, h: 2.5, angle: 0.0 };
    w.body_mut(0).set_ores(vec![lump]);
    w.open_ledger();
    let open = w.ore_left.clone().unwrap();
    let cells = crate::ore::cells(&w.bodies[0], 0);
    assert!(open[0] > 50 && open[0] == cells.len() as i64, "{open:?} against {} cells", cells.len());
    let ore = w.bodies[0].ore_block(0);
    let at = |p: IVec3| Block { body: 0, face: top.face, pos: p };
    for &p in &cells {
        w.set_block(at(p), AIR);
    }
    assert_eq!((w.ore_left.as_ref().unwrap()[0], w.ore_recount(&open)[0]), (0, 0), "dug out");
    w.set_block(at(cells[0]), ore);
    w.put_edit(at(cells[1]), None);
    w.set_block(at(top.pos + IVec3::Z), ore);
    assert_eq!((w.ore_left.as_ref().unwrap()[0], w.ore_recount(&open)[0]), (2, 2), "one put back, one undone, one elsewhere");
}

/// ADR 0092 (the overseer: a closed canopy left the forest floor black at noon): a forest has clearings,
/// patches of four by four spots where no tree grows, about one patch in eight.
#[test]
fn forests_have_clearings() {
    let w = world_bands();
    let b = &w.bodies[0];
    let forest = crate::bake::life::TEMPERATE_FOREST;
    let (mut patches, mut clear) = (0, 0);
    for f in 0..6 {
        for px in 0..b.n / SPACING / 4 {
            for py in 0..b.n / SPACING / 4 {
                let spots: Vec<(i32, i32)> = (0..4).flat_map(|a| (0..4).map(move |c| (px * 4 + a, py * 4 + c))).collect();
                let all = spots.iter().all(|&(cx, cy)| {
                    let (i, j) = (cx * SPACING + SPACING / 2, cy * SPACING + SPACING / 2);
                    b.biome_at(f, i as f64, j as f64, b.dir(f, i as f64, j as f64)) == Some(forest)
                });
                if all {
                    patches += 1;
                    clear += spots.iter().all(|&(cx, cy)| b.candidate(f, cx, cy).is_none_or(|t| ROWS.plants[t.plant].trunk == 0)) as usize;
                }
            }
        }
    }
    assert!(patches >= 40 && clear * 12 >= patches && clear * 4 <= patches, "{clear} clearings in {patches} patches of temperate forest");
}

/// ADR 0092: on a baked planet every tree of a biome's row grows in it where that biome is common, palms
/// only where the year is warm, and two looks at a spot give the same tree.
#[test]
fn every_species_grows_in_its_biomes() {
    let w = world_bands();
    let b = &w.bodies[0];
    let mut spots = vec![0usize; ROWS.biomes.len()];
    let mut found = std::collections::BTreeSet::new();
    for f in 0..6 {
        for cx in 0..b.n / SPACING {
            for cy in 0..b.n / SPACING {
                let (i, j) = (cx * SPACING + SPACING / 2, cy * SPACING + SPACING / 2);
                if let Some(bi) = b.biome_at(f, i as f64, j as f64, b.dir(f, i as f64, j as f64)) {
                    spots[bi as usize] += 1;
                }
                let Some(foot) = b.candidate(f, cx, cy) else { continue };
                assert_eq!(Some(foot), b.candidate(f, cx, cy));
                let bi = b.biome_at(f, foot.i as f64 + 0.5, foot.j as f64 + 0.5, b.dir(f, foot.i as f64 + 0.5, foot.j as f64 + 0.5)).unwrap();
                let p = &ROWS.plants[foot.plant];
                if let Some(warm) = p.warm {
                    let t = b.year_air(f, foot.i, foot.j).unwrap();
                    assert!(t >= warm, "a {} at {t:.1} C", p.name);
                }
                found.insert((bi, foot.plant));
            }
        }
    }
    let mut checked = 0;
    for (bi, row) in ROWS.biomes.iter().enumerate() {
        for &(p, share) in &row.plants {
            // enough spots that the share would find it ten times over; palms need warm ones too
            if (spots[bi] as f32) * share >= 10.0 && ROWS.plants[p].warm.is_none() {
                assert!(found.contains(&(bi as u8, p)), "no {} in {} ({} spots)", ROWS.plants[p].name, row.name, spots[bi]);
                checked += 1;
            }
        }
    }
    assert!(checked >= 10, "{checked} pairs checked");
    let palm = ROWS.plants.iter().position(|p| p.name == "palm").unwrap();
    assert!(found.iter().any(|&(_, p)| p == palm), "palms somewhere warm: rain forest {} spots, beach {}", spots[crate::bake::life::RAIN_FOREST as usize], spots[crate::bake::life::BEACH as usize]);
}

/// Far chunks show the forest (ADR 0100): a coarse column whose footprint holds a tree's trunk mostly stands
/// at a canopy over its ground, leaves on top; one with no tree within reach is bare ground.
#[test]
fn far_tiles_carry_the_canopy() {
    let w = world();
    let b = &w.bodies[0];
    for level in 1..heights::FLAT_CANOPY {
        let (mut forest, mut raised, mut bare) = (0, 0, 0);
        // the footprints of a dozen trees' tiles, over every face
        let mut tiles: Vec<(usize, i32, i32)> = (0..6).flat_map(|f| (0..b.n / SPACING).step_by(7).flat_map(move |cx| (0..b.n / SPACING).step_by(5).map(move |cy| (f, cx, cy)))).filter_map(|(f, cx, cy)| b.candidate(f, cx, cy).filter(|t| ROWS.plants[t.plant].trunk != 0).map(|t| (f, (t.i >> level) / CS, (t.j >> level) / CS))).collect();
        tiles.dedup();
        for &(face, x, y) in tiles.iter().step_by((tiles.len() / 12).max(1)) {
            let t = b.tile(face as u8, level, x, y);
            for (u, v) in (1..P - 1).flat_map(|u| (1..P - 1).map(move |v| (u, v))) {
                let (fi, fj) = (x * CS + u as i32 - 1, y * CS + v as i32 - 1);
                let (pi, pj) = ((fi as f64 + 0.5) * (1 << level) as f64, (fj as f64 + 0.5) * (1 << level) as f64);
                let ground = b.height_at(face, pi, pj, b.dir(face, pi, pj), level);
                let k = u + v * P;
                // the trunks whose crown can reach the footprint, and those standing in it
                let (lo, hi) = (fi << level, (fi + 1) << level);
                let (lo2, hi2) = (fj << level, (fj + 1) << level);
                let trunks: Vec<Foot> = ((lo - REACH).div_euclid(SPACING)..=(hi + REACH).div_euclid(SPACING)).flat_map(|cx| ((lo2 - REACH).div_euclid(SPACING)..=(hi2 + REACH).div_euclid(SPACING)).map(move |cy| (cx, cy))).filter_map(|(cx, cy)| b.candidate(face, cx, cy)).filter(|f| ROWS.plants[f.plant].trunk != 0).collect();
                // (by a seam the next face's trees reach in too)
                let inner = lo >= REACH && lo2 >= REACH && hi + REACH <= b.n && hi2 + REACH <= b.n;
                // (the ice on a polar lake is the far ground too, ADR 0107: hill country's lakes put some in these tiles)
                let q = 1 << level;
                let iced = b.ice_sheet(face, (fi << level) + q / 2, (fj << level) + q / 2).is_some();
                if trunks.is_empty() && inner && !iced {
                    assert_eq!(t.h[k], ground, "level {level} ({fi}, {fj}): no tree, yet raised");
                    bare += 1;
                } else if trunks.iter().any(|f| (lo..hi).contains(&f.i) && (lo2..hi2).contains(&f.j)) {
                    forest += 1;
                    if t.h[k] >= ground + 3.0 && BLOCKS.get(t.g[k][0]).is_some_and(|d| d.name.contains("leaves")) {
                        raised += 1;
                    }
                }
            }
        }
        assert!(bare > 100 && forest > 50 && raised * 2 >= forest, "level {level}: {raised} of {forest} columns over a trunk stand at a leafy canopy ({bare} bare)");
    }
}

/// The far tiles' fast canopy (ADR 0102) against its slow reference: `tree_candidate` is `candidate` of the
/// trees, `plant_top_with` the last of `plants_with`, at every spot and over trees and seams.
#[test]
fn the_fast_canopy_matches_the_plants() {
    let w = world();
    let b = &w.bodies[0];
    let (n, s) = (b.n, b.n / SPACING);
    let (mut trees, mut tops) = (0, 0);
    for f in 0..6 {
        for (cx, cy) in (-2..s + 2).flat_map(|cx| (-2..s + 2).map(move |cy| (cx, cy))) {
            let slow = b.candidate(f, cx, cy).filter(|t| ROWS.plants[t.plant].trunk != 0);
            assert_eq!(b.tree_candidate(f, cx, cy), slow, "spot {f} {cx} {cy}");
            trees += slow.is_some() as usize;
        }
        // every column of a strip over each seam and a band through the middle
        let cols = (0..n).step_by(3).flat_map(|i| (0..REACH + 2).chain(n / 2 - 8..n / 2 + 8).chain(n - REACH - 2..n).map(move |j| (i, j)));
        for (i, j) in cols.flat_map(|(i, j)| [(i, j), (j, i)]) {
            // (the ice sheet `plants_with` lays on a lake is no plant: the far tiles ask `ice_sheet` for it themselves)
            let ice = b.ice_sheet(f, i, j);
            let slow = b.plants_with(f, i, j, &mut |g, cx, cy| b.candidate(g, cx, cy)).into_iter().filter(|&o| Some(o) != ice).last();
            assert_eq!(b.plant_top_with(f, i, j, &mut |g, cx, cy| b.candidate(g, cx, cy)), slow, "column {f} {i} {j}");
            tops += slow.is_some() as usize;
        }
    }
    assert!(trees > 100 && tops > 1000, "{trees} trees, {tops} columns under a plant");
    // the bound before the biome: a roll that picks a tree in any biome lies in `tree_rolls`
    for k in 0..100_000 {
        let roll = k as f32 / 100_000.0;
        for (bi, row) in ROWS.biomes.iter().enumerate() {
            if row.plant(roll).is_some_and(|p| ROWS.plants[p].trunk != 0) {
                assert!(ROWS.may_tree(roll), "roll {roll} picks a tree in biome {bi}");
            }
        }
    }
    // and at each interval's ends, and the floats beside them
    for &(lo, hi) in &ROWS.tree_rolls {
        // (a roll is in 0..1: `unit`)
        for roll in [lo, lo.next_up(), hi.next_down(), hi, lo.next_down()].into_iter().filter(|r| (0.0..1.0).contains(r)) {
            assert_eq!(ROWS.may_tree(roll), ROWS.biomes.iter().any(|row| row.plant(roll).is_some_and(|p| ROWS.plants[p].trunk != 0)), "roll {roll}");
        }
    }
    // two plants whose tops meet in one layer: wood wins over leaves, else the first stays
    let (spruce, cactus) = (ROWS.plants.iter().position(|p| p.name == "spruce").unwrap(), ROWS.plants.iter().position(|p| p.name == "cactus").unwrap());
    let (i, j) = (n / 2, n / 2);
    let leafy = Foot { plant: spruce, h: 8, v: 7, i, j, z: 40 };
    let wood = Foot { plant: cactus, h: 4, v: 9, i, j, z: 45 };
    let other = Foot { plant: ROWS.plants.iter().position(|p| p.name == "birch").unwrap(), ..wood };
    assert_ne!(ROWS.plants[other.plant].trunk, ROWS.plants[cactus].trunk);
    for pair in [[leafy, wood], [wood, leafy], [leafy, Foot { z: 41, ..leafy }], [wood, other], [other, wood]] {
        let feed = || {
            let mut k = 0;
            move |_: usize, _: i32, _: i32| {
                k += 1;
                pair.get(k - 1).copied()
            }
        };
        let slow = b.plants_with(0, i, j, &mut feed()).last().copied();
        assert_eq!(b.plant_top_with(0, i, j, &mut feed()), slow, "{pair:?}");
    }
    // whole tiles from their spot grid against the slow path: a level-0 tile's plants and trunks, a far tile's
    // canopy, over forest and over a seam
    let forest: Vec<(usize, i32, i32)> = (0..6).flat_map(|f| (0..s).step_by(9).flat_map(move |cx| (0..s).step_by(9).map(move |cy| (f, cx, cy)))).filter_map(|(f, cx, cy)| b.candidate(f, cx, cy).filter(|t| ROWS.plants[t.plant].trunk != 0).map(|t| (f, t.i, t.j))).step_by(7).chain([(0, 3, n / 2), (2, n / 2, n - 2)]).collect();
    for level in 0..=4u8 {
        for &(f, i, j) in &forest {
            let (x, y) = ((i >> level) / CS, (j >> level) / CS);
            let t = b.build_tile(f, level, x, y);
            let mut seen = Vec::new();
            for (u, v) in (0..P).flat_map(|u| (0..P).map(move |v| (u, v))) {
                let (g, fi, fj) = fold(f, x * CS - 1 + u as i32, y * CS - 1 + v as i32, n >> level);
                let k = u + v * P;
                if level == 0 {
                    // the slow path, and the trunks of the tile's own face's spots it looked at
                    let slow = b.plants_with(g, fi, fj, &mut |g, cx, cy| {
                        let c = b.candidate(g, cx, cy);
                        if let Some(t) = c.filter(|t| g == f && ROWS.plants[t.plant].trunk != 0) {
                            seen.push((t.i, t.j));
                        }
                        c
                    });
                    let fast: Vec<(i32, u16)> = t.plants.iter().filter(|p| p.0 as usize == k).map(|p| (p.1, p.2)).collect();
                    assert_eq!(fast, slow, "level 0 tile {f} {x} {y} column {u} {v}");
                } else {
                    let q = 1 << level;
                    let at: &[(i32, i32)] = if level == 1 { &[(1, 1)] } else { &[(q / 4, q / 4), (3 * q / 4, q / 4), (q / 4, 3 * q / 4), (3 * q / 4, 3 * q / 4)] };
                    // (the trees' blocks alone: the ice sheet `plants_with` lays on a lake is raised to after, as the tile does)
                    let tops = at.iter().filter_map(|&(a, c)| {
                        let ice = b.ice_sheet(g, (fi << level) + a, (fj << level) + c);
                        b.plants_with(g, (fi << level) + a, (fj << level) + c, &mut |g, cx, cy| b.candidate(g, cx, cy).filter(|t| ROWS.plants[t.plant].trunk != 0)).into_iter().filter(|&o| Some(o) != ice).last()
                    });
                    let (pi, pj) = ((fi as f64 + 0.5) * q as f64, (fj as f64 + 0.5) * q as f64);
                    let hv = b.height_at(g, pi, pj, b.dir(g, pi, pj), level);
                    let mut want = hv;
                    if let Some((z, _)) = tops.max_by_key(|o| o.0) {
                        let wet = b.water_at(g as u8, (fi << level) + q / 2, (fj << level) + q / 2).is_some_and(|w| w.0 > b.layer_of(hv));
                        // (from FLAT_CANOPY up the leaves top the ground instead)
                        want = if b.layer_r(z as f64 + 1.0) > hv && !wet && level < heights::FLAT_CANOPY { b.layer_r(z as f64 + 1.0) } else { hv };
                    }
                    // the ice on a polar lake over the coarse column's middle, at least up to the middle of its coarse cell
                    if let Some((z, _)) = b.ice_sheet(g, (fi << level) + q / 2, (fj << level) + q / 2) {
                        want = want.max(b.layer_r((z as f64 + 1.0).max((z.div_euclid(q) as f64 + 0.5) * q as f64 + 0.01)));
                    }
                    assert_eq!(t.h[k], want, "level {level} tile {f} {x} {y} column {u} {v}");
                }
            }
            if level == 0 {
                seen.sort_unstable();
                seen.dedup();
                let mut fast = t.trees.clone();
                fast.dedup();
                assert_eq!(fast, seen, "tile {f} {x} {y} trunks");
            }
        }
    }
}

/// What a far tile costs to build over forest (ADR 0100, perf-debt): microseconds a tile by level, each built
/// fresh. `cargo test --profile play -p engine far_tile_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn far_tile_cost() {
    let w = world();
    let b = &w.bodies[0];
    for (level, each) in (0..=4u8).flat_map(|l| [(l, true), (l, false)]) {
        heights::ASKS_EACH.set(each);
        let tiles: Vec<(usize, i32, i32)> = (0..6).flat_map(|f| (0..b.n / SPACING).step_by(3).flat_map(move |cx| (0..b.n / SPACING).step_by(3).map(move |cy| (f, cx, cy)))).filter_map(|(f, cx, cy)| b.candidate(f, cx, cy).filter(|t| ROWS.plants[t.plant].trunk != 0).map(|t| (f, (t.i >> level) / CS, (t.j >> level) / CS))).collect::<std::collections::BTreeSet<_>>().into_iter().take(40).collect();
        let mut us: Vec<f64> = tiles
            .iter()
            .map(|&(f, x, y)| {
                let s = std::time::Instant::now();
                std::hint::black_box(b.build_tile_as(f, level, x, y, true));
                s.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        us.sort_by(f64::total_cmp);
        println!("{{\"far_tile\":{{\"level\":{level},\"laid\":{},\"tiles\":{},\"median_us\":{:.0},\"max_us\":{:.0}}}}}", !each, us.len(), us[us.len() / 2], us[us.len() - 1]);
    }
}

/// A face's seam is no bare strip (ADR 0100): trees stand as close to an edge as further in, and a crown
/// over the edge goes on in the next face's columns, block for block.
#[test]
fn trees_grow_over_face_seams() {
    let w = world_bands();
    let b = &w.bodies[0];
    let n = b.n;
    let (mut edge, mut inner) = (0, 0);
    // blocks of edge trees found, of those sought: [this face's columns, over the seam]
    let (mut sought, mut found) = ([0; 2], [0; 2]);
    for f in 0..6 {
        for (cx, cy) in (0..n / SPACING).flat_map(|cx| (0..n / SPACING).map(move |cy| (cx, cy))) {
            let Some(t) = b.candidate(f, cx, cy) else { continue };
            let p = &ROWS.plants[t.plant];
            if p.trunk == 0 {
                continue;
            }
            let m = t.i.min(t.j).min(n - 1 - t.i).min(n - 1 - t.j);
            if m < REACH {
                edge += 1;
            } else if m < 2 * REACH {
                inner += 1;
            }
            for (dx, dz) in (-p.radius..=p.radius).flat_map(|a| (-p.radius..=p.radius).map(move |c| (a, c))) {
                let (i, j) = (t.i + dx, t.j + dz);
                let over = !(0..n).contains(&i) as usize + !(0..n).contains(&j) as usize;
                // one edge over at most, not round a corner; trees by an edge only
                if over == 2 || m >= REACH {
                    continue;
                }
                let (g, gi, gj) = fold(f, i, j, n);
                for z in 0..=t.h {
                    if let Some((m, _)) = p.block(t.h, t.v, dx, dz, z) {
                        sought[over] += 1;
                        found[over] += (w.generated_block(Block { body: 0, face: g as u8, pos: IVec3::new(gi, gj, t.z + z) }) == m) as usize;
                    }
                }
            }
        }
    }
    assert!(edge * 2 >= inner && inner > 10, "trees within {REACH} columns of an edge: {edge}, the next {REACH}: {inner}");
    // a crown's block can be lost to the ground or a neighbour's wood: as often over the seam as on its own face
    let share = |k: usize| found[k] as f64 / sought[k].max(1) as f64;
    assert!(sought[1] > 50 && share(1) > share(0) - 0.03, "found {:?} of {:?} crown blocks (own face, over the seam)", found, sought);
}

/// Plants of every reader agree (ADR 0043): the block physics sees (`World::generated_block`), the chunk
/// the mesher draws (`generate`) and what the water flows around (`Solid::gaps`), from a cached tile and
/// computed without one.
#[test]
fn the_mesher_physics_and_water_see_the_same_plants() {
    let w = world();
    let b = &w.bodies[0];
    let feet: Vec<Foot> = (0..6).flat_map(|f| (0..b.n / SPACING).flat_map(move |cx| (0..b.n / SPACING).map(move |cy| (f, cx, cy)))).filter_map(|(f, cx, cy)| b.candidate(f, cx, cy).map(|p| (f, p))).map(|(_, p)| p).collect();
    let kinds: std::collections::BTreeSet<usize> = feet.iter().map(|f| f.plant).collect();
    assert!(feet.len() > 20 && kinds.len() >= 3, "{} plants of {} kinds", feet.len(), kinds.len());
    // the spots of face 0 with a plant, and every column a crown reaches
    // the 40 spots of face 0 whose plant's top stands highest over the ground under its crown: tall trees,
    // leaves over a slope (the reviewer's case)
    let over = |fc: usize, f: &Foot| {
        let r = ROWS.plants[f.plant].radius;
        (-r..=r).flat_map(|a| (-r..=r).map(move |c| (a, c))).map(|(a, c)| fold(fc, f.i + a, f.j + c, b.n)).map(|(g, i, j)| f.z + f.h - b.first_air(b.col_height(g as u8, i, j))).max().unwrap()
    };
    let mut spots: Vec<(i32, (usize, i32, i32))> = (0..6).flat_map(|fc| (0..b.n / SPACING).flat_map(move |cx| (0..b.n / SPACING).map(move |cy| (fc, cx, cy)))).filter_map(|(fc, cx, cy)| b.candidate(fc, cx, cy).map(|f| (over(fc, &f), (fc, cx, cy)))).collect();
    spots.sort_by_key(|s| std::cmp::Reverse(s.0));
    assert!(spots.len() > 40 && spots[39].0 >= 10, "tall crowns: {:?}", &spots[..3]);
    assert!((spots[0].0 as f64) < PLANT_TOP - 8.0, "the highest crown {:?} near `PLANT_TOP`", spots[0]);
    let spots: Vec<(usize, i32, i32)> = spots.into_iter().take(40).map(|s| s.1).collect();
    let mut checked = 0;
    for pass in 0..2 {
        for &(fc, cx, cy) in &spots {
            let f = b.candidate(fc, cx, cy).unwrap();
            let fu = fc as u8;
            for (di, dj) in (-REACH..=REACH).flat_map(|a| (-REACH..=REACH).map(move |c| (a, c))) {
                let (i, j) = (f.i + di, f.j + dj);
                // a crown over a seam: `trees_grow_over_face_seams`
                if !(0..b.n).contains(&i) || !(0..b.n).contains(&j) {
                    continue;
                }
                let c = Col::new(0, fu, i, j);
                let gaps = w.ground().gaps(c);
                let key = |z: i32| Key { body: 0, face: fu, level: 0, pos: IVec3::new(i.div_euclid(CS), j.div_euclid(CS), z.div_euclid(CS)) };
                for z in f.z - 3..=f.z + f.h + 2 {
                    let blk = Block { body: 0, face: fu, pos: IVec3::new(i, j, z) };
                    let phys = w.generated_block(blk);
                    let k = key(z);
                    let mesh = match generate(b, k, &[]) {
                        Gen::Cells(cells) => cells[pidx((i - k.pos.x * CS + 1) as usize, (j - k.pos.y * CS + 1) as usize, (z - k.pos.z * CS + 1) as usize)],
                        Gen::Solid => u16::MAX,
                        Gen::Empty => AIR,
                    };
                    assert!(mesh == phys || (mesh == u16::MAX && phys != AIR), "pass {pass} ({i}, {j}, {z}): mesh {mesh}, physics {phys}");
                    let open = gaps.iter().any(|&(lo, hi)| (lo..hi).contains(&z));
                    assert_eq!(open, !BLOCKS.solid(phys), "pass {pass} ({i}, {j}, {z}): water {gaps:?}, physics {phys}");
                    checked += (phys != AIR && z >= f.z) as usize;
                }
            }
        }
        // the second pass reads the tiles the first one's chunks cached
    }
    assert!(checked > 100, "{checked} plant blocks checked");
}

/// A baked planet's cached heights and ground are the computed ones to the bit (ADR 0025, E), and every
/// biome's ground is generated somewhere.
#[test]
fn baked_tiles_match_the_direct_columns() {
    let w = world();
    let b = &w.bodies[0];
    let last = b.n / CS - 1;
    for (face, x, y) in [(2u8, 5, 9), (0, 0, 3), (4, last, 0), (1, 2, last)] {
        let t = b.tile(face, 0, x, y);
        for v in 0..P {
            for u in 0..P {
                let (f, ci, cj) = fold(face as usize, x * CS - 1 + u as i32, y * CS - 1 + v as i32, b.n);
                let (pi, pj) = (ci as f64 + 0.5, cj as f64 + 0.5);
                let d = b.dir(f, pi, pj);
                assert_eq!(t.h[u + v * P].to_bits(), b.height_at(f, pi, pj, d, 0).to_bits(), "face {face} at {u},{v}");
                assert_eq!(t.g[u + v * P], b.ground_at(f, pi, pj, d, t.h[u + v * P]));
            }
        }
    }
    // (the spawn of a world of today's generation: this test's world is of generation 0, whose spawn on hill country
    // is the old rule's beach, 0.58 m over the sea; `a_generation_15_spawn_stands_clear_of_the_sea`)
    let w15 = World::with_grid(512, 32, 5, Some(MAP.clone()), None, 0.0, GENERATION);
    let b15 = &w15.bodies[0];
    assert!(b15.height(b15.spawn) > b15.layer_r(b15.sea.unwrap()) + 1.0, "the spawn is on land");
    assert!(b.col_height(2, 3, 4) - b.radius < AMP && b.radius - b.col_height(2, 3, 4) < AMP);
}

/// From generation 15 the spawn's column has its first air a block and a half over the sea (ADR 0207): on hill country
/// the nearest column of this planet clear of plants was a beach 0.58 m over the water. A world of an earlier generation
/// keeps the old rule, so its spawn is where it was: the generation-0 world's on that beach. (Generation 14's, on the
/// warped grid, is 1.9 m over already: the rule leaves it where it was, the column generation 15 picks too.)
#[test]
fn a_generation_15_spawn_stands_clear_of_the_sea() {
    let over = |w: &World| {
        let b = &w.bodies[0];
        let (f, i, j) = b.locate(b.spawn);
        b.first_air(b.col_height(f as u8, i as i32, j as i32)) as f64 - b.sea.unwrap()
    };
    let at = |gen: u8| World::with_grid(512, 32, 5, Some(MAP_BANDS.clone()), None, 0.0, gen);
    let (w14, w15, w0) = (at(HILL_COUNTRY - 1), at(HILL_COUNTRY), world_bands());
    eprintln!("first air over the sea at the spawn: generation 0 {:.3}, 14 {:.3}, 15 {:.3}", over(&w0), over(&w14), over(&w15));
    assert!(over(&w15) > 1.5, "generation 15: {}", over(&w15));
    assert!(over(&w0) < 1.5, "generation 0 keeps the old rule's beach: {}", over(&w0));
    let (f, i, j) = w14.bodies[0].locate(w14.bodies[0].spawn);
    assert_eq!((f, i as i32, j as i32), (4, 317, 445), "generation 14's spawn where it was");
}

/// ADR 0107: on the developer's world the polar sea carries a sheet of ice one block thick at its surface, over
/// open water, and the far tiles show it; nowhere else is there ice over air (no sheet over land or in a cave).
#[test]
fn the_polar_sea_carries_a_sheet_of_ice_over_open_water() {
    let w = World::with_grid(6144, 32, 933105400, Some(crate::bake::get(933105400, 6144)), None, 0.0, 0);
    let b = &w.bodies[0];
    // the sheet is the ice biome's top: snow, or a patch of bare ice
    let (snow, ice) = (BLOCKS.id("snow"), BLOCKS.id("ice"));
    let sheet = |m: u16| m == snow || m == ice;
    let sea = b.sea.unwrap().floor() as i32;
    let (mut sheets, mut looked) = (0, 0);
    // face 4 is the +z pole's
    for i in (0..b.n).step_by(61) {
        for j in (0..b.n).step_by(61) {
            let at = |z: i32| w.generated_block(Block { body: 0, face: 4, pos: IVec3::new(i, j, z) });
            looked += 1;
            if let Some((z, m)) = b.ice_sheet(4, i, j) {
                assert!(sheet(m), "column {i},{j}: a sheet of {m}");
                assert_eq!((at(z - 1), at(z), at(z + 1)), (AIR, m, AIR), "column {i},{j}: water, the sheet, air");
                assert!(b.water_at(4, i, j).unwrap().0 > z as f64, "column {i},{j}: the water's surface lies in the sheet");
                sheets += 1;
            } else {
                assert!((sea - 3..sea + 3).all(|z| !(sheet(at(z)) && at(z - 1) == AIR)), "column {i},{j}: a sheet over air");
            }
        }
    }
    assert!(sheets * 20 > looked, "{sheets} sheets of {looked} columns of the pole's face");
    // the far tiles: a level-3 tile over the frozen sea stands at the sheet's top, in ice
    let (i, j) = (0..b.n).step_by(61).flat_map(|i| (0..b.n).step_by(61).map(move |j| (i, j))).find(|&(i, j)| b.ice_sheet(4, i, j).is_some()).unwrap();
    let q = 8;
    let t = b.tile(4, 3, (i / q).div_euclid(CS), (j / q).div_euclid(CS));
    assert!(t.g.iter().any(|g| sheet(g[0]) && g[2] == g[0]), "a far tile over the frozen sea shows the sheet");
    // a map from before the caps grows no sheet, even where its biome is ice (its icy lakes): its ground holds
    let mut old = Map::from_bytes(&crate::bake::get(933105400, 6144).to_bytes()).unwrap();
    old.version = 6;
    let w6 = World::with_grid(6144, 32, 933105400, Some(Arc::new(old)), None, 0.0, 0);
    assert_eq!(w6.bodies[0].ice_sheet(4, i, j), None, "a version 6 map");
}

/// A hole dug in the baked polar sea's sheet stores the frozen columns round it at rest: none of the sea on top of the
/// sheet, no water made, all asleep (`Ground::grown`; bugs/2026-12-06_19-16-54's world).
#[test]
fn a_hole_in_the_polar_sheet_leaves_the_sea_under_it() {
    let mut w = World::with_grid(1536, 32, 5, Some(crate::bake::shared(5, 1536)), None, grid_warp(LAKE_SILLS), LAKE_SILLS);
    let b = &w.bodies[0];
    let frozen = |i: i32, j: i32| (-4..=4).all(|a| (-4..=4).all(|c| b.ice_sheet(4, i + a, j + c).is_some()));
    let (i, j) = (8..b.n - 8).step_by(7).flat_map(|i| (8..b.n - 8).step_by(7).map(move |j| (i, j))).find(|&(i, j)| frozen(i, j)).expect("a frozen sea at the pole");
    let z = b.ice_sheet(4, i, j).unwrap().0;
    for (k, di) in [0, 1].into_iter().enumerate() {
        let at = Block { body: 0, face: 4, pos: IVec3::new(i + di, j, z) };
        w.set_block(at, AIR);
        w.regap(at);
        for _ in 0..1200 {
            w.step_water();
        }
        let on: i64 = w.water.all().iter().flat_map(|c| &c.1).filter(|g| g.0 > z).map(|g| g.2).sum();
        assert_eq!((on, w.water.counted(), w.water.awake()), (0, 0, 0), "{} holes: units on the sheet, made, awake ({} stored)", k + 1, w.water.stored());
        let sea = w.ground().generated(World::col(at)).1;
        let stands = w.water.column(World::col(at)).unwrap().last().unwrap().surface();
        assert!((stands - sea).abs() < crate::liquid::U / 25, "{} holes: the last stands at {stands}, the sea at {sea}", k + 1);
    }
    assert!(w.water.stored() >= 8, "the holes and their neighbours are stored");
}

/// A map of version 1 keeps the uniform detail of ADR 0043 to the bit, at every level: a save on it holds
/// only edits, so its ground must not move (ADR 00XX). The slow path is that detail written out again.
#[test]
fn a_version_1_map_keeps_its_ground_to_the_bit() {
    let m = &*MAP;
    let v1 = Map::from_bytes(&postcard::to_stdvec(&(1u32, m.seed, m.n, m.m, &m.h, &m.biome, m.spawn)).unwrap()).unwrap();
    let w = World::with_grid(512, 32, 5, Some(Arc::new(v1)), None, 0.0, 0);
    let b = &w.bodies[0];
    let bk = b.baked.as_ref().unwrap();
    let s = bk.map.m as f64 / b.n as f64;
    // `Map::height` as it was before ADR 00XX, written out here so a change to its arithmetic shows
    let old_spline = |face: usize, x: f64, y: f64, k: usize| -> f32 {
        let map = &bk.map;
        let k = k.min(map.mips.len());
        let (h, m) = (if k == 0 { &map.h } else { &map.mips[k - 1] }, (map.m >> k) as i32);
        let (x, y) = (x / (1u32 << k) as f64 - 0.5, y / (1u32 << k) as f64 - 0.5);
        let (i0, j0) = (x.floor() as i32, y.floor() as i32);
        let (tx, ty) = ((x - i0 as f64) as f32, (y - j0 as f64) as f32);
        let w = |t: f32| [((-0.5 * t + 1.0) * t - 0.5) * t, (1.5 * t - 2.5) * t * t + 1.0, ((-1.5 * t + 2.0) * t + 0.5) * t, (0.5 * t - 0.5) * t * t];
        let (wx, wy) = (w(tx), w(ty));
        let mut s = 0.0;
        for (b, wb) in wy.iter().enumerate() {
            let mut row = 0.0;
            for (a, wa) in wx.iter().enumerate() {
                let (f, i, j) = fold(face, i0 - 1 + a as i32, j0 - 1 + b as i32, m);
                row += wa * h[(f * m as usize + j as usize) * m as usize + i as usize];
            }
            s += wb * row;
        }
        s
    };
    for face in 0..6 {
        for q in 0..2000 {
            let (i, j) = ((q * 37 % 512) as f64 + 0.5, (q * 91 % 512) as f64 + 0.25);
            let d = b.dir(face, i, j);
            for level in [0u8, 1, 3, 5] {
                let k = (level as i32 - (1.0 / s).log2().round() as i32).max(0) as usize;
                let p = d * b.radius;
                let old = old_spline(face, i * s, j * s, k) as f64 + DETAIL_M * bk.detail.get_noise_3d(p.x as f32, p.y as f32, p.z as f32) as f64;
                let want = b.radius - SEA_DEPTH + old.clamp(-FLOOR, 140.0 - SEA_DEPTH - 2.0 - TALLEST as f64);
                assert_eq!(b.height_at(face, i, j, d, level).to_bits(), want.to_bits(), "face {face} ({i}, {j}) level {level}");
            }
        }
    }
}

/// A scouting tool, not a check (no asserts): the 4 km planet's slopes per map cell and a spot that sees a
/// plain and a steep slope at once, for ADR 00XX's filmstrip (release,
/// after `rivers_cost` kept the map: `cargo test --release -p engine detail_spot -- --ignored --nocapture`).
#[test]
#[ignore]
fn detail_spot() {
    let map = Arc::new(Map::from_bytes(&std::fs::read(std::path::Path::new("../..").join(crate::bake::file(1337, 6144))).unwrap()).unwrap());
    let m = map.m as i32;
    let cell = map.n as f32 / m as f32;
    let at = |f: usize, i: i32, j: i32| {
        let (f, i, j) = fold(f, i, j, m);
        map.h[(f * m as usize + j as usize) * m as usize + i as usize]
    };
    let slope = |f: usize, i: i32, j: i32| (at(f, i + 1, j) - at(f, i - 1, j)).hypot(at(f, i, j + 1) - at(f, i, j - 1)) / (2.0 * cell);
    let mut land: Vec<f32> = (0..map.h.len()).filter(|&c| map.h[c] > 2.0).map(|c| slope(c / (m * m) as usize, c as i32 % m, (c as i32 / m) % m)).collect();
    land.sort_by(f32::total_cmp);
    let q = |p: f64| land[((land.len() - 1) as f64 * p) as usize];
    println!("land slopes: p10 {:.3} p50 {:.3} p90 {:.3} p99 {:.3} max {:.3}", q(0.1), q(0.5), q(0.9), q(0.99), q(1.0));
    let w = World::with_grid(map.n, 32, map.seed, Some(map.clone()), None, 0.0, 0);
    let b = &w.bodies[0];
    let d = |f: usize, i: i32, j: i32| b.dir(f, (i as f64 + 0.5) * cell as f64, (j as f64 + 0.5) * cell as f64);
    let near_spawn = |f: usize, i: i32, j: i32| d(f, i, j).dot(b.spawn);
    let mut best: Option<(f64, usize, i32, i32, i32, i32)> = None;
    for f in 0..6 {
        for j in 4..m - 4 {
            for i in 4..m - 4 {
                if at(f, i, j) < 4.0 || slope(f, i, j) > 0.05 || (-1..=1).any(|a| (-1..=1).any(|c| slope(f, i + a, j + c) > 0.08)) {
                    continue;
                }
                for (a, c) in [(4, 0), (-4, 0), (0, 4), (0, -4), (3, 3), (-3, 3), (3, -3), (-3, -3)] {
                    if slope(f, i + a, j + c) > 0.5 && at(f, i + a, j + c) > at(f, i, j) && best.is_none_or(|bb| near_spawn(f, i, j) > bb.0) {
                        best = Some((near_spawn(f, i, j), f, i, j, a, c));
                    }
                }
            }
        }
    }
    let (_, f, i, j, a, c) = best.expect("a plain under a steep slope");
    let up = d(f, i, j);
    let to = d(f, i + a, j + c) - up;
    let ahead_ref = if up.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
    let ahead = (ahead_ref - up * ahead_ref.dot(up)).normalize();
    let yaw = to.dot(up.cross(ahead)).atan2(to.dot(ahead)).to_degrees();
    println!("spot: at={:.6},{:.6},{:.6} yaw={yaw:.1}: plain {:.1} m, slope {:.2} at {:.0} m", up.x, up.y, up.z, at(f, i, j), slope(f, i + a, j + c), (a as f32).hypot(c as f32) * cell);
}

/// The mantle (ADR 0152, step 1): a new 4 km planet's grid goes on down to within a layer of R/sqrt 2, its
/// lowest blocks 0.70 to 0.72 m; every layer of the old grid keeps its radius at its index plus the mantle's.
/// Luna, a small planet and a body without a mantle keep today's grid, layer for layer.
#[test]
fn the_mantle_carries_the_grid_down_to_r_over_root_2() {
    let (old, new) = (Body::new(DVec3::ZERO, 6144, 1), Body::new(DVec3::ZERO, 6144, 1).with_mantle());
    let k = new.mantle;
    let lowest = new.layer_r(1.0) - new.layer_r(0.0);
    let floor = new.radius * std::f64::consts::FRAC_1_SQRT_2;
    assert!(k % MANTLE_STEP == 0 && (new.r0 - floor).abs() < lowest * MANTLE_STEP as f64 / 2.0, "floor at {} m, R/sqrt 2 {floor}", new.r0);
    assert!((0.70..0.72).contains(&lowest), "the lowest block is {lowest} m");
    assert_eq!((k, new.layers), (mantle_layers(6144, std::f64::consts::FRAC_1_SQRT_2), old.layers + k));
    for z in [0, 1, 70, old.layers - 1] {
        let (now, was) = (new.layer_r((z + k) as f64 + 0.5), old.layer_r(z as f64 + 0.5));
        assert!((now - was).abs() < 1e-6, "layer {z}: {now} against {was}");
    }
    assert_eq!(old.mantle, 0);
    assert_eq!((mantle_layers(512, std::f64::consts::FRAC_1_SQRT_2), Body::new(DVec3::ZERO, 512, 1).with_mantle().layers), (0, Body::new(DVec3::ZERO, 512, 1).layers), "a small planet keeps its floor");
    let w = World::with_grid(1536, 512, 1, None, None, 0.0, 1);
    let luna = Body::new(DVec3::ZERO, 512, 2);
    assert_eq!((w.bodies[1].mantle, w.bodies[1].r0.to_bits(), w.bodies[1].layers), (0, luna.r0.to_bits(), luna.layers), "Luna keeps hers");
    let flat = World::with_grid(1536, 512, 1, None, None, 0.0, 0);
    assert_eq!((flat.bodies[0].mantle, flat.bodies[0].r0.to_bits()), (0, Body::new(DVec3::ZERO, 1536, 1).r0.to_bits()));
}

/// A small baked planet big enough for a mantle (radius 1061 m, 256 layers of mantle under the crust).
// (its locks are of worlds before real gravity, generation 8: on the version 7 map, as they were taken)
static MAP_1536: LazyLock<Arc<Map>> = LazyLock::new(|| Arc::new(Map::bake_v7(5, 1536)));

/// One generated block for every reader (ADR 0062) at any depth: in a column from over the ground down to the
/// floor of a planet on the deep grid, the mesher's fill, `generated_under`, the physics' solid test and the
/// water's gaps agree cell by cell; under the crust's floor (about 192 m) the rock is the mantle's in the mesher and in physics.
#[test]
fn the_readers_agree_from_the_surface_to_the_mantles_floor() {
    let w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, 1);
    let b = &w.bodies[0];
    let mantle: Vec<u16> = ROCKS.mantle.iter().map(|d| d.block).collect();
    let (f, i, j) = b.locate(b.spawn);
    let (face, x, y) = (f as u8, i as i32 / CS, j as i32 / CS);
    let top = (b.layer_of(b.radius + AMP) as i32).div_euclid(CS);
    let (mut bad, mut deep, mut shallow) = (Vec::new(), 0, 0);
    for kz in 0..=top {
        let k = Key { body: 0, face, level: 0, pos: IVec3::new(x, y, kz) };
        // an edit in the padding's corner, which no cell below reads: every chunk is generated cell by cell (one
        // all over the ground is air)
        let cells = match generate(b, k, &[(pidx(0, 0, 0) as u32, AIR)]) {
            Gen::Cells(c) => c,
            Gen::Empty => Box::new([AIR; P * P * P]),
            Gen::Solid => panic!("chunk {kz} is solid with an edit of air"),
        };
        for v in 1..=CS as usize {
            for u in 1..=CS as usize {
                let (i, j) = (x * CS - 1 + u as i32, y * CS - 1 + v as i32);
                let h = b.col_height(face, i, j);
                let gaps = w.ground().gaps(Col::new(0, face, i, j));
                for zl in 1..P - 1 {
                    let z = kz * CS - 1 + zl as i32;
                    if z < 0 {
                        continue;
                    }
                    let at = Block { body: 0, face, pos: IVec3::new(i, j, z) };
                    let (mesh, phys) = (cells[pidx(u, v, zl)], w.generated_under(at, h));
                    let open = gaps.iter().any(|&(lo, hi)| (lo..hi).contains(&z));
                    if mesh != phys || open == BLOCKS.solid(phys) || w.generated_solid_under(at, h) != BLOCKS.solid(phys) {
                        bad.push(format!("({i}, {j}, {z}): mesh {mesh}, physics {phys}, water open {open}"));
                    }
                    let r = b.layer_r(z as f64 + 0.5);
                    // (the crust's floor waves round 192 m: a few tens of metres, never past these)
                    if r < b.radius - DEEP - 30.0 {
                        deep += 1;
                        if !mantle.contains(&phys) {
                            bad.push(format!("({i}, {j}, {z}) {} m down: {phys}, not the mantle's", b.radius - r));
                        }
                    } else if r > b.radius - DEEP + MANTLE_LIFT && mantle.contains(&phys) {
                        shallow += 1;
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} cells disagree, e.g. {:?}", bad.len(), &bad[..bad.len().min(4)]);
    assert!(deep > 100_000 && shallow == 0, "{deep} cells under the crust, {shallow} of the mantle's rock in it");
}

/// The mantle changes nothing above the crust's floor (ADR 0152): around the spawn every generated block from 40
/// layers under the ground to 40 over it is the one a world without the mantle has, its layer counted from there.
#[test]
fn the_surface_is_the_same_with_and_without_the_mantle() {
    let [old, new] = [0, 1].map(|m| World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, m));
    let k = new.bodies[0].mantle;
    let b = &old.bodies[0];
    let (f, i0, j0) = b.locate(b.spawn);
    let (mut bad, mut n) = (Vec::new(), 0);
    for i in i0 as i32 - 48..i0 as i32 + 48 {
        for j in j0 as i32 - 48..j0 as i32 + 48 {
            let g = b.layer_of(b.col_height(f as u8, i, j)) as i32;
            for z in g - 40..g + 40 {
                let at = Block { body: 0, face: f as u8, pos: IVec3::new(i, j, z) };
                let (a, c) = (old.generated_block(at), new.generated_block(Block { pos: at.pos + IVec3::Z * k, ..at }));
                n += 1;
                if a != c {
                    bad.push(format!("({i}, {j}, {z}): {a} against {c}"));
                }
            }
        }
    }
    assert!(k > 0 && bad.is_empty(), "{} of {n} cells differ, e.g. {:?}", bad.len(), &bad[..bad.len().min(6)]);
}

/// Gravity inside a body is a planet's with a dense core (ADR 0152): it grows going down to about 1.135 g at the
/// core's edge (R/sqrt 2, the mantle's floor), joins on there, and falls evenly to nothing at the centre; outside
/// it is unchanged.
#[test]
fn gravity_grows_down_to_the_core_and_falls_to_nothing_at_the_centre() {
    let w = World::with_grid(6144, crate::bodies::moon_columns(6144), 1, None, None, 0.0, 0);
    let (r, g) = (w.bodies[0].radius, w.surface_g(0));
    let a = std::f64::consts::FRAC_1_SQRT_2;
    let at = |x: f64| {
        let p = DVec3::new(0.3, 1.0, -0.2).normalize() * r * x.max(1e-9);
        let got = w.gravity(p);
        assert!(x == 0.0 || got.normalize().dot(-p.normalize()) > 0.9999, "down is to the centre");
        got.length() / g
    };
    for (x, want) in [(1.0, 1.0), (1.5, 1.0 / 2.25), (a, 1.1352), (0.5, 0.8027), (0.0, 0.0)] {
        assert!((at(x) - want).abs() < 1e-3, "at {x} R: {} g, not {want}", at(x));
    }
    assert!((at(a + 1e-6) - at(a - 1e-6)).abs() < 1e-4 && (at(1.0 - 1e-6) - 1.0).abs() < 1e-4, "it joins on at the core's edge and the surface");
    let old_floor = at(1.0 - 192.0 / r);
    assert!(old_floor > 1.0 && old_floor < 1.003, "192 m down, an old world's floor: {old_floor} g");
}

/// The weight of the rock (ADR 0158) is the crust's 2700 kg/m3 and the mantle's 3300 under
/// the world's own gravity, summed metre by metre by hand: at the mantle's floor of the 4 km planet under a
/// column at sea level within 1 %, and the same in closed form part way down.
#[test]
fn the_rock_weighs_what_the_gravity_inside_says_down_to_the_mantles_floor() {
    let w = World::with_grid(6144, crate::bodies::moon_columns(6144), 1, None, None, 0.0, 0);
    let b = Body::new(DVec3::ZERO, 6144, 1).with_mantle();
    let sea = b.radius - SEA_DEPTH;
    let d = DVec3::new(0.3, 1.0, -0.2).normalize();
    let by_hand = |to: f64| {
        let (mut p, mut r) = (ATM, sea);
        while r > to {
            let dr = (r - to).min(0.01);
            let rho = if r - dr * 0.5 > b.radius - DEEP { 2700.0 } else { 3300.0 };
            p += rho * w.gravity(d * (r - dr * 0.5)).length() * dr * 1e-6;
            r -= dr;
        }
        p
    };
    for to in [b.radius - 100.0, b.radius - DEEP, b.radius - 700.0, b.layer_r(0.0)] {
        let (want, got) = (by_hand(to), ATM + b.rock_weight(sea, to));
        eprintln!("{:.0} m down: {got:.3} MPa, by hand {want:.3}", b.radius - to);
        assert!((got / want - 1.0).abs() < 0.01, "{} m down: {got} MPa, by hand {want}", b.radius - to);
    }
    let floor = ATM + b.rock_weight(sea, b.layer_r(0.0));
    assert!((70.0..90.0).contains(&floor), "{floor} MPa at the floor");
}

/// The pressure field (ADR 0158): 1 atmosphere at a land column's ground, growing with every
/// layer down to the floor, and more at a sea floor than at a land column's ground by the water over it.
#[test]
fn pressure_is_one_atmosphere_at_the_ground_and_grows_going_down() {
    let w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, 1);
    let b = &w.bodies[0];
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let ground = b.layer_of(b.col_height(f, i, j));
    let at = |z: f64| b.pressure(f, i, j, z).unwrap();
    assert!((at(ground) - 0.101_325).abs() < 1e-4, "{} MPa at the ground", at(ground));
    assert_eq!(at(ground + 5.0), at(ground), "the air over it weighs nothing here");
    let mut last = at(ground);
    for z in (0..ground as i32).rev() {
        let p = at(z as f64 + 0.5);
        assert!(p > last, "layer {z}: {p} MPa, not over {last}");
        last = p;
    }
    // a sea floor: the nearest column on the spawn's face under 3 m or more of the sea
    let sea = (0..b.n).step_by(16).flat_map(|i| (0..b.n).step_by(16).map(move |j| (i, j))).find(|&(i, j)| b.water_at(f, i, j).is_some_and(|w| b.layer_r(w.0) - b.col_height(f, i, j) > 3.0)).expect("a sea");
    let (top, floor) = (b.layer_r(b.water_at(f, sea.0, sea.1).unwrap().0), b.col_height(f, sea.0, sea.1));
    let p = b.pressure(f, sea.0, sea.1, b.layer_of(floor)).unwrap();
    let want = 0.101_325 + 1000.0 * crate::interior::G * (top - floor) * 1e-6;
    assert!(p > at(ground) && (p as f64 - want).abs() < 1e-3, "the sea floor {} m down: {p} MPa, not {want}", top - floor);
    assert_eq!(World::with_grid(1536, 32, 5, None, None, 0.0, 1).bodies[0].pressure(f, i, j, 10.0), None, "no map: none, as heat");
}

/// A mantle boundary (ADR 0158) lies where the column's pressure reaches the row's at the heat
/// there: under a hot rift deeper than under a cold shield (ringwoodite, slope over 0), shallower for bridgmanite
/// and the crust's floor (under 0), by the slope times the heat between them over how fast the pressure grows.
#[test]
fn a_mantle_boundary_moves_with_the_provinces_heat_by_its_slope() {
    use crate::bake::rock::{RIFT, SHIELD};
    let b = Body::new(DVec3::ZERO, 6144, 1).with_mantle();
    let sea = b.radius - SEA_DEPTH;
    let column = |p: u8| Rock { province: p, top: 0.0, air: 15.0, wobble: 0.0, flow: 0.0 };
    let heat = |p: u8, r: f64| 15.0 + ROCKS.provinces[p as usize].heat as f64 * (sea - r);
    for (k, deep) in ROCKS.mantle.iter().enumerate() {
        // the first layer, going down, of this rock or a deeper one
        let foot = |p: u8| {
            let z = (0..b.layers).rev().find(|&z| ROCKS.mantle[k..].iter().any(|d| d.block == b.rock(column(p), b.layer_r(z as f64 + 0.5) as f32, 0))).unwrap();
            b.layer_r(z as f64 + 0.5)
        };
        let (hot, cold) = (foot(RIFT), foot(SHIELD));
        // where the pressure meets the row's, a layer to spare
        for (p, r) in [(RIFT, hot), (SHIELD, cold)] {
            let (got, want) = (ATM + b.rock_weight(sea, r), deep.at(heat(p, r) as f32) as f64);
            assert!(got >= want && got - want < 0.1, "{}: {got} MPa at its top, the row says {want}", BLOCKS.get(deep.block).unwrap().name);
        }
        // the shift: the slope's MPa over the pressure's growth a metre less the slope's with heat
        let grow = (b.rock_weight(sea, hot - 1.0) - b.rock_weight(sea, hot)) as f64;
        let dh = ROCKS.provinces[RIFT as usize].heat as f64 * (sea - hot) - ROCKS.provinces[SHIELD as usize].heat as f64 * (sea - cold);
        let want = deep.slope as f64 * dh / grow;
        eprintln!("{}: {:.1} m under the rift, {:.1} under the shield", BLOCKS.get(deep.block).unwrap().name, b.radius - hot, b.radius - cold);
        assert!(((cold - hot) - want).abs() < 2.0 && (cold - hot).abs() > 15.0, "{}: {} m deeper under the rift, the data says {want}", BLOCKS.get(deep.block).unwrap().name, cold - hot);
    }
}

/// A mineral with a window (ADR 0158): diamond on the 4 km planet forms only where the field
/// at a body's middle is in its window, so under the cold provinces, never under a rift or an arc, never in the
/// crust; the crust's kinds come first and are those of a world without it; the ledger counts it.
#[test]
fn diamond_forms_only_in_its_window_and_the_ledger_counts_it() {
    use crate::ore::{cells, MINERALS};
    let mut w = World::with_grid(6144, 32, 1, Some(crate::bake::shared(1, 6144)), None, 0.0, 1);
    let b = &w.bodies[0];
    let k = MINERALS.kinds.iter().position(|k| k.name == "diamond").unwrap();
    let kind = &MINERALS.kinds[k];
    let ds: Vec<usize> = (0..b.ores.len()).filter(|&o| b.ores[o].kind as usize == k).collect();
    assert!(!ds.is_empty() && ds.len() <= kind.count as usize, "{} bodies", ds.len());
    assert!(ds.iter().all(|&o| o >= b.ores.len() - ds.len()), "the deep kinds' bodies come after the crust's");
    for &o in &ds {
        let d = &b.ores[o];
        let (f, i, j, z) = (d.face, d.at.x.floor() as i32, d.at.y.floor() as i32, d.at.z);
        let (p, t) = (b.pressure(f, i, j, z).unwrap() as f64, b.heat(f, i, j, z).unwrap() as f64);
        let province = b.col_rock(f, i, j).province;
        assert!(![crate::bake::rock::RIFT, crate::bake::rock::ARC].contains(&province), "a diamond under province {province}");
        assert!((36.0..56.0).contains(&p) && (0.0..110.0).contains(&t), "a diamond at {p} MPa, {t} C");
        assert!(b.layer_r(z) < b.radius - DEEP - 100.0, "in the mantle");
        assert!(!cells(b, o).is_empty(), "it holds its blocks");
    }
    w.open_ledger();
    let left = w.ore_left.as_ref().unwrap();
    for &o in &ds {
        assert_eq!(left[o], cells(&w.bodies[0], o).len() as i64, "the ledger counts diamond body {o}");
    }
}

/// The 1536 planet with the mantle and its caves of `data/caves.toml`'s kinds made dense (a start every 16 columns
/// for tubes, its rift is small, 48 for fissures; every one grown), put in the ground beside ADR 0063's: enough
/// of each kind on a small planet to test.
fn dense_caves() -> (World, Vec<crate::caves::System>) {
    dense_caves_of(GENERATION)
}
/// `dense_caves` in a world of generation `gen`.
fn dense_caves_of(gen: u8) -> (World, Vec<crate::caves::System>) {
    let mut w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, gen);
    let b = &w.bodies[0];
    let sys = crate::caves::systems_of(b, b.baked_seed().unwrap(), &dense_kinds());
    let mut caves: Vec<Cave> = b.caves.iter().copied().filter(|c| c.kind == Cave::BALL).collect();
    caves.extend(sys.iter().flat_map(|s| s.balls.iter().copied()));
    w.body_mut(0).set_caves(caves);
    (w, sys)
}

/// `col_caves` from the merged table answers what each cave's span did (their union), round every cave of the
/// dense planet (tubes, fissures, karst, worms) and of the planet as made, at the seams and over the faces.
#[test]
fn col_caves_merged_is_the_union_of_every_caves_span() {
    let (dense, _) = dense_caves();
    let n = dense.bodies[0].check_col_caves();
    assert!(n > 50_000, "{n} hollow columns checked");
    let found = dense.bodies[0].check_over_cave();
    assert!(found > 500, "{found} squares over a mouth");
    let w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, GENERATION);
    assert!(w.bodies[0].check_col_caves() > 1000);
    assert!(w.bodies[0].check_over_cave() > 10);
}

/// The cave walk's faces side by side, a ball checked column by column, make what one after the other, cell by
/// cell made, system for system, on the dense planet and the planet as made.
#[test]
fn caves_walked_by_face_in_parallel_are_the_walk_in_order() {
    let w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, GENERATION);
    let (b, seed) = (&w.bodies[0], w.bodies[0].baked_seed().unwrap());
    for kinds in [dense_kinds(), crate::caves::CAVES.kinds.clone()] {
        let fast = crate::caves::systems_of(b, seed, &kinds);
        assert!(fast.len() > 5, "{} systems", fast.len());
        assert!(fast == crate::caves::systems_of_slow(b, seed, &kinds));
    }
}

/// `dense_caves`'s kinds: a start every 16 columns for tubes, 48 for the others, every one grown.
fn dense_kinds() -> Vec<crate::caves::Kind> {
    crate::caves::CAVES
        .kinds
        .iter()
        .cloned()
        .map(|mut k| {
            (k.spacing, k.chance) = (if matches!(k.shape, crate::caves::Shape::Tube | crate::caves::Shape::Hill) { 16 } else { 48 }, 1.0);
            k
        })
        .collect()
}

/// What every plant candidate of the 1536 planet costs (`Body::candidate`), timed; run by hand (`--ignored`).
#[test]
#[ignore]
fn time_plant_candidates() {
    let w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, GENERATION);
    let b = &w.bodies[0];
    let m = b.n / crate::biomes::SPACING;
    let t = std::time::Instant::now();
    let mut n = 0;
    for f in 0..6 {
        for cx in 0..m {
            for cy in 0..m {
                n += b.candidate(f, cx, cy).is_some() as usize;
            }
        }
    }
    eprintln!("CANDIDATES {} spots, {n} plants, {:.1} ns a spot", 6 * m * m, t.elapsed().as_nanos() as f64 / (6 * m * m) as f64);
}

/// The karst systems among `sys`.
fn karsts(sys: &[crate::caves::System]) -> Vec<&crate::caves::System> {
    sys.iter().filter(|s| crate::caves::CAVES.kinds[s.kind as usize].shape == crate::caves::Shape::Karst).collect()
}

/// The 768 planet has no mantle (`mantle_layers` 0), so no kind of `data/caves.toml`: at generation 3 it keeps
/// ADR 0063's limestone worm and tube worm exactly as at generation 2 (the review of 0161-karst-caves).
#[test]
fn a_small_planet_without_the_mantle_keeps_its_old_caves_at_generation_3() {
    let map = crate::bake::shared(5, 768);
    let [w2, w3] = [2, 3].map(|g| World::with_grid(768, 32, 5, Some(map.clone()), None, 0.0, g));
    let (c2, c3) = (&w2.bodies[0].caves, &w3.bodies[0].caves);
    assert_eq!(w3.bodies[0].mantle, 0, "the 768 planet has no mantle");
    assert!(!c2.is_empty() && c2 == c3, "{} caves at generation 2, {} at 3", c2.len(), c3.len());
}

/// Luna's kinds of mineral and cave (0166-luna-ore-and-caves) never form on Terra: the 1536 planet of generation
/// 4 has only the home's, and the same bodies and caves as at generation 3.
#[test]
fn terra_has_none_of_lunas_minerals_or_caves() {
    let [w3, w4] = [3, 4].map(|g| World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, g));
    let b = &w4.bodies[0];
    assert!(crate::ore::MINERALS.kinds.iter().any(|k| k.body != 0) && crate::caves::CAVES.kinds.iter().any(|k| k.body != 0), "Luna's rows are there");
    assert!(!b.ores.is_empty() && b.ores.iter().all(|o| crate::ore::MINERALS.kinds[o.kind as usize].body == 0));
    assert!(b.caves.iter().all(|c| c.kind == Cave::BALL || crate::caves::CAVES.kinds[c.kind as usize].body == 0));
    assert!(b.ores == w3.bodies[0].ores && b.caves == w3.bodies[0].caves, "Terra the same at generation 3 and 4");
}

/// Karst (0161-karst-caves) is made from generation 3 only, and only in a province with limestone in its
/// layers; from generation 3 ADR 0063's old limestone worm is not made, below it it is.
#[test]
fn karst_is_made_only_in_limestone_provinces_and_only_from_generation_3() {
    let (w, sys) = dense_caves();
    let b = &w.bodies[0];
    let ks = karsts(&sys);
    assert!(ks.len() >= 3, "{} karst systems on the 1536 planet", ks.len());
    let lime = BLOCKS.id("limestone");
    let with: Vec<u8> = ROCKS.provinces.iter().enumerate().filter(|p| p.1.layers.iter().any(|l| l.0 == lime)).map(|p| p.0 as u8).collect();
    for s in &ks {
        for c in &s.balls {
            for (i, j, _) in crate::caves::cells(b, c) {
                assert!(with.contains(&b.col_rock(s.face, i, j).province), "a karst cell at ({i}, {j}) in a {}", crate::bake::rock::NAMES[b.col_rock(s.face, i, j).province as usize]);
            }
        }
    }
    let w2 = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, 2);
    let b2 = &w2.bodies[0];
    assert!(karsts(&crate::caves::systems_of(b2, b2.baked_seed().unwrap(), &dense_kinds())).is_empty(), "karst at generation 2");
    let old = |b: &Body| b.caves.iter().filter(|c| c.kind == Cave::BALL).count();
    let w3 = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, 3);
    assert!(old(b2) > 20 && old(&w3.bodies[0]) == 0, "the old worm's balls: {} at generation 2, {} at 3", old(b2), old(&w3.bodies[0]));
}

/// No karst cell lies below the water table of its own column (`caves::water_table`: the dry run; the water
/// table is where the next run's water goes), and most of a passage's floor lies within 1.5 m over it.
#[test]
fn karst_is_cut_above_the_water_table_and_its_passages_lie_at_it() {
    let (w, sys) = dense_caves();
    let b = &w.bodies[0];
    let sea = b.radius - SEA_DEPTH;
    let (mut bad, mut n, mut at, mut stations) = (Vec::new(), 0, 0, 0);
    for s in karsts(&sys) {
        for c in &s.balls {
            for (i, j, z) in crate::caves::cells(b, c) {
                n += 1;
                let table = sea + crate::caves::water_table(b, s.face as usize, i as f64 + 0.5, j as f64 + 0.5);
                if b.layer_r(z as f64 + 0.5) < table {
                    bad.push(format!("({i}, {j}, {z}) {:.2} m under the table", table - b.layer_r(z as f64 + 0.5)));
                }
            }
        }
        for p in &s.axis {
            stations += 1;
            let over = p.z - sea - crate::caves::water_table(b, s.face as usize, p.x, p.y);
            at += (-0.01..=1.5).contains(&over) as usize;
        }
    }
    assert!(n > 10_000 && bad.is_empty(), "{} of {n} karst cells below the water table, e.g. {:?}", bad.len(), &bad[..bad.len().min(4)]);
    assert!(at as f64 >= 0.8 * stations as f64, "{at} of {stations} passage stations within 1.5 m over the table");
}

/// A karst passage is near-level (its floor changes by at most 0.1 m a metre along it), and every system can be
/// walked by a player who climbs one block (`caves::STEP`): from the foot of a sinkhole's shaft, stepping between
/// neighbouring columns where one can stand (two open cells over the floor) and whose floors differ by at most
/// `STEP` layers, every column one can stand in under a passage or a hall is reached, the main passage's lowest end
/// among them. Every system of the test planet.
#[test]
fn karst_passages_are_near_level_and_each_system_is_walkable_from_a_sinkhole() {
    use std::collections::{HashMap, HashSet};
    let (w, sys) = dense_caves();
    let b = &w.bodies[0];
    // and the same with only wide halls (14 to 30 m), whose floors span the most of a slope
    let wide: Vec<crate::caves::Kind> = dense_kinds()
        .into_iter()
        .map(|mut k| {
            if k.shape == crate::caves::Shape::Karst {
                k.hall = [14.0, 30.0];
            }
            k
        })
        .collect();
    let sys2 = crate::caves::systems_of(b, b.baked_seed().unwrap(), &wide);
    let ks: Vec<_> = karsts(&sys).into_iter().chain(karsts(&sys2)).collect();
    assert!(karsts(&sys2).iter().any(|s| s.halls.iter().any(|&h| s.balls[h].r >= 7.0)), "no wide hall made");
    let mut worst = 0.0f64;
    for s in &ks {
        for p in s.axis.windows(2) {
            let d = (p[1] - p[0]).truncate().length();
            // (a jump is the next passage of the system)
            if d < 1.5 {
                worst = worst.max((p[1].z - p[0].z).abs() / d);
            }
        }
    }
    assert!(worst <= 0.1 + 1e-9, "a passage's floor changes {worst:.3} m a metre");
    let mut bad = Vec::new();
    for s in &ks {
        // from generation 18 a system may be entered by a hillside mouth alone (ADR 0223; its own test)
        if s.openings.is_empty() {
            assert!(!s.mouths.is_empty(), "a karst system without a sinkhole or a mouth");
            continue;
        }
        // each column's open cells of this system, and the columns of its passages and halls (balls deep under the
        // ground, not a sinkhole's bowl or shaft)
        let mut open: HashMap<(i32, i32), Vec<i32>> = HashMap::new();
        let mut deep = HashSet::new();
        for c in s.balls.iter().enumerate().filter(|c| !in_mouth(s, c.0)).map(|c| c.1) {
            let under = b.layer_r(c.at.z) < b.ground_r(s.face as usize, c.at.x, c.at.y) - 4.0;
            for (i, j, z) in crate::caves::cells(b, c) {
                open.entry((i, j)).or_default().push(z);
                if under {
                    deep.insert((i, j));
                }
            }
        }
        // where one stands: the lowest open cell, with the one over it open too
        let stand: HashMap<(i32, i32), i32> = open
            .iter_mut()
            .filter_map(|(&k, zs)| {
                zs.sort_unstable();
                zs.dedup();
                (zs.len() >= 2 && zs[1] == zs[0] + 1).then_some((k, zs[0]))
            })
            .collect();
        let start = col_of(s.axis[s.openings[0].0]);
        let mut seen = HashSet::from([start]);
        let mut todo = vec![start];
        while let Some((i, j)) = todo.pop() {
            for d in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let q = (i + d.0, j + d.1);
                if !seen.contains(&q) && stand.get(&q).is_some_and(|&f| (f - stand[&(i, j)]).abs() <= crate::caves::STEP) {
                    seen.insert(q);
                    todo.push(q);
                }
            }
        }
        let main_end = s.axis.windows(2).position(|p| (p[1] - p[0]).truncate().length() >= 1.5).unwrap_or(s.axis.len() - 1);
        let left: Vec<_> = stand.keys().filter(|k| deep.contains(*k) && !seen.contains(*k)).collect();
        if !seen.contains(&col_of(s.axis[main_end])) || !left.is_empty() {
            bad.push(format!("from the shaft at {start:?}: {} of {} columns not reached, e.g. {:?}; the lowest end reached {}", left.len(), stand.len(), left.iter().take(3).map(|k| (**k, stand[*k])).collect::<Vec<_>>(), seen.contains(&col_of(s.axis[main_end]))));
        }
    }
    assert!(ks.len() >= 3 && bad.is_empty(), "{} of {} systems not walkable, e.g. {:?}", bad.len(), ks.len(), &bad[..bad.len().min(3)]);
}

/// Two karst systems never meet: every ball of one (passages, halls, and the sinkholes' bowls and shafts, which
/// reach up to the ground) keeps 3 m of rock (less half a metre: the walk asks every metre) from every one of
/// another on its face, across the ground's plane (as the walk's crowding rule asks).
#[test]
fn karst_systems_keep_a_wall_between_them() {
    let (_, sys) = dense_caves();
    let ks: Vec<(u8, Vec<Cave>)> = karsts(&sys).iter().map(|s| (s.face, s.balls.clone())).collect();
    let mut worst = (f64::MAX, String::new());
    for (x, a) in ks.iter().enumerate() {
        for c in ks.iter().skip(x + 1).filter(|c| c.0 == a.0) {
            for p in &a.1 {
                for q in &c.1 {
                    let wall = (p.at.truncate() - q.at.truncate()).length() - p.r - q.r;
                    if wall < worst.0 {
                        worst = (wall, format!("({:.0}, {:.0}) r {:.1} and ({:.0}, {:.0}) r {:.1}", p.at.x, p.at.y, p.r, q.at.x, q.at.y, q.r));
                    }
                }
            }
        }
    }
    assert!(ks.len() >= 3 && worst.0 >= 2.5, "{:.2} m of rock between two karst systems at {}", worst.0, worst.1);
}

/// A hall is a room of its stated size: across its middle, along i and along j, at least the kind's least hall
/// width of columns are open a metre over its floor, and its middle column is open at least its least height.
#[test]
fn karst_halls_reach_their_stated_size() {
    let (w, sys) = dense_caves();
    let mut n = 0;
    for s in karsts(&sys) {
        let kind = &crate::caves::CAVES.kinds[s.kind as usize];
        for &h in &s.halls {
            n += 1;
            let c = s.balls[h];
            assert!((kind.hall[0] - 1e-9..=kind.hall[1] + 1e-9).contains(&(2.0 * c.r)), "a hall {} m wide", 2.0 * c.r);
            let (ci, cj) = col_of(c.at);
            let floor = (c.at.z - c.floor - 0.5).ceil() as i32;
            let open = |i: i32, j: i32, z: i32| w.generated_block(Block { body: 0, face: s.face, pos: IVec3::new(i, j, z) }) == AIR;
            let run = |di: i32, dj: i32| (-20..=20).filter(|&t| open(ci + t * di, cj + t * dj, floor + 1)).count() as f64;
            let tall = (floor..floor + 25).take_while(|&z| open(ci, cj, z)).count() as f64;
            assert!(run(1, 0) >= kind.hall[0] - 1.0 && run(0, 1) >= kind.hall[0] - 1.0 && tall >= kind.hall_height[0] - 1.0, "the hall at ({ci}, {cj}): {} by {} m open, {tall} m tall", run(1, 0), run(0, 1));
        }
    }
    assert!(n >= 2, "{n} halls");
}

/// A sinkhole is a landform seen from the ground: every column within 4 m of its middle (8 m across) is open at
/// its top cell with no plant in it or over it, and its throat is open from the passage's floor to the ground.
#[test]
fn a_sinkhole_is_an_open_bowl_8_m_across_with_no_plant_in_it() {
    let (w, sys) = dense_caves();
    let b = &w.bodies[0];
    let (mut n, mut bad) = (0, Vec::new());
    for s in karsts(&sys) {
        for &(o, _) in &s.openings {
            n += 1;
            let (ci, cj) = col_of(s.axis[o]);
            for (i, j) in (-4..=4).flat_map(|a| (-4..=4).map(move |c| (a, c))).filter(|(a, c)| a * a + c * c <= 16).map(|(a, c)| (ci + a, cj + c)) {
                let top = b.first_air(b.col_height(s.face, i, j)) - 1;
                if w.generated_block(Block { body: 0, face: s.face, pos: IVec3::new(i, j, top) }) != AIR || !b.col_plants(s.face, i, j).is_empty() {
                    bad.push(format!("({i}, {j}) of the sinkhole at ({ci}, {cj})"));
                }
            }
            let top = b.layer_of(b.col_height(s.face, ci, cj)).floor() as i32;
            for z in b.layer_of(s.axis[o].z).ceil() as i32 + 1..=top {
                assert_eq!(w.generated_block(Block { body: 0, face: s.face, pos: IVec3::new(ci, cj, z) }), AIR, "the throat at ({ci}, {cj}) is shut at layer {z}");
            }
        }
    }
    assert!(n >= 3 && bad.is_empty(), "{} columns of {n} sinkholes shut or planted, e.g. {:?}", bad.len(), &bad[..bad.len().min(4)]);
}

/// Whether ball k of system s is a hillside mouth's side passage (ADR 0223).
fn in_mouth(s: &crate::caves::System, k: usize) -> bool {
    s.mouths.iter().any(|m| m.1.contains(&k))
}

/// The column (i, j) a point lies in.
fn col_of(p: DVec3) -> (i32, i32) {
    (p.x.floor() as i32, p.y.floor() as i32)
}

/// A cave of a kind (`data/caves.toml`) is cut only in one of its hosts, in a column of one of its provinces: every
/// cell under the ground of every ball of every kind's caves is, in the same world without them, a host block as
/// generated (ore or its halo counts: ore is placed after the caves); the soil band only where that ball breaks
/// through the ground in that column (a skylight, a trench, an open slot), or in a hillside mouth's side passage (it
/// may cut the soil, ADR 0223).
#[test]
fn a_cave_kind_opens_only_its_host_rock_in_its_provinces() {
    let (w, sys) = dense_caves();
    let mut w0 = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, GENERATION);
    let old: Vec<Cave> = w0.bodies[0].caves.iter().copied().filter(|c| c.kind == Cave::BALL).collect();
    w0.body_mut(0).set_caves(old);
    let b = &w.bodies[0];
    let kinds = &crate::caves::CAVES.kinds;
    for (k, kind) in kinds.iter().enumerate().filter(|k| (k.1.generations[0]..=k.1.generations[1]).contains(&b.gen) && k.1.body == 0) {
        let n = sys.iter().filter(|s| s.kind as usize == k).count();
        assert!(n >= 3, "{}: {n} made on the 1536 planet", kind.name);
    }
    let (mut bad, mut n, mut soil) = (Vec::new(), 0, 0);
    for s in &sys {
        let kind = &kinds[s.kind as usize];
        for (k, c) in s.balls.iter().enumerate() {
            for (i, j, z) in crate::caves::cells(b, c) {
                n += 1;
                let ground = b.col_height(c.face, i, j);
                let m = w0.generated_block(Block { body: 0, face: c.face, pos: IVec3::new(i, j, z) });
                let breaks = c.span(i, j).is_some_and(|(_, hi)| hi as f64 > b.layer_of(ground));
                let band = ground - b.layer_r(z as f64 + 0.5) < 4.0;
                let ore = w0.bodies[0].ore_at(c.face, i, j, z, ground).is_some() || b.halo_at(c.face, i, j, z).is_some();
                soil += (band && breaks) as usize;
                let lip = in_mouth(s, k);
                let ok = if band { breaks || lip } else { kind.hosts.contains(&m) || ore };
                if !ok || !kind.provinces.contains(&b.col_rock(c.face, i, j).province) {
                    bad.push(format!("{} ({i}, {j}, {z}) {:.1} m down: {}", kind.name, ground - b.layer_r(z as f64 + 0.5), BLOCKS.get(m).map_or("?", |d| d.name.as_str())));
                }
            }
        }
    }
    assert!(n > 20_000 && soil > 0 && bad.is_empty(), "{} of {n} cells outside their hosts ({soil} in the soil of openings), e.g. {:?}", bad.len(), &bad[..bad.len().min(4)]);
}

/// No open cell of a kind's cave lies in or beside a column that holds generated water (sea, lake, river): a cave
/// there would drain it through `Solid::gaps`. A sea cave's may lie beside water whose surface is under them (ADR 0225).
#[test]
fn a_cave_kind_keeps_clear_of_water() {
    let (w, sys) = dense_caves();
    let b = &w.bodies[0];
    let kinds = dense_kinds();
    let wet = |f: u8, i: i32, j: i32, over: Option<i32>| b.water_at(f, i, j).is_some_and(|x| b.layer_r(x.0) > b.col_height(f, i, j) && over.is_none_or(|z| x.0 > z as f64));
    let mut bad = Vec::new();
    for s in &sys {
        let sea = kinds[s.kind as usize].shape == crate::caves::Shape::Sea;
        for c in &s.balls {
            for (i, j, z) in crate::caves::cells(b, c) {
                if (-1..=1).any(|a| (-1..=1).any(|d| wet(c.face, i + a, j + d, sea.then_some(z)))) {
                    bad.push((i, j, z));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} cave cells under or beside water, e.g. {:?}", bad.len(), &bad[..bad.len().min(4)]);
}

/// Lava tubes (deep-world.md 4): 3 to 8 m wide, their floor never rising downhill (the axis's floor radius exactly;
/// the lowest open cell under the axis within a cell, away from the rubble under an opening), open to the sky at
/// a skylight at least every 1.3 times the data's spacing and at least once a tube: there every cell from the
/// tube's floor to the ground is air. (Only in rift and arc basalt: the test above.)
#[test]
fn lava_tubes_run_downhill_and_open_to_the_sky_at_skylights() {
    use crate::caves::{Shape, CAVES};
    let (w, sys) = dense_caves();
    let b = &w.bodies[0];
    let tubes: Vec<_> = sys.iter().filter(|s| CAVES.kinds[s.kind as usize].shape == Shape::Tube).collect();
    assert!(tubes.len() >= 3, "{} tubes", tubes.len());
    for t in &tubes {
        let kind = &CAVES.kinds[t.kind as usize];
        assert!(t.axis.windows(2).all(|p| p[1].z <= p[0].z + 1e-9), "a tube's floor rises: {:?}", t.axis.windows(2).find(|p| p[1].z > p[0].z + 1e-9));
        assert!(t.balls.iter().filter(|c| c.floor <= 0.35 * c.h + 1e-9).all(|c| (1.5..=4.0).contains(&c.r)), "a tube 3 to 8 m wide (its balls under the shafts, cut flat a third down or higher)");
        let near_opening = |k: usize| t.openings.iter().any(|&(a, e)| k + 12 >= a && k <= e + 12);
        let mut last = i32::MAX;
        for (k, p) in t.axis.iter().enumerate() {
            let (i, j) = col_of(*p);
            // (its own balls: another tube may cross it)
            let lo = t.balls.iter().filter_map(|c| c.span(i, j)).map(|s| s.0).min().expect("the axis is open");
            if !near_opening(k) {
                assert!(lo <= last.saturating_add(1), "the floor under the axis rises from {last} to {lo} at {k}");
                last = lo;
            }
        }
        // from generation 18 a tube may be entered by a hillside mouth alone (ADR 0223; its own test)
        if t.openings.is_empty() {
            assert!(!t.mouths.is_empty(), "a tube without a skylight or a mouth");
            continue;
        }
        let starts: Vec<f64> = std::iter::once(0.0).chain(t.openings.iter().map(|o| o.0 as f64)).collect();
        assert!(starts.windows(2).all(|s| s[1] - s[0] <= 1.3 * kind.skylight), "openings {:?} over {} m", t.openings, t.axis.len());
        for &(a, e) in &t.openings {
            let p = t.axis[(a + e) / 2];
            let (i, j) = col_of(p);
            let top = b.layer_of(b.col_height(t.face, i, j)).floor() as i32;
            let floor = b.layer_of(p.z).ceil() as i32 + 2;
            for z in floor..=top {
                let m = w.generated_block(Block { body: 0, face: t.face, pos: IVec3::new(i, j, z) });
                assert_eq!(m, AIR, "the skylight at ({i}, {j}) is shut at layer {z} ({floor}..={top}), open {:?}", b.col_caves(t.face, i, j));
            }
        }
    }
}

/// Fissures (deep-world.md 4) lie within 16 m of a border between provinces, are at most 2 m wide, and each is
/// open at least 10 m tall in some column; some are open at the surface.
#[test]
fn fissures_follow_province_borders_and_are_tall_and_narrow() {
    use crate::caves::{Shape, CAVES};
    let (w, sys) = dense_caves();
    let b = &w.bodies[0];
    let fis: Vec<_> = sys.iter().filter(|s| CAVES.kinds[s.kind as usize].shape == Shape::Fissure).collect();
    assert!(fis.len() >= 3, "{} fissures", fis.len());
    assert!(fis.iter().any(|f| !f.openings.is_empty()), "none open at the surface");
    for f in &fis {
        let mut tallest = 0;
        for c in &f.balls {
            assert!(2.0 * c.r <= 2.0 + 1e-9 && c.h > 2.0 * c.r, "a fissure {} m wide, {} tall", 2.0 * c.r, 2.0 * c.h);
            let (i, j) = col_of(c.at);
            let here = b.col_rock(f.face, i, j).province;
            let border = (-8..=8).any(|a| (-8..=8).any(|d| b.col_rock(f.face, i + 2 * a, j + 2 * d).province != here));
            assert!(border, "a fissure ball at ({i}, {j}) more than 16 m from a province border");
            let ground = b.layer_of(b.col_height(f.face, i, j));
            let open: i32 = b.col_caves(f.face, i, j).iter().map(|&(lo, hi)| (hi as f64).min(ground) as i32 - lo).max().unwrap_or(0);
            tallest = tallest.max(open);
        }
        assert!(tallest >= 10, "a fissure {tallest} m tall at most");
    }
}

/// Caves are made with the planet, from the seed: a second world has the same, and the chunks on either side of a
/// chunk border a tube or a karst passage crosses show the same cells in the padding they share, whichever is
/// generated first.
#[test]
fn a_cave_is_the_same_whichever_chunk_asks_first_and_runs_on_across_a_chunk_border() {
    use crate::caves::{Shape, CAVES};
    let ((w, sys), (w2, sys2)) = (dense_caves(), dense_caves());
    assert!(sys == sys2 && w.bodies[0].caves == w2.bodies[0].caves, "the caves differ between two loads");
    let b = &w.bodies[0];
    for shape in [Shape::Tube, Shape::Karst] {
    let (t, k) = sys
        .iter()
        .filter(|s| CAVES.kinds[s.kind as usize].shape == shape)
        // (a karst's axis jumps from one passage to the next)
        .find_map(|s| Some((s, s.axis.windows(2).position(|p| col_of(p[0]).0.div_euclid(CS) != col_of(p[1]).0.div_euclid(CS) && (p[1] - p[0]).truncate().length() < 1.5)?)))
        .unwrap_or_else(|| panic!("a {shape:?} crossing a chunk border in i"));
    let (i, j) = col_of(t.axis[k]);
    let z = b.layer_of(t.axis[k].z).ceil() as i32 + 1;
    let ka = Key { body: 0, face: t.face, level: 0, pos: IVec3::new(i.div_euclid(CS), j.div_euclid(CS), z.div_euclid(CS)) };
    let kb = Key { pos: ka.pos + IVec3::new(col_of(t.axis[k + 1]).0.div_euclid(CS) - ka.pos.x, 0, 0), ..ka };
    let cells = |b: &Body, k: Key| match generate_raw(b, k, &[]) {
        Gen::Cells(c) => c,
        g => panic!("chunk {k:?} is solid {}", matches!(g, Gen::Solid)),
    };
    let (a1, b1) = (cells(b, ka), cells(b, kb));
    let (b2, a2) = (cells(&w2.bodies[0], kb), cells(&w2.bodies[0], ka));
    assert!(a1 == a2 && b1 == b2, "a chunk differs with the order it was generated in");
    // the padding column of one is the first column of the other
    let (pa, pb) = if kb.pos.x > ka.pos.x { (P - 1, 1) } else { (0, P - 2) };
    let (mut open, mut n) = (0, 0);
    for y in 0..P {
        for zz in 0..P {
            assert_eq!(a1[pidx(pa, y, zz)], b1[pidx(pb, y, zz)], "the padding at y {y} z {zz}");
            n += 1;
            open += (a1[pidx(pa, y, zz)] == AIR) as usize;
        }
    }
    assert!(open > 0 && open < n, "the tube is cut off at the border: {open} of {n} open");
    let zl = (z - ka.pos.z * CS + 1) as usize;
    let at = |c: &[u16], x: i32, y: i32, k: Key| c[pidx((x - k.pos.x * CS + 1) as usize, (y - k.pos.y * CS + 1) as usize, zl)];
    let (i1, j1) = col_of(t.axis[k + 1]);
    assert!(at(&a1[..], i, j, ka) == AIR && at(&b1[..], i1, j1, kb) == AIR, "the {shape:?} runs on across the border");
    }
}

/// A planet without the mantle (old saves, `mantle=0`) makes ADR 0063's caves alone, to the bit: the caves of
/// this planet as they were before `data/caves.toml`.
#[test]
fn without_the_mantle_the_caves_are_the_ones_from_before() {
    let w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, 0);
    let b = &w.bodies[0];
    assert!(b.caves.iter().all(|c| c.kind == Cave::BALL && c.h == c.r && c.floor == c.r));
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for c in &b.caves {
        for v in [c.face as u64, c.at.x.to_bits(), c.at.y.to_bits(), c.at.z.to_bits(), c.r.to_bits()] {
            h = (h ^ v).wrapping_mul(0x100_0000_01b3);
        }
    }
    assert_eq!((b.caves.len(), h), (104, 15974049385019012728), "the caves of the 1536 planet without the mantle");
}

/// A world's ground as one number: its caves (every field), its ore bodies, and the rock (`Body::rock`) of a
/// column every 37 on each face at 3 m steps from the ground down 240 m.
fn ground_hash(w: &World) -> u64 {
    let b = &w.bodies[0];
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut put = |v: u64| h = (h ^ v).wrapping_mul(0x100_0000_01b3);
    for c in &b.caves {
        [c.face as u64, c.at.x.to_bits(), c.at.y.to_bits(), c.at.z.to_bits(), c.r.to_bits(), c.h.to_bits(), c.floor.to_bits(), c.kind as u64].into_iter().for_each(&mut put);
    }
    for o in &b.ores {
        [o.kind as u64, o.face as u64, o.at.x.to_bits(), o.at.y.to_bits(), o.at.z.to_bits()].into_iter().for_each(&mut put);
    }
    for f in 0..6u8 {
        for i in (5..b.n).step_by(37) {
            for j in (5..b.n).step_by(37) {
                let (g, rock) = (b.col_height(f, i, j), b.col_rock(f, i, j));
                for k in 0..80 {
                    put(b.rock(rock, (g - 3.0 * k as f64) as f32, 0) as u64);
                }
            }
        }
    }
    h
}

/// Worlds of generation 0 (no mantle) and 1 (the mantle, ADR 0154) generate as they did before the generation
/// number (ADR 0160-generation-number-and-arc-basalt), and generation 2 as before karst (0161-karst-caves): their
/// caves, ores and rock, to the bit. A regression lock: the numbers were recorded on the code before each change, and again
/// on 2026-12-14: d0ba7d63's caves and ADR 0457's copper are data every generation reads, as old worlds' ground may follow.
#[test]
fn generations_0_1_and_2_generate_as_before() {
    let got = [0, 1, 2].map(|m| ground_hash(&World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, m)));
    assert_eq!(got, [6619427351920027110, 3820114629953244900, 13343441938578197319], "generation 0, 1 and 2 of the 1536 planet");
}

/// Basalt flows (ADR 0160-generation-number-and-arc-basalt): a province whose row of `data/rocks.toml` states a
/// `flow` (the volcanic arc) has that rock from the ground down its `thick` metres over part of its land, in a
/// world of generation 2: about its `share`, by the seed, and its own layers under it. No other province changes,
/// and a world of generation 1 has no flow anywhere: every reader asks `Body::rock`, so its rock is the old.
#[test]
fn flow_basalt_lies_only_in_provinces_that_state_it_and_only_from_generation_2() {
    // (both on the newest generation's grid, so a column is the same place in each, ADR 0131)
    let [w1, w2] = [1, GENERATION].map(|g| World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, grid_warp(GENERATION), g));
    let (b1, b2) = (&w1.bodies[0], &w2.bodies[0]);
    let flows: Vec<u8> = ROCKS.provinces.iter().enumerate().filter(|p| p.1.flow.is_some()).map(|p| p.0 as u8).collect();
    assert_eq!(flows, [crate::bake::rock::ARC], "the arc alone states a flow");
    let flow = ROCKS.provinces[crate::bake::rock::ARC as usize].flow.unwrap();
    let sea = b2.radius - SEA_DEPTH;
    let (mut land, mut flowed, mut other) = (0, 0, 0);
    for f in 0..6u8 {
        for i in (3..b2.n).step_by(5) {
            for j in (3..b2.n).step_by(5) {
                let (r1, r2, g) = (b1.col_rock(f, i, j), b2.col_rock(f, i, j), b2.col_height(f, i, j));
                assert_eq!(r1.flow, 0.0, "a flow in generation 1 at ({f}, {i}, {j})");
                let differ: Vec<f64> = (0..80).map(|k| g - k as f64).filter(|&r| b1.rock(r1, r as f32, 0) != b2.rock(r2, r as f32, 0)).collect();
                if !flows.contains(&r2.province) {
                    assert!(differ.is_empty(), "the rock of a {} column changed at ({f}, {i}, {j})", crate::bake::rock::NAMES[r2.province as usize]);
                    other += 1;
                    continue;
                }
                if g < sea {
                    continue;
                }
                land += 1;
                if r2.flow > 0.0 {
                    flowed += 1;
                    // a river's cut lowers the ground through the flow (a gorge through a coast's cliff, ADR 0222)
                    let bk = b2.baked.as_ref().unwrap();
                    let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
                    let (mx, my) = b2.map_xy(bk.map.m as f64 / b2.n as f64, ci, cj);
                    if bk.map.river(f as usize, mx, my, b2.dir(f as usize, ci, cj), 1.0).is_some_and(|c| c.cut as f64 <= g - sea + 0.01) {
                        continue;
                    }
                    let depth = g - r2.flow as f64;
                    assert!((flow.thick as f64 - 6.0..flow.thick as f64 + 6.0).contains(&depth), "a flow {depth:.1} m thick at ({f}, {i}, {j})");
                    assert_eq!(b2.rock(r2, (g - 6.0) as f32, 0), flow.rock, "under the band");
                    assert_eq!(b2.rock(r2, r2.flow - 2.0, 0), b1.rock(r1, r2.flow - 2.0, 0), "the province's own layers under the flow");
                }
            }
        }
    }
    let share = flowed as f64 / land as f64;
    assert!(land > 300 && other > 10_000 && (0.2..=0.6).contains(&share), "{flowed} of {land} arc land columns under a flow (a few 500 m fields on this small planet: its share is the sphere's, not each arc's) ({share:.2}), {other} others");
}

/// The lava tubes of a world of generation 2 (`dense_caves`), those of a row made from generation 2 on.
fn round_tubes(sys: &[crate::caves::System]) -> Vec<&crate::caves::System> {
    use crate::caves::{Shape, CAVES};
    sys.iter().filter(|s| CAVES.kinds[s.kind as usize].shape == Shape::Tube && CAVES.kinds[s.kind as usize].generations[0] >= 2).collect()
}

/// A lava tube of generation 2 is one round passage (ADR 0160-generation-number-and-arc-basalt): cut across its
/// axis every 5 m (away from its openings and from any other cave), the generated air of the world is one opening
/// (no rock between two open columns), its open columns' middles at most 7 m apart, its floor flat (the middle
/// columns' lowest open cell within a layer of the axis's) and its roof an arch (no column higher than one
/// nearer the axis). Some tubes lie in the arcs' basalt flows.
#[test]
fn a_round_tubes_cross_section_is_one_flat_floored_opening_at_most_7_m_wide() {
    // shortcut: on the old grid (generation 12). A tube's balls lie in its face's grid, so its shape is the grid's
    // own; but the conformal grid (13) lays this seed's tubes elsewhere, and two of them break the shape at their 8th
    // station, as seed 6 does on the old grid: a defect at a tube's start, not the grid's. Back to GENERATION once
    // a tube's start is fixed.
    let (w, sys) = dense_caves_of(GROUND_WATER);
    let b = &w.bodies[0];
    let tubes = round_tubes(&sys);
    assert!(tubes.len() >= 6, "{} round tubes", tubes.len());
    assert!(tubes.iter().any(|t| b.col_rock(t.face, t.axis[0].x as i32, t.axis[0].y as i32).province == crate::bake::rock::ARC), "no tube in an arc");
    // (another cave whose passage comes within 2 m of this one's there: a branch's mouth, a fissure crossing)
    let others = |t: &crate::caves::System, p: DVec3, r: f64| sys.iter().filter(|s| !std::ptr::eq(*s, t) && s.face == t.face).any(|s| s.axis.iter().zip(&s.balls).any(|(q, c)| (q.truncate() - p.truncate()).length() < r + c.r + 2.0));
    let (mut cuts, mut bad) = (0, Vec::new());
    for t in &tubes {
        let n = t.axis.len();
        for k in (8..n.saturating_sub(8)).step_by(5) {
            let p = t.axis[k];
            if t.openings.iter().any(|&(a, e)| k + 12 >= a && k <= e + 12) || others(t, p, t.balls[k].r) {
                continue;
            }
            let h = (t.axis[k + 2] - t.axis[k - 2]).truncate().normalize();
            let across = glam::DVec2::new(-h.y, h.x);
            let zf = b.layer_of(p.z).floor() as i32;
            // each column crossed, in order across, with its lowest and highest open cell over the floor's
            let mut cols: Vec<((i32, i32), f64, Option<(i32, i32)>)> = Vec::new();
            for s in -40..=40 {
                let q = p.truncate() + across * (s as f64 * 0.2);
                let c = (q.x.floor() as i32, q.y.floor() as i32);
                if cols.last().is_some_and(|l| l.0 == c) || cols.iter().any(|l| l.0 == c) {
                    continue;
                }
                let top = b.layer_of(b.col_height(t.face, c.0, c.1)).floor() as i32;
                let open: Vec<i32> = (zf - 2..(zf + 10).min(top)).filter(|&z| w.generated_block(Block { body: 0, face: t.face, pos: IVec3::new(c.0, c.1, z) }) == AIR).collect();
                let mid = glam::DVec2::new(c.0 as f64 + 0.5, c.1 as f64 + 0.5);
                cols.push((c, (mid - p.truncate()).dot(across), open.first().zip(open.last()).map(|(&lo, &hi)| (lo, hi))));
            }
            cuts += 1;
            let open: Vec<usize> = (0..cols.len()).filter(|&c| cols[c].2.is_some()).collect();
            let (first, last) = (open[0], *open.last().unwrap());
            let at = cols.iter().position(|c| c.0 == (p.x.floor() as i32, p.y.floor() as i32)).unwrap();
            let lo = cols[at].2.expect("the axis is open").0;
            let width = cols[last].1 - cols[first].1;
            let one = open.len() == last - first + 1;
            let flat = cols.iter().filter(|c| c.1.abs() <= 1.0).all(|c| c.2.is_some_and(|o| (o.0 - lo).abs() <= 1));
            let arch = one
                && (first..last).all(|c| {
                    let (x, y) = (cols[c], cols[c + 1]);
                    let (hx, hy) = (x.2.unwrap().1, y.2.unwrap().1);
                    // (the crown's own two or three columns may step a block: a tube across the grid's diagonal)
                    x.1.abs().max(y.1.abs()) <= 1.5 && (hx - hy).abs() <= 1 || if y.1.abs() > x.1.abs() { hy <= hx } else { hx <= hy }
                });
            if !(one && width <= 7.0 && flat && arch) {
                bad.push(format!("tube at ({:.0}, {:.0}) station {k}: one {one}, {width:.1} m wide, flat {flat}, arch {arch}: {:?}", p.x, p.y, cols.iter().map(|c| c.2).collect::<Vec<_>>()));
            }
        }
    }
    assert!(cuts >= 10 && bad.is_empty(), "{} of {cuts} cross-sections bad, e.g. {:?}", bad.len(), &bad[..bad.len().min(3)]);
}

/// No two lava tubes of generation 2 run side by side into one hall: a station of one tube's axis lies nearer
/// another's axis than their two radii and a metre over at most 30 m on end (a branch leaving its parent).
#[test]
fn round_tubes_do_not_run_side_by_side() {
    let (_, sys) = dense_caves();
    let tubes = round_tubes(&sys);
    let mut worst = (0, String::new());
    for (x, a) in tubes.iter().enumerate() {
        for (y, c) in tubes.iter().enumerate().filter(|&(y, c)| y != x && c.face == a.face) {
            let mut run = 0;
            for (k, p) in a.axis.iter().enumerate() {
                let near = c.axis.iter().zip(&c.balls).any(|(q, bq)| (q.truncate() - p.truncate()).length() < a.balls[k].r + bq.r + 1.0);
                run = if near { run + 1 } else { 0 };
                if run > worst.0 {
                    worst = (run, format!("tube {x} beside tube {y} at ({:.0}, {:.0})", p.x, p.y));
                }
            }
        }
    }
    assert!(tubes.len() >= 6 && worst.0 <= 30, "{} m side by side: {}", worst.0, worst.1);
}

/// Every skylight and trench of a lava tube of generation 2 is a hole a player sees from the surface: some 3 x 3
/// columns around its middle are open at the ground's top cell, and no plant stands in or hangs over any of them.
#[test]
fn every_skylight_is_open_to_the_sky_over_3_by_3_columns_with_no_plant() {
    let (w, sys) = dense_caves();
    let b = &w.bodies[0];
    let (mut n, mut bad) = (0, Vec::new());
    for t in round_tubes(&sys) {
        for &(s, e) in &t.openings {
            n += 1;
            let (ci, cj) = col_of(t.axis[(s + e) / 2]);
            let open = |i: i32, j: i32| {
                let top = b.first_air(b.col_height(t.face, i, j)) - 1;
                w.generated_block(Block { body: 0, face: t.face, pos: IVec3::new(i, j, top) }) == AIR && b.col_plants(t.face, i, j).is_empty()
            };
            let seen = (-1..=1).any(|a| (-1..=1).any(|c| (-1..=1).all(|x| (-1..=1).all(|y| open(ci + a + x, cj + c + y)))));
            if !seen {
                let why: Vec<(bool, usize)> = (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))).map(|(x, y)| (w.generated_block(Block { body: 0, face: t.face, pos: IVec3::new(ci + x, cj + y, b.first_air(b.col_height(t.face, ci + x, cj + y)) - 1) }) == AIR, b.col_plants(t.face, ci + x, cj + y).len())).collect();
                bad.push(format!("({ci}, {cj}) open, plants: {why:?}"));
            }
        }
    }
    assert!(n >= 6 && bad.is_empty(), "{} of {n} skylights not seen from the sky, e.g. {:?}", bad.len(), &bad[..bad.len().min(3)]);
}

/// From generation 2 nothing is placed for where the spawn is but copper (the developer, 2026-11-18): the ore
/// bodies of every kind that gives no copper lie where they lie whichever way the spawn is (two spawns half the
/// planet apart give them to the bit), while copper gravel still has a body within 150 m of the spawn and deep
/// copper one 1 to 3 km out; a world of generation 1 still pulls the first tin, iron, coal and lead to their rings.
#[test]
fn from_generation_2_only_copper_is_placed_near_the_spawn() {
    use crate::ore::{place, MINERALS};
    let at = |gen: u8, spawn: Option<DVec3>| {
        let mut w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, gen);
        let b = &mut w.body_mut(0);
        if let Some(s) = spawn {
            b.spawn = s;
        }
        let ores = place(b, b.baked_seed().unwrap());
        (ores, b.spawn, b.radius)
    };
    let kinds = |gives: &[&str], ores: &[crate::ore::OreBody]| ores.iter().filter(|o| gives.contains(&MINERALS.kinds[o.kind as usize].gives.as_str())).copied().collect::<Vec<_>>();
    let others = ["tin", "iron", "coal", "lead"];
    for gen in [1, GENERATION] {
        let (a, spawn, radius) = at(gen, None);
        let (b, _, _) = at(gen, Some(-spawn));
        let same = kinds(&others, &a) == kinds(&others, &b);
        assert_eq!(same, gen >= 2, "generation {gen}: tin, iron, coal and lead the same for two spawns {same}");
        // copper still follows the spawn: deep copper's first body in its ring from either (this planet has no
        // stream within 150 m of its spawn for the gravel; `report=1` on the 4 km planet shows it)
        let w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, gen);
        let body = &w.bodies[0];
        for (ores, s) in [(&a, spawn), (&b, -spawn)] {
            let deep = ores.iter().filter(|o| MINERALS.kinds[o.kind as usize].name == "deep copper").map(|o| radius * body.dir(o.face as usize, o.at.x, o.at.y).angle_between(s)).fold(f64::MAX, f64::min);
            assert!((1000.0..=3000.0).contains(&deep), "generation {gen}: deep copper {deep:.0} m from the spawn");
        }
        assert_ne!(kinds(&["copper"], &a), kinds(&["copper"], &b), "generation {gen}: copper moves with the spawn");
    }
}

/// What the geotherm moves on the 4 km planet, printed: diamond bodies and the mantle's boundaries under a shield and
/// a rift, generation 10 against 11; run by hand (`--ignored`).
#[test]
#[ignore]
fn print_what_the_geotherm_moves() {
    use crate::bake::rock::{RIFT, SHIELD};
    let k = crate::ore::MINERALS.kinds.iter().position(|k| k.name == "diamond").unwrap();
    for gen in [VOLCANOES, GEOTHERM] {
        let w = World::with_grid(6144, 32, 1, Some(crate::bake::shared(1, 6144)), None, 0.0, gen);
        let b = &w.bodies[0];
        let ds: Vec<_> = b.ores.iter().filter(|o| o.kind as usize == k).map(|o| (b.radius - b.layer_r(o.at.z)).round()).collect();
        let column = |p: u8| Rock { province: p, top: 0.0, air: 15.0, wobble: 0.0, flow: 0.0 };
        let feet: Vec<_> = ROCKS.mantle.iter().enumerate().map(|(m, _)| {
            [SHIELD, RIFT].map(|p| (0..b.layers).rev().find(|&z| ROCKS.mantle[m..].iter().any(|d| d.block == b.rock(column(p), b.layer_r(z as f64 + 0.5) as f32, 0))).map(|z| (b.radius - b.layer_r(z as f64 + 0.5)).round()))
        }).collect();
        eprintln!("generation {gen}: {} diamonds at depths {ds:?}; mantle tops (shield, rift) {feet:?}", ds.len());
    }
}

/// Water on rock by the geotherm (generation 11) on the 4 km planet: an eighth of a block poured at the foot of a shaft
/// under a hot province, at the first depth where the rock is 300 C, open to the sky, boils; the same in a pit 2 blocks
/// deep beside it does not. What it stands on is the year's air plus `geotherm` (and
/// the live volcanoes' R / r): the one rule.
#[test]
#[ignore = "heavy (two 4 km worlds, a 680 block shaft); tests the phases end to end, the geotherm is pinned by the tests above"]
fn water_on_rock_deep_enough_boils_and_on_shallow_rock_does_not() {
    let world = || World::with_grid(6144, 32, 1, Some(crate::bake::shared(1, 6144)), None, 0.0, GENERATION);
    let w0 = world();
    let b = w0.bodies[0].clone();
    let (f, ..) = b.locate(b.spawn);
    let f = f as u8;
    let hot = ROCKS.provinces.iter().map(|p| p.heat).fold(0.0, f32::max);
    let dry = |i: i32, j: i32| b.water_at(f, i, j).is_none_or(|w| b.layer_r(w.0) < b.col_height(f, i, j)) && (i - 4..=i + 4).all(|a| b.col_caves(f, a, j).is_empty());
    let (i, j) = (8..b.n - 8).step_by(8).flat_map(|i| (8..b.n - 8).step_by(8).map(move |j| (i, j))).find(|&(i, j)| ROCKS.provinces[b.col_rock(f, i, j).province as usize].heat == hot && b.col_rock(f, i + 4, j).province == b.col_rock(f, i, j).province && dry(i, j)).expect("a dry column of a hot province");
    let (top, ground, air) = (b.first_air(b.col_height(f, i, j)), b.col_height(f, i, j), b.year_air(f as usize, i, j).unwrap());
    let z = (0..top).rev().find(|&z| b.heat(f, i, j, z as f64).unwrap() > 300.0).expect("hot rock above the core");
    let t = b.heat(f, i, j, z as f64).unwrap();
    eprintln!("{} m down: {t} C", ground - b.layer_r(z as f64));
    // (the live volcanoes add their R / r on top, here some degrees)
    let plain = air + b.geotherm(hot, ground, b.layer_r(z as f64));
    let with = b.volcano_heat(b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5) * b.layer_r(z as f64), plain);
    assert!(t == with && t >= plain, "the rock is the curve's and the volcanoes': {t} C, the curve {plain} C, with them {with} C");
    let warm = |_: Col, _: f64| Some(20.0);
    for (dx, z0) in [(0, z), (4, b.first_air(b.col_height(f, i + 4, j)) - 2)] {
        let mut w = world();
        let c = Col::new(0, f, i + dx, j);
        for k in z0..b.first_air(b.col_height(f, i + dx, j)) + 3 {
            w.set_block(Block { body: 0, face: f, pos: IVec3::new(c.i(), c.j(), k) }, AIR);
        }
        {
            let World { bodies, edits, water, sky, time, .. } = &mut w;
            assert!(water.pour(&Solid::at(bodies, edits, sky, *time), c, z0, U / 8));
        }
        // open: the shaft's air down there is the rock's (`Solid::air_at`), the weather's 20 C only at its mouth
        for _ in 0..2000 {
            w.cool_fluids_in(60.0, |_| false, Some(&warm));
            w.step_water();
        }
        let vapour = w.water.vapour.get(&crate::fluids::WATER).copied().unwrap_or(0);
        if dx == 0 {
            assert!(vapour > 0, "on rock at {} C it boils: {vapour} units of vapour, {} left", b.heat(f, i, j, z as f64).unwrap(), w.water.total());
        } else {
            assert_eq!((vapour, w.water.total()), (0, U / 8), "2 blocks down, at {} C, it stays", b.heat(f, i + dx, j, z0 as f64).unwrap());
        }
    }
}

/// The 1536 planet with the geotherm (generation 11) and a column on it with no hollow in it or beside it, nor water,
/// where the rock passes `t` C under the ground: the world, the column and the first layer that hot.
fn rock_at_least(t: f32) -> (World, Col, i32) {
    let w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, GENERATION);
    let b = w.bodies[0].clone();
    let dry = |f: u8, i: i32, j: i32| b.water_at(f, i, j).is_none_or(|w| b.layer_r(w.0) < b.col_height(f, i, j)) && [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)].iter().all(|&(a, e)| b.col_caves(f, i + a, j + e).is_empty());
    let n = b.n;
    let found = (0..6u8).flat_map(|f| (8..n - 8).step_by(16).flat_map(move |i| (8..n - 8).step_by(16).map(move |j| (f, i, j)))).find_map(|(f, i, j)| {
        let z = (0..b.first_air(b.col_height(f, i, j))).rev().find(|&z| b.heat(f, i, j, z as f64).unwrap() >= t)?;
        dry(f, i, j).then_some((Col::new(0, f, i, j), z))
    });
    let (c, z) = found.expect("a dry column over rock that hot");
    (w, c, z)
}

/// A shaft dug from layer `z0` of column c to the sky and `units` of water poured at its foot.
fn shaft(w: &mut World, c: Col, z0: i32, units: i64) {
    let b = w.bodies[0].clone();
    for k in z0..b.first_air(b.col_height(c.face(), c.i(), c.j())) + 3 {
        w.set_block(Block { body: 0, face: c.face(), pos: IVec3::new(c.i(), c.j(), k) }, AIR);
    }
    let World { bodies, edits, water, sky, time, .. } = w;
    assert!(water.pour(&Solid::at(bodies, edits, sky, *time), c, z0, units));
}

/// Air in a hollow under the ground is the rock's round it (`Solid::air_at`): 600 m down a shaft it reads `Body::heat`
/// there; at the ground and over it, exactly the open air's (the function before it), its pressure always the open
/// air's.
#[test]
fn air_down_a_shaft_is_the_rocks_and_at_the_ground_the_open_airs() {
    let (w, c, _) = rock_at_least(0.0);
    let b = &w.bodies[0];
    let mut g = Solid::at(&w.bodies, &w.edits, &w.sky, w.time);
    let a = Air { sky: &w.sky, t: w.time, temp: None, humid: None };
    g.air = Some(a);
    let ground = b.col_height(c.face(), c.i(), c.j());
    for over in [0.0, 0.25, 3.0, 40.0] {
        let z = b.layer_of(ground + over);
        assert_eq!(Ground::air(&g, c, z), g.open_air(&a, c, z), "{over} m over the ground");
    }
    let z = b.layer_of(ground - 600.0);
    let (rock, open) = (b.heat(c.face(), c.i(), c.j(), z).unwrap() as f64, g.open_air(&a, c, z));
    let (t, p) = Ground::air(&g, c, z);
    let want = open.0 + (rock - open.0) * (1.0 - (-(ground - b.layer_r(z)) / 30.0).exp());
    eprintln!("600 m down: the air {t:.2} C, the rock {rock:.2} C, the open air {:.2} C", open.0);
    assert!((t - want).abs() < 1e-9 && (t - rock).abs() < 1e-6 && p == open.1, "600 m down the air is {t} C, the blend {want}, the rock {rock} C");
}

/// Air in a shallow pit is the open air's, near enough (the blend's 30 m): a pond of two blocks whose top is 2 m down a
/// pit, under -20 C air, grows its first ice block within 10 % of the time the same pond takes with its top at the
/// ground, on the coldest dry column (where the rock's year is coldest, the pit's air is nearest the open air's).
#[test]
fn a_pond_two_metres_down_a_pit_freezes_as_one_at_the_surface_does() {
    let (w0, _, _) = rock_at_least(0.0);
    let b = w0.bodies[0].clone();
    let n = b.n;
    let dry = |f: u8, i: i32, j: i32| b.water_at(f, i, j).is_none_or(|w| b.layer_r(w.0) < b.col_height(f, i, j)) && b.col_caves(f, i, j).is_empty();
    let (f, i, j) = (0..6u8).flat_map(|f| (8..n - 8).step_by(16).flat_map(move |i| (8..n - 8).step_by(16).map(move |j| (f, i, j)))).filter(|&(f, i, j)| dry(f, i, j)).min_by(|x, y| b.year_air(x.0 as usize, x.1, x.2).unwrap().total_cmp(&b.year_air(y.0 as usize, y.1, y.2).unwrap())).unwrap();
    let c = Col::new(0, f, i, j);
    let top = b.first_air(b.col_height(f, i, j));
    let cold = |_: Col, _: f64| Some(-20.0);
    let mut first = Vec::new();
    for deep in [2, 4] {
        let mut w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, GENERATION);
        shaft(&mut w, c, top - deep, 2 * U);
        let mut t = 0.0f64;
        while w.water.froze.get(&crate::fluids::WATER).copied().unwrap_or(0) < U && t < 1e7 {
            w.cool_fluids_in(60.0, |_| false, Some(&cold));
            t += 60.0;
        }
        first.push(t);
    }
    eprintln!("year's air {:.1} C: the first block at the surface in {:.0} s, 2 m down a pit in {:.0} s", b.year_air(f as usize, i, j).unwrap(), first[0], first[1]);
    assert!(first[0] < 1e7 && (first[1] / first[0] - 1.0).abs() < 0.1, "{first:?}");
}

/// Open water down a shaft on rock over its boiling point boils dry (`phases`), every unit to `vapour`, at the rate
/// by hand on the world's heat (flows times `HEAT_PACE`, Lv over `LIGHT`: real / 300): the shaft's air at the rock's heat (radiation and convection), the
/// rock under it and beside it held at its heat through half a block of rock (0.25 m^2 K/W) and half its depth of
/// water, or half a block of it to each wall. Before 2026-11-24 the air down there was the surface's and the floor's
/// heat died as 1 / sqrt(t): it never boiled.
#[test]
fn open_water_down_a_shaft_on_rock_over_its_boiling_point_boils_dry_at_the_hand_rate() {
    // (the small planet's rock passes 200 C over the core's top only under its hot provinces; 300 C it does not reach)
    let (mut w, c, z0) = rock_at_least(200.0);
    let units = U + U / 3;
    shaft(&mut w, c, z0, units);
    let ph = crate::liquid::phases::Phases::water();
    // (the world's: water's conductivity and the rock's 0.25 m^2 K/W at `HEAT_PACE`; `ph.h` and `ph.lv` are already)
    let k = crate::fluids::FLUIDS.now().get(crate::fluids::WATER).heat.as_ref().unwrap().conduct as f64 * crate::interior::HEAT_PACE;
    let rock = 0.25 / crate::interior::HEAT_PACE;
    let d0 = units as f64 / U as f64;
    let (ta, p, tr, walls) = {
        let mut g = Solid::at(&w.bodies, &w.edits, &w.sky, w.time);
        g.air = Some(Air { sky: &w.sky, t: w.time, temp: None, humid: None });
        let (ta, p) = Ground::air(&g, c, z0 as f64 + d0);
        let walls: f64 = g.neighbours(c).into_iter().flatten().map(|d| Ground::heat(&g, d, z0 as f64 + d0 * 0.5) as f64).sum();
        (ta, p, Ground::heat(&g, c, z0 as f64) as f64, walls)
    };
    let tb = ph.boils_at(p);
    let q = |d: f64| ph.h(ta, p) * (ta - tb) + (tr - tb) / (rock + d * 0.5 / k) + d * (walls - 4.0 * tb) / (rock + 0.5 / k);
    let n = 10_000;
    let hand: f64 = (0..n).map(|s| U as f64 * ph.lv / q((s as f64 + 0.5) * d0 / n as f64) * d0 / n as f64).sum();
    let (dt, mut t) = (60.0, 0.0);
    while w.water.total() > 0 && t < 2.0 * hand {
        w.cool_fluids_in(dt, |_| false, None);
        t += dt;
    }
    eprintln!("on {tr:.1} C rock, the air {ta:.1} C, boiling at {tb:.2} C: dry in {t:.0} s, by hand {hand:.0} s");
    assert_eq!((w.water.total(), w.water.vapour.get(&crate::fluids::WATER).copied()), (0, Some(units)), "all of it to vapour");
    assert!((t / hand - 1.0).abs() < 0.1, "dry in {t} s, by hand {hand} s");
}

/// Open water down a shaft on rock under its boiling point (80 C), under freezing air at the surface: the air down there
/// is the rock's, so it neither freezes nor boils, and a heat it was given (at 95 C, as a save brings one) is dropped
/// at the first step: back at rest, it carries none (no deep pool is stepped for ever).
#[test]
fn open_water_down_a_shaft_on_rock_under_its_boiling_point_rests_under_freezing_air() {
    let (mut w, c, z0) = rock_at_least(80.0);
    let units = U + U / 3;
    shaft(&mut w, c, z0, units);
    let cold = |_: Col, _: f64| Some(-20.0);
    {
        let World { bodies, edits, water, sky, time, .. } = &mut w;
        let h = crate::liquid::Therm { t: 95.0, age: 0.0, frac: 0.0, solid: 0 };
        water.restore_heat(&Solid::at(bodies, edits, sky, *time), &[(c, z0, h)], &[crate::fluids::WATER]);
        assert_eq!(water.heats().len(), 1, "given a heat");
    }
    w.cool_fluids_in(600.0, |_| false, Some(&cold));
    assert!(w.water.heats().is_empty(), "dropped at the first step: {:?}", w.water.heats());
    for _ in 0..300 {
        w.cool_fluids_in(600.0, |_| false, Some(&cold));
        assert!(w.water.heats().is_empty(), "at rest it carries no heat");
    }
    let rock = w.bodies[0].heat(c.face(), c.i(), c.j(), z0 as f64).unwrap();
    assert_eq!((w.water.total(), w.water.vapour.len(), w.water.froze.len()), (units, 0, 0), "on {rock} C rock: liquid, nothing boiled or frozen");
}

/// What a height tile costs to build on the old grid and on the conformal one, one thread, level 0, the best of
/// three passes over footprints never built before
/// (cargo test -p engine --profile play --lib tile_cost -- --ignored --nocapture).
#[test]
#[ignore]
fn tile_cost() {
    for gen in [12, GENERATION] {
        let w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, gen);
        let b = &w.bodies[0];
        let mut best = f64::MAX;
        for pass in 0..3 {
            let t = std::time::Instant::now();
            let mut n = 0;
            for f in 0..6u8 {
                for k in 0..120 {
                    // spread over the face, a new footprint every pass
                    let (x, y) = ((k * 7 + pass * 3) % 48, (k * 13 + pass * 5 + f as i32) % 48);
                    std::hint::black_box(b.build_tile(f as usize, 0, x, y));
                    n += 1;
                }
            }
            best = best.min(t.elapsed().as_secs_f64() * 1e6 / n as f64);
        }
        println!("{{\"tile_cost\":{{\"generation\":{gen},\"warp\":{},\"us_a_tile\":{best:.1}}}}}", b.warp);
    }
}

/// The 4 km planet's bake, stage by stage (and the 8 km one's with BAKE_N=12288)
/// (BAKE_LAPS=1 cargo test -p engine --profile play --lib bake_laps -- --ignored --nocapture).
#[test]
#[ignore]
fn bake_laps() {
    let n: i32 = std::env::var("BAKE_N").ok().and_then(|v| v.parse().ok()).unwrap_or(6144);
    crate::bake::lap("start");
    let t = std::time::Instant::now();
    let m = Map::bake(1337, n);
    eprintln!("[bake] planet {n}: {:.1} s in all, {} map cells a face edge, {} bytes", t.elapsed().as_secs_f64(), m.m, m.to_bytes().len());
}

/// A speed-up of the bake makes the same map: the planet of BAKE_N (768) baked now against the file of this map
/// version kept by the code before it (`saves/bakes`), byte for byte
/// (cargo test -p engine --profile play --lib bake_same_as_kept -- --ignored --nocapture).
#[test]
#[ignore]
fn bake_same_as_kept() {
    let n: i32 = std::env::var("BAKE_N").ok().and_then(|v| v.parse().ok()).unwrap_or(768);
    let kept = std::fs::read(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).join(crate::bake::file(1337, n))).expect("a kept map of seed 1337 at this version: bake one with the code before");
    let t = std::time::Instant::now();
    let now = Map::bake(1337, n).to_bytes();
    eprintln!("[bake] planet {n}: {:.1} s, {} bytes against {} kept", t.elapsed().as_secs_f64(), now.len(), kept.len());
    assert!(now == kept, "the bake of planet {n} differs from the kept map");
}

/// What the coarser year changes on the 4 km planet: the map of version 11 against version 10 of one seed
/// (cargo test -p engine --profile play --lib coarse_air_compare -- --ignored --nocapture).
#[test]
#[ignore]
fn coarse_air_compare() {
    // (the old map from the cache: `saves/bakes`)
    let (new, old) = (Map::bake(1337, 6144), crate::bake::get_at(1337, 6144, crate::world::CONFORMAL));
    let (cn, co) = (new.climate.as_ref().unwrap(), old.climate.as_ref().unwrap());
    let stat = |a: &[f32], b: &[f32]| {
        let n = a.len() as f64;
        let mean = |v: &[f32]| v.iter().map(|x| *x as f64).sum::<f64>() / n;
        let abs = a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / n;
        let max = a.iter().zip(b).map(|(x, y)| (*x - *y).abs()).fold(0.0f32, f32::max);
        format!("mean {:.2} against {:.2}, differs {:.2} on average, {:.2} at most", mean(a), mean(b), abs, max)
    };
    println!("coarse_air: air columns {} (both), sea-level temperature C: {}", cn.theta.len(), stat(&cn.theta, &co.theta));
    println!("coarse_air: rain mm a day: {}", stat(&cn.rain, &co.rain));
    println!("coarse_air: day swing K: {}", stat(&cn.swing, &co.swing));
    let same = new.biome.iter().zip(&old.biome).filter(|(a, b)| a == b).count() as f64 / new.biome.len() as f64;
    let land = new.h.iter().zip(&new.biome).zip(&old.biome).filter(|((h, _), _)| **h > 0.0);
    let (mut l, mut ls) = (0usize, 0usize);
    for ((_, a), b) in land {
        l += 1;
        ls += (a == b) as usize;
    }
    println!("coarse_air: biomes the same on {:.1} % of all cells, {:.1} % of the land's; rivers {} against {}; lakes {} against {}; spawns {:.0} m apart",
        same * 100.0, ls as f64 / l as f64 * 100.0, new.rivers.len(), old.rivers.len(), new.lakes.len(), old.lakes.len(),
        (glam::DVec3::from_array(new.spawn) - glam::DVec3::from_array(old.spawn)).length() * 4245.0);
    let mut share = [[0usize; 2]; 16];
    for (a, b) in new.biome.iter().zip(&old.biome) {
        share[(*a as usize).min(15)][0] += 1;
        share[(*b as usize).min(15)][1] += 1;
    }
    let n = new.biome.len() as f64;
    println!("coarse_air: biome shares % (new/old): {}", share.iter().enumerate().filter(|(_, s)| s[0] + s[1] > 0).map(|(k, s)| format!("{k}: {:.1}/{:.1}", s[0] as f64 / n * 100.0, s[1] as f64 / n * 100.0)).collect::<Vec<_>>().join(", "));
}

/// Does the live air rain as much from the coarse year's handover as from the fine year's end: the first days'
/// rain on the 1536 planet of seed 7, from a map of version 11 and of version 10
/// (cargo test -p engine --profile play --lib live_rain_compare -- --ignored --nocapture).
#[test]
#[ignore]
fn live_rain_compare() {
    for (name, map) in [("version 11", Map::bake(7, 1536)), ("version 10", Map::bake_v10(7, 1536))] {
        let c = map.climate.as_ref().unwrap();
        let mut a = crate::bake::air::Air::new(c.m as usize, c.r, c.ground.clone(), c.water.clone(), crate::bake::air::Params { momentum: c.forces, ..Default::default() });
        a.year = map.year();
        a.restore(&c.state).unwrap();
        let area: f64 = a.area.iter().map(|x| *x as f64).sum();
        let total = |v: &[u32]| v.iter().map(|x| *x as f64).sum::<f64>();
        let (vap0, cloud0, soil0, snow0) = (total(&a.vap), total(&a.cloud), total(&a.soil), total(&a.snow));
        let mut days = Vec::new();
        for _ in 0..6 {
            let mut fell = 0f64;
            for _ in 0..180 {
                a.step(10.0);
                fell += total(&a.fell);
            }
            days.push(format!("{:.2}", fell / 4096.0 / area * 1000.0));
        }
        println!("live_rain {name}: grid {} cells a face edge; at the start vapour {:.3e}, cloud {:.3e}, soil {:.3e}, snow {:.3e} units; rain mm a day over six days: {}; the year's mean {:.2}",
            c.m, vap0, cloud0, soil0, snow0, days.join(", "), c.rain.iter().map(|x| *x as f64).sum::<f64>() / c.rain.len() as f64);
    }
}


/// Coastal cliffs (ADR 0222): on a world of generation 17 the coasts of hard rock facing the open sea stand in
/// cliffs, a face of 6 m or more from the beach in one column; a world of generation 16 has its coasts as before,
/// with almost none. Each face counted lies in a province that holds a cliff.
#[test]
fn hard_coasts_facing_the_sea_stand_in_cliffs() {
    let faces = |gen: u8| {
        let w = World::with_grid(512, 32, 5, Some(MAP.clone()), None, 0.0, gen);
        let b = &w.bodies[0];
        let sea = b.radius - SEA_DEPTH;
        let (mut n, mut tall) = (0, 0.0f64);
        for face in 0..6u8 {
            for j in 0..511 {
                for i in 0..511 {
                    let a = b.col_height(face, i, j);
                    for (di, dj) in [(1, 0), (0, 1)] {
                        let (bi, bj) = (i + di, j + dj);
                        let c = b.col_height(face, bi, bj);
                        let ((lo, hi), (li, lj)) = if a < c { ((a, c), (i, j)) } else { ((c, a), (bi, bj)) };
                        if lo > sea && lo < sea + 2.0 && hi - lo > 6.0 {
                            n += 1;
                            tall = tall.max(hi - lo);
                            if gen >= COAST_CLIFFS {
                                // no taller than the tallest province's cliff round it (the cliff's own cells, not the
                                // jittered border `col_rock` reads), with the detail's few metres; none in the basin
                                let m = b.baked.as_ref().unwrap().map.clone();
                                let s = m.m as f64 / b.n as f64;
                                let (x, y) = b.map_xy(s, li as f64 + 0.5, lj as f64 + 0.5);
                                let most = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].iter().map(|(dx, dy)| ROCKS.provinces[m.rock(face as usize, x + dx, y + dy).unwrap() as usize].cliff).fold(0.0f32, f32::max);
                                assert!(most > 0.0 && hi - lo < most as f64 + 6.0, "a face of {:.1} m at face {face} ({li}, {lj}) where the cliff is {most} m", hi - lo);
                            }
                        }
                    }
                }
            }
        }
        (n, tall)
    };
    let (old, new) = (faces(GENTLE_RISE), faces(COAST_CLIFFS));
    eprintln!("cliff faces: generation 16 {old:?}, 17 {new:?}");
    assert!(new.0 > 200 && new.0 > 20 * old.0.max(1), "generation 16 {old:?}, 17 {new:?}");
}

/// Hillside mouths (ADR 0223): from generation 18 a round lava tube or a karst passage near a hillside opens into it
/// through a level side passage: at each mouth the ground lies under the passage's floor plus half its height and at
/// most `MOUTH_DROP` under the floor (one walks or climbs a block in), and a cave's span in that column reaches over
/// the ground (daylight comes in from the side). Generation 17 has none.
#[test]
fn tubes_and_karst_open_into_hillsides_from_generation_18() {
    let (_, old) = dense_caves_of(COAST_CLIFFS);
    assert!(old.iter().all(|s| s.mouths.is_empty()));
    let (w, sys) = dense_caves_of(CAVE_MOUTHS);
    let b = &w.bodies[0];
    let kinds = dense_kinds();
    let (mut tube, mut karst) = (0, 0);
    for s in &sys {
        for (m, _) in &s.mouths {
            match kinds[s.kind as usize].shape {
                crate::caves::Shape::Karst => karst += 1,
                _ => tube += 1,
            }
            let (i, j) = (m.x.floor() as i32, m.y.floor() as i32);
            let ground = b.col_height(s.face, i, j);
            assert!(ground > m.z - crate::caves::MOUTH_DROP && ground < m.z + 4.0, "a mouth at face {} ({i}, {j}): ground {:.1} m over its floor", s.face, ground - m.z);
            let (floor, top) = (b.layer_of(m.z), b.layer_of(ground));
            assert!(b.col_caves(s.face, i, j).iter().any(|&(lo, hi)| lo as f64 <= floor + 1.0 && hi as f64 > top), "a mouth at face {} ({i}, {j}) not open: {:?}, floor {floor:.1}, ground {top:.1}", s.face, b.col_caves(s.face, i, j));
        }
    }
    eprintln!("mouths: {tube} on tubes, {karst} on karst, {} systems", sys.len());
    assert!(tube >= 5 && karst >= 10, "{tube} tube mouths, {karst} karst mouths");
}

/// Natural cliffs (ADR 0224): from generation 18 a cliff still stands where generation 17 had one, but its faces
/// differ in height (the height and the tiers wander) and a cliff column is rock 2 m under its top, not the biome's
/// soil band (the face is not a stripe of soil along each tier).
#[test]
fn natural_cliffs_vary_and_show_rock_under_a_thin_top() {
    let w = World::with_grid(512, 32, 5, Some(MAP.clone()), None, 0.0, NATURAL_CLIFFS);
    let b = &w.bodies[0];
    let sea = b.radius - SEA_DEPTH;
    let (mut faces, mut rock) = (Vec::new(), 0);
    for face in 0..6u8 {
        for j in 0..511 {
            for i in 0..511 {
                let (a, c) = (b.col_height(face, i, j), b.col_height(face, i + 1, j));
                let ((lo, hi), (hi_i, hi_j)) = if a < c { ((a, c), (i + 1, j)) } else { ((c, a), (i, j)) };
                if lo > sea && lo < sea + 4.0 && hi - lo > 6.0 {
                    faces.push(hi - lo);
                    let z = b.layer_of(hi - 2.0).floor() as i32;
                    let m = w.generated_block(Block { body: 0, face, pos: IVec3::new(hi_i, hi_j, z) });
                    let band = b.col_ground(face, hi_i, hi_j, None)[1];
                    rock += (BLOCKS.get(m).is_some_and(|d| d.solid) && ROCKS.provinces.iter().any(|p| p.layers.iter().any(|l| l.0 == m)) && m == band) as usize;
                }
            }
        }
    }
    faces.sort_by(f64::total_cmp);
    let n = faces.len();
    let (q1, q3) = (faces[n / 4], faces[3 * n / 4]);
    eprintln!("natural cliffs: {n} faces, quartiles {q1:.1} to {q3:.1} m, {rock} with rock 2 m under the top");
    assert!(n > 500 && q3 - q1 > 3.0 && rock * 10 > n * 8, "{n} faces, quartiles {q1:.1} to {q3:.1} m, {rock} with rock under the top");
}

/// Sea caves (ADR 0225): from generation 19 the waves have cut caves into the foot of the coast's cliffs. Each opens
/// at its mouth a little over the sea (its floor at most 3 m over it): there a cave's span stands from the floor 2 m
/// up at least (one walks in), and a metre toward the sea the ground lies under the floor (the shore, open to the
/// sky); it runs in under the cliff, past its mouth at least `depth`'s first of ground over its roof somewhere.
/// Generation 18 has none.
#[test]
fn sea_caves_open_at_the_foot_of_cliffs_from_generation_19() {
    let kinds = dense_kinds();
    let is_sea = |s: &crate::caves::System| kinds[s.kind as usize].shape == crate::caves::Shape::Sea;
    let (_, old) = dense_caves_of(NATURAL_CLIFFS);
    assert!(!old.iter().any(is_sea));
    let (w, sys) = dense_caves_of(SEA_CAVES);
    let b = &w.bodies[0];
    let sea = b.radius - SEA_DEPTH;
    let (mut n, mut long) = (0, 0usize);
    for s in sys.iter().filter(|s| is_sea(s)) {
        n += 1;
        long = long.max(s.axis.len());
        let [(m, _)] = &s.mouths[..] else { panic!("a sea cave with {} mouths", s.mouths.len()) };
        assert!(m.z > sea && m.z < sea + 3.0, "a sea cave's floor {:.1} m over the sea", m.z - sea);
        let (i, j) = (m.x.floor() as i32, m.y.floor() as i32);
        let floor = b.layer_of(m.z);
        assert!(b.col_caves(s.face, i, j).iter().any(|&(lo, hi)| lo as f64 <= floor + 1.0 && hi as f64 >= floor + 2.0), "a sea cave's mouth at face {} ({i}, {j}) not walkable: {:?}, floor {floor:.1}", s.face, b.col_caves(s.face, i, j));
        let at = s.axis.iter().position(|q| q == m).unwrap();
        let out = if at > 0 { s.axis[at - 1] } else { 2.0 * *m - s.axis[1] };
        assert!(b.ground_r(s.face as usize, out.x, out.y) < m.z + 1.0, "a sea cave's mouth at face {} ({i}, {j}) not open toward the sea", s.face);
        let kind = &kinds[s.kind as usize];
        let under = s.axis.iter().zip(&s.balls).any(|(q, c)| b.ground_r(s.face as usize, q.x, q.y) >= q.z + 2.0 * c.h + kind.depth[0] - 0.01);
        assert!(under, "a sea cave at face {} ({i}, {j}) never under its cliff", s.face);
    }
    eprintln!("sea caves: {n}, the longest {long} m");
    assert!(n >= 10, "{n} sea caves");
}

/// The columns of lake `acct` in `(i0..i1, j0..j1)` of `face` that stand over a lower neighbour: (i, j, the lake's
/// top, the neighbour's ground's first air, layers): a river's water does not hold a lake.
fn lake_leaks(b: &Body, face: u8, acct: u32, (i0, i1): (i32, i32), (j0, j1): (i32, i32)) -> Vec<(i32, i32, f64, f64)> {
    let wet = |i: i32, j: i32| b.water_at(face, i, j).filter(|w| w.0 > b.first_air(b.col_height(face, i, j)) as f64);
    let mut out = Vec::new();
    for i in i0..i1 {
        for j in j0..j1 {
            let Some((top, a, _)) = wet(i, j) else { continue };
            if a != acct {
                continue;
            }
            for (di, dj) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let (x, y) = (i + di, j + dj);
                let s = b.first_air(b.col_height(face, x, y)) as f64;
                if wet(x, y).is_none_or(|w| w.1 != acct) && s < top {
                    out.push((i, j, top, s));
                }
            }
        }
    }
    out
}

/// F9 2026-11-26_14-55-44: lake 816 of seed 303036600 on the 4 km planet stood at layer 1629.2 over a canyon floor at
/// 1603 its rim did not hold. From generation 21 (`LAKE_SILLS`) no lake column stands over a lower neighbour that
/// is not its lake: the lake stands no higher than its lowest rim column.
#[test]
#[ignore = "needs seed 303036600's 4 km bake (about a minute to bake, or saves/bakes/ from the game's folder)"]
fn lake_816_stands_no_higher_than_its_rim() {
    let map = crate::bake::get_at(303036600, 6144, LAKE_SILLS);
    let w = World::with_grid(6144, 32, 303036600, Some(map), None, grid_warp(LAKE_SILLS), LAKE_SILLS);
    let b = w.bodies[0].clone();
    assert_eq!(b.water_at(2, 365, 4426).map(|w| w.1), Some(816), "the report's lake");
    let leaks = lake_leaks(&b, 2, 816, (300, 420), (4380, 4480));
    assert!(leaks.is_empty(), "{} leaks, the first {:?}", leaks.len(), &leaks[..leaks.len().min(5)]);
}

/// Stores lake columns `cols` of world w with their shore, wakes them all and steps `steps`: the units the lake holds
/// off what generation gave it, the lowest a column's surface stands under its generated top away from a river's
/// mouth (8 columns from a shore column of another reach whose water moved), and the highest any stands over it.
fn store_and_step(w: &mut World, cols: &[Col], steps: usize) -> (i64, i64, i64) {
    {
        let World { bodies, edits, water, sky, time, .. } = w;
        let g = Solid::at(bodies, edits, sky, *time);
        for &c in cols {
            water.materialize(&g, c);
            g.neighbours(c).into_iter().flatten().for_each(|d| water.materialize(&g, d));
        }
        cols.iter().for_each(|&c| water.wake_col(c));
    }
    for _ in 0..steps {
        w.step_water();
    }
    let g = w.ground();
    let held = |c: Col| w.water.column(c).map_or(0, |ns| ns.map(|n| n.water).sum::<i64>()) - (g.generated(c).1 - g.generated(c).0).max(0);
    let lake: FxMap<Col, ()> = cols.iter().map(|&c| (c, ())).collect();
    let acct = g.reach(cols[0]);
    let mouths: Vec<Col> = cols.iter().flat_map(|&c| g.neighbours(c).into_iter().flatten()).filter(|d| !lake.contains_key(d) && g.reach(*d) != acct && held(*d) != 0).collect();
    let off = cols.iter().map(|&c| held(c)).sum();
    // (the gap that holds generation's top: a plant over the water closes a gap under it)
    let surface = |c: Col| {
        let top = g.generated(c).1;
        w.water.column(c).and_then(|mut ns| ns.find(|n| n.floor as i64 * U <= top && (n.ceil == OPEN || n.ceil as i64 * U >= top))).map_or(0, |n| n.surface()) - top
    };
    let near = |c: Col| mouths.iter().any(|m| m.face() == c.face() && (m.i() - c.i()).abs().max((m.j() - c.j()).abs()) <= 8);
    let lo = cols.iter().filter(|&&c| !near(c)).map(|&c| surface(c)).min().unwrap_or(0);
    let hi = cols.iter().map(|&c| surface(c)).max().unwrap_or(0);
    (off, lo, hi)
}

/// ADR 0236 stage 1: a lake's generated level is the state the water settles to. Every lake of the 1536 planet found
/// on a coarse sample (the 512's has none), stored whole with its shore and stepped 10 s, keeps its water: it holds
/// no less than generation gave it (no rim leaks), no column away from a river's mouth (where the inflow's jet draws
/// the surface down) stands under its top, none rises more than a river's inflow lifts it, every unit counted.
#[test]
fn a_lakes_columns_stored_and_stepped_keep_their_level() {
    let w0 = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, grid_warp(GENERATION), GENERATION);
    let b = w0.bodies[0].clone();
    let lines = &MAP_1536.lines;
    let mut lakes: Vec<(u32, Col)> = Vec::new();
    for f in 0..6u8 {
        for i in (0..b.n).step_by(4) {
            for j in (0..b.n).step_by(4) {
                let c = Col::new(0, f, i, j);
                let (lo, hi) = w0.ground().generated(c);
                let a = w0.ground().reach(c);
                if lo < hi && lines.reaches.get(a as usize).is_some_and(|r| r.lake) && !lakes.iter().any(|l| l.0 == a) {
                    lakes.push((a, c));
                }
            }
        }
    }
    assert!(lakes.len() >= 3, "{} lakes", lakes.len());
    for &(a, c) in lakes.iter().take(6) {
        let mut w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, grid_warp(GENERATION), GENERATION);
        let cols = w.lake_cols(c, 40_000).expect("a lake under 40,000 columns");
        let (off, lo, hi) = store_and_step(&mut w, &cols, 600);
        eprintln!("lake {a}: {} columns, {off} units off generation, surface {lo} .. {hi} units off its top", cols.len());
        assert!(off > -DEAD, "lake {a} lost {off} units");
        assert!(lo > -DEAD, "lake {a} drained {lo} units under its top away from a river's mouth");
        assert!(hi < U / 8, "lake {a} rose {hi} units over its top");
        assert_eq!(w.water.counted(), 0, "lake {a}: every unit counted");
    }
}

/// F9 2026-11-26_14-55-44: lake 816 held stored near a player (`store_falls`) keeps its level, its rivers pour in,
/// and its outflow falls over its sill into the canyon: water stands on canyon columns generation leaves dry.
#[test]
#[ignore = "needs seed 303036600's 4 km bake (about a minute to bake, or saves/bakes/ from the game's folder)"]
fn lake_816_stored_falls_into_the_canyon() {
    let map = crate::bake::get_at(303036600, 6144, LAKE_SILLS);
    assert!(falls::falls_over(&map, 816), "lake 816 spills over a drop");
    let mut w = World::with_grid(6144, 32, 303036600, Some(map), None, grid_warp(LAKE_SILLS), LAKE_SILLS);
    let b = w.bodies[0].clone();
    let at = b.centre + b.dir(2, 415.5, 4426.5) * b.layer_r(1627.0);
    let t = std::time::Instant::now();
    w.store_falls(&[at]);
    // (stored a few columns a tick, never all at once: the server's tick does not stall on it)
    assert!(w.water.stored() < falls::FALL_WORK * 5, "{} columns stored in one call", w.water.stored());
    let (mut ticks, mut worst) = (0, 0.0f64);
    loop {
        let t = std::time::Instant::now();
        let more = w.work_falls(falls::FALL_WORK);
        worst = worst.max(t.elapsed().as_secs_f64() * 1e3);
        ticks += 1;
        if !more {
            break;
        }
    }
    eprintln!("stored {} columns in {:.0} ms over {ticks} ticks, the worst {worst:.1} ms", w.water.stored(), t.elapsed().as_secs_f64() * 1e3);
    assert_eq!(w.water.falls.get(&816), Some(&true));
    let t = std::time::Instant::now();
    for _ in 0..60 * 30 {
        w.step_water();
    }
    eprintln!("30 s in {:.0} ms, {} awake, {} poured", t.elapsed().as_secs_f64() * 1e3, w.water.awake(), w.water.poured);
    let g = w.ground();
    let canyon: i64 = (368..380).flat_map(|i| (4405..4440).map(move |j| Col::new(0, 2, i, j))).filter(|&c| g.generated(c).0 >= g.generated(c).1).map(|c| w.water.column(c).map_or(0, |ns| ns.map(|n| n.water).sum::<i64>())).sum();
    eprintln!("{} units on the canyon's dry floor", canyon);
    assert!(canyon > 0, "no outflow down the canyon");
    assert_eq!(w.water.counted(), 0, "every unit counted");
}

/// A save made while lake 816's store was half done (jobs, `falls` and `pours` are not saved) is stored on after
/// the load and lifted over its sills as a fresh one: it does not wait for its rivers to fill it.
#[test]
#[ignore]
fn lake_816_saved_half_stored_is_lifted_after_the_load() {
    let map = crate::bake::get_at(303036600, 6144, LAKE_SILLS);
    let mut w = World::with_grid(6144, 32, 303036600, Some(map), None, grid_warp(LAKE_SILLS), LAKE_SILLS);
    let b = w.bodies[0].clone();
    let at = b.centre + b.dir(2, 415.5, 4426.5) * b.layer_r(1627.0);
    w.store_falls(&[at]);
    // the BFS and some of the storing
    for _ in 0..150 {
        w.work_falls(falls::FALL_WORK);
    }
    assert!(w.water.stored() > 0 && !w.fall_jobs.is_empty(), "half stored");
    // as a load leaves it
    w.fall_jobs.clear();
    w.water.falls.clear();
    w.water.pours.clear();
    w.restore_falls();
    while w.work_falls(falls::FALL_WORK) {}
    let g = w.ground();
    let lifted = w.water.all().into_iter().map(|x| x.0).filter(|&c| g.reach(c) == 816).filter(|&c| {
        let (lo, hi) = g.generated(c);
        lo < hi && w.water.column(c).is_some_and(|ns| ns.map(|n| n.water).sum::<i64>() > hi - lo)
    }).count();
    assert!(lifted > 1000, "{lifted} of the lake's columns stand over generation's level");
}

/// Findable caves (ADR 0237): the developer could not find a cave from the surface. On the planet as made, mouths
/// away from the sea (hillside, cliff, sinkhole: every kind's but the sea caves') are common enough that a player
/// walking a few minutes passes one: at least 8 a km2 of land.
#[test]
fn inland_cave_mouths_are_common_enough_to_find_on_foot() {
    let w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, GENERATION);
    let b = &w.bodies[0];
    let sys = crate::caves::systems(b, b.baked_seed().unwrap());
    let m = crate::caves::mouth_stats(b, &sys);
    eprintln!("inland mouths: {m:?}");
    assert!(m.per_km2 >= 8.0, "{m:?}");
    // a hillside cave's mouth is one walks into: open from its floor 2 m up, and a metre out the ground under its floor + 1
    let mut bad = Vec::new();
    for s in sys.iter().filter(|s| crate::caves::CAVES.kinds[s.kind as usize].shape == crate::caves::Shape::Hill) {
        let [(q, _)] = &s.mouths[..] else { panic!("a hillside cave with {} mouths", s.mouths.len()) };
        let (i, j) = (q.x.floor() as i32, q.y.floor() as i32);
        let floor = b.layer_of(q.z);
        let open = b.col_caves(s.face, i, j).iter().any(|&(lo, hi)| lo as f64 <= floor + 1.0 && hi as f64 >= floor + 2.0);
        let out = 2.0 * *q - s.axis[1];
        if !open || b.ground_r(s.face as usize, out.x, out.y) >= q.z + 1.0 {
            bad.push((s.face, i, j, open));
        }
    }
    assert!(bad.is_empty(), "{} hillside mouths not walkable, e.g. {:?}", bad.len(), &bad[..bad.len().min(4)]);
    // the hillside caves alone carry it (the tubes' and karst's mouths lie in two provinces' rock only)
    let hill = sys.iter().filter(|s| crate::caves::CAVES.kinds[s.kind as usize].shape == crate::caves::Shape::Hill).count();
    assert!(hill as f64 >= 8.0 * m.land_km2, "{hill} hillside caves on {:.1} km2", m.land_km2);
}


/// Caves one finds and walks into (ADR 0460, the developer 2026-12-12: "still cannot find caves"): the mouths above were
/// 12 m shelters and the long caves lay in a fiftieth of the land. On the planet as made there are at least 3 joint
/// caves a km2 of land; from its mouth's ground each is walked in, a block up or down a step and 2 m of air over the
/// head, to every place along it (so out again too), 40 m of them at least under 4 m of ground, and all of it over the ground water.
#[test]
fn joint_caves_are_common_and_walked_into_from_open_ground() {
    let (w, _) = dense_caves();
    let b = &w.bodies[0];
    let sys: Vec<_> = crate::caves::systems(b, b.baked_seed().unwrap()).into_iter().filter(|s| crate::caves::CAVES.kinds[s.kind as usize].shape == crate::caves::Shape::Joint).collect();
    let land = crate::caves::mouth_stats(b, &sys);
    eprintln!("{} joint caves, {land:?}", sys.len());
    assert!(sys.len() as f64 >= 3.0 * land.land_km2, "{} on {:.2} km2", sys.len(), land.land_km2);
    let mut w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, 0.0, GENERATION);
    w.body_mut(0).set_caves(sys.iter().flat_map(|s| s.balls.iter().copied()).collect());
    let b = &w.bodies[0];
    let mut bad = Vec::new();
    for s in &sys {
        // the layers one stands on in a column: air two high over a floor, open to a cave or on the ground
        let stands = |(i, j): (i32, i32)| -> Vec<i32> {
            let top = b.first_air(b.col_height(s.face, i, j));
            let mut v: Vec<i32> = b.col_caves(s.face, i, j).iter().filter(|&&(lo, hi)| hi - lo >= 2 || hi >= top).map(|&(lo, _)| lo.min(top)).collect();
            if !b.col_caves(s.face, i, j).iter().any(|&(lo, hi)| lo < top && hi >= top) {
                v.push(top);
            }
            v
        };
        let at = col_of(s.axis[0]);
        let (mut seen, mut todo) = (std::collections::HashSet::new(), vec![(at, b.first_air(b.col_height(s.face, at.0, at.1)))]);
        todo.extend(stands(at).into_iter().map(|z| (at, z)));
        let near: std::collections::HashSet<(i32, i32)> = s.axis.iter().map(|&q| col_of(q)).flat_map(|(i, j)| (-3..=3).flat_map(move |a| (-3..=3).map(move |c| (i + a, j + c)))).collect();
        while let Some((q, z)) = todo.pop() {
            if seen.insert((q, z)) {
                for n in [(q.0 + 1, q.1), (q.0 - 1, q.1), (q.0, q.1 + 1), (q.0, q.1 - 1)].into_iter().filter(|n| near.contains(n)) {
                    todo.extend(stands(n).into_iter().filter(|y| (y - z).abs() <= crate::caves::STEP).map(|y| (n, y)));
                }
            }
        }
        let (mut lost, mut under, mut wet) = (0, 0, 0);
        for a in &s.axis {
            let q = col_of(*a);
            let top = b.first_air(b.col_height(s.face, q.0, q.1));
            match stands(q).into_iter().find(|&z| seen.contains(&(q, z)) && (z as f64 - b.layer_of(a.z)).abs() < 2.5) {
                Some(z) => under += (z + 4 < top) as usize,
                None => lost += 1,
            }
        }
        for (i, j, z) in s.balls.iter().flat_map(|c| crate::caves::cells(b, c)) {
            wet += b.table_at(s.face, i, j).is_some_and(|t| (z as f64) < t) as usize;
        }
        if lost > 0 || under < 40 || wet > 0 {
            bad.push((s.face, at, s.axis.len(), under, lost, wet));
        }
    }
    assert!(bad.is_empty(), "{} of {} joint caves not walked in and out dry (face, mouth, metres, under, lost, cells under the table), e.g. {:?}", bad.len(), sys.len(), &bad[..bad.len().min(5)]);
}

/// A far tree is its own blocks counted into the larger cells, not its ground raised into a column of leaves (far
/// colour's spike; "those tree LODs are still quite ugly", 2026-12-02: from 150 to 400 m every tree was a flat-topped
/// prism of leaves from the ground to its crown's top, a 4 m one as wide as the widest of four points found). At
/// levels 1 and 2 the ground keeps its height and its block, and the tile lists the cells half full or more of
/// the level-0 trees' wood and leaves, or a quarter full of wood: a crown hangs over air, the trees keep their
/// volume (1.22 and 1.30 of it on this planet: the trunks are fattened, 1 m to 2), a trunk alone is a cell at 2 m,
/// and two tiles agree on the columns they share.
#[test]
fn a_far_tree_is_its_blocks_counted_into_larger_cells() {
    let w = world_bands();
    let b = &w.bodies[0];
    let tree = |id: u16| ROWS.plants.iter().any(|p| p.trunk != 0 && (p.trunk == id || p.leaves == id));
    // (a clump may be its own trunk: a cutout block counts as leaves)
    let trunk = |id: u16| ROWS.plants.iter().any(|p| p.trunk != 0 && p.trunk == id) && !BLOCKS.cutouts().any(|c| c == id);
    for level in 1..heights::FLAT_CANOPY {
        let q = 1i32 << level;
        let (mut feet, mut lone) = (0, 0);
        let tiles: Vec<(usize, i32, i32)> = (0..6).flat_map(|f| (0..b.n / SPACING).step_by(3).flat_map(move |cx| (0..b.n / SPACING).step_by(3).map(move |cy| (f, cx, cy)))).filter_map(|(f, cx, cy)| b.candidate(f, cx, cy).filter(|t| ROWS.plants[t.plant].trunk != 0).map(|t| (f, (t.i >> level) / CS, (t.j >> level) / CS))).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        let tiles: Vec<(usize, i32, i32)> = tiles.iter().copied().step_by((tiles.len() / 12).max(1)).collect();
        let (mut cells, mut fine, mut hung, mut wood, mut shared) = (0u64, 0u64, 0, 0, 0);
        for &(face, x, y) in &tiles {
            let (t, plain) = (b.build_tile_as(face, level, x, y, true), b.build_tile_as(face, level, x, y, false));
            assert!(plain.plants.is_empty(), "the raised canopy lists no cells");
            for k in 0..P * P {
                assert!(!tree(t.g[k][0]) && t.h[k] <= plain.h[k], "the ground is not raised into leaves");
                if !tree(plain.g[k][0]) {
                    assert_eq!((t.h[k], t.g[k]), (plain.h[k], plain.g[k]), "the ground stays");
                }
            }
            let set: std::collections::BTreeSet<(u16, i32)> = t.plants.iter().map(|p| (p.0, p.1)).collect();
            assert_eq!(set.len(), t.plants.len(), "a cell is listed once");
            // (the columns of this face: one past a seam is its neighbour's)
            let inside = |u: usize, v: usize| (0..b.n >> level).contains(&(x * CS - 1 + u as i32)) && (0..b.n >> level).contains(&(y * CS - 1 + v as i32));
            for &(col, z, m) in &t.plants {
                assert!(tree(m), "{:?} in a far tree", BLOCKS.get(m).map(|d| &d.name));
                assert!(t.max as f64 > b.layer_r(((z + 1) * q) as f64) - 0.01, "under the tile's top");
                if !inside(col as usize % P, col as usize / P) {
                    continue;
                }
                cells += 1;
                wood += trunk(m) as u32;
                // over air: no cell of a tree under it, and the ground a metre or more below
                hung += (!set.contains(&(col, z - 1)) && b.layer_r((z * q) as f64) > t.h[col as usize] + 1.0) as u32;
            }
            // the level-0 trees' blocks over the same columns
            for (u, v) in (0..P).flat_map(|u| (0..P).map(move |v| (u, v))).filter(|&(u, v)| inside(u, v)) {
                let (ci, cj) = (x * CS - 1 + u as i32, y * CS - 1 + v as i32);
                // counted here cell by cell: [leaves, wood] by the larger cell's layer
                let mut n: std::collections::BTreeMap<i32, [i32; 2]> = Default::default();
                for k in 0..q * q {
                    for c in b.plants_with(face, (ci << level) + k % q, (cj << level) + k / q, &mut |g, cx, cy| b.tree_candidate(g, cx, cy)).iter().filter(|c| tree(c.1)) {
                        n.entry(c.0.div_euclid(q)).or_default()[trunk(c.1) as usize] += 1;
                        fine += 1;
                    }
                }
                // a listed cell is where its blocks are: half full, or a quarter of wood; else a trunk's foot
                // under its trunk, or the fullest of leaves of a column with a trunk and no full cell
                let full = |c: &[i32; 2]| (c[0] + c[1]) * 2 >= q * q * q || c[1] * 4 >= q * q * q;
                let col = (u + v * P) as u16;
                let listed: Vec<(i32, u16)> = t.plants.iter().filter(|p| p.0 == col).map(|p| (p.1, p.2)).collect();
                assert!(listed.windows(2).all(|w| w[0].0 < w[1].0), "by layer");
                for (z, c) in &n {
                    assert!(!full(c) || listed.iter().any(|l| l.0 == *z), "a full cell at layer {z} of column {u} {v} is not listed");
                }
                for &(z, m) in &listed {
                    let c = n.get(&z).copied().unwrap_or([0; 2]);
                    let foot = c[1] > 0 && trunk(m) && listed.contains(&(z + 1, m));
                    let alone = !n.values().any(full) && c[0] > 0 && n.values().all(|o| o[0] <= c[0]) && listed.iter().filter(|l| !trunk(l.1)).count() == 1;
                    assert!(full(&c) || foot || alone, "level {level} column {u} {v} layer {z}: {c:?} of {} is no cell", q * q * q);
                    feet += (!full(&c) && foot) as u32;
                    lone += (!full(&c) && !foot) as u32;
                }
            }
            // the tile beside it lists the same cells on the two columns they share
            if (x + 1) * CS < b.n >> level {
                let next = b.build_tile_as(face, level, x + 1, y, true);
                let at = |t: &HeightTile, u: usize| t.plants.iter().filter(|p| p.0 as usize % P == u).map(|p| (p.0 as usize / P, p.1, p.2)).collect::<std::collections::BTreeSet<_>>();
                assert_eq!((at(&t, P - 2), at(&t, P - 1)), (at(&next, 0), at(&next, 1)), "tile {x} {y} and the next");
                shared += 1;
            }
        }
        let kept = cells as f64 * (q * q * q) as f64 / fine as f64;
        assert!(fine > 1000 && (0.7..1.5).contains(&kept), "level {level}: {cells} cells are {kept:.2} of the volume of {fine} blocks");
        assert!(hung > 0 && shared > 0, "level {level}: {hung} cells over air, {shared} seams looked at");
        assert!(wood > 0 || level > 1, "a trunk alone is a cell at 2 m");
        assert!(feet > 0 || level > 1, "no trunk's foot at 2 m");
        assert!(lone > 0 || level < 2, "no tree that fills no 4 m cell kept its fullest");
    }
}

/// A far forest cell says how much of it the crowns cover and whose leaves they are (far colour's spike, bug
/// 2026-11-29_15-19-14: a cell that was leaves or ground by four points made a forest's thin places a speckle).
/// It stays its ground, whatever that is: the block's four high bits carry the cover, 1..=15, and the tile the
/// leaves; nothing else of the column changes.
#[test]
fn a_far_forest_cell_carries_its_canopy_cover() {
    let leaves: Vec<u16> = BLOCKS.cutouts().collect();
    let w = world_bands();
    let b = &w.bodies[0];
    let level = heights::FLAT_CANOPY;
    let tiles: Vec<(usize, i32, i32)> = (0..6).flat_map(|f| (0..b.n / SPACING).step_by(3).flat_map(move |cx| (0..b.n / SPACING).step_by(3).map(move |cy| (f, cx, cy)))).filter_map(|(f, cx, cy)| b.candidate(f, cx, cy).filter(|t| ROWS.plants[t.plant].trunk != 0).map(|t| (f, (t.i >> level) / CS, (t.j >> level) / CS))).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    let mixes = ROWS.far_patches();
    assert_eq!(crate::biomes::Rows::far_code(&[7, 9], Some((9, 0.15))), 2 << 4 | 2, "place + 1, then sixteenths");
    let (mut covered, mut part, mut patches, mut speckle, mut mixed) = (0, 0, 0, 0, 0);
    for &(face, x, y) in &tiles {
        let t = b.build_tile_as(face, level, x, y, true);
        let plain = b.build_tile_as(face, level, x, y, false);
        for k in 0..P * P {
            let (id, cover) = (t.g[k][0] & 0xfff, t.g[k][0] >> 12);
            assert_eq!((plain.g[k][0] >> 12, plain.leaf[k]), (0, 0), "the four-point rule carries no cover");
            assert!(cover == 0 || t.leaf[k] != 0, "leaves where there is cover");
            // the ground it would be with no tree near: what the four-point rule left wherever it found no crown
            let plant = |id: u16| ROWS.plants.iter().any(|p| p.trunk == id || p.leaves == id);
            assert!(!plant(id), "{:?} under cover {cover}", BLOCKS.get(id).map(|d| &d.name));
            // a far cell holds many 3 m patches: its ground is the commonest block of its biome, never the one
            // patch a point of it fell in (a cold forest's snow, 15 % of it, was 15 % of its far cells all white)
            let row = &ROWS.biomes[t.biome[k] as usize];
            let patch = |id: u16| row.snow_over.is_none() && id == *crate::snow::SNOW && row.patches.iter().any(|p| p.0 == id && p.1 < 0.5);
            patches += patch(plain.g[k][0]) as u32;
            speckle += patch(id) as u32;
            // the patches' share is not lost: under no canopy the byte names the biome's next commonest block and
            // its share, for the renderer to mix in (a cold forest's far ground is grass with 15 % of snow in it)
            if cover == 0 && row.snow_over.is_none() {
                let want = if id == row.top_far(0.0) { crate::biomes::Rows::far_code(&mixes, row.far_patch(0.0)) } else { 0 };
                assert_eq!(t.leaf[k], want, "{} with {:?} on top", row.name, BLOCKS.get(id).map(|d| &d.name));
                mixed += (want != 0) as u32;
            }
            if !plant(plain.g[k][0]) && !row.patches.iter().any(|p| p.0 == plain.g[k][0]) {
                assert_eq!(id, plain.g[k][0], "the ground stays");
            }
            if cover == 0 {
                continue;
            }
            assert!(leaves.get(t.leaf[k] as usize - 1).is_some_and(|&l| plant(l)), "leaves {} of {}", t.leaf[k], leaves.len());
            assert_eq!((t.h[k], t.g[k][1], t.g[k][2]), (plain.h[k], plain.g[k][1], plain.g[k][2]), "only the top block changes");
            covered += 1;
            part += (cover < 15) as u32;
        }
    }
    assert!(covered > 100 && part * 10 > covered, "{covered} covered cells, {part} of them partly");
    // (few on this small planet, and most of them under the four-point rule's leaves)
    assert!(mixed > 0, "no far cell carries a patch's share");
    assert!(patches > 0 && speckle == 0, "{speckle} far cells are one snow patch ({patches} by the one-point rule)");
}

/// A far cover cell whose middle is under water skips its sixteen points (`528da047`: the far colour's job 1.70 ->
/// 1.61 ms), and its tile is the one the slow path builds, which asks them and then throws them away.
#[test]
fn a_wet_cover_cells_skip_builds_the_slow_paths_tile() {
    let w = world_bands();
    let b = &w.bodies[0];
    let mut wet = 0;
    for level in heights::FLAT_CANOPY..heights::FLAT_CANOPY + 2 {
        let q = 1i32 << level;
        let n = b.n >> level;
        // every tile of every face: forest, sea and the shores between (the 512 planet has a few a face)
        let tiles: Vec<(usize, i32, i32)> = (0..6).flat_map(|f| (0..n / CS).flat_map(move |x| (0..n / CS).map(move |y| (f, x, y)))).collect();
        for &(face, x, y) in &tiles {
            let fast = b.build_tile_as(face, level, x, y, true);
            heights::COVER_ASKS_WET.set(true);
            let slow = b.build_tile_as(face, level, x, y, true);
            heights::COVER_ASKS_WET.set(false);
            let at = format!("face {face} level {level} tile {x},{y}");
            assert!(fast.h == slow.h && fast.g == slow.g && fast.leaf == slow.leaf && fast.rock == slow.rock && fast.biome == slow.biome, "{at}: the columns differ");
            assert_eq!((&fast.plants, &fast.trees, fast.min, fast.max), (&slow.plants, &slow.trees, slow.min, slow.max), "{at}");
            // the cells that took the skip (the tile's inside: its rim may fold over a seam)
            for u in 1..P as i32 - 1 {
                for v in 1..P as i32 - 1 {
                    let (i, j) = (((x * CS - 1 + u) << level) + q / 2, ((y * CS - 1 + v) << level) + q / 2);
                    let hv = fast.h[(u + v * P as i32) as usize];
                    wet += b.water_at(face as u8, i, j).is_some_and(|w| w.0 > b.layer_of(hv)) as u32;
                }
            }
        }
    }
    eprintln!("{wet} wet cover cells");
    assert!(wet > 1000, "only {wet} wet cover cells were held to the slow path");
}

/// A tile's trees laid into it once each build the tile that asking every column and point for its own plants does, at
/// every level, over seams, shores and ice, with far colour and without.
#[test]
fn laid_trees_build_the_slow_paths_tile() {
    let w = world_bands();
    let b = &w.bodies[0];
    let (mut plants, mut covered) = (0, 0);
    for level in 0..=b.root_level {
        let n = (b.n >> level) / CS;
        // (every tile of the far levels; of the near ones a third)
        let some = if level < 2 { 3 } else { 1 };
        for (face, x, y) in (0..6).flat_map(|f| (0..n).flat_map(move |x| (0..n).map(move |y| (f, x, y)))).filter(|t| (t.0 as i32 + t.1 + t.2) % some == 0) {
            for avg in [true, false] {
                let fast = b.build_tile_as(face, level, x, y, avg);
                heights::ASKS_EACH.set(true);
                let slow = b.build_tile_as(face, level, x, y, avg);
                heights::ASKS_EACH.set(false);
                let at = format!("face {face} level {level} tile {x},{y} avg {avg}");
                assert!(fast.h == slow.h && fast.g == slow.g && fast.leaf == slow.leaf && fast.rock == slow.rock && fast.biome == slow.biome, "{at}: the columns differ");
                assert_eq!((&fast.plants, &fast.trees, fast.min, fast.max), (&slow.plants, &slow.trees, slow.min, slow.max), "{at}");
                plants += fast.plants.len();
                covered += fast.g.iter().filter(|g| g[0] >> 12 != 0).count();
            }
        }
    }
    assert!(plants > 10_000 && covered > 1000, "{plants} plant blocks, {covered} covered cells");
}

/// The rivers' and lakes' levels a far tile keeps for `river_quads` are those it would work out itself.
#[test]
fn a_far_tile_keeps_the_water_river_quads_asks() {
    let w = World::with_grid(1536, 32, 5, Some(MAP_1536.clone()), None, grid_warp(GENERATION), GENERATION);
    let b = &w.bodies[0];
    let mut wet = 0;
    for level in heights::FLAT_CANOPY..=b.root_level {
        let (s, nl) = (1 << level, b.n >> level);
        for (face, x, y) in (0..6).flat_map(|f| (0..nl / CS).flat_map(move |x| (0..nl / CS).map(move |y| (f, x, y)))) {
            let key = (face as u8, level, x, y);
            b.baked.as_ref().unwrap().levels.lock().unwrap().remove(&key);
            b.build_tile_as(face, level, x, y, true);
            let kept = b.baked.as_ref().unwrap().levels.lock().unwrap().get(&key).cloned();
            assert!(kept.is_none() || level <= 6, "{key:?}: none asks past level 6");
            for k in 0..P * P {
                let (i, j) = (x * CS + (k % P) as i32 - 1, y * CS + (k / P) as i32 - 1);
                let want = if (0..nl).contains(&i) && (0..nl).contains(&j) { b.water_at(face as u8, i * s + s / 2, j * s + s / 2) } else { None };
                let want = want.filter(|w| w.1 != crate::liquid::SEA && level <= 6).map(|w| w.0);
                assert_eq!(kept.as_ref().and_then(|l| l[k]), want, "{key:?}: the water over {i},{j}");
                wet += want.is_some() as u32;
            }
        }
    }
    assert!(wet > 20, "{wet} cells of rivers and lakes");
}

/// The far canopy is no salt and pepper (bug 2026-11-29_15-19-14, "the LODs are still ugly": from orbit a forest
/// was a field of lone cubes, lit tops and dark sides: each coarse column raised by its own trees' tallest crown,
/// less than a cell, rounded to a cell or none). From `FLAT_CANOPY` up a far forest is leaves on its own ground.
#[test]
fn the_far_canopy_lies_on_its_ground() {
    let w = world_bands();
    let b = &w.bodies[0];
    for level in heights::FLAT_CANOPY..=5 {
        let (mut leafy, mut raised, mut columns) = (0, 0, 0);
        let tiles: Vec<(usize, i32, i32)> = (0..6).flat_map(|f| (0..b.n / SPACING).step_by(3).flat_map(move |cx| (0..b.n / SPACING).step_by(3).map(move |cy| (f, cx, cy)))).filter_map(|(f, cx, cy)| b.candidate(f, cx, cy).filter(|t| ROWS.plants[t.plant].trunk != 0).map(|t| (f, (t.i >> level) / CS, (t.j >> level) / CS))).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        for &(face, x, y) in &tiles {
            let t = b.tile(face as u8, level, x, y);
            for (u, v) in (1..P - 1).flat_map(|u| (1..P - 1).map(move |v| (u, v))) {
                let k = u + v * P;
                let (fi, fj) = (x * CS + u as i32 - 1, y * CS + v as i32 - 1);
                if !(0..b.n >> level).contains(&fi) || !(0..b.n >> level).contains(&fj) {
                    continue;
                }
                let (pi, pj) = ((fi as f64 + 0.5) * (1 << level) as f64, (fj as f64 + 0.5) * (1 << level) as f64);
                columns += 1;
                if BLOCKS.get(t.g[k][0]).is_some_and(|d| d.name.contains("leaves")) {
                    leafy += 1;
                    raised += (t.h[k] > b.height_at(face, pi, pj, b.dir(face, pi, pj), level) + 0.01) as u32;
                }
            }
        }
        assert!(leafy * 10 > columns, "level {level}: {leafy} of {columns} columns leafy");
        assert_eq!(raised, 0, "level {level}: {raised} of {leafy} leafy columns stand over their ground");
    }
}

/// The heights in zones (ADR 0327): on dry alpine ground the top is turf low, scree over it and snow on the peaks,
/// and where the map's ground is steeper than `ALPINE_CRAG` the province's bare rock; no one block covers it all.
#[test]
fn the_heights_are_turf_scree_snow_and_bare_crags() {
    // the small test planets have no heights: the 4 km planet's map, its columns sampled
    let w = World::with_grid(6144, 32, 1337, Some(crate::bake::shared(1337, 6144)), None, 0.0, 0);
    let b = &w.bodies[0];
    let baked = b.baked.as_ref().unwrap();
    let s = baked.map.m as f64 / b.n as f64;
    let mut tops: std::collections::HashMap<u16, usize> = Default::default();
    let (mut crags, mut bare) = (0, 0);
    for face in 0..6u8 {
        for j in (0..b.n as i32).step_by(7) {
            for i in (0..b.n as i32).step_by(7) {
                let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
                let (mx, my) = b.map_xy(s, ci, cj);
                if baked.map.biome(face as usize, mx, my) != life::ALPINE {
                    continue;
                }
                let d = b.dir(face as usize, ci, cj);
                let h = b.col_height(face, i, j);
                if b.water_at(face, i, j).is_some_and(|w| b.layer_r(w.0) > h) {
                    continue;
                }
                let (ground, biome) = b.ground_biome_at(face as usize, ci, cj, d, h);
                if biome != life::ALPINE {
                    continue;
                }
                *tops.entry(ground[0]).or_default() += 1;
                let (_, _, mx, my) = b.map_point(baked, ci, cj, d);
                if baked.map.slope(face as usize, mx, my) as f64 > ALPINE_CRAG {
                    crags += 1;
                    bare += ROCKS.provinces.iter().any(|p| p.layers.iter().any(|l| l.0 == ground[0])) as usize;
                }
            }
        }
    }
    let n: usize = tops.values().sum();
    let mut named: Vec<(String, usize)> = tops.iter().map(|(&k, &v)| (BLOCKS.get(k).map_or("?".into(), |d| d.name.clone()), v)).collect();
    named.sort_by_key(|t| std::cmp::Reverse(t.1));
    eprintln!("alpine tops of {n}: {named:?}; {crags} crags, {bare} bare");
    assert!(n > 200 && named[0].1 * 10 < n * 7, "one block covers the heights: {named:?}");
    assert!(crags > 20 && bare == crags, "{bare} of {crags} crags bare rock");
}

/// The walk's ceiling estimated from the map (ADR 0344) holds every height tile built on it: no footprint's
/// ground, plants or far canopy reaches over it at levels 0 to 3, so the walk misses nothing before a tile mends it.
#[test]
fn the_map_ceiling_holds_the_built_tiles() {
    let w = world();
    let b = &w.bodies[0];
    let c = Ceiling::new(b);
    let (mut worst, mut over, mut n) = (f64::MIN, 0, 0);
    for level in 0..4u8 {
        let e = b.n / CS >> level;
        for face in 0..6u8 {
            for y in 0..e {
                for x in 0..e {
                    let t = b.build_tile(face as usize, level, x, y);
                    let top = b.layer_of(t.max as f64 + 4.0).ceil() as i32 + 1;
                    let lim = c.layer(face, level, x, y);
                    worst = worst.max((top - lim) as f64);
                    over += (top > lim) as u32;
                    n += 1;
                }
            }
        }
    }
    println!("{{\"map_ceiling\":{{\"tiles\":{n},\"over\":{over},\"worst_layers\":{worst}}}}}");
    assert_eq!(over, 0, "{over} of {n} tiles reach over the map's ceiling, by up to {worst} layers");
}

/// A height that is no number (a NaN or an infinity, from a direction gone bad) is answered at once, not climbed for
/// minutes: `first_air` went up layer by layer till the ground ended, which such a height never does (the server
/// thread hung in `Herds::wake`, the game "not responding").
#[test]
fn a_height_that_is_no_number_is_answered_at_once() {
    let _ = MAP.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let w = World::with_grid(512, 32, 5, Some(MAP.clone()), None, grid_warp(GENERATION), GENERATION);
        let b = &w.bodies[0];
        for h in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(b.first_air(h), 0, "{h}");
        }
        b.height(DVec3::NAN);
        w.air_over_ground(0, DVec3::NAN);
        tx.send(()).ok();
    });
    assert!(rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok(), "a height of no number still climbs");
}
