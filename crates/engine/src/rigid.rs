//! Rigid bodies of blocks (ADR 0226, prototypes/rigid-bodies): everything that moves as a solid thing. A body is its
//! own grid of 1 m blocks with an f64 pose (its centre of mass in shared coordinates, a quaternion), velocity and
//! spin; it falls by `World::gravity` and collides with the planet's cells and with other bodies. The server steps
//! them each tick (`Bodies::step`), saves them and sends them; debris at rest snaps back into the grid
//! (`Bodies::settle`).
//!
//! Contacts are points probed against a grid: a body's surface lattice corners and its convex edges' quarters
//! against the planet's cells (through `World::grid_at`, metres by the cell's own axes) and against other bodies'
//! grids, both ways; the planet's lattice corners against a body of 27 blocks or more. Sequential impulses, soft
//! contacts (Box2D v3's soft step), warm starting gated on an unchanged normal, speculative contacts, 4 iterations a
//! substep, deep pairs parted along their centres, sleeping, waking on approach only. A step parts the bodies into
//! islands that could touch within it (ADR 0449); each island takes 4 to 8 substeps, as many as its own fastest body
//! needs to move no more than a quarter block one. Deterministic: f64, ordered maps, a fixed order, the same on every
//! run.
//!
//! A loose stack (ADR 0341) is a body of one cell that is a dropped stack of items: its box `Loose::size` metres, its
//! mass its own, so stacks tumble, heap on each other, orbit and float as any body does. In a liquid every body is
//! held up by the weight of what it puts aside, slowed by a drag, and pushed down the surface's slope.
use crate::same::Same;
use crate::blocks::{AIR, BLOCKS};
use crate::world::{fold, Block, FxMap, World};
use glam::{DMat3, DQuat, DVec3, I64Vec3, IVec3};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

pub const DT: f64 = crate::phys::DT;
/// shortcut: one mass a block (a stone's, kg) until blocks carry a density (the meteorite's step adds them).
pub const BLOCK_KG: f64 = 2600.0;
const SLOP: f64 = 0.002;
const HERTZ: f64 = 30.0;
const ZETA: f64 = 10.0;
/// The soft contact's push out of an overlap at most, m/s.
const MAX_PUSH: f64 = 2.0;
/// A point this near a solid face is a speculative contact, m.
const MARGIN: f64 = 0.1;
/// A pair this deep in each other parts along its centres until clear (1 cm), m.
const DEEP: f64 = 0.08;
const MU: f64 = 0.6;
const ITERS: usize = 4;
const RELAX: usize = 3;
const SUBSTEPS: usize = 4;
/// The islands of a step grow by their fastest at most this many rounds (ADR 0449); past it every body is one.
const GROW_ROUNDS: usize = 8;
const SLEEP_V: f64 = 0.05;
/// Debris of more blocks than `HEAVY` comes to rest sooner, m/s: a wreck's hulls lean on each other and creak for a minute, and lie as blocks after.
const SLEEP_HEAVY: f64 = 0.6;
const HEAVY: usize = 64;

/// The speed under which heavy debris counts as at rest where the pull is `g`, m/s: less where that is weak, or a piece thrown up would fall asleep in the air at the
/// top of its way.
fn calm(g: f64) -> f64 {
    SLEEP_HEAVY.min(0.2 * g).max(SLEEP_V)
}
/// Debris touches with at most about this many points (ADR 0640, `breakup`): eight hulls of 2,000 each held the tick half a second.
const ROUGH: usize = 240;
const SLEEP_T: f64 = 0.5;
/// A body whose centre stayed this close (m) to where its still spell began, and turned less than CREEP_TURN
/// (radians) from it, is still too however it rocks: a block on a ledge buzzed at 0.1 m/s for a minute on the spot.
const CREEP: f64 = 0.02;
const CREEP_TURN: f64 = 0.02;
/// An awake body wakes the sleeper it touches from this speed on, m/s.
const WAKE_V: f64 = 0.1;
/// A loose stack that has been still for ROCK_T (s) only rocks on the spot, and wakes a sleeper from ROCK_V (m/s) on: the stacks
/// of a pile that buzzed at 0.2 m/s within a millimetre fell asleep one by one and woke each other for a minute. What
/// is pushed starts still, so for ROCK_T it passes the push on. Not a build: a long one tipping slowly is still by its
/// middle while its end drops from under a stack.
const ROCK_T: f64 = 0.1;
const ROCK_V: f64 = 0.5;
/// A body of this many blocks or more also has the planet's lattice corners probed against it (a ridge into a
/// ship's floor); smaller ones are held by their own points.
const WORLD_POINTS_FROM: usize = 27;
/// shortcut: the planet's corners are probed only when a body's box spans fewer lattice points than this; a larger
/// awake body relies on its own points, until a coarse tree of the ground's surface replaces the box scan.
const WORLD_POINTS_MAX: i64 = 20_000;
/// Bodies of a smaller radius, m, look for open air round them before their points are probed (`Ground::clear`).
const SMALL: f64 = 2.0;
/// A body's box holds at most this many cells (ADR 0226): a yard in orbit at its longest, with room round it.
pub const MAX_CELLS: usize = 1 << 19;
const DIRS: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
/// A body in a liquid loses this share of its speed and spin a second, all of it under. shortcut: a stand-in for
/// form drag (its speed's square) and the waves a bobbing body makes, not derived: at 8 a 20 cm log bobs out within
/// a second (its heave is about 13 rad/s on Terra) and iron sinks at about 2 m/s.
const LIQUID_DRAG: f64 = 8.0;
/// More loose stacks than this in the 3 m cube round one and it is of a crowd (`Bodies::crowd`, ADR 0474): it is poured
/// (`Bodies::pour`), not solved, however little they touch each other (`PACK`).
pub const CROWD: usize = 48;
/// Nor does the solver take an island whose stacks touch each other at more points than this: they lie in each other
/// (some 18 at one point do), and it is poured that step. A tick of them solved is some 9 ms in the test build: a dozen
/// mixed stacks tumble, a full pack let go at a death is poured (at 1,700 it took the whole tick, for a second).
const PACK: usize = 400;
/// A poured stack rests in a third of a cell a side (about 33 cm); this many fit in one.
const THIRD_HOLDS: u32 = 4;
/// How far over a build's reach its heap of stacks may go, m.
const HEAP: f64 = 8.0;
/// How fast a poured stack slides down its heap's side, m/s.
const SLIDE: f64 = 2.0;

/// A dropped stack as a body (ADR 0341): its box (m, along x, y, z; z its thin side lying flat) and mass (kg).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Loose {
    pub stack: crate::items::Stack,
    pub size: DVec3,
    pub kg: f64,
    /// Who threw it and the tick it may take it back from (0: anyone, now).
    pub wait: (u32, u64),
    /// The player whose death let it go (`mark_of` its name; 0 none): its death mark follows it.
    pub mark: u64,
}

/// The loose stacks a message or a save carried given to their bodies in `full` (`Bodies::loose`).
pub fn with_loose(full: &mut [Rigid], loose: &[(u32, Loose)]) {
    for b in full {
        if let Some(&(_, l)) = loose.iter().find(|(id, _)| *id == b.id) {
            (b.loose, b.shape) = (Some(l), None);
            b.shape();
        }
    }
}

/// One body. `cells` is x fastest, then y, then z, each a block id (`AIR` empty); its cell (x, y, z) spans
/// [x, x+1) and so on in the body's own coordinates, turned by `rot` about its centre of mass at `pos`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rigid {
    pub id: u32,
    pub dims: IVec3,
    pub cells: Vec<u16>,
    pub pos: DVec3,
    pub rot: DQuat,
    pub v: DVec3,
    pub w: DVec3,
    /// Snaps into the grid at rest (ejecta, broken ground); a build (a vehicle) sleeps instead.
    pub debris: bool,
    pub asleep: bool,
    pub idle: f64,
    #[serde(skip)]
    pub shape: Option<Shape>,
    /// Where and how turned the body was when its still spell began (`CREEP`). Not kept: a body loaded while it rocks
    /// on the spot starts its spell again on its next tick, so it may sleep up to SLEEP_T later than it would have.
    #[serde(skip)]
    pub rest: (DVec3, DQuat),
    /// A loose stack (ADR 0341); None: a body of blocks. Not in the body's own bytes (a save's tenth tail and the
    /// wire kept their layout): the server writes the loose apart, by id (`Bodies::loose`, `set_loose`).
    #[serde(skip)]
    pub loose: Option<Loose>,
    /// Whether the body was in a liquid when it fell asleep: a sleeping one wakes when that changes (`wake_wet`).
    #[serde(skip)]
    pub wet: bool,
}

/// Alike in everything kept (the shape is worked out again from the cells).
impl PartialEq for Rigid {
    fn eq(&self, o: &Rigid) -> bool {
        (self.id, self.dims, &self.cells, self.pos, self.rot, self.v, self.w, self.debris, self.asleep, self.idle, self.loose) == (o.id, o.dims, &o.cells, o.pos, o.rot, o.v, o.w, o.debris, o.asleep, o.idle, o.loose)
    }
}

/// What follows from a body's cells: rebuilt after loading (`Rigid::shape`).
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// The centre of mass in the body's cell coordinates.
    pub com: DVec3,
    pub inv_mass: f64,
    pub inv_ib: DMat3,
    pub radius: f64,
    pub points: Vec<DVec3>,
    pub count: usize,
    /// Its volume, m^3 (what it puts aside in a liquid).
    pub volume: f64,
    /// Whether it is a ship ([draft], `ship`): it has a cockpit.
    pub ship: bool,
    /// Its points thinned (`roughly`): a wreck's hull, which the ground's own corners are not asked about either.
    rough: bool,
}

impl Rigid {
    /// A body of `cells` (x fastest) with its centre of mass at `pos`, turned by `rot`, in no world yet (`Bodies::spawn` puts one there).
    pub fn new(id: u32, dims: IVec3, cells: Vec<u16>, pos: DVec3, rot: DQuat) -> Rigid {
        assert_eq!(cells.len(), (dims.x * dims.y * dims.z) as usize);
        assert!(cells.len() <= MAX_CELLS);
        let mut b = Rigid { id, dims, cells, pos, rot, v: DVec3::ZERO, w: DVec3::ZERO, debris: false, asleep: false, idle: 0.0, shape: None, rest: (pos, rot), loose: None, wet: false };
        b.shape();
        b
    }

    pub fn cell(&self, c: IVec3) -> u16 {
        if c.cmplt(IVec3::ZERO).any() || c.cmpge(self.dims).any() {
            return AIR;
        }
        self.cells[((c.z * self.dims.y + c.y) * self.dims.x + c.x) as usize]
    }

    /// Whether it is a ship with one standing at `l`, in its cells, aboard ([draft]): within its box, a block of it under the feet.
    pub fn aboard(&self, l: DVec3) -> bool {
        let c = (l + DVec3::Z * 0.05).floor().as_ivec3();
        self.shape.as_ref().is_some_and(|s| s.ship)
            && l.x > -0.3
            && l.y > -0.3
            && l.x < self.dims.x as f64 + 0.3
            && l.y < self.dims.y as f64 + 0.3
            && l.z < self.dims.z as f64 + 2.0
            && (0..=c.z).any(|z| (-1..=1).any(|x| (-1..=1).any(|y| self.solid(IVec3::new(c.x + x, c.y + y, z)))))
    }

    pub fn solid(&self, c: IVec3) -> bool {
        BLOCKS.solid(self.cell(c))
    }

    /// Metres a cell of its grid spans along its x, y and z: a block's 1, a loose stack's box.
    pub fn size(&self) -> DVec3 {
        self.loose.map_or(DVec3::ONE, |l| l.size)
    }

    /// Its thinnest side, m: how deep two bodies may be in each other before they part along their centres.
    fn thin(&self) -> f64 {
        self.size().min_element()
    }

    /// Its shape, worked out once.
    pub fn shape(&mut self) -> &Shape {
        if self.shape.is_none() {
            self.shape = Some(self.make_shape());
        }
        self.shape.as_ref().unwrap()
    }

    fn sh(&self) -> &Shape {
        self.shape.as_ref().expect("Bodies::step makes every shape first")
    }

    fn make_shape(&self) -> Shape {
        let d = self.dims;
        let (mut n, mut sum) = (0usize, DVec3::ZERO);
        for (row, cells) in self.cells.chunks_exact(d.x.max(1) as usize).enumerate() {
            let (y, z) = (row as i32 % d.y, row as i32 / d.y);
            for (x, _) in cells.iter().enumerate().filter(|c| BLOCKS.solid(*c.1)) {
                n += 1;
                sum += IVec3::new(x as i32, y, z).as_dvec3() + 0.5;
            }
        }
        let com = if n > 0 { sum / n as f64 } else { d.as_dvec3() / 2.0 };
        // (a wreck with the cockpit in it is only rubble, `breakup`)
        let ship = self.loose.is_none() && !self.debris && self.cells.iter().any(|m| crate::ship::has_floor(*m));
        // (a yard and a ship too big for the ground are moved by their own rules, never by the solver: no contact points, which are most of
        // their work; a boulder somebody put a cockpit on keeps them)
        if ship && (n > crate::ship::MOST || d.max_element() > crate::ship::LONGEST) {
            let corners = (0..8).map(|k| (IVec3::new(k & 1, k >> 1 & 1, k >> 2 & 1) * d).as_dvec3());
            let radius = corners.map(|c| c.distance(com)).fold(0.0, f64::max);
            let inv_mass = 1.0 / (n.max(1) as f64 * BLOCK_KG);
            return Shape { com, inv_mass, inv_ib: DMat3::IDENTITY * (inv_mass / (radius * radius).max(1.0)), radius, points: Vec::new(), count: n, volume: n as f64, ship: true, rough: false };
        }
        let mut ib = DMat3::ZERO;
        let mut points = Vec::new();
        let mut radius: f64 = 0.0;
        let axes = [IVec3::X, IVec3::Y, IVec3::Z];
        for z in 0..=d.z {
            for y in 0..=d.y {
                for x in 0..=d.x {
                    let l = IVec3::new(x, y, z);
                    if self.solid(l) {
                        let r = l.as_dvec3() + 0.5 - com;
                        ib += (DMat3::IDENTITY * (1.0 / 6.0 + r.dot(r)) - outer(r, r)) * BLOCK_KG;
                    }
                    let mut full = 0;
                    for k in 0..8 {
                        full += self.solid(l - IVec3::new(k & 1, (k >> 1) & 1, (k >> 2) & 1)) as i32;
                    }
                    if full > 0 && full < 8 {
                        radius = radius.max((l.as_dvec3() - com).length());
                        points.push(l.as_dvec3());
                    }
                    // a convex edge (one solid cell of its four) carries points at its quarters: two faces offset
                    // on each other touch at their overlap's corners, which corners alone would make a line
                    for (i, &a) in axes.iter().enumerate() {
                        if (l + a).cmpgt(d).any() {
                            continue;
                        }
                        let (u, v) = (axes[(i + 1) % 3], axes[(i + 2) % 3]);
                        if [IVec3::ZERO, -u, -v, -u - v].iter().filter(|&&o| self.solid(l + o)).count() == 1 {
                            for t in [0.25, 0.5, 0.75] {
                                points.push(l.as_dvec3() + a.as_dvec3() * t);
                            }
                        }
                    }
                }
            }
        }
        if let Some(l) = self.loose {
            // one box of its own size and mass, its points scaled by `to_world`
            let (s, m) = (l.size, l.kg);
            let ib = DMat3::from_diagonal(DVec3::new(s.y * s.y + s.z * s.z, s.x * s.x + s.z * s.z, s.x * s.x + s.y * s.y) * (m / 12.0));
            return Shape { com, inv_mass: 1.0 / m, inv_ib: ib.inverse(), radius: (s * 0.5).length(), points, count: n, volume: s.x * s.y * s.z, ship: false, rough: false };
        }
        let rough = self.debris && points.len() > ROUGH;
        if rough {
            points = roughly(points);
        }
        let mass = n.max(1) as f64 * BLOCK_KG;
        let inv_ib = if n > 0 { ib.inverse() } else { DMat3::IDENTITY / mass };
        Shape { com, inv_mass: 1.0 / mass, inv_ib, radius, points, count: n, volume: n as f64, ship, rough }
    }

    /// A point of the body's cell coordinates in shared coordinates.
    pub fn to_world(&self, p: DVec3) -> DVec3 {
        self.pos + self.rot * ((p - self.sh().com) * self.size())
    }

    /// How far its farthest cell is from its middle, m.
    pub fn reach(&self) -> f64 {
        self.sh().radius
    }

    /// A point in shared coordinates in the body's cell coordinates.
    pub fn to_local(&self, p: DVec3) -> DVec3 {
        self.rot.inverse() * (p - self.pos) / self.size() + self.sh().com
    }

    /// Sets cell `c` to block `m` (break: `AIR`; place outside the box grows it), other blocks staying put; the box and
    /// centre of mass move with it (bugs/2026-11-26_14-51-04). False when the box would pass `MAX_CELLS`.
    pub fn set_cell(&mut self, c: IVec3, m: u16) -> bool {
        let old_com = self.shape().com;
        let (lo, hi) = (c.min(IVec3::ZERO), (c + IVec3::ONE).max(self.dims));
        let dims = hi - lo;
        if (dims.x as i64 * dims.y as i64 * dims.z as i64) as usize > MAX_CELLS {
            return false;
        }
        if dims != self.dims {
            let mut cells = vec![AIR; (dims.x * dims.y * dims.z) as usize];
            for z in 0..self.dims.z {
                for y in 0..self.dims.y {
                    for x in 0..self.dims.x {
                        let n = IVec3::new(x, y, z) - lo;
                        cells[((n.z * dims.y + n.y) * dims.x + n.x) as usize] = self.cell(IVec3::new(x, y, z));
                    }
                }
            }
            (self.cells, self.dims) = (cells, dims);
        }
        let n = c - lo;
        self.cells[((n.z * dims.y + n.y) * dims.x + n.x) as usize] = m;
        self.shape = None;
        // a cell's world point stays: pos' + rot (q - lo - com') = pos + rot (q - com)
        let com = self.shape().com;
        self.pos += self.rot * (lo.as_dvec3() + com - old_com);
        (self.asleep, self.idle) = (false, 0.0);
        true
    }

    /// Many cells set at once, those outside its box left out, every block staying where it is: one look at its shape for all of them.
    pub fn set_cells(&mut self, set: impl IntoIterator<Item = (IVec3, u16)>) {
        let com = self.shape().com;
        for (c, m) in set {
            if c.cmpge(IVec3::ZERO).all() && c.cmplt(self.dims).all() {
                self.cells[((c.z * self.dims.y + c.y) * self.dims.x + c.x) as usize] = m;
            }
        }
        self.shape = None;
        let now = self.shape().com;
        self.pos += self.rot * (now - com);
    }

