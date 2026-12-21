use super::*;
use crate::liquid::Ground;

/// A column's gaps follow the terrain and its edits: generated ground is solid up to the surface, a dug
/// hollow under it is a closed gap, a placed block splits the open air.
#[test]
fn gaps_follow_terrain_and_edits() {
    let mut w = World::with_grid(1536, 512, 1337, None, None, 0.0, 0);
    let b0 = Block { body: 0, face: 2, pos: IVec3::new(700, 700, 0) };
    let c = World::col(b0);
    let zs = w.ground().gen_floor(c);
    assert_eq!(w.generated_block(Block { pos: IVec3::new(700, 700, zs - 1), ..b0 }) != AIR, true);
    assert_eq!(w.generated_block(Block { pos: IVec3::new(700, 700, zs), ..b0 }), AIR);
    assert_eq!(w.ground().gaps(c), vec![(zs, OPEN)]);
    for z in [zs - 6, zs - 5] {
        w.set_block(Block { pos: IVec3::new(700, 700, z), ..b0 }, AIR);
    }
    w.set_block(Block { pos: IVec3::new(700, 700, zs + 3), ..b0 }, BLOCKS.id("stone"));
    assert_eq!(w.ground().gaps(c), vec![(zs - 6, zs - 4), (zs, zs + 3), (zs + 4, OPEN)]);
}

/// A ground that keeps its columns' gaps (`Solid::kept`, `cool_fluids_turn`'s) answers as one that makes them at
/// every ask (the reference): columns with edits dug and placed in them, each asked several times in a shuffled order.
#[test]
fn kept_gaps_are_the_made_ones() {
    let mut w = World::with_grid(1536, 512, 1337, None, None, 0.0, 0);
    let col = |k: i32| Col::new(0, 2, 700 + k % 7, 700 + k / 7);
    for k in 0..49 {
        let c = col(k);
        let zs = w.ground().gen_floor(c);
        for d in 0..k % 5 {
            let b = Block { body: 0, face: 2, pos: IVec3::new(c.i(), c.j(), zs - 2 - 3 * d) };
            w.set_block(b, AIR);
            w.set_block(Block { pos: b.pos + IVec3::Z * (4 + 3 * d + k % 3), ..b }, BLOCKS.id("stone"));
        }
    }
    let made = w.ground();
    let mut kept = w.ground();
    kept.kept = Some(Default::default());
    for n in 0..49 * 4 {
        let c = col((n * 31) % 49);
        assert_eq!(kept.gaps(c), made.gaps(c), "ask {n}, {c:?}");
    }
    assert_eq!(kept.kept.as_ref().unwrap().borrow().len(), 49, "every column kept once");
}

/// The sea: a low column is water up to sea level from generation, and a point in it is under water.
#[test]
fn the_sea_is_generated_where_the_ground_is_low() {
    let mut w = World::with_grid(1536, 512, 1337, None, None, 0.0, 0);
    let b = &w.bodies[0];
    // find a low column on face 2
    let (i, j) = (0..b.n).step_by(7).flat_map(|i| (0..b.n).step_by(7).map(move |j| (i, j))).find(|&(i, j)| b.height(b.dir(2, i as f64 + 0.5, j as f64 + 0.5)) < b.radius - 10.0).unwrap();
    let d = b.dir(2, i as f64 + 0.5, j as f64 + 0.5);
    let sea = b.sea.unwrap();
    let c = Col::new(0, 2, i, j);
    let (lo, hi) = w.ground().generated(c);
    assert!(lo < hi && hi == (sea * U as f64) as i64, "{lo} {hi} {}", sea * U as f64);
    let p = b.dir(2, i as f64 + 0.5, j as f64 + 0.5) * (b.layer_r(lo as f64 / U as f64) + 1.0);
    let r = w.water_surface(p).expect("under the sea");
    assert!((r - b.layer_r(sea)).abs() < 1e-3, "the surface at {r}"); // a unit is 0.1 mm
    assert!((r - (b.radius - SEA_DEPTH)).abs() < BLOCK, "the sea {r} within a block of its depth");
    assert_eq!(w.water_surface(p.normalize() * (b.radius + 5.0)), None);
    // the moon has no sea
    assert!(w.bodies[1].sea.is_none());
    // it stands still: no tide, whatever Luna and the sun do
    for t in [480.7, 9000.0, 1.0e6] {
        w.time = t;
        assert_eq!((w.ground().generated(c), w.water_surface(p)), ((lo, hi), Some(r)), "the sea moved by {t} s");
    }
}

