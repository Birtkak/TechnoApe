//! The sea under a moon's ice: how deep a place lies in it, how hard the water presses there, and the craft that dives in it (a kind of rover,
//! `rover::KINDS`). The real sea is some hundred km deep and this one is `DEEPEST` m, so a metre of it presses as eighty of the real
//! one do: 0.8 bar. A space suit holds 25 m, and a craft what its hull is made of.
use crate::blocks::BLOCKS;
use crate::phys;
use crate::rover::{Drive, Stick};
use crate::same::{self, Same};
use crate::world::World;
use glam::DVec3;

/// What a metre of that sea presses, bar.
pub const BAR_M: f64 = 0.8;
/// How deep a hull holds, m: of steel, of titanium, and of nacre, which is any depth there is.
pub const STEEL_M: f64 = 40.0;
pub const TITANIUM_M: f64 = 80.0;
pub const NACRE_M: f64 = 1000.0;
/// How deep the sea is at its deepest, m (data/caves.toml, the trenches' `depth`).
pub const DEEPEST: f64 = 170.0;
/// From this share of its depth on a hull creaks.
pub const CREAKS: f64 = 0.88;
/// The fastest a diving craft goes ahead, and up and down, m/s, and the metres a battery takes it (taste defaults).
pub const FAST: f64 = 6.0;
pub const LIFT: f64 = 3.0;
pub const RANGE: f64 = 6000.0;
/// How fast one with an empty battery rises by itself, and how fast one out of the water drags itself over the ice, m/s.
pub const FLOATS: f64 = 0.7;
pub const DRAGS: f64 = 1.3;
/// Half its width, and its height, m: it goes down a shaft of three by three.
pub const WIDE: f64 = 1.15;
pub const HIGH: f64 = 2.2;
/// Its lid stays this far under the top of open water, m.
const LID: f64 = 0.35;
/// How fast it takes up a new speed, a second, and how fast it turns, rad/s.
const EASE: f64 = 1.5;
const TURN: f64 = 1.3;

/// How deep place `p` lies in the sea under its body's ice, m: None out of its water, so in a dry room too, whose walls hold it.
pub fn at(w: &World, p: DVec3) -> Option<f64> {
    let b = &w.bodies[w.block_at(p).body as usize];
    let top = b.sea_under()?;
    w.fluid_surface(p)?;
    Some((top - (p - b.centre).length()).max(0.0))
}

/// The water's own pressure `depth` m down, Pa.
pub fn pa(depth: f64) -> f64 {
    depth * BAR_M * 1e5
}

/// How deep what holds `pa` Pa may go, m.
pub fn holds(pa: f64) -> f64 {
    pa / (BAR_M * 1e5)
}

/// How fast the hull of a craft made for `hold` m gives way `depth` m down, shares a second (1 and it is crushed): below 0 it comes back into
/// shape. A tenth too deep takes some ten seconds, half too deep two.
pub fn strain(depth: f64, hold: f64) -> f64 {
    if depth > hold { 0.03 + (depth - hold) / hold } else { -1.0 / 40.0 }
}

fn wet(w: &World, p: DVec3) -> bool {
    w.fluid_surface(p).is_some()
}

/// How many points of the skin of a craft whose foot is at `pos` are in a block.
fn caught(w: &World, pos: DVec3, up: DVec3) -> usize {
    let side = up.any_orthonormal_vector();
    let out = up.cross(side);
    let mut n = 0;
    for (h, r) in [(0.06, 0.7), (0.6, WIDE), (1.1, WIDE), (1.6, WIDE), (HIGH - 0.02, 0.6)] {
        for k in 0..8 {
            let a = k as f64 / 8.0 * std::f64::consts::TAU;
            n += BLOCKS.solid(w.block(w.block_at(pos + up * h + (side * a.cos_same() + out * a.sin_same()) * r))) as usize;
        }
    }
    n
}

