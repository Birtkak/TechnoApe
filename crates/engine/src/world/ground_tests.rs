//! Ground water in the world (ADR 0190): flooded caves, a dug well filling from its cell, springs' streams, and old
//! worlds left dry.
use super::*;
use crate::liquid::{Ground, K, SUB};
use std::sync::LazyLock;

/// The 1536 planet of seed 5 baked with its table (map version 10), shared by these tests.
static MAP: LazyLock<Arc<Map>> = LazyLock::new(|| crate::bake::shared(5, 1536));

fn world() -> World {
    World::with_grid(1536, 32, 5, Some(MAP.clone()), None, 0.0, 12)
}

/// Every column of face `f` stepping by `step`, with its generated caves as air runs (merged), its ground's first air
/// layer and its table (layers).
fn columns(w: &World, f: u8, step: usize) -> impl Iterator<Item = (Col, Vec<(i32, i32)>, i32, Option<f64>)> + '_ {
    let b = &w.bodies[0];
    (0..b.n).step_by(step).flat_map(move |i| (0..b.n).step_by(step).map(move |j| (i, j))).map(move |(i, j)| {
        let mut runs: Vec<(i32, i32)> = b.col_caves(f, i, j).to_vec();
        runs.sort_unstable();
        let mut m: Vec<(i32, i32)> = Vec::new();
        for (lo, hi) in runs {
            match m.last_mut() {
                Some(l) if lo <= l.1 => l.1 = l.1.max(hi),
                _ => m.push((lo, hi)),
            }
        }
        (Col::new(0, f, i, j), m, b.first_air(b.col_height(f, i, j)), b.table_at(f, i, j))
    })
}

/// A closed cave whose floor lies under the table is generation's water up to the table (full under it, with the
/// pressure share that puts its head at the table), one whose floor lies over it is dry; stored, the flooded one holds
/// what generation gave it, the ledger unmoved, and a player in it is in water to the table.
#[test]
fn a_cave_under_the_table_is_flooded_to_it_and_one_over_it_is_dry() {
    let mut w = world();
    let (mut wet, mut dry) = (None, None);
    for f in 0..6u8 {
        for (c, runs, zs, t) in columns(&w, f, 3) {
            let Some(t) = t else { continue };
            if w.bodies[0].open_water(f, c.i(), c.j()) {
                continue;
            }
            // a closed cave alone in its column, open air between it and the ground
            let [(lo, hi)] = runs[..] else { continue };
            if hi >= zs - 1 {
                continue;
            }
            if (lo as f64) < t - 0.5 && (hi as f64) > t + 0.5 && wet.is_none() {
                wet = Some((c, lo, hi, t));
            }
            if (lo as f64) > t + 1.0 && dry.is_none() {
                dry = Some((c, lo, hi, t));
            }
        }
    }
    let (Some((c, lo, hi, t)), Some((d, dlo, _, dt))) = (wet, dry) else { panic!("a cave through the table {wet:?} and one over it {dry:?}") };
    let g = w.ground();
    let tu = (t * U as f64) as i64;
    println!("a cave {lo}..{hi} with the table at {t:.3}; a dry one from {dlo} over the table at {dt:.3}");
    assert_eq!(g.generated_other(c), vec![(lo as i64 * U, tu, 0, crate::fluids::WATER)], "flooded to the table");
    assert!(g.generated_other(d).is_empty(), "dry over the table");
    assert_eq!(w.water.surface_at(&g, c, lo as f64 + 0.5), Some(tu as f64 / U as f64), "a body in it is in water to the table");
    assert_eq!(w.water.surface_at(&g, d, dlo as f64 + 0.5), None);
    // stored: what generation gave, nothing made or lost
    let before = w.water.counted();
    {
        let World { bodies, edits, water, time, .. } = &mut w;
        water.materialize(&Solid::at(bodies, edits, *time), c);
    }
    let held: Vec<(i32, i32, i64)> = w.water.all().into_iter().find(|x| x.0 == c).unwrap().1;
    assert!(held.contains(&(lo, hi, tu - lo as i64 * U)), "{held:?}");
    assert_eq!((before, w.water.counted()), (0, 0));
}

/// A cave full under the table holds the pressure share that gives its head the table's (`liquid::K` units of head a
/// unit over its roof), so stored it lies still.
#[test]
fn a_cave_full_under_the_table_presses_to_it() {
    let w = world();
    let g = w.ground();
    let found = (0..6u8).flat_map(|f| columns(&w, f, 3).collect::<Vec<_>>()).find(|(c, runs, zs, t)| {
        let [(_, hi)] = runs[..] else { return false };
        t.is_some_and(|t| (hi as f64) < t - 2.0) && hi < zs - 1 && !w.bodies[0].open_water(c.face(), c.i(), c.j())
    });
    let (c, runs, _, t) = found.expect("a cave under the table");
    let (lo, hi) = runs[0];
    let tu = (t.unwrap() * U as f64) as i64;
    assert_eq!(g.generated_other(c), vec![(lo as i64 * U, hi as i64 * U, (tu - hi as i64 * U) / K, crate::fluids::WATER)]);
}

/// The column a well can be dug in: land with no cave and no open water, the table 3 to 12 m under the ground, the
/// aquifer's floor well under it.
fn well_site(w: &World) -> (Col, i32, f64) {
    let g = w.ground();
    for f in 0..6u8 {
        for (c, runs, zs, t) in columns(w, f, 7) {
            let Some(t) = t else { continue };
            let Some(a) = g.aquifer(c) else { continue };
            if runs.is_empty() && (3.0..12.0).contains(&(zs as f64 - t)) && a.base < t - 10.0 && a.k >= 1e-6 {
                return (c, zs, t);
            }
        }
    }
    panic!("no well site");
}

/// Seconds of the server's water: `seep` and the heat (once a second, `cool_fluids`) and 60 steps.
fn second(w: &mut World) {
    seconds(w, 1.0);
}

/// `second` with `dt` seconds of ground water in its one `seep` (a well's hours of filling without their steps).
fn seconds(w: &mut World, dt: f64) {
    w.cool_fluids(dt, |_| false);
    for _ in 0..60 {
        w.step_water();
    }
}

/// The water in the well (the gaps of column c from layer `floor` up), units.
fn in_well(w: &World, c: Col) -> i64 {
    w.water.column(c).map_or(0, |ns| ns.map(|n| n.water).sum())
}

