//! Server: Luna's industry ([draft]). The regolith harvester strips loose dust from a square round itself, a block at a time by its power
//! share, into the holder or chute behind it. The reactors (thorium, fusion) are dynamos with no shaft: each gives its watts while fuel is
//! in it, slowed by its casing's heat (`cooling`), and burns its fuel only for the share it is asked for.
//! The mass driver throws cargo off a body with no air to a cargo catcher on another, for nothing but electricity.
//! Nothing of it is saved: a harvester looks over its square again after a load.
use super::*;
use engine::ship;
use engine::power::{Kind, MACHINES};
use engine::recipes::RECIPES;
use glam::IVec3;
use std::collections::HashSet;

/// How far a harvester strips on each axis, m, and how many blocks down from the layer it stands beside (taste defaults).
const REACH: i32 = 12;
const DEEP: i32 = 4;
/// Seconds a block of dust takes at full power (taste default: a mare's square in some 40 minutes).
const STRIP_S: f32 = 1.0;
/// Cells it looks at in one go at most, and the seconds it rests after a whole look round found nothing.
const LOOKS: u32 = 256;
const REST_S: u64 = 10;

/// A harvester's work: the next cell of its square to look at, how many it looked at since it last found dust, the seconds on the block it is
/// at, and the tick it looks again after finding none.
#[derive(Default, Clone, Copy)]
pub(super) struct Strip {
    next: u32,
    empty: u32,
    secs: f32,
    rests: u64,
}

/// The heat of the air in a habitat air unit's room, C, the oxygen a cubic metre of it takes, kg (a fifth of Terra's air), and an ape's
/// breath, kg/s (the suit's half a kilogram in 20 minutes).
pub(crate) const ROOM_C: f32 = 20.0;
pub(super) const FILL_KG: f64 = 0.28;
pub(super) const BREATH_KG: f64 = 0.5 / 1200.0;
/// Seconds between the breaths' draws: a tank counts whole grams, and an ape's 12 s are 5 of them.
pub(super) const BREATH_S: u64 = 12;
/// The most cells a room may have, and how far from its unit on any axis it may go: more or further, and it is the open.
pub(super) const ROOM_MAX: usize = 4096;
const ROOM_REACH: i32 = 20;

const SIDE: u32 = (2 * REACH + 1) as u32;
const CELLS: u32 = SIDE * SIDE * DEEP as u32;

/// Seconds of full power a shot of the mass driver takes, and the cells before its muzzle that must be open (taste defaults: a stack every
/// ten seconds at 100 kW, a megajoule each).
const SHOT_S: f32 = 10.0;
const MUZZLE: i32 = 8;

/// Whether `m` is a mass driver, any turn, or a cargo catcher. (These ids are kept: asked of every wired block every tick, thousands of belts among them,
/// and looked up by name each time they were a sixth of a big factory's tick.)
pub(super) fn is_driver(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("mass driver"));
    BLOCKS.get(m).is_some_and(|d| d.upright() == *ID)
}
pub(super) fn is_catcher(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("cargo catcher"));
    m == *ID
}

/// Whether `m` is a regolith harvester, any turn.
pub(super) fn is_harvester(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("regolith harvester"));
    BLOCKS.get(m).is_some_and(|d| d.upright() == *ID)
}

/// The dusts a harvester's buckets lift: loose, no rock among them.
fn dust(m: u16) -> bool {
    ["regolith", "mare regolith", "fresh regolith", "mars regolith", "mercury regolith", "hollow dust", "soot sand"].iter().any(|n| BLOCKS.id(n) == m)
}

/// Whether `m` is a habitat air unit.
pub(super) fn is_habitat(m: u16) -> bool {
    static ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("habitat air unit"));
    m == *ID
}

