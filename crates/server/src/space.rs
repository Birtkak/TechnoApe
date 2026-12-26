//! Server: unmanned flight ([draft], the satellites; `engine::orbit`, `data/satellites.toml`). A launch gantry is a chest: with a carrier
//! rocket, its propellant and a payload in it, open sky over it and nobody at its window, it counts down and launches by itself, so a hand or
//! a belt can feed it. The rocket seen going up is a rigid body for show; what counts is decided at lift-off: a satellite on its orbit, or a
//! `Flight` to another body with its cargo, which lands when its time is up, whoever is looking. Satellites work by the clock: one
//! surveys, one warns, one beams power to rectennas (`beam`); mission control's panel says what flies and what a gantry still lacks.
//! Kept beside the save as `<save>.space`. shortcut: not recorded, as the prospecting drills are not.
use engine::notice::{Notice, Tone};
use super::*;
use engine::instruments::{Panel, Sheet};
use engine::orbit::{self, Does, Orbit, Payload, Sat, Shape, Way, POD, POD_METHANE, SEEN_BLOCKS};
use engine::radiation;
use engine::recipes::mass;
use glam::{DQuat, IVec3};
use std::collections::{BTreeSet, HashMap};

/// Seconds from the first check that finds a rocket ready to its lift-off (taste default).
const COUNT_S: u32 = 10;
/// The rocket for show: its climb, m/s2, when it leans over, and how long it is seen, s.
const CLIMB: f64 = 8.0;
const LEAN_AT: f64 = 6.0;
const SEEN_S: f64 = 24.0;
/// A route's rocket leaves full, or with what it has after this long, s; a route with no launch for `STOPPED_S` is said to have stopped.
pub(super) const WAIT_S: u32 = 300;
const STOPPED_S: u32 = 900;
// (a methane rocket's load, itself and its pod fill a chest)
const _: () = assert!(POD_METHANE + 2 == items::CHEST_SLOTS);
const _: () = assert!(POD + 2 == engine::launches::LANDS);
/// The most stacks of ships' fuel a tanker takes.
const TANKER: usize = 4;
/// A satellite must stand this high over a rectenna's horizon, as a sine (some 10 degrees).
const LOW: f64 = 0.17;
/// How far round a probe it surveys, m, and the most ore bodies it tells of.
const PROBE_M: f64 = 800.0;
/// How uneven the ground 24 m round a first probe may be, m, for the ores by it to count.
const LEVEL: f64 = 4.0;
const PROBE_ORES: usize = 8;
/// How far mission control looks for its gantries, m.
pub(super) const CONTROL_M: f64 = 96.0;

/// A trip under way, to a body or home from one: what flies, from which gantry, when it lands.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Flight {
    pub(super) kind: Does,
    pub(super) gantry: Block,
    pub(super) to: u16,
    pub(super) lands: f64,
    pub(super) cargo: Vec<Stack>,
}

/// What is kept with the save.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Kept {
    pub(super) sats: Vec<Sat>,
    pub(super) next: u32,
    pub(super) flights: Vec<Flight>,
    /// The probe that landed first: what supply pods come down beside.
    pub(super) probe: Option<Block>,
    /// The ore bodies told of already: (body, its place in `Body::ores`).
    pub(super) told: BTreeSet<(u16, u32)>,
    pub(super) launched: u32,
    pub(super) station: Option<crate::station::Station>,
    /// The probes that landed first on the other bodies than `probe`'s, by body.
    pub(super) probes: BTreeMap<u16, Block>,
    /// Where mission control set a gantry to fly to, by its cell; one without flies to `moon`.
    pub(super) bound: BTreeMap<PileKey, u16>,
    /// What the station's tanks hold for ships, kg, by the kind of engine that burns it.
    pub(super) fuel: BTreeMap<String, f64>,
    /// The orbit mission control set for a gantry's satellites; one without gives each its own.
    pub(super) shapes: BTreeMap<PileKey, Shape>,
    /// The gantries stopped by hand, and the landing pad picked for a gantry's supply pods; one without: the pad with the most room.
    pub(super) paused: BTreeSet<PileKey>,
    pub(super) to_pad: BTreeMap<PileKey, Block>,
}

/// A stack in the file by its item's name: item ids move when rows are added.
type Named = (String, u16, u64);
/// `Kept` as the file holds it, after a byte that is its version.
type KeptFile = File<Sat>;
type File<S> = (Vec<S>, u32, Vec<(Does, Block, u16, f64, Vec<Named>)>, Option<Block>, Vec<(u16, u32)>, u32);
/// 1: without the station; 2: it after the rest; 3: the other bodies' probes and the gantries' destinations after that; 4: the station's fuel;
/// 5: orbits may be stretched, and the gantries' orbits last; 6: after them the gantries stopped by hand and the pads picked.
const VERSION: u8 = 6;
/// A satellite before version 5, on a circle: (id, kind, (body, r, period, from, toward, t0), up, until).
type Round = (u32, Does, (u16, f64, f64, DVec3, DVec3, f64), f64, f64);

/// A file of before version 5 as one of today.
fn rounds(f: File<Round>) -> KeptFile {
    let sat = |(id, kind, (body, r, period, from, toward, t0), up, until): Round| Sat { id, kind, orbit: Orbit { body, r, period, from, toward, t0, ecc: 0.0 }, up, until };
    (f.0.into_iter().map(sat).collect(), f.1, f.2, f.3, f.4, f.5)
}
/// What version 3 adds: (`probes`, `bound`).
type Far = (Vec<Block>, Vec<(Block, u16)>);
/// What version 6 adds: (`paused`, `to_pad`).
type Held = (Vec<Block>, Vec<(Block, Block)>);

impl Kept {
    pub(super) fn to_bytes(&self) -> Vec<u8> {
        let name = |s: &Stack| (ITEMS.name(s.item).to_string(), s.n, s.payload);
        let flights = self.flights.iter().map(|f| (f.kind, f.gantry, f.to, f.lands, f.cargo.iter().map(name).collect())).collect();
        let file: KeptFile = (self.sats.clone(), self.next, flights, self.probe, self.told.iter().copied().collect(), self.launched);
        let mut b = vec![VERSION];
        let far: Far = (self.probes.values().copied().collect(), self.bound.iter().map(|(k, i)| (unkey(*k), *i)).collect());
        let held: Held = (self.paused.iter().map(|k| unkey(*k)).collect(), self.to_pad.iter().map(|(k, p)| (unkey(*k), *p)).collect());
        let shapes: Vec<(Block, Shape)> = self.shapes.iter().map(|(k, s)| (unkey(*k), *s)).collect();
        b.extend(postcard::to_allocvec(&(file, &self.station, far, &self.fuel, shapes, held)).expect("the satellites serialise"));
        b
    }
    pub(super) fn from_bytes(b: &[u8]) -> Result<Kept, String> {
        let bad = |e: postcard::Error| e.to_string();
        let (f, station, (probes, bound), fuel, shapes, held): (KeptFile, _, Far, BTreeMap<String, f64>, Vec<(Block, Shape)>, Held) = match b.split_first() {
            Some((1, b)) => (rounds(postcard::from_bytes(b).map_err(bad)?), None, Far::default(), BTreeMap::new(), Vec::new(), Held::default()),
            Some((2, b)) => postcard::from_bytes(b).map(|(f, s)| (rounds(f), s, Far::default(), BTreeMap::new(), Vec::new(), Held::default())).map_err(bad)?,
            Some((3, b)) => postcard::from_bytes(b).map(|(f, s, far)| (rounds(f), s, far, BTreeMap::new(), Vec::new(), Held::default())).map_err(bad)?,
            Some((4, b)) => postcard::from_bytes(b).map(|(f, s, far, fuel)| (rounds(f), s, far, fuel, Vec::new(), Held::default())).map_err(bad)?,
            Some((5, b)) => postcard::from_bytes(b).map(|(f, s, far, fuel, shapes)| (f, s, far, fuel, shapes, Held::default())).map_err(bad)?,
            Some((&VERSION, b)) => postcard::from_bytes(b).map_err(bad)?,
            _ => return Err("the satellites' file is of another version".into()),
        };
        // (an item this build has no more is left out)
        let stack = |(name, n, payload): Named| ITEMS.named(&name).map(|item| Stack { payload, ..Stack::new(item, n) });
        let flights = f.2.into_iter().map(|(kind, gantry, to, lands, c)| Flight { kind, gantry, to, lands, cargo: c.into_iter().filter_map(stack).collect() }).collect();
        Ok(Kept { sats: f.0, next: f.1, flights, probe: f.3, told: f.4.into_iter().collect(), launched: f.5, station, probes: probes.into_iter().map(|b| (b.body, b)).collect(), bound: bound.into_iter().map(|(b, i)| (key(b), i)).collect(), fuel, shapes: shapes.into_iter().map(|(b, s)| (key(b), s)).collect(), paused: held.0.into_iter().map(key).collect(), to_pad: held.1.into_iter().map(|(g, p)| (key(g), p)).collect() })
    }
}

