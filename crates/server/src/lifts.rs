//! Server: the lift ([draft]): a platform block that, used with power, carries the player on it up or down its shaft to the
//! next stop, sitting on its floor as on a chair, and stands it on the lift there.
use super::*;

/// How fast a lift rides, m/s.
pub(super) const SPEED: f64 = 2.0;
/// What a lift standing draws, W: its controls, enough to tell it lit by a network that can give power ([draft]).
pub(super) const STANDBY_W: f64 = 10.0;
/// The most layers a lift rides in one go.
const REACH: i32 = 64;
/// How long an empty car waits (a brown-out, a player in its way) before it gives up and stands where it is, s ([draft]).
pub(super) const GIVE_UP: f64 = 30.0;

/// A lift under way: its rider, the cells it left from and goes to, and the metres it has come.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lift {
    /// None for a car called or going on after a load, empty.
    rider: Option<u32>,
    from: Block,
    to: Block,
    went: f64,
    /// How long it has waited empty, s (`GIVE_UP`).
    waited: f64,
    /// The cell the platform block stands in now.
    pub(super) at: Block,
    /// The shaft's foot, whose network the ride draws on (`base`).
    pub(super) base: Block,
    /// The share of its draw the base's network gave at the last power step: under 1 (a brown-out) it waits.
    pub(super) power: f64,
}

pub(super) use engine::phys::is_lift;

impl Lift {
    /// An empty car waits a tick: whether it has waited `GIVE_UP` and gives up, standing where it is.
    fn wait(&mut self, dt: f64) -> bool {
        self.waited += dt;
        self.waited > GIVE_UP
    }
}

