//! Rigid bodies of blocks (ADR 0226): our own solver, measured on the prototype's five tests.
//! A body is its own block grid with a pose; contacts are its grid's surface lattice points probed against the other
//! grid (the world or a body), plus the world's surface points probed against the body. Sequential impulses with
//! warm starting, speculative contacts, Box2D v3's solve / integrate / relax order, substeps by speed, sleeping.
//! shortcut: flat world and uniform gravity, one density; the engine's cube-sphere ground and pull replace them.
use glam::{DMat3, DQuat, DVec3, IVec3};
use std::collections::BTreeMap;
use std::time::Instant;

const DT: f64 = 1.0 / 60.0;
const G: f64 = 19.62;
const MASS: f64 = 2600.0;
const SLOP: f64 = 0.002;
const HERTZ: f64 = 30.0;
const DEEP: f64 = 0.08;
const ZETA: f64 = 10.0;
const MAX_PUSH: f64 = 2.0;
const MARGIN: f64 = 0.1;
const MU: f64 = 0.6;
const ITERS: usize = 4;
const RELAX: usize = 3;
const SLEEP_V: f64 = 0.05;
const SLEEP_T: f64 = 0.5;
const GROUND: i32 = 8;

const DIRS: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

trait Grid {
    fn solid(&self, c: IVec3) -> bool;
}

struct World {
    n: IVec3,
    cells: Vec<bool>,
}

impl Grid for World {
    fn solid(&self, c: IVec3) -> bool {
        if c.z < 0 {
            return true;
        }
        if c.x < 0 || c.y < 0 || c.x >= self.n.x || c.y >= self.n.y || c.z >= self.n.z {
            return false;
        }
        self.cells[((c.z * self.n.y + c.y) * self.n.x + c.x) as usize]
    }
}

fn flat_world() -> World {
    let n = IVec3::new(256, 256, 64);
    let mut cells = vec![false; (n.x * n.y * n.z) as usize];
    for z in 0..GROUND {
        for i in 0..(n.x * n.y) as usize {
            cells[(z * n.x * n.y) as usize + i] = true;
        }
    }
    World { n, cells }
}

struct Body {
    dims: IVec3,
    cells: Vec<bool>,
    /// Surface lattice points, in the body's cell coordinates.
    points: Vec<DVec3>,
    com: DVec3,
    inv_mass: f64,
    inv_ib: DMat3,
    radius: f64,
    pos: DVec3,
    rot: DQuat,
    v: DVec3,
    w: DVec3,
    idle: f64,
    asleep: bool,
}

impl Grid for Body {
    fn solid(&self, c: IVec3) -> bool {
        if c.cmplt(IVec3::ZERO).any() || c.cmpge(self.dims).any() {
            return false;
        }
        self.cells[((c.z * self.dims.y + c.y) * self.dims.x + c.x) as usize]
    }
}

