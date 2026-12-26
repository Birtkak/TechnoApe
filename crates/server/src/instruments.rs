//! Server: the air and the rock worked ([draft], `engine::instruments`): the weather station's samples and reading, the drill head's
//! bore and the geothermal well head's draw on the rock (the heat each cube of rock has lost, kept beside the save in `<save>.works`), the
//! air liquefier's tanks filled from the body's whole air (`atmos`), and the cold liquids boiling off in buckets, by their heat leak.
use super::*;
use engine::factory::Why;
use engine::instruments::{self as ins, Panel};
use engine::liquid::U;
use glam::IVec3;

/// How deep a drill head bores at most, m, and the seconds a metre takes at its full rate (taste: 512 m in some 13 minutes).
pub(super) const DEEPEST: i32 = ins::DEEPEST;
pub(super) const BORE_S: f32 = 1.5;


#[derive(Default)]
pub(super) struct Instruments {
    /// Every weather station, drill head, well head and air liquefier, by its cell, with its block, found from the edits as the pipes are.
    at: BTreeMap<PileKey, u16>,
    /// Each station's samples, oldest first, every `ins::SAMPLE_S`: its pressure, Pa, and the rain, mm an hour (not saved).
    samples: BTreeMap<PileKey, std::collections::VecDeque<(f32, f32)>>,
    /// Each drill head's seconds on its next metre.
    pub(super) secs: BTreeMap<PileKey, f32>,
    /// Each well head's last second: the heat its steam could carry (its shaft's torque), W, the share of the water it needed its pipes
    /// gave, and the heat it drew for the work its shaft took, W.
    wells: BTreeMap<PileKey, (f64, f64, f64)>,
    /// The heat taken from the rock by wells, J, by the cube of `ins::REACH` m its key's cell is the corner of (saved).
    pub(super) taken: BTreeMap<PileKey, f64>,
    /// Each liquefier's tanks: liquid nitrogen, oxygen and argon, units (saved).
    pub(super) tanks: BTreeMap<PileKey, [f64; 3]>,
    /// Kg of each gas (n2, o2, ar) liquefiers took from the air and returned, ever (not saved); for the tests.
    pub(super) liquefied: [f64; 3],
    pub(super) boiled_off: [f64; 3],
    /// The heat the rock around has given back to worked cubes, J, ever (not saved).
    pub(super) back: f64,
    /// The kilograms of each gas boiled off on a body with no air: lost to space, counted (not saved).
    pub(super) to_space: [f64; 3],
    /// The world's clock at the last step, s: a time warp's long step warms the rock and boils the buckets its whole stretch.
    t: Option<f64>,
    /// A test's rock heat under every bore, C, in place of the world's.
    #[cfg(test)]
    pub(super) rock: Option<f64>,
}

/// Which instrument block `m` is, by its name.
fn kind(m: u16) -> Option<&'static str> {
    // (the well head's turned twin is the well head)
    let name = BLOCKS.get(m)?.name.as_str();
    let name = name.strip_suffix(" 1").unwrap_or(name);
    ["weather station", "drill head", "well head", "air liquefier", "oil derrick"].into_iter().find(|n| *n == name)
}

/// Whether `m` is a well head: an engine whose steam is its well's (`server::shafts`).
pub(super) fn is_well(m: u16) -> bool {
    kind(m) == Some("well head")
}

/// Whether `m` is an air liquefier: a `use` that draws while a tank has room (`server::power`).
pub(super) fn is_liquefier(m: u16) -> bool {
    kind(m) == Some("air liquefier")
}

pub(super) fn is_station(m: u16) -> bool {
    kind(m) == Some("weather station")
}

/// The liquefier's fluids' kinds, in its tanks' order.
fn liquids() -> [Option<u8>; 3] {
    let f = engine::fluids::FLUIDS.now();
    ins::LIQUIDS.map(|n| f.kind(n))
}

/// The seconds a piece of heavy ice takes to melt off its stack.
const MELT_S: u64 = 10;

impl Server {
    /// Works a save held [draft]: well rock and tanks kept after `note_instruments`; stale tanks dropped.
    pub(super) fn restore_works(&mut self, edits: &[(Block, u16)], works: &crate::save::Works) {
        self.note_instruments(edits);
        self.note_fabs(edits);
        self.ins.taken = works.0.iter().copied().collect();
        self.ins.tanks = works.1.iter().copied().filter(|(k, _)| self.ins.at.get(k).is_some_and(|m| is_liquefier(*m) || crate::oil::is_derrick(*m))).collect();
    }

