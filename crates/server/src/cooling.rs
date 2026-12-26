//! Server: cooling, vacuum and the clean room ([draft], `engine::cooling`; progression.md Electric steps 9 and 10). Once a second, after
//! the power step: each machine at work warms its casing by the power it wastes, gives that to the air and to the water in pipes on its
//! faces, and slows past `cooling::HOT`; the water stirs along its loop, radiators give its heat to the air, and a cooling tower boils a
//! share of it into the sky's water. Each vacuum pump pumps down while it draws and leaks back when it stops; a tube, a crystal and a
//! chip are worked only under their pressure. Every few seconds each chip fab's air is looked at: in a sealed room, with the air filters
//! at work in it, or in the open air with its smog and the near air's smoke; the share of good chips slows its work. A chip fab stands
//! in a 4 x 4 x 4 body (ADR 0506 amended) set round it when it is placed.
//! A save keeps the casings' heat and the pumps' pressure (`cooling_file`); the water's heat is the pipes'. The towers' and pipes' parts
//! of a unit, the fabs' air and what was drawn are not: a load looks again.
use super::*;
use engine::cooling as co;
pub(super) use engine::multiblocks::fab_cells;
use engine::pipes;
use engine::power::{self, MACHINES};
use engine::recipes::RECIPES;
use glam::IVec3;

/// A chip fab's air is looked at this often, s (each fab in its own second of them), and its room filled this far at most, cells, and
/// this far from the fab on any axis: more or further, and it is open.
const ROOM_S: u64 = 5;
const ROOM_MAX: usize = 4096;
const ROOM_REACH: i32 = 16;
/// The share of a casing's air a machine cooled by its loop gives the air: its walls are water-cooled panels, not a finned shell, so with no
/// loop it heats to near its cut-out (ADR 0514 amended).
const LOOP_AIR: f64 = 0.1;

#[derive(Default)]
pub(super) struct Cooling {
    /// Each machine's casing's heat, C, while it is at work or over its air.
    pub(super) heat: BTreeMap<PileKey, f64>,
    /// The share of its full power each machine at work drew at the last power step.
    pub(super) drawn: BTreeMap<PileKey, f64>,
    /// Each vacuum pump's pressure, Pa.
    pub(super) pa: BTreeMap<PileKey, f64>,
    /// Each tower's water boiled short of a whole unit.
    owed: BTreeMap<PileKey, f64>,
    /// Each pipe cell's heat given or taken short of a whole unit-degree (`cooling::whole`).
    rest: BTreeMap<PileKey, f64>,
    /// Each chip fab's air at its last look: particles per m3.
    pub(super) air: BTreeMap<PileKey, f64>,
    /// The chip fabs standing.
    pub(super) fabs: BTreeSet<PileKey>,
    /// The units of water the towers boiled into the sky, ever, and the heat they shed, J (not saved): what the tests weigh.
    pub(super) boiled: i64,
    pub(super) shed: f64,
}

/// The block's name, its turned twins as the row.
fn named(m: u16) -> &'static str {
    BLOCKS.get(m).and_then(|d| BLOCKS.get(d.upright())).map_or("", |d| d.name.as_str())
}

pub(super) fn is_tower(m: u16) -> bool {
    named(m) == "cooling tower"
}

pub(super) fn is_filter(m: u16) -> bool {
    named(m) == "air filter"
}

pub(super) fn is_pump(m: u16) -> bool {
    named(m) == "vacuum pump"
}

pub(super) fn is_fab(m: u16) -> bool {
    named(m) == "chip fab"
}

/// Whether the machine `m` needs a cooling loop: the arc furnace, whose walls and roof are water-cooled panels as a real one's. The
/// aluminium smelter is air-cooled: water is kept from molten aluminium.
pub(super) fn needs_loop(m: u16) -> bool {
    matches!(named(m), "arc furnace" | "uranium reactor")
}