impl Body {
    /// A body of the cells `fill` says, its cell (0,0,0)'s corner at `origin`, turned by `rot` about that corner.
    fn new(dims: IVec3, fill: impl Fn(IVec3) -> bool, origin: DVec3, rot: DQuat) -> Body {
        let mut cells = vec![false; (dims.x * dims.y * dims.z) as usize];
        let (mut n, mut sum) = (0.0, DVec3::ZERO);
        for z in 0..dims.z {
            for y in 0..dims.y {
                for x in 0..dims.x {
                    let c = IVec3::new(x, y, z);
                    if fill(c) {
                        cells[((z * dims.y + y) * dims.x + x) as usize] = true;
                        n += 1.0;
                        sum += c.as_dvec3() + 0.5;
                    }
                }
            }
        }
        let com = sum / n;
        let mut b = Body {
            dims,
            cells,
            points: vec![],
            com,
            inv_mass: 1.0 / (n * MASS),
            inv_ib: DMat3::IDENTITY,
            radius: 0.0,
            pos: origin + rot * com,
            rot,
            v: DVec3::ZERO,
            w: DVec3::ZERO,
            idle: 0.0,
            asleep: false,
        };
        let mut ib = DMat3::ZERO;
        for z in 0..=dims.z {
            for y in 0..=dims.y {
                for x in 0..=dims.x {
                    let l = IVec3::new(x, y, z);
                    if l.cmplt(dims).all() && b.solid(l) {
                        let r = l.as_dvec3() + 0.5 - com;
                        ib += (DMat3::IDENTITY * (1.0 / 6.0 + r.dot(r)) - outer(r, r)) * MASS;
                    }
                    let (mut full, mut empty) = (false, false);
                    for k in 0..8 {
                        let c = l - IVec3::new(k & 1, (k >> 1) & 1, (k >> 2) & 1);
                        if b.solid(c) { full = true } else { empty = true }
                    }
                    if full && empty {
                        let p = l.as_dvec3();
                        b.radius = b.radius.max((p - com).length());
                        b.points.push(p);
                    }
                }
            }
        }
        b.inv_ib = ib.inverse();
        // Convex edges (one solid cell of the four around them) carry points at their quarters, so two faces
        // offset on each other have their overlap's corners within a quarter block: corners alone give a line.
        let axes = [IVec3::X, IVec3::Y, IVec3::Z];
        for z in 0..=dims.z {
            for y in 0..=dims.y {
                for x in 0..=dims.x {
                    let l = IVec3::new(x, y, z);
                    for (i, &a) in axes.iter().enumerate() {
                        if (l + a).cmpgt(dims).any() {
                            continue;
                        }
                        let (u, v) = (axes[(i + 1) % 3], axes[(i + 2) % 3]);
                        let solid = [IVec3::ZERO, -u, -v, -u - v].iter().filter(|&&o| b.solid(l + o)).count();
                        if solid == 1 {
                            for t in [0.25, 0.5, 0.75] {
                                b.points.push(l.as_dvec3() + a.as_dvec3() * t);
                            }
                        }
                    }
                }
            }
        }
        b
    }

    fn to_world(&self, p: DVec3) -> DVec3 {
        self.pos + self.rot * (p - self.com)
    }

    fn to_local(&self, p: DVec3) -> DVec3 {
        self.rot.inverse() * (p - self.pos) + self.com
    }

    fn inv_i(&self) -> DMat3 {
        let r = DMat3::from_quat(self.rot);
        r * self.inv_ib * r.transpose()
    }

    fn aabb(&self) -> (DVec3, DVec3) {
        let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
        for k in 0..8 {
            let c = IVec3::new(k & 1, (k >> 1) & 1, (k >> 2) & 1) * self.dims;
            let p = self.to_world(c.as_dvec3());
            lo = lo.min(p);
            hi = hi.max(p);
        }
        (lo, hi)
    }
}

fn outer(a: DVec3, b: DVec3) -> DMat3 {
    DMat3::from_cols(a * b.x, a * b.y, a * b.z)
}

/// Where point `p` (in `g`'s cell coordinates) leaves `g`'s solid: the outward normal and the depth, or, when `near`,
/// a gap (negative depth) to a solid face within MARGIN.
fn probe(g: &impl Grid, p: DVec3, near: bool, deep_up: bool) -> Option<(DVec3, f64)> {
    let c = p.floor().as_ivec3();
    let f = p - c.as_dvec3();
    let to_face = |d: IVec3| match d {
        IVec3::X => 1.0 - f.x,
        IVec3::NEG_X => f.x,
        IVec3::Y => 1.0 - f.y,
        IVec3::NEG_Y => f.y,
        IVec3::Z => 1.0 - f.z,
        _ => f.z,
    };
    let mut best: Option<(DVec3, f64)> = None;
    if g.solid(c) {
        for d in DIRS {
            if !g.solid(c + d) {
                let depth = to_face(d);
                if best.is_none_or(|b| depth < b.1) {
                    best = Some((d.as_dvec3(), depth));
                }
            }
        }
        if best.is_none() && deep_up {
            // shortcut: up is +z on the flat world; the engine escapes along the planet's up.
            if let Some(k) = (1..=4).find(|&k| !g.solid(c + IVec3::Z * k)) {
                best = Some((DVec3::Z, k as f64 - f.z));
            }
        }
    } else if near {
        for d in DIRS {
            let gap = to_face(d);
            if gap < MARGIN && g.solid(c + d) && best.is_none_or(|b| -gap > b.1) {
                best = Some((-d.as_dvec3(), -gap));
            }
        }
    }
    best
}

type Key = (u32, u32, u8, u64);
const WORLD: u32 = u32::MAX;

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
}

fn pack(l: IVec3) -> u64 {
    ((l.x as u64 & 0x1f_ffff) << 42) | ((l.y as u64 & 0x1f_ffff) << 21) | (l.z as u64 & 0x1f_ffff)
}

