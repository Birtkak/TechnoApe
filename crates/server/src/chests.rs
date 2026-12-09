//! Server: chests in the world (lane C): a block with a window of `items::CHEST_SLOTS` slots, kept by its cell.
use super::*;

impl Server {
    /// Whether feet at `at`'s reach the chest there: a block that exists, a chest's window (or an ore cart on its rail), within `BENCH_REACH`.
    pub(super) fn reaches_chest(&self, at: Block, feet: DVec3) -> bool {
        self.exists(at) && self.chest_at(at) && self.world.block_centre(at).distance(feet) <= items::BENCH_REACH
    }

    /// Every tick: a chest whose block is no chest any more (dug, replaced) lays what it held there, nothing lost;
    /// an open window is told its slots each tick they changed; one walked away from (or gone) closes.
    pub(super) fn chests(&mut self) {
        // (a body not loaded yet reads as air: its chests wait for it, not spilled at the spawn)
        let gone: Vec<PileKey> = self.chests.keys().copied().filter(|k| self.world.loaded(unkey(*k).body as usize)).filter(|k| !self.chest_at(unkey(*k)) && self.shows(unkey(*k)) == 0 && self.sign(unkey(*k)).is_none()).collect();
        for k in gone {
            let slots = self.chests.remove(&k).unwrap();
            // (a holder's cell shows nothing more: told with the piles)
            self.piles_changed.push(unkey(k));
            // (a sign's text is no thing: gone with the sign)
            self.lay(unkey(k), slots.into_iter().flatten().filter(|s| !engine::signs::is_text(s)).collect(), (0, 0));
        }
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let Some(b) = c.chest else { continue };
            if c.vitals.dead.is_some() || !self.reaches_chest(b, c.phys.pos) {
                (self.clients[i].chest, self.clients[i].sent_chest) = (None, None);
                continue;
            }
            let slots = self.chests.get(&key(b)).cloned().unwrap_or_else(|| vec![None; items::CHEST_SLOTS]);
            let c = &mut self.clients[i];
            if c.sent_chest.as_ref() != Some(&slots) {
                c.link.send(ToClient::Chest { at: b, slots: slots.clone() });
                c.sent_chest = Some(slots);
            }
        }
    }
}