impl Kept {
    /// Only what world `w` can hold (a damaged file, or one beside another world's save): cells and bodies it has, and orbits that are
    /// numbers. A trip to a body that is not there turns back to its gantry with its cargo.
    pub(super) fn check(&mut self, w: &World) {
        let n = w.bodies.len();
        let on = |b: &Block| w.bodies.get(b.body as usize).is_some_and(|o| b.face < 6 && (0..o.n).contains(&b.pos.x) && (0..o.n).contains(&b.pos.y) && (0..o.layers).contains(&b.pos.z));
        let ground = |i: u16| w.bodies.get(i as usize).is_some_and(|b| !b.gas);
        self.sats.retain(|s| (s.orbit.body as usize) < n && s.orbit.whole() && s.up.is_finite() && !s.until.is_nan());
        // (one from when they flew in the air is lifted over it, on the path it had)
        for s in &mut self.sats {
            let (i, up) = (s.orbit.body as usize, orbit::of(s.kind).height);
            if up > 0.0 && s.orbit.ends(w).0 < orbit::heights(w, i)[0] - 1.0 {
                let r = w.bodies[i].radius + up;
                s.orbit = Orbit { r, period: std::f64::consts::TAU * (r.powi(3) / orbit::mu(w, i)).sqrt(), ecc: 0.0, ..s.orbit };
            }
        }
        self.shapes.retain(|k, s| on(&unkey(*k)) && [s.low, s.high, s.tilt].iter().all(|v| v.is_finite()));
        for (k, s) in &mut self.shapes {
            *s = s.fit(w, unkey(*k).body as usize);
        }
        self.flights.retain(|f| on(&f.gantry));
        for f in &mut self.flights {
            if !ground(f.to) {
                f.to = f.gantry.body;
            }
            if !f.lands.is_finite() {
                f.lands = w.time;
            }
            f.cargo.retain(|s| s.n > 0);
        }
        self.probe = self.probe.filter(on);
        self.probes.retain(|_, b| on(b));
        self.bound.retain(|k, to| on(&unkey(*k)) && ground(*to));
        self.paused.retain(|k| on(&unkey(*k)));
        self.to_pad.retain(|k, p| on(&unkey(*k)) && on(p));
        self.told.retain(|t| (t.0 as usize) < n);
        // (its body stays as it hangs: a build with nobody's name on it)
        self.station = self.station.take().filter(|s| on(&s.gantry));
        if let Some(s) = &mut self.station {
            s.modules = s.modules.clamp(1, crate::station::MODULES);
        }
        let n = self.station.as_ref().map_or(0, |s| s.modules);
        self.fuel.retain(|k, kg| kg.is_finite() && *kg > 0.0 && crate::station::depot(k, n) > 0.0);
        self.fuel.iter_mut().for_each(|(k, kg)| *kg = kg.min(crate::station::depot(k, n)));
    }
}

/// A rocket on its way up, for show.
struct Rising {
    body: u32,
    from: DVec3,
    rot: DQuat,
    secs: f64,
    /// Which way it leans over, to the orbit it goes to.
    way: DVec3,
}

#[derive(Default)]
pub(super) struct Space {
    pub(super) kept: Kept,
    pub(super) gantries: BTreeSet<PileKey>,
    pub(super) controls: BTreeSet<PileKey>,
    rectennas: BTreeSet<PileKey>,
    pub(super) pads: BTreeSet<PileKey>,
    /// The gantries a player had open since their last launch (closing one is the go, full or not), the seconds a route's rocket has
    /// waited for a full load, and the seconds since each route's last launch with whether it was said to have stopped.
    pub(super) hand: BTreeSet<PileKey>,
    /// The gantries with a window open on them at their last second.
    opened: BTreeSet<PileKey>,
    pub(super) waited: BTreeMap<PileKey, u32>,
    pub(super) routes: BTreeMap<PileKey, (u32, bool)>,
    /// The rocket standing on each gantry, by its rigid body, and the seconds left to its lift-off.
    standing: BTreeMap<PileKey, u32>,
    pub(super) count: BTreeMap<PileKey, u32>,
    rising: Vec<Rising>,
    /// The riders of crew capsules under way: player, rocket, and where they stood; and who stands on the station's hatch, for how many seconds.
    pub(super) riding: Vec<(u32, u32, DVec3)>,
    pub(super) hatch: HashMap<u32, u32>,
    /// Who stepped into the station from the ship docked there, by name: its hatch leads them back to it.
    pub(super) visiting: BTreeSet<String>,
    /// The share of a satellite's beam each rectenna gets.
    beams: HashMap<PileKey, f64>,
    /// Whether the bodies a save kept of rockets were cleared away.
    fresh: bool,
}

/// Why a gantry does not launch, or what it launches.
#[derive(Debug, PartialEq)]
pub(super) enum Ready {
    Go(&'static Payload),
    /// What it lacks, a line each, and the payload when one is in.
    Lacks(Option<&'static Payload>, Vec<String>),
}

/// Whether block `m` sends or takes rockets by itself: a gantry or a landing pad (`lazy.rs` `runs`).
pub(super) fn flies(m: u16) -> bool {
    named(m, "launch gantry") || named(m, "landing pad")
}

/// The most stacks of `item` that belts and chutes put in block `m`, a launch gantry that holds `slots`; None for any other block. A hand and what
/// flies home put in what they like. A pod's full cargo and what its launch takes fit together, and so do a tanker's.
pub(super) fn gantry_stacks(m: u16, slots: &[Slot], item: u16) -> Option<usize> {
    if !named(m, "launch gantry") {
        return None;
    }
    let is = |n: &str| ITEMS.named(n) == Some(item);
    let tanker = || slots.iter().flatten().any(|s| orbit::payload(s.item).is_some_and(|p| p.kind == Does::Fuel));
    Some(if is(orbit::FUEL) {
        // (the longest trip's propellant; a methane rocket has its own)
        (if on_methane(slots) { 0 } else { 4 }) + if tanker() { TANKER } else { 0 }
    } else if is(orbit::BOOSTER) {
        if on_methane(slots) { 0 } else { 1 }
    } else if is(orbit::METHANE) || on_methane(slots) && (is(orbit::ROCKET) || orbit::payload(item).is_some()) {
        1
    } else if is(orbit::ROCKET) || orbit::payload(item).is_some() {
        2
    } else {
        pod_on(slots)
    })
}

pub(super) fn is_gantry(m: u16) -> bool {
    named(m, "launch gantry")
}

/// Whether a gantry that holds `slots` sends its supply pod on a methane rocket.
pub(super) fn on_methane(slots: &[Slot]) -> bool {
    let methane = ITEMS.named(orbit::METHANE);
    slots.iter().flatten().any(|s| Some(s.item) == methane)
}

/// The payload that marks the empty methane rocket in a flight's cargo as the one that flies it.
const FLOWN: u64 = 1;

pub(super) fn is_flown(s: &Stack) -> bool {
    s.payload != 0 && Some(s.item) == ITEMS.named(orbit::METHANE_SPENT)
}

/// The stacks its supply pod carries.
pub(super) fn pod_on(slots: &[Slot]) -> usize {
    if on_methane(slots) { POD_METHANE } else { POD }
}

/// The slots flight `f` fills of a landing pad: its rocket, its pod and what it carries (a methane rocket's empty is in its cargo).
pub(super) fn pad_slots(f: &Flight) -> usize {
    (f.cargo.len() + 2).clamp(POD + 2, POD_METHANE + 2)
}

fn named(m: u16, n: &str) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.name == n)
}

/// Whether `m` is a rectenna: a dynamo no shaft turns (`server::power`).
pub(super) fn is_rectenna(m: u16) -> bool {
    named(m, "rectenna")
}

pub(super) fn is_control(m: u16) -> bool {
    BLOCKS.get(m).is_some_and(|d| d.name.starts_with("mission control"))
}

/// The layers of a rocket from its engine up, the engine lit or not; `crew`: a glass cabin for one two cells tall under its nose.
fn rocket(lit: bool, crew: bool) -> Vec<u16> {
    let (t, g) = (BLOCKS.id("rocket stage"), BLOCKS.id("glass"));
    vec![BLOCKS.id(if lit { "rocket engine lit" } else { "rocket engine" }), t, t, if crew { g } else { t }, if crew { g } else { t }, BLOCKS.id("rocket nose")]
}

/// `s` seconds as a player reads them.
fn span(s: f64) -> String {
    let m = (s / 60.0).ceil() as u64;
    if s < 90.0 { format!("{:.0} s", s.max(0.0)) } else if m < 60 { format!("{m} min") } else { format!("{} h {:02} min", m / 60, m % 60) }
}

fn over(b: Block, k: i32) -> Block {
    Block { pos: b.pos + IVec3::Z * k, ..b }
}

impl Server {
    /// The gantries and rectennas the edits add or take (`changed`, or a save's edits).
    pub(super) fn note_space(&mut self, changed: &[(Block, u16)]) {
        let mut gone = false;
        for &(b, m) in changed {
            let k = key(b);
            // (a gantry built where another stood starts with nothing set)
            if !named(m, "launch gantry") {
                self.space.kept.bound.remove(&k);
                gone |= self.space.kept.shapes.remove(&k).is_some();
                self.space.kept.paused.remove(&k);
                self.space.kept.to_pad.remove(&k);
            }
            // (its pods go to any other)
            if self.space.pads.contains(&k) && !named(m, "landing pad") {
                self.space.kept.to_pad.retain(|_, p| *p != b);
            }
            for (set, name) in [(&mut self.space.gantries, "launch gantry"), (&mut self.space.controls, "mission control"), (&mut self.space.rectennas, "rectenna"), (&mut self.space.pads, "landing pad")] {
                if named(m, name) {
                    set.insert(k);
                } else {
                    set.remove(&k);
                }
            }
        }
        // (the path planned for it goes from the map)
        if gone {
            self.tell_satellites(None);
        }
    }

    /// Whether rigid body `id` is a rocket this file moves: the solver leaves it alone.
    pub(super) fn is_rocket(&self, id: u32) -> bool {
        self.space.standing.values().any(|b| *b == id) || self.space.rising.iter().any(|r| r.body == id) || self.space.kept.station.as_ref().is_some_and(|s| s.id == id)
    }

    /// The share of its full power the rectenna at `b` gets now.
    pub(super) fn beam(&self, k: PileKey) -> f64 {
        self.space.beams.get(&k).copied().unwrap_or(0.0)
    }

