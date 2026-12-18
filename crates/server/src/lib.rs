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

use engine::net::{local, Link, Player, Recv, ToClient, ToServer, REACH, TICK_HZ};
use engine::blocks::{AIR, BLOCKS};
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
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
mod lazy;
mod state;
mod tick;
mod commands;
mod piles;
mod chests;
mod cutter;
mod farm;
mod roles;
mod furnaces;
mod power;
mod shafts;
mod boilers;
mod pipes;
mod carts;
mod drills;
mod instruments;
mod oil;
mod cooling;
mod wind;
mod lifts;
mod balloons;
mod chutes;
mod gas;
mod atmos;
mod fire;
mod tiles;
mod water;
mod melts;
mod leaves;
mod replay;
mod devtools;
mod skyfall;
mod lightning;
pub use replay::*;

/// Hash checkpoints in a recording: one a second.
const CHECK_EVERY: u64 = 20;

/// One record of the flight recorder. Join, Msg and Leave carry the tick that took them in; Check the number
/// of ticks done when the hash was taken.
#[derive(Serialize, Deserialize, Debug)]
pub enum Ev {
    /// The start of a recording made before the bodies were a list (save version 21 and older): Terra's and
    /// Luna's columns and Terra's baked map's hash (ADR 0043), None for the noise land; Luna is this build's
    /// bake whenever Terra is baked.
    Start21 { planet_n: i32, moon_n: i32, seed: i32, dt: f64, map: Option<u64> },
    /// Right after `Start21` when the server began from a save: the save itself, so a replay starts there too.
    Loaded21(save::Save21),
    Join { tick: u64, id: u32 },
    Msg { tick: u64, id: u32, m: ToServer },
    Leave { tick: u64, id: u32 },
    Check { tick: u64, hash: u64 },
    /// Right after `Loaded`: the herds kept beside the save (ADR 0083, `Herds::to_bytes`).
    Herds(Vec<u8>),
    /// Right after `Start` of a world from the seed whose planet goes down through the mantle (ADR 0152); a
    /// recording without it (or from before it) is on the old floor. One from a save: the save says it. Written
    /// before the generation number; a recording of generation 1 still says this.
    Mantle,
    /// Right after `Start` of a world from the seed of generation 2 or later (`Body::gen`): the generation it
    /// was made by, so a replay makes the same ground.
    Gen(u8),
    /// The start (0163-n-bodies): every body's columns and baked map's hash in row order, as a save has them.
    Start { bodies: Vec<(i32, Option<u64>)>, seed: i32, dt: f64 },
    /// Right after `Start` when the server began from a save: the save itself, so a replay starts there too.
    Loaded(Save),
    /// At the first tick of a server whose far bodies come in on approach (step 6b): a recording without it had
    /// them all from the start, and its replay loads them so.
    Lazy,
    /// Body `body`'s ground went in at the start of tick `tick` (step 6b): its replay puts it in there too.
    Body { tick: u64, body: u16 },
    /// Right after `Loaded` when the save has tails (heats, booked, kinds, chambers; serde skips them): the whole
    /// save as `Save::to_bytes` writes it, which the replay starts from instead.
    Tails(Vec<u8>),
    /// Lane C's roles, at the first tick of a server that gives no one admin by default and on every change on its
    /// console: whether everyone is admin and the operators, from tick `tick` on, so a replay judges commands the same.
    Roles { tick: u64, all: bool, ops: Vec<String> },
    /// At the first tick of a server whose air job lands when it is back, never waited for (`weather::Land::Ready`):
    /// its replay lands each where `Air` says. A recording without it waited for each at its due tick.
    AirReady,
    /// The air job handed over before landed at tick `tick` (`Weather::landed`).
    Air { tick: u64 },
    /// Right after `Loaded` and its `Herds`: the bodies' whole air kept beside the save (ADR 0333, `<save>.atmos`).
    Atmos(Vec<u8>),
    /// At the first tick: the water's cap and simulation distance (ADR 0468, `Server::water_cap`, `sim_reach`); a
    /// recording without it stepped all the water.
    Sim { cap: u64, reach: f64 },
}

