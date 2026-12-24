//! The bodies' masses follow what is dug and built (ADR 0661 a body's mass counts what is dug, `engine::world::weight`).
use engine::notice::{Notice, Tone};
use super::*;
use engine::world::weight::Weigh;

/// Cells weighed a tick: a strike's fifteen thousand in some thirteen seconds.
const WEIGH: usize = 60;

/// `Weigh` as the save keeps it.
pub type WeighFile = (Vec<(u16, i64)>, Vec<(Block, i8)>);

impl Server {
    /// Once a tick: some cells weighed; every few seconds a body whose mass moved by a ten thousandth pulls by it, and the players are told
    /// (so both sides pull the same), in words at every hundredth.
    pub(super) fn weigh(&mut self) {
        self.world.weigh_due(WEIGH);
        let Some(w) = self.world.weigh.as_ref().filter(|_| self.tick.is_multiple_of(4 * TICK_HZ as u64)) else { return };
        let (kgs, bodies) = (w.kg.clone(), self.world.bodies.clone());
        for (i, (kg, b)) in kgs.into_iter().zip(bodies.iter()).enumerate() {
            let (was, now) = (b.mass_left(), b.mass_with(kg));
            // (while cells wait only half the change is counted)
            if (now - was).abs() < 1e-4 || self.world.weigh.as_ref().is_some_and(|w| w.waits(i as u16)) {
                continue;
            }
            b.set_gone(kg);
            for c in &mut self.clients {
                c.link.send(ToClient::Mass { body: i as u16, kg });
            }
            let cent = |x: f64| (x * 100.0).round();
            if cent(now) != cent(was) {
                self.announce(Notice::new(Tone::Info, "mass", format!("{} pulls {} now", b.name, if now < was { "less" } else { "more" }), format!("It has {:.0} % of the mass it began with", now * 100.0)));
            }
        }
    }

    /// What a joining client is told: the bodies that pull by another mass than they were made with.
    pub(super) fn masses_now(&self) -> Vec<ToClient> {
        self.world.bodies.iter().enumerate().filter(|b| b.1.gone() != 0).map(|(i, b)| ToClient::Mass { body: i as u16, kg: b.gone() }).collect()
    }

    pub(super) fn weigh_file(&self) -> WeighFile {
        self.world.weigh.as_ref().map_or(Default::default(), |w| (w.told(), w.due.iter().copied().collect()))
    }

    /// The world's edits as they were weighed (`weigh_file`), in place of weighing each again: a save without them has them weighed
    /// from the edits just laid.
    pub(super) fn restore_weigh(&mut self, f: &WeighFile) {
        if self.world.weigh.is_some() && *f != Default::default() {
            let w = Weigh::of(&f.0, f.1.clone());
            f.0.iter().filter(|x| !w.waits(x.0)).filter_map(|&(b, kg)| Some((self.world.bodies.get(b as usize)?, kg))).for_each(|(b, kg)| b.set_gone(kg));
            self.world.weigh = Some(w);
        }
    }
}
