//! A planet that breaks (step 4a of ADR 0340's 4b): the cells its parent loses, the fragment that is its grid inside one.
use super::*;
use glam::{DAffine3, DQuat};

/// Directions over the sphere, the cut's middle among them.
fn dirs() -> Vec<DVec3> {
    let mut v = lattice(512).collect::<Vec<_>>();
    v.push(DVec3::Y);
    v
}

/// The cell holding radius `r` along `d` on body 0, its generated block and the one `generate` makes there.
fn both(w: &World, d: DVec3, r: f64) -> (u16, u16) {
    let b = &w.bodies[0];
    let c = w.block_at(b.centre + d * r);
    let key = Key { body: 0, face: c.face, level: 0, pos: IVec3::new(c.pos.x.div_euclid(CS), c.pos.y.div_euclid(CS), c.pos.z.div_euclid(CS)) };
    let q = c.pos - (key.pos * CS - 1);
    let g = match generate(b, key, &[]) {
        Gen::Empty => AIR,
        Gen::Solid => u16::MAX,
        Gen::Cells(cells) => cells[pidx(q.x as usize, q.y as usize, q.z as usize)],
    };
    (w.generated_block(c), g)
}

/// A small deterministic stream of numbers in -1..1.
fn rolls(seed: u64) -> impl FnMut() -> f64 {
    let mut s = seed;
    move || {
        s = mix(s.wrapping_add(0x9e3779b97f4a7c15));
        unit(s) as f64 * 2.0 - 1.0
    }
}

#[test]
fn a_cap_taken_out_lowers_the_ground_to_its_plane_and_leaves_air_beyond_it() {
    let w = World::new(1536, 512, 7);
    let b = &w.bodies[0];
    let before: Vec<f64> = dirs().iter().map(|&d| b.height(d)).collect();
    b.remove(Cell::cap(DVec3::Y, b.radius, 200.0));
    let plane = b.radius - 200.0;
    let (mut inside, mut outside) = (0, 0);
    for (d, h0) in dirs().into_iter().zip(before) {
        let h = b.height(d);
        if d.y > 0.0 && plane / d.y < h0 {
            assert!((h - plane / d.y).abs() < 1e-9, "{d}: {h} not the plane's {}", plane / d.y);
            inside += 1;
        } else {
            assert_eq!(h, h0, "{d}: a column outside the cell changed");
            outside += 1;
        }
    }
    assert!(inside > 3 && outside > 100, "{inside} in, {outside} out");
    // under the old ground but over the plane: air, in a cell asked alone and in the chunk
    assert_eq!(both(&w, DVec3::Y, plane + 60.0), (AIR, AIR));
    // just under the plane: the broken rock, no grass or soil
    let (g, c) = both(&w, DVec3::Y, plane - 0.6);
    assert!(g != AIR && g == c && g != b.ground[0] && g != b.ground[1], "{g} {c} on the face");
}

#[test]
fn a_hemisphere_taken_out_is_air_deep_inside_the_planet() {
    let w = World::new(1536, 512, 7);
    let b = &w.bodies[0];
    b.remove(Cell::cap(DVec3::Y, b.radius, Cell::for_fraction(b.radius, 0.5)));
    let d = DVec3::new(1.0, 1.0, 0.0).normalize();
    // the deepest stored layer in the cell is air, and the same depth on the side kept is ground
    let r = b.layer_r(0.5);
    assert_eq!(both(&w, d, r), (AIR, AIR));
    let (g, c) = both(&w, DVec3::NEG_Y, r);
    assert!(g != AIR && c != AIR, "the kept half is solid at layer 0: {g} {c}");
    assert!(b.height(d) < b.layer_r(0.0));
}

#[test]
fn for_fraction_solves_the_caps_volume() {
    let r = 1000.0;
    assert!((Cell::for_fraction(r, 0.5) - r).abs() < 1e-6);
    assert!(Cell::for_fraction(r, 1.0).abs() < 1e-6);
    for kept in [0.95, 0.8, 0.6] {
        let h = Cell::for_fraction(r, kept);
        let cap = PI * h * h * (3.0 * r - h) / 3.0;
        let ball = 4.0 / 3.0 * PI * r.powi(3);
        assert!((cap / ball - (1.0 - kept)).abs() < 1e-9, "kept {kept}: cap {h} m holds {}", cap / ball);
    }
}

