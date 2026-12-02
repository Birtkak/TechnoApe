//! Server: the dev laser and the dev heat gun (ADR draft-dev-tools). An operator's tools, with no recipe: `/give` or
//! creative's items tab hands them out. While the use button is held the client sends the beam (`ToServer::Beam`):
//! its direction and its power, 1 to 10,000 by the wheel. Every tick the server fires it from the eye along that
//! direction. The laser takes solid blocks at the first one the beam meets, `power` blocks a second, nearest first
//! within a ball that grows with the power, so a high power tunnels. The heat gun puts `power` times `HEAT_W` into
//! what it meets, by the game's own heat rules: the water there boiled (warmed to its boil and vaporised, booked in
//! the water's `vapour` and let into the near gas as steam, as a crater's `impact::boil`), rock warmed until it melts
//! into lava (`impact::melt`'s heat for a cubic metre, poured as a scar's melt is), what burns set alight, and with
//! nothing in reach, the near gas's air before it warmed (`Gas::heat`). The edits of every beam together are at most
//! `BEAM_EDITS` a tick; no drops.
use super::*;
use engine::net::DEV_POWER;

/// A dev tool's beam held (`Client::beam`): the look's unit direction, its power, and what it has owed since the last
/// whole block (the laser's blocks, the heat gun's joules for water).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Beam {
    pub dir: DVec3,
    pub power: f32,
    pub due: f64,
}

/// Which dev tool an item is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Dev {
    Laser,
    Heat,
}

/// The item names (data/items.toml).
pub(super) const LASER: &str = "dev laser";
pub(super) const HEAT_GUN: &str = "dev heat gun";

/// Blocks the laser takes a second per unit of power: one a second at the least, 10,000 at the most (a chunk of
/// 32,768 in some 3 s, `BEAM_EDITS` allowing).
const LASER_RATE: f64 = 1.0;
/// The heat gun's power at 1, W: a rock block (3.2 MJ/K) warms some 3 K a second; at 10,000 (100 GW) a cubic metre
/// of rock melts in under 0.05 s and some 38 m3 of water boil a second.
pub(super) const HEAT_W: f64 = 1.0e7;
/// The dev tools' edits a tick at most, all beams together: 10,000 a second, a crater's `FORM_EDITS` a thirtieth.
pub(super) const BEAM_EDITS: usize = 500;
/// How far a beam reaches, m, and the step it is walked at (as `edit::aim`, coarser: a corner clipped by under a
/// quarter metre can be missed).
const REACH: f64 = 160.0;
const STEP: f64 = 0.25;
/// With nothing in reach, the heat gun warms the air this far before the eye, m.
const AIR_M: f64 = 3.0;
/// The air warmed no hotter than this, K. shortcut: the near gas's pressure runs at a slowed sound speed
/// (`gas::C_ART`); air heated past a few thousand kelvin a step would outrun it. Past this the heat is not put in.
const AIR_MAX_K: f64 = 1500.0;
/// A block that burns is set alight once its heat passes this, C (a wood's piloted ignition is some 300 C).
const IGNITES: f64 = 300.0;
/// The rock cells whose heat is kept at most; past it the oldest are forgotten (all at once: shortcut).
const HEAT_CELLS: usize = 65_536;

/// The dev tool item `item` is, if any.
pub(super) fn dev_of(item: u16) -> Option<Dev> {
    match ITEMS.get(item).map(|d| d.name.as_str()) {
        Some(LASER) => Some(Dev::Laser),
        Some(HEAT_GUN) => Some(Dev::Heat),
        _ => None,
    }
}

/// A beam's power as the server takes it: within `DEV_POWER`, the least for one that is no number.
pub(super) fn clamp_power(p: f32) -> f32 {
    if p.is_finite() { p.clamp(DEV_POWER.0, DEV_POWER.1) } else { DEV_POWER.0 }
}

