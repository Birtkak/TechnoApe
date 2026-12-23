//! Server: `/start <name>` ([draft], `engine::starts`, `data/starts.toml`): the player set at the beginning of an age for a playtest, in a camp
//! on level ground near by. Nothing anyone built is touched, and what the player had lies in the camp's chests.
use super::*;
use engine::starts::{Camp, Start, STARTS};
use glam::IVec3;

/// How far off the camp may stand, columns, and the step its places are tried at.
const FAR: i32 = 160;
const STEP: i32 = 8;
/// Ground no more uneven than this under the camp is level enough to look no further, blocks.
const LEVEL: i32 = 3;
/// The air kept free over the floor, and how high a tree or a hill in the way is cut, blocks.
const HEAD: i32 = 10;
const CUT: i32 = 40;
/// How deep a dip under the floor is filled, blocks.
const FILL: i32 = 8;
/// Seconds after the start its probe lands.
const PROBE_S: f64 = 20.0;
/// How near a build the camp may stand, cells: its cable joins none beside it.
const APART: i32 = 2;
/// The changed cells about a camp's places, by column tile of 8 x 8.
type Built = HashMap<(i32, i32), Vec<IVec3>>;

impl Server {
    /// The camp's corner cell (its floor's top) near `near`: the most level ground that is dry, that nobody has changed and where nobody
    /// else stands; None where all is sea, cliffs or built on.
    fn camp_site(&self, near: Block, size: [i32; 2], me: usize) -> Option<Block> {
        let w = &self.world;
        let b = &w.bodies[near.body as usize];
        let mut tops: HashMap<(i32, i32), Option<i32>> = HashMap::new();
        // (a column's highest ground cell; None under water)
        let mut top = |i: i32, j: i32| {
            *tops.entry((i, j)).or_insert_with(|| {
                // (nobody camps on the monolith)
                if b.by_monolith(near.face, i, j, 6) {
                    return None;
                }
                let d = b.dir(near.face as usize, i as f64 + 0.5, j as f64 + 0.5);
                let z = w.block_at(b.centre + d * (b.height(d) - 0.01)).pos.z;
                (b.water_at(near.face, i, j).is_none_or(|v| v.0 <= z as f64)).then_some(z)
            })
        };
        let samples: Vec<(i32, i32)> = (0..=size[0] / 4).flat_map(|x| (0..=size[1] / 4).map(move |y| (x * 4, y * 4))).collect();
        // (snapped, so the places share their samples)
        let (i0, j0) = (near.pos.x.div_euclid(4) * 4 - size[0] / 8 * 4, near.pos.y.div_euclid(4) * 4 - size[1] / 8 * 4);
        let mut offs: Vec<(i32, i32)> = (-FAR / STEP..=FAR / STEP).flat_map(|x| (-FAR / STEP..=FAR / STEP).map(move |y| (x * STEP, y * STEP))).collect();
        offs.sort_by_key(|(x, y)| x * x + y * y);
        let reach = IVec3::new(FAR + size[0] + 16, FAR + size[1] + 16, 1 << 20);
        let mut built = Built::new();
        for (k, m) in w.edits.iter().filter(|(k, _)| k.body == near.body && k.face == near.face) {
            if ((k.pos * engine::world::CS - near.pos).abs() - reach).max_element() <= engine::world::CS {
                for p in m.keys() {
                    built.entry((p.x.div_euclid(8), p.y.div_euclid(8))).or_default().push(*p);
                }
            }
        }
        let mut best: Vec<(i32, Block)> = Vec::new();
        for (dx, dy) in offs {
            let (i, j) = (i0 + dx, j0 + dy);
            if i < 0 || j < 0 || i + size[0] >= b.n || j + size[1] >= b.n {
                continue;
            }
            let Some(mut z) = samples.iter().map(|(x, y)| top(i + x, j + y)).collect::<Option<Vec<i32>>>() else { continue };
            z.sort_unstable();
            let rough = z[z.len() - 1] - z[0];
            let at = Block { pos: IVec3::new(i, j, z[z.len() / 2] + 1), ..near };
            if rough > LEVEL {
                best.push((rough, at));
            } else if self.camp_free(at, size, me, &built) {
                return Some(at);
            }
        }
        best.sort_by_key(|b| b.0);
        best.into_iter().take_while(|b| b.0 <= FILL).map(|b| b.1).find(|b| self.camp_free(*b, size, me, &built))
    }

    /// Whether nobody has changed a block that `pitch` would, or one right beside it, with the camp's corner `at`, and no other player is there.
    fn camp_free(&self, at: Block, size: [i32; 2], me: usize, built: &Built) -> bool {
        let inside = |p: Block| p.body == at.body && p.face == at.face && (-1..=size[0]).contains(&(p.pos.x - at.pos.x)) && (-1..=size[1]).contains(&(p.pos.y - at.pos.y));
        self.clients.iter().enumerate().all(|(k, c)| k == me || c.spectator || !inside(self.world.block_at(c.phys.pos)))
            && {
                let (lo, hi) = (at.pos + IVec3::new(-APART, -APART, 1 - FILL), at.pos + IVec3::new(size[0] + APART, size[1] + APART, CUT));
                let mut tiles = (lo.x.div_euclid(8)..=hi.x.div_euclid(8)).flat_map(|x| (lo.y.div_euclid(8)..=hi.y.div_euclid(8)).map(move |y| (x, y)));
                tiles.all(|t| built.get(&t).is_none_or(|v| !v.iter().any(|p| p.cmpge(lo).all() && p.cmplt(hi).all())))
            }
    }

