//! Server: digs, strikes, edits, rubble, piles and moving items.
use engine::notice::{Notice, Tone};
use super::*;
use super::water::water_in;
use engine::recipes::mass;

/// Whether nothing solid but `except` lies on the straight line from `a` to `b` (looked at every 5 cm).
pub(super) fn clear_line(w: &World, a: DVec3, b: DVec3, except: Block) -> bool {
    let n = ((b - a).length() / 0.05).ceil().max(1.0) as usize;
    (0..=n).map(|k| w.block_at(a + (b - a) * (k as f64 / n as f64))).all(|c| c == except || !BLOCKS.solid(w.block(c)))
}

/// How much bigger than its first boxes a loose stack lies (the developer, 2026-12-01: "a bit bigger").
const LOOSE_SCALE: f64 = 1.3;

/// A stack as a loose body (ADR 0341): a block's a 26 cm cube, a tool a long flat box, any other item a flat one
/// (the boxes below times `LOOSE_SCALE`), as heavy as its box of what it is made of (`recipes::density_of`), so it floats on what is denser.
/// shortcut: one box a kind, not its model's own bounds, and a stack weighs its box whatever its count.
pub(super) fn loose_of(st: Stack, wait: (u32, u64), mark: u64) -> engine::rigid::Loose {
    let size = if st.item < items::ITEM_BASE {
        DVec3::splat(0.2)
    } else if items::tool(Some(st)).is_some() {
        DVec3::new(0.42, 0.12, 0.05)
    } else {
        DVec3::new(0.25, 0.25, 0.06)
    } * LOOSE_SCALE;
    let kg = engine::recipes::density_of(st.item) * size.x * size.y * size.z;
    engine::rigid::Loose { stack: st, size, kg, wait, mark }
}

/// The mark a death's loose stacks carry for player `name` (FNV-1a of its name; never 0).
pub(super) fn mark_of(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)).max(1)
}

/// The answer where a chest's things still lie in a sign's cell.
const BUSY: &str = "the sign is not ready: write it again";

impl Server {
    /// Client i holds its dig on `at` now, or on nothing (ADR 0034; `edit::Hold` keeps a left shape's
    /// seconds), and the others are told.
    pub(super) fn dig(&mut self, i: usize, at: Option<Shape>) {
        let now = self.clock();
        let pos = DVec3::from_array(self.clients[i].player.pos);
        let at = at.filter(|s| s.sane() && !self.clients[i].creative && self.valid_shape(s, AIR, pos) && edit::dig_time(&self.world, s) > 0.0);
        let (world, c) = (&self.world, &mut self.clients[i]);
        if !c.hold.on(at, now) {
            return;
        }
        let tool = c.tool();
        let told = at.map(|s| (s, c.own().dig(edit::dig_time_with(world, &s, tool)))).filter(|(_, need)| *need > 0.0).map(|(s, need)| (s, (c.hold.held(&s, now) / need).min(1.0), 1.0 / need));
        self.tell_dig(i, told);
    }

    /// Every other player hears of client i's dig.
    pub(super) fn tell_dig(&self, i: usize, at: Option<(Shape, f32, f32)>) {
        let id = self.clients[i].player.id;
        for (k, o) in self.clients.iter().enumerate() {
            if k != i {
                o.link.send(ToClient::Digging { id, at });
            }
        }
    }

    /// Client `i` digs or places `shape`: all of it or none. False when the shape fails `valid_shape`, a
    /// survival dig was not held for its time, or a survival player cannot pay for every block it places.
    pub(super) fn edit(&mut self, i: usize, shape: &Shape, m: u16, put: Option<u16>, changed: &mut Vec<(Block, u16)>) -> bool {
        self.edit_from(i, shape, m, put, DVec3::from_array(self.clients[i].player.pos), changed)
    }

    /// The other half of `shape`, just placed of `m` by client i, when it builds in a mirror (ADR 0614): paid for as the first, and as far off as the
    /// mirror reaches.
    pub(super) fn mirrored(&mut self, i: usize, shape: &Shape, m: u16, changed: &mut Vec<(Block, u16)>) {
        let Some(mirror) = self.clients[i].mirror else { return };
        let Some(other) = mirror.shape(shape).filter(|s| s.fits(&self.world)) else { return };
        let first = Block { body: shape.body, face: shape.face, pos: shape.min };
        // shortcut: a cut piece's other half is another piece, which the one in hand does not pay for
        if engine::cut::is(m) {
            if !self.clients[i].busy(self.tick, 40) {
                self.clients[i].tell(Notice::new(Tone::Care, "mirror", "Mirror: one side only", "Cut pieces are not mirrored"));
            }
            return;
        }
        let put = (shape.min == shape.max).then(|| mirror.block(self.world.block(first)));
        let from = self.world.block_centre(Block { pos: (other.min + other.max) / 2, ..first });
        let short = !self.clients[i].creative && items::count(&self.clients[i].slots, m) < (other.size().x * other.size().y * other.size().z) as u32;
        if !self.edit_from(i, &other, m, put, from, changed) && short && !self.clients[i].busy(self.tick, 40) {
            self.clients[i].tell(Notice::new(Tone::Care, "mirror", "Mirror: one side only", "You have no more of this block"));
        }
    }

