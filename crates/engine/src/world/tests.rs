/// The developer's rule for Terra and Luna (ADR 0041): Luna is 3.7 times smaller than Terra and 30 Terra
/// diameters away, centre to centre, on every planet size; and from the ground under Luna at a new moon on
/// the ecliptic, Luna covers the sun, a little bigger as the Moon on a total eclipse: totality a few
/// hundredths of Luna's radius wide (some 60 m on the 4 km Terra, about 2 s), and a sun Luna's size would
/// not be total.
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
    let World { bodies, edits, water, sky, time, .. } = &mut w;
    assert!(water.pour(&Solid::at(bodies, edits, sky, *time), World::col(pit[1]), pit[1].pos.z, 2 * crate::liquid::U));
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

/// Step 6c: a generation 7 world has the giant's icy moon as its fifth body (6 keeps four). It is posed on the giant
/// (its distance from it constant, following it round the sun), locked (the same face to it over an orbit), once a
/// period by Kepler's law scaled from Luna's month by the parent's mean density (an hour or more of play, a whole
/// fraction of PERIOD); its sphere of influence is Laplace's against the giant, inside the giant's, and a point near
/// it belongs to its frame though the giant's sphere holds it too. It pulls by its own row: light, no field. Luna's
/// period and pose keep their bits.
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

/// Below the cloud tops is not built (step 6a): they hold a player as a floor, under the giant's pull; nothing
/// there is solid to the blocks.
#[test]
fn the_cloud_tops_hold_a_falling_player() {
    let w = World::with_grid(1536, crate::bodies::moon_columns(1536), 1, None, None, 0.0, 6);
    let j = &w.bodies[3];
    let up = DVec3::new(0.6, -0.2, 0.7).normalize();
    let mut p = crate::phys::Player::at(j.centre + up * (j.radius + 20.0), up.any_orthonormal_vector());
    for _ in 0..240 {
        crate::phys::step(&w, &mut p, &crate::phys::Input::default(), 1.0 / 60.0);
    }
    let over = (p.pos - j.centre).length() - j.radius;
    assert!(p.on_ground && (0.0..0.1).contains(&over), "{over} m over the cloud tops, on the ground {}", p.on_ground);
    assert_eq!(w.frame_at(p.pos), 3);
    // one found inside the sphere (a bad save, `at=` under the radius, a teleport) is put out on the cloud tops
    // along its radius at its next step, and walks from there
    for deep in [0.5, 1000.0, j.radius * 0.5] {
        let mut p = crate::phys::Player::at(j.centre + up * (j.radius - deep), up.any_orthonormal_vector());
        crate::phys::step(&w, &mut p, &crate::phys::Input::default(), 1.0 / 60.0);
        let over = (p.pos - j.centre).length() - j.radius;
        assert!((0.0..0.1).contains(&over) && (p.pos - j.centre).normalize().dot(up) > 0.999999, "{deep} m in: {over} m over");
        assert!(!crate::phys::inside(&w, &p));
        let at = p.pos;
        for _ in 0..30 {
            crate::phys::step(&w, &mut p, &crate::phys::Input { mv: [0.0, 1.0], ..Default::default() }, 1.0 / 60.0);
        }
        assert!(p.pos.distance(at) > 1.0, "{deep} m in: it walks on");
    }
}

/// A province's surface gradient, C/m, from `data/rocks.toml`.
fn gradient(name: &str) -> f32 {
    crate::rock::ROCKS.provinces.iter().find(|p| p.name == name).unwrap().heat
}

/// The geotherm (generation 11, `Body::geotherm`): a sphere's steady conduction from the province's gradient at the
/// top, g R d / (R - d), worked by hand for the 4 km Terra (R 4245.43 m, her core's top 1243.46 m down at R / sqrt 2)
/// under a shield (0.12 C/m) and an arc (0.35); held at the core top's value under it; generation 10 the line.
#[test]
fn the_geotherm_is_a_spheres_steady_conduction_from_the_provinces_gradient() {
    let mut b = Body::new(DVec3::ZERO, 6144, 1);
    b.gen = GEOTHERM;
    let (r, core) = (b.radius, b.interior.zones[crate::interior::OUTER_CORE].outer);
    assert!((r - 4245.43).abs() < 0.01 && (r - core - 1243.46).abs() < 0.01, "R {r}, core top {core}");
    for (p, want) in [("shield", [6.072, 25.187, 156.975, 211.022]), ("volcanic arc", [17.709, 73.461, 457.844, 615.480])] {
        let g = gradient(p);
        for (d, t) in [50.0, 200.0, 1000.0, r - core].into_iter().zip(want) {
            let got = b.geotherm(g, r, r - d);
            assert!((got - t).abs() < 0.01, "{p}, {d} m down: {got} C over the ground, by hand {t}");
        }
        assert_eq!(b.geotherm(g, r, core - 100.0), b.geotherm(g, r, core), "held at the core's top under it");
        assert_eq!(b.geotherm(g, r, r + 5.0), 0.0, "nothing over the top");
    }
    b.gen = VOLCANOES;
    assert_eq!(b.geotherm(0.12, r, r - 1000.0), 0.12 * 1000.0, "generation 10: the line, to the bit");
}

