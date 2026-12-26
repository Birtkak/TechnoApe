//! Server: fire that spreads (ADR 0286, `engine::fire`): what sets cells alight, and the fires' tick through the edits.
use super::*;
use engine::fire;
use engine::recipes::RECIPES;
use glam::IVec3;

/// Lava beside or under a cell that burns sets it alight by this many times its `catches` a second: a log in
/// about two seconds, leaves at once.
pub const LAVA: f64 = 10.0;
/// A burning open fire (a campfire) sets the cell right over it alight by this many times its `catches` a second,
/// and none beside it: leaves hung over it catch in about a minute, planks over it in four, a wall never.
pub const CAMPFIRE: f64 = 0.05;
/// A smoking cable sets the cells beside it alight by this many times its heat times their `catches` a second (ADR 0440;
/// taste default): a log (`catches` 0.05) beside one at heat 0.5 to 1 has a chance of 2.5 to 5 % a second, 20 to 40 s on average.
pub const CABLE: f64 = 1.0;

fn order(b: &Block) -> (u16, u8, i32, i32, i32) {
    (b.body, b.face, b.pos.x, b.pos.y, b.pos.z)
}

/// The air cells a fire in cell b breathes from: b and the six beside it, as near-gas places, and whether each holds a
/// block the air goes through (leaves, plants: solid but not opaque, burning or not: the review, a crown's inner cells
/// choked as the leaves round them caught).
/// shortcut: a porous cell reads the air at rest's, so a room packed with leaves never runs out; until the near gas
/// takes porous cells as its own.
fn breathes(w: &World, b: Block) -> impl Iterator<Item = (engine::liquid::Col, i32, bool)> + '_ {
    let porous = move |c: Block| {
        let m = w.block(c);
        c != b && m != fire::id() && BLOCKS.solid(m) && !BLOCKS.opaque(m)
    };
    std::iter::once(b).chain(fire::beside(w, b).collect::<Vec<_>>()).map(move |c| (World::col(c), c.pos.z, porous(c)))
}

/// Terra's oxygen where cell b is in a kept room (`World::in_room`).
// shortcut: a fire takes no oxygen from the unit's tanks, until fires indoors out there are worth counting
fn in_room(w: &World, b: Block) -> Option<f64> {
    w.in_room(b).then_some(0.21)
}

/// The most oxygen (`Gas::o2_share`) in the air cell b draws on (`breathes`): a kept room's, the near gas's where it holds a cell, else the air
/// at rest's; 0 where none is open or there is no air.
pub(super) fn breath(w: &World, gas: &engine::gas::Gas, b: Block) -> f64 {
    if let Some(o2) = in_room(w, b) {
        return o2;
    }
    let g = w.ground();
    breathes(w, b).filter_map(|(c, z, p)| gas.o2_share(&g, c, z, p)).fold(0.0, f64::max)
}

/// The oxygen a furnace's fire in cell b draws on: `breath`, but where neither b nor any cell beside it is open (a
/// furnace packed in among others or in a wall) the air at rest of its place, as its chimney and draught bring it
/// (the review of S11: such a furnace choked on an old save and could never be lit again); 0 on a body without air.
pub(super) fn furnace_breath(w: &World, g: &engine::world::Solid, gas: &engine::gas::Gas, b: Block) -> f64 {
    if let Some(o2) = in_room(w, b) {
        return o2;
    }
    let shares: Vec<f64> = breathes(w, b).filter_map(|(c, z, p)| gas.o2_share(g, c, z, p)).collect();
    if !shares.is_empty() {
        return shares.into_iter().fold(0.0, f64::max);
    }
    engine::gas::amb(g, World::col(b), b.pos.z).map_or(0.0, |a| a.o2())
}

