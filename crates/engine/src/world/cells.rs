//! A body that breaks (step 4a of ADR 0340's 4b): the convex cells taken out of it, and a fragment, which is its
//! parent's own ground inside one cell, moved rigidly. Both read one predicate (`Cell::inside`), so their faces meet
//! exactly.
use super::*;
use super::body::with_scars;
use glam::DAffine3;

/// A half-space of a cell: the points q (from the body's centre, in its frame) with n.q <= d, n a unit normal.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Plane {
    pub n: DVec3,
    pub d: f64,
}

/// A convex cell of a body that breaks: the points behind every plane. Its faces are roughened by one warp of the
/// point before the planes are asked (`noise_amp` m at most a way, on a 6 m lattice from `noise_seed`): the cells of
/// one break share a seed, so they still divide space exactly, and the warp is felt only within `noise_amp` of a face.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cell {
    pub planes: Vec<Plane>,
    pub noise_seed: u64,
    pub noise_amp: f64,
}

/// The most planes a cell may have (a break's Voronoi cells have their neighbours' and the cap's).
pub const MAX_PLANES: usize = 128;

/// The warp's lattice, m.
const WARP_M: f64 = 6.0;

impl Cell {
    /// A cell of these planes, their normals made unit.
    pub fn new(planes: impl IntoIterator<Item = Plane>, noise_seed: u64, noise_amp: f64) -> Cell {
        let planes = planes.into_iter().map(|p| Plane { n: p.n / p.n.length(), d: p.d / p.n.length() }).collect();
        Cell { planes, noise_seed, noise_amp }
    }
    /// Whether a cell from the wire or a save is one to ask: 1 to `MAX_PLANES` planes of unit normals and finite
    /// offsets within 1e9 m, a warp of 0 to 64 m.
    pub fn valid(&self) -> bool {
        (1..=MAX_PLANES).contains(&self.planes.len())
            && self.planes.iter().all(|p| p.n.is_finite() && (p.n.length() - 1.0).abs() < 1e-6 && p.d.is_finite() && p.d.abs() < 1e9)
            && (0.0..=64.0).contains(&self.noise_amp)
    }
    /// The cap of a body of `radius` beyond the plane perpendicular to `dir` at `radius - depth` from its centre.
    pub fn cap(dir: DVec3, radius: f64, depth: f64) -> Cell {
        Cell::new([Plane { n: -dir, d: (depth - radius) * dir.length() }], 0, 0.0)
    }
    /// The depth of the cap that leaves a ball of radius `radius` `kept` of its volume: the cap, pi h^2 (3R - h) / 3,
    /// is (1 - kept) of 4/3 pi R^3.
    pub fn for_fraction(radius: f64, kept: f64) -> f64 {
        // in x = h / R: x^2 (3 - x) = 4 (1 - kept), rising over 0..2, halved to the bit
        let want = 4.0 * (1.0 - kept.clamp(0.0, 1.0));
        let (mut lo, mut hi) = (0.0f64, 2.0f64);
        for _ in 0..64 {
            let x = 0.5 * (lo + hi);
            if x * x * (3.0 - x) < want {
                lo = x
            } else {
                hi = x
            }
        }
        0.5 * (lo + hi) * radius
    }
    /// The greatest of n.q - d over its planes, m: at most 0 inside its planes, before the warp.
    pub fn margin(&self, q: DVec3) -> f64 {
        self.planes.iter().map(|p| p.n.dot(q) - p.d).fold(f64::MIN, f64::max)
    }
    /// What it takes of the sphere of `radius` (its body's surface) as a cone from the centre: the unit direction
    /// of its middle and the cosine of its half angle, every surface point in the cell within it; None where it
    /// takes none. Exact for one plane (a cap), else from 4096 samples, widened by one sample's spacing.
    pub fn footprint(&self, radius: f64) -> Option<(DVec3, f64)> {
        if let [p] = self.planes[..] {
            // n.q <= d on the sphere: the side -n, down to cos = -d / radius
            let c = -p.d / radius;
            return (c < 1.0).then(|| (-p.n, c.max(-1.0)));
        }
        const N: usize = 4096;
        let inside: Vec<DVec3> = lattice(N).filter(|&q| self.inside(q * radius)).collect();
        let mid = inside.iter().sum::<DVec3>().try_normalize()?;
        let c = inside.iter().map(|q| q.dot(mid)).fold(1.0f64, f64::min);
        // one sample's spacing, about sqrt(4 pi / N) rad
        let a = c.clamp(-1.0, 1.0).acos() + (4.0 * std::f64::consts::PI / N as f64).sqrt();
        Some((mid, a.min(std::f64::consts::PI).cos()))
    }
    /// How far the warp moves a point at most, m.
    fn reach(&self) -> f64 {
        self.noise_amp * 3f64.sqrt()
    }
    /// Whether point q (from the body's centre, its frame) lies in the cell.
    pub fn inside(&self, q: DVec3) -> bool {
        let (m, a) = (self.margin(q), self.reach());
        // (the warp moves no point farther than `reach`: away from the faces it changes nothing)
        if m <= -a {
            return true;
        }
        if m > a {
            return false;
        }
        self.margin(q + self.warp(q)) <= 0.0
    }
    /// The span [lo, hi] of t >= 0 of the ray o + t e (e unit) within its planes widened by the warp's reach: empty
    /// (lo > hi) where it misses them.
    pub fn span(&self, o: DVec3, e: DVec3) -> (f64, f64) {
        let a = self.reach();
        let (mut lo, mut hi) = (0.0f64, f64::INFINITY);
        for p in &self.planes {
            let (k, c) = (p.n.dot(e), p.d + a - p.n.dot(o));
            if k.abs() < 1e-12 {
                if c < 0.0 {
                    return (1.0, 0.0);
                }
            } else if k > 0.0 {
                hi = hi.min(c / k);
            } else {
                lo = lo.max(c / k);
            }
        }
        (lo, hi)
    }
    /// The warp at q: smooth value noise, each way within +-`noise_amp`.
    fn warp(&self, q: DVec3) -> DVec3 {
        let g = q / WARP_M;
        let b = g.floor();
        let f = g - b;
        let s = f * f * (DVec3::splat(3.0) - 2.0 * f);
        let mut w = DVec3::ZERO;
        for k in 0..8u32 {
            let o = DVec3::new((k & 1) as f64, (k >> 1 & 1) as f64, (k >> 2) as f64);
            let c = b + o;
            let h = mix(self.noise_seed ^ (c.x as i64 as u64).wrapping_mul(0x9e3779b97f4a7c15) ^ (c.y as i64 as u64).wrapping_mul(0xc2b2ae3d27d4eb4f) ^ (c.z as i64 as u64).wrapping_mul(0x165667b19e3779f9));
            let wt = (if k & 1 == 1 { s.x } else { 1.0 - s.x }) * (if k >> 1 & 1 == 1 { s.y } else { 1.0 - s.y }) * (if k >> 2 == 1 { s.z } else { 1.0 - s.z });
            w += wt * DVec3::new(unit(h) as f64, unit(mix(h ^ 1)) as f64, unit(mix(h ^ 2)) as f64);
        }
        (w * 2.0 - DVec3::ONE) * self.noise_amp
    }
}