    /// The camp set in the world with its corner `at`: the ground cut level and filled, its floor and its blocks, and what lies in them.
    fn pitch(&mut self, at: Block, camp: &Camp, changed: &mut Vec<(Block, u16)>) {
        let cell = |d: IVec3| Block { pos: at.pos + d, ..at };
        let mut put: BTreeMap<(i32, i32, i32), u16> = BTreeMap::new();
        let dirt = BLOCKS.id("dirt");
        for x in 0..camp.size[0] {
            for y in 0..camp.size[1] {
                for z in 0..CUT {
                    if self.world.block(cell(IVec3::new(x, y, z))) != AIR {
                        put.insert((x, y, z), AIR);
                    }
                }
                put.insert((x, y, -1), camp.floor);
                for z in (1 - FILL..-1).rev() {
                    if BLOCKS.solid(self.world.block(cell(IVec3::new(x, y, z)))) {
                        break;
                    }
                    put.insert((x, y, z), dirt);
                }
            }
        }
        put.extend(camp.cells.iter().map(|(d, m)| ((d.x, d.y, d.z), *m)));
        for ((x, y, z), m) in put {
            let b = cell(IVec3::new(x, y, z));
            self.world.set_block(b, m);
            changed.push((b, m));
        }
        // (its boiler formed now, a bucket of water in each of its inlets, as if poured)
        self.boilers(changed);
        self.note_pipes(changed);
        self.pipe_net();
        let inlet = BLOCKS.id("boiler inlet");
        for (d, _) in &camp.cells {
            if self.world.block(cell(*d)) == inlet && self.pipes.net.add(cell(*d), U) {
                self.made += U;
            }
        }
        for (d, slots) in &camp.chests {
            self.chests.insert(key(cell(*d)), slots.clone());
        }
        for (d, slots) in &camp.loads {
            self.furnaces.entry(key(cell(*d))).or_default().slots = slots.clone();
        }
        for (d, text) in &camp.signs {
            let slots = engine::signs::slots(BLOCKS.id("wooden sign"), &engine::signs::lines(text));
            self.chests.insert(key(cell(*d)), slots.into_iter().chain(std::iter::repeat(None)).take(items::CHEST_SLOTS).collect());
            self.piles_changed.push(cell(*d));
        }
    }

    /// `/start <name>` of client `i`: its answer.
    pub(super) fn start_at(&mut self, i: usize, name: &str, changed: &mut Vec<(Block, u16)>) -> String {
        let Some(s): Option<&Start> = engine::starts::named(name) else {
            let rows: Vec<String> = STARTS.iter().map(|s| format!("  /start {:<9} {}", s.name, s.title)).collect();
            return format!("a playtest from an age on, in a camp near you with its gear and machines:\n{}", rows.join("\n"));
        };
        if self.clients[i].vitals.dead.is_some() {
            return "you are dead: respawn first".into();
        }
        // on Terra: from anywhere else, by the spawn
        let here = self.clients[i].phys.pos;
        let terra = &self.world.bodies[0];
        let up = here - terra.centre;
        let on = self.world.frame_at(here) == 0 && up.length() - terra.radius - terra.height(up.normalize_or(DVec3::Y)) < 200.0;
        let near = self.world.block_at(if on { here } else { self.spawn() });
        let had: Vec<Stack> = self.clients[i].slots.iter().flatten().copied().collect();
        let camp = s.camp(&had);
        let at = if camp.size[0] > 0 {
            let Some(at) = self.camp_site(near, camp.size, i) else {
                return format!("no level, dry and unbuilt ground of {} by {} blocks within {FAR} m: go to open land and try again", camp.size[0], camp.size[1]);
            };
            self.pitch(at, &camp, changed);
            Some(at)
        } else {
            None
        };
        for st in s.slots.iter().flatten().chain(camp.loads.iter().flat_map(|l| l.1.iter().flatten())).chain(s.chests.iter().flat_map(|c| &c.1)).chain(&s.loader).chain(&camp.air) {
            *self.item_made.entry(st.item).or_default() += st.n as i64;
            if let Some((engine::fluids::WATER, units, _)) = ITEMS.held_fluid(*st) {
                self.made += units;
            }
        }
        self.tell_dig(i, None);
        // (with no camp: from flight or out of the rock to the ground)
        let c = &self.clients[i];
        let ground = (at.is_none() && on && (c.spectator || c.creative)).then(|| landing(c, &self.world));
        let c = &mut self.clients[i];
        c.hold.done();
        if std::mem::take(&mut c.spectator) {
            c.link.send(ToClient::Spectator(false));
            self.looks_due = true;
        }
        c.creative = false;
        c.slots = s.slots.clone();
        c.vitals = Vitals::default();
        c.journal = engine::journal::JOURNAL.fresh();
        for &k in &s.done {
            c.journal[k] = engine::journal::State::Known;
        }
        c.inv_dirty = true;
        if at.is_some() || !on || ground.is_some() {
            let stand = at.map_or(ground.unwrap_or(self.spawn()), |at| {
                let p = self.world.block_centre(Block { pos: at.pos + camp.stand, ..at });
                p - phys::up(&self.world, p) * 0.49
            });
            let look = at.map_or(DVec3::X, |at| self.world.block_centre(Block { pos: at.pos + camp.stand + IVec3::X * 4, ..at }) - stand);
            self.put(i, stand, look);
        }
        // (alone, the day begins)
        if self.clients.len() == 1 {
            self.order(i, "time set day", changed);
        }
        if let (Some(at), Some(body)) = (at, s.probe.as_ref().and_then(|p| self.world.find(p))) {
            let gantry = Block { pos: at.pos + camp.gantry.unwrap_or(camp.stand), ..at };
            self.send_probe(gantry, body as u16, PROBE_S);
        }
        let had = if had.is_empty() { "" } else { " What you had is in the last chests." };
        format!("{}. {}{had}", s.title, s.about)
    }
}
