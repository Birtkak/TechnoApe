use super::*;
use crate::world::Solid;

fn world() -> World {
    World::new(768, crate::bodies::moon_columns(768), 1)
}

/// A flat pad at the spawn: stone under layer `top`, air from it eight up, 13 x 13 columns. The cell `di`, `dj`
/// from the middle, `dz` over the stone.
fn pad(w: &mut World) -> impl Fn(i32, i32, i32) -> Block {
    let b = w.bodies[0].clone();
    let (f, i, j) = b.locate(b.spawn);
    let (f, i, j) = (f as u8, i as i32, j as i32);
    let top = b.first_air(b.col_height(f, i, j));
    let cell = move |di: i32, dj: i32, dz: i32| Block { body: 0, face: f, pos: IVec3::new(i + di, j + dj, top + dz) };
    for di in -6..=6 {
        for dj in -6..=6 {
            for dz in -3..40 {
                w.set_block(cell(di, dj, dz), if dz < 0 { BLOCKS.id("stone") } else { AIR });
            }
            w.regap(cell(di, dj, 0));
        }
    }
    cell
}

fn calm(_: &World, _: Block) -> (f64, DVec3) {
    (0.0, DVec3::ZERO)
}

/// Terra's air: 21 % oxygen.
fn terra(_: &World, _: Block) -> f64 {
    0.2095
}

/// Ticks from `from` for `secs` seconds in Terra's air; the edits made.
fn run(f: &mut Fires, w: &mut World, from: u64, secs: f64, air: &dyn Fn(&World, Block) -> (f64, DVec3)) -> Vec<(Block, u16, u16)> {
    breathing(f, w, from, secs, air, &terra)
}

/// `run` in air of `breath`'s oxygen.
fn breathing(f: &mut Fires, w: &mut World, from: u64, secs: f64, air: &dyn Fn(&World, Block) -> (f64, DVec3), breath: &dyn Fn(&World, Block) -> f64) -> Vec<(Block, u16, u16)> {
    let mut out = Vec::new();
    for t in from..from + (secs * crate::net::TICK_HZ) as u64 {
        out.extend(f.step(w, 7, t, air, breath));
    }
    out
}

/// No fire without oxygen (bugs/2026-11-29_15-25-59): a log alight in air of under `MIN_O2` (Luna's none, Mars's 0.2 %)
/// goes out within its first second, the log left, and the leaves on it never catch; in Terra's air the same log burns.
#[test]
fn a_fire_without_oxygen_goes_out_and_spreads_nowhere() {
    for (o2, burns) in [(0.0, false), (0.002, false), (0.13, false), (0.2095, true)] {
        let mut w = world();
        let cell = pad(&mut w);
        let (log, leaves) = (cell(0, 0, 0), cell(0, 0, 1));
        w.set_block(log, BLOCKS.id("log"));
        w.set_block(leaves, BLOCKS.id("oak leaves"));
        let mut f = Fires::default();
        f.light(&mut w, log, 7, 0);
        let air = move |_: &World, _: Block| o2;
        breathing(&mut f, &mut w, 0, 5.0, &calm, &air);
        if burns {
            assert!(f.get(log).is_some(), "in Terra's air the log burns");
        } else {
            assert_eq!((w.block(log), w.block(leaves), f.len()), (BLOCKS.id("log"), BLOCKS.id("oak leaves"), 0), "{o2} oxygen: out, the log and the leaves left");
        }
    }
}

#[test]
fn fire_spreads_to_leaves_beside_it_and_never_to_stone() {
    let mut w = world();
    let cell = pad(&mut w);
    let (log, leaves, stone) = (cell(0, 0, 0), cell(1, 0, 0), cell(-1, 0, 0));
    w.set_block(log, BLOCKS.id("log"));
    w.set_block(leaves, BLOCKS.id("oak leaves"));
    w.set_block(stone, BLOCKS.id("stone"));
    let mut f = Fires::default();
    assert!(!f.light(&mut w, log, 7, 0).is_empty());
    assert!(f.get(log).is_some());
    let edits = run(&mut f, &mut w, 0, 30.0, &calm);
    assert!(f.news.contains(&(leaves, true)), "the leaves catch: {:?}", f.news);
    assert!(!edits.iter().any(|e| e.0 == stone), "stone never burns");
    assert_eq!(w.block(stone), BLOCKS.id("stone"));
}

