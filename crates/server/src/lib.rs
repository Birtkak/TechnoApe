//! The authoritative world (ADR 0006): one `Server` owns the `World`, ticks at `TICK_HZ`, applies the edits
//! players send and tells everyone what changed. Connections arrive on a channel, so the same server runs
//! inside the singleplayer client (an in-memory link) and as the dedicated binary (TCP links).
//!
//! The flight recorder (ADR 0011): with `record`, every join, message and leave goes to a file with its tick,
//! and every second a hash of the state; `replay` runs the file again headless and finds the first checkpoint
//! where the state parts from the recording.
// (prints that outlive their reader)
#[macro_use(eprintln)]
extern crate engine;

pub mod report;
pub mod save;
pub mod soak;
pub mod factory_run;

use engine::net::{local, Link, Player, Recv, ToClient, ToServer, REACH, TICK_HZ};
use engine::blocks::{AIR, BLOCKS};
use engine::boosts::Boosts;
use engine::edit::{self, Shape};
use engine::events::Event;
use engine::items::{self, Holder, Slot, Stack, ITEMS};
use engine::phys::{self, Input};
use engine::liquid::{Col, TILE, U};
use engine::world::{fnv, Block, FxMap, World};
use engine::sky;
use engine::vitals::{self, Vitals};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use save::{Save, Saved};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
mod ahead;
mod lazy;
mod state;
mod tick;
mod commands;
mod piles;
mod chests;
mod wreck;
mod stage;
mod cutter;
mod factory;
mod causes;
mod acidrain;
mod hurricane;
mod alarms;
mod lights;
mod overlay;
mod farm;
mod roles;
mod furnaces;
mod goods;
mod pods;
mod power;
mod shafts;
mod signals;
mod boilers;
mod boosts;
mod pings;
mod pipes;
mod carts;
mod dials;
mod diggers;
mod doing;
mod drills;
mod avatars;
mod remote;
mod away;
mod drones;
mod instruments;
mod oil;
mod cooling;
mod wind;
mod lifts;
mod jupiter;
mod europa;
mod luna;
mod elevator;
mod balloons;
mod dangers;
mod rocks;
mod ships;
mod autopilot;
mod sites;
mod places;
mod airships;
mod liftoff;
mod loader;
mod cargo;
mod chutes;
mod robots;
mod blueprint;
pub(crate) mod rovers;
mod gas;
mod geysers;
mod atmos;
mod skies;
mod fire;
mod tiles;
mod water;
mod melts;
mod launches;
mod leaves;
mod replay;
mod devtools;
mod skyfall;
mod space;
mod station;
mod yard;
mod carried;
mod works;
mod cranes;
mod starts;
mod lightning;
mod vents;
mod finds;
mod floods;
mod voyage;
mod tide;
mod weight;
mod arrival;
mod stores;
mod labels;
mod rules;
mod tally;
mod street;
mod stowed;
pub use replay::*;

/// Hash checkpoints in a recording: one a second.
const CHECK_EVERY: u64 = 20;

/// Flight-recorder record: Join, Msg and Leave carry their tick; Check, the ticks done when its hash was taken.
#[derive(Serialize, Deserialize, Debug)]
pub enum Ev {
    /// How a recording made before bodies were a list started (save version 21 or older): refused, its fields unread
    /// (`postcard::from_bytes` leaves what follows). It and the next hold the numbers of the kinds after them.
    Start21,
    Loaded21,
    Join { tick: u64, id: u32 },
    Msg { tick: u64, id: u32, m: ToServer },
    Leave { tick: u64, id: u32 },
    Check { tick: u64, hash: u64 },
    /// Right after `Loaded`: the herds kept beside the save (ADR 0083, `Herds::to_bytes`).
    Herds(Vec<u8>),
    /// Said generation 1 (ADR 0152), no longer played; holds its number.
    Mantle,
    /// Right after `Start` of a seed world: its `Body::gen`, so replays make the same ground.
    Gen(u8),
    /// The start (0163-n-bodies): every body's columns and baked map's hash in row order, as a save has them.
    Start { bodies: Vec<(i32, Option<u64>)>, seed: i32, dt: f64 },
    /// Right after `Start` when the server began from a save: the save itself, so a replay starts there too.
    Loaded(Save),
    /// First tick, for a server whose far bodies come in on approach (step 6b); else replays load them at once.
    Lazy,
    /// Body `body`'s ground went in at the start of tick `tick` (step 6b): its replay puts it in there too.
    Body { tick: u64, body: u16 },
    /// After `Loaded`, with tails: the whole save as `Save::to_bytes` writes it; the replay starts from that.
    Tails(Vec<u8>),
    /// Roles from tick `tick` (no default admin; each console change): who is admin, and the operators.
    Roles { tick: u64, all: bool, ops: Vec<String> },
    /// First tick (`weather::Land::Ready`): replays land air jobs where `Air` says, not at their due tick.
    AirReady,
    /// The air job handed over before landed at tick `tick` (`Weather::landed`).
    Air { tick: u64 },
    /// Right after `Loaded` and its `Herds`: the bodies' whole air kept beside the save (ADR 0333, `<save>.atmos`).
    Atmos(Vec<u8>),
    /// First tick: water's cap and sim distance (ADR 0468, `Server::water_cap`, `sim_reach`); else all steps.
    Sim { cap: u64, reach: f64 },
    /// First tick, with `AirReady`: the other bodies' air jobs too land where `AirOf` says, not at their due tick.
    AirsReady,
    /// As `Air`, for body `body`'s air (`Server::airs`).
    AirOf { tick: u64, body: u16 },
}

/// Generation from args: `city=1` (`world::CITY`) or `flat=1` (`world::FLAT`), else `gen=` (-1: not), else the newest. Before `world::OLDEST` (ADR 0470) or newer than this build: stops with words.
pub fn gen_arg(gen: i32, flat: i32, city: i32) -> u8 {
    if city != 0 {
        return engine::world::CITY;
    }
    if flat != 0 {
        return engine::world::FLAT;
    }
    let g = if gen >= 0 { gen } else { engine::world::GENERATION as i32 };
    assert!((0..=engine::world::GENERATION as i32).contains(&g), "gen= is {} to {}", engine::world::OLDEST, engine::world::GENERATION);
    engine::world::known_generation(g as u8).unwrap_or_else(|e| panic!("gen={g}: {e}"))
}

pub type ServerLink = Link<ToClient, ToServer>;

/// `Steps` a player may have waiting (ten seconds; a tick held by a slow job takes them all on catch-up, `pace`), and
/// steps it may take in one tick after a late batch.
const QUEUE_MAX: usize = 600;
const CREDIT_MAX: i32 = 12;
/// Waiting steps past which a queue is worked off a step a tick faster than real time (a second's).
const QUEUE_LATE: usize = 60;
/// How far below 0 the credit goes when an edit takes steps ahead of it: a second's, whatever QUEUE_MAX holds.
const EDIT_FLOOR: i32 = 60;

