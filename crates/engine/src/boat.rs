//! The boat (the developer, 2026-12-24): an open electric boat for two with a crate at its stern, a craft of `rover::KINDS`. It lies on whatever liquid
//! is under it (`World::fluid_surface`): over Titan's slow giant waves it climbs and leans, a flood lifts it, a pump that empties its pond sets it
//! down. It floats on water as on methane, not on lava. Run up on a shore it stands, and creeps back off.
use crate::phys;
use crate::rover::{self, Drive, Stick};
use crate::same::{self, Same};
use crate::world::World;
use glam::DVec3;

/// The item, and the model it is drawn as.
pub const ITEM: &str = "boat";
/// The fastest it goes ahead and back, m/s, and with an empty battery or aground (taste defaults).
pub const FAST: f64 = 16.0;
const BACK: f64 = 4.0;
const CRAWL: f64 = 2.0;
/// Metres a full battery takes it (taste default: a few times across Titan's greatest sea).
pub const RANGE: f64 = 16_000.0;
/// Where its two sit, the driver first: right of its middle, over its keel, ahead, m.
pub const SEATS: [[f64; 3]; 2] = [[0.0, 0.62, -0.15], [0.0, 0.62, -1.0]];
/// Half its length and width, m, and how deep its keel lies.
pub const LONG: f64 = 2.3;
pub const WIDE: f64 = 0.95;
const DRAFT: f64 = 0.35;
/// Speeding up, slowing without power, and by the brake, m/s2; how fast it stops going sideways, a second.
const PUSH: f64 = 3.2;
const DRAG: f64 = 0.7;
const BRAKE: f64 = 5.0;
const KEEL: f64 = 1.6;
/// Turning at speed, rad/s, and how fast the rudder comes over, a second.
const TURN: f64 = 0.75;
const RUDDER: f64 = 2.5;
/// How hard the liquid bears it up, a second each: its spring and its damping (critical, so it neither bobs on nor is thrown off a crest).
const LIFT: f64 = 8.0;
const FALL: f64 = 60.0;

/// The liquid's top over the level of `p`, m, looked for from a little over it to some metres under; None on dry ground, high in the air and on lava.
fn top(w: &World, p: DVec3, up: DVec3) -> Option<f64> {
    let c = w.bodies[w.block_at(p).body as usize].centre;
    [2.5, 1.2, 0.3, -0.5, -1.5, -3.0].iter().find_map(|h| {
        let q = p + up * *h;
        let (r, _) = w.fluid_surface(q).filter(|_| !w.lava_at(q))?;
        Some(r - (p - c).length())
    })
}

/// How many points of its hull at `pos` are in a block: none where it fits.
fn caught(w: &World, pos: DVec3, fwd: DVec3, up: DVec3) -> usize {
    let right = fwd.cross(up);
    let mut n = 0;
    for (f, r) in [(1.0, 0.0), (0.6, 0.9), (0.6, -0.9), (0.0, 1.0), (0.0, -1.0), (0.0, 0.0), (-1.0, 0.9), (-1.0, -0.9), (-1.0, 0.0)] {
        let p = pos + fwd * (f * LONG) + right * (r * WIDE);
        n += [0.55, 1.4].iter().filter(|h| rover::solid(w, w.block_at(p + up * **h))).count();
    }
    n
}

/// Put down on liquid alone, where its hull has room.
pub fn put(w: &World, at: DVec3, fwd: DVec3) -> Option<Drive> {
    let up = phys::up(w, at);
    let d = Drive::at(w, at + up * (top(w, at, up)? - DRAFT), fwd);
    (caught(w, d.pos, d.fwd, up) == 0).then_some(d)
}

/// The server's look at its driver's word: through open cells, and over liquid or ground, not through the air.
pub fn clear(w: &World, from: DVec3, to: DVec3) -> bool {
    let open = |p: DVec3| !rover::solid(w, w.block_at(p + phys::up(w, p) * 1.2));
    let n = ((to - from).length() / 0.5).ceil().max(1.0) as usize;
    let up = phys::up(w, to);
    let rises = (to - from).dot(up) > 0.05;
    let borne = || top(w, to, up).is_some_and(|h| h > -1.5) || rover::ground(w, to, up).is_none_or(|h| h > -1.5);
    open(to) && (!open(from) || (1..n).all(|k| open(from.lerp(to, k as f64 / n as f64)))) && (!rises || borne())
}

