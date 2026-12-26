//! Server: what each player did, counted ([draft], `engine::tally`): where they dig and build, out of the tick's events, and by their steps.
use super::*;

/// The farthest two ticks' feet are apart on foot, m: past it is a teleport.
const STEP_M: f64 = 3.0;

impl Server {
    /// The tick's counts, before its events are told and gone.
    pub(super) fn count_tallies(&mut self) {
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            if c.player.name.is_empty() {
                continue;
            }
            let on_foot = c.phys.on_ground && !c.spectator && c.avatar.is_none() && c.seat.is_none() && c.aboard.is_none() && c.vitals.dead.is_none();
            let body = self.world.frame_at(c.phys.pos);
            let at = self.world.bodies.get(body).filter(|_| on_foot).map(|b| (body, c.phys.pos - b.centre));
            let far = c.trod.zip(at).filter(|(a, b)| a.0 == b.0).map_or(0.0, |(a, b)| a.1.distance(b.1));
            self.clients[i].trod = at;
            let t = self.tallies.entry(self.clients[i].player.name.clone()).or_default();
            t.secs += 1.0 / TICK_HZ as f64;
            // (standing still, the feet still shiver by less than a millimetre)
            t.walked += if (0.001..STEP_M).contains(&far) { far } else { 0.0 };
        }
        for e in &self.events {
            let (Event::Craft { by, .. } | Event::Died { by }) = e else { continue };
            let Some(t) = self.clients.iter().find(|c| c.player.id == *by).and_then(|c| self.tallies.get_mut(&c.player.name)) else { continue };
            match e {
                Event::Craft { n, .. } => t.made += *n as u64,
                _ => t.deaths += 1,
            }
        }
    }

    /// Something client i did with its own hands (a door swung, a field tilled or a command's blocks are not), counted by `add`.
    pub(super) fn tallied(&mut self, i: usize, add: impl FnOnce(&mut engine::tally::Tally)) {
        let name = &self.clients[i].player.name;
        if !name.is_empty() {
            add(self.tallies.entry(name.clone()).or_default());
        }
    }

    /// Client i asks for its own (`ToServer::Tally`).
    pub(super) fn tell_tally(&self, i: usize) {
        let c = &self.clients[i];
        c.link.send(ToClient::Tally(self.tallies.get(&c.player.name).cloned().unwrap_or_default()));
    }
}
