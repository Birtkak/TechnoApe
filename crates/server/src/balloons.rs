//! Server: the hydrogen balloon ([draft]; `engine::balloon` flies it). The place button on a packed `balloon` with a hydrogen tank in hand
//! fills it: the block becomes a rigid body of its envelope and basket (`shape`), drawn and sent as any body is, which this file moves
//! (the solver leaves it alone, as it does ejecta in flight). Its rider stands on the basket as on a seat (`rides`, as a cart's), back
//! vents, forward lets ballast go; the rider is told how as they board, and when half the ballast and all of it is gone.
//! Down on the ground with nobody aboard it packs back into its block where the basket stands. Every cell of it, basket and
//! envelope, meets the land. Saved with the world (`Save::balloons`): loaded with a rider aboard, it hangs where it was until
//! someone stands at its basket (its rider, back where the save put them), who is put back aboard; loaded empty, it comes down.
use engine::notice::{Notice, Tone};
use super::*;
use engine::balloon::Flight;
use engine::recipes::mass;
use glam::DQuat;

/// The body's box, cells: the basket in the middle of its floor, the envelope a shell of radius `SHELL` over it.
const DIMS: glam::IVec3 = glam::IVec3::new(9, 9, 12);
const SHELL: f64 = 4.0;
/// The basket's floor and top, in the body's cells.
const FLOOR: DVec3 = DVec3::new(4.5, 4.5, 0.0);
const DECK: DVec3 = DVec3::new(4.5, 4.5, 1.0);
/// What its rider is told, each once: how it flies, then what ballast is left (`news`).
const NEWS: [(Tone, &str, &str); 3] = [
    (Tone::Info, "The balloon climbs by itself", "Forward drops ballast, back sinks. Jump gets out: you fall"),
    (Tone::Info, "Half the ballast is left", "Keep it for when the balloon sinks"),
    (Tone::Care, "The ballast is gone", "Once the balloon sinks, find a place to land"),
];
/// With nobody aboard its rip line is pulled: it vents this many times faster.
const RIP: f64 = 5.0;
/// The item it is filled from, and the one that leaves.
const TANK: &str = "hydrogen tank";
const EMPTY: &str = "empty tank";

/// A balloon flying: its body, rider, gas and ballast, whether it stands on the ground, and which of `NEWS` its rider heard last.
#[derive(Clone, Debug)]
pub(super) struct Balloon {
    pub(super) body: u32,
    pub(super) rider: Option<u32>,
    pub(super) flight: Flight,
    pub(super) landed: bool,
    said: Option<usize>,
    /// Loaded from a save with a rider aboard: it hangs where it is, neither moving, venting nor packing, until someone stands at
    /// its basket. (shortcut: any player boards it, not only its rider; name the rider in the save if that matters)
    waits: bool,
}

impl Balloon {
    /// A balloon loaded from a save (its body's id, its flight, and whether it was ridden).
    pub(super) fn saved(body: u32, flight: Flight, ridden: bool) -> Balloon {
        Balloon { body, rider: None, flight, landed: false, said: None, waits: ridden }
    }
}

/// The cells of a flying balloon (x fastest): its basket and its envelope's shell.
pub(super) fn shape() -> Vec<u16> {
    let (cloth, basket) = (BLOCKS.id("balloon envelope"), BLOCKS.id("balloon basket"));
    let mid = DVec3::new(4.5, 4.5, 7.5);
    let mut cells = vec![engine::blocks::AIR; (DIMS.x * DIMS.y * DIMS.z) as usize];
    for z in 0..DIMS.z {
        for y in 0..DIMS.y {
            for x in 0..DIMS.x {
                let k = (x + DIMS.x * (y + DIMS.y * z)) as usize;
                let r = (DVec3::new(x as f64, y as f64, z as f64) + 0.5).distance(mid);
                if (x, y, z) == (4, 4, 0) {
                    cells[k] = basket;
                } else if r <= SHELL + 0.5 && r > SHELL - 0.5 && z >= 4 {
                    cells[k] = cloth;
                }
            }
        }
    }
    cells
}

