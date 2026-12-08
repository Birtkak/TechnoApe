//! LOD octree selection, job scheduling on worker threads, GPU sub-allocation of chunk meshes.
use crate::mesh::{mesh_cracked, Mesh};
use crate::liquid::{Col, TILE};
use crate::world::{cave_quads, fold, generate_raw, metal_quads, pidx, skirt, river_quads, sea_quads, Block, Bounds, Facing, FxMap, Gen, Key, World, CS, P};
use glam::{DQuat, DVec3, IVec3, Vec4};
use crate::clutter::Still;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

type Job = Box<dyn FnOnce() + Send>;

/// The mesh jobs sent and not started: each one `rayon::spawn` runs the first an edit asked for (`Slot::hurry`),
/// else the first sent. The choice is made as a worker starts, so an edit's remesh never waits for the queue, only
/// for the jobs already running, and the queue can be long enough to keep the workers busy through a fast flight.
#[derive(Default)]
struct Jobs {
    urgent: VecDeque<(Key, Job)>,
    rest: VecDeque<(Key, Job)>,
    /// The footprints of the jobs that run now.
    busy: Vec<Foot>,
}

/// A chunk's footprint: the chunks over one another, which share a height tile (`Body::tile`).
type Foot = (u16, u8, u8, i32, i32);

impl Jobs {
    /// The next job, its footprint busy until `done`. Of those nothing hurries, the first whose footprint no other
    /// worker is on: chunks over one another are sent together, and two started at once each built the tile they
    /// share (half of the tiles near the camera were built twice or more, most of a job's time).
    fn take(&mut self) -> Option<(Foot, Job)> {
        /// How far down the queue to look: past a few columns of chunks, not so far that near ones wait.
        const LOOK: usize = 128;
        let foot = |k: &Key| (k.body, k.face, k.level, k.pos.x, k.pos.y);
        let (k, job) = self.urgent.pop_front().or_else(|| {
            let i = self.rest.iter().take(LOOK).position(|(k, _)| !self.busy.contains(&foot(k))).unwrap_or(0);
            self.rest.remove(i)
        })?;
        self.busy.push(foot(&k));
        Some((foot(&k), job))
    }
    fn done(&mut self, f: Foot) {
        if let Some(i) = self.busy.iter().position(|b| *b == f) {
            self.busy.swap_remove(i);
        }
    }
    /// An edit in a chunk whose job waits: that job goes first (its slot takes no new job until it is back).
    fn hurry(&mut self, k: Key) {
        if let Some(i) = self.rest.iter().position(|j| j.0 == k) {
            let j = self.rest.remove(i).unwrap();
            self.urgent.push_back(j);
        }
    }
}


#[derive(Clone, Copy)]
pub struct Opts {
    /// A chunk splits when the camera is nearer than k chunk edges.
    pub k: f64,
    pub greedy: bool,
    /// Fancy leaves (ADR 0069): level 0 keeps the faces behind and between cutout blocks; the client remeshes
    /// level 0 when it changes.
    pub cutout: bool,
    pub horizon: bool,
    pub prefetch_s: f64,
    pub max_inflight: usize,
}