/// A shaft dug 3 m under the table fills from its cell at the well's rate (Peaceman's index over the shaft's wetted
/// height, the rule's, on the world's clock) to the table and no higher; the stored water and the aquifer's own ledger balance every second,
/// and after two and a half blocks are bailed out it fills again, the bucket's water counted out.
#[test]
fn a_hole_dug_under_the_table_fills_to_it_at_the_rule_and_the_ledger_holds() {
    let mut w = world();
    let (c, zs, t) = well_site(&w);
    let bottom = (t - 3.0).floor() as i32;
    for z in bottom..zs {
        let b = Block { body: 0, face: c.face(), pos: IVec3::new(c.i(), c.j(), z) };
        w.set_block(b, AIR);
        w.regap(b);
    }
    assert!(w.water.column(c).is_some(), "the dug column is stored, dry, to fill");
    assert_eq!(in_well(&w, c), 0);
    // the first second by hand: Q = 2 pi K b / ln(0.198 dx / 0.198) (h - floor), b the shaft's wetted height, whole
    // units, on the world's clock (ADR 0527: the calendar's pace is the cells' alone)
    let a = {
        let g = w.ground();
        let mut g = g;
        g.air = Some(Air { sky: &w.sky, t: w.time, temp: None, humid: None });
        (g.aquifer(c).unwrap(), g.calendar())
    };
    let (aq, pace) = a;
    // the calendar's pace: the real year over the game's
    assert!((pace - 365.25 * 86_400.0 / w.sky.year).abs() < 1e-9 && pace > 1.0, "ground water's pace {pace}, the year {} s", w.sky.year);
    let wi = 2.0 * std::f64::consts::PI * aq.k * (aq.table - bottom as f64) / (aq.dx).ln();
    let first = (wi * (aq.table - bottom as f64) * (U * SUB) as f64) as i64 / SUB;
    second(&mut w);
    let got = in_well(&w, c);
    println!("well at ({}, {}): table {t:.3}, floor {bottom}, K {:e}, b {:.1} m, pace {pace:.2}: {got} units in the first second, {first} by hand", c.i(), c.j(), aq.k, aq.rest - aq.base);
    assert!((got - first).abs() <= 1, "{got} against {first}");
    let top = |w: &World| bottom as f64 + in_well(w, c) as f64 / U as f64;
    let mut secs = 1;
    while (t - top(&w)) * 64.0 > 1.0 {
        seconds(&mut w, 600.0);
        secs += 1;
        assert!(top(&w) <= t + 1.0 / U as f64, "over the table: {} against {t}", top(&w));
        assert_eq!((w.water.counted(), w.water.ground_ledger()), (0, 0), "the ledger at {secs} s");
        assert!(secs < 20_000, "never filled: {} against {t}", top(&w));
    }
    for _ in 0..200 {
        second(&mut w);
        assert!(top(&w) <= t + 1.0 / U as f64, "over the table: {} against {t}", top(&w));
    }
    println!("filled to {:.4} (table {t:.4}) in {secs} s; aquifer cells touched {}", top(&w), w.water.aquifer.len());
    assert!((top(&w) - t).abs() * 64.0 <= 1.0);
    assert_eq!((w.water.counted(), w.water.ground_ledger()), (0, 0));
    // bailed: two and a half blocks out by the bucket, counted out; it fills again
    let bail = 2 * U + U / 2;
    let mut took = 0;
    while took < bail {
        let z = (top(&w) - 1e-6).floor() as i32;
        let World { bodies, edits, water, time, .. } = &mut w;
        took += water.scoop(&Solid::at(bodies, edits, *time), c, z, (bail - took).min(U));
    }
    assert_eq!((took, w.water.counted()), (bail, -bail), "the bucket's");
    for _ in 0..secs + 200 {
        seconds(&mut w, 600.0);
        assert_eq!((w.water.counted(), w.water.ground_ledger()), (-bail, 0));
    }
    assert!((top(&w) - t).abs() * 64.0 <= 1.0, "filled again: {} against {t}", top(&w));
    // and left at rest the touched cells go back to the table's rest, to be dropped
    for _ in 0..20_000 {
        if w.water.aquifer.is_empty() {
            break;
        }
        second(&mut w);
    }
    assert!(w.water.aquifer.is_empty(), "cells still off rest: {:?}", w.water.aquifer.keys().collect::<Vec<_>>());
    assert_eq!((w.water.counted(), w.water.ground_ledger()), (-bail, 0));
}

/// The developer's (2026-12-18, a mine 121 m down): "ground water is tad bit too much ... u should be able to clear
/// it". A gallery six columns long and two high dug 12 m under the table takes in under half a bucket in its first
/// minute whatever the rock (the fastest of `rocks.toml`, 1e-5 m/s, gives 0.27; it was full, 12 blocks and their
/// pressure, in seconds); bailed dry, ten seconds later it holds under a sixteenth of a bucket, so a bucket outruns it.
#[test]
fn a_gallery_under_the_table_takes_water_slowly_and_is_bailed_dry() {
    let mut w = world();
    let site = (0..6u8).find_map(|f| {
        let g = w.ground();
        columns(&w, f, 7).find_map(|(c, _, zs, t)| {
            let t = t?;
            let ok = (0..6).all(|d| {
                let c = Col::new(0, f, c.i() + d, c.j());
                let b = &w.bodies[0];
                let (Some(a), Some(td)) = (g.aquifer(c), b.table_at(f, c.i(), c.j())) else { return false };
                b.col_caves(f, c.i(), c.j()).is_empty() && !b.open_water(f, c.i(), c.j()) && (td - t).abs() < 1.0 && a.base < td - 16.0 && a.k >= 1e-6 && b.first_air(b.col_height(f, c.i(), c.j())) as f64 > td + 2.0 && zs as f64 > td + 2.0
            });
            ok.then_some((c, t))
        })
    });
    let (c, t) = site.expect("six columns in a row over one table");
    let floor = t.floor() as i32 - 12;
    let cols: Vec<Col> = (0..6).map(|d| Col::new(0, c.face(), c.i() + d, c.j())).collect();
    for &c in &cols {
        for z in floor..floor + 2 {
            let b = Block { body: 0, face: c.face(), pos: IVec3::new(c.i(), c.j(), z) };
            w.set_block(b, AIR);
            w.regap(b);
        }
    }
    let held = |w: &World| cols.iter().map(|&c| in_well(w, c)).sum::<i64>();
    for _ in 0..60 {
        second(&mut w);
    }
    let minute = held(&w);
    println!("gallery at {c:?}, floor {floor}, table {t:.2}: {minute} units in a minute ({:.3} buckets)", minute as f64 / U as f64);
    assert!(minute > 0 && minute < U / 2, "{minute} units in the first minute, a bucket is {U}");
    for &c in &cols {
        while in_well(&w, c) > 0 {
            let World { bodies, edits, water, time, .. } = &mut w;
            assert!(water.scoop(&Solid::at(bodies, edits, *time), c, floor, U) > 0, "water the bucket cannot reach");
        }
    }
    assert_eq!(held(&w), 0, "bailed dry");
    for _ in 0..10 {
        second(&mut w);
    }
    assert!(held(&w) < U / 16, "{} units back in ten seconds", held(&w));
    assert_eq!(w.water.ground_ledger(), 0);
}

