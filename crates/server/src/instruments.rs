//! Server: the air and the rock worked ([draft], `engine::instruments`): the weather station's samples and reading, the drill head's
//! bore and the geothermal well head's draw on the rock (the heat each cube of rock has lost, kept beside the save in `<save>.works`), the
//! air liquefier's tanks filled from the body's whole air (`atmos`), and the cold liquids boiling off in buckets, by their heat leak.
use super::*;
use engine::instruments::{self as ins, Panel};
use engine::liquid::U;
use glam::IVec3;

/// How deep a drill head bores at most, m, and the seconds a metre takes at its full rate (taste: 512 m in some 13 minutes).
pub(super) const DEEPEST: i32 = 512;
const BORE_S: f32 = 1.5;

/// What `<save>.works` holds: the heat each cube of rock has lost to wells, J, and each liquefier's tanks, units.
pub(super) type WorksFile = (Vec<(PileKey, f64)>, Vec<(PileKey, [f64; 3])>);

#[derive(Default)]
pub(super) struct Instruments {
    /// Every weather station, drill head, well head and air liquefier, by its cell, with its block, found from the edits as the pipes are.
    at: BTreeMap<PileKey, u16>,
    /// Each station's samples, oldest first, every `ins::SAMPLE_S`: its pressure, Pa, and the rain, mm an hour (not saved).
    samples: BTreeMap<PileKey, std::collections::VecDeque<(f32, f32)>>,
    /// Each drill head's seconds on its next metre.
    secs: BTreeMap<PileKey, f32>,
    /// Each well head's last second: the heat its steam could carry (its shaft's torque), W, the share of the water it needed its pipes
    /// gave, and the heat it drew for the work its shaft took, W.
    wells: BTreeMap<PileKey, (f64, f64, f64)>,
    /// The heat taken from the rock by wells, J, by the cube of `ins::REACH` m its key's cell is the corner of (saved).
    pub(super) taken: BTreeMap<PileKey, f64>,
    /// Each liquefier's tanks: liquid nitrogen, oxygen and argon, units (saved).
    pub(super) tanks: BTreeMap<PileKey, [f64; 3]>,
    /// The kilograms of each gas (n2, o2, ar) the liquefiers took from the air, and those boiled back into it, ever (not saved): what the
    /// tests weigh.
    pub(super) liquefied: [f64; 3],
    pub(super) boiled_off: [f64; 3],
    /// The heat the rock around has given back to worked cubes, J, ever (not saved).
    pub(super) back: f64,
    /// A test's rock heat under every bore, C, in place of the world's.
    #[cfg(test)]
    pub(super) rock: Option<f64>,
}

/// Which instrument block `m` is, by its name.
fn kind(m: u16) -> Option<&'static str> {
    // (the well head's turned twin is the well head)
    let name = BLOCKS.get(m)?.name.as_str();
    let name = name.strip_suffix(" 1").unwrap_or(name);
    ["weather station", "drill head", "well head", "air liquefier"].into_iter().find(|n| *n == name)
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