/// First-fit free list over the quad buffer, in quad units.
pub struct Alloc {
    free: Vec<(u32, u32)>, // sorted (offset, len)
    pub used: u64,
    pub cap: u32,
    /// An allocation failed and nothing was released since: a new mesh would fail too.
    pub full: bool,
}
impl Alloc {
    pub fn new(cap: u32) -> Self {
        Alloc { free: vec![(0, cap)], used: 0, cap, full: false }
    }
    pub fn alloc(&mut self, n: u32) -> Option<u32> {
        let Some(i) = self.free.iter().position(|f| f.1 >= n) else {
            self.full = true;
            return None;
        };
        let (o, l) = self.free[i];
        if l == n {
            self.free.remove(i);
        } else {
            self.free[i] = (o + n, l - n);
        }
        self.used += n as u64;
        Some(o)
    }
    pub fn release(&mut self, o: u32, n: u32) {
        self.full = false;
        self.used -= n as u64;
        let i = self.free.partition_point(|f| f.0 < o);
        self.free.insert(i, (o, n));
        if i + 1 < self.free.len() && self.free[i].0 + self.free[i].1 == self.free[i + 1].0 {
            self.free[i].1 += self.free[i + 1].1;
            self.free.remove(i + 1);
        }
        if i > 0 && self.free[i - 1].0 + self.free[i - 1].1 == self.free[i].0 {
            self.free[i - 1].1 += self.free[i].1;
            self.free.remove(i);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Pending,
    Empty,
    Ready { off: u32, len: u32, counts: [u32; 6], water: u32, cut: u32, ray_cut: u32, fluff: u32, glass: u32, still: u32, low: u32 },
}

/// Every chunk the selection visits has a slot (it caches the bounds); only wanted leaves get a mesh.
struct Slot {
    state: State,
    last_seen: u64,
    want_v: u32,
    shown_v: u32,
    /// Which slot of its chunk it is: one dropped and made again counts its versions from 0 too, so a job's version
    /// alone does not say whose mesh it brings.
    epoch: u32,
    inflight: bool,
    bounds: Bounds,
    /// The walk that last drew it as a wanted leaf: a touch on a frame without a walk requests it (ADR 0025, F).
    leaf_at: u64,
    /// The walk that last drew it, and where in its list.
    drawn_at: (u64, u32),
    /// The climate at its footprint's corners (`clutter::chunk_climate`, ADR 0091), from its last mesh job.
    clim: u32,
    /// Which ways its faces look, from its first mesh on (`Streamer::facing`).
    facing: Option<Box<Facing>>,
    key: Key,
    /// Its children's places in the slab by child number: `UNKNOWN` until looked up, `NONE` when it has no slot.
    kids: [u32; 8],
    /// False once evicted: its place in the slab waits for another chunk.
    live: bool,
    /// `Streamer::complete_at`'s answer for the walk of that number (`Streamer::walk_no`).
    complete: (u64, bool),
    /// The version an edit asked for (`touch_block`; 0: none): until it is shown, its mesh job goes with the
    /// holes, by distance alone, not after every chunk still to come (`hurry`).
    urgent: u32,
}

/// No slot (`Slot::kids`, a walk's stack: not made yet).
const NONE: u32 = u32::MAX;
/// A child not looked up yet (`Slot::kids`).
const UNKNOWN: u32 = u32::MAX - 1;

/// The slots by key, and in a slab where each knows its children's places: the walk follows those instead of
/// hashing a key per look (a walk at detail 8 was some 55,000 hashed look-ups; `walk_cost`).
#[derive(Default)]
struct Slots {
    index: FxMap<Key, u32>,
    slab: Vec<Slot>,
    free: Vec<u32>,
    /// The last slot's `Slot::epoch`.
    epoch: u32,
}

/// `k`'s parent and which of its children `k` is (`Key::child`).
fn parent(k: &Key) -> (Key, usize) {
    (Key { level: k.level + 1, pos: k.pos >> 1, ..*k }, ((k.pos.x & 1) | (k.pos.y & 1) << 1 | (k.pos.z & 1) << 2) as usize)
}

impl Slots {
    fn id(&self, k: &Key) -> Option<u32> {
        self.index.get(k).copied()
    }
    fn get(&self, k: &Key) -> Option<&Slot> {
        self.id(k).map(|i| &self.slab[i as usize])
    }
    fn get_mut(&mut self, k: &Key) -> Option<&mut Slot> {
        self.id(k).map(|i| &mut self.slab[i as usize])
    }
    fn at(&self, i: u32) -> &Slot {
        &self.slab[i as usize]
    }
    fn at_mut(&mut self, i: u32) -> &mut Slot {
        &mut self.slab[i as usize]
    }
    fn len(&self) -> usize {
        self.index.len()
    }
    #[cfg(test)]
    fn iter(&self) -> impl Iterator<Item = (&Key, &Slot)> {
        self.slab.iter().filter(|s| s.live).map(|s| (&s.key, s))
    }
    fn iter_mut(&mut self) -> impl Iterator<Item = (Key, &mut Slot)> {
        self.slab.iter_mut().filter(|s| s.live).map(|s| (s.key, s))
    }
    /// `k`'s place, its slot made pending (with `bounds`) if it had none.
    fn make(&mut self, k: Key, frame: u64, bounds: impl FnOnce() -> Bounds) -> u32 {
        if let Some(i) = self.id(&k) {
            return i;
        }
        self.epoch = self.epoch.wrapping_add(1);
        let slot = Slot { state: State::Pending, last_seen: frame, want_v: 0, shown_v: 0, epoch: self.epoch, inflight: false, bounds: bounds(), leaf_at: 0, clim: 0, facing: None, drawn_at: (0, 0), urgent: 0, key: k, kids: [UNKNOWN; 8], live: true, complete: (0, false) };
        let i = match self.free.pop() {
            Some(i) => {
                self.slab[i as usize] = slot;
                i
            }
            None => {
                self.slab.push(slot);
                self.slab.len() as u32 - 1
            }
        };
        self.index.insert(k, i);
        let (p, ci) = parent(&k);
        if let Some(p) = self.id(&p) {
            self.slab[p as usize].kids[ci] = i;
        }
        i
    }
    /// The place of child `ci` (key `c`) of the slot at `p`, or `NONE`.
    fn kid(&self, p: u32, ci: usize, c: &Key) -> u32 {
        match self.slab[p as usize].kids[ci] {
            UNKNOWN => self.id(c).unwrap_or(NONE),
            i => i,
        }
    }
    /// Drops the slots `keep` turns down; their parents forget them.
    fn retain(&mut self, mut keep: impl FnMut(&mut Slot) -> bool) {
        for i in 0..self.slab.len() {
            if self.slab[i].live && !keep(&mut self.slab[i]) {
                let k = self.slab[i].key;
                self.slab[i].live = false;
                self.index.remove(&k);
                self.free.push(i as u32);
                let (p, ci) = parent(&k);
                if let Some(p) = self.id(&p) {
                    self.slab[p as usize].kids[ci] = NONE;
                }
            }
        }
    }
}

impl std::ops::Index<&Key> for Slots {
    type Output = Slot;
    fn index(&self, k: &Key) -> &Slot {
        &self.slab[self.index[k] as usize]
    }
}

/// The last LOD walk (ADR 0025, F): which chunks it drew, their bounds, its stats, and the camera in each
/// body's frame it walked for. Frames without a walk cull this list instead.
struct Walk {
    draws: Vec<(DrawChunk, Bounds)>,
    /// Where `draws` starts in the walk's output.
    first: u32,
    /// Its `Streamer::draw_no`: a slot whose `drawn_at` has it is in `draws` at that place.
    stamp: u64,
    /// Per body: the visible chunks still pending, and those of them with nothing drawn over them.
    missing: Vec<u32>,
    holes: Vec<u32>,
    /// The jobs it asked for, which a body kept from it asks again (they are dropped when the workers are full).
    reqs: Vec<(f64, Key)>,
    /// Per body: a child left out of view held its cover, a choice a new look may change (such a body is walked).
    by_view: Vec<bool>,
    /// Per body: the camera in its frame when it was last walked.
    cams: Vec<DVec3>,
    /// The look it was walked for (`View::planes`).
    planes: [Vec4; 6],
}

impl Slot {
    fn needs_job(&self) -> bool {
        (self.state == State::Pending || self.shown_v < self.want_v) && !self.inflight
    }
    /// An edit's version is not shown yet: its job is not put after the chunks still to come.
    fn hurry(&self) -> bool {
        self.shown_v < self.urgent
    }
}

pub struct JobResult {
    key: Key,
    version: u32,
    epoch: u32,
    mesh: Option<Mesh>,
    pub us: f64,
    /// From the request to a worker taking it up.
    wait_us: f32,
    clim: u32,
    facing: Option<Box<Facing>>,
}

/// One drawable range of the quad buffer: `len` quads, the last `water` of them the sea's surface and the `cut`
/// before those the still models' (clutter, ADR 0082), the `glass` before those the glass blocks' (ADR 0081) and
/// the `cut` before those the cutout blocks' (ADR 0069).
#[derive(Clone, Copy)]
pub struct DrawChunk {
    pub key: Key,
    pub off: u32,
    pub len: u32,
    /// The opaque quads by the way they face (`Mesh::counts`).
    pub counts: [u32; 6],
    pub water: u32,
    pub cut: u32,
    /// How many of `cut` are not opaque to a ray: the mesh's own (`Mesh::ray_cut`), not the setting's.
    pub ray_cut: u32,
    /// How many of `cut`, first among them, open on air: the fluff's (`Mesh::fluff`, ADR 0103).
    pub fluff: u32,
    pub glass: u32,
    pub still: u32,
    /// How many of `still`, last among them, are low plants' (`Mesh::low`).
    pub low: u32,
    /// Outside the view or behind a horizon: not drawn, only traced.
    pub hidden: bool,
    /// From the camera to its bounding sphere, metres: the draws go near to far (ADR 0025, D).
    pub dist: f32,
    /// From the camera to its centre, metres: glass blends far to near by it (ADR 0081; `dist` is 0 for every chunk
    /// round the camera).
    pub centre: f32,
    /// The climate at its footprint's corners (`clutter::chunk_climate`): the grass's and the plants' tint (ADR 0091).
    pub clim: u32,
}

#[derive(Default, Clone, Copy)]
pub struct FrameStats {
    pub missing: u32,
    pub holes: u32,
    pub applied: u32,
    pub applied_nonempty: u32,
    pub requests: u32,
}

/// Edits of blocks that name a model become air for the mesher (ADR 0047).
pub fn hide_models(edits: &mut [(u32, u16)], reg: &crate::blocks::Registry) {
    for e in edits.iter_mut() {
        if reg.get(e.1).is_some_and(|d| d.model.is_some()) {
            e.1 = crate::blocks::AIR;
        }
    }
}

/// Added to a request's distance when something is already drawn there: every hole goes first.
const REFINE: f64 = 1e9;

/// The chunks, at the levels whose bits are set in `levels`, whose cells or padding sample block `b`.
fn sampling(world: &World, b: Block, levels: u32) -> Vec<Key> {
    let body = &world.bodies[b.body as usize];
    let mut keys = Vec::new();
    for l in 0..=body.root_level {
        if levels >> l & 1 == 0 {
            continue;
        }
        // a placed block anywhere in a coarse cell can change it, not only its middle (ADR 0109)
        let cell = b.pos.div_euclid(IVec3::splat(1i32 << l));
        let own = Key { body: b.body, face: b.face, level: l, pos: cell.div_euclid(IVec3::splat(CS)) };
        let start = keys.len(); // keys of other levels never match
        keys.push(own);
        // a cell off its chunk's sides is padding of no other chunk
        let local = cell.rem_euclid(IVec3::splat(CS));
        if local.cmpgt(IVec3::ZERO).all() && local.cmplt(IVec3::splat(CS - 1)).all() {
            continue;
        }
        // all 26 neighbours: the mesher's corner shading reads the diagonal padding too
        for i in 0..27 {
            let c = cell + IVec3::new(i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1);
            let (f, ci, cj) = fold(b.face as usize, c.x, c.y, body.n >> l);
            let k = Key { face: f as u8, pos: IVec3::new(ci, cj, c.z).div_euclid(IVec3::splat(CS)), ..own };
            if !keys[start..].contains(&k) {
                keys.push(k);
            }
        }
    }
    keys
}

pub struct Streamer {
    slots: Slots,
    tx: Sender<JobResult>,
    jobs: Arc<Mutex<Jobs>>,
    rx: Receiver<JobResult>,
    pub inflight: usize,
    pub alloc: Alloc,
    pub frame: u64,
    roots: Vec<Key>,
    /// Each root's place in the slab when the walk last made or met it (checked by key: it may have been evicted).
    /// A walk at detail 8 starts from some 25,000 roots, and looking each up by its key was half its visits' hashing.
    root_ids: Vec<u32>,
    /// The bounds of the chunks this walk drew, in their order in its output (`emit_at`): `Walk::draws` without
    /// a look-up by key each.
    drawn: Vec<Bounds>,
    pub opts: Opts,
    pub job_us_total: f64,
    pub jobs_done: u64,
    /// Every applied job's wait for a worker and its own time, in us, until the owner takes them (ADR 0025, S).
    pub job_times: Vec<(f32, f32)>,
    pub alloc_fail: u64,
    pub ahead_reqs: Vec<(f64, Key)>,
    walk: Option<Walk>,
    /// The frame of the last walk; slots age from it.
    walk_frame: u64,
    /// A slot was evicted or every one changed since the last walk: the next frame walks them all.
    dirty: bool,
    /// Per body: a job of its landed, so it is walked again (on its own when nothing else changed, the last walk's
    /// chunks of the others kept, as when it moves: a break's pieces move every frame, ADR 0362).
    dirty_on: Vec<bool>,
    /// Counts the drawn walks, the partial ones too (`Walk::stamp`), and the partial ones since the last full one.
    draw_no: u64,
    partials: u64,
    /// Per body: the chunks its last walk visited, and the walk (`draw_no`) it was last walked in: a partial walk
    /// spends `WALK_BUDGET` visits, the most stale bodies first.
    walk_cost: Vec<u32>,
    walked_at: Vec<u64>,
    walk_budget: u32,
    /// The block rows these meshes were asked from (`live::rev`, ADR 0134).
    defs_rev: u64,
    /// The last walk left a cover out for a child out of view: the next frame that looks another way walks.
    look_dirty: bool,
    /// Slots touched since the last frame.
    touched: Vec<Key>,
    /// A region was touched (`touch_ring`) and not all of it has gone out: `dispatch` keeps what the workers cannot take.
    behind: bool,
    /// Walks done, for the benchmark line.
    pub walks: u64,
    /// Quad-buffer offsets released since the client last took them: their BLAS go too (ADR 0025, G).
    pub released: Vec<u32>,
    /// What level 0 lays its clutter with (ADR 0082): the still models, the sky's time it was last set at (its
    /// season picks the rows, its year what has come back), that time's (nearest season, year), and the
    /// Vegetation setting's density (ADR 0091).
    pub clutter: (Arc<Still>, f64, (i64, u32), f32),
    /// The pick-ups taken (ADR 0082): the cell each lay in and the year it was taken, as the server sends them.
    pub taken: FxMap<Block, u32>,
    /// Cells level 0 meshes as air while the client draws their block gliding in (ADR 0101): few, a slump's.
    pub gliding: Vec<Block>,
    /// Chunks the walks took off their stack, for the test of the empty leaves' shortcut.
    visits: u64,
    /// Walk every empty leaf one by one, as before the shortcut: the test's reference.
    slow_walk: bool,
    /// Pass over chunks wholly above their footprint's ceiling (`Body::ceiling`, ADR 0344): off only as the
    /// test's reference.
    pub ceiling: bool,
    /// Every chunk, at every level, that holds an edited level-0 chunk (`World::edits`): an edit can stand above
    /// the ceiling. Made again when the edited chunks' count changes or a block is touched.
    edited: std::collections::HashSet<Key, std::hash::BuildHasherDefault<crate::world::Fx>>,
    edited_n: Option<usize>,
    /// `CEILING_RAISED` at the last frame.
    raised_seen: u64,
    /// Counts the walks of both kinds (drawn and look-ahead): what a slot's remembered `complete` is for.
    walk_no: u64,
    /// Per body (step 6b, `seen`): whether its roots are walked, and whether the last drawn walk left no hole in
    /// view on it (its ground drawn wherever it shows; until then the sky keeps its point, `ready`).
    pub on: Vec<bool>,
    ready: Vec<bool>,
    /// The home and its moon sized out by `seen` too, as a lazy body is (a client's `drop_home=1`; step 6b's
    /// review: off by default while their drop's loss of the GPU device is open).
    pub size_all: bool,
}

/// A body streams in once it is this many pixels across, and out again under `OUT_PX` (step 6b): well under the
/// 1.5 at which the sky starts to hand its point over to its disc (`sky::HAND_LO`), so its coarse ground is in
/// first; the factor two between them keeps a camera on the line from loading and dropping it every frame.
pub const IN_PX: f64 = 1.0;
/// A walk of every body after this many partial walks (`select`'s, while only other bodies than the camera's move):
/// the slots of the others age from the last full one (`evict`).
const FULL_EVERY: u64 = 60;
/// The visits a partial walk spends on the bodies other than the camera's own, about 7 ms (bugs/2026-12-04_18-48-59:
/// a break's pieces fly apart and their meshes land, so every frame re-walked a dozen of them, 50,000 visits, 35 ms).
/// The most stale go first and at least one a frame; the others are drawn as last walked, and walked in the frames after.
const WALK_BUDGET: u32 = 12_000;
pub const OUT_PX: f64 = 0.5;

/// How many pixels across a ball of radius r is from distance d, a pixel being `px` radians.
pub fn apparent_px(r: f64, d: f64, px: f64) -> f64 {
    2.0 * (r / d.max(r)).asin() / px
}

pub struct View {
    pub cam: DVec3,
    pub planes: [Vec4; 6], // camera-relative frustum planes, inside when dot >= 0
    hz: Vec<Horizon>,
    /// Per body (ADR 0022): the camera in the body's frame, and the body's frame turned into the camera's.
    /// Distances are measured in the body's frame; the frustum and the horizons in the camera's.
    at: Vec<(DVec3, DQuat)>,
}

/// The cone from the camera that touches a body's core, so the per-chunk test has no divide.
struct Horizon {
    u: DVec3,   // unit vector from the camera to the core's centre
    plane: f64, // distance along u to the circle where the cone touches the core
    sin: f64,   // of the cone's half angle
    cos: f64,
}

impl View {
    pub fn new(cam: DVec3, planes: [Vec4; 6], world: &World) -> Self {
        let cf = world.frame_at(cam);
        let at: Vec<(DVec3, DQuat)> = (0..world.bodies.len())
            .map(|b| {
                let (r, off) = world.place(cf, b);
                (r * (cam - world.nominal(cf)) + off, world.place(b, cf).0)
            })
            .collect();
        let hz = world.bodies.iter().enumerate().filter_map(|(i, b)| {
            let cv = at[i].1 * (b.centre - at[i].0);
            let dc = cv.length();
            // the core hides what is behind it, less what a break's hole took of it (its floor is drawn in there)
            let occ = b.r0.min(b.intact_r());
            // (a fragment's core under 3 degrees across hides next to nothing: 170 pieces' cones were most of a
            // frame's cull, ADR 0362; so does a core a hole left a small ball of)
            if dc <= occ || (world.is_fragment(i) && occ < 0.025 * dc) || occ < 0.1 * b.r0 {
                return None;
            }
            let t2 = dc * dc - occ * occ;
            Some(Horizon { u: cv / dc, plane: t2 / dc, sin: occ / dc, cos: t2.sqrt() / dc })
        }).collect();
        View { cam, planes, hz, at }
    }
    /// A point of body `body` from the camera, in the camera's frame.
    fn rel(&self, body: u16, p: DVec3) -> DVec3 {
        let (c, r) = self.at[body as usize];
        r * (p - c)
    }
    /// The look-ahead's view (prefetch): the camera at `now` moved by `step` in a straight line, stopped where the
    /// line goes under the ground over its end (or deeper than the camera already is), or where it goes through a
    /// body to come out on the far side. A fast landing's guess a kilometre under Luna walked the rock round it,
    /// 280,000 slots and 30 ms of the frame thread (the gate's orbit spike).
    /// shortcut: a camera lower than the ground at the end (flying up a valley into a hill) is not stopped at the
    /// hill, and one already under the ground keeps no look-ahead downwards; neither walks a body's deep rock
    pub fn ahead(world: &World, now: DVec3, step: DVec3, planes: [Vec4; 6]) -> Self {
        let (a, g) = (View::new(now, planes, world), View::new(now + step, planes, world));
        let mut s = 1.0f64;
        for (b, body) in world.bodies.iter().enumerate().filter(|(_, b)| !b.gas) {
            // in the body's own frame, where the line is p + t d, t in 0..1
            let (p, d) = (a.cam_in(b as u16) - body.centre, g.cam_in(b as u16) - a.cam_in(b as u16));
            let (e, qa) = (p + d, d.length_squared());
            // the ground over the end, a peak up to AMP over the radius (a body not loaded has no map: its radius)
            let ground = if world.loaded(b) && e.length() > 1.0 { body.top(e.normalize()) } else { body.radius };
            let mut floor = p.length().min(ground);
            if e.length() >= floor {
                // the end is over the ground: it still went under if the line's nearest point to the centre is
                let t = if qa > 0.0 { (-p.dot(d) / qa).clamp(0.0, 1.0) } else { 0.0 };
                floor = p.length().min(body.radius);
                if (p + d * t).length() >= floor {
                    continue;
                }
            }
            // the first t where |p + t d| = floor (p is on or over it)
            let (qb, qc) = (2.0 * p.dot(d), p.length_squared() - floor * floor);
            s = s.min(((-qb - (qb * qb - 4.0 * qa * qc).max(0.0).sqrt()) / (2.0 * qa)).clamp(0.0, 1.0));
        }
        if s < 1.0 { View::new(now + step * s, planes, world) } else { g }
    }
    /// The camera in body `body`'s frame.
    pub fn cam_in(&self, body: u16) -> DVec3 {
        self.at[body as usize].0
    }
    fn in_frustum(&self, body: u16, b: &Bounds) -> bool {
        let c = self.rel(body, b.c).as_vec3();
        let r = -b.rad as f32;
        self.planes.iter().all(|p| p.truncate().dot(c) + p.w >= r)
    }
}

/// Is the whole sphere hidden behind a body's core (never dug, so a safe occluder)?
/// Hidden = past the touching circle and inside the cone, by its own radius.
fn horizon_hidden(v: DVec3, h: &Horizon, b: &Bounds) -> bool {
    let along = v.dot(h.u);
    if along - b.rad < h.plane {
        return false;
    }
    let across = (v.length_squared() - along * along).max(0.0).sqrt();
    h.sin * along - h.cos * across >= b.rad
}

impl Drop for Streamer {
    /// Its jobs not started are dropped: a new world's (a teleport, the next session) do not wait behind them.
    fn drop(&mut self) {
        let mut q = self.jobs.lock().unwrap();
        q.urgent.clear();
        q.rest.clear();
    }
}

/// Body `bi`'s chunk tree roots (none for a gas body: step 6a, the sky's shader draws it).
fn roots_of(world: &World, bi: usize, roots: &mut Vec<Key>) {
    let b = &world.bodies[bi];
    if b.gas {
        return;
    }
    let top = (b.layers - 1) >> (5 + b.root_level);
    for face in 0..6 {
        for z in 0..=top {
            for y in 0..b.roots() {
                for x in 0..b.roots() {
                    let k = Key { body: bi as u16, face, level: b.root_level, pos: IVec3::new(x, y, z) };
                    // (a fragment's roots outside its cell hold none of its land, ADR 0362)
                    if !b.piece_misses(k) {
                        roots.push(k);
                    }
                }
            }
        }
    }
    // one walk down to the deepest floor (`core_open` asks every cell)
    let lo = if world.is_fragment(bi) { Some(MIN_CORE) } else { b.removed().iter().map(floor_lo).reduce(f64::min) };
    if let Some(lo) = lo {
        core_roots(world, bi, lo, roots);
    }
    b.ceiling();
}

/// The roots under layer 0 of body `bi` that may show ground there (`Body::core_open`), those not in `roots` yet,
/// down to radius `lo`: the core is walked only where a break's hole opens it, or a piece's cell lies (step 4a of
/// ADR 0340's 4b).
fn core_roots(world: &World, bi: usize, lo: f64, roots: &mut Vec<Key>) {
    let b = &world.bodies[bi];
    if b.gas {
        return;
    }
    let span = CS << b.root_level;
    let bottom = (b.layer_of(lo) - 1.0).floor() as i32;
    if bottom >= 0 {
        return;
    }
    for face in 0..6 {
        for z in bottom.div_euclid(span)..0 {
            for y in 0..b.roots() {
                for x in 0..b.roots() {
                    let k = Key { body: bi as u16, face, level: b.root_level, pos: IVec3::new(x, y, z) };
                    let bd = b.bounds(k);
                    if b.core_open(bd.c - b.centre, bd.rad) && !roots.contains(&k) {
                        roots.push(k);
                    }
                }
            }
        }
    }
}

/// Chunk k's edge for its detail, m: its nominal one (`Key::edge`), or under layer 0 its real one, as much smaller
/// as its layers are nearer the centre (with the nominal edge a core near the camera split to its finest everywhere,
/// its columns all meeting there: 12,000 chunks and 18 ms a walk 10 m from the centre).
/// On a break's piece, its grid resampled from its own small floor (`r0` an eighth of its radius), every chunk under
/// its top is as much smaller as its layers are nearer the centre, over layer 0 too (bugs/2026-12-04_18-48-59: buried
/// near a piece's floor, 72,000 chunks of 2 m asked as if 32 m, 80 ms a walk).
fn edge(world: &World, k: &Key) -> f64 {
    let b = &world.bodies[k.body as usize];
    if world.is_fragment(k.body as usize) {
        return k.edge() * (b.layer_r((k.base().z + k.span()) as f64) / b.radius).min(1.0);
    }
    if k.pos.z >= 0 {
        return k.edge();
    }
    k.edge() * b.layer_r((k.base().z + k.span()) as f64) / b.r0
}

/// How deep `core_roots` goes under removed cell `cell`: its floor's nearest point to the centre, less the warp
/// (dozens of the core's thin layers).
fn floor_lo(cell: &crate::world::Cell) -> f64 {
    if cell.planes.len() == 1 { cell.planes[0].d.abs() - cell.noise_amp * 3f64.sqrt() } else { 0.0 }.max(MIN_CORE)
}

/// The ball round a body's centre, m, the core's walk leaves out (`core_roots`): its layers shrink without end there.
/// Each halving of it costs a few hundred chunks more near the centre (the core's chunks by their real size,
/// `edge`), so a floor through the centre is open only within a block's half of it.
const MIN_CORE: f64 = 0.25;

impl Streamer {
    pub fn new(world: &World, cap: u32, opts: Opts) -> Self {
        let (tx, rx) = channel();
        let mut roots = Vec::new();
        for bi in 0..world.bodies.len() {
            roots_of(world, bi, &mut roots);
        }
        Streamer {
            slots: Slots::default(),
            tx,
            jobs: Default::default(),
            rx,
            inflight: 0,
            alloc: Alloc::new(cap),
            frame: 0,
            root_ids: vec![NONE; roots.len()],
            drawn: Vec::new(),
            roots,
            opts,
            job_us_total: 0.0,
            jobs_done: 0,
            job_times: Vec::new(),
            alloc_fail: 0,
            ahead_reqs: Vec::new(),
            walk: None,
            walk_frame: 0,
            dirty: true,
            defs_rev: crate::live::rev(),
            look_dirty: false,
            touched: Vec::new(),
            behind: false,
            walks: 0,
            released: Vec::new(),
            clutter: (Arc::new(Still::default()), 0.0, (i64::MIN, 0), 1.0),
            taken: FxMap::default(),
            gliding: Vec::new(),
            visits: 0,
            slow_walk: false,
            ceiling: true,
            edited: Default::default(),
            edited_n: None,
            raised_seen: 0,
            walk_no: 0,
            on: world.bodies.iter().enumerate().map(|(i, b)| !b.gas && world.loaded(i)).collect(),
            dirty_on: vec![false; world.bodies.len()],
            draw_no: 0,
            partials: 0,
            walk_cost: Vec::new(),
            walked_at: Vec::new(),
            walk_budget: WALK_BUDGET,
            ready: vec![false; world.bodies.len()],
            size_all: false,
        }
    }

    /// Body `bi`, the next after the bodies this streamer has, added at runtime (ADR 0357; a break adds many at once,
    /// ADR 0362): its roots, and whether it streams.
    pub fn add_body(&mut self, world: &World, bi: usize) {
        assert_eq!(bi, self.on.len(), "the next body");
        let n = self.roots.len();
        roots_of(world, bi, &mut self.roots);
        self.root_ids.resize(self.root_ids.len() + self.roots.len() - n, NONE);
        self.on.push(!world.bodies[bi].gas && world.loaded(bi));
        self.ready.push(false);
        self.dirty_on.push(false);
        self.dirty = true;
    }
    /// Step 6b: which bodies this view streams, by how big each looks (`IN_PX`, `OUT_PX`; the camera's own body
    /// always). One that drops out has its chunks and their quad-buffer room released now. Returns the bodies it
    /// would stream whose ground is not in (`World::loaded`): the caller loads them, and they stream from the first
    /// view after.
    pub fn seen(&mut self, world: &World, view: &View, px: f64) -> Vec<usize> {
        let cf = world.frame_at(view.cam);
        let mut want = Vec::new();
        for (b, body) in world.bodies.iter().enumerate() {
            if body.gas {
                continue;
            }
            let size = apparent_px(body.radius, (view.cam_in(b as u16) - body.centre).length(), px);
            // shortcut: a body that is never lazy (the home, its moon) streams wherever the camera is, as before, unless
            // `size_all` (drop_home=1): their drop lost the GPU device until `rt::Rt::dead` kept the BLAS it frees; on
            // by default once its runs show no cost
            let wanted = cf == b || (world.lazy[b].is_none() && !self.size_all) || size >= if self.on[b] { OUT_PX } else { IN_PX };
            if wanted && !world.loaded(b) {
                want.push(b);
            }
            let on = wanted && world.loaded(b);
            if on != self.on[b] {
                self.on[b] = on;
                self.ready[b] = false;
                self.dirty = true;
                if !on {
                    let (alloc, released) = (&mut self.alloc, &mut self.released);
                    self.slots.retain(|s| {
                        let keep = s.key.body as usize != b;
                        if let (false, State::Ready { off, len, .. }) = (keep, s.state) {
                            alloc.release(off, len);
                            released.push(off);
                        }
                        keep
                    });
                }
            }
        }
        want
    }
    /// Whether body b's ground is drawn wherever it shows: it streams, and the last drawn walk left no hole in view
    /// on it (step 6b). Until then the sky draws its point in full, so no frame shows neither.
    pub fn ready(&self, b: usize) -> bool {
        self.on.get(b) == Some(&true) && self.ready[b]
    }

    /// Does the chunk reach into the streamed layers, and not wholly over its footprint's ceiling (its lowest cell's
    /// padding too) unless it holds an edit? (Sideways every child of a root is on its face.)
    fn in_band(&self, world: &World, k: Key) -> bool {
        let s = k.span();
        let b = &world.bodies[k.body as usize];
        k.pos.z * s < b.layers
            && ((k.pos.z + 1) * s > 0 || {
                // under layer 0 only where a hole's or a piece's cell's face is, or a dug cell (`core_roots`)
                let bd = b.bounds(k);
                b.core_face_near(bd.c - b.centre, bd.rad) || self.edited.contains(&k)
            })
            && (!self.ceiling || k.pos.z * s - (1 << k.level) <= b.ceiling().layer(k.face, k.level, k.pos.x, k.pos.y) || self.edited.contains(&k))
    }

    /// `edited` made again if the edited chunks changed since.
    fn mark_edited(&mut self, world: &World) {
        if self.edited_n == Some(world.edits.len()) {
            return;
        }
        self.edited.clear();
        // a dug chunk and the 26 round it: a tunnel's wall at its border is the next chunk's face, which under a
        // piece's layer 0 is walked only for the dig (`in_band`)
        // shortcut: a neighbour over a face's edge is left out; upgrade if a dig at a face's edge deep in a piece shows a hole
        for e in world.edits.keys() {
            for n in 0..27 {
                let mut k = Key { pos: e.pos + IVec3::new(n % 3 - 1, n / 3 % 3 - 1, n / 9 - 1), ..*e };
                while self.edited.insert(k) && k.level < world.bodies[k.body as usize].root_level {
                    k = Key { level: k.level + 1, pos: k.pos.div_euclid(IVec3::splat(2)), ..k };
                }
            }
        }
        self.edited_n = Some(world.edits.len());
    }

    fn resolved(&self, k: &Key) -> bool {
        matches!(self.slots.get(k), Some(s) if s.state != State::Pending)
    }

    /// Chunk `k` splits for this view: the camera is nearer than `kk` of its edges.
    fn splits(&self, world: &World, view: &View, k: &Key, kk: f64) -> bool {
        let bd = self.slots.get(k).map_or_else(|| world.bodies[k.body as usize].bounds(*k), |s| s.bounds);
        k.level > 0 && ((bd.c - view.cam_in(k.body)).length() - bd.rad).max(0.0) < kk * edge(world, k)
    }

    /// Chunk `k` draws without its parent's cover: it has a mesh (or is empty), or it splits and all its
    /// children do. Stops at the first chunk with a mesh, so it goes deep only where a fast camera split chunks
    /// that were never meshed (ADR 0038 B).
    fn complete(&self, world: &World, view: &View, k: &Key, kk: f64) -> bool {
        self.resolved(k)
            || (self.splits(world, view, k, kk)
                && (0..8).all(|i| {
                    let c = k.child(i);
                    !self.in_band(world, c) || self.complete(world, view, &c, kk)
                }))
    }

    /// `complete` for the slot at `id` (`NONE`: by its key), remembered per slot for this walk: every level asked
    /// it of the whole subtree under each child again (most of a walk at detail 8, `walk_cost`). Within one walk
    /// the answer cannot change: no job is applied, the camera and `kk` are one, and a slot the walk makes is
    /// pending, as a missing one counts.
    fn complete_at(&mut self, world: &World, view: &View, k: &Key, id: u32, kk: f64) -> bool {
        if id == NONE {
            return self.complete(world, view, k, kk);
        }
        let s = self.slots.at(id);
        if s.state != State::Pending {
            return true;
        }
        if s.complete.0 == self.walk_no {
            return s.complete.1;
        }
        let bd = s.bounds;
        let splits = k.level > 0 && ((bd.c - view.cam_in(k.body)).length() - bd.rad).max(0.0) < kk * edge(world, k);
        let done = splits
            && (0..8).all(|i| {
                let c = k.child(i);
                !self.in_band(world, c) || {
                    let ci = self.slots.kid(id, i as usize, &c);
                    self.slots.at_mut(id).kids[i as usize] = ci;
                    self.complete_at(world, view, &c, ci, kk)
                }
            });
        self.slots.at_mut(id).complete = (self.walk_no, done);
        done
    }

    /// Every in-band child of `k` has a mesh, or has children that all do, down to the finest level.
    fn kids_below(&self, world: &World, k: &Key) -> bool {
        (0..8).all(|i| {
            let c = k.child(i);
            !self.in_band(world, c) || self.resolved(&c) || (c.level > 0 && self.kids_below(world, &c))
        })
    }

    /// Draws `k`'s children, or where a child has no mesh, its own children (a stand-in, `kids_below`).
    fn emit_below(&mut self, world: &World, view: &View, k: Key, out: &mut Vec<DrawChunk>) {
        for i in 0..8 {
            let c = k.child(i);
            if self.in_band(world, c) && !self.emit(view, c, None, out) && c.level > 0 {
                self.emit_below(world, view, c, out);
            }
        }
    }

    fn hidden(&self, view: &View, body: u16, b: &Bounds) -> bool {
        let v = view.rel(body, b.c);
        !view.in_frustum(body, b) || (self.opts.horizon && view.hz.iter().any(|h| horizon_hidden(v, h, b)))
    }

    /// Walk the octree for one camera; draw = false only requests (prefetch).
    pub fn select(
        &mut self,
        world: &World,
        view: &View,
        draw: bool,
        prio_mul: f64,
        out: &mut Vec<DrawChunk>,
        reqs: &mut Vec<(f64, Key)>,
        st: &mut FrameStats,
    ) {
        // the walk depends on the camera's place and the slots only: a frame where neither changed culls the
        // last walk's chunks for this look instead (ADR 0025, F)
        let cams: Vec<DVec3> = (0..world.bodies.len()).map(|b| view.cam_in(b as u16)).collect();
        // (the asks from here on are this walk's, which the next one that keeps a body asks again)
        let req0 = reqs.len();
        // the bodies this walk walks (None: all), and the last walk, whose chunks of the others it keeps
        let (mut walked, mut old): (Option<Vec<bool>>, Option<Walk>) = (None, None);
        if draw {
            // 4 m near a body, more the higher over it: the moon's orbit alone does not force a walk
            let near = |w: &Walk, b: usize, slack: f64| {
                w.cams.get(b).is_some_and(|a| (*a - cams[b]).length() < slack + 0.01 * ((cams[b] - world.bodies[b].centre).length() - world.bodies[b].radius).max(0.0))
            };
            let moved: Vec<bool> = (0..cams.len()).map(|b| self.walk.as_ref().is_none_or(|w| !near(w, b, 4.0)) || self.dirty_on[b]).collect();
            let still = !moved.contains(&true);
            // (a hidden child's left-out cover: only a new look or place can show its hole; a walk for the same one
            // picks the same, and at detail 8 one that never came, its quad buffer full, walked 6 ms every frame,
            // ADR 0111; a fragment's move walks it alone, as below)
            let cf = world.frame_at(view.cam);
            let turned = self.look_dirty && self.walk.as_ref().is_none_or(|w| w.planes != view.planes || !near(w, cf, 0.0));
            // a tile raised a ceiling since: the chunks it lets in want a walk (a tile built by physics or a remesh)
            let raised = crate::world::CEILING_RAISED.load(std::sync::atomic::Ordering::Relaxed);
            let lifted = std::mem::replace(&mut self.raised_seen, raised) != raised;
            if still && !self.dirty && !turned && !lifted {
                self.cull(view, prio_mul, out, reqs, st);
                return;
            }
            // only the bodies that moved (or a fragment's job landed), the camera's own if the look turned, and those
            // whose cover hung on the look are walked; every other body's chunks are kept as the last walk drew them,
            // its asks asked again (a break's 170 pieces move every frame, ADR 0362; riding one, its own meshes land
            // every frame and the rest still wait for theirs: a full walk of all, 15 ms a frame, bugs/2026-12-03_17-28-50);
            // a full walk at least every `FULL_EVERY` frames, which slots age from
            let mut walk_b: Vec<bool> = match &self.walk {
                // (`by_view` is a look-dependent choice: a frame whose look did not turn re-picks the same cover)
                Some(w) if w.cams.len() == cams.len() => (0..moved.len()).map(|b| moved[b] || (turned && (w.by_view[b] || b == cf))).collect(),
                _ => vec![true; moved.len()],
            };
            self.walk_cost.resize(cams.len(), 0);
            self.walked_at.resize(cams.len(), 0);
            if self.walk.as_ref().is_some_and(|w| w.cams.len() == cams.len()) {
                let mut order: Vec<usize> = (0..walk_b.len()).filter(|&b| walk_b[b] && b != cf).collect();
                order.sort_by_key(|&b| self.walked_at[b]);
                let mut spent = 0;
                for (n, b) in order.into_iter().enumerate() {
                    if n > 0 && spent + self.walk_cost[b] > self.walk_budget {
                        // (still due: a look turned for it is not lost once the look is saved as walked)
                        walk_b[b] = false;
                        self.dirty_on[b] = true;
                    } else {
                        spent += self.walk_cost[b];
                    }
                }
            }
            let partial = !self.dirty && !lifted && self.partials < FULL_EVERY && walk_b.contains(&false);
            if partial {
                // the others' touched chunks, as a frame that only culls asks them
                for k in std::mem::take(&mut self.touched) {
                    let Some(s) = self.slots.get(&k) else { continue };
                    if !walk_b[k.body as usize] && s.leaf_at == self.walk_frame && s.needs_job() {
                        let d = ((s.bounds.c - view.cam_in(k.body)).length() - s.bounds.rad).max(0.0);
                        let hidden = self.hidden(view, k.body, &s.bounds);
                        reqs.push((d * prio_mul * if hidden { 3.0 } else { 1.0 } + if s.hurry() { 0.0 } else { REFINE }, k));
                        st.requests += 1;
                    }
                }
                for (b, m) in walk_b.iter().enumerate() {
                    if *m {
                        self.dirty_on[b] = false;
                    }
                }
                // the walked bodies set it again
                self.look_dirty = false;
                walked = Some(walk_b);
                old = self.walk.take();
                self.partials += 1;
            } else {
                self.dirty = false;
                self.look_dirty = false;
                self.touched.clear();
                self.walk_frame = self.frame;
                self.partials = 0;
                self.dirty_on.iter_mut().for_each(|d| *d = false);
            }
            self.draw_no += 1;
            self.walks += 1;
        }
        self.walk_no += 1;
        self.mark_edited(world);
        self.drawn.clear();
        let first = out.len();
        // the kept bodies' asks, those still waiting
        if let (Some(w), Some(o)) = (&walked, &old) {
            for &(p, k) in &o.reqs {
                if !w[k.body as usize] && self.slots.get(&k).is_some_and(|s| s.needs_job()) {
                    reqs.push((p, k));
                    st.requests += 1;
                }
            }
        }
        // the kept chunks of the bodies not walked, culled for this view and in this walk's list
        if let (Some(w), Some(o)) = (&walked, &old) {
            for (d, bd) in &o.draws {
                if w[d.key.body as usize] {
                    continue;
                }
                if let Some(id) = self.slots.id(&d.key) {
                    let s = self.slots.at_mut(id);
                    (s.last_seen, s.drawn_at) = (self.frame, (self.draw_no, out.len() as u32));
                }
                let centre = (bd.c - view.cam_in(d.key.body)).length();
                out.push(DrawChunk { hidden: self.hidden(view, d.key.body, bd), dist: (centre - bd.rad).max(0.0) as f32, centre: centre as f32, ..*d });
                self.drawn.push(*bd);
            }
        }
        // (chunk, covered, its slot's place when its parent knew it, which root it is or `NONE`)
        let slots = &self.slots;
        let known = |k: &Key, i: u32| (!self.slow_walk && i != NONE && slots.slab[i as usize].live && slots.slab[i as usize].key == *k).then_some(i);
        // the look-ahead passes over a body too far for its camera to split a root (its roots would only repeat the
        // drawn walk's asks): riding a break's piece, or flying, it walked all 170 bodies every fourth frame
        // (bugs/2026-12-03_17-28-50); the slow walk, the reference, walks them all
        // The look-ahead splits 10 % earlier: its camera is a straight-line guess, and a chunk the real camera
        // only grazes (a few frames inside the split distance) would otherwise never be requested ahead.
        let kk = if draw { self.opts.k } else { self.opts.k * 1.1 };
        // (by each root's own bounds, which stand out past the body's top by hundreds of metres: by the distance to that top
        // alone, a root near enough to split was passed over, and nothing of it asked ahead)
        let mut reach = vec![draw || self.slow_walk; cams.len()];
        for (k, &i) in self.roots.iter().zip(&self.root_ids) {
            let b = k.body as usize;
            if !reach[b] && self.on[b] {
                reach[b] = match known(k, i) {
                    Some(i) => {
                        let bd = &slots.slab[i as usize].bounds;
                        k.level > 0 && (bd.c - view.cam_in(k.body)).length() - bd.rad < kk * edge(world, k)
                    }
                    None => self.in_band(world, *k),
                };
            }
        }
        let mut stack: Vec<(Key, bool, u32, u32)> = (self.roots.iter().zip(&self.root_ids).enumerate())
            .filter(|(_, (k, _))| self.on[k.body as usize] && reach[k.body as usize] && walked.as_ref().is_none_or(|w| w[k.body as usize]) && self.in_band(world, **k))
            .map(|(r, (k, &i))| (*k, false, known(k, i).unwrap_or(NONE), r as u32))
            .collect();
        let (mut holes_on, mut missing_on) = (vec![0u32; self.on.len()], vec![0u32; self.on.len()]);
        let mut visits_on = vec![0u32; self.on.len()];
        let mut by_view_on = vec![false; self.on.len()];
        let (stamp, leaf_stamp) = (self.draw_no, self.walk_frame);
        let frame = self.frame;
        while let Some((k, covered, id, root)) = stack.pop() {
            self.visits += 1;
            visits_on[k.body as usize] += 1;
            let id = if id == NONE { self.slots.make(k, frame, || world.bodies[k.body as usize].bounds(k)) } else { id };
            if root != NONE {
                self.root_ids[root as usize] = id;
            }
            let slot = self.slots.at_mut(id);
            slot.last_seen = frame;
            let (bd, needs_job, pending, hurry) = (slot.bounds, slot.needs_job(), slot.state == State::Pending, slot.hurry());
            let d = ((bd.c - view.cam_in(k.body)).length() - bd.rad).max(0.0);
            if k.level > 0 && d < kk * edge(world, &k) {
                if !draw && d >= self.opts.k * edge(world, &k) && needs_job {
                    // split only because of the look-ahead margin: the real camera may still want this chunk itself
                    reqs.push((d * prio_mul + REFINE, k));
                }
                // the children in the band, and each one's slot (the slow walk looks every one up by its key)
                let mut kids = [(k, NONE); 8];
                let mut nk = 0;
                for i in 0..8 {
                    let c = k.child(i);
                    if self.in_band(world, c) {
                        let ci = if self.slow_walk { NONE } else { self.slots.kid(id, i as usize, &c) };
                        if !self.slow_walk {
                            self.slots.at_mut(id).kids[i as usize] = ci;
                        }
                        kids[nk] = (c, ci);
                        nk += 1;
                    }
                }
                let kids = &kids[..nk];
                // a child that splits too never gets a mesh of its own (only leaves do): it counts as done once its
                // own children are, so this chunk covers until then and never forever (a chunk meshed as a leaf
                // from far away would otherwise cover forever once the camera is back), and a camera that nears
                // the children before they are meshed leaves no hole (ADR 0038 B)
                // a child wholly out of view does not hold it either: it would cover the visible children that are in,
                // over their finer ground, until the hidden ones came last in the queue (bug 2026-11-12_21-00-30)
                // one look-up of each child answers both: does it draw without this chunk's cover, and is it a leaf
                // for this camera that is empty and wants no job (the air over the ground, the rock under it)
                let (mut by_view, mut all, mut empty_leaves) = (false, true, !self.slow_walk);
                if self.slow_walk && !covered {
                    // the walk before the shortcut, the test's reference
                    all = kids.iter().all(|(c, _)| {
                        self.complete(world, view, c, kk) || (draw && {
                            let h = self.hidden(view, c.body, &self.slots.get(c).map_or_else(|| world.bodies[c.body as usize].bounds(*c), |s| s.bounds));
                            by_view |= h;
                            h
                        })
                    });
                }
                let fast = !self.slow_walk;
                for (c, ci) in kids.iter().filter(|_| fast) {
                    let s = (*ci != NONE).then(|| self.slots.at(*ci));
                    empty_leaves &= s.is_some_and(|s| {
                        s.state == State::Empty
                            && !s.needs_job()
                            && !(c.level > 0 && ((s.bounds.c - view.cam_in(c.body)).length() - s.bounds.rad).max(0.0) < kk * edge(world, &c))
                    });
                    // as `all` over the children, stopping at the first that neither draws nor is out of view
                    let bounds = s.map(|s| s.bounds);
                    if all && !covered {
                        all = self.complete_at(world, view, c, *ci, kk)
                            || (draw && {
                                let h = self.hidden(view, c.body, &bounds.unwrap_or_else(|| world.bodies[c.body as usize].bounds(*c)));
                                by_view |= h;
                                h
                            });
                    }
                }
                let all = covered || all;
                // that choice depends on the look, which a frame that only culls does not check: walk again until
                // the hidden child is in, or turning round shows its hole (the review of ADR 0073)
                if by_view && all && !covered {
                    (self.look_dirty, by_view_on[k.body as usize]) = (true, true);
                }
                let mut cov = covered;
                if !all && !covered && draw && self.emit_at(view, id, None, out) {
                    cov = true;
                }
                // such children would draw and ask for nothing: marked as their visits would, not visited
                if empty_leaves {
                    let at = out.len() as u32;
                    for (_, ci) in kids {
                        let s = self.slots.at_mut(*ci);
                        s.last_seen = frame;
                        if draw && !cov {
                            (s.leaf_at, s.drawn_at) = (leaf_stamp, (stamp, at));
                        }
                    }
                    continue;
                }
                for &(c, ci) in kids {
                    stack.push((c, cov, ci, NONE));
                }
                continue;
            }
            // wanted leaf
            // (an empty one that wants no job never reads it: most of a walk's leaves at detail 8, the air and rock
            // of the far roots)
            let empty = self.slots.at(id).state == State::Empty;
            let hidden = (needs_job || (draw && !empty && (pending || !covered))) && self.hidden(view, k.body, &bd);
            // stand-in from finer chunks left over from before, as deep as a fast camera left them (ADR 0038 B)
            let stand_in = pending && !covered && k.level > 0 && self.kids_below(world, &k);
            if needs_job {
                // metres, not edges: in edges every level's leaves rank alike, so far and near work interleaved
                // at random; in metres the work radiates out from the camera, holes (nothing drawn) first. The
                // look-ahead never sees cover, so its pending chunks rank as holes: ready before the camera is there.
                let mut p = d * prio_mul;
                if hidden {
                    p *= 3.0;
                }
                // (a block changed by hand shows next: by distance alone, as a hole)
                if (!pending || covered || hidden || stand_in) && !hurry {
                    p += REFINE;
                }
                // a pending chunk is not meshed while the quad buffer is full (`dispatch` passes over it): it is not
                // handed over, thousands a frame at detail 8 in a forest. For the drawn walk that changes nothing
                // (`dispatch` runs this same frame); the look-ahead's requests are kept up to `prefetch_every`
                // frames, so when room comes its pending chunks are asked for that many frames later at most
                if !(pending && self.alloc.full) {
                    reqs.push((p, k));
                }
                st.requests += 1;
            }
            if pending {
                if draw && !hidden {
                    st.missing += 1;
                    missing_on[k.body as usize] += 1;
                    if !covered {
                        if stand_in {
                            self.emit_below(world, view, k, out);
                        } else {
                            st.holes += 1;
                            holes_on[k.body as usize] += 1;
                        }
                    }
                }
            } else if draw && !covered {
                self.emit_at(view, id, Some(hidden), out);
            }
        }
        if draw {
            for b in 0..visits_on.len().min(self.walk_cost.len()) {
                if walked.as_ref().is_none_or(|w| w[b]) {
                    (self.walk_cost[b], self.walked_at[b]) = (visits_on[b], self.draw_no);
                }
            }
            let mut cams = cams;
            // the bodies not walked keep their counts and the camera they were walked for
            if let (Some(w), Some(o)) = (&walked, &old) {
                for b in (0..w.len()).filter(|&b| !w[b]) {
                    (missing_on[b], holes_on[b], cams[b], by_view_on[b]) = (o.missing[b], o.holes[b], o.cams[b], o.by_view[b]);
                    (st.missing, st.holes) = (st.missing + o.missing[b], st.holes + o.holes[b]);
                }
            }
            // (once drawn whole a body stays ready while it streams: the holes of fast flight or a full quad
            // buffer would else flicker its point on and off)
            for (b, h) in holes_on.iter().enumerate() {
                self.ready[b] = self.on[b] && (self.ready[b] || *h == 0);
            }
            debug_assert_eq!(out.len() - first, self.drawn.len());
            let draws = out[first..].iter().copied().zip(self.drawn.drain(..)).collect();
            let reqs = reqs[req0..].to_vec();
            self.walk = Some(Walk { draws, first: first as u32, stamp, missing: missing_on, holes: holes_on, reqs, by_view: by_view_on, cams, planes: view.planes });
        }
    }

    /// A frame without a walk: the last walk's chunks culled for this view, and the touched ones it drew as
    /// leaves requested.
    fn cull(&mut self, view: &View, prio_mul: f64, out: &mut Vec<DrawChunk>, reqs: &mut Vec<(f64, Key)>, st: &mut FrameStats) {
        let w = self.walk.as_ref().unwrap();
        st.missing += w.missing.iter().sum::<u32>();
        st.holes += w.holes.iter().sum::<u32>();
        for (d, bd) in &w.draws {
            let centre = (bd.c - view.cam_in(d.key.body)).length();
            out.push(DrawChunk { hidden: self.hidden(view, d.key.body, bd), dist: (centre - bd.rad).max(0.0) as f32, centre: centre as f32, ..*d });
        }
        for k in std::mem::take(&mut self.touched) {
            let Some(s) = self.slots.get(&k) else { continue };
            if s.leaf_at == self.walk_frame && s.needs_job() {
                let d = ((s.bounds.c - view.cam_in(k.body)).length() - s.bounds.rad).max(0.0);
                let hidden = self.hidden(view, k.body, &s.bounds);
                reqs.push((d * prio_mul * if hidden { 3.0 } else { 1.0 } + if s.hurry() { 0.0 } else { REFINE }, k));
                st.requests += 1;
            }
        }
    }

    /// The drawn, visible chunks this view would split: drawn coarser than their level (ADR 0073, the check
    /// for F9 report 2026-11-12_21-00-30). Fine while chunks stream in; it must not last once the camera slows.
    pub fn too_coarse(&self, world: &World, view: &View, draws: &[DrawChunk]) -> u32 {
        draws.iter().filter(|d| !d.hidden && self.splits(world, view, &d.key, self.opts.k)).count() as u32
    }

    /// Append a ready chunk to the draw list, marked hidden if culled; true if it is ready.
    fn emit(&mut self, view: &View, k: Key, hidden: Option<bool>, out: &mut Vec<DrawChunk>) -> bool {
        self.slots.id(&k).is_some_and(|id| self.emit_at(view, id, hidden, out))
    }

    /// `emit` for the slot at `id`.
    fn emit_at(&mut self, view: &View, id: u32, hidden: Option<bool>, out: &mut Vec<DrawChunk>) -> bool {
        let s = self.slots.at_mut(id);
        let k = s.key;
        s.last_seen = self.frame;
        if hidden.is_some() {
            s.leaf_at = self.walk_frame;
        }
        s.drawn_at = (self.draw_no, out.len() as u32);
        let (bd, clim) = (s.bounds, s.clim);
        let (off, len, counts, water, cut, ray_cut, fluff, glass, still, low) = match s.state {
            State::Pending => return false,
            State::Empty => return true,
            State::Ready { off, len, counts, water, cut, ray_cut, fluff, glass, still, low } => (off, len, counts, water, cut, ray_cut, fluff, glass, still, low),
        };
        // hidden chunks are listed too: they are not drawn, but they cast shadows (ADR 0022)
        let hidden = hidden.unwrap_or_else(|| self.hidden(view, k.body, &bd));
        let centre = (bd.c - view.cam_in(k.body)).length();
        out.push(DrawChunk { key: k, off, len, counts, water, cut, ray_cut, fluff, glass, still, low, hidden, dist: (centre - bd.rad).max(0.0) as f32, centre: centre as f32, clim });
        self.drawn.push(bd);
        true
    }

    pub fn dispatch(&mut self, world: &World, reqs: &mut Vec<(f64, Key)>) {
        // no worker free: nothing goes out, whatever the order
        if self.inflight >= self.opts.max_inflight {
            self.keep_behind(reqs);
            return;
        }
        // nearest first, as a stable sort hands them out (ties in the order asked), but sorted only as far as the
        // workers take: a flight at detail 8 asks for some 20,000 a frame and sends a handful, and sorting them
        // all was most of this (`walk_cost`, ADR 0120). The nearest `FIRST` are picked out and sorted; the rest
        // only when those did not fill the workers
        const FIRST: usize = 256;
        let mut order: Vec<(f64, u32)> = reqs.iter().enumerate().map(|(i, r)| (r.0, i as u32)).collect();
        let by = |a: &(f64, u32), b: &(f64, u32)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
        let first = FIRST.min(order.len());
        if first < order.len() {
            order.select_nth_unstable_by(first, by);
        }
        let mut done = 0;
        for end in [first, order.len()] {
            if self.inflight >= self.opts.max_inflight {
                break;
            }
            order[done..end].sort_unstable_by(by);
            let part = done..end;
            done = end;
            for &(_, i) in &order[part] {
                if self.inflight >= self.opts.max_inflight {
                    break;
                }
                self.send(world, reqs[i as usize].1);
            }
        }
        self.keep_behind(reqs);
    }

    /// Empties `reqs`. While a touched region is behind, its chunks still to go out are touched again: a still camera's
    /// frames ask only the touched ones, and a mesh that lands in place calls no walk.
    fn keep_behind(&mut self, reqs: &mut Vec<(f64, Key)>) {
        if self.behind {
            let mut seen: FxMap<Key, ()> = FxMap::default();
            let left = reqs.iter().map(|r| r.1).filter(|k| self.slots.get(k).is_some_and(|s| s.state != State::Pending && s.needs_job()) && seen.insert(*k, ()).is_none());
            let left: Vec<Key> = left.collect();
            self.behind = !left.is_empty() || self.inflight > 0;
            self.touched.extend(left);
        }
        reqs.clear();
    }

    /// The chunks an edit changed since the last frame sent to the workers now, before the frame's uploads and its walk,
    /// which took up to 12 ms while the land streamed in: the click was then drawn a frame later. They may go past
    /// `max_inflight`. More than `HURRIED` of them, a flood's or a blast's, all wait for `dispatch`, nearest first.
    pub fn send_touched(&mut self, world: &World) {
        const HURRIED: usize = 32;
        // (a far copy of the place, or a chunk not made yet, waits for a walk to ask for it)
        let ready = |k: &Key| k.level == 0 && self.slots.get(k).is_some_and(|s| s.hurry() && s.needs_job() && s.state != State::Pending);
        let mut due: Vec<Key> = Vec::new();
        for k in &self.touched {
            if due.len() <= HURRIED && ready(k) && !due.contains(k) {
                due.push(*k);
            }
        }
        if due.len() <= HURRIED && self.inflight < self.opts.max_inflight + HURRIED {
            for k in due {
                self.send(world, k);
            }
        }
    }

    /// Chunk `k`'s job to the workers, if it needs one.
    fn send(&mut self, world: &World, k: Key) {
        let Some(s) = self.slots.get_mut(&k) else { return };
        // a full buffer would refuse a new mesh again: wait until something is released
        if !s.needs_job() || (self.alloc.full && s.state == State::Pending) {
            return; // requested by both traversals, or a kept look-ahead request that is done
        }
        s.inflight = true;
        let hurry = s.hurry();
        self.inflight += 1;
        let (version, epoch) = (s.want_v, s.epoch);
        // the edits are gathered on the worker from shared maps: the frame thread only looks them up (ADR 0109)
        let snap = world.far_snap(k);
        let models = !world.models.is_empty();
        // a gliding cell is air to the mesher, a loose block to its neighbours' slopes (ADR 0101)
        let mut held = Vec::new();
        if k.level == 0 {
            let c0 = k.pos * CS - 1; // padded cell (0, 0, 0)
            for b in self.gliding.iter().filter(|b| (b.body, b.face) == (k.body, k.face)) {
                let q = b.pos - c0;
                if q.cmpge(IVec3::ZERO).all() && q.cmplt(IVec3::splat(P as i32)).all() {
                    held.push(pidx(q.x as usize, q.y as usize, q.z as usize));
                }
            }
        }
        let tx = self.tx.clone();
        let bodies = world.bodies.clone();
        // generation makes no glass: a chunk without edits holds none (`mesh_cut`)
        let may_glass = !snap.is_empty();
        let greedy = self.opts.greedy;
        let cutout = match (k.level, self.opts.cutout) {
            (0, true) => crate::mesh::Cut::Full,
            (0, false) => crate::mesh::Cut::Shell,
            _ => crate::mesh::Cut::Solid,
        };
        // the sky's time the clutter was set at: both hemispheres change season at once (`sky::season_at`)
        let (still, sky_t, _, vegetation) = self.clutter.clone();
        // shortcut: every taken mark is looked through for every level-0 job; a map by chunk once a world
        // holds thousands
        let near = |b: &&Block| b.body == k.body && b.face == k.face && b.pos.x.div_euclid(CS) == k.pos.x && b.pos.y.div_euclid(CS) == k.pos.y;
        let taken: Vec<(IVec3, u32)> = if k.level == 0 { self.taken.iter().filter(|(b, _)| near(b)).map(|(b, y)| (b.pos, *y)).collect() } else { Vec::new() };
        // tiles of stored water are the water mesh's; a coarse column lies within one tile up to level 4, and past
        // that a far chunk's sea covers them and a far tile's coarse copy is drawn over it (ADR 0250)
        let wet = if 1 << k.level <= TILE { world.water.wet_tiles(k.body, k.face, k.base().x, k.base().y, k.span()) } else { Vec::new() };
        let queued = Instant::now();
        let job: Job = Box::new(move || {
            let t = Instant::now();
            let wait_us = (t - queued).as_secs_f32() * 1e6;
            let mut edits = snap.edits();
            // a cell whose block is a model is drawn by the client's models, not meshed (ADR 0047)
            if models {
                hide_models(&mut edits, &crate::blocks::BLOCKS);
            }
            edits.iter_mut().filter(|e| held.contains(&(e.0 as usize))).for_each(|e| e.1 = crate::blocks::AIR);
            let body = &bodies[k.body as usize];
            // the slopes read the padding before its skirts (ADR 0101)
            let mut gen = generate_raw(body, k, &edits);
            let raw = match &mut gen {
                Gen::Cells(c) => {
                    // (78 KB a chunk: only while the slopes are on, they alone read it)
                    let raw = crate::fall::SLOPES_AND_SLIDES.then(|| c.clone());
                    skirt(c);
                    raw
                }
                _ => None,
            };
            let mut mesh = match &gen {
                Gen::Cells(c) => {
                    let cracks = if k.level == 0 { cracks(body, k, c) } else { None };
                    Some(mesh_cracked(c, if greedy { body.lattice(k.level) as usize } else { 1 }, cutout, may_glass, cracks.as_deref(), &held, raw.as_deref())).filter(|m| !m.quads.is_empty())
                }
                _ => None,
            };
            // far colour's spike: the quads of the cells under a canopy take its leaves
            if let (Some(m), true) = (mesh.as_mut(), k.level >= crate::world::FLAT_CANOPY && crate::world::FAR_COVER.load(std::sync::atomic::Ordering::Relaxed)) {
                let t = body.tile(k.face, k.level, k.pos.x, k.pos.y);
                crate::mesh::leaves_onto(m, &t.leaf, &t.g);
            }
            if let (Gen::Cells(c), Some(m)) = (&gen, mesh.as_mut()) {
                let q = crate::clutter::quads(body, k, c, &edits, &still, sky_t, vegetation, &taken);
                m.still = q.len() as u32;
                m.low = q.iter().rev().take_while(|q| still.low(q)).count() as u32;
                m.quads.extend(q);
            }
            let mut sea = sea_quads(body, k, &wet, &gen);
            sea.extend(river_quads(body, k, &wet, &gen));
            sea.extend(cave_quads(body, k, &wet, &gen));
            sea.extend(metal_quads(body, k, &gen));
            if !sea.is_empty() {
                let m = mesh.get_or_insert_with(|| crate::mesh::Mesh { quads: Vec::new(), counts: [0; 6], cut: 0, ray_cut: 0, fluff: 0, glass: 0, still: 0, low: 0, water: 0 });
                m.water = sea.len() as u32;
                m.quads.extend(sea);
            }
            let clim = if mesh.is_some() { crate::clutter::chunk_climate(body, k) } else { 0 };
            let facing = mesh.as_ref().map(|_| Box::new(body.facing(k)));
            let _ = tx.send(JobResult { key: k, version, epoch, mesh, facing, us: t.elapsed().as_secs_f64() * 1e6, wait_us, clim });
        });
        let mut q = self.jobs.lock().unwrap();
        if hurry { q.urgent.push_back((k, job)) } else { q.rest.push_back((k, job)) }
        drop(q);
        let jobs = self.jobs.clone();
        rayon::spawn(move || {
            let job = jobs.lock().unwrap().take();
            if let Some((foot, job)) = job {
                job();
                jobs.lock().unwrap().done(foot);
            }
        });
    }

    /// Apply finished jobs within an upload budget; `upload` writes quads at an offset.
    pub fn apply(&mut self, budget_bytes: usize, st: &mut FrameStats, mut upload: impl FnMut(u32, &[[u32; 2]])) {
        let mut bytes = 0;
        while bytes < budget_bytes {
            let Ok(r) = self.rx.try_recv() else { break };
            self.inflight -= 1;
            self.jobs_done += 1;
            self.job_us_total += r.us;
            self.job_times.push((r.wait_us, r.us as f32));
            // (none, or another made since: the mesh is the dropped slot's, and the new one's own job is still out)
            let Some(s) = self.slots.get_mut(&r.key).filter(|s| s.epoch == r.epoch) else { continue };
            s.inflight = false;
            if r.version < s.shown_v {
                continue;
            }
            let new = match r.mesh {
                None => State::Empty,
                Some(m) => {
                    let n = m.quads.len() as u32;
                    let Some(off) = self.alloc.alloc(n) else {
                        self.alloc_fail += 1;
                        continue;
                    };
                    upload(off, &m.quads);
                    bytes += m.quads.len() * 8;
                    st.applied_nonempty += 1;
                    State::Ready { off, len: n, counts: m.counts, water: m.water, cut: m.cut, ray_cut: m.ray_cut, fluff: m.fluff, glass: m.glass, still: m.still, low: m.low }
                }
            };
            let s = self.slots.get_mut(&r.key).unwrap();
            s.clim = r.clim;
            s.facing = r.facing.or(s.facing.take());
            if let State::Ready { off, len, .. } = s.state {
                self.alloc.release(off, len);
                self.released.push(off);
            }
            // a remesh that stays drawn changes only its range: the last walk's list takes it in place; any other
            // change of state can change what the walk picks
            match (s.state, new, &mut self.walk) {
                (State::Ready { .. }, State::Ready { off, len, counts, water, cut, ray_cut, fluff, glass, still, low }, Some(w)) if s.drawn_at.0 == w.stamp => {
                    let d = &mut w.draws[(s.drawn_at.1 - w.first) as usize].0;
                    (d.off, d.len, d.counts, d.water, d.cut, d.ray_cut, d.fluff, d.glass, d.still, d.low) = (off, len, counts, water, cut, ray_cut, fluff, glass, still, low);
                }
                // a drawn mesh gone empty: its range is released above and may be handed on in this pass, and the walk
                // budget may keep its body's last list some frames (`walk_budget`): it draws nothing until walked
                (State::Ready { .. }, _, Some(w)) if s.drawn_at.0 == w.stamp => {
                    let d = &mut w.draws[(s.drawn_at.1 - w.first) as usize].0;
                    (d.len, d.counts, d.water, d.cut, d.ray_cut, d.fluff, d.glass, d.still, d.low) = (0, [0; 6], 0, 0, 0, 0, 0, 0, 0);
                    self.dirty_on[r.key.body as usize] = true;
                }
                // (its body walked again, alone if nothing else changed: while a break's world streams in, its home's
                // and moon's meshes landing walked all 170 bodies every few frames, bugs/2026-12-03_17-28-50)
                _ => self.dirty_on[r.key.body as usize] = true,
            }
            s.state = new;
            s.shown_v = r.version;
            // changed again while this one was out: no list holds that ask (`cull` drops what has a job out)
            if s.shown_v < s.want_v {
                self.touched.push(r.key);
            }
            st.applied += 1;
        }
    }

    /// The Detail setting: every split distance with it, so the next frame walks again though the camera stands still.
    pub fn set_detail(&mut self, k: f64) {
        if self.opts.k != k {
            self.opts.k = k;
            self.dirty = true;
        }
    }

    /// The block rows changed (`live::rev`, ADR 0134): every slot gets a new version, so it is meshed again from
    /// the new rows while the old mesh stays drawn. True when they did: the caller's own tables are due too.
    pub fn set_defs(&mut self, rev: u64) -> bool {
        if self.defs_rev == rev {
            return false;
        }
        self.defs_rev = rev;
        for (_, sl) in self.slots.iter_mut() {
            sl.want_v += 1;
        }
        self.dirty = true;
        true
    }

    /// Fancy or fast leaves (ADR 0069): every level-0 slot gets a new version, so it is meshed again the new way
    /// while the old mesh stays drawn.
    pub fn set_cutout(&mut self, on: bool) {
        if self.opts.cutout == on {
            return;
        }
        self.opts.cutout = on;
        for (k, sl) in self.slots.iter_mut() {
            if k.level == 0 {
                sl.want_v += 1;
            }
        }
        self.dirty = true;
    }

    /// The clutter's models, the sky's time and the Vegetation setting's density (ADR 0082, 0091): level 0 is meshed again
    /// when the models are new, the year turns into another part (an eighth, ADR 0091) or begins again, or the density changes.
    /// shortcut: every level-0 chunk, though only those with seasonal rows change; by row when it shows in p99.
    pub fn set_clutter(&mut self, still: &Arc<Still>, t: f64, year: f64, vegetation: f32) {
        let quarter = crate::clutter::stamp(t, year);
        let c = &self.clutter;
        if Arc::ptr_eq(&c.0, still) && c.2 == quarter && c.3 == vegetation {
            return;
        }
        self.clutter = (still.clone(), t, quarter, vegetation);
        for (k, sl) in self.slots.iter_mut() {
            if k.level == 0 {
                sl.want_v += 1;
            }
        }
        self.dirty = true;
    }

    /// A pick-up in cell `b` was taken in `year` (ADR 0082): the chunks that show it are meshed again.
    pub fn take(&mut self, world: &World, b: Block, year: u32) {
        self.taken.insert(b, year);
        self.touch_block(world, Block { pos: b.pos - IVec3::Z, ..b });
    }

    /// An edit changed a block: every chunk that samples it, in its cells or its padding, gets a new version.
    pub fn touch_block(&mut self, world: &World, b: Block) {
        // the edited chunk and those over it walked from now on (a stale one only keeps the walk generous)
        let mut k = Key { body: b.body, face: b.face, level: 0, pos: b.pos.div_euclid(IVec3::splat(CS)) };
        while self.edited.insert(k) && k.level < world.bodies[k.body as usize].root_level {
            k = Key { level: k.level + 1, pos: k.pos.div_euclid(IVec3::splat(2)), ..k };
        }
        // coarse chunks only where a far cell changed (ADR 0109)
        for k in sampling(world, b, world.far_levels(b)) {
            if let Some(sl) = self.slots.get_mut(&k) {
                sl.want_v += 1;
                sl.urgent = sl.want_v;
                if sl.inflight {
                    self.jobs.lock().unwrap().hurry(k);
                }
                self.touched.push(k);
            }
        }
    }

    /// A scar reshaped body `body`'s land within `reach_m` of unit direction `dir` (ADR 0351): every chunk there, at
    /// every level, gets a new version.
    pub fn touch_region(&mut self, world: &World, body: u16, dir: DVec3, reach_m: f64) {
        self.touch_ring(world, body, dir, 0.0, reach_m);
    }
    /// `touch_region` from `from_m` on only: the ring a front ran over.
    pub fn touch_ring(&mut self, world: &World, body: u16, dir: DVec3, from_m: f64, reach_m: f64) {
        let b = &world.bodies[body as usize];
        let near = |bd: &Bounds| {
            let far = (bd.c - b.centre).normalize_or(dir).dot(dir).clamp(-1.0, 1.0).acos() * b.radius;
            far < reach_m + bd.rad && far > from_m - bd.rad
        };
        let keys: Vec<Key> = self.slots.iter_mut().filter(|(k, sl)| k.body == body && near(&sl.bounds)).map(|(k, _)| k).collect();
        self.behind = true;
        for k in keys {
            if let Some(sl) = self.slots.get_mut(&k) {
                // (not urgent: a scar's region is thousands of chunks)
                sl.want_v += 1;
                self.touched.push(k);
            }
        }
    }

    /// Cell `cell` taken out of body `body` (ADR 0340 4b): every chunk it reaches meshed again, and one wholly in it
    /// emptied at once, no job asked (a break's cap is thousands of chunks, which took half a minute to mesh away).
    pub fn cut_out(&mut self, world: &World, body: u16, cell: &crate::world::Cell) {
        let b = &world.bodies[body as usize];
        let p = cell.planes[0];
        self.touch_region(world, body, -p.n, (-p.d / b.radius).clamp(-1.0, 1.0).acos() * b.radius + 64.0);
        let n = self.roots.len();
        core_roots(world, body as usize, floor_lo(cell), &mut self.roots);
        self.root_ids.resize(self.root_ids.len() + self.roots.len() - n, NONE);
        // (`Cell::inside`'s rule for a ball: its warp moves no point farther than noise_amp * sqrt 3)
        let gone = |bd: &Bounds| cell.margin(bd.c - b.centre) < -bd.rad - cell.noise_amp * 3f64.sqrt();
        let (alloc, released) = (&mut self.alloc, &mut self.released);
        for (k, sl) in self.slots.iter_mut() {
            if k.body != body || !gone(&sl.bounds) {
                continue;
            }
            // (a build in the cap stays, its edits with it: its chunk is meshed again, not emptied)
            if self.edited.contains(&k) {
                sl.want_v += 1;
                continue;
            }
            if let State::Ready { off, len, .. } = sl.state {
                alloc.release(off, len);
                released.push(off);
            }
            // (a job in flight lands older than this and is dropped, `apply`; the touch above may miss a slot over a
            // small cap's rim, so the version moves here too)
            sl.state = State::Empty;
            sl.want_v += 1;
            sl.shown_v = sl.want_v;
        }
        self.dirty = true;
    }

    /// Tile `t` became wet or dry: the chunks that draw its generated water (levels up to 4) are meshed again.
    pub fn touch_tile(&mut self, world: &World, t: Col) {
        for k in crate::world::water_keys(&world.bodies[t.body() as usize], t) {
            if let Some(sl) = self.slots.get_mut(&k) {
                sl.want_v += 1;
                self.touched.push(k);
            }
        }
    }

    /// True when every full-detail chunk that samples block `b` draws its latest version: an edit there is
    /// on screen (the feel report's click-to-change, fundamentals section 1).
    pub fn shows(&self, world: &World, b: Block) -> bool {
        sampling(world, b, 1).iter().all(|k| self.slots.get(k).is_none_or(|s| s.shown_v >= s.want_v))
    }

    pub fn evict(&mut self, age: u64) {
        // a slot is seen by walks: frames that only cull see none (ADR 0025, F)
        let f = self.walk_frame;
        let (alloc, released, dirty_on) = (&mut self.alloc, &mut self.released, &mut self.dirty_on);
        self.slots.retain(|s| {
            let keep = s.inflight || f.saturating_sub(s.last_seen) < age;
            if !keep {
                if let State::Ready { off, len, .. } = s.state {
                    alloc.release(off, len);
                    released.push(off);
                }
                // only its body is walked again (a full walk of all after every eviction was 50 ms every 30 frames
                // among a break's pieces, bugs/2026-12-04_18-48-59)
                if let Some(d) = dirty_on.get_mut(s.key.body as usize) {
                    *d = true;
                }
            }
            keep
        });
    }

    pub fn idle(&self) -> bool {
        self.inflight == 0
    }
    /// Which ways drawn chunk `k`'s faces look (`Body::facing`), worked out by the job that made its mesh.
    pub fn facing(&self, k: &Key) -> Option<Facing> {
        self.slots.get(k).and_then(|s| s.facing.as_deref().copied())
    }
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }
    /// The slots of body b (step 6b's test: none for a body that does not stream).
    pub fn slots_of(&self, b: usize) -> usize {
        self.slots.index.keys().filter(|k| k.body as usize == b).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A worker takes an edit's job before the ones sent ahead of it, also one sent before the edit, and the rest in
    /// the order sent.
    #[test]
    fn a_worker_takes_an_edits_job_first() {
        let ran = Arc::new(Mutex::new(Vec::new()));
        let job = |n: u32| -> Job {
            let ran = ran.clone();
            Box::new(move || ran.lock().unwrap().push(n))
        };
        let key = |x: i32| Key { body: 0, face: 0, level: 0, pos: IVec3::new(x, 0, 0) };
        let mut q = Jobs::default();
        for n in 1..=4 {
            q.rest.push_back((key(n as i32), job(n)));
        }
        q.urgent.push_back((key(5), job(5)));
        // an edit in chunk 3, whose job was sent before it and waits
        q.hurry(key(3));
        while let Some((f, j)) = q.take() {
            j();
            q.done(f);
        }
        assert_eq!(*ran.lock().unwrap(), [5, 3, 1, 2, 4]);
    }

    /// Workers that start together take chunks of different footprints while there are any, so none builds the height
    /// tile another is on; an edit's job goes first whatever runs, and with one footprint left they share it.
    #[test]
    fn workers_keep_off_a_footprint_another_is_on() {
        let key = |x: i32, z: i32| Key { body: 0, face: 0, level: 2, pos: IVec3::new(x, 0, z) };
        let mut q = Jobs::default();
        // two columns of three chunks, sent column by column
        for (x, z) in [(1, 0), (1, 1), (1, 2), (2, 0), (2, 1), (2, 2)] {
            q.rest.push_back((key(x, z), Box::new(|| ())));
        }
        let take = |q: &mut Jobs| q.take().map(|(f, _)| f.3);
        assert_eq!([take(&mut q), take(&mut q)], [Some(1), Some(2)], "two workers, two columns");
        assert_eq!(take(&mut q), Some(1), "a third has no column of its own: the first in line");
        q.done((0, 0, 2, 2, 0));
        assert_eq!(take(&mut q), Some(2), "the column let go");
        q.urgent.push_back((key(1, 9), Box::new(|| ())));
        assert_eq!(take(&mut q), Some(1), "an edit's, though others are on its column");
        assert_eq!([take(&mut q), take(&mut q), take(&mut q)], [Some(1), Some(2), None]);
    }

    #[test]
    fn a_model_block_is_not_meshed() {
        let reg = crate::blocks::Registry::parse("[[block]]\nid = 0\nname = \"air\"\nsolid = false\n[[block]]\nid = 1\nname = \"rock\"\nhardness = 1\n[[block]]\nid = 2\nname = \"furnace\"\nhardness = 3\nmodel = \"furnace\"\n").unwrap();
        let mut e = vec![(5, 1), (6, 2)];
        hide_models(&mut e, &reg);
        assert_eq!(e, vec![(5, 1), (6, 0)]);
    }

    /// ADR 0094: a row of exposed granite along j gets its joints (on the i faces' u edges) and no bedding; a row of
    /// limestone gets bedding lines on its open sides and no joints.
    #[test]
    fn exposed_rock_gets_its_joints_and_bedding_lines() {
        use crate::crack::{MJ, PJ};
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let k = Key { body: 0, face: 2, level: 0, pos: IVec3::new(5, 9, 2) };
        let row = |m: u16| {
            let mut c = Box::new([0u16; P * P * P]);
            for y in 1..P - 1 {
                c[pidx(5, y, 5)] = m;
            }
            let k = cracks(&w.bodies[0], k, &c);
            let mesh = crate::mesh::mesh_cracked(&c, 8, crate::mesh::Cut::Solid, false, k.as_deref(), &[], None);
            (k, mesh.quads.iter().filter(|q| q[0] >> 28 & 7 < 2 && q[1] >> 20 & 15 != 0).count())
        };
        let (g, sides) = row(crate::blocks::BLOCKS.id("granite"));
        let g = g.expect("granite on show");
        assert!(sides >= 2, "{sides} i faces carry a joint edge");
        let joints = (1..P - 1).filter(|&y| g[pidx(5, y, 5)][0] & (PJ | MJ) != 0).count();
        assert!(joints >= 2, "{joints} joint sides along {} columns", P - 2);
        assert!((1..P - 1).all(|y| g[pidx(5, y, 5)][1..] == [0; 4]), "granite has no bedding");
        let _ = row(crate::blocks::BLOCKS.id("limestone"));
    }

    /// ADR 0109's benchmark: what the frame thread pays for far builds in a world of about 200k edits in one
    /// place (a quarry of digs and rubble, buildings, lamp posts). `cargo test -p engine --profile play --lib
    /// far_edit_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn far_edit_cost() {
        use crate::blocks::{AIR, BLOCKS};
        use std::time::Instant;
        let mut w = World::with_grid(6144, 1664, 1337, None, None, 0.0, 0);
        w.open_far();
        let top = w.air_over_ground(0, w.bodies[0].spawn);
        let (granite, rubble, lamp) = (BLOCKS.id("granite"), BLOCKS.id("gravel"), BLOCKS.id("lamp"));
        let at = |d: IVec3| Block { pos: top.pos + d, ..top };
        let t = Instant::now();
        let mut n = 0;
        for x in -80..80i32 {
            for y in -80..80i32 {
                for z in -8..4i32 {
                    let h = (x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ z.wrapping_mul(83492791)) as u32 % 100;
                    let m = match () {
                        _ if x % 16 == 0 && y % 16 == 0 => lamp,
                        _ if z < 0 => if h < 70 { AIR } else { rubble },
                        _ if h < 30 => granite,
                        _ => continue,
                    };
                    w.set_block(at(IVec3::new(x, y, z)), m);
                    n += 1;
                }
            }
        }
        let load_ms = t.elapsed().as_secs_f64() * 1e3;
        let mut out = format!("{n} edits set in {load_ms:.0} ms");
        for level in [0u8, 4, 6] {
            let k = Key { body: 0, face: top.face, level, pos: top.pos.div_euclid(IVec3::splat(1 << level)).div_euclid(IVec3::splat(CS)) };
            let t = Instant::now();
            let mut len = 0;
            for _ in 0..20 {
                len = w.edits_for(k).len();
            }
            out += &format!("; edits_for level {level}: {:.0} us ({len} cells)", t.elapsed().as_secs_f64() * 1e6 / 20.0);
        }
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 1 << 16 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        rayon::scope(|_| {}); // the worker pool starts on its first use: not a cost of the first edit
        let make =|s: &mut Streamer, w: &World, b: Block| {
            for k in sampling(w, b, !0) {
                s.slots.make(k, 0, || w.bodies[0].bounds(k));
            }
        };
        // one edit: the server's delta applied, its chunks touched and meshed again
        let b = at(IVec3::new(3, 5, 1));
        make(&mut s, &w, b);
        let t = Instant::now();
        w.set_block(b, granite);
        let t1 = Instant::now();
        s.touch_block(&w, b);
        let t2 = Instant::now();
        let touched = s.touched.len();
        let mut reqs: Vec<(f64, Key)> = s.touched.iter().map(|k| (0.0, *k)).collect();
        s.dispatch(&w, &mut reqs);
        let us = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1e6;
        out += &format!("; one edit: set {:.0} us, touch {:.0} us, dispatch {:.0} us for {touched} chunks", us(t, t1), us(t1, t2), us(t2, Instant::now()));
        while !s.idle() {
            std::thread::sleep(std::time::Duration::from_millis(1));
            s.apply(usize::MAX, &mut FrameStats::default(), |_, _| {});
        }
        // a brush or a server batch of 20k cells: set and touched per cell, then one dispatch
        let cells: Vec<Block> = (0..20_000).map(|i| at(IVec3::new(i % 141 - 70, i / 141 - 70, 6))).collect();
        cells.iter().for_each(|&b| make(&mut s, &w, b));
        s.touched.clear();
        let t = Instant::now();
        for &b in &cells {
            w.set_block(b, granite);
        }
        let set_us = t.elapsed().as_secs_f64() * 1e6;
        let t = Instant::now();
        for &b in &cells {
            s.touch_block(&w, b);
        }
        let touch_us = t.elapsed().as_secs_f64() * 1e6;
        let mut reqs: Vec<(f64, Key)> = s.touched.iter().map(|k| (0.0, *k)).collect();
        reqs.sort_by_key(|r| (r.1.level, r.1.pos.x, r.1.pos.y, r.1.pos.z));
        reqs.dedup_by_key(|r| r.1);
        let t = Instant::now();
        let jobs = reqs.len();
        s.dispatch(&w, &mut reqs);
        out += &format!("; 20k-cell batch: set {:.1} ms, touched {:.1} ms, dispatch {:.1} ms for {jobs} chunks", set_us / 1e3, touch_us / 1e3, t.elapsed().as_secs_f64() * 1e3);
        while !s.idle() {
            std::thread::sleep(std::time::Duration::from_millis(1));
            s.apply(usize::MAX, &mut FrameStats::default(), |_, _| {});
        }
        eprintln!("[far_edit_cost] {out}");
    }

    /// ADR 0109: an edit meshes a coarse chunk again only where a far cell's pick changed: a dig off the middle
    /// of a cell that counts nothing bumps no coarse slot; the block that completes a line of s in a level 2
    /// cell bumps that level's chunk.
    #[test]
    fn an_edit_bumps_only_the_coarse_slots_whose_cells_changed() {
        let lamp = crate::blocks::BLOCKS.id("lamp");
        let mut w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        w.open_far();
        let top = w.air_over_ground(0, w.bodies[0].spawn);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 20, opts);
        // a cell of every level over the spot, its slots loaded
        let base = (top.pos - IVec3::new(0, 0, 3)).div_euclid(IVec3::splat(16)) * 16;
        let at = |d: IVec3| Block { pos: base + d, ..top };
        for k in sampling(&w, at(IVec3::ZERO), !0) {
            s.slots.make(k, 0, || w.bodies[0].bounds(k));
        }
        let edit = |w: &mut World, s: &mut Streamer, b: Block, m: u16| {
            s.touched.clear();
            w.set_block(b, m);
            s.touch_block(w, b);
            let mut l: Vec<u8> = s.touched.iter().map(|k| k.level).collect();
            l.dedup();
            l
        };
        assert_eq!(edit(&mut w, &mut s, at(IVec3::new(0, 1, 0)), crate::blocks::AIR), vec![0], "a dig off every middle");
        for z in 0..3 {
            edit(&mut w, &mut s, at(IVec3::new(1, 0, z)), lamp);
        }
        assert!(edit(&mut w, &mut s, at(IVec3::new(1, 0, 3)), lamp).contains(&2), "the fourth lamp of a level 2 cell");
    }

