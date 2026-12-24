//! Server: goods by the thousand ([draft], docs/plans/electric-to-space.md).
//! - The bucket elevator lifts by wire: what a belt or a chute puts in any cell of a run of them, or what the holder under the run gives, goes up to
//!   its top cell, or the holder over that. Each cell holds goods as a chest does, so a belt behind the top one takes them on (`chutes`).
//! - The silo holds one kind of thing, `SILO` of it, in the first of its chest's slots.
//! - The automatic switch, a wire while closed, opens and closes by what it hangs on: a holder's stock, or a battery's charge.
use engine::notice::{Notice, Tone};
use super::*;
use engine::furnace::OUTS;
use engine::power::{Kind, MACHINES};
use engine::recipes::RECIPES;

/// How many of its one kind a silo holds (taste default: some 7 chests; a loaded silo dug lies in 128 heaps).
pub(super) const SILO: u16 = 8192;
/// Cells a run of elevators has at most, and the things it lifts a second at full power: a belt's one lane.
const RUN: usize = 64;
const LIFTS: f64 = 10.0;
/// The shares of a battery's charge at which an automatic switch closes and opens, and the most stacks it is set to.
const LOW: f64 = 0.2;
const HIGH: f64 = 0.9;
const MOST: u16 = 16;

fn named(m: u16) -> &'static str {
    BLOCKS.get(m).map_or("", |d| BLOCKS.get(d.upright()).map_or("", |d| d.name.as_str()))
}

pub(super) fn is_silo(m: u16) -> bool {
    // (kept: asked of every holder a belt or a chute looks at)
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("silo"));
    m == *ID
}

pub(super) fn is_elevator(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("bucket elevator"));
    m == *ID
}

/// Whether `m` is an automatic switch, and if so whether it is closed.
pub(super) fn auto(m: u16) -> Option<bool> {
    match named(m) {
        "automatic switch" => Some(true),
        "automatic switch off" => Some(false),
        _ => None,
    }
}

