//! Server: a place one player shows the others (`ToServer::Ping`), or a waypoint or blueprint it shares with them (`ToServer::Share`,
//! `SharePlan`), [draft]: passed on to everyone playing, kept nowhere.
use super::*;
use engine::blueprint::Item;
use engine::net::{PingAt, Spot, PING_M, PING_S};
use engine::notice::{Notice, Tone};

impl Server {
    /// Client `i` pings the block, or the cell of a ship, at `at`: everyone is told, itself too. Nothing while it is dead, for a place it cannot see from where it is
    /// (`PING_M`, or a camera drone it flies), and sooner than `PING_S` after its last.
    pub(super) fn ping(&mut self, i: usize, at: PingAt) {
        let place = match at {
            PingAt::Block(b) => self.exists(b).then(|| self.world.block_centre(b)),
            PingAt::Ship(id, cell) => {
                let cell = glam::IVec3::from_array(cell);
                self.world.rigid.get(id).filter(|r| r.loose.is_none() && r.cell(cell) != AIR).map(|r| r.to_world(cell.as_dvec3() + 0.5))
            }
        };
        let Some(place) = place else { return };
        let c = &self.clients[i];
        let soon = c.pinged.is_some_and(|t| self.tick < t + (PING_S * TICK_HZ) as u64);
        if soon || c.vitals.dead.is_some() || !c.near(place, PING_M + 2.0) {
            return;
        }
        self.clients[i].pinged = Some(self.tick);
        let (id, name) = (self.clients[i].player.id, self.clients[i].player.name.clone());
        for c in &self.clients {
            c.link.send(ToClient::Ping { id, name: name.clone(), at });
        }
    }

    /// Client `i` shares a waypoint.
    pub(super) fn share(&mut self, i: usize, spot: Spot) {
        if self.too_soon(i) {
            return;
        }
        match spot.named().filter(|s| s.fits(&self.world)) {
            Some(spot) => self.pass_on(i, "Waypoint", |by| ToClient::Shared { by, spot: spot.clone() }),
            None => self.clients[i].tell(Notice::new(Tone::Care, "shared", "This waypoint can't be shared", "Give it a name, on or near a planet or moon")),
        }
    }

    /// Client `i` shares a blueprint or a book of them.
    pub(super) fn share_plan(&mut self, i: usize, item: Item) {
        // (before it is looked through: a big one costs something)
        if self.too_soon(i) {
            return;
        }
        match item.passed() {
            Ok(item) => self.pass_on(i, "Blueprint", |by| ToClient::SharedPlan { by, item: item.clone() }),
            Err(why) => self.clients[i].tell(Notice::new(Tone::Care, "shared", "This blueprint can't be shared", why)),
        }
    }

    /// Whether client `i` shared something less than `PING_S` ago, which it is told; if not, it does now.
    fn too_soon(&mut self, i: usize) -> bool {
        let soon = self.clients[i].shared.is_some_and(|t| self.tick < t + (PING_S * TICK_HZ) as u64);
        if soon {
            self.clients[i].tell(Notice::new(Tone::Care, "shared", "Not shared: too fast", "Wait a second and share it again"));
        } else {
            self.clients[i].shared = Some(self.tick);
        }
        soon
    }

    /// `m` to every player but `i`, whose name it is given; and `i` is told with whom its `what` is shared, or that nobody else is there.
    fn pass_on(&self, i: usize, what: &str, m: impl Fn(String) -> ToClient) {
        let by = &self.clients[i].player.name;
        let others: Vec<&Client> = self.clients.iter().enumerate().filter(|c| c.0 != i && !c.1.player.name.is_empty()).map(|c| c.1).collect();
        others.iter().for_each(|c| c.link.send(m(by.clone())));
        let (tone, title, with) = match others[..] {
            [] => (Tone::Care, "Nobody to share it with".to_string(), "You are the only one playing".to_string()),
            [c] => (Tone::Good, format!("{what} shared"), format!("It went to {}", c.player.name)),
            _ => (Tone::Good, format!("{what} shared"), format!("It went to {} players", others.len())),
        };
        self.clients[i].tell(Notice::new(tone, "shared", title, with));
    }
}
