//! The sea under a moon's ice: how deep a place lies in it, how hard the water presses there, and the craft that dives in it (a kind of rover,
//! `rover::KINDS`). The real sea is some hundred km deep and this one is `DEEPEST` m, so a metre of it presses as eighty of the real
//! one do: 0.8 bar. A space suit holds 25 m, and a craft what its hull is made of.
//!
//! The same craft dives in a gas planet ([draft], `World::deep_at`), hung from a ship and let go there: the planet's air carries it round at
//! hundreds of metres a second, so the server alone moves it (`fly`), as its keys ask (`rover::Order::Steer`).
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
pub const NACRE_M: f64 = 5.0e8 / (BAR_M * 1e5);
/// And the three that dive in a gas planet, told as the same sea: iridium from another world for the glowing seas, a hull that turns the hot rain
/// away by its magnets, and one of diamond that nothing crushes. (Jupiter's helium rain begins at 1 million bar, its metal at 2, Uranus's black
/// ice at 3: each hull ends where a layer does.)
pub const IRIDIUM_M: f64 = 0.95e11 / (BAR_M * 1e5);
pub const MAGNET_M: f64 = 2.4e11 / (BAR_M * 1e5);
pub const DIAMOND_M: f64 = 1.0e13 / (BAR_M * 1e5);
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
/// In a gas planet: the fastest it goes ahead, sinks and climbs, and rises with an empty battery, m/s (the core is 12 km down), what share of a metre
/// there its battery pays, and how high over the cloud tops it still floats, m (taste defaults).
pub const GAS_FAST: f64 = 25.0;
pub const GAS_LIFT: f64 = 35.0;
pub const GAS_FLOATS: f64 = 20.0;
pub const GAS_PAYS: f64 = 0.1;
pub const GAS_TOP: f64 = 300.0;
/// How far over the depth its hull holds one creaks there, and how far under it is soon crushed, m.
const GAS_CREAKS: f64 = 250.0;
const GAS_GIVES: f64 = 500.0;
/// How near a ship's cells it is hung on that when got out of, m.
pub const HANGS: f64 = 9.0;
/// From how far one gets into a craft that hangs on a ship, or into its crate, m.
pub const REACH: f64 = 14.0;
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

/// How a hull stands to what presses it: how deep it is, how deep it holds, where it begins to creak and how far past `hold` it is crushed fast, m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    pub depth: f64,
    pub hold: f64,
    pub creaks: f64,
    pub gives: f64,
    /// The floor nothing sinks under, m deep, and the pressure there now, Pa: in a gas planet.
    pub gas: Option<(f64, f64)>,
}

/// What presses the hull that holds `hold` m of the sea under the ice at `p`: that sea, or a gas planet's air. None: neither.
pub fn press(w: &World, p: DVec3, hold: f64) -> Option<Press> {
    if let Some(depth) = at(w, p) {
        return Some(Press { depth, hold, creaks: hold * CREAKS, gives: hold, gas: None });
    }
    let air = w.deep_at(p)?;
    let deep = w.rows.get(air.body)?.deep.as_ref()?;
    let hold = deep.depth_of(pa(hold), w.surface_g(air.body));
    Some(Press { depth: -air.over, hold, creaks: hold - GAS_CREAKS, gives: GAS_GIVES, gas: Some((w.bodies[air.body].radius - w.gas_floor(air.body), air.pa)) })
}

impl Press {
    /// How fast the hull gives way, shares a second (1 and it is crushed): below 0 it comes back into shape. In the sea a tenth too deep takes some ten
    /// seconds, half too deep two.
    pub fn strain(&self) -> f64 {
        if self.depth > self.hold { 0.03 + (self.depth - self.hold) / self.gives } else { -1.0 / 40.0 }
    }
}