    /// Every tick: rockets climb; once a second the gantries are looked at, flights land and satellites work.
    pub(super) fn space(&mut self, changed: &mut Vec<(Block, u16)>) {
        if !std::mem::replace(&mut self.space.fresh, true) {
            let engines = [BLOCKS.id("rocket engine"), BLOCKS.id("rocket engine lit")];
            for id in self.world.rigid.list.iter().filter(|b| b.cells.iter().any(|c| engines.contains(c)) && !self.is_yard(b.id) && !self.ships.iter().any(|s| s.body == b.id)).map(|b| b.id).collect::<Vec<_>>() {
                self.world.rigid.remove(id);
            }
        }
        self.climb();
        self.ride_up();
        self.air_crew();
        self.survey_pass();
        if !self.tick.is_multiple_of(TICK_HZ as u64) {
            return;
        }
        for k in self.space.gantries.iter().copied().chain(self.space.standing.keys().copied()).collect::<BTreeSet<_>>() {
            let i = unkey(k).body as usize;
            if self.world.loaded(i) {
                self.gantry(k);
            } else if self.chests.contains_key(&k) {
                // (a route goes on after a restart with nobody over there)
                self.want_body(i);
            }
        }
        let now = self.world.time;
        let (down, up): (Vec<Sat>, Vec<Sat>) = std::mem::take(&mut self.space.kept.sats).into_iter().partition(|s| s.until <= now);
        self.space.kept.sats = up;
        for s in &down {
            self.announce(Notice::new(Tone::Care, "satellite", format!("The {} burnt up", orbit::of(s.kind).name), "It ran out of fuel. Launch another"));
        }
        if !down.is_empty() {
            self.tell_satellites(None);
        }
        self.land_flights(changed);
        self.beam_down();
        self.hatch();
    }

    /// What the gantry at `b` holds and lacks for a launch.
    pub(super) fn ready(&self, b: Block) -> Ready {
        let none = Vec::new();
        let slots = self.chests.get(&key(b)).unwrap_or(&none);
        let has = |name: &str| ITEMS.named(name).map_or(0, |id| slots.iter().flatten().filter(|s| s.item == id && s.payload == 0).map(|s| s.n as u32).sum::<u32>());
        let load = slots.iter().flatten().find_map(|s| orbit::payload(s.item));
        let mut lacks = Vec::new();
        let mut methane = false;
        match load {
            None => lacks.push("A payload: satellite, probe or pod".to_string()),
            Some(p) => {
                methane = p.kind == Does::Supply && on_methane(slots);
                let (to, _, fuel) = self.course(b, p);
                let name = &self.world.bodies[to as usize].name;
                let near = p.way != Way::Luna || self.leg(p, b.body, to).is_some();
                if !near {
                    // (Ceres: no rocket reaches another world from there)
                    lacks.push("A world in a rocket's reach".into());
                }
                if near && p.kind == Does::Probe && to == 0 {
                    lacks.push(format!("A destination other than {name}"));
                }
                if near && p.kind == Does::Supply && self.pad_for(b, to).is_none() {
                    if self.space.pads.iter().any(|k| unkey(*k).body == to) {
                        lacks.push(if methane { format!("A clear landing pad on {name}") } else { format!("Room on the landing pad on {name}") });
                    } else if self.beacon(to).is_none() {
                        lacks.push(if to == 0 { format!("A landing pad on {name}") } else { format!("A probe or a landing pad on {name}") });
                    }
                }
                if p.kind == Does::Supply && self.cargo(slots, p).is_empty() {
                    lacks.push("Something to send, in the gantry too".into());
                }
                match p.kind {
                    Does::Station => lacks.extend(self.module_lacks(b)),
                    Does::Lab | Does::Crew if self.outpost(b.body).is_none() => lacks.push("A space station to fly to".into()),
                    Does::Fuel if self.outpost(b.body).is_none() => lacks.push("A space station to fly to".into()),
                    Does::Fuel if self.tanker_load(slots, fuel).is_empty() => {
                        let full = engine::ship::SHIPS.depot.iter().all(|d| self.depot_room(&d.engine) < 1.0);
                        lacks.push(if full { "Room in the station: its tanks are full".into() } else { "Fuel to bring besides the launch's own".into() });
                    }
                    Does::Crew if self.boarder(b).is_none() => lacks.push("Someone beside the gantry to ride along".into()),
                    _ => {}
                }
                let fuel = if methane { 0 } else { orbit::burns(fuel, has(orbit::BOOSTER)).0 };
                if has(orbit::FUEL) < fuel as u32 {
                    lacks.push(format!("{}: {} of {fuel}", orbit::FUEL, has(orbit::FUEL)));
                }
            }
        }
        lacks.extend(load.and_then(|p| self.signal_lack(b, p.kind)));
        if has(orbit::ROCKET) == 0 && !methane {
            lacks.push(format!("A {}", orbit::ROCKET));
        }
        if !self.open_sky(b) {
            lacks.push("Open sky: clear what is over the gantry".into());
        }
        match load {
            Some(p) if lacks.is_empty() => Ready::Go(p),
            load => Ready::Lacks(load, lacks),
        }
    }

    /// The landing pad on body `i` a rocket goes to: the one with the most free slots, those on their way there counted; None with no room
    /// for a rocket, its pod and what it carries.
    pub(super) fn pad_on(&self, i: u16, need: usize) -> Option<Block> {
        // (a pad has room for one rocket at a time, whichever it is)
        let coming = self.space.kept.flights.iter().filter(|f| f.to == i && f.kind == Does::Supply).count();
        let free = |k: &PileKey| self.pad_free(*k);
        let all: Vec<&PileKey> = self.space.pads.iter().filter(|k| unkey(**k).body == i && free(k) >= need).collect();
        (all.len() > coming).then(|| all.into_iter().max_by_key(|k| free(k)).map(|k| unkey(*k))).flatten()
    }

    /// The landing pad on body `to` that a supply pod from the gantry at `g` can leave for: the one picked for it, while that and the body have room besides
    /// all on its way there; none picked: as `pad_on`.
    fn pad_for(&self, g: Block, to: u16) -> Option<Block> {
        let need = pod_on(self.chests.get(&key(g)).map_or(&[], |v| v)) + 2;
        let any = self.pad_on(to, need)?;
        let Some(pad) = self.space.kept.to_pad.get(&key(g)).copied().filter(|p| p.body == to) else { return Some(any) };
        (self.pad_free(key(pad)) >= need && self.pad_picked(pad) == 0).then_some(pad)
    }

    /// The supply pods on their way to landing pad `pad` as the one picked for their gantry.
    fn pad_picked(&self, pad: Block) -> usize {
        let kept = &self.space.kept;
        kept.flights.iter().filter(|f| f.to == pad.body && f.kind == Does::Supply && kept.to_pad.get(&key(f.gantry)) == Some(&pad)).count()
    }

    /// Where a supply pod from the gantry at `g` comes down on body `to`: the pad picked while it has room, else one that has room once each has kept it for those that
    /// picked it, the fullest that will do (a methane rocket needs a clear one), else any with room.
    pub(super) fn pad_lands(&self, g: Block, to: u16, need: usize) -> Option<Block> {
        let room = |b: Block| (self.pad_free(key(b)) >= need) as usize;
        let picked = self.space.kept.to_pad.get(&key(g)).copied().filter(|p| p.body == to && room(*p) > 0);
        picked.or_else(|| self.space.pads.iter().map(|k| unkey(*k)).filter(|b| b.body == to && room(*b) > 0).max_by_key(|b| (room(*b) as i64 - self.pad_picked(*b) as i64, std::cmp::Reverse(self.pad_free(key(*b))))))
    }

    /// The free slots of the landing pad at `k`.
    pub(super) fn pad_free(&self, k: PileKey) -> usize {
        self.chests.get(&k).map_or(items::CHEST_SLOTS, |v| v.iter().filter(|s| s.is_none()).count())
    }

    /// The slots of a gantry a supply pod takes: all that is not for a launch, as many as its rocket carries (`pod_on`).
    fn cargo(&self, slots: &[Slot], p: &Payload) -> Vec<usize> {
        if p.kind != Does::Supply {
            return Vec::new();
        }
        let ours = [ITEMS.named(orbit::ROCKET), ITEMS.named(orbit::METHANE), ITEMS.named(orbit::FUEL), ITEMS.named(orbit::BOOSTER)];
        (0..slots.len()).filter(|&k| slots[k].is_some_and(|s| !ours.contains(&Some(s.item)) && orbit::payload(s.item).is_none())).take(pod_on(slots)).collect()
    }

    /// The ships' fuel a tanker takes from a gantry's `slots`: what the launch, of `fuel` canisters, leaves, `TANKER` stacks at most, and no
    /// more than the station has room for.
    fn tanker_load(&self, slots: &[Slot], fuel: u16) -> Vec<Stack> {
        let count = |item: Option<u16>| slots.iter().flatten().filter(|s| Some(s.item) == item && s.payload == 0).map(|s| s.n as u32).sum::<u32>();
        let burnt = orbit::burns(fuel, count(ITEMS.named(orbit::BOOSTER))).0 as u32;
        let mut left = TANKER;
        let mut load = Vec::new();
        for d in &engine::ship::SHIPS.depot {
            let mut room = self.depot_room(&d.engine);
            for f in engine::ship::SHIPS.fuel.iter().filter(|f| f.engine == d.engine) {
                let Some(item) = ITEMS.named(&f.item) else { continue };
                let has = count(Some(item)).saturating_sub(if f.item == orbit::FUEL { burnt } else { 0 });
                let mut n = has.min((room / f.kg).max(0.0) as u32);
                room -= n.min(left as u32 * ITEMS.stack(item) as u32) as f64 * f.kg;
                while n > 0 && left > 0 {
                    let s = n.min(ITEMS.stack(item) as u32);
                    load.push(Stack::new(item, s as u16));
                    (n, left) = (n - s, left - 1);
                }
            }
        }
        load
    }

    /// Whether nothing at all is over `b`, up to where blocks end.
    fn open_sky(&self, b: Block) -> bool {
        let body = &self.world.bodies[b.body as usize];
        (1..body.built_to(b.face, b.pos.x, b.pos.y) - b.pos.z).all(|k| self.world.block(over(b, k)) == AIR)
    }