/// The standard planet is about OCEAN sea, the spawn is on land, and its ground stays within AMP.
#[test]
fn continents_leave_the_chosen_share_to_the_sea() {
    for seed in [1, 1337] {
        let w = World::with_grid(12288, 512, seed, None, None, 0.0, 0);
        let b = &w.bodies[0];
        let sea = b.layer_r(b.sea.unwrap());
        let hs: Vec<f64> = lattice(20000).map(|d| b.height(d)).collect();
        let wet = hs.iter().filter(|h| **h < sea).count() as f64 / hs.len() as f64;
        assert!((wet - OCEAN).abs() < 0.06, "seed {seed}: {wet:.3} of the surface is sea");
        assert!(hs.iter().all(|h| (h - b.radius).abs() < AMP));
        let top = hs.iter().cloned().fold(f64::MIN, f64::max) - sea;
        assert!(top > 25.0, "seed {seed}: the highest ground is {top:.1} m over the sea");
        assert!(b.height(b.spawn) > sea + 2.0);
    }
}

/// Buckets poured into the planet's sea: the wave stays local (the edge of what is stored is open
/// sea), dies down, and nothing stays stored; every unit is counted.
#[test]
fn a_bucket_in_the_sea_stays_local() {
    let mut w = World::with_grid(1536, 512, 1, None, None, 0.0, 0);
    let b = &w.bodies[0];
    let (i, j) = (0..b.n).step_by(2).flat_map(|i| (0..b.n).step_by(2).map(move |j| (i, j))).find(|&(i, j)| b.height(b.dir(2, i as f64 + 0.5, j as f64 + 0.5)) < b.radius - 7.0).unwrap();
    let c = Col::new(0, 2, i, j);
    let (_, hi) = w.ground().generated(c);
    let World { bodies, edits, water, time, .. } = &mut w;
    assert!(water.pour(&Solid::at(bodies, edits, *time), c, (hi / U) as i32, 4 * U));
    let mut peak = 0;
    for _ in 0..60 * 30 {
        w.step_water();
        peak = peak.max(w.water.stored());
    }
    assert!(peak < 400, "{peak} columns stored");
    assert_eq!((w.water.stored(), w.water.counted()), (0, 4 * U));
}

/// ADR 0236 stage 1 (generation 21): a block placed in the sea displaces its water into the gap over it and on into
/// the neighbours, none booked to the sea's account (0071's rule booked the part under the sea's level): right after
/// the placing every unit is in stored water, and once settled none stands on the block as a puddle over the sea.
#[test]
fn a_block_placed_in_the_sea_books_nothing_and_leaves_no_puddle() {
    let mut w = World::with_grid(1536, 512, 1, None, None, 0.0, GENERATION);
    let b = &w.bodies[0];
    let (i, j) = (0..b.n).step_by(2).flat_map(|i| (0..b.n).step_by(2).map(move |j| (i, j))).find(|&(i, j)| b.height(b.dir(2, i as f64 + 0.5, j as f64 + 0.5)) < b.radius - 7.0).unwrap();
    let c = Col::new(0, 2, i, j);
    let (lo, hi) = w.ground().generated(c);
    // (the layer the sea's surface is in: 0071 booked the part of it under the surface)
    let z = (hi / U) as i32;
    let at = Block { body: 0, face: 2, pos: IVec3::new(i, j, z) };
    w.set_block(at, BLOCKS.id("stone"));
    w.regap(at);
    assert_eq!((w.water.sea_extra, w.water.total() - w.water.generated_total()), (0, 0), "nothing booked: the displaced water is stored ({lo}..{hi})");
    for _ in 0..60 * 30 {
        w.step_water();
    }
    assert_eq!(w.water.counted(), 0, "settled, every unit counted");
    let over: i64 = w.water.column(c).map_or(0, |ns| ns.filter(|n| n.floor > z).map(|n| n.water).sum());
    let gen_over = (hi - (z as i64 + 1) * U).max(0);
    assert!((over - gen_over).abs() <= U / 16, "{over} units over the block, the sea's {gen_over}");
}