struct Sim {
    world: World,
    bodies: Vec<Body>,
    warm: BTreeMap<Key, (DVec3, f64, [f64; 2])>,
    /// The deepest penetration seen since the last `reset_stats`, m.
    max_depth: f64,
    contacts: usize,
    deep: std::collections::BTreeSet<(usize, usize)>,
}

struct Raw {
    a: usize,
    b: Option<usize>,
    p: DVec3,
    n: DVec3,
    depth: f64,
    key: Key,
}

impl Sim {
    fn new(world: World) -> Sim {
        Sim { world, bodies: vec![], warm: BTreeMap::new(), max_depth: 0.0, contacts: 0, deep: Default::default() }
    }

    fn gather(&self) -> Vec<Raw> {
        let mut out = vec![];
        for (ai, a) in self.bodies.iter().enumerate() {
            if a.asleep {
                continue;
            }
            for (k, &lp) in a.points.iter().enumerate() {
                let wp = a.to_world(lp);
                if let Some((n, depth)) = probe(&self.world, wp, true, true) {
                    out.push(Raw { a: ai, b: None, p: wp, n, depth, key: (ai as u32, WORLD, 0, k as u64) });
                }
            }
            let (lo, hi) = a.aabb();
            let (lo, hi) = (lo.floor().as_ivec3(), hi.ceil().as_ivec3());
            // shortcut: flat world, its surface lattice is the ground's plane; the engine asks its chunks' surfaces.
            for z in lo.z.max(GROUND)..=hi.z.min(GROUND).min(if knob("NOWP", 0) == 1 { GROUND - 1 } else { GROUND }) {
                for y in lo.y..=hi.y {
                    for x in lo.x..=hi.x {
                        let l = IVec3::new(x, y, z);
                        let (mut full, mut empty) = (false, false);
                        for k in 0..8 {
                            if self.world.solid(l - IVec3::new(k & 1, (k >> 1) & 1, (k >> 2) & 1)) { full = true } else { empty = true }
                        }
                        if !(full && empty) {
                            continue;
                        }
                        let wp = l.as_dvec3();
                        if let Some((n, depth)) = probe(a, a.to_local(wp), true, false) {
                            out.push(Raw { a: ai, b: None, p: wp, n: -(a.rot * n), depth, key: (ai as u32, WORLD, 1, pack(l)) });
                        }
                    }
                }
            }
        }
        // Broadphase: sort and sweep on x by bounding spheres.
        let mut order: Vec<usize> = (0..self.bodies.len()).collect();
        order.sort_by(|&i, &j| {
            let (a, b) = (&self.bodies[i], &self.bodies[j]);
            (a.pos.x - a.radius).total_cmp(&(b.pos.x - b.radius)).then(i.cmp(&j))
        });
        for (oi, &i) in order.iter().enumerate() {
            let a = &self.bodies[i];
            for &j in &order[oi + 1..] {
                let b = &self.bodies[j];
                if b.pos.x - b.radius > a.pos.x + a.radius + MARGIN {
                    break;
                }
                if (a.asleep && b.asleep) || (a.pos - b.pos).length() > a.radius + b.radius + MARGIN {
                    continue;
                }
                let (ai, bi) = (i.min(j), i.max(j));
                let (a, b) = (&self.bodies[ai], &self.bodies[bi]);
                for (k, &lp) in a.points.iter().enumerate() {
                    let wp = a.to_world(lp);
                    if let Some((n, depth)) = probe(b, b.to_local(wp), true, false) {
                        out.push(Raw { a: ai, b: Some(bi), p: wp, n: b.rot * n, depth, key: (ai as u32, bi as u32, 0, k as u64) });
                    }
                }
                for (k, &lp) in b.points.iter().enumerate() {
                    let wp = b.to_world(lp);
                    if let Some((n, depth)) = probe(a, a.to_local(wp), true, false) {
                        out.push(Raw { a: ai, b: Some(bi), p: wp, n: -(a.rot * n), depth, key: (ai as u32, bi as u32, 1, k as u64) });
                    }
                }
            }
        }
        out
    }