    /// The gantry at cell key `k`, once a second: its rocket stood on it or taken off, its count begun, stopped or ended.
    pub(super) fn gantry(&mut self, k: PileKey) {
        let b = unkey(k);
        let there = named(self.world.block(b), "launch gantry");
        let has_rocket = there && self.chests.get(&k).is_some_and(|v| v.iter().flatten().any(|s| [orbit::ROCKET, orbit::METHANE].iter().any(|n| Some(s.item) == ITEMS.named(n))));
        let ready = has_rocket.then(|| self.ready(b));
        // (six cells free is room for it to stand; `ready` asks for the rest)
        let stands = has_rocket && (1..=6).all(|i| self.world.block(over(b, i)) == AIR);
        match (stands, self.space.standing.get(&k).copied()) {
            (true, None) => {
                let crew = self.chests.get(&k).is_some_and(|v| v.iter().flatten().any(|s| orbit::payload(s.item).is_some_and(|p| p.kind == Does::Crew)));
                let id = self.stand(b, false, crew);
                self.space.standing.insert(k, id);
            }
            (false, Some(id)) => {
                self.world.rigid.remove(id);
                self.space.standing.remove(&k);
            }
            _ => {}
        }
        // nobody at its window: closing it is the go
        let open = self.clients.iter().any(|c| c.chest == Some(b));
        if open {
            self.space.hand.insert(k);
        } else if self.space.kept.paused.contains(&k) && self.space.hand.remove(&k) && has_rocket {
            self.near(b, "This gantry's launches are stopped: let them go on the map");
        }
        if open {
            self.space.opened.insert(k);
        } else if self.space.opened.remove(&k) {
            self.closed_short(b);
        }
        self.route_stopped(b, there);
        let ready = ready.filter(|_| !open && stands && !self.space.kept.paused.contains(&k)).filter(|r| !self.waits_for_load(b, r));
        let Some(Ready::Go(p)) = ready else {
            if self.space.count.remove(&k).is_some() && there {
                self.near(b, "Countdown stopped: the gantry was opened or stopped, or something is missing");
            }
            return;
        };
        let left = match self.space.count.get(&k) {
            None => {
                self.near(b, &format!("{} launches in {COUNT_S} s: open the gantry to stop it", p.name));
                COUNT_S
            }
            Some(n) => n - 1,
        };
        if left > 0 {
            self.space.count.insert(k, left);
            return;
        }
        self.space.count.remove(&k);
        self.space.hand.remove(&k);
        self.space.waited.remove(&k);
        if p.kind == Does::Supply && self.pad_for(b, self.bound_for(b)).is_some() {
            self.space.routes.insert(k, (0, false));
        }
        self.launch(b, p);
    }

    /// The gantry at `b` was just closed: who loaded it is told what still keeps its rocket down.
    fn closed_short(&self, b: Block) {
        if !self.chests.get(&key(b)).is_some_and(|v| v.iter().any(Option::is_some)) {
            return;
        }
        if let Ready::Lacks(_, mut why) = self.ready(b) {
            why[0][..1].make_ascii_lowercase();
            let at = self.world.block_centre(b);
            for c in self.clients.iter().filter(|c| c.phys.pos.distance(at) < 200.0) {
                c.tell(Notice::new(Tone::Care, "gantry", "The rocket waits", format!("Still needs {}", why[0])));
            }
        }
    }

    /// Whether the rocket at `b`, ready to go to a landing pad, still waits for a full load: belts bring it a few at a time. Not one a player
    /// closed the gantry on.
    fn waits_for_load(&mut self, b: Block, r: &Ready) -> bool {
        let k = key(b);
        let Ready::Go(p) = r else { return false };
        if self.space.hand.contains(&k) || !(p.kind == Does::Fuel || p.kind == Does::Supply && self.pad_for(b, self.bound_for(b)).is_some()) {
            return false;
        }
        // (a switch on it says when: `ready` waited for that)
        let full = self.cargo_complete(b, p.kind) == Some(true) || self.gantry_full(b).is_some_and(|(has, most)| has >= most);
        let n = self.space.waited.entry(k).or_insert(0);
        *n += 1;
        !full && *n <= WAIT_S
    }

    /// Whether the gantry at `b` waits for more than its cargo: a rocket, propellant, a pad.
    pub(super) fn gantry_lacks(&self, b: Block) -> bool {
        matches!(self.ready(b), Ready::Lacks(..))
    }

    /// The full stacks of cargo in the gantry at `b`, or of fuel a tanker in it takes, and how many make a full load; None: no gantry.
    pub(super) fn gantry_full(&self, b: Block) -> Option<(usize, usize)> {
        if !is_gantry(self.world.block(b)) {
            return None;
        }
        let slots = self.chests.get(&key(b)).map_or(&[][..], |v| v);
        let full = |s: &Stack| s.n >= ITEMS.stack(s.item);
        Some(match slots.iter().flatten().find_map(|s| orbit::payload(s.item)) {
            Some(p) if p.kind == Does::Fuel => (self.tanker_load(slots, p.fuel).iter().filter(|s| full(s)).count(), TANKER),
            p => {
                let load = self.cargo(slots, p.filter(|p| p.kind == Does::Supply).unwrap_or(orbit::of(Does::Supply)));
                let (n, most) = (load.iter().filter(|i| slots[**i].as_ref().is_some_and(full)).count(), pod_on(slots));
                // (a methane rocket fills its gantry, so one more kind of thing in there leaves its pod a stack short)
                (if on_methane(slots) && n == load.len() && slots.iter().all(Option::is_some) { most } else { n }, most)
            }
        })
    }

    /// A second more without a launch on the route from `b`: after `STOPPED_S` everyone is told why, once.
    fn route_stopped(&mut self, b: Block, there: bool) {
        let k = key(b);
        if !there {
            self.space.routes.remove(&k);
        }
        let Some(r) = self.space.routes.get_mut(&k) else { return };
        // (stopped by hand its clock stands still)
        if self.space.kept.paused.contains(&k) {
            return;
        }
        r.0 += 1;
        if r.0 < STOPPED_S || std::mem::replace(&mut r.1, true) {
            return;
        }
        if let Ready::Lacks(load, mut why) = self.ready(b) {
            // (what a signal waits for alone is no trouble: looked at again after as long)
            if why.len() == 1 && load.is_some_and(|p| self.signal_lack(b, p.kind).is_some()) {
                self.space.routes.insert(k, (0, false));
                return;
            }
            why[0][..1].make_ascii_lowercase();
            let (from, to) = (&self.world.bodies[b.body as usize].name, &self.world.bodies[self.bound_for(b) as usize].name);
            self.announce(Notice::new(Tone::Care, format!("route:{from}:{to}"), "A cargo route has stopped", format!("{from} to {to}. It lacks: {}", why[0])));
        }
    }

    /// A line to every player within sight of `b`.
    pub(super) fn near(&self, b: Block, line: &str) {
        let at = self.world.block_centre(b);
        for c in self.clients.iter().filter(|c| c.phys.pos.distance(at) < 200.0) {
            c.tell(Notice::told(Tone::Info, "gantry", line));
        }
    }

    /// A rocket stood over the gantry at `b`; its rigid body.
    fn stand(&mut self, b: Block, lit: bool, crew: bool) -> u32 {
        let (rot, _) = engine::rigid::cell_turn(&self.world, b);
        let cells = rocket(lit, crew);
        let n = cells.len() as i32;
        let floor = self.world.block_centre(b) + phys::up(&self.world, self.world.block_centre(b)) * 0.5;
        let id = self.world.rigid.spawn(IVec3::new(1, 1, n), cells, DVec3::ZERO, rot, false);
        let r = self.world.rigid.get_mut(id).expect("just spawned");
        r.pos = floor - (r.to_world(DVec3::new(0.5, 0.5, 0.0)) - r.pos);
        r.asleep = true;
        id
    }

