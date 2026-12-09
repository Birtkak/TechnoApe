//! Server: the multiblocks (ADR 0402, 0XXX; `engine::multiblocks`, the rows of data/multiblocks.toml) formed and parted as the edits
//! come; the steel boiler's pressure and its burst (`engine::boiler`), and the pumps that keep a boiler's water up.
use super::*;
use engine::{boiler, multiblocks};
use engine::furnace::{Furnace, IN, IN2, OUT};
use engine::liquid::U;
use engine::recipes::FurnaceDef;
use engine::shaft::{Kind, SHAFTS};
use glam::IVec3;

/// How far a burst hurts, m, and the health it takes at the boiler, less further off.
const BLAST: f64 = 8.0;
const BLAST_HURTS: f64 = 24.0;
/// A pump at its full rate fills a bucket in this many seconds, and lifts water from this many blocks under it.
const PUMP_S: f64 = 30.0;
const LIFT: i32 = 8;

#[derive(Default)]
pub(super) struct Boilers {
    /// Every multiblock's heart, placed or formed, by its cell, found as the crops are.
    hearts: BTreeSet<PileKey>,
    /// Those whose pressure burst them in the last step: broken at the next tick's edits.
    burst: Vec<Block>,
    /// The pumps that had water to lift and a boiler or a pipe to fill at their last look, once a second.
    pumping: BTreeSet<PileKey>,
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
        let gone: Vec<(Block, u16)> = multiblocks::cells_of(&self.world, b).into_iter().map(|c| (c, self.world.block(c))).filter(|c| c.1 != AIR).collect();
        for &(c, _) in &gone {
            self.world.set_block(c, AIR);
            changed.push((c, AIR));
        }
        for (c, m) in gone.into_iter().skip(1).step_by(2) {
            self.knock_off(c, m);
        }
        self.events.push(Event::Burst { at: b });
        let mid = self.world.block_centre(Block { pos: b.pos + IVec3::Z, ..b });
        self.blast(b, mid, BLAST, BLAST_HURTS, "a bursting boiler");
    }

    /// A burst at `mid` (`b` its cell): who stands within `reach` m with nothing solid between, and the creatures there,
    /// hurt by `hurt` at the middle, less further off; a death told as killed by `cause`.
    pub(super) fn blast(&mut self, b: Block, mid: DVec3, reach: f64, hurt: f64, cause: &str) {
        let hurts = |p: DVec3| (hurt * (1.0 - p.distance(mid) / reach)).clamp(0.0, 255.0) as u8;
        let mut deaths = Vec::new();
        for c in self.clients.iter_mut().filter(|c| !c.creative && !c.spectator && c.vitals.dead.is_none()) {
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
        let (m, f) = (self.world.block(b), self.furnaces.get(&key(b))?);
        if !boiler::formed(m) {
            return None;
        }
        let Some(Kind::Engine { speed, .. }) = SHAFTS.of(m).map(|p| p.kind) else { return None };
        // (its torque falls evenly with its speed, so of its best power it gives 4 x (1 - x))
        let x = (self.shaft_speed(b) / speed).clamp(0.0, 1.0);
        // (a full bucket that waits for the empty one to be taken out is water too)
        let dry = ITEMS.named("water bucket").is_none_or(|w| water_slot(f, w).is_none());
        let (top, rise) = boiler::climbs(f.heat, (4.0 * x * (1.0 - x)) as f32, dry, boiler::safe(&self.world, b), def.rise);
        Some(FurnaceDef { top, rise, ..def.clone() })
    }

    /// The boiler at `b` as hot as `heat`: past its bursting heat it bursts at the next tick's edits.
    pub(super) fn strained(&mut self, b: Block, heat: f32) {
        if heat >= boiler::BURST {
            self.boilers.burst.push(b);
        }
    }

    /// Whether the pump at `b` has a boiler or a pipe to fill and water to fill it from: what makes it a load on its shaft.
    pub(super) fn pumps_now(&self, b: Block) -> bool {
        self.boilers.pumping.contains(&key(b))
    }

    /// The boiler at `n` (its own cell, or the heart of the formed steel boiler `n` is a wall of) that is a shaft's engine.
    pub(super) fn engine_at(&self, n: Block) -> Option<Block> {
        let at = multiblocks::of(&self.world, n).unwrap_or(n);
        SHAFTS.of(self.world.edit(at)?).is_some_and(|p| matches!(p.kind, Kind::Engine { .. })).then_some(at)
    }

    /// The boiler's cell a step of `sides` from `b` (any wall of a steel one) with room for a bucket's hundredth or more, and that room, in units.
    pub(super) fn thirsty(&self, b: Block, sides: &[IVec3]) -> Option<(Block, i64)> {
        sides.iter().map(|d| Block { pos: b.pos + *d, ..b }).find_map(|n| {
            let at = self.engine_at(n)?;
            let (full, empty) = (ITEMS.named("water bucket")?, ITEMS.named("bucket")?);
            let f = self.furnaces.get(&key(at))?;
            let room = match water_slot(f, full) {
                // (one `/give` made holds no counted units: it boils as it is)
                Some(k) => f.slots[k].map_or(0, |s| if s.payload == 0 { 0 } else { U - s.payload as i64 }),
                None if f.slots[IN].is_none() && f.slots[OUT].is_some_and(|s| s.item == empty) => U,
                None => 0,
            };
            (room >= U / 100).then_some((at, room))
        })
    }

    /// Once a second each pump lifts what its shaft's speed gives out of the water in its own column or one beside it, at its height or up to
    /// `LIFT` blocks under it, through whatever is between, into the bucket of the boiler beside it (the empty one it gave back, if it ran dry),
    /// or with none thirsty there, into a pipe on any of its faces while that pipe's head is under `pipes::PUMP_HEAD` over the pump (ADR 0418).
    /// shortcut: sea water will do.
    pub(super) fn pumps(&mut self) {
        if self.tick % TICK_HZ as u64 != 0 {
            return;
        }
        let pump = BLOCKS.id("pump");
        let mut pumping = BTreeSet::new();
        self.pipe_net();
        for b in self.shafts.cells().map(unkey).filter(|b| self.world.loaded(b.body as usize) && self.world.edit(*b) == Some(pump)).collect::<Vec<_>>() {
            let beside = self.thirsty(b, &[IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y]);
            let pipe = if beside.is_none() { self.pipe_to_fill(b) } else { None };
            if beside.is_none() && pipe.is_none() {
                continue;
            }
            let room = beside.or(pipe).map_or(0, |x| x.1);
            let cols = [IVec3::ZERO, IVec3::X, -IVec3::X, IVec3::Y, -IVec3::Y].map(|d| b.pos + d);
            let n = self.world.bodies[b.body as usize].n;
            let World { bodies, edits, water, sky, time, .. } = &mut self.world;
            let g = engine::world::Solid::at(bodies, edits, sky, *time);
            let wet = (0..=LIFT).flat_map(|z| cols.map(|p| Block { pos: p - IVec3::Z * z, ..b })).filter(|c| c.pos.z >= 0 && (0..n).contains(&c.pos.x) && (0..n).contains(&c.pos.y)).find(|c| water.kind_in(&g, World::col(*c), c.pos.z) == Some(engine::fluids::WATER));
            let Some(wet) = wet else { continue };
            pumping.insert(key(b));
            let dose = (U as f64 / PUMP_S * self.shafts.drive(key(b)) as f64) as i64;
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