/// `kg` of oxygen drawn from the tanks in `slots`, a tank drawn dry its empty one; false, and nothing drawn, when they hold less. The items
/// that went and came, for the ledger.
pub(super) fn draw_oxygen(slots: &mut [Slot], kg: f64) -> Option<Vec<(u16, i64)>> {
    let holds = |s: &Slot| oxygen(std::slice::from_ref(s));
    if oxygen(slots) < kg {
        return None;
    }
    let (mut left, mut moved) = (kg, Vec::new());
    for s in slots.iter_mut() {
        let take = holds(s).min(left);
        let Some(t) = s.filter(|_| take > 0.0) else { continue };
        let Some((empty, _)) = ITEMS.get(t.item).and_then(|d| d.breathes) else { continue };
        left -= take;
        // (a tank short of a gram is empty)
        *s = Some(if holds(s) - take < 1e-3 {
            moved.extend([(t.item, -1), (empty, 1)]);
            Stack::new(empty, 1)
        } else {
            Stack { payload: t.payload + (take * 1000.0).round() as u64, ..t }
        });
    }
    Some(moved)
}

/// The oxygen in the tanks in `slots`, kg.
pub(super) fn oxygen(slots: &[Slot]) -> f64 {
    slots.iter().flatten().filter_map(|t| Some(ITEMS.get(t.item)?.breathes?.1 - t.payload as f64 / 1000.0)).sum()
}

/// The share of their oxygen the tanks in `chests` still hold, an empty one counted.
pub(super) fn oxygen_share<'a>(chests: impl Iterator<Item = &'a Vec<Slot>>) -> f32 {
    let (mut has, mut most) = (0.0, 0.0);
    for t in chests.flatten().flatten() {
        if let Some((_, kg)) = ITEMS.get(t.item).and_then(|d| d.breathes) {
            (has, most) = (has + (kg - t.payload as f64 / 1000.0).max(0.0), most + kg);
        } else if let Some(kg) = ITEMS.all().filter_map(|i| ITEMS.get(i)?.breathes).find(|b| b.0 == t.item).map(|b| b.1) {
            most += kg;
        }
    }
    if most > 0.0 { ((has / most * 100.0).round() / 100.0) as f32 } else { 0.0 }
}

/// Whether any tank in `slots` holds oxygen.
pub(super) fn has_oxygen(slots: &[Slot]) -> bool {
    slots.iter().flatten().any(|t| ITEMS.get(t.item).and_then(|d| d.breathes).is_some_and(|b| b.1 * 1000.0 > t.payload as f64))
}

/// Whether `m` is a reactor: a dynamo that burns fuel (its block has works, data/recipes.toml; not one that `generates`, which
/// burns a fuel in its fire).
pub(super) fn is_reactor(m: u16) -> bool {
    matches!(MACHINES.of(m).map(|r| r.kind), Some(Kind::Dynamo { .. })) && RECIPES.furnace(m).is_some_and(|d| !d.generates)
}

impl Server {
    /// Where a machine that faces a way (a drill's head, a harvester's wheel) puts what it digs: the cell behind it, or its own when that
    /// is over its face's edge.
    pub(super) fn behind(&self, b: Block) -> Block {
        let t = engine::edit::TURNS[BLOCKS.get(self.world.block(b)).map_or(0, |d| d.turn as usize) % 4];
        let (n, back) = (self.world.bodies[b.body as usize].n, b.pos - IVec3::new(t[0], t[1], 0));
        if (0..n).contains(&back.x) && (0..n).contains(&back.y) { Block { pos: back, ..b } } else { b }
    }

    /// The `i`th cell of the square of the harvester at `b`: the layer it stands in first, then down; None within a block of itself (it would
    /// dig its own footing), or off its face or under the floor.
    fn strip_cell(&self, b: Block, i: u32) -> Option<Block> {
        let (x, y, z) = ((i % SIDE) as i32 - REACH, (i / SIDE % SIDE) as i32 - REACH, (i / (SIDE * SIDE)) as i32);
        let c = Block { pos: b.pos + IVec3::new(x, y, -z), ..b };
        let n = self.world.bodies[b.body as usize].n;
        let ok = x.abs().max(y.abs()) > 1 && (0..n).contains(&c.pos.x) && (0..n).contains(&c.pos.y) && !self.world.closed_floor(c);
        ok.then_some(c)
    }

