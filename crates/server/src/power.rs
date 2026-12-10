//! Server: electricity in the world (research features 7 and 8, `engine::power`): the machines of
//! `data/power.toml` by their cells, their networks kept between edits and stepped once a second by the world's
//! clock, each panel's sunlight looked at once a second, a twentieth of them a tick; a lamp lit while its network
//! gives it its full power, and the stores' charge.
//! shortcut: the stores' charge is not saved (a restart finds every store empty); the machines are found again
//! among the edits, as the crops are. A machine on a body that never loads waits, left out of every network.
use super::*;
use engine::power::{self, Kind, Store, MACHINES};
use engine::recipes::RECIPES;
use std::collections::HashMap;

/// A step's longest sub-step, s, and the most sub-steps a step takes (a sleep's step of about 5,760 s: 96 of 60 s).
const SUB: f64 = 60.0;
const MAX_SUB: f64 = 128.0;

/// The electricity the server keeps.
pub(super) struct Power {
    /// Every machine, by its cell; each store's charge, J; each panel's power at its last look, W.
    machines: BTreeSet<PileKey>,
    stored: BTreeMap<PileKey, f64>,
    sun: HashMap<PileKey, f64>,
    /// Each panel's shade at its last look while the sun was over its horizon: whether it saw the sun (a warped step
    /// takes it for the whole step rather than march every panel's ray at every sub-step).
    clear: HashMap<PileKey, bool>,
    /// The dynamos whose network wants power (a load on their shafts until the next step), and the share of its power each machine at work got.
    wanted: BTreeSet<PileKey>,
    shares: BTreeMap<PileKey, f32>,
    /// The networks of the machines on loaded bodies; None after an edit that adds or takes one, a load, or a body
    /// coming in (`loaded`, how many were in at the last build).
    nets: Option<Vec<Vec<Block>>>,
    loaded: usize,
    /// The world time of the last step; NaN until the first (after a start or a load), which only sets it.
    pub(super) t: f64,
    /// Every step's energy summed: made + drawn = used + charged + spilled.
    pub ledger: power::Ledger,
}

impl Default for Power {
    fn default() -> Power {
        Power { machines: BTreeSet::new(), stored: BTreeMap::new(), sun: HashMap::new(), clear: HashMap::new(), wanted: BTreeSet::new(), shares: BTreeMap::new(), nets: None, loaded: 0, t: f64::NAN, ledger: power::Ledger::default() }
    }
}

impl Power {
    /// Cell k is no machine now: its charge is spilled, its look forgotten.
    fn forget(&mut self, k: PileKey) {
        if self.machines.remove(&k) {
            self.nets = None;
        }
        if let Some(j) = self.stored.remove(&k) {
            self.ledger.spilled += j;
        }
        self.sun.remove(&k);
        self.clear.remove(&k);
        self.wanted.remove(&k);
        self.shares.remove(&k);
    }

    /// Whether the dynamo at cell k is asked for power.
    pub fn wanted(&self, k: PileKey) -> bool {
        self.wanted.contains(&k)
    }

    /// The share of its power the machine at cell k works at (0 with no work or no power): its furnace step's drive.
    pub fn share(&self, k: PileKey) -> f32 {
        self.shares.get(&k).copied().unwrap_or(0.0)
    }

    /// The cells of the machines at work.
    pub fn working(&self) -> impl Iterator<Item = PileKey> + '_ {
        self.shares.iter().filter(|s| *s.1 > 0.0).map(|s| *s.0)
    }
}

impl Server {
    /// What the edits did to the machines (`changed`, or a save's edits): one put down joins, one taken away or
    /// built over leaves (its store's charge spilled); a store replaced by another machine loses its charge. A lamp
    /// lit or put out stays where it was.
    pub(super) fn note_power(&mut self, changed: &[(Block, u16)]) {
        let e = &mut self.elec;
        for &(b, m) in changed {
            let k = key(b);
            match MACHINES.of(m) {
                Some(row) => {
                    if e.machines.insert(k) {
                        e.nets = None;
                    }
                    // (another machine in its cell has neither the old one's work nor its want)
                    e.wanted.remove(&k);
                    e.shares.remove(&k);
                    if !matches!(row.kind, Kind::Store { .. }) {
                        if let Some(j) = e.stored.remove(&k) {
                            e.ledger.spilled += j;
                        }
                    }
                }
                None if e.machines.contains(&k) => e.forget(k),
                None => {}
            }
        }
    }

