//! Server: Luna's industry ([draft]). The regolith harvester strips loose dust from a square round itself, a block at a time by its power
//! share, into the holder or chute behind it. The reactors (thorium, fusion) are dynamos with no shaft: each gives its watts while fuel is
//! in it, slowed by its casing's heat (`cooling`), and burns its fuel only for the share it is asked for.
//! Nothing of it is saved: a harvester looks over its square again after a load.
use super::*;
use engine::power::{Kind, MACHINES};
use engine::recipes::RECIPES;
use glam::IVec3;

/// How far a harvester strips on each axis, m, and how many blocks down from the layer it stands beside (taste defaults).
const REACH: i32 = 12;
const DEEP: i32 = 4;
/// Seconds a block of dust takes at full power (taste default: a mare's square in some 40 minutes).
const STRIP_S: f32 = 1.0;
/// Cells it looks at in one go at most, and the seconds it rests after a whole look round found nothing.
const LOOKS: u32 = 256;
const REST_S: u64 = 10;

/// A harvester's work: the next cell of its square to look at, how many it looked at since it last found dust, the seconds on the block it is
/// at, and the tick it looks again after finding none.
#[derive(Default, Clone, Copy)]
pub(super) struct Strip {
    next: u32,
    empty: u32,
    secs: f32,
    rests: u64,
}

const SIDE: u32 = (2 * REACH + 1) as u32;
const CELLS: u32 = SIDE * SIDE * DEEP as u32;

/// Whether `m` is a regolith harvester, any turn.
pub(super) fn is_harvester(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.upright() == BLOCKS.id("regolith harvester"))
}

/// The dusts a harvester's buckets lift: loose, no rock among them.
fn dust(m: u16) -> bool {
    ["regolith", "mare regolith", "fresh regolith", "mars regolith"].iter().any(|n| BLOCKS.id(n) == m)
}

/// Whether `m` is a reactor: a dynamo that burns fuel (its block has works, data/recipes.toml; not one that `generates`, which
/// burns a fuel in its fire).
pub(super) fn is_reactor(m: u16) -> bool {
    matches!(MACHINES.of(m).map(|r| r.kind), Some(Kind::Dynamo { .. })) && RECIPES.furnace(m).is_some_and(|d| !d.generates)
}

impl Server {
    /// Where a machine that faces a way (a drill's head, a harvester's wheel) puts what it digs: the cell behind it, or its own when that
    /// is over its face's edge.
    pub(super) fn behind(&self, b: Block) -> Block {
        let t = engine::edit::TURNS[BLOCKS.get(self.world.block(b)).map_or(0, |d| d.turn as usize) % 4];
        let (n, back) = (self.world.bodies[b.body as usize].n, b.pos - IVec3::new(t[0], t[1], 0));
        if (0..n).contains(&back.x) && (0..n).contains(&back.y) { Block { pos: back, ..b } } else { b }
    }

    /// The `i`th cell of the square of the harvester at `b`: the layer it stands in first, then down; None within a block of itself (it would
    /// dig its own footing), or off its face or under the floor.
    fn strip_cell(&self, b: Block, i: u32) -> Option<Block> {
        let (x, y, z) = ((i % SIDE) as i32 - REACH, (i / SIDE % SIDE) as i32 - REACH, (i / (SIDE * SIDE)) as i32);
        let c = Block { pos: b.pos + IVec3::new(x, y, -z), ..b };
        let n = self.world.bodies[b.body as usize].n;
        let ok = x.abs().max(y.abs()) > 1 && (0..n).contains(&c.pos.x) && (0..n).contains(&c.pos.y) && !self.world.closed_floor(c);
        ok.then_some(c)
    }

    /// Whether the harvester may lift the block of `c`: dust with nothing on it (so nothing standing, no rail and no machine loses its
    /// footing).
    fn strips(&self, c: Block) -> bool {
        dust(self.world.block(c)) && self.world.block(Block { pos: c.pos + IVec3::Z, ..c }) == AIR
    }

    /// The dust the harvester at `b` lifts next, with room for it behind; it looks on from where it was, `LOOKS` cells at a time, and draws
    /// on while it looks.
    pub(super) fn strip_next(&mut self, b: Block) -> bool {
        let k = key(b);
        let mut st = self.strips.get(&k).copied().unwrap_or_default();
        if self.tick < st.rests {
            return false;
        }
        let mut found = false;
        for _ in 0..LOOKS {
            if self.strip_cell(b, st.next).is_some_and(|c| self.strips(c)) {
                (found, st.empty) = (true, 0);
                break;
            }
            (st.next, st.empty) = ((st.next + 1) % CELLS, st.empty + 1);
            if st.empty >= CELLS {
                st = Strip { rests: self.tick + REST_S * TICK_HZ as u64, ..Default::default() };
                break;
            }
        }
        let rests = st.rests > self.tick;
        self.strips.insert(k, st);
        if !found {
            return !rests;
        }
        let m = self.strip_cell(b, st.next).map_or(AIR, |c| self.world.block(c));
        self.room_for(self.down_chutes(self.behind(b)), m)
    }

    /// Every harvester at work a tick on by its power share: a block lifted is this tick's edit, and goes into the holder (or down the chute)
    /// behind the harvester, or lies there.
    pub(super) fn harvesting(&mut self, changed: &mut Vec<(Block, u16)>) {
        self.strips.retain(|k, _| is_harvester(self.world.block(unkey(*k))));
        let at_work: Vec<PileKey> = self.elec.working().filter(|k| is_harvester(self.world.block(unkey(*k)))).collect();
        for k in at_work {
            let b = unkey(k);
            let share = self.elec.share(k);
            let Some(st) = self.strips.get_mut(&k) else { continue };
            st.secs = (st.secs + self.dt as f32 * share).min(STRIP_S);
            if st.secs < STRIP_S || !self.strip_next(b) {
                continue;
            }
            let next = self.strips[&k].next;
            let Some(c) = self.strip_cell(b, next).filter(|c| self.strips(*c)) else { continue };
            if let Some(st) = self.strips.get_mut(&k) {
                st.secs = 0.0;
            }
            let item = self.world.block(c);
            self.world.set_block(c, AIR);
            changed.push((c, AIR));
            // (booked as a hand's dig books what it takes)
            *self.item_made.entry(item).or_default() += 1;
            let behind = self.behind(b);
            let left = self.fill(self.down_chutes(behind), Stack::new(item, 1));
            if left > 0 {
                self.lay(behind, vec![Stack::new(item, left)], (0, 0));
            }
        }
    }

    /// The share of its watts the reactor `m` at `b` can give now: its casing's speed while fuel is in it and room for the spent, else
    /// nothing. None for any other block.
    pub(super) fn reactor(&self, b: Block, m: u16) -> Option<f64> {
        let def = RECIPES.furnace(m).filter(|_| is_reactor(m))?;
        let fuelled = self.furnaces.get(&key(b)).is_some_and(|f| f.wants(def, &RECIPES).is_some());
        Some(if fuelled { engine::cooling::speed(self.cool.heat.get(&key(b)).copied().unwrap_or(0.0)) } else { 0.0 })
    }

    /// The share of its full rate the reactor at `b` burns its fuel at: what it can give at the share its network asks. None for any other.
    pub(super) fn reactor_burns(&self, b: Block, m: u16) -> Option<f64> {
        Some(self.reactor(b, m)? * self.elec.asked(key(b)))
    }
}
