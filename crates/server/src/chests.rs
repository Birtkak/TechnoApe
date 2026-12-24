//! Server: chests in the world (lane C): a block with a window of `items::CHEST_SLOTS` slots, kept by its cell.
use super::*;

impl Server {
    /// Whether feet at `at`'s reach the chest there: a block that exists, a chest's window (or an ore cart on its rail), within `BENCH_REACH`.
    pub(super) fn reaches_chest(&self, at: Block, feet: DVec3) -> bool {
        self.reaches_store(at, feet) || self.reaches_rack(at, feet) || self.exists(at) && self.chest_at(at) && self.world.block_centre(at).distance(feet) <= items::BENCH_REACH
    }

    /// Whether the slots kept at `b` are a sign's text or a dial's rule, no things (`signs::is_text`).
    fn written(&self, b: Block) -> bool {
        BLOCKS.get(self.world.block(b)).is_some_and(|d| d.sign.is_some() || d.dial.is_some())
    }

    /// Every tick: a chest whose block is no chest any more (dug, replaced) lays what it held there, nothing lost;
    /// an open window is told its slots each tick they changed; one walked away from (or gone) closes.
    pub(super) fn chests(&mut self) {
        // (a body not loaded yet reads as air: its chests wait for it, not spilled at the spawn)
        let gone: Vec<PileKey> = self.chests.keys().copied().filter(|k| self.world.loaded(unkey(*k).body as usize)).filter(|k| !self.chest_at(unkey(*k)) && self.shows(unkey(*k)) == 0 && !self.written(unkey(*k))).collect();
        for k in gone {
            let slots = self.chests.remove(&k).unwrap();
            // (a holder's cell shows nothing more: told with the piles)
            self.piles_changed.push(unkey(k));
            // (a sign's text is no thing: gone with the sign)
            // (a silo's thousands by the stack: [draft])
            let stacks = |s: Stack| {
                let full = ITEMS.stack(s.item).max(1);
                (0..s.n.div_ceil(full)).map(move |k| Stack { n: (s.n - k * full).min(full), ..s })
            };
            self.lay(unkey(k), slots.into_iter().flatten().filter(|s| !engine::signs::is_text(s)).flat_map(stacks).collect(), (0, 0));
        }
        // a cell that changed kind within a tick (the review of family 4): a sign's text is never a chest's or a
        // holder's things, and their things never a sign's text: the text goes, the things are laid down
        let odd = |s: &Server, k: &PileKey, v: &Vec<Slot>| s.world.loaded(unkey(*k).body as usize) && v.iter().flatten().any(|st| engine::signs::is_text(st) != s.written(unkey(*k)));
        let mixed: Vec<PileKey> = self.chests.iter().filter(|(k, v)| odd(self, k, v)).map(|(k, _)| *k).collect();
        for k in mixed {
            let (text, things): (Vec<Stack>, Vec<Stack>) = self.chests.remove(&k).unwrap().into_iter().flatten().partition(engine::signs::is_text);
            drop(text);
            self.piles_changed.push(unkey(k));
            if self.written(unkey(k)) {
                self.lay(unkey(k), things, (0, 0));
            } else if !things.is_empty() {
                // (kept in their slots' order from the first: a chest's window shows them moved up)
                self.chests.insert(k, things.into_iter().map(Some).chain(std::iter::repeat(None)).take(items::CHEST_SLOTS).collect());
            }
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
            // (a battery pack charging in a bench is sent again when its whole kilojoules change, not each joule: the review)
            let kj = |v: &[Slot]| -> Vec<Slot> { v.iter().map(|s| s.map(|s| Stack { payload: if items::charge_left(s).is_some() { s.payload / 1000 } else { s.payload }, ..s })).collect() };
            if c.sent_chest.as_ref().is_none_or(|sent| kj(sent) != kj(&slots)) {
                c.link.send(ToClient::Chest { at: b, slots: slots.clone() });
                c.sent_chest = Some(slots);
            }
        }
    }
}
