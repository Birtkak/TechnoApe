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
/// The laser's bowl reaches this far from the cell it meets at most, m (some 1,000 solid cells: two ticks' cap).
const LASER_BOWL: f64 = 8.0;
/// The heat gun's power at 1, W: a rock block (2.4 MJ/K, data/thermal.toml) warms some 4 K a second; at 10,000 (100 GW) a cubic metre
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
pub(super) const HEAT_CELLS: usize = 65_536;
/// A face's emissivity (rock 0.9 to 0.95; the lower end). shortcut: every block's, metals' (0.1 to 0.3) too.
const ROCK_E: f64 = 0.9;
/// A held cell within this of the place's rest, K, is forgotten; one within `SPREAD_K` warms no new cell (what it
/// gives the rock at rest beside it is the rest's, forgotten), so the held cells end where the heat has thinned out.
const REST_K: f64 = 0.5;
const SPREAD_K: f64 = 5.0;
/// How far round a player hot blocks are looked for (`find_hot`), cells: a 13-cell cube, one player a tick.
const HOT_FIND: i32 = 6;
/// A held cell's hot neighbours join the heat map only within this of a player, m; a hot block further than `HOT_KEEP`
/// from every player is forgotten, to be found again at its own heat (on a melted world all of it joined, cell by cell,
/// until the map was full: 95 ms a tick, 2026-12-12). Any cell past `HEAT_KEEP`, out of a beam's `REACH`, is at rest again
/// (18,000 cells of a strike's cooled rock were stepped with nobody near, 20 ms a tick).
pub(super) const HOT_SPREAD: f64 = 24.0;
pub(super) const HOT_KEEP: f64 = 48.0;
pub(super) const HEAT_KEEP: f64 = 200.0;
/// The heat gun's warmed cells a player is told (`send_dev_hot`): within this, m, and this many at most, nearest first.
const HOT_SEEN: f64 = 48.0;
const HOT_SENT: usize = 4096;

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

