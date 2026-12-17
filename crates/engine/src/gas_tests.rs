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

/// Carbon dioxide let out at the bottom of a pit is heavier than the air: it pools there, where water vapour, lighter,
/// rises out; and every unit and millijoule is kept through every step.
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

/// Air that rises cools as the air at rest does with height, so a puff of a fire's warm air is no warmer against it for
/// having risen: three minutes after the fire the store's heat over the rest's is about what the fire gave, and it
/// holds about the cells it does where the air is as warm at every height. The game's air cools 0.1 K a metre: while a
/// parcel kept its heat as it rose, one fire's stirring fed itself until the store was full, and after the fire was out.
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

/// The work of rising comes out of the air's heat and back as it sinks: in a sealed shaft stirred by a warm floor the
/// heat and the height (m g z) together are what they were and what the floor gave.
/// In air that cools faster than g / cp (the game's 0.1 K a metre) the cost is the air's cooling instead: heat plus
/// cp x lapse x z is what it was and what the floor gave.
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

/// The day's warming of the resting air is the cells' too: a cell keeps what it is off the air at rest by as that moves
/// (here 2 K in 20 s, then back), so the day wakes nothing; every ledger closes.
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

/// A cave's warm air under the cold open air (the air at rest 0.5 K warmer a metre down, as at a cave's mouth) still
/// rises as a draught: a warm plume there climbs higher than in air as warm at every height. And a body without
/// air, whose stand-ins can differ by hundreds of K a layer, makes no more heat a climb than the world's lapse does.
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

/// The store holds nothing where nothing happens: a disturbance inside the rest's tolerance is kept while its source
/// holds it, then given back, every unit and millijoule.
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

/// A block placed into gas gives what that place held back to the air at rest and shuts the faces beside it; dug
/// again, they open: the gas follows the world's edits, every ledger closing.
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

/// Free convection off a hot plate facing up, by hand (McAdams' turbulent Nu = 0.15 Ra^(1/3), the air's properties
/// at the film's heat): lava at 1100 C under air at 15 C, film 830 K, k 0.059 W/(m K), nu 8.8e-5 m2/s, alpha 1.38e-4
/// m2/s, under Terra's 19.62 m/s2: g beta dT / (nu alpha) = 2.1e9, its cube root 1280, h = 0.15 x 0.059 x 1280 =
/// 11.3 W/(m2 K), 12 kW a square metre; under Earth's pull 2^(1/3) less. A pool of lava 4 x 4 m warms the air over it
/// into a plume, every ledger closing; the store keeps only the cells it is told to.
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

/// The step as optimised (each cell's air at rest and shares once a step, the air at rest kept while its key holds)
/// gives the reference step's numbers to the unit and the millijoule: a lava plume of some thousand cells stepped
/// 300 times both ways, the air at rest and the key changed once on the way.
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

/// A full store steps as the reference does too (`rest` tries no growth while it is full): a lava plume against a cap
/// of 400 cells, stepped 300 times both ways, cells dissolving and growing again at the cap.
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

/// ADR 0332: a meteorite into a lake lets tonnes of steam into a few cells at once: the store stays finite and every
/// ledger closes while it spreads.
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

/// ADR 0335: what an ape breathes in a cell is the cell's own: CO2 let into it raises its share and its pressure, smoke
/// its smoke; a place with no cell has none to read.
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

/// Heat beats weight: carbon dioxide let out hot (600 K, thinner than the air at rest though heavier by the mole)
/// climbs out of the pit in half a minute (about 0.11 kg of 0.5), where the same let out cool pools (none).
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

/// What the 3D gas overlay is sent (ADR 0337): each cell's excess over the air at rest there per species, and the
/// air at rest's kg.
#[test]
fn excess_gives_each_cells_excess_over_its_rest() {
    let g = pit();
    let t = crate::liquid::AMBIENT as f64 + 273.15;
    let mut gas = Gas::default();
    gas.release(&g, col(5, 5), 1, CO2, 0.5, t + 40.0);
    let off = gas.excess();
    assert_eq!(off.len(), 1);
    let ((c, z), d, rest) = off[0];
    assert_eq!((c, z), (col(5, 5), 1));
    assert!((d[CO2] - 0.5).abs() < 1e-4 && d[N2].abs() < 1e-6 && rest > 1.0 && rest < 1.4, "{d:?} {rest}");
    run(&mut gas, &g, 200);
    let co2: f64 = gas.excess().iter().map(|o| o.1[CO2] as f64).sum();
    // (cells at the store's edge trade with the air at rest, and settled ones dissolve into it: some is given back)
    assert!(co2 > 0.1 && co2 < 0.5 + 1e-3, "the excess is at most what was let out: {co2}");
}

/// The overlay's rule (ADR 0337): the species most over its threshold; a cell nearly empty is vacuum; a species
/// short of its rest, alone, shows nothing.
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

/// A growing store asks each column's air runs once a step, not seven times a cell it makes (bugs/2026-12-09_19-45-46:
/// on a melted world's scarred columns a column's runs were some 0.3 ms, and a plume growing 2,600 cells a step held
/// the tick 5 s): a lava plume growing over 200 steps.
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

/// A batch of releases (a second's steam off a melted world) asks each column's air runs once: 40 releases over a
/// 4 x 4 patch, each into its own cell.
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

/// A fire of `kw` on the ground of column (x, y) at layer z for one step: its flame's heat into the air over it, the
/// oxygen it breathes taken and given back as CO2 and smoke (the server's `breathe_out`).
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

/// A 50 kW fire on open ground burns 30 s and goes out. In a 3 m/s wind its smoke and CO2 are carried off with the
/// open air: its cells are back at rest and given back within 70 s, while it burnt its plume showed about as in still air. In still air some linger longer, and in a shut
/// stone room the wind takes nothing: its CO2 stays for minutes. Every ledger closes.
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

/// [draft] A vent fan's push: half the smoke over the rest in a cell goes into the next cell, warm air's heat with it, and every
/// ledger closes; from a place that is no cell nothing moves.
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