    /// Where a ray from `eye` along unit `dir` first meets a solid block of the body (or one the hand uses, a dial or an open door) within `reach` metres: the
    /// distance, that cell and the cell before it (the face it came through), by a walk along the grid.
    pub fn aim(&self, eye: DVec3, dir: DVec3, reach: f64) -> Option<(f64, IVec3, IVec3)> {
        let sh = self.shape.as_ref()?;
        if (self.pos - eye).length() > sh.radius + reach + 1.0 {
            return None;
        }
        // (d in cells a metre: the walk's distances stay metres along the ray)
        let (o, d) = (self.to_local(eye), self.rot.inverse() * dir / self.size());
        let mut c = o.floor().as_ivec3();
        let step = IVec3::new(d.x.signum() as i32, d.y.signum() as i32, d.z.signum() as i32);
        let next = |k: usize| {
            let (o, d, c) = (o[k], d[k], c[k] as f64);
            if d > 0.0 { (c + 1.0 - o) / d } else if d < 0.0 { (c - o) / d } else { f64::INFINITY }
        };
        let mut t = DVec3::new(next(0), next(1), next(2));
        let delta = DVec3::new(1.0 / d.x.abs(), 1.0 / d.y.abs(), 1.0 / d.z.abs());
        let used = |m: u16| BLOCKS.get(m).is_some_and(|d| d.dial.is_some() || d.opens.is_some());
        let (mut before, mut at) = (c, 0.0);
        while at <= reach {
            if self.solid(c) || used(self.cell(c)) {
                return Some((at, c, before));
            }
            before = c;
            let k = if t.x < t.y && t.x < t.z { 0 } else if t.y < t.z { 1 } else { 2 };
            at = t[k];
            t[k] += delta[k];
            c[k] += step[k];
        }
        None
    }

    fn inv_i(&self) -> DMat3 {
        let r = DMat3::from_quat(self.rot);
        r * self.sh().inv_ib * r.transpose()
    }
}

/// How body b lies in a liquid: the share of it under the surface (0 to 1, by its box's height along the pull and
/// the surface over its lowest point), the liquid's density (kg/m3) and the surface's slope (its fall a metre, along
/// the ground; zero where the water beside is not known).
/// shortcut: the box's height by its turned box, not its cells (a ship's share under is a box's); the liquid asked
/// at the box's lowest point alone.
/// Whether `p` is near a body whose ground is not loaded (within 64 m over its sea-level radius: under its tallest
/// land), where `Ground::probe` finds nothing to stand on.
fn unloaded_under(world: &World, p: DVec3) -> bool {
    let bi = world.nearest(p);
    !world.loaded(bi) && (p - world.bodies[bi].centre).length() < world.bodies[bi].radius + 64.0
}

fn wetted(world: &World, b: &Rigid) -> (f64, f64, DVec3) {
    // shortcut: only loose stacks feel a liquid; bodies of blocks (falls, lava bombs, ejecta) pass through it as
    // before ADR 0341 (a bomb landing in its lava splashes, it does not float). Give them buoyancy with its own tests.
    if b.loose.is_none() {
        return (0.0, 0.0, DVec3::ZERO);
    }
    let g = world.gravity(b.pos);
    let Some(up) = (-g).try_normalize() else { return (0.0, 0.0, DVec3::ZERO) };
    let half_box = b.dims.as_dvec3() * b.size() * 0.5;
    let half = (0..3).map(|k| (b.rot * DVec3::AXES[k]).dot(up).abs() * half_box[k]).sum::<f64>();
    let low = b.pos - up * half;
    let Some((top, kind)) = world.fluid_surface(low) else { return (0.0, 0.0, DVec3::ZERO) };
    let centre = world.bodies[world.nearest(low)].centre;
    let r_low = (low - centre).length();
    let under = ((top - r_low) / (2.0 * half).max(1e-6)).clamp(0.0, 1.0);
    let density = crate::fluids::FLUIDS.now().get(kind).density as f64;
    // the slope from the surface half a metre either side, each way along the ground
    let (t1, t2) = up.any_orthonormal_pair();
    let at = |d: DVec3| world.fluid_surface(low + d).map(|s| s.0);
    let fall = |t: DVec3| match (at(t * 0.5), at(-t * 0.5)) {
        (Some(a), Some(b)) => (b - a) * t,
        _ => DVec3::ZERO,
    };
    (under, density, fall(t1) + fall(t2))
}

/// What the world does to an awake body in `h` seconds, contacts apart: its weight, the liquid it is in, a gas body's
/// air.
fn pull(b: &mut Rigid, world: &World, h: f64) {
    let g = world.gravity(b.pos);
    b.v += g * h;
    // in a liquid: held up by the weight of what it puts aside, slowed, and pushed down the surface
    let (under, density, slope) = wetted(world, b);
    if under > 0.0 {
        let sh = b.sh();
        b.v -= g * (density * sh.volume * under * sh.inv_mass) * h;
        b.v += slope * g.length() * under * h;
        let keep = 1.0 / (1.0 + LIQUID_DRAG * under * h);
        (b.v, b.w) = (b.v * keep, b.w * keep);
    }
    in_gas(b, world, h);
    // a geyser throws a loose stack as it does an ape
    if b.loose.is_some() {
        if let Some((j, r)) = world.jet_at(b.pos) {
            b.v = j.throw(r, b.v, world.time, h);
        }
    }
}

/// A gas body's air (deep.rs) brakes a loose stack that falls through it and carries it along; its floor holds it up.
fn in_gas(b: &mut Rigid, world: &World, h: f64) {
    if b.loose.is_none() {
        return;
    }
    let i = world.nearest(b.pos);
    let body = &world.bodies[i];
    if !body.gas {
        return;
    }
    if let Some(air) = world.deep_at(b.pos) {
        b.v = air.brakes_stack(b.v, h);
    }
    let d = b.pos - body.centre;
    let top = world.gas_floor(i) + b.sh().radius;
    if d.length() < top {
        let up = d.normalize_or(DVec3::Z);
        b.pos = body.centre + up * top;
        b.v -= up * b.v.dot(up).min(0.0);
    }
}

/// Whether either body's centre is in a solid cell of the other: such a pair is deep at any shallow face depth
/// (bugs/2026-12-09_19-45-46: two alike at one point touch both ways and never part).
fn inside(a: &Rigid, b: &Rigid) -> bool {
    let at = |x: &Rigid, p: DVec3| x.solid(x.to_local(p).floor().as_ivec3());
    at(b, a.pos) || at(a, b.pos)
}

/// For a contact where a loose stack's middle is in a solid cell of a build: the push and its depth out through the
/// build's side most up (by the planet), not the nearest face, which for a stack low in a deck is the bottom. None when
/// the build comes down on the stack or the way up is much longer.
fn up_out(world: &World, a: &Rigid, b: &Rigid, p: DVec3) -> Option<(DVec3, f64)> {
    let (s, k, sign) = match (a.loose.is_some(), b.loose.is_some()) {
        (true, false) => (a, b, 1.0),
        (false, true) => (b, a, -1.0),
        _ => return None,
    };
    let c = k.to_local(s.pos).floor().as_ivec3();
    if !k.solid(c) {
        return None;
    }
    let up = (s.pos - world.bodies[world.nearest(s.pos)].centre).normalize_or(DVec3::Z);
    if (k.v + k.w.cross(s.pos - k.pos) - s.v).dot(up) < -0.5 {
        return None;
    }
    let d = DIRS.into_iter().max_by(|x, y| (k.rot * x.as_dvec3()).dot(up).total_cmp(&(k.rot * y.as_dvec3()).dot(up)))?;
    let mut top = c;
    while k.solid(top) {
        top += d;
    }
    // (the face between the last solid cell and the open one over it)
    let face = top.as_dvec3() + 0.5 - d.as_dvec3() * 0.5;
    let lc = k.to_local(s.pos);
    let f = lc - c.as_dvec3();
    let near = DIRS.into_iter().filter(|&e| !k.solid(c + e)).map(|e| unit_face(f, e)).fold(f64::MAX, f64::min);
    if (face - lc).dot(d.as_dvec3()) > near + 0.5 {
        return None;
    }
    Some((k.rot * d.as_dvec3() * sign, (face - k.to_local(p)).dot(d.as_dvec3())))
}

/// The way a deep pair whose centres are one point parts: a direction by the two ids (splitmix64), so a heap spreads.
/// No trigonometry: sqrt is exact, so a recording replays on any platform's libm.
fn apart(a: u32, b: u32) -> DVec3 {
    let mut z = (a as u64) << 32 | b as u64;
    let mut next = || {
        z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((x ^ (x >> 31)) >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    };
    DVec3::new(next(), next(), next()).try_normalize().unwrap_or(DVec3::Z)
}

/// The third of a cell a side that `p` is in: its body, face and thirds along i, j and up.
type Third = (usize, usize, IVec3);
fn third(world: &World, p: DVec3) -> Third {
    let (bi, face, g) = world.grid_at(p);
    (bi, face, (g * 3.0).floor().as_ivec3())
}

/// The four thirds beside one. (Not the corners: one sliding to a corner is in a side's third on its way, and may go
/// round for ever.)
const BESIDE: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
/// The metre boxes up to `by` off `m` each way, with its own.
fn around(m: I64Vec3, by: i64) -> impl Iterator<Item = I64Vec3> {
    let n = 2 * by + 1;
    (0..n * n * n).map(move |k| m + I64Vec3::new(k % n - by, (k / n) % n - by, k / (n * n) - by))
}

fn outer(a: DVec3, b: DVec3) -> DMat3 {
    DMat3::from_cols(a * b.x, a * b.y, a * b.z)
}

/// A grid's way out from a point in it: the nearest open face (outward normal, depth), or within MARGIN of a solid
/// face a gap (negative depth). `to_face(d)` is the distance to the cell's face toward d in the grid's units.
fn face_probe(solid: &dyn Fn(IVec3) -> bool, c: IVec3, to_face: &dyn Fn(IVec3) -> f64, near: bool) -> Option<(IVec3, f64)> {
    let mut best: Option<(IVec3, f64)> = None;
    if solid(c) {
        for d in DIRS {
            if !solid(c + d) {
                let depth = to_face(d);
                if best.is_none_or(|b| depth < b.1) {
                    best = Some((d, depth));
                }
            }
        }
    } else if near {
        for d in DIRS {
            let gap = to_face(d);
            if gap < MARGIN && solid(c + d) && best.is_none_or(|b| -gap > b.1) {
                best = Some((-d, -gap));
            }
        }
    }
    best
}

/// A body's grid probed at local point p.
fn probe_body(b: &Rigid, p: DVec3) -> Option<(DVec3, f64)> {
    let c = p.floor().as_ivec3();
    let f = p - c.as_dvec3();
    // metres: a loose stack's cell is its box
    let s = b.size();
    let to_face = |d: IVec3| unit_face(f, d) * if d.x != 0 { s.x } else if d.y != 0 { s.y } else { s.z };
    face_probe(&|c| b.solid(c), c, &to_face, true).map(|(d, depth)| (b.rot * d.as_dvec3(), depth))
}

/// The face of stack `b` that stack `a` is least far in by, whichever way it is turned: every point of `a` in `b` is
/// pushed out there. By its own nearest face each would be pushed aside where two lie flush, and none up. None where
/// either is a body of blocks.
fn least_in(a: &Rigid, b: &Rigid) -> Option<IVec3> {
    let (ha, hb) = (a.loose?.size * 0.5, b.loose?.size * 0.5);
    let turn = b.rot.inverse();
    let at = turn * (a.pos - b.pos);
    // (how far `a` reaches from its middle along each of `b`'s axes)
    let far = DVec3::AXES.into_iter().zip(ha.to_array()).map(|(e, h)| (turn * (a.rot * e)).abs() * h).sum::<DVec3>();
    DIRS.into_iter().map(|d| (d, d.as_dvec3().abs().dot(hb + far) - d.as_dvec3().dot(at))).min_by(|x, y| x.1.total_cmp(&y.1)).map(|x| x.0)
}

/// `probe_body` for a point of a stack in stack `b`, out through `face` (`least_in`); last its depth by its own nearest
/// face (`Raw::near`).
fn probe_pair(b: &Rigid, p: DVec3, face: Option<IVec3>) -> Option<(DVec3, f64, f64)> {
    let (n, near) = probe_body(b, p)?;
    let Some(d) = face.filter(|_| near > 0.0) else { return Some((n, near, near)) };
    Some((b.rot * d.as_dvec3(), unit_face(p - p.floor(), d) * d.as_dvec3().abs().dot(b.size()), near))
}

fn unit_face(f: DVec3, d: IVec3) -> f64 {
    match d {
        IVec3::X => 1.0 - f.x,
        IVec3::NEG_X => f.x,
        IVec3::Y => 1.0 - f.y,
        IVec3::NEG_Y => f.y,
        IVec3::Z => 1.0 - f.z,
        _ => f.z,
    }
}

/// The planet's cells as the solver asks them: solidity cached for one tick (the ground does not change between
/// substeps), and the grid's axes in metres at a point.
pub struct Ground<'a> {
    pub world: &'a World,
    cache: RefCell<FxMap<Block, bool>>,
}

impl<'a> Ground<'a> {
    pub fn new(world: &'a World) -> Ground<'a> {
        Ground { world, cache: RefCell::new(FxMap::default()) }
    }

    /// Whether cell (face, i, j, layer) of body `bi` is solid; columns past the face's edge fold onto its neighbour,
    /// layers under 0 are solid.
    pub fn solid(&self, bi: usize, face: usize, c: IVec3) -> bool {
        if c.z < 0 {
            return true;
        }
        let n = self.world.bodies[bi].n;
        let (f, i, j) = fold(face, c.x, c.y, n);
        let b = Block { body: bi as u16, face: f as u8, pos: IVec3::new(i, j, c.z) };
        if let Some(&s) = self.cache.borrow().get(&b) {
            return s;
        }
        let s = BLOCKS.solid(self.world.block(b));
        self.cache.borrow_mut().insert(b, s);
        s
    }

    /// Shared coordinates of grid point g (columns i, j and layer, with fractions) on body bi's face.
    pub fn at(&self, bi: usize, face: usize, g: DVec3) -> DVec3 {
        let b = &self.world.bodies[bi];
        b.centre + b.dir(face, g.x, g.y) * b.layer_r(g.z)
    }

    /// The grid's three axes at g, metres a cell: along i, along j, up a layer.
    pub fn axes(&self, bi: usize, face: usize, g: DVec3) -> [DVec3; 3] {
        let h = 0.01;
        [DVec3::X, DVec3::Y, DVec3::Z].map(|e| (self.at(bi, face, g + e * h) - self.at(bi, face, g - e * h)) / (2.0 * h))
    }

    /// Whether no point within `r` metres of `p` is in or beside solid ground: `probe` finds nothing at any of them.
    fn clear(&self, p: DVec3, r: f64) -> bool {
        let (bi, face, g) = self.world.grid_at(p);
        if self.world.bodies[bi].gas || !self.world.loaded(bi) {
            return true;
        }
        // (near a cube's corner the columns narrow and lean within the body's own width, so no box of them is sure to hold it, and there
        // are more of them than it has points)
        let (n, m) = (self.world.bodies[bi].n as f64, (self.world.bodies[bi].n / 16).min(128) as f64);
        if g.x.min(n - g.x) < m && g.y.min(n - g.y) < m {
            return false;
        }
        // (in the grid's units, each axis by itself, as the old grid's lean; twice the margin, for its bend over so small a way)
        let [x, y, z] = self.axes(bi, face, g);
        let lean = DMat3::from_cols(x, y, z).inverse().transpose();
        let r = DVec3::new(lean.x_axis.length(), lean.y_axis.length(), lean.z_axis.length()) * r + 2.0 * MARGIN;
        let (lo, hi) = ((g - r).floor().as_ivec3(), (g + r).floor().as_ivec3());
        // (from below: what is near lies there)
        (lo.z..=hi.z).all(|z| (lo.y..=hi.y).all(|y| (lo.x..=hi.x).all(|x| !self.solid(bi, face, IVec3::new(x, y, z)))))
    }

    /// Where world point p leaves the planet's solid: the outward normal and the depth in metres, or a speculative
    /// gap (negative). A point deep in rock with no open face beside it escapes up to the first open cell (4 at
    /// most), so nothing falls through the ground.
    pub fn probe(&self, p: DVec3) -> Option<(DVec3, f64)> {
        let (bi, face, g) = self.world.grid_at(p);
        if self.world.bodies[bi].gas || !self.world.loaded(bi) {
            return None;
        }
        let c = g.floor().as_ivec3();
        let f = g - c.as_dvec3();
        let solid = |d: IVec3| self.solid(bi, face, d);
        // grid units first: only a hit asks for the axes
        let (d, units) = match face_probe(&solid, c, &|d| unit_face(f, d), true) {
            Some(x) => x,
            None if solid(c) => {
                let k = (1..=4).find(|&k| !solid(c + IVec3::Z * k))?;
                (IVec3::Z, k as f64 - f.z)
            }
            None => return None,
        };
        let ax = self.axes(bi, face, g);
        let a = match d {
            IVec3::X | IVec3::NEG_X => ax[0],
            IVec3::Y | IVec3::NEG_Y => ax[1],
            _ => ax[2],
        };
        let sign = (d.x + d.y + d.z) as f64;
        Some((a.normalize() * sign, units * a.length()))
    }
}

type Key = (u32, u32, u8, u64);
/// What the contacts carry from step to step (`Bodies::contacts`): the warm starts and the pairs held apart deep.
pub type Contacts = (Vec<(Key, (DVec3, f64, [f64; 2]))>, Vec<(u32, u32)>);
const WORLD: u32 = u32::MAX;

struct Raw {
    a: usize,
    b: Option<usize>,
    p: DVec3,
    n: DVec3,
    depth: f64,
    /// Its depth by the point's own nearest face, m: what `Bodies::packed` goes by.
    near: f64,
    key: Key,
}

struct Contact {
    a: usize,
    b: Option<usize>,
    n: DVec3,
    depth: f64,
    key: Key,
    ra: DVec3,
    rb: DVec3,
    t: [DVec3; 2],
    kn: f64,
    kt: [f64; 2],
    ln: f64,
    lt: [f64; 2],
    /// The speed of the ground it touches (a conveyor's belt).
    top: DVec3,
}

/// Every body of the world, in id order.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Bodies {
    pub list: Vec<Rigid>,
    pub next: u32,
    #[serde(skip)]
    warm: BTreeMap<Key, (DVec3, f64, [f64; 2])>,
    /// The pairs parting along their centres, and (id, id) a stack once poured: it stays so, lying or not.
    #[serde(skip)]
    deep: BTreeSet<(u32, u32)>,
    /// Bodies made since the last `take_news` (sent whole), and gone (snapped, removed).
    #[serde(skip)]
    pub born: Vec<u32>,
    #[serde(skip)]
    pub gone: Vec<u32>,
    /// How many contacts the last tick's substeps solved: the solver's load, the same on every run.
    #[serde(skip)]
    pub contacts_made: u64,
    /// Within a step: the bodies of a crowd its islands leave out, by index (empty: none). Empty between steps.
    #[serde(skip)]
    out: Vec<bool>,
    /// Whether the crowds' sleepers were asked what holds them (`rouse`) since a body was taken, the ground changed or
    /// a build began or ceased to move (`moving` of them did). Not kept: asking again changes nothing.
    #[serde(skip)]
    settled: bool,
    #[serde(skip)]
    moving: usize,
    /// The sleepers a build under way took along in the last tick (`riders`): their poses are news though they sleep.
    #[serde(skip)]
    pub carried: BTreeSet<u32>,
    /// The ships in flight ([draft], `ship`): who is in one stands on its floor (`deck`), whatever pulls outside.
    #[serde(skip)]
    pub decks: Vec<u32>,
    /// The single cells set since the last `take_cells`, in order: a big build is not told whole for each block.
    #[serde(skip)]
    pub set: Vec<(u32, IVec3, u16)>,
}