/// Whether a craft at `p` is a gas planet's to carry: in its air, or a little over it.
pub fn in_gas(w: &World, p: DVec3) -> bool {
    w.deep_at(p).is_some()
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

/// Whether a craft whose foot is at `pos` is in no block.
pub fn fits(w: &World, pos: DVec3) -> bool {
    caught(w, pos, phys::up(w, pos)) == 0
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

/// Whether the skin of a craft whose foot is at `pos` is in a body of blocks, a ship's.
fn in_ship(w: &World, pos: DVec3, up: DVec3) -> bool {
    let near = |b: &&crate::rigid::Rigid| b.loose.is_none() && b.pos.distance(pos) < b.reach() + 2.0 * HIGH;
    w.rigid.list.iter().filter(near).any(|b| {
        let side = up.any_orthonormal_vector();
        let out = up.cross(side);
        [(0.06, 0.7), (0.6, WIDE), (1.1, WIDE), (1.6, WIDE), (HIGH - 0.02, 0.6)].into_iter().any(|(h, r)| {
            (0..8).any(|k| {
                let a = k as f64 / 8.0 * std::f64::consts::TAU;
                b.solid(b.to_local(pos + up * h + (side * a.cos_same() + out * a.sin_same()) * r).floor().as_ivec3())
            })
        })
    })
}

/// How it swims through the gas now: its own way, without what the planet's air or its turning bed carries it (`carried`).
pub fn own(w: &World, r: &Drive) -> DVec3 {
    r.vel - carried(w, r.pos)
}

/// What a gas planet carries a craft at `p` with, m/s: its air, or on its bed that as it turns.
pub fn carried(w: &World, p: DVec3) -> DVec3 {
    let Some(air) = w.deep_at(p) else { return DVec3::ZERO };
    if rests(w, p) { DVec3::Z.cross(p - w.bodies[air.body].centre) * w.gas_turn(air.body).0 } else { air.vel * air.share }
}

/// Whether a craft at `p` stands on the bed of a gas planet.
pub fn rests(w: &World, p: DVec3) -> bool {
    w.deep_at(p).is_some_and(|air| w.bodies[air.body].radius + air.over < w.gas_floor(air.body) + 0.3)
}

/// `dt` seconds (a tick) of a craft in a gas planet, as `step`: first carried along, then its own way, stopped by a ship's cells and the bed. The bodies
/// of blocks are where they are at the end of that time.
pub fn fly(w: &World, r: &mut Drive, s: Stick, dt: f64) -> (f64, f64) {
    let Some(air) = w.deep_at(r.pos).filter(|_| dt > 0.0) else { return (0.0, 0.0) };
    let up = phys::up(w, r.pos);
    let turn = s.left.clamp(-1.0, 1.0) * TURN;
    r.steer += (0.5 * turn / TURN - r.steer) * (1.0 - (-4.0 * dt).exp_same());
    r.fwd = phys::tangent(same::turn(up, turn * dt) * r.fwd, up, r.fwd);
    let go = s.go.clamp(-1.0, 1.0);
    let ahead = r.fwd * go * if go < 0.0 { 0.5 * GAS_FAST } else { GAS_FAST };
    let rise = if s.empty { GAS_FLOATS } else { s.rise.clamp(-1.0, 1.0) * GAS_LIFT };
    // (over the clouds the gas bears it no more: it sinks back)
    let rise = if air.over > GAS_TOP { -GAS_FLOATS } else { rise.min((GAS_TOP - air.over) * EASE) };
    let want = ahead * if s.empty { 0.15 } else { 1.0 } + up * rise;
    let by = carried(w, r.pos);
    let mut v = r.vel - by;
    v = v.clamp_length_max(4.0 * GAS_LIFT);
    v += (want - v) * (1.0 - (-EASE * dt).exp_same());
    let bed = |p: DVec3| {
        let c = w.bodies[air.body].centre;
        let floor = w.gas_floor(air.body) + 0.01;
        if (p - c).length() < floor { c + (p - c).normalize_or(up) * floor } else { p }
    };
    // (round the planet, not straight off it)
    let c = w.bodies[air.body].centre;
    let level = |p: DVec3| c + (p - c).normalize_or(up) * (r.pos - c).length();
    let from = bed(level(r.pos + (by - up * by.dot(up)) * dt) + up * by.dot(up) * dt);
    let mut to = from;
    let n = ((v * dt).length() / 0.4).ceil().max(1.0);
    let (d, was) = (v * dt / n, in_ship(w, from, up));
    let side = r.fwd.cross(up);
    for _ in 0..n as usize {
        // (caught in a ship that moved into it, it may go any way out)
        let all = bed(to + d);
        if was || !in_ship(w, all, up) {
            to = all;
            continue;
        }
        for x in [up, r.fwd, side] {
            let part = bed(to + x * d.dot(x));
            if !in_ship(w, part, up) {
                to = part;
            }
        }
    }
    let went = to - from;
    r.on = rests(w, to);
    r.pos = to;
    // (the air's way at the new place: round the planet it turns, and that is none of its own)
    r.vel = carried(w, to) + went / dt;
    let lean = (up + (went / dt).reject_from(up) * 0.012).normalize();
    r.up = (r.up + (lean - r.up) * (1.0 - (-2.5 * dt).exp_same())).normalize_or(up);
    let works = !s.empty && (go != 0.0 || s.rise != 0.0);
    (if works { went.length() } else { 0.0 }, (v - went / dt).length())
}

/// Where a craft let go into a gas planet's air by one who looks from `eye` along `fwd` hangs: ahead, open all the way there. None: no gas, or no room.
pub fn launch(w: &World, eye: DVec3, fwd: DVec3) -> Option<Drive> {
    let up = phys::up(w, eye);
    let air = w.deep_at(eye).filter(|a| a.over < GAS_TOP)?;
    let shut = |p: DVec3| w.rigid.list.iter().any(|b| b.loose.is_none() && b.solid(b.to_local(p).floor().as_ivec3()));
    let nose = phys::tangent(fwd, up, DVec3::X).cross(up);
    [3.0, 3.5, 4.0, 4.5].into_iter().find_map(|far| {
        let mid = eye + fwd * far;
        let foot = mid - up * 1.1;
        let open = (1..=10).all(|k| !shut(eye + fwd * far * (k as f64 / 10.0))) && !in_ship(w, foot, up);
        let deep = (foot - w.bodies[air.body].centre).length() > w.gas_floor(air.body);
        (open && deep).then(|| Drive { vel: carried(w, foot), ..Drive::at(w, foot, nose) })
    })
}

/// The ship a craft at `p` can be hung on: the nearest whose cells lie within `HANGS` m of it.
pub fn by_ship(w: &World, p: DVec3) -> Option<u32> {
    let far = |b: &crate::rigid::Rigid| {
        let l = b.to_local(p);
        (l - l.clamp(DVec3::ZERO, b.dims.as_dvec3())).length()
    };
    let near = w.rigid.list.iter().filter(|b| b.loose.is_none() && b.shape.as_ref().is_some_and(|s| s.ship)).map(|b| (far(b), b.id));
    near.filter(|n| n.0 <= HANGS).min_by(|a, b| a.0.total_cmp(&b.0)).map(|n| n.1)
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
