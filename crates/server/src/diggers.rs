//! Server: the steam digger (ADR 0402): on a shaft, it bores a hole 3 x 3 wide straight down under itself, a block at a time, and puts what it digs
//! in a chest beside it. It stands when no chest there has room, when it meets what a steel pick does not take, or `DEEP` blocks down.
//! shortcut: what it bore is read off the world, only the seconds on the block it is at are kept, and not saved.
use super::*;
use engine::edit;
use engine::items::Tool;
use glam::IVec3;

/// How far down it goes, and how much faster than a bare hand it digs at its full rate (taste defaults: a block of stone in 1.5 s).
const DEEP: i32 = 64;
const SPEED: f32 = 5.0;
/// Ticks between two looks of one that stands.
const LOOK: u64 = TICK_HZ as u64;

pub(super) struct Bore {
    /// The block it is at, None while it stands; the seconds it was bored for.
    at: Option<Block>,
    secs: f32,
}

impl Server {
    /// Whether the digger at `b` has a block to bore: what makes it a load on its shaft.
    pub(super) fn digs_now(&self, b: Block) -> bool {
        self.diggers.get(&key(b)).is_some_and(|d| d.at.is_some())
    }

    /// The next block under the digger at `b`, layer by layer, its middle last (the client stands the bit there), and what it gives; None when it is done, or the block is not for it.
    fn bores(&self, b: Block) -> Option<(Block, Vec<u16>)> {
        let w = &self.world;
        let n = w.bodies[b.body as usize].n;
        let layer = |z: i32| (0..9).map(move |k| Block { pos: b.pos + IVec3::new((k + 5) % 9 % 3 - 1, (k + 5) % 9 / 3 - 1, -z), ..b });
        let inside = |c: &Block| c.pos.z >= 0 && (0..n).contains(&c.pos.x) && (0..n).contains(&c.pos.y);
        let at = (1..=DEEP).flat_map(layer).filter(inside).find(|c| BLOCKS.get(w.block(*c)).is_some_and(|d| d.solid || d.hardness > 0.0))?;
        let m = w.block(at);
        let d = BLOCKS.get(m)?;
        let pick: &Tool = ITEMS.named("steel pick").and_then(|i| ITEMS.get(i))?.tool.as_ref()?;
        // (never what someone put there: a chest, a machine, a chute, a bed)
        if w.closed_floor(at) || d.flame || d.grade > pick.grade || d.window.is_some() || d.model.is_some() || d.above.is_some() || d.below.is_some() || engine::boiler::of(w, at).is_some() {
            return None;
        }
        // rock and ore come up as their rubble, the rest as a dig by hand gives it
        let gives = if let Some((item, n)) = edit::yields(m) {
            vec![item; n as usize]
        } else if let Some(v) = engine::farm::drops(m, cell_hash(at, self.tick0.wrapping_add(self.tick))) {
            v
        } else {
            let mut v = vec![Some(edit::dug(m, true)).filter(|r| *r != AIR).or(d.drops).unwrap_or(m)];
            v.extend(edit::held(w, at, m));
            v
        };
        Some((at, gives))
    }

    /// The chest beside the digger at `b` with room for all of `gives`.
    fn digs_into(&self, b: Block, gives: &[u16]) -> Option<(Block, Vec<Slot>)> {
        [IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y].map(|d| Block { pos: b.pos + d, ..b }).into_iter().find_map(|c| {
            BLOCKS.get(self.world.block(c)).filter(|d| d.window.as_deref() == Some("chest"))?;
            let mut slots = self.chests.get(&key(c)).cloned().unwrap_or_else(|| vec![None; items::CHEST_SLOTS]);
            gives.iter().all(|g| items::add(&mut slots, 0..items::CHEST_SLOTS, Stack::new(*g, 1)) == 0).then_some((c, slots))
        })
    }

    /// Every digger a tick on, by the drive its shaft gave it; a block bored through is this tick's edit.
    pub(super) fn diggers(&mut self, changed: &mut Vec<(Block, u16)>) {
        let digger = BLOCKS.id("steam digger");
        for k in self.shafts.cells().filter(|k| self.world.edit(unkey(*k)) == Some(digger)).collect::<Vec<_>>() {
            let b = unkey(k);
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            let rate = self.shafts.drive(k);
            let d = self.diggers.entry(k).or_insert(Bore { at: None, secs: 0.0 });
            d.secs += self.dt as f32 * rate * SPEED;
            let (at, secs) = (d.at, d.secs);
            // at work: not before the block's own time; standing: a look a second
            if at.map_or(self.tick % LOOK != 0, |c| BLOCKS.get(self.world.block(c)).is_some_and(|d| secs < d.hardness)) {
                continue;
            }
            let next = self.bores(b).and_then(|(c, gives)| Some((c, self.digs_into(b, &gives)?, gives)));
            let Some((c, (chest, slots), gives)) = next else {
                self.diggers.insert(k, Bore { at: None, secs: 0.0 });
                continue;
            };
            if at != Some(c) {
                self.diggers.insert(k, Bore { at: Some(c), secs: 0.0 });
                continue;
            }
            self.chests.insert(key(chest), slots);
            for g in gives {
                *self.item_made.entry(g).or_default() += 1;
            }
            let was = self.world.block(c);
            self.world.set_block(c, AIR);
            changed.push((c, AIR));
            self.events.push(Event::Edit { at: c, was, now: AIR, by: None });
            let next = self.bores(b).map(|n| n.0);
            self.diggers.insert(k, Bore { at: next, secs: 0.0 });
        }
        self.diggers.retain(|k, _| self.world.edit(unkey(*k)) == Some(digger));
    }
}
