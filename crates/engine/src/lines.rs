//! The pole lines' solid parts ([draft], the developer, 2026-12-18: lines interactive and with collision; ADR 0517): each strung
//! span's sagging wire in `PIECES` straight pieces and every pole's post and crossarm over its cell, as thin capsules bucketed by
//! `CELL` m cubes of space (each listed in every bucket within `MARGIN` of it), so a box (`hits`) or a cell (`crosses`) asks one
//! bucket and a ray (`ray`) one every 2 m. The server's
//! world and a client's each keep one (`World::lines`), from the same spans and blocks: their collision agrees.

use crate::blocks::BLOCKS;
use crate::power::{self, LINE_UP};
use crate::world::{Block, FxMap, World};
use glam::DVec3;

/// The straight pieces a span's sagging line is drawn and met in.
pub const PIECES: usize = 8;
/// A line's radius as a solid, m: a bare copper line, a little thick so a box meets it.
pub const WIRE_R: f64 = 0.04;
/// How near a ray passes a line to aim at it, m: wider than the line, which is a hair on screen.
pub const PICK_R: f64 = 0.2;
/// A pole's post (the models' 8 px of 32 a metre, to 4.5 m over its cell's floor) and crossarm (44 px long, 4.19 m up), m.
const POST_R: f64 = 0.125;
const POST_TOP: f64 = 4.0;
const ARM_UP: f64 = 3.69;
const ARM_HALF: f64 = 0.69;
const ARM_R: f64 = 0.07;
/// The buckets' edge, m.
const CELL: f64 = 4.0;
/// How far round itself a piece is listed in the buckets, m: whatever comes within this of a point is in that point's one bucket, so
/// a box (2.1 m from its feet at most), a cell (1.5 m round its middle) or a ray's points (2 m apart) asks one bucket a point.
const MARGIN: f64 = 2.5;
/// Points a piece is met at by cell, m apart.
const STEP: f64 = 0.2;

/// A capsule: from `a` to `b`, `r` thick, on body `body`; `span` the index of its span, None for a pole's post or arm.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub a: DVec3,
    pub b: DVec3,
    pub r: f64,
    pub body: u16,
    pub span: Option<u32>,
}

#[derive(Default, Debug, Clone)]
pub struct Lines {
    spans: Vec<(Block, Block)>,
    poles: FxMap<Block, ()>,
    pieces: Vec<Piece>,
    grid: FxMap<[i64; 3], Vec<u32>>,
}

/// Span `a`-`b`'s line ([draft]): crossarm to crossarm `LINE_UP` over its poles' cells, sagging a fortieth of its length at its
/// middle; `PIECES + 1` points along it.
pub fn curve(w: &World, a: Block, b: Block) -> [DVec3; PIECES + 1] {
    let (ua, ub) = (power::up_of(w, a), power::up_of(w, b));
    let (p, q) = (w.block_centre(a) + ua * LINE_UP, w.block_centre(b) + ub * LINE_UP);
    let (up, m) = ((ua + ub).normalize(), p.distance(q));
    std::array::from_fn(|k| {
        let t = k as f64 / PIECES as f64;
        p + (q - p) * t - up * (m / 40.0) * 4.0 * t * (1.0 - t)
    })
}

/// Whether span `a`-`b`'s line passes through no solid block ([draft]): met every `STEP` along it.
pub fn clear(w: &World, a: Block, b: Block) -> bool {
    let c = curve(w, a, b);
    c.windows(2).all(|s| along(s[0], s[1]).all(|p| !BLOCKS.solid(w.block(w.block_at(p)))))
}

/// Points along `a`-`b`, at most `STEP` apart, both ends included.
fn along(a: DVec3, b: DVec3) -> impl Iterator<Item = DVec3> {
    let n = ((b - a).length() / STEP).ceil().max(1.0) as usize;
    (0..=n).map(move |k| a + (b - a) * (k as f64 / n as f64))
}