    /// Whether the harvester may lift the block of `c`: dust with nothing on it (so nothing standing, no rail and no machine loses its
    /// footing).
    fn strips(&self, c: Block) -> bool {
        dust(self.world.block(c)) && self.world.block(Block { pos: c.pos + IVec3::Z, ..c }) == AIR
    }

    /// The dust the harvester at `b` lifts next, with room for it behind; it looks on from where it was, `LOOKS` cells at a time, and draws
    /// on while it looks.
    pub(super) fn strip_next(&mut self, b: Block) -> bool {
        let k = key(b);
        let mut st = self.strips.get(&k).copied().unwrap_or_default();
        if self.tick < st.rests {
            return false;
        }
        let mut found = false;
        for _ in 0..LOOKS {
            if self.strip_cell(b, st.next).is_some_and(|c| self.strips(c)) {
                (found, st.empty) = (true, 0);
                break;
            }
            (st.next, st.empty) = ((st.next + 1) % CELLS, st.empty + 1);
            if st.empty >= CELLS {
                st = Strip { rests: self.tick + REST_S * TICK_HZ as u64, ..Default::default() };
                break;
            }
        }
        let rests = st.rests > self.tick;
        self.strips.insert(k, st);
        if !found {
            return !rests;
        }
        let m = self.strip_cell(b, st.next).map_or(AIR, |c| self.world.block(c));
        self.room_for(self.down_chutes(self.behind(b)), (m, 1))
    }

    /// What the harvester at `b` lifts next, as `dig_ahead` tells a digger's.
    pub(super) fn strip_ahead(&self, b: Block) -> Option<Option<(u16, u16)>> {
        let st = self.strips.get(&key(b))?;
        if self.tick < st.rests {
            return Some(None);
        }
        self.strip_cell(b, st.next).filter(|c| self.strips(*c)).map(|c| Some((self.world.block(c), 1)))
    }

    /// Every harvester at work a tick on by its power share: a block lifted is this tick's edit, and goes into the holder (or down the chute)
    /// behind the harvester, or lies there.
    pub(super) fn harvesting(&mut self, changed: &mut Vec<(Block, u16)>) {
        self.strips.retain(|k, _| is_harvester(self.world.block(unkey(*k))));
        let at_work: Vec<PileKey> = self.elec.working().filter(|k| is_harvester(self.world.block(unkey(*k)))).collect();
        for k in at_work {
            let b = unkey(k);
            let share = self.elec.share(k);
            let Some(st) = self.strips.get_mut(&k) else { continue };
            st.secs = (st.secs + self.dt as f32 * share).min(STRIP_S);
            if st.secs < STRIP_S || !self.strip_next(b) {
                continue;
            }
            let next = self.strips[&k].next;
            let Some(c) = self.strip_cell(b, next).filter(|c| self.strips(*c)) else { continue };
            if let Some(st) = self.strips.get_mut(&k) {
                st.secs = 0.0;
            }
            let item = self.world.block(c);
            self.world.set_block(c, AIR);
            changed.push((c, AIR));
            // (booked as a hand's dig books what it takes)
            *self.item_made.entry(item).or_default() += 1;
            self.factory.note(self.tick, k, self.world.block(unkey(k)), &[(item, 1)]);
            self.alarms.made(self.tick, k, &[(item, 1)]);
            let behind = self.behind(b);
            let left = self.fill(self.down_chutes(behind), Stack::new(item, 1));
            if left > 0 {
                self.lay(behind, vec![Stack::new(item, left)], (0, 0));
            }
        }
    }

