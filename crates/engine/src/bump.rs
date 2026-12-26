//! Players, animals and rovers bump into each other ([draft]). Apes and animals shoulder one another aside, softly: nobody is ever held up by a friend in a
//! doorway. A craft (`rover`) is solid to them and to other craft, and one that drives into somebody throws them (`Server::run_down`). The server and a
//! player's own client step it alike from `World::bumps`, each from where it knows the others to be; what differs is a correction as any other.
use crate::herds;
use crate::phys::{self, Player};
use crate::rover::{self, Drive};
use crate::world::World;
use glam::DVec3;

/// Who a bump is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Player(u32),
    Animal(u32),
    Craft(u32),
}

/// One that others bump into: where its feet are, its up, how high it stands and what it covers of the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bump {
    pub who: Who,
    pub pos: DVec3,
    pub up: DVec3,
    pub high: f64,
    pub shape: Shape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// An ape's or an animal's: its radius, m.
    Round(f64),
    /// A craft's: the way ahead, half its width and half its length, m.
    Hull { fwd: DVec3, wide: f64, long: f64 },
}

/// A player's radius, and an animal's of scale 1 with its height, m.
pub const APE: f64 = phys::WIDTH * 0.5;
const ANIMAL: (f64, f64) = (0.32, 0.9);
/// The fastest two soft ones part, m/s: well under a walk, so one gets past the other anywhere.
const SOFT: f64 = 2.0;
/// The fastest one is moved out of a craft, m/s: over a sprint, so nobody runs into it.
const HARD: f64 = 9.0;
/// A step down of more than this holds a shoved one where it is, m: nobody is pushed off an edge.
const LEDGE: f64 = 1.05;
/// From this speed on a craft throws who it drives into, m/s, and what that takes from it, a share a second while they touch.
pub const THROWS: f64 = 4.0;
const DRAG: f64 = 3.0;
/// What an animal is hurt by it: a point for every so many m/s. (A player is thrown and not hurt: a taste default.)
const HURTS: f64 = 3.0;
/// Farther than this two never touch, m.
const FAR: f64 = 5.0;

impl Bump {
    pub fn player(world: &World, id: u32, feet: DVec3) -> Bump {
        Bump { who: Who::Player(id), pos: feet, up: phys::up(world, feet), high: phys::HEIGHT, shape: Shape::Round(APE) }
    }

    pub fn animal(world: &World, id: u32, feet: DVec3, scale: f64) -> Bump {
        Bump { who: Who::Animal(id), pos: feet, up: phys::up(world, feet), high: ANIMAL.1 * scale, shape: Shape::Round(ANIMAL.0 * scale) }
    }

    pub fn craft(id: u32, kind: u8, at: &Drive) -> Bump {
        let [wide, high, long] = rover::KINDS[kind as usize % rover::KINDS.len()].hull;
        Bump { who: Who::Craft(id), pos: at.pos, up: at.up, high, shape: Shape::Hull { fwd: at.fwd, wide, long } }
    }

    /// How deep one of radius `r` and height `high` with its feet at `p` is in it, and the level way out.
    fn depth(&self, p: DVec3, r: f64, high: f64) -> Option<(DVec3, f64)> {
        let d = p - self.pos;
        let h = d.dot(self.up);
        if h >= self.high || h <= -high {
            return None;
        }
        let flat = d - self.up * h;
        let (way, deep) = match self.shape {
            Shape::Round(own) => {
                let far = flat.length();
                (flat.normalize_or_zero(), own + r - far)
            }
            Shape::Hull { fwd, wide, long } => {
                let ahead = phys::tangent(fwd, self.up, fwd);
                let right = ahead.cross(self.up);
                let (x, z) = (flat.dot(right), flat.dot(ahead));
                let (side, end) = (wide + r - x.abs(), long + r - z.abs());
                if side < end { (right * 1f64.copysign(x), side) } else { (ahead * 1f64.copysign(z), end) }
            }
        };
        (deep > 0.0).then_some((way, deep))
    }

    fn soft(&self) -> bool {
        matches!(self.shape, Shape::Round(_))
    }
}

/// `p`, who is `me`, of radius `r` and height `high`, `dt` seconds on out of whom it is in. Aboard a ship nobody is: its corridors are narrow, and it moves.
/// Whether it was moved.
pub fn shove(world: &World, p: &mut Player, me: Who, (r, high): (f64, f64), dt: f64) -> bool {
    let near = |b: &&Bump| b.who != me && b.pos.distance_squared(p.pos) < FAR * FAR;
    if !world.bumps.iter().any(|b| near(&b)) || p.beside.is_some() || world.rigid.deck(p.pos).is_some() {
        return false;
    }
    let up = phys::up(world, p.pos);
    let mut go = DVec3::ZERO;
    let at = p.pos;
    for b in world.bumps.iter().filter(|b| b.who != me && b.pos.distance_squared(at) < FAR * FAR) {
        let Some((way, deep)) = b.depth(at, r, high) else { continue };
        // (in one place, as two who joined at the spawn: each its own way)
        let way = if way == DVec3::ZERO { apart(me, b.who, up) } else { way };
        let fast = if b.soft() { SOFT * (0.25 + deep / (2.0 * APE)).min(1.0) } else { HARD };
        go += way * deep.min(fast * dt);
        if !b.soft() {
            p.vel -= way * p.vel.dot(way).min(0.0);
        }
    }
    let go = go - up * go.dot(up);
    let to = p.pos + go;
    if go.length_squared() < 1e-12 || p.on_ground && !phys::blocked(world, to - up * LEDGE) {
        return false;
    }
    phys::slide(world, &mut p.pos, go);
    p.pos != at
}