/// Water steps (1/60 s each) a tick may spend, about 7 ms; past it water slows, not the server (ADR 0020).
const WATER_BUDGET: usize = 60_000;
/// Water tiles to a client within this distance (m), nearest first; past it a coarse copy goes out (`send_far`, ADR
/// 0250). 256 m, not 128 (F9 2026-11-26_14-53-31: lava watched from over the cone); cost in docs/perf-debt.md (4 times
/// the tiles sent).
const WATER_RANGE: f64 = 256.0;
/// The awake water nodes a step may step (ADR 0468, `Server::water_cap`): WATER_BUDGET's, so a tick's water stays near
/// its 7 ms however big the flood; the rest wait, the farthest from the players first.
pub const WATER_CAP: usize = WATER_BUDGET;
/// The simulation distance of the water (m, ADR 0468, `Server::sim_reach`): as far as a client is sent it whole.
pub const SIM_REACH: f64 = WATER_RANGE;
const WATER_BYTES: usize = 16 * 1024;
/// How often (ticks: 5 s) stored water past WATER_RANGE goes to a client as a coarse copy (`ToClient::FarWater`).
const FAR_TICKS: u64 = 100;
/// A held tile goes back to its coarse copy past this many WATER_RANGEs (no swapping at an edge).
const FAR_EVICT: f64 = 1.25;
/// At most this many bytes of coarse copies a client a round; the rest waits for the next.
const FAR_BYTES: usize = 64 * 1024;
/// The wind sea (ADR 0255) steps every this many ticks (a second), and goes to a client within WAVE_RANGE (m) in the
/// rounds of FAR_TICKS, half a round after the far water's, at most WAVE_BYTES a round, nearest first.
const WAVE_TICKS: u64 = 20;
/// A step's job lands this many ticks after it went out, or as soon as it is done after that.
const WAVE_LAG: u64 = 5;
const WAVE_RANGE: f64 = 2048.0;
const WAVE_BYTES: usize = 64 * 1024;
/// Wind sea's rest state, laid at start: WAVE_SPIN steps of WAVE_SPIN_S of wind (12 h, three growth times of a 10 m/s
/// wind on Terra); short steps: an hour moves the sea at most 8 cells (`waves::SUBSTEPS`).
const WAVE_SPIN: usize = 144;
const WAVE_SPIN_S: f64 = 300.0;
/// Rest state laid on a worker (2.5 s for the 4 km planet's 30,000 sea cells; 10 s and 25 s for 4 and 8 km), taken back
/// after this many ticks plus one per WAVE_SPIN_CELLS cells, or at the first wave step after; never waited for.
const WAVE_SPIN_LAG: u64 = 100;
const WAVE_SPIN_CELLS: u64 = 300;
/// One body's wind sea (ADR 0255): its field (None while its rest state is laid), air column per cell, gases (air
/// density), world time stepped to (NaN: not yet), and the job out with it (`step_waves`).
pub struct Sea {
    pub body: usize,
    pub waves: Option<engine::waves::Waves>,
    cols: std::sync::Arc<Vec<usize>>,
    gases: engine::bodies::Gases,
    t: f64,
    job: Option<SeaJob>,
}
/// A wind sea out on a worker: it lands on the first tick from `due` it is done by, standing at world time `to` (its
/// rest state's NaN: the time it lands).
struct SeaJob {
    work: std::thread::JoinHandle<engine::waves::Waves>,
    due: u64,
    to: f64,
}

/// The time a tick may spend making far copies (`build_far`, ms; about 0.2 ms a tile with a third of it wet, play build):
/// a big far flood's copies are made over a few seconds, not in one tick.
const FAR_BUILD_MS: f64 = 2.0;

/// Cells in one `ToClient::Edits`: about 1 MB, far under the TCP frame limit (16 MB, about 1.7 M cells).
const EDITS_PART: usize = 100_000;

/// Messages taken from one client in one tick; the rest wait for the next, so no client keeps a tick from
/// ending. (A walking client sends a few a tick; a map request or a burst of edits catches up in a few ticks.)
const MSGS_PER_TICK: usize = 64;

/// A client nothing was taken from for this many ticks (5 s; a playing client sends its steps every tick) is
/// taken for a ghost when a `Hello` of its name comes: the new connection takes the player over.
const GHOST_TICKS: u64 = 100;

/// How far /goto sun stands from the sun's centre, in sun radii: it fills about 23 degrees.
const SUN_VIEW: f64 = 5.0;
/// Sunlight over this, W/m2, on a body without air: /goto lands in its early morning, not under a high sun (Mercury's 9,100;
/// Luna's 1,361).
const HOT_SUN: f64 = 4000.0;

/// The longest chat line the server takes, in characters.
const CHAT_MAX: usize = 256;
/// The fastest time warp: a day (`sky::DAY`) in 0.18 s, the year of real gravity's sky (334 days) in about a minute.
const MAX_WARP: u64 = 10_000;

/// The cell of WATER_RANGE a water tile's centre (or a client) is in.
fn cell(at: DVec3) -> glam::IVec3 {
    (at / WATER_RANGE).floor().as_ivec3()
}

/// The water tiles a client at `me` lacks (it has `have`), within WATER_RANGE, nearest first. Every tile in
/// range lies in the 27 cells around the client's, as a cell is WATER_RANGE wide.
fn wanted(tiles: &FxMap<Col, (u64, DVec3)>, near: &FxMap<glam::IVec3, Vec<Col>>, me: DVec3, have: &FxMap<Col, u64>) -> Vec<(u64, Col)> {
    let c = cell(me);
    let cells = (-1..=1).flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| c + glam::IVec3::new(x, y, z))));
    let mut want: Vec<(u64, Col)> = cells
        .filter_map(|k| near.get(&k))
        .flatten()
        .map(|t| (t, &tiles[t]))
        .filter(|(t, (v, _))| have.get(t).is_none_or(|s| s < v))
        .map(|(t, (_, at))| ((at.distance(me) * 16.0) as u64, *t))
        .filter(|(d, _)| (*d as f64) < WATER_RANGE * 16.0)
        .collect();
    want.sort_unstable();
    want
}

/// The looks of this build (build.rs).
const BUILT_LOOKS: &[&str] = include!(concat!(env!("OUT_DIR"), "/looks.rs"));

/// The looks there are (ADR 0212): the stems of `dir`'s `ape *.toml`, sorted; without the folder, or with none
/// in it, the build's own (the home server's image holds no `data/`: the review of ADR 0212).
fn looks_listed(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".toml").filter(|n| n.starts_with(engine::net::LOOKS)).map(String::from))
        .collect();
    v.sort();
    if v.is_empty() {
        return BUILT_LOOKS.iter().map(|n| n.to_string()).collect();
    }
    v
}

impl Client {
    /// A card on this player's screen (`engine::notice`); the chat is for what players type and the answers to commands.
    pub(crate) fn tell(&self, n: engine::notice::Notice) {
        self.link.send(ToClient::Notice(n));
    }

    /// Whether it asked for something dear less than `ticks` ago; if not, it does now. A hand is never this fast, a changed client can be.
    fn busy(&mut self, now: u64, ticks: u64) -> bool {
        let busy = now < self.busy_to;
        if !busy {
            self.busy_to = now + ticks;
        }
        busy
    }
}

/// What a save keeps of a connected player; of one who works through a player drone, of that drone (their body lies in `Server::absent`).
fn saved(c: &Client) -> Saved {
    if let Some(a) = &c.avatar {
        return avatars::kept(c, a);
    }
    Saved { name: c.player.name.clone(), pos: c.aboard.or(c.seat.map(|s| s.1)).filter(|p| p.is_finite()).unwrap_or(c.phys.pos).to_array(), fwd: c.phys.fwd.as_vec3().to_array(), creative: c.creative, slots: c.slots.clone(), water: c.water, vitals: c.vitals.clone(), marks: c.marks.clone(), journal: engine::journal::JOURNAL.saved(&c.journal) }
}

/// What a player's body has taken in: its breath, its warmth and its dose.
pub type TakenIn = (vitals::Breath, vitals::Core, engine::radiation::Dose);

/// That of a connected player; of one who works through a player drone, their own body's.
fn taken_in(c: &Client) -> TakenIn {
    c.avatar.as_ref().map_or((c.breath, c.core, c.dose), |a| a.taken_in())
}

/// `saved` in `world`: a spectator (not saved, ADR 0202) is kept where leaving the mode puts it (`landing`).
fn saved_in(c: &Client, world: &World) -> Saved {
    let mut s = saved(c);
    if c.spectator {
        s.pos = landing(c, world).to_array();
    }
    s
}

/// Where a spectator stands on leaving the mode (ADR 0202): its column's open ground (`phys::open_ground`: not in a
/// cave, air or lava); over gas, in space or lava: where it went in, else there.
fn landing(c: &Client, world: &World) -> DVec3 {
    phys::open_ground(world, c.phys.pos).or_else(|| phys::open_ground(world, c.entered)).unwrap_or(c.entered)
}

/// A pile's cell as a key that sorts (by body, face, column, layer: the piles' fixed order, items.md).
type PileKey = (u16, u8, i32, i32, i32);
fn key(b: Block) -> PileKey {
    (b.body, b.face, b.pos.x, b.pos.y, b.pos.z)
}
/// A roll of cell b at tick `now` (a ripe crop's yield, simple farming): the same on every run of the same ticks.
fn cell_hash(b: Block, now: u64) -> u64 {
    engine::farm::hash(0x41e1d, b, now)
}
fn unkey(k: PileKey) -> Block {
    Block { body: k.0, face: k.1, pos: glam::IVec3::new(k.2, k.3, k.4) }
}

