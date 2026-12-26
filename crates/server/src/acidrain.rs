//! Acid rain as a server runs it (`engine::acidrain`): it hurts who stands out in it, and stops a few machines that have no roof, one after another, only near a
//! player who is there. A stopped one stands still (`Server::told_to_wait`) until somebody uses a steel plate on it; its goods and settings stay in it.
use super::*;
use engine::acidrain::{self, PLATE};
use engine::duststorm::{roofed, Storm};
use engine::notice::{Notice, Tone};

/// What the rain is up to: `eaten`, the machines it stopped, goes into the save (`Save::acid`).
#[derive(Default)]
pub(super) struct Acid {
    pub eaten: BTreeSet<PileKey>,
    /// Each body's phase when last looked at (0 dry, 1 raining, 2 told), and since when it stops the next machine and how many it did, this rain.
    phase: HashMap<usize, u32>,
    eats: HashMap<usize, (f64, usize)>,
}

fn plate() -> u16 {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| ITEMS.named(PLATE).expect("a steel plate"));
    *ID
}

impl Server {
    /// Once a second: the rain on each world that has one.
    pub(super) fn acid_rain(&mut self) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        if !self.acid.eaten.is_empty() {
            // (one dug or changed is whole again)
            let world = &self.world;
            self.acid.eaten.retain(|k| !world.loaded(k.0 as usize) || eats(world.block(unkey(*k))));
        }
        for b in 0..self.world.bodies.len() {
            let Some(row) = acidrain::row(&self.world, b) else { continue };
            let storm = acidrain::at(&self.world, b, self.world.time);
            let now = match storm {
                Storm::Calm => 0,
                Storm::On { .. } => 1,
                Storm::Warn(_) => 2,
            };
            let was = self.acid.phase.insert(b, now);
            if was.is_some_and(|w| w != now) {
                let card = match storm {
                    Storm::Calm => Notice::new(Tone::Good, "acid", "The acid rain is over", ""),
                    Storm::On { .. } => Notice::new(Tone::Bad, "acid", "Acid rain", "It burns you and stops machines. Stay under a roof"),
                    Storm::Warn(s) => Notice::new(Tone::Care, "acid", format!("Acid rain in {s:.0} s"), "Get under a roof. Machines need one too"),
                };
                self.clients.iter().filter(|c| self.world.near(c.phys.pos) == b).for_each(|c| c.tell(card.clone()));
            }
            let Storm::On { thick, .. } = storm else {
                self.acid.eats.remove(&b);
                continue;
            };
            if !self.world.loaded(b) || thick < 0.5 {
                continue;
            }
            self.acid_hurts(b, row);
            self.acid_eats(b, row);
        }
    }

    fn acid_hurts(&mut self, b: usize, row: &acidrain::Row) {
        let every = (row.hurts_s.round() as u64).max(1);
        if !(self.tick / TICK_HZ as u64).is_multiple_of(every) {
            return;
        }
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            if !out_there(c) || c.in_hull || self.world.frame_at(c.phys.pos) != b || self.world.bodies[b].over_top(c.phys.pos) > 200.0 || self.world.fluid_surface(c.phys.pos).is_some() {
                continue;
            }
            if roofed(&self.world, self.world.block_at(c.phys.pos + phys::up(&self.world, c.phys.pos) * phys::EYE)) {
                continue;
            }
            let c = &mut self.clients[i];
            let name = if c.player.name.is_empty() { "?".to_string() } else { c.player.name.clone() };
            if c.vitals.hurt(1, || format!("{name} dissolved in acid rain")) {
                if let Some(line) = c.vitals.dead.clone() {
                    self.died(&line);
                    self.say(line);
                }
            }
        }
    }

    /// The next machine stopped, if it is time: of those near a player on `b` with no roof, one by the seed.
    fn acid_eats(&mut self, b: usize, row: &acidrain::Row) {
        let now = self.world.time;
        let (since, n) = *self.acid.eats.entry(b).or_insert((now, 0));
        if n >= row.most || (now - since).abs() < row.eats_s {
            return;
        }
        self.acid.eats.insert(b, (now, n));
        let there: Vec<DVec3> = self.clients.iter().filter(|c| out_there(c) && self.world.frame_at(c.phys.pos) == b).map(|c| c.phys.pos).collect();
        if there.is_empty() {
            return;
        }
        let (lo, hi) = ((b as u16, 0, i32::MIN, i32::MIN, i32::MIN), (b as u16, u8::MAX, i32::MAX, i32::MAX, i32::MAX));
        let near = |k: &PileKey| there.iter().any(|p| self.world.block_centre(unkey(*k)).distance(*p) < row.near_m);
        let bare: Vec<PileKey> = self
            .furnaces
            .range(lo..=hi)
            .map(|f| *f.0)
            .filter(|k| !self.acid.eaten.contains(k) && near(k) && eats(self.world.block(unkey(*k))) && !roofed(&self.world, unkey(*k)))
            .collect();
        if bare.is_empty() {
            return;
        }
        let pick = (self.seed as u64 ^ self.tick).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 33;
        let k = bare[pick as usize % bare.len()];
        self.acid.eaten.insert(k);
        self.acid.eats.insert(b, (now, n + 1));
        let at = self.world.block_centre(unkey(k));
        for c in self.clients.iter().filter(|c| c.phys.pos.distance(at) < row.near_m) {
            c.tell(Notice::new(Tone::Care, "acid machine", "Acid stopped a machine", "Right click it with a steel plate. A roof keeps acid off"));
        }
    }

    /// Client i uses the machine at `at` the rain stopped: a steel plate mends it. True when it did.
    pub(super) fn mend_eaten(&mut self, i: usize, at: Block) -> bool {
        if !self.acid.eaten.contains(&key(at)) {
            return false;
        }
        let far = self.world.block_centre(at).distance(self.clients[i].phys.pos);
        let c = &mut self.clients[i];
        let holds = c.slots.get(c.hand as usize).copied().flatten().is_some_and(|s| s.item == plate());
        if !holds || c.vitals.dead.is_some() || c.spectator || far > items::BENCH_REACH {
            return false;
        }
        if !c.creative && items::take(&mut c.slots, plate(), 1) {
            c.inv_dirty = true;
            *self.item_made.entry(plate()).or_default() -= 1;
            *self.matter_out.entry("worn").or_default() += engine::recipes::mass(plate());
        }
        self.acid.eaten.remove(&key(at));
        self.clients[i].tell(Notice::new(Tone::Good, "acid machine", "The machine is mended", "Put a roof over it before the next rain"));
        true
    }
}

/// Whether the rain can stop block `m`: a machine that makes things (`factory::outdoors`) and has a window to use a plate at.
fn eats(m: u16) -> bool {
    engine::recipes::RECIPES.furnace(m).is_some() && crate::factory::outdoors(m)
}

/// A living survival player who is there in person.
fn out_there(c: &Client) -> bool {
    !c.creative && !c.spectator && c.vitals.dead.is_none() && c.avatar.is_none() && c.aboard.is_none() && !c.aired
}
