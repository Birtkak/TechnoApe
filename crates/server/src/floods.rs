//! Server: Titan's floods (`engine::floods`): those in a valley warned as the storm gathers, and what stands low in it washed loose.
//! Nothing outside the marked ground is touched, nor a valley somebody had built in before the map marked it (`judge_floods`).
use super::vents::TOLD_M;
use super::*;
use engine::floods::{Phase, WARN_S};
use engine::notice::{Notice, Tone};

/// The most things washed loose at a time (each `LOOK_S` s).
const LOOSE: usize = 48;
const LOOK_S: u64 = 2;

impl Server {
    /// Once a second, on every body that is loaded.
    /// shortcut: a flood nobody has the ground loaded for harms nothing, as an eruption's lava, until a world far away is to change by itself.
    pub(super) fn run_floods(&mut self, changed: &mut Vec<(Block, u16)>) {
        // (while a tick passes over a flood's rise none comes, as `run_vents`)
        if self.warp <= 1 && !self.tick.is_multiple_of(TICK_HZ as u64) || self.warp as f64 / TICK_HZ > engine::floods::RISE_S {
            return;
        }
        for b in 1..self.world.bodies.len() {
            // (nor one not judged yet, `judge_floods`: while time runs fast `run_vents` judges none)
            if !self.world.loaded(b) || self.world.valleys(b).is_empty() || !self.world.quiet.contains_key(&(b as u16)) {
                continue;
            }
            let mut high = false;
            // who was told in this pass: valleys that flood together say it once, first to who stands in one
            let mut told_of: Vec<(u32, usize)> = Vec::new();
            let mut near: Vec<(u32, usize, Notice)> = Vec::new();
            for k in 0..self.world.valleys(b).len() {
                let Some(f) = self.world.flood_now(b, k) else { continue };
                let now = f.phase(self.world.time);
                high |= f.rise(self.world.time) > 0.0;
                let was = self.flood_phase.insert((b, k), (f.window, now)).filter(|w| w.0 == f.window).map_or(Phase::Quiet, |w| w.1);
                if was >= now || !matches!(now, Phase::Gathers | Phase::Rises) {
                    continue;
                }
                let (v, body) = (&self.world.valleys(b)[k], &self.world.bodies[b]);
                let secs = (f.start - self.world.time).clamp(0.0, WARN_S);
                for c in self.clients.iter_mut().filter(|c| self.world.frame_at(c.phys.pos) == b) {
                    let d = (c.phys.pos - body.centre).normalize_or_zero();
                    let inside = self.world.valley_of(b, d) == Some(k);
                    if inside {
                        c.tell(told(now, true, secs));
                        c.valley = Some((b, k));
                        told_of.push((c.player.id, v.with));
                    } else if now == Phase::Gathers && v.mid.distance(d) * body.radius < v.reach + TOLD_M {
                        near.push((c.player.id, v.with, told(now, false, secs)));
                    }
                }
            }
            for (id, with, card) in near {
                if !told_of.contains(&(id, with)) {
                    told_of.push((id, with));
                    self.clients.iter().filter(|c| c.player.id == id).for_each(|c| c.tell(card.clone()));
                }
            }
            if high && (self.tick / TICK_HZ as u64).is_multiple_of(LOOK_S) {
                self.wash(b, changed);
            }
        }
        for c in &mut self.clients {
            let at = self.world.valley_at(c.phys.pos);
            if at.is_some() && at != c.valley && !c.spectator {
                // (who walks in while its storm gathers or its river is up was told of neither)
                let f = at.and_then(|(b, k)| self.world.flood_now(b, k)).map(|f| (f.phase(self.world.time), (f.start - self.world.time).clamp(0.0, WARN_S)));
                c.tell(match f {
                    Some((p @ (Phase::Gathers | Phase::Rises | Phase::Stands), secs)) => told(p, true, secs),
                    _ => Notice::new(Tone::Care, "flood:area", "This valley floods at times", "Build outside its blue dots on the map"),
                });
            }
            c.valley = at;
        }
    }

