//! Server: the copper pipes and the counted water in them (ADR 0418; `engine::pipes`): the pipes found again from the
//! edits as the machines are (`note_power`), their network built again only when an edit made it stale, each pipe's
//! units carried across, stepped as often as the water. A pump puts what it lifts into a pipe on its faces (`pumps`), a
//! boiler beside a pipe drinks from it once a second, a pipe dug pours its water out where it lay; everyone is told how
//! full each pipe is and its pressure. A pressure tank (ADR 0421) is a cell of the same network holding a block
//! of water, and does all a pipe does.
//!
//! Any liquid ([draft]): a network holds one liquid at a time (`engine::pipes`). A bucket pours any liquid into a pipe or tank on
//! a face of the cell it is poured at, or scoops from one, and a machine with a bucket in an input slot beside a pipe fills it
//! there with the liquid a work of it takes (`feed_machines`); pumps, boilers and their steam are water's alone.
use super::*;
use engine::liquid::U;
use engine::pipes::{self, FULL};
use glam::IVec3;

/// The head a pump drives water up to, blocks over its own cell. A taste default: water lifted 10 blocks up a pipe.
pub(super) const PUMP_HEAD: i64 = 10;
/// The pressure of a block of head of water, bar.
const BAR_A_BLOCK: f64 = 0.098;
/// Units of water a fire of 300 kW boils a second: a block in about 45 s at the steel boiler's full fire (`boil`, ADR 0430), and at most
/// what a portable boiler's fire gives the pipes beside it out of its bucket.
pub(super) const BOILS: i64 = 91;
/// How far a bursting pipe or tank hurts, m, and the health it takes beside it, less further off (ADR 0427; taste defaults).
const PIPE_BLAST: f64 = 3.0;
const PIPE_BLAST_HURTS: f64 = 8.0;
/// The six faces of a cell.
pub(super) const FACES: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];

#[derive(Default)]
pub(super) struct Pipes {
    /// Every pipe and pressure tank, by its cell, found as the machines are: its block.
    pub(super) cells: BTreeMap<PileKey, u16>,
    /// Their network and its water; built again before its next use once `stale`.
    pub(super) net: pipes::Pipes,
    stale: bool,
    /// Each pipe's fill, percent, its pressure and its steam's, hundredths of a bar, its water's temperature, C (ADR 0445), what moved
    /// through it and its liquid ([draft]), as everyone was last told it (`ToClient::Pipes`).
    pub(super) told: BTreeMap<PileKey, (u8, u16, u16, i16, [i8; 3], u8)>,
    /// The units of water the boilers have given the pipes as steam, ever (not kept in a save): what the tests weigh
    /// against what came back.
    pub(super) boiled: i64,
    /// Those over their pressure at the last second's look (ADR 0427): broken at the next tick's edits.
    pub(super) burst: Vec<Block>,
}

impl Server {
    /// What the edits did to the pipes (`changed`, or a save's edits): one put down joins, one taken away or built over
    /// leaves and pours out what it held. A steel boiler's inlet is a tank of the network (ADR 0430).
    pub(super) fn note_pipes(&mut self, changed: &[(Block, u16)]) {
        for &(b, m) in changed {
            let k = key(b);
            if pipes::is_cell(m) || engine::boiler::pipe_port(m) || crate::cooling::is_tower(m) {
                // (a cell that changes kind keeps its units)
                self.pipes.stale |= self.pipes.cells.insert(k, m) != Some(m);
            } else if self.pipes.cells.remove(&k).is_some() {
                self.pipes.stale = true;
                // (its steam and dew as water too, in whole units: the grains short of one stay on the net)
                let kind = self.pipes.net.kind(b).unwrap_or(engine::fluids::WATER);
                let units = self.pipes.net.take(b);
                self.spill(b, units, kind);
            }
        }
    }

