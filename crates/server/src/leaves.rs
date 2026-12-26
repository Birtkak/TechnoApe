//! Leaf decay (the developer, 2026-12-09: "leaf decay like mc"): leaves with no wood within `REACH` steps through
//! leaves fall a few seconds after a change beside them, as Minecraft's do.
use super::*;
use engine::biomes::ROWS;

/// Steps through leaves (to the 26 cells round) a leaf may lie from wood and live.
pub(super) const REACH: u32 = engine::biomes::LEAF_REACH;
/// Seconds a leaf cut off waits before it falls, at most (each its own share, by its cell).
pub(super) const WAIT_S: f64 = 6.0;
/// A decaying leaf drops its tree's sapling one time in this many (Minecraft's 1 in 20).
const SAPLING_ONE_IN: u64 = 20;
/// The mean seconds a sapling on dirt or grass takes to grow into its tree (a taste default: about a day and a third).
pub(super) const SAPLING_S: f64 = 2400.0;
/// The mean seconds fruit picked off a tree takes to grow back (a taste default: two days).
pub(super) const FRUIT_S: f64 = 2.0 * engine::sky::DAY;
/// The mean seconds a berry bush or mushroom picked (`clutter::Row::soon`) takes to be back (a taste default: as fruit).
pub(super) const FORAGE_S: f64 = FRUIT_S;
/// The most picked places asked for what grows there in one look: each may build a height tile.
const FORAGE_ASKED: usize = 8;
/// Fruit waits out air colder than this, C.
const FRUIT_AIR: f64 = 5.0;
/// How far `/grow` alone reaches for saplings, m.
pub(super) const GROW_M: f64 = 32.0;
/// Leaves that fall a tick, at most; the rest wait their turn.
const A_TICK: usize = 64;

/// The 26 cells round b on its face, edges and corners too; none across a face's edge or under layer 0.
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

/// What a cell is to leaf decay.
#[derive(Clone, Copy, PartialEq)]
enum Is {
    Leaves,
    Wood,
    Other,
}

impl Is {
    fn of(m: u16) -> Is {
        if m == AIR { Is::Other } else if is_leaves(m) { Is::Leaves } else if is_wood(m) { Is::Wood } else { Is::Other }
    }
}

/// The leaves round some cells, each cell asked once: in a thick forest every crown touches the next.
struct Near<'a> {
    world: &'a World,
    known: HashMap<PileKey, Is>,
    seen: HashSet<PileKey>,
}

impl<'a> Near<'a> {
    fn new(world: &'a World) -> Self {
        Near { world, known: HashMap::new(), seen: HashSet::new() }
    }

    fn is(&mut self, b: Block) -> Is {
        *self.known.entry(key(b)).or_insert_with(|| Is::of(self.world.block(b)))
    }

    /// The leaves beside `ring` not seen yet.
    fn ring(&mut self, ring: &[Block]) -> Vec<Block> {
        let mut next = Vec::new();
        for n in ring.iter().flat_map(|b| round(self.world, *b)) {
            if self.is(n) == Is::Leaves && self.seen.insert(key(n)) {
                next.push(n);
            }
        }
        next
    }

    /// Those of the leaves `may` with no wood within `REACH` steps through leaves; `rim`: the outermost of them, or all.
    fn unheld(&mut self, may: Vec<Block>, mut rim: Vec<Block>) -> Vec<Block> {
        let mut all = may.clone();
        for _ in 1..REACH {
            rim = self.ring(&rim);
            all.extend(rim.iter().copied());
        }
        // back from the wood, through what was seen
        let mut ring: Vec<Block> = all.into_iter().filter(|b| round(self.world, *b).any(|n| self.is(n) == Is::Wood)).collect();
        let mut held: HashSet<PileKey> = ring.iter().map(|b| key(*b)).collect();
        for _ in 1..REACH {
            ring = ring.iter().flat_map(|b| round(self.world, *b)).filter(|n| self.seen.contains(&key(*n)) && held.insert(key(*n))).collect();
        }
        may.into_iter().filter(|b| !held.contains(&key(*b))).collect()
    }
}

