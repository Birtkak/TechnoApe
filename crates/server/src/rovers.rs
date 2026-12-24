//! Server: the rovers (ADR 0627, `engine::rover`). One in hand is put down with the place button; its driver's client drives it and tells each place, checked
//! here against its speed and the blocks in its way, and one nobody drives rolls out and stands by this server's own steps. What its rack
//! holds is kept in `chests` under a cell of its own (`rover::rack`), and goes with it. One standing on a ship's floor as it lifts off is
//! lashed down there: it goes along, and stands where it stood when the ship settles.
//! shortcut: rovers, players and animals pass through one another.
use engine::notice::{Notice, Tone};
use super::*;
use engine::depths;
use engine::rover::{self, Drive, Kind, Order, Seen, Stick};

/// Ticks a rover is taken to be in the air after a geyser had it, and the metres a word from its driver may move it then ([draft]).
const THROWN: u64 = 30 * TICK_HZ as u64;
const THROWN_M: f64 = 60.0 / TICK_HZ;
/// The share of its power a charger needs to work.
const WORKS: f32 = 0.2;
/// Ticks between two answers that put a rover back.
const PUT_BACK: u64 = 5;
/// Ticks a rover at rest waits between two looks at the ground under it.
const LOOK: u64 = 20;
/// Ticks a second press to get out too deep counts within.
const SURE: u64 = 4 * TICK_HZ as u64;
/// A driver who says nothing this many ticks has let go of the wheel.
const SILENT: u64 = 20;
/// The most a wave lifts a boat between two words of its driver, m.
const WAVE_M: f64 = 2.0;
/// How near a player must be for a boat nobody drives to ride the waves, m.
const AFLOAT_M: f64 = 200.0;
/// This many ticks unmoved it rests.
const REST: u32 = 20;

pub(super) struct Rover {
    pub(super) id: u32,
    /// Which of `rover::KINDS` it is.
    pub(super) kind: u8,
    pub(super) at: Drive,
    /// Metres its battery drives yet.
    pub(super) battery: f64,
    pub(super) lamp: bool,
    pub(super) seats: [Option<u32>; 2],
    /// The flying ship it stands in, and where in its cells.
    pub(super) aboard: Option<(u32, Drive)>,
    /// What the sun gives it, m a second, looked at once a second; whether a charger fills it.
    sun: f64,
    pub(super) plugged: bool,
    /// Metres its driver may still move it now; the tick of the last word, and of the last time it was put back, and how often it was.
    allow: f64,
    /// The speed that grows by, m/s: a rover that ran out still rolls.
    pace: f64,
    pub(super) empty: bool,
    pub(super) heard: u64,
    back: u64,
    pub(super) put: u8,
    /// Ticks it has not moved.
    pub(super) still: u32,
    /// How far its hull has given way under the water, 1 and it is crushed (`depths::strain`); whether its two were told it creaks.
    pub(super) strain: f64,
    creaks: bool,
    /// Seconds it has leant on the ice over it (`europa::melt_up`).
    pub(super) leans: u8,
    /// Its driver steers it up.
    pub(super) rises: bool,
    /// Until which tick a geyser has it in the air.
    thrown: u64,
}

impl Rover {
    pub(super) fn new(id: u32, kind: u8, at: Drive, battery: f64) -> Rover {
        Rover { id, kind, at, battery, lamp: false, seats: [None; 2], aboard: None, sun: 0.0, plugged: false, allow: 0.0, pace: rover::KINDS[kind as usize].fast, empty: battery <= 0.0, heard: 0, back: 0, put: 0, still: 0, strain: 0.0, creaks: false, leans: 0, rises: false, thrown: 0 }
    }

    pub(super) fn row(&self) -> &'static Kind {
        &rover::KINDS[self.kind as usize]
    }

    pub(super) fn seen(&self) -> Seen {
        let range = self.row().range;
        Seen {
            id: self.id,
            kind: self.kind,
            at: self.aboard.map_or(self.at, |a| a.1),
            seats: self.seats,
            // (what is left of the last percent still shows as one)
            battery: (self.battery / range * 100.0).ceil().clamp(0.0, 100.0) as u8,
            empty: self.empty,
            filling: self.plugged || self.sun > 0.0 && self.battery < range,
            lamp: self.lamp,
            put: self.put,
            strain: (self.strain * 100.0).clamp(0.0, 100.0) as u8,
            aboard: self.aboard.map(|a| a.0),
        }
    }
}

