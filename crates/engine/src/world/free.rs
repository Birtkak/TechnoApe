//! Bodies that move by live gravity (ADR 0358): their free states, the hybrid step (each body on Kepler rails round
//! its dominant body with every other body's pull as kicks, the n-body for close encounters), contact, and the
//! two-body orbit. A world with no fragment has no free body: every row's body stays on its analytic orbit.
use super::*;
use crate::bodies::{Free, SUN};

/// Coulomb friction between touching pieces: rock on rock.
const FRICTION: f64 = 0.6;
/// A free body rides Kepler rails while no other body (but its own satellites) is within this many of its Hill radii.
const RAILS_HILL: f64 = 3.0;
/// A step longer than this (a clock set far, a client's first frame) is every free body's Kepler orbit alone.
const JUMP_S: f64 = 3600.0;
/// The longest kick of the far pull: a step is cut into chunks of at most this.
const FAR_S: f64 = 10.0;
/// The longest substep of the near (n-body) pull, and the longest while a pair is close: the server's tick in eight
/// (ADR 0358, amended 2026-12-03: by time, so a client's short frame takes what its time needs, not eight).
const NEAR_S: f64 = 1.0;
const CLOSE_S: f64 = 1.0 / (8.0 * crate::net::TICK_HZ);
/// A step's most substep work under a warp (a step over a tick and a half), substeps times live bodies times (live
/// bodies + 32): past it the substeps are longer, so a server tick's free step stays bounded however far a sleep
/// warp takes it (ADR 0358, amended 2026-12-03). A step of a tick has no budget.
pub(super) const WORK: f64 = 1e6;

/// The turning rate, rad/s about its axis, that takes `from` to `to` in `dt` s, the short way: q and -q are one
/// rotation, and read from the negative one a turn of 0.0035 rad was 6.28 (bugs/2026-12-05_04-31-22).
pub(super) fn turn_rate(from: glam::DQuat, to: glam::DQuat, dt: f64) -> DVec3 {
    let q = to * from.inverse();
    let (axis, a) = if q.w < 0.0 { -q } else { q }.to_axis_angle();
    axis * (a / dt)
}

