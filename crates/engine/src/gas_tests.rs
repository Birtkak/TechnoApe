use super::*;
use crate::liquid::test_ground::{col, Box3};

/// A 12 x 12 box of ground 4 layers deep, a 2 x 2 pit in its middle down to layer 1, open air over it.
fn pit() -> Box3 {
    let mut g = Box3::new(12, 12, 16);
    g.fill(0..12, 0..12, 0..4, true);
    g.fill(5..7, 5..7, 1..4, false);
    g
}

/// Steps n times, every ledger checked after each.
fn run(gas: &mut Gas, g: &Box3, n: usize) {
    for k in 0..n {
        gas.step(g);
        assert!(gas.closes(), "step {k}: a ledger is off: {:?} {:?} {:?}", (0..NS).map(|s| gas.total(s)).collect::<Vec<_>>(), gas.lent, gas.made);
    }
}

/// The excess of species s in the pit (or out of it) over the air at rest's, kg.
fn excess(gas: &Gas, g: &Box3, s: usize, inside: bool) -> f64 {
    gas.cells().filter(|((c, z), _)| ((5..7).contains(&c.i()) && (5..7).contains(&c.j()) && *z < 4) == inside).map(|((c, z), p)| p.share[s] * p.rho - amb(g, c, z).unwrap().m[s] as f64 / MU_PER_KG as f64).sum()
}

/// CO2 let out at a pit's bottom pools; water vapour, lighter, rises out; every unit and millijoule kept.
#[test]
fn heavy_gas_pools_in_a_pit_and_every_ledger_closes() {
    let g = pit();
    let t = crate::liquid::AMBIENT as f64 + 273.15;
    assert!(!Gas::default().release(&g, col(0, 0), 2, CO2, 1.0, t), "no gas in the ground");
    let mut held = [0.0; 2];
    for (k, s) in [CO2, H2O].into_iter().enumerate() {
        let mut gas = Gas::default();
        assert!(gas.release(&g, col(5, 5), 1, s, 0.5, t));
        run(&mut gas, &g, 1200);
        held[k] = excess(&gas, &g, s, true);
        eprintln!("after 60 s, {} kg of {} of 0.5 in the pit, {} out ({} cells; {} made, {} gone)", held[k], SPECIES[s].name, excess(&gas, &g, s, false), gas.len(), gas.made_cells, gas.gone_cells);
    }
    assert!(held[0] > 0.3, "the CO2 pools: {} kg", held[0]);
    assert!(held[1] < 0.15, "the vapour rises out: {} kg", held[1]);
}

/// A steady 1 kW source on the ground makes a plume that rises.
#[test]
fn a_warm_plume_rises() {
    let mut g = Box3::new(12, 12, 40);
    g.fill(0..12, 0..12, 0..4, true);
    let mut gas = Gas::default();
    for _ in 0..400 {
        assert!(gas.heat(&g, col(6, 6), 4, 1000.0 * DT));
        run(&mut gas, &g, 1);
    }
    let top = gas.cells().filter(|((c, z), p)| p.t - amb(&g, *c, *z).unwrap().t > 1.0).map(|((_, z), _)| z).max().unwrap();
    eprintln!("after 20 s the plume is warm to layer {top} ({} cells)", gas.len());
    assert!(top >= 6, "the warm air rose off layer 4: to {top}");
}

/// Rising air cools with height as resting air does (0.1 K a metre), so a fire's puff is no warmer than the rest; a
/// parcel keeping its heat would feed one fire's stirring until the store filled.
#[test]
fn air_that_cools_with_height_does_not_feed_a_puff_of_warm_air() {
    let mut cells = [0; 2];
    for (n, lapse) in cells.iter_mut().zip([0.0, 0.1]) {
        let mut g = Box3::new(40, 40, 8);
        g.fill(0..40, 0..40, 0..4, true);
        g.lapse = lapse;
        let mut gas = Gas::default();
        for _ in 0..400 {
            assert!(gas.heat(&g, col(20, 20), 4, 3000.0 * DT));
            gas.step(&g);
        }
        for _ in 0..3600 {
            gas.step(&g);
        }
        assert!(gas.closes());
        let over: f64 = gas.cells.iter().map(|c| (temp(&c.m, c.e) - amb(&g, c.p.0, c.p.1).unwrap().t) * heat_cap(&c.m)).sum();
        eprintln!("cooling {lapse} K a metre: {} cells, {over:.0} J over the rest", gas.len());
        assert!(over < 80_000.0, "of 60 kJ given the store holds {over:.0} J over the rest");
        *n = gas.len();
    }
    assert!(cells[1] <= cells[0] * 3 / 2, "{} cells in air as warm at every height, {} where it cools", cells[0], cells[1]);
}

/// Rising costs heat, sinking returns it: in a sealed shaft warmed below, heat plus m g z is what the floor gave. Where
/// air cools faster than g / cp (0.1 K a metre), heat plus cp x lapse x z is what the floor gave.
#[test]
fn rising_air_pays_its_height_in_heat() {
    for lapse in [0.0065, 0.1] {
        pays_its_height(lapse);
    }
}