/// The share of a machine's power its casing sheds as heat: a reactor's of what it gives, none of a machine out in the open that sheds its
/// own ([draft]: the regolith harvester, its motors in foil; the mass driver, all superconductor; a habitat air unit warms its room), else `cooling::WASTE`.
fn waste_of(m: u16) -> f64 {
    match named(m) {
        "thorium reactor" => co::THORIUM_WASTE,
        // (taste: a loop of five pipe faces and one tower carries it at full power)
        "uranium reactor" => 0.1,
        "fusion reactor" => co::FUSION_WASTE,
        "regolith harvester" | "habitat air unit" | "mass driver" | "space elevator" => 0.0,
        _ => co::WASTE,
    }
}

fn is_body(m: u16) -> bool {
    named(m) == "chip fab body"
}

/// A cell of a chip fab, its own or its body's: no dig pays for one, the fab gone pays its one item (`Server::fabs`).
pub(super) fn fab_part(m: u16) -> bool {
    is_fab(m) || is_body(m)
}

/// An ammonia radiator (ADR 0652): on a machine's face it carries the casing's heat straight to the air or the sky.
fn is_ammonia(m: u16) -> bool {
    named(m) == "ammonia radiator"
}

/// The pressure a machine `m` must have to work, Pa; None for one that wants none.
fn needs(m: u16) -> Option<f64> {
    match named(m) {
        "vacuum pump" => Some(co::TUBE_PA),
        "crystal puller" => Some(co::PULLER_PA),
        "chip fab" => Some(co::FAB_PA),
        "helium extractor" => Some(co::RETORT_PA),
        _ => None,
    }
}

impl Server {
    /// The air's pressure at `b`, Pa: its body's whole air's (none on a body without air).
    pub(super) fn air_pa(&self, b: Block) -> f64 {
        // (the live air, else the body's own before the atmosphere's first step)
        let row = || self.world.rows.get(b.body as usize).and_then(|r| r.gases);
        self.world.gases.get(b.body as usize).copied().flatten().or_else(row).map_or(0.0, |g| g.pa)
    }

    /// What the machine at `b` gives its heat to, C: the air as the pipes' cooling reads it; with no air ([draft], Luna) the ground and sky it
    /// faces, over 100 C at noon and far under freezing by night, or under a roof the steady `cooling::SHADE_C` at the most.
    pub(super) fn air_c(&self, b: Block) -> f64 {
        let t = self.world.block_temp(b, super::tick::felt_live(&self.world, self.skies(), self.world.block_centre(b)));
        if t > co::SHADE_C && self.air_pa(b) < co::FAB_PA && self.roofed(b) { co::SHADE_C } else { t }
    }

    /// How fast the machine at `b` works with its casing at `t` C: by `cooling::speed`, in dense hot air over what that air itself gives it.
    fn speed_at(&self, b: Block, t: f64) -> f64 {
        if self.air_pa(b) < co::DENSE_PA {
            return co::speed(t);
        }
        // (the air's own heat alone: rock by a magma chamber is hotter, and that counts)
        let round = self.air_c(b);
        let air = super::tick::felt_live(&self.world, self.skies(), self.world.block_centre(b)).map_or(round, |a| a.min(round));
        co::speed(t - (air - co::HOME_C).max(0.0))
    }

    /// `speed_at` the heat its casing has now: whole for one that has not warmed.
    pub(super) fn casing_speed(&self, b: Block) -> f64 {
        self.cool.heat.get(&key(b)).map_or(1.0, |t| self.speed_at(b, *t))
    }

    /// Whether something solid that is no machine (nor a multiblock's wall) stands over `b` within `cooling::ROOF_M`.
    fn roofed(&self, b: Block) -> bool {
        (1..=co::ROOF_M).any(|k| {
            let m = self.world.block(Block { pos: b.pos + IVec3::Z * k, ..b });
            MACHINES.of(m).is_none() && BLOCKS.get(m).is_some_and(|d| d.solid)
        })
    }

    /// The chip fab whose cell or body `c` is.
    fn fab_of(&self, c: Block) -> Option<Block> {
        if !self.world.loaded(c.body as usize) {
            return None;
        }
        let m = self.world.block(c);
        if is_fab(m) {
            return Some(c);
        }
        is_body(m).then(|| self.cool.fabs.iter().map(|k| unkey(*k)).find(|f| fab_cells(*f, self.world.block(*f)).contains(&c))).flatten()
    }

