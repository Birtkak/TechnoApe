//! Server: a place one player shows the others (`ToServer::Ping`), or a waypoint it shares with them (`ToServer::Share`), [draft]: passed on to
//! everyone playing, kept nowhere.
use super::*;
use engine::net::{Spot, PING_M, PING_S};
use engine::notice::{Notice, Tone};

impl Server {
    /// Client `i` pings the block at `at`: everyone is told, itself too. Nothing while it is dead, for a place it cannot see from where it is
    /// (`PING_M`, or a camera drone it flies), and sooner than `PING_S` after its last.
    pub(super) fn ping(&mut self, i: usize, at: Block) {
        let c = &self.clients[i];
        let soon = c.pinged.is_some_and(|t| self.tick < t + (PING_S * TICK_HZ) as u64);
        if soon || c.vitals.dead.is_some() || !self.exists(at) || !c.near(self.world.block_centre(at), PING_M + 2.0) {
            return;
        }
        self.clients[i].pinged = Some(self.tick);
        let (id, name) = (self.clients[i].player.id, self.clients[i].player.name.clone());
        for c in &self.clients {
            c.link.send(ToClient::Ping { id, name: name.clone(), at });
        }
    }

    /// Client `i` shares a waypoint: every other player gets it, and `i` is told with whom, or that nobody else is there.
    pub(super) fn share(&mut self, i: usize, spot: Spot) {
        let Some(spot) = spot.named().filter(|s| s.fits(&self.world)) else {
            self.clients[i].tell(Notice::new(Tone::Care, "waypoint", "This waypoint can't be shared", "Give it a name, on or near a planet or moon"));
            return;
        };
        if self.clients[i].shared.is_some_and(|t| self.tick < t + (PING_S * TICK_HZ) as u64) {
            return;
        }
        self.clients[i].shared = Some(self.tick);
        let by = self.clients[i].player.name.clone();
        let others: Vec<&Client> = self.clients.iter().enumerate().filter(|c| c.0 != i && !c.1.player.name.is_empty()).map(|c| c.1).collect();
        for c in &others {
            c.link.send(ToClient::Shared { by: by.clone(), spot: spot.clone() });
        }
        let (tone, title, with) = match others[..] {
            [] => (Tone::Care, "Nobody to share it with", "You are the only one playing".to_string()),
            [c] => (Tone::Good, "Waypoint shared", format!("It went to {}", c.player.name)),
            _ => (Tone::Good, "Waypoint shared", format!("It went to {} players", others.len())),
        };
        self.clients[i].tell(Notice::new(tone, "waypoint", title, with));
    }
}
