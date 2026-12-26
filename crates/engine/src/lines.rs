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

/// A capsule: from `a` to `b`, `r` thick, on body `body`; `span` its span's two poles, None for a pole's post or arm.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub a: DVec3,
    pub b: DVec3,
    pub r: f64,
    pub body: u16,
    pub span: Option<(Block, Block)>,
}

/// What a piece is part of: a span or a pole, added and taken away whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Owner {
    Span(Block, Block),
    Pole(Block),
}

/// The index ([draft]): each owner's pieces, the pieces by id (a taken one's id used again), and each bucket's ids. A change
/// adds or takes away only its own pieces (the review, 2026-12-18: built again whole, one change at 2,000 poles cost 29 ms).
#[derive(Default, Debug, Clone)]
pub struct Lines {
    owners: FxMap<Owner, Vec<u32>>,
    pieces: Vec<Option<Piece>>,
    free: Vec<u32>,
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
pub fn pole_pieces(w: &World, b: Block) -> [Piece; 2] {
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

/// Span `a`-`b`'s pieces ([draft]).
pub fn span_pieces(w: &World, a: Block, b: Block) -> Vec<Piece> {
    curve(w, a, b).windows(2).map(|s| Piece { a: s[0], b: s[1], r: WIRE_R, body: a.body, span: Some((a, b)) }).collect()
}

/// How far a box `half` m round and `height` tall with its feet at `pos`, upright on `u`, stands off piece `p`, m: its distance
/// off the box's axis less the two thicknesses where the piece is within the box's height; infinite where it is not.
fn gap(p: &Piece, pos: DVec3, u: DVec3, half: f64, height: f64) -> f64 {
    let (za, zb) = ((p.a - pos).dot(u), (p.b - pos).dot(u));
    let (lo, hi) = (-p.r, height + p.r);
    let (t0, t1) = if (zb - za).abs() < 1e-9 {
        if za < lo || za > hi {
            return f64::INFINITY;
        }
        (0.0, 1.0)
    } else {
        let (s0, s1) = ((lo - za) / (zb - za), (hi - za) / (zb - za));
        (s0.min(s1).max(0.0), s0.max(s1).min(1.0))
    };
    if t0 > t1 {
        return f64::INFINITY;
    }
    let flat = |v: DVec3| v - u * v.dot(u);
    let (w0, dw) = (flat(p.a - pos), flat(p.b - p.a));
    let t = if dw.length_squared() < 1e-12 { t0 } else { (-w0.dot(dw) / dw.length_squared()).clamp(t0, t1) };
    (w0 + dw * t).length() - half - p.r
}

/// Whether a box (as `gap`'s) at `pos` meets any of `pieces` ([draft]): such a pole or span is refused.
pub fn meets(w: &World, pieces: &[Piece], pos: DVec3, half: f64, height: f64) -> bool {
    pieces.iter().any(|p| gap(p, pos, (pos - w.bodies[p.body as usize].centre).normalize_or(DVec3::Y), half, height) < 0.0)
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
    /// The two poles of every line strung.
    pub fn spans(&self) -> impl Iterator<Item = (Block, Block)> + '_ {
        self.owners.keys().filter_map(|o| if let Owner::Span(a, b) = o { Some((*a, *b)) } else { None })
    }

    /// Adds `owner`'s pieces.
    fn add(&mut self, owner: Owner, pieces: impl IntoIterator<Item = Piece>) {
        let mut ids = Vec::new();
        for p in pieces {
            let n = match self.free.pop() {
                Some(n) => {
                    self.pieces[n as usize] = Some(p);
                    n
                }
                None => {
                    self.pieces.push(Some(p));
                    self.pieces.len() as u32 - 1
                }
            };
            for k in keys(p.a.min(p.b) - p.r - MARGIN, p.a.max(p.b) + p.r + MARGIN) {
                self.grid.entry(k).or_default().push(n);
            }
            ids.push(n);
        }
        self.owners.insert(owner, ids);
    }

    /// Takes `owner`'s pieces away.
    fn remove(&mut self, owner: Owner) {
        for n in self.owners.remove(&owner).unwrap_or_default() {
            let Some(p) = self.pieces[n as usize].take() else { continue };
            for k in keys(p.a.min(p.b) - p.r - MARGIN, p.a.max(p.b) + p.r + MARGIN) {
                if let Some(v) = self.grid.get_mut(&k) {
                    v.retain(|&x| x != n);
                    if v.is_empty() {
                        self.grid.remove(&k);
                    }
                }
            }
            self.free.push(n);
        }
    }

    fn is_empty(&self) -> bool {
        self.owners.is_empty()
    }

    /// The pieces within `MARGIN` of `p` (and some further).
    fn near(&self, p: DVec3) -> impl Iterator<Item = &Piece> {
        self.grid.get(&key(p)).into_iter().flatten().filter_map(|&n| self.pieces[n as usize].as_ref())
    }

    /// How far the nearest line, post or crossarm stands off an upright box `half` m round and `height` tall with its feet at
    /// `pos` (a player's, an animal's), m (`gap`); below 0 it meets one.
    pub fn clearance(&self, w: &World, pos: DVec3, half: f64, height: f64) -> f64 {
        if self.is_empty() {
            return f64::INFINITY;
        }
        debug_assert!(height + half <= MARGIN);
        let mut up = None;
        self.near(pos)
            .map(|p| gap(p, pos, *up.get_or_insert_with(|| (pos - w.bodies[p.body as usize].centre).normalize_or(DVec3::Y)), half, height))
            .fold(f64::INFINITY, f64::min)
    }

    /// Whether such a box meets a line, a post or a crossarm.
    pub fn hits(&self, w: &World, pos: DVec3, half: f64, height: f64) -> bool {
        self.clearance(w, pos, half, height) < 0.0
    }

    /// Whether a line, a post or a crossarm passes through cell `b` ([draft]): no solid block is placed there.
    pub fn crosses(&self, w: &World, b: Block) -> bool {
        if self.is_empty() {
            return false;
        }
        let c = w.block_centre(b);
        // (only pieces that pass within 1.2 m of its middle, past any cell's half diagonal, are walked)
        self.near(c).filter(|p| p.body == b.body && closest(p.a, p.b, c, c).2 < 1.2 + p.r).any(|p| along(p.a, p.b).any(|q| w.block_at(q) == b))
    }

    /// The span the ray from `eye` along unit `dir` passes nearest along within `reach` and `PICK_R` of its line, and
    /// how far along the ray.
    pub fn ray(&self, eye: DVec3, dir: DVec3, reach: f64) -> Option<((Block, Block), f64)> {
        if self.is_empty() {
            return None;
        }
        let end = eye + dir * reach;
        let mut best: Option<((Block, Block), f64)> = None;
        // (points 2 m apart: every point of the ray within 1 m of one, a line within PICK_R of it within MARGIN; one met twice is
        // only met twice)
        let n = (reach / 2.0).ceil() as usize;
        for p in (0..=n).flat_map(|k| self.near(eye + dir * (reach * k as f64 / n.max(1) as f64))) {
            let Some(span) = p.span else { continue };
            let (s, _, d) = closest(eye, end, p.a, p.b);
            if d < PICK_R.max(p.r) && best.is_none_or(|(_, t)| s * reach < t) {
                best = Some((span, s * reach));
            }
        }
        best
    }
}

impl World {
    /// The pole lines strung now ([draft]): the server's after every change, a client's as `ToClient::Spans` told it. Only the
    /// spans gone and the spans new are changed.
    pub fn set_spans(&mut self, spans: Vec<(Block, Block)>) {
        let now: std::collections::HashSet<(Block, Block), std::hash::BuildHasherDefault<crate::world::Fx>> = spans.iter().copied().collect();
        let gone: Vec<Owner> = self.lines.owners.keys().filter(|o| matches!(o, Owner::Span(a, b) if !now.contains(&(*a, *b)))).copied().collect();
        gone.into_iter().for_each(|o| self.lines.remove(o));
        for (a, b) in now {
            if !self.lines.owners.contains_key(&Owner::Span(a, b)) {
                let pieces = span_pieces(self, a, b);
                self.lines.add(Owner::Span(a, b), pieces);
            }
        }
    }

