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
        let made = |c: &Block| BLOCKS.get(self.world.block(*c)).is_some_and(|d| d.window.is_some() || d.model.is_some() || d.above.is_some() || d.below.is_some()) || engine::multiblocks::of(&self.world, *c).is_some();
        if cells.iter().any(made) {
            return Layer::Blocked;
        }
        Layer::Rock(cells.into_iter().filter(|c| survey::cracks(self.world.block(*c))).collect())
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

    fn tell_finding(&self, f: Finding) {
        for c in &self.clients {
            c.link.send(ToClient::Findings(vec![f.clone()]));
        }
    }
}

fn bit() -> u16 {
    ITEMS.named("steel drill bit").expect("data/items.toml has the bit")
}
