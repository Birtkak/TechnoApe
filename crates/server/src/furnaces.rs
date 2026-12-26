//! Server: furnaces in the world (ADR 0141): their slots, fires and work, stepped every tick.
use engine::notice::{Notice, Tone};
use super::*;
use engine::furnace::Furnace;
use engine::recipes::{mass, RECIPES};

/// A furnace's fire breathes once in this many ticks, up to this heat, W.
const BREATH: u64 = 5;
const BREATH_W: f64 = 200_000.0;
/// How much faster a wired machine works, and how much more it draws, with a magnet motor against it (the developer, 2026-12-24).
pub(super) const GEARED: f32 = 1.5;

pub(super) fn magnet_motor() -> u16 {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("magnet motor"));
    *ID
}

impl Server {
    /// Whether a living client with its feet at `feet` reaches the furnace at `at`: a block that exists, a furnace
    /// (`RECIPES.furnace`), its middle within `items::BENCH_REACH`.
    pub(super) fn reaches_furnace(&self, at: Block, feet: DVec3) -> bool {
        if let Some((k, c)) = self.aboard_at(at, feet) {
            return self.machine_aboard(k, c).is_some();
        }
        self.exists(at) && RECIPES.furnace(self.world.block(at)).is_some() && self.world.block_centre(at).distance(feet) <= items::BENCH_REACH
    }

    /// Client i chooses what the assembler at `at` makes (`ToServer::Choose`): alive, reaching it, and a recipe it knows (or none).
    /// What lies in it that the new recipe does not take, and what it made, goes to the player as far as there is room.
    pub(super) fn choose(&mut self, i: usize, at: Block, recipe: Option<String>) {
        let c = &self.clients[i];
        if c.vitals.dead.is_none() && self.reaches_furnace(at, c.phys.pos) {
            self.choose_at(i, at, recipe);
        }
    }

    /// `choose`, from however far: who asks may (`blueprint`, settings pasted).
    pub(super) fn choose_at(&mut self, i: usize, at: Block, recipe: Option<String>) {
        let Some(def) = self.furnace_at(i, at).filter(|d| d.assembles) else { return };
        if recipe.as_ref().is_some_and(|n| !RECIPES.assembly.contains_key(n)) {
            return;
        }
        let mut f = self.furnace_held(i, at);
        if f.choice == recipe {
            return;
        }
        (f.choice, f.work, f.doing) = (recipe, 0.0, None);
        self.alarms.touched(key(at));
        for k in 0..f.slots.len() {
            let Some(s) = f.slots[k] else { continue };
            if engine::furnace::INS.contains(&k) && f.takes(def, &RECIPES, s) {
                continue;
            }
            let left = items::give(&mut self.clients[i].slots, s);
            f.slots[k] = (left > 0).then_some(Stack { n: left, ..s });
            self.clients[i].inv_dirty |= left < s.n;
        }
        self.set_furnace(i, at, f);
    }