    fn step(&mut self) {
        let vmax = self
            .bodies
            .iter()
            .filter(|b| !b.asleep)
            .map(|b| b.v.length() + b.w.length() * b.radius)
            .fold(0.0, f64::max);
        let subs = ((vmax * DT / 0.25).ceil() as usize).clamp(knob("SUBS", 4), 8);
        let h = DT / subs as f64;
        for _ in 0..subs {
            self.substep(h);
        }
        for b in &mut self.bodies {
            if b.asleep {
                continue;
            }
            if b.v.length() < SLEEP_V && b.w.length() * b.radius.max(0.5) < SLEEP_V {
                b.idle += DT;
                if b.idle > SLEEP_T {
                    b.asleep = true;
                    b.v = DVec3::ZERO;
                    b.w = DVec3::ZERO;
                }
            } else {
                b.idle = 0.0;
            }
        }
    }

    fn substep(&mut self, h: f64) {
        for b in &mut self.bodies {
            if !b.asleep {
                b.v.z -= G * h;
            }
        }
        let mut raw = self.gather();
        // A pair deeper than DEEP in each other has faces' normals that disagree and fight for ever: they part along
        // the line between their centres instead.
        let mut deep: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        for r in &raw {
            if let Some(b) = r.b {
                let d = deep.entry((r.a, b)).or_insert(0.0);
                *d = d.max(r.depth);
            }
        }
        // Hysteresis: a pair parts along its centres until it is out of each other, not just under DEEP.
        for (&k, &d) in &deep {
            if d > DEEP {
                self.deep.insert(k);
            } else if d < 0.01 {
                self.deep.remove(&k);
            }
        }
        for r in &mut raw {
            if let Some(b) = r.b {
                if self.deep.contains(&(r.a, b)) {
                    r.n = (self.bodies[r.a].pos - self.bodies[b].pos).normalize_or(DVec3::Z);
                    r.key.2 += 2;
                }
            }
        }
        // Wake a sleeping body that an awake one strikes or presses into.
        for r in &raw {
            if let Some(bi) = r.b {
                let (a, b) = (&self.bodies[r.a], &self.bodies[bi]);
                if a.asleep != b.asleep {
                    let dv = (a.v + a.w.cross(r.p - a.pos)) - (b.v + b.w.cross(r.p - b.pos));
                    if dv.dot(r.n) < -0.1 {
                        let s = if a.asleep { r.a } else { bi };
                        self.bodies[s].asleep = false;
                        self.bodies[s].idle = 0.0;
                    }
                }
            }
        }
        let live = |s: &Sim, i: usize| !s.bodies[i].asleep;
        let mut cs: Vec<Contact> = Vec::with_capacity(raw.len());
        let mut inv: Vec<(f64, DMat3)> = self
            .bodies
            .iter()
            .map(|b| if b.asleep { (0.0, DMat3::ZERO) } else { (b.inv_mass, b.inv_i()) })
            .collect();
        for r in raw {
            if r.depth > self.max_depth {
                self.max_depth = r.depth;
            }
            let a = &self.bodies[r.a];
            let ra = r.p - a.pos;
            let rb = r.b.map_or(DVec3::ZERO, |b| r.p - self.bodies[b].pos);
            let (ia, ib) = (inv[r.a], r.b.map_or((0.0, DMat3::ZERO), |b| inv[b]));
            let k = |d: DVec3| {
                let x = ia.0 + ib.0 + (ia.1 * ra.cross(d)).cross(ra).dot(d) + (ib.1 * rb.cross(d)).cross(rb).dot(d);
                if x > 0.0 { 1.0 / x } else { 0.0 }
            };
            let (t1, t2) = r.n.any_orthonormal_pair();
            let (ln, lt) = match self.warm.get(&r.key) { Some(&(n, ln, lt)) if n.dot(r.n) > 0.99 => (ln, lt), _ => (0.0, [0.0; 2]) };
            if !live(self, r.a) && r.b.is_none_or(|b| !live(self, b)) {
                continue;
            }
            cs.push(Contact { a: r.a, b: r.b, n: r.n, depth: r.depth, key: r.key, ra, rb, t: [t1, t2], kn: k(r.n), kt: [k(t1), k(t2)], ln, lt });
        }
        self.contacts = self.contacts.max(cs.len());
        let mut vel: Vec<(DVec3, DVec3)> = self.bodies.iter().map(|b| (b.v, b.w)).collect();
        let apply = |vel: &mut Vec<(DVec3, DVec3)>, inv: &Vec<(f64, DMat3)>, c: &Contact, p: DVec3| {
            vel[c.a].0 += p * inv[c.a].0;
            vel[c.a].1 += inv[c.a].1 * c.ra.cross(p);
            if let Some(b) = c.b {
                vel[b].0 -= p * inv[b].0;
                vel[b].1 -= inv[b].1 * c.rb.cross(p);
            }
        };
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
        let solve = |cs: &mut Vec<Contact>, vel: &mut Vec<(DVec3, DVec3)>, inv: &Vec<(f64, DMat3)>, bias: bool| {
            for c in cs.iter_mut() {
                let rel = |vel: &Vec<(DVec3, DVec3)>| {
                    let va = vel[c.a].0 + vel[c.a].1.cross(c.ra);
                    let vb = c.b.map_or(DVec3::ZERO, |b| vel[b].0 + vel[b].1.cross(c.rb));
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
                // Box2D v3's soft contact: a spring of HERTZ, damped by ZETA, so packed or deep bodies part at
                // most MAX_PUSH instead of fighting each other's pushes up to any speed.
                let s = -c.depth + SLOP;
                let (b, ms, is) = if s > 0.0 {
                    (s / h, 1.0, 0.0)
                } else if bias {
                    ((soft.0 * s).max(-MAX_PUSH), soft.1, soft.2)
                } else {
                    (0.0, 1.0, 0.0)
                };
                let new = (c.ln - c.kn * ms * (vn + b) - is * c.ln).max(0.0);
                let d = new - c.ln;
                c.ln = new;
                apply(vel, inv, c, c.n * d);
            }
        };
        for _ in 0..knob("ITERS", ITERS) {
            solve(&mut cs, &mut vel, &inv, true);
        }
        for (b, &(v, w)) in self.bodies.iter_mut().zip(&vel) {
            if b.asleep {
                continue;
            }
            b.pos += v * h;
            b.rot = (b.rot + DQuat::from_xyzw(w.x, w.y, w.z, 0.0) * b.rot * (0.5 * h)).normalize();
        }
        // Positions moved: the relax pass sees the new depths through the old contacts' gaps.
        for _ in 0..knob("RELAX", RELAX) {
            solve(&mut cs, &mut vel, &inv, false);
        }
        for (b, &(v, w)) in self.bodies.iter_mut().zip(&vel) {
            if !b.asleep {
                b.v = v;
                b.w = w;
            }
        }
        self.warm = cs.iter().map(|c| (c.key, (c.n, c.ln, c.lt))).collect();
        inv.clear();
    }

    fn hash(&self) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in &self.bodies {
            for x in [b.pos.x, b.pos.y, b.pos.z, b.rot.x, b.rot.y, b.rot.z, b.rot.w, b.v.x, b.v.y, b.v.z] {
                h = (h ^ x.to_bits()).wrapping_mul(0x100000001b3);
            }
        }
        h
    }

