//! Player movement (ADR 0007, 0024): every body's gravity, the body's own orientation, snappy walking, a jump (a ledge one block high needs it, ADR 0033), and box collision
//! against the blocks. The server runs it per tick from each player's `Input`; the client runs the same code
//! per frame for its own player, takes the same numbered steps, and replays from the server's state (ADR 0019).
//!
//! Collision is in grid space: the player's box is `WIDTH` x `WIDTH` x `HEIGHT` in nominal blocks, aligned with
//! the columns and layers of the face under the feet, and it overlaps a cell or it does not. The answer depends
//! on the position alone (not the look, not the way there), so a position the physics accepts stays free.
use crate::same::{self, Same};
use crate::blocks::BLOCKS;
use crate::world::{Block, World, BLOCK};
use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};

pub const WIDTH: f64 = 0.6;
pub const HEIGHT: f64 = 1.8;
pub const EYE: f64 = 1.6;
pub const WALK: f64 = 4.3;
/// Sprint (ADR 0118): the forward share of a walk this many times as fast.
pub const SPRINT: f64 = 1.5;
/// [draft] How many times quicker the walk is on asphalt, a road's firm, even top (taste default).
pub const ROAD: f64 = 1.3;
static ASPHALT: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| crate::blocks::BLOCKS.id("asphalt"));
/// A jump's push, m/s, same on every body: 1.25 m high at G stepped at DT (ADR 0037); higher where gravity is weaker.
pub const JUMP: f64 = 6.84;
/// Crouch (ADR 0307): the down key walking on land; the walk's share and how much lower the eye.
pub const CROUCH: f64 = 0.3;
pub const CROUCH_EYE: f64 = 0.3;
/// A ladder's climb, up and down, m/s (ADR 0307).
pub const LADDER: f64 = 2.0;
pub const G: f64 = crate::interior::G;
/// Swimming (ADR 0020): rising speed with jump held, m/s; a body floats with this share of it under water.
pub const SWIM: f64 = 2.0;
const FLOAT: f64 = 0.8;
/// Swimming (ADR 0118, ADR 0459): eyes under, the body rises this fast, m/s; walking strokes along the look at
/// SWIM_SLOW, a sprint at SWIM_FAST once over STROKE_SUB of the body is in; eases at WATER_EASE.
pub const RISE: f64 = 0.6;
pub const SWIM_SLOW: f64 = WALK * 0.5;
pub const SWIM_FAST: f64 = 4.0;
const STROKE_SUB: f64 = 0.6;
const WATER_EASE: f64 = 4.0;
/// Under means the head this far under the surface, m: a body that dips under while floating comes up again.
const UNDER: f64 = 0.2;
/// Climbing out of the water onto a bank (ADR 0118), m/s: the push that lifts the feet a block and a half.
const CLIMB: f64 = 8.5; // 6.0 at the Earth's pull: the same 1.8 m of lift at Terra's twice (ADR 0132)
/// The fixed step. The server and every client take the same steps, so the same input gives the same path
/// at any frame rate or tick rate; each side carries the time that did not fill a step over to the next.
pub const DT: f64 = 1.0 / 60.0;
const SUBSTEP: f64 = 0.25;
/// Creative flight (ADR 0023): the fastest a flying player may ask for, m/s.
pub const FLY_MAX: f64 = 10_000.0;
const CONTACT: f64 = 0.001;
/// How far a walk lifts over a snag in the floor, metres: far under a block, so a ledge needs a jump.
const SKIM: f64 = 0.02;
/// How far a walk steps up onto what stops it, metres (ADR 0420): half a block and a hair, a slab's or a stair's step.
const STEP: f64 = 0.5 * BLOCK + SKIM;
/// The body's own orientation (ADR 0024): gravity turns its up towards the pull this fast, rad/s, at full G;
/// with the square of the pull less higher up, so deep space leaves it as it is.
pub const RIGHT: f64 = 3.0;
/// Standing, or flying within NEAR of a body's surface, it is held upright this fast (rad/s): at once while
/// walking, and a smooth turn of a few tenths of a second when it comes in tilted.
pub const HOLD: f64 = 8.0;
pub const NEAR: f64 = 1500.0;
/// Out of a hold the mouse's pitch turns the body itself and Q/E roll it, where the pull is under FREE_G or
/// has not righted the body to within FREE_TILT yet; otherwise it tilts the head over the body's horizon.
pub const FREE_G: f64 = G / 9.81;
pub const FREE_TILT: f64 = 0.1;

/// Wanted this tick: `mv` forward and right (-1..1), `pitch` the head's look. the body's orientation is the player's
/// own (`Player::fwd`, `Player::up`): `turn` turns about the up (radians, left); `tilt` and `roll` (sent where `free`
/// says). Non-zero `fwd` sets the frame (scripts); clients use `turn` only.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Input {
    pub mv: [f32; 2],
    pub jump: bool,
    pub fwd: [f32; 3],
    pub pitch: f32,
    #[serde(default)]
    pub turn: f32,
    #[serde(default)]
    pub tilt: f32,
    #[serde(default)]
    pub roll: f32,
    /// A steam jetpack worn with steam in it (ADR 0402). Not on the wire: the server and the client each say it of their own
    /// slots (`items::jets`) before a step.
    #[serde(skip)]
    pub jet: bool,
    /// The area of the wings worn, m2 (`items::wings`, `soar`); 0: none. Not on the wire, as `jet`.
    #[serde(skip)]
    pub wings: f32,
    /// The block a grapple gun's hook holds (ADR 0402). Not on the wire either: it rides `ToServer::Hook`.
    #[serde(skip)]
    pub hook: Option<crate::world::Block>,
    /// The share the walk is faster by (`boosts::Boosts::haste`). Not on the wire, as `jet`.
    #[serde(skip)]
    pub haste: f32,
    /// Creative flight (ADR 0023): the speed in m/s, 0 walking. No gravity; jump rises, `down` sinks, and
    /// the box still collides. The server takes it from creative players only.
    #[serde(default)]
    pub fly: f32,
    #[serde(default)]
    pub down: bool,
    /// The world time the client stepped at (0: none). Where a player goes out of a body's frame depends on the bodies,
    /// so the server steps at the same time (`step_at`).
    #[serde(default)]
    pub t: f64,
    /// Sprint held (ADR 0118): walking, the forward share of the move is `SPRINT` times as fast. Not in this
    /// struct's bytes, so recordings from before read: it rides `ToServer::Sprints` and `ToServer::Sprint`.
    #[serde(skip)]
    pub sprint: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Player {
    /// The feet: bottom centre of the box.
    pub pos: DVec3,
    pub vel: DVec3,
    /// The body's look, square to its up, carried along as the player moves (no seam has a frame).
    pub fwd: DVec3,
    pub on_ground: bool,
    /// The body's own up (ADR 0024), which gravity turns towards its pull; zero until the first step stands
    /// the player upright.
    #[serde(default)]
    pub up: DVec3,
    /// What is left of a blow's push (`knock`), m/s: added to the walk and gone at KNOCK_EASE a second. Not among the
    /// struct's bytes, so herd files and recordings from before read: it rides `ToClient::You`.
    #[serde(skip)]
    pub push: DVec3,
    /// The ship it floats beside over the air (`afloat`): the server says which, on `ToClient::You` as the push.
    #[serde(skip)]
    pub beside: Option<u32>,
}

impl Player {
    pub fn at(pos: DVec3, fwd: DVec3) -> Player {
        Player { pos, vel: DVec3::ZERO, fwd, on_ground: false, up: DVec3::ZERO, push: DVec3::ZERO, beside: None }
    }
    /// The body's up, or `gravity_up` before the first step has set it.
    pub fn body_up(&self, gravity_up: DVec3) -> DVec3 {
        if self.up.length_squared() > 0.5 { self.up } else { gravity_up }
    }
}

/// The knock of a blow from `from`: `p` thrown off it along the ground at `by` m/s and half as fast up
/// (bugs/2026-12-12_09-26-31). Only for a hit by someone: a fall, hunger or the weather throws nobody.
pub fn knock(world: &World, p: &mut Player, from: DVec3, by: f64) {
    let up = up(world, p.pos);
    let away = tangent(p.pos - from, up, -p.fwd);
    p.push = away * by;
    p.vel = up * p.vel.dot(up).max(by * 0.4) + p.push;
    p.on_ground = false;
}
/// How fast a blow's push fades, a share a second: thrown at 7 m/s one goes about 1.4 m.
const KNOCK_EASE: f64 = 5.0;
/// Pushed at this or faster, m/s, the walk does nothing: a runner is stopped, not only slowed.
const KNOCK_STUN: f64 = 4.0;

/// Up at a point and the pull's strength (m/s^2): against all the bodies' gravity added up (ADR 0024).
pub fn pull(world: &World, p: DVec3) -> (DVec3, f64) {
    // aboard a ship its floor is down, and boots hold to it as at home ([draft]; shortcut: not derived, so nobody floats about a cabin)
    if !world.rigid.decks.is_empty() {
        if let Some(b) = world.rigid.deck(p) {
            return (b.rot * DVec3::Z, G);
        }
    }
    // (so do they to a shipyard's frame)
    if let Some(up) = world.frames.holds(p) {
        return (up, G);
    }
    let g = world.gravity(p);
    let s = g.length();
    (if s > 1e-12 { -g / s } else { world.up_at(p) }, s)
}

/// Local up at a point, whatever ship it is in.
pub fn up_outside(world: &World, p: DVec3) -> DVec3 {
    world.gravity(p).try_normalize().map_or_else(|| world.up_at(p), |g| -g)
}

/// Local up at a point: against the pull.
pub fn up(world: &World, p: DVec3) -> DVec3 {
    pull(world, p).0
}

/// Gravity holds the body upright at once: standing, or near a body flying, or with pull `s` under FREE_G (a weak
/// moon's fall is free; bug 2026-11-21_18-02-54). Under a stronger pull it rights at RIGHT, as before.
fn held(world: &World, p: &Player, flying: bool, s: f64) -> bool {
    p.on_ground || (flying || s < FREE_G) && world.altitude(p.pos) < NEAR
}

/// Whether the mouse's pitch turns the body itself and Q/E roll it (`Input::tilt`, `Input::roll`): out of a
/// hold where the pull is weak, or has not righted the body yet. Else the pitch is the head's.
pub fn free(world: &World, p: &Player, flying: bool) -> bool {
    let (gu, s) = pull(world, p.pos);
    !held(world, p, flying, s) && (s < FREE_G || same::angle(p.body_up(gu), gu) > FREE_TILT)
}

/// `v` turned about `axis` by `a` radians.
fn turned(axis: DVec3, a: f64, v: DVec3) -> DVec3 {
    same::turn(axis, a) * v
}

/// `v` without its component along `up`, unit length; `fallback` when nothing is left.
pub fn tangent(v: DVec3, up: DVec3, fallback: DVec3) -> DVec3 {
    let t = v - up * v.dot(up);
    if t.length_squared() < 1e-12 {
        let f = fallback - up * fallback.dot(up);
        return f.normalize_or(up.any_orthonormal_vector());
    }
    t.normalize()
}

/// The cells the player's box overlaps with its feet at `pos`. Cells past the face's edge are found through
/// space (the cell centre on the extended face, then the block there), which also holds across a cube corner.
pub fn cells(world: &World, pos: DVec3) -> impl Iterator<Item = Block> + '_ {
    let (bi, face, g) = world.grid_at(pos);
    let b = &world.bodies[bi];
    let ht = HEIGHT / BLOCK;
    let (hi, hj) = half_widths(b, g);
    // a cell [k, k + 1) overlaps the open interval (lo, hi) when k < hi and k + 1 > lo
    let span = |lo: f64, hi: f64| (lo.floor() as i32)..(hi.ceil() as i32);
    let (is, js, ls) = (span(g.x - hi, g.x + hi), span(g.y - hj, g.y + hj), span(g.z, g.z + ht));
    // Deep in a body, columns are thinner than the box: past 256 cells it is met point by point in metres, so no place
    // stalls (bugs/2026-12-03_17-28-50: 1.1 m from Terra's centre, 56,402,685 cells in one `blocked`). shortcut: walls
    // under 0.2 m between points are missed.
    // (`max(1)`: a hair from the centre the box spans every column and no layer)
    let mut over: Vec<Block> = Vec::new();
    let (is, js) = if is.len().saturating_mul(js.len()).saturating_mul(ls.len().max(1)) > 256 {
        let u = (pos - b.centre).normalize_or(DVec3::Y);
        let a = u.any_orthonormal_vector();
        let c = u.cross(a);
        let at = |k: usize, n: usize, lo: f64, hi: f64| lo + (hi - lo) * (0.001 + 0.998 * k as f64 / (n - 1) as f64);
        for x in 0..5 {
            for y in 0..5 {
                let side = a * at(x, 5, -WIDTH * 0.5, WIDTH * 0.5) + c * at(y, 5, -WIDTH * 0.5, WIDTH * 0.5);
                for z in 0..11 {
                    let m = world.block_at(pos + side + u * at(z, 11, 0.0, HEIGHT));
                    if !over.contains(&m) {
                        over.push(m);
                    }
                }
            }
        }
        (0..0, 0..0)
    } else {
        (is, js)
    };
    // On the warped grid, columns over a seam are not this face's lattice carried on: the box past the edge is met
    // point by point every 0.2 m, finer than any column.
    let warped = b.warp != 0.0;
    if warped && (is.start < 0 || js.start < 0 || is.end > b.n || js.end > b.n) {
        let (d0, r0) = (b.dir(face, g.x, g.y), b.layer_r(g.z));
        let along = |di: f64, dj: f64| (b.dir(face, g.x + di, g.y + dj) - b.dir(face, g.x - di, g.y - dj)).normalize();
        let (ti, tj) = (along(0.5, 0.0), along(0.0, 0.5));
        const AT: [f64; 4] = [-0.999, -1.0 / 3.0, 1.0 / 3.0, 0.999];
        // (a column's layers one after another, as `blocked` reads the ground once a column)
        for a in AT {
            for c in AT {
                let d = (d0 + (ti * a + tj * c) * (WIDTH * 0.5 / r0)).normalize();
                for l in ls.clone() {
                    let m = world.block_at(b.centre + d * b.layer_r(l as f64 + 0.5));
                    if m.face as usize != face && !over.contains(&m) {
                        over.push(m);
                    }
                }
            }
        }
    }
    is.flat_map(move |i| {
        let ls = ls.clone();
        js.clone().flat_map(move |j| {
            ls.clone().filter_map(move |l| {
                if (0..b.n).contains(&i) && (0..b.n).contains(&j) {
                    Some(Block { body: bi as u16, face: face as u8, pos: glam::IVec3::new(i, j, l) })
                } else if warped {
                    None
                } else {
                    Some(world.block_at(b.centre + b.dir(face, i as f64 + 0.5, j as f64 + 0.5) * b.layer_r(l as f64 + 0.5)))
                }
            })
        })
    })
    .chain(over)
}

/// The player's box's half width in the columns at grid point `g` of a face: on the warped grid (ADR 0131) a
/// column can be a third of a metre.
fn half_widths(b: &crate::world::Body, g: DVec3) -> (f64, f64) {
    let hw = WIDTH * 0.5 / BLOCK;
    if b.warp == 0.0 {
        return (hw, hw);
    }
    let (wi, wj) = b.col_wide(g.x, g.y);
    let half = WIDTH * 0.5 / b.layer_r(g.z);
    (half / wi, half / wj)
}

/// Whether the box at `pos` overlaps piece `m`'s boxes in cell `b` (ADR 0420), as `cells` meets cells. No entry, or met
/// past a face's edge (shortcut: a seam piece is its whole cell): the whole cell.
fn cut_hits(world: &World, pos: DVec3, b: Block, m: u16) -> bool {
    let Some(boxes) = world.cuts.boxes(m) else { return BLOCKS.solid(m) };
    let (bi, face, g) = world.grid_at(pos);
    if bi != b.body as usize || face != b.face as usize {
        return true;
    }
    let (hi, hj) = half_widths(&world.bodies[bi], g);
    // the box in the cell's units, along the piece's axes: x the grid's j, y up, z its i
    let p = b.pos.as_dvec3();
    let lo = [g.y - hj - p.y, g.z - p.z, g.x - hi - p.x];
    let hi = [g.y + hj - p.y, g.z + HEIGHT / BLOCK - p.z, g.x + hi - p.x];
    let n = crate::cut::N as f64;
    boxes.iter().any(|(at, size)| (0..3).all(|a| (at[a] as f64) / n < hi[a] && (at[a] + size[a]) as f64 / n > lo[a]))
}

/// How high block `m` stands in its cell when it is a low one (`Def::low`).
fn low(m: u16) -> Option<f64> {
    BLOCKS.get(m).and_then(|d| d.low)
}

/// True when the player's box with its feet at `pos` overlaps a solid block.
pub fn blocked(world: &World, pos: DVec3) -> bool {
    // (the bodies last: most calls are settled by the ground, and a world without bodies pays one empty list)
    // (and the pole lines, their posts and crossarms, [draft]: a world with none pays one empty check)
    blocked_seen(world, pos, None)
}

/// `blocked`, with the cells whose ground is known in `seen` (`in_ground_seen`).
fn blocked_seen(world: &World, pos: DVec3, seen: Option<&mut Vec<(Block, bool)>>) -> bool {
    in_ground_seen(world, pos, seen) || world.lines.hits(world, pos, WIDTH * 0.5, HEIGHT) || in_a_body(world, pos)
}

/// Where a player at `pos` on body `b` is taken by the body's move (bugs/2026-11-26_14-51-04): `feet` and `look` in the
/// body's cells before, `b` after. None when not on or in it, or ground is in the way. Server and prediction agree.
pub fn carried(world: &World, b: &crate::rigid::Rigid, pos: DVec3, feet: DVec3, look: DVec3, fwd: DVec3) -> Option<(DVec3, DVec3)> {
    let to = b.to_world(feet);
    // aboard a ship in flight ([draft]) one goes along however fast it is, and in a jump too
    if b.aboard(feet) {
        return (!in_ground(world, to)).then(|| (to, tangent(b.rot * look, b.rot * DVec3::Z, fwd)));
    }
    // (a loose stack is no floor: walked through, `in_a_body`, it takes nobody along, bugs/2026-12-23_13-59-54)
    if b.loose.is_some() {
        return None;
    }
    let u = up(world, pos);
    if !box_in(b, pos - u * 0.05, u) {
        return None;
    }
    // (nor a pole line in the way, [draft]: carried into one it would hold the rider)
    (!in_ground(world, to) && !world.lines.hits(world, to, WIDTH * 0.5, HEIGHT)).then(|| (to, tangent(b.rot * look, up(world, to), fwd)))
}

/// Who floats beside a ship over the air goes with it this far from its hull, m, and comes to it this near.
pub const BESIDE: f64 = 150.0;
pub const COMES_BY: f64 = 30.0;
/// A body moved further than this in a tick, m, is told in another frame, not flown.
const REFRAMED: f64 = 1000.0;

/// Whether one with its feet at `p` floats free over the air: in or on no ship, yard, station or other large body.
pub fn afloat(world: &World, p: DVec3) -> bool {
    // (one box about it and a storey more: whoever jumps in the station is still in it)
    let in_it = |b: &crate::rigid::Rigid| b.loose.is_none() && b.cells.len() >= 64 && b.pos.distance(p) < b.dims.as_dvec3().length() + 4.0 && {
        let l = b.to_local(p);
        l.cmpgt(DVec3::splat(-1.0)).all() && l.cmplt(b.dims.as_dvec3() + DVec3::new(1.0, 1.0, 3.0)).all()
    };
    world.altitude(p) > crate::world::AIR_TOP_M && world.rigid.deck(p).is_none() && world.frames.holds(p).is_none() && !world.rigid.list.iter().filter(|b| !world.rigid.decks.contains(&b.id)).any(in_it)
}

/// How far `p` is from the hull of `b`, about, m.
pub fn off_hull(b: &crate::rigid::Rigid, p: DVec3) -> f64 {
    b.pos.distance(p) - b.dims.as_dvec3().length() * 0.5
}

/// Player `p`, floating beside ship `b`, taken along by its move since it stood at `was`; server and prediction agree. By its walk alone it would lose the
/// ship's speed and be left behind. (Shortcut: it goes along when the ship's engines push too.)
pub fn along(p: &mut Player, was: (DVec3, DQuat), b: &crate::rigid::Rigid) {
    let off = p.pos - was.0;
    // (its own turning swings nobody round it; another frame's axes turn all)
    if b.pos.distance(was.0) > REFRAMED {
        let q = b.rot * was.1.inverse();
        (p.pos, p.fwd, p.up) = (b.pos + q * off, q * p.fwd, q * p.up);
    } else {
        p.pos = b.pos + off;
    }
}

/// `blocked` by the ground (and a gas body's bed, deep under its clouds) alone, not by rigid bodies.
pub fn in_ground(world: &World, pos: DVec3) -> bool {
    in_ground_seen(world, pos, None)
}

/// `in_ground`, each cell's answer kept in `seen` for the next ask in the same world: a slide asks nearly the same cells
/// nine times.
fn in_ground_seen(world: &World, pos: DVec3, seen: Option<&mut Vec<(Block, bool)>>) -> bool {
    // a gas body has no blocks: what it is deep down (`World::gas_floor`) holds the box as a floor
    if world.bodies.iter().enumerate().any(|(i, g)| g.gas && (pos - g.centre).length_squared() < g.radius * g.radius && (pos - g.centre).length() < world.gas_floor(i)) {
        return true;
    }
    STEP_SEEN.with_borrow_mut(|k| match k.on {
        true => {
            // (a fast flight's hundreds of substeps would grow the lists each look walks: a walk's step meets some 20 cells)
            if k.cells.len() > SEEN_MOST {
                k.cells.clear();
                k.cols.clear();
            }
            ground_seen(world, pos, Some(&mut k.cells), Some(&mut k.cols))
        }
        false => match seen {
            Some(s) => ground_seen(world, pos, Some(s), None),
            None => ground_seen(world, pos, None, None),
        },
    })
}

/// `in_ground_seen`'s cells, each answer kept in `seen` (and each column's height in `cols`).
fn ground_seen(world: &World, pos: DVec3, mut seen: Option<&mut Vec<(Block, bool)>>, mut cols: Option<&mut Vec<((u16, u8, i32, i32), f64)>>) -> bool {
    // `cells` walks the layers of one column after another: one terrain lookup per column, not per cell
    let mut col: Option<((u16, u8, i32, i32), f64)> = None;
    cells(world, pos).any(|b| {
        if let Some(&(_, solid)) = seen.as_ref().and_then(|s| s.iter().find(|s| s.0 == b)) {
            return solid;
        }
        let mut keep = |solid| {
            if let Some(s) = seen.as_deref_mut() {
                s.push((b, solid));
            }
            solid
        };
        if let Some(m) = world.edit(b) {
            // (a cut piece's answer is the place's, not the cell's: never kept)
            if crate::cut::is(m) {
                return cut_hits(world, pos, b, m);
            }
            // (nor a low block's: its lower part alone, the whole of its footprint)
            if let Some(h) = low(m) {
                return world.grid_at(pos).2.z < b.pos.z as f64 + h / BLOCK;
            }
            return keep(BLOCKS.solid(m));
        }
        let key = (b.body, b.face, b.pos.x, b.pos.y);
        let h = match col {
            Some((k, h)) if k == key => h,
            _ => match cols.as_deref_mut() {
                Some(cs) => match cs.iter().find(|c| c.0 == key) {
                    Some(c) => c.1,
                    None => {
                        let h = world.column_height(b);
                        cs.push((key, h));
                        h
                    }
                },
                None => world.column_height(b),
            },
        };
        col = Some((key, h));
        keep(world.generated_solid_under(b, h))
    })
}

/// True when the box at `pos` overlaps a solid block of a rigid body (ADR 0226; bugs/2026-11-26_14-51-04). shortcut:
/// points 0.3 m apart across, 0.45 m up: a turned edge may poke between by a few cm.
pub fn in_a_body(world: &World, pos: DVec3) -> bool {
    // (a shipyard's frame is as solid as its floor, `yardframe`)
    world.in_frame(pos) || in_a_ship(world, pos)
}

