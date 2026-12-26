//! The player protocol (ADR 0006). A client, a bot and the server all speak it; the transport is a pair of
//! channels, fed either directly (the local server in the same process) or by a TCP connection.
use crate::edit::Shape;
use crate::phys::Input;
use crate::world::Block;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};

pub const DEFAULT_PORT: u16 = 7777;
/// The wire's version (ADR [number at merge, 2026-12-03]): `Hello` and `Welcome` carry it; a peer of another one is
/// told `other_version`'s reason and let go. Raise it with every change to a message's layout,
/// or to what the ground is made of from it (a melt's stages).
/// (High, so no player id an older server put first in its Welcome, from 1 up, reads as this one.)
pub const PROTOCOL: u32 = 0x7A_005E;

impl ToServer {
    /// This build's first message.
    pub fn hello(name: String) -> Self {
        ToServer::Hello { name, version: PROTOCOL }
    }
}

/// The reason a client and a server of other wire versions part, None when they match.
pub fn other_version(server: u32, client: u32) -> Option<String> {
    let words = if server > client { "The server runs a newer version of the game: update yours" } else { "The server runs an older version than your game: try again once it is updated" };
    (server != client).then(|| words.into())
}

/// A recording's Hello from before the version (ADR [number at merge, 2026-12-03]) ends at its name: read as 0.
fn or_zero<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    Ok(u32::deserialize(d).unwrap_or(0))
}

/// A message of the wire. A frame that does not decode is first read as another build's first message
/// (`other_version`): its version, so the reader hands on a message that names it before the link closes.
pub trait Wire: DeserializeOwned {
    fn other_version(bytes: &[u8]) -> Option<Self>;
}

impl Wire for ToServer {
    /// None: a Hello ends at its version, so another build's (more after it) decodes whole.
    fn other_version(_: &[u8]) -> Option<Self> {
        None
    }
}

impl Wire for ToClient {
    fn other_version(bytes: &[u8]) -> Option<Self> {
        let ((variant, version), _) = postcard::take_from_bytes::<(u32, u32)>(bytes).ok()?;
        (variant == 0 && version != PROTOCOL).then(|| ToClient::Welcome { version, id: 0, seed: 0, bodies: Vec::new(), blocks: 0, items: 0, gen: 0 })
    }
}
pub const TICK_HZ: f64 = 20.0;
/// Columns a side of a cell of far water's coarse copy (`ToClient::FarWater`): 4 m, `liquid::TILE` / 4.
pub const FAR_CELL: i32 = 4;
/// How far from the player an edit may be; the server drops anything farther.
pub const REACH: f64 = 16.0;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum ToServer {
    /// First message: the player's name and the client's `PROTOCOL` (ADR [number at merge, 2026-12-03]). The version is
    /// last so older recordings read it as 0; anything new goes after, so another build's Hello is still read that far.
    Hello {
        name: String,
        #[serde(deserialize_with = "or_zero")]
        version: u32,
    },
    /// Fly or teleport: the position is taken as sent (creative mode; no check yet).
    Move { pos: [f64; 3], fwd: [f32; 3], pitch: f32 },
    /// Walk: the server moves the player with `phys::step` from this input every tick until a `Move`.
    Input(Input),
    /// Walk, predicted (ADR 0019): one input per physics step, numbered from `first`. The server takes each
    /// exactly once, in order, at most as fast as real time, and answers `You` with the last one it took.
    Steps { first: u32, inputs: Vec<Input> },
    /// Dig (`material` 0) or place a shape. All or none; answered by `Done` with the same `seq`, after the `Edits`
    /// carrying the changes. `put`: the turned block a single cell goes down as the client drew it (`edit::facing`,
    /// when `edit::turns_into` allows); None: the server turns it by the look.
    Edit { seq: u32, shape: Shape, material: u16, put: Option<u16> },
    /// Survival or creative (counts nothing). shortcut: anyone may switch; an operator role when servers go public.
    Creative(bool),
    /// The bucket (ADR 0020): `fill` scoops up to a block of water from the gap that holds block `at`, else
    /// the bucket is poured out into it. Answered by `Done` with the same `seq`, like an edit.
    Bucket { seq: u32, at: Block, fill: bool },
    /// A chat line, or a command when it starts with '/' (ADR 0023): the server answers a command to this
    /// player alone and passes any other line to everyone, with the sender's name.
    Chat(String),
    /// A dead player back at the spawn with full health and hunger (ADR 0040); nothing while alive.
    Respawn,
    /// The shape this survival player holds the dig on, or none (ADR 0034). The server counts time held (`edit::Hold`)
    /// and takes the `Edit` once it has had `edit::dig_time`; a shape left keeps its time for `edit::DIG_KEEP_S`.
    Dig(Option<Shape>),
    /// Send the baked map of this hash (ADR 0043; Terra's or Luna's, ADR 0070): `Welcome` named one this
    /// client has neither in memory nor on disk. Answered by `Map` pieces.
    Map(u64),
    /// Moves `n` of the stack in `from` to `to` (ADR 0074): each a holder and its slot (`items::Holder`; creative's
    /// grid takes an item id as its slot, the ground ahead none). The server checks reach, mode and the slots'
    /// rules and applies it whole or not at all (`items::shift`), then answers `Done` with the same `seq` and the
    /// slots as they now are; the client predicts it with the same rule.
    Items { seq: u32, from: (crate::items::Holder, u16), to: (crate::items::Holder, u16), n: u16 },
    /// Takes the pick-up lying in air cell `at` into the slots (ADR 0082): the server checks reach, that one lies
    /// there (`clutter::pickup_at`), was not taken and fits, then answers `Done` with the same `seq`.
    Take { seq: u32, at: crate::world::Block },
    /// The hotbar slot in hand, 0..8 (ADR 0110): the tool a survival dig uses (`items::tool`) and what a
    /// `Strike` strikes with. Sent on join and on every change of slot; the server takes slot 0 until it comes.
    Hand(u8),
    /// The place button on block `at` with a tool that strikes in hand (knapping is retired, ADR 0288): with a
    /// prospecting tool (`items::Tool::prospects`) it is a prospecting strike on hard rock: at most one
    /// every `items::PROSPECT_WAIT_S`, a use of the tool, answered with `ToClient::Prospect`.
    Strike(Block),
    /// `Steps` with each input's sprint bit (ADR 0118), which `Input`'s own bytes leave out so that recordings
    /// from before still read. `ToServer::steps` picks this or `Steps`; `unpacked` makes it a `Steps` again.
    Sprints { first: u32, inputs: Vec<(Input, bool)> },
    /// `Input` with its sprint bit (ADR 0118), for scripts: `ToServer::input` and `unpacked` as above.
    Sprint(Input, bool),
    /// Takes the crafting grid's output up to `n` times (ADR 0140; ADR 0139's make-by-name is gone):
    /// alive, either mode, the grid's cells (`items::CRAFT_AT`) holding the recipe of this name, the 3 x 3 only at a
    /// workbench (`Use`). Each make takes one item from every full cell and puts the output into the slots, all or
    /// nothing (`recipes::make`); it stops when the cells no longer hold it or the output has no room. The name
    /// guards against a grid that changed since the client drew its output. Answered by the slots (`Inventory`).
    Craft { recipe: String, n: u16 },
    /// Place button on block `at` that opens its window (`blocks::Def::window`, ADR 0140): alive, within
    /// `items::BENCH_REACH`; a workbench's grid is 3 x 3.
    Use(Block),
    /// Inventory closed: grid cells return to the slots (overflow at the feet); a `Use` window closes.
    Close,
    /// The grid recipe the assembler at `at` makes (`Recipes::assembly`'s name), or none ([draft]; it was a furnace's cast, ADR 0141):
    /// alive, within `items::BENCH_REACH`, an assembler there. Answered by its `Furnace`, and the slots of what it gave back.
    Choose { at: Block, cast: Option<String> },
    /// Eat food in hand (ADR 0210): alive, survival, a `feeds` item, not full. Answered by `Vitals`, `Inventory`.
    Eat,
    /// Eat from the pack, whatever is in hand: the stack `items::meal` picks. Else as `Eat`.
    Meal,
    /// Dig on animal `id` (ADR 0211): alive, in `herds::HIT_REACH`, one per `herds::HIT_WAIT_S`. Fist 1, a tool 2 + 2 a
    /// grade (flint 4), wears a use. Killed: its row's `meat` raw.
    Hit(u32),
    /// Cell of rigid body `id` (ADR 0226; bugs/2026-11-26_14-51-04): `material` `AIR` breaks the block at `at`, else
    /// places one, within `REACH`, alive. Survival pays and takes as a dig would. Answered by `Done`.
    Body { seq: u32, id: u32, at: [i32; 3], material: u16 },
    /// Dev telescope's watch point, or none (bugs/2026-11-29_15-30-09, docs/design/telescope.md): what is near it
    /// counts as near a creative or spectator player, within `SEE`. Ignored in survival.
    Watch(Option<[f64; 3]>),
    /// Charted map (globe.rs `State::masks`): kept by name beside the save, sent on join (bugs/2026-11-30_20-01-19).
    Charts(Vec<u8>),
    /// Dev tool beam (ADR draft-dev-tools): unit direction and wheel power while use is held, None let go. Clamped to
    /// `DEV_POWER`; fired each tick from the eye, for operators.
    Beam(Option<([f32; 3], f32)>),
    /// Grapple in hand (ADR 0402) holds block `at` from step `from`, or lets go (`Input::hook`).
    Hook { from: u32, at: Option<Block> },
    /// The dig (`take`) or the place button on cart `id` (ADR 0402), within `items::BENCH_REACH`, alive, no spectator: taken up as its item, what it
    /// carried laid there (not one ridden); or ridden (`Seat` answers), an ore cart's slots opened (`Chest`).
    Cart { id: u32, take: bool },
    /// Cut the block in the open BlockCutter's input (`items::CRAFT_AT`) into `shape` (ADR 0420): alive, a cutter
    /// opened by `Use` within `items::BENCH_REACH`, a block `cut::cuttable` takes. One in, one piece out. Answered by
    /// `Inventory`, `Cuts` if new.
    Cut { shape: crate::cut::Shape },
    /// Keep `shape` as this player's design named `name`, or forget it (None) (ADR 0420): a name of 1 to
    /// `cut::NAME` characters, at most `cut::DESIGNS` designs. Answered by `Designs`.
    Design { name: String, shape: Option<crate::cut::Shape> },
    /// The cable cell this player looks at, or none (ADR 0443): sent as it changes. The server keeps it while it is within
    /// `items::BENCH_REACH` of the feet when it comes (one further is ignored) and answers with `Cable`.
    Look(Option<Block>),
    /// The place button with a copper wrench on pipe cell `at` (the developer, 2026-12-13): alive, a wrench in
    /// hand, within `items::BENCH_REACH`, a copper or clear pipe there. It turns that one segment clear, or back.
    Wrench(Block),
    /// The prospecting drill's page: its finding saved to everyone's map (ADR 0475): alive, within `items::BENCH_REACH`, a hole done.
    Survey(Block),
    /// The finding saved at this drill's cell marked mined out on everyone's map, or not.
    Mined(Block, bool),
    /// The pole line between these two poles this player looks at ([draft], ADR 0517 as amended 2026-12-18): `Look` for a span,
    /// read as its own edge of the network and answered as `Cable` at the first pole; a `Look` after it ends it.
    LookSpan(Block, Block),
    /// The place button on the pole line between these two poles ([draft]): with the line coil or a pick in hand, alive and within
    /// `SPAN_REACH` of the line, that one span comes down and its coil goes into the slots.
    UseSpan(Block, Block),
    /// What the pilot of a camera drone does with it ([draft], `drone`): opened by `Use` on a drone console, answered by `Drone`.
    Drone(crate::drone::Order),
    /// The place button on cell `at` of rigid body `id` ([draft], `ship`): a flying ship's cockpit taken or let go, its door swung; alive,
    /// within `items::BENCH_REACH`.
    Touch { id: u32, at: [i32; 3] },
    /// The pilot picks where the autopilot flies ([draft]): a body by its row (the one it is at: land here), or none, flown by hand.
    Bound(Option<u16>),
    /// The pilot looks at where the ship can go ([0590]): answered by `ToClient::Ways`.
    Ways,
    /// The factory overview opened (ADR 0592, `factory`) on a body, or the nearest (None); closed: `open` false. Answered by `Factory` at
    /// once and once a second while open.
    Factory { open: bool, body: Option<u16>, item: Option<u16> },
    /// `Strike` with a prospecting tool set to one element (`ore::SOUGHT`): the answer is about that ore alone.
    Seek(Block, String),
    /// The pilot asks its computer to stop the ship beside what it looks at (ADR 0614, `ship::Beside`), or to let go of it.
    Match,
    /// The plane this player builds on both sides of (ADR 0614), or none any more.
    Mirror(Option<crate::mirror::Mirror>),
    /// The map shows the air of this body, not the home, or of none any more: answered by `ToClient::FarSky`.
    FarSky(Option<u16>),
    /// What this player's body does for others to see (ADR 0625, `gesture`'s bits), or 0 no more: sent on a change, passed on in `Mover::gesture`.
    Gesture(u8),
    /// What a player does with a rover (ADR 0627, `rover`): gets in or out, opens its rack, takes it up, or, its driver, where it is now.
    Rover(crate::rover::Order),
    /// The pilot turns the ship by hand (ADR 0639, `attitude`), what its computer holds it along meanwhile; None: the computer flies it upright.
    Steer(Option<crate::attitude::Hold>),
    /// The pilot picks the place where the autopilot comes down (ADR 0641, `site`): on a body by its row, `dir` from its middle. Flies there with `go`, else
    /// it asks what that takes (`ToClient::Site`).
    Land { body: u16, dir: [f64; 3], go: bool },
    /// The map's Launches view opens, with the gantry looked at, or closes (ADR 0657, `launches`): answered by `ToClient::Launches`, then once a second.
    Launches { open: bool, at: Option<Block> },
    /// Something set at a launch gantry from there.
    Gantry(Block, crate::launches::Set),
    /// An alarm ([draft], `alarms`, by its `Alarm::id`) is not to be told of again until what it is about has worked once more.
    Hush(u16, u16),
    /// Something set at an automatic switch ([draft], `signal`): answered by `ToClient::Signal`.
    Signal(Block, crate::signal::Ask),
    /// Something done with a blueprint ([draft], `blueprint`).
    Plan(crate::blueprint::Order),
    /// The dig button held at a star telescope aboard a ship in flight (its rigid body and the telescope's cell), or let go (`voyage`): what the
    /// look is on of the world ahead is searched for ores.
    Sight(Option<(u32, [i32; 3])>),
    /// What the sign in a cell is to say (`signs`): its lines with `|` between them, empty ones wipe it.
    Sign(Block, String),
    /// The look this player takes, by its model's name (`LOOKS`), as on the page of its ape; one the server has not is refused.
    Appear(String),
    /// Speaks to somebody (`people`, by the `Animal::id` they are sent as): answered by a card with what they say.
    Talk(u32),
    /// The overlays this player has on, a bit each (`overlay::Layer::bit`), answered by `ToClient::Overlay`.
    Overlays(u8),
    /// Asks what the chests of the world it is on hold together, or where this item lies ([draft], `stores`): answered by `ToClient::Stores`.
    Stores(Option<u16>),
    /// Puts what the pack's rows hold away into the chests within `stores::STASH_M` that hold the same ([draft]), but for the slots
    /// whose bit is set (the player's locked places): answered by a card.
    Stash(u64),
    /// The pack's next row into the hotbar, the rows going round, or the one before (`back`) ([draft], `items::turn_rows`): alive, no window open.
    Rows { back: bool },
    /// Asks what it did in this world so far ([draft], `tally`): answered by `ToClient::Tally`.
    Tally,
    /// Makes the next step of this upgrade out of what is in the pack (`boosts`): alive, itself and no drone. Answered by `ToClient::Boosts` and a card.
    /// The number is of the steps it has as it asks, so that a second press before the answer buys nothing more.
    Boost(crate::boosts::Kind, u8),
    /// This player shows the others what it looks at, `PING_M` away at most ([draft]): passed on as `ToClient::Ping`.
    Ping(PingAt),
    /// This player shares a waypoint with everyone playing ([draft]): passed on as `ToClient::Shared`.
    Share(Spot),
    /// The chest whose window this player has open is named (`stores::name`), empty: no more.
    Name(Block, String),
    /// This player turns a rule of the world on or off (`rules`): an admin's.
    Rule(crate::rules::Rule, bool),
    /// This player gives a blueprint or a book of them to everyone playing ([draft]): passed on as `ToClient::SharedPlan`. Last variant.
    SharePlan(crate::blueprint::Item),
}

