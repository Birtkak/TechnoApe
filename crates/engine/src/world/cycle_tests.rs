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
    let k = (0..map.rivers.len()).filter(|&k| !map.lines.lake_of.contains_key(&map.rivers[k].cell)).max_by(|&a, &b| map.rivers[a].flow.total_cmp(&map.rivers[b].flow)).unwrap();
    let s = &map.lines.segs[k];
    let b = &w.bodies[0];
    let (bi, face, gp) = w.grid_at(b.centre + ((s.a + s.b) * 0.5).normalize() * b.radius);
    assert_eq!(bi, 0);
    let c = Col::new(0, face as u8, gp.x.floor() as i32, gp.y.floor() as i32);
    assert_ne!(w.ground().coarse(c), crate::liquid::SEA, "the river's column belongs to a store of the coarse land");
    (w, weather, c)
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
    assert!(w.water.cycle_in > 0 && w.water.cycle_out > 0 && !w.water.inlets.is_empty(), "water crossed the edge both ways");
}
