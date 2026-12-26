//! What works and what happens in the sea under Europa's ice: the turbine by a hot vent (`engine::grotto::vent_by`), the rooms an air unit pumps
//! dry, the holes an icequake closes (`engine::quakes`), and the way up a diving craft melts.
use super::*;
use engine::notice::{Notice, Tone};
use engine::{depths, grotto, rover};
use engine::same::Same;

/// How near a vent its turbine stands, blocks, and how long a look for it holds, s.
pub(super) const REACH: i32 = 2;
const LOOK_S: u64 = 10;
/// The blocks of water an air unit's pump takes out of its rooms in a second (taste default: a room of 5 by 5 by 3 in some 20 s).
const PUMPS: i64 = 4;
/// How hard the ice shakes when holes in it begin to close, 0 to 1, and the share of their open blocks that do each second.
const CLOSES: f64 = 0.15;
const FILLS: f64 = 0.12;
/// A block built within this many of a hole's holds it open, and none closes this near a player or a craft, m.
const HOLDS: i32 = 2;
const SPARES: f64 = 3.0;
/// How long a craft leans on the ice over it before that melts, s (taste default).
const MELTS_S: u8 = 2;

pub(super) fn is_turbine(m: u16) -> bool {
    static TURBINE: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("vent turbine"));
    m == *TURBINE
}

/// The ices Europa's shell is made of.
fn is_shell(m: u16) -> bool {
    static ICE: std::sync::LazyLock<[u16; 3]> = std::sync::LazyLock::new(|| ["hard ice", "brown ice", "ice"].map(|n| BLOCKS.id(n)));
    ICE.contains(&m)
}

impl Server {
    /// The share of its watts the vent turbine at `b` makes: the vent's by it, shared with the others there; looked at anew every `LOOK_S` s.
    pub(super) fn vent_share(&mut self, b: Block) -> f64 {
        let k = key(b);
        if let Some(&(share, until)) = self.elec.masts.get(&k) {
            if self.tick < until {
                return share;
            }
        }
        let share = grotto::vent_by(&self.world, b, REACH).map_or(0.0, |vent| {
            let near = |c: &Block| c.body == b.body && c.face == b.face && (c.pos - vent.pos).abs().max_element() <= REACH + 1;
            let n = self.elec.machines.iter().filter(|m| is_turbine(*m.1)).map(|m| unkey(*m.0)).filter(|c| near(c) && grotto::vent_by(&self.world, *c, REACH) == Some(vent)).count();
            1.0 / n.max(1) as f64
        });
        self.elec.masts.insert(k, (share, self.tick + LOOK_S * TICK_HZ as u64));
        share
    }