/// Alike in all but a step's own notes (its load, what it left out, what `rouse` need not ask again).
impl PartialEq for Bodies {
    fn eq(&self, o: &Bodies) -> bool {
        (&self.list, self.next, &self.warm, &self.deep, &self.born, &self.gone) == (&o.list, o.next, &o.warm, &o.deep, &o.born, &o.gone)
    }
}

/// Some `ROUGH` of `points`: the farthest each way, on which a body lies, and the rest picked evenly.
fn roughly(points: Vec<DVec3>) -> Vec<DVec3> {
    let ways = (0..27).filter(|k| *k != 13).map(|k| IVec3::new(k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1).as_dvec3());
    let mut keep: BTreeSet<usize> = ways.filter_map(|w| (0..points.len()).max_by(|a, b| points[*a].dot(w).total_cmp(&points[*b].dot(w)))).collect();
    keep.extend((0..points.len()).step_by(points.len().div_ceil(ROUGH - 26)));
    keep.into_iter().map(|k| points[k]).collect()
}

impl Bodies {
    /// A new body of `cells` (x fastest) with its centre of mass at `pos`, turned by `rot`; its id.
    pub fn spawn(&mut self, dims: IVec3, cells: Vec<u16>, pos: DVec3, rot: DQuat, debris: bool) -> u32 {
        let id = self.next;
        self.next += 1;
        self.list.push(Rigid { debris, ..Rigid::new(id, dims, cells, pos, rot) });
        self.born.push(id);
        id
    }

    /// A loose stack (ADR 0341) let go with its middle at `pos`, turned by `rot`, moving at `v` and spinning at `w`;
    /// its id. Its one cell is its look's block when that is solid, else stone (it only says the cell is solid).
    pub fn spawn_loose(&mut self, l: Loose, pos: DVec3, rot: DQuat, v: DVec3, w: DVec3) -> u32 {
        let look = crate::items::ITEMS.look(l.stack.item);
        let m = if BLOCKS.solid(look) { look } else { BLOCKS.id("stone") };
        let id = self.spawn(IVec3::ONE, vec![m], pos, rot, false);
        let b = self.list.last_mut().expect("just spawned");
        (b.loose, b.v, b.w, b.shape) = (Some(l), v, w, None);
        b.shape();
        id
    }

    /// Every loose stack's (id, loose), in id order: what a save and the wire carry beside the bodies.
    pub fn loose(&self) -> Vec<(u32, Loose)> {
        self.list.iter().filter_map(|b| Some((b.id, b.loose?))).collect()
    }

    /// The sleeping bodies that fell asleep in a liquid (`Rigid::wet`), in id order: what a save keeps of it, so a
    /// loaded world wakes the same ones the running one does.
    pub fn wet(&self) -> Vec<u32> {
        self.list.iter().filter(|b| b.wet).map(|b| b.id).collect()
    }

    /// The contacts' state a step carries to the next (warm starts, deep pairs): a save keeps it, so a loaded
    /// server's bodies go on as the running one's do (a heap of loose stacks is awake for seconds, ADR 0341).
    pub fn contacts(&self) -> Contacts {
        (self.warm.iter().map(|(k, v)| (*k, *v)).collect(), self.deep.iter().copied().collect())
    }

    pub fn set_contacts(&mut self, (warm, deep): Contacts) {
        (self.warm, self.deep) = (warm.into_iter().collect(), deep.into_iter().collect());
    }

    /// The bodies a save kept as fallen asleep in a liquid (`wet`).
    pub fn set_wet(&mut self, ids: &[u32]) {
        for b in self.list.iter_mut() {
            b.wet = ids.contains(&b.id);
        }
    }

    /// The loose stacks a save or the wire carried, given back to their bodies (`loose`).
    pub fn set_loose(&mut self, all: &[(u32, Loose)]) {
        for &(id, l) in all {
            if let Some(b) = self.list.iter_mut().find(|b| b.id == id) {
                (b.loose, b.shape) = (Some(l), None);
                b.shape();
            }
        }
    }

    /// Wakes every sleeping body within `r` m of `at`: the ground under them went without a block changed (a scar).
    pub fn wake_round(&mut self, at: DVec3, r: f64) {
        for b in self.list.iter_mut().filter(|b| b.asleep && b.pos.distance(at) < r) {
            (b.asleep, b.idle, self.settled) = (false, 0.0, false);
        }
    }

    /// Wakes every sleeping body whose being in a liquid changed since it fell asleep (a flood came, its water
    /// drained). The server asks it once a second: it asks the water of every sleeping body.
    pub fn wake_wet(&mut self, world: &World) {
        // (at a body whose ground is not in, its liquids are not either: left asleep)
        for b in self.list.iter_mut().filter(|b| b.asleep && !unloaded_under(world, b.pos)) {
            if b.shape.is_none() {
                b.shape();
            }
            if (wetted(world, b).0 > 0.0) != b.wet {
                (b.asleep, b.idle, self.settled) = (false, 0.0, false);
            }
        }
    }

    /// Wakes the loose stacks asleep where a geyser blows now, to be thrown. The server asks it once a second.
    pub fn wake_blown(&mut self, world: &World) {
        for b in self.list.iter_mut().filter(|b| b.asleep && b.loose.is_some() && world.jet_at(b.pos).is_some()) {
            (b.asleep, b.idle, self.settled) = (false, 0.0, false);
        }
    }

