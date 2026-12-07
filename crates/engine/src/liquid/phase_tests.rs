//! Water's phases (liquids.md step 5): each rule against its hand calculation, and the one ledger.
use super::*;
use crate::liquid::test_ground::{col, stored, Box3};

/// What a block's stored heat holds back runs this many times real (the world's two constants of heat).
const BULK: f64 = crate::interior::HEAT_PACE * crate::interior::LIGHT;

/// What a server does with `cool`'s cells in a box: frozen water's ice set solid (and followed), melted ice back to
/// air with its units poured there.
fn apply(g: &mut Box3, w: &mut Liquids, cells: Vec<(Col, i32, u8)>) -> usize {
    let n = cells.len();
    for (c, z, _) in cells {
        g.set(c.i(), c.j(), z, true);
        g.ice.push((c.i(), c.j(), z));
        w.regap(g, c);
        w.watch_ice(c, z);
    }
    for (c, z, units) in std::mem::take(&mut w.thawed) {
        g.set(c.i(), c.j(), z, false);
        g.ice.retain(|&x| x != (c.i(), c.j(), z));
        w.regap(g, c);
        if units > 0 {
            assert!(w.pour(g, c, z, units));
        }
    }
    n
}

/// Water's ledger: what differs from generation, what boiled off, and what is ice. Only a bucket changes it.
fn ledger(w: &Liquids) -> i64 {
    w.counted() + w.vapour.get(&0).copied().unwrap_or(0) + w.froze.get(&0).copied().unwrap_or(0)
}

/// An ice block (placed, 1 m3) on the ground in still air at +10 C melts to exactly its U units of water.
/// By hand: five faces in the air, h = 10 W/(m2 K) free convection + 4.9 radiation (4 e sigma T^3 at 283 K, e 0.96),
/// a shrinking cube's law t = 3 rho L / (5 h dT) = 3 x 1000 x 334000 / (5 x 14.9 x 10) = 1.34e6 s real; the world's,
/// L over `LIGHT` and h times `HEAT_PACE`: real / 300, 4.5e3 s. The ice block holds its melt until the last unit, then it is water.
#[test]
fn an_ice_block_in_warm_air_becomes_exactly_its_units_of_water_in_its_time() {
    let mut g = Box3::new(3, 3, 3);
    g.air = (10.0, ATM);
    g.set(1, 1, 0, true);
    g.ice.push((1, 1, 0));
    let mut w = stored(&g);
    w.watch_ice(col(1, 1), 0);
    let (dt, mut t) = (60.0, 0.0);
    while !g.ice.is_empty() && t < 1e6 {
        let cells = w.cool(&g, dt);
        apply(&mut g, &mut w, cells);
        assert_eq!(w.total(), if g.ice.is_empty() { U } else { 0 }, "no water until it melted through");
        t += dt;
    }
    let ph = Phases::water();
    let hand = 3.0 * 1000.0 * (ph.lf / ph.mu) / (5.0 * ph.h(10.0, ATM) * 10.0);
    let real = 3.0 * 1000.0 * 334_000.0 / (5.0 * h_air(10.0, 0.96, true) * 10.0);
    assert!((hand * BULK / real - 1.0).abs() < 1e-6, "the world's law is the real one over 300: {hand} against {real}");
    eprintln!("the block melted in {t:.0} s ({:.1} game days), by hand {hand:.0} s", t / crate::sky::DAY);
    assert!(g.ice.is_empty(), "it melted");
    assert!(t > hand / 2.0 && t < hand * 2.0, "melted in {t} s, by hand {hand} s");
    assert_eq!((w.total(), ledger(&w) - U, w.froze[&0]), (U, -U, -U), "exactly its units of water, booked from ice");
}

/// A pond 4 1/3 blocks deep under -10 C air grows ice from the top by Stefan's law with the air's resistance, at the
/// world's heat: t(d) = rho L / dT (d^2 / 2k + d / h) with L over `LIGHT`, k and h times `HEAT_PACE` (real k 2.22,
/// h 14.0 at 263 K): real / 300. By hand: the first block in 3.3e4 s (real 9.9e6), the second in 1.16e5 s. The water under the ice stays liquid, and every unit is booked.
#[test]
fn a_pond_in_freezing_air_grows_ice_from_the_top_at_the_stefan_rate_and_stays_liquid_under_it() {
    let mut g = Box3::new(1, 1, 6);
    g.air = (-10.0, ATM);
    g.heat = 0.0;
    let mut w = stored(&g);
    assert!(w.pour(&g, col(0, 0), 0, 4 * U + U / 3));
    let ph = Phases::water();
    let stefan = |d: f64| 1000.0 * ph.lf / ph.mu / 10.0 * (d * d / (2.0 * ph.ki) + d / ph.h(-10.0, ATM));
    let real = |d: f64| 1000.0 * 334_000.0 / 10.0 * (d * d / (2.0 * 2.22) + d / h_air(-10.0, 0.96, true));
    assert!((stefan(1.0) * BULK / real(1.0) - 1.0).abs() < 1e-6, "Stefan's growth is the real one over 300");
    let (dt, mut t, mut at) = (60.0, 0.0, Vec::new());
    while at.len() < 2 && t < 2e6 {
        let cells = w.cool(&g, dt);
        t += dt;
        if apply(&mut g, &mut w, cells) > 0 {
            at.push(t);
        }
        assert_eq!(ledger(&w), 4 * U + U / 3, "every unit booked at {t} s");
    }
    for (k, &t) in at.iter().enumerate() {
        let hand = stefan(k as f64 + 1.0);
        eprintln!("ice block {} at {t:.0} s, Stefan {hand:.0} s", k + 1);
        assert!((t / hand - 1.0).abs() < 0.05, "block {}: {t} s against {hand} s", k + 1);
    }
    assert_eq!(g.ice, vec![(0, 0, 4), (0, 0, 3)], "from the top down");
    assert_eq!((w.total(), w.froze[&0]), (2 * U + U / 3, 2 * U), "two blocks of ice, the rest water under it");
    assert_eq!(w.temp_at(col(0, 0), 0), Some(0.0), "the water under the ice is at its freeze point, liquid");
}

/// A pot (an eighth of a block) on rock at 1000 C boils off to `vapour` exactly what it loses, at its boiling point:
/// 100 C at one atmosphere, 1.96 C at Mars-like 700 Pa (the spike's numbers).
#[test]
fn water_on_a_hot_place_boils_off_to_vapour_exactly_and_never_passes_its_boiling_point() {
    for (p, ta, tb) in [(ATM, 20.0, 100.0), (700.0, -20.0, 1.956)] {
        let mut g = Box3::new(1, 1, 3);
        (g.air, g.heat) = ((ta, p), 1000.0);
        let mut w = stored(&g);
        assert!(w.pour(&g, col(0, 0), 0, U / 8));
        let (mut t, mut top) = (0.0, f64::MIN);
        while w.total() > 0 && t < 1e7 {
            let cells = w.cool(&g, 10.0);
            assert!(cells.is_empty(), "nothing freezes on a hot place");
            top = top.max(w.temp_at(col(0, 0), 0).unwrap_or(f64::MIN));
            assert_eq!(ledger(&w), U / 8, "every unit booked");
            t += 10.0;
        }
        eprintln!("{p} Pa: dry in {t:.0} s, at most {top:.3} C");
        assert_eq!((w.total(), w.vapour[&0]), (0, U / 8), "{p} Pa: all of it boiled off, to vapour");
        assert!((top - tb).abs() < 0.05, "{p} Pa: boiled at {top} C, the curve's {tb}");
        assert!(!w.boils.is_empty(), "its steam's places");
    }
}

