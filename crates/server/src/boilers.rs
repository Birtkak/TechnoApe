//! Server: the multiblocks (ADR 0402, 0429; `engine::multiblocks`, the rows of data/multiblocks.toml) formed and parted as the edits
//! come; the steel boiler's pressure, its burst (`engine::boiler`) and its boiling of what its inlets hold (ADR 0430), and the pumps
//! that keep a portable boiler's bucket up.
use super::*;
use engine::{boiler, multiblocks};
use engine::furnace::{Furnace, IN, IN2, OUT};
use engine::liquid::U;
use engine::recipes::{FurnaceDef, RECIPES};
use engine::shaft::{Kind, SHAFTS};
use glam::IVec3;

/// How far a burst hurts, m, and the health it takes at the boiler, less further off.
const BLAST: f64 = 8.0;
const BLAST_HURTS: f64 = 24.0;
/// A pump at its full rate fills a bucket in this many seconds lifting water this many blocks (a one-cell pump of an older save no
/// further); an offshore pump's intake follows the water down to `DEPTH` under it, its rate falling as `LIFT` over the depth past `LIFT`
/// (its shaft's power the same, the water lifted less: [draft] offshore pump).
const PUMP_S: f64 = 30.0;
const LIFT: i32 = 8;
const DEPTH: i32 = 24;
/// The electric pump's rate, times the shaft pump's at its full share of power ([draft] electric pump).
const ELECTRIC: f64 = 4.0;

/// Whether `m` is the electric pump, a turn of it (not its intake).
pub(super) fn electric_pump(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("electric pump"));
    BLOCKS.get(m).is_some_and(|d| d.upright() == *ID)
}

/// Whether `m` is a pump that draws from the water under its intake, by shaft or by wire, a turn of it.
pub(super) fn is_water_pump(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("pump"));
    electric_pump(m) || BLOCKS.get(m).is_some_and(|d| d.upright() == *ID)
}

#[derive(Default)]
pub(super) struct Boilers {
    /// Every multiblock's heart, placed or formed, by its cell, found as the crops are.
    pub(super) hearts: BTreeSet<PileKey>,
    /// Those whose pressure burst them in the last step: broken at the next tick's edits.
    burst: Vec<Block>,
    /// The pumps that had water to lift and a boiler or a pipe to fill at their last look, once a second.
    pumping: BTreeSet<PileKey>,
    /// Each formed steel boiler's last second (ADR 0430): the units it boiled out of its inlets, those its fire could have, and those
    /// of what it boiled no pipe on its wall took (`steam_up`): its shaft's steam.
    pub(super) boiled: BTreeMap<PileKey, (i64, i64, i64)>,
    /// Each one's water and demand, percent of its full power, as everyone was last told it (`ToClient::Boilers`).
    told: BTreeMap<PileKey, (u8, u8)>,
}

impl Server {
    /// The boilers, pipes and tanks that burst last tick broken: before the tick's edits wake what lay, hung or stood on them.
    pub(super) fn bursts(&mut self, changed: &mut Vec<(Block, u16)>) {
        for b in std::mem::take(&mut self.boilers.burst) {
            self.burst(b, changed);
        }
        for b in std::mem::take(&mut self.pipes.burst) {
            self.pipe_burst(b, changed);
        }
    }

    /// Every multiblock an edit of this tick (`changed`) touched made or parted (`multiblocks::settle`), its blocks edits of this tick too.
    pub(super) fn boilers(&mut self, changed: &mut Vec<(Block, u16)>) {
        let hearts = &mut self.boilers.hearts;
        hearts.extend(changed.iter().filter(|c| multiblocks::heart(c.1).is_some()).map(|c| key(c.0)));
        if hearts.is_empty() {
            return;
        }
        // (a crater's thousands of edits: every heart looked at is fewer)
        let touched: BTreeSet<PileKey> = if changed.len() > hearts.len() {
            hearts.clone()
        } else {
            changed.iter().flat_map(|&(b, _)| multiblocks::reach().iter().map(move |d| key(Block { pos: b.pos - *d, ..b }))).filter(|k| hearts.contains(k)).collect()
        };
        for k in touched {
            let b = unkey(k);
            for (c, to) in multiblocks::settle(&self.world, b) {
                self.world.set_block(c, to);
                changed.push((c, to));
            }
            if self.world.edit(b).and_then(multiblocks::heart).is_none() {
                self.boilers.hearts.remove(&k);
            }
        }
    }

