//! The last way to the space station as the ship's crew sees it from outside: the view turns by itself until the station stands beside the ship, so
//! that nobody docks at something behind their back, or from inside its hull. Whoever moves the mouse has the look to themselves until the next docking.
use super::*;
use engine::blocks::BLOCKS;
use engine::ship::{Dock, Goal};

/// The view turns to a station nearer than this, m (the ship goes the last way by itself from 60 m), as fast as it eases, s.
const SEEN_M: f64 = 150.0;
const EASE_S: f64 = 0.9;
/// How far to the side of the station it looks, and how far under it, radians: straight at it the ship would hide it.
const BESIDE: f64 = 0.9;
const UNDER: f64 = 0.2;
/// The farthest up or down it looks, radians, and the fastest it turns, a second: a ship from behind the station goes over or under it, and the way to it
/// swings round there. Nearer the upright than this share of it, it has no side at all.
const STEEP: f64 = 0.6;
const FASTEST: f64 = 0.8;
const LEVEL: f64 = 0.35;

/// The station's body while the ship docks there (looked for once), and whether the look is the player's own for this docking.
#[derive(Default)]
pub(crate) struct Docking {
    station: Option<u32>,
    own: bool,
}

/// The turn about `up` and the pitch that bring the look `fwd` onto the way `to`.
pub(crate) fn look_onto(up: DVec3, fwd: DVec3, to: DVec3) -> (f64, f64) {
    let (f, d) = (phys::tangent(fwd, up, fwd), phys::tangent(to, up, fwd));
    (f.cross(d).dot(up).atan2(f.dot(d)), to.dot(up).clamp(-1.0, 1.0).asin())
}

/// The turn and the new pitch, `dt` on, of a look `off` radians beside the station and pitched `pitch`, the station `at` over the level: to the side it is on.
/// Right over or under it only the pitch.
fn ease(off: f64, pitch: f64, at: f64, dt: f64) -> (f64, f64) {
    let k = 1.0 - (-dt / EASE_S).exp();
    let turn = if at.cos() < LEVEL { 0.0 } else { ((off - BESIDE.copysign(off)) * k).clamp(-FASTEST * dt, FASTEST * dt) };
    (turn, pitch + ((at - UNDER).clamp(-STEEP, STEEP) - pitch) * k)
}

impl App {
    /// Whether the ship this player is at the helm of goes its last way to the space station.
    pub(crate) fn docks(&self) -> bool {
        self.docking.station.is_some()
    }

    /// Whether the ship of helm `h` comes to its berth in the yard it was built in, or on a huge ship: near there it is brought in, by no engine.
    pub(crate) fn berths(&self, h: &engine::ship::Helm) -> bool {
        let Some(ship) = self.rigid.get(&h.body) else { return false };
        let goal = h.to.map(Goal::of);
        let is = |s: &crate::rigid::Seen| match goal {
            Some(Goal::Host(_)) => goal == Some(Goal::host(s.body.id)),
            Some(Goal::Station | Goal::Via(_)) => h.yard && s.yard,
            _ => false,
        };
        self.rigid.values().any(|s| is(s) && s.body.pos.distance(ship.body.pos) < SEEN_M + s.body.dims.max_element() as f64)
    }

    /// The look `dt` on while the ship docks; `moved`: the mouse turned it.
    pub(crate) fn dock_look(&mut self, moved: bool, dt: f64) {
        let ship = self.helm.filter(|h| h.dock == Dock::Away && !h.yard && !self.crosses() && h.to.is_some_and(|t| matches!(Goal::of(t), Goal::Station | Goal::Via(_))));
        let Some(ship) = ship.and_then(|h| self.world.rigid.get(h.body)) else {
            self.docking = Docking::default();
            return;
        };
        let near = |b: &engine::rigid::Rigid| b.pos.distance(ship.pos) < SEEN_M;
        let known = self.docking.station.and_then(|id| self.world.rigid.get(id));
        // (no ship, though it has a hatch aboard)
        let station = known.or_else(|| {
            let hatch = BLOCKS.id("docking hatch");
            self.world.rigid.list.iter().find(|b| !self.world.rigid.decks.contains(&b.id) && near(b) && b.cells.contains(&hatch))
        });
        let station = station.filter(|b| near(b)).map(|b| (b.id, b.pos - ship.pos));
        self.docking.station = station.map(|s| s.0);
        let Some((_, way)) = station else { return };
        self.docking.own |= moved;
        if !self.docking.own && self.person == 1 && self.photo.is_none() && self.drone.is_none() {
            let up = phys::up(&self.world, self.me.pos);
            let (off, goal) = look_onto(up, self.me.fwd, way.normalize_or(self.me.fwd));
            // (what is not yet turned waits for the next step of the physics)
            let (turn, pitch) = ease(off - self.turn, self.pitch, goal, dt);
            self.turn += turn;
            self.pitch = pitch;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From wherever it was the look comes to the nearer side of the station, by the shorter way round, and stays there.
    #[test]
    fn the_look_eases_to_beside_the_station() {
        let up = DVec3::Z;
        let to = DVec3::new(-0.6, 0.3, 0.4).normalize();
        for start in [0.0f64, 1.0, 2.5, -2.0, 2.6, 3.1] {
            let (mut yaw, mut pitch, mut last) = (start, -0.5, 0.0);
            for _ in 0..(8.0 / 0.016) as usize {
                let fwd = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
                let (off, goal) = look_onto(up, fwd, to);
                assert!(last == 0.0 || off.signum() == last, "it stays on its side");
                last = off.signum();
                let (t, p) = ease(off, pitch, goal, 0.016);
                (yaw, pitch) = (yaw + t, p);
            }
            let (off, at) = look_onto(up, DVec3::new(yaw.cos(), yaw.sin(), 0.0), to);
            assert!((off.abs() - BESIDE).abs() < 0.01 && (at - UNDER - pitch).abs() < 0.01 && (yaw - start).abs() < 2.4, "from {start}: {off} off, pitched {pitch}");
        }
        // (over the station to its other side in some seconds, as a ship from behind it goes: the look never whips round)
        let (mut yaw, mut pitch) = (0.9, 0.0);
        for k in 0..600 {
            let to = DVec3::new(12.0 - 24.0 * k as f64 / 600.0, 0.5, -8.0).normalize();
            let (off, at) = look_onto(up, DVec3::new(f64::cos(yaw), f64::sin(yaw), 0.0), to);
            let (t, p) = ease(off, pitch, at, 0.016);
            assert!(t.abs() <= FASTEST * 0.016 + 1e-9 && p.abs() <= STEEP + 1e-9);
            (yaw, pitch) = (yaw + t, p);
        }
    }
}