/// `in_a_body` without the shipyards' frames.
fn in_a_ship(world: &World, pos: DVec3) -> bool {
    // (a loose stack, ADR 0341, is walked through and over: it is taken by walking to it, and never bars the way)
    let mut near = world.rigid.list.iter().filter(|b| b.loose.is_none() && b.shape.as_ref().is_some_and(|s| (b.pos - pos).length_squared() < (s.radius + HEIGHT + 1.0).powi_same(2))).peekable();
    if near.peek().is_none() {
        return false;
    }
    let up = up(world, pos);
    near.any(|b| box_in(b, pos, up))
}

/// Whether the box at `pos`, standing along `up`, overlaps a solid block of body `b` (`in_a_body`).
pub fn box_in(b: &crate::rigid::Rigid, pos: DVec3, up: DVec3) -> bool {
    box_meets(b, pos, up, |c| b.solid(c))
}

/// Whether the box at `pos`, standing along `up`, reaches a cell of body `b` that `on` picks. Its sides lie along the body's: turned about it as
/// the body turns, one who stands close to a ship's wall would have a corner in it half way through a trip, and be lifted out through the roof.
pub fn box_meets(b: &crate::rigid::Rigid, pos: DVec3, up: DVec3, on: impl Fn(glam::IVec3) -> bool) -> bool {
    let (x, y) = (b.rot * DVec3::X, b.rot * DVec3::Y);
    let along = if x.dot(up).abs() < 0.8 { x } else { y };
    let a = (along - up * along.dot(up)).normalize_or(up.any_orthonormal_vector());
    let (a, c, e) = (a * (WIDTH * 0.5 - 1e-3), up.cross(a) * (WIDTH * 0.5 - 1e-3), 1e-3);
    (0..5).any(|k| {
        let h = up * (e + (HEIGHT - 2.0 * e) * k as f64 / 4.0);
        (-1..=1).any(|i| (-1..=1).any(|j| on(b.to_local(pos + h + a * i as f64 + c * j as f64).floor().as_ivec3())))
    })
}

