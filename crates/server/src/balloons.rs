//! Server: the hydrogen balloon ([draft]; `engine::balloon` flies it). The place button on a packed `balloon` with a hydrogen tank in hand
//! fills it: the block becomes a rigid body of its envelope and basket (`shape`), drawn and sent as any body is, which this file moves
//! (the solver leaves it alone, as it does ejecta in flight). Its rider stands on the basket as on a seat (`rides`, as a cart's), back
//! vents, forward lets ballast go, and its instrument box tells the rider the height, the air's pressure and temperature every few seconds.
//! Down on the ground with nobody aboard it packs back into its block where the basket stands.
//! shortcut: not saved; a body in flight at a save stays a body of cloth where it lands. The envelope passes through hills (only the
//! basket meets the ground).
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
/// Seconds between the instrument box's lines.
const REPORT_S: f64 = 5.0;
/// With nobody aboard its rip line is pulled: it vents this many times faster.
const RIP: f64 = 5.0;
/// The item it is filled from, and the one that leaves.
const TANK: &str = "hydrogen tank";
const EMPTY: &str = "empty tank";

/// A balloon flying: its body, rider, gas and ballast, whether it stands on the ground, and when its box last spoke.
#[derive(Clone, Debug)]
pub(super) struct Balloon {
    pub(super) body: u32,
    pub(super) rider: Option<u32>,
    pub(super) flight: Flight,
    pub(super) landed: bool,
    said: f64,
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
            c.link.send(ToClient::Chat("the balloon needs a hydrogen tank in hand to fill it".into()));
            return;
        }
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
        self.world.set_block(at, engine::blocks::AIR);
        changed.push((at, engine::blocks::AIR));
        // the basket's floor on the block's floor, the body upright on the ground there
        let (rot, _) = engine::rigid::cell_turn(&self.world, at);
        let floor = self.world.block_centre(at) - phys::up(&self.world, self.world.block_centre(at)) * 0.5;
        let id = self.world.rigid.spawn(DIMS, shape(), DVec3::ZERO, rot, false);
        let body = self.world.rigid.get_mut(id).expect("just spawned");
        body.pos = floor - (body.to_world(FLOOR) - body.pos);
        let rider = self.clients[i].player.id;
        self.balloons.push(Balloon { body: id, rider: Some(rider), flight: Flight::filled(kg), landed: true, said: f64::MIN });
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

    /// Whether player `id` rides a balloon.
    pub(super) fn in_balloon(&self, id: u32) -> bool {
        self.balloons.iter().any(|b| b.rider == Some(id))
    }

    /// Every balloon a tick on, before the rigid bodies step (which leave them alone: `aloft`): lift, weight, drag in the air and its
    /// wind, the rider's vent and ballast; the basket stops on the ground. One down with nobody aboard packs into its block.
    pub(super) fn balloons(&mut self, changed: &mut Vec<(Block, u16)>) {
        let dt = 1.0 / TICK_HZ;
        let mut k = 0;
        while k < self.balloons.len() {
            let b = self.balloons[k].clone();
            let Some(body) = self.world.rigid.get(b.body).cloned() else {
                self.balloons.swap_remove(k);
                continue;
            };
            let rider = b.rider.and_then(|r| self.clients.iter().find(|c| c.player.id == r && c.seat.is_some() && c.rides && c.vitals.dead.is_none()));
            let (vent, drop) = rider.map_or((true, false), |c| (c.last.mv[0] < 0.0, c.last.mv[0] > 0.0));
            let rider_id = rider.map(|c| c.player.id);
            if rider_id.is_none() && b.landed {
                self.pack(k, changed);
                continue;
            }
            let p = body.to_world(FLOOR);
            let air = self.air_at(p);
            let g = self.world.gravity(p);
            let up = phys::up(&self.world, p);
            let mut f = b.flight;
            if rider_id.is_none() {
                f.gas = (f.gas - (RIP - 1.0) * engine::balloon::VENT * dt).max(0.0);
            }
            let mut v = f.step(&air, g, rider_id.is_some(), vent, drop, dt);
            // the basket meets the ground: it stops going down, and stands
            let under = |q: DVec3| BLOCKS.solid(self.world.block(self.world.block_at(q - up * 0.05)));
            let landed = under(p + v * dt) && v.dot(up) <= 0.0;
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
                if self.world.time - b.said >= REPORT_S {
                    self.balloons[k].said = self.world.time;
                    let b0 = &self.world.bodies[self.world.block_at(p).body as usize];
                    let line = report(&air, (p - b0.centre).length() - b0.sea.map_or(b0.radius, |s| b0.layer_r(s)), v.dot(up), &f);
                    if let Some(c) = self.clients.iter().find(|c| Some(c.player.id) == rider_id) {
                        c.link.send(ToClient::Chat(line));
                    }
                }
            }
            k += 1;
        }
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

    /// The air at `p`: the body's mix at its datum thinned to the height over it (`balloon::air`), the weather's temperature there and its
    /// wind (Terra's grid); elsewhere 15 C at the datum, 6.5 K a km cooler, and still.
    pub(super) fn air_at(&self, p: DVec3) -> engine::balloon::Air {
        let bi = self.world.block_at(p).body as usize;
        let b = &self.world.bodies[bi];
        let sea = b.sea.map_or(b.radius, |s| b.layer_r(s));
        let d = (p - b.centre).normalize_or_zero();
        let over = (p - b.centre).length() - sea;
        let gases = self.world.gases.get(bi).copied().flatten().unwrap_or(engine::bodies::Gases { pa: 0.0, molar: 0.029, cp: 1000.0, mix: [0.0; 4] });
        let (t0, t, wind) = match self.weather.as_ref().filter(|_| bi == 0) {
            Some(w) => {
                let (h0, h) = (w.here(d, 0.0), w.here(d, over));
                let east = DVec3::Z.cross(d).try_normalize().unwrap_or(DVec3::X);
                (h0.temp as f64, h.temp as f64, east * h.wind[0] as f64 + d.cross(east) * h.wind[1] as f64)
            }
            None => (15.0, 15.0 - 0.0065 * over.max(0.0), DVec3::ZERO),
        };
        engine::balloon::air(&gases, over, t0, t, self.world.gravity(b.centre + d * sea).length(), wind)
    }
}

/// The instrument box's line: height, pressure, temperature, the climb, and what it has left.
fn report(air: &engine::balloon::Air, height: f64, climb: f64, f: &Flight) -> String {
    format!(
        "Balloon: {:.0} m up, {:.1} kPa, {:.1} C, air {:.3} kg/m3; {} {:.1} m/s; hydrogen {:.1} kg, ballast {:.0} kg",
        height,
        air.pa / 1000.0,
        air.t,
        air.rho,
        if climb >= 0.0 { "climbing" } else { "sinking" },
        climb.abs(),
        f.gas,
        f.ballast
    )
}