/// Air-cell pile (ADR 0074): `items::PILE_SLOTS` slots, its thrower and the tick before which it can't retake them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Pile {
    pub slots: Vec<Slot>,
    pub wait: (u32, u64),
}

/// A pile is picked up by a player whose feet are within this of its cell's middle (m), checked every tick.
const PICK: f64 = 1.5;
/// Points a falling rock takes from the head it falls through (ADR 0094).
const ROCK_HIT: u8 = 4;
/// A pile can be opened from this far (m).
const PILE_REACH: f64 = items::PILE_REACH;
/// Throw distance (m), retake wait (ticks, 2 s); hand speed (m/s) added to the thrower's (ADR 0341).
const THROW_SPEED: f64 = 5.0;
const THROW_UP: f64 = 2.0;
/// Stacks let go at once are spread this far apart, m (in rows of three, three rows a layer).
const SPREAD: f64 = 0.3;
const THROW_WAIT: u64 = 40;
/// World drops wait this many ticks (a second; 2026-12-12) before anyone takes them; thrower: THROW_WAIT.
const DROP_WAIT: u64 = 20;

/// Whether a stack's `wait` still keeps it from player `id`: (0, until) keeps it from everyone, (thrower, until) from the
/// thrower, and from the others till it has lain DROP_WAIT.
fn waits(wait: (u32, u64), id: u32, tick: u64) -> bool {
    tick + if wait.0 == 0 || wait.0 == id { 0 } else { THROW_WAIT - DROP_WAIT } < wait.1
}
/// The most /give hands out at once: 36 stacks.
const GIVE_MAX: u32 = 36 * items::STACK as u32;