/// Luna by the same rule from her own rows (her mare's 0.02 C/m, her radius, her small core a fifth of it): a far
/// shallower curve than Terra's shield at every depth; by hand 4.842 C at 200 m and 91.98 at her core's top 919.84 m down.
#[test]
fn lunas_geotherm_is_shallower_than_terras_by_the_same_rule() {
    let w = World::with_grid(6144, crate::bodies::moon_columns(6144), 1, None, None, 0.0, GENERATION);
    let (terra, luna) = (&w.bodies[0], &w.bodies[1]);
    let (gt, gl) = (gradient("shield"), gradient("mare"));
    let (rl, cl) = (luna.radius, luna.interior.zones[crate::interior::OUTER_CORE].outer);
    assert!((rl - 1149.80).abs() < 0.01 && (rl - cl - 919.84).abs() < 0.01, "Luna's R {rl}, core top {cl}");
    let (at200, core) = (luna.geotherm(gl, rl, rl - 200.0), luna.geotherm(gl, rl, cl));
    assert!((at200 - 4.842).abs() < 0.01 && (core - 91.98).abs() < 0.01, "{at200} C at 200 m, {core} C at her core's top");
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

/// A fragment added at runtime (ADR 0357) is the body a world built with its row would have: the same size, orbit,
/// month, pull and poses, its grid on -x (the rows' run along +x), its surface in its own frame; the bodies before it
/// do not change by a bit, and one from no body is refused.
#[test]
fn a_fragment_added_is_the_body_its_row_builds() {
    let rows = crate::bodies::parse(FOUR).unwrap();
    for gen in [0, GENERATION] {
        let sizes = crate::bodies::sizes(&rows, 512, 128);
        let make = || World::of(&rows, sizes.iter().map(|&n| (n, None)).collect(), 3, 0.0, gen);
        let (before, mut w) = (make(), make());
        let f = crate::bodies::Fragment { name: "B fragment 1".into(), from: 1, size: 8.0, orbit: (3.0, 0.0), cut: None };
        assert!(w.add_fragment(crate::bodies::Fragment { from: 4, ..f.clone() }).is_err(), "no body 4 yet");
        assert_eq!(w.add_fragment(f.clone()), Ok(4));
        let mut all = rows.clone();
        all.push(crate::bodies::Row::fragment(&rows, &f));
        assert_eq!((&w.rows, &w.fragments), (&all, &vec![f.clone()]));
        let n = crate::bodies::sizes(&all, 512, 128);
        let built = World::of(&all, n.iter().map(|&n| (n, None)).collect(), 3, 0.0, gen);
        let same = |a: &Body, b: &Body| {
            assert_eq!((a.name.as_str(), a.n, a.parent, a.radius.to_bits(), a.orbit.to_bits(), a.period.to_bits(), a.day.to_bits(), a.year.to_bits()), (b.name.as_str(), b.n, b.parent, b.radius.to_bits(), b.orbit.to_bits(), b.period.to_bits(), b.day.to_bits(), b.year.to_bits()));
            assert_eq!((a.interior.mass.to_bits(), a.interior.surface_g.to_bits(), a.interior.field.to_bits()), (b.interior.mass.to_bits(), b.interior.surface_g.to_bits(), b.interior.field.to_bits()));
            assert_eq!(a.col_height(2, 17, 23).to_bits(), b.col_height(2, 17, 23).to_bits());
        };
        for i in 0..4 {
            same(&w.bodies[i], &before.bodies[i]);
            assert_eq!(w.bodies[i].centre, before.bodies[i].centre);
        }
        same(&w.bodies[4], &built.bodies[4]);
        assert_eq!(w.bodies[4].centre, -MOON_AT * 4.0);
        assert_eq!(w.bodies[4].n, 64);
        // (it moves by live gravity from where its circle had it now, ADR 0358: the same pose at the world's time)
        let (a, b) = (w.pose(4, w.time), built.pose(4, w.time));
        assert!((a.centre - b.centre).length() < 1e-3 && a.rot.angle_between(b.rot) < 1e-9, "{a:?} against {b:?}");
        let top = w.bodies[4].centre + DVec3::new(0.2, -0.3, 0.9).normalize() * (w.bodies[4].radius + 1.0);
        assert_eq!(w.frame_at(top), 4);
        assert_eq!(w.locate(w.to_inertial(top)).1, 4);
        assert_eq!(w.nearest(top), 4);
        for i in 0..4 {
            assert_eq!(w.frame_at(w.bodies[i].centre), i);
        }
    }
}

/// A world of FOUR's rows of the real gravity (ADR 0180) for the free bodies' tests (ADR 0358), and a fragment of the
/// home `k` radii out.
fn free_world() -> World {
    let rows = crate::bodies::parse(FOUR).unwrap();
    let sizes = crate::bodies::sizes(&rows, 512, 128);
    World::of(&rows, sizes.iter().map(|&n| (n, None)).collect(), 3, 0.0, GENERATION)
}
fn piece(k: usize, orbit: f64) -> crate::bodies::Fragment {
    crate::bodies::Fragment { name: format!("A fragment {k}"), from: 0, size: 8.0, orbit: (orbit, 0.0), cut: None }
}
/// The world's clock and its free bodies a tick on, as the server's tick moves them.
fn tick_free(w: &mut World) {
    w.time += 1.0 / crate::net::TICK_HZ;
    let t = w.time;
    w.free_to(t);
}

/// A lone fragment started on its analytic circle (ADR 0358) stays on it under live gravity: its distance from its
/// parent within 0.5 % over a whole orbit, back where it started, its energy all but unchanged (the other bodies'
/// tides move it a little).
#[test]
fn a_lone_free_fragment_keeps_the_circle_it_started_on() {
    let mut w = free_world();
    w.time = 1234.5;
    let i = w.add_fragment(piece(1, 6.0)).unwrap();
    let (b, t0, s0) = (w.bodies[i].clone(), w.time, w.free[i].unwrap());
    assert_eq!(s0.t, t0);
    let circle = w.sky.circle(w.pose(0, t0).centre, b.orbit, b.period, t0);
    assert!((w.pose(i, t0).centre - circle.centre).length() < 1e-3, "it starts where its circle had it");
    let gm = w.big_g() * (w.bodies[0].interior.mass + b.interior.mass);
    let energy = |s: &crate::bodies::Free| 0.5 * s.v.length_squared() - gm / s.p.length();
    let ticks = (b.period * crate::net::TICK_HZ).round() as usize;
    let mut worst: f64 = 0.0;
    for k in 1..=ticks {
        tick_free(&mut w);
        worst = worst.max((w.free[i].unwrap().p.length() / b.orbit - 1.0).abs());
        if k == ticks / 2 {
            let half = w.free[i].unwrap().p + s0.p;
            assert!(half.length() < 0.01 * b.orbit, "half an orbit on it is across its parent: {:.1} m off", half.length());
        }
    }
    let s = w.free[i].unwrap();
    assert!((s.t - w.time).abs() < 1e-6, "stepped to the world's time: {} against {}", s.t, w.time);
    assert!(worst < 0.005, "off its circle by {:.4} of its orbit", worst);
    assert!((s.p - s0.p).length() < 0.01 * b.orbit, "a whole orbit on it is back where it started: {:.1} m off", (s.p - s0.p).length());
    // (not kept exactly: the other bodies' tides work on it)
    assert!(((energy(&s) - energy(&s0)) / energy(&s0)).abs() < 1e-3, "energy drifted {:e}", (energy(&s) - energy(&s0)) / energy(&s0));
}

/// Two fragments of one parent placed overlapping and closing (ADR 0358) are pushed out to touching and stay so: they
/// settle on each other, neither passing through nor flying apart.
#[test]
fn free_fragments_that_meet_settle_touching() {
    let mut w = free_world();
    let (a, b) = (w.add_fragment(piece(1, 6.0)).unwrap(), w.add_fragment(piece(2, 6.0)).unwrap());
    let touch = w.bodies[a].radius + w.bodies[b].radius;
    let sa = w.free[a].unwrap();
    // the second half a touch over the first, off the orbit's plane, falling onto it at 2 m/s
    let n = (sa.base * DVec3::Z).normalize();
    w.free[b] = Some(crate::bodies::Free { p: sa.p + n * touch * 0.5, v: sa.v - n * 2.0, ..sa });
    for k in 0..(120.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
        let (pa, pb) = (w.free[a].unwrap(), w.free[b].unwrap());
        let d = (pb.p - pa.p).length();
        assert!(d > touch * (1.0 - 1e-6), "tick {k}: overlapping, {d:.2} m apart against {touch:.2}");
        assert!(d < touch * 1.02, "tick {k}: flew apart, {d:.2} m against {touch:.2}");
    }
    let (pa, pb) = (w.free[a].unwrap(), w.free[b].unwrap());
    assert!((pb.v - pa.v).length() < 0.5, "they move together: {:.2} m/s apart", (pb.v - pa.v).length());
}

/// Two fragments on one circle and phase (two `/fragment 8` from one body: the bug hunt's W1) start all but on top of
/// each other: their pull inside each other is a ball's, bounded, not a point's, so the contact parts them to touching
/// at walking speed instead of flinging them apart faster than light.
#[test]
fn two_fragments_on_one_circle_part_gently() {
    let mut w = free_world();
    // (the second a minute after the first: the first has left the circle by the tides' millimetres)
    let a = w.add_fragment(piece(1, 6.0)).unwrap();
    for _ in 0..(60.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
    }
    let b = w.add_fragment(piece(2, 6.0)).unwrap();
    let gap = (w.pose(b, w.time).centre - w.pose(a, w.time).centre).length();
    assert!(gap < 1.0, "on top of each other: {gap} m");
    for k in 0..(10.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
        let (sa, sb) = (w.free[a].unwrap(), w.free[b].unwrap());
        assert!(sa.finite() && sb.finite(), "tick {k}: {sa:?} {sb:?}");
        assert!((sb.v - sa.v).length() < 20.0, "tick {k}: flung apart at {:.3e} m/s", (sb.v - sa.v).length());
    }
}

/// A free home (ADR 0358: its fragment pulls it) falls with everything in its frame (the bug hunt's W3): at its centre
/// nothing is left of the other bodies' pull, and on its surface their pull is a tide, the same out on both sides.
#[test]
fn a_free_homes_frame_falls_with_it() {
    let mut w = free_world();
    let i = w.add_fragment(crate::bodies::Fragment { name: "A fragment 1".into(), from: 0, size: 2.0, orbit: (4.0, 0.0), cut: None }).unwrap();
    tick_free(&mut w);
    assert!(w.free[0].is_some() && w.bodies[0].parent == INERTIAL);
    let c = w.nominal(0);
    assert!(w.gravity(c).length() < 1e-9, "at the centre {:e} m/s2", w.gravity(c).length());
    // toward the piece and away from it, a radius out: the home's own pull the same, each side's left over pulled out
    let to = (w.pose(0, w.time).from_inertial(c, w.pose(i, w.time).centre) - c).normalize();
    let r = w.bodies[0].radius;
    let (near, far) = (w.gravity(c + to * r) + to * w.surface_g(0), w.gravity(c - to * r) - to * w.surface_g(0));
    assert!(near.dot(to) > 0.0 && far.dot(to) < 0.0, "a tide stretches it: {near} {far}");
}

/// With no fragment nothing is free (ADR 0358): stepping leaves every body on its analytic orbit to the bit. With one,
/// the home leaves its orbit (its piece pulls it) but turns as its row does, and a free body's pose does not jump across
/// a step: the pose extrapolated before it is the stepped one after.
#[test]
fn free_bodies_leave_the_rows_poses_and_move_smoothly() {
    let plain = free_world();
    let mut w = free_world();
    for _ in 0..40 {
        tick_free(&mut w);
    }
    assert!(w.free.iter().all(Option::is_none));
    for f in 0..w.bodies.len() {
        for t in [0.0, 777.0, 1.0e6, w.time] {
            assert_eq!(w.pose(f, t), plain.pose(f, t), "body {f} at {t}");
        }
        assert_eq!(w.soi(f).to_bits(), plain.soi(f).to_bits());
    }
    let i = w.add_fragment(piece(1, 6.0)).unwrap();
    for _ in 0..40 {
        tick_free(&mut w);
    }
    assert!(w.free[0].is_some(), "the home is its piece's dominant body: it is free");
    assert_eq!(w.pose(0, w.time).rot, plain.pose(0, w.time).rot);
    for _ in 0..40 {
        let ahead = w.pose(i, w.time + 1.0 / crate::net::TICK_HZ);
        tick_free(&mut w);
        let now = w.pose(i, w.time);
        assert!((now.centre - ahead.centre).length() < 0.01, "jumped {:.4} m", (now.centre - ahead.centre).length());
        assert!(now.rot.angle_between(ahead.rot) < 1e-6);
    }
}

/// A point on a moving fragment's ground keeps its frame (ADR 0358): over a minute of steps it is in the fragment's
/// frame, `reframe` leaves it there and `locate` finds it there.
#[test]
fn a_point_on_a_free_fragment_keeps_its_frame() {
    let mut w = free_world();
    let i = w.add_fragment(piece(1, 6.0)).unwrap();
    let top = w.bodies[i].centre + DVec3::new(0.2, -0.3, 0.9).normalize() * (w.bodies[i].radius + 1.0);
    let start = w.pose(i, w.time).centre;
    for k in 0..(60.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
        let (mut pos, mut vel) = (top, DVec3::ZERO);
        assert_eq!((w.frame_at(top), w.reframe(&mut pos, &mut vel), pos), (i, None, top), "tick {k}");
        assert_eq!(w.locate(w.to_inertial(top)).1, i, "tick {k}");
    }
    assert!((w.pose(i, w.time).centre - start).length() > 100.0, "the fragment moved");
}

/// What `step_free` costs a server tick with 20 fragments (ADR 0358): printed, for the report and `docs/perf-debt.md`.
#[test]
fn free_steps_cost_with_twenty_fragments() {
    let mut w = free_world();
    for k in 0..20 {
        let i = w.add_fragment(piece(k + 1, 6.0 + k as f64)).unwrap();
        // (not all on one line: each on its own circle's phase)
        let mut s = w.free[i].unwrap();
        s.p = DQuat::from_axis_angle((s.base * DVec3::Z).normalize(), k as f64 * 0.3) * s.p;
        s.v = DQuat::from_axis_angle((s.base * DVec3::Z).normalize(), k as f64 * 0.3) * s.v;
        w.free[i] = Some(s);
    }
    let n = 2000;
    let t = std::time::Instant::now();
    for _ in 0..n {
        tick_free(&mut w);
    }
    let live = w.free.iter().flatten().filter(|s| s.live).count();
    println!("step_free, 20 fragments ({live} of the {} free bodies live): {:.1} us a tick", w.free_states().len(), t.elapsed().as_secs_f64() / n as f64 * 1e6);
}

/// A free body's pose away from its state's time is its two-body orbit (ADR 0358, `kepler`): a lone fragment's pose
/// an hour ahead is where stepping it an hour takes it, within 0.5 % of its distance; and `kepler` is exact on a
/// circle and runs back to where it started.
#[test]
fn a_free_pose_an_hour_ahead_is_where_stepping_takes_it() {
    let mut w = free_world();
    // (3 radii out, where the other bodies' tides are small beside its parent's pull)
    let i = w.add_fragment(piece(1, 3.0)).unwrap();
    // (from its parent: the home's own motion an hour on is its orbit round the sun, without its moons' pull)
    let from = |w: &World, t: f64| w.pose(i, t).centre - w.pose(0, t).centre;
    let ahead = from(&w, w.time + 3600.0);
    for _ in 0..(3600.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
    }
    let (now, d) = (from(&w, w.time), w.free[i].unwrap().p.length());
    assert!((now - ahead).length() < 0.005 * d, "{:.1} m off at {d:.0} m", (now - ahead).length());
    // on a circle of radius 1000 m round mu, a quarter of its period turns it a quarter
    let (mu, r): (f64, f64) = (4.0e9, 1000.0);
    let v = (mu / r).sqrt();
    let quarter = std::f64::consts::FRAC_PI_2 * r / v;
    let (p, q) = kepler(DVec3::X * r, DVec3::Y * v, mu, quarter);
    assert!((p - DVec3::Y * r).length() < 1e-6 * r && (q + DVec3::X * v).length() < 1e-6 * v, "{p} {q}");
    // an ellipse and a hyperbola, there and back
    for v0 in [DVec3::new(0.3, 1.1, 0.2) * v, DVec3::new(0.1, 1.6, 0.0) * v] {
        let (p, q) = kepler(DVec3::X * r, v0, mu, 777.0);
        let (p, q) = kepler(p, q, mu, -777.0);
        assert!((p - DVec3::X * r).length() < 1e-6 * r && (q - v0).length() < 1e-6 * v, "{p} {q}");
    }
}

/// A free body is pulled by every body, not only its parent (ADR 0358): a fragment of the moon B leaves the two-body
/// orbit round B under A's tide by metres in an orbit (here about a tenth of its distance: A pulls hard, 30 of its
/// radii off), not by more than a quarter.
#[test]
fn a_free_fragment_feels_the_tides_of_other_bodies() {
    let mut w = free_world();
    let i = w.add_fragment(crate::bodies::Fragment { name: "B fragment 1".into(), from: 1, size: 32.0, orbit: (4.0, 0.0), cut: None }).unwrap();
    let (s0, period) = (w.free[i].unwrap(), w.bodies[i].period);
    let mu = w.big_g() * (w.bodies[1].interior.mass + w.bodies[i].interior.mass);
    for _ in 0..(period * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
    }
    let s = w.free[i].unwrap();
    let alone = kepler(s0.p, s0.v, mu, s.t - s0.t).0;
    let off = (s.p - alone).length();
    assert!(off > 1.0 && off < 0.25 * s.p.length(), "{off:.2} m off its two-body orbit at {:.0} m", s.p.length());
}

/// Pieces that land sliding on each other come to rest together (ADR 0358): friction takes the slide, so after a
/// while they move as one.
#[test]
fn sliding_pieces_come_to_rest_on_each_other() {
    let mut w = free_world();
    let (a, b) = (w.add_fragment(piece(1, 6.0)).unwrap(), w.add_fragment(piece(2, 6.0)).unwrap());
    let touch = w.bodies[a].radius + w.bodies[b].radius;
    let sa = w.free[a].unwrap();
    let n = (sa.base * DVec3::Z).normalize();
    // the second just touching the first off the orbit's plane, sliding along it at 3 m/s
    let along = n.cross(sa.p).normalize();
    w.free[b] = Some(crate::bodies::Free { p: sa.p + n * touch, v: sa.v + along * 3.0 - n * 0.5, ..sa });
    for _ in 0..(300.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
    }
    let (pa, pb) = (w.free[a].unwrap(), w.free[b].unwrap());
    // (where they touch, their turning with them)
    let (d, n) = (pb.p - pa.p, (pb.p - pa.p).normalize());
    let turn = |s: &crate::bodies::Free| (s.base * DVec3::Z) * s.spin;
    let rel = (pb.v + turn(&pb).cross(-n * w.bodies[b].radius)) - (pa.v + turn(&pa).cross(n * w.bodies[a].radius));
    let slide = rel - n * rel.dot(n);
    assert!(slide.length() < 0.05, "still sliding at {:.3} m/s", slide.length());
    assert!(d.length() < touch * 1.02, "apart: {:.1} m against {touch:.1}", d.length());
}

/// The home is a body like any (ADR 0358): a piece an eighth of its mass beside it is live with it on the n-body, and
/// the home recoils from it (and gave it its momentum when it was made), the two falling round their common centre,
/// which keeps to the home's own orbit.
#[test]
fn the_home_recoils_from_a_heavy_piece() {
    // (against the home free without it: its moons pull it off its analytic orbit too)
    let mut plain = free_world();
    plain.set_mass(0, plain.mass(0));
    let mut w = free_world();
    let i = w.add_fragment(crate::bodies::Fragment { name: "A fragment 1".into(), from: 0, size: 2.0, orbit: (3.0, 0.0), cut: None }).unwrap();
    let centre = |w: &World| (w.pose(0, w.time).centre * w.mass(0) + w.pose(i, w.time).centre * w.mass(i)) / (w.mass(0) + w.mass(i));
    let start = centre(&w) - plain.pose(0, w.time).centre;
    for _ in 0..(120.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
        tick_free(&mut plain);
    }
    assert!(w.free[0].is_some_and(|s| s.live) && w.free[i].is_some_and(|s| s.live), "both live: {:?} {:?}", w.free[0], w.free[i]);
    let rail = plain.pose(0, w.time).centre;
    let (moved, off) = ((w.pose(0, w.time).centre - rail).length(), (centre(&w) - rail - start).length());
    assert!(moved > 10.0, "the home moved {moved:.1} m off its orbit");
    assert!(off < 0.1 * moved, "the common centre {off:.1} m off it, the home {moved:.1} m");
}

/// A light piece far from everything but its dominant body rides Kepler rails round it (ADR 0358); a second brought
/// within three of its Hill radii takes both onto the n-body, and the step is the same each time (deterministic).
#[test]
fn a_lone_light_piece_rides_rails_and_an_encounter_takes_it_live() {
    let run = || {
        let mut w = free_world();
        let (a, b) = (w.add_fragment(piece(1, 6.0)).unwrap(), w.add_fragment(piece(2, 12.0)).unwrap());
        tick_free(&mut w);
        let rails = (w.free[a].unwrap().live, w.free[b].unwrap().live, w.free[a].unwrap().around, w.free[0].unwrap().live);
        let (mut s, pb) = (w.free[a].unwrap(), w.free[b].unwrap().p);
        s.p = pb.normalize() * (pb.length() - 4.0 * w.bodies[a].radius);
        w.free[a] = Some(s);
        tick_free(&mut w);
        (rails, (w.free[a].unwrap().live, w.free[b].unwrap().live), w.free_states())
    };
    let (rails, near, states) = run();
    assert_eq!(rails, (false, false, 0, false), "on rails round the home, the home on its own round the sun");
    assert_eq!(near, (true, true));
    assert_eq!(states, run().2, "bit for bit again");
}

/// `set_mass` (ADR 0358, for the break): the body's pull goes with its mass, its velocity stays, a body on its
/// analytic orbit leaves it.
#[test]
fn a_mass_set_pulls_with_it_and_keeps_the_velocity() {
    let mut w = free_world();
    let top = w.bodies[0].centre + DVec3::Z * (w.bodies[0].radius + 10.0);
    let (g, v) = (w.gravity(top), w.motion(0, w.time).1);
    w.set_mass(0, w.mass(0) * 0.5);
    assert!(w.free[0].is_some(), "it left its rails");
    assert!((w.gravity(top).length() / g.length() - 0.5).abs() < 0.01, "{} against {}", w.gravity(top).length(), g.length());
    assert!((w.motion(0, w.time).1 - v).length() < 1e-6 * v.length());
}

/// A piece half the home's mass beside it is let in (ADR 0358: its frame is its Hill sphere), and a point on it keeps
/// its frame as it moves.
#[test]
fn a_piece_half_the_homes_mass_fits_beside_it() {
    let mut w = big_world();
    let i = w.add_fragment(crate::bodies::Fragment { name: "A fragment 1".into(), from: 0, size: 2f64.cbrt(), orbit: (2.5, 0.0), cut: None }).unwrap();
    assert!((w.mass(i) / w.mass(0) - 0.5).abs() < 0.1, "{}", w.mass(i) / w.mass(0));
    let top = w.bodies[i].centre + DVec3::new(0.2, -0.3, 0.9).normalize() * (w.bodies[i].radius + 1.0);
    for k in 0..(30.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
        assert_eq!(w.frame_at(top), i, "tick {k}");
    }
}

/// The sorted sweep finds every touching pair the all-pairs reference does, in its order of pairs.
#[test]
fn the_sweep_finds_every_touching_pair() {
    let mut rng = 12345u64;
    let mut next = || {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (rng >> 11) as f64 / (1u64 << 53) as f64
    };
    let x: Vec<DVec3> = (0..300).map(|_| DVec3::new(next(), next(), next()) * 100.0).collect();
    let r: Vec<f64> = (0..300).map(|_| 1.0 + 4.0 * next()).collect();
    let mut every = Vec::new();
    for i in 0..x.len() {
        for k in i + 1..x.len() {
            if (x[k] - x[i]).length_squared() < (r[i] + r[k]) * (r[i] + r[k]) {
                every.push((i, k));
            }
        }
    }
    let mut got = super::free::touching(&x, &r);
    got.sort();
    assert!(!every.is_empty());
    assert_eq!(got, every);
}

/// The home made lighter than its moon (`set_mass`, the break) hands the two's dominance over without a loop: the
/// moon's state was relative to the home, the home's now to the moon, and the step neither overflows the stack nor
/// moves either body off its inertial motion.
#[test]
fn a_home_made_lighter_than_its_moon_swaps_dominance_in_one_step() {
    let mut w = free_world();
    w.set_mass(1, 1000.0 * w.mass(0));
    w.set_mass(0, w.mass(0));
    assert_eq!(w.free[1].unwrap().around, 0);
    let t = w.time;
    let before = [w.motion(0, t), w.motion(1, t)];
    tick_free(&mut w);
    assert_eq!(w.free[0].unwrap().around, 1, "the home now round its heavier moon");
    let dt = w.time - t;
    for (k, (x, v)) in before.into_iter().enumerate() {
        // (the other's pull over the tick: Terra falls hard towards a moon a thousand times its mass)
        let d = before[1 - k].0 - x;
        let a = d / d.length().powi(3) * (w.big_g() * w.mass(1 - k));
        let (x1, v1) = w.motion(k as u16, w.time);
        assert!((x1 - (x + v * dt)).length() < 0.5 && (v1 - v - a * dt).length() < 0.1, "body {k}: {:.3} m, {:.3} m/s off", (x1 - (x + v * dt)).length(), (v1 - v - a * dt).length());
    }
}

/// A small piece dropped onto the home stops on its ground (ADR 0358): the piece grazing its dominant body takes
/// that body live with it, so the two touch.
#[test]
fn a_piece_dropped_on_the_home_stops_at_its_ground() {
    let mut w = free_world();
    let i = w.add_fragment(piece(1, 6.0)).unwrap();
    let touch = w.bodies[0].radius + w.bodies[i].radius;
    let mut s = w.free[i].unwrap();
    let up = s.p.normalize();
    (s.around, s.p, s.v) = (0, up * (touch + 5.0), -up * 2.0);
    w.free[i] = Some(s);
    for k in 0..(30.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
        let d = (w.centre_at(i as u16, w.time) - w.centre_at(0, w.time)).length();
        assert!(d > touch * (1.0 - 1e-3), "tick {k}: {d:.2} m from the home's centre against {touch:.2}");
    }
}

/// A piece of a break set down on its flat cut face rests on that face, not on its sphere (ADR 0358's contact by
/// `Body::extent`): a box of the home 60 m on a side, its centre 30 m over the home's sphere, neither floating nor
/// sinking.
#[test]
fn a_piece_resting_on_its_flat_face_neither_floats_nor_sinks() {
    let mut w = free_world();
    let home = w.bodies[0].clone();
    let r = home.radius;
    let planes = [(-DVec3::Y, -(r - 60.0)), (DVec3::X, 30.0), (-DVec3::X, 30.0), (DVec3::Z, 30.0), (-DVec3::Z, 30.0)];
    let cell = Cell::new(planes.map(|(n, d)| Plane { n, d }), 7, 0.0);
    let mid = DVec3::Y * (r - 30.0);
    let t = glam::DAffine3::from_translation(-mid);
    let far = Body::piece_reach(&home, &cell, t, 0);
    let cut = crate::bodies::Cut { cell, t, born: w.time - 1000.0, far, scars: 0 };
    let i = w.add_fragment(crate::bodies::Fragment { name: "A fragment 1".into(), from: 0, size: 6.0, orbit: (mid.length() / r, 0.0), cut: Some(cut) }).unwrap();
    // (on the home's pole: a piece that does not spin elsewhere is tilted by the ground turning under it)
    let rot = w.pose(0, w.time).rot * pole();
    let (m, t0) = (w.bodies[i].interior.mass, w.free_time());
    // its frame the home's moved by `mid`: its -y, its flat face's normal, straight down
    w.free[i] = Some(crate::bodies::Free { t: t0, around: 0, p: rot * DVec3::Y * (r + 30.5), v: DVec3::ZERO, base: rot, angle: 0.0, spin: 0.0, m, live: true });
    let over = |w: &World| (w.centre_at(i as u16, w.time) - w.centre_at(0, w.time)).length() - r;
    let mut low = f64::MAX;
    for _ in 0..(30.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
        low = low.min(over(&w));
    }
    let end = over(&w);
    println!("a piece on its face: its centre {end:.2} m over the home's sphere at the end, {low:.2} at the lowest (its sphere {far:.1} m)");
    assert!((end - 30.0).abs() < 1.0, "rests {end:.2} m over the home's sphere, its face 30 m under its centre (its sphere {far:.1} m)");
    assert!(low > 29.0, "sank to {low:.2} m");
}

/// A box piece of the home of half-sides `half`, cut deep under its ground (every face flat), live at `p` (from the
/// home's centre) moving at `v`, turned by `turn` from the home's axes.
fn box_piece(w: &mut World, name: &str, half: DVec3, p: DVec3, v: DVec3, turn: DQuat) -> usize {
    let home = w.bodies[0].clone();
    let mid = DVec3::Y * (home.radius - 20.0 - half.y);
    let faces = [(DVec3::X, half.x), (-DVec3::X, half.x), (DVec3::Y, half.y), (-DVec3::Y, half.y), (DVec3::Z, half.z), (-DVec3::Z, half.z)];
    let cell = Cell::new(faces.map(|(n, d)| Plane { n, d: d + n.dot(mid) }), 7, 0.0);
    let t = glam::DAffine3::from_translation(-mid);
    let far = Body::piece_reach(&home, &cell, t, 0);
    let cut = crate::bodies::Cut { cell, t, born: w.time - 1000.0, far, scars: 0 };
    let i = w.add_fragment(crate::bodies::Fragment { name: name.into(), from: 0, size: 6.0, orbit: (mid.length() / home.radius, 0.0), cut: Some(cut) }).unwrap();
    let rot = w.pose(0, w.time).rot * pole();
    let (m, t0) = (w.bodies[i].interior.mass, w.free_time());
    w.free[i] = Some(crate::bodies::Free { t: t0, around: 0, p: rot * p, v: rot * v, base: rot * turn, angle: 0.0, spin: 0.0, m, live: true });
    i
}

/// The home's +y turned to its +z, its spin axis: a piece that does not spin set on its pole is not tilted by the
/// ground turning under it.
fn pole() -> DQuat {
    DQuat::from_rotation_arc(DVec3::Y, DVec3::Z)
}

/// A piece resting on another's face off its centre stays where it was set (ADR 0358's contact along the face's
/// normal, amended 2026-12-03: along the line between their centres it was pushed off sideways): a 20 m cube on a
/// slab 120 m across and 40 m thick, 40 m off its middle, for a minute.
#[test]
fn a_piece_resting_off_the_middle_of_anothers_face_stays_put() {
    let mut w = free_world();
    let r = w.bodies[0].radius;
    let a = box_piece(&mut w, "A fragment 1", DVec3::new(60.0, 20.0, 60.0), DVec3::Y * (r + 20.5), DVec3::ZERO, DQuat::IDENTITY);
    let b = box_piece(&mut w, "A fragment 2", DVec3::splat(10.0), DVec3::new(40.0, r + 51.0, 0.0), DVec3::ZERO, DQuat::IDENTITY);
    let local = |w: &World| w.pose(a, w.time).rot.inverse() * (w.centre_at(b as u16, w.time) - w.centre_at(a as u16, w.time));
    let start = local(&w);
    let mut worst = 0.0f64;
    for _ in 0..(60.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
        let d = local(&w) - start;
        worst = worst.max((d - DVec3::Y * d.y).length());
    }
    let end = local(&w);
    println!("off the middle: slid {worst:.3} m at most, its centre {:.2} m over the slab's at the end", end.y);
    assert!(worst < 0.5, "slid {worst:.2} m along the slab's face");
    assert!(end.y > 29.0, "sank to {:.2} m over the slab's centre", end.y);
}

/// A piece falling corner first onto another's face, off its middle, does not sink into it (the face's normal, not
/// the line between their centres): its lowest corner never more than half a metre under the face.
#[test]
fn a_corner_falling_into_a_face_does_not_sink() {
    let mut w = free_world();
    let r = w.bodies[0].radius;
    let a = box_piece(&mut w, "A fragment 1", DVec3::new(60.0, 20.0, 60.0), DVec3::Y * (r + 20.5), DVec3::ZERO, DQuat::IDENTITY);
    // a corner straight down: (1, 1, 1) of its frame turned to -y
    let turn = DQuat::from_rotation_arc(DVec3::ONE.normalize(), -DVec3::Y);
    let corner = 10.0 * 3f64.sqrt();
    let b = box_piece(&mut w, "A fragment 2", DVec3::splat(10.0), DVec3::new(40.0, r + 41.0 + corner + 2.0, 0.0), -DVec3::Y * 3.0, turn);
    let mut low = f64::MAX;
    for _ in 0..(20.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
        let d = w.pose(a, w.time).rot.inverse() * (w.centre_at(b as u16, w.time) - w.centre_at(a as u16, w.time));
        low = low.min(d.y - corner - 20.0);
    }
    println!("a corner into a face: its corner {low:.3} m over the face at the lowest");
    assert!(low > -0.5, "its corner sank {:.2} m into the face", -low);
}

/// A sleep warp (1800 times: 90 s a tick) beside a heap of 20 pieces resting on the home keeps the server's tick
/// within its substep budget (ADR 0358's `WORK`, amended 2026-12-03; without it the tick does more), and the heap
/// neither flies apart nor sinks.
#[test]
fn a_sleep_warp_beside_a_heap_keeps_the_tick_bounded() {
    for off in [true, false] {
        super::free::NO_BUDGET.with(|a| a.set(off));
        let (most, ms) = warp_beside_a_heap();
        super::free::NO_BUDGET.with(|a| a.set(false));
        println!("budget {}: {most:.0} units a tick at most ({:.0} the budget), {ms:.2} ms a tick", if off { "off" } else { "on" }, super::free::WORK);
        if off {
            assert!(most > super::free::WORK, "the warp is a test of the budget: {most:.0} units without it");
        } else {
            assert!(most <= super::free::WORK, "{most:.0} units a tick");
        }
    }
}

/// 512 live pieces close together at the normal clock keep every substep the rules ask (the budget bites only under
/// a warp): no fresh fast piece passes through another for a tick's budget.
#[test]
fn many_pieces_at_the_normal_clock_keep_their_substeps() {
    let mut w = crowd(512);
    // every piece on one circle of five home radii, some 20 m apart: close pairs, 8 substeps a tick
    let r = w.bodies[0].radius;
    for i in 0..w.free.len() {
        let piece = w.is_fragment(i);
        if let Some(s) = w.free[i].as_mut().filter(|s| piece && s.around == 0) {
            s.p = s.p.normalize() * 5.0 * r;
        }
    }
    tick_free(&mut w);
    super::free::SPENT.with(|s| s.set((0.0, 0)));
    for _ in 0..4 {
        tick_free(&mut w);
    }
    let live = w.free.iter().flatten().filter(|s| s.live).count();
    let (_, cut) = super::free::SPENT.with(|s| s.get());
    println!("{live} live, {cut} chunks cut by the budget");
    assert!(live > 300, "{live} live: a crowd past the budget's normal tick");
    assert_eq!(cut, 0, "chunks cut by the budget at the normal clock");
}

/// A piece whose centre lies outside its own hull reaches no less than nothing along any way (ADR 0358's contact:
/// a negative reach would pull two touching pieces into each other), and keeps a thickness.
#[test]
fn a_piece_centred_outside_its_hull_reaches_no_less_than_nothing() {
    let w = free_world();
    let home = w.bodies[0].clone();
    let mid = DVec3::Y * (home.radius - 40.0);
    let faces = [(DVec3::X, 10.0), (-DVec3::X, 10.0), (DVec3::Y, 10.0), (-DVec3::Y, 10.0), (DVec3::Z, 10.0), (-DVec3::Z, 10.0)];
    let cell = Cell::new(faces.map(|(n, d)| Plane { n, d: d + n.dot(mid) }), 7, 0.0);
    // its centre 30 m off the box's middle along -x: the box lies 20 to 40 m along +x of it
    let b = Body::of_cell(home, cell, glam::DAffine3::from_translation(-(mid - DVec3::X * 30.0)), 60.0, 0);
    let least = lattice(256).map(|d| b.support(d)).fold(f64::MAX, f64::min);
    println!("centred outside its hull: its least reach {least:.2} m, half its thickness {:.2} m", b.thin());
    assert!(least >= 0.0, "a reach of {least:.2} m");
    assert!(b.thin() > 0.0);
}

/// The warp beside a heap: the most substep work a tick did, its mean wall time; the heap's pieces asserted to stay
/// between face down and corner down on the home.
fn warp_beside_a_heap() -> (f64, f64) {
    let mut w = free_world();
    let r = w.bodies[0].radius;
    let heap: Vec<usize> = (0..20)
        .map(|k| {
            let (x, z) = ((k % 5) as f64 * 20.2 - 40.4, (k / 5) as f64 * 20.2 - 30.3);
            let up = DVec3::new(x, 0.0, z) + DVec3::Y * ((r + 10.0).powi(2) - x * x - z * z).sqrt();
            box_piece(&mut w, &format!("A fragment {}", k + 1), DVec3::splat(10.0), up, DVec3::ZERO, DQuat::IDENTITY)
        })
        .collect();
    let height = |w: &World| heap.iter().map(|&i| (w.centre_at(i as u16, w.time) - w.centre_at(0, w.time)).length() - r).collect::<Vec<_>>();
    // settle at the normal clock first
    for _ in 0..(10.0 * crate::net::TICK_HZ) as usize {
        tick_free(&mut w);
    }
    let (mut most, mut total, mut lo, mut hi) = (0.0f64, 0.0, f64::MAX, f64::MIN);
    let ticks = 40;
    for _ in 0..ticks {
        w.time += 1800.0 / crate::net::TICK_HZ;
        super::free::SPENT.with(|s| s.set((0.0, 0)));
        let at = std::time::Instant::now();
        let t = w.time;
        w.free_to(t);
        total += at.elapsed().as_secs_f64() * 1e3;
        most = most.max(super::free::SPENT.with(|s| s.get().0));
        for h in height(&w) {
            (lo, hi) = (lo.min(h), hi.max(h));
        }
    }
    println!("a warp beside a heap: the pieces' centres {lo:.2} to {hi:.2} m over the home's sphere");
    // a cube 20 m across, not turning, rests on a face (10 m) to a corner (17.3 m) as the ground turns under it
    assert!(lo > 9.5, "a piece sank to {lo:.2} m");
    assert!(hi < 18.5, "a piece rose to {hi:.2} m");
    (most, total / ticks as f64)
}

/// Two slivers 2 m thick closing at 1 km/s do not pass through each other (ADR 0358's substeps bounded by a piece's
/// thickness, amended 2026-12-03: by half their spheres a substep took them through).
#[test]
fn a_fast_sliver_does_not_pass_through_another() {
    let mut w = free_world();
    let r = w.bodies[0].radius;
    let half = DVec3::new(40.0, 1.0, 40.0);
    let lo = box_piece(&mut w, "A fragment 1", half, DVec3::Y * (r + 500.0), DVec3::Y * 500.0, DQuat::IDENTITY);
    let hi = box_piece(&mut w, "A fragment 2", half, DVec3::Y * (r + 540.0), -DVec3::Y * 500.0, DQuat::IDENTITY);
    let up = (w.centre_at(hi as u16, w.time) - w.centre_at(lo as u16, w.time)).normalize();
    for k in 0..10 {
        tick_free(&mut w);
        let gap = (w.centre_at(hi as u16, w.time) - w.centre_at(lo as u16, w.time)).dot(up);
        assert!(gap > 1.5, "tick {k}: the upper sliver's centre {gap:.2} m over the lower's");
    }
}

/// FOUR's rows with a home of 2048 columns (a radius over 2 * AMP: the frames' tests of a big piece beside it).
fn big_world() -> World {
    let rows = crate::bodies::parse(FOUR).unwrap();
    let sizes = crate::bodies::sizes(&rows, 2048, 512);
    World::of(&rows, sizes.iter().map(|&n| (n, None)).collect(), 3, 0.0, GENERATION)
}

/// A big piece beside the home does not take a player standing on the home under it into its frame (ADR 0358: its
/// sphere ends `AMP` short of the home's ground).
#[test]
fn a_player_on_the_home_under_a_big_piece_keeps_the_homes_frame() {
    let mut w = big_world();
    let i = w.add_fragment(crate::bodies::Fragment { name: "A fragment 1".into(), from: 0, size: 1.25f64.cbrt(), orbit: (2.5, 0.0), cut: None }).unwrap();
    let (pi, p0) = (w.pose(i, w.time), w.pose(0, w.time));
    let up = p0.rot.inverse() * (pi.centre - p0.centre).normalize();
    let (mut pos, mut vel) = (w.bodies[0].centre + up * (w.bodies[0].radius + 1.0), DVec3::ZERO);
    assert_eq!(w.reframe(&mut pos, &mut vel), None, "handed over: the piece's sphere {:.0} m, {:.0} m off", w.soi(i), (pi.centre - p0.centre).length() - w.bodies[0].radius);
}

/// A player standing on a piece that rests on the home keeps its frame (ADR 0358: a piece's sphere holds its ground,
/// however small its Hill sphere there).
#[test]
fn a_player_on_a_piece_resting_on_the_home_keeps_its_frame() {
    let mut w = free_world();
    let i = w.add_fragment(piece(1, 6.0)).unwrap();
    let mut s = w.free[i].unwrap();
    let up = s.p.normalize();
    (s.around, s.p, s.v) = (0, up * (w.bodies[0].radius + w.bodies[i].radius), DVec3::ZERO);
    w.free[i] = Some(s);
    let away = w.pose(i, w.time).rot.inverse() * up;
    let (mut pos, mut vel) = (w.bodies[i].centre + away * (w.bodies[i].radius + 1.0), DVec3::ZERO);
    assert_eq!(w.reframe(&mut pos, &mut vel), None, "handed over: its sphere {:.1} m, its radius {:.1}", w.soi(i), w.bodies[i].radius);
}

/// A piece made of the home (its recoil) does not drag the home's other satellites: their inertial motion stays.
#[test]
fn a_piece_made_leaves_the_parents_other_satellites_moving_as_they_were() {
    let mut w = free_world();
    let a = w.add_fragment(piece(1, 6.0)).unwrap();
    let before = w.motion(a as u16, w.time);
    w.add_fragment(crate::bodies::Fragment { name: "A fragment 2".into(), from: 0, size: 2.0, orbit: (3.0, 0.0), cut: None }).unwrap();
    let after = w.motion(a as u16, w.time);
    assert!((after.1 - before.1).length() < 1e-9 * before.1.length().max(1.0), "{:.4} m/s", (after.1 - before.1).length());
    assert!((after.0 - before.0).length() < 1e-6, "{:.6} m", (after.0 - before.0).length());
}

/// A body on rails round the sun is kicked by every other body's pull alone (the sun does not move, ADR 0358: no
/// planet's pull on it is taken off).
#[test]
fn a_body_on_rails_round_the_sun_feels_every_other_pull_whole() {
    let mut w = free_world();
    w.set_mass(0, w.mass(0));
    tick_free(&mut w);
    let s0 = w.free[0].unwrap();
    assert!(!s0.live && s0.around == crate::bodies::SUN, "{s0:?}");
    let (t, g) = (s0.t, w.big_g());
    let want: DVec3 = (1..w.bodies.len())
        .map(|j| {
            let d = w.centre_at(j as u16, t) - w.centre_at(0, t);
            d / d.length().powi(3) * (g * w.mass(j))
        })
        .sum();
    w.kick_rails(t, 1.0, g);
    let dv = w.free[0].unwrap().v - s0.v;
    assert!((dv - want).length() < 1e-6 * want.length(), "{dv} against {want}");
}

/// A piece at 500 m/s does not pass through another (ADR 0358): neither ticked nor in one step of ten seconds (a
/// client catching up).
#[test]
fn a_fast_piece_does_not_pass_through_another() {
    let run = |ticked: bool| {
        let mut w = free_world();
        let (a, b) = (w.add_fragment(piece(1, 6.0)).unwrap(), w.add_fragment(piece(2, 6.0)).unwrap());
        let sa = w.free[a].unwrap();
        let n = (sa.base * DVec3::Z).normalize();
        w.free[b] = Some(crate::bodies::Free { p: sa.p + n * 2250.0, v: sa.v - n * 500.0, ..sa });
        if ticked {
            for _ in 0..(10.0 * crate::net::TICK_HZ) as usize {
                tick_free(&mut w);
            }
        } else {
            w.time += 10.0;
            let t = w.time;
            w.free_to(t);
        }
        (w.centre_at(b as u16, w.time) - w.centre_at(a as u16, w.time)).dot(n)
    };
    for ticked in [true, false] {
        let d = run(ticked);
        assert!(d > 0.0, "ticked {ticked}: through, {d:.1} m on the other side");
    }
}

/// The free states told (`set_free`) are all there are: a body free here but not in them is on its rails again.
#[test]
fn free_states_told_replace_every_free_state() {
    let mut w = free_world();
    w.add_fragment(piece(1, 6.0)).unwrap();
    let told = w.free_states();
    w.set_mass(3, w.mass(3));
    w.set_free(told.clone());
    assert!(w.free[3].is_none());
    assert_eq!(w.free_states(), told);
}

/// One in an old `/fragment`'s frame inside a smaller fragment's sphere is handed to that one (the review of
/// 0a4f21d6: the hold that keeps a break's rider on its piece kept them on the outer fragment).
#[test]
fn one_inside_a_fragments_moon_is_handed_to_it() {
    let mut w = big_world();
    let a = w.add_fragment(crate::bodies::Fragment { name: "A fragment 1".into(), from: 0, size: 2.0, orbit: (6.0, 0.0), cut: None }).unwrap();
    let b = w.add_fragment(crate::bodies::Fragment { name: "A fragment 1 fragment 1".into(), from: a as u16, size: 64.0, orbit: (3.0, 0.0), cut: None }).unwrap();
    let pb = w.pose(b, w.time);
    let x = pb.to_inertial(w.bodies[b].centre, w.bodies[b].centre + DVec3::Y * (w.bodies[b].radius + 2.0));
    let (mut pos, mut vel) = (w.from_inertial(a, x), DVec3::ZERO);
    assert_eq!(w.frame_at(pos), a);
    assert!((x - pb.centre).length() < 0.97 * w.soi(b) && (x - w.pose(a, w.time).centre).length() < w.soi(a), "in both spheres");
    assert!(w.reframe(&mut pos, &mut vel).is_some() && w.frame_at(pos) == b, "kept in the outer fragment's frame");
}

// ---- `kepler`'s properties, `step_free` at many bodies, and the server's ticks against a client's frames ----

/// A small deterministic generator (xorshift64*), for many cases without a dependency.
struct Lcg(u64);
impl Lcg {
    fn f(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
    fn dir(&mut self) -> DVec3 {
        loop {
            let v = DVec3::new(self.range(-1.0, 1.0), self.range(-1.0, 1.0), self.range(-1.0, 1.0));
            if v.length() > 0.1 && v.length() < 1.0 {
                return v.normalize();
            }
        }
    }
}

/// A random state round `mu` at `f` times the escape speed (below 1 an ellipse, above a hyperbola, 1 a parabola),
/// and the time scale `r / v` of its orbit.
fn conic(g: &mut Lcg, mu: f64, f: f64) -> (DVec3, DVec3, f64) {
    let r = g.range(100.0, 1.0e6);
    let p = g.dir() * r;
    let mut d = g.dir();
    d = (d - p.normalize() * d.dot(p.normalize()) * g.range(0.0, 1.0)).normalize();
    let v = d * f * (2.0 * mu / r).sqrt();
    (p, v, r / v.length())
}

fn orbit_scales(p: DVec3, v: DVec3, mu: f64) -> (f64, DVec3) {
    (0.5 * v.length_squared() - mu / p.length(), p.cross(v))
}

/// Property check on `n` random conics of speed ratio `lo..hi`: energy and angular momentum conserved, and stepping
/// dt on then back returns the start; `dts` gives each case's dt from its time scale.
fn kepler_cases(seed: u64, n: usize, lo: f64, hi: f64, dts: &dyn Fn(&mut Lcg, f64) -> f64) {
    let mut g = Lcg(seed);
    for k in 0..n {
        let mu = g.range(1.0e8, 1.0e13);
        let f = g.range(lo, hi);
        let (p, v, ts) = conic(&mut g, mu, f);
        let dt = dts(&mut g, ts);
        let (q, u) = kepler(p, v, mu, dt);
        assert!(q.is_finite() && u.is_finite(), "case {k}: f {f} dt {dt}: {q} {u}");
        let ((e0, h0), (e1, h1)) = (orbit_scales(p, v, mu), orbit_scales(q, u, mu));
        let es = 0.5 * v.length_squared() + mu / p.length();
        assert!((e1 - e0).abs() < 1e-9 * es, "case {k}: energy {e0} -> {e1} (f {f}, dt {dt})");
        assert!((h1 - h0).length() < 1e-9 * p.length() * v.length(), "case {k}: momentum {h0} -> {h1} (f {f}, dt {dt})");
        let (b, w) = kepler(q, u, mu, -dt);
        let tol = 1e-7;
        assert!((b - p).length() < tol * p.length().max(q.length()) && (w - v).length() < tol * v.length().max(u.length()), "case {k}: back {b} against {p}, {w} against {v} (f {f}, dt {dt})");
    }
}

#[test]
fn kepler_ellipses_conserve_and_run_back() {
    kepler_cases(1, 500, 0.2, 0.97, &|g, ts| g.range(-3.0, 3.0) * ts * 20.0);
}

#[test]
fn kepler_hyperbolas_conserve_and_run_back() {
    kepler_cases(2, 500, 1.03, 4.0, &|g, ts| g.range(-50.0, 50.0) * ts);
}

#[test]
fn kepler_near_parabolas_conserve_and_run_back() {
    kepler_cases(3, 300, 0.999, 1.001, &|g, ts| g.range(-20.0, 20.0) * ts);
    for f in [1.0 - 1e-9, 1.0, 1.0 + 1e-9] {
        let mut g = Lcg(33);
        let mu = 4.0e9;
        let (p, v, ts) = conic(&mut g, mu, f);
        let (q, u) = kepler(p, v, mu, ts * 7.0);
        let ((e0, _), (e1, _)) = (orbit_scales(p, v, mu), orbit_scales(q, u, mu));
        assert!((e1 - e0).abs() < 1e-9 * mu / p.length(), "f {f}: {e0} -> {e1}");
    }
}

#[test]
fn kepler_negative_dt_is_the_inverse_of_positive_dt() {
    let mut g = Lcg(4);
    for f in [0.5, 0.99, 1.0, 1.5] {
        let mu = 4.0e9;
        let (p, v, ts) = conic(&mut g, mu, f);
        let dt = ts * 3.7;
        // the orbit run backwards is the reversed orbit run forwards
        let (a, ua) = kepler(p, v, mu, -dt);
        let (b, ub) = kepler(p, -v, mu, dt);
        assert!((a - b).length() < 1e-7 * p.length() && (ua + ub).length() < 1e-7 * v.length(), "f {f}: {a} against {b}");
    }
}

#[test]
fn kepler_huge_and_tiny_dt_stay_finite_and_conserve() {
    let mut g = Lcg(5);
    let mu = 4.0e9;
    for f in [0.5, 0.9, 1.0, 2.0, 5.0] {
        let (p, v, ts) = conic(&mut g, mu, f);
        for dt in [1e-9, 1e-6, 1e-3, ts * 1e6, ts * 1e9, 1e12] {
            let (q, u) = kepler(p, v, mu, dt);
            assert!(q.is_finite() && u.is_finite(), "f {f} dt {dt}: {q} {u}");
            let ((e0, _), (e1, _)) = (orbit_scales(p, v, mu), orbit_scales(q, u, mu));
            assert!((e1 - e0).abs() < 1e-6 * mu / p.length(), "f {f} dt {dt}: energy {e0} -> {e1}");
            if dt.abs() < 1e-3 {
                assert!((q - (p + v * dt)).length() < 1e-6 * p.length().max(1.0) + 1e-9, "f {f} dt {dt}: a tiny step is a straight one");
            }
        }
    }
}

/// `n_total` bodies in a free world (the four rows and fragments of the home on spread-out orbits and phases).
fn crowd(n_total: usize) -> World {
    crowd_of(n_total, |_| 8.0)
}
/// `crowd` of fragments of the home's radius over `size(k)`.
fn crowd_of(n_total: usize, size: impl Fn(usize) -> f64) -> World {
    let mut w = free_world();
    let base = w.bodies.len();
    for k in 0..n_total.saturating_sub(base) {
        let i = w.add_fragment(crate::bodies::Fragment { size: size(k), ..piece(k + 1, 5.0 + 0.2 * k as f64) }).unwrap_or_else(|e| panic!("fragment {k}: {e}"));
        let mut s = w.free[i].unwrap();
        let q = DQuat::from_axis_angle((s.base * DVec3::Z).normalize(), k as f64 * 2.399963);
        (s.p, s.v) = (q * s.p, q * s.v);
        w.free[i] = Some(s);
    }
    w
}

/// `World::step_free` per server tick at 23, 256 and 1024 bodies: printed, for `docs/perf-debt.md`.
#[test]
#[ignore = "measures: step_free per tick at 23, 256 and 1024 bodies"]
fn step_free_cost_at_many_bodies() {
    for (n, ticks, all) in [(23, 400, false), (256, 40, true), (256, 40, false), (1024, 4, true), (1024, 4, false)] {
        super::free::ALL_PAIRS.with(|a| a.set(all));
        println!("{}", if all { "every pair (the reference):" } else { "the sweep:" });
        let mut w = crowd(n);
        tick_free(&mut w);
        let t = std::time::Instant::now();
        for _ in 0..ticks {
            tick_free(&mut w);
        }
        let live = w.free.iter().flatten().filter(|s| s.live).count();
        println!("step_free, {} bodies ({live} live): {:.3} ms a tick", w.bodies.len(), t.elapsed().as_secs_f64() / ticks as f64 * 1e3);
    }
}

/// `World::step_free` per server tick after the destroyer breaks the 4 km planet (pieces of a power law of sizes,
/// touching from `KIN_S` on): the mean over the first 5 s, 30 to 35 s and 55 to 60 s after. Printed.
#[test]
#[ignore = "measures: step_free per tick after a break"]
fn step_free_cost_after_a_break() {
    for again in [true, false] {
        super::free::REPULL.with(|a| a.set(again));
        println!("{}", if again { "the pull asked again after contacts (the reference):" } else { "the pull once a substep:" });
        let mut w = World::new(6144, crate::bodies::moon_columns(6144), 7);
        let r = w.bodies[0].radius;
        let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 256).unwrap();
        let added = w.shatter(&p).unwrap();
        let per = crate::net::TICK_HZ as usize;
        let mut tick = 0;
        for (from, to) in [(0, 5), (30, 35), (55, 60)] {
            while tick < from * per {
                tick_free(&mut w);
                tick += 1;
            }
            let t = std::time::Instant::now();
            while tick < to * per {
                tick_free(&mut w);
                tick += 1;
            }
            let n = ((to - from) * per) as f64;
            let live = w.free.iter().flatten().filter(|s| s.live).count();
            println!("after a break, {} pieces ({live} live), {from}-{to} s: {:.3} ms a tick", added.len(), t.elapsed().as_secs_f64() * 1e3 / n);
        }
    }
    super::free::REPULL.with(|a| a.set(false));
}

/// What a client's frame asks of the bodies after a break (ADR 0358's poses): every body's pose at the frame's time,
/// and gravity at a point (a moving thing's, each tick). Printed.
#[test]
#[ignore = "measures: poses and gravity after a break"]
fn poses_cost_after_a_break() {
    let mut w = World::new(6144, crate::bodies::moon_columns(6144), 7);
    let r = w.bodies[0].radius;
    let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 256).unwrap();
    w.shatter(&p).unwrap();
    // two seconds of a client's frames of 7 ms
    for _ in 0..285 {
        w.time += 0.007;
        let t = w.time;
        w.free_to_within(t, 1);
    }
    let (n, at) = (200, std::time::Instant::now());
    let mut sum = DVec3::ZERO;
    for _ in 0..n {
        for i in 0..w.bodies.len() {
            sum += w.pose(i, w.time).centre;
        }
    }
    let poses = at.elapsed().as_secs_f64() * 1e9 / (n * w.bodies.len()) as f64;
    let (spot, at) = (w.bodies[0].centre + DVec3::Y * (r + 2.0), std::time::Instant::now());
    for _ in 0..n {
        sum += w.gravity(spot);
    }
    let gravity = at.elapsed().as_secs_f64() * 1e6 / n as f64;
    println!("after a break, {} bodies: a pose {poses:.0} ns, gravity at a point {gravity:.1} us ({:.0})", w.bodies.len(), sum.x.signum());
}

