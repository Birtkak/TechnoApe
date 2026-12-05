//! A body struck past its binding energy breaks (ADR 0340 4b): Leinhardt and Stewart (2012)'s law sets the mass the
//! largest remnant keeps, a power law of radii the pieces, a cap of the body at the impact site is split into convex
//! cells (a power diagram, one cell a piece), each piece a fragment body of its parent's ground inside its cell
//! (`Body::from_cell`) flying off at speeds in units of the escape speed, momentum kept. The plan (`plan_break`) is
//! made once on the server; `shatter` applies it, there and on every client, from the same numbers.
use super::*;
use crate::bodies::{Cut, Fragment, Free, SUN};
use glam::DAffine3;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// The smallest piece made a body, m (radius): smaller ones are the unresolved budget.
pub const R_MIN: f64 = 20.0;
/// The most pieces one break makes (ADR 0370: the developer, laggy with 256; the rest of the law is the unresolved).
pub const PER_BREAK: usize = 10;
/// The fewest: a break makes this many even when the law has none over `R_MIN` (ADR 0370), room allowing.
pub const LEAST: usize = 3;
/// The pieces' cumulative size law N(>r) ~ r^-2.85 and the second-largest's share of the ejected mass (LS12).
const SLOPE: f64 = 2.85;
const SECOND: f64 = 0.026;
/// Points over the cap that the cells are fitted by and their volumes and centroids reckoned from.
const SAMPLES: usize = 120_000;
/// Rounds of moving the seeds to their cells' middles and weighting them towards their masses.
const ROUNDS: usize = 8;
/// A piece holding fewer of the samples than this is too small to carry a cell: unresolved.
const MIN_SAMPLES: usize = 8;
/// Speeds in units of the escape speed: at least `SPEED_MIN`, an exponential tail of mean `SPEED_TAIL` over it.
const SPEED_MIN: f64 = 0.5;
const SPEED_TAIL: f64 = 0.5;
/// A piece's own spin, rad/s, at most this off its parent's.
const SPIN_RAND: f64 = 0.002;
/// The roughness of the cut faces, m (`Cell::noise_amp`).
const WARP_AMP: f64 = 4.0;
/// Pieces of one break, and a piece and its parent, do not touch for this long after it, s: they overlap as spheres
/// where they were cut (`chunk`'s contact).
pub(super) const KIN_S: f64 = 30.0;

/// A break, made by `World::plan_break` and applied by `World::shatter` (server and clients alike): body `body` at
/// world time `t` loses `cap`, its mass is `mass` after, its velocity changes by `dv` (inertial: its recoil), and its
/// pieces are added as fragments with their free states. `returned` and `lost` are the unresolved mass (pieces
/// under `R_MIN`): bound, back in the body's mass; unbound, gone with its inertial velocity change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shatter {
    pub body: u16,
    pub t: f64,
    pub cap: Cell,
    pub mass: f64,
    pub dv: DVec3,
    pub pieces: Vec<(Fragment, Free)>,
    pub returned: f64,
    pub lost: (f64, DVec3),
}

/// What a break is planned from (`World::break_job`): the struck body's numbers at the time it breaks, its ground
/// shared. `plan` makes the break from them alone, on any thread: the tick does not wait for it (ADR 0362).
pub struct BreakJob {
    body: usize,
    parent: Arc<Body>,
    m_t: f64,
    m_imp: f64,
    speed: f64,
    dir: DVec3,
    site: DVec3,
    seed: u64,
    room: usize,
    big_g: f64,
    rot: DQuat,
    omega: DVec3,
    t: f64,
    name: String,
    made: usize,
    home_r: f64,
    lr: f64,
    scars: usize,
}

/// `ns` distinct indices of `np` points (ns at most np) for a break's seeds: every 7919th from the 13th, the next
/// free one where that one was taken (the review of T3: `k * 7919 % np` repeats where np shares a factor with 7919 or
/// is under ns, and two seeds at one point have no plane between them).
pub(super) fn seed_points(np: usize, ns: usize) -> Vec<usize> {
    assert!(ns <= np, "{ns} seeds of {np} points");
    let (mut used, mut out, mut j) = (vec![false; np], Vec::with_capacity(ns), 13 % np);
    for _ in 0..ns {
        while used[j] {
            j = (j + 1) % np;
        }
        used[j] = true;
        out.push(j);
        j = (j + 7919) % np;
    }
    out
}

