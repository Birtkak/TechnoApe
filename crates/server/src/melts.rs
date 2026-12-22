//! Server: the ground impacts melt (`world::Melt`): laid by a strike, cooled a stage at a time, told to everyone.
use super::*;
use engine::world::{Melt, COLD, CRUSTED, SAFE_M};
use glam::IVec3;

/// The radius of the ground that cools at once for one waking on a molten planet (`Server::wake_point`), m: past the felt
/// heat's rays, so the glow beyond it does not cook the ape.
const SPARED_M: f64 = engine::world::RAY_REACH + 16.0;
/// The floor of the shelter one wakes in there, layers under its ground.
const SHELTER: i32 = SAFE_M + 5;
/// Ticks one stands on one block of a lava sea's fresh crust before it is felt to give, and before it breaks.
const CREAKS: u32 = TICK_HZ as u32;
const BREAKS: u32 = 5 * TICK_HZ as u32 / 2;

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

    /// Surface of the body struck at `hit` (unit direction `up`) melts from the crater's `reach` on (`run_melts`).
    pub(super) fn melt_world(&mut self, hit: Block, up: DVec3, reach: f64) {
        let body = hit.body as usize;
        self.lay_melt_sheet(body, Melt::whole(up, self.world.bodies[body].radius, reach, self.world.time));
        self.pouring.retain(|p| p.0.body != hit.body);
        self.say(format!("{}'s surface is melting: the fire is round it in {:.0} s. Only what lies {SAFE_M} blocks deep or more will last", self.world.rows[body].name, engine::world::FRONT_S));
    }

    /// Ground from `from` to `to` m round unit direction `up` melts: animals and builds on it burn (`burn_builds`),
    /// stored water boils (booked as steam), except what lies under a roof `SAFE_M` deep.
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

    /// What is built or dug from `from` to `to` m round `up`, from `SAFE_M` under ground up, goes: air over ground,
    /// rock in it; laid over ticks (`form`). shortcut: a save mid-laying (over `FORM_EDITS`) keeps the rest of the
    /// builds; save `forming` if met.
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

    /// Where one with no sleeping place wakes: the spawn, or while the planet blazes from a melt (`world::Melt`) a shelter
    /// `SHELTER` deep under the nearest ground over the lava, dug the first time with a stair up, the ground over it cooled
    /// at once: one who dies on a molten planet plays on at once, out of its heat and foul air.
    pub(super) fn wake_point(&mut self, changed: &mut Vec<(Block, u16)>) -> DVec3 {
        let b = self.world.bodies[0].clone();
        if b.blaze() <= 0.0 {
            // (a lone crater's glowing floor over the spawn cools at once)
            if b.melt_stage(b.spawn).is_some_and(|s| s < COLD) {
                self.spare(b.spawn);
            }
            return self.spawn();
        }
        let side = b.spawn.any_orthonormal_vector();
        let sea = b.lava_top().unwrap_or(0.0);
        // (rings 40 m apart round the spawn, out to 2 km)
        let high = |d: &DVec3| b.layer_of(b.height(*d)) > sea + 4.0;
        let radius = b.radius;
        let up = (0..50)
            .flat_map(|r| (0..(r * 6).max(1)).map(move |k| (r as f64 * 40.0 / radius, k as f64 / (r * 6).max(1) as f64 * std::f64::consts::TAU)))
            .map(|(a, t)| (b.spawn * a.cos() + (side * t.cos() + b.spawn.cross(side) * t.sin()) * a.sin()).normalize())
            .find(high);
        let Some(up) = up else {
            self.spare(b.spawn);
            return self.spawn();
        };
        let g = self.world.air_over_ground(0, up);
        let first = |c: Block| b.first_air(b.col_height(c.face, c.pos.x, c.pos.y));
        let g = Block { pos: g.pos.with_z(first(g)), ..g };
        let at = |x: i32, y: i32, z: i32| Block { pos: g.pos + IVec3::new(x, y, z - SHELTER), ..g };
        if self.world.block(at(0, 0, 0)) != engine::blocks::AIR {
            self.spare(up);
            let mut open: Vec<Block> = (-2..=2).flat_map(|x| (-2..=2).flat_map(move |y| (0..3).map(move |z| (x, y, z)))).map(|(x, y, z)| at(x, y, z)).collect();
            // the stair out, three high, up to the open air
            for k in 1..60 {
                let foot = at(2 + k, 0, k);
                open.extend((0..3).map(|z| Block { pos: foot.pos + IVec3::Z * z, ..foot }));
                if foot.pos.z >= first(foot) {
                    break;
                }
            }
            for c in open {
                let was = self.world.block(c);
                if was != engine::blocks::AIR {
                    self.world.set_block(c, engine::blocks::AIR);
                    changed.push((c, engine::blocks::AIR));
                }
            }
        }
        b.centre + (self.world.block_centre(at(0, 0, 0)) - b.centre).normalize() * (b.layer_r(at(0, 0, 0).pos.z as f64) + 0.01)
    }

    /// Cools the ground `SPARED_M` round unit direction `up` of the home at once.
    fn spare(&mut self, up: DVec3) {
        // (a melt is known by its direction and hour: a millisecond on, never a strike's there that second)
        self.lay_melt_sheet(0, Melt { stage: COLD, ..Melt::sheet(up, SPARED_M, self.world.time + 1e-3) });
    }

    /// The fresh crust of a lava sea under each player: it creaks, then breaks, under one who stays on one block of it.
    pub(super) fn thin_crust(&mut self, changed: &mut Vec<(Block, u16)>) {
        for i in 0..self.clients.len() {
            let c = &self.clients[i];
            let under = self.world.block_at(c.phys.pos - phys::up(&self.world, c.phys.pos) * 0.3);
            let b = &self.world.bodies[under.body as usize];
            let thin = |c: Block| b.lava_sea(c.face, c.pos.x, c.pos.y).is_some_and(|s| s.1 == CRUSTED && s.0.floor() as i32 == c.pos.z) && !b.melt_sea_col(c.face, c.pos.x, c.pos.y).is_empty() && self.world.edit(c).is_none();
            // (the blaze first: no other world asks more)
            if b.blaze() <= 0.0 || c.creative || c.spectator || c.vitals.dead.is_some() || !c.phys.on_ground || !thin(under) {
                self.clients[i].crust = None;
                continue;
            }
            let held = c.crust.filter(|k| k.0 == under).map_or(0, |k| k.1) + 1;
            let broken: Vec<Block> = if held < BREAKS { Vec::new() } else {
                (-1..=1).flat_map(|x| (-1..=1).map(move |y| Block { pos: under.pos + IVec3::new(x, y, 0), ..under })).filter(|c| thin(*c)).collect()
            };
            let c = &mut self.clients[i];
            c.crust = (held < BREAKS).then_some((under, held));
            if held == CREAKS {
                c.link.send(ToClient::Chat("The crust cracks under you".into()));
            }
            for at in broken {
                let was = self.world.block(at);
                self.world.set_block(at, engine::blocks::AIR);
                changed.push((at, engine::blocks::AIR));
                self.events.push(Event::Edit { at, was, now: engine::blocks::AIR, by: None });
            }
        }
    }
}