impl Server {
    /// The bottom and top cells of the run of elevators `b` is in.
    fn elevator_run(&self, b: Block) -> (Block, Block) {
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

    /// What the automatic switch at `b` hangs on: the cell at its back.
    fn auto_back(&self, b: Block) -> Block {
        let t = engine::edit::TURNS[BLOCKS.get(self.world.block(b)).map_or(0, |d| d.turn as usize) % 4];
        let c = Block { pos: b.pos + glam::IVec3::new(t[0], t[1], 0), ..b };
        engine::multiblocks::of(&self.world, c).unwrap_or(c)
    }

    /// Whether the automatic switch at `b`, closed or not (`on`), is closed now: hanging on a battery, closed from a fifth of its charge until nine
    /// tenths; on a holder, open once it is full (or has as many stacks as are in the switch of the thing set) until half of that is gone. On
    /// nothing it stays as it is. On a dial with a rule (ADR 0615, `dials`) it is closed while that holds.
    fn auto_wants(&self, b: Block, on: bool) -> bool {
        let back = self.auto_back(b);
        if let Some(holds) = self.dial_holds(back) {
            return holds;
        }
        if let Some(Kind::Store { capacity, .. }) = MACHINES.of(self.world.block(back)).map(|r| r.kind) {
            let share = self.elec.stored.get(&key(back)).copied().unwrap_or(0.0) / capacity;
            return if on { share < HIGH } else { share <= LOW };
        }
        let furnace = RECIPES.furnace(self.world.block(back)).is_some();
        if !furnace && !self.chest_at(back) {
            return on;
        }
        let none = Vec::new();
        let slots: &Vec<Slot> = if furnace { self.furnaces.get(&key(back)).map_or(&none, |f| &f.slots) } else { self.chests.get(&key(back)).unwrap_or(&none) };
        let full = if let Some(set) = self.chests.get(&key(b)).and_then(|v| v[0]) {
            // (what comes out of a machine, not what waits in it)
            let there: u32 = slots.iter().enumerate().filter(|(k, _)| !furnace || OUTS.contains(k)).filter_map(|(_, s)| s.filter(|s| s.item == set.item)).map(|s| s.n as u32).sum();
            there as f64 / (set.n as f64 * ITEMS.stack(set.item) as f64)
        } else if is_silo(self.world.block(back)) {
            slots.first().copied().flatten().map_or(0.0, |s| s.n as f64 / SILO as f64)
        } else if furnace {
            OUTS.iter().filter_map(|&k| slots.get(k).copied().flatten()).map(|s| s.n as f64 / ITEMS.stack(s.item) as f64).fold(0.0, f64::max)
        } else {
            slots.iter().flatten().count() as f64 / items::CHEST_SLOTS as f64
        };
        if on { full < 1.0 } else { full <= 0.5 }
    }

    /// Once a second each automatic switch opens or closes by what it hangs on: an edit.
    pub(super) fn auto_switches(&mut self, changed: &mut Vec<(Block, u16)>) {
        if self.autos.is_empty() || !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let (on_id, off_id) = (BLOCKS.id("automatic switch"), BLOCKS.id("automatic switch off"));
        for k in self.autos.iter().copied().collect::<Vec<_>>() {
            let b = unkey(k);
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            let m = self.world.block(b);
            let Some(on) = auto(m) else {
                self.autos.remove(&k);
                continue;
            };
            if self.auto_wants(b, on) != on {
                let turn = m - if on { on_id } else { off_id };
                let to = turn + if on { off_id } else { on_id };
                self.world.set_block(b, to);
                changed.push((b, to));
            }
        }
    }

    /// Client i's place button on the automatic switch at `at`: one of the thing in hand sets it to a stack of that, each more to one stack more; anything
    /// else in hand, or nothing, gives them back. It says what it waits for.
    pub(super) fn use_auto(&mut self, i: usize, at: Block) {
        let mut slots = self.chests.get(&key(at)).cloned().unwrap_or_else(|| vec![None; items::CHEST_SLOTS]);
        let c = &mut self.clients[i];
        let k = c.hand as usize;
        match (c.slots[k].filter(|s| s.payload == 0), slots[0]) {
            (Some(st), held) if held.is_none_or(|h| h.item == st.item && h.n < MOST) => {
                slots[0] = Some(Stack { n: held.map_or(0, |h| h.n) + 1, ..st });
                c.slots[k] = (st.n > 1).then_some(Stack { n: st.n - 1, ..st });
            }
            (_, Some(h)) => {
                let over = items::give(&mut c.slots, h);
                slots[0] = (over > 0).then_some(Stack { n: over, ..h });
            }
            _ => {}
        }
        c.inv_dirty = true;
        let set = slots[0];
        if set.is_some() { self.chests.insert(key(at), slots) } else { self.chests.remove(&key(at)) };
        self.piles_changed.push(at);
        let back = self.auto_back(at);
        let m = self.world.block(back);
        let what = named(m);
        let line = if matches!(MACHINES.of(m).map(|r| r.kind), Some(Kind::Store { .. })) {
            format!("it closes when the {what} behind it is down to 20 %, and opens at 90 %")
        } else if engine::dials::of(m).is_some() {
            format!("it follows the rule of the {what} behind it")
        } else if RECIPES.furnace(m).is_none() && !self.chest_at(back) {
            "it hangs on nothing: put its back against a chest, a silo, a machine or a battery".into()
        } else if let Some(s) = set {
            let n = s.n as u32 * ITEMS.stack(s.item) as u32;
            format!("it opens when the {what} behind it holds {n} {}, and closes at {}", ITEMS.name(s.item), n / 2)
        } else {
            format!("it opens when the {what} behind it is full, and closes when that is half empty; use a thing on it to count that alone")
        };
        self.clients[i].tell(Notice::told(Tone::Info, "goods", &line));
    }
}