    /// `edit` reached from point `from`.
    fn edit_from(&mut self, i: usize, shape: &Shape, m: u16, put: Option<u16>, from: DVec3, changed: &mut Vec<(Block, u16)>) -> bool {
        if self.clients[i].vitals.dead.is_some() || !self.valid_shape(shape, m, from) {
            return false;
        }
        // (a player drone works where its robots reach, no farther)
        if !shape.cells().all(|b| self.avatar_reaches(i, b)) {
            self.out_of_reach(i);
            return false;
        }
        // a dig of one cell with snow in eighths on it takes the snow, not the block (ADR 0189)
        // shortcut: at once, whatever the block's dig time; the snow's own once a layer is a cell a ray can hit
        if m == AIR && shape.min == shape.max && self.world.snow.dig(Col::new(shape.body, shape.face, shape.min.x, shape.min.y), shape.min.z) {
            return true;
        }
        // a survival dig is taken once it was held for its time (ADR 0034), with the tool in hand (ADR 0110).
        // shortcut: the time held counts whatever was in hand meanwhile, so a tool taken up at the end of a
        // bare-hand hold digs at once; a hold per tool when that matters
        let (tool, id) = (self.clients[i].tool(), self.clients[i].player.id);
        if m == AIR && !self.clients[i].creative {
            let now = self.clock();
            let held = self.clients[i].hold.held(shape, now);
            let need = self.clients[i].own().dig(edit::dig_time_with(&self.world, shape, tool));
            if held + DIG_LAG_S + need * DIG_LAG_SHARE < need {
                return false;
            }
        }
        // a BlockCutter's piece goes down turned to the look (ADR 0420): its entry so turned, made when new
        let turned = if engine::cut::is(m) && shape.min == shape.max {
            let k = edit::look_turn(&self.world, Block { body: shape.body, face: shape.face, pos: shape.min }, self.clients[i].phys.fwd) as u8;
            let Some(c) = self.world.cuts.get(m).copied() else { return false };
            let Some(t) = self.piece(engine::cut::Cut { turn: k, ..c }) else { return false };
            Some(t)
        } else {
            None
        };
        // the pieces a dig takes, each as it was cut (turn 0), made now while the world may be changed
        if m == AIR {
            for b in shape.cells() {
                let old = self.world.block(b);
                if let Some(c) = self.world.cuts.get(old).copied().filter(|c| c.turn != 0) {
                    self.piece(engine::cut::Cut { turn: 0, ..c });
                }
            }
        }
        // a solid block never goes where it would trap a player (a spectator is in no cell: it passes through)
        let (world, clients) = (&self.world, &self.clients);
        // A block that turns goes down as the client drew it (its steps may lie seconds behind;
        // bugs/2026-12-06_15-04-53); else by its look here. The item is still `m`.
        let put = match put.filter(|&p| edit::turns_into(m, p)) {
            _ if turned.is_some() => turned.unwrap(),
            _ if m == AIR || shape.min != shape.max => m,
            Some(p) => p,
            None => edit::facing(world, Block { body: shape.body, face: shape.face, pos: shape.min }, m, clients[i].phys.fwd, None),
        };
        let cells = edit::changes(world, shape, put, |b| clients.iter().any(|c| !c.spectator && phys::holds(world, &c.phys, b)));
        // a block that hangs (a torch, ADR 0117) goes only where a floor or a wall holds it, and never into water
        if cells.iter().any(|&(b, _)| engine::fall::hangs_unheld(world, b, m)) {
            return false;
        }
        // a pole whose post or crossarm would hold a player or an animal is not placed ([draft], the review of 2026-12-18)
        if engine::lines::pole(put) && cells.iter().any(|&(b, _)| self.holds_anyone(&engine::lines::pole_pieces(world, b))) {
            return false;
        }
        // a cell of the pipes that would join two lines of two liquids, or a line too hot for it, is not laid ([draft])
        if m != AIR && self.pipes_join_badly(&cells) {
            return false;
        }
        let (world, clients) = (&self.world, &self.clients);
        // a block placed with its other half (a wooden door's top, ADR 0215; a bed's head, ADR 0287): that cell is
        // free too (on the face, air, no player, not another of the shape's cells), or nothing is placed
        let tops: Vec<(Block, u16)> = if BLOCKS.get(put).is_some_and(|d| d.above.is_some()) && m != AIR {
            let over: Vec<Option<(Block, u16)>> = cells.iter().map(|&(b, _)| edit::other_half(world, b, put)).collect();
            if over.iter().any(|o| o.is_none_or(|(o, _)| world.block(o) != AIR || cells.iter().any(|c| c.0 == o) || clients.iter().any(|c| !c.spectator && phys::holds(world, &c.phys, o)))) {
                return false;
            }
            over.into_iter().flatten().collect()
        } else {
            Vec::new()
        };
        let c = &mut self.clients[i];
        // a survival dig of rock or ore leaves its rubble in the cell (ADR 0093)
        let survival = !c.creative;
        let leave = |old: u16| if m == AIR { edit::dug(old, survival) } else { put };
        let mut drops = Vec::new();
        if !c.creative && !cells.is_empty() {
            if m == AIR {
                // bare hands take only loose blocks; the rest breaks into nothing unless the tool in hand takes it
                // (ADR 0034, 0110; rock leaves its rubble either way). Rubble goes into the slots (mining.md 4: no
                // pile to walk over); with no room for all of it the dig is refused and the rubble stays a block
                let (mut slots, mut taken) = (c.slots.clone(), Vec::new());
                // a block that yields items (coal's lumps) gives them by hand too, as its rubble did
                let takes = |d: &engine::blocks::Def| d.loose || d.yields.is_some() || tool.is_some_and(|t| t.takes(d));
                for &(b, old) in cells.iter().filter(|(_, old)| leave(*old) == AIR && BLOCKS.get(*old).is_some_and(takes)) {
                    // a door's top half dug with its lower one (a bed's head with its foot): the lower drops it, once
                    let pair = BLOCKS.get(old).is_some_and(|d| d.below.is_some()) && edit::partner(&self.world, b, old).is_some_and(|p| cells.iter().any(|c| c.0 == p));
                    // (a chip fab's cells pay nothing: the fab gone pays its one, `Server::fabs`)
                    if pair || crate::cooling::fab_part(old) {
                        continue;
                    }
                    if let Some((item, n)) = edit::yields(old) {
                        drops.extend(std::iter::repeat_n(item, n as usize));
                    } else if let Some(d) = engine::farm::drops(old, cell_hash(b, self.tick0.wrapping_add(self.tick))) {
                        // a crop (simple farming, ADR 0285): ripe 2 to 4 of its item, unripe its seed, dead nothing
                        drops.extend(d);
                    } else if let Some(c) = self.world.cuts.get(old) {
                        // a piece gives itself as it was cut (ADR 0420), made above
                        drops.push(self.world.cuts.id_of(&engine::cut::Cut { turn: 0, ..*c }).unwrap_or(old));
                    } else if BLOCKS.get(old).is_none_or(|d| d.rubble_of.is_none()) {
                        drops.push(BLOCKS.get(old).and_then(|d| d.drops).unwrap_or(old));
                        // what a generated cell holds besides its block (ADR 0097: flint in gravel)
                        drops.extend(edit::held(&self.world, b, old));
                    } else if items::give(&mut slots, Stack::new(old, 1)) > 0 {
                        c.tell(Notice::new(Tone::Care, "full", "You can carry no more", "Empty your pack into a chest, or wear a bigger one"));
                        return false;
                    } else {
                        taken.push(old);
                    }
                }
                // each cell the tool dug costs it a use (a hammer's shape as many); its last leaves nothing (ADR 0047,
                // 0110), the ledger's "worn away"
                let dug: Vec<&engine::blocks::Def> = tool.map_or(Vec::new(), |t| cells.iter().filter_map(|(_, old)| BLOCKS.get(*old).filter(|d| t.fits(d))).collect());
                let fit = dug.len();
                let worn = c.slots[c.hand as usize].map_or(AIR, |s| s.item);
                if let Some(t) = tool {
                    items::drew(&mut slots, t, &dug);
                }
                let fit = (0..fit).filter(|_| c.uses_up()).count();
                if (0..fit).any(|_| items::wear(&mut slots[c.hand as usize])) {
                    *self.item_made.entry(worn).or_default() -= 1;
                    *self.matter_out.entry("worn").or_default() += mass(worn) - slots[c.hand as usize].map_or(0.0, |l| mass(l.item));
                    self.events.push(Event::Worn { item: worn, by: id });
                    // what it leaves (a metal tool's stick) is in its slot now
                    if let Some(l) = slots[c.hand as usize] {
                        *self.item_made.entry(l.item).or_default() += 1;
                    }
                }
                c.slots = slots;
                for old in taken {
                    *self.item_made.entry(old).or_default() += 1;
                }
                c.vitals.dug(cells.len());
            } else {
                if !items::take(&mut c.slots, m, cells.len() as u32) {
                    return false;
                }
                *self.item_made.entry(m).or_default() -= cells.len() as i64;
            }
            c.inv_dirty = true;
        }
        // a survival dig on a crack loosens its neighbours along it into rubble too (ADR 0094), read before the
        // dig changes the world; and the roof over an opening it made too wide for its rock (ADR 0112)
        let loose: Vec<(Block, u16)> = if m == AIR && !c.creative {
            let mut loose: Vec<(Block, u16)> = cells.iter().flat_map(|&(b, old)| engine::crack::drop(&self.world, b, old).into_iter().map(move |n| (n, old))).filter(|(n, _)| !cells.iter().any(|c| c.0 == *n)).collect();
            let (dug, open): (Vec<Block>, Vec<Block>) = (cells.iter().map(|c| c.0).collect(), loose.iter().map(|c| c.0).collect());
            let roof = engine::crack::undercut(&self.world, &dug, &open);
            loose.extend(roof.into_iter().map(|b| (b, self.world.block(b))));
            loose
        } else {
            Vec::new()
        };
        // A two-block thing's dug half takes the other, dropping nothing; placed ones get their top half (ADR 0215).
        let halves: Vec<(Block, u16)> = if m == AIR { cells.iter().filter_map(|&(b, old)| edit::partner(&self.world, b, old)).map(|p| (p, AIR)).collect() } else { tops };
        for &(b, old) in cells.iter().chain(&loose) {
            let (m, was) = (leave(old), self.world.block(b));
            if was != m {
                self.world.set_block(b, m);
                changed.push((b, m));
                self.events.push(Event::Edit { at: b, was, now: m, by: Some(id) });
            }
        }
        if m != AIR {
            for &(b, _) in &cells {
                self.bots.filled(key(b), self.world.block(b));
            }
        }
        for (b, m) in halves {
            let was = self.world.block(b);
            if was != m {
                self.world.set_block(b, m);
                changed.push((b, m));
                self.events.push(Event::Edit { at: b, was, now: m, by: Some(id) });
            }
        }
        // (its rubble was dug already when it broke)
        let whole = cells.iter().filter(|c| BLOCKS.get(c.1).is_none_or(|d| d.rubble_of.is_none())).count() as u64;
        self.tallied(i, |t| if m == AIR { t.dug += whole } else { t.placed += cells.len() as u64 });
        if !drops.is_empty() {
            self.drop_dug(i, &cells, drops);
        }
        true
    }

    /// Client i strikes what is in hand on block `at` (`ToServer::Strike`): a prospecting tool prospects (ADR
    /// 0138), a fire tool lights (ADR 0283); anything else does nothing (knapping is retired, ADR 0288).
    pub(super) fn strike(&mut self, i: usize, at: Block) {
        // (a cell of no body here would index past the bodies: a forged message)
        if !self.exists(at) {
            return;
        }
        // a plan for the robots in hand ([draft])
        if self.use_plan(i, at) {
            return;
        }
        // (in creative too, bugs/2026-12-23_14-36-46: `Client::tool` is survival's only)
        let c = &self.clients[i];
        if let Some(t) = items::tool_at(&c.slots, c.hand as usize).filter(|t| t.prospects().is_some()) {
            return self.prospect(i, at, t, "");
        }
        // a knife on a standing rubber tree's log taps its latex (the developer, 2026-12-09)
        if self.clients[i].tool().is_some_and(|t| t.kind.as_deref() == Some("knife")) && BLOCKS.get(self.world.block(at)).is_some_and(|d| d.name == "rubber log") {
            return self.tap(i, at);
        }
        // a fire tool lights a fire (ADR 0283), in creative too (`Client::tool` is survival's only)
        let c = &self.clients[i];
        if items::tool(c.slots.get(c.hand as usize).copied().flatten()).is_some_and(|t| t.kindles()) {
            // on a block that burns and is no furnace it sets the block alight (fire that spreads, ADR 0286)
            let m = self.world.block(at);
            if engine::recipes::RECIPES.furnace(m).is_none() && engine::fire::catches(m) > 0.0 {
                return self.strike_alight(i, at);
            }
            self.kindle(i, at);
        }
    }

    /// Client i eats one of the food in hand (ADR 0210): alive, in survival, an item that `feeds`, hunger not
    /// full; the ledger counts it gone. Refused, nothing happens.
    pub(super) fn eat(&mut self, i: usize) {
        let c = &mut self.clients[i];
        let k = c.hand as usize;
        // an oxygen tank in hand fills the suit worn (Luna's suit, `items::refill`); one drawn dry is its empty tank,
        // the oxygen gone into the suit's air booked out of the items' matter
        let held = c.slots[k].filter(|_| !c.spectator && c.vitals.dead.is_none());
        if let Some(t) = held.filter(|t| ITEMS.get(t.item).is_some_and(|d| d.breathes.is_some())) {
            if let Some((_, dry)) = items::refill(&mut c.slots, k) {
                c.inv_dirty = true;
                if dry {
                    let empty = c.slots[k].unwrap().item;
                    *self.item_made.entry(t.item).or_default() -= 1;
                    *self.item_made.entry(empty).or_default() += 1;
                    *self.matter_out.entry("breathed").or_default() += mass(t.item) - mass(empty);
                }
            }
            return;
        }
        // helium-3 in hand fills the drive of the suit worn ([draft], `items::refuel`), its matter burnt
        if let Some((t, n)) = held.and_then(|t| Some((t, items::refuel(&mut c.slots, k)?))) {
            c.inv_dirty = true;
            *self.item_made.entry(t.item).or_default() -= n as i64;
            *self.matter_out.entry("burnt").or_default() += n as f64 * mass(t.item);
            return;
        }
        self.eat_slot(i, k);
    }

    /// The best fitting food of client i's pack eaten (`ToServer::Meal`).
    pub(super) fn meal(&mut self, i: usize) {
        let c = &self.clients[i];
        let missing = (vitals::MAX as f64 - c.vitals.hunger).ceil().max(0.0) as u8;
        if let Some(k) = items::meal(&c.slots, missing) {
            self.eat_slot(i, k);
        }
    }

    /// One of the food in client i's slot `k` eaten, unless it is full, dead or needs none.
    fn eat_slot(&mut self, i: usize, k: usize) {
        let c = &mut self.clients[i];
        let Some(st) = c.slots[k].filter(|_| !c.creative && !c.spectator && c.vitals.dead.is_none() && c.vitals.hunger < vitals::MAX as f64) else { return };
        let Some(feeds) = ITEMS.get(st.item).map(|d| d.feeds).filter(|f| *f > 0) else { return };
        c.slots[k] = (st.n > 1).then_some(Stack { n: st.n - 1, ..st });
        c.vitals.eat(feeds);
        c.inv_dirty = true;
        *self.item_made.entry(st.item).or_default() -= 1;
        *self.matter_out.entry("eaten").or_default() += mass(st.item);
    }

