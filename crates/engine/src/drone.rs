//! The camera drone ([draft]): a small craft kept at a drone dock, flown from a drone console on this planet or another, its picture
//! filling the pilot's view while the pilot's body stays at the console. It pushes itself about on jets of cold gas, so it flies
//! where there is no air. The pilot's client flies it (`step`) and tells the server, which holds it to its speed, its range and
//! the open cells (`clear`, `server::drones`).
use crate::same::Same;
use crate::blocks::BLOCKS;
use crate::phys;
use crate::world::{Block, World};
use glam::DVec3;
use serde::{Deserialize, Serialize};

pub const CONSOLE: &str = "drone console";
pub const DOCK: &str = "drone dock";
/// The model it is drawn as.
pub const MODEL: &str = "camera drone";
/// How fast it flies, m/s, and with the sprint key held (taste defaults).
pub const SPEED: f64 = 9.0;
pub const FAST: f64 = 26.0;
/// How far from its dock the dock's radio holds it, m.
pub const RANGE: f64 = 400.0;
/// The same with a relay satellite over its body (`orbit::Does::Relay`; taste default).
pub const RELAYED: f64 = 1200.0;
/// Seconds a full battery flies it, and how many times as fast a dock with power fills it while nobody flies it.
pub const BATTERY_S: f64 = 900.0;
pub const CHARGE: f64 = 4.0;
/// Half its width, m: how near its middle comes to a block.
pub const HALF: f64 = 0.3;
/// With less than this left of the way to another world nobody aboard goes to a drone, seconds: they would be back at once.
pub const LEAST_S: f64 = 40.0;
/// Seconds it takes to come most of the way to the speed asked for.
const EASE_S: f64 = 0.2;

/// What a pilot asks of the server beside opening the console (`ToServer::Use`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// The drone of `dock` is here now, looking there.
    Fly { dock: Block, pos: [f64; 3], fwd: [f32; 3], pitch: f32 },
    /// The next drone free to fly (true), or the one before.
    Next(bool),
    /// Back over its dock.
    Home,
    /// The console left; the drone hangs where it is.
    Leave,
    /// From the map: the view of the drone that is this `ship::Place` there, by a console close by or a relay satellite; a player drone is worked
    /// through (`avatar`).
    Look(u64),
    /// Any drone, for one aboard a ship on its way between two worlds (`server::remote`): the one had last, else the nearest thing to it. Last variant.
    Call,
}

/// What the server tells a pilot.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Told {
    /// The view is this drone's now.
    Link(Feed),
    /// The drone is here: it was somewhere it cannot be, or was sent home.
    At { dock: Block, pos: [f64; 3], fwd: [f32; 3] },
    /// Its battery, a share of full, once a second.
    Battery(f32),
    /// The view is the pilot's own again; why, when it was not the pilot who left.
    Off(Option<String>),
}

/// The drone consoles with a player at `at` in reach.
pub fn consoles(w: &World, at: DVec3) -> Vec<Block> {
    let (mid, r) = (w.block_at(at), crate::items::BENCH_REACH.ceil() as i32);
    let mut near = Vec::new();
    for x in -r..=r {
        for y in -r..=r {
            for z in -r..=r {
                let b = Block { pos: mid.pos + glam::IVec3::new(x, y, z), ..mid };
                if b.pos.z >= 0 && BLOCKS.get(w.block(b)).is_some_and(|d| d.name == CONSOLE) && w.block_centre(b).distance(at) <= crate::items::BENCH_REACH {
                    near.push(b);
                }
            }
        }
    }
    near
}

/// A drone taken over: its console and dock, its name, which it is of how many, where it is, its battery (a share of full).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Feed {
    /// None: looked through from the map, over a relay satellite.
    pub console: Option<Block>,
    pub dock: Block,
    pub name: String,
    pub nth: (u16, u16),
    pub pos: [f64; 3],
    pub fwd: [f32; 3],
    pub pitch: f32,
    pub battery: f32,
}

/// A drone as those near it see it: its dock (which tells it from another), where it is and looks.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub dock: Block,
    /// A player drone (`avatar`), its dock its pad: another model.
    pub player: bool,
    pub pos: [f64; 3],
    pub fwd: [f32; 3],
}