struct Client {
    link: ServerLink,
    player: Player,
    phys: phys::Player,
    /// Walking input; `None` while the player flies with `Move` or walks by `Steps`.
    input: Option<Input>,
    /// `Steps` not taken yet, by number; the number of the last one taken; how many steps it may take now.
    queue: VecDeque<(u32, Input)>,
    acked: u32,
    /// Whether it was told what is on its way down (`pods`): once its own world stands, at its first word on where it is.
    falls_told: bool,
    credit: i32,
    /// Creative counts nothing; survival digs into piles and places from its slots (ADR 0014, 0074).
    creative: bool,
    /// Spectator mode (ADR 0202, `/playmode spectator`): flies through all (`phys::ghost`), takes no harm, acts on
    /// nothing, not sent to other clients. Not saved: saves keep where leaving would put the player (`saved_in`).
    spectator: bool,
    /// The tick this client last marked a finding mined out (ADR 0478: once a second at most).
    marked: Option<u64>,
    /// Where it went into spectator mode: where it lands if its own column has no ground to stand on (`landing`).
    entered: DVec3,
    /// The dev telescope's watch point (`ToServer::Watch`): counted only in creative or spectator (`Client::near`).
    watch: Option<DVec3>,
    /// The camera drone it flies ([draft], `drones`): a watch point too, in any mode. Not saved.
    drone: Option<drones::Flown>,
    /// At a drone while the ship its body is in is on its way ([draft], `remote`).
    remote: Option<remote::Remote>,
    /// The player drone it works through ([draft], `avatars`): this client is then the drone, its own body kept in `Server::absent`.
    avatar: Option<avatars::Worn>,
    /// The cable cell it looks at (`ToServer::Look`, ADR 0443), and the reading it was last sent of it (`ToClient::Cable`).
    look: Option<Block>,
    /// The pole line it looks at ([draft], `ToServer::LookSpan`): its look is then the first pole, read as that span.
    look_span: Option<(Block, Block)>,
    told_cable: Option<(f32, f32, f32, u8, f32)>,
    /// A machine's reading it was last sent of its look (`ToClient::Gauge`, [draft]).
    told_gauge: Option<engine::cooling::Gauge>,
    /// Why the machine it looks at stands still, as last sent (`ToClient::Needs`).
    told_needs: Option<(engine::factory::Why, u16)>,
    /// The same of a chest: what it holds.
    told_inside: Option<engine::stores::Inside>,
    /// The overlays it has on ([draft], `overlay`).
    shown: overlay::Shown,
    /// The screen whose panel it has open ([draft], `ToClient::Screen`).
    screen: Option<Block>,
    /// The factory overview it has open (ADR 0592, `ToServer::Factory`): on which body, None the nearest, and the item its graph is of; and the tick it was last told.
    factory: Option<(Option<u16>, Option<u16>)>,
    factory_told: u64,
    /// The same of the launches (`launches`), and the gantry looked at.
    launches: Option<Option<Block>>,
    launches_told: u64,
    launches_due: bool,
    /// The switch whose page it last opened ([draft], `signals`), and what it was told of it.
    signal: Option<(Block, Option<engine::signal::Told>)>,
    /// The body whose air its map shows (`ToServer::FarSky`), and the world time of the air it was last sent.
    far_sky: Option<usize>,
    far_told: Option<f64>,
    /// Its slots (`items::SLOTS`): the hotbar, the worn pack, the rows the pack opens, the crafting grid's cells.
    slots: Vec<Slot>,
    /// The piles it put down (`Server::put_down`) and still stands at: not taken back until it has stepped away.
    laid: Vec<u32>,
    /// A survival break of a rigid body's block begun (`Server::body_edit`): the body, its cell, the clock then.
    body_dig: Option<(u32, glam::IVec3, f64)>,
    /// The upgrades it made for itself, as last told to it (None: not yet), and the uses its tools were put to, for those that cost none (`boosts`).
    boosts: Option<Boosts>,
    uses: u32,
    /// Workbench opened (`ToServer::Use`, ADR 0140): its 3 x 3 counts within `items::BENCH_REACH` (`Server::at_bench`).
    bench: Option<Block>,
    /// Furnace it opened (`ToServer::Use`, ADR 0141) within `BENCH_REACH`, and as last sent (`ToClient::Furnace`).
    furnace: Option<Block>,
    sent_furnace: Option<engine::furnace::Furnace>,
    /// Chest whose window it opened, within `BENCH_REACH`, and its slots as last sent (`ToClient::Chest`).
    chest: Option<Block>,
    sent_chest: Option<Vec<Slot>>,
    /// The chests others have open, as last told (`ToClient::Lids`).
    sent_lids: Vec<Block>,
    /// What it was last told of how that holder does (`ToClient::Doing`).
    sent_doing: (String, String),
    /// The BlockCutter whose window it opened (ADR 0420), while within `BENCH_REACH` (`Server::at_cutter`).
    cutter: Option<Block>,
    /// The tick a message was last taken from it (`GHOST_TICKS`); a tick count, so a replay judges the same.
    heard: u64,
    /// The maps sent to it (`ToServer::Map`), by hash: each goes once a connection.
    maps: Vec<u64>,
    /// Creative's bucket pours and scoops (`/fluid`, a kind of `data/fluids.toml`); survival's holds water.
    fluid: u8,
    /// The water in its bucket, in units (`liquid::U` is a full bucket).
    water: u32,
    /// The version of each water tile this client has (`Server::tiles`).
    tiles: FxMap<Col, u64>,
    /// The version of each water tile whose coarse copy this client was last sent (`send_far`).
    far: FxMap<Col, u64>,
    /// The wind sea's cells as this client was last told them, by body and cell (`send_waves`).
    waves: FxMap<(u16, u32), [u8; 3]>,
    /// The answers to this tick's edits, sent after its `Edits`.
    done: Vec<(u32, bool)>,
    /// The inventory changed this tick (or the player just joined).
    inv_dirty: bool,
    /// Health and hunger (ADR 0040); the motion the last physics step ended with, for the next one's impact;
    /// what the client was last told of them.
    vitals: Vitals,
    was: DVec3,
    /// The part of a point its armour kept off the last blows (`items::armoured`).
    kept: f64,
    /// The breath (draft breath: buried, under water, above the air; not saved: a load starts it anew, ADR 0079).
    breath: vitals::Breath,
    /// The air's harms' clocks (ADR 0334; not saved).
    air: vitals::AirClock,
    /// The core body temperature (ADR 0296; not saved, as the breath) and the felt temperature at the eye that
    /// moves it, worked out every `net::AIR_EVERY` ticks from the set of rays `rays` marched a few a tick.
    core: vitals::Core,
    felt: Option<f64>,
    rays: engine::world::Rays,
    /// Units of the ice it carries gone to vapour in the sun of a body without air, short of a block (not saved).
    sublimed: f64,
    /// Radiation (`radiation`; not saved): dose; shares of cosmic rays and storm reaching the eye through blocks
    /// (`shade`) and air and field (`sky`), worked out each second; rate, mSv/s, every tick; last told (tenths).
    dose: engine::radiation::Dose,
    /// What the reactors at work near it add to its dose, mSv a second, at its last look ([draft]).
    glow: f64,
    shade: [f64; 2],
    sky: [f64; 2],
    /// Aboard a ship in flight (ADR 0610, `dangers`): `shade` is what the ship leaves, and it counts in its own air too.
    in_hull: bool,
    rad_rate: f64,
    /// The block of a lava sea's fresh crust it stands on and the ticks since it came to it (`thin_crust`).
    crust: Option<(Block, u32)>,
    /// The vent whose area it is in, by body and vent (`run_vents`): told as it comes in.
    vent: Option<(usize, usize)>,
    /// The home's craters it was told erupt (`tell_volcanoes`): told of each again as it is quiet.
    volcanoes: Vec<usize>,
    /// The world and what it was told of the acid rain there (`acid_rain`): 0 nothing or over, 1 it rains, 2 it comes.
    acid: (usize, u32),
    /// What it was told of a hurricane where it is (`hurricanes`): 0 nothing or past, 1 it comes, 2 it blows.
    gale: u8,
    /// The valley that floods on whose ground it is, by body and valley (`run_floods`): told as it comes in.
    valley: Option<(usize, usize)>,
    sent_rad: Option<(u32, u32, Option<(bool, u32)>)>,
    /// What a giant's radiation belts give in the open where the player is, mSv a second (`radiation::belts`, once a second), and whether they
    /// were told of them.
    belt: f64,
    in_belt: bool,
    /// Steps the feet have been in the liquid metal sea since it last took a point (not saved).
    burn: u32,
    /// Its death mark and sleeping place (draft death's cost), saved; what its client was last told of them.
    marks: save::Marks,
    sent_marks: (Option<Block>, Option<Block>),
    sent: Option<((u8, u8), u8, bool, i16)>,
    /// The survival dig it holds (ADR 0034), on the server's clock.
    hold: edit::Hold,
    /// The animals as this client was last told of them (ADR 0083).
    animals: FxMap<u32, engine::net::Animal>,
    /// The hotbar slot in hand (`ToServer::Hand`, ADR 0110).
    hand: u8,
    /// The item in hand as the roster last told everyone (ADR 0117): a change sends the roster at once.
    sent_hand: (u16, [u16; 5], u16),
    /// Its jetpack pushed since the last `Event::Jet` (ADR 0402).
    jetted: bool,
    /// Its grapple gun's hook (ADR 0402): the block it holds, the changes told that wait for their step (`ToServer::Hook`), and the
    /// block held since the last `Event::Hook`.
    hook: Option<Block>,
    hooks: VecDeque<(u32, Option<Block>)>,
    hooked: Option<Block>,
    /// The tick of its last prospecting strike that was answered (ADR 0138).
    prospected: Option<u64>,
    /// The tick of its last hit on an animal (ADR 0211).
    hit_at: Option<u64>,
    /// Its journal (ADR 0150): a state per entry of `JOURNAL`, known once it did it itself (the ticks, ADR 0405: saved, not
    /// hashed); what its client was last told of everybody's together (`Server::pages`; None: nothing yet).
    journal: Vec<engine::journal::State>,
    told: Option<Vec<engine::journal::State>>,
    /// Counts its digs, places, counted strikes, takes and bucket uses (ADR 0212, `Mover::swing`), wrapping.
    swing: u8,
    /// The input of its last physics step, as taken (flight and sprint gated): its `Mover::state`.
    last: Input,
    /// What its body does for others to see (`ToServer::Gesture`). Not saved.
    gesture: u8,
    /// The ticks of its last ping and of the last thing it shared (`pings`).
    pinged: Option<u64>,
    shared: Option<u64>,
    /// Seated on a chair (ADR 0216): its feet on the seat and where it stands up (`phys::sit`);
    /// what its client was last told. Not saved: a load stands.
    seat: Option<(DVec3, DVec3)>,
    sent_seat: Option<(DVec3, DVec3)>,
    /// The pole a line is being strung from with the line coil ([draft]). Not saved.
    strung: Option<Block>,
    /// Its seat is a cart's (ADR 0402), which moves it.
    rides: bool,
    /// The seat or bed of a ship in flight it is in (`voyage`), and the star telescope aboard it holds on the world ahead.
    berth: Option<voyage::Lies>,
    gazes: Option<voyage::Gazes>,
    /// In a space elevator's cabin ([draft], `elevator`), shut and heated: where it got in, and is saved. Not saved itself.
    aboard: Option<DVec3>,
    /// Where it stood last tick, from the middle of the body it stood on; None while it is not on foot (`tally`).
    trod: Option<(usize, DVec3)>,
    /// Whether it is where a station or a capsule keeps air, warmth and the sun's rays right ([draft], `station`).
    aired: bool,
    /// Told that the water is near what its suit holds (`engine::depths`).
    pressed: bool,
    /// What it was last told of its body (`vitals::Unwell`). Not saved.
    unwell: vitals::Unwell,
    /// Until this tick a second press gets out of a craft too deep for the suit (`rovers`).
    leaps: u64,
    /// Sinking in a gas planet's air: the last deck of cloud it was told of, and whether its suit creaks (`tick::deeper`).
    deep: Option<(usize, Option<usize>, bool)>,
    /// The tick it last used a cockpit on the ground or a fuel tank ([draft], `ships`): walking a hull is work, so twice a second at most.
    helm_used: u64,
    /// The tick this player was last told why a fire did not catch (`kindle`): the button repeats while it is held.
    fire_said: u64,
    /// The plane this player builds on both sides of (ADR 0614, `mirror`; not saved).
    mirror: Option<engine::mirror::Mirror>,
    /// The landing place it was last told its ship comes down on, and when it may ask what the way to one takes again (`sites`; neither saved).
    site_told: Option<(u16, DVec3)>,
    site_asked: u64,
    /// The place on the world ahead its ship scans, and those it has scanned (`ahead`; neither saved).
    scan: Option<ahead::Scan>,
    scanned: Vec<(u16, DVec3)>,
    /// The tick before which it is not heard again on what costs the server a look round (`busy`).
    busy_to: u64,
    /// The tick before which it does not put its pack away again (`stash`): its own, or a list asked for would swallow the press.
    stash_to: u64,
    /// What lies in its bin (`Holder::Bin`), and what it was last told of that. Not saved.
    bin: Slot,
    bin_told: Option<Slot>,
    /// A dev tool's beam while its use button is held (`ToServer::Beam`, `devtools`). Not saved.
    beam: Option<devtools::Beam>,
    /// The other players' beams it was last told (`ToClient::Beams`) and the tick it was. Not saved.
    beams_sent: (Vec<engine::net::Beam>, u64),
    /// It was last told some cells the heat gun warmed (`ToClient::DevHot`). Not saved.
    dev_hot_sent: bool,
}

impl Client {
    /// Its watch point when it counts: the camera drone it flies, or the dev telescope's, in creative or spectator only
    /// (`ToServer::Watch`).
    fn watching(&self) -> Option<DVec3> {
        self.drone.map(|d| d.pos).or(self.watch.filter(|_| self.creative || self.spectator))
    }

    /// Where the world round it runs (the water, the near gas, the snow): its feet, and the camera drone it flies.
    fn stands(&self) -> impl Iterator<Item = DVec3> {
        std::iter::once(self.phys.pos).chain(self.drone.map(|d| d.pos))
    }

    /// Whether `p` is within `r` of the player, or of its watch point (bugs/2026-11-29_15-30-09).
    fn near(&self, p: DVec3, r: f64) -> bool {
        p.distance(self.phys.pos) <= r || self.watching().is_some_and(|w| p.distance(w) <= r)
    }

