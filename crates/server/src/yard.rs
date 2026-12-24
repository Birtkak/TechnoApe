//! Server: the yards in orbit (ADR 0616): what a space elevator is for. Where its cabin stops, at the balance height, stands a rigid build with a
//! floor of plates: the berth, as long as the stage allows (`data/elevator.toml` `yard`). Ships are built on it block by block as on a pad
//! on the ground, at any weight; the cockpit takes one out of the yard (`take_out`), and docked in its berth again it can be set down and built on
//! (`lay_up`). What is built beside the berth stays: a station. One the ground could not carry (`Craft::orbit`) never lands.
//! Its store is a chest kept under a cell of the elevator's column, asking as a pod pad does: the elevator keeps up to `ASKS` stacks of each thing
//! in it, whoever builds takes from it, and the ships' fuel comes out of it.
//! shortcut: machines do not work in a yard, as aboard a station: a rigid body's cells are only blocks. What a ship's chests held waits for it.
use super::*;
use crate::ships::{bring, fitted, Moored, Ship};
use engine::blocks::AIR;
use engine::rigid::Rigid;
use engine::ship::{self, Dock, SHIPS};
use engine::tether::{self, Tether, RULES, YARD_ACROSS as WIDE, YARD_HIGH, YARD_PORCH as PORCH, YARD_WIDE};
use glam::{DMat3, DQuat, IVec3};
use std::collections::HashSet;

/// The desk, the cabin's door and the store on the porch, and where one who comes up stands, from the yard's corner.
pub(super) const DESK: IVec3 = tether::YARD_DESK;
const DOOR: IVec3 = IVec3::new(2, WIDE / 2, 1);
const STORE: IVec3 = IVec3::new(2, WIDE / 2 + 3, 1);
const STAND: DVec3 = DVec3::new(4.5, WIDE as f64 / 2.0 + 0.5, 1.02);
/// Whoever is this far under the floor, or this far off, is drawn back by the line; farther than `LOST` it is another's fall.
const UNDER: f64 = 12.0;
const ASIDE: f64 = 60.0;
const LOST: f64 = 400.0;
/// How far beside, under and past the yard at its longest a station is built, blocks: with it the yard's box stays under `rigid::MAX_CELLS` at
/// every stage, however it is built on.
const ROUND: i32 = 7;
/// No cell of a save's yard is further from its corner than this.
pub(super) const FAR: i32 = 1024;

/// What the ship set down in a yard held, by cell from the yard's corner: only blocks stand there.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Laid {
    /// The box it stood in, from its first cell to its last.
    pub lo: IVec3,
    pub hi: IVec3,
    pub fuel: f64,
    pub chests: Vec<(IVec3, Vec<Slot>)>,
    pub furnaces: Vec<(IVec3, engine::furnace::Furnace)>,
    pub charge: Vec<(IVec3, f64)>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Yard {
    /// The anchor it hangs over, its rigid body and how long its berth is.
    pub at: Block,
    pub body: u32,
    pub long: i32,
    pub laid: Vec<Laid>,
}

/// The yards as saved, and the ships in flight that were built in one: their body, yard and place, and whether they are too big to land.
pub type YardsFile = (Vec<Yard>, Vec<(u32, Moored, bool)>);

/// The block the yard itself has at `c` from its corner, with a berth of `long`; None: a place to build.
pub(super) fn own(c: IVec3, long: i32) -> Option<u16> {
    let id = |s: &str| BLOCKS.id(s);
    if !(0..PORCH + long).contains(&c.x) || !(0..WIDE).contains(&c.y) {
        return None;
    }
    let rail = c.y == 0 || c.y == WIDE - 1;
    match c {
        DESK => Some(id("elevator control desk")),
        DOOR => Some(id("elevator cabin door")),
        STORE => Some(id("pod pad")),
        _ if c.z == 1 && rail && c.x % 8 == 3 => Some(id("blue lamp")),
        _ if c.z != 0 => None,
        _ if rail || c.x < PORCH => Some(id("steel")),
        // (the berth: plates between striped edges, a striped line across it every 16 m with lamps let into it)
        _ if (c.x - PORCH) % 16 == 0 && c.y % 5 == 1 && c.y > 1 && c.y < YARD_WIDE => Some(id("blue lamp")),
        _ if c.y == 1 || c.y == YARD_WIDE || (c.x - PORCH) % 16 == 0 => Some(*ship::PAD_ID),
        _ => Some(id("titanium plating")),
    }
}

/// The berth at the elevator's last stage.
fn longest() -> i32 {
    RULES.stages.iter().map(|s| s.yard).max().unwrap_or(1)
}