/// A drone in flight: its middle, its motion, the level way it faces and its camera's pitch over the level, radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub pos: DVec3,
    pub vel: DVec3,
    pub fwd: DVec3,
    pub pitch: f64,
}

/// What the pilot's keys ask: ahead and to the right, up, and fast.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stick {
    pub ahead: f64,
    pub right: f64,
    pub up: f64,
    pub fast: bool,
}

/// Where the drone of the dock in cell `dock` waits: hung a metre over it.
pub fn home(w: &World, dock: Block) -> DVec3 {
    let c = w.block_centre(dock);
    c + phys::up(w, c)
}

fn solid(w: &World, p: DVec3) -> bool {
    let b = w.block_at(p);
    b.pos.z < 0 || BLOCKS.solid(w.block(b))
}

/// Whether the drone fits at `p`: its middle and its six ends in open cells.
pub fn open(w: &World, p: DVec3) -> bool {
    let up = phys::up(w, p);
    let a = up.any_orthonormal_vector();
    let b = up.cross(a);
    !solid(w, p) && [up, -up, a, -a, b, -b].iter().all(|d| !solid(w, p + *d * HALF))
}

/// Whether the drone's middle can go straight from `from` to `to` through open cells (the server's check: looser than `open`, so a
/// slide round a corner told in one message passes). One caught in a block put where it was may leave it.
pub fn clear(w: &World, from: DVec3, to: DVec3) -> bool {
    let n = ((to - from).length() / 0.25).ceil().max(1.0) as usize;
    !solid(w, to) && (solid(w, from) || (1..n).all(|k| !solid(w, from.lerp(to, k as f64 / n as f64))))
}

/// How far a drone may be from its dock, with a relay satellite over its body or not.
pub fn reach(relayed: bool) -> f64 {
    if relayed { RELAYED } else { RANGE }
}

/// Flies the drone of `dock` for `dt` seconds: eased to the speed asked for, sliding along what it meets, and no farther than `reach`;
/// one already past it (its relay satellite came down) flies on, but no farther out.
pub fn step(w: &World, dock: Block, f: &mut Flight, s: Stick, reach: f64, dt: f64) {
    let up = phys::up(w, f.pos);
    f.fwd = phys::tangent(f.fwd, up, f.fwd);
    let way = f.fwd * s.ahead + f.fwd.cross(up) * s.right + up * s.up;
    let want = way.clamp_length_max(1.0) * if s.fast { FAST } else { SPEED };
    f.vel += (want - f.vel) * (1.0 - (-dt / EASE_S).exp_same());
    let from = f.pos;
    let go = f.vel * dt;
    let n = (go.length() / 0.2).ceil().max(1.0);
    // (caught in a block put where it was: it flies out through it)
    let caught = !open(w, f.pos);
    for _ in 0..n as usize {
        let d = go / n;
        if caught || open(w, f.pos + d) {
            f.pos += d;
            continue;
        }
        // what is left of the way along each of three axes
        let a = up.any_orthonormal_vector();
        for x in [up, a, up.cross(a)] {
            let part = x * d.dot(x);
            if open(w, f.pos + part) {
                f.pos += part;
            }
        }
    }
    // the radio's reach: held on it, sliding along
    let base = w.block_centre(dock);
    let out = f.pos - base;
    let reach = reach.max(from.distance(base));
    if out.length() > reach {
        let on = base + out.normalize() * reach;
        f.pos = if open(w, on) { on } else { from };
    }
    if dt > 0.0 {
        f.vel = (f.pos - from) / dt;
    }
    f.fwd = phys::tangent(f.fwd, phys::up(w, f.pos), f.fwd);
}