    /// The formed boiler at `b` burst: its blocks gone, half its casings left lying, who stands near with nothing solid between hurt, and everyone
    /// near told. (What its fire and water held is laid by `furnaces`, as of any furnace gone.)
    fn burst(&mut self, b: Block, changed: &mut Vec<(Block, u16)>) {
        if !self.world.edit(b).is_some_and(boiler::formed) {
            return;
        }
        let mid = multiblocks::middle(&self.world, b).unwrap_or(b);
        let gone: Vec<(Block, u16)> = multiblocks::cells_of(&self.world, b).into_iter().map(|c| (c, self.world.block(c))).filter(|c| c.1 != AIR).collect();
        for &(c, _) in &gone {
            self.world.set_block(c, AIR);
            changed.push((c, AIR));
        }
        for (c, m) in gone.into_iter().skip(1).step_by(2) {
            self.knock_off(c, m);
        }
        self.events.push(Event::Burst { at: mid });
        self.blast(mid, self.world.block_centre(mid), BLAST, BLAST_HURTS, "a bursting boiler");
    }

    /// A burst at `mid` (`b` its cell): who stands within `reach` m with nothing solid between, and the creatures there,
    /// hurt by `hurt` at the middle, less further off; a death told as killed by `cause`.
    pub(super) fn blast(&mut self, b: Block, mid: DVec3, reach: f64, hurt: f64, cause: &str) {
        let hurts = |p: DVec3| (hurt * (1.0 - p.distance(mid) / reach)).clamp(0.0, 255.0) as u8;
        let mut deaths = Vec::new();
        for c in self.clients.iter_mut().filter(|c| !c.creative && !c.spectator && c.avatar.is_none() && c.vitals.dead.is_none()) {
            let eye = c.phys.pos + phys::up(&self.world, c.phys.pos) * phys::EYE;
            let n = hurts(c.phys.pos);
            if n == 0 || !super::piles::clear_line(&self.world, eye, mid, b) {
                continue;
            }
            let name = if c.player.name.is_empty() { "?".to_string() } else { c.player.name.clone() };
            if c.vitals.hurt(items::armoured(&c.slots, n, &mut c.kept), || format!("{name} was killed by {cause}")) {
                deaths.extend(c.vitals.dead.clone());
            }
            c.inv_dirty = true;
        }
        for line in deaths {
            self.died(&line);
            self.say(line);
        }
        let near: Vec<(u32, u8)> = self.herds.all().map(|a| (a.id, hurts(a.p.pos))).filter(|a| a.1 > 0).collect();
        for (id, n) in near {
            if let engine::herds::Struck::Killed { kind, at, fwd } = self.herds.strike(&self.world, id, n, mid, self.herds.clock) {
                self.killed(id, kind, at, fwd);
            }
        }
    }

    /// The row the furnace at `b` steps by now: its own (None), or a formed boiler's with its heat driven by its pressure (`boiler::climbs`).
    pub(super) fn pressed(&self, b: Block, def: &FurnaceDef) -> Option<FurnaceDef> {
        let f = self.furnaces.get(&key(b))?;
        if !boiler::formed(self.world.block(b)) {
            return None;
        }
        let used = self.used(b)?;
        // (dry: it boiled nothing in the last second for want of water, ADR 0430)
        let dry = self.boiler_dry(key(b));
        let (top, rise) = boiler::climbs(f.heat, used, dry, boiler::safe(&self.world, b), def.rise, boiler::burst(&self.world, b));
        Some(FurnaceDef { top, rise, ..def.clone() })
    }

    /// Whether the boiler at `k` boiled nothing in the last second for want of water.
    pub(super) fn boiler_dry(&self, k: PileKey) -> bool {
        self.boilers.boiled.get(&k).is_some_and(|&(n, could, _)| n == 0 && could > 0)
    }

    /// The share of its best power the shaft of the engine at `b` takes now: its torque falls evenly with its speed `x`, so 4 x (1 - x).
    fn used(&self, b: Block) -> Option<f32> {
        let Some(Kind::Engine { speed, .. }) = SHAFTS.of(self.world.block(b)).map(|p| p.kind) else { return None };
        let x = (self.shaft_speed(b) / speed).clamp(0.0, 1.0);
        // (its turbines' steam is used too, [draft]: a boiler whose turbine takes all its steam is under no more pressure for a still shaft)
        Some((4.0 * x * (1.0 - x)).max(self.turbines_take(key(b))) as f32)
    }