/// The pull asked once a substep, not again after the contacts' pushes (`REPULL`): four pieces resting on each other
/// on the home's orbit, a minute each way, end within a millimetre of each other.
#[test]
fn the_pull_left_as_it_was_before_contacts_moves_resting_pieces_under_a_millimetre() {
    let run = |again: bool| {
        super::free::REPULL.with(|a| a.set(again));
        let mut w = free_world();
        let ids: Vec<usize> = (0..4).map(|k| w.add_fragment(piece(k + 1, 6.0)).unwrap()).collect();
        for (k, &i) in ids.iter().enumerate() {
            let mut s = w.free[i].unwrap();
            // each a body's radius and a half from the last along the orbit, so all touch their neighbours
            let step = 1.5 * w.bodies[i].radius / s.p.length();
            let q = DQuat::from_axis_angle((s.base * DVec3::Z).normalize(), k as f64 * step);
            (s.p, s.v) = (q * s.p, q * s.v);
            w.free[i] = Some(s);
        }
        for _ in 0..(60.0 * crate::net::TICK_HZ) as usize {
            tick_free(&mut w);
        }
        super::free::REPULL.with(|a| a.set(false));
        ids.iter().map(|&i| w.centre_at(i as u16, w.time)).collect::<Vec<DVec3>>()
    };
    let (again, once) = (run(true), run(false));
    let worst = again.iter().zip(&once).map(|(a, b)| (*a - *b).length()).fold(0.0, f64::max);
    println!("the pull once a substep: the worst piece {worst:.5} m from the pull asked again after a minute");
    assert!(worst < 0.001, "a piece {worst:.5} m off");
}

