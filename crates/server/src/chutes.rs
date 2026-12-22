//! Server: chutes (the first machines, ADR 0374): every half second the top chute of each
//! run of chutes stacked one on another passes one item from the holder over it to the holder under the run. A
//! holder is a chest (any slot, in order) or a furnace (what comes out of it); it gives to a chest (onto a stack of
//! the item, else an empty slot) or a furnace (a fuel to the fuel slot, else an input that takes it, by the
//! furnace's own rules, `furnace::fits`). Nothing is made or lost, so the items' ledger does not move.
//! shortcut: down only, one item a pass, no world piles taken or dropped; the chutes are found again among the edits,
//! as the crops are.
//! The conveyors' ends too (ADR 0402): a belt that moves takes a stack of up to `LOAD` every two seconds from the holder behind it and lays it on
//! itself, and what it brings to the holder at its end goes in.
use super::*;
use engine::furnace;
use engine::recipes::RECIPES;
use engine::items::Stack;

/// Ticks between passes: two a second.
const EVERY: u64 = TICK_HZ as u64 / 2;
/// The longest run of chutes passed through.
const RUN: usize = 64;

/// The most of an item a conveyor takes at a time: few bodies to carry.
const LOAD: u16 = 8;
/// The longest belt followed to its end, and the loose stacks within `HEAP_M` of an open end that stop it taking more.
const LONG: usize = 256;
const HEAP: usize = 16;
const HEAP_M: f64 = 4.0;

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
        } else if self.chest_at(b) {
            Some(Holds::Chest)
        } else {
            None
        }
    }

    /// The holder under the run of chutes from `b` down, or `b` itself where no chute is.
    pub(super) fn down_chutes(&self, mut b: Block) -> Block {
        let chute = BLOCKS.id("chute");
        for _ in 0..RUN {
            if self.world.block(b) != chute {
                break;
            }
            b.pos -= glam::IVec3::Z;
        }
        // (any cell of a steel boiler is the boiler)
        engine::multiblocks::of(&self.world, b).unwrap_or(b)
    }

    /// As many of stack `s` as fit into the holder at `to` put in, one by one; how many are left.
    pub(super) fn fill(&mut self, to: Block, s: Stack) -> u16 {
        let Some(z) = self.holds(to) else { return s.n };
        for left in (1..=s.n).rev() {
            let Some(new) = self.put_into(z, to, Stack { n: 1, ..s }) else { return left };
            match z {
                Holds::Chest => drop(self.chests.insert(key(to), new)),
                Holds::Furnace => self.furnaces.entry(key(to)).or_default().slots = new,
            }
        }
        0
    }

    /// The first stack the holder at `from` gives that `to` takes (any, with no holder there), at most `most` of it, out of it. (Not an engine's: the
    /// empty bucket in a boiler is for its pump.)
    pub(super) fn draw(&mut self, from: Block, most: u16, to: Option<Block>) -> Option<Stack> {
        if engine::shaft::SHAFTS.of(self.world.block(from)).is_some_and(|p| matches!(p.kind, engine::shaft::Kind::Engine { .. })) {
            return None;
        }
        // (a furnace's out slots only, each of them)
        let (slots, ks): (&[Slot], Vec<usize>) = match self.holds(from)? {
            Holds::Chest => (self.chests.get(&key(from))?, (0..items::CHEST_SLOTS).collect()),
            Holds::Furnace => (&self.furnaces.get(&key(from))?.slots, furnace::OUTS.to_vec()),
        };
        let takes = |s: &Stack| to.is_none_or(|t| self.holds(t).is_some_and(|z| self.put_into(z, t, Stack { n: 1, ..*s }).is_some()));
        let k = ks.into_iter().find(|&k| slots.get(k).and_then(|s| s.as_ref()).is_some_and(takes))?;
        let slot = match self.holds(from)? {
            Holds::Chest => &mut self.chests.get_mut(&key(from))?[k],
            Holds::Furnace => &mut self.furnaces.get_mut(&key(from))?.slots[k],
        };
        let s = slot.as_mut()?;
        let out = Stack { n: s.n.min(most), ..*s };
        s.n -= out.n;
        if s.n == 0 {
            *slot = None;
        }
        Some(out)
    }

    /// The cell the belt at `b`, running `d`, brings things to, belt after belt; None for a ring.
    fn belt_end(&self, b: Block, d: glam::IVec3) -> Option<Block> {
        let mut c = Block { pos: b.pos + d, ..b };
        for _ in 0..LONG {
            let Some(d) = self.world.turning.get(&c).and_then(|_| engine::belt::runs(self.world.block(c))) else { return Some(c) };
            c.pos += d;
        }
        None
    }

    /// The conveyors' ends (`engine::belt` moves what lies on them), four times a second.
    pub(super) fn conveyors(&mut self) {
        if !self.tick.is_multiple_of(EVERY / 2) || self.world.turning.is_empty() {
            return;
        }
        let mut belts: Vec<(Block, glam::IVec3)> = self.world.turning.keys().filter_map(|b| Some((*b, engine::belt::runs(self.world.block(*b))?))).collect();
        if belts.is_empty() {
            return;
        }
        // what lies near the end of a belt with a holder there, at its level or the stack's own, goes in
        let w = &self.world;
        let (mut at_end, mut on, mut aside) = (Vec::new(), Vec::new(), Vec::new());
        for r in &w.rigid.list {
            let Some(l) = &r.loose else { continue };
            let up = phys::up(w, r.pos);
            // a sorter (a belt that shows its filter, ADR 0485) sends what it picks off its left side as it crosses its middle: on it past
            // the middle, or on it before the middle at the last look (where it was a look ago by its speed) and past it now, so one faster
            // than the looks still turns (ADR 0488). Only where it has somewhere to go: a holder there, or a cell that is not solid.
            let was = r.pos - r.v * ((EVERY / 2) as f64 / TICK_HZ);
            let crossed = [w.block_at(r.pos - up * 0.35), w.block_at(was - up * 0.35)].into_iter().find(|&b| {
                let d = w.turning.get(&b).and_then(|_| engine::belt::runs(w.block(b)));
                d.is_some_and(|d| self.shows(b) > 0 && engine::belt::along(w, b, d, r.pos).0 > 0.5 && (b == w.block_at(r.pos - up * 0.35) || engine::belt::along(w, b, d, was).0 <= 0.5))
            });
            if let Some(b) = crossed {
                let d = engine::belt::runs(w.block(b)).unwrap();
                let side = Block { pos: b.pos + glam::IVec3::new(-d.y, d.x, 0), ..b };
                let picks = self.chests.get(&key(b)).and_then(|f| f[0]).is_some_and(|f| ITEMS.alike(f, l.stack));
                if picks && (self.holds(self.down_chutes(side)).is_some() || !BLOCKS.solid(w.block(side))) {
                    on.push(r.id);
                    aside.push((r.id, l.stack, side));
                    continue;
                }
            }
            let b = w.block_at(r.pos - up * 0.35);
            let Some(d) = w.turning.get(&b).and_then(|_| engine::belt::runs(w.block(b))) else { continue };
            on.push(r.id);
            if engine::belt::along(w, b, d, r.pos).0 > 0.5 {
                at_end.push((r.id, l.stack, b, d));
            }
        }
        for (id, st, side) in aside {
            // into a holder there (or under its chutes), else laid on the cell there, on a belt or the ground
            let to = [0, 1].map(|z| self.down_chutes(Block { pos: side.pos + glam::IVec3::Z * z, ..side })).into_iter().find(|c| self.holds(*c).is_some());
            let left = to.map_or(st.n, |c| self.fill(c, st));
            self.world.rigid.remove(id);
            if left > 0 {
                let p = self.world.block_centre(side);
                let (turn, _) = engine::rigid::cell_turn(&self.world, side);
                let up = phys::up(&self.world, p);
                self.world.rigid.spawn_loose(super::piles::loose_of(Stack { n: left, ..st }, (0, 0), 0), p + up * 0.65, turn, DVec3::ZERO, DVec3::ZERO);
            }
        }
        for (id, s, b, d) in at_end {
            for z in [0, 1] {
                let to = self.down_chutes(Block { pos: b.pos + d + glam::IVec3::Z * z, ..b });
                let left = self.fill(to, s);
                if left == s.n {
                    continue;
                }
                if left == 0 {
                    self.world.rigid.remove(id);
                } else {
                    self.world.rigid.list.iter_mut().filter(|r| r.id == id).filter_map(|r| r.loose.as_mut()).for_each(|l| l.stack.n = left);
                    self.world.rigid.changed(id);
                }
                break;
            }
        }
        if !self.tick.is_multiple_of(4 * EVERY) {
            return;
        }
        // (in the same order on every run)
        belts.sort_unstable_by_key(|b| key(b.0));
        let mut rigid = std::mem::take(&mut self.world.rigid);
        // one that waited asleep behind another goes on
        rigid.wake(&on);
        for (b, d) in belts {
            let from = [0, 1].map(|z| Block { pos: b.pos - d + glam::IVec3::Z * z, ..b }).map(|c| engine::multiblocks::of(&self.world, c).unwrap_or(c));
            if from.iter().all(|c| self.holds(*c).is_none()) {
                continue;
            }
            let mid = self.world.block_centre(b);
            let (up, back) = (phys::up(&self.world, mid), self.world.block_centre(Block { pos: b.pos - d, ..b }) - mid);
            let start = mid + up * 0.65 + back * 0.3;
            let open = !BLOCKS.solid(self.world.block(Block { pos: b.pos + glam::IVec3::Z, ..b }));
            if !open || rigid.list.iter().any(|r| r.loose.is_some() && r.pos.distance(start) < 0.5) {
                continue;
            }
            // only what the holder at its end takes, or while no heap lies there
            let end = self.belt_end(b, d);
            let to = end.and_then(|e| [0, 1].map(|z| self.down_chutes(Block { pos: e.pos + glam::IVec3::Z * z, ..e })).into_iter().find(|c| self.holds(*c).is_some()));
            if let (Some(e), None) = (end, to) {
                let e = self.world.block_centre(e);
                if rigid.list.iter().filter(|r| r.loose.is_some() && r.pos.distance(e) < HEAP_M).count() >= HEAP {
                    continue;
                }
            }
            let Some(s) = from.into_iter().find_map(|c| self.draw(c, LOAD, to)) else { continue };
            let (turn, _) = engine::rigid::cell_turn(&self.world, b);
            rigid.spawn_loose(super::piles::loose_of(s, (0, 0), 0), start, turn, -back, DVec3::ZERO);
        }
        self.world.rigid = rigid;
    }

    /// Every half second each run of chutes passes one item down (`pass`).
    pub(super) fn chutes(&mut self) {
        if self.chutes.is_empty() || !self.tick.is_multiple_of(EVERY) {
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
            self.pass(up, self.down_chutes(b));
        }
    }

    /// One item from the holder at `from` into the holder at `to`, the first that fits; whether one went.
    fn pass(&mut self, from: Block, to: Block) -> bool {
        // (any cell of a steel boiler is the boiler)
        let [from, to] = [from, to].map(|b| engine::multiblocks::of(&self.world, b).unwrap_or(b));
        let (Some(a), Some(z)) = (self.holds(from), self.holds(to)) else { return false };
        let (fk, tk) = (key(from), key(to));
        let src: Vec<Slot> = match a {
            Holds::Chest => self.chests.get(&fk).cloned().unwrap_or_default(),
            Holds::Furnace => self.furnace_slots(from),
        };
        let takes: Vec<usize> = match a {
            Holds::Chest => (0..src.len()).collect(),
            Holds::Furnace => furnace::OUTS.to_vec(),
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

    /// Whether `to` has no holder, or one with room for one of `item` (a mining drill stops when it has none, ADR 0488).
    pub(super) fn room_for(&self, to: Block, item: u16) -> bool {
        self.holds(to).is_none_or(|z| self.put_into(z, to, Stack::new(item, 1)).is_some())
    }

    /// The slots of the holder at `to` with `one` put in, or None where it does not fit: a chest onto a stack of the
    /// item with room, else the first empty slot; a furnace's fuel slot for a fuel, else the input slot that holds the
    /// item, else the first empty one where it goes with what the others hold (`Furnace::agrees`), by its rules.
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
                let choice = self.furnaces.get(&key(to)).and_then(|f| f.choice.clone());
                let fits = |new: Vec<Slot>| furnace::fits(&new, &old, &RECIPES, def, &choice).then_some(new);
                if !def.driven && !def.powered && RECIPES.fuel(one.item).is_some() {
                    let mut new = old.clone();
                    return merge(&mut new, &[furnace::FUEL]).then_some(new).and_then(fits);
                }
                if let Some(k) = furnace::INS.into_iter().find(|&k| old[k].is_some_and(|s| s.item == one.item)) {
                    let mut new = old.clone();
                    return merge(&mut new, &[k]).then_some(new).and_then(fits);
                }
                furnace::INS.into_iter().filter(|&k| old[k].is_none()).find_map(|k| {
                    let mut new = old.clone();
                    new[k] = Some(one);
                    let now = furnace::Furnace { slots: new, choice: choice.clone(), ..Default::default() };
                    now.agrees(def, &RECIPES).then_some(now.slots).and_then(fits)
                })
            }
        }
    }
}