    /// Client i hits animal `id` (ADR 0211, `ToServer::Hit`'s rules). A killed one leaves its meat in a pile
    /// where it stood, the ledger counting it made, and its kill is an event (ADR 0231).
    pub(super) fn hit(&mut self, i: usize, id: u32) {
        let (tick, world) = (self.tick, &self.world);
        let wait = (engine::herds::HIT_WAIT_S * TICK_HZ).round() as u64;
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || c.hit_at.is_some_and(|t| tick < t + wait) {
            return;
        }
        let Some(a) = self.herds.find(id) else { return };
        let (centre, r) = self.herds.body(world, a);
        let eye = c.phys.pos + phys::up(world, c.phys.pos) * phys::EYE;
        if (centre - eye).length() > engine::herds::HIT_REACH + r {
            return;
        }
        let points = c.tool().map_or(1, |t| 2 + 2 * t.grade);
        let (feet, clock) = (c.phys.pos, self.herds.clock);
        self.clients[i].hit_at = Some(tick);
        let struck = self.herds.strike(world, id, points, feet, clock);
        if struck == engine::herds::Struck::Missed {
            return;
        }
        // a tool wears a use a hit, as a dig (its last leaves what its row says)
        let c = &mut self.clients[i];
        let k = c.hand as usize;
        if c.tool().is_some() && !c.creative {
            let worn = c.slots[k].map_or(AIR, |s| s.item);
            if c.uses_up() && items::wear(&mut c.slots[k]) {
                *self.item_made.entry(worn).or_default() -= 1;
                *self.matter_out.entry("worn").or_default() += mass(worn) - c.slots[k].map_or(0.0, |l| mass(l.item));
                self.events.push(Event::Worn { item: worn, by: c.player.id });
                if let Some(l) = c.slots[k] {
                    *self.item_made.entry(l.item).or_default() += 1;
                }
            }
            c.inv_dirty = true;
        }
        if let engine::herds::Struck::Killed { kind, at, fwd } = struck {
            self.killed(id, kind, at, fwd);
        }
    }

    /// Animal `id` of `kind` killed at `at` facing `fwd`: its death told and its meat and hide laid where it fell.
    pub(super) fn killed(&mut self, id: u32, kind: u16, at: DVec3, fwd: DVec3) {
        // where its body falls (ADR 0231)
        self.events.push(Event::Killed { id, kind, at: self.world.block_at(at), pos: at.to_array(), fwd: fwd.as_vec3().to_array() });
        let k = &self.herds.kinds[kind as usize];
        let n = k.meat as u16;
        if let Some(meat) = ITEMS.named(&k.meat_item).filter(|_| n > 0) {
            let b = self.world.block_at(at + phys::up(&self.world, at) * 0.3);
            self.lay(b, vec![Stack::new(meat, n)], (0, 0));
            *self.item_made.entry(meat).or_default() += n as i64;
        }
        // and its hide, half its meat (clothes, ADR 0298)
        // shortcut: half the meat, not a creature's own `hide`; a row of data/creatures.toml when one differs
        if let Some(hide) = ITEMS.named("hide").filter(|_| n >= 2) {
            let b = self.world.block_at(at + phys::up(&self.world, at) * 0.3);
            self.lay(b, vec![Stack::new(hide, n / 2)], (0, 0));
            *self.item_made.entry(hide).or_default() += (n / 2) as i64;
        }
    }

    /// Client i strikes block `at` with the prospecting tool in hand set to `ore` (`ToServer::Seek`); no such tool or ore: nothing.
    pub(super) fn seek(&mut self, i: usize, at: Block, ore: &str) {
        let c = &self.clients[i];
        let tool = items::tool_at(&c.slots, c.hand as usize).filter(|t| t.prospects().is_some());
        if let Some(t) = tool.filter(|_| self.exists(at) && engine::ore::SOUGHT.iter().any(|s| s.gives == ore)) {
            self.prospect(i, at, t, ore);
        }
    }

    /// Client i strikes the prospecting tool in hand on block `at` (ADR 0138): alive, within reach, hard rock there
    /// (`items::hard_rock`), at most one per `items::PROSPECT_WAIT_S`. Costs a use (not in creative); only that player is answered, with
    /// what `ore::prospect` hears from the feet within `ore::FAR` times the range of `t`, of `ore` alone unless empty, of the kinds `t` finds.
    fn prospect(&mut self, i: usize, at: Block, t: &items::Tool, ore: &str) {
        let wait = (items::PROSPECT_WAIT_S * TICK_HZ).round() as u64;
        let feet = self.clients[i].phys.pos;
        let rock = self.valid_shape(&Shape::one(at), AIR, feet) && BLOCKS.get(self.world.block(at)).is_some_and(items::hard_rock);
        let (tick, c) = (self.tick, &self.clients[i]);
        if !rock || c.vitals.dead.is_some() || c.prospected.is_some_and(|t| tick < t + wait) {
            return;
        }
        let reach = engine::ore::FAR * t.prospects().unwrap_or(0.0);
        let finds = engine::ore::prospect(&self.world, at.body, feet - self.world.bodies[at.body as usize].centre, reach, ore, &t.seeks, &self.ore_open);
        let c = &mut self.clients[i];
        let k = c.hand as usize;
        let worn = c.slots[k].map_or(AIR, |s| s.item);
        if !c.creative && c.uses_up() && items::wear(&mut c.slots[k]) {
            *self.item_made.entry(worn).or_default() -= 1;
            *self.matter_out.entry("worn").or_default() += mass(worn) - c.slots[k].map_or(0.0, |l| mass(l.item));
            self.events.push(Event::Worn { item: worn, by: c.player.id });
            if let Some(l) = c.slots[k] {
                *self.item_made.entry(l.item).or_default() += 1;
            }
        }
        (c.prospected, c.inv_dirty, c.swing) = (Some(tick), true, c.swing.wrapping_add(1));
        c.link.send(ToClient::Prospect { ore: ore.to_string(), reach: reach as u32, finds });
    }

    /// Client i taps the rubber log `at` with the knife in hand: alive, within reach, at most once per
    /// `items::TAP_WAIT_S`. Latex goes into the pack, or at the feet when full; the knife wears a use; the tree stays.
    fn tap(&mut self, i: usize, at: Block) {
        let wait = (items::TAP_WAIT_S * TICK_HZ).round() as u64;
        let feet = self.clients[i].phys.pos;
        let near = self.valid_shape(&Shape::one(at), AIR, feet);
        let (tick, c) = (self.tick, &self.clients[i]);
        let Some(latex) = ITEMS.named("latex") else { return };
        if !near || c.vitals.dead.is_some() || c.prospected.is_some_and(|t| tick < t + wait) {
            return;
        }
        let c = &mut self.clients[i];
        let k = c.hand as usize;
        let worn = c.slots[k].map_or(AIR, |s| s.item);
        if c.uses_up() && items::wear(&mut c.slots[k]) {
            *self.item_made.entry(worn).or_default() -= 1;
            *self.matter_out.entry("worn").or_default() += mass(worn) - c.slots[k].map_or(0.0, |l| mass(l.item));
            self.events.push(Event::Worn { item: worn, by: c.player.id });
            if let Some(l) = c.slots[k] {
                *self.item_made.entry(l.item).or_default() += 1;
            }
        }
        let over = items::give(&mut c.slots, Stack::new(latex, 1));
        (c.prospected, c.inv_dirty, c.swing) = (Some(tick), true, c.swing.wrapping_add(1));
        *self.item_made.entry(latex).or_default() += 1;
        if over > 0 {
            let b = self.world.block_at(feet + phys::up(&self.world, feet) * 0.3);
            self.lay(b, vec![Stack::new(latex, over)], (0, 0));
        }
    }

    /// Whether any player of this world, here or away, had a circuit once, by their journal.
    fn circuit_known(&self) -> bool {
        self.page_done("circuit")
    }

    /// Client i takes its grid's output up to `n` times (`ToServer::Craft`, ADR 0140): alive, the cells holding recipe
    /// `recipe` (the 3 x 3 only at a workbench); as many as cells hold and slots fit (`recipes::make`).
    pub(super) fn craft(&mut self, i: usize, recipe: &str, n: u16) {
        let three = self.at_bench(i);
        let had = recipe == "circuit" && self.circuit_known();
        let c = &mut self.clients[i];
        let Some(r) = engine::recipes::RECIPES.matched(&c.slots, three).filter(|r| r.name == recipe && c.vitals.dead.is_none()) else { return };
        let (own, uses) = (c.own(), &mut c.uses);
        let mut wears = || {
            *uses = uses.wrapping_add(1);
            !own.spares(*uses)
        };
        let (made, used, left) = engine::recipes::make_sparing(&mut c.slots, r, n as u32, &mut wears);
        for &m in &used {
            *self.item_made.entry(m).or_default() -= 1;
        }
        for &m in &left {
            *self.item_made.entry(m).or_default() += 1;
        }
        // the kept tool worn away (its `leaves` came back): told as a dig's is (ADR 0213)
        // (only a kept cell's: a tool a recipe takes as an ingredient is used up, not worn)
        let kept = |m: u16| r.cells.iter().zip(&r.kept).any(|(cell, &k)| k && cell.as_ref().is_some_and(|any| any.contains(&m)));
        for &worn in used.iter().filter(|&&m| kept(m) && ITEMS.get(m).is_some_and(|d| d.tool.is_some())) {
            self.events.push(Event::Worn { item: worn, by: c.player.id });
        }
        // the world's first circuit ends the Steam Age (docs/design/progression.md)
        // (none made yet, and none in anyone's journal: they are all built into things before long, and a save counts only those that lie or are held)
        let first = made > 0 && !had && ITEMS.name(r.out.0) == "circuit" && self.item_made.get(&r.out.0).is_none_or(|n| *n <= 0);
        *self.item_made.entry(r.out.0).or_default() += made as i64 * r.out.1 as i64;
        // a grid keeps matter (`recipes::mass`): what it lost is the kept tool's wear
        let lost = used.iter().map(|&m| mass(m)).sum::<f64>() - left.iter().map(|&m| mass(m)).sum::<f64>() - made as f64 * r.out.1 as f64 * mass(r.out.0);
        *self.matter_out.entry("worn").or_default() += lost;
        c.inv_dirty = true;
        if made > 0 {
            self.events.push(Event::Craft { recipe: r.name.clone(), n: made, by: c.player.id });
        }
        if first {
            let name = if c.player.name.is_empty() { "?".to_string() } else { c.player.name.clone() };
            self.announce(Notice::new(Tone::Good, "age", "The Steam Age is over", format!("{name} made the first circuit")));
        }
    }

    /// Client i uses block `at` (`ToServer::Use`): alive, within `BENCH_REACH`, a block with a window. A workbench
    /// opens its 3 x 3; a furnace its window (ADR 0141), sent as it is at once and while it changes.
    /// How many slots the block in cell `b` shows (`Def::shows`): 0 unless it is a holder.
    pub(super) fn shows(&self, b: Block) -> usize {
        BLOCKS.get(self.world.block(b)).map_or(0, |d| d.shows.len())
    }

