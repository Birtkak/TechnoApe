/// The developer's rule for Terra and Luna (ADR 0041): Luna is 3.7 times smaller than Terra and 30 Terra diameters
/// away, centre to centre, on every planet size; from the ground under Luna at a new moon, she covers the sun, a little
/// bigger as the Moon on a total eclipse (some 60 m wide on the 4 km Terra, about 2 s).
#[test]
fn luna_is_a_fixed_part_of_terra_and_just_covers_the_sun() {
    for n in [1536, 3072, 6144, 12288, 24576] {
        let w = World::new(n, crate::bodies::moon_columns(n), 1);
        let (big, small) = (w.bodies[0].radius, w.bodies[1].radius);
        assert!((big / small / 3.7 - 1.0).abs() < 0.01, "planet {n}: Terra over Luna is {:.3}", big / small);
        assert!((w.sky.moon_orbit / big - 60.0).abs() < 1e-9, "planet {n}");
        // a new moon on the ecliptic: Luna between Terra and the sun, the ground point under it
        let s = w.sky;
        let t = 0.0;
        let p = s.planet(t).centre;
        let to_sun = (s.sun(t) - p).normalize();
        let (moon, ground) = (p + to_sun * s.moon_orbit, p + to_sun * big);
        let off = to_sun.any_orthonormal_vector() * 0.03 * small;
        assert_eq!(s.covered(t, ground + off, moon, small), 1.0, "planet {n}: not total 3 % of Luna off the middle");
        let bigger = Sky { sun_radius: s.sun_radius / crate::sky::SUN_UNDER_MOON * 1.01, ..s };
        assert!(bigger.covered(t, ground, moon, small) < 1.0, "planet {n}: a sun Luna's size is still covered");
    }
}

#[test]
fn height_tiles_match_the_direct_heights_to_the_bit() {
    // ADR 0025, E: the cache must not move a height by one bit, padding past a seam included
    let b = Body::new(DVec3::ZERO, 1536, 7).with_continents(7);
    let last = b.n / CS - 1;
    for (face, level, x, y) in [(2u8, 0u8, 5, 9), (0, 0, 0, 3), (4, 2, last >> 2, 0), (1, 1, 2, last >> 1)] {
        let s = (1i32 << level) as f64;
        let t = b.tile(face, level, x, y);
        for v in 0..P {
            for u in 0..P {
                let (f, ci, cj) = fold(face as usize, x * CS - 1 + u as i32, y * CS - 1 + v as i32, b.n >> level);
                let want = b.height(b.dir(f, (ci as f64 + 0.5) * s, (cj as f64 + 0.5) * s));
                assert_eq!(t.h[u + v * P].to_bits(), want.to_bits(), "face {face} level {level} at {u},{v}");
            }
        }
    }
    // a level-0 column from a cached tile or computed: the same bits
    let (i, j) = (5 * CS + 7, 9 * CS + 30);
    assert_eq!(b.col_height(2, i, j).to_bits(), b.height(b.dir(2, i as f64 + 0.5, j as f64 + 0.5)).to_bits());
    assert_eq!(b.col_height(3, i, j).to_bits(), b.height(b.dir(3, i as f64 + 0.5, j as f64 + 0.5)).to_bits());
}

/// A full height cache keeps the younger half: the tiles used after the median age, and the new one.
#[test]
fn a_full_height_cache_keeps_the_younger_half() {
    let b = Body::new(DVec3::ZERO, 1536, 7);
    let t = b.tile(0, 0, 0, 0);
    let age = |i: usize| (i as u64 * 7919) % HEIGHT_TILES as u64; // every age once, shuffled
    let keys: Vec<(u8, u8, i32, i32)> = (0..HEIGHT_TILES).map(|i| (0, 0, (i % 64) as i32, (i / 64) as i32)).collect();
    *b.tiles.map.lock().unwrap() = keys.iter().enumerate().map(|(i, k)| (*k, (t.clone(), age(i)))).collect();
    b.tile(1, 0, 0, 0);
    let mut sorted: Vec<u64> = (0..HEIGHT_TILES).map(age).collect();
    sorted.sort();
    let cut = sorted[HEIGHT_TILES / 2];
    let mut want: Vec<(u8, u8, i32, i32)> = keys.iter().enumerate().filter(|(i, _)| age(*i) > cut).map(|(_, k)| *k).collect();
    want.push((1, 0, 0, 0));
    want.sort();
    let mut got: Vec<(u8, u8, i32, i32)> = b.tiles.map.lock().unwrap().keys().copied().collect();
    got.sort();
    assert_eq!(got, want);
}