    /// Lift-off from `b` with payload `p`: what it burns and carries leaves the gantry, and it is on its way.
    fn launch(&mut self, b: Block, p: &'static Payload) {
        let k = key(b);
        let Some(mut slots) = self.chests.remove(&k) else { return };
        let mut cargo: Vec<Stack> = self.cargo(&slots, p).into_iter().filter_map(|i| slots[i].take()).collect();
        let booster = ITEMS.named(orbit::BOOSTER);
        let held = slots.iter().flatten().filter(|s| Some(s.item) == booster && s.payload == 0).map(|s| s.n as u32).sum();
        let methane = p.kind == Does::Supply && on_methane(&slots);
        let (fuel, charges) = if methane { (0, 0) } else { orbit::burns(self.course(b, p).2, held) };
        // (a tanker is filled from the canisters and cells, which stay here empty)
        if p.kind == Does::Fuel {
            cargo = self.tanker_load(&slots, p.fuel);
        }
        let poured: Vec<(Option<u16>, u16)> = cargo.iter().filter(|_| p.kind == Does::Fuel).map(|s| (Some(s.item), s.n)).collect();
        for (item, n) in [(ITEMS.named(if methane { orbit::METHANE } else { orbit::ROCKET }), 1), (ITEMS.named(orbit::FUEL), fuel), (booster, charges), (Some(p.item), 1)].into_iter().chain(poured.iter().copied()) {
            let Some(item) = item.filter(|_| n > 0) else { continue };
            let mut left = n;
            for s in slots.iter_mut() {
                let Some(st) = s.as_mut().filter(|st| st.item == item && st.payload == 0 && left > 0) else { continue };
                let took = left.min(st.n);
                (st.n, left) = (st.n - took, left - took);
                if st.n == 0 {
                    *s = None;
                }
            }
            self.book(item, -(n as i64));
        }
        for s in cargo.iter().filter(|_| p.kind != Does::Fuel) {
            self.book(s.item, -(s.n as i64));
        }
        if slots.iter().any(Option::is_some) {
            self.chests.insert(k, slots);
        }
        // (a methane rocket flies among its cargo, empty: what a landing pad gets back; marked, for empties can be cargo too)
        cargo.extend(ITEMS.named(orbit::METHANE_SPENT).filter(|_| methane).map(|i| Stack { payload: FLOWN, ..Stack::new(i, 1) }));
        for s in cargo.iter().filter(|_| p.kind == Does::Fuel) {
            let Some((e, n)) = crate::station::fuel_of(s.item).and_then(|f| f.leaves.as_ref()).and_then(|(e, n)| Some((ITEMS.named(e)?, *n as u16 * s.n))) else { continue };
            self.book(e, n as i64);
            let over_n = self.fill_home(b, Stack::new(e, n));
            if over_n > 0 {
                self.lay(over(b, 1), vec![Stack::new(e, over_n)], (0, 0));
            }
        }
        // the rocket seen, its engine lit
        if let Some(id) = self.space.standing.remove(&k) {
            self.world.rigid.remove(id);
        }
        let body = self.stand(b, true, p.kind == Does::Crew);
        let r = self.world.rigid.get(body).expect("just stood");
        let (from, rot) = (r.pos, r.rot);
        let mut way = DVec3::Z.cross(phys::up(&self.world, from)).try_normalize().unwrap_or(DVec3::X);
        self.events.push(Event::Burst { at: over(b, 1) });

        let now = self.world.time;
        self.space.kept.launched += 1;
        let line = match p.way {
            Way::Polar | Way::Still => {
                let o = self.orbit_of(b, p);
                let up = phys::up(&self.world, from);
                // (against the stars: one that stands over a place moves too)
                let go = self.world.pose(b.body as usize, now).rot.inverse() * (o.rel(now + 1.0) - o.rel(now));
                way = go.reject_from(up).try_normalize().unwrap_or(way);
                let kept = &mut self.space.kept;
                kept.next += 1;
                kept.sats.push(Sat { id: kept.next, kind: p.kind, orbit: o, up: now, until: p.days.map_or(f64::INFINITY, |d| now + d * engine::sky::DAY) });
                self.tell_satellites(None);
                format!("Lift-off: the {} is on its way to orbit", p.name)
            }
            Way::Station if p.kind == Does::Crew => {
                let Some(i) = self.boarder(b) else {
                    self.space.rising.push(Rising { body, from, rot, secs: 0.0, way });
                    return;
                };
                let c = &self.clients[i];
                self.space.riding.push((c.player.id, body, c.phys.pos));
                format!("Lift-off: {} is on the way to the space station", if c.player.name.is_empty() { "a player" } else { &c.player.name })
            }
            Way::Station => {
                // (a lab capsule grows as many as the station has room for as it comes)
                let n = self.outpost(b.body).map_or(0, |s| s.0.modules as u16);
                let cargo = if p.kind == Does::Fuel { cargo } else if p.kind == Does::Lab { ITEMS.named("space-grown crystal").map(|i| Stack::new(i, crate::station::LAB * n)).into_iter().collect() } else { Vec::new() };
                self.space.kept.flights.push(Flight { kind: p.kind, gantry: b, to: b.body, lands: now + p.trip, cargo });
                if p.kind == Does::Lab { format!("Lift-off: the {} is home again in {}", p.name, span(p.trip)) } else { format!("Lift-off: the {} docks in {}", p.name, span(p.trip)) }
            }
            Way::Luna => {
                let (to, trip, _) = self.course(b, p);
                self.space.kept.flights.push(Flight { kind: p.kind, gantry: b, to, lands: now + trip, cargo });
                format!("Lift-off: the {} reaches {} in {}", self.called(p, to), self.world.bodies[to as usize].name, span(trip))
            }
        };
        self.space.rising.push(Rising { body, from, rot, secs: 0.0, way });
        // (a cargo route's launches are heard by those near alone)
        if p.kind == Does::Supply && self.pad_for(b, self.bound_for(b)).is_some() {
            self.near(b, &line);
        } else {
            self.announce(Notice::told(Tone::Info, "launch", &line));
        }
    }

    /// `n` of `item` come into the world (or left it, under 0) by rocket: the ledgers'.
    fn book(&mut self, item: u16, n: i64) {
        *self.item_made.entry(item).or_default() += n;
        *self.matter_out.entry("launched").or_default() -= n as f64 * mass(item);
    }

    /// The body flights from `i` go to: its first moon, or from a moon the body it circles.
    pub(super) fn moon(&self, i: usize) -> usize {
        self.world.bodies.iter().position(|b| b.parent == i).unwrap_or_else(|| if self.world.bodies[i].parent < self.world.bodies.len() { self.world.bodies[i].parent } else { 0 })
    }

    /// The planet body `i` is, or circles.
    fn planet(&self, i: usize) -> usize {
        let p = self.world.bodies[i].parent;
        if p < self.world.bodies.len() { self.planet(p) } else { i }
    }

    /// The seconds and canisters a rocket needs from body `a` to `b` with payload `p`; None where it does not reach, or there is no ground.
    pub(super) fn leg(&self, p: &Payload, a: u16, b: u16) -> Option<(f64, u16)> {
        let bodies = &self.world.bodies;
        let (x, y) = (self.planet(a as usize), self.planet(b as usize));
        if a == b || bodies[b as usize].gas {
            return None;
        }
        if x == y { Some((p.trip, p.fuel)) } else { orbit::far(&bodies[0].name, &bodies[x].name, &bodies[y].name) }
    }

    /// The body the gantry at `b` flies to: the one set, else `moon`, else (a moon of a giant, with no ground to land on) the first of the nearest a rocket reaches.
    pub(super) fn bound_for(&self, b: Block) -> u16 {
        self.space.kept.bound.get(&key(b)).copied().unwrap_or_else(|| {
            let (p, moon) = (orbit::of(Does::Supply), self.moon(b.body as usize) as u16);
            if self.leg(p, b.body, moon).is_some() {
                return moon;
            }
            let reached = (0..self.world.bodies.len() as u16).filter_map(|to| Some((to, self.leg(p, b.body, to)?.0)));
            reached.min_by(|x, y| x.1.total_cmp(&y.1)).map_or(moon, |x| x.0)
        })
    }

    /// Where payload `p` goes from the gantry at `b`, its seconds and its canisters: a satellite's and the station's are its row's.
    pub(super) fn course(&self, b: Block, p: &Payload) -> (u16, f64, u16) {
        if matches!(p.way, Way::Polar | Way::Still) {
            // (a higher or lower orbit than its own asks more or less of the rocket)
            let i = b.body as usize;
            let share = orbit::effort(&self.world, i, self.orbit_of(b, p).r) / orbit::effort(&self.world, i, self.own_orbit(b, p).r).max(1.0);
            return (b.body, p.trip, (p.fuel as f64 * share - 1e-6).ceil().max(1.0) as u16);
        }
        if p.way != Way::Luna {
            return (b.body, p.trip, p.fuel);
        }
        let to = self.bound_for(b);
        let (trip, fuel) = self.leg(p, b.body, to).unwrap_or((p.trip, p.fuel));
        (to, trip, fuel)
    }

    /// The orbit payload `p` goes to from the gantry at `b` when nothing else is set: over the poles at its height, or over one place.
    fn own_orbit(&self, b: Block, p: &Payload) -> Orbit {
        let (i, at, now) = (b.body as usize, self.world.block_centre(b), self.world.time);
        // (a body that turns too slowly for a still one: high over its poles instead)
        let o = if p.way == Way::Still { Orbit::still(&self.world, i, at, now) } else { None };
        let height = if p.height > 0.0 { p.height } else { self.world.bodies[i].radius };
        o.unwrap_or_else(|| Orbit::polar(&self.world, i, at, height, now))
    }

    /// The orbit payload `p` goes to when it is launched from the gantry at `b` now.
    pub(super) fn orbit_of(&self, b: Block, p: &Payload) -> Orbit {
        match self.space.kept.shapes.get(&key(b)) {
            Some(s) => Orbit::shaped(&self.world, b.body as usize, self.world.block_centre(b), *s, self.world.time),
            None => self.own_orbit(b, p),
        }
    }

