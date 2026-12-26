//! The player drone ([draft]): a drone set down at a base, on any world, that a player far away works through as if they stood there: it
//! digs, builds, carries and opens machines with slots of its own. It hovers instead of walking, and gets no farther than the robots of the
//! station network over its pad (`robots::REACH_M`). The server puts the pilot's own `Client` into it (`server::avatars`), so every rule
//! of play holds for it unasked; the client steps it with the same `steer` and `hold`.
use crate::phys::{self, Input, Player};
use crate::robots::REACH_M;
use crate::world::{Block, World};
use glam::DVec3;
use serde::{Deserialize, Serialize};

/// The block it is put down as: its pad.
pub const PAD: &str = "player drone";
/// The tool built into it, in its first slot for good (`items::fixed`).
pub const ARM: &str = "drone arm";
/// The model it is drawn as.
pub const MODEL: &str = "player drone body";
/// How fast it flies, m/s, and with the sprint key held (taste defaults).
pub const SPEED: f64 = 6.0;
pub const FAST: f64 = 12.0;

/// What the server tells the pilot of the drone they work through.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Told {
    pub pad: Block,
    pub name: String,
    /// The middles of the robot stations that hold it, in its world's frame.
    pub posts: Vec<[f64; 3]>,
    /// Worked from a drone console, not over a relay satellite or beside its pad.
    pub console: bool,
}

/// The step's input as the drone takes it: always in flight, at one of its two speeds, with nothing that is worn helping.
pub fn steer(inp: Input) -> Input {
    let fly = if inp.fly as f64 > SPEED { FAST } else { SPEED } as f32;
    Input { fly, sprint: false, jet: false, wings: 0.0, hook: None, haste: 0.0, ..inp }
}

/// Whether a robot station of `posts` reaches `p`.
pub fn covered(posts: &[DVec3], p: DVec3) -> bool {
    posts.iter().any(|s| s.distance(p) <= REACH_M)
}

/// After a step from `was`: the drone held inside the robots' reach, sliding along its edge. One already outside (a station was taken down)
/// may still come nearer.
pub fn hold(world: &World, posts: &[DVec3], was: DVec3, p: &mut Player) {
    if covered(posts, p.pos) {
        return;
    }
    let near = |q: DVec3| posts.iter().copied().min_by(|a, b| a.distance(q).total_cmp(&b.distance(q)));
    let Some(s) = near(p.pos) else {
        (p.pos, p.vel) = (was, DVec3::ZERO);
        return;
    };
    let (out, reach) = (p.pos - s, REACH_M.max(near(was).map_or(0.0, |s| s.distance(was))));
    if out.length() > reach {
        let on = s + out.normalize_or(p.up) * (reach - 1e-6);
        p.pos = if phys::blocked(world, on) { was } else { on };
        let n = out.normalize_or(p.up);
        p.vel -= n * p.vel.dot(n).max(0.0);
    }
}

/// Where its feet are over its pad.
pub fn home(world: &World, pad: Block) -> DVec3 {
    // (just over the pad's top, half way to the next cell: cells are not a metre high everywhere)
    let (c, over) = (world.block_centre(pad), world.block_centre(Block { pos: pad.pos + glam::IVec3::Z, ..pad }));
    c.lerp(over, 0.5) + phys::up(world, c) * 0.05
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flown any way for long it stays inside the reach of its stations, slides along the edge, passes from one's to the next's, and one left
    /// outside comes back in and no farther out.
    #[test]
    fn it_stays_where_the_robots_reach() {
        let w = World::new(256, 64, 7);
        let feet = w.bodies[1].spawn_point();
        let up = phys::up(&w, feet);
        let side = up.any_orthonormal_vector();
        let base = feet + up * 20.0;
        let posts = [base, base + side * 50.0];
        let fly = |p: &mut Player, inp: Input, secs: f64, posts: &[DVec3]| {
            for _ in 0..(secs / phys::DT) as usize {
                let was = p.pos;
                phys::step(&w, p, &steer(inp), phys::DT);
                hold(&w, posts, was, p);
            }
        };
        let rise = Input { jump: true, fly: FAST as f32, ..Default::default() };
        let mut p = Player::at(base, side);
        fly(&mut p, rise, 1.0, &posts);
        let rose = (p.pos - base).dot(up);
        assert!((FAST * 0.8..FAST * 1.05).contains(&rose), "{rose} m in a second");
        fly(&mut p, rise, 5.0, &posts);
        assert!((p.pos.distance(base) - REACH_M).abs() < 0.1, "{}", p.pos.distance(base));
        // along the edge, not stuck on it; over to the other station and to the end of that one's reach
        let ahead = Input { mv: [1.0, 0.0], fwd: side.as_vec3().to_array(), fly: FAST as f32, ..Default::default() };
        fly(&mut p, ahead, 12.0, &posts);
        assert!(p.pos.distance(posts[1]) < REACH_M + 0.01 && (p.pos - posts[1]).dot(side) > 5.0, "{:?}", p.pos - posts[1]);
        // the second station gone: outside, it gets nearer and not farther
        let far = p.pos.distance(base);
        fly(&mut p, ahead, 1.0, &posts[..1]);
        assert!(p.pos.distance(base) <= far + 0.01);
        fly(&mut p, Input { mv: [-1.0, 0.0], ..ahead }, 1.0, &posts[..1]);
        assert!(p.pos.distance(base) < far - 4.0, "{} of {far}", p.pos.distance(base));
        // slow without the sprint key, and nothing asked: it hangs
        let mut p = Player::at(base, side);
        fly(&mut p, Input::default(), 2.0, &posts);
        assert!(p.pos.distance(base) < 0.05, "it hangs: {}", p.pos.distance(base));
    }
}