    /// The networks, built again when an edit, a load or a body coming in made them stale: a cell that is no
    /// machine now (built over by no edit this server saw) leaves.
    fn power_nets(&mut self) {
        let loaded = (0..self.world.bodies.len()).filter(|&i| self.world.loaded(i)).count();
        if self.elec.nets.is_some() && loaded == self.elec.loaded {
            return;
        }
        let mut cells = Vec::new();
        for k in self.elec.machines.clone() {
            let b = unkey(k);
            // (a body not loaded yet reads as air: its machines wait for it)
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            if MACHINES.of(self.world.block(b)).is_none() {
                self.elec.forget(k);
                continue;
            }
            cells.push(b);
        }
        self.elec.nets = Some(power::networks(&cells).into_iter().map(|n| n.into_iter().map(|i| cells[i]).collect()).collect());
        self.elec.loaded = loaded;
    }

    /// Every tick a twentieth of the panels look at the sun; once a second every network steps over the world time
    /// since the last step (a time warp's too): its panels' power, its lamps lit or not by the share it served, its
    /// stores charged or drawn.
    pub(super) fn power(&mut self, changed: &mut Vec<(Block, u16)>) {
        if self.elec.machines.is_empty() {
            return;
        }
        self.power_nets();
        let nets = self.elec.nets.take().unwrap_or_default();
        let hz = TICK_HZ as u64;
        for (n, &b) in nets.iter().flatten().enumerate() {
            if n as u64 % hz == self.tick % hz && MACHINES.of(self.world.block(b)).is_some_and(|m| matches!(m.kind, Kind::Panel { .. })) {
                self.look(b);
            }
        }
        if self.tick % hz != 0 {
            self.elec.nets = Some(nets);
            return;
        }
        // (the first step after a start or a load only sets the clock: none of the time before it is credited)
        let first = self.elec.t.is_nan();
        let t0 = self.elec.t;
        let dt = self.world.time - t0;
        self.elec.t = self.world.time;
        // a step longer than SUB (a time warp's, a /time jump) is credited whole, in sub-steps that each take the sun
        // at their middle (bug hunt S12: one look over hours filled the stores or not by aliasing), at most MAX_SUB.
        // The sun's direction and flux are worked out once a sub-step for each body; a panel then costs a dot product a
        // sub-step, its shade its last look's while the sun was up (the review: marching every panel's ray every
        // sub-step stalled the tick). shortcut: a shade that changes with the sun's path through the day (a wall to the
        // east) is the last look's all step. A step of a second uses each panel's look of the last second.
        let n = if dt <= SUB { 1 } else { (dt / SUB).ceil().min(MAX_SUB) as usize };
        let h = dt / n as f64;
        let mut suns: HashMap<u16, Vec<(glam::DVec3, f64)>> = HashMap::new();
        if first || !(dt > 0.0) {
            self.elec.nets = Some(nets);
            return;
        }
        // the share of this step that passed for the shafts and the machines' work, which a time warp does not hurry: past it a dynamo keeps the
        // lamps lit but charges no store, and a machine draws nothing
        let real = (hz as f64 * self.dt / dt).min(1.0);
        let mut stale = false;
        for net in &nets {
            let (mut made, mut want, mut stores, mut lamps, mut panels) = (0.0, 0.0, Vec::new(), Vec::new(), Vec::new());
            let (mut dynamos, mut works, mut turned) = (Vec::new(), Vec::new(), 0.0);
            for &b in net {
                let m = self.world.block(b);
                let Some(row) = MACHINES.of(m) else {
                    stale = true;
                    continue;
                };
                match row.kind {
                    Kind::Panel { .. } => {
                        panels.push(b);
                        made += match self.elec.sun.get(&key(b)) {
                            Some(&w) => w,
                            None => self.look(b),
                        }
                    }
                    Kind::Store { capacity, rate } => stores.push((key(b), Store { energy: self.elec.stored.get(&key(b)).copied().unwrap_or(0.0), capacity, rate })),
                    // (what its shaft gives it while it is asked: at full rate with nothing asked, it turns free)
                    Kind::Dynamo { watts } => {
                        dynamos.push(key(b));
                        if self.elec.wanted(key(b)) {
                            // (one whose load follows its speed, the boiler's generator, takes its torque times its rate: its watts by rate squared, ADR 0XXX)
                            let d = self.shafts.drive(key(b)) as f64;
                            let follows = matches!(engine::shaft::SHAFTS.of(m).map(|p| p.kind), Some(engine::shaft::Kind::Load { follows: true, .. }));
                            turned += watts * if follows { d * d } else { d };
                        }
                    }
                    // a machine with works draws only while it has one to do
                    Kind::Use { watts, .. } if RECIPES.furnace(m).is_some() => {
                        self.elec.shares.remove(&key(b));
                        if RECIPES.furnace(m).is_some_and(|d| self.furnaces.get(&key(b)).is_some_and(|f| f.wants(d, &RECIPES).is_some())) {
                            want += watts * real;
                            works.push(key(b));
                        }
                    }
                    Kind::Use { watts, lit } => {
                        want += watts;
                        lamps.push((b, m, row.block, lit));
                    }
                    Kind::Wire => {}
                }
            }
            let mut made_k = vec![made; n];
            if n > 1 {
                made_k.fill(0.0);
                for &b in &panels {
                    let sun = suns.entry(b.body).or_insert_with(|| (0..n).map(|k| power::sun_at(&self.world, b.body as usize, t0 + (k as f64 + 0.5) * h)).collect());
                    let up = power::up_of(&self.world, b);
                    let clear = match self.elec.clear.get(&key(b)) {
                        Some(&c) => c,
                        // (never looked at with the sun up: one march, toward the step's highest sun)
                        None => sun.iter().max_by(|x, y| x.0.dot(up).total_cmp(&y.0.dot(up))).is_none_or(|x| x.0.dot(up) <= 0.0 || power::sees(&self.world, b, x.0)),
                    };
                    let Some(row) = MACHINES.of(self.world.block(b)) else { continue };
                    for (m, (dir, flux)) in made_k.iter_mut().zip(sun.iter()) {
                        let cos = dir.dot(up);
                        *m += row.watts(*flux, cos, clear && cos > 0.0);
                    }
                }
            }
            made_k.iter_mut().for_each(|m| *m += turned.min((want - *m).max(0.0) + turned * real));
            let mut s: Vec<Store> = stores.iter().map(|x| x.1).collect();
            let mut share = 1.0;
            for &made in &made_k {
                let (sh, l) = power::step(made, want, &mut s, h);
                share = sh;
                let led = &mut self.elec.ledger;
                for (a, b) in [(&mut led.made, l.made), (&mut led.drawn, l.drawn), (&mut led.used, l.used), (&mut led.charged, l.charged), (&mut led.spilled, l.spilled)] {
                    *a += b;
                }
            }
            for ((k, _), st) in stores.iter().zip(&s) {
                self.elec.stored.insert(*k, st.energy);
            }
            self.elec.shares.extend(works.into_iter().map(|k| (k, share as f32)));
            // shortcut: a dynamo is asked for all it can give or nothing, and what no store takes is spilled
            let asked = want > made || s.iter().any(|s| s.energy < s.capacity);
            for k in dynamos {
                if asked {
                    self.elec.wanted.insert(k);
                } else {
                    self.elec.wanted.remove(&k);
                }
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
        // (a machine gone by no edit this server saw: the networks are built again next tick)
        self.elec.nets = if stale { None } else { Some(nets) };
    }

    /// Panel b looks at the sun now (`power::sunlight`): its power kept, W, and returned; its shade kept while the
    /// sun is over its horizon.
    fn look(&mut self, b: Block) -> f64 {
        let Some(row) = MACHINES.of(self.world.block(b)) else { return 0.0 };
        let (flux, cos, seen) = power::sunlight(&self.world, b);
        if cos > 0.0 {
            self.elec.clear.insert(key(b), seen);
        }
        let w = row.watts(flux, cos, seen);
        self.elec.sun.insert(key(b), w);
        w
    }

    /// The charge API (a suit's battery later): up to `joules` taken now from the stores of the network the machine
    /// at `at` is in, each at most its rate over a second; what was given. 0 where no machine stands.
    pub fn draw_power(&mut self, at: Block, joules: f64) -> f64 {
        self.power_nets();
        let Some(net) = self.elec.nets.as_ref().and_then(|n| n.iter().find(|n| n.contains(&at))) else { return 0.0 };
        let stores: Vec<(PileKey, Store)> = net
            .iter()
            .filter_map(|&b| match MACHINES.of(self.world.block(b))?.kind {
                Kind::Store { capacity, rate } => Some((key(b), Store { energy: self.elec.stored.get(&key(b)).copied().unwrap_or(0.0), capacity, rate })),
                _ => None,
            })
            .collect();
        let mut s: Vec<Store> = stores.iter().map(|x| x.1).collect();
        let given = power::draw(&mut s, joules, 1.0);
        for ((k, _), new) in stores.iter().zip(&s) {
            self.elec.stored.insert(*k, new.energy);
        }
        self.elec.ledger.drawn += given;
        self.elec.ledger.used += given;
        given
    }

    /// The energy every store holds now, J.
    pub fn stored_energy(&self) -> f64 {
        self.elec.stored.values().sum()
    }

    /// Every step's energy summed.
    pub fn power_ledger(&self) -> power::Ledger {
        self.elec.ledger
    }
}
