//! Server: shafts in the world (the first machines, ADR 0374; `engine::shaft`): the parts of
//! `data/shafts.toml` by their cells, their networks kept between edits and stepped every tick, each wheel's stream
//! looked at once a second (a sixtieth of them a tick), each crusher's share of its full rate handed to its furnace
//! step, and which parts turn told to everyone.
//! shortcut: the speeds are not saved (a line spins up again in seconds after a load); the parts are found again
//! among the edits, as the crops are. A part on a body that is not loaded waits, left out of every network.
use super::*;
use engine::recipes::RECIPES;
use engine::shaft::{self, Kind, Now, SHAFTS};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Shafts {
    /// Every part, by its cell, and its inertia (kg m2); each part's speed after the last step, rad/s.
    parts: BTreeMap<PileKey, f64>,
    speed: HashMap<PileKey, f64>,
    /// The networks of the parts on loaded bodies; None after an edit that adds or takes one, a load, or a body coming
    /// in (`loaded`). Each part with its ratio to its network's speed (`shaft::networks`).
    nets: Option<Vec<Vec<(Block, f64)>>>,
    loaded: usize,
    /// Each wheel's stream at its last look, speed and depth (m/s, m).
    streams: HashMap<PileKey, (f64, f64)>,
    /// Each load's share of its full rate after the last step.
    drives: HashMap<PileKey, f32>,
    /// The engines whose line had work on it at the last step (a load at work or a rail): what an electric motor draws for.
    busy: std::collections::HashSet<PileKey>,
    /// The work each engine put into its line at the last step, W (its line's, shared alike among its engines): what a geothermal well
    /// draws heat for ([draft]).
    pub put: HashMap<PileKey, f64>,
    /// Every step's work summed (and what joining or losing spinning parts took): put = used + friction + spin.
    pub ledger: shaft::Ledger,
    /// A test's stream for every wheel in place of the map's (no river to stand one in).
    #[cfg(test)]
    pub stream: Option<(f64, f64)>,
}

impl Shafts {
    /// The share of its full rate the load at cell k runs at now (0 where none turns it): its furnace step's drive.
    pub fn drive(&self, k: PileKey) -> f32 {
        self.drives.get(&k).copied().unwrap_or(0.0)
    }

    /// Whether the engine at cell k had work on its line at the last step ([draft]: an electric motor draws only then).
    pub fn busy(&self, k: PileKey) -> bool {
        self.busy.contains(&k)
    }

    /// Whether an engine or a wheel is on the line of the part at `b`, turning it or not (yes too while the lines are being built again).
    pub fn led(&self, world: &World, b: Block) -> bool {
        let leads = |c: Block| SHAFTS.of(world.block(c)).is_some_and(|p| matches!(p.kind, Kind::Engine { .. } | Kind::Wheel { .. }));
        self.nets.as_ref().is_none_or(|nets| nets.iter().find(|n| n.iter().any(|p| p.0 == b)).is_none_or(|n| n.iter().any(|p| leads(p.0))))
    }

    /// The engines and wheels on the line of the part at `b`, turning it or not; none too while the lines are being built again.
    pub fn leads(&self, world: &World, b: Block) -> Vec<Block> {
        let leads = |c: Block| SHAFTS.of(world.block(c)).is_some_and(|p| matches!(p.kind, Kind::Engine { .. } | Kind::Wheel { .. }));
        let net = self.nets.iter().flatten().find(|n| n.iter().any(|p| p.0 == b));
        net.into_iter().flatten().map(|p| p.0).filter(|c| leads(*c)).collect()
    }

    /// Whether no stream turns the wheel at `k`, as it was last looked at.
    pub fn dry(&self, k: PileKey) -> bool {
        self.streams.get(&k).is_some_and(|s| s.0 <= 0.0)
    }

    /// Whether bellows of the furnace `def` stand beside `b`, driven or not.
    pub fn bellowed(&self, world: &World, def: &engine::recipes::FurnaceDef, b: Block) -> bool {
        def.blast.is_some_and(|(by, _)| beside(b).into_iter().any(|n| world.block(n) == by))
    }

