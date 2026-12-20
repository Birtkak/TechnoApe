//! `App`, the state every part of the client touches, and the constants of play (ADR 0025 L: moved out of main.rs).
use super::*;

/// How far run=play aims a dig or place: half the server's reach, the distance a hand-held tool feels right at.
/// Seconds a correction takes to ease out (to 1/e).
pub(crate) const CORRECT_S: f64 = 0.1;
/// How much C held magnifies.
pub(crate) const ZOOM: f64 = 3.0;
pub(crate) const AIM_REACH: f64 = 8.0;
/// How long the place button is held on a pick-up before it is picked up, seconds (ADR 0144).
pub(crate) const PICK_HOLD: f64 = 0.3;
/// Metres between two footsteps: one every 0.42 s at a walk.
pub(crate) const STEP_M: f64 = 1.8;
/// A survival dig's hits (ADR 0034): one every HIT_S held, chips and the dig's sound, softer and higher.
pub(crate) const HIT_S: f64 = 0.25;
/// Creative's held button digs or places a block every CREATIVE_REPEAT_S (bugs/2026-11-25_20-01-46: 4 a second,
/// about Minecraft's creative pace).
pub(crate) const CREATIVE_REPEAT_S: f64 = 0.25;
/// Seconds between the scoops of a bucket held to the water (the developer, 2026-12-09).
pub(crate) const SCOOP_S: f64 = 0.25;
pub(crate) const HIT_GAIN: f32 = 0.45;
pub(crate) const HIT_PITCH: f32 = 1.3;
/// A placed block grows into place this long (data/effects.toml's grow: its `grow` share of its life).
pub(crate) const GROW_S: f64 = 0.1;
/// Seconds between takes of a slump's hiss while blocks keep moving (ADR 0101): about a take's length, so they roll on.
pub(crate) const SLUMP_S: f64 = 0.45;
/// The block in hand's bob with the steps (ADR 0031): left and down by its pixels once a footstep, by the
/// metres walked since the last one (`walked`, which the footsteps' sound keeps).
pub(crate) const BOB: fx::Track<[f32; 2]> =
    fx::Track { tween: fx::Tween { start: 0.0, len: STEP_M, curve: fx::Curve::Pulse, repeat: true }, from: [0.0, 0.0], to: [-4.0, 9.0] };
/// Two presses of space this close (seconds) take off or land.

