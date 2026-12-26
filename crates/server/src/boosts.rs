//! Server: the small upgrades a player makes for itself (`engine::boosts`): paid for out of the pack, kept by its name, a death included.
use super::*;
use engine::boosts::{pay, Kind, BOOSTS};
use engine::notice::{Notice, Tone};
use engine::recipes::mass;

impl Client {
    /// The upgrades that count for it now: its own; none for the drone it works through, whose body is another.
    pub(super) fn own(&self) -> Boosts {
        self.boosts.filter(|_| self.avatar.is_none()).unwrap_or_default()
    }

    /// One more use of the tool in hand; whether it costs the tool one.
    pub(super) fn uses_up(&mut self) -> bool {
        self.uses = self.uses.wrapping_add(1);
        !self.own().spares(self.uses)
    }
}

impl Server {
    /// Client i makes the next step of upgrade `k` (`ToServer::Boost`): its page of the journal done by anybody and its things in the pack; in creative at once.
    /// `had`: the steps it had as it asked.
    pub(super) fn boost(&mut self, i: usize, k: Kind, had: u8) {
        self.share_pages();
        let c = &mut self.clients[i];
        let Some(mut b) = c.boosts.filter(|_| !c.spectator && c.avatar.is_none() && c.vitals.dead.is_none()) else { return };
        let Some(step) = b.next(k).filter(|_| b.has(k) == had) else { return };
        if !c.creative {
            if self.pages.get(step.after) != Some(&engine::journal::State::Known) || !pay(&mut c.slots, &step.cost) {
                return;
            }
            for &(item, n) in &step.cost {
                *self.item_made.entry(item).or_default() -= n as i64;
                *self.matter_out.entry("worn").or_default() += mass(item) * n as f64;
            }
            c.inv_dirty = true;
        }
        b.add(k);
        c.boosts = Some(b);
        self.boosts.insert(c.player.name.clone(), b);
        c.link.send(ToClient::Boosts(b));
        let what = &BOOSTS[k as usize];
        c.tell(Notice::new(Tone::Good, "boost", what.title.clone(), what.says(b.has(k))));
    }
}