/// Pole `b`'s post and crossarm (the crossarm along the grid's j, as its model's x).
fn pole_pieces(w: &World, b: Block) -> [Piece; 2] {
    let (c, u) = (w.block_centre(b), power::up_of(w, b));
    let body = &w.bodies[b.body as usize];
    let (i, j) = (b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5);
    let sj = (body.dir(b.face as usize, i, j + 0.5) - body.dir(b.face as usize, i, j - 0.5)).reject_from(u).normalize_or(u.any_orthonormal_vector());
    let arm = c + u * ARM_UP;
    [
        // (from a hair over its cell's top: the cell itself is the block's)
        Piece { a: c + u * 0.55, b: c + u * POST_TOP, r: POST_R, body: b.body, span: None },
        Piece { a: arm - sj * ARM_HALF, b: arm + sj * ARM_HALF, r: ARM_R, body: b.body, span: None },
    ]
}

fn key(p: DVec3) -> [i64; 3] {
    (p / CELL).floor().as_i64vec3().to_array()
}

/// Every bucket's key the box `lo`..`hi` touches.
fn keys(lo: DVec3, hi: DVec3) -> impl Iterator<Item = [i64; 3]> {
    let (l, h) = (key(lo), key(hi));
    (l[0]..=h[0]).flat_map(move |x| (l[1]..=h[1]).flat_map(move |y| (l[2]..=h[2]).map(move |z| [x, y, z])))
}

/// The closest points of segments `p1`-`q1` and `p2`-`q2`: their parameters and the distance between them (Ericson,
/// Real-Time Collision Detection 5.1.9).
fn closest(p1: DVec3, q1: DVec3, p2: DVec3, q2: DVec3) -> (f64, f64, f64) {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (d1.length_squared(), d2.length_squared(), d2.dot(r));
    let (s, t) = if a < 1e-12 && e < 1e-12 {
        (0.0, 0.0)
    } else if a < 1e-12 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = d1.dot(r);
        if e < 1e-12 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = d1.dot(d2);
            let den = a * e - b * b;
            let mut s = if den > 1e-12 { ((b * f - c * e) / den).clamp(0.0, 1.0) } else { 0.0 };
            let mut t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
            (s, t)
        }
    };
    (s, t, (p1 + d1 * s).distance(p2 + d2 * t))
}

impl Lines {
    /// The index of `spans` and `poles`.
    fn build(w: &World, spans: Vec<(Block, Block)>, poles: FxMap<Block, ()>) -> Lines {
        let mut l = Lines { spans, poles, pieces: Vec::new(), grid: FxMap::default() };
        for (k, &(a, b)) in l.spans.clone().iter().enumerate() {
            let c = curve(w, a, b);
            for s in c.windows(2) {
                l.push(Piece { a: s[0], b: s[1], r: WIRE_R, body: a.body, span: Some(k as u32) });
            }
        }
        for b in l.poles.keys().copied().collect::<Vec<_>>() {
            pole_pieces(w, b).into_iter().for_each(|p| l.push(p));
        }
        l
    }

    fn push(&mut self, p: Piece) {
        let n = self.pieces.len() as u32;
        self.pieces.push(p);
        for k in keys(p.a.min(p.b) - p.r - MARGIN, p.a.max(p.b) + p.r + MARGIN) {
            self.grid.entry(k).or_default().push(n);
        }
    }

    /// The pieces within `MARGIN` of `p` (and some further).
    fn near(&self, p: DVec3) -> impl Iterator<Item = &Piece> {
        self.grid.get(&key(p)).into_iter().flatten().map(|&n| &self.pieces[n as usize])
    }

    /// The spans strung, as the server sent them.
    pub fn spans(&self) -> &[(Block, Block)] {
        &self.spans
    }

    /// Whether an upright cylinder `half` m round and `height` tall with its feet at `pos` (a player's box, an animal's)
    /// meets a line, a post or a crossarm.
    pub fn hits(&self, w: &World, pos: DVec3, half: f64, height: f64) -> bool {
        if self.pieces.is_empty() {
            return false;
        }
        debug_assert!(height + half <= MARGIN);
        let mut up = None;
        self.near(pos).any(|p| {
            let u = *up.get_or_insert_with(|| (pos - w.bodies[p.body as usize].centre).normalize_or(DVec3::Y));
            // the piece within the box's height (and its own thickness over and under it), then the least of its
            // distance off the box's upright axis there
            let (za, zb) = ((p.a - pos).dot(u), (p.b - pos).dot(u));
            let (lo, hi) = (-p.r, height + p.r);
            let (t0, t1) = if (zb - za).abs() < 1e-9 {
                if za < lo || za > hi {
                    return false;
                }
                (0.0, 1.0)
            } else {
                let (s0, s1) = ((lo - za) / (zb - za), (hi - za) / (zb - za));
                (s0.min(s1).max(0.0), s0.max(s1).min(1.0))
            };
            if t0 > t1 {
                return false;
            }
            let flat = |v: DVec3| v - u * v.dot(u);
            let (w0, dw) = (flat(p.a - pos), flat(p.b - p.a));
            let t = if dw.length_squared() < 1e-12 { t0 } else { (-w0.dot(dw) / dw.length_squared()).clamp(t0, t1) };
            (w0 + dw * t).length() < half + p.r
        })
    }