/// Whether `c` is near enough to a yard to be built on, whatever its stage.
fn near(c: IVec3) -> bool {
    let long = longest();
    c.cmpge(IVec3::splat(-ROUND)).all() && c.cmplt(IVec3::new(PORCH + long + ROUND, WIDE + ROUND, YARD_HIGH + 1)).all()
}

/// Whether `c` is in the berth, over its pads.
pub(super) fn berths(c: IVec3, long: i32) -> bool {
    (PORCH..PORCH + long).contains(&c.x) && (1..=YARD_WIDE).contains(&c.y) && c.z >= 1
}

/// The yard's corner in its body's cells: the desk's cell less its place (what is built on may have moved it).
static DESK_ID: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| BLOCKS.id("elevator control desk"));

pub(super) fn corner(b: &Rigid) -> Option<IVec3> {
    let k = b.cells.iter().position(|m| *m == *DESK_ID)? as i32;
    Some(IVec3::new(k % b.dims.x, k / b.dims.x % b.dims.y, k / (b.dims.x * b.dims.y)) - DESK)
}

/// The cell a yard's store is kept under: the top of the column its elevator's anchor stands in, where nothing is ever built.
pub(super) fn store(w: &World, at: Block) -> Block {
    Block { pos: IVec3::new(at.pos.x, at.pos.y, w.bodies[at.body as usize].layers - 1), ..at }
}

/// The ship the block in cell `at` of yard body `r` is of, its corner at `o`: what stands over the berth of `long` and is joined to it. (The pads
/// themselves and what is beside them are no part of it.)
pub(super) fn joined(r: &Rigid, o: IVec3, long: i32, at: IVec3) -> HashSet<IVec3> {
    let mut ours = HashSet::from([at]);
    let mut todo = vec![at];
    while let Some(c) = todo.pop() {
        for n in engine::pipes::FACES.map(|d| c + d) {
            if r.cell(n) != AIR && berths(n - o, long) && own(n - o, long).is_none() && ours.insert(n) {
                todo.push(n);
            }
        }
    }
    ours
}

impl Server {
    pub(super) fn is_yard(&self, id: u32) -> bool {
        self.lifters.yards.values().any(|y| y.body == id)
    }

    /// The yard whose store is kept under `b`.
    fn yard_of_store(&self, b: Block) -> Option<&Yard> {
        self.lifters.yards.values().find(|y| y.at.body == b.body && store(&self.world, y.at) == b)
    }

    pub(super) fn is_store(&self, b: Block) -> bool {
        self.yard_of_store(b).is_some()
    }

    /// Whether the feet at `p` reach the store kept under `b`.
    pub(super) fn reaches_store(&self, b: Block, p: DVec3) -> bool {
        let at = self.yard_of_store(b).and_then(|y| self.world.rigid.get(y.body)).and_then(|r| Some(r.to_world((corner(r)? + STORE).as_dvec3() + 0.5)));
        at.is_some_and(|q| q.distance(p) <= items::BENCH_REACH)
    }

    /// The yard of the elevator at `b`, whose tether is `t`, built when its first stage stands and made longer with each after it.
    pub(super) fn grow_yard(&mut self, b: Block, t: &Tether) {
        let k = key(b);
        let Some(long) = self.lifters.list.get(&k).and_then(|e| RULES.stages.get((e.stage as usize).checked_sub(1)?)).map(|s| s.yard) else { return };
        let all = move |to: i32| (0..2).flat_map(move |z| (0..WIDE).flat_map(move |y| (0..PORCH + to).map(move |x| IVec3::new(x, y, z)))).filter_map(move |c| Some((c, own(c, to)?)));
        if let Some(y) = self.lifters.yards.get_mut(&k) {
            if let Some(r) = self.world.rigid.get_mut(y.body) {
                let Some(o) = corner(r).filter(|_| y.long < long) else { return };
                if !r.set_cell(o + IVec3::new(PORCH + long - 1, WIDE - 1, 0), BLOCKS.id("steel")) {
                    return;
                }
                let new: Vec<_> = all(long).map(|(c, m)| (c + o, m)).filter(|(c, _)| r.cell(*c) == AIR).collect();
                r.set_cells(new);
                r.asleep = true;
                y.long = long;
                let id = y.body;
                self.world.rigid.changed(id);
                return;
            }
        }
        let tether::Yard { middle, along, up } = tether::yard(&self.world, b, t.balance);
        let dims = IVec3::new(PORCH + long, WIDE, 2);
        let mut cells = vec![AIR; (dims.x * dims.y * dims.z) as usize];
        for (c, m) in all(long) {
            cells[((c.z * dims.y + c.y) * dims.x + c.x) as usize] = m;
        }
        let rot = DQuat::from_mat3(&DMat3::from_cols(along, up.cross(along), up)).normalize();
        let id = self.world.rigid.spawn(dims, cells, DVec3::ZERO, rot, false);
        let r = self.world.rigid.get_mut(id).expect("just spawned");
        let com = r.shape().com;
        r.pos = middle + rot * (com - DVec3::new(0.0, WIDE as f64 / 2.0, 0.0));
        r.asleep = true;
        self.lifters.yards.insert(k, Yard { at: b, body: id, long, laid: Vec::new() });
        self.lifters.pads.insert(key(store(&self.world, b)));
    }

