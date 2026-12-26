//! Titan's hurricanes as a server runs them (`engine::hurricane`): who is in the way of one is told ahead, and told as it reaches them and has passed. What it
//! does to a player and a boat is the engine's (`phys::step`, `boat::step`); it breaks nothing.
use super::*;
use engine::duststorm::Storm;
use engine::hurricane;
use engine::notice::{Notice, Tone};

impl Server {
    /// Once a second. (At a time warp one is over before anybody can act on it.)
    pub(super) fn hurricanes(&mut self) {
        if self.warp > 1 || !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        for c in &mut self.clients {
            let b = self.world.frame_at(c.phys.pos);
            // (nobody over the air it blows in)
            let here = hurricane::row(&self.world, b).filter(|_| (c.phys.pos - self.world.bodies[b].centre).length() < self.world.bodies[b].radius + hurricane::HIGH);
            if here.is_none() && c.gale == 0 {
                continue;
            }
            let near = |row: &hurricane::Row, eye: DVec3| ((c.phys.pos - self.world.bodies[b].centre).normalize_or_zero() - eye).length() * self.world.bodies[b].radius < row.reach_m;
            let one = here.and_then(|row| hurricane::all(&self.world, b, self.world.time).into_iter().flatten().find(|n| near(row, n.eye))).map(|n| n.storm);
            let (now, card) = match one {
                Some(Storm::Warn(s)) => (1, Notice::new(Tone::Care, "gale", format!("Hurricane in {s:.0} s"), "Get off the sea and under a roof")),
                Some(Storm::On { .. }) => (2, Notice::new(Tone::Bad, "gale", "Hurricane", "Get under a roof. Stand still or crouch to hold on")),
                _ => (0, Notice::new(Tone::Good, "gale", "The hurricane is past", "")),
            };
            // (one told of a hurricane they then left has nothing to be told)
            if now != c.gale && (now > 0 || here.is_some() && c.gale == 2) {
                c.tell(card);
            }
            c.gale = now;
        }
    }
}
