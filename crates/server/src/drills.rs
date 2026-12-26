//! Server: the prospecting drill (ADR 0475): on a shaft and on bare stone, a steel drill bit fitted, it cracks the 2 x 2 column under itself a layer at
//! a time, `survey::DEEP` down, and takes nothing. A hole done, the bit is worn out and the drill knows the ore about it (`engine::survey`), which its
//! page saves to the map of everyone. The holes under way and the findings are kept beside the save (`<save>.survey`).
//! shortcut: they are not recorded, so a recording begun on a save with a hole under way replays without it; log them as the air is when that is needed.
use super::*;
use engine::survey::{self, Finding, DEEP, HOLE};
use glam::IVec3;

/// Seconds a layer of four takes at the drill's full rate (taste default: a hole in a little over 3 minutes).
const LAYER_S: f32 = 3.0;

/// A drill with a bit in it or a hole done.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Drill {
    /// Layers cracked, and the seconds on the next.
    deep: i32,
    secs: f32,
    /// The hole done: what it found.
    found: Option<Finding>,
}

/// What `<save>.survey` holds: the drills by cell, and the findings saved to the map.
pub type SurveyFile = (Vec<(PileKey, Drill)>, Vec<Finding>);

/// A layer for the drill at its turn: the rock to crack in it, or what is in the way.
enum Layer {
    Rock(Vec<Block>),
    Blocked,
}

impl Server {
    fn is_drill(&self, b: Block) -> bool {
        self.exists(b) && self.world.block(b) == BLOCKS.id("prospecting drill")
    }

    /// The four cells `deep` under the drill at `b`; None over a face's edge or under the world's floor.
    fn drill_layer(&self, b: Block, deep: i32) -> Option<[Block; 4]> {
        let n = self.world.bodies[b.body as usize].n;
        let cells = HOLE.map(|d| Block { pos: b.pos + d - IVec3::Z * deep, ..b });
        cells.iter().all(|c| (0..n).contains(&c.pos.x) && (0..n).contains(&c.pos.y) && c.pos.z >= 0 && !self.world.closed_floor(*c)).then_some(cells)
    }

    /// Whether the drill at `b` stands on bare stone with all of its 2 x 2.
    fn drill_stands(&self, b: Block) -> bool {
        let cracked = BLOCKS.id("cracked stone");
        self.drill_layer(b, 1).is_some_and(|l| l.iter().all(|c| Some(self.world.block(*c)).is_some_and(|m| m == cracked || survey::cracks(m))))
    }

    /// The layer `deep` under the drill at `b`: never through what someone put there (a chest, a machine, a bed).
    fn drill_rock(&self, b: Block, deep: i32) -> Layer {
        let Some(cells) = self.drill_layer(b, deep) else { return Layer::Blocked };
        if cells.iter().any(|c| self.built(*c)) {
            return Layer::Blocked;
        }
        Layer::Rock(cells.into_iter().filter(|c| survey::cracks(self.world.block(*c))).collect())
    }

    /// Whether someone put what is at `c` there (a chest, a machine, a bed, a solar panel, a piece of a steel boiler): no drill goes through it.
    pub(super) fn built(&self, c: Block) -> bool {
        let m = self.world.block(c);
        // (what a recipe makes, no ground holds: a solar panel, a casing, a hull, planks)
        BLOCKS.get(m).is_some_and(|d| d.window.is_some() || d.model.is_some() || d.above.is_some() || d.below.is_some()) || engine::recipes::RECIPES.making(m).is_some() || engine::multiblocks::of(&self.world, c).is_some()
    }