/// `seep` looks only at the gaps that may be wells: the same water, heat
/// and aquifers as the walks of every stored column (`slow_walks`), side by side.
#[test]
fn the_shorter_look_seeps_the_same_water() {
    let run = |slow: bool| {
        let mut w = world();
        w.water.slow_walks = slow;
        let (c, zs, t) = well_site(&w);
        let set = |w: &mut World, i: i32, z: std::ops::Range<i32>, m: u16| {
            for z in z {
                let b = Block { body: 0, face: c.face(), pos: IVec3::new(c.i() + i, c.j(), z) };
                w.set_block(b, m);
                w.regap(b);
            }
        };
        let deep = t.floor() as i32;
        set(&mut w, 0, zs - 1..zs, AIR);
        let (mut out, mut most) = (Vec::new(), 0);
        for s in 0..240 {
            match s {
                // over the table first, looked at and passed by, then under it
                20 => set(&mut w, 0, deep - 3..zs, AIR),
                60 => set(&mut w, 2, deep - 2..zs, AIR),
                90 | 91 => {
                    let World { bodies, edits, water, time, .. } = &mut w;
                    let d = Col::new(0, c.face(), c.i() + 6, c.j());
                    assert!(water.pour_kind(&Solid::at(bodies, edits, *time), d, zs + 8, 6 * U, if s == 90 { crate::fluids::WATER } else { super::volcano::lava().0 }));
                }
                150 => set(&mut w, 0, deep - 3..zs, BLOCKS.id("stone")),
                _ => {}
            }
            w.time += 600.0;
            second(&mut w);
            most = most.max(w.water.aquifer.len());
            if s % 10 == 9 {
                out.push((w.water.all(), w.water.heats().len(), w.water.counted(), w.water.ground_ledger(), w.water.ground_extra));
            }
        }
        assert!(most > 0, "the wells took from the aquifer");
        out
    };
    let (fast, slow) = (run(false), run(true));
    for (k, (a, b)) in fast.iter().zip(&slow).enumerate() {
        assert!(a == b, "at {} s: {:?} against {:?}", k * 10 + 9, (a.0.len(), a.1, a.2, a.3, a.4), (b.0.len(), b.1, b.2, b.3, b.4));
    }
}

/// A spring is a cell where the table meets the ground; where its flow is a litre a second or more a stream starts
/// there, running down to a river, lake or sea with water in it.
#[test]
fn a_spring_where_the_table_meets_the_ground_starts_a_stream() {
    // (the map without ground water is the same land with the table off: version 9 is the land before hill country).
    // The land is the one before the gentle rise: on this small planet the gentler land's strongest spring gives
    // 0.8 l/s, under a stream's litre, so the rule is tested on the steeper land of map version 12, its table solved
    // coarse to fine as today's (ADR 0465: version 12's one-grid solve was some 45 s of this test; the rule is the same)
    let steep = Arc::new(crate::bake::Map::bake_with(5, 1536, &crate::bake::land::Params { nested_water: true, ..crate::bake::land::Params::before_gentle() }));
    let new = &*steep;
    let old = crate::bake::Map::bake_with(5, 1536, &crate::bake::land::Params { ground_water: false, ..crate::bake::land::Params::before_gentle() });
    let seeping = (0..new.h.len()).filter(|&c| new.table[c] != crate::bake::ground::DRY && new.table[c] >= new.h[c] - 1e-3 && new.h[c] > 0.0).count();
    let was: std::collections::HashSet<u32> = old.rivers.iter().map(|r| r.cell).collect();
    let streams: Vec<&crate::bake::rivers::Reach> = new.rivers.iter().filter(|r| !was.contains(&r.cell)).collect();
    // a stream's head: no new reach drains into it
    let heads: Vec<&&crate::bake::rivers::Reach> = streams.iter().filter(|r| !streams.iter().any(|o| o.to == r.cell)).collect();
    println!("{seeping} seeping cells, {} streams of {} cells", heads.len(), streams.len());
    assert!(!heads.is_empty(), "a spring starts a stream");
    for h in &heads {
        let c = h.cell as usize;
        assert!(new.table[c] >= new.h[c] - 1e-3, "a stream starts where the table meets the ground: cell {c} table {} ground {}", new.table[c], new.h[c]);
        assert!(h.flow > 0.0);
    }
    // the reaches before are kept, each as it was
    assert!(old.rivers.iter().all(|r| new.rivers.iter().any(|n| n.cell == r.cell && n.to == r.to)));
    // and a stream holds water in the world
    let w = World::with_grid(1536, 32, 5, Some(steep.clone()), None, 0.0, 12);
    let b = &w.bodies[0];
    let m = new.m as usize;
    let h = heads[0].cell as usize;
    let (f, ci, cj) = (h / (m * m), h % m, (h / m) % m);
    let s = b.n as usize / m;
    let wet = (0..s * s).any(|k| b.water_at(f as u8, (ci * s + k % s) as i32, (cj * s + k / s) as i32).is_some_and(|x| x.1 != crate::liquid::SEA));
    assert!(wet, "the stream's first cell holds water");
}

/// The table's solve settles under its cap on the planets these tests bake, and the map says so (ADR 0190: a field
/// not settled is kept, so a bake that stops settling shows here and in `report=1`, not in a panic).
#[test]
fn the_tables_solve_settles_on_the_planets_the_tests_bake() {
    for (n, m) in [(1536, MAP.clone()), (768, crate::bake::shared(5, 768))] {
        let (sweeps, residual) = m.solve;
        println!("planet {n}: {sweeps} sweeps, residual {residual:.1e} m");
        assert!(sweeps > 0 && (sweeps as usize) < crate::bake::ground::SWEEPS && (residual as f64) < crate::bake::ground::TOL, "planet {n}: {sweeps} sweeps, residual {residual} m");
        assert_eq!(crate::bake::Map::from_bytes(&m.to_bytes()).unwrap().solve, m.solve, "kept in the map's bytes");
    }
}