/// `dt` seconds of sailing (`rover::Kind::step`).
pub fn step(w: &World, d: &mut Drive, s: Stick, dt: f64) -> (f64, f64) {
    let (up, g) = phys::pull(w, d.pos);
    if g < 1e-3 || dt <= 0.0 {
        return (0.0, 0.0);
    }
    d.fwd = phys::tangent(d.fwd, up, d.fwd);
    let right = d.fwd.cross(up);
    let (mut v, mut side, mut rise) = (d.vel.dot(d.fwd), d.vel.dot(right), d.vel.dot(up));
    let afloat = top(w, d.pos, up).filter(|h| *h > 0.0);
    d.steer += (s.left.clamp(-1.0, 1.0) * 0.6 - d.steer) * (1.0 - (-RUDDER * dt).exp_same());
    let go = if s.brake { 0.0 } else { s.go.clamp(-1.0, 1.0) };
    let bears = afloat.is_some() || d.on;
    let mut drove = 0.0;
    if bears {
        let most = if s.empty || afloat.is_none() { CRAWL } else if go < 0.0 { BACK } else { FAST };
        let to = go * most;
        let by = if s.brake { BRAKE } else if go == 0.0 { DRAG } else if v.abs() > to.abs() && v * to >= 0.0 { DRAG * 2.0 } else { PUSH };
        // (run down it slows as fast as the server's allowance does, `rover::ROLL`)
        let by = if s.empty && v.abs() > CRAWL && !s.brake { by.max(rover::ROLL * 1.1) } else { by };
        // (aground its hull holds)
        let by = if afloat.is_none() && v.abs() > CRAWL { 8.0 } else { by };
        v += (to - v).clamp(-by * dt, by * dt);
        side *= (-KEEL * dt).exp_same();
        // (a hurricane takes along what floats and is not held by its brake: so never one nobody drives)
        if afloat.is_some() && !s.brake {
            let wind = crate::hurricane::felt(w, d.pos + up);
            if wind != DVec3::ZERO {
                v += (wind.dot(d.fwd) - v) * (crate::hurricane::ALONG * dt).min(1.0);
                side += (wind.dot(right) - side) * (crate::hurricane::ACROSS * dt).min(1.0);
            }
        }
        if go != 0.0 {
            drove = v.abs() * dt;
        }
        // (its motor turns with the rudder: it comes round slowly at a standstill too)
        let turn = d.steer / 0.6 * TURN * if v < -0.2 { -0.5 } else { 0.35 * go.abs() + (v / 8.0).min(1.0) }.clamp(-1.0, 1.0);
        let to = same::turn(up, turn * dt) * d.fwd;
        if turn != 0.0 && caught(w, d.pos, to, up) <= caught(w, d.pos, d.fwd, up) {
            // (what way it had goes on, and the keel turns that round)
            let level = d.fwd * v + right * side;
            d.fwd = to;
            (v, side) = (level.dot(to), level.dot(to.cross(up)));
        }
    }
    let level = d.fwd * v + d.fwd.cross(up) * side;
    let held = caught(w, d.pos, d.fwd, up);
    let free = |p: DVec3| caught(w, p, d.fwd, up) <= held;
    let mut went = level;
    if !free(d.pos + level * dt) {
        // along the wall it met, as the rover
        let (bi, face, q) = w.grid_at(d.pos);
        let b = &w.bodies[bi];
        let line = |i: f64, j: f64| (b.dir(face, q.x + i, q.y + j) - b.dir(face, q.x - i, q.y - j)).reject_from(up).normalize_or_zero();
        went = [line(0.5, 0.0), line(0.0, 0.5)].into_iter().map(|x| x * level.dot(x)).filter(|l| free(d.pos + *l * dt)).max_by(|a, b| a.length().total_cmp(&b.length())).unwrap_or(DVec3::ZERO);
    }
    let struck = (level - went).length();
    d.pos += went * dt;
    // up and down: borne by the liquid, held by the ground, or falling
    let ends = |d: &Drive| {
        let r = d.fwd.cross(up);
        let at = |f: f64, s: f64| top(w, d.pos + d.fwd * (f * LONG * 0.8) + r * (s * WIDE * 0.9), up);
        Some([at(1.0, 0.0)?, at(-1.0, 0.0)?, at(0.0, 1.0)?, at(0.0, -1.0)?])
    };
    let lies = ends(d);
    let level = lies.map(|h| h.iter().sum::<f64>() / 4.0).or_else(|| top(w, d.pos, up)).filter(|h| *h > 0.0);
    match level {
        Some(h) => rise += (LIFT * LIFT * (h - DRAFT) - 2.0 * LIFT * rise).max(-g) * dt,
        None => rise = (rise - g * dt).max(-FALL),
    }
    let mut h = rise * dt;
    d.on = false;
    if let Some(floor) = rover::ground(w, d.pos, up) {
        if h <= floor {
            // (up a shore no faster than it runs at it)
            (h, d.on) = (floor.min(h.max(0.0) + (went.length() + 1.0) * dt), true);
            rise = rise.max(0.0);
        }
    }
    d.pos += up * h;
    d.vel = went + up * rise;
    // it lies as the liquid under its ends does, lifts its nose with speed and leans into a turn
    let lean = match lies.filter(|_| level.is_some()) {
        Some([a, b, r, l]) => {
            let (pitch, roll) = ((a - b) / (1.6 * LONG) + 0.05 * (v / FAST).clamp(0.0, 1.0), (r - l) / (1.8 * WIDE) - 0.22 * d.steer * (v / FAST).clamp(-1.0, 1.0));
            (up - d.fwd * pitch.clamp(-0.6, 0.6) + d.fwd.cross(up) * -roll.clamp(-0.6, 0.6)).normalize()
        }
        None => up,
    };
    d.up = (d.up + (lean - d.up) * (1.0 - (-3.0 * dt).exp_same())).normalize_or(up);
    (drove, struck)
}
