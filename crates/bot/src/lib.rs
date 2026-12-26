//! A bot: a player on the protocol with no window (ADR 0002, 0006). A script of commands drives it, from
//! `script=` or live from stdin; it answers with one JSON line per `report` or `block`.
//!
//! A bot is a walking player: the server moves it with the shared physics (ADR 0007) and the bot steers.
//! `spawn` makes it a flying one that stays where it put itself, until the next `walk`.
//!
//! Commands (numbers are metres in world axes; `dx dy dz` is relative to the feet):
//!   spawn x y z         teleport the feet      walk dx dy dz       walk there over the ground
//!   wait s              idle s seconds         dig dx dy dz        set that block to air
//!   place dx dy dz m    set that block to m    block dx dy dz      report that block's material
//!   report              report position, players and edits seen    quit
//! Items (ADR 0074; slots are the ape's: 0-8 the hotbar, 9 the worn pack, 10 on its rows):
//!   slots               report every slot held  move a b n         n from slot a to slot b
//!   drop a n            throw n from slot a     take dx dy dz k a n  n from slot k of the pile there to a
//!   put a dx dy dz k n  n from slot a to slot k of the pile there  grab item a n  creative's grid: n into a
//!   sort                the pack's rows merged and in the item list's order, as the inventory's Sort
//! Cables (ADR 0443): `look dx dy dz` also asks for that cell's cable reading; `report` gives the last as `cable`,
//! [flow, limit, loss, heat %] (null without).
//! Tools (ADR 0110): `hold k` takes hotbar slot k in hand (a survival dig uses its tool); `strike dx dy dz` strikes
//! what is in hand on that block (the place button: a light with the bow drill, a till with a hoe). `slots` gives a tool's digs left too.
//! `scoop dx dy dz` fills the bucket in hand from the water there, `pour dx dy dz` empties it there (ADR 0020).
//! Prospecting (ADR 0138): `prospect dx dy dz` strikes the prospecting tool in hand on
//! that block and waits (up to 2 s) for the answer, one JSON line: `{"bot":..,"prospect":["Iron 200m EAST, 21m DOWN",..],"reach":1280,"way":90}`,
//! nearest first, an empty list when nothing lies within `reach` m, `"way"` the nearest's degrees (null: in this column);
//! `prospect dx dy dz iron` asks about that ore alone.
//! `follow m` walks m metres along the ground the way the last answer pointed (nothing without one).
//! Crafting (ADR 0140), as a player does: the grid's cells are slots 55 to 63 (`items::CRAFT_AT`, a
//! 3 x 3 row by row; 55, 56, 58, 59 the inventory's 2 x 2), filled by `move`; `craft [n]` takes the output n times
//! (1 if left out; as many as the cells hold). `use dx dy dz` uses the block there (a workbench opens its 3 x 3),
//! `close` closes the screen (the cells back into the pack). `slots` shows what came of it after a tick.
//! Furnaces (ADR 0141): `use dx dy dz` on a crucible opens its window; `put` and `take` at its cell reach
//! its slots (0 what goes in, 1 the fuel, 2 the mould, 3 what comes out, 4 the second input for an alloy) in place
//! of a pile's (the mould in slot 2 is the cast's shape, ADR 0323); `furnace` reports the open one: slots, heat, fire and work.
//! Sprint (ADR 0118): `sprint on` makes every walk after it a sprint, `sprint off` a walk again. A walk looks at
//! its target, so in water a sprint swims to it, down or up as well (a dive, a lake's crossing at the surface).
//! Crouch (ADR 0307): `crouch on` makes every walk after it a crouch (slower; an edge over half a
//! block high holds it, and it does not jump at what stops it), `crouch off` a walk again.
//! Gestures (ADR 0625): `gesture wave`, `point` or `sit` (several at once: `gesture sit wave`) for the others to see, `gesture off` ends them.
//! Needs (docs/design/needs.md): `report` gives `vitals` as [health, hunger, breath] (breath:
//! draft breath, full in air). Death's cost (draft): `report` gives `death` and `home`, the centres of its death
//! pile's cell and its sleeping place (null without); `use dx dy dz` on a bed of leaves beside a torch claims it.

// the engine's prints, which outlive their reader (std's abort the process when the pipe closes)
#[macro_use(eprintln)]
extern crate engine;

use engine::edit::Shape;
use engine::items::{Holder, Slot, ITEMS};
use engine::net::{Link, PingAt, Recv, ToClient, ToServer, TICK_HZ};
use engine::phys::{self, Input};
use engine::world::World;
use glam::DVec3;
use std::collections::VecDeque;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// A walk ends this close to its target, measured along the ground.
const ARRIVE: f64 = 0.5;

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Spawn(DVec3),
    Walk(DVec3),
    Wait(f64),
    Dig(DVec3),
    Place(DVec3, u16),
    Block(DVec3),
    Report,
    /// A chat line or a '/' command (ADR 0023): the rest of the line.
    Say(String),
    /// Shows the others the block at this offset (`ToServer::Ping`).
    Ping(DVec3),
    /// Shares a waypoint at this offset with the others, named by the rest of the line (`ToServer::Share`).
    Share(DVec3, String),
    /// Shares a blueprint of a row of this many of the block named (`ToServer::SharePlan`).
    ShareRow(usize, String),
    /// The map shows this body (its number in `data/bodies.toml`), so its air is asked for; 0: the home, no other air.
    Map(u16),
    /// Items (ADR 0074): report slots, move within them, throw, pile at a cell, creative grid by name.
    Slots,
    Shift(u16, u16, u16),
    /// Sort the pack's rows as the inventory's Sort does (`items::sort_moves`).
    Sort,
    Drop(u16, u16),
    Take(DVec3, u16, u16, u16),
    Put(u16, DVec3, u16, u16),
    Grab(u16, u16, u16),
    /// Take the pick-up lying in the cell at this offset from the feet (ADR 0082).
    Pick(DVec3),
    /// Hotbar slot k in hand; strike what is in hand on the block at this offset (ADR 0110).
    Hold(u8),
    Strike(DVec3),
    /// The bucket in hand filled from the water at this offset (true), or poured out there (ADR 0020).
    Bucket(DVec3, bool),
    /// A prospecting strike on the block at this offset, set to an ore (`ore::SOUGHT`'s `gives`) or any, waiting for its answer.
    Prospect(DVec3, Option<String>),
    /// Walk this many metres the way the last prospecting answer pointed (ADR 0242).
    Follow(f64),
    /// Crafting output taken n times; uses the block at this offset; closes the screen (draft ADR crafting-grid).
    Craft(u16),
    Use(DVec3),
    Close,
    /// Report the open furnace.
    Furnace,
    /// Walks from now on sprint, or not (ADR 0118).
    Sprint(bool),
    /// Walks from now on crouch, or not (ADR 0307): slower, and an edge holds them.
    Crouch(bool),
    /// Waves, points or sits for the others to see (`net::gesture`'s bits), 0 no more.
    Gesture(u8),
    /// Eat one of the food in hand (ADR 0210).
    Eat,
    /// Hit the nearest animal (ADR 0211), wherever it is: the server judges the reach.
    Hit,
    /// Looks at the block's middle at this offset until the next walk (the player's look; draft ADR journal-open).
    Look(DVec3),
    /// Dev beam (ADR draft-dev-tools): `beam <power> dx dy dz` from the eye, down or at a block; `beam 0` stops.
    Beam(f32, Option<DVec3>),
    /// BlockCutter (ADR 0420): `design <name> <shape>`, `cut <shape>`, `placecut dx dy dz` (first held piece),
    /// `designs`. A shape is a preset (`slab`, `stairs`, `vslab`) or a design, then `rx ry rz` turns and `fx fy fz`
    /// flips.
    Design(String, Vec<String>),
    Cut(Vec<String>),
    PlaceCut(DVec3),
    Designs,
    Quit,
}


/// Parses one command; `None` for an empty line or a comment, an error message for a bad one.
pub fn parse(line: &str) -> Result<Option<Cmd>, String> {
    let w: Vec<&str> = line.split_whitespace().collect();
    if w.is_empty() || w[0].starts_with('#') {
        return Ok(None);
    }
    let num = |i: usize| w.get(i).and_then(|s| s.parse::<f64>().ok()).ok_or(format!("bad number in '{line}'"));
    let v = || Ok::<DVec3, String>(DVec3::new(num(1)?, num(2)?, num(3)?));
    Ok(Some(match w[0] {
        "spawn" => Cmd::Spawn(v()?),
        "walk" => Cmd::Walk(v()?),
        "wait" => Cmd::Wait(num(1)?),
        "dig" => Cmd::Dig(v()?),
        "place" => Cmd::Place(v()?, num(4)? as u16),
        "block" => Cmd::Block(v()?),
        "report" => Cmd::Report,
        "say" => Cmd::Say(w[1..].join(" ")),
        "ping" => Cmd::Ping(v()?),
        "sharerow" => Cmd::ShareRow(w.get(1).and_then(|n| n.parse().ok()).unwrap_or(1), w.get(2..).unwrap_or_default().join(" ")),
        "share" => Cmd::Share(v()?, w.get(4..).unwrap_or_default().join(" ")),
        "map" => Cmd::Map(num(1)? as u16),
        "slots" => Cmd::Slots,
        "move" => Cmd::Shift(num(1)? as u16, num(2)? as u16, num(3)? as u16),
        "sort" => Cmd::Sort,
        "drop" => Cmd::Drop(num(1)? as u16, num(2)? as u16),
        "take" => Cmd::Take(v()?, num(4)? as u16, num(5)? as u16, num(6)? as u16),
        "put" => Cmd::Put(num(1)? as u16, DVec3::new(num(2)?, num(3)?, num(4)?), num(5)? as u16, num(6)? as u16),
        "grab" => {
            // the item's name may have spaces: every word but the last two
            let name = w.get(1..w.len().saturating_sub(2)).unwrap_or_default().join(" ");
            let item = ITEMS.named(&name).ok_or(format!("no block or item '{name}' in '{line}'"))?;
            Cmd::Grab(item, num(w.len() - 2)? as u16, num(w.len() - 1)? as u16)
        }
        "pick" => Cmd::Pick(v()?),
        "hold" => Cmd::Hold(num(1)? as u8),
        "strike" => Cmd::Strike(v()?),
        "scoop" => Cmd::Bucket(v()?, true),
        "pour" => Cmd::Bucket(v()?, false),
        "prospect" => Cmd::Prospect(v()?, w.get(4).map(|s| s.to_string())),
        "follow" => Cmd::Follow(num(1)?),
        "craft" if w.len() == 1 => Cmd::Craft(1),
        "craft" => Cmd::Craft(num(1)? as u16),
        "use" => Cmd::Use(v()?),
        "close" => Cmd::Close,
        "furnace" => Cmd::Furnace,
        "eat" => Cmd::Eat,
        "hit" => Cmd::Hit,
        "look" => Cmd::Look(v()?),
        "beam" => Cmd::Beam(num(1)? as f32, if w.len() > 2 { Some(DVec3::new(num(2)?, num(3)?, num(4)?)) } else { None }),
        "sprint" => match w.get(1).copied() {
            Some("on") => Cmd::Sprint(true),
            Some("off") => Cmd::Sprint(false),
            _ => return Err(format!("sprint on or off in '{line}'")),
        },
        "crouch" => match w.get(1).copied() {
            Some("on") => Cmd::Crouch(true),
            Some("off") => Cmd::Crouch(false),
            _ => return Err(format!("crouch on or off in '{line}'")),
        },
        "gesture" if w.len() > 1 => Cmd::Gesture(if w[1..] == ["off"] {
            0
        } else {
            w[1..].iter().try_fold(0, |g, n| engine::net::gesture::NAMES.iter().find(|k| k.0 == *n).map(|k| g | k.1)).ok_or(format!("gesture wave, point, sit or off in '{line}'"))?
        }),
        "design" if w.len() >= 3 => Cmd::Design(w[1].into(), w[2..].iter().map(|s| s.to_string()).collect()),
        "cut" if w.len() >= 2 => Cmd::Cut(w[1..].iter().map(|s| s.to_string()).collect()),
        "placecut" => Cmd::PlaceCut(v()?),
        "designs" => Cmd::Designs,
        "quit" => Cmd::Quit,
        _ => return Err(format!("unknown command '{}'", w[0])),
    }))
}

/// `a; b; c` or one command per line.
pub fn parse_script(s: &str) -> Result<Vec<Cmd>, String> {
    s.split([';', '\n']).filter_map(|l| parse(l).transpose()).collect()
}

/// Bot's shape words (`Cmd::Cut`): a preset or `designs` entry, then turns and flips; None if unknown.
pub fn shape_of(words: &[String], designs: &[(String, engine::cut::Shape)]) -> Option<engine::cut::Shape> {
    let first = words.first()?;
    let name = if first == "vslab" { "vertical slab" } else { first.as_str() };
    let mut s = engine::cut::Shape::preset(name).or_else(|| designs.iter().find(|d| &d.0 == first).map(|d| d.1))?;
    for op in &words[1..] {
        let axis = "xyz".find(op.get(1..)?)?;
        s = match &op[..1] {
            "r" => s.rotated(axis),
            "f" => s.flipped(axis),
            _ => return None,
        };
    }
    Some(s)
}