    /// Every tick: the yards stand still, and their floors hold who is on them. Once a second whoever fell off one is drawn back.
    pub(super) fn yards(&mut self) {
        let ids: Vec<u32> = self.lifters.yards.values().map(|y| y.body).collect();
        for id in ids {
            if let Some(b) = self.world.rigid.get_mut(id) {
                (b.asleep, b.idle) = (true, 0.0);
                if !self.world.rigid.decks.contains(&id) {
                    self.world.rigid.decks.push(id);
                }
            }
            if !self.tick.is_multiple_of(TICK_HZ as u64) {
                continue;
            }
            let Some((r, o)) = self.world.rigid.get(id).and_then(|r| Some((r, corner(r)?))) else { continue };
            let off = |c: &Client| {
                let l = r.to_local(c.phys.pos);
                let far = (l - l.clamp(DVec3::ZERO, r.dims.as_dvec3())).length();
                l.z < o.z as f64 - UNDER && far < LOST || (ASIDE..LOST).contains(&far)
            };
            let fell: Vec<usize> = (0..self.clients.len()).filter(|&i| { let c = &self.clients[i]; !c.spectator && !c.creative && c.vitals.dead.is_none() && c.seat.is_none() && !c.rides && off(c) && self.world.frames.holds(c.phys.pos).is_none() && self.world.rigid.deck(c.phys.pos).is_none() }).collect();
            let (to, look) = (r.to_world(o.as_dvec3() + STAND), r.rot * DVec3::X);
            for i in fell {
                self.put(i, to, look);
                self.clients[i].link.send(ToClient::Chat("Your line draws you back to the yard.".into()));
            }
        }
    }

    /// Whether whoever stands at `p` is on a yard's air: a hose from it feeds the suit.
    pub(super) fn yard_air(&self, p: DVec3) -> bool {
        self.world.frames.holds(p).is_some() || self.lifters.yards.values().any(|y| self.world.rigid.get(y.body).is_some_and(|b| { let l = b.to_local(p); l.cmpge(DVec3::splat(-UNDER)).all() && l.cmple(b.dims.as_dvec3() + UNDER).all() }))
    }

    /// Where one who comes up to the yard of the elevator at `b` stands, and which way they look.
    pub(super) fn yard_stand(&self, b: Block) -> Option<(DVec3, DVec3)> {
        let r = self.world.rigid.get(self.lifters.yards.get(&key(b))?.body)?;
        Some((r.to_world(corner(r)?.as_dvec3() + STAND), r.rot * DVec3::X))
    }

    /// How the yard at `at` is turned.
    pub(super) fn yard_turn(&self, at: Block) -> Option<DQuat> {
        self.world.rigid.get(self.lifters.yards.get(&key(at))?.body).map(|r| r.rot)
    }

    /// Where the middle of ship `b` is in its place `m` in its yard.
    pub(super) fn slip(&self, m: Moored, b: &Rigid) -> Option<DVec3> {
        let r = self.world.rigid.get(self.lifters.yards.get(&key(m.at))?.body)?;
        Some(r.to_world((corner(r)? + m.place).as_dvec3() + b.shape.as_ref()?.com))
    }

    /// The fuel for `kind` engines in the store of the yard at `at`, kg.
    pub(super) fn yard_fuel(&self, at: Block, kind: &str) -> f64 {
        let Some(slots) = self.chests.get(&key(store(&self.world, at))) else { return 0.0 };
        SHIPS.fuel.iter().filter(|f| f.engine == kind).filter_map(|f| Some((ITEMS.named(&f.item)?, f.kg))).map(|(item, kg)| spare(slots, item) as f64 * kg).sum()
    }