    /// The pipe or tank at `b` over its pressure burst (ADR 0427): set to air as an edit of this tick, so `note_pipes` pours out
    /// what it held where it stood; left lying, everyone near told, who stands by hurt. Nothing where it is no longer one,
    /// or no longer over (one dug and laid again holds nothing).
    pub(super) fn pipe_burst(&mut self, b: Block, changed: &mut Vec<(Block, u16)>) {
        let m = self.world.block(b);
        if !pipes::is_cell(m) || self.pipes.net.over_at(b, pipes::burst(m)).is_none() {
            return;
        }
        self.world.set_block(b, AIR);
        changed.push((b, AIR));
        self.knock_off(b, m);
        self.events.push(Event::Burst { at: b });
        self.blast(b, self.world.block_centre(b), PIPE_BLAST, PIPE_BLAST_HURTS, "a bursting pipe");
    }

    /// `units` of liquid `kind` poured out into the world at `b`; water booked as removed where the water there takes none.
    fn spill(&mut self, b: Block, units: i64, kind: u8) {
        if units <= 0 {
            return;
        }
        let World { bodies, edits, water, sky, time, .. } = &mut self.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        if !water.pour_kind(&g, World::col(b), b.pos.z, units, kind) && kind == engine::fluids::WATER {
            self.removed += units;
        }
    }

    /// The network, built again when an edit made it stale, each pipe keeping its units.
    pub(super) fn pipe_net(&mut self) {
        if !self.pipes.stale {
            return;
        }
        let p = &mut self.pipes;
        // (a cell's dew is steam again: the grains are the same)
        let cells: Vec<(Block, i64, bool, i64)> = p.cells.iter().map(|(&k, &m)| (unkey(k), p.net.units(unkey(k)).unwrap_or(0), !pipes::is_pipe(m), p.net.steam(unkey(k)).unwrap_or(0))).collect();
        let heat: Vec<Option<i64>> = cells.iter().map(|c| p.net.heat(c.0)).collect();
        let loose = p.net.loose;
        let old = std::mem::replace(&mut p.net, pipes::Pipes::new(&cells));
        p.stale = false;
        p.net.carry(&old);
        p.net.loose = loose;
        for (c, h) in cells.iter().zip(heat) {
            h.map(|h| p.net.set_heat(c.0, h));
        }
        for (&k, _) in p.cells.iter().filter(|c| pipes::is_lagged(*c.1)) {
            p.net.lag(unkey(k));
        }
        // two lines of two liquids joined all the same (two players' cells in one tick, a boiler's port formed between them): the
        // joined line holds one, so a cell that held another pours it out where it stands, as a dug pipe does; none is relabelled
        let wrong: Vec<(Block, u8)> = cells.iter().filter(|c| c.1 > 0 || c.3 > 0).filter_map(|c| Some((c.0, old.kind(c.0)?))).filter(|&(b, k)| p.net.kind(b).is_some_and(|n| n != k)).collect();
        for (b, kind) in wrong {
            let units = self.pipes.net.take(b);
            self.spill(b, units, kind);
        }
    }

    /// A save's pipes' water, its heat and steam put back (after `note_pipes` of its edits); what was in a pipe no longer there
    /// is booked removed. Water with no heat saved (an older save) is at `pipes::COLD`.
    /// A line's liquid other than water ([draft]) is set by `kinds`, a cell of each such line (an older save has none: all water).
    pub(super) fn restore_pipes(&mut self, saved: &[(Block, i64)], steam: &(Vec<(Block, i64)>, i64), heat: &[(Block, i64)], kinds: &[(Block, u8)]) {
        self.pipe_net();
        let liquid: std::collections::HashSet<Block> = kinds.iter().map(|k| k.0).collect();
        for &(b, u) in saved.iter().filter(|p| p.1 > 0) {
            if !self.pipes.net.add(b, u) && !liquid.contains(&b) {
                self.removed += u;
            }
        }
        for &(b, k) in kinds {
            self.pipes.net.set_kind(b, k);
        }
        for &(b, h) in heat {
            self.pipes.net.set_heat(b, h);
        }
        // (steam of a pipe gone joins the loose grains, so the grains stay whole units)
        let mut loose = steam.1;
        for &(b, g) in &steam.0 {
            if !self.pipes.net.add_steam(b, g) {
                loose += g;
            }
        }
        self.removed += loose / pipes::GRAIN;
        self.pipes.net.loose += loose % pipes::GRAIN;
    }