    /// Instruments the edits add or remove (`changed`, a save's edits); a removed liquefier boils its gas back.
    pub(super) fn note_instruments(&mut self, changed: &[(Block, u16)]) {
        for &(b, m) in changed {
            let k = key(b);
            if kind(m).is_some() {
                self.ins.at.insert(k, m);
            } else if let Some(was) = self.ins.at.remove(&k) {
                self.ins.samples.remove(&k);
                self.ins.secs.remove(&k);
                self.ins.wells.remove(&k);
                // (a derrick taken away pours its crude out where it stood, [draft]; liquid air boils back into the air)
                if crate::oil::is_derrick(was) {
                    self.derrick_gone(b);
                } else if !is_liquefier(was) {
                    self.ins.tanks.remove(&k);
                } else if let Some(t) = self.ins.tanks.remove(&k) {
                    for s in 0..3 {
                        self.boil_back(b.body, s, t[s]);
                    }
                }
            }
        }
    }

    /// `units` of the liquefier's liquid `s` (n2, o2, ar) boiled back into body's air.
    fn boil_back(&mut self, body: u16, s: usize, units: f64) {
        let Some(kind) = liquids()[s] else { return };
        let kg = units / U as f64 * engine::fluids::FLUIDS.now().get(kind).density as f64;
        // (a body with no air: lost to space, counted)
        match self.atmos_mut(body as usize) {
            Some(a) => a.add(s, kg),
            None => self.ins.to_space[s] += kg,
        }
        self.ins.boiled_off[s] += kg;
    }

    /// The cells of the bore under the drill head or well head at `b`: the `well casing` straight down, `DEEPEST` at most.
    pub(super) fn bore(&self, b: Block) -> i32 {
        let casing = BLOCKS.id("well casing");
        (1..=DEEPEST).take_while(|k| self.world.block(Block { pos: b.pos - IVec3::Z * *k, ..b }) == casing).count() as i32
    }

    /// The rock under the bore of `depth` at `b`: its cell, its heat before any well drew on it, C, and its cube's key.
    fn bottom(&self, b: Block, depth: i32) -> (Block, f64, PileKey) {
        let c = Block { pos: b.pos - IVec3::Z * (depth + 1), ..b };
        let rest = self.world.bodies[c.body as usize].rest_heat(c.face, c.pos.x, c.pos.y, c.pos.z as f64 + 0.5) as f64;
        #[cfg(test)]
        let rest = self.ins.rock.unwrap_or(rest);
        let corner = Block { pos: c.pos.div_euclid(IVec3::splat(ins::REACH)) * ins::REACH, ..c };
        (c, rest, key(corner))
    }

    /// The rock's heat under the bore at `b` now, C: its rest less what the wells took from its cube.
    fn rock(&self, b: Block, depth: i32) -> (f64, f64) {
        let (_, rest, cube) = self.bottom(b, depth);
        (ins::rock_now(rest, self.ins.taken.get(&cube).copied().unwrap_or(0.0)), rest)
    }

    /// Whether the drill head at `b` can bore: not past `DEEPEST`, not hot enough yet, solid unbuilt rock below.
    pub(super) fn bores_now(&self, b: Block) -> bool {
        // (an oil derrick bores as a drill head does, to oil rather than to hot rock, [draft])
        let derrick = crate::oil::is_derrick(self.world.block(b));
        if kind(self.world.block(b)) != Some("drill head") && !derrick {
            return false;
        }
        let depth = self.bore(b);
        let c = Block { pos: b.pos - IVec3::Z * (depth + 1), ..b };
        if depth >= DEEPEST || c.pos.z < 0 || self.world.closed_floor(c) || (!derrick && depth > 0 && self.rock(b, depth).0 >= ins::FULL_AT) {
            return false;
        }
        let m = self.world.block(c);
        BLOCKS.get(m).is_some_and(|d| d.solid && d.hardness > 0.0) && !self.built(c) && self.world.fluid_surface(self.world.block_centre(c)).is_none()
    }