/// A chunk of the planet round +y with rough faces, its middle, and the transform that puts that middle at the
/// origin, turned.
fn wedge(b: &Body) -> (Cell, DAffine3, DVec3) {
    let planes = [
        Plane { n: -DVec3::Y, d: -(b.radius - 400.0) },
        Plane { n: DVec3::new(1.0, -0.3, 0.0), d: 0.0 },
        Plane { n: DVec3::new(-1.0, -0.35, 0.1), d: 0.0 },
        Plane { n: DVec3::new(0.0, -0.3, 1.0), d: 0.0 },
        Plane { n: DVec3::new(0.1, -0.3, -1.0), d: 0.0 },
    ];
    let cell = Cell::new(planes, 0x51ce, 3.0);
    let mid = DVec3::Y * (b.radius - 180.0);
    let rot = DQuat::from_rotation_z(0.4) * DQuat::from_rotation_x(-0.2);
    (cell, DAffine3::from_rotation_translation(rot, -(rot * mid)), mid)
}

/// A scar on the parent after its break leaves its pieces' ground as it was (the review of 0a4f21d6: a piece read
/// every scar of its parent's, so a crater dug beside the hole later moved a piece's ground on a reload).
#[test]
fn a_later_scar_on_the_parent_leaves_its_pieces_ground() {
    let w = World::new(1536, 512, 7);
    let parent = w.bodies[0].clone();
    let (cell, t, mid) = wedge(&parent);
    let frag = Body::from_cell(parent.clone(), cell.clone(), t);
    let ds = dirs();
    let before: Vec<f64> = ds.iter().map(|&d| frag.height_uncut(d)).collect();
    let up = mid.normalize();
    let top = parent.height_uncut(up);
    parent.add_scar(crate::impact::scar(up, 120.0));
    assert!(parent.height_uncut(up) < top - 1.0, "the scar dug the parent");
    let again = Body::of_cell(parent.clone(), cell, t, frag.radius, 0);
    let moved = ds.iter().zip(&before).filter(|(d, h)| (again.height_uncut(**d) - **h).abs() > 1e-9).count();
    assert_eq!(moved, 0, "of {} directions the scar moved the piece's ground", ds.len());
}

#[test]
fn parent_and_fragment_share_the_cell_point_for_point() {
    let w = World::new(1536, 512, 7);
    let parent = w.bodies[0].clone();
    let (cell, t, mid) = wedge(&parent);
    let frag = Body::from_cell(parent.clone(), cell.clone(), t);
    parent.remove(cell.clone());
    let at = |q: DVec3| w.generated_block(w.block_at(parent.centre + q));
    let mut roll = rolls(3);
    let (mut inside, mut solid, mut outside) = (0, 0, 0);
    for _ in 0..20000 {
        // (the middle of the parent's block there: what its predicate is asked at)
        let q = w.block_centre(w.block_at(parent.centre + mid + DVec3::new(roll(), roll() * 0.6, roll()) * 300.0)) - parent.centre;
        let uncut = parent.uncut_block(q, &mut Default::default());
        let carried = frag.piece_block(t.transform_point3(q));
        if cell.inside(q) {
            // in the cell: air on the parent, the parent's old block on the fragment
            assert_eq!(at(q), AIR, "{q}: the parent keeps ground in the cell");
            assert_eq!(carried, uncut, "{q}");
            inside += 1;
            solid += (carried != AIR) as u32;
        } else {
            assert_eq!(carried, AIR, "{q}: the fragment has ground outside its cell");
            // (under the ground and off the faces: the parent as it was)
            if q.length() < parent.height_uncut(q.normalize()) - 2.0 && cell.margin(q) > cell.noise_amp * 2.0 {
                assert_eq!(BLOCKS.solid(at(q)), BLOCKS.solid(uncut), "{q}: the parent changed outside the cell");
                outside += 1;
            }
        }
    }
    assert!(inside > 2000 && solid > 1000 && outside > 1000, "{inside} in, {solid} solid, {outside} out");
    // its height is the outermost of that ground: over it air along its rays
    for d in lattice(64) {
        let h = frag.height(d);
        assert!(h > frag.r0, "{d}: {h} under its grid");
        assert_eq!(frag.piece_block(d * (h + 1.0)), AIR, "{d} over {h}");
    }
    // and its chunks are those blocks, cell for cell
    let d = t.transform_vector3(DVec3::Y);
    let (f, i, j) = frag.locate(d);
    // (the chunk the ground crosses: the one 3 m under it, or over it where that one is all rock)
    let (key, cells) = [-3.0, 3.0]
        .iter()
        .find_map(|dh| {
            let z = frag.layer_of(frag.height(d) + dh) as i32;
            let key = Key { body: 0, face: f as u8, level: 0, pos: IVec3::new(i as i32 / CS, j as i32 / CS, z / CS) };
            if let Gen::Cells(cells) = generate_raw(&frag, key, &[]) { Some((key, cells)) } else { None }
        })
        .expect("the fragment's top chunks are all one");
    let c0 = key.pos * CS - 1;
    let mut seen = 0;
    for (x, y, zz) in (1..P - 1).flat_map(|x| (1..P - 1).flat_map(move |y| (1..P - 1).map(move |z| (x, y, z)))) {
        let c = c0 + IVec3::new(x as i32, y as i32, zz as i32);
        let p = frag.dir(f, c.x as f64 + 0.5, c.y as f64 + 0.5) * frag.layer_r(c.z as f64 + 0.5);
        assert_eq!(cells[pidx(x, y, zz)], frag.piece_block(p), "{c}");
        seen += (cells[pidx(x, y, zz)] != AIR) as u32;
    }
    assert!(seen > 1000, "{seen} solid cells in the top chunk");
}