fn pays_its_height(lapse: f64) {
    let mut g = Box3::new(6, 6, 16);
    g.fill(0..6, 0..6, 0..16, true);
    g.fill(1..5, 1..5, 1..15, false);
    g.lapse = lapse;
    let mut gas = Gas::default();
    let all = || (1..5).flat_map(|x| (1..5).flat_map(move |y| (1..15).map(move |z| (x, y, z))));
    // every cell kept all through, so nothing is lent or given back on the way
    let keep = |gas: &mut Gas| all().for_each(|(x, y, z)| assert!(gas.heat(&g, col(x, y), z, 0.0)));
    let held = |gas: &Gas| -> (f64, f64) { (gas.energy() as f64 / 1000.0, gas.cells.iter().map(|c| (mass(&c.m) * g.g).max(heat_cap(&c.m) * lapse) * c.p.1 as f64).sum()) };
    // (a kilogram of CO2 at the top, to sink through it)
    gas.release(&g, col(3, 3), 14, CO2, 1.0, 288.0);
    keep(&mut gas);
    let (e0, h0) = held(&gas);
    for _ in 0..200 {
        gas.heat(&g, col(1, 1), 1, 100.0);
        keep(&mut gas);
        run(&mut gas, &g, 1);
    }
    let (e, h) = held(&gas);
    assert!((h - h0).abs() > 20.0, "the air moved up or down: {} J", h - h0);
    assert!((e - e0 + h - h0 - 20_000.0).abs() < 1.0, "at {lapse} K/m heat {:.1} J and height {:.1} J of 20,000 given", e - e0, h - h0);
}

/// The day's warming of resting air is the cells' too: 2 K in 20 s, then back, and no cell wakes.
#[test]
fn cells_follow_the_air_at_rest_through_the_day() {
    let mut most = [0; 2];
    for (n, day) in most.iter_mut().zip([0.0, 0.005]) {
        let mut g = Box3::new(12, 12, 8);
        g.fill(0..12, 0..12, 0..4, true);
        let mut gas = Gas::default();
        for k in 0..800 {
            g.air.0 += if k < 400 { day } else { -day };
            assert!(gas.heat(&g, col(6, 6), 4, 100.0 * DT));
            run(&mut gas, &g, 1);
            *n = (*n).max(gas.len());
            assert!(gas.closes(), "step {k}: the ledgers");
        }
    }
    assert!(most[1] <= most[0] + most[0] / 10, "a 100 W plume holds {} cells in still air, {} as the day warms it", most[0], most[1]);
}

/// Warm cave air under cold open air (0.5 K warmer a metre down, as at a mouth) still rises, higher than in air warm at
/// every height. A body without air adds no heat to a climb beyond the world's lapse.
#[test]
fn cave_air_rises_out_into_colder_air() {
    let mut top = [0; 2];
    for (n, lapse) in top.iter_mut().zip([0.0, 0.5]) {
        let mut g = Box3::new(12, 12, 40);
        g.fill(0..12, 0..12, 0..4, true);
        g.lapse = lapse;
        let mut gas = Gas::default();
        for _ in 0..400 {
            assert!(gas.heat(&g, col(6, 6), 4, 1000.0 * DT));
            run(&mut gas, &g, 1);
        }
        assert!(gas.closes());
        *n = gas.cells().filter(|((c, z), p)| p.t - amb(&g, *c, *z).unwrap().t > 1.0).map(|((_, z), _)| z).max().unwrap();
    }
    eprintln!("the plume warm to layer {} in still air, {} out of a cave", top[0], top[1]);
    // (paying the cave's whole 0.5 K a metre it would rise no higher than in still air)
    assert!(top[1] > top[0], "a cave's draught rose to layer {}, still air's to {}", top[1], top[0]);
    let mut m = [0; NS];
    m[0] = 1_000_000;
    assert_eq!(climb(&m, 9.81, 300.0), climb(&m, 9.81, LAPSE_MAX), "a stand-in's 300 K a layer");
}

/// Small disturbances are kept while their source holds them, then given back, every unit and millijoule.
#[test]
fn the_store_gives_back_what_is_at_rest() {
    let mut g = Box3::new(12, 12, 40);
    g.fill(0..12, 0..12, 0..4, true);
    let mut gas = Gas::default();
    let t = crate::liquid::AMBIENT as f64 + 273.15;
    assert!(gas.heat(&g, col(6, 6), 4, 200.0) && gas.release(&g, col(6, 6), 4, CO2, 1e-5, t));
    run(&mut gas, &g, HOLD as usize - 1);
    assert!(!gas.is_empty(), "its source holds it a second");
    run(&mut gas, &g, 40);
    assert!(gas.is_empty(), "{} cells left", gas.len());
    assert_eq!((gas.lent_e, gas.lent[CO2]), (-gas.made_e, -gas.made[CO2]), "what was made is all given back to the air at rest");
    let steps = gas.steps;
    gas.step(&g);
    assert_eq!(gas.steps, steps, "an empty store does not step");
}