    /// ADR 0109: every chunk whose edits change after an edit is meshed again: at levels 0 to 4, a block that
    /// turns a corner cell of a chunk (the cell already holding s - 1 placed blocks) changes the edits of that
    /// chunk and the seven around the corner, and `sampling` names them all.
    #[test]
    fn every_chunk_an_edit_changes_is_sampled() {
        let lamp = crate::blocks::BLOCKS.id("lamp");
        let mut w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        // (level 4's corner cell is layer 0: open it as over a metal sea, or the closed floor takes no edit)
        w.body_mut(0).core = Some(0.0);
        w.open_far();
        let top = w.air_over_ground(0, w.bodies[0].spawn);
        for level in 0..=4u8 {
            let s = 1i32 << level;
            let k0 = Key { body: 0, face: top.face, level, pos: top.pos.div_euclid(IVec3::splat(s * CS)) };
            for corner in [IVec3::ZERO, IVec3::splat(CS - 1)] {
                let cell = k0.pos * CS + corner;
                let around: Vec<Key> = (0..27).map(|i| Key { pos: k0.pos + IVec3::new(i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1), ..k0 }).collect();
                let sorted = |w: &World, k: Key| {
                    let mut e = w.edits_for(k);
                    e.sort_unstable();
                    e
                };
                // s - 1 blocks up the cell's corner column, then the s-th
                for z in 0..s - 1 {
                    w.set_block(Block { body: 0, face: top.face, pos: cell * s + IVec3::new(0, 0, z) }, lamp);
                }
                let before: Vec<_> = around.iter().map(|&k| sorted(&w, k)).collect();
                let b = Block { body: 0, face: top.face, pos: cell * s + IVec3::new(0, 0, s - 1) };
                w.set_block(b, lamp);
                let keys = sampling(&w, b, !0);
                let mut changed = 0;
                for (k, e) in around.iter().zip(&before) {
                    if sorted(&w, *k) != *e {
                        changed += 1;
                        assert!(keys.contains(k), "level {level}: {k:?} changed but is not sampled");
                    }
                }
                assert_eq!(changed, 8, "level {level} corner {corner}: the cell's chunk and the seven around it");
            }
        }
    }