/// A fragment's land (`Body::with_cell`): its parent's ground inside `cell`, carried by `t` (the parent's frame,
/// from its centre, to the fragment's, from its centre).
pub(super) struct Piece {
    pub parent: Arc<Body>,
    pub cell: Cell,
    pub t: DAffine3,
    pub inv: DAffine3,
    /// The parent's scars it was cut with (`Cut::scars`): one dug later is not on its ground (`with_scars`).
    pub scars: usize,
    /// Its hull's corners, its frame (`hull`): what it touches with (ADR 0358's contact).
    pub hull: Vec<DVec3>,
    /// Its hull's faces: each outward unit normal, its frame, and how far the face lies from its centre.
    pub axes: Vec<(DVec3, f64)>,
    /// Half its thickness: the least of its faces' depths across it, m.
    pub thin: f64,
}

/// A piece's hull (`Piece::hull`, `axes`, `thin`) of its parent `parent`'s cell `cell` carried by `t`, `far` its
/// reach: its cell's planes and tangent planes of the parent's sphere over it (one at its middle, two rings of eight
/// round it), clipped to the cube round its centre.
// shortcut: the parent's sphere stands in for its ground (a hill over it is left out), beyond the rings it is the cube,
// and only the cell's faces and the middle tangent are faces to push along (the rings lie within far/R of it); ask
// the ground if a piece is seen resting in or over it
fn hull(parent: &Body, cell: &Cell, t: DAffine3, far: f64) -> (Vec<DVec3>, Vec<(DVec3, f64)>, f64) {
    let (c, r) = (t.inverse().translation, parent.radius);
    let up = c.normalize_or(DVec3::Y);
    let (a, b) = up.any_orthonormal_pair();
    let mut planes = cell.planes.clone();
    planes.push(Plane { n: up, d: r });
    for k in 1..=2 {
        let th = k as f64 * far / (2.0 * r);
        for j in 0..8 {
            let ph = j as f64 * std::f64::consts::TAU / 8.0;
            planes.push(Plane { n: up * th.cos() + (a * ph.cos() + b * ph.sin()) * th.sin(), d: r });
        }
    }
    let faces = super::shatter::clip(&planes, c, far);
    // each corner once (it is on three faces or more)
    let mut hull: Vec<DVec3> = Vec::new();
    for p in faces.iter().flat_map(|f| f.0.iter()).map(|&p| t.transform_point3(p)) {
        if !hull.iter().any(|q| (*q - p).length_squared() < 1e-12 * far * far) {
            hull.push(p);
        }
    }
    // (at least 0: a centre outside its hull, cut by the parent's sphere, must not pull a touch in)
    let reach = |n: DVec3| hull.iter().map(|p| p.dot(n)).fold(f64::MIN, f64::max).clamp(0.0, far);
    let mut axes: Vec<(DVec3, f64)> = Vec::new();
    for (poly, k) in &faces {
        if *k != super::shatter::BOX && *k > cell.planes.len() {
            continue;
        }
        let n = if *k == super::shatter::BOX {
            // the cube's face: outward from its middle
            let m = poly.iter().sum::<DVec3>() / poly.len() as f64;
            let n = (poly[1] - poly[0]).cross(poly[2] - poly[0]).normalize_or_zero();
            if n.dot(m - c) < 0.0 { -n } else { n }
        } else {
            planes[*k].n
        };
        let n = t.transform_vector3(n).normalize_or_zero();
        if n != DVec3::ZERO && !axes.iter().any(|(a, _)| a.dot(n) > 1.0 - 1e-9) {
            axes.push((n, reach(n)));
        }
    }
    // (at least a block's half: the pass-through bound divides by it)
    let thin = axes.iter().map(|&(n, d)| 0.5 * (d + reach(-n))).fold(far, f64::min).max(0.5 * BLOCK);
    (hull, axes, thin)
}