/// Two bakes of one seed give one table; and two worlds, one on a map and one on its bytes read back (a client's
/// copy), the same cave water. (The 768 planet of seed 5 floods no cave column, so the caves are the 1536's.)
#[test]
fn two_worlds_of_one_seed_agree() {
    let (a, b) = (Arc::new(crate::bake::Map::bake(5, 768)), crate::bake::shared(5, 768));
    assert_eq!((a.hash, a.version), (b.hash, crate::bake::VERSION));
    assert!(a.table == b.table && !a.table.is_empty());
    let copy = Arc::new(crate::bake::Map::from_bytes(&MAP.to_bytes()).unwrap());
    assert_eq!((copy.hash, &copy.table), (MAP.hash, &MAP.table));
    let [wa, wb] = [MAP.clone(), copy].map(|m| World::with_grid(1536, 32, 5, Some(m), None, 0.0, 12));
    let (ga, gb) = (wa.ground(), wb.ground());
    let mut wet = 0;
    for f in 0..6u8 {
        for (c, runs, _, _) in columns(&wa, f, 3) {
            if !runs.is_empty() {
                let x = ga.generated_other(c);
                wet += !x.is_empty() as usize;
                assert_eq!(x, gb.generated_other(c));
            }
        }
    }
    println!("{wet} cave columns with water, the same in both");
    assert!(wet > 0, "no flooded cave column to compare");
}

/// Holes 3 blocks deep dug at `n` dry-land spots within `r` columns of the spawn of `w`, `secs` seconds of the
/// server's water after: per hole (column, ground's first air, table there, water in it, units).
fn shallow_digs(w: &mut World, n: usize, r: i32, secs: usize) -> Vec<(Col, i32, Option<f64>, i64)> {
    let s = w.block_at(w.bodies[0].spawn_point());
    let (f, si, sj) = (s.face, s.pos.x, s.pos.y);
    let mut spots = Vec::new();
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    while spots.len() < n {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let (i, j) = (si + (x % (2 * r as u64)) as i32 - r, sj + ((x >> 32) % (2 * r as u64)) as i32 - r);
        let b = &w.bodies[0];
        let zs = b.first_air(b.col_height(f, i, j));
        let dry = !b.open_water(f, i, j) && b.col_caves(f, i, j).is_empty();
        if dry && !spots.iter().any(|&(c, _): &(Col, i32)| (c.i() - i).abs() < 3 && (c.j() - j).abs() < 3) {
            spots.push((Col::new(0, f, i, j), zs));
        }
    }
    for &(c, zs) in &spots {
        for z in zs - 3..zs {
            let b = Block { body: 0, face: c.face(), pos: IVec3::new(c.i(), c.j(), z) };
            w.set_block(b, AIR);
            w.regap(b);
        }
    }
    for _ in 0..secs {
        second(w);
    }
    spots.into_iter().map(|(c, zs)| (c, zs, w.bodies[0].table_at(c.face(), c.i(), c.j()), in_well(w, c))).collect()
}

/// The developer's (2026-11-28): "when u dig 1 to 3 blocks down in most place on the world surface it will fill with
/// a small row of water". The 8 km planet of seed 891131900 (its map in saves/bakes): ten holes 3 blocks deep on dry
/// land near the spawn, ten minutes of water. `cargo test -p engine --lib shallow_digs_near -- --ignored --nocapture`
#[test]
#[ignore]
fn shallow_digs_near_the_spawn_stay_dry() {
    let seed = 891131900;
    let mut w = World::with_grid(12288, 32, seed, Some(crate::bake::get_at(seed, 12288, GENERATION)), None, 0.0, GENERATION);
    let holes = shallow_digs(&mut w, 30, 300, 600);
    for (c, zs, t, got) in &holes {
        let wa = w.bodies[0].water_at(c.face(), c.i(), c.j());
        println!("hole ({}, {}, {}): ground {zs}, table {:+.2} m, water_at {:?}, water {got} units", c.face(), c.i(), c.j(), t.map_or(f64::NAN, |t| t - *zs as f64), wa.map(|x| (x.0 - *zs as f64, x.1)));
    }
    let wet = holes.iter().filter(|h| h.3 > U / 16).count();
    println!("{wet} of {} filled", holes.len());
    assert_eq!(wet, 0, "shallow holes on dry land fill");
}

/// A hole 3 blocks deep in column `c` (ground's first air `zs`), then `secs` seconds of the server's water: what
/// stands in it, units.
fn dig3(w: &mut World, c: Col, zs: i32, secs: usize) -> i64 {
    for z in zs - 3..zs {
        let b = Block { body: 0, face: c.face(), pos: IVec3::new(c.i(), c.j(), z) };
        w.set_block(b, AIR);
        w.regap(b);
    }
    for _ in 0..secs {
        second(w);
    }
    in_well(w, c)
}

/// The developer's (2026-12-12): ground water is "stored in the block so it only comes out when you mine it". A cave
/// under the table is made dry and stays dry when its column is stored by a block set on its floor; the rock dug out
/// under it fills.
#[test]
fn a_cave_under_the_table_stays_dry_until_the_rock_under_it_is_dug() {
    let mut w = World::with_grid(1536, 32, 5, Some(MAP.clone()), None, 0.0, GENERATION);
    let site = (0..6u8).find_map(|f| {
        let g = w.ground();
        columns(&w, f, 1).find_map(|(c, runs, zs, t)| {
            let &(lo, hi) = runs.first()?;
            let a = g.aquifer(c)?;
            (hi - lo >= 3 && hi < zs && (lo as f64) < t? - 3.0 && a.base < lo as f64 - 6.0 && a.k >= 1e-6 && g.gaps(c).iter().any(|x| x.0 == lo)).then_some((c, lo))
        })
    });
    let (c, lo) = site.expect("a cave under the table");
    assert!(w.ground().generated_other(c).is_empty(), "made dry");
    let set = |w: &mut World, z: i32, id| {
        let b = Block { body: 0, face: c.face(), pos: IVec3::new(c.i(), c.j(), z) };
        w.set_block(b, id);
        w.regap(b);
        for _ in 0..120 {
            second(w);
        }
    };
    set(&mut w, lo, BLOCKS.id("lamp"));
    assert_eq!(in_well(&w, c), 0, "a block set in it lets no water in");
    for z in (lo - 3..=lo).rev() {
        set(&mut w, z, AIR);
    }
    println!("{c:?}, floor {lo}: {} units in the hole dug under it", in_well(&w, c));
    assert!(in_well(&w, c) > 0, "the rock dug out under it gives its water");
}