    /// Cell `b` held a pole (`was`) and holds one now (`is`): its post and crossarm added or taken away.
    pub(crate) fn note_pole(&mut self, b: Block, was: bool, is: bool) {
        if is && !was {
            let pieces = pole_pieces(self, b);
            self.lines.add(Owner::Pole(b), pieces);
        } else if was && !is {
            self.lines.remove(Owner::Pole(b));
        }
    }

    /// Every pole's post found again from the models (`refresh_defs`).
    pub(crate) fn refresh_poles(&mut self) {
        let old: Vec<Owner> = self.lines.owners.keys().filter(|o| matches!(o, Owner::Pole(_))).copied().collect();
        old.into_iter().for_each(|o| self.lines.remove(o));
        let poles: Vec<Block> = self.models.iter().filter(|(_, m)| power::is_pole(**m)).map(|(b, _)| *b).collect();
        for b in poles {
            let pieces = pole_pieces(self, b);
            self.lines.add(Owner::Pole(b), pieces);
        }
    }
}

/// Whether block `m` is a pole, cheaply for one with no model.
pub fn pole(m: u16) -> bool {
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

#[cfg(test)]
mod cost {
    use super::*;

    /// What one change to the lines costs with 2,025 poles and 1,980 spans strung ([draft], the review of 2026-12-18: the index
    /// was built again whole for each): a pole dug, a pole placed, a span taken down. `cargo test -p engine --profile play
    /// lines_change_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn lines_change_cost() {
        let mut w = World::with_grid(256, 32, 1337, None, None, 0.0, 0);
        let b0 = &w.bodies[0];
        let top = w.block_at(b0.spawn * (b0.height(b0.spawn) + 20.0));
        let at = |i: i32, j: i32| Block { pos: top.pos + glam::IVec3::new(i * 4 - 90, j * 4 - 90, 0), ..top };
        let pole = BLOCKS.id("wooden power pole");
        for (i, j) in (0..45).flat_map(|i| (0..45).map(move |j| (i, j))) {
            w.set_block(at(i, j), pole);
        }
        let spans: Vec<(Block, Block)> = (0..44).flat_map(|i| (0..45).map(move |j| (at(i, j), at(i + 1, j)))).collect();
        w.set_spans(spans.clone());
        let ms = |f: &mut dyn FnMut()| {
            let t = std::time::Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1e3
        };
        let dig = ms(&mut || w.set_block(at(44, 44), crate::blocks::AIR));
        let place = ms(&mut || w.set_block(at(44, 44), pole));
        let fewer = spans[1..].to_vec();
        let down = ms(&mut || w.set_spans(fewer.clone()));
        eprintln!("one change at 2,025 poles and 1,980 spans: a pole dug {dig:.3} ms, placed {place:.3} ms, a span taken down {down:.3} ms");
    }
}