/// What a fragment's cells read of its parent, by parent column (face, i, j): its height, ground, rock and plants
/// (once asked), and the plant spots, so a chunk asks each once.
#[derive(Default)]
pub(super) struct Memo {
    cols: FxMap<(usize, i32, i32), (f64, [u16; 3], Rock, Option<Vec<(i32, u16)>>)>,
    spots: FxMap<(usize, i32, i32), Option<Foot>>,
}

/// The farthest t of the ray o + t e (e unit) within radius r of the origin, -inf where it misses.
fn sphere_exit(o: DVec3, e: DVec3, r: f64) -> f64 {
    let (b, c) = (o.dot(e), o.length_squared() - r * r);
    let disc = b * b - c;
    if disc < 0.0 { f64::NEG_INFINITY } else { -b + disc.sqrt() }
}

impl Body {
    /// The cells taken out of it.
    pub fn removed(&self) -> Vec<Cell> {
        self.removed.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// A cell taken out of it when it broke: every cell inside is air at every depth (caves, ores and the deep layers
    /// too), its ground stops at the cell's faces and the face is bare deep rock with no plant, soil or water. The
    /// heights, plant feet and water levels made before are dropped, as `add_scar`'s.
    pub fn remove(&self, cell: Cell) {
        self.removed.write().unwrap_or_else(|e| e.into_inner()).push(cell);
        self.removed_n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.reshaped();
    }
    /// How many cells were taken out of it: a new one changes it.
    pub fn removed_count(&self) -> usize {
        self.removed_n.load(std::sync::atomic::Ordering::Relaxed)
    }
    /// Whether any cell was taken out of it.
    pub fn has_removed(&self) -> bool {
        self.removed_n.load(std::sync::atomic::Ordering::Relaxed) != 0
    }
    /// Whether point q (from its centre, its frame) lies in a cell taken out of it.
    pub fn in_removed(&self, q: DVec3) -> bool {
        if !self.has_removed() {
            return false;
        }
        self.removed.read().unwrap_or_else(|e| e.into_inner()).iter().any(|c| c.inside(q))
    }
    /// Whether a removed cell may reach the ball of radius `rad` round q.
    pub(super) fn removed_near(&self, q: DVec3, rad: f64) -> bool {
        self.has_removed() && self.removed.read().unwrap_or_else(|e| e.into_inner()).iter().any(|c| c.margin(q) <= rad + c.reach())
    }
    /// Whether a removed cell's face may cross the ball of radius `rad` round q: a ball wholly in a cell or wholly out
    /// of every one has no face of a hole in it (`Streamer` walks the core only where one does).
    pub fn cut_face_near(&self, q: DVec3, rad: f64) -> bool {
        self.has_removed() && self.removed.read().unwrap_or_else(|e| e.into_inner()).iter().any(|c| c.margin(q).abs() <= rad + c.reach())
    }
    /// Whether the ball of radius `rad` round q (from its centre) may hold ground under its layer 0 that shows: a
    /// removed cell's face (`cut_face_near`), or on a piece any of its cell (a slab's faces can pass its centre).
    pub fn core_open(&self, q: DVec3, rad: f64) -> bool {
        match &self.piece {
            Some(pc) => pc.cell.margin(pc.inv.transform_point3(q)) <= rad + pc.cell.reach(),
            None => self.cut_face_near(q, rad),
        }
    }
    /// Whether the ball may hold a face of rock and air under layer 0 that was not dug: a removed cell's face, or on
    /// a piece its cell's face or its parent's ground over the parent's layer 0 (a piece's centre is its own, so its
    /// parent's surface and caves can pass under its layer 0). A ball wholly inside a piece's cell and under its
    /// parent's layer 0 is solid rock, as the core of a body is (bugs/2026-12-04_18-48-59: a camera near a piece's
    /// centre walked every chunk of it, 200,000 a frame); `core_open` still lets one dig it.
    pub fn core_face_near(&self, q: DVec3, rad: f64) -> bool {
        match &self.piece {
            Some(pc) => {
                // (a block more: a ball inside by less than one has a neighbour block over the face, air)
                let (p, rad) = (pc.inv.transform_point3(q), rad + 1.0);
                pc.cell.margin(p).abs() <= rad + pc.cell.reach() || p.length() + rad >= pc.parent.r0
            }
            None => self.cut_face_near(q, rad),
        }
    }
    /// The radius of the ball round its centre that no removed cell reaches (infinite when none was taken, none on a
    /// piece): what still hides what lies behind it. A cell of one plane keeps the ball under its plane's distance; any other none.
    pub fn intact_r(&self) -> f64 {
        // (a piece's middle may be open: none)
        if self.piece.is_some() {
            return 0.0;
        }
        if !self.has_removed() {
            return f64::INFINITY;
        }
        let cells = self.removed.read().unwrap_or_else(|e| e.into_inner());
        cells.iter().map(|c| if c.planes.len() == 1 && -c.planes[0].d > 0.0 { (-c.planes[0].d - c.reach()).max(0.0) } else { 0.0 }).fold(f64::INFINITY, f64::min)
    }
    /// Surface radius `h` along unit direction d with the removed cells out of it: a column whose top lies in one
    /// ends at its face.
    // shortcut: a warped face is found by halving between the cell's planes and the old top, so a column the warp
    // takes in and out more than once may keep a sliver over the face; upgrade if a rough face shows floating bits
    pub(super) fn cut(&self, h: f64, d: DVec3) -> f64 {
        if !self.has_removed() {
            return h;
        }
        let cells = self.removed.read().unwrap_or_else(|e| e.into_inner());
        let (mut h, mut last) = (h, usize::MAX);
        // (a column through several cells: each one under the last one's face, which is in the last one still)
        for _ in 0..=cells.len() {
            let Some((k, c)) = cells.iter().enumerate().find(|&(k, c)| k != last && c.inside(d * h)) else { break };
            last = k;
            let lo = c.span(DVec3::ZERO, d).0.max(0.0);
            let was = h;
            h = if c.noise_amp == 0.0 {
                lo
            } else {
                let (mut a, mut b) = (lo, h);
                for _ in 0..24 {
                    let m = 0.5 * (a + b);
                    if c.inside(d * m) { b = m } else { a = m }
                }
                a
            };
            if h == was && c.noise_amp != 0.0 {
                break;
            }
        }
        h
    }
    /// Whether ground at radius `h` along d (`height`'s) is a removed cell's face.
    pub fn on_cut(&self, d: DVec3, h: f64) -> bool {
        self.in_removed(d * (h + 0.05))
    }
    /// The ground (`material`) of a column whose ground, at radius `h`, is a removed cell's face: the deep rock of
    /// `rock` (the mantle's where it has one) at the top's and the band's depth, the column's rock under them.
    pub(super) fn cut_ground(&self, rock: Rock, h: f64, g: [u16; 3]) -> [u16; 3] {
        let at = |r: f64| self.rock(rock, r as f32, g[2]);
        [at(h - 0.5), at(h - 2.0), g[2]]
    }
    /// The body as the fragment of `parent` in `cell`, carried by `t` (step 4a of ADR 0340's 4b): its blocks are its
    /// parent's before the break (`piece_block`) and its height the outermost of them along each ray from its centre
    /// (`piece_height`), read through its own grid. Its grid reaches down to an eighth of its radius, as a slab's
    /// face can lie far under its outer radius. Only on the noise land (a body with no map).
    // shortcut: a fragment's ground under an eighth of its radius is not stored (a slab thinner than that has its
    // middle undrawn); upgrade with the deep grid of `with_mantle` if thin pieces show it
    pub fn with_cell(mut self, parent: Arc<Body>, cell: Cell, t: DAffine3, scars: usize) -> Self {
        assert!(self.baked.is_none() && self.land.is_none(), "a fragment's land is its parent's");
        self.r0 = self.radius / 8.0;
        self.layers = (((self.radius + AMP + BUILD_HEADROOM) / self.r0).ln() / self.lnq).ceil() as i32;
        let (hull, axes, thin) = hull(&parent, &cell, t, self.radius);
        self.piece = Some(Box::new(Piece { parent, cell, inv: t.inverse(), t, scars, hull, axes, thin }));
        self
    }
    /// The reach of the piece of `parent` in `cell` carried by `t`: the farthest of its ground over 1024 directions
    /// and 8 m (a break's pieces' on its worker, sent with the cut; a ridge between the directions is under the
    /// grid's headroom over the reach, `AMP` and more).
    pub fn piece_reach(parent: &Arc<Body>, cell: &Cell, t: DAffine3, scars: usize) -> f64 {
        let probe = Piece { parent: parent.clone(), cell: cell.clone(), inv: t.inverse(), t, scars, hull: Vec::new(), axes: Vec::new(), thin: 0.0 };
        lattice(1024).map(|d| Body::piece_height(&probe, d)).fold(0.0, f64::max) + 8.0
    }
    /// `with_cell` on a body just big enough for the piece (`piece_reach`), its noise from the cell's seed.
    pub fn from_cell(parent: Arc<Body>, cell: Cell, t: DAffine3) -> Body {
        let n = parent.scars().len();
        let far = Body::piece_reach(&parent, &cell, t, n);
        Body::of_cell(parent, cell, t, far, n)
    }
    /// `with_cell` on a body of radius `far` (its reach, the sphere it collides as). Its columns per face edge are a
    /// power of two of chunks, the nearest to its size, so its chunks have coarser levels over them as any body's and
    /// a far piece is a few chunks, not thousands (ADR 0362); its layers are 1 m at `far`, so its blocks are 0.7 to
    /// 1.4 m across there.
    pub fn of_cell(parent: Arc<Body>, cell: Cell, t: DAffine3, far: f64, scars: usize) -> Body {
        let k = (far / Body::radius_of(CS)).max(1.0).log2().round() as u32;
        let mut b = Body::new(DVec3::ZERO, CS << k, cell.noise_seed as i32);
        (b.radius, b.lnq) = (far, (1.0 + BLOCK / far).ln());
        b.with_cell(parent, cell, t, scars)
    }
    /// Whether chunk k of a fragment lies wholly outside its cell, so holds none of its land (false for any other body).
    pub fn piece_misses(&self, k: crate::world::Key) -> bool {
        let Some(pc) = &self.piece else { return false };
        let b = self.bounds(k);
        pc.cell.margin(pc.inv.transform_point3(b.c - self.centre)) > b.rad + pc.cell.reach()
    }
    /// The transform from its parent's frame to its own (a fragment), None for any other body.
    pub fn piece_transform(&self) -> Option<DAffine3> {
        self.piece.as_ref().map(|p| p.t)
    }
    /// A fragment's surface radius along its unit direction d: the outermost point of its ray that is its parent's
    /// ground (under the parent's height before the break) inside its cell; 0 where the ray meets none.
    // shortcut: stepped down from the cell's or the parent's top by the gap to the parent's ground, then found by false
    // position, so a ridge narrower than a step is stepped over; upgrade if a fragment's skyline loses its peaks
    pub(super) fn piece_height(pc: &Piece, d: DVec3) -> f64 {
        with_scars(pc.scars, || Body::piece_height_seen(pc, d))
    }
    fn piece_height_seen(pc: &Piece, d: DVec3) -> f64 {
        let p = &pc.parent;
        let (o, e) = (pc.inv.translation, pc.inv.transform_vector3(d));
        let (lo, hi) = pc.cell.span(o, e);
        let top = hi.min(sphere_exit(o, e, p.radius + AMP));
        if !(lo <= top) {
            return 0.0;
        }
        let at = |t: f64| o + e * t;
        // metres over the parent's ground before the break, radially
        let gap = |t: f64| at(t).length() - p.height_uncut(at(t).try_normalize().unwrap_or(DVec3::Y));
        let mut t = top;
        let mut gb = gap(t);
        if gb > 0.0 {
            // down by the gap over the ray's slant till under the ground, then false position between the two
            let (mut a, mut ga) = (t, gb);
            loop {
                let slant = at(a).try_normalize().map_or(1.0, |u| u.dot(e)).max(0.2);
                t = (a - (ga / slant).max(0.25)).max(lo);
                gb = gap(t);
                if gb <= 0.0 {
                    break;
                }
                if t <= lo {
                    return 0.0;
                }
                (a, ga) = (t, gb);
            }
            for _ in 0..30 {
                if a - t < 0.01 {
                    break;
                }
                let m = (a - ga * (a - t) / (ga - gb)).clamp(t + 0.001 * (a - t), a - 0.001 * (a - t));
                let gm = gap(m);
                if gm <= 0.0 { (t, gb) = (m, gm) } else { (a, ga) = (m, gm) }
            }
        }
        // a warped face: down till in the cell, then halved
        if !pc.cell.inside(at(t)) {
            let solid = |t: f64| pc.cell.inside(at(t)) && gap(t) <= 0.0;
            let mut a = t;
            loop {
                t -= 0.25;
                if t <= lo {
                    return 0.0;
                }
                if solid(t) {
                    break;
                }
                a = t;
            }
            for _ in 0..12 {
                let m = 0.5 * (a + t);
                if solid(m) { t = m } else { a = m }
            }
        }
        t
    }
    /// A fragment's ground over its direction d, its top at radius `h`: its parent's ground at that point before
    /// the break where the top is the parent's old surface, else the face's rock at that depth.
    pub(super) fn piece_ground(&self, pc: &Piece, d: DVec3, h: f64) -> [u16; 3] {
        with_scars(pc.scars, || self.piece_ground_seen(pc, d, h))
    }
    fn piece_ground_seen(&self, pc: &Piece, d: DVec3, h: f64) -> [u16; 3] {
        let q = pc.inv.transform_point3(d * h);
        let p = &pc.parent;
        let e = q.try_normalize().unwrap_or(DVec3::Y);
        let (f, i, j) = p.locate(e);
        let hp = p.height_uncut_at(f, i, j, e, 0);
        let g = p.ground_at(f, i, j, e, hp);
        if q.length() > hp - 0.5 { g } else { p.cut_ground(p.rock_at(f, i, j, e), q.length() + 0.5, g) }
    }
    /// A fragment's generated block at point p (from its centre, its frame): its parent's before the break at
    /// T^-1 p inside its cell, air outside; AIR for a body that is no fragment.
    pub fn piece_block(&self, p: DVec3) -> u16 {
        self.piece_block_with(p, &mut Memo::default())
    }
    pub(super) fn piece_block_with(&self, p: DVec3, memo: &mut Memo) -> u16 {
        let Some(pc) = &self.piece else { return AIR };
        let q = pc.inv.transform_point3(p);
        if !pc.cell.inside(q) {
            return AIR;
        }
        with_scars(pc.scars, || pc.parent.uncut_block(q, memo))
    }
    /// What it generated at point q (from its centre) before any cell was taken out of it: `generated_under`'s rule
    /// on the land before the break.
    // shortcut: a river's bed on that land is asked of the water after the break (`bed`), so a bed by a face may
    // read as the biome's ground; upgrade if fragments show it
    pub(super) fn uncut_block(&self, q: DVec3, memo: &mut Memo) -> u16 {
        if self.gas {
            return AIR;
        }
        let (f, i, j) = self.locate(q);
        let (ci, cj) = ((i.floor() as i32).clamp(0, self.n - 1), (j.floor() as i32).clamp(0, self.n - 1));
        let z = self.layer_of(q.length()).floor() as i32;
        let Memo { cols, spots } = memo;
        let col = cols.entry((f, ci, cj)).or_insert_with(|| {
            let (x, y) = (ci as f64 + 0.5, cj as f64 + 0.5);
            let d = self.dir(f, x, y);
            let h = self.height_uncut_at(f, x, y, d, 0);
            (h, self.ground_at(f, x, y, d, h), self.col_rock(f as u8, ci, cj), None)
        });
        let (h, g, rock) = (col.0, col.1, col.2);
        let r = self.layer_r(z as f64 + 0.5);
        let depth = h - r;
        if depth < 0.0 {
            if self.baked.is_none() || -depth > PLANT_TOP {
                return AIR;
            }
            let plants = col.3.get_or_insert_with(|| self.plants_with(f, ci, cj, &mut |g, cx, cy| *spots.entry((g, cx, cy)).or_insert_with(|| self.candidate_of(g, cx, cy, false, true, |_| true))));
            return plants.iter().find(|p| p.0 == z).map_or(AIR, |p| p.1);
        }
        if self.col_caves(f as u8, ci, cj).iter().any(|&(lo, hi)| (lo..hi).contains(&z)) {
            return AIR;
        }
        if let Some(k) = self.ore_at(f as u8, ci, cj, z, h) {
            return self.ore_block(k);
        }
        if z < 0 {
            return g[2];
        }
        if depth >= 4.0 {
            if let Some((k, gk)) = self.halo_at(f as u8, ci, cj, z) {
                return self.halo_block(k, gk);
            }
            return self.rock(rock, r as f32, g[2]);
        }
        material(depth, &g)
    }
    /// How far a piece of a break reaches from its centre along its unit direction d (its frame), its hull's support
    /// (ADR 0358's contact: it rests on its flat cut faces, not on its sphere); its radius for any other body.
    // shortcut: the cut faces' warp (a few m) is left out
    pub(super) fn support(&self, d: DVec3) -> f64 {
        match &self.piece {
            Some(pc) if !pc.hull.is_empty() => pc.hull.iter().map(|p| p.dot(d)).fold(f64::MIN, f64::max).clamp(0.0, self.radius),
            _ => self.radius,
        }
    }
    /// Its faces to push a touch along (`Piece::axes`): none for a body that is no piece.
    pub(super) fn axes(&self) -> &[(DVec3, f64)] {
        self.piece.as_ref().map_or(&[], |pc| &pc.axes)
    }
    /// Half its thickness (`Piece::thin`), its radius for a body that is no piece.
    pub(super) fn thin(&self) -> f64 {
        self.piece.as_ref().filter(|pc| !pc.hull.is_empty()).map_or(self.radius, |pc| pc.thin)
    }
    /// Its surface radius over a cube map of `res` x `res` points a face (face, then row, then column), m: a
    /// fragment's shape for its far impostor.
    pub fn radii(&self, res: usize) -> Vec<f32> {
        let k = self.n as f64 / res as f64;
        (0..6).flat_map(|f| (0..res * res).map(move |c| (f, c))).map(|(f, c)| self.height(self.dir(f, ((c % res) as f64 + 0.5) * k, ((c / res) as f64 + 0.5) * k)) as f32).collect()
    }
}