/// A small deterministic stream of numbers in [0, 1).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = mix(self.0.wrapping_add(0x9e37_79b9_7f4a_7c15));
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

impl World {
    /// The break strike `s` makes on body `body` at `site` (its frame, from its centre: where it struck), flying along
    /// `dir` (its frame's axes), from `seed`, at most `most` pieces (`PER_BREAK`); None where it does not break it (Q_R at most Q_RD*), the body is a gas
    /// body or a fragment, or the world has no room for a piece.
    pub fn plan_break(&self, body: usize, site: DVec3, s: &crate::impact::Strike, dir: DVec3, seed: u64, most: usize) -> Option<Shatter> {
        self.break_job(body, site, s, dir, seed, most, self.time).map(BreakJob::plan)
    }
    /// `plan_break`'s numbers, read now, for a break at world time `at` (now or later: the body's turning is known
    /// ahead), to be planned on a worker; None where it does not break.
    #[allow(clippy::too_many_arguments)]
    pub fn break_job(&self, body: usize, site: DVec3, s: &crate::impact::Strike, dir: DVec3, seed: u64, most: usize, at: f64) -> Option<BreakJob> {
        let b = &self.bodies[body];
        let room = crate::bodies::MAX.saturating_sub(self.bodies.len()).min(most);
        if b.gas || self.is_fragment(body) || room == 0 {
            return None;
        }
        let (m_t, r) = (self.mass(body), b.radius);
        let m_imp = crate::impact::impactor_kg(s);
        let d = crate::impact::disruption(m_t, r, m_imp, s.speed, self.big_g());
        if !d.breaks() {
            return None;
        }
        const H: f64 = 0.5;
        let rot = self.pose(body, at).rot;
        let (ax, ang) = (self.pose(body, at + H).rot * self.pose(body, at - H).rot.inverse()).to_axis_angle();
        Some(BreakJob {
            body,
            parent: b.clone(),
            m_t,
            m_imp,
            speed: s.speed,
            dir,
            site,
            seed,
            room,
            big_g: self.big_g(),
            rot,
            omega: ax * (ang / (2.0 * H)),
            t: at,
            name: self.rows[body].name.clone(),
            made: self.fragments.iter().filter(|f| f.from as usize == body).count(),
            home_r: self.bodies[0].radius,
            lr: d.lr,
            scars: b.scars().len(),
        })
    }
}

impl Shatter {
    /// Whether it is a break to take, without a world (`net::fits` adds the world's own checks; a save's break on its
    /// way, the bug hunt's T4): its cap of reach, its numbers finite, its mass over 0 (`set_mass`), each piece of its
    /// body with a cut and a finite state at its time.
    pub fn sane(&self) -> bool {
        let fin = |x: f64| x.is_finite() && x.abs() < 1e40;
        self.cap.valid()
            && fin(self.t)
            && self.t.abs() < crate::bodies::T_MAX
            && self.mass > 0.0
            && fin(self.mass)
            && self.dv.is_finite()
            && self.dv.length() < 3e8
            && fin(self.returned)
            && fin(self.lost.0)
            && self.lost.1.is_finite()
            && self.pieces.iter().all(|(f, st)| f.from == self.body && f.cut.is_some() && f.name.len() <= 64 && st.finite() && st.around == self.body && st.t == self.t)
    }
}

