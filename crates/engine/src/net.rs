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
/// told `other_version`'s reason and let go. Raise it with every change to a message's layout.
/// (High, so no player id an older server put first in its Welcome, from 1 up, reads as this one.)
pub const PROTOCOL: u32 = 0x7A_0025;

impl ToServer {
    /// This build's first message.
    pub fn hello(name: String) -> Self {
        ToServer::Hello { name, version: PROTOCOL }
    }
}

/// The reason a client and a server of other wire versions part, None when they match.
pub fn other_version(server: u32, client: u32) -> Option<String> {
    (server != client).then(|| format!("server is version {server}, client {client}: update"))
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
    /// First message: the player's name and the client's `PROTOCOL` (ADR [number at merge, 2026-12-03]). The
    /// version is last so a recording from before it reads (as 0); it stays the first variant, its name and version
    /// in this order and anything new after them, so another build's Hello is still read that far.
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
    /// Dig (`material` 0) or place a shape. The server applies all of it or none and answers `Done` with the
    /// same `seq`, after the `Edits` that carry what it changed. `put`: the turned block a single cell's place goes down
    /// as, as the client drew it (`edit::facing`; taken when `edit::turns_into` says the item can); None, the server
    /// turns it by the player's look.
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
    /// The shape this survival player now holds the dig on, or none: let go or looking elsewhere (ADR 0034).
    /// The server counts the time held on it (`edit::Hold`) and takes the dig's `Edit` only once it has had
    /// its `edit::dig_time`; a shape left keeps its time for `edit::DIG_KEEP_S`.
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
    /// The place button on block `at` that opens a window (`blocks::Def::window`, ADR 0140): within
    /// `items::BENCH_REACH` and alive, the server opens it for this player (a workbench: the grid's 3 x 3 counts
    /// while it stays within reach). Nothing is answered.
    Use(Block),
    /// The inventory screen closed: the grid's cells go back into the slots (what does not fit at the feet) and a
    /// window opened by `Use` closes.
    Close,
    /// The cast the furnace at `at` works its ingots into (a `cast` row's name), or none (ADR 0141):
    /// alive, within `items::BENCH_REACH`, a furnace there and a cast it reaches. Answered by its `Furnace`.
    Choose { at: Block, cast: Option<String> },
    /// Eat one of the food in hand (ADR 0210): alive, in survival, an item whose row `feeds`, hunger not
    /// full. Answered by `Vitals` and `Inventory`; refused, nothing.
    Eat,
    /// The dig button on animal `id` (ADR 0211): alive, not a spectator, its body within `herds::HIT_REACH` of
    /// the eye, at most one every `herds::HIT_WAIT_S`. Fist 1 point, a tool 2 + 2 a grade (a flint tool 4); a
    /// tool wears a use. Killed, it leaves its row's `meat` as raw meat in a pile.
    Hit(u32),
    /// A cell of rigid body `id` (ADR 0226; bugs/2026-11-26_14-51-04): `material` `AIR` breaks the block at `at` (its
    /// cell coordinates), a block places one there (a cell beside a solid one, the box growing). Within `REACH` of
    /// the feet, alive, not a spectator; survival pays a placed block and takes a broken one as a dig would take it
    /// (loose, or the tool in hand takes it), else nothing. Answered by `Done`; the body comes again whole.
    Body { seq: u32, id: u32, at: [i32; 3], material: u16 },
    /// The dev telescope's watch point, or none (bugs/2026-11-29_15-30-09, docs/design/telescope.md): while a
    /// creative or spectator player has one, what is near it counts as near the player too (the players, animals
    /// and events within `SEE`), and the herds there are kept awake. Sent on a change; ignored in survival.
    Watch(Option<[f64; 3]>),
    /// What the player has charted on the map (the client's seen masks, globe.rs `State::masks` as bytes): kept by
    /// its name beside the server's save and sent back on join (bugs/2026-11-30_20-01-19). Sent as it changes.
    Charts(Vec<u8>),
    /// A dev tool's beam (the dev laser or heat gun in hand, ADR draft-dev-tools): the look's unit direction and the
    /// power set by the wheel while the use button is held, None let go. Sent on a change, at most a tick apart. The
    /// server clamps the power (`DEV_POWER`) and fires it every tick from the eye while the tool is in hand and the
    /// player an operator (everyone on singleplayer's server), alive and no spectator.
    Beam(Option<([f32; 3], f32)>),
    /// The grapple gun in hand (ADR 0402) holds block `at` from the step numbered `from` on, or lets go: sent before that step is, so
    /// both sides are pulled through the same ones (`Input::hook`).
    Hook { from: u32, at: Option<Block> },
    /// The dig (`take`) or the place button on cart `id` (ADR 0402), within `items::BENCH_REACH`, alive, no spectator: taken up as its item, what it
    /// carried laid there (not one ridden); or ridden (`Seat` answers), an ore cart's slots opened (`Chest`).
    Cart { id: u32, take: bool },
    /// Cut the block in the open BlockCutter's input slot (the grid's first cell, `items::CRAFT_AT`) into `shape`
    /// (ADR 0420): alive, a cutter opened by `Use` within `items::BENCH_REACH`, a shape not empty, a block there that
    /// `cut::cuttable` takes. One block in, one piece out into the slots (at the feet when they are full). Answered
    /// by `Inventory`, and `Cuts` to everyone when the piece is new.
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
    You { step: u32, me: crate::phys::Player, time: f64, warp: f64, hunger: f64, push: glam::DVec3 },
    /// This player's mode, its slots (`items::SLOTS`: the hotbar, the worn pack, its rows, the grid) and the water in
    /// its bucket (units, `liquid::U` a block); sent on join, on change and after every `Items`. shortcut: the
    /// whole list (under 40 slots, a few hundred bytes), not slot deltas, as it changes a few times a second.
    Inventory { creative: bool, slots: Vec<crate::items::Slot>, water: u32 },
    /// Piles that changed, each whole (none: it is gone); every pile on join (ADR 0074). shortcut: every pile
    /// goes to every client; by region, as entities, when littered faces make the list long.
    Piles(Vec<(Block, Vec<crate::items::Slot>)>),
    /// Tiles of water (ADR 0020), each whole: the tile (`Col::tile`) and its stored columns, (floor, ceil,
    /// units) per gap; a column not listed is as generation gives it. A tile is sent when it changed by more
    /// than the dead band, or settled, since this client last had it: nearest first, within reach and a byte
    /// budget per tick.
    Water(Vec<(crate::liquid::Col, Vec<crate::liquid::ColWater>)>),
    /// Far water (ADR 0250): tiles past the whole tiles' reach, each a coarse copy that replaces what the client held of it
    /// (a whole tile too): per cell of `FAR_CELL` x `FAR_CELL` columns where stored fluid stands over what generation
    /// shows (a flood on land, lava), the cell (`FAR_CELL` cells a row, in the tile's i then j), its mean surface in
    /// layers and its fluid. Empty: the tile is as generation gives it.
    FarWater(Vec<(crate::liquid::Col, Vec<(u8, f32, u8)>)>),
    /// The wind sea on the planet's open sea (ADR 0255, `waves::Waves`): `m` cells a face edge, and the cells that
    /// changed past a step since this client was last told, each (face m^2 + j m + i, `Waves::sent`: Hs in 2 cm, the
    /// peak period in 0.1 s, the direction in 256ths of a turn from the face's +i toward +j). A cell never sent is calm.
    Waves { body: u16, m: u16, cells: Vec<(u32, [u8; 3])> },
    /// A line for the chat (ADR 0023): a player's words, an answer to a command, someone joining or leaving.
    Chat(String),
    /// This player's health, hunger and breath, 0 to `vitals::MAX` (ADR 0040, draft breath; the
    /// HUD shows breath only under MAX), and how it died while it is dead; sent on join and when what the HUD
    /// shows changes; `core` the core body temperature in tenths of a degree C (ADR 0296).
    Vitals { health: u8, hunger: u8, breath: u8, dead: Option<String>, core: i16 },
    /// Another player's dig (ADR 0034): the shape, the share of it done when this was sent and the share it
    /// gains a second (the client runs the cracks on from those), or none when it stopped or finished.
    Digging { id: u32, at: Option<(Shape, f32, f32)> },
    /// The live air where this player stands (W3, `weather::Weather::here`), every `AIR_EVERY` ticks on a
    /// planet whose map keeps a climate; none where the body under it has no air grid (Luna: its flags, chimes and
    /// wind stand still there, ADR 0431).
    Air(Option<crate::weather::Here>),
    /// The creature kinds by index (rows of `data/creatures.toml`), once on join (ADR 0083).
    Kinds(Vec<String>),
    /// The animals near this player that are new to it or changed, and those it no longer sees (ADR 0083).
    Animals { seen: Vec<Animal>, gone: Vec<u32> },
    /// Pick-ups taken (ADR 0082): the cell each lay in and the year (`clutter::year`); every one on join.
    /// shortcut: every mark to every client, as the piles.
    Taken(Vec<(crate::world::Block, u32)>),
    /// The planet's air as the client draws it (ADR 0076): every column (`all`, on join) or the columns that
    /// changed (by index), when the grid lands a step at world time `t` or a forced weather changes.
    Sky { t: f64, all: Vec<crate::weather::Cell>, changed: Vec<(u32, crate::weather::Cell)> },
    /// The answer to this player's prospecting `Strike` (ADR 0138): each element
    /// heard and its band (`ore::BANDS`), strongest first (`ore::prospect`); empty: the rock rings empty. With it
    /// the way to the strongest body, as coarse as its band (`ore::Bearing`, ADR 0242); none at traces.
    Prospect(Vec<(String, u8)>, Option<crate::ore::Bearing>, Vec<(String, crate::ore::Bearing)>),
    /// The furnace this player has open (`Use`, ADR 0141) as it is now: its slots, heat, fire, work and
    /// choice; sent on opening and on every tick it changes while open.
    Furnace { at: Block, f: crate::furnace::Furnace },
    /// Furnaces whose fire was lit (true) or went out, to everyone; every burning one on join: the model's
    /// `working` state (its fire, smoke, sound and light) plays while it burns.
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
    /// Snow, and ice and rock short of a block, in eighths (ADR 0189, `snow::Seen`): every column that shows
    /// some on join, then the columns whose eighths changed (None: nothing shows), at most once a second. Last of the
    /// variants, so an older server never sends it and an older client is never sent it by one of its own age.
    Layers(Vec<(crate::liquid::Col, Option<crate::snow::Seen>)>),
    /// Cells whose edit is gone, generation's again (ADR 0189: snow packed over a clutter plant melted or dug,
    /// the plant back): sent after the tick's `Edits`. Last of the variants, as `Layers`.
    Unedit(Vec<Block>),
    /// This player is a spectator now (true) or no longer (ADR 0202, `/playmode spectator`): it flies through
    /// everything with `phys::ghost` and acts on nothing. Sent on a change only (a join is never one). Last of the
    /// variants, as `Layers`.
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
    /// Rigid bodies (ADR 0226): `full` the bodies made since the last (on a join, all of them), whole; `poses` the
    /// bodies that moved this tick, each its id, centre and turn (x, y, z, w); `gone` the bodies snapped into the
    /// grid or removed; `loose` the loose stacks among `full` (ADR 0341), which a body's own bytes do not carry.
    /// Last of the variants, as `Layers`.
    Rigid { full: Vec<crate::rigid::Rigid>, poses: Vec<(u32, [f64; 3], [f64; 4])>, gone: Vec<u32>, loose: Vec<(u32, crate::rigid::Loose)> },
    /// The chest this player has open (`Use`, lane C) as it is now, its `items::CHEST_SLOTS` slots: sent on
    /// opening and on every tick it changes while open.
    Chest { at: Block, slots: Vec<crate::items::Slot> },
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
    /// overlay (F7) draws them.
    Gas(Vec<(Block, [f32; crate::gas::NS], f32)>),
    /// Scars on bodies' land (ADR 0351, `World::add_scar`): every one on join, each new one to everyone as it is
    /// made, wherever they are (the land is everyone's).
    Scars(Vec<(u16, crate::world::Scar)>),
    /// Ground impacts melted, by body (`World::set_melt`): every one on join, each new one and each that cooled a stage
    /// to everyone.
    Melts(Vec<(u16, crate::world::Melt)>),
    /// The other players' dev tool beams firing near this player (ADR 0361), each drawn as its own: sent when one
    /// starts, changes or stops, and once a second while any fire; empty once the last stops.
    Beams(Vec<Beam>),
    /// This player's radiation (`radiation`, Luna features 5 and 6), about once a second while what it shows changes
    /// and at once on a storm's change of phase: its dose, mSv, the
    /// rate, mSv an hour of the game's day, and a solar storm where they bite: (on, seconds to its start or its end).
    Radiation { dose: f32, rate: f32, storm: Option<(bool, u32)> },
    /// The cells the dev heat gun has warmed near this player (`devtools`, bugs/2026-12-04_18-45-25: its heat is the
    /// server's alone), K over the place's rest, once a second while there are any and once empty after: what the
    /// look-at panel reads for those blocks (`World::dev_hot`).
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
    /// The steel boilers' last second (ADR 0430), by the heart's cell: the share of its fire's full steam its shaft got (what it boiled
    /// less what the pipes on its wall took, the figure its shaft's torque is multiplied by), and the share of its best power its shaft
    /// takes, percent; to everyone once a second as they change and all of them to a joining client.
    /// (100, 100): nothing of them holds it back, or it is gone. Its fire the client knows (`Fires`, `Heats`).
    Boilers(Vec<(Block, u8, u8)>),
    /// The cable cell this player looks at (`ToServer::Look`, ADR 0443), after a power step that changed its reading and
    /// once when the look is set: the flow through it, its limit and its loss, W, and its run's heat, percent (smoking
    /// from 50); and what the cell leaks to ground, W ([draft], a wet bare wire). A machine looked at ([draft], the meter): its watts
    /// now as the flow, its rating as the limit, no loss, heat or leak. To that player only.
    Cable { at: Block, flow: f32, limit: f32, loss: f32, heat: u8, leak: f32 },
    /// The prospecting drill this player used (`Use`, ADR 0475): how it stands in words, what its hole found when it is done, and whether that is on
    /// the map.
    Drill { at: Block, line: String, found: Option<crate::survey::Finding>, saved: bool },
    /// Findings on the map (ADR 0475), each in place of one of the same cell: all of them to a joining client, then each saved or marked one.
    Findings(Vec<crate::survey::Finding>),
    /// The screen this player used ([draft]), about once a second while it is open: its network's power as the Compute Box reads it, or why
    /// it shows nothing (no power, no Compute Box beside it).
    /// `open`: the reply to its `Use`, which opens the panel (the rest only fill an open one).
    Screen { at: Block, open: bool, reading: Result<crate::power::Reading, String> },
    /// The machine this player looks at (`ToServer::Look`, [draft]: cooling, vacuum and the clean room): its casing's heat and the
    /// speed that leaves it, its vacuum and its air, as `cooling::Gauge`; sent as it changes. To that player only.
    Gauge { at: Block, gauge: crate::cooling::Gauge },
    /// Every pole line strung by hand ([draft], the power poles): each span's two poles. To a joining client, and to all whenever one is
    /// strung or taken down. shortcut: the whole list each time, not a delta; one when lines number in the thousands.
    Spans(Vec<(Block, Block)>),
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

/// Another player as its figure needs it (ADR 0212): the feet, the look's direction level with the ground and its
/// pitch over it (radians, up positive), what it does (`Mover::GROUND` ...), and `swing`, which counts its digs,
/// places, strikes and pick-ups (the arm swings when it changes).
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

/// A look's model is named `ape <species> <colour>` (data/models, painted by tools/paint_figures.py).
pub const LOOKS: &str = "ape ";

/// The look the player `name` is given when it first joins the universe of `seed` (ADR 0209, ADR 0212), one of
/// `n`: as good as random, another in another universe.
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

/// The download's stage name in `bake::Progress`.
pub const DOWNLOAD: &str = "downloading the map";

/// The baked map as `ToClient::Map` pieces of a MiB each.
pub fn map_pieces(map: &crate::bake::Map) -> Vec<ToClient> {
    let bytes = map.to_bytes();
    let pieces = bytes.len().div_ceil(1 << 20) as u32;
    bytes.chunks(1 << 20).enumerate().map(|(k, b)| ToClient::Map { piece: k as u32, pieces, bytes: b.to_vec() }).collect()
}

/// The most pieces a map may say it comes in: the 8 km planet's map is some 92 MiB, and a count far past it
/// would let a bad server name a map of gigabytes (the download holds it whole).
pub const MAP_PIECES_MAX: u32 = 512;

/// The baked map `Welcome` named (`n` its body's columns): from memory or the disk, else asked of the server
/// and kept. What the server sends meanwhile is put back ahead of the rest, so the client reads it as if nothing
/// happened.
pub fn fetch_map(link: &mut Link<ToServer, ToClient>, seed: i32, n: i32, hash: u64) -> Result<std::sync::Arc<crate::bake::Map>, String> {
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
            Ok(_) if held.len() >= Limits::TCP.in_max => return Err(format!("over {} messages came while the map did", Limits::TCP.in_max)),
            Ok(m) => held.push(m),
            Err(e) => return Err(format!("the server's map did not come: {e}")),
        }
    }
    let map = crate::bake::Map::from_bytes(&bytes)?;
    if map.hash != hash {
        return Err("the server's map is not the one it named".into());
    }
    // the link's bound kept: the new channel is bounded too, and the thread that fills it waits while it is
    // full, so the old one fills behind it and a TCP link closes as it would have. No deadlock: only that
    // thread waits, on the reader of `link.rx`, and its send fails once the link is dropped
    let (tx, rx) = std::sync::mpsc::sync_channel(Limits::TCP.in_max);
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
    Ok(crate::bake::keep(map))
}

