//! Server: the ground impacts melt (`world::Melt`): laid by a strike, cooled a stage at a time, told to everyone.
use engine::notice::{Notice, Tone};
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
        // (shortcut: a whole world's melt leaves them, its water boiled off: every stored column's ground asked again each
        // step would hold the tick)
        if !m.is_whole(self.world.bodies[body].radius) {
            self.world.follow_land(body, m.dir, m.reach);
        }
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
        // (what to do about it only to those on it)
        for c in &self.clients {
            let on = self.world.frame_at(c.phys.pos) == body;
            let todo = if on { format!("Get {SAFE_M} blocks under the ground within {:.0} s", engine::world::FRONT_S) } else { String::new() };
            c.tell(Notice::new(if on { Tone::Bad } else { Tone::Info }, "melt", format!("{}'s surface is melting", self.world.rows[body].name), todo));
        }
    }

    /// Ground from `from` to `to` m round unit direction `up` melts: animals and builds on it burn (`burn_builds`),
    /// stored water boils (booked as steam), except what lies under a roof `SAFE_M` deep.
    pub(super) fn burn_ring(&mut self, body: usize, up: DVec3, from: f64, to: f64) {
        let b = self.world.bodies[body].clone();
        let far = |d: DVec3| d.dot(up).clamp(-1.0, 1.0).acos() * b.radius;
        let units = self.world.water.drain(engine::fluids::WATER, |c| c.body() as usize == body && (from..to).contains(&far(b.dir(c.face() as usize, c.i() as f64 + 0.5, c.j() as f64 + 0.5))), |c, z| z >= b.first_air(b.col_height(c.face(), c.i(), c.j())) - SAFE_M);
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
        let rock = b.molten()[2];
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
                let r = self.world.bodies[b].radius;
                if m.is_whole(r) && m.done(r) {
                    // its lava goes as the sea comes back: what of it was stirred, and so stored, too
                    let (at, lava) = (self.world.bodies[b].clone(), engine::fluids::FLUIDS.now().kind("lava").expect("data/fluids.toml has lava"));
                    self.world.water.drain(lava, |c| c.body() as usize == b && at.water_at(c.face(), c.i(), c.j()).is_some(), |_, _| false);
                }
                if m.reach > was.reach {
                    self.burn_ring(b, m.dir, was.reach, m.reach);
                }
            }
        }
    }

    /// Where one with no sleeping place wakes: the spawn, or until a melted planet (`world::Melt`) has its seas back a
    /// shelter `SHELTER` deep under the nearest high ground, dug the first time with a stair up, the ground over it cooled
    /// at once: one who dies on a molten planet plays on at once, out of its heat, its foul air and its lava.
    pub(super) fn wake_point(&mut self, changed: &mut Vec<(Block, u16)>) -> DVec3 {
        let b = self.world.bodies[0].clone();
        let Some(m) = b.melts().into_iter().find(|m| m.is_whole(b.radius) && !m.done(b.radius)) else {
            // (a lone crater's glowing floor over the spawn cools at once)
            if b.melt_stage(b.spawn).is_some_and(|s| s < COLD) {
                self.spare(b.spawn);
            }
            return self.spawn();
        };
        // (searched once a melt: some thousand heights where the high ground is far)
        let site = match self.shelter {
            Some((born, site)) if born == m.born => site,
            _ => self.shelter_site(),
        };
        self.shelter = Some((m.born, site));
        // shortcut: a planet with no high ground within some 6 km of the spawn has no shelter: only its ground is cooled
        let Some((room, (dx, dy), len)) = site else {
            self.spare(b.spawn);
            return self.spawn();
        };
        let at = |x: i32, y: i32, z: i32| Block { pos: room.pos + IVec3::new(x, y, z), ..room };
        self.spare((self.world.block_centre(room) - b.centre).normalize());
        // the room and its stair, three high; again at each waking (the front of a melt fills what it runs over with
        // basalt, `burn_builds`), but for what players built there
        let basalt = BLOCKS.id("basalt");
        let cells = (-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y, 0))).chain((1..=len).map(|k| ((2 + k) * dx, (2 + k) * dy, k)));
        for c in cells.flat_map(|(x, y, z)| (0..3).map(move |h| (x, y, z + h))).map(|(x, y, z)| at(x, y, z)) {
            let was = self.world.block(c);
            if was != engine::blocks::AIR && self.world.edit(c).is_none_or(|m| m == basalt) {
                self.world.set_block(c, engine::blocks::AIR);
                changed.push((c, engine::blocks::AIR));
            }
        }
        // (where the room's middle is built on, beside it)
        let free = |c: &Block| (0..2).all(|z| !BLOCKS.solid(self.world.block(Block { pos: c.pos + IVec3::Z * z, ..*c }))) && BLOCKS.solid(self.world.block(Block { pos: c.pos - IVec3::Z, ..*c }));
        let c = std::iter::once((0, 0)).chain((-2..=2).flat_map(|x| (-2..=2).map(move |y| (x, y)))).map(|(x, y)| at(x, y, 0)).find(free).unwrap_or(room);
        b.centre + (self.world.block_centre(c) - b.centre).normalize() * (b.layer_r(c.pos.z as f64) + 0.01)
    }

    /// The nearest place to the spawn for `wake_point`'s shelter: its room's middle, the way its stair runs and how many
    /// steps to the open. All of it on one face, under ground over the lava, clear of caves.
    fn shelter_site(&self) -> Option<(Block, (i32, i32), i32)> {
        let b = &self.world.bodies[0];
        let sea = b.lava_top().map_or(i32::MIN, |s| s.ceil() as i32);
        let side = b.spawn.any_orthonormal_vector();
        // (rings round the spawn 40 m apart, wider further out)
        let rings = std::iter::successors(Some(0.0f64), |r| Some(r + (r * 0.08).max(40.0))).take_while(|r| *r < (b.radius * 3.0).min(6000.0));
        let ground = |face: u8, i: i32, j: i32| ((0..b.n).contains(&i) && (0..b.n).contains(&j)).then(|| b.first_air(b.col_height(face, i, j))).filter(|g| *g > sea + 1);
        rings
            .flat_map(|r| {
                let n = (r / 7.0).clamp(1.0, 48.0) as usize;
                (0..n).map(move |k| (r / b.radius, k as f64 / n as f64 * std::f64::consts::TAU))
            })
            .map(|(a, t)| (b.spawn * a.cos() + (side * t.cos() + b.spawn.cross(side) * t.sin()) * a.sin()).normalize())
            .find_map(|d| {
                let (f, i, j) = b.locate(d);
                let (f, i, j) = (f as u8, i as i32, j as i32);
                let z = ground(f, i, j)? - SHELTER;
                // three cells from z up and the floor under them, in rock
                let sound = |x: i32, y: i32, z: i32| !b.col_caves(f, x, y).iter().any(|&(lo, hi)| lo < z + 3 && hi > z - 1);
                if z < 2 || !(-3..=3).all(|x| (-3..=3).all(|y| ground(f, i + x, j + y).is_some_and(|g| g >= z + SAFE_M) && sound(i + x, j + y, z))) {
                    return None;
                }
                [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().find_map(|(dx, dy)| {
                    for k in 1..=40 {
                        let (x, y) = (i + (2 + k) * dx, j + (2 + k) * dy);
                        // (and the columns beside it, lest lava stand at the cut)
                        let g = ground(f, x, y)?;
                        ground(f, x + dy, y + dx)?;
                        ground(f, x - dy, y - dx)?;
                        if !sound(x, y, z + k) {
                            return None;
                        }
                        if z + k >= g {
                            return Some((Block { body: 0, face: f, pos: IVec3::new(i, j, z) }, (dx, dy), k));
                        }
                    }
                    None
                })
            })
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
                (-1..=1).flat_map(|x| (-1..=1).map(move |y| Block { pos: under.pos + IVec3::new(x, y, 0), ..under })).filter(|c| (0..b.n).contains(&c.pos.x) && (0..b.n).contains(&c.pos.y) && thin(*c)).collect()
            };
            let c = &mut self.clients[i];
            c.crust = (held < BREAKS).then_some((under, held));
            if held == CREAKS {
                c.tell(Notice::new(Tone::Bad, "crust", "The crust cracks under you", "Get off it"));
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
