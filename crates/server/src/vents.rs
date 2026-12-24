//! Server: the vents (`engine::vents`): their eruptions' lava laid, what stands in it burnt, the ground fallen in, those near warned.
//! Nothing outside a vent's marked area is touched.
use super::*;
use engine::vents::{Kind, Phase, Vent, WARN_S};

/// How far from a vent a player on its world is told that it stirs, m.
const TOLD_M: f64 = 1500.0;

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
            if self.world.loaded(b) && !self.world.vents(b).is_empty() && !self.world.quiet.contains_key(&(b as u16)) {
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
                        let secs = (e.start - self.world.time).min(WARN_S).max(0.0);
                        for c in self.clients.iter_mut().filter(|c| self.world.frame_at(c.phys.pos) == b) {
                            let far = v.far((c.phys.pos - self.world.bodies[b].centre).normalize_or_zero(), r);
                            if far < TOLD_M {
                                c.link.send(ToClient::Chat(warning(&v, far, secs)));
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
        // whoever comes into an area hears what it is
        for c in &mut self.clients {
            let at = self.world.vent_at(c.phys.pos).map(|(b, k, _)| (b, k));
            if let Some((b, k)) = at.filter(|_| at != c.vent && !c.spectator) {
                let what = match self.world.vents(b)[k].kind {
                    Kind::Lava => "Vent area: lava comes up here about once an hour and burns what is built",
                    Kind::Sinks => "Sinking crust: about every two hours the ground drops here and lava floods it",
                    Kind::Slips(_) => "A fault: about every two hours the ground slips here, until a trough has opened",
                    Kind::Cracks(_) => "Cracking ice: about once an hour the ice tears open here, until the crack has run its length",
                };
                c.link.send(ToClient::Chat(format!("{what}. Outside its ring on the map every building is safe")));
            }
            c.vent = at;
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
        let quiet: Vec<[f64; 3]> = vents.iter().zip(quiet).filter(|q| q.1).map(|q| q.0.dir.to_array()).collect();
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
        let mid = self.world.air_over_ground(b, s.dir);
        self.burn_builds(mid, s.dir, 0.0, s.radius);
        // (what is parked there drops with it; its own size and the pit's depth more than the pit)
        self.world.rigid.wake_round(self.world.block_centre(mid), s.radius + 32.0);
        for c in &mut self.clients {
            c.link.send(ToClient::Scars(vec![(b as u16, s)]));
            if v.kind == Kind::Lava && self.world.frame_at(c.phys.pos) == b && v.far((c.phys.pos - body.centre).normalize_or_zero(), body.radius) < TOLD_M {
                c.link.send(ToClient::Chat("The emptied vent falls in".into()));
            }
        }
    }
}

/// What a player `far` m from vent `v` is told as it stirs, `secs` s ahead.
fn warning(v: &Vent, far: f64, secs: f64) -> String {
    let (in_it, off) = match v.kind {
        Kind::Lava => (format!("The ground shakes: this vent erupts in {secs:.0} s"), format!("The ground shakes: a vent {far:.0} m from here erupts in {secs:.0} s")),
        Kind::Sinks => (format!("The ground groans: the crust here sinks away in {secs:.0} s"), format!("The ground groans: {far:.0} m from here the crust sinks away in {secs:.0} s")),
        Kind::Slips(_) => (format!("The ground groans: this fault slips in {secs:.0} s"), format!("The ground groans: a fault {far:.0} m from here slips in {secs:.0} s")),
        Kind::Cracks(_) => (format!("The ice groans: it cracks open here in {secs:.0} s"), format!("The ice groans: {far:.0} m from here it cracks open in {secs:.0} s")),
    };
    if far < v.reach { format!("{in_it}. Leave {} marked area", if v.kind == Kind::Lava { "its" } else { "the" }) } else { format!("{off}. You are safe outside its marked area") }
}