    /// What the holder in cell `b` shows, a slot a place; None where no holder stands. Kept under its cell among the
    /// chests' slots (so a save holds it as a chest's, and it lies there when the holder is gone: `chests`).
    pub fn shown(&self, b: Block) -> Option<Vec<Slot>> {
        // (a sign's text is kept and told the same way: `signs`)
        let n = if self.sign(b).is_some() { engine::signs::SLOTS } else { self.shows(b) };
        // (a silo's thousands show as one: [draft])
        (n > 0).then(|| self.chests.get(&key(b)).map_or(vec![None; n], |s| s[..n].iter().map(|s| s.map(|s| Stack { n: s.n.min(ITEMS.stack(s.item)), ..s })).collect()))
    }

    /// The lines of the sign in cell `b` (ADR 0419, family 4); None where no sign stands.
    pub fn sign(&self, b: Block) -> Option<[String; engine::signs::LINES]> {
        BLOCKS.get(self.world.block(b)).filter(|d| d.sign.is_some()).map(|_| engine::signs::read(self.chests.get(&key(b)).map_or(&[], |s| s)))
    }

    /// `/sign <text>` of client i: the sign its look falls on, within a bench's reach, takes the text (lines split
    /// at `|`, cleaned by `signs::lines`); a text of no characters wipes it. What it answers.
    pub(super) fn write_sign(&mut self, i: usize, text: &str) -> String {
        let c = &self.clients[i];
        if c.vitals.dead.is_some() {
            return "the dead write nothing".into();
        }
        // the look as `/meteor` takes it: the heading square to up, lifted by the pitch
        let up = engine::phys::up(&self.world, c.phys.pos);
        let (flat, pitch) = (engine::phys::tangent(c.phys.fwd, up, c.phys.fwd), c.player.pitch as f64);
        let hit = engine::edit::aim(&self.world, c.phys.pos + up * engine::phys::EYE, flat * pitch.cos() + up * pitch.sin(), items::BENCH_REACH);
        let Some(at) = hit.map(|h| h.0).filter(|b| self.sign(*b).is_some()) else {
            return "look at a sign within reach: /sign line one|line two (four lines of sixteen)".into();
        };
        self.letter(at, text)
    }

    /// The page of the sign at `at` written by client i: the cell it was opened for, wherever the look is by now. The sign shows it; a refusal is told.
    pub(super) fn sign_page(&mut self, i: usize, at: Block, text: &str) {
        let c = &self.clients[i];
        if !self.exists(at) || c.vitals.dead.is_some() || c.spectator {
            return;
        }
        // (a step more than the page opens from: the player may drift while it is typed)
        let far = self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH + 1.0;
        let why = if self.sign(at).is_none() {
            ("The sign is gone", "Put down another one")
        } else if far || !self.avatar_reaches(i, at) {
            ("The sign is too far away", "Stand closer and write it again")
        } else if self.letter(at, text) == BUSY {
            ("The sign is not ready", "Write it again")
        } else {
            return;
        };
        self.clients[i].tell(Notice::new(Tone::Care, "sign", why.0, why.1));
    }

    /// The sign at `at` takes `text`; what is answered to who wrote it.
    fn letter(&mut self, at: Block, text: &str) -> String {
        // a chest's things still in the cell (dug and the sign put there this tick) are laid down by the tick's sweep, never written over
        if self.chests.get(&key(at)).is_some_and(|v| v.iter().flatten().any(|s| !engine::signs::is_text(s))) {
            return BUSY.into();
        }
        let slots = engine::signs::slots(self.world.block(at), &engine::signs::lines(text));
        if slots.iter().all(Option::is_none) {
            self.chests.remove(&key(at));
        } else {
            self.chests.insert(key(at), slots.into_iter().chain(std::iter::repeat(None)).take(items::CHEST_SLOTS).collect());
        }
        self.piles_changed.push(at);
        if self.chests.contains_key(&key(at)) { "written".into() } else { "the sign is wiped".into() }
    }

    /// Every holder that shows something, as the piles are told (`ToClient::Piles`): to one who joins.
    pub fn all_shown(&self) -> Vec<(Block, Vec<Slot>)> {
        self.chests.keys().map(|k| unkey(*k)).filter_map(|b| Some((b, self.shown(b)?))).filter(|p| p.1.iter().any(Option::is_some)).collect()
    }

    /// Client i's place button on the holder in `at`: one of the stack in hand goes into its first free slot; with
    /// the hand empty or no slot free, the last one it holds comes back to the pack (at the feet when that is full).
    fn hold(&mut self, i: usize, at: Block) {
        let n = self.shows(at);
        let mut slots = self.chests.get(&key(at)).cloned().unwrap_or_else(|| vec![None; items::CHEST_SLOTS]);
        let c = &mut self.clients[i];
        let k = c.hand as usize;
        match (c.slots[k], (0..n).find(|j| slots[*j].is_none())) {
            (Some(st), Some(j)) if !items::fixed(Some(st)) => {
                slots[j] = Some(Stack { n: 1, ..st });
                c.slots[k] = (st.n > 1).then_some(Stack { n: st.n - 1, ..st });
            }
            _ => {
                let Some(j) = (0..n).rev().find(|j| slots[*j].is_some()) else { return };
                let st = slots[j].take().unwrap();
                let over = items::give(&mut c.slots, st);
                if over > 0 {
                    let feet = c.phys.pos;
                    let b = self.world.block_at(feet + phys::up(&self.world, feet) * 0.3);
                    self.lay(b, vec![Stack { n: over, ..st }], (0, 0));
                }
            }
        }
        self.clients[i].inv_dirty = true;
        if slots.iter().all(Option::is_none) {
            self.chests.remove(&key(at));
        } else {
            self.chests.insert(key(at), slots);
        }
        self.piles_changed.push(at);
    }

    pub(super) fn use_block(&mut self, i: usize, at: Block, changed: &mut Vec<(Block, u16)>) {
        if !self.exists(at) {
            return;
        }
        // a player drone's pad: worked through from beside it; and a drone sits on nothing and flies nothing (`avatars`)
        if self.use_avatar(i, at) {
            return;
        }
        // a power pole with the line coil or a pick in hand ([draft])
        if self.use_pole(i, at) {
            return;
        }
        // (a space elevator's desk and door are more than its walls, [draft])
        if self.use_elevator(i, at) {
            return;
        }
        // (any cell of a steel boiler opens the boiler's window)
        let at = engine::multiblocks::of(&self.world, at).unwrap_or(at);
        // (a machine acid rain stopped, with a steel plate in hand)
        self.mend_eaten(i, at);
        if let Some(car) = phys::lift_car(&self.world, at) {
            self.use_lift(i, car, at);
            return;
        }
        // a dial (ADR 0614): the next rule it keeps
        if self.use_dial(i, at) {
            return;
        }
        // the gravimeter ([draft]): its reading where it stands, to who used it
        let name = BLOCKS.get(self.world.block(at)).map(|d| d.name.as_str());
        if name == Some(engine::gravimeter::NAME) {
            let c = &self.clients[i];
            if c.vitals.dead.is_none() && self.world.block_centre(at).distance(c.phys.pos) <= items::BENCH_REACH && !self.grav_wait.contains(&(c.player.id, at)) {
                // answered in `gravimeters`, once its columns are in
                self.grav_wait.push_back((c.player.id, at));
            }
            return;
        }
        // a silo ([draft]: `goods`), an automatic switch's page (`signals`)
        if crate::goods::is_silo(self.world.block(at)) || engine::signal::of(self.world.block(at)).is_some() {
            let c = &self.clients[i];
            if c.vitals.dead.is_none() && self.world.block_centre(at).distance(c.phys.pos) <= items::BENCH_REACH {
                if crate::goods::is_silo(self.world.block(at)) { self.use_silo(i, at) } else { self.use_signal(i, at) }
            }
            return;
        }
        // a drone console ([draft]): its user flies a camera drone
        if BLOCKS.get(self.world.block(at)).is_some_and(|d| d.window.as_deref() == Some("drone")) {
            self.use_console(i, at);
            return;
        }
        // the packed balloon ([draft]): filled from the hydrogen tank in hand and boarded
        if name == Some("balloon") {
            self.use_balloon(i, at, changed);
            return;
        }
        // a ship's cockpit ([draft]): the ship lifts off as one body; its tank: filled from the propellant in hand
        if engine::ship::is_helm(self.world.block(at)) {
            self.use_helm(i, at, changed);
            return;
        }
        if engine::ship::SHIPS.of(self.world.block(at)).is_some_and(|p| p.fuel > 0.0) {
            self.fill_tank(i, at);
            return;
        }
        // a conveyor ([draft]): what lies on it, into the slots
        if self.shows(at) == 0 && engine::belt::runs(self.world.block(at)).is_some() {
            self.take_belt(i, at);
            return;
        }
        // a windmill bearing ([draft]): its sails set turning, or stopped
        if crate::wind::is_bearing(self.world.block(at)) {
            self.use_bearing(i, at, changed);
            return;
        }
        // a chair (ADR 0216): sat on, from where it stood, within reach and alive
        if BLOCKS.get(self.world.block(at)).is_some_and(|d| d.seat) {
            let seat = phys::seat_at(&self.world, at);
            // (a ship, a berth in it and a rover hold who sits in them till they get up; from a cart one steps over)
            if self.clients[i].seat.is_some_and(|s| !s.1.is_finite()) {
                return;
            }
            if self.clients.iter().enumerate().any(|(k, c)| k != i && c.seat.is_some_and(|s| s.0.distance(seat) < 0.2)) {
                self.clients[i].tell(Notice::new(Tone::Care, "seat", "Somebody is in it", "Take another one"));
                return;
            }
            let claimed = if BLOCKS.get(self.world.block(at)).is_some_and(|d| d.lie) { self.home_line(at) } else { "" };
            let c = &mut self.clients[i];
            if c.vitals.dead.is_none() && self.world.block_centre(at).distance(c.phys.pos) <= items::BENCH_REACH {
                // (sat again while seated: it still stands up where it stood before the first)
                c.seat = Some((seat, c.seat.map_or(c.phys.pos, |s| s.1)));
                c.rides = false;
                (c.phys.pos, c.phys.vel) = (seat, DVec3::ZERO);
                c.player.pos = seat.to_array();
                // a bed (the developer, 2026-11-28): lain on, it is Home, and the hours to sleep are asked
                if BLOCKS.get(self.world.block(at)).is_some_and(|d| d.lie) {
                    let home = vitals::sleeping_place(&self.world, at);
                    if home {
                        c.marks.home = Some(at);
                    }
                    let line = if home { claimed } else { "This is not your home: leave room to stand on the bed" };
                    c.tell(Notice::told(Tone::Info, "home", line));
                }
            }
            return;
        }
        // a holder (ADR 0419, family 3): one of what is in hand put on it, or one taken back
        if self.sign(at).is_some() {
            return;
        }
        if self.shows(at) > 0 {
            let c = &self.clients[i];
            if c.vitals.dead.is_none() && self.world.block_centre(at).distance(c.phys.pos) <= items::BENCH_REACH {
                self.hold(i, at);
            }
            return;
        }
        if let Some(to) = BLOCKS.get(self.world.block(at)).and_then(|d| d.opens) {
            let c = &self.clients[i];
            if c.vitals.dead.is_none() && self.world.block_centre(at).distance(c.phys.pos) <= items::BENCH_REACH {
                self.swing(Some(i), at, to, changed);
            }
            return;
        }
        if engine::phys::fruits(self.world.block(at)) {
            return self.pick_fruit(i, at, changed);
        }
        let near = self.world.block_centre(at).distance(self.clients[i].phys.pos) <= items::BENCH_REACH;
        let window = BLOCKS.get(self.world.block(at)).and_then(|d| d.window.as_deref());
        let furnace = self.reaches_furnace(at, self.clients[i].phys.pos);
        let leaves = BLOCKS.get(self.world.block(at)).is_some_and(|d| d.name.ends_with(" leaves"));
        // A bed claimed only in sight: nothing solid on the eye-to-stand line (no wall into another's room).
        let p = self.clients[i].phys.pos;
        let bed = leaves && vitals::sleeping_place(&self.world, at) && clear_line(&self.world, p + phys::up(&self.world, p) * phys::EYE, vitals::wake_at(&self.world, at), at);
        let claimed = if bed { self.home_line(at) } else { "" };
        let c = &mut self.clients[i];
        if near && c.vitals.dead.is_none() && window == Some("workbench") {
            c.bench = Some(at);
        } else if furnace && c.vitals.dead.is_none() {
            (c.furnace, c.sent_furnace) = (Some(at), None);
            self.note_owner(i, at);
        } else if near && c.vitals.dead.is_none() && window == Some("cutter") {
            c.cutter = Some(at);
        } else if window == Some("drill") {
            self.use_drill(i, at);
        } else if near && c.vitals.dead.is_none() && window == Some("screen") {
            // an air liquefier filling an empty bucket in hand ([draft]), else a screen's panel (an instrument's own): told now, then once a
            // second while open
            if self.fill_from_liquefier(i, at) || self.fill_from_derrick(i, at) {
                return;
            }
            let c = &mut self.clients[i];
            c.screen = Some(at);
            let reading = self.screen_reading(at);
            self.clients[i].link.send(ToClient::Screen { at, open: true, reading });
        } else if near && c.vitals.dead.is_none() && window == Some("chest") {
            (c.chest, c.sent_chest) = (Some(at), None);
        } else if near && leaves && c.avatar.is_none() && c.vitals.dead.is_none() && c.marks.home != Some(at) {
            // a sleeping place claimed (needs.md): a respawn wakes it here while it stands
            let answer = if bed {
                c.marks.home = Some(at);
                claimed
            } else {
                "To make this home: a torch beside it and room to stand"
            };
            c.tell(Notice::told(Tone::Info, "home", answer));
        }
    }