/// A block placed in gas returns its gas to the air and shuts the faces beside it; dug, they open.
#[test]
fn gas_follows_a_block_placed_and_dug() {
    let mut g = pit();
    let t = crate::liquid::AMBIENT as f64 + 273.15;
    let mut gas = Gas::default();
    gas.release(&g, col(5, 5), 1, CO2, 0.5, t);
    run(&mut gas, &g, 100);
    // a lid over the pit: the CO2 under it can no longer leave
    g.fill(5..7, 5..7, 3..4, true);
    for (x, y) in [(5, 5), (5, 6), (6, 5), (6, 6)] {
        gas.edited(&g, col(x, y), 3);
    }
    assert!(gas.probe(col(5, 5), 3).is_none() && gas.closes(), "the lid's places hold no gas");
    run(&mut gas, &g, 400);
    let under = excess(&gas, &g, CO2, true);
    let out = gas.cells().filter(|((c, z), _)| !((5..7).contains(&c.i()) && (5..7).contains(&c.j()) && *z < 4)).count();
    assert!(gas.cells().all(|((c, z), _)| !((5..7).contains(&c.i()) && (5..7).contains(&c.j()) && z == 3)), "no cell in the lid");
    eprintln!("under the lid {under:.3} kg; {out} cells outside");
    // dug: its faces open again
    g.fill(5..7, 5..7, 3..4, false);
    for (x, y) in [(5, 5), (5, 6), (6, 5), (6, 6)] {
        gas.edited(&g, col(x, y), 3);
    }
    run(&mut gas, &g, 100);
    assert!(gas.probe(col(5, 5), 2).map_or(false, |p| p.share[CO2] > 0.001) || gas.cells().any(|((_, z), _)| z == 3), "the opened lid is open air again");
}

/// Hot plate facing up, McAdams' Nu = 0.15 Ra^(1/3): lava 1100 C under 15 C air (film 830 K, k 0.059, nu 8.8e-5, alpha
/// 1.38e-4 m2/s), Terra's 19.62 m/s2: Ra 2.1e9, cube root 1280, h = 11.3 W/(m2 K), 12 kW/m2; Earth's pull 2^(1/3) less.
/// 4 x 4 m pool.
#[test]
fn lava_warms_the_air_over_it_into_a_plume() {
    let h = h_free(1100.0 + 273.15, 15.0 + 273.15, 19.62);
    assert!((10.8..11.9).contains(&h), "h {h}");
    assert!((h_free(1373.15, 288.15, 9.81) - h / 2f64.cbrt()).abs() < 0.01);
    assert_eq!(h_free(288.15, 300.0, 19.62), 0.0, "a surface cooler than its air warms none");
    let mut g = Box3::new(16, 16, 40);
    g.fill(0..16, 0..16, 0..4, true);
    let mut gas = Gas::default();
    let mut watts = 0.0;
    for _ in 0..400 {
        watts = 0.0;
        for (x, y) in (6..10).flat_map(|x| (6..10).map(move |y| (x, y))) {
            watts += gas.hot_surface(&g, col(x, y), 4, 1100.0);
        }
        run(&mut gas, &g, 1);
    }
    let warm = gas.warm(0.5);
    let top = warm.iter().filter(|&&(_, dt)| dt > 5.0).map(|&((_, z), _)| z).max().unwrap();
    let over = gas.probe(col(8, 8), 4).unwrap().t - amb(&g, col(8, 8), 4).unwrap().t;
    eprintln!("16 m2 of lava: {:.0} kW into the air, the cell over it {over:.0} K warmer, 5 K warmer up to layer {top}; {} cells", watts / 1e3, gas.len());
    assert!((150e3..220e3).contains(&watts), "about 12 kW a square metre at first, less as the air warms: {watts} W");
    assert!(over > 15.0 && top >= 9, "a plume: {over} K over the lava, to layer {top}");
    gas.retain(|(c, z)| c.i() < 8 && z < 8);
    assert!(gas.cells().all(|((c, z), _)| c.i() < 8 && z < 8) && gas.closes(), "only what is kept, given back whole");
}