/// A new world's generation from the arguments: `flat=1` the flat world (`world::FLAT`), else `gen=` when given (-1:
/// not), else the newest, or 0 with `mantle=0` (the 192 m floor of the worlds before ADR 0152). One no longer played
/// (before `world::OLDEST`, ADR 0470; `mantle=0` too) or newer than this build's stops with words.
pub fn gen_arg(mantle: i32, gen: i32, flat: i32) -> u8 {
    if flat != 0 {
        return engine::world::FLAT;
    }
    let g = if gen >= 0 { gen } else if mantle != 0 { engine::world::GENERATION as i32 } else { 0 };
    if gen > 0 && mantle == 0 {
        eprintln!("[technoape] gen={gen} and mantle=0 disagree: gen={gen} wins");
    }
    assert!((0..=engine::world::GENERATION as i32).contains(&g), "gen= is {} to {}", engine::world::OLDEST, engine::world::GENERATION);
    engine::world::known_generation(g as u8).unwrap_or_else(|e| panic!("gen={g}: {e}"))
}

pub type ServerLink = Link<ToClient, ToServer>;

/// `Steps` a player may have waiting (ten seconds: a tick held up by a slow worker's job takes them all when it
/// catches up, `pace`, where a full queue dropped them and each was a correction), and steps it may take in one tick
/// after a late batch.
const QUEUE_MAX: usize = 600;
const CREDIT_MAX: i32 = 12;
/// Steps waiting past which a player's queue is worked off a step a tick faster than real time (a second's). A client
/// that sends faster than real time gains that third only while it plays a second behind.
const QUEUE_LATE: usize = 60;
/// How far below 0 the credit goes when an edit takes the steps before it ahead of the credit: a second's steps,
/// whatever QUEUE_MAX holds, so one dig in a long queue is no burst of hundreds of steps in a tick.
const EDIT_FLOOR: i32 = 60;

