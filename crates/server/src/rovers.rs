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
/// Ticks an animal run into is left alone by the next craft.
const RUN_DOWN: u64 = 12;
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
/// How near a player must be for a craft nobody sits in to go with the air of a gas planet, m.
const GAS_NEAR_M: f64 = 1000.0;
/// Ticks until who dives on is told again that the crate is full.
const FULL_AGAIN: u64 = 60 * TICK_HZ as u64;
/// How far from the craft it hangs a ship is searched for a place to stand, cells.
const INSIDE_M: f64 = 24.0;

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
    /// How far its hull has given way under the water, 1 and it is crushed (`depths::Press::strain`); whether its two were told it creaks.
    pub(super) strain: f64,
    creaks: bool,
    /// Seconds it has leant on the ice over it (`europa::melt_up`).
    pub(super) leans: u8,
    /// Its driver steers it up.
    pub(super) rises: bool,
    /// What its driver last asked in a gas planet, where this server moves it.
    stick: Stick,
    /// The share of the next thing it catches there (`craft_catches`), whether its two were told of the first, and the tick from which a full crate is told again.
    caught: f64,
    catches: bool,
    full: u64,
    /// The tick its riders last asked out; the names of the two in it, and of who left the server from it (not saved: a craft nobody moved is found
    /// where its rider was).
    asked: u64,
    names: [String; 2],
    left: Vec<String>,
    /// Until which tick a geyser has it in the air.
    thrown: u64,
    /// How fast it rises, m/s, by its driver's last word that was taken: off the ground no faster than that.
    rise: f64,
}