/// Water sealed in a pocket of rock held at 300 C (the geotherm's, a chamber's: it does not cool) takes the rock's heat
/// steadily through the floor and the four walls, and boils dry at that rate, every unit to `vapour`. By hand, the
/// water at 100 C and d m deep (4/3 at first): through half a block of rock (0.5 m / 2.0 W/(m K)) and half its depth
/// of water (k 0.6) from the floor, (300 - 100) / (0.25 + d / 1.2), and from each wall d (300 - 100) / (0.25 + 0.5 /
/// 0.6); t = the integral of rho Lv / P(d) from 0 to 4/3: 3.9e6 s real; the world's (conductances times `HEAT_PACE`,
/// Lv over `LIGHT`) real / 300, 1.3e4 s.
#[test]
fn water_sealed_in_on_held_rock_boils_dry_at_the_floor_and_walls_steady_rate() {
    let mut g = Box3::new(3, 3, 4);
    g.fill(0..3, 0..3, 0..4, true);
    g.fill(1..2, 1..2, 0..2, false);
    (g.heat, g.air) = (300.0, (300.0, ATM));
    let mut w = stored(&g);
    let units = U + U / 3;
    assert!(w.pour(&g, col(1, 1), 0, units));
    let ph = Phases::water();
    let p = |d: f64| 200.0 * held(&ph, d);
    let (n, d0) = (10_000, units as f64 / U as f64);
    let hand: f64 = (0..n).map(|k| U as f64 * ph.lv / p((k as f64 + 0.5) * d0 / n as f64) * d0 / n as f64).sum();
    let (dt, mut t) = (60.0, 0.0);
    while w.total() > 0 && t < 2.0 * hand {
        assert!(w.cool(&g, dt).is_empty(), "nothing freezes");
        assert_eq!(ledger(&w), units, "every unit booked at {t} s");
        t += dt;
    }
    eprintln!("sealed on 300 C rock: dry in {t:.0} s, by hand {hand:.0} s");
    assert_eq!((w.total(), w.vapour.get(&0).copied()), (0, Some(units)), "all of it boiled off, to vapour");
    assert!((t / hand - 1.0).abs() < 0.1, "dry in {t} s, by hand {hand} s");
}

/// A 3 x 3 box of rock held at `rock` C with a shaft down its middle, open to air at `air` C: its floor and four walls
/// rock, `units` of water poured at its foot.
fn shaft(rock: f32, air: f64, units: i64) -> (Box3, Liquids) {
    let mut g = Box3::new(3, 3, 4);
    g.fill(0..3, 0..3, 0..4, true);
    g.fill(1..2, 1..2, 0..4, false);
    (g.heat, g.air) = (rock, (air, ATM));
    let mut w = stored(&g);
    assert!(w.pour(&g, col(1, 1), 0, units));
    (g, w)
}

/// The held rock's conductance to water d m deep in `shaft`'s, W/K: the floor's and the four walls' (half a block of
/// rock, 0.25 m^2 K/W real, and half the water's depth or half a block of it), at the world's pace.
fn held(ph: &Phases, d: f64) -> f64 {
    // (the world's: the rock's 0.25 m^2 K/W over `HEAT_PACE`, `ph.k` already paced)
    let rock = 0.25 / crate::interior::HEAT_PACE;
    1.0 / (rock + d * 0.5 / ph.k) + 4.0 * d / (rock + 0.5 / ph.k)
}

/// Water on rock held over its boiling point that cannot reach it: in a shaft on 120 C rock under open air at -5 C its
/// steady heat, (G_rock 120 + h (-5)) / (G_rock + h), is about 30 C, so it rests there: no heat entry is ever held
/// (it is not stepped every second for ever), nothing boils, nothing freezes.
#[test]
fn water_on_held_rock_whose_steady_heat_is_under_boiling_rests_with_no_heat() {
    let units = U + U / 3;
    let (g, mut w) = shaft(120.0, -5.0, units);
    let ph = Phases::water();
    let (gr, ga) = (held(&ph, units as f64 / U as f64), ph.h(-5.0, ATM));
    eprintln!("its steady heat {:.1} C", (gr * 120.0 - ga * 5.0) / (gr + ga));
    for k in 0..310 {
        assert!(w.cool(&g, 600.0).is_empty(), "nothing freezes");
        assert!(k < 10 || w.heats().is_empty(), "settled, it holds no heat at step {k}: {:?}", w.heats());
    }
    assert_eq!((w.total(), w.vapour.get(&0).copied().unwrap_or(0)), (units, 0), "nothing boiled");
}

/// Open water in a shaft on rock held at 400 C under 20 C air boils at the rate its steady heat T* gives,
/// (G_rock(d) + h) (T* - 100), every flow the world's, down to the depth where T* is its boiling
/// point (with `REST_K`): there it rests and drops its heat. By hand: from 4/3 to 1 block in the integral of
/// rho Lv / ((G_rock + h)(T* - 100)) over d (Lv over `LIGHT`, G times `HEAT_PACE`: real / 300), and the rest at G_rock(d) (400 - 100.5) = h (100.5 - 20), about 0.83 m.
#[test]
fn open_water_on_held_rock_boils_at_its_steady_heats_rate_down_to_where_it_rests() {
    let units = U + U / 3;
    let (g, mut w) = shaft(400.0, 20.0, units);
    let ph = Phases::water();
    let ga = ph.h(20.0, ATM);
    let net = |d: f64| held(&ph, d) * (400.0 - 100.0) - ga * (100.0 - 20.0);
    let (n, d0) = (10_000, units as f64 / U as f64);
    // (it comes at the air's 20 C and warms first: rho c d / G ln((T* - 20) / (T* - 100)), G = G_rock + h)
    let (gs, ts) = (held(&ph, d0) + ga, (held(&ph, d0) * 400.0 + ga * 20.0) / (held(&ph, d0) + ga));
    let warm = d0 * U as f64 * ph.c / gs * ((ts - 20.0) / (ts - 100.0)).ln();
    let hand: f64 = warm + (0..n).map(|k| U as f64 * ph.lv / net(1.0 + (k as f64 + 0.5) * (d0 - 1.0) / n as f64) * (d0 - 1.0) / n as f64).sum::<f64>();
    let rest = (0..100_000).map(|k| k as f64 * 1e-5 * d0).find(|&d| held(&ph, d) * (400.0 - 100.5) >= ga * (100.5 - 20.0)).unwrap();
    let (dt, mut t, mut at) = (60.0, 0.0, None);
    while (w.total() == units || !w.heats().is_empty()) && t < 1e8 {
        assert!(w.cool(&g, dt).is_empty(), "nothing freezes");
        assert_eq!(ledger(&w), units, "every unit booked at {t} s");
        t += dt;
        if at.is_none() && w.total() <= U {
            at = Some(t);
        }
    }
    let at = at.expect("it boiled down to a block");
    let left = w.total() as f64 / U as f64;
    eprintln!("to a block in {at:.0} s, by hand {hand:.0} s; at rest at {left:.3} m after {t:.0} s, by hand {rest:.3} m");
    assert!((at / hand - 1.0).abs() < 0.1, "to a block in {at} s, by hand {hand} s");
    assert!(w.heats().is_empty() && (left - rest).abs() < 0.02, "at rest {left} m deep, by hand {rest} m, heats {:?}", w.heats());
    for _ in 0..300 {
        w.cool(&g, dt);
        assert!(w.heats().is_empty(), "at rest it stays so");
    }
}