    fn awake(&self) -> usize {
        self.bodies.iter().filter(|b| !b.asleep).count()
    }
}

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn s(&mut self) -> f64 {
        self.f() * 2.0 - 1.0
    }
}

fn cube(n: i32, origin: DVec3, rot: DQuat) -> Body {
    Body::new(IVec3::splat(n), |_| true, origin, rot)
}

/// Runs `secs`, returning (mean, max) ms per tick.
fn run(sim: &mut Sim, secs: f64, mut each: impl FnMut(&Sim, f64)) -> (f64, f64) {
    let ticks = (secs / DT) as usize;
    let (mut sum, mut max) = (0.0, 0.0f64);
    let energy = |b: &Body| {
        let m = 1.0 / b.inv_mass;
        let i = (DMat3::from_quat(b.rot) * b.inv_ib.inverse() * DMat3::from_quat(b.rot).transpose()) * b.w;
        0.5 * m * b.v.length_squared() + 0.5 * b.w.dot(i) + m * G * b.pos.z
    };
    for t in 0..ticks {
        let before: Vec<f64> = sim.bodies.iter().map(energy).collect();
        let t0 = Instant::now();
        sim.step();
        if std::env::var("ENERGY").is_ok() {
            let total: f64 = sim.bodies.iter().map(energy).sum::<f64>() - before.iter().sum::<f64>();
            let mass: f64 = sim.bodies.iter().map(|b| 1.0 / b.inv_mass).sum();
            if total / mass > 0.05 {
                println!("t{t} total gained {:.3} J/kg", total / mass);
            }
        }
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        sum += ms;
        max = max.max(ms);
        each(sim, (t + 1) as f64 * DT);
        if std::env::var("TRACE").is_ok() && t >= knob("FROM", 0) && t < knob("FROM", 0) + 240 {
            let (i, b) = sim.bodies.iter().enumerate().max_by(|a, b| a.1.v.length().total_cmp(&b.1.v.length())).unwrap();
            println!("t{t} body{i} pos {:.3} v {:.3} w {:.3} contacts {}", b.pos, b.v, b.w, sim.warm.len());
        }
    }
    (sum / ticks as f64, max)
}