    /// What the well under the well head or the drill head at `b` lacks: its bore, its heat, its water; a drill head's, that it is done or that nothing is
    /// left to bore. None for any other block.
    pub(super) fn well_lacks(&self, b: Block) -> Option<Why> {
        let head = kind(self.world.block(b)).filter(|n| ["well head", "drill head"].contains(n))?;
        let depth = self.bore(b);
        let rock = if depth > 0 { self.rock(b, depth).0 } else { 0.0 };
        match () {
            _ if head == "drill head" && self.bores_now(b) => None,
            _ if head == "drill head" => Some(if rock >= ins::FULL_AT { Why::Bored } else { Why::Done }),
            _ if depth == 0 => Some(Why::NoBore),
            _ if rock <= ins::BOIL_C => Some(Why::CoolRock),
            _ => self.ins.wells.get(&key(b)).is_some_and(|w| w.1 <= 0.0).then_some(Why::NoWater),
        }
    }

    /// The steam share the well head at cell k gives its shaft: the heat it drew over its full heat.
    pub(super) fn well_steam(&self, k: PileKey) -> f64 {
        self.ins.wells.get(&k).map_or(0.0, |w| w.0 / ins::FULL_W)
    }

    /// Whether the air liquefier at `b` has a tank with room: it draws only then.
    pub(super) fn liquefies(&self, b: Block) -> bool {
        self.ins.tanks.get(&key(b)).is_none_or(|t| t.iter().any(|&u| u < ins::TANK as f64))
    }