/// A fire of `hrr` W in cell b breathes a tick's oxygen out of the near gas, by Thornton's rule, shared by the open
/// cells beside it, and gives back its CO2, mole for mole, and its smoke where it took it (ADR 0335): a closed room
/// fills. A spreading fire's (`burn`, `fire::HRR`) and a furnace's at its own (`furnaces`, ADR 0311).
pub(super) fn breathe_out(w: &World, g: &engine::world::Solid, gas: &mut engine::gas::Gas, b: Block, hrr: f64) {
    let kg = hrr / fire::J_PER_KG_O2 / TICK_HZ;
    let open: Vec<_> = breathes(w, b).filter(|&(c, z, _)| gas.o2_share(g, c, z, false).is_some()).collect();
    for &(c, z, _) in &open {
        let took = gas.take_o2(g, c, z, kg / open.len() as f64);
        let t = engine::gas::amb(g, c, z).map_or(293.15, |a| a.t);
        let o2 = engine::gas::SPECIES[engine::gas::O2].molar;
        gas.release(g, c, z, engine::gas::CO2, took / o2 * engine::gas::SPECIES[engine::gas::CO2].molar, t);
        gas.release(g, c, z, engine::gas::SMOKE, took * fire::SMOKE_PER_O2, t);
    }
}

/// The cells lava heats (`Fires::heat`, once a second): the lava's top cell under each surface the gas found (ADR 0257,
/// `sources`), the cells beside it and over it, and those beside the cell over it, that can catch where the air holds
/// enough oxygen.
pub(super) fn by_lava(w: &World, gas: &engine::gas::Gas, sources: &[(engine::liquid::Col, i32, f64)]) -> Vec<Block> {
    let mut hot: Vec<Block> = sources
        .iter()
        .flat_map(|&(c, z, _)| {
            let over = Block { body: c.body(), face: c.face(), pos: IVec3::new(c.i(), c.j(), z) };
            let lava = Block { pos: over.pos - IVec3::Z, ..over };
            fire::beside(w, lava).chain(fire::beside(w, over).filter(move |b| b.pos.z == over.pos.z)).collect::<Vec<_>>()
        })
        .collect();
    hot.sort_by_key(order);
    hot.dedup();
    // only what can catch asks the air (seven cells' each): round a scar's pool nearly none does, and asking all was
    // 30-42 ms once a second (docs/perf-debt.md); `Fires::heat` lights no other
    hot.retain(|&b| fire::catches(w.block(b)) > 0.0 && breath(w, gas, b) >= fire::MIN_O2);
    hot
}