/// What a player does with its body for the others to see (ADR 0625), a bit each. It changes nothing in the world: the player's
/// client says when one starts and ends, the server passes it on while it can be so (`Server::send_near`).
pub mod gesture {
    /// The arm up, waving.
    pub const WAVE: u8 = 1;
    /// The arm out along the look.
    pub const POINT: u8 = 2;
    /// Sitting on the ground.
    pub const SIT: u8 = 4;
    pub const ALL: u8 = WAVE | POINT | SIT;
    /// Each by the name a script and the wheel give it.
    pub const NAMES: [(&str, u8); 3] = [("wave", WAVE), ("point", POINT), ("sit", SIT)];
}

/// A dev tool's power, least and most (ADR draft-dev-tools): the wheel steps it by `DEV_STEP` a notch.
pub const DEV_POWER: (f32, f32) = (1.0, 10_000.0);
pub const DEV_STEP: f32 = 1.25;

impl ToServer {
    /// The predicted steps on the wire: `Sprints` when one of them sprints, else the old `Steps`.
    pub fn steps(first: u32, inputs: Vec<Input>) -> ToServer {
        if inputs.iter().any(|i| i.sprint) {
            ToServer::Sprints { first, inputs: inputs.into_iter().map(|i| (i, i.sprint)).collect() }
        } else {
            ToServer::Steps { first, inputs }
        }
    }
    /// A script's input on the wire: `Sprint` when it sprints, else the old `Input`.
    pub fn input(i: Input) -> ToServer {
        if i.sprint { ToServer::Sprint(i, true) } else { ToServer::Input(i) }
    }
    /// The sprint variants as `Steps` and `Input` with the bit set in each input; anything else as it is.
    pub fn unpacked(self) -> ToServer {
        match self {
            ToServer::Sprints { first, inputs } => ToServer::Steps { first, inputs: inputs.into_iter().map(|(i, sprint)| Input { sprint, ..i }).collect() },
            ToServer::Sprint(i, sprint) => ToServer::Input(Input { sprint, ..i }),
            m => m,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum ToClient {
    /// First message: the world is rebuilt from these numbers, then `Edits` brings what changed. `blocks` is
    /// the block registry's hash (`BLOCKS.hash`): a client from a build with other blocks refuses to play.
    /// `bodies`: every body of `data/bodies.toml` in row order (0163-n-bodies) as its columns per face edge
    /// and the hash of the baked map it stands on (ADR 0043, 0070), None for the seed's noise; a client that
    /// lacks a map asks for it (`fetch_map`). `items`: the item
    /// registry's hash (`ITEMS.hash`, ADR 0074), refused the same way as `blocks`. `gen`: the world's generation (`Body::gen`; from 1 the planet's grid
    /// goes down through the mantle, ADR 0152), which the client builds its world of (`World::of`).
    /// `version`: the server's `PROTOCOL`, first and in the first variant forever, so a client of another build reads
    /// it even when nothing after it decodes (`Wire::other_version`) and refuses with `other_version`'s reason.
    Welcome { version: u32, id: u32, seed: i32, bodies: Vec<(i32, Option<u64>)>, blocks: u64, items: u64, gen: u8 },
    /// The block and item files' text in force on the server (`live::apply`, ADR 0134): to everyone when the
    /// server reloads them, and before `Welcome` to a client that joins a server whose files are not the build's.
    Defs { blocks: String, items: String },
    /// A piece of the baked map's bytes (`Map::to_bytes`), in order, `pieces` in all.
    Map { piece: u32, pieces: u32, bytes: Vec<u8> },
    Edits(Vec<(Block, u16)>),
    Players(Vec<Player>),
    /// The answer to the `Edit` with this `seq`: applied, or refused whole (reach, size, inventory).
    Done { seq: u32, ok: bool },
    /// This player's whole physics state after the step numbered `step` of its `Steps` (0: none yet), every
    /// tick, and the world's time that poses the sky (ADR 0022). The client replays its later inputs from here
    /// (ADR 0019).
    /// `hunger`: the server's, exactly, after that step (ADR 0118): the client predicts it across its later steps
    /// with the same drain, so it refuses a sprint at the step the server will.
    /// `push`: `Player::push`, which the player's own bytes leave out.
    You { step: u32, me: crate::phys::Player, time: f64, warp: f64, hunger: f64, push: glam::DVec3, beside: Option<u32> },
    /// This player's mode, slots (`items::SLOTS`) and bucket water (`liquid::U` a block), sent on join, change and
    /// after every `Items`. shortcut: whole list (under 40 slots), not deltas.
    Inventory { creative: bool, slots: Vec<crate::items::Slot>, water: u32 },
    /// Piles that changed, each whole (none: it is gone); every pile on join (ADR 0074). shortcut: every pile
    /// goes to every client; by region, as entities, when littered faces make the list long.
    Piles(Vec<(Block, Vec<crate::items::Slot>)>),
    /// Water tiles (ADR 0020), each whole: `Col::tile` and its stored (floor, ceil, units) per gap. Sent when changed
    /// past the dead band, or settled; nearest first, within a byte budget.
    Water(Vec<(crate::liquid::Col, Vec<crate::liquid::ColWater>)>),
    /// Far water (ADR 0250): coarse copies of tiles past the whole tiles' reach, one per `FAR_CELL` x `FAR_CELL`
    /// columns over generation: mean surface (layers) and fluid. Empty: as generation gives.
    FarWater(Vec<(crate::liquid::Col, Vec<(u8, f32, u8)>)>),
    /// Wind sea on the open sea (ADR 0255, `waves::Waves`): `m` cells a face edge, and changed cells (`Waves::sent`,
    /// face m^2 + j m + i; Hs in 2 cm, period in 0.1 s, direction in 256ths of a turn). Never sent: calm.
    Waves { body: u16, m: u16, cells: Vec<(u32, [u8; 3])> },
    /// A line for the chat (ADR 0023): a player's words, an answer to a command, someone joining or leaving.
    Chat(String),
    /// This player's health, hunger and breath, 0 to `vitals::MAX` (ADR 0040), and its death while dead; on join and
    /// HUD change. `core`: body temperature, tenths of a degree C (ADR 0296).
    Vitals { health: u8, hunger: u8, breath: u8, dead: Option<String>, core: i16 },
    /// Another player's dig (ADR 0034): the shape, the share of it done when this was sent and the share it
    /// gains a second (the client runs the cracks on from those), or none when it stopped or finished.
    Digging { id: u32, at: Option<(Shape, f32, f32)> },
    /// Live air where this player stands (W3, `weather::Weather::here`), every `AIR_EVERY` ticks on a climate planet;
    /// none on a body without an air grid (Luna, ADR 0431).
    Air(Option<crate::weather::Here>),
    /// The creature kinds by index (rows of `data/creatures.toml`), once on join (ADR 0083).
    Kinds(Vec<String>),
    /// The animals near this player that are new to it or changed, and those it no longer sees (ADR 0083).
    Animals { seen: Vec<Animal>, gone: Vec<u32> },
    /// Pick-ups taken (ADR 0082): the cell each lay in and the year (`clutter::year`), or `clutter::BACK`; every one on join.
    /// shortcut: every mark to every client, as the piles.
    Taken(Vec<(crate::world::Block, u32)>),
    /// The planet's air as the client draws it (ADR 0076): every column (`all`, on join) or the columns that
    /// changed (by index), when the grid lands a step at world time `t` or a forced weather changes.
    Sky { t: f64, all: Vec<crate::weather::Cell>, changed: Vec<(u32, crate::weather::Cell)> },
    /// The answer to this player's prospecting `Strike` or `Seek` (ADR 0138): the element sought ("": any), how far the tool hears, m,
    /// and what lies within it, nearest first (`ore::prospect`).
    Prospect { ore: String, reach: u32, finds: Vec<crate::ore::Find> },
    /// The furnace this player has open (`Use`, ADR 0141) as it is now: its slots, heat, fire, work and
    /// choice; sent on opening and on every tick it changes while open.
    Furnace { at: Block, f: crate::furnace::Furnace },
    /// Furnaces whose fire was lit (true) or went out, to all; every burning one on join, so its `working` state plays.
    Fires(Vec<(Block, bool)>),
    /// The air near this player warmer than at rest (ADR 0257: over lava, the near gas's cells), C, once a second
    /// while there is any and once empty after: the felt temperature's air there (`World::warm_air`).
    WarmAir(Vec<(Block, f32)>),
    /// This player's two marks from the game (needs.md "What death costs"): the cell of the pile its last death
    /// left, until that pile is empty, and its sleeping place, where a respawn wakes it; sent when they change.
    Marks { death: Option<Block>, home: Option<Block> },
    /// What happened this tick that this player can perceive (`events`, ADR 0149), in the tick's
    /// order; sent before the tick's `Edits`, so the client knows which of their cells were digs and falls.
    Events(Vec<crate::events::Event>),
    /// This player's journal entries by state (`journal`, ADR 0150), by name: once it has its name (`Hello`),
    /// every entry known (draft ADR journal-open), and nothing after.
    Journal(Vec<(String, crate::journal::State)>),
    /// Snow, and ice and rock short of a block, in eighths (ADR 0189, `snow::Seen`): showing columns on join, then
    /// changed ones, once a second.
    Layers(Vec<(crate::liquid::Col, Option<crate::snow::Seen>)>),
    /// Cells whose edit is gone, generation's again (ADR 0189: snow packed over a clutter plant melted or dug,
    /// the plant back): sent after the tick's `Edits`. Last of the variants, as `Layers`.
    Unedit(Vec<Block>),
    /// This player is a spectator now (true) or not (ADR 0202, `/playmode spectator`): flies through all with
    /// `phys::ghost`. Sent on change only. Last variant, as `Layers`.
    Spectator(bool),
    /// The other players within `SEE` of this one (ADR 0212), every `NEAR_EVERY` ticks: where each is now, for
    /// its figure. A spectator is in nobody's. After `Spectator`, as `Layers`.
    Near(Vec<Mover>),
    /// Every player's look by id (ADR 0212): the name of its model (`ape <species> <colour>`), kept in the save.
    /// To everyone when someone joins or changes its look.
    Looks(Vec<(u32, String)>),
    /// This player sits (ADR 0216): its feet on the seat and where it stands up, or it stands. Sent
    /// on a change; its steps are `phys::sit`'s while it sits. Last of the variants, as `Layers`.
    Seat(Option<([f64; 3], [f64; 3])>),
    /// Rigid bodies (ADR 0226): `full` new ones (all on join), `poses` moved, `gone` snapped or removed, `loose` stacks
    /// (ADR 0341). Last variant, as `Layers`.
    Rigid { full: Vec<crate::rigid::Rigid>, poses: Vec<(u32, [f64; 3], [f64; 4])>, gone: Vec<u32>, loose: Vec<(u32, crate::rigid::Loose)> },
    /// The chest this player has open (`Use`, lane C): its `items::CHEST_SLOTS`, sent on opening and each change.
    Chest { at: Block, slots: Vec<crate::items::Slot> },
    /// How the holder of this player's open window does ([draft], the server's `doing`): what it needs next, or that it works; empty, nothing to
    /// say. As it opens, and as that changes.
    /// `name`: what a player named the chest (`stores::name`), empty: nothing.
    Doing { at: Block, line: String, name: String },
    /// Furnaces' heat, C in `HEAT_STEP`s, to everyone as it passes a step and every warm one on join; 0: cold again
    /// (forgotten). The furnace glows by it: its light dull red to white-hot (ADR 0276).
    Heats(Vec<(Block, u16)>),
    /// What this player charted before (`ToServer::Charts`), on join when its name has any.
    Charts(Vec<u8>),
    /// Furnaces with a crucible in them (true) or none any more (false), to everyone as it changes and every one on
    /// join (ADR 0325): the client draws the crucible standing in the fire.
    Pots(Vec<(Block, bool)>),
    /// Each body's whole air and its liquids by kind (ADR 0333), to everyone every `atmos::SEND_S` seconds and on join:
    /// the map's panels.
    Totals(Vec<crate::atmos::Totals>),
    /// The near gas's cells near this player (ADR 0337), once a second while there are any and once empty after: each
    /// cell, each species' kg over the air at rest there (`gas::SPECIES` order) and the air at rest's kg there; the
    /// nearest `gas::SENT_MAX` that `gas::seen` shows. The 3D gas
    /// overlay (F7) draws them, and reads out the pressure each also carries, Pa.
    Gas(Vec<crate::gas::Sent>),
    /// Scars on bodies' land (ADR 0351, `World::add_scar`): all on join, each new one to all, wherever they are.
    Scars(Vec<(u16, crate::world::Scar)>),
    /// Ground impacts melted, by body (`World::set_melt`): all on join, then each new one and each that cooled a stage.
    Melts(Vec<(u16, crate::world::Melt)>),
    /// The other players' dev tool beams firing near this player (ADR 0361), each drawn as its own: sent when one
    /// starts, changes or stops, and once a second while any fire; empty once the last stops.
    Beams(Vec<Beam>),
    /// This player's radiation (`radiation`, Luna features 5 and 6): dose (mSv), rate (mSv an hour of the game's day),
    /// and a solar storm where it bites (on, seconds to start or end).
    Radiation { dose: f32, rate: f32, storm: Option<(bool, u32)> },
    /// Cells the dev heat gun warmed near this player (`devtools`, bugs/2026-12-04_18-45-25): K over rest, once a
    /// second while any, for the look-at panel (`World::dev_hot`).
    DevHot(Vec<(Block, f32)>),
    /// The parts of shaft networks (`engine::shaft`: wheels, shafts, crushers) whose pace changed (`shaft::levels`, 0 standing), to
    /// everyone as they change and all turning ones to a joining client: each drawn in its `working` state while it
    /// turns (ADR 0374). Last of the variants.
    Turning(Vec<(Block, u8)>),
    /// The carts that are new or changed, and those gone (ADR 0402), to everyone; all of them to a joining client.
    Carts { seen: Vec<crate::rail::Cart>, gone: Vec<u32> },
    /// The copper pipes whose water changed (ADR 0418), once a second to everyone, and all of them to a joining client:
    /// each its fill, percent, its pressure over the air's and its steam's (ADR 0425), hundredths of a bar; (0, 0, 0) an empty
    /// pipe or one gone; its water's temperature, whole C (ADR 0445; 0 with no water); and how fast it moves along the grid's i, j
    /// and up, sixteenths of a m/s, of a clear pipe only (what its window shows; 0 for any other); and the liquid its line holds, a
    /// `fluids` kind ([draft]; water's 0 where it holds none).
    Pipes(Vec<(Block, u8, u16, u16, i16, [i8; 3], u8)>),
    /// BlockCutter pieces' entries (ADR 0420, `cut::Cuts`): the whole table to a joining client, each new one to
    /// everyone as it is made, before any edit that puts it in a cell.
    Cuts(Vec<(u16, crate::cut::Cut)>),
    /// This player's own designs, by name (ADR 0420): on join and after each `Design`.
    Designs(Vec<(String, crate::cut::Shape)>),
    /// Steel boilers' last second (ADR 0430): share of full steam its shaft got, and share of its best power taken,
    /// percent; (100, 100): unrestrained or gone. Fire via `Fires`, `Heats`.
    Boilers(Vec<(Block, u8, u8)>),
    /// Cable cell this player looks at (`ToServer::Look`, ADR 0443): flow, limit, loss and heat (W, percent; smoking
    /// from 50), leak to ground (W, [draft]). A machine looked at: watts, rating, no loss. That player only.
    Cable { at: Block, flow: f32, limit: f32, loss: f32, heat: u8, leak: f32 },
    /// The prospecting drill this player used (`Use`, ADR 0475): how it stands in words, what its hole found when it is done, and whether that is on
    /// the map.
    Drill { at: Block, line: String, found: Option<crate::survey::Finding>, saved: bool },
    /// Findings on the map (ADR 0475), each in place of one of the same cell: all of them to a joining client, then each saved or marked one.
    Findings(Vec<crate::survey::Finding>),
    /// Screen this player used ([draft]), once a second while open: its network's power as the Compute Box reads it.
    /// `open`: the reply to its `Use`.
    Screen { at: Block, open: bool, reading: Result<crate::power::Reading, String> },
    /// The machine this player looks at (`ToServer::Look`, [draft]: cooling, vacuum and the clean room): its casing's heat and the
    /// speed that leaves it, its vacuum and its air, as `cooling::Gauge`; sent as it changes. To that player only.
    Gauge { at: Block, gauge: crate::cooling::Gauge },
    /// Every pole line strung by hand ([draft], the power poles): each span's two poles. To a joining client, and to all whenever one is
    /// strung or taken down. shortcut: the whole list each time, not a delta; one when lines number in the thousands.
    Spans(Vec<(Block, Block)>),
    /// What lies on the conveyors near this player (`engine::belt`), which it steps as the server does: `all` of it every two seconds; between,
    /// what changed, in order, each with its cell and lane.
    Belts { all: Option<crate::belt::Lanes>, changed: Vec<(Block, u8, crate::belt::Change)> },
    /// Every satellite up ([draft], `orbit::Sat`): on join and whenever one goes up or comes down; the client works out where each is by the
    /// clock.
    Satellites(Vec<crate::orbit::Sat>),
    /// The camera drone this player flies ([draft], `drone`): taken over, put somewhere, its battery, or let go.
    Drone(crate::drone::Told),
    /// The camera drones within `SEE` of this player or of the one it flies, that one left out: sent as they change.
    Drones(Vec<crate::drone::Seen>),
    /// The instruments of the ship this player flies ([draft], `ship::Helm`), four times a second; none when it lets go of the helm.
    Helm(Option<crate::ship::Helm>),
    /// The robots in the air ([draft], `robots`), to everyone: each as it starts a flight, and those that landed; and the cells laid out for
    /// them that changed: the block to go there, `AIR` where what stands there is to go, None for no longer. All of both to a joining client.
    Robots { seen: Vec<crate::robots::Seen>, gone: Vec<u32>, plans: Vec<(Block, Option<u16>)> },
    /// Every tether that hangs ([draft], `tether::Hung`): on join, and once a second while anything on one changed.
    Tethers(Vec<crate::tether::Hung>),
    /// Single cells of rigid bodies set, in order (ADR 0616, a yard in orbit): the body, the cell in the box it had then, the block.
    Cells(Vec<(u32, [i32; 3], u16)>),
    /// The chest kept under this cell opened for this player (ADR 0616, a yard's store), and where the block that opens it stands: its window
    /// opens, until the player is out of reach of there. With `aboard` it is a chest or a workbench of a ship in flight (ADR 0639): the ship's body
    /// and the block, `by` in the body's cells.
    Opened { at: Block, by: [f64; 3], aboard: Option<(u32, u16)> },
    /// A ship's lift-off ([0586], `liftoff`): the checklist to its pilot, the count to those near, the news of it to everyone.
    LiftOff(crate::liftoff::Told),
    /// Where the ship this player flies can go ([0590], `ship::Way`), the space station first; none of it while it is on its way between two
    /// bodies.
    Ways(Vec<crate::ship::Way>),
    /// The factory overview this player has open (ADR 0592, `ToServer::Factory`).
    Factory(crate::factory::Overview),
    /// The cells near the player of the rooms a habitat air unit keeps breathable (`World::rooms`), once a second while there is any gas or room
    /// and once empty after: a torch burns there.
    Rooms(Vec<Block>),
    /// The ships and the space station, for the map (ADR 0608, `ship::Place`): once it has its name, and whenever one of them moved, looked at
    /// once a second.
    Places(Vec<crate::ship::Place>),
    /// What ails the ship this player is aboard (ADR 0610, `dangers::Told`), once a second while anything does; none once nothing does.
    Danger(Option<crate::dangers::Told>),
    /// How the airship of body `body` runs (ADR 0612, `airship`): how hard its burner burns, in eighths (0 to 8), and whether its propellers turn. To
    /// everyone, when it changes and every two seconds.
    Airship { body: u32, burn: u8, turned: bool },
    /// How hard the engines of the ships in flight burn ([draft]), by their bodies, in eighths (0 to 8): their fire and its roar go by this. To everyone,
    /// those that changed, four times a second at most; all that burn every two seconds.
    Burns(Vec<(u32, u8)>),
    /// What the dials show (ADR 0615, `dials`), as it changes: of each thing that flies by its rigid body, and of each dial on a wall; none: gone.
    Dials { ships: Vec<(u32, Option<crate::dials::Reading>)>, walls: Vec<(Block, Option<(f32, u8)>)> },
    /// A dial's alarm rings at this place (ADR 0615, `dials::Rule`), told each second it does to those who hear it.
    Alarm([f64; 3]),
    /// The air of the body this player's map shows (`ToServer::FarSky`), every column at world time `t`: once it is worked out,
    /// and at every step of its grid.
    FarSky { body: u16, t: f64, air: Vec<crate::weather::Column> },
    /// The vents that never erupt (`World::quiet`): all on join, and all again when a body's are judged.
    QuietVents(Vec<(u16, Vec<[f64; 3]>)>),
    /// The ship the cranes of the yard `body` build (ADR 0626, `server::cranes`): the box of blocks it is to be, x first, then y, `AIR` where
    /// nothing goes; `lo` its first cell from the yard's corner. No cells: they build nothing. To everyone as it changes.
    Slipway { body: u32, lo: [i32; 3], dims: [i32; 3], cells: Vec<u16> },
    /// The rovers within `SEE` of this player that are new or changed, and those gone or out of sight (ADR 0627, `rover`). A driver's own is told
    /// anew only as the server puts it back.
    Rovers { seen: Vec<crate::rover::Seen>, gone: Vec<u32> },
    /// Where the ship this player is in goes (a `Goal`'s code) and the seconds left (ADR 0639), once a second; how many times faster than the
    /// clock it goes while its crew sleeps, and of those aboard how many lie in a pod (`voyage`); the bodies this crossing is from and to (one and
    /// the same on the way to a station over it) and how much of the distance is behind it, 0 to 1.
    Voyage { to: u16, eta: f32, pace: f32, pods: [u8; 2], way: [u16; 2], gone: f32 },
    /// Of the landing place the pilot picked (ADR 0641, `site`): where the ship comes down, or what the way to a place asked about takes.
    Site(crate::site::Told),
    /// The launch gantries and what flies from them (`ToServer::Launches`).
    Launches(crate::launches::Overview),
    /// Body `body`'s sea stands `steps` over its rest (ADR 0660 a sea that rises with its water, `world::tide`).
    Tide { body: u16, steps: i32 },
    /// Body `body`'s edits weigh `kg` over its generated ground (ADR 0661 a body's mass counts what is dug, `world::weight`).
    Mass { body: u16, kg: i64 },
    /// What is wrong in the factories of all bodies ([draft], `alarms`), a body's own together, its power first: all on join when there is any, and all
    /// again on a change.
    Alarms(Vec<crate::alarms::Alarm>),
    /// Something happened, or a press did nothing: a card on the screen (`notice`), never a line of the chat.
    Notice(crate::notice::Notice),
    /// Why the machine this player looks at (`ToServer::Look`) stands still and the item it is about (0: none), None while it works; to
    /// that player only, as it changes.
    Needs { at: Block, why: Option<(crate::factory::Why, u16)> },
    /// What the chest this player looks at (`ToServer::Look`) holds ([draft]), to that player only, as it changes: see `stores::Inside`.
    Inside { at: Block, inside: crate::stores::Inside },
    /// The automatic switch whose page this player opened ([draft], `signal`), and as it changes while they are near.
    Signal(crate::signal::Told),
    /// What stands still because a switch says so, from now (true) or no longer: all on join, then as it changes.
    Held(Vec<(Block, bool)>),
    /// What the lights on the machines show ([draft], `factory::Sign`), None: it has none any more. All on join, then as they change.
    Signs(Vec<(Block, Option<crate::factory::Sign>)>),
    /// What this player copied, in its hand now ([draft], `blueprint`).
    Plan(crate::blueprint::Blueprint),
    /// The player drone this player works through from now on, or its coverage anew ([draft], `avatar`); none: their own body again.
    Avatar(Option<crate::avatar::Told>),
    /// The seat or bed of a ship in flight this player is in (`voyage::Berth`); none: up again.
    Berth(Option<crate::voyage::Berth>),
    /// The pods and rockets that set out for a pad, to be drawn on their way ([draft], `pods`): each once as it leaves, to everyone, and all under
    /// way on join.
    Aways(Vec<crate::pods::Away>),
    /// What the overlays this player chose show near them ([draft], `overlay`), as it changes.
    Overlay(crate::overlay::Told),
    /// What the chests hold, as asked ([draft], `stores`).
    Stores(crate::stores::Told),
    /// What this player did in this world ([draft], `tally`), as asked.
    Tally(crate::tally::Tally),
    /// What lies in this player's bin ([draft], `Holder::Bin`), as it changes.
    Bin(crate::items::Slot),
    /// The world's own rules (`rules`): on join and as they change.
    Rules(crate::rules::Rules),
    /// The upgrades this player made for itself (`boosts`): once it has its name, and as they change.
    Boosts(crate::boosts::Boosts),
    /// Player `id`, called `name`, shows everyone what is at `at` ([draft]), its own ping told back to it too.
    Ping { id: u32, name: String, at: PingAt },
    /// The player called `by` shares a waypoint ([draft]): it is this player's own from now on.
    Shared { by: String, spot: Spot },
    /// The player called `by` gives this player a blueprint or a book of them ([draft]), to keep.
    SharedPlan { by: String, item: crate::blueprint::Item },
    /// The rare find that lies somewhere ([draft], `finds`), or none any more; to everyone as that changes and every ten seconds.
    Find(Option<crate::finds::Told>),
    /// The chests other players have open, all of them, as that changes ([draft]): their lids are up. Last variant.
    Lids(Vec<Block>),
}

impl ToClient {
    /// The words this shows its player, whether as a line of the chat or as a card.
    pub fn told(&self) -> Option<String> {
        match self {
            ToClient::Chat(t) => Some(t.clone()),
            ToClient::Notice(n) => (!n.is_over()).then(|| n.line()),
            _ => None,
        }
    }
}

/// A player's dev tool beam as others see it (`ToClient::Beams`): who fires it, from where (its eye, world
/// coordinates), along which unit direction, which tool (0 the laser, 1 the heat gun) and at what power (`DEV_POWER`).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Beam {
    pub id: u32,
    pub from: [f64; 3],
    pub dir: [f32; 3],
    pub tool: u8,
    pub power: f32,
}

/// Beams a `ToClient::Beams` holds at most.
pub const BEAMS_MAX: usize = 64;

/// The step a furnace's heat is told to everyone in (`ToClient::Heats`), C.
pub const HEAT_STEP: f32 = 25.0;

/// Another player as its figure needs it (ADR 0212): feet, look direction and pitch (radians), action (`Mover::GROUND`
/// ...), `swing` counting digs, places, strikes, pick-ups.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Mover {
    pub id: u32,
    pub pos: [f64; 3],
    pub fwd: [f32; 3],
    pub pitch: f32,
    pub state: u8,
    pub swing: u8,
    /// How hurt it is (ADR 0229): its health taken as `hurt_share` of `vitals::MAX`.
    pub hurt: u8,
    /// What its body does for others to see: `gesture`'s bits.
    pub gesture: u8,
}

impl Mover {
    /// On the ground; flying (creative); its feet in a fluid; sprinting; holding a dig (`ToServer::Dig`); crouching.
    pub const GROUND: u8 = 1;
    pub const FLYING: u8 = 2;
    pub const SWIMMING: u8 = 4;
    pub const SPRINT: u8 = 8;
    pub const DIGGING: u8 = 16;
    /// Crouching (the down key on the ground, out of the water; bugs/2026-11-30_18-28-02): its figure sneaks.
    pub const CROUCH: u8 = 32;
}

/// Ticks between the `ToClient::Near` a player is sent (10 a second).
pub const NEAR_EVERY: u64 = 2;

/// A look's model is named `ape <species> <colour>` (data/models).
pub const LOOKS: &str = "ape ";

/// The look `name` gets on first joining the universe of `seed` (ADR 0209, ADR 0212), one of `n`: as good as random.
pub fn look_of(seed: i32, name: &str, n: usize) -> usize {
    // FNV-1a over the seed and the name, then a mix so names that differ in their last letter spread
    let mut h = 0xcbf29ce484222325u64;
    for b in seed.to_le_bytes().into_iter().chain(name.bytes()) {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    h ^= h >> 32;
    (h.wrapping_mul(0x9e3779b97f4a7c15) >> 33) as usize % n.max(1)
}

/// An animal as a client sees it (ADR 0083): `kind` indexes `ToClient::Kinds`, `pos` its feet in body 0's frame,
/// `act` its `herds::Mind` as a number, `call` counts its calls (the voice plays when it changes).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Animal {
    pub id: u32,
    pub kind: u16,
    pub pos: [f64; 3],
    pub fwd: [f32; 3],
    pub act: u8,
    pub call: u8,
    /// How hurt it is (ADR 0229): the share of its health taken, 0 whole to 255 at death (`hurt_share`).
    pub hurt: u8,
}

/// `taken` points of `of` as a share of 255 (ADR 0229), rounded up so any hurt shows; 0 for nothing or none to take.
pub fn hurt_share(taken: u8, of: u8) -> u8 {
    if of == 0 {
        return 0;
    }
    (taken.min(of) as u32 * 255).div_ceil(of as u32) as u8
}

/// A client is told of the animals this near (m).
pub const SEE: f64 = 80.0;

/// Ticks between the `ToClient::Air` a player is sent (2 s).
pub const AIR_EVERY: u64 = 40;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Player {
    pub id: u32,
    pub name: String,
    /// The feet (bottom centre of the player's box).
    pub pos: [f64; 3],
    pub fwd: [f32; 3],
    pub pitch: f32,
    /// The item in its hand (its selected slot's; 0 none), sent with the roster once a second (ADR 0117): a
    /// client lights the world from another player's held torch or lamp by it.
    pub hand: u16,
    /// The clothes it wears (ADR 0300): the item in each of `items::WEAR`'s slots, then the pack's (ADR 0402), 0 none; with the roster, so
    /// its figure is drawn dressed.
    pub wear: [u16; 5],
    /// The item in its offhand (`items::OFFHAND`; 0 none; ADR 0321), with the roster: drawn in its left hand, and a
    /// torch there lights the world as one in its hand does.
    pub off: u16,
}

/// A waypoint as one player shares it with the others: its name, its place from body `body`'s centre in the body's own frame (m), its colour and
/// icon by their places in the client's lists.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Spot {
    pub name: String,
    pub body: u16,
    pub rel: [f64; 3],
    pub colour: u8,
    pub icon: u8,
}