impl World {
    /// The body named `w` (any case; a row's name or word, or a fragment's name, ADR 0358): `/goto`'s.
    pub fn find(&self, w: &str) -> Option<usize> {
        self.rows.iter().position(|r| r.named(w))
    }
    /// The one G of real gravity (ADR 0180), m3/(kg s2), as `make_body` reckons it.
    pub fn big_g(&self) -> f64 {
        crate::interior::constant(self.rows[0].makeup_at(self.bodies[0].gen), self.bodies[0].radius)
    }
    /// Body i's mass now, kg: its free state's (`set_mass`), else its interior's.
    pub fn mass(&self, i: usize) -> f64 {
        self.free.get(i).copied().flatten().map_or(self.bodies[i].interior.mass, |s| s.m)
    }
    pub(super) fn mass_of(&self, k: u16) -> f64 {
        if k == SUN {
            self.sky.sun_mass
        } else {
            self.mass(k as usize)
        }
    }
    /// Whether body i was added at runtime (the fragments are the last bodies).
    pub fn is_fragment(&self, i: usize) -> bool {
        i + self.fragments.len() >= self.bodies.len()
    }
    /// G times the masses of body i and the body `around` its state is relative to: its two-body orbit's.
    fn mu(&self, i: usize, around: u16) -> f64 {
        self.big_g() * (self.mass_of(around) + self.mass(i))
    }
    /// The inertial centre of body k (`SUN` the sun) at t: a free body's from its state (on its two-body orbit away
    /// from the state's time), any other's from its pose.
    pub fn centre_at(&self, k: u16, t: f64) -> DVec3 {
        if k == SUN {
            return self.sky.sun(t);
        }
        match self.free.get(k as usize).copied().flatten() {
            Some(s) => self.centre_at(s.around, t) + kepler(s.p, s.v, self.mu(k as usize, s.around), t - s.t).0,
            None => self.pose(k as usize, t).centre,
        }
    }
    /// `centre_at` and the inertial velocity there (a body on its analytic orbit by its poses half a second either
    /// side).
    pub fn motion(&self, k: u16, t: f64) -> (DVec3, DVec3) {
        if k == SUN {
            return (self.sky.sun(t), DVec3::ZERO);
        }
        match self.free.get(k as usize).copied().flatten() {
            Some(s) => {
                let (c, w) = self.motion(s.around, t);
                let (q, u) = kepler(s.p, s.v, self.mu(k as usize, s.around), t - s.t);
                (c + q, w + u)
            }
            None => {
                const H: f64 = 0.5;
                let i = k as usize;
                (self.pose(i, t).centre, (self.pose(i, t + H).centre - self.pose(i, t - H).centre) / (2.0 * H))
            }
        }
    }
    /// The time every free state is at (they move together), or the world's with none.
    pub(super) fn free_time(&self) -> f64 {
        self.free.iter().flatten().next().map_or(self.time, |s| s.t)
    }
    /// Fragment `i`'s free state started on the analytic circle it is posed on now (ADR 0358): there, at the circle's
    /// speed and spin, so its pose does not jump (`add_fragment`; a save from before free states, at its time).
    pub fn start_free(&mut self, i: usize) {
        let t = self.free_time();
        let b = &self.bodies[i];
        let (around, (k, period, orbit)) = (b.parent as u16, (b.parent, b.period, b.orbit));
        let c0 = self.centre_at(k as u16, t);
        let c = self.sky.circle(c0, orbit, period, t);
        // (the circle's rate, `Sky::circle`: its centre and its face turn together about its +z, the orbit's pole)
        let w = std::f64::consts::TAU * (1.0 / period + 1.0 / self.sky.against);
        let p = c.centre - c0;
        let (m, v) = (self.bodies[i].interior.mass, w * (c.rot * DVec3::Z).cross(p));
        // its parent gives it its momentum: the two's common centre keeps the parent's motion (the parent leaves its
        // analytic orbit for it), its other satellites theirs
        if self.free[k].is_none() {
            let up = self.bodies[k].parent;
            self.free_row(k, if up == INERTIAL { SUN } else { up as u16 }, t);
        }
        let mk = self.mass(k);
        self.jolt(k, DVec3::ZERO, -v * (m / (mk + m)));
        self.free[i] = Some(Free { t, around, p, v, base: c.rot, angle: 0.0, spin: w, m, live: true });
    }
    /// Free body k moved by `dx` and `dv` by something not gravity (a recoil): the bodies whose states are relative to
    /// it keep their own inertial motion.
    pub(super) fn jolt(&mut self, k: usize, dx: DVec3, dv: DVec3) {
        for (j, s) in self.free.iter_mut().enumerate() {
            if let Some(s) = s.as_mut() {
                let sign = if j == k {
                    1.0
                } else if s.around == k as u16 {
                    -1.0
                } else {
                    continue;
                };
                s.p += dx * sign;
                s.v += dv * sign;
            }
        }
    }
    /// A row's body leaves its analytic orbit (something came near, or has it as its dominant body, or its mass is
    /// set): its free state where its poses have it, relative to `around`; its turning stays its row's.
    pub(super) fn free_row(&mut self, k: usize, around: u16, t: f64) {
        let ((r, v), (rd, vd)) = (self.motion(k as u16, t), self.motion(around, t));
        let base = self.pose(k, t).rot;
        self.free[k] = Some(Free { t, around, p: r - rd, v: v - vd, base, angle: 0.0, spin: 0.0, m: self.bodies[k].interior.mass, live: true });
    }
    /// Body i's mass to `m` kg (the break, step 4): its pull with it. It keeps its velocity, so the mass that left it
    /// took its share of the momentum at its speed: the break's pieces carry that. A body on its analytic orbit leaves
    /// it.
    pub fn set_mass(&mut self, i: usize, m: f64) {
        assert!(m.is_finite() && m > 0.0, "a mass over 0: {m}");
        if self.free[i].is_none() {
            let parent = self.bodies[i].parent;
            self.free_row(i, if parent == INERTIAL { SUN } else { parent as u16 }, self.free_time());
        }
        self.free[i].as_mut().unwrap().m = m;
    }
    /// Every free state (ADR 0358), by body: what a save keeps and `ToClient::Free` sends.
    pub fn free_states(&self) -> Vec<(u16, Free)> {
        self.free.iter().enumerate().filter_map(|(i, s)| s.map(|s| (i as u16, s))).collect()
    }
    /// The free states the server sent (`ToClient::Free`, which `net::fits` checked), stepped on to this world's clock
    /// (a client's, a bot's).
    pub fn set_free(&mut self, v: Vec<(u16, Free)>) {
        // (all there are: one free here and not there is on its rails again, none is left at another time)
        self.free.iter_mut().for_each(|s| *s = None);
        for (i, s) in v {
            self.free[i as usize] = Some(s);
        }
        self.free_to(self.time);
    }
    /// The free states to `t` (`step_free` from where they are: the server's tick, a client's frame).
    pub fn free_to(&mut self, t: f64) {
        self.free_to_within(t, usize::MAX);
    }
    /// `free_to` in at most `chunks` chunks of the n-body (`FAR_S` each); a longer step is a jump, every free body on
    /// its Kepler orbit alone (a client's frame under a sleep warp, W4: 100 chunks a frame stalled it; the server's
    /// states, sent each second, put back what the jump left out).
    pub fn free_to_within(&mut self, t: f64, chunks: usize) {
        if self.free.iter().any(Option::is_some) {
            self.step_within(t - self.free_time(), chunks);
        }
    }
    /// Moves every free body `dt` seconds on (ADR 0358), a hybrid of the kind of REBOUND's MERCURIUS: first each free
    /// body's dominant body (the smallest Hill sphere it lies in) and its mode (`modes`); then, in chunks of at most
    /// `FAR_S`, a kick of half the chunk by the far pull, the drift (a body on rails along its two-body orbit round its
    /// dominant body, the live ones together by velocity Verlet under their pull on each other, in substeps, pushed
    /// apart where they touch: `contact`), and the other half kick. A step over `JUMP_S` is every free body's two-body
    /// orbit alone. shortcut: over such a jump free bodies neither pull nor touch each other; step them through when
    /// /time should play pieces' meetings.
    pub fn step_free(&mut self, dt: f64) {
        self.step_within(dt, usize::MAX);
    }
    /// `step_free` in at most `chunks` chunks, a jump past them (`free_to_within`).
    fn step_within(&mut self, dt: f64, chunks: usize) {
        if dt == 0.0 || !dt.is_finite() || self.free.iter().all(Option::is_none) {
            return;
        }
        let t0 = self.free_time();
        let n = (dt.abs() / FAR_S).ceil().max(1.0) as usize;
        if dt.abs() > JUMP_S || n > chunks {
            self.modes(t0, 0.0);
            for i in 0..self.free.len() {
                if let Some(mut s) = self.free[i] {
                    (s.p, s.v) = kepler(s.p, s.v, self.mu(i, s.around), dt);
                    self.free[i] = Some(s);
                }
            }
            self.clocks_on(dt);
            return;
        }
        let h = dt / n as f64;
        // the budget only under a warp: a step of a tick keeps every substep its rules ask, however many pieces
        let work = if dt.abs() > 1.5 / crate::net::TICK_HZ { WORK / n as f64 } else { f64::INFINITY };
        for c in 0..n {
            self.modes(t0 + c as f64 * h, h);
            self.chunk(t0 + c as f64 * h, h, work);
        }
    }
    /// Every free state's clock and spin `dt` on.
    fn clocks_on(&mut self, dt: f64) {
        for s in self.free.iter_mut().flatten() {
            s.t += dt;
            s.angle = (s.angle + s.spin * dt).rem_euclid(std::f64::consts::TAU);
        }
    }
    /// Each free body's dominant body and mode at t for a chunk `h` long, in a fixed order (handovers are
    /// deterministic): the heaviest first, each body's dominant the heavier one of the smallest Hill sphere that holds
    /// it (else the sun). A row's body leaves its analytic orbit when a free body has it as its dominant one or comes
    /// within `RAILS_HILL` of its own Hill radii. A free body is re-anchored on its dominant body (from every body's
    /// inertial motion taken first, so no state is read through another's new one), and is live (on the n-body) when
    /// another body (not its own satellite, nor a satellite's) is, or could come in the chunk, within `RAILS_HILL` of
    /// its Hill radii, when its orbit would graze its dominant body (which then goes live with it, so they touch), or
    /// when a live body has it that near; else on rails.
    fn modes(&mut self, t: f64, h: f64) {
        let nb = self.bodies.len();
        let (r, u): (Vec<DVec3>, Vec<DVec3>) = (0..nb).map(|k| self.motion(k as u16, t)).unzip();
        let m: Vec<f64> = (0..nb).map(|k| self.mass(k)).collect();
        let mut order: Vec<usize> = (0..nb).collect();
        order.sort_by(|&a, &b| m[b].total_cmp(&m[a]).then(a.cmp(&b)));
        let (mut dom, mut hill) = (vec![SUN; nb], vec![0.0; nb]);
        let sun = self.motion(SUN, t);
        let at = |k: u16| if k == SUN { sun } else { (r[k as usize], u[k as usize]) };
        for (n, &b) in order.iter().enumerate() {
            let mut best: Option<usize> = None;
            for &k in &order[..n] {
                if m[k] > m[b] && (r[b] - r[k]).length() < hill[k] && best.is_none_or(|j| hill[k] < hill[j]) {
                    best = Some(k);
                }
            }
            dom[b] = best.map_or(SUN, |k| k as u16);
            let (rd, md) = best.map_or((sun.0, self.sky.sun_mass), |k| (r[k], m[k]));
            hill[b] = (r[b] - rd).length() * (m[b] / (3.0 * md)).cbrt();
        }
        let free: Vec<bool> = self.free.iter().map(Option::is_some).collect();
        for k in (0..nb).filter(|&k| !free[k]) {
            let near = |j: usize| free[j] && j != k && (dom[j] == k as u16 || (r[j] - r[k]).length() < RAILS_HILL * hill[j]);
            if (0..nb).any(near) {
                let ((x, v), (xd, vd)) = (at(k as u16), at(dom[k]));
                self.free[k] = Some(Free { t, around: dom[k], p: x - xd, v: v - vd, base: self.pose(k, t).rot, angle: 0.0, spin: 0.0, m: m[k], live: true });
            }
        }
        // (in the chunk: what their speed apart could close of it too)
        // (the distance first: `under` walks the dominant bodies, and most pairs are far apart)
        let near = |b: usize, k: usize| k != b && (r[k] - r[b]).length() < RAILS_HILL * hill[b] + (u[k] - u[b]).length() * h.abs() && !under(&dom, k, b);
        // the bodies `near` could take for body b, by a sweep along x (every body under `ALL_PAIRS`, the reference): no
        // farther off than its Hill term and what the two close at, at most each one's speed off one velocity
        let c = u.first().copied().unwrap_or_default();
        let w: Vec<f64> = u.iter().map(|v| (*v - c).length()).collect();
        let wmax = w.iter().copied().fold(0.0, f64::max);
        let mut by_x: Vec<usize> = (0..nb).collect();
        by_x.sort_by(|&a, &b| r[a].x.total_cmp(&r[b].x));
        let xs: Vec<f64> = by_x.iter().map(|&k| r[k].x).collect();
        let window = |b: usize| -> std::ops::Range<usize> {
            if all_pairs() {
                return 0..nb;
            }
            // (a hair wider than the bound: rounding never leaves out a pair `near` takes)
            let reach = (RAILS_HILL * hill[b] + (wmax + w[b]) * h.abs()) * (1.0 + 1e-9) + 1e-6;
            xs.partition_point(|&x| x < r[b].x - reach)..xs.partition_point(|&x| x <= r[b].x + reach)
        };
        let mut grazed = Vec::new();
        for b in 0..nb {
            let Some(mut s) = self.free[b] else { continue };
            if s.around != dom[b] {
                let ((x, v), (xd, vd)) = (at(b as u16), at(dom[b]));
                (s.around, s.p, s.v) = (dom[b], x - xd, v - vd);
            }
            let grazes = self.grazes(b, &s);
            s.live = grazes || by_x[window(b)].iter().any(|&k| near(b, k));
            if grazes {
                grazed.push(dom[b] as usize);
            }
            self.free[b] = Some(s);
        }
        for d in grazed {
            if let Some(s) = self.free[d].as_mut() {
                s.live = true;
            }
        }
        for j in 0..nb {
            if self.free[j].is_some_and(|s| s.live) {
                for &k in by_x[window(j)].iter().filter(|&&k| near(j, k)) {
                    if let Some(s) = self.free[k].as_mut() {
                        s.live = true;
                    }
                }
            }
        }
    }
    /// Whether body b's two-body orbit round its dominant body passes within their radii of it (a body on rails does
    /// not touch: it goes live first).
    fn grazes(&self, b: usize, s: &Free) -> bool {
        if s.around == SUN {
            return false;
        }
        let mu = self.mu(b, s.around);
        let h = s.p.cross(s.v);
        let e = (s.v.cross(h) / mu - s.p / s.p.length()).length();
        h.length_squared() / mu / (1.0 + e) < self.bodies[b].radius + self.bodies[s.around as usize].radius
    }
    /// One chunk of `step_free` from t, h long: kick, drift, kick. The live bodies are kicked and moved in the inertial
    /// frame and written back relative to their dominant bodies after (so a kick to a dominant body never moves them
    /// twice); a body on rails is kicked in its state, relative to its dominant body.
    fn chunk(&mut self, t: f64, h: f64, work: f64) {
        let g = self.big_g();
        let nb = self.bodies.len();
        let live: Vec<usize> = (0..nb).filter(|&i| self.free[i].is_some_and(|s| s.live)).collect();
        // the live bodies in the inertial frame, and their turning (what the ground slides at under a touch)
        let (mut x, mut u): (Vec<DVec3>, Vec<DVec3>) = live.iter().map(|&i| self.motion(i as u16, t)).unzip();
        let ml: Vec<f64> = live.iter().map(|&i| self.mass(i)).collect();
        let rl: Vec<f64> = live.iter().map(|&i| self.bodies[i].radius).collect();
        let thin: Vec<f64> = live.iter().map(|&i| self.bodies[i].thin()).collect();
        let pieces: Vec<bool> = live.iter().map(|&i| self.bodies[i].piece.is_some()).collect();
        let spin: Vec<DVec3> = live
            .iter()
            .map(|&i| {
                let s = self.free[i].unwrap();
                if self.is_fragment(i) {
                    (s.base * DVec3::Z) * s.spin
                } else {
                    turn_rate(self.pose(i, t).rot, self.pose(i, t + 1.0).rot, 1.0)
                }
            })
            .collect();
        let anchors: Vec<u16> = live.iter().map(|&i| self.free[i].unwrap().around).collect();
        for (u, a) in u.iter_mut().zip(self.far(&live, &x, t, g)) {
            *u += a * (0.5 * h);
        }
        self.kick_rails(t, 0.5 * h, g);
        // the rails: each on its two-body orbit
        for i in 0..nb {
            if let Some(mut s) = self.free[i].filter(|s| !s.live) {
                (s.p, s.v) = kepler(s.p, s.v, self.mu(i, s.around), h);
                self.free[i] = Some(s);
            }
        }
        if !live.is_empty() {
            let doubled: Vec<f64> = rl.iter().map(|r| 2.0 * r).collect();
            // (a hair under the tick's eight, so a tick's float error never makes it nine)
            let most = if touching(&x, &doubled).is_empty() { NEAR_S } else { CLOSE_S };
            let mut n = ((h.abs() / most * (1.0 - 1e-9)).ceil() as usize).max(1);
            // no pair that could meet in the chunk moves along the other more than half their thicknesses in a
            // substep, so none passes through (its first overlap is less deep than they are thick together, on the
            // side it came from)
            for i in 0..live.len() {
                for k in i + 1..live.len() {
                    let w = (u[k] - u[i]).length() * h.abs();
                    if (x[k] - x[i]).length() - (rl[i] + rl[k]) < w {
                        n = n.max((w / (0.5 * (thin[i] + thin[k]))).ceil().min(1e6) as usize);
                    }
                }
            }
            // shortcut: past the budget the substeps are longer than the rules above ask, so a fast pair may pass
            // through and a heap settles coarser; weld resting heaps if a warp is seen to shake them
            let lf = live.len() as f64;
            let cap = if no_budget() { usize::MAX } else { ((work / (lf * (lf + 32.0))) as usize).max(1) };
            spent(n.min(cap) as f64 * lf * (lf + 32.0), cap < n);
            n = n.min(cap);
            let hs = h / n as f64;
            let mut jolts = vec![(DVec3::ZERO, DVec3::ZERO); live.len()];
            let mut a = vec![DVec3::ZERO; live.len()];
            near(&x, &ml, &rl, g, &mut a);
            // a break's pieces (ADR 0340 4b): which break each came from, and each body's holes (its removed caps)
            let kin: Vec<Option<(usize, f64)>> = live.iter().map(|&i| self.kin(i)).collect();
            let holes: Vec<Vec<(DVec3, f64)>> = live.iter().map(|&i| self.holes(i)).collect();
            for step in 0..n {
                let now = t + hs * (step + 1) as f64;
                let rots: Vec<Option<DQuat>> = live.iter().zip(&holes).map(|(&i, hl)| (!hl.is_empty()).then(|| self.turn(i, now))).collect();
                for k in 0..live.len() {
                    u[k] += a[k] * (0.5 * hs);
                    x[k] += u[k] * hs;
                }
                near(&x, &ml, &rl, g, &mut a);
                for k in 0..live.len() {
                    u[k] += a[k] * (0.5 * hs);
                }
                let mut moved = false;
                let pairs = touching(&x, &rl);
                // each piece's turning now, what its hull is asked through
                let turns: Vec<DQuat> = if pairs.is_empty() { Vec::new() } else { live.iter().zip(&pieces).map(|(&i, &p)| if p { self.turn(i, now) } else { DQuat::IDENTITY }).collect() };
                for (i, k) in pairs {
                    // pieces of one break, and a piece and its parent, part freely while they still overlap from
                    // where they were cut: their cells meet, their spheres overlap
                    let born = |j: usize, o: usize| kin[j].is_some_and(|(from, b)| (from == live[o] || kin[o].is_some_and(|ko| ko == (from, b))) && now < b + super::shatter::KIN_S);
                    if born(i, k) || born(k, i) {
                        continue;
                    }
                    let before = [(x[i], u[i]), (x[k], u[k])];
                    // how far a body reaches along inertial unit n: a piece of a break its hull (`Body::support`), any
                    // other its sphere
                    let ext = |p: usize, n: DVec3| -> f64 { if pieces[p] { self.bodies[live[p]].support(turns[p].inverse() * n) } else { rl[p] } };
                    // a body whose centre is in another's hole meets that hole's floor, not its sphere
                    let floor = |p: usize, o: usize| -> Option<(DVec3, f64)> {
                        let rot = rots[p]?;
                        holes[p].iter().find_map(|&(d, s0)| {
                            let axis = rot * d;
                            let h = axis.dot(x[o] - x[p]) - s0;
                            (h >= 0.0).then(|| (axis, ext(o, -axis) - h))
                        })
                    };
                    let (fi, fk) = (floor(i, k), floor(k, i));
                    let (n, over) = match (fi, fk) {
                        (Some(f), _) => f,
                        (_, Some((n, over))) => (-n, over),
                        _ => {
                            // separating axes: the line between their centres and each one's faces (k's turned to
                            // push k off i), the touch along the one they overlap least on; spheres the line alone.
                            // shortcut: the axes across an edge of each are left out, so two edges crossing push along
                            // a face, a little deep; add them if pieces are seen jumping off each other's edges
                            let d = x[k] - x[i];
                            let line = d.normalize_or(DVec3::X);
                            let mut best = (line, ext(i, line) + ext(k, -line) - d.length());
                            let faces = self.bodies[live[i]].axes().iter().map(|&(a, r)| (turns[i] * a, r, i)).chain(self.bodies[live[k]].axes().iter().map(|&(a, r)| (-(turns[k] * a), r, k)));
                            for (n, r, of) in faces {
                                if best.1 <= 0.0 {
                                    break;
                                }
                                let over = if of == i { r + ext(k, -n) } else { ext(i, n) + r } - n.dot(d);
                                if over < best.1 {
                                    best = (n, over);
                                }
                            }
                            best
                        }
                    };
                    moved |= over > 0.0 && contact_along(&mut x, &mut u, &ml, (ext(i, n), ext(k, -n)), &spin, i, k, n, over, hs);
                    for (j, (bx, bu)) in [i, k].into_iter().zip(before) {
                        jolts[j].0 += x[j] - bx;
                        jolts[j].1 += u[j] - bu;
                    }
                }
                // (the pull stays where the bodies were before the contacts' pushes of a few cm: asking it again
                // doubled the pull's work in a settling heap's substeps; the reference asks it again, `REPULL`)
                if moved && repull() {
                    near(&x, &ml, &rl, g, &mut a);
                }
            }
            // a body on rails round a live one that was pushed keeps its own motion (`jolt`; the live ones are
            // inertial here)
            for (k, &i) in live.iter().enumerate() {
                for s in self.free.iter_mut().flatten().filter(|s| !s.live && s.around == i as u16) {
                    s.p -= jolts[k].0;
                    s.v -= jolts[k].1;
                }
            }
        }
        self.clocks_on(h);
        self.put_live(&live, &anchors, &x, &u, t + h);
        for (u, a) in u.iter_mut().zip(self.far(&live, &x, t + h, g)) {
            *u += a * (0.5 * h);
        }
        self.kick_rails(t + h, 0.5 * h, g);
        self.put_live(&live, &anchors, &x, &u, t + h);
    }
    /// The live bodies' states from their inertial `x`, `u` at t (all states at t): first relative to the sun, then each
    /// on its dominant body (`anchors`), which may be one of them.
    fn put_live(&mut self, live: &[usize], anchors: &[u16], x: &[DVec3], u: &[DVec3], t: f64) {
        let sun = self.motion(SUN, t);
        for (k, &i) in live.iter().enumerate() {
            let s = self.free[i].as_mut().unwrap();
            (s.around, s.p, s.v) = (SUN, x[k] - sun.0, u[k] - sun.1);
        }
        for (k, &i) in live.iter().enumerate() {
            let (xd, vd) = self.motion(anchors[k], t);
            let s = self.free[i].as_mut().unwrap();
            (s.around, s.p, s.v) = (anchors[k], x[k] - xd, u[k] - vd);
        }
    }
    /// The far pull at t on the live bodies (at `x`): every body not live and the sun, m/s2.
    fn far(&self, live: &[usize], x: &[DVec3], t: f64, g: f64) -> Vec<DVec3> {
        let nb = self.bodies.len();
        let others: Vec<(DVec3, f64)> = (0..nb).filter(|&j| !self.free[j].is_some_and(|s| s.live)).map(|j| (self.centre_at(j as u16, t), self.mass(j))).chain([(self.sky.sun(t), self.sky.sun_mass)]).collect();
        (0..live.len()).map(|k| others.iter().map(|&(r, m)| pull(r - x[k]) * (g * m)).sum()).collect()
    }
    /// Every body on rails kicked by the far pull at t for `k` seconds: by every body and the sun but its dominant one,
    /// less what they pull its dominant body by (the tides: its rails are its two-body orbit round it); the sun, which
    /// does not move, by nothing.
    pub(super) fn kick_rails(&mut self, t: f64, k: f64, g: f64) {
        let nb = self.bodies.len();
        if self.free.iter().flatten().all(|s| s.live) {
            return;
        }
        let r: Vec<DVec3> = (0..nb).map(|j| self.centre_at(j as u16, t)).chain([self.sky.sun(t)]).collect();
        let m: Vec<f64> = (0..nb).map(|j| self.mass(j)).chain([self.sky.sun_mass]).collect();
        for i in 0..nb {
            let Some(mut s) = self.free[i].filter(|s| !s.live) else { continue };
            let d = if s.around == SUN { nb } else { s.around as usize };
            let mut a = DVec3::ZERO;
            for j in (0..=nb).filter(|&j| j != i && j != d) {
                let tide = if d == nb { DVec3::ZERO } else { pull(r[j] - r[d]) };
                a += (pull(r[j] - r[i]) - tide) * (g * m[j]);
            }
            s.v += a * k;
            self.free[i] = Some(s);
        }
    }
}