/// What a fragment costs against a plain body: a block asked alone and a height tile built (`--nocapture` prints it).
#[test]
fn a_fragments_block_and_tile_cost() {
    let w = World::new(1536, 512, 7);
    let parent = w.bodies[0].clone();
    let (cell, t, mid) = wedge(&parent);
    let frag = Body::from_cell(parent.clone(), cell, t);
    let time = |f: &mut dyn FnMut()| {
        let s = std::time::Instant::now();
        f();
        s.elapsed().as_secs_f64()
    };
    let mut roll = rolls(9);
    let qs: Vec<DVec3> = (0..20000).map(|_| mid + DVec3::new(roll(), roll() * 0.6, roll()) * 250.0).collect();
    let mut k = 0u32;
    let plain = time(&mut || qs.iter().for_each(|&q| k += w.generated_block(w.block_at(parent.centre + q)) as u32)) / qs.len() as f64;
    let piece = time(&mut || qs.iter().for_each(|&q| k += frag.piece_block(t.transform_point3(q)) as u32)) / qs.len() as f64;
    let (f, i, j) = parent.locate(mid);
    let plain_tile = time(&mut || k += parent.build_tile(f, 0, i as i32 / CS, j as i32 / CS).h.len() as u32);
    let (f, i, j) = frag.locate(t.transform_vector3(DVec3::Y));
    let piece_tile = time(&mut || k += frag.build_tile(f, 0, i as i32 / CS, j as i32 / CS).h.len() as u32);
    eprintln!("block: plain {:.2} us, fragment {:.2} us; tile: plain {:.2} ms, fragment {:.2} ms ({k})", plain * 1e6, piece * 1e6, plain_tile * 1e3, piece_tile * 1e3);
}

#[test]
fn bodies_without_cells_keep_their_ground() {
    let w = World::new(1536, 512, 7);
    let b = &w.bodies[0];
    assert!(!b.in_removed(DVec3::Y * b.radius) && b.removed().is_empty());
    assert_eq!(b.cut(1234.5, DVec3::Y), 1234.5);
    // a scar alone takes nothing out
    let before = b.height(DVec3::NEG_Y);
    b.add_scar(Scar { dir: DVec3::Y, radius: 20.0, depth: 5.0, rim: 1.0 });
    assert!(!b.in_removed(DVec3::Y * (b.radius - 3.0)));
    assert_eq!(b.height(DVec3::NEG_Y), before);
    assert!(b.piece_transform().is_none());
    // and a scarred body asks no cell
    assert!(!b.has_removed());
}