/// The cells of the ball of radius `r` about cell `hit`'s middle that `keep` takes, nearest first (by cell after
/// that: the same on every run), over a face's edge onto the next face (`world::fold`, as water flows; each cell once);
/// never a closed floor nor a gas body's cell, which `set_block` refuses (as `edit::changes` leaves them out).
pub(super) fn ball(world: &World, hit: Block, r: f64, keep: impl Fn(Block) -> bool) -> Vec<Block> {
    let n = world.bodies[hit.body as usize].n;
    let p = world.block_centre(hit);
    let k = r.ceil() as i32;
    let mut cells = Vec::new();
    for di in -k..=k {
        for dj in -k..=k {
            for dl in -k..=k {
                let (f, i, j) = engine::world::fold(hit.face as usize, hit.pos.x + di, hit.pos.y + dj, n);
                let b = Block { face: f as u8, pos: glam::IVec3::new(i, j, hit.pos.z + dl), ..hit };
                if b.pos.z < 0 {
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
    // (past a corner two offsets fold onto one cell: sorted, the two lie side by side)
    cells.dedup_by_key(|c| c.1);
    cells.into_iter().map(|c| c.1).collect()
}

/// The six cells beside cell a: the four on its layer over a face's edge onto the next face (`world::fold`, as water
/// flows), and the ones over and under it, none under the grid's floor.
fn beside(w: &World, a: Block) -> impl Iterator<Item = Block> {
    let n = w.bodies[a.body as usize].n;
    let side = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(di, dj)| {
        let (f, i, j) = engine::world::fold(a.face as usize, a.pos.x + di, a.pos.y + dj, n);
        Block { face: f as u8, pos: glam::IVec3::new(i, j, a.pos.z), ..a }
    });
    side.into_iter().chain([1, -1].map(|dz| Block { pos: a.pos + glam::IVec3::Z * dz, ..a })).filter(|b| b.pos.z >= 0)
}

/// Block m's heat capacity, J/K a cell (`data/thermal.toml`).
pub(super) fn cap_of(m: u16) -> f64 {
    engine::thermal::THERMAL.of(m).1
}

/// Block m's conductivity, W/(m K), its capacity, J/K a cell, and the most a cell of it shows over the place's rest,
/// K: its melt's pour heat (`melt_of`'s fluid), where it holds while it takes its latent heat (snow and ice melt at
/// 0 C, under the rest's 15 C: they show the rest and pass nothing on while they melt).
fn heat_props(m: u16) -> (f64, f64, f64) {
    let (k, c) = engine::thermal::THERMAL.of(m);
    let rows = engine::fluids::FLUIDS.now();
    let pour = rows.get(engine::fluids::melt_of(m).0).heat.as_ref().map_or(f64::INFINITY, |h| h.pour as f64);
    (k, c, (pour - engine::liquid::AMBIENT as f64).max(0.0))
}

/// How far cell b's own temperature (`World::rest_temp`: the rock's, the air's) lies under `liquid::AMBIENT`, K:
/// `heat_props`' most and `melt_of`'s heat are from the ambient, a cell's heat from its own rest (ADR 0436).
fn chill(w: &World, b: Block) -> f64 {
    engine::liquid::AMBIENT as f64 - w.rest_temp(b, None)
}

/// The heat a hot block (`radiates`, one that `cools`) holds in cell b over the place's rest, J; None for another
/// block. It is at its own temperature until the heat map holds it (ADR 0436).
fn hot_heat(w: &World, b: Block, m: u16) -> Option<f64> {
    let d = BLOCKS.get(m).filter(|_| joins_hot(m))?;
    Some(cap_of(m) * (d.radiates as f64 - w.rest_temp(b, None)).max(0.0))
}

/// Whether block m is a hot one, held at its own heat until the heat map has it (`hot_heat`).
fn joins_hot(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.radiates > 0.0 && d.cools.is_some())
}

/// What passes between two cells a metre apart through their square metre a kelvin, W/K on the world's heat
/// (`interior::HEAT_PACE` x `LIGHT`): their two half-cells in series (conductivities `ka`, `kb`, W/(m K)), held to
/// a sixth of what levels the two (capacities `ca`, `cb`, J/K) in a step of `dt` s, so an explicit step never
/// overshoots. shortcut: of every class only diamond's 2200 W/(m K) meets that hold at a second's step.
fn conductance(ka: f64, ca: f64, kb: f64, cb: f64, dt: f64) -> f64 {
    use engine::interior::{HEAT_PACE, LIGHT};
    let g = 2.0 * ka * kb / (ka + kb) * HEAT_PACE * LIGHT;
    g.min(1.0 / (6.0 * dt * (1.0 / ca + 1.0 / cb)))
}

/// The metal an ore block holds, by the furnaces' melts of it or its rubble (data/recipes.toml, ADR 0323-0326, 0284):
/// the molten fluid of the ingot or nugget it gives (`molten <metal>`) and its kg a block (the output's mass, an ingot
/// 1 kg and a nugget a ninth, over the inputs it takes). None: no melt of it gives a metal that has a molten row.
/// Read once from the rows (`ORES`).
pub(super) fn ore_metal(m: u16) -> Option<(u8, f64)> {
    // (a rubble block holds its ore's metal: `ORES` is by the ore)
    ORES.get(&m).or_else(|| BLOCKS.get(m).and_then(|d| d.rubble_of).and_then(|o| ORES.get(&o))).copied()
}

/// `ore_metal` by block, the first melt of a block (or of its rubble, by the block it is rubble of) that gives one.
static ORES: std::sync::LazyLock<FxMap<u16, (u8, f64)>> = std::sync::LazyLock::new(|| {
    let rows = engine::fluids::FLUIDS.now();
    let mut ores = FxMap::default();
    for w in engine::recipes::RECIPES.works.iter().filter(|w| w.mould.is_none() && w.with.is_none()) {
        let Some(d) = BLOCKS.get(w.input.0) else { continue };
        let Some(name) = ITEMS.get(w.out.0).map(|o| &o.name) else { continue };
        let Some(metal) = name.strip_suffix(" ingot").or_else(|| name.strip_suffix(" nugget")) else { continue };
        let Some(k) = rows.kind(&format!("molten {metal}")) else { continue };
        ores.entry(d.rubble_of.unwrap_or(d.id)).or_insert((k, w.out.1 as f64 * engine::recipes::mass(w.out.0) / w.input.1 as f64));
    }
    ores
});

/// The heat to melt a cubic metre of rock from the place's rest, J (`impact::melt`'s: warmed to lava's pour heat,
/// then its latent heat).
fn rock_melt() -> f64 {
    let rows = engine::fluids::FLUIDS.now();
    let h = rows.kind("lava").and_then(|k| rows.get(k).heat.clone()).expect("data/fluids.toml's lava has its heat");
    h.capacity as f64 * engine::rigid::BLOCK_KG * (h.pour as f64 - engine::liquid::AMBIENT as f64) + h.latent as f64 * engine::rigid::BLOCK_KG
}

/// Which of the `TICK_HZ` parts of the heat map cell b is stepped in (`dev_conduct_part`): a hash of the cell.
pub(super) fn heat_part(b: Block) -> u64 {
    let h = (b.pos.x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (b.pos.y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (b.pos.z as u64).wrapping_mul(0x1656_67B1_9E37_79F9)
        ^ ((b.face as u64) << 8 | (b.body as u64) << 16).wrapping_mul(0x27D4_EB2F_1656_67C5);
    (h >> 32) % TICK_HZ as u64
}

/// The heat that warms a rock cell a kelvin, J/K (data/thermal.toml's first class, every block no class names).
#[cfg(test)]
pub(super) fn rock_per_k() -> f64 {
    cap_of(BLOCKS.id("granite"))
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

    /// The temperature the heat gun has brought cell b to, C (the place's rest when it has put nothing in): its heat
    /// over its block's capacity.
    #[cfg(test)]
    pub(super) fn dev_heat_at(&self, b: Block) -> f64 {
        let m = self.world.block(b);
        let (_, c, most) = heat_props(m);
        let rest = self.world.rest_temp(b, None);
        match self.dev_heat.get(&b) {
            None => hot_heat(&self.world, b, m).map_or(rest, |e| rest + e / c),
            Some(e) => rest + (e / c).min(most + chill(&self.world, b)),
        }
    }

    /// One tick of every beam held: its edits into `changed`, `BEAM_EDITS` of them at most in all.
    pub(super) fn dev_tools(&mut self, changed: &mut Vec<(Block, u16)>) {
        // a cell dug, placed or burnt this tick keeps no heat of what stood there (one the tick opens after the
        // beams, a fall's or a crater's, is forgotten on its next step as no longer solid)
        for (b, _) in changed.iter() {
            self.dev_heat.remove(b);
        }
        // the heat kept cools and spreads, a second's step for a twentieth of the cells each tick (`dev_conduct_part`)
        // (its melts are edits too, within the tick's `BEAM_EDITS`)
        let mut left = BEAM_EDITS;
        // (with nobody on it waits as it is: there is nobody to keep it near)
        if !self.dev_heat.is_empty() && !self.clients.is_empty() {
            self.dev_conduct_part(1.0, Some(self.tick % TICK_HZ as u64), &mut left, changed);
        }
        // the hot blocks round a player join the map where they touch other ground (ADR 0436), a player a tick
        for i in ((self.tick % TICK_HZ as u64) as usize..self.clients.len()).step_by(TICK_HZ as usize) {
            self.find_hot(self.clients[i].phys.pos);
        }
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
        if self.tick.is_multiple_of(TICK_HZ as u64) {
            self.send_dev_hot();
        }
    }

    /// Each client the cells the heat gun warmed within `HOT_SEEN` of it, K over the place's rest, nearest first and
    /// `HOT_SENT` at most (`ToClient::DevHot`): while there are any, and once empty after.
    fn send_dev_hot(&mut self) {
        // (each block's asked once)
        let mut props: FxMap<u16, (f64, f64, f64)> = FxMap::default();
        let w = &self.world;
        let players: Vec<DVec3> = self.clients.iter().map(|c| c.phys.pos).collect();
        let hot: Vec<(Block, f32, DVec3)> = self
            .dev_heat
            .iter()
            // (only what a player is near enough to be told: a cell's rest is dear to ask)
            .map(|(&b, &e)| (b, e, w.block_centre(b)))
            .filter(|h| players.iter().any(|p| (h.2 - *p).length() < HOT_SEEN))
            .map(|(b, e, at)| {
                let (_, c, most) = *props.entry(w.block(b)).or_insert_with_key(|&m| heat_props(m));
                (b, (e / c).min(most + chill(w, b)) as f32, at)
            })
            .filter(|h| h.1 >= REST_K as f32)
            .collect();
        for c in &mut self.clients {
            let mut near: Vec<(f64, usize)> = hot.iter().enumerate().map(|(k, h)| ((h.2 - c.phys.pos).length(), k)).filter(|d| d.0 < HOT_SEEN).collect();
            if near.is_empty() && !c.dev_hot_sent {
                continue;
            }
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            c.link.send(ToClient::DevHot(near.iter().take(HOT_SENT).map(|&(_, k)| (hot[k].0, hot[k].1)).collect()));
            c.dev_hot_sent = !near.is_empty();
        }
    }

    /// One step of `dt` s of the heat the heat gun left in the ground (`dev_heat`, J over the place's rest by cell; a
    /// cell's temperature is that over its block's capacity, data/thermal.toml), on the world's heat
    /// (`interior::HEAT_PACE` on every flow; the cells store the real heat, so the flows also take `LIGHT`: 300 times
    /// real, as lava cools): each cell conducts through each face into the solid cell beside it (held or at rest,
    /// which then is held; over a face's edge onto the next face too), through the two half-cells in series
    /// (`conductance`), and gives heat to the air at each open face by radiation and convection (`liquid::surface`, as
    /// a lava's surface does, through half a block of itself); a cell within `REST_K` of the rest is forgotten; a cell
    /// warmed to its block's melt (`melt_of`) melts as the beam melts it, its edit into `changed`. Over the held cells
    /// only; a new cell is held only while the map is under nine tenths of `HEAT_CELLS`, else its heat is forgotten.
    /// Returns (J given at the open faces, J forgotten, J of the cells that melted).
    /// shortcut: the air at a face is `liquid::AMBIENT`'s and a fluid there is air; heat conducted in lights nothing.
    #[cfg(test)]
    pub(super) fn dev_conduct(&mut self, dt: f64, changed: &mut Vec<(Block, u16)>) -> (f64, f64, f64) {
        self.dev_conduct_part(dt, None, &mut { usize::MAX }, changed)
    }
    /// `dev_conduct` for the cells of part `part` of `TICK_HZ` (by their cell, `heat_part`), all with None: a tick steps
    /// one part a second's worth, so every cell and every pair (by the part of its lower cell) is stepped once a second
    /// and the cost is spread over the ticks. Its melts, tried or done, `left` at most (counted off it); a cell past
    /// them keeps its heat and melts on a later step.
    pub(super) fn dev_conduct_part(&mut self, dt: f64, part: Option<u64>, left: &mut usize, changed: &mut Vec<(Block, u16)>) -> (f64, f64, f64) {
        use engine::interior::{HEAT_PACE, LIGHT};
        // (each block's asked once a step)
        let mut props: FxMap<u16, (f64, f64, f64)> = FxMap::default();
        let mut of = |m: u16| *props.entry(m).or_insert_with(|| heat_props(m));
        let mut cells: Vec<(Block, f64)> = self.dev_heat.iter().filter(|(b, _)| part.is_none_or(|p| heat_part(**b) == p)).map(|(b, e)| (*b, *e)).collect();
        cells.sort_unstable_by_key(|c| key(c.0));
        let w = &self.world;
        let (mut faces, mut gone) = (0.0, 0.0);
        // (a whole step, the tests', is over every cell wherever the players are)
        let players: Vec<DVec3> = self.clients.iter().map(|c| c.phys.pos).collect();
        let near = |b: Block, r: f64| part.is_none() || players.is_empty() || players.iter().any(|p| p.distance(w.block_centre(b)) < r);
        // a held cell no longer solid (dug, burnt, fallen since) keeps no heat: what stood there took it along
        cells.retain(|&(b, e)| {
            let m = w.block(b);
            let kept = BLOCKS.solid(m) && near(b, if joins_hot(m) { HOT_KEEP } else { HEAT_KEEP });
            if !kept {
                self.dev_heat.remove(&b);
                gone += e;
            }
            kept
        });
        // a hot block beside a held cell of another temperature joins the map at its own heat (ADR 0436), before
        // the step, so it flows by it at once; one within `SPREAD_K` of it passes nothing and is left out
        let mut joins: FxMap<Block, f64> = FxMap::default();
        for &(a, e) in &cells {
            // (its own temperature asked only where a hot block may join)
            let mut t = None;
            for b in beside(w, a) {
                let mb = w.block(b);
                if !joins_hot(mb) || self.dev_heat.contains_key(&b) || joins.contains_key(&b) || !near(b, HOT_SPREAD) {
                    continue;
                }
                let t = *t.get_or_insert_with(|| w.rest_temp(a, None) + e / of(w.block(a)).1);
                if let Some(eb) = hot_heat(w, b, mb).filter(|&eb| (w.rest_temp(b, None) + eb / of(mb).1 - t).abs() > SPREAD_K) {
                    joins.insert(b, eb);
                }
            }
        }
        for (b, e) in joins {
            if self.dev_heat.len() < HEAT_CELLS * 9 / 10 {
                self.dev_heat.insert(b, e);
            }
        }
        let mut delta: FxMap<Block, f64> = FxMap::default();
        for &(a, e) in &cells {
            let (ka, ca, most) = of(w.block(a));
            let ra = w.rest_temp(a, None);
            let t = (e / ca).min(most + engine::liquid::AMBIENT as f64 - ra);
            for b in beside(w, a) {
                let mb = w.block(b);
                let q = if !BLOCKS.solid(mb) {
                    // (through half a block of itself to its open face; from the place's own rest, the air's at a
                    // top cell: magma in -180 C air radiates as 1100 C into -180 C, ADR 0436)
                    let lost = engine::liquid::surface(ra + t, ra, 0.5 / (ka * HEAT_PACE), ROCK_E) * LIGHT * dt;
                    *delta.entry(a).or_default() -= lost;
                    faces += lost;
                    continue;
                } else if let Some(&eb) = self.dev_heat.get(&b) {
                    // (each pair once: by the lower cell, in its part)
                    if key(b) < key(a) {
                        continue;
                    }
                    let (kb, cb, mb_most) = of(mb);
                    conductance(ka, ca, kb, cb, dt) * (t - (eb / cb).min(mb_most + chill(w, b))) * dt
                } else if joins_hot(mb) {
                    // (a hot block not joined is within `SPREAD_K` of this one, or far from every player: nothing passes)
                    continue;
                } else {
                    let (kb, cb, _) = of(mb);
                    let q = conductance(ka, ca, kb, cb, dt) * t * dt;
                    if t <= SPREAD_K {
                        // (into rock at rest it is the rest's: a cell this near it spreads to no new cell)
                        *delta.entry(a).or_default() -= q;
                        gone += q;
                        continue;
                    }
                    q
                };
                *delta.entry(a).or_default() -= q;
                *delta.entry(b).or_default() += q;
            }
        }
        let mut delta: Vec<(Block, f64)> = delta.into_iter().collect();
        delta.sort_unstable_by_key(|c| key(c.0));
        let mut melted = 0.0;
        // (each block's melt asked once a step)
        let mut melts: FxMap<u16, f64> = FxMap::default();
        for (b, q) in delta {
            let held = self.dev_heat.len() < HEAT_CELLS * 9 / 10 || self.dev_heat.contains_key(&b);
            if !held {
                gone += q;
                continue;
            }
            let e = self.dev_heat.entry(b).or_default();
            *e += q;
            let now = *e;
            let m = self.world.block(b);
            // (forgotten as it cools past near rest; one only warming a hair is kept, to warm on, and one that passes
            // nothing on, ice taking its latent heat at its melt, ADR 0436)
            if q < 0.0 && now / of(m).1 < REST_K {
                gone += now;
                self.dev_heat.remove(&b);
                continue;
            }
            // cooled under its next phase's heat (ADR 0436): magma a crust, a crust basalt; its heat kept
            if let Some((at, into)) = BLOCKS.get(m).and_then(|d| d.cools).filter(|_| *left > 0 && q < 0.0) {
                if self.world.rest_temp(b, None) + now / of(m).1 < at as f64 {
                    *left -= 1;
                    self.world.set_block(b, into);
                    if self.world.block(b) == into {
                        changed.push((b, into));
                    }
                }
                continue;
            }
            // warmed to its melt: it melts, its heat spent on it (what burns waits for the beam: shortcut); from
            // the place's own rest (a cell under the ambient takes the more: ice at -180 C, ADR 0436)
            // (a closed floor never melts, `melt_cell` refused: it is not asked, so it spends none of the edits)
            if *left > 0 && q > 0.0 && !self.world.closed_floor(b) && engine::fire::catches(m) == 0.0 && BLOCKS.solid(m) && now >= *melts.entry(m).or_insert_with(|| engine::fluids::melt_of(m).2) + of(m).1 * chill(&self.world, b) {
                *left -= 1;
                if self.melt_cell(b, m, changed) {
                    melted += now;
                }
            }
        }
        (faces, gone, melted)
    }

    /// The hot blocks (`hot_heat`: magma, a glowing crust) within `HOT_FIND` cells of world point p that touch a
    /// solid of another kind (ice, rock) into the heat map at their own heat, where they warm it and cool
    /// (ADR 0436). One against air alone is not taken: it cools by the melt's own stages (`world::Melt`).
    /// shortcut: the cells of p's face only; a hot cell over a face's edge joins from a held neighbour.
    pub(super) fn find_hot(&mut self, p: DVec3) {
        let w = &self.world;
        let at = w.block_at(p);
        if at.body as usize >= w.bodies.len() || !w.loaded(at.body as usize) {
            return;
        }
        let (r, n) = (HOT_FIND, w.bodies[at.body as usize].n);
        // (a point far off the body's cells, as a player out in space, lies at the ends of the i32 range: nothing hot)
        if at.pos.max_element() > i32::MAX - r - 1 || at.pos.min_element() < i32::MIN + r + 1 {
            return;
        }
        let mut found = Vec::new();
        for d in (-r..=r).flat_map(|i| (-r..=r).flat_map(move |j| (-r..=r).map(move |l| glam::IVec3::new(i, j, l)))) {
            let b = Block { pos: at.pos + d, ..at };
            if b.pos.z < 0 || b.pos.x < 0 || b.pos.y < 0 || b.pos.x >= n || b.pos.y >= n || self.dev_heat.contains_key(&b) {
                continue;
            }
            let Some(e) = hot_heat(w, b, w.block(b)) else { continue };
            if beside(w, b).into_iter().any(|n| { let m = w.block(n); BLOCKS.solid(m) && !joins_hot(m) }) {
                found.push((b, e));
            }
        }
        for (b, e) in found {
            if self.dev_heat.len() >= HEAT_CELLS * 9 / 10 {
                break;
            }
            self.dev_heat.insert(b, e);
        }
    }

    /// Room for one more held cell: at `HEAT_CELLS` the coldest tenth is forgotten (by heat, then by cell: the same
    /// on every run), never all.
    fn heat_room(&mut self) {
        if self.dev_heat.len() < HEAT_CELLS {
            return;
        }
        let mut v: Vec<(f64, PileKey)> = self.dev_heat.iter().map(|(b, e)| (*e, key(*b))).collect();
        v.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_, k) in v.into_iter().take(HEAT_CELLS / 10) {
            self.dev_heat.remove(&Block { body: k.0, face: k.1, pos: glam::IVec3::new(k.2, k.3, k.4) });
        }
    }

    /// Block m at cell b melted through (`melt_of`): its fluid where it stood. Rock lava, a cubic metre booked as
    /// erupted; an ore its metal as its molten metal (`ore_metal`, booked out of `froze` as a thaw is) and lava for
    /// the rest of its mass, each by its fluid's density, the fraction of a unit owed (`pour_owed`); a metal its
    /// molten metal and frozen water its water, booked out of `froze` as a thaw is; a
    /// block whose row names its melt (snow) its share, booked as made (it was no counted water), or, a block the snow
    /// store packed, nothing poured: the tick's edits give its units back as a dig's. Its edit into `changed`; false,
    /// and nothing changed, when its gap has no room (at its most layers).
    pub(super) fn melt_cell(&mut self, b: Block, m: u16, changed: &mut Vec<(Block, u16)>) -> bool {
        let (into, share, _) = engine::fluids::melt_of(m);
        let was = self.world.edit(b);
        self.world.set_block(b, AIR);
        // (a cell `set_block` refuses, a closed floor, melts into nothing: else its fluid is made from nothing)
        if self.world.block(b) != AIR {
            return false;
        }
        self.world.regap(b);
        let units = (share * U as f64).round() as i64;
        let named = BLOCKS.get(m).is_some_and(|d| d.melts.is_some());
        let packed = named && self.world.snow.packed.contains_key(&(World::col(b), b.pos.z));
        let rows = engine::fluids::FLUIDS.now();
        let lava = rows.kind("lava").expect("lava's row");
        let poured = if into == lava {
            let (metal, kg) = ore_metal(m).unwrap_or((lava, 0.0));
            let units = |k: u8, kg: f64| kg / rows.get(k).density as f64 * U as f64;
            let ok = self.pour_owed(b, lava, units(lava, engine::rigid::BLOCK_KG - kg), true);
            if ok && kg > 0.0 {
                self.pour_owed(b, metal, units(metal, kg), false);
            }
            ok
        } else if packed {
            true
        } else {
            let World { bodies, edits, water, sky, time, .. } = &mut self.world;
            let ok = water.pour_kind(&engine::world::Solid::at(bodies, edits, sky, *time), World::col(b), b.pos.z, units, into);
            if ok && named {
                self.made += units;
            } else if ok {
                *water.froze.entry(into).or_default() -= units;
            }
            ok
        };
        if !poured {
            // (no room: the block stays as it was, generated ground with no edit left, its heat with it)
            self.world.put_edit(b, was);
            self.world.regap(b);
            return false;
        }
        self.dev_heat.remove(&b);
        changed.push((b, AIR));
        self.dev_taken += 1;
        true
    }

    /// Pours `units` of fluid k into cell b's gap with what k was owed (`dev_owed`): the whole units, the fraction
    /// owed on (never rounded away); lava booked as erupted, another fluid out of `froze` as a thaw is (as a metal
    /// block's melt is: `froze` below 0 is metal that was never frozen fluid, and every ledger sums `counted_of + froze`
    /// by kind, none asks it to be 0 or more). When the gap has no room: false, and with `must` nothing changed, else
    /// all of it owed on.
    fn pour_owed(&mut self, b: Block, k: u8, units: f64, must: bool) -> bool {
        let owed = self.dev_owed.get(&k).copied().unwrap_or(0.0) + units;
        let whole = owed.floor() as i64;
        let lava = engine::fluids::FLUIDS.now().kind("lava") == Some(k);
        let World { bodies, edits, water, sky, time, .. } = &mut self.world;
        let ok = whole <= 0 || water.pour_kind(&engine::world::Solid::at(bodies, edits, sky, *time), World::col(b), b.pos.z, whole, k);
        if !ok && must {
            return false;
        }
        let poured = if ok { whole.max(0) } else { 0 };
        if lava {
            water.erupted += poured;
        } else {
            *water.froze.entry(k).or_default() -= poured;
        }
        let rest = owed - poured as f64;
        if rest == 0.0 {
            self.dev_owed.remove(&k);
        } else {
            self.dev_owed.insert(k, rest);
        }
        ok
    }

    /// Each client the other players' beams firing this tick whose eye is within `REACH` and `net::SEE` of it
    /// (`ToClient::Beams`): when what it would be told differs from what it was last told (a beam started, turned,
    /// changed its power or stopped: then an empty list once), and once a second while any fire.
    pub(super) fn send_beams(&mut self) {
        let mut firing = Vec::new();
        for i in 0..self.clients.len() {
            let Some(b) = self.clients[i].beam else { continue };
            let Some(dev) = self.dev_in_hand(i) else { continue };
            if self.dev_waits(i) {
                continue;
            }
            let pos = self.clients[i].phys.pos;
            let eye = pos + phys::up(&self.world, pos) * phys::EYE;
            let tool = match dev {
                Dev::Laser => 0,
                Dev::Heat => 1,
            };
            firing.push(engine::net::Beam { id: self.clients[i].player.id, from: eye.to_array(), dir: b.dir.as_vec3().to_array(), tool, power: b.power });
        }
        let tick = self.tick;
        for c in &mut self.clients {
            let mut seen: Vec<engine::net::Beam> = firing.iter().filter(|b| b.id != c.player.id && c.near(DVec3::from_array(b.from), REACH + engine::net::SEE)).copied().collect();
            seen.truncate(engine::net::BEAMS_MAX);
            let refresh = !seen.is_empty() && tick >= c.beams_sent.1 + TICK_HZ as u64;
            // (the same within a tenth of a metre and a thousandth of a radian: a body's turning moves an eye a hair a tick)
            let same = |a: &engine::net::Beam, b: &engine::net::Beam| {
                (a.id, a.tool, a.power) == (b.id, b.tool, b.power)
                    && DVec3::from_array(a.from).distance(DVec3::from_array(b.from)) < 0.1
                    && glam::Vec3::from_array(a.dir).dot(glam::Vec3::from_array(b.dir)) > 0.999_999_5
            };
            let changed = seen.len() != c.beams_sent.0.len() || seen.iter().zip(&c.beams_sent.0).any(|(a, b)| !same(a, b));
            if changed || refresh {
                c.link.send(ToClient::Beams(seen.clone()));
                c.beams_sent = (seen, tick);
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
        // a bowl, not a needle (bugs/2026-12-04_18-46-20): within a ball of a second's blocks (`LASER_BOWL` at most),
        // the cells nearest a point backed off the hit toward the eye by half the ball's reach, so the hole widens
        // before it deepens; the tick's few nearest the hit itself bored a shaft from the eye at 20 m/s at 200x, out
        // of sight and reach in seconds. At 1x the point is a hair off the hit: the cell aimed at goes first.
        // (a ball of twice the cells: at the ground's face half of it is air)
        let r = ball_r(2.0 * (beam.power as f64 * LASER_RATE).max(n as f64)).min(LASER_BOWL);
        let p = w.block_centre(hit.at) - beam.dir * 0.5 * (r - 1.0);
        let mut cells: Vec<(f64, Block)> = ball(w, hit.at, r, |b| BLOCKS.solid(w.block(b))).into_iter().map(|b| (w.block_centre(b).distance_squared(p), b)).collect();
        cells.sort_by(|a, b| a.0.total_cmp(&b.0).then(key(a.1).cmp(&key(b.1))));
        let cells: Vec<Block> = cells.into_iter().map(|c| c.1).collect();
        let took = cells.len().min(n);
        for &b in &cells[..took] {
            self.world.set_block(b, AIR);
            self.dev_heat.remove(&b);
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
        let w = &self.world;
        let r = ball_r(joules / rock_melt());
        let cells = ball(w, hit.at, r, |b| BLOCKS.solid(w.block(b)));
        let mut j = joules;
        for b in cells {
            if j <= 0.0 || *left == 0 {
                break;
            }
            let m = self.world.block(b);
            let (_, _, melt) = engine::fluids::melt_of(m);
            let has = self.dev_heat.get(&b).copied().unwrap_or(0.0);
            // (a cell already past its melt, warmed by conduction, takes nothing)
            let put = j.min((melt - has).max(0.0));
            j -= put;
            let now = has + put;
            if !self.dev_heat.contains_key(&b) {
                self.heat_room();
            }
            if engine::fire::catches(m) > 0.0 {
                // what burns catches once hot (its heat over its own capacity), its heat spent on it
                self.dev_heat.insert(b, now);
                if now / cap_of(m) + engine::liquid::AMBIENT as f64 >= IGNITES && super::fire::breath(&self.world, &self.gas, b) >= engine::fire::MIN_O2 {
                    let (seed, tick) = (self.seed, self.tick);
                    self.burning.light(&mut self.world, b, seed, tick);
                    self.dev_heat.remove(&b);
                }
                continue;
            }
            if now < melt {
                self.dev_heat.insert(b, now);
                continue;
            }
            // (a melt with no room keeps the heat put in; it is tried again, an edit's work, so it counts)
            *left -= 1;
            if !self.melt_cell(b, m, changed) {
                self.dev_heat.insert(b, now);
            }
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
        for &b in &cells {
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
        // its steam seen over the whole ball the beam heats, every half second (the client's "steam" lasts 1.5 s), as
        // lava's boil is (bugs/2026-12-09_19-03-28: "barely steam": the one or two cells scooped a tick showed it)
        if self.tick.is_multiple_of(TICK_HZ as u64 / 2) {
            // (the water's top cells: steam rises off the surface, not out of the sea under it)
            let g = self.world.ground();
            let top: Vec<Block> = cells.into_iter().filter(|b| self.world.water.kind_in(&g, World::col(*b), b.pos.z + 1).is_none() && !BLOCKS.solid(self.world.block(Block { pos: b.pos + glam::IVec3::Z, ..*b }))).collect();
            drop(g);
            self.events.extend(top.into_iter().map(|at| Event::Boil { at, kind: engine::fluids::WATER }));
        }
        // (what the water ran short of is owed no more than a unit, as with none: else it grows a tick's worth a tick)
        (joules - took as f64 * j_unit).min(j_unit)
    }
}