/// The way `me` parts from `other` where both stand in one place: the opposite of the other's.
fn apart(me: Who, other: Who, up: DVec3) -> DVec3 {
    let n = |w: Who| match w {
        Who::Player(id) => (0, id),
        Who::Animal(id) => (1, id),
        Who::Craft(id) => (2, id),
    };
    let side = up.any_orthonormal_vector();
    if n(me) < n(other) { side } else { -side }
}

/// Craft `id` of kind `kind`, which a step of `dt` seconds took from `was` to `now`: no deeper into another craft, and slowed by who it ploughs through. How
/// hard it struck the other, m/s.
pub fn halt(world: &World, id: u32, kind: u8, was: &Drive, now: &mut Drive, dt: f64) -> f64 {
    let [wide, high, long] = rover::KINDS[kind as usize % rover::KINDS.len()].hull;
    let (mut struck, at) = (0f64, now.pos);
    // (its hull as circles along it, close enough for a bumper)
    let n = ((long - wide) / (0.7 * wide)).ceil().max(0.0) as i32;
    let deep = |d: &Drive, b: &Bump| {
        let along = |k: i32| if n == 0 { 0.0 } else { (long - wide) * (2 * k - n) as f64 / n as f64 };
        (0..=n).filter_map(|k| b.depth(d.pos + d.fwd * along(k), wide, high)).max_by(|a, b| a.1.total_cmp(&b.1))
    };
    for b in world.bumps.iter().filter(|b| b.who != Who::Craft(id) && b.pos.distance_squared(at) < 4.0 * FAR * FAR) {
        let Some((way, d)) = deep(now, b) else { continue };
        if b.soft() {
            if now.vel.length() > THROWS {
                now.vel *= 1.0 - (DRAG * dt).min(1.0);
            }
            continue;
        }
        let before = deep(was, b).map(|w| w.1);
        // (come down on it, or put down in it: it slides off, at no more than a walk)
        let over = before.is_none() && (was.pos - b.pos).dot(b.up) >= b.high * 0.5;
        let off = if over || before.is_some() { d.min(phys::WALK * dt) } else { 0.0 };
        now.pos += way * off;
        if !over && d - off > before.unwrap_or(0.0) + 1e-6 {
            struck = struck.max(-now.vel.dot(way));
            (now.pos, now.fwd) = (was.pos, was.fwd);
            now.vel -= way * now.vel.dot(way).min(0.0);
        }
    }
    struck
}

/// Whom craft `b`, at `vel`, throws: those it touches as it drives at them, with where the blow comes from and how hard it is, m/s.
pub fn thrown<'a>(world: &'a World, b: &'a Bump, vel: DVec3) -> impl Iterator<Item = (Who, DVec3, f64)> + 'a {
    let fast = vel.length();
    world.bumps.iter().filter(move |o| o.soft() && fast > THROWS && o.pos.distance_squared(b.pos) < FAR * FAR).filter_map(move |o| {
        let Shape::Round(r) = o.shape else { return None };
        b.depth(o.pos, r + 0.15, o.high)?;
        // (from behind its middle: ahead of it and a little aside; who it has passed is left alone)
        let way = vel / fast;
        ((o.pos - b.pos).dot(way) > 0.0).then(|| (o.who, b.pos - way * 2.0, (fast * 0.7).min(9.0)))
    })
}

/// The points a blow of a craft at `fast` m/s takes from an animal.
pub fn points(fast: f64) -> u8 {
    (fast / HURTS).clamp(1.0, 20.0) as u8
}

/// The radius and height of an animal of `scale`.
pub fn animal(scale: f64) -> (f64, f64) {
    (ANIMAL.0 * scale, ANIMAL.1 * scale)
}

impl herds::Herds {
    /// The awake animals within 8 m of any of `near`, as `World::bumps` has them; a fish is none.
    pub fn bumps(&self, world: &World, near: &[DVec3], out: &mut Vec<Bump>) {
        if near.is_empty() {
            return;
        }
        for a in self.awake_animals(self.clock).filter(|a| near.iter().any(|p| p.distance_squared(a.p.pos) < 64.0)) {
            if let Some(k) = self.kinds.get(a.kind as usize).filter(|k| !k.swims) {
                out.push(Bump::animal(world, a.id, a.p.pos, k.scale));
            }
        }
    }
}