fn g() -> f64 {
    GROUND as f64
}

fn report(name: &str, pass: bool, fields: &str) -> bool {
    println!("{{\"test\":\"{name}\",\"pass\":{pass},{fields}}}");
    pass
}

fn stack() -> bool {
    let mut sim = Sim::new(flat_world());
    for i in 0..10 {
        let off = if i % 2 == 0 { 0.02 } else { -0.02 };
        sim.bodies.push(cube(1, DVec3::new(128.0 + off, 128.0 - off, g() + i as f64 * 1.02 + 0.02), DQuat::IDENTITY));
    }
    let top0 = sim.bodies[9].pos;
    let (mean, max) = run(&mut sim, 10.0, |_, _| {});
    let top = sim.bodies[9].pos;
    let drift = (top - top0).truncate().length();
    let zerr = (0..10).map(|i| (sim.bodies[i].pos.z - (g() + 0.5 + i as f64)).abs()).fold(0.0, f64::max);
    let pass = drift < 0.1 && zerr < 0.05;
    report("stack10", pass, &format!("\"top_drift_m\":{drift:.4},\"max_z_err_m\":{zerr:.4},\"asleep\":{},\"max_depth_m\":{:.4},\"ms_mean\":{mean:.4},\"ms_max\":{max:.3}", 10 - sim.awake(), sim.max_depth))
}

fn ship() -> bool {
    let mut sim = Sim::new(flat_world());
    sim.bodies.push(cube(10, DVec3::new(120.0, 120.0, g() + 1.0), DQuat::IDENTITY));
    let mut jitter = 0.0f64;
    let mut slept_at = f64::NAN;
    let (mean, max) = run(&mut sim, 6.0, |s, t| {
        if t > 3.0 {
            jitter = jitter.max(s.bodies[0].v.length());
        }
        if s.bodies[0].asleep && slept_at.is_nan() {
            slept_at = t;
        }
    });
    let b = &sim.bodies[0];
    let zerr = (b.pos.z - (g() + 5.0)).abs();
    let tilt = (b.rot * DVec3::Z).angle_between(DVec3::Z).to_degrees();
    let pass = jitter < 0.02 && zerr < 0.03 && tilt < 0.5 && b.asleep;
    report("ship1000", pass, &format!("\"z_err_m\":{zerr:.4},\"tilt_deg\":{tilt:.3},\"jitter_after_3s\":{jitter:.4},\"slept_at_s\":{slept_at:.2},\"max_depth_m\":{:.4},\"contacts\":{},\"ms_mean\":{mean:.4},\"ms_max\":{max:.3}", sim.max_depth, sim.contacts))
}

fn ejecta_sim(seed: u64) -> Sim {
    let mut sim = Sim::new(flat_world());
    let mut r = Rng(seed);
    for i in 0..500 {
        let c = IVec3::new(i % 8, (i / 8) % 8, i / 64).as_dvec3() * 1.6 - DVec3::new(5.6, 5.6, 0.0);
        let mut b = cube(1, DVec3::new(128.0, 128.0, g() + 2.0) + c, DQuat::from_euler(glam::EulerRot::XYZ, r.s() * 3.0, r.s() * 3.0, r.s() * 3.0));
        b.pos = DVec3::new(128.0, 128.0, g() + 2.5) + c; // centres on a 1.6 m lattice: no overlap at any turn
        let out = DVec3::new(c.x, c.y, 0.0).normalize_or_zero();
        b.v = out * (4.0 + 10.0 * r.f()) + DVec3::new(r.s(), r.s(), 6.0 + 10.0 * r.f());
        b.w = DVec3::new(r.s(), r.s(), r.s()) * 8.0;
        sim.bodies.push(b);
    }
    sim
}

