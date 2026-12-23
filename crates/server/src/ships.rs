//! Server: the spaceships ([draft]; `engine::ship` has their parts and how they fly). Landed, a ship is ordinary blocks. The place button on
//! its cockpit gathers it: every block joined to the cockpit, over the launch pad it stands on (a ship that has flown needs no pad: what a
//! player put there and is joined, but no loose ground), becomes one rigid body that this file moves (the solver leaves it alone, as a
//! balloon), with what its chests, furnaces and tanks hold kept by cell. Its pilot sits in the cockpit (`rides`), everyone else aboard
//! stands and walks in it and is carried (`phys::carried`). Down and still, it turns to the nearest quarter turn and settles back into the
//! grid's blocks.
//! shortcut: a ship's machines stand still in flight, and another ship or body in its way is passed through.
use super::*;
use engine::blocks::{AIR, BLOCKS};
use engine::rigid::{cell_turn, Rigid};
use engine::ship::{self, Around, Craft, Crossing, Flight, Helm, Stick, SHIPS};
use glam::{DQuat, IVec3};
use std::collections::HashSet;

/// Seconds on the ground before it settles into blocks.
const SETTLE_S: f64 = 1.0;
/// It turns its nose and rights itself at most this fast, rad/s.
const TURN: f64 = 0.6;
/// A knock at under this is a landing, m/s.
const SOFT: f64 = 6.0;
/// The most layers it settles higher than it stands, where the ground is uneven.
const LIFT: i32 = 3;
/// The most life supports of one ship that are looked at.
const UNITS: usize = 8;
/// A ship lifts off on this many times its weight or more.
pub(super) const LEAST_LIFT: f64 = 1.1;

#[derive(Clone, Debug)]
pub(super) struct Ship {
    pub(super) body: u32,
    pub(super) pilot: Option<u32>,
    pub(super) flight: Flight,
    pub(super) craft: Craft,
    shell: Vec<DVec3>,
    /// Its cockpit's cell and the way its nose points, in its own cells, and whether the grid it left ran against them (`cell_turn`).
    helm: IVec3,
    nose: DVec3,
    flip: bool,
    pub(super) chests: Vec<(IVec3, Vec<Slot>)>,
    furnaces: Vec<(IVec3, engine::furnace::Furnace)>,
    /// The charge of its batteries, J.
    charge: Vec<(IVec3, f64)>,
    /// Who was aboard when last here, by name, and where in its cells: one who comes back stands there again, wherever it has flown.
    pub(super) riders: BTreeMap<String, DVec3>,
    pub(super) to: Option<u16>,
    pub(super) landing: bool,
    /// On its way between two bodies.
    pub(super) cross: Option<Crossing>,
    /// Whether it has left the ground since it was gathered: only then, or with nobody at the helm, it settles.
    pub(super) flew: bool,
    /// Told that something over it holds it, once a flight.
    held: bool,
    pub(super) still: f64,
    /// Told why it does not settle here, once a landing.
    told: bool,
    /// The cells its life support keeps the air of (not saved: filled anew), and what it last told those aboard of it.
    pub(super) cabin: HashSet<IVec3>,
    pub(super) airs: Option<Airs>,
    pub(super) launch: liftoff::Launch,
}

impl Ship {
    /// The slots of its chests and furnaces (the ledgers count them).
    pub(super) fn cargo(&self) -> impl Iterator<Item = &Vec<Slot>> {
        self.chests.iter().map(|c| &c.1).chain(self.furnaces.iter().map(|f| &f.1.slots))
    }
}

/// How the air aboard stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Airs {
    Good,
    Leaks,
    Dry,
}

/// A ship in flight as saved: its body, flight, cockpit cell, nose and flip, what its chests and furnaces hold, and its autopilot's goal.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShipFile {
    pub body: u32,
    pub flight: Flight,
    pub helm: IVec3,
    pub nose: DVec3,
    pub flip: bool,
    pub chests: Vec<(IVec3, Vec<Slot>)>,
    pub furnaces: Vec<(IVec3, engine::furnace::Furnace)>,
    pub charge: Vec<(IVec3, f64)>,
    pub riders: BTreeMap<String, DVec3>,
    pub to: Option<u16>,
    pub landing: bool,
    pub cross: Option<Crossing>,
}

/// The ships as saved: those in flight, the propellant in each tank that stands, kg, and the cockpits that have flown.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShipsFile {
    pub flying: Vec<ShipFile>,
    pub tanks: Vec<(Block, f64)>,
    pub flown: Vec<Block>,
}

/// `v` at no more than `MOST_V`, far over what a ship reaches (some 50 km/s on fusion engines), m/s: the land under a fast one is looked at in steps of under a
/// metre, and a damaged save's speed would take the server hours of them.
fn clamped(v: DVec3) -> DVec3 {
    const MOST_V: f64 = 2e5;
    // (by its largest part first: the square of a number this big is none)
    let big = v.abs().max_element();
    if big > MOST_V { (v / big).normalize() * MOST_V } else { v.clamp_length_max(MOST_V) }
}

impl ShipsFile {
    /// Only what the world loaded can hold (a damaged save, or one of a world with other bodies): cells `on` it, numbers, and goals among its
    /// `bodies`; a ship whose crossing or goal is not there comes down by itself where it is.
    pub fn check(&mut self, on: impl Fn(&Block) -> bool, bodies: usize) {
        self.tanks.retain(|t| on(&t.0) && t.1.is_finite() && t.1 >= 0.0);
        self.flown.retain(on);
        let there = |b: u16| (b as usize) < bodies;
        for s in &mut self.flying {
            if !(s.flight.fuel.is_finite() && s.flight.v.is_finite() && s.flight.burn.is_finite()) {
                s.flight = Flight::default();
            }
            s.flight.v = clamped(s.flight.v);
            s.nose = s.nose.try_normalize().unwrap_or(DVec3::X);
            let whole = |c: &Crossing| there(c.from) && there(c.to) && c.off.abs().max_element() < 1e9 && c.all > 0.0 && c.all <= 86_400.0 && (0.0..=c.all).contains(&c.gone);
            if s.to.is_some_and(|t| !there(t)) || s.cross.is_some_and(|c| !whole(&c)) {
                (s.to, s.cross, s.landing) = (None, None, true);
            }
            // (a chest's slots and a furnace's are indexed whole, and a chest of another length would stop the next load)
            s.chests.iter_mut().for_each(|c| c.1.resize(items::CHEST_SLOTS, None));
            s.furnaces.iter_mut().for_each(|f| f.1 = std::mem::take(&mut f.1).whole());
            s.charge.retain(|c| c.1.is_finite() && c.1 >= 0.0);
            s.riders.retain(|_, p| p.is_finite());
        }
    }
}

/// The cell `o` grid steps from `at` on the same face; none past its edge (shortcut: a ship over a face's seam is not gathered whole).
pub(super) fn step(world: &World, at: Block, o: IVec3) -> Option<Block> {
    let (p, n) = (at.pos + o, world.bodies[at.body as usize].n);
    (p.x >= 0 && p.y >= 0 && p.x < n && p.y < n && p.z >= 0).then_some(Block { pos: p, ..at })
}

/// Whether the head over feet at `p` is in one of `cells` of `body`, or in a block beside one (the pilot's, in the cockpit).
fn breathes(body: &Rigid, cells: &HashSet<IVec3>, p: DVec3) -> bool {
    let c = (body.to_local(p) + DVec3::Z * phys::EYE).floor().as_ivec3();
    cells.contains(&c) || body.solid(c) && SIDES.iter().any(|d| cells.contains(&(c + *d)))
}

pub(super) const SIDES: [IVec3; 6] = [IVec3::X, IVec3::Y, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Y, IVec3::NEG_Z];

/// How long a ship of the blocks `cells` crosses from body `a` to `b`, s: its slowest engine's. None: one of them does not reach it.
fn trip(world: &World, cells: &[u16], a: usize, b: usize) -> Option<f64> {
    let name = |i: usize| world.rows[i].name.as_str();
    let kinds: std::collections::BTreeSet<&str> = cells.iter().filter_map(|m| SHIPS.of(*m)).filter(|p| p.thrust > 0.0).map(|p| p.engine.as_str()).collect();
    kinds.into_iter().map(|e| ship::crossing(e, name(a), name(b), name(0))).try_fold(0.0f64, |m, t| Some(m.max(t?)))
}

/// How fast the frame of body `f` turns against the stars, rad/s about its axis, in the frame.
pub(super) fn turning(world: &World, f: usize) -> DVec3 {
    let q = |h: f64| world.pose(f, world.time + h).rot;
    (q(-0.5).inverse() * q(0.5)).to_scaled_axis()
}