impl Spot {
    /// The longest name one is shared by, letters.
    pub const NAME: usize = 40;

    /// Its name as it may be passed on: one line (a client keeps its waypoints a line each), not too long, and there; None: no name at all.
    pub fn named(mut self) -> Option<Spot> {
        self.name = self.name.chars().filter(|c| !c.is_control()).take(Spot::NAME).collect::<String>().trim().to_string();
        (!self.name.is_empty()).then_some(self)
    }

    /// Whether it is somewhere on or round a body there is, as far out as that body holds a place (`World::frame_at`).
    pub fn fits(&self, world: &crate::world::World) -> bool {
        let r = glam::DVec3::from_array(self.rel).length();
        let i = self.body as usize;
        world.bodies.get(i).is_some_and(|b| r.is_finite() && r > 0.0 && r < (1.5 * world.soi(i)).max(4.0 * b.radius)) && self.name.chars().count() <= Spot::NAME && !self.name.chars().any(|c| c.is_control())
    }
}

/// What a ping shows: a block of a world, or a cell of a body that moves (a ship in flight, `rigid::Rigid::id`), which it goes along with.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum PingAt {
    Block(Block),
    Ship(u32, [i32; 3]),
}

/// How far off a player can ping a place (`ToServer::Ping`), m, and the least time between two of its pings, s.
pub const PING_M: f64 = 512.0;
pub const PING_S: f64 = 0.5;

