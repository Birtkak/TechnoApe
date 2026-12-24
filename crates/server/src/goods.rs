//! Server: goods by the thousand ([draft], docs/plans/electric-to-space.md).
//! - The bucket elevator lifts by wire: what a belt or a chute puts in any cell of a run of them, or what the holder under the run gives, goes up to
//!   its top cell, or the holder over that. Each cell holds goods as a chest does, so a belt behind the top one takes them on (`chutes`).
//! - The silo holds one kind of thing, `SILO` of it, in the first of its chest's slots.
use super::*;
use engine::notice::{Notice, Tone};

/// How many of its one kind a silo holds (taste default: some 7 chests; a loaded silo dug lies in 128 heaps).
pub(super) const SILO: u16 = 8192;
/// Cells a run of elevators has at most, and the things it lifts a second at full power: a belt's one lane.
const RUN: usize = 64;
const LIFTS: f64 = 10.0;

pub(super) fn is_silo(m: u16) -> bool {
    // (kept: asked of every holder a belt or a chute looks at)
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("silo"));
    m == *ID
}

pub(super) fn is_elevator(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("bucket elevator"));
    m == *ID
}

impl Server {
    /// The bottom and top cells of the run of elevators `b` is in.
    pub(super) fn elevator_run(&self, b: Block) -> (Block, Block) {
        let end = |way: i32| {
            let mut c = b;
            for _ in 0..RUN {
                let n = Block { pos: c.pos + glam::IVec3::Z * way, ..c };
                if !is_elevator(self.world.block(n)) {
                    break;
                }
                c = n;
            }
            c
        };
        (end(-1), end(1))
    }

    /// What the run whose bottom cell is `low` lifts next: from where to where. None with nothing to lift or no room for it, and for a cell that is no
    /// bottom one (the bottom alone draws and lifts, for all of it).
    fn lifts_next(&self, low: Block) -> Option<(Block, Block)> {
        let (bottom, top) = self.elevator_run(low);
        if bottom != low {
            return None;
        }
        let up = |b: Block, k: i32| Block { pos: b.pos + glam::IVec3::Z * k, ..b };
        let over = engine::multiblocks::of(&self.world, up(top, 1)).unwrap_or(up(top, 1));
        let to = if self.holds_goods(over) { over } else { top };
        let under = engine::multiblocks::of(&self.world, up(low, -1)).unwrap_or(up(low, -1));
        std::iter::once(under).chain((0..=top.pos.z - low.pos.z).map(|k| up(low, k))).filter(|f| *f != to).find(|f| self.passes(*f, to)).map(|f| (f, to))
    }

    /// Whether the elevator cell `b` has something to lift: what makes it a load.
    pub(super) fn elevates(&self, b: Block) -> bool {
        self.lifts_next(b).is_some()
    }

    /// Every elevator at work a tick on by its power share.
    pub(super) fn bucket_elevators(&mut self) {
        let at_work: Vec<PileKey> = self.elec.working().filter(|k| is_elevator(self.world.block(unkey(*k)))).collect();
        for k in at_work {
            // (its beat from its share: half its power, every other one)
            let beat = (TICK_HZ / (LIFTS * self.elec.share(k).max(0.05) as f64)).round() as u64;
            if self.tick.is_multiple_of(beat.max(1)) {
                if let Some((from, to)) = self.lifts_next(unkey(k)) {
                    self.pass(from, to);
                }
            }
        }
    }

    /// Client i's place button on the silo at `at`: the stack in hand goes in when it is what the silo holds, or the silo is empty; else a stack comes
    /// out. It says what is in it.
    pub(super) fn use_silo(&mut self, i: usize, at: Block) {
        let mut slots = self.chests.get(&key(at)).cloned().unwrap_or_else(|| vec![None; items::CHEST_SLOTS]);
        let c = &mut self.clients[i];
        let k = c.hand as usize;
        let in_hand = c.slots[k].filter(|s| s.payload == 0 && ITEMS.stack(s.item) > 1);
        let line = match (in_hand, slots[0]) {
            (Some(st), held) if held.is_none_or(|h| h.item == st.item) => {
                let had = held.map_or(0, |h| h.n);
                let n = st.n.min(SILO - had);
                slots[0] = Some(Stack { n: had + n, ..st });
                c.slots[k] = (st.n > n).then_some(Stack { n: st.n - n, ..st });
                None
            }
            (_, Some(h)) => {
                let n = h.n.min(ITEMS.stack(h.item));
                let taken = n - items::give(&mut c.slots, Stack { n, ..h });
                slots[0] = (h.n > taken).then_some(Stack { n: h.n - taken, ..h });
                None
            }
            _ => Some("the silo is empty: use a stack of anything on it, or run a belt and a funnel into it".to_string()),
        };
        let line = line.unwrap_or_else(|| slots[0].map_or("the silo is empty".into(), |s| format!("in the silo: {} {}, room for {}", s.n, ITEMS.name(s.item), SILO - s.n)));
        c.inv_dirty = true;
        c.tell(Notice::told(Tone::Info, "goods", &line));
        if slots[0].is_some() { self.chests.insert(key(at), slots) } else { self.chests.remove(&key(at)) };
        self.piles_changed.push(at);
    }

    /// The silos' kinds shown on them: told when one changed (a belt filled it, a chute emptied it).
    pub(super) fn show_silos(&mut self) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let now: HashMap<PileKey, u16> = self.chests.iter().filter(|(k, _)| is_silo(self.world.block(unkey(**k)))).filter_map(|(k, v)| Some((*k, v[0]?.item))).collect();
        for k in now.keys().chain(self.silos.keys()) {
            if now.get(k) != self.silos.get(k) {
                self.piles_changed.push(unkey(*k));
            }
        }
        self.silos = now;
    }
}