    /// What blows the furnace `def` at `b`: the best share of its full rate of the bellows on its four sides.
    pub fn blast(&self, world: &World, def: &engine::recipes::FurnaceDef, b: Block) -> f32 {
        let Some((by, _)) = def.blast else { return 0.0 };
        beside(b).into_iter().filter(|n| world.block(*n) == by).map(|n| self.drive(key(n))).fold(0.0, f32::max)
    }

    /// The cell of every part.
    pub fn cells(&self) -> impl Iterator<Item = PileKey> + '_ {
        self.parts.keys().copied()
    }

    /// The parts of each network; none while they are built again.
    pub(super) fn nets(&self) -> impl Iterator<Item = &Vec<(Block, f64)>> {
        self.nets.iter().flatten()
    }

    /// Cell k is no part now: the spin it held is lost to friction.
    fn forget(&mut self, k: PileKey) {
        let inertia = self.parts.remove(&k);
        if inertia.is_some() {
            self.nets = None;
        }
        if let Some(w) = self.speed.remove(&k) {
            let inertia = inertia.unwrap_or(0.0);
            let e = 0.5 * inertia * w * w;
            (self.ledger.friction, self.ledger.spin) = (self.ledger.friction + e, self.ledger.spin - e);
        }
        self.streams.remove(&k);
        self.drives.remove(&k);
    }
}

/// The cells on the four sides of `b`.
/// shortcut: on its own face of the planet only, as the shafts' networks are.
fn beside(b: Block) -> [Block; 4] {
    [glam::IVec3::X, -glam::IVec3::X, glam::IVec3::Y, -glam::IVec3::Y].map(|d| Block { pos: b.pos + d, ..b })
}

/// Seconds a boiler fills a worn steam tank in, and how near its middle the feet must be, m (ADR 0402; taste defaults).
const FILL_S: f64 = 8.0;
const FILL_REACH: f64 = 2.5;
/// The steel boiler's, whose walls stand a block further out.
const FILL_REACH_BIG: f64 = 4.0;

impl Server {
    /// Whether the part `m` at `b` blows a fire now: a furnace beside it that burns and names it (`FurnaceDef::blast`).
    fn blows(&self, b: Block, m: u16) -> bool {
        beside(b).into_iter().any(|n| self.furnaces.get(&key(n)).is_some_and(|f| f.burning()) && RECIPES.furnace(self.world.block(n)).is_some_and(|d| d.blast.is_some_and(|x| x.0 == m)))
    }

    /// What the edits did to the parts (`changed`, or a save's edits): one put down joins, one taken away or built
    /// over leaves. A wheel turned to its twin is another block in the same cell: the networks are built again.
    pub(super) fn note_shafts(&mut self, changed: &[(Block, u16)]) {
        let s = &mut self.shafts;
        for &(b, m) in changed {
            let k = key(b);
            match SHAFTS.of(m) {
                Some(p) => {
                    // another part in its cell starts from rest (an interface made a boiler), its spin booked
                    if s.parts.get(&k).is_some_and(|i| *i != p.inertia) {
                        s.forget(k);
                    }
                    s.parts.insert(k, p.inertia);
                    s.nets = None;
                }
                None if s.parts.contains_key(&k) => s.forget(k),
                None => {}
            }
        }
    }

    /// The networks, built again when stale: a cell that is no part now leaves. A network turns at its angular momentum
    /// over its inertia, each through its ratio (a clutch: spin lost goes to friction).
    fn shaft_nets(&mut self) {
        let loaded = (0..self.world.bodies.len()).filter(|&i| self.world.loaded(i)).count();
        if self.shafts.nets.is_some() && loaded == self.shafts.loaded {
            return;
        }
        let mut cells = Vec::new();
        for k in self.shafts.parts.keys().copied().collect::<Vec<_>>() {
            let b = unkey(k);
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            let m = self.world.block(b);
            if SHAFTS.of(m).is_none() {
                self.shafts.forget(k);
                continue;
            }
            cells.push((b, m));
        }
        let nets: Vec<Vec<(Block, f64)>> = shaft::networks(&cells).into_iter().map(|n| n.into_iter().map(|(i, r)| (cells[i].0, r)).collect()).collect();
        let s = &mut self.shafts;
        for net in &nets {
            let parts: Vec<(f64, f64, f64)> = net.iter().map(|&(b, r)| (SHAFTS.of(self.world.block(b)).map_or(0.0, |p| p.inertia), s.speed.get(&key(b)).copied().unwrap_or(0.0), r)).collect();
            let inertia: f64 = parts.iter().map(|p| p.0 * p.2 * p.2).sum();
            let w = if inertia > 0.0 { parts.iter().map(|p| p.0 * p.1 * p.2).sum::<f64>() / inertia } else { 0.0 };
            let before: f64 = parts.iter().map(|p| 0.5 * p.0 * p.1 * p.1).sum();
            let lost = before - 0.5 * inertia * w * w;
            (s.ledger.friction, s.ledger.spin) = (s.ledger.friction + lost, s.ledger.spin - lost);
            for &(b, r) in net {
                s.speed.insert(key(b), w * r);
            }
        }
        s.nets = Some(nets);
        s.loaded = loaded;
    }