/// Whether `m` is ground a ship must not take along though it lies in the edits: rock, rubble, sand.
fn ground(m: u16) -> bool {
    BLOCKS.get(m).is_none_or(|d| d.falls || d.rubble.is_some() || d.rubble_of.is_some())
}

/// Block `m` turned to face `want` (0 to 3): its twin of that turn, or of as near as it has.
fn turned(m: u16, want: usize) -> u16 {
    let Some(d) = BLOCKS.get(m) else { return m };
    let base = if d.turn == 0 { d.name.as_str() } else { d.name.rsplit_once(' ').map_or(d.name.as_str(), |x| x.0) };
    let twin = |t: usize| BLOCKS.placeable().find(|e| e.turn as usize == t && if t == 0 { e.name == base } else { e.name.strip_prefix(base).is_some_and(|r| r == format!(" {t}")) }).map(|e| e.id);
    twin(want).or_else(|| twin(want % 2)).unwrap_or(m)
}

/// What the standing `of`, each with what it holds at most, hold now by `tanks`, and at most, kg.
pub(super) fn level(tanks: &BTreeMap<PileKey, f64>, of: &[(PileKey, f64)]) -> (f64, f64) {
    (of.iter().filter_map(|r| tanks.get(&r.0)).sum(), of.iter().map(|r| r.1).sum())
}

impl Server {
    /// The columns of the launch pad `p` is a cell of: all of it that joins.
    pub(super) fn pad_from(&self, p: Block) -> BTreeSet<(i32, i32)> {
        let (mut over, mut todo) = (BTreeSet::new(), vec![p]);
        while let Some(b) = todo.pop() {
            if self.world.block(b) != *ship::PAD_ID || over.len() > 4096 || !over.insert((b.pos.x, b.pos.y)) {
                continue;
            }
            todo.extend(SIDES.iter().filter(|s| s.z == 0).filter_map(|s| step(&self.world, b, *s)));
        }
        over
    }

    /// What a ship's chests, furnaces and tanks hold, with the cells it is made of (steps from its cockpit), or why it cannot be one.
    pub(super) fn hull(&self, at: Block) -> Result<Vec<IVec3>, String> {
        // the pad under it: all of it that joins, by column
        let pad = (1..=ship::LONGEST).filter_map(|z| step(&self.world, at, -IVec3::Z * z)).find(|b| self.world.block(*b) == *ship::PAD_ID);
        let mut over = BTreeSet::new();
        if let Some(p) = pad {
            over = self.pad_from(p);
        } else if !self.flown.contains(&key(at)) {
            return Err("build the ship on a launch pad: lay launch pad blocks under it, so it knows what is ship and what is base".into());
        }
        let mut cells = std::collections::BTreeSet::from([[0, 0, 0]]);
        let mut todo = vec![IVec3::ZERO];
        while let Some(o) = todo.pop() {
            for s in SIDES {
                let n = o + s;
                let Some(b) = step(&self.world, at, n) else { continue };
                let Some(m) = self.world.edit(b).filter(|m| *m != AIR && *m != *ship::PAD_ID) else { continue };
                let mine = if pad.is_some() { over.contains(&(b.pos.x, b.pos.y)) && b.pos.z > pad.unwrap().pos.z } else { !ground(m) };
                if !mine || !cells.insert(n.to_array()) {
                    continue;
                }
                if cells.len() > ship::MOST || n.abs().max_element() >= ship::LONGEST {
                    return Err(format!("too big to fly: a ship has at most {} blocks and is under {} m long", ship::MOST, ship::LONGEST));
                }
                todo.push(n);
            }
        }
        Ok(cells.into_iter().map(IVec3::from_array).collect())
    }

    /// Client i's place button on the cockpit standing at `at`: the ship round it gathered into a body and the client in its seat; or told
    /// what it still needs.
    pub(super) fn use_helm(&mut self, i: usize, at: Block, changed: &mut Vec<(Block, u16)>) {
        let c = &self.clients[i];
        if c.vitals.dead.is_some() || c.seat.is_some() || c.spectator || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH {
            return;
        }
        let now = self.tick0.wrapping_add(self.tick);
        if now.wrapping_sub(c.helm_used) < TICK_HZ as u64 / 2 && c.helm_used != 0 {
            return;
        }
        self.clients[i].helm_used = now;
        let line = match self.gather(i, at, changed) {
            Ok(k) => {
                self.sit_helm(i, k);
                let s = &self.ships[k];
                format!("You are at the controls. Jump starts the countdown. A world's number (1 to 9) starts it too, and the ship then flies there by itself. Using the cockpit again gets you up. In flight, jump goes up and the down key goes down and lands.{}", if s.craft.air { "" } else { " There is no life support on this ship: wear a space suit in space." })
            }
            Err(e) => {
                self.tell_faults(i, at, &e);
                format!("Cockpit: {e}")
            }
        };
        self.clients[i].link.send(ToClient::Chat(line));
    }

    fn gather(&mut self, i: usize, at: Block, changed: &mut Vec<(Block, u16)>) -> Result<usize, String> {
        let steps = self.hull(at)?;
        let cell = |o: IVec3| Block { pos: at.pos + o, ..at };
        let blocks: Vec<u16> = steps.iter().map(|o| self.world.block(cell(*o))).collect();
        if blocks.iter().filter(|m| ship::is_helm(**m)).count() > 1 {
            return Err("this ship has more than one cockpit: take one out".into());
        }
        let (lo, hi) = steps.iter().fold((IVec3::MAX, IVec3::MIN), |(lo, hi), o| (lo.min(*o), hi.max(*o)));
        let dims = hi - lo + 1;
        if dims.max_element() > ship::LONGEST {
            return Err(format!("too big to fly: a ship is at most {} m long, wide and high", ship::LONGEST));
        }
        // shortcut: what pipes, pressure tanks and works' tanks hold is not carried; when a ship wants plumbing, carry it by cell as the chests
        let wet = |o: &&IVec3| self.pipes.net.units(cell(**o)).is_some_and(|u| u > 0) || self.ins.tanks.get(&key(cell(**o))).is_some_and(|t| t.iter().any(|u| *u > 0.0));
        if let Some(o) = steps.iter().find(wet) {
            return Err(format!("the {} aboard still holds something and would spill it: empty it first", BLOCKS.get(self.world.block(cell(*o))).map_or("pipe", |d| d.name.as_str())));
        }
        // (a machine of many blocks goes whole or not at all)
        let ours: HashSet<IVec3> = steps.iter().copied().collect();
        for (o, m) in steps.iter().zip(&blocks) {
            let Some(p) = engine::multiblocks::formed(*m) else { continue };
            let mut hearts = engine::multiblocks::owners(&self.world, cell(*o)).peekable();
            if hearts.peek().is_none() || hearts.any(|h| engine::multiblocks::cells_of(&self.world, h).iter().any(|c| !ours.contains(&(c.pos - at.pos)))) {
                return Err(format!("the {} is not all aboard: lay launch pads under the whole of it", p.name));
            }
        }
        let mut craft = Craft::of(&blocks);
        if craft.engines == 0 {
            return Err("this ship has no engine: put a ship engine under it, joined to the hull".into());
        }
        // (one kind of engine and its fuel: `Flight::fuel` is one store)
        let parts = || blocks.iter().filter_map(|m| SHIPS.of(*m));
        let kind = parts().find(|p| p.thrust > 0.0).map_or(ship::CHEMICAL, |p| p.engine.as_str());
        if parts().any(|p| p.thrust > 0.0 && p.engine != kind || p.feeds().is_some_and(|k| k != kind)) {
            return Err("two kinds of engine or fuel aboard: a fusion engine holds its own fusion cells, so take the kerosene engines and fuel tanks off, or the fusion engine".into());
        }
        if craft.tank <= 0.0 {
            return Err("this ship has no fuel tank".into());
        }
        let creative = self.clients[i].creative;
        let fuel = if creative { craft.tank } else { steps.iter().filter_map(|o| self.tanks.get(&key(cell(*o)))).sum::<f64>().min(craft.tank) };
        if fuel <= 0.0 {
            return Err(if kind == ship::CHEMICAL { "the tanks are empty: use propellant canisters on a fuel tank to fill it" } else { "the engine is empty: use fusion cells on it to fill it" }.into());
        }
        let g = self.world.gravity(self.world.block_centre(at)).length();
        let lift = craft.thrust / ((craft.dry + fuel) * g);
        if lift < LEAST_LIFT {
            let need = ((craft.dry + fuel) * g * 1.3 / (craft.thrust / craft.engines as f64)).ceil();
            return Err(format!("too heavy to lift off: it needs {need:.0} engines like these instead of {}, or fewer blocks", craft.engines));
        }
        let (rot, flip) = cell_turn(&self.world, at);
        let local = |o: IVec3| IVec3::new(o.x - lo.x, if flip { hi.y - o.y } else { o.y - lo.y }, o.z - lo.z);
        let mut cells = vec![AIR; (dims.x * dims.y * dims.z) as usize];
        let (mut chests, mut furnaces, mut charge) = (Vec::new(), Vec::new(), Vec::new());
        // (the air its life support has filled the cabin with goes along)
        let kept: HashSet<Block> = steps.iter().filter_map(|o| self.rooms.get(&key(cell(*o)))).flatten().copied().collect();
        let cabin = kept.iter().map(|b| local(b.pos - at.pos)).collect();
        for (&o, &m) in steps.iter().zip(&blocks) {
            let (b, c) = (cell(o), local(o));
            cells[((c.z * dims.y + c.y) * dims.x + c.x) as usize] = m;
            let mut has = self.chests.remove(&key(b));
            // (in creative the tanks are full, and so is the life support)
            if creative && ship::is_air(m) && !has.as_ref().is_some_and(|s| luna::has_oxygen(s)) {
                let slots = has.get_or_insert_with(|| vec![None; items::CHEST_SLOTS]);
                if let Some(free) = slots.iter_mut().find(|s| s.is_none()) {
                    *free = ITEMS.named("oxygen tank").map(|t| Stack::new(t, 1));
                    if let Some(t) = *free {
                        *self.item_made.entry(t.item).or_default() += 1;
                    }
                }
            }
            chests.extend(has.map(|s| (c, s)));
            furnaces.extend(self.furnaces.remove(&key(b)).map(|f| (c, f)));
            charge.extend(self.elec.stored.remove(&key(b)).map(|j| (c, j)));
            self.tanks.remove(&key(b));
        }
        for &o in &steps {
            let b = cell(o);
            self.world.set_block(b, AIR);
            changed.push((b, AIR));
        }
        let first = !self.flown.remove(&key(at));
        let turn = engine::edit::TURNS[BLOCKS.get(blocks[steps.iter().position(|o| *o == IVec3::ZERO).unwrap()]).map_or(0, |d| d.turn as usize)];
        let nose = DVec3::new(turn[0] as f64, if flip { -turn[1] } else { turn[1] } as f64, 0.0);
        let helm = local(IVec3::ZERO);
        let id = self.world.rigid.spawn(dims, cells, DVec3::ZERO, rot, false);
        let centre = self.world.block_centre(at);
        let body = self.world.rigid.get_mut(id).expect("just spawned");
        body.pos = centre - (body.to_world(helm.as_dvec3() + 0.5) - body.pos);
        craft.area = ship::area(body);
        let shell = ship::shell(body);
        self.ships.push(Ship { body: id, pilot: None, flight: Flight { fuel, ..Default::default() }, craft, shell, helm, nose, flip, chests, furnaces, charge, riders: BTreeMap::new(), to: None, landing: false, cross: None, flew: false, still: 0.0, told: false, held: false, cabin, airs: None, launch: liftoff::Launch::held(first) });
        Ok(self.ships.len() - 1)
    }