    /// The cell the mining drill at `b` digs next and its block ([draft]): layer by layer along its head's line, `MINE_REACH` at most, the
    /// middle first and then the eight round it, the first that is not open (its own hole, a cave). A middle that is a liquid, something
    /// built, rock past its grade, over a face's edge or the world's floor ends it (water let into the tunnel too); one beside it that is, stays. None when there is none
    /// left, no room for what the next gives, or `b` is no mining drill.
    pub(super) fn mine_next(&self, b: Block) -> Option<(Block, u16)> {
        // (and only with room for what it gives in the holder behind it: full, it stops, ADR 0488)
        self.mine_ahead(b).filter(|c| self.room_for(self.down_chutes(self.mine_out(b)), mined(c.1)))
    }

    /// `mine_next` whether or not there is room for it.
    pub(super) fn mine_ahead(&self, b: Block) -> Option<(Block, u16)> {
        let ahead = mine_way(self.world.block(b))?;
        let side = IVec3::new(ahead.y, ahead.x, 0);
        let n = self.world.bodies[b.body as usize].n;
        for k in 1..=MINE_REACH {
            for (x, z) in RING {
                let c = Block { pos: b.pos + ahead * k + side * x + IVec3::Z * z, ..b };
                let middle = (x, z) == (0, 0);
                let out = !(0..n).contains(&c.pos.x) || !(0..n).contains(&c.pos.y) || self.world.closed_floor(c);
                let m = if out { AIR } else { self.world.block(c) };
                let Some(d) = BLOCKS.get(m).filter(|d| !out && d.solid) else {
                    // (water asked of the middle alone: a drill done with its tunnel looks down all of it every power step)
                    if middle && (out || self.world.fluid_surface(self.world.block_centre(c)).is_some()) {
                        return None;
                    }
                    continue;
                };
                if self.built(c) || d.hardness <= 0.0 || d.flame || d.tool.is_some() && d.grade > MINE_GRADE {
                    if middle {
                        return None;
                    }
                    continue;
                }
                return Some((c, m));
            }
        }
        None
    }

    /// Every mining drill at work a tick on by its power share ([draft]): a cell dug through is this tick's edit, and what it gives goes into
    /// the holder (or down the chute) behind the drill, or lies there.
    pub(super) fn mining(&mut self, changed: &mut Vec<(Block, u16)>) {
        self.mining.retain(|k, _| mine_way(self.world.block(unkey(*k))).is_some());
        let at_work: Vec<PileKey> = self.elec.working().filter(|k| mine_way(self.world.block(unkey(*k))).is_some()).collect();
        for k in at_work {
            let b = unkey(k);
            let Some((c, m)) = self.mine_next(b) else { continue };
            // (an iridium head, and a magnet motor beside it)
            let by = self.geared(b) * if is_iridium(self.world.block(b)) { IRIDIUM } else { 1.0 };
            // (seconds on another cell, or another block in it, start again: the review)
            let on = self.mining.entry(k).or_insert((c, m, 0.0));
            if (on.0, on.1) != (c, m) {
                *on = (c, m, 0.0);
            }
            on.2 += self.dt as f32 * self.elec.share(k) * by;
            if on.2 < BLOCKS.get(m).map_or(0.0, |d| d.hardness) / MINE_SPEED {
                continue;
            }
            self.mining.remove(&k);
            self.world.set_block(c, engine::blocks::AIR);
            changed.push((c, engine::blocks::AIR));
            let (item, n) = mined(m);
            // (booked as a hand's dig books what it takes: made, the cell's block no item of the ledger)
            *self.item_made.entry(item).or_default() += n as i64;
            self.factory.note(self.tick, k, self.world.block(unkey(k)), &[(item, n as i64)]);
            self.alarms.made(self.tick, k, &[(item, n as i64)]);
            let behind = self.mine_out(b);
            let left = self.fill(self.down_chutes(behind), Stack::new(item, n));
            if left > 0 {
                self.lay(behind, vec![Stack::new(item, left)], (0, 0));
            }
        }
    }

    /// Where the mining drill at `b` puts what it digs: the cell behind it, or its own when that is over its face's edge (the review).
    pub(super) fn mine_out(&self, b: Block) -> Block {
        self.behind(b)
    }

