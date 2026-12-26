//! Server: what lies loose in a ship that flies ([draft]). A ship in flight is moved by `ships`, out of the solver's sight, so its floor held up nothing: what
//! was dropped aboard, and all a player carried who died there, fell through it or was left behind between two worlds. Now it lies on the floor it is
//! over and goes along, and lies on the ground's grid as the ship does once that has landed.
use super::*;
use engine::rigid::Rigid;
use engine::same::Same;
use glam::{DQuat, IVec3};

/// What lies aboard sinks to the floor under it at this speed, m/s.
const SINKS: f64 = 4.0;
/// How far up out of the rock it is looked for a free place, quarters of a metre: past the crater of a crash.
const RAISED: usize = 160;

/// A loose stack aboard a ship, where it lies in that ship's own cells and how it is turned there.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stowed {
    pub(super) ship: u32,
    pub(super) stack: u32,
    pub(super) at: DVec3,
    rot: DQuat,
}

/// Where a thing at `l` in ship `b`'s cells lies: in the free cell it is in, or beside it when it is in a wall, and the top of the floor under that; none where
/// it has no floor.
fn floor(b: &Rigid, l: DVec3) -> Option<(DVec3, f64)> {
    let c = l.floor().as_ivec3();
    let within = |c: IVec3| (0..b.dims.x).contains(&c.x) && (0..b.dims.y).contains(&c.y) && (0..b.dims.z + 2).contains(&c.z);
    let under = |c: IVec3| (0..c.z).rev().find(|z| b.solid(IVec3::new(c.x, c.y, *z))).map(|z| z as f64 + 1.0);
    if !within(c) {
        return None;
    }
    if !b.solid(c) {
        return under(c).map(|z| (l, z));
    }
    let sides = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z];
    let near = |d: &IVec3| (l - ((c + *d).as_dvec3() + 0.5)).length_squared();
    let free = sides.into_iter().filter(|d| within(c + *d) && !b.solid(c + *d) && under(c + *d).is_some()).min_by(|x, y| near(x).total_cmp(&near(y)))?;
    under(c + free).map(|z| ((c + free).as_dvec3() + 0.5, z))
}

impl Server {
    /// The loose stacks aboard each ship as it stands, before any moves this tick: from here to `carry_stowed` they are the ships', not the solver's.
    pub(super) fn stow(&mut self) {
        self.stowed.clear();
        if self.ships.is_empty() {
            return;
        }
        let rigid = &self.world.rigid;
        // (a small ship before the huge one it stands on)
        let hulls: Vec<&Rigid> = self.ships.iter().rev().filter_map(|s| rigid.get(s.body)).collect();
        for x in &rigid.list {
            let Some(loose) = x.loose else { continue };
            let lies = hulls.iter().filter(|b| b.pos.distance(x.pos) < b.reach() + 3.0).find_map(|b| Some((b, floor(b, b.to_local(x.pos))?)));
            let Some((b, (l, floor))) = lies else { continue };
            let rest = floor + loose.size.z * 0.5;
            let at = DVec3::new(l.x, l.y, (l.z - SINKS * self.dt).max(rest));
            let ahead = b.rot.inverse() * x.rot * DVec3::X;
            self.stowed.push(Stowed { ship: b.id, stack: x.id, at, rot: DQuat::from_rotation_z(ahead.y.atan2_same(ahead.x)) });
        }
    }

    /// Each stowed stack where its ship is now, with its speed.
    pub(super) fn carry_stowed(&mut self) {
        for t in &self.stowed {
            let speed = self.ships.iter().find(|s| s.body == t.ship).map(|s| s.flight.v);
            let Some((v, (pos, rot))) = speed.zip(self.world.rigid.get(t.ship).map(|b| (b.to_world(t.at), b.rot * t.rot))) else { continue };
            if let Some(x) = self.world.rigid.get_mut(t.stack) {
                (x.pos, x.rot, x.v, x.w, x.asleep, x.idle) = (pos, rot, v, DVec3::ZERO, false, 0.0);
            }
        }
        let flying: HashSet<u32> = self.ships.iter().map(|s| s.body).collect();
        self.stowed.retain(|t| flying.contains(&t.ship));
    }

    /// Ship `body` is no more: what lay in it is let go at `v`, each where `place` says a point of its cells is now, out of the rock upwards.
    pub(super) fn unstow(&mut self, body: u32, v: DVec3, place: impl Fn(DVec3) -> DVec3) {
        for t in self.stowed.extract_if(.., |t| t.ship == body) {
            let p = place(t.at);
            let up = phys::up_outside(&self.world, p);
            let solid = |q: DVec3| BLOCKS.solid(self.world.block(self.world.block_at(q)));
            let p = (0..=RAISED).map(|k| p + up * (k as f64 * 0.25)).find(|q| !solid(*q)).unwrap_or(p);
            if let Some(x) = self.world.rigid.get_mut(t.stack) {
                (x.pos, x.v, x.w, x.asleep, x.idle) = (p, v, DVec3::ZERO, false, 0.0);
            }
        }
    }
}
