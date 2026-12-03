//! A broken body's pieces (ADR 0362) small on screen are drawn as one small mesh each, not their chunks: a
//! cube-sphere grid of RES x RES quads a face, each vertex on the piece's ground (`Body::height`) and coloured by
//! the block there, made once on a worker. The chunks stay streamed and traced (their shadows), only not drawn
//! while the piece is under SMALL_IN pixels across; they are drawn again past SMALL_OUT, once they are ready.
use engine::world::Body;
use glam::DVec3;
use std::sync::{mpsc, Arc, Weak};

pub const RES: usize = 16;
/// Vertices a piece: (RES + 1)^2 a face, the faces' edges each their own.
pub const VERTS: usize = 6 * (RES + 1) * (RES + 1);
pub const INDICES: usize = 6 * RES * RES * 6;
/// Quads a piece's mesh draws (the frame's quad count).
pub const QUADS: u64 = (6 * RES * RES) as u64;
/// A piece goes to its small mesh under this many pixels across, and back to its chunks over SMALL_OUT.
pub const SMALL_IN: f64 = 90.0;
pub const SMALL_OUT: f64 = 110.0;

/// One vertex as `vs_piece` reads it: from the body's centre in its frame (m), the normal snorm8x4, the block id.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vert {
    pub pos: [f32; 3],
    pub normal: u32,
    pub id: u32,
}

/// Whether a piece is drawn small this frame: it was (`was`), it is `px` pixels across, its mesh is `built` and its
/// chunks `ready` (a piece never goes back to chunks that would leave a hole).
pub fn small(was: bool, px: f64, built: bool, ready: bool) -> bool {
    built && (px < if was { SMALL_OUT } else { SMALL_IN } || (was && !ready))
}

fn at(f: usize, u: usize, v: usize) -> usize {
    f * (RES + 1) * (RES + 1) + v * (RES + 1) + u
}

/// The grid's directions: face f's point (u, v) of RES.
fn dirs(b: &Body) -> Vec<DVec3> {
    let k = b.n as f64 / RES as f64;
    (0..VERTS).map(|i| {
        let (f, r) = (i / ((RES + 1) * (RES + 1)), i % ((RES + 1) * (RES + 1)));
        b.dir(f, (r % (RES + 1)) as f64 * k, (r / (RES + 1)) as f64 * k)
    }).collect()
}

/// The triangles, two a quad, turned so they face out (the cube map's own handedness a face, so one list serves
/// every body).
pub fn indices(b: &Body) -> Vec<u32> {
    let d = dirs(b);
    let mut out = Vec::with_capacity(INDICES);
    for f in 0..6 {
        let (p, q, r) = (d[at(f, 0, 0)], d[at(f, 1, 0)], d[at(f, 0, 1)]);
        let out_turned = (q - p).cross(r - p).dot(p) > 0.0;
        for v in 0..RES {
            for u in 0..RES {
                let [a, b, c, e] = [at(f, u, v), at(f, u + 1, v), at(f, u + 1, v + 1), at(f, u, v + 1)].map(|i| i as u32);
                if out_turned {
                    out.extend([a, b, c, a, c, e]);
                } else {
                    out.extend([a, c, b, a, e, c]);
                }
            }
        }
    }
    out
}

