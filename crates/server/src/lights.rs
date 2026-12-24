//! Server: the signal lights on the machines ([draft], `engine::factory::Sign`): what each does, told to everyone as it changes. Every machine of
//! the loaded bodies is asked once a second, a share of them each tick, so ten thousand cost each tick the same small piece.
use super::*;
use crate::factory::{counted, Does};
use engine::factory::Sign;
use engine::power::{Kind, MACHINES};
use engine::recipes::RECIPES;

/// Ticks one round of all the machines takes.
const ROUND: usize = TICK_HZ as usize;

#[derive(Default)]
pub(super) struct Lights {
    told: HashMap<PileKey, Sign>,
    /// Those still to ask this round, and how many a tick.
    left: Vec<PileKey>,
    share: usize,
}

impl Lights {
    /// What every light shows: what a joining client is told.
    pub fn all(&self) -> Vec<(Block, Option<Sign>)> {
        self.told.iter().map(|(k, s)| (unkey(*k), Some(*s))).collect()
    }
}

/// Whether block `m` carries a light: a machine with works, a generator, what digs by wire. A fire shows its own flame and a lamp its own light;
/// what only keeps or warms has nothing to say.
pub(super) fn carries(m: u16) -> bool {
    match RECIPES.furnace(m) {
        Some(d) => !d.open && (d.powered || d.driven || d.generates || engine::multiblocks::formed(m).is_some()),
        None => counted(m) && MACHINES.of(m).is_some_and(|r| r.does.is_none() && matches!(r.kind, Kind::Use { lit: [], .. })) || luna::is_reactor(m) || oil::is_derrick(m) || drills::mine_way(m).is_some(),
    }
}

impl Server {
    /// This tick's share of the machines asked how they do. After `power`, whose shares it reads.
    pub(super) fn lights(&mut self) {
        if self.lights.left.is_empty() {
            // (a machine taken away; one on a body nobody is near keeps what it showed)
            let gone: Vec<PileKey> = self.lights.told.keys().filter(|k| self.world.loaded(k.0 as usize) && !carries(self.world.block(unkey(**k)))).copied().collect();
            for k in &gone {
                self.lights.told.remove(k);
            }
            self.tell_lights(gone.iter().map(|k| (unkey(*k), None)).collect());
            // (a machine of the network by its row alone, without a look at the world: cables and belts are there by the thousand)
            let mut all: Vec<PileKey> = self.elec.machines.iter().filter(|m| carries(*m.1)).map(|m| *m.0).collect();
            all.extend(self.furnaces.keys());
            all.extend(self.shafts.cells());
            all.retain(|k| self.world.loaded(k.0 as usize));
            all.sort_unstable();
            all.dedup();
            self.lights.share = all.len().div_ceil(ROUND);
            self.lights.left = all;
        }
        let from = self.lights.left.len() - self.lights.share.min(self.lights.left.len());
        let mut changed = Vec::new();
        for k in self.lights.left.split_off(from) {
            let b = unkey(k);
            if !carries(self.world.block(b)) {
                continue;
            }
            // (one with nothing asked of it, a pump at rest, waits)
            let sign = match self.does(b) {
                Some(Does::Works) => Sign::Works,
                Some(Does::Waits(why, _)) => why.sign(),
                None => Sign::Waits,
            };
            if self.lights.told.insert(k, sign) != Some(sign) {
                changed.push((b, Some(sign)));
            }
        }
        self.tell_lights(changed);
    }

    fn tell_lights(&self, changed: Vec<(Block, Option<Sign>)>) {
        if !changed.is_empty() {
            for c in &self.clients {
                c.link.send(ToClient::Signs(changed.clone()));
            }
        }
    }
}