/// The developer's (2026-11-28): a hole 1 to 3 blocks deep filled with a row of water. Away from open water and wetland
/// the table lies at least `DRY_ZONE` under the ground, so such a hole stays dry; by a river, lake or sea it lies no
/// lower than that water's level, so a hole under it fills; dug deeper it fills.
#[test]
fn a_shallow_dig_far_from_water_stays_dry_and_one_under_a_rivers_level_fills() {
    let w = World::with_grid(1536, 32, 5, Some(MAP.clone()), None, 0.0, GENERATION);
    let b = &w.bodies[0];
    let wet = crate::biomes::ROWS.biomes.iter().position(|x| x.name == "wetland").map(|x| x as u8);
    let mut site = None;
    for f in 0..6u8 {
        for (c, runs, zs, _) in columns(&w, f, 5) {
            let (i, j) = (c.i(), c.j());
            let Some(raw) = b.map_table(f, i, j) else { continue };
            let level = b.water_at(f, i, j).map_or(f64::NEG_INFINITY, |x| x.0);
            let d = b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5);
            if runs.is_empty() && !b.open_water(f, i, j) && (zs as f64 - raw) < 1.5 && level < zs as f64 - 8.0 && b.biome_at(f as usize, i as f64 + 0.5, j as f64 + 0.5, d) != wet {
                site = Some((c, zs, raw));
                break;
            }
        }
        if site.is_some() {
            break;
        }
    }
    let (c, zs, raw) = site.expect("a column far from water whose baked table is at the ground");
    let mut w = w;
    let got = dig3(&mut w, c, zs, 300);
    println!("({}, {}, {}): ground {zs}, baked table {raw:.2}, the world's {:?}: {got} units in the hole", c.face(), c.i(), c.j(), w.bodies[0].table_at(c.face(), c.i(), c.j()));
    assert_eq!(got, 0, "a 3-block hole far from water fills");
    // the rule on every land column: never over the bake's, at least the dry zone under the ground unless open
    // water's level by it (a river's, a lake's: none under that level) or a wetland keeps it higher
    let b = &w.bodies[0];
    let (mut kept, mut by_water) = (0, 0);
    for f in 0..6u8 {
        for (c, _, zs, t) in columns(&w, f, 9) {
            let (Some(t), Some(raw)) = (t, b.map_table(f, c.i(), c.j())) else { continue };
            let level = b.water_at(f, c.i(), c.j()).map_or(f64::NEG_INFINITY, |x| x.0);
            let d = b.dir(f as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5);
            assert!(t <= raw, "over the bake's at {c:?}");
            if b.biome_at(f as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5, d) == wet {
                assert_eq!(t, raw);
                continue;
            }
            assert!(t <= zs as f64 - b.dry_depth() || t >= raw.min(level), "{c:?}: {t} with the ground {zs}, open water at {level}");
            assert!(t >= raw.min(level), "under the open water's level at {c:?}");
            kept += (t > zs as f64 - b.dry_depth()) as usize;
            by_water += (level > zs as f64 - b.dry_depth() && raw > zs as f64 - b.dry_depth()) as usize;
        }
    }
    println!("{kept} columns keep a table within the dry zone by open water ({by_water} by a river's, a lake's or the sea's level)");
    assert!(by_water > 0, "no shore column to try");
}

/// `aquifer` asks the column's height and open water once and gives what `table_at` and `open_water` gave
/// (`aquifer_ref`), to the bit, over land, sea, rivers and lakes, in the oldest generation played and the newest.
#[test]
fn the_aquifer_asked_in_one_pass_is_the_two_calls() {
    for gen in [OLDEST, GENERATION] {
        let w = World::with_grid(1536, 32, 5, Some(MAP.clone()), None, 0.0, gen);
        let b = &w.bodies[0];
        let (mut some, mut open, mut n, mut land, mut lowered) = (0, 0, 0, 0, 0);
        for f in 0..6u8 {
            for i in (0..b.n).step_by(9) {
                for j in (0..b.n).step_by(9) {
                    let (a, r) = (b.aquifer(f, i, j), b.aquifer_ref(f, i, j));
                    assert_eq!(format!("{a:?}"), format!("{r:?}"), "gen {gen} face {f} ({i}, {j})");
                    some += a.is_some() as u32;
                    open += b.open_water(f, i, j) as u32;
                    land += b.land_water(f, i, j).is_some() as u32;
                    lowered += (b.table_at(f, i, j) != b.map_table(f, i, j)) as u32;
                    n += 1;
                }
            }
        }
        assert!(some > n / 20 && open > n / 20, "gen {gen}: {some} aquifers, {open} open water of {n}");
        // (a river's or a lake's columns, and columns whose table the dry zone moved)
        assert!(land > 0 && lowered > 0, "gen {gen}: {land} river or lake, {lowered} moved");
    }
}

/// A scar told again is the same scar: a singleplayer client's world is its server's own bodies, so each was added twice,
/// and its save's again at every load (one save held one crater four times, 2026-12-09).
#[test]
fn a_scar_told_twice_is_one() {
    let w = World::new(256, 64, 3);
    let (b, s) = (&w.bodies[0], crate::impact::scar(w.bodies[0].spawn, 60.0));
    b.add_scar(s);
    let h = b.height(s.dir);
    b.add_scar(s);
    assert_eq!((b.scars(), b.height(s.dir)), (vec![s], h));
}

/// The heights kept for the world's look-ups are the ones made afresh, before a scar and after it.
#[test]
fn a_kept_height_is_the_made_one_before_and_after_a_scar() {
    for w in [World::new(256, 64, 3), World::baked(256, 64, 3)] {
        let b = &w.bodies[0];
        let (f, i, j) = b.locate(b.spawn);
        let (f, i, j) = (f as u8, i as i32, j as i32);
        let made = |i: i32, j: i32| {
            let (ci, cj) = (i as f64 + 0.5, j as f64 + 0.5);
            b.height_at(f as usize, ci, cj, b.dir(f as usize, ci, cj), 0)
        };
        let same = || {
            // (asked twice: the second is the kept one)
            for (x, y) in (-6..=6).flat_map(|x| (-6..=6).map(move |y| (i + x, j + y))).chain([(i, j)]) {
                assert_eq!([b.kept_col_height(f, x, y); 2], [made(x, y), b.kept_col_height(f, x, y)], "({x}, {y})");
            }
            made(i, j)
        };
        let before = same();
        assert!(!b.tiles.heights.lock().unwrap().is_empty(), "nothing kept");
        b.add_scar(crate::impact::scar(b.spawn, 20.0));
        assert_ne!(before, same(), "the scar did not move the ground");
    }
}