#[cfg(test)]
thread_local! {
    /// `modes` asks every pair, not its sweep's: the reference its tests hold it to.
    pub(super) static ALL_PAIRS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The pull is asked again after a substep's contacts moved bodies: the reference its tests hold `chunk` to.
    pub(super) static REPULL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// No substep budget (`WORK`): the reference its tests hold the budget to.
    pub(super) static NO_BUDGET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The substep work done (`WORK`'s units) and the chunks whose substeps the budget cut, since the test zeroed it.
    pub(super) static SPENT: std::cell::Cell<(f64, usize)> = const { std::cell::Cell::new((0.0, 0)) };
}
fn no_budget() -> bool {
    #[cfg(test)]
    if NO_BUDGET.with(|a| a.get()) {
        return true;
    }
    false
}
#[allow(unused_variables)]
fn spent(work: f64, cut: bool) {
    #[cfg(test)]
    SPENT.with(|s| s.set((s.get().0 + work, s.get().1 + cut as usize)));
}
fn all_pairs() -> bool {
    #[cfg(test)]
    if ALL_PAIRS.with(|a| a.get()) {
        return true;
    }
    false
}
fn repull() -> bool {
    #[cfg(test)]
    if REPULL.with(|a| a.get()) {
        return true;
    }
    false
}

/// The pull towards `d` at unit G and mass, 1/m2 along it.
fn pull(d: DVec3) -> DVec3 {
    d / (d.length_squared() * d.length())
}

/// Whether body k is b's satellite, or a satellite's, down the dominant bodies `dom`.
fn under(dom: &[u16], k: usize, b: usize) -> bool {
    let mut d = dom[k];
    while d != SUN {
        if d as usize == b {
            return true;
        }
        d = dom[d as usize];
    }
    false
}

/// The live bodies' pull on each other at `x` (of masses `m`, radii `r`), each pair once in a fixed order, its force
/// shared (the third law): `a` m/s2. Inside each other (closer than their radii together) the pull falls linearly to
/// nothing at one centre, as inside a ball, not a point's: two pieces made on one spot are not flung apart (W1).
fn near(x: &[DVec3], m: &[f64], r: &[f64], g: f64, a: &mut [DVec3]) {
    a.fill(DVec3::ZERO);
    for i in 0..x.len() {
        for j in i + 1..x.len() {
            let d = x[j] - x[i];
            let s = d.length().max(r[i] + r[j]);
            let f = d * (g / (s * s * s));
            a[i] += f * m[j];
            a[j] -= f * m[i];
        }
    }
}

/// The pairs of spheres at `x` of radii `r` that overlap, by a sorted sweep along x (the reference is every pair:
/// the test `the_sweep_finds_every_touching_pair`), in a fixed order.
pub(super) fn touching(x: &[DVec3], r: &[f64]) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..x.len()).collect();
    order.sort_by(|&a, &b| (x[a].x - r[a]).total_cmp(&(x[b].x - r[b])).then(a.cmp(&b)));
    let mut pairs = Vec::new();
    for (n, &i) in order.iter().enumerate() {
        for &k in &order[n + 1..] {
            if x[k].x - r[k] > x[i].x + r[i] {
                break;
            }
            if (x[k] - x[i]).length_squared() < (r[i] + r[k]) * (r[i] + r[k]) {
                pairs.push((i.min(k), i.max(k)));
            }
        }
    }
    pairs
}