    /// Client i (or a dial's rule, none) swings the door at `at` (ADR 0213): it becomes `to`, its twin, and its other half its own; a door
    /// that would close on a player stays open, and this is false.
    pub(super) fn swing(&mut self, i: Option<usize>, at: Block, to: u16, changed: &mut Vec<(Block, u16)>) -> bool {
        // it and its other half (a wooden door's top or bottom, ADR 0215), each into its own twin
        let from = self.world.block(at);
        let mut cells = vec![(at, from, to)];
        if let Some(p) = edit::partner(&self.world, at, from) {
            let other = self.world.block(p);
            if let Some(t) = BLOCKS.get(other).and_then(|d| d.opens) {
                cells.push((p, other, t));
            }
        }
        let (world, clients) = (&self.world, &self.clients);
        if cells.iter().any(|&(b, _, to)| BLOCKS.solid(to) && clients.iter().any(|c| !c.spectator && phys::holds(world, &c.phys, b))) {
            return false;
        }
        let by = i.map(|i| self.clients[i].player.id);
        for (b, from, to) in cells {
            self.world.set_block(b, to);
            changed.push((b, to));
            self.events.push(Event::Edit { at: b, was: from, now: to, by });
        }
        true
    }

    /// Whether client i's workbench is open: it used one that is still there and within `BENCH_REACH`.
    pub(super) fn at_bench(&self, i: usize) -> bool {
        let c = &self.clients[i];
        if let Some((k, at)) = c.bench.and_then(|b| self.aboard_at(b, c.phys.pos)) {
            return self.window_aboard(k, at) == Some("workbench");
        }
        c.bench.is_some_and(|b| BLOCKS.get(self.world.block(b)).is_some_and(|d| d.window.as_deref() == Some("workbench")) && self.world.block_centre(b).distance(c.phys.pos) <= items::BENCH_REACH)
    }

    /// Client i's crafting grid is put away (`ToServer::Close`, a walk away from the bench, a death, a join, a
    /// leave): its window closes and every cell goes into the usable slots, what does not fit at its feet.
    pub(super) fn uncraft(&mut self, i: usize) {
        let c = &mut self.clients[i];
        (c.bench, c.furnace, c.chest, c.cutter, c.screen, c.signal) = (None, None, None, None, None, None);
        // (who dies and keeps its things keeps these too: put away where it wakes, not where it fell)
        if c.vitals.dead.is_some() && self.rules.has(engine::rules::Rule::Keep) {
            return;
        }
        let cells: Vec<Stack> = c.slots[items::CRAFT_AT..items::WEAR_AT].iter_mut().filter_map(Option::take).collect();
        if cells.is_empty() {
            return;
        }
        c.inv_dirty = true;
        let over: Vec<Stack> = cells.into_iter().filter_map(|st| Some(Stack { n: items::give(&mut c.slots, st), ..st }).filter(|o| o.n > 0)).collect();
        let feet = c.phys.pos;
        self.lay(self.world.block_at(feet + phys::up(&self.world, feet) * 0.5), over, (0, 0));
    }