/// A piece's mesh: every grid point on its ground, the normal averaged over the triangles round it (the faces'
/// shared edges as one), the top block under it.
pub fn build(b: &Body) -> Vec<Vert> {
    let d = dirs(b);
    let mut h: Vec<f64> = d.iter().map(|&e| b.height(e)).collect();
    // a ray from the middle that meets no ground (a deep notch) takes the lowest found, not the centre
    let low = h.iter().copied().filter(|&x| x > 0.0).fold(f64::INFINITY, f64::min);
    let low = if low.is_finite() { low } else { b.radius };
    for x in &mut h {
        if *x <= 0.0 {
            *x = low;
        }
    }
    let p: Vec<DVec3> = d.iter().zip(&h).map(|(&e, &x)| e * x).collect();
    let mut n = vec![DVec3::ZERO; VERTS];
    let ix = indices(b);
    for t in ix.chunks(3) {
        let (a, bb, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let w = (p[bb] - p[a]).cross(p[c] - p[a]);
        n[a] += w;
        n[bb] += w;
        n[c] += w;
    }
    // the faces' edges: one normal for the points of one direction
    let mut same: std::collections::HashMap<[i64; 3], DVec3> = std::collections::HashMap::new();
    let key = |e: DVec3| (e * 1e6).round().as_i64vec3().to_array();
    for (i, &e) in d.iter().enumerate() {
        *same.entry(key(e)).or_default() += n[i];
    }
    (0..VERTS).map(|i| {
        let nn = same[&key(d[i])].try_normalize().unwrap_or(d[i]);
        let snorm = |x: f64| ((x * 127.0).round() as i8) as u8 as u32;
        let id = [0.5, 1.5, 3.0].iter().map(|k| b.piece_block(d[i] * (h[i] - k))).find(|&m| m != engine::blocks::AIR).unwrap_or(0);
        Vert { pos: p[i].as_vec3().to_array(), normal: snorm(nn.x) | snorm(nn.y) << 8 | snorm(nn.z) << 16, id: id as u32 }
    }).collect()
}

/// The client's pieces: which are drawn small, whose mesh is made and asked for (for which body: another world's
/// or a later body at the index is none of them) and the worker that makes them.
pub struct Pieces {
    pub small: Vec<bool>,
    made: Vec<Weak<Body>>,
    asked: Vec<Weak<Body>>,
    to: mpsc::Sender<(usize, Arc<Body>)>,
    from: mpsc::Receiver<(usize, Weak<Body>, Vec<Vert>)>,
    pub indices_up: bool,
    /// (body, slot) drawn small this frame.
    pub draws: Vec<(usize, usize)>,
}

impl Default for Pieces {
    fn default() -> Self {
        let (to, jobs) = mpsc::channel::<(usize, Arc<Body>)>();
        let (done, from) = mpsc::channel();
        // one thread, a piece at a time: they come in one by one, the chunks drawn meanwhile
        let _ = std::thread::Builder::new().name("far pieces".into()).spawn(move || {
            for (i, b) in jobs {
                let v = build(&b);
                if done.send((i, Arc::downgrade(&b), v)).is_err() {
                    break;
                }
            }
        });
        Pieces { small: Vec::new(), made: Vec::new(), asked: Vec::new(), to, from, indices_up: false, draws: Vec::new() }
    }
}

impl Pieces {
    /// Asks for the mesh of every fragment that has none (or a body since put at its index), and takes those made:
    /// `up(body, vertices)` uploads each.
    pub fn update(&mut self, world: &engine::world::World, up: impl FnMut(usize, &[Vert])) {
        self.update_bodies(&world.bodies, |i| world.is_fragment(i), up);
    }
    /// `update` over a list of bodies, `frag` saying which are fragments.
    pub fn update_bodies(&mut self, bodies: &[Arc<Body>], frag: impl Fn(usize) -> bool, mut up: impl FnMut(usize, &[Vert])) {
        let n = bodies.len();
        self.small.resize(n, false);
        self.made.resize(n, Weak::new());
        self.asked.resize(n, Weak::new());
        for i in 0..n {
            let b = &bodies[i];
            if frag(i) && !b.gas && !same(&self.asked[i], b) {
                self.asked[i] = Arc::downgrade(b);
                let _ = self.to.send((i, b.clone()));
            }
        }
        while let Ok((i, made, v)) = self.from.try_recv() {
            if i < n && same(&made, &bodies[i]) {
                up(i, &v);
                self.made[i] = made;
            }
        }
    }
    /// Body i's mesh is made, for the body there now.
    pub fn built(&self, world: &engine::world::World, i: usize) -> bool {
        self.built_in(&world.bodies, i)
    }
    pub fn built_in(&self, bodies: &[Arc<Body>], i: usize) -> bool {
        self.made.get(i).is_some_and(|m| same(m, &bodies[i]))
    }
}

/// Whether `w` is body `b` (a `Weak` keeps its allocation, so no later body takes its address).
fn same(w: &Weak<Body>, b: &Arc<Body>) -> bool {
    std::ptr::eq(w.as_ptr(), Arc::as_ptr(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_goes_small_under_the_switch_and_back_over_it() {
        assert!(small(false, 50.0, true, true), "small under SMALL_IN");
        assert!(!small(false, 100.0, true, true), "between the two: stays chunks");
        assert!(small(true, 100.0, true, true), "between the two: stays small");
        assert!(!small(true, 120.0, true, true), "over SMALL_OUT: chunks");
        assert!(small(true, 500.0, true, false), "chunks not ready: stays small");
        assert!(!small(false, 5.0, false, true), "no mesh yet: chunks");
    }

    fn piece(w: &engine::world::World, depth: f64) -> Body {
        let r = w.bodies[0].radius;
        Body::from_cell(w.bodies[0].clone(), engine::world::Cell::cap(DVec3::X, r, depth), glam::DAffine3::from_translation(-DVec3::X * (r - depth / 2.0)))
    }

    /// Waits up to 10 s for body i's mesh, the uploads counted.
    fn wait_built(p: &mut Pieces, bodies: &[Arc<Body>], i: usize, ups: &mut usize) -> bool {
        let t = std::time::Instant::now();
        while t.elapsed().as_secs() < 10 {
            p.update_bodies(bodies, |k| k == i, |_, _| *ups += 1);
            if p.built_in(bodies, i) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn a_body_made_where_one_was_dropped_has_no_mesh_till_its_own_is_made() {
        let w = engine::world::World::new(1536, 512, 7);
        let mut p = Pieces::default();
        let mut ups = 0;
        for round in 0..16 {
            // the body at index 1 dropped and a new one made: the allocator may give it the old one's address
            let bodies = vec![w.bodies[0].clone(), Arc::new(piece(&w, 100.0 + round as f64))];
            let mut got = 0;
            p.update_bodies(&bodies, |k| k == 1, |_, _| got += 1);
            // (built already only if its own mesh came in that fast)
            assert!(!p.built_in(&bodies, 1) || got == 1, "round {round}: a new body takes no old mesh");
            ups += got;
            assert!(wait_built(&mut p, &bodies, 1, &mut ups), "round {round}: its own is made");
        }
        assert_eq!(ups, 16, "one mesh a body");
    }

    #[test]
    fn every_body_shares_the_index_winding() {
        // one index list serves every body (frame.rs): their cube maps are of one handedness
        let w = engine::world::World::new(1536, 512, 7);
        let small = engine::world::World::new(768, 512, 3);
        let ix = indices(&w.bodies[0]);
        for b in [&*w.bodies[0], &piece(&w, 120.0), &*small.bodies[0], &*w.bodies[1]] {
            assert!(indices(b) == ix, "a body of {} columns turns its triangles alike", b.n);
        }
    }

    #[test]
    fn a_pieces_mesh_lies_on_its_ground_and_faces_out() {
        let w = engine::world::World::new(1536, 512, 7);
        let cell = engine::world::Cell::cap(DVec3::X, w.bodies[0].radius, 120.0);
        let b = Body::from_cell(w.bodies[0].clone(), cell, glam::DAffine3::from_translation(-DVec3::X * (w.bodies[0].radius - 60.0)));
        let t = std::time::Instant::now();
        let v = build(&b);
        eprintln!("built in {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
        assert_eq!(v.len(), VERTS);
        let ix = indices(&b);
        assert_eq!(ix.len(), INDICES);
        assert!(ix.iter().all(|&i| (i as usize) < VERTS));
        let mut out = 0;
        for (k, vt) in v.iter().enumerate() {
            let p = glam::Vec3::from(vt.pos).as_dvec3();
            let e = p.normalize();
            assert!((p.length() - b.height(e)).abs() < 1e-2 || b.height(e) <= 0.0, "vertex {k} on the ground");
            // (the reach is the farthest of 1024 directions plus 8 m: a grid point may pass it by a little)
            assert!(p.length() <= b.radius * 1.05, "near the reach: {} of {}", p.length(), b.radius);
            out += (vt.id != 0) as usize;
        }
        assert!(out > VERTS * 9 / 10, "a block under nearly every point: {out} of {VERTS}");
        // every triangle faces away from the middle, mostly (a convex-ish piece)
        let pos = |i: u32| glam::Vec3::from(v[i as usize].pos).as_dvec3();
        let outward = ix.chunks(3).filter(|t| (pos(t[1]) - pos(t[0])).cross(pos(t[2]) - pos(t[0])).dot(pos(t[0]) + pos(t[1]) + pos(t[2])) > 0.0).count();
        assert!(outward * 10 > ix.len() / 3 * 9, "{outward} of {} out", ix.len() / 3);
    }
}