    /// The share of its watts the reactor `m` at `b` can give now: its casing's speed while fuel is in it and room for the spent, else
    /// nothing. None for any other block.
    pub(super) fn reactor(&self, b: Block, m: u16) -> Option<f64> {
        let def = RECIPES.furnace(m).filter(|_| is_reactor(m))?;
        let fuelled = self.furnaces.get(&key(b)).is_some_and(|f| f.wants(def, &RECIPES).is_some());
        Some(if fuelled { self.casing_speed(b) } else { 0.0 })
    }

    /// The share of its full rate the reactor at `b` burns its fuel at: what it can give at the share its network asks. None for any other.
    pub(super) fn reactor_burns(&self, b: Block, m: u16) -> Option<f64> {
        Some(self.reactor(b, m)? * self.elec.asked(key(b)))
    }

    /// The sealed rooms the faces of the unit at `b` open on: each face's air filled out to its walls on its own (a unit set in a wall keeps
    /// the room on its one side, not the open on its other). A closed door is a wall, an open one a way out.
    /// shortcut: a room over the edge of a cube face never seals; walk over it as `phys` does if someone builds there.
    fn rooms_of(&self, b: Block) -> HashSet<Block> {
        let wall = |c: Block| BLOCKS.get(self.world.block(c)).is_some_and(|d| d.solid);
        // (a ship's life support keeps the whole of its ship, landed as in flight)
        let reach = if ship::is_air(self.world.block(b)) { ship::LONGEST } else { ROOM_REACH };
        let mut rooms = HashSet::new();
        for d in engine::pipes::FACES {
            let from = Block { pos: b.pos + d, ..b };
            if wall(from) || rooms.contains(&from) {
                continue;
            }
            let (mut seen, mut todo) = (HashSet::from([from]), vec![from]);
            let mut open = false;
            while let Some(c) = todo.pop() {
                if (c.pos - b.pos).abs().max_element() > reach || seen.len() > ROOM_MAX || !Shape::one(c).fits(&self.world) {
                    open = true;
                    break;
                }
                for n in engine::pipes::FACES.map(|d| Block { pos: c.pos + d, ..c }) {
                    if n != b && !wall(n) && seen.insert(n) {
                        todo.push(n);
                    }
                }
            }
            if !open {
                rooms.extend(seen);
            }
        }
        rooms
    }

    /// The habitat air units' second ([draft]), and that of a landed ship's life support, which needs no wire: each with power looks at its rooms, fills what is new in them with oxygen from the tanks in
    /// it, and draws what the apes inside breathe. A room opened, unpowered or out of oxygen is the open again, its air gone.
    pub(super) fn habitats(&mut self) {
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let units: Vec<Block> = self.elec.machines.iter().filter(|m| is_habitat(*m.1)).map(|m| unkey(*m.0)).chain(self.chests.keys().map(|k| unkey(*k)).filter(|b| ship::is_air(self.world.edit(*b).unwrap_or(AIR)))).filter(|b| self.world.loaded(b.body as usize)).collect();
        if units.is_empty() && self.rooms.is_empty() {
            return;
        }
        let breath = self.tick.is_multiple_of(BREATH_S * TICK_HZ as u64);
        let was = std::mem::take(&mut self.rooms);
        let kept: HashSet<Block> = was.values().flatten().copied().collect();
        for b in units {
            // (a ship's runs off its own fuel cell)
            if self.elec.share(key(b)) <= 0.5 && !ship::is_air(self.world.block(b)) {
                continue;
            }
            // (a room another unit already keeps is not paid for twice, nor one looked for with no oxygen to fill it)
            let kept_by = |c: Block| self.rooms.values().any(|r| r.contains(&c));
            let mut open = engine::pipes::FACES.iter().map(|d| Block { pos: b.pos + *d, ..b }).filter(|c| !BLOCKS.get(self.world.block(*c)).is_some_and(|d| d.solid)).peekable();
            if open.peek().is_some() && open.all(kept_by) || self.chests.get(&key(b)).is_none_or(|s| !has_oxygen(s)) {
                continue;
            }
            // (a cell another unit holds already is paid for: a second unit is a spare)
            let mut cells = self.rooms_of(b);
            cells.retain(|c| !self.rooms.values().any(|r| r.contains(c)));
            // (after a load the rooms are as they were left: full)
            let fresh = if self.rooms_full.contains(&key(b)) { 0 } else { cells.iter().filter(|c| !kept.contains(c)).count() };
            let eyes = |c: &Client| self.world.block_at(c.phys.pos + phys::up(&self.world, c.phys.pos) * phys::EYE);
            let inside = self.clients.iter().filter(|c| c.vitals.dead.is_none() && !c.creative && !c.spectator && cells.contains(&eyes(c))).count();
            let kg = fresh as f64 * FILL_KG + if breath { inside as f64 * BREATH_KG * BREATH_S as f64 } else { 0.0 };
            let Some(moved) = self.chests.get_mut(&key(b)).and_then(|s| draw_oxygen(s, kg)) else { continue };
            for (item, d) in moved {
                *self.item_made.entry(item).or_default() += d;
                *self.matter_out.entry("breathed").or_default() -= d as f64 * engine::recipes::mass(item);
            }
            self.rooms_full.remove(&key(b));
            if !cells.is_empty() {
                self.rooms.insert(key(b), cells);
            }
        }
        self.world.rooms = self.rooms.values().flatten().copied().collect();
    }