/// The radius of the ball a beam reaches into to take `n` blocks, m: a ball of `n` cells and a cell more round it.
fn ball_r(n: f64) -> f64 {
    (3.0 * n.max(1.0) / (4.0 * std::f64::consts::PI)).cbrt() + 1.0
}

/// What a beam meets: the cell, the open cell before it, and whether it is water's (the heat gun stops at water, and
/// passes through lava, its heat going to the rock under it; the laser passes through every fluid to the ground).
struct Hit {
    at: Block,
    before: Block,
    fluid: bool,
}

/// The first solid cell (or, with `fluids`, a cell of water) along the beam from `eye` along `dir` within `REACH`.
fn meet(world: &World, eye: DVec3, dir: DVec3, fluids: bool) -> Option<Hit> {
    let g = world.ground();
    let mut before = world.block_at(eye);
    let mut t = 0.0;
    while t < REACH {
        t += STEP;
        let at = world.block_at(eye + dir * t);
        if at == before {
            continue;
        }
        if at.pos.z >= 0 && BLOCKS.solid(world.block(at)) {
            return Some(Hit { at, before, fluid: false });
        }
        if fluids && at.pos.z >= 0 && world.water.kind_in(&g, World::col(at), at.pos.z) == Some(engine::fluids::WATER) {
            return Some(Hit { at, before, fluid: true });
        }
        before = at;
    }
    None
}

/// The cells of the ball of radius `r` about cell `hit`'s middle, on its face, that `keep` takes, nearest first (by
/// cell after that: the same on every run); never a closed floor nor a gas body's cell, which `set_block` refuses (as
/// `edit::changes` leaves them out). shortcut: the cells of `hit`'s face only; a ball over a face's edge is cut
/// there, until the grid's neighbours are walked across the edge.
fn ball(world: &World, hit: Block, r: f64, keep: impl Fn(Block) -> bool) -> Vec<Block> {
    let n = world.bodies[hit.body as usize].n;
    let p = world.block_centre(hit);
    let k = r.ceil() as i32;
    let mut cells = Vec::new();
    for di in -k..=k {
        for dj in -k..=k {
            for dl in -k..=k {
                let b = Block { pos: hit.pos + glam::IVec3::new(di, dj, dl), ..hit };
                if b.pos.x < 0 || b.pos.y < 0 || b.pos.x >= n || b.pos.y >= n || b.pos.z < 0 {
                    continue;
                }
                let d = world.block_centre(b).distance(p);
                if d <= r && !world.closed_floor(b) && !world.bodies[b.body as usize].gas && keep(b) {
                    cells.push((d, b));
                }
            }
        }
    }
    cells.sort_by(|a, b| a.0.total_cmp(&b.0).then(key(a.1).cmp(&key(b.1))));
    cells.into_iter().map(|c| c.1).collect()
}

/// The heat to melt a cubic metre of rock from the place's rest, J (`impact::melt`'s: warmed to lava's pour heat,
/// then its latent heat), and the heat that warms it a kelvin, J/K.
fn rock_heat() -> (f64, f64) {
    let rows = engine::fluids::FLUIDS.now();
    let h = rows.kind("lava").and_then(|k| rows.get(k).heat.clone()).expect("data/fluids.toml's lava has its heat");
    let per_k = h.capacity as f64 * engine::rigid::BLOCK_KG;
    (per_k * (h.pour as f64 - engine::liquid::AMBIENT as f64) + h.latent as f64 * engine::rigid::BLOCK_KG, per_k)
}

/// What a block the heat gun melts becomes (`melt_of`).
enum Melt {
    /// Lava, a cubic metre (`pour_melt`).
    Lava,
    /// Water, this many units, poured where it stood (ice, snow).
    Water(i64),
}

/// Packed snow's water, a share of a block's (some 300 kg/m3).
const SNOW_SHARE: f64 = 0.3;

