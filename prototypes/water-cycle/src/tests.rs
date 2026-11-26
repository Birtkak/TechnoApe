use super::*;

/// Every unit is kept over a simulated year of the real bake: the air's ledger (vapour, cloud, soil, snow, the
/// sea) plus the land's stores (ground water, channels, lakes) never changes. Seeded on 303036600 / 6144.
#[test]
fn every_unit_is_kept_over_a_year() {
    let map = load(303036600, 6144);
    let mut air = map.climate.as_ref().unwrap().air().unwrap();
    air.year = map.year();
    air.t = 0.0;
    let mut land = Land::new(&map, &air);
    let start = ledger(&air, &land);
    let steps = (air.year / DT as f64).round() as usize;
    // drain a lake a quarter in, so the year also counts a refill
    for s in 0..steps {
        if s == steps / 4 {
            let l = land.lakes.iter().position(|l| l.outlet.is_some() && l.rest > 0).unwrap();
            air.sea += land.lakes[l].v;
            land.lakes[l].v = 0;
        }
        let sea = air.sea;
        air.step(DT);
        land.step(&mut air, sea, DT as f64);
        if s % 6000 == 0 {
            assert_eq!(ledger(&air, &land), start, "at step {s}");
        }
    }
    assert_eq!(ledger(&air, &land), start);
    // and the water moved: the land handed the sea something and the lakes are not where they began
    assert!(land.out.iter().sum::<i64>() > 0);
}

/// A lake's volume and level are each other's inverse over its sorted beds.
#[test]
fn a_lakes_level_and_volume_agree() {
    let map = load(303036600, 6144);
    let air = map.climate.as_ref().unwrap().air().unwrap();
    let land = Land::new(&map, &air);
    for l in land.lakes.iter().filter(|l| l.rest > 0).take(200) {
        let back = l.level(l.rest);
        assert!((back - l.spill).abs() < 1e-3, "spill {} back {}", l.spill, back);
        assert!((l.vol(l.spill + 1.0) - l.rest - (l.area() * U) as i64).abs() <= 2, "a metre over the spill is the whole area");
    }
}