/// A rover as saved: its id, place, battery and lamps, the ship it is aboard with its place there, and its rack's slots. (Its kind, if it is another
/// craft, is beside it: `save::Save::crafts`.)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RoverFile {
    pub id: u32,
    pub at: Drive,
    pub battery: f64,
    pub lamp: bool,
    pub aboard: Option<(u32, Drive)>,
    pub rack: Vec<Slot>,
}

#[derive(Default)]
pub(super) struct Rovers {
    pub(super) list: Vec<Rover>,
    next: u32,
    chargers: BTreeSet<PileKey>,
    /// The chargers with a rover near that is not full: they draw.
    busy: BTreeSet<PileKey>,
    /// The rovers each client was last told of, by its id.
    told: BTreeMap<u32, Vec<Seen>>,
}

pub(super) fn is_charger(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.name == rover::CHARGER)
}

impl Server {
    /// This tick's edits: the chargers put down and taken up.
    pub(super) fn note_rovers(&mut self, changed: &[(Block, u16)]) {
        for &(b, m) in changed {
            if is_charger(m) { self.rovers.chargers.insert(key(b)); } else { self.rovers.chargers.remove(&key(b)); }
        }
    }

    /// Whether the charger at `b` has a rover to fill.
    pub(super) fn charges_rover(&self, b: Block) -> bool {
        self.rovers.busy.contains(&key(b))
    }

    /// Whether `b` is the cell of a rover's rack.
    pub(super) fn is_rack(&self, b: Block) -> bool {
        self.rack_of(b).is_some()
    }

    fn rack_of(&self, b: Block) -> Option<&Rover> {
        rover::of_rack(b).and_then(|id| self.rovers.list.iter().find(|r| r.id == id))
    }

    /// Where the things in the chest cell `b` are: a rover's crate where the rover is.
    pub(super) fn chest_place(&self, b: Block) -> DVec3 {
        self.rack_of(b).map_or_else(|| self.world.block_centre(b), |r| r.at.pos)
    }

    /// Whether feet at `p` reach the rack kept under `b`.
    pub(super) fn reaches_rack(&self, b: Block, p: DVec3) -> bool {
        self.rack_of(b).is_some_and(|r| r.at.pos.distance(p) <= items::BENCH_REACH)
    }

    /// Client i puts the rover in hand on the block at `at`; whether there was one in hand.
    pub(super) fn put_rover(&mut self, i: usize, at: Block) -> bool {
        let c = &self.clients[i];
        let k = c.hand as usize;
        let Some((st, kind)) = c.slots.get(k).copied().flatten().and_then(|s| Some((s, rover::kind_of(s.item)?))) else { return false };
        let row = &rover::KINDS[kind as usize];
        // (one that floats is put down in the liquid looked at, any other on the block)
        let wet = row.floats && self.exists(at) && self.world.fluid_surface(self.world.block_centre(at)).is_some();
        let over = if wet { at } else { Block { pos: at.pos + glam::IVec3::Z, ..at } };
        if !self.exists(at) || !self.exists(over) || c.vitals.dead.is_some() || c.seat.is_some() || self.world.block_centre(at).distance(c.phys.pos) > items::BENCH_REACH + 1.0 {
            return true;
        }
        let mid = self.world.block_centre(over);
        // (looked at right before the feet, it stands ahead of them, not round them)
        let (up, fwd) = (phys::up(&self.world, mid), c.phys.fwd);
        let ahead = phys::tangent(fwd, up, fwd);
        let short = (rover::WIDE + 0.7 - (mid - c.phys.pos).dot(ahead)).clamp(0.0, rover::WIDE + 0.7);
        // (across, the driver's seat to who puts it down and before the place looked at: the next click gets in, not its crate)
        let nose = ahead.cross(up);
        let d = (row.put)(&self.world, mid + ahead * short - nose * 0.5, nose);
        let taken = |d: &Drive| self.rovers.list.iter().any(|r| r.at.pos.distance(d.pos) < 2.0 * rover::WIDE);
        let Some(d) = d.filter(|d| !BLOCKS.solid(self.world.block(over)) && !taken(d)) else {
            c.tell(Notice::new(Tone::Care, "rover", "No room for it here", row.no_room));
            return true;
        };
        let used = (st.payload as f64).clamp(0.0, row.range);
        if !c.creative {
            let c = &mut self.clients[i];
            c.slots[k] = st.n.checked_sub(1).filter(|n| *n > 0).map(|n| Stack { n, ..st });
            c.inv_dirty = true;
            self.rover_matter(st.item, -1);
        }
        self.rovers.next += 1;
        let id = self.rovers.next;
        self.rovers.list.push(Rover::new(id, kind, d, row.range - used));
        self.clients[i].swing = self.clients[i].swing.wrapping_add(1);
        true
    }