    pub fn get(&self, id: u32) -> Option<&Rigid> {
        self.index(id).map(|k| &self.list[k])
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Rigid> {
        self.index(id).map(|k| &mut self.list[k])
    }

    fn index(&self, id: u32) -> Option<usize> {
        // (in id order but for a tick's ejecta put back at the end: those are looked for one by one)
        self.list.binary_search_by_key(&id, |b| b.id).ok().or_else(|| self.list.iter().position(|b| b.id == id))
    }

    pub fn awake(&self) -> usize {
        self.list.iter().filter(|b| !b.asleep).count()
    }

    /// One server tick of the world's time (1 / `TICK_HZ` s): as many steps of `DT` as it holds.
    pub fn tick(&mut self, world: &World) {
        self.contacts_made = 0;
        self.carried.clear();
        for _ in 0..(1.0 / (crate::net::TICK_HZ * DT)).round() as usize {
            self.step(world);
        }
    }

    /// One step (`DT`): every awake body falls, collides and moves; bodies at rest long enough fall asleep.
    pub fn step(&mut self, world: &World) {
        if self.settled && self.moving == 0 && self.list.iter().all(|b| b.asleep) {
            return;
        }
        for b in &mut self.list {
            b.shape();
        }
        let ground = Ground::new(world);
        self.out = self.crowd();
        // (one poured stays poured: solved again half way it would part, be poured again, and never rest, and one that
        // lies is held by the rule it lies by, `rouse`)
        for (i, _) in self.list.iter().enumerate().filter(|(_, b)| b.loose.is_some() && self.deep.contains(&(b.id, b.id))) {
            self.out.resize(self.list.len(), false);
            self.out[i] = true;
        }
        self.rouse(&ground);
        if self.list.iter().all(|b| b.asleep) {
            self.out = Vec::new();
            return;
        }
        // a loose stack at a body whose ground is not in yet (Luna before anyone goes) would fall through it: held
        // where it is, its motion kept, until the ground comes in (ADR 0341 review)
        let held: Vec<(usize, DVec3, DQuat, DVec3, DVec3)> = self.list.iter().enumerate().filter(|(_, b)| !b.asleep && b.loose.is_some() && unloaded_under(world, b.pos)).map(|(i, b)| (i, b.pos, b.rot, b.v, b.w)).collect();
        // each island of bodies that could touch takes the substeps its own fastest needs (ADR 0449); no contact
        // spans two, so none is solved at two rates
        let mut islands = self.islands(world);
        // a crowd's stacks are poured and touch nothing; so are an island's that lie in each other, however few
        let (mut packed, mut first): (Vec<usize>, Vec<Option<Vec<Raw>>>) = (Vec::new(), Vec::new());
        for (m, _) in &islands {
            let (over, raw) = self.packed(&ground, m);
            if over {
                packed.extend(m.iter().filter(|&&i| self.list[i].loose.is_some()));
            }
            first.push(raw);
        }
        if !packed.is_empty() {
            self.out.resize(self.list.len(), false);
            packed.iter().for_each(|&i| self.out[i] = true);
            self.settled = false;
            self.rouse(&ground);
            (islands, first) = (self.islands(world), Vec::new());
        }
        self.pour(&ground, &held);
        let riders = self.riders(world);
        let was: BTreeMap<usize, (DVec3, DQuat)> = riders.iter().map(|&(_, k)| (k, (self.list[k].pos, self.list[k].rot))).collect();
        let mut stepped: Vec<u32> = islands.iter().flat_map(|(m, _)| m.iter().map(|&i| self.list[i].id)).collect();
        stepped.sort_unstable();
        // (a pair no island steps is apart: dropped, as a substep over every body did)
        let list = &self.list;
        self.deep.retain(|k| stepped.binary_search(&k.0).is_ok() || k.0 == k.1 && list.binary_search_by_key(&k.0, |b| b.id).is_ok());
        self.deep.extend(self.list.iter().zip(&self.out).filter(|(b, o)| **o && !b.asleep).map(|(b, _)| (b.id, b.id)));
        let old = std::mem::take(&mut self.warm);
        let n = self.list.len();
        let (mut inv, mut vel) = (vec![(0.0, DMat3::ZERO); n], vec![(DVec3::ZERO, DVec3::ZERO); n]);
        first.resize_with(islands.len(), || None);
        for ((m, subs), mut first) in islands.iter().zip(first) {
            let mut ids: Vec<u32> = m.iter().map(|&i| self.list[i].id).collect();
            ids.sort_unstable();
            let mut warm = None;
            for _ in 0..*subs {
                warm = Some(self.substep(&ground, DT / *subs as f64, m, &ids, warm.as_ref().unwrap_or(&old), &mut inv, &mut vel, first.take()));
            }
            self.warm.extend(warm.into_iter().flatten());
        }
        // what lies on a build goes where it went
        for (i, k) in riders {
            let ((pos, rot), to) = (was[&k], &self.list[k]);
            let turn = to.rot * rot.inverse();
            let p = to.pos + turn * (self.list[i].pos - pos);
            if (pos, rot) != (to.pos, to.rot) && !self.solid_at(&ground, &[], p) {
                let b = &mut self.list[i];
                (b.pos, b.rot) = (p, (turn * b.rot).normalize());
                if b.asleep {
                    self.carried.insert(b.id);
                }
            }
        }
        self.out = Vec::new();
        for &(i, pos, rot, v, w) in &held {
            let b = &mut self.list[i];
            (b.pos, b.rot, b.v, b.w) = (pos, rot, v, w);
        }
        for (i, b) in self.list.iter_mut().enumerate() {
            // (one held is not at rest: asleep it would hang in the air once its ground is in)
            if b.asleep || held.iter().any(|h| h.0 == i) {
                continue;
            }
            let still = if b.debris && b.sh().count > HEAVY { calm(world.gravity(b.pos).length()) } else { SLEEP_V };
            let slow = b.v.length() < still && b.w.length() * b.sh().radius.max(if b.loose.is_some() { 0.0 } else { 0.5 }) < still;
            let on_the_spot = b.pos.distance(b.rest.0) < CREEP && crate::same::angle_turned(b.rot, b.rest.1) < CREEP_TURN;
            if slow || on_the_spot {
                b.idle += DT;
                if b.idle > SLEEP_T {
                    b.asleep = true;
                    b.v = DVec3::ZERO;
                    b.w = DVec3::ZERO;
                    b.wet = wetted(world, b).0 > 0.0;
                }
            } else {
                (b.idle, b.rest) = (0.0, (b.pos, b.rot));
            }
        }
    }

    /// The metre box of shared space body `b` is in.
    fn metre(b: &Rigid) -> I64Vec3 {
        b.pos.floor().as_i64vec3()
    }

    /// Which bodies are a crowd's loose stacks: within two metre boxes of one that has over `CROWD`, at rest or not, in
    /// the 27 boxes round it. Empty with no crowd; worked from positions, so a loaded world goes on alike.
    fn crowd(&self) -> Vec<bool> {
        let (mut boxes, mut big): (FxMap<I64Vec3, usize>, FxMap<I64Vec3, usize>) = Default::default();
        for b in self.list.iter().filter(|b| b.loose.is_some()) {
            let m = Self::metre(b);
            *boxes.entry(m).or_default() += 1;
            *big.entry(m.div_euclid(I64Vec3::splat(4))).or_default() += 1;
        }
        let over = |of: &FxMap<I64Vec3, usize>, m: I64Vec3| around(m, 1).filter_map(|k| of.get(&k)).sum::<usize>() > CROWD;
        // (boxes of 4 m first: a field of stacks lying apart asks no more)
        big = big.iter().filter(|x| over(&big, *x.0)).map(|(&m, &n)| (m, n)).collect();
        let full: Vec<I64Vec3> = boxes.keys().copied().filter(|m| big.contains_key(&m.div_euclid(I64Vec3::splat(4))) && over(&boxes, *m)).collect();
        if full.is_empty() {
            return Vec::new();
        }
        let wide: FxMap<I64Vec3, ()> = full.into_iter().flat_map(|m| around(m, 2)).map(|m| (m, ())).collect();
        self.list.iter().map(|b| b.loose.is_some() && wide.contains_key(&Self::metre(b))).collect()
    }

    /// Whether island `m`'s stacks touch each other at more than `PACK` points or are deep in each other, and the
    /// contacts it looked at, which are its first substep's.
    fn packed(&self, ground: &Ground, m: &[usize]) -> (bool, Option<Vec<Raw>>) {
        let loose = |i: usize| self.list[i].loose.is_some();
        let n = m.iter().filter(|&&i| loose(i)).count();
        if n <= 6 {
            return (false, None);
        }
        let mut touching = 0;
        let mut inside: BTreeSet<(usize, usize)> = BTreeSet::new();
        let raw = self.gather(ground, m);
        for r in &raw {
            let Some(b) = r.b.filter(|&b| loose(r.a) && loose(b)) else { continue };
            touching += 1;
            if r.near > DEEP.min(0.5 * self.list[r.a].thin().min(self.list[b].thin())) {
                inside.insert((r.a, b));
            }
        }
        // (a gas body's floor moves a stack before it is asked, `in_gas`)
        let gas = ground.world.bodies[ground.world.nearest(self.list[m[0]].pos)].gas;
        (touching > PACK || inside.len() > n, (!gas).then_some(raw))
    }

    /// The poured stacks lying or sliding on an awake build, or on stacks that do, each with its build: lowest first,
    /// one is of the build its middle is over or of a lower stack close by, unless the ground is right under it.
    fn riders(&self, world: &World) -> Vec<(usize, usize)> {
        let movers: Vec<usize> = (0..self.list.len()).filter(|&k| self.list[k].loose.is_none() && !self.list[k].asleep).collect();
        let near = |i: usize| movers.iter().any(|&k| self.list[k].pos.distance(self.list[i].pos) < self.list[k].sh().radius + HEAP);
        let mut all: Vec<(f64, usize, DVec3)> = (0..self.out.len())
            .filter(|&i| self.out[i] && near(i))
            .map(|i| {
                let d = self.list[i].pos - world.bodies[world.nearest(self.list[i].pos)].centre;
                (d.length(), i, d.normalize_or(DVec3::Z))
            })
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut on: FxMap<I64Vec3, Vec<(usize, usize, f64)>> = FxMap::default();
        let mut out = Vec::new();
        for (h, i, up) in all {
            let p = self.list[i].pos;
            let under = |k: &usize| (1..=4).any(|n| self.in_build(&[*k], p - up * (n as f64 * 0.1)));
            let cell = (p * 2.0).floor().as_i64vec3();
            let by = movers.iter().copied().find(under).or_else(|| {
                if BLOCKS.solid(world.block(world.block_at(p - up * 0.35))) {
                    return None;
                }
                let close = |&&(j, _, at): &&(usize, usize, f64)| at < h - 0.01 && self.list[j].pos.distance(p) < 0.5;
                around(cell, 1).filter_map(|c| on.get(&c)).flatten().find(close).map(|x| x.1)
            });
            if let Some(k) = by {
                on.entry(cell).or_default().push((i, k, h));
                out.push((i, k));
            }
        }
        out
    }

    /// Whether `p` is in a solid cell of the ground or of body `k` of `builds`.
    fn solid_at(&self, ground: &Ground, builds: &[usize], p: DVec3) -> bool {
        let (bi, face, g) = ground.world.grid_at(p);
        (!ground.world.bodies[bi].gas && ground.world.loaded(bi) && ground.solid(bi, face, g.floor().as_ivec3())) || self.in_build(builds, p)
    }

    fn in_build(&self, builds: &[usize], p: DVec3) -> bool {
        builds.iter().map(|&k| &self.list[k]).any(|b| p.distance_squared(b.pos) < b.sh().radius.powi_same(2) && b.solid(b.to_local(p).floor().as_ivec3()))
    }

    /// How many loose stacks lie at rest in each third.
    fn rests(&self, world: &World) -> FxMap<Third, u32> {
        let mut rest = FxMap::default();
        for b in self.list.iter().filter(|b| b.asleep && b.loose.is_some()) {
            *rest.entry(third(world, b.pos)).or_default() += 1;
        }
        rest
    }

    /// Wakes the poured sleepers (`out`) nothing holds up any more, by the rule they lie by (`pour`) or as a build under
    /// way carries them (`riders`), and those in rock or a build: `pour` takes them up out of it. Asked while a build moves near one, and once after a body was taken or woke or the ground
    /// changed: whatever took what they lay on.
    fn rouse(&mut self, ground: &Ground) {
        let movers: Vec<usize> = (0..self.list.len()).filter(|&k| self.list[k].loose.is_none() && !self.list[k].asleep).collect();
        if std::mem::replace(&mut self.moving, movers.len()) != movers.len() {
            self.settled = false;
        }
        let all: Vec<usize> = (0..self.out.len()).filter(|&i| self.out[i] && self.list[i].asleep).collect();
        let stirs = |i: usize| movers.iter().any(|&k| self.list[k].pos.distance(self.list[i].pos) < self.list[k].sh().radius + HEAP);
        if self.settled && !all.iter().any(|&i| stirs(i)) {
            return;
        }
        self.settled = true;
        if all.is_empty() {
            return;
        }
        let world = ground.world;
        let builds: Vec<usize> = (0..self.list.len()).filter(|&k| self.list[k].loose.is_none()).collect();
        let mut rest = self.rests(world);
        let riders: BTreeSet<usize> = self.riders(world).into_iter().map(|r| r.0).collect();
        // (lowest first, so one that wakes lets go of those over it at once)
        let mut all: Vec<(i32, usize)> = all.into_iter().map(|i| (third(world, self.list[i].pos).2.z, i)).collect();
        all.sort_unstable();
        for (_, i) in all {
            let b = &self.list[i];
            let (p, body) = (b.pos, &world.bodies[world.nearest(b.pos)]);
            if !body.gas && !unloaded_under(world, p) {
                let up = (p - body.centre).normalize_or(DVec3::Z);
                // (by the grid: a layer is not quite a metre high)
                let (bi, face, g) = world.grid_at(p);
                let under = ground.at(bi, face, DVec3::new(g.x, g.y, ((g.z * 3.0).floor() - 0.05) / 3.0));
                let held = riders.contains(&i) || self.solid_at(ground, &[], under) || rest.get(&third(world, under)).is_some_and(|&n| n >= THIRD_HOLDS) || (1..=4).any(|k| self.in_build(&builds, p - up * (k as f64 * 0.1)));
                // (one afloat is held by its liquid)
                let floats = || b.wet && b.loose.is_some_and(|l| wetted(world, b).1 * b.sh().volume > l.kg);
                if self.solid_at(ground, &builds, p) || !held && !floats() {
                    if let Some(n) = rest.get_mut(&third(world, p)) {
                        *n -= 1;
                    }
                    let b = &mut self.list[i];
                    (b.asleep, b.idle) = (false, 0.0);
                }
            }
        }
    }

    /// The awake stacks of `out` one step on (ADR 0474). Solving them costs their number squared where they are in
    /// each other, seconds a tick for a thousand, so each falls by itself as a point through thirds of cells: one
    /// that holds `THIRD_HOLDS` at rest is ground to it, it slides down the heap's side while there is a lower third
    /// beside, and sleeps where there is none. A heap as large as its stacks, for a few probes a stack a step.
    /// shortcut: a poured stack strikes nothing and lies flat, a little into its neighbours and a wall beside it.
    fn pour(&mut self, ground: &Ground, held: &[(usize, DVec3, DQuat, DVec3, DVec3)]) {
        let poured: Vec<usize> = (0..self.out.len()).filter(|&i| self.out[i] && !self.list[i].asleep && held.binary_search_by_key(&i, |h| h.0).is_err()).collect();
        if poured.is_empty() {
            return;
        }
        let world = ground.world;
        let third = |p: DVec3| third(world, p);
        let mut rest = self.rests(world);
        let builds: Vec<usize> = (0..self.list.len()).filter(|&k| self.list[k].loose.is_none()).collect();
        for i in poured {
            pull(&mut self.list[i], world, DT);
            let (id, b) = (self.list[i].id, &self.list[i]);
            let solid = |p: DVec3| self.solid_at(ground, &builds, p);
            let full = |p: DVec3| rest.get(&third(p)).is_some_and(|&n| n >= THIRD_HOLDS);
            let (mut p, mut v) = (b.pos, b.v);
            let up = (p - world.bodies[world.nearest(p)].centre).normalize_or(DVec3::Z);
            // let go inside the heap (it grew over the place) or in rock: out of it upwards, under a roof it stays
            if full(p) || solid(p) {
                let inside = solid(p);
                if let Some(q) = (1..=96).map(|k| p + up * (k as f64 / 3.0)).take_while(|&q| inside || !solid(q)).find(|&q| !full(q) && !solid(q)) {
                    (p, v) = (q, DVec3::ZERO);
                }
            }
            // (no more than a third at a time, so nothing is passed through)
            let n = ((v.length() * DT / 0.3).ceil() as usize).clamp(1, 64);
            let h = DT / n as f64;
            let mut lies = false;
            for _ in 0..n {
                let here = third(p);
                let open = |q: DVec3| !solid(q) && (third(q) == here || !full(q));
                let (rise, mut aside) = (up * v.dot(up), v - up * v.dot(up));
                let stopped = !open(p + aside * h);
                if !stopped {
                    p += aside * h;
                } else {
                    aside = DVec3::ZERO;
                }
                // (a third's floor is asked from where it is now)
                let here = third(p);
                let open = |q: DVec3| !solid(q) && (third(q) == here || !full(q));
                if open(p + rise * h) {
                    p += rise * h;
                    v = aside + rise;
                    continue;
                }
                v = aside;
                if rise.dot(up) > 0.0 {
                    continue;
                }
                // on the ground or the heap: a belt carries it on, else down the side, the way it tries first its own
                let (bi, face, t) = here;
                let g = world.grid_at(p).2;
                v = crate::belt::touched(world, ground.at(bi, face, DVec3::new(g.x, g.y, g.z.floor())), up);
                if v != DVec3::ZERO {
                    break;
                }
                // (one stopped on its way lies where it is)
                let way = (0..4)
                    .map(|k| BESIDE[(k + id as usize) % 4])
                    .map(|(x, y)| [0, -1].map(|z| ground.at(bi, face, (t + IVec3::new(x, y, z)).as_dvec3() / 3.0 + 0.5 / 3.0)))
                    .find(|q| !stopped && q.iter().all(|&q| open(q)))
                    .map(|q| q[0]);
                match way {
                    Some(q) => v = ((q - p) - up * (q - p).dot(up)).normalize_or_zero() * SLIDE,
                    None => {
                        lies = true;
                        break;
                    }
                }
            }
            if lies {
                let (bi, face, t) = third(p);
                let n = rest.entry((bi, face, t)).or_default();
                // one over the other up the third, a little off its middle and turned, each its own way
                let own = apart(id, 0);
                let half = 0.5 * b.size().z;
                let z = (t.z as f64 + ((*n).min(THIRD_HOLDS - 1) as f64 + 0.5) / THIRD_HOLDS as f64) / 3.0;
                let floor = (t.z as f64 / 3.0).floor();
                let g = DVec3::new((t.x as f64 + 0.5 + own.x * 0.3) / 3.0, (t.y as f64 + 0.5 + own.y * 0.3) / 3.0, z.max(floor + half));
                *n += 1;
                let (turn, _) = cell_turn(world, Block { body: bi as u16, face: face as u8, pos: g.floor().as_ivec3() });
                // (on a build, whose top is at no third's floor, as high as it came down, or just there; never past its edge)
                let over = |q: DVec3| (1..=4).any(|k| self.in_build(&builds, q - up * (k as f64 * 0.1)));
                let on = over(p);
                let low = world.grid_at(p).2.z;
                let q = [g, DVec3 { z: low, ..g }].map(|g| ground.at(bi, face, g)).into_iter().find(|&q| !self.in_build(&builds, q) && (!on || over(q))).unwrap_or(p);
                let b = &mut self.list[i];
                (b.pos, b.rot) = (q, turn * DQuat::from_xyzw(0.0, 0.0, own.x, own.y + 1.5).normalize());
                (b.v, b.w, b.asleep, b.idle, b.rest) = (DVec3::ZERO, DVec3::ZERO, true, 0.0, (b.pos, b.rot));
                b.wet = wetted(world, b).0 > 0.0;
            } else {
                let b = &mut self.list[i];
                let w = b.w;
                (b.pos, b.v) = (p, v);
                b.rot = (b.rot + DQuat::from_xyzw(w.x, w.y, w.z, 0.0) * b.rot * (0.5 * DT)).normalize();
            }
        }
    }

    /// The bodies in islands (ADR 0449), each with its substeps (no body moves more than a quarter block one), in order
    /// of lowest index; an island of sleepers alone is left out. Bodies share an island when their bounding spheres,
    /// grown by how far they can go in `DT`, come within `MARGIN`; a struck body takes its island's fastest; past
    /// `GROW_ROUNDS` rounds all are one island (the step before islands).
    fn islands(&self, world: &World) -> Vec<(Vec<usize>, usize)> {
        let n = self.list.len();
        let speed: Vec<f64> = self.list.iter().map(|b| if b.asleep { 0.0 } else { b.v.length() + b.w.length() * b.sh().radius }).collect();
        let densest = crate::fluids::FLUIDS.now().rows.iter().map(|f| f.density as f64).fold(0.0, f64::max);
        // What may speed a body up in the step, as distance: an overlap's push, a belt's top, gravity and a liquid's
        // slope and lift; a sleeper moves only if struck. shortcut: a stack snapped onto a gas body's floor jumps
        // unbounded; the next step's islands find the contact.
        let slack: Vec<f64> = self
            .list
            .iter()
            .map(|b| {
                if b.asleep {
                    return 0.0;
                }
                let lift = if b.loose.is_some() { densest * b.sh().volume * b.sh().inv_mass } else { 0.0 };
                // (a gas planet's air takes a stack along, at most to its own speed)
                let wind = if b.loose.is_some() { world.deep_at(b.pos).map_or(0.0, |a| (a.vel - b.v).length()) } else { 0.0 };
                (MAX_PUSH + 1.2 * crate::belt::FAST + (2.0 + lift) * world.gravity(b.pos).length() * DT + wind) * DT
            })
            .collect();
        let mut reach: Vec<f64> = (0..n).map(|i| speed[i] * DT + slack[i]).collect();
        fn find(root: &mut [usize], mut i: usize) -> usize {
            while root[i] != i {
                root[i] = root[root[i]];
                i = root[i];
            }
            i
        }
        let on: Vec<usize> = (0..n).filter(|&i| !self.out.get(i).copied().unwrap_or(false)).collect();
        let mut count = n + 1;
        for _ in 0..GROW_ROUNDS {
            // (a set's root is its lowest index)
            let mut root: Vec<usize> = (0..n).collect();
            let r = |i: usize| self.list[i].sh().radius + reach[i];
            let lo = |i: usize| self.list[i].pos.x - r(i);
            let mut order = on.clone();
            order.sort_by(|&i, &j| lo(i).total_cmp(&lo(j)).then(i.cmp(&j)));
            for (oi, &i) in order.iter().enumerate() {
                for &j in &order[oi + 1..] {
                    if lo(j) > self.list[i].pos.x + r(i) + MARGIN {
                        break;
                    }
                    if (self.list[i].pos - self.list[j].pos).length() <= r(i) + r(j) + MARGIN {
                        let (a, b) = (find(&mut root, i), find(&mut root, j));
                        root[a.max(b)] = a.min(b);
                    }
                }
            }
            let (mut vmax, mut smax) = (vec![0.0f64; n], vec![0.0f64; n]);
            for &i in &on {
                let k = find(&mut root, i);
                vmax[k] = vmax[k].max(speed[i]);
                smax[k] = smax[k].max(slack[i]);
            }
            let roots = on.iter().filter(|&&i| root[i] == i).count();
            if roots == count {
                let mut out: Vec<(Vec<usize>, usize)> = vec![];
                let mut slot = vec![usize::MAX; n];
                for &i in &on {
                    let k = find(&mut root, i);
                    if slot[k] == usize::MAX {
                        slot[k] = out.len();
                        out.push((vec![], ((vmax[k] * DT / 0.25).ceil() as usize).clamp(SUBSTEPS, 8)));
                    }
                    out[slot[k]].0.push(i);
                }
                out.retain(|(m, _)| m.iter().any(|&i| !self.list[i].asleep));
                return out;
            }
            count = roots;
            for &i in &on {
                let k = find(&mut root, i);
                reach[i] = vmax[k] * DT + smax[k];
            }
        }
        // (a long row joining one a round: all as one, always safe)
        let vmax = speed.iter().copied().fold(0.0, f64::max);
        vec![(on, ((vmax * DT / 0.25).ceil() as usize).clamp(SUBSTEPS, 8))]
    }

    fn gather(&self, ground: &Ground, m: &[usize]) -> Vec<Raw> {
        let mut out = vec![];
        for &ai in m {
            let a = &self.list[ai];
            if a.asleep {
                continue;
            }
            let s = a.sh();
            // (a block has 44 points: a strike's ejecta, minutes in the air over a small moon, asked the ground for each of them)
            if s.radius < SMALL && ground.clear(a.pos, s.radius) {
                #[cfg(test)]
                assert!(s.points.iter().all(|&lp| ground.probe(a.to_world(lp)).is_none()), "body {ai} touches the ground it was said to be clear of");
                continue;
            }
            for (k, &lp) in s.points.iter().enumerate() {
                let wp = a.to_world(lp);
                if let Some((n, depth)) = ground.probe(wp) {
                    out.push(Raw { a: ai, b: None, p: wp, n, depth, near: depth, key: (a.id, WORLD, 0, k as u64) });
                }
            }
            if s.count >= WORLD_POINTS_FROM && !s.rough {
                self.world_points(ground, ai, &mut out);
            }
        }
        // broadphase: sort and sweep on x by bounding spheres
        let mut order: Vec<usize> = m.to_vec();
        let lo = |b: &Rigid| b.pos.x - b.sh().radius;
        order.sort_by(|&i, &j| lo(&self.list[i]).total_cmp(&lo(&self.list[j])).then(i.cmp(&j)));
        for (oi, &i) in order.iter().enumerate() {
            let a = &self.list[i];
            for &j in &order[oi + 1..] {
                let b = &self.list[j];
                if lo(b) > a.pos.x + a.sh().radius + MARGIN {
                    break;
                }
                if (a.asleep && b.asleep) || (a.pos - b.pos).length() > a.sh().radius + b.sh().radius + MARGIN {
                    continue;
                }
                let (ai, bi) = (i.min(j), i.max(j));
                let (a, b) = (&self.list[ai], &self.list[bi]);
                let (of_b, of_a) = (least_in(a, b), least_in(b, a));
                for (k, &lp) in a.sh().points.iter().enumerate() {
                    let wp = a.to_world(lp);
                    if let Some((n, depth, near)) = probe_pair(b, b.to_local(wp), of_b) {
                        out.push(Raw { a: ai, b: Some(bi), p: wp, n, depth, near, key: (a.id, b.id, 0, k as u64) });
                    }
                }
                for (k, &lp) in b.sh().points.iter().enumerate() {
                    let wp = b.to_world(lp);
                    if let Some((n, depth, near)) = probe_pair(a, a.to_local(wp), of_a) {
                        out.push(Raw { a: ai, b: Some(bi), p: wp, n: -n, depth, near, key: (a.id, b.id, 1, k as u64) });
                    }
                }
            }
        }
        out
    }

    /// The planet's lattice corners that are on its surface (some of their 8 cells solid, some open) inside body
    /// ai's box, probed against the body: a ridge or a step of the ground into a large body's face.
    fn world_points(&self, ground: &Ground, ai: usize, out: &mut Vec<Raw>) {
        let a = &self.list[ai];
        let (bi, face, g0) = ground.world.grid_at(a.pos);
        if ground.world.bodies[bi].gas || !ground.world.loaded(bi) {
            return;
        }
        // the box in grid units: the body's radius over the shortest cell edge here
        let ax = ground.axes(bi, face, g0);
        let r = (a.sh().radius + MARGIN) / ax.iter().map(|e| e.length()).fold(f64::MAX, f64::min);
        let (lo, hi) = ((g0 - r).floor().as_ivec3(), (g0 + r).ceil().as_ivec3());
        let span = (hi - lo + 1).as_i64vec3();
        if span.x * span.y * span.z > WORLD_POINTS_MAX {
            return;
        }
        for z in lo.z.max(0)..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let l = IVec3::new(x, y, z);
                    let mut full = 0;
                    for k in 0..8 {
                        full += ground.solid(bi, face, l - IVec3::new(k & 1, (k >> 1) & 1, (k >> 2) & 1)) as i32;
                    }
                    if full == 0 || full == 8 {
                        continue;
                    }
                    let wp = ground.at(bi, face, l.as_dvec3());
                    if (wp - a.pos).length() > a.sh().radius + MARGIN {
                        continue;
                    }
                    if let Some((n, depth)) = probe_body(a, a.to_local(wp)) {
                        let key = ((face as u64) << 60) | ((x as u64 & 0xfffff) << 40) | ((y as u64 & 0xfffff) << 20) | (z as u64 & 0xfffff);
                        out.push(Raw { a: ai, b: None, p: wp, n: -n, depth, near: depth, key: (a.id, WORLD, 1, key) });
                    }
                }
            }
        }
    }

    /// One substep of island `m` (indices, `ids` their ids sorted), warm started from `warm`; its contacts' warm starts.
    /// `inv` and `vel` are scratch by index, only the island's read.
    #[allow(clippy::too_many_arguments)]
    fn substep(&mut self, ground: &Ground, h: f64, m: &[usize], ids: &[u32], warm: &BTreeMap<Key, (DVec3, f64, [f64; 2])>, inv: &mut [(f64, DMat3)], vel: &mut [(DVec3, DVec3)], found: Option<Vec<Raw>>) -> BTreeMap<Key, (DVec3, f64, [f64; 2])> {
        for &i in m {
            if !self.list[i].asleep {
                pull(&mut self.list[i], ground.world, h);
            }
        }
        let mut raw = found.unwrap_or_else(|| self.gather(ground, m));
        self.contacts_made += raw.len() as u64;
        // (the islands' bound held: no body outside this island is near enough to one in it for a contact)
        #[cfg(test)]
        for (j, o) in self.list.iter().enumerate().filter(|(j, _)| m.binary_search(j).is_err() && !self.out.get(*j).copied().unwrap_or(false)) {
            for &i in m {
                let a = &self.list[i];
                assert!((a.asleep && o.asleep) || (a.pos - o.pos).length() > a.sh().radius + o.sh().radius + MARGIN, "bodies {i} and {j} of two islands touch");
            }
        }
        // a pair deeper than DEEP has face normals that disagree and fight for ever: it parts along the line
        // between its centres until it is out of itself
        let mut deep: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        for r in &raw {
            // (a stack in a build parts by the build's faces: the line to a deck's middle may run along the deck and fling it)
            if let Some(b) = r.b.filter(|&b| self.list[r.a].loose.is_some() == self.list[b].loose.is_some()) {
                let d = deep.entry((r.a, b)).or_insert(0.0);
                *d = d.max(r.depth);
            }
        }
        let touching: BTreeSet<(u32, u32)> = deep.keys().map(|&(a, b)| (self.list[a].id, self.list[b].id)).collect();
        // a pair apart (or gone) leaves the set, so it never grows and a pair that meets again starts on its faces
        self.deep.retain(|k| touching.contains(k) || ids.binary_search(&k.0).is_err());
        // (the pairs in each other, by index, with the depth their contacts are held at least)
        let mut floor: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        for (&(a, b), &d) in &deep {
            let k = (self.list[a].id, self.list[b].id);
            // (a thin stack is deep at half its thickness)
            let thin = self.list[a].thin().min(self.list[b].thin());
            if inside(&self.list[a], &self.list[b]) {
                floor.insert((a, b), DEEP.min(0.5 * thin));
                self.deep.insert(k);
            } else if d > DEEP.min(0.5 * thin) {
                self.deep.insert(k);
            } else if d < 0.01f64.min(0.1 * thin) {
                self.deep.remove(&k);
            }
        }
        for r in &mut raw {
            if let Some(bi) = r.b {
                let (a, b) = (&self.list[r.a], &self.list[bi]);
                if self.deep.contains(&(a.id, b.id)) {
                    let d = a.pos.distance(b.pos);
                    r.n = (a.pos - b.pos).try_normalize().filter(|_| d > 1e-6).unwrap_or_else(|| apart(a.id, b.id));
                    if let Some(&f) = floor.get(&(r.a, bi)) {
                        r.depth = r.depth.max(f);
                    }
                    r.key.2 += 2;
                } else if let Some((n, depth)) = up_out(ground.world, a, b, r.p) {
                    (r.n, r.depth) = (n, depth);
                }
            }
        }
        // a sleeping body wakes when an awake one strikes it, never from resting depth, and a stack when what it lies
        // on goes
        for r in &raw {
            if let Some(bi) = r.b {
                let (a, b) = (&self.list[r.a], &self.list[bi]);
                if a.asleep != b.asleep {
                    let dv = (a.v + a.w.cross(r.p - a.pos)) - (b.v + b.w.cross(r.p - b.pos));
                    let (s, n) = if a.asleep { (r.a, r.n) } else { (bi, -r.n) };
                    let by = if a.asleep { b } else { a };
                    let from = if by.loose.is_some() && by.idle > ROCK_T { ROCK_V } else { WAKE_V };
                    if dv.dot(r.n) < -from || dv.length() > from && self.leaves(ground.world, s, n) {
                        self.list[s].asleep = false;
                        self.list[s].idle = 0.0;
                        self.settled = false;
                    }
                }
            }
        }
        for &i in m {
            let b = &self.list[i];
            inv[i] = if b.asleep { (0.0, DMat3::ZERO) } else { (b.sh().inv_mass, b.inv_i()) };
        }
        let inv = &*inv;
        let mut cs: Vec<Contact> = Vec::with_capacity(raw.len());
        for r in raw {
            if self.list[r.a].asleep && r.b.is_none_or(|b| self.list[b].asleep) {
                continue;
            }
            let ra = r.p - self.list[r.a].pos;
            let rb = r.b.map_or(DVec3::ZERO, |b| r.p - self.list[b].pos);
            let (ia, ib) = (inv[r.a], r.b.map_or((0.0, DMat3::ZERO), |b| inv[b]));
            let k = |d: DVec3| {
                let x = ia.0 + ib.0 + (ia.1 * ra.cross(d)).cross(ra).dot(d) + (ib.1 * rb.cross(d)).cross(rb).dot(d);
                if x > 0.0 { 1.0 / x } else { 0.0 }
            };
            let (t1, t2) = r.n.any_orthonormal_pair();
            let (ln, lt) = match warm.get(&r.key) {
                Some(&(n, ln, lt)) if n.dot(r.n) > 0.99 => (ln, lt),
                _ => (0.0, [0.0; 2]),
            };
            cs.push(Contact { a: r.a, b: r.b, n: r.n, depth: r.depth, key: r.key, ra, rb, t: [t1, t2], kn: k(r.n), kt: [k(t1), k(t2)], ln, lt, top: if r.b.is_none() { crate::belt::touched(ground.world, r.p, r.n) } else { DVec3::ZERO } });
        }
        for &i in m {
            vel[i] = (self.list[i].v, self.list[i].w);
        }
        for c in &cs {
            apply(vel, inv, c, c.n * c.ln + c.t[0] * c.lt[0] + c.t[1] * c.lt[1]);
        }
        let soft = {
            let omega = 2.0 * std::f64::consts::PI * HERTZ.min(0.25 / h);
            let a1 = 2.0 * ZETA + h * omega;
            let a2 = h * omega * a1;
            let a3 = 1.0 / (1.0 + a2);
            (omega / a1, a2 * a3, a3)
        };
        for _ in 0..ITERS {
            solve(&mut cs, vel, inv, Some(soft), h);
        }
        for &i in m {
            let (b, (v, w)) = (&mut self.list[i], vel[i]);
            if !b.asleep {
                b.pos += v * h;
                b.rot = (b.rot + DQuat::from_xyzw(w.x, w.y, w.z, 0.0) * b.rot * (0.5 * h)).normalize();
            }
        }
        for _ in 0..RELAX {
            solve(&mut cs, vel, inv, None, h);
        }
        for &i in m {
            let (b, (v, w)) = (&mut self.list[i], vel[i]);
            if !b.asleep {
                b.v = v;
                b.w = w;
            }
        }
        // (none held against a body asleep: its push was for that body as a wall, and given to it once it wakes it flings it)
        let asleep = |i: usize| self.list[i].asleep;
        cs.iter().filter(|c| !asleep(c.a) && c.b.is_none_or(|b| !asleep(b))).map(|c| (c.key, (c.n, c.ln, c.lt))).collect()
    }

    /// Debris asleep goes back into the grid: each of its blocks into the nearest open cell round its middle, or the
    /// first open one up to 24 layers over it; the edits into `changed`. A body any of whose blocks finds no room stays a
    /// body (a build from then on), so no matter is lost.
    pub fn settle(&mut self, world: &mut World, changed: &mut Vec<(Block, u16)>) {
        let mut keep = Vec::with_capacity(self.list.len());
        for mut b in std::mem::take(&mut self.list) {
            if !(b.debris && b.asleep) {
                keep.push(b);
                continue;
            }
            b.shape();
            let mut plan: Vec<(Block, u16)> = Vec::new();
            let mut taken = std::collections::HashSet::new();
            let mut ok = true;
            for z in 0..b.dims.z {
                for y in 0..b.dims.y {
                    for x in 0..b.dims.x {
                        let c = IVec3::new(x, y, z);
                        let m = b.cell(c);
                        if m == AIR {
                            continue;
                        }
                        let wp = b.to_world(c.as_dvec3() + 0.5);
                        let at = world.block_at(wp);
                        let open = |t: &Block| world.block(*t) == AIR && !taken.contains(t);
                        // the nearest open cell of the 27 round its middle (a column is 0.7 to 1 m, a body's block
                        // 1 m: two blocks may ask for one cell), else the first open one over it
                        // past a face's edge a cell folds onto its neighbour face, as `Ground::solid` asks it
                        let n = world.bodies[at.body as usize].n;
                        let real = |d: IVec3| {
                            let p = at.pos + d;
                            let (f, i, j) = fold(at.face as usize, p.x, p.y, n);
                            (p.z >= 0).then_some(Block { face: f as u8, pos: IVec3::new(i, j, p.z), ..at })
                        };
                        let mut round: Vec<Block> = (0..27).filter_map(|k| real(IVec3::new(k % 3 - 1, (k / 3) % 3 - 1, k / 9 - 1))).collect();
                        round.sort_by_cached_key(|p| (world.block_centre(*p).distance(wp) * 1e9) as u64);
                        let free = round.into_iter().find(|t| open(t)).or_else(|| (2..24).filter_map(|k| real(IVec3::Z * k)).find(|t| open(t)));
                        match free {
                            Some(t) => {
                                taken.insert(t);
                                plan.push((t, m));
                            }
                            None => ok = false,
                        }
                    }
                }
            }
            if ok {
                for &(t, m) in &plan {
                    world.set_block(t, m);
                    changed.push((t, m));
                }
                self.gone.push(b.id);
                // (a stack may be in those blocks now)
                self.settled = false;
            } else {
                // (its points are no longer thinned, as when it is loaded)
                (b.debris, b.shape) = (false, None);
                b.shape();
                keep.push(b);
            }
        }
        self.list = keep;
    }

    /// Wakes the sleeping bodies near cell `b`, whose ground just changed.
    pub fn wake_near(&mut self, world: &World, b: Block) {
        self.settled = false;
        let p = world.block_centre(b);
        for body in &mut self.list {
            if body.asleep && (body.pos - p).length() < body.shape().radius + 1.5 {
                body.asleep = false;
                body.idle = 0.0;
            }
        }
    }

    /// The nearest body a ray from `eye` along unit `dir` meets within `reach` (`Rigid::aim`): its id, the distance,
    /// the cell hit and the one before it.
    pub fn aim(&self, eye: DVec3, dir: DVec3, reach: f64) -> Option<(u32, f64, IVec3, IVec3)> {
        // (a loose stack is taken by walking over it, not built on or dug)
        self.list.iter().filter(|b| b.loose.is_none()).filter_map(|b| b.aim(eye, dir, reach).map(|(d, c, n)| (b.id, d, c, n))).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Body `id` changed in its cells (`Rigid::set_cell`): told whole again with the next news, gone if empty.
    pub fn changed(&mut self, id: u32) {
        if self.get(id).is_some_and(|b| b.cells.iter().all(|&m| m == AIR)) {
            self.remove(id);
            return;
        }
        // (a build dug from under a pile)
        if let Some(mut b) = self.get(id).filter(|b| b.loose.is_none()).cloned() {
            b.shape();
            self.let_down(&b);
        }
        if !self.born.contains(&id) {
            self.born.push(id);
        }
    }

    /// A `ToClient::Rigid`'s news taken in, as a client keeps the server's bodies: the whole ones replace or join
    /// (in id order), the poses move, the gone go.
    pub fn news(&mut self, full: &[Rigid], poses: &[(u32, [f64; 3], [f64; 4])], gone: &[u32]) {
        for b in full {
            let mut b = b.clone();
            b.shape();
            match self.list.binary_search_by_key(&b.id, |x| x.id) {
                Ok(k) => self.list[k] = b,
                Err(k) => self.list.insert(k, b),
            }
        }
        for (id, p, q) in poses {
            if let Some(b) = self.list.iter_mut().find(|b| b.id == *id) {
                (b.pos, b.rot) = (DVec3::from_array(*p), DQuat::from_array(*q));
            }
        }
        self.list.retain(|b| !gone.contains(&b.id));
        self.decks.retain(|id| !gone.contains(id));
        let ships = full.iter().filter(|b| self.get(b.id).is_some_and(|b| b.sh().ship)).map(|b| b.id).collect::<Vec<_>>();
        for id in ships {
            if !self.decks.contains(&id) {
                self.decks.push(id);
            }
        }
    }

    /// Whether sleeper `s` is a stack whose touching neighbour, the way `-n` from it, is under it.
    fn leaves(&self, world: &World, s: usize, n: DVec3) -> bool {
        let b = &self.list[s];
        b.loose.is_some() && (b.pos - world.bodies[world.nearest(b.pos)].centre).normalize_or(DVec3::Z).dot(n) > 0.3
    }

    /// Wakes the sleeping stacks that touched body `b`, which is gone or lost a block. (The poured ones are asked what
    /// holds them, `rouse`.)
    fn let_down(&mut self, b: &Rigid) {
        self.settled = false;
        let reach = b.sh().radius + MARGIN;
        for o in self.list.iter_mut().filter(|o| o.asleep && o.loose.is_some() && o.pos.distance(b.pos) < reach + o.shape.as_ref().map_or(0.5, |s| s.radius)) {
            if !self.deep.contains(&(o.id, o.id)) {
                (o.asleep, o.idle) = (false, 0.0);
            }
        }
    }

    /// Wakes the sleeping bodies of `ids`.
    pub fn wake(&mut self, ids: &[u32]) {
        for b in self.list.iter_mut().filter(|b| b.asleep && ids.contains(&b.id)) {
            (b.asleep, b.idle, self.settled) = (false, 0.0, false);
        }
    }

    /// Removes body `id`; whether it was there.
    pub fn remove(&mut self, id: u32) -> bool {
        let Some(k) = self.index(id) else { return false };
        let mut b = self.list.remove(k);
        b.shape();
        self.let_down(&b);
        self.gone.push(id);
        true
    }

    /// The ship `p` is in or on ([draft]): within its box, a block of it under the feet.
    /// The smallest, where a ship stands on another.
    pub fn deck(&self, p: DVec3) -> Option<&Rigid> {
        self.decks.iter().filter_map(|id| self.get(*id)).filter(|b| b.aboard(b.to_local(p))).min_by_key(|b| b.cells.len())
    }

    /// Cell `c` of body `id` set to `m`, told as that one cell (`ToClient::Cells`); false where `Rigid::set_cell` is.
    pub fn set_cell(&mut self, id: u32, c: IVec3, m: u16) -> bool {
        let Some(b) = self.get_mut(id) else { return false };
        if !b.set_cell(c, m) {
            return false;
        }
        self.set.push((id, c, m));
        self.stirred(id, m == AIR);
        true
    }

    /// Many cells of body `id` set at once and told as cells, those outside its box left out.
    pub fn set_cells(&mut self, id: u32, set: &[(IVec3, u16)]) {
        let Some(b) = self.get_mut(id).filter(|_| !set.is_empty()) else { return };
        let dims = b.dims;
        b.set_cells(set.iter().copied());
        self.set.extend(set.iter().filter(|c| c.0.cmpge(IVec3::ZERO).all() && c.0.cmplt(dims).all()).map(|c| (id, c.0, c.1)));
        self.stirred(id, set.iter().any(|c| c.1 == AIR));
    }

    /// Body `id` changed: awake, and with it what lay on a block it `lost`. (What has a floor of its own, a ship or a yard, moves by its own rules.)
    fn stirred(&mut self, id: u32, lost: bool) {
        if self.decks.contains(&id) {
            return;
        }
        let Some(k) = self.index(id) else { return };
        (self.list[k].asleep, self.list[k].idle, self.settled) = (false, 0.0, false);
        if lost {
            let b = self.list[k].clone();
            self.let_down(&b);
        }
    }

    /// The cells set since the last call, but those of bodies told whole.
    pub fn take_cells(&mut self) -> Vec<(u32, IVec3, u16)> {
        let mut v = std::mem::take(&mut self.set);
        v.retain(|c| !self.born.contains(&c.0));
        v
    }

    /// The bodies made and gone since the last call.
    pub fn take_news(&mut self) -> (Vec<u32>, Vec<u32>) {
        (std::mem::take(&mut self.born), std::mem::take(&mut self.gone))
    }

    /// A hash of every body's pose and motion: one on every run of the same ticks.
    pub fn hash(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in &self.list {
            for x in [b.pos.x, b.pos.y, b.pos.z, b.rot.x, b.rot.y, b.rot.z, b.rot.w, b.v.x, b.v.y, b.v.z] {
                h = (h ^ x.to_bits()).wrapping_mul(0x100000001b3);
            }
            if let Some(l) = b.loose {
                h = (h ^ ((l.stack.item as u64) << 32 | l.stack.n as u64)).wrapping_mul(0x100000001b3);
            }
        }
        h
    }
}

