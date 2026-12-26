//! Server: a place one player shows the others (`ToServer::Ping`, [draft]): passed on to everyone, kept nowhere.
use super::*;
use engine::net::{PING_M, PING_S};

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
}