/// The optimised step (resting air and shares once a step, kept while its key holds) gives the reference's numbers
/// exactly: a lava plume of some thousand cells, 300 steps both ways, key changed once.
#[test]
fn the_kept_air_and_the_cheaper_transport_give_the_reference_numbers() {
    let mut g = Box3::new(16, 16, 40);
    g.fill(0..16, 0..16, 0..4, true);
    let body = col(0, 0).body();
    let (mut a, mut b, mut c) = (Gas::default(), Gas::default(), Gas::default());
    for k in 0..300u64 {
        if k == 150 {
            // a weather landing: the air at rest 3 K warmer
            g.air.0 += 3.0;
        }
        // (the key given before the tick's sources, as the server does)
        c.key(Some((body, k / 150)));
        for gas in [&mut a, &mut b, &mut c] {
            for (x, y) in (6..10).flat_map(|x| (6..10).map(move |y| (x, y))) {
                gas.hot_surface(&g, col(x, y), 4, 1100.0);
            }
            if k == 150 {
                // and in that tick sources make cells where the plume was some steps ago and is not now
                for (x, y, z) in (0..16).flat_map(|x| (0..16).flat_map(move |y| (4..30).map(move |z| (x, y, z)))) {
                    gas.release(&g, col(x, y), z, CO2, 1e-6, 300.0);
                }
            }
        }
        a.step_ref(&g);
        b.step(&g);
        c.step_keyed(&g, Some((body, k / 150)));
    }
    assert!(a.len() > 1000, "a plume: {} cells", a.len());
    for o in [&b, &c] {
        assert_eq!((a.len(), a.lent, a.lent_e, a.made, a.made_e), (o.len(), o.lent, o.lent_e, o.made, o.made_e));
        for (x, y) in a.cells.iter().zip(&o.cells) {
            assert_eq!((x.p, x.m, x.e, x.v.map(f64::to_bits), x.nb), (y.p, y.m, y.e, y.v.map(f64::to_bits), y.nb));
        }
    }
}

/// Full stores step as the reference (`rest`): a lava plume at a cap of 400 cells, 300 steps both ways.
#[test]
fn a_full_store_gives_the_reference_numbers() {
    let mut g = Box3::new(16, 16, 40);
    g.fill(0..16, 0..16, 0..4, true);
    let (mut a, mut b) = (Gas::default(), Gas::default());
    (a.most, b.most) = (400, 400);
    let mut full = 0;
    for _ in 0..300 {
        for gas in [&mut a, &mut b] {
            for (x, y) in (6..10).flat_map(|x| (6..10).map(move |y| (x, y))) {
                gas.hot_surface(&g, col(x, y), 4, 1100.0);
            }
        }
        a.step_ref(&g);
        b.step(&g);
        full += (a.len() == 400) as usize;
        assert_eq!((a.len(), a.lent, a.lent_e, a.made_cells, a.gone_cells), (b.len(), b.lent, b.lent_e, b.made_cells, b.gone_cells));
        for (x, y) in a.cells.iter().zip(&b.cells) {
            assert_eq!((x.p, x.m, x.e, x.v.map(f64::to_bits), x.nb), (y.p, y.m, y.e, y.v.map(f64::to_bits), y.nb));
        }
    }
    assert!(full > 100 && a.gone_cells > 0, "full {full} steps, {} cells dissolved", a.gone_cells);
}

/// The cost of a step of a store at its cap over a big lava field (the 70 s /meteor run's: 1600 hot surfaces, 20,000
/// cells, docs/perf-debt.md "A scar's strike and its heat"), keyed as the server steps it.
/// cargo test -p engine --profile play --lib a_full_stores_cost -- --ignored --nocapture
#[test]
#[ignore]
fn a_full_stores_cost() {
    let mut g = Box3::new(64, 64, 48);
    g.fill(0..64, 0..64, 0..4, true);
    let body = col(0, 0).body();
    let (mut gas, mut ms) = (Gas::default(), 0.0);
    for k in 0..900 {
        for (x, y) in (12..52).flat_map(|x| (12..52).map(move |y| (x, y))) {
            gas.hot_surface(&g, col(x, y), 4, 1100.0);
        }
        let t = std::time::Instant::now();
        gas.step_keyed(&g, Some((body, 0)));
        ms += t.elapsed().as_secs_f64() * 1e3;
        if k % 100 == 99 {
            println!("{{\"steps\":{k},\"cells\":{},\"step_ms_mean\":{:.2}}}", gas.len(), ms / 100.0);
            ms = 0.0;
        }
    }
}

/// ADR 0332: a meteorite's steam into a few cells: the store stays finite and every ledger closes.
#[test]
fn tonnes_of_steam_at_once_spread_and_every_ledger_closes() {
    let mut g = Box3::new(24, 24, 24);
    g.fill(0..24, 0..24, 0..4, true);
    let mut gas = Gas::default();
    assert!(gas.release(&g, col(12, 12), 4, H2O, 2000.0, 373.15));
    run(&mut gas, &g, 400);
    assert!(gas.cells().all(|(_, p)| p.t.is_finite() && p.rho.is_finite() && p.t > 0.0), "a cell went bad");
    eprintln!("after 20 s: {} cells", gas.len());
    assert!(gas.len() > 100, "it spread: {} cells", gas.len());
}

/// ADR 0335: an ape breathes its cell's own air; CO2 let in raises its share and pressure. No cell, no air.
#[test]
fn a_cell_is_breathed_as_it_holds() {
    let g = pit();
    let t = crate::liquid::AMBIENT as f64 + 273.15;
    let mut gas = Gas::default();
    assert!(gas.breath_at(col(5, 5), 1).is_none());
    let rest = amb(&g, col(5, 5), 1).unwrap();
    assert!(gas.release(&g, col(5, 5), 1, CO2, 0.2, t) && gas.release(&g, col(5, 5), 1, SMOKE, 0.004, t));
    let (pa, mix, smoke) = gas.breath_at(col(5, 5), 1).unwrap();
    assert!((pa - rest.p).abs() / rest.p < 0.15 && pa > rest.p, "{pa} over {}", rest.p);
    assert!(mix[CO2] > 0.08 && mix[O2] < 0.2095, "{mix:?}");
    assert!((smoke - 0.004).abs() < 1e-6, "{smoke}");
}