    /// Client i in ship k's seat.
    fn sit_helm(&mut self, i: usize, k: usize) {
        let c = &mut self.clients[i];
        self.ships[k].pilot = Some(c.player.id);
        c.rides = true;
        self.hold_pilot(k);
    }

    /// Ship k's seat in the world.
    fn seat_of(&self, k: usize) -> Option<DVec3> {
        let s = &self.ships[k];
        self.world.rigid.get(s.body).map(|b| b.to_world(s.helm.as_dvec3() + DVec3::new(0.5, 0.5, 0.3)))
    }

    /// Ship k's pilot in its seat where the ship is now. (Its place to stand is nowhere: jump and down fly, `phys::sit`.)
    fn hold_pilot(&mut self, k: usize) {
        let (Some(seat), Some(id)) = (self.seat_of(k), self.ships[k].pilot) else { return };
        if let Some(c) = self.clients.iter_mut().find(|c| c.player.id == id) {
            c.seat = Some((seat, DVec3::INFINITY));
            (c.phys.pos, c.phys.vel) = (seat, DVec3::ZERO);
            c.player.pos = seat.to_array();
        }
    }

    /// Client i stood beside the cell middle `mid`, on the nearest open place round it; its seat let go.
    fn stand_by(&mut self, i: usize, mid: DVec3) {
        let up = phys::up(&self.world, mid);
        let (a, b) = up.any_orthonormal_pair();
        let tries = [0.0, 0.5, 1.0, -1.0, 1.5, 2.0].into_iter().flat_map(|h| [1.0, 1.3, 1.7].into_iter().flat_map(move |r| (0..8).map(move |k| (h, r, k as f64 * std::f64::consts::FRAC_PI_4))));
        let open: Vec<DVec3> = tries.map(|(h, r, t)| mid - up * 0.49 + up * h + (a * t.cos() + b * t.sin()) * r).filter(|p| !phys::blocked(&self.world, *p)).collect();
        // (one with a floor under it first: beside a cockpit in the nose is only air)
        let floor = |p: &&DVec3| phys::blocked(&self.world, **p - up * 0.6);
        let to = open.iter().find(floor).or(open.first()).copied().unwrap_or(mid + up * 1.0);
        let c = &mut self.clients[i];
        (c.seat, c.rides) = (None, false);
        (c.phys.pos, c.phys.vel) = (to, DVec3::ZERO);
        c.player.pos = to.to_array();
        c.link.send(ToClient::Helm(None));
    }

    /// Client i's place button on cell `at` of body `id` (`ToServer::Touch`): a flying ship's cockpit taken or let go, its door swung.
    pub(super) fn touch(&mut self, i: usize, id: u32, at: IVec3) {
        let Some(k) = self.ships.iter().position(|s| s.body == id) else { return };
        let c = &self.clients[i];
        let Some(body) = self.world.rigid.get(id) else { return };
        let mid = body.to_world(at.as_dvec3() + 0.5);
        if c.vitals.dead.is_some() || c.spectator || mid.distance(c.phys.pos) > items::BENCH_REACH {
            return;
        }
        let (me, m) = (c.player.id, body.cell(at));
        if ship::is_helm(m) {
            match self.ships[k].pilot {
                Some(p) if p == me => {
                    self.ships[k].pilot = None;
                    self.stand_by(i, mid);
                    if self.ships[k].to.is_none() && !self.ships[k].launch.stands() {
                        self.ships[k].landing = true;
                        let line = if self.world.bodies[self.world.nearest(mid)].gas { "the ship goes on circling while nobody is at the helm" } else { "the ship lands by itself while nobody is at the helm" };
                        self.clients[i].link.send(ToClient::Chat(line.into()));
                    }
                }
                None if self.clients[i].seat.is_none() => {
                    self.ships[k].landing = false;
                    self.sit_helm(i, k);
                }
                _ => {}
            }
        } else if let Some(to) = BLOCKS.get(m).and_then(|d| d.opens) {
            if self.clients[i].busy(self.tick, 4) {
                return;
            }
            // (a door's other half with it)
            let mut cells = vec![(at, to)];
            for o in [at + IVec3::Z, at - IVec3::Z] {
                let half = body.cell(o);
                if BLOCKS.get(half).is_some_and(|d| d.opens.is_some() && (d.name.contains(" top") != BLOCKS.get(m).is_some_and(|d| d.name.contains(" top")))) {
                    cells.push((o, BLOCKS.get(half).unwrap().opens.unwrap()));
                }
            }
            let body = self.world.rigid.get_mut(id).expect("found above");
            for (c, to) in cells {
                body.set_cell(c, to);
            }
            self.ships[k].shell = ship::shell(body);
            self.world.rigid.changed(id);
        } else {
            self.clients[i].link.send(ToClient::Chat("it works again when the ship has landed".into()));
        }
    }

    /// Whether a ship's computer has a map to land on body `t` by ([draft]; the developer, 2026-12-23): of Luna, the first world flown to, only
    /// once a probe stands there, so nobody skips the rockets; the worlds after her are seen from the ship.
    pub(super) fn mapped(&self, t: usize) -> bool {
        let k = &self.space.kept;
        self.world.rows[t].name != "Luna" || k.probe.iter().chain(k.probes.values()).any(|p| p.body as usize == t)
    }

