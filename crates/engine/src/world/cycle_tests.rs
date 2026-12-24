//! The water cycle in the world (ADR 0236 stage 3): stored water and the coarse land trade every unit whole at the
//! stored region's edge.
use super::*;
use crate::liquid::{Ground, U};
use crate::weather::Weather;

/// A world of the water cycle on the 1536 planet of seed 5, its weather stepping the coarse land, and the column at the
/// middle of the river cell carrying most of the flow outside a lake.
fn cycle_world() -> (World, Weather, Col) {
    let map = crate::bake::shared(5, 1536);
    let w = World::with_grid(1536, 32, 5, Some(map.clone()), None, 0.0, OLDEST);
    let weather = Weather::new(map.climate.as_ref().unwrap(), None, w.sky.year).unwrap().cycle(&map, None).unwrap();
    // the river cell of most flow whose middle column is not under the sea (a mouth the sea stands over is the sea's)
    let mut ks: Vec<usize> = (0..map.rivers.len()).filter(|&k| !map.lines.lake_of.contains_key(&map.rivers[k].cell)).collect();
    ks.sort_by(|&a, &b| map.rivers[b].flow.total_cmp(&map.rivers[a].flow));
    let b = &w.bodies[0];
    let c = ks
        .iter()
        .map(|&k| {
            let s = &map.lines.segs[k];
            let (bi, face, gp) = w.grid_at(b.centre + ((s.a + s.b) * 0.5).normalize() * b.radius);
            assert_eq!(bi, 0);
            Col::new(0, face as u8, gp.x.floor() as i32, gp.y.floor() as i32)
        })
        .find(|&c| w.ground().coarse(c) != crate::liquid::SEA)
        .expect("a river's column belongs to a store of the coarse land");
    (w, weather, c)
}

/// Only a column the river or lake fills is one of its stores (bugs/2026-11-29_15-12-19): a dry column in a river's map
/// cell, dug open beside the sea, is not the river's store, so the water is not poured into that hole (`Liquids::own`,
/// `pour_inlets`).
#[test]
fn a_dry_column_in_a_rivers_cell_is_no_store_of_it() {
    let (w, _, c) = cycle_world();
    let g = w.ground();
    assert_ne!(g.coarse(c), crate::liquid::SEA, "the river's column is its store's");
    let n = w.bodies[0].n;
    let mut dry_owned = Vec::new();
    for di in -12..=12 {
        for dj in -12..=12 {
            let (f, i, j) = fold(c.face() as usize, c.i() + di, c.j() + dj, n);
            let d = Col::new(0, f as u8, i, j);
            let (lo, hi) = g.generated(d);
            if lo >= hi && g.coarse(d) != crate::liquid::SEA {
                dry_owned.push((di, dj));
            }
        }
    }
    assert!(dry_owned.is_empty(), "dry columns that belong to the river's store: {dry_owned:?}");
}

/// Stores the columns within `r` of `c` (and their neighbours), awake.
fn store(w: &mut World, c: Col, r: i32) {
    let World { bodies, edits, water, time, .. } = w;
    let g = Solid::at(bodies, edits, *time);
    for di in -r..=r {
        for dj in -r..=r {
            let (f, i, j) = fold(c.face() as usize, c.i() + di, c.j() + dj, bodies[0].n);
            let d = Col::new(0, f as u8, i, j);
            water.materialize(&g, d);
            water.wake_col(d);
        }
    }
}