/// The radio's strength this far from the dock, 1 to 0 at its `reach`: full over the first half.
pub fn signal(d: f64, reach: f64) -> f64 {
    (2.0 - 2.0 * d / reach).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::AIR;
    use glam::IVec3;

    /// A dock on the ground of Luna on the noise land, and that world.
    fn on_luna() -> (World, Block) {
        let mut w = World::new(256, 64, 7);
        let feet = w.bodies[1].spawn_point();
        let dock = w.block_at(feet + phys::up(&w, feet) * 0.5);
        w.set_block(dock, BLOCKS.id(DOCK));
        (w, dock)
    }

    fn fly(w: &World, dock: Block, f: &mut Flight, s: Stick, secs: f64) {
        for _ in 0..(secs * 60.0) as usize {
            step(w, dock, f, s, RANGE, 1.0 / 60.0);
        }
    }

    #[test]
    fn it_climbs_flies_ahead_and_is_held_at_its_range() {
        let (w, dock) = on_luna();
        let start = home(&w, dock);
        assert!(open(&w, start), "over its dock it hangs in the open");
        let mut f = Flight { pos: start, vel: DVec3::ZERO, fwd: phys::up(&w, start).any_orthonormal_vector(), pitch: 0.0 };
        fly(&w, dock, &mut f, Stick { up: 1.0, ..Default::default() }, 3.0);
        let rose = (f.pos - start).dot(phys::up(&w, start));
        assert!((SPEED * 2.6..SPEED * 3.0).contains(&rose), "{rose} m in 3 s");
        let was = f.pos;
        fly(&w, dock, &mut f, Stick { ahead: 1.0, fast: true, ..Default::default() }, 1.0);
        assert!(f.pos.distance(was) > FAST * 0.7, "{}", f.pos.distance(was));
        assert!(f.fwd.dot(phys::up(&w, f.pos)).abs() < 1e-9, "it stays level over the round ground");
        fly(&w, dock, &mut f, Stick { up: 1.0, fast: true, ..Default::default() }, 40.0);
        assert!((f.pos.distance(w.block_centre(dock)) - RANGE).abs() < 0.5, "{}", f.pos.distance(w.block_centre(dock)));
        assert_eq!((signal(0.0, RANGE), signal(RANGE, RANGE)), (1.0, 0.0));
        // one left past its reach by its relay satellite coming down is not thrown back, and gets no farther out
        let up = phys::up(&w, f.pos);
        f.pos += up * 300.0;
        let far = f.pos.distance(w.block_centre(dock));
        step(&w, dock, &mut f, Stick { up: 1.0, ..Default::default() }, RANGE, 0.05);
        assert!((f.pos.distance(w.block_centre(dock)) - far).abs() < 0.01);
        f.vel = DVec3::ZERO;
        for _ in 0..20 {
            step(&w, dock, &mut f, Stick { up: -1.0, ..Default::default() }, RANGE, 0.05);
        }
        assert!(f.pos.distance(w.block_centre(dock)) < far - 3.0, "back in under its own power");
    }

    #[test]
    fn blocks_stop_it_and_the_check_agrees() {
        let (mut w, dock) = on_luna();
        // a floor three cells over the dock, wide
        for x in -4..=4 {
            for y in -4..=4 {
                w.set_block(Block { pos: dock.pos + IVec3::new(x, y, 4), ..dock }, BLOCKS.id("stone"));
            }
        }
        let start = home(&w, dock);
        let mut f = Flight { pos: start, vel: DVec3::ZERO, fwd: phys::up(&w, start).any_orthonormal_vector(), pitch: 0.0 };
        fly(&w, dock, &mut f, Stick { up: 1.0, fast: true, ..Default::default() }, 2.0);
        assert!(open(&w, f.pos) && w.block_at(f.pos).pos.z == dock.pos.z + 3, "under the roof: {:?}", w.block_at(f.pos));
        let over = f.pos + phys::up(&w, f.pos) * 3.0;
        assert!(!clear(&w, f.pos, over) && clear(&w, start, f.pos), "no way through the roof, a way to it");
        // walled in where it hangs, it gets out
        let b = w.block_at(f.pos);
        w.set_block(b, BLOCKS.id("stone"));
        fly(&w, dock, &mut f, Stick { up: -1.0, ..Default::default() }, 0.5);
        assert!(open(&w, f.pos), "out again");
        w.set_block(b, AIR);
    }
}
