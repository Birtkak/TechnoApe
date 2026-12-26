# Multiplayer, saves and live data

What holds today for the client and server split, the protocol, input steps and edit prediction, the block
registry and its ids, saves, recordings, live reload of definitions, the game reading Studio maps, platforms,
hosting and the home server. Numbers in brackets are the ADRs (`archive/NNNN-*.md`) a decision came from;
INDEX.md lists every number.

## The developer's calls

- Targets are a Windows x86_64 client and a Linux x86_64 dedicated server, hosted in a container on the household
  Unraid box and reached over Tailscale. No mobile or console targets (Android was dropped) [0005].
- Players always run the version the server runs, without installing anything by hand; the friends' client
  updates itself [0005, 0130].
- Multiplayer from day one: singleplayer is a local server, bots are ordinary clients, only changes cross the wire
  [0005, 0006].
- A running game should reload what a block, an item or a creature is within a second of a save, the way
  textures, models, sounds and effects do. Asked for as "something like NBT data ... reload all the properties
  everywhere instantly"; the developer said "Do the first 2" of four classes of property [0134].
- The Studio's maps drive the game's plant wind and particle turbulence, and the developer wants both drawn in the
  Studio; a row's `[sway]` is the developer's switch between map and the old sines [0157].
- A higher `rise` on the smoke row (the map smoke stays lower than the old value noise) is left to the developer
  [0157].
- Disk and wire size matter little; time and CPU are the limits (so saves are written whole, simple formats)
  [0016, 0062].

## Client and server split

- One process, the server on its own thread, connections as channel pairs; TCP for remote players. The same
  `Server` code runs inside the singleplayer client and as the dedicated binary `technoape-server`; the client does
  not know which [0006].
- `crates/server` holds `Server`: it owns the `World`, ticks at 20 Hz (`net::TICK_HZ`), applies the edits players
  send, and each tick broadcasts the changed blocks and the player list [0006].
- A connection is a `Link` (a sender and receiver pair, `engine::net`): in memory for the local server, from a TCP
  stream for `connect=host[:port]` (default port 7777, `net::DEFAULT_PORT`). The dedicated binary accepts TCP and
  hands each stream to the same channel [0006].
- Messages are `serde` enums in `postcard` frames with a u32 length (`ToServer`, `ToClient` in
  `crates/engine/src/net.rs`) [0006].
- Singleplayer and multiplayer share one code path; the dedicated server is a build flag, not another program
  [0005].
- The client's `World` is a cache of the server's and may diverge only until the next delta [0006].
- Two windowed clients on one PC throttle each other through the Windows compositor; load tests use windowless bots
  [0006].
- Identity is a name; nothing else (the server sits on a private Tailscale network) [0006, 0005].
- Trust boundary: the server drops an edit unless the block exists, the material is known, and it is within
  `REACH` of the player's reported position (`net::REACH` = 16.0 m) [0006]. The server trusts input values (any
  look, any move in -1..1), not positions, so a modified client can only walk as a player could [0019].
- Positions of `Move` (fly, teleport) are taken as sent in creative; anyone may switch mode (`shortcut:` an
  operator role when servers go public) [0006, checked in code: `ToServer::Move`, `Creative`].
- TCP carries everything; a lost packet delays the stream. Switch to QUIC when playtests show it [0006].
- Wire version: `net::PROTOCOL` in `Hello` and `Welcome` (below); beside it a client and server agree through
  `Welcome`'s hashes and generation; the client refuses a server whose block or item registry hash differs [0013,
  0134, number at merge].
- `Welcome { id, seed, bodies, blocks, items, gen }` is the first message: `bodies` is every body of
  `data/bodies.toml` in row order as (columns per face edge, hash of the baked map or None); `blocks` is
  `BLOCKS.hash`, `items` `ITEMS.hash` (FNV of the file text); `gen` the world's generation. The client rebuilds the
  terrain from them, asks for a baked map it lacks with `Map(hash)`, and then `Edits` brings what changed [0006,
  0013; fields as in `net.rs`].
- A joining player receives every edit in one message (`shortcut:` chunked sync when worlds grow) [0006].

### The wire's version [0367, 2026-12-03]
- `net::PROTOCOL` (a u32, 0x7A_0001 now: past any player id, which an older server's Welcome put first) is raised with every change to a message's layout. `ToServer::Hello { name,
  version }` carries the client's, `ToClient::Welcome { version, id, .. }` the server's. Hello and Welcome stay the
  first variant of their enum, Welcome's version its first field and Hello's after its name, and anything new goes
  after them, so another build's first message is read that far: a Hello ends at its version and decodes whole; a
  Welcome that does not decode past its version is handed on as one naming it (`net::Wire::other_version`).
- A mismatch parts them with one reason both sides word alike, `server is version X, client Y: update`
  (`net::other_version`): the client returns to the title with it (a scripted run and a bot panic with it); the
  server answers a Hello of another version with it as a chat line and lets the client go.
- Hello's version is last so a recording from before it reads: a frame that ends at the name is this build's client
  (`replay::read_recording`); one recorded since replays with the version it came with.
- Builds from before this cannot read either first message of a new one: they fail at decode as before, with no
  reason shown; from this version on, a mismatch says why.
- Alternatives rejected: a version frame under the messages in `net::tcp` (the local links need none, but the
  reason would not reach the client's title through the same `Welcome` path).

### The players' looks kept by the server, and their figures ten times a second [0212, 2026-11-25]
The server lists the looks at its start: the file stems of `data/models/ape *.toml`, sorted; with no folder beside it, as in the home
server's image, the list its build was made with (`build.rs`: the same stems, compiled in). A name joining a universe with no look, or one no longer listed, is
given `list[net::look_of(seed, name, len)]`; the look is kept by name, connected or absent, and saved as the save's
ninth tail (`Save::looks`, (name, look) sorted by name, written only when there is any; save version stays 22, a
save without it loads with none). `ToClient::Looks` (every connected player's look by id, a spectator's to itself
only) goes to everyone on the tick a name joins, a look changes or a player enters or leaves spectator mode; a
client finds its own id in it. `/look` answers the look and the list; `/look <species> <colour>` (with or without
`ape `) sets one listed; `/look random` another listed, chosen from the seed, the tick and the name (the replay
chooses the same), alive or dead, any mode. Looks are not in the state hash. Every `NEAR_EVERY` ticks each client
is sent `ToClient::Near`: the other players (never a spectator) within `SEE` of its feet, none if nobody: the
feet (`phys.pos`), `fwd` (the body's look, level with the ground), `pitch` (radians over the ground, up positive,
as `Input::pitch`), `state` (`GROUND` on_ground; `FLYING` creative with the last step's `fly` over 0; `SWIMMING`
a fluid at half the player's height, `World::fluid_surface`: waist deep, as the client judges its own; `SPRINT` the last step's gated sprint; `DIGGING` a dig held),
`swing` (bumped on an applied `Edit`, a counted knapping or prospecting `Strike`, a `Take` and a `Bucket` that
succeed).
A client of a build before this entry is cut off by a server of this one (it cannot read `Looks` or `Near`, and
the wire carries no version): the friends' client updates itself (ADR 0130).
Replaces: 0209's look worked out on each client from the seed and the name (the client keeps the hash only
for a server that sends no `Looks`).

### A second centre for what a client is sent: the dev telescope's watch point [0306, 2026-11-30]
- `ToServer::Watch(Option<[f64; 3]>)` (the last variant): the dev telescope's point (bugs/2026-11-29_15-30-09,
  docs/design/telescope.md), sent on a change once its drawing eye is within 150 m of it, none when put down. The
  server keeps it per client, unsaved and unrecorded apart from the message itself, and counts it only in creative
  or spectator (`Client::near`): the players and animals within `SEE`, the events within `PERCEIVE` (and the far
  kinds within `ERUPT_SEEN`) near it are sent as if near the player, and Terra's herds there are kept awake.
