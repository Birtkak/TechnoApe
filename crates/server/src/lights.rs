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
    /// The tick the next round may begin: a few machines are no reason to list all the cables more than once a second.
    next: u64,
}

impl Lights {
    /// What every light shows: what a joining client is told.
    pub fn all(&self) -> Vec<(Block, Option<Sign>)> {
        self.told.iter().map(|(k, s)| (unkey(*k), Some(*s))).collect()
    }
}

/// What a battery or flywheel holds of its fill, J: None for any other block.
fn holds(m: u16) -> Option<f64> {
    match MACHINES.of(m)?.kind {
        Kind::Store { capacity, .. } => Some(capacity),
        _ => None,
    }
}

/// The share of its fill under which a store that was charged reads as nearly empty, and the one over which it is charged again: apart, or one
/// that hangs about it would blink.
const LOW: [f64; 2] = [0.08, 0.12];

/// What a store's light shows with this share of its fill, after `was`: green, it holds charge; amber, it waits for some. Never red: an empty one
/// needs nobody to come.
fn charge_sign(share: f64, was: Option<Sign>) -> Sign {
    if share >= LOW[(was != Some(Sign::Works)) as usize] { Sign::Works } else { Sign::Waits }
}

#[test]
fn a_battery_reads_green_while_it_holds_charge_and_does_not_blink() {
    assert_eq!(charge_sign(0.0, None), Sign::Waits);
    assert_eq!(charge_sign(0.5, None), Sign::Works);
    assert_eq!(charge_sign(0.1, Some(Sign::Works)), Sign::Works, "still charged");
    assert_eq!(charge_sign(0.1, Some(Sign::Waits)), Sign::Waits, "not charged yet");
    assert_eq!(charge_sign(0.07, Some(Sign::Works)), Sign::Waits);
}

/// Whether block `m` carries a light: a machine with works, a generator, what digs by wire, a battery or flywheel. A fire shows its own flame and a
/// lamp its own light; what only warms has nothing to say.
pub(super) fn carries(m: u16) -> bool {
    if holds(m).is_some() {
        return true;
    }
    match RECIPES.furnace(m) {
        Some(d) => !d.open && (d.powered || d.driven || d.generates || engine::multiblocks::formed(m).is_some()),
        // (a dynamo no shaft or boiler turns: by what it stands on, by the giant's field, by its own warmth)
        None if by_itself(m) => true,
        None => counted(m) && MACHINES.of(m).is_some_and(|r| r.does.is_none() && matches!(r.kind, Kind::Use { lit: [], .. })) || luna::is_reactor(m) || oil::is_derrick(m) || drills::mine_way(m).is_some(),
    }
}

/// Whether `m` is a dynamo that is its own machine: one on a shaft or a boiler shows by its turning.
fn by_itself(m: u16) -> bool {
    crate::jupiter::is_mast(m) || crate::geysers::is_turbine(m) || crate::europa::is_turbine(m) || MACHINES.of(m).is_some_and(|r| r.steady)
}

impl Server {
    /// What the light of the machine `m` at `b` shows.
    fn sign_of(&self, b: Block, m: u16) -> Sign {
        if let Some(full) = holds(m) {
            let k = key(b);
            return charge_sign(self.elec.stored.get(&k).copied().unwrap_or(0.0) / full, self.lights.told.get(&k).copied());
        }
        let or_stuck = |on: bool| if on { Sign::Works } else { Sign::Stuck };
        if crate::jupiter::is_mast(m) {
            // (its share as `power` looked it up last)
            return or_stuck(self.elec.masts.get(&key(b)).is_some_and(|s| s.0 > 0.0));
        }
        if crate::geysers::is_turbine(m) {
            let body = &self.world.bodies[b.body as usize];
            let r = self.world.block_centre(b) - body.centre;
            return or_stuck(body.jets.iter().any(|j| j.under(r)));
        }
        match self.does(b) {
            Some(Does::Works) => Sign::Works,
            Some(Does::Waits(why, _)) => why.sign(),
            // (one that makes power by its own warmth never stops; another with nothing asked of it, a pump at rest, waits)
            None => if MACHINES.of(m).is_some_and(|r| r.steady) { Sign::Works } else { Sign::Waits },
        }
    }

    /// This tick's share of the machines asked how they do. After `power`, whose shares it reads.
    pub(super) fn lights(&mut self) {
        if self.lights.left.is_empty() {
            if self.tick < self.lights.next {
                return;
            }
            self.lights.next = self.tick + ROUND as u64;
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
            let m = self.world.block(b);
            if !carries(m) {
                continue;
            }
            let sign = self.sign_of(b, m);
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