    /// Once a second: the stations sample, the drill heads bore, the wells draw on the rock and the liquefiers on the air; and the cold
    /// liquids in buckets boil off. A metre bored is this tick's edit.
    pub(super) fn instruments(&mut self, changed: &mut Vec<(Block, u16)>) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        // (the clock kept while idle, so a cold bucket given after a quiet stretch boils a second's worth, not the stretch's)
        if self.ins.at.is_empty() && self.ins.tanks.is_empty() && self.ins.taken.is_empty() && !self.cold_anywhere() {
            self.ins.t = Some(self.world.time);
            return;
        }
        // the world's seconds since the last step (a time warp's many), and the real seconds of machines' work in it: as the power's
        // `real`, a warp does not hurry the machines
        let now = self.world.time;
        let dt = self.ins.t.map_or(1.0, |t| (now - t).max(0.0));
        self.ins.t = Some(now);
        let work_s = TICK_HZ * self.dt;
        // the rock around warms each worked cube back by conduction, over the world's time
        for t in self.ins.taken.values_mut() {
            let now = ins::recovered(*t, dt);
            self.ins.back += *t - now;
            *t = now;
        }
        self.ins.taken.retain(|_, t| *t > 1.0);
        let casing = BLOCKS.id("well casing");
        let sample = self.tick.is_multiple_of(ins::SAMPLE_S as u64 * TICK_HZ as u64);
        for (k, m) in self.ins.at.clone() {
            let b = unkey(k);
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            match kind(m) {
                Some("weather station") if sample => {
                    let Ok(s) = self.station(b) else { continue };
                    let q = self.ins.samples.entry(k).or_default();
                    q.push_back((s.pa, s.rain));
                    while q.len() > ins::SAMPLES {
                        q.pop_front();
                    }
                }
                Some("drill head") => {
                    let rate = self.shafts.drive(k);
                    if rate <= 0.0 || !self.bores_now(b) {
                        continue;
                    }
                    let secs = self.ins.secs.entry(k).or_default();
                    *secs += rate * work_s as f32;
                    if *secs >= BORE_S {
                        *secs = 0.0;
                        let c = Block { pos: b.pos - IVec3::Z * (self.bore(b) + 1), ..b };
                        self.world.set_block(c, casing);
                        changed.push((c, casing));
                    }
                }
                Some("well head") => {
                    let depth = self.bore(b);
                    let q = if depth > 0 { ins::draw(self.rock(b, depth).0) } else { 0.0 };
                    // Heat the shaft's work costs at the last step: 300 kW per 3 kW of shaft at a steel boiler (torque
                    // times speed over 4), capped by its rock; an empty shaft draws friction only.
                    let best = engine::shaft::SHAFTS.of(m).map_or(1.0, |p| match p.kind { engine::shaft::Kind::Engine { torque, speed } => torque * speed / 4.0, _ => 1.0 });
                    let want = (ins::FULL_W * self.shafts.put.get(&k).copied().unwrap_or(0.0) / best).min(q);
                    // water by pipe on its faces, what boils at that heat (`pipes::BOILS` units a second at 300 kW)
                    let need = (super::pipes::BOILS as f64 * want / ins::FULL_W * work_s).round() as i64;
                    let mut took = 0;
                    for d in super::pipes::FACES {
                        let c = Block { pos: b.pos + d, ..b };
                        let n = self.pipes.net.water(c).unwrap_or(0).min(need - took);
                        if n > 0 {
                            self.pipes.net.add(c, -n);
                            took += n;
                        }
                    }
                    let wet = super::pipes::FACES.iter().any(|d| self.pipes.net.water(Block { pos: b.pos + *d, ..b }).is_some_and(|n| n > 0));
                    let water = if need > 0 { took as f64 / need as f64 } else { wet as u8 as f64 };
                    let used = want * water;
                    if used > 0.0 {
                        let cube = self.bottom(b, depth).2;
                        *self.ins.taken.entry(cube).or_default() += used * work_s;
                    }
                    // its steam goes to the shaft and then the air, as the steel boiler's (ADR 0430)
                    self.book_steam(took);
                    self.ins.wells.insert(k, (q * water, water, used));
                }
                Some("oil derrick") => self.derrick(b, work_s, changed),
                Some("air liquefier") => {
                    let share = self.elec.share(k) as f64;
                    let gases = self.atmos_mut(b.body as usize).map(|a| a.gases());
                    let (Some(g), true) = (gases, share > 0.0 && self.liquefies(b)) else { continue };
                    let fluids = engine::fluids::FLUIDS.now();
                    let kinds = liquids();
                    let rho = kinds.map(|k| k.map_or(1000.0, |k| fluids.get(k).density as f64));
                    let v = ins::split(g.mix, ins::LIQUID_A_MIN / 60.0 * share * work_s, rho);
                    let room = self.ins.tanks.get(&k).copied().unwrap_or_default().map(|u| ins::TANK as f64 - u);
                    // the air it liquefies leaves the planet's air: no more than that air holds, and only what it took goes in its tanks
                    let Some(a) = self.atmos_mut(b.body as usize) else { continue };
                    let mut kg = [0.0; 3];
                    for s in 0..3 {
                        let want = (v[s] * U as f64).min(room[s]).max(0.0) / U as f64 * rho[s];
                        kg[s] = want.min(a.kg()[s].max(0.0));
                        a.add(s, -kg[s]);
                    }
                    let t = self.ins.tanks.entry(k).or_default();
                    for s in 0..3 {
                        t[s] += kg[s] / rho[s] * U as f64;
                        self.ins.liquefied[s] += kg[s];
                    }
                }
                _ => {}
            }
        }
        self.boil_off(now, dt);
    }

    /// Whether a cold-liquid bucket (boils under 0 C) is in any stack: slots, chest, pile, furnace, loose stack.
    fn cold_anywhere(&self) -> bool {
        let c = |s: &Slot| s.is_some_and(|s| cold(s).is_some());
        self.clients.iter().any(|p| p.slots.iter().any(c))
            || self.chests.values().any(|v| v.iter().any(c))
            || self.piles.values().any(|p| p.slots.iter().any(c))
            || self.furnaces.values().any(|f| f.slots.iter().any(c))
            || self.world.rigid.list.iter().any(|r| r.loose.as_ref().is_some_and(|l| cold(l.stack).is_some()))
            || self.world.belts.stacks().any(|s| cold(s).is_some())
    }

    /// `dt` s of the clock up to `t` for each boiling cold-liquid bucket: by the air where its stack is; in a fridge
    /// with liquid nitrogen, by the cabinet's leak shared among its nitrogen buckets (`fridge_cold`); else at the
    /// fridge's cold. Boiled-off liquid goes to air.
    fn boil_off(&mut self, t: f64, dt: f64) {
        let kinds = liquids();
        let has = |v: &[Slot]| v.iter().any(|s| s.is_some_and(|s| cold(s).is_some()));
        let air = |s: &Server, p: DVec3| super::tick::felt_live(&s.world, s.skies(), p).unwrap_or(engine::liquid::AMBIENT as f64);
        let open = |at: f64| move |b: f64| ins::BUCKET_W_K * (at - b);
        let mut back: Vec<(u16, usize, f64)> = Vec::new();
        for i in 0..self.clients.len() {
            if !has(&self.clients[i].slots) {
                continue;
            }
            let (pos, body) = (self.clients[i].phys.pos, self.world.block_at(self.clients[i].phys.pos).body);
            let leak = open(air(self, pos));
            let was = back.len();
            for s in self.clients[i].slots.iter_mut().flatten() {
                back.extend(boil(s, t, dt, leak).map(|(g, n)| (body, g, n)));
            }
            self.clients[i].inv_dirty |= back.len() > was;
        }
        let fridge = BLOCKS.id("fridge");
        for k in self.chests.iter().filter(|c| has(c.1)).map(|c| *c.0).collect::<Vec<_>>() {
            let b = unkey(k);
            let all = self.chests[&k].iter().filter(|s| s.is_some_and(|s| cold(s).is_some())).count();
            let n2 = self.chests[&k].iter().filter(|s| s.is_some_and(|s| cold(s).is_some_and(|c| Some(c.0) == kinds[0]))).count();
            let in_fridge = self.world.block(b) == fridge;
            let place = self.chest_place(b);
            let (at, body) = (air(self, place), self.world.block_at(place).body);
            for s in self.chests.get_mut(&k).unwrap().iter_mut().flatten() {
                let nitrogen = cold(*s).is_some_and(|c| Some(c.0) == kinds[0]);
                // In a fridge, the cabinet's leak is shared by liquid nitrogen if any, else by every cold bucket.
                let leak = |boil_c: f64| match (in_fridge, n2 > 0) {
                    (true, true) if nitrogen => ins::FRIDGE_W / n2 as f64,
                    (true, true) => 0.0,
                    (true, false) => ins::FRIDGE_W / all as f64,
                    _ => ins::BUCKET_W_K * (at - boil_c),
                };
                back.extend(boil(s, t, dt, leak).map(|(g, n)| (body, g, n)));
            }
        }
        for k in self.piles.iter().filter(|p| has(&p.1.slots)).map(|p| *p.0).collect::<Vec<_>>() {
            let b = unkey(k);
            let leak = open(air(self, self.world.block_centre(b)));
            for s in self.piles.get_mut(&k).unwrap().slots.iter_mut().flatten() {
                back.extend(boil(s, t, dt, leak).map(|(g, n)| (b.body, g, n)));
            }
        }
        // shortcut: a furnace's cold bucket boils by the air at it, not its fire's heat; by the fire when one is put in a lit one on purpose
        for k in self.furnaces.iter().filter(|f| has(&f.1.slots)).map(|f| *f.0).collect::<Vec<_>>() {
            let b = unkey(k);
            let leak = open(air(self, self.world.block_centre(b)));
            for s in self.furnaces.get_mut(&k).unwrap().slots.iter_mut().flatten() {
                back.extend(boil(s, t, dt, leak).map(|(g, n)| (b.body, g, n)));
            }
        }
        let loose: Vec<usize> = (0..self.world.rigid.list.len()).filter(|&i| self.world.rigid.list[i].loose.as_ref().is_some_and(|l| cold(l.stack).is_some())).collect();
        for i in loose {
            let pos = self.world.rigid.list[i].pos;
            let (leak, body) = (open(air(self, pos)), self.world.block_at(pos).body);
            if let Some(l) = self.world.rigid.list[i].loose.as_mut() {
                back.extend(boil(&mut l.stack, t, dt, leak).map(|(g, n)| (body, g, n)));
            }
        }
        for b in self.world.belts.cells.iter().filter(|c| c.1.iter().flatten().any(|i| cold(i.stack).is_some())).map(|c| *c.0).collect::<Vec<_>>() {
            let leak = open(air(self, self.world.block_centre(b)));
            for i in self.world.belts.cells.get_mut(&b).unwrap().iter_mut().flatten() {
                back.extend(boil(&mut i.stack, t, dt, leak).map(|(g, n)| (b.body, g, n)));
            }
        }
        for (body, s, units) in back {
            self.boil_back(body, s, units);
        }
    }

    /// Every `MELT_S`: a stack of heavy ice where it is over freezing loses a piece, its water run off ([draft]; the developer, 2026-12-24: Ganymede's
    /// puzzle). In a fridge with power or liquid nitrogen it keeps; the hold of a ship is warm, and has no fridge that works.
    /// shortcut: on belts, loose, in a machine and in a rocket's pod it keeps
    pub(super) fn melt_ice(&mut self) {
        if !self.tick.is_multiple_of(MELT_S * TICK_HZ as u64) {
            return;
        }
        static ICE: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("heavy ice"));
        let has = |v: &[Slot]| v.iter().flatten().any(|s| s.item == *ICE);
        let melt = |v: &mut [Slot]| {
            let mut n = 0;
            for slot in v.iter_mut().filter(|s| s.is_some_and(|s| s.item == *ICE)) {
                n += 1;
                *slot = slot.filter(|s| s.n > 1).map(|s| Stack { n: s.n - 1, ..s });
            }
            n
        };
        // (aboard a ship it is as warm as in her hold)
        let warm = |s: &Server, p: DVec3| super::dangers::aboard(&s.ships, &s.world, p).is_some() || s.air_c(s.world.block_at(p)) > 0.0;
        let mut gone = 0;
        for i in 0..self.clients.len() {
            if has(&self.clients[i].slots) && !self.clients[i].creative && warm(self, self.clients[i].phys.pos) {
                gone += melt(&mut self.clients[i].slots);
                self.clients[i].inv_dirty = true;
            }
        }
        let fridge = BLOCKS.id("fridge");
        // (a world no one is on stands still: its fridges can't be seen)
        for k in self.chests.iter().filter(|c| has(c.1) && self.world.loaded(unkey(*c.0).body as usize)).map(|c| *c.0).collect::<Vec<_>>() {
            let b = unkey(k);
            let kept = self.world.block(b) == fridge && (self.elec.cools(k) || self.fridge_cold(b));
            if !kept && self.air_c(b) > 0.0 {
                gone += melt(self.chests.get_mut(&k).unwrap());
            }
        }
        for k in self.piles.iter().filter(|p| has(&p.1.slots) && self.world.loaded(unkey(*p.0).body as usize)).map(|p| *p.0).collect::<Vec<_>>() {
            if self.air_c(unkey(k)) > 0.0 {
                gone += melt(&mut self.piles.get_mut(&k).unwrap().slots);
            }
        }
        gone += self.ships.iter_mut().flat_map(|s| s.chests.iter_mut()).map(|c| melt(&mut c.1)).sum::<i64>();
        if gone > 0 {
            *self.item_made.entry(*ICE).or_default() -= gone;
            *self.matter_out.entry("melted").or_default() += engine::recipes::mass(*ICE) * gone as f64;
        }
    }

    /// Whether the fridge at `b` holds liquid nitrogen (then it draws nothing; oxygen or argon alone don't).
    pub(super) fn fridge_cold(&self, b: Block) -> bool {
        let n2 = liquids()[0];
        self.chests.get(&key(b)).is_some_and(|v| v.iter().any(|s| s.is_some_and(|s| cold(s).is_some_and(|c| Some(c.0) == n2))))
    }

    /// The weather station at `b`'s reading of the air grid, or why it has none (no live air there).
    fn station(&self, b: Block) -> Result<ins::Station, String> {
        let (Some(w), Some(gases)) = (self.skies().of(b.body as usize), self.world.gases.get(b.body as usize).copied().flatten()) else {
            return Err("No weather to read here.".into());
        };
        let pos = self.world.block_centre(b);
        let b0 = &self.world.bodies[b.body as usize];
        let d = (pos - b0.centre).normalize();
        let over = b0.over_sea(pos).unwrap_or(0.0);
        let here = w.here(d, over);
        let g = self.world.gravity(pos).length();
        let left = engine::world::air_left((pos - b0.centre).length() - b0.radius) as f32;
        let pa = (engine::liquid::phases::pressure(&gases, over, here.temp as f64, g) as f32 + w.low(d)) * left;
        let (trend, rain_hour) = ins::trend(&self.ins.samples.get(&key(b)).map_or_else(Vec::new, |q| q.iter().copied().collect::<Vec<_>>()));
        let strikes = self.strikes.iter().filter(|s| s.1.distance(pos) <= ins::STRIKES_M).count() as u32;
        Ok(ins::Station { temp: here.temp, pa, trend, wind: here.wind, rain: here.rain, rain_hour, smog: w.tau(w.column(d)), strikes })
    }

    /// The panel of the instrument at `b` (its own, or as a Compute Box's screen shows it), or why it has none; None for any other block.
    pub(super) fn panel(&self, b: Block) -> Option<Result<Panel, String>> {
        if crate::space::is_control(self.world.block(b)) {
            return Some(self.control_panel(b));
        }
        let k = key(b);
        Some(match kind(self.world.block(b))? {
            // (a station reads by wire, as the screen: dark without power)
            "weather station" if self.elec.share(k) <= 0.0 => Err("The weather station is dark: it needs power by wire.".into()),
            "weather station" => self.station(b).map(Panel::Station),
            "oil derrick" => Err(self.derrick_panel(b)),
            "drill head" | "well head" => {
                let depth = self.bore(b);
                let (rock, rest) = if depth > 0 { self.rock(b, depth) } else { (f64::NAN, f64::NAN) };
                let (_, water, heat) = self.ins.wells.get(&k).copied().unwrap_or((0.0, 1.0, 0.0));
                let rock = if rock.is_finite() { rock } else { 0.0 };
                Ok(Panel::Well(ins::Well { depth, rock: rock as f32, rest: if rest.is_finite() { rest as f32 } else { 0.0 }, heat: heat as f32, water: water as f32, half_days: (depth > 0).then(|| ins::half_days(rest, rock, heat)).flatten().map(|d| d as f32) }))
            }
            _ => {
                let t = self.ins.tanks.get(&k).copied().unwrap_or_default();
                Ok(Panel::Liquefier(ins::Liquefier { share: self.elec.share(k), tanks: t.map(|u| (u as i64).clamp(0, ins::TANK)) }))
            }
        })
    }

    /// Client i fills an empty bucket in hand from the air liquefier at `at`'s fullest tank; whether it was.
    pub(super) fn fill_from_liquefier(&mut self, i: usize, at: Block) -> bool {
        if !is_liquefier(self.world.block(at)) {
            return false;
        }
        let hand = self.clients[i].hand as usize;
        let Some(st) = self.clients[i].slots[hand] else { return false };
        let Some(d) = ITEMS.get(st.item) else { return false };
        if d.melts.is_none() || ITEMS.held_fluid(st).is_some() || st.n != 1 {
            return false;
        }
        let Some(t) = self.ins.tanks.get_mut(&key(at)) else { return false };
        let Some(s) = (0..3).max_by(|&a, &b| t[a].total_cmp(&t[b])).filter(|&s| t[s] >= 1.0) else { return false };
        let Some(kind) = liquids()[s] else { return false };
        let units = (t[s] as i64).min(U);
        t[s] -= units as f64;
        let heat = engine::fluids::FLUIDS.now().get(kind).heat.as_ref().map_or(-190.0, |h| h.pour);
        self.clients[i].slots[hand] = Some(Stack { payload: engine::items::bucket_payload(kind, units, heat), ..st });
        self.clients[i].inv_dirty = true;
        true
    }

    /// What `<save>.works` holds.
    pub(super) fn works_file(&self) -> crate::save::Works {
        (self.ins.taken.iter().map(|(k, j)| (*k, *j)).collect(), self.ins.tanks.iter().map(|(k, t)| (*k, *t)).collect())
    }
}