/// Water steps (1/60 s each, at one node) a tick may spend: about 7 ms. Past it the water slows down instead of
/// the server falling behind (ADR 0020).
const WATER_BUDGET: usize = 60_000;
/// Water tiles go to a client within this distance (m), nearest first, about this many bytes a tick.
/// Past it a coarse copy goes out (`send_far`, ADR 0250). 256 m, not 128: an eruption's lava watched from over the cone lay out of reach
/// (F9 2026-11-26_14-53-31); nearest first, so a burst of far tiles waits behind the near ones. Its cost is a row of
/// docs/perf-debt.md (4 times the tiles a client is sent, keeps and the tide meshes again).
const WATER_RANGE: f64 = 256.0;
/// The awake water nodes a step may step (ADR 0468, `Server::water_cap`): WATER_BUDGET's, so a tick's water stays near
/// its 7 ms however big the flood; the rest wait, the farthest from the players first.
pub const WATER_CAP: usize = WATER_BUDGET;
/// The simulation distance of the water (m, ADR 0468, `Server::sim_reach`): as far as a client is sent it whole.
pub const SIM_REACH: f64 = WATER_RANGE;
const WATER_BYTES: usize = 16 * 1024;
/// How often (ticks: 5 s) stored water past WATER_RANGE goes to a client as a coarse copy (`ToClient::FarWater`).
const FAR_TICKS: u64 = 100;
/// A whole tile a client holds is taken back, its coarse copy sent instead, past this many WATER_RANGEs: a player on
/// the edge does not swap one back and forth.
const FAR_EVICT: f64 = 1.25;
/// At most this many bytes of coarse copies a client a round; the rest waits for the next.
const FAR_BYTES: usize = 64 * 1024;
/// The wind sea (ADR 0255) steps every this many ticks (a second), and goes to a client within WAVE_RANGE (m) in the
/// rounds of FAR_TICKS, half a round after the far water's, at most WAVE_BYTES a round, nearest first.
const WAVE_TICKS: u64 = 20;
const WAVE_RANGE: f64 = 2048.0;
const WAVE_BYTES: usize = 64 * 1024;
/// The wind sea's rest state, laid when it starts (a new world, a loaded save): WAVE_SPIN steps of WAVE_SPIN_S of the
/// wind there is, 12 h (three growth times of a 10 m/s wind on Terra). Short steps: an hour's step moves the sea at
/// most 8 cells (`waves::SUBSTEPS`), too little lost on the shores, and it stood at twice the sea it settled to.
const WAVE_SPIN: usize = 144;
const WAVE_SPIN_S: f64 = 300.0;
/// The rest state is laid on a worker (2.5 s for the 4 km planet's 30,000 sea cells) and taken back this many ticks
/// after it was handed over, plus one a WAVE_SPIN_CELLS sea cells (10 s for the 4 km planet, 25 s for the 8 km one),
/// or at the first wave step after that it is done: the tick never waits for it. The same tick on every run while the
/// PC keeps up; the sea is only shown, so a later one on a busy PC changes nothing else.
const WAVE_SPIN_LAG: u64 = 100;
const WAVE_SPIN_CELLS: u64 = 300;
/// One body's wind sea (ADR 0255): its field (None while its rest state is laid), the air column over each cell, the
/// body's gases (the air's density), the world time it was stepped to (NaN: not yet; the first step lays its rest state
/// on a worker) and that job, with the tick it was handed over and its cells (`step_waves`).
pub struct Sea {
    pub body: usize,
    pub waves: Option<engine::waves::Waves>,
    cols: Vec<usize>,
    gases: engine::bodies::Gases,
    t: f64,
    spin: Option<(std::thread::JoinHandle<engine::waves::Waves>, u64, u64)>,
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

/// What a save keeps of a connected player.
fn saved(c: &Client) -> Saved {
    Saved { name: c.player.name.clone(), pos: c.seat.map_or(c.phys.pos, |s| s.1).to_array(), fwd: c.phys.fwd.as_vec3().to_array(), creative: c.creative, slots: c.slots.clone(), water: c.water, vitals: c.vitals.clone(), marks: c.marks.clone(), journal: engine::journal::JOURNAL.saved(&c.journal) }
}

/// `saved` in `world`: a spectator (not saved itself, ADR 0202) is kept where leaving the mode would
/// put it (`landing`).
fn saved_in(c: &Client, world: &World) -> Saved {
    let mut s = saved(c);
    if c.spectator {
        s.pos = landing(c, world).to_array();
    }
    s
}

/// Where a spectator leaving the mode stands (by command, by a save, by a takeover; ADR 0202): on
/// the open ground of its column (`phys::open_ground`: not in a cave, not in the air, not in lava); over a gas body,
/// in space or over lava, on the open ground where it went in, else just there.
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

/// Things lying in an air cell (ADR 0074): `items::PILE_SLOTS` slots, and the player who threw them with the
/// tick before which it does not pick them up again (so a throw is not taken straight back).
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
/// A throw lands this far ahead (m), and its thrower cannot take it back for this many ticks (2 s).
/// A throw's speed from the hand, m/s, ahead and up: added to the thrower's own (ADR 0341).
const THROW_SPEED: f64 = 5.0;
const THROW_UP: f64 = 2.0;
/// Stacks let go at once are spread this far apart, m (in rows of three, three rows a layer).
const SPREAD: f64 = 0.3;
const THROW_WAIT: u64 = 40;
/// What comes to lie in the world (dug, broken, blown up, cut, spilt, thrown) is seen this many ticks, a second, before
/// anyone picks it up (the developer, 2026-12-12); its thrower waits THROW_WAIT.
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
    credit: i32,
    /// Creative counts nothing; survival digs into piles and places from its slots (ADR 0014, 0074).
    creative: bool,
    /// Spectator mode (ADR 0202, `/playmode spectator`): it flies through everything (`phys::ghost`), takes no harm,
    /// acts on nothing, and no other client is sent it. Not saved: a save keeps where leaving it would put the
    /// player (`saved_in`), so a world where nobody is one saves and hashes as before.
    spectator: bool,
    /// The tick this client last marked a finding mined out (ADR 0478: once a second at most).
    marked: Option<u64>,
    /// Where it went into spectator mode: where it lands if its own column has no ground to stand on (`landing`).
    entered: DVec3,
    /// The dev telescope's watch point (`ToServer::Watch`): counted only in creative or spectator (`Client::near`).
    watch: Option<DVec3>,
    /// The cable cell it looks at (`ToServer::Look`, ADR 0443), and the reading it was last sent of it (`ToClient::Cable`).
    look: Option<Block>,
    /// The pole line it looks at ([draft], `ToServer::LookSpan`): its look is then the first pole, read as that span.
    look_span: Option<(Block, Block)>,
    told_cable: Option<(f32, f32, f32, u8, f32)>,
    /// A machine's reading it was last sent of its look (`ToClient::Gauge`, [draft]).
    told_gauge: Option<engine::cooling::Gauge>,
    /// The screen whose panel it has open ([draft], `ToClient::Screen`).
    screen: Option<Block>,
    /// Its slots (`items::SLOTS`): the hotbar, the worn pack, the rows the pack opens, the crafting grid's cells.
    slots: Vec<Slot>,
    /// The piles it put down (`Server::put_down`) and still stands at: not taken back until it has stepped away.
    laid: Vec<u32>,
    /// A survival break of a rigid body's block begun (`Server::body_edit`): the body, its cell, the clock then.
    body_dig: Option<(u32, glam::IVec3, f64)>,
    /// The workbench it opened (`ToServer::Use`, ADR 0140): its grid's 3 x 3 counts while that is
    /// within `items::BENCH_REACH` (`Server::at_bench`).
    bench: Option<Block>,
    /// The furnace whose window it opened (`ToServer::Use`, ADR 0141), while within `BENCH_REACH`, and
    /// the furnace as it was last sent (`ToClient::Furnace`).
    furnace: Option<Block>,
    sent_furnace: Option<engine::furnace::Furnace>,
    /// The chest whose window it opened (lane C), while within `BENCH_REACH`, and its slots as last sent
    /// (`ToClient::Chest`).
    chest: Option<Block>,
    sent_chest: Option<Vec<Slot>>,
    /// The BlockCutter whose window it opened (ADR 0420), while within `BENCH_REACH` (`Server::at_cutter`).
    cutter: Option<Block>,
    /// The tick a message was last taken from it (`GHOST_TICKS`); a tick count, so a replay judges the same.
    heard: u64,
    /// The maps sent to it (`ToServer::Map`), by hash: each goes once a connection.
    maps: Vec<u64>,
    /// The fluid creative's bucket pours and scoops (`/fluid`, a kind of `data/fluids.toml`); survival's holds water.
    /// Not saved: a join starts with water.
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
    /// Radiation (`radiation`; not saved, as the breath): its dose, the shares of the sky's cosmic rays and storm
    /// that reach its eye through the blocks over it (`shade`) and through the body's air and field (`sky`), worked
    /// out once a second; the rate, mSv/s, every tick; what its client was last told (dose and rate in tenths).
    dose: engine::radiation::Dose,
    shade: [f64; 2],
    sky: [f64; 2],
    rad_rate: f64,
    sent_rad: Option<(u32, u32, Option<(bool, u32)>)>,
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
    /// Its journal (ADR 0150): a state per entry of `JOURNAL`, known once done (the ticks, ADR 0405: saved, not
    /// hashed); what its client was last told of it (None: nothing yet).
    journal: Vec<engine::journal::State>,
    told: Option<Vec<engine::journal::State>>,
    /// Counts its digs, places, counted strikes, takes and bucket uses (ADR 0212, `Mover::swing`), wrapping.
    swing: u8,
    /// The input of its last physics step, as taken (flight and sprint gated): its `Mover::state`.
    last: Input,
    /// Seated on a chair (ADR 0216): its feet on the seat and where it stands up (`phys::sit`);
    /// what its client was last told. Not saved: a load stands.
    seat: Option<(DVec3, DVec3)>,
    sent_seat: Option<(DVec3, DVec3)>,
    /// The pole a line is being strung from with the line coil ([draft]). Not saved.
    strung: Option<Block>,
    /// Its seat is a cart's (ADR 0402), which moves it.
    rides: bool,
    /// A dev tool's beam while its use button is held (`ToServer::Beam`, `devtools`). Not saved.
    beam: Option<devtools::Beam>,
    /// The other players' beams it was last told (`ToClient::Beams`) and the tick it was. Not saved.
    beams_sent: (Vec<engine::net::Beam>, u64),
    /// It was last told some cells the heat gun warmed (`ToClient::DevHot`). Not saved.
    dev_hot_sent: bool,
}