/// A block placed in the sea, at the surface and on the bed, then dug again (the developer, 2026-11-12: "water also
/// behaved weird when you placed blocks inside it", ADR 0071): the water it pushes out is counted, none stands on the
/// block, and once dug the sea closes over the column again, as generation has it.
#[test]
fn a_block_placed_in_the_sea_and_dug_leaves_the_sea_as_it_was() {
    let mut w = World::with_grid(1536, 512, 1, None, None, 0.0, 0);
    let b = &w.bodies[0];
    let (i, j) = (0..b.n).step_by(2).flat_map(|i| (0..b.n).step_by(2).map(move |j| (i, j))).find(|&(i, j)| b.height(b.dir(2, i as f64 + 0.5, j as f64 + 0.5)) < b.radius - 7.0).unwrap();
    let c = Col::new(0, 2, i, j);
    let (lo, hi) = w.ground().generated(c);
    let stone = BLOCKS.id("stone");
    let settle = |w: &mut World| {
        for _ in 0..60 * 30 {
            w.step_water();
        }
    };
    let level = |w: &World, c: Col| w.water.surface_at(&w.ground(), c, (lo / U) as f64 + 0.5);
    for z in [(hi / U) as i32, (lo / U) as i32] {
        let at = Block { body: 0, face: 2, pos: IVec3::new(i, j, z) };
        w.set_block(at, stone);
        w.regap(at);
        assert_eq!(w.water.counted(), 0, "layer {z}: the water the block pushed out is all there");
        settle(&mut w);
        assert_eq!(w.water.counted(), 0, "layer {z}: settled");
        // the sea under a block set into its surface stays full (it swung and drained, ADR 0071)
        for n in w.water.column(c).into_iter().flatten().filter(|n| n.ceil == z) {
            assert!(n.water >= (n.ceil - n.floor) as i64 * U, "layer {z}: under the block {} of {} units", n.water, (n.ceil - n.floor) as i64 * U);
        }
        let over: i64 = w.water.column(c).map_or(0, |ns| ns.filter(|n| n.floor > z).map(|n| n.water).sum());
        let gen_over = (hi - (z as i64 + 1) * U).max(0);
        assert!((over - gen_over).abs() <= U / 16, "layer {z}: {over} units over the block, the sea's {gen_over}");
        let nb = Col::new(0, 2, i + 1, j);
        let s = level(&w, nb).expect("the sea next to it");
        assert!((s - hi as f64 / U as f64).abs() < 1.0 / 16.0, "layer {z}: the sea beside it at {s}");
        w.put_edit(at, None);
        w.regap(at);
        assert_eq!(w.water.counted(), 0, "layer {z}: dug");
        settle(&mut w);
        assert_eq!(w.water.counted(), 0, "layer {z}: dug and settled");
        let s = level(&w, c).expect("the sea closed over the dug column");
        assert!((s - hi as f64 / U as f64).abs() < 1.0 / 16.0, "layer {z}: the dug column's surface at {s}, the sea's {}", hi as f64 / U as f64);
        assert_eq!(w.water.stored(), 0, "layer {z}: the sea is generation's again");
    }
}