impl Rover {
    pub(super) fn new(id: u32, kind: u8, at: Drive, battery: f64) -> Rover {
        Rover { id, kind, at, battery, lamp: false, seats: [None; 2], aboard: None, sun: 0.0, plugged: false, allow: 0.0, pace: rover::KINDS[kind as usize].fast, empty: battery <= 0.0, heard: 0, back: 0, put: 0, still: 0, strain: 0.0, creaks: false, leans: 0, rises: false, stick: Stick::default(), caught: 0.0, catches: false, full: 0, asked: 0, names: Default::default(), left: Vec::new(), thrown: 0, rise: 0.0 }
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
        self.rack_of(b).is_some_and(|r| r.at.pos.distance(p) <= if r.aboard.is_some() && r.row().hold.is_some() { depths::REACH } else { items::BENCH_REACH })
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
        let near = |s: &Server, id: u32| s.rovers.list.iter().position(|r| r.id == id && r.at.pos.distance(feet) <= if r.aboard.is_some() && r.row().hold.is_some() { depths::REACH } else { items::BENCH_REACH });
        match o {
            Order::Ride(id) => {
                let Some(k) = near(self, id).filter(|_| self.clients[i].seat.is_none()) else { return };
                // (one that hangs outside a ship in a gas planet lets go of it)
                let hung = self.hangs(k);
                let r = &mut self.rovers.list[k];
                if hung {
                    (r.aboard, r.at.vel) = (None, depths::carried(&self.world, r.at.pos));
                }
                let say = if r.aboard.is_some() {
                    "It is lashed down while the ship flies"
                } else if let Some(free) = r.seats.iter().position(|s| s.is_none()) {
                    r.seats[free] = Some(me);
                    r.names[free] = self.clients[i].player.name.clone();
                    r.left.retain(|n| *n != r.names[free]);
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
                    // (a look over a ship's cells is not for every message of a client that sends many)
                    if self.rovers.list[k].row().hold.is_some() && depths::in_gas(&self.world, self.rovers.list[k].at.pos) {
                        let r = &mut self.rovers.list[k];
                        if self.tick < r.asked + PUT_BACK {
                            return;
                        }
                        r.asked = self.tick;
                    }
                    if self.hang_rover(i, k) {
                        return;
                    }
                    // (out of a craft deeper than one's suit holds: asked for twice)
                    let c = &self.clients[i];
                    let depth = if self.rovers.list[k].aboard.is_none() { depths::at(&self.world, c.phys.pos) } else { None };
                    let holds = items::suit_worn(&c.slots).map_or(0.0, |s| s.1.holds);
                    let gas = self.world.deep_at(c.phys.pos).is_some();
                    let crushes = depth.is_some_and(|d| d > depths::holds(holds));
                    if !c.creative && (gas || crushes) && self.tick >= c.leaps {
                        let c = &mut self.clients[i];
                        c.leaps = self.tick + SURE;
                        let (say, more) = if gas { ("There is only the deep under you", "Swim to within 9 m of your ship to get out there, or press again to fall") } else { ("The water out there crushes you", "Go up first, or press again to get out") };
                        c.tell(Notice::new(Tone::Bad, "rover", say, more));
                        return;
                    }
                    self.leave_rover(i, k);
                }
            }
            Order::Steer { id, go, left, rise, lamp } => {
                let Some(r) = self.rovers.list.iter_mut().find(|r| r.id == id && r.seats[0] == Some(me) && r.aboard.is_none()) else { return };
                let part = |k: i8| (k as f64 / 100.0).clamp(-1.0, 1.0);
                r.stick = Stick { go: part(go), left: part(left), rise: part(rise), ..Default::default() };
                (r.heard, r.lamp) = (self.tick, lamp);
            }
            Order::Launch { fwd } => self.launch_rover(i, fwd),
            Order::Drive { id, at, lamp, up: rises } => {
                let Some(k) = self.rovers.list.iter().position(|r| r.id == id && r.seats[0] == Some(me) && r.aboard.is_none()).filter(|k| !depths::in_gas(&self.world, self.rovers.list[*k].at.pos)) else { return };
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
                let held = || thrown || boat && went.dot(up) < WAVE_M || swims || !row.rolls && (went.dot(up) < 0.05 || [0.3, 1.3, 2.3].iter().any(|d| BLOCKS.solid(self.world.block(self.world.block_at(at.pos - up * *d)))));
                // (a hop goes on over a gap, and on a small moon a fast one far: up as fast as it left the ground, and less by its weight)
                let said = at.vel.dot(up).max(0.0);
                let hop = if !row.rolls || !at.sound() {
                    None
                } else if rover::over_ground(&self.world, &at) {
                    Some(said.min(rover::leaves_at(phys::pull(&self.world, at.pos).1, at.vel.reject_from(up).length().min(row.fast * 1.2))))
                } else {
                    let rise = rover::may_rise(&self.world, r.at.pos, r.rise, 1.0 / TICK_HZ);
                    (went.dot(up) < 0.01 + 2.0 * r.rise / TICK_HZ).then_some(said.min(rise))
                };
                if at.sound() && far <= r.allow && (held() || hop.is_some()) && self.world.frame_at(at.pos) == self.world.frame_at(r.at.pos) && (row.clear)(&self.world, r.at.pos, at.pos) {
                    r.allow -= far;
                    r.battery = (r.battery - if row.rolls || swims { far } else { side }).max(0.0);
                    (r.at, r.rise) = (at, hop.unwrap_or(0.0));
                    if at.on && !blown {
                        r.thrown = 0;
                    }
                } else if tick >= r.back + PUT_BACK {
                    (r.at.vel, r.rise) = (DVec3::ZERO, 0.0);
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
        // (out of its seat whether there is room or not: no ship's seat to stay in, `stand_by`)
        (self.clients[i].seat, self.clients[i].rides) = (None, false);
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
                    if !self.clients.iter().any(|c| Some(c.player.id) == gone) {
                        let r = &mut self.rovers.list[k];
                        r.left.push(std::mem::take(&mut r.names[s]));
                    }
                    // (dead or taken elsewhere: no seat goes with them)
                    self.clients.iter_mut().filter(|c| Some(c.player.id) == gone).for_each(|c| (c.seat, c.rides) = (None, false));
                }
            }
            let gas = self.rovers.list[k].row().hold.is_some() && depths::in_gas(&self.world, self.rovers.list[k].at.pos);
            if !gas {
                self.board_rover(k);
            }
            let r = &mut self.rovers.list[k];
            if let Some((id, l)) = r.aboard {
                match self.world.rigid.get(id) {
                    Some(b) => r.at = l.out_of(b),
                    // (its ship broken up in flight: it falls from there)
                    None => (r.aboard, r.still) = (None, 0),
                }
                continue;
            }
            if gas {
                self.fly_rover(k, dt);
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
                let own = r.at;
                let n = if row.floats { 1 } else { 3 };
                for _ in 0..n {
                    (row.step)(&self.world, &mut r.at, Stick { brake: true, empty: r.empty, ..Default::default() }, dt / n as f64);
                }
                engine::bump::halt(&self.world, r.id, r.kind, &own, &mut r.at, dt);
                r.still = if r.at.pos.distance(was) < 1e-4 { (r.still + 1).min(REST) } else { 0 };
            }
            self.seat_rover(k);
        }
        self.run_down();
        self.press_rovers(dt);
        self.fill_rovers();
        self.tell_rovers();
    }