#[test]
fn a_log_burns_out_to_ash_and_leaves_to_air_in_about_their_time() {
    let mut w = world();
    let cell = pad(&mut w);
    let (log, leaves) = (cell(0, 0, 0), cell(4, 0, 0));
    w.set_block(log, BLOCKS.id("log"));
    w.set_block(leaves, BLOCKS.id("oak leaves"));
    let mut f = Fires::default();
    f.light(&mut w, log, 7, 0);
    f.light(&mut w, leaves, 7, 0);
    let secs = |b: Block| BLOCKS.get(BLOCKS.id(if b == log { "log" } else { "oak leaves" })).unwrap().burns as f64;
    run(&mut f, &mut w, 0, 0.7 * secs(leaves), &calm);
    assert!(f.get(leaves).is_some(), "leaves still burn at 0.7 of their time");
    run(&mut f, &mut w, (0.7 * secs(leaves) * 20.0) as u64, 0.7 * secs(leaves), &calm);
    assert_eq!(w.block(leaves), AIR, "leaves burnt out to air by 1.4 of their time");
    run(&mut f, &mut w, (1.4 * secs(leaves) * 20.0) as u64, 0.7 * secs(log) - 1.4 * secs(leaves), &calm);
    assert!(f.get(log).is_some(), "a log still burns at 0.7 of its {} s", secs(log));
    run(&mut f, &mut w, (0.7 * secs(log) * 20.0) as u64, 0.7 * secs(log), &calm);
    assert_eq!(w.block(log), BLOCKS.id("ash"), "a log burnt out to ash by 1.4 of its time");
    assert!(f.is_empty());
}

#[test]
fn water_beside_a_fire_puts_it_out_and_gives_the_fuel_back() {
    let mut w = world();
    let cell = pad(&mut w);
    let log = cell(0, 0, 0);
    w.set_block(log, BLOCKS.id("log"));
    let mut f = Fires::default();
    f.light(&mut w, log, 7, 0);
    run(&mut f, &mut w, 0, 2.0, &calm);
    assert!(f.get(log).is_some());
    let water = crate::fluids::FLUIDS.now().kind("water").unwrap();
    let side = cell(1, 0, 0);
    let World { bodies, edits, water: l, sky, time, .. } = &mut w;
    let g = Solid::at(bodies, edits, sky, *time);
    assert!(l.pour_kind(&g, World::col(side), side.pos.z, crate::liquid::U, water));
    let edits = run(&mut f, &mut w, 40, 1.5, &calm);
    assert_eq!(w.block(log), BLOCKS.id("log"), "doused: {edits:?}");
    assert!(f.is_empty());
}

#[test]
fn rain_puts_out_a_fire_open_to_the_sky_and_not_one_under_a_roof() {
    let mut w = world();
    let cell = pad(&mut w);
    let (open, roofed) = (cell(-3, 0, 0), cell(3, 0, 0));
    w.set_block(open, BLOCKS.id("log"));
    w.set_block(roofed, BLOCKS.id("log"));
    w.set_block(cell(3, 0, 3), BLOCKS.id("stone"));
    let mut f = Fires::default();
    f.light(&mut w, open, 7, 0);
    f.light(&mut w, roofed, 7, 0);
    let rain = |_: &World, _: Block| (10.0, DVec3::ZERO);
    run(&mut f, &mut w, 0, 30.0, &rain);
    assert_eq!(w.block(open), BLOCKS.id("log"), "a quarter of a chance a second in 10 mm/h: out in 30 s");
    assert!(f.get(roofed).is_some(), "the roof keeps the rain off");
}

#[test]
fn the_same_seed_and_ticks_burn_the_same() {
    let burn = || {
        let mut w = world();
        let cell = pad(&mut w);
        for di in -4..=4 {
            for dz in 0..3 {
                w.set_block(cell(di, 0, dz), BLOCKS.id(if dz == 0 { "log" } else { "oak leaves" }));
            }
        }
        let mut f = Fires::default();
        f.light(&mut w, cell(0, 0, 0), 7, 0);
        let wind = |_: &World, _: Block| (0.0, DVec3::X * 5.0);
        (run(&mut f, &mut w, 0, 40.0, &wind), f.news)
    };
    let (a, b) = (burn(), burn());
    assert!(a.1.len() > 10, "it spreads: {}", a.1.len());
    assert_eq!(a, b);
}

#[test]
fn no_more_than_the_cap_burn_at_once() {
    let mut w = world();
    let cell = pad(&mut w);
    let mut f = Fires::default();
    let mut lit = 0;
    for dz in 0..20 {
        for di in -6..=6 {
            for dj in -6..=6 {
                w.set_block(cell(di, dj, dz), BLOCKS.id("planks"));
                lit += f.light(&mut w, cell(di, dj, dz), 7, 0).len();
            }
        }
    }
    assert_eq!((lit, f.len()), (CAP, CAP), "of {} planks", 20 * 13 * 13);
    let t0 = std::time::Instant::now();
    run(&mut f, &mut w, 0, 5.0, &calm);
    eprintln!("{} cells burning: {:.3} ms a tick", f.len(), t0.elapsed().as_secs_f64() * 1000.0 / 100.0);
    assert!(f.len() <= CAP);
}

/// The review: a cell water put out does not catch again for `DAMP` ticks, then can.
#[test]
fn a_doused_cell_stays_out_for_a_while() {
    let mut w = world();
    let cell = pad(&mut w);
    let log = cell(0, 0, 0);
    w.set_block(log, BLOCKS.id("log"));
    let mut f = Fires::default();
    f.light(&mut w, log, 7, 0);
    let water = crate::fluids::FLUIDS.now().kind("water").unwrap();
    let side = cell(1, 0, 0);
    let World { bodies, edits, water: l, sky, time, .. } = &mut w;
    let g = Solid::at(bodies, edits, sky, *time);
    assert!(l.pour_kind(&g, World::col(side), side.pos.z, crate::liquid::U, water));
    run(&mut f, &mut w, 0, 1.5, &calm);
    assert_eq!(w.block(log), BLOCKS.id("log"), "doused");
    assert!(f.light(&mut w, log, 7, 30).is_empty(), "damp: it does not catch at once");
    assert!(!f.light(&mut w, log, 7, 30 + DAMP).is_empty(), "dry again after DAMP ticks");
}