/// Hot CO2 (600 K) climbs out of a pit in half a minute (0.11 kg of 0.5); let out cool, it pools: none.
#[test]
fn hot_co2_rises_out_of_a_pit_where_cool_co2_pools() {
    let g = pit();
    let t = crate::liquid::AMBIENT as f64 + 273.15;
    let mut out = [0.0; 2];
    for (k, temp) in [t, 600.0].into_iter().enumerate() {
        let mut gas = Gas::default();
        assert!(gas.release(&g, col(5, 5), 1, CO2, 0.5, temp));
        run(&mut gas, &g, 600);
        out[k] = excess(&gas, &g, CO2, false);
    }
    eprintln!("after 30 s, kg of CO2 out of the pit: let out cool {}, hot {}", out[0], out[1]);
    assert!(out[0] < 0.01 && out[1] > 0.08, "{out:?}");
}

/// The 3D gas overlay (ADR 0337): each cell's excess over resting air per species, and the resting air's kg.
#[test]
fn excess_gives_each_cells_excess_over_its_rest() {
    let g = pit();
    let t = crate::liquid::AMBIENT as f64 + 273.15;
    let mut gas = Gas::default();
    gas.release(&g, col(5, 5), 1, CO2, 0.5, t + 40.0);
    let off = gas.excess();
    assert_eq!(off.len(), 1);
    let ((c, z), d, rest, pa) = off[0];
    assert_eq!((c, z), (col(5, 5), 1));
    assert!((d[CO2] - 0.5).abs() < 1e-4 && d[N2].abs() < 1e-6 && rest > 1.0 && rest < 1.4, "{d:?} {rest}");
    let held = gas.breath_at(c, z).unwrap().0;
    assert!(pa > 1.1e5 && (pa as f64 - held).abs() < 1.0, "the pressure an ape there breathes at: {pa} Pa, not {held}");
    run(&mut gas, &g, 200);
    let co2: f64 = gas.excess().iter().map(|o| o.1[CO2] as f64).sum();
    // (cells at the store's edge trade with the air at rest, and settled ones dissolve into it: some is given back)
    assert!(co2 > 0.1 && co2 < 0.5 + 1e-3, "the excess is at most what was let out: {co2}");
}

/// Overlay (ADR 0337): the species most over its threshold; nearly empty is vacuum; short of rest, nothing.
#[test]
fn seen_picks_the_species_most_over_or_vacuum() {
    let mut m = [0.0f32; NS];
    m[O2] = -0.05;
    assert_eq!(seen(&m, 1.2), None, "oxygen short alone is not shown");
    m[CO2] = 0.01;
    m[N2] = 0.02;
    assert_eq!(seen(&m, 1.2).map(|w| w.0), Some(CO2), "5 times CO2's threshold over twice N2's");
    m[AR] = 0.01;
    assert_eq!(seen(&m, 1.2).map(|w| w.0), Some(AR));
    let mut empty = [0.0f32; NS];
    empty[N2] = -1.0;
    empty[O2] = -0.15;
    assert_eq!(seen(&empty, 1.2).map(|w| w.0), Some(VACUUM), "under a tenth of its air");
}

/// A growing store asks each column's air runs once a step, not once per cell made (bugs/2026-12-09_19-45-46: 0.3 ms a
/// column; 2,600 cells a step held the tick 5 s): a lava plume growing over 200 steps.
#[test]
fn a_growing_plume_asks_each_column_once_a_step() {
    let mut g = Box3::new(16, 16, 40);
    g.fill(0..16, 0..16, 0..4, true);
    let mut gas = Gas::default();
    let mut asked = 0;
    for _ in 0..200 {
        for (x, y) in (6..10).flat_map(|x| (6..10).map(move |y| (x, y))) {
            gas.hot_surface(&g, col(x, y), 4, 1100.0);
        }
        let n = g.gaps_asked.get();
        gas.step(&g);
        asked += g.gaps_asked.get() - n;
    }
    let made = gas.made_cells as usize;
    eprintln!("{made} cells made, {asked} column runs asked in the steps");
    assert!(made > 1000, "a plume: {made} cells made");
    // (each made cell asked its own column three times and its four neighbours once: 7 a cell)
    assert!(asked <= 2 * made, "{asked} column runs asked for {made} cells made");
}

/// Releases in a batch ask each column's air once: 40 releases over a 4 x 4 patch, each into its own cell.
#[test]
fn a_batch_of_releases_asks_each_column_once() {
    let mut g = Box3::new(12, 12, 16);
    g.fill(0..12, 0..12, 0..4, true);
    let t = crate::liquid::AMBIENT as f64 + 273.15;
    let mut gas = Gas::default();
    let mut runs = Runs::default();
    for k in 0..40 {
        assert!(gas.release_in(&g, col(4 + k % 4, 4 + (k / 4) % 4), 4 + k / 16, H2O, 0.01, t, &mut runs));
    }
    // (the patch and the ring round it: 6 x 6 less the corners)
    assert!(g.gaps_asked.get() <= 32, "{} column runs asked for 40 releases", g.gaps_asked.get());
}