/// The boiling point by the place's pressure (the spike's table): 100 C at one atmosphere, 93.75 on a 1 km peak of
/// Terra at 19.62 m/s^2 (79,9 kPa), 1.96 at 700 Pa; under the triple point (Mars's 608 Pa) ice goes straight to gas
/// under its freeze point; in no air at absolute zero.
#[test]
fn water_boils_colder_on_a_peak_and_at_mars_like_pressure() {
    let ph = Phases::water();
    let peak = pressure(&crate::bodies::BODIES[0].gases.unwrap(), 1000.0, 14.0, 19.62);
    for (p, want) in [(ATM, 100.0), (peak, 93.75), (49_673.0, 81.87), (33_437.0, 72.55), (700.0, 1.96), (608.0, -0.07), (0.0, -273.15)] {
        let t = ph.boils_at(p);
        eprintln!("{p:.0} Pa: {t:.2} C");
        assert!((t - want).abs() < 0.1, "{p} Pa: {t} C, the spike's {want}");
    }
    assert!((peak - 79_895.0).abs() < 300.0, "a 1 km peak: {peak} Pa");
}

/// With no air an ice block sublimates: its units go to `vapour` and no water is ever made.
#[test]
fn with_no_air_ice_goes_to_vapour_without_making_water() {
    let mut g = Box3::new(3, 3, 3);
    g.air = (15.0, 0.0);
    g.set(1, 1, 0, true);
    g.ice.push((1, 1, 0));
    let mut w = stored(&g);
    w.watch_ice(col(1, 1), 0);
    let mut t = 0.0;
    while !g.ice.is_empty() && t < 1e7 {
        let cells = w.cool(&g, 60.0);
        apply(&mut g, &mut w, cells);
        assert_eq!(w.total(), 0, "no water at {t} s");
        t += 60.0;
    }
    eprintln!("sublimated in {t:.0} s ({:.1} game days)", t / crate::sky::DAY);
    assert!(g.ice.is_empty(), "it sublimated");
    assert_eq!((w.total(), w.vapour[&0], ledger(&w)), (0, U, 0), "all of it to vapour, booked from ice");
}

/// Luna's polar ice dug out (her water, air and suit): in no air at -200 C (a polar crater's floor, Diviner's 25 to
/// 110 K) a block in shade keeps, near enough for ever; in the sun it sublimates at the energy balance, the sunlight its
/// top absorbs (`ICE_ALBEDO` back) paying the latent heat of sublimation. By hand: 0.5 x 1361 W/m2 on 1 m2 against
/// 1000 kg x 2.83 MJ/kg is 4.2e6 s real for a fixed face, a shrinking cube's law 3 times that, the world's a 300th:
/// 41,600 s (her day is 28,800).
#[test]
fn polar_ice_sublimates_in_sunlight_and_keeps_in_shade() {
    let block = |sun: f64| {
        let mut g = Box3::new(3, 3, 3);
        (g.air, g.sun) = ((-200.0, 0.0), sun);
        g.set(1, 1, 0, true);
        g.ice.push((1, 1, 0));
        let mut w = stored(&g);
        w.watch_ice(col(1, 1), 0);
        (g, w)
    };
    let (mut g, mut w) = block(0.0);
    for _ in 0..(1e5 / 60.0) as u32 {
        let cells = w.cool(&g, 60.0);
        apply(&mut g, &mut w, cells);
    }
    let kept = w.ice_melted(col(1, 1), 0).expect("still ice");
    assert!(kept < 0.01 * U as f64, "in shade {kept} units went in 1e5 s");
    let (mut g, mut w) = block(1361.0);
    let mut t = 0.0f64;
    while !g.ice.is_empty() && t < 1e6 {
        let cells = w.cool(&g, 60.0);
        apply(&mut g, &mut w, cells);
        assert_eq!(w.total(), 0, "no water at {t} s");
        t += 60.0;
    }
    eprintln!("in the sun: sublimated in {t:.0} s");
    assert!((t - 41_600.0).abs() < 0.15 * 41_600.0, "in the sun: {t} s");
    assert_eq!((w.vapour[&0], ledger(&w)), (U, 0), "all of it to vapour, booked from ice");
}

/// Ice under freezing air on Terra (ADR 0249): into dry air it sublimates, its units to `vapour` and no water made;
/// in saturated air (saturated over water, so over ice it would frost) it keeps; one that went part way and then
/// melts pours only what is left, the rest booked as vapour.
#[test]
fn ice_under_freezing_air_sublimates_into_dry_air_and_keeps_in_saturated() {
    let run = |humid: f64, until: f64| {
        let mut g = Box3::new(3, 3, 3);
        (g.air, g.humid) = ((-10.0, ATM), Some(humid));
        g.set(1, 1, 0, true);
        g.ice.push((1, 1, 0));
        let mut w = stored(&g);
        w.watch_ice(col(1, 1), 0);
        let mut t = 0.0;
        while !g.ice.is_empty() && t < until {
            let cells = w.cool(&g, 600.0);
            apply(&mut g, &mut w, cells);
            assert_eq!(w.total(), 0, "no water at {t} s");
            t += 600.0;
        }
        (g, w, t)
    };
    let (g, w, t) = run(0.0, 1e8);
    eprintln!("into dry air at -10 C: sublimated in {t:.0} s ({:.1} game days)", t / crate::sky::DAY);
    assert!(g.ice.is_empty(), "it sublimated");
    assert_eq!((w.total(), w.vapour[&0], ledger(&w)), (0, U, 0), "all of it to vapour, booked from ice");
    let (g, w, _) = run(1.0, 2e6);
    assert_eq!((g.ice.len(), w.ice_melted(col(1, 1), 0)), (1, Some(0.0)), "saturated air takes nothing");
    // half way into dry air, then thawed in warm air: the rest is water
    let (mut g, mut w, _) = run(0.0, t / 2.0);
    let gone = w.ice_melted(col(1, 1), 0).unwrap();
    assert!(gone > 0.3 * U as f64 && gone < 0.95 * U as f64, "part way (a shrinking cube goes faster): {gone}");
    g.air = (10.0, ATM);
    while !g.ice.is_empty() {
        let cells = w.cool(&g, 60.0);
        apply(&mut g, &mut w, cells);
    }
    let vap = w.vapour.get(&0).copied().unwrap_or(0);
    assert!((vap - gone.round() as i64).abs() <= 1 && w.total() == U - vap, "vapour {vap}, water {}", w.total());
    assert_eq!(ledger(&w), 0);
}