impl Server {
    /// One tick of the fires: a fire placed this tick (creative, a command) taken in to burn out, the cells players
    /// stand in kept from catching, then once a second the cells by lava's surfaces near players and over
    /// burning campfires heated, then the burning cells stepped (`Fires::step`, with the live air's rain and wind).
    /// Their edits go out with the tick's (`changed`), each an event.
    pub(super) fn burn(&mut self, changed: &mut Vec<(Block, u16)>) {
        let (seed, tick) = (self.seed, self.tick);
        let mut edits = Vec::new();
        for &(b, _) in changed.iter().filter(|(_, m)| *m == fire::id()) {
            edits.extend(self.burning.adopt(&mut self.world, b, seed, tick));
        }
        let w = &self.world;
        self.burning.held = self.clients.iter().filter(|c| !c.spectator).flat_map(|c| phys::cells(w, c.phys.pos).collect::<Vec<_>>()).collect();
        if tick % fire::STEP == 0 {
            let hot = by_lava(&self.world, &self.gas, &self.gas_sources);
            self.burning.heat(&mut self.world, &hot, LAVA, seed, tick);
            let w = &self.world;
            let mut over: Vec<Block> = w.fires.iter().filter(|b| RECIPES.furnace(w.block(**b)).is_some_and(|f| f.open)).map(|b| Block { pos: b.pos + IVec3::Z, ..*b }).collect();
            over.sort_by_key(order);
            over.retain(|&b| fire::catches(w.block(b)) > 0.0 && breath(w, &self.gas, b) >= fire::MIN_O2);
            self.burning.heat(&mut self.world, &over, CAMPFIRE, seed, tick);
            // a smoking cable (ADR 0440, found by the last second's power step) heats what can catch beside it, with air
            for (c, h) in std::mem::take(&mut self.elec.hot) {
                let w = &self.world;
                // (dug or melted since)
                if !engine::power::MACHINES.of(w.block(c)).is_some_and(|m| matches!(m.kind, engine::power::Kind::Wire { .. })) {
                    continue;
                }
                let by: Vec<Block> = fire::beside(w, c).filter(|&b| fire::catches(w.block(b)) > 0.0 && breath(w, &self.gas, b) >= fire::MIN_O2).collect();
                self.burning.heat(&mut self.world, &by, CABLE * h, seed, tick);
            }
        }
        let Server { world, weather, burning, force, gas, .. } = self;
        let air = |w: &World, b: Block| -> (f64, DVec3) {
            let Some(wx) = weather.as_ref().filter(|_| b.body == 0) else { return (0.0, DVec3::ZERO) };
            let b0 = &w.bodies[0];
            let d = b0.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5);
            let sea = b0.sea.map_or(b0.radius, |s| b0.layer_r(s));
            let h = wx.here(d, b0.layer_r(b.pos.z as f64) - sea);
            let h = force.map_or(h, |f| f.here(h, wx.view().theta[wx.column(d)]));
            let east = DVec3::Z.cross(d).try_normalize().unwrap_or(DVec3::X);
            (h.rain as f64, east * h.wind[0] as f64 + d.cross(east) * h.wind[1] as f64)
        };
        let gas_now: &engine::gas::Gas = gas;
        edits.extend(burning.step(world, seed, tick, &air, &|w: &World, b: Block| breath(w, gas_now, b)));
        // each fire breathes its oxygen out of the air beside it, a tick's worth at its heat by Thornton's rule, shared
        // by the open cells (bugs/2026-11-29_15-25-59): a closed room runs out, the open air flows back in. Only near a
        // player, where the near gas keeps its cells (the review: a far forest fire made thousands a second for nothing)
        // shortcut: a fire far from every player breathes the air at rest and never chokes, as the near gas is not there.
        let players: Vec<DVec3> = self.clients.iter().flat_map(|c| c.stands()).collect();
        let near = |b: &Block| players.iter().any(|p| (world.block_centre(*b) - *p).length() < super::gas::KEEP);
        for b in burning.cells().filter(near).collect::<Vec<_>>() {
            breathe_out(world, &world.ground(), gas, b, fire::HRR);
        }
        for (b, was, now) in edits {
            changed.push((b, now));
            self.events.push(Event::Edit { at: b, was, now, by: None });
        }
        // what caught and went out, told as a furnace's fire is (`furnaces`, this tick)
        let news = std::mem::take(&mut self.burning.news);
        self.fires_changed.extend(news);
    }

    /// Client i strikes a fire tool on a block that burns (the bow drill on a log or leaves), as on a furnace (ADR
    /// 0283): alive, in reach, with a tinder in the pack. When it catches the tinder is used and the drill wears a use
    /// (none in creative); otherwise nothing is used. Its edits go out in this tick's `burn`.
    pub(super) fn strike_alight(&mut self, i: usize, at: Block) {
        let Some(tinder) = ITEMS.named(items::TINDER) else { return };
        let c = &self.clients[i];
        // (a spark tool's own spark needs no tinder)
        let sparks = items::tool(c.slots.get(c.hand as usize).copied().flatten()).is_some_and(|t| t.sparks());
        if c.vitals.dead.is_some() || c.spectator || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH || !sparks && items::count(&c.slots, tinder) == 0 {
            return;
        }
        // no flame where the air holds too little oxygen (Luna, Mars, a room burnt out): nothing is used
        if breath(&self.world, &self.gas, at) < fire::MIN_O2 {
            return;
        }
        if self.burning.light(&mut self.world, at, self.seed, self.tick).is_empty() {
            return;
        }
        let c = &mut self.clients[i];
        if !sparks {
            items::take(&mut c.slots, tinder, 1);
            *self.item_made.entry(tinder).or_default() -= 1;
            *self.matter_out.entry("fire").or_default() += engine::recipes::mass(tinder);
        }
        let k = c.hand as usize;
        let worn = c.slots[k].map_or(AIR, |s| s.item);
        if !c.creative && c.uses_up() && items::wear(&mut c.slots[k]) {
            *self.item_made.entry(worn).or_default() -= 1;
            *self.matter_out.entry("worn").or_default() += engine::recipes::mass(worn);
            self.events.push(Event::Worn { item: worn, by: c.player.id });
        }
        (c.inv_dirty, c.swing) = (true, c.swing.wrapping_add(1));
    }
}