/// A melt's step drops what was kept of the ring it ran over and nothing else, and a step told late (a singleplayer client
/// hears of it after the server's next) does not set it back.
#[test]
fn a_melts_step_drops_only_its_ring() {
    let w = World::new(256, 64, 3);
    let b = &w.bodies[0];
    let (dir, far) = (b.spawn, b.radius * std::f64::consts::PI);
    let m = |reach: f64| crate::world::Melt { reach, ..crate::world::Melt::whole(dir, b.radius, 10.0, 0.0) };
    let (f, i, j) = b.locate(-dir);
    let kept = || b.tiles.map.lock().unwrap().len();
    b.set_melt(m(far * 0.2));
    b.tile(f as u8, 0, i as i32 / CS, j as i32 / CS);
    let n = kept();
    assert!(n > 0);
    b.set_melt(m(far * 0.3));
    assert_eq!(kept(), n, "the far side's heights are kept");
    b.set_melt(m(far * 0.2));
    assert_eq!(b.melts(), vec![m(far * 0.3)], "a step told late");
    // (a column far from it, so no tile holds it)
    b.kept_col_height(((f + 1) % 6) as u8, b.n / 2, b.n / 2);
    assert_eq!(b.tiles.heights.lock().unwrap().len(), 1);
    b.set_melt(m(far * 1.1));
    assert_eq!(kept(), 0, "the ring's heights are dropped");
    assert!(b.tiles.heights.lock().unwrap().is_empty(), "a look-up's height is dropped");
}

/// A whole melt that cools takes only the older ones with it: a younger crater's floor stays molten in it. With the clock
/// set back to long before it, it is over: it does not stand half run until its hour comes again.
#[test]
fn a_cooling_world_keeps_its_younger_melts() {
    use crate::world::{Melt, COOL_S, FRONT_S, STEPS};
    let w = World::new(256, 64, 3);
    let b = &w.bodies[0];
    let (dir, born) = (b.spawn, 5000.0);
    let old = Melt::sheet(dir, 20.0, 10.0);
    b.set_melt(old);
    let whole = Melt::whole(dir, b.radius, 30.0, born);
    b.set_melt(whole.at(born + FRONT_S, b.radius));
    assert_eq!(b.melts().len(), 1, "the older sheet went");
    let young = Melt::sheet(-dir, 20.0, born + 800.0);
    b.set_melt(young);
    b.set_melt(whole.at(born + COOL_S * 0.9, b.radius));
    assert_eq!((b.melts().len(), b.melt_stage(-dir), b.melt_stage(dir)), (2, Some(0), Some(2)));
    // (singleplayer's client may hear of the old sheet after the server's whole melt took it)
    b.set_melt(old);
    assert_eq!((b.melts().len(), b.melt_stage(dir)), (2, Some(2)), "an old melt told late");
    let back = whole.at(0.0, b.radius);
    assert_eq!((back.reach, back.stage), (back.end, STEPS), "the clock set back");
}

/// Ground an impact melted (`Melt`): a whole body's has magma on top, no sea, plants or ice and its own biome, crusts over
/// and goes cold by the clock; a sheet's leaves the ground beyond it as it was.
#[test]
fn melted_ground_glows_and_cools_to_rock() {
    use crate::world::{Melt, COOL_S, FRONT_S};
    let mut w = World::baked(256, 64, 3);
    let up = w.bodies[0].spawn;
    let tops = |w: &World| -> Vec<u16> {
        (0..400).map(|k| {
            let (z, a) = (1.0 - (k as f64 + 0.5) / 200.0, k as f64 * 2.399963);
            let r = (1.0 - z * z).sqrt();
            let c = w.air_over_ground(0, DVec3::new(r * a.cos(), r * a.sin(), z));
            w.block(Block { pos: c.pos - glam::IVec3::Z, ..c })
        }).collect()
    };
    let was = tops(&w);
    let [magma, glowing, rock] = ["magma", "glowing crust", "basalt"].map(|n| BLOCKS.id(n));
    let b = w.bodies[0].clone();
    let sheet = Melt::sheet(up, 20.0, 0.0);
    w.set_melt(0, sheet);
    let part = tops(&w);
    assert!(was.iter().zip(&part).filter(|(a, b)| a != b).count() < 20, "the ground beyond a sheet as it was");
    let whole = Melt::whole(up, b.radius, 30.0, 0.0);
    w.set_melt(0, whole);
    w.set_melt(0, whole.at(FRONT_S / 2.0, b.radius));
    let half = tops(&w).iter().filter(|m| **m == magma || **m == glowing).count();
    assert!((120..280).contains(&half), "its front half way round: {half} of 400");
    w.set_melt(0, whole.at(FRONT_S, b.radius));
    assert_eq!(w.bodies[0].melts().len(), 1, "a whole melt takes the sheets with it");
    let hot = tops(&w);
    // (an ore body's outcrop stands out of it)
    let odd: std::collections::BTreeSet<&str> = hot.iter().zip(&was).filter(|(m, was)| ![magma, glowing, rock].contains(m) && m != was && !crate::survey::is_ore(**m)).map(|(m, _)| m).map(|m| BLOCKS.get(*m).map_or("air", |d| d.name.as_str())).collect();
    assert!(odd.is_empty(), "only melt and its crust on top: {odd:?}");
    assert!(hot.contains(&magma));
    for k in 0..400 {
        let d = DVec3::new((k as f64).cos(), (k as f64 * 1.7).sin(), (k as f64 * 0.3).cos()).normalize();
        let c = w.air_over_ground(0, d);
        assert_eq!(w.bodies[0].biome_at(c.face as usize, c.pos.x as f64 + 0.5, c.pos.y as f64 + 0.5, d), Some(crate::bake::life::MOLTEN));
        assert_eq!(w.bodies[0].water_at(c.face, c.pos.x, c.pos.y), None, "no sea, river or lake");
    }
    let mut left = usize::MAX;
    for t in [0.0, COOL_S * 0.2, COOL_S * 0.6, COOL_S * 0.9] {
        let m = w.bodies[0].melts()[0];
        w.set_melt(0, m.at(t, b.radius));
        assert_eq!(w.bodies[0].melts().len(), 1, "the same melt, cooler");
        let n = tops(&w).iter().filter(|m| **m == magma || **m == glowing).count();
        assert!(n < left, "less of it glows at {t} s: {n} of {left}");
        left = n;
    }
    assert_eq!(left, 0, "cold rock");
}

