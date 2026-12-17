//! Server: the lift ([draft]): a platform block that, used with power, carries the player on it up or down its shaft to the
//! next stop, sitting on its floor as on a chair, and stands it on the lift there.
use super::*;

/// How fast a lift rides, m/s.
pub(super) const SPEED: f64 = 2.0;
/// The most layers a lift rides in one go.
const REACH: i32 = 64;

/// A lift under way: its rider, the cells it left from and goes to, and the metres it has come.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lift {
    rider: u32,
    from: Block,
    to: Block,
    went: f64,
    /// The cell the platform block stands in now.
    at: Block,
}

/// Whether block m is a lift, dark or powered.
pub(super) fn is_lift(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.name == "lift" || d.name == "lift lit")
}

/// The layer `k` cells over cell b (under it for a negative k).
fn over(b: Block, k: i32) -> Block {
    Block { pos: b.pos + glam::IVec3::Z * k, ..b }
}

/// Where the lift in cell `b` rides to: the next stop up, else the next down, else none. A stop is a layer the
/// platform can take the place of a floor in: a solid cell beside it with two free over that one (somewhere to walk
/// out); the shaft's end, the last layer before a solid one, is a stop too (none open to the sky). The shaft, and two layers over the
/// platform for its rider, must be free all the way.
pub(super) fn stop(world: &World, b: Block) -> Option<Block> {
    // (the lift's own cell is free to it: it leaves it)
    let free = |c: Block| c == b || !BLOCKS.solid(world.block(c));
    let floor = |k: i32| {
        let c = over(b, k);
        [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().map(|(i, j)| Block { pos: c.pos + glam::IVec3::new(i, j, 0), ..c }).any(|n| !free(n) && free(over(n, 1)) && free(over(n, 2)))
    };
    // (a shaft open to the sky for `REACH` layers has no end to stop at)
    let ride = |dir: i32| {
        let mut last = None;
        for k in 1..=REACH {
            let k = k * dir;
            if !free(over(b, k)) || !free(over(b, k + 1)) || !free(over(b, k + 2)) {
                return last;
            }
            last = Some(over(b, k));
            if floor(k) {
                return last;
            }
        }
        None
    };
    ride(1).or_else(|| ride(-1))
}

impl Server {
    /// Client i uses the lift at `at`: within reach and alive, on a powered lift with somewhere to go, it sits on its floor and the lift
    /// sets off; else it is told why not.
    pub(super) fn use_lift(&mut self, i: usize, at: Block) {
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || c.seat.is_some() || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH || self.lifts.iter().any(|l| l.at == at) {
            return;
        }
        let why = if BLOCKS.get(self.world.block(at)).is_none_or(|d| d.name != "lift lit") {
            "the lift has no power"
        } else if let Some(to) = stop(&self.world, at) {
            let id = c.player.id;
            self.lifts.push(Lift { rider: id, from: at, to, went: 0.0, at });
            self.ride(self.lifts.len() - 1);
            return;
        } else {
            "the lift has nowhere to go: a free shaft over or under it"
        };
        self.clients[i].link.send(ToClient::Chat(why.into()));
    }

    /// Lift k's rider seated on its floor where it has come to.
    fn ride(&mut self, k: usize) {
        let l = self.lifts[k];
        let (a, b) = (self.world.block_centre(l.from), self.world.block_centre(l.to));
        let p = a + (b - a) * (l.went / a.distance(b)).min(1.0);
        let feet = p - phys::up(&self.world, p) * 0.4;
        let stand = self.world.block_centre(l.to) + phys::up(&self.world, b) * 0.5;
        if let Some(c) = self.clients.iter_mut().find(|c| c.player.id == l.rider) {
            c.seat = Some((feet, stand));
            (c.phys.pos, c.phys.vel) = (feet, DVec3::ZERO);
            c.player.pos = feet.to_array();
        }
    }

    /// Every lift a tick on: its platform block goes with it from cell to cell, its rider seated on it; at its stop the rider stands
    /// on it. One whose rider got off, left or died stops where it is.
    /// shortcut: not saved; a lift under way at a save stays in the cell it had reached, its rider seated (jump stands it up).
    pub(super) fn lifts(&mut self, changed: &mut Vec<(Block, u16)>) {
        let mut k = 0;
        while k < self.lifts.len() {
            let l = &mut self.lifts[k];
            let rider = self.clients.iter().find(|c| c.player.id == l.rider && c.seat.is_some() && c.vitals.dead.is_none());
            if rider.is_none() {
                self.lifts.swap_remove(k);
                continue;
            }
            l.went += SPEED * self.dt;
            let (a, b) = (self.world.block_centre(l.from), self.world.block_centre(l.to));
            let done = l.went >= a.distance(b);
            let p = a + (b - a) * (l.went / a.distance(b)).min(1.0);
            let now = if done { l.to } else { self.world.block_at(p - phys::up(&self.world, p) * 0.4) };
            let l = *l;
            if now != l.at && !BLOCKS.solid(self.world.block(now)) {
                let m = self.world.block(l.at);
                if is_lift(m) {
                    for (c, to) in [(l.at, engine::blocks::AIR), (now, m)] {
                        self.world.set_block(c, to);
                        changed.push((c, to));
                    }
                }
                self.lifts[k].at = now;
            }
            if done {
                let stand = b + phys::up(&self.world, b) * 0.5;
                if let Some(c) = self.clients.iter_mut().find(|c| c.player.id == l.rider) {
                    c.seat = None;
                    (c.phys.pos, c.phys.vel) = (stand, DVec3::ZERO);
                    c.player.pos = stand.to_array();
                }
                self.lifts.swap_remove(k);
                continue;
            }
            self.ride(k);
            k += 1;
        }
    }
}
