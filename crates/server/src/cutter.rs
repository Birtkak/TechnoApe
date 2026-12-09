//! The BlockCutter (ADR 0415): its window, cutting a piece from the block in its input slot (the grid's first cell),
//! the players' own designs, and the pieces' table told to the clients. A piece's place and dig are `piles::edit`'s.
use super::*;
use engine::cut::{Cut, Shape as Form};
use engine::recipes::mass;

impl Server {
    /// Whether client i's BlockCutter is open: it used one that is still there and within `BENCH_REACH`.
    pub(super) fn at_cutter(&self, i: usize) -> bool {
        let c = &self.clients[i];
        c.cutter.is_some_and(|b| BLOCKS.get(self.world.block(b)).is_some_and(|d| d.window.as_deref() == Some("cutter")) && self.world.block_centre(b).distance(c.phys.pos) <= items::BENCH_REACH)
    }

    /// Client i cuts the block in its input slot into `shape` (`ToServer::Cut`): refused, nothing changes.
    pub(super) fn cut(&mut self, i: usize, shape: Form) {
        if !self.at_cutter(i) || self.clients[i].vitals.dead.is_some() || shape.count() == 0 {
            return;
        }
        let Some(st) = self.clients[i].slots[items::CRAFT_AT].filter(|st| !engine::cut::is(st.item) && BLOCKS.get(st.item).is_some_and(engine::cut::cuttable)) else { return };
        let Some(piece) = self.piece(Cut { block: st.item, turn: 0, shape }) else { return };
        let c = &mut self.clients[i];
        c.slots[items::CRAFT_AT] = (st.n > 1).then_some(Stack { n: st.n - 1, ..st });
        let over = items::give(&mut c.slots, Stack::new(piece, 1));
        c.inv_dirty = true;
        *self.item_made.entry(st.item).or_default() -= 1;
        *self.item_made.entry(piece).or_default() += 1;
        // the cubes cut away are lost (one block in, one piece out)
        *self.matter_out.entry("cut").or_default() += mass(st.item) - mass(piece);
        if over > 0 {
            let feet = self.clients[i].phys.pos;
            self.lay(self.world.block_at(feet + phys::up(&self.world, feet) * 0.5), vec![Stack::new(piece, over)], (0, 0));
        }
    }

    /// The id of piece `c`, its entry made and told to every client when it is new; None when the table is full.
    pub(super) fn piece(&mut self, c: Cut) -> Option<u16> {
        let (id, new) = self.world.cuts.id(c)?;
        if new {
            for o in &self.clients {
                o.link.send(ToClient::Cuts(vec![(id, c)]));
            }
        }
        Some(id)
    }

    /// Client i keeps or forgets a design (`ToServer::Design`); a named player's only, as its charts.
    pub(super) fn design(&mut self, i: usize, name: String, shape: Option<Form>) {
        let who = self.clients[i].player.name.clone();
        let name = name.trim().to_string();
        if who.is_empty() || name.is_empty() || name.chars().count() > engine::cut::NAME || name.chars().any(char::is_control) || shape.is_some_and(|s| s.count() == 0) {
            return;
        }
        let list = self.designs.entry(who).or_default();
        match (list.iter().position(|d| d.0 == name), shape) {
            (Some(k), Some(s)) => list[k].1 = s,
            (Some(k), None) => drop(list.remove(k)),
            (None, Some(s)) if list.len() < engine::cut::DESIGNS => list.push((name, s)),
            _ => return,
        }
        self.send_designs(i);
    }

    /// Client i's designs, sent (on join and after a change).
    pub(super) fn send_designs(&self, i: usize) {
        let c = &self.clients[i];
        c.link.send(ToClient::Designs(self.designs.get(&c.player.name).cloned().unwrap_or_default()));
    }
}