/// What block m melts into and the heat that takes from the place's rest, J. Frozen water (the water row's `freeze`
/// block, and snow) melts at water ice's latent heat, taken as at its melting point, into its units of water: a block
/// of ice `U` units (as a thaw pours it), packed snow `SNOW_SHARE` of that. Everything else melts as rock into lava.
/// shortcut: metal and ore blocks melt at rock's heat into lava; the block rows carry no melting heat of their own yet
/// (a crucible's melts are items' at a furnace's heat). Give them one when a block row has it.
fn melt_of(m: u16) -> (Melt, f64) {
    let rows = engine::fluids::FLUIDS.now();
    let wr = rows.get(engine::fluids::WATER);
    let ice = wr.freeze.as_ref().map(|f| BLOCKS.id(&f.into));
    let units = if Some(m) == ice {
        U
    } else if m == BLOCKS.id("snow") {
        (U as f64 * SNOW_SHARE) as i64
    } else {
        0
    };
    match wr.heat.as_ref() {
        Some(h) if units > 0 => (Melt::Water(units), units as f64 * wr.density as f64 / U as f64 * h.latent as f64),
        _ => (Melt::Lava, rock_heat().0),
    }
}

/// The heat to boil a unit of water from its pour heat, J (`impact::boil`'s), its kg, and its boiling point, K.
fn water_heat() -> (f64, f64, f64) {
    let rows = engine::fluids::FLUIDS.now();
    let wr = rows.get(engine::fluids::WATER);
    let h = wr.heat.as_ref().expect("data/fluids.toml's water has its heat");
    let tb = wr.boil.as_ref().map_or(100.0, |b| b.at as f64);
    let kg_unit = wr.density as f64 / U as f64;
    (kg_unit * (h.capacity as f64 * (tb - h.pour as f64).max(0.0) + h.vaporise as f64), kg_unit, tb + 273.15)
}

impl Server {
    /// `ToServer::Beam` from client i: held (its direction a unit one, its power clamped; what it owed kept) or let go.
    pub(super) fn aim_beam(&mut self, i: usize, b: Option<([f32; 3], f32)>) {
        let c = &mut self.clients[i];
        let dir = b.map(|(d, _)| DVec3::from_array(d.map(f64::from))).filter(|d| d.is_finite()).and_then(|d| d.try_normalize());
        c.beam = match (b, dir) {
            (Some((_, p)), Some(dir)) => Some(Beam { dir, power: clamp_power(p), due: c.beam.map_or(0.0, |o| o.due) }),
            _ => None,
        };
    }

    /// The dev tool client i holds and may fire: in hand, the player an operator (`admin`; everyone on singleplayer's
    /// server), no spectator. Without one its beam is let go.
    pub(super) fn dev_in_hand(&self, i: usize) -> Option<Dev> {
        let c = &self.clients[i];
        if !self.admin(i) || c.spectator {
            return None;
        }
        c.slots.get(c.hand as usize).copied().flatten().and_then(|s| dev_of(s.item))
    }

    /// Whether client i cannot fire this tick but keeps its beam: dead (a respawn's tick), or on a body whose ground
    /// is not in.
    fn dev_waits(&self, i: usize) -> bool {
        let c = &self.clients[i];
        let body = self.world.frame_at(c.phys.pos);
        c.vitals.dead.is_some() || body >= self.world.bodies.len() || !self.world.loaded(body)
    }

    /// The temperature the heat gun has brought rock cell b to, C (the place's rest when it has put nothing in).
    #[cfg(test)]
    pub(super) fn dev_heat_at(&self, b: Block) -> f64 {
        let (_, per_k) = rock_heat();
        engine::liquid::AMBIENT as f64 + self.dev_heat.1.get(&b).copied().unwrap_or(0.0) / per_k
    }

