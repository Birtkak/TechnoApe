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