    /// Client i's wrench on pipe `at` (the developer, 2026-12-13): alive, a copper wrench in hand, within
    /// `items::BENCH_REACH`, a copper or clear pipe there. It turns that one segment clear, or back; its water stays.
    pub(super) fn wrench(&mut self, i: usize, at: Block, changed: &mut Vec<(Block, u16)>) {
        if !self.exists(at) {
            return;
        }
        let c = &self.clients[i];
        if c.vitals.dead.is_some() {
            return;
        }
        let st = c.slots.get(c.hand as usize).copied().flatten();
        let holds = st.and_then(|s| ITEMS.get(s.item)).is_some_and(|d| d.name == "copper wrench");
        if !holds || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH {
            return;
        }
        let (copper, clear) = (BLOCKS.id("copper pipe"), BLOCKS.id("clear copper pipe"));
        let now = self.world.block(at);
        let to = if now == copper {
            clear
        } else if now == clear {
            copper
        } else {
            return;
        };
        self.world.set_block(at, to);
        changed.push((at, to));
        // (tell its fill again: the client must hear the same cell is now clear)
        self.pipes.told.remove(&key(at));
    }

    /// A pipe on a face of the pump at `b` whose head is under the pump's own height and `PUMP_HEAD`, and the units it takes
    /// before it reaches that: where its water goes.
    /// A pump lifts only water: a line holding another liquid takes none of it.
    pub(super) fn pipe_to_fill(&self, b: Block) -> Option<(Block, i64)> {
        let top = (b.pos.z as i64 + PUMP_HEAD) * U;
        FACES.iter().map(|d| Block { pos: b.pos + *d, ..b }).filter(|n| self.pipes.net.takes(*n, engine::fluids::WATER)).find_map(|n| self.pipes.net.room(n, top).filter(|&r| r > 0).map(|r| (n, r)))
    }

    /// Why liquid `kind` at `temp` C may not come into the line of the pipe or tank at `b` ([draft]): it holds another liquid
    /// (never two in one: drain it first), or it is hotter than the line's coolest cell takes (`pipes::hot`: copper well under
    /// lava). None: it may.
    pub(super) fn pipe_refuses(&self, b: Block, kind: u8, temp: f32) -> Option<String> {
        let fluids = engine::fluids::FLUIDS.now();
        if let Some(k) = self.pipes.net.kind(b).filter(|&k| k != kind) {
            return Some(format!("the line holds {}: drain it before {} goes in", fluids.get(k).name, fluids.get(kind).name));
        }
        let (m, limit) = self.pipes.net.net(b).into_iter().map(|c| self.world.block(c)).map(|m| (m, pipes::hot(m))).min_by_key(|c| c.1)?;
        (temp > limit as f32).then(|| format!("{} at {temp:.0} °C is too hot for the {} (it takes {limit} °C)", fluids.get(kind).name, BLOCKS.get(m).map_or("pipe", |d| d.name.as_str())))
    }

    /// Whether a cell of the pipes `m` set at `b` would join two lines holding two liquids, or a line holding a liquid hotter than `m`
    /// takes ([draft]): such a cell is not laid.
    pub(super) fn pipe_joins_badly(&mut self, b: Block, m: u16) -> bool {
        self.pipes_join_badly(&[(b, m)])
    }