/// Where a melt took the sea its floor holds a sea of lava over the old sea's level, not water (ADR 0437): open while
/// it is magma, under a sheet of its crust once the clock crusts it, and of cold rock after; hot as poured lava. When
/// the planet has cooled the lava is gone and the sea is back.
#[test]
fn a_melted_sea_is_lava_until_the_sea_returns() {
    use crate::world::{Melt, COOL_S, FRONT_S, LAVA_RISE};
    let mut w = World::baked(256, 64, 3);
    let b = w.bodies[0].clone();
    let old = b.sea.expect("a baked planet has a sea");
    let sea = old + LAVA_RISE;
    let lava = super::volcano::lava().0;
    // a column of the open sea, its floor well under the level
    let n = b.n;
    let (f, i, j) = (0..6u8)
        .flat_map(|f| (0..n).step_by(7).flat_map(move |i| (0..n).step_by(7).map(move |j| (f, i, j))))
        .find(|&(f, i, j)| b.land_water(f, i, j).is_none() && b.water_at(f, i, j).is_some_and(|w| w.0 > b.first_air(b.col_height(f, i, j)) as f64 + 2.0))
        .expect("some sea");
    let c = Col::new(0, f, i, j);
    assert!(w.ground().generated_other(c).is_empty(), "the sea before: water, no lava");
    let whole = Melt::whole(b.spawn, b.radius, 30.0, 0.0);
    w.set_melt(0, whole.at(FRONT_S, b.radius));
    let g = w.ground();
    let zs = g.gen_floor(c);
    let (lo, hi) = g.generated(c);
    assert!(lo >= hi, "no water in it: {lo}..{hi}");
    assert_eq!(g.generated_other(c), vec![(zs as i64 * U, (sea * U as f64) as i64, 0, lava)], "lava from its floor to the sea's level");
    assert_eq!(crate::liquid::generated_kind(sea - 0.5, (lo, hi), &g.generated_other(c)), Some(lava), "lava, not water");
    let t = g.heat_of(c, sea - 1.0, lava);
    assert!(t > super::volcano::lava().1, "molten: {t} C");
    let under = g.heat_of(c, zs as f64 - 2.0, lava);
    assert!(under < super::volcano::lava().1, "lava let into the floor under it rests at the rock's: {under} C");
    assert!(b.col_plants(f, i, j).iter().all(|p| p.0 < sea.floor() as i32), "open: no crust on it yet");
    let [crust, basalt] = ["glowing crust", "basalt"].map(|n| BLOCKS.id(n));
    for (s, top) in [(COOL_S * 0.55, crust), (COOL_S * 0.85, basalt)] {
        let m = w.bodies[0].melts()[0];
        w.set_melt(0, m.at(s, b.radius));
        let z = sea.floor() as i32;
        // (plates of basalt with glowing cracks between them, then all basalt)
        let sheet = w.bodies[0].col_plants(f, i, j);
        assert!(sheet.iter().any(|p| p.0 == z && (p.1 == top || p.1 == basalt)), "a sheet at {s} s: {sheet:?}");
        assert_eq!(w.ground().generated_other(c), vec![(zs as i64 * U, z as i64 * U, 0, lava)], "molten under it");
    }
    let m = w.bodies[0].melts()[0];
    w.set_melt(0, m.at(COOL_S, b.radius));
    assert!(w.ground().generated_other(c).is_empty(), "no lava left");
    assert_eq!(w.ground().generated(c).1, (old * U as f64) as i64, "the sea is back");
    assert_eq!(w.bodies[0].blaze(), 0.0);
}

/// A melted planet cools from its peaks down: they never go molten, the ground at the lava's edge crusts before the seas
/// do, and `turns_between` never misses a height that turned.
#[test]
fn a_melted_planet_cools_from_its_peaks_down() {
    use crate::world::{Melt, COLD, CRUSTED, MAGMA, STEPS};
    let r = 1000.0;
    let at = |step: u8, rise: f64, w: f64| Melt { stage: step, ..Melt::whole(DVec3::Y, r, 0.0, 0.0) }.stage_on(r, rise, w);
    assert_eq!((at(0, 200.0, 0.0), at(0, 10.0, 0.0), at(0, -20.0, 0.0)), (CRUSTED, MAGMA, MAGMA));
    assert_eq!((at(16, 200.0, 0.0), at(16, 5.0, 0.0), at(16, -20.0, 0.0)), (COLD, CRUSTED, MAGMA));
    assert_eq!(at(STEPS, -20.0, -1.0), COLD);
    for step in 1..=STEPS {
        for rise in (-20..220).map(f64::from) {
            for w in [-1.0, 0.0, 1.0] {
                let turned = at(step, rise, w) != at(step - 1, rise, w);
                assert!(at(step, rise, w) >= at(step - 1, rise, w), "it only cools");
                let m = Melt { stage: step, ..Melt::whole(DVec3::Y, r, 0.0, 0.0) };
                assert!(!turned || m.turns_between(step - 1, rise - 3.0, rise + 3.0), "step {step}, {rise} m");
            }
        }
    }
}

/// Lakes in the caves (`pools`), from `CAVE_LAKES` on: each stands in rock on every side and under it, under a roof, just under
/// the floor round it; no two touch; none in an older world, whose caves are as they were.
#[test]
fn a_caves_lake_stands_in_rock() {
    let t = std::time::Instant::now();
    let w = World::with_grid(1536, 32, 5, Some(MAP.clone()), None, 0.0, CAVE_LAKES);
    let new = t.elapsed();
    let old = World::with_grid(1536, 32, 5, Some(MAP.clone()), None, 0.0, SAME_MATHS);
    println!("built in {new:?} with lakes, {:?} without", t.elapsed() - new);
    let (b, o) = (&w.bodies[0], &old.bodies[0]);
    assert_eq!(o.pool_columns().count(), 0);
    let all: std::collections::BTreeSet<_> = b.pool_columns().collect();
    let kinds: std::collections::BTreeMap<&str, usize> = all.iter().fold(Default::default(), |mut m, &(f, i, j, _, level)| {
        let k = b.caves.iter().find(|c| c.face == f && c.span(i, j).is_some_and(|s| (s.0..s.1).contains(&(level + 1)))).unwrap();
        *m.entry(crate::caves::CAVES.kinds[k.kind as usize].name.as_str()).or_default() += 1;
        m
    });
    println!("{} columns of lake in {kinds:?}", all.len());
    assert!(all.len() > 200, "{}", all.len());
    let mut deepest = 0;
    for &(f, i, j, lo, level) in &all {
        let hollow = |b: &Body, i: i32, j: i32, z: i32| b.generated(f, IVec3::new(i, j, z)) == AIR;
        deepest = deepest.max(level - lo);
        assert_eq!(w.ground().generated_other(Col::new(0, f, i, j)), vec![(lo as i64 * U, level as i64 * U - U / 8, 0, crate::fluids::WATER)]);
        assert!(!hollow(b, i, j, lo - 1) && (lo..level + 2).all(|z| hollow(b, i, j, z)), "({f}, {i}, {j}) {lo}..{level}");
        assert!((lo..level).all(|z| !hollow(o, i, j, z)), "dug in rock");
        for (a, c) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            match b.pool(f, i + a, j + c) {
                Some(p) => assert_eq!(p.1, level, "one water"),
                None => assert!((lo..level).all(|z| !hollow(b, i + a, j + c, z)), "({f}, {i}, {j}) runs out over ({a}, {c})"),
            }
        }
    }
    assert!((2..=4).contains(&deepest), "{deepest}");
    // the chunks hold what the cells say, in a pit's own footprint and beside it
    for &(f, i, j, lo, level) in all.iter().step_by(17) {
        for z in [lo, level - 1] {
            for (a, c) in [(0, 0), (CS, 0), (0, -CS)] {
                let key = Key { body: 0, face: f, level: 0, pos: IVec3::new(i + a, j + c, z).div_euclid(IVec3::splat(CS)) };
                let base = key.pos * CS - 1;
                let gen = generate_raw(b, key, &[]);
                for p in [IVec3::new(i, j, z), IVec3::new(i + 1, j, z), IVec3::new(i, j - 1, z)] {
                    let q = p - base;
                    if q.min_element() >= 0 && q.max_element() < P as i32 {
                        let got = match &gen {
                            Gen::Cells(c) => c[pidx(q.x as usize, q.y as usize, q.z as usize)] != 0,
                            Gen::Solid => true,
                            Gen::Empty => false,
                        };
                        assert_eq!(got, b.generated(f, p) != AIR, "{p} in {key:?}");
                    }
                }
            }
        }
    }
}