/// On the 4 km planet a height a hair from a layer's centre, or from the top block's or the band's floor, is
/// one answer for the mesher's cells, the physics and the water: columns placed just each side of them.
#[test]
fn the_mesher_physics_and_water_agree_at_a_layers_centre() {
    let w = World::new(6144, 32, 1);
    let b = &w.bodies[0];
    let (face, x, y) = (2u8, 40, 70);
    let kz = (b.layer_of(b.radius).floor() as i32).div_euclid(CS);
    let zc = kz * CS + CS / 2;
    // heights over cell zc's centre: the air/top, top/band and band/rock boundaries, within f32's rounding
    let h: [f64; P * P] = std::array::from_fn(|i| {
        let edge = [0.0, BLOCK, 4.0][i % 3];
        b.layer_r(zc as f64 + 0.5) + edge + ((i / 3) % 25) as f64 * 2e-5 - 2.4e-4
    });
    let (min, max) = (h.iter().fold(f32::MAX, |a, v| a.min(*v as f32)), h.iter().fold(f32::MIN, |a, v| a.max(*v as f32)));
    b.tiles.map.lock().unwrap().insert((face, 0, x, y), (Arc::new(HeightTile { h, g: [b.ground; P * P], leaf: [0; P * P], rock: [Rock::NONE; P * P], plants: Vec::new(), biome: [0; P * P], trees: Vec::new(), min, max }), 0));
    let k = Key { body: 0, face, level: 0, pos: IVec3::new(x, y, kz) };
    let Gen::Cells(cells) = generate(b, k, &[]) else { panic!("the chunk is all one") };
    let mut bad = Vec::new();
    for v in 1..=CS as usize {
        for u in 1..=CS as usize {
            let (i, j) = (x * CS - 1 + u as i32, y * CS - 1 + v as i32);
            let gaps = w.ground().gaps(Col::new(0, face, i, j));
            for zl in 1..P - 1 {
                let z = kz * CS - 1 + zl as i32;
                let phys = w.generated_block(Block { body: 0, face, pos: IVec3::new(i, j, z) });
                let mesh = cells[pidx(u, v, zl)];
                let open = gaps.iter().any(|&(lo, hi)| (lo..hi).contains(&z));
                if mesh != phys || open != !BLOCKS.solid(phys) {
                    bad.push(format!("({i}, {j}, {z}) height {:+e} over the centre: mesh {mesh}, physics {phys}, water open {open}", h[u + v * P] - b.layer_r(z as f64 + 0.5)));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} cells disagree, e.g. {:?}", bad.len(), &bad[..bad.len().min(4)]);
}

/// ADR 0054: a room built 40 m over the ground is still among blocks; only over the build headroom is
/// there surely nothing to hear back.
#[test]
fn only_over_the_build_headroom_is_there_surely_air() {
    let b = Body::new(DVec3::ZERO, 1536, 1337);
    let ground = b.height(DVec3::Y);
    assert!(b.over_top(DVec3::Y * (ground + 40.0)) <= 0.0, "a tower's room");
    assert!(b.over_top(DVec3::Y * (b.radius + AMP + BUILD_HEADROOM - 0.5)) <= 0.0, "the last streamed layer");
    let over = b.over_top(DVec3::Y * (b.radius + AMP + BUILD_HEADROOM + 30.0));
    assert!(over > 28.0 && over <= 30.0, "30 m over the top: {over}");
}

#[test]
fn border_walls_follow_the_surface() {
    let b = Body::new(DVec3::ZERO, 1536, 1337);
    let mid = (b.n / 2 / CS) as i32;
    // the chunk whose layers hold the surface in the middle of face 2
    let hz = b.layer_of(b.height(b.dir(2, (mid * CS + CS / 2) as f64, (mid * CS + CS / 2) as f64))) as i32;
    let k = Key { body: 0, face: 2, level: 0, pos: IVec3::new(mid, mid, hz.div_euclid(CS)) };
    let Gen::Cells(c) = generate(&b, k, &[]) else { panic!("surface chunk has cells") };
    let m = crate::mesh::mesh(&c, 1);
    // every -x face sits at cell x = 0 of a column whose surface is inside the chunk; with +-30 m
    // terrain most of the 32 border columns qualify, and without skirts there would be none
    let west = m.quads.iter().filter(|q| (q[0] >> 28) & 7 == 1 && q[0] & 63 == 0).count();
    assert!(west >= 24, "{west} border faces on the -x side");
}

use super::*;

/// A one-block-wide tower of 60 stays in the far chunks' coarse cells, though no cell's middle lies on it:
/// every cell that holds s of its blocks (s the cell's edge) shows it, at levels 1 to 4; dug away, it is gone.
#[test]
fn a_thin_tower_shows_in_coarse_cells_and_goes_when_dug() {
    let mut w = World::new(1536, 64, 1337);
    w.open_far();
    let lamp = BLOCKS.id("lamp");
    // a column off every coarse cell's middle (i, j even and not both on a middle): ground + 40 up, 60 blocks
    let (i, j) = (100, 98);
    let z = air_at(&w, i, j);
    let tower: Vec<Block> = (z..z + 60).map(|z| Block { body: 0, face: 0, pos: IVec3::new(i, j, z) }).collect();
    // per level, each cell the tower passes and how many of its blocks it holds
    let cells = |level: u8| {
        let s = 1i32 << level;
        let mut c: Vec<(IVec3, i32)> = Vec::new();
        for b in &tower {
            let cell = b.pos.div_euclid(IVec3::splat(s));
            match c.last_mut() {
                Some(l) if l.0 == cell => l.1 += 1,
                _ => c.push((cell, 1)),
            }
        }
        c
    };
    for level in 1..=4u8 {
        assert!(cells(level).iter().all(|&(c, _)| far_cell(&w, 0, c, level) == AIR), "level {level}: the air the tower goes in");
    }
    for &b in &tower {
        w.set_block(b, lamp);
    }
    for level in 1..=4u8 {
        let full = cells(level).iter().filter(|&&(_, n)| n >= 1 << level).count();
        assert!(full >= 2, "level {level}: {full} cells hold a whole edge of the tower");
        for (c, n) in cells(level) {
            assert_eq!(far_cell(&w, 0, c, level), if n >= 1 << level { lamp } else { AIR }, "level {level}: a cell with {n} of the tower");
        }
    }
    for &b in &tower {
        w.set_block(b, AIR);
    }
    for level in 1..=4u8 {
        assert!(cells(level).iter().all(|&(c, _)| far_cell(&w, 0, c, level) == AIR), "level {level}: the dug tower's cells");
    }
}

/// The block coarse cell `cell` of `level` shows, edits and generation together.
fn far_cell(w: &World, face: u8, cell: IVec3, level: u8) -> u16 {
    let k = Key { body: 0, face, level, pos: cell.div_euclid(IVec3::splat(CS)) };
    let q = cell - (k.pos * CS - 1);
    match generate(&w.bodies[0], k, &w.edits_for(k)) {
        Gen::Cells(c) => c[pidx(q.x as usize, q.y as usize, q.z as usize)],
        Gen::Empty => AIR,
        Gen::Solid => u16::MAX,
    }
}

/// A layer of air 40 blocks over the ground at column (i, j) of face 0.
fn air_at(w: &World, i: i32, j: i32) -> i32 {
    let mut z = w.bodies[0].layer_of(w.bodies[0].radius - 100.0) as i32;
    while w.block(Block { body: 0, face: 0, pos: IVec3::new(i, j, z) }) != AIR {
        z += 1;
    }
    z + 40
}

/// ADR 0109: a dig at a coarse cell's middle wins over placed blocks elsewhere in it (a pit with rubble or a
/// lamp in it still reads as a hole).
#[test]
fn a_dig_at_the_middle_beats_placed_blocks_in_the_cell() {
    let mut w = World::new(1536, 64, 1337);
    w.open_far();
    let lamp = BLOCKS.id("lamp");
    let c = IVec3::new(25, 24, (air_at(&w, 100, 96) - 60) / 4); // a level 2 cell under the ground
    assert_ne!(far_cell(&w, 0, c, 2), AIR, "the ground");
    w.set_block(Block { body: 0, face: 0, pos: c * 4 + 2 }, AIR);
    for d in [IVec3::ZERO, IVec3::X, IVec3::Y, IVec3::Z, IVec3::splat(3)] {
        w.set_block(Block { body: 0, face: 0, pos: c * 4 + d }, lamp);
    }
    assert_eq!(far_cell(&w, 0, c, 2), AIR, "the dug middle shows");
}

/// A lamp alone at a coarse cell's middle does not turn the cell to a cube of lamp many metres wide: what else was placed there shows, or
/// the air it hangs in. Its light is drawn from afar as a point (the client's `glints`).
#[test]
fn a_lamp_at_the_middle_is_no_great_white_cube() {
    let (lamp, granite) = (BLOCKS.id("lamp"), BLOCKS.id("granite"));
    let mut w = World::new(1536, 64, 1337);
    w.open_far();
    let c = IVec3::new(100, 96, air_at(&w, 100, 96) + 8).div_euclid(IVec3::splat(4));
    w.set_block(Block { body: 0, face: 0, pos: c * 4 + 2 }, lamp);
    assert_eq!(far_cell(&w, 0, c, 2), AIR);
    for z in 0..4 {
        w.set_block(Block { body: 0, face: 0, pos: c * 4 + IVec3::new(0, 0, z) }, granite);
    }
    assert_eq!(far_cell(&w, 0, c, 2), granite);
}

/// ADR 0109: a coarse cell of edge s shows placed blocks once it holds s of them: a 1-wide line does, one
/// stray block (or s - 1) does not; glass never counts.
#[test]
fn a_coarse_cell_shows_placed_blocks_from_its_edge_in_number() {
    let (lamp, glass) = (BLOCKS.id("lamp"), BLOCKS.id("glass"));
    for level in 1..=4u8 {
        let s = 1i32 << level;
        for (n, m, want) in [(s, lamp, lamp), (s - 1, lamp, AIR), (1, lamp, AIR), (s, glass, AIR)] {
            let mut w = World::new(1536, 64, 1337);
    w.open_far();
            let c = IVec3::new(100, 96, air_at(&w, 100, 96)).div_euclid(IVec3::splat(s));
            // a line up the cell's corner column, off its middle
            for z in 0..n {
                w.set_block(Block { body: 0, face: 0, pos: c * s + IVec3::new(0, 0, z) }, m);
            }
            assert_eq!(far_cell(&w, 0, c, level), want, "level {level}: {n} of block {m}");
        }
    }
}

/// ADR 0109: what a coarse cell shows does not depend on the order its edits came in (the server's and a
/// client's may differ): a tie goes to the lower id.
#[test]
fn a_coarse_cell_does_not_depend_on_the_order_of_its_edits() {
    let (lamp, granite) = (BLOCKS.id("lamp"), BLOCKS.id("granite"));
    let mut cells: Vec<(IVec3, u16)> = (0..8).map(|i| (IVec3::new(i % 8, i / 2 % 2, 0), if i % 2 == 0 { lamp } else { granite })).collect();
    let mut shown = Vec::new();
    for turn in 0..4 {
        let mut w = World::new(1536, 64, 1337);
    w.open_far();
        let c = IVec3::new(96, 96, air_at(&w, 96, 96)).div_euclid(IVec3::splat(8));
        for &(d, m) in &cells {
            w.set_block(Block { body: 0, face: 0, pos: c * 8 + d }, m);
        }
        shown.push(far_cell(&w, 0, c, 3));
        cells.reverse();
        if turn == 1 {
            cells.rotate_left(3);
        }
    }
    assert_eq!(shown, vec![lamp.min(granite); 4]);
}

/// ADR 0109: a model block (drawn as a model) never counts towards a far cell nor is shown at a middle, so
/// hiding models never turns a far ground cell to air; glass and cutouts never count.
#[test]
fn model_and_see_through_blocks_are_never_picked_for_a_far_cell() {
    let reg = crate::blocks::Registry::parse("[[block]]\nid = 0\nname = \"air\"\nsolid = false\n[[block]]\nid = 1\nname = \"rock\"\nhardness = 1\n[[block]]\nid = 2\nname = \"furnace\"\nhardness = 3\nmodel = \"furnace\"\n").unwrap();
    assert!(far_counts(&reg, 1) && !far_counts(&reg, 2) && !far_counts(&reg, AIR));
    assert!(far_mid(&reg, 1) && far_mid(&reg, AIR) && !far_mid(&reg, 2));
    for name in ["glass", "jungle leaves"] {
        assert!(!far_counts(&BLOCKS, BLOCKS.id(name)), "{name}");
    }
}

/// The far summary in a form to compare: per chunk, its picks and its cells' sums, sorted.
fn far_digest(w: &World) -> Vec<String> {
    let mut out: Vec<String> = w
        .far
        .as_ref()
        .unwrap()
        .iter()
        .map(|(k, c)| {
            let mut picks: Vec<_> = c.picks.iter().map(|(p, m)| (p.to_array(), *m)).collect();
            picks.sort_unstable();
            let mut cells: Vec<_> = c
                .cells
                .iter()
                .map(|(p, s)| {
                    let mut n = s.counts.clone();
                    n.sort_unstable();
                    (p.to_array(), s.mid, n)
                })
                .collect();
            cells.sort_unstable();
            format!("{:?} {:?} {picks:?} {cells:?}", (k.body, k.face, k.level), k.pos.to_array())
        })
        .collect();
    out.sort_unstable();
    out
}

/// ADR 0109: a counted block overwritten in place moves its count; taken back (`put_edit(b, None)`, a
/// prediction's rollback) its count and entry go; with every edit taken back the summary is empty.
#[test]
fn far_sums_follow_overwrites_and_take_backs() {
    let (lamp, granite) = (BLOCKS.id("lamp"), BLOCKS.id("granite"));
    let mut w = World::new(1536, 64, 1337);
    w.open_far();
    let c = IVec3::new(100, 96, air_at(&w, 100, 96)).div_euclid(IVec3::splat(4));
    let line: Vec<Block> = (0..4).map(|z| Block { body: 0, face: 0, pos: c * 4 + IVec3::new(0, 0, z) }).collect();
    line.iter().for_each(|&b| w.set_block(b, lamp));
    assert_eq!(far_cell(&w, 0, c, 2), lamp);
    w.set_block(line[3], granite);
    let k = Key { body: 0, face: 0, level: 2, pos: c.div_euclid(IVec3::splat(CS)) };
    let mut n = w.far.as_ref().unwrap()[&k].cells[&c].counts.clone();
    n.sort_unstable();
    assert_eq!(n, vec![(lamp, 3), (granite, 1)], "the overwritten block's count moved");
    assert_eq!(far_cell(&w, 0, c, 2), lamp);
    w.put_edit(line[3], None);
    assert_eq!(w.far.as_ref().unwrap()[&k].cells[&c].counts, vec![(lamp, 3)], "taken back");
    assert_eq!(far_cell(&w, 0, c, 2), AIR, "three of four");
    let mut three = World::new(1536, 64, 1337);
    three.open_far();
    line[..3].iter().for_each(|&b| three.set_block(b, lamp));
    assert_eq!(far_digest(&w), far_digest(&three));
    line.iter().for_each(|&b| w.put_edit(b, None));
    assert!(w.far.as_ref().unwrap().is_empty(), "every edit taken back: {:?}", far_digest(&w));
}

/// ADR 0109: the summary is the same whatever order the edits came in, and built at once from the edits
/// (`open_far` on a loaded world) as edit by edit.
#[test]
fn the_far_summary_does_not_depend_on_edit_order_or_on_loading() {
    let ids = [BLOCKS.id("lamp"), BLOCKS.id("granite"), BLOCKS.id("glass"), AIR];
    let base = IVec3::new(96, 96, air_at(&World::new(1536, 64, 1337), 96, 96) - 44);
    let edits: Vec<(Block, u16)> = (0..600)
        .map(|i: i32| {
            let d = IVec3::new(i % 10, i / 10 % 6, i / 60);
            (Block { body: 0, face: 0, pos: base + d }, ids[(i.wrapping_mul(2654435761u32 as i32) >> 7).rem_euclid(4) as usize])
        })
        .collect();
    let world = |order: &mut dyn Iterator<Item = &(Block, u16)>, open_first: bool| {
        let mut w = World::new(1536, 64, 1337);
        if open_first {
            w.open_far();
        }
        order.for_each(|&(b, m)| w.set_block(b, m));
        if !open_first {
            w.open_far();
        }
        far_digest(&w)
    };
    let forward = world(&mut edits.iter(), true);
    assert!(forward.len() > 4);
    assert_eq!(world(&mut edits.iter().rev(), true), forward, "in reverse");
    assert_eq!(world(&mut edits.iter().step_by(2).chain(edits.iter().skip(1).step_by(2)), true), forward, "evens, then odds");
    assert_eq!(world(&mut edits.iter(), false), forward, "on load");
}

/// ADR 0109: a level 2 cell on a cube-face seam shows the same block in its own face's chunk and in the
/// padding of the chunk across the seam.
#[test]
fn a_far_cell_on_a_seam_shows_the_same_from_both_faces() {
    let lamp = BLOCKS.id("lamp");
    let mut w = World::new(256, 32, 1337);
    w.open_far();
    let nl = 256 >> 2;
    let cz = w.bodies[0].layer_of(w.bodies[0].radius) as i32 / 4;
    // the level 2 cell just past face 0's i = 0 edge, at j = 40 (cells)
    let (f, ci, cj) = fold(0, -1, 40, nl);
    let theirs_cell = IVec3::new(ci, cj, cz);
    for z in 0..4 {
        w.set_block(Block { body: 0, face: f as u8, pos: theirs_cell * 4 + IVec3::new(1, 1, z) }, lamp);
    }
    let shows = |face: u8, at: IVec3| {
        // the chunk whose cells or padding hold `at`: the one of its in-face neighbour
        let k = Key { body: 0, face, level: 2, pos: at.max(IVec3::ZERO).div_euclid(IVec3::splat(CS)) };
        let q = at - (k.pos * CS - 1);
        let i = pidx(q.x as usize, q.y as usize, q.z as usize) as u32;
        w.edits_for(k).iter().find(|e| e.0 == i).map(|e| e.1)
    };
    assert_eq!(shows(f as u8, theirs_cell), Some(lamp), "in its own face's chunk");
    // face 0's chunk at the edge holds it in its padding, at cell (-1, 40)
    assert_eq!(shows(0, IVec3::new(-1, 40, cz)), Some(lamp), "in the padding across the seam");
}

#[test]
fn fold_steps_over_a_seam_and_back() {
    let n = 64;
    for face in 0..6 {
        for k in 0..n {
            for (i, j) in [(-1, k), (n, k), (k, -1), (k, n)] {
                let (f, fi, fj) = fold(face, i, j, n);
                assert_ne!(f, face);
                assert!((0..n).contains(&fi) && (0..n).contains(&fj));
                // the folded cell touches an edge of its face, and one step over that edge is the cell we left
                let back = [(-1, fj), (n, fj), (fi, -1), (fi, n)].into_iter().filter(|(a, b)| (a - fi).abs() + (b - fj).abs() == 1);
                let home = (face, i.clamp(0, n - 1), j.clamp(0, n - 1));
                assert!(back.map(|(a, b)| fold(f, a, b, n)).any(|c| c == home), "face {face} ({i}, {j})");
            }
        }
    }
}

#[test]
fn folded_columns_are_neighbours_in_space() {
    let b = Body::new(DVec3::ZERO, 64, 1);
    let width = b.radius * FRAC_PI_2 / b.n as f64; // the widest column
    for face in 0..6 {
        for k in 0..b.n {
            for (i, j) in [(-1, k), (b.n, k), (k, -1), (k, b.n)] {
                let (f, fi, fj) = fold(face, i, j, b.n);
                let inside = b.dir(face, i.clamp(0, b.n - 1) as f64 + 0.5, j.clamp(0, b.n - 1) as f64 + 0.5);
                let d = (b.dir(f, fi as f64 + 0.5, fj as f64 + 0.5) - inside).length() * b.radius;
                assert!(d < width * 1.01, "face {face} ({i}, {j}) is {d} m from its neighbour");
            }
        }
    }
}

#[test]
fn block_at_finds_the_block_of_its_centre() {
    let w = World::new(96, 32, 1337);
    for body in 0..2u16 {
        let n = w.bodies[body as usize].n;
        for face in 0..6u8 {
            for (i, j, l) in [(0, 0, 0), (n - 1, 0, 40), (n / 2, n / 3, 17), (5, n - 1, 99), (n - 1, n - 1, 3)] {
                let b = Block { body, face, pos: IVec3::new(i, j, l) };
                assert_eq!(w.block_at(w.block_centre(b)), b);
            }
        }
    }
}

/// The top block of a column is the body's top material however deep its middle lies, then the band,
/// then the rock: what `World::block` says is what the mesh draws.
#[test]
fn the_top_block_is_the_top_material() {
    let g = [1, 2, 3];
    assert_eq!([-0.1, 0.05, 0.95, 1.05, 3.9, 4.1].map(|d| material(d, &g)), [AIR, 1, 1, 2, 2, 3]);
}

#[test]
fn blocks_are_cubic_and_a_metre_at_the_surface() {
    let b = Body::new(DVec3::ZERO, 3072, 1);
    let l = b.layer_of(b.radius);
    let thick = b.layer_r(l + 1.0) - b.layer_r(l);
    assert!((thick - BLOCK).abs() < 1e-3, "layer {thick} m");
    let mid = b.n as f64 * 0.5;
    let wide = (b.dir(2, mid + 1.0, mid) - b.dir(2, mid, mid)).length() * b.radius;
    assert!(wide > BLOCK && wide < 1.12 * BLOCK, "widest column {wide} m");
    assert_eq!((b.root_level, b.roots()), (5, 3));
}

/// The padded strip of a chunk at a seam must equal the border cells of the chunk on the other face,
/// or faces would be missing or doubled along the seam.
#[test]
fn padding_across_a_seam_matches_the_neighbouring_chunk() {
    let mut w = World::new(256, 32, 1337);
    let body = &w.bodies[0];
    let top = body.layer_of(body.radius) as i32 / CS;
    // an edit right at the seam, on the neighbour's side
    let (f, fi, fj) = fold(0, -1, 40, 256);
    let dug = Block { body: 0, face: f as u8, pos: IVec3::new(fi, fj, top * CS + 5) };
    let m = if w.block(dug) == 0 { 3 } else { 0 };
    w.set_block(dug, m);
    let body = &w.bodies[0];
    let cells = |k: Key| match generate(body, k, &w.edits_for(k)) {
        Gen::Cells(c) => c,
        Gen::Empty => Box::new([0; P * P * P]),
        Gen::Solid => Box::new([3; P * P * P]),
    };
    let mut checked = 0;
    for ck in top - 1..=top + 1 {
        let k = Key { body: 0, face: 0, level: 0, pos: IVec3::new(0, 1, ck) };
        let mine = cells(k);
        for y in 1..=CS {
            let (f, fi, fj) = fold(0, -1, CS + y - 1, 256);
            let nk = Key { face: f as u8, pos: IVec3::new(fi.div_euclid(CS), fj.div_euclid(CS), ck), ..k };
            let theirs = cells(nk);
            for z in 0..P {
                let (lx, ly) = (fi.rem_euclid(CS) as usize + 1, fj.rem_euclid(CS) as usize + 1);
                // the padding is the neighbour's border with the skirt rule applied: air within SKIRT
                // cells under air (the neighbour's own border cells are never padding, so they keep it)
                let mut want = theirs[pidx(lx, ly, z)];
                if z < P - 1 && (z + 1..=(z + SKIRT).min(P - 1)).any(|a| theirs[pidx(lx, ly, a)] == 0) {
                    want = 0;
                }
                assert_eq!(mine[pidx(0, y as usize, z)], want, "y {y} z {z}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 3 * 32 * 34);
    let k = Key { body: 0, face: 0, level: 0, pos: IVec3::new(0, 1, top) };
    // the edit past the seam shows in the padding (a placed block under air is skirted away, so dig)
    if m == 0 {
        assert_eq!(cells(k)[pidx(0, 40 - CS as usize + 1, 6)], 0, "the edit past the seam shows in the padding");
    }
}

#[test]
fn bounds_hold_the_chunk() {
    let b = Body::new(DVec3::new(10.0, 0.0, 0.0), 96, 1);
    for k in [Key { body: 0, face: 3, level: 0, pos: IVec3::new(2, 0, 3) }, Key { body: 0, face: 5, level: 1, pos: IVec3::new(0, 0, 0) }] {
        let bd = b.bounds(k);
        let (base, s) = (k.base().as_dvec3(), k.span() as f64);
        for i in 0..=4 {
            for j in 0..=4 {
                for l in 0..=4 {
                    let g = base + DVec3::new(i as f64, j as f64, l as f64) * s / 4.0;
                    let p = b.centre + b.dir(k.face as usize, g.x, g.y) * b.layer_r(g.z.min(b.layers as f64));
                    assert!((p - bd.c).length() <= bd.rad + 1e-9);
                }
            }
        }
    }
}

/// The client leaves out a chunk's faces that look away from the camera by direction (`Facing::sees`): no triangle the
/// camera could see the front of is ever among them, on the old grid and the warped one, its bent corners too; and
/// seen from some way off over a quarter of the directions go (a small planet, its chunks much bent).
#[test]
fn facing_leaves_out_only_faces_that_look_away() {
    let (mut out, mut all) = (0, 0);
    for warp in [0.0, 1.0] {
        let mut b = Body::new(DVec3::new(10.0, 0.0, 0.0), 768, 1);
        b.warp = warp;
        for level in 0..4u8 {
            let last = b.n / (CS << level) - 1;
            for (x, y) in [(0, 0), (last, 0), (last, last), (0, last / 2), (last / 2, last / 2), (1.min(last), last / 3)] {
                let k = Key { body: 0, face: (x + y + level as i32) as u8 % 6, level, pos: IVec3::new(x, y, (b.layers - 1) / (CS << level)) };
                let (fc, bd, base) = (b.facing(k), b.bounds(k), k.base().as_dvec3());
                // the faces 4 cells wide: the mesher's merged ones are flat between such corners
                let st = k.span() as f64 / 8.0;
                let at = |c: [usize; 3]| {
                    let g = base + DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64) * st;
                    b.centre + b.dir(k.face as usize, g.x, g.y) * b.layer_r(g.z)
                };
                let mid = (bd.c - b.centre).normalize();
                for n in 0..60 {
                    let h = |m: i32| ((n * 7 + m * 13 + level as i32) as f64 * 0.618034 * m as f64).fract() * 2.0 - 1.0;
                    let way = (DVec3::new(h(1), h(2), h(3)) + mid * 0.5).normalize();
                    let cam = bd.c + way * bd.rad * [0.2, 0.7, 1.5, 4.0, 20.0][n as usize % 5];
                    for dir in 0..6 {
                        let sees = fc.sees(dir, cam);
                        all += (n % 5 >= 3) as u32;
                        out += (n % 5 >= 3 && !sees) as u32;
                        if sees {
                            continue;
                        }
                        let (a, u, v) = (dir / 2, (dir / 2 + 1) % 3, (dir / 2 + 2) % 3);
                        for q in 0..9 * 64 {
                            let mut c = [0; 3];
                            (c[a], c[u], c[v]) = (q / 64, q % 8, q / 8 % 8);
                            let (mut cu, mut cv, mut cw) = (c, c, c);
                            (cu[u], cv[v]) = (c[u] + 1, c[v] + 1);
                            (cw[u], cw[v]) = (c[u] + 1, c[v] + 1);
                            let (p, pu, pv, pw) = (at(c), at(cu), at(cv), at(cw));
                            // the way along the axis, whichever hand the face's grid has
                            let mut o = c;
                            o[a] += 1;
                            let along = (at(o) - p) * if dir % 2 == 0 { 1.0 } else { -1.0 };
                            for t in [(pu - p).cross(pw - p), (pw - p).cross(pv - p)] {
                                let t = t * t.dot(along).signum();
                                assert!(t.dot(cam - p) <= 1e-9, "warp {warp} {k:?} dir {dir} cam {cam} is seen");
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(out * 4 > all, "{out} of {all} left out");
}

/// needs.md's salt bit: the generated sea is salt, water poured into a pit on land is fresh (and so are the
/// bake's rivers and lakes: their columns book against a reach, not the sea).
#[test]
fn the_sea_is_salt_and_a_pond_on_land_is_fresh() {
    let mut w = World::new(256, 32, 1);
    let b = &w.bodies[0];
    let sea = b.layer_r(b.sea.unwrap());
    let dirs = || {
        (0..20000).map(|k| {
            let z = 1.0 - (k as f64 + 0.5) / 10000.0;
            let a = k as f64 * 2.399963;
            let r = (1.0 - z * z).sqrt();
            DVec3::new(r * a.cos(), r * a.sin(), z)
        })
    };
    let d = dirs().find(|d| b.height(*d) < sea - 4.0).expect("a sea");
    let wet = w.block_at(b.centre + d * (sea - 1.5));
    assert!(w.water_surface(w.block_centre(wet)).is_some() && w.salt(wet), "the sea is salt");
    // a pit two deep on land, well over the sea, filled by hand
    let land = dirs().find(|d| b.height(*d) > sea + 6.0).expect("land");
    let top = w.air_over_ground(0, land);
    let pit = [Block { pos: top.pos - IVec3::Z, ..top }, Block { pos: top.pos - IVec3::Z * 2, ..top }];
    for c in pit {
        w.set_block(c, AIR);
        w.regap(c);
    }
    let World { bodies, edits, water, time, .. } = &mut w;
    assert!(water.pour(&Solid::at(bodies, edits, *time), World::col(pit[1]), pit[1].pos.z, 2 * crate::liquid::U));
    assert!(w.water_surface(w.block_centre(pit[1])).is_some(), "the pit holds water");
    assert!(!w.salt(pit[1]), "a pond on land is fresh");
}

/// needs.md "Breath": the air ends AIR_TOP_M over Terra; Luna has none, so its ground is above the air.
#[test]
fn the_air_ends_1500_m_over_terra_and_luna_has_none() {
    let w = World::new(256, 32, 1);
    let (t, l) = (&w.bodies[0], &w.bodies[1]);
    let ground = t.centre + DVec3::Y * t.radius;
    assert!(w.over_air(ground + DVec3::Y * 2.0).abs() < 50.0, "on the ground: {}", w.over_air(ground));
    assert!(w.over_air(ground + DVec3::Y * (AIR_TOP_M - 10.0)) < AIR_TOP_M);
    assert!(w.over_air(ground + DVec3::Y * (AIR_TOP_M + 10.0)) > AIR_TOP_M);
    assert!(w.over_air(l.centre + DVec3::Y * (l.radius + 2.0)) > AIR_TOP_M, "Luna's ground has no air");
}

/// "have atmospheres be an gradient" (the developer, 2026-12-23): one curve, whole over every mountain, then ever thinner with no step, and what is
/// breathed and burnt in at a height follows it (it stopped at 1,500 m with four fifths of its oxygen left).
#[test]
fn the_air_thins_out_with_height_and_so_does_its_oxygen() {
    assert_eq!((air_left(AMP + BUILD_HEADROOM), air_left(AIR_TOP_M), air_left(1e6)), (1.0, 0.0, 0.0));
    for m in 0..1600 {
        let (a, b) = (air_left(m as f64), air_left(m as f64 + 1.0));
        assert!(a >= b && a - b < 0.0025, "a step at {m} m: {a} to {b}");
    }
    let w = World::new(256, 32, 1);
    let mut g = w.ground();
    g.air = Some(Air { sky: &w.sky, t: 0.0, temp: None, humid: None });
    let b = &w.bodies[0];
    let o2 = |m: f64| {
        let at = Block { body: 0, face: 2, pos: IVec3::new(100, 100, b.layer_of(b.radius + m) as i32) };
        crate::gas::amb(&g, World::col(at), at.pos.z).map_or(0.0, |a| a.o2())
    };
    // the air at rest with no weather asked, which a fire at rest and a torch go by, says the same of a fire within some 30 m of height
    let still = |m: f64| {
        let at = Block { body: 0, face: 2, pos: IVec3::new(100, 100, b.layer_of(b.radius + m) as i32) };
        crate::gas::amb(&w.ground(), World::col(at), at.pos.z).map_or(0.0, |a| a.o2())
    };
    let out = |o2: &dyn Fn(f64) -> f64| (800..1500).find(|m| o2(*m as f64) < crate::fire::MIN_O2).unwrap();
    println!("fires go out at {} m, at rest {} m; hard to breathe {:?} m, deadly {:?} m", out(&o2), out(&still), (0..1500).find(|m| o2(*m as f64) * 101_325.0 < 16e3), (0..1500).find(|m| o2(*m as f64) * 101_325.0 < 10e3));
    assert!((out(&o2) - out(&still) as i32).abs() < 30);
    let up: Vec<f64> = [50.0, 400.0, 900.0, 1100.0, 1300.0].map(o2).to_vec();
    assert!(up.windows(2).all(|p| p[0] > p[1]), "ever less: {up:?}");
    assert!(up[0] > 0.2 && up[1] > 0.18 && up[2] > crate::fire::MIN_O2 && up[3] < crate::fire::MIN_O2 && up[4] < 0.05, "{up:?}");
    assert_eq!(o2(1600.0), 0.0);
}

/// Atmospheres that fade (the developer's wish, 2026-12-23): a flame is out where there is too little oxygen, on Luna and over the
/// air, burns in a kept room there.
#[test]
fn a_flame_is_out_without_oxygen_and_burns_in_a_kept_room() {
    let mut w = World::new(256, 32, 1);
    let at = |w: &World, body: u16, m: f64| {
        let b = &w.bodies[body as usize];
        Block { body, face: 2, pos: IVec3::new(b.n / 2, b.n / 2, b.layer_of(b.radius + m) as i32) }
    };
    let (low, high, luna) = (at(&w, 0, 600.0), at(&w, 0, 1200.0), at(&w, w.moon as u16, 60.0));
    assert_eq!([low, high, luna].map(|b| w.flame_out(b)), [false, true, true]);
    for b in [high, luna] {
        w.warm_air.insert(b, 21.0);
        assert!(w.flame_out(b), "warm air alone (a heater's, lava's) is no oxygen");
        w.rooms.insert(b);
        assert!(!w.flame_out(b), "a kept room");
        assert!(!w.flame_out(Block { pos: b.pos + IVec3::X, ..b }), "a light in the room's wall");
        assert!(w.flame_out(Block { pos: b.pos + IVec3::X * 2, ..b }), "past it");
        w.rooms.clear();
        assert!(w.flame_out(b), "the air let out");
    }
}

/// Rows of a test: a home, its moon, the moon's moon and a body that circles the sun (0163-n-bodies).
const FOUR: &str = "
[[body]]\nname = \"A\"\nparent = \"sun\"\nhome = true\nn = 512\ngenerator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = true\nsun = 2000.0
kind = \"rocky\"\niron = 0.5\nheat = 0.5\ndensity = [2700.0, 3300.0, 7900.0]
[body.gases]\npa = 101325.0\nmix = { n2 = 0.78, o2 = 0.21, ar = 0.01 }
[[body]]\nname = \"B\"\nparent = \"A\"\nsize = 4.0\norbit = 30.0\ngenerator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = false
kind = \"rocky\"\niron = 0.5\nheat = 0.5\ndensity = [2700.0, 3300.0, 7900.0]
[[body]]\nname = \"C\"\nparent = \"B\"\nsize = 16.0\norbit = 8.0\ngenerator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = false
kind = \"rocky\"\niron = 0.5\nheat = 0.5\ndensity = [2700.0, 3300.0, 7900.0]
[[body]]\nname = \"D\"\nparent = \"sun\"\nsize = 2.0\nsun = 6000.0\ngenerator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = false
kind = \"rocky\"\niron = 0.5\nheat = 0.5\ndensity = [2700.0, 3300.0, 7900.0]
";

/// A world of more bodies than Terra and Luna builds from its rows: each body its own grid at its own
/// nominal centre and its own pull, posed on its parent's pose the same way on every build of it, the poses
/// repeating after the sky's PERIOD.
#[test]
fn a_world_of_four_rows_builds_and_poses_each_body_on_its_parent() {
    let rows = crate::bodies::parse(FOUR).unwrap();
    assert_eq!(rows.iter().map(|r| r.parent).collect::<Vec<_>>(), [None, Some(0), Some(1), None]);
    let sizes = crate::bodies::sizes(&rows, 512, 128);
    assert_eq!(sizes, [512, 128, 32, 256]);
    let make = || World::of(&rows, sizes.iter().map(|&n| (n, None)).collect(), 3, 0.0, 0);
    let (w, again) = (make(), make());
    assert_eq!(w.bodies.len(), 4);
    for i in 0..4 {
        let b = &w.bodies[i];
        assert_eq!((b.name.as_str(), b.n), (rows[i].name.as_str(), sizes[i]));
        assert_eq!(w.frame_at(b.centre), i, "body {i}'s grid is its frame");
        // its own pull at its ground, toward its own centre
        let up = DVec3::new(0.3, 0.9, 0.2).normalize();
        let r = b.top(up) + 1.0;
        let g = w.gravity(b.centre + up * r);
        let want = w.surface_g(i) * b.interior.pull(r / b.radius);
        assert!(g.normalize().dot(-up) > 0.99 && (g.length() / want - 1.0).abs() < 0.02, "body {i}: {g} against {want}");
        for j in 0..i {
            assert!(w.bodies[j].centre.distance(b.centre) > 1.0e6, "bodies {j} and {i} share a grid");
            assert_ne!(w.surface_g(j), w.surface_g(i));
        }
    }
    for t in [0.0, 1234.5, 99_999.0, 3.0e6] {
        let p: Vec<_> = (0..4).map(|i| w.pose(i, t)).collect();
        assert_eq!(p, (0..4).map(|i| again.pose(i, t)).collect::<Vec<_>>(), "the same poses from the same rows");
        for i in 0..4 {
            assert!(w.pose(i, t + crate::sky::PERIOD).centre.distance(p[i].centre) < 1e-3, "body {i} repeats after PERIOD");
        }
        let near = |a: DVec3, b: DVec3, d: f64| ((a - b).length() / d - 1.0).abs() < 1e-9;
        assert_eq!(p[0], w.sky.planet(t));
        assert!(near(p[1].centre, p[0].centre, w.bodies[1].orbit), "B round A");
        assert!(near(p[2].centre, p[1].centre, w.bodies[2].orbit), "C round B");
        assert!(near(p[3].centre, DVec3::ZERO, w.bodies[3].orbit), "D round the sun");
    }
    assert!((w.bodies[2].orbit / w.bodies[1].radius - 8.0).abs() < 1e-9, "C is 8 of B's radii out");
    // a moon's month by Kepler's law against the home's first moon's, a whole fraction of the PERIOD
    for i in 1..4 {
        let k = crate::sky::PERIOD / w.bodies[i].period;
        assert_eq!(k, k.round(), "body {i}");
    }
    assert_eq!(w.bodies[1].period, crate::sky::MONTH);
    assert!(w.bodies[2].period < w.bodies[1].period && w.bodies[3].period > crate::sky::YEAR);
}

/// The home's first moon may come after a body round the sun and that body's moon (review of 0163-n-bodies):
/// a Terra, a Mars, a Phobos of Mars, then Luna build, Phobos's month reckoned against Luna's from the rows.
#[test]
fn the_homes_moon_may_come_last() {
    let row = |name: &str, keys: &str| format!("[[body]]\nname = \"{name}\"\n{keys}generator = \"hills\"\nground = [\"stone\", \"stone\", \"stone\"]\nair = false\nkind = \"rocky\"\niron = 0.5\nheat = 0.5\ndensity = [2700.0, 3300.0, 7900.0]\n");
    let text = [
        row("Terra", "parent = \"sun\"\nhome = true\nn = 512\nsun = 2000.0\n"),
        row("Mars", "parent = \"sun\"\nsize = 2.0\nsun = 6000.0\n"),
        row("Phobos", "parent = \"Mars\"\nsize = 16.0\norbit = 8.0\n"),
        row("Luna", "parent = \"Terra\"\nsize = 4.0\norbit = 30.0\n"),
    ]
    .concat();
    let rows = crate::bodies::parse(&text).unwrap();
    assert_eq!(crate::bodies::moon(&rows), Some(3));
    let sizes = crate::bodies::sizes(&rows, 512, 128);
    let w = World::of(&rows, sizes.iter().map(|&n| (n, None)).collect(), 3, 0.0, 0);
    assert_eq!((w.moon, w.bodies[3].period), (3, crate::sky::MONTH));
    // Phobos 8 of Mars's radii out against Luna's 30 of Terra's: a shorter month, a whole fraction of PERIOD
    let k = crate::sky::PERIOD / w.bodies[2].period;
    assert!(w.bodies[2].period < crate::sky::MONTH && k == k.round(), "{}", w.bodies[2].period);
}

/// F9 2026-11-21_18-12-59 "mars does not rotate": Mars turns once its row's `day`, so the sun crosses its sky: in
/// its frame the sun's direction points the other way half a day on and comes back after a whole one.
#[test]
fn mars_turns_under_the_sun() {
    use crate::sky::DAY;
    let w = World::with_grid(1536, crate::bodies::moon_columns(1536), 1, None, None, 0.0, 5);
    assert_eq!(w.bodies[2].name, "Mars");
    let day = crate::bodies::BODIES[2].day.unwrap_or(1.0) * DAY;
    let sun = |t: f64| {
        let p = w.pose(2, t);
        p.rot.inverse() * (w.sky.sun(t) - p.centre).normalize()
    };
    for t in [0.0, 5_000.0, 3.0e6] {
        let (a, half) = (sun(t), sun(t + 0.5 * day));
        assert!(a.dot(half) < -0.9, "at {t}: the sun at {a:?}, half a day on at {half:?}");
    }
}

/// F9 2026-11-21_18-03-53 "moon is not able to be mined": the lowest layer of a body with no metal sea under it is a
/// closed floor (ADR 0179). A dig there changes nothing and an edit (a save's from before) is not
/// taken, so the cell stays solid and no void shows under the shaft; Terra's layer 0 over her metal sea still digs.
#[test]
fn a_body_without_a_metal_sea_has_a_closed_floor() {
    use crate::edit::{changes, Shape};
    let mut w = World::with_grid(1536, crate::bodies::moon_columns(1536), 1, None, None, 0.0, 7);
    for (i, name) in [(1, "Luna"), (2, "Mars"), (4, "Callisto")] {
        assert_eq!(w.bodies[i].name, name);
        let b = Block { body: i as u16, face: 3, pos: IVec3::new(100, 80, 0) };
        assert!(crate::blocks::BLOCKS.solid(w.block(b)), "{name}: its floor is rock");
        assert!(changes(&w, &Shape::one(b), AIR, |_| false).is_empty(), "{name}: a dig at layer 0 is refused");
        w.set_block(b, AIR);
        assert!(crate::blocks::BLOCKS.solid(w.block(b)), "{name}: layer 0 stays solid");
        // the layer over it digs as before
        let up = Block { pos: IVec3::new(100, 80, 1), ..b };
        assert_eq!(changes(&w, &Shape::one(up), AIR, |_| false).len(), 1, "{name}: layer 1 digs");
    }
    let t = Block { body: 0, face: 3, pos: IVec3::new(100, 80, 0) };
    assert!(w.bodies[0].core.is_some());
    assert_eq!(changes(&w, &Shape::one(t), AIR, |_| false).len(), 1, "Terra's layer 0 opens onto her metal sea");
}

/// Generation 9 (`DEEP_BODIES`): on the 4 km planet every body with blocks has the deep grid, as Terra: carried down
/// to within half a mantle step of its core's top (its row's `iron` of its radius), every layer of the old grid at
/// the same radius at its index plus the mantle's. A generation 8 world keeps every grid to the bit; the giant has none.
#[test]
fn every_body_with_blocks_has_the_deep_grid_from_generation_9() {
    let (n, m) = (6144, crate::bodies::moon_columns(6144));
    let (old, new) = (World::with_grid(n, m, 1, None, None, 0.0, 8), World::with_grid(n, m, 1, None, None, 0.0, DEEP_BODIES));
    for (i, name) in [(1, "Luna"), (2, "Mars"), (4, "Callisto")] {
        let (a, b) = (&old.bodies[i], &new.bodies[i]);
        assert_eq!(b.name, name);
        let plain = Body::new(a.centre, a.n, 1 + i as i32);
        assert_eq!((a.mantle, a.r0.to_bits(), a.layers, a.core), (0, plain.r0.to_bits(), plain.layers, None), "{name}: generation 8 keeps its grid");
        let core = b.radius * b.interior.core_share();
        assert!(b.mantle > 0 && b.mantle % MANTLE_STEP == 0, "{name}: mantle {}", b.mantle);
        assert!((b.r0 / core).ln().abs() <= b.lnq * MANTLE_STEP as f64 / 2.0, "{name}: layer 0 at {} m, its core's top at {core} m", b.r0);
        assert_eq!(b.layers, a.layers + b.mantle);
        for z in [0, 1, 100, a.layers - 1] {
            assert!((b.layer_r((z + b.mantle) as f64 + 0.5) - a.layer_r(z as f64 + 0.5)).abs() < 1e-6, "{name}: layer {z}");
        }
    }
    assert_eq!((new.bodies[3].gas, new.bodies[3].mantle), (true, 0), "the giant has no grid");
    assert_eq!(new.bodies[0].mantle, old.bodies[0].mantle, "Terra's as before");
}

/// Generation 9: a body whose core holds liquid (Luna's thin shell, heat 0.05) has the metal sea at the bottom of its
/// layer 0, as Terra (Mars too, her core all liquid, ADR 0185); one whose core is all solid (Callisto, heat 0; a rocky
/// one's floor would be iron-nickel, `Body::rock`, which no row has today) has none, and its layer 0 is the closed
/// floor (ADR 0179), which no dig takes: a rocky body's of its core's metal, iron-nickel, the icy moon's of rock (its
/// row's core is rock). The old floor's layer (generation 8's layer 0) is mantle now and digs, and the rock under it
/// is solid rock down to the floor.
#[test]
fn a_deep_body_ends_on_its_core_a_metal_sea_or_a_closed_floor_of_metal() {
    use crate::edit::{changes, Shape};
    let (n, m) = (6144, crate::bodies::moon_columns(6144));
    let mut w = World::with_grid(n, m, 1, None, None, 0.0, DEEP_BODIES);
    let metal = crate::blocks::BLOCKS.id("iron-nickel");
    for (i, name, liquid, floor) in [(1, "Luna", true, false), (2, "Mars", true, false), (4, "Callisto", false, false)] {
        let b = &w.bodies[i];
        assert_eq!((b.interior.liquid > 0.0, b.core.is_some()), (liquid, liquid), "{name}: liquid in its core, a metal sea");
        let at = |z: i32| Block { body: i as u16, face: 3, pos: IVec3::new(100, 80, z) };
        let k = b.mantle;
        assert_eq!(changes(&w, &Shape::one(at(k)), AIR, |_| false).len(), 1, "{name}: the old floor's layer digs");
        for z in (1..k).step_by(97) {
            let got = w.block(at(z));
            assert!(crate::blocks::BLOCKS.solid(got) && got != metal, "{name}: layer {z} is rock ({got})");
        }
        assert_eq!(w.closed_floor(at(0)), !liquid, "{name}");
        if !liquid {
            assert_eq!(w.block(at(0)) == metal, floor, "{name}: its floor is its core's metal, or an icy core's rock");
            let metal = w.block(at(0));
            assert!(crate::blocks::BLOCKS.solid(metal), "{name}: its floor is solid");
            assert!(changes(&w, &Shape::one(at(0)), AIR, |_| false).is_empty(), "{name}: the floor takes no dig");
            w.set_block(at(0), AIR);
            assert_eq!(w.block(at(0)), metal, "{name}: nor an edit");
        }
    }
}

/// Generation 9 changes no body's surface: the ground's radius and the first air's over it are generation 8's
/// at a spread of columns of every body with blocks.
#[test]
fn the_deep_grid_keeps_every_surface_where_it_was() {
    let (n, m) = (6144, crate::bodies::moon_columns(6144));
    let (old, new) = (World::with_grid(n, m, 1, None, None, 0.0, 8), World::with_grid(n, m, 1, None, None, 0.0, DEEP_BODIES));
    for i in [0, 1, 2, 4] {
        let (a, b) = (&old.bodies[i], &new.bodies[i]);
        for (f, x, y) in [(0u8, 10, 20), (2, a.n / 2, a.n / 3), (3, 100, 80), (5, a.n - 7, 3)] {
            let (ha, hb) = (a.col_height(f, x, y), b.col_height(f, x, y));
            assert_eq!(ha.to_bits(), hb.to_bits(), "body {i} column ({f}, {x}, {y})");
            assert!((a.layer_r(a.first_air(ha) as f64) - b.layer_r(b.first_air(hb) as f64)).abs() < 1e-6, "body {i}: the first air");
        }
    }
}

/// Step 6c: a generation 7 world has the giant's icy moon as its fifth body (6 keeps four). It is posed on the giant,
/// locked (the same face to it over an orbit), once a period by Kepler's law from Luna's month scaled by the parent's
/// density; its sphere of influence is Laplace's against the giant. It pulls by its own row: light, no field.
#[test]
fn the_icy_moon_is_posed_on_the_giant_and_locked() {
    use crate::sky::{MONTH, PERIOD};
    let (n, m) = (1536, crate::bodies::moon_columns(1536));
    assert_eq!(World::with_grid(n, m, 1, None, None, 0.0, 6).bodies.len(), 4, "a generation 6 world keeps four");
    let w = World::with_grid(n, m, 1, None, None, 0.0, 7);
    assert_eq!(w.bodies.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Terra", "Luna", "Mars", "Jupiter", "Callisto"]);
    let (j, c) = (&w.bodies[3], &w.bodies[4]);
    assert_eq!((c.parent, c.n), (3, 384));
    assert!((c.orbit / j.radius - 8.0).abs() < 1e-9);
    // the giant hangs large in its sky (real-world logic exaggerated for small worlds: the real one is 26.3 out)
    let across = 2.0 * (j.radius / c.orbit).asin().to_degrees();
    assert!((14.0..15.0).contains(&across), "the giant {across:.2} degrees across");
    // the period: Luna's month times (q / 60)^1.5 times the root of the home's mean density over the giant's
    let dens = |b: &Body| b.interior.mass / b.radius.powi(3);
    let kepler = MONTH * (8.0f64 / 60.0).powf(1.5) * (dens(&w.bodies[0]) / dens(j)).sqrt();
    assert_eq!(c.period.to_bits(), crate::sky::period(kepler).to_bits());
    let k = PERIOD / c.period;
    assert!(k == k.round() && c.period > 600.0 && c.period < MONTH, "{} s, {k} a PERIOD", c.period);
    println!("Callisto: period {:.0} s ({:.2} h of play, {k} a PERIOD; Kepler {kepler:.0} s), sphere {:.0} m", c.period, c.period / 3600.0, w.soi(4));
    // Luna keeps her month and her pose to the bit
    assert_eq!(w.bodies[1].period.to_bits(), MONTH.to_bits());
    for t in [0.0, 12_345.678, 7.7e6] {
        assert_eq!(w.pose(1, t), w.sky.moon(t));
    }
    // posed on the giant: always its orbit from it, the giant's way round the sun carrying it
    let to_giant = |t: f64| {
        let (pc, pj) = (w.pose(4, t), w.pose(3, t));
        (pc.rot.inverse() * (pj.centre - pc.centre).normalize(), (pj.centre - pc.centre).length(), pj.centre)
    };
    let (face0, _, at0) = to_giant(0.0);
    for s in 0..=24 {
        let t = c.period * s as f64 / 24.0;
        let (face, d, _) = to_giant(t);
        assert!((d / c.orbit - 1.0).abs() < 1e-9, "at {t}: {d} m from the giant");
        assert!(face.distance(face0) < 1e-9 && face.dot(DVec3::NEG_X) > 0.999_999, "the same face to the giant: {face:?}");
    }
    let (_, d, at) = to_giant(1.0e7);
    assert!(at.distance(at0) > 100.0 * c.orbit && (d / c.orbit - 1.0).abs() < 1e-9, "it follows the giant round the sun");
    // its sphere: Laplace's rule against the giant, well inside the giant's, over four of its own radii (at 8 giant radii; 15 at the real 26.3)
    let laplace = c.orbit * (c.interior.mass / j.interior.mass).powf(0.4);
    assert_eq!(w.soi(4).to_bits(), laplace.to_bits());
    assert!(c.orbit + w.soi(4) < w.soi(3) && w.soi(4) > 4.0 * c.radius, "{} m in the giant's {} m", w.soi(4), w.soi(3));
    // a point over its ground is its frame's, from the inertial frame or the giant's
    let t = w.time;
    let up = DVec3::new(0.3, 0.8, -0.5).normalize();
    let x = w.pose(4, t).to_inertial(c.centre, c.centre + up * (c.radius + 500.0));
    assert_eq!(w.locate(x).1, 4);
    let (mut pos, mut vel) = (w.from_inertial(3, x), DVec3::ZERO);
    assert!(w.reframe(&mut pos, &mut vel).is_some() && w.frame_at(pos) == 4, "handed from the giant's frame to its moon's");
    assert!((pos - (c.centre + up * (c.radius + 500.0))).length() < 1e-3);
    // its pull: its own, light (its ice), and no field
    let mean = c.interior.mass / (4.0 / 3.0 * std::f64::consts::PI * c.radius.powi(3));
    let (gc, gl) = (w.surface_g(4), w.surface_g(1));
    assert!(mean < 2000.0 && gc < 0.5 * gl && w.field(4) == 0.0, "mean {mean:.0} kg/m3, g {gc:.3} against Luna's {gl:.3}");
    let g = w.gravity(c.centre + up * (c.radius + 1.0));
    assert!(g.normalize().dot(-up) > 0.999 && (g.length() / gc - 1.0).abs() < 0.01, "{} against {gc}", g.length());
    println!("Callisto: radius {:.0} m, mean density {mean:.0} kg/m3, g {gc:.3} m/s2 (Luna {gl:.3}, Terra {:.3}), field {}", c.radius, w.surface_g(0), w.field(4));
    println!("the giant from its ground: {:.2} degrees across", 2.0 * (j.radius / (c.orbit - c.radius)).asin().to_degrees());
}

/// Terra and Luna pose to the bit as the sky had them before the rows named parents.
#[test]
fn terra_and_luna_pose_as_the_sky_does() {
    let w = World::new(1536, crate::bodies::moon_columns(1536), 1);
    for t in [0.0, 0.05, 1800.0, 12_345.678, 7.7e6, 1.0e9] {
        assert_eq!((w.pose(0, t), w.pose(1, t)), (w.sky.planet(t), w.sky.moon(t)));
    }
    assert_eq!((w.bodies[1].orbit.to_bits(), w.soi(1).to_bits()), (w.sky.moon_orbit.to_bits(), (w.sky.moon_orbit * 0.25).to_bits()));
}

/// Step 6a: a world of generation 6 has the gas giant as its fourth body, one of 5 has three. Gas has no blocks:
/// every cell of it is air and none takes an edit, its surface is its cloud tops, nothing streams or counts ore
/// there; it pulls 2.5 times Terra's pull at its cloud tops and its sphere of influence follows from its mass.
#[test]
fn a_generation_6_world_has_the_giant_whose_cells_are_air() {
    let (n, m) = (1536, crate::bodies::moon_columns(1536));
    assert_eq!(World::with_grid(n, m, 1, None, None, 0.0, 5).bodies.len(), 3, "a generation 5 world keeps three");
    let mut w = World::with_grid(n, m, 1, None, None, 0.0, 6);
    assert_eq!(w.bodies.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Terra", "Luna", "Mars", "Jupiter"]);
    let j = &w.bodies[3];
    assert!(j.gas && !w.bodies[..3].iter().any(|b| b.gas));
    assert!((j.radius / w.bodies[0].radius - 11.0).abs() < 1e-9);
    let up = DVec3::new(0.2, 0.3, 0.9).normalize();
    let g = w.gravity(j.centre + up * (j.radius + 1.0)).length() / w.surface_g(0);
    assert!((2.4..2.6).contains(&g), "{g} times Terra's pull at the cloud tops");
    assert!(w.field(3) > 3.0, "field {}", w.field(3));
    // its surface is the cloud tops everywhere; a stand there is on them
    assert_eq!((j.height(up), j.top(up), j.col_height(2, 5, 7)), (j.radius, j.radius, j.radius));
    let feet = (j.stand_point(up) - j.centre).length() - j.radius;
    assert!((0.0..2.0).contains(&feet), "{feet} m over the cloud tops");
    // every cell air, under the cloud tops too, and none can be set
    let b = w.block_at(j.centre + up * (j.radius - 3.0));
    assert_eq!(b.body, 3);
    assert_eq!((w.block(b), w.generated_block(b)), (AIR, AIR));
    w.set_block(b, BLOCKS.id("stone"));
    assert_eq!((w.block(b), w.edit_count), (AIR, 0), "no edit on gas");
    w.open_ledger();
    assert!(w.bodies[3].ores.is_empty() && w.bodies[3].caves.is_empty());
    // the sphere of influence: the home's for Mars (as 0163), from its mass and orbit for the giant, never reaching
    // another body's grid
    assert_eq!(w.soi(2).to_bits(), w.soi(0).to_bits());
    let (soi, j) = (w.soi(3), &w.bodies[3]);
    assert!(soi > 100.0 * j.radius, "{} radii", soi / j.radius);
    assert_eq!(w.frame_at(j.centre + up * (soi * 0.9)), 3);
    for i in 0..3 {
        assert!(w.bodies[i].centre.distance(j.centre) > 1.5 * (w.soi(i) + soi), "body {i}");
        assert_eq!(w.nearest(j.centre + up * (soi * 0.99)), 3, "the giant's frame is nearest the giant");
    }
}

/// A province's surface gradient, C/m, from `data/rocks.toml`.
fn gradient(name: &str) -> f32 {
    crate::rock::ROCKS.provinces.iter().find(|p| p.name == name).unwrap().heat
}

/// The geotherm (`Body::geotherm`): a sphere's steady conduction from the province's gradient at the
/// top, g R d / (R - d), worked by hand for the 4 km Terra (R 4245.43 m, her core's top 1243.46 m down at R / sqrt 2)
/// under a shield (0.12 C/m) and an arc (0.35); held at the core top's value under it. Over the molten core the last tens of
/// metres warm to its some 3000 C (4600 by the 0.65 of its radius that is molten).
#[test]
fn the_geotherm_is_a_spheres_steady_conduction_from_the_provinces_gradient() {
    let b = Body::new(DVec3::ZERO, 6144, 1);
    let (r, core) = (b.radius, b.interior.zones[crate::interior::OUTER_CORE].outer);
    assert!((r - 4245.43).abs() < 0.01 && (r - core - 1243.46).abs() < 0.01, "R {r}, core top {core}");
    for (p, want) in [("shield", [6.072, 25.187, 166.2, 2990.0]), ("volcanic arc", [17.709, 73.461, 466.1, 2990.0])] {
        let g = gradient(p);
        for (d, t) in [50.0, 200.0, 1000.0, r - core].into_iter().zip(want) {
            let got = b.geotherm(g, r, r - d);
            assert!((got - t).abs() < if d < 500.0 { 0.01 } else { 1.0 }, "{p}, {d} m down: {got} C over the ground, by hand {t}");
        }
        assert_eq!(b.geotherm(g, r, core - 100.0), b.geotherm(g, r, core), "held at the core's top under it");
        assert_eq!(b.geotherm(g, r, r + 5.0), 0.0, "nothing over the top");
        // what formed the rock is the province's heat alone
        assert!((b.conduction(g, r, core) - if p == "shield" { 211.022 } else { 615.480 }).abs() < 0.01, "{p}, at the core's top");
    }
}

/// Luna by the same rule from her own rows (her mare's 0.02 C/m, her radius, her small core a fifth of it): a far
/// shallower curve than Terra's shield at every depth; by hand 4.842 C at 200 m, and at her core's top
/// 919.84 m down the 230 of a core a twentieth molten (91.98 by conduction alone).
#[test]
fn lunas_geotherm_is_shallower_than_terras_by_the_same_rule() {
    let w = World::with_grid(6144, crate::bodies::moon_columns(6144), 1, None, None, 0.0, GENERATION);
    let (terra, luna) = (&w.bodies[0], &w.bodies[1]);
    let (gt, gl) = (gradient("shield"), gradient("mare"));
    let (rl, cl) = (luna.radius, luna.interior.zones[crate::interior::OUTER_CORE].outer);
    assert!((rl - 1149.80).abs() < 0.01 && (rl - cl - 919.84).abs() < 0.01, "Luna's R {rl}, core top {cl}");
    let (at200, core) = (luna.geotherm(gl, rl, rl - 200.0), luna.geotherm(gl, rl, cl));
    assert!((at200 - 4.842).abs() < 0.01 && (core - 230.0).abs() < 0.01, "{at200} C at 200 m, {core} C at her core's top");
    for d in [10.0, 50.0, 200.0, 900.0] {
        assert!(luna.geotherm(gl, rl, rl - d) < terra.geotherm(gt, terra.radius, terra.radius - d), "{d} m down");
    }
}

/// A body past 255 keeps its number (ADR 0355, 1024 bodies): in a block, its chunk, a liquid column and an aquifer
/// cell; and a body under 128 is the same bytes in a save or a message as when it was one byte (postcard writes a
/// u16 under 128 as that byte), so old saves load as they are.
#[test]
fn a_body_past_255_keeps_its_number_and_old_bytes_still_read() {
    use crate::liquid::Col;
    for body in [0u16, 1, 4, 255, 256, 700, 1023] {
        let b = Block { body, face: 5, pos: IVec3::new(-3, 7, 2) };
        assert_eq!(b.chunk().body, body);
        let c = Col::new(body, 5, 0xFF_FFFF, 12_345);
        assert_eq!((c.body(), c.face(), c.i(), c.j()), (body, 5, 0xFF_FFFF, 12_345), "column of body {body}");
        assert_eq!(crate::liquid::word_body(crate::liquid::body_word(body) | 0xF_FFFF_FFFF_FFFF), body);
    }
    // a column of a body under 256 is the number it was (saves hold them)
    assert_eq!(Col::new(4, 3, 9, 8).0, 4u64 << 56 | 3u64 << 48 | 9 << 24 | 8);
    #[derive(serde::Serialize)]
    struct Was {
        body: u16,
        face: u8,
        pos: IVec3,
    }
    let was = postcard::to_allocvec(&Was { body: 4, face: 2, pos: IVec3::new(1, -2, 3) }).unwrap();
    assert_eq!(postcard::from_bytes::<Block>(&was).unwrap(), Block { body: 4, face: 2, pos: IVec3::new(1, -2, 3) });
}

/// The look-ahead's velocity is the camera's over the ground: the shared coordinates turn with their body, so a player
/// standing reads nothing and one walking reads the walk, on every body (2026-12-04 to 12-07 the orbit was taken off
/// them again: 87 km/s standing on Terra, and the look-ahead aimed along it). A change of frame is no step.
#[test]
fn the_velocity_over_the_ground_is_the_walk() {
    let w = World::new(1536, 64, 1337);
    let dt = 1.0 / 60.0;
    for b in 0..3 {
        let body = &w.bodies[b];
        let at = body.centre + glam::DVec3::Y * (body.radius + 2.0);
        let step = glam::DVec3::X * 5.0 * dt;
        assert_eq!(w.ground_vel(at, at, dt), glam::DVec3::ZERO, "standing on body {b}");
        assert!((w.ground_vel(at, at + step, dt) - glam::DVec3::X * 5.0).length() < 1e-3, "walking on body {b}");
    }
    let at = |b: usize| w.bodies[b].centre + glam::DVec3::Y * (w.bodies[b].radius + 2.0);
    assert_eq!(w.ground_vel(at(0), at(1), dt), glam::DVec3::ZERO, "from one body's frame to another's");
}

/// `World::new` and its family build the newest generation (the developer, 2026-12-05: "it should always be newest
/// gen"), so tests and probes see the worlds players play, not generation 0's hand-set months.
#[test]
fn the_plain_world_is_of_the_newest_generation() {
    let w = World::new(256, 32, 1);
    assert_eq!((w.bodies[0].gen, w.rows.len()), (GENERATION, crate::bodies::of(GENERATION).len()));
}

/// The flat world (`FLAT`, the developer 2026-12-09): every column of the planet at one height, grass over dirt over
/// rock, no cave, ore, plant, sea or river; its generation known to saves.
#[test]
fn a_flat_world_is_one_height_in_layers_with_nothing_in_the_way() {
    let n = 768;
    let w = World::with_grid(n, crate::bodies::moon_columns(n), 1, Some(crate::bake::flat(1, n)), None, 0.0, FLAT);
    let b = &w.bodies[0];
    assert!(known_generation(FLAT).is_ok());
    assert!(b.caves.is_empty() && b.ores.is_empty(), "{} caves, {} ores", b.caves.len(), b.ores.len());
    let top = b.first_air(b.col_height(0, n / 2, n / 2));
    for f in 0..6u8 {
        for (i, j) in [(1, 1), (n / 3, n / 2), (n / 2, n / 2), (n - 2, 7), (n / 5, n - 3)] {
            assert_eq!(b.first_air(b.col_height(f, i, j)), top, "face {f} column {i} {j}");
            assert!(b.col_plants(f, i, j).is_empty(), "a plant at face {f} column {i} {j}");
            let at = |z: i32| w.generated_block(Block { body: 0, face: f, pos: IVec3::new(i, j, top + z) });
            assert_eq!(at(0), crate::blocks::AIR, "air over the ground at face {f} {i} {j}");
            let (grass, dirt) = (crate::blocks::BLOCKS.get(at(-1)).unwrap(), crate::blocks::BLOCKS.get(at(-3)).unwrap());
            assert!(grass.name.contains("grass") && dirt.name == "dirt", "{} over {}", grass.name, dirt.name);
            assert!(crate::blocks::BLOCKS.solid(at(-12)) && at(-12) != at(-3), "rock under the dirt");
        }
    }
    let sea = b.sea.unwrap_or(f64::NEG_INFINITY);
    assert!((top as f64) > sea + 8.0, "the ground {top} well over the sea {sea}");
}

/// A column's gaps (`Ground::gaps`) with many edits in it, cell by cell as the blocks are: holes dug under its floor
/// and blocks set over it, every other layer (the walk over the sorted edits that replaced a find a layer, perf of
/// bugs/2026-12-09_19-45-46; under cfg(test) each layer is also checked against the find).
#[test]
fn a_column_with_many_edits_has_its_blocks_gaps() {
    let mut w = World::new(768, 32, 1);
    let c = Col::new(0, 2, 40, 70);
    let floor = w.ground().gaps(c).last().unwrap().0;
    let at = |z: i32| Block { body: 0, face: 2, pos: IVec3::new(40, 70, z) };
    let stone = BLOCKS.id("stone");
    for k in 1..=25 {
        w.set_block(at(floor - 2 * k), AIR);
        w.set_block(at(floor + 2 * k), stone);
    }
    let gaps = w.ground().gaps(c);
    for z in floor - 55..floor + 55 {
        let open = gaps.iter().any(|&(lo, hi)| (lo..hi).contains(&z));
        assert_eq!(open, !BLOCKS.solid(w.block(at(z))), "layer {z} (floor {floor}): gaps {gaps:?}");
    }
}

/// The worlds that turn on their own from generation 40 on are flown to, stood on and lit as any: a ship's place and speed go into their
/// frame and back unchanged, what stands there turns with them, and panels see the sun rise and set.
#[test]
fn a_world_that_turns_on_its_own_is_landed_on_and_lit() {
    let mut w = World::new(12288, 3328, 1);
    for name in ["Hyperion", "Phoebe", "Nereid", "Mars"] {
        let b = crate::bodies::find(name).unwrap();
        let r = w.bodies[b].radius;
        for t in [0.0, 5000.0, 777_777.0] {
            w.time = t;
            let me = w.pose(b, t);
            // in from just outside its reach, at some speed that is not its own
            let away = DVec3::new(0.3, -0.5, 0.8).normalize();
            let (mut p, out) = w.locate(me.centre + away * w.soi(b) * 0.95);
            assert_eq!(out, b, "{name}: its own frame there");
            let real = |w: &World, p: DVec3, v: DVec3| {
                let f = w.frame_at(p);
                (w.to_inertial(p), w.pose(f, w.time).rot * v + w.frame_vel(f, p))
            };
            let mut v = DVec3::new(3.0, -20.0, 7.0);
            p = w.bodies[b].centre + (p - w.bodies[b].centre) * 1.06;
            let was = real(&w, p, v);
            w.reframe(&mut p, &mut v).unwrap_or_else(|| panic!("{name}: out of its reach"));
            assert_ne!(w.frame_at(p), b);
            // (rounding and the half tenth of a second the frame's speed is measured over)
            let now = real(&w, p, v);
            assert!((now.0 - was.0).length() < 0.01 && (now.1 - was.1).length() < 0.01, "{name} at {t}: {was:?} {now:?}");
            // what stands on it goes round with it at its day's speed, not wildly: no more than a turn a day
            let stood = w.bodies[b].centre + DVec3::X * r;
            let own = w.frame_vel(b, stood) - w.frame_vel(b, w.bodies[b].centre);
            let most = std::f64::consts::TAU * r * (1.0 / w.bodies[b].day.abs() + w.bodies[b].tumble.map_or(0.0, |k| 1.0 / k[1]));
            assert!(own.length() > 0.0 && own.length() <= most * 1.01, "{name}: {} of {most} m/s", own.length());
        }
        // the sun goes over a panel on its middle within two of its days, and under
        let day = w.bodies[b].day.abs();
        let high: Vec<f64> = (0..200).map(|k| crate::power::sun_at(&w, b, k as f64 * day / 100.0).0.dot(DVec3::X)).collect();
        assert!(high.iter().any(|h| *h > 0.7) && high.iter().any(|h| *h < -0.7), "{name}");
    }
}