- The developer's calls (2026-11-30): the zoom moves the drawing eye along the line of sight; a dev key now (Z), a
  survival telescope later; live things come by themselves.
- Not near it: water tiles (`WATER_RANGE` stays the player's; the far coarse copy covers the look) and rigid
  bodies (sent to all).

### A camera drone on another planet is flown as the one view [0566, 2026-12-22]
- The developer asked for a way to see what goes on on another planet, as a camera drone the player can move about. A drone
  dock keeps one drone on its body; a drone console with power gives its user a free one (`server::drones`, `engine::drone`).
- **The whole view is the drone's**, not a picture on a screen in the room: a second view would cost a second frame. The land round the
  drone streams in as after a `/goto`, and the console's again on leaving.
- The pilot's client flies it with `engine::drone::step` and tells its place 20 times a second (`ToServer::Drone`); the
  server holds it to its speed, 400 m of its dock and the blocks in its way, and puts it back otherwise. It is the pilot's second
  centre (`Client::near`, as the dev telescope's), in survival too, and counts as a player for the water, gas, snow and fire
  round it (`Client::stands`). The pilot's body stays at the console and can be hurt there, which ends the flight.
- Not saved: where a drone hangs and its battery (after a load each waits full over its dock). No save, map or generation
  version changed; new wire messages at the ends of their lists.
- **A relay satellite** over the drone's body ([0579, 2026-12-22]; `Server::relayed`) takes the 400 m to 1200. When it comes down a drone
  farther out flies on but only nearer (`drones::a_relay_satellite_lets_a_drone_fly_farther`).
- Taste defaults, the developer's to change: 400 m, 1200 m by relay, 9 and 26 m/s, 15 minutes, 150 and 200 W, look only (no digging, no carrying),
  no delay in the signal over planets, one pilot a drone.
- **Tests that hold it:** `drones::a_drone_on_luna_is_flown_from_terra`, `drones::the_picture_ends_when_it_must`,
  `drones::a_console_says_why_it_shows_nothing`, `drone::tests`.

### A player drone is worked through as if its pilot stood there (ADR 0668, 2026-12-24)
- The developer asked: going to Venus lets you build the "Player Drone", an item put on each planet you conquered and controlled "like a normal
  player with limited flight and tools", to fix and expand factories from a distance, "limited to robot coverage". Its pad is one block
  (`player drone`); four bismuth ingots, which only Venus gives, are in its recipe, and nothing else needs one, so she stays optional.
- **The pilot's own `Client` becomes the drone** (`server::avatars`): its place, its slots and its look change, so every rule of digging,
  building, crafting, chests and machines holds for it with no second set of rules, and no new way in for a cheat. The body is kept in
  `Server::absent` as one who left the server is, seen where it stands, unharmed, and carried on by a ship or station it stands in. The
  drone nobody flies lies there too, under a name with a control character that no player can have: no save, map or generation version
  changed. A save made meanwhile holds both.
- **It flies where robots do:** within `robots::REACH_M` (32 m) of any station of the network that reaches its pad. Stations need no
  power for that, or a base whose power failed could not be mended from afar. Client and server hold it with the same
  `avatar::hold`, and what it digs, builds, pours or opens is held to the same reach (`Server::avatar_reaches`). Moved out of it by anything
  else, it is back over its pad.
- **Taken over** on the map (the Land view, "Take control") at a drone console with power, or from anywhere with a relay satellite over
  its world; by a console when there is no free camera drone; by right click on its pad beside it. X leaves it, and it hangs there with its things.
- **Limited:** it always hovers, 6 m/s or 12 with sprint; its own tool in slot 0 digs rock, wood and earth as steel does, never wears
  and cannot be taken out (`items::fixed`); other tools can be carried to it. It needs no air, food or warmth and is not hurt. It takes no
  helm, seat, lift, cart, rover or console, and leaves no journal page of a place. The pad dug up drops what it held, without the tool.
- Taste defaults, the developer's to change: all of the above numbers, no battery, no harm, one pilot a drone, no delay in the signal.
- **Tests that hold it:** `server` `tests::avatars` (all), `avatar::tests::it_stays_where_the_robots_reach`.

### Factories are run from the helm of a ship on its way (ADR 0737, 2026-12-26)
- The developer: "we still don't really have anything to do during spaceflights until you've got a whole arkship"; of six ideas they chose
  three, this one with preparing the landing and boosting the engines. For every ship, the smallest too.
- **Between two worlds a ship's own radio reaches every base** (`server::remote`): anybody aboard (at the helm, or out of their chair) takes a player drone or a camera drone
  with no console and no relay satellite. On the ground, in an orbit and up to a station the old rules hold, so the satellite keeps its use.
- **The place button at the helm** asks the server for a drone (`drone::Order::Call`): the last one used, else a player drone before a
  camera drone, of the world left before others. The flight panel names it only when a drone waits; the map's Land view picks any other.
- **The pilot is brought back in time**: a card 60 s before the end of the crossing, back in the seat at 20 s, and nobody goes with 40 s or less
  left; at once when a new hole or fault comes that no robot aboard mends (what was broken as they left does not call). The ship flies itself
  meanwhile. Player drone: the seat is empty, and taken again on return. Camera drone: the pilot stays in it.
- **Blueprints are laid out through a camera drone** (`blueprint.rs`, `works_at`): copy, cut, ghosts, upgrades, for the robots at the base to
  build. It has no hands: no ghost is filled from the pilot's pack and no settings are copied. So the trip is building time from the
  Electric Age's dock on, before Venus gives the bismuth for a player drone.
- Taste defaults, the developer's to change: the times above, the order of the drones, every world in reach. Nothing in the save, no change to the ground; the wire has one more `Order`.
- **Tests that hold it:** `server` `tests::remote` (all), `ways::tests::the_strip_warns_only_when_it_matters`.

### A body with something running on it is loaded from the server's start [0571, 2026-12-22]
- Machines run on every loaded body, near a player or not, but a body past Luna was a stub after a start until somebody went there: a
  factory on Mars stood still from each restart to the next visit. Now a save's edits are read once at the load
  (`Server::note_bases`, `lazy.rs` `runs`), and a body with a machine of the wires or shafts, a furnace, a crop, a sapling, a launch
  gantry or a landing pad on it comes in at once, on its own thread as before. Wires, chests and walls alone do not bring it in. This is the one
  rule: a drone dock (0566) falls under it as a machine of the wires.
- The whole body, not the ground round the machines: Mars at her own size (3328 columns) took 100 MB, 0.7 s on a thread, and no
  tick time to speak of (`travel::what_mars_costs_loaded`; docs/perf-debt.md).
- Water, gas, snow and herds far from every player still wait, as on Terra. While the server is down nothing runs.
- **Test that holds it:** `travel::a_factory_on_mars_runs_from_the_servers_start`.

## Input steps and reconciliation

- Numbered steps, each taken once, in order (the Quake/Overwatch model) [0019].
- Wire: `ToServer::Steps { first, inputs }` carries the inputs not sent yet, one per 1/60 s physics step, about
  three per 20 Hz message. Each tick every client gets `ToClient::You { step, me }`: the number of the last step
  taken (0 for none) and the whole `phys::Player` (position, velocity, look, ground contact) [0019].
- `Input` (one input held every tick) stays for bots and the soak, which do not predict [0019]. Sprint rides as
  `Sprints` and `Sprint`, which add each input's sprint bit so recordings from before still read; `ToServer::steps`
  and `ToServer::input` pick the form and `unpacked` returns the old one (ADR 0118, in `net.rs`).
- The server queues new steps in order and drops repeats and old ones. It takes at most as fast as real time: three
  a tick, plus up to 12 saved up when a batch comes late. The queue is `QUEUE_MAX` = 60 steps (1 s); a client
  further ahead loses the rest, so speeding is impossible. A `Move` clears the queue [0019; checked in code:
  `QUEUE_MAX` 60 in `crates/server/src/lib.rs`, credit in `tick.rs`].
- The client does not move before the first `You`, which places it (a saved player starts where it left). On each
  `You` it drops the steps the server has taken and replays the rest from the server's state. A result over 1 mm
  from the prediction counts a correction (`feel.corrections`). The drawn position keeps the old place as an offset
  that eases out with a 100 ms time constant. A jump of 2 m or more (a teleport) is not eased [0019].
- Step sending runs by the wall clock, not by when the world loaded [0019].
- The look is the player's own: a step's input carries `turn` (the mouse's turn about the player's up since the
  last step) and the pitch, no direction. `phys::step` carries `Player::fwd` to the step's up, turns it, and
  `reframe` rotates it with a frame change. A non-zero `fwd` still sets the look outright, for bots and the soak
  [0019].
- A clean local run has 0 corrections and `drift_max_m` exactly 0.0; the gate asks for 0 [0019]. Anything that
  changes the walk must be a bit of the numbered input (ADR 0118's rule).
- Other players are drawn at their last received position; interpolating them comes with the dedicated server
  [0019].

## Edit prediction

- A dig or a place shows in the frame of the click; the server confirms or reverts it [0015, from ADR 0008].
- `engine::edit::Predictor` keeps the server's latest word on every cell a pending edit covers. A cell shows the
  newest pending edit's block; when its last pending edit is answered, refused or not, the cell takes the server's
  word. Exact because the server's `Edits` for a tick arrive before its `Done` [0015].
- Three calls: `edit` applies the shape at once and returns the `seq` to send; `server` takes a cell from `Edits`;
  `done` puts back every cell the server did not confirm and returns them for remeshing. A cell already showing
  the server's block is left alone [0015].
- A shape that does not fit the world is sent but not predicted. A put-back cell with no server edit goes back to
  "generated" (`World::put_edit(b, None)`), so a predicting client's world hashes as the server's [0015].
- Rejected: an undo log per edit (it goes wrong when another player's edit lands on the cell in between, or an
  accepted edit differs on the server). The `edit` benchmark run remeshes in the frame of each edit: 2670 -> 2480 fps
  [0015].
- The soak's bots predict like clients; its check every 100 ticks (each bot's world equals the server's) covers the
  predictor. A predictor that never puts back fails it at tick 100 [0015].
- Movement prediction: snap over 1 m is replaced by reconciliation above (ADR 0007, 0019).

## Block registry and ids

- `data/blocks.toml` lists `[[block]]` entries; `engine::blocks::BLOCKS` parses the file once, built into the
  binary with `include_str!` and now a `Live` table (see Live definitions) [0013, 0134].
- Core fields from the first version: `id`, `name`, `solid` (default true), `colour`, `pattern`, `side`. The
  registry has since grown many more fields in `crates/engine/src/blocks.rs` (the file's schema and its tests are
  the reference, ADR 0039 and later). A new block is one TOML entry using an existing pattern; a new pattern is
  shader code [0013].
- A broken file panics at start-up. Unknown fields, duplicate ids or names, a missing `side`, colours outside 0..1,
  and an id 0 that is not a non-solid `air` are refused, each with a test [0013].
- Ids are stable numbers in saves and recordings; an id is never reused for another block [0013].
- The registry feeds generation (by name), `phys::blocked` (`solid`), the server (accepts any registered id), the
  soak (`placeable()`), and the client's block-looks storage buffer (binding 3), which the shader reads [0013].
- `Welcome` carries the block file's FNV hash (`BLOCKS.hash`); the client and bot refuse a server whose blocks
  differ [0013].
- Ids are `u16` everywhere a block id is held (registry, edits, mesher cells, protocol, saves, inventory,
  structures, effects) [0062]. The 12 kind / 4 state split of `world-data.md` stays the plan; nothing reads state
  yet, so there is no newtype or mask [0062].
- Block ids run to 4095 (see the entry below) [draft].
- Saves and the wire kept their version when ids went to u16: postcard writes a `u16` under 128 as the same single
  byte as a `u8`, so every save, recording and old peer reads the same bytes (test
  `a_save_with_8_bit_block_ids_loads`). A save holding an id of 128 or more is new data an old build could not read
  anyway. A save's edits and inventories must name known blocks (an id past 255 would index past the inventory)
  [0062].
- The edits' chunk hash (part of the server's hash in recordings) hashes an id under 256 as its one byte, so
  recordings made with 8-bit ids still replay; a larger id hashes both bytes [0062].
- One generated block for every reader: the mesher, `phys::blocked` (through `World::generated_under`) and the
  water (`Solid::gaps`) ask `Body::caves` / `Body::col_caves(face, i, j)`: the layers a cave hollows in one column,
  at layer 0 and up. Under the ground those layers are air for `generated_under`, for `generate` at level 0 (a
  chunk a cave touches is never shortcut to `Solid` or `Empty`) and for `Solid::gaps`; over the ground a cave
  changes nothing. Caves are carved at level 0 only; a cave across a face seam is cut at the seam. The check is
  `the_mesher_physics_and_water_see_the_same_cave` [0062] (also caves.md).
- `Body::col_caves` allocates and scans every cave per call; with real cave counts it needs bucketing by face and
  tile and cached spans per column [0062; open, see below].

### Block ids past 255 [0170, 2026-11-19]
Block ids run 0..4095, 12 bits (`blocks::IDS`); the registry refuses a row's or a rubble's id over 4095 by name.
The quad stays 8 bytes: its second word carries the id's low 8 bits at 0-7 (where the material was) and its high 4
at 16-19 (`mesh::id_bits`, `mesh::quad_id`; WGSL `id_bits`, `quad_id`), the occlusion stays at 8-15 and bits 20-31
keep their meanings (crack or slope, twigs and bit 25 on a cutout, bedding). A joining block's four sides moved
from 16-19 to 24-27, a bedding line's place, so the registry refuses `joins` on a cutout block or on rock with
bedding or joints, and the look row flags a joining block (`info` bit 27) for the shader to tell the two apart.
The look table is 4 x 4096 rows of 80 bytes (1.3 MB, was 80 KB), a season IDS rows on (`WINTER_ROW`); a look's
side block is its own word (`Look::side`, was `info` bits 8-15). A particle's block rides at bits 0-7 and 20-23 of
its `info` (`fx::block_bits`, WGSL `fx_id`); its "offset in cells" flag moved from bit 20 to 19. A client test
holds the WGSL helpers and `IDS` to the engine's letter for letter. Nothing on disk or the wire changed: ids were
`u16` there already (postcard writes 128..16383 in two bytes either way), the edits' chunk hash already hashes an id
over 255 in two bytes, and every existing id keeps its number; saves, recordings and fixtures load and replay as
before. An old build given data with an id over 255 refuses the file by name (its registry's 255 check), so a newer
server's rows are refused by its client and the blocks' hash in `Welcome` stops the join.
Measured (play build, `run=stand` and `run=fly quick=1`, two each, interleaved with main, `slot.sh measure`): no cost
past the noise, so no `perf-debt.md` row: stand frame p50 3.47/3.99 ms main against 3.51/4.00, GPU p50 3.34/3.61 against
3.37/3.59, mesh jobs 910/890 us against 923/906; fly frame p50 4.21/4.19 against 4.13/4.22, GPU 4.03/4.00 against 3.91/4.02,
jobs 598/563 against 574/611; VRAM 821 and 1079 MB both; the same quad counts. The look table's 1.2 MB is under the VRAM
reading's step.
Alternatives rejected: one more word per quad (12 bytes; the load's 11.5 M quads take 46 MB more VRAM and every
upload 50 % more bytes, for bits a repack gives free); a per-chunk palette (a lookup per fragment and per ray hit,
and a chunk could hold more than 256 kinds); repacking the first word (a cell's 5-bit place and the face's far
side would free 3 bits, but every reader of the place changes).
Replaces: 0062's 255-id limit and its `shortcut:` in `blocks.rs`.

## Saves

- A save holds only what differs from the seed: postcard, a header and region files of edits [0016, 0466].
- Version: `server::save::VERSION` = 22 (`crates/server/src/save.rs`). Version 22 keeps every body's columns and map
  as a list in `data/bodies.toml`'s row order (`bodies: Vec<(i32, Option<u64>)>`) in place of the planet's and the
  moon's (0163-n-bodies); a 21 or older is refused (0535) [0016; checked in code].
- Version 27 (2026-12-08, the developer's call) lies on disk as a 26 does. A 26 or older has the water lying on its
  generated sea ice taken back once, as it loads (`Liquids::clear_sheets`): a bug had spilt the sea there. Water a player
  poured straight onto the ice goes with it. A build from before 27 refuses a 27.
- Water stored over ground a strike has changed since loads at generation's level where it is the sea, a lake or a river
  (`Liquids::level_reshaped`, 2026-12-08, every version); elsewhere it loads awake and runs to its new place.
- What each version added (from the comment on `VERSION`; versions are by those ADRs, not 0016): 2 water (ADR
  0020); 3 the world's time (0022); 4 the world of 1 m blocks (0033); 5 every player's health and hunger (0040);
  6 and 7 the shared coordinates (0041) and the name of the baked map (0043); 8 the live air grid; 9 the river
  reaches' open water (0059); 10 the 192 m crust (0063), a 9 or older moves its cells and water up by the bodies'
  `deep_layers` on reading; 11 Luna's baked map (0070); 12 the rain each reach holds and a pending air job; 13
  slots in place of counts, the items' names and the piles on the ground (0074); 14 the pick-ups taken (0082); 15
  the furnaces (0141); 16 the furnace's second input, five slots (0142); 17 each player's thirst (0145); 18 each
  player's death mark and sleeping place; 19 each player's journal; 20 whether the planet's grid goes down through
  the mantle (0154, 0152); 21 the world's generation (`Body::gen`, 0160); 22 the bodies list (above).
- Reading: a save of versions 1 to 21 is refused (0535): its world is of a generation no longer played. A save keeps the version it was read as until it is written again. A save on a map of version 1 or 2
  needs that map's file in `saves/bakes/` (since map version 3 a bake makes another climate) [0016; checked in
  code].
- A save holds, at version 22: version, seed, bodies, every registered block as (id, name), every edited cell
  sorted, every named player (position, look, mode, inventory, vitals and the later fields) sorted by name, the
  water, `made`/`removed`/`sea_extra`, the tick, the air state, reaches, rain, the items' names and piles, and
  `gen` [0016; fields as in `save.rs`]. Edits sorted, so one state always gives the same file.
- Loading checks the version and that every saved id still has its name in `data/blocks.toml`. New blocks leave
  old saves readable; a renamed or removed block refuses them. A save that does not load stops the start, so it is
  never overwritten [0016]. The generation must be known (`engine::world::known_generation`) [0160].
- Players are saved by name, as `Hello` gives it; accounts come with public servers. Players who leave stay in the
  server by name, and a `Hello` with that name brings them back with what they held [0016].
- How saving runs: the tick thread takes a snapshot every 30 s; a thread serialises and writes it, so a crash keeps the
  last good save [0016]; the edits go into region files, only changed regions written again (below) [0466].
- Files: singleplayer for `run=play` saves to `saves/seed-<seed>-planet-<n>.sav` (`save=file` names another,
  `save=0` none) and saves again on quit; the dedicated server saves to `saves/server.sav`. Benchmark runs keep no
  saves [0016].
- A server that began from a save records the save after `Start`, so replays begin from it too [0016].
- The soak ends with a save and a load that must give back the same world hash and the same save; it runs in the
  gate [0016].
- A clean stop: a line `stop` on the server's stdin saves and ends it (end of stdin does not) [0130].

### Incremental saves: a header and one file per region of edits [0466, 2026-12-15]
A save is a header `<save>.sav` and a folder `<save stem>.regions/` of region files, as Minecraft's region files: the
header is `TApeRgn1` (8 bytes), the region index (postcard `Vec<(Region, u64)>`: each region with edits and the number
of the save that wrote its file), then the save of this version with no edits, as before. A region (`save::Region`) is
a body's face's cube of 4 x 4 x 4 level 0 chunks (128 m); its file `<body>_<face>_<x>_<y>_<z>_<n as 16 hex>.r` holds
its edits, postcard `Vec<(Block, u16)>`, sorted. The world marks the chunks whose edits change (`World::touched`); an
autosave takes only those regions' edits on the tick thread and its thread writes only their files, each under a new
name (`n`, the run's first from the clock, then one up a save), then the header through `.tmp` and a rename, then
sweeps the files no header names: a crash at any point leaves the last whole save. The first save of a run, and the
one after a failed write, writes every region. Block ids are raw: a save's ids keep their names in every build (0016).
A single-file save (every version before) loads as it did and is written again as regions on its next save; a
removed world's folder moves with it. Why: a save rewrote every edit ever made each 30 s, slower as a world grew (ADR
0463). The water, players and the rest stay in the header, written whole.
Alternatives rejected: one database file (a library, and its own crash rules); regions by column only (a deep dig
rewrites a whole column's edits).
An F9 report keeps its world as one single-file save (read and written whole), playable away from the folder. An
older build cannot read a region save (it calls it an older world): no going back a build on a world. `World::touched`
also fills where nothing saves (a client, `save=0`, a soak), bounded by the chunks ever edited.
Open: the water by region, when a world's water makes the header slow.

### Rockets, satellites and drill finds are in the save itself (ADR 0689, 2026-12-25)
The save has a part by name, `out` (`Save::out`): the bytes of `<save>.space` and of `<save>.survey`, written with
the rest in one go. Those two files were written a moment after the save, so a server killed in between lost or
doubled a rocket's cargo. A save with the part goes by it; one without (before 2026-12-25) goes by the files, which
are still written, so an older build reads them as before. The version stays. The other files beside the save
(`.herds`, `.charts`, `.atmos`, `.cuts`) hold no items on the way and stay as they are.

### A player's breath, warmth and radiation dose are saved (ADR 0690, 2026-12-25)
Leaving and joining again gave everybody a fresh breath, 37 C and no dose: a free cure. The server keeps them for who
is away (`Server::taken_in`) and the save has them by name, the part `taken` (`Save::taken`): a player at the usual
values is not in it, a save without the part starts everybody fresh, and what no body can be is left out. The clocks
of the air's harms (`AirClock`) still start anew.
Replaces: "not saved" of the breath, `vitals::Core` and `radiation::Dose`.

### Casing heat and vacuum are saved [0522, 2026-12-18]
The developer's call (2026-12-18): a save keeps each machine's casing heat (C, a parted multiblock heart's kept heat too) and each
vacuum pump's pressure (Pa) by cell, as `Save::cooling` (postcard `(Vec<(Block, f64)>, Vec<(Block, f64)>)`), a tail after the pole
lines flagged by `COOLING_BIT` (bit 19 of the version 28 flags word), written only when there is any. A load puts them back after the
edits; a cell that is no machine or pump now is dropped by the next second of cooling. The state hash takes both maps when either
holds anything, so a world without keeps its hashes. A save without the tail loads as before (casings at the air's heat, pumps at its
pressure); no new version, as no older build reads a 28 with an unknown flag. The pipes' water's heat and the cables' were saved
already (`PIPE_HEAT_BIT`, `CABLE_HEAT_BIT`). Why: a hot arc furnace or a pumped-down chamber that reset on every load was free cooling.
Not saved: the parts of a unit the towers and pipes carry, what each machine drew, the fabs' air (looked at again within 5 s).

## Recordings

- A dedicated server records to `out/rec/` with `record=1` (or `record=file`), else not; `technoape-server
  replay=file until=tick` replays one headless [CLAUDE.md; 0016, 0062].
- A recording keeps no live reload: a session that reloaded replays with the build's rows [0134].
- The edits' chunk hash keeps old recordings replayable (see ids) [0062].

### The air's job lands when it is back, recorded [0291, 2026-11-29]
The server's running loops never wait for the air's job (`Weather::landing = Land::Ready`): it lands on the
first tick from its due tick on that it is back by, and the tick goes on with the air it has until then. A
recording made so starts with `Ev::AirReady` and keeps each landing's tick (`Ev::Air { tick }`, logged after
the tick's head); its replay lands each job on that tick, waiting for it there (`Land::Told`). A recording
without the marker replays as before (`Land::Due`: at its due tick, waited for); tests and servers built
directly keep `Due`. An autosave is put off while a job is out, so a snapshot never waits for one either.
Alternatives rejected: a longer fixed lag (a busy PC or the first job after a load still overruns it; the
first took 8-34 s against 1 s).

## Fine cells

- The vision: blocks are solid and cheap; where something happens they break into fine 12.5 cm cells (debris, sand,
  splashes) and settle back. Spike: `prototypes/fine-cells/` [0078].
- A dig's burst is presentation on each client, on the fine lattice: no server cost, nothing on the wire, the ledger
  untouched (the block goes whole to the digger or the item pile) [0078]. Material fine cells on the server for
  every burst were refused: about 400,000 awake cells with 50 bots digging is about 35 ms of a 50 ms tick [0078].
- The dig's chips: `ground = "pile"` in `data/effects.toml` (the `break` row). A chip bounces as before; once slow
  it lies in the 12.5 cm cell under it in its column's own frame (`fx::FINE` = 0.125 in `crates/client/src/fx.rs`),
  on any chip already there, and rolls to a side cell lower down when it would stand on another (the 45 degree rule
  of ADR 0079), never out of its column. A lying chip over a cell that no longer holds a chip falls again, bottom
  first. `break` lives 2.5 to 4 s [0078].
- Each client throws its own chips: two players see heaps alike, not equal [0078].
- Material fine cells: only where the world holds less than a block (chiselling, a blast, a pile that does not fit
  whole blocks): a reserved `fine` kind plus a sparse 512-byte payload per block, its own awake list capped at
  20,000 visits a tick, settling back by a rounding the ledger counts, reusing `FINE`, the 45 degree rule and the
  awake-set pattern of `engine::fall`. Designed, never built: dropped with chiselling by 0303 [0078].

## Live definitions

- `engine::live`: `Live<T>` is made on first use and replaced whole by `set`; a reader pays one atomic load. `BLOCKS`
  and `ITEMS` are `Live`. `live::apply(blocks, items)` parses both, puts them in force and counts `live::rev()`; the
  mesher's five bit tables (`SEE`, `GLASS`, `JOINS`, `WOOD`, `FALLS`) are made again there [0134].
- Four classes of property: read when used and baked into meshes or light are live; baked into the world (biomes,
  ore, where plants grow, the ground's layers) and identity (taking rows away, reordering) are not [0134].
- Refused, by name, nothing changed: a file that does not parse; a block gone or renamed (a world holds it by id and
  the code asks for some by name); an item or a creature gone, renamed or moved (their ids are their rows'
  places). Rows are changed in place and added at the end [0134].
- The game's own server (local or dedicated; never a soak, a replay or a test: `Server::live_data`) looks at
  `data/blocks.toml`, `items.toml`, `creatures.toml` and `herds.toml` once a second, on a thread of its own (`state::Watch`:
  a disk that hangs must not hold the tick). A changed file is put in force;
  `World::refresh_defs` derives the lights and models of placed blocks again; `Herds::reload` takes the speeds and
  shares and keeps the animals; `ToClient::Defs { blocks, items }` carries the two texts to every client. A client
  that joins later gets `Defs` before its `Welcome`, whose hashes then agree [0134].
- The client follows `live::rev()`: `Streamer::set_defs` gives every slot a new version (every chunk is meshed
  again, the old mesh stays drawn); its world's lights and models are derived again; its watchers (`gpu::watch`)
  count the rev, so the looks table, the models and the effects are made again [0134].
- At its start a game's server reads `data/` too; a build no longer has to be newer than its data [0134].
- Tables that name blocks (`biomes`, `clutter`, `bodies`) keep the ids they found, which holds because rows keep
  their ids and names [0134].
- Timing: server has a change in force about 0.2 s after the save; the client's looks are made again about 1.0 s
  after (`python -I tools/live-check.py`) [0134].
- Textures, models, sounds and effects reload on their own watchers (ADR 0045, 0047, 0048, 0050); a creature's look
  is live on the client, its speeds are the server's [0134].
- `shortcut:` a replaced table is never freed (about 100 kB a reload); the server parses on its tick thread (about a
  millisecond); the client walks every edit on the frame thread once a reload (about a millisecond per 50,000 edits)
  [0134].
- A file refused, or caught half-written, is looked at again only when its time or size changes again [0134].

## The game reads Studio maps

- One evaluator, `engine::map` (moved from `crates/studio/src/map.rs`): the format, nodes, graph and their tests.
  The Studio re-exports it and keeps only what it does (`check=1` over the folder, the PNG bytes, export, `map=`)
  [0157].
- `engine::map::Field`: a direction map's whole loop (side, frames, seconds, the push per pixel per frame),
  `at(u, v, t)` bilinear in space, linear between frames, wrapping in all three. A number or colour map is refused
  ("map 'x' gives a number, not a direction: wire a Slope or Curl node before its Out"). Worked out on a watcher's
  thread, never the frame thread [0157].
- Particles: `noise = { map = "smoke swirl", strength, scale, speed }` (`scale` the metres a tile covers, `speed`
  times the map's pace, left out: 1). The map lies on the plane of the particle's dominant axis (body frame), its
  part along up taken out (`shortcut:` a seam at the cube's edges; a chart when it is seen). A row without `map`
  moves bit for bit as before (a golden test). A row naming a missing, refused or number map is refused with the
  row and the map named. Maps are read from `data/maps/` of the working folder, else the two shipped ones compiled
  in [0157] (also effects-and-sound.md).
- The plants' wind: `[sway] map = "wind gusts", tile = 48.0` in `data/effects.toml`; `plant_sway` samples a 3D
  texture (frames along the third axis, `Rg8Snorm`, linear, repeating) at the plant's column / tile and the sky's
  clock, played `round(3600 / seconds)` loops an hour so the clock's wrap has no jump; the bend is `amp * (dir *
  (0.4 + 0.8 m.x) + cross * 0.8 m.y)`. Without `[sway]`, or with its map refused (said on stderr), the two sines of
  ADR 0091. A shot holds the wind at 0 [0157] (also sky-weather-and-water.md, studio-and-art.md).
- The `plant_sway` gate reads the body as `(c.info >> 8) & 255`, since `frame/lists.rs` packs log2(lattice) << 16 and the
  shell << 18 into `info` [0157].
- Live: the effects watcher watches `data/maps/`, the effects file and the palette; the sway has a watcher of its
  own (the GPU's). A field is worked out again only when its map's text changed; the new wind map is uploaded and
  the terrain's bind group made again on the frame it arrives. Both watchers' first loads are waited for at
  loading; a map saved refused in `data/maps/` is named on stderr and cannot stop the game starting [0157].
- Shipped: `[sway]` names `wind gusts`; the `smoke` row names `smoke swirl` (strength 0.8, scale 4 m) [0157].
- The sway's 3D texture is 1 MB for `wind gusts` (128 x 128 x 32, two bytes a texel); a 512 px map of 64 frames
  would be 32 MB of VRAM [0157].
- Leaves (`sway` in `shader_vertex.wgsl`) keep their own motion. No Studio UI yet for a row's `map` and `[sway]`:
  written by hand; the Effects page keeps them on Save [0157].
- Presentation only: nothing on the server, the wire or a save changes [0157].

### A link's limits and its ping [0168, 2026-11-19]
From the audit of 2026-11-19 (a sleeping laptop stayed online for ever; one client could fill the server's memory).
- **Ping:** a peer with nothing to send for 5 s sends an empty frame (length 0); the reader skips it. It lives on
  the socket only: never reaches the tick, never recorded. A link with nothing heard for 30 s is closed (std read
  and write timeouts, the same on Windows and Linux; TCP keepalive would need a new dependency and its timings
  are the OS's). Both directions, so a client notices a dead server too.
- **Take-over:** a `Hello` whose name belongs to a client the server took nothing from for 100 ticks (5 s) takes
  that player over, place and slots kept, instead of becoming `name-2`. Silence is counted in ticks, so a replay
  decides the same. Names are not checked, so a frozen client's name can be taken while its link is open.
- **Bounds** (`net::Limits`): inbound 4096 messages waiting (twice that through a map download), outbound 128 MiB
  waiting; past either the link is closed with a log line. A join's backlog is two maps (about 23 and 21 MB) plus
  12 bytes an edit. The server sends each map hash once a connection.
- **Client and bot** drop a server message naming a cell or block id the world lacks (`net::fits`).
- Wire: an old server cannot decode the empty frame and drops a new client idle 5 s or downloading a map, so
  server and client are deployed together. A recording made before this that holds a same-name `Hello` after 100
  silent ticks now replays as a take-over.
- Open: the Linux side of the timeouts and a join over Tailscale against the bounds are not run; what a survival
  player may do (move, creative, dig size, names) is the developer's call.

## Platforms, hosting and the home server

- Targets: Windows x86_64 client; Linux x86_64 dedicated server [0005].
- Server: the same Rust code built without a window, in a Docker container on the Unraid box, reached over
  Tailscale; deterministic from its seed, so only changes cross the wire [0005].
- Updates: the client updates itself before joining. Implemented as the launcher's update (below), not an updater
  inside the game [0005, amended 0130]. Nothing yet refuses a client older than the server except the registry hash
  check [0130].
- Option chosen for the page: a small wrapper as the container's command. `deploy/Dockerfile` builds
  `technoape-server` from the committed source on the box itself (release, cargo caches kept between builds) and
  runs it under `deploy/web.py` (Python standard library), host network, world and bake in the `/data` volume. The
  server's code does not change [0130].
- The page on port 7780 shows the last 5000 lines of output, the 5 s stats line apart as a status, and hands out
  `/data/client/TechnoApe.zip`: the client, `data/` and `version.txt` [0130, 0297]. The log is in memory: a restart empties the page (`docker logs` has the same lines) [0130]. The page is
  `http://100.124.84.125:7780` (CLAUDE.md).
- `bash tools/deploy.sh [all|server|client]` does it; `all` keeps client and server on one commit. `python -I
  deploy/web_test.py` checks the page [0130].
- The friends' client is its own build (`target/friends`, `play` profile): `-C target-cpu=x86-64-v3` (any CPU with
  AVX2, 2013 on) and `-C target-feature=+crt-static`, so nothing is installed first. `build/TechnoApe.exe` stays
  this PC's own [0130; checked in `tools/deploy.sh`].
- The client updates itself: see "The game is its own launcher" [0297].
- The container carries Unraid's WebUI label, so its menu opens the page [0130].
- A clean stop: the wrapper writes `stop` on the server's stdin on `docker stop` (30 s allowed); no signal crate
  [0130].
- The client needs a GPU with hardware ray queries on Vulkan (ADR 0022); no build setting widens that [0130].
- No sign-in: whoever reaches the box on the tailnet or the LAN reads the log and downloads the build [0130].
- The dedicated server prints a JSON stats line every 5 s [CLAUDE.md, 0130].
- The world is copied every hour to the box's large disks (2026-12-22, the developer's call): `deploy/backup.sh` by
  cron, the newest 24 and one a day for 30 days, about 2 MB each, in `/mnt/disk2/technoape-backups`. A copy counts
  only if the save's header did not change while it was made; a failed run sends an Unraid notification. It does not
  cover losing the whole box. `tools/deploy.sh backup` installs it.
- The backup also holds the planets' maps (2026-12-23, the developer's call): a map bakes slightly differently on
  another machine, so a world opens only with its own. Each file of `saves/bakes` is kept once, by its hash, in
  `maps/` beside the backups; a backup lists the ones it needs and `backup.sh maps` puts them back.
- The page shows performance (2026-12-22, the developer's ask): ticks a second, a tick's average time (`tick_ms` on
  the stats line, over the 5 s since the last) and CPU over the last minute, memory,
  slow ticks over the last hour. The page's wrapper works them out from the stats line, the `slow tick` lines and
  Linux's `/proc`; the wire and the client stay as they are. `tools/deploy.sh page` puts a new page live
  under the build already there.

## Roles: operators on a dedicated server [0262, 2026-11-27]
- The developer's call (2026-11-27): the server console types `op <name>` / `deop <name>`, saved with the world;
  in singleplayer the local player is always admin; everyone else plays survival.
- `Server::admin_all`: true on singleplayer's server (the client's, which takes no connection from outside) and in
  tests; `technoape-server` sets it false and reads `Server::ops` from `<save>.ops` (one name a line, beside the
  save; none with `save=0`). Its stdin's lines other than `stop` go to `Server::console`: `op`, `deop`, `ops`.
- A player who is no admin runs only the commands that change nothing but itself (`roles::anyones`: help, look,
  its journal listed, the time read); any other is refused with a line naming the console. Joining in creative or
  spectator (a save's mode), or deopped while online, it is put in survival (`/playmode survival`'s path).
- Rejected: a role list in the save itself (a tail after the last one, or a version 23): a text file beside it
  is read and edited by hand on the box, and the save's layout stays. A per-command permission table: two roles
  are all the call asked for.
- `ToServer::Creative` makes only an admin creative (the review: it went round the commands). A recording of a
  dedicated server logs the roles at its start and on every console change (`Ev::Roles`), so its replay refuses
  the same commands.
- A role hangs on the name alone: whoever joins as an operator's name while it is away (or takes over its quiet
  connection, `GHOST_TICKS`) is an admin. Fine behind Tailscale with friends; not for a public server.
- Open: an admin from a password or a token on a public server (names are claimed by whoever says them first);
  creative's grid and the build hammer are refused through the mode, not each by role.

## Everyone an operator for now [0271, 2026-11-28]
- The developer's call (2026-11-28): OP on for everyone automatically, until they say to switch it back for a full
  playthrough. `technoape-server` sets `Server::admin_all` true unless started with `roles=1`, which brings back
  0262's operators-only play. The console's `op`/`deop`/`ops` and `<save>.ops` stay and still work under `roles=1`.
- Rejected: writing every name into `<save>.ops` on join (it would leave them operators after the switch back).

## A plain world is of the newest generation [0373, 2026-12-05]
The developer, 2026-12-05: "it should always be newest gen". `World::new` and its family (`with_map`, `with_maps`,
`with_maps_warp`, and so `Server::new`) build a world of `GENERATION` (29 today), not generation 0: a probe of
the break measured Luna on generation 0's hand-set month (28,800 s) where every played world has Kepler's
(60,345 s on the 8 km planet) and read a mismatch that was not there. A save on the noise land is loaded at the
generation it says (`Server::on_map`; a save from before it had one says 0, as before). A test whose numbers
were taken from generation 0's ground, sky or bodies names it (`World::with_grid(.., 0)`, `server_of(n, 0)`);
the files where a test failed had all their test worlds named so (117 calls; 3 client, 4 server, 24 engine tests
failed); every other test, and every new one, sees the newest. Alternative rejected: moving the tests on old
numbers to new ones (each a check of its own against a new world, for no new behaviour).

## Open

- `Body::col_caves` cost at real cave counts: bucket caves by face and tile and cache spans per column; sea over open
  caves (the top gap starts below `gen_floor`, where `Solid::generated` starts the generated sea) needs its rule
  and the water's ledger settled [0062].
- A placement flake from ADR 0019: about 1 run in 4 the played run shows corrections of 0.1-0.7 m right after a
  placement. A likely cause: the client applies its own placement only when the server's echo returns (against ADR
  0008 and 0015), so replayed steps meet a different world than the server's. The fix starts with a failing test
  (a bot that places a block under its own feet and steps in the same tick, expecting 0 corrections) [0019; not
  checked whether since fixed].
- Chip heaps: longer lasting heaps (until swept, or settling into a block of loose dirt) would be the material fine
  cells' job; chips stay within the 1 m column they landed in [0078].
- Snapshot cost: the save snapshot copies every edit on the tick thread (tens of ms at a million edits every 30 s);
  regions or a database when a world outgrows one file [0016].
- Predictor `done`'s check whether a newer edit covers a cell is a linear scan; make it a count per cell if a
  profile shows it [0015].
- Switch to QUIC (and chunked join sync) when playtests show TCP's cost [0006].
- A server older or newer than the client: nothing refuses a client older than the server beyond the registry hash
  check; the launcher's update is the only guard [0130].

### The game is its own launcher [0297, 2026-11-29]
The developer's call: no `Join Tower.bat`; the game updates itself before play. A double-clicked `TechnoApe.exe`
whose folder holds `version.txt` (the friends' zip) asks the page's `/version.txt` at its start (2 s at most); when
it differs, the title opens under its loading bar ("Updating TechnoApe"), the zip is downloaded and unpacked by
Windows' own `tar` into `update.new/`, each file moved over the folder (the running exe renamed to
`TechnoApe.old.exe` first, removed at the next start, and the old `Join Tower.bat` deleted), and the new exe is
started; no button answers meanwhile. A build without `version.txt` (the repository's) never updates. The title's
Multiplayer row joins the server (`menu::TOWER`) and says whether it is up, its players and whether its build is
this one. `crates/client/src/update.rs`.
Since 2026-12-26 also while the game runs: refused by the home server as another build, it takes the update the same way and the new exe
joins as the same player (`refused`, `join_after`); with none handed out yet the title says to try again in a few minutes.
Alternatives rejected: a separate launcher window (a second binary and UI for one bar and a button).
Replaces: 0130's launcher (`Join Tower.bat`).
Open: a file the new build dropped stays in the folder; the Tower's address is in the client (`menu::TOWER`), not
`tools/deploy.sh`'s HOST.

## No longer holds

- 0016's "written whole: postcard in one file per world" and "writes `<file>.tmp` and renames it over the save": the
  edits are in region files, only changed regions written again [0466].

- `Join Tower.bat` [0130]: the friends' launcher compared `version.txt`, took the zip with curl and tar and joined
  with `connect=`; replaced by the game updating itself [0297].

- 0005's "CI builds the client and the server image; the server publishes a version manifest; the client checks it
  at start": replaced by 0130 (the box builds from committed source; a page `version.txt`; the launcher updates).
- 0006's `ToServer`: Hello, Move, Edit and `ToClient`: Welcome (seed and planet sizes), Edits, Players as the whole
  message set: both enums are much larger now (`net.rs`); `Welcome` carries `bodies`, hashes and `gen`.
- 0006's "positions are client-reported until gravity and collision move to the server": replaced by 0019 (the
  server steps the numbered inputs and answers `You`); `Move` remains for creative fly and teleport.
- 0006's "Welcome (seed and planet sizes)": replaced by the `bodies` list and `gen` of the current `Welcome`.
- "Wire version: there is no protocol version number" (the audit's reading of 0006 and 0013): replaced by the wire's
  version [number at merge].
- 0013's `id: u8` and `MATERIALS = 4`-style limits: replaced by 0062 (u16, registry limit 255 only for the shader).
- 0013's "built into the binary with `include_str!`" as the only source: amended by 0134 (the files are `Live`, read
  from `data/` at start and watched).
- 0013's "the mesher draws every non-air block as an opaque cube": later blocks carry `see`, `joins`, `wood`, `falls`
  and models (0134 names the tables).
- 0015's "Movement prediction is unchanged (snap over 1 m, ADR 0007)": replaced by 0019.
- 0016's save fields (a version, seed and planet sizes, block table, edits, players): amended by the versions above;
  the planet sizes are now the `bodies` list at version 22.
- 0016's "Ctrl-C loses up to 30 s for now": replaced by 0130's `stop` line (a shutdown command).
- 0019's `Steps` as the only walk message: `Sprints` and `Sprint` added by ADR 0118; `Steps` and `Input` remain.
- 0019's "Other players are drawn at their last received position" is still so until interpolation is built (kept
  above).
- 0062's "Saves and the wire keep their version": true at the time; the save version is 22 now (above).
- 0062's "the registry still refuses an id over 255" (the shader's `q.y & 255u`, a 256-entry looks buffer, the
  `shortcut:` in `blocks.rs`): replaced by "Block ids past 255" (12 bits, 4095 the top).
- 0078's `break` lives 1.4 to 2.2 s: now 2.5 to 4 s.
- 0134's "Not measured: speed", and its first-commit suite counts: measurements, not decisions.
- 0157's "No Studio UI yet": still so.
