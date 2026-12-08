//! Server: chutes (the first machines, ADR 0374): every half second the top chute of each
//! run of chutes stacked one on another passes one item from the holder over it to the holder under the run. A
//! holder is a chest (any slot, in order) or a furnace (what comes out of it); it gives to a chest (onto a stack of
//! the item, else an empty slot) or a furnace (a fuel to the fuel slot, else an input that takes it, by the
//! furnace's own rules, `furnace::fits`). Nothing is made or lost, so the items' ledger does not move.
//! shortcut: down only, one item a pass, no world piles taken or dropped; the chutes are found again among the edits,
//! as the crops are.
use super::*;
use engine::furnace;
use engine::recipes::RECIPES;
use engine::items::Stack;

/// Ticks between passes: two a second.
const EVERY: u64 = TICK_HZ as u64 / 2;
/// The longest run of chutes passed through.
const RUN: usize = 64;

/// What a cell holds items as.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Holds {
    Chest,
    Furnace,
}

impl Server {
    /// What the edits did to the chutes: one put down joins, one gone leaves.
    pub(super) fn note_chutes(&mut self, changed: &[(Block, u16)]) {
        let chute = BLOCKS.id("chute");
        for &(b, m) in changed {
            if m == chute {
                self.chutes.insert(key(b));
            } else {
                self.chutes.remove(&key(b));
            }
        }
    }

    /// The holder at b, if any.
    fn holds(&self, b: Block) -> Option<Holds> {
        let m = self.world.block(b);
        if RECIPES.furnace(m).is_some() {
            Some(Holds::Furnace)
        } else if BLOCKS.get(m).is_some_and(|d| d.window.as_deref() == Some("chest")) {
            Some(Holds::Chest)
        } else {
            None
        }
    }

    /// Every half second each run of chutes passes one item down (`pass`).
    pub(super) fn chutes(&mut self) {
        if self.chutes.is_empty() || self.tick % EVERY != 0 {
            return;
        }
        let chute = BLOCKS.id("chute");
        for k in self.chutes.clone() {
            let b = unkey(k);
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            if self.world.block(b) != chute {
                self.chutes.remove(&k);
                continue;
            }
            let up = Block { pos: b.pos + glam::IVec3::Z, ..b };
            // (only the run's top chute passes; the rest are its trough)
            if self.world.block(up) == chute {
                continue;
            }
            let mut down = Block { pos: b.pos - glam::IVec3::Z, ..b };
            for _ in 0..RUN {
                if self.world.block(down) != chute {
                    break;
                }
                down.pos -= glam::IVec3::Z;
            }
            self.pass(up, down);
        }
    }

    /// One item from the holder at `from` into the holder at `to`, the first that fits; whether one went.
    fn pass(&mut self, from: Block, to: Block) -> bool {
        // (any cell of a steel boiler is the boiler)
        let [from, to] = [from, to].map(|b| engine::boiler::of(&self.world, b).unwrap_or(b));
        let (Some(a), Some(z)) = (self.holds(from), self.holds(to)) else { return false };
        let (fk, tk) = (key(from), key(to));
        let src: Vec<Slot> = match a {
            Holds::Chest => self.chests.get(&fk).cloned().unwrap_or_default(),
            Holds::Furnace => self.furnace_slots(from),
        };
        let takes: Vec<usize> = match a {
            Holds::Chest => (0..src.len()).collect(),
            Holds::Furnace => vec![furnace::OUT],
        };
        for i in takes {
            let Some(s) = src.get(i).copied().flatten() else { continue };
            let one = Stack { n: 1, ..s };
            let Some(new) = self.put_into(z, to, one) else { continue };
            let mut left = src.clone();
            left[i] = (s.n > 1).then_some(Stack { n: s.n - 1, ..s });
            match a {
                Holds::Chest => {
                    self.chests.insert(fk, left);
                }
                Holds::Furnace => self.furnaces.entry(fk).or_default().slots = left,
            }
            match z {
                Holds::Chest => {
                    self.chests.insert(tk, new);
                }
                Holds::Furnace => self.furnaces.entry(tk).or_default().slots = new,
            }
            return true;
        }
        false
    }

    /// The slots of the holder at `to` with `one` put in, or None where it does not fit: a chest onto a stack of the
    /// item with room, else the first empty slot; a furnace's fuel slot for a fuel, else its first input slot that
    /// takes it, by its rules.
    fn put_into(&self, z: Holds, to: Block, one: Stack) -> Option<Vec<Slot>> {
        let merge = |slots: &mut Vec<Slot>, ks: &[usize]| -> bool {
            let full = ITEMS.stack(one.item);
            if let Some(k) = ks.iter().copied().find(|&k| slots[k].is_some_and(|s| s.item == one.item && s.payload == one.payload && s.n < full)) {
                slots[k].as_mut().unwrap().n += 1;
                return true;
            }
            if let Some(k) = ks.iter().copied().find(|&k| slots[k].is_none()) {
                slots[k] = Some(one);
                return true;
            }
            false
        };
        match z {
            Holds::Chest => {
                let mut slots = self.chests.get(&key(to)).cloned().unwrap_or_else(|| vec![None; items::CHEST_SLOTS]);
                let all: Vec<usize> = (0..slots.len()).collect();
                merge(&mut slots, &all).then_some(slots)
            }
            Holds::Furnace => {
                let def = RECIPES.furnace(self.world.block(to))?;
                let old = self.furnace_slots(to);
                // (shortcut: never the second input, an alloy's: a single input's item there would stall the first)
                let order: &[&[usize]] = if !def.driven && RECIPES.fuel(one.item).is_some() { &[&[furnace::FUEL]] } else { &[&[furnace::IN]] };
                order.iter().find_map(|ks| {
                    let mut new = old.clone();
                    (merge(&mut new, ks) && furnace::fits(&new, &old, &RECIPES, def)).then_some(new)
                })
            }
        }
    }
}