    /// One tick of every beam held: its edits into `changed`, `BEAM_EDITS` of them at most in all.
    pub(super) fn dev_tools(&mut self, changed: &mut Vec<(Block, u16)>) {
        // a body added or broken, a fragment made, a cell taken (ADR 0357, 0360): the heat kept by cell may name other
        // ground now, so it is forgotten
        let w = &self.world;
        let bodies = (w.bodies.len(), w.fragments.len(), w.bodies.iter().map(|b| b.removed().len()).sum::<usize>());
        if bodies != self.dev_heat.0 {
            self.dev_heat = (bodies, FxMap::default());
        }
        let mut left = BEAM_EDITS;
        for i in 0..self.clients.len() {
            let Some(beam) = self.clients[i].beam else { continue };
            let Some(dev) = self.dev_in_hand(i) else {
                self.clients[i].beam = None;
                continue;
            };
            if self.dev_waits(i) {
                continue;
            }
            let pos = self.clients[i].phys.pos;
            let eye = pos + phys::up(&self.world, pos) * phys::EYE;
            let due = match dev {
                Dev::Laser => self.laser(eye, beam, &mut left, changed),
                Dev::Heat => self.heat_gun(eye, beam, &mut left, changed),
            };
            if let Some(b) = self.clients[i].beam.as_mut() {
                b.due = due;
            }
        }
    }

    /// The laser's tick: `power * LASER_RATE` blocks a second owed, the whole ones taken nearest the cell it meets.
    /// What it owes afterwards.
    fn laser(&mut self, eye: DVec3, beam: Beam, left: &mut usize, changed: &mut Vec<(Block, u16)>) -> f64 {
        let per_tick = beam.power as f64 * LASER_RATE / TICK_HZ;
        // (what the cap or the air held back is owed no more than a tick's worth more)
        let due = (beam.due + per_tick).min(per_tick + 1.0);
        let n = (due.floor() as usize).min(*left);
        if n == 0 {
            return due;
        }
        let Some(hit) = meet(&self.world, eye, beam.dir, false) else { return due.min(1.0) };
        let w = &self.world;
        // (a ball of twice the cells: at the ground's face half of it is air)
        let cells = ball(w, hit.at, ball_r(2.0 * n as f64), |b| BLOCKS.solid(w.block(b)));
        let took = cells.len().min(n);
        for &b in &cells[..took] {
            self.world.set_block(b, AIR);
            changed.push((b, AIR));
        }
        *left -= took;
        self.dev_taken += took as u64;
        if took < n { due.min(1.0) } else { due - took as f64 }
    }