    /// Every cell of the machine at `b`: a chip fab's body too.
    fn machine_cells(&self, b: Block) -> Vec<Block> {
        if is_fab(self.world.block(b)) { fab_cells(b, self.world.block(b)) } else { vec![b] }
    }

    /// The cells of the casing the machine at `b` warms: a formed multiblock's every cell (ADR 0506), else its own.
    fn casing_cells(&self, b: Block) -> Vec<Block> {
        if engine::multiblocks::heart(self.world.block(b)).is_some_and(|h| h.2) { engine::multiblocks::cells_of(&self.world, b) } else { vec![b] }
    }

    /// The vacuum the machine at `b` has, Pa: a pump its own, a machine the best of the pumps on its faces, or its body's own where there is
    /// no air to speak of ([draft]: Luna's vacuum is free); None with neither.
    pub(super) fn vacuum(&self, b: Block) -> Option<f64> {
        if !self.world.loaded(b.body as usize) {
            return None;
        }
        let m = self.world.block(b);
        if is_pump(m) {
            return Some(self.cool.pa.get(&key(b)).copied().unwrap_or_else(|| self.air_pa(b)));
        }
        let cells = self.machine_cells(b);
        let pumps = cells.iter().flat_map(|c| pipes::FACES.map(|d| Block { pos: c.pos + d, ..*c })).filter(|n| is_pump(self.world.block(*n)));
        let pumped = pumps.map(|p| self.cool.pa.get(&key(p)).copied().unwrap_or_else(|| self.air_pa(p)));
        pumped.chain(Some(self.air_pa(b)).filter(|p| *p < co::FAB_PA)).min_by(f64::total_cmp)
    }