/// The download's stage name in `bake::Progress`.
pub const DOWNLOAD: &str = "downloading the map";

/// The baked map as `ToClient::Map` pieces of a MiB each.
pub fn map_pieces(map: &crate::bake::Map) -> Vec<ToClient> {
    let bytes = map.to_bytes();
    let pieces = bytes.len().div_ceil(1 << 20) as u32;
    bytes.chunks(1 << 20).enumerate().map(|(k, b)| ToClient::Map { piece: k as u32, pieces, bytes: b.to_vec() }).collect()
}

/// Most pieces a map may say it comes in: the 8 km map is about 92 MiB; more would let a bad server name gigabytes.
pub const MAP_PIECES_MAX: u32 = 512;

/// The baked map `Welcome` named for world body `body` (`n` its columns): from memory or disk, else asked of the server. Meanwhile
/// arrivals are queued ahead of the rest.
pub fn fetch_map(link: &mut Link<ToServer, ToClient>, body: usize, seed: i32, n: i32, hash: u64) -> Result<std::sync::Arc<crate::bake::Map>, String> {
    if let Some(m) = crate::bake::find(seed, n, Some(hash)) {
        return Ok(m);
    }
    link.send(ToServer::Map(hash));
    let (mut bytes, mut held, mut said) = (Vec::new(), Vec::new(), 0u32);
    loop {
        match link.rx.recv_timeout(std::time::Duration::from_secs(120)) {
            Ok(ToClient::Map { piece, pieces, bytes: b }) => {
                // a peer says how many pieces there are once: a piece past them or a count that changes is
                // refused, and so are more bytes than that many MiB (never unbounded memory from a bad server)
                if pieces == 0 || pieces > MAP_PIECES_MAX || piece >= pieces {
                    return Err(format!("the server's map piece {piece} of {pieces}"));
                }
                if said != 0 && said != pieces {
                    return Err(format!("the server's map said {said} pieces, then {pieces}"));
                }
                said = pieces;
                if bytes.len() + b.len() > pieces as usize * (1 << 20) {
                    return Err(format!("the server's map is longer than its {pieces} pieces"));
                }
                bytes.extend_from_slice(&b);
                crate::bake::report(DOWNLOAD, (piece + 1) as f32 / pieces as f32);
                if piece + 1 >= pieces {
                    break;
                }
            }
            // held no further than the link's inbound bound (`Limits::in_max`), as the link itself
            Ok(_) if held.len() >= Limits::JOIN.in_max => return Err(format!("over {} messages came while the map did", Limits::JOIN.in_max)),
            Ok(m) => held.push(m),
            Err(e) => return Err(format!("the server's map did not come: {e}")),
        }
    }
    let map = crate::bake::Map::from_bytes(&bytes)?;
    if map.hash != hash {
        return Err("the server's map is not the one it named".into());
    }
    // Link bound kept: the new channel is bounded too, and its filler waits while full, so a TCP link closes as before.
    // Only that thread waits, on `link.rx`'s reader; its send fails once dropped.
    let (tx, rx) = std::sync::mpsc::sync_channel(Limits::JOIN.in_max);
    let old = std::mem::replace(&mut link.rx, rx);
    std::thread::spawn(move || {
        for m in held {
            if tx.send(m).is_err() {
                return;
            }
        }
        for m in old {
            if tx.send(m).is_err() {
                break;
            }
        }
    });
    Ok(crate::bake::keep_for(map, body))
}