    /// `pipe_joins_badly` for the cells of one placement together (a drag lays a row at once: each end may touch a line of its own).
    pub(super) fn pipes_join_badly(&mut self, set: &[(Block, u16)]) -> bool {
        let set: Vec<(Block, u16)> = set.iter().copied().filter(|&(_, m)| pipes::is_cell(m) || engine::boiler::pipe_port(m) || crate::cooling::is_tower(m)).collect();
        if set.is_empty() {
            return false;
        }
        self.pipe_net();
        let mut kinds = BTreeSet::new();
        for &(b, m) in &set {
            let near: Vec<Block> = FACES.iter().map(|d| Block { pos: b.pos + *d, ..b }).filter(|n| self.pipes.cells.contains_key(&key(*n))).collect();
            kinds.extend(near.iter().filter_map(|n| self.pipes.net.kind(*n)));
            if near.iter().any(|n| self.pipes.net.temp(*n).is_some_and(|t| t > pipes::hot(m))) {
                return true;
            }
        }
        kinds.len() > 1
    }

    /// Client i's bucket at the cell `at` beside a pipe or tank ([draft], any liquid in the pipes): a bucket that holds a liquid pours
    /// it into that line, as much as the line takes up to the top of `at` (the rest stays in the bucket), unless the line refuses it
    /// (`pipe_refuses`: told why); an empty or part full one scoops from the line, where `at` holds no fluid of its own, what it holds
    /// up to a full bucket. None: no pipe or tank on a face of `at`, no bucket in hand, or the world's rule (`bucket`) is for it.
    pub(super) fn bucket_pipe(&mut self, i: usize, at: Block, fill: bool) -> Option<bool> {
        let c = &self.clients[i];
        let k = c.hand as usize;
        let st = c.slots.get(k).copied().flatten()?;
        let d = ITEMS.get(st.item)?;
        let empty = if d.melts.is_some() { d.id } else { d.full.as_ref()?.1 };
        let pipe = FACES.iter().map(|f| Block { pos: at.pos + *f, ..at }).find(|n| self.pipes.cells.contains_key(&key(*n)))?;
        if fill && self.world.water_surface(self.world.block_centre(at)).is_some() {
            return None;
        }
        let had = ITEMS.held_fluid(st);
        if !fill && had.is_none_or(|h| h.1 <= 0) {
            return None;
        }
        self.pipe_net();
        let fluids = engine::fluids::FLUIDS.now();
        let (kind, units, heat) = if fill {
            // (an empty line gives nothing; a part full bucket of another liquid takes none of this one)
            let kind = self.pipes.net.kind(pipe)?;
            let (had_units, had_heat) = had.map_or((0, 0.0), |h| (h.1, h.2));
            if had.is_some_and(|h| h.0 != kind && h.1 > 0) {
                return Some(false);
            }
            // (a line holds nothing over `pipes::HOT_STEEL`, under any bucket's melting point: no bucket melts on it)
            let (took, h) = self.pipes.net.drain(pipe, U - had_units);
            if took <= 0 {
                return Some(false);
            }
            (kind, had_units + took, (had_heat * had_units as f32 + h as f32) / (had_units + took) as f32)
        } else {
            let (kind, units, heat) = had?;
            if let Some(why) = self.pipe_refuses(pipe, kind, heat) {
                self.clients[i].link.send(ToClient::Chat(why));
                return Some(false);
            }
            let put = self.pipes.net.put(pipe, units, kind, heat.round() as i64, (at.pos.z as i64 + 1) * U);
            if put <= 0 {
                self.clients[i].link.send(ToClient::Chat(format!("the line is full of {}", fluids.get(kind).name)));
                return Some(false);
            }
            (kind, units - put, heat)
        };
        // the bucket in hand: empty, or its liquid's own row (the water bucket), else the bucket kind with the liquid in its payload
        let item = if units == 0 { empty } else { ITEMS.filled(empty, &fluids.get(kind).name).unwrap_or(empty) };
        let payload = match () {
            _ if units == 0 => 0,
            _ if item != empty => units as u64,
            _ => engine::items::bucket_payload(kind, units, heat),
        };
        if item != st.item {
            *self.item_made.entry(st.item).or_default() -= 1;
            *self.item_made.entry(item).or_default() += 1;
        }
        let c = &mut self.clients[i];
        c.slots[k] = Some(Stack { payload, ..Stack::new(item, 1) });
        c.inv_dirty = true;
        Some(true)
    }