    /// The rooms kept under a sea are pumped dry, from the top down, a second's work for each of their units.
    pub(super) fn dry_rooms(&mut self) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        for (unit, cells) in &self.rooms {
            if self.world.bodies[unkey(*unit).body as usize].sea_under().is_none() {
                continue;
            }
            let ground = self.world.ground();
            let mut wet: Vec<Block> = cells.iter().copied().filter(|c| self.world.water.kind_in(&ground, World::col(*c), c.pos.z) == Some(engine::fluids::WATER)).collect();
            drop(ground);
            wet.sort_unstable_by_key(|c| (-c.pos.z, c.pos.x, c.pos.y));
            let World { bodies, edits, water, time, .. } = &mut self.world;
            let g = engine::world::Solid::at(bodies, edits, *time);
            let mut left = PUMPS * engine::liquid::U;
            for c in wet {
                if left <= 0 {
                    break;
                }
                let took = water.scoop(&g, World::col(c), c.pos.z, engine::liquid::U.min(left));
                left -= took;
                self.removed += took;
            }
        }
    }

    /// Where the ice shakes hard, what was dug through it to the sea closes, unless something built stands by it.
    pub(super) fn close_holes(&mut self, changed: &mut Vec<(Block, u16)>) {
        for bi in 0..self.world.bodies.len() {
            let Some(level) = self.world.bodies[bi].sea_under().filter(|_| self.world.loaded(bi)) else { continue };
            let Some((row, q)) = self.world.quake_now(bi) else { continue };
            if q.strength < CLOSES || !(0.0..row.lasts_s * 3.0).contains(&(self.world.time - q.start)) {
                continue;
            }
            let w = &self.world;
            let near = |p: DVec3, far: f64| self.clients.iter().map(|c| c.phys.pos).chain(self.rovers.list.iter().map(|r| r.at.pos)).any(|o| o.distance_squared(p) < far * far);
            // (whatever was set there, a ladder or a cable too)
            let built = |b: Block| w.edit(b).is_some_and(|m| m != AIR && m != w.generated_block(b));
            let body = &w.bodies[bi];
            // (a chunk at a time, one in `TICK_HZ` a tick, and only those that shake)
            let shaken = |k: &engine::world::Key| {
                let mid = k.pos * engine::world::CS + engine::world::CS / 2;
                let far = body.dir(k.face as usize, mid.x as f64, mid.y as f64).dot(q.dir).clamp(-1.0, 1.0).acos_same() * body.radius;
                (k.pos.x as i64 * 7 + k.pos.y as i64 * 3 + k.pos.z as i64 + self.tick as i64).rem_euclid(TICK_HZ as i64) == 0 && row.felt(&q, far, w.time) >= CLOSES
            };
            let mut fills = Vec::new();
            for (k, cells) in w.edits.iter().filter(|(k, _)| k.body as usize == bi && shaken(k)) {
                for (&pos, _) in cells.iter().filter(|(_, m)| **m == AIR) {
                    let b = Block { body: k.body, face: k.face, pos };
                    // (the roll first: the rock is the dear part)
                    let roll = engine::world::unit(engine::world::mix(self.tick ^ (pos.x as u64) << 40 ^ (pos.y as u64) << 20 ^ pos.z as u64 ^ (k.face as u64) << 60)) as f64;
                    if roll >= FILLS || w.bodies[bi].layer_r(pos.z as f64) < level - 1.0 {
                        continue;
                    }
                    let ice = w.generated_block(b);
                    let mid = w.block_centre(b);
                    if !is_shell(ice) || near(mid, SPARES) || w.rooms.contains(&b) {
                        continue;
                    }
                    // (it grows in from the walls)
                    let on = |x: i32, y: i32, z: i32| Block { pos: pos + glam::IVec3::new(x, y, z), ..b };
                    if ![(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(x, y)| is_shell(w.block(on(x, y, 0)))) {
                        continue;
                    }
                    let held = (-HOLDS..=HOLDS).any(|x| (-HOLDS..=HOLDS).any(|y| (-1..=1).any(|z| built(on(x, y, z)))));
                    if !held {
                        fills.push((b, ice, mid));
                    }
                }
            }
            if fills.is_empty() {
                continue;
            }
            // (the order of a map is none of the world's)
            fills.sort_unstable_by_key(|f| (f.0.face, f.0.pos.x, f.0.pos.y, f.0.pos.z));
            if self.sealed != q.start && fills.iter().any(|f| near(f.2, 150.0)) {
                self.sealed = q.start;
                for c in self.clients.iter().filter(|c| fills.iter().any(|f| f.2.distance(c.phys.pos) < 150.0)) {
                    c.tell(Notice::new(Tone::Care, "ice", "A hole in the ice froze shut", "Line it with any blocks and it stays open"));
                }
            }
            for (b, ice, _) in fills {
                self.world.set_block(b, ice);
                changed.push((b, ice));
            }
        }
    }

    /// Whether a craft may melt `b`: ice where the shell's own was (or the lid that froze over its shaft), not one set elsewhere, nor the wall of a room.
    fn thaws(&self, b: Block) -> bool {
        let m = self.world.block(b);
        is_shell(m) && self.world.edit(b).is_none_or(|_| is_shell(self.world.generated_block(b))) && !engine::pipes::FACES.iter().any(|d| self.world.rooms.contains(&Block { pos: b.pos + *d, ..b }))
    }

    /// A diving craft steered up against the ice over it melts its way up, three by three and no narrower than it is, a block at a time; as far as the sea goes.
    pub(super) fn melt_up(&mut self, changed: &mut Vec<(Block, u16)>) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        for k in 0..self.rovers.list.len() {
            let r = &self.rovers.list[k];
            let dives = r.row().hold.is_some() && r.aboard.is_none() && r.seats[0].is_some() && r.rises && r.battery > 0.0;
            let up = phys::up(&self.world, r.at.pos);
            let over = self.world.block_at(r.at.pos + up * (rover::KINDS[r.kind as usize].hull[1] + 0.35));
            let level = self.world.bodies[over.body as usize].sea_under();
            let under = level.is_some_and(|l| self.world.bodies[over.body as usize].layer_r(over.pos.z as f64) < l);
            // (as wide as it is: near a cube's corner a column is some 0.65 m across)
            let side = ((depths::WIDE + 0.15) / self.world.bodies[over.body as usize].col_m(over.face as usize, over.pos.x as f64, over.pos.y as f64) - 0.5).ceil() as i32;
            let ice: Vec<Block> = if dives && under && depths::at(&self.world, r.at.pos + up).is_some() {
                (-side..=side).flat_map(|x| (-side..=side).map(move |y| Block { pos: over.pos + glam::IVec3::new(x, y, 0), ..over })).filter(|b| self.exists(*b) && self.thaws(*b)).collect()
            } else {
                Vec::new()
            };
            let r = &mut self.rovers.list[k];
            r.leans = if ice.is_empty() { 0 } else { r.leans + 1 };
            if r.leans > MELTS_S {
                r.leans = 0;
                for b in ice {
                    self.world.set_block(b, AIR);
                    changed.push((b, AIR));
                }
            }
        }
    }
}