/// Fire of `kw` on column (x, y) at layer z, one step: heat into air; oxygen to CO2, smoke (`breathe_out`).
fn burn(gas: &mut Gas, g: &Box3, (x, y, z): (i32, i32, i32), kw: f64) {
    gas.hot_surface(g, col(x, y), z, 800.0);
    let took = gas.take_o2(g, col(x, y), z, kw * 1e3 / 13.1e6 * DT);
    let t = amb(g, col(x, y), z).unwrap().t;
    gas.release(g, col(x, y), z, CO2, took / SPECIES[O2].molar * SPECIES[CO2].molar, t);
    gas.release(g, col(x, y), z, SMOKE, took * 0.05 / 1.332, t);
}

/// Steps with the wind at `w` m/s everywhere, every ledger checked; the ms the steps took.
fn run_wind(gas: &mut Gas, g: &Box3, n: usize, w: f64) -> f64 {
    let t = std::time::Instant::now();
    for k in 0..n {
        gas.step_within(g, None, &|_| true, &|_| w);
        assert!(gas.closes(), "step {k}: a ledger is off");
    }
    t.elapsed().as_secs_f64() * 1e3
}

/// A 50 kW fire on open ground burns 30 s. At 3 m/s its smoke and CO2 are carried off, cells at rest within 70 s; in
/// still air some linger; in a shut stone room its CO2 stays for minutes.
#[test]
fn the_wind_carries_a_fires_remnant_away_but_not_out_of_a_shut_room() {
    let open_fire = |w: f64| {
        let mut g = Box3::new(40, 40, 24);
        g.fill(0..40, 0..40, 0..4, true);
        let mut gas = Gas::default();
        // (the cells and those the overlay shows over the fire's last 10 s, a mean: a plume flickers)
        let (mut burning, mut smoky) = (0, 0);
        for k in 0..600 {
            burn(&mut gas, &g, (20, 20, 4), 50.0);
            run_wind(&mut gas, &g, 1, w);
            if k >= 400 {
                burning += gas.len();
                smoky += gas.excess().iter().filter(|e| seen(&e.1, e.2).is_some()).count();
            }
        }
        (burning, smoky) = (burning / 200, smoky / 200);
        let mut left = Vec::new();
        let mut ms = 0.0;
        for _ in 0..12 {
            ms += run_wind(&mut gas, &g, 200, w);
            left.push(gas.len());
        }
        eprintln!("wind {w} m/s: {burning} cells ({smoky} seen) as it burns; every 10 s after: {left:?}; {:.3} ms a step", ms / 2400.0);
        (burning, smoky, left)
    };
    let (still_burning, still_smoky, still) = open_fire(0.0);
    let (burning, smoky, windy) = open_fire(3.0);
    assert!(smoky * 4 > still_smoky * 3, "the plume still shows over the fire in a breeze: {smoky} cells seen, {still_smoky} in still air");
    assert!(burning < still_burning, "the breeze takes the plume's thin edge: {burning} cells, {still_burning} in still air");
    assert!(windy[6] == 0, "70 s after the fire in a 3 m/s wind the store is empty: {windy:?}");
    assert!(still[11] > 50, "still air keeps more for minutes: {still:?}");

    // a stone room 6 x 6 x 4 with its roof, the fire inside, a gale over it
    let mut g = Box3::new(16, 16, 16);
    g.fill(0..16, 0..16, 0..4, true);
    g.fill(4..12, 4..12, 4..9, true);
    g.fill(5..11, 5..11, 4..8, false);
    let mut gas = Gas::default();
    let rest = |gas: &Gas| gas.excess().iter().filter(|e| (4..8).contains(&e.0 .1)).map(|e| e.1[CO2] as f64).sum::<f64>();
    for _ in 0..600 {
        burn(&mut gas, &g, (8, 8, 4), 50.0);
        run_wind(&mut gas, &g, 1, 10.0);
    }
    let made = rest(&gas);
    run_wind(&mut gas, &g, 2400, 10.0);
    let kept = rest(&gas);
    eprintln!("the room: {made:.4} kg of CO2 over the rest after the fire, {kept:.4} two minutes on");
    assert!(made > 0.0 && kept > 0.95 * made, "a shut room keeps its CO2 in a gale: {kept} of {made} kg");
}