/// True when every cell (and edit's block id) a server message names exists in `world`: the client and the bot
/// index by them unchecked, and a bad one would abort them, so a message that fails is dropped whole.
pub fn fits(world: &crate::world::World, m: &ToClient) -> bool {
    let ok = |b: &Block| Shape::one(*b).fits(world);
    // (a rover's crate is kept under a cell no world has: `rover::rack`)
    let chest = |b: &Block| ok(b) || crate::rover::of_rack(*b).is_some();
    // a water column of the grid: its body, face and column exist. A tile is named by its tile index, so its
    // own range is the tiles a face has, not its columns.
    let column = |c: crate::liquid::Col| {
        (c.body() as usize) < world.bodies.len()
            && c.face() < 6
            && world.bodies[c.body() as usize].n > 0
            && (0..world.bodies[c.body() as usize].n).contains(&c.i())
            && (0..world.bodies[c.body() as usize].n).contains(&c.j())
    };
    let tile = |c: crate::liquid::Col| {
        (c.body() as usize) < world.bodies.len()
            && c.face() < 6
            && c.i() >= 0
            && c.j() >= 0
            && (c.i() as i64 * crate::liquid::TILE as i64) < world.bodies[c.body() as usize].n as i64
            && (c.j() as i64 * crate::liquid::TILE as i64) < world.bodies[c.body() as usize].n as i64
    };
    match m {
        ToClient::Edits(v) => v.iter().all(|(b, m)| ok(b) && crate::blocks::BLOCKS.get(*m).is_some()),
        ToClient::Taken(v) => v.iter().all(|(b, _)| ok(b)),
        ToClient::Lids(v) => v.iter().all(ok),
        // (a craft of a kind this build has: it is a place in a table)
        ToClient::Rovers { seen, .. } => seen.iter().all(|s| (s.kind as usize) < crate::rover::KINDS.len()),
        ToClient::Piles(v) => v.iter().all(|(b, _)| ok(b)),
        ToClient::Fires(v) | ToClient::Pots(v) => v.iter().all(|(b, _)| ok(b)),
        ToClient::Belts { all, changed } => {
            let thing = |t: &crate::belt::Told| crate::items::ITEMS.known(t.2.item);
            all.iter().flatten().all(|(b, c)| ok(b) && c.iter().flatten().all(thing)) && changed.iter().all(|(b, l, c)| ok(b) && *l < 2 && !matches!(c, crate::belt::Change::Put(t) if !thing(t)))
        }
        ToClient::Robots { seen, plans, .. } => {
            seen.iter().all(|r| ok(&r.from) && ok(&r.to) && r.from.body == r.to.body && r.secs.is_finite() && r.went.is_finite() && (r.holds == 0 || crate::items::ITEMS.known(r.holds)))
                && plans.iter().all(|(b, m)| ok(b) && m.is_none_or(|m| m == 0 || crate::blocks::BLOCKS.get(m).is_some()))
        }
        ToClient::Turning(v) => v.iter().all(|(b, l)| ok(b) && *l <= crate::shaft::LEVELS),
        ToClient::Carts { seen, .. } => seen.iter().all(|c| ok(&c.at) && (0.0..=1.0).contains(&c.s) && c.v.abs() <= crate::rail::FASTEST),
        ToClient::WarmAir(v) | ToClient::DevHot(v) => v.iter().all(|(b, _)| ok(b)),
        ToClient::Gas(v) => v.iter().all(|(b, ..)| ok(b)),
        // (a scar on a body there is, its numbers finite: ADR 0351)
        ToClient::Melts(v) => v.iter().all(|(b, m)| (*b as usize) < crate::bodies::MAX && m.dir.is_finite() && m.dir.length() > 0.5 && m.reach.is_finite() && m.end.is_finite() && m.born.is_finite() && m.stage <= crate::world::STEPS),
        ToClient::Scars(v) => v.iter().all(|(b, s)| (*b as usize) < crate::bodies::MAX && s.dir.is_finite() && s.dir.length() > 0.5 && [s.radius, s.depth, s.rim].iter().all(|x| x.is_finite() && *x >= 0.0)),
        ToClient::Marks { death, home } => death.iter().chain(home).all(ok),
        ToClient::Digging { at, .. } => at.as_ref().is_none_or(|(s, _, _)| s.fits(world)),
        ToClient::Furnace { at, .. } => ok(at),
        ToClient::Doing { at, name, .. } => chest(at) && name.len() <= crate::stores::NAME,
        ToClient::Chest { at, slots } => chest(at) && slots.len() == crate::items::CHEST_SLOTS,
        ToClient::Heats(v) => v.iter().all(|(b, _)| ok(b)),
        ToClient::Pipes(v) => v.iter().all(|(b, fill, .., kind)| ok(b) && *fill <= 100 && (*kind as usize) < crate::fluids::FLUIDS.now().rows.len()),
        ToClient::Boilers(v) => v.iter().all(|(b, water, used)| ok(b) && *water <= 100 && *used <= 100),
        ToClient::Cable { at, flow, limit, loss, heat, leak } => ok(at) && [flow, limit, loss, leak].iter().all(|x| x.is_finite() && **x >= 0.0) && *heat <= 100,
        ToClient::Unedit(v) | ToClient::Rooms(v) => v.iter().all(ok),
        ToClient::Needs { at, .. } => ok(at),
        ToClient::Inside { at, inside } => ok(at) && inside.fits(),
        ToClient::Overlay(t) => t.fits() && t.marks.iter().all(|m| ok(&m.1)),
        ToClient::Gauge { at, gauge } => ok(at) && gauge.fits(),
        ToClient::Dials { ships, walls } => ships.iter().all(|s| s.1.is_none_or(|r| r.fits())) && walls.iter().all(|(b, v)| ok(b) && v.is_none_or(|v| v.0.is_finite())),
        ToClient::Spans(v) => v.iter().all(|(a, b)| ok(a) && ok(b) && a.body == b.body),
        ToClient::Tethers(v) => v.iter().all(|h| ok(&h.at) && h.fits()),
        // (a box that would grow past its bound is refused as it is set: `Rigid::set_cell`)
        ToClient::Cells(v) => v.iter().all(|(_, c, m)| c.iter().all(|x| x.abs() < 1 << 12) && crate::blocks::BLOCKS.get(*m).is_some()),
        ToClient::Slipway { lo, dims, cells, .. } => {
            let d = glam::IVec3::from_array(*dims);
            lo.iter().all(|x| x.abs() < 1 << 12)
                && (cells.is_empty() || d.cmpgt(glam::IVec3::ZERO).all() && d.x.max(d.y).max(d.z) <= 200 && cells.len() == (d.x * d.y * d.z) as usize)
                && cells.iter().all(|m| *m == 0 || crate::blocks::BLOCKS.get(*m).is_some())
        }
        ToClient::Opened { at, by, .. } => chest(at) && by.iter().all(|x| x.is_finite()),
        ToClient::Tide { body, steps } => (*body as usize) < world.bodies.len() && (crate::world::tide::LOWEST..=crate::world::tide::HIGHEST).contains(&(steps / crate::world::tide::STEPS_A_LAYER)),
        ToClient::Mass { body, .. } => (*body as usize) < world.bodies.len(),
        ToClient::Voyage { eta, pace, gone, .. } => eta.is_finite() && pace.is_finite() && (0.0..=1.0).contains(gone),
        ToClient::Signs(v) => v.iter().all(|(b, _)| ok(b)),
        ToClient::Alarms(v) => v.len() <= crate::alarms::MOST && v.iter().all(|a| a.fits() && a.body == a.at.body && (a.body as usize) < world.bodies.len() && ok(&a.at)),
        ToClient::Berth(b) => b.is_none_or(|b| b.fits()),
        ToClient::Factory(o) => o.fits() && (o.body as usize) < world.bodies.len() && o.stuck.iter().map(|s| &s.at).chain(o.spots.iter().map(|s| &s.0)).chain(o.parts.cells()).all(ok),
        ToClient::Screen { at, reading, .. } => ok(at) && reading.as_ref().map_or_else(|why| why.len() <= 200, |r| r.fits()),
        ToClient::Alarm(p) => p.iter().all(|x| x.is_finite()),
        ToClient::QuietVents(v) => v.iter().all(|(b, q)| (*b as usize) < world.bodies.len() && q.iter().flatten().all(|x| x.is_finite())),
        ToClient::FarSky { body, t, air } => (*body as usize) < world.bodies.len() && t.is_finite() && crate::weather::is_grid(air.len()),
        ToClient::Danger(d) => d.as_ref().is_none_or(|d| d.fits()),
        ToClient::Spectator(_) | ToClient::Near(_) | ToClient::Looks(_) | ToClient::Seat(_) | ToClient::Helm(_) | ToClient::LiftOff(_) | ToClient::Ways(_) | ToClient::Airship { .. } | ToClient::Burns(_) => true,
        ToClient::Signal(t) => ok(&t.at) && t.full.is_finite() && t.set.goods.iter().map(|g| g.0).chain(t.has.iter().copied()).all(|i| crate::items::ITEMS.known(i)),
        ToClient::Bin(s) => s.is_none_or(|s| crate::items::ITEMS.known(s.item)),
        ToClient::Held(v) => v.iter().all(|h| ok(&h.0)),
        ToClient::Stores(t) => t.fits(world.bodies.len()) && !matches!(t, crate::stores::Told::Found(f) if !f.spots.iter().all(|s| ok(&s.0))),
        ToClient::Boosts(b) => b.fits(),
        ToClient::Tally(t) => t.secs.is_finite() && t.walked.is_finite(),
        ToClient::Ping { at: PingAt::Block(b), .. } => ok(b),
        ToClient::Shared { spot, .. } => spot.fits(world),
        ToClient::SharedPlan { item, .. } => item.may_pass().is_ok(),
        ToClient::Find(f) => f.is_none_or(|f| ok(&f.at)),
        ToClient::Aways(v) => v.iter().all(|a| ok(&a.pad) && a.from.as_ref().is_none_or(ok) && a.fits()),
        ToClient::Launches(o) => o.fits(world.bodies.len()) && o.gantries.iter().flat_map(|g| std::iter::once(&g.at).chain(&g.pad)).chain(o.pads.iter().map(|p| &p.at)).chain(o.flights.iter().map(|f| &f.from)).all(ok),
        ToClient::Site(t) => match t {
            crate::site::Told::Aim(a) => a.is_none_or(|(b, d)| (b as usize) < world.bodies.len() && glam::DVec3::from_array(d).is_normalized()),
            crate::site::Told::Way(..) => true,
            crate::site::Told::Scanned(d) => d.iter().all(|x| x.is_finite()),
        },
        ToClient::Places(v) => v.iter().all(|p| (p.body as usize) < world.bodies.len()),
        // a body's grid as `Rigid::cell` reads it: its cells fill its box, each a known block, the box bounded
        ToClient::Rigid { full, loose, .. } => {
            full.iter().all(|b| {
                let d = b.dims;
                d.cmpgt(glam::IVec3::ZERO).all()
                    && (d.x as i64 * d.y as i64 * d.z as i64) <= crate::rigid::MAX_CELLS as i64
                    && b.cells.len() == (d.x * d.y * d.z) as usize
                    && b.cells.iter().all(|m| crate::blocks::BLOCKS.get(*m).is_some())
            }) && loose.iter().all(|(_, l)| {
                // a loose stack: a known item, a box of a few centimetres to two metres, a mass
                crate::items::ITEMS.known(l.stack.item) && l.size.is_finite() && l.size.min_element() > 0.005 && l.size.max_element() <= 2.0 && l.kg.is_finite() && l.kg > 0.0
            })
        }
        ToClient::Layers(v) => v.iter().all(|(c, s)| {
            let b = Block { body: c.body(), face: c.face(), pos: glam::IVec3::new(c.i(), c.j(), s.map_or(0, |s| s.z)) };
            ok(&b) && s.is_none_or(|s| crate::blocks::BLOCKS.get(s.block).is_some())
        }),
        // a whole tile and each of its stored columns, bottom-up gaps whose floors are under their ceils
        ToClient::Water(v) => v.iter().all(|(t, cols)| {
            tile(*t) && cols.iter().all(|(c, gaps)| column(*c) && gaps.iter().all(|&(floor, ceil, units)| floor <= ceil && units >= 0))
        }),
        // a far tile and its coarse cells: one a FAR_CELL x FAR_CELL block of the tile, a finite height, a fluid
        ToClient::FarWater(v) => {
            let side = (crate::liquid::TILE / FAR_CELL) as usize;
            v.iter().all(|(t, cells)| tile(*t) && cells.iter().all(|&(k, h, kind)| (k as usize) < side * side && h.is_finite() && (kind as usize) < crate::fluids::FLUIDS.now().rows.len()))
        }
        // the wind sea: the body's own cells a face edge, and cell ids within one face
        ToClient::Waves { body, m, cells } => {
            let bi = *body as usize;
            bi < world.bodies.len() && *m as i32 == world.bodies[bi].n / crate::waves::CELL && cells.iter().all(|(k, _)| (*k as usize) < 6 * (*m as usize) * (*m as usize))
        }
        // (a few, each from a finite place along a unit direction, a tool there is, a power within its bounds)
        ToClient::Beams(v) => {
            v.len() <= BEAMS_MAX
                && v.iter().all(|b| {
                    let d = glam::Vec3::from_array(b.dir);
                    b.from.iter().all(|x| x.is_finite()) && d.is_finite() && (d.length() - 1.0).abs() < 1e-3 && b.tool < 2 && (DEV_POWER.0..=DEV_POWER.1).contains(&b.power)
                })
        }
        ToClient::Radiation { dose, rate, .. } => dose.is_finite() && *dose >= 0.0 && rate.is_finite() && *rate >= 0.0,
        ToClient::Events(v) => v.iter().all(|e| e.cell().iter().chain(if let crate::events::Event::Fall { from, .. } = e { Some(from) } else { None }).all(ok)),
        _ => true,
    }
}

/// One end of a connection: `O` goes out, `I` comes in.
pub struct Link<O, I> {
    pub tx: Sender<O>,
    pub rx: Receiver<I>,
}

pub enum Recv<I> {
    Msg(I),
    Empty,
    Closed,
}

impl<O, I> Link<O, I> {
    /// Sending to a closed peer is not an error here; the next `try_recv` reports the close.
    pub fn send(&self, m: O) {
        let _ = self.tx.send(m);
    }
    pub fn try_recv(&self) -> Recv<I> {
        match self.rx.try_recv() {
            Ok(m) => Recv::Msg(m),
            Err(TryRecvError::Empty) => Recv::Empty,
            Err(TryRecvError::Disconnected) => Recv::Closed,
        }
    }
}

/// Two ends joined in memory: the local server's connection.
pub fn local<A, B>() -> (Link<A, B>, Link<B, A>) {
    let (a_tx, a_rx) = channel();
    let (b_tx, b_rx) = channel();
    (Link { tx: a_tx, rx: b_rx }, Link { tx: b_tx, rx: a_rx })
}

/// A TCP connection as a link: one thread writes, one reads, little-endian u32 length frames of postcard bytes; length
/// 0 is a ping. Silent, flooded or too slow past its `Limits` closes.
pub fn tcp<O, I>(stream: TcpStream) -> std::io::Result<Link<O, I>>
where
    O: Serialize + Send + 'static,
    I: Wire + Send + 'static,
{
    tcp_with(stream, Limits::TCP)
}

/// A player's end of a connection to a server: `tcp` that holds what comes while the game loads (`Limits::JOIN`).
pub fn join(stream: TcpStream) -> std::io::Result<Link<ToServer, ToClient>> {
    tcp_with(stream, Limits::JOIN)
}

/// A TCP link's times and queue bounds (tests use small ones).
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// An idle writer sends an empty frame this often, so the other side hears the link is alive.
    pub ping: std::time::Duration,
    /// A link that hears nothing this long (not even a ping) is closed: the peer slept or dropped off
    /// without closing the socket.
    pub silent: std::time::Duration,
    /// Messages read but not yet taken (`Link::rx`); one more closes the link: a flood, or a reader stuck.
    pub in_max: usize,
    /// Bytes waiting to be sent; more closes the link: a peer too slow, or one that never reads.
    pub out_max: usize,
}