/// `dt` seconds of a diving craft: as `rover::step`.
pub fn step(w: &World, r: &mut Drive, s: Stick, dt: f64) -> (f64, f64) {
    let (up, g) = phys::pull(w, r.pos);
    if dt <= 0.0 {
        return (0.0, 0.0);
    }
    let swims = wet(w, r.pos + up * 0.9);
    let turn = s.left.clamp(-1.0, 1.0) * TURN * if swims { 1.0 } else { 0.5 };
    r.steer += (0.5 * turn / TURN - r.steer) * (1.0 - (-4.0 * dt).exp_same());
    r.fwd = phys::tangent(same::turn(up, turn * dt) * r.fwd, up, r.fwd);
    let go = s.go.clamp(-1.0, 1.0);
    let mut v = r.vel;
    if swims {
        let ahead = r.fwd * go * if go < 0.0 { 0.5 * FAST } else { FAST };
        // (its ballast drops when the battery is flat: nobody is left on the bottom)
        let want = if s.empty { ahead * 0.15 + up * FLOATS } else { ahead + up * s.rise.clamp(-1.0, 1.0) * LIFT };
        v += (want - v) * (1.0 - (-EASE * dt).exp_same());
        // under open water's top it stops
        let lid = r.pos + up * (HIGH + LID);
        if !wet(w, lid) && !BLOCKS.solid(w.block(w.block_at(lid))) {
            v -= up * v.dot(up).max(0.0);
        }
    } else {
        let level = if r.on { r.fwd * go * DRAGS } else { v.reject_from(up) };
        v = level + up * (v.dot(up) - g * dt).max(-40.0);
    }
    let held = caught(w, r.pos, up);
    let open = |d: DVec3| caught(w, r.pos + d, phys::up(w, r.pos + d)) <= held;
    let d = v * dt;
    let went = if open(d) {
        d
    } else {
        // along the wall, the floor or the roof it met
        let (bi, face, g) = w.grid_at(r.pos);
        let b = &w.bodies[bi];
        let line = |i: f64, j: f64| (b.dir(face, g.x + i, g.y + j) - b.dir(face, g.x - i, g.y - j)).reject_from(up).normalize_or_zero();
        let mut went = DVec3::ZERO;
        for x in [up, line(0.5, 0.0), line(0.0, 0.5)] {
            let part = x * d.dot(x);
            if open(went + part) {
                went += part;
            }
        }
        went
    };
    let struck = (d - went).length() / dt;
    r.on = !swims && (d - went).dot(up) < 0.0;
    r.pos += went;
    r.vel = went / dt;
    // it leans a little into its way
    let lean = if swims { (up + r.vel.reject_from(up) * 0.03).normalize() } else { up };
    r.up = (r.up + (lean - r.up) * (1.0 - (-2.5 * dt).exp_same())).normalize_or(up);
    // (the propellers' work, going along or up and down)
    let works = !s.empty && (go != 0.0 || s.rise != 0.0);
    (if works { went.length() } else { 0.0 }, struck)
}

/// Where a craft put down at the cell middle `at` hangs in the water, or stands: the nearest place it fits in, one in water before any on the ground.
pub fn put(w: &World, at: DVec3, fwd: DVec3) -> Option<Drive> {
    let up = phys::up(w, at);
    let ahead = phys::tangent(fwd, up, DVec3::X);
    let side = ahead.cross(up);
    let mut all: Vec<DVec3> = Vec::new();
    for h in -5..=1 {
        for a in -5..=5 {
            for b in -5..=5 {
                all.push(up * (h as f64 * 0.5 - 0.45) + ahead * a as f64 * 0.5 + side * b as f64 * 0.5);
            }
        }
    }
    all.sort_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
    // (never through a wall or a floor: open all the way from the cell looked at)
    let way = |d: DVec3| (1..=6).all(|k| !BLOCKS.solid(w.block(w.block_at(at + (d + up * 1.1) * (k as f64 / 6.0)))));
    let fits = |d: &&DVec3| way(**d) && caught(w, at + **d, up) == 0;
    let hangs = all.iter().filter(|d| wet(w, at + **d + up * 1.2)).find(fits);
    let d = hangs.or_else(|| all.iter().filter(|d| BLOCKS.solid(w.block(w.block_at(at + **d - up * 0.6)))).find(fits))?;
    Some(Drive::at(w, at + *d, fwd))
}

/// Whether one can have gone from `from` to `to`: through open cells, and up only in water.
pub fn clear(w: &World, from: DVec3, to: DVec3) -> bool {
    let up = phys::up(w, to);
    let n = ((to - from).length() / 0.5).ceil().max(1.0) as usize;
    let open = |p: DVec3| !BLOCKS.solid(w.block(w.block_at(p + phys::up(w, p) * 1.1)));
    let rises = (to - from).dot(up) > 0.1;
    (!rises || wet(w, from + up * 0.9)) && open(to) && (!open(from) || (1..n).all(|k| open(from.lerp(to, k as f64 / n as f64))))
}

#[cfg(test)]
#[path = "depths_tests.rs"]
mod tests;