/// [draft] Vent fan: half a cell's smoke over rest goes to the next cell, with its heat; no cell, no move.
#[test]
fn a_blow_moves_a_share_of_what_is_over_the_rest_and_the_ledgers_close() {
    let g = pit();
    let mut gas = Gas::default();
    let (a, b) = ((col(3, 3), 6), (col(4, 3), 6));
    assert!(!gas.blow(&g, a, b, 0.5), "no cell: nothing");
    assert!(gas.release(&g, a.0, a.1, SMOKE, 0.04, 400.0));
    let rest = amb(&g, a.0, a.1).unwrap();
    let over = |gas: &Gas, p: Pos| gas.cells.iter().find(|c| c.p == p).map_or(0, |c| c.m[SMOKE] - rest.m[SMOKE]);
    let before = over(&gas, a);
    assert!(gas.blow(&g, a, b, 0.5) && gas.closes());
    assert!((over(&gas, a) - before / 2).abs() <= 1 && (over(&gas, b) - before / 2).abs() <= 1, "{} {} of {before}", over(&gas, a), over(&gas, b));
    assert!(gas.probe(b.0, b.1).unwrap().t > rest.t, "its heat went with it");
}

/// A fan with a fire's thin hot air behind it draws the air it lacks from its front at the front's own heat. (Reckoned at
/// the fire's, one blow took more heat than the front cell held: under 0 K, and the next step's `clamp` stopped the server.)
#[test]
fn a_blow_from_thin_hot_air_leaves_the_front_its_heat() {
    let g = pit();
    let mut gas = Gas::default();
    let (a, b) = ((col(3, 3), 6), (col(4, 3), 6));
    let (i, j) = (gas.activate(&g, a).unwrap() as usize, gas.activate(&g, b).unwrap() as usize);
    let rest = amb(&g, a.0, a.1).unwrap();
    // the rest's pressure at 2,000 K, booked as made
    let m = rest.m.map(|u| (u as f64 * rest.t / 2000.0) as i64);
    let e = (heat_cap(&m) * 2000.0 * 1000.0) as i64;
    for s in 0..NS {
        gas.made[s] += m[s] - gas.cells[i].m[s];
    }
    gas.made_e += e - gas.cells[i].e;
    (gas.cells[i].m, gas.cells[i].e) = (m, e);
    assert!(gas.closes() && gas.blow(&g, a, b, 0.5) && gas.closes());
    let t = temp(&gas.cells[j].m, gas.cells[j].e);
    assert!(t >= rest.t - 1.0, "the front at {t} K");
}

/// Venus's air at its datum: 92 bar of CO2 at 464 C.
fn venus(g: &mut Box3) {
    g.gases = Some(crate::bodies::Gases::of_kg(9.2e6, [0.035 * 0.028_014, 0.0, 0.0, 0.965 * 0.044_01]));
    (g.air, g.g) = ((464.0, 9.2e6), 17.0);
}

/// What the near air costs a step on Venus next to Terra, by what sets it going: 16 lava cells, a 3 kW source, and an 8 x 8 x 4 room
/// of Terra's air (1 bar, 20 C) whose wall is opened. A row each half minute: the cells, those off their rest, ms a step.
/// cargo test -p engine --profile play --lib venus_air_cost -- --ignored --nocapture
#[test]
#[ignore]
fn venus_air_cost() {
    // (WHAT= one of them; WIND= m/s over all of it; FINE= the cells the fine tolerances reach, 1000000 for the store without that rule)
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<f64>().ok());
    let wind = env("WIND").unwrap_or(0.0);
    for what in ["lava", "lake", "3 kW", "breach"].into_iter().filter(|w| std::env::var("WHAT").map_or(true, |v| v == *w)) {
        for v in [false, true] {
            let mut g = Box3::new(64, 64, 48);
            g.fill(0..64, 0..64, 0..4, true);
            if v {
                venus(&mut g);
            }
            let mut gas = Gas { fine: env("FINE").unwrap_or(0.0) as usize, ..Gas::default() };
            if what == "breach" {
                g.fill(27..37, 27..37, 4..9, true);
                g.fill(28..36, 28..36, 4..8, false);
                for (x, y, z) in (28..36).flat_map(|x| (28..36).flat_map(move |y| (4..8).map(move |z| (x, y, z)))) {
                    fill_cell(&mut gas, &g, (col(x, y), z), 1.0e5, 293.0);
                }
                // (a door's opening)
                g.fill(27..28, 31..32, 4..6, false);
                gas.edited_all(&g, &[(col(27, 31), 4), (col(27, 31), 5)]);
            }
            let (mut ms, mut worst) = (0.0f64, 0.0f64);
            for k in 1..=2400 {
                match what {
                    "lava" | "lake" => (if what == "lava" { 30..34 } else { 22..42 }).flat_map(|x| (if what == "lava" { 30..34 } else { 22..42 }).map(move |y| (x, y))).for_each(|(x, y)| {
                        gas.hot_surface(&g, col(x, y), 4, 1100.0);
                    }),
                    "3 kW" => assert!(gas.heat(&g, col(32, 32), 4, 3000.0 * DT)),
                    _ => {}
                }
                let t = std::time::Instant::now();
                gas.step_within(&g, Some((0, 0)), &|_| true, &|_| wind);
                let t = t.elapsed().as_secs_f64() * 1e3;
                (ms, worst) = (ms + t, worst.max(t));
                if k % 600 == 0 {
                    let off = (0..gas.len()).filter(|&i| gas.off(i, gas.amb_of(&gas.cells[i].p).unwrap(), 1.0)).count();
                    println!("{what:7} {:5} {:3} s: {:6} cells {:6} off, step {:.2} ms mean {:.2} worst, closes {}", if v { "Venus" } else { "Terra" }, k / 20, gas.len(), off, ms / 600.0, worst, gas.closes());
                    if let Some(p) = gas.probe(col(32, 32), 5) {
                        let at = |x: i32, z: i32| gas.probe(col(x, 32), z).map_or(f64::NAN, |p| p.t - 273.15);
                        println!("          in the middle {:.0} C, {:.0} kPa, {:.2} kg/m3; 6 and 16 m up {:.1} and {:.1} C, 1 and 3 m beside a pool {:.1} and {:.1}", p.t - 273.15, p.p / 1e3, p.rho, at(32, 10), at(32, 20), at(34, 5), at(36, 5));
                    }
                    (ms, worst) = (0.0, 0.0);
                }
            }
        }
    }
}

