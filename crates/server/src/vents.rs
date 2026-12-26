//! Server: the vents (`engine::vents`): their eruptions' lava laid, what stands in it burnt, the ground fallen in, those near warned.
//! Nothing outside a vent's marked area is touched.
use engine::notice::{Notice, Tone};
use super::*;
use engine::vents::{Kind, Phase, Vent, WARN_S};

/// How far past a vent's ring a player is told that it stirs, m: close enough to walk in before it goes. Who comes nearer later is told as they walk in.
pub(super) const TOLD_M: f64 = 150.0;

impl Server {
    /// Once a second (each tick while time runs fast), on every body that is loaded.
    /// shortcut: an eruption nobody has loaded the ground for leaves nothing behind, and one cut short by a restart goes on with its next
    /// step, until a world far away is to change by itself.
    pub(super) fn run_vents(&mut self) {
        // (while the clock runs so fast that a tick passes over a step of an eruption, none comes: they would lay sheets by the dozen a second)
        let step = engine::vents::LASTS_S / engine::vents::SPREADS as f64;
        if self.warp <= 1 && !self.tick.is_multiple_of(TICK_HZ as u64) || self.warp as f64 / TICK_HZ > step {
            return;
        }
        for b in 1..self.world.bodies.len() {
            if self.world.loaded(b) && !(self.world.vents(b).is_empty() && self.world.valleys(b).is_empty()) && !self.world.quiet.contains_key(&(b as u16)) {
                self.judge_vents(b);
            }
            for k in 0..if self.world.loaded(b) { self.world.vents(b).len() } else { 0 } {
                let (Some((e, now)), v) = (self.world.vent_now(b, k), self.world.vents(b)[k]) else { continue };
                // (seen for the first time in this eruption: what came before is not made up for)
                let had = self.vent_phase.insert((b, k), (e.window, now)).filter(|w| w.0 == e.window);
                // (nor is it done twice when the clock is set back)
                let was = had.map_or(Phase::Quiet, |w| w.1.min(now));
                match now {
                    Phase::Stirs if was != now => {
                        let r = self.world.bodies[b].radius;
                        let ice = self.world.ice_vents(b);
                        let secs = (e.start - self.world.time).min(WARN_S).max(0.0);
                        for c in self.clients.iter_mut().filter(|c| self.world.frame_at(c.phys.pos) == b) {
                            let far = v.far((c.phys.pos - self.world.bodies[b].centre).normalize_or_zero(), r);
                            if far < v.reach + TOLD_M {
                                c.tell(warning(&v, ice, far, Some(secs)));
                                if far < v.reach {
                                    // (told what matters: not what the area is as well)
                                    c.vent = Some((b, k));
                                }
                            }
                        }
                    }
                    Phase::Erupts(n) => {
                        if n <= v.kind.drops() && had.is_some_and(|w| w.1 < now) {
                            self.fall_in(b, k);
                        }
                        if let Some(m) = e.sheet(&v, n).filter(|_| was != now) {
                            let had = self.world.bodies[b].melts().iter().find(|o| o.dir == m.dir && o.born == m.born).map_or(0.0, |o| o.reach);
                            self.lay_melt_sheet(b, m);
                            self.burn_ring(b, m.dir, had, m.reach);
                        }
                        let seed = (self.seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.tick0.wrapping_add(self.tick);
                        // (only where someone may see them, and leaving room for the home volcano's)
                        let at = self.world.bodies[b].centre + v.dir * self.world.bodies[b].radius;
                        let seen = self.clients.iter().any(|c| c.near(at, engine::events::ERUPT_SEEN / 4.0));
                        let room = (commands::MAX_BOMBS / 2).saturating_sub(self.bombs);
                        for t in self.world.vent_bombs(b, k, seed).into_iter().take(if seen { room } else { 0 }) {
                            self.throw_body(&t);
                            self.bombs += 1;
                        }
                    }
                    Phase::Fallen if e.collapse && matches!(was, Phase::Erupts(_) | Phase::Spent) => self.fall_in(b, k),
                    _ => {}
                }
            }
        }
        // whoever comes into an area hears what it is, or to leave it if it is about to go
        for c in &mut self.clients {
            let at = self.world.vent_at(c.phys.pos).map(|(b, k, _)| (b, k));
            if let Some((b, k)) = at.filter(|_| at != c.vent && !c.spectator) {
                let v = self.world.vents(b)[k];
                let left = match self.world.vent_now(b, k) {
                    Some((e, Phase::Stirs)) => Some(Some((e.start - self.world.time).clamp(0.0, WARN_S))),
                    Some((_, Phase::Erupts(_))) => Some(None),
                    _ => None,
                };
                if let Some(secs) = left {
                    c.tell(warning(&v, self.world.ice_vents(b), 0.0, secs));
                    c.vent = at;
                    continue;
                }
                let what = match v.kind {
                    Kind::Lava if self.world.ice_vents(b) => "An ice volcano: slush comes up here at times",
                    Kind::Lava => "Lava comes up here at times",
                    Kind::Sinks => "The crust sinks here at times",
                    Kind::Slips(_) => "The ground slips here at times",
                    Kind::Cracks(_) => "The ice cracks open here at times",
                };
                // (a card of its own: a warning said in the same tick stays)
                c.tell(Notice::new(Tone::Care, "vent:area", what, "Build outside the ring on the map"));
            }
            c.vent = at;
        }
    }

    /// What the home's volcanoes do, once a second, to who can see their plume; one round the planet is safe, and need not know. `stages`: what they came
    /// to this second (`World::erupt`). Who comes within sight while one erupts hears it then, and who heard it hears that it is over, wherever at home.
    pub(super) fn tell_volcanoes(&mut self, stages: &[(usize, engine::world::Stage)]) {
        let b = &self.world.bodies[0];
        for (k, crater) in b.craters().iter().enumerate() {
            let open = self.world.water.chambers.get(k).is_some_and(|c| c.1);
            let stirs = stages.contains(&(k, engine::world::Stage::Stirs));
            let top = b.centre + b.dir(crater.face as usize, crater.at.0, crater.at.1) * b.radius;
            for c in &mut self.clients {
                let home = self.world.frame_at(c.phys.pos) == 0;
                let sees = home && c.near(top, engine::events::ERUPT_SEEN);
                let knows = c.volcanoes.contains(&k);
                let (tone, what) = if open && sees && !knows {
                    c.volcanoes.push(k);
                    (Tone::Bad, "A volcano erupts")
                } else if !open && knows {
                    c.volcanoes.retain(|o| *o != k);
                    (Tone::Info, "The volcano is quiet again")
                } else if stirs && sees {
                    (Tone::Care, "A volcano is about to erupt")
                } else {
                    continue;
                };
                if home {
                    c.tell(Notice::new(tone, "volcano", what, format!("{} of you", engine::meteorites::way(b.centre, c.phys.pos, top))));
                }
            }
        }
    }

    /// Which vents of body `b` never erupt: those with anything built, dug or parked in their area when the body first comes in with
    /// vents. In a world from before them people built where no mark warned them (the developer's rule: damage only where it was marked
    /// from the start); on a new world nobody has been yet. Kept in the save, so what is built there later is at its builder's risk.
    fn judge_vents(&mut self, b: usize) {
        let body = &self.world.bodies[b];
        let cells = self.world.edits.iter().filter(|(k, _)| k.body as usize == b).flat_map(|(k, cells)| cells.keys().map(|pos| self.world.block_centre(Block { body: k.body, face: k.face, pos: *pos })));
        let parked = self.world.rigid.list.iter().filter(|r| r.loose.is_none() && !r.debris && self.world.frame_at(r.pos) == b).map(|r| r.pos);
        let vents = self.world.vents(b);
        let mut quiet = vec![false; vents.len()];
        // (a few metres more: a wall on the ring's very edge)
        for d in cells.chain(parked).map(|p| (p - body.centre).normalize_or_zero()) {
            vents.iter().zip(&mut quiet).for_each(|(v, q)| *q |= v.far(d, body.radius) < v.reach + 8.0);
        }
        let mut quiet: Vec<[f64; 3]> = vents.iter().zip(quiet).filter(|q| q.1).map(|q| q.0.dir.to_array()).collect();
        quiet.extend(self.judge_floods(b));
        let told = !quiet.is_empty();
        self.world.quiet.insert(b as u16, quiet);
        if told {
            for c in &self.clients {
                c.link.send(ToClient::QuietVents(self.world.quiet.clone().into_iter().collect()));
            }
        }
    }

    /// The ground of vent `k` of body `b` falls in, emptied, or a step down as its root peels off: a pit in the land (`World::add_scar`), and what stood there gone. Nothing once
    /// it has all its pits.
    pub(super) fn fall_in(&mut self, b: usize, k: usize) {
        let (body, v) = (self.world.bodies[b].clone(), self.world.vents(b)[k]);
        let seed = body.map().map_or(0, |m| m.seed as u64);
        let has = body.scars();
        let Some(s) = (0..v.pits()).map(|n| v.pit(seed, k, n, body.radius)).find(|s| !has.contains(s)) else { return };
        self.world.add_scar(b, s);
        self.world.follow_land(b, s.dir, s.reach());
        let mid = self.world.air_over_ground(b, s.dir);
        self.burn_builds(mid, s.dir, 0.0, s.radius);
        // (what is parked there drops with it; its own size and the pit's depth more than the pit)
        self.world.rigid.wake_round(self.world.block_centre(mid), s.radius + 32.0);
        for c in &mut self.clients {
            c.link.send(ToClient::Scars(vec![(b as u16, s)]));
            if v.kind == Kind::Lava && self.world.frame_at(c.phys.pos) == b && v.far((c.phys.pos - body.centre).normalize_or_zero(), body.radius) < v.reach + TOLD_M {
                c.tell(Notice::new(Tone::Bad, "vent", "The emptied vent falls in", ""));
            }
        }
    }
}

/// `secs` s as a warning says them.
pub(super) fn left(secs: f64) -> String {
    if secs < 100.0 { format!("{secs:.0} s") } else { format!("{:.0} minutes", (secs / 60.0).ceil()) }
}

/// What a player `far` m from vent `v` is told as it stirs, `secs` s ahead; none: it erupts already.
fn warning(v: &Vent, ice: bool, far: f64, secs: Option<f64>) -> Notice {
    let what = match v.kind {
        Kind::Lava if ice => "An ice volcano erupts",
        Kind::Lava => "A vent erupts",
        Kind::Sinks => "The crust sinks",
        Kind::Slips(_) => "The ground slips",
        Kind::Cracks(_) => "The ice cracks open",
    };
    let (tone, todo) = if far < v.reach { (Tone::Bad, "Leave its ring on the map now".to_string()) } else { (Tone::Info, format!("{far:.0} m from here. You are safe")) };
    let when = match secs {
        None => "now".to_string(),
        Some(s) => format!("in {}", left(s)),
    };
    Notice::new(tone, "vent", format!("{what} {when}"), todo)
}