/// A bucket of a cold liquid (one of the liquefier's): its tank's index and the units it holds; None for anything else.
fn cold(st: Stack) -> Option<(u8, usize, i64)> {
    // (most stacks hold no fluid: asked first, so a walk over every stack is cheap)
    if st.payload == 0 || engine::signs::is_text(&st) {
        return None;
    }
    let (kind, units, _) = ITEMS.held_fluid(st)?;
    let s = liquids().iter().position(|k| *k == Some(kind))?;
    Some((kind, s, units))
}

/// Bucket `st` boils a second off under heat `leak` (W, C): returns its gas index and units boiled, if any.
fn boil(st: &mut Stack, t: f64, dt: f64, leak: impl Fn(f64) -> f64) -> Option<(usize, f64)> {
    let (kind, s, units) = cold(*st)?;
    let f = engine::fluids::FLUIDS.now();
    let row = f.get(kind);
    let at = row.boil.as_ref().map_or(-190.0, |b| b.at as f64);
    let vaporise = row.heat.as_ref().map_or(200_000.0, |h| h.vaporise as f64);
    let n = ins::boiled(units, leak(at), t, dt, vaporise, row.density as f64);
    if n <= 0 {
        return None;
    }
    let left = units - n;
    let heat = row.heat.as_ref().map_or(at as f32, |h| h.pour);
    st.payload = if left > 0 { engine::items::bucket_payload(kind, left, heat) } else { 0 };
    Some((s, n as f64))
}