    /// The machines drawing power at the last step (a pump pumping down works nothing yet, but runs).
    pub(super) fn drawing(&self) -> impl Iterator<Item = PileKey> + '_ {
        self.cool.drawn.iter().filter(|d| *d.1 > 0.0).map(|d| *d.0)
    }

    /// Whether the vacuum pump at `b` has a machine on a face that wants its vacuum and has work.
    pub(super) fn pump_serves(&self, b: Block) -> bool {
        self.beside_pump(b).any(|(c, m)| RECIPES.furnace(m).is_some_and(|d| self.furnaces.get(&key(c)).is_some_and(|f| f.wants(d, &RECIPES).is_some())))
    }

    /// The machines that touch the pump at `b` and work in a vacuum, at work or not; none for a block that is no pump.
    pub(super) fn beside_pump(&self, b: Block) -> impl Iterator<Item = (Block, u16)> + '_ {
        let faces = if is_pump(self.world.block(b)) { &pipes::FACES[..] } else { &[] };
        faces.iter().map(move |d| Block { pos: b.pos + *d, ..b }).map(|c| self.fab_of(c).unwrap_or(c)).map(|c| (c, self.world.block(c))).filter(|(_, m)| needs(*m).is_some() && !is_pump(*m))
    }

    /// The share of its full power the machine `m` at `b` draws when its network gives it all: its casing's speed, and nothing while it
    /// waits on its vacuum (a pump draws to make it).
    pub(super) fn drawn_share(&self, b: Block, m: u16) -> f64 {
        let speed = self.casing_speed(b);
        let waits = !is_pump(m) && needs(m).is_some_and(|need| self.vacuum(b).is_none_or(|p| p > need));
        if waits { 0.0 } else { speed }
    }

    /// The share of its work the machine at `b` does of what it draws: a pump's tube only under `TUBE_PA`; a chip fab's good chips.
    pub(super) fn work_share(&self, b: Block) -> f64 {
        let m = self.world.block(b);
        let mut s = self.drawn_share(b, m);
        if is_pump(m) && self.vacuum(b).is_none_or(|p| p > co::TUBE_PA) {
            s = 0.0;
        }
        if is_fab(m) {
            s *= co::good(self.cool.air.get(&key(b)).copied().unwrap_or(co::OPEN_AIR));
        }
        s
    }

    /// Whether the machine `m` at `b` is a chip fab whose air, once looked at, spoils more than half its chips.
    pub(super) fn dusty(&self, b: Block, m: u16) -> bool {
        is_fab(m) && self.cool.air.get(&key(b)).is_some_and(|n| co::good(*n) < 0.5)
    }

    /// The reading of the machine at `at` (a chip fab's body reads as its fab), for the look-at panel; None for any other block.
    pub(super) fn gauge(&self, at: Block) -> Option<co::Gauge> {
        let b = self.fab_of(at).unwrap_or(at);
        let m = self.world.block(b);
        if !matches!(MACHINES.of(m).map(|r| r.kind), Some(power::Kind::Use { .. })) && !crate::luna::is_reactor(m) && !needs_loop(m) {
            return None;
        }
        let heat = self.cool.heat.get(&key(b)).copied().unwrap_or_else(|| self.air_c(b));
        // (the pressure to two figures, the heat whole: a reading sent only as it changes)
        let two = |p: f64| if p > 0.0 { let e = 10f64.powf(p.log10().floor() - 1.0); (p / e).round() * e } else { 0.0 };
        let pa = needs(m).and_then(|_| self.vacuum(b)).map(|p| two(p) as f32);
        let air = is_fab(m).then(|| {
            let n = self.cool.air.get(&key(b)).copied().unwrap_or(co::OPEN_AIR);
            ((co::iso(n) * 10.0).round() as f32 / 10.0, (co::good(n) * 100.0).round() as f32 / 100.0)
        });
        Some(co::Gauge { heat: heat.round() as f32, speed: ((self.speed_at(b, heat) * 100.0).round() / 100.0) as f32, pa, air })
    }

    /// The fabs placed and gone of this tick's edits: one placed gets its body where all 63 cells are air, else it comes back out as an
    /// item; a cell of one standing that is no longer its own takes the rest away (dug, the cell dug drops the fab).
    pub(super) fn fabs(&mut self, changed: &mut Vec<(Block, u16)>) {
        if self.cool.fabs.is_empty() && !changed.iter().any(|c| is_fab(c.1)) {
            return;
        }
        let body = BLOCKS.id("chip fab body");
        for (b, m) in changed.clone() {
            if !is_fab(m) || self.cool.fabs.contains(&key(b)) {
                continue;
            }
            let cells = fab_cells(b, m);
            if self.fab_room(&cells) {
                for &c in &cells[1..] {
                    self.world.set_block(c, body);
                    changed.push((c, body));
                }
                self.cool.fabs.insert(key(b));
            } else {
                self.world.set_block(b, AIR);
                changed.push((b, AIR));
                self.knock_off(b, m);
            }
        }
        let gone: Vec<PileKey> = self.cool.fabs.iter().copied().filter(|k| {
            let b = unkey(*k);
            // (a body not loaded reads as air: its fabs wait for it, as its furnaces do)
            if !self.world.loaded(b.body as usize) {
                return false;
            }
            let m = self.world.block(b);
            !is_fab(m) || fab_cells(b, m)[1..].iter().any(|c| self.world.block(*c) != body)
        }).collect();
        for k in gone {
            let b = unkey(k);
            self.cool.fabs.remove(&k);
            let m = self.world.block(b);
            // (its turn as it stood: the cells it set, the fab's own one gone too)
            let m = if is_fab(m) { m } else { self.fab_turn_of(b) };
            for c in fab_cells(b, m) {
                let n = self.world.block(c);
                if is_body(n) || c == b && is_fab(n) {
                    self.world.set_block(c, AIR);
                    changed.push((c, AIR));
                }
            }
            // the one fab it was, whatever took it (a dig pays nothing for its cells)
            self.knock_off(b, BLOCKS.id("chip fab"));
            self.cool.air.remove(&k);
        }
    }

    /// Whether a fab's `cells` (its own first) may stand: all on its face, over the floor and under the top, its body's cells air with
    /// no water, nobody, no animal and nothing lying or moving in them.
    fn fab_room(&self, cells: &[Block]) -> bool {
        let w = &self.world;
        if !cells.iter().all(|c| Shape::one(*c).fits(w)) {
            return false;
        }
        let body = &cells[1..];
        // shortcut: an animal is looked at by its feet' cell only; by its whole box if a tall one stands in a footprint
        body.iter().all(|c| w.block(*c) == AIR && !self.piles.contains_key(&key(*c)) && w.fluid_surface(w.block_centre(*c)).is_none())
            && !self.clients.iter().any(|p| !p.spectator && body.iter().any(|c| phys::holds(w, &p.phys, *c)))
            && !w.rigid.list.iter().any(|r| body.contains(&w.block_at(r.pos)))
            && !self.herds.all().any(|a| body.contains(&w.block_at(a.p.pos)))
    }

    /// The fab dug at `b`: the turn its body stands at, found from its body's cells (any of its four).
    fn fab_turn_of(&self, b: Block) -> u16 {
        let fab = BLOCKS.id("chip fab");
        let turns: Vec<u16> = std::iter::once(fab).chain(BLOCKS.placeable().filter(|d| d.upright() == fab && d.id != fab).map(|d| d.id)).collect();
        turns.into_iter().max_by_key(|&t| fab_cells(b, t)[1..].iter().filter(|c| is_body(self.world.block(**c))).count()).unwrap_or(fab)
    }

    /// The fabs a save's edits hold.
    pub(super) fn note_fabs(&mut self, edits: &[(Block, u16)]) {
        self.cool.fabs.extend(edits.iter().filter(|e| is_fab(e.1)).map(|e| key(e.0)));
    }

    /// The air at the chip fab at `b`, particles per m3: the cells of air its faces open on, filled to `ROOM_MAX`; shut in, a room with
    /// the air filters at work on its faces; else the open air. Its smog the sky's over it, its smoke the near air's in it.
    pub(super) fn fab_air(&self, b: Block) -> f64 {
        let cells = fab_cells(b, self.world.block(b));
        let solid = |c: Block| BLOCKS.get(self.world.block(c)).is_some_and(|d| d.solid);
        let mut seen: std::collections::HashSet<Block> = cells.iter().copied().collect();
        let mut todo: Vec<Block> = cells.iter().flat_map(|c| pipes::FACES.map(|d| Block { pos: c.pos + d, ..*c })).collect();
        let (mut room, mut filters, mut smoke, mut open) = (0usize, std::collections::HashSet::new(), 0.0, false);
        while let Some(c) = todo.pop() {
            if !seen.insert(c) {
                continue;
            }
            // (out past the reach or off the face: the open air, looked at no further; the walk goes deep first, so it gets there soon)
            if (c.pos - b.pos).abs().max_element() > ROOM_REACH || !Shape::one(c).fits(&self.world) {
                open = true;
                break;
            }
            if is_filter(self.world.block(c)) && self.elec.share(key(c)) > 0.0 {
                filters.insert(c);
            }
            if solid(c) {
                continue;
            }
            room += 1;
            if room > ROOM_MAX {
                open = true;
                break;
            }
            smoke += self.gas.breath_at(World::col(c), c.pos.z).map_or(0.0, |x| x.2);
            todo.extend(pipes::FACES.map(|d| Block { pos: c.pos + d, ..c }));
        }
        let smog = self.weather.as_ref().filter(|_| b.body == 0).map_or(1.0, |w| {
            let d = (self.world.block_centre(b) - self.world.bodies[0].centre).normalize();
            1.0 + w.tau(w.column(d)) as f64
        });
        let sealed = (!open).then_some((room as f64, filters.len() as f64));
        co::particles(sealed, smog, smoke / room.max(1) as f64)
    }

    /// The casings' heat and the pumps' pressure, by cell: what a save keeps ([draft], the developer 2026-12-18).
    pub(super) fn cooling_file(&self) -> (Vec<(Block, f64)>, Vec<(Block, f64)>) {
        let list = |m: &BTreeMap<PileKey, f64>| m.iter().map(|(k, v)| (unkey(*k), *v)).collect();
        (list(&self.cool.heat), list(&self.cool.pa))
    }

    /// A save's casings' heat and pumps' pressure; a cell that is no machine or pump now is dropped by the next second of cooling.
    pub(super) fn restore_cooling(&mut self, (heat, pa): &(Vec<(Block, f64)>, Vec<(Block, f64)>)) {
        self.cool.heat.extend(heat.iter().filter(|c| c.1.is_finite()).map(|c| (key(c.0), c.1)));
        self.cool.pa.extend(pa.iter().filter(|c| c.1.is_finite() && c.1 >= 0.0).map(|c| (key(c.0), c.1)));
    }

    /// The second of cooling, the pumps and the fabs' air (after the power step).
    pub(super) fn cooling(&mut self) {
        // (half a second after the power step, whose watts it goes by: both at once were the longest tick of a huge factory)
        if self.tick % TICK_HZ as u64 != TICK_HZ as u64 / 2 {
            return;
        }
        if self.elec.machines.is_empty() && self.cool.heat.is_empty() && self.pipes.cells.is_empty() {
            // (no machine, so no pump: a pump's pressure left from the last one gone is forgotten, not saved)
            self.cool.pa.clear();
            return;
        }
        let dt = 1.0;
        // the casings: those at work and those still warm
        let keys: BTreeSet<PileKey> = self.cool.drawn.keys().chain(self.cool.heat.keys()).copied().collect();
        // (the water cells a casing warms, a radiator and a tower: the networks the water stirs on)
        let mut seeds: Vec<Block> = Vec::new();
        let sinks: Vec<(Block, u16)> = self.pipes.cells.iter().filter(|c| pipes::is_radiator(*c.1) || is_tower(*c.1)).map(|c| (unkey(*c.0), *c.1)).collect();
        // (the water a loop-cooled machine counts: on a network with a radiator or a tower; a bare pipe's own cooling is no loop)
        // shortcut: found each second, only while such a machine is warm; cache it at the network's build if a base's pipes make it cost
        let mut looped_water = None;
        for k in keys {
            let b = unkey(k);
            let m = self.world.block(b);
            let watts = match MACHINES.of(m).map(|r| r.kind) {
                Some(power::Kind::Use { watts, .. }) => watts,
                Some(power::Kind::Dynamo { watts }) if crate::luna::is_reactor(m) || needs_loop(m) => watts,
                // (a multiblock's heart parted keeps its casing's heat, cooling, for when it forms again)
                _ if engine::multiblocks::heart(m).is_some() && self.cool.heat.contains_key(&k) => 0.0,
                _ => {
                    self.cool.heat.remove(&k);
                    continue;
                }
            };
            let air = self.air_c(b);
            let t = self.cool.heat.get(&k).copied().unwrap_or(air);
            let waste = waste_of(m) * watts * self.cool.drawn.get(&k).copied().unwrap_or(0.0);
            // (a multiblock's casing is all its cells, ADR 0506: each cell a casing's capacity and air, the water on any outer face; one
            // that needs its loop has one cell's capacity and `LOOP_AIR` of its air, the water still on any face)
            let cells = self.casing_cells(b);
            let looped = needs_loop(m);
            let n = if looped { 1.0 } else { cells.len() as f64 };
            let seen = if looped { t - LOOP_AIR * (t - air) } else { air };
            let outer: Vec<Block> = cells.iter().flat_map(|c| pipes::FACES.map(|d| Block { pos: c.pos + d, ..*c })).filter(|c| !cells.contains(c)).collect();
            // (ammonia radiators: each a face held at the air's own heat, and like any heat pipe no way in for it; no more
            // than keep the step steady)
            let dry = if t <= air { 0 } else { outer.iter().filter(|c| is_ammonia(self.world.block(**c))).count().min(co::AMMONIA_MAX) };
            let ok = |c: &Block| !looped || looped_water.get_or_insert_with(|| self.pipes.net.joined(&sinks.iter().map(|s| s.0).collect::<Vec<_>>())).contains(c);
            let water: Vec<(Block, f64)> = outer.into_iter().filter(ok).filter_map(|c| Some((c, self.pipes.net.temp(c)? as f64))).collect();
            let (t, took) = co::casing(t, seen, waste / n, &water.iter().map(|w| w.1).chain(std::iter::repeat_n(air, dry)).collect::<Vec<_>>(), dt);
            // (`casing` books the water's J against one cell's capacity; n cells share it)
            let t = t + took.iter().sum::<f64>() * (1.0 - 1.0 / n) / co::C_CASE;
            for ((c, _), j) in water.iter().zip(took) {
                let h = self.pipes.net.heat(*c).unwrap_or(0);
                let n = co::whole(self.cool.rest.entry(key(*c)).or_default(), j / co::WATER_J_K);
                self.pipes.net.set_heat(*c, h + n);
                seeds.push(*c);
            }
            // (one at rest at its air's heat is forgotten, and counts as cold: not where that is too hot to work, or it would start again each second)
            if waste == 0.0 && (t - air).abs() < 0.5 && air <= co::HOT {
                self.cool.heat.remove(&k);
            } else {
                self.cool.heat.insert(k, t);
            }
        }
        // the water: stirred along its loops, a radiator's given to the air, a tower's boiled into the sky
        let cells = sinks;
        seeds.extend(cells.iter().map(|c| c.0));
        if !seeds.is_empty() {
            self.pipes.net.mix(&seeds);
        }
        let pipes = &self.pipes.cells;
        self.cool.rest.retain(|k, _| pipes.contains_key(k));
        self.cool.owed.retain(|k, _| pipes.get(k).is_some_and(|m| is_tower(*m)));
        for (b, m) in cells {
            let (Some(units), Some(t), Some(h)) = (self.pipes.net.units(b), self.pipes.net.temp(b), self.pipes.net.heat(b)) else { continue };
            let air = self.air_c(b);
            // (a tower boils off water only)
            if is_tower(m) && self.pipes.net.water(b) == Some(units) {
                let (boil, shed) = co::tower(units as f64, t as f64, air, dt);
                self.cool.shed += shed;
                let n = co::whole(self.cool.rest.entry(key(b)).or_default(), shed / co::WATER_J_K);
                self.pipes.net.set_heat(b, h - n);
                let owed = self.cool.owed.entry(key(b)).or_default();
                *owed += boil;
                let n = (owed.floor() as i64).min(units);
                if n > 0 {
                    *owed -= n as f64;
                    self.pipes.net.add(b, -n);
                    self.book_steam(n);
                    self.cool.boiled += n;
                }
            } else {
                // (a radiator gives `RADIATES` times a bare pipe's share of its heat over the air's, as `pipes::Pipes::cool` takes a pipe's)
                let rest = (air.round() as i64).max(pipes::COLD) * units;
                if h > rest {
                    self.pipes.net.set_heat(b, h - (h - rest) / co::RADIATES);
                }
            }
        }
        // the pumps (by their row first: belts are machines too, and there are thousands)
        let pumps: Vec<Block> = self.elec.machines.iter().filter(|m| is_pump(*m.1)).map(|m| unkey(*m.0)).filter(|b| is_pump(self.world.block(*b))).collect();
        self.cool.pa.retain(|k, _| pumps.contains(&unkey(*k)));
        for b in pumps {
            let air = self.air_pa(b);
            let p = self.cool.pa.get(&key(b)).copied().unwrap_or(air);
            let share = self.cool.drawn.get(&key(b)).copied().unwrap_or(0.0);
            self.cool.pa.insert(key(b), co::pump(p, air, share, dt));
        }
        // the fabs' air
        // (each in its own second of `ROOM_S`, by its cell: not all on one tick)
        let now = self.tick / TICK_HZ as u64;
        let due: Vec<Block> = self.cool.fabs.iter().map(|k| unkey(*k)).filter(|b| self.world.loaded(b.body as usize) && (now + cell_hash(*b, 0)).is_multiple_of(ROOM_S)).collect();
        for b in due {
            let a = self.fab_air(b);
            self.cool.air.insert(key(b), a);
        }
    }
}