impl BreakJob {
    /// The break (seconds of work on every core: the power diagram, each piece's reach).
    pub fn plan(self) -> Shatter {
        let BreakJob { body, parent, m_t, m_imp, dir, site, seed, rot, omega, t, made, .. } = self;
        let r = parent.radius;
        let m_tot = m_t + m_imp;
        let axis = site.normalize();
        let depth = Cell::for_fraction(r, self.lr);
        let s0 = r - depth;
        let mut rng = Rng(seed ^ 0x5a7e_b12e);
        let noise_seed = mix(seed ^ 0xce11);
        // the cap's points, uniform in the ball beyond its plane
        let (u, v) = axis.any_orthonormal_pair();
        let side = if s0 > 0.0 { (r * r - s0 * s0).sqrt() } else { r };
        // and out of the cells a break took before (the bug hunt's T3: a second break copied the first one's land and
        // counted its empty room as mass)
        let gone = parent.has_removed();
        let (mut pts, mut drawn) = (Vec::with_capacity(SAMPLES), 0usize);
        while pts.len() < SAMPLES && drawn < 64 * SAMPLES {
            let q = axis * (s0 + (r - s0) * rng.next()) + u * side * (2.0 * rng.next() - 1.0) + v * side * (2.0 * rng.next() - 1.0);
            if q.length_squared() <= r * r {
                drawn += 1;
                if !(gone && parent.in_removed(q)) {
                    pts.push(q);
                }
            }
        }
        // (a cap wholly in an old hole has no ground: one point, under `MIN_SAMPLES`, makes no piece)
        if pts.is_empty() {
            pts.push(axis * r);
        }
        let np = pts.len();
        // the ejecta: the law's share of the masses, less what of the cap an old hole left empty (the review of T3),
        // which the body keeps
        let m_ej = (1.0 - self.lr) * m_tot * (np as f64 / drawn.max(1) as f64).min(1.0);
        let m_lr = m_tot - m_ej;
        // the pieces' masses by the power law from the second largest down to R_MIN or the room
        let rho = m_t / (4.0 / 3.0 * PI * r.powi(3));
        let r2 = (3.0 * SECOND * m_ej / (4.0 * PI * rho)).cbrt();
        let mut want: Vec<f64> = (1..=self.room).map(|k| r2 * (k as f64).powf(-1.0 / SLOPE)).enumerate().take_while(|&(i, rk)| i < LEAST || rk >= R_MIN).map(|(_, rk)| rk).map(|rk| 4.0 / 3.0 * PI * rho * rk.powi(3)).collect();
        while want.iter().sum::<f64>() > 0.9 * m_ej {
            want.pop();
        }
        // (fewer points than cells: no piece, the cap all dust; the review of T3: seeds repeated had no plane between)
        if np < 2 * want.len().max(1) {
            want.clear();
        }
        let dust = (m_ej - want.iter().sum::<f64>()).max(0.0);
        let nd = want.len().max(1);
        let targets: Vec<f64> = want.iter().copied().chain(std::iter::repeat_n(dust / nd as f64, nd)).collect();
        // a power diagram fitted to the targets: seeds at points, moved to their cells' middles, weighted
        let ns = targets.len();
        let mut seeds: Vec<DVec3> = seed_points(np, ns).into_iter().map(|j| pts[j]).collect();
        let mut w = vec![0.0f64; ns];
        let per = (PI * depth * depth * (3.0 * r - depth) / 3.0) / drawn.max(1) as f64;
        let rad = |n: f64| (3.0 * n * per / (4.0 * PI)).cbrt();
        let tn: Vec<f64> = targets.iter().map(|m| m / m_ej * np as f64).collect();
        let assign = |seeds: &[DVec3], w: &[f64]| -> (Vec<usize>, Vec<DVec3>) {
            let own: Vec<usize> = pts.par_iter().map(|q| (0..ns).min_by(|&a, &b| ((*q - seeds[a]).length_squared() - w[a]).total_cmp(&((*q - seeds[b]).length_squared() - w[b]))).unwrap()).collect();
            let (mut n, mut c) = (vec![0usize; ns], vec![DVec3::ZERO; ns]);
            for (q, &k) in pts.iter().zip(&own) {
                n[k] += 1;
                c[k] += *q;
            }
            let mid = c.iter().zip(&n).map(|(c, &k)| if k > 0 { *c / k as f64 } else { DVec3::ZERO }).collect();
            (n, mid)
        };
        for _ in 0..ROUNDS {
            let (n, c) = assign(&seeds, &w);
            for k in 0..ns {
                if n[k] > 0 {
                    seeds[k] = c[k];
                }
                w[k] += rad(tn[k]).powi(2) - rad(n[k] as f64).powi(2);
            }
        }
        let (n, centroid) = assign(&seeds, &w);
        // each piece that holds enough of the cap: its cell (the cap's plane and its neighbours' faces)
        let reach = r + AMP + BUILD_HEADROOM + 2.0 * WARP_AMP;
        let cap = Cell::new([Plane { n: -axis, d: -s0 }], noise_seed, WARP_AMP);
        // an earlier break's hole (a cap: one plane) bounds every piece, so none holds the land it took (T3).
        // shortcut: the hole's face is warped by its own break's seed and the piece's by this one's, so a sliver up to
        // 2 WARP_AMP deep along it is held twice or by neither; warp the face by the hole's seed if one is seen
        let holes: Vec<Plane> = parent.removed().iter().filter(|c| c.planes.len() == 1).map(|c| Plane { n: -c.planes[0].n, d: -c.planes[0].d }).collect();
        let cells: Vec<Option<Cell>> = (0..want.len())
            .into_par_iter()
            .map(|k| {
                if n[k] < MIN_SAMPLES {
                    return None;
                }
                let mut others: Vec<usize> = (0..ns).filter(|&j| j != k).collect();
                others.sort_by(|&a, &b| (seeds[a] - seeds[k]).length_squared().total_cmp(&(seeds[b] - seeds[k]).length_squared()));
                let mut planes = vec![cap.planes[0]];
                planes.extend(holes.iter().copied());
                planes.extend(others.iter().map(|&j| {
                    let nn = seeds[j] - seeds[k];
                    let l = nn.length();
                    Plane { n: nn / l, d: (seeds[j].length_squared() - seeds[k].length_squared() - w[j] + w[k]) / (2.0 * l) }
                }));
                let kept = faces(&planes, reach);
                (kept.len() <= super::cells::MAX_PLANES).then(|| Cell { planes: kept.iter().map(|&p| planes[p]).collect(), noise_seed, noise_amp: WARP_AMP })
            })
            .collect();
        // the motion: the body's pose and turning at the break, the escape speed of both masses
        let v_esc = (2.0 * self.big_g * m_tot / r).sqrt();
        let vol = |h: f64| PI * h * h * (3.0 * r - h) / 3.0;
        let z_cap = 3.0 * (2.0 * r - depth).powi(2) / (4.0 * (3.0 * r - depth));
        let lr_mid = -axis * (vol(depth) * z_cap / (4.0 / 3.0 * PI * r.powi(3) - vol(depth)));
        let name = &self.name;
        // each piece's reach from its middle, which sizes its body (`Body::of_cell`): the slow part, on every core
        let fars: Vec<Option<f64>> = cells.par_iter().enumerate().map(|(k, c)| c.as_ref().map(|c| Body::piece_reach(&parent, c, DAffine3::from_translation(-centroid[k]), self.scars))).collect();
        let (mut pieces, mut momentum, mut resolved) = (Vec::new(), DVec3::ZERO, 0.0);
        for (k, (cell, far)) in cells.into_iter().zip(fars).enumerate() {
            let speed = v_esc * (SPEED_MIN - SPEED_TAIL * (1.0 - rng.next()).ln());
            let spin = omega.dot(rot * DVec3::Z) + SPIN_RAND * (2.0 * rng.next() - 1.0);
            let Some(cell) = cell else { continue };
            let (c, m) = (centroid[k], n[k] as f64 / np as f64 * m_ej);
            let vel = rot * ((c - lr_mid).normalize() * speed) + omega.cross(rot * c);
            let r_eq = (3.0 * m / (4.0 * PI * rho)).cbrt();
            let f = Fragment {
                name: format!("{name} fragment {}", made + pieces.len() + 1),
                from: body as u16,
                size: (self.home_r / r_eq).clamp(1.0, 1e4),
                orbit: ((c.length() / r).max(1e-3), 0.0),
                cut: Some(Cut { cell, t: DAffine3::from_translation(-c), born: t, far: far.unwrap_or(R_MIN), scars: self.scars as u32 }),
            };
            momentum += vel * m;
            resolved += m;
            pieces.push((f, Free { t, around: body as u16, p: rot * c, v: vel, base: rot, angle: 0.0, spin, m, live: true }));
        }
        // the unresolved: the bound share falls back into the body, the rest leaves at its mean speed outward
        let unresolved = m_ej - resolved;
        let returned = unresolved * (1.0 - (-(1.0 - SPEED_MIN) / SPEED_TAIL).exp());
        let m_lost = unresolved - returned;
        let v_lost = rot * axis * (v_esc * (1.0 + SPEED_TAIL)) + omega.cross(rot * axis * z_cap);
        // every velocity shifted by one so the momentum (the impactor's, in the body's frame before) is kept
        let p_imp = rot * dir.normalize() * (self.speed * m_imp);
        let dv = (p_imp - momentum - v_lost * m_lost) / m_tot;
        Shatter { body: body as u16, t, cap, mass: m_lr + returned, dv, pieces, returned, lost: (m_lost, v_lost + dv) }
    }
}