#[test]
fn stacked_cells_lower_the_ground_to_the_lower_ones_face() {
    let w = World::new(1536, 512, 7);
    let b = &w.bodies[0];
    let r = b.radius;
    b.remove(Cell::cap(DVec3::Y, r, 100.0));
    b.remove(Cell::new([Plane { n: -DVec3::Y, d: -(r - 200.0) }, Plane { n: DVec3::Y, d: r - 100.0 }], 0, 0.0));
    assert!((b.height(DVec3::Y) - (r - 200.0)).abs() < 1e-9, "{} m over the radius", b.height(DVec3::Y) - r);
}

#[test]
fn a_cell_deep_in_the_core_leaves_air_in_a_chunk_under_layer_0() {
    let w = World::new(1536, 512, 7);
    let b = &w.bodies[0];
    // a narrow cell from the centre out to layer -30 only: it reaches the chunk under layer 0 at its foot alone
    let (d, e) = (DVec3::new(1.0, 1.0, 0.0).normalize(), DVec3::Z);
    let s = d.cross(e);
    let reach = b.layer_r(-30.0);
    b.remove(Cell::new([Plane { n: d, d: reach }, Plane { n: -d, d: 0.0 }, Plane { n: e, d: 20.0 }, Plane { n: -e, d: 20.0 }, Plane { n: s, d: 20.0 }, Plane { n: -s, d: 20.0 }], 0, 0.0));
    let c = w.block_at(b.centre + d * b.layer_r(-31.5));
    assert_eq!(c.pos.z, -32);
    let key = Key { body: 0, face: c.face, level: 0, pos: IVec3::new(c.pos.x.div_euclid(CS), c.pos.y.div_euclid(CS), -1) };
    let q = c.pos - (key.pos * CS - 1);
    match generate(b, key, &[]) {
        Gen::Cells(cells) => assert_eq!(cells[pidx(q.x as usize, q.y as usize, q.z as usize)], AIR),
        Gen::Empty => {}
        Gen::Solid => panic!("a chunk under layer 0 that the cell reaches is solid"),
    }
}

#[test]
fn a_removed_cell_takes_the_sea_in_it() {
    let mut w = World::new(1536, 512, 7);
    let b = w.bodies[0].clone();
    let sea = b.layer_r(b.sea.expect("a sea"));
    let d = lattice(4096).find(|&d| b.height(d) < sea - 10.0).expect("a sea column");
    let p = b.centre + d * (sea - 2.0);
    assert!(w.water_surface(p).is_some(), "the sea is there before");
    w.remove_cell(0, Cell::cap(d, b.radius, 30.0));
    assert!(w.water_surface(p).is_none(), "the sea stands in the cell");
}

#[test]
fn a_cells_footprint_on_the_sphere_holds_its_surface() {
    let r = 1000.0;
    // a cap 200 m deep: its rim is where the plane meets the sphere
    let cap = Cell::cap(DVec3::X, r, 200.0);
    let (d, c) = cap.footprint(r).unwrap();
    assert!((d - DVec3::X).length() < 1e-9 && (c - 0.8).abs() < 1e-9, "{d} {c}");
    // the same cap as a cell of two planes, the second far off: found by samples, about as wide
    let two = Cell::new([cap.planes[0], Plane { n: DVec3::Y, d: 1e6 }], 0, 0.0);
    let (d2, c2) = two.footprint(r).unwrap();
    assert!(d2.dot(DVec3::X) > 0.999 && c2 <= 0.8 && c2 > 0.7, "{d2} {c2}");
    // every point of the surface the cell holds is in the cone (a lattice other than the one it samples)
    for q in lattice(20011) {
        if two.inside(q * r) {
            assert!(q.dot(d2) >= c2 - 1e-9);
        }
    }
    // a cell that never reaches the surface has none
    assert!(Cell::cap(DVec3::X, r, -10.0).footprint(r).is_none());
    assert!(Cell::new([Plane { n: DVec3::X, d: 100.0 }, Plane { n: -DVec3::X, d: 100.0 }, Plane { n: DVec3::Y, d: 100.0 }, Plane { n: -DVec3::Y, d: 100.0 }, Plane { n: DVec3::Z, d: 100.0 }, Plane { n: -DVec3::Z, d: 100.0 }], 0, 0.0).footprint(r).is_none());
}