/// A unit in is a unit out at a moving edge (HANDOVER.md): a river stored round a column and grown every 30 s, the coarse
/// land pouring into it and taking what leaves it. The air's ledger with the land's stores, plus what the stored water
/// took in from them (`rained`), never changes, nothing is poured from nowhere (`poured`), and water crossed both ways.
#[test]
fn a_unit_in_is_a_unit_out_across_the_hand_over() {
    let (mut w, mut weather, c) = cycle_world();
    store(&mut w, c, 6);
    let start = weather.ledger() + w.water.rained as i128;
    let ticks = 20 * 150u64;
    for tick in 0..ticks {
        w.time = tick as f64 / crate::net::TICK_HZ;
        weather.tick_world(tick, &mut w);
        for _ in 0..3 {
            w.step_water();
        }
        if tick % 600 == 599 {
            store(&mut w, c, 6 + 4 * (tick / 600 + 1) as i32);
        }
        if tick % 100 == 0 {
            assert_eq!((weather.ledger() + w.water.rained as i128 - start, w.water.counted(), w.water.poured), (0, 0, 0), "tick {tick}");
        }
    }
    assert_eq!((weather.ledger() + w.water.rained as i128 - start, w.water.counted(), w.water.poured), (0, 0, 0));
    let g = w.ground();
    let mut keys: Vec<u32> = w.water.all().iter().map(|x| x.0).filter(|&d| w.water.open_water(d)).map(|d| g.coarse(d)).collect();
    keys.sort_unstable();
    keys.dedup();
    eprintln!("coarse keys of stored open water: {keys:?}");
    eprintln!("in {} out {} units ({:.1} / {:.1} m^3), {} stored columns, {} inlets", w.water.cycle_in, w.water.cycle_out, w.water.cycle_in as f64 / U as f64, w.water.cycle_out as f64 / U as f64, w.water.stored(), w.water.inlets.len());
    // (`cycle_out` is net of what the stored water took: this map's river took more than it gave, the one before gave)
    assert!(w.water.cycle_in > 0 && w.water.cycle_out != 0 && !w.water.inlets.is_empty(), "water crossed the edge both ways");
}

/// A river's fall somebody digs at (`Body::fall_sites`): its water is stored there and runs on over the dug lip, a unit in is
/// a unit out, and neither the river above nor the pool under it overflows its banks.
#[test]
fn a_fall_dug_at_runs_on_and_holds_its_ledger() {
    let (mut w, mut weather, _) = cycle_world();
    let b = &w.bodies[0].clone();
    let sites = b.fall_sites(0);
    let site = sites.iter().max_by(|a, b| a.high.total_cmp(&b.high)).expect("a fall");
    let (_, face, gp) = w.grid_at(b.centre + site.at);
    let (i, j) = (gp.x.floor() as i32, gp.y.floor() as i32);
    // the lip's edge: the column beside a drop of half the fall or more
    let floor = |c: Col| b.first_air(b.col_height(c.face(), c.i(), c.j()));
    let n = b.n;
    let round = |r: i32| (-r..=r).flat_map(move |x| (-r..=r).map(move |y| fold(face, i + x, j + y, n))).map(|(f, i, j)| Col::new(0, f as u8, i, j));
    let lip = round(3)
        .filter(|&c| b.water_at(c.face(), c.i(), c.j()).is_some_and(|w| w.0 > floor(c) as f64))
        .max_by_key(|&c| floor(c))
        .expect("water over the lip");
    let top = |w: &World| round(12).filter_map(|c| w.water.column(c)?.last().map(|n| n.surface() as f64 / U as f64)).fold(0.0, f64::max);
    let start = weather.ledger() + w.water.rained as i128;
    for k in 1..=2 {
        let at = Block { body: 0, face: lip.face(), pos: IVec3::new(lip.i(), lip.j(), floor(lip) - k) };
        w.set_block(at, AIR);
        w.regap(at);
    }
    let (mut most, mut awake) = (0, 0);
    let t0 = std::time::Instant::now();
    for tick in 0..20 * 120u64 {
        w.time = tick as f64 / crate::net::TICK_HZ;
        weather.tick_world(tick, &mut w);
        for _ in 0..3 {
            w.step_water();
        }
        (most, awake) = (most.max(w.water.stored()), awake.max(w.water.awake()));
        assert_eq!((weather.ledger() + w.water.rained as i128 - start, w.water.counted(), w.water.poured), (0, 0, 0), "tick {tick}");
    }
    println!("a fall of {:.1} m of {}: {most} columns stored at most, {awake} awake; {:.2} ms a tick; in {} out {}; top {}", site.high, sites.len(), t0.elapsed().as_secs_f64() * 1e3 / 2400.0, w.water.cycle_in, w.water.cycle_out, top(&w));
    let river = b.water_at(lip.face(), lip.i(), lip.j()).unwrap().0;
    assert!(most > 0, "digging at the lip stores its water");
    assert!(top(&w) < river + 1.0, "stored water stands at {:.2}, the river over the lip at {river:.2}", top(&w));
}