    /// The tool in hand, in survival (ADR 0110).
    fn tool(&self) -> Option<&'static items::Tool> {
        items::tool_at(&self.slots, self.hand as usize).filter(|_| !self.creative)
    }
}

use engine::edit::DIG_LAG_S;
/// And a share of the dig's time: the server's clock drops the time of a late tick, the client's does not.
const DIG_LAG_SHARE: f32 = 0.05;

pub struct Server {
    pub world: World,
    seed: i32,
    accept: Receiver<ServerLink>,
    clients: Vec<Client>,
    next_id: u32,
    pub tick: u64,
    /// The folder of data files a command reads (`/structure`): `data` beside the server.
    pub data: String,
    /// The world's age when this server started (from its save): the sky's clock runs on from it.
    tick0: u64,
    /// The solar storms' phase at the last tick (`radiation::storm`: 0 calm, 1 warned, 2 on): a change is said.
    storm_phase: Option<u8>,
    /// Each body's dust storm's phase at the last tick (`duststorm::at`: 0 calm, 1 on, 2 warned): a change is said.
    dust_phase: HashMap<usize, u32>,
    /// The acid rain's state (`acidrain`).
    acid: acidrain::Acid,
    /// Each vent's eruption and its phase when last looked at, by body and vent (`run_vents`).
    vent_phase: HashMap<(usize, usize), (u64, engine::vents::Phase)>,
    /// Each valley's flood and its phase, the same way (`run_floods`).
    flood_phase: HashMap<(usize, usize), (u64, engine::floods::Phase)>,
    /// The players who want to sleep (`/sleep`), by id: the hours they agree to, and whether they asked for them lying on a bed or said yes to
    /// another's. The fewest hours asked for count (`Server::count_sleep`).
    sleep_vote: Vec<(u32, u32, bool)>,
    /// A sleep agreed: the clock's tick it ends at, the hours, and the warp to go back to (`/sleep`, a time warp).
    sleeping: Option<(u64, u32, u64)>,
    /// The time warp (/timewarp): world ticks per tick, 1 is real time. A restart is back at 1.
    /// shortcut: only the clock runs faster, not the physics, so a player leaving a body's frame under warp
    /// keeps its real-time velocity; physics steps under warp when ships fly orbits.
    warp: u64,
    /// Seconds per tick, for the physics; `run` sets it from its rate.
    pub dt: f64,
    /// Time the physics has not stepped through yet (less than one `phys::DT`).
    debt: f64,
    rec: Option<BufWriter<std::fs::File>>,
    /// Players who left (or a save remembers), by name, waiting for a `Hello` with that name.
    absent: BTreeMap<String, Saved>,
    /// What an absent player's body had taken in, by name (`Save::taken`).
    taken_in: BTreeMap<String, TakenIn>,
    /// The journal of all who play this world, here or away, put together: what one has done is done for everybody ([draft]). Worked out of each one's
    /// own, which alone are saved; empty: not yet, or to be worked out anew (`share_pages`).
    pages: Vec<engine::journal::State>,
    /// The save this server began from, until the recorder has logged it.
    loaded: Option<Save>,
    /// Where and how often (in ticks) to save; the write runs on its own thread.
    pub autosave: Option<(std::path::PathBuf, u64)>,
    /// Roles (lane C, the developer's call): every player an admin (singleplayer's server, the tests), or only the
    /// operators in `ops` (a dedicated server: the console's `op <name>`, kept beside the save as `<save>.ops`).
    pub admin_all: bool,
    pub(crate) ops: BTreeSet<String>,
    /// The autosave thread still writing, if any: the next save waits for it, as both write one temp file.
    /// Whether it wrote the save whole (a failed one makes the next write every region).
    saving: Option<std::thread::JoinHandle<bool>>,
    /// The region save on disk (ADR 0466, `save::Regions`): its path, the number of the last save and the save that
    /// wrote each region's file. None until the first save of this run, and after a failed one.
    regions: Option<(std::path::PathBuf, u64, BTreeMap<save::Region, u64>)>,
    /// Water creative put in and took out, in units: what flowing never changes (`water_ledger`).
    made: i64,
    removed: i64,
    /// The start of the icequake whose closing holes players were told of (`europa`).
    sealed: f64,
    /// Fluid poured from a bucket that is still falling (bug 2026-12-09: it was on the ground at once): the tick it
    /// lands, the cell poured into, its units and kind. Water in the air is booked as `removed` until it lands.
    /// shortcut: a save or a stop while it falls loses it (booked, so the ledger holds); kept in the save if that is felt
    pub(crate) pours: Vec<(u64, Block, i64, u8)>,
    /// Water steps skipped to keep to WATER_BUDGET, and bytes of water sent, since the start.
    pub water_skipped: u64,
    pub water_bytes: u64,
    /// Every water tile that ever changed: the tick it last changed (its version) and its centre.
    tiles: FxMap<Col, (u64, DVec3)>,
    /// Far tiles' coarse copies (`send_far`) by the version they were made of, and their bytes on the wire: made once
    /// for every client.
    far_built: FxMap<Col, (u64, Vec<(u8, f32, u8)>, usize)>,
    /// Tiles a client is due a copy of that is not made yet, in the order they fell due (nearest a client first):
    /// `build_far` makes them a few a tick from the front; a tile is in it once.
    far_queue: VecDeque<Col>,
    far_queued: FxMap<Col, ()>,
    /// The same tiles by the WATER_RANGE cell their centre is in: a client looks only at the 27 cells around its own.
    /// shortcut: both only grow (a few dozen bytes a tile); forget tiles back to generated water if memory shows it.
    near: FxMap<glam::IVec3, Vec<Col>>,
    /// When set, `run` adds every tick's length in ms (ADR 0025, S: the benchmark line's tick numbers).
    pub tick_ms: Option<std::sync::Arc<std::sync::Mutex<Vec<f32>>>>,
    /// `run`'s tick is watched (the freeze watchdog, ADR 0467): this many seconds late writes bugs/<UTC time>-freeze/ (0: not watched).
    pub watchdog_s: f64,
    /// The last ticks over SLOW_MS with their parts (tick, parts), at most SLOW_KEEP (not saved).
    pub slow: VecDeque<(u64, Lap)>,
    /// TICK_LAPS=1: every tick's parts summed (`Laps`), printed when the server is dropped.
    pub laps: Option<Laps>,
    /// The thread that packs and sends the baked maps players ask for (`lazy::map_post`), started at the first.
    map_post: Option<std::sync::mpsc::Sender<lazy::MapFor>>,
    /// The live air grid (W3), on a planet whose map keeps a climate.
    pub weather: Option<engine::weather::Weather>,
    /// The live air of the other bodies players are on (`skies`), by body.
    pub airs: Vec<(usize, engine::weather::Weather)>,
    /// The airs run for the maps that show them alone (`skies::Shown`).
    pub(crate) shown_airs: skies::Shown,
    /// The tick never waits for the air's job: it lands on the first tick it is back by (`weather::Land::Ready`),
    /// recorded (`Ev::Air`). Set by the running loops; a test's server lands it at its due tick, waiting.
    pub air_ready: bool,
    /// A replay's: the other bodies' air jobs land at the recording's ticks (`Ev::AirOf`).
    airs_told: bool,
    /// An autosave due and not yet taken (put off while the air's job is out, `air_ready`).
    save_owed: bool,
    /// Wind sea of each body with seas or lakes under air (ADR 0255; `water::seas`). shortcut: not saved.
    pub seas: Vec<Sea>,
    /// A round of the wind sea's sending is due (`waves_round`).
    waves_owed: bool,
    /// The air's ledger plus the rain it handed the rivers when this server started (`air_ledger`).
    air0: i128,
    /// Each ore body's blocks as generated: the ledger's opening (`ore_ledger`).
    pub ore_open: Vec<i64>,
    /// The animals (ADR 0083): what the seed makes near players and the kept delta of met sites.
    pub herds: engine::herds::Herds,
    /// The worker that looks at the data files (`watch_defs`), once `live_data` had it started.
    defs: Option<state::Watch>,
    /// Whether `data/` is watched (`watch_defs`): the game's servers; never a soak, a replay or a test, which
    /// run on the build's rows whatever lies beside them.
    pub live_data: bool,
    /// No water moves (client's `flow=0`), so a fixed view's shore is the same however long its load took; rain's
    /// runoff, freezing and eruptions still run. Not saved or recorded.
    pub still_water: bool,
    /// Water's work budget and sim distance (ADR 0468, `World::step_water_near`): at most `water_cap` awake nodes a
    /// step; water over `sim_reach` m from every player sleeps. usize::MAX and infinity: none (`Ev::Sim`).
    pub water_cap: usize,
    pub sim_reach: f64,
    /// The herds read beside a save (`read_herds`), until the recorder has logged them.
    herds_loaded: Option<Vec<u8>>,
    /// The bodies' air read beside the save, recorded once (`Ev::Atmos`).
    atmos_loaded: Option<Vec<u8>>,
    /// Loose blocks awake to fall or slide (ADR 0079).
    pub falls: engine::fall::Falls,
    /// Meteoroids in flight (ADR 0230, 0343): each flies by gravity every tick and strikes what its path meets;
    /// with the cell and tick it was foreseen to strike at (its crater's worker dig is keyed by them).
    /// shortcut: not saved; one on its way when the server stops never lands.
    pub meteors: Vec<(Block, engine::impact::Meteoroid, u64)>,
    /// The shelter one wakes in on a melted planet (`wake_point`), by its melt's hour: its room, its stair's way and steps.
    /// None where the search found no place.
    shelter: Option<(f64, Option<(Block, (i32, i32), i32)>)>,
    /// The loose stacks aboard ships that fly, found again each tick (`stow`).
    stowed: Vec<stowed::Stowed>,
    /// World clock at the last tick the meteorite falls looked, [draft] (`sky_falls`): a fall whose moment lies between
    /// it and this tick's comes now. None until the first tick.
    fall_t: Option<f64>,
    /// The world clock at the last tick the showers looked (`showers`), and the player whose `/fall` asks for one now.
    shower_t: Option<f64>,
    shower_asker: Option<u32>,
    /// The showers being sent (`skyfall::Shower`).
    showering: Vec<skyfall::Shower>,
    /// The showers' meteorites on their way: where each strikes, the tick it is forgotten, and whom it was told to.
    warned: Vec<(Block, u64, Vec<u32>)>,
    /// The falls on their way or forming, by the cell they were foreseen to strike, and the tick they are forgotten:
    /// their numbers are not said to everyone (`quiet_at`); who saw one is told where it fell (`tell_fall`).
    quiet: Vec<(Block, u64)>,
    /// The player whose `/fall` brought the next fall on: told where it will land when it is sent.
    fall_asker: Option<u32>,
    /// Ejecta faster than the solver holds (`REST_V`), flying by gravity alone until they meet something (ADR 0350,
    /// `fly_ejecta`): each body's id and throw tick. shortcut: not saved; a save made mid-flight loads them as bodies.
    pub flying: Vec<(u32, u64)>,
    /// Lava bombs in flight as of the last tick, hot or cooled to scoria (`bombs_step`): a crater throws no more while
    /// `MAX_BOMBS` fly. shortcut: any flying body all of scoria counts, until a body carries a bomb flag.
    pub bombs: usize,
    /// The air as clients have been sent it (ADR 0076), the view's hash it was made from (None: make it
    /// again), and the weather `/weather` forces.
    sky: Vec<engine::weather::Cell>,
    sky_at: Option<u64>,
    force: Option<engine::weather::Force>,
    /// The world time lightning was struck up to (`lightning`; NaN: none yet), and the strikes of the last game hour, each
    /// its time and the struck cell's middle: what the weather stations count. Not saved.
    struck: f64,
    strikes: Vec<(f64, DVec3)>,
    /// Snow stepped on every live column, each once a second at its turn (`snow::turn`, the test's reference); false:
    /// the second is skipped while nothing is held and no player's square can snow (`snow_due`).
    snow_always: bool,
    /// Every pile on the ground, by cell (ADR 0074), and the cells whose pile changed this tick.
    piles: BTreeMap<PileKey, Pile>,
    piles_changed: Vec<Block>,
    /// Of each item, what digs, places, creative's grid and /give made since the start (or what was held at
    /// the load): the items' ledger (`item_ledger`).
    item_made: BTreeMap<u16, i64>,
    /// What the machines made since it was set, counted only then (`factory_run`).
    worked: Option<BTreeMap<u16, u64>>,
    /// What the machines make and use a minute (ADR 0592, `factory`).
    factory: factory::Factory,
    /// The alarms from the factories ([draft], alarms.rs).
    alarms: alarms::Alarms,
    /// What the lights on the machines show (`lights`).
    lights: lights::Lights,
    /// Where the belts' first items were a tick ago, while someone watches belts (`overlay`).
    belt_heads: engine::world::FxMap<Block, overlay::Heads>,
    /// The kg that left the items since the start (or the load), by what took it (lane C's matter, `matter`):
    /// "fire" a furnace's burnt fuel and its melts' slag, "worn" a tool's wear, "chips" knapping, "eaten" food.
    matter_out: BTreeMap<&'static str, f64>,
    /// The pick-ups taken (ADR 0082): the cell each lay in and the year, and those taken this tick.
    taken: BTreeMap<PileKey, u32>,
    taken_changed: Vec<(Block, u32)>,
    /// Every furnace that holds something, burns, is warm or has a cast chosen, by its block (ADR 0141);
    /// one missing is a fresh one. And the fires lit or gone out this tick, told to everyone.
    furnaces: BTreeMap<PileKey, engine::furnace::Furnace>,
    /// Every chest that holds something, its `items::CHEST_SLOTS` slots, by its block (lane C).
    chests: BTreeMap<PileKey, Vec<Slot>>,
    /// Every crop in the world (simple farming, ADR 0285), by its cell: what `grow` looks at. Not saved: the
    /// stages are blocks, so a load finds them again among the edits.
    crops: BTreeSet<PileKey>,
    /// Leaves cut off from wood, by the tick each falls at (`leaves.rs`). Not saved.
    decay: BTreeSet<(u64, PileKey)>,
    /// The leaves in `decay`, by cell: each waits once.
    decaying: BTreeSet<PileKey>,
    /// Every sapling, by its cell, found as the crops are (`leaves.rs`).
    saplings: BTreeSet<PileKey>,
    /// Every fruit tree's leaves waiting for their fruit, by cell, found the same way (`leaves.rs`).
    unripe: BTreeSet<PileKey>,
    /// Every electric machine (`engine::power`), by its cell, found as the crops are; their networks, charge and
    /// ledger (`power::Power`).
    elec: power::Power,
    /// Every shaft network's part, by its cell, found as the crops are; their networks and speeds
    /// (`shafts::Shafts`, the first machines).
    shafts: shafts::Shafts,
    /// Every chute, by its cell, found as the crops are (`chutes`).
    chutes: BTreeSet<PileKey>,
    /// The belts that start at a holder, looked for twice a second (`conveyors`); the sorters with no filter that send the next item aside; and
    /// whether the last look told anything lying on belts.
    loaders: Vec<chutes::Loader>,
    /// Every funnel, by its cell, found as the crops are; those that take off a belt, looked for with the loaders; and the belts' ends of a save of
    /// before funnels that still wait for theirs (saved).
    funnels: BTreeSet<PileKey>,
    takers: Vec<chutes::Taker>,
    /// The belt ends whose item found no room, by lane: what it was, and the tick it is asked for again.
    full_ends: HashMap<(Block, usize), (Stack, u64)>,
    old_ends: chutes::OldEnds,
    split: BTreeSet<PileKey>,
    /// Since when, and until when, nothing went on past a sorter with a shredder at its side, by lane (`chutes::no_way_on`).
    stood: HashMap<(Block, usize), (u64, u64)>,
    /// Whether the belt off a sorter's side ends in a shredder, and the tick it is looked for again.
    drains: HashMap<Block, (bool, u64)>,
    belts_told: bool,
    /// The flying robots, their stations and plans (`robots::Robots`, [draft]).
    bots: robots::Robots,
    /// The steel boilers and the pumps (`boilers::Boilers`, ADR 0402).
    boilers: boilers::Boilers,
    /// The copper pipes, the pressure tanks and their water (`pipes::Pipes`, ADR 0418).
    pipes: pipes::Pipes,
    /// The prospecting drills with a bit or a hole done, and the findings on everyone's map (`drills`, ADR 0475): kept beside the save as
    /// `<save>.survey`.
    drills: BTreeMap<PileKey, drills::Drill>,
    /// The space elevators, the pod pads, the pods under way and the cabins on their tethers ([draft], `elevator`).
    lifters: elevator::Elevators,
    /// The pods and rockets on their way to a pad, as the clients draw them ([draft], `pods`; not saved).
    aways: pods::Sky,
    /// The regolith harvesters' place in their squares ([draft], `luna`; not saved).
    strips: HashMap<PileKey, luna::Strip>,
    /// The carts that stand in a station rail, by id ([draft], `carts`).
    stops: HashMap<u32, carts::Stop>,
    /// The quarries' and tunnel borers' place in their shapes ([draft], `diggers`; not saved).
    diggers: HashMap<PileKey, diggers::Dig>,
    /// What each silo holds, as it was last told, and the automatic switches ([draft], `goods`).
    silos: HashMap<PileKey, u16>,
    autos: std::collections::BTreeSet<PileKey>,
    /// What those hold still ([draft], `signals`).
    signals: signals::Signals,
    /// The rooms the habitat air units keep, by unit ([draft], `luna`; not saved: found again after a load, with no charge);
    /// and the units running as a save was loaded, whose first room is not charged again.
    rooms: BTreeMap<PileKey, std::collections::HashSet<Block>>,
    rooms_full: std::collections::HashSet<PileKey>,
    /// The drone docks and their camera drones ([draft], `drones`): found as the crops are.
    drones: drones::Drones,
    /// The player drones' pads and who works through each (`avatars`).
    avatars: BTreeMap<PileKey, Option<u32>>,
    /// The rovers, and the chargers that fill them (ADR 0627, `rovers`).
    rovers: rovers::Rovers,
    /// What the sun last reached in each working solar furnace and the tick it was looked at ([draft], `furnaces::sun_drive`; not saved).
    suns: HashMap<PileKey, (u64, f32)>,
    /// What a magnet motor does for each wired machine (`geared`), as last looked at (its tick).
    gears: HashMap<PileKey, (u64, f32)>,
    /// [draft] The mass drivers' charge, s of full power (`luna::drivers`); not saved.
    shots: BTreeMap<PileKey, f32>,
    /// The mining drills' cell each digs now, its block and the seconds on it ([draft]). shortcut: not saved, a cell half dug starts again
    /// after a load.
    mining: HashMap<PileKey, (Block, u16, f32)>,
    findings: Vec<engine::survey::Finding>,
    /// The weather stations, drill heads, well heads and air liquefiers ([draft], `instruments`): the rock's heat the wells took and the
    /// liquefiers' tanks kept beside the save as `<save>.works`.
    ins: instruments::Instruments,
    dials: dials::Dials,
    /// The oil derricks' fields ([draft], `oil`): found again from the blocks, not saved.
    oil: oil::Derricks,
    /// The machines' casings' heat, the vacuum pumps' pressure, the cooling towers and the chip fabs' air ([draft], `cooling`).
    cool: cooling::Cooling,
    /// The windmills turning ([draft], `wind`): each bearing's body of sails, and whether those of a load were looked for.
    mills: Vec<wind::Mill>,
    mills_found: bool,
    /// The carts on the rails (`carts`, ADR 0402), the last id given, and the carts as every client was last told them.
    carts: Vec<engine::rail::Cart>,
    cart_next: u32,
    carts_sent: Vec<engine::rail::Cart>,
    /// The gantries, rockets, satellites and flights ([draft], `space`): kept beside the save as `<save>.space`.
    space: space::Space,
    /// The lifts under way ([draft], `lifts`).
    lifts: Vec<lifts::Lift>,
    /// The balloons flying ([draft], `balloons`).
    balloons: Vec<balloons::Balloon>,
    /// The ships in flight ([draft], `ships`), the propellant in each tank that stands, kg, and the cockpits of ships that have flown.
    ships: Vec<ships::Ship>,
    /// The looks for even ground where ships are to come down, by their bodies (`sites`).
    sites: BTreeMap<u32, sites::Site>,
    left: sites::Left,
    tanks: BTreeMap<PileKey, f64>,
    flown: BTreeSet<PileKey>,
    /// The ships that stand and know a cargo run, by their cockpits ([draft], `cargo`).
    runs: cargo::Stands,
    /// The ships and the station as every client was last told them (`places`).
    places_sent: Vec<engine::ship::Place>,
    /// The bags of the airships among them (ADR 0612, `airships`), by body, and of those that stand as blocks, by their wheel.
    bags: BTreeMap<u32, airships::Aloft>,
    /// How hard the ships' engines burn, by their bodies, as last told (`tell_burns`; not saved).
    burns: BTreeMap<u32, u8>,
    /// The pieces of ships that broke up in the air, still falling, and how fast each came down a tick ago, m/s (`wreck::pieces_land`; not saved: one that
    /// falls at a restart lands without its bang).
    shards: Vec<(u32, f64)>,
    moored: BTreeMap<PileKey, airships::Moor>,
    /// The fuel loaders and the tanks that stand ([draft], `loader`).
    fuelling: loader::Fuelling,
    /// The gravimeters' kept columns, and the reads asked and not yet answered (player, instrument), the first
    /// filled a tick's share at a time ([draft], `engine::gravimeter`).
    grav: engine::gravimeter::Cache,
    grav_wait: std::collections::VecDeque<(u32, Block)>,
    fires_changed: Vec<(Block, bool)>,
    /// The furnaces with a crucible in them as everyone was last told (`ToClient::Pots`, ADR 0325).
    pots: BTreeSet<PileKey>,
    /// Each body's whole air (ADR 0333, `atmos`), by body: None until first asked, and on an airless one. Kept beside
    /// the save (`<save>.atmos`).
    pub atmos: Vec<Option<engine::atmos::Atmos>>,
    /// Each body's map's seas and lakes, m^3, once counted (`totals`; not saved).
    sea_m3: Vec<Option<f64>>,
    /// The home's sea as it follows its water; None in a world whose sea keeps its level.
    tide: Option<tide::Tide>,
    /// Each warm furnace's heat as everyone was last told it (`ToClient::Heats`), C in `net::HEAT_STEP`s.
    heats: BTreeMap<PileKey, u16>,
    /// The gas near the ground (ADR 0254), the lava surfaces near players that heat it (ADR 0257: the place over
    /// each and its heat, C, found once a second), and whether warm air was sent last second (an empty list clears it).
    gas: engine::gas::Gas,
    gas_sources: Vec<(engine::liquid::Col, i32, f64)>,
    /// The flames near players that heat the near gas as lava does (ADR 0303: a fire warms the air), found with
    /// `gas_sources`: the place over each and its heat, C.
    gas_fires: Vec<(engine::liquid::Col, i32, f64)>,
    gas_sent: bool,
    /// Gas to let into the near gas at its next step (ADR 0332: a meteorite's steam and CO2, the steam of fluid boiled
    /// off): (cell, `gas::SPECIES`, kg, K).
    gas_due: Vec<(Block, usize, f64, f64)>,
    /// Big craters dug on workers while their meteorite comes in, by the cell it strikes (ADR 0338).
    digs: Vec<((Block, u64), std::thread::JoinHandle<engine::impact::Crater>)>,
    /// The craters forming, their edits put in a share a tick (`form`, ADR 0338).
    forming: Vec<commands::Forming>,
    /// A scar's pool still to pour (ADR 0351, `pour_scars`): (a cell of the column, m3), the next last.
    pouring: Vec<(Block, i64)>,
    /// The heat the dev heat gun put into rock cells, J over the place's rest (`devtools`), until each melts.
    dev_heat: FxMap<Block, f64>,
    /// The fluid the dev tools' melts owe by kind, units: what was short of a whole unit (an ore's metal, its lava
    /// less that metal), poured once it is one (`Server::pour_owed`).
    dev_owed: FxMap<u8, f64>,
    /// The blocks the dev tools took away, all told (`devtools`).
    dev_taken: u64,
    /// The cells burning (fire that spreads, ADR 0286; their blocks kept, what catches or goes out told as a
    /// furnace's fire is, `fires_changed`).
    burning: engine::fire::Fires,
    /// The height tiles asked of a worker (`warm_tiles`) by (body, face, x, y), and the tick each was asked.
    tiles_asked: FxMap<(u16, u8, i32, i32), u64>,
    /// What happened this tick (`engine::events`, ADR 0149), in the order the tick's systems pushed it;
    /// sent to the clients that perceive it before the tick's edits, then cleared.
    events: Vec<engine::events::Event>,
    /// The bodies loaded on approach (step 6b, `lazy.rs`): loads running and what waits for them.
    pub(crate) loads: lazy::Loads,
    /// The looks there are (ADR 0212): the models `data/models/ape *.toml` by name, sorted, read at the start
    /// (none without the folder: then no look is given and none sent).
    pub looks: Vec<String>,
    /// What each player has charted on its map, by name (`ToServer::Charts`): kept beside the save as
    /// `<save>.charts` (`read_herds`, `write_herds`) and sent back on join (bugs/2026-11-30_20-01-19).
    pub charts: BTreeMap<String, Vec<u8>>,
    /// Each player's own BlockCutter designs by name (ADR 0420, `ToServer::Design`): kept beside the save with the
    /// pieces' table as `<save>.cuts` and sent back on join.
    pub designs: BTreeMap<String, Vec<(String, engine::cut::Shape)>>,
    /// Each player's look by name, connected or absent, kept in the save (`Save::looks`).
    worn: BTreeMap<String, String>,
    /// A look was given or changed this tick: `ToClient::Looks` goes to everyone after it.
    looks_due: bool,
    /// The Indigenti's city: who talks to whom, and what the first delivery has mended (`street`).
    street: street::Street,
    /// The worlds a ship's crew has reached, by name, and whether on its ground (`arrival`).
    reached: BTreeSet<(String, bool)>,
    /// What was made while a player is away (`away`).
    away: away::Away,
    /// What each player did here, by name (`tally`).
    tallies: BTreeMap<String, engine::tally::Tally>,
    /// What the chests are named (`labels`).
    labels: labels::Labels,
    /// The world's own rules (`engine::rules`).
    rules: engine::rules::Rules,
    /// The rare find that lies somewhere, or the wait for the next (`finds`).
    finds: finds::Finds,
    /// The upgrades each made for itself, by its name (`boosts`): a client's own are a copy (`Client::boosts`).
    boosts: BTreeMap<String, Boosts>,
}