    /// Whom one bumps into this tick (`engine::bump`): the players on their feet or in a chair, the craft, and the animals near either.
    pub(super) fn note_bumps(&mut self) {
        use engine::bump::Bump;
        let riding: HashSet<u32> = self.rover_riders().collect();
        let mut v: Vec<Bump> = self.clients.iter().filter(|c| !c.spectator && c.falls_told && c.avatar.is_none() && c.vitals.dead.is_none() && !riding.contains(&c.player.id)).map(|c| Bump::player(&self.world, c.player.id, c.phys.pos)).collect();
        v.extend(self.rovers.list.iter().filter(|r| r.aboard.is_none()).map(|r| Bump::craft(r.id, r.kind, &r.at)));
        let near: Vec<DVec3> = v.iter().map(|b| b.pos).collect();
        self.herds.bumps(&self.world, &near, &mut v);
        self.world.bumps = v;
    }

    /// Who is in the way of a craft at speed is thrown aside; an animal is hurt too.
    fn run_down(&mut self) {
        use engine::bump::{points, thrown, Bump, Who};
        let hits: Vec<(Who, DVec3, f64, u8)> = self.rovers.list.iter().filter(|r| r.aboard.is_none() && r.seats != [None; 2]).flat_map(|r| {
            let (b, vel) = (Bump::craft(r.id, r.kind, &r.at), r.at.vel);
            thrown(&self.world, &b, vel).map(|(w, from, by)| (w, from, by, points(vel.length()))).collect::<Vec<_>>()
        }).collect();
        for (who, from, by, n) in hits {
            match who {
                Who::Player(id) => {
                    // (one still flying from the last blow is not hit again)
                    let c = self.clients.iter_mut().find(|c| c.player.id == id && c.seat.is_none() && c.phys.push.length() < 1.0);
                    if let Some(c) = c {
                        phys::knock(&self.world, &mut c.phys, from, by);
                    }
                }
                Who::Animal(id) => {
                    let clock = self.herds.clock;
                    if self.herds.wounds.get(&id).is_some_and(|w| clock < w.hit + RUN_DOWN) {
                        continue;
                    }
                    if let engine::herds::Struck::Killed { kind, at, fwd } = self.herds.strike(&self.world, id, n, from, clock) {
                        self.killed(id, kind, at, fwd);
                    }
                }
                Who::Craft(_) => {}
            }
        }
    }

    /// Craft k a tick on in a gas planet, carried by its air and moved as its driver last asked, and what it catches there into its crate. (Far from
    /// everybody it stays where it was left.)
    fn fly_rover(&mut self, k: usize, dt: f64) {
        let r = &mut self.rovers.list[k];
        let row = r.row();
        let driven = r.seats[0].is_some() && self.tick < r.heard + SILENT;
        if !driven {
            r.stick = Stick::default();
        }
        if r.seats == [None; 2] && !self.clients.iter().any(|c| c.phys.pos.distance(r.at.pos) < GAS_NEAR_M) {
            return;
        }
        r.empty = r.battery <= 0.0 || r.empty && r.battery < rover::WAKES * row.range;
        let was = r.at;
        let far = depths::fly(&self.world, &mut r.at, Stick { empty: r.empty, ..r.stick }, dt).0;
        engine::bump::halt(&self.world, r.id, r.kind, &was, &mut r.at, dt);
        r.battery = (r.battery - far * depths::GAS_PAYS).max(0.0);
        r.still = 0;
        self.seat_rover(k);
        self.craft_catches(k, dt);
    }