    /// Whether the drill at `b` has rock to bore: what makes it a load on its shaft.
    pub(super) fn drills_now(&self, b: Block) -> bool {
        self.drills.get(&key(b)).is_some_and(|d| d.found.is_none() && self.drill_stands(b) && matches!(self.drill_rock(b, d.deep + 1), Layer::Rock(_)))
    }

    /// Every drill a tick on, by the drive its shaft gave it; a layer bored through is this tick's edits.
    pub(super) fn drills(&mut self, changed: &mut Vec<(Block, u16)>) {
        let cracked = BLOCKS.id("cracked stone");
        for k in self.drills.keys().copied().collect::<Vec<_>>() {
            let b = unkey(k);
            // (a body not loaded yet reads as air: its drills wait for it)
            if !self.world.loaded(b.body as usize) {
                continue;
            }
            if !self.is_drill(b) {
                // taken up: a bit that bored nothing comes back, one begun on a hole is lost with it
                let d = self.drills.remove(&k).unwrap();
                if d.deep == 0 && d.found.is_none() {
                    self.lay(b, vec![Stack::new(bit(), 1)], (0, 0));
                }
                continue;
            }
            // (on ground less than a hole deep the world's floor ends it: the hole is done there; the review)
            let d = &self.drills[&k];
            if d.found.is_none() && d.deep > 0 && self.drill_layer(b, d.deep + 1).is_none() {
                let found = survey::read(&self.world, b);
                self.drills.get_mut(&k).unwrap().found = Some(found);
                continue;
            }
            let rate = self.shafts.drive(k);
            if rate <= 0.0 || !self.drills_now(b) {
                continue;
            }
            let d = self.drills.get_mut(&k).unwrap();
            d.secs += self.dt as f32 * rate;
            if d.secs < LAYER_S {
                continue;
            }
            (d.deep, d.secs) = (d.deep + 1, 0.0);
            let deep = d.deep;
            let Layer::Rock(rock) = self.drill_rock(b, deep) else { continue };
            for c in rock {
                self.world.set_block(c, cracked);
                changed.push((c, cracked));
            }
            if deep >= DEEP {
                let found = survey::read(&self.world, b);
                self.drills.get_mut(&k).unwrap().found = Some(found);
            }
        }
    }

    /// Whether client i can work the drill at `at`: alive, no spectator, within reach.
    fn at_drill(&self, i: usize, at: Block) -> bool {
        let c = &self.clients[i];
        self.is_drill(at) && !c.spectator && c.vitals.dead.is_none() && self.world.block_centre(at).distance(c.phys.pos) <= items::BENCH_REACH
    }

    /// Client i uses the drill at `at`: a steel bit in hand goes in when it has none, and its page is told.
    pub(super) fn use_drill(&mut self, i: usize, at: Block) {
        if !self.at_drill(i, at) {
            return;
        }
        let c = &mut self.clients[i];
        let hand = c.hand as usize;
        if let Some(st) = c.slots[hand].filter(|s| s.item == bit() && !self.drills.contains_key(&key(at))) {
            c.slots[hand] = (st.n > 1).then_some(Stack { n: st.n - 1, ..st });
            c.inv_dirty = true;
            self.drills.insert(key(at), Drill::default());
        }
        let d = self.drills.get(&key(at));
        let line = match d {
            Some(Drill { found: Some(_), .. }) => format!("The hole is done, {DEEP} m. Its bit is worn out: move the drill for the next."),
            _ if !self.drill_stands(at) => "It stands on bare stone only: clear the 2 x 2 under it.".into(),
            None => "No bit. Use a steel drill bit on it.".into(),
            Some(d) if matches!(self.drill_rock(at, d.deep + 1), Layer::Blocked) => format!("{} of {DEEP} m. Something built is in the way below.", d.deep),
            Some(d) if self.shafts.drive(key(at)) <= 0.0 => format!("{} of {DEEP} m. It waits for a turning shaft.", d.deep),
            Some(d) => format!("{} of {DEEP} m. Boring.", d.deep),
        };
        let found = d.and_then(|d| d.found.clone());
        let saved = self.findings.iter().any(|f| Some(f.at) == found.as_ref().map(|f| f.at));
        self.clients[i].link.send(ToClient::Drill { at, line, found, saved });
    }