    /// Every player's grid, each tick: put away when dead, or when its workbench went or is out of reach.
    pub(super) fn benches(&mut self) {
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let full = c.slots[items::CRAFT_AT..items::WEAR_AT].iter().any(Option::is_some) && !self.rules.has(engine::rules::Rule::Keep);
            if (c.vitals.dead.is_some() && (full || c.bench.is_some())) || (c.bench.is_some() && !self.at_bench(i)) || (c.cutter.is_some() && !self.at_cutter(i)) {
                self.uncraft(i);
            }
        }
    }

    /// A falling rock that moved into a survival player's head this tick hits it (ADR 0094: a drop hurts who is
    /// under it); sand only buries. A block falls through a head once, so it hits once.
    pub(super) fn rock_hits(&mut self, moves: &[(Block, u16)]) {
        let mut deaths = Vec::new();
        let rocks: Vec<(Block, u16)> = moves.iter().copied().filter(|(_, m)| BLOCKS.get(*m).is_some_and(|d| d.rubble_of.is_some())).collect();
        if rocks.is_empty() {
            return;
        }
        let world = &self.world;
        let mut heads: Vec<(Block, &mut Client)> = self.clients.iter_mut().filter(|c| !c.creative && !c.spectator && c.avatar.is_none() && c.vitals.dead.is_none())
            .map(|c| (world.block_at(c.phys.pos + phys::up(world, c.phys.pos) * phys::EYE), c)).collect();
        for &(b, m) in &rocks {
            for (eye, c) in heads.iter_mut() {
                let eye = *eye;
                let name = if c.player.name.is_empty() { "?" } else { c.player.name.as_str() };
                if eye == b && c.vitals.hurt(items::armoured(&c.slots, ROCK_HIT, &mut c.kept), || format!("{name} was hit by falling {}", BLOCKS.get(m).map_or("rock", |d| d.name.as_str()))) {
                    deaths.extend(c.vitals.dead.clone());
                }
            }
        }
        // a burial's death is an event too (`Died`, as in `tick`)
        for line in deaths {
            self.died(&line);
            self.say(line);
        }
    }

    /// The death announced by `line` is an event: of the player whose death it is (ADR 0149).
    pub(super) fn died(&mut self, line: &str) {
        if let Some(c) = self.clients.iter().find(|c| c.vitals.dead.as_deref() == Some(line)) {
            self.events.push(Event::Died { by: c.player.id });
        }
    }

    /// What a survival dig took falls to the ground (ADR 0047, 0074): as few piles as hold it, in the dug cells
    /// nearest the digger, each down to the first floor under it.
    fn drop_dug(&mut self, i: usize, cells: &[(Block, u16)], dug: Vec<u16>) {
        let mut counts: BTreeMap<u16, u32> = BTreeMap::new();
        for m in dug {
            *counts.entry(m).or_default() += 1;
            *self.item_made.entry(m).or_default() += 1;
        }
        let stacks: Vec<Stack> = counts.into_iter().flat_map(|(m, n)| items::stacks(m, n)).collect();
        let feet = self.clients[i].phys.pos;
        let mut near: Vec<(f64, Block)> = cells.iter().map(|(b, _)| (self.world.block_centre(*b).distance_squared(feet), *b)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(key(a.1).cmp(&key(b.1))));
        for (part, (_, b)) in stacks.chunks(items::PILE_SLOTS).zip(near) {
            self.lay(b, part.to_vec(), (0, 0));
        }
    }

    /// A hanging block (a torch, ADR 0117) knocked off its cell, already emptied or taken: one of it lies at `at`,
    /// counted as made so the ledger stays exact.
    pub(super) fn knock_off(&mut self, at: Block, m: u16) {
        // a crop drops what breaking it gives (simple farming); an open door drops as the door (ADR 0213)
        let ms = engine::farm::drops(m, cell_hash(at, self.tick0.wrapping_add(self.tick))).unwrap_or_else(|| vec![BLOCKS.get(m).and_then(|d| d.drops).unwrap_or(m)]);
        let Some(&m) = ms.first() else { return };
        *self.item_made.entry(m).or_default() += ms.len() as i64;
        self.lay(at, items::stacks(m, ms.len() as u32).collect(), (0, 0));
    }

    /// Lays `stacks` in cell `at`, out of a solid block upwards (ADR 0074): each let go there at rest (`let_go`, ADR
    /// 0341). `wait` is the thrower and tick they may be taken back from; (0, 0) for none.
    pub(super) fn lay(&mut self, mut at: Block, stacks: Vec<Stack>, wait: (u32, u64)) -> Vec<Block> {
        if stacks.is_empty() {
            return Vec::new();
        }
        // (a body whose ground is not in yet, step 6b, has nowhere to hold them: laid at the spawn instead)
        if !self.world.loaded(at.body as usize) {
            at = self.world.block_at(self.spawn());
        }
        let layers = self.world.bodies[at.body as usize].layers;
        // (a gas body whose air is not real holds them on its cloud tops)
        at.pos.z = at.pos.z.max(self.pile_floor(at.body));
        while at.pos.z + 1 < layers && BLOCKS.solid(self.world.block(at)) {
            at.pos.z += 1;
        }
        let ids = self.let_go(self.world.block_centre(at), DVec3::ZERO, stacks, wait, 0);
        self.cells_of(&ids)
    }

    /// Stacks let go at world point `p` moving at `v` (ADR 0341): each its own loose body (`loose_of`), spread `SPREAD`
    /// apart round p in rows of three, layers up; each turned and nudged by its tick and place (same on every run).
    /// Their ids.
    pub(super) fn let_go(&mut self, p: DVec3, v: DVec3, stacks: Vec<Stack>, wait: (u32, u64), mark: u64) -> Vec<u32> {
        let wait = if wait.0 == 0 { (0, self.tick + DROP_WAIT) } else { wait };
        let (turn, _) = engine::rigid::cell_turn(&self.world, self.world.block_at(p));
        let (t1, t2, up) = (turn * DVec3::X, turn * DVec3::Y, turn * DVec3::Z);
        let mut seed = self.tick ^ p.x.to_bits().rotate_left(21) ^ p.y.to_bits().rotate_left(42) ^ p.z.to_bits();
        let mut rnd = move || {
            // splitmix64, as a share in -0.5..0.5
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        let mut ids = Vec::new();
        for (k, st) in stacks.into_iter().filter(|s| s.n > 0).enumerate() {
            let at = p + t1 * ((k % 3) as f64 - 1.0) * SPREAD + t2 * (((k / 3) % 3) as f64 - 1.0) * SPREAD + up * ((k / 9) as f64 * SPREAD);
            // (by a wall: straight up from p instead, or at p under a low roof; out of the rock upwards when p is in it)
            let solid = |q: DVec3| BLOCKS.solid(self.world.block(self.world.block_at(q)));
            let mut at = if !solid(at) { at } else if !solid(p + up * (k as f64 * 0.1)) { p + up * (k as f64 * 0.1) } else { p };
            for _ in 0..64 {
                if !solid(at) {
                    break;
                }
                at += up;
            }
            let rot = turn * glam::DQuat::from_euler(glam::EulerRot::XYZ, rnd() * 0.8, rnd() * 0.8, rnd() * 6.3);
            let (dv, w) = ((t1 * rnd() + t2 * rnd()) * 0.6, DVec3::new(rnd(), rnd(), rnd()) * 3.0);
            ids.push(self.world.rigid.spawn_loose(loose_of(st, wait, mark), at, rot, v + dv, w));
        }
        ids
    }

    /// The cells loose stacks `ids` are in now, lowest first.
    pub(super) fn cells_of(&self, ids: &[u32]) -> Vec<Block> {
        let mut cells: Vec<Block> = ids.iter().filter_map(|id| self.world.rigid.get(*id)).map(|b| self.world.block_at(b.pos)).collect();
        cells.sort_by_key(|b| (b.pos.z, key(*b)));
        cells.dedup();
        cells
    }

    /// Piles from cell `at` up its column, laid again: a dig under them lets them fall; a block placed in one lifts it.
    pub(super) fn resettle(&mut self, mut at: Block) {
        let mut column = Vec::new();
        while let Some(p) = self.piles.remove(&key(at)) {
            column.push((at, p));
            at.pos.z += 1;
        }
        for (b, p) in column {
            self.piles_changed.push(b);
            let to = self.lay(b, p.slots.into_iter().flatten().collect(), p.wait);
            self.marks_follow(b, &to);
        }
    }

    /// A death's mark on the pile that was in `b` goes where it went, `to` (online or not).
    fn marks_follow(&mut self, b: Block, to: &[Block]) {
        let marks = self.clients.iter_mut().map(|c| &mut c.marks).chain(self.absent.values_mut().map(|p| &mut p.marks));
        for m in marks.filter(|m| m.death.contains(&b)) {
            m.death.retain(|d| *d != b);
            for t in to {
                if !m.death.contains(t) {
                    m.death.push(*t);
                }
            }
            m.death.sort_by_key(|d| d.pos.z);
        }
    }

    /// The lowest layer a pile lies in on `body`: the cloud tops' cell of a gas body whose air is not real (deep.rs), where a player stands (step 6a).
    fn pile_floor(&self, body: u16) -> i32 {
        let b = &self.world.bodies[body as usize];
        if b.gas && self.world.rows[body as usize].deep.is_none() { b.layer_of(b.radius + 0.01) as i32 } else { 0 }
    }

    /// Every living player takes what its slots fit from piles within `PICK` of its feet, players then piles, in order
    /// (ADR 0074). shortcut: cells round the feet are on the feet's face, so a pile just over a face's edge waits.
    pub(super) fn pick_up(&mut self) {
        let Server { clients, piles, piles_changed, world, tick, .. } = self;
        // (a spectator picks up nothing, ADR 0202)
        for c in clients.iter_mut().filter(|c| c.vitals.dead.is_none() && !c.spectator) {
            let feet = c.phys.pos;
            // (what it threw down itself comes back only at its feet, however wide its pick-up)
            let wide = c.own().pickup();
            let within = |by: u32| if by == c.player.id { PICK } else { wide };
            // what it put down waits until it steps away from it (or it rolled away)
            c.laid.retain(|&id| world.rigid.get(id).is_some_and(|b| b.pos.distance(feet) <= PICK));
            // the loose stacks within reach of its feet (ADR 0341), in id order
            let near: Vec<u32> = world.rigid.list.iter().filter(|b| b.loose.is_some_and(|l| !waits(l.wait, c.player.id, *tick) && b.pos.distance(feet) <= within(l.wait.0)) && !c.laid.contains(&b.id)).map(|b| b.id).collect();
            for id in near {
                let Some(l) = world.rigid.get_mut(id).and_then(|b| b.loose.as_mut()) else { continue };
                let left = items::give(&mut c.slots, l.stack);
                if left < l.stack.n {
                    c.inv_dirty = true;
                    l.stack.n = left;
                    if left == 0 {
                        world.rigid.remove(id);
                    } else {
                        world.rigid.changed(id);
                    }
                }
            }
            let mid = world.block_at(feet + phys::up(world, feet) * 0.5);
            let r = (wide + 0.5) as i32;
            for (dz, dy, dx) in (-r..=r).flat_map(|z| (-r..=r).flat_map(move |y| (-r..=r).map(move |x| (z, y, x)))) {
                let b = Block { pos: mid.pos + glam::IVec3::new(dx, dy, dz), ..mid };
                let Some(p) = piles.get_mut(&key(b)) else { continue };
                if waits(p.wait, c.player.id, *tick) || world.block_centre(b).distance(feet) > within(p.wait.0) {
                    continue;
                }
                let mut took = false;
                for s in p.slots.iter_mut() {
                    if let Some(st) = *s {
                        let left = items::give(&mut c.slots, st);
                        took |= left < st.n;
                        *s = Some(Stack { n: left, ..st }).filter(|o| o.n > 0);
                    }
                }
                if took {
                    c.inv_dirty = true;
                    piles_changed.push(b);
                    if p.slots.iter().all(Option::is_none) {
                        piles.remove(&key(b));
                    }
                }
            }
        }
    }

    /// Client `i` throws `stacks` (ADR 0341): let go from its hand ahead and up at `THROW_SPEED` and `THROW_UP` over
    /// its own motion (in orbit, an orbit of their own), or at its feet when a wall is at its hand; it cannot take
    /// them back for `THROW_WAIT` ticks.
    fn throw(&mut self, i: usize, stacks: Vec<Stack>) {
        let c = &self.clients[i];
        let (feet, id, vel) = (c.phys.pos, c.player.id, c.phys.vel);
        let up = phys::up(&self.world, feet);
        let ahead = (c.phys.fwd - up * c.phys.fwd.dot(up)).normalize_or_zero();
        let hand = feet + up * 1.3 + ahead * 0.5;
        let (from, v) = if BLOCKS.solid(self.world.block(self.world.block_at(hand))) { (feet + up * 0.5, vel) } else { (hand, vel + ahead * THROW_SPEED + up * THROW_UP) };
        let wait = (id, self.tick + THROW_WAIT);
        self.let_go(from, v, stacks, wait, 0);
    }

    /// Client `i` takes the pick-up in air cell `at` (`ToServer::Take`, ADR 0082): within `REACH`, one lies there
    /// untaken and all it gives fits; else nothing. Where none lies it cuts the plant there (ADR 0147,
    /// `clutter::thing_at`): its gift falls, and the cell is written as air for all and the save. Sent at once, not via
    /// `changed`.
    pub(super) fn take(&mut self, i: usize, at: Block) -> bool {
        use engine::clutter::{Kind, CLUTTER, VEGETATION};
        let c = &self.clients[i];
        let t = self.world.time;
        if c.vitals.dead.is_some() || !self.exists(at) || self.world.block_centre(at).distance(c.phys.pos) > REACH || !self.avatar_reaches(i, at) {
            return false;
        }
        let year = engine::clutter::year(t, self.world.sky.year);
        let lies = |b: Block, th: &engine::clutter::Thing| engine::clutter::lies(&CLUTTER[th.row], self.taken.get(&key(b)).copied(), year);
        let Some(th) = engine::clutter::thing_at(&self.world, at, t, VEGETATION[VEGETATION.len() - 1], false, lies) else { return false };
        let row = &CLUTTER[th.row];
        if row.cave.as_ref().is_some_and(|c| c.rooted) {
            return false;
        }
        // what it gives, an item that exists, or nothing is taken or cut (a plant is never cut for nothing); a
        // pick-up that gives nothing (fallen leaves) is only broken
        if row.gives.is_some() {
            let Some((item, _)) = row.item() else { return false };
            // (a wild crop gives 1 to 3, by the thing's own roll)
            let n = row.count(th.h);
            if row.kind == Kind::Plant {
                // A cut plant's gift falls where it stood (bugs/2026-12-12_09-01-06); none in creative.
                if !c.creative {
                    self.lay(at, items::stacks(item, n as u32).collect(), (0, 0));
                    *self.item_made.entry(item).or_default() += n as i64;
                }
            } else {
                let mut slots = c.slots.clone();
                if items::stacks(item, n as u32).any(|st| items::give(&mut slots, st) > 0) {
                    return false;
                }
                let c = &mut self.clients[i];
                (c.slots, c.inv_dirty) = (slots, true);
                *self.item_made.entry(item).or_default() += n as i64;
            }
        } else if row.kind == Kind::Plant {
            return false;
        }
        let c = &self.clients[i];
        self.events.push(Event::Taken { at, row: th.row as u16, by: c.player.id });
        if row.kind == Kind::Plant {
            // the cell was air and stays air: its event is an edit of nothing, as the client heard it before the
            // list (no break, no sound), sent ahead of its edit as every edit's is
            self.world.set_block(at, AIR);
            self.send_events(&[Event::Edit { at, was: AIR, now: AIR, by: Some(self.clients[i].player.id) }]);
            for c in &self.clients {
                c.link.send(ToClient::Edits(vec![(at, AIR)]));
            }
        } else {
            self.taken.insert(key(at), year);
            self.taken_changed.push((at, year));
        }
        true
    }

    /// Client `i` breaks (`m` `AIR`) or places block `m` in cell `at` of rigid body `id` (`ToServer::Body`,
    /// bugs/2026-11-26_14-51-04): a solid cell broken, an empty one beside a solid one filled, within `REACH` of the
    /// feet, never into the ground nor where a player stands. Survival pays the block placed, and takes the one broken as its dig
    /// would (loose, or the tool in hand takes it; else it breaks into nothing). The body comes to everyone whole
    /// again (`Bodies::changed`), gone if nothing is left of it. A survival break is held for the block's dig time:
    /// the first message begins it; a tool that fits the block wears a use, as on the ground (ADR 0047).
    /// shortcut: a body broken in two stays one body.
    pub(super) fn body_edit(&mut self, i: usize, id: u32, at: glam::IVec3, m: u16) -> bool {
        let c = &self.clients[i];
        let Some(b) = self.world.rigid.get(id).filter(|b| b.shape.is_some() && b.loose.is_none()) else { return false };
        if c.vitals.dead.is_some() || c.spectator || b.to_world(at.as_dvec3() + 0.5).distance(c.phys.pos) > REACH || BLOCKS.get(m).is_none() {
            return false;
        }
        let ship = self.ships.iter().position(|s| s.body == id);
        if let Some(why) = ship.and_then(|k| self.ship_forbids(k, at, m)) {
            c.tell(Notice::told(Tone::Care, "ship", why));
            return false;
        }
        if let Some(why) = self.yard_forbids(id, at, m) {
            c.tell(Notice::told(Tone::Care, "ship", why));
            return false;
        }
        // (turned with the look, as on the ground)
        // (in a yard as the plan its cranes build has it there)
        let planned = self.slip_at(id, at, m);
        let m = if m == AIR { AIR } else { planned.unwrap_or_else(|| edit::facing_aboard(m, b.rot.inverse() * c.phys.fwd)) };
        let paid = if let Some(m) = planned { engine::robots::made_of(m) } else { BLOCKS.get(m).map_or(m, |d| if d.lie { d.drops.unwrap_or(m) } else { d.upright() }) };
        let old = b.cell(at);
        // the other half of a door or a bed goes with it
        let other = crate::cranes::other_half(at, if m == AIR { old } else { m });
        if m != AIR && other.is_some_and(|o| b.cell(o.0) != AIR || self.yard_forbids(id, o.0, m).is_some()) {
            return false;
        }
        let beside = [glam::IVec3::X, glam::IVec3::NEG_X, glam::IVec3::Y, glam::IVec3::NEG_Y, glam::IVec3::Z, glam::IVec3::NEG_Z].iter().any(|&d| b.solid(at + d));
        let fits = if m == AIR { BLOCKS.solid(old) } else { BLOCKS.solid(m) && old == AIR && beside };
        if !fits {
            return false;
        }
        // (who cannot pay costs no copy of a whole yard)
        if m != AIR && !c.creative && !self.yard_has(id, paid) && !c.slots.iter().flatten().any(|s| s.item == paid) {
            return false;
        }
        let mut after = b.clone();
        if !after.set_cell(at, m) {
            return false;
        }
        // nor into the ground: the solver would throw the body out of it
        // (nor into a player: the new cells alone, and from 5 mm over the feet, as who stands on the body rests a hair in its floor)
        let lo = at.min(glam::IVec3::ZERO);
        let new = |c: glam::IVec3| c + lo == at || other.is_some_and(|o| c + lo == o.0);
        let world = &self.world;
        if m != AIR && (BLOCKS.solid(world.block(world.block_at(after.to_world((at - at.min(glam::IVec3::ZERO)).as_dvec3() + 0.5)))) || self.clients.iter().any(|c| !c.spectator && { let up = phys::up(world, c.phys.pos); phys::box_meets(&after, c.phys.pos + up * 0.005, up, new) })) {
            return false;
        }
        let (tool, now) = (self.clients[i].tool(), self.clock());
        let c = &mut self.clients[i];
        if !c.creative {
            if m == AIR {
                let d = BLOCKS.get(old).expect("a known block");
                // held for the block's dig time, as a dig of the ground: the first `Body` begins it, one after the
                // time breaks it; one begun too long ago (let go) begins it again
                let need = c.own().dig(edit::block_time(d, tool)) as f64;
                let held = c.body_dig.filter(|&(b, cell, _)| (b, cell) == (id, at)).map(|(_, _, t0)| now - t0);
                let enough = |h: f64| h + DIG_LAG_S as f64 + need * DIG_LAG_SHARE as f64 >= need && h <= need + 1.0;
                if need > DIG_LAG_S as f64 && !held.is_some_and(enough) {
                    // (one sent too soon keeps the hold as it was)
                    if !held.is_some_and(|h| h < need) {
                        c.body_dig = Some((id, at, now));
                    }
                    return false;
                }
                c.body_dig = None;
                // a block that yields items (coal's lumps) gives them, by hand too, as a dig of the ground's
                if (d.loose || d.yields.is_some() || tool.is_some_and(|t| t.takes(d))) && !crate::cooling::fab_part(old) {
                    let (got, n) = edit::yields(old).unwrap_or((d.drops.unwrap_or(old), 1));
                    // (all of it or none, into a copy first: a part kept from a refused dig could be had again and again)
                    let mut slots = c.slots.clone();
                    if items::give(&mut slots, Stack::new(got, n)) > 0 {
                        return false;
                    }
                    c.slots = slots;
                    *self.item_made.entry(got).or_default() += n as i64;
                }
                // a use worn, as a dig of the ground's (its last leaves what its row says)
                let k = c.hand as usize;
                let worn = c.slots[k].map_or(AIR, |s| s.item);
                if let Some(t) = tool.filter(|t| t.fits(d)) {
                    items::drew(&mut c.slots, t, &[d]);
                }
                if tool.is_some_and(|t| t.fits(d)) && c.uses_up() && items::wear(&mut c.slots[k]) {
                    *self.item_made.entry(worn).or_default() -= 1;
                    *self.matter_out.entry("worn").or_default() += mass(worn) - c.slots[k].map_or(0.0, |l| mass(l.item));
                    self.events.push(Event::Worn { item: worn, by: c.player.id });
                    if let Some(l) = c.slots[k] {
                        *self.item_made.entry(l.item).or_default() += 1;
                    }
                }
            } else {
                // (in a yard in orbit out of its store first)
                if !self.from_yard(id, paid) && !items::take(&mut self.clients[i].slots, paid, 1) {
                    return false;
                }
                *self.item_made.entry(paid).or_default() -= 1;
            }
            self.clients[i].inv_dirty = true;
        }
        let rigid = &mut self.world.rigid;
        rigid.set_cell(id, at, m);
        // (what a place under or behind the box's corner moved its cells by)
        let by = -at.min(glam::IVec3::ZERO);
        let mut touched = vec![at + by];
        if let Some((o, half)) = other {
            let o = o + by;
            if m != AIR || rigid.get(id).is_some_and(|b| b.cell(o) == half) {
                rigid.set_cell(id, o, if m == AIR { AIR } else { half });
                touched.push(o - o.min(glam::IVec3::ZERO));
            }
        }
        // (what grew on a garden bed dug up goes to who dug it)
        let over = at + glam::IVec3::Z;
        let crop = rigid.get(id).filter(|_| m == AIR && engine::farm::is_bed(old)).map(|b| b.cell(over)).filter(|c| engine::farm::crop_of(*c).is_some());
        if let Some(crop) = crop {
            rigid.set_cell(id, over, AIR);
            touched.push(over);
            let c = &mut self.clients[i];
            if !c.creative {
                let got = engine::farm::drops(crop, self.tick).unwrap_or_default();
                if let Some(item) = got.first().copied() {
                    let left = items::give(&mut c.slots, Stack::new(item, got.len() as u16));
                    c.inv_dirty = true;
                    let p = c.phys.pos;
                    *self.item_made.entry(item).or_default() += got.len() as i64;
                    if left > 0 {
                        self.let_go(p, DVec3::ZERO, vec![Stack::new(item, left)], (0, 0), 0);
                    }
                }
            }
        }
        self.settle_aboard(id, touched, Some(old));
        let rigid = &mut self.world.rigid;
        if rigid.get(id).is_none_or(|b| b.cells.iter().all(|m| *m == AIR)) {
            rigid.changed(id);
        }
        if let Some(k) = ship {
            self.refit(i, k);
        }
        true
    }

    /// The machines of many blocks that cells `touched` of body `id` complete or break (a large engine, a large tank). `old`: what the first of them
    /// was, when it was one alone.
    pub(super) fn settle_aboard(&mut self, id: u32, touched: Vec<glam::IVec3>, old: Option<u16>) {
        for (n, at) in touched.into_iter().enumerate() {
            let Some(b) = self.world.rigid.get(id) else { break };
            let cells = |c: glam::IVec3| b.cell(c);
            // (a heart just dug leaves its pieces to be parted)
            let dug = n == 0 && old.is_some_and(|m| engine::multiblocks::heart(m).is_some());
            let hearts: BTreeSet<[i32; 3]> = engine::multiblocks::reach().iter().map(|d| at - *d).filter(|h| engine::multiblocks::heart(cells(*h)).is_some()).chain(dug.then_some(at)).map(|h| h.to_array()).collect();
            for h in hearts {
                let set = self.world.rigid.get(id).map_or(Vec::new(), |b| engine::multiblocks::settle_in(&|c| b.cell(c), h.into()));
                // (a yard's own desk and door are pieces of no whole machine)
                let set: Vec<_> = set.into_iter().filter(|c| self.yard_forbids(id, c.0, c.1).is_none()).collect();
                self.world.rigid.set_cells(id, &set);
            }
        }
    }

    /// Client `i` puts `n` of hotbar slot `k` down in air cell `at` within `PILE_REACH` (no key of the client's
    /// asks for it since 2026-12-25): laid as a pile, not retaken while it stands there (`Client::laid`, `pick_up`).
    fn put_down(&mut self, i: usize, k: usize, at: Block, n: u16) -> bool {
        let c = &self.clients[i];
        let Some(st) = c.slots.get(k).copied().flatten().filter(|st| !items::fixed(Some(*st)) && k < items::HOTBAR && n > 0 && n <= st.n) else { return false };
        if c.vitals.dead.is_some() || !self.exists(at) || BLOCKS.solid(self.world.block(at)) || self.world.block_centre(at).distance(c.phys.pos) > PILE_REACH {
            return false;
        }
        let c = &mut self.clients[i];
        c.slots[k] = Some(Stack { n: st.n - n, ..st }).filter(|o| o.n > 0);
        let p = self.world.block_centre(at);
        // (its own, so that a wide pick-up leaves it there: `pick_up`)
        let wait = (self.clients[i].player.id, self.tick + THROW_WAIT);
        let into = self.let_go(p, DVec3::ZERO, vec![Stack { n, ..st }], wait, 0);
        self.clients[i].laid.extend(into);
        true
    }

    /// Client `i` moves `n` of the stack in `from` to `to` (`ToServer::Items`, ADR 0074): all of it or nothing.
    /// A pile must lie within `PILE_REACH`; creative's grid is creative's; every holder keeps its rules after it.
    pub(super) fn items(&mut self, i: usize, from: (Holder, u16), to: (Holder, u16), n: u16) -> bool {
        self.items_to(i, from, to, n, false)
    }

    /// `items`, into a chest however `far` where the server itself chose it (`stash`).
    pub(super) fn items_to(&mut self, i: usize, from: (Holder, u16), to: (Holder, u16), n: u16, far: bool) -> bool {
        // a held thing put down where no pile lies yet (bugs/2026-11-26_14-45-48)
        if let (Holder::Ape, Holder::Pile(at)) = (from.0, to.0) {
            if !self.piles.contains_key(&key(at)) {
                return self.put_down(i, from.1 as usize, at, n);
            }
        }
        let c = &self.clients[i];
        let (creative, feet) = (c.creative, c.phys.pos);
        let grid = from.0 == Holder::Grid || to.0 == Holder::Grid;
        let reach = |h: Holder| match h {
            Holder::Pile(b) => self.piles.contains_key(&key(b)) && self.world.block_centre(b).distance(feet) <= PILE_REACH,
            Holder::Furnace(b) => self.reaches_furnace(b, feet),
            Holder::Chest(b) => far || self.reaches_chest(b, feet),
            _ => true,
        };
        if c.vitals.dead.is_some() || (grid && !creative) || from.0 == Holder::Ground || !reach(from.0) || !reach(to.0) {
            return false;
        }
        // the grid's cells outside the 2 x 2 take something only at a workbench (ADR 0140)
        let bench_cell = |(h, k): (Holder, u16)| h == Holder::Ape && (items::CRAFT_AT..items::WEAR_AT).contains(&(k as usize)) && !items::in_two(k as usize - items::CRAFT_AT);
        if (bench_cell(to) || bench_cell(from)) && !self.at_bench(i) {
            return false;
        }
        let slots_of = |s: &Server, h: Holder| match h {
            Holder::Ape => Some(s.clients[i].slots.clone()),
            Holder::Pile(b) => s.piles.get(&key(b)).map(|p| p.slots.clone()),
            Holder::Furnace(b) => Some(s.furnace_held(i, b).slots),
            Holder::Chest(b) => Some(s.chest_slots(i, b)),
            Holder::Bin => Some(vec![s.clients[i].bin]),
            _ => None,
        };
        let (fi, ti) = (from.1 as usize, to.1 as usize);
        // The holders as they will be (`b` only if another holder than `a`), what creative made and what is thrown.
        let (mut a, mut b): (Option<Vec<Slot>>, Option<Vec<Slot>>) = (slots_of(self, from.0), None);
        let mut made: Vec<(u16, i64)> = Vec::new();
        let (mut thrown, mut moved) = (None, None);
        // the water of what creative does away with, booked once the move is let through
        let mut poured = 0;
        match (from.0, to.0) {
            (Holder::Grid, _) if !ITEMS.known(from.1) || n == 0 || n > ITEMS.stack(from.1) => return false,
            // a piece only as an entry of the table names it, never the bare row (ADR 0420)
            (Holder::Grid, _) if BLOCKS.get(from.1).is_some_and(|d| d.name == engine::cut::ROW) && self.world.cuts.get(from.1).is_none() => return false,
            (Holder::Grid, Holder::Grid | Holder::Bin) => return false,
            (Holder::Grid, Holder::Ground) => {
                thrown = Some(Stack::new(from.1, n));
                made.push((from.1, n as i64));
            }
            (Holder::Grid, _) => {
                let Some(mut t) = slots_of(self, to.0) else { return false };
                let Some(slot) = t.get_mut(ti) else { return false };
                // creative's endless stack; whatever else lay in that slot is gone
                if let Some(old) = slot.filter(|o| o.item != from.1) {
                    made.push((old.item, -(old.n as i64)));
                    poured += water_in(&old);
                    *slot = None;
                }
                let before = slot.map_or(0, |o| o.n);
                if !items::rule(&mut Some(Stack::new(from.1, ITEMS.stack(from.1))), slot, n) {
                    return false;
                }
                made.push((from.1, (slot.unwrap().n - before) as i64));
                b = Some(t);
            }
            (_, Holder::Grid | Holder::Ground) => {
                let Some(s) = a.as_mut().and_then(|a| a.get_mut(fi)) else { return false };
                let Some(st) = s.filter(|st| n > 0 && n <= st.n && !items::fixed(Some(*st))) else { return false };
                *s = Some(Stack { n: st.n - n, ..st }).filter(|o| o.n > 0);
                if to.0 == Holder::Grid {
                    made.push((st.item, -(n as i64)));
                    // (a full bucket's water goes with it: booked as removed, as creative's scoop is)
                    poured += water_in(&st);
                } else {
                    thrown = Some(Stack { n, ..st });
                }
            }
            // into the bin: onto the same as far as a stack goes, else in the place of what lay there
            (f, Holder::Bin) if f != Holder::Bin => {
                let Some(s) = a.as_mut().and_then(|a| a.get_mut(fi)) else { return false };
                let Some(st) = s.filter(|st| ti == 0 && n > 0 && n <= st.n && !items::fixed(Some(*st))) else { return false };
                *s = Some(Stack { n: st.n - n, ..st }).filter(|o| o.n > 0);
                let had = self.clients[i].bin.filter(|b| b.item == st.item && b.payload == st.payload).map_or(0, |b| b.n);
                moved = Some(Stack { n, ..st });
                b = Some(vec![Some(Stack { n: had.saturating_add(n).min(ITEMS.stack(st.item)), ..st })]);
            }
            (f, t) if f == t => {
                if !items::shift(a.as_mut().unwrap(), fi, None, ti, n) {
                    return false;
                }
            }
            (_, t) => {
                let Some(mut tb) = slots_of(self, t) else { return false };
                let was = a.as_ref().and_then(|a| a.get(fi).copied().flatten());
                if !items::shift(a.as_mut().unwrap(), fi, Some(&mut tb), ti, n) {
                    return false;
                }
                // (out of the bin, nothing goes in for it: a swap would throw that away)
                if from.0 == Holder::Bin && a.as_ref().unwrap()[fi].is_some_and(|s| was.is_none_or(|w| (w.item, w.payload) != (s.item, s.payload))) {
                    return false;
                }
                b = Some(tb);
            }
        }
        // a furnace keeps its slots' rules too: fuel, mould, nothing put into what comes out
        let fits = |h: Holder, s: &Option<Vec<Slot>>| match h {
            Holder::Ape => s.as_ref().is_none_or(|s| items::ape_fits(s)),
            Holder::Furnace(fb) => s.as_ref().is_none_or(|s| self.furnace_at(i, fb).is_some_and(|d| {
                let f = self.furnace_held(i, fb);
                engine::furnace::fits(s, &f.slots, &engine::recipes::RECIPES, d, &f.choice)
            })),
            _ => true,
        };
        if !fits(from.0, &a) || !fits(to.0, &b) {
            return false;
        }
        for (k, d) in made {
            *self.item_made.entry(k).or_default() += d;
        }
        self.removed += poured;
        for (h, s) in [(from.0, a), (to.0, b)] {
            let Some(s) = s else { continue };
            match h {
                Holder::Ape => self.clients[i].slots = s,
                Holder::Pile(c) => {
                    if s.iter().all(Option::is_none) {
                        self.piles.remove(&key(c));
                    } else {
                        self.piles.get_mut(&key(c)).unwrap().slots = s;
                    }
                    self.piles_changed.push(c);
                }
                Holder::Furnace(fb) => {
                    let mut f = self.furnace_held(i, fb);
                    // (a machine aboard fetches no more of what is taken out of it by hand: `works`)
                    if from.0 == h && engine::furnace::INS.contains(&fi) && self.furnace_at(i, fb).is_some_and(|d| !d.assembles) {
                        f.choice = None;
                    }
                    f.slots = s;
                    self.alarms.touched(key(fb));
                    self.set_furnace(i, fb, f);
                }
                Holder::Chest(cb) => self.set_chest_slots(i, cb, s),
                // what goes in counts as gone at once, whatever becomes of it there; what is taken back, as made again
                Holder::Bin if to.0 == h => {
                    let st = moved.expect("it left a slot");
                    *self.item_made.entry(st.item).or_default() -= st.n as i64;
                    self.removed += water_in(&st);
                    self.clients[i].bin = s[0];
                }
                // (`was` less what stays)
                Holder::Bin => {
                    let was = std::mem::replace(&mut self.clients[i].bin, s[0]);
                    for (st, d) in [(was, 1), (s[0], -1)].into_iter().filter_map(|(s, d)| Some((s?, d))) {
                        *self.item_made.entry(st.item).or_default() += d * st.n as i64;
                        self.removed -= d * water_in(&st);
                    }
                }
                _ => {}
            }
        }
        if let Some(t) = thrown {
            self.throw(i, vec![t]);
        }
        true
    }
}