/// A block that went part way to vapour, melted, and found no place for its water (`refreeze`), then sits a
/// second in freezing dry air: it still goes as what was poured and what was booked, no water made (the review).
#[test]
fn a_refrozen_block_in_freezing_dry_air_keeps_the_ledger() {
    let mut g = Box3::new(3, 3, 3);
    (g.air, g.humid) = ((-10.0, ATM), Some(0.0));
    g.set(1, 1, 0, true);
    g.ice.push((1, 1, 0));
    let mut w = stored(&g);
    w.watch_ice(col(1, 1), 0);
    for _ in 0..100 {
        let cells = w.cool(&g, 600.0);
        apply(&mut g, &mut w, cells);
    }
    assert!(w.ice_melted(col(1, 1), 0).unwrap() > 0.2 * U as f64);
    g.air = (10.0, ATM);
    let (c, z, units) = loop {
        w.cool(&g, 60.0);
        if let Some(t) = w.thawed.pop() {
            break t;
        }
    };
    w.refreeze(c, z, units);
    assert_eq!(ledger(&w), 0, "refrozen");
    // a long second (a time warp's): what one step would sublimate off the last of a cube is many units
    g.air = (-10.0, ATM);
    let cells = w.cool(&g, 1e6);
    apply(&mut g, &mut w, cells);
    assert!(g.ice.is_empty() && w.total() == units, "poured {} of {units}", w.total());
    assert_eq!(ledger(&w), 0);
}

/// A sea in a box: the bed at z < 3, the generated sea up to 4 7/8 (the cell the bake's sheet takes is 4), its
/// middle column stored and the ring round it the open sea's.
fn sea(air: f64) -> (Box3, Liquids) {
    let mut g = Box3::new(5, 5, 9);
    g.fill(0..5, 0..5, 0..3, true);
    g.with_sea(4 * U + 7 * U / 8);
    g.air = (air, ATM);
    let mut w = Liquids::default();
    w.materialize(&g, col(2, 2));
    assert!(w.pour(&g, col(2, 2), 4, 0));
    (g, w)
}

/// `secs` seconds of a box: a cool of `dt`, its cells applied, and `steps` water steps after each. The blocks set.
fn run(g: &mut Box3, w: &mut Liquids, secs: f64, dt: f64, steps: usize) -> usize {
    let (mut t, mut set) = (0.0, 0);
    while t < secs {
        let cells = w.cool(g, dt);
        set += apply(g, w, cells);
        for _ in 0..steps {
            w.step(g);
        }
        t += dt;
    }
    set
}

/// Units booked as ice.
fn frozen(w: &Liquids) -> i64 {
    w.froze.get(&0).copied().unwrap_or(0)
}

/// A box of one column, `deep` layers, rock at 0 C and air at `air` C (`p` Pa), `units` of water poured in.
fn pond(deep: i32, air: f64, p: f64, units: i64) -> (Box3, Liquids) {
    let mut g = Box3::new(1, 1, deep);
    (g.air, g.heat) = ((air, p), 0.0);
    let mut w = stored(&g);
    assert!(w.pour(&g, col(0, 0), 0, units));
    (g, w)
}

/// Stored sea is left to the formula in this step (the review's decision A): a stored patch of polar sea under
/// -20 C air for a game week takes no heat, sets no ice and stores no column more.
#[test]
fn stored_sea_under_freezing_air_takes_no_heat_sets_no_ice_and_stores_no_more_columns() {
    let (mut g, mut w) = sea(-20.0);
    let n = w.stored();
    let set = run(&mut g, &mut w, 7.0 * crate::sky::DAY, 60.0, 30);
    assert_eq!((set, w.heats().len(), frozen(&w)), (0, 0, 0));
    assert!(w.stored() <= n, "{} columns stored, {n} at first", w.stored());
}

/// Less than a block of water freezes in eighths (ADR 0189; decision B kept it liquid): a puddle of 2000 units
/// at -30 C for 23 game days is ice through, shown as 3 eighths (2000 x 8 / 4096 = 3.9) on its top, its units still the
/// node's and nothing booked as ice; no block is set.
#[test]
fn a_puddle_short_of_a_block_freezes_in_eighths_and_keeps_its_units() {
    let (mut g, mut w) = pond(3, -30.0, ATM, 2000);
    let set = run(&mut g, &mut w, 2e6, 600.0, 0);
    assert_eq!((set, w.total(), frozen(&w)), (0, 2000, 0));
    assert_eq!(w.ice_layers(), vec![(col(0, 0), 2000, 3)], "three eighths of ice on its top");
}

/// A puddle of a third of a block (1365 units) under -10 C air freezes in eighths, one after another, to two (2.67),
/// then in +5 C air melts back through them to exactly its 1365 units of water, no ice left.
#[test]
fn a_puddle_of_a_third_of_a_block_freezes_in_eighths_and_melts_back_to_exactly_its_water() {
    let (mut g, mut w) = pond(3, -10.0, ATM, U / 3);
    let shown = |w: &Liquids| w.ice_layers().first().map_or(0, |x| x.2);
    let (mut seen, mut t) = (vec![0u8], 0.0);
    while t < 2e5 {
        run(&mut g, &mut w, 60.0, 60.0, 0);
        t += 60.0;
        if shown(&w) != *seen.last().unwrap() {
            seen.push(shown(&w));
            eprintln!("{} eighths of ice at {t:.0} s", shown(&w));
        }
    }
    assert_eq!(seen, vec![0, 1, 2], "it froze an eighth at a time to two");
    g.air = (5.0, ATM);
    run(&mut g, &mut w, 2e4, 60.0, 0);
    assert_eq!((shown(&w), w.total(), frozen(&w), w.heats().len()), (0, U / 3, 0, 0), "melted back to exactly its water");
}

/// Eight eighths of ice are the ice block: a pond of a block and a half at -30 C shows 1 to 7 eighths of ice on its top,
/// then its top cell is set as one ice block (the old rule), the rest freezing on under it.
#[test]
fn eight_eighths_of_ice_become_the_ice_block() {
    let (mut g, mut w) = pond(4, -30.0, ATM, 3 * U / 2);
    let mut most = 0;
    while g.ice.is_empty() {
        run(&mut g, &mut w, 600.0, 600.0, 0);
        most = most.max(w.ice_layers().first().map_or(0, |x| x.2));
    }
    assert_eq!((most, g.ice.clone(), frozen(&w)), (7, vec![(0, 0, 1)], U), "seven eighths, then the block");
}

/// A pond a block and a half deep at -30 C ends as one ice block in its top cell over half a block of water.
#[test]
fn a_pond_of_a_block_and_a_half_ends_as_one_ice_block_over_half_a_block_of_water() {
    let (mut g, mut w) = pond(4, -30.0, ATM, 3 * U / 2);
    run(&mut g, &mut w, 3e6, 600.0, 0);
    assert_eq!((g.ice.clone(), w.total(), frozen(&w)), (vec![(0, 0, 1)], U / 2, U));
}

/// A pond freezing (short of its first block) drained from below, its water flowing into a pocket beside and under
/// it: no unit is lost and nothing is booked as ice without a block.
#[test]
fn a_freezing_pond_drained_from_below_loses_no_water() {
    let mut g = Box3::new(2, 1, 8);
    g.fill(0..1, 0..1, 0..4, true);
    g.fill(1..2, 0..1, 4..8, true);
    (g.air, g.heat) = ((-30.0, ATM), 0.0);
    let mut w = stored(&g);
    assert!(w.pour(&g, col(0, 0), 4, 3 * U / 2));
    run(&mut g, &mut w, 1800.0, 60.0, 0);
    assert!(!w.heats().is_empty(), "freezing");
    g.set(1, 0, 4, false);
    w.regap(&g, col(1, 0));
    run(&mut g, &mut w, 3600.0, 60.0, 60);
    assert_eq!(frozen(&w), g.ice.len() as i64 * U, "ice booked only where a block is");
    assert_eq!(w.total() + frozen(&w), 3 * U / 2, "every unit liquid or a block of ice");
}