/// The review: a door's half catching takes the other half with it, as a dig does.
#[test]
fn a_doors_two_halves_burn_together() {
    let mut w = world();
    let cell = pad(&mut w);
    w.set_block(cell(0, 0, 0), BLOCKS.id("wooden door"));
    w.set_block(cell(0, 0, 1), BLOCKS.id("wooden door top"));
    let mut f = Fires::default();
    let lit = f.light(&mut w, cell(0, 0, 0), 7, 0);
    assert_eq!(lit.len(), 2, "{lit:?}");
    assert_eq!((f.get(cell(0, 0, 0)).is_some(), f.get(cell(0, 0, 1)).is_some()), (true, true));
}

/// The review: fire blocks over the cap in a loaded world go out at the first step; under it they burn out.
#[test]
fn fire_blocks_over_the_cap_go_out_and_the_rest_burn_out() {
    let mut w = world();
    let cell = pad(&mut w);
    let mut n = 0;
    for dz in 0..20 {
        for di in -6..=6 {
            for dj in -6..=6 {
                w.set_block(cell(di, dj, dz), id());
                n += 1;
            }
        }
    }
    let mut f = Fires::default();
    let out = f.step(&mut w, 7, 0, &calm, &terra);
    assert_eq!((f.len(), out.len()), (CAP, n - CAP));
    run(&mut f, &mut w, 1, 2.0 * LOADED_S, &calm);
    assert!(f.is_empty(), "{} still burn", f.len());
}

#[test]
fn a_burning_cell_warms_who_stands_by_it() {
    let mut w = world();
    let cell = pad(&mut w);
    let log = cell(0, 0, 0);
    w.set_block(log, BLOCKS.id("log"));
    let eye = w.block_centre(cell(2, 0, 1));
    let cold = w.felt(eye, Some(10.0)).temp;
    Fires::default().light(&mut w, log, 7, 0);
    let warm = w.felt(eye, Some(10.0)).temp;
    eprintln!("two metres from a burning log: {cold:.1} -> {warm:.1} C");
    assert!(warm - cold > 3.0 && warm < 80.0, "{cold} -> {warm}");
}

/// bugs/2026-11-29_15-09-43, 15-09-54: a fire is flames on the block that burns, not a block of its own. A log set
/// alight stays a log, burning (`Fires::get`, `World::fires`, what the clients are told and the felt rays see), and
/// the world is told it caught (`news`); burnt out it is ash and the world forgets it.
#[test]
fn a_burning_log_stays_a_log_with_the_fire_on_it() {
    let mut w = world();
    let cell = pad(&mut w);
    let log = cell(0, 0, 0);
    w.set_block(log, BLOCKS.id("log"));
    let mut f = Fires::default();
    assert_eq!(f.light(&mut w, log, 7, 0), vec![log]);
    assert_eq!((w.block(log), f.get(log).is_some(), w.fires.contains(&log)), (BLOCKS.id("log"), true, true), "a log, burning");
    assert_eq!(std::mem::take(&mut f.news), vec![(log, true)]);
    assert!(f.light(&mut w, log, 7, 1).is_empty(), "a burning cell is not lit again");
    let edits = run(&mut f, &mut w, 0, 2.0 * BLOCKS.get(BLOCKS.id("log")).unwrap().burns as f64, &calm);
    assert_eq!(edits, vec![(log, BLOCKS.id("log"), BLOCKS.id("ash"))], "the one edit: burnt out to ash");
    assert_eq!((f.news.as_slice(), w.fires.contains(&log)), ([(log, false)].as_slice(), false));
}

/// ADR 0326: the air at rest the near gas takes, and a fire breathes, is the world's whole air once the server sets
/// it (`World::gases`): half the oxygen burnt to CO2, half the oxygen at rest; none set, the row's.
#[test]
fn the_air_at_rest_is_the_worlds_whole_air() {
    use crate::gas::{amb, CO2, O2};
    let mut w = world();
    let c = crate::liquid::Col::new(0, 0, 10, 10);
    let row = amb(&w.ground(), c, 0).expect("Terra has air").m;
    let mut a = crate::atmos::Atmos::new(&crate::bodies::BODIES[0].gases.unwrap(), 1e8, 19.62);
    a.burn(a.kg0[O2] / 2.0);
    w.gases = vec![Some(a.gases())];
    let live = amb(&w.ground(), c, 0).unwrap().m;
    let o2 = live[O2] as f64 / row[O2] as f64;
    assert!((o2 - 0.5).abs() < 0.01 && live[CO2] > 100 * row[CO2], "{row:?} -> {live:?}");
}