impl Server {
    /// Client i uses the packed balloon at `at`: with a hydrogen tank in hand (any in creative) it is filled, the tank given back empty, and
    /// the ape boards it; else it is told what it needs.
    pub(super) fn use_balloon(&mut self, i: usize, at: Block, changed: &mut Vec<(Block, u16)>) {
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || c.seat.is_some() || c.spectator || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH {
            return;
        }
        let k = c.hand as usize;
        let tank = ITEMS.named(TANK).expect("the hydrogen tank is an item");
        let held = c.slots.get(k).copied().flatten().filter(|s| s.item == tank);
        if held.is_none() && !c.creative {
            c.tell(Notice::new(Tone::Care, "balloon", "The balloon is empty", "Use it with a hydrogen tank in hand"));
            return;
        }
        // room for it first: the body where it would stand, refused if a cell of it is in the land
        self.world.set_block(at, engine::blocks::AIR);
        let (rot, _) = engine::rigid::cell_turn(&self.world, at);
        let floor = self.world.block_centre(at) - phys::up(&self.world, self.world.block_centre(at)) * 0.5;
        let id = self.world.rigid.spawn(DIMS, shape(), DVec3::ZERO, rot, false);
        let body = self.world.rigid.get_mut(id).expect("just spawned");
        body.pos = floor - (body.to_world(FLOOR) - body.pos);
        let body = body.clone();
        if self.meets(&body, phys::up(&self.world, floor), DVec3::ZERO) {
            self.world.rigid.remove(id);
            self.world.set_block(at, BLOCKS.id("balloon"));
            self.clients[i].tell(Notice::new(Tone::Care, "balloon", "No room to fill the balloon", "Clear 9 by 9 blocks, 12 high"));
            return;
        }
        let c = &self.clients[i];
        if held.is_some() && !c.creative {
            let empty = ITEMS.named(EMPTY).expect("the empty tank is an item");
            let c = &mut self.clients[i];
            c.slots[k] = Some(Stack::new(empty, 1));
            c.inv_dirty = true;
            *self.item_made.entry(tank).or_default() -= 1;
            *self.item_made.entry(empty).or_default() += 1;
            *self.matter_out.entry("balloons").or_default() += mass(tank) - mass(empty);
        }
        let kg = mass(tank) - mass(ITEMS.named(EMPTY).expect("the empty tank is an item"));
        changed.push((at, engine::blocks::AIR));
        let rider = self.clients[i].player.id;
        self.balloons.push(Balloon { body: id, rider: Some(rider), flight: Flight::filled(kg), landed: true, said: None, waits: false });
        self.board(self.balloons.len() - 1);
    }

    /// Balloon k's rider stood on its basket where the body is now.
    fn board(&mut self, k: usize) {
        let b = &self.balloons[k];
        let (Some(r), Some(body)) = (b.rider, self.world.rigid.get(b.body)) else { return };
        let deck = body.to_world(DECK);
        if let Some(c) = self.clients.iter_mut().find(|c| c.player.id == r) {
            // (got out, it stands where it is: aloft, it falls)
            c.seat = Some((deck, deck));
            c.rides = true;
            (c.phys.pos, c.phys.vel) = (deck, DVec3::ZERO);
            c.player.pos = deck.to_array();
        }
    }