    /// Once a second each formed steel boiler whose fire burns at 100 C or more boils what its fire does (`pipes::BOILS` at 300 kW) out of
    /// its inlets in their pattern's order, less when they hold less (ADR 0430); an inlet in a wall two share gives each its part (ADR 0477).
    /// Returns what each boiled, for the pipes beside it to take as steam (`steam_up`) and the rest the air.
    pub(super) fn boil(&mut self) -> BTreeMap<PileKey, i64> {
        let (mut left, mut seen) = (BTreeMap::new(), BTreeMap::new());
        let mut fires = Vec::new();
        for k in self.boilers.hearts.clone() {
            let b = unkey(k);
            let m = self.world.block(b);
            if !boiler::formed(m) {
                continue;
            }
            let hot = self.furnaces.get(&k).is_some_and(|f| f.burning() && f.heat >= 100.0);
            // (hot feed boils more: its inlets' water's temperature, ADR 0445)
            let inlets = boiler::inlets(&self.world, b);
            let (w, h) = inlets.iter().fold((0, 0), |(w, h), c| (w + self.pipes.net.water(*c).unwrap_or(0), h + self.pipes.net.heat(*c).unwrap_or(0)));
            let feed = if w > 0 { h.div_euclid(w) } else { engine::pipes::COLD };
            let could = RECIPES.furnace(m).filter(|_| hot).map_or(0, |d| boiler::boils_fed((d.hrr * super::pipes::BOILS as f64 / 300_000.0) as i64, feed));
            fires.push((k, inlets, could));
        }
        for (i, (k, inlets, could)) in fires.iter().enumerate() {
            let (k, could, mut n) = (*k, *could, 0);
            for &c in inlets {
                // (those still to boil this second that drink from it too are left theirs)
                let others = fires[i + 1..].iter().filter(|f| f.2 > 0 && f.1.contains(&c)).count() as i64;
                let take = (self.pipes.net.water(c).unwrap_or(0) / (1 + others)).clamp(0, could - n);
                self.pipes.net.add(c, -take);
                n += take;
            }
            left.insert(k, n); seen.insert(k, (n, could, n));
        }
        self.boilers.boiled = seen;
        left
    }

    /// Everyone told each formed steel boiler's water (the share of its fire's steam its shaft gets, `steam_share`) and demand as they
    /// change (ADR 0430): after `steam_up` has booked what its wall's pipes took.
    pub(super) fn tell_boilers(&mut self) {
        let now: BTreeMap<PileKey, (u8, u8)> = self.boilers.boiled.keys().map(|&k| {
            let water = self.steam_share(k).map_or(100, |x| (x * 100.0).round() as u8);
            (k, (water, (self.used(unkey(k)).unwrap_or(0.0) * 100.0).round() as u8))
        }).collect();
        let mut news: Vec<(Block, u8, u8)> = now.iter().filter(|(k, s)| self.boilers.told.get(k) != Some(s)).map(|(k, s)| (unkey(*k), s.0, s.1)).collect();
        // (one no longer formed: as at full power, which a client forgets)
        news.extend(self.boilers.told.keys().filter(|k| !now.contains_key(k)).map(|k| (unkey(*k), 100, 100)));
        self.boilers.told = now;
        if !news.is_empty() {
            for c in &self.clients {
                c.link.send(ToClient::Boilers(news.clone()));
            }
        }
    }

    /// Whether the steel boiler at `k` boiled water in the last second: its steam is up (ADR 0430).
    pub(super) fn boils_now(&self, k: PileKey) -> bool {
        self.boilers.boiled.get(&k).is_some_and(|r| r.0 > 0)
    }

    /// The share of its fire's full steam the shaft of the steel boiler at `k` got in the last second (ADR 0430): what it boiled less what
    /// the pipes on its wall took, over what its fire could boil. None for one not burning, or not a formed steel boiler.
    /// Less what its steam turbines were asked for ([draft]).
    pub(super) fn steam_share(&self, k: PileKey) -> Option<f64> {
        self.steam_boiled(k).map(|x| x * (1.0 - self.turbines_take(k)))
    }

    /// `steam_share` before its turbines take theirs: what a turbine can be turned by.
    pub(super) fn steam_boiled(&self, k: PileKey) -> Option<f64> {
        self.boilers.boiled.get(&k).filter(|r| r.1 > 0).map(|r| r.2 as f64 / r.1 as f64)
    }