/// A crater dug where a river fell leaves no fall there, and the others as they were.
#[test]
fn a_crater_at_a_fall_ends_it() {
    let (mut w, _, _) = cycle_world();
    let was = w.bodies[0].fall_sites(0);
    let at = was.iter().max_by(|a, b| a.high.total_cmp(&b.high)).unwrap().at;
    w.add_scar(0, Scar { dir: at.normalize(), radius: 40.0, depth: 45.0, rim: 4.0 });
    let left = w.bodies[0].fall_sites(0);
    let near = |v: &[FallSite]| v.iter().filter(|s| (s.at - at).length() < 30.0).count();
    assert!(near(&was) > 0 && near(&left) == 0 && left.len() + 4 >= was.len() && !left.is_empty(), "{} of {} left", left.len(), was.len());
}

/// A drained lake refills (ADR 0236 stage 3, the pace of 48x): the smallest lake with an outlet on the 1536 planet,
/// stored, scooped dry (what was scooped booked to the sea, so the ledger holds), refills from the coarse land's rivers
/// and the rain on it. `CYCLE_FILM=out/x.png` writes eight frames of its columns' depth, the last at the end.
#[test]
#[ignore = "about three minutes: bakes the 1536 planet, then an hour of game"]
fn a_drained_lake_refills() {
    let map = crate::bake::shared(5, 1536);
    let mut w = World::with_grid(1536, 32, 5, Some(map.clone()), None, 0.0, OLDEST);
    let mut weather = Weather::new(map.climate.as_ref().unwrap(), None, w.sky.year).unwrap().cycle(&map, None).unwrap();
    let land = crate::hydro::Land::new(&map, &map.climate.as_ref().unwrap().air().unwrap());
    let (m, nr) = (map.m, map.rivers.len() as u32);
    // each lake's columns: its cells' centres
    let b = w.bodies[0].clone();
    let mut cols: Vec<Vec<Col>> = vec![Vec::new(); land.lakes.len()];
    for (&cell, &l) in &map.lines.lake_of {
        let (f, i, j) = (cell as usize / (m * m) as usize, cell % m, (cell / m) % m);
        let off = 0.5 + 0.5 * m as f64 / map.n as f64;
        let d = crate::bake::rivers::dir(m, f, i as f64 + off, j as f64 + off);
        let (_, face, gp) = w.grid_at(b.centre + d * b.radius);
        cols[l as usize].push(Col::new(0, face as u8, gp.x.floor() as i32, gp.y.floor() as i32));
    }
    let l = (0..land.lakes.len())
        .filter(|&l| land.lakes[l].outlet.is_some() && land.lakes[l].rest > 0 && cols[l].len() >= 2 && cols[l].iter().all(|c| c.face() == cols[l][0].face()))
        .min_by_key(|&l| land.lakes[l].rest)
        .expect("a small lake with an outlet");
    let (i0, i1) = (cols[l].iter().map(|c| c.i()).min().unwrap() - 12, cols[l].iter().map(|c| c.i()).max().unwrap() + 12);
    let (j0, j1) = (cols[l].iter().map(|c| c.j()).min().unwrap() - 12, cols[l].iter().map(|c| c.j()).max().unwrap() + 12);
    let face = cols[l][0].face();
    let centre = Col::new(0, face, (i0 + i1) / 2, (j0 + j1) / 2);
    store(&mut w, centre, (i1 - i0).max(j1 - j0) / 2 + 2);
    let key = nr + l as u32;
    let box_cols: Vec<Col> = (j0..=j1).flat_map(|j| (i0..=i1).map(move |i| Col::new(0, face, i, j))).collect();
    let lake_water = |w: &World| -> i64 {
        let g = w.ground();
        box_cols.iter().filter(|&&c| g.coarse(c) == key).map(|&c| w.water.column(c).map_or(0, |ns| ns.map(|n| n.water).sum::<i64>())).sum()
    };
    // settle a minute, then scoop it dry
    let mut tick = 0u64;
    let run = |w: &mut World, weather: &mut Weather, secs: u64, tick: &mut u64| {
        for _ in 0..20 * secs {
            w.time = *tick as f64 / crate::net::TICK_HZ;
            weather.tick_world(*tick, w);
            for _ in 0..3 {
                w.step_water();
            }
            *tick += 1;
        }
    };
    run(&mut w, &mut weather, 60, &mut tick);
    let full = lake_water(&w);
    let start = weather.ledger() + w.water.rained as i128;
    let mut scooped = 0;
    {
        let World { bodies, edits, water, time, .. } = &mut w;
        let g = Solid::at(bodies, edits, *time);
        for &c in &box_cols {
            if g.coarse(c) != key {
                continue;
            }
            for _ in 0..64 {
                let Some(fl) = water.column(c).and_then(|mut ns| ns.find(|n| n.water > 0).map(|n| n.floor)) else { break };
                let x = water.scoop(&g, c, fl, i64::MAX);
                if x == 0 {
                    break;
                }
                scooped += x;
            }
        }
    }
    w.water.sea_extra += scooped;
    eprintln!("lake {l} ({} cells, rest {:.0} m^3 coarse): {:.0} m^3 stored, {:.0} scooped", cols[l].len(), land.lakes[l].rest as f64 / U as f64, full as f64 / U as f64, scooped as f64 / U as f64);
    let frame = |w: &World| -> Vec<f64> {
        let g = w.ground();
        box_cols.iter().map(|&c| if g.coarse(c) == key || w.water.open_water(c) { w.water.column(c).map_or(0, |ns| ns.map(|n| n.water).sum::<i64>()) as f64 / U as f64 } else { -1.0 }).collect()
    };
    let mut frames = vec![(0u64, frame(&w))];
    let mut secs = 0;
    while secs < 3600 {
        run(&mut w, &mut weather, 15, &mut tick);
        secs += 15;
        let v = lake_water(&w);
        frames.push((secs, frame(&w)));
        eprintln!("{secs:>5} s: {:.1} m^3 ({:.0} %)", v as f64 / U as f64, 100.0 * v as f64 / full as f64);
        assert_eq!((weather.ledger() + w.water.rained as i128 - start, w.water.counted(), w.water.poured), (0, 0, 0), "at {secs} s");
        if v * 10 >= full * 9 {
            break;
        }
    }
    if let Some(path) = std::env::var_os("CYCLE_FILM") {
        let (nx, ny, s) = ((i1 - i0 + 1) as usize, (j1 - j0 + 1) as usize, 4usize);
        let pick: Vec<usize> = (0..8).map(|k| k * (frames.len() - 1) / 7).collect();
        let (wd, ht) = (nx * s * 8 + 7 * 4, ny * s);
        let mut px = vec![255u8; wd * ht * 3];
        for (fi, &k) in pick.iter().enumerate() {
            for y in 0..ny * s {
                for x in 0..nx * s {
                    let d = frames[k].1[(y / s) * nx + x / s];
                    let c = if d < 0.0 { [110, 100, 85] } else if d < 0.05 { [150, 135, 110] } else { let t = (d / 3.0).min(1.0); [(60.0 - 50.0 * t) as u8, (150.0 - 90.0 * t) as u8, (230.0 - 80.0 * t) as u8] };
                    let o = ((ht - 1 - y) * wd + fi * (nx * s + 4) + x) * 3;
                    px[o..o + 3].copy_from_slice(&c);
                }
            }
        }
        let f = std::fs::File::create(&path).unwrap();
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), wd as u32, ht as u32);
        e.set_color(png::ColorType::Rgb);
        e.write_header().unwrap().write_image_data(&px).unwrap();
        eprintln!("frames at {:?} s", pick.iter().map(|&k| frames[k].0).collect::<Vec<_>>());
    }
    assert!(lake_water(&w) * 2 >= full, "the lake refilled at least half in an hour of game");
}