/// The metal sea (draft the metal sea): a planet with a mantle has one level for the whole body, at the bottom of
/// layer 0; Luna, a planet without a mantle and one too small for it have none.
#[test]
fn the_metal_sea_lies_at_the_mantles_floor_and_only_there() {
    let w = World::with_grid(1536, 512, 1, None, None, 0.0, 1);
    let b = &w.bodies[0];
    assert_eq!(b.core.map(|c| b.layer_r(c)), Some(b.r0), "at the bottom of layer 0");
    assert_eq!(w.bodies[1].core, None, "Luna has none");
    assert_eq!(World::with_grid(1536, 512, 1, None, None, 0.0, 0).bodies[0].core, None, "nor a world without the mantle");
    assert_eq!(Body::new(DVec3::ZERO, 512, 1).with_mantle().core, None, "nor a planet too small for a mantle");
}

/// The metal sea's quads: a lowest chunk draws one in each column whose layer-0 cell is open, at 1/8 of the cell
/// over its bottom, and none where the floor is whole; a chunk over it and a world without the mantle draw none.
#[test]
fn the_metal_shows_only_down_a_hole_in_the_floor() {
    let open = [(3usize, 4usize), (5, 5), (32, 1)];
    let edits: Vec<(u32, u16)> = open.iter().map(|&(u, v)| (pidx(u, v, 1) as u32, AIR)).collect();
    let quads = |w: &World, z: i32| {
        let k = Key { body: 0, face: 2, level: 0, pos: IVec3::new(3, 3, z) };
        metal_quads(&w.bodies[0], k, &generate(&w.bodies[0], k, &edits))
    };
    let w = World::with_grid(1536, 32, 1, None, None, 0.0, 1);
    let mut got: Vec<(u32, u32, u32, u32, u32)> = quads(&w, 0).iter().map(|q| (q[0] & 63, q[0] >> 6 & 63, q[0] >> 12 & 63, q[0] >> 28, q[1])).collect();
    got.sort();
    let mut want: Vec<_> = open.iter().map(|&(u, v)| (u as u32 - 1, v as u32 - 1, 1, 6, FINE / 8)).collect();
    want.sort();
    assert_eq!(got, want);
    assert!(quads(&w, 1).is_empty(), "a chunk over the floor");
    assert!(quads(&World::with_grid(1536, 32, 1, None, None, 0.0, 0), 0).is_empty(), "a world without the mantle");
}

/// A glowing fluid's lamps are found over a face's seam (ADR 0250): lava stored on the edge of face 2 lights a camera
/// standing a few metres over the seam on the next face; they were looked for on the camera's face only.
#[test]
fn stored_lava_lights_a_camera_over_the_seam() {
    let mut w = World::with_grid(256, 32, 1, None, None, 0.0, 0);
    let n = w.bodies[0].n;
    let lava = crate::fluids::FLUIDS.kind("lava").unwrap();
    let c = crate::liquid::Col::new(0, 2, n - 1, n / 2);
    let floor = w.ground().gaps(c).last().unwrap().0;
    w.water.set_column(&(c, vec![(floor, crate::liquid::OPEN, crate::liquid::pack(lava, crate::liquid::U))]));
    let b = &w.bodies[0];
    let lit = w.block_centre(Block { body: 0, face: 2, pos: IVec3::new(n - 1, n / 2, floor) });
    let cam = (1..40).map(|k| b.centre + b.dir(2, n as f64 + k as f64 * 0.25, n as f64 / 2.0 + 0.5) * (lit - b.centre).length()).find(|&x| b.locate((x - b.centre).normalize()).0 != 2).expect("a point over the seam");
    assert!(cam.distance(lit) < 12.0, "{} m off", cam.distance(lit));
    let lamps = w.fluid_lamps(&[cam, cam], 48.0);
    assert!(lamps.iter().any(|l| l.1.distance(lit) < 1.0), "the lava over the seam lights the camera: {lamps:?}");
}