/// The contact of live bodies i and k (ADR 0358, how pieces settle), inertial positions `x`, velocities `u`: pushed
/// apart along unit `n` (from i to k: the face or line they overlap least along, or a hole's floor) by `over` m, the
/// depth they overlap by, each by the other's share of their mass; what they close at along that line goes
/// (restitution 0), and what their grounds slide at along each other (their turning `spin` with it, at `lever`, how far
/// each reaches along n to the touch; `hs` the substep) is slowed by Coulomb friction,
/// `FRICTION` times what closing went, shared the same way. Whether they touched. Friction does not turn them: a body's spin is about its own +z alone, which a push off that axis could
/// not keep. shortcut: resting pieces are not welded into one compound (a body that sleeps); weld them when settled
/// heaps cost too much to step.
#[allow(clippy::too_many_arguments)]
fn contact_along(x: &mut [DVec3], u: &mut [DVec3], m: &[f64], lever: (f64, f64), spin: &[DVec3], i: usize, k: usize, n: DVec3, over: f64, hs: f64) -> bool {
    let (wi, wk) = (m[k] / (m[i] + m[k]), m[i] / (m[i] + m[k]));
    x[i] -= n * (over * wi);
    x[k] += n * (over * wk);
    let rel = (u[k] + spin[k].cross(-n * lever.1)) - (u[i] + spin[i].cross(n * lever.0));
    let close = rel.dot(n).min(0.0);
    let slide = rel - n * rel.dot(n);
    let grip = slide.normalize_or_zero() * slide.length().min(FRICTION * -close);
    let dv = n * close + grip;
    u[i] += dv * wi;
    u[k] -= dv * wk;
    // the substep's drift moved them by half the slide friction takes back (the half kick before it): taken back
    // too, so a piece held by friction stays where it is, not creeping downhill at the pull times hs / 2
    x[i] += grip * (wi * 0.5 * hs);
    x[k] -= grip * (wk * 0.5 * hs);
    true
}