fn ejecta() -> (bool, u64) {
    let mut sim = ejecta_sim(0x9e3779b97f4a7c15);
    let mut lowest = f64::MAX;
    let mut after = 0.0f64;
    let (mean, max) = run(&mut sim, 15.0, |s, t| {
        for b in &s.bodies {
            lowest = lowest.min(b.pos.z);
        }
        if t > 12.0 {
            after = after.max(s.bodies.iter().map(|b| b.v.length()).fold(0.0, f64::max));
        }
    });
    let asleep = 500 - sim.awake();
    let pass = lowest > g() + 0.45 && asleep >= 475;
    let h = sim.hash();
    (report("ejecta500", pass, &format!("\"lowest_com_above_ground_m\":{:.4},\"asleep\":{asleep},\"fastest_after_12s\":{after:.3},\"max_depth_m\":{:.4},\"contacts\":{},\"ms_mean\":{mean:.3},\"ms_max\":{max:.3},\"hash\":\"{h:016x}\"", lowest - g(), sim.max_depth, sim.contacts)), h)
}

fn crash() -> bool {
    let mut sim = Sim::new(flat_world());
    let mut b = cube(6, DVec3::new(100.0, 128.0, g() + 12.0), DQuat::from_euler(glam::EulerRot::XYZ, 0.4, 0.3, 0.2));
    b.v = DVec3::new(10.0, 0.0, -25.0);
    b.w = DVec3::new(0.5, -1.0, 0.3);
    sim.bodies.push(b);
    let mut lowest = f64::MAX;
    let (mean, max) = run(&mut sim, 8.0, |s, _| lowest = lowest.min(s.bodies[0].pos.z));
    let b = &sim.bodies[0];
    let pass = lowest > g() + 2.9 && b.asleep && (b.pos.z - (g() + 3.0)).abs() < 0.05;
    report("crash216", pass, &format!("\"lowest_com_above_ground_m\":{:.4},\"rest_z_err_m\":{:.4},\"asleep\":{},\"slid_m\":{:.2},\"max_depth_m\":{:.4},\"ms_mean\":{mean:.4},\"ms_max\":{max:.3}", lowest - g(), (b.pos.z - g() - 3.0).abs(), b.asleep, b.pos.x - 103.0, sim.max_depth))
}

fn big() -> bool {
    let mut sim = Sim::new(flat_world());
    sim.bodies.push(Body::new(IVec3::new(50, 50, 40), |_| true, DVec3::new(100.0, 100.0, g() + 0.05), DQuat::IDENTITY));
    let pts = sim.bodies[0].points.len();
    let (mean, max) = run(&mut sim, 3.0, |_, _| {});
    let b = &sim.bodies[0];
    let pass = (b.pos.z - (g() + 20.0)).abs() < 0.03 && b.asleep;
    report("big100k", pass, &format!("\"points\":{pts},\"z_err_m\":{:.4},\"asleep\":{},\"contacts\":{},\"max_depth_m\":{:.4},\"ms_mean_incl_sleep\":{mean:.3},\"ms_max\":{max:.3}", (b.pos.z - g() - 20.0).abs(), b.asleep, sim.contacts, sim.max_depth))
}

fn stack_on_ship() -> bool {
    // Bodies resting on a body: a 3-high stack of 2x2x2 crates on a 8x8x2 deck.
    let mut sim = Sim::new(flat_world());
    sim.bodies.push(Body::new(IVec3::new(8, 8, 2), |_| true, DVec3::new(130.0, 130.0, g() + 0.3), DQuat::IDENTITY));
    for i in 0..3 {
        sim.bodies.push(cube(2, DVec3::new(133.0 + 0.05 * i as f64, 133.0, g() + 2.4 + i as f64 * 2.1), DQuat::IDENTITY));
    }
    let (mean, max) = run(&mut sim, 8.0, |_, _| {});
    let zerr = (1..4).map(|i| (sim.bodies[i].pos.z - (g() + 3.0 + 2.0 * (i - 1) as f64)).abs()).fold(0.0, f64::max);
    let pass = zerr < 0.05 && sim.awake() == 0;
    report("crates_on_deck", pass, &format!("\"max_z_err_m\":{zerr:.4},\"awake\":{},\"max_depth_m\":{:.4},\"ms_mean\":{mean:.4},\"ms_max\":{max:.3}", sim.awake(), sim.max_depth))
}