    /// What craft k catches in the layer it swims in, or breaks off the bed it stands on (`deep::Gift`): one with somebody in it.
    fn craft_catches(&mut self, k: usize, dt: f64) {
        let r = &self.rovers.list[k];
        let gift = self.world.deep_at(r.at.pos).filter(|_| r.seats != [None; 2]).and_then(|a| self.world.rows[a.body].deep.as_ref()?.gives(-a.over, r.at.on));
        let Some((item, seconds)) = gift.and_then(|g| Some((ITEMS.named(&g.item)?, g.seconds))) else {
            self.rovers.list[k].caught = 0.0;
            return;
        };
        let r = &mut self.rovers.list[k];
        r.caught += dt / seconds;
        if r.caught < 1.0 {
            return;
        }
        r.caught -= 1.0;
        let (id, seats, first) = (r.id, r.seats, !r.catches);
        r.catches = true;
        let at = rover::rack(id);
        let slots = self.chests.entry(key(at)).or_insert_with(|| vec![None; items::CHEST_SLOTS]);
        let full = items::give(slots, Stack::new(item, 1)) > 0;
        if !full {
            self.rover_matter(item, 1);
        }
        let name = ITEMS.name(item);
        let card = if full {
            Notice::new(Tone::Care, "crate", "The crate is full", "Bring it to your ship and empty it")
        } else if first {
            Notice::new(Tone::Good, "crate", format!("{}{} in the crate", name[..1].to_uppercase(), &name[1..]), "One more every few seconds, as long as you stay here")
        } else {
            return;
        };
        if first || full && self.tick >= self.rovers.list[k].full {
            self.rovers.list[k].full = self.tick + FULL_AGAIN;
            self.clients.iter().filter(|c| seats.contains(&Some(c.player.id))).for_each(|c| _ = c.tell(card.clone()));
        }
    }

    /// Whether craft k hangs on a ship in a gas planet's air, outside it.
    fn hangs(&self, k: usize) -> bool {
        let r = &self.rovers.list[k];
        let Some(b) = r.aboard.and_then(|a| self.world.rigid.get(a.0)) else { return false };
        // (one carried in a hold has a wall most ways it looks, one outside the hull on a side or two)
        let mid = b.to_local(r.at.pos + r.at.up * 1.1).floor().as_ivec3();
        let most = b.dims.max_element();
        let walls = engine::pipes::FACES.iter().filter(|d| (1..most).any(|k| b.solid(mid + **d * k))).count();
        r.row().hold.is_some() && walls < 5 && self.world.deep_at(r.at.pos).is_some_and(|a| a.over < depths::GAS_TOP)
    }

    /// The craft in client i's hand let go into the gas ahead of it, looking along `fwd`: hung on the ship it is by, or adrift.
    fn launch_rover(&mut self, i: usize, fwd: DVec3) {
        let c = &self.clients[i];
        let k = c.hand as usize;
        let Some((st, kind)) = c.slots.get(k).copied().flatten().and_then(|s| Some((s, rover::kind_of(s.item)?))) else { return };
        let row = &rover::KINDS[kind as usize];
        let Some(air) = self.world.deep_at(c.phys.pos).filter(|_| row.hold.is_some() && fwd.is_finite() && fwd.length_squared() > 0.5 && c.seat.is_none()) else { return };
        let up = phys::up(&self.world, c.phys.pos);
        let taken = |d: &Drive| self.rovers.list.iter().any(|r| r.at.pos.distance(d.pos) < 2.0 * depths::WIDE);
        let Some(d) = depths::launch(&self.world, c.phys.pos + up * phys::EYE, fwd.normalize()).filter(|d| !taken(d)) else {
            let (say, more) = if air.over >= depths::GAS_TOP { ("The gas is too thin up here", "Go down to the clouds first") } else { ("No room for it here", "Stand in an open door and look out") };
            c.tell(Notice::new(Tone::Care, "rover", say, more));
            return;
        };
        let used = (st.payload as f64).clamp(0.0, row.range);
        if !c.creative {
            let c = &mut self.clients[i];
            c.slots[k] = st.n.checked_sub(1).filter(|n| *n > 0).map(|n| Stack { n, ..st });
            c.inv_dirty = true;
            self.rover_matter(st.item, -1);
        }
        self.rovers.next += 1;
        let mut r = Rover::new(self.rovers.next, kind, d, row.range - used);
        r.aboard = depths::by_ship(&self.world, d.pos).and_then(|s| Some((s, Drive { vel: DVec3::ZERO, ..d }.inside(self.world.rigid.get(s)?))));
        let (id, hangs) = (r.id, r.aboard.is_some());
        self.rovers.list.push(r);
        self.clients[i].swing = self.clients[i].swing.wrapping_add(1);
        // (with no ship to hang on the wind has it away before anybody could climb in)
        if !hangs {
            self.rover_order(i, Order::Ride(id));
        }
    }

