//! The water cycle in the world (ADR 0236 stage 3): stored water and the coarse land trade every unit whole at the
//! stored region's edge.
use super::*;
use crate::liquid::{Ground, U};
use crate::weather::Weather;

/// A world of the water cycle on the 1536 planet of seed 5, its weather stepping the coarse land, and the column at the
/// middle of the river cell carrying most of the flow outside a lake.
fn cycle_world() -> (World, Weather, Col) {
    let map = crate::bake::shared(5, 1536);
    let w = World::with_grid(1536, 32, 5, Some(map.clone()), None, grid_warp(WATER_CYCLE), WATER_CYCLE);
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
/// cell, dug open beside the sea, belonged to the river's store, so the store's water over its rest and its runoff were
/// poured into that one hole (`Liquids::own`, `pour_inlets`): a heap of water standing up beside the sea for a while on
/// a world whose rivers had run a long time. The river's own column still is its store's.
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
    let World { bodies, edits, water, sky, time, .. } = w;
    let g = Solid::at(bodies, edits, sky, *time);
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

/// The developer's fall (F9 2026-11-26_14-55-44) in the water cycle: lake 816 stored near a player is fed by the coarse
/// land (its store's head over the rest handed in, its rivers' runoff poured at its inlet), nothing poured or lifted
/// from nowhere, and its outflow falls into the canyon and goes back to the land below, every unit kept.
#[test]
#[ignore = "needs seed 303036600's 4 km bake of map version 14 (about a minute to bake, kept in saves/bakes/)"]
fn lake_816_falls_fed_by_the_coarse_land() {
    let map = crate::bake::get_at(303036600, 6144, WATER_CYCLE);
    let mut w = World::with_grid(6144, 32, 303036600, Some(map.clone()), None, grid_warp(WATER_CYCLE), WATER_CYCLE);
    let mut weather = Weather::new(map.climate.as_ref().unwrap(), None, w.sky.year).unwrap().cycle(&map, None).unwrap();
    let b = w.bodies[0].clone();
    w.store_falls(&[b.centre + b.dir(2, 415.5, 4426.5) * b.layer_r(1627.0)]);
    while w.work_falls(falls::FALL_WORK) {}
    assert_eq!(w.water.falls.get(&816), Some(&true));
    let start = weather.ledger() + w.water.rained as i128;
    let t = std::time::Instant::now();
    for tick in 0..20 * 120u64 {
        w.time = tick as f64 / crate::net::TICK_HZ;
        weather.tick_world(tick, &mut w);
        for _ in 0..3 {
            w.step_water();
        }
        if tick % 200 == 0 {
            assert_eq!((weather.ledger() + w.water.rained as i128 - start, w.water.counted(), w.water.poured), (0, 0, 0), "tick {tick}");
        }
    }
    let g = w.ground();
    let canyon: i64 = (368..380).flat_map(|i| (4405..4440).map(move |j| Col::new(0, 2, i, j))).filter(|&c| g.generated(c).0 >= g.generated(c).1).map(|c| w.water.column(c).map_or(0, |ns| ns.map(|n| n.water).sum::<i64>())).sum();
    eprintln!("120 s in {:.0} ms: {} stored, {} inlets, in {} out {} units, {canyon} on the canyon's dry floor", t.elapsed().as_secs_f64() * 1e3, w.water.stored(), w.water.inlets.len(), w.water.cycle_in, w.water.cycle_out);
    assert_eq!((weather.ledger() + w.water.rained as i128 - start, w.water.counted(), w.water.poured), (0, 0, 0));
    assert!(canyon > 0 && w.water.cycle_in > 0 && w.water.cycle_out > 0, "the fall runs, fed by the land and giving back to it");
}

/// A drained lake refills (ADR 0236 stage 3, the pace of 48x): the smallest lake with an outlet on the 1536 planet,
/// stored, scooped dry (what was scooped booked to the sea, so the ledger holds), refills from the coarse land's rivers
/// and the rain on it. `CYCLE_FILM=out/x.png` writes eight frames of its columns' depth, the last at the end.
#[test]
#[ignore = "about three minutes: bakes the 1536 planet, then an hour of game"]
fn a_drained_lake_refills() {
    let map = crate::bake::shared(5, 1536);
    let mut w = World::with_grid(1536, 32, 5, Some(map.clone()), None, grid_warp(WATER_CYCLE), WATER_CYCLE);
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
    let mut run = |w: &mut World, weather: &mut Weather, secs: u64, tick: &mut u64| {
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
        let World { bodies, edits, water, sky, time, .. } = &mut w;
        let g = Solid::at(bodies, edits, sky, *time);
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
/// anew (150 ms a landing at 50,000 stored columns): the same stores and inlets as asking generation (`own_ref`), as the
/// tide moves.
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
        let World { bodies, edits, water, sky, time, .. } = &mut w;
        let g = Solid::at(bodies, edits, sky, *time);
        let kept = (water.own(&g), water.inlets.clone());
        let asked = (water.own_ref(&g), water.inlets.clone());
        assert_eq!(kept, asked, "at {} s", w.time);
        seen += kept.0.len();
    }
    assert!(seen > 0, "the river's stores are owned");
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