/// With no air a pit of 3 U in one step boils what its heat and its freeze's latent heat pay for, sets every whole
/// block of the rest as ice, and boils what is short of a block: ice and vapour are its 3 U to the unit.
#[test]
fn with_no_air_a_pit_of_three_blocks_ends_as_ice_blocks_and_vapour_to_the_unit() {
    let (mut g, mut w) = pond(5, -20.0, 0.0, 3 * U);
    let cells = w.cool(&g, 1.0);
    let n = apply(&mut g, &mut w, cells) as i64;
    let vap = w.vapour.get(&0).copied().unwrap_or(0);
    eprintln!("{n} blocks of ice, {vap} units of vapour");
    assert_eq!((w.total(), n * U + vap, frozen(&w), n), (0, 3 * U, n * U, 2));
}

/// A pond freezing under open air, roofed with stone, no longer touches the air: it freezes no further and is let
/// go (decision D).
#[test]
fn a_pond_roofed_with_stone_while_it_freezes_stops_freezing() {
    let (mut g, mut w) = pond(4, -30.0, ATM, 3 * U / 2);
    run(&mut g, &mut w, 1800.0, 60.0, 0);
    assert!(!w.heats().is_empty(), "freezing");
    g.set(0, 0, 2, true);
    w.regap(&g, col(0, 0));
    let set = run(&mut g, &mut w, 3e6, 600.0, 0);
    assert_eq!((set, w.total(), frozen(&w), w.heats().len()), (0, 3 * U / 2, 0, 0));
}

/// Water is never hotter than what heats it (decision E): a puddle half frozen short of a block, in +10 C air at a
/// step of 10,000 s (the server's step at the most time warp), melts and boils nothing.
#[test]
fn a_melt_in_warm_air_at_a_coarse_step_boils_nothing() {
    let (g, mut w) = pond(3, 10.0, ATM, 100);
    let a = w.cols[&col(0, 0)][0];
    w.heat.insert(a, Therm { t: 0.0, age: 0.0, frac: 50.0, solid: 0 });
    for _ in 0..10 {
        w.cool(&g, 10_000.0);
    }
    assert_eq!((w.total(), w.vapour.get(&0).copied().unwrap_or(0), w.heats().len()), (100, 0, 0));
}

/// Water under an ice lid placed on it at -3 C gains nothing from the lid (decision E): a pond and a stored patch
/// of sea for a game year never pass 4 C and boil nothing.
#[test]
fn water_under_a_placed_ice_lid_at_minus_three_never_warms() {
    let (mut pond, mut pw) = pond(4, -3.0, ATM, 3 * U / 2);
    let (mut sea, mut sw) = sea(-3.0);
    for (g, w, c, z, steps) in [(&mut pond, &mut pw, (0, 0), 2, 0), (&mut sea, &mut sw, (2, 2), 5, 30)] {
        g.set(c.0, c.1, z, true);
        g.ice.push((c.0, c.1, z));
        w.regap(g, col(c.0, c.1));
        w.watch_ice(col(c.0, c.1), z);
        let (mut t, mut top) = (0.0, f64::MIN);
        while t < 334.0 * crate::sky::DAY {
            let cells = w.cool(g, 600.0);
            apply(g, w, cells);
            for _ in 0..steps {
                w.step(g);
            }
            top = top.max(w.temp_at(col(c.0, c.1), 0).unwrap_or(f64::MIN).max(w.temp_at(col(c.0, c.1), 4).unwrap_or(f64::MIN)));
            t += 600.0;
        }
        eprintln!("under the lid at most {top:.2} C");
        assert!(top <= 4.0, "at most {top} C");
        assert_eq!(w.vapour.get(&0).copied().unwrap_or(0), 0, "nothing boiled");
    }
}

/// A save's heats come back on their own fluid (decision G): lava's and water's in layers of one gap, saved and
/// restored, each on its own node, whichever was poured first.
#[test]
fn saved_heats_come_back_on_their_own_fluid() {
    for first in [1u8, 0] {
        let g = Box3::new(1, 1, 4);
        let mut w = stored(&g);
        for k in [first, 1 - first] {
            assert!(w.pour_kind(&g, col(0, 0), 0, U / 2, k));
        }
        let a = w.cols[&col(0, 0)].iter().copied().find(|&i| w.nodes[i as usize].kind == 0).unwrap();
        w.heat.insert(a, Therm { t: 3.0, age: 0.0, frac: 100.0, solid: 0 });
        let by_kind = |w: &Liquids| {
            let mut v: Vec<(u8, f64, f64)> = w.cols[&col(0, 0)].iter().filter_map(|&i| w.heat.get(&i).map(|h| (w.nodes[i as usize].kind, h.t, h.frac))).collect();
            v.sort_by(|x, y| x.partial_cmp(y).unwrap());
            v
        };
        for rev in [false, true] {
            let (mut heats, mut kinds) = (w.heats(), w.heat_kinds());
            if rev {
                heats.reverse();
                kinds.reverse();
            }
            let mut b = Liquids::default();
            b.restore(&g, &w.all());
            b.restore_heat(&g, &heats, &kinds);
            assert_eq!(by_kind(&b), by_kind(&w), "{} poured first, the list reversed {rev}", if first == 1 { "lava" } else { "water" });
        }
    }
}

/// Lava that came to rest where its place holds it molten (its heat entry dropped, as `cool` drops it) is restored
/// from a save without a heat: it gets none, so it is not molten at its pour heat again (heat from nothing). Lava
/// without a heat at a cold place (a save from before heat) still gets its pour heat.
#[test]
fn resting_lava_at_a_hot_place_comes_back_without_new_heat() {
    let lava = crate::fluids::FLUIDS.now().kind("lava").unwrap();
    for (hot, want) in [(1100.0f32, None), (AMBIENT, Some(1150.0))] {
        let mut g = Box3::new(1, 1, 4);
        g.heat = hot;
        let mut w = Liquids::default();
        assert!(w.pour_kind(&g, col(0, 0), 0, U, lava));
        w.heat.clear();
        let mut b = Liquids::default();
        b.restore(&g, &w.all());
        b.restore_heat(&g, &w.heats(), &w.heat_kinds());
        assert_eq!(b.temp_at(col(0, 0), 0), want, "ground at {hot} C");
    }
}

/// A water layer boiled dry under oil on hot rock goes as every emptied layer does (decision H): no dry node of
/// water's kind is left under the oil, and every unit is in `vapour`.
#[test]
fn water_under_oil_boiled_dry_leaves_no_dry_water_layer() {
    let oil = 2u8;
    let mut g = Box3::new(1, 1, 4);
    g.heat = 1000.0;
    let mut w = stored(&g);
    assert!(w.pour(&g, col(0, 0), 0, U / 8));
    w.cool(&g, 1.0);
    assert!(!w.heats().is_empty(), "on the hot rock it holds a heat");
    assert!(w.pour_kind(&g, col(0, 0), 0, U, oil));
    // looked at as it boils dry, before a step tidies the gap
    for _ in 0..100_000 {
        w.cool(&g, 10.0);
        if w.total_of(0) == 0 {
            break;
        }
        for _ in 0..4 {
            w.step(&g);
        }
    }
    let kinds: Vec<(u8, i64)> = w.column(col(0, 0)).unwrap().map(|n| (n.kind, n.water)).collect();
    assert!(kinds.iter().all(|k| k.0 == oil), "{kinds:?}");
    assert_eq!((w.total_of(0), w.vapour.get(&0).copied()), (0, Some(U / 8)));
}