/// Whether shaft cell `c` of the car in `b` is beside a floor: a solid cell beside it with two free over that one.
fn floor(world: &World, b: Block, c: Block) -> bool {
    // (the lift's own cell is free to it: it leaves it)
    let free = |c: Block| c == b || !BLOCKS.solid(world.block(c));
    [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().map(|(i, j)| Block { pos: c.pos + glam::IVec3::new(i, j, 0), ..c }).any(|n| !free(n) && free(over(n, 1)) && free(over(n, 2)))
}

/// Whether shaft cell `c` (air, or the car in `b`) is a stop: beside a floor, or the shaft's foot or top end.
fn is_stop(world: &World, b: Block, c: Block) -> bool {
    let air = |c: Block| c == b || world.block(c) == engine::blocks::AIR;
    air(c) && (floor(world, b, c) || !air(over(c, -1)) || !(1..=3).all(|k| air(over(c, k))))
}

/// The base of the lift in cell `b`: its shaft's foot, the lowest cell of air (or the car) under it before one that is not.
/// shortcut: the foot, not the cell it was placed in (no state to keep or save); a car placed over an open drop rides on its foot's power.
pub(super) fn base(world: &World, b: Block) -> Block {
    (1..=REACH).map(|k| over(b, -k)).take_while(|&c| world.block(c) == engine::blocks::AIR).last().unwrap_or(b)
}

/// The cells beside `b` and `b` itself: a machine in one puts the cell on its network.
pub(super) fn touching(b: Block) -> impl Iterator<Item = Block> {
    [(0, 0, 0), (1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)].into_iter().map(move |(i, j, k)| Block { pos: b.pos + glam::IVec3::new(i, j, k), ..b })
}

/// The layer `k` cells over cell b (under it for a negative k).
fn over(b: Block, k: i32) -> Block {
    Block { pos: b.pos + glam::IVec3::Z * k, ..b }
}

/// Where the lift in cell `b` rides to: the next stop up, else the next down, else none. A stop is a layer the
/// platform can take the place of a floor in: a solid cell beside it with two free over that one (somewhere to walk
/// out); the shaft's end, the last layer before one that is not air, is a stop too (none open to the sky). The shaft, and two
/// layers over the platform for its rider, must be air all the way: a lift stops under a torch, a plant or water, never breaks it.
pub(super) fn stop(world: &World, b: Block) -> Option<Block> {
    let clear = |c: Block| c == b || world.block(c) == engine::blocks::AIR;
    let floor = |k: i32| floor(world, b, over(b, k));
    // (a shaft open to the sky for `REACH` layers has no end to stop at)
    let ride = |dir: i32| {
        let mut last = None;
        for k in 1..=REACH {
            let k = k * dir;
            if !clear(over(b, k)) || !clear(over(b, k + 1)) || !clear(over(b, k + 2)) {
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
    /// Client i uses the lift whose car is `at` by `used` (the car, or a cell of its shaft), within reach and alive. Standing on the
    /// car it rides it to the next stop (an empty car under way takes it on); else it calls the car, empty, to the stop at its
    /// own floor, the shaft cell under its feet or at them.
    pub(super) fn use_lift(&mut self, i: usize, at: Block, used: Block) {
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || c.seat.is_some() || self.world.block_centre(used).distance(c.phys.pos) > items::BENCH_REACH {
            return;
        }
        let feet = self.world.block_at(c.phys.pos + phys::up(&self.world, c.phys.pos) * 0.1);
        let id = c.player.id;
        let going = self.lifts.iter().position(|l| l.at == at);
        if feet == over(at, 1) {
            match going {
                Some(k) if self.lifts[k].rider.is_none() => {
                    self.lifts[k].rider = Some(id);
                    self.ride(k);
                }
                Some(_) => {}
                None => match stop(&self.world, at) {
                    Some(to) => self.set_off(i, Some(id), at, to),
                    None => self.clients[i].link.send(ToClient::Chat("the lift has nowhere to go: a free shaft over or under it".into())),
                },
            }
            return;
        }
        // a call, from a floor beside its shaft
        let col = Block { pos: glam::IVec3::new(at.pos.x, at.pos.y, feet.pos.z), ..at };
        if going.is_none() && feet.face == at.face && feet.body == at.body {
            if let Some(to) = [over(col, -1), col].into_iter().find(|&t| is_stop(&self.world, at, t)).filter(|&t| t != at) {
                self.set_off(i, None, at, to);
            }
        }
    }

    /// The car at `b`, loaded from a save, between stops: it goes on, empty, to the next.
    pub(super) fn lift_goes_on(&mut self, b: Block) {
        if is_lift(self.world.block(b)) && !is_stop(&self.world, b, b) {
            if let Some(to) = stop(&self.world, b) {
                self.set_off(usize::MAX, None, b, to);
            }
        }
    }

    /// The car at `at` sets off to `to` with `rider`, on its base's power; with none there client i is told so.
    pub(super) fn set_off(&mut self, i: usize, rider: Option<u32>, at: Block, to: Block) {
        // (it rides on its base's network: lit there or not is only known at the next power step, so a car lit itself sets off)
        let base = base(&self.world, at);
        let lit = BLOCKS.get(self.world.block(at)).is_some_and(|d| d.name == "lift lit");
        if !touching(base).any(|b| b != at && self.is_machine(b)) && !(base == at && lit) {
            if let Some(c) = self.clients.get(i) {
                c.link.send(ToClient::Chat("the lift has no power at its shaft's foot".into()));
            }
            return;
        }
        self.lifts.push(Lift { rider, from: at, to, went: 0.0, waited: 0.0, at, base, power: if lit { 1.0 } else { 0.0 } });
        self.ride(self.lifts.len() - 1);
    }

    /// Lift k's rider seated on its floor where it has come to.
    fn ride(&mut self, k: usize) {
        let l = self.lifts[k];
        let (a, b) = (self.world.block_centre(l.from), self.world.block_centre(l.to));
        let p = a + (b - a) * (l.went / a.distance(b)).min(1.0);
        let feet = p - phys::up(&self.world, p) * 0.4;
        let stand = self.world.block_centre(l.to) + phys::up(&self.world, b) * 0.5;
        if let Some(c) = self.clients.iter_mut().find(|c| Some(c.player.id) == l.rider) {
            c.seat = Some((feet, stand));
            (c.phys.pos, c.phys.vel) = (feet, DVec3::ZERO);
            c.player.pos = feet.to_array();
        }
    }

    /// Every lift a tick on: its platform block goes with it from cell to cell, its rider seated on it; at its stop the rider stands
    /// on it. One whose rider got off, left or died stops where it is. It waits while another player's feet or head is in the
    /// next cell; a cell that is not air, there or in the two over it, ends the ride where it has come to.
    /// A ride is not saved: its car is, and goes on after a load (`lift_goes_on`); its rider loads standing on it.
    pub(super) fn lifts(&mut self, changed: &mut Vec<(Block, u16)>) {
        let mut k = 0;
        while k < self.lifts.len() {
            // (its car dug or broken: nothing to ride)
            if !is_lift(self.world.block(self.lifts[k].at)) {
                self.lifts.swap_remove(k);
                continue;
            }
            // (an empty car takes a player whose feet are in it, one saved riding it, as its rider: not one in its way)
            if self.lifts[k].rider.is_none() {
                let at = self.lifts[k].at;
                if let Some(c) = self.clients.iter().find(|c| c.seat.is_none() && self.world.block_at(c.phys.pos) == at) {
                    self.lifts[k].rider = Some(c.player.id);
                    self.ride(k);
                }
            }
            let l = &mut self.lifts[k];
            let rider = self.clients.iter().find(|c| Some(c.player.id) == l.rider && c.seat.is_some() && c.vitals.dead.is_none());
            if l.rider.is_some() && rider.is_none() {
                self.lifts.swap_remove(k);
                continue;
            }
            // (a brown-out at its base: it waits where it is)
            if l.power < 0.999 {
                if l.rider.is_none() && l.wait(self.dt) {
                    self.lifts.swap_remove(k);
                    continue;
                }
                self.ride(k);
                k += 1;
                continue;
            }
            l.went += SPEED * self.dt;
            let (a, b) = (self.world.block_centre(l.from), self.world.block_centre(l.to));
            let done = l.went >= a.distance(b);
            let p = a + (b - a) * (l.went / a.distance(b)).min(1.0);
            let now = if done { l.to } else { self.world.block_at(p - phys::up(&self.world, p) * 0.4) };
            let l = *l;
            let mut end = done;
            if now != l.at {
                let others = self.clients.iter().filter(|c| Some(c.player.id) != l.rider).any(|c| {
                    let f = self.world.block_at(c.phys.pos);
                    f == now || over(f, 1) == now
                });
                if others {
                    self.lifts[k].went -= SPEED * self.dt;
                    if l.rider.is_none() && self.lifts[k].wait(self.dt) {
                        self.lifts.swap_remove(k);
                        continue;
                    }
                    self.ride(k);
                    k += 1;
                    continue;
                }
                let clear = |c: Block| c == l.at || self.world.block(c) == engine::blocks::AIR;
                if [0, 1, 2].iter().all(|&h| clear(over(now, h))) {
                    let m = self.world.block(l.at);
                    if is_lift(m) {
                        for (c, to) in [(l.at, engine::blocks::AIR), (now, m)] {
                            self.world.set_block(c, to);
                            changed.push((c, to));
                        }
                    }
                    self.lifts[k].at = now;
                } else {
                    end = true;
                }
            }
            if end {
                let at = self.lifts[k].at;
                let stand = self.world.block_centre(at) + phys::up(&self.world, b) * 0.5;
                if let Some(c) = self.clients.iter_mut().find(|c| Some(c.player.id) == l.rider) {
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