impl Server {
    /// Leaves no wood holds any more (none within `REACH` steps through leaves) once a cell near them is gone wait to fall, each
    /// its `WAIT_S` share. Looked at: the leaves within `REACH` steps of a change, as only those can have hung on it, and those the
    /// steps to their wood may lead through; in a thick forest every crown touches the next. shortcut: a leaf that hung on no wood
    /// before, past `REACH` of the change, stays; the wait is not saved (a load hangs them); placed leaves fall too; wood across
    /// a face's edge doesn't count (`round`).
    pub(super) fn note_leaves(&mut self, changed: &[(Block, u16)]) {
        // Only a gone cell (dug, burnt, fallen) cuts leaves off; water and snow don't count; a burnt trunk is ash.
        let burnt = |m: u16| ROWS.plants.iter().any(|p| p.trunk != AIR && BLOCKS.get(p.trunk).and_then(|d| d.ash) == Some(m));
        let gone: Vec<Block> = changed.iter().filter(|&&(_, m)| m == AIR || burnt(m)).map(|c| c.0).collect();
        // out from the changes, a ring a step
        let mut near = Near::new(&self.world);
        let (mut may, mut ring) = (Vec::new(), gone);
        for _ in 0..REACH {
            ring = near.ring(&ring);
            may.extend(ring.iter().copied());
        }
        let wait = (WAIT_S * TICK_HZ) as u64;
        for b in near.unheld(may, ring) {
            let due = self.tick + 1 + cell_hash(b, self.tick) % wait.max(1);
            if self.decaying.insert(key(b)) {
                self.decay.insert((due, key(b)));
            }
        }
    }

    /// Leaves past their wait fall, `A_TICK` at most, each rechecked; one with wood again (a log put back) stays.
    pub(super) fn drop_leaves(&mut self, changed: &mut Vec<(Block, u16)>) {
        let mut due = Vec::new();
        while due.len() < A_TICK && self.decay.first().is_some_and(|d| d.0 <= self.tick) {
            let (_, k) = self.decay.pop_first().unwrap();
            self.decaying.remove(&k);
            due.push(unkey(k));
        }
        due.retain(|b| is_leaves(self.world.block(*b)));
        if due.is_empty() {
            return;
        }
        let mut near = Near::new(&self.world);
        near.seen.extend(due.iter().map(|b| key(*b)));
        for b in near.unheld(due.clone(), due) {
            let m = self.world.block(b);
            self.world.set_block(b, AIR);
            changed.push((b, AIR));
            // now and then its tree's sapling, by the cell (the same on every run)
            if let Some(p) = ROWS.plants.iter().find(|p| p.leaves == m || p.fruit.is_some_and(|f| f.ripe == m || f.unripe == m)) {
                if cell_hash(b, 0x5a91).is_multiple_of(SAPLING_ONE_IN) {
                    let id = BLOCKS.id(&format!("{} sapling", p.name));
                    *self.item_made.entry(id).or_default() += 1;
                    self.lay(b, items::stacks(id, 1).collect(), (0, 0));
                }
            }
            // (ripe leaves drop their fruit: a felled fruit tree's is not lost)
            if let Some((item, n)) = ROWS.fruit_of(m).filter(|f| f.ripe == m).and_then(|_| edit::yields(m)) {
                *self.item_made.entry(item).or_default() += n as i64;
                self.lay(b, items::stacks(item, n as u32).collect(), (0, 0));
            }
            self.events.push(Event::Edit { at: b, was: m, now: AIR, by: None });
        }
    }
}

/// The tree a sapling block grows into: the plant named as it, less " sapling".
pub(crate) fn sapling_of(m: u16) -> Option<&'static engine::biomes::Plant> {
    let name = BLOCKS.get(m)?.name.strip_suffix(" sapling")?;
    ROWS.plants.iter().find(|p| p.name == name)
}

