//! Server: the ground impacts melt (`world::Melt`): laid by a strike, cooled a stage at a time, told to everyone.
use super::*;
use engine::world::Melt;

/// Builds and diggings this far under the ground or deeper live through its melting, m (the melt is 4 m deep).
const SAFE_M: i32 = 8;

impl Server {
    /// Every body's melted ground, by body: for the save and a joining client.
    pub(super) fn melts(&self) -> Vec<(u16, Melt)> {
        (0..self.world.bodies.len()).flat_map(|i| self.world.bodies[i].melts().into_iter().map(move |m| (i as u16, m))).collect()
    }

    pub(super) fn lay_melt_sheet(&mut self, body: usize, m: Melt) {
        self.world.set_melt(body, m);
        for c in &mut self.clients {
            c.link.send(ToClient::Melts(vec![(body as u16, m)]));
        }
    }

    /// Whether strike `s` is past the energy that would break body `body` (Leinhardt and Stewart's catastrophic
    /// threshold, `impact::disruption`): its whole surface melts. Gravity holds it together: the body stays one.
    pub(super) fn melts_world(&self, body: usize, s: &engine::impact::Strike) -> bool {
        let b = &self.world.bodies[body];
        !b.gas && engine::impact::disruption(self.world.mass(body), b.radius, engine::impact::impactor_kg(s), s.speed, self.world.big_g()).breaks()
    }

    /// The whole surface of the body struck at `hit`, unit direction `up`, begins to melt from the crater's `reach` on
    /// (`run_melts` runs its front round).
    pub(super) fn melt_world(&mut self, hit: Block, up: DVec3, reach: f64) {
        let body = hit.body as usize;
        self.lay_melt_sheet(body, Melt::whole(up, self.world.bodies[body].radius, reach, self.world.time));
        self.pouring.retain(|p| p.0.body != hit.body);
        self.say(format!("{}'s surface is melting: the fire is round it in {:.0} s. Only what lies {SAFE_M} blocks deep or more will last", self.world.rows[body].name, engine::world::FRONT_S));
    }

    /// The ground from `from` to `to` m round unit direction `up` melts: every animal and build on it gone
    /// (`burn_builds`), the stored water boiled (booked as steam), but
    /// for what lies under a roof `SAFE_M` deep.
    fn burn_ring(&mut self, body: usize, up: DVec3, from: f64, to: f64) {
        let b = self.world.bodies[body].clone();
        let far = |d: DVec3| d.dot(up).clamp(-1.0, 1.0).acos() * b.radius;
        let units = self.world.water.boil_off(|c| c.body() as usize == body && (from..to).contains(&far(b.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5))), |c, z| z >= b.first_air(b.col_height(c.face(), c.i(), c.j())) - SAFE_M);
        self.book_steam(units);
        if body == 0 {
            self.herds.remove_where(|a| far((a.p.pos - b.centre).normalize()) < to);
        }
        self.burn_builds(self.world.air_over_ground(body, up), up, from, to);
    }

    /// What was built or dug from `from` to `to` m round unit direction `up`, from `SAFE_M` under the ground up, goes: air over
    /// the ground, rock in it. Laid over ticks as a crater's edits are (`form`), so machines, chests and rails end as they
    /// do in a crater. shortcut: a save made while over `FORM_EDITS` of them are still being laid (some ticks) keeps the
    /// rest of the builds, as a crater's; save `forming` if that is ever met.
    pub(super) fn burn_builds(&mut self, hit: Block, up: DVec3, from: f64, to: f64) {
        let b = self.world.bodies[hit.body as usize].clone();
        let rock = BLOCKS.id("basalt");
        let mut edits = Vec::new();
        for (k, cells) in self.world.edits.iter().filter(|(k, _)| k.body == hit.body) {
            // a chunk off the ring is passed over whole (a chunk's diagonal and the grid's stretch: 2 chunks either side)
            let half = engine::world::CS as f64 / 2.0;
            let d = b.dir(k.face as usize, k.pos.x as f64 * 2.0 * half + half, k.pos.y as f64 * 2.0 * half + half);
            let (far, rad) = (d.dot(up).clamp(-1.0, 1.0).acos() * b.radius, 4.0 * half);
            if far > to + rad || far < from - rad {
                continue;
            }
            // many cells: their heights made at once, as the tile `column_height` reads
            if cells.len() > 64 {
                b.tile(k.face, 0, k.pos.x, k.pos.y);
            }
            for (pos, &was) in cells {
                let cell = Block { body: k.body, face: k.face, pos: *pos };
                let d = (self.world.block_centre(cell) - b.centre).normalize();
                if !(from..to).contains(&(d.dot(up).clamp(-1.0, 1.0).acos() * b.radius)) {
                    continue;
                }
                let top = b.first_air(self.world.column_height(cell));
                let now = if pos.z >= top { engine::blocks::AIR } else { rock };
                if pos.z >= top - SAFE_M && was != now {
                    edits.push((cell, now));
                }
            }
        }
        if edits.is_empty() {
            return;
        }
        // (the top first, the same on every run: the edits are a hash map's)
        edits.sort_unstable_by_key(|(b, _)| (-b.pos.z, b.face, b.pos.x, b.pos.y));
        let c = engine::impact::Crater { edits, ..Default::default() };
        self.forming.push(commands::Forming { hit, s: engine::impact::DEFAULT, c, next: 0, thrown: true, t0: Instant::now(), block: None, scar: true });
    }

    /// Each melt brought to now (`Melt::at`): its front run on over what lies before it, its surface cooled a stage.
    pub(super) fn run_melts(&mut self) {
        for (b, was) in self.melts() {
            let b = b as usize;
            // (a body not loaded yet has a stand-in's heights: builds would go by the wrong ground. It catches up)
            if !self.world.loaded(b) {
                continue;
            }
            let m = was.at(self.world.time, self.world.bodies[b].radius);
            if m != was {
                self.lay_melt_sheet(b, m);
                if m.reach > was.reach {
                    self.burn_ring(b, m.dir, was.reach, m.reach);
                }
            }
        }
    }
}
