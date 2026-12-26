//! Server: chests in the world (lane C): a block with a window of `items::CHEST_SLOTS` slots, kept by its cell.
use super::*;

impl Server {
    /// Whether feet at `at`'s reach the chest there: a block that exists, a chest's window (or an ore cart on its rail), within `BENCH_REACH`.
    pub(super) fn reaches_chest(&self, at: Block, feet: DVec3) -> bool {
        if let Some((k, c)) = self.aboard_at(at, feet) {
            return self.window_aboard(k, c) == Some("chest");
        }
        self.reaches_store(at, feet) || self.reaches_rack(at, feet) || self.exists(at) && self.chest_at(at) && self.world.block_centre(at).distance(feet) <= items::BENCH_REACH
    }

    /// The flying ship and its cell that `b` names (`ship::aboard_cell`), within reach of feet at `feet`.
    pub(super) fn aboard_at(&self, b: Block, feet: DVec3) -> Option<(usize, glam::IVec3)> {
        self.ships.iter().enumerate().find_map(|(k, s)| {
            let r = self.world.rigid.get(s.body)?;
            let c = engine::ship::aboard_of(&self.world, s.body, b).filter(|c| c.cmplt(r.dims).all())?;
            (r.to_world(c.as_dvec3() + 0.5).distance(feet) <= items::BENCH_REACH).then_some((k, c))
        })
    }

    /// The window of the block in cell `c` of ship `k`.
    pub(super) fn window_aboard(&self, k: usize, c: glam::IVec3) -> Option<&'static str> {
        let m = self.world.rigid.get(self.ships[k].body)?.cell(c);
        BLOCKS.get(m)?.window.as_deref()
    }

    /// The slots of the chest client `i` names by `b`, one in the world or one aboard.
    pub(super) fn chest_slots(&self, i: usize, b: Block) -> Vec<Slot> {
        let held = match self.aboard_at(b, self.clients[i].phys.pos) {
            Some((k, c)) => self.ships[k].chests.iter().find(|x| x.0 == c).map(|x| &x.1),
            None => self.chests.get(&key(b)),
        };
        held.cloned().unwrap_or_else(|| vec![None; items::CHEST_SLOTS])
    }

    /// Those slots as they are now. (An empty chest is kept by nothing: its block alone.)
    pub(super) fn set_chest_slots(&mut self, i: usize, b: Block, slots: Vec<Slot>) {
        let empty = slots.iter().all(Option::is_none);
        if let Some((k, c)) = self.aboard_at(b, self.clients[i].phys.pos) {
            let chests = &mut self.ships[k].chests;
            chests.retain(|x| x.0 != c);
            if !empty {
                chests.push((c, slots));
            }
        } else if empty {
            self.chests.remove(&key(b));
        } else {
            self.chests.insert(key(b), slots);
        }
    }

    /// Whether the slots kept at `b` are a sign's text or a dial's rule, no things (`signs::is_text`).
    fn written(&self, b: Block) -> bool {
        BLOCKS.get(self.world.block(b)).is_some_and(|d| d.sign.is_some() || d.dial.is_some())
    }

    /// Whether `slots` are what an automatic switch at `b` may have under it: its settings, or the one stack that was one before (`signal::Signal::read`).
    fn switched(&self, b: Block, slots: &[Slot]) -> bool {
        engine::signal::of(self.world.block(b)).is_some() && slots.iter().skip(1).flatten().all(engine::signal::is_mark)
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
            self.lay(unkey(k), slots.into_iter().flatten().filter(|s| !engine::signs::is_text(s)).flat_map(by_the_stack).collect(), (0, 0));
        }
        // a cell that changed kind within a tick (the review of family 4): a sign's text is never a chest's or a
        // holder's things, and their things never a sign's text: the text goes, the things are laid down
        let odd = |s: &Server, k: &PileKey, v: &Vec<Slot>| s.world.loaded(unkey(*k).body as usize) && v.iter().flatten().any(|st| engine::signs::is_text(st) != s.written(unkey(*k))) && !s.switched(unkey(*k), v);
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
        let mut opened = Vec::new();
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let Some(b) = c.chest else { continue };
            if c.vitals.dead.is_some() || !self.reaches_chest(b, c.phys.pos) {
                (self.clients[i].chest, self.clients[i].sent_chest) = (None, None);
                continue;
            }
            if c.sent_chest.is_none() {
                opened.push(i);
            }
            let slots = self.chest_slots(i, b);
            let c = &mut self.clients[i];
            // (a battery pack or a suit charging in a bench is sent again when its whole kilojoules change, not each joule: the review)
            let kj = |v: &[Slot]| -> Vec<Slot> { v.iter().map(|s| s.map(items::by_the_kilojoule)).collect() };
            if c.sent_chest.as_ref().is_none_or(|sent| kj(sent) != kj(&slots)) {
                c.link.send(ToClient::Chest { at: b, slots: slots.clone() });
                c.sent_chest = Some(slots);
            }
        }
        self.tell_doing(&opened);
        self.tell_lids();
    }

    /// Tells each player which chests the others have open, as that changes. (One in a rover, a yard or a ship in flight has no block to show it.)
    fn tell_lids(&mut self) {
        let open: Vec<Option<PileKey>> = self.clients.iter().map(|c| c.chest.filter(|b| self.exists(*b)).map(key)).collect();
        for (i, c) in self.clients.iter_mut().enumerate() {
            let others = open.iter().enumerate().filter(|(j, _)| *j != i).filter_map(|(_, b)| *b);
            let lids: Vec<Block> = others.collect::<std::collections::BTreeSet<_>>().into_iter().map(unkey).collect();
            if c.sent_lids != lids {
                c.link.send(ToClient::Lids(lids.clone()));
                c.sent_lids = lids;
            }
        }
    }
}

/// `s` as stacks no larger than its item's.
pub(super) fn by_the_stack(s: Stack) -> impl Iterator<Item = Stack> {
    let full = ITEMS.stack(s.item).max(1);
    (0..s.n.div_ceil(full)).map(move |k| Stack { n: (s.n - k * full).min(full), ..s })
}
