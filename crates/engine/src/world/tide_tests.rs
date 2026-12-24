//! The sea that follows its water (`tide`).
use super::tide::*;
use super::*;
use crate::liquid::Ground;

fn world() -> World {
    World::with_grid(1536, 32, 5, Some(crate::bake::shared(5, 1536)), None, 0.0, GENERATION)
}

/// A gentle shore: a dry column whose ground stands a layer or two over the sea in a patch of the same, the sea within a few steps.
fn shore(w: &World) -> Col {
    let (b, g) = (&w.bodies[0], w.ground());
    let sea = b.sea.unwrap();
    for f in 0..6u8 {
        for i in (40..b.n - 40).step_by(7) {
            for j in (40..b.n - 40).step_by(7) {
                let low = |i: i32, j: i32| (1.0..2.5).contains(&(b.first_air(b.col_height(f, i, j)) as f64 - sea)) && b.land_water(f, i, j).is_none();
                if (-4..=4).all(|x| (-4..=4).all(|y| low(i + x, j + y))) && (5..16).any(|d| [(d, 0), (-d, 0), (0, d), (0, -d)].iter().any(|(x, y)| b.open_water(f, i + x, j + y) && b.land_water(f, i + x, j + y).is_none())) {
                    let c = Col::new(0, f, i, j);
                    if (-4..=4).all(|x| (-4..=4).all(|y| g.gaps(Col::new(0, f, i + x, j + y)).len() == 1)) {
                        println!("a shore: at={:?}, body 0 of seed 5", b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5));
                        return c;
                    }
                }
            }
        }
    }
    panic!("no such shore on seed 5");
}

fn at(c: Col, x: i32, y: i32, z: i32) -> Block {
    Block { body: 0, face: c.face(), pos: IVec3::new(c.i() + x, c.j() + y, z) }
}

fn wet(w: &World, b: Block) -> bool {
    w.water.surface_kept(&w.ground(), World::col(b), b.pos.z as f64 + 0.5, &mut FxMap::default()).is_some()
}

fn build(w: &mut World, b: Block, m: u16) {
    w.set_block(b, m);
    w.regap(b);
}

fn rise(w: &mut World, to: i32) {
    let cols = w.built_low(0, to);
    w.store_low(0, to, &cols);
    w.move_tide(0, to);
}

fn settle(w: &mut World) {
    for _ in 0..4000 {
        w.step_water();
        if w.water.awake() == 0 {
            return;
        }
    }
}

#[test]
fn the_basin_gives_every_level_its_water_and_back() {
    let b = Basin::of(&world().bodies[0]).unwrap();
    let (lo, hi) = (LOWEST * STEPS_A_LAYER, HIGHEST * STEPS_A_LAYER);
    assert_eq!(b.units(0), 0);
    for k in lo..hi {
        assert!(b.units(k + 1) > b.units(k), "step {k}");
        assert_eq!(b.step_of(b.units(k)), k);
    }
    // the open sea alone is over half the planet: a layer up is that much water at least
    let a = 4.0 * std::f64::consts::PI * 978f64.powi(2);
    let layer = b.units(STEPS_A_LAYER) as f64 / U as f64 / a;
    assert!((0.4..1.1).contains(&layer), "{layer} m over the whole planet a layer");
    // it holds still for the air's to and fro, goes a step at a time when near, and gets there
    assert_eq!((b.next(0, b.units(1) / 2), b.next(0, -b.units(1) / 2), b.next(0, b.units(1))), (0, 0, 1));
    for to in [40, -90, i32::MAX] {
        let units = if to == i32::MAX { i64::MAX / 2 } else { b.units(to) };
        let (mut k, mut n) = (0, 0);
        while b.next(k, units) != k {
            (k, n) = (b.next(k, units), n + 1);
            assert!(n < 100);
        }
        assert_eq!(k, to.min(hi));
    }
}

/// The sea comes two layers up a shore and goes again: no block of the ground changes, the low ground fills, a shut room there
/// stays dry till its wall is broken, and every unit is counted.
#[test]
fn a_rising_sea_floods_the_shore_but_not_a_shut_room() {
    let mut w = world();
    let c = shore(&w);
    let z = w.bodies[0].first_air(w.bodies[0].col_height(c.face(), c.i(), c.j()));
    let patch = |w: &World| (-4..=4).flat_map(|x| (-4..=4).flat_map(move |y| (-6..8).map(move |k| (x, y, k)))).map(|(x, y, k)| w.generated_block(at(c, x, y, z + k))).collect::<Vec<_>>();
    let ground = patch(&w);
    let stone = BLOCKS.id("stone");
    // a stone box of 5 x 5 round 3 x 3 of air, its floor laid too, so every column of it is built on
    for (x, y) in (-2..=2).flat_map(|x: i32| (-2..=2).map(move |y: i32| (x, y))) {
        for k in -3..6 {
            let wall = x.abs() == 2 || y.abs() == 2 || k < 0 || k == 5;
            build(&mut w, at(c, x, y, z + k), if wall { stone } else { crate::blocks::AIR });
        }
    }
    settle(&mut w);
    let counted = w.water.counted();
    let out = at(c, 4, 0, z);
    assert!(!wet(&w, out) && !wet(&w, at(c, 0, 0, z)));
    let mut to = 0;
    while to < 4 * STEPS_A_LAYER {
        to += 4;
        rise(&mut w, to);
        settle(&mut w);
    }
    assert_eq!(w.bodies[0].sea_level(), Some(w.bodies[0].sea.unwrap() + 4.0));
    assert!(wet(&w, out), "the low ground beside it fills");
    assert!(!wet(&w, at(c, 0, 0, z)), "the shut room stays dry");
    assert_eq!(w.water.counted(), counted, "every unit counted");
    assert_eq!(patch(&w), ground, "no block of the ground changed");
    build(&mut w, at(c, 2, 0, z), crate::blocks::AIR);
    settle(&mut w);
    assert!(wet(&w, at(c, 0, 0, z)), "a hole in its wall lets it in");
    assert_eq!(w.water.counted(), counted);
    while to > 0 {
        to -= 4;
        rise(&mut w, to);
        settle(&mut w);
    }
    assert!(!wet(&w, out), "the shore is dry again");
    assert_eq!(w.water.counted(), counted);
}