    /// Once a second each machine (not a boiler: `thirsty` feeds those) with a bucket in an input slot, empty or part full of a
    /// line's liquid, beside a pipe or tank of that line fills it there to a full bucket ([draft]), when a work it can run takes
    /// that liquid's full bucket (`ITEMS::filled`: the water bucket; crude oil's) and the line holds that much: the bucket is the
    /// vessel the machine's work empties, so a recipe's liquid input comes by pipe.
    pub(super) fn feed_machines(&mut self) {
        let cells: Vec<Block> = self.pipes.net.cells().filter(|c| c.1 > 0).map(|c| c.0).collect();
        for b in cells {
            let Some(kind) = self.pipes.net.kind(b) else { continue };
            let name = &engine::fluids::FLUIDS.now().get(kind).name;
            for at in FACES.map(|d| Block { pos: b.pos + d, ..b }) {
                if self.engine_at(at).is_some() {
                    continue;
                }
                let Some(f) = self.furnaces.get(&key(at)) else { continue };
                let Some(def) = engine::recipes::RECIPES.furnace(self.world.block(at)) else { continue };
                let found = engine::furnace::INS.into_iter().find_map(|k| {
                    let s = f.slots[k]?;
                    let d = ITEMS.get(s.item)?;
                    let empty = if d.melts.is_some() && ITEMS.held_fluid(s).is_none() { d.id } else { d.full.as_ref().filter(|w| w.0 == *name)?.1 };
                    let full = ITEMS.filled(empty, name).filter(|&full| f.takes(def, &engine::recipes::RECIPES, Stack { payload: U as u64, ..Stack::new(full, 1) }))?;
                    let has = if s.item == full { s.payload as i64 } else { 0 };
                    (has < U).then_some((k, s.item, full, U - has))
                });
                let Some((k, was, full, room)) = found else { continue };
                if self.pipes.net.net_units(b) < room {
                    continue;
                }
                let (got, _) = self.pipes.net.drain(b, room);
                let Some(s) = self.furnaces.get_mut(&key(at)).and_then(|f| f.slots[k].as_mut()) else { continue };
                *s = Stack { payload: if was == full { s.payload + got as u64 } else { got as u64 }, ..Stack::new(full, 1) };
                if was != full {
                    *self.item_made.entry(was).or_default() -= 1;
                    *self.item_made.entry(full).or_default() += 1;
                }
            }
        }
    }