    /// Whether `c` is in a room that was full when the world was saved and that `habitats` has not looked at since (once a second): its unit has oxygen,
    /// and its power, unless none was reckoned yet.
    pub(super) fn room_waits(&self, c: Block) -> bool {
        let ready = |b: Block| ship::is_air(self.world.block(b)) || self.elec.shares_at(key(b)).is_none_or(|s| s > 0.5);
        self.rooms_full.iter().map(|k| unkey(*k)).filter(|b| b.body == c.body && self.world.loaded(b.body as usize) && (b.pos - c.pos).abs().max_element() <= ship::LONGEST)
            .any(|b| ready(b) && self.chests.get(&key(b)).is_some_and(|s| has_oxygen(s)) && self.rooms_of(b).contains(&c))
    }

    /// The end of the rail of the mass driver at `b` its cargo leaves by, the cell furthest from its interface.
    fn muzzle(&self, b: Block) -> Block {
        engine::multiblocks::cells_of(&self.world, b).into_iter().max_by_key(|c| (c.pos - b.pos).abs().element_sum()).unwrap_or(b)
    }

    /// Whether the mass driver at `b` could shoot: no air to speak of round it, nothing solid before its muzzle (the end of its rail away from
    /// its interface).
    fn clear(&self, b: Block) -> bool {
        let far = self.muzzle(b);
        let along = (far.pos - b.pos).signum();
        let n = self.world.bodies[b.body as usize].n;
        let open = |k: i32| {
            let c = Block { pos: far.pos + along * k, ..far };
            // (over the face's edge the rail points at the sky)
            !(0..n).contains(&c.pos.x) || !(0..n).contains(&c.pos.y) || !BLOCKS.solid(self.world.block(c))
        };
        along != IVec3::ZERO && self.vacuum(b).is_some_and(|p| p < engine::cooling::FAB_PA) && (1..=MUZZLE).all(open)
    }

    /// Whether the air unit at `b` stands at a room another one keeps.
    pub(super) fn beside_kept(&self, b: Block) -> bool {
        engine::pipes::FACES.iter().any(|d| self.world.rooms.contains(&Block { pos: b.pos + *d, ..b }))
    }

    /// Whether a closed room lies at the air unit at `b`.
    pub(super) fn finds_room(&self, b: Block) -> bool {
        !self.rooms_of(b).is_empty()
    }