/// Where a body on a two-body orbit round a centre of `mu` (G times both masses) is `dt` seconds on from `p`, `v`
/// (ADR 0358: universal variables, Curtis's algorithm 3.4, exact on any conic): the rails, a free body's pose away
/// from its state's time, and a jump of the clock.
pub fn kepler(p: DVec3, v: DVec3, mu: f64, dt: f64) -> (DVec3, DVec3) {
    let r0 = p.length();
    if dt == 0.0 || !(r0 > 0.0 && mu > 0.0) {
        return (p, v);
    }
    let sm = mu.sqrt();
    let alpha = 2.0 / r0 - v.length_squared() / mu;
    // (whole orbits off an ellipse's time: the root is then near)
    let dt = if alpha > 0.0 { dt % (std::f64::consts::TAU / (mu * alpha.powi(3)).sqrt()) } else { dt };
    if dt == 0.0 {
        return (p, v);
    }
    let vr = p.dot(v) / r0;
    let stumpff = |z: f64| -> (f64, f64) {
        if z > 1e-3 {
            let q = z.sqrt();
            ((1.0 - q.cos()) / z, (q - q.sin()) / (q * q * q))
        } else if z < -1e-3 {
            let q = (-z).sqrt();
            ((q.cosh() - 1.0) / -z, (q.sinh() - q) / (q * q * q))
        } else {
            (0.5 - z / 24.0 + z * z / 720.0, 1.0 / 6.0 - z / 120.0 + z * z / 5040.0)
        }
    };
    // the time to universal anomaly x and its rate (r / sqrt(mu)), both rising with x
    let time = |x: f64| -> (f64, f64) {
        let z = alpha * x * x;
        let (c, s) = stumpff(z);
        let t = (r0 * vr / sm * x * x * c + (1.0 - alpha * r0) * x * x * x * s + r0 * x) / sm;
        let r = r0 * vr / sm * x * (1.0 - z * s) + (1.0 - alpha * r0) * x * x * c + r0;
        (t, r / sm)
    };
    // bracketed Newton: [lo, hi] holds the root, a Newton step that leaves it bisects
    let (mut lo, mut hi) = (0.0_f64, (sm * dt / r0).abs().max(1e-12) * dt.signum());
    // (the time rises with x, so one that overflows, cosh far out on a hyperbola, lies past `dt`: the root is inside)
    loop {
        if !hi.is_finite() {
            return (p + v * dt, v);
        }
        let t = time(hi).0;
        if !t.is_finite() || (t - dt) * dt.signum() >= 0.0 {
            break;
        }
        lo = hi;
        hi *= 2.0;
    }
    let (mut lo, mut hi) = if lo < hi { (lo, hi) } else { (hi, lo) };
    let mut x = if alpha > 0.0 { (sm * alpha * dt).clamp(lo, hi) } else { 0.5 * (lo + hi) };
    // (Newton's step taken only while it at least halves the step before, as `rtsafe`: far out on a hyperbola it
    // crawls)
    let mut last = hi - lo;
    for _ in 0..200 {
        let (t, rate) = time(x);
        // (an overflowed time is past `dt` on x's side; NaN would compare false and shut the wrong end)
        if if t.is_finite() && rate.is_finite() { t < dt } else { x < 0.0 } {
            lo = x;
        } else {
            hi = x;
        }
        let mut next = x - (t - dt) / rate;
        if !(next > lo && next < hi) || (next - x).abs() > 0.5 * last {
            next = 0.5 * (lo + hi);
        }
        last = (next - x).abs();
        if (next - x).abs() <= 1e-13 * x.abs().max(1e-9) {
            x = next;
            break;
        }
        x = next;
    }
    let z = alpha * x * x;
    let (c, s) = stumpff(z);
    let (f, g) = (1.0 - x * x / r0 * c, dt - x * x * x / sm * s);
    let q = p * f + v * g;
    let r = q.length();
    let (fd, gd) = (sm / (r * r0) * (z * x * s - x), 1.0 - x * x / r * c);
    (q, p * fd + v * gd)
}