impl Limits {
    /// The server's: a ping every 5 s and 30 s of silence; 4096 messages in (a walking client sends a few a tick
    /// and the server takes 64 a tick); 128 MiB out (a join sends both maps, about 23 + 21 MB, and every edit,
    /// about 12 bytes each: at 1 Mbit/s the backlog stays near 60 MB).
    pub const TCP: Limits = Limits { ping: std::time::Duration::from_secs(5), silent: std::time::Duration::from_secs(30), in_max: 4096, out_max: 128 << 20 };
    /// A player's end: 65,536 messages in. The server sends 40 a second to one player alone and some 70 to two (measured
    /// 2026-12-25), and a game takes none from its welcome to its first frame: a first start after an update makes the graphics
    /// pipelines anew, over a minute, and 4096 closed the link after one. This is 15 minutes; the queue itself takes under 32 MB, and what is in the messages comes on top.
    pub const JOIN: Limits = Limits { in_max: 1 << 16, ..Limits::TCP };
}

/// `tcp` with other `Limits`.
pub fn tcp_with<O, I>(stream: TcpStream, Limits { ping, silent, in_max, out_max }: Limits) -> std::io::Result<Link<O, I>>
where
    O: Serialize + Send + 'static,
    I: Wire + Send + 'static,
{
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    stream.set_nodelay(true)?;
    // std's SO_RCVTIMEO / SO_SNDTIMEO: the same on Windows and Linux, unlike keepalive's OS-tuned timings
    stream.set_read_timeout(Some(silent))?;
    stream.set_write_timeout(Some(silent))?;
    let mut w = stream.try_clone()?;
    let cut = stream.try_clone()?;
    let mut r = stream;
    let (out_tx, out_rx) = channel::<O>();
    let (in_tx, in_rx) = std::sync::mpsc::sync_channel::<I>(in_max);
    // the frame maker drops the sender to close the link at once: a shutdown does not wake a blocked read on
    // Windows, so the reader alone would notice only after `silent`
    let in_tx = std::sync::Arc::new(std::sync::Mutex::new(Some(in_tx)));
    let closer = in_tx.clone();
    // one thread makes the frames and counts their bytes, another writes them: the count of bytes waiting is
    // known while the writer is stuck on a slow peer
    let (frame_tx, frame_rx) = channel::<Vec<u8>>();
    let waiting = std::sync::Arc::new(AtomicUsize::new(0));
    let written = waiting.clone();
    std::thread::spawn(move || {
        loop {
            // an empty frame when idle: no message is empty (postcard writes the variant), so it says only "alive"
            let bytes = match out_rx.recv_timeout(ping) {
                Ok(m) => match postcard::to_stdvec(&m) {
                    Ok(b) => b,
                    Err(_) => break,
                },
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Vec::new(),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            };
            if waiting.fetch_add(bytes.len() + 4, Relaxed) + bytes.len() + 4 > out_max {
                eprintln!("[net] over {} MiB waiting to be sent: the peer is too slow, the link is closed", out_max >> 20);
                let _ = cut.shutdown(std::net::Shutdown::Both);
                closer.lock().unwrap_or_else(|e| e.into_inner()).take();
                break;
            }
            if frame_tx.send(bytes).is_err() {
                break;
            }
        }
    });
    std::thread::spawn(move || {
        for bytes in frame_rx {
            if w.write_all(&(bytes.len() as u32).to_le_bytes()).and_then(|_| w.write_all(&bytes)).is_err() {
                break;
            }
            written.fetch_sub(bytes.len() + 4, Relaxed);
        }
        let _ = w.shutdown(std::net::Shutdown::Both);
    });
    std::thread::spawn(move || {
        let mut len = [0u8; 4];
        let mut buf = Vec::new();
        loop {
            if let Err(e) = r.read_exact(&mut len) {
                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) {
                    eprintln!("[net] nothing heard for {:.1} s: the link is closed", silent.as_secs_f64());
                }
                break;
            }
            let n = u32::from_le_bytes(len) as usize;
            if n == 0 {
                continue; // a ping
            }
            if n > 1 << 24 {
                break; // nothing legitimate is 16 MB; a bad peer gets dropped
            }
            buf.resize(n, 0);
            if r.read_exact(&mut buf).is_err() {
                break;
            }
            match postcard::from_bytes::<I>(&buf) {
                Ok(m) => match in_tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|tx| tx.try_send(m)) {
                    Some(Ok(())) => {}
                    Some(Err(std::sync::mpsc::TrySendError::Full(_))) => {
                        eprintln!("[net] {in_max} messages not taken: a flood, or a reader stuck; the link is closed");
                        break;
                    }
                    Some(Err(std::sync::mpsc::TrySendError::Disconnected(_))) | None => break,
                },
                Err(_) => {
                    // another build's first message: what it names is handed on, then the link closes
                    if let (Some(m), Some(tx)) = (I::other_version(&buf), in_tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref()) {
                        let _ = tx.try_send(m);
                    }
                    break;
                }
            }
        }
        // the frame maker holds the sender too: dropping it here is what closes the link
        in_tx.lock().unwrap_or_else(|e| e.into_inner()).take();
        let _ = r.shutdown(std::net::Shutdown::Both);
    });
    Ok(Link { tx: out_tx, rx: in_rx })
}

/// The commands' list (ADR 0023): the server's /help answers it, and the command line's completions take
/// their commands from it (`commands`), so the two never differ (bugs/2026-11-25_20-15-07).
pub const HELP: &[&str] = &[
    "Commands:",
    "  /time                the sun time and season where you stand",
    "  /time set <when>     sunrise day noon sunset night",
    "                       midnight, 14:30, or world seconds",
    "                       or spring summer autumn winter",
    "  /time add <seconds>  move the clock on",
    "  /sleep <hours>       lying on a bed: sleep 1 to 24 hours",
    "  /sleep yes           agree to another's sleep (more than",
    "                       half the players must)",
    "  /sign one|two        write the sign you look at: four",
    "                       lines of sixteen; empty wipes it",
    "  /playmode <mode>     creative, survival or spectator",
    "  /give <block> [n]    n blocks, 64 if left out",
    "  /place <block>       one under your feet; or at",
    "    [face i j layer]   that block of the body you are on (F3)",
    "  /grow [tree]         that tree grown five blocks ahead;",
    "                       alone: the saplings within 32 m",
    "  /structure <name>    the building of that name, five",
    "    [seed]             blocks ahead or more (a grown one:",
    "                       that seed)",
    "  /start <age>         a playtest from there: its gear and",
    "                       machines in a camp near you (steam,",
    "                       iron, electric, compute, space,",
    "                       ship, liftoff)",
    "  /spawn <creature>    an animal of that name ahead",
    "    [:speed] [live]    (live: a real animal)",
    "  /goto <where>        terra (home: the spawn), luna, mars,",
    "                       venus (a hard suit on first),",
    "                       jupiter (a new world's: its cloud",
    "                       tops), or sun; in creative x,y,z:",
    "                       Terra's ground over that direction",
    "                       or a friend's name: beside them",
    "  /deliver [back]      in the Indigenti's city (New world,",
    "                       Land): the first antimatter comes",
    "                       (back: undone, to see it again)",
    "  /timewarp <n>        the clock n times faster (1 to 10000,",
    "                       up, down); . and , step it too",
    "  /weather <what>      clear cloudy rain storm snow, or auto",
    "  /heat <K>            the whole world's air K warmer (or",
    "                       with a minus colder; 0 the sun's own)",
    "  /sea <m>             the sea so far over (or with a minus",
    "                       under) where it first stood",
    "  /fluid <name>        what creative's bucket pours (water,",
    "                       lava, oil)",
    "  /body <n> [block]    an n-cube body (1 to 8) dropped ahead",
    "    [build]            debris snaps into the grid",
    "                       at rest, a build stays a body",
    "  /fall                the clock to a second before the next",
    "                       meteorite that falls by itself",
    "  /find [meteorite     a rare find near you now, marked",
    "    hollow vein]       on the map",
    "  /find go             beside it; again: into it",
    "  /shiphit             a meteoroid at the ship you fly in,",
    "                       told ahead as any is",
    "  /shipfault [coolant  something broken aboard it, for you",
    "    short]             to mend",
    "  /meteor [ahead] [size a meteorite at the",
    "    speed angle]       crosshair, or 60 m ahead: 1.9 m of",
    "                       iron at 1000 m/s, 30 degrees up",
    "                       (a unit or none: 1.5km 20km/s;",
    "                       a plain number metres, m/s)",
    "  /meteor [ahead]      the destroyer: a world-ending",
    "    destroyer          strike on the body you stand on",
    "  /dust <kg> [reach]   fine dust lofted over you (1e7:",
    "                       night at noon)",
    "  /erupt               fills the nearest live volcano's",
    "                       chamber to bursting: it erupts",
    "  /quake [go]          when and where this world quakes next",
    "  /ignite [r]          sets alight what burns within r m",
    "                       of you (1 to 16; 3 if left out)",
    "  /elevator [1-5]      creative: a space elevator of that",
    "                       stage, and you in its yard",
    "  /robots [cancel]     the flying robots and their work (or",
    "                       drop all planned work)",
    "  /heal, /feed [n]     full health, full hunger (or n)",
    "  /hurt <points>       takes health: 2 points a segment",
    "  /journal             the journal's entries, by name",
    "  /look [species colour]  your look and the looks there are;",
    "    [random]           sets one, or another at random",
    "  /players             who is online",
    "  /help                this list",
    "Creative: double space flies, the wheel sets the speed.",
    "While the chat is open: the wheel scrolls it, a click on a",
    "place (x,y,z) goes there in creative.",
];

/// The first `x,y,z` in a chat line (three comma-joined numbers, as `at=` writes): a unit direction from a body's
/// centre; none for zero or non-finite.
pub fn place_in(line: &str) -> Option<glam::DVec3> {
    line.split(|c: char| c.is_whitespace() || c == '(' || c == ')').find_map(|w| {
        let n: Vec<f64> = w.trim_end_matches(['.', ':', ';']).split(',').map(|v| v.parse::<f64>().ok()).collect::<Option<_>>()?;
        let d = (n.len() == 3).then(|| glam::DVec3::new(n[0], n[1], n[2]))?;
        // (try_normalize: a length that overflows to infinity gives none, not a zero vector and a NaN stand point)
        d.try_normalize()
    })
}

/// The commands HELP names, in its order: each `/word` of a line that starts with one.
pub fn commands() -> Vec<&'static str> {
    HELP.iter()
        .filter(|l| l.trim_start().starts_with('/'))
        .flat_map(|l| l.split_whitespace().filter_map(|w| w.strip_prefix('/')).map(|w| w.trim_end_matches(',')))
        .fold(Vec::new(), |mut v, w| {
            if !v.contains(&w) {
                v.push(w);
            }
            v
        })
}