    /// Every network one tick on (`shaft::step`): its wheels' streams (each looked at once a second), its boilers' steam, its loads
    /// working while their furnace has work, its speed and its loads' drives kept; the parts that started or stopped
    /// turning told to everyone.
    pub(super) fn shafts(&mut self) {
        if self.shafts.parts.is_empty() && self.world.turning.is_empty() && self.elec.working().next().is_none() && self.drawing().next().is_none() {
            return;
        }
        self.shaft_nets();
        let nets = self.shafts.nets.take().unwrap_or_default();
        let hz = TICK_HZ as u64;
        let mut stale = false;
        self.shafts.drives.clear();
        self.shafts.busy.clear();
        self.shafts.put.clear();
        let mut changed: Vec<(Block, u8)> = Vec::new();
        let mut n = 0u64;
        for net in &nets {
            let mut parts: Vec<(&shaft::Part, Now, f64)> = Vec::new();
            let mut keys: Vec<PileKey> = Vec::new();
            for &(b, r) in net {
                let m = self.world.block(b);
                let Some(p) = SHAFTS.of(m) else {
                    stale = true;
                    continue;
                };
                let k = key(b);
                let now = match p.kind {
                    Kind::Wheel { .. } => {
                        if n % hz == self.tick % hz || !self.shafts.streams.contains_key(&k) {
                            #[cfg(test)]
                            let seen = self.shafts.stream.or_else(|| self.world.stream(b));
                            #[cfg(not(test))]
                            let seen = self.world.stream(b);
                            self.shafts.streams.insert(k, seen.unwrap_or((0.0, 0.0)));
                        }
                        n += 1;
                        let (v, depth) = self.shafts.streams[&k];
                        Now::Wheel { v, depth }
                    }
                    Kind::Shaft | Kind::Upright | Kind::Gearbox | Kind::Rail | Kind::Step { .. } => Now::Shaft,
                    // (a boiler has steam up while its water boils: a portable one's bucket, a steel one's inlets, ADR 0430)
                    // (a steel boiler's the share of its steam it got, ADR 0430; a portable boiler's all or none)
                    // (an electric motor's its power's share, [draft])
                    // (a windmill bearing's, its sails' torque in the wind at its speed, [draft]: `wind`)
                    Kind::Engine { .. } if crate::wind::is_bearing(m) => self.mill_now(k),
                    Kind::Engine { .. } if engine::power::MACHINES.of(m).is_some() => Now::Engine { steam: self.elec.share(k) as f64 },
                    // (a geothermal well head's, the heat its rock gave over its full, [draft])
                    Kind::Engine { .. } if crate::instruments::is_well(m) => Now::Engine { steam: self.well_steam(k) },
                    Kind::Engine { .. } => Now::Engine { steam: self.steam_share(k).unwrap_or_else(|| RECIPES.furnace(m).is_some_and(|d| self.furnaces.get(&k).is_some_and(|f| f.working(d, &RECIPES))) as u8 as f64) },
                    // (told to stand still by a signal: the line turns on without it)
                    Kind::Load { .. } if self.told_to_wait(k) => Now::Load { share: 0.0 },
                    Kind::Load { speed, .. } => {
                        let share = match RECIPES.furnace(m) {
                            Some(d) => self.furnaces.get(&k).is_some_and(|f| f.wants(d, &RECIPES).is_some()) as u8 as f64,
                            None if self.blows(b, m) || self.pumps_now(b) || self.drills_now(b) || self.bores_now(b) => 1.0,
                            // a dynamo: the share of its power its network asks for (ADR 0438); turned past its full rate it takes only
                            // the power it gives, its torque falling as it speeds up (its speed a tick old)
                            None => self.elec.asked(k) * (speed / self.shafts.speed.get(&k).copied().unwrap_or(0.0)).min(1.0),
                        };
                        Now::Load { share }
                    }
                };
                parts.push((p, now, r));
                keys.push(k);
            }
            if parts.iter().any(|(p, now, _)| matches!(now, Now::Load { share } if *share > 0.0) || p.kind == Kind::Rail) {
                self.shafts.busy.extend(net.iter().filter(|(b, _)| SHAFTS.of(self.world.block(*b)).is_some_and(|p| matches!(p.kind, Kind::Engine { .. }))).map(|(b, _)| key(*b)));
            }
            // (the first part's ratio is 1)
            let w0 = net.first().and_then(|p| self.shafts.speed.get(&key(p.0))).copied().unwrap_or(0.0);
            let (w, l) = shaft::step(w0, &parts, self.dt);
            self.shafts.ledger.add(l);
            // each engine's share of the line's work by the drive it gave (a well on a boiler's line pays for its own only)
            let shares = shaft::shares(w0, w, &parts, &l, self.dt);
            for (i, (p, _, _)) in parts.iter().enumerate() {
                if matches!(p.kind, Kind::Engine { .. }) {
                    self.shafts.put.insert(keys[i], shares[i]);
                }
            }
            let was: Vec<(f64, u8)> = net.iter().map(|(b, r)| (*r, self.world.turning.get(b).copied().unwrap_or(0))).collect();
            changed.extend(shaft::levels(w, &was).into_iter().zip(net).zip(&was).filter(|((l, _), was)| *l != was.1).map(|((l, p), _)| (p.0, l)));
            for &(b, r) in net {
                let k = key(b);
                let w = w * r;
                self.shafts.speed.insert(k, w);
                if let Some(p) = SHAFTS.of(self.world.block(b)).filter(|p| matches!(p.kind, Kind::Load { .. })).filter(|_| !self.told_to_wait(k)) {
                    self.shafts.drives.insert(k, shaft::rate(p, w) as f32);
                }
            }
        }
        self.shafts.nets = if stale { None } else { Some(nets) };
        // the parts whose pace changed, set turning or standing too, to everyone
        // (an electric machine at work is told as one, at its clip's own pace: one drawing, a pump pumping down too, [draft])
        changed.extend(self.world.turning.keys().filter(|b| !self.shafts.speed.contains_key(&key(**b)) && self.elec.share(key(**b)) == 0.0 && !self.cool.drawn.get(&key(**b)).is_some_and(|d| *d > 0.0)).map(|b| (*b, 0)));
        let drawing: BTreeSet<PileKey> = self.elec.working().chain(self.drawing()).collect();
        // (a belt at the pace its power's share gives it, ADR 0559)
        let paced = drawing.into_iter().filter(|k| !self.shafts.speed.contains_key(k)).map(|k| (unkey(k), if engine::belt::runs(self.world.block(unkey(k))).is_some() { engine::belt::level(self.elec.share(k), self.world.turning.get(&unkey(k)).copied().unwrap_or(0), engine::belt::quick(&self.world, unkey(k))) } else { shaft::LEVEL1 }));
        changed.extend(paced.filter(|(b, l)| self.world.turning.get(b).copied().unwrap_or(0) != *l));
        if !changed.is_empty() {
            changed.sort_unstable_by_key(|c| key(c.0));
            for &(b, l) in &changed {
                if l > 0 {
                    self.world.turning.insert(b, l);
                } else {
                    self.world.turning.remove(&b);
                }
            }
            for c in &self.clients {
                c.link.send(ToClient::Turning(changed.clone()));
            }
        }
    }