    /// Takes as many canisters or cells out of the yard's store as `kg` for `kind` engines needs; the kg they held. What is left of them stays
    /// there, as far as it has room.
    pub(super) fn take_yard_fuel(&mut self, at: Block, kind: &str, kg: f64) -> f64 {
        let to = store(&self.world, at);
        let mut got = 0.0;
        for f in SHIPS.fuel.iter().filter(|f| f.engine == kind) {
            let (Some(item), Some(slots)) = (ITEMS.named(&f.item), self.chests.get_mut(&key(to))) else { continue };
            let n = (((kg - got) / f.kg).ceil().max(0.0) as u32).min(spare(slots, item));
            take(slots, item, n);
            got += n as f64 * f.kg;
            *self.item_made.entry(item).or_default() -= n as i64;
            *self.matter_out.entry("ships").or_default() += engine::recipes::mass(item) * n as f64;
            if let Some((e, q)) = f.leaves.as_ref().and_then(|(e, q)| Some((ITEMS.named(e)?, q * n))).filter(|e| e.1 > 0) {
                let q = q.min(u16::MAX as u32) as u16;
                let kept = q - self.fill(to, Stack::new(e, q));
                *self.item_made.entry(e).or_default() += kept as i64;
                *self.matter_out.entry("ships").or_default() -= engine::recipes::mass(e) * kept as f64;
            }
        }
        got
    }

    /// Whether the store of the yard `id` is has a block `m` to spare.
    pub(super) fn yard_has(&self, id: u32, m: u16) -> bool {
        self.lifters.yards.values().find(|y| y.body == id).and_then(|y| self.chests.get(&key(store(&self.world, y.at)))).is_some_and(|s| spare(s, m) > 0)
    }

    /// One of block `m` out of the store of the yard `id` is, for whoever builds there; whether it had one to spare.
    pub(super) fn from_yard(&mut self, id: u32, m: u16) -> bool {
        let Some(k) = self.lifters.yards.values().find(|y| y.body == id).map(|y| key(store(&self.world, y.at))) else { return false };
        let Some(slots) = self.chests.get_mut(&k).filter(|s| spare(s, m) > 0) else { return false };
        take(slots, m, 1);
        true
    }