/// The landing's `own` asks each column's coarse store with the generation `Liquids` keeps (`gen_at`), not generation
/// anew (150 ms a landing at 50,000 stored columns): the same stores and inlets as `own_ref`, as time passes.
#[test]
fn the_kept_generation_owns_the_same_stores() {
    let (mut w, _, c) = cycle_world();
    store(&mut w, c, 24);
    let mut seen = 0;
    for k in 0..6 {
        w.time = k as f64 * 7000.0;
        for _ in 0..70 {
            w.step_water();
        }
        let World { bodies, edits, water, time, .. } = &mut w;
        let g = Solid::at(bodies, edits, *time);
        let kept = (water.own(&g), water.inlets.clone());
        let asked = (water.own_ref(&g), water.inlets.clone());
        assert_eq!(kept, asked, "at {} s", w.time);
        seen += kept.0.len();
    }
    assert!(seen > 0, "the river's stores are owned");
}

/// Ground melted over a river's mouth and gone cold has the sea there, not the river (`Body::land_water`): the store
/// kept (`Liquids::own`) goes with what else generation gave the body.
#[test]
fn a_melted_river_mouth_is_no_longer_its_rivers_store() {
    let (mut w, _, _) = cycle_world();
    let b = w.bodies[0].clone();
    let sea = (b.sea.unwrap() * U as f64) as i64;
    let g = w.ground();
    let c = b.map().unwrap().lines.segs.iter()
        .flat_map(|s| (0..=8).map(move |k| s.a.lerp(s.b, k as f64 / 8.0)))
        .map(|p| {
            let (_, face, gp) = w.grid_at(b.centre + p.normalize() * b.radius);
            Col::new(0, face as u8, gp.x.floor() as i32, gp.y.floor() as i32)
        })
        .find(|&c| g.coarse(c) != crate::liquid::SEA && g.generated(c).0 < sea)
        .expect("a river's column with its bed under the sea's level");
    let key = g.coarse(c);
    store(&mut w, c, 0);
    let owned = |w: &mut World| {
        let World { bodies, edits, water, time, .. } = w;
        let g = Solid::at(bodies, edits, *time);
        ((water.own(&g), water.inlets.clone()), (water.own_ref(&g), water.inlets.clone()))
    };
    assert!(owned(&mut w).0.0.contains(&key), "the river's store is owned");
    let dir = b.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5);
    w.set_melt(0, Melt { dir, reach: 40.0, end: 40.0, born: 0.0, stage: COLD });
    assert_eq!(w.ground().coarse(c), crate::liquid::SEA, "the sea's now");
    let (kept, asked) = owned(&mut w);
    assert_eq!(kept, asked);
}