    /// Any block, not only a cell's middle, is sampled by the coarse chunk that holds it (ADR 0109): an edit
    /// off the middle can change a far cell, so that chunk is meshed again.
    #[test]
    fn a_block_off_the_middle_is_sampled_at_every_level() {
        let w = World::with_grid(256, 32, 1337, None, None, 0.0, 0);
        let b = Block { body: 0, face: 0, pos: IVec3::new(100, 98, 3000) };
        let keys = sampling(&w, b, !0);
        for l in 0..=w.bodies[0].root_level {
            let own = Key { body: 0, face: 0, level: l, pos: b.pos.div_euclid(IVec3::splat(1 << l)).div_euclid(IVec3::splat(CS)) };
            assert!(keys.contains(&own), "level {l}");
        }
    }

    /// A block in a chunk's corner cell is in the padding of all seven chunks around that corner: the
    /// diagonal ones read it for their corner shading.
    #[test]
    fn a_corner_block_is_sampled_by_the_diagonal_chunks() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let b = Block { body: 0, face: 2, pos: IVec3::new(5 * CS, 9 * CS, 2 * CS) };
        let keys = sampling(&w, b, 1);
        for (x, y, z) in (4..=5).flat_map(|x| (8..=9).flat_map(move |y| (1..=2).map(move |z| (x, y, z)))) {
            let k = Key { body: 0, face: 2, level: 0, pos: IVec3::new(x, y, z) };
            assert!(keys.contains(&k), "{k:?} not among {keys:?}");
        }
        assert_eq!(keys.len(), 8, "{keys:?}");
    }
    /// The parallel tests share the world's raised-ceiling counter (`CEILING_RAISED`): a walk that must be partial
    /// sets it as seen, so a tile another test builds does not turn it into a full walk (the flake in
    /// `a_coarse_chunk_does_not_cover_once_its_visible_children_are_in`).
    fn no_raise(s: &mut Streamer) {
        s.raised_seen = crate::world::CEILING_RAISED.load(std::sync::atomic::Ordering::Relaxed);
    }
    /// The longest a test waits for the workers' meshes.
    const SETTLE_MAX: std::time::Duration = std::time::Duration::from_secs(120);
    /// Selects, meshes and applies until nothing is missing or asked for; the chunks it draws.
    fn settle(s: &mut Streamer, w: &World, cam: DVec3) -> Vec<DrawChunk> {
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], w);
        // (a deadline, not a count of frames: beside the parallel tests the workers starve, the frames do not)
        let t0 = std::time::Instant::now();
        loop {
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            s.apply(usize::MAX, &mut st, |_, _| {});
            s.frame += 1;
            s.select(w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            s.dispatch(w, &mut reqs);
            if s.frame % 30 == 0 {
                s.evict(120); // as the client does
            }
            if st.missing == 0 && st.requests == 0 && s.idle() && s.frame % 200 == 0 {
                return out;
            }
            assert!(t0.elapsed() < SETTLE_MAX, "never settled: {} missing, {} asked, {} in flight", st.missing, st.requests, s.inflight);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Land changed over a whole region under a still camera: every chunk drawn is meshed again, however few the workers
    /// take at once (the melting world's rings stayed green: an ask past `max_inflight` was forgotten, 2026-12-09).
    #[test]
    fn a_region_touched_is_all_meshed_again_under_a_still_camera() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 8 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let cam = w.bodies[0].spawn_point() + w.bodies[0].spawn * 20.0;
        settle(&mut s, &w, cam);
        s.touch_region(&w, 0, w.bodies[0].spawn, w.bodies[0].radius * 4.0);
        let out = settle(&mut s, &w, cam);
        let stale = out.iter().filter(|d| d.key.body == 0 && s.slots.get(&d.key).is_some_and(|sl| sl.shown_v < sl.want_v)).count();
        assert_eq!(stale, 0, "of {} drawn", out.len());
    }

    /// A body added at runtime (ADR 0357) streams as any other: a camera over its ground draws its chunks, and the
    /// streamer's lists hold it.
    #[test]
    fn a_fragment_added_streams_in() {
        let mut w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let b = w.add_fragment(crate::bodies::Fragment { name: "Terra fragment 1".into(), from: 0, size: 8.0, orbit: (3.0, 0.0), cut: None }).unwrap();
        s.add_body(&w, b);
        let f = &w.bodies[b];
        let cam = f.centre + DVec3::Z * (f.radius + 40.0);
        assert_eq!(w.frame_at(cam), b);
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        assert!(s.seen(&w, &view, 1000.0).is_empty(), "its ground is in: generated from the seed");
        let out = settle(&mut s, &w, cam);
        assert!(out.iter().any(|d| d.key.body as usize == b && d.len > 0), "the fragment's chunks are drawn");
        assert!(s.ready(b));
    }

    /// A break's pieces (ADR 0362) come into the world together, then into the streamer one by one: each streams, a
    /// camera over a piece draws its chunks (the client crashed taking them in: "the last body").
    #[test]
    fn a_breaks_pieces_stream_in() {
        let mut w = World::with_grid(768, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let p = w.plan_break(0, DVec3::Y * w.bodies[0].radius, &crate::impact::destroyer(w.bodies[0].radius), DVec3::NEG_Y, 5, 3).unwrap();
        let added = w.shatter(&p).unwrap();
        for b in added.clone() {
            s.add_body(&w, b);
        }
        let b = added.start;
        let f = &w.bodies[b];
        let d = DVec3::Z;
        let cam = f.centre + d * (f.height(d) + 20.0);
        assert_eq!(w.frame_at(cam), b);
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        assert!(s.seen(&w, &view, 1000.0).is_empty());
        let out = settle(&mut s, &w, cam);
        assert!(out.iter().any(|d| d.key.body as usize == b && d.len > 0), "the piece's chunks are drawn");
    }

    /// The home's hole after a break (ADR 0340 4b) is drawn from far by a streamer that had settled over it
    /// before, as the client cuts the cap out (`cut_out`): the same chunks a fresh streamer draws.
    #[test]
    fn a_breaks_hole_is_drawn_by_a_streamer_that_saw_the_ground_before() {
        let mut w = World::with_grid(768, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let r = w.bodies[0].radius;
        let cam = w.bodies[0].centre + DVec3::new(0.3, 1.0, 0.2).normalize() * (r * 4.0);
        let mut old = Streamer::new(&w, 1 << 22, opts);
        old.seen(&w, &View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w), 1e-3);
        settle(&mut old, &w, cam);
        let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 3).unwrap();
        let added = w.shatter(&p).unwrap();
        for b in added.clone() {
            old.add_body(&w, b);
        }
        old.cut_out(&w, 0, &p.cap);
        // the next frame, before any job lands, draws nothing wholly in the cap: the hole shows at once
        let inside = |s: &Streamer, k: &Key| s.slots.get(k).is_some_and(|sl| p.cap.margin(sl.bounds.c - w.bodies[0].centre) < -sl.bounds.rad - p.cap.noise_amp * 3f64.sqrt());
        let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
        old.frame += 1;
        old.select(&w, &View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w), true, 1.0, &mut out, &mut reqs, &mut st);
        let held = out.iter().filter(|d| d.key.body == 0 && d.len > 0 && inside(&old, &d.key)).count();
        assert_eq!(held, 0, "{held} of {} chunks drawn wholly in the cap", out.len());
        old.dispatch(&w, &mut reqs);
        // the pieces fly every frame as in the game: the walks are the pieces' alone (ADR 0362)
        for _ in 0..600 {
            w.time += 1.0 / 60.0;
            w.free_to(w.time);
            let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            old.apply(usize::MAX, &mut st, |_, _| {});
            old.frame += 1;
            old.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            old.dispatch(&w, &mut reqs);
            if old.frame % 30 == 0 {
                old.evict(120);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let mut fresh = Streamer::new(&w, 1 << 22, opts);
        let home = |s: &mut Streamer| {
            s.seen(&w, &View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w), 1e-3);
            let mut v: Vec<(Key, u32)> = settle(s, &w, cam).into_iter().filter(|d| d.key.body == 0).map(|d| (d.key, d.len)).collect();
            v.sort_by_key(|(k, n)| (k.face, k.level, k.pos.x, k.pos.y, k.pos.z, *n));
            v
        };
        let (a, b) = (home(&mut old), home(&mut fresh));
        let only_old: Vec<_> = a.iter().filter(|x| !b.contains(x)).collect();
        let only_fresh: Vec<_> = b.iter().filter(|x| !a.contains(x)).collect();
        assert!(only_old.is_empty() && only_fresh.is_empty(), "{} drawn, {} only by the old streamer {:?}, {} only by a fresh one {:?}", a.len(), only_old.len(), &only_old[..only_old.len().min(5)], only_fresh.len(), &only_fresh[..only_fresh.len().min(5)]);
    }

    /// A build inside the cap a break removes is not cut out with the ground: the server keeps an edit there, so its
    /// chunk is meshed again over the hole instead of being emptied.
    #[test]
    fn a_build_in_a_breaks_cap_is_not_cut_out() {
        let mut w = World::new(768, 256, 7);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let r = w.bodies[0].radius;
        let cam = w.bodies[0].centre + DVec3::new(0.3, 1.0, 0.2).normalize() * (r * 4.0);
        let mut old = Streamer::new(&w, 1 << 22, opts);
        old.seen(&w, &View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w), 1e-3);
        settle(&mut old, &w, cam);
        // a stone two metres over the ground where the break will come
        let d = DVec3::Y;
        let b = w.block_at(w.bodies[0].centre + d * (w.bodies[0].height(d) + 2.0));
        w.set_block(b, crate::blocks::BLOCKS.id("stone"));
        old.touch_block(&w, b);
        let p = w.plan_break(0, d * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 3).unwrap();
        let added = w.shatter(&p).unwrap();
        for bi in added {
            old.add_body(&w, bi);
        }
        old.cut_out(&w, 0, &p.cap);
        let c = w.block_centre(b);
        let edited = &old.edited;
        let (k, sl) = old.slots.iter().find(|(k, sl)| k.body == 0 && edited.contains(k) && (sl.bounds.c - c).length() < sl.bounds.rad).expect("the build's chunk was streamed");
        assert!(!matches!(sl.state, State::Empty), "the build's chunk was cut out ({k:?})");
        assert!(sl.want_v > sl.shown_v, "the build's chunk is meshed again over the hole");
    }

    /// A mesh on its way to a slot dropped since is not the new slot's of that chunk (a body turned off and on): both
    /// count their versions from 0, so it would show ground from before the edits made between.
    #[test]
    fn a_mesh_for_a_dropped_slot_is_not_the_new_one_s() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 8 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let view = View::new(w.bodies[0].spawn_point() + w.bodies[0].spawn * 1.7, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
        s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
        s.dispatch(&w, &mut reqs);
        let sent: Vec<Key> = s.slots.iter().filter(|(_, sl)| sl.inflight).map(|(k, _)| *k).collect();
        assert!(!sent.is_empty());
        s.slots.retain(|_| false);
        for k in &sent {
            // the new slot's own job is out too
            let i = s.slots.make(*k, 1, || w.bodies[k.body as usize].bounds(*k));
            s.slots.at_mut(i).inflight = true;
        }
        let t0 = std::time::Instant::now();
        while s.inflight > 0 {
            s.apply(usize::MAX, &mut st, |_, _| {});
            assert!(t0.elapsed() < SETTLE_MAX, "{} in flight", s.inflight);
            std::thread::yield_now();
        }
        for k in &sent {
            let sl = s.slots.get(k).unwrap();
            assert!(sl.state == State::Pending && sl.inflight, "{k:?} took the dropped slot's mesh");
        }
    }

    /// A new Detail setting walks again with the camera still: a frame that only culls keeps the old detail.
    #[test]
    fn a_new_detail_walks_again_with_the_camera_still() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let cam = w.bodies[0].spawn_point() + w.bodies[0].spawn * 1.7;
        settle(&mut s, &w, cam);
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let walks = s.walks;
        s.set_detail(6.0);
        let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
        s.frame += 1;
        s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
        assert_eq!(s.walks, walks + 1);
        assert!(st.requests > 0, "finer chunks asked for");
    }

    /// A break's hole reaching under layer 0 has its floor drawn there too, in the core (no layer under 0 was ever
    /// streamed: one saw the stars through the planet): over the hole, every floor cell under layer 0 is in a drawn
    /// chunk that is not hidden, whether the streamer saw the break come (`cut_out`) or began after it.
    #[test]
    fn a_breaks_floor_in_the_core_is_drawn() {
        floor_drawn(World::with_grid(768, 256, 7, None, None, 0.0, 0));
    }

    /// `a_breaks_floor_in_the_core_is_drawn` on the baked 4 km Terra (the bake cached in saves/bakes; `--ignored`).
    #[test]
    #[ignore]
    fn a_breaks_floor_in_the_core_is_drawn_baked() {
        floor_drawn(World::with_grid(6144, crate::bodies::moon_columns(6144), 1337, Some(crate::bake::get(1337, 6144)), None, 0.0, 0));
    }

    fn floor_drawn(mut w: World) {
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let r = w.bodies[0].radius;
        let mut old = Streamer::new(&w, 1 << 22, opts);
        let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 3).unwrap();
        let added = w.shatter(&p).unwrap();
        for bi in added {
            old.add_body(&w, bi);
        }
        old.cut_out(&w, 0, &p.cap);
        let b = &w.bodies[0];
        let (a, d) = (-p.cap.planes[0].n, -p.cap.planes[0].d);
        assert!(d < b.r0, "the destroyer's cap reaches under layer 0: its floor {d:.0} m from the centre, layer 0 at {:.0} m", b.r0);
        let cam = b.centre + a * (3.0 * r);
        // points of the cut plane under layer 0 (its own ground there: no other cell over it), as directions
        let side = a.any_orthonormal_vector();
        let floor: Vec<DVec3> = (1..40)
            .flat_map(|k| (0..12).map(move |m| (k, m)))
            .map(|(k, m)| a * d + DQuat::from_axis_angle(a, m as f64 * std::f64::consts::TAU / 12.0) * side * (r * k as f64 / 40.0))
            .filter(|&q| (0.1 * r..b.r0).contains(&q.length()) && b.in_removed(q + a * 8.0) && !b.in_removed(q - a * 8.0))
            .collect();
        assert!(floor.len() > 50, "{} floor points under layer 0", floor.len());
        eprintln!("the floor {d:.0} m from the centre, layer 0 at {:.0} m, {} points", b.r0, floor.len());
        for (name, s) in [("cut out", &mut old), ("fresh", &mut Streamer::new(&w, 1 << 22, opts))] {
            s.seen(&w, &View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w), 1e-3);
            let out = settle(s, &w, cam);
            let holds = |f: u8, c: IVec3| out.iter().any(|q| q.key.body == 0 && q.key.face == f && q.len > 0 && !q.hidden && (c - q.key.base()).cmpge(IVec3::ZERO).all() && (c - q.key.base()).cmplt(IVec3::splat(q.key.span())).all());
            // the cell just under the face or just over it (the warp moves the face up to 7 m)
            let open: Vec<DVec3> = floor
                .iter()
                .copied()
                .filter(|&q| {
                    !(-8..=8).any(|o| {
                        let x = q + a * o as f64;
                        let (f, i, j) = b.locate(x.normalize());
                        holds(f as u8, IVec3::new(i.floor() as i32, j.floor() as i32, b.layer_of(x.length()).floor() as i32))
                    })
                })
                .collect();
            assert!(open.is_empty(), "{name}: {} of {} floor cells under layer 0 in no drawn chunk, as {:?}", open.len(), floor.len(), open.first());
        }
    }

    /// A floor through the centre is drawn close to it (`floor_lo`: its plane's distance, here half a metre, or
    /// `MIN_CORE`): seen from inside the hole, every point of the plane from 1 m out to a twentieth of the radius lies
    /// in a drawn chunk (there the core's walk stopped before).
    #[test]
    fn a_floor_through_the_centre_is_drawn_near_it() {
        let mut w = World::with_grid(768, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let r = w.bodies[0].radius;
        // the cap over the plane 0.001 R under the centre
        w.remove_cell(0, crate::world::Cell { planes: vec![crate::world::Plane { n: DVec3::NEG_Y, d: 0.001 * r }], noise_seed: 1, noise_amp: 0.0 });
        let b = &w.bodies[0];
        let cam = b.centre + DVec3::new(0.01, 0.3, 0.02) * r;
        let mut s = Streamer::new(&w, 1 << 22, opts);
        s.seen(&w, &View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w), 1e-3);
        let out = settle(&mut s, &w, cam);
        let holds = |f: u8, c: IVec3| out.iter().any(|q| q.key.body == 0 && q.key.face == f && q.len > 0 && !q.hidden && (c - q.key.base()).cmpge(IVec3::ZERO).all() && (c - q.key.base()).cmplt(IVec3::splat(q.key.span())).all());
        let (mut n, mut open) = (0, Vec::new());
        for k in 0..24 {
            let rho = 1.0 * (0.05 * r / 1.0f64).powf(k as f64 / 23.0);
            for m in 0..8 {
                let t = m as f64 * std::f64::consts::TAU / 8.0 + k as f64;
                let q = DVec3::new(rho * t.cos(), -0.001 * r, rho * t.sin());
                n += 1;
                // the cell just under the plane
                let x = q - DVec3::Y * 0.02 * q.length().max(1.0);
                let (f, i, j) = b.locate(x.normalize());
                // a point on a cube edge locates one past the face's last cell
                let last = b.n - 1;
                if !holds(f as u8, IVec3::new((i.floor() as i32).min(last), (j.floor() as i32).min(last), b.layer_of(x.length()).floor() as i32)) {
                    open.push(q);
                }
            }
        }
        assert!(open.is_empty(), "{} of {n} floor points near the centre in no drawn chunk, the nearest {:.2} m from it", open.len(), open.iter().map(|q| q.length()).fold(f64::MAX, f64::min));
    }

    /// What the core's walk costs under a floor through the centre, the camera near it and far (`--ignored
    /// --nocapture`): slots, visits and chunks drawn.
    #[test]
    #[ignore]
    fn a_floor_through_the_centre_walk_cost() {
        let mut w = World::with_grid(1536, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let r = w.bodies[0].radius;
        w.remove_cell(0, crate::world::Cell { planes: vec![crate::world::Plane { n: DVec3::NEG_Y, d: -0.001 * r }], noise_seed: 1, noise_amp: 0.0 });
        let c = w.bodies[0].centre;
        for (name, cam) in [("3 R over", c + DVec3::Y * 3.0 * r), ("0.3 R over", c + DVec3::Y * 0.3 * r), ("10 m over the centre", c + DVec3::new(0.0, 10.0, 0.0)), ("2 m over the centre", c + DVec3::new(0.3, 2.0, 0.1))] {
            let mut s = Streamer::new(&w, 1 << 24, opts);
            let t = Instant::now();
            s.seen(&w, &View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w), 1e-3);
            let out = settle(&mut s, &w, cam);
            let core = out.iter().filter(|d| d.key.pos.z < 0 && d.len > 0).count();
            s.dirty = true;
            let (mut o, mut q, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            let (t2, v0) = (Instant::now(), s.visits);
            s.select(&w, &View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w), true, 1.0, &mut o, &mut q, &mut st);
            eprintln!("{name}: settled in {:.1} s, {} slots, {} drawn ({core} in the core), a walk {:.2} ms and {} visits", t.elapsed().as_secs_f64(), s.slots.len(), out.len(), t2.elapsed().as_secs_f64() * 1e3, s.visits - v0);
        }
    }

    /// A break's piece has its ground drawn under its own layer 0 too (an eighth of its radius from its centre, where
    /// its grid stopped: a slab cut near its centre was open there): every change between rock and air along rays
    /// from its centre under that layer lies in a drawn chunk that is not hidden.
    #[test]
    fn a_pieces_ground_under_its_layer_0_is_drawn() {
        let mut w = World::with_grid(768, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let r = w.bodies[0].radius;
        let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 6).unwrap();
        let added = w.shatter(&p).unwrap();
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let (mut faces, mut open) = (0, Vec::new());
        for bi in added {
            let b = &w.bodies[bi];
            // the rock and air changes under its layer 0, down to a twentieth of its radius
            let mut at: Vec<DVec3> = Vec::new();
            for k in 0..400 {
                let (z, t) = (1.0 - 2.0 * (k as f64 + 0.5) / 400.0, k as f64 * 2.399963);
                let u = DVec3::new((1.0 - z * z).sqrt() * t.cos(), (1.0 - z * z).sqrt() * t.sin(), z);
                let mut q = 0.05 * b.radius;
                while q + 0.25 < b.r0 {
                    if (b.piece_block(u * q) != 0) != (b.piece_block(u * (q + 0.25)) != 0) {
                        at.push(u * (q + 0.125));
                    }
                    q += 0.25;
                }
            }
            if at.is_empty() {
                continue;
            }
            faces += at.len();
            let cam = b.centre + DVec3::new(0.3, 1.0, 0.2).normalize() * (3.0 * b.radius);
            s.seen(&w, &View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w), 1e-3);
            let out = settle(&mut s, &w, cam);
            let holds = |f: u8, c: IVec3| out.iter().any(|q| q.key.body as usize == bi && q.key.face == f && q.len > 0 && !q.hidden && (c - q.key.base()).cmpge(IVec3::ZERO).all() && (c - q.key.base()).cmplt(IVec3::splat(q.key.span())).all());
            for x in at {
                let (f, i, j) = b.locate(x.normalize());
                // (a point on a cube edge locates one past the face's last cell)
                let last = b.n - 1;
                if !holds(f as u8, IVec3::new((i.floor() as i32).min(last), (j.floor() as i32).min(last), b.layer_of(x.length()).floor() as i32)) {
                    open.push((bi, x));
                }
            }
        }
        assert!(faces > 0, "a piece has ground under its layer 0");
        assert!(open.is_empty(), "{} of {faces} changes of rock and air under a piece's layer 0 in no drawn chunk, as {:?}", open.len(), open.first());
    }

    /// A camera in a piece's rock near its centre (bugs/2026-12-04_18-48-59: 200,000 visits and 60,000 asks a walk,
    /// 100 ms) walks only the chunks near its cell's faces under layer 0: a chunk wholly inside the cell there is
    /// solid rock and shows nothing, unless it was dug.
    #[test]
    fn a_camera_inside_a_pieces_rock_walks_only_its_faces() {
        let mut w = World::with_grid(768, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let r = w.bodies[0].radius;
        let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 6).unwrap();
        let added: Vec<usize> = w.shatter(&p).unwrap().collect();
        // the piece with the most rock round a point a tenth of its radius from its centre
        let mut best = None;
        for &bi in &added {
            let b = &w.bodies[bi];
            for k in 0..200 {
                let (z, t) = (1.0 - 2.0 * (k as f64 + 0.5) / 200.0, k as f64 * 2.399963);
                let u = DVec3::new((1.0 - z * z).sqrt() * t.cos(), (1.0 - z * z).sqrt() * t.sin(), z);
                let q = u * 0.1 * b.radius;
                let solid = (0..26).filter(|&n| b.piece_block(q + DVec3::new((n % 3) as f64 - 1.0, (n / 3 % 3) as f64 - 1.0, (n / 9) as f64 - 1.0) * 0.05 * b.radius) != 0).count();
                if best.is_none_or(|(_, _, s)| solid > s) {
                    best = Some((bi, q, solid));
                }
            }
        }
        let (bi, q, solid) = best.unwrap();
        assert!(solid >= 20, "no piece has rock round a point near its centre ({solid} of 26)");
        // one walk's asks on the piece, and its visits, from a fresh streamer with the camera at `cam`
        let asks = |w: &World, cam: DVec3| {
            let mut s = Streamer::new(w, 1 << 22, opts);
            let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], w);
            s.seen(w, &view, 1e-3);
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            s.select(w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            (reqs.iter().filter(|r| r.1.body as usize == bi).count(), s.visits)
        };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let cam = w.bodies[bi].centre + q;
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        s.seen(&w, &view, 1e-3);
        let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
        s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
        let under: Vec<&Key> = reqs.iter().map(|r| &r.1).filter(|k| k.body as usize == bi && k.pos.z < 0).collect();
        let b = &w.bodies[bi];
        let inside: Vec<&&Key> = under.iter().filter(|k| { let bd = b.bounds(***k); !b.core_face_near(bd.c - b.centre, bd.rad) }).collect();
        assert!(inside.is_empty(), "{} of {} asks under layer 0 wholly inside the piece's cell, as {:?}", inside.len(), under.len(), inside.first());
        // a dug cell deep inside is walked all the same: the level-0 chunk under the camera
        let (f, i, j) = b.locate(q.normalize());
        let at = IVec3::new(i.floor() as i32, j.floor() as i32, b.layer_of(q.length()).floor() as i32);
        let k = Key { body: bi as u16, face: f as u8, level: 0, pos: at.div_euclid(IVec3::splat(CS)) };
        let bd = b.bounds(k);
        assert!(!b.core_face_near(bd.c - b.centre, bd.rad), "the camera's chunk is near a face: pick another point");
        assert!(!s.in_band(&w, k), "an undug chunk wholly inside the cell is walked");
        let dug = Block { body: bi as u16, face: f as u8, pos: at };
        w.set_block(dug, crate::blocks::AIR);
        assert_eq!(w.edit(dug), Some(crate::blocks::AIR), "the dig did not take");
        s.mark_edited(&w);
        assert!(s.in_band(&w, k), "a dug chunk inside the cell is not walked");
        // buried over its layer 0, where its grid's columns crowd (each chunk a fraction of its nominal edge), the walk
        // splits chunks by their real size (`edge`)
        let b = &w.bodies[bi];
        let cam = b.centre + q.normalize() * b.layer_r(b.layer_of(b.r0) + 0.25 * (b.layer_of(b.radius) - b.layer_of(b.r0)));
        // (31,407 asks split by the nominal edge, 20,034 by the real one)
        let (asked, visits) = asks(&w, cam);
        assert!(asked <= 25_000, "buried near the piece's floor: {asked} asks, {visits} visits");
    }

    /// A piece's chunk wholly out of its cell is air at once, before its height tile (bugs/2026-12-04_18-48-59: nine in ten
    /// of a break's jobs came out empty, 40 ms each): every cell of it read one by one (an edit of air forces that
    /// path, the reference) is air too.
    #[test]
    fn a_pieces_chunk_out_of_its_cell_is_air_as_its_cells_say() {
        let mut w = World::with_grid(768, 256, 7, None, None, 0.0, 0);
        let r = w.bodies[0].radius;
        let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 6).unwrap();
        let added: Vec<usize> = w.shatter(&p).unwrap().collect();
        let mut seen = 0;
        for &bi in &added {
            let b = &w.bodies[bi];
            for level in 0..3u8 {
                let e = b.n >> (5 + level);
                for (face, x, y) in (0..6u8).flat_map(|f| (0..e).flat_map(move |x| (0..e).map(move |y| (f, x, y)))).step_by(7) {
                    for z in 0..(b.layers >> (5 + level)).max(1) {
                        let k = Key { body: bi as u16, face, level, pos: IVec3::new(x, y, z) };
                        if !b.piece_misses(k) || seen >= 400 {
                            continue;
                        }
                        seen += 1;
                        assert!(matches!(crate::world::generate_raw(b, k, &[]), Gen::Empty), "{k:?} out of its cell is not air");
                        assert!(matches!(crate::world::generate_raw(b, k, &[(0, crate::blocks::AIR)]), Gen::Empty), "{k:?}: its cells hold ground");
                    }
                }
            }
        }
        assert!(seen > 50, "only {seen} chunks out of a cell looked at");
    }

    /// A break's pieces moving walk only themselves (ADR 0362): the frame after they moved draws what a walk of every
    /// body draws, and visits a fraction of its chunks.
    #[test]
    fn moving_pieces_walk_alone_and_draw_as_a_full_walk() {
        let mut w = World::with_grid(768, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let r = w.bodies[0].radius;
        let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 6).unwrap();
        let added = w.shatter(&p).unwrap();
        for b in added.clone() {
            s.add_body(&w, b);
        }
        // over the home's far side from the break, the pieces some kilometres off
        let cam = w.bodies[0].centre + DVec3::X * (r + 300.0);
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        assert!(s.seen(&w, &view, 1e-3).is_empty());
        settle(&mut s, &w, cam);
        let keys = |out: &[DrawChunk]| {
            let mut v: Vec<(Key, bool)> = out.iter().map(|d| (d.key, d.hidden)).collect();
            v.sort_by_key(|(k, h)| (k.body, k.face, k.level, k.pos.x, k.pos.y, k.pos.z, *h));
            v
        };
        for _ in 0..3 {
            w.time += 20.0;
            w.free_to(w.time);
            let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            let v0 = s.visits;
            no_raise(&mut s);
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            let part = s.visits - v0;
            let (mut full, mut reqs2, mut st2) = (Vec::new(), Vec::new(), FrameStats::default());
            s.dirty = true;
            let v0 = s.visits;
            s.select(&w, &view, true, 1.0, &mut full, &mut reqs2, &mut st2);
            let all = s.visits - v0;
            assert!(part > 0 && part * 3 < all, "the pieces walked alone: {part} visits against {all}");
            assert_eq!(keys(&out), keys(&full), "the same chunks drawn");
            assert_eq!((st.missing, st.holes), (st2.missing, st2.holes));
        }
    }

    /// A break's pieces all moving walk the camera's own body and at most `walk_budget` visits of the others a frame,
    /// the most stale first (bugs/2026-12-04_18-48-59: a dozen re-walked every frame, 35 ms); within as many frames as
    /// there are bodies every one is walked and it draws what a walk of all does. An eviction walks only the bodies it
    /// took slots from, not all of them.
    #[test]
    fn moving_pieces_spend_a_walk_budget_and_none_starves() {
        let mut w = World::with_grid(768, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let r = w.bodies[0].radius;
        let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 6).unwrap();
        for b in w.shatter(&p).unwrap() {
            s.add_body(&w, b);
        }
        let cam = w.bodies[0].centre + DVec3::X * (r + 300.0);
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        assert!(s.seen(&w, &view, 1e-3).is_empty());
        settle(&mut s, &w, cam);
        let keys = |out: &[DrawChunk]| {
            let mut v: Vec<(Key, bool)> = out.iter().map(|d| (d.key, d.hidden)).collect();
            v.sort_by_key(|(k, h)| (k.body, k.face, k.level, k.pos.x, k.pos.y, k.pos.z, *h));
            v
        };
        s.walk_budget = 1;
        w.time += 20.0;
        w.free_to(w.time);
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let n = w.bodies.len();
        let mut out = Vec::new();
        for frame in 0..n {
            let at = s.walked_at.clone();
            let (mut reqs, mut st) = (Vec::new(), FrameStats::default());
            out.clear();
            no_raise(&mut s);
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            let others = (0..n).filter(|&b| b != w.frame_at(cam) && s.walked_at[b] != at[b]).count();
            assert!(others <= 1, "frame {frame}: {others} bodies besides the camera's walked on a budget of one");
        }
        let (mut full, mut reqs2, mut st2) = (Vec::new(), Vec::new(), FrameStats::default());
        s.dirty = true;
        s.select(&w, &view, true, 1.0, &mut full, &mut reqs2, &mut st2);
        assert_eq!(keys(&out), keys(&full), "every body walked within {n} frames draws what a walk of all does");
        // a drawn mesh of a piece gone empty (its range released, maybe handed on in the same pass) draws nothing
        // from the kept list while the budget keeps its body unwalked
        let k = full.iter().find(|d| d.len > 0 && d.key.body as usize != w.frame_at(cam)).expect("a piece's drawn chunk").key;
        let v = s.slots.get(&k).unwrap().shown_v;
        s.slots.get_mut(&k).unwrap().inflight = true;
        s.inflight += 1;
        s.tx.send(JobResult { key: k, version: v, epoch: s.slots.get(&k).unwrap().epoch, mesh: None, us: 0.0, wait_us: 0.0, clim: 0, facing: None }).unwrap();
        s.apply(usize::MAX, &mut FrameStats::default(), |_, _| {});
        let kept = s.walk.as_ref().unwrap().draws.iter().find(|(d, _)| d.key == k).expect("still in the kept list").0;
        assert_eq!((kept.len, kept.water, kept.still), (0, 0, 0), "an emptied chunk keeps drawing its released range");
        // an eviction (every slot of a far piece unseen) walks only its body
        let piece = n - 1;
        let f = s.walk_frame;
        for sl in s.slots.slab.iter_mut().filter(|sl| sl.live && sl.key.body as usize == piece) {
            sl.last_seen = 0;
        }
        s.evict(f.max(1));
        assert!(!s.dirty && s.dirty_on[piece], "an eviction of one piece's slots dirtied {} (all: {})", if s.dirty_on[piece] { "it" } else { "not it" }, s.dirty);
    }

    /// A chunk changed again while the job of its last change is out is asked for once that older mesh lands, though
    /// nothing makes the camera's body walk again: the second of two quick clicks was drawn only after a walk of 4 m.
    #[test]
    fn a_change_during_a_chunks_job_is_asked_when_it_lands() {
        let w = World::with_grid(768, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let cam = w.bodies[0].centre + DVec3::Y * (w.bodies[0].height(DVec3::Y) + 2.0);
        settle(&mut s, &w, cam);
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let k = s.walk.as_ref().unwrap().draws.iter().map(|d| d.0.key).find(|k| k.level == 0).unwrap();
        let click = |s: &mut Streamer| {
            let sl = s.slots.get_mut(&k).unwrap();
            sl.want_v += 1;
            sl.urgent = sl.want_v;
            s.touched.push(k); // as `touch_block` does
            s.send_touched(&w);
        };
        let asked = |s: &mut Streamer| {
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            reqs.iter().any(|r| r.1 == k)
        };
        click(&mut s);
        assert!(s.slots.get(&k).unwrap().inflight && !asked(&mut s));
        click(&mut s);
        assert!(!asked(&mut s), "its job is out");
        let walks = s.walks;
        while s.slots.get(&k).unwrap().inflight {
            s.apply(usize::MAX, &mut FrameStats::default(), |_, _| ());
            std::thread::yield_now();
        }
        assert!(asked(&mut s), "the second change");
        assert_eq!(s.walks, walks, "without a walk");
    }

    /// Riding a piece after a break (bugs/2026-12-03_17-28-50, 5 fps): its own meshes land every frame, the look turns
    /// and the other pieces still wait for jobs, yet a frame walks only the piece ridden; the rest are kept, their asks
    /// carried, and it draws and asks what a walk of every body does.
    #[test]
    fn riding_a_piece_walks_it_alone_while_the_others_still_ask() {
        let mut w = World::with_grid(768, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let r = w.bodies[0].radius;
        let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 6).unwrap();
        let added = w.shatter(&p).unwrap();
        for b in added.clone() {
            s.add_body(&w, b);
        }
        let rode = added.start;
        let f = &w.bodies[rode];
        let cam = f.centre + DVec3::Z * (f.height(DVec3::Z) + 300.0);
        assert!(s.seen(&w, &View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w), 1e-3).is_empty());
        settle(&mut s, &w, cam);
        let keys = |out: &[DrawChunk]| {
            let mut v: Vec<(Key, bool)> = out.iter().map(|d| (d.key, d.hidden)).collect();
            v.sort_by_key(|(k, h)| (k.body, k.face, k.level, k.pos.x, k.pos.y, k.pos.z, *h));
            v
        };
        let asks = |r: &[(f64, Key)]| {
            let mut v: Vec<Key> = r.iter().map(|r| r.1).collect();
            v.sort_by_key(|k| (k.body, k.face, k.level, k.pos.x, k.pos.y, k.pos.z));
            v.dedup();
            v
        };
        // another piece's drawn chunk changed and waits for its job
        let other = s.walk.as_ref().unwrap().draws.iter().map(|d| d.0.key).find(|k| k.body as usize != rode && k.body as usize >= added.start).unwrap();
        s.slots.get_mut(&other).unwrap().want_v += 1;
        s.touched.push(other); // as `touch_block` does
        // (the pieces held still: their moves are `moving_pieces_walk_alone_and_draw_as_a_full_walk`'s)
        // a look that turned, without culling anything differently: the last plane still holds every point
        let mut planes = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
        planes[0].w = 1e6;
        for _ in 0..3 {
            let view = View::new(cam, planes, &w);
            // the ridden piece's mesh landed, the look turned
            (s.dirty_on[rode], s.look_dirty) = (true, true);
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            let v0 = s.visits;
            no_raise(&mut s);
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            let part = s.visits - v0;
            let (mut full, mut reqs2, mut st2) = (Vec::new(), Vec::new(), FrameStats::default());
            s.dirty = true;
            let v0 = s.visits;
            no_raise(&mut s);
            s.select(&w, &view, true, 1.0, &mut full, &mut reqs2, &mut st2);
            let all = s.visits - v0;
            assert!(part > 0 && part * 2 < all, "the ridden piece walked alone: {part} visits against {all}");
            assert_eq!(keys(&out), keys(&full), "the same chunks drawn");
            assert!(asks(&reqs).contains(&other), "the other piece's ask carried");
            assert_eq!(asks(&reqs), asks(&reqs2), "the same chunks asked");
            assert_eq!((st.missing, st.holes), (st2.missing, st2.holes));
        }
    }

    /// The look-ahead over a break's pieces (bugs/2026-12-03_17-28-50: riding one, or flying, it walked all 170 bodies
    /// every fourth frame): it passes over the bodies too far for its camera to split a root, whose roots the drawn
    /// walk asks for already. The camera stands on the home's far side, so the break's pieces lie beyond their own
    /// split distance (the home's roots are larger and stay walked).
    #[test]
    fn the_look_ahead_passes_over_far_pieces() {
        let mut w = World::with_grid(1536, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let r = w.bodies[0].radius;
        let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 256).unwrap();
        let added = w.shatter(&p).unwrap();
        for b in added.clone() {
            s.add_body(&w, b);
        }
        let cam = w.bodies[0].centre + DVec3::X * (r + 300.0);
        let planes = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
        let view = View::new(cam, planes, &w);
        assert!(s.seen(&w, &view, 1e-3).is_empty());
        let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
        s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
        let ahead = View::ahead(&w, cam, DVec3::Z * 20.0, planes);
        let look = |s: &mut Streamer| {
            s.frame += 1; // so the slots it visits are its own
            let (mut sink, mut asks, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            let v0 = s.visits;
            no_raise(s);
            s.select(&w, &ahead, false, 1.5, &mut sink, &mut asks, &mut st);
            let mut keys: Vec<Key> = asks.iter().map(|r| r.1).collect();
            keys.sort_by_key(|k| (k.body, k.face, k.level, k.pos.x, k.pos.y, k.pos.z));
            (s.visits - v0, keys)
        };
        s.slow_walk = true;
        let (all, want) = look(&mut s);
        s.slow_walk = false;
        let (looked, got) = look(&mut s);
        // (what it leaves out, the far bodies' roots, the drawn walk asks)
        assert!(got.iter().all(|k| want.contains(k)), "an ask the walk of every body does not make");
        let far: Vec<usize> = added.clone().filter(|&b| {
            s.roots.iter().filter(|k| k.body as usize == b && s.in_band(&w, **k)).all(|k| {
                let bd = w.bodies[b].bounds(*k);
                (bd.c - ahead.cam_in(k.body)).length() - bd.rad >= opts.k * 1.1 * edge(&w, k)
            })
        }).collect();
        assert!(!far.is_empty(), "no piece is beyond the look-ahead's split distance");
        // it visits no chunk of theirs, and the drawn walk asks every root of them, so nothing goes unasked
        let visited: Vec<Key> = s.slots.iter().filter(|(k, sl)| sl.last_seen == s.frame && far.contains(&(k.body as usize))).map(|(k, _)| *k).collect();
        assert!(visited.is_empty(), "the look-ahead visited {} chunks of far pieces, as {:?}", visited.len(), visited[0]);
        assert!(looked < all, "the look-ahead walked {looked} chunks of {all}");
        let asked: std::collections::HashSet<Key> = reqs.iter().map(|r| r.1).collect();
        let roots: Vec<&Key> = s.roots.iter().filter(|k| far.contains(&(k.body as usize)) && s.in_band(&w, **k)).collect();
        assert!(roots.len() >= far.len(), "{} roots of {} far pieces", roots.len(), far.len());
        let unasked = roots.iter().filter(|k| !asked.contains(k)).count();
        assert_eq!(unasked, 0, "of {} roots of far pieces the drawn walk does not ask", roots.len());
        let missed: Vec<&Key> = want.iter().filter(|k| !got.contains(k) && !asked.contains(k)).collect();
        assert!(missed.is_empty(), "asked by neither walk: {:?}", &missed[..missed.len().min(4)]);
    }

    /// What a walk costs over a broken planet's pieces as they fly (`--ignored --nocapture`).
    #[test]
    #[ignore]
    fn a_walk_over_a_breaks_pieces_cost() {
        let mut w = World::with_grid(1536, 256, 7, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let r = w.bodies[0].radius;
        let p = w.plan_break(0, DVec3::Y * r, &crate::impact::destroyer(r), DVec3::NEG_Y, 5, 256).unwrap();
        let t = std::time::Instant::now();
        let added = w.shatter(&p).unwrap();
        eprintln!("{} pieces: shatter {:.1} ms", added.len(), t.elapsed().as_secs_f64() * 1e3);
        for b in added.clone() {
            s.add_body(&w, b);
        }
        eprintln!("{} roots", s.roots.len());
        let cam = w.bodies[0].centre + DVec3::X * (r + 300.0);
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        s.seen(&w, &view, 1e-3);
        settle(&mut s, &w, cam);
        for k in 0..10 {
            w.time += 1.0 / 60.0;
            w.free_to(w.time);
            let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            let (t, v0) = (std::time::Instant::now(), s.visits);
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            eprintln!("frame {k}: select {:.2} ms, {} visits, {} drawn, {} asked, {} slots", t.elapsed().as_secs_f64() * 1e3, s.visits - v0, out.len(), reqs.len(), s.slots.slab.len());
        }
        s.dirty = true;
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
        let (t, v0) = (std::time::Instant::now(), s.visits);
        s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
        eprintln!("a full walk: {:.2} ms, {} visits", t.elapsed().as_secs_f64() * 1e3, s.visits - v0);
    }

    /// A player in a cave deep under the ground (W4): the chunks around it are fine ones, meshed with the
    /// cave's walls, though the surface is far above (ADR 0062's open question).
    #[test]
    fn a_cave_deep_under_the_ground_streams_in_around_the_player() {
        let mut w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let top = w.air_over_ground(0, w.bodies[0].spawn);
        let at = DVec3::new(top.pos.x as f64 + 0.5, top.pos.y as f64 + 0.5, top.pos.z as f64 - 40.0);
        w.body_mut(0).set_caves(vec![crate::world::Cave::ball(top.face, at, 4.0)]);
        let b = &w.bodies[0];
        let cam = b.centre + b.dir(top.face as usize, at.x, at.y) * b.layer_r(at.z);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let out = settle(&mut s, &w, cam);
        let cell = crate::world::Block { body: 0, face: top.face, pos: glam::IVec3::new(at.x as i32, at.y as i32, at.z as i32) };
        let k = Key { body: 0, face: top.face, level: 0, pos: cell.pos.div_euclid(glam::IVec3::splat(CS)) };
        let d = out.iter().find(|d| d.key == k).unwrap_or_else(|| panic!("the cave's chunk {k:?} is not drawn; finest drawn level {:?}", out.iter().map(|d| d.key.level).min()));
        assert!(d.len > 0 && !d.hidden, "the cave's chunk is drawn with its walls: {} quads, hidden {}", d.len, d.hidden);
    }

    /// A NaN distance (a NaN camera) sorts somewhere instead of aborting the client.
    #[test]
    fn a_nan_distance_does_not_stop_dispatch() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 4 };
        let mut s = Streamer::new(&w, 1 << 20, opts);
        let mut reqs: Vec<(f64, Key)> = (0..300).map(|i| (if i % 3 == 0 { f64::NAN } else { i as f64 }, Key { body: 0, face: 2, level: 0, pos: IVec3::new(i, 0, 0) })).collect();
        s.dispatch(&w, &mut reqs);
        while !s.idle() {
            std::thread::sleep(std::time::Duration::from_millis(1));
            s.apply(usize::MAX, &mut FrameStats::default(), |_, _| {});
        }
    }

    /// A full quad buffer does not mesh the same chunks again every frame: after a failed allocation no job
    /// goes out for a chunk still waiting for a mesh until the buffer releases space, then they do.
    #[test]
    fn a_full_quad_buffer_waits_for_space_before_meshing_again() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 20, opts);
        let all = s.alloc.alloc(1 << 20).unwrap(); // the buffer taken up by others
        let view = View::new(w.bodies[0].spawn_point() + w.bodies[0].spawn * 1.7, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let frame = |s: &mut Streamer| {
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            while !s.idle() {
                std::thread::sleep(std::time::Duration::from_micros(200));
                s.apply(usize::MAX, &mut st, |_, _| {});
            }
            s.frame += 1;
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            s.dispatch(&w, &mut reqs);
            s.inflight
        };
        for _ in 0..50 {
            if s.alloc_fail > 0 {
                break;
            }
            frame(&mut s);
        }
        assert!(s.alloc_fail > 0, "no allocation failed");
        // every frame walks (as while the camera moves), so the waiting chunks are asked for each time
        for f in 0..5 {
            s.dirty = true;
            assert_eq!(frame(&mut s), 0, "frame {f} after the failure: jobs went out");
        }
        s.alloc.release(all, 1 << 20);
        s.dirty = true;
        assert!(frame(&mut s) > 0, "space released, but no job went out");
    }

    #[test]
    fn coming_back_from_far_away_draws_the_fine_chunks_again() {
        // far away the near chunks' coarse ancestors are the leaves and get meshes; back on the ground those
        // ancestors split again, and their children, which never get meshes, must not keep them covering
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let ground = w.bodies[0].spawn_point() + w.bodies[0].spawn * 1.7;
        let fine = |out: &[DrawChunk]| out.iter().filter(|d| !d.hidden).map(|d| d.key.level).min().unwrap();
        assert_eq!(fine(&settle(&mut s, &w, ground)), 0);
        assert!(fine(&settle(&mut s, &w, w.bodies[0].spawn * w.bodies[0].radius * 4.0)) > 0, "far away: coarse");
        assert_eq!(fine(&settle(&mut s, &w, ground)), 0, "the finest level drawn on the ground once back");
    }

    #[test]
    fn a_fast_flight_never_leaves_a_hole_where_a_coarse_chunk_was_drawn() {
        // F9 report 2026-11-11_13-02-00: at 1000 m/s, 200 m up, the ground ahead vanished for a moment. A chunk
        // drawn from far away splits as the camera nears; if the camera nears its children before they are
        // meshed, they split too, never get meshes of their own, and the coarse chunk stopped covering them
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 8 };
        let mut s = Streamer::new(&w, 1 << 23, opts);
        let b = &w.bodies[0];
        let side = b.spawn.any_orthonormal_vector();
        let at = |m: f64| {
            let d = (b.spawn + side * (m / b.radius)).normalize();
            d * (b.top(d) + 200.0)
        };
        settle(&mut s, &w, at(0.0));
        let mut worst = 0;
        // 6 s of flight at 1000 m/s, a frame each 1/180 s, 8 jobs done a frame (meshing slower than the flight)
        for f in 1..=1080 {
            let view = View::new(at(f as f64 * 1000.0 / 180.0), [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            while !s.idle() {
                std::thread::sleep(std::time::Duration::from_micros(200));
                s.apply(usize::MAX, &mut st, |_, _| {});
            }
            s.frame += 1;
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            s.dispatch(&w, &mut reqs);
            if s.frame % 30 == 0 {
                s.evict(120);
            }
            worst = worst.max(st.holes);
        }
        assert_eq!(worst, 0, "holes in the ground during the flight");
    }

    /// The gate's orbit spike (2026-11-26): landing on Luna at 7 km/s, the look-ahead's straight line put its camera
    /// a kilometre under the ground, and its walk split the rock round it (280,000 slots, 30 ms on the frame thread).
    /// The guess stops where the line meets the body's radius, or stays as deep as the camera already is.
    #[test]
    fn the_look_ahead_stops_at_the_ground() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let b = &w.bodies[0];
        let planes = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
        let height = |v: &View| (v.cam_in(0) - b.centre).length() - b.radius;
        // the ground over the direction the line ends in, not the radius: a dive onto a peak stops on the peak
        let over = |v: &View, end: DVec3| (v.cam_in(0) - b.centre).length() - b.top((end - b.centre).normalize());
        // 3 km up, falling at 7 km/s: half a second on is 500 m under
        let now = b.centre + b.spawn * (b.radius + 3000.0);
        let h = over(&View::ahead(&w, now, -b.spawn * 3500.0, planes), now - b.spawn * 3500.0);
        assert!(h.abs() < 1e-6 && b.top(b.spawn) > b.radius + 1.0, "the guess is {h:.0} m from the ground");
        // flying past at a slant ends on the ground too, along its line
        let side = b.spawn.any_orthonormal_vector();
        let slant = (side * 0.1 - b.spawn) * 3500.0;
        let v = View::ahead(&w, now, slant, planes);
        assert!(over(&v, now + slant).abs() < 1e-6 && (v.cam_in(0) - now).normalize().dot(slant.normalize()) > 0.999);
        // a step through the body that ends over the far side stops where it went in (the review)
        let through = -b.spawn * (2.0 * b.radius + 3500.0);
        let v = View::ahead(&w, now, through, planes);
        assert!(height(&v).abs() < 1e-6 && (v.cam_in(0) - b.centre).dot(b.spawn) > 0.0, "{:.0} m from the radius", height(&v));
        // a climb, or a step that stays over the ground, is the straight line
        for step in [b.spawn * 3500.0, side * 3500.0, -b.spawn * 1000.0] {
            assert!((View::ahead(&w, now, step, planes).cam_in(0) - (now + step)).length() < 1e-6);
        }
        // a camera already down a shaft is not lifted, nor sent deeper
        let deep = b.centre + b.spawn * (b.radius - 200.0);
        assert!((height(&View::ahead(&w, deep, -b.spawn * 300.0, planes)) + 200.0).abs() < 1e-6);
    }

    #[test]
    fn a_fast_flight_leaves_no_near_chunk_coarse_once_the_camera_slows() {
        // F9 report 2026-11-12_21-00-30: flying 100 to 1000 m/s about 125 m up, a large near area stayed at a
        // coarse level. The client's frame as frame.rs runs it: a walk, the look-ahead every 4th frame, jobs
        // landing a few a frame; then the camera stops, and within a second every near chunk is at its level.
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 1.0, max_inflight: 10 };
        let mut s = Streamer::new(&w, 1 << 23, opts);
        let b = &w.bodies[0];
        let (e1, e2) = (b.spawn.any_orthonormal_vector(), b.spawn.cross(b.spawn.any_orthonormal_vector()));
        let at = |x: f64, y: f64| {
            let d = (b.spawn + e1 * (x / b.radius) + e2 * (y / b.radius)).normalize();
            d * (b.top(d) + 125.0)
        };
        settle(&mut s, &w, at(0.0, 0.0));
        let (mut x, mut y, mut last) = (0.0, 0.0, at(0.0, 0.0));
        let mut frame = |s: &mut Streamer, cam: DVec3, vel: DVec3| {
            let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            std::thread::sleep(std::time::Duration::from_micros(300));
            s.apply(usize::MAX, &mut st, |_, _| {});
            s.frame += 1;
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            let mut ahead = std::mem::take(&mut s.ahead_reqs);
            if vel.length() > 1.0 && s.frame % 4 == 0 {
                ahead.clear();
                let v = View::new(cam + vel * s.opts.prefetch_s, view.planes, &w);
                s.select(&w, &v, false, 1.5, &mut Vec::new(), &mut ahead, &mut FrameStats::default());
            }
            if vel.length() > 1.0 {
                reqs.extend_from_slice(&ahead);
            }
            s.ahead_reqs = ahead;
            s.dispatch(&w, &mut reqs);
            if s.frame % 30 == 0 {
                s.evict(120);
            }
            (out, st)
        };
        // 8 s at 150 fps: speeds stepping 100 -> 1000 m/s, the heading turning
        for f in 0..1200 {
            let speed = 100.0 + 900.0 * ((f / 150) as f64 / 7.0);
            let heading = f as f64 * 0.004;
            x += heading.cos() * speed / 150.0;
            y += heading.sin() * speed / 150.0;
            let cam = at(x, y);
            frame(&mut s, cam, (cam - last) * 150.0);
            last = cam;
        }
        // stopped: once nothing is missing or asked for, every near chunk is at its level
        let out = settle(&mut s, &w, last);
        let view = View::new(last, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let bad: Vec<(Key, f32)> = out.iter().filter(|d| !d.hidden && s.splits(&w, &view, &d.key, 4.0)).map(|d| (d.key, d.dist)).collect();
        assert_eq!(s.too_coarse(&w, &view, &out) as usize, bad.len());
        assert!(bad.is_empty(), "{} chunks drawn coarser than their level a second after stopping, e.g. {:?}", bad.len(), &bad[..bad.len().min(5)]);
    }

    #[test]
    fn a_coarse_chunk_does_not_cover_once_its_visible_children_are_in() {
        // F9 report 2026-11-12_21-00-30: a huge coarse chunk drawn over the near ground. A chunk covers while a
        // child is not meshed; children out of view rank last, so once every visible child was in, the coarse
        // chunk still covered (and stood over the fine ground) until the hidden ones came, long after
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 4 };
        let mut s = Streamer::new(&w, 1 << 23, opts);
        let b = &w.bodies[0];
        settle(&mut s, &w, b.spawn * b.radius * 1.6);
        // on the ground, looking one way: everything behind the camera is out of view
        let cam = b.spawn * (b.top(b.spawn) + 2.0);
        let look = b.spawn.any_orthonormal_vector();
        let mut planes = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
        planes[0] = Vec4::new(look.x as f32, look.y as f32, look.z as f32, 0.0);
        let view = View::new(cam, planes, &w);
        let t0 = std::time::Instant::now();
        for f in 0.. {
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            std::thread::sleep(std::time::Duration::from_micros(200));
            s.apply(usize::MAX, &mut st, |_, _| {});
            s.frame += 1;
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            s.dispatch(&w, &mut reqs);
            if st.missing == 0 && f > 0 {
                assert_eq!(s.too_coarse(&w, &view, &out), 0, "every visible child is in, yet coarse chunks are drawn over them (frame {f}, {} still in flight)", s.inflight);
                // a cover left out for a child out of view depends on the look: a frame that turns walks again, one
                // that looks the same way culls (it walked every frame while the hidden child waited, ADR 0111)
                let walks = s.walks;
                let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
                s.frame += 1;
                no_raise(&mut s);
                s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
                assert_eq!(s.walks, walks, "the same look walked again");
                // a step aside (under the 4 m a still camera allows) can bring the hidden child into view too
                s.frame += 1;
                s.select(&w, &View::new(cam + look, planes, &w), true, 1.0, &mut out, &mut reqs, &mut st);
                assert_eq!(s.walks, walks + 1, "a frame that only culls would keep the hole of a hidden child when the camera steps aside");
                let walks = s.walks;
                let mut turned = planes;
                turned[0] = -planes[0];
                s.frame += 1;
                s.select(&w, &View::new(cam, turned, &w), true, 1.0, &mut out, &mut reqs, &mut st);
                assert_eq!(s.walks, walks + 1, "a frame that only culls would keep the hole of a hidden child when the camera turns");
                return;
            }
            assert!(t0.elapsed() < SETTLE_MAX, "the visible chunks never came in: {} missing, {} in flight", st.missing, s.inflight);
        }
    }

    /// The roots' remembered places (`root_ids`) are checked: after every slot is evicted and the slab is filled
    /// again in another order, a walk asks for what the walk by keys does.
    #[test]
    fn a_walk_after_the_slots_are_evicted_asks_for_what_the_walk_by_keys_does() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let b = &w.bodies[0];
        settle(&mut s, &w, b.spawn_point() + b.spawn * 1.7);
        let view = View::new(b.spawn_point() + b.spawn * 300.0, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let walk = |s: &mut Streamer, slow: bool| {
            (s.slow_walk, s.dirty, s.frame) = (slow, true, s.frame + 1);
            s.evict(0);
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            let mut r: Vec<_> = reqs.iter().map(|q| (q.1.face, q.1.level, q.1.pos.x, q.1.pos.y, q.1.pos.z, q.0.to_bits())).collect();
            r.sort_unstable();
            (r, st.requests, s.slots.len())
        };
        let slow = walk(&mut s, true);
        assert!(slow.1 > 0, "nothing asked for");
        assert_eq!(walk(&mut s, false), slow);
    }

    /// The empty leaves (the air over the ground, 400 m of it since ADR 0105, and the rock under it) are not
    /// visited one by one: the walk draws, asks for and counts what the slow walk does, in far fewer visits.
    #[test]
    fn the_walk_passes_over_empty_leaves_and_picks_the_same() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let b = &w.bodies[0];
        let ground = b.spawn_point() + b.spawn * 1.7;
        settle(&mut s, &w, ground);
        // settled, then 60 m along and 30 m up: chunks split anew and wait for meshes
        for cam in [ground, ground + b.spawn.any_orthonormal_vector() * 60.0 + b.spawn * 30.0] {
            let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
            let splits = |k: &Key| {
                let bd = w.bodies[k.body as usize].bounds(*k);
                (bd.c - view.cam_in(k.body)).length() - bd.rad < opts.k * 1.1 * edge(&w, k)
            };
            let far: Vec<bool> = (0..w.bodies.len()).map(|b| !s.roots.iter().any(|k| k.body as usize == b && splits(k))).collect();
            assert!(!far[0] && far.iter().any(|f| *f), "the home near, another body far");
            let walk = |s: &mut Streamer, slow: bool, draw: bool| {
                // a frame each, so the slots each walk marks seen and drawn are its own
                (s.slow_walk, s.dirty, s.frame) = (slow, true, s.frame + 1);
                let v0 = s.visits;
                let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
                no_raise(s);
                s.select(&w, &view, draw, 1.0, &mut out, &mut reqs, &mut st);
                let key = |k: &Key| (k.body, k.face, k.level, k.pos.x, k.pos.y, k.pos.z);
                // (the look-ahead passes over the bodies too far to split a root, `the_look_ahead_passes_over_far_pieces`:
                // its slow walk asks for their roots alone, which are left out here)
                let far = |k: &Key| !draw && far[k.body as usize];
                let mut o: Vec<_> = out.iter().map(|d| (key(&d.key), d.off, d.len, d.hidden, d.dist.to_bits())).collect();
                let mut r: Vec<_> = reqs.iter().filter(|q| !far(&q.1)).map(|q| (key(&q.1), q.0.to_bits())).collect();
                o.sort_unstable();
                r.sort_unstable();
                // the slots this walk marked seen, and drawn as leaves
                let marked = |f: fn(&Slot) -> u64| {
                    let mut m: Vec<_> = s.slots.iter().filter(|(k, sl)| f(sl) == s.frame && !far(k)).map(|(k, _)| key(k)).collect();
                    m.sort_unstable();
                    m
                };
                let marks = (marked(|sl| sl.last_seen), marked(|sl| sl.leaf_at));
                (o, r, (if draw { (st.missing, st.holes, st.requests) } else { (0, 0, 0) }, s.dirty, marks), s.visits - v0)
            };
            for draw in [true, false] {
                let slow = walk(&mut s, true, draw);
                let fast = walk(&mut s, false, draw);
                assert!(!slow.0.is_empty() || !draw, "nothing drawn");
                assert_eq!((&fast.0, &fast.1, &fast.2), (&slow.0, &slow.1, &slow.2), "draw {draw}: the walks differ");
                // the look-ahead splits 10 % further out, so fewer of its children are leaves
                assert!(fast.3 * 3 < slow.3 * 2, "draw {draw}: {} visits against the slow walk's {}", fast.3, slow.3);
            }
        }
    }

    /// `dispatch` drops what cannot go out before it sorts: the jobs that go out are still the nearest that need
    /// one, in order, each chunk once though both walks asked for it, and none while no worker is free.
    #[test]
    fn dispatch_sends_the_nearest_that_need_a_job_once_each() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 8 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let view = View::new(w.bodies[0].spawn_point() + w.bodies[0].spawn * 1.7, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
        s.frame += 1;
        s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
        // asked twice, as by the look-ahead, and for a chunk without a slot
        let twice = reqs.clone();
        reqs.extend(twice);
        reqs.push((0.0, Key { body: 0, face: 0, level: 0, pos: IVec3::new(-9, -9, -9) }));
        // the reference: sorted first (stable), then each taken once while a worker is free
        let mut sorted = reqs.clone();
        sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        // the nearest 300 chunks are at work already, so the eight that go out lie past the first that
        // `dispatch` sorts
        let mut busy: Vec<Key> = Vec::new();
        for (_, k) in &sorted {
            if busy.len() < 300 && !busy.contains(k) && s.slots.get(k).is_some() {
                busy.push(*k);
                s.slots.get_mut(k).unwrap().inflight = true;
            }
        }
        assert_eq!(busy.len(), 300);
        let mut want: Vec<Key> = Vec::new();
        for (_, k) in &sorted {
            if want.len() < 8 && s.slots.get(k).is_some_and(|sl| sl.needs_job()) && !want.contains(k) {
                want.push(*k);
            }
        }
        assert_eq!(want.len(), 8, "{} asked", reqs.len());
        s.dispatch(&w, &mut reqs);
        let mut got: Vec<Key> = s.slots.iter().filter(|(k, sl)| sl.inflight && !busy.contains(k)).map(|(k, _)| *k).collect();
        let key = |k: &Key| (k.face, k.level, k.pos.x, k.pos.y, k.pos.z);
        got.sort_by_key(key);
        want.sort_by_key(key);
        assert_eq!(got, want);
        assert!(reqs.is_empty());
        // no worker free: nothing more goes out, and the list is emptied all the same
        let mut more = sorted.clone();
        s.dispatch(&w, &mut more);
        assert!(more.is_empty() && s.inflight == 8);
        // but a block changed in a chunk that is drawn goes out at once, once; one in a chunk still to come does not
        let free: Vec<Key> = s.slots.iter().filter(|(k, sl)| k.level == 0 && !sl.inflight).map(|(k, _)| *k).take(2).collect();
        let [drawn, to_come] = free[..] else { panic!("{} near chunks are free", free.len()) };
        s.slots.get_mut(&drawn).unwrap().state = State::Empty;
        let mid = |k: Key| Block { body: k.body, face: k.face, pos: k.pos * CS + CS / 2 };
        s.touch_block(&w, mid(drawn));
        s.touch_block(&w, mid(drawn));
        s.touch_block(&w, mid(to_come));
        s.dispatch(&w, &mut vec![(0.0, drawn)]);
        assert!(!s.slots.get(&drawn).unwrap().inflight, "dispatch keeps to its limit");
        s.send_touched(&w);
        assert!(s.slots.get(&drawn).unwrap().inflight && !s.slots.get(&to_come).unwrap().inflight && s.inflight == 9);
        // a blast's chunks wait for `dispatch`, though the workers are idle: it knows which are near
        s.inflight = 0;
        let many: Vec<Key> = (0..33).map(|x| Key { body: 0, face: 1, level: 0, pos: IVec3::new(x % 6, x / 6, 0) }).collect();
        for &k in &many {
            let id = s.slots.make(k, 0, || Bounds { c: DVec3::ZERO, rad: 1.0 });
            let sl = s.slots.at_mut(id);
            (sl.state, sl.want_v, sl.urgent, sl.shown_v, sl.inflight) = (State::Empty, 1, 1, 0, false);
        }
        s.touched = many.clone();
        s.send_touched(&w);
        assert_eq!(s.inflight, 0, "33 are a blast");
        s.touched = [&many[..32], &many[..32]].concat();
        s.send_touched(&w);
        assert_eq!(s.inflight, 32, "32 chunks, each touched twice, are not");
    }

    /// The slab's links: a slot made after its parent is linked into it, one made before is found by its key;
    /// an evicted child is forgotten by its parent, and its place in the slab taken by the next slot made.
    #[test]
    fn a_slot_knows_its_children_through_making_and_eviction() {
        let bd = || Bounds { c: DVec3::ZERO, rad: 1.0 };
        let p = Key { body: 0, face: 2, level: 3, pos: IVec3::new(5, 6, 1) };
        let mut s = Slots::default();
        // a child made before its parent: looked up by key until the walk writes the link
        let early = s.make(p.child(6), 0, bd);
        let pi = s.make(p, 0, bd);
        assert_eq!(s.at(pi).kids, [UNKNOWN; 8]);
        assert_eq!(s.kid(pi, 6, &p.child(6)), early);
        assert_eq!(s.kid(pi, 1, &p.child(1)), NONE);
        s.at_mut(pi).kids[1] = NONE; // as the walk remembers a missing child
        // made after: linked at once, over a remembered NONE
        let late = s.make(p.child(1), 0, bd);
        assert_eq!((s.at(pi).kids[1], s.kid(pi, 1, &p.child(1))), (late, late));
        assert_eq!(s.make(p.child(1), 0, bd), late, "made once");
        for i in 0..8 {
            assert_eq!(parent(&p.child(i)), (p, i as usize));
        }
        // evicted: gone by key, its parent forgets it, its place is free for the next
        s.at_mut(pi).kids[6] = early;
        s.retain(|sl| sl.key != p.child(6));
        assert!(s.get(&p.child(6)).is_none() && s.len() == 2);
        assert_eq!(s.kid(pi, 6, &p.child(6)), NONE);
        let other = s.make(p.child(3), 0, bd);
        assert_eq!(other, early, "the freed place is used again");
        assert_eq!((s.kid(pi, 3, &p.child(3)), s.kid(pi, 6, &p.child(6))), (other, NONE), "no link left to the place's old chunk");
        assert_eq!(s.iter().count(), 3);
    }

    /// A block changed under the player's hand is meshed before the chunks still streaming in: its request is
    /// ranked by distance alone, with the holes, on a walk and on a frame that only culls. (Ranked after every
    /// pending chunk, a click's change took 14 to 38 frames to show while walking at detail 8: the gate's feel
    /// run, 2026-11-25; it showed in one on 2026-11-12, before the deep grid's chunks kept the workers busy.)
    #[test]
    fn an_edits_mesh_goes_before_the_chunks_still_to_come() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let b = &w.bodies[0];
        let ground = b.spawn_point() + b.spawn * 1.7;
        settle(&mut s, &w, ground);
        // 60 m on: chunks split anew and wait for meshes; the block under the feet there is edited
        let cam = ground + b.spawn.any_orthonormal_vector() * 60.0;
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let frame = |s: &mut Streamer| {
            s.frame += 1;
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            reqs
        };
        s.dirty = true;
        let waiting = frame(&mut s);
        assert!(!waiting.is_empty(), "chunks wait for meshes after the move");
        let hit = w.block_at(cam - b.spawn * 3.0);
        let keys = sampling(&w, hit, 1);
        assert!(keys.iter().all(|k| s.slots.get(k).is_some_and(|sl| sl.state != State::Pending)), "the edited chunks are drawn already");
        for walk in [true, false] {
            s.touch_block(&w, hit);
            s.dirty = walk;
            let walks = s.walks;
            no_raise(&mut s);
            let reqs = frame(&mut s);
            assert_eq!(s.walks - walks, walk as u64, "a walk, then a frame that only culls");
            let mine: Vec<f64> = reqs.iter().filter(|r| keys.contains(&r.1)).map(|r| r.0).collect();
            assert!(!mine.is_empty() && mine.iter().all(|p| *p < 100.0), "walk {walk}: the edit's requests rank at {mine:?}");
        }
    }

    /// What a walk costs at detail 4 and 8, settled and after a move that leaves chunks waiting (a flight)
    /// (cargo test -p engine --profile play --lib walk_cost -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn walk_cost() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let b = &w.bodies[0];
        let ground = b.spawn_point() + b.spawn * 1.7;
        for k in [4.0, 8.0] {
            let opts = Opts { k, greedy: true, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
            let mut s = Streamer::new(&w, 1 << 24, opts);
            settle(&mut s, &w, ground);
            for (what, cam) in [("settled", ground), ("moved", ground + b.spawn.any_orthonormal_vector() * 60.0 + b.spawn * 30.0)] {
                let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
                let mut cost = |slow: bool| {
                    let (v0, t, n) = (s.visits, Instant::now(), 200);
                    let mut drawn = 0;
                    for _ in 0..n {
                        (s.slow_walk, s.dirty, s.frame) = (slow, true, s.frame + 1);
                        let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
                        s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
                        drawn = out.len();
                    }
                    format!("{{\"us\":{:.0},\"visits\":{},\"drawn\":{drawn}}}", t.elapsed().as_secs_f64() * 1e6 / n as f64, (s.visits - v0) / n)
                };
                let (fast, slow) = (cost(false), cost(true));
                println!("{{\"walk_cost\":{{\"k\":{k},\"camera\":\"{what}\",\"slots\":{},\"walk\":{fast},\"slow_walk\":{slow}}}}}", s.slots.len());
            }
        }
        // a quad buffer too small for detail 8, as in a forest (ADR 0111): the chunks that never come stay pending
        let opts = Opts { k: 8.0, greedy: true, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 19, opts);
        let view = View::new(ground, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let (mut missing, mut asked) = (0, 0);
        for f in 0..3000 {
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            s.apply(usize::MAX, &mut st, |_, _| {});
            (s.frame, s.dirty) = (s.frame + 1, true);
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            (missing, asked) = (st.missing, reqs.len());
            s.dispatch(&w, &mut reqs);
            if s.alloc_fail > 0 && s.idle() && f > 200 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let (t, n, v0) = (Instant::now(), 200, s.visits);
        let mut td = 0.0;
        for _ in 0..n {
            (s.dirty, s.frame) = (true, s.frame + 1);
            let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
            s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            let d = Instant::now();
            s.dispatch(&w, &mut reqs);
            td += d.elapsed().as_secs_f64();
        }
        let total = t.elapsed().as_secs_f64();
        println!("{{\"walk_cost\":{{\"k\":8,\"camera\":\"buffer full\",\"slots\":{},\"missing\":{missing},\"asked\":{asked},\"alloc_fail\":{},\"walk_us\":{:.0},\"dispatch_us\":{:.0},\"visits\":{}}}}}", s.slots.len(), s.alloc_fail, (total - td) * 1e6 / n as f64, td * 1e6 / n as f64, (s.visits - v0) / n);
    }

    /// `walk_cost` on the baked 4 km planet the game plays, at detail 8 (the developer's settings), 40 m over the
    /// spawn: some 90,000 slots, where the walk is the cache's (cargo test -p engine --profile play --lib
    /// walk_cost_baked -- --ignored --nocapture; the bake cached in saves/bakes).
    #[test]
    #[ignore]
    fn walk_cost_baked() {
        println!("slot {} bytes, state {}, bounds {}, key {}", std::mem::size_of::<Slot>(), std::mem::size_of::<State>(), std::mem::size_of::<Bounds>(), std::mem::size_of::<Key>());
        let w = World::baked(6144, crate::bodies::moon_columns(6144), 1337);
        let b = &w.bodies[0];
        let cam = b.spawn_point() + b.spawn * 40.0;
        let opts = Opts { k: 8.0, greedy: true, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 24, opts);
        settle(&mut s, &w, cam);
        for (what, at) in [("settled", cam), ("moved", cam + b.spawn.any_orthonormal_vector() * 30.0)] {
            let view = View::new(at, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
            let (v0, t, n) = (s.visits, Instant::now(), 100);
            for _ in 0..n {
                (s.dirty, s.frame) = (true, s.frame + 1);
                let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
                s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
            }
            println!("{{\"walk_cost_baked\":{{\"camera\":\"{what}\",\"slots\":{},\"us\":{:.0},\"visits\":{}}}}}", s.slots.len(), t.elapsed().as_secs_f64() * 1e6 / n as f64, (s.visits - v0) / n);
        }
    }

    /// The walk's ceiling (ADR 0344): with it the walk makes few slots in the air over the ground and draws
    /// just what it drew without it, on the noise land and on a baked map, standing and 120 m up.
    #[test]
    fn the_walk_makes_no_slots_over_the_ground() {
        let baked = World::with_grid(512, 32, 5, Some(Arc::new(crate::bake::Map::bake(5, 512))), None, 0.0, 0);
        for (name, w) in [("noise", World::with_grid(1536, 64, 1337, None, None, 0.0, 0)), ("baked", baked)] {
            let b = &w.bodies[0];
            for up in [1.7, 120.0] {
                let cam = b.spawn_point() + b.spawn * up;
                let run = |ceiling: bool| {
                    let opts = Opts { k: 4.0, greedy: true, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
                    let mut s = Streamer::new(&w, 1 << 24, opts);
                    s.ceiling = ceiling;
                    let out = settle(&mut s, &w, cam);
                    let mut drawn: Vec<(u16, u8, u8, i32, i32, i32)> = out.iter().filter(|d| d.len + d.water + d.cut + d.glass > 0).map(|d| (d.key.body, d.key.face, d.key.level, d.key.pos.x, d.key.pos.y, d.key.pos.z)).collect();
                    drawn.sort();
                    (s.slots.len(), drawn)
                };
                let (with, without) = (run(true), run(false));
                println!("{{\"ceiling\":{{\"land\":\"{name}\",\"up\":{up},\"slots\":{},\"slots_without\":{},\"drawn\":{}}}}}", with.0, without.0, with.1.len());
                assert_eq!(with.1, without.1, "{name} at {up} m: the same chunks drawn");
                // (the noise land has no map: its ceiling is generation's AMP, a little under the streamed layers)
                assert!(name == "noise" || with.0 * 4 < without.0 * 3, "{name} at {up} m: {} slots with the ceiling, {} without", with.0, without.0);
            }
        }
    }

    /// A block placed high over the ground, over the ceiling, still streams in: the chunks that hold an edit are
    /// walked whatever the ceiling says.
    #[test]
    fn a_block_placed_high_over_the_ground_is_drawn() {
        let mut w = World::with_grid(512, 32, 5, Some(Arc::new(crate::bake::Map::bake(5, 512))), None, 0.0, 0);
        let (up, ground) = (w.bodies[0].spawn, w.bodies[0].spawn_point());
        let at = w.block_at(ground + up * 300.0);
        w.set_block(at, crate::blocks::BLOCKS.id("granite"));
        let k = Key { body: at.body, face: at.face, level: 0, pos: at.pos.div_euclid(IVec3::splat(CS)) };
        let b = &w.bodies[0];
        assert!(k.pos.z * CS - 1 > b.ceiling().layer(k.face, 0, k.pos.x, k.pos.y), "the block stands over the ceiling");
        let opts = Opts { k: 4.0, greedy: true, cutout: false, horizon: true, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 24, opts);
        let out = settle(&mut s, &w, ground + up * 305.0);
        assert!(out.iter().any(|d| d.key == k && d.len > 0), "the edited chunk {k:?} is drawn");
    }

    #[test]
    fn after_a_move_requests_radiate_out_from_the_camera() {
        let w = World::with_grid(1536, 64, 1337, None, None, 0.0, 0);
        let opts = Opts { k: 4.0, greedy: false, cutout: false, horizon: false, prefetch_s: 0.0, max_inflight: 64 };
        let mut s = Streamer::new(&w, 1 << 22, opts);
        let b = &w.bodies[0];
        let up = b.spawn;
        let side = up.any_orthonormal_vector();
        settle(&mut s, &w, b.spawn_point() + up * 1.7);
        // a fast flight: 300 m further along, a little higher
        let cam = b.spawn_point() + side * 300.0 + up * 20.0;
        let view = View::new(cam, [Vec4::new(0.0, 0.0, 0.0, 1.0); 6], &w);
        let (mut out, mut reqs, mut st) = (Vec::new(), Vec::new(), FrameStats::default());
        s.frame += 1;
        s.select(&w, &view, true, 1.0, &mut out, &mut reqs, &mut st);
        reqs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap()); // as dispatch hands them out
        let dist = |k: &Key| {
            let bd = w.bodies[k.body as usize].bounds(*k);
            ((bd.c - view.cam_in(k.body)).length() - bd.rad).max(0.0)
        };
        let refine: Vec<(u8, f64)> = reqs.iter().filter(|r| r.0 >= REFINE).map(|r| (r.1.level, dist(&r.1))).collect();
        let levels: std::collections::BTreeSet<u8> = refine.iter().map(|r| r.0).collect();
        assert!(refine.len() > 20 && levels.len() > 2, "{} refinements over levels {levels:?}", refine.len());
        // nearer first, whatever the level (in edges, a coarse chunk far away ranked with a fine one at hand)
        for p in refine.windows(2) {
            assert!(p[0].1 <= p[1].1 + 1e-6, "{:?} before {:?}", p[0], p[1]);
        }
    }

    #[test]
    fn horizon_hides_only_what_is_behind_the_core() {
        let w = World::with_grid(1536, 512, 1337, None, None, 0.0, 0);
        let r0 = w.bodies[0].r0;
        let v = View::new(DVec3::new(0.0, r0 + 100.0, 0.0), [Vec4::ZERO; 6], &w);
        let h = &v.hz[0];
        let ball = |x: f64, y: f64| Bounds { c: DVec3::new(x, y, 0.0), rad: 14.0 };
        let hid = |b: Bounds| horizon_hidden(b.c - v.cam, h, &b);
        assert!(hid(ball(0.0, -r0 - 20.0))); // far side of the planet
        assert!(!hid(ball(0.0, r0 + 20.0))); // between camera and planet
        assert!(!hid(ball((r0 + 20.0) * h.cos, (r0 + 20.0) * h.sin))); // above the horizon line
        assert!(hid(ball(r0 + 20.0, 0.0))); // on the equator, seen from above the pole
        assert!(hid(ball(r0 * 0.9, -r0 * 0.6))); // past the horizon, well inside the cone
    }
}

/// The crack faces (ADR 0094) of a level-0 chunk's cells that a face shows: cracking rock beside an open cell; None
/// when it has none (most chunks: no rock in sight). shortcut: a cell beside glass or a cutout block draws no crack.
/// The cracks of a level-0 chunk's exposed cracking rock (ADR 0094), padded as `c`: per cell its joint faces
/// (`crack::faces` less the bedding bits, drawn on the face edges) and the bedding line across each of its four side
/// faces that is open (`crack::bed`, from the folded top at the face's two vertical edges, so a line runs on through
/// the faces beside it). None for a chunk with none. Column and corner tops are looked up once each.
fn cracks(body: &crate::world::Body, k: Key, c: &[u16; P * P * P]) -> Option<Box<[[u8; 5]; P * P * P]>> {
    use crate::crack::{bed, faces, salt, ML, PL};
    let cracking = |m: u16| crate::blocks::BLOCKS.get(m).filter(|d| d.bedding > 0.0 || d.joints > 0);
    let base = k.base() - IVec3::ONE;
    let (seed, face) = (salt(body), k.face);
    let r = |l: i32| body.layer_r(l as f64) as f32;
    let (mut cols, mut corners) = (vec![f32::NAN; P * P], vec![f32::NAN; P * P]);
    let mut col = |x: usize, y: usize| {
        if cols[x + y * P].is_nan() {
            cols[x + y * P] = body.col_rock(face, base.x + x as i32, base.y + y as i32).top;
        }
        cols[x + y * P]
    };
    // corner (x, y) is the grid point at the low i, low j edge of padded column (x, y)
    let mut corner = |x: usize, y: usize| {
        if corners[x + y * P].is_nan() {
            let (ci, cj) = ((base.x + x as i32) as f64, (base.y + y as i32) as f64);
            corners[x + y * P] = body.rock_at(face as usize, ci, cj, body.dir(face as usize, ci, cj)).top;
        }
        corners[x + y * P]
    };
    let mut out: Option<Box<[[u8; 5]; P * P * P]>> = None;
    for z in 1..P - 1 {
        for y in 1..P - 1 {
            for x in 1..P - 1 {
                let m = c[pidx(x, y, z)];
                let Some(d) = cracking(m) else { continue };
                // the side faces +i, -i, +j, -j that are open, then the top and foot
                let open = [c[pidx(x + 1, y, z)], c[pidx(x - 1, y, z)], c[pidx(x, y + 1, z)], c[pidx(x, y - 1, z)], c[pidx(x, y, z + 1)], c[pidx(x, y, z - 1)]].map(|n| n == 0);
                if !open.contains(&true) {
                    continue;
                }
                let g = base + IVec3::new(x as i32, y as i32, z as i32);
                let (lo, hi) = (r(g.z), r(g.z + 1));
                let mut e = [faces(m, seed, face, g.x, g.y, col(x, y), r(g.z - 1), lo, hi) & !(PL | ML), 0, 0, 0, 0];
                if d.bedding > 0.0 {
                    // each side's two vertical edges, low end first along the face (j on an i face, i on a j face)
                    let ends = [((x + 1, y), (x + 1, y + 1)), ((x, y), (x, y + 1)), ((x, y + 1), (x + 1, y + 1)), ((x, y), (x + 1, y))];
                    for (s, &((ax, ay), (bx, by))) in ends.iter().enumerate() {
                        if open[s] {
                            e[1 + s] = bed(m, corner(ax, ay), corner(bx, by), lo, hi);
                        }
                    }
                }
                if e != [0; 5] {
                    out.get_or_insert_with(|| Box::new([[0; 5]; P * P * P]))[pidx(x, y, z)] = e;
                }
            }
        }
    }
    out
}