pub(crate) struct App {
    pub(crate) args: Args,
    pub(crate) gpu: Option<Gpu>,
    /// The traced terrain (ADR 0022), beside the GPU it lives on.
    pub(crate) rt: Option<rt::Rt>,
    pub(crate) slots: ChunkSlots,
    /// Each mesh's sea quads' largest side from any quad on (`gpu::sea_runs`), by its place in the quad buffer: how
    /// coarse its far sea may be drawn.
    pub(crate) sea_big: std::collections::HashMap<u32, Vec<(u32, u8)>>,
    /// The bounce light (ADR 0022).
    pub(crate) gi: Option<gi::Gi>,
    pub(crate) world: World,
    pub(crate) link: Link<ToServer, ToClient>,
    /// run=play: the player this client predicts, the keys held, mouse motion since the last frame, the look
    pub(crate) me: phys::Player,
    /// Where `me` was one physics step ago, and the time not yet stepped: the camera is drawn between them.
    pub(crate) prev: DVec3,
    pub(crate) debt: f64,
    pub(crate) drift_max: f64,
    pub(crate) keys: std::collections::HashSet<Bind>,
    pub(crate) mouse: (f64, f64),
    pub(crate) pitch: f64,
    /// The mouse's turn (radians to the left) not stepped yet: the next step takes it, the camera shows it now.
    /// Out in space (`phys::free`) the mouse's pitch tilts the body and Q/E roll it, the same way (ADR 0024).
    pub(crate) turn: f64,
    pub(crate) tilt: f64,
    pub(crate) roll: f64,
    pub(crate) input: Input,
    /// Times the server's state, replayed to now, differed from the prediction by over a millimetre.
    pub(crate) snaps: u64,
    /// run=play (ADR 0019): the steps the server has not answered yet, by number, the next number, and the
    /// first one not sent; `None` until the server's first `You` says where this player is.
    pub(crate) steps: std::collections::VecDeque<(u32, Input)>,
    pub(crate) next_step: u32,
    pub(crate) unsent: u32,
    pub(crate) spawned: bool,
    /// The step after which this player's last edit was predicted, and the server takes it (ADR 0015): its
    /// words on earlier steps are not reconciled.
    pub(crate) edit_after: u32,
    /// The server's words in a row that `takes_answer` left out.
    pub(crate) skipped: u32,
    /// Hunger, exactly (ADR 0118): the server's after `server_me`'s step, and as predicted at `me`; the step
    /// sprinted (the view widens by it).
    pub(crate) server_hunger: f64,
    pub(crate) hunger: f64,
    pub(crate) sprinted: bool,
    /// What a correction moved the drawn position by; it eases out over CORRECT_S.
    pub(crate) smooth: DVec3,
    /// Seconds the last frame spent after present (stats, loading checks), and when it ended: both land in the
    /// next frame's time, outside its timed phases, so a spike reports them.
    pub(crate) tail_prev: f64,
    pub(crate) frame_end: Option<Instant>,
    /// When the last steps went to the server: by the wall clock, since the player moves (from its spawn) before
    /// the world has loaded, and a second's steps held back past the server's queue were lost (a correction).
    pub(crate) last_move: Instant,
    pub(crate) edits_applied: u64,
    pub(crate) players: usize,
    /// The creature kinds by the server's index: their model, voice and scale (rows of data/creatures.toml),
    /// and the animals it has this client see, each with where it was before its last view and when that came
    /// (drawn lerped between them over a tick, ADR 0083).
    pub(crate) kinds: Vec<Option<(String, String, f32)>>,
    /// Each kind's name and most health (the look-at panel's, bugs/2026-11-26_14-58-51).
    pub(crate) kind_info: Vec<(String, u8)>,
    pub(crate) animals: std::collections::BTreeMap<u32, (engine::net::Animal, DVec3, Instant)>,
    /// When each animal's hurt last rose (ADR 0229): its flinch starts there.
    pub(crate) animal_hits: std::collections::BTreeMap<u32, Instant>,
    /// The bodies of the dead, each with when it died (ADR 0231): drawn falling for `models::CORPSE_S`, then a puff.
    pub(crate) corpses: Vec<(crate::models::Corpse, Instant)>,
    /// The animal the dig button would hit (ADR 0211): nearer than the aimed block, within `herds::HIT_REACH`.
    pub(crate) aim_animal: Option<u32>,
    pub(crate) streamer: Streamer,
    /// The bodies loading on approach (step 6b, `App::bodies_in`), each on a thread of its own, and those whose
    /// map this build cannot make (they stay points).
    pub(crate) body_loads: (Vec<(usize, std::sync::mpsc::Receiver<Result<engine::world::Body, String>>)>, Vec<usize>),
    pub(crate) run: String,
    /// The world time at the run's start: time= seconds, by default 0 (9 am at the spawn), for the orbit run
    /// `orbit_start` (ADR 0022).
    pub(crate) time0: f64,
    pub(crate) start: Instant,
    pub(crate) loaded_at: Option<Instant>,
    /// When the view's chunks first were all in (the load's short grace starts here: the drawn walk also asks for
    /// chunks behind the horizon, and a world that meshes them quickly keeps the old turn-around guarantee).
    pub(crate) settled_at: Option<Instant>,
    /// Frames in a row the swapchain gave no texture: an off-screen run gives up on the third (`surface_gives_up`),
    /// a played window keeps trying (it may come back from minimised or a locked desktop).
    pub(crate) surface_misses: u32,
    /// The streamer's frame when the world had loaded: a shot counts its frames from here.
    pub(crate) loaded_frame: u64,
    pub(crate) last_frame: Instant,
    pub(crate) ts_slot: usize,
    pub(crate) samples: Samples,
    pub(crate) rng: u64,
    pub(crate) edits_done: u64,
    /// This client's edits in flight (ADR 0015).
    pub(crate) pred: Predictor,
    /// run=play building (ADR 0017): the hammer's tool, the aimed block and the cell before it, the button
    /// held (dig or not) with where it was pressed and where the drag is now, the hotbar slot.
    pub(crate) tool: Tool,
    /// The build hammer is in hand. shortcut: a key takes it up, though items exist (ADR 0074), until the hammer
    /// is an item; the server does not yet check that a shape comes from a hammer.
    pub(crate) hammer: bool,
    pub(crate) aim: Option<(Block, Block)>,
    /// The rigid body aimed at when it is nearer than `aim`: its id, the distance, its cell hit and the one before.
    pub(crate) aim_body: Option<(u32, f64, glam::IVec3, glam::IVec3)>,
    /// The pole line aimed at when it is nearer than `aim` ([draft]): its two poles. Looked at, it reads; a coil or a pick takes it down.
    pub(crate) aim_line: Option<(Block, Block)>,
    /// Survival's break of `aim_body`'s block: the button held, and the block and clock it was begun at.
    pub(crate) body_held: bool,
    pub(crate) body_dig: Option<(u32, glam::IVec3, f64)>,
    /// The overlay buffers hold a body's outline (redrawn while one is aimed at, cleared after).
    pub(crate) ghost_body: bool,
    /// The felt temperature at the eye and the look-at panel's target and lines, worked out a few times a second
    /// (`play::sense`, draft 2026-11-24 "Felt temperature"): when, the felt, the target with its name and note.
    pub(crate) sensed: crate::play::Sensed,
    pub(crate) held: Option<(bool, Block, Block)>,
    /// The pick-up the crosshair is on by its own faces, nearer than `aim`'s block, that a click would take
    /// (ADR 0144): its cell.
    pub(crate) aim_thing: Option<(Block, engine::clutter::Thing)>,
    /// A take sent and not answered: its cell and seq (a refusing `ToClient::Done`, or its `Taken`, lets it go).
    pub(crate) taking: Option<(Block, u32)>,
    /// The place button held on a pick-up: its cell and the clock at the press; taken after `PICK_HOLD`.
    pub(crate) picking: Option<(Block, f64)>,
    pub(crate) slot: usize,
    /// The slot the server was last told is in hand (`ToServer::Hand`, ADR 0110), and when this player last
    /// struck a knapping stone (the start clock's seconds).
    pub(crate) hand_sent: Option<usize>,
    pub(crate) struck: f64,
    /// Where the last prospecting strike fell: its answer's knock plays there (ADR 0138).
    pub(crate) struck_at: glam::DVec3,
    /// The last prospecting answer's way (degrees east of north) and until when the compass shows it (ADR 0242).
    pub(crate) prospect_way: Option<(f64, f64)>,
    /// The effects (ADR 0031): the particle pool and the particles drawn this frame; the block in hand's dip
    /// (a track, from the clock `start`; the HUD's fallback cube, a block with no painting to draw in hand).
    pub(crate) fx: fx::Fx,
    /// The voxel models and this frame's draws of them (ADR 0047).
    pub(crate) models: models::Models,
    pub(crate) fx_n: u32,
    /// How many of the last `fx_n` are contact shadows (`vs_shade`, ADR 0114).
    pub(crate) shade_n: u32,
    /// How many billows of gas lie after those `fx_n`, far to near (`Fx::gas_last`).
    pub(crate) gas_fx_n: u32,
    pub(crate) dip: fx::Track<[f32; 2]>,
    /// The last swing: what the hand did (a dig, a place, a strike, a pick-up, a drop) and when it began (the
    /// clock `start`); `engine::hand::HAND` gives the action's own curve (2026-12-06).
    pub(crate) swing: (engine::hand::Swing, f64),
    /// The hand's own bob and look-lag, (side, up) metres in the eye's frame, and the look last frame, for the
    /// lag's speed (2026-12-06).
    pub(crate) hand_off: [f64; 2],
    pub(crate) hand_look: Option<glam::DVec3>,
    /// Blocks this player placed, growing into place: when their mesh may show (the clock `start`), the cell,
    /// the block, the grow's tag, and whether the mesh was asked for (play.rs `apply`).
    pub(crate) growing: Vec<(f64, Block, u16, u32, bool)>,
    /// Loose blocks gliding into the cells the server moved them to (ADR 0101), with when each was asked to show
    /// in the terrain (the clock `start`) once its glide ended; and when the slump's hiss may play again.
    pub(crate) glides: Vec<(fx::Glide, Option<f64>)>,
    pub(crate) slump_quiet: f64,
    /// What the tick's events said of the cells of the server's edits that follow them (ADR 0149).
    pub(crate) pending: fx::Pending,
    /// The survival dig (ADR 0034): what is held and kept (on the clock `start`, as the server keeps it on
    /// its own), the last hit, and whether to go on to the next block under the aim; the other players' digs
    /// by id: shape, share done and gained a second as told, when told, their last hit.
    pub(crate) hold: edit::Hold,
    pub(crate) dig_hit: f64,
    pub(crate) dig_again: bool,
    /// Creative's button held: dig (or place), and when it goes again.
    pub(crate) repeat: Option<(bool, f64)>,
    /// The place button held with a bucket: when it scoops again (`scoop_repeat`).
    pub(crate) scoop: Option<f64>,
    /// The server has told the slots once: a gain from then on is a pick-up's (`inventory::gained`).
    pub(crate) inv_told: bool,
    /// The place button held with food: it eats on (`eat_repeat`).
    pub(crate) eating: bool,
    pub(crate) digs: Vec<(u32, Shape, f32, f32, f64, f64)>,
    /// fxedit=: cells to change and when (seconds after loading), soonest last.
    pub(crate) fx_edits: Vec<(f64, Block, u16)>,
    /// pour=: a block of a fluid poured by creative's bucket through the server, and when; soonest last.
    pub(crate) pours: Vec<(f64, Block, u8)>,
    /// The fluid the server's creative bucket was last told to pour (`pours`).
    pub(crate) pour_fluid: Option<u8>,
    /// erupt=t: `/erupt` sent to the server t seconds after loading (the nearest live volcano erupts), until sent.
    pub(crate) erupt: Option<f64>,
    /// What each world of the Singleplayer list is (seed, size, last played), beside `worlds`.
    pub(crate) world_notes: Vec<String>,
    /// The title's Multiplayer row: what the Tower last said.
    pub(crate) tower: menu::TowerProbe,
    pub(crate) new_world: menu::NewWorld,
    /// The slot whose block's name shows over the hotbar, and since when.
    pub(crate) held_name: (usize, Instant),
    /// A vote the server asked (bugs/2026-11-30_20-11-03): its question and since when, and its Yes and No boxes as drawn.
    pub(crate) vote: Option<(String, Instant)>,
    pub(crate) vote_btns: [[f32; 4]; 2],
    /// The pile the outline is drawn round, as last written to the ghost's buffer.
    pub(crate) ghost_pile: Option<Block>,
    /// `gpu::SLOTS_MOVED` when the outline was last written: its body word is a slot, packed again when they move.
    pub(crate) ghost_slots: u32,
    /// Spectator mode as the server last said (`ToClient::Spectator`, ADR 0202).
    pub(crate) spectator: bool,
    /// Seated on a chair (ADR 0216): its feet on the seat and where it stands up, as predicted;
    /// and as the server last said (`ToClient::Seat`), which a correction's replay starts from.
    pub(crate) seat: Option<(DVec3, DVec3)>,
    pub(crate) seat_told: Option<(DVec3, DVec3)>,
    /// The steps this player's jetpack pushed in (ADR 0402), as predicted, that the server has not answered.
    pub(crate) jetted: Vec<u32>,
    /// The carts on the rails (ADR 0402, `carts`) by id, and the one looked at.
    pub(crate) carts: std::collections::BTreeMap<u32, crate::carts::Seen>,
    pub(crate) aim_cart: Option<u32>,
    /// Carts told of before the rail they are on: tried again each frame.
    pub(crate) carts_late: Vec<engine::rail::Cart>,
    /// The step this player jumped out of a cart in, until the server's answer is past it: a seat told before it is an old one.
    pub(crate) got_out: Option<u32>,
    /// The way the cart ridden faced last frame: the look turns with it.
    pub(crate) ride_way: Option<DVec3>,
    /// `acts=`'s `walk` holds the forward key until `halt`.
    pub(crate) act_walk: bool,
    pub(crate) act_jump: bool,
    /// The grapple guns' hooks out (ADR 0402), by player: the block held, when it was fired and when last told (`App::start`'s
    /// seconds; this player's own is held till let go).
    pub(crate) hooks: std::collections::BTreeMap<u32, (Block, f64, f64)>,
    pub(crate) hook: Option<Block>,
    /// The view (F5, ADR 0208): 0 first person, 1 third person from behind, 2 from the front.
    pub(crate) person: u8,
    /// The other players as the rosters tell them, by id, for their figures (ADR 0209); and the metres this
    /// player has walked on the ground in all: its own figure's walk.
    pub(crate) seen: std::collections::BTreeMap<u32, crate::looks::Seen>,
    pub(crate) strode: f64,
    /// Every player's look by id, as the server keeps them (`ToClient::Looks`, ADR 0212).
    pub(crate) worn: std::collections::BTreeMap<u32, String>,
    /// An F10 row's look up to its sight (radians) and when it was asked, taken when the server's teleport lands
    /// within `play::SIGHT_S`, else dropped.
    pub(crate) sight_pitch: Option<(f64, std::time::Instant)>,
    /// The melted ground by body as last told, so what is meshed again (`ToClient::Melts`).
    pub(crate) melted: Vec<(u16, engine::world::Melt)>,
    /// Puffs of the fire front laid so far (`fire_front`): where the next one goes.
    pub(crate) front_n: u32,
    /// Meteorites on their way (ADR 0230): when told, the cell each strikes, its flight's direction, speed
    /// (m/s), the seconds it had to go, and its glow (a lasting effect, the light it casts on its way).
    /// (when told, where it strikes, its way, speed, seconds to go, its glow, its size m)
    pub(crate) meteors: Vec<(std::time::Instant, Block, Vec<DVec3>, f64, Option<crate::fx::Handle>, f64)>,
    /// The compass's ground label: the column (body, face, i, j) it was looked up for, its name there
    /// (`nav::ground_name`) and since when it shows, for its fade.
    pub(crate) ground_label: ((usize, u8, i32, i32), Option<&'static str>, Instant),
    /// The looks drawn in slots, kept (`look_of`).
    pub(crate) looks: std::cell::RefCell<hud::Looks>,
    pub(crate) creative: bool,
    /// The ape's slots as the server last sent them, with this client's moves predicted on them (ADR 0074).
    pub(crate) inv: Vec<engine::items::Slot>,
    /// `Items` moves sent and not answered yet: the server's slots wait for them, so a prediction is not
    /// undone by an older `Inventory` on its way.
    pub(crate) items_pending: Vec<u32>,
    /// Every pile the server told of, by cell (ADR 0074).
    pub(crate) piles: std::collections::HashMap<Block, Vec<engine::items::Slot>>,
    /// The rigid bodies as the server sent them (ADR 0226), by id.
    pub(crate) rigid: std::collections::BTreeMap<u32, crate::rigid::Seen>,
    /// The glow and smoke following each hot lava bomb among them (`lay_rigid`).
    pub(crate) bomb_fx: std::collections::BTreeMap<u32, crate::fx::Handle>,
    /// The slabs of snow, ice and rock in eighths near the player (`piles::slabs`, ADR 0189), and where they were
    /// laid from (None: lay them again, the server sent a change).
    pub(crate) slabs: Vec<crate::fx::FxGpu>,
    pub(crate) slabs_at: Option<glam::DVec3>,
    /// The inventory screen (ADR 0075): the stack lifted (holder, slot, how many), creative's tab, search and
    /// scroll, and whether shift is held.
    pub(crate) lifted: Option<(engine::items::Holder, u16, u16)>,
    /// A press with a stack lifted, held: the right button's, and the slots the pointer went over since, the first
    /// the one pressed on (2026-11-30: a drag spreads, a release on that one slot puts as a click did).
    pub(crate) inv_drag: Option<(bool, Vec<(engine::items::Holder, u16)>)>,
    /// A shift press held in the inventory (Mouse Tweaks' shift-drag): the slot it last sent across.
    pub(crate) inv_sweep: Option<(engine::items::Holder, u16)>,
    /// The slot a stack was last lifted from and when, for a double-click's gather.
    pub(crate) lift_at: Option<(engine::items::Holder, u16, std::time::Instant)>,
    pub(crate) inv_tab: usize,
    pub(crate) inv_query: String,
    pub(crate) inv_scroll: usize,
    /// Creative's recipe viewer: its rows scrolled apart from the grid's (bugs/2026-11-25_20-03-16).
    pub(crate) dock_scroll: usize,
    /// The open chat's wheel turned short of a line, lines (a touchpad's pixel steps).
    pub(crate) chat_wheel: f64,
    pub(crate) shift: bool,
    /// Ctrl held: a text field's shortcuts (`textedit`)
    pub(crate) ctrl: bool,
    /// the focused text field's caret, selection and undo (bugs/2026-11-29_15-21-22)
    pub(crate) field: crate::textedit::Field,
    /// The crafting grid (ADR 0140): the workbench used, while its screen is open; the item the
    /// recipe viewer shows; the grid's cells the last Fill found nothing for (drawn red until they get an item).
    pub(crate) bench: Option<Block>,
    /// The furnace used (ADR 0141), while its window is open, as the server last sent it.
    pub(crate) furnace: Option<(Block, engine::furnace::Furnace)>,
    /// The chest used (lane C), while its window is open: its slots as the server last sent them.
    pub(crate) chest: Option<(Block, Vec<engine::items::Slot>)>,
    /// The prospecting drill last used (ADR 0475): its cell, how it stands, what its hole found, and whether that is on the map.
    pub(crate) drill: Option<(Block, String, Option<engine::survey::Finding>, bool)>,
    /// The screen whose panel is open and its last reading ([draft], `ToClient::Screen`).
    pub(crate) screen: Option<(Block, Result<engine::power::Reading, String>)>,
    /// The BlockCutter used (ADR 0420), while its window is open: the shape being cut and its view.
    pub(crate) cutter: Option<crate::cutter::Cutter>,
    /// This player's saved designs as the server last told them, by name.
    pub(crate) designs: Vec<(String, engine::cut::Shape)>,
    /// The steel boilers whose valve blows off, or that whistle without one (ADR 0402): by the heart, the cell whose model plays it.
    pub(crate) blowing: std::collections::HashMap<Block, Block>,
    pub(crate) recipe_view: crate::inventory::Shown,
    /// The favourites docked left (JEI's bookmarks) and their file beside the settings' (none off play).
    pub(crate) favs: Vec<u16>,
    pub(crate) favs_file: Option<String>,
    /// The favourites file's lines that name no item (an item renamed, or from a newer game), written back as read.
    pub(crate) favs_unknown: Vec<String>,
    /// The item list's search field has the keys (JEI's: a click on it; a click elsewhere, Enter or Esc let go).
    pub(crate) search_on: bool,
    /// The inventory's part under the pointer last frame, so the hover sound plays once as it comes on.
    pub(crate) inv_lit: Option<[f32; 4]>,
    /// When the heartbeat's loop began (hurt from whole), the red edge's beat timed from it; None while well.
    pub(crate) heart_from: Option<Instant>,
    pub(crate) lack: Vec<usize>,
    /// Units of water in the bucket (ADR 0020).
    pub(crate) bucket_water: u32,
    /// The live air where the player stands, as the server last sent it (W3); None on an older map.
    pub(crate) air: Option<engine::weather::Here>,
    /// The planet's air columns as the server sent them, and the clouds' map made from them (ADR 0076).
    pub(crate) sky: crate::weather::Sky,
    /// Rain and snow round the camera, lightning and thunder (ADR 0076).
    pub(crate) fall: crate::weather::Fall,
    /// The flames on the burning cells nearest the camera (fire that spreads, ADR 0286).
    pub(crate) burning: crate::fx::Burning,
    /// Health and hunger as the server last told them (ADR 0040), the lowest health seen, when each last fell
    /// and from what (the lost cells flash), and how this player died while it is dead.
    pub(crate) vitals: (u8, u8),
    pub(crate) health_min: u8,
    /// The breath as the server last sent it: 20 while breathing, less under water, buried or over the air.
    pub(crate) breath: u8,
    /// The core body temperature as the server last sent it, tenths of a degree C (ADR 0296), and when its level
    /// (`hud::core_level`) last changed, for the sign's flash.
    pub(crate) core: (i16, Option<Instant>),
    /// Radiation as the server last sent it (`ToClient::Radiation`): dose, mSv; rate, mSv a game hour; a solar
    /// storm (on, seconds) and when that came.
    pub(crate) rad: (f32, f32, Option<(bool, u32)>, Instant),
    pub(crate) flash: [(Instant, u8); 2],
    /// The clock when food was last eaten (bugs/2026-11-29_08-19-37).
    pub(crate) ate_at: f64,
    pub(crate) dead: Option<String>,
    /// The mesh of the tiles that hold stored water, and how many of its quads the GPU has.
    pub(crate) water: water::WaterMesh,
    /// The wind sea as the server last told it (ADR 0255).
    pub(crate) sea: water::Sea,
    pub(crate) wquad_n: u32,
    /// Whether the GPU's water mesh may hold a fluid nothing shows through.
    pub(crate) wquad_opaque: bool,
    /// The lamps near the camera (`gather_lamps`), and the frame and edit count they were gathered at.
    pub(crate) lamps: Vec<(u16, DVec3, [f32; 3])>,
    pub(crate) lamps_at: (u64, u64),
    /// The local server's tick lengths in ms, for every run but play (ADR 0025, S).
    pub(crate) tick_log: Option<Arc<std::sync::Mutex<Vec<f32>>>>,
    /// What the overlay buffers hold: the ghost's shape and colour, its vertex count, the rectangle count.
    pub(crate) ghost_of: Option<(Shape, [u8; 4])>,
    /// Or the pick-up whose outline they hold.
    pub(crate) ghost_thing: Option<(Block, engine::clutter::Thing)>,
    /// The machine still to build that shows (ADR 0455): its other cells, the block each wants and what it holds (`multiblocks::plan`), and
    /// its interface while only held; and the interface last aimed at.
    pub(crate) ghost_plan: Vec<(Block, u16, engine::multiblocks::Holds)>,
    pub(crate) ghost_site: Option<Block>,
    pub(crate) ghost_n: u32,
    /// The 3D gas overlay (F7, ADR 0337): on or off, the cells the server last sent, whether its buffer must be
    /// written again, and its vertex count.
    pub(crate) gas_view: bool,
    pub(crate) gas_cells: Vec<(Block, [f32; engine::gas::NS], f32)>,
    /// The open cells near the player (the overlay's air dots) and the player's cell they are for.
    pub(crate) gas_open: (Option<Block>, Vec<Block>),
    pub(crate) gas_dirty: bool,
    pub(crate) gas_n: u32,
    pub(crate) ui_n: u32,
    /// acts=: scripted input for checks without hands, as (seconds after load, action), soonest last.
    pub(crate) acts: Vec<(f64, String)>,
    pub(crate) title: String,
    /// shot=: where one settled frame of run=stand goes, and what it measured (ADR 0018).
    pub(crate) shot: Option<String>,
    pub(crate) shot_json: String,
    /// The last frame's camera (position, forward, up): the crack detector casts its rays from it.
    pub(crate) cam: (DVec3, DVec3, DVec3),
    /// The feel report (ADR 0018): edits not on screen yet (frame and time of the click, their cells), then
    /// each one's frames and milliseconds until it was; the last physics positions and the jerk between them.
    pub(crate) clicks: Vec<(u64, Instant, Vec<Block>)>,
    pub(crate) shown: Vec<(u64, f64)>,
    pub(crate) path: Vec<DVec3>,
    pub(crate) jerks: Vec<(f64, f64)>,
    /// When each correction came and how far it moved the player.
    pub(crate) snap_t: Vec<(f64, f64)>,
    pub(crate) last_pos: DVec3,
    /// The body felt through the first-person camera (ADR 0263), and the seconds to the next breath seen.
    pub(crate) body: crate::body::Body,
    pub(crate) breath_in: f64,
    /// This player's prints in soft ground and snow (ADR 0266).
    pub(crate) prints: crate::ground::Prints,
    /// Birds, crickets and the ground they live on (ADR 0268).
    pub(crate) ambience: crate::ambience::Ambience,
    /// Each near animal's neck turned after this player, eased (ADR 0269).
    pub(crate) watch: std::collections::HashMap<u32, (f32, glam::DVec3)>,
    /// Each drawn figure's body heading and the body whose frame it is in, by its player: it comes round to the look
    /// (`watch::follow`).
    pub(crate) turned: std::collections::HashMap<u32, (usize, glam::DVec3)>,
    pub(crate) watch_t: f64,
    /// Since when visible chunks are drawn coarser than their level with the camera slow (ADR 0073).
    pub(crate) coarse_since: Option<f64>,
    pub(crate) sheet: Vec<image::RgbaImage>,
    /// The last 30 s as small frames for a GIF clip (ADR 0228): play, or any run with gif=.
    pub(crate) clips: Option<clip::Clips>,
    pub(crate) next_cap: f64,
    /// film=: the run's frames on their way to ffmpeg (bench.rs `Film`).
    pub(crate) film: Option<crate::bench::Film>,
    /// The film's tick this frame is (frame.rs).
    pub(crate) film_tick: u64,
    pub(crate) done: bool,
    pub(crate) cap_prev: bool,
    /// A line the title shows under its name instead of the engine's: why a join was refused or failed
    /// (bugs/2026-11-30_18-48-24-crash).
    pub(crate) title_note: Option<String>,
    /// The chat (ADR 0023): its lines with when they came, and the line being typed (T, or / for a command).
    pub(crate) chat: Vec<(Instant, String)>,
    pub(crate) typing: Option<String>,
    /// While the chat is open (bugs/2026-11-25_19-51-24): rows the wheel scrolled back, and the rows drawn last
    /// frame (box, line in `chat`) for a click on a place; whether the cursor is free now (None: not set yet).
    pub(crate) chat_scroll: usize,
    pub(crate) chat_rows: Vec<([f32; 4], usize)>,
    pub(crate) cursor_free: Option<bool>,
    /// The lines this player sent, oldest first, and the one the up arrow shows now.
    pub(crate) sent: Vec<String>,
    pub(crate) recall: Option<usize>,
    /// The command line's completions (Tab, ADR 0023): the one picked, None while the list is hidden.
    pub(crate) pick: Option<usize>,
    /// C held zooms (3x); this eases towards it, 1 is none.
    pub(crate) zoom: f64,
    /// Sprint's widening of the view now, degrees (ADR 0118): `play::sprint_fov` eases it.
    pub(crate) sprint_fov: f64,
    /// How much lower the eye is for a crouch, eased to `phys::CROUCH_EYE` and back (ADR 0307).
    pub(crate) crouch_eye: f64,
    /// A remote server's connection lost (`connect=`): its tries again, and when it was lost (reconnect.rs).
    pub(crate) reconnect: Option<(crate::reconnect::Reconnect, Instant)>,
    /// The tries a rejoined run had used before it (`rejoin=`), added to its own for the next.
    pub(crate) rejoin_used: usize,
    /// The first-hour hint showing (tips.rs): its trigger and since when.
    pub(crate) tip: Option<(usize, Instant)>,
    /// The server's clock (/timewarp): its time and warp at its last `You`, and when that came. The sky's
    /// clock runs on at the warp between them and eases onto it, so a fast warp turns the sky smoothly.
    pub(crate) clock: Option<(f64, f64, Instant)>,
    /// F3: the overlay of numbers; the last frames' times, the last GPU time, RAM and VRAM now and then, and
    /// what the last frame drew.
    pub(crate) f3: bool,
    /// F3 shows all its numbers, not the few (`play::brief`).
    pub(crate) f3_all: bool,
    pub(crate) recent: VecDeque<f32>,
    /// The places the player marked and the file they are kept in (beside the save; none without one).
    pub(crate) waypoints: Vec<nav::Waypoint>,
    pub(crate) waypoint_file: Option<String>,
    /// The game's marks for this player (Death, Home), as the server last sent them (`nav::game_marks`).
    pub(crate) marks: Vec<nav::Waypoint>,
    /// The book's own state (book.rs): every entry, whatever the server says (draft ADR journal-open).
    pub(crate) book: crate::book::Book,
    /// The guides and the one open (ADR 0239, guide.rs).
    pub(crate) guide: crate::guide::State,
    /// The globe map (M, ADR 0077).
    pub(crate) globe: crate::globe::State,
    /// What the keys page's search holds (bugs/2026-11-11_13-13-42); a new page starts it empty.
    pub(crate) key_query: String,
    /// When the open menu page came up, and the row lit and since when: the menu's short motion.
    pub(crate) menu_since: Instant,
    pub(crate) lit: (Option<usize>, Instant),
    /// Play: the local server's last ticks, when each was seen and how long it took (ms), for F3's graph.
    pub(crate) ticks: VecDeque<(Instant, f32)>,
    pub(crate) gpu_last: f64,
    /// ADR 0025: the frame number each timestamp slot was written in, the GPU's end of the last frame read
    /// back (ticks), and the last frame's CPU stretches, which the next frame's interval is made of.
    pub(crate) ts_frames: [u64; TS_RING],
    pub(crate) gpu_end: Option<(u64, u64)>,
    pub(crate) seg_prev: [f64; CPU_STAGES.len()],
    /// The streamer's job time and count when loading finished: the jobs after it are remeshes and new chunks
    /// as the camera moves (ADR 0025, E).
    pub(crate) jobs_at_load: (f64, u64),
    pub(crate) mem: (f64, f64),
    pub(crate) drawn: Drawn,
    /// F9: the frame is grabbed first, then the form holds what is written, and Enter writes it all to bugs/
    /// on a thread, which says how that went.
    pub(crate) bug_grab: bool,
    pub(crate) bug: Option<String>,
    pub(crate) bug_shot: Option<image::RgbaImage>,
    pub(crate) bug_said: (std::sync::mpsc::Sender<String>, std::sync::mpsc::Receiver<String>),
    /// When the state was last noted for a crash's report (`engine::crash::note`), seconds since `start`.
    pub(crate) crash_noted: f64,
    /// The frame loop's heartbeat (the freeze watchdog, ADR 0467): `watchdog=` seconds late (5 by default, 0 off) writes
    /// bugs/<UTC time>-freeze/freeze.md.
    pub(crate) beat: Option<engine::watchdog::Beat>,
    /// `freeze=s`: the frame thread sleeps s seconds once, 3 s in, to see the watchdog's report written.
    pub(crate) freeze: f64,
    /// lines=stdin: lines another program writes to the game (the Studio's "Try in game"), each run as if
    /// typed into the chat and sent.
    pub(crate) lines: Option<std::sync::mpsc::Receiver<String>>,
    /// Play's settings (ADR 0023) and where they are kept; the menu (Esc) when open, the mouse pointer, and
    /// the menu's buttons as last drawn (x, y, width, height).
    pub(crate) settings: Settings,
    pub(crate) settings_file: String,
    pub(crate) menu: Option<Menu>,
    pub(crate) pointer: (f32, f32),
    pub(crate) menu_boxes: Vec<[f32; 4]>,
    /// Where the waypoint list goes back to (the pause menu or the map), and whether the open waypoint's page came
    /// from that list (so keeping it, deleting it or Esc goes there; a page opened on the map goes back to the map).
    pub(crate) waypoints_back: Menu,
    pub(crate) waypoint_from_list: bool,
    /// The settings' slider being dragged, and the one whose number is being typed with the text so far.
    pub(crate) drag: Option<usize>,
    /// The item viewer's grip held (its width follows the pointer).
    pub(crate) dock_drag: bool,
    pub(crate) edit: Option<(usize, String)>,
    /// The first row the menu shows, the row the keyboard is on, the key row waiting for its key (and which
    /// of its two), and the display settings to go back to unless the change is kept by then.
    pub(crate) scroll: usize,
    pub(crate) sel: Option<usize>,
    pub(crate) rebind: Option<(Act, usize)>,
    pub(crate) revert: Option<(Settings, Instant)>,
    /// The zoom is on; the window has the keyboard; when the frame cap lets the next frame start.
    pub(crate) zoomed: bool,
    /// The telescope (bugs/2026-11-30_19-20-07): whether the player looks through it (the place button held with
    /// it in hand), and its zoom, kept between looks (`play::glass_step`).
    pub(crate) looking: bool,
    pub(crate) glass: f64,
    /// The dev telescope while it is up (`play::Scope`), and the watch point last sent for it (`ToServer::Watch`).
    pub(crate) scope: Option<crate::play::Scope>,
    /// The star telescope looked through ([draft], `telescope::Mount`).
    pub(crate) mount: Option<crate::telescope::Mount>,
    pub(crate) watch_sent: Option<DVec3>,
    /// The dev laser's and heat gun's powers and beam (`devtools`).
    pub(crate) dev: crate::devtools::Dev,
    /// Sprint pressed once (the Sprint setting's "press once"): on until the walk ahead stops (`play::sprinting`).
    pub(crate) sprint_latch: bool,
    pub(crate) focused: bool,
    /// Sound (docs/design/sound.md), and the metres walked since the last footstep.
    pub(crate) audio: audio::Audio,
    pub(crate) walked: f64,
    /// The metres fallen since the ground was left, for the landing's thump.
    pub(crate) fell: f64,
    pub(crate) next_frame: Instant,
    pub(crate) onscreen: bool,
    /// Creative flight (ADR 0023): on or not, its speed (the wheel), and when space was last pressed.
    pub(crate) flying: bool,
    pub(crate) fly_speed: f64,
    pub(crate) space_at: Option<Instant>,
    /// Where this world comes from, for F3 and bug reports: the seed, the server, the save and the recording.
    pub(crate) seed: i32,
    pub(crate) server_at: String,
    pub(crate) save_path: Option<String>,
    pub(crate) rec_path: Option<String>,
    /// The title menu's saves as last listed, and the arguments the game starts again with when it closes
    /// (a world picked, or back to the title).
    pub(crate) worlds: Vec<String>,
    pub(crate) next: Option<Vec<String>>,
    /// The window of the session before, taken over at the start (ADR 0073).
    pub(crate) carried: Option<std::sync::Arc<winit::window::Window>>,
    /// The most chunks the loading screen saw missing, its bar's whole, and the fill it has shown (ADR 0073).
    pub(crate) load_peak: (u32, f32),
    /// A new world's bake or a server's map on its way, on a worker thread, before the game starts again with
    /// `next` (the title screen draws its bar).
    pub(crate) loading: Option<menu::Loading>,
    /// The title's pre-bake of the seed the New World page offers (`menu::Prebake`), stopped when this app goes.
    pub(crate) prebake: Option<menu::Prebake>,
    /// The planet size a pre-bake was last tried for: one try a size (a child that will not start is not tried again
    /// every frame).
    pub(crate) prebake_tried: Option<usize>,
    /// run=view: the Studio's commands and camera (ADR 0049).
    pub(crate) view: Option<view::ViewRun>,
}

/// What the last frame drew, for F3 and bug reports.
#[derive(Default)]
pub(crate) struct Drawn {
    pub(crate) chunks: usize,
    pub(crate) quads: u64,
    pub(crate) rt_pending: usize,
    pub(crate) sun_deg: f64,
    pub(crate) moon_lit: f64,
    /// The streamer this frame: chunks missing, holes, requests, jobs in flight.
    pub(crate) streaming: (u32, u32, u32, usize),
}