/// Water alone, where nothing freezes or boils, is given no heat: its maths and its save are what they were.
#[test]
fn water_at_rest_in_mild_air_carries_nothing() {
    let g = Box3::new(3, 3, 3);
    let mut w = stored(&g);
    assert!(w.pour(&g, col(1, 1), 0, U));
    for _ in 0..100 {
        assert!(w.cool(&g, 60.0).is_empty());
    }
    assert!(w.heats().is_empty() && w.froze.is_empty() && w.vapour.is_empty());
}

/// The developer's (2026-11-28, after a meteorite): water "stays glitched on side of block even after multiple days".
/// A film too thin to spread (under `MIN`: what the friction stop leaves on a ledge, an impact's splash) open to air
/// that is not saturated evaporates into it, booked to vapour, at the Lewis analogy's rate over the liquid (as ice's
/// sublimation, `Phases::evaporation`), paced as every heat flow: 2 units at 15 C and 70 % humidity in about two
/// minutes. Water of `MIN` or more is a puddle and keeps; saturated air keeps a film.
#[test]
fn a_film_on_a_ledge_evaporates_into_dry_air_and_a_puddle_keeps() {
    let mut g = Box3::new(3, 1, 4);
    g.fill(0..3, 0..1, 0..1, true);
    (g.air, g.humid) = ((15.0, ATM), Some(0.7));
    let mut w = stored(&g);
    assert!(w.pour(&g, col(0, 0), 1, 2) && w.pour(&g, col(2, 0), 1, MIN));
    let ph = Phases::water();
    let rate = ph.evaporation(1.0, 15.0, ATM, 0.7);
    let real = 0.622 * 10.0 / (1005.0 * ATM) * 0.3 * ph.p_sat(15.0, false) / ph.mu;
    assert!((rate / (real * BULK) - 1.0).abs() < 1e-9, "{rate} units a second against {real} real");
    let mut t = 0;
    while w.column(col(0, 0)).unwrap().last().unwrap().water > 0 && t < 3600 {
        w.cool(&g, 1.0);
        t += 1;
    }
    eprintln!("a 2-unit film gone in {t} s, by hand {:.0} s", 2.0 / rate);
    assert!(((t as f64) - 2.0 / rate).abs() <= 2.0, "gone in {t} s, by hand {} s", 2.0 / rate);
    assert_eq!(w.column(col(2, 0)).unwrap().last().unwrap().water, MIN, "a puddle keeps");
    assert_eq!((ledger(&w), w.vapour.get(&0).copied()), (MIN + 2, Some(2)), "booked to vapour");
    // saturated air keeps a film
    g.humid = Some(1.0);
    assert!(w.pour(&g, col(0, 0), 1, 2));
    for _ in 0..600 {
        w.cool(&g, 1.0);
    }
    assert_eq!(w.column(col(0, 0)).unwrap().last().unwrap().water, 2);
}

/// The film sweep, sharded: a field of films gives the air the same progress in one call, four and twenty, each
/// looking at its share of the columns (perf-debt: the 42-45 ms k=0 tick; every node is seen once a second either
/// way). The progress is compared, not the whole units: one second of a 2-unit film is under a unit.
#[test]
fn a_film_field_dries_the_same_in_shards_as_in_one_call() {
    let dry = |of: u32| {
        let mut g = Box3::new(6, 6, 4);
        g.fill(0..6, 0..6, 0..1, true);
        (g.air, g.humid) = ((15.0, ATM), Some(0.7));
        let mut w = stored(&g);
        for i in 0..6 {
            for j in 0..6 {
                assert!(w.pour(&g, col(i, j), 1, 2));
            }
        }
        let ph = Phases::water();
        // (the round's column list, which the sweep shares with the wake; 36 columns, so of=20 takes two a call)
        w.wake_water(&g, &ph, 0, true);
        for k in 0..of {
            w.dry_films(&g, 1.0, &ph, k, of);
        }
        let mut films: Vec<(u32, u64)> = w.films.iter().map(|(a, p)| (*a, p.to_bits())).collect();
        films.sort_unstable();
        (films, w.column(col(0, 0)).unwrap().last().unwrap().water)
    };
    let one = dry(1);
    assert_eq!(one.0.len(), 36, "every film has its progress, so none is skipped and none is seen twice");
    assert_eq!(one.1, 2, "a second of a 2-unit film is under a unit");
    assert_eq!(one, dry(4), "four calls of a quarter each");
    assert_eq!(one, dry(20), "a server tick's twenty");
}

/// Stored water is looked at a bounded number of columns a second, round the columns in turn (the server tick's
/// 170-200 ms spikes, F9 2026-11-28_22-43-26: 26,000 stored columns after rain, each looked at every second): a
/// field of puddles under freezing air takes heat WAKE_COLS columns a call, every one within a sweep.
#[test]
fn stored_water_is_woken_a_bounded_number_of_columns_a_second() {
    let side = 80;
    let mut g = Box3::new(side, side, 3);
    (g.air, g.heat) = ((-30.0, ATM), 0.0);
    let mut w = stored(&g);
    for i in 0..side {
        for j in 0..side {
            assert!(w.pour(&g, col(i, j), 0, 2000));
        }
    }
    let all = (side * side) as usize;
    assert!(all > WAKE_COLS, "the field is larger than a call's share");
    w.cool(&g, 1.0);
    assert!(w.heats().len() <= WAKE_COLS, "{} woken in one call", w.heats().len());
    for _ in 0..all.div_ceil(WAKE_COLS) {
        w.cool(&g, 1.0);
    }
    assert_eq!(w.heats().len(), all, "every puddle within a sweep");
}

/// Generation is asked a stored column's water once, not again every second (the server tick's `forget_matching`
/// at 180-210 ms once a second, live 2026-11-29: 50,000 stored columns asked again after each new tide moment): a
/// moment moves only the sea's part of the answer, which is cheap.
#[test]
fn generation_is_not_asked_again_every_moment() {
    let side = 60;
    let mut g = Box3::new(side, side, 3);
    g.with_sea(0);
    let mut w = stored(&g);
    // (on one half: the field flows, awake, as rain water does)
    let rain = |w: &mut Liquids, g: &Box3| {
        for i in 0..side / 2 {
            for j in 0..side {
                assert!(w.pour(g, col(i, j), 0, 2000));
            }
        }
    };
    rain(&mut w, &g);
    for _ in 0..60 {
        w.step(&g);
    }
    // (the asks of the steps alone: a pour asks generation itself)
    let mut again = 0;
    for s in 1..10 {
        g.epoch = s;
        rain(&mut w, &g);
        let before = g.asked.get();
        for _ in 0..60 {
            w.step(&g);
        }
        again += g.asked.get() - before;
    }
    // (the dry half is asked once as the water reaches it; before, every awake column every moment: 25,440)
    assert!(again <= (side * side / 2) as usize, "{again} asks over nine moments' steps for {} awake columns", side * side);
}