pub struct Bot {
    pub name: String,
    /// The BlockCutter's pieces and this bot's designs, as the server told them (ADR 0420).
    pub cuts: engine::cut::Cuts,
    pub designs: Vec<(String, engine::cut::Shape)>,
    pub link: Link<ToServer, ToClient>,
    pub world: Option<World>,
    /// The feet: where the server has this bot, or where it put itself with `spawn`.
    pub pos: DVec3,
    pub players: usize,
    pub edits_applied: u64,
    /// What it was told lies or is shown in cells (`ToClient::Piles`): piles, what holders hold, signs' text.
    pub piles: std::collections::BTreeMap<(u16, u8, [i32; 3]), Vec<Slot>>,
    /// Edits the server refused (`Done` with ok false).
    pub refused: u64,
    /// Its slots as the server last sent them (ADR 0074).
    pub slots: Vec<Slot>,
    seq: u32,
    id: u32,
    flying: bool,
    /// Server ticks seen (one `You` a tick): the bot's clock for waits, walks and digs, not wall time.
    ticks: u64,
    /// When the server last sent anything; after `SILENT` of nothing the bot takes it for gone.
    heard: Instant,
    /// The walk: where to, and the tick to give up at.
    target: Option<(DVec3, u64)>,
    last_dist: f64,
    /// What it was told and what befell it, a JSON line each (`run` hands them out; another driver takes them itself).
    pub notes: Vec<String>,
    /// The live air where it stands, as the server last sent it (W3).
    air: Option<engine::weather::Here>,
    idle_until: Option<u64>,
    start: Instant,
    /// Plays creative (ADR 0074) until `say /playmode survival`; its digs then take time (ADR 0034, 0097).
    creative: bool,
    /// Spectator mode as the server says (`ToClient::Spectator`, ADR 0202).
    spectator: bool,
    /// A survival dig held until that tick, of that shape.
    digging: Option<(u64, Shape)>,
    /// The hotbar slot in hand (`hold`).
    hand: u8,
    /// Its walks sprint (`sprint on`).
    sprint: bool,
    /// Its walks crouch (`crouch on`).
    crouch: bool,
    /// A prospecting strike's answer awaited until that tick.
    asking: Option<u64>,
    /// The last prospecting answer's way, degrees east of north (`follow`).
    way: Option<f64>,
    /// The creature kinds by index and the animals the server has this bot see (ADR 0083).
    pub kinds: Vec<String>,
    pub animals: std::collections::BTreeMap<u32, engine::net::Animal>,
    /// The furnace whose window is open, as the server last sent it.
    pub furnace: Option<(engine::world::Block, engine::furnace::Furnace)>,
    /// Health, hunger and breath as the server last sent them.
    pub vitals: (u8, u8, u8),
    /// Its core temperature, tenths of a degree C (ADR 0296).
    pub core: i16,
    /// How it last died, in the server's words (a driver takes it).
    pub died: Option<String>,
    /// Its death mark and sleeping place as the server last sent them (draft death's cost).
    pub marks: (Option<engine::world::Block>, Option<engine::world::Block>),
    /// Its journal's entries not unknown, as the server last told them (draft ADR journal-data).
    pub journal: std::collections::BTreeMap<String, engine::journal::State>,
    /// Shared with its driver's bots (`Shared`), and the welcome it had (`Welcome`: seed, bodies, generation).
    shared: Shared,
    welcome: Option<Welcome>,
    /// Bodies loaded on approach whose map this build cannot make (another build's): they stay stubs
    failed: Vec<usize>,
    /// Its own look as the server last said (`ToClient::Looks`, ADR 0212), and how many others its last `Near` held.
    pub look: Option<String>,
    pub near: usize,
    /// What the machine it looks at reads (`ToClient::Gauge`) and why it stands still (`ToClient::Needs`).
    pub gauge: Option<engine::cooling::Gauge>,
    pub needs: Option<(engine::factory::Why, u16)>,
    /// How full each pipe is, percent, and its heat, C, as last sent (`ToClient::Pipes`).
    pub pipes: std::collections::HashMap<engine::world::Block, (u8, i16)>,
    /// The last reading of the cable it looks at (`ToClient::Cable`, ADR 0443): flow, limit, loss, W, and heat percent.
    cable: Option<(f32, f32, f32, u8)>,
    /// Head turn speed, radians a second (None: at once, a script's); `look` waits until it looks there.
    pub turn: Option<f64>,
    /// Where its head points (along the ground, pitch) and where `look` turns it to.
    face: (DVec3, f64),
    aim: Option<(DVec3, f64)>,
}

/// `face` (a look along the ground and a pitch) turned towards `goal` by at most `most` radians each way about `up`.
fn turned(face: (DVec3, f64), goal: (DVec3, f64), up: DVec3, most: f64) -> (DVec3, f64) {
    let f = phys::tangent(face.0, up, goal.0);
    let angle = f.cross(goal.0).dot(up).atan2(f.dot(goal.0));
    (glam::DQuat::from_axis_angle(up, angle.clamp(-most, most)) * f, face.1 + (goal.1 - face.1).clamp(-most, most))
}

/// A world told apart by its welcome: seed, every body's columns and map hash, generation (the grid's too, ADR 0131).
type Welcome = (i32, Vec<(i32, Option<u64>)>, u8);

/// Bots of one driver (run=sim's 50, technoape-bot's n=) share the last welcome's world (`World::fresh`): bodies built
/// once, not per bot (0.7 s each). Per driver: tests never mix.
#[derive(Clone, Default)]
pub struct Shared(std::sync::Arc<std::sync::Mutex<Option<(Welcome, World)>>>);

impl Shared {
    fn world(&self, key: &Welcome) -> Option<World> {
        self.0.lock().unwrap().as_ref().filter(|(k, _)| k == key).map(|(_, w)| w.fresh())
    }
    fn keep(&self, key: Welcome, w: &World) {
        *self.0.lock().unwrap() = Some((key, w.fresh()));
    }
    /// Body i of the shared world when it is loaded there
    fn body(&self, key: &Welcome, i: usize) -> Option<std::sync::Arc<engine::world::Body>> {
        self.0.lock().unwrap().as_ref().filter(|(k, w)| k == key && w.loaded(i)).map(|(_, w)| w.bodies[i].clone())
    }
    /// Body i, loaded by one bot, into the shared world for the others
    fn put(&self, key: &Welcome, i: usize, b: std::sync::Arc<engine::world::Body>) {
        if let Some((_, w)) = self.0.lock().unwrap().as_mut().filter(|(k, w)| k == key && !w.loaded(i)) {
            w.put(i, b);
        }
    }
}

/// Silence after which a server is gone (`You` each tick; a baked world's first map takes tens of seconds).
const SILENT: Duration = Duration::from_secs(120);

impl Bot {
    /// A bot sharing nothing with others
    pub fn new(name: &str, link: Link<ToServer, ToClient>) -> Bot {
        Bot::sharing(name, link, &Shared::default())
    }

    /// A bot sharing its world's bodies with the others of `shared` (one driver's bots)
    pub fn sharing(name: &str, link: Link<ToServer, ToClient>, shared: &Shared) -> Bot {
        link.send(ToServer::hello(name.to_string()));
        Bot { name: name.into(), cuts: Default::default(), designs: Vec::new(), link, world: None, pos: DVec3::ZERO, players: 0, edits_applied: 0, piles: Default::default(), refused: 0, slots: Vec::new(), seq: 0, id: 0, flying: false, ticks: 0, heard: Instant::now(), target: None, last_dist: 0.0, notes: Vec::new(), air: None, idle_until: None, start: Instant::now(), creative: true, spectator: false, digging: None, hand: 0, sprint: false, crouch: false, asking: None, way: None, kinds: Vec::new(), animals: Default::default(), furnace: None, vitals: (20, 20, 20), core: 370, died: None, marks: (None, None), journal: Default::default(), shared: shared.clone(), welcome: None, failed: Vec::new(), look: None, near: 0, gauge: None, needs: None, pipes: Default::default(), cable: None, turn: None, face: (DVec3::ZERO, 0.0), aim: None }
    }

    /// The tick `s` seconds of the server's time from now.
    fn after(&self, s: f64) -> u64 {
        self.ticks + (s * TICK_HZ).ceil() as u64
    }

    fn feet(&self) -> DVec3 {
        self.pos
    }