    /// What a flood on body `b` has reached and is no whole block (a machine, a belt, a wire, a chest, a door) is washed off its place and floats, its
    /// contents with it. Walls and floors stand, cut ones too, and so do the great machines, bolted to theirs, and a ship with all aboard it.
    fn wash(&mut self, b: usize, changed: &mut Vec<(Block, u16)>) {
        let w = &self.world;
        let mut loose: Vec<(Block, u16)> = w.models.iter().filter(|(c, m)| c.body as usize == b && w.washes(**c) && engine::multiblocks::middle(w, **c).is_none() && loosens(**m)).map(|(c, m)| (*c, *m)).collect();
        // (the lowest first, the same on every run: the models are a hash map's)
        loose.sort_unstable_by_key(|(c, _)| (c.pos.z, c.face, c.pos.x, c.pos.y));
        if loose.is_empty() {
            return;
        }
        let helms = w.models.iter().filter(|(c, m)| c.body as usize == b && engine::ship::is_helm(**m)).map(|(c, _)| *c);
        let ships: std::collections::HashSet<Block> = helms.filter_map(|h| Some((h, self.hull(h).ok()?))).flat_map(|(h, cells)| cells.into_iter().filter_map(move |o| ships::step(w, h, o))).collect();
        loose.retain(|(c, _)| !ships.contains(c));
        for (c, m) in loose.into_iter().take(LOOSE) {
            if self.world.block(c) != m {
                continue;
            }
            if let Some(p) = engine::edit::partner(&self.world, c, m) {
                self.events.push(Event::Edit { at: p, was: self.world.block(p), now: AIR, by: None });
                self.world.set_block(p, AIR);
                changed.push((p, AIR));
            }
            self.events.push(Event::Edit { at: c, was: m, now: AIR, by: None });
            self.world.set_block(c, AIR);
            changed.push((c, AIR));
            self.knock_off(c, m);
        }
    }

    /// Which valleys of body `b` never flood: those with anything built, dug or parked on their marked ground when the body first comes in with
    /// them, as `judge_vents`; and with one, all whose low ground meets its.
    pub(super) fn judge_floods(&self, b: usize) -> Vec<[f64; 3]> {
        let (body, valleys) = (&self.world.bodies[b], self.world.valleys(b));
        if valleys.is_empty() {
            return Vec::new();
        }
        let cells = self.world.edits.iter().filter(|(k, _)| k.body as usize == b).flat_map(|(k, cells)| cells.keys().map(|pos| self.world.block_centre(Block { body: k.body, face: k.face, pos: *pos })));
        let parked = self.world.rigid.list.iter().filter(|r| r.loose.is_none() && !r.debris && self.world.frame_at(r.pos) == b).map(|r| r.pos);
        let mut quiet = vec![false; valleys.len()];
        for p in cells.chain(parked) {
            if let Some(k) = self.world.valley_of(b, (p - body.centre).normalize_or_zero()) {
                quiet[valleys[k].with] = true;
            }
        }
        valleys.iter().filter(|v| quiet[v.with]).map(|v| v.mouths[0].to_array()).collect()
    }
}

/// Whether a flood takes `m` along: a thing with a shape of its own, but not a plant, a cut block, a hull's slope or a part of a ship.
fn loosens(m: u16) -> bool {
    let Some(d) = BLOCKS.get(m) else { return false };
    d.fluff.is_none() && !engine::cut::is(m) && !d.name.contains("ship hull") && engine::ship::SHIPS.of(m).is_none()
}

/// What a player is told as a valley's storm gathers and as its river rises: what is the matter, then what to do about it.
fn told(p: Phase, inside: bool, secs: f64) -> Notice {
    match (p, inside) {
        (Phase::Gathers, true) => Notice::new(Tone::Bad, "flood", format!("This valley floods in {}", crate::vents::left(secs)), "Climb out past the blue dots on the map"),
        (Phase::Gathers, false) => Notice::new(Tone::Info, "flood", "A valley near you is about to flood", "Stay outside its blue dots on the map"),
        (Phase::Stands, _) => Notice::new(Tone::Bad, "flood", "This valley is flooded", "Get to high ground now"),
        _ => Notice::new(Tone::Bad, "flood", "The river is rising", "Get to high ground now"),
    }
}