    /// Client i out of craft k into the ship it swims by in a gas planet's air: the craft hangs there, both its riders stand aboard. False: no ship near.
    fn hang_rover(&mut self, i: usize, k: usize) -> bool {
        let r = &self.rovers.list[k];
        if r.row().hold.is_none() || !depths::in_gas(&self.world, r.at.pos) {
            return false;
        }
        let Some(b) = depths::by_ship(&self.world, r.at.pos).and_then(|s| self.world.rigid.get(s)) else { return false };
        let l = b.to_local(r.at.pos);
        // (a place to stand near it: in the ship's air, else under a roof, else on it)
        let (lo, hi) = ((l - INSIDE_M).floor().as_ivec3().max(glam::IVec3::ZERO), (l + INSIDE_M).ceil().as_ivec3().min(b.dims));
        let mut best: Option<((u8, f64), DVec3)> = None;
        for z in lo.z.max(1)..hi.z {
            for y in lo.y..hi.y {
                for x in lo.x..hi.x {
                    let c = glam::IVec3::new(x, y, z);
                    if !b.solid(c - glam::IVec3::Z) || b.solid(c) || b.solid(c + glam::IVec3::Z) {
                        continue;
                    }
                    let foot = b.to_world(c.as_dvec3() + DVec3::new(0.5, 0.5, 0.02));
                    let far = (c.as_dvec3() + 0.5).distance(l);
                    if best.as_ref().is_some_and(|b| b.0.0 == 0 && far >= b.0.1) {
                        continue;
                    }
                    let kind = if self.ship_air(foot + r.at.up) { 0 } else if (z + 2..b.dims.z).any(|z| b.solid(glam::IVec3::new(x, y, z))) { 1 } else { 2 };
                    if best.as_ref().is_none_or(|b| (kind, far) < b.0) && !phys::blocked(&self.world, foot) {
                        best = Some(((kind, far), foot));
                    }
                }
            }
        }
        let Some((_, foot)) = best else {
            self.clients[i].tell(Notice::new(Tone::Care, "rover", "No place to stand there", "Swim along the ship, nearer to its cabin"));
            return true;
        };
        let to = (b.id, Drive { vel: DVec3::ZERO, ..r.at }.inside(b));
        let r = &mut self.rovers.list[k];
        (r.aboard, r.still) = (Some(to), 0);
        let riders = std::mem::take(&mut r.seats);
        let me = self.clients[i].player.id;
        for c in self.clients.iter_mut().filter(|c| c.player.id == me || riders.contains(&Some(c.player.id))) {
            (c.seat, c.rides) = (None, false);
            (c.phys.pos, c.phys.vel) = (foot, DVec3::ZERO);
            c.player.pos = foot.to_array();
            c.tell(Notice::new(Tone::Good, "rover", "It hangs on the ship", "It charges there. From a door: get in, or empty its crate"));
        }
        true
    }

    /// Player `id` out of its craft's seat, listed as one who left the server from it.
    pub(super) fn free_rover(&mut self, id: Option<u32>) {
        for r in &mut self.rovers.list {
            if let Some(k) = r.seats.iter().position(|s| s.is_some() && *s == id) {
                r.seats[k] = None;
                r.left.push(std::mem::take(&mut r.names[k]));
            }
        }
    }