    /// The furnace client i names by `b`, one in the world or one aboard: what it can do, and what it holds now.
    pub(super) fn furnace_at(&self, i: usize, b: Block) -> Option<&'static engine::recipes::FurnaceDef> {
        match self.aboard_at(b, self.clients[i].phys.pos) {
            Some((k, c)) => self.machine_aboard(k, c),
            None => RECIPES.furnace(self.world.block(b)),
        }
    }

    pub(super) fn furnace_held(&self, i: usize, b: Block) -> Furnace {
        match self.aboard_at(b, self.clients[i].phys.pos) {
            Some((k, c)) => self.ships[k].furnaces.iter().find(|x| x.0 == c).map(|x| &x.1),
            None => self.furnaces.get(&key(b)),
        }
        .cloned()
        .unwrap_or_default()
    }

    pub(super) fn set_furnace(&mut self, i: usize, b: Block, f: Furnace) {
        if let Some((k, c)) = self.aboard_at(b, self.clients[i].phys.pos) {
            let all = &mut self.ships[k].furnaces;
            all.retain(|x| x.0 != c);
            if !f.idle() {
                all.push((c, f));
            }
        } else {
            self.furnaces.insert(key(b), f);
        }
    }

    /// Client i strikes the fire tool in hand on the furnace at `at` (`ToServer::Strike`, ADR 0283): alive, reaching
    /// it, and a tinder in its fuel slot or in the pack. When it catches (`Furnace::kindle`: fuel there, unlit, work
    /// unless an open fire) a pack's tinder is used (one in the fuel slot is what burns first) and the tool wears a
    /// use; otherwise nothing is used.
    pub(super) fn kindle(&mut self, i: usize, at: Block) {
        let Some(def) = RECIPES.furnace(self.world.block(at)) else { return };
        let Some(tinder) = ITEMS.named(items::TINDER) else { return };
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || c.spectator || !self.reaches_furnace(at, c.phys.pos) {
            return;
        }
        // no flame where the air holds too little oxygen (ADR 0311: Luna, a room burnt out), but in an electric machine
        if def.driven || def.powered || def.generates {
            return;
        }
        if super::fire::furnace_breath(&self.world, &self.world.ground(), &self.gas, at) < engine::fire::MIN_O2 {
            self.no_fire(i, "It will not catch: too little oxygen here.");
            return;
        }
        let f = self.furnaces.entry(key(at)).or_default();
        // (a spark tool's own spark needs no tinder: it is used as if one lay in the fuel)
        let sparks = items::tool(c.slots.get(c.hand as usize).copied().flatten()).is_some_and(|t| t.sparks());
        let in_fire = sparks || f.slots[engine::furnace::FUEL].is_some_and(|s| s.item == tinder);
        // (a fire that burns or is still hot needs no spark)
        if f.lit() {
            return;
        }
        // (why it would not catch, in the order a player puts it right)
        let need = if f.slots[engine::furnace::FUEL].is_none() {
            Some("Nothing to burn: put wood or charcoal in the fuel slot first.")
        } else if !def.open && f.wants(def, &RECIPES).is_none() {
            Some(if f.full(def, &RECIPES).is_some() {
                "It is full: take out what is done first."
            } else if engine::furnace::INS.iter().any(|&k| f.slots[k].is_some()) {
                "It can't work on this: something is missing, or there is too little of it."
            } else {
                "Nothing to heat: put something it can work on in it first."
            })
        } else if !in_fire && items::count(&c.slots, tinder) == 0 {
            Some("No tinder: lay 2 plant fibre side by side in the crafting grid.")
        } else {
            None
        };
        if let Some(why) = need {
            self.no_fire(i, why);
            return;
        }
        let mut moved = Vec::new();
        if !f.kindle(def, &RECIPES, &mut moved) {
            return;
        }
        self.fires_changed.push((at, true));
        // what it lit, and a pack's tinder, take their carbon's oxygen out of the air (ADR 0333)
        let lit = fuel_burnt(&moved) + if in_fire { 0.0 } else { fuel_burnt(&[(tinder, -1)]) };
        if let Some(a) = self.atmos_mut(at.body as usize) {
            a.burn_fuel(lit);
        }
        self.smokes(at, smoke_of(&moved) + if in_fire { 0.0 } else { smoke_of(&[(tinder, -1)]) });
        let c = &mut self.clients[i];
        if !in_fire {
            items::take(&mut c.slots, tinder, 1);
            moved.push((tinder, -1));
        }
        for (item, d) in moved {
            *self.item_made.entry(item).or_default() += d;
            *self.matter_out.entry("fire").or_default() -= d as f64 * mass(item);
        }
        let k = c.hand as usize;
        let worn = c.slots[k].map_or(AIR, |s| s.item);
        if !c.creative && c.uses_up() && items::wear(&mut c.slots[k]) {
            *self.item_made.entry(worn).or_default() -= 1;
            *self.matter_out.entry("worn").or_default() += mass(worn);
            self.events.push(Event::Worn { item: worn, by: c.player.id });
        }
        (c.inv_dirty, c.swing) = (true, c.swing.wrapping_add(1));
    }

    /// Tells player `i` why their spark lit nothing, once in three seconds at most.
    fn no_fire(&mut self, i: usize, why: &str) {
        let c = &mut self.clients[i];
        if c.fire_said == 0 || self.tick >= c.fire_said + 3 * TICK_HZ as u64 {
            c.fire_said = self.tick.max(1);
            c.tell(Notice::told(Tone::Care, "fire", why));
        }
    }

    /// How fast the wired machine at `b` works for a magnet motor on one of its faces (a big one's on its interface): `GEARED`, or 1; looked at
    /// again every second. More than one do no more.
    pub(super) fn geared(&mut self, b: Block) -> f32 {
        let k = key(b);
        if let Some((_, by)) = self.gears.get(&k).filter(|g| self.tick < g.0 + TICK_HZ as u64) {
            return *by;
        }
        let by = if engine::pipes::FACES.iter().any(|d| self.world.block(Block { pos: b.pos + *d, ..b }) == magnet_motor()) { GEARED } else { 1.0 };
        self.gears.insert(k, (self.tick, by));
        by
    }

    /// What the sun reaches in the solar furnace at `b` (`FurnaceDef::sun_share`; 0 in shadow), looked at again every second.
    fn sun_drive(&mut self, b: Block, def: &engine::recipes::FurnaceDef) -> f32 {
        if let Some((at, share)) = self.suns.get(&key(b)) {
            if self.tick < at + TICK_HZ as u64 {
                return *share;
            }
        }
        let (flux, cos, seen) = engine::power::sunlight(&self.world, b);
        let share = if seen && cos > 0.0 { def.sun_share(flux) } else { 0.0 };
        self.suns.insert(key(b), (self.tick, share));
        share
    }

    /// Every furnace one tick on, in the order of their cells: one whose block is no furnace any more (dug,
    /// replaced) lays what it held there, nothing lost; the rest step (`Furnace::step`), the ledger moving with
    /// what they use and make, and drop out of the list when idle. A fire lit or gone out is told to everyone;
    /// an open window, to its player each tick it changed; one walked away from (or gone) closes.
    pub(super) fn furnaces(&mut self) {
        let dt = self.dt as f32;
        let keys: Vec<PileKey> = self.furnaces.keys().copied().collect();
        let watched = super::gas::Watched::new(&self.clients);
        // (the open air of the columns the fires stand in: nothing here edits a block)
        let mut kept = engine::world::Gaps::default();
        for k in keys {
            let b = unkey(k);
            // (a body not loaded yet reads as air: its furnaces wait for it, their stacks not laid at the spawn)
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            let Some(def) = RECIPES.furnace(self.world.block(b)) else {
                let f = self.furnaces.remove(&k).unwrap();
                self.suns.remove(&k);
                if f.burning() {
                    self.fires_changed.push((b, false));
                }
                self.lay(b, f.slots.into_iter().flatten().collect(), (0, 0));
                continue;
            };
            // an open fire is not solid: water in its cell puts it out, as it does a torch (the review of
            // bugs/2026-11-30_19-47-34)
            let wet = def.open && self.world.water_surface(self.world.block_centre(b) - phys::up(&self.world, self.world.block_centre(b)) * 0.4).is_some();
            // a fire burning chokes where the air holds too little oxygen, and needs a spark again (ADR 0311); near a
            // player it breathes its oxygen out of the near gas, as a spreading fire does, so a sealed room runs out.
            // A driven or powered machine burns nothing, so needs none.
            // (a generator lights itself, so it looks first: where nothing burns it would light can after can and choke on each)
            let burning = self.furnaces[&k].burning();
            let starts = def.generates && !burning && self.furnaces[&k].slots[engine::furnace::FUEL].is_some() && self.elec.asked(k) > 0.0 && def.breathes(&RECIPES);
            let breathes = starts || burning && def.breathes(&RECIPES);
            let ground = self.world.ground_kept(std::mem::take(&mut kept));
            // (by turns, `BREATH` ticks' worth at once: what one draws in that quarter of a second is a hundredth of what is there,
            // but a plant's megawatts, which breathe each tick)
            let ticks = if def.hrr > BREATH_W { 1 } else { BREATH };
            let turn = (self.tick + b.pos.x as u64 + b.pos.y as u64 * 3 + b.pos.z as u64 * 2).is_multiple_of(ticks);
            let choked = breathes && turn && super::fire::furnace_breath(&self.world, &ground, &self.gas, b) < engine::fire::MIN_O2;
            if breathes && turn && !choked && watched.follows(&self.world, &ground, b) {
                super::fire::breathe_out(&self.world, &ground, &mut self.gas, b, ticks as f64 * def.hrr * if def.generates { self.elec.asked(k).max(0.1) } else { 1.0 });
            }
            kept = ground.kept.map(std::cell::RefCell::into_inner).unwrap_or_default();
            let burns = self.reactor_burns(b, self.world.block(b));
            let drive = if let Some(r) = burns {
                r as f32
            } else if def.suns > 0.0 {
                self.sun_drive(b, def)
            } else if def.generates {
                // (a hot casing slows it, as any machine: `cooling`)
                if starts && (choked || !turn) { 0.0 } else { self.elec.asked(k) as f32 }
            } else if def.driven || def.powered { self.shafts.drive(k).max(self.elec.share(k)) } else { self.shafts.blast(&self.world, def, b) };
            // a machine that works the air (Mars's reactor) stands idle where the air is not the gas it takes
            let airs = RECIPES.works_of(Some(def.block)).any(|w| !w.air.is_empty());
            let mix = self.world.gases.get(b.body as usize).copied().flatten().or(self.world.rows[b.body as usize].gases).map(|a| a.mix);
            let drive = if airs && self.furnaces[&k].wants(def, &RECIPES).is_some_and(|w| !w.breathes(mix)) { 0.0 } else { drive };
            // one that works in one kind of place alone (Titan's methane pump), or by a geyser's blow in place of wire
            let drive = match def.stands.map(|p| (p, p.drive(&self.world, b))) {
                Some((_, None)) => 0.0,
                Some((engine::recipes::Stands::Geyser, Some(blow))) => blow as f32,
                _ => drive,
            };
            // (the catchers on one jet share what it throws)
            let share = if def.stands == Some(engine::recipes::Stands::Geyser) { self.catch_share(b, def.block) } else { 1.0 };
            // (a shaft, the sun and a fire do no more for a motor beside them)
            let geared = if (def.driven || def.powered) && burns.is_none() && self.elec.share(k) > 0.0 { self.geared(b) } else { 1.0 };
            // (a steel boiler's heat is its pressure: ADR 0402)
            let pressed = self.pressed(b, def);
            let def = pressed.as_ref().unwrap_or(def);
            let f = self.furnaces.get_mut(&k).unwrap();
            let was = f.burning();
            if wet || choked {
                f.douse();
            }
            // water a work takes out of a container leaves the world's water as steam: booked as removed
            let water = |f: &engine::furnace::Furnace| f.slots.iter().flatten().filter(|s| ITEMS.get(s.item).and_then(|d| d.full.as_ref()).is_some_and(|w| w.0 == "water")).map(|s| s.payload as i64).sum::<i64>();
            let before = water(f);
            let fuel = f.slots[engine::furnace::FUEL];
            let moved = f.step(def, &RECIPES, dt * share * geared, drive);
            let burnt = burnt(fuel, f.slots[engine::furnace::FUEL]);
            let (lit, smoke) = (fuel_burnt(&burnt), smoke_of(&burnt));
            self.removed += before - water(f);
            if let Some(f) = burnt.first().filter(|_| !def.open) {
                self.factory.burnt(k, def.block, f.0);
            }
            self.factory.note(self.tick, k, def.block, &moved);
            if !def.generates && !def.open && !engine::boiler::formed(def.block) {
                self.alarms.made(self.tick, k, &moved);
            }
            for (item, d) in moved {
                *self.item_made.entry(item).or_default() += d;
                if let Some(w) = self.worked.as_mut().filter(|_| d > 0) {
                    *w.entry(item).or_default() += d as u64;
                }
                // what burnt and the melts' slag leave the items (lane C's matter)
                *self.matter_out.entry("fire").or_default() -= d as f64 * engine::recipes::mass(item);
            }
            if f.burning() != was {
                self.fires_changed.push((b, f.burning()));
            }
            let heat = f.heat;
            if f.idle() {
                self.furnaces.remove(&k);
                self.suns.remove(&k);
            }
            if pressed.is_some() {
                self.strained(b, heat);
            }
            if lit > 0.0 {
                if let Some(a) = self.atmos_mut(b.body as usize) {
                    a.burn_fuel(lit);
                }
                self.smokes(b, smoke);
            }
        }
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let Some(b) = c.furnace else { continue };
            if c.vitals.dead.is_some() || !self.reaches_furnace(b, c.phys.pos) {
                (self.clients[i].furnace, self.clients[i].sent_furnace) = (None, None);
                continue;
            }
            let f = self.furnace_held(i, b);
            let c = &mut self.clients[i];
            if c.sent_furnace.as_ref() != Some(&f) {
                c.link.send(ToClient::Furnace { at: b, f: f.clone() });
                c.sent_furnace = Some(f);
            }
        }
        // every furnace's heat to everyone as it passes a step; one gone or cold again as 0 (ADR 0276)
        let mut heats = Vec::new();
        for (k, f) in &self.furnaces {
            // (finer where steam's pressure is read from it, ADR 0402)
            let fine = (engine::boiler::STEAM - 5.0..engine::boiler::BURST_WELDED + 5.0).contains(&f.heat);
            let by = if fine { 2.0 } else { engine::net::HEAT_STEP };
            let step = ((f.heat / by).round() * by) as u16;
            let step = if f.heat <= engine::furnace::AIR_C + engine::net::HEAT_STEP { 0 } else { step };
            if self.heats.get(k).copied().unwrap_or(0) != step {
                heats.push((unkey(*k), step));
            }
        }
        heats.extend(self.heats.keys().filter(|k| !self.furnaces.contains_key(k)).map(|k| (unkey(*k), 0)));
        if !heats.is_empty() {
            for &(b, h) in &heats {
                match h {
                    0 => self.heats.remove(&key(b)),
                    h => self.heats.insert(key(b), h),
                };
            }
            for c in &self.clients {
                c.link.send(ToClient::Heats(heats.clone()));
            }
        }
        // the furnaces with a crucible in them, to everyone as it changes (ADR 0325: drawn in the fire)
        // (the slot alone: `fits` lets only the furnace's own crucible in, and no block lookup flickers on an unloaded body)
        let pots: BTreeSet<PileKey> = self.furnaces.iter().filter(|(_, f)| f.slots[engine::furnace::CRUCIBLE].is_some()).map(|(k, _)| *k).collect();
        if pots != self.pots {
            let changed: Vec<(Block, bool)> = pots.symmetric_difference(&self.pots).map(|k| (unkey(*k), pots.contains(k))).collect();
            for c in &self.clients {
                c.link.send(ToClient::Pots(changed.clone()));
            }
            self.pots = pots;
        }
        // (what burns, for the felt temperature's rays: ADR 0251; rebuilt so a loaded save's fires count too)
        self.world.fires.clear();
        self.world.fires.extend(self.furnaces.iter().filter(|(_, f)| f.burning()).map(|(k, _)| unkey(*k)));
        // (a burning cell dug or built over is no fire at once, though `Fires::step` lets it go at its own second)
        let w = &self.world;
        let lit: Vec<Block> = self.burning.cells().filter(|&b| self.burning.get(b).is_some_and(|f| w.block(b) == f.fuel)).collect();
        self.world.fires.extend(lit);
        if !self.fires_changed.is_empty() {
            let fires = std::mem::take(&mut self.fires_changed);
            self.events.extend(fires.iter().map(|&(at, on)| Event::Fire { at, on }));
            for c in &self.clients {
                c.link.send(ToClient::Fires(fires.clone()));
            }
        }
    }

    /// The furnaces and the cells of fire that spreads burning now: what a joining client is told.
    pub(super) fn fires(&self) -> Vec<(Block, bool)> {
        self.furnaces.iter().filter(|(_, f)| f.burning()).map(|(k, _)| (unkey(*k), true)).chain(self.burning.cells().map(|b| (b, true))).collect()
    }

    /// The furnace at `at`'s slots (a fresh one's when none is kept).
    pub(super) fn furnace_slots(&self, at: Block) -> Vec<Slot> {
        self.furnaces.get(&key(at)).map_or_else(|| Furnace::default().slots, |f| f.slots.clone())
    }
}