    /// `n` craft became an `item` (or, negative, were put down): booked, as the carts are.
    fn rover_matter(&mut self, item: u16, n: i64) {
        *self.item_made.entry(item).or_default() += n;
        *self.matter_out.entry("rovers").or_default() -= engine::recipes::mass(item) * n as f64;
    }

    /// What client i asks of a rover.
    pub(super) fn rover_order(&mut self, i: usize, o: Order) {
        let (me, feet) = (self.clients[i].player.id, self.clients[i].phys.pos);
        if self.clients[i].spectator || self.clients[i].vitals.dead.is_some() {
            return;
        }
        let near = |s: &Server, id: u32| s.rovers.list.iter().position(|r| r.id == id && r.at.pos.distance(feet) <= items::BENCH_REACH);
        match o {
            Order::Ride(id) => {
                let Some(k) = near(self, id).filter(|_| self.clients[i].seat.is_none()) else { return };
                let r = &mut self.rovers.list[k];
                let say = if r.aboard.is_some() {
                    "It is lashed down while the ship flies"
                } else if let Some(free) = r.seats.iter().position(|s| s.is_none()) {
                    r.seats[free] = Some(me);
                    (r.still, r.allow, r.heard) = (0, 0.0, self.tick);
                    self.clients[i].rides = true;
                    return self.seat_rover(k);
                } else {
                    "Both seats are taken"
                };
                self.clients[i].tell(Notice::told(Tone::Care, "rover", say));
            }
            Order::Open(id) => {
                let Some(k) = near(self, id) else { return };
                let (at, by) = (rover::rack(id), self.rovers.list[k].at.pos.to_array());
                let c = &mut self.clients[i];
                (c.chest, c.sent_chest) = (Some(at), None);
                c.link.send(ToClient::Opened { at, by, aboard: None });
            }
            Order::Take(id) => {
                let Some(k) = near(self, id) else { return };
                let say = if self.rovers.list[k].seats.iter().any(Option::is_some) {
                    "Someone sits in it"
                } else if self.chests.get(&key(rover::rack(id))).is_some_and(|v| v.iter().any(Option::is_some)) {
                    "Empty its rack first"
                } else {
                    return self.take_rover(i, k);
                };
                self.clients[i].tell(Notice::told(Tone::Care, "rover", say));
            }
            Order::Leave => {
                if let Some(k) = self.rovers.list.iter().position(|r| r.seats.contains(&Some(me))) {
                    // (out of a craft deeper than one's suit holds: asked for twice)
                    let c = &self.clients[i];
                    let depth = if self.rovers.list[k].aboard.is_none() { depths::at(&self.world, c.phys.pos) } else { None };
                    let holds = items::suit_worn(&c.slots).map_or(0.0, |s| depths::holds(s.1.holds));
                    if !c.creative && depth.is_some_and(|d| d > holds) && self.tick >= c.leaps {
                        let c = &mut self.clients[i];
                        c.leaps = self.tick + SURE;
                        c.tell(Notice::new(Tone::Bad, "rover", "The water out there crushes you", "Go up first, or press again to get out"));
                        return;
                    }
                    self.leave_rover(i, k);
                }
            }
            Order::Drive { id, at, lamp, up: rises } => {
                let Some(k) = self.rovers.list.iter().position(|r| r.id == id && r.seats[0] == Some(me) && r.aboard.is_none()) else { return };
                let tick = self.tick;
                let r = &mut self.rovers.list[k];
                let since = tick.saturating_sub(r.heard).min(20);
                (r.heard, r.lamp, r.rises) = (tick, lamp, rises);
                // (a fall is no driving; going up needs ground near under it)
                let up = phys::up(&self.world, r.at.pos);
                let went = at.pos - r.at.pos;
                let row = r.row();
                // (one that swims goes any way it likes; out of the water it falls, or drags itself over what it stands on)
                let swims = !row.rolls && self.world.fluid_surface(r.at.pos + up * 0.9).is_some();
                let side = went.reject_from(up).length();
                // (nor is a boat lifted and let down by waves)
                let boat = !row.rolls && row.hold.is_none();
                // (a geyser throws it, by where it is and not where it says: no driving either, until it is down again)
                let blown = self.world.jet_at(r.at.pos).is_some();
                if blown {
                    r.thrown = tick + THROWN;
                }
                let thrown = tick < r.thrown && went.length() < THROWN_M * (since + 2) as f64;
                let far = if thrown { 0.0 } else if boat { side } else if swims { went.length() } else if row.rolls { side.hypot(went.dot(up).max(0.0)) } else { side * (depths::FAST / depths::DRAGS) + went.dot(up).max(0.0) * 50.0 };
                let held = || thrown || boat && went.dot(up) < WAVE_M || swims || !row.rolls && went.dot(up) < 0.0 || went.dot(up) < 0.05 || [0.3, 1.3, 2.3].iter().any(|d| BLOCKS.solid(self.world.block(self.world.block_at(at.pos - up * *d))));
                if at.sound() && far <= r.allow && held() && self.world.frame_at(at.pos) == self.world.frame_at(r.at.pos) && (row.clear)(&self.world, r.at.pos, at.pos) {
                    r.allow -= far;
                    r.battery = (r.battery - if row.rolls || swims { far } else { side }).max(0.0);
                    r.at = at;
                    if at.on && !blown {
                        r.thrown = 0;
                    }
                } else if tick >= r.back + PUT_BACK {
                    r.at.vel = DVec3::ZERO;
                    (r.back, r.put) = (tick, r.put.wrapping_add(1));
                }
            }
        }
    }

