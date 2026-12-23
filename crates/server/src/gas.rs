//! Server: the gas near the ground (ADR 0254, `engine::gas`), stepped each tick while it holds cells or lava near a
//! player heats the air over it (ADR 0257); the warm cells near each player sent to it once a second, and every cell near it for the 3D gas overlay (ADR 0337).
use super::*;
use glam::IVec3;

/// Lava within this of a player heats the air over it, and the warm air within it is sent to that player, m.
const REACH: f64 = 24.0;
/// How near a player a cell of a room a habitat air unit keeps is told it, m: past the client's lamps' reach (48 m), as its torches burn by it
/// (`World::flame_out`).
const ROOM_REACH: f64 = 64.0;
/// Cells farther than this from every player are given back to the air at rest once a second, m.
/// shortcut: the store follows players, not the whole world: a plume off unwatched lava is not followed.
pub(crate) const KEEP: f64 = 40.0;
/// Where the players (and their camera drones) are, for what machines let out into the air near them.
pub(crate) struct Watched(Vec<DVec3>);

impl Watched {
    pub(crate) fn new(clients: &[Client]) -> Watched {
        Watched(clients.iter().flat_map(|c| c.stands()).collect())
    }
    /// Whether the near gas follows what a machine or a fire in cell b lets out: within `KEEP` of a player, and past `REACH`
    /// only where a roof, walls or a pit keep it. Out in the open that far off it would be gone in the sky before anyone
    /// breathed, felt or saw it (the warm air and the gas a player is sent end at `REACH`), so no cells are made for it.
    pub(crate) fn follows(&self, w: &World, g: &engine::world::Solid, b: Block) -> bool {
        let at = w.block_centre(b);
        let d = self.0.iter().map(|p| (at - *p).length()).fold(f64::MAX, f64::min);
        d < REACH || d < KEEP && !engine::gas::airy(g, World::col(b), b.pos.z)
    }
}

/// Air this much warmer than at rest is sent, K (the store's rest tolerance).
const SENT_K: f64 = 0.5;

