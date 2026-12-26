//! Server: simple farming (ADR 0285, `engine::farm`): tilling and planting by the place button (`ToServer::Strike`),
//! and the crops in the world looked at every `farm::EVERY_S`.
use super::*;
use engine::farm;
use engine::recipes::mass;

impl Server {
    /// Whether client i's strike is farming: a hoe or a crop's item in hand.
    pub(super) fn farms(&self, i: usize) -> bool {
        let c = &self.clients[i];
        let st = c.slots.get(c.hand as usize).copied().flatten();
        items::tool(st).is_some_and(|t| t.tills()) || st.and_then(|s| ITEMS.get(s.item)).is_some_and(|d| d.crop.is_some())
    }

    /// Client i strikes what is in hand on block `at` (`farms`): alive, no spectator, within `REACH`, and the cell
    /// over `at` open. A hoe on dirt or grass tills it into farmland, a use of the hoe in survival (the cell over it
    /// written as air too, which hides the clutter generation laid there); a crop's item on farmland plants it, its
    /// first stage over the farmland, one of the item used in survival.
    pub(super) fn farm(&mut self, i: usize, at: Block, changed: &mut Vec<(Block, u16)>) {
        let c = &self.clients[i];
        let over = Block { pos: at.pos + glam::IVec3::Z, ..at };
        if c.vitals.dead.is_some() || c.spectator || !self.exists(over) || self.world.block_centre(at).distance(c.phys.pos) > REACH || self.world.block(over) != AIR {
            return;
        }
        let k = c.hand as usize;
        let Some(st) = c.slots[k] else { return };
        let was = self.world.block(at);
        let id = c.player.id;
        let edits: Vec<(Block, u16)> = if items::tool(Some(st)).is_some_and(|t| t.tills()) {
            // (nor under a pick-up lying there, which the farmland would hide)
            let year = engine::clutter::year(self.world.time, self.world.sky.year);
            let lies = engine::clutter::pickup_at(&self.world, over, self.world.time).is_some_and(|th| engine::clutter::lies(&engine::clutter::CLUTTER[th.row], self.taken.get(&key(over)).copied(), year));
            if !farm::tillable(was) || lies {
                return;
            }
            let c = &mut self.clients[i];
            if !c.creative && c.uses_up() && items::wear(&mut c.slots[k]) {
                *self.item_made.entry(st.item).or_default() -= 1;
                *self.matter_out.entry("worn").or_default() += mass(st.item) - c.slots[k].map_or(0.0, |l| mass(l.item));
                self.events.push(Event::Worn { item: st.item, by: id });
                if let Some(l) = c.slots[k] {
                    *self.item_made.entry(l.item).or_default() += 1;
                }
            }
            vec![(at, BLOCKS.id(farm::FARMLAND)), (over, AIR)]
        } else {
            let Some(crop) = ITEMS.get(st.item).and_then(|d| d.crop.as_ref()) else { return };
            // (never under water, as no block that hangs is placed there)
            if !farm::is_soil(was) || self.world.water_surface(self.world.block_centre(over)).is_some() {
                return;
            }
            let c = &mut self.clients[i];
            if !c.creative {
                items::take(&mut c.slots, st.item, 1);
                *self.item_made.entry(st.item).or_default() -= 1;
            }
            vec![(over, crop.stages[0])]
        };
        let c = &mut self.clients[i];
        (c.inv_dirty, c.swing) = (true, c.swing.wrapping_add(1));
        for (b, m) in edits {
            let was = self.world.block(b);
            self.world.set_block(b, m);
            changed.push((b, m));
            self.events.push(Event::Edit { at: b, was, now: m, by: Some(id) });
        }
    }

    /// Every `farm::EVERY_S`: each crop in the world looked at once, in the order of their cells (`farm::grow`):
    /// a stage on by its cell's roll, slower out of its best seasons (no slower where there are none, `farm::season`), none in air it does not grow in. A cell that holds no crop any
    /// more (dug) drops out of the list; `note_crops` puts every crop an edit makes on it.
    pub(super) fn grow(&mut self, changed: &mut Vec<(Block, u16)>) {
        let now = self.tick0.wrapping_add(self.tick);
        // a look for each look's ticks the clock passed this tick (it moved `warp`): a time warp's crops grow by the
        // world's time (bugs/2026-11-29_15-23-40), under any warp, a sleep's 120x too (the review of sleeping as a warp)
        let every = (farm::EVERY_S * TICK_HZ) as u64;
        let passed = now / every - now.saturating_sub(self.warp.max(1)) / every;
        if passed == 0 {
            return;
        }
        self.grow_saplings(passed, changed);
        self.ripen(passed, changed);
        self.regrow(passed);
        if self.crops.is_empty() {
            return;
        }
        let (t, year, seed) = (self.world.time, self.world.sky.year, self.seed as u64);
        let secs = farm::EVERY_S * passed as f64;
        for k in self.crops.clone() {
            let b = unkey(k);
            let m = self.world.block(b);
            if farm::crop_of(m).is_none() {
                self.crops.remove(&k);
                continue;
            }
            // (one off its farmland, placed so in creative, waits: only farmland grows a crop)
            if engine::fall::held_from(&self.world, b).is_none() {
                continue;
            }
            // (its bed's own water and light; air it still needs)
            let bed = farm::is_bed(self.world.block(Block { pos: b.pos - glam::IVec3::Z, ..b }));
            let body = &self.world.bodies[b.body as usize];
            let season = farm::season(body.dir(b.face as usize, b.pos.x as f64 + 0.5, b.pos.y as f64 + 0.5), t, year);
            let roll = farm::roll(seed, b, now);
            let grown = if bed { farm::grow_in_bed(m, roll, secs).filter(|_| !self.world.flame_out(b)) } else { farm::grow(m, season, self.world.block_temp(b, None), roll, secs) };
            if let Some(m2) = grown {
                self.world.set_block(b, m2);
                changed.push((b, m2));
                self.events.push(Event::Edit { at: b, was: m, now: m2, by: None });
            }
        }
    }

    /// The crops this tick's edits made (planted, grown, placed in creative, loaded) go on the list `grow` looks at.
    pub(super) fn note_crops(&mut self, changed: &[(Block, u16)]) {
        for &(b, m) in changed {
            if farm::crop_of(m).is_some() {
                self.crops.insert(key(b));
            }
            if crate::leaves::sapling_of(m).is_some() {
                self.saplings.insert(key(b));
            }
            if engine::biomes::ROWS.fruit_of(m).is_some_and(|f| f.unripe == m) {
                self.unripe.insert(key(b));
            }
        }
    }
}