    /// Takes everything the server sent; false once the server is gone.
    pub fn receive(&mut self) -> bool {
        loop {
            let got = self.link.try_recv();
            if !matches!(got, Recv::Empty | Recv::Closed) {
                self.heard = Instant::now();
            }
            // a cell or block id the world lacks would index past its tables and abort the bot
            if let (Recv::Msg(m), Some(w)) = (&got, &self.world) {
                if !engine::net::fits(w, m) {
                    eprintln!("[technoape-bot] dropped a server message naming a cell or block this world lacks");
                    continue;
                }
            }
            match got {
                Recv::Msg(ToClient::Welcome { version, id, seed, bodies, blocks, items, gen }) => {
                    if let Some(why) = engine::net::other_version(version, engine::net::PROTOCOL) {
                        panic!("{why}");
                    }
                    let gen = engine::world::known_generation(gen).unwrap_or_else(|e| panic!("{e}"));
                    engine::bodies::known_bodies(bodies.len(), gen).unwrap_or_else(|e| panic!("{e}"));
                    assert_eq!(blocks, engine::blocks::BLOCKS.hash, "the server's build has other blocks (data/blocks.toml)");
                    assert_eq!(items, engine::items::ITEMS.hash, "the server's build has other items (data/items.toml)");
                    // the baked map (ADR 0043): shared with a server in this process, from the disk, or fetched
                    // a body loaded on approach (Mars, step 6b) is a stub until the bot is in its frame (`tick`):
                    // asking its map here made the server load it and each of run=sim's 50 bots build it
                    // shortcut: its map is then made from the disk or baked here, never fetched; fetch it as the
                    // client does once a bot on a remote server goes to a body this PC has no map of
                    // bots of one driver welcomed to the same world share its bodies (`Shared`): run=sim's 50 built
                    // them 50 times, 0.7 s each on their thread, with the frames being timed
                    let key = (seed, bodies.clone(), gen);
                    let w = match self.shared.world(&key) {
                        Some(w) => w,
                        None => {
                            let rows = engine::bodies::of(gen);
                            let list = bodies
                                .iter()
                                .enumerate()
                                .map(|(i, &(n, h))| match h {
                                    Some(h) if engine::world::lazy_row(rows, i) => (n, engine::world::Source::Later(h)),
                                    h => (n, engine::world::Source::Now(h.map(|h| engine::net::fetch_map(&mut self.link, i, seed, n, h).unwrap_or_else(|e| panic!("{e}"))))),
                                })
                                .collect();
                            let w = World::of_sources(rows, list, seed, 0.0, gen);
                            self.shared.keep(key.clone(), &w);
                            w
                        }
                    };
                    self.welcome = Some(key);
                    self.id = id;
                    // the server spawns players just over the +y pole; an empty input makes this one a
                    // walker, so it lands there
                    self.pos = w.bodies[0].spawn_point();
                    self.world = Some(w);
                    self.link.send(ToServer::Input(Input::default()));
                    // bots build in creative: a script places without digging first
                    self.link.send(ToServer::Creative(true));
                }
                Recv::Msg(ToClient::Melts(v)) => {
                    if let Some(w) = self.world.as_mut() {
                        for (b, m) in v.into_iter().filter(|v| (v.0 as usize) < w.bodies.len()).collect::<Vec<_>>() {
                            w.set_melt(b as usize, m);
                        }
                    }
                }
                // scars on the land (ADR 0351): a bot walks the reshaped ground
                Recv::Msg(ToClient::Scars(v)) => {
                    if let Some(w) = self.world.as_mut() {
                        for (b, s) in v {
                            if (b as usize) < w.bodies.len() {
                                w.add_scar(b as usize, s);
                            }
                        }
                    }
                }
                Recv::Msg(ToClient::Tide { body, steps }) => {
                    if let Some(w) = self.world.as_mut().filter(|w| (body as usize) < w.bodies.len()) {
                        w.set_tide(body as usize, steps);
                    }
                }
                Recv::Msg(ToClient::Mass { body, kg }) => {
                    if let Some(b) = self.world.as_ref().and_then(|w| w.bodies.get(body as usize)) {
                        b.set_gone(kg);
                    }
                }
                Recv::Msg(ToClient::Edits(v)) => {
                    if let Some(w) = self.world.as_mut() {
                        for (b, m) in v {
                            w.set_block(b, m);
                            self.edits_applied += 1;
                        }
                    }
                }
                Recv::Msg(ToClient::Unedit(v)) => {
                    if let Some(w) = self.world.as_mut() {
                        for b in v {
                            w.put_edit(b, None);
                        }
                    }
                }
                // the list comes when it changes; this bot's own place every tick in `You`
                Recv::Msg(ToClient::Players(p)) => self.players = p.len(),
                Recv::Msg(ToClient::You { me, time, .. }) => {
                    self.ticks += 1;
                    // the world's clock, as the client takes it: the sky's poses (the felt dust's sun on Luna)
                    if let Some(w) = self.world.as_mut() {
                        w.time = time;
                    }
                    if !self.flying {
                        self.pos = me.pos;
                    }
                }
                Recv::Msg(ToClient::Done { ok, .. }) => self.refused += !ok as u64,
                Recv::Msg(ToClient::Cuts(v)) => v.into_iter().for_each(|(id, c)| self.cuts.put(id, c)),
                Recv::Msg(ToClient::Designs(v)) => self.designs = v,
                Recv::Msg(ToClient::Inventory { slots, .. }) => self.slots = slots,
                Recv::Msg(ToClient::Piles(v)) => v.into_iter().for_each(|(b, s)| {
                    let k = (b.body, b.face, b.pos.to_array());
                    if s.iter().any(Option::is_some) { self.piles.insert(k, s); } else { self.piles.remove(&k); }
                }),
                Recv::Msg(ToClient::Digging { .. } | ToClient::Map { .. } | ToClient::Taken(_)) => {}
                // (the pole lines are solid to its steps as to the server's, [draft])
                Recv::Msg(ToClient::Spans(v)) => {
                    if let Some(w) = self.world.as_mut() {
                        w.set_spans(v);
                    }
                }
                // A dead bot respawns at once (ADR 0040); it builds in creative, so only survival gets it there.
                Recv::Msg(ToClient::Vitals { health, hunger, breath, dead, core }) => {
                    (self.vitals, self.core) = ((health, hunger, breath), core);
                    if dead.is_some() {
                        self.died = dead;
                        self.link.send(ToServer::Respawn);
                    }
                }
                Recv::Msg(ToClient::Marks { death, home }) => self.marks = (death, home),
                Recv::Msg(ToClient::Journal(v)) => {
                    for (name, s) in v {
                        self.journal.insert(name, s);
                    }
                    self.journal.retain(|_, s| *s != engine::journal::State::Unknown);
                }
                Recv::Msg(ToClient::Air(h)) => self.air = h,
                Recv::Msg(ToClient::Kinds(k)) => self.kinds = k,
                Recv::Msg(ToClient::Defs { blocks, items }) => {
                    if let Err(e) = engine::live::apply(&blocks, &items) {
                        eprintln!("[technoape] data: the server's rows refused, the rows before stay: {e}");
                    }
                    if let Some(w) = self.world.as_mut() {
                        w.refresh_defs();
                    }
                }
                Recv::Msg(ToClient::Animals { seen, gone }) => {
                    for id in gone {
                        self.animals.remove(&id);
                    }
                    self.animals.extend(seen.into_iter().map(|a| (a.id, a)));
                }
                // (the air over lava the near gas warmed, for the report's felt temperature: ADR 0257)
                Recv::Msg(ToClient::WarmAir(v)) => {
                    if let Some(w) = self.world.as_mut() {
                        w.warm_air = v.into_iter().collect();
                    }
                }
                // (what burns, for the report's felt temperature by the client's rule: ADR 0251)
                Recv::Msg(ToClient::Fires(v)) => {
                    if let Some(w) = self.world.as_mut() {
                        for (b, on) in v {
                            if on {
                                w.fires.insert(b);
                            } else {
                                w.fires.remove(&b);
                            }
                        }
                    }
                }
                Recv::Msg(ToClient::Sky { .. } | ToClient::Events(_) | ToClient::Layers(_)) => {}
                Recv::Msg(ToClient::Near(v)) => self.near = v.len(),
                Recv::Msg(ToClient::Pipes(v)) => self.pipes.extend(v.into_iter().map(|p| (p.0, (p.1, p.4)))),
                Recv::Msg(ToClient::Gauge { gauge, .. }) => self.gauge = Some(gauge),
                Recv::Msg(ToClient::Needs { why, .. }) => self.needs = why,
                Recv::Msg(ToClient::Looks(v)) => self.look = v.into_iter().find(|l| l.0 == self.id).map(|l| l.1),
                Recv::Msg(ToClient::Furnace { at, f }) => self.furnace = Some((at, f)),
                // `say /playmode spectator` (ADR 0202): the server's word on it, in the report
                Recv::Msg(ToClient::Spectator(on)) => self.spectator = on,
                // a chair sat on (ADR 0216): the server holds it there, a bot needs no more
                Recv::Msg(ToClient::Seat(_) | ToClient::Berth(_) | ToClient::Helm(_) | ToClient::Ways(_) | ToClient::Site(_) | ToClient::Launches(_) | ToClient::Signal(_) | ToClient::Held(_) | ToClient::Danger(_) | ToClient::Places(_) | ToClient::Airship { .. } | ToClient::Burns(_)) => {}
                // bots stand clear of bodies for now (ADR 0226)
                Recv::Msg(ToClient::Rigid { .. }) => {}
                // a chest's window (lane C): `take`/`put` reach its slots by its cell, as a furnace's
                Recv::Msg(ToClient::Chest { .. } | ToClient::Doing { .. }) => {}
                // furnaces' glow (ADR 0276): nothing a bot sees
                Recv::Msg(ToClient::Heats(_)) => {}
                // other players' dev tool beams (ADR 0361): nothing a bot sees
                Recv::Msg(ToClient::Beams(_)) => {}
                // radiation's dose and the storms (Luna features 5, 6): nothing a bot reports yet
                Recv::Msg(ToClient::Radiation { .. } | ToClient::DevHot(_)) => {}
                // shafts turning (the first machines): nothing a bot sees
                Recv::Msg(ToClient::Turning(_) | ToClient::Drone(_) | ToClient::Drones(_) | ToClient::Avatar(_) | ToClient::Rovers { .. } | ToClient::Belts { .. } | ToClient::Robots { .. } | ToClient::Plan(_) | ToClient::Carts { .. } | ToClient::Boilers(_) | ToClient::Drill { .. } | ToClient::Findings(_) | ToClient::Screen { .. } | ToClient::Dials { .. } | ToClient::Alarm(_)) => {}
                // the looked-at cable's reading (ADR 0443), for the next report
                Recv::Msg(ToClient::Cable { flow, limit, loss, heat, .. }) => self.cable = Some((flow, limit, loss, heat)),
                Recv::Msg(ToClient::Prospect { reach, finds, .. }) => {
                    let heard: Vec<String> = finds.iter().map(|f| format!("{:?}", f.text())).collect();
                    self.way = finds.first().and_then(|f| Some(f.way?.0 as f64));
                    let way = self.way.map_or("null".to_string(), |d| d.to_string());
                    self.notes.push(format!("{{\"bot\":{:?},\"prospect\":[{}],\"reach\":{reach},\"way\":{way}}}", self.name, heard.join(",")));
                    self.asking = None;
                }
                Recv::Msg(ToClient::Ping { name, at, .. }) => self.notes.push(format!("{{\"bot\":{:?},\"ping\":{:?},\"by\":{name:?}}}", self.name, match at {
                PingAt::Block(b) => b.pos.to_array(),
                PingAt::Ship(_, cell) => cell,
            })),
                Recv::Msg(ToClient::SharedPlan { by, item }) => self.notes.push(format!("{{\"bot\":{:?},\"blueprint\":{:?},\"by\":{by:?}}}", self.name, item.name())),
                Recv::Msg(ToClient::Shared { by, spot }) => self.notes.push(format!("{{\"bot\":{:?},\"shared\":{:?},\"by\":{by:?}}}", self.name, spot.name)),
                // (one that only takes a card off says nothing)
                Recv::Msg(ToClient::Notice(n)) if n.is_over() => {}
                Recv::Msg(ToClient::Notice(n)) => self.notes.push(format!("{{\"bot\":{:?},\"notice\":{:?}}}", self.name, n.line())),
                Recv::Msg(ToClient::Chat(t)) => self.notes.push(format!("{{\"bot\":{:?},\"chat\":{t:?}}}", self.name)),
                Recv::Msg(ToClient::Water(v)) => {
                    if let Some(w) = self.world.as_mut() {
                        for (t, cols) in &v {
                            w.water.set_tile(*t, cols);
                        }
                    }
                }
                // (a bot draws no sea: ADR 0255)
                Recv::Msg(ToClient::Waves { .. }) => {}
                // (nor a map: what it charted is the game's)
                Recv::Msg(ToClient::Bin(_) | ToClient::Rules(_) | ToClient::Lids(_) | ToClient::Cells(_) | ToClient::Opened { .. } | ToClient::Voyage { .. } | ToClient::Slipway { .. } | ToClient::Charts(_) | ToClient::Satellites(_) | ToClient::Tethers(_) | ToClient::Aways(_) | ToClient::Overlay(_) | ToClient::Find(_) | ToClient::Stores(_) | ToClient::Inside { .. } | ToClient::Tally(_) | ToClient::Boosts(_) | ToClient::Signs(_) | ToClient::LiftOff(_) | ToClient::Factory(_) | ToClient::Alarms(_) | ToClient::FarSky { .. } | ToClient::QuietVents(_) | ToClient::Rooms(_) | ToClient::Pots(_) | ToClient::Totals(_) | ToClient::Gas(_)) => {}
                // a far tile's coarse copy takes the whole one back (ADR 0250)
                Recv::Msg(ToClient::FarWater(v)) => {
                    if let Some(w) = self.world.as_mut() {
                        v.iter().for_each(|(t, _)| w.water.set_tile(*t, &[]));
                    }
                }
                Recv::Empty => return self.heard.elapsed() < SILENT,
                Recv::Closed => return false,
            }
        }
    }

    /// One tick: receive, steer the walk towards its target. Returns false when the link closed.
    pub fn tick(&mut self) -> bool {
        if !self.receive() {
            return false;
        }
        // In a loaded-on-approach body's frame: its ground from this driver's other bot if it has it, else built here
        // (some tenths of a second) and shared; one this build cannot make stays a stub, as the client's.
        if let (Some(w), Some(key)) = (self.world.as_mut(), self.welcome.as_ref()) {
            let i = w.frame_at(self.pos);
            if !w.loaded(i) && !self.failed.contains(&i) {
                if let Some(b) = self.shared.body(key, i) {
                    w.put(i, b);
                } else if let Some(load) = w.loader(i) {
                    match load() {
                        Ok(b) => {
                            let b = std::sync::Arc::new(b);
                            self.shared.put(key, i, b.clone());
                            w.put(i, b);
                        }
                        Err(e) => {
                            eprintln!("[technoape-bot] {}: {}: {e}", self.name, w.bodies[i].name);
                            self.failed.push(i);
                        }
                    }
                }
            }
        }
        let Some(w) = self.world.as_ref() else { return true };
        if let Some((_, shape)) = self.digging.filter(|d| self.ticks >= d.0) {
            self.seq += 1;
            self.link.send(ToServer::Edit { seq: self.seq, shape, material: 0, put: None });
            self.link.send(ToServer::Dig(None));
            self.digging = None;
        }
        if let Some((t, deadline)) = self.target {
            let up = phys::up(w, self.pos);
            let d = (t - self.pos).reject_from(up);
            let dist = d.length();
            // the look at the target (a swim's stroke follows it; a walk ignores it)
            let pitch = (t - self.pos).dot(up).atan2(dist).clamp(-1.5, 1.5) as f32;
            let late = self.ticks > deadline;
            if dist < ARRIVE || late {
                if late {
                    self.notes.push(format!("{{\"bot\":\"{}\",\"walk\":\"gave up\",\"left\":{:.2}}}", self.name, dist));
                }
                self.target = None;
                let (fwd, pitch) = if self.turn.is_some() { (self.face.0.as_vec3().to_array(), self.face.1 as f32) } else { ([0.0; 3], 0.0) };
                self.link.send(ToServer::Input(Input { fwd, pitch, down: self.crouch, ..Default::default() }));
            } else if let Some(turn) = self.turn {
                // the feet go straight there while the head is still turning
                let way = d / dist;
                let down = (t - self.pos - up * phys::EYE).dot(up).atan2(dist.max(2.0)).clamp(-1.2, 1.2);
                self.face = turned(self.face, (way, down), up, turn / TICK_HZ);
                let f = self.face.0;
                // (in water it keeps to the surface: a look down dives)
                let wet = w.water_surface(self.pos + up * 0.5).is_some();
                if wet {
                    self.face.1 = self.face.1.max(0.0);
                }
                let jump = !self.crouch && (wet || dist > self.last_dist - 0.02);
                self.link.send(ToServer::input(Input { mv: [way.dot(f) as f32, way.dot(f.cross(up)) as f32], jump, down: self.crouch, fwd: f.as_vec3().to_array(), pitch: self.face.1 as f32, ..Default::default() }));
            } else {
                // jump when the last tick brought it no closer: a ledge is in the way (not crouched: an edge held it)
                let jump = !self.crouch && dist > self.last_dist - 0.02;
                self.link.send(ToServer::input(Input { mv: [1.0, 0.0], jump, fwd: (d / dist).as_vec3().to_array(), pitch, sprint: self.sprint, down: self.crouch, ..Default::default() }));
            }
            self.last_dist = dist;
        } else if let (Some(goal), Some(turn)) = (self.aim, self.turn) {
            let up = phys::up(w, self.pos);
            self.face = turned(self.face, goal, up, turn / TICK_HZ);
            if self.face.0.dot(goal.0) > 0.9998 && (self.face.1 - goal.1).abs() < 0.02 {
                self.aim = None;
            }
            self.link.send(ToServer::Input(Input { fwd: self.face.0.as_vec3().to_array(), pitch: self.face.1 as f32, down: self.crouch, ..Default::default() }));
        }
        true
    }

