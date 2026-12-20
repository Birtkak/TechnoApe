//! Leaf decay (the developer, 2026-12-09: "leaf decay like mc"): leaves with no wood within `REACH` steps through
//! leaves fall a few seconds after a change beside them, as Minecraft's do.
use super::*;
use engine::biomes::ROWS;

/// Steps through leaves (to the 26 cells round) a leaf may lie from wood and live.
pub(super) const REACH: u32 = engine::biomes::LEAF_REACH;
/// Seconds a leaf cut off waits before it falls, at most (each its own share, by its cell).
pub(super) const WAIT_S: f64 = 6.0;
/// The most leaves one change looks through: a crown larger is left as it is (shortcut: none of it falls; a
/// larger reach when such crowns are met).
const MOST: usize = 4096;
/// A decaying leaf drops its tree's sapling one time in this many (Minecraft's 1 in 20).
const SAPLING_ONE_IN: u64 = 20;
/// The mean seconds a sapling on dirt or grass takes to grow into its tree (a taste default: about a day and a third).
pub(super) const SAPLING_S: f64 = 2400.0;
/// How far `/grow` alone reaches for saplings, m.
pub(super) const GROW_M: f64 = 32.0;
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
        // only a cell gone (dug, burnt, fallen) can cut leaves off: water and snow changing are no reason to look; a
        // trunk burnt out is its ash, not air
        let burnt = |m: u16| ROWS.plants.iter().any(|p| p.trunk != AIR && BLOCKS.get(p.trunk).and_then(|d| d.ash) == Some(m));
        for &(b, m) in changed {
            if m != AIR && !burnt(m) {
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
            // now and then its tree's sapling, by the cell (the same on every run)
            if let Some(p) = ROWS.plants.iter().find(|p| p.leaves == m) {
                if cell_hash(b, 0x5a91).is_multiple_of(SAPLING_ONE_IN) {
                    let id = BLOCKS.id(&format!("{} sapling", p.name));
                    *self.item_made.entry(id).or_default() += 1;
                    self.lay(b, items::stacks(id, 1).collect(), (0, 0));
                }
            }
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

/// The tree a sapling block grows into: the plant named as it, less " sapling".
pub(super) fn sapling_of(m: u16) -> Option<&'static engine::biomes::Plant> {
    let name = BLOCKS.get(m)?.name.strip_suffix(" sapling")?;
    ROWS.plants.iter().find(|p| p.name == name)
}

impl Server {
    /// Each sapling, `passed` looks of `farm::EVERY_S` on: on dirt, grass or farmland it grows into its tree, a share
    /// of `EVERY_S / SAPLING_S` a look, its height and shape by the cell; the tree's blocks go only where air is.
    /// shortcut: none of it reaches over a face's edge (a crown there is cut flat), until saplings by edges matter;
    /// only air is filled (a shrub or tall grass in the way cuts the tree there); a pile lying where a block grows is
    /// left inside it.
    pub(super) fn grow_saplings(&mut self, passed: u64, changed: &mut Vec<(Block, u16)>) {
        let now = self.tick0.wrapping_add(self.tick);
        let seed = self.seed as u64;
        let share = (engine::farm::EVERY_S * passed as f64 / SAPLING_S).min(1.0);
        for k in self.saplings.clone() {
            let b = unkey(k);
            let m = self.world.block(b);
            let Some(p) = sapling_of(m) else {
                self.saplings.remove(&k);
                continue;
            };
            let under = self.world.block(Block { pos: b.pos - glam::IVec3::Z, ..b });
            if !(engine::farm::tillable(under) || under == BLOCKS.id(engine::farm::FARMLAND)) || engine::farm::roll(seed, b, now) >= share {
                continue;
            }
            self.saplings.remove(&k);
            self.grow_tree(b, p, changed);
        }
    }

    /// Tree `p` grown at once from cell `b` (its trunk's foot, the cell over the ground): its height and shape by the
    /// cell, its blocks only where air is, a player's feet and head kept clear.
    pub(super) fn grow_tree(&mut self, b: Block, p: &engine::biomes::Plant, changed: &mut Vec<(Block, u16)>) {
        let v = engine::farm::hash(self.seed as u64, b, 0) as u32;
        let h = p.height[0] + (v % (p.height[1] - p.height[0] + 1) as u32) as i32;
        let r = engine::biomes::REACH + 1;
        // (a player's feet and head are kept clear: the tree is cut there)
        let players: Vec<Block> = self.clients.iter().flat_map(|c| {
            let f = self.world.block_at(c.phys.pos);
            [f, Block { pos: f.pos + glam::IVec3::Z, ..f }]
        }).collect();
        for dz in 0..=engine::biomes::TALLEST + 1 {
            for (dx, dy) in (-r..=r).flat_map(|x| (-r..=r).map(move |y| (x, y))) {
                let c = Block { pos: b.pos + glam::IVec3::new(dx, dy, dz), ..b };
                if !Shape::one(c).fits(&self.world) || players.contains(&c) {
                    continue;
                }
                let Some((t, _)) = p.block(h, v, dx, dy, dz) else { continue };
                let was = self.world.block(c);
                if was == AIR || c == b {
                    self.world.set_block(c, t);
                    changed.push((c, t));
                    self.events.push(Event::Edit { at: c, was, now: t, by: None });
                }
            }
        }
    }

    /// `/grow` (the developer, 2026-12-09): with a tree's name, that tree grown on the ground five blocks ahead of
    /// player `i`; alone, every sapling within `GROW_M` of them grown now. The answer.
    pub(super) fn grow_command(&mut self, i: usize, name: &str, changed: &mut Vec<(Block, u16)>) -> String {
        let trees = || ROWS.plants.iter().filter(|p| BLOCKS.get(p.leaves).is_some_and(|d| d.name.ends_with(" leaves"))).map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
        let feet = self.clients[i].phys.pos;
        if name.is_empty() {
            let near: Vec<PileKey> = self.saplings.iter().copied().filter(|k| self.world.block_centre(unkey(*k)).distance(feet) <= GROW_M).collect();
            for k in &near {
                let b = unkey(*k);
                if let Some(p) = sapling_of(self.world.block(b)) {
                    self.saplings.remove(k);
                    self.grow_tree(b, p, changed);
                }
            }
            return format!("grew {} sapling{} within {GROW_M} m", near.len(), if near.len() == 1 { "" } else { "s" });
        }
        let Some(p) = ROWS.plants.iter().find(|p| p.name.eq_ignore_ascii_case(name) && BLOCKS.get(p.leaves).is_some_and(|d| d.name.ends_with(" leaves"))) else {
            return format!("no tree '{name}'
usage: /grow [tree]   alone: the saplings near you
trees: {}", trees());
        };
        if self.world.frame_at(feet) == engine::world::INERTIAL {
            return "there is no body under you out here: /grow works on the ground".into();
        }
        // the first air over the ground five ahead, as /structure finds it
        let world = &self.world;
        let mut foot = world.block_at(feet + self.clients[i].phys.fwd * 5.0);
        let solid = |b: Block| Shape::one(b).fits(world) && BLOCKS.solid(world.block(b));
        let found = (0..24).any(|_| {
            let below = Block { pos: foot.pos - glam::IVec3::Z, ..foot };
            if solid(foot) {
                foot.pos.z += 1;
            } else if !solid(below) && Shape::one(below).fits(world) {
                foot.pos.z -= 1;
            } else {
                return true;
            }
            false
        });
        if !found {
            return "no ground within 24 blocks of the point five ahead of you".into();
        }
        self.grow_tree(foot, p, changed);
        format!("grew a {} five blocks ahead", p.name)
    }
}
