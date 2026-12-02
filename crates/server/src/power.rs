//! Server: electricity in the world (research features 7 and 8, `engine::power`): the machines of
//! `data/power.toml` by their cells, their networks stepped once a second by the world's clock, a lamp lit while its
//! network gives it its full power, and the stores' charge.
//! shortcut: the stores' charge is not saved (a restart finds every flywheel stopped); the machines are found again
//! among the edits, as the crops are.
use super::*;
use engine::power::{self, Kind, Store, MACHINES};

impl Server {
    /// Every machine an edit put down (`changed`, or a save's edits), kept by its cell.
    pub(super) fn note_power(&mut self, changed: &[(Block, u16)]) {
        for &(b, m) in changed {
            if MACHINES.of(m).is_some() {
                self.machines.insert(key(b));
            }
        }
    }

    /// Once a second: every network's panels by the sunlight on them now, its lamps lit or not by the share it
    /// served, its stores charged or drawn over the world time since the last step (a time warp's too). A machine
    /// dug drops out and its store's charge with it (booked as spilled).
    pub(super) fn power(&mut self, changed: &mut Vec<(Block, u16)>) {
        if self.tick % TICK_HZ as u64 != 0 {
            return;
        }
        // (the first step after a start only sets the clock)
        let dt = (self.world.time - self.power_t).min(3600.0);
        self.power_t = self.world.time;
        if self.machines.is_empty() || !(dt > 0.0) {
            return;
        }
        let mut cells = Vec::new();
        for k in self.machines.clone() {
            let b = unkey(k);
            // (a body not loaded yet reads as air: its machines wait for it)
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            if MACHINES.of(self.world.block(b)).is_none() {
                self.machines.remove(&k);
                if let Some(j) = self.stored.remove(&k) {
                    self.power_ledger.spilled += j;
                }
                continue;
            }
            cells.push(b);
        }
        for net in power::networks(&cells) {
            let (mut made, mut want, mut stores, mut lamps) = (0.0, 0.0, Vec::new(), Vec::new());
            for &i in &net {
                let b = cells[i];
                let m = self.world.block(b);
                let row = MACHINES.of(m).unwrap();
                match row.kind {
                    Kind::Panel { .. } => {
                        let (flux, cos, seen) = power::sunlight(&self.world, b);
                        made += row.watts(flux, cos, seen);
                    }
                    Kind::Store { capacity, rate } => stores.push((key(b), Store { energy: self.stored.get(&key(b)).copied().unwrap_or(0.0), capacity, rate })),
                    Kind::Use { watts, lit } => {
                        want += watts;
                        lamps.push((b, m, row.block, lit));
                    }
                    Kind::Wire => {}
                }
            }
            let mut s: Vec<Store> = stores.iter().map(|x| x.1).collect();
            let (share, l) = power::step(made, want, &mut s, dt);
            for ((k, _), st) in stores.iter().zip(&s) {
                self.stored.insert(*k, st.energy);
            }
            for (a, b) in [(&mut self.power_ledger.made, l.made), (&mut self.power_ledger.drawn, l.drawn), (&mut self.power_ledger.used, l.used), (&mut self.power_ledger.charged, l.charged), (&mut self.power_ledger.spilled, l.spilled)] {
                *a += b;
            }
            // a lamp is lit only with its full power (shortcut: no dimming)
            for (b, m, dark, lit) in lamps {
                let to = if share >= 1.0 - 1e-9 { lit.unwrap_or(dark) } else { dark };
                if to != m {
                    self.world.set_block(b, to);
                    changed.push((b, to));
                }
            }
        }
    }

    /// The charge API (a suit's battery later): up to `joules` taken now from the stores of the network the machine
    /// at `at` is in, each at most its rate over a second; what was given. 0 where no machine stands.
    pub fn draw_power(&mut self, at: Block, joules: f64) -> f64 {
        let cells: Vec<Block> = self.machines.iter().map(|k| unkey(*k)).filter(|b| MACHINES.of(self.world.block(*b)).is_some()).collect();
        let Some(k) = cells.iter().position(|&b| b == at) else { return 0.0 };
        let net = power::networks(&cells).into_iter().find(|n| n.contains(&k)).unwrap();
        let mut stores: Vec<(PileKey, Store)> = net
            .iter()
            .filter_map(|&i| match MACHINES.of(self.world.block(cells[i]))?.kind {
                Kind::Store { capacity, rate } => Some((key(cells[i]), Store { energy: self.stored.get(&key(cells[i])).copied().unwrap_or(0.0), capacity, rate })),
                _ => None,
            })
            .collect();
        let mut s: Vec<Store> = stores.iter().map(|x| x.1).collect();
        let given = power::draw(&mut s, joules, 1.0);
        for ((k, st), new) in stores.iter_mut().zip(&s) {
            *st = *new;
            self.stored.insert(*k, new.energy);
        }
        self.power_ledger.drawn += given;
        self.power_ledger.used += given;
        given
    }

    /// The energy every store holds now, J.
    pub fn stored_energy(&self) -> f64 {
        self.stored.values().sum()
    }
}