    /// The heat gun's tick: `power * HEAT_W` for a tick into what the beam meets: water boiled nearest first, rock
    /// warmed nearest first to its melting (then poured as lava where it stood), what burns set alight once hot; with
    /// nothing in reach the air before the eye warmed. What it owes the water afterwards.
    fn heat_gun(&mut self, eye: DVec3, beam: Beam, left: &mut usize, changed: &mut Vec<(Block, u16)>) -> f64 {
        let joules = beam.power as f64 * HEAT_W / TICK_HZ;
        let Some(hit) = meet(&self.world, eye, beam.dir, true) else {
            let p = eye + beam.dir * AIR_M;
            let b = self.world.block_at(p);
            let g = self.world.ground();
            // the air there (the near gas's cell, else the air at rest's), a cubic metre's heat capacity at air's cp
            // (shortcut: 1005 J/(kg K) for any mix; enough to keep `AIR_MAX_K`)
            let (t, rho) = match self.gas.probe(World::col(b), b.pos.z) {
                Some(pr) => (pr.t, pr.rho),
                None => engine::gas::amb(&g, World::col(b), b.pos.z).map_or((AIR_MAX_K, 0.0), |a| (a.t, a.rho)),
            };
            let cap = rho * 1005.0;
            let put = joules.min((AIR_MAX_K - t).max(0.0) * cap);
            if put > 0.0 {
                self.gas.heat(&g, World::col(b), b.pos.z, put);
            }
            return 0.0;
        };
        if hit.fluid {
            return self.boil_at(hit, beam.due + joules);
        }
        let (rock, per_k) = rock_heat();
        let w = &self.world;
        let r = ball_r(joules / rock);
        let cells = ball(w, hit.at, r, |b| BLOCKS.solid(w.block(b)));
        let mut j = joules;
        for b in cells {
            if j <= 0.0 || *left == 0 {
                break;
            }
            let m = self.world.block(b);
            let (into, melt) = melt_of(m);
            let has = self.dev_heat.1.get(&b).copied().unwrap_or(0.0);
            let put = j.min(melt - has);
            j -= put;
            let now = has + put;
            if self.dev_heat.1.len() >= HEAT_CELLS {
                self.dev_heat.1.clear();
            }
            if engine::fire::catches(m) > 0.0 {
                // what burns catches once hot, its heat spent on it (shortcut: warmed as rock is)
                self.dev_heat.1.insert(b, now);
                if now / per_k + engine::liquid::AMBIENT as f64 >= IGNITES && super::fire::breath(&self.world, &self.gas, b) >= engine::fire::MIN_O2 {
                    let (seed, tick) = (self.seed, self.tick);
                    self.burning.light(&mut self.world, b, seed, tick);
                    self.dev_heat.1.remove(&b);
                }
                continue;
            }
            if now < melt {
                self.dev_heat.1.insert(b, now);
                continue;
            }
            // molten: lava where it stood, a cubic metre; frozen water its water, booked out of `froze` as a thaw is
            self.dev_heat.1.remove(&b);
            self.world.set_block(b, AIR);
            self.world.regap(b);
            match into {
                Melt::Lava => {
                    self.world.pour_melt(b, 1);
                }
                Melt::Water(units) => {
                    let World { bodies, edits, water, sky, time, .. } = &mut self.world;
                    if water.pour(&engine::world::Solid::at(bodies, edits, sky, *time), World::col(b), b.pos.z, units) {
                        *water.froze.entry(engine::fluids::WATER).or_default() -= units;
                    } else {
                        // no room for its water (the gap at its most layers): it stays frozen
                        self.world.set_block(b, m);
                        self.world.regap(b);
                        continue;
                    }
                }
            }
            changed.push((b, AIR));
            *left -= 1;
            self.dev_taken += 1;
        }
        0.0
    }

    /// The heat gun on water: `joules` (with what it owed) boil the water nearest the cell it met, each unit warmed
    /// from its pour heat to its boil and vaporised (`impact::boil`'s rule), booked in the water's `vapour` and let into
    /// the near gas as steam at its boiling point in the open cell before. What is owed afterwards (less than a unit,
    /// or a tick's worth when no water was left to take).
    /// shortcut: the water is not warmed short of boiling: what a tick gives boils whole units at once.
    fn boil_at(&mut self, hit: Hit, joules: f64) -> f64 {
        let (j_unit, kg_unit, tb) = water_heat();
        let mut want = (joules / j_unit).floor() as i64;
        if want == 0 {
            return joules;
        }
        let r = ball_r(want as f64 / U as f64);
        let w = &self.world;
        let g = w.ground();
        let cells = ball(w, hit.at, r, |b| w.water.kind_in(&g, World::col(b), b.pos.z) == Some(engine::fluids::WATER));
        drop(g);
        let World { bodies, edits, water, sky, time, .. } = &mut self.world;
        let g = engine::world::Solid::at(bodies, edits, sky, *time);
        let mut took = 0;
        for b in cells {
            if want <= 0 {
                break;
            }
            let t = water.scoop(&g, World::col(b), b.pos.z, want);
            want -= t;
            took += t;
        }
        if took == 0 {
            return joules.min(j_unit);
        }
        *water.vapour.entry(engine::fluids::WATER).or_default() += took;
        self.gas_due.push((hit.before, engine::gas::H2O, took as f64 * kg_unit, tb));
        joules - took as f64 * j_unit
    }
}