    /// The parts turning now: what a joining client is told.
    pub(super) fn turning(&self) -> Vec<(Block, u8)> {
        self.world.turning.iter().map(|(b, l)| (*b, *l)).collect()
    }

    /// The speed the part at `at` turns at, rad/s (0 where none does).
    pub fn shaft_speed(&self, at: Block) -> f64 {
        self.shafts.speed.get(&key(at)).copied().unwrap_or(0.0)
    }

    /// Every step's work summed.
    pub fn shaft_ledger(&self) -> shaft::Ledger {
        self.shafts.ledger
    }

    /// The steam carried on players' backs (ADR 0402): a jetpack that pushed and a grapple gun that held since are told ten times a second (`Event::Jet`, `Event::Hook`), and a
    /// tank worn beside a boiler with steam up fills in `FILL_S`, a whole one for a tenth of a bucket of the boiler's water.
    pub(super) fn steam_gear(&mut self) {
        if self.tick.is_multiple_of(2) {
            let jetted = self.clients.iter_mut().filter_map(|c| std::mem::take(&mut c.jetted).then_some(c.player.id));
            self.events.extend(jetted.map(|by| Event::Jet { by }));
            let hooked = self.clients.iter_mut().filter_map(|c| c.hooked.take().map(|at| Event::Hook { at, by: c.player.id }));
            self.events.extend(hooked);
        }
        const EVERY: u64 = 5;
        if !self.tick.is_multiple_of(EVERY) {
            return;
        }
        let share = EVERY as f64 / TICK_HZ / FILL_S;
        let wants = |c: &Client| !c.spectator && c.vitals.dead.is_none() && items::steam_worn(&c.slots).is_some_and(|s| s.1 < 1.0);
        if !self.clients.iter().any(wants) {
            return;
        }
        // the boilers with steam up, once: few, among all the fires
        let steams = |k: &PileKey, f: &engine::furnace::Furnace| {
            let m = self.world.block(unkey(*k));
            f.burning() && SHAFTS.of(m).is_some_and(|p| matches!(p.kind, Kind::Engine { .. })) && (self.boils_now(*k) || RECIPES.furnace(m).is_some_and(|d| f.working(d, &RECIPES)))
        };
        let reach = |b: Block| if engine::boiler::formed(self.world.block(b)) { FILL_REACH_BIG } else { FILL_REACH };
        let boilers: Vec<(PileKey, usize, DVec3, f64)> = self.furnaces.iter().filter(|(k, f)| steams(k, f)).map(|(k, _)| (*k, unkey(*k).body as usize, self.world.block_centre(engine::multiblocks::middle(&self.world, unkey(*k)).unwrap_or(unkey(*k))), reach(unkey(*k)))).collect();
        for c in self.clients.iter_mut().filter(|c| wants(c)) {
            let body = self.world.frame_at(c.phys.pos);
            let Some((k, ..)) = boilers.iter().find(|(_, b, p, reach)| *b == body && p.distance(c.phys.pos) <= *reach) else { continue };
            // (a steel boiler's out of the first of its inlets that holds the whole take; none, no fill, ADR 0430)
            if engine::boiler::formed(self.world.block(unkey(*k))) {
                let take = (engine::liquid::U as f64 * 0.1 * share) as i64;
                let Some(i) = engine::boiler::inlets(&self.world, unkey(*k)).into_iter().find(|i| self.pipes.net.water(*i).unwrap_or(0) >= take) else { continue };
                self.pipes.net.add(i, -take);
                self.removed += take;
                c.inv_dirty |= items::use_steam(&mut c.slots, -share);
                continue;
            }
            // (a bucket `/give` made holds no counted units and gives them free, as it boils free)
            let Some(w) = self.furnaces.get_mut(k).and_then(|f| f.slots.iter_mut().flatten().find(|s| ITEMS.get(s.item).is_some_and(|d| d.full.is_some()))) else { continue };
            // (its last unit is the boiler's own: at none it would count as one `/give` made)
            let take = ((engine::liquid::U as f64 * 0.1 * share) as u64).min(w.payload.saturating_sub(1));
            w.payload -= take;
            self.removed += take as i64;
            c.inv_dirty |= items::use_steam(&mut c.slots, -share);
        }
    }
}