/// `modes`' sweep finds what every pair does: 256 bodies stepped 40 ticks each way end in the same free states, bit
/// for bit.
#[test]
fn the_modes_sweep_matches_every_pair() {
    // fragments all of one size, and of sizes 20 times apart (a big one's Hill sphere reaching over small ones)
    let sizes: [fn(usize) -> f64; 2] = [|_| 8.0, |k| if k % 2 == 0 { 3.0 } else { 60.0 }];
    for size in sizes {
        let run = |all: bool| {
            super::free::ALL_PAIRS.with(|a| a.set(all));
            let mut w = crowd_of(256, size);
            for _ in 0..40 {
                tick_free(&mut w);
            }
            super::free::ALL_PAIRS.with(|a| a.set(false));
            w.free_states()
        };
        let (every, sweep) = (run(true), run(false));
        assert!(sweep.iter().filter(|s| s.1.live).count() > 100, "a crowd of live bodies");
        assert_eq!(every, sweep);
    }
}

/// A client's frame under the fastest sleep warp (0.1 s at 10,000 times: 1000 s of world time; the bug hunt's W4) with
/// 256 bodies: `free_to` (100 chunks of the n-body) against the frame's `free_to_within` one chunk (the jump). Printed.
#[test]
#[ignore = "measures: a warped frame's free step at 256 bodies, all chunks against one"]
fn a_warped_frames_free_step_is_bounded() {
    let (mut full, mut one) = (crowd(256), crowd(256));
    let t = full.time + 1000.0;
    let at = std::time::Instant::now();
    full.free_to(t);
    let full_ms = at.elapsed().as_secs_f64() * 1e3;
    let at = std::time::Instant::now();
    one.free_to_within(t, 1);
    let one_ms = at.elapsed().as_secs_f64() * 1e3;
    println!("a 1000 s frame step, 256 bodies: free_to {full_ms:.1} ms, free_to_within 1 chunk {one_ms:.1} ms");
    assert!(one.free.iter().flatten().all(|s| (s.t - t).abs() < 1e-6 && s.finite()), "the jump lands at the frame's time");
    assert!(one_ms * 10.0 < full_ms, "bounded: {one_ms:.1} ms against {full_ms:.1} ms");
}