    /// Once a second each pipe beside a boiler whose fire burns at 100 C or more takes steam (ADR 0425): whole units, up to the
    /// boiler's own pressure; of a steel boiler out of what it boiled this second (`left`, ADR 0430), never at an inlet's face nor into
    /// an inlet (joined lines still share their steam, `Pipes::spread`: a wall pipe joined to the feed line returns its steam to the inlet
    /// as condensate); of a portable boiler out of its bucket, at most what its fire boils in a second
    /// (`BOILS`) and never the bucket's last unit, which the boiler's own boiling ends (a bucket at none would count as one `/give` made).
    /// shortcut: the steam taken costs a portable boiler no heat and its shaft no power.
    fn steam_up(&mut self, left: &mut BTreeMap<PileKey, i64>) {
        let full = ITEMS.named("water bucket");
        let mut boiled: BTreeMap<PileKey, i64> = BTreeMap::new();
        let inlet = |s: &Server, b: Block| engine::boiler::inlet(s.world.block(b));
        // (steam is water's: never into a line of another liquid)
        let cells: Vec<Block> = self.pipes.net.cells().map(|c| c.0).filter(|c| !inlet(self, *c) && self.pipes.net.takes(*c, engine::fluids::WATER)).collect();
        for b in cells {
            let found = FACES.iter().map(|d| Block { pos: b.pos + *d, ..b }).filter(|n| !inlet(self, *n)).flat_map(|n| self.engines_at(n)).find_map(|at| {
                let f = self.furnaces.get(&key(at)).filter(|f| f.burning() && f.heat >= 100.0)?;
                let room = self.pipes.net.steam_room(b, (engine::boiler::bar(f.heat) * 100.0) as i64)? / pipes::GRAIN;
                // (a boiler with none to give leaves the next face its turn)
                if engine::boiler::formed(self.world.block(at)) {
                    return Some((at, None, room.min(left.get(&key(at)).copied().unwrap_or(0)))).filter(|f| f.2 > 0);
                }
                let def = engine::recipes::RECIPES.furnace(self.world.block(at))?;
                let k = super::boilers::water_slot(f, full?)?;
                let fire = (def.hrr * BOILS as f64 / 300_000.0) as i64 - boiled.get(&key(at)).copied().unwrap_or(0);
                Some((at, Some(k), room.min(fire).min(f.slots[k]?.payload as i64 - 1))).filter(|f| f.2 > 0)
            });
            let Some((at, k, n)) = found else { continue };
            match k {
                None => *left.entry(key(at)).or_default() -= n,
                Some(k) => {
                    let Some(s) = self.furnaces.get_mut(&key(at)).and_then(|f| f.slots[k].as_mut()) else { continue };
                    s.payload -= n as u64;
                    *boiled.entry(key(at)).or_default() += n;
                }
            }
            self.pipes.net.add_steam(b, n * pipes::GRAIN);
            self.pipes.boiled += n;
        }
    }

    /// The pipes' second of cooling (`pipes::Pipes::cool`), by the air at each cell that holds steam or warm water as the look-at panel
    /// reads it (ADR 0445): the weather's, the warmth of hot blocks near, the rock's in the ground; on a body without air its dust's.
    /// shortcut: a pipe in vacuum loses as in air at that temperature; radiation only there, when it matters.
    pub(super) fn cool_pipes(&mut self) {
        let (world, weather) = (&self.world, self.weather.as_ref());
        self.pipes.net.cool(|b| world.block_temp(b, super::tick::felt_live(world, weather, world.block_centre(b))).round() as i64);
    }

    /// Once a second, after the boilers' steam and before the look for bursts, each pipe or tank holding steam with a safety valve
    /// face to face lets out what is over the valve's pressure (`pipes::VALVE_BAR`, ADR 0445) to the air's water, as a steel boiler's
    /// unused steam goes. Returns the pressure each one let out at, hundredths of a bar.
    fn vent(&mut self) -> BTreeMap<PileKey, i64> {
        let valve = BLOCKS.id("safety valve");
        let cells: Vec<Block> = self.pipes.net.cells().map(|c| c.0).filter(|b| self.pipes.net.steam_bar(*b).is_some_and(|p| p > pipes::VALVE_BAR)).collect();
        let mut vented = BTreeMap::new();
        for b in cells {
            if !pipes::is_cell(self.world.block(b)) || !FACES.iter().any(|d| self.world.block(Block { pos: b.pos + *d, ..b }) == valve) {
                continue;
            }
            // (every grain over it out; the whole units the network's loose grains now make go to the air)
            vented.insert(key(b), self.pipes.net.steam_bar(b).unwrap_or(0));
            let n = self.pipes.net.vent(b, pipes::VALVE_BAR);
            self.book_steam(n);
        }
        vented
    }