    /// Every balloon a tick on, before the rigid bodies step (which leave them alone: `aloft`): lift, weight, drag in the air and its
    /// wind, the rider's vent and ballast; the basket stops on the ground. One down with nobody aboard packs into its block.
    pub(super) fn balloons(&mut self, changed: &mut Vec<(Block, u16)>) {
        let dt = 1.0 / TICK_HZ;
        let mut k = 0;
        while k < self.balloons.len() {
            let Some(body) = self.world.rigid.get(self.balloons[k].body).cloned() else {
                self.balloons.swap_remove(k);
                continue;
            };
            // loaded with its rider aboard: held still until whoever stands at its basket, not seated, boards it
            if self.balloons[k].waits {
                let deck = body.to_world(DECK);
                let Some(id) = self.clients.iter().find(|c| c.seat.is_none() && !c.spectator && c.avatar.is_none() && c.vitals.dead.is_none() && c.phys.pos.distance(deck) < 1.5).map(|c| c.player.id) else {
                    k += 1;
                    continue;
                };
                (self.balloons[k].rider, self.balloons[k].waits) = (Some(id), false);
                self.board(k);
            }
            let b = self.balloons[k].clone();
            let rider = b.rider.and_then(|r| self.clients.iter().find(|c| c.player.id == r && c.seat.is_some() && c.rides && c.vitals.dead.is_none()));
            let (vent, drop) = rider.map_or((true, false), |c| (c.last.mv[0] < 0.0, c.last.mv[0] > 0.0));
            let rider_id = rider.map(|c| c.player.id);
            if rider_id.is_none() && b.landed {
                self.pack(k, changed);
                continue;
            }
            let p = body.to_world(FLOOR);
            // (a body with air whose gases are not in yet, a loaded world's first tick: held as it is)
            let Some(air) = self.air_at(p) else {
                k += 1;
                continue;
            };
            let g = self.world.gravity(p);
            let up = phys::up(&self.world, p);
            let mut f = b.flight;
            if rider_id.is_none() {
                f.gas = (f.gas - (RIP - 1.0) * engine::balloon::VENT * dt).max(0.0);
            }
            let mut v = f.step(&air, g, rider_id.is_some(), vent, drop, dt);
            // every cell meets the land: a move that would put one in the ground goes on only up and down, or only
            // across, or not at all; resting on it going down it stands
            let into = |shift: DVec3| self.meets(&body, up, shift);
            if into(v * dt) {
                let rise = up * v.dot(up);
                v = if !into(rise * dt) {
                    rise
                } else if !into((v - rise) * dt) {
                    v - rise
                } else {
                    DVec3::ZERO
                };
            }
            let landed = v.dot(up) <= 0.0 && into(-up * 0.05);
            if landed {
                v = DVec3::ZERO;
            }
            f.v = v;
            let body = self.world.rigid.get_mut(b.body).expect("found above");
            body.pos += v * dt;
            // upright under the pull wherever it drifts
            body.rot = (DQuat::from_rotation_arc(body.rot * DVec3::Z, up) * body.rot).normalize();
            (body.v, body.w, body.asleep, body.idle) = (v, DVec3::ZERO, false, 0.0);
            let bk = &mut self.balloons[k];
            (bk.flight, bk.landed, bk.rider) = (f, landed, rider_id);
            if rider_id.is_some() {
                self.board(k);
                // (how it flies first, also to who comes back to one with less left)
                let now = b.said.map_or(0, |_| news(&f));
                if b.said != Some(now) {
                    self.balloons[k].said = Some(now);
                    let (tone, title, todo) = NEWS[now];
                    if let Some(c) = self.clients.iter().find(|c| Some(c.player.id) == rider_id) {
                        c.tell(Notice::new(tone, if now == 0 { "balloon" } else { "ballast" }, title, todo));
                    }
                }
            }
            k += 1;
        }
    }

    /// The balloons as saved and hashed: body, flight, and whether one rides it (or is awaited).
    pub(super) fn balloons_file(&self) -> Vec<(u32, Flight, bool)> {
        self.balloons.iter().map(|b| (b.body, b.flight, b.rider.is_some() || b.waits)).collect()
    }

    /// Whether balloon body `body` moved by `shift` has a cell in a solid block (each cell asked at its top and bottom).
    fn meets(&self, body: &engine::rigid::Rigid, up: DVec3, shift: DVec3) -> bool {
        let d = body.dims;
        body.cells.iter().enumerate().filter(|c| *c.1 != engine::blocks::AIR).any(|(k, _)| {
            let k = k as i32;
            let mid = body.to_world(DVec3::new((k % d.x) as f64, ((k / d.x) % d.y) as f64, (k / (d.x * d.y)) as f64) + 0.5) + shift;
            [-0.45, 0.45].iter().any(|h| BLOCKS.solid(self.world.block(self.world.block_at(mid + up * *h))))
        })
    }

    /// Balloon k packed into its block in the cell its basket stands in (or as its item there, when that is not free); its body gone.
    fn pack(&mut self, k: usize, changed: &mut Vec<(Block, u16)>) {
        let b = self.balloons.swap_remove(k);
        let Some(body) = self.world.rigid.get(b.body) else { return };
        let at = self.world.block_at(body.to_world(DECK) - phys::up(&self.world, body.to_world(DECK)) * 0.5);
        self.world.rigid.remove(b.body);
        let m = BLOCKS.id("balloon");
        if self.world.block(at) == engine::blocks::AIR {
            self.world.set_block(at, m);
            changed.push((at, m));
        } else {
            self.lay(at, vec![Stack::new(m, 1)], (0, 0));
        }
    }