    /// Rover k into client i's slots, or before its feet: its battery stays as it is.
    fn take_rover(&mut self, i: usize, k: usize) {
        let r = self.rovers.list.remove(k);
        self.chests.remove(&key(rover::rack(r.id)));
        let item = ITEMS.named(r.row().item).expect("a craft is an item");
        self.rover_matter(item, 1);
        let st = Stack { payload: (r.row().range - r.battery).round() as u64, ..Stack::new(item, 1) };
        let c = &mut self.clients[i];
        let over = items::give(&mut c.slots, st);
        (c.inv_dirty, c.swing) = (true, c.swing.wrapping_add(1));
        if over > 0 {
            let at = self.world.block_at(r.at.pos + r.at.up * 0.5);
            self.lay(at, vec![Stack { n: over, ..st }], (0, 0));
        }
    }

    /// Client i out of rover k, beside it.
    fn leave_rover(&mut self, i: usize, k: usize) {
        let me = self.clients[i].player.id;
        let r = &mut self.rovers.list[k];
        r.seats.iter_mut().filter(|s| **s == Some(me)).for_each(|s| *s = None);
        r.still = 0;
        let mid = r.at.pos + r.at.up * 0.55;
        self.stand_by(i, mid);
    }

    /// Those in rover k's seats where the seats are now. (Nowhere to stand up to: jump brakes, `phys::sit`.)
    pub(super) fn seat_rover(&mut self, k: usize) {
        let r = &self.rovers.list[k];
        for (who, at) in r.seats.iter().zip(r.row().seats) {
            let seat = r.at.point(at);
            if let Some(c) = who.and_then(|id| self.clients.iter_mut().find(|c| c.player.id == id)) {
                c.seat = Some((seat, DVec3::INFINITY));
                (c.phys.pos, c.phys.vel) = (seat, DVec3::ZERO);
                c.player.pos = seat.to_array();
            }
        }
    }

