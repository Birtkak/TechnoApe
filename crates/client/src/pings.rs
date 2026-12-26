//! Pings ([draft], `ToServer::Ping`): a key shows everyone the place this player looks at, for some seconds, with its name and how far it is.
//! Drawn as a waypoint is, over the ground between and on the compass; the arm points at it for the others (`gestures`).
use super::*;
use engine::net::PING_M;
use engine::notice::{Notice, Tone};

/// How long a ping stands, seconds.
const LASTS_S: f32 = 12.0;
/// Its icon: a ring (`nav::ICONS`).
const RING: usize = 3;

/// A player's last ping: when it came, whose it is and the place.
pub(crate) struct Ping {
    at: Instant,
    id: u32,
    pub(crate) mark: nav::Waypoint,
}

/// `new` in the list: one a player, its last, and none that is over.
fn put(list: &mut Vec<Ping>, new: Ping) {
    list.retain(|p| p.id != new.id && new.at.duration_since(p.at).as_secs_f32() < LASTS_S);
    list.push(new);
}

/// Those standing at `now`.
pub(crate) fn standing(list: &[Ping], now: Instant) -> impl Iterator<Item = &nav::Waypoint> {
    list.iter().filter(move |p| now.saturating_duration_since(p.at).as_secs_f32() < LASTS_S).map(|p| &p.mark)
}

/// The block the look from `eye` along `fwd` meets within `PING_M`: the ground's, something built, or the place a ship stands in; none over the
/// body's highest layer, where there are no blocks to name (a ship high up).
fn looked_at(world: &World, eye: DVec3, fwd: DVec3) -> Option<engine::world::Block> {
    let ship = world.rigid.aim(eye, fwd, PING_M).map(|a| a.1);
    let ground = edit::aim(world, eye, fwd, ship.unwrap_or(PING_M)).map(|a| a.0);
    let b = ground.or_else(|| ship.map(|t| world.block_at(eye + fwd * t)))?;
    (0..world.bodies[b.body as usize].layers).contains(&b.pos.z).then_some(b)
}

impl App {
    /// The key's press, with the eye's place and look: the server is asked to show it, and answers this player as the others.
    pub(crate) fn ping(&mut self, eye: DVec3, fwd: DVec3) {
        if self.world.frame_at(eye) == engine::world::INERTIAL {
            return self.notice(Notice::new(Tone::Care, "ping", "No pings in space", "Land somewhere first"));
        }
        match looked_at(&self.world, eye, fwd) {
            Some(b) => {
                self.link.send(ToServer::Ping(b));
                self.gestures.point();
            }
            None => self.notice(Notice::new(Tone::Care, "ping", "Nothing there to ping", format!("Look at the ground within {PING_M:.0} m"))),
        }
    }

    /// Asks the server to give waypoint `k` to everyone playing; it says with whom it is shared.
    pub(crate) fn share_waypoint(&mut self, k: usize) {
        if let Some(w) = self.waypoints.get(k) {
            self.link.send(ToServer::Share(w.spot()));
        }
    }

    /// A friend's waypoint came in: it is this player's own now.
    pub(crate) fn shared(&mut self, by: String, spot: engine::net::Spot) {
        let name = spot.name.clone();
        let todo = match nav::take_shared(&mut self.waypoints, spot) {
            None => format!("{name}: it is on your map now"),
            Some(had) => format!("You have it already: {had}"),
        };
        self.save_waypoints();
        self.audio.play("ui.ping", None, 1.0, 0.8, false);
        self.notice(Notice::new(Tone::Info, "shared", format!("Waypoint from {by}"), todo));
    }

    /// A ping came in: it stands, and is heard; another's first one tells how to answer it. One of another world's is not seen from here.
    pub(crate) fn pinged(&mut self, id: u32, name: String, at: engine::world::Block) {
        let body = at.body as usize;
        if self.world.frame_at(self.me.pos) != body {
            return;
        }
        let rel = self.world.block_centre(at) - self.world.bodies[body].centre;
        let mine = id == self.globe.id;
        let mark = nav::Waypoint { name: if mine { "Your ping".into() } else { name.clone() }, icon: RING, ..nav::Waypoint::new(String::new(), body, rel, id as usize) };
        put(&mut self.pings, Ping { at: Instant::now(), id, mark });
        self.audio.play("ui.ping", None, if mine { 0.5 } else { 1.0 }, 1.0, false);
        // (not while its game still loads: the card would be gone before it is seen)
        if !mine && self.spawned && self.menu.is_none() && !std::mem::replace(&mut self.ping_told, true) {
            let key = self.settings.binds[settings::Act::Ping as usize].iter().flatten().next().map(|b| b.label());
            let how = key.map_or("A key for it is in Settings, Controls".into(), |k| format!("Press {k} to show one yourself"));
            self.notice(Notice::new(Tone::Info, "ping", format!("{name} pinged a place"), how));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_has_one_ping_and_it_goes() {
        let t = Instant::now();
        let s = |s: f32| t + std::time::Duration::from_secs_f32(s);
        let ping = |at: f32, id: u32, x: f64| Ping { at: s(at), id, mark: nav::Waypoint::new("ann".into(), 0, DVec3::X * x, 0) };
        let mut list = Vec::new();
        put(&mut list, ping(0.0, 1, 1.0));
        put(&mut list, ping(1.0, 2, 2.0));
        put(&mut list, ping(3.0, 1, 3.0));
        let at = |list: &[Ping], now: f32| standing(list, s(now)).map(|w| w.rel.x).collect::<Vec<_>>();
        assert_eq!(at(&list, 3.0), [2.0, 3.0], "the first player's second takes its first's place");
        assert_eq!(at(&list, 1.0 + LASTS_S), [3.0], "the older is over");
        put(&mut list, ping(20.0, 3, 4.0));
        assert_eq!(list.len(), 1, "those over are let go");
    }

    #[test]
    fn a_ping_is_of_the_ground_looked_at_or_none() {
        let w = World::new(512, 32, 5);
        let up = DVec3::X;
        let eye = w.bodies[0].centre + up * (w.bodies[0].height(up) + 40.0);
        let b = looked_at(&w, eye, -up).expect("the ground below");
        assert!((w.block_centre(b).distance(eye) - 40.0).abs() < 2.0);
        assert!(looked_at(&w, eye, up).is_none(), "nothing in the sky");
        assert!(looked_at(&w, eye + up * PING_M, -up).is_none(), "too far");
        // a ship over the highest layer
        let mut w = w;
        let top = w.bodies[0].centre + up * (w.bodies[0].layer_r(w.bodies[0].layers as f64) + 60.0);
        w.rigid.spawn(glam::IVec3::splat(3), vec![1; 27], top, glam::DQuat::IDENTITY, false);
        assert!(w.rigid.aim(top + up * 20.0, -up, PING_M).is_some() && looked_at(&w, top + up * 20.0, -up).is_none(), "no block is there to name");
    }
}