    /// The pilot, client i, picks where the autopilot flies (`ToServer::Bound`): a body, the one it is at to land here, or none, by hand.
    pub(super) fn bound(&mut self, i: usize, to: Option<u16>) {
        let id = self.clients[i].player.id;
        let Some(k) = self.ships.iter().position(|s| s.pilot == Some(id)) else { return };
        if self.clients[i].busy(self.tick, 2) {
            return;
        }
        let Some(p) = self.world.rigid.get(self.ships[k].body).map(|b| b.pos) else { return };
        let here = self.world.nearest(p);
        if let Some(c) = self.ships[k].cross {
            self.clients[i].link.send(ToClient::Chat(format!("On the way to {}, there in {:.0} s; it cannot turn round now.", self.world.rows[c.to as usize].name, c.all - c.gone)));
            return;
        }
        // (still on the ground: nothing to land, and nobody flies yet)
        if self.ships[k].launch.stands() && to.is_none_or(|t| t as usize == here) {
            let was = self.ships[k].to.take();
            let line = match to {
                Some(_) => format!("You are on {} already: pick another world, or jump to fly by hand.", self.world.rows[here].name),
                None if was.is_some() => "The trip is called off.".into(),
                None => return,
            };
            self.clients[i].link.send(ToClient::Chat(line));
            return;
        }
        let mut s = self.ships[k].clone();
        let line = match to.map(usize::from).filter(|t| *t < self.world.bodies.len()) {
            None => {
                (s.to, s.landing) = (None, false);
                "Autopilot off: you fly.".to_string()
            }
            Some(t) if t == here && self.world.bodies[t].gas => format!("{} has no ground to land on: the ship can only circle it.", self.world.rows[t].name),
            Some(t) if t == here => {
                (s.to, s.landing) = (None, true);
                format!("Autopilot: landing on {} under you.", self.world.rows[t].name)
            }
            Some(t) => {
                let name = &self.world.rows[t].name;
                let rho = self.air_at(p).map_or(0.0, |a| a.rho);
                let mass = s.craft.dry + s.flight.fuel;
                // (a giant is circled, not landed on: nothing to climb from, nothing to land on)
                let end = |b: usize, mass: f64, rho: f64, down: bool| {
                    let g = self.world.surface_g(b);
                    ship::away(g, self.world.bodies[b].radius) + if self.world.bodies[b].gas { 0.0 } else { ship::well(&s.craft, mass, g, rho, down) }
                };
                // (the far end's air is not known from here: as none, the third over covers it, and a hand's detour; crates/server/src/tests/ships.rs)
                let gas = self.world.bodies[t].gas;
                let need = (end(here, mass, rho, false) + end(t, mass, 0.0, true)) * 1.3;
                let have = ship::reach(&s.craft, s.flight.fuel);
                let time = self.world.rigid.get(s.body).and_then(|b| trip(&self.world, &b.cells, here, t));
                if !self.clients[i].creative && !self.mapped(t) {
                    format!("The ship's computer has no map of {name} to land by. Send a Luna probe there from a launch gantry first, or fly by hand.")
                } else if time.is_none() {
                    format!("{name} is out of reach of these engines. It takes a better kind.")
                } else if have < need {
                    let full = ship::reach(&s.craft, s.craft.tank);
                    let what = if full >= need { "fill the tanks".to_string() } else { format!("it needs about {:.0} % more tank, or a lighter hull", (((need / (s.craft.thrust / s.craft.flow)).exp() - 1.0) * s.craft.dry / s.craft.tank - 1.0).max(0.01) * 100.0) };
                    format!("Not enough fuel to reach {name}: this load takes the ship {:.0} % of the way. To go there, {what}.", have / need * 100.0)
                } else {
                    // (what this trip leaves, a little on the safe side, against what the autopilot will ask for the way back)
                    let ve = s.craft.thrust / s.craft.flow;
                    let left = mass * (-need / 1.2 / ve).exp() - s.craft.dry;
                    let ground = self.world.bodies[t].centre + DVec3::Z * self.world.bodies[t].radius;
                    let thick = self.air_at(ground).map_or(0.0, |a| a.rho);
                    let want = s.craft.dry * (((end(t, s.craft.dry, thick, false) + end(here, s.craft.dry, 0.0, true)) * 1.3 / ve).exp() - 1.0);
                    let cell = self.world.rigid.get(s.body).and_then(|b| b.cells.iter().find_map(|m| SHIPS.of(*m).filter(|p| p.thrust > 0.0)));
                    let fuel = cell.and_then(|p| SHIPS.fuel.iter().rev().find(|f| f.engine == p.engine));
                    let back = match fuel {
                        _ if left >= want => "There is fuel enough to come back too.".to_string(),
                        Some(f) if want <= s.craft.tank => format!("To come back it needs more fuel than is left then: take {:.0} {}s along.", ((want - left) / f.kg).ceil(), f.item),
                        _ => "Full tanks would not bring it back from there: it needs more tanks for that, or a lighter hull.".to_string(),
                    };
                    // (over a giant nothing can be filled: no way back is no trip)
                    if gas && left < want {
                        format!("Not enough fuel to go to {name} and come back: there is no ground there to refuel on. {}", if want <= s.craft.tank && s.flight.fuel < s.craft.tank * 0.98 { "Fill up first." } else { "It needs more engines or tanks, or a lighter hull." })
                    } else {
                        (s.to, s.landing) = (Some(t as u16), false);
                        format!("Autopilot: to {name}, about {:.0} minutes. It climbs, crosses and {} by itself. {back}", (time.unwrap_or(0.0) + 75.0) / 60.0, if gas { "circles there" } else { "lands" })
                    }
                }
            }
        };
        self.ships[k] = s;
        self.clients[i].link.send(ToClient::Chat(line));
    }

    /// The one tank that the tanks touching the one at `at` make with it, those that feed engines of `kind`: each with what it holds at most,
    /// kg, the lowest first, for that is where its fuel lies. Through the cells of `dug` too, tanks till this tick, which hold nothing.
    fn joined_tank(&self, at: Block, kind: &str, dug: &BTreeMap<PileKey, f64>) -> Vec<(PileKey, f64)> {
        let world = &self.world;
        // (a tank is always an edit: the ground round it need not be made up)
        let part = |b: Block| world.edit(b).and_then(|m| SHIPS.of(m)).filter(|p| p.fuel > 0.0);
        let holds = |b: Block| part(b).filter(|p| p.feeds() == Some(kind)).map_or(0.0, |p| p.fuel);
        let (mut all, mut seen) = (vec![at], BTreeSet::from([key(at)]));
        let mut k = 0;
        while k < all.len() && all.len() < ship::MOST {
            let beside = SIDES.iter().filter_map(|d| step(world, all[k], *d)).filter(|b| holds(*b) > 0.0 || dug.contains_key(&key(*b)));
            let new: Vec<Block> = beside.filter(|b| seen.insert(key(*b))).collect();
            all.extend(new);
            k += 1;
        }
        all.sort_by_key(|b| b.pos.z);
        all.iter().map(|b| (key(*b), holds(*b))).collect()
    }

    /// The tanks of `dug`, each with the kg it held, are gone: what they held goes to the rest of the tank they were part of, as far as that has
    /// room. Each joined tank is walked once, however many of its blocks went (a crater's).
    /// shortcut: what stood there is not known here, so a fusion engine broken beside a kerosene tank leaves it its few kg; no ship flies with both.
    fn drain_to_rest(&mut self, mut dug: BTreeMap<PileKey, f64>) {
        while let Some(&k) = dug.keys().next() {
            let tank = self.joined_tank(unkey(k), ship::CHEMICAL, &dug);
            let mut kg: f64 = tank.iter().filter_map(|t| dug.remove(&t.0)).sum();
            dug.remove(&k);
            for (t, most) in tank.into_iter().filter(|t| t.1 > 0.0) {
                if kg <= 0.0 {
                    break;
                }
                let v = self.tanks.entry(t).or_default();
                let d = (most - *v).clamp(0.0, kg);
                *v += d;
                kg -= d;
            }
        }
    }