    /// Why `m` cannot go into cell `at` of yard `id`, or, `AIR`, what is there cannot be dug; None: it can, or `id` is no yard.
    pub(super) fn yard_forbids(&self, id: u32, at: IVec3, m: u16) -> Option<&'static str> {
        let y = self.lifters.yards.values().find(|y| y.body == id)?;
        let c = at - corner(self.world.rigid.get(id)?)?;
        if own(c, y.long).is_some() {
            return Some("this is the yard itself: it stays");
        }
        if m != AIR && berths(c, y.long) && c.z > YARD_HIGH {
            return Some("the berth is 32 m high: no ship in it is higher");
        }
        if m != AIR && !near(c) {
            return Some("the yard's frame holds nothing further out: build within 7 m of it, and no higher than the berth");
        }
        if m != AIR && own(c, longest()).is_some() {
            return Some("the berth grows here with the elevator's next stages: build over or under its floor");
        }
        // (its own desk is what the yard is found by)
        if m != AIR && m == *DESK_ID {
            return Some("the yard has its desk already");
        }
        if m != AIR && m == *ship::PAD_ID {
            return Some("the berth grows with the elevator's stages: launch pads are for the ground");
        }
        if m == AIR && y.laid.iter().any(|l| l.chests.iter().any(|x| x.0 == c && x.1.iter().any(Option::is_some)) || l.furnaces.iter().any(|x| x.0 == c && x.1.slots.iter().any(Option::is_some))) {
            return Some("it still holds something: use it, and what it holds goes into the yard's store");
        }
        None
    }

    /// Client i's place button on cell `at` of body `id`, when that is a yard: its door goes down, its store opens, a cockpit takes its ship out.
    /// Whether it was one.
    pub(super) fn touch_yard(&mut self, i: usize, id: u32, at: IVec3) -> bool {
        let Some(k) = self.lifters.yards.iter().find(|y| y.1.body == id).map(|y| *y.0) else { return false };
        let Some((r, o)) = self.world.rigid.get(id).and_then(|r| Some((r, corner(r)?))) else { return true };
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || c.spectator || c.seat.is_some() || r.to_world(at.as_dvec3() + 0.5).distance(c.phys.pos) > items::BENCH_REACH {
            return true;
        }
        let (m, b) = (r.cell(at), unkey(k));
        // (a building plan or a drawn one in hand: `cranes`)
        if let Some(line) = self.plan_in_yard(i, k, at) {
            if !line.is_empty() {
                self.clients[i].link.send(ToClient::Chat(line));
            }
            return true;
        }
        let Some(r) = self.world.rigid.get(id) else { return true };
        let line = match at - o {
            DOOR => self.go_down(i, b).err(),
            STORE => {
                let to = store(&self.world, b);
                self.clients[i].chest = Some(to);
                self.clients[i].sent_chest = None;
                let mid = r.to_world(at.as_dvec3() + 0.5).to_array();
                self.clients[i].link.send(ToClient::Opened { at: to, by: mid, aboard: None });
                None
            }
            DESK => Some(self.yard_says(k)),
            _ if ship::is_helm(m) => {
                // (walking a hull is work: twice a second at most, as on the ground, `use_helm`)
                let now = self.tick0.wrapping_add(self.tick);
                let used = self.clients[i].helm_used;
                if now.wrapping_sub(used) < TICK_HZ as u64 / 2 && used != 0 {
                    return true;
                }
                self.clients[i].helm_used = now;
                Some(self.take_out(i, k, at).unwrap_or_else(|e| format!("Cockpit: {e}")))
            }
            c if self.lifters.yards[&k].laid.iter().any(|l| l.chests.iter().any(|x| x.0 == c) || l.furnaces.iter().any(|x| x.0 == c)) => Some(self.unload_laid(k, c)),
            _ if BLOCKS.get(m).is_some_and(|d| d.window.is_some()) => Some("It does not work while it is part of the yard.".into()),
            _ => {
                if let Some(to) = BLOCKS.get(m).and_then(|d| d.opens).filter(|_| !self.clients[i].busy(self.tick, 4)) {
                    let halves: Vec<(IVec3, u16)> = [IVec3::Z, -IVec3::Z].into_iter().filter_map(|s| half(r, at, s)).collect();
                    for (c, m) in std::iter::once((at, to)).chain(halves) {
                        self.world.rigid.set_cell(id, c, m);
                    }
                }
                None
            }
        };
        if let Some(line) = line {
            self.clients[i].link.send(ToClient::Chat(line));
        }
        true
    }

    /// What the chest or furnace in cell `c` of yard `k`, set down there with its ship, held goes into the yard's store, as far as it has room.
    fn unload_laid(&mut self, k: PileKey, c: IVec3) -> String {
        let to = store(&self.world, unkey(k));
        let mut laid = std::mem::take(&mut self.lifters.yards.get_mut(&k).expect("a yard").laid);
        let (mut had, mut left) = (0, 0);
        let slots = laid.iter_mut().flat_map(|l| l.chests.iter_mut().filter(|x| x.0 == c).map(|x| &mut x.1).chain(l.furnaces.iter_mut().filter(|x| x.0 == c).map(|x| &mut x.1.slots)));
        for s in slots.flat_map(|v| v.iter_mut()) {
            if let Some(st) = *s {
                let n = self.fill(to, st);
                (had, left) = (had + st.n as u32, left + n as u32);
                *s = (n > 0).then_some(Stack { n, ..st });
            }
        }
        self.lifters.yards.get_mut(&k).expect("a yard").laid = laid;
        match (had, left) {
            (0, _) => "It is empty.".into(),
            (_, 0) => format!("The {had} things in it are in the yard's store now."),
            _ => format!("The yard's store is full: {left} of the {had} things stay in here."),
        }
    }

    /// The life support units of ship `s`, `body` its blocks, docked at the yard at `at`: each without oxygen gets a full tank out of the store,
    /// its empty one going back.
    pub(super) fn yard_oxygen(&mut self, s: &mut Ship, body: &Rigid, at: Block, creative: bool) {
        let to = store(&self.world, at);
        for (_, slots) in s.chests.iter_mut().filter(|c| ship::is_air(body.cell(c.0)) && !luna::has_oxygen(&c.1)) {
            let tank = |s: &Slot| luna::has_oxygen(std::slice::from_ref(s));
            // (a unit full of other things gets none)
            let Some(k) = slots.iter().position(Option::is_none).or_else(|| slots.iter().position(|s| s.map(|s| s.item) == ITEMS.named("empty tank"))) else { continue };
            let full = if creative {
                ITEMS.named("oxygen tank").map(|t| Stack::new(t, 1)).inspect(|t| *self.item_made.entry(t.item).or_default() += 1)
            } else {
                // (the last one stays, asking for more)
                let Some(v) = self.chests.get_mut(&key(to)).filter(|v| v.iter().filter(|s| tank(s)).flatten().map(|s| s.n as u32).sum::<u32>() > 1) else { continue };
                let j = v.iter().position(tank).expect("counted above");
                let st = v[j].expect("a tank");
                v[j] = (st.n > 1).then_some(Stack { n: st.n - 1, ..st });
                Some(Stack { n: 1, ..st })
            };
            if let Some(full) = full {
                if let Some(old) = std::mem::replace(&mut slots[k], Some(full)) {
                    let n = self.fill(to, old);
                    if n > 0 {
                        *self.item_made.entry(old.item).or_default() -= n as i64;
                    }
                }
            }
        }
    }

    /// What the yard's desk tells.
    fn yard_says(&self, k: PileKey) -> String {
        let y = &self.lifters.yards[&k];
        let slots = self.chests.get(&key(store(&self.world, y.at)));
        let kinds = slots.map_or(0, |s| s.iter().flatten().map(|s| s.item).collect::<BTreeSet<_>>().len());
        format!("The yard: ships up to {} m long, {YARD_WIDE} wide and {YARD_HIGH} high, of any weight. Its store keeps {kinds} things: put one of a thing in it, fill the elevator's hold below, and more comes up. Building takes from the store first. A cockpit takes its ship out of the yard. {}", y.long, self.cranes_say(k))
    }

    /// The ship round the cockpit in cell `at` of yard `k` taken out of it: a body of its own, docked in its place, client i in its seat.
    fn take_out(&mut self, i: usize, k: PileKey, at: IVec3) -> Result<String, String> {
        let y = self.lifters.yards[&k].clone();
        let r = self.world.rigid.get(y.body).ok_or("the yard is gone")?;
        let o = corner(r).ok_or("the yard's desk is gone")?;
        if !berths(at - o, y.long) {
            return Err("this one is not over the berth: what is built beside the berth is part of the station".into());
        }
        let ours = joined(r, o, y.long, at);
        let blocks: Vec<u16> = ours.iter().map(|c| r.cell(*c)).collect();
        if blocks.iter().filter(|m| ship::is_helm(**m)).count() > 1 {
            return Err("this ship has more than one cockpit: take one out".into());
        }
        // (a machine of many blocks goes whole or not at all)
        let grid = |c: IVec3| r.cell(c);
        for c in &ours {
            let Some(p) = engine::multiblocks::formed(r.cell(*c)) else { continue };
            let mut hearts = engine::multiblocks::owners_in(&grid, *c).peekable();
            let whole = |h: IVec3| engine::multiblocks::heart(r.cell(h)).is_some_and(|(p, t, _)| p.cells(t).all(|(d, _)| ours.contains(&(h + d))));
            if hearts.peek().is_none() || !hearts.all(whole) {
                return Err(format!("the {} is not all over the berth: build it further in", p.name));
            }
        }
        let (lo, hi) = ours.iter().fold((at, at), |(lo, hi), c| (lo.min(*c), hi.max(*c)));
        if let Some(why) = self.cranes_hold(k, lo - o, hi - o) {
            return Err(why);
        }
        let dims = hi - lo + 1;
        let (mut craft, kind) = fitted(&blocks)?;
        // (the home's pull is the hardest a ship lands on and leaves again)
        craft.orbit = blocks.len() > ship::MOST || dims.max_element() > ship::LONGEST || craft.thrust < 1.1 * (craft.dry + craft.tank) * self.world.surface_g(0);
        let place = lo - o;
        // (what was set down there: the fuel of whatever stood where this ship has a block, as much as it holds, and what its own cells held)
        let mine = |c: &IVec3| ours.contains(&(*c + o));
        let here = |l: &Laid| ours.iter().any(|c| (*c - o).cmpge(l.lo).all() && (*c - o).cmple(l.hi).all());
        let had: f64 = y.laid.iter().filter(|l| here(l)).map(|l| l.fuel).sum();
        let creative = self.clients[i].creative;
        if !creative && had <= 0.0 && self.yard_fuel(y.at, kind) <= 0.0 {
            return Err(format!("the tanks are empty: {}", bring(true, kind)));
        }
        let mut cells = vec![AIR; (dims.x * dims.y * dims.z) as usize];
        for c in &ours {
            let l = *c - lo;
            cells[((l.z * dims.y + l.y) * dims.x + l.x) as usize] = r.cell(*c);
        }
        let (rot, helm) = (r.rot, at - lo);
        let turn = engine::edit::TURNS[BLOCKS.get(r.cell(at)).map_or(0, |d| d.turn as usize)];
        let corner_at = r.to_world(lo.as_dvec3());
        let units: Vec<IVec3> = ours.iter().filter(|c| ship::is_air(r.cell(**c))).map(|c| *c - lo).collect();
        let id = self.world.rigid.spawn(dims, cells, DVec3::ZERO, rot, false);
        let b = self.world.rigid.get_mut(id).expect("just spawned");
        b.shape();
        b.pos = corner_at - b.to_world(DVec3::ZERO);
        let fuel = if creative { craft.tank } else { had.min(craft.tank) };
        let mut s = Ship::new(b, craft, fuel, helm, DVec3::new(turn[0] as f64, turn[1] as f64, 0.0), false);
        let by = |c: &IVec3| *c - place;
        s.chests = y.laid.iter().flat_map(|l| l.chests.iter().filter(|x| mine(&x.0)).map(|x| (by(&x.0), x.1.clone()))).collect();
        s.furnaces = y.laid.iter().flat_map(|l| l.furnaces.iter().filter(|x| mine(&x.0)).map(|x| (by(&x.0), x.1.clone()))).collect();
        s.charge = y.laid.iter().flat_map(|l| l.charge.iter().filter(|x| mine(&x.0)).map(|x| (by(&x.0), x.1))).collect();
        // (a unit built here has held nothing yet)
        let units: Vec<IVec3> = units.into_iter().filter(|c| !s.chests.iter().any(|x| x.0 == *c)).collect();
        s.chests.extend(units.into_iter().map(|c| (c, vec![None; items::CHEST_SLOTS])));
        s.chests.sort_by_key(|x| x.0.to_array());
        (s.yard, s.to, s.flew) = (Some(Moored { at: y.at, place }), Some(ship::STATION), true);
        let r = self.world.rigid.get_mut(y.body).expect("found above");
        r.set_cells(ours.iter().map(|c| (*c, AIR)));
        self.world.rigid.changed(y.body);
        let mut used = if creative { had } else { had.min(craft.tank) };
        let kept = &mut self.lifters.yards.get_mut(&k).expect("found above").laid;
        for l in kept.iter_mut() {
            if here(l) {
                let f = l.fuel.min(used);
                (l.fuel, used) = (l.fuel - f, used - f);
            }
            l.chests.retain(|x| !mine(&x.0) && x.1.iter().any(Option::is_some));
            l.furnaces.retain(|x| !mine(&x.0) && x.1.slots.iter().any(Option::is_some));
            l.charge.retain(|x| !mine(&x.0));
        }
        kept.retain(|l| l.fuel > 0.0 || !l.chests.is_empty() || !l.furnaces.is_empty() || !l.charge.is_empty());
        self.ships.push(s);
        self.sit_helm(i, self.ships.len() - 1);
        let more = if craft.orbit { "It is too big to land: it stays in orbit, and a small ship takes you down." } else { "It is light enough to land." };
        let air = if craft.air { "" } else { " No life support aboard: keep your space suit on." };
        Ok(format!("Aboard: {} blocks, {:.0} t. {more}{air} The tanks fill from the yard's store. Map key: fly somewhere, or set it down again to build on. Jump: cast off.", blocks.len(), craft.dry / 1000.0))
    }

    /// Ship k, docked in its place in its yard, set down there as part of it, to build on; client i is its pilot.
    pub(super) fn lay_up(&mut self, i: usize, k: usize) {
        if let Err(why) = self.set_down(i, k) {
            self.clients[i].link.send(ToClient::Chat(why.into()));
        }
    }

    fn set_down(&mut self, i: usize, k: usize) -> Result<(), &'static str> {
        const GONE: &str = "The yard this ship was built in is gone.";
        let s = self.ships[k].clone();
        let m = s.yard.ok_or(GONE)?;
        let b = self.world.rigid.get(s.body).cloned().ok_or(GONE)?;
        let y = self.lifters.yards.get(&key(m.at)).map(|y| y.body).ok_or(GONE)?;
        let to = self.slip(m, &b).ok_or(GONE)?;
        if self.carries(s.body) {
            return Err("Ships stand on its docking clamps: fly them off first.");
        }
        let r = self.world.rigid.get_mut(y).ok_or(GONE)?;
        if s.dock == Dock::Away || to.distance(b.pos) > 0.05 || b.rot.angle_between(r.rot) > 0.01 {
            return Err("It is still coming to rest in its berth: wait a moment.");
        }
        // (the yard's floor holds no rover: `rovers`)
        if self.rovers.list.iter().any(|r| r.aboard.is_some_and(|a| a.0 == s.body)) {
            return Err("A rover stands aboard: take it up first.");
        }
        let o = corner(r).ok_or(GONE)?;
        let all = (0..b.cells.len() as i32).map(|j| IVec3::new(j % b.dims.x, j / b.dims.x % b.dims.y, j / (b.dims.x * b.dims.y))).filter(|c| b.cell(*c) != AIR);
        let cells: Vec<(IVec3, u16)> = all.map(|c| (o + m.place + c, ship::let_down(b.cell(c)))).collect();
        if cells.iter().any(|c| r.cell(c.0) != AIR) {
            return Err("Something was built in this ship's place in the berth: take it away first.");
        }
        // (the box grown to its far corner at once, which is then as it was)
        let far = o + m.place + b.dims - 1;
        let was = r.cell(far);
        if !r.set_cell(far, BLOCKS.id("steel")) {
            return Err("The yard has no more room.");
        }
        r.set_cells(std::iter::once((far, was)).chain(cells));
        r.asleep = true;
        self.world.rigid.changed(y);
        let on = |c: IVec3| c + m.place;
        let laid = Laid {
            lo: m.place,
            hi: m.place + b.dims - 1,
            fuel: s.flight.fuel,
            chests: s.chests.iter().map(|x| (on(x.0), x.1.clone())).collect(),
            furnaces: s.furnaces.iter().map(|x| (on(x.0), x.1.clone())).collect(),
            charge: s.charge.iter().map(|x| (on(x.0), x.1)).collect(),
        };
        self.lifters.yards.get_mut(&key(m.at)).expect("found above").laid.push(laid);
        let seat = b.to_world(s.helm.as_dvec3() + 0.5);
        // (who left the server aboard comes back to it here)
        for (name, l) in &s.riders {
            if let Some(a) = self.absent.get_mut(name) {
                a.pos = b.to_world(*l).to_array();
            }
        }
        self.world.rigid.remove(s.body);
        self.world.rigid.decks.retain(|d| *d != s.body);
        self.ships.remove(k);
        self.stand_by(i, seat);
        self.clients[i].link.send(ToClient::Chat("Set down in the yard: build on it, and use the cockpit to take it out again.".into()));
        Ok(())
    }

    pub(super) fn yards_file(&self) -> YardsFile {
        (self.lifters.yards.values().cloned().collect(), self.ships.iter().filter_map(|s| Some((s.body, s.yard?, s.craft.orbit))).collect())
    }

    /// The yards of a save put back, after its elevators, bodies and ships: one whose body did not load is built anew (`grow_yard`).
    pub(super) fn load_yards(&mut self, f: &YardsFile) {
        for y in &f.0 {
            if !self.exists(y.at) || !self.lifters.list.contains_key(&key(y.at)) || self.world.rigid.get(y.body).and_then(corner).is_none() {
                continue;
            }
            let mut y = y.clone();
            let held = |c: &IVec3| c.abs().max_element() <= FAR;
            y.laid.retain(|l| held(&l.lo) && held(&l.hi));
            y.long = y.long.clamp(1, longest());
            for l in &mut y.laid {
                l.chests.retain(|c| held(&c.0));
                l.furnaces.retain(|c| held(&c.0));
                l.chests.iter_mut().for_each(|c| c.1.resize(items::CHEST_SLOTS, None));
                l.furnaces.iter_mut().for_each(|f| f.1 = std::mem::take(&mut f.1).whole());
                l.charge.retain(|c| held(&c.0) && c.1.is_finite() && c.1 >= 0.0);
                l.fuel = if l.fuel.is_finite() { l.fuel.max(0.0) } else { 0.0 };
            }
            self.lifters.pads.insert(key(store(&self.world, y.at)));
            self.lifters.yards.insert(key(y.at), y);
        }
        // (one the save has the body of but not the rest is built anew: not in the same place twice)
        let lost: Vec<u32> = self.world.rigid.list.iter().filter(|b| corner(b).is_some() && !self.is_yard(b.id)).map(|b| b.id).collect();
        for id in lost {
            self.world.rigid.remove(id);
        }
        for (id, m, orbit) in f.1.iter().filter(|s| s.1.place.abs().max_element() <= FAR) {
            if let Some(s) = self.ships.iter_mut().find(|s| s.body == *id) {
                (s.yard, s.craft.orbit) = (Some(*m), *orbit);
            }
        }
    }

    /// The slots of what is set down in the yards (the ledgers count them).
    pub(super) fn yard_cargo(&self) -> impl Iterator<Item = &Vec<Slot>> {
        self.lifters.yards.values().flat_map(|y| &y.laid).flat_map(|l| l.chests.iter().map(|c| &c.1).chain(l.furnaces.iter().map(|f| &f.1.slots)))
    }
}

/// The door half `s` from the one in cell `at` of `b`, and what it swings to.
pub(super) fn half(b: &Rigid, at: IVec3, s: IVec3) -> Option<(IVec3, u16)> {
    let (d, o) = (BLOCKS.get(b.cell(at))?, b.cell(at + s));
    let its = if s.z > 0 { d.above } else { d.below };
    (Some(o) == its).then(|| BLOCKS.get(o)?.opens).flatten().map(|to| (at + s, to))
}

/// How many of `item` in `slots` may go: the last one stays, asking for more.
fn spare(slots: &[Slot], item: u16) -> u32 {
    slots.iter().flatten().filter(|s| s.item == item).map(|s| s.n as u32).sum::<u32>().saturating_sub(1)
}

pub(super) fn take(slots: &mut [Slot], item: u16, mut n: u32) {
    for s in slots.iter_mut().rev().filter(|s| s.is_some_and(|s| s.item == item)) {
        let st = s.as_mut().expect("filtered");
        let k = (st.n as u32).min(n);
        (st.n, n) = (st.n - k as u16, n - k);
        if st.n == 0 {
            *s = None;
        }
    }
}
