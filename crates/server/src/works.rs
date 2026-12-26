//! Server: the machines of a huge ship at work in flight ([draft], the factories across the worlds): what every world's factory makes comes
//! together aboard. Its hull is one network: panels, reactors and batteries feed its machines, no wire laid. No belts either: a machine does
//! again what a player started in it, its inputs fetched from the ship's chests and what it makes put back there, until its input is taken out by
//! hand. A cargo catcher aboard takes what mass drivers on the world it flies over throw up.
//! shortcut: a machine's waste heat goes out through the hull, and the vacuum it may want is outside; no pipes, lamps or other wired blocks work.
//! shortcut: a small ship's machines stand still as they did; it lands, and they work there.
use super::*;
use engine::furnace::{Furnace, FUEL, INS, OUTS};
use engine::power::{Kind, MACHINES};
use engine::recipes::{mass, FurnaceDef, RECIPES};
use engine::rigid::Rigid;
use engine::ship;
use glam::IVec3;

/// The ship's machines are stepped once in this many ticks, and its cells looked over for them once in `LOOK`.
const EVERY: u64 = 4;
const LOOK: u64 = 2 * TICK_HZ as u64;

/// A ship's machines, by cell and block, as last looked over.
#[derive(Clone, Debug, Default)]
pub(super) struct Works {
    seen: Option<u64>,
    machines: Vec<(IVec3, u16)>,
    /// Its chests, a cargo catcher among them last; what is made goes in the first `stores`.
    chests: Vec<IVec3>,
    stores: usize,
    /// The switches aboard, which stop what they are linked to there too ([draft], `signals`).
    switches: Vec<(IVec3, u16)>,
    /// Whether a cargo catcher aboard has the power it wants.
    catches: bool,
    /// The machines working now: whoever has a window of one open is told.
    on: BTreeSet<[i32; 3]>,
}

/// The machine `m` is aboard: one that runs by wire, or a source that burns no air.
fn runs(m: u16) -> Option<&'static FurnaceDef> {
    let d = RECIPES.furnace(m).filter(|d| d.suns == 0.0 && d.stands.is_none())?;
    match MACHINES.of(m)?.kind {
        Kind::Use { .. } => Some(d),
        Kind::Dynamo { .. } if !d.breathes(&RECIPES) => Some(d),
        _ => None,
    }
}

impl Works {
    fn look(&mut self, b: &Rigid, tick: u64) {
        if self.seen.is_some_and(|t| tick < t + LOOK) {
            return;
        }
        self.seen = Some(tick);
        (self.machines.clear(), self.chests.clear(), self.switches.clear());
        let d = b.dims;
        let mut catchers = Vec::new();
        for (k, &m) in b.cells.iter().enumerate().filter(|c| *c.1 != AIR) {
            let c = IVec3::new(k as i32 % d.x, k as i32 / d.x % d.y, k as i32 / d.x / d.y);
            let wired = MACHINES.of(m).is_some_and(|r| match r.kind {
                // (a panel under a roof makes nothing)
                Kind::Panel { .. } => (c.z + 1..d.z).all(|z| !BLOCKS.solid(b.cell(IVec3::new(c.x, c.y, z)))),
                Kind::Store { .. } => true,
                Kind::Dynamo { .. } => r.steady || runs(m).is_some(),
                Kind::Use { .. } => runs(m).is_some(),
                Kind::Wire { .. } => false,
            });
            if engine::signal::of(m).is_some() {
                self.switches.push((c, m));
            } else if luna::is_catcher(m) {
                catchers.push(c);
            } else if wired {
                self.machines.push((c, m));
            } else if BLOCKS.get(m).is_some_and(|d| d.window.as_deref() == Some("chest")) && !ship::is_air(m) && !ship::is_loader(m) && ship::cargo_loader(m).is_none() {
                self.chests.push(c);
            }
        }
        self.stores = self.chests.len();
        self.chests.extend(catchers);
    }
}

type Chests = Vec<(IVec3, Vec<Slot>)>;

/// As much of `s` as has room put in the chests at `cells`, on its like first; how many are left.
fn stow(chests: &mut Chests, cells: &[IVec3], s: Stack) -> u16 {
    let (full, mut left) = (ITEMS.stack(s.item), s.n);
    for like in [true, false] {
        for c in cells {
            if left == 0 {
                return 0;
            }
            let k = match chests.iter().position(|x| x.0 == *c) {
                Some(k) => k,
                None if like => continue,
                None => {
                    chests.push((*c, vec![None; items::CHEST_SLOTS]));
                    chests.len() - 1
                }
            };
            for o in chests[k].1.iter_mut().filter(|o| if like { o.is_some_and(|o| o.item == s.item && o.payload == s.payload) } else { o.is_none() }) {
                let has = o.map_or(0, |o| o.n);
                let put = left.min(full.saturating_sub(has));
                if put > 0 {
                    *o = Some(Stack { n: has + put, ..s });
                    left -= put;
                }
            }
        }
    }
    left
}