impl Client {
    /// Its watch point when it counts: the dev telescope's, in creative or spectator only (`ToServer::Watch`).
    fn watching(&self) -> Option<DVec3> {
        self.watch.filter(|_| self.creative || self.spectator)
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
    /// A sleep asked for on a bed (`/sleep`): its hours, the asker's id and the ids of the players who said yes.
    /// It ends when the asker leaves the bed; a new /sleep replaces it.
    sleep_vote: Option<(u32, u32, Vec<u32>)>,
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
    /// The same tiles by the cell of WATER_RANGE their centre is in: a client looks only at the 27 cells
    /// around its own, not at every tile that ever changed. shortcut: both only grow (a few dozen bytes a
    /// tile); forget tiles back at their generated water when a long-running server's memory shows them.
    near: FxMap<glam::IVec3, Vec<Col>>,
    /// When set, `run` adds every tick's length in ms (ADR 0025, S: the benchmark line's tick numbers).
    pub tick_ms: Option<std::sync::Arc<std::sync::Mutex<Vec<f32>>>>,
    /// `run`'s tick is watched (the freeze watchdog, ADR 0467): this many seconds late writes bugs/<UTC time>-freeze/ (0: not watched).
    pub watchdog_s: f64,
    /// The last ticks over SLOW_MS with their parts (tick, parts), at most SLOW_KEEP (not saved).
    pub slow: VecDeque<(u64, Lap)>,
    /// TICK_LAPS=1: every tick's parts summed (`Laps`), printed when the server is dropped.
    pub laps: Option<Laps>,
    /// The baked maps as `ToClient::Map` pieces by hash, each made on its first request (18 MB for the 4 km
    /// planet, 21 for its Luna).
    map_pieces: HashMap<u64, Vec<ToClient>>,
    /// The live air grid (W3), on a planet whose map keeps a climate.
    pub weather: Option<engine::weather::Weather>,
    /// The tick never waits for the air's job: it lands on the first tick it is back by (`weather::Land::Ready`),
    /// recorded (`Ev::Air`). Set by the running loops; a test's server lands it at its due tick, waiting.
    pub air_ready: bool,
    /// An autosave due and not yet taken (put off while the air's job is out, `air_ready`).
    save_owed: bool,
    /// The wind sea of every body with seas or lakes under an air grid (ADR 0255; `water::seas`). shortcut: not saved
    /// (a loaded world lays its rest state again from the wind it has).
    pub seas: Vec<Sea>,
    /// The air's ledger plus the rain it handed the rivers when this server started (`air_ledger`).
    air0: i128,
    /// Each ore body's blocks as generated: the ledger's opening (`ore_ledger`).
    pub ore_open: Vec<i64>,
    /// The animals (ADR 0083): what the seed makes near players and the kept delta of met sites.
    pub herds: engine::herds::Herds,
    /// The data files as last looked at (`watch_defs`): each one's time and size.
    defs_seen: Option<[Option<(std::time::SystemTime, u64)>; 4]>,
    /// Whether `data/` is watched (`watch_defs`): the game's servers; never a soak, a replay or a test, which
    /// run on the build's rows whatever lies beside them.
    pub live_data: bool,
    /// No water moves (the client's `flow=0`): a fixed view's shore is the same however long its load took. Only
    /// the flow, the falls' store and work and the water's step: rain's runoff, freezing and eruptions still run.
    /// Not saved or recorded: a recording made with it replays with the water moving.
    pub still_water: bool,
    /// The water's work budget and simulation distance (ADR 0468, `World::step_water_near`): at most `water_cap`
    /// awake nodes a step, and water more than `sim_reach` m from every player asleep until one comes near.
    /// usize::MAX and infinity: none (a recording without `Ev::Sim` replays so).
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
    /// The world's clock at the last tick the meteorite falls looked ([draft] the meteorite falls, `sky_falls`): a fall
    /// whose moment lies between it and this tick's comes now. None until the first tick (a fall owed while the server
    /// was down is not made up).
    fall_t: Option<f64>,
    /// The falls on their way or forming, by the cell they were foreseen to strike, and the tick they are forgotten:
    /// their numbers are not said to everyone (`quiet_at`); who saw one is told where it fell (`tell_fall`).
    quiet: Vec<(Block, u64)>,
    /// The player whose `/fall` brought the next fall on: told where it will land when it is sent.
    fall_asker: Option<u32>,
    /// Ejecta faster than the rigid bodies' solver holds (`REST_V`), flying by gravity alone as a meteoroid does until
    /// they meet something (ADR 0350, `fly_ejecta`): each body's id and the tick it was thrown. shortcut: not saved; a
    /// save made while they fly loads them as ordinary bodies.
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
    /// The snow stepped on every live column whatever the air, each once a second at its turn (`snow::turn`; the
    /// test's reference): false, the second is passed over while nothing is held and no player's square can snow
    /// (`snow_due`).
    snow_always: bool,
    /// Every pile on the ground, by cell (ADR 0074), and the cells whose pile changed this tick.
    piles: BTreeMap<PileKey, Pile>,
    piles_changed: Vec<Block>,
    /// Of each item, what digs, places, creative's grid and /give made since the start (or what was held at
    /// the load): the items' ledger (`item_ledger`).
    item_made: BTreeMap<u16, i64>,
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
    /// Every electric machine (`engine::power`), by its cell, found as the crops are; their networks, charge and
    /// ledger (`power::Power`).
    elec: power::Power,
    /// Every shaft network's part, by its cell, found as the crops are; their networks and speeds
    /// (`shafts::Shafts`, the first machines).
    shafts: shafts::Shafts,
    /// Every chute, by its cell, found as the crops are (`chutes`).
    chutes: BTreeSet<PileKey>,
    /// The steel boilers and the pumps (`boilers::Boilers`, ADR 0402).
    boilers: boilers::Boilers,
    /// The copper pipes, the pressure tanks and their water (`pipes::Pipes`, ADR 0418).
    pipes: pipes::Pipes,
    /// The prospecting drills with a bit or a hole done, and the findings on everyone's map (`drills`, ADR 0475): kept beside the save as
    /// `<save>.survey`.
    drills: BTreeMap<PileKey, drills::Drill>,
    /// The mining drills' cell each digs now, its block and the seconds on it ([draft]). shortcut: not saved, a cell half dug starts again
    /// after a load.
    mining: HashMap<PileKey, (Block, u16, f32)>,
    findings: Vec<engine::survey::Finding>,
    /// The weather stations, drill heads, well heads and air liquefiers ([draft], `instruments`): the rock's heat the wells took and the
    /// liquefiers' tanks kept beside the save as `<save>.works`.
    ins: instruments::Instruments,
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
    /// The lifts under way ([draft], `lifts`).
    lifts: Vec<lifts::Lift>,
    /// The balloons flying ([draft], `balloons`).
    balloons: Vec<balloons::Balloon>,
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

/// After a tick due at `next` (one `step` apart), at `now`: how long to sleep before the next, and when the
/// next is due. A late tick is caught up by the next ones, back to back, so the server keeps real time and a
/// player's steps (which come at real time) are taken as fast as they come; more than CATCH_UP behind, it
/// starts again from `now`.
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
