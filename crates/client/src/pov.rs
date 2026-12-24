//! `watch=<player>`: a spectator (ADR 0202) that looks through another player's eyes: the camera at its eyes along its
//! look, its held things and its swing in the hand, its own figure not drawn. All of it from what the server tells
//! every client (the roster, `ToClient::Near`); gone, it is an ordinary spectator again.
// shortcut: the watched one's hotbar, health and hunger are not shown: no message tells another player's; add one when wanted
use crate::app::App;
use crate::bench::Pose;
use crate::looks::Seen;
use engine::net::{Mover, Player};
use engine::phys;
use engine::world::World;
use glam::{DQuat, DVec3};
use std::time::Instant;

/// The watched player in the roster and where its figure is; None once it left, or to one who does not spectate
/// (`spectator`: the server refused it, or the watcher went back to play): the own body stands in the world then.
fn watched<'a>(spectator: bool, name: Option<&String>, me: u32, others: &'a [Player], seen: &std::collections::BTreeMap<u32, Seen>) -> Option<(&'a Player, Seen)> {
    let o = others.iter().find(|o| o.id != me && Some(&o.name) == name && spectator)?;
    Some((o, *seen.get(&o.id)?))
}

/// The view from the eyes of a figure at `now`, eased between the server's messages as the figure itself is.
fn eyes(world: &World, s: &Seen, now: Instant) -> Pose {
    let (feet, fwd, _) = s.at(now);
    let up = phys::up(world, feet);
    let fwd = phys::tangent(fwd, up, fwd);
    let low = if s.state & Mover::CROUCH != 0 { phys::CROUCH_EYE } else if s.gesture & engine::net::gesture::SIT != 0 { phys::EYE - phys::SEAT_EYE } else { 0.0 };
    Pose { pos: feet + up * (phys::EYE - low), fwd: DQuat::from_axis_angle(fwd.cross(up), s.pitch_at(now) as f64) * fwd, up }
}

impl App {
    fn watched(&self) -> Option<(&Player, Seen)> {
        watched(self.spectator, Some(self.args.0.get("watch")?), self.globe.id, &self.globe.others, &self.seen)
    }

    /// The id of the player whose eyes the view is in.
    pub(crate) fn watched_id(&self) -> Option<u32> {
        self.watched().map(|w| w.0.id)
    }

    /// Where the server is asked to tell of what is near (`ToServer::Watch`): the watched player's feet.
    pub(crate) fn watched_at(&self) -> Option<DVec3> {
        self.watched().map(|w| w.1.to.0)
    }

    /// The frame's view: the watched player's eyes, its things and its swing in the hand; else `own`.
    pub(crate) fn pov(&mut self, own: Pose) -> Pose {
        let now = Instant::now();
        let Some((o, s)) = self.watched() else { return own };
        let (hand, off, slot) = (o.hand, o.off, self.slot);
        let stack = |item: u16| engine::items::stacks(item, 1).next().filter(|_| item != 0);
        for (k, item) in [(slot, hand), (engine::items::OFFHAND, off)] {
            if let Some(x) = self.inv.get_mut(k) {
                *x = stack(item);
            }
        }
        // (a held dig swings again and again, anything else once from when its count changed)
        let clock = self.start.elapsed().as_secs_f64();
        if s.state & Mover::DIGGING != 0 {
            if clock - self.swing.1 > engine::hand::HAND.seconds * 1.2 {
                self.swing = (engine::hand::Swing::Dig, clock);
            }
        } else if let Some(t) = s.swung.map(|t| clock - now.duration_since(t).as_secs_f64()).filter(|t| *t > self.swing.1 + 0.2) {
            self.swing = (engine::hand::Swing::Dig, t);
        }
        eyes(&self.world, &s, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// The camera is the watched player's eye and look, on its way between two messages as its figure is; with the
    /// player gone (or never there) there is nobody to watch, and `pov` keeps the spectator's own view.
    #[test]
    fn the_view_is_the_watched_players_eye_and_look_until_it_leaves() {
        let w = World::new(256, 32, 1337);
        let feet = w.bodies[0].spawn_point();
        let up = phys::up(&w, feet);
        let side = up.any_orthonormal_vector();
        let (t0, ms) = (Instant::now(), Duration::from_millis);
        let near = |x: f64, fwd: DVec3, pitch: f32| Mover { id: 7, pos: (feet + side * x).to_array(), fwd: fwd.as_vec3().to_array(), pitch, state: Mover::GROUND, swing: 0, hurt: 0, gesture: 0 };
        let s = Seen::near(None, &near(0.0, side, -0.4), t0);
        let p = eyes(&w, &s, t0);
        assert!(p.pos.distance(feet + up * phys::EYE) < 1e-6, "at its eyes");
        assert!(p.fwd.distance(side * 0.4f64.cos() - up * 0.4f64.sin()) < 1e-6, "along its look, down at what it digs: {}", p.fwd);
        // half way to the next message: half way there, in place and in look
        let s = Seen::near(Some(s), &near(0.43, side, 0.0), t0 + ms(100));
        let half = eyes(&w, &s, t0 + ms(100) + Duration::from_secs_f64(crate::looks::NEAR_SPAN / 2.0));
        assert!((0.2..0.23).contains(&(half.pos - p.pos).dot(side)), "eased, not jumped: {}", (half.pos - p.pos).dot(side));
        assert!((half.fwd.dot(phys::up(&w, half.pos)) + 0.2f64.sin()).abs() < 1e-3, "its head too: {}", half.fwd.dot(up));
        let ape = |id: u32, name: &str| Player { id, name: name.into(), pos: feet.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0, hand: 0, wear: [0; 5], off: 0 };
        let seen: std::collections::BTreeMap<u32, Seen> = [(7, s)].into();
        let name = "bot".to_string();
        assert_eq!(watched(true, Some(&name), 1, &[ape(1, "eye"), ape(7, "bot")], &seen).map(|o| o.0.id), Some(7));
        assert!(watched(true, Some(&name), 1, &[ape(1, "eye")], &seen).is_none(), "it left: an ordinary spectator");
        assert!(watched(true, None, 1, &[ape(7, "bot")], &seen).is_none(), "no watch=");
        assert!(watched(false, Some(&name), 1, &[ape(1, "eye"), ape(7, "bot")], &seen).is_none(), "not spectating: its own eyes");
    }
}