    /// The share of the steel boiler at `k`'s steam its turbines were asked for at the last power step, 0 to 1 ([draft]): each turns on
    /// its part of the steam (`turbines_on`).
    fn turbines_take(&self, k: PileKey) -> f64 {
        let on = self.elec.turbines.iter().filter(|t| t.1 == k);
        (on.clone().map(|t| self.elec.asked(t.0)).sum::<f64>() / on.count().max(1) as f64).min(1.0)
    }

    /// How many steam turbines the formed steel boiler at `heart` has: they share its steam alike (the review of the turbine).
    pub(super) fn turbines_on(&self, heart: Block) -> usize {
        multiblocks::cells_of(&self.world, heart).into_iter().filter(|c| SHAFTS.of(self.world.block(*c)).is_none() && engine::power::MACHINES.of(self.world.block(*c)).is_some_and(|p| matches!(p.kind, engine::power::Kind::Dynamo { .. }))).count().max(1)
    }

    /// Every formed steel boiler's water and demand as everyone was last told them: for a joining client.
    pub(super) fn boilers_told(&self) -> Vec<(Block, u8, u8)> {
        self.boilers.told.iter().map(|(k, s)| (unkey(*k), s.0, s.1)).collect()
    }

    /// The boiler at `b` as hot as `heat`: past its bursting heat it bursts at the next tick's edits.
    pub(super) fn strained(&mut self, b: Block, heat: f32) {
        if heat >= boiler::burst(&self.world, b) {
            self.boilers.burst.push(b);
        }
    }

    /// Whether the pump at `b` has a boiler or a pipe to fill and water to fill it from: what makes it a load on its shaft.
    pub(super) fn pumps_now(&self, b: Block) -> bool {
        self.boilers.pumping.contains(&key(b))
    }

    /// The boiler at `n` (its own cell, or the heart of the formed steel boiler `n` is a wall of) that is a shaft's engine.
    pub(super) fn engine_at(&self, n: Block) -> Option<Block> {
        self.engines_at(n).next()
    }