impl World {
    /// Break `s`, planned at its strike, made to fit the world as it is when it lands (the server's, before `shatter`):
    /// the pieces past the room now leave with the lost mass (their mass and momentum kept), and the pieces are named
    /// after the fragments of its body made meanwhile (a `/fragment`), so no two bodies share a name.
    pub fn fit_break(&self, s: &mut Shatter) {
        self.fit(s, crate::bodies::MAX.saturating_sub(self.rows.len()));
    }
    pub(super) fn fit(&self, s: &mut Shatter, room: usize) {
        for (_, st) in s.pieces.drain(room.min(s.pieces.len())..) {
            let (m0, v0) = s.lost;
            let m = m0 + st.m;
            s.lost = (m, (v0 * m0 + (st.v + s.dv) * st.m) / m);
        }
        let b = s.body as usize;
        let made = self.fragments.iter().filter(|f| f.from as usize == b).count();
        for (k, (f, _)) in s.pieces.iter_mut().enumerate() {
            f.name = format!("{} fragment {}", self.rows[b].name, made + k + 1);
        }
    }

    /// Applies break `s` (`plan_break`'s, here or from the server): the cap out of the body, its mass and recoil, its
    /// pieces added as fragments in order (built on every core) with their free states. The bodies added.
    pub fn shatter(&mut self, s: &Shatter) -> Result<std::ops::Range<usize>, String> {
        let b = s.body as usize;
        // all of it or nothing: a piece refused after the cap was out would leave the server and its clients apart
        if b >= self.bodies.len() || self.rows.len() + s.pieces.len() > crate::bodies::MAX {
            return Err(format!("a break of {} pieces on body {b}: no room in a world of {} bodies", s.pieces.len(), self.rows.len()));
        }
        for (f, _) in &s.pieces {
            f.check(&self.rows)?;
            f.cut.as_ref().ok_or_else(|| format!("fragment '{}' of a break has no cut", f.name))?;
        }
        self.free_to(s.t);
        if self.free[b].is_none() {
            let parent = self.bodies[b].parent;
            self.free_row(b, if parent == INERTIAL { SUN } else { parent as u16 }, s.t);
        }
        self.remove_cell(b, s.cap.clone());
        self.set_mass(b, s.mass);
        self.jolt(b, DVec3::ZERO, s.dv);
        let first = self.bodies.len();
        // (one after the other: a body over its cut is quick, and the frame thread waits on no busy pool; the review)
        let built: Vec<Body> = s.pieces.iter().enumerate().map(|(k, (f, _))| self.cut_body(first + k, f, f.cut.as_ref().expect("a break's piece has its cut"))).collect();
        for ((f, st), body) in s.pieces.iter().zip(built) {
            let i = self.push_fragment(f.clone(), Some(body))?;
            self.free[i] = Some(*st);
        }
        if self.time != s.t {
            self.free_to(self.time);
        }
        Ok(first..self.bodies.len())
    }