fn apply(vel: &mut [(DVec3, DVec3)], inv: &[(f64, DMat3)], c: &Contact, p: DVec3) {
    vel[c.a].0 += p * inv[c.a].0;
    vel[c.a].1 += inv[c.a].1 * c.ra.cross(p);
    if let Some(b) = c.b {
        vel[b].0 -= p * inv[b].0;
        vel[b].1 -= inv[b].1 * c.rb.cross(p);
    }
}

/// One pass over the contacts: friction, then the normal; with `soft` (rate, mass scale, impulse scale) the push out
/// of overlaps, without it (the relax passes) only the speculative part.
fn solve(cs: &mut [Contact], vel: &mut [(DVec3, DVec3)], inv: &[(f64, DMat3)], soft: Option<(f64, f64, f64)>, h: f64) {
    for c in cs.iter_mut() {
        let rel = |vel: &[(DVec3, DVec3)]| {
            let va = vel[c.a].0 + vel[c.a].1.cross(c.ra);
            let vb = c.b.map_or(c.top, |b| vel[b].0 + vel[b].1.cross(c.rb));
            va - vb
        };
        for i in 0..2 {
            let vt = rel(vel).dot(c.t[i]);
            let lim = MU * c.ln;
            let new = (c.lt[i] - c.kt[i] * vt).clamp(-lim, lim);
            let d = new - c.lt[i];
            c.lt[i] = new;
            apply(vel, inv, c, c.t[i] * d);
        }
        let vn = rel(vel).dot(c.n);
        let s = -c.depth + SLOP;
        let (bias, ms, is) = match soft {
            _ if s > 0.0 => (s / h, 1.0, 0.0),
            Some((rate, ms, is)) => ((rate * s).max(-MAX_PUSH), ms, is),
            None => (0.0, 1.0, 0.0),
        };
        let new = (c.ln - c.kn * ms * (vn + bias) - is * c.ln).max(0.0);
        let d = new - c.ln;
        c.ln = new;
        apply(vel, inv, c, c.n * d);
    }
}