/// Makes the open place p a cell holding Terra's mix at `pa` and `t` K, booked as made.
fn fill_cell(gas: &mut Gas, g: &Box3, p: Pos, pa: f64, t: f64) {
    let i = gas.activate(g, p).expect("an open place") as usize;
    let terra = crate::bodies::BODIES[0].gases.unwrap();
    let rho = pa * terra.molar / (R * t);
    let mut m = [0i64; NS];
    for s in 0..4 {
        m[s] = (terra.mix[s] * SPECIES[s].molar / terra.molar * rho * MU_PER_KG as f64) as i64;
    }
    let e = (heat_cap(&m) * t * 1000.0) as i64;
    let c = &mut gas.cells[i];
    for s in 0..NS {
        gas.made[s] += m[s] - c.m[s];
    }
    gas.made_e += e - c.e;
    (c.m, c.e) = (m, e);
}

/// A shut 1 bar room opened to Venus's 92 bar fills with it, hot, and the disturbed air comes to rest near it. (With `over`
/// scaled by the thin cell's own mass it ran empty, to -271 C, and the store grew to its cap; with Terra's absolute
/// tolerances the dense air never came to rest.)
#[test]
fn a_breached_room_on_venus_fills() {
    let mut g = Box3::new(48, 48, 32);
    g.fill(0..48, 0..48, 0..4, true);
    g.fill(20..28, 20..28, 4..8, true);
    g.fill(21..27, 21..27, 4..7, false);
    venus(&mut g);
    let mut gas = Gas::default();
    for (x, y, z) in (21..27).flat_map(|x| (21..27).flat_map(move |y| (4..7).map(move |z| (x, y, z)))) {
        fill_cell(&mut gas, &g, (col(x, y), z), 1.0e5, 293.0);
    }
    g.fill(20..21, 23..24, 4..6, false);
    gas.edited_all(&g, &[(col(20, 23), 4), (col(20, 23), 5)]);
    for _ in 0..1200 {
        gas.step_keyed(&g, Some((0, 0)));
    }
    let p = gas.probe(col(24, 24), 5).unwrap();
    assert!(gas.closes());
    assert!(p.p > 8.5e6 && p.t > 650.0, "a minute on the room holds {:.0} kPa at {:.0} C", p.p / 1e3, p.t - 273.15);
    assert!(gas.len() < 1_000, "a minute on {} cells are still off their rest", gas.len());
}

/// A plume over hot ground keeps far fewer cells once the store passes `FINE_CELLS` (here 150), and the air near the ground is
/// what the store without that rule has; the ledgers close, and the cells go when the heat does. (Without it 16 cells of lava
/// filled the store: 20,000 cells, 13 ms a step.)
#[test]
fn a_full_store_lets_the_faint_top_of_a_plume_go() {
    let run = |fine: usize| {
        let mut g = Box3::new(24, 24, 40);
        g.fill(0..24, 0..24, 0..4, true);
        let mut gas = Gas { fine, ..Gas::default() };
        let mut near = 0.0;
        for k in 0..900 {
            for (x, y) in [(11, 11), (11, 12), (12, 11), (12, 12)] {
                gas.hot_surface(&g, col(x, y), 4, 1100.0);
            }
            gas.step_keyed(&g, Some((0, 0)));
            if k >= 600 {
                near += (gas.probe(col(11, 11), 4).unwrap().t + gas.probe(col(12, 12), 6).unwrap().t) / 600.0 - 273.15 / 300.0;
            }
        }
        assert!(gas.closes(), "the ledgers");
        let most = gas.len();
        for _ in 0..2000 {
            gas.step_within(&g, Some((0, 0)), &|_| true, &|_| 3.0);
        }
        (most, near, gas.len())
    };
    let ((all, was, _), (few, now, left)) = (run(usize::MAX), run(150));
    println!("{all} cells, {was:.1} C near the ground; {few} cells, {now:.1} C, {left} left");
    assert!(few * 2 < all, "{few} of {all}");
    assert!((now - was).abs() < 1.5, "{now} against {was}");
    assert!(left < few / 10, "{left} left with the heat gone");
}