    /// Client i's place button on the fuel tank at `at`: tanks that touch are filled as one, by as much of the stack in hand as they take, or
    /// it tells how full they are.
    pub(super) fn fill_tank(&mut self, i: usize, at: Block) {
        let c = &mut self.clients[i];
        if c.vitals.dead.is_some() || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH {
            return;
        }
        // (looking over tanks that touch is work, as walking a hull is)
        let now = self.tick0.wrapping_add(self.tick);
        if now.wrapping_sub(c.helm_used) < TICK_HZ as u64 / 2 && c.helm_used != 0 {
            return;
        }
        c.helm_used = now;
        let Some(kind) = SHIPS.of(self.world.block(at)).filter(|p| p.fuel > 0.0).and_then(|p| p.feeds()) else { return };
        let room = self.joined_tank(at, kind, &BTreeMap::new());
        let c = &mut self.clients[i];
        let (has, whole) = level(&self.tanks, &room);
        let k = c.hand as usize;
        let held = c.slots.get(k).copied().flatten();
        let fuel = held.and_then(|s| SHIPS.fuel_of(s.item)).filter(|f| f.engine == kind);
        let line = match (fuel, held) {
            (Some(f), Some(s)) if has < whole - 1.0 => {
                let used = (((whole - has) / f.kg).ceil() as u16).clamp(1, s.n);
                c.slots[k] = (s.n > used).then_some(Stack { n: s.n - used, ..s });
                let feet = c.phys.pos;
                if let Some(left) = self.pour(&room, f, s.item, used) {
                    let over = items::give(&mut self.clients[i].slots, left);
                    if over > 0 {
                        self.lay(self.world.block_at(feet + phys::up(&self.world, feet) * 0.3), vec![Stack { n: over, ..left }], (0, 0));
                    }
                }
                self.clients[i].inv_dirty = true;
                let now = level(&self.tanks, &room).0;
                format!("Fuel: {now:.0} of {whole:.0} kg")
            }
            _ => format!("Fuel: {has:.0} of {whole:.0} kg{}", if has < whole - 1.0 { if kind == ship::CHEMICAL { ". Use a stack of propellant canisters on it to fill it" } else { ". Use fusion cells on it to fill it" } } else { ", full" }),
        };
        self.clients[i].link.send(ToClient::Chat(line));
    }

    /// `n` of `item`, the fuel `f`, already taken from who held it, poured into the standing `tanks` (each with what it holds at most), in their
    /// order; what is over is lost, as with the last canister into a tank near full. The empties it leaves.
    pub(super) fn pour(&mut self, tanks: &[(PileKey, f64)], f: &ship::Fuel, item: u16, n: u16) -> Option<Stack> {
        let mut more = f.kg * n as f64;
        for &(t, most) in tanks {
            let v = self.tanks.entry(t).or_default();
            let d = (most - *v).clamp(0.0, more);
            *v += d;
            more -= d;
        }
        let left = f.empties(n);
        *self.item_made.entry(item).or_default() -= n as i64;
        *self.matter_out.entry("ships").or_default() += engine::recipes::mass(item) * n as f64 - left.map_or(0.0, |e| engine::recipes::mass(e.item) * e.n as f64);
        if let Some(e) = left {
            *self.item_made.entry(e.item).or_default() += e.n as i64;
        }
        left
    }

    /// Whether ship `s`'s body moved by `shift` has a cell in a solid block.
    fn hits(&self, body: &Rigid, shell: &[DVec3], up: DVec3, shift: DVec3) -> bool {
        // (moved less than a block, only a cell with its front side open can meet what the one before it did not)
        let to = body.rot.inverse() * shift;
        let front = [IVec3::X, IVec3::Y, IVec3::Z].map(|a| a * to.dot(a.as_dvec3()).signum() as i32 * (to.dot(a.as_dvec3()).abs() > 1e-6) as i32);
        shell.iter().filter(|c| shift == DVec3::ZERO || front.iter().any(|f| *f != IVec3::ZERO && !body.solid(c.floor().as_ivec3() + *f))).any(|c| {
            let mid = body.to_world(*c) + shift;
            // (a crown's leaves give way)
            [-0.45, 0.45].iter().any(|h| BLOCKS.get(self.world.block(self.world.block_at(mid + up * *h))).is_some_and(|d| d.solid && d.fluff.is_none()))
        })
    }

    /// Every ship a tick on, those aboard with it; one down and still settled into blocks.
    pub(super) fn ships(&mut self, changed: &mut Vec<(Block, u16)>) {
        let mut k = 0;
        while k < self.ships.len() {
            let Some(at) = self.world.rigid.list.iter().position(|b| b.id == self.ships[k].body) else {
                let s = self.ships.swap_remove(k);
                self.let_go_helm(s.pilot);
                continue;
            };
            // its pilot dead, gone, moved or a spectator: the helm is free, and unbound it lands
            let pilot = self.ships[k].pilot;
            if pilot.is_some_and(|p| !self.clients.iter().any(|c| c.player.id == p && c.rides && !c.spectator && c.vitals.dead.is_none())) {
                self.ships[k].pilot = None;
                self.ships[k].landing |= self.ships[k].to.is_none();
                self.let_go_helm(pilot);
            }
            // (taken out while it moves: the world is asked by its own cells)
            let mut body = self.world.rigid.list.remove(at);
            let mut s = self.ships[k].clone();
            let aboard: Vec<(usize, u32, DVec3, DVec3)> = {
                let r = body.shape().radius + phys::HEIGHT + 1.0;
                self.clients.iter().enumerate().filter(|(_, c)| !c.spectator && c.seat.is_none() && c.phys.pos.distance(body.pos) < r).map(|(i, c)| (i, body.id, body.to_local(c.phys.pos), body.rot.inverse() * c.phys.fwd)).collect()
            };
            let knock = self.fly(&mut s, &mut body);
            // (one who leaves the server stays in the list as it was; one who gets out here is taken off)
            for c in &self.clients {
                match aboard.iter().find(|a| self.clients[a.0].player.id == c.player.id && body.aboard(a.2)) {
                    _ if s.pilot == Some(c.player.id) => s.riders.insert(c.player.name.clone(), s.helm.as_dvec3() + 0.5),
                    Some(a) => s.riders.insert(c.player.name.clone(), a.2),
                    None => s.riders.remove(&c.player.name),
                };
            }
            // (only who stands in or on it is hurt when it strikes, not who stands near)
            let struck: Vec<usize> = aboard.iter().filter(|a| body.aboard(a.2)).map(|a| a.0).collect();
            self.world.rigid.list.insert(at, body);
            if !self.world.rigid.decks.contains(&s.body) {
                self.world.rigid.decks.push(s.body);
            }
            let rigid = std::mem::take(&mut self.world.rigid);
            self.carry(&rigid, &aboard);
            self.world.rigid = rigid;
            if knock > SOFT {
                let ids: Vec<usize> = struck.into_iter().chain(s.pilot.and_then(|p| self.clients.iter().position(|c| c.player.id == p))).collect();
                for i in ids {
                    let c = &mut self.clients[i];
                    let name = c.player.name.clone();
                    if !c.creative && c.vitals.hurt(vitals::impact_damage(knock), || format!("{name} crashed at {knock:.0} m/s")) {
                        let line = c.vitals.dead.clone();
                        self.died(&line.unwrap_or_default());
                    }
                }
            }
            let settle = s.still >= SETTLE_S && (s.flew || s.pilot.is_none());
            self.ships[k] = s;
            self.hold_pilot(k);
            if settle && self.settle_ship(k, changed) {
                continue;
            }
            if settle {
                // (no room: again in a second)
                self.ships[k].still = self.dt;
            }
            self.air_ship(k);
            self.tell_helm(k);
            k += 1;
        }
    }