/// The grid's frame at cell b as a turn: x along its columns i, z up its layers, y = z x x (right handed), so a body
/// made of the grid's cells starts square with them. `flip` says whether y runs against the columns j there.
pub fn cell_turn(world: &World, b: Block) -> (DQuat, bool) {
    let ground = Ground::new(world);
    let g = b.pos.as_dvec3() + 0.5;
    let [ei, ej, el] = ground.axes(b.body as usize, b.face as usize, g);
    let z = el.normalize();
    let x = (ei - z * ei.dot(z)).normalize();
    let y = z.cross(x);
    (DQuat::from_mat3(&DMat3::from_cols(x, y, z)), y.dot(ej) < 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Today's step before the islands (ADR 0449), kept as the reference: one substep count for every awake body,
    /// from the fastest.
    impl Bodies {
        /// One step (`DT`): every awake body falls, collides and moves; bodies at rest long enough fall asleep.
        fn step_ref(&mut self, world: &World) {
            if self.list.iter().all(|b| b.asleep) {
                return;
            }
            for b in &mut self.list {
                b.shape();
            }
            let ground = Ground::new(world);
            let vmax = self.list.iter().filter(|b| !b.asleep).map(|b| b.v.length() + b.w.length() * b.sh().radius).fold(0.0, f64::max);
            // no body moves more than a quarter block a substep
            let subs = ((vmax * DT / 0.25).ceil() as usize).clamp(SUBSTEPS, 8);
            let h = DT / subs as f64;
            // a loose stack at a body whose ground is not in yet (Luna before anyone goes) would fall through it: held
            // where it is, its motion kept, until the ground comes in (ADR 0341 review)
            let held: Vec<(usize, DVec3, DQuat, DVec3, DVec3)> = self.list.iter().enumerate().filter(|(_, b)| !b.asleep && b.loose.is_some() && unloaded_under(world, b.pos)).map(|(i, b)| (i, b.pos, b.rot, b.v, b.w)).collect();
            for _ in 0..subs {
                self.substep_ref(&ground, h);
            }
            for &(i, pos, rot, v, w) in &held {
                let b = &mut self.list[i];
                (b.pos, b.rot, b.v, b.w) = (pos, rot, v, w);
            }
            for (i, b) in self.list.iter_mut().enumerate() {
                // (one held is not at rest: asleep it would hang in the air once its ground is in)
                if b.asleep || held.iter().any(|h| h.0 == i) {
                    continue;
                }
                let still = if b.debris && b.sh().count > HEAVY { calm(world.gravity(b.pos).length()) } else { SLEEP_V };
            let slow = b.v.length() < still && b.w.length() * b.sh().radius.max(if b.loose.is_some() { 0.0 } else { 0.5 }) < still;
                let on_the_spot = b.pos.distance(b.rest.0) < CREEP && b.rot.angle_between(b.rest.1) < CREEP_TURN;
                if slow || on_the_spot {
                    b.idle += DT;
                    if b.idle > SLEEP_T {
                        b.asleep = true;
                        b.v = DVec3::ZERO;
                        b.w = DVec3::ZERO;
                        b.wet = wetted(world, b).0 > 0.0;
                    }
                } else {
                    (b.idle, b.rest) = (0.0, (b.pos, b.rot));
                }
            }
        }

        fn gather_ref(&self, ground: &Ground) -> Vec<Raw> {
            let mut out = vec![];
            for (ai, a) in self.list.iter().enumerate() {
                if a.asleep {
                    continue;
                }
                let s = a.sh();
                for (k, &lp) in s.points.iter().enumerate() {
                    let wp = a.to_world(lp);
                    if let Some((n, depth)) = ground.probe(wp) {
                        out.push(Raw { a: ai, b: None, p: wp, n, depth, near: depth, key: (a.id, WORLD, 0, k as u64) });
                    }
                }
                if s.count >= WORLD_POINTS_FROM && !s.rough {
                    self.world_points(ground, ai, &mut out);
                }
            }
            // broadphase: sort and sweep on x by bounding spheres
            let mut order: Vec<usize> = (0..self.list.len()).collect();
            let lo = |b: &Rigid| b.pos.x - b.sh().radius;
            order.sort_by(|&i, &j| lo(&self.list[i]).total_cmp(&lo(&self.list[j])).then(i.cmp(&j)));
            for (oi, &i) in order.iter().enumerate() {
                let a = &self.list[i];
                for &j in &order[oi + 1..] {
                    let b = &self.list[j];
                    if lo(b) > a.pos.x + a.sh().radius + MARGIN {
                        break;
                    }
                    if (a.asleep && b.asleep) || (a.pos - b.pos).length() > a.sh().radius + b.sh().radius + MARGIN {
                        continue;
                    }
                    let (ai, bi) = (i.min(j), i.max(j));
                    let (a, b) = (&self.list[ai], &self.list[bi]);
                    let (of_b, of_a) = (least_in(a, b), least_in(b, a));
                    for (k, &lp) in a.sh().points.iter().enumerate() {
                        let wp = a.to_world(lp);
                        if let Some((n, depth, near)) = probe_pair(b, b.to_local(wp), of_b) {
                            out.push(Raw { a: ai, b: Some(bi), p: wp, n, depth, near, key: (a.id, b.id, 0, k as u64) });
                        }
                    }
                    for (k, &lp) in b.sh().points.iter().enumerate() {
                        let wp = b.to_world(lp);
                        if let Some((n, depth, near)) = probe_pair(a, a.to_local(wp), of_a) {
                            out.push(Raw { a: ai, b: Some(bi), p: wp, n: -n, depth, near, key: (a.id, b.id, 1, k as u64) });
                        }
                    }
                }
            }
            out
        }

        fn substep_ref(&mut self, ground: &Ground, h: f64) {
            for b in &mut self.list {
                if !b.asleep {
                    let g = ground.world.gravity(b.pos);
                    b.v += g * h;
                    // in a liquid: held up by the weight of what it puts aside, slowed, and pushed down the surface
                    let (under, density, slope) = wetted(ground.world, b);
                    if under > 0.0 {
                        let sh = b.sh();
                        b.v -= g * (density * sh.volume * under * sh.inv_mass) * h;
                        b.v += slope * g.length() * under * h;
                        let keep = 1.0 / (1.0 + LIQUID_DRAG * under * h);
                        (b.v, b.w) = (b.v * keep, b.w * keep);
                    }
                    in_gas(b, ground.world, h);
                }
            }
            let mut raw = self.gather_ref(ground);
            // a pair deeper than DEEP has face normals that disagree and fight for ever: it parts along the line
            // between its centres until it is out of itself
            let mut deep: BTreeMap<(usize, usize), f64> = BTreeMap::new();
            for r in &raw {
                if let Some(b) = r.b.filter(|&b| self.list[r.a].loose.is_some() == self.list[b].loose.is_some()) {
                    let d = deep.entry((r.a, b)).or_insert(0.0);
                    *d = d.max(r.depth);
                }
            }
            let touching: BTreeSet<(u32, u32)> = deep.keys().map(|&(a, b)| (self.list[a].id, self.list[b].id)).collect();
            // a pair apart (or gone) leaves the set, so it never grows and a pair that meets again starts on its faces
            self.deep.retain(|k| touching.contains(k));
            // (the pairs in each other, by index, with the depth their contacts are held at least)
            let mut floor: BTreeMap<(usize, usize), f64> = BTreeMap::new();
            for (&(a, b), &d) in &deep {
                let k = (self.list[a].id, self.list[b].id);
                // (a thin stack is deep at half its thickness)
                let thin = self.list[a].thin().min(self.list[b].thin());
                if inside(&self.list[a], &self.list[b]) {
                    floor.insert((a, b), DEEP.min(0.5 * thin));
                    self.deep.insert(k);
                } else if d > DEEP.min(0.5 * thin) {
                    self.deep.insert(k);
                } else if d < 0.01f64.min(0.1 * thin) {
                    self.deep.remove(&k);
                }
            }
            for r in &mut raw {
                if let Some(bi) = r.b {
                    let (a, b) = (&self.list[r.a], &self.list[bi]);
                    if self.deep.contains(&(a.id, b.id)) {
                        let d = a.pos.distance(b.pos);
                        r.n = (a.pos - b.pos).try_normalize().filter(|_| d > 1e-6).unwrap_or_else(|| apart(a.id, b.id));
                        if let Some(&f) = floor.get(&(r.a, bi)) {
                            r.depth = r.depth.max(f);
                        }
                        r.key.2 += 2;
                    } else if let Some((n, depth)) = up_out(ground.world, a, b, r.p) {
                        (r.n, r.depth) = (n, depth);
                    }
                }
            }
            // a sleeping body wakes when an awake one strikes it, never from resting depth
            for r in &raw {
                if let Some(bi) = r.b {
                    let (a, b) = (&self.list[r.a], &self.list[bi]);
                    if a.asleep != b.asleep {
                        let dv = (a.v + a.w.cross(r.p - a.pos)) - (b.v + b.w.cross(r.p - b.pos));
                        let (s, n) = if a.asleep { (r.a, r.n) } else { (bi, -r.n) };
                        let by = if a.asleep { b } else { a };
                        let from = if by.loose.is_some() && by.idle > ROCK_T { ROCK_V } else { WAKE_V };
                        if dv.dot(r.n) < -from || dv.length() > from && self.leaves(ground.world, s, n) {
                            self.list[s].asleep = false;
                            self.list[s].idle = 0.0;
                        }
                    }
                }
            }
            let inv: Vec<(f64, DMat3)> = self.list.iter().map(|b| if b.asleep { (0.0, DMat3::ZERO) } else { (b.sh().inv_mass, b.inv_i()) }).collect();
            let mut cs: Vec<Contact> = Vec::with_capacity(raw.len());
            for r in raw {
                if self.list[r.a].asleep && r.b.is_none_or(|b| self.list[b].asleep) {
                    continue;
                }
                let ra = r.p - self.list[r.a].pos;
                let rb = r.b.map_or(DVec3::ZERO, |b| r.p - self.list[b].pos);
                let (ia, ib) = (inv[r.a], r.b.map_or((0.0, DMat3::ZERO), |b| inv[b]));
                let k = |d: DVec3| {
                    let x = ia.0 + ib.0 + (ia.1 * ra.cross(d)).cross(ra).dot(d) + (ib.1 * rb.cross(d)).cross(rb).dot(d);
                    if x > 0.0 { 1.0 / x } else { 0.0 }
                };
                let (t1, t2) = r.n.any_orthonormal_pair();
                let (ln, lt) = match self.warm.get(&r.key) {
                    Some(&(n, ln, lt)) if n.dot(r.n) > 0.99 => (ln, lt),
                    _ => (0.0, [0.0; 2]),
                };
                cs.push(Contact { a: r.a, b: r.b, n: r.n, depth: r.depth, key: r.key, ra, rb, t: [t1, t2], kn: k(r.n), kt: [k(t1), k(t2)], ln, lt, top: if r.b.is_none() { crate::belt::touched(ground.world, r.p, r.n) } else { DVec3::ZERO } });
            }
            let mut vel: Vec<(DVec3, DVec3)> = self.list.iter().map(|b| (b.v, b.w)).collect();
            for c in &cs {
                apply(&mut vel, &inv, c, c.n * c.ln + c.t[0] * c.lt[0] + c.t[1] * c.lt[1]);
            }
            let soft = {
                let omega = 2.0 * std::f64::consts::PI * HERTZ.min(0.25 / h);
                let a1 = 2.0 * ZETA + h * omega;
                let a2 = h * omega * a1;
                let a3 = 1.0 / (1.0 + a2);
                (omega / a1, a2 * a3, a3)
            };
            for _ in 0..ITERS {
                solve(&mut cs, &mut vel, &inv, Some(soft), h);
            }
            for (b, &(v, w)) in self.list.iter_mut().zip(&vel) {
                if !b.asleep {
                    b.pos += v * h;
                    b.rot = (b.rot + DQuat::from_xyzw(w.x, w.y, w.z, 0.0) * b.rot * (0.5 * h)).normalize();
                }
            }
            for _ in 0..RELAX {
                solve(&mut cs, &mut vel, &inv, None, h);
            }
            for (b, &(v, w)) in self.list.iter_mut().zip(&vel) {
                if !b.asleep {
                    b.v = v;
                    b.w = w;
                }
            }
            let asleep = |i: usize| self.list[i].asleep;
            self.warm = cs.iter().filter(|c| !asleep(c.a) && c.b.is_none_or(|b| !asleep(b))).map(|c| (c.key, (c.n, c.ln, c.lt))).collect();
        }
    }

    /// A world with a stone floor 9 x 9 a dozen layers over the ground (`fall`'s test place), and the cell over its
    /// middle.
    fn floor() -> (World, Block) {
        floor_on(512)
    }

    fn floor_on(n: i32) -> (World, Block) {
        let mut w = World::new(n, 32, 5);
        let g = w.air_over_ground(0, DVec3::new(0.3, 0.5, 0.8).normalize());
        let base = Block { pos: g.pos + IVec3::Z * 12, ..g };
        let stone = BLOCKS.id("stone");
        for di in -4..=4 {
            for dj in -4..=4 {
                w.set_block(Block { pos: base.pos + IVec3::new(di, dj, 0), ..base }, stone);
            }
        }
        (w, Block { pos: base.pos + IVec3::Z, ..base })
    }

    /// Open air is clear of ground, and a place over, beside or in it is not. (That a block said to be clear touches nothing is asked in
    /// `gather`, of every body of every test here.)
    #[test]
    fn a_block_in_open_air_asks_the_ground_nothing() {
        let (w, over) = floor();
        let ground = Ground::new(&w);
        let up = |n: f64| w.block_centre(over) + (w.block_centre(Block { pos: over.pos + IVec3::Z, ..over }) - w.block_centre(over)) * n;
        let r = 0.75f64.sqrt();
        assert!(ground.clear(up(2.0), r) && ground.clear(up(5.0), r));
        assert!(!ground.clear(up(0.5), r) && !ground.clear(up(0.0), r) && !ground.clear(up(-1.0), r));
        let beside = w.block_centre(Block { pos: over.pos + IVec3::new(5, 0, -1), ..over });
        assert!(!ground.clear(beside, r));
    }

    /// Nor does it touch anything where the grid leans: among pillars near a cube's corner, by its edge and in the open face, on the square grid
    /// and the old one, no point of a block said to be clear finds ground.
    #[test]
    fn clear_air_holds_no_ground_by_a_corner_or_an_edge() {
        let (stone, r) = (BLOCKS.id("stone"), 0.75f64.sqrt());
        let mut rnd = 1u64;
        let mut rnd = |n: i32| {
            rnd = rnd.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (rnd >> 33) as i32 % n
        };
        let mut said = 0;
        for (n, warp) in [(288, 1.0), (288, 0.0), (6144, 1.0), (6144, 0.0)] {
            let mut w = World::new(n, 32, 5);
            std::sync::Arc::get_mut(&mut std::sync::Arc::get_mut(&mut w.bodies).unwrap()[0]).unwrap().warp = warp;
            let m = (n / 16).min(128);
            for (i, j) in [(0, 0), (4, 4), (12, 3), (30, 30), (m, 2), (m, m), (m + 9, m / 2), (n / 2, 0), (n / 3, n / 2)] {
                let g = w.air_over_ground(0, w.bodies[0].dir(0, i as f64 + 6.0, j as f64 + 6.0)).pos.z + 6;
                let at = |x: i32, y: i32, z: i32| Block { body: 0, face: 0, pos: IVec3::new(i + x, j + y, g + z) };
                for _ in 0..5 {
                    let (x, y) = (rnd(12), rnd(12));
                    (0..4).for_each(|z| w.set_block(at(x, y, z), stone));
                }
                let ground = Ground::new(&w);
                for _ in 0..4000 {
                    let p = w.block_centre(at(rnd(12), rnd(12), rnd(5))) + DVec3::new(rnd(100) as f64, rnd(100) as f64, rnd(100) as f64) / 100.0 - 0.5;
                    if !ground.clear(p, r) {
                        continue;
                    }
                    said += 1;
                    for _ in 0..60 {
                        let d = (DVec3::new(rnd(200) as f64, rnd(200) as f64, rnd(200) as f64) - 100.0).normalize_or(DVec3::X);
                        assert!(ground.probe(p + d * r).is_none(), "n {n}, warp {warp}, by column {i} {j}: ground within {r} m of {p}");
                    }
                }
            }
        }
        assert!(said > 1000, "clear at {said} places");
    }

    /// Heavy debris is never at rest at the top of its way: it is over the speed for rest again before it would sleep, on Terra, Luna and lighter bodies.
    #[test]
    fn debris_does_not_sleep_in_the_air() {
        for g in [0.5, 1.6, 2.4, 3.7, 9.8, 25.0] {
            assert!(2.0 * calm(g) / g < SLEEP_T, "{g}");
        }
        assert_eq!(calm(9.8), SLEEP_HEAVY);
    }

    /// A cell set (bugs/2026-11-26_14-51-04): a break and a place outside the box keep every other block where it is,
    /// the box grown to hold it; a ray meets the nearest block and the cell before; a client's copy (`news`) follows.
    #[test]
    fn a_set_cell_keeps_the_rest_in_place_and_a_ray_finds_the_body() {
        let (dims, cells) = cube(2);
        let rot = DQuat::from_rotation_y(0.4) * DQuat::from_rotation_x(0.3);
        let mut b = Rigid { id: 3, dims, cells, pos: DVec3::new(5.0, 6.0, 7.0), rot, v: DVec3::ZERO, w: DVec3::ZERO, debris: false, asleep: true, idle: 0.0, shape: None, rest: (DVec3::new(5.0, 6.0, 7.0), rot), loose: None, wet: false };
        b.shape();
        let at = |b: &Rigid, c: IVec3, lo: IVec3| b.to_world((c - lo).as_dvec3() + 0.5);
        let was: Vec<DVec3> = (0..8).map(|k| at(&b, IVec3::new(k & 1, (k >> 1) & 1, k >> 2), IVec3::ZERO)).collect();
        assert!(b.set_cell(IVec3::new(0, 0, 0), AIR) && !b.asleep);
        assert!(b.set_cell(IVec3::new(-1, 1, 1), BLOCKS.id("dirt")));
        let lo = IVec3::new(-1, 0, 0);
        assert_eq!(b.dims, IVec3::new(3, 2, 2));
        for k in 1..8 {
            let c = IVec3::new(k & 1, (k >> 1) & 1, k >> 2);
            assert_eq!(b.cell(c - lo), BLOCKS.id("stone"));
            assert!((at(&b, c, lo) - was[k as usize]).length() < 1e-9, "block {c} moved");
        }
        // along the body's own x from outside: the dirt first, the face before it
        let eye = b.to_world(DVec3::new(-3.5, 1.5, 1.5));
        let (d, hit, before) = b.aim(eye, b.rot * DVec3::X, 6.0).expect("a hit");
        assert_eq!((hit, before), (IVec3::new(0, 1, 1), IVec3::new(-1, 1, 1)));
        assert!((d - 3.5).abs() < 1e-9, "{d}");
        assert!(b.aim(eye, -(b.rot * DVec3::X), 6.0).is_none(), "nothing behind");
        let mut mine = Bodies::default();
        mine.news(std::slice::from_ref(&b), &[], &[]);
        mine.news(&[], &[(3, [1.0, 2.0, 3.0], DQuat::IDENTITY.to_array())], &[]);
        assert_eq!((mine.list[0].cells.clone(), mine.list[0].pos), (b.cells.clone(), DVec3::new(1.0, 2.0, 3.0)));
        mine.news(&[], &[], &[3]);
        assert!(mine.list.is_empty());
    }

    fn cube(n: i32) -> (IVec3, Vec<u16>) {
        (IVec3::splat(n), vec![BLOCKS.id("stone"); (n * n * n) as usize])
    }

    fn run(bodies: &mut Bodies, w: &World, secs: f64) {
        for _ in 0..(secs / DT) as usize {
            bodies.step(w);
        }
    }

    /// The height of a body's centre over the floor's top, m (the floor's top is the layer of cell `over`).
    fn height(w: &World, over: Block, p: DVec3) -> f64 {
        let body = &w.bodies[over.body as usize];
        (p - body.centre).length() - body.layer_r(over.pos.z as f64)
    }

    #[test]
    fn a_block_dropped_on_the_floor_comes_to_rest_on_it_and_sleeps() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let mut bodies = Bodies::default();
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let (d, c) = cube(1);
        bodies.spawn(d, c, w.block_centre(over) + up * 2.0, turn, false);
        run(&mut bodies, &w, 3.0);
        let b = &bodies.list[0];
        let hgt = height(&w, over, b.pos);
        assert!((hgt - 0.5).abs() < 0.03, "rests with its middle half a metre over the floor, not {hgt}");
        assert!(b.asleep, "asleep after 3 s");
    }

    #[test]
    fn a_tumbling_block_never_falls_through_the_ground_and_never_gains_energy() {
        let (w, over) = floor();
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mut bodies = Bodies::default();
        let (d, c) = cube(1);
        bodies.spawn(d, c, w.block_centre(over) + up * 3.0, DQuat::from_euler(glam::EulerRot::XYZ, 0.7, 1.1, 0.3), false);
        bodies.list[0].w = DVec3::new(3.0, -5.0, 2.0);
        bodies.list[0].v = up * -4.0;
        let g = w.gravity(bodies.list[0].pos).length();
        let energy = |b: &Rigid| {
            let i = DMat3::from_quat(b.rot) * b.sh().inv_ib.inverse() * DMat3::from_quat(b.rot).transpose();
            0.5 * b.v.length_squared() + 0.5 * b.w.dot(i * b.w) * b.sh().inv_mass + g * height(&w, over, b.pos)
        };
        let mut lowest = f64::MAX;
        for _ in 0..300 {
            let e0 = energy(&bodies.list[0]);
            bodies.step(&w);
            let b = &bodies.list[0];
            assert!(energy(b) - e0 < 0.05, "gained {} J/kg in a tick", energy(b) - e0);
            lowest = lowest.min(height(&w, over, b.pos));
        }
        assert!(lowest > 0.45, "its middle stayed over the floor: lowest {lowest}");
    }

    #[test]
    fn a_stack_of_five_stands_and_two_runs_hash_alike() {
        let go = || {
            let (w, over) = floor();
            let (turn, _) = cell_turn(&w, over);
            let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
            let mut bodies = Bodies::default();
            for k in 0..5 {
                let (d, c) = cube(1);
                let side = turn * DVec3::new(if k % 2 == 0 { 0.02 } else { -0.02 }, 0.0, 0.0);
                bodies.spawn(d, c, w.block_centre(over) + up * (k as f64 * 1.01 + 0.02) + side, turn, false);
            }
            run(&mut bodies, &w, 6.0);
            let top = height(&w, over, bodies.list[4].pos);
            (top, bodies.awake(), bodies.hash())
        };
        let (top, awake, h1) = go();
        assert!((top - 4.5).abs() < 0.05, "the top block's middle 4.5 m over the floor, not {top}");
        assert_eq!(awake, 0, "all asleep");
        assert_eq!(go().2, h1, "the same hash twice");
    }

    #[test]
    fn debris_at_rest_snaps_into_the_grid_cell_by_cell_and_is_gone() {
        let (mut w, over) = floor_on(6144);
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mut bodies = Bodies::default();
        let (d, c) = cube(2);
        let id = bodies.spawn(d, c, w.block_centre(over) + up * 1.5, turn, true);
        run(&mut bodies, &w, 3.0);
        assert!(bodies.get(id).unwrap().asleep);
        let mut changed = vec![];
        bodies.settle(&mut w, &mut changed);
        assert!(bodies.list.is_empty(), "the debris is gone");
        assert_eq!(changed.len(), 8, "its 8 blocks are in the grid");
        let stone = BLOCKS.id("stone");
        for &(b, m) in &changed {
            assert!(m == stone && w.block(b) == stone && (over.pos.z..over.pos.z + 3).contains(&b.pos.z), "{b:?} {m} over {over:?}");
        }
        let distinct: BTreeSet<_> = changed.iter().map(|(b, _)| (b.face, b.pos.to_array())).collect();
        assert_eq!(distinct.len(), 8, "8 cells, none twice");
        assert_eq!(bodies.take_news().1, vec![id]);
    }

    /// Debris at rest across a cube face's edge snaps into real cells of both faces, never into a column past the
    /// edge (review of 0227: a cell on no face was written, lost, and its tick's edits refused by every client).
    #[test]
    fn debris_across_a_face_edge_snaps_into_real_cells() {
        let mut w = World::new(512, 32, 5);
        let n = w.bodies[0].n;
        let g = w.air_over_ground(0, DVec3::new(1.0, 0.999, 0.2).normalize());
        let base = Block { pos: g.pos + IVec3::Z * 12, ..g };
        let stone = BLOCKS.id("stone");
        for di in -6..=6 {
            for dj in -6..=6 {
                let (f, i, j) = fold(base.face as usize, base.pos.x + di, base.pos.y + dj, n);
                w.set_block(Block { body: 0, face: f as u8, pos: IVec3::new(i, j, base.pos.z) }, stone);
            }
        }
        let over = Block { pos: base.pos + IVec3::Z, ..base };
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mut bodies = Bodies::default();
        let (d, c) = cube(3);
        bodies.spawn(d, c, w.block_centre(over) + up * 2.0, turn, true);
        run(&mut bodies, &w, 4.0);
        let mut changed = vec![];
        bodies.settle(&mut w, &mut changed);
        assert_eq!(changed.len(), 27);
        let faces: BTreeSet<u8> = changed.iter().map(|(b, _)| b.face).collect();
        assert!(faces.len() > 1, "it lies across the edge: {faces:?}");
        for (b, _) in &changed {
            assert!((0..n).contains(&b.pos.x) && (0..n).contains(&b.pos.y), "{b:?} is on no face");
            assert_eq!(w.block(*b), stone);
        }
    }

    /// A sleeping body wakes when the ground under it changes (review of 0227: a build over a dug hole floated).
    #[test]
    fn a_sleeping_body_wakes_and_falls_when_its_floor_is_dug() {
        let (mut w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mut bodies = Bodies::default();
        let (d, c) = cube(1);
        bodies.spawn(d, c, w.block_centre(over) + up * 0.6, turn, false);
        run(&mut bodies, &w, 2.0);
        assert!(bodies.list[0].asleep);
        // a hole 3 x 3 under it: a column of this small planet is narrower than the body's metre
        for di in -1..=1 {
            for dj in -1..=1 {
                let under = Block { pos: over.pos + IVec3::new(di, dj, -1), ..over };
                w.set_block(under, AIR);
                bodies.wake_near(&w, under);
            }
        }
        run(&mut bodies, &w, 1.0);
        let body = &w.bodies[0];
        let hgt = (bodies.list[0].pos - body.centre).length() - body.layer_r(over.pos.z as f64);
        assert!(hgt < 0.0, "it fell into the hole: {hgt}");
    }

    #[test]
    fn a_build_at_rest_stays_a_body() {
        let (mut w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mut bodies = Bodies::default();
        let (d, c) = cube(2);
        bodies.spawn(d, c, w.block_centre(over) + up * 1.5, turn, false);
        run(&mut bodies, &w, 3.0);
        let mut changed = vec![];
        bodies.settle(&mut w, &mut changed);
        assert_eq!(bodies.list.len(), 1);
        assert!(changed.is_empty());
    }

    #[test]
    fn bodies_round_trip_through_postcard_and_carry_on_alike() {
        let (w, over) = floor();
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mut a = Bodies::default();
        let (d, c) = cube(2);
        a.spawn(d, c, w.block_centre(over) + up * 4.0, DQuat::from_rotation_x(0.3), false);
        run(&mut a, &w, 0.2);
        let mut b: Bodies = postcard::from_bytes(&postcard::to_stdvec(&a).unwrap()).unwrap();
        // warm starts are not saved: both go on from cold
        a.warm.clear();
        a.deep.clear();
        run(&mut a, &w, 1.0);
        run(&mut b, &w, 1.0);
        assert_eq!(a.hash(), b.hash());
    }

    /// A loose stack of `size` metres and `kg` (ADR 0341) let go at `p`, turned by `rot`, moving at `v`.
    fn loose(bodies: &mut Bodies, item: u16, size: DVec3, kg: f64, p: DVec3, rot: DQuat, v: DVec3) -> u32 {
        let l = Loose { stack: crate::items::Stack::new(item, 1), size, kg, wait: (0, 0), mark: 0 };
        bodies.spawn_loose(l, p, rot, v, DVec3::ZERO)
    }

    /// ADR 0341: a flat stack (30 x 30 x 6 cm) let go tilted a metre over the floor lands flat on it and sleeps.
    #[test]
    fn a_loose_stack_lands_flat_and_sleeps() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mut bodies = Bodies::default();
        let rot = turn * DQuat::from_rotation_x(0.5) * DQuat::from_rotation_y(0.3);
        loose(&mut bodies, BLOCKS.id("stone"), DVec3::new(0.3, 0.3, 0.06), 2.0, w.block_centre(over) + up * 0.5, rot, DVec3::ZERO);
        run(&mut bodies, &w, 4.0);
        let b = &bodies.list[0];
        let hgt = height(&w, over, b.pos);
        assert!((hgt - 0.03).abs() < 0.015, "rests 3 cm over the floor, not {hgt}");
        assert!((b.rot * DVec3::Z).dot(up).abs() > 0.99, "flat: {}", (b.rot * DVec3::Z).dot(up));
        assert!(b.asleep, "asleep after 4 s");
    }

    /// ADR 0341: a death's 36 stacks let go at once, jumbled, fall into a heap: low and spread, not a tower, none in
    /// the floor, all asleep within 8 s.
    #[test]
    fn thirty_six_stacks_let_go_at_once_heap_low_and_spread() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let (t1, t2) = up.any_orthonormal_pair();
        let mut bodies = Bodies::default();
        let mut r = 12345u64;
        let mut rnd = || {
            r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (r >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        for k in 0..36 {
            let size = if k % 3 == 0 { DVec3::splat(0.2) } else { DVec3::new(0.3, 0.3, 0.06) };
            let p = w.block_centre(over) + up * (0.6 + k as f64 * 0.02) + t1 * rnd() * 0.3 + t2 * rnd() * 0.3;
            let rot = turn * DQuat::from_euler(glam::EulerRot::XYZ, rnd() * 3.0, rnd() * 3.0, rnd() * 3.0);
            let v = t1 * rnd() * 1.5 + t2 * rnd() * 1.5 + up * rnd();
            loose(&mut bodies, BLOCKS.id("stone"), size, 3.0, p, rot, v);
        }
        let t0 = std::time::Instant::now();
        run(&mut bodies, &w, 8.0);
        eprintln!("36 stacks stepped 8 s in {:.0} ms", t0.elapsed().as_secs_f64() * 1000.0);
        let hs: Vec<f64> = bodies.list.iter().map(|b| height(&w, over, b.pos)).collect();
        let top = hs.iter().cloned().fold(f64::MIN, f64::max);
        let low = hs.iter().cloned().fold(f64::MAX, f64::min);
        let mid = bodies.list.iter().map(|b| b.pos).sum::<DVec3>() / 36.0;
        let spread = bodies.list.iter().map(|b| { let d = b.pos - mid; (d - up * d.dot(up)).length() }).fold(0.0, f64::max);
        let awake = bodies.awake();
        eprintln!("36 stacks: the highest middle {top:.2} m, the lowest {low:.3}, spread {spread:.2} m, {awake} awake");
        assert!(low > 0.0, "none in the floor: {low}");
        assert!(top < 0.8, "a heap, not a tower: {top}");
        assert!(spread > 0.3, "spread: {spread}");
        assert_eq!(awake, 0, "all asleep");
    }

    /// bugs/2026-12-09_19-45-46: a death's 18 stacks let go under a low roof start at one point, their centres alike to
    /// the bit. Parted along one fixed axis they never parted: the heap slid on as one, awake, every pair deep (88
    /// contacts a pair, 99 % of the save's) and the rigid step 90 ms a tick. They part, and sleep, as a heap does.
    #[test]
    fn stacks_let_go_at_one_point_part_and_sleep() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let p = w.block_centre(over) + up * 0.3;
        // each turned its own way, and all turned alike (the save's: poses alike to the bit)
        for twist in [0.37, 0.0] {
            let mut bodies = Bodies::default();
            for k in 0..18 {
                let rot = turn * DQuat::from_rotation_z(k as f64 * twist);
                loose(&mut bodies, BLOCKS.id("stone"), DVec3::new(0.3, 0.3, 0.06), 2.0, p, rot, DVec3::ZERO);
            }
            run(&mut bodies, &w, 8.0);
            let near = |i: usize| (0..18).filter(|&j| j != i).map(|j| bodies.list[i].pos.distance(bodies.list[j].pos)).fold(f64::MAX, f64::min);
            let closest = (0..18).map(near).fold(f64::MAX, f64::min);
            let far = bodies.list.iter().map(|b| b.pos.distance(p)).fold(0.0, f64::max);
            eprintln!("18 stacks from one point, twist {twist}: closest pair {closest:.3} m, the farthest {far:.2} m from it, {} awake", bodies.awake());
            assert!(closest > 0.02, "parted: the closest pair's centres {closest} m apart");
            assert!(far < 3.0, "a heap round the point, not scattered: {far} m");
            assert_eq!(bodies.awake(), 0, "all asleep");
        }
    }

    /// ADR 0341: in a column of water a log's 20 cm cube let go under the surface comes up and floats there, an iron
    /// one sinks to the floor.
    #[test]
    fn a_loose_log_floats_and_iron_sinks() {
        let (mut w, over) = floor();
        {
            let World { bodies, edits, water, time, .. } = &mut w;
            let g = crate::world::Solid::at(bodies, edits, *time);
            assert!(water.pour(&g, World::col(over), over.pos.z, 3 * crate::liquid::U));
        }
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let top = w.fluid_surface(w.block_centre(over)).expect("water").0;
        // each alone (the iron let go over the log would press it down): from 1.5 m up, under the water's top
        let at = w.block_centre(over) + up * 1.5;
        let s = DVec3::splat(0.2);
        let alone = |kg: f64| {
            let mut bodies = Bodies::default();
            loose(&mut bodies, BLOCKS.id("log"), s, kg, at, turn, DVec3::ZERO);
            run(&mut bodies, &w, 8.0);
            bodies.list[0].clone()
        };
        let (log, iron) = (alone(0.008 * 600.0), alone(0.008 * 7874.0));
        let r = |b: &Rigid| (b.pos - w.bodies[0].centre).length();
        eprintln!("the log's middle {:.3} m from the surface, the iron's {:.3} over the floor", r(&log) - top, height(&w, over, iron.pos));
        // floating, 0.6 of it under: its middle 0.02 m under the surface
        assert!((r(&log) - top + 0.02).abs() < 0.03, "the log floats: {}", r(&log) - top);
        assert!((height(&w, over, iron.pos) - 0.1).abs() < 0.03, "the iron on the floor: {}", height(&w, over, iron.pos));
    }

    /// ADR 0341: a loose stack given a circle's speed high over the planet goes round it on that circle, as anything
    /// does under `World::gravity`: its height kept within 1 % over a quarter turn.
    #[test]
    fn a_loose_stack_on_an_orbit_keeps_it() {
        let w = World::new(512, 32, 5);
        let c = w.bodies[0].centre;
        let r0 = w.bodies[0].radius * 3.0;
        let p = c + DVec3::X * r0;
        let g = w.gravity(p).length();
        let v = (g * r0).sqrt();
        let mut bodies = Bodies::default();
        loose(&mut bodies, BLOCKS.id("stone"), DVec3::splat(0.2), 10.0, p, DQuat::IDENTITY, DVec3::Y * v);
        let quarter = std::f64::consts::FRAC_PI_2 * r0 / v;
        run(&mut bodies, &w, quarter);
        let b = &bodies.list[0];
        let r = (b.pos - c).length();
        eprintln!("after a quarter turn ({quarter:.0} s at {v:.1} m/s) {r:.1} m from the centre, of {r0:.1}");
        assert!((r / r0 - 1.0).abs() < 0.01, "{r} of {r0}");
        assert!((b.pos - c).normalize().dot(DVec3::Y) > 0.97, "a quarter of the way round");
    }

    /// ADR 0449: the islands part the bodies (each once, in index order), are in order of their lowest index, and
    /// each holds an awake body.
    fn islands_ordered(b: &Bodies, w: &World) -> usize {
        let is = b.islands(w);
        let all: Vec<usize> = is.iter().flat_map(|(m, _)| m.iter().copied()).collect();
        let mut sorted = all.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), all.len(), "a body in two islands");
        assert!(is.iter().all(|(m, _)| m.windows(2).all(|p| p[0] < p[1]) && m.iter().any(|&i| !b.list[i].asleep)));
        assert!(is.windows(2).all(|p| p[0].0[0] < p[1].0[0]), "islands in order of their lowest index");
        is.len()
    }

    /// ADR 0449: `steps` steps of the islands' step and of today's (one count for every body) from one state, alike to
    /// the bit after each (every body's pose, motion, sleep, the warm starts and the deep pairs); the most islands seen.
    fn alike_to_the_reference(start: &Bodies, w: &World, steps: usize, what: &str) -> usize {
        let (mut a, mut b) = (start.clone(), start.clone());
        let mut most = 0;
        for k in 0..steps {
            for x in [&mut a, &mut b] {
                for r in &mut x.list {
                    r.shape();
                }
            }
            most = most.max(islands_ordered(&a, w));
            a.step(w);
            b.step_ref(w);
            // (the reference does not count its contacts, nor know crowds)
            (a.contacts_made, a.settled, a.moving) = (0, b.settled, b.moving);
            assert!(format!("{a:?}") == format!("{b:?}"), "{what}: the islands' step differs from the reference after step {k}");
        }
        most
    }

    /// ADR 0449: wherever every island needs the count the fastest body gives them all, the islands' step is today's to
    /// the bit: all slow, all fast, a heap, sleepers struck.
    #[test]
    fn the_islands_step_is_the_reference_where_every_island_takes_its_count() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mid = w.block_centre(over);
        let (d, c) = cube(1);
        // all slow: four cubes apart and a stack, dropped
        let mut slow = Bodies::default();
        for (x, y) in [(-3.0, -3.0), (3.0, -3.0), (-3.0, 3.0), (3.0, 3.0)] {
            slow.spawn(d, c.clone(), mid + turn * DVec3::new(x, y, 0.0) + up * 1.2, turn * DQuat::from_rotation_x(0.3), false);
        }
        loose(&mut slow, BLOCKS.id("stone"), DVec3::new(0.3, 0.3, 0.06), 2.0, mid + up * 0.6, turn, DVec3::ZERO);
        assert!(alike_to_the_reference(&slow, &w, 150, "all slow") > 1);
        // all fast: far over the planet, 150 m/s each (8 substeps), two side by side as one
        let mut fast = Bodies::default();
        let (c0, r0) = (w.bodies[0].centre, w.bodies[0].radius + 300.0);
        for (k, dir) in [DVec3::X, DVec3::Y, DVec3::NEG_Z, DVec3::Z].into_iter().enumerate() {
            let id = fast.spawn(d, c.clone(), c0 + dir * r0, DQuat::from_rotation_y(k as f64), false);
            let b = fast.list.iter_mut().find(|b| b.id == id).unwrap();
            (b.v, b.w) = (dir.any_orthonormal_vector() * 150.0, DVec3::new(3.0, -2.0, 1.0));
        }
        fast.spawn(d, c.clone(), c0 + DVec3::X * r0 + DVec3::X * 1.02, DQuat::IDENTITY, false);
        fast.list[4].v = fast.list[0].v;
        assert!(alike_to_the_reference(&fast, &w, 30, "all fast") > 1);
        // a heap: twelve stacks let go over each other (far enough apart to be solved, the reference pours none) and a stack of three
        let mut heap = Bodies::default();
        for k in 0..3 {
            heap.spawn(d, c.clone(), mid + turn * DVec3::new(2.5, 0.0, 0.0) + up * (k as f64 * 1.01 + 0.52), turn, false);
        }
        for k in 0..12 {
            let rot = turn * DQuat::from_euler(glam::EulerRot::XYZ, k as f64 * 0.7, k as f64 * 0.3, 0.0);
            loose(&mut heap, BLOCKS.id("stone"), if k % 3 == 0 { DVec3::splat(0.2) } else { DVec3::new(0.3, 0.3, 0.06) }, 3.0, mid - turn * DVec3::X * 1.5 + up * (0.5 + k as f64 * 0.2), rot, turn * DVec3::new((k % 4) as f64 * 0.3 - 0.5, 0.0, 0.0));
        }
        alike_to_the_reference(&heap, &w, 240, "a heap");
        let mut met = heap.clone();
        run(&mut met, &w, 0.5);
        assert!(met.contacts_made > 0 && met.out.iter().all(|o| !o), "the heap is solved, not poured");
        // sleepers struck: three cubes at rest, one thrown at them
        let mut struck = Bodies::default();
        for x in [-1.0, 0.0, 1.0] {
            struck.spawn(d, c.clone(), mid + turn * DVec3::new(x * 1.05, 0.0, 0.0) + up * 0.52, turn, false);
        }
        for _ in 0..240 {
            struck.step_ref(&w);
        }
        assert_eq!(struck.awake(), 0, "the three asleep");
        struck.spawn(d, c.clone(), mid + turn * DVec3::new(-3.6, 0.0, 0.0) + up * 0.6, turn, false);
        struck.list[3].v = turn * DVec3::X * 8.0;
        alike_to_the_reference(&struck, &w, 90, "sleepers struck");
        assert!(struck.list.len() == 4);
    }

    /// ADR 0449: a slow body steps the same to the bit whether or not a fast one tumbles on the planet's far side
    /// (today's one count for all gave it the fast one's substeps).
    #[test]
    fn a_slow_body_steps_alike_beside_a_fast_one_far_away() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let go = |fast: bool, step: fn(&mut Bodies, &World)| {
            let mut bodies = Bodies::default();
            let (d, c) = cube(1);
            bodies.spawn(d, c.clone(), w.block_centre(over) + up * 1.5, turn * DQuat::from_rotation_x(0.4), false);
            if fast {
                bodies.spawn(d, c, w.bodies[0].centre - up * (w.bodies[0].radius + 50.0), DQuat::IDENTITY, false);
                (bodies.list[1].v, bodies.list[1].w) = (-up * 150.0, DVec3::new(20.0, 5.0, -3.0));
            }
            for _ in 0..60 {
                step(&mut bodies, &w);
            }
            let b = &bodies.list[0];
            format!("{:?}", (b.pos, b.rot, b.v, b.w, b.asleep, b.idle))
        };
        assert_eq!(go(true, Bodies::step), go(false, Bodies::step));
        // (the reference does see it: one count for all)
        assert_ne!(go(true, Bodies::step_ref), go(false, Bodies::step_ref));
    }

    /// ADR 0449: a fast body flying at a sleeper from outside its reach strikes it within the step, as today's does; a
    /// rod carries the blow on to a sleeper beyond both reaches (islands grow by their fastest).
    #[test]
    fn a_fast_body_strikes_across_the_islands_bounds() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mid = w.block_centre(over);
        let x = turn * DVec3::X;
        let (d, c) = cube(1);
        // a sleeper on the floor, a cube at 100 m/s 1.5 m from it: through the gap within one step
        let mut gap = Bodies::default();
        gap.spawn(d, c.clone(), mid + up * 0.5, turn, false);
        for _ in 0..240 {
            gap.step_ref(&w);
        }
        assert_eq!(gap.awake(), 0);
        gap.spawn(d, c.clone(), mid - x * 1.5 + up * 0.5, turn, false);
        gap.list[1].v = x * 100.0;
        let mut r = gap.clone();
        alike_to_the_reference(&gap, &w, 1, "struck across a gap");
        r.step(&w);
        assert!(!r.list[0].asleep && r.list[0].v.dot(x) > 1.0, "struck: {}", r.list[0].v);
        assert!((r.list[1].pos - r.list[0].pos).dot(x) < 0.0, "not through it");
        // in the air: a 2 m cube at 120 m/s, a rod 4 m long asleep along its way, a cube asleep 1 m past the rod's end
        let mut relay = Bodies::default();
        let at = mid + up * 30.0;
        let (d2, c2) = cube(2);
        relay.spawn(d2, c2, at - x * 3.1, turn, false);
        relay.spawn(IVec3::new(4, 1, 1), vec![BLOCKS.id("stone"); 4], at, turn, false);
        relay.spawn(d, c, at + x * 3.5, turn, false);
        relay.list[0].v = x * 120.0;
        for b in &mut relay.list[1..] {
            b.asleep = true;
        }
        for b in &mut relay.list {
            b.shape();
        }
        // (the cube beyond is out of the fast one's own reach and of the rod's: only the island's growth takes it in)
        assert_eq!(relay.islands(&w).len(), 1);
        let mut r = relay.clone();
        alike_to_the_reference(&relay, &w, 1, "struck through a rod");
        r.step(&w);
        assert!(!r.list[2].asleep && r.list[2].v.dot(x) > 1.0, "the cube beyond struck: {}", r.list[2].v);
    }

    /// ADR 0449: a fast body at the end of a long row of sleepers would grow its island one round a few sleepers;
    /// past `GROW_ROUNDS` every body is one island (a lone sleeper far off too), the step before the islands.
    #[test]
    fn a_long_row_of_sleepers_is_one_island_past_the_rounds() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let (x, at) = (turn * DVec3::X, w.block_centre(over) + up * 30.0);
        let (d, c) = cube(1);
        let mut row = Bodies::default();
        row.spawn(d, c.clone(), at, turn, false);
        row.list[0].v = x * 120.0;
        for k in 1..=30 {
            row.spawn(d, c.clone(), at + x * (k as f64 * 2.33), turn, false);
        }
        row.spawn(d, c, at - x * 100.0, turn, false);
        for b in &mut row.list {
            b.shape();
        }
        for b in &mut row.list[1..] {
            b.asleep = true;
        }
        let is = row.islands(&w);
        assert!(is.len() == 1 && is[0].0.len() == 32, "one island of all 32: {:?}", is.iter().map(|i| i.0.len()).collect::<Vec<_>>());
        alike_to_the_reference(&row, &w, 4, "a long row");
    }

    /// ADR 0449: a seeded heap of mixed speeds (fast ones thrown into slow ones, some asleep) stepped for 300 steps
    /// with `substep`'s check live: no body of one island ever near enough to one of another for a contact.
    #[test]
    fn a_heap_of_mixed_speeds_never_touches_across_islands() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mid = w.block_centre(over);
        let mut r = 987654321u64;
        let mut rnd = || {
            r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (r >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        let mut heap = Bodies::default();
        let (d, c) = cube(1);
        for k in 0..30 {
            let p = mid + turn * DVec3::new(rnd() * 7.0, rnd() * 7.0, 0.0) + up * (0.6 + (k % 4) as f64 * 1.1);
            let rot = turn * DQuat::from_euler(glam::EulerRot::XYZ, rnd() * 3.0, rnd() * 3.0, rnd() * 3.0);
            let id = if k % 3 == 0 { heap.spawn(d, c.clone(), p, rot, false) } else { loose(&mut heap, BLOCKS.id("stone"), DVec3::new(0.3, 0.3, 0.1), 3.0, p, rot, DVec3::ZERO) };
            let b = heap.list.iter_mut().find(|b| b.id == id).unwrap();
            // a fifth thrown fast at the middle, a fifth asleep, the rest slow
            match k % 5 {
                0 => b.v = (mid + up * 0.5 - p).normalize() * (80.0 + rnd() * 80.0),
                1 => b.asleep = true,
                _ => b.v = turn * DVec3::new(rnd(), rnd(), rnd()) * 4.0,
            }
        }
        let mut counts = BTreeSet::new();
        for _ in 0..300 {
            for b in &mut heap.list {
                b.shape();
            }
            counts.extend(heap.islands(&w).iter().map(|i| i.1));
            heap.step(&w);
        }
        assert!(counts.len() > 1, "islands at more than one count: {counts:?}");
    }

    /// A stack set down gently on a sleeping body has no warm start against it (the sleeper is a wall), yet comes to
    /// rest on it and sleeps within 3 s, near where it was set down.
    #[test]
    fn a_stack_dropped_on_a_sleeper_settles_and_sleeps() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mid = w.block_centre(over);
        let flat = DVec3::new(0.3, 0.3, 0.06);
        // on a deck 5 x 5 x 1 asleep on the floor
        let mut bodies = Bodies::default();
        let deck = bodies.spawn(IVec3::new(5, 5, 1), vec![BLOCKS.id("stone"); 25], mid + up * 0.02, turn, false);
        run(&mut bodies, &w, 2.0);
        assert!(bodies.get(deck).unwrap().asleep, "the deck asleep");
        let top = bodies.get(deck).unwrap().pos + up * 0.5;
        let s = loose(&mut bodies, BLOCKS.id("stone"), flat, 2.0, top + up * 0.031, turn, DVec3::ZERO);
        // and on a stack asleep on the floor, beside it
        let side = mid + turn * DVec3::new(3.5, 0.0, 0.0) - up * 0.47;
        let under = loose(&mut bodies, BLOCKS.id("stone"), DVec3::splat(0.2), 3.0, side + up * 0.1, turn, DVec3::ZERO);
        run(&mut bodies, &w, 2.0);
        assert!(bodies.get(under).unwrap().asleep, "the stack under asleep");
        let t = loose(&mut bodies, BLOCKS.id("stone"), flat, 2.0, side + up * 0.131, turn, DVec3::ZERO);
        for _ in 0..(3.0 / DT) as usize {
            bodies.step(&w);
            assert!(bodies.get(deck).unwrap().asleep && bodies.get(under).unwrap().asleep, "the sleepers kept asleep");
        }
        for (id, over_p, what) in [(s, top, "on the deck"), (t, side, "on the stack")] {
            let b = bodies.get(id).unwrap();
            let off = b.pos - over_p;
            let drift = (off - up * off.dot(up)).length();
            assert!(b.asleep, "{what}: asleep after 3 s (v {}, w {})", b.v.length(), b.w.length());
            assert!(off.dot(up) > 0.0 && drift < 0.15, "{what}: on it, near where it fell: {} up, {drift} aside", off.dot(up));
        }
    }

    /// What only rocks on the spot wakes no sleeper (`ROCK_T`), but what goes does, however gently: a deck that sinks or
    /// slides off at 0.3 m/s from its rest takes the stack asleep on it along.
    #[test]
    fn a_slow_deck_wakes_the_stack_asleep_on_it() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let flat = DVec3::new(0.3, 0.3, 0.06);
        let stone = BLOCKS.id("stone");
        for way in [-up, up, turn * DVec3::X] {
            let mut bodies = Bodies::default();
            let start = w.block_centre(over) + up * 3.0;
            let deck = bodies.spawn(IVec3::new(5, 5, 1), vec![stone; 25], start, turn, false);
            let s = loose(&mut bodies, stone, flat, 2.0, start + up * 0.529, turn, DVec3::ZERO);
            // (both asleep, their still spells over)
            bodies.list.iter_mut().for_each(|b| (b.asleep, b.idle) = (true, SLEEP_T));
            for k in 0..(2.0 / DT) as usize {
                let b = bodies.get_mut(deck).unwrap();
                (b.pos, b.rot, b.v, b.w, b.asleep) = (start + way * 0.3 * k as f64 * DT, turn, way * 0.3, DVec3::ZERO, false);
                bodies.step(&w);
            }
            let off = bodies.get(s).unwrap().pos - bodies.get(deck).unwrap().pos;
            let aside = (off - up * off.dot(up)).length();
            assert!((off.dot(up) - 0.53).abs() < 0.03 && aside < 0.1, "along with the deck: {:.3} up, {aside:.3} aside", off.dot(up));
        }
    }

    /// A deck 13 m long tipping about its middle at 0.025 rad/s is on the spot by CREEP_TURN for most of a second: the
    /// stack asleep 6 m out must not stay in the air as that end sinks from under it at 0.15 m/s.
    #[test]
    fn a_long_deck_tipping_slowly_wakes_the_stack_at_its_end() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let stone = BLOCKS.id("stone");
        let mut bodies = Bodies::default();
        let start = w.block_centre(over) + up * 5.0;
        let deck = bodies.spawn(IVec3::new(13, 3, 1), vec![stone; 39], start, turn, false);
        let s = loose(&mut bodies, stone, DVec3::new(0.3, 0.3, 0.06), 2.0, start + turn * DVec3::X * 6.0 + up * 0.529, turn, DVec3::ZERO);
        bodies.list.iter_mut().for_each(|b| (b.asleep, b.idle) = (true, SLEEP_T));
        let (rate, axis) = (0.025, turn * DVec3::Y);
        for k in 0..(3.0 / DT) as usize {
            let b = bodies.get_mut(deck).unwrap();
            (b.pos, b.rot, b.v, b.w, b.asleep) = (start, DQuat::from_axis_angle(axis, rate * k as f64 * DT) * turn, DVec3::ZERO, axis * rate, false);
            bodies.step(&w);
        }
        let deck = bodies.get(deck).unwrap();
        let over = (deck.rot.inverse() * (bodies.get(s).unwrap().pos - deck.pos)).z;
        assert!((over - 0.53).abs() < 0.03, "on the deck, not {:.2} m over it", over - 0.53);
    }

    /// And a slow push goes through a row of three stacks asleep: none is left behind for the block to run into. From
    /// many starts, since the row may give way: one stack squeezed out of it, the last is a stack's width nearer.
    #[test]
    fn a_slow_push_goes_through_a_row_of_sleepers() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let (stone, x) = (BLOCKS.id("stone"), turn * DVec3::X);
        for (k, speed) in (0..12).map(|k| (k as f64, [0.3, 0.4, 0.5][k % 3])) {
            let mut bodies = Bodies::default();
            let start = w.block_centre(over) - x * (2.0 + k * 1e-3) + up * (0.01 + k % 7.0 * 1e-3);
            let block = bodies.spawn(IVec3::ONE, vec![stone], start, turn, false);
            let apart = 0.31 + k % 5.0 * 1e-3;
            let row: Vec<u32> = (0..3).map(|n| loose(&mut bodies, stone, DVec3::splat(0.3), 5.0, start + x * (0.68 + apart * n as f64) - up * 0.36, turn, DVec3::ZERO)).collect();
            run(&mut bodies, &w, 2.0);
            assert_eq!(bodies.awake(), 0, "all asleep before the push");
            for _ in 0..(3.0 / DT) as usize {
                let b = bodies.get_mut(block).unwrap();
                (b.v, b.w, b.asleep) = (x * speed, DVec3::ZERO, false);
                bodies.step(&w);
            }
            let at = |id: u32| (bodies.get(id).unwrap().pos - start).dot(x);
            // (asleep where it lay it would be 1.30 m from the start, 0.75 or less before the block; two abreast of it, 0.95)
            assert!(at(block) > 0.5 && at(row[2]) - at(block) > 0.85, "start {k}: the last of the row {:.2} m before the block, which went {:.2}", at(row[2]) - at(block), at(block));
        }
    }

    /// Two alike lined up over each other touch only at each other's rims, where the side face is as near as the top:
    /// pushed aside alone, the upper sank half way into the lower and slept there. Laid, let go a little over it, and
    /// off by next to nothing or more, it lies on its top; and one already in it (an older save's) comes out.
    #[test]
    fn a_stack_lies_on_one_like_it_right_under() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let base = w.block_centre(over) - up * 0.5;
        let mut sunk = vec![];
        for size in [DVec3::splat(0.26), DVec3::splat(0.2), DVec3::new(0.3, 0.3, 0.06), DVec3::new(0.2, 0.2, 0.3)] {
            for off in [0.0, 1e-9, 1e-4, 1e-3, 3e-3, 0.01, 0.03] {
                for (twist, gap) in [(0.0, 0.0), (0.0, 0.03), (0.0, 0.3), (0.001, 0.0), (0.1, 0.01), (0.0, -0.1), (0.0, -0.3), (0.001, -0.4), (0.0, -0.49)] {
                    // (let go in it: by that share of its height)
                    let gap = if gap < 0.0 { gap * size.z } else { gap };
                    for first in [true, false] {
                    let mut bodies = Bodies::default();
                    let p = base + up * (size.z * 1.5 + gap) + turn * DVec3::new(off, off * 0.6, 0.0);
                    let mut lay = |high: bool| {
                        let (at, rot) = if high { (p, turn * DQuat::from_rotation_z(twist)) } else { (base + up * size.z * 0.5, turn) };
                        loose(&mut bodies, BLOCKS.id("stone"), size, 5.0, at, rot, DVec3::ZERO)
                    };
                    // (the pair either way about)
                    let (one, two) = (lay(first), lay(!first));
                    let (high, low) = if first { (one, two) } else { (two, one) };
                    run(&mut bodies, &w, 3.0);
                    let d = (bodies.get(high).unwrap().pos - bodies.get(low).unwrap().pos).dot(up);
                    if (d - size.z).abs() > 0.01 || bodies.awake() > 0 {
                        sunk.push((size.z, off, twist, gap, (d * 1e3).round() / 1e3, bodies.awake()));
                    }
                    }
                }
            }
        }
        assert!(sunk.is_empty(), "{} not lying on the other (height, off, twist, let go over it, apart, awake): {sunk:?}", sunk.len());
    }

    /// A stack whose middle lies in the lower half of a one-layer deck (sunk in it as the deck moved) comes out on the
    /// deck's top, not through its bottom.
    #[test]
    fn a_stack_sunk_low_in_a_deck_comes_out_on_top() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mut bodies = Bodies::default();
        let deck = bodies.spawn(IVec3::new(5, 5, 1), vec![BLOCKS.id("stone"); 25], w.block_centre(over) + up * 3.0, turn, false);
        bodies.list[0].asleep = true;
        let at = bodies.get(deck).unwrap().pos;
        let s = loose(&mut bodies, BLOCKS.id("stone"), DVec3::new(0.3, 0.3, 0.06), 2.0, at - up * 0.2 + turn * DVec3::new(0.7, 0.4, 0.0), turn, DVec3::ZERO);
        run(&mut bodies, &w, 2.0);
        let hgt = (bodies.get(s).unwrap().pos - at).dot(up);
        assert!(hgt > 0.5, "on the deck's top, not under it: {hgt} m over its middle");
    }

    /// A deck falling onto a thin stack on the floor sinks it into its bottom cell in a step; the stack must not be
    /// lifted up through the deck that fell on it: it ends under the deck or out at a side.
    #[test]
    fn a_deck_falling_on_a_stack_does_not_lift_it_through() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mid = w.block_centre(over);
        let mut bodies = Bodies::default();
        let s = loose(&mut bodies, BLOCKS.id("stone"), DVec3::new(0.3, 0.3, 0.06), 2.0, mid - up * 0.47 + turn * DVec3::new(0.7, 0.4, 0.0), turn, DVec3::ZERO);
        run(&mut bodies, &w, 1.0);
        let deck = bodies.spawn(IVec3::new(5, 5, 1), vec![BLOCKS.id("stone"); 25], mid + up * 0.6, turn, false);
        bodies.get_mut(deck).unwrap().v = -up * 8.0;
        run(&mut bodies, &w, 2.0);
        let (sp, d) = (bodies.get(s).unwrap().pos, bodies.get(deck).unwrap());
        let off = d.rot.inverse() * (sp - d.pos);
        assert!(off.z < 0.0 || off.x.abs() > 2.5 || off.y.abs() > 2.5, "the stack under the deck or out at a side, not on it: {off}");
    }

    /// A stack whose middle lies in the bottom cell of a wall one wide and six high leaves through a side, not up the
    /// whole wall.
    #[test]
    fn a_stack_sunk_low_in_a_wall_leaves_by_a_side() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mut bodies = Bodies::default();
        let wall = bodies.spawn(IVec3::new(1, 1, 6), vec![BLOCKS.id("stone"); 6], w.block_centre(over) + up * 2.5, turn, false);
        bodies.list[0].asleep = true;
        let at = w.block_centre(over) + turn * DVec3::new(0.2, 0.1, 0.0);
        let s = loose(&mut bodies, BLOCKS.id("stone"), DVec3::new(0.3, 0.3, 0.06), 2.0, at, turn, DVec3::ZERO);
        run(&mut bodies, &w, 1.0);
        let (b, k) = (bodies.get(s).unwrap(), bodies.get(wall).unwrap());
        let hgt = height(&w, over, b.pos);
        assert!(!k.solid(k.to_local(b.pos).floor().as_ivec3()) && hgt < 1.0, "out of the wall at its foot, not {hgt} m up it");
    }

    /// A stack sunk in a deck tilted 60 degrees leaves through the deck's face, not along the deck's plane.
    #[test]
    fn a_stack_sunk_in_a_steep_deck_leaves_by_its_face() {
        let (w, over) = floor();
        let (turn, _) = cell_turn(&w, over);
        let up = (w.block_centre(over) - w.bodies[0].centre).normalize();
        let mut bodies = Bodies::default();
        let deck = bodies.spawn(IVec3::new(5, 5, 1), vec![BLOCKS.id("stone"); 25], w.block_centre(over) + up * 4.0, turn * DQuat::from_rotation_x(1.05), false);
        bodies.list[0].asleep = true;
        let k = bodies.get(deck).unwrap().clone();
        let at = k.pos + k.rot * DVec3::new(0.3, 0.2, -0.2);
        let s = loose(&mut bodies, BLOCKS.id("stone"), DVec3::new(0.3, 0.3, 0.06), 2.0, at, k.rot, DVec3::ZERO);
        let was = k.to_local(at);
        for _ in 0..30 {
            bodies.step(&w);
            if !k.solid(k.to_local(bodies.get(s).unwrap().pos).floor().as_ivec3()) {
                break;
            }
        }
        let now = k.to_local(bodies.get(s).unwrap().pos);
        assert!(!k.solid(now.floor().as_ivec3()), "out of the deck in half a second");
        assert!((now - was).truncate().length() < 0.5, "out by its face, not along it: {}", now - was);
    }
}