    /// True while a walk or wait is still going, so the next command has to hold.
    pub fn busy(&self) -> bool {
        self.target.is_some() || self.aim.is_some() || self.digging.is_some() || self.asking.is_some_and(|u| self.ticks < u) || self.idle_until.is_some_and(|u| self.ticks < u)
    }

    /// Runs one command; the JSON line it produces, if any. Quit is the caller's to notice.
    pub fn exec(&mut self, c: &Cmd) -> Option<String> {
        let w = self.world.as_ref().expect("welcomed");
        match c {
            Cmd::Spawn(p) => {
                (self.pos, self.flying, self.target) = (*p, true, None);
                self.link.send(ToServer::Move { pos: p.to_array(), fwd: [1.0, 0.0, 0.0], pitch: 0.0 });
            }
            Cmd::Walk(d) => {
                // three times the time the distance takes, and 2 s: enough for hills, not for a cliff
                let give_up = self.after(d.length() / phys::WALK * 3.0 + 2.0);
                (self.flying, self.last_dist, self.target) = (false, f64::MAX, Some((self.pos + *d, give_up)));
            }
            Cmd::Wait(s) => self.idle_until = Some(self.after(*s)),
            Cmd::Dig(d) if !self.creative => {
                // held for its time, a little over, then dug (the server checks the hold, ADR 0034)
                let shape = Shape::one(w.block_at(self.feet() + *d));
                self.link.send(ToServer::Dig(Some(shape)));
                let tool = engine::items::tool_at(&self.slots, self.hand as usize);
                let need = engine::edit::dig_time_with(w, &shape, tool) as f64;
                self.digging = Some((self.after(need * 1.1 + 0.1), shape));
            }
            Cmd::Dig(d) | Cmd::Place(d, _) => {
                let m = if let Cmd::Place(_, m) = c { *m } else { 0 };
                self.seq += 1;
                self.link.send(ToServer::Edit { seq: self.seq, shape: Shape::one(w.block_at(self.feet() + *d)), material: m, put: None });
            }
            Cmd::Hold(k) => {
                self.hand = *k;
                self.link.send(ToServer::Hand(*k));
            }
            Cmd::Ping(d) => self.link.send(ToServer::Ping(PingAt::Block(w.block_at(self.feet() + *d)))),
            Cmd::Share(d, name) => {
                let at = self.feet() + *d;
                let body = w.frame_at(at);
                if let Some(b) = w.bodies.get(body) {
                    self.link.send(ToServer::Share(engine::net::Spot { name: name.clone(), body: body as u16, rel: (at - b.centre).to_array(), colour: 5, icon: 0 }));
                }
            }
            Cmd::ShareRow(n, name) => {
                use engine::blueprint::{Blueprint, Cell, Item};
                let cells = (0..*n as i16).map(|k| Cell { at: [k, 0, 0], block: engine::blocks::BLOCKS.id(name), sets: None }).collect();
                self.link.send(ToServer::SharePlan(Item::One(Blueprint::of(&format!("Row of {name}"), cells, Vec::new()))));
            }
            Cmd::Strike(d) => self.link.send(ToServer::Strike(w.block_at(self.feet() + *d))),
            Cmd::Bucket(d, fill) => {
                self.seq += 1;
                self.link.send(ToServer::Bucket { seq: self.seq, at: w.block_at(self.feet() + *d), fill: *fill });
            }
            // along the ground the way the last answer pointed: north the body's +z, as the compass has it
            Cmd::Follow(m) => {
                if let Some(deg) = self.way {
                    let up = phys::up(w, self.pos);
                    let n = (DVec3::Z - up * up.z).try_normalize().unwrap_or(DVec3::X);
                    let d = (n * deg.to_radians().cos() + n.cross(up) * deg.to_radians().sin()) * *m;
                    let give_up = self.after(m.abs() / phys::WALK * 3.0 + 2.0);
                    (self.flying, self.last_dist, self.target) = (false, f64::MAX, Some((self.pos + d, give_up)));
                }
            }
            Cmd::Prospect(d, ore) => {
                let at = w.block_at(self.feet() + *d);
                self.link.send(ore.clone().map_or(ToServer::Strike(at), |o| ToServer::Seek(at, o)));
                self.asking = Some(self.after(2.0));
            }
            Cmd::Sprint(on) => self.sprint = *on,
            // (held standing still too: in water it dives)
            Cmd::Crouch(on) => {
                self.crouch = *on;
                if self.target.is_none() && !self.flying {
                    let (fwd, pitch) = (self.face.0.as_vec3().to_array(), self.face.1 as f32);
                    self.link.send(ToServer::Input(Input { fwd, pitch, down: self.crouch, ..Default::default() }));
                }
            }
            Cmd::Gesture(g) => self.link.send(ToServer::Gesture(*g)),
            Cmd::Eat => self.link.send(ToServer::Eat),
            Cmd::Beam(p, at) => {
                let eye = self.pos + phys::up(w, self.pos) * phys::EYE;
                let down = at.and_then(|d| (w.block_centre(w.block_at(self.feet() + d)) - eye).try_normalize()).unwrap_or(-phys::up(w, self.pos));
                self.link.send(ToServer::Beam((*p > 0.0).then(|| (down.as_vec3().to_array(), *p))));
            }
            Cmd::Hit => {
                let me = self.feet();
                if let Some(a) = self.animals.values().min_by(|x, y| (DVec3::from_array(x.pos) - me).length().total_cmp(&(DVec3::from_array(y.pos) - me).length())) {
                    self.link.send(ToServer::Hit(a.id));
                }
            }
            // the recipe the cells hold as this bot has them (the 3 x 3: the server judges whether a bench is open)
            Cmd::Craft(n) => {
                if let Some(r) = engine::recipes::RECIPES.matched(&self.slots, true) {
                    self.link.send(ToServer::Craft { recipe: r.name.clone(), n: *n });
                }
            }
            Cmd::Use(d) => self.link.send(ToServer::Use(w.block_at(self.feet() + *d))),
            Cmd::Design(name, words) => match shape_of(words, &self.designs) {
                Some(shape) => self.link.send(ToServer::Design { name: name.clone(), shape: Some(shape) }),
                None => return Some(format!("{{\"bot\":{:?},\"error\":\"no shape {:?}\"}}", self.name, words.join(" "))),
            },
            Cmd::Cut(words) => match shape_of(words, &self.designs) {
                Some(shape) => self.link.send(ToServer::Cut { shape }),
                None => return Some(format!("{{\"bot\":{:?},\"error\":\"no shape {:?}\"}}", self.name, words.join(" "))),
            },
            Cmd::PlaceCut(d) => {
                let Some(piece) = self.slots.iter().flatten().map(|s| s.item).find(|&m| engine::cut::is(m)) else {
                    return Some(format!("{{\"bot\":{:?},\"error\":\"no piece held\"}}", self.name));
                };
                self.seq += 1;
                self.link.send(ToServer::Edit { seq: self.seq, shape: Shape::one(w.block_at(self.feet() + *d)), material: piece, put: None });
            }
            Cmd::Designs => {
                let names: Vec<String> = self.designs.iter().map(|d| format!("[{:?},{}]", d.0, d.1.count())).collect();
                return Some(format!("{{\"bot\":{:?},\"designs\":[{}]}}", self.name, names.join(",")));
            }
            Cmd::Close => self.link.send(ToServer::Close),
            Cmd::Furnace => {
                let Some((_, f)) = &self.furnace else { return Some(format!("{{\"bot\":{:?},\"furnace\":null}}", self.name)) };
                let slots: Vec<String> = f.slots.iter().enumerate().filter_map(|(k, s)| s.map(|st| format!("[{k},{:?},{}]", ITEMS.name(st.item), st.n))).collect();
                return Some(format!("{{\"bot\":{:?},\"furnace\":{{\"slots\":[{}],\"heat\":{:.1},\"burning\":{},\"work\":{:.2},\"choice\":{:?}}}}}", self.name, slots.join(","), f.heat, f.burning(), f.work, f.choice));
            }
            Cmd::Look(d) => {
                let up = phys::up(w, self.pos);
                let to = w.block_centre(w.block_at(self.feet() + *d)) - (self.pos + up * phys::EYE);
                let flat = to.reject_from(up);
                let pitch = to.dot(up).atan2(flat.length()).clamp(-1.55, 1.55) as f32;
                if self.turn.is_some() {
                    self.aim = Some((phys::tangent(flat, up, self.face.0), pitch as f64));
                } else {
                    self.link.send(ToServer::Input(Input { fwd: flat.normalize_or(DVec3::X).as_vec3().to_array(), pitch, ..Default::default() }));
                }
                // and asks for that cell's cable reading (ADR 0443), the last one's forgotten
                self.cable = None;
                self.link.send(ToServer::Look(Some(w.block_at(self.feet() + *d))));
            }
            Cmd::Pick(d) => {
                self.seq += 1;
                self.link.send(ToServer::Take { seq: self.seq, at: w.block_at(self.feet() + *d) });
            }
            Cmd::Block(d) => {
                let b = w.block_at(self.feet() + *d);
                return Some(format!(
                    "{{\"bot\":\"{}\",\"block\":[{},{},{}],\"face\":{},\"pos\":[{},{},{}],\"material\":{},\"cut\":{}}}",
                    self.name, d.x, d.y, d.z, b.face, b.pos.x, b.pos.y, b.pos.z, w.block(b),
                    // a BlockCutter's piece: what it was cut from, its turn and how many small cubes it keeps (ADR 0420)
                    self.cuts.get(w.block(b)).map_or("null".into(), |c| format!("{{\"block\":{:?},\"turn\":{},\"cubes\":{}}}", ITEMS.name(c.block), c.turn, c.shape.count()))
                ));
            }
            Cmd::Report => {
                return Some(format!(
                    "{{\"bot\":\"{}\",\"t\":{:.2},\"pos\":[{:.2},{:.2},{:.2}],\"players\":{},\"edits_applied\":{},\"refused\":{},\"vitals\":[{},{},{}],\"death\":{},\"home\":{},\"air\":{},\"felt\":{:.2},\"animals\":{},\"journal\":{{{}}},\"spectator\":{},\"look\":{},\"near\":{},\"cable\":{},\"shown\":[{}]}}",
                    self.name,
                    self.start.elapsed().as_secs_f64(),
                    self.pos.x,
                    self.pos.y,
                    self.pos.z,
                    self.players,
                    self.edits_applied,
                    self.refused,
                    self.vitals.0,
                    self.vitals.1,
                    self.vitals.2,
                    self.mark_json(self.marks.0),
                    self.mark_json(self.marks.1),
                    self.air.map_or("null".into(), |a| format!("{{\"temp\":{:.2},\"rain_mm_h\":{:.3},\"cover\":{:.2},\"wind\":[{:.2},{:.2}]}}", a.temp, a.rain, a.cover, a.wind[0], a.wind[1])),
                    // the felt temperature at its eye (the client's rule, `World::felt`)
                    w.felt(self.pos + phys::up(w, self.pos) * engine::world::FELT_AT, self.air.map(|a| a.temp as f64)).temp,
                    self.animals_json(),
                    self.journal.iter().map(|(n, s)| format!("{n:?}:{:?}", s.name())).collect::<Vec<_>>().join(","),
                    self.spectator,
                    self.look.as_ref().map_or("null".into(), |l| format!("{l:?}")),
                    self.near,
                    self.cable.map_or("null".into(), |c| format!("[{:.1},{:.1},{:.1},{}]", c.0, c.1, c.2, c.3)),
                    // each cell's pile, holder or sign as it was told: a sign's lines, else the things' names
                    self.piles.iter().map(|(k, s)| {
                        let text = if s.iter().flatten().any(engine::signs::is_text) { engine::signs::read(s).join("|") } else { s.iter().flatten().map(|st| format!("{} {}", st.n, ITEMS.name(st.item))).collect::<Vec<_>>().join(", ") };
                        format!("{{\"at\":{:?},\"is\":{text:?}}}", k.2)
                    }).collect::<Vec<_>>().join(",")
                ));
            }
            Cmd::Map(b) => self.link.send(ToServer::FarSky((*b > 0).then_some(*b))),
            Cmd::Say(t) => {
                // the play mode it asks for (the server answers in chat; shortcut: a refusal is not read back)
                if let ["/playmode" | "/gamemode", m, ..] = t.split_whitespace().collect::<Vec<_>>()[..] {
                    match m.to_lowercase().as_str() {
                        "creative" | "c" | "1" => self.creative = true,
                        "survival" | "s" | "0" => self.creative = false,
                        _ => {} // the server refuses it and keeps the mode
                    }
                }
                self.link.send(ToServer::Chat(t.clone()))
            }
            Cmd::Slots => {
                // a tool's digs left as a fourth number
                let left = |s: Option<engine::items::Stack>| engine::items::left(s).map_or(String::new(), |n| format!(",{n}"));
                let held: Vec<String> = self.slots.iter().enumerate().filter_map(|(k, s)| s.map(|st| format!("[{k},{:?},{}{}]", ITEMS.name(st.item), st.n, left(*s)))).collect();
                return Some(format!("{{\"bot\":\"{}\",\"slots\":[{}]}}", self.name, held.join(",")));
            }
            Cmd::Shift(..) | Cmd::Drop(..) | Cmd::Take(..) | Cmd::Put(..) | Cmd::Grab(..) => {
                // a furnace's cell reaches its slots, a chest's its, any other a pile's
                let pile = |d: &DVec3| {
                    let b = w.block_at(self.feet() + *d);
                    if engine::recipes::RECIPES.furnace(w.block(b)).is_some() {
                        Holder::Furnace(b)
                    } else if engine::blocks::BLOCKS.get(w.block(b)).is_some_and(|d| d.window.as_deref() == Some("chest")) {
                        Holder::Chest(b)
                    } else {
                        Holder::Pile(b)
                    }
                };
                let (from, to, n) = match c {
                    Cmd::Shift(a, b, n) => ((Holder::Ape, *a), (Holder::Ape, *b), *n),
                    Cmd::Drop(a, n) => ((Holder::Ape, *a), (Holder::Ground, 0), *n),
                    Cmd::Take(d, k, a, n) => ((pile(d), *k), (Holder::Ape, *a), *n),
                    Cmd::Put(a, d, k, n) => ((Holder::Ape, *a), (pile(d), *k), *n),
                    Cmd::Grab(item, a, n) => ((Holder::Grid, *item), (Holder::Ape, *a), *n),
                    _ => unreachable!(),
                };
                self.seq += 1;
                self.link.send(ToServer::Items { seq: self.seq, from, to, n });
            }
            Cmd::Sort => {
                for (a, b, n) in engine::items::sort_moves(&self.slots, 0) {
                    self.seq += 1;
                    self.link.send(ToServer::Items { seq: self.seq, from: (Holder::Ape, a as u16), to: (Holder::Ape, b as u16), n });
                }
            }
            Cmd::Quit => {}
        }
        None
    }