    /// Once a second: ship k's life support looks at the cabin it stands in, fills what is new of it with oxygen from the tanks in it and
    /// draws what those inside breathe; those aboard are told when that changes.
    fn air_ship(&mut self, k: usize) {
        if !self.ships[k].craft.air || !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        let mut s = self.ships[k].clone();
        let Some(body) = self.world.rigid.get(s.body) else { return };
        let was = std::mem::take(&mut s.cabin);
        let mut airs = Airs::Leaks;
        let breath = self.tick.is_multiple_of(luna::BREATH_S * TICK_HZ as u64);
        // (just loaded, the cabin is as it was left: full)
        let full = was.is_empty() && s.airs == Some(Airs::Good);
        for (from, slots) in s.chests.iter_mut().filter(|c| ship::is_air(body.cell(c.0))).take(UNITS) {
            let mut open = SIDES.iter().map(|d| *from + *d).filter(|c| !body.solid(*c)).peekable();
            if open.peek().is_some() && open.all(|c| s.cabin.contains(&c)) {
                continue;
            }
            if !luna::has_oxygen(slots) {
                airs = if airs == Airs::Good { airs } else { Airs::Dry };
                continue;
            }
            let cells = ship::cabin(body, *from, luna::ROOM_MAX);
            if cells.is_empty() {
                continue;
            }
            let inside = self.clients.iter().filter(|c| c.vitals.dead.is_none() && !c.creative && !c.spectator && breathes(body, &cells, c.phys.pos)).count();
            let new = if full { 0 } else { cells.difference(&was).count() };
            let kg = new as f64 * luna::FILL_KG + if breath { inside as f64 * luna::BREATH_KG * luna::BREATH_S as f64 } else { 0.0 };
            let Some(moved) = luna::draw_oxygen(slots, kg) else {
                airs = if airs == Airs::Good { airs } else { Airs::Dry };
                continue;
            };
            for (item, d) in moved {
                *self.item_made.entry(item).or_default() += d;
            }
            airs = Airs::Good;
            s.cabin.extend(cells);
        }
        if s.chests.iter().all(|c| !ship::is_air(body.cell(c.0))) {
            airs = Airs::Dry;
        }
        if s.airs != Some(airs) {
            s.airs = Some(airs);
            let line = match airs {
                Airs::Good => format!("Life support: the cabin's {} m3 are fit to breathe.", s.cabin.len()),
                Airs::Leaks => "Life support: no air! The cabin is open: shut its hatches, or a wall is missing. Wear a space suit.".into(),
                Airs::Dry => "Life support: no oxygen in it! Land and put an oxygen tank in. Wear a space suit.".into(),
            };
            for c in self.clients.iter().filter(|c| s.riders.contains_key(&c.player.name)) {
                c.link.send(ToClient::Chat(line.clone()));
            }
        }
        self.ships[k] = s;
    }

    /// Whether feet at `p` stand in the air a ship in flight keeps.
    pub(super) fn ship_air(&self, p: DVec3) -> bool {
        self.ships.iter().any(|s| !s.cabin.is_empty() && self.world.rigid.get(s.body).is_some_and(|b| breathes(b, &s.cabin, p)))
    }

    /// Player `id` told it has no helm any more, and out of its seat if it still sits there.
    fn let_go_helm(&mut self, id: Option<u32>) {
        let Some(c) = id.and_then(|p| self.clients.iter_mut().find(|c| c.player.id == p)) else { return };
        if c.rides {
            (c.seat, c.rides) = (None, false);
        }
        c.link.send(ToClient::Helm(None));
    }

    /// Client i, back on the server, stood where it was in the ship it left by.
    pub(super) fn board_again(&mut self, i: usize) {
        let name = &self.clients[i].player.name;
        let Some((s, l)) = self.ships.iter().find_map(|s| Some((s, *s.riders.get(name)?))) else { return };
        let Some((p, mid)) = self.world.rigid.get(s.body).map(|b| (b.to_world(l), b.to_world(s.helm.as_dvec3() + 0.5))) else { return };
        if phys::blocked(&self.world, p) {
            return self.stand_by(i, mid);
        }
        let c = &mut self.clients[i];
        (c.phys.pos, c.phys.vel) = (p, DVec3::ZERO);
        c.player.pos = p.to_array();
    }

    /// What the tick's edits did to the ships' things on the ground: a tank dug up leaves its propellant to those it was joined to, a cockpit
    /// its leave to fly without a pad.
    pub(super) fn note_ships(&mut self, changed: &[(Block, u16)]) {
        let mut dug = BTreeMap::new();
        for (b, _) in changed {
            let m = self.world.block(*b);
            if SHIPS.of(m).is_none_or(|p| p.fuel <= 0.0) {
                if let Some(kg) = self.tanks.remove(&key(*b)) {
                    dug.insert(key(*b), kg);
                }
            }
            if !ship::is_helm(m) {
                self.flown.remove(&key(*b));
            }
        }
        self.drain_to_rest(dug);
    }

    /// Ship `s` with its `body` one tick on; the speed it struck the land at, m/s.
    fn fly(&mut self, s: &mut Ship, body: &mut Rigid) -> f64 {
        let dt = self.dt;
        let p = body.pos;
        let world = &self.world;
        let near = world.nearest(p);
        let high = world.altitude(p);
        // (over ground not loaded yet it waits: there is nothing to land on)
        if s.cross.is_none() && !world.loaded(near) && high < ship::CLEAR + 500.0 {
            return 0.0;
        }
        let pilot = s.pilot.and_then(|r| self.clients.iter().find(|c| c.player.id == r && c.rides && c.vitals.dead.is_none()));
        s.pilot = pilot.map(|c| c.player.id);
        if s.cross.is_some() {
            self.cross(s, body);
            return 0.0;
        }
        if self.count_down(s, body) {
            return 0.0;
        }
        let (pull, up) = (world.gravity(p), phys::up(world, p));
        let r = body.shape().radius;
        let stick = pilot.map(|c| {
            let i = &c.last;
            let level = phys::tangent(c.phys.fwd, up, c.phys.fwd);
            let look = DQuat::from_axis_angle(level.cross(up).normalize_or(DVec3::X), i.pitch as f64) * level;
            Stick { fwd: i.mv[0] as f64, right: i.mv[1] as f64, rise: i.jump as i32 as f64 - i.down as i32 as f64, look }
        });
        let moved = stick.is_some_and(|k| k.fwd != 0.0 || k.right != 0.0 || k.rise != 0.0);
        // a hand on the stick takes over from the autopilot
        if moved && !s.launch.rising() && (s.to.is_some() || s.landing) {
            (s.to, s.landing) = (None, false);
            if let Some(c) = pilot {
                c.link.send(ToClient::Chat("Autopilot off: you fly.".into()));
            }
        }
        // standing, with nothing asked of it, it stays down
        let rest = s.still > 0.0 && s.to.is_none() && stick.is_none_or(|k| k.rise <= 0.0);
        // the ground under its keel
        let keel = s.shell.iter().map(|c| (body.to_world(*c) - p).dot(up)).fold(0.0, f64::min) - 0.5;
        let gas = world.bodies[near].gas;
        s.landing &= !gas;
        let ground = if gas { high + keel } else if high < engine::world::AMP + 400.0 + r { engine::edit::aim(world, p + up * keel, -up, 500.0).map_or(500.0, |h| (p + up * keel - world.block_centre(h.0)).dot(up) - 0.5) } else { high - engine::world::AMP };
        let stick = liftoff::leave(s, stick, high, dt);
        let air = self.air_at(p);
        // the turning of the frame it flies in, as pushes: so a climb is one against the stars
        let f = world.frame_at(p);
        let w = turning(world, f);
        let from = p - world.nominal(f);
        let free = high > ship::LOW;
        let spin = if free { -w.cross(w.cross(from)) } else { DVec3::ZERO };
        // (the turning's push across its way as a turn of its velocity, half before the step and half after: added as a push it wound every
        // orbit up or down by 100 m in a quarter of an hour)
        let veer = if free { DQuat::from_scaled_axis(-w * dt) } else { DQuat::IDENTITY };
        let a = Around { g: pull + spin, up, high: if s.to.is_some() || s.landing { 0.0 } else { high }, ground, rho: air.as_ref().map_or(0.0, |a| a.rho), wind: air.map_or(DVec3::ZERO, |a| a.wind), round: self.path(p, s.flight.v).is_some_and(|p| p.stays()) };
        // clear of the ground, the autopilot's crossing begins
        if let Some(t) = s.to.filter(|_| high >= ship::CLEAR) {
            let off = world.to_inertial(p) - world.pose(near, world.time).centre;
            s.cross = Some(Crossing { from: near as u16, to: t, off, gone: 0.0, all: trip(world, &body.cells, near, t as usize).unwrap_or(600.0) });
            return 0.0;
        }
        // (over a giant there is nothing to land on: with nobody at the helm it goes on circling)
        let stick = stick.or(gas.then(Stick::default));
        let flown = if s.landing { None } else if s.to.is_some() { Some(Stick { rise: 1.0, look: up, ..Default::default() }) } else { stick };
        if rest {
            (s.flight.v, s.flight.burn) = (DVec3::ZERO, 0.0);
            // (on a giant's clouds it lies, never as blocks)
            s.still += if gas { 0.0 } else { dt };
            return 0.0;
        }
        s.flight.v = veer * s.flight.v;
        s.flight.step(&s.craft, &a, flown, dt);
        s.flight.v = veer * s.flight.v;
        // the nose after the look, when it is flown, and upright under the pull
        let mut rot = (DQuat::from_rotation_arc(body.rot * DVec3::Z, up).to_scaled_axis().clamp_length_max(TURN * dt), 0.0f64);
        if let Some(k) = flown.filter(|k| s.to.is_none() && (k.fwd != 0.0 || k.right != 0.0)) {
            let (nose, look) = (phys::tangent(body.rot * s.nose, up, up), phys::tangent(k.look, up, up));
            rot.1 = (nose.cross(look).dot(up).atan2(nose.dot(look)) * 1.5 * dt).clamp(-TURN * dt, TURN * dt);
        }
        let was = body.rot;
        body.rot = (DQuat::from_axis_angle(up, rot.1) * DQuat::from_scaled_axis(rot.0) * was).normalize();
        let land = high < engine::world::AMP + engine::world::BUILD_HEADROOM + r + s.flight.v.length() * dt;
        if land && body.rot.angle_between(was) > 1e-6 && self.hits(body, &s.shell, up, DVec3::ZERO) {
            body.rot = was;
        }
        let mut knock: f64 = 0.0;
        // (the sea bears it: it comes down on the water, not on its bed)
        // (as a giant's cloud tops bear whoever stands on them)
        let clouds = |p: DVec3, d: DVec3| gas && d.dot(up) < 0.0 && world.altitude(p + d) + keel < 0.0;
        let sea = |p: DVec3, d: DVec3| clouds(p, d) || d.dot(up) < 0.0 && world.water_surface(p + d + up * (keel + 0.5)).is_some() && world.water_surface(p + up * (keel + 0.5) - d).is_none();
        let n = if land { (s.flight.v.length() * dt / 0.8).ceil().max(1.0) as usize } else { 1 };
        for _ in 0..n {
            let d = s.flight.v * (dt / n as f64);
            if !land || !self.hits(body, &s.shell, up, d) && !sea(body.pos, d) {
                body.pos += d;
                continue;
            }
            // on only up and down, or only across, or not at all
            let v = s.flight.v;
            let rise = up * v.dot(up);
            let keep = [rise, v - rise, DVec3::ZERO].into_iter().find(|v| !self.hits(body, &s.shell, up, *v * (dt / n as f64)) && !sea(body.pos, *v * (dt / n as f64))).unwrap_or(DVec3::ZERO);
            knock = knock.max((v - keep).length());
            if v.dot(up) > 0.0 && keep.dot(up) < 1e-6 && !s.held {
                s.held = true;
                if let Some(c) = pilot {
                    c.link.send(ToClient::Chat("Something holds the ship down: clear the blocks over it, and any earth left inside its hull.".into()));
                }
            }
            s.flight.v = keep;
            body.pos += keep * (dt / n as f64);
        }
        let down = s.flight.v.dot(up) <= 0.05 && s.flight.v.length() < 0.5 && land && (self.hits(body, &s.shell, up, -up * 0.12) || sea(body.pos, -up * 0.12));
        s.still = if down && stick.is_none_or(|k| k.rise <= 0.0) && s.to.is_none() { s.still + dt } else { 0.0 };
        if s.still == 0.0 {
            s.told = false;
        }
        s.flew |= !down;
        // out of a body's reach, or into one: its frame's
        if let Some(q) = self.world.reframe(&mut body.pos, &mut s.flight.v) {
            body.rot = (q * body.rot).normalize();
        }
        (body.v, body.w, body.asleep, body.idle) = (s.flight.v, DVec3::ZERO, false, 0.0);
        knock
    }