    /// Client i saves the finding of the drill at `at` to everyone's map; one of the same place it replaces.
    pub(super) fn save_finding(&mut self, i: usize, at: Block) {
        let found = self.drills.get(&key(at)).and_then(|d| d.found.clone()).filter(|_| self.at_drill(i, at));
        let Some(f) = found else { return };
        // (saved again from another page: the mark someone set stays; the review)
        let mined = self.findings.iter().any(|o| o.at == f.at && o.mined);
        let f = Finding { by: self.clients[i].player.name.clone(), mined, ..f };
        self.findings.retain(|o| o.at != f.at);
        self.findings.push(f.clone());
        self.tell_finding(f);
    }

    /// Anyone alive and playing (client i) marks the finding at `at` mined out, or not after all; once a second at most.
    pub(super) fn mark_mined(&mut self, i: usize, at: Block, mined: bool) {
        let c = &mut self.clients[i];
        if c.spectator || c.vitals.dead.is_some() || c.marked.is_some_and(|t| self.tick.saturating_sub(t) < 20) {
            return;
        }
        c.marked = Some(self.tick);
        if let Some(f) = self.findings.iter_mut().find(|f| f.at == at && f.mined != mined) {
            f.mined = mined;
            let f = f.clone();
            self.tell_finding(f);
        }
    }

    pub(super) fn tell_finding(&self, f: Finding) {
        for c in &self.clients {
            c.link.send(ToClient::Findings(vec![f.clone()]));
        }
    }
}

/// What a mining drill's dig of block `m` gives, as a pick's would: what it yields (coal's lumps), else its rubble, else the block itself as
/// it drops. shortcut: no flint from gravel (`edit::held`), no crop's seeds, no cut piece's shape; add them when a drill should find them.
pub(super) fn mined(m: u16) -> (u16, u16) {
    engine::edit::yields(m).unwrap_or_else(|| (BLOCKS.get(m).and_then(|d| d.rubble.or(d.drops)).unwrap_or(m), 1))
}

/// Cells along its line a mining drill digs at most, the least grade of tool whose rock it takes (an iron pick's: every ore of the Electric
/// age, not the deep rock that waits for grade 4) and its speed against a block's hardness, as a pick's (taste defaults; [draft]).
const MINE_REACH: i32 = 16;
/// The cells of a mining drill's layer, across and up from its line: the middle, then the eight round it (the developer, 2026-12-23: a drill on
/// a belt is how ore is dug before the rocket; one cell wide it was done in under a minute).
const RING: [(i32, i32); 9] = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)];
const MINE_GRADE: u8 = 3;
const MINE_SPEED: f32 = 3.0;

/// How much faster an iridium head digs (the developer, 2026-12-24).
const IRIDIUM: f32 = 2.0;

fn is_iridium(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("iridium mining drill"));
    BLOCKS.get(m).is_some_and(|d| d.upright() == *ID)
}

/// The way mining drill `m`'s head faces (its model's +z, turned a half in its file: `edit::TURNS` by its turn, the look it was placed
/// along); None for any other block.
pub(super) fn mine_way(m: u16) -> Option<IVec3> {
    // (kept: asked of every working machine every tick, thousands of belts among them)
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("mining drill"));
    let d = BLOCKS.get(m).filter(|d| d.upright() == *ID || is_iridium(m))?;
    let t = engine::edit::TURNS[d.turn as usize];
    Some(IVec3::new(t[0], t[1], 0))
}

fn bit() -> u16 {
    ITEMS.named("steel drill bit").expect("data/items.toml has the bit")
}