    /// The piece of break `s` (its bodies from `first`) one at `pos` of its body's frame (shared coordinates) stands
    /// on: in its cell and within its reach (`Cut::far`, and 4 m: its ground). An outer cell is open outwards, so one
    /// high over the body is in a cell but on no piece (the review: a spectator 20 km up was handed to one).
    pub fn piece_at(&self, s: &Shatter, first: usize, pos: DVec3) -> Option<usize> {
        let q = pos - self.bodies[s.body as usize].centre;
        s.pieces.iter().position(|(f, _)| f.cut.as_ref().is_some_and(|c| c.t.transform_point3(q).length() <= c.far + 4.0 && c.cell.inside(q))).map(|k| first + k)
    }

    /// One standing at `pos` with `vel` (its frame's) handed to frame `g` where it is (`reframe`'s handover), its
    /// velocity kept relative to the ground it stood on: it rides that piece. The turn from the old frame to the new.
    pub fn ride(&self, pos: &mut DVec3, vel: &mut DVec3, g: usize) -> DQuat {
        let f = self.frame_at(*pos);
        let x = self.to_inertial(*pos);
        let turn = self.pose(g, self.time).rot.inverse() * self.pose(f, self.time).rot;
        *pos = self.from_inertial(g, x);
        *vel = turn * *vel;
        turn
    }

    /// Every cell taken out of a body (`Body::removed`), by body: what a save keeps and a joining client is sent.
    pub fn removed_cells(&self) -> Vec<(u16, Cell)> {
        (0..self.bodies.len()).flat_map(|i| self.bodies[i].removed().into_iter().map(move |c| (i as u16, c))).collect()
    }