#[cfg(test)]
mod tests;

/// A tick's parts timed (ms each, in order), to name what made a slow tick slow.
pub struct Lap {
    at: Instant,
    pub parts: Vec<(&'static str, f32)>,
}
impl Lap {
    fn new() -> Lap {
        Lap { at: Instant::now(), parts: Vec::with_capacity(24) }
    }
    /// The time since the last mark goes to `part`.
    fn mark(&mut self, part: &'static str) {
        engine::prof::lap(part);
        let now = Instant::now();
        self.parts.push((part, (now - self.at).as_secs_f32() * 1000.0));
        self.at = now;
    }
    pub fn total(&self) -> f32 {
        self.parts.iter().map(|p| p.1).sum()
    }
}
/// TICK_LAPS=1: each part of the tick's calls, total and worst (ms), and every tick's length, to tell where a tick's
/// time goes; one JSON line on stderr (`line`) when the server is dropped, and every 30 s from the dedicated server.
/// shortcut: every tick's length is kept for the p99 (7 MB a day at 20 Hz); a histogram if a server runs for weeks with it.
#[derive(Default)]
pub struct Laps {
    ticks: Vec<f32>,
    parts: Vec<(&'static str, u64, f64, f32)>,
}
impl Laps {
    pub fn add(&mut self, lap: &Lap) {
        self.ticks.push(lap.total());
        for (k, &(name, ms)) in lap.parts.iter().enumerate() {
            // (the parts come in the same order nearly every tick: a part that runs once a second shifts the rest)
            let i = match self.parts.get(k) {
                Some(p) if p.0 == name => k,
                _ => self.parts.iter().position(|p| p.0 == name).unwrap_or_else(|| {
                    self.parts.push((name, 0, 0.0, 0.0));
                    self.parts.len() - 1
                }),
            };
            let p = &mut self.parts[i];
            (p.1, p.2, p.3) = (p.1 + 1, p.2 + ms as f64, p.3.max(ms));
        }
    }
    /// Those of `other` too.
    fn join(&mut self, other: &Laps) {
        self.ticks.extend(&other.ticks);
        for &(name, n, sum, most) in &other.parts {
            match self.parts.iter_mut().find(|p| p.0 == name) {
                Some(p) => (p.1, p.2, p.3) = (p.1 + n, p.2 + sum, p.3.max(most)),
                None => self.parts.push((name, n, sum, most)),
            }
        }
    }
    /// `{"tick_laps":{"ticks","mean_ms","p99_ms","max_ms","systems":[{"name","calls","mean_us","max_us","share"}]}}`, the
    /// systems by their total, the most first; a system's mean is over all ticks, its share of all the ticks' time.
    pub fn line(&self) -> String {
        let n = self.ticks.len().max(1) as f64;
        let all: f64 = self.ticks.iter().map(|&t| t as f64).sum();
        let mut sorted = self.ticks.clone();
        sorted.sort_by(f32::total_cmp);
        let p99 = sorted.get((sorted.len() * 99 / 100).min(sorted.len().saturating_sub(1))).copied().unwrap_or(0.0);
        let mut parts = self.parts.clone();
        parts.sort_by(|a, b| b.2.total_cmp(&a.2));
        let systems: Vec<String> = parts
            .iter()
            .map(|p| format!("{{\"name\":\"{}\",\"calls\":{},\"mean_us\":{:.1},\"max_us\":{:.0},\"share\":{:.4}}}", p.0, p.1, p.2 * 1000.0 / n, p.3 * 1000.0, p.2 / all.max(1e-9)))
            .collect();
        format!(
            "{{\"tick_laps\":{{\"ticks\":{},\"mean_ms\":{:.3},\"p99_ms\":{:.3},\"max_ms\":{:.3},\"systems\":[{}]}}}}",
            self.ticks.len(),
            all / n,
            p99,
            sorted.last().copied().unwrap_or(0.0),
            systems.join(",")
        )
    }
}
impl Drop for Laps {
    fn drop(&mut self) {
        if !self.ticks.is_empty() {
            eprintln!("{}", self.line());
        }
    }
}

/// A tick longer than this (ms) keeps its parts in `Server::slow`.
pub const SLOW_MS: f32 = 20.0;

/// How far behind real time a late server catches up by ticking without a pause; past it the rest is let go.
/// (the air's job after loading a world held the tick 7 s on the developer's PC: as much as QUEUE_MAX holds)
pub const CATCH_UP: Duration = Duration::from_secs(10);

/// After a tick due at `next` (one `step` apart), at `now`: how long to sleep before the next, and when it is due. Late
/// ticks catch up back to back, so the server keeps real time; more than CATCH_UP behind, it restarts from `now`.
pub fn pace(next: Instant, step: Duration, now: Instant) -> (Duration, Instant) {
    let next = next + step;
    match next.checked_duration_since(now) {
        Some(d) => (d, next),
        None if now - next > CATCH_UP => (Duration::ZERO, now),
        None => (Duration::ZERO, next),
    }
}

#[test]
fn a_late_tick_is_caught_up_by_the_next_ones() {
    let (t0, step) = (Instant::now(), Duration::from_millis(50));
    // on time: sleeps to the next
    assert_eq!(pace(t0, step, t0 + Duration::from_millis(10)), (Duration::from_millis(40), t0 + step));
    // a tick of 200 ms: the next three are due at once, then on time again; real time is kept
    let mut next = t0;
    let mut now = t0 + Duration::from_millis(200);
    let mut ticks = 1;
    while now < t0 + Duration::from_secs(2) {
        let (d, n) = pace(next, step, now);
        next = n;
        now += d + Duration::from_millis(5);
        ticks += 1;
    }
    assert!((39..=41).contains(&ticks), "{ticks} ticks in 2 s");
    // far behind: let go
    assert_eq!(pace(t0, step, t0 + Duration::from_secs(15)), (Duration::ZERO, t0 + Duration::from_secs(15)));
    // a tick held up 7 s is still caught up
    assert_eq!(pace(t0, step, t0 + Duration::from_secs(7)), (Duration::ZERO, t0 + step));
}
