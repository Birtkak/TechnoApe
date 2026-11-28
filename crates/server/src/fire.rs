//! Server: fire that spreads (ADR ????, `engine::fire`): what sets cells alight, and the fires' tick through the edits.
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

fn order(b: &Block) -> (u8, u8, i32, i32, i32) {
    (b.body, b.face, b.pos.x, b.pos.y, b.pos.z)
}

impl Server {
    /// One tick of the fires: struck cells lit, once a second the cells by lava's surfaces near players and over
    /// burning campfires heated, then the burning cells stepped (`Fires::step`, with the live air's rain and wind).
    /// Their edits go out with the tick's (`changed`), each an event.
    pub(super) fn burn(&mut self, changed: &mut Vec<(Block, u16)>) {
        let (seed, tick) = (self.seed, self.tick);
        let mut edits = Vec::new();
        for b in std::mem::take(&mut self.struck) {
            edits.extend(self.burning.light(&mut self.world, b, seed, tick));
        }
        if tick % fire::STEP == 0 {
            let w = &self.world;
            // the lava's top cell under each surface the gas found (ADR 0257), the cells beside it and over it, and
            // those beside the cell over it
            let mut hot: Vec<Block> = self
                .gas_sources
                .iter()
                .flat_map(|&(c, z, _)| {
                    let over = Block { body: c.body(), face: c.face(), pos: IVec3::new(c.i(), c.j(), z) };
                    let lava = Block { pos: over.pos - IVec3::Z, ..over };
                    fire::beside(w, lava).chain(fire::beside(w, over).filter(move |b| b.pos.z == over.pos.z)).collect::<Vec<_>>()
                })
                .collect();
            hot.sort_by_key(order);
            hot.dedup();
            edits.extend(self.burning.heat(&mut self.world, &hot, LAVA, seed, tick));
            let w = &self.world;
            let mut over: Vec<Block> = w.fires.iter().filter(|b| RECIPES.furnace(w.block(**b)).is_some_and(|f| f.open)).map(|b| Block { pos: b.pos + IVec3::Z, ..*b }).collect();
            over.sort_by_key(order);
            edits.extend(self.burning.heat(&mut self.world, &over, CAMPFIRE, seed, tick));
        }
        let Server { world, weather, burning, force, .. } = self;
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
        edits.extend(burning.step(world, seed, tick, &air));
        for (b, was, now) in edits {
            changed.push((b, now));
            self.events.push(Event::Edit { at: b, was, now, by: None });
        }
    }

    /// Client i strikes a fire tool on a block that burns (the bow drill on a log or leaves): alive, in reach, it is
    /// set alight in this tick's `burn`.
    pub(super) fn strike_alight(&mut self, i: usize, at: Block) {
        let c = &self.clients[i];
        if c.vitals.dead.is_none() && !c.spectator && self.world.block_centre(at).distance(c.phys.pos) <= items::BENCH_REACH {
            self.struck.push(at);
        }
    }
}