    /// Body i's break (`Cut::born`) and the body it came from, when it is a piece of one.
    pub(super) fn kin(&self, i: usize) -> Option<(usize, f64)> {
        let k = (i + self.fragments.len()).checked_sub(self.bodies.len())?;
        self.fragments[k].cut.as_ref().map(|c| (self.fragments[k].from as usize, c.born))
    }

    /// Body i's holes: each one-plane cell taken out of it, as its axis (its frame) and the floor's distance from its
    /// centre along it.
    pub(super) fn holes(&self, i: usize) -> Vec<(DVec3, f64)> {
        if !self.bodies[i].has_removed() {
            return Vec::new();
        }
        self.bodies[i].removed().iter().filter(|c| c.planes.len() == 1).map(|c| (-c.planes[0].n, -c.planes[0].d)).collect()
    }
}

/// The planes (by index) that bound the convex cell `n.q <= d` of all `planes` inside the cube of half-side `reach`:
/// a convex polyhedron clipped by each in turn, a plane kept when a face of it is left.
fn faces(planes: &[Plane], reach: f64) -> Vec<usize> {
    let mut kept: Vec<usize> = clip(planes, DVec3::ZERO, reach).iter().map(|f| f.1).filter(|&t| t != BOX).collect();
    kept.sort_unstable();
    kept.dedup();
    kept
}

/// The face of `clip`'s polyhedron left of its cube.
pub(super) const BOX: usize = usize::MAX;

/// The faces of the convex cell `n.q <= d` of all `planes` inside the cube of half-side `reach` round `mid`: each a
/// polygon and the plane it lies on (by index, `BOX` for the cube's), the cube clipped by each plane in turn.
pub(super) fn clip(planes: &[Plane], mid: DVec3, reach: f64) -> Vec<(Vec<DVec3>, usize)> {
    let l = reach;
    let c = |x: f64, y: f64, z: f64| mid + DVec3::new(x, y, z) * l;
    // the cube's six faces
    let mut poly: Vec<(Vec<DVec3>, usize)> = vec![
        (vec![c(-1., -1., -1.), c(-1., 1., -1.), c(-1., 1., 1.), c(-1., -1., 1.)], BOX),
        (vec![c(1., -1., -1.), c(1., 1., -1.), c(1., 1., 1.), c(1., -1., 1.)], BOX),
        (vec![c(-1., -1., -1.), c(1., -1., -1.), c(1., -1., 1.), c(-1., -1., 1.)], BOX),
        (vec![c(-1., 1., -1.), c(1., 1., -1.), c(1., 1., 1.), c(-1., 1., 1.)], BOX),
        (vec![c(-1., -1., -1.), c(1., -1., -1.), c(1., 1., -1.), c(-1., 1., -1.)], BOX),
        (vec![c(-1., -1., 1.), c(1., -1., 1.), c(1., 1., 1.), c(-1., 1., 1.)], BOX),
    ];
    let eps = 1e-9 * l;
    for (k, p) in planes.iter().enumerate() {
        let out = |v: DVec3| p.n.dot(v) - p.d;
        if poly.iter().all(|(f, _)| f.iter().all(|&v| out(v) <= eps)) {
            continue;
        }
        let mut cut = Vec::new();
        let mut next = Vec::with_capacity(poly.len() + 1);
        for (f, tag) in &poly {
            let mut g = Vec::with_capacity(f.len() + 1);
            for (a, b) in f.iter().zip(f.iter().cycle().skip(1)) {
                let (da, db) = (out(*a), out(*b));
                if da <= eps {
                    g.push(*a);
                }
                if (da <= eps) != (db <= eps) {
                    let x = *a + (*b - *a) * (da / (da - db));
                    g.push(x);
                    cut.push(x);
                }
            }
            if g.len() >= 3 {
                next.push((g, *tag));
            }
        }
        if cut.len() >= 3 {
            let mid = cut.iter().sum::<DVec3>() / cut.len() as f64;
            let (a, b) = p.n.any_orthonormal_pair();
            cut.sort_by(|x, y| ((*x - mid).dot(b)).atan2((*x - mid).dot(a)).total_cmp(&((*y - mid).dot(b)).atan2((*y - mid).dot(a))));
            cut.dedup_by(|x, y| (*x - *y).length() < eps * 10.0);
            if cut.len() >= 3 {
                next.push((cut, k));
            }
        }
        poly = next;
        if poly.is_empty() {
            return Vec::new();
        }
    }
    poly
}