fn main() {
    let only: Option<String> = std::env::args().nth(1);
    let want = |n: &str| only.as_deref().is_none_or(|o| o == n);
    let mut ok = true;
    if want("stack") { ok &= stack(); }
    if want("ship") { ok &= ship(); }
    if want("deck") { ok &= stack_on_ship(); }
    if want("crash") { ok &= crash(); }
    if want("ejecta") {
        let (a, h1) = ejecta();
        let (_, h2) = ejecta();
        ok &= a;
        ok &= report("same_hash", h1 == h2, &format!("\"a\":\"{h1:016x}\",\"b\":\"{h2:016x}\""));
    }
    if want("big") { ok &= big(); }
    if want("tumble") { ok &= tumble(); }
    if want("overlap") { ok &= overlap(); }
    std::process::exit(if ok { 0 } else { 1 });
}

/// A tuning knob from the environment (the prototype's sweeps), else its default.
fn knob(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// One cube at a time dropped tumbling on the ground, 50 seeds: a lone body may lose energy on a hit, never gain.
fn tumble() -> bool {
    let mut worst = 0.0f64;
    let mut at = String::new();
    for seed in 1..=50u64 {
        let mut sim = Sim::new(flat_world());
        let mut r = Rng(seed * 0x9e3779b97f4a7c15);
        let mut b = cube(1, DVec3::ZERO, DQuat::from_euler(glam::EulerRot::XYZ, r.s() * 3.0, r.s() * 3.0, r.s() * 3.0));
        b.pos = DVec3::new(128.0, 128.0, g() + 3.0);
        b.v = DVec3::new(r.s() * 6.0, r.s() * 6.0, -4.0);
        b.w = DVec3::new(r.s(), r.s(), r.s()) * 10.0;
        sim.bodies.push(b);
        let e = |b: &Body| {
            let i = DMat3::from_quat(b.rot) * b.inv_ib.inverse() * DMat3::from_quat(b.rot).transpose();
            0.5 * b.v.length_squared() + 0.5 * b.w.dot(i * b.w) * b.inv_mass + G * b.pos.z
        };
        for t in 0..300 {
            let e0 = e(&sim.bodies[0]);
            sim.step();
            let gain = e(&sim.bodies[0]) - e0;
            if gain > worst {
                worst = gain;
                at = format!("seed {seed} tick {t}");
            }
        }
    }
    report("tumble", worst < 1.0, &format!("\"worst_gain_j_per_kg\":{worst:.3},\"at\":\"{at}\""))
}

/// 27 cubes spawned in one 2 m box, turned at random, deep in each other: they must come apart gently (an impact
/// spawns its ejecta packed), never be flung.
fn overlap() -> bool {
    let mut sim = Sim::new(flat_world());
    let mut r = Rng(77);
    for i in 0..27 {
        let mut b = cube(1, DVec3::ZERO, DQuat::from_euler(glam::EulerRot::XYZ, r.s() * 3.0, r.s() * 3.0, r.s() * 3.0));
        b.pos = DVec3::new(128.0, 128.0, g() + 1.5) + IVec3::new(i % 3, (i / 3) % 3, i / 9).as_dvec3() * 0.7;
        sim.bodies.push(b);
    }
    let mut fastest = 0.0f64;
    let (mean, max) = run(&mut sim, 12.0, |s, _| fastest = fastest.max(s.bodies.iter().map(|b| b.v.truncate().length().max(b.v.z)).fold(0.0, f64::max)));
    let lowest = sim.bodies.iter().map(|b| b.pos.z).fold(f64::MAX, f64::min) - g();
    for b in &mut sim.bodies {
        b.asleep = false;
    }
    let raws = sim.gather();
    let left = raws.iter().map(|r| r.depth).fold(0.0, f64::max);
    for r in raws.iter().filter(|r| r.depth > 0.05) {
        eprintln!("left: a{} b{:?} key {:?} depth {:.3} n {:.2} a_pos {:.2}", r.a, r.b, r.key, r.depth, r.n, sim.bodies[r.a].pos);
    }
    for b in &mut sim.bodies {
        b.asleep = true;
    }
    let pass = fastest < 8.0 && lowest > 0.45 && left < 0.05;
    report("overlap27", pass, &format!("\"fastest_m_s\":{fastest:.2},\"overlap_left_m\":{left:.3},\"lowest_com_above_ground_m\":{lowest:.3},\"awake\":{},\"ms_mean\":{mean:.3},\"ms_max\":{max:.3}", sim.awake()))
}