    /// Ship `s` a tick on in its crossing: its place on the path between its two bodies as they stand now, its burns paid, its floor turned
    /// slowly to the goal. There, it lands.
    fn cross(&self, s: &mut Ship, body: &mut Rigid) {
        let world = &self.world;
        let Some(mut c) = s.cross else { return };
        let at = |t: f64| c.at(t, world.pose(c.from as usize, world.time).centre, world.pose(c.to as usize, world.time).centre, world.bodies[c.to as usize].radius);
        let was = c.gone;
        let now = (was + self.dt).min(c.all);
        let v = (at(now) - at(was)) / self.dt;
        let (f, x) = (world.frame_at(body.pos), world.locate(at(now)));
        let cost = ship::away(world.surface_g(c.from as usize), world.bodies[c.from as usize].radius) + ship::away(world.surface_g(c.to as usize), world.bodies[c.to as usize].radius);
        let dv = cost * (c.burnt(now) - c.burnt(was));
        let mass = s.craft.dry + s.flight.fuel;
        s.flight.fuel = (s.flight.fuel - mass * (1.0 - (-dv * s.craft.flow / s.craft.thrust).exp())).max(0.0);
        s.flight.burn = if dv > 0.0 { 1.0 } else { 0.0 };
        let (from, to) = (world.pose(f, world.time).rot, world.pose(x.1, world.time).rot.inverse());
        body.rot = to * from * body.rot;
        body.pos = x.0;
        s.flight.v = to * v;
        // (its floor to the goal over the second half: down is there when it lands)
        let up = to * (at(now) - world.pose(if now * 2.0 < c.all { c.from } else { c.to } as usize, world.time).centre).normalize_or(DVec3::Z);
        body.rot = (DQuat::from_scaled_axis(DQuat::from_rotation_arc(body.rot * DVec3::Z, up).to_scaled_axis().clamp_length_max(0.1 * self.dt)) * body.rot).normalize();
        (body.v, body.w, body.asleep, body.idle) = (DVec3::ZERO, DVec3::ZERO, false, 0.0);
        c.gone = now;
        s.cross = Some(c);
        if now >= c.all {
            (s.cross, s.to, s.landing, s.flight.v) = (None, None, true, DVec3::ZERO);
            // a giant has no ground: the ship circles it, engines off, at the speed that takes against the stars
            if world.bodies[c.to as usize].gas {
                let (from, w) = (body.pos - world.nominal(x.1), turning(world, x.1));
                let round = w.cross(from);
                (s.landing, s.flight.v) = (false, round.try_normalize().unwrap_or(up.any_orthonormal_vector()) * (world.gravity(body.pos).length() * from.length()).sqrt() - round);
                if let Some(p) = self.clients.iter().find(|p| Some(p.player.id) == s.pilot) {
                    p.link.send(ToClient::Chat(format!("The ship circles {} over its clouds, engines off: there is no ground to land on. 1 to 9 pick where to go next.", world.rows[c.to as usize].name)));
                }
            }
        }
    }