/// `forget_matching` walks a body that failed to match generation without asking generation further (50,000 columns
/// round a moving river, 10-13 ms a call four times a second on the Luna save): the same water stored and forgotten
/// as the walk that asks every node (`forget_matching_ref`), a river stored round a column and grown, stepped side by
/// side.
#[test]
fn the_cheaper_walk_forgets_the_same_water() {
    let (mut a, _, c) = cycle_world();
    let (mut b, _, _) = cycle_world();
    b.water.slow_walks = true;
    let (mut most, mut fewest) = (0, usize::MAX);
    for (k, w) in [&mut a, &mut b].into_iter().enumerate() {
        store(w, c, 10);
        for tick in 0..1800u64 {
            w.time = tick as f64 / crate::net::TICK_HZ;
            w.step_water();
            if tick == 600 {
                store(w, c, 16);
            }
            if k == 0 {
                (most, fewest) = (most.max(w.water.stored()), fewest.min(w.water.stored()));
            }
        }
    }
    assert!(fewest < most, "columns were forgotten: {fewest} .. {most}");
    assert_eq!(a.water.all(), b.water.all());
    assert_eq!((a.water.counted(), a.water.stored()), (b.water.counted(), b.water.stored()));
}

/// The wires' look for water beside them, each column's generated water kept (`water_beside`), says what `water_surface` says of each cell: over
/// the ground, the sea and under it, where nothing is stored and where a block was dug.
#[test]
fn water_beside_agrees_with_the_water_surface() {
    let mut w = World::new(512, 32, 5);
    let (mut wet, mut dry, mut made) = (0, 0, Default::default());
    let look = |w: &World, made: &mut _| {
        let (mut wet, mut dry) = (0, 0);
        for k in 0..400 {
            let a = k as f64 * 2.399963;
            let y = 1.0 - (k as f64 + 0.5) / 200.0;
            let r = (1.0 - y * y).sqrt();
            let g = w.air_over_ground(0, DVec3::new(r * a.cos(), y, r * a.sin()));
            for z in [-3, -1, 0, 1, 2, 6, 12] {
                let b = Block { pos: g.pos + IVec3::new(0, 0, z), ..g };
                let is = crate::fire::beside(w, b).any(|c| w.water_surface(w.block_centre(c)).is_some());
                assert_eq!(w.water_beside(b, made), is, "{b:?}");
                if is { wet += 1 } else { dry += 1 }
            }
        }
        (wet, dry)
    };
    let (a, b) = look(&w, &mut made);
    (wet, dry) = (wet + a, dry + b);
    for k in 0..400 {
        let a = k as f64 * 2.399963;
        let y = 1.0 - (k as f64 + 0.5) / 200.0;
        let r = (1.0 - y * y).sqrt();
        let g = w.air_over_ground(0, DVec3::new(r * a.cos(), y, r * a.sin()));
        w.set_block(Block { pos: g.pos - IVec3::Z, ..g }, AIR);
    }
    look(&w, &mut Default::default());
    assert!(wet > 50 && dry > 50, "{wet} {dry}");
}