/// Every (item, count) of `list` moved out of the chests at `cells` by `to`, or nothing at all.
fn fetch(chests: &mut Chests, cells: &[IVec3], list: &[(u16, u16)], f: &mut Furnace, assembles: bool) -> bool {
    let from = |c: &(IVec3, Vec<Slot>)| cells.contains(&c.0);
    let has = |item: u16| chests.iter().filter(|c| from(c)).flat_map(|c| c.1.iter().flatten()).filter(|s| engine::furnace::serves(**s, item, assembles)).map(|s| s.n as u32).sum::<u32>();
    if list.iter().any(|&(item, n)| has(item) < n as u32) {
        return false;
    }
    let (was, mut new) = (f.clone(), chests.clone());
    for &(item, mut n) in list {
        for s in new.iter_mut().filter(|c| from(c)).flat_map(|c| c.1.iter_mut()) {
            let Some(o) = s.filter(|o| n > 0 && engine::furnace::serves(*o, item, assembles)) else { continue };
            let take = n.min(o.n);
            if !f.load(Stack { n: take, ..o }) {
                *f = was;
                return false;
            }
            *s = Some(Stack { n: o.n - take, ..o }).filter(|o| o.n > 0);
            n -= take;
        }
    }
    *chests = new;
    true
}

/// The flux on ship `b`'s panels, W/m2, and the cosine of the sun from their faces; none in the shadow of the world it flies over.
/// shortcut: between two worlds it is the light of the nearer one.
fn sun(w: &World, b: &Rigid) -> (f64, f64) {
    let n = w.nearest(b.pos);
    let (s, flux) = engine::power::sun_at(w, n, w.time);
    let from = b.pos - w.bodies[n].centre;
    let along = from.dot(s);
    if along < 0.0 && (from - s * along).length() < w.bodies[n].radius {
        return (0.0, 0.0);
    }
    // (over the clouds and the dust that dim the ground)
    (flux / engine::power::through(w, n, w.time).max(1e-3), (b.rot * DVec3::Z).dot(s))
}