    /// What keeps the mass driver at `b` from throwing at all, with power or without (`doing`).
    pub(super) fn cannot_throw(&self, b: Block) -> Option<&'static str> {
        if self.vacuum(b).is_none_or(|p| p >= engine::cooling::FAB_PA) {
            return Some("Needs a world with no air: here the air would stop what it throws");
        }
        if !self.clear(b) {
            return Some("Needs a clear way: take away what stands before the end of its rail");
        }
        self.chests.get(&key(b)).is_none_or(|c| c.iter().all(Option::is_none)).then_some("Needs cargo: put in it what is to be thrown")
    }

    /// How the mass driver at `b` with power, cargo and a clear way does.
    pub(super) fn throws(&self, b: Block) -> String {
        let shot = self.shots.get(&key(b)).copied().unwrap_or(0.0) / SHOT_S;
        let catches = self.elec.machines.iter().any(|m| is_catcher(*m.1) && m.0.0 != b.body && self.elec.share(*m.0) > 0.5) || self.catches_over(b.body as usize);
        match () {
            _ if !catches => "Needs a cargo catcher with power, on another world or a ship over this one".into(),
            _ if shot < 1.0 => "Charges its next throw".into(),
            _ => "Waits for room in a cargo catcher".into(),
        }
    }

    /// Whether the mass driver at `b` draws: cargo in it, a clear way and its shot not charged yet.
    pub(super) fn shot_charges(&self, b: Block) -> bool {
        self.shots.get(&key(b)).copied().unwrap_or(0.0) < SHOT_S && self.chests.get(&key(b)).is_some_and(|c| c.iter().any(Option::is_some)) && self.clear(b)
    }

    /// The mass drivers' tick ([draft]): each charges by its power share, and charged throws the first stack in it to the cargo catchers with
    /// power on other bodies, the first with room first; what none has room for stays, looked at again each second.
    /// shortcut: the cargo is there at once, not days on its way, so nothing in flight is to be saved; the pack seen leaving is the client's own (`Event::Shot`).
    pub(super) fn drivers(&mut self) {
        let dt = self.dt as f32;
        let on: Vec<(PileKey, bool)> = self.elec.machines.iter().filter(|m| is_driver(*m.1) || is_catcher(*m.1)).map(|m| (*m.0, is_driver(*m.1))).filter(|k| self.world.loaded(k.0.0 as usize)).collect();
        self.shots.retain(|k, _| on.contains(&(*k, true)));
        for &(k, _) in on.iter().filter(|k| k.1) {
            let share = self.elec.share(k);
            let shot = self.shots.entry(k).or_default();
            *shot = (*shot + dt * share).min(SHOT_S);
            if *shot < SHOT_S || !self.tick.is_multiple_of(TICK_HZ as u64) || !self.clear(unkey(k)) {
                continue;
            }
            let Some((i, all)) = self.chests.get(&k).and_then(|c| c.iter().enumerate().find_map(|(i, s)| Some((i, (*s)?)))) else { continue };
            // (a ship over this very world first: it came for it, `works`)
            let mut left = self.caught_aboard(unkey(k).body as usize, all);
            for &(to, _) in on.iter().filter(|c| !c.1 && c.0.0 != k.0) {
                if left > 0 && self.elec.share(to) > 0.5 {
                    let was = std::mem::replace(&mut left, 0);
                    left = self.fill(unkey(to), Stack { n: was, ..all });
                    if left < was {
                        self.events.push(Event::Shot { at: unkey(to), dir: [0.0; 3] });
                    }
                }
            }
            if left < all.n {
                self.chests.get_mut(&k).unwrap()[i] = (left > 0).then_some(Stack { n: left, ..all });
                self.shots.insert(k, 0.0);
                let (b, at) = (unkey(k), self.muzzle(unkey(k)));
                let dir = (self.world.block_centre(at) - self.world.block_centre(b)).normalize_or_zero();
                self.events.push(Event::Shot { at, dir: dir.as_vec3().to_array() });
            }
        }
    }
}