    /// Whether a line, a post or a crossarm passes through cell `b` ([draft]): no solid block is placed there.
    pub fn crosses(&self, w: &World, b: Block) -> bool {
        if self.pieces.is_empty() {
            return false;
        }
        let c = w.block_centre(b);
        self.near(c).filter(|p| p.body == b.body).any(|p| along(p.a, p.b).any(|q| w.block_at(q) == b))
    }

    /// The span the ray from `eye` along unit `dir` passes nearest along within `reach` and `PICK_R` of its line, and
    /// how far along the ray.
    pub fn ray(&self, eye: DVec3, dir: DVec3, reach: f64) -> Option<((Block, Block), f64)> {
        if self.pieces.is_empty() {
            return None;
        }
        let end = eye + dir * reach;
        let mut best: Option<(u32, f64)> = None;
        // (points 2 m apart: every point of the ray within 1 m of one, a line within PICK_R of it within MARGIN; one met twice is
        // only met twice)
        let n = (reach / 2.0).ceil() as usize;
        for p in (0..=n).flat_map(|k| self.near(eye + dir * (reach * k as f64 / n.max(1) as f64))) {
            let Some(k) = p.span else { continue };
            let (s, _, d) = closest(eye, end, p.a, p.b);
            if d < PICK_R.max(p.r) && best.is_none_or(|(_, t)| s * reach < t) {
                best = Some((k, s * reach));
            }
        }
        best.map(|(k, t)| (self.spans[k as usize], t))
    }
}

impl World {
    /// The pole lines strung now ([draft]): the server's after every change, a client's as `ToClient::Spans` told it.
    pub fn set_spans(&mut self, spans: Vec<(Block, Block)>) {
        let poles = std::mem::take(&mut self.lines.poles);
        self.lines = Lines::build(self, spans, poles);
    }

    /// Cell `b` held a pole (`was`) and holds one now (`is`): its post and crossarm added or taken away.
    pub(crate) fn note_pole(&mut self, b: Block, was: bool, is: bool) {
        if is && !was {
            self.lines.poles.insert(b, ());
            pole_pieces(self, b).into_iter().for_each(|p| self.lines.push(p));
        } else if was && !is {
            let (spans, mut poles) = (std::mem::take(&mut self.lines.spans), std::mem::take(&mut self.lines.poles));
            poles.remove(&b);
            self.lines = Lines::build(self, spans, poles);
        }
    }

    /// Every pole's post found again from the models (`refresh_defs`).
    pub(crate) fn refresh_poles(&mut self) {
        let poles = self.models.iter().filter(|(_, m)| power::is_pole(**m)).map(|(b, _)| (*b, ())).collect();
        let spans = std::mem::take(&mut self.lines.spans);
        self.lines = Lines::build(self, spans, poles);
    }
}

/// Whether block `m` is a pole, cheaply for one with no model.
pub(crate) fn pole(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.model.is_some()) && power::is_pole(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two segments crossing at right angles a metre apart meet at their middles, 1 m apart.
    #[test]
    fn closest_points_of_two_segments() {
        let (s, t, d) = closest(DVec3::new(-1.0, 0.0, 0.0), DVec3::new(1.0, 0.0, 0.0), DVec3::new(0.0, -1.0, 1.0), DVec3::new(0.0, 1.0, 1.0));
        assert!((s - 0.5).abs() < 1e-9 && (t - 0.5).abs() < 1e-9 && (d - 1.0).abs() < 1e-9, "{s} {t} {d}");
    }
}