/// A player a rigid body moved into is lifted out along up, a quarter metre at a time, at most 4 m, to a place free of
/// ground too; deeper, or under rock, it stays.
fn out_of_bodies(world: &World, p: &mut Player) {
    if !in_a_body(world, p.pos) {
        return;
    }
    let up = up(world, p.pos);
    if let Some(k) = (1..=16).find(|&k| !blocked(world, p.pos + up * (0.25 * k as f64))) {
        // to the surface within 4 mm, not the quarter over it: a rider a body turned a hair into stays on it
        let (mut lo, mut hi) = (0.25 * (k - 1) as f64, 0.25 * k as f64);
        for _ in 0..6 {
            let mid = 0.5 * (lo + hi);
            if blocked(world, p.pos + up * mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        p.pos += up * hi;
        p.vel -= up * p.vel.dot(up).min(0.0);
    }
}

/// True when the player is inside a block: what the physics never lets happen by itself.
pub fn inside(world: &World, p: &Player) -> bool {
    blocked(world, p.pos)
}

/// True when block `b` holds part of the player's box: a solid block there would trap the player.
pub fn holds(world: &World, p: &Player, b: Block) -> bool {
    cells(world, p.pos).any(|c| c == b)
}

/// Moves `pos` by `d`, stopping at the first solid block; true when it hit something.
pub(crate) fn slide(world: &World, pos: &mut DVec3, d: DVec3) -> bool {
    if d.length_squared() == 0.0 {
        return false;
    }
    let mut seen = Vec::new();
    if !blocked_seen(world, *pos + d, Some(&mut seen)) {
        *pos += d;
        return false;
    }
    // a box already in a pole line, post or crossarm ([draft], the review of 2026-12-18: a pole placed or a line strung
    // through it, a ride into one) takes any move that leaves it no deeper in, the ground and bodies aside: no way in traps it
    let lines = |p: DVec3| world.lines.clearance(world, p, WIDTH * 0.5, HEIGHT);
    let now = lines(*pos);
    if now < 0.0 && !in_ground(world, *pos + d) && !in_a_body(world, *pos + d) && lines(*pos + d) >= now {
        *pos += d;
        return false;
    }
    // nor does a shipyard's frame, whose new parts may come where one floats: deep in one, every way is free of it
    if world.in_frame(*pos) && !in_ground(world, *pos + d) && !in_a_ship(world, *pos + d) && lines(*pos + d) >= now.min(0.0) {
        *pos += d;
        return false;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..8 {
        let mid = 0.5 * (lo + hi);
        if blocked_seen(world, *pos + d * mid, Some(&mut seen)) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    *pos += d * lo;
    true
}

/// The grid's two level lines at `pos`, laid level on `up` (`right` where one cannot be): a column's walls run along them.
fn grid_lines(world: &World, pos: DVec3, up: DVec3, right: DVec3) -> (DVec3, DVec3) {
    let (bi, face, g) = world.grid_at(pos);
    let b = &world.bodies[bi];
    let along = |di: f64, dj: f64| (b.dir(face, g.x + di, g.y + dj) - b.dir(face, g.x - di, g.y - dj)).reject_from(up).normalize_or(right);
    (along(0.5, 0.0), along(0.0, 0.5))
}

/// How far a fall goes off a wall it meets, for each metre fallen: a column's walls run to the body's centre and lean
/// in as the box falls past them (and the pull leans off the radius by a body's tide), far under a hundredth.
const LEAN: f64 = 0.01;

/// Where a box falling by `d` from `pos` lands off the walls beside it, when only a wall stops it (ADR 0502): the
/// same fall from a hair aside, along the grid's lines or between them. None when something under it does.
fn off_wall(world: &World, pos: DVec3, d: DVec3, up: DVec3) -> Option<DVec3> {
    // (a floor under the box's middle settles it at once: a standing player pays one look-up)
    if solid_at(world, pos + d - up * 0.05) {
        return None;
    }
    let (gi, gj) = grid_lines(world, pos, up, up.any_orthonormal_vector());
    let aside = d.length() * LEAN + CONTACT;
    [gi, -gi, gj, -gj, gi + gj, gi - gj, gj - gi, -gi - gj]
        .into_iter()
        .map(|s| s.normalize_or_zero() * aside)
        // only away from a wall: something the box meets a hair the other way at its own height (lifted off the
        // floor by CONTACT), so a box held on a floor's edge by a millimetre stays on it
        .filter(|&s| blocked(world, pos + up * CONTACT - s))
        .map(|s| pos + d + s)
        .find(|&q| !blocked(world, q))
}

/// Auto jump (the settings, ADR 0033): a walking player has a ledge one block high in the way, with room
/// on top of it. The client turns this into a jump; the server sees an ordinary jump.
pub fn ledge_ahead(world: &World, p: &Player) -> bool {
    p.on_ground && ledge(world, p, p.vel)
}

/// Under water (ADR 0118): the head UNDER below the surface; a body already sinking stays under a little
/// shallower, one rising leaves a little deeper, so a wobbling water level does not flick it between the two.
fn under(deep: f64, v_up: f64) -> bool {
    deep > HEIGHT + UNDER + 0.1 || deep > HEIGHT + UNDER - 0.1 && v_up <= 0.0
}

/// A bank to climb out on along `dir` (ADR 0118): solid just under the water's surface ahead, and room to stand
/// within 1.5 m over the surface.
fn bank(world: &World, p: &Player, dir: DVec3, up: DVec3, deep: f64) -> bool {
    let ahead = p.pos + dir * (WIDTH * 0.5 + 0.3);
    solid_at(world, ahead + up * (deep - 0.05)) && !blocked(world, ahead + up * (deep + 1.5))
}

fn solid_at(world: &World, x: DVec3) -> bool {
    BLOCKS.get(world.block(world.block_at(x))).is_some_and(|d| d.solid)
}

/// A ledge one block high in the way of moving along `dir`, with room on top of it.
fn ledge(world: &World, p: &Player, dir: DVec3) -> bool {
    let up = up(world, p.pos);
    let dir = dir.reject_from(up);
    if dir.length() < 0.5 {
        return false;
    }
    // across the body's width: a ledge's corner stops the box though the middle of the way is free
    let (dir, side) = (dir.normalize(), dir.cross(up).normalize() * (WIDTH * 0.5));
    let any = |h: f64, f: fn(&crate::blocks::Def) -> bool| {
        [-1.0, 0.0, 1.0].iter().any(|k| {
            let id = world.block(world.block_at(p.pos + dir * (WIDTH * 0.5 + 0.5) + side * *k + up * h));
            crate::blocks::BLOCKS.get(id).is_some_and(f)
        })
    };
    let solid = |h: f64| any(h, |d| d.solid);
    // (a fence is no ledge, ADR 0419: nothing hops onto one, an animal or the auto jump; a block beside it still is)
    any(0.5 * BLOCK, |d| d.solid && !d.fence && d.low.is_none()) && !solid(1.5 * BLOCK) && !solid(2.5 * BLOCK)
}

/// Whether a player at `pos` (moving `step` metres this step) is held by a body whose ground is not in yet (step
/// 6b, `World::loaded`): within its highest ground plus `HOLD_M`, or a step's travel.
pub fn held_by_a_body(world: &World, pos: DVec3, step: f64) -> bool {
    world.lazy.iter().enumerate().any(|(i, l)| l.as_ref().is_some_and(|l| !l.loaded) && {
        let b = &world.bodies[i];
        (pos - b.centre).length() < b.radius + crate::world::AMP + HOLD_M.max(2.0 * step)
    })
}
/// A player found inside the ground when a body's ground comes in (put there by a teleport while it was not in,
/// step 6b) is set on it, along its radius; its inward speed gone. Others are left as they are.
pub fn onto_ground(world: &World, p: &mut Player) {
    let b = world.frame_at(p.pos);
    if b >= world.bodies.len() || !inside(world, p) {
        return;
    }
    let n = (p.pos - world.bodies[b].centre).normalize_or(DVec3::Y);
    // up a quarter metre at a time, at most to the highest ground's height over the body (`AMP`) and a bit
    for _ in 0..((crate::world::AMP + world.bodies[b].radius) * 4.0) as usize {
        if !inside(world, p) {
            break;
        }
        p.pos += n * 0.25;
    }
    p.vel -= n * p.vel.dot(n).min(0.0);
}

/// Where a player leaving spectator mode at `pos` stands (ADR 0202): open ground of its column, the first solid cell
/// from the sky down, or water's surface. None over lava, a gas body, or out of every frame.
pub fn open_ground(world: &World, pos: DVec3) -> Option<DVec3> {
    // (in space: past a body radius over the ground, it is not over a column but out at the sky)
    let b = world.bodies.get(world.frame_at(pos)).filter(|b| !b.gas && (pos - b.centre).length() < 2.0 * b.radius)?;
    let d = (pos - b.centre).normalize_or(DVec3::Y);
    // from over the highest ground and what may be built on it, down a quarter metre at a time
    let mut r = b.radius + crate::world::AMP + 64.0;
    while r > b.r0 + 1.0 {
        let feet = b.centre + d * r;
        let below = feet - d * 0.25;
        if world.lava_at(below) {
            return None;
        }
        if blocked(world, below) || world.water_surface(below).is_some() {
            let mut p = Player::at(feet, tangent(d.any_orthonormal_vector(), d, DVec3::X));
            onto_ground(world, &mut p);
            return Some(p.pos);
        }
        r -= 0.25;
    }
    None
}

/// How far over a not-yet-loaded body's highest ground a player is held (`held_by_a_body`).
pub const HOLD_M: f64 = 200.0;

/// An input any side may step with: finite numbers only.
pub fn sane(inp: &Input) -> bool {
    inp.fwd.iter().chain(inp.mv.iter()).chain([&inp.pitch, &inp.fly, &inp.turn, &inp.tilt, &inp.roll]).all(|c| c.is_finite()) && inp.t.is_finite()
}

/// The steam jetpack (ADR 0402; taste defaults): it lifts to `JET_TOP` blocks over the ground or fluid straight below, weaker
/// over the last `JET_FADE`, at most at `JET_RISE` m/s, and can brake a fall at `JET_PUSH` m/s^2.
pub const JET_TOP: f64 = 20.0;
const JET_FADE: f64 = 3.0;
pub const JET_RISE: f64 = 6.0;
const JET_PUSH: f64 = 12.0;

/// How far the feet are over the solid block or the fluid straight below, if that is under `most` metres.
/// shortcut: the grid's blocks only; a loose body (a fallen tree, a meteorite's rock) is no ground to it, until one is flown from
pub fn over_ground(world: &World, feet: DVec3, up: DVec3, most: f64) -> Option<f64> {
    // (half a block at a time: deep down layers are thinner than one)
    (0..=2 * most.ceil() as u32).find_map(|k| {
        let q = feet - up * (k as f64 * 0.5 * BLOCK + 0.05);
        let top = if solid_at(world, q) {
            (feet - world.block_centre(world.block_at(q))).dot(up) - 0.5 * BLOCK
        } else {
            let r = world.fluid_surface(q)?.0;
            (feet - world.bodies[world.nearest(feet)].centre).length() - r
        };
        Some(top.max(0.0))
    }).filter(|h| *h < most)
}

/// The jetpack pushes in the step `inp` takes `p` through: jump held in the air, not rising faster than it lifts, and how high
/// the feet are. What its steam is counted by.
pub fn jetting(world: &World, p: &Player, inp: &Input) -> Option<f64> {
    if !(inp.jet && inp.jump) || inp.hook.is_some() || inp.fly > 0.0 || p.on_ground {
        return None;
    }
    let up = up(world, p.pos);
    if p.vel.dot(up) >= JET_RISE || world.fluid_surface(p.pos + up * 0.05).is_some() || on_ladder(world, p.pos) {
        return None;
    }
    over_ground(world, p.pos, up, JET_TOP)
}

/// Wings (ADR 0653, made for Titan): worn on the back and spread while jump is held in the air. Nothing names a world: the air's
/// density and the pull say what they can do. On Titan, four times Terra's air and a seventh of her pull, an ape's arms keep
/// them up for good; on Terra they only glide, some 13 m along for each down; in a vacuum they do nothing.
/// An ape with its suit and wings, kg.
const SOAR_KG: f64 = 110.0;
/// What an ape's arms give them, W, for as long as it likes, and the most push, m/s2 (shortcut: no flap by flap).
const FLAP_W: f64 = 900.0;
const FLAP_MOST: f64 = 2.6;
/// Lift by the angle of the air, and the most of it before they stall; drag at rest and what lift costs.
const LIFT: f64 = 4.6;
const STALL: f64 = 1.5;
const DRAG0: f64 = 0.03;
const DRAG_LIFT: f64 = 0.09;
/// How far the wings are set nose up on the body, rad, so a level look flies about level.
const SET: f64 = 0.09;
/// The thinnest air wings bite in, kg/m3.
const THIN: f64 = 0.05;

/// The air's density where `inp`'s wings are spread: in the air, jump held, out of any fluid; None: they are not, or there is too little air.
pub fn soaring(world: &World, p: &Player, inp: &Input) -> Option<f64> {
    if !(inp.wings > 0.0 && inp.jump) || inp.fly > 0.0 || p.on_ground {
        return None;
    }
    let up = up(world, p.pos);
    // (a jump rises first: they open once it slows)
    if p.vel.dot(up) > 0.7 * JUMP && p.vel.length() < JUMP + 1.0 || world.fluid_surface(p.pos + up * 0.05).is_some() {
        return None;
    }
    // (nor on a ladder or a shipyard's frame, nor drawn along by the grapple gun)
    if on_ladder(world, p.pos) || world.frames.climbs(p.pos, p.fwd, up) && !world.on_ship(p.pos) || hooked(world, p, inp).is_some() {
        return None;
    }
    wing_air(world, p.pos)
}

/// The air's density at the head of one whose feet are at `feet`, where it is thick enough for wings.
pub fn wing_air(world: &World, feet: DVec3) -> Option<f64> {
    let b = world.block_at(feet + up(world, feet));
    let rho = crate::gas::amb(&world.ground(), World::col(b), b.pos.z)?.rho;
    (rho > THIN).then_some(rho)
}

/// The velocity `dt` s on of an ape flying wings of `area` m2 through air of `rho` kg/m3: its nose along `look`, its arms working by `flap`
/// (the forward key; back: braking).
#[allow(clippy::too_many_arguments)]
pub fn soar(vel: DVec3, look: DVec3, up: DVec3, pull: f64, rho: f64, area: f64, flap: f64, dt: f64) -> DVec3 {
    let mut v = vel - up * pull * dt;
    let speed = v.length();
    if speed < 1e-3 {
        return v;
    }
    let side = look.cross(up).normalize_or(look.any_orthonormal_vector());
    let over = side.cross(look);
    // the wing's own up: tipped back by its setting
    let n = over * SET.cos_same() - look * SET.sin_same();
    // the air's push on the wing: against what of the speed goes through it, up to the stall
    let k = 0.5 * rho * area / SOAR_KG;
    let angle = -v.dot(n) / speed;
    let cl = (LIFT * angle).clamp(-STALL, STALL);
    // (its lift stands square to the flow, so it turns the speed and does not add to it)
    let flow = v / speed;
    let lift = (n - flow * n.dot(flow)).normalize_or(over);
    // (never more in a step than takes the flow into the wing's plane: a stiff push in thick air)
    let turn = (k * cl * speed * dt).clamp(-angle.abs(), angle.abs());
    v += lift * turn * speed;
    // the body and the tail turn a sideways slip into the look the same way, at a third
    let slip = v.dot(side);
    v -= side * slip * (0.33 * k * LIFT * speed * dt).min(1.0);
    v = v.normalize_or(flow) * (v.length()).min(speed);
    let brake = if flap < 0.0 { 0.5 } else { 0.0 };
    v /= 1.0 + k * (DRAG0 + brake + DRAG_LIFT * cl * cl) * speed * dt;
    // the arms: a power, so a push that falls with speed
    if flap > 0.0 {
        v += (look * 0.8 + up * 0.35) * (FLAP_W * flap / (SOAR_KG * speed.max(1.5))).min(FLAP_MOST) * dt;
    }
    v
}

/// How far from the eye a grapple gun's hook flies, m, and how fast it pulls its player, m/s.
pub const HOOK_REACH: f64 = 24.0;
pub const HOOK_PULL: f64 = 14.0;

/// Grapple hook velocity in the step `inp` takes `p` through (ADR 0402), slowing on arrival; None: no hook, or its
/// block gone or far off after a teleport. Onto the block where there is room, else up to it, and it hangs.
pub fn hooked(world: &World, p: &Player, inp: &Input) -> Option<DVec3> {
    let b = inp.hook.filter(|b| inp.fly <= 0.0 && b.face < 6 && (b.body as usize) < world.bodies.len() && b.body as usize == world.frame_at(p.pos))?;
    // (a block off its face has no column to look up)
    let side = 0..world.bodies[b.body as usize].n;
    if !side.contains(&b.pos.x) || !side.contains(&b.pos.y) || b.pos.z < 0 || !BLOCKS.solid(world.block(b)) {
        return None;
    }
    let (up, c) = (up(world, p.pos), world.block_centre(b));
    let top = c + self::up(world, c) * (0.5 * BLOCK + 0.1);
    // (the head against a ceiling: that is as far up as it goes, whatever is on top)
    let stands = !blocked(world, top) && !blocked(world, p.pos + up * 0.1);
    let (to, rest) = if stands { (top, 0.0) } else { (c - up * (0.5 * HEIGHT), 1.3) };
    let way = to - p.pos;
    let far = way.length();
    if far > HOOK_REACH + 8.0 {
        return None;
    }
    let (dir, level) = (way.normalize_or_zero(), way.reject_from(up));
    // hanging against it: pressed there lightly (a block is not a metre high everywhere, so its middle may be further than `rest`)
    let there = !stands && level.length() < rest && blocked(world, p.pos + dir * 0.1);
    let mut v = dir * ((far - rest) * 6.0).clamp(0.0, if there { 0.5 } else { HOOK_PULL });
    // a wall on the way there is climbed
    if level.length() > 0.6 + rest && blocked(world, p.pos + level.normalize() * 0.1) {
        v += up * (HOOK_PULL * 0.5 - v.dot(up)).max(0.0);
    }
    Some(v)
}

/// The hook draws its player in, which takes steam; hanging from it takes none.
pub fn reeled(world: &World, p: &Player, inp: &Input) -> bool {
    hooked(world, p, inp).is_some_and(|v| v.length() > 1.0)
}

/// One step at the input's own world time (`Input::t`; the world's when 0), the world's clock put back after.
/// True when it sprinted, as `step`.
pub fn step_at(world: &mut World, p: &mut Player, inp: &Input, dt: f64) -> bool {
    let now = world.time;
    if inp.t != 0.0 {
        world.time = inp.t;
    }
    let sprinted = step(world, p, inp, dt);
    world.time = now;
    sprinted
}

/// A spectator's step (ADR 0202): flight along the look at `fly` (`GHOST_FLY` at 0), up and down with jump and `down`;
/// through blocks and fluids, no gravity, box or ground. Turns with the input.
pub fn ghost(world: &World, p: &mut Player, inp: &Input, dt: f64) {
    let up = pull(world, p.pos).0;
    let look = DVec3::new(inp.fwd[0] as f64, inp.fwd[1] as f64, inp.fwd[2] as f64);
    let mut fwd = tangent(if look.is_finite() && look != DVec3::ZERO { look } else { p.fwd }, up, p.fwd);
    if inp.turn != 0.0 {
        fwd = turned(up, inp.turn as f64, fwd);
    }
    let right = fwd.cross(up).normalize();
    let ahead = fwd * (inp.pitch as f64).cos_same() + up * (inp.pitch as f64).sin_same();
    let mv = DVec3::new(inp.mv[1].clamp(-1.0, 1.0) as f64, 0.0, inp.mv[0].clamp(-1.0, 1.0) as f64);
    let vert = inp.jump as i32 as f64 - inp.down as i32 as f64;
    let speed = if inp.fly > 0.0 { (inp.fly as f64).min(FLY_MAX) } else { GHOST_FLY };
    p.vel = ((right * mv.x + ahead * mv.z).clamp_length_max(1.0) + up * vert) * speed;
    // (a gas planet turns with some 400 m/s and its air with it: one who watches it from inside goes along)
    if let Some(air) = world.deep_at(p.pos) {
        p.vel += air.vel * air.share;
    }
    p.pos += p.vel * dt;
    // held over the grid's bottom layer: no cells lie under it (the review; the soak's diving spectators); over a gas planet's bed
    let i = world.frame_at(p.pos);
    if let Some(b) = world.bodies.get(i) {
        let r = p.pos - b.centre;
        let floor = if b.gas { world.gas_floor(i) } else { b.r0 } + GHOST_FLOOR;
        if r.length() < floor {
            p.pos = b.centre + r.normalize_or(up) * floor;
        }
    }
    (p.up, p.fwd, p.on_ground, p.push) = (up, fwd, false, DVec3::ZERO);
    if let Some(r) = world.reframe(&mut p.pos, &mut p.vel) {
        (p.fwd, p.up, p.push) = (r * p.fwd, r * p.up, r * p.push);
    }
}

/// A spectator's speed when its input names none (m/s).
pub const GHOST_FLY: f64 = 10.0;

/// How far over a body's bottom layer (`r0`) a spectator is held: no cells lie under it.
pub const GHOST_FLOOR: f64 = 2.0;

/// Seated (ADR 0216): the eye this far over the feet, which rest on the seat.
pub const SEAT_EYE: f64 = 0.75;
/// A seat's height in its block, metres.
pub const SEAT_H: f64 = 0.45;

/// Lain on a bed (`lie`, the developer 2026-11-28): the eye this far over the mattress.
pub const LIE_EYE: f64 = 0.18;
/// Lain on a bed: its head (the player's feet point, so the eye is over it) this far from the bed's middle.
pub const LIE_HEAD: f64 = 0.3;

/// Where a player sits on the seat block `b` (a chair): its feet on the seat, in the middle of the cell. On one
/// lain on (a bed) the point is the head's end instead, the eye over it.
pub fn seat_at(world: &World, b: Block) -> DVec3 {
    // a two-cell bed is lain on from its head half, whichever half was used (ADR 0287)
    let m = world.block(b);
    let head = match BLOCKS.get(m) {
        Some(d) if d.lie && d.above.is_some() => crate::edit::partner(world, b, m).unwrap_or(b),
        _ => b,
    };
    let c = world.block_centre(head);
    let h = BLOCKS.get(m).and_then(|d| d.seat_h).unwrap_or(SEAT_H);
    c + up(world, c) * (h - 0.5) - lie_dir(world, b).unwrap_or(DVec3::ZERO) * LIE_HEAD
}

/// The way from head to feet of one lying on the block `b` (unit, level), or None for a seat sat on. Along the
/// grid's i, its model's z (`models::cell_axes`), away from the headboard at the model's z 0.
pub fn lie_dir(world: &World, b: Block) -> Option<DVec3> {
    let d = crate::blocks::BLOCKS.get(world.block(b)).filter(|d| d.lie)?;
    // a two-cell bed's head to feet: against its turn (ADR 0287); an old save's one-cell bed: the grid's +i
    let [si, sj] = if d.above.is_some() || d.below.is_some() { crate::edit::TURNS[d.turn as usize].map(|v| -v as f64 * 0.5) } else { [0.5, 0.0] };
    let body = &world.bodies[b.body as usize];
    let c = b.pos.as_dvec3() + 0.5;
    let i = body.dir(b.face as usize, c.x + si, c.y + sj) - body.dir(b.face as usize, c.x - si, c.y - sj);
    let u = up(world, world.block_centre(b));
    Some((i - u * i.dot(u)).normalize())
}

/// The eye's height over the seat point `seat` (`seat_at`): low over a bed's mattress, a sitter's on a chair.
pub fn seat_eye(world: &World, seat: DVec3) -> f64 {
    // (a lift's rider stands on its floor, [draft])
    if is_lift(world.block(world.block_at(seat))) {
        return EYE;
    }
    lie_dir(world, world.block_at(seat)).map_or(SEAT_EYE, |_| LIE_EYE)
}

/// Whether the place button uses block m though it has no window, seat or door ([draft]): the gravimeter reads, the packed balloon
/// is filled and boarded (crates/server/src/balloons.rs), a windmill bearing sets its sails turning or stops them (crates/server/src/wind.rs),
/// a conveyor gives what lies on it, a player drone is stepped into from beside its pad.
pub fn used_bare(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.name == crate::gravimeter::NAME || d.name == crate::avatar::PAD || d.name == "balloon" || d.name.starts_with("windmill bearing") || crate::ship::is_helm(m) || crate::ship::SHIPS.of(m).is_some_and(|p| p.fuel > 0.0) || d.shows.is_empty() && crate::belt::runs(m).is_some() || fruits(m))
}

/// Whether block m is a fruit tree's ripe leaves: the place button picks their fruit (crates/server/src/leaves.rs).
pub fn fruits(m: u16) -> bool {
    crate::biomes::ROWS.fruit_of(m).is_some_and(|f| f.ripe == m)
}

/// Whether block m is a lift, dark or powered ([draft]; crates/server/src/lifts.rs): its rider is held on it as on a seat, standing.
pub fn is_lift(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.name == "lift" || d.name == "lift lit")
}

/// The lift's car whose shaft cell `b` is: b itself if it is a car, else for a cell of air the first cell not air over or
/// under it (64 at most) if that is a car. The place button on it uses the lift, or calls it (crates/server/src/lifts.rs).
pub fn lift_car(world: &World, b: Block) -> Option<Block> {
    if is_lift(world.block(b)) {
        return Some(b);
    }
    if world.block(b) != crate::blocks::AIR {
        return None;
    }
    [1, -1].into_iter().find_map(|d| (1..=64).map(|k| Block { pos: b.pos + glam::IVec3::Z * k * d, ..b }).find(|&c| world.block(c) != crate::blocks::AIR).filter(|&c| is_lift(world.block(c))))
}

/// A seated step (ADR 0216), `(seat, stand)`: held with no speed, only the look turns; jump or down stands it up. True
/// when it stood. A walled stand point puts it on the chair's top; both walled, it stays.
pub fn sit(world: &World, p: &mut Player, (seat, stand): (DVec3, DVec3), inp: &Input) -> bool {
    (p.vel, p.push) = (DVec3::ZERO, DVec3::ZERO);
    // (a ship's helm has nowhere to stand up to: jump and down fly it, crates/server/src/ships.rs; the body goes upright with it)
    let helm = !stand.is_finite();
    if helm {
        p.up = up(world, seat);
    }
    if (inp.jump || inp.down) && !helm {
        // the chair's top: the floor of the layer over it, a hair up (layers are not a metre exactly)
        let (bi, face, g) = world.grid_at(seat);
        let b = &world.bodies[bi];
        let top = b.centre + b.dir(face, g.x, g.y) * (b.layer_r(g.z.floor() + 1.0) + 1e-3);
        if let Some(to) = [stand, top].into_iter().find(|&q| !blocked(world, q)) {
            p.pos = to;
            return true;
        }
    }
    p.pos = seat;
    p.on_ground = true;
    let look = DVec3::new(inp.fwd[0] as f64, inp.fwd[1] as f64, inp.fwd[2] as f64);
    if look.is_finite() && look != DVec3::ZERO {
        p.fwd = tangent(look, p.up, p.fwd);
    }
    if inp.turn != 0.0 {
        p.fwd = turned(p.up, inp.turn as f64, p.fwd);
    }
    false
}

/// A spectator's step at the input's own world time (`Input::t`), as `step_at`: where a frame crossing lands
/// depends on where the bodies are, so the client and the server step it at the same moment.
pub fn ghost_at(world: &mut World, p: &mut Player, inp: &Input, dt: f64) {
    let now = world.time;
    if inp.t != 0.0 {
        world.time = inp.t;
    }
    ghost(world, p, inp, dt);
    world.time = now;
}

/// On a ladder (ADR 0307): the box with its feet at `pos` overlaps a `climb` cell.
pub fn on_ladder(world: &World, pos: DVec3) -> bool {
    cells(world, pos).any(|b| crate::blocks::BLOCKS.get(world.block(b)).is_some_and(|d| d.climb))
}

/// Crouching (ADR 0307): the down key held walking, out of the water (to the shins still is).
pub fn crouches(inp: &Input, sub: f64) -> bool {
    inp.down && inp.fly <= 0.0 && sub < 0.3
}

/// One step of `dt` seconds for one player. True when it sprinted (ADR 0118): the body went further forward than
/// walking would; a sprint into a wall or water is none.
pub fn step(world: &World, p: &mut Player, inp: &Input, dt: f64) -> bool {
    // (the ground's cells and columns met in one step, kept for its slides: the world does not change in it)
    // (cleared, not dropped: the next step's lists cost no allocation)
    STEP_SEEN.with_borrow_mut(|k| {
        k.on = true;
        k.cells.clear();
        k.cols.clear();
    });
    let r = step_in(world, p, inp, dt);
    STEP_SEEN.with_borrow_mut(|k| k.on = false);
    r
}

/// The ground `in_ground_seen` met in the step under way on this thread (`step`): each cell solid or not, each column's
/// height.
/// The most cells `Seen` keeps before it starts again.
const SEEN_MOST: usize = 64;
struct Seen {
    on: bool,
    cells: Vec<(Block, bool)>,
    cols: Vec<((u16, u8, i32, i32), f64)>,
}
thread_local! {
    static STEP_SEEN: std::cell::RefCell<Seen> = const { std::cell::RefCell::new(Seen { on: false, cells: Vec::new(), cols: Vec::new() }) };
}

fn step_in(world: &World, p: &mut Player, inp: &Input, dt: f64) -> bool {
    // A body whose ground is not in yet (step 6b) is held near where it is: no standing, bumping, falling or flying
    // through. A pause, not a brake: speed kept for when the ground comes.
    if held_by_a_body(world, p.pos, p.vel.length() * dt) {
        let look = DVec3::new(inp.fwd[0] as f64, inp.fwd[1] as f64, inp.fwd[2] as f64);
        if look.is_finite() && look != DVec3::ZERO {
            p.fwd = tangent(look, p.body_up(pull(world, p.pos).0), p.fwd);
        }
        return false;
    }
    // one found under a gas body's floor (a bad save, `at=`, a teleport) would be blocked every way out: put it
    // on it along its radius, its inward speed gone
    for (i, g) in world.bodies.iter().enumerate().filter(|b| b.1.gas) {
        let r = p.pos - g.centre;
        if r.length_squared() < g.radius * g.radius && r.length() < world.gas_floor(i) {
            let n = r.normalize_or(DVec3::Y);
            p.pos = g.centre + n * (world.gas_floor(i) + 1e-3);
            p.vel -= n * p.vel.dot(n).min(0.0);
        }
    }
    out_of_bodies(world, p);
    let start = p.pos;
    let jet = jetting(world, p, inp);
    let hook = hooked(world, p, inp);
    let (up, pull) = pull(world, p.pos);
    let down = -up;
    let flying = inp.fly > 0.0;
    // the body's orientation: righted towards the pull as fast as it is strong (held upright standing or flying
    // near a body), then turned, tilted and rolled as the input says
    let look = DVec3::new(inp.fwd[0] as f64, inp.fwd[1] as f64, inp.fwd[2] as f64);
    let (mut bu, mut fwd) = (p.body_up(up), if look.is_finite() && look != DVec3::ZERO { look } else { p.fwd });
    let rate = if held(world, p, flying, pull) { HOLD } else { RIGHT * (pull / G).powi_same(2) };
    let a = same::angle(bu, up);
    if a <= rate * dt {
        fwd = turned(bu.cross(up).normalize_or(fwd), a, fwd);
        bu = up;
    } else if rate > 0.0 {
        let axis = bu.cross(up).normalize_or(fwd.cross(bu).normalize_or(bu.any_orthonormal_vector()));
        (bu, fwd) = (turned(axis, rate * dt, bu), turned(axis, rate * dt, fwd));
    }
    fwd = tangent(fwd, bu, p.fwd);
    if inp.turn != 0.0 {
        fwd = turned(bu, inp.turn as f64, fwd);
    }
    if inp.tilt != 0.0 {
        let r = fwd.cross(bu).normalize();
        (bu, fwd) = (turned(r, inp.tilt as f64, bu), turned(r, inp.tilt as f64, fwd));
    }
    if inp.roll != 0.0 {
        bu = turned(fwd, inp.roll as f64, bu);
    }
    bu = bu.normalize();
    fwd = tangent(fwd, bu, p.fwd);
    (p.up, p.fwd) = (bu, fwd);
    // flight goes along the body's own axes; walking along the ground's, the body's look laid level on it
    let (fwd, right, up) = if flying {
        (fwd, fwd.cross(bu).normalize(), bu)
    } else {
        // looking straight up or down, the body's up shows the way it faces
        let f = tangent(fwd, up, -bu * fwd.dot(up).signum());
        (f, f.cross(up).normalize(), up)
    };

    // how deep the feet are under the fluid's surface, and how much of the body is under it, 0 to 1
    let fluid = world.fluid_surface(p.pos + up * 0.05);
    let deep = fluid.map_or(0.0, |(r, _)| r - (p.pos - world.bodies[world.nearest(p.pos)].centre).length());
    // A fluid's row (lava basics): a body floats with `float` of it under (Archimedes; FLOAT in water) and moves slowed
    // by its viscosity; only water is swum. Water's ratio is 1.0, so its numbers are unchanged.
    let rows = crate::fluids::FLUIDS.now();
    let kind = fluid.map_or(crate::fluids::WATER, |f| f.1);
    let float = FLOAT * (rows.rows[0].density as f64 / rows.get(kind).density as f64);
    let visc = rows.get(kind).viscosity as f64;
    let swims = kind == crate::fluids::WATER;
    let sub = (deep / HEIGHT).clamp(0.0, 1.0);
    let mv = DVec3::new(inp.mv[1].clamp(-1.0, 1.0) as f64, 0.0, inp.mv[0].clamp(-1.0, 1.0) as f64);
    // the forward share of the walk a sprint speeds, 0 for none
    let mut sprint_share = 0.0;
    // swimming (ADR 0118): a sprint forward with most of the body in strokes along the look; a body already
    // swimming fast keeps stroking a little shallower, so the switch does not flicker (hysteresis from the speed)
    let swimming = !p.on_ground && p.vel.length() > SWIM_SLOW + 0.5;
    let stroke = !flying && swims && inp.sprint && mv.z > 0.0 && sub > if swimming { STROKE_SUB - 0.1 } else { STROKE_SUB };
    let submerged = !flying && swims && under(deep, p.vel.dot(up));
    let look = fwd * (inp.pitch as f64).cos_same() + up * (inp.pitch as f64).sin_same();
    // (on the ground only: Shift in the air keeps the air move whole; on a ladder it is the way down)
    let crouch = crouches(inp, sub) && p.on_ground && hook.is_none();
    // (a shipyard's frame is climbed by walking into it, and round an edge over the head: `yardframe`)
    let grips = !flying && !on_ladder(world, p.pos) && world.frames.climbs(p.pos, fwd, up) && !(p.on_ground && !world.frames.hits(p.pos + fwd * 0.2)) && !world.on_ship(p.pos);
    let ladder = !flying && (grips || on_ladder(world, p.pos));
    let under_edge = grips && world.frames.hits(p.pos + up * 0.1);
    if flying {
        // the move and up or down at the asked speed, nothing else
        let vert = inp.jump as i32 as f64 - inp.down as i32 as f64;
        p.vel = ((right * mv.x + fwd * mv.z).clamp_length_max(1.0) + up * vert) * (inp.fly as f64).min(FLY_MAX);
    } else if let Some(rho) = soaring(world, p, inp).filter(|_| !ladder && hook.is_none()) {
        // (a crosswise key banks the look's own turn a little)
        let look = (look + right * (0.35 * mv.x)).normalize();
        // (on wings one flies in the air as it moves)
        let wind = crate::hurricane::felt(world, p.pos);
        p.vel = soar(p.vel - wind, look, up, pull, rho, inp.wings as f64, mv.z, dt) + wind + p.push * dt;
    } else if let Some(v) = hook {
        p.vel += (v - p.vel) * (12.0 * dt).min(1.0);
    } else {
        // (back from the wall while it is over the head, then straight up past it)
        let mv = match grips && mv.z > 0.0 {
            true if under_edge => DVec3::new(mv.x, 0.0, -0.4),
            true if !world.frames.hits(p.pos + fwd * 0.2) => DVec3::new(mv.x, 0.0, 0.0),
            _ => mv,
        };
        let dir = (right * mv.x + fwd * mv.z).clamp_length_max(1.0) * if crouch { CROUCH } else { 1.0 };
        // sprint (ADR 0118): the forward share of the walk, out of the water (wading to the shins still sprints)
        if inp.sprint && !crouch && sub < 0.3 && dir.dot(fwd) > 0.0 {
            sprint_share = dir.dot(fwd);
        }
        let dir = dir + fwd * sprint_share * (SPRINT - 1.0);
        // shortcut: a thick fluid slows the walk by 1 + (visc - 1) sub / 16 (lava at the float line: about half again),
        // a taste default; from a drag law on the body once something else wades
        // snow short of a block is no floor: the feet sink through it to the ground and the walk is slower by its depth
        // (ADR 0189, `snow::DRAG`); a full block of it is a block, stood on
        let feet = world.block_at(p.pos + up * 0.05);
        let sunk = world.snow.sunk(World::col(feet), feet.pos.z);
        // [draft] a road: on asphalt the walk is quicker (shortcut: one block by name; a row's field once a second road comes)
        let road = if p.on_ground && world.block(world.block_at(p.pos - up * 0.05)) == *ASPHALT { ROAD } else { 1.0 };
        let wish = dir * WALK * road * (1.0 + inp.haste as f64) * (1.0 - 0.5 * sub) / (1.0 + (visc - 1.0) * sub / 16.0) * (1.0 - crate::snow::DRAG * sunk);
        // Climbing OUT (ADR 0118): jump held or a stroke in water near the surface, look not down, against a bank at or
        // over the surface within reach. Else a stroke slides along a wall; a puddle's jump is the old jump.
        let climb = (sub > 0.3 || sub > 0.0 && !solid_at(world, p.pos - up * 0.6))
            && deep <= HEIGHT + UNDER
            && (inp.jump || stroke)
            && inp.pitch > -0.3
            && dir.length() > 0.1
            && blocked(world, p.pos + up * 0.05 + dir.normalize() * 0.1)
            && bank(world, p, dir.normalize(), up, deep);
        if stroke || submerged {
            // under water, or stroking: no gravity, no buoyancy; the velocity eases to the stroke along the look,
            // or to the slow swim along it with jump rising, the down key sinking and nothing a slow rise
            let want = if stroke {
                let want = (look * (SWIM_FAST * mv.z) + right * (SWIM_SLOW * mv.x)).clamp_length_max(SWIM_FAST);
                // at the surface the stroke holds the float line: the look's rise is clipped there (no hop out)
                let rise = if climb { f64::INFINITY } else { (deep - FLOAT * HEIGHT) * WATER_EASE };
                want - up * (want.dot(up) - rise).max(0.0)
            } else {
                (look * mv.z + right * mv.x).clamp_length_max(1.0) * SWIM_SLOW + up * if inp.jump { SWIM } else if inp.down { -SWIM } else { RISE }
            };
            p.vel += (want - p.vel) * (WATER_EASE * dt).min(1.0);
            if climb {
                let lift = if ledge(world, p, dir) { CLIMB } else { SWIM };
                p.vel += up * (lift - p.vel.dot(up)).max(0.0);
            }
        } else {
            let mut v_up = p.vel.dot(up) - pull * dt;
            if ladder {
                // on a ladder no fall: the down key down, forward or jump up, neither held still
                v_up = if inp.down { -LADDER } else if mv.z > 0.0 || grips && inp.mv[0] > 0.0 || inp.jump { LADDER } else { 0.0 };
            } else if p.on_ground && inp.jump && sub < 0.3 {
                v_up = JUMP;
            }
            if sub > 0.0 && !ladder {
                // buoyancy that holds the body FLOAT under (by the local pull, as its weight is), drag, and jump held swims up
                v_up += pull / float * sub * dt;
                v_up *= 1.0 - (3.0 * sub * dt).min(1.0);
                // a thick fluid's drag, implicit so it holds at any viscosity (water's 1 divides by 1)
                v_up /= 1.0 + 3.0 * (visc - 1.0) * sub * dt;
                if inp.jump && sub > 0.3 || climb {
                    v_up = v_up.max(SWIM);
                }
                // the down key dives from the surface, as it sinks under it
                if swims && inp.down && sub > 0.3 && !inp.jump {
                    v_up = v_up.min(-SWIM);
                }
                // A ledge in the way climbs out (W5): a river bed's block step under shallow water, which swimming
                // never lifts the feet over. (A bank climbed to its edge is jumped onto: ADR 0118)
                if (inp.jump || stroke) && v_up < JUMP && ledge(world, p, wish) {
                    v_up = if climb { CLIMB } else { JUMP };
                }
            }
            if let Some(h) = jet {
                let want = JET_RISE * ((JET_TOP - h) / JET_FADE).clamp(0.0, 1.0);
                v_up += (pull + ((want - v_up) * 6.0).clamp(-pull, JET_PUSH)) * dt;
            }
            // floating beside a ship, both falling alike: at rest beside it, jump and the down key go up and down
            if !ladder && !p.on_ground && p.beside.is_some() {
                v_up = (inp.jump as i32 - inp.down as i32) as f64 * WALK;
            }
            // a geyser's gas (ADR 0649) drags an ape up towards its own speed, and holds nobody down
            // (which body is asked only in a world that has geysers at all)
            let blown = if ladder { DVec3::ZERO } else { world.jet_at(p.pos).map_or(DVec3::ZERO, |j| j.0.flow(j.1, world.time)) };
            let gas = blown.dot(up);
            v_up += (gas - v_up).max(0.0) * (crate::geysers::DRAG * dt).min(1.0) * (gas > 0.0) as i32 as f64;
            // snappy: the horizontal velocity is the wish, on the ground and in the air, and what is left of a blow
            p.vel = wish * (1.0 - (p.push.length() / KNOCK_STUN).min(1.0)) + p.push + up * v_up;
            // (its gas goes sideways too, and takes along who is off the ground as fast as it lifts them: up the leaning column, and out of
            // its side, clear of the mouth)
            if !p.on_ground && gas > 0.0 {
                p.vel += (blown - up * gas) * (v_up / gas).clamp(0.0, 1.0);
            }
            if p.on_ground {
                p.vel += crate::belt::under(world, p.pos, up);
            }
            // a hurricane's wind takes along who walks, wades or is in the air; who stands still, crouches, climbs or has their head under holds on
            let held = ladder || crouch || climb || deep > HEIGHT || p.on_ground && wish == DVec3::ZERO;
            if !held {
                let wind = crate::hurricane::felt(world, p.pos);
                // (nor does it blow anybody back off the ledge they jump at)
                if wind != DVec3::ZERO && !ledge(world, p, wish) {
                    p.vel += wind * if sub > 0.0 { crate::hurricane::WADES } else if p.on_ground { crate::hurricane::WALKS } else { crate::hurricane::JUMPS };
                }
            }
        }
    }

    // on a gas planet's bed one turns with it
    if let Some((i, a)) = world.bed_turn(p.pos, dt).filter(|_| p.on_ground) {
        let (s, c) = a.sin_cos_same();
        let turn = |v: DVec3| DVec3::new(v.x * c - v.y * s, v.x * s + v.y * c, v.z);
        let mid = world.bodies[i].centre;
        (p.pos, p.fwd, p.vel, p.up) = (mid + turn(p.pos - mid), turn(p.fwd), turn(p.vel), turn(p.up));
    }

    // in a gas planet's air (deep.rs) everything is carried along with it, and a fall is braked by it
    if let Some(air) = world.deep_at(p.pos).filter(|a| a.share > 0.0 && !p.on_ground && hook.is_none() && !world.in_a_hull(p.pos)) {
        let along = |v: DVec3| v - up * v.dot(up);
        if flying {
            p.vel += air.vel * air.share;
        } else {
            let fall = air.brakes_ape(up * p.vel.dot(up) + along(air.vel), dt).dot(up);
            p.vel = along(p.vel) + along(air.vel) * air.share + up * fall;
        }
    }

    p.push *= 1.0 - (KNOCK_EASE * dt).min(1.0);
    if p.push.length() < 0.05 {
        p.push = DVec3::ZERO;
    }

    let total = p.vel * dt;
    // over every body's top layer nothing can be in the way: one move, not the 670 substeps of 10 km/s
    let clear = flying && world.altitude(p.pos) > crate::world::AMP + crate::world::BUILD_HEADROOM + HEIGHT + 1.0 + total.length() && !world.near_monolith(p.pos, HEIGHT + 1.0 + total.length())
        // (the winds of a gas planet carry a player hundreds of metres a second, through nothing)
        || total.length() > SUBSTEP && !p.on_ground && world.open_gas(p.pos, HEIGHT + 1.0 + total.length());
    let n = if clear { 1.0 } else { (total.length() / SUBSTEP).ceil().max(1.0) };
    let d = total / n;
    let (dr, df, du) = (right * d.dot(right), fwd * d.dot(fwd), up * d.dot(up));
    // the level move in two parts, each slid; true when one was stopped short
    let skim = (p.on_ground || submerged) && !flying;
    // a crouch on the ground does not go where more than half a block drops under the box (a jump still may), unless
    // onto a ladder going down
    let edge = crouch && p.on_ground && !inp.jump;
    let level_move = |pos: &mut DVec3, parts: [DVec3; 2]| {
        let mut stopped = false;
        for h in parts {
            let was = *pos;
            if slide(world, pos, h) {
                // The floor can be in the way by a hair (up is the pull's, tilted off the grid's): the same move from
                // SKIM higher, then down; a half-block step (a BlockCutter's slab or stairs, ADR 0420, or a low
                // block, a bedroll) from STEP higher. A whole-block ledge still stops it.
                let piece = || cells(world, was + h).any(|b| world.edit(b).is_some_and(|m| crate::cut::is(m) || low(m).is_some())) || world.frames.hits(was + h);
                let lifted = [SKIM, STEP].into_iter().filter(|&lift| lift == SKIM || piece()).find_map(|lift| {
                    let mut q = was + up * lift;
                    (skim && !blocked(world, q) && !slide(world, &mut q, h)).then(|| {
                        slide(world, &mut q, up * -lift);
                        q
                    })
                });
                match lifted {
                    Some(q) => *pos = q,
                    None => stopped = true,
                }
            }
            // (wherever the part ended, by either way)
            if edge && !blocked(world, *pos + down * (0.5 * BLOCK + 0.01)) && !on_ladder(world, *pos + down * (0.5 * BLOCK)) {
                *pos = was;
                stopped = true;
            }
        }
        stopped
    };
    let mut on_ground = false;
    for _ in 0..n as usize {
        let was = p.pos;
        if level_move(&mut p.pos, [dr, df]) {
            // Stopped: the move again along the grid's two lines, so a walk into a slanted wall slides along it (bug
            // 2026-11-25_20-05-44); the further one is kept.
            let (gi, gj) = grid_lines(world, was, up, right);
            let (level, k) = (dr + df, gi.dot(gj));
            let det = 1.0 - k * k;
            if det > 1e-6 {
                let (a, c) = ((level.dot(gi) - k * level.dot(gj)) / det, (level.dot(gj) - k * level.dot(gi)) / det);
                let mut q = was;
                // (each part at most the wanted move: skewed lines near a cube corner make a part longer)
                let cap = level.length();
                level_move(&mut q, [(gi * a).clamp_length_max(cap), (gj * c).clamp_length_max(cap)]);
                if (q - was).length() <= cap + 1e-9 && (q - was).dot(level) > (p.pos - was).dot(level) {
                    p.pos = q;
                }
            }
        }
        let was = p.pos;
        if slide(world, &mut p.pos, du) {
            // a fall stopped by a wall alone goes on a hair off it (the report of 2026-12-17: stuck on a shaft's side)
            if let Some(q) = (d.dot(down) > 0.0).then(|| off_wall(world, was, du, up)).flatten() {
                p.pos = q;
                continue;
            }
            if d.dot(down) > 0.0 {
                on_ground = true;
            }
            p.vel -= up * p.vel.dot(up);
        }
    }
    // (Under water it swims, also along the bed.) (A wall the box touches is no ground: the fall goes on past it.)
    let touch = down * (2.0 * CONTACT);
    p.on_ground = !submerged && (on_ground || (p.vel.dot(down) >= 0.0 && blocked(world, p.pos + touch) && off_wall(world, p.pos, touch, up).is_none()));
    // a sprint went further forward than the walk's share would in the step, with a twentieth to spare; a
    // stroke moved along the look at all (5 cm/s), not held against a wall
    let sprinted = sprint_share > 0.0 && (p.pos - start).dot(fwd) > WALK * sprint_share * dt * 1.05
        || stroke && (p.pos - start).dot(look) > 0.05 * dt;
    // out of a body's sphere of influence, or into one (ADR 0022): the body turns with the frame (beside a ship or aboard one, when that crosses: `along` and the
    // server's `carry`; on its own a few metres from the ship's middle it would cross ticks before it or after, and be left behind)
    let turned = if p.beside.is_none() && world.rigid.deck(p.pos).is_none() { world.reframe(&mut p.pos, &mut p.vel) } else { None };
    if let Some(r) = turned {
        (p.fwd, p.up, p.push) = (r * p.fwd, r * p.up, r * p.push);
    }
    sprinted
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Herd files and recordings hold `Player`s by position (postcard): the push must not change their layout.
    #[test]
    fn a_push_is_not_written_with_the_body() {
        let still = Player { pos: DVec3::X, vel: DVec3::Y, fwd: DVec3::Z, on_ground: true, up: DVec3::X, push: DVec3::ZERO, beside: None };
        let pushed = Player { push: DVec3::X, beside: Some(3), ..still };
        assert_eq!(postcard::to_stdvec(&pushed).unwrap(), postcard::to_stdvec(&still).unwrap());
        let old = postcard::to_stdvec(&(still.pos, still.vel, still.fwd, still.on_ground, still.up)).unwrap();
        assert_eq!(postcard::from_bytes::<Player>(&old).unwrap(), still);
    }

    /// ADR 0402: the jetpack lifts to 20 blocks over the ground below and holds there, pushes nothing over that, and without
    /// steam or with jump let go the body falls.
    #[test]
    fn a_jetpack_lifts_twenty_blocks_and_no_more() {
        let w = world();
        let spot = ground(&w);
        let up = super::up(&w, spot);
        let mut p = Player::at(spot, up.any_orthonormal_vector());
        let hold = Input { jump: true, jet: true, ..Default::default() };
        let height = |p: &Player| (p.pos - spot).dot(up);
        let (mut top, mut pushed) = (0.0f64, 0);
        for _ in 0..(10.0 / DT) as usize {
            pushed += jetting(&w, &p, &hold).is_some() as u32;
            step(&w, &mut p, &hold, DT);
            top = top.max(height(&p));
        }
        assert!((17.0..=20.5).contains(&height(&p)) && top < 20.5 && pushed > 500, "held at {:.2}, top {top:.2}, {pushed} steps", height(&p));
        // thrown over its top it has nothing to push on till it is back down
        p.pos = spot + up * 40.0;
        assert!(jetting(&w, &p, &hold).is_none());
        // no steam: down it comes
        p.pos = spot + up * 15.0;
        let dry = Input { jet: false, ..hold };
        (0..(1.0 / DT) as usize).for_each(|_| drop(step(&w, &mut p, &dry, DT)));
        assert!(height(&p) < 10.0, "{:.2}", height(&p));
    }

    /// A geyser (ADR 0649) throws an ape standing on its mouth high up while it blows, more than any jump, and lets them down when
    /// it stops; one beside it feels nothing.
    #[test]
    fn a_geyser_carries_an_ape_up_and_lets_them_down() {
        let mut w = world();
        let spot = ground(&w);
        let up = super::up(&w, spot);
        let (c, side) = (w.bodies[0].centre, up.any_orthonormal_vector());
        let mouth = (spot - c).normalize();
        let jet = crate::geysers::Jet { mouth, foot: (spot - c).length(), wind: side, lean: 0.0, wide: 5.0, flare: 0.09, high: 160.0, speed: 26.0, period: 75.0, blow: 30.0, phase: 0.0 };
        w.body_mut(0).jets = [jet].into();
        let mut top = [0.0f64; 2];
        for (off, top) in [0.0, 12.0].into_iter().zip(&mut top) {
            let mut p = Player::at(spot + side * off + up * 0.5, side);
            let start = (p.pos - c).length();
            for k in 0..(60.0 / DT) as usize {
                w.time = k as f64 * DT;
                step(&w, &mut p, &Input::default(), DT);
                *top = top.max((p.pos - c).length() - start);
            }
            assert!(p.on_ground && (p.pos - c).length() < start + 5.0, "down again");
        }
        assert!((60.0..160.0).contains(&top[0]) && top[1] < 1.0, "{top:?}");
        // every one of Triton's carries an ape from anywhere on its mouth's floor, against the wind too (in full blow, high over this
        // world's slopes); at its edge there it throws them out of its side sooner
        let floor = spot + up * 60.0;
        for j in crate::bake::triton::jets(1) {
            for (off, least) in [(0.0, 90.0), (3.0, 70.0), (-3.0, 70.0), (-5.0, 12.0)] {
                w.body_mut(0).jets = [crate::geysers::Jet { mouth, foot: jet.foot + 60.0, wind: side, phase: 3.0, ..j }].into();
                let (mut p, mut top) = (Player::at(floor + side * off, side), 0.0f64);
                for k in 0..(30.0 / DT) as usize {
                    w.time = k as f64 * DT;
                    step(&w, &mut p, &Input::default(), DT);
                    top = top.max((p.pos - floor).dot(up));
                }
                assert!(top > least, "{off} m off the middle: {top:.0} m of {least}");
            }
        }
    }

    /// ADR 0402: a grapple gun's hook pulls up a wall and onto its top, hangs its player under a ceiling without falling, lets
    /// it fall when let go, and holds nothing in the air or far off.
    #[test]
    fn a_hook_pulls_onto_a_wall_and_hangs_from_a_ceiling() {
        let mut w = world();
        let spot = ground(&w);
        let up = super::up(&w, spot);
        let feet = w.block_at(spot + up * 0.3);
        let at = |i: i32, l: i32| Block { pos: feet.pos + glam::IVec3::new(i, 0, l), ..feet };
        let stone = BLOCKS.id("granite");
        // open air round the wall, 8 high and 3 wide, 6 columns off
        for (i, j, l) in (-2..10).flat_map(|i| (-2..3).flat_map(move |j| (0..14).map(move |l| (i, j, l)))) {
            w.set_block(Block { pos: feet.pos + glam::IVec3::new(i, j, l), ..feet }, if i >= 6 && l < 8 { stone } else { crate::blocks::AIR });
        }
        let mut p = Player::at(spot, up.any_orthonormal_vector());
        let pull = |b: Block| Input { hook: Some(b), ..Default::default() };
        let run = |w: &World, p: &mut Player, inp: &Input, s: f64| (0..(s / DT) as usize).filter(|_| { let r = reeled(w, p, inp); step(w, p, inp, DT); r }).count();
        // up the wall to its top edge, and over it
        let n = run(&w, &mut p, &pull(at(6, 7)), 3.0);
        assert_eq!(w.block_at(p.pos + up * 0.3), at(6, 8), "on the wall's top");
        assert!((30..150).contains(&n) && !reeled(&w, &p, &pull(at(6, 7))), "drawn in {n} steps, then held for nothing");
        run(&w, &mut p, &Input::default(), 0.5);
        assert!(p.on_ground);
        // a lone block overhead: hung under it, not through it, and down again when let go
        w.set_block(at(0, 12), stone);
        p = Player::at(spot, p.fwd);
        run(&w, &mut p, &pull(at(0, 12)), 3.0);
        let h = (p.pos - spot).dot(up);
        assert!((9.0..10.8).contains(&h) && p.vel.length() < 1.0 && !reeled(&w, &p, &pull(at(0, 12))), "hangs {h:.2} m up at {:?}", p.vel.length());
        run(&w, &mut p, &Input::default(), 0.5);
        assert!((p.pos - spot).dot(up) < h - 1.0);
        // nothing to hold
        assert!(hooked(&w, &p, &pull(at(0, 11))).is_none() && hooked(&w, &p, &pull(Block { body: 99, ..feet })).is_none());
        assert!([-1, 10_000_000, i32::MIN].iter().all(|&x| hooked(&w, &p, &pull(Block { pos: glam::IVec3::new(x, 5, 100), ..feet })).is_none()), "off its face");
        p.pos = spot + up * 60.0;
        assert!(hooked(&w, &p, &pull(at(6, 7))).is_none());
    }

    /// A level floor of granite round the spawn, open air over it; `at(i, j, l)` a cell from the one over its middle.
    fn floor_world() -> (World, impl Fn(i32, i32, i32) -> Block, DVec3) {
        let mut w = world();
        let spot = ground(&w);
        let up = super::up(&w, spot);
        let feet = w.block_at(spot + up * 0.3);
        for (i, j, l) in (-3..9).flat_map(|i| (-7..8).flat_map(move |j| (-4..7).map(move |l| (i, j, l)))) {
            w.set_block(Block { pos: feet.pos + glam::IVec3::new(i, j, l), ..feet }, if l < 0 { BLOCKS.id("granite") } else { crate::blocks::AIR });
        }
        (w, move |i, j, l| Block { pos: feet.pos + glam::IVec3::new(i, j, l), ..feet }, up)
    }

    /// [draft] Pole lines are solid (the developer, 2026-12-18): a walk into a line hung at chest height across its way stops in front
    /// of it, and walks on past where none is strung; a pole's post over its cell is solid too.
    #[test]
    fn a_low_line_stops_a_walk_and_a_post_is_solid() {
        let (mut w, at, up) = floor_world();
        let pole = BLOCKS.id("wooden power pole");
        // poles sunk three cells into the floor, 10 m apart across i = 3: their line some 1.7 m over the floor there
        let (a, b) = (at(3, -5, -3), at(3, 5, -3));
        w.set_block(a, pole);
        w.set_block(b, pole);
        let floor = |w: &World, c: Block| w.block_centre(c) - super::up(w, w.block_centre(c)) * 0.5;
        let d = (w.block_centre(at(1, 0, 0)) - w.block_centre(at(0, 0, 0))).normalize();
        let go = Input { mv: [1.0, 0.0], fwd: d.as_vec3().to_array(), ..Default::default() };
        let start = floor(&w, at(0, 0, 0)) + up * 0.05;
        let walked = |w: &World| {
            let mut p = Player::at(start, tangent(d, up, DVec3::X));
            run(w, &mut p, &go, 1.6);
            (p.pos - start).dot(d)
        };
        assert!(walked(&w) > 4.0, "no line: the walk goes on, {:.2} m", walked(&w));
        w.set_spans(vec![(a, b)]);
        let to = walked(&w);
        // (this small world's columns are wider than a metre)
        let line = (crate::lines::curve(&w, a, b)[4] - start).dot(d);
        assert!((line - 0.6..line - 0.3).contains(&to), "stopped in front of the line at {line:.2} m: {to:.2} m");
        // a pole standing on the floor: the box in the cell over it meets its post
        let c = at(0, 3, 0);
        assert!(!blocked(&w, floor(&w, at(0, 3, 1))));
        w.set_block(c, pole);
        assert!(blocked(&w, floor(&w, at(0, 3, 1))), "its post over its cell");
        assert!(blocked(&w, floor(&w, at(0, 3, 3))), "and higher up");
        assert!(!blocked(&w, floor(&w, at(0, 3, 5))), "over its top, 4.5 m, is free");
        w.set_block(c, crate::blocks::AIR);
        assert!(!blocked(&w, floor(&w, at(0, 3, 1))), "dug, its post goes with it");
    }

    /// [draft] A box already inside a pole's post or line (review, 2026-12-18) walks out of it, not further in.
    #[test]
    fn a_box_inside_a_post_or_a_line_walks_out() {
        let (mut w, at, up) = floor_world();
        let pole = BLOCKS.id("wooden power pole");
        let floor = |w: &World, c: Block| w.block_centre(c) - super::up(w, w.block_centre(c)) * 0.5;
        let d = (w.block_centre(at(1, 0, 0)) - w.block_centre(at(0, 0, 0))).normalize();
        let go = Input { mv: [1.0, 0.0], fwd: d.as_vec3().to_array(), ..Default::default() };
        // a pole sunk two cells into the floor at i = 0: its post stands through the box at the floor's middle
        w.set_block(at(0, 0, -2), pole);
        let start = floor(&w, at(0, 0, 0)) + up * 0.02;
        assert!(blocked(&w, start), "in the post");
        let mut p = Player::at(start, tangent(d, up, DVec3::X));
        run(&w, &mut p, &go, 1.0);
        assert!((p.pos - start).dot(d) > 1.0 && !blocked(&w, p.pos), "walked out of the post: {:.2} m", (p.pos - start).dot(d));
        // a line along i through the box at chest height: walked out sideways, along j
        w.set_block(at(0, 0, -2), crate::blocks::AIR);
        let (a, b) = (at(-3, 0, -3), at(8, 0, -3));
        w.set_block(a, pole);
        w.set_block(b, pole);
        w.set_spans(vec![(a, b)]);
        let start = floor(&w, at(2, 0, 0)) + up * 0.02;
        assert!(blocked(&w, start), "in the line");
        let side = (w.block_centre(at(0, 1, 0)) - w.block_centre(at(0, 0, 0))).normalize();
        let go = Input { mv: [1.0, 0.0], fwd: side.as_vec3().to_array(), ..Default::default() };
        let mut p = Player::at(start, tangent(side, up, DVec3::X));
        run(&w, &mut p, &go, 1.0);
        assert!((p.pos - start).dot(side) > 1.0 && !blocked(&w, p.pos), "walked out of the line: {:.2} m", (p.pos - start).dot(side));
    }

    /// What the pole lines add to `blocked` ([draft], perf-debt.md): `Lines::hits` with no line, and with the box beside a line
    /// (its bucket holding a span's pieces and two poles'). `cargo test -p engine --profile play line_hits_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn line_hits_cost() {
        let (mut w, at, up) = floor_world();
        let feet = w.block_centre(at(3, 0, 0)) + up * 0.5;
        let time = |w: &World| {
            let t = std::time::Instant::now();
            for k in 0..1_000_000 {
                std::hint::black_box(w.lines.hits(w, feet + DVec3::X * (k % 7) as f64 * 1e-3, WIDTH * 0.5, HEIGHT));
            }
            t.elapsed().as_secs_f64() * 1e3
        };
        let none = time(&w);
        let pole = BLOCKS.id("wooden power pole");
        let (a, b) = (at(3, -5, -3), at(3, 5, -3));
        w.set_block(a, pole);
        w.set_block(b, pole);
        w.set_spans(vec![(a, b)]);
        let near = time(&w);
        let blk = {
            let t = std::time::Instant::now();
            for k in 0..1_000_000 {
                std::hint::black_box(blocked(&w, feet + DVec3::X * (k % 7) as f64 * 1e-3));
            }
            t.elapsed().as_secs_f64() * 1e3
        };
        eprintln!("Lines::hits: {:.1} ns with none, {:.1} ns beside a line; blocked there {:.1} ns", none, near, blk);
    }

    /// [draft] A solid block is not placed where a line passes (the developer, 2026-12-18: as into a cell a player stands in), and
    /// the aim's ray picks the nearer of two lines it passes.
    #[test]
    fn a_line_keeps_its_cells_clear_and_the_ray_picks_the_nearest() {
        let (mut w, at, _) = floor_world();
        let pole = BLOCKS.id("wooden power pole");
        let (a, b, c, e) = (at(3, -5, 0), at(3, 5, 0), at(6, -5, 0), at(6, 5, 0));
        [a, b, c, e].into_iter().for_each(|p| w.set_block(p, pole));
        w.set_spans(vec![(a, b), (c, e)]);
        let stone = BLOCKS.id("granite");
        let cell = w.block_at(crate::lines::curve(&w, a, b)[4]);
        assert!(crate::edit::changes(&w, &crate::edit::Shape::one(cell), stone, |_| false).is_empty(), "the line's cell is kept clear");
        let beside = Block { pos: cell.pos - glam::IVec3::new(0, 0, 2), ..cell };
        assert_eq!(crate::edit::changes(&w, &crate::edit::Shape::one(beside), stone, |_| false).len(), 1, "one under it is not");
        // a ray along i at the lines' height from i = 0: the line at 3 first, at 6 behind it
        let mid = crate::lines::curve(&w, a, b)[4];
        let eye = mid - (w.block_centre(at(3, 0, 0)) - w.block_centre(at(0, 0, 0)));
        let dir = (mid - eye).normalize();
        let (span, t) = w.lines.ray(eye, dir, 8.0).expect("a line aimed at");
        assert_eq!(span, (a, b), "the nearer");
        assert!((t - (mid - eye).length()).abs() < 0.25, "{t}");
        assert!(w.lines.ray(eye, -dir, 8.0).is_none(), "nothing behind");
    }

    /// ADR 0420: a BlockCutter's slab is stood on at half a block and its upper half is open; stairs are walked up
    /// without a jump, onto the block behind them; a piece the table has no entry for is a whole cell.
    #[test]
    fn a_slab_is_stood_on_and_stairs_are_walked_up() {
        use crate::cut::{Cut, Shape};
        let mut w = world();
        let spot = ground(&w);
        let up = super::up(&w, spot);
        let feet = w.block_at(spot + up * 0.3);
        let at = |i: i32, l: i32| Block { pos: feet.pos + glam::IVec3::new(i, 0, l), ..feet };
        let stone = BLOCKS.id("granite");
        // a level floor of stone, open air over it
        for (i, j, l) in (-3..9).flat_map(|i| (-2..3).flat_map(move |j| (-1..6).map(move |l| (i, j, l)))) {
            w.set_block(Block { pos: feet.pos + glam::IVec3::new(i, j, l), ..feet }, if l < 0 { stone } else { crate::blocks::AIR });
        }
        let piece = |w: &mut World, name: &str| w.cuts.id(Cut { block: stone, turn: 0, shape: Shape::preset(name).unwrap() }).unwrap().0;
        let slab = piece(&mut w, "slab");
        w.set_block(at(2, 0), slab);
        let floor = |w: &World, b: Block| w.block_centre(b) - super::up(w, w.block_centre(b)) * 0.5;
        let (f, u) = (floor(&w, at(2, 0)), super::up(&w, floor(&w, at(2, 0))));
        assert!(blocked(&w, f + u * 0.3), "the slab's lower half holds");
        assert!(!blocked(&w, f + u * 0.53), "its upper half is open");
        // stairs at 2 (the step away from a walk along +i), a whole block at 3: walked onto its top
        let stairs = piece(&mut w, "stairs");
        w.set_block(at(2, 0), stairs);
        w.set_block(at(3, 0), stone);
        // and a wall past it, which the walk stops at
        for l in 0..4 {
            w.set_block(at(4, l), stone);
        }
        let d = (w.block_centre(at(1, 0)) - w.block_centre(at(0, 0))).normalize();
        let mut p = Player::at(floor(&w, at(0, 0)) + up * 0.05, tangent(d, up, DVec3::X));
        let go = Input { mv: [1.0, 0.0], fwd: d.as_vec3().to_array(), ..Default::default() };
        for _ in 0..(1.6 / DT) as usize {
            step(&w, &mut p, &go, DT);
        }
        assert_eq!(w.block_at(p.pos + super::up(&w, p.pos) * 0.05), at(3, 1), "up the stairs onto the block");
        // without the stairs the block is a ledge a whole block high: the walk stops in front of it
        w.set_block(at(2, 0), crate::blocks::AIR);
        let mut p = Player::at(floor(&w, at(0, 0)) + up * 0.05, tangent(d, up, DVec3::X));
        for _ in 0..(1.6 / DT) as usize {
            step(&w, &mut p, &go, DT);
        }
        assert_eq!(w.block_at(p.pos + super::up(&w, p.pos) * 0.05), at(2, 0), "a whole block is no step");
        // a low block (bugs/2026-12-23_14-10-36): a bedroll is walked onto and over; not one with no room above it, and
        // a fence is as high as ever
        let along = |w: &World| {
            let mut p = Player::at(floor(w, at(0, 0)) + up * 0.05, tangent(d, up, DVec3::X));
            let mut top = 0f64;
            for _ in 0..(1.6 / DT) as usize {
                step(w, &mut p, &go, DT);
                top = top.max(w.grid_at(p.pos).2.z - at(0, 0).pos.z as f64);
            }
            (w.block_at(p.pos + super::up(w, p.pos) * 0.05), top)
        };
        w.set_block(at(3, 0), crate::blocks::AIR);
        for name in ["fibre bedroll", "bench"] {
            let h = BLOCKS.get(BLOCKS.id(name)).unwrap().low.expect("a low block");
            w.set_block(at(2, 0), BLOCKS.id(name));
            let (end, top) = along(&w);
            assert_eq!(end, at(3, 0), "over the {name} to the wall");
            assert!((h..h + 0.1).contains(&top), "{name}: {top} m up, it is {h}");
        }
        // nor is it a ramp onto a whole block or over a fence beside it (the review)
        let fence = (0..crate::cut::BASE).find(|&i| BLOCKS.get(i).is_some_and(|d| d.fence && d.solid)).expect("a fence");
        for wall in [stone, fence] {
            w.set_block(at(3, 0), wall);
            assert_eq!(along(&w).0, at(2, 0), "from the bench a whole block or a fence is still too high");
        }
        w.set_block(at(3, 0), crate::blocks::AIR);
        w.set_block(at(2, 2), stone);
        w.set_block(at(2, 1), stone);
        assert_eq!(along(&w).0, at(1, 0), "no room over the bench");
        [at(2, 1), at(2, 2)].into_iter().for_each(|b| w.set_block(b, crate::blocks::AIR));
        w.set_block(at(2, 0), fence);
        assert_eq!(along(&w).0, at(1, 0), "a fence is no step");
        w.set_block(at(2, 0), crate::blocks::AIR);
        // a piece with no entry: the whole cell
        let unknown = crate::cut::BASE + 900;
        w.set_block(at(5, 0), unknown);
        assert!(blocked(&w, floor(&w, at(5, 0)) + up * 0.8));
    }

    /// A fall down a dug shaft reaches its bottom (developer, 2026-12-17: stuck in a side, 345 m down on Callisto).
    /// Walls lean in as the box falls past them: 1 x 1 and 2 x 2, widening shafts, smaller deep cells, across a cube
    /// face's seam, into walls and corners; both grids.
    #[test]
    fn a_fall_down_a_shaft_never_stops_on_its_walls() {
        let stone = BLOCKS.id("granite");
        for warp in [0.0, 0.05] {
            // the size of Callisto's grid
            let mut w = World::with_grid(1536, 32, 1337, None, None, warp, 0);
            let (bi, face, g0) = w.grid_at(ground(&w));
            let (n, top_l) = (w.bodies[bi].n, g0.z.floor() as i32);
            let deep_l = w.bodies[bi].layer_of(0.7 * w.bodies[bi].radius).floor() as i32;
            let cell = |w: &World, i: i32, j: i32, l: i32| {
                let b = &w.bodies[bi];
                w.block_at(b.centre + b.dir(face, i as f64 + 0.5, j as f64 + 0.5) * b.layer_r(l as f64 + 0.5))
            };
            // (name, first column i and j, width at the top, width under `out` layers down, top layer)
            let (i0, j0) = (g0.x.floor() as i32, g0.y.floor() as i32);
            let shapes = [
                ("1x1", i0, j0, 1, 1, top_l - 10),
                ("2x2", i0, j0, 2, 2, top_l - 10),
                ("2x2 widening to 3x3", i0, j0, 2, 3, top_l - 10),
                ("1x1 deep", i0, j0, 1, 1, deep_l),
                ("2x2 deep", i0, j0, 2, 2, deep_l),
                ("2x2 across the seam", n - 1, j0, 2, 2, top_l - 10),
            ];
            for (name, i0, j0, w0, w1, top) in shapes {
                let depth = 30;
                let bot = top - depth;
                for l in bot - 1..=top + 2 {
                    let wide = if l > top - depth / 2 { w0 } else { w1 };
                    for i in -2..w1 + 2 {
                        for j in -2..w1 + 2 {
                            let open = l > bot && (0..wide).contains(&i) && (0..wide).contains(&j);
                            let c = cell(&w, i0 + i, j0 + j, l);
                            w.set_block(c, if open { crate::blocks::AIR } else { stone });
                        }
                    }
                }
                let b = &w.bodies[bi];
                let at = |i: f64, j: f64, l: f64| b.centre + b.dir(face, i0 as f64 + i, j0 as f64 + j) * b.layer_r(l);
                let f = w0 as f64;
                let start_l = (top - 1) as f64 + 0.05;
                let along = (at(f * 0.5 + 0.1, f * 0.5, start_l) - at(f * 0.5 - 0.1, f * 0.5, start_l)).normalize();
                // from the middle: falling straight, pressed into the +i wall, into a corner either way
                for mv in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [1.0, -1.0], [0.0, 1.0]] {
                    let pos = at(f * 0.5, f * 0.5, start_l);
                    let up = super::up(&w, pos);
                    let mut p = Player::at(pos, tangent(along, up, DVec3::X));
                    assert!(!blocked(&w, p.pos), "{name} warp {warp}: the start is free");
                    let go = Input { mv, fwd: p.fwd.as_vec3().to_array(), ..Default::default() };
                    for _ in 0..(5.0 / DT) as usize {
                        step(&w, &mut p, &go, DT);
                        let l = w.grid_at(p.pos + super::up(&w, p.pos) * 0.05).2.z.floor() as i32;
                        assert!(!p.on_ground || l <= bot + 1, "{name} warp {warp}, pressing {mv:?}: stood on a wall at layer {l} of {top}..{bot}, grid {:?} from {i0} {j0}, half widths {:?}, vel {:?}", w.grid_at(p.pos), half_widths(&w.bodies[bi], w.grid_at(p.pos).2), p.vel);
                    }
                    let l = w.grid_at(p.pos + super::up(&w, p.pos) * 0.05).2.z.floor() as i32;
                    assert_eq!(l, bot + 1, "{name} warp {warp}, pressing {mv:?}: at the bottom");
                }
            }
        }
    }

    /// A fall past a wall (`off_wall`) keeps it as it was: ground stays ground over 60 ticks, on a floor, against a
    /// wall, at an edge (to half a millimetre overlap), on a slab, on a rigid body.
    #[test]
    fn ground_stays_ground_where_a_fall_goes_past_walls() {
        use crate::cut::{Cut, Shape};
        let mut w = world();
        let b0 = w.block_at(ground(&w) - up(&w, ground(&w)) * 0.5);
        let at = |dx: i32, dy: i32, dz: i32| Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 };
        let stone = BLOCKS.id("granite");
        // a floor to dx 1, a drop of two blocks past it; a wall at dx -2
        for (dx, dy, dz) in (-3..=7).flat_map(|x| (-3..=3).flat_map(move |y| (-2..=5).map(move |z| (x, y, z)))) {
            let solid = dz == -2 || dz == 0 && dx <= 1 || dx == -2 && dz > 0;
            w.set_block(at(dx, dy, dz), if solid { stone } else { crate::blocks::AIR });
        }
        let (bi, face) = (b0.body as usize, b0.face as usize);
        let grid = |w: &World, gx: f64, gz: f64| {
            let b = &w.bodies[bi];
            b.centre + b.dir(face, b0.pos.x as f64 + gx, b0.pos.y as f64 + 0.5) * b.layer_r(b0.pos.z as f64 + gz)
        };
        let steady = |w: &World, p: &mut Player, inp: &Input, name: &str| {
            for _ in 0..30 {
                step(w, p, inp, DT);
            }
            let u = up(w, p.pos);
            let h = (p.pos - w.bodies[bi].centre).length();
            for t in 0..60 {
                step(w, p, inp, DT);
                assert!(p.on_ground, "{name}: off the ground at tick {t}");
            }
            let dh = (p.pos - w.bodies[bi].centre).length() - h;
            assert!(dh.abs() < 1e-3, "{name}: moved {dh} m up over 60 ticks ({u})");
        };
        let still = Input::default();
        let dir = (w.block_centre(at(1, 0, 0)) - w.block_centre(at(0, 0, 0))).normalize();
        let fwd = |p: &Player| Input { mv: [1.0, 0.0], fwd: tangent(dir, up(&w, p.pos), DVec3::X).as_vec3().to_array(), ..Default::default() };
        let mut p = Player::at(grid(&w, 0.5, 1.01), dir);
        steady(&w, &mut p, &still, "on a floor");
        let mut p = Player::at(grid(&w, -0.5, 1.01), -dir);
        let press = Input { mv: [1.0, 0.0], fwd: (-dir).as_vec3().to_array(), ..Default::default() };
        steady(&w, &mut p, &press, "pressed against a wall on a floor");
        // the floor ends at grid x 2 (the box half a cell 0.3 across): its middle over air, overlapping by 0.1 to 0.0005
        for overlap in [0.1, 0.01, 0.001, 0.0005] {
            let gx = 2.0 + 0.3 - overlap;
            let mut p = Player::at(grid(&w, gx, 1.01), dir);
            steady(&w, &mut p, &still, &format!("at an edge overlapping {overlap}"));
            let mut p = Player::at(grid(&w, gx, 3.0), dir);
            steady(&w, &mut p, &still, &format!("landed on an edge overlapping {overlap}"));
        }
        // crouched into the edge
        let mut p = Player::at(grid(&w, 1.0, 1.01), dir);
        let crouch = Input { down: true, ..fwd(&p) };
        steady(&w, &mut p, &crouch, "crouched at an edge");
        // on a slab
        let slab = w.cuts.id(Cut { block: stone, turn: 0, shape: Shape::preset("slab").unwrap() }).unwrap().0;
        w.set_block(at(0, 0, 1), slab);
        let mut p = Player::at(grid(&w, 0.5, 1.6), dir);
        steady(&w, &mut p, &still, "on a slab");
        assert!((p.pos - w.bodies[bi].centre).length() > (grid(&w, 0.5, 1.4) - w.bodies[bi].centre).length(), "on its top");
        // on a rigid body, 10 m up
        let g = grid(&w, 0.5, 12.0);
        let u = up(&w, g);
        let id = w.rigid.spawn(glam::IVec3::splat(3), vec![stone; 27], g, glam::DQuat::IDENTITY, false);
        w.rigid.list.iter_mut().find(|b| b.id == id).unwrap().shape();
        let mut p = Player::at(g + u * 1.51, dir);
        steady(&w, &mut p, &still, "on a rigid body");
    }

    /// A box whose grid comes out in the thousands is not on it (under layer 0): it
    /// asks the few cells its middle covers instead, so no position stalls a tick (bugs/2026-12-03_17-28-50: a
    /// spawn 1.1 m from Terra's centre asked 56,402,685 cells).
    #[test]
    fn a_box_under_the_ground_asks_a_few_cells() {
        // (a conformal grid at warp 0.05, whose columns shrink with the layer: deep under the ground a 0.7 m box
        // comes out in the thousands of them; the 8 km planet is the one that plays this way)
        let w = World::with_grid(1536, 3328, 1337, None, None, 0.05, 0);
        let b = &w.bodies[0];
        let n = cells(&w, b.centre + DVec3::X * 0.5).take(4096).count();
        assert!(n < 4096, "a box at the centre asks {n}+ cells");
    }

    /// A hair from the centre, nearer than its square can be told from 0, the box spans every column and no layer: found
    /// at once all the same (a forged `Move` there held the server for good). On a thread, so a failure ends.
    #[test]
    fn a_box_a_hair_from_the_centre_is_answered_at_once() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let w = World::with_grid(1536, 3328, 1337, None, None, 0.05, 0);
            let c = w.bodies[0].centre;
            assert_eq!(w.block_at(c).pos.z, -1_000_000_000, "the centre's layer has room for its neighbours' numbers");
            let _ = tx.send([0.0, 1e-200, 1e-160, 1e-9].map(|x| cells(&w, c + DVec3::X * x).count()));
        });
        let n = rx.recv_timeout(std::time::Duration::from_secs(60)).expect("still walking its cells");
        assert!(n.iter().all(|&n| n < 4096), "{n:?} cells");
    }

    /// The same box keeps its size: 60 m from the centre, where a column is centimetres wide, its cells still reach
    /// 0.3 m to every side and its head (asked as the one column under its middle, it sank into walls).
    #[test]
    fn a_box_deep_in_a_body_keeps_its_size() {
        let w = World::with_grid(6144, 3328, 1337, None, None, 0.05, 0);
        let b = &w.bodies[0];
        let pos = b.centre + DVec3::new(0.3, 1.0, 0.2).normalize() * 60.0;
        let u = (pos - b.centre).normalize();
        let a = u.any_orthonormal_vector();
        let got: Vec<DVec3> = cells(&w, pos).map(|c| w.block_centre(c) - pos).collect();
        assert!(got.len() <= 300, "{} cells", got.len());
        for d in [a, -a, u.cross(a), -u.cross(a)] {
            let far = got.iter().map(|p| p.dot(d)).fold(f64::MIN, f64::max);
            assert!((0.25..0.6).contains(&far), "reaches {far} m along {d}");
        }
        let top = got.iter().map(|p| p.dot(u)).fold(f64::MIN, f64::max);
        assert!((HEIGHT - top).abs() < 0.3, "its head at {top} m");
    }

    /// A bed is lain on (the developer, 2026-11-28): the seat point is its head's end, level with the mattress,
    /// the eye low over it; a chair is sat on as before, in the middle, the eye a sitter's.
    #[test]
    fn a_bed_is_lain_on_and_a_chair_sat_on() {
        let mut w = World::with_grid(256, 32, 1337, None, None, 0.0, 0);
        let b = w.block_at(w.bodies[0].spawn_point());
        for (name, lies) in [("chair", false), ("bed", true)] {
            w.set_block(b, crate::blocks::BLOCKS.id(name));
            let (s, c) = (seat_at(&w, b), w.block_centre(b));
            let u = up(&w, c);
            let flat = (s - c) - u * (s - c).dot(u);
            assert!(((s - c).dot(u) - (SEAT_H - 0.5)).abs() < 1e-6, "{name}: on the seat's height");
            assert_eq!(w.block_at(s), b, "{name}: in its cell");
            match lie_dir(&w, b) {
                Some(d) if lies => {
                    assert!((d.length() - 1.0).abs() < 1e-9 && d.dot(u).abs() < 1e-6, "level: {d}");
                    assert!((flat + d * LIE_HEAD).length() < 1e-6, "the head's end: {flat} {d}");
                    assert_eq!(seat_eye(&w, s), LIE_EYE);
                    assert!(LIE_EYE < 0.3, "just over the mattress");
                }
                None if !lies => {
                    assert!(flat.length() < 1e-9, "a chair's middle");
                    assert_eq!(seat_eye(&w, s), SEAT_EYE);
                }
                d => panic!("{name}: lies {lies}, lie_dir {d:?}"),
            }
        }
    }

    /// What the physics' look-ups cost a call on the old grid and on the conformal one
    /// (cargo test -p engine --profile play --lib grid_cost -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn grid_cost() {
        for warp in [0.0, 1.0] {
            let w = World::with_grid(768, 64, 5, None, None, warp, 0);
            let b = w.bodies[0].clone();
            let at = b.spawn_point();
            let u = up(&w, at);
            let side = u.any_orthonormal_vector();
            let n = 200_000;
            let time = |f: &mut dyn FnMut(DVec3)| {
                let t = std::time::Instant::now();
                for k in 0..n {
                    f(at + side * (k % 97) as f64 * 0.13 + u * (1.0 + (k % 7) as f64 * 0.31));
                }
                t.elapsed().as_secs_f64() * 1e9 / n as f64
            };
            let locate = time(&mut |p| { std::hint::black_box(b.locate((p - b.centre).normalize())); });
            let grid = time(&mut |p| { std::hint::black_box(w.grid_at(p)); });
            let block = time(&mut |p| { std::hint::black_box(w.block_at(p)); });
            let blk = time(&mut |p| { std::hint::black_box(blocked(&w, p)); });
            let dir = time(&mut |p| { std::hint::black_box(b.dir(2, p.x.abs() % 700.0, p.z.abs() % 700.0)); });
            let mut pl = Player::at(at + u * 0.5, tangent(side, u, DVec3::X));
            let mut wm = World::with_grid(768, 64, 5, None, None, warp, 0);
            let t = std::time::Instant::now();
            let steps = 20_000;
            for k in 0..steps {
                let f = (side * if k % 400 < 200 { 1.0 } else { -1.0 }).as_vec3().to_array();
                step(&mut wm, &mut pl, &Input { mv: [1.0, 0.0], fwd: f, jump: k % 50 == 0, ..Default::default() }, 1.0 / 20.0);
            }
            let st = t.elapsed().as_secs_f64() * 1e9 / steps as f64;
            println!("{{\"grid_cost\":{{\"warp\":{warp},\"locate_ns\":{locate:.0},\"grid_at_ns\":{grid:.0},\"block_at_ns\":{block:.0},\"blocked_ns\":{blk:.0},\"dir_ns\":{dir:.0},\"step_ns\":{st:.0}}}}}");
        }
    }

    /// `grid_cost`'s look-ups and a walking step on the baked 4 km planet (`run=sim`'s 50 players took 40-60 us a step,
    /// 2026-11-28; cargo test -p engine --profile play --lib baked_step_cost -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn baked_step_cost() {
        let mut w = World::baked(6144, crate::bodies::moon_columns(6144), 1337);
        let b = w.bodies[0].clone();
        let at = b.spawn_point();
        let u = up(&w, at);
        let side = u.any_orthonormal_vector();
        let n = 100_000;
        let time = |f: &mut dyn FnMut(DVec3)| {
            let t = std::time::Instant::now();
            for k in 0..n {
                f(at + side * (k % 97) as f64 * 0.13 + u * (1.0 + (k % 7) as f64 * 0.31));
            }
            t.elapsed().as_secs_f64() * 1e9 / n as f64
        };
        let ns = [
            ("locate", time(&mut |p| { std::hint::black_box(b.locate((p - b.centre).normalize())); })),
            ("grid_at", time(&mut |p| { std::hint::black_box(w.grid_at(p)); })),
            ("block_at", time(&mut |p| { std::hint::black_box(w.block_at(p)); })),
            ("blocked", time(&mut |p| { std::hint::black_box(blocked(&w, p)); })),
            ("up", time(&mut |p| { std::hint::black_box(up(&w, p)); })),
            ("pull", time(&mut |p| { std::hint::black_box(pull(&w, p)); })),
            ("in_ground", time(&mut |p| { std::hint::black_box(in_ground(&w, p)); })),
            ("cells", time(&mut |p| { std::hint::black_box(cells(&w, p).count()); })),
            ("column_height", time(&mut |p| { std::hint::black_box(w.column_height(w.block_at(p))); })),
            ("solid_under", time(&mut |p| { let k = w.block_at(p); std::hint::black_box(w.generated_solid_under(k, 900.0)); })),
            ("edit", time(&mut |p| { std::hint::black_box(w.edit(w.block_at(p))); })),
        ];
        let mut pl = Player::at(at + u * 0.5, tangent(side, u, DVec3::X));
        let t = std::time::Instant::now();
        let steps = 20_000;
        for k in 0..steps {
            let f = (side * if k % 400 < 200 { 1.0 } else { -1.0 }).as_vec3().to_array();
            step(&mut w, &mut pl, &Input { mv: [1.0, 0.0], fwd: f, jump: k % 50 == 0, ..Default::default() }, DT);
        }
        let cold = t.elapsed().as_secs_f64() * 1e9 / steps as f64;
        // the same with the level-0 height tiles round the spawn built, as mesh jobs build them on a client
        let g = w.block_at(at);
        let (tx, ty) = (g.pos.x.div_euclid(crate::world::CS), g.pos.y.div_euclid(crate::world::CS));
        let t = std::time::Instant::now();
        for (dx, dy) in (-2..=2).flat_map(|a| (-2..=2).map(move |c| (a, c))) {
            w.bodies[0].tile(g.face, 0, tx + dx, ty + dy);
        }
        let build = t.elapsed().as_secs_f64() * 1e3 / 25.0;
        let blk = time(&mut |p| { std::hint::black_box(blocked(&w, p)); });
        let mut pl = Player::at(at + u * 0.5, tangent(side, u, DVec3::X));
        let t = std::time::Instant::now();
        for k in 0..steps {
            let f = (side * if k % 400 < 200 { 1.0 } else { -1.0 }).as_vec3().to_array();
            step(&mut w, &mut pl, &Input { mv: [1.0, 0.0], fwd: f, jump: k % 50 == 0, ..Default::default() }, DT);
        }
        println!("baked_step_cost: {ns:?}, a step {cold:.0} ns; with tiles ({build:.2} ms a tile): blocked {blk:.0} ns, a step {:.0} ns", t.elapsed().as_secs_f64() * 1e9 / steps as f64);
    }

    /// On the conformal grid a column near a cube corner is narrower than half an old one; a box past a face edge met
    /// the second column over, so a wall in the first was walked into (review of generation 13).
    #[test]
    fn a_wall_one_column_past_a_seam_near_a_corner_blocks() {
        let mut w = World::with_grid(768, 64, 5, None, None, 1.0, 0);
        let b = w.bodies[0].clone();
        let face = 0;
        // a column at the face's edge whose box reaches over the seam, where the column just over it is not the
        // one the old sample met
        let found = (2..80).find_map(|j| {
            let jf = j as f64 + 0.5;
            let (d_in, d_adj, d_old) = (b.dir(face, 0.5, jf), b.dir(face, -0.02, jf), b.dir(face, -0.5, jf));
            let r = [d_in, d_adj, d_old].map(|d| b.height(d)).into_iter().fold(0.0, f64::max) + 20.0;
            let wide = (b.dir(face, 1.0, jf) - b.dir(face, 0.0, jf)).length() * r;
            let (near, old) = (w.block_at(b.centre + d_adj * r), w.block_at(b.centre + d_old * r));
            ((near.face, near.pos.x, near.pos.y) != (old.face, old.pos.x, old.pos.y) && wide < 0.55).then_some((d_in, near))
        });
        let (d_in, near) = found.expect("a narrow column at a seam near the corner");
        let feet = b.centre + d_in * (b.layer_r(near.pos.z as f64) + 0.05);
        assert!(!blocked(&w, feet), "free in the air before the wall");
        for dz in 0..3 {
            w.set_block(Block { pos: near.pos + glam::IVec3::new(0, 0, dz), ..near }, 3);
        }
        assert!(blocked(&w, feet), "the box reaches over the seam into the wall's column");
    }

    fn world() -> World {
        World::with_grid(256, 32, 1337, None, None, 0.0, 0)
    }

    /// A slide with its cells kept ends where one asking `blocked` anew each time does, to the bit: on open ground, by dug
    /// pits and built walls, cut pieces among them.
    #[test]
    fn a_slide_with_kept_cells_ends_where_the_plain_one_does() {
        let mut w = World::baked(256, 64, 3);
        let b = w.bodies[0].clone();
        let at = b.spawn_point();
        let g = w.block_at(at);
        let mut rng = 1u32;
        let mut r = || {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (rng >> 8) as f64 / (1 << 24) as f64
        };
        let stone = crate::blocks::BLOCKS.id("stone");
        let slab = w.cuts.id(crate::cut::Cut { block: stone, turn: 0, shape: crate::cut::Shape::preset("slab").unwrap() }).unwrap().0;
        for _ in 0..120 {
            let by = |r: &mut dyn FnMut() -> f64, n: f64| (r() * n - n * 0.5).floor() as i32;
            let c = Block { pos: g.pos + glam::IVec3::new(by(&mut r, 12.0), by(&mut r, 12.0), by(&mut r, 6.0)), ..g };
            w.set_block(c, [0, stone, slab][(r() * 3.0) as usize]);
        }
        let (mut stopped, mut free) = (0, 0);
        for _ in 0..20_000 {
            let mut v = || DVec3::new(r() - 0.5, r() - 0.5, r() - 0.5);
            let (from, d) = (at + v() * 10.0, v() * 0.6);
            let (mut kept, mut plain) = (from, from);
            let hit = slide(&w, &mut kept, d);
            if blocked(&w, from + d) {
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..8 {
                    let mid = 0.5 * (lo + hi);
                    if blocked(&w, from + d * mid) { hi = mid } else { lo = mid }
                }
                plain += d * lo;
            } else {
                plain += d;
            }
            assert_eq!((kept, hit), (plain, blocked(&w, from + d)), "from {from} by {d}");
            if hit { stopped += 1 } else { free += 1 }
        }
        assert!(stopped > 1000 && free > 1000, "{stopped} stopped, {free} free");
    }

    /// What rigid bodies add to `blocked` (perf-debt.md): none, 160 far off (a meteorite's ejecta), one 3-cube at the
    /// feet. `cargo test -p engine --profile play blocked_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn blocked_cost() {
        let mut w = world();
        let feet = ground(&w) + DVec3::Y * 0.5;
        let time = |w: &World| {
            let t = std::time::Instant::now();
            let mut n = 0;
            for k in 0..20_000 {
                n += blocked(w, feet + DVec3::X * (k % 7) as f64 * 1e-3) as u32;
            }
            (t.elapsed().as_nanos() as f64 / 20_000.0, n)
        };
        let none = time(&w);
        let (d, c) = (glam::IVec3::ONE, vec![crate::blocks::BLOCKS.id("stone")]);
        for k in 0..160 {
            w.rigid.spawn(d, c.clone(), feet + DVec3::new(40.0 + k as f64, 30.0, 0.0), glam::DQuat::IDENTITY, true);
        }
        let far = time(&w);
        w.rigid.spawn(glam::IVec3::splat(3), vec![crate::blocks::BLOCKS.id("stone"); 27], feet + DVec3::new(2.0, 1.0, 0.0), glam::DQuat::IDENTITY, false);
        let near = time(&w);
        eprintln!("blocked: no bodies {:.0} ns, 160 far {:.0} ns, and one near {:.0} ns ({} {} {})", none.0, far.0, near.0, none.1, far.1, near.1);
    }

    /// Who stands close in a corner of a ship stands free of its walls whichever way the ship turns.
    #[test]
    fn a_turning_ships_walls_do_not_reach_who_stands_by_them() {
        let w = World::new(256, 32, 1);
        let n = glam::IVec3::new(5, 5, 4);
        let stone = BLOCKS.id("stone");
        let wall = |k: i32| k % 5 == 0 || k % 5 == 4 || k / 5 % 5 == 0 || k / 5 % 5 == 4 || k < 25;
        let cells = (0..100).map(|k| if wall(k) { stone } else { crate::blocks::AIR }).collect();
        let mut bodies = crate::rigid::Bodies::default();
        let up = w.bodies[0].spawn;
        let at = w.bodies[0].centre + up * (w.bodies[0].radius + 100.0);
        let id = bodies.spawn(n, cells, at, glam::DQuat::IDENTITY, false);
        let level = glam::DQuat::from_rotation_arc(DVec3::Z, up);
        for k in 0..720 {
            let b = bodies.get_mut(id).unwrap();
            b.rot = level * glam::DQuat::from_rotation_z(k as f64 * 0.5f64.to_radians());
            let feet = b.to_world(DVec3::new(1.32, 3.68, 1.01));
            assert!(!box_in(b, feet, b.rot * DVec3::Z), "turned {} degrees", k as f64 * 0.5);
        }
    }

    #[test]
    fn a_body_carries_who_stands_on_it_unless_the_ground_is_in_the_way() {
        let mut w = world();
        let g = ground(&w);
        let u = up(&w, g);
        let stone = vec![crate::blocks::BLOCKS.id("stone"); 27];
        // a 3 m cube 10 m up, the rider on its top; it moves 0.3 m sideways
        let id = w.rigid.spawn(glam::IVec3::splat(3), stone.clone(), g + u * 11.5, glam::DQuat::IDENTITY, false);
        w.rigid.list.iter_mut().find(|b| b.id == id).unwrap().shape();
        let b = w.rigid.get(id).unwrap().clone();
        let side = tangent(DVec3::X, u, DVec3::Z);
        let on = b.pos + u * 1.5;
        let (feet, look) = (b.to_local(on), b.rot.inverse() * side);
        let mut moved = b.clone();
        moved.pos += side * 0.3;
        let (to, fwd) = carried(&w, &moved, on, feet, look, side).expect("carried");
        assert!((to - (on + side * 0.3)).length() < 1e-9, "{to} against {}", on + side * 0.3);
        assert!(fwd.dot(side) > 0.99);
        // a loose stack (a thing thrown or fallen) takes nobody along (bugs/2026-12-23_13-59-54)
        let l = crate::rigid::Loose { stack: crate::items::Stack::new(crate::blocks::BLOCKS.id("stone"), 1), size: DVec3::splat(0.3), kg: 1.0, wait: (0, 0), mark: 0 };
        assert!(carried(&w, &crate::rigid::Rigid { loose: Some(l), ..moved.clone() }, on, feet, look, side).is_none());
        // not on it: stays
        let off = on + side * 5.0;
        assert!(carried(&w, &moved, off, b.to_local(off), look, side).is_none());
        // a body moved down into the ground leaves the rider where it is
        let mut sunk = b.clone();
        sunk.pos -= u * 14.5;
        assert!(in_ground(&w, sunk.pos + u * 1.5));
        assert!(carried(&w, &sunk, sunk.pos + u * 1.5, feet, look, side).is_none());
    }

    /// Feet position of the surface in the middle of face 2 (+y).
    fn ground(w: &World) -> DVec3 {
        let b = &w.bodies[0];
        // on land: the spawn (the middle of face 2 may be sea)
        let d = b.spawn;
        d * (b.height(d) + 0.6)
    }

    fn run(w: &World, p: &mut Player, inp: &Input, secs: f64) {
        for _ in 0..(secs * 20.0) as usize {
            step(w, p, inp, 0.05);
        }
    }

    #[test]
    fn a_spectator_flies_into_the_ground_and_hangs_where_it_stops() {
        let w = world();
        let g = ground(&w);
        let u = up(&w, g);
        // straight down at 10 m/s for 2 s: 20 m into the rock, where a walker's box would have stopped on the ground
        let mut p = Player::at(g, tangent(DVec3::X, u, DVec3::Z));
        let down = Input { down: true, fly: 10.0, ..Default::default() };
        for _ in 0..120 {
            ghost(&w, &mut p, &down, DT);
        }
        assert!((p.pos - (g - u * 20.0)).length() < 1e-6 && inside(&w, &p), "{} m down", (g - p.pos).dot(u));
        // (the review) a walker given the same input, creative and flying down, stops on the ground: the ghost's is no box
        let mut walker = Player::at(g, tangent(DVec3::X, u, DVec3::Z));
        for _ in 0..120 {
            step(&w, &mut walker, &down, DT);
        }
        assert!(!inside(&w, &walker) && (g - walker.pos).dot(u) < 1.0, "a walker {} m down", (g - walker.pos).dot(u));
        // let go, it does not fall
        let at = p.pos;
        for _ in 0..40 {
            ghost(&w, &mut p, &Input::default(), DT);
        }
        assert_eq!(p.pos, at);
        // forward along the look through a hill: as far as the speed says
        let ahead = Input { mv: [1.0, 0.0], fly: 5.0, ..Default::default() };
        ghost(&w, &mut p, &ahead, DT);
        assert!(((p.pos - at).length() - 5.0 * DT).abs() < 1e-9);
    }

    #[test]
    fn a_spectator_stops_over_the_core_however_long_it_dives() {
        // (the review) the soak's spectator bots dove 30 % of their ticks: under the grid's bottom layer the
        // world has no cells, so a ghost is held over it
        let w = world();
        let b = &w.bodies[0];
        let g = ground(&w);
        let mut p = Player::at(g, tangent(DVec3::X, up(&w, g), DVec3::Z));
        let down = Input { down: true, fly: FLY_MAX as f32, ..Default::default() };
        for _ in 0..600 {
            ghost(&w, &mut p, &down, DT);
            assert!((p.pos - b.centre).length() >= b.r0 + GHOST_FLOOR - 1e-6, "{} under r0", b.r0 - (p.pos - b.centre).length());
        }
    }

    #[test]
    fn a_spectator_s_step_at_the_input_s_time_agrees_across_a_frame_crossing() {
        // (the review) out of a frame where a ghost lands depends on where the bodies are: the client and the server
        // step it at the input's time, whatever their own clocks say, or a fast one is corrected by metres
        let w0 = world();
        let soi = w0.soi(0);
        let out = DVec3::X;
        let start = w0.bodies[0].centre + out * (1.5 * soi - 5.0);
        let inp = Input { jump: true, fly: FLY_MAX as f32, t: 1000.0, ..Default::default() };
        let (mut a, mut b) = (world(), world());
        (a.time, b.time) = (1000.0, 1060.0);
        let (mut pa, mut pb) = (Player::at(start, DVec3::Y), Player::at(start, DVec3::Y));
        for _ in 0..3 {
            ghost_at(&mut a, &mut pa, &inp, DT);
            ghost_at(&mut b, &mut pb, &inp, DT);
        }
        assert_ne!(a.frame_at(pa.pos), 0, "the ghost left the home's frame");
        assert!((pa.pos - pb.pos).length() < 0.01, "{} m apart", (pa.pos - pb.pos).length());
        assert_eq!((a.time, b.time), (1000.0, 1060.0), "the clocks put back");
    }

    #[test]
    fn flight_reaches_ten_km_a_second_and_a_dive_at_it_still_lands() {
        // bug 2026-11-12_20-56-50: "make flying go up to 10.000 m/s"
        let w = world();
        let g = ground(&w);
        let u = up(&w, g);
        let start = g + u * 3000.0;
        let mut p = Player::at(start, tangent(DVec3::X, u, DVec3::Z));
        let inp = Input { fly: 10_000.0, down: true, ..Default::default() };
        step(&w, &mut p, &inp, DT);
        // far over the highest layer the step is one move, and the same move the substeps would make
        assert!(((start - p.pos).length() - 10_000.0 * DT).abs() < 1e-6, "{} m", (start - p.pos).length());
        for _ in 0..60 {
            step(&w, &mut p, &inp, DT);
        }
        assert!(!inside(&w, &p) && p.on_ground, "through the ground: {} m from it", (p.pos - g).length());
        assert!((p.pos - g).length() < 2.0, "{} m from the ground", (p.pos - g).length());
    }

    #[test]
    fn flight_holds_still_rises_moves_at_its_speed_and_collides() {
        let w = world();
        let start = ground(&w) + up(&w, ground(&w)) * 20.0;
        let u = up(&w, start);
        let fwd = tangent(DVec3::X, u, DVec3::Z);
        let mut p = Player::at(start, fwd);
        let f = fwd.as_vec3().to_array();
        let hover = Input { fwd: f, fly: 30.0, ..Default::default() };
        run(&w, &mut p, &hover, 2.0);
        assert!(p.pos.distance(start) < 1e-9, "no gravity: {}", p.pos.distance(start));
        run(&w, &mut p, &Input { jump: true, ..hover }, 1.0);
        assert!(((p.pos - start).dot(u) - 30.0).abs() < 0.01, "rises at its speed");
        let at = p.pos;
        run(&w, &mut p, &Input { mv: [1.0, 0.0], ..hover }, 1.0);
        assert!((p.pos.distance(at) - 30.0).abs() < 0.5, "{}", p.pos.distance(at));
        // down into the ground: stops on it, outside the blocks
        run(&w, &mut p, &Input { down: true, ..hover }, 4.0);
        assert!(!inside(&w, &p) && p.on_ground, "landed");
        let fast = Input { fly: 1e9, ..hover };
        assert!(sane(&fast) && !sane(&Input { fly: f32::NAN, ..hover }));
    }

    #[test]
    fn the_look_stays_level_and_the_flight_straight_out_of_the_planets_frame() {
        // bug 2026-11-10_19-46-22: flying out at 1000 m/s, a frame's later steps looked the old frame's way and
        // the player fell back in and out of the planet's sphere of influence. A client frame takes a few steps
        // with one input; its turn goes with the first. The clock as the developer's save had it.
        let mut w = world();
        w.time = 239084231911.3;
        // 1 km up the 88 m test planet: a step bends up by under a degree, as at 7 km over the real one
        let start = ground(&w) + up(&w, ground(&w)) * 1000.0;
        let mut p = Player::at(start, tangent(DVec3::X, up(&w, start), DVec3::Z));
        let inp = Input { mv: [1.0, 0.0], jump: true, fly: 1000.0, ..Default::default() };
        let from_planet = |w: &World, p: &Player| (w.to_inertial(p.pos) - w.pose(0, w.time).centre).length();
        let (mut last, mut frames, mut left) = (from_planet(&w, &p), 0, false);
        while frames < 400 {
            for k in 0..3 {
                let inp = Input { turn: if k == 0 { 0.01 } else { 0.0 }, ..inp };
                let (was, was_up) = (p.fwd, p.body_up(up(&w, p.pos)));
                let f = w.frame_at(p.pos);
                step(&w, &mut p, &inp, DT);
                w.time += DT;
                let r = from_planet(&w, &p);
                assert!(r > last, "frame {frames} step {k}: back towards the planet, {last:.1} -> {r:.1} m");
                // held upright near the planet; past NEAR the body keeps its own way (ADR 0024)
                if w.altitude(p.pos) < NEAR - 50.0 {
                    assert!(p.fwd.dot(up(&w, p.pos)).abs() < 0.02, "the look leaves the horizon: {}", p.fwd.dot(up(&w, p.pos)));
                }
                if w.frame_at(p.pos) == f {
                    assert!(was.angle_between(p.fwd) < 0.03, "the look jumps {:.1} degrees", was.angle_between(p.fwd).to_degrees());
                    assert!(was_up.angle_between(p.up) < 0.03, "the body's up jumps {:.1} degrees", was_up.angle_between(p.up).to_degrees());
                }
                left |= w.frame_at(p.pos) == crate::world::INERTIAL;
                last = r;
            }
            frames += 1;
        }
        assert!(left, "out of the planet's frame at {last:.0} m");
    }

    #[test]
    fn gravity_is_the_same_from_either_frame_at_the_hand_over() {
        // bugs 2026-11-10_19-46-22, 20-44-48: down flipped where the frame changed; now every body pulls, in
        // whichever frame the place is written
        let mut w = world();
        w.time = 239084231911.3;
        let (c, soi) = (w.pose(0, w.time).centre, w.soi(0));
        for k in 0..50 {
            let dir = DVec3::new(1.0, 0.3 + k as f64 * 0.05, -0.2).normalize();
            let x = c + dir * soi * (0.9 + k as f64 * 0.01);
            let near = w.pose(0, w.time).rot * w.gravity(w.from_inertial(0, x));
            let far = w.gravity(w.from_inertial(crate::world::INERTIAL, x));
            assert!((near - far).length() < 1e-9 * far.length().max(1e-6), "{near} against {far}");
        }
        // about G on the ground, the square of the distance less far out
        let g = ground(&w);
        assert!((w.gravity(g).length() - G).abs() < 0.05 * G && w.gravity(g).dot(up(&w, g)) < 0.0);
        let r = w.bodies[0].radius;
        assert!((w.gravity(g.normalize() * r * 2.0).length() - G / 4.0).abs() < 0.01);
    }

    #[test]
    fn a_tilted_body_is_righted_as_it_falls_and_lands_upright() {
        let w = world();
        let g0 = ground(&w);
        let u = up(&w, g0);
        let mut p = Player::at(g0 + u * 300.0, tangent(DVec3::X, u, DVec3::Z));
        p.up = -u; // upside down
        // (from the angle it starts at: the pull 300 m up is a hair off the ground's up)
        let mut last = p.up.angle_between(up(&w, p.pos));
        for _ in 0..60 * 60 {
            step(&w, &mut p, &Input::default(), DT);
            let a = p.up.angle_between(up(&w, p.pos));
            assert!(a <= last + 1e-6 && last - a <= HOLD * DT + 1e-6, "turned {:.3} rad in a step", last - a);
            last = a;
            if p.on_ground {
                break;
            }
        }
        assert!(p.on_ground, "landed");
        step(&w, &mut p, &Input::default(), DT);
        assert!(p.up.angle_between(up(&w, p.pos)) < 1e-9 && p.fwd.dot(p.up).abs() < 1e-9, "upright on the ground");
        assert!(!free(&w, &p, false));
    }

    /// Bug 2026-11-21_18-02-54 (mining down on a moon with weak gravity flips the screen each block fallen): on the
    /// giant's icy moon, under FREE_G, looking down a shaft folds the head's pitch into the body (frame/eye.rs) whenever
    /// `free` says so, and the landing rights the body; the look must not swing on any step.
    #[test]
    fn looking_down_a_shaft_on_a_weak_moon_the_look_holds_through_each_drop() {
        let mut w = World::with_grid(1536, crate::bodies::moon_columns(1536), 1, None, None, 0.0, 7);
        let bi = crate::bodies::find("callisto").unwrap();
        let land = |w: &World, p: &mut Player| {
            for _ in 0..600 {
                step(w, p, &Input::default(), DT);
                if p.on_ground {
                    return;
                }
            }
            panic!("never landed");
        };
        let top = w.bodies[bi].centre + DVec3::Y * (w.bodies[bi].height(DVec3::Y) + 1.0);
        let u = up(&w, top);
        let mut p = Player::at(top, tangent(DVec3::X, u, DVec3::Z));
        land(&w, &mut p);
        // stood in the middle of a column, so the dug block is the only one under the box
        let b0 = w.block_at(p.pos - u * 0.5);
        p = Player::at(w.block_centre(b0) + u * 0.6, p.fwd);
        land(&w, &mut p);
        let g = pull(&w, p.pos).1;
        assert!(g < FREE_G, "the report's case is a pull under FREE_G: {g}");
        // the client's look as frame.rs draws it: the body's look turned by the head's pitch over its horizon
        let look = |p: &Player, pitch: f64| {
            let up = p.body_up(u);
            DQuat::from_axis_angle(p.fwd.cross(up).normalize(), pitch) * p.fwd
        };
        let (mut pitch, mut tilt) = (-1.5f64, 0.0f64);
        let mut last = look(&p, pitch);
        for k in 0..4 {
            w.set_block(w.block_at(p.pos - up(&w, p.pos) * 0.5), 0);
            for _ in 0..240 {
                if free(&w, &p, false) {
                    tilt += std::mem::take(&mut pitch);
                }
                let inp = Input { pitch: pitch as f32, tilt: std::mem::take(&mut tilt) as f32, ..Default::default() };
                step(&w, &mut p, &inp, DT);
                let now = look(&p, pitch);
                assert!(now.angle_between(last) < 0.05, "drop {k}: the look swung {:.1} degrees in one step", now.angle_between(last).to_degrees());
                last = now;
            }
            assert!(p.on_ground, "drop {k}: landed");
        }
    }

    #[test]
    fn deep_space_lets_the_body_loop_and_roll() {
        let mut w = world();
        w.time = 239084231911.3;
        let x = w.pose(0, w.time).centre + DVec3::new(0.3, 1.0, 0.2).normalize() * w.soi(0) * 3.0;
        let (pos, f) = w.locate(x);
        assert_eq!(f, crate::world::INERTIAL);
        let u = up(&w, pos);
        let mut p = Player::at(pos, tangent(DVec3::X, u, DVec3::Z));
        p.up = u;
        assert!(free(&w, &p, false) && free(&w, &p, true), "free out here");
        let (f0, u0) = (p.fwd, p.up);
        let tilt = Input { tilt: std::f32::consts::FRAC_PI_2, fly: 1.0, ..Default::default() };
        step(&w, &mut p, &tilt, DT);
        assert!(p.fwd.angle_between(u0) < 1e-3, "a quarter turn up looks where up was");
        for _ in 0..3 {
            step(&w, &mut p, &tilt, DT);
        }
        assert!(p.fwd.angle_between(f0) < 1e-3 && p.up.angle_between(u0) < 1e-3, "a whole loop over the top");
        step(&w, &mut p, &Input { roll: std::f32::consts::PI, fly: 1.0, ..Default::default() }, DT);
        assert!(p.up.angle_between(-u0) < 1e-3 && p.fwd.angle_between(f0) < 1e-3, "rolled upside down");
    }

    #[test]
    fn falls_and_lands_on_the_surface() {
        let w = world();
        let start = ground(&w);
        let up = up(&w, start);
        let mut p = Player::at(start + up * 3.0, DVec3::X);
        run(&w, &mut p, &Input::default(), 3.0);
        assert!(p.on_ground);
        assert!(p.vel.dot(up).abs() < 1e-9);
        let below = w.block(w.block_at(p.pos - up * 0.01));
        let at = w.block(w.block_at(p.pos + up * 0.05));
        assert!(below != 0 && at == 0, "feet rest on a block: below {below}, at {at}");
    }

    /// Dropped into the sea, a player floats with the head out, and swims up with jump held.
    #[test]
    fn floats_in_the_sea_and_swims_up() {
        let w = World::with_grid(1536, 32, 1, None, None, 0.0, 0);
        let b = &w.bodies[0];
        let (i, j) = (0..b.n).step_by(3).flat_map(|i| (0..b.n).step_by(3).map(move |j| (i, j))).find(|&(i, j)| b.height(b.dir(2, i as f64 + 0.5, j as f64 + 0.5)) < b.radius - 8.0).unwrap();
        let d = b.dir(2, i as f64 + 0.5, j as f64 + 0.5);
        let sea = b.radius - crate::world::SEA_DEPTH;
        let mut p = Player::at(d * (sea - 1.0), DVec3::X);
        run(&w, &mut p, &Input::default(), 10.0);
        // (the sea's top sits in a layer, up to a block from its nominal depth)
        let under = w.water_surface(p.pos).expect("in the water") - p.pos.length();
        assert!(!p.on_ground && under > 1.0 && under < 1.6, "feet {under} m under the surface");
        let mut q = Player::at(d * (sea - 3.5), DVec3::X);
        step(&w, &mut q, &Input { jump: true, ..Default::default() }, 0.5);
        run(&w, &mut q, &Input { jump: true, ..Default::default() }, 1.0);
        assert!(sea - q.pos.length() < 2.0, "swam up to {} m under", sea - q.pos.length());
    }

    /// A pit 3 x 3 columns and 4 deep at the spawn holding fluid `kind` 3 blocks deep (stored, poured), and its
    /// middle column's direction and fluid surface's radius.
    fn pit(kind: u8) -> (World, DVec3, f64) {
        let mut w = world();
        let b = w.bodies[0].clone();
        let (f, i, j) = b.locate(b.spawn);
        let (f, i, j) = (f as u8, i as i32, j as i32);
        let top = b.first_air(b.col_height(f, i, j));
        let z0 = top - 4;
        for (di, dj, z) in (-1..=1).flat_map(|di| (-1..=1).flat_map(move |dj| (z0..top + 2).map(move |z| (di, dj, z)))) {
            w.set_block(crate::world::Block { body: 0, face: f, pos: glam::IVec3::new(i + di, j + dj, z) }, crate::blocks::AIR);
        }
        {
            let World { bodies, edits, water, time, .. } = &mut w;
            let g = crate::world::Solid::at(bodies, edits, *time);
            for (di, dj) in (-1..=1).flat_map(|di| (-1..=1).map(move |dj| (di, dj))) {
                assert!(water.pour_kind(&g, crate::liquid::Col::new(0, f, i + di, j + dj), z0, 3 * crate::liquid::U, kind));
            }
        }
        let d = b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5);
        let r = b.layer_r(z0 as f64 + 3.0);
        (w, d, r)
    }

    /// A body floats by Archimedes (lava basics, draft): it sinks until the share under is its density over the fluid's
    /// (FLOAT in water, FLOAT times 1000 / 2600 in lava); it does not sink to a lava pit's floor.
    #[test]
    fn a_body_floats_higher_in_lava_than_in_water_by_the_densities() {
        let rows = crate::fluids::FLUIDS.now();
        let lava = rows.kind("lava").unwrap();
        let under = |kind: u8| {
            let (w, d, r) = pit(kind);
            let mut p = Player::at(w.bodies[0].centre + d * (r - 0.5), DVec3::X);
            run(&w, &mut p, &Input::default(), 15.0);
            assert!(!p.on_ground, "kind {kind}: on the pit's floor");
            r - (p.pos - w.bodies[0].centre).length()
        };
        let (water, molten) = (under(crate::fluids::WATER), under(lava));
        let want = water * rows.rows[0].density as f64 / rows.get(lava).density as f64;
        assert!((water - FLOAT * HEIGHT).abs() < 0.05, "{water} m under in water");
        assert!((molten - want).abs() < 0.05, "{molten} m under in lava, want {want}");
    }

    /// Buoyancy is the weight of what is put aside, so the pull divides out: where it is a quarter, a body floats as
    /// deep as at Terra's.
    #[test]
    fn a_body_floats_as_deep_where_the_pull_is_weak() {
        let (mut w, d, r) = pit(crate::fluids::WATER);
        w.body_mut(0).interior.surface_g *= 0.25;
        let mut p = Player::at(w.bodies[0].centre + d * (r - 0.5), DVec3::X);
        run(&w, &mut p, &Input::default(), 15.0);
        let under = r - (p.pos - w.bodies[0].centre).length();
        assert!((under - FLOAT * HEIGHT).abs() < 0.05, "{under} m under");
    }

    /// Water carries a body as it did before fluids had densities, to the bit (client prediction and the server
    /// share `step`; recordings replay): a drop, a float, a jump, a swim and a dive in a pit of stored water, hashed.
    #[test]
    fn a_body_in_water_moves_as_before_to_the_bit() {
        let (w, d, r) = pit(crate::fluids::WATER);
        let mut p = Player::at(w.bodies[0].centre + d * (r + 1.0), DVec3::X);
        let mut h = crate::world::FNV0;
        let script = [(Input::default(), 4.0), (Input { jump: true, ..Default::default() }, 1.0), (Input { mv: [0.3, 1.0], ..Default::default() }, 1.0), (Input { down: true, ..Default::default() }, 1.5), (Input { mv: [0.0, 1.0], sprint: true, ..Default::default() }, 1.0)];
        for (inp, secs) in &script {
            for _ in 0..(secs / DT) as usize {
                step(&w, &mut p, inp, DT);
                h = p.pos.to_array().iter().chain(&p.vel.to_array()).fold(h, |h, x| crate::world::fnv(h, &x.to_le_bytes()));
            }
        }
        // the hash of the trace before fluid densities (main at 791a5003: 17861800262558682817), since the swim
        // against the pit's wall slides along it (bug 2026-11-25_20-05-44), and buoyancy is the local pull's (2026-12-07;
        // 5345746378952772843 before), and a body under water swims off the bed (ADR 0459; 10693999876648138494 before)
        assert_eq!(h, 1107851208865067764, "the water's trace");
    }

    #[test]
    fn jumps_about_a_metre_and_lands() {
        let w = world();
        let mut p = Player::at(ground(&w) + up(&w, ground(&w)) * 3.0, DVec3::X);
        run(&w, &mut p, &Input::default(), 3.0);
        let floor = p.pos;
        let up = up(&w, floor);
        step(&w, &mut p, &Input { jump: true, ..Default::default() }, 0.05);
        let mut peak: f64 = 0.0;
        for _ in 0..40 {
            step(&w, &mut p, &Input::default(), 0.05);
            peak = peak.max((p.pos - floor).dot(up));
        }
        assert!(peak > 0.9 && peak < 1.5, "peak {peak}");
        assert!(p.on_ground && (p.pos - floor).length() < 0.01);
    }

    /// The highest a jump at the client's step lifts the feet, standing at `floor` direction `d` of body `bi`.
    fn peak(w: &World, bi: usize) -> (f64, f64) {
        let b = &w.bodies[bi];
        let d = if bi == 0 { b.spawn } else { DVec3::Y };
        let mut p = Player::at(b.centre + d * (b.height(d) + 3.0), DVec3::X);
        for _ in 0..240 {
            step(w, &mut p, &Input::default(), DT);
        }
        assert!(p.on_ground);
        let (floor, (up, g)) = (p.pos, pull(w, p.pos));
        step(w, &mut p, &Input { jump: true, ..Default::default() }, DT);
        let mut top: f64 = 0.0;
        for _ in 0..600 {
            step(w, &mut p, &Input::default(), DT);
            top = top.max((p.pos - floor).dot(up));
        }
        assert!(p.on_ground);
        (top, g)
    }

    /// Bug 2026-11-11_13-08-58 (ADR 0037): on Terra a jump tops out at 1.25 blocks; the same push on a
    /// smaller body, with less gravity, goes higher.
    #[test]
    fn a_jump_is_a_block_and_a_quarter_on_terra_and_higher_on_luna() {
        let w = World::with_grid(6144, crate::bodies::moon_columns(6144), 1337, None, None, 0.0, 0);
        let (h, g) = peak(&w, 0);
        // at the spawn the ground is a little off sea level, so the pull is a little off G
        let want = 1.25 * G / g;
        assert!((h - want).abs() < 0.015 && (h - 1.25).abs() < 0.05, "{h} m against {want} (pull {g})");
        let (hl, gl) = peak(&w, 1);
        eprintln!("Terra: {h:.3} m at {g:.3} m/s^2; Luna: {hl:.2} m at {gl:.3} m/s^2");
        assert!(gl < G / 3.0 && hl > 4.0 && (hl * gl / (h * g) - 1.0).abs() < 0.03, "Luna: {hl} m at {gl}");
    }

    /// Terra pulls twice as hard as the Earth (the developer, 2026-11-15: the Earth's felt floaty): a jump is
    /// still a block and a quarter, over in 0.71 s instead of 1.0 s.
    #[test]
    fn terra_pulls_twice_the_earths_and_a_jump_is_quicker() {
        assert!((G - 2.0 * 9.81).abs() < 1e-9, "{G}");
        let w = World::with_grid(6144, crate::bodies::moon_columns(6144), 1337, None, None, 0.0, 0);
        let b = &w.bodies[0];
        let mut p = Player::at(b.centre + b.spawn * (b.height(b.spawn) + 3.0), DVec3::X);
        for _ in 0..240 {
            step(&w, &mut p, &Input::default(), DT);
        }
        step(&w, &mut p, &Input { jump: true, ..Default::default() }, DT);
        let mut steps = 1;
        while !p.on_ground && steps < 600 {
            step(&w, &mut p, &Input::default(), DT);
            steps += 1;
        }
        let air = steps as f64 * DT;
        assert!((air - 0.71).abs() < 0.04, "{air} s in the air");
    }

    /// Gravity (ADR 0037, 0041): G at Terra's sea level whatever its size, its radius over
    /// Terra's on another body, weaker deeper in by the radius (ADR 0152), and the square of the distance less out.
    #[test]
    fn gravity_scales_with_the_body_and_falls_towards_the_core() {
        for (n, m) in [(6144, 256), (768, 32)] {
            let w = World::with_grid(n, m, 1, None, None, 0.0, 0);
            let (t, l) = (&w.bodies[0], &w.bodies[1]);
            let at = |b: &crate::world::Body, r: f64| w.gravity(b.centre + DVec3::Y * r).length();
            assert!((at(t, t.radius) - G).abs() < 1e-3, "{}", at(t, t.radius));
            let gl = G * l.radius / t.radius;
            assert!((at(l, l.radius) - gl).abs() < 0.02 * gl, "{} against {gl}", at(l, l.radius));
            for b in [t, l] {
                let s = at(b, b.radius);
                assert!(at(b, b.radius * 0.98) > s && (at(b, b.radius * 0.5) - s * 0.8027).abs() < 0.01 * s, "{} {} {s}", at(b, b.radius * 0.98), at(b, b.radius * 0.5));
            }
            // (out from Luna the planet's pull comes back in, so only Terra shows the plain square law)
            assert!((at(t, t.radius * 2.0) - G / 4.0).abs() < 0.01 * G);
        }
    }

    /// A ledge one block high stops a walk; a jump clears it (ADR 0033: no step-up on 1 m blocks).
    #[test]
    fn a_block_high_ledge_needs_a_jump() {
        let mut w = world();
        let b0 = w.block_at(ground(&w) - up(&w, ground(&w)) * 0.5);
        let at = |dx: i32, dy: i32, dz: i32| Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 };
        // a floor, clear above, and a wall one block high across it three blocks ahead
        for dx in -3..=7 {
            for dy in -3..=3 {
                w.set_block(at(dx, dy, 0), 3);
                for dz in 1..=5 {
                    w.set_block(at(dx, dy, dz), if dz == 1 && dx == 3 { 3 } else { 0 });
                }
            }
        }
        let start = w.block_centre(b0);
        let u = up(&w, start);
        let dir = (w.block_centre(at(1, 0, 0)) - start).reject_from(u).normalize();
        let f = dir.as_vec3().to_array();
        let mut p = Player::at(start + u * 0.6, dir);
        run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 1.0);
        let walk = Input { mv: [1.0, 0.0], fwd: f, ..Default::default() };
        run(&w, &mut p, &walk, 3.0);
        let along = |p: &Player| (p.pos - start).dot(dir);
        assert!(p.on_ground && along(&p) > 1.5 && along(&p) < 2.5, "the ledge stops the walk, at {} m", along(&p));
        // auto jump (the settings): the ledge in the way is seen and jumped, flat ground is not
        let mut q = p.clone();
        assert!(ledge_ahead(&w, &q), "the ledge is seen");
        let mut hops = 0;
        for _ in 0..40 {
            let jump = ledge_ahead(&w, &q);
            hops += (jump && q.on_ground) as i32;
            step(&w, &mut q, &Input { jump, ..walk }, 0.05);
        }
        assert!(along(&q) > 4.0 && hops <= 2, "auto jump clears it: {} m along, {hops} hops", along(&q));
        run(&w, &mut p, &Input { jump: true, ..walk }, 1.0);
        assert!(along(&p) > 4.0, "a jump clears it: {} m along", along(&p));
    }

    /// ADR 0419: a fence a block high in the way is no ledge (what an animal hops, and the auto jump): the walk
    /// stops at it; the same wall of planks is hopped; an open gate in the fence is walked through.
    #[test]
    fn a_fence_is_not_hopped_and_an_open_gate_is_walked_through() {
        let id = |n: &str| crate::blocks::BLOCKS.id(n);
        let walked = |wall: u16, gap: u16| {
            let mut w = world();
            let b0 = w.block_at(ground(&w) - up(&w, ground(&w)) * 0.5);
            let at = |dx: i32, dy: i32, dz: i32| Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 };
            for dx in -3..=7 {
                for dy in -3..=3 {
                    w.set_block(at(dx, dy, 0), 3);
                    for dz in 1..=5 {
                        w.set_block(at(dx, dy, dz), if dz == 1 && dx == 3 { if dy == 0 { gap } else { wall } } else { 0 });
                    }
                }
            }
            let start = w.block_centre(b0);
            let u = up(&w, start);
            let dir = (w.block_centre(at(1, 0, 0)) - start).reject_from(u).normalize();
            let f = dir.as_vec3().to_array();
            let mut p = Player::at(start + u * 0.6, dir);
            run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 1.0);
            for _ in 0..80 {
                let jump = ledge_ahead(&w, &p);
                step(&w, &mut p, &Input { mv: [1.0, 0.0], fwd: f, jump, ..Default::default() }, 0.05);
            }
            (p.pos - start).dot(dir)
        };
        let (fence, gate, open) = (id("wooden fence"), id("wooden gate 1"), id("open wooden gate 1"));
        assert!(walked(id("planks"), id("planks")) > 4.0, "a wall of planks is hopped");
        let (shut, through) = (walked(fence, gate), walked(fence, open));
        assert!(shut > 1.5 && shut < 2.5, "the fence and its shut gate stop the walk, at {shut} m");
        assert!(through > 4.0, "the open gate is walked through: {through} m");
    }

    /// Crouch (the down key walking, ADR 0307): the walk at `CROUCH` of its speed, and the edge
    /// of a two-block drop holds it, straight at it or at a slant; standing, the same walk goes over.
    #[test]
    fn a_crouch_walks_slower_and_does_not_walk_off_an_edge() {
        let mut w = world();
        let b0 = w.block_at(ground(&w) - up(&w, ground(&w)) * 0.5);
        let at = |dx: i32, dy: i32, dz: i32| Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 };
        // a floor to two blocks ahead, then a drop of two blocks
        for dx in -3..=7 {
            for dy in -3..=3 {
                for dz in -2..=5 {
                    let floor = dz == -2 || dz == 0 && dx <= 1;
                    w.set_block(at(dx, dy, dz), if floor { 3 } else { 0 });
                }
            }
        }
        let start = w.block_centre(b0);
        let u = up(&w, start);
        let dir = (w.block_centre(at(1, 0, 0)) - start).reject_from(u).normalize();
        let f = dir.as_vec3().to_array();
        let along = |p: &Player| (p.pos - start).dot(dir);
        for slant in [0.0f32, 0.5] {
            let mut p = Player::at(start + u * 0.6, dir);
            run(&w, &mut p, &Input { fwd: f, down: true, ..Default::default() }, 1.0);
            let crouch = Input { mv: [1.0, slant], fwd: f, down: true, sprint: true, ..Default::default() };
            let s = along(&p);
            run(&w, &mut p, &crouch, 0.5);
            if slant == 0.0 {
                assert!(((along(&p) - s) / 0.5 - WALK * CROUCH).abs() < 0.1, "a crouch walks at {} m/s", (along(&p) - s) / 0.5);
            }
            run(&w, &mut p, &crouch, 4.0);
            let h = (p.pos - start).dot(u);
            assert!(p.on_ground && h > 0.0 && along(&p) > 1.3 && along(&p) < 2.0 + WIDTH * 0.5, "the edge holds a crouch ({slant}): {} m along, {h} m up", along(&p));
            run(&w, &mut p, &Input { down: false, ..crouch }, 2.0);
            assert!((p.pos - start).dot(u) < -1.0, "standing, the walk goes over the edge ({slant})");
        }
    }

    /// A ladder (ADR 0307): forward climbs it to the top of its wall; on it, no key holds still; down takes it to the
    /// ground; jump climbs too.
    #[test]
    fn a_ladder_is_climbed_held_on_and_climbed_down() {
        let mut w = world();
        let b0 = w.block_at(ground(&w) - up(&w, ground(&w)) * 0.5);
        let at = |dx: i32, dy: i32, dz: i32| Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 };
        let ladder = crate::blocks::BLOCKS.id("ladder");
        // a floor, a wall four blocks high three blocks ahead, a ladder up its face (its turn 0 faces +i: the wall)
        for dx in -3..=7 {
            for dy in -3..=3 {
                for dz in 0..=8 {
                    let id = if dz == 0 || dx >= 3 && dz <= 4 { 3 } else if dx == 2 && dy == 0 && dz <= 4 { ladder } else { 0 };
                    w.set_block(at(dx, dy, dz), id);
                }
            }
        }
        let start = w.block_centre(b0);
        let u = up(&w, start);
        let dir = (w.block_centre(at(1, 0, 0)) - start).reject_from(u).normalize();
        let f = dir.as_vec3().to_array();
        let h = |p: &Player| (p.pos - start).dot(u) - 0.5;
        let mut p = Player::at(start + u * 0.6, dir);
        run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 0.5);
        let walk = Input { mv: [1.0, 0.0], fwd: f, ..Default::default() };
        run(&w, &mut p, &walk, 1.2);
        assert!(h(&p) > 0.5, "forward into the ladder climbs: {} m up", h(&p));
        let mid = h(&p);
        run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 2.0);
        assert!((h(&p) - mid).abs() < 0.05, "held still on it: {mid} m then {} m", h(&p));
        run(&w, &mut p, &Input { fwd: f, down: true, ..Default::default() }, 4.0);
        assert!(h(&p).abs() < 0.05 && p.on_ground, "the down key takes it down: {} m", h(&p));
        run(&w, &mut p, &Input { jump: true, ..walk }, 1.0);
        assert!(h(&p) > 1.0, "a jump climbs too: {} m", h(&p));
        run(&w, &mut p, &walk, 1.6);
        run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 0.5);
        // (the wall's top measured where the ape stands: the small test planet curves)
        let top = (w.block_centre(w.block_at(p.pos - u * 0.5)) - start).dot(u);
        assert!(p.on_ground && (h(&p) - top).abs() < 0.05 && top > 3.9 && (p.pos - start).dot(dir) > 2.6, "over the top onto the wall: {} m up, its top {top}, {} m along, on the ground {}", h(&p), (p.pos - start).dot(dir), p.on_ground);
    }

    /// A walk or a flight into a wall at a slant slides along it, never stops dead nor lodges in it (bug
    /// 2026-11-25_20-05-44): the move is met along the grid's own axes, not the look's.
    #[test]
    fn a_slanted_walk_or_flight_into_a_wall_slides_along_it() {
        let mut w = World::with_grid(6144, 256, 1337, None, None, 0.0, 0);
        let d = w.bodies[0].spawn;
        let b0 = w.block_at(w.bodies[0].centre + d * (w.bodies[0].height(d) - 0.5));
        let at = |dx: i32, dy: i32| Block { pos: b0.pos + glam::IVec3::new(dx, dy, 0), ..b0 };
        // a floor, and a wall three high across it two blocks ahead (along i), open along j
        for dx in -3..=6 {
            for dy in -10..=10 {
                for dz in 0..=6 {
                    w.set_block(Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 }, if dz == 0 || dx == 2 && dz <= 3 { 3 } else { 0 });
                }
            }
        }
        let start = w.block_centre(b0);
        let u = up(&w, start);
        let ahead = (w.block_centre(at(1, 0)) - start).reject_from(u).normalize();
        let side = (w.block_centre(at(0, 1)) - start).reject_from(u).normalize();
        for (fly, look) in [(0.0, 40.0f64), (0.0, 60.0), (4.3, 45.0)] {
            let dir = (ahead * look.to_radians().cos() + side * look.to_radians().sin()).normalize();
            let f = dir.as_vec3().to_array();
            let mut p = Player::at(start + u * 0.6, dir);
            run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 1.0);
            let inp = Input { mv: [1.0, 0.0], fwd: f, fly, ..Default::default() };
            for _ in 0..(2.0 / DT) as usize {
                step(&w, &mut p, &inp, DT);
                assert!(!inside(&w, &p), "fly {fly}, {look} degrees: inside the wall at {:?}", p.pos);
            }
            let (on, along) = ((p.pos - start).dot(ahead), (p.pos - start).dot(side));
            assert!(on > 1.0 && on < 1.45, "fly {fly}, {look} degrees: at the wall, {on} m");
            assert!(along > 4.0, "fly {fly}, {look} degrees: slid along the wall {along} m");
        }
    }

    /// A level floor never stops a walk, whichever way it goes: the pull's up is a hair off the grid's
    /// (the other body tilts it), so a level move can point into the floor (found in play, ADR 0033).
    #[test]
    fn a_level_floor_is_walked_every_way() {
        let mut w = World::with_grid(6144, 256, 1337, None, None, 0.0, 0);
        let d = w.bodies[0].spawn;
        let b0 = w.block_at(w.bodies[0].centre + d * (w.bodies[0].height(d) - 0.5));
        for dx in -8..=8 {
            for dy in -8..=8 {
                for dz in 0..=5 {
                    w.set_block(Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 }, if dz == 0 { 3 } else { 0 });
                }
            }
        }
        let start = w.block_centre(b0);
        let u = up(&w, start);
        for k in 0..8 {
            let a = k as f64 * std::f64::consts::FRAC_PI_4;
            let dir = tangent(DVec3::X, u, DVec3::Z);
            let dir = dir * a.cos() + dir.cross(u) * a.sin();
            let mut p = Player::at(start + u * 0.6, dir);
            let f = dir.as_vec3().to_array();
            run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 1.0);
            run(&w, &mut p, &Input { mv: [1.0, 0.0], fwd: f, ..Default::default() }, 1.0);
            let moved = (p.pos - start).reject_from(u).length();
            assert!(moved > 3.5, "walked {moved} m in 1 s, way {k}");
        }
    }

    /// Bug 2026-11-11_12-59-49 ("stuck on nothing", a room dug 6 m down): a room two blocks high is walked every way,
    /// where the grid's up and the pull's lie further apart.
    #[test]
    fn a_dug_room_is_walked_every_way() {
        let mut w = World::with_grid(6144, 256, 1337, None, None, 0.0, 0);
        for d in [w.bodies[0].spawn, (w.bodies[0].spawn + DVec3::new(0.4, 0.1, 0.3)).normalize()] {
            let b0 = w.block_at(w.bodies[0].centre + d * (w.bodies[0].height(d) - 6.5));
            for dx in -5..=5 {
                for dy in -5..=5 {
                    for dz in 0..=3 {
                        w.set_block(Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 }, if dz == 0 || dz == 3 { 3 } else { 0 });
                    }
                }
            }
            let start = w.block_centre(b0);
            let u = up(&w, start);
            for k in 0..8 {
                let a = k as f64 * std::f64::consts::FRAC_PI_4;
                let dir = tangent(DVec3::X, u, DVec3::Z);
                let dir = dir * a.cos() + dir.cross(u) * a.sin();
                let mut p = Player::at(start + u * 0.6, dir);
                let f = dir.as_vec3().to_array();
                run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 1.0);
                run(&w, &mut p, &Input { mv: [1.0, 0.0], fwd: f, ..Default::default() }, 1.0);
                let moved = (p.pos - start).reject_from(u).length();
                assert!(moved > 3.5 && !inside(&w, &p), "walked {moved} m in 1 s, way {k}, at {d:?}");
            }
        }
    }

    /// [draft] Asphalt is a road: walked on it, the walk is `ROAD` times as fast as on stone.
    #[test]
    fn a_road_of_asphalt_is_quicker_to_walk() {
        let walk = |floor: u16| {
            let mut w = World::with_grid(6144, 256, 1337, None, None, 0.0, 0);
            let d = w.bodies[0].spawn;
            let b0 = w.block_at(w.bodies[0].centre + d * (w.bodies[0].height(d) - 0.5));
            for dx in -12..=12 {
                for dy in -12..=12 {
                    for dz in 0..=5 {
                        w.set_block(Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 }, if dz == 0 { floor } else { 0 });
                    }
                }
            }
            let start = w.block_centre(b0);
            let u = up(&w, start);
            let dir = tangent(DVec3::X, u, DVec3::Z);
            let mut p = Player::at(start + u * 0.6, dir);
            let f = dir.as_vec3().to_array();
            for _ in 0..60 {
                step(&w, &mut p, &Input { fwd: f, ..Default::default() }, DT);
            }
            let s = p.pos;
            for _ in 0..60 {
                step(&w, &mut p, &Input { mv: [1.0, 0.0], fwd: f, ..Default::default() }, DT);
            }
            (p.pos - s).dot(dir)
        };
        let (stone, road) = (walk(3), walk(crate::blocks::BLOCKS.id("asphalt")));
        assert!((road / stone - ROAD).abs() < 0.02, "stone {stone} m, asphalt {road} m");
    }

    /// Sprint (ADR 0118): held, the forward share of the walk is SPRINT times as fast on a level floor; strafe and
    /// backward stay at the walk, and so do swimming and flight.
    #[test]
    fn sprint_is_half_as_fast_again_forward_only() {
        let mut w = World::with_grid(6144, 256, 1337, None, None, 0.0, 0);
        let d = w.bodies[0].spawn;
        let b0 = w.block_at(w.bodies[0].centre + d * (w.bodies[0].height(d) - 0.5));
        for dx in -12..=12 {
            for dy in -12..=12 {
                for dz in 0..=5 {
                    w.set_block(Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 }, if dz == 0 { 3 } else { 0 });
                }
            }
        }
        let start = w.block_centre(b0);
        let u = up(&w, start);
        let dir = tangent(DVec3::X, u, DVec3::Z);
        let f = dir.as_vec3().to_array();
        // the way it went along the look and across it in 60 steps, from standing
        let go = |mv: [f32; 2], sprint: bool| {
            let mut p = Player::at(start + u * 0.6, dir);
            for _ in 0..60 {
                step(&w, &mut p, &Input { fwd: f, ..Default::default() }, DT);
            }
            let s = p.pos;
            for _ in 0..60 {
                step(&w, &mut p, &Input { mv, fwd: f, sprint, ..Default::default() }, DT);
            }
            ((p.pos - s).dot(dir), (p.pos - s).dot(dir.cross(u)))
        };
        let (walk, ran) = (go([1.0, 0.0], false), go([1.0, 0.0], true));
        assert!((walk.0 - WALK).abs() < 0.05 && (ran.0 - WALK * 1.5).abs() < 0.05, "walk {walk:?}, sprint {ran:?}");
        for mv in [[0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]] {
            let (a, b) = (go(mv, false), go(mv, true));
            assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "{mv:?}: {a:?} against {b:?}");
        }
        // a diagonal: its forward share sprints, its strafe does not
        let (a, b) = (go([1.0, 1.0], false), go([1.0, 1.0], true));
        assert!((b.0 - a.0 * 1.5).abs() < 0.05 && (b.1 - a.1).abs() < 1e-4, "{a:?} against {b:?}");
        // flight: the same path with the bit or without
        let fly = |sprint: bool| {
            let mut p = Player::at(start + u * 3.0, dir);
            run(&w, &mut p, &Input { mv: [1.0, 0.0], fwd: f, fly: 20.0, sprint, ..Default::default() }, 1.0);
            p.pos
        };
        assert_eq!(fly(false), fly(true));
    }

    /// A deep spot of a small planet's sea: the world, the way up, the sea's surface radius and a level way ahead.
    fn sea() -> (World, DVec3, f64, DVec3) {
        let w = World::with_grid(1536, 32, 1, None, None, 0.0, 0);
        let b = &w.bodies[0];
        let (i, j) = (0..b.n).step_by(3).flat_map(|i| (0..b.n).step_by(3).map(move |j| (i, j))).find(|&(i, j)| b.height(b.dir(2, i as f64 + 0.5, j as f64 + 0.5)) < b.radius - 12.0).unwrap();
        let d = b.dir(2, i as f64 + 0.5, j as f64 + 0.5);
        let sea = b.radius - crate::world::SEA_DEPTH;
        let r = w.water_surface(d * (sea - 3.0)).expect("the sea");
        let ahead = tangent(DVec3::X, d, DVec3::Z);
        (w, d, r, ahead)
    }

    /// Swimming (ADR 0118, ADR 0459): with the head under, the body rises slowly (RISE); jump held rises at
    /// SWIM and, let go once the head is out, the body floats with the head out.
    #[test]
    fn under_water_the_body_rises_slowly_and_jump_rises_to_float() {
        let (w, d, r, ahead) = sea();
        let mut p = Player::at(d * (r - 5.0), ahead);
        run(&w, &mut p, &Input::default(), 2.0);
        let v = p.vel.dot(d);
        assert!((v - RISE).abs() < 0.05, "rises at {v} m/s");
        // from 5 m under (the feet), jump held: up at SWIM, the time to the surface noted
        let mut q = Player::at(d * (r - 5.0), ahead);
        let mut t = 0.0;
        while q.pos.length() + EYE < r && t < 10.0 {
            step(&w, &mut q, &Input { jump: true, ..Default::default() }, DT);
            t += DT;
        }
        eprintln!("eyes out from 5 m in {t:.2} s");
        assert!(t < 5.0 / SWIM + 0.5, "{t} s to the surface");
        // let go: it floats, the head out, and stays so
        for _ in 0..600 {
            step(&w, &mut q, &Input::default(), DT);
        }
        let feet = r - q.pos.length();
        assert!(feet > 1.0 && feet < EYE, "floats with the feet {feet} m under, the eyes out");
        // and holding jump it bobs at the surface, no higher than the body out of it
        for _ in 0..600 {
            step(&w, &mut q, &Input { jump: true, ..Default::default() }, DT);
            let feet = r - q.pos.length();
            assert!(feet > -0.6 && feet < EYE, "jump held at the surface: feet {feet} m under");
        }
        // floating at the surface, the down key dives (the filmstrip found it held the body up)
        for _ in 0..600 {
            step(&w, &mut q, &Input::default(), DT);
        }
        run(&w, &mut q, &Input { down: true, ..Default::default() }, 2.0);
        let feet = r - q.pos.length();
        eprintln!("down held 2 s from floating: feet {feet:.2} m under");
        assert!(feet > HEIGHT + UNDER + 1.0, "down held at the surface: feet only {feet} m under");
    }

    /// Bug 2026-12-12_09-20-55 ("walk underground not swim"): in a 2.6 m river, a player on the bed holding forward
    /// swims up to where it floats, at the slow swim's speed.
    #[test]
    fn forward_under_water_swims_off_the_bed() {
        let (mut w, d, r, _ahead) = sea();
        let (start, _, ahead) = shore(&mut w, d, r, 2.6, None);
        let f = ahead.as_vec3().to_array();
        let mut p = Player::at(start, ahead);
        run(&w, &mut p, &Input { fwd: f, down: true, ..Default::default() }, 1.0);
        assert!(r - p.pos.length() > HEIGHT + UNDER, "down held it is at the bed, {} m under", r - p.pos.length());
        let from = p.pos;
        run(&w, &mut p, &Input { fwd: f, mv: [1.0, 0.0], ..Default::default() }, 2.0);
        assert!(!p.on_ground && r - p.pos.length() < EYE, "forward held 2 s it swims, the eyes out: on the bed {}, {:.2} m under", p.on_ground, r - p.pos.length());
        assert!((p.pos - from).dot(ahead) > 2.0 * SWIM_SLOW * 0.7, "{:.2} m on", (p.pos - from).dot(ahead));
        // (deep water: the look's way, and at rest up)
        let (w, d, r, ahead) = sea();
        let mut p = Player::at(d * (r - 4.0), ahead);
        run(&w, &mut p, &Input { fwd: f, mv: [1.0, 0.0], pitch: -1.0, ..Default::default() }, 1.5);
        assert!(p.vel.dot(d) < -SWIM_SLOW * 0.5, "looking down forward goes down: {} m/s", p.vel.dot(d));
        run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 1.5);
        assert!(p.vel.dot(d) > 0.3, "at rest it rises: {} m/s", p.vel.dot(d));
    }

    /// Sprint under water swims along the look, pitch and all, at SWIM_FAST once it has sped up.
    #[test]
    fn a_sprint_swims_along_the_look_at_its_speed() {
        let (w, d, r, ahead) = sea();
        for pitch in [-0.6f32, 0.0, 0.5] {
            let mut p = Player::at(d * (r - 6.0), ahead);
            let inp = Input { mv: [1.0, 0.0], sprint: true, pitch, fwd: ahead.as_vec3().to_array(), ..Default::default() };
            run(&w, &mut p, &Input { fwd: inp.fwd, ..Default::default() }, 0.5);
            for _ in 0..90 {
                step(&w, &mut p, &inp, DT);
            }
            let look = ahead * (pitch as f64).cos() + d * (pitch as f64).sin();
            let v = p.vel;
            assert!((v.length() - SWIM_FAST).abs() < 0.1 && v.normalize().dot(look) > 0.999, "pitch {pitch}: {v:?} against {look:?}");
            // let go, the drag slows it smoothly to the slow rise
            let before = p.vel.length();
            step(&w, &mut p, &Input { fwd: inp.fwd, ..Default::default() }, DT);
            assert!(p.vel.length() < before && p.vel.length() > before * 0.8, "slows smoothly: {before} to {}", p.vel.length());
        }
        // without sprint the head-under move is the slow one
        let mut p = Player::at(d * (r - 6.0), ahead);
        run(&w, &mut p, &Input { mv: [1.0, 0.0], fwd: ahead.as_vec3().to_array(), ..Default::default() }, 2.0);
        let across = p.vel.reject_from(d).length();
        assert!((across - SWIM_SLOW).abs() < 0.05, "{across}");
    }

    /// Builds a stone floor `depth` m under the surface (a block thick, cells -6..=12 by -6..=6) and, from 4 blocks
    /// ahead, a bank up to the first layer at least `bank` m over the surface.
    fn shore(w: &mut World, d: DVec3, r: f64, depth: f64, bank: Option<f64>) -> (DVec3, f64, DVec3) {
        let b0 = w.block_at(d * (r - depth - 0.5));
        let layer_r = |w: &World, l: i32| w.bodies[0].layer_r(l as f64);
        let top = bank.map(|h| (0..).map(|k| b0.pos.z + k).find(|&l| layer_r(w, l) >= r + h).unwrap());
        for dx in -6..=12 {
            for dy in -6..=6 {
                for dz in -1..=8 {
                    let c = Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 };
                    let solid = dz <= 0 || top.is_some_and(|t| dx >= 4 && c.pos.z < t);
                    if solid {
                        w.set_block(c, 3);
                    }
                }
            }
        }
        // the way across the grid's rows towards the bank
        let next = Block { pos: b0.pos + glam::IVec3::X, ..b0 };
        let way = (w.block_centre(next) - w.block_centre(b0)).reject_from(d).normalize();
        (w.block_centre(b0) + d * 0.5, top.map_or(0.0, |t| layer_r(w, t) - r), way)
    }

    /// Snow in eighths (ADR 0189): three eighths are no floor, the feet sink through to the ground and the walk
    /// is slower by `DRAG` x 3/8 (19 %); a full block of snow is stood on.
    #[test]
    fn a_body_sinks_in_three_eighths_of_snow_walks_slower_and_stands_on_a_block_of_it() {
        let mut w = world();
        let g = ground(&w);
        let u = up(&w, g);
        let dir = tangent(DVec3::X, u, DVec3::Z);
        let f = dir.as_vec3().to_array();
        let walk = |w: &World| {
            let mut p = Player::at(g, dir);
            run(w, &mut p, &Input { fwd: f, ..Default::default() }, 1.0);
            let (s, z) = (p.pos, w.block_at(p.pos + u * 0.05).pos.z);
            for _ in 0..20 {
                step(w, &mut p, &Input { mv: [1.0, 0.0], fwd: f, ..Default::default() }, DT);
            }
            (s, z, (p.pos - s).reject_from(u).length(), p.on_ground)
        };
        let (s0, z0, clear, _) = walk(&w);
        let b = w.block_at(s0 + u * 0.05);
        let snow = BLOCKS.id("snow");
        let cols: Vec<_> = (-8..=8).flat_map(|i| (-8..=8).map(move |j| (i, j))).map(|(i, j)| crate::liquid::Col::new(b.body, b.face, b.pos.x + i, b.pos.y + j)).collect();
        // three eighths on the cell the feet stand in, wherever the walk goes
        let seen: Vec<_> = cols.iter().map(|&c| (c, Some(crate::snow::Seen { z: z0, top: 0.375, eighths: 3, block: snow }))).collect();
        w.snow.apply(&seen);
        let (s1, z1, sunk, on) = walk(&w);
        eprintln!("walked {clear:.3} m clear, {sunk:.3} m in three eighths ({:.3})", sunk / clear);
        assert!(on && z1 == z0 && (s1 - s0).dot(u).abs() < 1e-6, "the feet on the ground under the snow");
        assert!((sunk / clear - (1.0 - crate::snow::DRAG * 0.375)).abs() < 0.01, "slowed by the factor: {}", sunk / clear);
        // a full block of snow where the feet stood: stood on, a block higher
        w.snow.apply(&cols.iter().map(|&c| (c, None)).collect::<Vec<_>>());
        w.set_block(b, snow);
        let mut p = Player::at(s0 + u * 1.5, dir);
        run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 2.0);
        assert!(p.on_ground && w.block_at(p.pos + u * 0.05).pos.z == z0 + 1, "on top of the snow block");
    }

    /// Wading (ADR 0118): on the bottom with the feet in and the head out, it is a walk, slower than on land.
    #[test]
    fn wading_in_shallow_water_walks_slower() {
        // (a block deep too: there the body wades on the bottom, it does not sink or float off)
        for depth in [0.8, 1.0] {
            let (mut w, d, r, _) = sea();
            let (feet, _, dir) = shore(&mut w, d, r, depth, None);
            let u = up(&w, feet);
            let f = dir.as_vec3().to_array();
            let mut p = Player::at(feet + u * 0.01, dir);
            run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 1.0);
            assert!(p.on_ground, "{depth} m deep: standing on the bottom");
            let s = p.pos;
            for _ in 0..60 {
                step(&w, &mut p, &Input { mv: [1.0, 0.0], fwd: f, ..Default::default() }, DT);
            }
            let v = (p.pos - s).dot(dir);
            eprintln!("wading {depth} m deep at {v:.2} m/s");
            assert!(p.on_ground && v > 0.6 * WALK && v < 0.9 * WALK, "{depth} m deep: {v} m/s");
        }
    }

    /// Out of the water (ADR 0118): swimming at a bank a block over the surface (its top 0.5 to 1.5 m over it),
    /// jump held, climbs onto it, and so does a sprint's stroke.
    #[test]
    fn swimming_at_a_bank_a_block_high_climbs_out() {
        let (mut w, d, r, _) = sea();
        let (feet, bank, dir) = shore(&mut w, d, r, 6.0, Some(0.5));
        let u = up(&w, feet);
        let f = dir.as_vec3().to_array();
        let mut p = Player::at(feet + u * 4.0, dir);
        // float up to the surface, then at the bank with jump held
        run(&w, &mut p, &Input { jump: true, fwd: f, ..Default::default() }, 3.0);
        for sprint in [false, true] {
            // (the bank is 9 blocks wide: the first steps stood on its top count)
            let mut q = p;
            let mut out = None;
            for k in 0..300 {
                step(&w, &mut q, &Input { mv: [1.0, 0.0], jump: true, sprint, fwd: f, ..Default::default() }, DT);
                let (on, over) = ((q.pos - feet).dot(dir), q.pos.length() - r);
                if q.on_ground && on > 4.0 && (over - bank).abs() < 0.1 {
                    out = Some(k as f64 * DT);
                    break;
                }
            }
            eprintln!("sprint {sprint}: out on a bank {bank:.2} m over the surface after {out:?} s");
            assert!(out.is_some(), "sprint {sprint}: never on the bank {bank} m over the surface, at {:?}", q.pos.length() - r);
        }
    }

    /// The review of ADR 0118's swimming: a stroke ahead and to the side together is no faster than one ahead.
    #[test]
    fn a_diagonal_stroke_is_no_faster() {
        let (w, d, r, ahead) = sea();
        let mut p = Player::at(d * (r - 6.0), ahead);
        let inp = Input { mv: [1.0, 1.0], sprint: true, fwd: ahead.as_vec3().to_array(), ..Default::default() };
        for _ in 0..120 {
            step(&w, &mut p, &inp, DT);
        }
        let v = p.vel.length();
        eprintln!("a diagonal stroke at {v:.2} m/s");
        assert!(v < SWIM_FAST + 0.02, "a diagonal stroke at {v} m/s");
    }

    /// Review of ADR 0118: a stroke down a cliff under water slides down it; the climb out is no push up there.
    #[test]
    fn a_dive_along_a_cliff_keeps_going_down() {
        let (mut w, d, r, _) = sea();
        let (feet, _, dir) = shore(&mut w, d, r, 7.0, Some(0.5));
        let u = up(&w, feet);
        let f = dir.as_vec3().to_array();
        let mut p = Player::at(feet + u * 3.5 + dir * 3.0, dir);
        let inp = Input { mv: [1.0, 0.0], sprint: true, pitch: -0.6, fwd: f, ..Default::default() };
        let mut last = p.pos.length();
        for k in 0..90 {
            step(&w, &mut p, &inp, DT);
            let h = p.pos.length();
            assert!(h <= last + 1e-9, "step {k}: up {} m along the cliff", h - last);
            last = h;
        }
    }

    /// Review of ADR 0118: a stroke at a block-high step of the deep sea floor does not throw the body up.
    #[test]
    fn a_stroke_at_a_seabed_step_does_not_launch() {
        let (mut w, d, r, _) = sea();
        let (feet, _, dir) = shore(&mut w, d, r, 7.0, Some(-6.0));
        let u = up(&w, feet);
        let f = dir.as_vec3().to_array();
        let mut p = Player::at(feet + u * 0.2 + dir * 2.0, dir);
        let inp = Input { mv: [1.0, 0.0], sprint: true, fwd: f, ..Default::default() };
        let mut top = 0f64;
        for _ in 0..120 {
            step(&w, &mut p, &inp, DT);
            top = top.max(p.vel.dot(u));
        }
        assert!(top < 0.5, "thrown up at {top} m/s");
    }

    /// Review of ADR 0118: in a puddle (under the wading depth) a jump at a ledge is the old jump, not the climb out.
    #[test]
    fn a_jump_at_a_ledge_in_a_puddle_is_the_old_jump() {
        // on land: a channel two cells long, a block deep, walled round, a ledge a block high at its end, and
        // water poured into it an eighth of a block deep
        let mut w = World::with_grid(1536, 32, 1, None, None, 0.0, 0);
        let d = w.bodies[0].spawn;
        let g = w.block_at(w.bodies[0].centre + d * (w.bodies[0].height(d) - 0.5));
        let at = |dx: i32, dy: i32, dz: i32| Block { pos: g.pos + glam::IVec3::new(dx, dy, dz), ..g };
        for dx in -3..=6 {
            for dy in -3..=3 {
                for dz in 0..=4 {
                    let open = dz >= 2 || dz == 1 && dy == 0 && (dx == 0 || dx == 1);
                    w.set_block(at(dx, dy, dz), if open { 0 } else { 3 });
                }
                w.regap(at(dx, dy, 1));
            }
        }
        let col = |b: Block| crate::liquid::Col::new(b.body, b.face, b.pos.x, b.pos.y);
        {
            let World { bodies, edits, water, time, .. } = &mut w;
            assert!(water.pour(&crate::world::Solid::at(bodies, edits, *time), col(at(0, 0, 1)), at(0, 0, 1).pos.z, crate::liquid::U / 4));
        }
        for _ in 0..120 {
            w.step_water();
        }
        let b0 = at(0, 0, 1);
        let floor = w.bodies[0].layer_r(b0.pos.z as f64);
        let gap = w.water_surface(w.block_centre(b0) - up(&w, w.block_centre(b0)) * 0.49).map_or(0.0, |s| s - floor);
        assert!(gap > 0.02 && gap < 0.3 * HEIGHT, "the puddle is {gap} m deep");
        let next = at(1, 0, 1);
        let dir = (w.block_centre(next) - w.block_centre(b0)).reject_from(d).normalize();
        let u = up(&w, w.block_centre(b0));
        let f = dir.as_vec3().to_array();
        // (against the ledge, so the jump starts in the water)
        let mut p = Player::at(w.block_centre(next) + dir * 0.15 - u * 0.45, dir);
        run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 0.5);
        assert!(p.on_ground, "standing in the puddle");
        let (start, mut top, mut stood) = (p.pos.length(), 0f64, 0f64);
        for _ in 0..90 {
            step(&w, &mut p, &Input { mv: [1.0, 0.0], jump: true, fwd: f, ..Default::default() }, DT);
            top = top.max(p.vel.dot(u));
            if p.on_ground {
                stood = stood.max(p.pos.length() - start);
            }
        }
        eprintln!("a puddle {gap:.2} m deep: up at {top:.2} m/s, stood {stood:.2} m higher");
        // (a centimetre a second over: the puddle's own lift in the step of the jump)
        assert!(top < JUMP + 0.01, "pushed up at {top} m/s, not a jump's {JUMP}");
        assert!(stood > 0.9, "never up on the ledge: {stood} m");
    }

    /// The review of ADR 0118's swimming: a stroke along the surface, looking a little up, holds the float line
    /// at a steady speed and sprints on every step (no flicker between stroking and floating, no hop out).
    #[test]
    fn a_stroke_along_the_surface_is_steady() {
        let (w, d, r, ahead) = sea();
        let f = ahead.as_vec3().to_array();
        let mut p = Player::at(d * (r - FLOAT * HEIGHT), ahead);
        run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 3.0);
        let inp = Input { mv: [1.0, 0.0], sprint: true, pitch: 0.3, fwd: f, ..Default::default() };
        for _ in 0..120 {
            step(&w, &mut p, &inp, DT);
        }
        let mut v0 = None;
        for k in 0..200 {
            let a = p.pos;
            assert!(step(&w, &mut p, &inp, DT), "step {k}: no sprint");
            let v = (p.pos - a).length() / DT;
            let v0 = *v0.get_or_insert(v);
            assert!((v - v0).abs() < 0.05 * v0, "step {k}: {v} m/s against {v0}");
        }
        eprintln!("along the surface at {:.2} m/s, the feet {:.2} m under", v0.unwrap(), r - p.pos.length());
    }

    /// The review of ADR 0118's swimming: a body at rest about the line where floating turns into sinking, under
    /// a water level that wobbles by 3 cm, changes side once at most (both sides lift it, ADR 0459).
    #[test]
    fn a_body_at_the_under_line_does_not_flicker() {
        for d0 in [HEIGHT + UNDER - 0.01, HEIGHT + UNDER + 0.01] {
            let (mut v, mut was, mut turns) = (0.0, under(d0, 0.0), 0);
            for k in 0..60 {
                let u = under(d0 + if k % 2 == 0 { 0.03 } else { -0.03 }, v);
                turns += (u != was) as u32;
                was = u;
                v = if u { RISE } else { 0.3 };
            }
            assert!(turns <= 1, "at {d0} m it changed side {turns} times");
        }
    }

    /// The review of ADR 0118: a step sprinted only when the sprint took the body further: not into a wall,
    /// not in the sea (its hunger and view go by this).
    #[test]
    fn a_sprint_into_a_wall_is_no_sprint_and_a_stroke_is_one() {
        let mut w = World::with_grid(6144, 256, 1337, None, None, 0.0, 0);
        let d = w.bodies[0].spawn;
        let b0 = w.block_at(w.bodies[0].centre + d * (w.bodies[0].height(d) - 0.5));
        let at = |dx: i32, dz: i32| Block { pos: b0.pos + glam::IVec3::new(dx, 0, dz), ..b0 };
        for dx in -3..=6 {
            for dy in -3..=3 {
                for dz in 0..=4 {
                    w.set_block(Block { pos: b0.pos + glam::IVec3::new(dx, dy, dz), ..b0 }, if dz == 0 || dx == 3 && dz <= 3 { 3 } else { 0 });
                }
            }
        }
        let start = w.block_centre(b0);
        let u = up(&w, start);
        let dir = (w.block_centre(at(1, 0)) - start).reject_from(u).normalize();
        let f = dir.as_vec3().to_array();
        let mut p = Player::at(start + u * 0.6, dir);
        run(&w, &mut p, &Input { fwd: f, ..Default::default() }, 1.0);
        let inp = Input { mv: [1.0, 0.0], fwd: f, sprint: true, ..Default::default() };
        assert!(step(&w, &mut p, &inp, DT), "on the floor it sprints");
        for _ in 0..120 {
            step(&w, &mut p, &inp, DT);
        }
        assert!(!step(&w, &mut p, &inp, DT), "pressed against the wall it does not");
        assert!(!step(&w, &mut p, &Input { sprint: false, ..inp }, DT) && !step(&w, &mut p, &Input { mv: [0.0, 1.0], ..inp }, DT), "nor walking, nor strafing");
        // in the sea
        let w = World::with_grid(1536, 32, 1, None, None, 0.0, 0);
        let b = &w.bodies[0];
        let (i, j) = (0..b.n).step_by(3).flat_map(|i| (0..b.n).step_by(3).map(move |j| (i, j))).find(|&(i, j)| b.height(b.dir(2, i as f64 + 0.5, j as f64 + 0.5)) < b.radius - 8.0).unwrap();
        let d = b.dir(2, i as f64 + 0.5, j as f64 + 0.5);
        let mut p = Player::at(d * (b.radius - crate::world::SEA_DEPTH - 1.0), DVec3::X);
        run(&w, &mut p, &Input::default(), 3.0);
        // floating, a sprint is a stroke (ADR 0118's swimming), which sprints and so drains as one
        assert!(step(&w, &mut p, &Input { mv: [1.0, 0.0], sprint: true, ..Default::default() }, DT), "in the sea a stroke sprints");
        assert!(!step(&w, &mut p, &Input { mv: [1.0, 0.0], ..Default::default() }, DT), "a swim without the sprint does not");
    }

    #[test]
    fn walks_over_hills_without_sinking() {
        let w = world();
        let mut p = Player::at(ground(&w) + up(&w, ground(&w)) * 3.0, DVec3::X);
        run(&w, &mut p, &Input::default(), 3.0);
        let start = p.pos;
        let inp = Input { mv: [1.0, 0.0], jump: true, fwd: [1.0, 0.0, 0.0], ..Default::default() };
        for _ in 0..200 {
            step(&w, &mut p, &inp, 0.05);
            assert!(!inside(&w, &p), "inside a block at {:?}", p.pos);
        }
        let up = up(&w, p.pos);
        let moved = (p.pos - start).reject_from(up).length();
        // (every ledge of these steep hills is a jump now, ADR 0033)
        assert!(moved > 10.0, "walked {moved} m in 10 s");
        // fwd is tangent where the step began; one step on this 88 m test planet tilts up by ~0.002
        assert!((p.fwd.dot(up)).abs() < 1e-2 && (p.fwd.length() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_lone_block_at_head_height_blocks() {
        let mut w = world();
        let mut p = Player::at(ground(&w) + up(&w, ground(&w)) * 3.0, DVec3::X);
        run(&w, &mut p, &Input::default(), 3.0);
        let up = up(&w, p.pos);
        let fwd = tangent(DVec3::X, up, DVec3::X);
        assert!(!blocked(&w, p.pos));
        // a block whose centre is 1.25 m up, between the old 0.9 and 1.8 m samples, at an edge midpoint
        let b = w.block_at(p.pos + up * 1.25 + fwd * 0.25);
        w.set_block(b, 1);
        assert!(blocked(&w, p.pos));
    }

    /// What wings do comes of the air and the pull alone: on Titan an ape's arms keep a level flight up and climb; on Terra the same wings
    /// only come down, slowly enough to land by; and no step however stiff adds speed.
    #[test]
    fn wings_fly_on_titan_and_glide_at_home() {
        let fly = |pull: f64, rho: f64, pitch: f64, flap: f64, s: f64| {
            let (up, ahead) = (DVec3::Y, DVec3::Z);
            let look = ahead * pitch.cos() + up * pitch.sin();
            let (mut v, mut at) = (ahead * 6.0, DVec3::ZERO);
            for _ in 0..(s / DT) as usize {
                v = soar(v, look, up, pull, rho, 6.0, flap, DT);
                at += v * DT;
                assert!(v.is_finite() && v.length() < 90.0);
            }
            (at, v)
        };
        let (titan, terra) = ((0.138 * G, 5.4), (G, 1.2));
        let (level, v) = fly(titan.0, titan.1, 0.1, 1.0, 60.0);
        eprintln!("titan level {level:.0} {v:.1}");
        assert!(level.y > 10.0 && level.z > 300.0, "{level} {v}");
        let (still, v) = fly(titan.0, titan.1, 0.0, 0.0, 30.0);
        eprintln!("titan glide {still:.0} {v:.1}");
        assert!(still.y < -5.0 && still.z > -3.0 * still.y && v.y > -3.0, "a slow glide: {still} {v}");
        let (home, v) = fly(terra.0, terra.1, -0.2, 1.0, 30.0);
        eprintln!("terra {home:.0} {v:.1}");
        assert!(home.y < -40.0, "no ape flies at home: {home} {v}");
        let (fell, _) = fly(terra.0, 0.0, 0.0, 0.0, 2.0);
        assert!((fell.y + 0.5 * G * 4.0).abs() < 0.5, "no air, no wings: {fell}");
    }
}