/// Pieces in contact, one world stepped at the server's 20 Hz and another at a client's 144 Hz frames for a second
/// from the same free state: how far apart the live bodies end.
#[test]
fn server_ticks_and_client_frames_diverge_this_much() {
    let make = || {
        let mut w = free_world();
        let ids: Vec<usize> = (0..4).map(|k| w.add_fragment(piece(k + 1, 6.0)).unwrap()).collect();
        for (k, &i) in ids.iter().enumerate() {
            let mut s = w.free[i].unwrap();
            // each a body's radius and a half from the last along the orbit, so all touch their neighbours
            let step = 1.5 * w.bodies[i].radius / s.p.length();
            let q = DQuat::from_axis_angle((s.base * DVec3::Z).normalize(), k as f64 * step);
            (s.p, s.v) = (q * s.p, q * s.v);
            w.free[i] = Some(s);
        }
        (w, ids)
    };
    let ((mut a, ids), (mut b, _)) = (make(), make());
    let t0 = a.time;
    for k in 1..=20 {
        a.time = t0 + k as f64 / 20.0;
        let t = a.time;
        a.free_to(t);
    }
    for k in 1..=144 {
        b.time = t0 + k as f64 / 144.0;
        let t = b.time;
        b.free_to(t);
    }
    let live = ids.iter().filter(|&&i| a.free[i].unwrap().live).count();
    let worst = ids.iter().map(|&i| (a.free[i].unwrap().p - b.free[i].unwrap().p).length()).fold(0.0, f64::max);
    println!("divergence after 1 s, 20 Hz against 144 Hz: {worst:.4} m worst of {} pieces ({live} live)", ids.len());
}