    /// The first gravimeter read waiting: its columns filled `GRAV_COLUMNS` a tick (a new spot's some 13,000 take a
    /// second or so), then read and told to who asked, if the instrument is still there.
    pub(super) fn gravimeters(&mut self) {
        const GRAV_COLUMNS: usize = 1000;
        // (a read for one who left, or of an instrument taken up, is dropped)
        while let Some(&(id, at)) = self.grav_wait.front() {
            if self.clients.iter().any(|c| c.player.id == id) && BLOCKS.get(self.world.block(at)).is_some_and(|d| d.name == engine::gravimeter::NAME) {
                break;
            }
            self.grav_wait.pop_front();
        }
        let Some(&(id, at)) = self.grav_wait.front() else { return };
        if !engine::gravimeter::warm(&self.world, &mut self.grav, at, GRAV_COLUMNS) {
            return;
        }
        self.grav_wait.pop_front();
        if BLOCKS.get(self.world.block(at)).is_none_or(|d| d.name != engine::gravimeter::NAME) {
            return;
        }
        let p = self.world.block_centre(at);
        let line = engine::gravimeter::read(&self.world, &mut self.grav, at).line(p - self.world.bodies[at.body as usize].centre, engine::phys::up(&self.world, p));
        if let Some(c) = self.clients.iter().find(|c| c.player.id == id) {
            c.tell(Notice::told(Tone::Info, "gravimeter", &line));
        }
    }

    /// The air at `p`: the body's mix at its datum thinned to the height over it (`balloon::air`), the weather's temperature there and its
    /// wind (on a body with live air); elsewhere 15 C at the datum, 6.5 K a km cooler, and still. It ends `AIR_TOP_M` up (`world::air_left`).
    pub(super) fn air_at(&self, p: DVec3) -> Option<engine::balloon::Air> {
        if let Some(a) = self.world.deep_at(p) {
            return Some(engine::balloon::Air { pa: a.pa, t: a.t, rho: a.rho, wind: a.vel });
        }
        let bi = self.world.block_at(p).body as usize;
        let b = &self.world.bodies[bi];
        let sea = b.sea.map_or(b.radius, |s| b.layer_r(s));
        let d = (p - b.centre).normalize_or_zero();
        let over = (p - b.centre).length() - sea;
        let none = engine::bodies::Gases { pa: 0.0, molar: 0.029, cp: 1000.0, mix: [0.0; 4] };
        let gases = match self.world.gases.get(bi).copied().flatten() {
            Some(g) => g,
            None if b.air => return None,
            None => none,
        };
        let (t0, t, wind) = match self.skies().of(bi) {
            Some(w) => {
                let (h0, h, wind) = (w.here(d, 0.0), w.here(d, over), w.wind_at(d, over));
                let east = DVec3::Z.cross(d).try_normalize().unwrap_or(DVec3::X);
                (h0.temp as f64, h.temp as f64, east * wind[0] as f64 + d.cross(east) * wind[1] as f64)
            }
            // (no weather runs where nobody is: at rest, a hot planet's as hot as its ground)
            None => {
                let hot = self.world.rows.get(bi).is_some_and(|r| r.bake.as_ref().and_then(|b| b.2.as_ref()).is_some_and(|p| p.hot));
                let t0 = if hot { 464.0 } else { 15.0 };
                (t0, t0 - 0.0065 * over.max(0.0), DVec3::ZERO)
            }
        };
        let mut a = engine::balloon::air(&gases, over, t0, t, self.world.gravity(b.centre + d * sea).length(), wind);
        let left = engine::world::air_left(over + sea - b.radius);
        (a.pa, a.rho) = (a.pa * left, a.rho * left);
        Some(a)
    }
}

/// Which of `NEWS` holds for a flight.
fn news(f: &Flight) -> usize {
    if f.ballast <= 0.0 { 2 } else if f.ballast <= 0.5 * engine::balloon::BALLAST { 1 } else { 0 }
}