    /// The satellite lying in the gantry at `b`.
    fn loaded_sat(&self, b: Block) -> Option<&'static Payload> {
        let slots = self.chests.get(&key(b))?;
        slots.iter().flatten().find_map(|s| orbit::payload(s.item)).filter(|p| matches!(p.way, Way::Polar | Way::Still))
    }

    /// The orbit for the satellites of the gantry at `g` changed (`orbit::KNOBS`): the next ready-made path, or a step of one height or the tilt.
    pub(super) fn turn_knob(&mut self, g: Block, knob: &str) {
        let (w, n) = (&self.world, g.body as usize);
        let now = self.space.kept.shapes.get(&key(g)).copied();
        let from = now.unwrap_or(orbit::SHAPES[0].1).fit(w, n);
        // (round and round: past the last comes the first)
        let step = |v: &[f64], x: f64| v[v.iter().position(|a| *a > x + 1e-6).unwrap_or(0)];
        let all = orbit::heights(w, n);
        let next = match knob {
            "path" => {
                let at = now.and_then(|s| orbit::SHAPES.iter().position(|o| Some(o.0) == s.name(w, n)));
                let k = if now.is_none() { 0 } else { at.map_or(orbit::SHAPES.len(), |k| k + 1) };
                orbit::SHAPES.get(k).map(|s| s.1.fit(w, n))
            }
            "low" => {
                let low = step(&all, from.low);
                Some(Shape { low, high: from.high.max(low), ..from })
            }
            "high" => Some(Shape { high: step(&all, from.high).max(from.low), ..from }),
            "tilt" => Some(Shape { tilt: step(&orbit::TILTS, from.tilt), ..from }),
            "linger" => Some(Shape { linger: !from.linger, ..from }),
            _ => return,
        };
        match next {
            Some(s) => self.space.kept.shapes.insert(key(g), s),
            None => self.space.kept.shapes.remove(&key(g)),
        };
        self.space.count.remove(&key(g));
    }

    /// What the orbit set for the gantry at `g` is and gives, for mission control's panel.
    fn orbit_rows(&self, g: Block) -> Vec<(String, u8)> {
        let (w, i) = (&self.world, g.body as usize);
        let (sat, set) = (self.loaded_sat(g), self.space.kept.shapes.get(&key(g)));
        let path = set.map_or("the satellite's own", |s| s.name(w, i).unwrap_or("your own"));
        let mut rows = vec![(format!("Path: {path}"), 1)];
        if sat.is_none() && set.is_none() {
            rows.push(("Load a satellite to see where it goes, or pick a path".into(), 0));
            return rows;
        }
        let p = sat.unwrap_or(orbit::of(Does::Survey));
        let o = self.orbit_of(g, p);
        let (low, high) = o.ends(w);
        let radius = w.bodies[i].radius;
        let axis = w.pose(i, w.time).rot * DVec3::Z;
        let tilt = o.from.cross(o.toward).dot(axis).clamp(-1.0, 1.0).acos().to_degrees();
        rows.push(if high - low < 1.0 { (format!("Height {low:.0} m all the way, tilt {tilt:.0} degrees"), 0) } else { (format!("Low point {low:.0} m, high point {high:.0} m, tilt {tilt:.0} degrees"), 0) });
        let half = o.period / 2.0;
        let fast = o.speed(w, o.t0);
        rows.push((if high - low < 1.0 { format!("Once round in {}, at {fast:.0} m/s", span(o.period)) } else { format!("Once round in {}: {fast:.0} m/s at the low point, {:.0} at the high one", span(o.period), o.speed(w, o.t0 + half)) }, 0));
        if let Some(s) = set.filter(|_| high - low >= 1.0) {
            rows.push((if s.linger { "Slowest and longest over this side" } else { "Lowest and fastest over this side" }.into(), 0));
        }
        let still = set.is_none() && p.way == Way::Still && tilt < 1.0;
        if still {
            rows.push(("Stands over one place on the equator, as the planet turns".into(), 0));
        } else {
            let (north, south) = o.reach(w, |h| if p.swath > 0.0 { p.sees(h, radius) } else { 0.0 });
            let share = (north.sin() + south.sin()) * 50.0;
            rows.push((if p.swath > 0.0 { format!("Can see {share:.0} % of the ground, {:.0} degrees north to {:.0} south", north.to_degrees(), south.to_degrees()) } else { format!("Passes over the ground up to {tilt:.0} degrees north and south") }, if share > 99.0 { 1 } else { 0 }));
        }
        if p.swath > 0.0 {
            let strip = |h: f64| 2.0 * p.sees(h, radius) * radius;
            rows.push((if high - low < 1.0 { format!("Its strip is {:.0} m wide", strip(low)) } else { format!("Its strip is {:.0} m wide at the low point, {:.0} m at the high one", strip(low), strip(high)) }, 0));
        }
        if p.kind == Does::Survey {
            let least = |h: f64| p.makes_out(h, SEEN_BLOCKS);
            rows.push((if high - low < 1.0 { format!("Makes out ore bodies of {} blocks and up", least(low)) } else { format!("Makes out ore bodies of {} blocks and up at the low point, {} at the high one", least(low), least(high)) }, 0));
        }
        if p.kind == Does::Power {
            // (over the next ten rounds, as the ground turns under it)
            let (c, at) = (w.bodies[i].centre, w.block_centre(g));
            let n = 200;
            let up = (0..n).filter(|k| orbit::height_over(c, at, o.at(w, w.time + *k as f64 / n as f64 * o.period * 10.0)) > LOW).count();
            rows.push((format!("Over the gantry's horizon {} % of the time", up * 100 / n), if up * 2 > n { 1 } else { 2 }));
        }
        rows
    }

    /// What payload `p` is called on its way to body `to`: a probe is named after where it goes.
    fn called(&self, p: &Payload, to: u16) -> String {
        if p.kind == Does::Probe { format!("{} probe", self.world.bodies[to as usize].name) } else { p.name.clone() }
    }

    /// The probe standing on body `i`: what pods come down beside.
    pub(super) fn beacon(&self, i: u16) -> Option<Block> {
        let kept = &self.space.kept;
        kept.probe.filter(|p| p.body == i).or_else(|| kept.probes.get(&i).copied()).filter(|p| !self.world.loaded(i as usize) || named(self.world.block(*p), "luna probe lander"))
    }

    /// The gantry mission control at `b` speaks of: the nearest within `CONTROL_M`.
    fn its_gantry(&self, b: Block) -> Option<Block> {
        let here = self.world.block_centre(b);
        let far = |g: &Block| self.world.block_centre(*g).distance(here);
        self.space.gantries.iter().map(|k| unkey(*k)).filter(|g| g.body == b.body && far(g) < CONTROL_M).min_by(|x, y| far(x).total_cmp(&far(y)))
    }

    /// The gantry at `g` set to fly to body `to`, if a rocket reaches it from there.
    pub(super) fn aim_gantry(&mut self, g: Block, to: u16) {
        let p = orbit::of(Does::Supply);
        if to as usize >= self.world.bodies.len() || self.leg(p, g.body, to).is_none() || self.bound_for(g) == to {
            return;
        }
        self.space.kept.bound.insert(key(g), to);
        // (the route it flew is another one now, and its rocket counts anew)
        for m in [&mut self.space.waited, &mut self.space.count] {
            m.remove(&key(g));
        }
        self.space.routes.remove(&key(g));
        self.space.kept.to_pad.remove(&key(g));
    }

    /// The supply pods of the gantry at `g` go to landing pad `pad`, or to the one with the most room.
    pub(super) fn pick_pad(&mut self, g: Block, pad: Option<Block>) {
        match pad {
            Some(p) if p.body == self.bound_for(g) && self.space.pads.contains(&key(p)) => {
                self.space.kept.to_pad.insert(key(g), p);
            }
            Some(_) => {}
            None => {
                self.space.kept.to_pad.remove(&key(g));
            }
        }
    }

    /// The rockets seen climbing, a tick on: straight up, then leaning the way they go round.
    fn climb(&mut self) {
        let dt = 1.0 / TICK_HZ;
        for mut r in std::mem::take(&mut self.space.rising) {
            r.secs += dt;
            if r.secs >= SEEN_S {
                self.world.rigid.remove(r.body);
                continue;
            }
            let c = self.world.bodies[self.world.nearest(r.from)].centre;
            let up = (r.from - c).normalize();
            let lean = (r.secs - LEAN_AT).max(0.0);
            let (v_up, v_east) = (CLIMB * r.secs, CLIMB * 0.6 * lean);
            let Some(b) = self.world.rigid.get_mut(r.body) else { continue };
            b.pos = r.from + up * (0.5 * CLIMB * r.secs * r.secs) + r.way * (0.3 * CLIMB * lean * lean);
            b.v = up * v_up + r.way * v_east;
            b.rot = (DQuat::from_rotation_arc(up, b.v.normalize_or(up)) * r.rot).normalize();
            (b.w, b.asleep, b.idle) = (DVec3::ZERO, false, 0.0);
            self.space.rising.push(r);
        }
    }

    /// A probe on its way to body `to` that lands in `secs` seconds, as if launched from `gantry` ([draft], a playtest's `/start`); none
    /// when one stands there.
    pub(super) fn send_probe(&mut self, gantry: Block, to: u16, secs: f64) {
        if self.beacon(to).is_none() {
            let lands = self.world.time + secs;
            self.space.kept.flights.push(Flight { kind: Does::Probe, gantry, to, lands, cargo: Vec::new() });
        }
    }

    /// The flights whose time is up come down; one bound for ground not in yet waits for it over there.
    fn land_flights(&mut self, changed: &mut Vec<(Block, u16)>) {
        let now = self.world.time;
        let (due, on): (Vec<Flight>, Vec<Flight>) = std::mem::take(&mut self.space.kept.flights).into_iter().partition(|f| f.lands <= now);
        self.space.kept.flights = on;
        for f in due {
            let i = f.to as usize;
            if !self.world.loaded(i) {
                self.want_body(i);
                self.space.kept.flights.push(f);
                continue;
            }
            if f.kind == Does::Station {
                let line = self.dock(f.gantry);
                self.announce(Notice::told(Tone::Info, "launch", &line));
                continue;
            }
            if f.kind == Does::Fuel {
                let line = self.dock_tanker(f.gantry.body, &f.cargo);
                self.announce(Notice::told(Tone::Info, "launch", &line));
                // (with a landing pad on the ground the rocket and the tanker come home to fly again)
                if let Some(pad) = self.pad_on(f.to, POD + 2) {
                    for i in [Some(orbit::of(Does::Fuel).item), ITEMS.named(orbit::ROCKET)].into_iter().flatten() {
                        self.book(i, 1);
                        if self.fill(pad, Stack::new(i, 1)) > 0 {
                            self.lay(over(pad, 1), vec![Stack::new(i, 1)], (0, 0));
                        }
                    }
                    self.near(pad, "The fuel tanker and its rocket are back on the landing pad");
                }
                continue;
            }
            // a pod bound for a landing pad comes down on it whole: the rocket and the pod are there to fly again
            if let Some(pad) = self.pad_lands(f.gantry, f.to, pad_slots(&f)).filter(|_| f.kind == Does::Supply) {
                let methane = f.cargo.iter().any(is_flown);
                let home = [Some(orbit::of(Does::Supply).item), ITEMS.named(orbit::ROCKET).filter(|_| !methane)].into_iter().flatten().map(|i| Stack::new(i, 1));
                let n = f.cargo.len() - methane as usize;
                let mut rest = Vec::new();
                for s in f.cargo.into_iter().map(|s| if is_flown(&s) { Stack { payload: 0, ..s } } else { s }).chain(home) {
                    self.book(s.item, s.n as i64);
                    let left = self.fill(pad, s);
                    if left > 0 {
                        rest.push(Stack { n: left, ..s });
                    }
                }
                self.lay(over(pad, 1), rest, (0, 0));
                // (a route would fill the chat: only those near hear of it)
                self.near(pad, &format!("A rocket landed on the pad with {n} stacks"));
                continue;
            }
            // home from a probe or the station's lab: into its gantry, or down beside where it stood
            if f.to == f.gantry.body {
                let n = f.cargo.iter().map(|s| s.n as u32).sum::<u32>();
                let what = f.cargo.first().map_or("samples", |_| if f.kind == Does::Lab { "crystals" } else { "samples" });
                let mut over_n = Vec::new();
                for s in f.cargo {
                    self.book(s.item, s.n as i64);
                    let left = if named(self.world.block(f.gantry), "launch gantry") { self.fill_home(f.gantry, s) } else { s.n };
                    if left > 0 {
                        over_n.push(Stack { n: left, ..s });
                    }
                }
                self.lay(over(f.gantry, 1), over_n, (0, 0));
                self.announce(Notice::new(Tone::Good, "launch:capsule", "A capsule is home", format!("It lies at the launch gantry with {n} {what}")));
                continue;
            }
            let beacon = self.beacon(f.to);
            let name = self.world.bodies[i].name.clone();
            // (a pad taken away while a pod was on its way, and no beacon: beside the gantry's own side of that body is as good as any)
            let near = beacon.map_or_else(|| self.landing_site(i), |b| self.world.block_centre(b));
            let Some(at) = self.free_ground(i, near) else {
                self.announce(Notice::new(Tone::Bad, "launch:lost", format!("The {} was lost", self.called(orbit::of(f.kind), f.to)), format!("No level ground by the probe on {name}")));
                continue;
            };
            let m = BLOCKS.id(if f.kind == Does::Probe { "luna probe lander" } else { "landed pod" });
            self.world.set_block(at, m);
            changed.push((at, m));
            if f.kind == Does::Probe {
                // (a second probe is a survey of new ground when the first one stands; the pods keep to the first)
                let kept = &mut self.space.kept;
                if kept.probe.is_none_or(|p| p.body == f.to) && beacon.is_none() {
                    kept.probe = Some(at);
                } else if beacon.is_none() {
                    kept.probes.insert(f.to, at);
                }
                let (ores, cargo) = self.probe_survey(at);
                let p = orbit::of(Does::Probe);
                let secs = self.leg(p, f.to, f.gantry.body).map_or(p.trip, |l| l.0);
                self.space.kept.flights.push(Flight { kind: Does::Probe, gantry: f.gantry, to: f.gantry.body, lands: now + secs, cargo });
                self.announce(Notice::new(Tone::Good, "launch:probe", format!("The {name} probe has landed"), format!("{ores} ores are on the map. Samples home in {}", span(secs))));
            } else {
                // (its rocket is lost with no pad under it)
                let mut held = f.cargo;
                held.retain(|s| !is_flown(s));
                for s in &held {
                    self.book(s.item, s.n as i64);
                }
                self.chests.insert(key(at), held.into_iter().map(Some).chain(std::iter::repeat(None)).take(items::CHEST_SLOTS).collect());
                self.announce(Notice::new(Tone::Good, "launch:pod", format!("A supply pod is on {name}"), if beacon.is_some() { "It stands beside the probe" } else { "" }));
            }
        }
    }

    /// Where a first probe comes down on body `i`: of some places on the side that faces what it circles, that are dry and level, the levellest of those with
    /// the most kinds of the body's ores within its look (`PROBE_M`): what it maps is what its players came for. Where none is level, the levellest.
    pub(super) fn landing_site(&self, i: usize) -> DVec3 {
        let b = &self.world.bodies[i];
        let rough = |d: DVec3| {
            let (e, f) = (d.any_orthonormal_vector(), d.cross(d.any_orthonormal_vector()));
            let h: Vec<f64> = [(0.0, 0.0), (8.0, 0.0), (-8.0, 0.0), (0.0, 8.0), (0.0, -8.0), (24.0, 0.0), (-24.0, 0.0), (0.0, 24.0), (0.0, -24.0)].iter().map(|(x, y)| b.height((d * b.radius + e * *x + f * *y).normalize())).collect();
            h.iter().copied().fold(f64::MIN, f64::max) - h.iter().copied().fold(f64::MAX, f64::min)
        };
        // (a moon's -x looks at its parent: a fifth of the ball round there)
        let k0 = self.space.kept.launched as f64;
        let places = (0..256).map(|k| {
            let (r, a) = (0.8 * ((k as f64 + 0.5) / 256.0).sqrt(), (k as f64 + k0) * 2.399_963);
            DVec3::new(-1.0, r * a.cos(), r * a.sin()).normalize()
        });
        let ores: Vec<(u16, DVec3)> = b.ores.iter().map(|o| (o.kind, o.middle(b).normalize())).collect();
        let kinds = |d: DVec3| {
            // (well within its look)
            let near = (PROBE_M * 0.75 / b.radius).cos();
            ores.iter().filter(|o| o.1.dot(d) > near).map(|o| o.0).collect::<BTreeSet<u16>>().len()
        };
        let dry = |d: DVec3| self.world.fluid_surface(b.centre + d * (b.height(d) + 0.5)).is_none();
        // (none, or its ground too rough, counts as no ore)
        let best = places.filter(|d| dry(*d)).map(|d| (d, rough(d))).map(|(d, r)| (if r <= LEVEL { kinds(d) } else { 0 }, r, d));
        let d = best.min_by(|a, b| (a.1 > LEVEL).cmp(&(b.1 > LEVEL)).then(b.0.cmp(&a.0)).then(a.1.total_cmp(&b.1))).map_or(DVec3::NEG_X, |x| x.2);
        b.stand_point(d)
    }

    /// The nearest free cell on firm ground round `near` on body `i`, two to eight cells off; None where none is.
    pub(super) fn free_ground(&self, i: usize, near: DVec3) -> Option<Block> {
        let c = self.world.bodies[i].centre;
        let up = (near - c).normalize();
        let e = up.any_orthonormal_vector();
        let f = up.cross(e);
        (0..48).find_map(|k| {
            let (r, a) = (2.0 + k as f64 / 8.0, k as f64 * 2.399_963);
            let mut b = self.world.block_at(near + (e * a.cos() + f * a.sin()) * r);
            let solid = |b: Block| BLOCKS.solid(self.world.block(b));
            for _ in 0..12 {
                if solid(b) {
                    b = over(b, 1);
                } else if !solid(over(b, -1)) {
                    b = over(b, -1);
                }
            }
            let clear = [0, 1].iter().all(|h| self.world.block(over(b, *h)) == AIR);
            (self.exists(b) && clear && solid(over(b, -1)) && self.world.fluid_surface(self.world.block_centre(b)).is_none()).then_some(b)
        })
    }

    /// The probe at `at` looks round: the ore bodies near it are told of; how many, and the samples it sends home.
    fn probe_survey(&mut self, at: Block) -> (usize, Vec<Stack>) {
        let i = at.body as usize;
        let b = &self.world.bodies[i];
        let d = (self.world.block_centre(at) - b.centre).normalize();
        let mut near: Vec<(f64, u32, u16)> = b.ores.iter().enumerate().map(|(k, o)| (o.middle(b).normalize().angle_between(d) * b.radius, k as u32, b.ore_of(o))).filter(|o| o.0 < PROBE_M).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        // (the nearest of each ore before a second of any)
        let mut seen = BTreeSet::new();
        let (mut near, more): (Vec<_>, Vec<_>) = near.into_iter().partition(|o| seen.insert(o.2));
        near.extend(more);
        let ground = crate::drills::mined(self.world.block(over(at, -1))).0;
        let mut cargo = vec![Stack::new(ground, 16)];
        let mut n = 0;
        for (_, k, ore) in near.into_iter().take(PROBE_ORES) {
            if self.tell_ore(at.body, k, "luna probe") {
                n += 1;
                let item = crate::drills::mined(ore).0;
                if cargo.len() < 5 && cargo.iter().all(|s| s.item != item) {
                    cargo.push(Stack::new(item, 8));
                }
            }
        }
        (n, cargo)
    }

    /// Ore body `k` of `body` put on everyone's map by `by`, once: read as a hole over its middle would find it. Whether it was.
    pub(super) fn tell_ore(&mut self, body: u16, k: u32, by: &str) -> bool {
        if self.space.kept.told.contains(&(body, k)) {
            return false;
        }
        let b = &self.world.bodies[body as usize];
        let o = &b.ores[k as usize];
        let d = o.middle(b).normalize();
        let at = self.world.block_at(b.centre + d * (b.height(d) + 0.6));
        self.space.kept.told.insert((body, k));
        let f = engine::survey::read(&self.world, at);
        if f.ores.is_empty() || self.findings.iter().any(|o| o.at == at) {
            return false;
        }
        let f = engine::survey::Finding { by: by.into(), ..f };
        self.findings.push(f.clone());
        self.tell_finding(f);
        true
    }

    /// The survey satellites a tick on: the big ore bodies within their swath are put on the map, each body of ore looked for
    /// once a second, a twentieth of them a tick (all at once was up to 25 ms of the tick on a full-size world).
    pub(super) fn survey_pass(&mut self) {
        let t = self.world.time;
        let p = orbit::of(Does::Survey);
        let mut found = Vec::new();
        for s in self.space.kept.sats.iter().filter(|s| s.kind == Does::Survey) {
            let i = s.orbit.body as usize;
            let b = &self.world.bodies[i];
            let rel = s.orbit.at(&self.world, t) - b.centre;
            let (d, high) = (rel.normalize(), rel.length() - b.radius);
            let (far, least) = (p.sees(high, b.radius).cos(), p.makes_out(high, SEEN_BLOCKS));
            let turn = (self.tick % TICK_HZ as u64) as usize;
            for (k, o) in b.ores.iter().enumerate().skip(turn).step_by(TICK_HZ as usize) {
                let big = engine::ore::MINERALS.kinds[o.kind as usize].blocks >= least;
                // (straight over its middle: how high the ground stands there, the dear part, changes nothing)
                if big && b.dir(o.face as usize, o.at.x, o.at.y).dot(d) > far && !self.space.kept.told.contains(&(i as u16, k as u32)) {
                    found.push((i as u16, k as u32));
                }
            }
        }
        for (i, k) in found {
            self.tell_ore(i, k, "survey satellite");
        }
    }

    /// Each rectenna's share of the power satellites that stand over its horizon: one a rectenna, shared alike when there are fewer.
    fn beam_down(&mut self) {
        let t = self.world.time;
        let sats: Vec<(u16, DVec3)> = self.space.kept.sats.iter().filter(|s| s.kind == Does::Power).map(|s| (s.orbit.body, s.orbit.at(&self.world, t))).collect();
        self.space.beams.clear();
        if sats.is_empty() {
            return;
        }
        let seen: Vec<(PileKey, usize)> = self.space.rectennas.iter().map(|&k| {
            let b = unkey(k);
            let (c, p) = (self.world.bodies[b.body as usize].centre, self.world.block_centre(b));
            (k, sats.iter().filter(|s| s.0 == b.body && orbit::height_over(c, p, s.1) > LOW).count())
        }).collect();
        let under = seen.iter().filter(|s| s.1 > 0).count().max(1);
        self.space.beams = seen.into_iter().map(|(k, n)| (k, (n as f64 / under as f64).min(1.0))).collect();
    }

    /// Whether a weather satellite works over body 0: a fall is told to everyone there with its place (`sky_falls`).
    pub(super) fn weather_watch(&self) -> bool {
        self.space.kept.sats.iter().any(|s| s.kind == Does::Weather && s.orbit.body == 0)
    }

    /// Whether a relay satellite works over `body`: what crosses between planets by radio may ask for one there.
    pub(super) fn relayed(&self, body: u16) -> bool {
        self.space.kept.sats.iter().any(|s| s.kind == Does::Relay && s.orbit.body == body)
    }

    /// Whether a power satellite works over `body`, in sight of a rectenna or not.
    pub(super) fn beamed(&self, body: u16) -> bool {
        self.space.kept.sats.iter().any(|s| s.kind == Does::Power && s.orbit.body == body)
    }

    /// The satellites up told to client `i`, or to everyone.
    pub(super) fn tell_satellites(&self, i: Option<usize>) {
        for c in self.clients.iter().enumerate().filter(|c| i.is_none_or(|i| i == c.0)).map(|c| c.1) {
            c.link.send(ToClient::Satellites(self.space.kept.sats.clone()));
        }
    }

    /// Mission control's panel at `b`.
    pub(super) fn control_panel(&self, b: Block) -> Result<Panel, String> {
        if self.elec.share(key(b)) <= 0.0 {
            return Err("Mission control is dark: it needs power by wire.".into());
        }
        let mut sheets = Vec::new();
        // the nearest gantry: what it lacks
        let near = self.its_gantry(b);
        let mut rows = Vec::new();
        if let Some(g) = near {
            let to = self.bound_for(g);
            if let Some((trip, fuel)) = self.leg(orbit::of(Does::Supply), g.body, to) {
                rows.push((format!("Pods and probes fly to {}: {}, {fuel} canisters", self.world.bodies[to as usize].name, span(trip)), 1));
            }
        }
        match near {
            None => rows.push((format!("No launch gantry within {CONTROL_M:.0} m"), 2)),
            Some(g) => match self.ready(g) {
                Ready::Go(p) => {
                    rows.push((format!("{}: ready", p.name), 1));
                    rows.push((p.does.clone(), 0));
                    rows.push(match self.space.count.get(&key(g)) {
                        _ if self.space.kept.paused.contains(&key(g)) => ("Its launches are stopped on the map".into(), 2),
                        Some(n) => (format!("Lift-off in {n} s"), 1),
                        None => match self.space.waited.get(&key(g)) {
                            Some(n) if !self.space.hand.contains(&key(g)) => (format!("Leaves when full, or in {}", span(WAIT_S.saturating_sub(*n) as f64)), 1),
                            _ => ("Close the gantry to launch".into(), 2),
                        },
                    });
                }
                Ready::Lacks(p, lacks) => {
                    if let Some(p) = p {
                        rows.push((format!("Loaded: {}", p.name), 0));
                    }
                    rows.push(("Still needs".into(), 2));
                    rows.extend(lacks.into_iter().map(|l| (format!("  {l}"), 3)));
                }
            },
        }
        sheets.push(Sheet { title: 0, rows });
        if let Some(g) = near {
            sheets.push(Sheet { title: 5, rows: self.orbit_rows(g) });
        }
        let now = self.world.time;
        let kept = &self.space.kept;
        let station = self.outpost(b.body).map(|s| {
            let crew = self.clients.iter().filter(|c| self.in_station(c.phys.pos).is_some_and(|s| s.0)).count();
            (format!("Space station: {} of {} modules, {crew} aboard", s.0.modules, crate::station::MODULES), 1)
        });
        let mut rows: Vec<(String, u8)> = kept
            .sats
            .iter()
            .map(|s| {
                let left = s.until - now;
                let (low, high) = s.orbit.ends(&self.world);
                let path = if high - low < 1.0 { format!("{low:.0} m up") } else { format!("{low:.0} to {high:.0} m up") };
                let day = if left.is_finite() { format!(", {} left", span(left)) } else { String::new() };
                (format!("{}, {path}{day}", orbit::of(s.kind).name), if left < 900.0 { 2 } else { 1 })
            })
            .collect();
        rows.truncate(12);
        if kept.sats.len() > 12 {
            rows.push((format!("and {} more", kept.sats.len() - 12), 0));
        }
        let fuel = self.outpost(b.body).into_iter().flat_map(|s| engine::ship::SHIPS.depot.iter().map(move |d| (&d.engine, s.0.modules))).map(|(e, n)| {
            let kg = kept.fuel.get(e).copied().unwrap_or(0.0);
            (format!("  {}", crate::station::tanks(e, kg, n)), if kg > 0.0 { 1 } else { 0 })
        });
        rows.splice(0..0, station.into_iter().chain(fuel));
        if rows.is_empty() {
            rows.push(("Nothing yet".into(), 0));
        }
        sheets.push(Sheet { title: 1, rows });
        let mut rows: Vec<(String, u8)> = kept.flights.iter().map(|f| (if matches!(f.kind, Does::Fuel | Does::Station) { format!("{} to the space station, docks in {}", orbit::of(f.kind).name, span(f.lands - now)) } else { format!("{} to {}, lands in {}", if f.to == f.gantry.body && f.kind == Does::Probe { "capsule".into() } else { self.called(orbit::of(f.kind), f.to) }, self.world.bodies[f.to as usize].name, span(f.lands - now)) }, 1)).collect();
        rows.truncate(8);
        let pads = |i: usize| self.space.pads.iter().filter(|k| unkey(**k).body as usize == i).count();
        for (i, x) in self.world.bodies.iter().enumerate().filter(|x| pads(x.0) > 0) {
            let room = if self.pad_on(i as u16, POD + 2).is_some() { ("room for a rocket", 1) } else { ("full, or rockets on their way fill it", 2) };
            rows.push((format!("Landing pads on {}: {}, {}", x.name, pads(i), room.0), room.1));
        }
        // the routes, each with its last launch or what holds it up
        for (k, r) in self.space.routes.iter().take(8) {
            let g = unkey(*k);
            let [a, z] = [g.body, self.bound_for(g)].map(|i| &self.world.bodies[i as usize].name);
            rows.push(match self.ready(g) {
                Ready::Lacks(_, why) if r.0 >= 60 => (format!("Route {a} to {z} waits for: {}", why.first().map_or("", |w| w.as_str())), if r.1 { 3 } else { 2 }),
                _ => (format!("Route {a} to {z}: last launch {} ago", span(r.0 as f64)), 1),
            });
        }
        let probes: Vec<&str> = kept.probe.iter().chain(kept.probes.values()).map(|p| self.world.bodies[p.body as usize].name.as_str()).collect();
        rows.push(if probes.is_empty() { ("No probe has landed yet".into(), 2) } else { (format!("Probes stand on {}", probes.join(", ")), 1) });
        sheets.push(Sheet { title: 2, rows });
        if self.weather_watch() {
            sheets.push(Sheet { title: 3, rows: self.space_weather() });
        }
        if near.is_some_and(|g| matches!(self.ready(g), Ready::Lacks(None, _))) {
            sheets.push(Sheet { title: 4, rows: orbit::PAYLOADS.iter().map(|p| (format!("{}: {} propellant canisters", p.name, near.map_or(p.fuel, |g| if matches!(p.way, Way::Polar | Way::Still) { self.course(g, p).2 } else { p.fuel })), 0)).collect() });
        }
        Ok(Panel::Space(sheets))
    }

    /// What a weather satellite foresees: the next meteorite and the next solar storm.
    pub(super) fn space_weather(&self) -> Vec<(String, u8)> {
        let t = self.world.time;
        let mut rows = Vec::new();
        if let Some(per) = engine::meteorites::slot_s(self.world.rows[0].falls, self.world.bodies[0].year) {
            let k = (t.max(0.0) / per) as u64;
            if let Some(f) = (k..k + 3).map(|k| engine::meteorites::fall(self.seed, k, per, 0).t).find(|f| *f > t) {
                rows.push((format!("Next meteorite in {}", span(f - t)), if f - t < 600.0 { 3 } else { 0 }));
            }
        }
        rows.push(match radiation::storm(self.seed, t) {
            radiation::Storm::On(s) => (format!("Solar storm on, {} left", span(s)), 3),
            _ => {
                let next = (0..).map(|k| radiation::storm_start(self.seed, k)).find(|s| *s > t).unwrap_or(t);
                (format!("Next solar storm in {}", span(next - t)), if next - t < 600.0 { 3 } else { 0 })
            }
        });
        rows
    }
}