    /// Every tick the pipes step as often as the water (`steps`); once a second the steel boilers boil (`boil`), the pipes beside a
    /// boiler take its steam and what none took of a steel boiler's goes to the air's water (ADR 0430), each thirsty portable boiler
    /// beside a pipe drinks from it, and everyone is told the pipes whose fill or pressure changed.
    pub(super) fn pipes(&mut self, steps: u32) {
        if self.pipes.cells.is_empty() && self.pipes.told.is_empty() && self.boilers.hearts.is_empty() {
            return;
        }
        self.pipe_net();
        for _ in 0..steps {
            self.pipes.net.step();
        }
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        self.cool_pipes();
        let mut left = self.boil();
        self.steam_up(&mut left);
        for (k, &n) in &left {
            if let Some(r) = self.boilers.boiled.get_mut(k) {
                r.2 = n;
            }
        }
        self.tell_boilers();
        self.book_steam(left.values().sum());
        let vented = self.vent();
        // (one a second, the furthest over: a line over together does not hurt one player many times at once; a tie the last in the cells' order)
        // (of those `pipe_burst` takes, ADR 0430: an inlet over its pressure would hide a pipe that bursts)
        let worst = self.pipes.net.cells().filter(|c| pipes::is_cell(self.world.block(c.0))).filter_map(|c| Some((c.0, self.pipes.net.over_at(c.0, pipes::burst(self.world.block(c.0)))?))).max_by_key(|c| c.1);
        self.pipes.burst.extend(worst.map(|c| c.0));
        // (a boiler drinks water only)
        let cells: Vec<(Block, i64)> = self.pipes.net.cells().filter(|c| self.pipes.net.water(c.0).unwrap_or(0) > 0).collect();
        for (b, _) in cells {
            let Some((at, room)) = self.thirsty(b, &FACES) else { continue };
            let take = self.pipes.net.units(b).unwrap_or(0).min(room);
            if take > 0 {
                self.pipes.net.add(b, -take);
                self.top_up(at, take);
            }
        }
        self.feed_machines();
        // (what moved through each clear pipe this second: its window shows it)
        let clear: Vec<Block> = self.pipes.cells.iter().filter(|c| pipes::is_clear(*c.1)).map(|c| unkey(*c.0)).collect();
        let flows: BTreeMap<PileKey, [i8; 3]> = clear.into_iter().map(|b| (key(b), self.pipes.net.flow(b, 1.0).map(|v| (v * 16.0).round() as i8))).collect();
        let mut now = BTreeMap::new();
        for (b, u) in self.pipes.net.cells() {
            let fill = (u * 100 / self.pipes.net.full(b).unwrap_or(FULL)).clamp(0, 100) as u8;
            // (its liquid's head times its density, [draft])
            let bar = (self.pipes.net.head(b).unwrap_or(0) - b.pos.z as i64 * U) as f64 / U as f64 * BAR_A_BLOCK * self.pipes.net.density(b).unwrap_or(1000.0) / 1000.0;
            // (a cell a valve let steam out of this second told at the pressure it blew at: its valve blows off on every client)
            let steam = vented.get(&key(b)).copied().or(self.pipes.net.steam_bar(b)).unwrap_or(0).clamp(0, u16::MAX as i64) as u16;
            let temp = self.pipes.net.temp(b).unwrap_or(0).clamp(i16::MIN as i64, i16::MAX as i64) as i16;
            let kind = self.pipes.net.kind(b).unwrap_or(engine::fluids::WATER);
            let seen = (fill, (bar * 100.0).round().clamp(0.0, u16::MAX as f64) as u16, steam, temp, flows.get(&key(b)).copied().unwrap_or_default(), kind);
            if seen != (0, 0, 0, 0, [0; 3], engine::fluids::WATER) {
                now.insert(key(b), seen);
            }
        }
        let mut news: Vec<(Block, u8, u16, u16, i16, [i8; 3], u8)> = now.iter().filter(|(k, s)| self.pipes.told.get(k) != Some(s)).map(|(k, s)| (unkey(*k), s.0, s.1, s.2, s.3, s.4, s.5)).collect();
        news.extend(self.pipes.told.keys().filter(|k| !now.contains_key(k)).map(|k| (unkey(*k), 0, 0, 0, 0, [0; 3], engine::fluids::WATER)));
        self.pipes.told = now;
        if !news.is_empty() {
            for c in &self.clients {
                c.link.send(ToClient::Pipes(news.clone()));
            }
        }
    }
}
