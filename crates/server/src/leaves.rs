//! Leaf decay (the developer, 2026-12-09: "leaf decay like mc"): leaves with no wood within `REACH` steps through
//! leaves fall a few seconds after a change beside them, as Minecraft's do.
use super::*;

/// Steps through leaves (to the 26 cells round) a leaf may lie from wood and live.
pub(super) const REACH: u32 = engine::biomes::LEAF_REACH;
/// Seconds a leaf cut off waits before it falls, at most (each its own share, by its cell).
pub(super) const WAIT_S: f64 = 6.0;
/// The most leaves one change looks through: a crown larger is left as it is (shortcut: none of it falls; a
/// larger reach when such crowns are met).
const MOST: usize = 4096;
/// Leaves that fall a tick, at most; the rest wait their turn.
const A_TICK: usize = 64;

/// The 26 cells round b on its face (edges and corners too: the willow's curtains hang by their corners; none across
/// a face's edge, none under layer 0).
fn round(w: &World, b: Block) -> impl Iterator<Item = Block> {
    let n = w.bodies[b.body as usize].n;
    (-1..=1)
        .flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| glam::IVec3::new(x, y, z))))
        .filter(|d| *d != glam::IVec3::ZERO)
        .map(move |d| Block { pos: b.pos + d, ..b })
        .filter(move |c| c.pos.x >= 0 && c.pos.y >= 0 && c.pos.x < n && c.pos.y < n && c.pos.z >= 0)
}

fn is_leaves(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.name.ends_with(" leaves"))
}

/// A tree's trunk (planks, a chest or a door hold no leaves; a shrub's trunk is air).
fn is_wood(m: u16) -> bool {
    m != AIR && engine::biomes::ROWS.plants.iter().any(|p| p.trunk == m)
}

impl Server {
    /// Leaves beside this tick's changes that no wood holds now (none within `REACH` steps through leaves) wait to
    /// fall, each its own share of `WAIT_S`. shortcut: the wait is not saved (a load leaves them hanging until the
    /// next change beside them); placed leaves fall as grown ones do (Minecraft keeps placed leaves); wood across a
    /// face's edge holds nothing (`round` stays on the face), so such a crown cut beside it may lose its far leaves.
    pub(super) fn note_leaves(&mut self, changed: &[(Block, u16)]) {
        let mut seen = BTreeSet::new();
        // only a cell gone (dug, burnt, fallen) can cut leaves off: water and snow changing are no reason to look
        for &(b, m) in changed {
            if m != AIR {
                continue;
            }
            for n in round(&self.world, b).collect::<Vec<_>>() {
                if !seen.contains(&key(n)) && !self.decaying.contains(&key(n)) && is_leaves(self.world.block(n)) {
                    self.cut_off(n, &mut seen);
                }
            }
        }
    }

    /// The leaves joined to `start` (by the 26 cells round) that lie past `REACH` from wood, put in `decay`.
    fn cut_off(&mut self, start: Block, seen: &mut BTreeSet<PileKey>) {
        let world = &self.world;
        let mut all = vec![start];
        seen.insert(key(start));
        let mut k = 0;
        while k < all.len() {
            if all.len() > MOST {
                return;
            }
            for n in round(world, all[k]) {
                if is_leaves(world.block(n)) && seen.insert(key(n)) {
                    all.push(n);
                }
            }
            k += 1;
        }
        // steps from wood, out from the leaves that touch it
        let mut near: BTreeMap<PileKey, u32> = BTreeMap::new();
        let mut ring: Vec<Block> = all.iter().copied().filter(|b| round(world, *b).any(|n| is_wood(world.block(n)))).collect();
        for b in &ring {
            near.insert(key(*b), 1);
        }
        for step in 2..=REACH {
            let mut next = Vec::new();
            for b in ring {
                for n in round(world, b) {
                    if is_leaves(world.block(n)) && !near.contains_key(&key(n)) {
                        near.insert(key(n), step);
                        next.push(n);
                    }
                }
            }
            ring = next;
        }
        let wait = (WAIT_S * TICK_HZ) as u64;
        for b in all.into_iter().filter(|b| !near.contains_key(&key(*b))) {
            let due = self.tick + 1 + cell_hash(b, self.tick) % wait.max(1);
            if self.decaying.insert(key(b)) {
                self.decay.insert((due, key(b)));
            }
        }
    }

    /// The leaves whose wait is over fall, `A_TICK` at most, each looked at again: one wood holds again (a log
    /// put back) stays.
    pub(super) fn drop_leaves(&mut self, changed: &mut Vec<(Block, u16)>) {
        let mut fell = 0;
        while fell < A_TICK {
            let Some(&(due, k)) = self.decay.first() else { break };
            if due > self.tick {
                break;
            }
            self.decay.pop_first();
            self.decaying.remove(&k);
            let b = unkey(k);
            let m = self.world.block(b);
            if !is_leaves(m) || self.held(b) {
                continue;
            }
            self.world.set_block(b, AIR);
            changed.push((b, AIR));
            self.events.push(Event::Edit { at: b, was: m, now: AIR, by: None });
            fell += 1;
        }
    }

    /// Whether wood lies within `REACH` steps of leaf b through leaves.
    fn held(&self, b: Block) -> bool {
        let w = &self.world;
        let mut seen = BTreeSet::from([key(b)]);
        let mut ring = vec![b];
        for _ in 0..REACH {
            let mut next = Vec::new();
            for c in ring {
                for n in round(w, c) {
                    let m = w.block(n);
                    if is_wood(m) {
                        return true;
                    }
                    if is_leaves(m) && seen.insert(key(n)) {
                        next.push(n);
                    }
                }
            }
            ring = next;
        }
        false
    }
}