/// The ice on the sea goes up and down with it.
#[test]
fn sea_ice_floats_on_its_sea() {
    let mut w = world();
    let b = w.bodies[0].clone();
    let n = b.n;
    let (f, i, j, was) = (0..6u8)
        .flat_map(|f| (0..n).step_by(16).flat_map(move |i| (0..n).step_by(16).map(move |j| (f, i, j))))
        .find_map(|(f, i, j)| b.ice_sheet(f as usize, i, j).filter(|p| p.0 == b.sea.unwrap().floor() as i32 && b.first_air(b.col_height(f, i, j)) < p.0 - 6).map(|p| (f, i, j, p)))
        .expect("a frozen sea on seed 5");
    let top = |w: &World| w.bodies[0].col_plants(f, i, j).last().copied();
    let cell = |z: i32| Block { body: 0, face: f, pos: IVec3::new(i, j, z) };
    assert_eq!(top(&w), Some(was));
    w.move_tide(0, 3 * STEPS_A_LAYER);
    assert_eq!(top(&w), Some((was.0 + 3, was.1)));
    assert_eq!((w.block(cell(was.0)), w.block(cell(was.0 + 3))), (crate::blocks::AIR, was.1));
    w.move_tide(0, 0);
    assert_eq!(top(&w), Some(was));
}

/// What a client draws of the sea lies at its level: the chunk of it, and none of the old one's.
#[test]
fn the_sea_is_drawn_at_its_level() {
    let mut w = world();
    let sea = w.bodies[0].sea.unwrap();
    let key = |z: f64| Key { body: 0, face: 0, level: 0, pos: IVec3::new(3, 3, (z.floor() as i32).div_euclid(CS)) };
    assert_eq!(sea_cell(&w.bodies[0], key(sea)), Some(sea.floor() as i32));
    w.move_tide(0, -40 * STEPS_A_LAYER);
    assert_eq!(sea_cell(&w.bodies[0], key(sea)), None);
    assert_eq!(sea_cell(&w.bodies[0], key(sea - 40.0)), Some(sea.floor() as i32 - 40));
}

/// A column stored under the ice, as beside a hole somebody dug in it, has the gaps the ice leaves as it floats up.
#[test]
fn stored_water_under_the_ice_follows_it() {
    let mut w = world();
    let b = w.bodies[0].clone();
    let n = b.n;
    let z = b.sea.unwrap().floor() as i32;
    let ice = |f: u8, i: i32, j: i32| b.ice_sheet(f as usize, i, j).is_some_and(|p| p.0 == z) && b.first_air(b.col_height(f, i, j)) < z - 6;
    let (f, i, j) = (0..6u8)
        .flat_map(|f| (8..n - 8).step_by(16).flat_map(move |i| (8..n - 8).step_by(16).map(move |j| (f, i, j))))
        .find(|&(f, i, j)| (-2..=2).all(|x| (-2..=2).all(|y| ice(f, i + x, j + y))))
        .unwrap();
    build(&mut w, Block { body: 0, face: f, pos: IVec3::new(i, j, z) }, crate::blocks::AIR);
    settle(&mut w);
    let counted = w.water.counted();
    for to in 1..=STEPS_A_LAYER {
        rise(&mut w, to);
        settle(&mut w);
    }
    let g = w.ground();
    for c in w.water.reached(0, i64::MAX) {
        let mut have: Vec<(i32, i32)> = w.water.column(c).unwrap().map(|n| (n.floor, n.ceil)).collect();
        have.dedup();
        assert_eq!(have, g.gaps(c), "column {c:?}");
    }
    assert!(w.water.stored() > 0 && w.water.counted() == counted, "{} stored, {} for {counted}", w.water.stored(), w.water.counted());
}

/// Low in its cell the sea is drawn over every column it stands on (over the cell's middle the columns whose block holds it are left
/// out by their cells).
#[test]
fn a_sea_low_in_its_cell_is_drawn_on_all_it_floods() {
    let mut w = world();
    let c = shore(&w);
    let (x, y) = (c.i().div_euclid(CS), c.j().div_euclid(CS));
    for to in [9, 12, 13, 17, 20] {
        rise(&mut w, to);
        let b = &w.bodies[0];
        let z = b.sea_level().unwrap().floor() as i32;
        let key = Key { body: 0, face: c.face(), level: 0, pos: IVec3::new(x, y, z.div_euclid(CS)) };
        let drawn: i32 = sea_quads(b, key, &[], &Gen::Empty).iter().map(|q| ((q[0] >> 18 & 31) + 1) as i32 * ((q[0] >> 23 & 31) + 1) as i32).sum();
        let wet = (0..CS * CS).filter(|k| {
            let (i, j) = (x * CS + k % CS, y * CS + k / CS);
            b.sea_top(c.face(), i, j).is_some() && b.first_air(b.col_height(c.face(), i, j)) <= z && !b.land_water(c.face(), i, j).is_some_and(|w| w.0 > b.sea_level().unwrap())
        });
        assert_eq!(drawn, wet.count() as i32, "at step {to}");
    }
}