/// Command-line completions (ADR 0023): where the typed word starts in `line` and what could stand there. The server's
/// `command` runs them; `commands_complete_to_known_words` checks the list.
pub fn complete(line: &str) -> (usize, Vec<String>) {
    let Some(rest) = line.strip_prefix('/') else { return (line.len(), Vec::new()) };
    let words: Vec<String> = rest.split(' ').filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    let typed = if rest.ends_with(' ') || rest.is_empty() { 0 } else { 1 };
    let before = &words[..words.len() - typed];
    // a block's name has spaces: after /give and /place everything typed is one name
    let (at, options): (usize, Vec<String>) = match before.first().map(String::as_str) {
        Some("give" | "place") => {
            // the command is a whole word, so a space follows it
            let at = line.len() - rest[rest.find(' ').unwrap_or(0)..].trim_start().len();
            (at, crate::blocks::BLOCKS.placeable().map(|d| d.name.clone()).collect())
        }
        first => {
            // /goto takes every body's name and words (data/bodies.toml), and the sun
            let names: Vec<String> = crate::bodies::BODIES.iter().flat_map(|r| std::iter::once(r.name.to_lowercase()).chain(r.words.clone())).collect();
            let places: Vec<&str> = names.iter().map(String::as_str).chain(["sun"]).collect();
            let cmds = commands();
            let fluids: Vec<String> = crate::fluids::FLUIDS.now().names().split(", ").map(str::to_string).collect();
            let fluids: Vec<&str> = fluids.iter().map(String::as_str).collect();
            let starts: Vec<&str> = crate::starts::STARTS.iter().map(|s| s.name.as_str()).collect();
            let words: &[&str] = match (first, before.get(1).map(String::as_str), before.len()) {
                (None, _, _) => &cmds,
                (Some("timewarp" | "warp"), None, 1) => &["1", "10", "100", "1000", "10000", "up", "down"],
                (Some("time"), None, 1) => &["set", "add"],
                (Some("sleep"), None, 1) => &["yes", "8"],
                (Some("time"), Some("set"), 2) => &["sunrise", "day", "noon", "sunset", "night", "midnight", "spring", "summer", "autumn", "winter"],
                (Some("start"), None, 1) => &starts,
                (Some("playmode" | "gamemode"), None, 1) => &["creative", "survival", "spectator"],
                (Some("weather"), None, 1) => &["clear", "cloudy", "rain", "storm", "windy", "snow", "fog", "hail", "rainbow", "auto"],
                (Some("fluid"), None, 1) => &fluids,
                (Some("meteor"), None, 1) => &["ahead", "destroyer"],
                (Some("meteor"), Some("ahead"), 2) => &["destroyer"],
                (Some("goto"), None, 1) => &places,
                (Some("deliver"), None, 1) => &["back"],
                _ => &[],
            };
            (line.len() - rest.rsplit(' ').next().unwrap_or("").len(), words.iter().map(|w| w.to_string()).collect())
        }
    };
    let part = line[at..].to_lowercase();
    // a word typed out in full needs no list
    (at, options.into_iter().filter(|o| o.to_lowercase().starts_with(&part) && o.to_lowercase() != part).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;

    /// Every server command is in /help and completes, with its words (the developer, 2026-12-03).
    #[test]
    fn help_and_completions_cover_the_commands_and_their_words() {
        assert!(commands().contains(&"dust"), "{:?}", commands());
        let c = |l: &str| complete(l).1;
        assert_eq!(c("/weather st"), ["storm"]);
        assert!(c("/weather ").contains(&"auto".to_string()));
        assert_eq!(c("/fluid la"), ["lava"]);
        assert_eq!(c("/meteor d"), ["destroyer"]);
        assert_eq!(c("/meteor ahead "), ["destroyer"]);
        assert_eq!(c("/playmode sp"), ["spectator"]);
    }

    /// The sprint bit (ADR 0118) survives the bytes, and an input in the bytes from before reads as not sprinting.
    #[test]
    fn the_sprint_bit_rides_the_wire_and_old_inputs_walk() {
        let walk = Input { mv: [1.0, 0.25], jump: true, fwd: [1.0, 0.0, 0.0], pitch: 0.3, fly: 0.0, t: 12.5, ..Default::default() };
        let inputs = vec![walk, Input { sprint: true, ..walk }, walk];
        let bytes = |m: &ToServer| postcard::to_stdvec(m).unwrap();
        let back = |m: &ToServer| postcard::from_bytes::<ToServer>(&bytes(m)).unwrap().unpacked();
        assert_eq!(back(&ToServer::steps(7, inputs.clone())), ToServer::Steps { first: 7, inputs: inputs.clone() });
        assert!(matches!(ToServer::steps(7, vec![walk]), ToServer::Steps { .. }), "no sprint: the old message");
        assert_eq!(back(&ToServer::input(inputs[1])), ToServer::Input(inputs[1]));
        // an `Input` as it was written before the bit: the same fields in the same order
        let old = (walk.mv, walk.jump, walk.fwd, walk.pitch, walk.turn, walk.tilt, walk.roll, walk.fly, walk.down, walk.t);
        let read: Input = postcard::from_bytes(&postcard::to_stdvec(&old).unwrap()).unwrap();
        assert_eq!((read, read.sprint), (walk, false));
        assert_eq!(postcard::to_stdvec(&inputs[1]).unwrap(), postcard::to_stdvec(&old).unwrap(), "the bit is not in the old bytes");
    }

    /// ADR 0341: a loose stack of a block item (dirt) or of an item passes the client's check; air or an id no
    /// build has does not (a dug block's stack was dropped whole, so nothing dug was drawn).
    #[test]
    fn a_loose_stack_of_a_block_or_an_item_fits_and_nothing_else() {
        let w = crate::world::World::new(256, 32, 5);
        let msg = |item: u16| ToClient::Rigid { full: vec![], poses: vec![], gone: vec![], loose: vec![(1, crate::rigid::Loose { stack: crate::items::Stack::new(item, 3), size: glam::DVec3::splat(0.2), kg: 5.0, wait: (0, 0), mark: 0 })] };
        assert!(fits(&w, &msg(crate::blocks::BLOCKS.id("dirt"))), "a block item");
        assert!(fits(&w, &msg(crate::items::ITEMS.named("iron ingot").unwrap())), "an item");
        assert!(!fits(&w, &msg(crate::blocks::AIR)) && !fits(&w, &msg(u16::MAX)), "air or an unknown id");
    }

    /// The wire's version (ADR [number at merge, 2026-12-03]): another build's peer is still heard naming it, with the
    /// reason both show; a recording's Hello before it reads as 0.
    #[test]
    fn a_first_message_of_another_version_names_it() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let mut raw = TcpStream::connect(addr).unwrap();
        let server: Link<ToClient, ToServer> = tcp(l.accept().unwrap().0).unwrap();
        // a later client: Hello, its name, version 9, then a field this build does not know
        let frame = postcard::to_stdvec(&(0u32, "ape".to_string(), 9u32, [7u8; 3], "more".to_string(), 1e300f64)).unwrap();
        raw.write_all(&(frame.len() as u32 + 1).to_le_bytes()).unwrap();
        raw.write_all(&frame).unwrap();
        raw.write_all(&[0xff]).unwrap();
        assert_eq!(server.rx.recv().unwrap(), ToServer::Hello { name: "ape".into(), version: 9 });
        assert!(server.rx.recv().is_err(), "then closed");
        // a later server's Welcome: its version first, the rest another layout
        let client: Link<ToServer, ToClient> = tcp(TcpStream::connect(addr).unwrap()).unwrap();
        let mut peer = l.accept().unwrap().0;
        let frame = postcard::to_stdvec(&(0u32, 9u32, u64::MAX, "?".to_string())).unwrap();
        peer.write_all(&(frame.len() as u32).to_le_bytes()).unwrap();
        peer.write_all(&frame).unwrap();
        match client.rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(ToClient::Welcome { version, .. }) => assert_eq!(other_version(version, PROTOCOL).as_deref(), Some("The server runs an older version than your game: try again once it is updated")),
            other => panic!("{other:?}"),
        }
        assert_eq!(other_version(PROTOCOL, PROTOCOL), None);
        // (the review of 38cc9f0f) a server from before the version: its Welcome began with the player's id, from 1
        // up; read as this layout that id is the version, which must never match
        for id in [1u32, 2, 1000, 1 << 20] {
            let old = postcard::to_stdvec(&(0u32, id, 7i32, vec![(1536i32, Some(42u64))], 9u64, 8u64, 2u8)).unwrap();
            let version = match postcard::from_bytes::<ToClient>(&old).ok().or_else(|| ToClient::other_version(&old)) {
                Some(ToClient::Welcome { version, .. }) => version,
                other => panic!("{other:?}"),
            };
            assert_ne!(version, PROTOCOL, "an old server's id {id} names another version");
        }
        // a recording's Hello of the old layout, its name last
        let old = postcard::to_stdvec(&(0u32, "ape".to_string())).unwrap();
        assert_eq!(postcard::from_bytes::<ToServer>(&old).unwrap(), ToServer::Hello { name: "ape".into(), version: 0 });
        assert_eq!(postcard::from_bytes::<ToServer>(&postcard::to_stdvec(&ToServer::hello("ape".into())).unwrap()).unwrap(), ToServer::hello("ape".into()));
    }

    #[test]
    fn tcp_round_trip() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let client: Link<ToServer, ToClient> = tcp(TcpStream::connect(addr).unwrap()).unwrap();
        let server: Link<ToClient, ToServer> = tcp(l.accept().unwrap().0).unwrap();
        let e = ToServer::Edit { seq: 4, shape: Shape::one(Block { body: 0, face: 3, pos: IVec3::new(5, -7, 9) }), material: 2, put: None };
        client.send(ToServer::hello("bot".into()));
        client.send(e.clone());
        assert_eq!(server.rx.recv().unwrap(), ToServer::hello("bot".into()));
        assert_eq!(server.rx.recv().unwrap(), e);
        server.send(ToClient::Welcome { version: PROTOCOL, id: 1, seed: 7, bodies: vec![(1536, Some(42)), (416, Some(43)), (128, None)], blocks: 9, items: 8, gen: 2 });
        assert_eq!(client.rx.recv().unwrap(), ToClient::Welcome { version: PROTOCOL, id: 1, seed: 7, bodies: vec![(1536, Some(42)), (416, Some(43)), (128, None)], blocks: 9, items: 8, gen: 2 });
        drop(server);
        assert!(client.rx.recv().is_err(), "a dropped peer closes the link");
    }

    /// A peer that goes quiet without closing its socket (a laptop asleep) is dropped after the silence; two
    /// idle links keep each other alive with pings that never come out as messages.
    #[test]
    fn a_silent_peer_is_dropped_and_an_idle_one_is_not() {
        use std::time::{Duration, Instant};
        let silent = Duration::from_millis(600);
        let lim = Limits { ping: Duration::from_millis(100), silent, ..Limits::TCP };
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        // a raw socket that never writes: a ghost
        let _ghost = TcpStream::connect(addr).unwrap();
        // (the clock starts before the link does: its silence is counted from its own start)
        let t = Instant::now();
        let server: Link<ToClient, ToServer> = tcp_with(l.accept().unwrap().0, lim).unwrap();
        assert!(matches!(server.rx.recv_timeout(silent * 5), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)), "the ghost's link closes");
        // (a socket's read timeout may fire a few ms early on Windows: 599.8 ms was seen for 600)
        assert!(t.elapsed() >= silent - Duration::from_millis(20) && t.elapsed() < silent * 4, "{:?}", t.elapsed());
        // two of our own ends, both idle for three silences: still open, nothing delivered
        let client: Link<ToServer, ToClient> = tcp_with(TcpStream::connect(addr).unwrap(), lim).unwrap();
        let server: Link<ToClient, ToServer> = tcp_with(l.accept().unwrap().0, lim).unwrap();
        assert!(matches!(server.rx.recv_timeout(silent * 3), Err(std::sync::mpsc::RecvTimeoutError::Timeout)));
        assert!(matches!(client.rx.recv_timeout(Duration::from_millis(10)), Err(std::sync::mpsc::RecvTimeoutError::Timeout)));
        client.send(ToServer::Respawn);
        assert_eq!(server.rx.recv_timeout(silent).unwrap(), ToServer::Respawn);
    }

    /// A flood fills the messages waiting to be taken past `in_max`: the link closes, with what came before it.
    #[test]
    fn a_flood_closes_the_link() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let client: Link<ToServer, ToClient> = tcp(TcpStream::connect(addr).unwrap()).unwrap();
        let server: Link<ToClient, ToServer> = tcp_with(l.accept().unwrap().0, Limits { in_max: 100, ..Limits::TCP }).unwrap();
        for _ in 0..150 {
            client.send(ToServer::Respawn);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        let mut got = 0;
        let end = loop {
            match server.rx.recv_timeout(std::time::Duration::from_secs(1)) {
                Ok(_) => got += 1,
                Err(e) => break e,
            }
        };
        assert_eq!((got, end), (100, std::sync::mpsc::RecvTimeoutError::Disconnected), "the link closed at the 101st, after the 100 before it");
    }

    /// A game that loads reads nothing from its welcome to its first frame, and its first start after an update makes the
    /// graphics pipelines anew, a minute and more: ten minutes of 40 messages a second wait for it, the link still open.
    #[test]
    fn a_game_that_loads_long_keeps_its_link() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = join(TcpStream::connect(l.local_addr().unwrap()).unwrap()).unwrap();
        let server: Link<ToClient, ToServer> = tcp(l.accept().unwrap().0).unwrap();
        let sent = 10 * 60 * 40;
        for k in 0..sent {
            server.send(ToClient::Chat(k.to_string()));
        }
        // (all of them come while none is taken)
        std::thread::sleep(std::time::Duration::from_secs(2));
        for k in 0..sent {
            let m = client.rx.recv_timeout(std::time::Duration::from_secs(5));
            assert!(matches!(&m, Ok(ToClient::Chat(s)) if *s == k.to_string()), "message {k} of {sent}: {m:?}");
        }
    }

    /// A peer that never reads: bytes waiting pass `out_max` and the link closes, bounding the sender's memory.
    #[test]
    fn a_peer_that_never_reads_is_dropped() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let _deaf = TcpStream::connect(addr).unwrap();
        let server: Link<ToClient, ToServer> = tcp_with(l.accept().unwrap().0, Limits { out_max: 8 << 20, ..Limits::TCP }).unwrap();
        // 64 MiB offered; the socket's buffers take a few MiB, the queue 8
        let piece = ToClient::Map { piece: 0, pieces: 1, bytes: vec![7; 1 << 20] };
        for _ in 0..64 {
            server.send(piece.clone());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(matches!(server.rx.recv_timeout(std::time::Duration::from_secs(2)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)), "the link is closed");
    }

    /// A message naming a missing body, face, cell or block id fails `fits`; one whose cells all exist passes.
    #[test]
    fn a_message_of_cells_the_world_lacks_does_not_fit() {
        let w = crate::world::World::new(1536, 64, 1337);
        let good = Block { body: 0, face: 3, pos: IVec3::new(5, 7, 9) };
        let bad = [Block { body: 999, ..good }, Block { face: 7, ..good }, Block { pos: IVec3::new(-1, 7, 9), ..good }, Block { pos: IVec3::new(5, 7, 1 << 20), ..good }];
        assert!(fits(&w, &ToClient::Edits(vec![(good, 1)])));
        assert!(fits(&w, &ToClient::Chat("hi".into())));
        assert!(!fits(&w, &ToClient::Edits(vec![(good, u16::MAX)])), "an unknown block id");
        for b in bad {
            for m in [
                ToClient::Edits(vec![(good, 1), (b, 1)]),
                ToClient::Taken(vec![(b, 1)]),
                ToClient::Piles(vec![(b, Vec::new())]),
                ToClient::Marks { death: None, home: Some(b) },
                ToClient::Fires(vec![(b, true)]),
                ToClient::Rooms(vec![b]),
                ToClient::Stores(crate::stores::Told::Found(crate::stores::Found { spots: vec![(good, 1), (b, 1)], ..Default::default() })),
                ToClient::Digging { id: 1, at: Some((Shape::one(b), 0.0, 0.0)) },
                ToClient::Events(vec![crate::events::Event::Fall { from: b, to: good, block: 1 }]),
            ] {
                assert!(!fits(&w, &m), "{m:?}");
            }
        }
    }

    /// ADR 0443: a cable's look and its reading ride the wire; a reading of a cell the world lacks, a heat over 100 or a
    /// number not finite does not fit.
    #[test]
    fn a_cable_look_and_its_reading_ride_the_wire() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let client: Link<ToServer, ToClient> = tcp(TcpStream::connect(addr).unwrap()).unwrap();
        let server: Link<ToClient, ToServer> = tcp(l.accept().unwrap().0).unwrap();
        let at = Block { body: 0, face: 3, pos: IVec3::new(5, 7, 9) };
        let reading = ToClient::Cable { at, flow: 2100.0, limit: 3600.0, loss: 84.5, heat: 60, leak: 57.6 };
        for m in [ToServer::Look(Some(at)), ToServer::Look(None)] {
            client.send(m.clone());
            assert_eq!(server.rx.recv().unwrap(), m);
        }
        server.send(reading.clone());
        assert_eq!(client.rx.recv().unwrap(), reading);
        let w = crate::world::World::new(1536, 64, 1337);
        assert!(fits(&w, &reading));
        let bad = [
            ToClient::Cable { at: Block { body: 999, ..at }, flow: 1.0, limit: 1.0, loss: 0.0, heat: 0, leak: 0.0 },
            ToClient::Cable { at, flow: 1.0, limit: 1.0, loss: 0.0, heat: 0, leak: -1.0 },
            ToClient::Cable { at, flow: 1.0, limit: 1.0, loss: 0.0, heat: 101, leak: 0.0 },
            ToClient::Cable { at, flow: f32::NAN, limit: 1.0, loss: 0.0, heat: 0, leak: 0.0 },
            ToClient::Cable { at, flow: 1.0, limit: f32::INFINITY, loss: 0.0, heat: 0, leak: 0.0 },
            ToClient::Cable { at, flow: 1.0, limit: 1.0, loss: -1.0, heat: 0, leak: 0.0 },
        ];
        for m in bad {
            assert!(!fits(&w, &m), "{m:?}");
        }
    }

    /// Messages a bad peer could size or index with (Waves' GPU texture, Water's unchecked columns) are checked like
    /// cell edits: a missing body, face, column or sea does not fit.
    #[test]
    fn sea_and_water_messages_of_cells_the_world_lacks_do_not_fit() {
        let w = crate::world::World::new(768, 256, 7);
        let (n, m) = (w.bodies[0].n, (w.bodies[0].n / crate::waves::CELL) as u16);
        let (tile, col) = (crate::liquid::Col::new(0, 2, 0, 0), crate::liquid::Col::new(0, 2, 4, 5));
        let good = ToClient::Water(vec![(tile, vec![(col, vec![(0, 2, 3)])])]);
        assert!(fits(&w, &good), "a column of the grid");
        let bad = crate::liquid::Col::new(0, 2, n, 0);
        assert!(!fits(&w, &ToClient::Water(vec![(tile, vec![(bad, Vec::new())])])), "a column past the face");
        assert!(!fits(&w, &ToClient::Water(vec![(crate::liquid::Col::new(999, 2, 0, 0), Vec::new())])), "no body 999");
        assert!(!fits(&w, &ToClient::Water(vec![(crate::liquid::Col::new(0, 7, 0, 0), Vec::new())])), "no face 7");
        assert!(!fits(&w, &ToClient::FarWater(vec![(crate::liquid::Col::new(0, 7, 0, 0), Vec::new())])), "no face 7");
        assert!(fits(&w, &ToClient::FarWater(vec![(tile, vec![(0, 1.0, 0)])])), "a far copy of a column");
        // a sea's `m` is its body's cells a face edge: anything else would size a huge texture
        assert!(fits(&w, &ToClient::Waves { body: 0, m, cells: vec![(3, [1, 2, 3])] }));
        assert!(!fits(&w, &ToClient::Waves { body: 0, m: 65535, cells: Vec::new() }), "a sea of no such size");
        assert!(!fits(&w, &ToClient::Waves { body: 0, m, cells: vec![(6 * m as u32 * m as u32, [0; 3])] }), "a cell past the sea");
        assert!(!fits(&w, &ToClient::Waves { body: 999, m, cells: Vec::new() }), "no body 999");
    }

    /// A client that lacks the map gets it in pieces, and what the server sent meanwhile still comes, in order.
    #[test]
    fn a_missing_map_comes_in_pieces() {
        let cells = 6 * 384 * 384;
        let bytes = crate::bake::Map { version: crate::bake::VERSION, seed: -12345, n: 3072, m: 384, h: (0..cells).map(|c| c as f32).collect(), biome: vec![4; cells], rock: vec![0; cells], table: vec![0.0; cells], ..crate::bake::Map::empty() }.to_bytes();
        let map = crate::bake::Map::from_bytes(&bytes).unwrap();
        // a run before this one kept it: this client must not have it yet
        let _ = std::fs::remove_file(crate::bake::file(-12345, 3072));
        let (mut client, server) = local::<ToServer, ToClient>();
        let hash = map.hash;
        let t = std::thread::spawn(move || {
            assert_eq!(server.rx.recv().unwrap(), ToServer::Map(hash));
            server.send(ToClient::Chat("before".into()));
            let pieces = map_pieces(&map);
            assert!(pieces.len() > 2);
            for p in pieces {
                server.send(p);
            }
            server.send(ToClient::Chat("after".into()));
        });
        let got = fetch_map(&mut client, 0, -12345, 3072, hash).unwrap();
        t.join().unwrap();
        assert_eq!((got.hash, got.h[1000]), (hash, 1000.0));
        assert_eq!(client.rx.recv().unwrap(), ToClient::Chat("before".into()));
        assert_eq!(client.rx.recv().unwrap(), ToClient::Chat("after".into()));
        assert!(crate::bake::find(-12345, 3072, Some(hash)).is_some(), "kept");
    }

    /// What comes during a download is held, up to the link's inbound bound; past it the download fails.
    #[test]
    fn a_download_holds_no_more_than_the_inbound_bound() {
        let cells = 6 * 384 * 384;
        let bytes = crate::bake::Map { version: crate::bake::VERSION, seed: -12347, n: 3072, m: 384, h: vec![2.0; cells], biome: vec![4; cells], rock: vec![0; cells], table: vec![0.0; cells], ..crate::bake::Map::empty() }.to_bytes();
        let map = crate::bake::Map::from_bytes(&bytes).unwrap();
        let _ = std::fs::remove_file(crate::bake::file(-12347, 3072));
        let (mut client, server) = local::<ToServer, ToClient>();
        let hash = map.hash;
        for _ in 0..Limits::JOIN.in_max + 1 {
            server.send(ToClient::Chat("meanwhile".into()));
        }
        for p in map_pieces(&map) {
            server.send(p);
        }
        assert!(fetch_map(&mut client, 0, -12347, 3072, hash).is_err());
    }

    /// The room for `Limits::JOIN` is made at once: it stays small.
    #[test]
    fn the_room_for_a_loading_game_is_small() {
        let mb = Limits::JOIN.in_max * (size_of::<ToClient>() + 8) / 1_000_000;
        assert!(mb < 32, "{mb} MB");
    }

    /// A download trusts neither the piece's number nor the bytes it says there are: a piece past the count, a
    /// count that changes, or more bytes than `pieces` MiB are refused before a map is built from them.
    #[test]
    fn a_map_download_that_lies_about_its_pieces_is_refused() {
        let (mut client, server) = local::<ToServer, ToClient>();
        let hash = 0x0BAD_5EED_0BAD_5EED;
        let e = |r: Result<std::sync::Arc<crate::bake::Map>, String>| match r {
            Err(e) => e,
            Ok(_) => panic!("a lying map download passed"),
        };
        // a piece whose index is at its count
        server.send(ToClient::Map { piece: 2, pieces: 2, bytes: vec![0; 8] });
        assert!(e(fetch_map(&mut client, 0, 1, 64, hash)).contains("piece"));
        // a count that changes between pieces
        let (mut client, server) = local::<ToServer, ToClient>();
        server.send(ToClient::Map { piece: 0, pieces: 2, bytes: vec![0; 8] });
        server.send(ToClient::Map { piece: 1, pieces: 3, bytes: vec![0; 8] });
        server.send(ToClient::Map { piece: 2, pieces: 3, bytes: vec![0; 8] });
        assert!(e(fetch_map(&mut client, 0, 1, 64, hash)).contains("pieces"));
        // more bytes than the count allows
        let (mut client, server) = local::<ToServer, ToClient>();
        server.send(ToClient::Map { piece: 0, pieces: 1, bytes: vec![0; (1 << 20) + 1] });
        assert!(e(fetch_map(&mut client, 0, 1, 64, hash)).contains("longer"));
    }

    /// The download reports each piece as it comes (received / total) and ends at 1.
    #[test]
    fn a_map_download_reports_its_pieces() {
        let cells = 6 * 384 * 384;
        let bytes = crate::bake::Map { version: crate::bake::VERSION, seed: -12346, n: 3072, m: 384, h: vec![1.0; cells], biome: vec![4; cells], rock: vec![0; cells], table: vec![0.0; cells], ..crate::bake::Map::empty() }.to_bytes();
        let map = crate::bake::Map::from_bytes(&bytes).unwrap();
        let _ = std::fs::remove_file(crate::bake::file(-12346, 3072));
        let (mut client, server) = local::<ToServer, ToClient>();
        let (hash, p) = (map.hash, std::sync::Arc::new(crate::bake::Progress::default()));
        let seen = p.clone();
        // the server sends every piece whatever it sees (no assert in its thread: a failed one would leave the
        // client waiting out its timeout), and what the client reported after each comes back to be checked here
        let t = std::thread::spawn(move || {
            let asked = server.rx.recv().ok();
            let pieces = map_pieces(&map);
            let n = pieces.len();
            let mut got = Vec::new();
            // one deadline for the whole download, so a wrong report fails in seconds
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            for (k, piece) in pieces.into_iter().enumerate() {
                server.send(piece);
                let want = (k + 1) as f32 / n as f32;
                while seen.get().1 < want && std::time::Instant::now() < end {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                got.push((seen.get(), (DOWNLOAD, want)));
            }
            (asked, got)
        });
        let fetched = crate::bake::reporting(p.clone(), || fetch_map(&mut client, 0, -12346, 3072, hash));
        let (asked, got) = t.join().unwrap();
        assert_eq!(asked, Some(ToServer::Map(hash)));
        assert!(got.len() > 2);
        for (k, (seen, want)) in got.iter().enumerate() {
            assert_eq!(seen, want, "piece {k} of {}", got.len());
        }
        fetched.unwrap();
        assert_eq!(p.get().1, 1.0);
    }

    /// A chat line's place (bugs/2026-11-25_20-15-07): the volcanoes' x,y,z, made a unit long; words that are
    /// not three numbers are none.
    #[test]
    fn a_chat_line_gives_its_place() {
        let d = place_in("the volcano at 0.600,0.000,-0.800 erupts").unwrap();
        assert!((d - glam::DVec3::new(0.6, 0.0, -0.8)).length() < 1e-9, "{d}");
        assert!((place_in("gone to (0,0,2).").unwrap() - glam::DVec3::Z).length() < 1e-9);
        assert_eq!(place_in("0,0,2"), Some(glam::DVec3::Z));
        for none in ["it is 14:30 here", "1,2", "1,2,3,4", "0,0,0", "a,b,c", "nan,1,1", "1e300,1e300,1e300", ""] {
            assert_eq!(place_in(none), None, "{none}");
        }
    }

    #[test]
    fn commands_complete() {
        let c = |l: &str| complete(l);
        // every command /help names (bugs/2026-11-25_20-15-07: /erupt, /look and others were missing)
        let all = ["time", "sleep", "sign", "playmode", "give", "place", "grow", "structure", "start", "spawn", "goto", "deliver", "timewarp", "weather", "heat", "sea", "fluid", "body", "fall", "find", "shiphit", "shipfault", "meteor", "dust", "erupt", "quake", "ignite", "elevator", "robots", "heal", "feed", "hurt", "journal", "look", "players", "help"];
        assert_eq!(c("/"), (1, all.map(String::from).to_vec()));
        assert_eq!(c("/e"), (1, vec!["erupt".to_string(), "elevator".to_string()]));
        assert_eq!(c("/h"), (1, ["heat", "heal", "hurt", "help"].map(String::from).to_vec()));
        assert_eq!(c("/g"), (1, vec!["give".to_string(), "grow".to_string(), "goto".to_string()]));
        assert_eq!(c("/time "), (6, vec!["set".to_string(), "add".to_string()]));
        assert_eq!(c("/sleep "), (7, vec!["yes".to_string(), "8".to_string()]));
        assert_eq!(c("/time set N"), (10, vec!["noon".to_string(), "night".to_string()]));
        assert_eq!(c("/PlayMode c"), (10, vec!["creative".to_string()]));
        assert_eq!(c("/goto luna "), (11, vec![]));
        let s = |v: &[&str]| v.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(c("/goto "), (6, s(&["terra", "home", "spawn"]).into_iter().chain(crate::bodies::BODIES[1..].iter().map(|b| b.name.to_lowercase())).chain(s(&["sun"])).collect::<Vec<_>>()));
        assert_eq!(c("/goto j"), (6, s(&["jupiter"])));
        assert_eq!(c("/goto c"), (6, s(&["callisto", "charon", "ceres"])));
        assert_eq!(c("/goto m"), (6, s(&["mars", "mercury", "mimas", "miranda"])));
        assert_eq!(c("/goto L"), (6, s(&["luna"])));
        assert_eq!(c("/goto t"), (6, s(&["terra", "tethys", "titan", "titania", "triton"])));
        assert_eq!(c("hello"), (5, vec![]));
        // a block's name is one word for this, spaces and all
        let (at, v) = c("/give blue la");
        assert_eq!((at, v), (6, vec!["blue lamp".to_string()]));
        assert_eq!(c("/give stone 5").1, Vec::<String>::new());
        assert_eq!(c("/place blue la"), (7, vec!["blue lamp".to_string()]));
        assert_eq!(c("/p"), (1, vec!["playmode".to_string(), "place".to_string(), "players".to_string()]));
        // the completion put in place completes nothing more
        let (at, v) = c("/time set no");
        assert_eq!(format!("{}{}", &"/time set no"[..at], v[0]), "/time set noon");
    }
}