/// True when every cell (and edit's block id) a server message names exists in `world`: the client and the bot
/// index by them unchecked, and a bad one would abort them, so a message that fails is dropped whole.
pub fn fits(world: &crate::world::World, m: &ToClient) -> bool {
    let ok = |b: &Block| Shape::one(*b).fits(world);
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
        ToClient::Piles(v) => v.iter().all(|(b, _)| ok(b)),
        ToClient::Fires(v) | ToClient::Pots(v) => v.iter().all(|(b, _)| ok(b)),
        ToClient::Turning(v) => v.iter().all(|(b, l)| ok(b) && *l <= crate::shaft::LEVELS),
        ToClient::Carts { seen, .. } => seen.iter().all(|c| ok(&c.at) && (0.0..=1.0).contains(&c.s) && c.v.abs() <= crate::rail::FASTEST),
        ToClient::WarmAir(v) | ToClient::DevHot(v) => v.iter().all(|(b, _)| ok(b)),
        ToClient::Gas(v) => v.iter().all(|(b, ..)| ok(b)),
        // (a scar on a body there is, its numbers finite: ADR 0351)
        ToClient::Melts(v) => v.iter().all(|(b, m)| (*b as usize) < crate::bodies::MAX && m.dir.is_finite() && m.dir.length() > 0.5 && m.reach.is_finite() && m.end.is_finite() && m.born.is_finite() && m.stage <= 2),
        ToClient::Scars(v) => v.iter().all(|(b, s)| (*b as usize) < crate::bodies::MAX && s.dir.is_finite() && s.dir.length() > 0.5 && [s.radius, s.depth, s.rim].iter().all(|x| x.is_finite() && *x >= 0.0)),
        ToClient::Marks { death, home } => death.iter().chain(home).all(ok),
        ToClient::Digging { at, .. } => at.as_ref().is_none_or(|(s, _, _)| s.fits(world)),
        ToClient::Furnace { at, .. } => ok(at),
        ToClient::Chest { at, slots } => ok(at) && slots.len() == crate::items::CHEST_SLOTS,
        ToClient::Heats(v) => v.iter().all(|(b, _)| ok(b)),
        ToClient::Pipes(v) => v.iter().all(|(b, fill, .., kind)| ok(b) && *fill <= 100 && (*kind as usize) < crate::fluids::FLUIDS.now().rows.len()),
        ToClient::Boilers(v) => v.iter().all(|(b, water, used)| ok(b) && *water <= 100 && *used <= 100),
        ToClient::Cable { at, flow, limit, loss, heat, leak } => ok(at) && [flow, limit, loss, leak].iter().all(|x| x.is_finite() && **x >= 0.0) && *heat <= 100,
        ToClient::Unedit(v) => v.iter().all(ok),
        ToClient::Gauge { at, gauge } => ok(at) && gauge.fits(),
        ToClient::Spans(v) => v.iter().all(|(a, b)| ok(a) && ok(b) && a.body == b.body),
        ToClient::Screen { at, reading, .. } => ok(at) && reading.as_ref().map_or_else(|why| why.len() <= 200, |r| r.fits()),
        ToClient::Spectator(_) | ToClient::Near(_) | ToClient::Looks(_) | ToClient::Seat(_) => true,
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

/// A TCP connection as a link: one thread writes outgoing messages, one reads incoming ones, as frames of a
/// little-endian u32 length and postcard bytes; a frame of length 0 is a ping, never a message. A link silent,
/// flooded or too slow past its `Limits` is closed. Either thread ending closes the link.
pub fn tcp<O, I>(stream: TcpStream) -> std::io::Result<Link<O, I>>
where
    O: Serialize + Send + 'static,
    I: Wire + Send + 'static,
{
    tcp_with(stream, Limits::TCP)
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
    /// The game's: a ping every 5 s and 30 s of silence; 4096 messages in (a walking client sends a few a tick
    /// and the server takes 64 a tick; the server sends a client 20-40 a second, so a client that stops
    /// reading for about two minutes); 128 MiB out (a join sends both maps, about 23 + 21 MB, and every edit,
    /// about 12 bytes each: at 1 Mbit/s the backlog stays near 60 MB).
    pub const TCP: Limits = Limits { ping: std::time::Duration::from_secs(5), silent: std::time::Duration::from_secs(30), in_max: 4096, out_max: 128 << 20 };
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
    "  /structure <name>    a file of data/structures stood five",
    "    [seed]             blocks ahead (a grown one: that seed)",
    "  /spawn <creature>    a row of data/creatures.toml ahead",
    "    [:speed] [live]    (live: a real animal)",
    "  /goto <where>        terra (home: the spawn), luna, mars,",
    "                       jupiter (a new world's: its cloud",
    "                       tops), or sun; in creative x,y,z:",
    "                       Terra's ground over that direction",
    "  /timewarp <n>        the clock n times faster (1 to 10000,",
    "                       up, down); . and , step it too",
    "  /weather <what>      clear cloudy rain storm snow, or auto",
    "  /heat <K>            the whole world's air K warmer (or",
    "                       with a minus colder; 0 the sun's own)",
    "  /fluid <name>        what creative's bucket pours (water,",
    "                       lava, oil: data/fluids.toml)",
    "  /body <n> [block]    an n-cube body (1 to 8) dropped ahead",
    "    [build]            (ADR 0226): debris snaps into the grid",
    "                       at rest, a build stays a body",
    "  /fall                the clock to a second before the next",
    "                       meteorite that falls by itself",
    "  /meteor [ahead] [size a meteorite (ADR 0226) at the",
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
    "  /ignite [r]          sets alight what burns within r m",
    "                       of you (1 to 16; 3 if left out)",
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

/// The first place written `x,y,z` in a chat line (three numbers with commas and no spaces, as the volcanoes'
/// lines and run=stand's `at=` write them): a direction from a body's centre, made a unit long; none for a
/// zero or not finite one.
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

/// The command line's completions (ADR 0023): where the word being typed starts in `line`, and what could
/// stand there. The server's `command` runs the commands; `commands_complete_to_known_words` there checks
/// that this list names only what it knows.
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
            let words: &[&str] = match (first, before.get(1).map(String::as_str), before.len()) {
                (None, _, _) => &cmds,
                (Some("timewarp" | "warp"), None, 1) => &["1", "10", "100", "1000", "10000", "up", "down"],
                (Some("time"), None, 1) => &["set", "add"],
                (Some("sleep"), None, 1) => &["yes", "8"],
                (Some("time"), Some("set"), 2) => &["sunrise", "day", "noon", "sunset", "night", "midnight", "spring", "summer", "autumn", "winter"],
                (Some("playmode" | "gamemode"), None, 1) => &["creative", "survival", "spectator"],
                (Some("weather"), None, 1) => &["clear", "cloudy", "rain", "storm", "snow", "auto"],
                (Some("fluid"), None, 1) => &fluids,
                (Some("meteor"), None, 1) => &["ahead", "destroyer"],
                (Some("meteor"), Some("ahead"), 2) => &["destroyer"],
                (Some("goto"), None, 1) => &places,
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

    /// Every command the server runs is in /help and completes, and so do the words its commands take
    /// (the developer, 2026-12-03: the list was behind the commands).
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

    /// The wire's version (ADR [number at merge, 2026-12-03]): a peer of another build whose first message does not
    /// decode past its version is still heard naming it, with the reason both sides show; a recording's Hello from
    /// before the version reads as 0.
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
            Ok(ToClient::Welcome { version, .. }) => assert_eq!(other_version(version, PROTOCOL).as_deref(), Some(format!("server is version 9, client {PROTOCOL}: update").as_str())),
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

    /// A peer that never reads: the bytes waiting to go out pass `out_max` and the link closes, the sender's
    /// memory bounded.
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

    /// A server message naming a body, face or cell the world lacks, or a block id the registry lacks, fails
    /// `fits`; one whose cells all exist passes.
    #[test]
    fn a_message_of_cells_the_world_lacks_does_not_fit() {
        let w = crate::world::World::new(1536, 64, 1337);
        let good = Block { body: 0, face: 3, pos: IVec3::new(5, 7, 9) };
        let bad = [Block { body: 9, ..good }, Block { face: 7, ..good }, Block { pos: IVec3::new(-1, 7, 9), ..good }, Block { pos: IVec3::new(5, 7, 1 << 20), ..good }];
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
            ToClient::Cable { at: Block { body: 9, ..at }, flow: 1.0, limit: 1.0, loss: 0.0, heat: 0, leak: 0.0 },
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

    /// The messages a bad peer can make big or index with (Waves sizes a GPU texture, Water's columns are
    /// dereferenced unchecked) are checked as the cell edits are: a body, face, column or sea the world lacks does
    /// not fit; a valid one does.
    #[test]
    fn sea_and_water_messages_of_cells_the_world_lacks_do_not_fit() {
        let w = crate::world::World::new(768, 256, 7);
        let (n, m) = (w.bodies[0].n, (w.bodies[0].n / crate::waves::CELL) as u16);
        let (tile, col) = (crate::liquid::Col::new(0, 2, 0, 0), crate::liquid::Col::new(0, 2, 4, 5));
        let good = ToClient::Water(vec![(tile, vec![(col, vec![(0, 2, 3)])])]);
        assert!(fits(&w, &good), "a column of the grid");
        let bad = crate::liquid::Col::new(0, 2, n, 0);
        assert!(!fits(&w, &ToClient::Water(vec![(tile, vec![(bad, Vec::new())])])), "a column past the face");
        assert!(!fits(&w, &ToClient::Water(vec![(crate::liquid::Col::new(9, 2, 0, 0), Vec::new())])), "no body 9");
        assert!(!fits(&w, &ToClient::Water(vec![(crate::liquid::Col::new(0, 7, 0, 0), Vec::new())])), "no face 7");
        assert!(!fits(&w, &ToClient::FarWater(vec![(crate::liquid::Col::new(0, 7, 0, 0), Vec::new())])), "no face 7");
        assert!(fits(&w, &ToClient::FarWater(vec![(tile, vec![(0, 1.0, 0)])])), "a far copy of a column");
        // a sea's `m` is its body's cells a face edge: anything else would size a huge texture
        assert!(fits(&w, &ToClient::Waves { body: 0, m, cells: vec![(3, [1, 2, 3])] }));
        assert!(!fits(&w, &ToClient::Waves { body: 0, m: 65535, cells: Vec::new() }), "a sea of no such size");
        assert!(!fits(&w, &ToClient::Waves { body: 0, m, cells: vec![(6 * m as u32 * m as u32, [0; 3])] }), "a cell past the sea");
        assert!(!fits(&w, &ToClient::Waves { body: 9, m, cells: Vec::new() }), "no body 9");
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
        let got = fetch_map(&mut client, -12345, 3072, hash).unwrap();
        t.join().unwrap();
        assert_eq!((got.hash, got.h[1000]), (hash, 1000.0));
        assert_eq!(client.rx.recv().unwrap(), ToClient::Chat("before".into()));
        assert_eq!(client.rx.recv().unwrap(), ToClient::Chat("after".into()));
        assert!(crate::bake::find(-12345, 3072, Some(hash)).is_some(), "kept");
    }

    /// What comes during a download is held, but no more than the link's inbound bound: past it the download
    /// fails, as the link would have closed.
    #[test]
    fn a_download_holds_no_more_than_the_inbound_bound() {
        let cells = 6 * 384 * 384;
        let bytes = crate::bake::Map { version: crate::bake::VERSION, seed: -12347, n: 3072, m: 384, h: vec![2.0; cells], biome: vec![4; cells], rock: vec![0; cells], table: vec![0.0; cells], ..crate::bake::Map::empty() }.to_bytes();
        let map = crate::bake::Map::from_bytes(&bytes).unwrap();
        let _ = std::fs::remove_file(crate::bake::file(-12347, 3072));
        let (mut client, server) = local::<ToServer, ToClient>();
        let hash = map.hash;
        for _ in 0..Limits::TCP.in_max + 1 {
            server.send(ToClient::Chat("meanwhile".into()));
        }
        for p in map_pieces(&map) {
            server.send(p);
        }
        assert!(fetch_map(&mut client, -12347, 3072, hash).is_err());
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
        assert!(e(fetch_map(&mut client, 1, 64, hash)).contains("piece"));
        // a count that changes between pieces
        let (mut client, server) = local::<ToServer, ToClient>();
        server.send(ToClient::Map { piece: 0, pieces: 2, bytes: vec![0; 8] });
        server.send(ToClient::Map { piece: 1, pieces: 3, bytes: vec![0; 8] });
        server.send(ToClient::Map { piece: 2, pieces: 3, bytes: vec![0; 8] });
        assert!(e(fetch_map(&mut client, 1, 64, hash)).contains("pieces"));
        // more bytes than the count allows
        let (mut client, server) = local::<ToServer, ToClient>();
        server.send(ToClient::Map { piece: 0, pieces: 1, bytes: vec![0; (1 << 20) + 1] });
        assert!(e(fetch_map(&mut client, 1, 64, hash)).contains("longer"));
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
        let fetched = crate::bake::reporting(p.clone(), || fetch_map(&mut client, -12346, 3072, hash));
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
        let all = ["time", "sleep", "sign", "playmode", "give", "place", "grow", "structure", "spawn", "goto", "timewarp", "weather", "heat", "fluid", "body", "fall", "meteor", "dust", "erupt", "ignite", "heal", "feed", "hurt", "journal", "look", "players", "help"];
        assert_eq!(c("/"), (1, all.map(String::from).to_vec()));
        assert_eq!(c("/e"), (1, vec!["erupt".to_string()]));
        assert_eq!(c("/h"), (1, ["heat", "heal", "hurt", "help"].map(String::from).to_vec()));
        assert_eq!(c("/g"), (1, vec!["give".to_string(), "grow".to_string(), "goto".to_string()]));
        assert_eq!(c("/time "), (6, vec!["set".to_string(), "add".to_string()]));
        assert_eq!(c("/sleep "), (7, vec!["yes".to_string(), "8".to_string()]));
        assert_eq!(c("/time set N"), (10, vec!["noon".to_string(), "night".to_string()]));
        assert_eq!(c("/PlayMode c"), (10, vec!["creative".to_string()]));
        assert_eq!(c("/goto luna "), (11, vec![]));
        let s = |v: &[&str]| v.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(c("/goto "), (6, s(&["terra", "home", "spawn", "luna", "mars", "jupiter", "callisto", "sun"])));
        assert_eq!(c("/goto j"), (6, s(&["jupiter"])));
        assert_eq!(c("/goto c"), (6, s(&["callisto"])));
        assert_eq!(c("/goto m"), (6, s(&["mars"])));
        assert_eq!(c("/goto L"), (6, s(&["luna"])));
        assert_eq!(c("/goto t"), (6, s(&["terra"])));
        assert_eq!(c("hello"), (5, vec![]));
        // a block's name is one word for this, spaces and all
        let (at, v) = c("/give blue l");
        assert_eq!((at, v), (6, vec!["blue lamp".to_string()]));
        assert_eq!(c("/give stone 5").1, Vec::<String>::new());
        assert_eq!(c("/place blue l"), (7, vec!["blue lamp".to_string()]));
        assert_eq!(c("/p"), (1, vec!["playmode".to_string(), "place".to_string(), "players".to_string()]));
        // the completion put in place completes nothing more
        let (at, v) = c("/time set no");
        assert_eq!(format!("{}{}", &"/time set no"[..at], v[0]), "/time set noon");
    }
}