/// A strike's melt laid as the pool it ends as (`pour_pool`, ADR 0390) against the same melt poured on the floor's middle
/// and left to flow (the slow way, the reference): a stepped bowl, every unit in it, one level, the same within a
/// tenth of a block, nothing awake and nothing moving a second later. One that would reach past the bowl, or onto
/// water, or lie as a film, is refused with nothing poured.
#[test]
fn a_pool_laid_at_once_is_the_pool_that_flows() {
    let n = 21;
    let mut g = Box3::new(n, n, 12);
    g.fill(0..n, 0..n, 0..10, true);
    for (x, y) in (0..n).flat_map(|x| (0..n).map(move |y| (x, y))) {
        let r2 = (x - 10).pow(2) + (y - 10).pow(2);
        if r2 < 81 {
            g.fill(x..x + 1, y..y + 1, (1 + r2 / 9).min(10)..10, false);
        }
    }
    let lava = crate::fluids::FLUIDS.now().kind("lava").unwrap();
    let units = 200 * U + 7;
    let inside = |c: Col| (c.i() - 10).pow(2) + (c.j() - 10).pow(2) < 81;
    let levels = |w: &Liquids| -> Vec<i64> { w.all().iter().flat_map(|c| w.column(c.0).unwrap().filter(|n| n.water > 0).map(|n| n.surface()).collect::<Vec<_>>()).collect() };
    let mut laid = Liquids::default();
    assert!(laid.pour_pool(&g, col(10, 10), 1, units, lava, inside));
    let at = levels(&laid);
    assert!(at.len() > 40 && at.iter().max().unwrap() - at.iter().min().unwrap() <= 1, "one level: {at:?}");
    assert_eq!((laid.total_of(lava), laid.awake()), (units, 0), "every unit, asleep");
    for _ in 0..60 {
        laid.step(&g);
    }
    assert_eq!((levels(&laid), laid.awake()), (at.clone(), 0), "and it stays");
    // cooling, it freezes evenly: nothing has cause to flow, so a few columns at most are awake at a time (each unit that
    // froze woke its column, 2026-12-07: a scar's pool was awake whole until it was rock)
    let mut most = 0;
    for _ in 0..600 {
        if !laid.cool(&g, 1.0).is_empty() {
            break;
        }
        most = most.max(laid.awake());
        for _ in 0..60 {
            laid.step(&g);
        }
    }
    let froze = laid.froze.get(&lava).copied().unwrap_or(0);
    assert!(froze > 10 * U && most < at.len() / 4, "{most} of {} awake, {froze} units frozen", at.len());
    let mut flows = Liquids::default();
    assert!(flows.pour_kind(&g, col(10, 10), 1, units, lava));
    for _ in 0..60 * 600 {
        flows.step(&g);
    }
    let slow = levels(&flows);
    // (the pool's own level, the median: the flow leaves thin films on the ledges it ran over)
    let mid = |mut v: Vec<i64>| {
        v.sort_unstable();
        v[v.len() / 2] as f64 / U as f64
    };
    let (a, b) = (mid(at), mid(slow));
    assert!((a - b).abs() < 0.1, "laid at {a}, flowed to {b}");
    // poured over columns in its middle and then settled (a reshaping strike's): the same pool
    let mut w = Liquids::default();
    for (x, y) in (6..15).flat_map(|x| (6..15).map(move |y| (x, y))).filter(|&(x, y)| inside(col(x, y))) {
        w.pour_kind(&g, col(x, y), 1, units / 81 + (x == 6 && y == 6) as i64 * (units % 81), lava);
    }
    w.settle_at(&g, col(10, 10));
    let c = mid(levels(&w));
    assert!((c - a).abs() < 0.01 && w.total_of(lava) == units, "settled at {c}, laid at {a}");
    for _ in 0..60 {
        w.step(&g);
    }
    assert_eq!((mid(levels(&w)), w.awake()), (c, 0), "asleep");
    // with a lower hollow beside the bowl, a way to it a block under the pool's level: it runs there, it is not put there
    let mut h = Box3::new(40, n, 12);
    h.fill(0..40, 0..n, 0..12, true);
    h.fill(2..12, 5..15, 5..12, false);
    h.fill(12..16, 9..11, 5..12, false);
    h.fill(16..38, 2..19, 1..12, false);
    let mut w = Liquids::default();
    for (x, y) in (2..12).flat_map(|x| (5..15).map(move |y| (x, y))) {
        w.pour_kind(&h, col(x, y), 5, 2 * U, lava);
    }
    w.settle_at(&h, col(5, 10));
    assert!(w.column(col(5, 10)).unwrap().any(|n| n.water > U) && w.column(col(30, 10)).is_none_or(|mut n| n.all(|n| n.water == 0)) && w.awake() > 0, "still where it was poured, its way out awake");
    // too much for the bowl; a film; and a puddle on its floor
    let mut w = Liquids::default();
    assert!(!w.pour_pool(&g, col(10, 10), 1, 2 * U, lava, inside) && w.total_of(lava) == 0);
    assert!(!w.pour_pool(&g, col(10, 10), 1, 5000 * U, lava, inside) && w.total_of(lava) == 0);
    w.pour(&g, col(11, 10), 1, U);
    assert!(!w.pour_pool(&g, col(10, 10), 1, units, lava, inside) && w.total_of(lava) == 0);
}

/// What froze short of a block on a ledge that settling leaves dry is kept, not lost.
#[test]
fn settling_keeps_the_crust_of_what_ends_dry() {
    let lava = crate::fluids::FLUIDS.now().kind("lava").unwrap();
    let mut g = Box3::new(20, 20, 12);
    g.fill(0..20, 0..20, 0..12, true);
    g.fill(4..14, 4..14, 1..12, false);
    g.fill(14..15, 4..14, 3..12, false);
    let mut w = Liquids::default();
    for y in 4..14 {
        for x in 4..14 {
            w.pour_kind(&g, col(x, y), 1, if x < 13 { U } else { 3 * U }, lava);
        }
        w.pour_kind(&g, col(14, y), 3, U / 2, lava);
    }
    let ledge: Vec<u32> = (4..14).map(|y| *w.cols[&col(14, y)].iter().find(|&&a| w.nodes[a as usize].water > 0).unwrap()).collect();
    for a in &ledge {
        w.heat.get_mut(a).unwrap().solid = 7;
    }
    let crust = |w: &Liquids| w.heat.values().map(|h| h.solid).sum::<i64>() + w.crust.values().map(|c| c.1).sum::<i64>();
    let (had, units) = (crust(&w), w.total_of(lava));
    w.settle_at(&g, col(13, 8));
    assert!(ledge.iter().all(|&a| w.nodes[a as usize].water == 0 && !w.heat.contains_key(&a)), "the ledge ends dry and cold");
    assert_eq!((crust(&w), w.total_of(lava)), (had, units));
}

/// The awake list holds the nodes that are awake, no more and no less, through digs, builds, pours, sleep and what is
/// forgotten (`regap` and `remove` no longer walk it for every column).
#[test]
fn the_awake_list_is_the_nodes_awake() {
    let mut g = Box3::new(12, 12, 8);
    g.fill(0..12, 0..12, 0..3, true);
    let mut w = Liquids::default();
    let mut r = 7u32;
    let mut rnd = |n: i32| {
        r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (r >> 16) as i32 % n
    };
    for k in 0..600 {
        let (x, y, z) = (rnd(12), rnd(12), rnd(7));
        match rnd(3) {
            0 => drop(w.pour(&g, col(x, y), 3, (rnd(3) + 1) as i64 * U / 2)),
            m => {
                g.fill(x..x + 1, y..y + 1, z..z + 1, m == 1);
                w.regap(&g, col(x, y));
            }
        }
        for _ in 0..rnd(40) * (k % 5 == 0) as i32 {
            w.step(&g);
        }
        let mut list = w.awake.clone();
        list.sort_unstable();
        list.dedup();
        let mut want: Vec<u32> = w.cols.values().flatten().copied().filter(|&a| w.nodes[a as usize].quiet != u16::MAX).collect();
        want.sort_unstable();
        assert_eq!(list, want, "after {k}");
    }
}