impl Server {
    /// One tick of the near gas: once a second the lava surfaces near players found and what is far from them given
    /// back; every tick the surfaces' free convection put in and the store stepped.
    pub(crate) fn gas_tick(&mut self) {
        let second = self.tick.is_multiple_of(TICK_HZ as u64);
        if second {
            self.gas_sources = self.lava_near();
            self.gas_fires = self.fires_near();
        }
        if self.gas_sources.is_empty() && self.gas_fires.is_empty() && self.gas.is_empty() && !self.gas_sent && self.gas_due.is_empty() && self.world.rooms.is_empty() {
            return;
        }
        let Server { world, weather, airs, gas, gas_sources, gas_fires, gas_due, clients, force, .. } = self;
        let skies = crate::skies::Skies { home: weather.as_ref(), others: airs };
        // the air at rest the gas takes: the live air grid's on the planet, as the water's phases go by
        let live = |c: engine::liquid::Col, z: f64| {
            let w = skies.of(c.body() as usize)?;
            let b0 = &world.bodies[c.body() as usize];
            let d = b0.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5);
            Some(w.here(d, b0.layer_r(z) - b0.sea.map_or(b0.radius, |s| b0.layer_r(s))).temp as f64)
        };
        let mut g = world.ground();
        g.air = Some(engine::world::Air { sky: &world.sky, t: world.time, temp: Some(&live), humid: None });
        // The planet's air at rest under the live air is the weather's view's (its theta) and the rock's, whatever the
        // hour: kept from step to step until the next landing or a /heat; given before the sources, which may make
        // cells (and the planet's whole air, ADR 0333).
        // (one body's at a time: its cells', else the first source's; cells on two at once are asked anew each step)
        let on = gas.body().or(gas_sources.first().or(gas_fires.first()).map(|s| s.0.body())).unwrap_or(0);
        let air = world.gases.get(on as usize).copied().flatten().map_or(0, |g| g.pa.to_bits() ^ g.mix[engine::gas::O2].to_bits().rotate_left(13) ^ g.mix[engine::gas::CO2].to_bits().rotate_left(29));
        // (a body without live air has the sky's, which the sun warms a little all day: asked again every 10 s, as live air lands)
        let key = Some((on, air ^ skies.of(on as usize).map_or((world.time / 10.0).floor().to_bits(), |w| w.view().hash ^ w.view().t.to_bits().rotate_left(21) ^ (w.heat.to_bits() as u64).rotate_left(42))));
        gas.key(key);
        // What was let out since (ADR 0332): in its cell, or the first open one over it; none where there is no air
        // (Luna: it is gone to space). None farther than `KEEP` from every player: the store follows players, and steam
        // off a sea of lava far from anyone made cells over the whole planet each tick (bugs/2026-12-09_19-36-03).
        let near = |b: Block| clients.iter().flat_map(|c| c.stands()).any(|p| (world.block_centre(b) - p).length() < KEEP);
        let mut runs = engine::gas::Runs::default();
        for (b, s, kg, t) in gas_due.drain(..).filter(|d| near(d.0)) {
            let c = engine::world::World::col(b);
            let _ = (b.pos.z..b.pos.z + 4).any(|z| gas.release_in(&g, c, z, s, kg, t, &mut runs));
        }
        for &(c, z, t) in gas_sources.iter().chain(gas_fires.iter()) {
            gas.hot_surface(&g, c, z, t);
        }
        let centre = |(c, z): (engine::liquid::Col, i32)| world.block_centre(Block { body: c.body(), face: c.face(), pos: IVec3::new(c.i(), c.j(), z) });
        let players: Vec<DVec3> = clients.iter().flat_map(|c| c.stands()).collect();
        let kept = |p| {
            let x = centre(p);
            players.iter().any(|q| (x - *q).length() < KEEP)
        };
        // the surface wind over a column that stirs the open air's cells back to rest (its speed; `/weather`'s least)
        let wind = |c: engine::liquid::Col| {
            let Some(w) = skies.of(c.body() as usize) else { return 0.0 };
            let b0 = &world.bodies[c.body() as usize];
            let [e, n] = w.view().wind[w.column(b0.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5))];
            force.filter(|_| c.body() == 0).map_or(e.hypot(n), |f| e.hypot(n).max(f.wind)) as f64
        };
        gas.step_within(&g, key, &kept, &wind);
        if !second {
            return;
        }
        gas.retain(kept);
        // (not a cell holding a fluid: the gas's cells take a fluid's layer for open, `Ground::gaps`; its heat is the
        // fluid's own there)
        let g = world.ground_kept(Default::default());
        let warm: Vec<(Block, f32, DVec3)> = gas
            .warm(SENT_K)
            .into_iter()
            .filter(|&((c, z), _)| world.water.kind_at(&g, c, z as f64 + 0.5).is_none())
            .map(|((c, z), _)| {
                let b = Block { body: c.body(), face: c.face(), pos: IVec3::new(c.i(), c.j(), z) };
                let t = gas.probe(c, z).map_or(0.0, |p| p.t - 273.15);
                (b, t as f32, centre((c, z)))
            })
            // (and the rooms a habitat air unit keeps, [draft])
            .chain(world.rooms.iter().map(|b| (*b, crate::luna::ROOM_C, world.block_centre(*b))))
            .collect();
        for c in clients.iter() {
            let near: Vec<(Block, f32)> = warm.iter().filter(|w| (w.2 - c.phys.pos).length() < REACH).map(|w| (w.0, w.1)).collect();
            c.link.send(ToClient::WarmAir(near));
            c.link.send(ToClient::Rooms(world.rooms.iter().filter(|b| (world.block_centre(**b) - c.phys.pos).length() < ROOM_REACH).copied().collect()));
        }
        // every cell near each player the 3D gas overlay shows, as it is off its rest (ADR 0337; not one off only in
        // pressure: a release's wave wakes thousands)
        let off: Vec<(engine::gas::Sent, DVec3)> = gas
            .excess()
            .into_iter()
            .filter(|&(p, ..)| players.iter().any(|q| (centre(p) - *q).length() < REACH))
            .filter(|&((c, z), m, rest, _)| engine::gas::seen(&m, rest).is_some() && world.water.kind_at(&g, c, z as f64 + 0.5).is_none())
            .map(|((c, z), m, rest, pa)| ((Block { body: c.body(), face: c.face(), pos: IVec3::new(c.i(), c.j(), z) }, m, rest, pa), centre((c, z))))
            .collect();
        for c in clients.iter() {
            let mut near: Vec<(f64, usize)> = off.iter().enumerate().map(|(k, o)| ((o.1 - c.phys.pos).length(), k)).filter(|d| d.0 < REACH).collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            c.link.send(ToClient::Gas(near.iter().take(engine::gas::SENT_MAX).map(|&(_, k)| off[k].0).collect()));
        }
        // the server's own felt temperatures take the warm air as the clients' do (ADR 0303: the air warms the ape)
        world.warm_air = warm.iter().map(|w| (w.0, w.1)).collect();
        self.gas_sent = !warm.is_empty() || !off.is_empty();
    }

    /// The flames within `REACH` of a player (ADR 0303: a fire warms the air around it, and the air the ape): each
    /// burning cell (fire that spreads) as a surface at its flame's heat under the cell over it, and each burning
    /// furnace or campfire (`World::fires`) at its top heat under the cell over it.
    /// shortcut: a closed furnace's shell at its fire's top heat, and a flame's heat given by free convection off
    /// one square metre (lava's rule), not its whole heat release; until furnaces' rows carry a shell.
    pub(crate) fn fires_near(&self) -> Vec<(engine::liquid::Col, i32, f64)> {
        let w = &self.world;
        let near = |b: &Block| self.clients.iter().any(|c| (w.block_centre(*b) - c.phys.pos).length() < REACH);
        // (a burning cell keeps its block: its flame is the fire block's heat)
        let flame = BLOCKS.get(engine::fire::id()).map_or(800.0, |d| d.radiates as f64);
        let heat = |b: Block| engine::recipes::RECIPES.furnace(w.block(b)).map_or(flame, |f| f.top as f64);
        let mut out: Vec<_> = w.fires.iter().copied().filter(near).map(|b| (engine::world::World::col(b), b.pos.z + 1, heat(b))).collect();
        out.sort_by_key(|a| (a.0, a.1));
        out.dedup_by(|a, b| (a.0, a.1) == (b.0, b.1));
        out
    }

    /// The open surfaces of glowing fluid (lava) within `REACH` of a player: the place over each and its heat, C.
    /// shortcut: the tiles of the player's own face only, so lava over a face's edge from a player heats no air.
    pub(crate) fn lava_near(&self) -> Vec<(engine::liquid::Col, i32, f64)> {
        let w = &self.world;
        let rows = engine::fluids::FLUIDS.now();
        let g = w.ground();
        // by the place over each surface: a pocket of lava under a lake's column and the lake both count, once each
        let mut out: engine::world::FxMap<(engine::liquid::Col, i32), f64> = Default::default();
        for c in &self.clients {
            let p = c.phys.pos;
            let at = w.block_at(p);
            let body = &w.bodies[at.body as usize];
            if body.gas || !w.loaded(at.body as usize) {
                continue;
            }
            let r = REACH as i32 + 1;
            let near = |b: Block| (w.block_centre(b) - p).length() < REACH;
            // stored lava (poured, flowed, a crater's lake once it was touched)
            let tiles = w.water.wet_tiles(at.body, at.face, (at.pos.x - r).max(0), (at.pos.y - r).max(0), 2 * r);
            for (col, z, kind) in w.water.glowing_in(&tiles) {
                let b = Block { body: col.body(), face: col.face(), pos: IVec3::new(col.i(), col.j(), z) };
                if near(b) {
                    out.insert((col, z + 1), w.fluid_temp(b, kind, None));
                }
            }
            // a live crater's lake, by its formula where it is not stored
            let Some(lava) = rows.kind("lava") else { continue };
            for cr in body.craters().iter().filter(|cr| cr.face == at.face) {
                let Some(lake) = cr.lake else { continue };
                // (within the player's square of columns first, as the stored lava's tiles: a lake's thousands of
                // columns asked their gaps for each of 50 players were 220-410 ms of a tick once a second)
                // in columns of the width here, with half again for narrower ones toward a corner (the review: a
                // square of REACH columns missed lake within REACH metres where columns are under a metre)
                let rc = (1.5 * REACH / body.col_m(at.face as usize, at.pos.x as f64 + 0.5, at.pos.y as f64 + 0.5)).ceil() as i32 + 1;
                for &(i, j) in cr.lake_cols.iter().filter(|&&(i, j)| (i - at.pos.x).abs() <= rc && (j - at.pos.y).abs() <= rc) {
                    let col = engine::liquid::Col::new(at.body, at.face, i, j);
                    let b = Block { body: at.body, face: at.face, pos: IVec3::new(i, j, lake) };
                    if out.contains_key(&(col, lake)) || !near(b) {
                        continue;
                    }
                    // its surface's layer, open (not bridged, not stored: then counted above)
                    let gaps = engine::liquid::Ground::gaps(&g, col);
                    if !gaps.iter().any(|&(f, top)| lake >= f && lake < top) {
                        continue;
                    }
                    out.insert((col, lake), w.fluid_temp(Block { pos: IVec3::new(i, j, lake - 1), ..b }, lava, None));
                }
            }
        }
        out.into_iter().map(|((c, z), t)| (c, z, t)).collect()
    }
}
