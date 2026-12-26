//! Server: animals sent to players, chat and the commands.
use super::*;


/// Seconds a meteorite is seen coming before it strikes (ADR 0230).
pub const METEOR_S: f64 = 5.0;
/// Seconds the planet destroyer is seen coming (ADR 0338): time for its dig on a worker (some 8 s on the 4 km
/// planet) and to watch it.
pub const DESTROYER_S: f64 = 30.0;
/// A forming crater's edits applied a tick (ADR 0338): the planet destroyer's 7 million in some 6 s, about as long
/// as a crater that size takes to open and its blanket to land.
pub const FORM_EDITS: usize = 15_000;
/// Kilograms of each gas an impact lets into the near gas at most, nearest first (ADR 0338: two tonnes of steam
/// filled its 20,000 cells; the rest of the steam goes into the air grid).
pub const NEAR_KG: f64 = 500.0;

/// A crater forming (ADR 0338): its strike, its dig, how many of its edits are in, whether its ejecta are thrown.
pub struct Forming {
    pub hit: Block,
    pub s: engine::impact::Strike,
    pub c: engine::impact::Crater,
    pub next: usize,
    pub thrown: bool,
    pub t0: Instant,
    /// The matter of the ejecta that struck it (ADR 0350), laid in its floor for the meteorite's iron and its crater
    /// not told in chat; None for a meteorite.
    pub block: Option<u16>,
    /// A scar's iron laid over ticks (ADR 0351): its heat, gas and dust were reckoned as it struck.
    pub scar: bool,
}

/// How many columns of a scar's pool are poured a tick (`pour_scars`): about 100 us each, its ground found and
/// poured.
const POUR_COLS: usize = 300;
/// The most melt, m3, laid in the tick its crater is formed (`lay_melt` finds up to two columns a m3 new).
const LAY_MELT: i64 = 300;

/// /meteor's size units, in metres (a plain number is metres).
pub(super) const SIZE_UNITS: &[(&str, f64)] = &[("km", 1000.0), ("cm", 0.01), ("mm", 0.001), ("m", 1.0)];
/// /meteor's speed units, in m/s (a plain number is m/s).
pub(super) const SPEED_UNITS: &[(&str, f64)] = &[("km/s", 1000.0), ("km/h", 1.0 / 3.6), ("m/s", 1.0)];

/// A number with one of `units` after it (no space, any case), in the base unit; a plain number as it is.
pub(super) fn with_unit(t: &str, units: &[(&str, f64)]) -> Option<f64> {
    let t = t.to_lowercase();
    if let Ok(v) = t.parse::<f64>() {
        return Some(v);
    }
    // (the longer units first in the lists: "km" before "m")
    units.iter().find_map(|&(u, k)| t.strip_suffix(u)?.parse::<f64>().ok().map(|v| v * k))
}

/// Gas let out by an impact into the near gas's queue, nearest first, up to `NEAR_KG` in all: the kg taken.
fn near_gas(list: impl Iterator<Item = (Block, usize, f64, f64)>, due: &mut Vec<(Block, usize, f64, f64)>) -> f64 {
    let mut left = NEAR_KG;
    for (b, sp, kg, t) in list {
        let k = kg.min(left);
        if k <= 0.0 {
            break;
        }
        due.push((b, sp, k, t));
        left -= k;
    }
    NEAR_KG - left
}
/// A sleep's hours pass as a time warp over about this many real seconds (the world goes on through the night: crops,
/// snow, the air; was a jump of the clock).
pub const SLEEP_S: f64 = 5.0;
/// Bodies `/body` makes at most at once (ADR 0227).
const MAX_BODIES: usize = 64;

/// How far from its crater's launch point a lava bomb has flown when it has cooled to scoria, m (`bombs_step`): a
/// flight of some 6 s. By distance, not age, so it needs no state of its own and is the same after a save.
pub const BOMB_COOL_M: f64 = 70.0;
/// Lava bombs in flight at most (`World::bombs`): a long eruption throws no more while this many fly.
pub const MAX_BOMBS: usize = 24;

/// A meteorite that met the ground whole goes on at this speed at most, m/s (ADR 0345 review: the rigid bodies'
/// solver holds a quarter block a substep, 8 substeps at most: some 120 m/s; a grazing rock at 100 m/s skidded on).
pub(crate) const REST_V: f64 = 40.0;
/// Ejecta flying longer than this (10 minutes of ticks) have left the body (ADR 0350).
const FLY_TICKS: u64 = 600 * TICK_HZ as u64;
/// Ejecta that come down in a liquid further than this from every player, m, are gone (ADR 0396). shortcut: one block of
/// matter each, and someone who goes there later finds no crater.
const SINK_M: f64 = 256.0;
/// At most this many flying ejecta meet the ground a tick; the rest wait a tick where they were (ADR 0350 review:
/// a cluster thrown together lands together, each a dig on the tick).
const MAX_CONTACTS: usize = 4;

/// Ejecta in the air or tumbling at most, about one great strike's (`THROWN`): on a small moon they fly and roll for minutes, and
/// those of six strikes took the solver twice a tick's time. What is over is not thrown.
const MAX_EJECTA: usize = 160;

/// How far over a gas planet's cloud tops /goto lets a player go, m.
const OVER_CLOUDS: f64 = 300.0;

impl Server {
    /// A block thrown (ejecta, a lava bomb) made a body of one block, moving as it was thrown: its id.
    pub(super) fn throw_body(&mut self, t: &engine::impact::Thrown) -> u32 {
        let (turn, _) = engine::rigid::cell_turn(&self.world, self.world.block_at(t.pos));
        let id = self.world.rigid.spawn(glam::IVec3::ONE, vec![t.block], t.pos, turn, true);
        if let Some(b) = self.world.rigid.list.iter_mut().find(|b| b.id == id) {
            (b.v, b.w) = (t.v, t.w);
        }
        id
    }

    /// A strike's ejecta thrown, at most `MAX_EJECTA` moving in all; the fast ones fly by gravity alone (`fly_ejecta`).
    /// Those that were thrown. shortcut: the blocks past the limit are gone, until a strike lays them down round itself.
    pub(super) fn throw_ejecta(&mut self, mut thrown: Vec<engine::impact::Thrown>) -> Vec<engine::impact::Thrown> {
        let moving = self.world.rigid.list.iter().filter(|b| !b.asleep && b.loose.is_none() && b.cells.len() == 1).count();
        let room = MAX_EJECTA.saturating_sub(moving);
        if thrown.len() > room {
            // (evenly out of all of them: a dig lists its bowl from one side to the other)
            thrown = (0..room).map(|k| thrown[k * thrown.len() / room].clone()).collect();
        }
        for t in &thrown {
            let id = self.throw_body(t);
            if t.v.length() > REST_V {
                self.flying.push((id, self.tick));
            }
        }
        thrown
    }

    /// The lava bombs among `rigid`'s bodies, after their step: one `BOMB_COOL_M` from the nearest crater's launch
    /// point (`World::bomb_from`) has cooled to scoria (an ordinary block of debris from then on, laid in the grid at
    /// rest); one at rest still hot nearer is gone into a splash of its melt (`World::splash`), or cools there when
    /// the splash finds no room. The count of those still flying, hot or cooled.
    pub(super) fn bombs_step(&mut self, rigid: &mut engine::rigid::Bodies) -> usize {
        let (hot, cold) = (BLOCKS.id("lava bomb"), BLOCKS.id("scoria"));
        let from: Vec<DVec3> = (0..self.world.bodies[0].craters().len()).filter_map(|k| self.world.bomb_from(k)).collect();
        let hot_ones: Vec<(u32, bool, DVec3)> = rigid.list.iter().filter(|b| b.cells.contains(&hot)).map(|b| (b.id, b.asleep, b.pos)).collect();
        let mut flying = 0;
        for &(id, rest, pos) in &hot_ones {
            // a vent's (`World::vent_bombs`) comes down in its own lava: it sinks there, and leaves neither a splash that runs nor a block
            if self.world.frame_at(pos) != 0 {
                if rest {
                    rigid.remove(id);
                } else {
                    flying += 1;
                }
                continue;
            }
            let cooled = from.iter().all(|f| f.distance(pos) >= BOMB_COOL_M);
            if !cooled && !rest {
                flying += 1;
                continue;
            }
            if !cooled && self.world.splash(self.world.block_at(pos)) {
                rigid.remove(id);
                continue;
            }
            if let Some(b) = rigid.list.iter_mut().find(|b| b.id == id) {
                b.cells.iter_mut().filter(|m| **m == hot).for_each(|m| *m = cold);
            }
            rigid.changed(id);
        }
        // and those cooled to scoria still in the air: `MAX_BOMBS` caps every bomb flying, not only the hot (an
        // eruption of minutes, ADR 0236 stage 4, threw 40 at once while the cooled ones flew on uncounted)
        flying + rigid.list.iter().filter(|b| !b.asleep && b.loose.is_none() && b.cells.iter().all(|&m| m == cold)).count()
    }

    /// A meteorite strikes cell `hit` flying along `dir` (ADR 0230): its crater dug (on a worker while it came in, if
    /// one was started: ADR 0338) and set forming (`form`), what stands in its blast killed, the impact told.
    /// `strikes`: its tick, which with its cell names its worker's dig (the review: two meteorites on one cell).
    /// A meteoroid meets cell `hit`, coming from the open cell `prev` (ADR 0345): one rule, `impact::contact`, from its
    /// strike and the cell's strength: a crater (`meteor_strike`; at the cell and tick it was foreseen at, `foreseen`,
    /// when it struck near it: its worker's dig), a pit crushed with the rock lodged in it, or the rock whole, going
    /// on as a body that bounces or comes to rest; the pit and the rock where it really met the ground.
    /// `block`: the matter of ejecta flying as a meteoroid (ADR 0350; nothing said in chat), None for a meteorite.
    pub(super) fn meteor_contact(&mut self, hit: Block, prev: Block, m: engine::impact::Meteoroid, foreseen: Option<(Block, u64)>, block: Option<u16>, changed: &mut Vec<(Block, u16)>) {
        let (s, dir) = m.strike(&self.world, hit);
        let p = self.world.block_centre(hit);
        let g = self.world.gravity(p).length().max(0.1);
        // (the open cell it came from: over the cell it met when it was already in it, a slow rock dropped there or a
        // corner its path's 5 cm steps clipped; the review)
        let mut prev = if prev == hit { Block { pos: hit.pos + glam::IVec3::Z, ..hit } } else { prev };
        for _ in 0..4 {
            if !BLOCKS.solid(self.world.block(prev)) {
                break;
            }
            prev.pos.z += 1;
        }
        // past the blocks' limit the land itself is reshaped (ADR 0351)
        let full = engine::impact::crater_full(&s, g, engine::impact::ground_strength(&self.world, hit));
        if full > engine::impact::MAX_DIAMETER {
            return self.meteor_scar(hit, dir, &s, full, block);
        }
        match engine::impact::contact(&s, g, engine::impact::ground_strength(&self.world, hit)) {
            engine::impact::Contact::Crater(_) => match foreseen {
                Some((at, due)) => {
                    let (s, dir) = m.strike(&self.world, at);
                    self.meteor_strike(at, dir, &s, due, block)
                }
                None => self.meteor_strike(hit, dir, &s, u64::MAX, block),
            },
            engine::impact::Contact::Pit(d) => {
                // the cells within the pit's radius of where it met the ground crushed (shortcut: to nothing, not to
                // gravel), at least the one it met; the rock lodged, nearly stopped
                let r = (d / 2.0).max(0.5);
                let k = r.ceil() as i32;
                let mut seen = std::collections::HashSet::new();
                for x in -k..=k {
                    for y in -k..=k {
                        for z in -k..=k {
                            let o = DVec3::new(x as f64, y as f64, z as f64);
                            let b = self.world.block_at(p + o);
                            if o.length() <= r && seen.insert(b) && BLOCKS.solid(self.world.block(b)) {
                                self.struck(b);
                                self.world.set_block(b, engine::blocks::AIR);
                                changed.push((b, engine::blocks::AIR));
                            }
                        }
                    }
                }
                self.meteor_rest(prev, m.v * 0.1, s.size, block);
                if block.is_some() || self.quiet_at(hit) {
                    return;
                }
                self.say(format!("a meteorite of {:.1} m at {:.0} m/s crushed a pit {d:.1} m across and lodged in it", s.size, s.speed));
            }
            engine::impact::Contact::Rest => {
                // (at most `REST_V`: the rigid bodies' solver holds a quarter block a substep; a grazing rock that met
                // the ground whole is slowed by it, as the solver's friction would)
                self.meteor_rest(prev, m.v.clamp_length_max(REST_V), s.size, block);
                if block.is_some() || self.quiet_at(hit) {
                    return;
                }
                self.say(format!("a meteorite of {:.1} m at {:.0} m/s met the ground whole", s.size, s.speed));
            }
        }
    }

    /// A strike too large for blocks: its crater (`meteor_crater`), and past the energy that would break the body, all of
    /// its surface melted (`melt_world`).
    pub(super) fn meteor_scar(&mut self, hit: Block, dir: DVec3, s: &engine::impact::Strike, diameter: f64, block: Option<u16>) {
        // past the energy that would break the body, all of its surface melts round the crater
        let whole = block.is_none() && self.melts_world(hit.body as usize, s);
        let diameter = if whole { diameter.min(0.3 * self.world.bodies[hit.body as usize].radius) } else { diameter };
        let up = (self.world.block_centre(hit) - self.world.bodies[hit.body as usize].centre).normalize();
        self.meteor_crater(hit, dir, s, diameter, block, whole);
        if whole {
            self.melt_world(hit, up, diameter / 2.0);
        }
    }