impl Server {
    /// The instruments the edits put down or took away (`changed`, or a save's edits): a liquefier taken away lets what it held boil back
    /// into the air.
    pub(super) fn note_instruments(&mut self, changed: &[(Block, u16)]) {
        for &(b, m) in changed {
            let k = key(b);
            if kind(m).is_some() {
                self.ins.at.insert(k, m);
            } else if self.ins.at.remove(&k).is_some() {
                self.ins.samples.remove(&k);
                self.ins.secs.remove(&k);
                self.ins.wells.remove(&k);
                if let Some(t) = self.ins.tanks.remove(&k) {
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
        if let Some(a) = self.atmos_mut(body as usize) {
            a.add(s, kg);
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

    /// Whether the drill head at `b` has rock to bore under its well: not past `DEEPEST`, its bottom's rock not yet hot enough for a
    /// well's full heat, and under it rock (solid, nothing built, no liquid, over the world's floor).
    pub(super) fn bores_now(&self, b: Block) -> bool {
        if kind(self.world.block(b)) != Some("drill head") {
            return false;
        }
        let depth = self.bore(b);
        let c = Block { pos: b.pos - IVec3::Z * (depth + 1), ..b };
        if depth >= DEEPEST || c.pos.z < 0 || self.world.closed_floor(c) || (depth > 0 && self.rock(b, depth).0 >= ins::FULL_AT) {
            return false;
        }
        let m = self.world.block(c);
        BLOCKS.get(m).is_some_and(|d| d.solid && d.hardness > 0.0) && !self.built(c) && self.world.fluid_surface(self.world.block_centre(c)).is_none()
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
        if self.tick % TICK_HZ as u64 != 0 || (self.ins.at.is_empty() && self.ins.tanks.is_empty() && self.ins.taken.is_empty()) && !self.cold_anywhere() {
            return;
        }
        // the rock around warms each worked cube back by conduction
        for t in self.ins.taken.values_mut() {
            let now = ins::recovered(*t, 1.0);
            self.ins.back += *t - now;
            *t = now;
        }
        self.ins.taken.retain(|_, t| *t > 1.0);
        let casing = BLOCKS.id("well casing");
        let sample = self.tick % (ins::SAMPLE_S as u64 * TICK_HZ as u64) == 0;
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
                    *secs += rate;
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
                    // the heat the work its shaft took at the last step costs, at a steel boiler's 300 kW of heat for its best 3 kW of
                    // shaft (its torque times its speed over 4), no more than its rock gives: a well with nothing on its shaft draws
                    // only its friction's
                    let best = engine::shaft::SHAFTS.of(m).map_or(1.0, |p| match p.kind { engine::shaft::Kind::Engine { torque, speed } => torque * speed / 4.0, _ => 1.0 });
                    let want = (ins::FULL_W * self.shafts.put.get(&k).copied().unwrap_or(0.0) / best).min(q);
                    // water by pipe on its faces, what boils at that heat (`pipes::BOILS` units a second at 300 kW)
                    let need = (super::pipes::BOILS as f64 * want / ins::FULL_W).round() as i64;
                    let mut took = 0;
                    for d in super::pipes::FACES {
                        let c = Block { pos: b.pos + d, ..b };
                        let n = self.pipes.net.units(c).unwrap_or(0).min(need - took);
                        if n > 0 {
                            self.pipes.net.add(c, -n);
                            took += n;
                        }
                    }
                    let wet = super::pipes::FACES.iter().any(|d| self.pipes.net.units(Block { pos: b.pos + *d, ..b }).is_some_and(|n| n > 0));
                    let water = if need > 0 { took as f64 / need as f64 } else { wet as u8 as f64 };
                    let used = want * water;
                    if used > 0.0 {
                        let cube = self.bottom(b, depth).2;
                        *self.ins.taken.entry(cube).or_default() += used;
                    }
                    // its steam goes to the shaft and then the air, as the steel boiler's (ADR 0430)
                    self.book_steam(took);
                    self.ins.wells.insert(k, (q * water, water, used));
                }
                Some("air liquefier") => {
                    let share = self.elec.share(k) as f64;
                    let gases = self.atmos_mut(b.body as usize).map(|a| a.gases());
                    let (Some(g), true) = (gases, share > 0.0 && self.liquefies(b)) else { continue };
                    let fluids = engine::fluids::FLUIDS.now();
                    let kinds = liquids();
                    let rho = kinds.map(|k| k.map_or(1000.0, |k| fluids.get(k).density as f64));
                    let v = ins::split(g.mix, ins::LIQUID_A_MIN / 60.0 * share, rho);
                    let t = self.ins.tanks.entry(k).or_default();
                    let mut kg = [0.0; 3];
                    for s in 0..3 {
                        let units = (v[s] * U as f64).min(ins::TANK as f64 - t[s]).max(0.0);
                        t[s] += units;
                        kg[s] = units / U as f64 * rho[s];
                    }
                    // the air it liquefied is gone from the planet's air
                    if let Some(a) = self.atmos_mut(b.body as usize) {
                        for s in 0..3 {
                            a.add(s, -kg[s]);
                        }
                    }
                    (0..3).for_each(|s| self.ins.liquefied[s] += kg[s]);
                }
                _ => {}
            }
        }
        self.boil_off();
    }

    /// Whether any player or chest holds a bucket of a cold liquid (one that boils under 0 C).
    fn cold_anywhere(&self) -> bool {
        self.clients.iter().flat_map(|c| c.slots.iter()).chain(self.chests.values().flatten()).any(|s| s.is_some_and(|s| cold(s).is_some()))
    }

    /// A second of every bucket of a cold liquid boiling off: in a player's hands and pack by the air there, in a chest by the air at it, in
    /// a fridge by the fridge's cabinet's leak shared by its buckets of liquid nitrogen (which keep it cold: it draws nothing while it holds
    /// them, `fridge_cold`). What boils off goes back into the air.
    fn boil_off(&mut self) {
        let fridge = BLOCKS.id("fridge");
        let step = self.tick / TICK_HZ as u64;
        let air = |s: &Server, p: DVec3| super::tick::felt_live(&s.world, s.weather.as_ref(), p).unwrap_or(engine::liquid::AMBIENT as f64);
        let mut back: Vec<(u16, usize, f64)> = Vec::new();
        for i in 0..self.clients.len() {
            let (pos, body) = (self.clients[i].phys.pos, self.world.block_at(self.clients[i].phys.pos).body);
            let t = air(self, pos);
            let mut dirty = false;
            for s in self.clients[i].slots.iter_mut() {
                if let Some((g, left)) = s.as_mut().and_then(|st| boil(st, step, |b| ins::BUCKET_W_K * (t - b))) {
                    back.push((body, g, left));
                    dirty = true;
                }
            }
            self.clients[i].inv_dirty |= dirty;
        }
        for k in self.chests.keys().copied().collect::<Vec<_>>() {
            let b = unkey(k);
            let in_fridge = self.world.block(b) == fridge;
            let n2 = liquids()[0];
            let held = self.chests[&k].iter().filter(|s| s.is_some_and(|s| cold(s).is_some_and(|c| Some(c.0) == n2))).count().max(1) as f64;
            let t = air(self, self.world.block_centre(b));
            for s in self.chests.get_mut(&k).unwrap().iter_mut() {
                let leak = |boil_c: f64| if in_fridge { ins::FRIDGE_W / held } else { ins::BUCKET_W_K * (t - boil_c) };
                if let Some((g, left)) = s.as_mut().and_then(|st| boil(st, step, leak)) {
                    back.push((b.body, g, left));
                }
            }
        }
        for (body, s, units) in back {
            self.boil_back(body, s, units);
        }
    }

    /// Whether the fridge at `b` holds a bucket of liquid nitrogen: it keeps it cold and the fridge draws nothing.
    pub(super) fn fridge_cold(&self, b: Block) -> bool {
        let n2 = liquids()[0];
        self.chests.get(&key(b)).is_some_and(|v| v.iter().any(|s| s.is_some_and(|s| cold(s).is_some_and(|c| Some(c.0) == n2))))
    }

    /// The weather station at `b`'s reading of the air grid, or why it has none (no live air there).
    fn station(&self, b: Block) -> Result<ins::Station, String> {
        let (Some(w), Some(gases)) = (self.weather.as_ref().filter(|_| b.body == 0), self.world.gases.first().copied().flatten()) else {
            return Err("No weather to read here.".into());
        };
        let pos = self.world.block_centre(b);
        let b0 = &self.world.bodies[0];
        let d = (pos - b0.centre).normalize();
        let over = b0.over_sea(pos).unwrap_or(0.0);
        let here = w.here(d, over);
        let g = self.world.gravity(pos).length();
        let pa = engine::liquid::phases::pressure(&gases, over, here.temp as f64, g) as f32 + w.low(d);
        let (trend, rain_hour) = ins::trend(&self.ins.samples.get(&key(b)).map_or_else(Vec::new, |q| q.iter().copied().collect::<Vec<_>>()));
        Ok(ins::Station { temp: here.temp, pa, trend, wind: here.wind, rain: here.rain, rain_hour, smog: w.tau(w.column(d)) })
    }

    /// The panel of the instrument at `b` (its own, or as a Compute Box's screen shows it), or why it has none; None for any other block.
    pub(super) fn panel(&self, b: Block) -> Option<Result<Panel, String>> {
        let k = key(b);
        Some(match kind(self.world.block(b))? {
            // (a station reads by wire, as the screen: dark without power)
            "weather station" if self.elec.share(k) <= 0.0 => Err("The weather station is dark: it needs power by wire.".into()),
            "weather station" => self.station(b).map(Panel::Station),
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

    /// Client i uses the air liquefier at `at` with an empty bucket in hand: filled from its fullest tank (a bucket's worth at most), at the
    /// liquid's boiling point. Whether it was.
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
    pub(super) fn works_file(&self) -> WorksFile {
        (self.ins.taken.iter().map(|(k, j)| (*k, *j)).collect(), self.ins.tanks.iter().map(|(k, t)| (*k, *t)).collect())
    }
}

/// A bucket of a cold liquid (one of the liquefier's): its tank's index and the units it holds; None for anything else.
fn cold(st: Stack) -> Option<(u8, usize, i64)> {
    let (kind, units, _) = ITEMS.held_fluid(st)?;
    let s = liquids().iter().position(|k| *k == Some(kind))?;
    Some((kind, s, units))
}

/// A second of the bucket `st` boiling off by the heat `leak` (W, of its liquid's boiling point, C) lets in: its units less what boiled,
/// empty when none is left; returns its gas's index and the units boiled, if any.
fn boil(st: &mut Stack, step: u64, leak: impl Fn(f64) -> f64) -> Option<(usize, f64)> {
    let (kind, s, units) = cold(*st)?;
    let f = engine::fluids::FLUIDS.now();
    let row = f.get(kind);
    let at = row.boil.as_ref().map_or(-190.0, |b| b.at as f64);
    let vaporise = row.heat.as_ref().map_or(200_000.0, |h| h.vaporise as f64);
    let n = ins::boiled(units, leak(at), step, vaporise, row.density as f64);
    if n <= 0 {
        return None;
    }
    let left = units - n;
    let heat = row.heat.as_ref().map_or(at as f32, |h| h.pour);
    st.payload = if left > 0 { engine::items::bucket_payload(kind, left, heat) } else { 0 };
    Some((s, n as f64))
}