    /// Client i, back on the server in the sea or the gas it dived in, sits in its craft again: the one it left by, wherever a friend took it, or the one
    /// where it was.
    pub(super) fn ride_again(&mut self, i: usize) {
        let c = &self.clients[i];
        let (p, me, name) = (c.phys.pos, c.player.id, &c.player.name);
        let dived = self.world.deep_at(p).is_some() || depths::at(&self.world, p).is_some();
        if !dived || c.seat.is_some() || c.spectator || c.vitals.dead.is_some() || self.ships.iter().any(|s| s.riders.contains_key(name)) {
            return;
        }
        let free = |r: &&Rover| r.row().hold.is_some() && r.aboard.is_none() && r.seats.contains(&None);
        let all = || self.rovers.list.iter().filter(free);
        let found = all().find(|r| r.left.contains(name)).or_else(|| all().find(|r| r.at.pos.distance(p) < 3.0)).map(|r| r.id);
        let Some(k) = found.and_then(|id| self.rovers.list.iter().position(|r| r.id == id)) else { return };
        let name = name.clone();
        let r = &mut self.rovers.list[k];
        let s = r.seats.iter().position(|s| s.is_none()).expect("a free seat");
        r.seats[s] = Some(me);
        r.left.retain(|n| *n != name);
        r.names[s] = name;
        (r.still, r.allow, r.heard) = (0, 0.0, self.tick);
        self.clients[i].rides = true;
        self.seat_rover(k);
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
            let press = depths::press(&self.world, r.at.pos + r.at.up * 1.1, hold);
            r.strain = (r.strain + press.map_or(-1.0 / 40.0, |p| p.strain()) * dt).max(0.0);
            let creaks = press.is_some_and(|p| p.depth > p.creaks);
            if creaks && !r.creaks {
                let p = press.unwrap();
                let more = if p.gas.is_some() { format!("It holds down to {:.0} m under the clouds. Go no deeper", p.hold) } else { format!("It holds {hold:.0} m of this water. Go no deeper") };
                let card = Notice::new(Tone::Bad, "rover", "The hull creaks", more);
                self.clients.iter().filter(|c| r.seats.contains(&Some(c.player.id))).for_each(|c| _ = c.tell(card.clone()));
            }
            // (told again only after it was well up)
            r.creaks = creaks || r.creaks && press.is_some_and(|p| p.depth > p.creaks - 0.1 * p.gives);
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
        let gas = depths::in_gas(&self.world, r.at.pos);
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
        let left = self.chests.remove(&key(rover::rack(r.id)));
        if gas {
            // (all of it is gone: the deep keeps what it crushes)
            left.into_iter().flatten().flatten().for_each(|st| self.rover_matter(st.item, -(st.n as i64)));
        } else if let Some(left) = left {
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
            // (one that hung outside the hull where there is ground now: up to where it fits, on the ship if need be)
            if r.row().hold.is_some() {
                let up = phys::up(&self.world, r.at.pos);
                let fits = (0..160).map(|h| r.at.pos + up * (h as f64 * 0.25)).find(|p| depths::fits(&self.world, *p));
                r.at.pos = fits.unwrap_or(r.at.pos);
            }
        }
    }

    /// The batteries filled: by a charger with power near, else by the sun on the roof.
    fn fill_rovers(&mut self) {
        let dt = 1.0 / TICK_HZ;
        if self.tick.is_multiple_of(LOOK) {
            self.rovers.busy.clear();
            for r in &mut self.rovers.list {
                (r.plugged, r.sun) = (false, 0.0);
                // (one hung on a ship in a gas planet's air is filled by it, deep under the clouds none by the sun)
                if r.battery < r.row().range && r.row().hold.is_some() && depths::in_gas(&self.world, r.at.pos) {
                    r.plugged = r.aboard.is_some();
                    continue;
                }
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
                // (in a gas planet its driver is told too: there the server moves it)
                let mine = me.filter(|_| !(r.row().hold.is_some() && depths::in_gas(&self.world, r.at.pos)));
                now.push(match was.iter().find(|w| w.id == s.id && w.put == s.put && mine.is_some() && r.seats[0] == mine && w.seats[0] == mine) {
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
            // (in a gas planet the air's own speed is no fault)
            let gas = r.at.vel.is_finite() && rover::KINDS[kind as usize].hold.is_some() && depths::in_gas(&self.world, r.at.pos);
            let whole = r.at.sound() || gas && Drive { vel: DVec3::ZERO, ..r.at }.sound();
            if !whole || !(0.0..).contains(&r.battery) || r.id == 0 || r.id > i32::MAX as u32 || self.rovers.list.iter().any(|o| o.id == r.id) {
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
