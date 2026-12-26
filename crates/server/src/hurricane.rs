//! Titan's hurricanes as a server runs them (`engine::hurricane`): who is in the way of one is told ahead, and told as it reaches them and has passed. What it
//! does to a player and a boat is the engine's (`phys::step`, `boat::step`); it breaks nothing.
use super::*;
use engine::hurricane;
use engine::notice::{Notice, Tone};

impl Server {
    /// Once a second. (At a time warp one is over before anybody can act on it.)
    pub(super) fn hurricanes(&mut self) {
        if self.warp > 1 || !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        for c in &mut self.clients {
            // (one at its edge is not told of it over and over)
            let over = if c.gale > 0 { 100.0 } else { 0.0 };
            let comes = hurricane::comes(&self.world, c.phys.pos, self.world.time, over);
            let now = match comes {
                Some(0.0) => 2,
                Some(_) => 1,
                None => 0,
            };
            if now == c.gale {
                continue;
            }
            let hold = if c.rides { "Hold the brake, or go ashore and under a roof" } else { "Get under a roof. Stand still or crouch to hold on" };
            let b = self.world.frame_at(c.phys.pos);
            match comes {
                Some(0.0) => c.tell(Notice::new(Tone::Bad, "gale", "Hurricane", hold)),
                // (one who got out of it, or into its eye's far side, knows)
                Some(s) if c.gale == 0 => c.tell(Notice::new(Tone::Care, "gale", format!("Hurricane in {s:.0} s"), "Get off the sea and under a roof")),
                // (past only once none blows: who walked out of it is told no more than that)
                None if c.gale == 2 && hurricane::row(&self.world, b).is_some() => {
                    let on = hurricane::hard(&self.world, b, self.world.time) > 0.0;
                    c.tell(if on { Notice::new(Tone::Care, "gale", "Out of the hurricane", "It still blows near here") } else { Notice::new(Tone::Good, "gale", "The hurricane is past", "") });
                }
                _ => {}
            }
            c.gale = now;
        }
    }
}