/// A scar's lava pool on the 4 km planet (ADR 0351, docs/perf-debt.md "A scar's strike and its heat"): the flow's
/// step and the heat's second timed as the server runs them. By hand:
/// cargo test -p engine --profile play --lib a_scar_pools_cost -- --ignored --nocapture
#[test]
#[ignore]
fn a_scar_pools_cost() {
    let mut w = crate::world::World::baked(6144, crate::bodies::moon_columns(6144), 1337);
    let scar = crate::impact::scar(w.bodies[0].spawn, 757.0);
    w.add_scar(0, scar);
    for (col, m3) in crate::impact::scar_pool(&w, 0, &scar, 180_000.0) {
        let at = crate::impact::pour_column(&w, col);
        w.pour_melt(at, m3);
    }
    for s in 0..12 {
        let t = std::time::Instant::now();
        for _ in 0..20 {
            w.step_water();
        }
        let flow = t.elapsed().as_secs_f64() * 1000.0 / 20.0;
        let t = std::time::Instant::now();
        let made = w.cool_fluids(1.0, |_| false).len();
        let cool = t.elapsed().as_secs_f64() * 1000.0;
        println!("{{\"s\":{s},\"water_ms\":{flow:.2},\"cool_ms\":{cool:.1},\"hot\":{},\"stored\":{},\"made\":{made}}}", w.water.heat.len(), w.water.cols.len());
    }
}

/// A lava pool's heat stepped in turns, as the server does (`cool_turn`: a twentieth of the hot nodes a tick, each
/// still by the whole second, docs/perf-debt.md "A scar's strike and its heat"), is the once-a-second step's
/// (`cool`, the reference): exactly, every whole second, until a node freezes (a node's open sides go by its
/// neighbours' depths, which freezing changes, and the turns take the nodes in another order than the id order a
/// once-a-second step does); within 1 % in heat held and units frozen once it does.
#[test]
fn a_pools_heat_stepped_in_turns_is_the_once_a_second_steps() {
    let lava = crate::fluids::FLUIDS.now().kind("lava").unwrap();
    let pool = || {
        let mut g = Box3::new(6, 6, 8);
        g.fill(0..6, 0..6, 0..1, true);
        let mut w = stored(&g);
        for (x, y) in (0..6).flat_map(|x| (0..6).map(move |y| (x, y))) {
            assert!(w.pour_kind(&g, col(x, y), 1, 3 * U + (x * 6 + y) as i64 * 97, lava));
        }
        (g, w)
    };
    let ((ga, mut a), (gb, mut b)) = (pool(), pool());
    let (mut rock_a, mut rock_b) = (0, 0);
    let froze = |w: &Liquids| w.froze.get(&lava).copied().unwrap_or(0);
    // the sensible heat held, unit-degrees over the freeze point
    let held = |w: &Liquids| w.heat.iter().map(|(&i, h)| w.nodes[i as usize].water as f64 * (h.t - 1000.0)).sum::<f64>();
    // (at a time warp of 30, so it crusts)
    for s in 0..120 {
        rock_a += a.cool(&ga, 30.0).len();
        for k in 0..20 {
            rock_b += b.cool_turn(&gb, 30.0, k, 20).len();
        }
        if froze(&a) == 0 {
            assert_eq!((&a.heat, froze(&b)), (&b.heat, 0), "the heats after second {s}");
        }
    }
    let (fa, fb, ha, hb) = (froze(&a), froze(&b), held(&a), held(&b));
    eprintln!("once a second: {fa} units frozen, {rock_a} blocks, {ha:.4e} held; in turns: {fb}, {rock_b}, {hb:.4e}");
    assert!(fa > 0 && (fb as f64 / fa as f64 - 1.0).abs() < 0.01, "frozen {fa} once a second, {fb} in turns");
    assert!(ha > 0.0 && (hb / ha - 1.0).abs() < 0.01, "held {ha} once a second, {hb} in turns");
}

/// A field of `n` x `n` ice blocks on rock in air at `air` C (humidity `humid`), every one followed.
fn ice_field(n: i32, air: f64, humid: Option<f64>) -> (Box3, Liquids) {
    let mut g = Box3::new(n, n, 3);
    (g.air, g.humid) = ((air, ATM), humid);
    g.fill(0..n, 0..n, 0..2, true);
    let mut w = stored(&g);
    for (x, y) in (0..n).flat_map(|x| (0..n).map(move |y| (x, y))) {
        g.ice.push((x, y, 1));
        w.watch_ice(col(x, y), 1);
    }
    (g, w)
}

/// Ice thawed in turns (`cool_turn`: a share of the followed blocks a tick, each by the time since its last turn)
/// melts and sublimates what the once-a-second step does, within 1 %: in warm air and into dry freezing air.
#[test]
fn ice_thawed_in_turns_goes_as_the_once_a_second_step_does() {
    for (air, humid) in [(10.0, None), (-10.0, Some(0.2))] {
        let ((ga, mut a), (gb, mut b)) = (ice_field(7, air, humid), ice_field(7, air, humid));
        // (an hour: short of the 4,500 s a lone block in warm air takes)
        for _ in 0..60 {
            a.cool(&ga, 60.0);
            for k in 0..20 {
                b.cool_turn(&gb, 60.0, k, 20);
            }
        }
        // what went of the blocks followed and of those gone through
        let gone = |w: &Liquids| w.ice.values().map(|m| m.0).sum::<f64>() + (w.thawed.len() as i64 * U) as f64;
        let (ga_, gb_) = (gone(&a), gone(&b));
        eprintln!("air {air} C: once a second {ga_:.0} units gone, in turns {gb_:.0}");
        assert!(ga_ > 0.0 && (gb_ / ga_ - 1.0).abs() < 0.01, "air {air} C: {ga_} once a second, {gb_} in turns");
    }
}

/// L1 of the bug hunt (2026-12-03): every followed ice block was stepped each second, a 48-step bisection each in
/// freezing air with a humidity: a frozen winter's 10^4 blocks, or a base in Luna's polar ice, some 200 ms of a tick.
/// A tick's turn steps a bounded share of them, whatever their number.
#[test]
fn a_ticks_turn_of_ten_thousand_ice_blocks_steps_a_bounded_share() {
    let (g, mut w) = ice_field(100, -10.0, Some(0.2));
    let before = w.ice.clone();
    let t = std::time::Instant::now();
    w.cool_turn(&g, 1.0, 0, 20);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let stepped = w.ice.iter().filter(|(k, v)| before[*k] != **v).count();
    eprintln!("{} blocks followed: {stepped} stepped in a tick's turn, {ms:.1} ms", before.len());
    assert!(stepped > 0 && stepped <= ICE_SECOND.div_ceil(20), "{stepped} stepped in one turn");
}