    /// The players who sit in rovers (`carts` leaves their seats alone).
    pub(super) fn rover_riders(&self) -> impl Iterator<Item = u32> + '_ {
        self.rovers.list.iter().flat_map(|r| r.seats).flatten()
    }

    /// Every rover a tick on, after the ships.
    pub(super) fn rovers(&mut self) {
        if self.rovers.list.is_empty() && self.rovers.told.is_empty() {
            self.rovers.busy.clear();
            return;
        }
        let dt = 1.0 / TICK_HZ;
        for k in 0..self.rovers.list.len() {
            for s in 0..2 {
                let there = |id: u32| self.clients.iter().any(|c| c.player.id == id && c.rides && c.seat.is_some() && !c.spectator && c.vitals.dead.is_none());
                if self.rovers.list[k].seats[s].is_some_and(|id| !there(id)) {
                    let gone = self.rovers.list[k].seats[s].take();
                    // (dead or taken elsewhere: no seat goes with them)
                    self.clients.iter_mut().filter(|c| Some(c.player.id) == gone).for_each(|c| (c.seat, c.rides) = (None, false));
                }
            }
            self.board_rover(k);
            let r = &mut self.rovers.list[k];
            if let Some((id, l)) = r.aboard {
                match self.world.rigid.get(id) {
                    Some(b) => r.at = l.out_of(b),
                    // (its ship broken up in flight: it falls from there)
                    None => (r.aboard, r.still) = (None, 0),
                }
                continue;
            }
            if !self.world.loaded(self.world.block_at(r.at.pos).body as usize) {
                continue;
            }
            // (one that ran out slows down as its driver's client lets it roll, and a little slower)
            let row = r.row();
            r.empty = r.battery <= 0.0 || r.empty && r.battery < rover::WAKES * row.range;
            r.pace = if r.empty { (r.pace - rover::ROLL * dt).max(rover::CRAWL) } else { row.fast };
            r.allow = (r.allow + r.pace * 1.4 * dt).min(r.pace.max(rover::CRAWL * 2.0) * rover::SLACK_S);
            let driven = r.seats[0].is_some() && self.tick < r.heard + SILENT;
            // (one afloat is never still: it rides the waves where somebody may see it)
            let seen = !row.floats || self.clients.iter().any(|c| c.phys.pos.distance(r.at.pos) < AFLOAT_M);
            if !driven && seen && (r.still < REST || self.tick.wrapping_add(r.id as u64).is_multiple_of(LOOK)) {
                let was = r.at.pos;
                let n = if row.floats { 1 } else { 3 };
                for _ in 0..n {
                    (row.step)(&self.world, &mut r.at, Stick { brake: true, empty: r.empty, ..Default::default() }, dt / n as f64);
                }
                r.still = if r.at.pos.distance(was) < 1e-4 { (r.still + 1).min(REST) } else { 0 };
            }
            self.seat_rover(k);
        }
        self.press_rovers(dt);
        self.fill_rovers();
        self.tell_rovers();
    }

    /// Whether client `c` sits in a craft with air of its own.
    pub(super) fn dives(&self, c: &Client) -> bool {
        c.rides && self.rovers.list.iter().any(|r| r.row().hold.is_some() && r.seats.contains(&Some(c.player.id)))
    }

    /// The water on the hulls of the craft that dive: one too deep creaks, gives way, and is crushed with who is in it.
    fn press_rovers(&mut self, dt: f64) {
        let mut crushed = Vec::new();
        for (k, r) in self.rovers.list.iter_mut().enumerate() {
            let Some(hold) = r.row().hold.filter(|_| r.aboard.is_none()) else { continue };
            // (one nobody moves asks the water once a second)
            if r.still >= REST && r.strain <= 0.0 && !self.tick.wrapping_add(r.id as u64).is_multiple_of(LOOK) {
                continue;
            }
            let depth = depths::at(&self.world, r.at.pos + r.at.up * 1.1).unwrap_or(0.0);
            r.strain = (r.strain + depths::strain(depth, hold) * dt).max(0.0);
            let creaks = depth > hold * depths::CREAKS;
            if creaks && !r.creaks {
                let card = Notice::new(Tone::Bad, "rover", "The hull creaks", format!("It holds {hold:.0} m of this water. Go no deeper"));
                self.clients.iter().filter(|c| r.seats.contains(&Some(c.player.id))).for_each(|c| _ = c.tell(card.clone()));
            }
            // (told again only after it was well up)
            r.creaks = creaks || r.creaks && depth > hold * (depths::CREAKS - 0.1);
            if r.strain >= 1.0 {
                crushed.push(k);
            }
        }
        for k in crushed.into_iter().rev() {
            self.crush_rover(k);
        }
    }

    /// Craft k is crushed by the water: who sits in it dies, and what its crate held sinks to the floor.
    fn crush_rover(&mut self, k: usize) {
        let r = self.rovers.list.remove(k);
        let at = self.world.block_at(r.at.pos + r.at.up * 1.1);
        self.events.push(Event::Burst { at });
        for id in r.seats.into_iter().flatten() {
            let Some(c) = self.clients.iter_mut().find(|c| c.player.id == id) else { continue };
            (c.seat, c.rides) = (None, false);
            let name = c.player.name.clone();
            if !c.creative && c.vitals.hurt(vitals::MAX, || format!("{name} was crushed in the deep")) {
                let line = c.vitals.dead.clone();
                self.died(&line.unwrap_or_default());
            }
        }
        if let Some(left) = self.chests.remove(&key(rover::rack(r.id))) {
            self.lay(at, left.into_iter().flatten().collect(), (0, 0));
        }
    }

    /// Rover k lashed down in the ship on whose floor it stands, if that flies: who sits in it stands up beside it.
    fn board_rover(&mut self, k: usize) {
        let r = &self.rovers.list[k];
        if r.aboard.is_some() || self.ships.is_empty() {
            return;
        }
        let ship = self.ships.iter().filter_map(|s| self.world.rigid.get(s.body)).find(|b| {
            let l = b.to_local(r.at.pos);
            // (its middle, or one of its ends, on a floor of the ship's: one parked under the hull stays)
            let floor = |z: f64| {
                let p = b.to_local(r.at.point([0.0, 0.0, z])).floor().as_ivec3();
                (0..2).map(|d| p - glam::IVec3::Z * d).any(|c| c.cmpge(glam::IVec3::ZERO).all() && c.cmplt(b.dims).all() && b.solid(c))
            };
            l.cmpge(DVec3::splat(-0.5)).all() && l.cmple(b.dims.as_dvec3() + 0.5).all() && [0.0, 1.0, -1.0].into_iter().any(floor)
        });
        let Some((id, l)) = ship.map(|b| (b.id, r.at.inside(b))) else { return };
        for who in r.seats.into_iter().flatten() {
            if let Some(i) = self.clients.iter().position(|c| c.player.id == who) {
                self.leave_rover(i, k);
            }
        }
        self.rovers.list[k].aboard = Some((id, l));
    }

    /// The ship `body` has settled into blocks: `to` gives a place in its cells as the world's now, and how it was turned.
    pub(super) fn unload_rovers(&mut self, body: u32, to: impl Fn(DVec3) -> DVec3, turn: glam::DQuat) {
        for r in self.rovers.list.iter_mut().filter(|r| r.aboard.is_some_and(|a| a.0 == body)) {
            let l = r.aboard.take().expect("aboard").1;
            let at = l.moved(to(l.pos), turn);
            // (a hair over the floor it stood on: the grid's layers are not a metre exactly)
            r.at = Drive { pos: at.pos + at.up * 0.05, ..at };
            r.still = 0;
        }
    }

    /// The batteries filled: by a charger with power near, else by the sun on the roof.
    fn fill_rovers(&mut self) {
        let dt = 1.0 / TICK_HZ;
        if self.tick.is_multiple_of(LOOK) {
            self.rovers.busy.clear();
            for r in &mut self.rovers.list {
                (r.plugged, r.sun) = (false, 0.0);
                if r.battery >= r.row().range || r.aboard.is_some() || !self.world.loaded(self.world.block_at(r.at.pos).body as usize) {
                    continue;
                }
                let body = self.world.block_at(r.at.pos).body;
                for c in self.rovers.chargers.iter().filter(|c| c.0 == body && self.world.block_centre(unkey(**c)).distance(r.at.pos) <= rover::PLUG) {
                    self.rovers.busy.insert(*c);
                    r.plugged |= self.elec.share(*c) >= WORKS;
                }
                r.sun = rover::sunned(&self.world, &r.at, r.row());
            }
        }
        for r in &mut self.rovers.list {
            let range = r.row().range;
            let by = if r.plugged { range / rover::CHARGE_S } else { r.sun };
            r.battery = (r.battery + by * dt).min(range);
        }
    }

    /// Each client told of the rovers near it that changed. A driver is not told where its own is, only that it was put back.
    fn tell_rovers(&mut self) {
        let mut told = std::mem::take(&mut self.rovers.told);
        told.retain(|id, _| self.clients.iter().any(|c| c.player.id == *id));
        for c in &self.clients {
            let me = Some(c.player.id);
            let was = told.entry(c.player.id).or_default();
            let mut now: Vec<Seen> = Vec::new();
            for r in &self.rovers.list {
                if !(r.seats.contains(&me) || c.near(r.at.pos, engine::net::SEE)) {
                    continue;
                }
                let s = r.seen();
                now.push(match was.iter().find(|w| w.id == s.id && w.put == s.put && r.seats[0] == me && w.seats[0] == me) {
                    Some(w) => Seen { at: w.at, ..s },
                    None => s,
                });
            }
            let seen: Vec<Seen> = now.iter().filter(|s| !was.contains(s)).copied().collect();
            let gone: Vec<u32> = was.iter().map(|w| w.id).filter(|id| now.iter().all(|n| n.id != *id)).collect();
            if !seen.is_empty() || !gone.is_empty() {
                c.link.send(ToClient::Rovers { seen, gone });
            }
            *was = now;
        }
        told.retain(|_, v| !v.is_empty());
        self.rovers.told = told;
    }

    /// The rovers as saved and hashed.
    pub(super) fn rovers_file(&self) -> Vec<RoverFile> {
        self.rovers.list.iter().map(|r| RoverFile { id: r.id, at: r.at, battery: r.battery, lamp: r.lamp, aboard: r.aboard, rack: self.chests.get(&key(rover::rack(r.id))).cloned().unwrap_or_default() }).collect()
    }

    /// The kinds of those that are no rovers, by id (`load_rovers`).
    pub(super) fn crafts_file(&self) -> Vec<(u32, String)> {
        self.rovers.list.iter().filter(|r| r.kind > 0).map(|r| (r.id, r.row().item.to_string())).collect()
    }

    /// The rovers of a save, nobody in them. One with a place or a battery that is none is left out, its rack laid nowhere: a damaged save's.
    /// `crafts` names those that are of another kind; one of a kind this build has not is a rover.
    pub(super) fn load_rovers(&mut self, f: &[RoverFile], crafts: &[(u32, String)]) {
        for r in f {
            let kind = crafts.iter().find(|c| c.0 == r.id).and_then(|c| rover::KINDS.iter().position(|k| k.item == c.1)).unwrap_or(0) as u8;
            let range = rover::KINDS[kind as usize].range;
            if !r.at.sound() || !(0.0..).contains(&r.battery) || r.id == 0 || r.id > i32::MAX as u32 || self.rovers.list.iter().any(|o| o.id == r.id) {
                continue;
            }
            let aboard = r.aboard.filter(|a| a.1.sound() && self.world.rigid.get(a.0).is_some());
            self.rovers.list.push(Rover { lamp: r.lamp, aboard, ..Rover::new(r.id, kind, r.at, r.battery.min(range)) });
            if r.rack.iter().any(Option::is_some) {
                let mut slots = r.rack.clone();
                slots.resize(items::CHEST_SLOTS, None);
                self.chests.insert(key(rover::rack(r.id)), slots);
            }
        }
        self.rovers.next = self.rovers.list.iter().map(|r| r.id).max().unwrap_or(0);
    }
}