/// What a step took from a furnace's fuel slot (`was`, `now` after it), as `moved` has it: what burned. `moved` alone does not say: a
/// sawmill's log and a coke oven's coal are its work's input, not its fire's.
fn burnt(was: Slot, now: Slot) -> Vec<(u16, i64)> {
    let Some(s) = was else { return Vec::new() };
    let left = now.filter(|n| n.item == s.item).map_or(0, |n| n.n);
    if left < s.n { vec![(s.item, left as i64 - s.n as i64)] } else { Vec::new() }
}

/// kg of smoke the fuel a furnace's step or kindling used gives off (`Fuel::smoke`), at the day clock's pace: a works smokes all day.
fn smoke_of(moved: &[(u16, i64)]) -> f64 {
    let kg = |&(item, d): &(u16, i64)| if d < 0 { RECIPES.fuel(item).map_or(0.0, |x| engine::atmos::smoke_kg(-d as f64 * x.energy, x.smoke)) } else { 0.0 };
    moved.iter().map(kg).sum::<f64>() * engine::atmos::DAY_PACE
}

/// The kilograms of fuel a furnace's step or kindling used (`moved`'s fuels taken): what takes its carbon's oxygen out
/// of the body's air, as CO2 (ADR 0333).
fn fuel_burnt(moved: &[(u16, i64)]) -> f64 {
    moved.iter().filter(|&&(item, d)| d < 0 && RECIPES.fuel(item).is_some_and(|x| x.leaves.is_none())).map(|&(item, d)| -d as f64 * engine::recipes::mass(item)).sum()
}