/// What `Solid::ice` costs a cell on an airless body, where it also reads the ground's band (Luna's polar ice),
/// against a body with air, at a column's top 6 cells (`docs/perf-debt.md`'s row; `--nocapture` prints it).
#[test]
fn solid_ice_cost_on_an_airless_body() {
    use std::time::Instant;
    let w = World::with_grid(1536, 512, 1, None, None, 0.0, 0);
    let g = w.ground();
    let per = |body: usize| {
        let b = &w.bodies[body];
        let cells: Vec<(Col, i32)> = (0..b.n as i32)
            .step_by(7)
            .flat_map(|i| (0..b.n as i32).step_by(7).map(move |j| (i, j)))
            .flat_map(|(i, j)| {
                let top = b.layer_of(b.col_height(2, i, j)).floor() as i32;
                (top - 5..=top).map(move |z| (Col::new(body as u16, 2, i, j), z))
            })
            .collect();
        let t = Instant::now();
        let n = cells.iter().filter(|&&(c, z)| std::hint::black_box(g.ice(c, z))).count();
        (t.elapsed().as_secs_f64() * 1e9 / cells.len() as f64, n, cells.len())
    };
    let (terra, luna) = (per(0), per(1));
    assert!(w.bodies[0].air && !w.bodies[1].air);
    println!("Solid::ice: {:.0} ns a cell with air ({} cells), {:.0} ns airless ({} cells, {} ice)", terra.0, terra.2, luna.0, luna.2, luna.1);
}

/// Generation draws one water surface a column, over water: in a pool whose bed lies under the sea's level the sea was
/// drawn too, two surfaces deep, and a bank just at the pool's level had a film of no water on it (2026-12-07).
#[test]
fn a_pool_is_drawn_once_and_only_over_its_water() {
    let w = World::baked(1536, crate::bodies::moon_columns(1536), 5);
    let (b, g) = (&w.bodies[0], w.ground());
    let map = &b.baked.as_ref().unwrap().map;
    let sea = b.sea.unwrap();
    let mut keys: Vec<Key> = map
        .lakes
        .iter()
        .filter(|l| map.h[l.0 as usize] < 0.0)
        .map(|l| {
            let (f, x, y) = (l.0 / (map.m * map.m), l.0 % map.m, l.0 / map.m % map.m);
            let d = crate::bake::grid::Grid::bare(map.m as usize, 1.0).dir_at(f as usize, x as f64 + 0.5, y as f64 + 0.5);
            let (f, u, v) = b.locate(d);
            Key { body: 0, face: f as u8, level: 0, pos: IVec3::new(u as i32 / CS, v as i32 / CS, (sea as i32).div_euclid(CS)) }
        })
        .collect();
    keys.sort_unstable_by_key(|k| (k.face, k.pos.x, k.pos.y));
    keys.dedup();
    assert!(!keys.is_empty(), "the test map has a lake with its bed under the sea");
    let (mut twice, mut dry, mut drawn) = (0, 0, 0);
    for key in keys {
        let gen = generate_raw(b, key, &[]);
        let base = key.base();
        let cols = |q: Vec<[u32; 2]>| -> Vec<(i32, i32)> {
            q.iter().filter(|q| q[0] >> 28 != 7).flat_map(|q| {
                let (x, y, w, h) = (q[0] & 63, (q[0] >> 6) & 63, ((q[0] >> 18) & 31) + 1, ((q[0] >> 23) & 31) + 1);
                (x..x + w).flat_map(move |u| (y..y + h).map(move |v| (base.x + u as i32, base.y + v as i32)))
            }).collect()
        };
        let (s, r) = (cols(sea_quads(b, key, &[], &gen)), cols(river_quads(b, key, &[], &gen)));
        twice += r.iter().filter(|c| s.contains(c)).count();
        dry += r.iter().filter(|c| { let (lo, hi) = g.generated(Col::new(0, key.face, c.0, c.1)); lo >= hi }).count();
        drawn += r.len();
    }
    assert!(drawn > 0);
    assert_eq!((twice, dry), (0, 0), "of {drawn} columns of lakes drawn: with the sea too, and with no water");
}