/// A hyperbola stepped a huge time back: finite state, energy kept.
#[test]
fn kepler_huge_negative_dt_on_a_fast_hyperbola_is_finite() {
    // (also -1.6e12 s, as the huge-dt test found it)
    let mut g = Lcg(5);
    let mu = 4.0e9;
    for f in [0.5, 0.9, 1.0, 2.0, 5.0] {
        let (p, v, _) = conic(&mut g, mu, f);
        for dt in [-1e12, -1e10] {
            let (q, u) = kepler(p, v, mu, dt);
            assert!(q.is_finite() && u.is_finite(), "f {f} dt {dt}: {q} {u}");
        }
    }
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

/// Where a break took the ground away, a stand point is on the nearest ground still there (bugs/2026-12-05_04-31-50:
/// `/goto terra` after the destroyer put the player where the spawn's land had been, among the pieces, 1,586 m under
/// the sea in bridgmanite; a respawn does the same): solid ground under the feet, the feet in the open, the spawn's
/// stand point too.
#[test]
fn a_stand_point_over_ground_a_break_took_is_on_the_ground_left() {
    let w = World::new(256, 32, 1);
    let b = &w.bodies[0];
    let d = b.spawn.normalize();
    // a cap past the centre, as the destroyer's (35% kept): no ground at all along the spawn's direction
    b.remove(Cell::new([Plane { n: -d, d: 0.2 * b.radius }], 7, 0.0));
    assert!(b.in_removed(d * (b.radius - 1.0)) && b.height(d) < 1.0, "the cap takes all the ground over the spawn");
    for p in [b.spawn_point(), b.stand_point(d)] {
        let (q, up) = (p - b.centre, (p - b.centre).normalize());
        let top = b.height(up);
        assert!(!b.in_removed(up * (top - 1.0)), "{q}: no ground under the feet");
        assert!(q.length() > top && q.length() < top + 2.0, "{q}: the feet {:.1} m over the ground's top", q.length() - top);
    }
}