impl Server {
    /// Client i picks the fruit off the ripe leaves `at` (the place button): into the pack, what has no room at the feet; the
    /// leaves stay, unripe until it is back (`ripen`).
    pub(super) fn pick_fruit(&mut self, i: usize, at: Block, changed: &mut Vec<(Block, u16)>) {
        let m = self.world.block(at);
        let c = &self.clients[i];
        let near = self.world.block_centre(at).distance(c.phys.pos) <= items::BENCH_REACH;
        let (Some(f), Some((item, n))) = (ROWS.fruit_of(m).filter(|f| f.ripe == m), edit::yields(m)) else { return };
        if !near || c.vitals.dead.is_some() || c.spectator {
            return;
        }
        let (feet, id) = (c.phys.pos, c.player.id);
        let c = &mut self.clients[i];
        let over = items::give(&mut c.slots, Stack::new(item, n));
        (c.inv_dirty, c.swing) = (true, c.swing.wrapping_add(1));
        *self.item_made.entry(item).or_default() += n as i64;
        if over > 0 {
            let b = self.world.block_at(feet + phys::up(&self.world, feet) * 0.3);
            self.lay(b, vec![Stack::new(item, over)], (0, 0));
        }
        self.world.set_block(at, f.unripe);
        changed.push((at, f.unripe));
        self.events.push(Event::Edit { at, was: m, now: f.unripe, by: Some(id) });
    }

    /// Each picked leaf block, `passed` looks of `farm::EVERY_S` on: its fruit is back by a share of `EVERY_S / FRUIT_S` a
    /// look, in air over `FRUIT_AIR`.
    pub(super) fn ripen(&mut self, passed: u64, changed: &mut Vec<(Block, u16)>) {
        let now = self.tick0.wrapping_add(self.tick);
        let share = (engine::farm::EVERY_S * passed as f64 / FRUIT_S).min(1.0);
        for k in self.unripe.clone() {
            let b = unkey(k);
            let m = self.world.block(b);
            let Some(f) = ROWS.fruit_of(m).filter(|f| f.unripe == m) else {
                self.unripe.remove(&k);
                continue;
            };
            // (the roll first: the air is the dear question)
            if engine::farm::roll(self.seed as u64, b, now) >= share || self.world.block_temp(b, None) < FRUIT_AIR {
                continue;
            }
            self.unripe.remove(&k);
            self.world.set_block(b, f.ripe);
            changed.push((b, f.ripe));
            self.events.push(Event::Edit { at: b, was: m, now: f.ripe, by: None });
        }
    }

    /// Each place something was picked up, `passed` looks of `farm::EVERY_S` on: a bush or mushroom (`clutter::Row::soon`) is
    /// back by a share of `EVERY_S / FORAGE_S` a look, in its season only; the rest wait for the year.
    pub(super) fn regrow(&mut self, passed: u64) {
        let now = self.tick0.wrapping_add(self.tick);
        let share = (engine::farm::EVERY_S * passed as f64 / FORAGE_S).min(1.0);
        // (the roll first: what grows there is the dear question; under a warp the lowest rolls are asked, any place's turn alike)
        let mut asked: Vec<(f64, Block)> = self.taken.keys().map(|k| unkey(*k)).map(|b| (engine::farm::roll(self.seed as u64, b, now), b)).filter(|a| a.0 < share).collect();
        asked.sort_by(|a, b| a.0.total_cmp(&b.0));
        asked.truncate(FORAGE_ASKED);
        for (_, b) in asked {
            if engine::clutter::pickup_at(&self.world, b, self.world.time).is_some_and(|t| engine::clutter::CLUTTER[t.row].soon) {
                self.taken.remove(&key(b));
                self.taken_changed.push((b, engine::clutter::BACK));
            }
        }
    }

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

    /// Tree `p` grown now at foot `b`, shaped by that cell; blocks only in air, the player's feet and head clear.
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

    /// `/grow` (2026-12-09): named tree grown five ahead of player `i`; alone, saplings within `GROW_M` grow.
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