    /// A scar's `units` of boiled water on body `body`, booked: on Terra taken from the open sea's account into steam.
    /// The sea's account is Terra's alone (`atmos::totals`); another body's generated water is in no account, so its
    /// steam is booked nowhere (bug hunt S14). shortcut: no water account per body until another body's water is kept.
    pub(super) fn book_boiled(&mut self, body: usize, units: i64) {
        if body != 0 {
            return;
        }
        self.world.water.sea_extra -= units;
        self.book_steam(units);
    }
    /// `units` of stored water gone up as steam.
    pub(super) fn book_steam(&mut self, units: i64) {
        *self.world.water.vapour.entry(engine::fluids::WATER).or_default() += units;
    }

    /// A crater too wide for blocks (ADR 0351): the land itself reshaped, a scar `diameter` m across on the body's
    /// heights (`impact::scar`), told to every client; what stands in its blast dies; its bowl's ground is thrown
    /// (`impact::scar_ejecta`) before it is reshaped; its vaporised rock is lofted as dust; its heat boils the water
    /// there and melts rock, its glowing floor (`world::Melt`); the gas its rock gives off goes into the air, and the
    /// impactor's iron lies in its floor (`impact::scar_heat`). What was built in its bowl goes with its ground.
    fn meteor_crater(&mut self, hit: Block, dir: DVec3, s: &engine::impact::Strike, diameter: f64, block: Option<u16>, whole: bool) {
        let t0 = Instant::now();
        let body = hit.body as usize;
        let mid = self.world.block_centre(hit);
        let up = (mid - self.world.bodies[body].centre).normalize();
        // shortcut: its blanket kept within a quarter of the way round the body (a larger one flattened all of it)
        let diameter = diameter.min(self.world.bodies[body].radius * std::f64::consts::FRAC_PI_2 / 1.5);
        let radius = diameter / 2.0;
        let reach = radius * engine::impact::LETHAL;
        let dead: Vec<u32> = self.herds.all().filter(|a| a.p.pos.distance(mid) < reach).map(|a| a.id).collect();
        for id in dead {
            if let engine::herds::Struck::Killed { kind, at, fwd } = self.herds.strike(&self.world, id, u8::MAX, mid, self.herds.clock) {
                self.killed(id, kind, at, fwd);
            }
        }
        // what lies loose within that reach (stacks, debris; a build and a player's death pile stay) is buried with the land it reshapes: left,
        // it woke in the new rock and over the new bowl, all at once, and was thrown out at hundreds of m/s
        // (ADR 0369; bugs/2026-12-03_14-40-19: 1,605 stacks held the tick at half a second)
        let buried: Vec<u32> = self.world.rigid.list.iter().filter(|b| (b.loose.as_ref().is_some_and(|l| l.mark == 0) || b.debris) && b.pos.distance(mid) < reach).map(|b| b.id).collect();
        for id in buried {
            self.world.rigid.remove(id);
        }
        let seed = (self.seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.tick;
        // (none where all the ground melts (`whole`): they would only land in magma, and held the tick 20 ms and more)
        let thrown = if whole { Vec::new() } else { engine::impact::scar_ejecta(&self.world, hit, s, dir, radius, seed) };
        let scar = engine::impact::scar(up, diameter);
        let heat = engine::impact::scar_heat(&self.world, hit, s, radius, scar.depth, seed ^ 0x5CA7);
        self.world.add_scar(body, scar);
        self.world.follow_land(body, scar.dir, scar.reach());
        // what stood in the bowl goes with its ground
        self.burn_builds(hit, up, 0.0, radius);
        // the melt on its floor: the ground itself, cooling by the clock (`world::Melt`); none where the sea stands in it
        let dry = !self.world.bodies[body].gas && self.world.bodies[body].water_at(hit.face, hit.pos.x, hit.pos.y).is_none();
        let sheet = if dry && heat.melt_m3 >= 1.0 { engine::impact::pool_radius(&scar, heat.melt_m3) } else { 0.0 };
        if sheet > 0.0 {
            let m = engine::world::Melt::sheet(up, sheet, self.world.time);
            self.lay_melt_sheet(body, m);
        }
        // whoever stands where the rim rose stands on it (the review; shortcut: bodies, stacks and items there stay
        // where they were, in the new ground)
        for c in self.clients.iter_mut().filter(|c| self.world.frame_at(c.phys.pos) == body && c.phys.pos.distance(mid) < 3.0 * radius + 64.0) {
            engine::phys::onto_ground(&self.world, &mut c.phys);
            c.player.pos = c.phys.pos.to_array();
        }
        let lens = engine::impact::scar_lens(&self.world, body, up, heat.iron_m3, BLOCKS.id(engine::impact::IMPACTOR));
        let iron = lens.len();
        if !lens.is_empty() {
            let c = engine::impact::Crater { edits: lens, ..Default::default() };
            self.forming.push(Forming { hit, s: *s, c, next: 0, thrown: true, t0, block, scar: true });
        }
        // the steam and the gas near it as far as the near gas takes them, all of the gas into the body's air; the water
        // boiled taken from the open water's account as `boil` takes it from its cells (the review: the ledger)
        let floor = self.world.air_over_ground(body, up);
        let wr = engine::fluids::FLUIDS.now().get(engine::fluids::WATER).clone();
        let kg_unit = wr.density as f64 / engine::liquid::U as f64;
        let units = (heat.steam_kg / kg_unit).round() as i64;
        let mut heat = heat;
        heat.steam_kg = units as f64 * kg_unit;
        self.book_boiled(body, units);
        let tb = wr.boil.as_ref().map_or(100.0, |b| b.at as f64) + 273.15;
        let near_steam = near_gas(std::iter::once((floor, engine::gas::H2O, heat.steam_kg, tb)), &mut self.gas_due);
        near_gas(heat.gas.iter().map(|&(sp, kg)| (floor, sp, kg, engine::impact::GAS_K)), &mut self.gas_due);
        for &(sp, kg) in heat.gas.iter().filter(|g| g.0 < 4) {
            if let Some(a) = self.atmos_mut(body) {
                a.add(sp, kg);
            }
        }
        for c in &mut self.clients {
            c.link.send(ToClient::Scars(vec![(hit.body, scar)]));
        }
        let thrown = self.throw_ejecta(thrown);
        self.events.push(Event::Impact { at: hit, radius: radius as f32, joules: engine::impact::energy(s) as f32 });
        self.loft(hit.body, up, heat.dust, heat.steam_kg - near_steam, s, radius);
        if block.is_none() {
            self.say(format!(
                "meteorite struck: the land reshaped, a crater {:.0} m across, {:.0} m deep (past the blocks' {:.0} m); {} blocks thrown; {} of {} in its floor; {:.0} m\u{b3} of melt, glowing {:.0} m across; {:.2e} kg of water boiled, {:.2e} kg of gas, {:.2e} kg of dust into the air ({:.0} ms)",
                diameter,
                scar.depth,
                engine::impact::MAX_DIAMETER,
                thrown.len(),
                iron,
                engine::impact::IMPACTOR,
                heat.melt_m3,
                2.0 * sheet,
                heat.steam_kg,
                heat.gas.iter().map(|g| g.1).sum::<f64>().abs(),
                heat.dust,
                t0.elapsed().as_secs_f64() * 1000.0
            ));
        }
    }

    /// Ejecta faster than the solver holds (`flying`) fly a tick by gravity alone, swept for what they meet as a
    /// meteoroid is (ADR 0350): past orbital speed round the body, past escape speed off it (gone after `FLY_TICKS`);
    /// where one meets something the contact rule decides, as for a meteorite of its matter 1 m across.
    pub(super) fn fly_ejecta(&mut self, changed: &mut Vec<(Block, u16)>) {
        if self.flying.is_empty() {
            return;
        }
        let dt = 1.0 / TICK_HZ;
        let (tick, world) = (self.tick, &mut self.world);
        let (mut met, mut lost) = (Vec::new(), Vec::new());
        self.flying.retain(|&(id, since)| {
            let Some(i) = world.rigid.list.iter().position(|b| b.id == id) else { return false };
            let mut m = engine::impact::Meteoroid { p: world.rigid.list[i].pos, v: world.rigid.list[i].v, size: engine::impact::block_size() };
            let hit = m.step(world, dt);
            if hit.is_some() && met.len() >= MAX_CONTACTS {
                return true;
            }
            let b = &mut world.rigid.list[i];
            (b.pos, b.v) = (m.p, m.v);
            b.rot = (glam::DQuat::from_scaled_axis(b.w * dt) * b.rot).normalize();
            (b.asleep, b.idle) = (false, 0.0);
            match hit {
                Some((h, prev)) => {
                    met.push((id, b.cells[0], h, prev, m));
                    false
                }
                None if tick.saturating_sub(since) > FLY_TICKS => {
                    lost.push(id);
                    false
                }
                None => true,
            }
        });
        for id in lost {
            self.world.rigid.remove(id);
        }
        for (id, block, hit, prev, m) in met {
            self.world.rigid.remove(id);
            // in water far from everyone it sinks unseen (ADR 0396: each woke the sea or a whole lake for a minute and more)
            let at = self.world.block_centre(prev);
            if self.world.fluid_surface(at).is_some() && self.clients.iter().all(|c| c.phys.pos.distance(at) > SINK_M) {
                continue;
            }
            self.meteor_contact(hit, prev, m, None, Some(block), changed);
        }
    }

    /// The meteorite whole as a body of iron-nickel (ADR 0345), its middle at cell `at`'s, moving at `v`: the rigid
    /// bodies' solver bounces it and lays it at rest. shortcut: a cube of its size, at most 4 blocks a side, raised by
    /// half its size over the cell; a cube of 2 or more may still reach into a slope's cells beside it (the solver
    /// parts them).
    fn meteor_rest(&mut self, at: Block, v: DVec3, size: f64, block: Option<u16>) {
        let n = size.round().clamp(1.0, 4.0) as i32;
        let pos = self.world.block_centre(at) + engine::phys::up(&self.world, self.world.block_centre(at)) * ((n - 1) as f64 / 2.0);
        let (turn, _) = engine::rigid::cell_turn(&self.world, at);
        let m = block.unwrap_or(BLOCKS.id(engine::impact::IMPACTOR));
        let id = self.world.rigid.spawn(glam::IVec3::splat(n), vec![m; (n * n * n) as usize], pos, turn, true);
        if let Some(b) = self.world.rigid.list.iter_mut().find(|b| b.id == id) {
            b.v = v;
        }
    }

    pub(super) fn meteor_strike(&mut self, hit: Block, dir: DVec3, s: &engine::impact::Strike, strikes: u64, block: Option<u16>) {
        let t0 = Instant::now();
        let mut c = match self.digs.iter().position(|d| d.0 == (hit, strikes)) {
            Some(k) => {
                let (_, job) = self.digs.swap_remove(k);
                let Ok(c) = job.join() else {
                    return self.say("the meteorite burnt up: its crater's dig failed".to_string());
                };
                let waited = t0.elapsed().as_secs_f64() * 1000.0;
                if waited > 50.0 {
                    self.say(format!("(the crater's dig was {waited:.0} ms late)"));
                }
                c
            }
            None => {
                // (a block's own crater: its matter in its floor, nothing thrown)
                let seed = (self.seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ self.tick;
                match block {
                    Some(k) => engine::impact::dig_with(&self.world, hit, s, dir, seed, k, 0),
                    // (a shower's, on a world without air: nothing thrown, which would fly far there and come down on somebody's base)
                    None if hit.body != 0 && self.quiet_at(hit) => engine::impact::dig_with(&self.world, hit, s, dir, seed, BLOCKS.id(engine::impact::IMPACTOR), 0),
                    None => engine::impact::dig(&self.world, hit, s, dir, seed),
                }
            }
        };
        // a meteorite's rarer find ([draft] the meteorite falls): a third of them leave a lump of taenite in the floor
        if block.is_none() {
            let seed = (self.seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ hit.pos.x as u64 ^ (hit.pos.y as u64) << 20 ^ (hit.pos.z as u64) << 40;
            engine::meteorites::rare(&mut c.edits, BLOCKS.id(engine::impact::IMPACTOR), BLOCKS.id("taenite"), seed);
        }
        // what stands in the blast dies (bugs/2026-11-30_19-28-58)
        let mid = self.world.block_centre(hit);
        let reach = c.radius * engine::impact::LETHAL;
        let dead: Vec<u32> = self.herds.all().filter(|a| a.p.pos.distance(mid) < reach).map(|a| a.id).collect();
        for id in dead {
            if let engine::herds::Struck::Killed { kind, at, fwd } = self.herds.strike(&self.world, id, u8::MAX, mid, self.herds.clock) {
                self.killed(id, kind, at, fwd);
            }
        }
        if block.is_none() && self.world.rows.get(hit.body as usize).is_some_and(|r| engine::strikes::row(&r.name).is_some()) {
            let told = self.warned.iter().find(|w| w.0 == hit).map(|w| w.2.clone()).or_else(|| self.quiet_at(hit).then(Vec::new));
            self.struck_near(hit.body as usize, mid, c.radius, told.as_deref());
        }
        self.events.push(Event::Impact { at: hit, radius: c.radius as f32, joules: engine::impact::energy(s) as f32 });
        // its dust goes up as it strikes, not once its crater has formed (ADR 0339)
        let up = (mid - self.world.bodies[hit.body as usize].centre).normalize();
        self.loft(hit.body, up, c.dust, 0.0, s, c.radius);
        self.forming.push(Forming { hit, s: *s, c, next: 0, thrown: false, t0, block, scar: false });
    }

    /// A pool (`scar_pool`, the middle first) for `pour_scars`, and its m3. Its middle is put in again with nothing to pour,
    /// to come last: the pool is laid at rest from there (its edge is columns with dry ones between).
    fn pour_later(&mut self, pool: Vec<(Block, i64)>) -> i64 {
        self.pouring.extend(pool.first().map(|p| (p.0, 0)));
        self.pouring.extend(pool.iter().rev());
        pool.iter().map(|p| p.1).sum()
    }

    /// A scar's melt (ADR 0351): `POUR_COLS` of its columns a tick, the middle first (`pouring` holds them last first).
    /// shortcut: a save made while it pours keeps what was poured, not what was still to pour.
    pub(super) fn pour_scars(&mut self) {
        // (once its iron is laid: laid under lava, each tick's 15,000 edits had its stored columns' gaps found again,
        // 100-280 ms a tick; on the dry floor they are passed)
        if self.forming.iter().any(|f| f.scar) {
            return;
        }
        for _ in 0..POUR_COLS {
            let Some((col, m3)) = self.pouring.pop() else { return };
            let at = engine::impact::pour_column(&self.world, col);
            if m3 > 0 {
                self.world.pour_melt(at, m3);
            } else {
                // all of it poured: the pool laid at rest (ADR 0390)
                self.world.settle_at(at);
            }
        }
    }

    /// The craters forming (ADR 0338): `FORM_EDITS` of their edits a tick, the bowl's from its middle out and then
    /// the blanket's from the rim out, its ejecta thrown once the bowl is open; once all are in (`formed`), its heat,
    /// gas and dust. A crater of `FORM_EDITS` edits or fewer forms in the tick it strikes.
    pub(super) fn form(&mut self, changed: &mut Vec<(Block, u16)>) {
        let mut k = 0;
        while k < self.forming.len() {
            let f = &mut self.forming[k];
            let end = (f.next + FORM_EDITS).min(f.c.edits.len());
            let (start, throw) = (f.next, !f.thrown && end >= f.c.bowl);
            f.next = end;
            f.thrown |= throw;
            let thrown = if throw { std::mem::take(&mut f.c.thrown) } else { Vec::new() };
            for n in start..end {
                let (b, m) = self.forming[k].c.edits[n];
                if m == engine::blocks::AIR {
                    self.struck(b);
                }
                self.world.set_block(b, m);
                changed.push((b, m));
            }
            let thrown = self.throw_ejecta(thrown);
            // (the count of what was thrown kept for the chat; later ticks' empty lists left out)
            if throw {
                self.forming[k].c.thrown = thrown;
            }
            if self.forming[k].next < self.forming[k].c.edits.len() {
                k += 1;
                continue;
            }
            let f = self.forming.swap_remove(k);
            self.formed(f);
        }
    }

    /// A crater's edits are all in (`form`): its heat, gas and dust.
    fn formed(&mut self, f: Forming) {
        let Forming { hit, s, c, t0, block, scar, .. } = f;
        if scar {
            return;
        }
        // its melt poured in the floor over the hit's column (bugs/2026-11-30_19-04-25): up out of what lies there,
        // down to the first floor, a few layers at most (the review: bounded as `lay` is)
        let mut at = hit;
        let layers = self.world.bodies[hit.body as usize].layers;
        while at.pos.z + 1 < layers && at.pos.z < hit.pos.z + 4 && BLOCKS.solid(self.world.block(at)) {
            at.pos.z += 1;
        }
        let lowest = (at.pos.z - c.depth.ceil() as i32 - 4).max(0);
        while at.pos.z > lowest && !BLOCKS.solid(self.world.block(Block { pos: at.pos - glam::IVec3::Z, ..at })) {
            at.pos.z -= 1;
        }
        // (the column's water learns its new floor first: poured into its old gaps the melt was lost)
        self.world.regap(at);
        // the heat boils the bowl's water first, the rest melts rock (ADR 0332); the steam, and the gas the shock drove
        // off, go into the near gas up to `NEAR_KG` each, nearest first (ADR 0338: a lake's tonnes of steam filled its
        // cells' cap); the rest of the steam goes up into the air grid, as the dust does
        let heat = engine::impact::heat(&s);
        let (steam, used) = engine::impact::boil(&mut self.world, hit, &c, heat);
        let tb = engine::fluids::FLUIDS.now().get(engine::fluids::WATER).boil.as_ref().map_or(100.0, |b| b.at as f64) + 273.15;
        let steam_kg: f64 = steam.iter().map(|s| s.1).sum();
        let near_steam = near_gas(steam.iter().map(|&(b, kg)| (b, engine::gas::H2O, kg, tb)), &mut self.gas_due);
        let gas_kg: f64 = c.gas.iter().map(|g| g.2).sum();
        near_gas(c.gas.iter().map(|&(b, sp, kg)| (b, sp, kg, engine::impact::GAS_K)), &mut self.gas_due);
        // and all of its gas into the body's whole air for good (ADR 0335): the near gas gives its cells back to the
        // air at rest
        for &(b, sp, kg) in c.gas.iter().filter(|g| g.1 < 4) {
            if let Some(a) = self.atmos_mut(b.body as usize) {
                a.add(sp, kg);
            }
        }
        let up = (self.world.block_centre(hit) - self.world.bodies[hit.body as usize].centre).normalize();
        self.loft(hit.body, up, 0.0, steam_kg - near_steam, &s, c.radius);
        // at most what the bowl holds, half a paraboloid's cylinder (the review: 6 m at 20 km/s melts 11,500 m³)
        let bowl = std::f64::consts::PI / 2.0 * c.radius * c.radius * c.depth;
        let melt = engine::impact::melt(heat - used).min(bowl).round() as i64;
        let gas = self.world.bodies[hit.body as usize].gas;
        // laid at once as the pool it ends as (ADR 0390: as a heap on the middle it flowed for minutes), a large one over
        // ticks as a scar's (`pour_scars`); poured where that cannot be told (it would run over the rim, or water is left in
        // the bowl)
        let poured = if gas || melt <= 0 {
            0
        } else if melt > LAY_MELT {
            let pool = engine::impact::scar_pool(&self.world, hit.body as usize, &engine::world::Scar { dir: up, radius: c.radius, depth: c.depth, rim: 0.0 }, melt as f64);
            self.pour_later(pool)
        } else if self.world.lay_melt(at, melt, c.radius) || self.world.pour_melt(at, melt) {
            melt
        } else {
            0
        };
        if block.is_some() || self.quiet_at(hit) {
            return;
        }
        self.say(format!(
            "meteorite struck: a crater {:.0} m across, {:.0} m deep; {} blocks dug, {} thrown ({} flying by gravity), {} laid as the rim; {} of {} in its floor, {} m\u{b3} of melt; {:.0} kg of water boiled, {} blocks gone to {:.0} kg of gas, {} vaporised, {:.2e} kg of dust into the air ({:.0} ms)",
            c.radius * 2.0,
            c.depth,
            c.dug,
            c.thrown.len(),
            c.thrown.iter().filter(|t| t.v.length() > REST_V).count(),
            c.laid,
            c.impactor,
            engine::impact::IMPACTOR,
            poured,
            steam_kg,
            c.gassed,
            gas_kg.abs(),
            c.vaporised,
            c.dust,
            t0.elapsed().as_secs_f64() * 1000.0
        ));
    }

    /// An impact's dust and the steam the near gas does not take, into body `body`'s air grid over unit direction
    /// `up` (ADR 0338, 0339), as far as strike `s`'s plume throws them on its body (ADR 0346: `impact::plume`), the
    /// wind taking them on from there.
    fn loft(&mut self, body: u16, up: DVec3, dust: f64, vapour: f64, s: &engine::impact::Strike, radius: f64) {
        let (g, r) = (self.world.surface_g(body as usize), self.world.bodies[body as usize].radius);
        // (only Terra has an air grid; elsewhere they are gone)
        if let (0, Some(w)) = (body, self.weather.as_mut()) {
            for (share, reach) in engine::impact::plume(s, g, r, radius) {
                if share > 0.0 {
                    w.loft_dust(up, dust * share, reach);
                    w.loft_vapour(up, vapour * share, reach);
                }
            }
        }
    }

    /// Each client's animal deltas (ADR 0083): those within `SEE` new to it, moved over 2 cm, doing
    /// something else or hurt otherwise (ADR 0229), and the ids it no longer sees.
    pub(super) fn send_animals(&mut self, age: u64) {
        let herds = &self.herds;
        let world = &self.world;
        // (the awake ones listed once: every client walked every site ever met)
        let awake: Vec<_> = herds.awake_animals(age).collect();
        let people = self.people_seen();
        for c in &mut self.clients {
            // (the herds are Terra's: the player there, or its watch point there)
            let me = c.phys.pos;
            let on = world.frame_at(me) == 0;
            let watch = c.watching().filter(|w| world.frame_at(*w) == 0);
            let mut seen = Vec::new();
            let mut here: engine::world::FxMap<u32, ()> = Default::default();
            for a in awake.iter().filter(|a| (on && (a.p.pos - me).length() < engine::net::SEE) || watch.is_some_and(|w| (a.p.pos - w).length() < engine::net::SEE)) {
                here.insert(a.id, ());
                let v = engine::net::Animal { id: a.id, kind: a.kind, pos: a.p.pos.to_array(), fwd: a.p.fwd.as_vec3().to_array(), act: herds.act(a), call: a.call, hurt: engine::net::hurt_share(herds.wounds.get(&a.id).map_or(0, |w| w.taken), herds.kinds[a.kind as usize].health) };
                let old = c.animals.get(&a.id);
                if old.is_none_or(|o| o.act != v.act || o.call != v.call || o.hurt != v.hurt || (DVec3::from_array(o.pos) - a.p.pos).length() > 0.02) {
                    c.animals.insert(a.id, v);
                    seen.push(v);
                }
            }
            for v in people.iter().filter(|v| { let p = DVec3::from_array(v.pos); on && (p - me).length() < engine::net::SEE || watch.is_some_and(|w| (p - w).length() < engine::net::SEE) }) {
                here.insert(v.id, ());
                let old = c.animals.get(&v.id);
                if old.is_none_or(|o| o.act != v.act || o.fwd != v.fwd || (DVec3::from_array(o.pos) - DVec3::from_array(v.pos)).length() > 0.02) {
                    c.animals.insert(v.id, *v);
                    seen.push(*v);
                }
            }
            let mut gone: Vec<u32> = c.animals.keys().copied().filter(|id| !here.contains_key(id)).collect();
            gone.sort_unstable();
            for id in &gone {
                c.animals.remove(id);
            }
            if !seen.is_empty() || !gone.is_empty() {
                c.link.send(ToClient::Animals { seen, gone });
            }
        }
    }

    /// Whether player `id` lies on a bed.
    fn lies(&self, id: u32) -> bool {
        self.clients.iter().find(|c| c.player.id == id).and_then(|c| c.seat).is_some_and(|s| BLOCKS.get(self.world.block(self.world.block_at(s.0))).is_some_and(|d| d.lie))
    }

    /// The sleep asked for (`/sleep`), counted: how many say yes, of how many, and its hours; None with none asked for, or as it begins, once more
    /// than half say yes. Spectators, the dead and those whose game still loads (`falls_told`) have no say. Counted every tick too, so one who
    /// leaves or dies holds nobody up.
    pub(super) fn count_sleep(&mut self) -> Option<(usize, usize, u32)> {
        if self.sleep_vote.is_empty() {
            return None;
        }
        let mut vote = std::mem::take(&mut self.sleep_vote);
        let plays = |c: &Client| !c.spectator && c.vitals.dead.is_none();
        // (who asked and has left the bed is out of it)
        vote.retain(|v| self.clients.iter().any(|c| c.player.id == v.0 && plays(c)) && (!v.2 || self.lies(v.0)));
        let h = vote.iter().filter(|v| v.2).map(|v| v.1).min()?;
        // (a yes to fewer hours is none to more)
        vote.retain(|v| v.1 >= h);
        let of = self.clients.iter().filter(|c| plays(c) && (c.falls_told || vote.iter().any(|v| v.0 == c.player.id))).count();
        if vote.len() * 2 <= of {
            let n = vote.len();
            self.sleep_vote = vote;
            return Some((n, of, h));
        }
        // the hours as a time warp over SLEEP_S (the tick lands it on the hour and says so), so the crops,
        // the snow and the air go on through the night
        let span = (h as f64 / 24.0 * sky::DAY * TICK_HZ).round() as u64;
        let back = self.sleeping.map_or(self.warp, |s| s.2);
        self.sleeping = Some((self.tick0.wrapping_add(self.tick).wrapping_add(span), h, back));
        self.warp = ((span as f64 / (SLEEP_S * TICK_HZ)).ceil() as u64).clamp(1, MAX_WARP);
        // (to everybody: it takes the question off their screens)
        self.say(format!("sleeping {h} hours"));
        None
    }

    /// Puts player `i` at `p` looking along `look` (in the tangent plane there), at rest.
    pub(super) fn put(&mut self, i: usize, p: DVec3, look: DVec3) {
        let c = &mut self.clients[i];
        c.phys = phys::Player::at(p, phys::tangent(look, phys::up(&self.world, p), DVec3::X));
        (c.input, c.credit, c.was) = (None, 0, DVec3::ZERO);
        c.queue.clear();
        (c.seat, c.rides) = (None, false);
        // (at once: another who sits down aboard this tick has all in a berth held there, `hold_berths`)
        if c.berth.take().is_some() {
            c.link.send(ToClient::Helm(None));
            c.link.send(ToClient::Berth(None));
        }
        (c.player.pos, c.player.fwd) = (p.to_array(), c.phys.fwd.as_vec3().to_array());
    }

    /// `/goto europa sea`: player i, whom `/goto` would set down at `p`, into the water under the ice there; the answer.
    pub(super) fn goto_sea(&mut self, i: usize, b: usize, p: DVec3, look: DVec3) -> String {
        let at = &self.world.bodies[b];
        if !self.clients[i].creative && !self.clients[i].spectator {
            return format!("going into the sea is creative's: /goto {} lands on its thinnest ice, dig or melt a hole there", at.name.to_lowercase());
        }
        let d = (p - at.centre).normalize();
        let Some((level, floor)) = at.sea_under().zip(at.sea_floor(d)) else { return format!("no sea under this place on {}", at.name) };
        let (down, line) = (at.centre + d * (level - (floor * 0.5).max(4.0)), format!("in the sea under {}'s ice", at.name));
        self.put(i, down, look);
        line
    }

    /// `/goto <friend>` (creative's): client i beside the player of that name, aboard the ship they are in; the answer. None: nobody of that name plays.
    fn goto_friend(&mut self, i: usize, name: &str) -> Option<String> {
        let k = self.clients.iter().position(|c| c.player.name.eq_ignore_ascii_case(name))?;
        let (me, to) = (&self.clients[i], &self.clients[k]);
        let name = to.player.name.clone();
        if k == i {
            return Some("that is you".into());
        }
        if !me.creative && !me.spectator {
            return Some("going to a friend is creative's: /playmode creative first".into());
        }
        if to.vitals.dead.is_some() {
            return Some(format!("{name} is dead: wait until they are back"));
        }
        let (at, look) = (to.phys.pos, to.phys.fwd);
        let sits = to.seat.is_some();
        // (one who looks on may be in the rock: over it then)
        let at = if !sits && phys::blocked(&self.world, at) { phys::open_ground(&self.world, at).unwrap_or(at) } else { at };
        self.goto_off(i);
        self.put(i, at, look);
        // (one in a seat has the place taken: beside it, as one who gets up)
        if sits {
            self.stand_by(i, at);
            self.clients[i].phys.fwd = phys::tangent(look, phys::up(&self.world, self.clients[i].phys.pos), DVec3::X);
        } else if let Some(p) = self.next_to(at, look) {
            self.put(i, p, at - p);
        }
        Some(format!("gone to {name}"))
    }

    /// A place to stand next to one whose feet are at `at` and who looks along `look`: at their side first, on a floor if they are on one, with
    /// nothing between. In their own place they would only see the inside of each other's head, and aboard a ship nothing shoves them apart.
    pub(super) fn next_to(&self, at: DVec3, look: DVec3) -> Option<DVec3> {
        let up = phys::up(&self.world, at);
        let ahead = phys::tangent(look, up, DVec3::X);
        let floor = |p: DVec3| phys::blocked(&self.world, p - up * 0.6);
        let free = |to: DVec3| (1..=4).all(|k| !phys::blocked(&self.world, at + (to - at) * (k as f64 / 4.0)));
        let spots = [1.5, 1.0].into_iter().flat_map(|r| [2, -2, 1, -1, 0, 3, -3, 4].map(|k| at + glam::DQuat::from_axis_angle(up, k as f64 * std::f64::consts::FRAC_PI_4) * ahead * r + up * 0.05));
        // (and aboard a ship not over its edge, one in a jump there has no floor under them: it would go on without who came)
        let within = |p: DVec3| self.world.rigid.deck(at).is_none_or(|b| b.aboard(b.to_local(p)));
        spots.into_iter().find(|p| free(*p) && within(*p) && (floor(*p) || !floor(at)))
    }

    /// Where /goto takes a player (ADR 0023): Terra's spawn, another body (Luna) where the sun is 45 degrees up,
    /// or a spot in space SUN_VIEW sun radii from the sun's centre with the sun on its horizon; and the way to look.
    /// A body is named by its row in `data/bodies.toml` (Terra or planet, Luna or moon).
    pub(super) fn goto(&self, to: &str) -> Option<(DVec3, DVec3)> {
        let w = &self.world;
        match to {
            "sun" => {
                let (sun, planet) = (w.sky.sun(w.time), w.sky.planet(w.time).centre);
                // beside the sun as seen from the planet: up there is away from the planet, the sun level
                let side = (planet - sun).normalize().cross(DVec3::Z).normalize();
                let x = sun + side * self.world.sky.sun_radius * SUN_VIEW;
                let (pos, f) = w.locate(x);
                Some((pos, w.pose(f, w.time).rot.inverse() * (sun - x)))
            }
            _ => match w.find(to).filter(|&i| i < w.bodies.len())? {
                // (the spawn as `spawn` gives it: on top of what was built there)
                0 => Some((self.spawn(), w.bodies[0].spawn.any_orthonormal_vector())),
                // the day side, the sun 45 degrees up: an airless night is black (on a gas body, its cloud tops:
                // `Body::height`, step 6a)
                i => {
                    let p = w.pose(i, w.time);
                    let s = (p.rot.inverse() * (w.sky.sun(w.time) - p.centre)).normalize();
                    // (where noon melts lead, Mercury: early morning, the sun 3 degrees up on the side coming into it)
                    let up: f64 = if !w.bodies[i].air && engine::power::sun_at(w, i, w.time).1 > HOT_SUN { 3f64.to_radians() } else { std::f64::consts::FRAC_PI_4 };
                    let side = if up < 0.5 { s.cross(DVec3::Z).normalize_or(s.any_orthonormal_vector()) } else { s.any_orthonormal_vector() };
                    let d = (s * up.sin() + side * up.cos()).normalize();
                    // (over a sea under ice: the broken ground nearest to it, the thinnest ice, the way in)
                    let d = w.bodies[i].broken_ice().iter().copied().max_by(|a, b| a.dot(d).total_cmp(&b.dot(d))).unwrap_or(d);
                    // (into a gas planet's air from over its clouds: time to look at them)
                    let over = if w.rows[i].deep.is_some() { d * OVER_CLOUDS } else { DVec3::ZERO };
                    let at = w.bodies[i].stand_point(d) + over;
                    // (on top of a boulder or an ice spire that stands there, not in it)
                    let at = if w.bodies[i].gen >= engine::world::LANDMARKS && phys::blocked(w, at) { phys::open_ground(w, at).unwrap_or(at) } else { at };
                    Some((at, s))
                }
            },
        }
    }

    /// Sets the world's clock to world time t (`/time`, `/sleep`); the next tick shows it. The time set.
    pub(super) fn set_clock(&mut self, t: f64) -> f64 {
        // a time before this session's start wraps the tick counter
        // (half `T_MAX` at most: the clock runs on from there for years of the fastest warp)
        let ticks = (t.min(engine::bodies::T_MAX / 2.0) * TICK_HZ).round() as u64;
        self.tick0 = ticks.wrapping_sub(self.tick);
        self.world.time = ticks as f64 / TICK_HZ;
        // a clock set wakes a sleep, the warp before it back (the review: set back, it warped on to its old end)
        if let Some((_, _, back)) = self.sleeping.take() {
            self.warp = back;
        }
        self.world.time
    }

    /// A card on everyone's screen.
    pub(super) fn announce(&self, n: engine::notice::Notice) {
        self.clients.iter().for_each(|c| c.tell(n.clone()));
    }

    /// One line to everyone's chat: a player's words, or who comes, goes, sleeps or dies. News of the world is a card (`announce`).
    pub(super) fn say(&self, line: String) {
        for c in &self.clients {
            c.link.send(ToClient::Chat(line.clone()));
        }
    }

    /// A meteoroid sent to strike cell `hit` (ADR 0230, 0343), coming along `-flat` at strike `s`'s angle: flown back
    /// `secs` from the strike it is aimed to make, forward again to foresee where and when it strikes; its crater's dig
    /// started on a worker if too big for a tick, and its flight told (`Event::Meteoroid`). `/meteor`'s, and a fall's
    /// that comes by itself (`sky_falls`).
    pub(super) fn launch_meteor(&mut self, hit: Block, flat: DVec3, s: engine::impact::Strike, secs: f64) -> Result<(Block, engine::impact::Strike, engine::impact::Contact, f64, f64), &'static str> {
        let world = &self.world;
        let a = s.angle.to_radians();
        let up_hit = phys::up(world, world.block_centre(hit));
        let dir = (-up_hit * a.sin() - flat * a.cos()).normalize();
        // a real body on a real path (ADR 0343): flown back from the strike it is aimed to make, then
        // forward as each tick will fly it, to foresee where and when it strikes
        let dt = 1.0 / TICK_HZ;
        let m = engine::impact::Meteoroid::aimed(world, world.block_centre(hit), dir * s.speed, s.size, secs, dt);
        // (a minute over: a small one sinks through a deep sea at some m/s)
        let Some((ticks, hit, v)) = m.predict(world, dt, ((secs + 60.0) * TICK_HZ) as usize) else {
            return Err("it would miss the ground");
        };
        let (s, dir) = engine::impact::Meteoroid { v, ..m }.strike(world, hit);
        // (the command is heard before this tick's meteoroids fly, so its first tick of flight is this one: it
        // strikes on the tick `ticks - 1` on, and the client, told at the tick's end, sees it after that first)
        let secs = (ticks - 1) as f64 / TICK_HZ;
        let g = world.gravity(world.block_centre(hit)).length();
        let strikes = self.tick + ticks as u64 - 1;
        // a crater too big to dig in a tick is dug on a worker while it comes in, from a copy of the ground
        // round it (ADR 0338)
        // (by the one rule it meets the ground with, ADR 0345)
        let met = engine::impact::contact(&s, g.max(0.1), engine::impact::ground_strength(world, hit));
        // (past the blocks' limit nothing is dug: the land is reshaped when it strikes, ADR 0351)
        let full = engine::impact::crater_full(&s, g.max(0.1), engine::impact::ground_strength(world, hit));
        let wide = match met {
            engine::impact::Contact::Crater(d) if full <= engine::impact::MAX_DIAMETER => d,
            _ => 0.0,
        };
        if wide > engine::impact::ONE_TICK {
            let view = world.view_near(hit, wide * 2.0 + 64.0);
            let seed = (self.seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ strikes;
            let job = std::thread::spawn(move || {
                // (on a pool of its own, two cores left: the air's step, tiles and meshing share the global one)
                let n = std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(2).max(1);
                let dig = || {
                    let mut c = engine::impact::dig(&view, hit, &s, dir, seed);
                    c.in_order(&view, hit);
                    c
                };
                match rayon::ThreadPoolBuilder::new().num_threads(n).build() {
                    Ok(pool) => pool.install(dig),
                    Err(_) => dig(),
                }
            });
            self.digs.push(((hit, strikes), job));
        }
        self.meteors.push((hit, m, strikes));
        let f = |v: DVec3| v.as_vec3().to_array();
        let mut seen = m;
        seen.fly(world, 1.0 / TICK_HZ);
        let from = seen.p - world.block_centre(hit);
        self.events.push(Event::Meteoroid { at: hit, from: f(from), v: f(seen.v), secs: secs as f32, size: s.size as f32 });
        Ok((hit, s, met, full, secs))
    }

    /// A chat line from client `i` (ADR 0023): a '/' command runs here and answers it alone; any other line
    /// goes to everyone with its sender's name.
    pub(super) fn chat(&mut self, i: usize, text: &str, changed: &mut Vec<(Block, u16)>) {
        let text: String = text.chars().filter(|c| !c.is_control()).take(CHAT_MAX).collect();
        let text = text.trim();
        if let Some(cmd) = text.strip_prefix('/') {
            let answer = self.command(i, cmd, changed);
            if !answer.is_empty() {
                self.clients[i].link.send(ToClient::Chat(answer));
            }
        } else if !text.is_empty() {
            let name = &self.clients[i].player.name;
            self.say(format!("<{}> {text}", if name.is_empty() { "?" } else { name }));
        }
    }

    /// The commands (ADR 0023), and the answer for the player who gave one: an admin's every one, any other
    /// player's only those that change nothing but itself (`roles::anyones`).
    fn command(&mut self, i: usize, cmd: &str, changed: &mut Vec<(Block, u16)>) -> String {
        if !self.admin(i) && !roles::anyones(cmd) {
            let verb = cmd.split_whitespace().next().unwrap_or_default();
            return format!("only an operator may /{verb} (the server's console: op <name>)");
        }
        self.order(i, cmd, changed)
    }

    /// A command run, whoever gave it (`command` judges who may).
    pub(super) fn order(&mut self, i: usize, cmd: &str, changed: &mut Vec<(Block, u16)>) -> String {
        let w: Vec<&str> = cmd.split_whitespace().collect();
        let mode = |creative: bool| if creative { "creative" } else { "survival" };
        let block_named = |name: &str| BLOCKS.placeable().find(|d| d.name.eq_ignore_ascii_case(name));
        let like_block = |name: &str| like_names(name, BLOCKS.placeable().map(|d| d.name.as_str()));
        let verb = w.first().map(|s| s.to_lowercase());
        // (what moves or changes the player themselves is done to them, not to the drone they work through)
        if matches!(verb.as_deref(), Some("goto" | "playmode" | "gamemode" | "start" | "stage" | "sleep" | "windmill" | "hurt" | "heal" | "feed"))
            && !matches!(&w[..], ["playmode" | "gamemode"] | ["sleep", "yes"])
        {
            self.drop_avatar(i, None);
        }
        // a spectator acts on nothing (ADR 0202): no blocks, no structures, nothing given
        if self.clients[i].spectator && matches!(verb.as_deref(), Some("give" | "place" | "structure" | "elevator" | "grow" | "sign" | "windmill" | "stage")) {
            return "a spectator changes nothing: /playmode survival or creative first".into();
        }
        match verb.as_deref() {
            Some("help") | None => engine::net::HELP.join("\n"),
            // a bed's sleep (the developer, 2026-11-28): asked lying on a bed, it passes once more than half the
            // players say yes (the asker's own yes counted; alone, at once)
            Some("sign") => self.write_sign(i, cmd.trim_start().get(4..).map_or("", |t| t.strip_prefix(' ').unwrap_or(t))),
            Some("sleep") => {
                let me = self.clients[i].player.id;
                let c = &self.clients[i];
                if c.spectator || c.vitals.dead.is_some() {
                    return "only who is alive and playing has a say in it".into();
                }
                let say = w.get(1).map(|v| v.to_lowercase());
                // (another who left or died this tick may just have made it enough: told by the count)
                let before = self.sleeping;
                self.count_sleep();
                if self.sleeping != before {
                    return String::new();
                }
                let hours = self.sleep_vote.iter().filter(|v| v.2).map(|v| v.1).min();
                match say.as_deref() {
                    Some("yes") => match hours {
                        None => return "no sleep to vote on".into(),
                        Some(h) => match self.sleep_vote.iter().find(|v| v.0 == me) {
                            // (its own hours stand)
                            Some(_) => {}
                            None => self.sleep_vote.push((me, h, false)),
                        },
                    },
                    Some(v) => match v.parse::<u32>() {
                        // (while another lies waiting for a yes, this is one)
                        Ok(h @ 1..=24) if self.lies(me) => {
                            self.sleep_vote.retain(|v| v.0 != me);
                            self.sleep_vote.push((me, h, true));
                        }
                        Ok(1..=24) => return "lie on a bed first (the place button on it)".into(),
                        _ => return format!("not a number of hours: {v} (1 to 24)"),
                    },
                    None => return "usage:\n  /sleep <hours>   lying on a bed, 1 to 24\n  /sleep yes       agree to another's".into(),
                }
                let Some((n, of, h)) = self.count_sleep() else { return String::new() };
                if say.is_some_and(|v| v != "yes") {
                    let name = &self.clients[i].player.name;
                    self.say(format!("{} wants to sleep {h} hours: /sleep yes to agree", if name.is_empty() { "?" } else { name }));
                }
                format!("{n} of {of} say yes; more than half must")
            }
            Some("time") => {
                let now = self.tick0.wrapping_add(self.tick) as f64 / TICK_HZ;
                let named = |v: &str| match v {
                    "sunrise" => Some(6.0),
                    "day" => Some(9.0),
                    "noon" => Some(12.0),
                    "sunset" => Some(18.0),
                    "night" => Some(21.0),
                    "midnight" => Some(0.0),
                    _ => {
                        let (h, m) = v.split_once(':')?;
                        let (h, m) = (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?);
                        (h < 24 && m < 60).then(|| h as f64 + m as f64 / 60.0)
                    }
                };
                let secs = |v: &str| v.parse::<f64>().ok().filter(|s| s.is_finite());
                // the clock where the player stands: the body under them and their direction on it (in space, the
                // spawn's clock)
                let me = self.clients[i].phys.pos;
                let here = Some(self.world.frame_at(me)).filter(|&f| f < self.world.bodies.len()).map(|f| (f, (me - self.world.bodies[f].centre).normalize_or(DVec3::Z)));
                let to = match (w.get(1).copied(), w.get(2).copied()) {
                    (None | Some("query"), _) => None,
                    (Some("set"), Some(v)) if sky::season(v).is_some() => Some(sky::next_season(now, sky::season(v).unwrap(), self.world.sky.year)),
                    // (just before the next dust storm or acid rain here is told of: to try one)
                    (Some("set"), Some("storm")) => {
                        use engine::{acidrain, duststorm, duststorm::Storm, hurricane};
                        let calm = |t: f64| here.is_none_or(|(b, _)| acidrain::at(&self.world, b, t) == Storm::Calm && duststorm::at(&self.world, b, t) == Storm::Calm && hurricane::comes(&self.world, me, t, 0.0).is_none());
                        match (0..20_000).map(|k| now + 20.0 * k as f64).skip_while(|&t| !calm(t)).find(|&t| !calm(t)) {
                            Some(t) => Some((t - 25.0).max(0.0)),
                            None => return "no storm comes here: try it on Mars, on Venus or by a pole of Titan".into(),
                        }
                    }
                    (Some("set"), Some(v)) => match (named(v), secs(v)) {
                        (Some(h), _) => Some(here.and_then(|(f, up)| self.world.next_local_hour(f, now, up, h)).unwrap_or_else(|| sky::next_hour(now, h))),
                        (None, Some(s)) if s >= 0.0 => Some(s),
                        _ => return format!("not a time: {v}\n  try noon, sunset, 14:30 or a number of seconds"),
                    },
                    (Some("add"), Some(v)) => match secs(v).map(|s| now + s) {
                        Some(t) if t >= 0.0 => Some(t),
                        _ => return format!("not a number of seconds: {v}"),
                    },
                    _ => return "usage:\n  /time\n  /time set <sunrise|day|noon|sunset|night|midnight|hh:mm|seconds>\n  /time set <spring|summer|autumn|winter>\n  /time set storm (just before the next one, on Mars, Venus or Titan)\n  /time add <seconds>".into(),
                };
                let t = to.map_or(now, |t| self.set_clock(t));
                let (day, h) = sky::clock(t);
                let what = if to.is_some() { "time set to" } else { "it is" };
                let hm = |h: f64| {
                    let m = (h * 60.0).round() as u32 % (24 * 60);
                    format!("{:02}:{:02}", m / 60, m % 60)
                };
                match here {
                    Some((f, up)) => {
                        // the season where you stand on the home, whose year it is (bugs/2026-11-25_20-12-18)
                        let season = if f == 0 { format!(", {}", sky::season_name(up, t, self.world.sky.year)) } else { String::new() };
                        format!("{what} {} here on {}{season} (day {day}, {} at the spawn; world time {t:.0} s)", hm(self.world.local_hour(f, t, up)), self.world.bodies[f].name, hm(h))
                    }
                    None => format!("{what} day {day}, {} at the spawn (world time {t:.0} s)", hm(h)),
                }
            }
            // the journal's entries by name (every one readable from the start, draft ADR journal-open)
            // who is online (bugs/2026-11-30_19-46-31)
            Some("players") => {
                let names: Vec<&str> = self.clients.iter().map(|c| c.player.name.as_str()).collect();
                format!("{} online: {}", names.len(), names.join(", "))
            }
            // the flying robots: how many, where, what they wait for; `cancel` drops every block still to set or clear ([draft])
            Some("robots") => self.robots_line(w.get(1).copied().unwrap_or_default()),
            Some("deliver") => self.deliver(w.get(1).copied()),
            Some("journal") => engine::journal::JOURNAL.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", "),
            // shortcut: until there is food and harm of more kinds, these let the overlay and the death screen be
            // tried (ADR 0040); they go to the operator role with the others
            Some(cmd @ ("heal" | "feed" | "hurt")) => {
                let c = &mut self.clients[i];
                if c.vitals.dead.is_some() {
                    return "you are dead: respawn first".into();
                }
                if c.creative || c.spectator {
                    return format!("{} has no health or hunger: /playmode survival", if c.spectator { "a spectator" } else { "creative" });
                }
                match cmd {
                    "heal" => {
                        c.vitals.health = vitals::MAX;
                        "health full".into()
                    }
                    // a number sets it there: /feed 0 shows empty hunger
                    "feed" => match w.get(1).map(|s| s.parse::<u8>()) {
                        None => {
                            c.vitals.hunger = vitals::MAX as f64;
                            "hunger full".into()
                        }
                        Some(Ok(n)) if n <= vitals::MAX => {
                            c.vitals.hunger = n as f64;
                            format!("hunger {n} of {}", vitals::MAX)
                        }
                        _ => format!("usage: /feed [0 to {}]", vitals::MAX),
                    },
                    _ => {
                        let Some(n) = w.get(1).and_then(|s| s.parse::<u32>().ok()).filter(|n| *n > 0) else {
                            return "usage: /hurt <points>\n  20 is full health, 2 points a segment".into();
                        };
                        let name = if c.player.name.is_empty() { "?".to_string() } else { c.player.name.clone() };
                        if c.vitals.hurt(n.min(255) as u8, || format!("{name} was hurt by a command")) {
                            let line = c.vitals.dead.clone().unwrap_or_default();
                            // an event as every death is (ADR 0231: its body falls)
                            self.died(&line);
                            self.say(line);
                            return "you died".into();
                        }
                        format!("took {n}: health {} of {}", c.vitals.health, vitals::MAX)
                    }
                }
            }
            Some("goto") if self.clients[i].vitals.dead.is_some() => "you are dead: respawn first".into(),
            Some("goto") => {
                let to = w.get(1).copied().unwrap_or_default().to_lowercase();
                // x,y,z: Terra's ground over that direction from its centre, as chat lines give places (a volcano's;
                // a click on one in the chat sends this, bugs/2026-11-25_20-15-07); creative's, as /goto sun
                if let Some(d) = engine::net::place_in(&to) {
                    if !self.clients[i].creative {
                        return "going to a place is creative's: /playmode creative first".into();
                    }
                    let b = &self.world.bodies[0];
                    let at = b.stand_point(d);
                    let at = if phys::blocked(&self.world, at) { phys::open_ground(&self.world, at).unwrap_or(at) } else { at };
                    // (`/goto x,y,z h`: h metres over that ground, to watch a whole body from space)
                    let over = w.get(2).and_then(|h| h.parse::<f64>().ok()).filter(|h| (0.0..=1e6).contains(h)).unwrap_or(0.0);
                    let at = at + d * over;
                    self.goto_off(i);
                    self.put(i, at, d.any_orthonormal_vector());
                    return format!("gone to {:.3},{:.3},{:.3} on {}", d.x, d.y, d.z, self.world.bodies[0].name);
                }
                // (their world is one of its own until there is a way to other stars)
                if to == "indigenti" && !self.in_city() {
                    return "the Indigenti's city is a world of its own for now\n  Main menu, New world, Land: Indigenti city".into();
                }
                if to == "sun" && !self.clients[i].creative {
                    return "the sun is creative's: there is nothing to stand on\n  /playmode creative, then /goto sun".into();
                }
                if let Some(b) = self.world.find(&to).filter(|b| self.loads.failed.contains(b)) {
                    return format!("{}'s ground cannot be loaded on this server (its map is not this build's)", self.world.bodies[b].name);
                }
                if let Some(b) = self.world.find(&to).filter(|&b| b < self.world.bodies.len() && !self.world.loaded(b)) {
                    // its ground comes in first (step 6b, `lazy.rs`): the player goes when it is in
                    return self.goto_later(self.clients[i].player.id, b, to, w.get(2) == Some(&"sea"));
                }
                // (creative's: at its foot, looking up its side)
                if to == "monolith" {
                    if !self.clients[i].creative {
                        return "going to the monolith is creative's: it is a walk".into();
                    }
                    let b = &self.world.bodies[0];
                    let Some(m) = b.monolith else { return "this world has no monolith: it was made before there was one, or is too small".into() };
                    let mid = b.dir(m.face as usize, m.i as f64, m.j as f64);
                    let d = b.dir(m.face as usize, m.i as f64 + 90.0, m.j as f64 + 30.0);
                    let at = b.stand_point(d);
                    self.goto_off(i);
                    self.put(i, at, phys::tangent(mid - d, d, mid));
                    return "gone to the monolith".into();
                }
                // (what the map's card of a friend sends: one named as a world is meant too)
                if to == "friend" {
                    let name = w[1..].get(1..).unwrap_or_default().join(" ");
                    return self.goto_friend(i, &name).unwrap_or_else(|| "usage: /goto friend <name of who plays now>".into());
                }
                // (a friend by name, which may have spaces in it; a world of that name goes first)
                if self.world.find(&to).is_none() && to != "sun" {
                    if let Some(said) = self.goto_friend(i, &w[1..].join(" ")) {
                        return said;
                    }
                }
                match self.goto(&to) {
                    Some((p, look)) => {
                        // (`/goto jupiter -5000`: that many metres over a gas planet's cloud tops, under them less than 0, to its bed)
                        let deep = self.world.find(&to).filter(|&b| self.world.rows.get(b).is_some_and(|r| r.deep.is_some()));
                        // (`/goto jupiter storm`: in the thick of its great storm)
                        if let Some((b, d)) = deep.filter(|_| w.get(2) == Some(&"storm")).and_then(|b| Some((b, self.world.storm_way(b)?))) {
                            if !self.clients[i].creative && !self.clients[i].spectator {
                                return "going into the storm is creative's: /playmode creative first".into();
                            }
                            let up = self.world.bodies[b].centre + d * (self.world.bodies[b].radius - 100.0);
                            self.goto_off(i);
                            self.put(i, up, DVec3::Z.cross(d));
                            return format!("in the great storm of {}", self.world.bodies[b].name);
                        }
                        // (`/goto europa sea`: in the water under the ice there)
                        if let Some(b) = self.world.find(&to).filter(|&b| w.get(2) == Some(&"sea") && self.world.bodies.get(b).is_some_and(|b| b.sea_under().is_some())) {
                            self.goto_off(i);
                            return self.goto_sea(i, b, p, look);
                        }
                        let p = match (deep, w.get(2).and_then(|h| h.parse::<f64>().ok()).filter(|h| h.abs() <= 1e6)) {
                            (Some(_), Some(_)) if !self.clients[i].creative && !self.clients[i].spectator => return "going that deep is creative's: /playmode creative first".into(),
                            (Some(b), Some(h)) => {
                                let mid = self.world.bodies[b].centre;
                                mid + (p - mid).normalize() * (self.world.bodies[b].radius + h).max(self.world.gas_floor(b) + 1.0)
                            }
                            _ => p,
                        };
                        self.goto_off(i);
                        let look = if self.in_city() && self.world.find(&to) == Some(0) { self.first_look(p) } else { look };
                        self.put(i, p, look);
                        format!("gone to {}", self.world.find(&to).map_or("the sun", |b| self.world.bodies[b].name.as_str()))
                    }
                    None => {
                        let names: Vec<String> = self.world.bodies.iter().map(|b| b.name.to_lowercase()).collect();
                        format!("usage: /goto {}|sun\n  {} (or home) is the spawn\n  in creative also a friend's name", names.join("|"), names[0])
                    }
                }
            }
            Some("weather") => match (w.get(1).map(|s| s.to_lowercase()), &self.weather) {
                (_, None) => "this world has no air grid".into(),
                (None, Some(_)) => format!("the weather is {}
  /weather <{}>", if self.force.is_some() { "forced" } else { "the air's own" }, engine::weather::Force::NAMES),
                (Some(n), Some(_)) => match engine::weather::Force::named(&n) {
                    Some(f) => {
                        self.force = f;
                        self.sky_at = None;
                        if f.is_some() { format!("weather forced: {n}") } else { "the air's own weather again".into() }
                    }
                    None => format!("not a weather: {n}
  /weather <{}>", engine::weather::Force::NAMES),
                },
            },
            Some("heat") => match (w.get(1), self.weather.as_mut()) {
                (_, None) => "this world has no air grid".into(),
                (None, Some(wx)) if wx.heat == 0.0 => "the planet's air is as the sun leaves it\nusage: /heat <K> (+20 warms, -20 cools, 0 the sun's own)".into(),
                (None, Some(wx)) => format!("the planet's air is laid {:.0} K {}\nusage: /heat <K> (0 the sun's own)", wx.heat.abs(), if wx.heat > 0.0 { "warmer" } else { "colder" }),
                (Some(v), Some(wx)) => match v.trim_start_matches('+').trim_end_matches(['K', 'k']).parse::<f32>() {
                    Ok(k) if k.is_finite() && k.abs() <= 100.0 => {
                        wx.heat = k;
                        if k == 0.0 {
                            "the planet's air is as the sun leaves it again: it settles back over a few hours".into()
                        } else {
                            format!("the planet's air is laid {:.0} K {}: it settles there over a few hours (a warp speeds it)", k.abs(), if k > 0.0 { "warmer" } else { "colder" })
                        }
                    }
                    _ => format!("not a heat: {v}\nusage: /heat <K>, -100 to 100"),
                },
            },
            Some("sea") => self.sea_command(w.get(1).copied()),
            Some("dust") => {
                let at = (self.clients[i].phys.pos - self.world.bodies[0].centre).normalize_or(DVec3::Z);
                let num = |k: usize, or: f64| w.get(k).map_or(Some(or), |v| v.parse::<f64>().ok().filter(|x| x.is_finite() && *x > 0.0));
                match (num(1, f64::NAN), num(2, 3000.0), self.weather.as_mut()) {
                    (_, _, None) => "this world has no air grid".into(),
                    (Some(kg), Some(reach), Some(wx)) if !kg.is_nan() => {
                        wx.loft_dust(at, kg, reach);
                        format!("{kg:.3e} kg of fine dust lofted over {reach:.0} m round you: the sun dims under it at the air's next step (up to about 10 s of game time)")
                    }
                    _ => "usage: /dust <kg> [reach m, 3000 if left out] (1e5 over 3000 m: an optical depth of some 30 overhead, 1e7 night at noon)".into(),
                }
            }
            Some("timewarp") | Some("warp") => {
                let now = self.warp;
                let to = match w.get(1).map(|s| s.to_lowercase()).as_deref() {
                    None => return format!("the time warp is {now}x
usage: /timewarp <1 to {MAX_WARP}|up|down>"),
                    Some("up") => (now * 10).min(MAX_WARP),
                    Some("down") => (now / 10).max(1),
                    Some(v) => match v.trim_end_matches('x').parse::<u64>() {
                        Ok(n) if (1..=MAX_WARP).contains(&n) => n,
                        _ => return format!("not a time warp: {v}
  1 (real time) to {MAX_WARP}"),
                    },
                };
                // (a sleep ends: the warp asked stays, not the one before the sleep at its end; the review)
                (self.warp, self.sleeping) = (to, None);
                let (day, year) = (sky::DAY / to as f64, self.world.sky.year / to as f64);
                format!("time warp {to}x: a day in {day:.0} s, a year in {year:.0} s")
            }
            // (a dev command, to film and try fire: bugs/2026-11-29_15-09-43) as the bow drill does, in air enough
            Some("ignite") => {
                let usage = "usage: /ignite [r]: sets alight what burns within r m of you (1 to 16, 3 if left out)";
                let r = match w.get(1).map(|v| v.parse::<i32>()) {
                    None => 3,
                    Some(Ok(r)) if (1..=16).contains(&r) => r,
                    _ => return usage.into(),
                };
                let p = self.clients[i].phys.pos;
                let at = self.world.block_at(p);
                let mut cells: Vec<(f64, Block)> = Vec::new();
                for dx in -r..=r {
                    for dy in -r..=r {
                        for dz in -r..=r {
                            let b = Block { pos: at.pos + glam::IVec3::new(dx, dy, dz), ..at };
                            let d = self.world.block_centre(b).distance(p);
                            if d <= r as f64 && engine::fire::catches(self.world.block(b)) > 0.0 {
                                cells.push((d, b));
                            }
                        }
                    }
                }
                cells.sort_by(|a, b| a.0.total_cmp(&b.0));
                let (seed, tick) = (self.seed, self.tick);
                let mut n = 0;
                for (_, b) in cells {
                    if super::fire::breath(&self.world, &self.gas, b) >= engine::fire::MIN_O2 {
                        n += self.burning.light(&mut self.world, b, seed, tick).len();
                    }
                }
                format!("{n} blocks set alight within {r} m")
            }
            // (the quakes go by the clock too: when and where the next one is)
            Some("quake") => {
                let b = self.world.frame_at(self.clients[i].phys.pos);
                if b == engine::world::INERTIAL {
                    return "you are between two worlds: nothing quakes here".into();
                }
                let next = [0, 1].into_iter().filter_map(|k| self.world.quake_in(b, k)).find(|(_, q)| q.start > self.world.time);
                let Some((row, q)) = next else { return format!("{} is a dead world: it never quakes", self.world.bodies[b].name) };
                let (s, much, d) = (q.start - self.world.time, (q.strength * 100.0).round(), q.dir);
                if w.get(1) == Some(&"go") {
                    if !self.clients[i].creative {
                        return "going to a quake is creative's: /playmode creative first".into();
                    }
                    let at = self.world.bodies[b].stand_point(d);
                    let at = phys::open_ground(&self.world, at).unwrap_or(at);
                    self.put(i, at, d.any_orthonormal_vector());
                    return format!("here the next {} strikes in {s:.0} s, {much} % strong: `/time add {:.0}` brings it on", row.name, (s - 5.0).max(0.0));
                }
                format!("the next {} strikes in {s:.0} s, {much} % strong, at {:.3},{:.3},{:.3}: `/quake go` takes you there", row.name, d.x, d.y, d.z)
            }
            // (Titan's floods go by the clock too, `engine::floods`)
            Some("flood") => {
                let b = self.world.frame_at(self.clients[i].phys.pos);
                let seed = self.world.bodies.get(b).and_then(|b| b.map()).map_or(0, |m| m.seed as u64);
                let t = self.world.time;
                let due = (0..self.world.valleys(b).len()).filter_map(|k| {
                    let (f, with) = (self.world.flood_now(b, k)?, self.world.valleys(b)[k].with);
                    let done = f.phase(t) >= engine::floods::Phase::Drains;
                    Some((k, if done { engine::floods::flood(seed, with, t + engine::floods::EVERY_S).start } else { f.start } - t))
                });
                let Some((k, s)) = due.min_by(|a, b| a.1.total_cmp(&b.1)) else { return "no valley floods here: Titan's do".into() };
                let (v, body) = (&self.world.valleys(b)[k], &self.world.bodies[b]);
                let when = if s > 0.0 { format!("in {s:.0} s") } else { "now".into() };
                if w.get(1) != Some(&"go") {
                    return format!("of {} valleys the next to flood is at {:.3},{:.3},{:.3}, {when}: `/flood go` takes you to its bank", self.world.valleys(b).len(), v.mid.x, v.mid.y, v.mid.z);
                }
                if !self.clients[i].creative {
                    return "going to a valley is creative's: /playmode creative first".into();
                }
                // (on the marks' edge, the highest place of those near the river's middle)
                let near = v.edge.iter().copied().min_by(|a, b| a.distance(v.mid).total_cmp(&b.distance(v.mid))).unwrap_or(v.mid);
                let at = v.edge.iter().copied().filter(|e| e.distance(near) * body.radius < 60.0).max_by(|a, b| body.height(*a).total_cmp(&body.height(*b))).unwrap_or(near);
                let look = v.mid - at;
                let at = body.stand_point(at);
                let at = phys::open_ground(&self.world, at).unwrap_or(at);
                self.put(i, at, look);
                format!("on the bank of the next valley to flood, {when}")
            }
            // (another world's vents go by the clock: where the next one is due, and when)
            Some("erupt") if self.world.frame_at(self.clients[i].phys.pos) == engine::world::INERTIAL => "you are between two worlds: nothing erupts here".into(),
            Some("erupt") if self.world.frame_at(self.clients[i].phys.pos) != 0 => {
                let b = self.world.frame_at(self.clients[i].phys.pos);
                let due = (0..self.world.vents(b).len()).filter_map(|k| Some((k, self.world.vent_now(b, k)?.0))).map(|(k, e)| {
                    let ends = e.start + engine::vents::LASTS_S;
                    let next = if ends > self.world.time { e.start } else { self.world.vents(b)[k].eruption(self.world.bodies[b].map().map_or(0, |m| m.seed as u64), k, self.world.time + self.world.vents(b)[k].every()).start };
                    (k, next - self.world.time)
                });
                let Some((k, s)) = due.min_by(|a, b| a.1.total_cmp(&b.1)) else { return format!("{} has no vents, faults or cracking ice", self.world.bodies[b].name) };
                let (v, n, when) = (self.world.vents(b)[k], self.world.vents(b).len(), if s > 0.0 { format!("in {s:.0} s") } else { "now".into() });
                if w.get(1) == Some(&"go") {
                    if !self.clients[i].creative {
                        return "going to a vent is creative's: /playmode creative first".into();
                    }
                    // (a few steps outside its ring, looking in from its highest side: no ridge hides the vent)
                    let body = &self.world.bodies[b];
                    let (x, t) = (v.dir.any_orthonormal_vector(), ((v.reach + 6.0) / body.radius).tan());
                    let round = (0..16).map(|k| (v.dir + glam::DQuat::from_axis_angle(v.dir, k as f64 * std::f64::consts::TAU / 16.0) * x * t).normalize());
                    let off = round.max_by(|p, q| body.height(*p).total_cmp(&body.height(*q))).unwrap();
                    let at = body.stand_point(off);
                    let at = phys::open_ground(&self.world, at).unwrap_or(at);
                    let look = v.dir - off;
                    self.put(i, at, look);
                    return format!("at the ring of the next of {n} marked areas ({}): it {} {when}", v.kind.words()[0], v.kind.words()[1]);
                }
                format!("of {n} marked areas the next ({}) {} {when}, at {:.3},{:.3},{:.3}: `/erupt go` takes you to its ring", v.kind.words()[0], v.kind.words()[1], v.dir.x, v.dir.y, v.dir.z)
            }
            Some("erupt") => match self.world.force_eruption(self.clients[i].phys.pos) {
                Some(k) => {
                    let ch = self.world.chamber(k).expect("a live chamber");
                    if ch.open {
                        return "the nearest live volcano is erupting already".into();
                    }
                    // where, as the volcanoes' own lines write it: a click on it in the chat goes there
                    let b = &self.world.bodies[0];
                    let c = &b.craters()[k];
                    let d = b.dir(c.face as usize, c.at.0, c.at.1);
                    format!("the nearest live volcano's chamber is full: {:.0} m3 of lava will pour from its crater at {:.3},{:.3},{:.3}", ch.holds / engine::liquid::U as f64, d.x, d.y, d.z)
                }
                None => "no live volcano on this world".into(),
            },
            Some("fluid") => {
                let f = engine::fluids::FLUIDS.now();
                let c = &mut self.clients[i];
                // (a name may have spaces: "molten copper")
                match (w.len() > 1).then(|| w[1..].join(" ").to_lowercase()) {
                    None => format!("creative's bucket pours {}\nusage: /fluid <{}>", f.get(c.fluid).name, f.names()),
                    Some(n) => match f.kind(&n) {
                        Some(k) => {
                            c.fluid = k;
                            format!("creative's bucket pours {n}")
                        }
                        None => format!("no fluid '{n}': {}", f.names()),
                    },
                }
            }
            Some("body") => {
                // an n-cube body dropped a few metres ahead (ADR 0226): debris snaps into the grid at rest, a build
                // stays a body
                let usage = "usage: /body <n 1-8> [block] [build]";
                // it makes blocks from nothing, and each costs the tick: creative's, and only so many at once
                if !self.clients[i].creative {
                    return "/body is creative's: /playmode creative first".into();
                }
                if self.world.rigid.list.len() >= MAX_BODIES {
                    return format!("already {MAX_BODIES} bodies: wait for the debris to settle");
                }
                let Some(n) = w.get(1).and_then(|s| s.parse::<i32>().ok()).filter(|n| (1..=8).contains(n)) else {
                    return usage.into();
                };
                let build = w.iter().skip(2).any(|s| s.eq_ignore_ascii_case("build"));
                let name = w.iter().skip(2).find(|s| !s.eq_ignore_ascii_case("build")).copied().unwrap_or("stone");
                let Some(d) = block_named(name) else {
                    return format!("no block '{name}'{}", like_block(name));
                };
                if !BLOCKS.solid(d.id) {
                    return format!("{} is not solid: a body is made of solid blocks", d.name);
                }
                let c = &self.clients[i];
                let up = engine::phys::up(&self.world, c.phys.pos);
                let ahead = engine::phys::tangent(c.phys.fwd, up, c.phys.fwd);
                let at = c.phys.pos + ahead * (n as f64 + 2.0) + up * (n as f64 + 2.0);
                let (turn, _) = engine::rigid::cell_turn(&self.world, self.world.block_at(at));
                let id = self.world.rigid.spawn(glam::IVec3::splat(n), vec![d.id; (n * n * n) as usize], at, turn, !build);
                format!("body {id}: {n}x{n}x{n} {}, {}", d.name, if build { "a build" } else { "debris" })
            }
            Some("fall") => {
                // the meteorite falls' playtest ([draft]): the clock to a second before the next slot's fall, which comes
                // by itself as any does (`sky_falls`), its place told to the asker when it is sent
                let c = &self.clients[i];
                if !c.creative && !c.spectator {
                    return "/fall is a playtest's: /playmode creative or spectator first".into();
                }
                // on a world without air: a shower round the asker, now (`showers`)
                let on = self.world.frame_at(c.phys.pos);
                if on != 0 {
                    if self.world.rows.get(on).is_none_or(|r| engine::strikes::row(&r.name).is_none()) {
                        return "no meteorites fall here (data/strikes.toml)".into();
                    }
                    self.shower_asker = Some(self.clients[i].player.id);
                    return "a shower comes to where you stand".into();
                }
                let Some(per) = engine::meteorites::slot_s(self.world.rows[0].falls, self.world.bodies[0].year) else {
                    return "no meteorites fall here (data/bodies.toml falls)".into();
                };
                let now = self.world.time;
                let Some(k) = engine::meteorites::due(self.seed, now, now + 2.0 * per, per) else { return "no fall within two slots".into() };
                let t = engine::meteorites::fall(self.seed, k, per, 0).t - 1.0;
                self.set_clock(t);
                self.fall_t = Some(t);
                self.fall_asker = Some(self.clients[i].player.id);
                "the clock is a second before the next meteorite fall".into()
            }
            Some("find") => {
                // the rare finds' playtest ([draft]): one now, near the asker (`finds`)
                let c = &self.clients[i];
                if !c.creative && !c.spectator {
                    return "/find is a playtest's: /playmode creative or spectator first".into();
                }
                use engine::finds::Kind;
                let kind = match w.get(1).map(|s| s.to_lowercase()).as_deref() {
                    None => None,
                    Some("meteorite") => Some(Kind::Meteorite),
                    Some("hollow") => Some(Kind::Hollow),
                    Some("vein") => Some(Kind::Vein),
                    Some("go") => return self.go_to_find(i),
                    Some(_) => return "usage: /find [meteorite|hollow|vein], then /find go".into(),
                };
                self.finds.asked = Some((self.clients[i].player.id, kind));
                "a find comes near you; the map marks it".into()
            }
            Some("shiphit") => {
                // the dangers of space, to be tried (ADR 0610, `dangers`): one at the ship the asker is aboard, at its warning's time
                let c = &self.clients[i];
                if !c.creative && !c.spectator {
                    return "/shiphit is a playtest's: /playmode creative first".into();
                }
                let Some(k) = self.ships.iter().position(|s| s.riders.contains_key(&c.player.name) && !s.launch.stands()) else { return "you are in no ship in flight".into() };
                let seed = self.tick0.wrapping_add(self.tick).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                let warn = engine::dangers::DANGERS.meteoroid.warn_s;
                self.meteoroid_comes(k, (engine::dangers::Meteoroid { at: 0.0, seed }, warn));
                format!("a meteoroid is on its way: {warn:.0} s")
            }
            Some("shipfault") => {
                // something broken aboard, to be tried (`dangers`): what the asker names, or either
                let c = &self.clients[i];
                if !c.creative && !c.spectator {
                    return "/shipfault is a playtest's: /playmode creative first".into();
                }
                let what = match w.get(1).copied() {
                    None => None,
                    Some("coolant") => Some(engine::dangers::Broken::Coolant),
                    Some("short") => Some(engine::dangers::Broken::Short),
                    Some(_) => return "usage: /shipfault [coolant, short]".into(),
                };
                let Some(k) = self.ships.iter().position(|s| s.riders.contains_key(&c.player.name) && !s.launch.stands()) else { return "you are in no ship in flight".into() };
                let (was, seed) = (self.ships[k].hurts.faults.len(), self.tick0.wrapping_add(self.tick).wrapping_mul(0x9e37_79b9_7f4a_7c15));
                self.breaks(k, &engine::dangers::Strain { at: 0.0, roll: 0.0, seed }, what);
                if self.ships[k].hurts.faults.len() > was { "something broke".into() } else { "nothing here can break: it takes a closed cabin with life support, and two faults are the most".into() }
            }
            Some("strike") => {
                // lightning ([draft]) on the ground `m` metres ahead (40 if left out): what it meets, as a storm's would
                let c = &self.clients[i];
                if !c.creative && !c.spectator {
                    return "/strike is for creative players and spectators".into();
                }
                let Some(m) = w.get(1).map_or(Some(40.0), |v| v.parse::<f64>().ok().filter(|m| (0.0..=500.0).contains(m))) else {
                    return "usage: /strike [metres ahead, 0 to 500]".into();
                };
                let b0 = &self.world.bodies[0];
                if self.world.block_at(c.phys.pos).body != 0 || b0.sea.is_none() {
                    return "no lightning here".into();
                }
                let up = phys::up(&self.world, c.phys.pos);
                let at = c.phys.pos + phys::tangent(c.phys.fwd, up, c.phys.fwd) * m;
                match self.bolt_at((at - b0.centre).normalize(), changed) {
                    Some(hit) => format!("lightning struck: {hit:?}"),
                    None => "the lightning met nothing".into(),
                }
            }
            Some("meteor") => {
                // the meteorite playtest (ADR 0230): at the crosshair, or `ahead` 60 m on the ground
                // before you; it comes in from beyond that point, towards you, and strikes in METEOR_S
                let usage = "usage: /meteor [ahead] [size 0.3-100000 m] [speed 1-20000 m/s] [angle 10-90], a plain number metres and m/s, or with a unit: 30cm, 2m, 1.5km; 250m/s, 20km/s, 3600km/h; or /meteor [ahead] destroyer";
                let c = &self.clients[i];
                // it makes iron from nothing and digs a crater: creative's, or a spectator's watching a playtest
                if !c.creative && !c.spectator {
                    return "/meteor is a playtest's: /playmode creative or spectator first".into();
                }
                if self.home_meteors() >= 4 {
                    return "already 4 meteorites on their way".into();
                }
                let ahead = w.get(1).is_some_and(|s| s.eq_ignore_ascii_case("ahead"));
                // the planet destroyer (ADR 0338): the dinosaurs' impactor scaled to this body, seen coming longer
                let destroyer = w.get(1 + ahead as usize).is_some_and(|s| s.eq_ignore_ascii_case("destroyer"));
                let (s, secs) = if destroyer {
                    if w.len() > 2 + ahead as usize {
                        return usage.into();
                    }
                    // (a player in space is in no body's frame)
                    let Some(b) = self.world.bodies.get(self.world.frame_at(c.phys.pos)) else {
                        return "/meteor destroyer strikes the body you stand on: stand on a body first".into();
                    };
                    (engine::impact::destroyer(b.radius), DESTROYER_S)
                } else {
                    // size and speed with a unit or none (metres, m/s), the angle in degrees
                    let units = [SIZE_UNITS, SPEED_UNITS, &[][..]];
                    let Some(v) = w.iter().skip(1 + ahead as usize).enumerate().map(|(k, s)| with_unit(s, units.get(k).copied().unwrap_or(&[]))).collect::<Option<Vec<f64>>>() else {
                        return usage.into();
                    };
                    let d = engine::impact::DEFAULT;
                    let s = engine::impact::Strike { size: v.first().copied().unwrap_or(d.size), speed: v.get(1).copied().unwrap_or(d.speed), angle: v.get(2).copied().unwrap_or(d.angle) };
                    if v.len() > 3 || !(0.3..=100_000.0).contains(&s.size) || !(1.0..=20000.0).contains(&s.speed) || !(10.0..=90.0).contains(&s.angle) {
                        return usage.into();
                    }
                    (s, METEOR_S)
                };
                let world = &self.world;
                let up = phys::up(world, c.phys.pos);
                let flat = phys::tangent(c.phys.fwd, up, c.phys.fwd);
                let hit = if ahead {
                    edit::aim(world, c.phys.pos + flat * 60.0 + up * 100.0, -up, 400.0)
                } else {
                    let pitch = c.player.pitch as f64;
                    edit::aim(world, c.phys.pos + up * phys::EYE, flat * pitch.cos() + up * pitch.sin(), 1000.0)
                };
                let Some((hit, _)) = hit else {
                    return "no ground there to strike".into();
                };
                let (hit, s, met, full, secs) = match self.launch_meteor(hit, flat, s, secs) {
                    Ok(v) => v,
                    Err(e) => return e.into(),
                };
                let makes = match met {
                    _ if full > engine::impact::MAX_DIAMETER => format!("the land reshaped, a crater of about {full:.0} m"),
                    engine::impact::Contact::Crater(d) => format!("a crater of about {d:.0} m"),
                    engine::impact::Contact::Pit(d) => format!("a pit of about {d:.1} m"),
                    engine::impact::Contact::Rest => "it stays whole".to_string(),
                };
                format!(
                    "{}: {:.1} m of {} at {:.0} m/s, {:.0} degrees up, strikes in {secs:.0} s at face {} {} {}, layer {}: {makes}",
                    if destroyer { "the planet destroyer" } else { "meteorite" },
                    s.size,
                    engine::impact::IMPACTOR,
                    s.speed,
                    s.angle,
                    hit.face,
                    hit.pos.x,
                    hit.pos.y,
                    hit.pos.z,
                )
            }
            Some("playmode") | Some("gamemode") => {
                let c = &self.clients[i];
                let now = if c.spectator { "spectator" } else { mode(c.creative) };
                // (the developer, 2026-11-24: spectator is a mode of /playmode, ADR 0202)
                let (creative, spectator) = match w.get(1).map(|s| s.to_lowercase()).as_deref() {
                    None => return format!("you play in {now} mode\nusage: /playmode creative|survival|spectator"),
                    Some("creative" | "c" | "1") => (true, false),
                    Some("survival" | "s" | "0") => (false, false),
                    Some("spectator" | "sp" | "3") => (c.creative, true),
                    Some(m) => return format!("no play mode '{m}': creative, survival or spectator"),
                };
                if c.vitals.dead.is_some() && spectator {
                    return "you are dead: respawn first".into();
                }
                let was = c.spectator;
                if !was && spectator {
                    // a dig held ends, the others' cracks with it; where it went in is kept (`landing`)
                    self.tell_dig(i, None);
                    let c = &mut self.clients[i];
                    c.hold.done();
                    c.entered = c.phys.pos;
                    // (up from a chair or bed, free for another; a helm, berth and rover end their own)
                    if c.seat.is_some_and(|s| s.1.is_finite()) {
                        (c.seat, c.rides) = (None, false);
                    }
                }
                if was && !spectator {
                    // out of it standing on the open ground (`landing`); the input is cleared here only, as a
                    // teleport's is, since the steps the client predicted were from the old place. Creative flies:
                    // it stays where the camera is when its box is free there (bugs/2026-11-26_15-00-57)
                    let c = &self.clients[i];
                    let stay = creative && !phys::blocked(&self.world, c.phys.pos);
                    let (to, look) = (if stay { c.phys.pos } else { landing(c, &self.world) }, c.phys.fwd);
                    self.put(i, to, look);
                }
                let c = &mut self.clients[i];
                if was != spectator {
                    c.link.send(ToClient::Spectator(spectator));
                    self.looks_due = true;
                }
                (c.creative, c.spectator, c.inv_dirty) = (creative, spectator, true);
                format!("play mode: {}", if spectator { "spectator" } else { mode(creative) })
            }
            Some("give") => {
                // the count is a last word that is a number; the item's name is the words before it
                let (words, n) = match w.last().and_then(|s| s.parse::<u32>().ok()) {
                    Some(n) if w.len() > 2 => (&w[1..w.len() - 1], Some(n)),
                    _ => (&w[1..], None),
                };
                let name = words.join(" ");
                // "<bucket> of <fluid>": a full bucket of that kind, a block of the fluid at its pour heat ([draft], for checks)
                let fluids = engine::fluids::FLUIDS.now();
                let full = name.split_once(" of ").filter(|_| ITEMS.named(&name).is_none()).and_then(|(b, f)| {
                    let id = ITEMS.named(b).filter(|&id| ITEMS.get(id).is_some_and(|d| d.melts.is_some()))?;
                    let k = fluids.kind(f)?;
                    Some((id, items::bucket_payload(k, engine::liquid::U, fluids.get(k).heat.as_ref().map_or(15.0, |h| h.pour))))
                });
                if let Some((id, payload)) = full {
                    let n = n.unwrap_or(1).min(GIVE_MAX);
                    let c = &mut self.clients[i];
                    let over: Vec<Stack> = (0..n).filter_map(|_| Some(Stack { payload, ..Stack::new(id, 1) }).filter(|st| items::give(&mut c.slots, *st) > 0)).collect();
                    c.inv_dirty = true;
                    *self.item_made.entry(id).or_default() += n as i64;
                    let feet = self.clients[i].phys.pos;
                    self.lay(self.world.block_at(feet + phys::up(&self.world, feet) * 0.5), over, (0, 0));
                    return format!("gave {n} {name}");
                }
                let Some(id) = ITEMS.named(&name) else {
                    if name.is_empty() {
                        return "usage: /give <block or item> [count]".into();
                    }
                    let all = BLOCKS.placeable().map(|d| d.name.as_str()).chain(ITEMS.defs.iter().map(|d| d.name.as_str()));
                    return format!("no block or item '{name}'{}", like_names(&name, all));
                };
                // a stack if no count is given; into the slots, what does not fit at the feet (ADR 0074)
                let n = n.unwrap_or(ITEMS.stack(id) as u32).min(GIVE_MAX);
                let c = &mut self.clients[i];
                let over: Vec<Stack> = items::stacks(id, n).map(engine::starts::filled).filter_map(|st| Some(Stack { n: items::give(&mut c.slots, st), ..st }).filter(|o| o.n > 0)).collect();
                c.inv_dirty = true;
                let held = items::count(&c.slots, id);
                *self.item_made.entry(id).or_default() += n as i64;
                // (a full bucket holds its water, booked as made; an empty one would pour nothing into a pipe)
                if let Some((engine::fluids::WATER, units, _)) = ITEMS.held_fluid(engine::starts::filled(Stack::new(id, 1))) {
                    self.made += units * n as i64;
                }
                let more = if over.is_empty() { String::new() } else { format!(", {} at your feet", over.iter().map(|s| s.n as u32).sum::<u32>()) };
                let feet = self.clients[i].phys.pos;
                self.lay(self.world.block_at(feet + phys::up(&self.world, feet) * 0.5), over, (0, 0));
                format!("gave {n} {}: {held} held{more}", ITEMS.name(id))
            }
            // a playtest from an age on ([draft], `starts`)
            Some("start") => self.start_at(i, &w[1..].join(" "), changed),
            Some("elevator") => self.elevator_command(i, w.get(1).copied(), changed),
            Some("grow") => {
                let name = w[1..].join(" ");
                self.grow_command(i, &name, changed)
            }
            // the sample windmill ([draft], `wind`): built ahead and set turning
            Some("windmill") => self.demo_windmill(i, changed),
            // a ship already in flight, or about to crash ([draft], `stage`)
            Some("stage") => self.stage(i, w.get(1).copied().unwrap_or(""), w.get(2).copied(), changed),
            Some("place") => {
                // bugs/2026-11-11_13-03-12: the last four words, when numbers, are F3's "Feet in" (face, i, j,
                // layer) on the body the player is on; without them the block under the feet. Free, like /give.
                // (an admin's, as every world-changing command: `roles`)
                let nums: Vec<i32> = w.iter().skip(1).rev().take(4).map_while(|s| s.parse().ok()).collect();
                let (words, at) = if nums.len() == 4 { (&w[1..w.len() - 4], Some(nums)) } else { (&w[1..], None) };
                let name = words.join(" ");
                // (air: the block there is taken away)
                let Some(d) = block_named(&name).or_else(|| BLOCKS.get(AIR).filter(|_| name == "air")) else {
                    if name.is_empty() {
                        return "usage: /place <block> [face i j layer] (air takes one away)".into();
                    }
                    return format!("no block '{name}'{}", like_block(&name));
                };
                let world = &self.world;
                let feet = self.clients[i].phys.pos;
                let body = world.frame_at(feet);
                if body == engine::world::INERTIAL {
                    return "there is no body under you out here: /place works on Terra and Luna".into();
                }
                let b = match at {
                    // (a face that is no face, a negative one too, fails `fits` below)
                    Some(n) => Block { body: body as u16, face: u8::try_from(n[3]).unwrap_or(u8::MAX), pos: glam::IVec3::new(n[2], n[1], n[0]) },
                    None => world.block_at(feet - phys::up(world, feet) * 0.5),
                };
                if !Shape::one(b).fits(world) {
                    return format!("no such block on {}: face 0 to 5, then i j layer as F3 shows them", world.bodies[body].name);
                }
                if BLOCKS.solid(d.id) && self.clients.iter().any(|c| !c.spectator && phys::holds(world, &c.phys, b)) {
                    return "a player stands there: a solid block would trap them".into();
                }
                let was = self.world.block(b);
                self.world.set_block(b, d.id);
                changed.push((b, d.id));
                self.events.push(Event::Edit { at: b, was, now: d.id, by: Some(self.clients[i].player.id) });
                format!("placed {} at face {} {} {}, layer {}", d.name, b.face, b.pos.x, b.pos.y, b.pos.z)
            }
            Some("spawn") => {
                // a real animal three metres ahead (ADR 0083); the client keeps `/spawn <creature>` as its preview
                let names = self.herds.kinds.iter().map(|k| k.name.as_str()).collect::<Vec<_>>().join(", ");
                // (a name may be two words: `reef fish`)
                let name = match w.as_slice() {
                    [_, name @ .., "live"] if !name.is_empty() => &name.join(" "),
                    _ => return format!("usage: /spawn <creature> live   a real one three metres ahead. There are: {names}"),
                };
                let c = &self.clients[i];
                if self.world.frame_at(c.phys.pos) != 0 {
                    return "animals live on Terra: /spawn works there".into();
                }
                let at = c.phys.pos + c.phys.fwd * 3.0 - self.world.bodies[0].centre;
                let (fwd, age) = (-c.phys.fwd, self.herds.clock);
                match self.herds.add(&self.world, name, at.normalize(), fwd, age) {
                    Some(id) => format!("a {name} (animal {id}) stands three metres ahead"),
                    None if self.herds.kinds.iter().any(|k| k.name == *name) && engine::herds::hot(&self.world, at.normalize()) => "no ground for an animal there (lava, or a live volcano's hot ground)".into(),
                    None if self.herds.kinds.iter().any(|k| k.name == *name) => "no ground to stand on there (water)".into(),
                    None => format!("no creature '{name}'. There are: {names}"),
                }
            }
            Some("structure") => {
                // A structure file (the Studio's, ADR 0052) stood near the player, to see it in the world: its
                // anchor in the first air over the ground five metres ahead of the player (the way the body faces). Free
                // and anyone's, like /place.
                // shortcut: the file is read on the tick thread from the server's own data/ (small, and a
                // developer's command), and a replay of a session that used it needs the same file; it goes
                // to the operator role with the others.
                const USAGE: &str = "usage: /structure <name> [seed]   a file of data/structures, five blocks ahead of you or as far as it needs";
                let name = w.get(1).copied().unwrap_or("");
                let seed = w.get(2).map(|s| s.parse::<u64>());
                // (letters, digits, _ and - only: no path out of the folder; and none of Windows' device names,
                // which a read would wait on)
                let device = { let n = name.to_ascii_lowercase(); ["con", "prn", "aux", "nul"].contains(&n.as_str()) || (n.len() == 4 && (n.starts_with("com") || n.starts_with("lpt"))) };
                if name.is_empty() || device || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') || matches!(seed, Some(Err(_))) || w.len() > 3 {
                    return USAGE.into();
                }
                let file = format!("{}/structures/{name}.toml", self.data);
                let mut s = match std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|t| engine::structures::Structure::parse(&file, &t, &BLOCKS)) {
                    Ok(s) => s,
                    Err(e) => return format!("no structure '{name}': {e}"),
                };
                if let (Some(Ok(seed)), Some(r)) = (seed, s.grow.clone()) {
                    s = engine::structures::grow(&engine::structures::Recipe { seed, ..r });
                }
                let world = &self.world;
                let feet = self.clients[i].phys.pos;
                if world.frame_at(feet) == engine::world::INERTIAL {
                    return "there is no body under you out here: /structure works on Terra and Luna".into();
                }
                // every edit is an effect and a remesh on each player's frame thread: a structure of more than
                // this many blocks is the world generator's to place, not a command's
                const MOST: usize = 4096;
                let cells = s.blocks(&BLOCKS);
                if cells.len() > MOST {
                    return format!("{name} is {} blocks: /structure places {MOST} at most", cells.len());
                }
                let solid = |b: Block| Shape::one(b).fits(world) && BLOCKS.solid(world.block(b));
                // the first air over the ground `far` metres ahead
                let ground = |far: f64| {
                    let mut foot = world.block_at(feet + self.clients[i].phys.fwd * far);
                    for _ in 0..24 {
                        let below = Block { pos: foot.pos - glam::IVec3::Z, ..foot };
                        if solid(foot) {
                            foot.pos.z += 1;
                        } else if !solid(below) && Shape::one(below).fits(world) {
                            foot.pos.z -= 1;
                        } else {
                            return Some(foot);
                        }
                    }
                    None
                };
                // where the players are, gathered once (not once a block)
                let held: std::collections::HashSet<Block> = self.clients.iter().filter(|c| !c.spectator).flat_map(|c| phys::cells(world, c.phys.pos)).collect();
                // x along j, z along i, y up the layers: as `structure=` stands one and the Studio shows it
                let on = |foot: Block, d: [i32; 3]| Block { pos: foot.pos + glam::IVec3::new(d[2], d[0], d[1]), ..foot };
                // (it lies along the grid, whichever way they look: where a wall or a floor of it would be in somebody, further ahead)
                let clear = |foot: &Block| !cells.iter().any(|(d, id)| BLOCKS.solid(*id) && held.contains(&on(*foot, *d)));
                let Some(near) = ground(5.0) else {
                    return "no ground within 24 blocks of the point five ahead of you: stand nearer the ground".into();
                };
                let foot = std::iter::once(near).chain((6..=5 + engine::ship::LONGEST).filter_map(|m| ground(m as f64))).find(clear);
                let Some(foot) = foot else {
                    return format!("no room for {name} ahead of you: look another way, or step back from the others");
                };
                let put: Vec<(Block, u16)> = cells.into_iter().map(|(d, id)| (on(foot, d), id)).filter(|(b, _)| Shape::one(*b).fits(world)).collect();
                let by = Some(self.clients[i].player.id);
                for &(b, id) in &put {
                    let was = self.world.block(b);
                    self.world.set_block(b, id);
                    changed.push((b, id));
                    self.events.push(Event::Edit { at: b, was, now: id, by });
                }
                format!("placed {name}: {} blocks, ahead of you at face {} {} {}, layer {}", put.len(), foot.face, foot.pos.x, foot.pos.y, foot.pos.z)
            }
            // a look (ADR 0212): any mode, alive or dead
            Some("look") => {
                let name = self.clients[i].player.name.clone();
                let short = |l: &str| l.strip_prefix(engine::net::LOOKS).unwrap_or(l).to_string();
                let all = self.looks.iter().map(|l| short(l)).collect::<Vec<_>>().join(", ");
                if self.looks.is_empty() || name.is_empty() {
                    return "this server has no looks (data/models/ape *.toml)".into();
                }
                let now = self.worn.get(&name).cloned();
                let asked = w[1..].join(" ").to_lowercase();
                let to = match asked.as_str() {
                    "" => return format!("your look is {}\n  /look <species colour> or random: {all}", now.as_deref().map_or("none".into(), short)),
                    // another, from the seed, the tick and the name: a replay chooses the same
                    "random" => {
                        let n = self.looks.len();
                        let k = engine::net::look_of(self.seed ^ self.tick as i32, &name, n);
                        let k = if Some(&self.looks[k]) == now.as_ref() { (k + 1) % n } else { k };
                        self.looks[k].clone()
                    }
                    a => match self.looks.iter().find(|l| **l == a || short(l) == a) {
                        Some(l) => l.clone(),
                        None => return format!("no look '{a}': {all}"),
                    },
                };
                let told = format!("your look is {}", short(&to));
                self.take_look(i, to);
                told
            }
            Some(other) => format!("unknown command /{other}\n  /help lists the commands"),
        }
    }

    /// Client `i` takes the look `to`, if this server has it (ADR 0212). All are told their looks either way: whoever asked wears it on its
    /// own screen already.
    pub(super) fn take_look(&mut self, i: usize, to: String) {
        let name = &self.clients[i].player.name;
        if !name.is_empty() && self.looks.contains(&to) {
            self.worn.insert(name.clone(), to);
        }
        self.looks_due = true;
    }

    /// Works out once what the first to join would else wait for with everybody (some 50 ms): the seas' volumes and the journal's file.
    pub fn warm_up(&mut self) {
        self.totals();
        self.plan_street();
        engine::journal::JOURNAL.fresh();
    }

    /// Where a new player's feet go: on the surface at the planet's +y pole, like the client's benchmark. Where
    /// something stands there now (a block placed on the spawn, a tree, a heap), on top of it: the open ground
    /// of that column (`phys::open_ground`). The spawn as made is the same point as ever, to the bit.
    pub(super) fn spawn(&self) -> DVec3 {
        let at = self.world.bodies[0].spawn_point();
        // (and where the sea has risen over it, on the water)
        if phys::blocked(&self.world, at) || self.world.bodies[0].tide() > 0 && self.world.water_surface(at).is_some() { phys::open_ground(&self.world, at).unwrap_or(at) } else { at }
    }

    /// The server's clock in seconds: ticks, so a replay decides as the run did.
    pub(super) fn clock(&self) -> f64 {
        self.tick as f64 * self.dt
    }
}

/// The end of an answer to a name that is not there: up to six of `all` like it, the nearest first. (All of them, as it
/// was, are over a thousand names and pushed everything else out of the chat.)
fn like_names<'a>(name: &str, all: impl Iterator<Item = &'a str>) -> String {
    let name: String = name.to_lowercase().chars().take(40).collect();
    // (a name typed short, or a letter or two wrong in one of its words or the whole)
    let far = |n: &str| if n.contains(&name) { Some(0) } else { Some(letters_apart(&name, n)).filter(|k| *k <= 1 + name.chars().count() / 5) };
    let mut near: Vec<(usize, usize, &str)> = all.filter_map(|n| Some((far(&n.to_lowercase())?, n.len(), n))).collect();
    near.sort_unstable();
    near.dedup();
    let names: Vec<&str> = near.iter().take(6).map(|n| n.2).collect();
    if names.is_empty() { ": no name is like it".into() } else { format!(". Like it: {}", names.join(", ")) }
}

/// How many letters to add, drop or change to make `b` of `a`.
fn letters_apart(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let here = (before + usize::from(x != *y)).min(row[j] + 1).min(row[j + 1] + 1);
            before = std::mem::replace(&mut row[j + 1], here);
        }
    }
    row[b.len()]
}