    /// Ship k set back into the grid where it stands: at its nearest quarter turn, up to `LIFT` layers higher where the ground is in the
    /// way. False when it does not fit; then it stands as the body it is.
    fn settle_ship(&mut self, k: usize, changed: &mut Vec<(Block, u16)>) -> bool {
        let s = self.ships[k].clone();
        let Some(body) = self.world.rigid.get(s.body).cloned() else { return false };
        let at = self.world.block_at(body.to_world(s.helm.as_dvec3() + 0.5));
        let (rot, flip) = cell_turn(&self.world, at);
        let q = rot.inverse() * body.rot;
        let quarter = (2.0 * q.z.atan2(q.w) / std::f64::consts::FRAC_PI_2).round().rem_euclid(4.0) as usize;
        let [c, n] = engine::edit::TURNS[quarter];
        // (a step in the body's cells as one in the grid's)
        let across = |o: IVec3| IVec3::new(o.x * c - o.y * n, if flip { -(o.x * n + o.y * c) } else { o.x * n + o.y * c }, o.z);
        let cells: Vec<(IVec3, u16)> = (0..body.cells.len() as i32)
            .map(|j| IVec3::new(j % body.dims.x, (j / body.dims.x) % body.dims.y, j / (body.dims.x * body.dims.y)))
            .map(|c| (c, body.cell(c)))
            .filter(|c| c.1 != AIR)
            .collect();
        let place = |s: &Server, lift: i32| -> Option<Vec<Block>> {
            cells.iter().map(|(c, _)| step(&s.world, at, across(*c - s.ships[k].helm) + IVec3::Z * lift).filter(|b| BLOCKS.get(s.world.block(*b)).is_none_or(|d| !d.solid || d.fluff.is_some()))).collect()
        };
        let Some(to) = (0..=LIFT).find_map(|l| place(self, l)) else {
            if !self.ships[k].told {
                self.ships[k].told = true;
                if let Some(c) = self.clients.iter().find(|c| Some(c.player.id) == s.pilot) {
                    c.link.send(ToClient::Chat("Landed, but the ground is too uneven for the ship to stand as blocks here. You can still get out, or lift off to a flatter place.".into()));
                }
            }
            return false;
        };
        // who stands in it stands where they stood in the grid's
        let riders: Vec<(usize, DVec3)> = self.clients.iter().enumerate().filter(|(_, c)| !c.spectator && c.seat.is_none()).map(|(i, c)| (i, body.to_local(c.phys.pos))).filter(|(_, l)| l.cmpge(DVec3::splat(-0.5)).all() && l.cmple(body.dims.as_dvec3() + 2.0).all()).collect();
        let pilot = s.pilot.and_then(|p| self.clients.iter().position(|c| c.player.id == p));
        self.world.rigid.remove(s.body);
        self.world.rigid.decks.retain(|d| *d != s.body);
        self.ships.remove(k);
        let mut full = s.flight.fuel;
        let mut faces: HashMap<u16, u16> = HashMap::new();
        let mut helm = at;
        for ((c, m), b) in cells.iter().zip(&to) {
            // (its twin for the way it now faces)
            let m = *faces.entry(*m).or_insert_with(|| BLOCKS.get(*m).filter(|d| turned(*m, (d.turn as usize + 1) % 4) != *m).map_or(*m, |d| {
                let t = engine::edit::TURNS[d.turn as usize];
                let g = across(IVec3::new(t[0], if s.flip { -t[1] } else { t[1] }, 0));
                turned(*m, engine::edit::TURNS.iter().position(|t| (t[0], t[1]) == (g.x, g.y)).unwrap_or(0))
            }));
            // (a torch, a rail or an open door in the way drops, its other half with it; leaves give way)
            let old = self.world.block(*b);
            if old != AIR && BLOCKS.get(old).is_some_and(|d| d.fluff.is_none()) {
                if let Some(p) = engine::edit::partner(&self.world, *b, old).filter(|p| !to.contains(p)) {
                    self.world.set_block(p, AIR);
                    changed.push((p, AIR));
                }
                self.knock_off(*b, old);
            }
            self.world.set_block(*b, m);
            changed.push((*b, m));
            if let Some(x) = s.chests.iter().find(|x| x.0 == *c) {
                self.chests.insert(key(*b), x.1.clone());
            }
            if let Some(x) = s.furnaces.iter().find(|x| x.0 == *c) {
                self.furnaces.insert(key(*b), x.1.clone());
            }
            if let Some(x) = s.charge.iter().find(|x| x.0 == *c) {
                self.elec.stored.insert(key(*b), x.1);
            }
            if *c == s.helm {
                helm = *b;
            }
            if let Some(p) = SHIPS.of(m).filter(|p| p.fuel > 0.0) {
                let has = full.min(p.fuel);
                full -= has;
                if has > 0.0 {
                    self.tanks.insert(key(*b), has);
                }
            }
        }
        // (one that never left its pad has its first flight still to come)
        if s.flew || !s.launch.first {
            self.flown.insert(key(helm));
        }
        // (the cabin's air stays in it)
        if let Some(unit) = cells.iter().zip(&to).find(|c| ship::is_air(c.0 .1)).map(|c| *c.1) {
            self.rooms.insert(key(unit), s.cabin.iter().filter_map(|c| step(&self.world, helm, across(*c - s.helm))).collect());
        }
        for (i, l) in riders {
            let d = l - (s.helm.as_dvec3() + 0.5);
            let mid = self.world.block_centre(helm);
            let q = rot * DQuat::from_rotation_z(quarter as f64 * std::f64::consts::FRAC_PI_2);
            let up = phys::up(&self.world, mid);
            let p = mid + q * d;
            let to = (0..40).map(|h| p + up * (h as f64 * 0.05)).find(|p| !phys::blocked(&self.world, *p)).unwrap_or(p);
            let c = &mut self.clients[i];
            (c.phys.pos, c.phys.vel) = (to, DVec3::ZERO);
            c.player.pos = to.to_array();
        }
        // who left the server aboard comes back to it here
        for (name, l) in &s.riders {
            if let Some(a) = self.absent.get_mut(name) {
                let mid = self.world.block_centre(helm);
                a.pos = (mid + rot * DQuat::from_rotation_z(quarter as f64 * std::f64::consts::FRAC_PI_2) * (*l - (s.helm.as_dvec3() + 0.5))).to_array();
            }
        }
        if let Some(i) = pilot {
            let name = self.world.rows[helm.body as usize].name.clone();
            self.stand_by(i, self.world.block_centre(helm));
            self.clients[i].link.send(ToClient::Chat(format!("Landed on {name}: the ship stands as blocks again. Use the cockpit to fly on.")));
        }
        true
    }

    /// Ship k's instruments to its pilot, four times a second.
    fn tell_helm(&self, k: usize) {
        let s = &self.ships[k];
        let (Some(c), Some(b)) = (s.pilot.and_then(|p| self.clients.iter().find(|c| c.player.id == p)), self.world.rigid.get(s.body)) else { return };
        if !self.tick.is_multiple_of(TICK_HZ as u64 / 4) {
            return;
        }
        let up = phys::up(&self.world, b.pos);
        let g = self.world.gravity(b.pos).length();
        let eta = s.cross.map_or(0.0, |c| (c.all - c.gone) as f32);
        c.link.send(ToClient::Helm(Some(Helm {
            body: s.body,
            seat: (s.helm.as_dvec3() + DVec3::new(0.5, 0.5, 0.3)).to_array(),
            fuel: s.flight.fuel as f32,
            tank: s.craft.tank as f32,
            high: self.world.altitude(b.pos) as f32,
            climb: s.flight.v.dot(up) as f32,
            speed: s.flight.v.length() as f32,
            lift: (s.craft.thrust / ((s.craft.dry + s.flight.fuel) * g.max(0.01))).min(99.0) as f32,
            burn: (s.flight.burn * 100.0) as u8,
            to: s.to,
            landing: s.landing,
            eta,
            path: self.path(b.pos, s.flight.v).filter(|_| s.cross.is_none()),
        })));
    }

    /// Where a ship at `p` going at `v` goes with its engines off; None under `ship::LOW`, or far from every body.
    pub(super) fn path(&self, p: DVec3, v: DVec3) -> Option<ship::Path> {
        let (w, f) = (&self.world, self.world.frame_at(p));
        let b = w.bodies.get(f)?;
        let x = p - b.centre;
        // (what the body's turning adds to its speed over the ground)
        (x.length() - b.radius > ship::LOW).then(|| ship::Path::of(w, f, x, v + turning(w, f).cross(x)))
    }

    /// The ships as saved and hashed.
    pub(super) fn ships_file(&self) -> ShipsFile {
        let block = |k: &PileKey| Block { body: k.0, face: k.1, pos: IVec3::new(k.2, k.3, k.4) };
        ShipsFile {
            flying: self.ships.iter().map(|s| ShipFile { body: s.body, flight: s.flight, helm: s.helm, nose: s.nose, flip: s.flip, chests: s.chests.clone(), furnaces: s.furnaces.clone(), charge: s.charge.clone(), riders: s.riders.clone(), to: s.to.filter(|_| !s.launch.stands()), landing: s.landing, cross: s.cross }).collect(),
            tanks: self.tanks.iter().map(|(k, v)| (block(k), *v)).collect(),
            flown: self.flown.iter().map(block).collect(),
        }
    }

    /// The ships of a save put back: one whose body did not load is left out. Nobody is at a helm: it lands by itself, or flies on to where
    /// its autopilot was bound.
    pub(super) fn load_ships(&mut self, f: &ShipsFile) {
        self.tanks = f.tanks.iter().map(|(b, v)| (key(*b), *v)).collect();
        self.flown = f.flown.iter().map(|b| key(*b)).collect();
        for s in &f.flying {
            let Some(b) = self.world.rigid.get_mut(s.body) else { continue };
            if self.ships.iter().any(|o| o.body == s.body) {
                continue;
            }
            b.shape();
            // (a cockpit's cell that is none, in a damaged save: the one there is, or the first cell)
            let helm = if ship::is_helm(b.cell(s.helm)) { s.helm } else { b.cells.iter().position(|m| ship::is_helm(*m)).map_or(IVec3::ZERO, |k| IVec3::new(k as i32 % b.dims.x, k as i32 / b.dims.x % b.dims.y, k as i32 / (b.dims.x * b.dims.y))) };
            let craft = Craft { area: ship::area(b), ..Craft::of(&b.cells) };
            let flight = Flight { fuel: s.flight.fuel.clamp(0.0, craft.tank), ..s.flight };
            self.ships.push(Ship { body: s.body, pilot: None, flight, craft, shell: ship::shell(b), helm, nose: s.nose, flip: s.flip, chests: s.chests.clone(), furnaces: s.furnaces.clone(), charge: s.charge.clone(), riders: s.riders.clone(), to: s.to, landing: s.landing || s.to.is_none(), cross: s.cross, flew: true, still: 0.0, told: false, held: false, cabin: HashSet::new(), airs: Some(Airs::Good), launch: Default::default() });
        }
    }
}