impl Server {
    /// What the machine in cell `c` of ship `k` can do in flight; None: it is none, or stands still there.
    pub(super) fn machine_aboard(&self, k: usize, c: IVec3) -> Option<&'static FurnaceDef> {
        let s = self.ships.get(k).filter(|s| s.craft.orbit)?;
        runs(self.world.rigid.get(s.body)?.cell(c))
    }

    /// Client i opens the machine in cell `at` of ship `k`, by any of its cells; false: nothing there opens.
    pub(super) fn open_aboard(&mut self, i: usize, k: usize, at: IVec3) -> bool {
        let id = self.ships[k].body;
        let Some(r) = self.world.rigid.get(id) else { return false };
        let at = engine::multiblocks::owners_in(&|c| r.cell(c), at).next().unwrap_or(at);
        let m = r.cell(at);
        if self.machine_aboard(k, at).is_none() {
            return false;
        }
        let b = ship::aboard_cell(&self.world, id, at);
        let on = self.ships[k].works.on.contains(&at.to_array());
        let c = &mut self.clients[i];
        (c.furnace, c.sent_furnace) = (Some(b), None);
        c.link.send(ToClient::Opened { at: b, by: (at.as_dvec3() + 0.5).to_array(), aboard: Some((id, m)) });
        c.link.send(ToClient::Turning(vec![(b, on as u8)]));
        true
    }

    /// Every huge ship's machines, `EVERY` ticks on.
    pub(super) fn works_aboard(&mut self) {
        if !self.tick.is_multiple_of(EVERY) {
            return;
        }
        for k in 0..self.ships.len() {
            if self.ships[k].craft.orbit {
                // (a work is done once a step at the most: a ship whose time runs faster takes more of them)
                let dt = EVERY as f64 * self.ship_dt(k);
                let n = (dt / (EVERY as f64 * self.dt)).ceil().max(1.0);
                for _ in 0..n as usize {
                    self.work_ship(k, dt / n);
                }
            }
        }
    }

    fn work_ship(&mut self, k: usize, dt: f64) {
        let s = &mut self.ships[k];
        let Some(body) = self.world.rigid.get(s.body) else { return };
        s.works.look(body, self.tick);
        if s.works.machines.is_empty() && s.works.chests.len() == s.works.stores {
            return;
        }
        let Works { machines, chests: cells, stores, switches, .. } = &s.works;
        let (chests, furnaces, charge) = (&mut s.chests, &mut s.furnaces, &mut s.charge);
        // (a switch on a chest stops what it is linked to while that is full; under way it is not turned over, so it goes on as soon as there is room)
        let set = |c: IVec3| chests.iter().find(|x| x.0 == c).map_or(&[][..], |x| &x.1);
        // (a ship's cells may lie mirrored to the ground it was built on, which its blocks' ways and a switch's links still go by)
        let aboard = |o: IVec3| if s.flip { o.with_y(-o.y) } else { o };
        let set_there: Vec<(IVec3, u16, Vec<Slot>)> = switches.iter().map(|&(c, m)| (c, m, engine::signal::mapped(set(c), aboard))).collect();
        let held = engine::signal::held(set_there.iter().map(|x| (x.0, x.1, &x.2[..])), |c, m, s| {
            let back = c + aboard(signals::back_step(m));
            let slots = cells.contains(&back).then(|| set(back))?;
            Some(if s.goods.is_empty() { slots.iter().flatten().count() as f64 / items::CHEST_SLOTS as f64 } else { signals::counted(s, slots, false) })
        });
        // what each machine has to do, its inputs fetched; and what the hull's network has and wants
        let (flux, cos) = sun(&self.world, body);
        let catchers = (cells.len() - stores) as f64;
        let (mut free, mut fired, mut want) = (0.0, 0.0, catchers * MACHINES.of(BLOCKS.id("cargo catcher")).map_or(0.0, |r| if let Kind::Use { watts, .. } = r.kind { watts } else { 0.0 }));
        let mut busy: Vec<(usize, &'static FurnaceDef, bool, f32)> = Vec::new();
        let mut packs: Vec<(IVec3, f64, f64)> = Vec::new();
        // (a cell changed since they were looked over waits for the next look)
        for &(c, m) in machines.iter().filter(|x| body.cell(x.0) == x.1) {
            let row = MACHINES.of(m).unwrap();
            match row.kind {
                Kind::Panel { .. } => free += row.watts(flux, cos, flux > 0.0),
                Kind::Store { capacity, rate } => packs.push((c, capacity, rate)),
                Kind::Dynamo { watts } if row.steady => free += watts,
                _ => {}
            }
            let (Some(def), Some(j)) = (runs(m), furnaces.iter().position(|f| f.0 == c)) else { continue };
            let f = &mut furnaces[j].1;
            for l in f.again(def, &RECIPES) {
                if fetch(chests, cells, &l, f, def.assembles) {
                    break;
                }
            }
            // (what works the air of a world has none here)
            let work = !held.contains(&c) && f.wants(def, &RECIPES).is_some_and(|w| w.air.is_empty());
            // (a magnet motor against it, as on the ground)
            let wired = matches!(row.kind, Kind::Use { .. });
            let geared = if wired && engine::pipes::FACES.iter().any(|d| body.cell(c + *d) == furnaces::magnet_motor()) { furnaces::GEARED } else { 1.0 };
            match row.kind {
                Kind::Dynamo { watts } => fired += watts * if def.generates { f.gives(def) } else { work as u8 as f64 },
                Kind::Use { watts, .. } if work => want += watts * geared as f64,
                _ => {}
            }
            busy.push((j, def, work, geared));
        }
        // the sun first, then the reactors, then the batteries; what the sun gives over goes into them
        let short = (want - free).max(0.0);
        // (a cold one that lights its own fuel is asked for before it can give)
        let asked = if short <= 0.0 { 0.0 } else if fired > 0.0 { (short / fired).min(1.0) } else { 1.0 };
        let mut lack = (short - fired).max(0.0) * dt;
        let mut over = (free - want).max(0.0) * dt;
        for (c, capacity, rate) in packs {
            let j = match charge.iter().position(|x| x.0 == c) {
                Some(j) => j,
                None => {
                    charge.push((c, 0.0));
                    charge.len() - 1
                }
            };
            let out = lack.min(rate * dt).min(charge[j].1);
            let into = over.min(rate * dt).min(capacity - charge[j].1).max(0.0);
            charge[j].1 += into - out;
            (lack, over) = (lack - out, over - into);
        }
        let share = if want > 0.0 { (1.0 - lack / (want * dt)).clamp(0.0, 1.0) } else { 0.0 };
        // they work, and what they make goes into the chests
        let mut on = BTreeSet::new();
        let water = |f: &Furnace| f.slots.iter().flatten().filter(|s| ITEMS.get(s.item).and_then(|d| d.full.as_ref()).is_some_and(|w| w.0 == "water")).map(|s| s.payload as i64).sum::<i64>();
        for (j, def, work, geared) in busy {
            let source = matches!(MACHINES.of(def.block).map(|r| r.kind), Some(Kind::Dynamo { .. }));
            let drive = if source { asked } else if work { share } else { 0.0 };
            let f = &mut furnaces[j].1;
            let (before, fuel, had) = (water(f), f.slots[FUEL], INS.map(|i| f.slots[i].map(|s| s.item)));
            let moved = f.step(def, &RECIPES, dt as f32 * geared, drive as f32);
            self.removed += before - water(f);
            if f.doing.is_some() && !def.assembles && !def.generates {
                f.choice = f.doing.clone();
            }
            // (and the empty container a work left where it stood)
            let left = INS.into_iter().zip(had).filter(|(i, had)| had.is_some() && f.slots[*i].is_some_and(|s| Some(s.item) != *had)).map(|x| x.0).collect::<Vec<_>>();
            for o in OUTS.into_iter().chain(left) {
                if let Some(s) = f.slots[o] {
                    let left = stow(chests, &cells[..*stores], s);
                    f.slots[o] = (left > 0).then_some(Stack { n: left, ..s });
                }
            }
            // (its last fuel lit: the next of the same)
            if let Some(s) = fuel.filter(|_| f.slots[FUEL].is_none()) {
                let one = chests.iter_mut().filter(|c| cells.contains(&c.0)).flat_map(|c| c.1.iter_mut()).find(|o| o.is_some_and(|o| o.item == s.item));
                if let Some(o) = one {
                    f.slots[FUEL] = o.map(|o| Stack { n: 1, ..o });
                    *o = o.map(|o| Stack { n: o.n - 1, ..o }).filter(|o| o.n > 0);
                }
            }
            for (item, d) in moved {
                *self.item_made.entry(item).or_default() += d;
                if let Some(w) = self.worked.as_mut().filter(|_| d > 0) {
                    *w.entry(item).or_default() += d as u64;
                }
                *self.matter_out.entry("fire").or_default() -= d as f64 * mass(item);
            }
            if work && drive > 0.0 || def.generates && f.burning() {
                on.insert(furnaces[j].0.to_array());
            }
        }
        furnaces.retain(|f| !f.1.idle());
        chests.retain(|c| c.1.iter().any(Option::is_some));
        s.works.catches = catchers > 0.0 && share > 0.5;
        if on != s.works.on {
            let (id, was) = (s.body, std::mem::replace(&mut s.works.on, on.clone()));
            for c in on.symmetric_difference(&was) {
                let b = ship::aboard_cell(&self.world, id, IVec3::from_array(*c));
                for v in self.clients.iter().filter(|v| v.furnace == Some(b)) {
                    v.link.send(ToClient::Turning(vec![(b, on.contains(c) as u8)]));
                }
            }
        }
    }

    /// Whether a ship over body `b` has a cargo catcher at work.
    pub(super) fn catches_over(&self, b: usize) -> bool {
        self.ships.iter().any(|s| s.works.catches && s.cross.is_none() && self.world.rigid.get(s.body).is_some_and(|r| self.world.nearest(r.pos) == b))
    }

    /// What a mass driver on body `b` throws, caught by the ships over it with a cargo catcher at work, into the catcher and then the chests; how
    /// many are left.
    pub(super) fn caught_aboard(&mut self, b: usize, all: Stack) -> u16 {
        let mut left = all.n;
        for s in self.ships.iter_mut().filter(|s| s.works.catches && s.cross.is_none()) {
            if left == 0 || !self.world.rigid.get(s.body).is_some_and(|r| self.world.nearest(r.pos) == b) {
                continue;
            }
            let Works { chests, stores, .. } = &s.works;
            let was = left;
            for to in [&chests[*stores..], &chests[..*stores]] {
                left = stow(&mut s.chests, to, Stack { n: left, ..all });
            }
            if let Some(at) = chests.get(*stores).filter(|_| left < was) {
                self.events.push(Event::Aboard { ship: s.body, at: at.to_array() });
            }
            s.chests.retain(|c| c.1.iter().any(Option::is_some));
        }
        left
    }
}