/// A lake lies still: stored by a block set beside it, it is what generation gave, moves nothing and goes back to sleep; a
/// hole dug through its bank lets it run out.
#[test]
fn a_caves_lake_lies_still_until_its_bank_is_dug() {
    let mut w = World::with_grid(1536, 32, 5, Some(MAP.clone()), None, 0.0, CAVE_LAKES);
    let all: std::collections::BTreeSet<_> = w.bodies[0].pool_columns().collect();
    let &(f, i, j, _, level) = all.iter().find(|p| p.4 - p.3 >= 2).unwrap();
    let c = Col::new(0, f, i, j);
    assert_eq!((w.water.stored(), w.water.awake()), (0, 0), "nothing kept for it");
    let held = |w: &World| -> i64 { w.water.all().iter().filter(|x| all.iter().any(|p| (p.0, p.1, p.2) == (x.0.face(), x.0.i(), x.0.j()))).flat_map(|x| x.1.iter()).map(|n| n.2).sum() };
    {
        let World { bodies, edits, water, time, .. } = &mut w;
        water.materialize(&Solid::at(bodies, edits, *time), c);
    }
    w.water.wake_col(c);
    let before = held(&w);
    assert!(before > 0);
    for _ in 0..120 {
        second(&mut w);
    }
    let top = w.water.surface_at(&w.ground(), c, level as f64 - 1.5).unwrap();
    println!("{} nodes stored, {} awake, {before} to {} units, surface {:.3} under its banks", w.water.stored(), w.water.awake(), held(&w), level as f64 - top);
    assert!((top - (level as f64 - 0.125)).abs() < 0.01, "{top}");
    assert_eq!(w.water.awake(), 0, "asleep");
    // a trench through the bank and down
    let bank = (1..40).map(|k| i + k).find(|&x| w.bodies[0].pool(f, x, j).is_none()).unwrap();
    for x in bank..bank + 3 {
        for z in level - 4..level {
            let b = Block { body: 0, face: f, pos: IVec3::new(x, j, z) };
            w.set_block(b, AIR);
            w.regap(b);
        }
    }
    for _ in 0..60 {
        second(&mut w);
    }
    let low = w.water.surface_at(&w.ground(), c, level as f64 - 1.5).unwrap_or(0.0);
    assert!(low < top - 0.02, "it ran into the trench: {low} from {top}");
}

/// An impact that cuts the rock over a lake drains the whole of it, not the columns it cut alone; one far off nothing.
#[test]
fn a_crater_over_a_lake_drains_all_of_it() {
    let mut w = World::with_grid(1536, 32, 5, Some(MAP.clone()), None, 0.0, CAVE_LAKES);
    let all: std::collections::BTreeSet<_> = w.bodies[0].pool_columns().collect();
    let b = &w.bodies[0];
    // the middle of one some 6 to 14 m down
    let &(f, i, j, _, level) = all.iter().find(|p| (6..14).contains(&(b.first_air(b.col_height(p.0, p.1, p.2)) - p.4))).unwrap();
    let lake: Vec<Col> = all.iter().filter(|p| p.0 == f && p.4 == level && (p.1 - i).abs() < 24 && (p.2 - j).abs() < 24).map(|p| Col::new(0, p.0, p.1, p.2)).collect();
    let (dir, far) = (b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5), -b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5));
    let wet = |w: &World| lake.iter().filter(|&&c| !w.ground().generated_other(c).is_empty()).count();
    assert_eq!(wet(&w), lake.len());
    w.add_scar(0, Scar { dir: far, radius: 60.0, depth: 20.0, rim: 0.0 });
    assert_eq!(wet(&w), lake.len(), "one round the planet");
    w.add_scar(0, Scar { dir, radius: 60.0, depth: 20.0, rim: 0.0 });
    assert_eq!(wet(&w), 0, "of {}", lake.len());
}

/// The mesh lays each lake's surface once, at its level, marked as a cave's (no wind's waves on it).
#[test]
fn a_caves_lake_is_drawn_at_its_level() {
    let w = World::with_grid(1536, 32, 5, Some(MAP.clone()), None, 0.0, CAVE_LAKES);
    let b = &w.bodies[0];
    let all: std::collections::BTreeSet<_> = b.pool_columns().collect();
    let &(f, i, j, _, level) = all.iter().next().unwrap();
    let key = Key { body: 0, face: f, level: 0, pos: IVec3::new(i, j, level - 1).div_euclid(IVec3::splat(CS)) };
    let mut laid = std::collections::BTreeSet::new();
    for [lo, hi] in cave_quads(b, key, &[], &generate_raw(b, key, &[])) {
        assert_eq!((lo >> 28, hi >> 30), (5, 1), "a cave's");
        let at = (hi & !super::water::CAVE) as i64 + key.pos.z as i64 * CS as i64 * U;
        for (x, y) in (0..=(lo >> 18 & 31)).flat_map(|x| (0..=(lo >> 23 & 31)).map(move |y| (x, y))) {
            let c = (key.pos.x * CS + (lo & 63) as i32 + x as i32, key.pos.y * CS + (lo >> 6 & 63) as i32 + y as i32);
            assert_eq!(Some(at), b.pool(f, c.0, c.1).map(|p| p.1 as i64 * U - U / 8));
            assert!(laid.insert(c), "laid twice: {c:?}");
        }
    }
    let here = all.iter().filter(|p| p.0 == f && Key { body: 0, face: f, level: 0, pos: IVec3::new(p.1, p.2, p.4 - 1).div_euclid(IVec3::splat(CS)) } == key).count();
    assert_eq!(laid.len(), here);
}