    /// `engine_at`, each of them where boilers share the wall.
    pub(super) fn engines_at(&self, n: Block) -> impl Iterator<Item = Block> + '_ {
        let own = multiblocks::of(&self.world, n).is_none().then_some(n);
        own.into_iter().chain(multiblocks::owners(&self.world, n)).filter(|at| self.world.edit(*at).and_then(|m| SHAFTS.of(m)).is_some_and(|p| matches!(p.kind, Kind::Engine { .. })))
    }

    /// The boiler's cell a step of `sides` from `b` with room in its bucket for a bucket's hundredth or more, and that room, in units. Not
    /// a steel boiler, which drinks by pipe (ADR 0430).
    pub(super) fn thirsty(&self, b: Block, sides: &[IVec3]) -> Option<(Block, i64)> {
        sides.iter().map(|d| Block { pos: b.pos + *d, ..b }).find_map(|n| {
            let at = self.engine_at(n).filter(|a| !boiler::formed(self.world.block(*a)))?;
            let (full, empty) = (ITEMS.named("water bucket")?, ITEMS.named("bucket")?);
            let f = self.furnaces.get(&key(at))?;
            let room = match water_slot(f, full) {
                // (one `/give` made holds no counted units: it boils as it is)
                Some(k) => f.slots[k].map_or(0, |s| if s.payload == 0 { 0 } else { U - s.payload as i64 }),
                None if f.slots[IN].is_none() && f.slots[OUT].is_some_and(|s| s.item == empty && ITEMS.held_fluid(s).is_none()) => U,
                None => 0,
            };
            (room >= U / 100).then_some((at, room))
        })
    }

    /// Once a second each pump (and each electric pump, at its share of power by wire times `ELECTRIC`) lifts what its shaft's speed gives out of the water in its own column or one beside it, at its height or up to
    /// `LIFT` blocks under it, through whatever is between, into the bucket of the boiler beside it (the empty one it gave back, if it ran dry),
    /// or with none thirsty there, into a pipe on any of its faces while that pipe's head is under `pipes::PUMP_HEAD` over the pump (ADR 0418).
    /// shortcut: sea water will do.
    pub(super) fn pumps(&mut self) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let pump = BLOCKS.id("pump");
        let is_pump = |m: u16| BLOCKS.get(m).is_some_and(|d| d.upright() == pump);
        let mut pumping = BTreeSet::new();
        self.pipe_net();
        let shafted = self.shafts.cells().map(unkey).filter(|b| self.world.edit(*b).is_some_and(is_pump));
        let wired = self.elec.machines.keys().map(|k| unkey(*k)).filter(|b| self.world.edit(*b).is_some_and(electric_pump));
        for b in shafted.chain(wired).filter(|b| self.world.loaded(b.body as usize)).collect::<Vec<_>>() {
            let beside = self.thirsty(b, &[IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y]);
            let pipe = if beside.is_none() { self.pipe_to_fill(b) } else { None };
            if beside.is_none() && pipe.is_none() {
                continue;
            }
            let room = beside.or(pipe).map_or(0, |x| x.1);
            let Some(wet) = self.pump_water(b) else { continue };
            let drive = if electric_pump(self.world.block(b)) { self.elec.share(key(b)) as f64 * ELECTRIC } else { self.shafts.drive(key(b)) as f64 };
            let World { bodies, edits, water, time, .. } = &mut self.world;
            let g = engine::world::Solid::at(bodies, edits, *time);
            pumping.insert(key(b));
            let deep = (LIFT as f64 / (b.pos.z - wet.pos.z) as f64).min(1.0);
            let dose = (U as f64 / PUMP_S * drive * deep) as i64;
            // (a pump that stands leaves the water asleep)
            let took = if dose > 0 { water.scoop(&g, World::col(wet), wet.pos.z, dose.min(room)) } else { 0 };
            match (beside, pipe) {
                (Some((at, _)), _) if took > 0 => self.top_up(at, took),
                (None, Some((p, _))) if took > 0 => _ = self.pipes.net.add(p, took),
                _ => {}
            }
        }
        self.boilers.pumping = pumping;
    }

    /// The cell of water the pump at `b` lifts from: the first water down the column under its intake (one cell on along its turn),
    /// through nothing solid but ice (its hose hangs to the lake's bed, `hose_through`), at most `DEPTH` under it, so it follows a draining lake down layer after
    /// layer ([draft] offshore pump). A one-cell pump of an older save (no intake beside it) from its own column or one beside it, through
    /// whatever is between, up to `LIFT` under it, as it did.
    pub(super) fn pump_water(&self, b: Block) -> Option<Block> {
        let cols = [IVec3::ZERO, IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y].map(|d| b.pos + d);
        let n = self.world.bodies[b.body as usize].n;
        let World { bodies, edits, water, time, .. } = &self.world;
        let g = engine::world::Solid::at(bodies, edits, *time);
        if let Some(i) = engine::edit::partner(&self.world, b, self.world.block(b)) {
            let hose = (1..=DEPTH).map(|z| Block { pos: i.pos - IVec3::Z * z, ..i }).take_while(|c| c.pos.z >= 0 && Self::hose_through(self.world.block(*c)));
            return hose.into_iter().find(|c| water.kind_in(&g, World::col(*c), c.pos.z) == Some(engine::fluids::WATER));
        }
        (0..=LIFT).flat_map(|z| cols.map(|p| Block { pos: p - IVec3::Z * z, ..b })).filter(|c| c.pos.z >= 0 && (0..n).contains(&c.pos.x) && (0..n).contains(&c.pos.y)).find(|c| water.kind_in(&g, World::col(*c), c.pos.z) == Some(engine::fluids::WATER))
    }

    /// Whether an offshore pump's hose goes down through block `m`: anything not solid, and the ice a lake freezes into (water's
    /// frozen block, `fluids::melt_of`), so a frozen lake still feeds it.
    fn hose_through(m: u16) -> bool {
        !BLOCKS.solid(m) || engine::fluids::melt_of(m).0 == engine::fluids::WATER
    }

    /// `units` of water put in the bucket of the boiler at `at` (`thirsty` found room there).
    pub(super) fn top_up(&mut self, at: Block, units: i64) {
        let (Some(full), Some(empty)) = (ITEMS.named("water bucket"), ITEMS.named("bucket")) else { return };
        let Some(f) = self.furnaces.get_mut(&key(at)) else { return };
        if let Some(s) = water_slot(f, full).and_then(|k| f.slots[k].as_mut()) {
            s.payload += units as u64;
            return;
        }
        f.slots[OUT] = f.slots[OUT].filter(|s| s.n > 1).map(|s| Stack { n: s.n - 1, ..s });
        f.slots[IN] = Some(Stack { payload: units as u64, ..Stack::new(full, 1) });
        *self.item_made.entry(empty).or_default() -= 1;
        *self.item_made.entry(full).or_default() += 1;
    }
}

/// The input slot of `f` that holds a water bucket.
pub(super) fn water_slot(f: &Furnace, full: u16) -> Option<usize> {
    [IN, IN2].into_iter().find(|&k| f.slots[k].is_some_and(|s| s.item == full))
}