    /// A mark's cell centre as [x,y,z], or null.
    fn mark_json(&self, m: Option<engine::world::Block>) -> String {
        m.zip(self.world.as_ref()).map_or("null".into(), |(b, w)| {
            let c = w.block_centre(b);
            format!("[{:.2},{:.2},{:.2}]", c.x, c.y, c.z)
        })
    }

    /// The animals it sees (ADR 0083): how many, and the nearest five with kind, distance and what they do.
    pub fn animals_json(&self) -> String {
        const ACTS: [&str; 7] = ["stand", "graze", "wander", "flee", "sleep", "charge", "fly"];
        let mut near: Vec<(f64, &engine::net::Animal)> = self.animals.values().map(|a| ((DVec3::from_array(a.pos) - self.pos).length(), a)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let list: Vec<String> = near.iter().take(5).map(|(d, a)| {
            let kind = self.kinds.get(a.kind as usize).map_or("?", |k| k.as_str());
            format!("{{\"id\":{},\"kind\":{kind:?},\"d\":{d:.1},\"act\":{:?}}}", a.id, ACTS.get(a.act as usize).unwrap_or(&"?"))
        }).collect();
        format!("{{\"seen\":{},\"nearest\":[{}]}}", self.animals.len(), list.join(","))
    }

    /// Runs the script at TICK_HZ, then `live` commands; `out` gets each JSON line; `quit` or a closed link ends it.
    pub fn run(&mut self, script: Vec<Cmd>, live: Option<Receiver<Cmd>>, mut out: impl FnMut(String)) {
        let mut queue: VecDeque<Cmd> = script.into();
        let step = Duration::from_secs_f64(1.0 / TICK_HZ);
        loop {
            if !self.tick() {
                return;
            }
            self.notes.drain(..).for_each(&mut out);
            if let Some(rx) = &live {
                while let Ok(c) = rx.try_recv() {
                    queue.push_back(c);
                }
            }
            while self.world.is_some() && !self.busy() {
                let Some(c) = queue.pop_front() else {
                    if live.is_none() {
                        return;
                    }
                    break;
                };
                if c == Cmd::Quit {
                    return;
                }
                if let Some(line) = self.exec(&c) {
                    out(line);
                }
            }
            std::thread::sleep(step);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::net::local;
    use server::Server;
    use std::sync::mpsc::channel;

    #[test]
    fn a_head_turns_at_a_persons_speed_and_the_bucket_is_parsed() {
        let up = DVec3::Z;
        let goal = (DVec3::new(-1.0, 0.1, 0.0).normalize(), -0.8);
        let mut face = (DVec3::X, 0.0f64);
        let mut n = 0;
        while face.0.dot(goal.0) < 0.9999 || (face.1 - goal.1).abs() > 1e-6 {
            let next = turned(face, goal, up, 0.2);
            assert!(next.0.dot(face.0) > 0.2f64.cos() - 1e-9 && (next.1 - face.1).abs() < 0.2 + 1e-9, "no snap");
            (face, n) = (next, n + 1);
            assert!(n < 20, "it gets there");
        }
        assert!(n >= 15, "three radians at 0.2 a tick: {n}");
        assert_eq!(parse("scoop 1 0 -1"), Ok(Some(Cmd::Bucket(DVec3::new(1.0, 0.0, -1.0), true))));
        assert_eq!(parse("pour 1 0 -1"), Ok(Some(Cmd::Bucket(DVec3::new(1.0, 0.0, -1.0), false))));
    }

    /// A body loaded on approach (Mars, step 6b) is a stub in a bot's world too: its map is not asked at the
    /// welcome (that made the server load Mars and every bot of `run=sim` build it, while the frames were timed)
    #[test]
    fn a_bot_leaves_a_body_loaded_on_approach_for_later() {
        let gen = engine::world::GENERATION;
        let rows = engine::bodies::of(gen);
        let lazy: Vec<usize> = (0..rows.len()).filter(|&i| engine::world::lazy_row(rows, i)).collect();
        assert!(!lazy.is_empty(), "the newest generation has a body loaded on approach");
        let bodies = engine::bodies::sizes(rows, 256, 32).into_iter().enumerate().map(|(i, n)| (n, lazy.contains(&i).then_some(0x5eed_u64))).collect();
        let (c, s) = local::<ToServer, ToClient>();
        let mut bot = Bot::new("lazy", c);
        s.send(ToClient::Welcome { version: engine::net::PROTOCOL, id: 1, seed: 3, bodies, blocks: engine::blocks::BLOCKS.hash, items: engine::items::ITEMS.hash, gen });
        // (a server gone: a map asked of it would never come)
        drop(s);
        bot.receive();
        let w = bot.world.as_ref().expect("welcomed");
        assert!(lazy.iter().all(|&i| !w.loaded(i)), "a body loaded on approach waits");
    }

    /// Mars's columns beside a 1536 Terra in the newest generation's bodies.
    fn mars_n() -> i32 {
        engine::bodies::sizes(engine::bodies::of(engine::world::GENERATION), 1536, 32)[2]
    }

    /// Welcomes `bot` to the newest bodies (others: seed noise) and Mars on approach from the `mars` hash.
    fn over_mars(bot_name: &str, mars: u64, shared: &Shared) -> (Bot, Link<ToClient, ToServer>) {
        let (c, s) = local::<ToServer, ToClient>();
        let mut bot = Bot::sharing(bot_name, c, shared);
        let gen = engine::world::GENERATION;
        let bodies = engine::bodies::sizes(engine::bodies::of(gen), 1536, 32).into_iter().enumerate().map(|(i, n)| (n, (i == 2).then_some(mars))).collect();
        s.send(ToClient::Welcome { version: engine::net::PROTOCOL, id: 1, seed: 1, bodies, blocks: engine::blocks::BLOCKS.hash, items: engine::items::ITEMS.hash, gen });
        bot.receive();
        let w = bot.world.as_ref().expect("welcomed");
        assert!(!w.loaded(2), "Mars waits");
        bot.pos = w.bodies[2].centre + DVec3::Y * (w.bodies[2].radius + 50.0);
        assert_eq!(w.frame_at(bot.pos), 2);
        (bot, s)
    }

    /// Bot in a body this build cannot make (remote server, another build) keeps a stub, as clients do.
    #[test]
    fn a_bot_keeps_a_body_it_cannot_make_a_stub() {
        let (mut bot, _s) = over_mars("lost", 0x5eed, &Shared::default());
        assert!(bot.tick() && bot.tick(), "the bot carries on");
        assert!(!bot.world.as_ref().unwrap().loaded(2), "Mars stays a stub");
    }

    /// A body loaded on approach one bot of a driver built is the others' too: built once, not once a bot
    #[test]
    fn a_body_one_bot_loaded_is_the_others_of_its_driver() {
        let mars = engine::bodies::of(engine::world::GENERATION)[2].bake.as_ref().expect("Mars has a bake").get(1, mars_n()).hash;
        let shared = Shared::default();
        let ((mut a, _sa), (mut b, _sb)) = (over_mars("a", mars, &shared), over_mars("b", mars, &shared));
        assert!(a.tick() && b.tick());
        let (wa, wb) = (a.world.as_ref().unwrap(), b.world.as_ref().unwrap());
        assert!(wa.loaded(2) && wb.loaded(2), "both have Mars");
        assert!(std::sync::Arc::ptr_eq(&wa.bodies[2], &wb.bodies[2]), "built once");
    }

    /// One driver's bots in the same world build its bodies once (run=sim's 50 built them 50 times, 0.7 s each); each
    /// keeps its own edits.
    #[test]
    fn bots_of_one_world_share_its_bodies_not_their_edits() {
        let gen = engine::world::GENERATION;
        let bodies: Vec<(i32, Option<u64>)> = engine::bodies::sizes(engine::bodies::of(gen), 256, 32).into_iter().map(|n| (n, None)).collect();
        let shared = Shared::default();
        let welcomed = |name: &str| {
            let (c, s) = local::<ToServer, ToClient>();
            let mut bot = Bot::sharing(name, c, &shared);
            s.send(ToClient::Welcome { version: engine::net::PROTOCOL, id: 1, seed: 11, bodies: bodies.clone(), blocks: engine::blocks::BLOCKS.hash, items: engine::items::ITEMS.hash, gen });
            drop(s);
            bot.receive();
            bot
        };
        let (mut a, b) = (welcomed("a"), welcomed("b"));
        let (wa, wb) = (a.world.as_mut().unwrap(), b.world.as_ref().unwrap());
        assert!(std::sync::Arc::ptr_eq(&wa.bodies, &wb.bodies), "the bodies are built once");
        let at = wa.block_at(wa.bodies[0].spawn_point());
        wa.set_block(at, engine::blocks::BLOCKS.id("stone"));
        assert_eq!((wa.edit_count, b.world.as_ref().unwrap().edit_count), (1, 0), "an edit is its own bot's");
        let (c, s) = local::<ToServer, ToClient>();
        let mut other = Bot::new("other", c);
        s.send(ToClient::Welcome { version: engine::net::PROTOCOL, id: 1, seed: 11, bodies: bodies.clone(), blocks: engine::blocks::BLOCKS.hash, items: engine::items::ITEMS.hash, gen });
        other.receive();
        assert!(!std::sync::Arc::ptr_eq(&other.world.as_ref().unwrap().bodies, &b.world.as_ref().unwrap().bodies), "another driver's are its own");
    }

    // Servers tick at the game's 20 a second (not 200 Hz); a bot's clock is their ticks: `wait 0.5` is ten.

    #[test]
    fn parse_script_and_errors() {
        let s = parse_script("spawn 1 2 3; wait 0.5\n# a comment\ndig 0 -1 0; place 1 0 0 3; block 1 0 0; report; quit").unwrap();
        assert_eq!(s.len(), 7);
        assert_eq!(s[3], Cmd::Place(DVec3::new(1.0, 0.0, 0.0), 3));
        let items = parse_script("slots; move 0 4 3; drop 1 2; take 0 -0.5 1 2 5 6; put 5 0 -0.5 1 0 6; grab blue lamp 2 64").unwrap();
        assert_eq!(items[3], Cmd::Take(DVec3::new(0.0, -0.5, 1.0), 2, 5, 6));
        assert_eq!(items[5], Cmd::Grab(engine::blocks::BLOCKS.id("blue lamp"), 2, 64));
        assert!(parse("grab nothing 1 2").is_err());
        assert_eq!(parse("sort"), Ok(Some(Cmd::Sort)));
        assert!(parse("fly 1 2 3").is_err());
        assert_eq!((parse("sprint on"), parse("sprint off")), (Ok(Some(Cmd::Sprint(true))), Ok(Some(Cmd::Sprint(false)))));
        assert_eq!((parse("crouch on"), parse("crouch off")), (Ok(Some(Cmd::Crouch(true))), Ok(Some(Cmd::Crouch(false)))));
        assert!(parse("crouch").is_err());
        assert_eq!((parse("gesture sit wave"), parse("gesture off")), (Ok(Some(Cmd::Gesture(5))), Ok(Some(Cmd::Gesture(0)))));
        assert!(parse("gesture dance").is_err());
        assert!(parse("sprint").is_err());
        assert!(parse("walk 1 x 3").is_err());
    }

    /// The server's look for a bot and how many others its last `Near` held (ADR 0212), in its report.
    #[test]
    fn a_bot_reports_its_look_and_the_players_near() {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut s = Server::new(256, 32, 1, rx);
            s.looks = vec!["ape chimp blue".into(), "ape gorilla white".into()];
            s.run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false))
        });
        let h = World::new(256, 32, 1).bodies[0].height(DVec3::Y);
        let mut bots: Vec<Bot> = ["one", "two"]
            .iter()
            .map(|n| {
                let (c, s) = local();
                tx.send(s).unwrap();
                Bot::new(n, c)
            })
            .collect();
        let mut two = bots.pop().unwrap();
        let mut one = bots.pop().unwrap();
        let t = std::thread::spawn(move || two.run(parse_script(&format!("spawn 2 {h} 0; wait 1.5")).unwrap(), None, |_| {}));
        let mut out = Vec::new();
        one.run(parse_script(&format!("spawn 0 {h} 0; wait 1; report")).unwrap(), None, |l| out.push(l));
        t.join().unwrap();
        let report = out.iter().find(|l| l.contains("\"pos\"")).expect("a report");
        let want = ["ape chimp blue", "ape gorilla white"][engine::net::look_of(1, "one", 2)];
        assert!(report.contains(&format!("\"look\":\"{want}\"")), "{report}");
        assert!(report.contains("\"near\":1"), "{report}");
    }

    /// ADR 0443: `look` at a cable cell asks the server for its reading, in the next report; a cable between an empty
    /// flywheel and a lamp carries nothing of its 3600 W; a ground look carries none.
    #[test]
    fn a_bot_looking_at_a_cable_reports_its_reading() {
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::new(256, 32, 1, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let h = World::new(256, 32, 1).bodies[0].height(DVec3::Y);
        let (c, s) = local();
        tx.send(s).unwrap();
        let mut bot = Bot::new("one", c);
        let id = |n: &str| engine::blocks::BLOCKS.id(n);
        let script = format!("spawn 0 {h} 0; wait 0.5; place 1 0.5 0 {}; place 2 0.5 0 {}; place 3 0.5 0 {}; wait 2.5; look 2 0.5 0; wait 0.5; report; look 0 -1 0; wait 0.5; report", id("electric flywheel"), id("copper cable"), id("electric lamp"));
        let mut out = Vec::new();
        bot.run(parse_script(&script).unwrap(), None, |l| out.push(l));
        let reports: Vec<&String> = out.iter().filter(|l| l.contains("\"pos\"")).collect();
        assert!(reports.len() == 2 && reports[0].contains("\"cable\":[0.0,3600.0,0.0,0]"), "{reports:?}");
        assert!(reports[1].contains("\"cable\":null"), "a look at no cable carries none: {}", reports[1]);
    }

    #[test]
    fn one_bot_digs_and_the_other_sees_the_hole() {
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::new(256, 32, 1, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let mut bots: Vec<Bot> = ["digger", "watcher"]
            .iter()
            .map(|n| {
                let (c, s) = local();
                tx.send(s).unwrap();
                Bot::new(n, c)
            })
            .collect();
        let watcher = bots.pop().unwrap();
        let mut digger = bots.pop().unwrap();
        // Digger at the +y pole, watcher 2 m aside: the digger makes a 2-deep hole by its feet; the watcher reads it
        // from the deltas (offsets aim at a column's middle, not its corner).
        let h = World::new(256, 32, 1).bodies[0].height(DVec3::Y);
        let w = std::thread::spawn(move || {
            let mut watcher = watcher;
            let mut out = Vec::new();
            watcher.run(parse_script(&format!("spawn 2 {h} 0; wait 0.5; block -1.75 -0.5 0.25; block -1.75 -1.5 0.25; report")).unwrap(), None, |l| out.push(l));
            out
        });
        let mut dout = Vec::new();
        digger.run(parse_script(&format!("spawn 0 {h} 0; wait 0.2; dig 0.25 -0.5 0.25; dig 0.25 -1.5 0.25; wait 0.2; block 0.25 -0.5 0.25; report; wait 1")).unwrap(), None, |l| dout.push(l));
        let (wchat, wout): (Vec<String>, Vec<String>) = w.join().unwrap().into_iter().partition(|l| l.contains("\"chat\""));
        let dout: Vec<String> = dout.into_iter().filter(|l| !l.contains("\"chat\"")).collect();
        assert!(wchat.iter().any(|l| l.contains("digger joined")), "{wchat:?}");
        assert!(dout[0].contains("\"material\":0"), "{dout:?}");
        assert!(wout[0].contains("\"material\":0") && wout[1].contains("\"material\":0"), "{wout:?}");
        assert!(wout[2].contains("\"players\":2") && wout[2].contains("\"edits_applied\":2"), "{wout:?}");
    }

    /// Breath (draft breath): on the sea bed a survival bot loses it in 30 s, then health; on land, back in 2 s.
    #[test]
    fn a_bot_under_water_loses_its_breath_then_health_and_air_brings_it_back() {
        let w = World::new(256, 32, 1);
        let b = &w.bodies[0];
        let sea = b.layer_r(b.sea.unwrap());
        let dirs = || (0..20000).map(|k| { let z = 1.0 - (k as f64 + 0.5) / 10000.0; let a = k as f64 * 2.399963; let r = (1.0 - z * z).sqrt(); DVec3::new(r * a.cos(), r * a.sin(), z) });
        let d = dirs().find(|d| b.height(*d) < sea - 4.0).expect("a sea");
        let land = dirs().find(|d| b.height(*d) > sea + 6.0).expect("land");
        let (deep, dry) = (b.centre + d * (b.height(d) + 0.1), b.centre + land * (b.height(land) + 1.0));
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::new(256, 32, 1, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let (c, sv) = local();
        tx.send(sv).unwrap();
        let mut bot = Bot::new("diver", c);
        let mut out = Vec::new();
        let script = format!(
            "say /playmode survival; spawn {} {} {}; walk 0 0 0; wait 33; report; spawn {} {} {}; walk 0 0 0; wait 2.5; report",
            deep.x, deep.y, deep.z, dry.x, dry.y, dry.z
        );
        bot.run(parse_script(&script).unwrap(), None, |l| out.push(l));
        let vitals = |l: &str| -> Vec<u8> { l.split("\"vitals\":[").nth(1).unwrap().split(']').next().unwrap().split(',').map(|x| x.parse().unwrap()).collect() };
        let r: Vec<Vec<u8>> = out.iter().filter(|l| l.contains("\"vitals\"")).map(|l| vitals(l)).collect();
        assert_eq!(r.len(), 2, "{out:?}");
        assert!(r[0][2] == 0 && r[0][0] < 20, "under: no breath, health going: {:?}", r[0]);
        // (a point may still go in the tick between the report and the teleport)
        assert!(r[1][2] == 20 && r[1][0] + 1 >= r[0][0], "out: the breath back, no more health gone: {:?} {:?}", r[0], r[1]);
    }

    /// Flint (ADR 0097): a survival bot digs a flint-holding gravel cell for its time, then has gravel and flint.
    #[test]
    fn a_survival_bot_digs_flint_out_of_gravel() {
        let w = World::baked(1536, 32, 7);
        let b = &w.bodies[0];
        let (gravel, flint) = (engine::blocks::BLOCKS.id("gravel"), engine::items::ITEMS.named("flint").unwrap());
        let sea = b.sea.unwrap();
        let cell = (0..6u8)
            .flat_map(|f| (40..b.n - 40).step_by(3).flat_map(move |i| (40..b.n - 40).step_by(3).map(move |j| (f, i, j))))
            .find_map(|(f, i, j)| {
                let top = w.air_over_ground(0, b.dir(f as usize, i as f64 + 0.5, j as f64 + 0.5));
                let c = engine::world::Block { pos: top.pos - glam::IVec3::Z, ..top };
                (c.pos.z as f64 > sea && w.block(c) == gravel && engine::edit::held(&w, c, gravel) == Some(flint)).then_some(c)
            })
            .expect("a gravel cell with flint");
        let up = b.dir(cell.face as usize, cell.pos.x as f64 + 0.5, cell.pos.y as f64 + 0.5);
        let centre = w.block_centre(cell);
        let feet = centre + up * 2.0;
        let d = centre - feet;
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::baked(1536, 32, 7, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let (c, s) = local();
        tx.send(s).unwrap();
        let mut bot = Bot::new("knapper", c);
        let mut out = Vec::new();
        let script = format!("wait 0.5; say /playmode survival; spawn {} {} {}; wait 0.5; dig {} {} {}; wait 0.5; walk {} {} {}; wait 3; slots", feet.x, feet.y, feet.z, d.x, d.y, d.z, d.x, d.y, d.z);
        bot.run(parse_script(&script).unwrap(), None, |l| out.push(l));
        let line = out.iter().find(|l| l.contains("\"slots\"")).expect("a slots line");
        assert!(line.contains("\"flint\",1") && line.contains("\"gravel\",1"), "{line} ({} refused)", bot.refused);
    }

    /// Journal ticks (ADR 0405): flint's entry is done once held, not before; no entry for a thing never held.
    #[test]
    fn a_survival_bot_has_an_entry_done_once_it_holds_its_thing() {
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::new(256, 32, 1, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let (c, s) = local();
        tx.send(s).unwrap();
        let mut bot = Bot::new("learner", c);
        let h = World::new(256, 32, 1).bodies[0].height(DVec3::Y);
        let mut out = Vec::new();
        let script = format!("wait 0.5; say /playmode survival; spawn 0.25 {h} 0.25; wait 0.5; report; say /give flint 1; wait 1; report");
        bot.run(parse_script(&script).unwrap(), None, |l| out.push(l));
        let reports: Vec<&String> = out.iter().filter(|l| l.contains("\"journal\"")).collect();
        assert!(!reports[0].contains("\"flint\":\"known\""), "{out:?}");
        assert!(reports[1].contains("\"flint\":\"known\"") && !reports[1].contains("\"clay\":"), "{out:?}");
    }

    /// Crafting end to end (ADR 0140, 0213): flint over logs in the 2 x 2, a workbench placed and used, a copper pick
    /// head over a stick, then a pick digs copper (grade 2), one use less.
    #[test]
    fn a_survival_bot_makes_a_workbench_then_a_copper_pick_at_it_and_digs_copper() {
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::new(256, 32, 1, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let (c, s) = local();
        tx.send(s).unwrap();
        let mut bot = Bot::new("smith", c);
        let w = World::new(256, 32, 1);
        let h = w.bodies[0].height(DVec3::Y);
        let (d, at) = ("1.0 -0.5 0.25", w.block_at(DVec3::new(1.25, h - 0.5, 0.5)));
        let (bench, wb) = ("-1.5 0.5 0.25", engine::blocks::BLOCKS.id("workbench"));
        let g = engine::items::CRAFT_AT;
        let script = format!(
            "wait 0.5; say /playmode survival; spawn 0.25 {h} 0.25; wait 0.5; say /place copper {} {} {} {}; say /give oak_log 2; say /give flint 2; wait 0.5; \
             move 1 {} 1; move 1 {} 1; move 0 {} 1; move 0 {} 1; wait 0.5; craft; wait 0.5; slots; \
             place {bench} {wb}; wait 0.5; block {bench}; use {bench}; say /give copper_pick_head 1; say /give stick 1; wait 0.5; \
             move 0 {} 1; move 1 {} 1; wait 0.5; craft; wait 0.5; slots; hold 0; dig {d}; wait 0.5; slots; block {d}",
            at.face, at.pos.x, at.pos.y, at.pos.z, g, g + 1, g + 3, g + 4, g + 2, g + 5
        );
        let mut out = Vec::new();
        bot.run(parse_script(&script).unwrap(), None, |l| out.push(l));
        let slots: Vec<&String> = out.iter().filter(|l| l.contains("\"slots\"")).collect();
        let blocks: Vec<&String> = out.iter().filter(|l| l.contains("\"material\"")).collect();
        let uses = ITEMS.get(ITEMS.named("copper pick").unwrap()).unwrap().tool.as_ref().unwrap().uses;
        assert!(slots[0].contains("[0,\"workbench\",1]") && !slots[0].contains("log") && !slots[0].contains("flint"), "{out:?}");
        assert!(blocks[0].contains(&format!("\"material\":{wb}")), "placed: {out:?}");
        assert!(slots[1].contains(&format!("[0,\"copper pick\",1,{uses}]")) && !slots[1].contains("head") && !slots[1].contains("stick") && !slots[1].contains("workbench"), "{out:?}");
        assert!(slots[2].contains(&format!("[0,\"copper pick\",1,{}]", uses - 1)), "{out:?} ({} refused)", bot.refused);
        assert!(blocks[1].contains("\"material\":0"), "{out:?}");
        assert!(parse("craft 3").unwrap() == Some(Cmd::Craft(3)) && parse("craft").unwrap() == Some(Cmd::Craft(1)) && parse("close").unwrap() == Some(Cmd::Close));
        assert!(parse("craft copper pick").is_err(), "crafting by name is gone");
    }

    /// Copper age (ADR 0141): with logs, clay, malachite rubble and a stick, a bot makes a workbench and crucible and a
    /// pick head's mould (ADR 0323); melted ingots cast a head: a copper pick that digs (ADR 0283).
    #[test]
    fn a_survival_bot_melts_gravel_casts_a_head_and_digs_with_the_pick() {
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::new(256, 32, 1, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let (c, s) = local();
        tx.send(s).unwrap();
        let mut bot = Bot::new("founder", c);
        let w = World::new(256, 32, 1);
        let h = w.bodies[0].height(DVec3::Y);
        let (d, at) = ("1.0 -0.5 0.25", w.block_at(DVec3::new(1.25, h - 0.5, 0.5)));
        let (bench, wb) = ("-1.5 0.5 0.25", engine::blocks::BLOCKS.id("workbench"));
        // a campfire with a crucible in it (ADR 0324)
        let (cru, cb) = ("0.25 0.5 -1.5", engine::blocks::BLOCKS.id("campfire"));
        let g = engine::items::CRAFT_AT;
        let script = format!(
            "wait 0.5; say /playmode survival; spawn 0.25 {h} 0.25; wait 0.5; say /place copper {} {} {} {}; \
             say /give oak_log 4; say /give campfire 1; say /give malachite_rubble 2; say /give stick 1; say /give flint 2; wait 0.5; \
             move 4 {g} 1; move 4 {} 1; move 0 {} 1; move 0 {} 1; wait 0.5; craft; wait 0.5; place {bench} {wb}; wait 0.5; use {bench}; wait 0.3; \
             place {cru} {cb}; wait 0.5; block {cru}; \
             say /give crucible 1; say /give pick_head_mould 1; wait 0.5; slots; \
             use {cru}; wait 0.3; put 1 {cru} 5 1; put 2 {cru} 0 2; put 0 {cru} 1 2; put 4 {cru} 2 1; say /give bow_drill 1; say /give tinder 1; wait 0.5; hold 0; strike {cru}; wait 0.3; drop 0 1; wait 40; furnace; \
             take {cru} 3 5 2; wait 0.3; put 5 {cru} 0 2; wait 6; furnace; take {cru} 3 6 1; wait 0.3; \
             move 6 {g} 1; move 3 {} 1; wait 0.5; craft; wait 0.5; slots; hold 0; dig {d}; wait 0.5; slots; block {d}",
            at.face, at.pos.x, at.pos.y, at.pos.z, g + 1, g + 3, g + 4, g + 3
        );
        let mut out = Vec::new();
        bot.run(parse_script(&script).unwrap(), None, |l| out.push(l));
        let slots: Vec<&String> = out.iter().filter(|l| l.contains("\"slots\"") && !l.contains("furnace")).collect();
        let furnace: Vec<&String> = out.iter().filter(|l| l.contains("\"furnace\"")).collect();
        let blocks: Vec<&String> = out.iter().filter(|l| l.contains("\"material\"")).collect();
        let uses = ITEMS.get(ITEMS.named("copper pick").unwrap()).unwrap().tool.as_ref().unwrap().uses;
        assert!(blocks[0].contains(&format!("\"material\":{cb}")), "the campfire placed: {out:?}");
        assert!(slots[0].contains("\"pick head mould\",1") && slots[0].contains("\"crucible\",1"), "{out:?}");
        assert!(furnace[0].contains("[3,\"copper ingot\",2]") && !furnace[0].contains("malachite") && furnace[0].contains("\"burning\":true"), "{out:?}");
        assert!(furnace[1].contains("[3,\"copper pick head\",1]") && furnace[1].contains("[2,\"pick head mould\",1]"), "{out:?}");
        assert!(slots[1].contains(&format!("\"copper pick\",1,{uses}]")) && !slots[1].contains("head"), "{out:?}");
        assert!(slots[2].contains(&format!("\"copper pick\",1,{}]", uses - 1)), "{out:?} ({} refused)", bot.refused);
        assert!(blocks[1].contains("\"material\":0"), "{out:?}");
    }

    /// Draft ADR tin-and-bronze: copper in slot 4, tin in the first, of a crucible campfire (ADR 0324): bronze.
    #[test]
    fn a_survival_bot_alloys_bronze_through_the_second_input() {
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::new(256, 32, 1, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let (c, s) = local();
        tx.send(s).unwrap();
        let mut bot = Bot::new("alloyer", c);
        let w = World::new(256, 32, 1);
        let h = w.bodies[0].height(DVec3::Y);
        let (d, at) = ("1.0 -0.5 0.25", w.block_at(DVec3::new(1.25, h - 0.5, 0.5)));
        let script = format!(
            "wait 0.5; say /playmode survival; spawn 0.25 {h} 0.25; wait 0.5; say /place campfire {} {} {} {}; \
             say /give copper_ingot 3; say /give tin_ingot 1; say /give oak_log 1; say /give crucible 1; wait 0.5; \
             use {d}; wait 0.3; put 3 {d} 5 1; put 0 {d} 4 3; put 1 {d} 0 1; put 2 {d} 1 1; say /give bow_drill 1; say /give tinder 1; wait 0.5; hold 0; strike {d}; wait 36; furnace",
            at.face, at.pos.x, at.pos.y, at.pos.z
        );
        let mut out = Vec::new();
        bot.run(parse_script(&script).unwrap(), None, |l| out.push(l));
        let f = out.iter().find(|l| l.contains("\"furnace\"")).expect("a furnace line");
        assert!(f.contains("[3,\"bronze ingot\",4]") && !f.contains("tin") && !f.contains("copper"), "{out:?}");
    }

    /// Prospecting (ADR 0138): a copper hammer strikes granite by the feet, one JSON line answers (noise land: no ore,
    /// rock rings empty); a strike within a second is ignored, and each answer costs the hammer a use.
    #[test]
    fn a_survival_bot_prospects_and_prints_the_answer() {
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::new(256, 32, 1, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let (c, s) = local();
        tx.send(s).unwrap();
        let mut bot = Bot::new("prospector", c);
        let w = World::new(256, 32, 1);
        let h = w.bodies[0].height(DVec3::Y);
        let (d, at) = ("1.0 -0.5 0.25", w.block_at(DVec3::new(1.25, h - 0.5, 0.5)));
        let mut out = Vec::new();
        let script = format!("wait 0.5; say /playmode survival; spawn 0.25 {h} 0.25; wait 0.5; say /place granite {} {} {} {}; say /give copper_hammer 1; hold 0; wait 0.5; prospect {d}; strike {d}; wait 1.1; prospect {d}; wait 0.5; slots", at.face, at.pos.x, at.pos.y, at.pos.z);
        bot.run(parse_script(&script).unwrap(), None, |l| out.push(l));
        let heard: Vec<&String> = out.iter().filter(|l| l.contains("\"prospect\"")).collect();
        assert_eq!(heard.len(), 2, "{out:?}");
        assert!(heard.iter().all(|l| l.contains("\"prospect\":[]")), "{out:?}");
        let uses = ITEMS.get(ITEMS.named("copper hammer").unwrap()).unwrap().tool.as_ref().unwrap().uses;
        assert!(out.last().unwrap().contains(&format!("[0,\"copper hammer\",1,{}]", uses - 2)), "{out:?}");
    }

    /// Bearing (ADR 0242): lead lies 20 m east of spawn, 5 m down; a copper hammer (36 m) bot strikes granite, walks 7
    /// m toward each answer, and ends over it.
    #[test]
    fn a_bot_follows_the_bearing_to_a_body() {
        use engine::ore::{OreBody, MINERALS};
        let mut w = World::new(256, 32, 1);
        let b = &w.bodies[0];
        let h = b.height(DVec3::Y);
        // east at the +y pole is -x (the compass: north +z)
        let q = DVec3::new(-20.0, h - 5.0, 0.25);
        let (f, i, j) = b.locate(q);
        let lead = MINERALS.kinds.iter().position(|k| k.name == "lead pocket").unwrap() as u16;
        let lump = OreBody { kind: lead, face: f as u8, at: DVec3::new(i, j, b.layer_of(q.length())), a: 2.5, b: 2.5, h: 2.5, angle: 0.0 };
        w.body_mut(0).set_ores(vec![lump]);
        w.open_ledger();
        // granite at the top of the ground along the way, to strike
        for x in -26..=3 {
            for z in -3..=3 {
                let top = w.air_over_ground(0, DVec3::new(x as f64 + 0.5, h, z as f64 + 0.5).normalize());
                w.set_block(engine::world::Block { pos: top.pos - glam::IVec3::Z, ..top }, engine::blocks::BLOCKS.id("granite"));
            }
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::with_world(w, 1, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let (c, s) = local();
        tx.send(s).unwrap();
        let mut bot = Bot::new("prospector", c);
        let step = "prospect 0 -0.5 0; follow 7; wait 1.2"; // a strike within a second of the last is not answered: the wait spans it even when follow does not walk and the server runs slow under load
        let script = format!("wait 0.5; say /playmode survival; spawn 0.25 {} 0.25; wait 0.5; say /give copper_hammer 1; hold 0; walk 0 0 0.5; wait 1; {step}; {step}; {step}; prospect 0 -0.5 0; report", h + 1.0);
        let mut out = Vec::new();
        bot.run(parse_script(&script).unwrap(), None, |l| out.push(l));
        let heard: Vec<&String> = out.iter().filter(|l| l.contains("\"prospect\"")).collect();
        eprintln!("{}", heard.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
        assert_eq!(heard.len(), 4, "{out:?}");
        assert!(heard[0].contains("[\"Lead ") && heard[0].contains("m EAST, "), "{out:?}");
        assert!(heard[3].contains("m DOWN\"]") && heard[3].contains("\"way\":null"), "{out:?}");
        let end = bot.pos;
        assert!((end - DVec3::new(-20.0, end.y, 0.25)).length() < 6.0, "ends over the lump: {end}");
    }

    /// Bot drives items (ADR 0074): given stone, moves some along its slots, throws some, reports its holdings.
    #[test]
    fn a_bot_moves_throws_and_reports_its_slots() {
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::new(256, 32, 1, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let (c, s) = local();
        tx.send(s).unwrap();
        let mut b = Bot::new("hauler", c);
        let mut out = Vec::new();
        b.run(parse_script("wait 0.5; say /give stone 10; wait 0.3; move 0 4 3; drop 0 2; grab blue lamp 2 64; wait 0.3; slots").unwrap(), None, |l| out.push(l));
        let line = out.iter().find(|l| l.contains("\"slots\"")).expect("a slots line");
        assert!(line.contains("[0,\"stone\",5]") && line.contains("[4,\"stone\",3]") && line.contains("[2,\"blue lamp\",64]"), "{line}");
    }

    /// Sprint by script (ADR 0118): over the same 60 ticks from the same spawn, a sprinter covers half as much ground
    /// again as a walker (ticks, not seconds); a crouched one covers `phys::CROUCH` of that (ADR 0307).
    #[test]
    fn a_sprinting_bot_covers_half_as_much_again_and_a_crouching_one_less() {
        let covered = |sprint: bool, crouch: bool| {
            let (tx, rx) = channel();
            let mut s = Server::new(256, 32, 1, rx);
            let (c, sv) = local();
            tx.send(sv).unwrap();
            let mut b = Bot::new("runner", c);
            let tick = |b: &mut Bot, s: &mut Server, n: usize| {
                for _ in 0..n {
                    b.tick();
                    s.tick();
                }
            };
            tick(&mut b, &mut s, 20);
            b.exec(&Cmd::Say("/playmode survival".into()));
            b.exec(&Cmd::Sprint(sprint));
            b.exec(&Cmd::Crouch(crouch));
            tick(&mut b, &mut s, 40);
            let from = b.pos;
            b.exec(&Cmd::Walk(DVec3::X * 30.0));
            tick(&mut b, &mut s, 60);
            (b.pos - from).reject_from(phys::up(b.world.as_ref().unwrap(), b.pos)).length()
        };
        let (walk, sprint, crouch) = (covered(false, false), covered(true, false), covered(true, true));
        eprintln!("60 ticks: walked {walk:.2} m, sprinted {sprint:.2} m, crouched {crouch:.2} m");
        assert!((sprint / walk - 1.5).abs() < 0.1, "walked {walk:.2} m, sprinted {sprint:.2} m");
        assert!((crouch / walk - phys::CROUCH).abs() < 0.05, "walked {walk:.2} m, crouched {crouch:.2} m");
    }

    /// Swim (ADR 0118): a sprinting bot dropped in the sea swims 15 m across at the stroke's speed.
    #[test]
    fn a_sprinting_bot_swims_across_the_sea() {
        let w = World::new(256, 32, 1);
        let b = &w.bodies[0];
        let sea = b.radius - engine::world::SEA_DEPTH;
        // a way 15 m long over sea at least 3 m deep
        let (d, way) = (0..4000)
            .map(|k| {
                let z = 1.0 - 2.0 * (k as f64 + 0.5) / 4000.0;
                let t = k as f64 * 2.4;
                DVec3::new((1.0 - z * z).sqrt() * t.cos(), z, (1.0 - z * z).sqrt() * t.sin())
            })
            .find_map(|d| {
                let a = phys::tangent(DVec3::X, d, DVec3::Z);
                (0..=18).all(|k| b.height((d * sea + a * k as f64).normalize()) < sea - 3.0).then_some((d, a))
            })
            .expect("open sea");
        let (at, go) = (b.centre + d * (sea - 1.0), way * 15.0);
        // the server stepped by hand, a tick for each of the bot's (ticks, not seconds: the review of ADR 0118)
        let (tx, rx) = channel();
        let mut s = Server::new(256, 32, 1, rx);
        let (c, sv) = local();
        tx.send(sv).unwrap();
        let mut bot = Bot::new("swimmer", c);
        let tick = |b: &mut Bot, s: &mut Server| {
            b.tick();
            s.tick();
        };
        for _ in 0..20 {
            tick(&mut bot, &mut s);
        }
        bot.exec(&Cmd::Spawn(at));
        bot.exec(&Cmd::Sprint(true));
        for _ in 0..20 {
            tick(&mut bot, &mut s);
        }
        let from = bot.pos;
        bot.exec(&Cmd::Walk(go));
        let mut n = 0;
        while bot.target.is_some() && n < 1000 {
            tick(&mut bot, &mut s);
            n += 1;
        }
        let secs = n as f64 / TICK_HZ;
        let up = phys::up(bot.world.as_ref().unwrap(), bot.pos);
        let crossed = (bot.pos - from).reject_from(up).length();
        eprintln!("swam {crossed:.2} m in {n} ticks ({secs:.2} s)");
        assert!(bot.notes.iter().all(|l| !l.contains("gave up")) && crossed > 14.0, "{crossed} m in {n} ticks: {:?}", bot.notes);
        assert!(secs < 15.0 / phys::SWIM_SLOW, "faster than the slow swim: {secs} s");
        // the down key held standing still dives, and let go it comes up again
        let depth = |b: &Bot| sea - (b.pos - w.bodies[0].centre).length();
        let floats = depth(&bot);
        let mut dives = [0.0; 2];
        for (k, down) in [true, false].into_iter().enumerate() {
            bot.exec(&Cmd::Crouch(down));
            for _ in 0..if down { 30 } else { 60 } {
                tick(&mut bot, &mut s);
            }
            dives[k] = depth(&bot);
        }
        assert!(dives[0] > floats + 1.0 && dives[1] < dives[0] - 0.3, "{floats} then {dives:?}");
    }

    /// On the conformal grid (generation 13 on, ADR 0131; a world of `OLDEST`, whose land has the walks) a bot walks over a face edge and through a cube corner, where
    /// three faces meet and the blocks are smallest: it gets there, stands in no block and is on the ground.
    #[test]
    fn a_bot_walks_over_a_face_edge_and_through_a_corner_on_the_conformal_grid() {
        let world = Server::baked_warp(256, 64, 3, 0.0, engine::world::OLDEST, channel().1).world;
        let b = &world.bodies[0];
        assert_eq!(b.warp, 1.0);
        let n = b.n as f64;
        // a way through a point of the grid's edges, from `inside` columns in on face f to as far past it, on land
        let sea = b.radius - engine::world::SEA_DEPTH + 1.0;
        let dry = |d: DVec3| b.top(d) > sea;
        let way = |f: usize, at: (f64, f64), from: (f64, f64)| {
            let (p, a) = (b.dir(f, at.0, at.1), b.dir(f, from.0, from.1));
            let to = (p * 2.0 - a).normalize();
            // (and gentle: no ledge over a jump on the way)
            let tops: Vec<f64> = (0..=12).map(|k| b.top(a.lerp(to, k as f64 / 12.0).normalize())).collect();
            let level = tops.iter().fold(f64::MIN, |m, &t| m.max(t)) - tops.iter().fold(f64::MAX, |m, &t| m.min(t)) < 2.0 && tops.windows(2).all(|w| (w[1] - w[0]).abs() < 0.8);
            (dry(a) && dry(p) && dry(to) && level).then_some((a, to))
        };
        // Over a face edge (6 columns either side); through a cube corner diagonally, 5 columns in to beyond.
        let edge = (0..6)
            .flat_map(|f| (0..b.n - 32).flat_map(move |k| {
                // (from the edge's middle out)
                let k = n / 2.0 + if k % 2 == 0 { 1.0 } else { -1.0 } * (k / 2) as f64;
                [((n, k), (n - 6.0, k)), ((0.0, k), (6.0, k)), ((k, n), (k, n - 6.0)), ((k, 0.0), (k, 6.0))].map(move |e| (f, e))
            }))
            .find_map(|(f, (at, from))| way(f, at, from))
            .expect("land over an edge");
        let corner = (0..6).flat_map(|f| [(0.0, 0.0), (n, 0.0), (0.0, n), (n, n)].map(move |c| (f, c))).find_map(|(f, (ci, cj))| way(f, (ci, cj), (ci + if ci == 0.0 { 5.0 } else { -5.0 }, cj + if cj == 0.0 { 5.0 } else { -5.0 }))).expect("land at a corner");
        for (name, (from, to)) in [("edge", edge), ("corner", corner)] {
            let (tx, rx) = channel();
            let mut s = Server::baked_warp(256, 64, 3, 0.0, engine::world::OLDEST, rx);
            let (c, sv) = local();
            tx.send(sv).unwrap();
            let mut bot = Bot::new(name, c);
            let tick = |b: &mut Bot, s: &mut Server, n: usize| {
                for _ in 0..n {
                    b.tick();
                    s.tick();
                }
            };
            tick(&mut bot, &mut s, 20);
            let at = b.centre + from * (b.top(from) + 1.0);
            let goal = b.centre + to * b.top(to);
            bot.exec(&Cmd::Spawn(at));
            tick(&mut bot, &mut s, 40);
            bot.exec(&Cmd::Walk(goal - bot.pos));
            let mut k = 0;
            while bot.target.is_some() && k < 2000 {
                tick(&mut bot, &mut s, 1);
                k += 1;
            }
            tick(&mut bot, &mut s, 30);
            let w = bot.world.as_ref().unwrap();
            let up = phys::up(w, bot.pos);
            let off = (bot.pos - goal).reject_from(up).length();
            assert!(bot.notes.iter().all(|l| !l.contains("gave up")) && off < 1.5, "{name}: {off:.2} m short of the goal after {k} ticks: {:?}", bot.notes);
            assert!(!phys::blocked(w, bot.pos) && phys::blocked(w, bot.pos - up * 0.05), "{name}: feet on the ground at {:?}", bot.pos);
        }
    }

    #[test]
    fn a_bot_lands_and_walks_ten_metres_over_the_ground() {
        let (tx, rx) = channel();
        std::thread::spawn(move || Server::new(256, 32, 1, rx).run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false)));
        let (c, s) = local();
        tx.send(s).unwrap();
        let mut b = Bot::new("walker", c);
        let mut out = Vec::new();
        b.run(parse_script("wait 1").unwrap(), None, |l| out.push(l));
        let start = b.pos;
        b.run(parse_script("walk 10 0 0; wait 1.5").unwrap(), None, |l| out.push(l));
        let moved = b.pos - start;
        assert!(out.iter().all(|l| l.contains("\"chat\"")), "{out:?}");
        assert!((moved.x - 10.0).abs() < 1.0 && moved.z.abs() < 1.0, "moved {moved:?}");
        let w = b.world.as_ref().unwrap();
        let up = phys::up(w, b.pos);
        assert!(!phys::blocked(w, b.pos) && phys::blocked(w, b.pos - up * 0.05), "feet on the ground at {:?}", b.pos);
    }

    /// Death cost (draft): a bot on a leaf bed by a torch dies; its report gives the death mark and bed pos.
    #[test]
    fn a_bot_that_dies_reports_its_death_mark_and_wakes_on_its_bed() {
        let h = World::new(256, 32, 1).bodies[0].height(DVec3::Y);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut s = Server::new(256, 32, 1, rx);
            let w = &mut s.world;
            let bed = w.air_over_ground(0, (DVec3::Y * h + DVec3::X * 4.5).normalize());
            for z in 1..4 {
                w.set_block(engine::world::Block { pos: bed.pos + glam::IVec3::Z * z, ..bed }, 0);
            }
            w.set_block(bed, engine::blocks::BLOCKS.id("oak leaves"));
            w.set_block(engine::world::Block { pos: bed.pos + glam::IVec3::new(1, 0, 0), ..bed }, engine::blocks::BLOCKS.id("torch"));
            s.run(TICK_HZ, &std::sync::atomic::AtomicBool::new(false))
        });
        let (c, sv) = local();
        tx.send(sv).unwrap();
        let mut bot = Bot::new("sleeper", c);
        let mut out = Vec::new();
        let script = format!("spawn 0 {h} 0; say /playmode survival; walk 0 0 0; wait 0.5; use 4.5 0.5 0; say /give oak_log 5; wait 0.5; say /hurt 40; wait 1; report");
        bot.run(parse_script(&script).unwrap(), None, |l| out.push(l));
        let r = out.iter().find(|l| l.contains("\"death\"")).unwrap_or_else(|| panic!("{out:?}"));
        let num = |key: &str| -> Vec<f64> { r.split(&format!("\"{key}\":[")).nth(1).unwrap_or_else(|| panic!("{key} in {r}")).split(']').next().unwrap().split(',').map(|x| x.parse().unwrap()).collect() };
        let (pos, death, home) = (num("pos"), num("death"), num("home"));
        let at = |v: &[f64]| DVec3::new(v[0], v[1], v[2]);
        assert!(at(&death).distance(DVec3::new(0.0, h, 0.0)) < 2.0, "the death mark where it died: {r}");
        assert!(at(&pos).distance(at(&home)) < 2.0, "woke on its bed: {r}");
        assert!(at(&home).distance(DVec3::new(4.5, h, 0.0)) < 2.0, "the bed claimed: {r}");
    }

    /// ADR 0420: the BlockCutter's commands parse, and a shape's words give a preset turned and flipped as asked.
    #[test]
    fn the_cutters_commands_and_shapes() {
        use engine::cut::Shape;
        assert_eq!(parse("cut slab fy").unwrap(), Some(Cmd::Cut(vec!["slab".into(), "fy".into()])));
        assert_eq!(parse("design steps stairs ry").unwrap(), Some(Cmd::Design("steps".into(), vec!["stairs".into(), "ry".into()])));
        assert_eq!(parse("placecut 1 0 0").unwrap(), Some(Cmd::PlaceCut(DVec3::new(1.0, 0.0, 0.0))));
        let w = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let top = shape_of(&w("slab fy"), &[]).unwrap();
        assert!(top.get(0, 15, 0) && !top.get(0, 0, 0));
        let mine = vec![("steps".to_string(), Shape::preset("stairs").unwrap())];
        assert_eq!(shape_of(&w("steps rx"), &mine), Some(Shape::preset("stairs").unwrap().rotated(0)));
        assert_eq!(shape_of(&w("vslab"), &[]), Shape::preset("vertical slab"));
        assert!(shape_of(&w("cube"), &[]).is_none() && shape_of(&w("slab qq"), &[]).is_none());
    }

}
