//! `App`, the state every part of the client touches, and the constants of play (ADR 0025 L: moved out of main.rs).
use super::*;

/// run=play's aim reach: half the server's. Seconds for a correction to ease out (to 1/e).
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
/// Held creative button digs or places every CREATIVE_REPEAT_S (4 a second; bugs/2026-11-25_20-01-46).
pub(crate) const CREATIVE_REPEAT_S: f64 = 0.25;
/// Seconds between the scoops of a bucket held to the water (the developer, 2026-12-09).
pub(crate) const SCOOP_S: f64 = 0.25;
pub(crate) const HIT_GAIN: f32 = 0.45;
pub(crate) const HIT_PITCH: f32 = 1.3;
/// A placed block grows into place this long (data/effects.toml's grow: its `grow` share of its life).
pub(crate) const GROW_S: f64 = 0.1;
/// Seconds between takes of a slump's hiss while blocks keep moving (ADR 0101): about a take's length, so they roll on.
pub(crate) const SLUMP_S: f64 = 0.45;
/// Hand block bob per step (ADR 0031): left and down by its pixels, by metres walked (`walked`).
pub(crate) const BOB: fx::Track<[f32; 2]> =
    fx::Track { tween: fx::Tween { start: 0.0, len: STEP_M, curve: fx::Curve::Pulse, repeat: true }, from: [0.0, 0.0], to: [-4.0, 9.0] };
/// Two presses of space this close (seconds) take off or land.

/// A meteorite on its way (`App::meteors`).
pub(crate) type Meteor = (std::time::Instant, Block, Vec<DVec3>, f64, Option<crate::fx::Handle>, f64, Option<crate::strikes::Rings>);

pub(crate) struct App {
    pub(crate) args: Args,
    pub(crate) gpu: Option<Gpu>,
    /// The traced terrain (ADR 0022), beside the GPU it lives on.
    pub(crate) rt: Option<rt::Rt>,
    pub(crate) slots: ChunkSlots,
    /// Largest sea-quad side per mesh, from any quad on (`gpu::sea_runs`), by buffer place: how coarse far sea may be.
    pub(crate) sea_big: std::collections::HashMap<u32, Vec<crate::gpu::SeaRun>>,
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
    /// Mouse turn (radians left) not yet stepped. In space (`phys::free`) pitch tilts the body, Q/E roll it (ADR 0024).
    pub(crate) turn: f64,
    pub(crate) tilt: f64,
    pub(crate) roll: f64,
    pub(crate) input: Input,
    /// Times the server's state, replayed to now, differed from the prediction by over a millimetre.
    pub(crate) snaps: u64,
    /// run=play (ADR 0019): unanswered steps, the next number, the first unsent; `None` until the first `You`.
    pub(crate) steps: std::collections::VecDeque<(u32, Input)>,
    pub(crate) next_step: u32,
    pub(crate) unsent: u32,
    pub(crate) spawned: bool,
    /// Step after which the last edit was predicted and taken by the server (ADR 0015); earlier ones unreconciled.
    pub(crate) edit_after: u32,
    /// The server's words in a row that `takes_answer` left out.
    pub(crate) skipped: u32,
    /// Hunger (ADR 0118): server's after `server_me`'s step, or predicted at `me`; sprinted step (widens view).
    pub(crate) server_hunger: f64,
    pub(crate) hunger: f64,
    pub(crate) sprinted: bool,
    /// What a correction moved the drawn position by; it eases out over CORRECT_S.
    pub(crate) smooth: DVec3,
    /// Seconds spent after present (stats, load checks) and when it ended; they land in the next frame's time.
    pub(crate) tail_prev: f64,
    pub(crate) frame_end: Option<Instant>,
    /// Wall-clock time the last steps went to the server; steps held past its queue were lost (a correction).
    pub(crate) last_move: Instant,
    pub(crate) edits_applied: u64,
    pub(crate) players: usize,
    /// Creature kinds by the server's index: model, voice, scale (rows of data/creatures.toml), and the animals this
    /// client sees, each with its previous spot and when that came (lerped over a tick, ADR 0083).
    pub(crate) kinds: Vec<Option<(String, String, f32)>>,
    /// Which of them swim: nobody bumps into a fish (`note_bumps`).
    pub(crate) swimmers: Vec<u16>,
    /// Each kind's name and most health (the look-at panel's, bugs/2026-11-26_14-58-51).
    pub(crate) kind_info: Vec<(String, u8)>,
    pub(crate) animals: std::collections::BTreeMap<u32, (engine::net::Animal, DVec3, Instant)>,
    /// When each animal's hurt last rose (ADR 0229): its flinch starts there.
    pub(crate) animal_hits: std::collections::BTreeMap<u32, Instant>,
    /// This player's last blow at each animal: their eye from its feet, their look, and when (`blow_on`).
    pub(crate) blows: std::collections::BTreeMap<u32, (DVec3, DVec3, Instant)>,
    /// The bodies of the dead, each with when it died (ADR 0231): drawn falling for `models::CORPSE_S`, then a puff.
    pub(crate) corpses: Vec<(crate::models::Corpse, Instant)>,
    /// The animal the dig button would hit (ADR 0211): nearer than the aimed block, within `herds::HIT_REACH`.
    pub(crate) aim_animal: Option<u32>,
    /// The eye and the look it was found with.
    pub(crate) aim_from: (DVec3, DVec3),
    pub(crate) streamer: Streamer,
    /// Bodies loading on approach (step 6b, `App::bodies_in`), one thread each; unmakeable ones stay points.
    pub(crate) body_loads: (Vec<(usize, std::sync::mpsc::Receiver<Result<engine::world::Body, String>>)>, Vec<usize>),
    pub(crate) run: String,
    /// World time at run start: `time=` seconds, default 0 (9 am at spawn); `orbit_start` for orbit (ADR 0022).
    pub(crate) time0: f64,
    /// The places a `stops=` run has yet to photograph, the one it is at first (`bench::next_stop`).
    pub(crate) stops: std::collections::VecDeque<bench::Stop>,
    pub(crate) start: Instant,
    pub(crate) loaded_at: Option<Instant>,
    /// When the view's chunks were first all in; the load's short grace starts here (the turn-around guarantee).
    pub(crate) settled_at: Option<Instant>,
    /// Frames in a row with no texture: off-screen gives up at the third (`surface_gives_up`); a window retries.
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
    /// run=play building (ADR 0017): hammer, aimed block and cell before, button press and drag, hotbar slot.
    pub(crate) tool: Tool,
    /// Hammer in hand. shortcut: a key takes it up till it is an item (ADR 0074); server does not check it.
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
    /// Felt temperature at the eye and look-at target, a few times a second (`play::sense`, draft 2026-11-24).
    pub(crate) sensed: crate::play::Sensed,
    pub(crate) held: Option<(bool, Block, Block)>,
    /// The way the belt line being laid runs (ADR 0559, `belt::lay`), while `held` is its last cell, not laid yet; None before it has one.
    pub(crate) belt_way: Option<glam::IVec3>,
    /// The belts the hand held at the press, less those laid since: the server's count comes later than a sweep lays.
    pub(crate) belt_left: u32,
    /// Pick-up the crosshair is on, by its own faces nearer than `aim`'s block (ADR 0144): its cell.
    pub(crate) aim_thing: Option<(Block, engine::clutter::Thing)>,
    /// A take sent and not answered: its cell and seq (a refusing `ToClient::Done`, or its `Taken`, lets it go).
    pub(crate) taking: Option<(Block, u32)>,
    /// The place button held on a pick-up: its cell and the clock at the press; taken after `PICK_HOLD`.
    pub(crate) picking: Option<(Block, f64)>,
    pub(crate) slot: usize,
    /// Slot last sent as in hand (`ToServer::Hand`, ADR 0110); last knapping strike time (clock seconds).
    pub(crate) hand_sent: Option<usize>,
    pub(crate) struck: f64,
    /// Where the last prospecting strike fell: its answer's knock plays there (ADR 0138).
    pub(crate) struck_at: glam::DVec3,
    /// The kinds alone the tool of the last strike finds (`Tool::seeks`): the answer may come with another in hand.
    pub(crate) struck_for: &'static [String],
    /// Effects (ADR 0031): particle pool and those drawn; held block's dip (from `start`; HUD fallback cube).
    pub(crate) fx: fx::Fx,
    /// The voxel models and this frame's draws of them (ADR 0047).
    pub(crate) models: models::Models,
    pub(crate) fx_n: u32,
    /// How many of the last `fx_n` are contact shadows (`vs_shade`, ADR 0114).
    pub(crate) shade_n: u32,
    /// How many before those are ghosts of blocks still to place, drawn over the finished frame (`plan_pipelines`).
    pub(crate) plan_n: u32,
    /// How many billows of gas lie after those `fx_n`, far to near (`Fx::gas_last`).
    pub(crate) gas_fx_n: u32,
    pub(crate) dip: fx::Track<[f32; 2]>,
    /// Last hand action (dig, place, strike, pick-up, drop), start (`start`); `engine::hand::HAND` curve (2026-12-06).
    pub(crate) swing: (engine::hand::Swing, f64),
    /// Hand bob and look-lag, (side, up) metres in eye frame; last frame's look, for lag speed (2026-12-06).
    pub(crate) hand_off: [f64; 2],
    pub(crate) hand_look: Option<glam::DVec3>,
    /// Blocks placed, growing in: show time (`start`), cell, block, grow tag, mesh asked (play.rs `apply`).
    pub(crate) growing: Vec<(f64, Block, u16, u32, bool)>,
    /// Loose blocks gliding to their cells (ADR 0101), each's show time (`start`); when the slump hiss may replay.
    pub(crate) glides: Vec<(fx::Glide, Option<f64>)>,
    pub(crate) slump_quiet: f64,
    /// What the tick's events said of the cells of the server's edits that follow them (ADR 0149).
    pub(crate) pending: fx::Pending,
    /// Survival dig (ADR 0034): what is held and kept (`start`, as the server keeps it), last hit, and with the
    /// button held down when it last took a plant or broke a block at once, so it goes on (`play::dig_next`); other players' digs by id: shape, share done, gained, when told, last hit.
    pub(crate) hold: edit::Hold,
    pub(crate) dig_hit: f64,
    /// When this player was last told each thing of the tool in hand (`warn_tool`), by the card's title.
    pub(crate) tool_told: std::collections::HashMap<String, f64>,
    pub(crate) dig_on: Option<f64>,
    /// Creative's button held: dig (or place), and when it goes again.
    pub(crate) repeat: Option<(bool, f64)>,
    /// The place button held with a bucket: when it scoops again (`scoop_repeat`).
    pub(crate) scoop: Option<f64>,
    /// The bucket presses the server has not answered yet: `seq`, cell, and the sound row and pitch when it allows it.
    pub(crate) bucket_asked: Vec<(u32, Block, (&'static str, f32))>,
    /// The server has told the slots once: a gain from then on is a pick-up's (`inventory::gained`).
    pub(crate) inv_told: bool,
    /// What was worn a frame ago (`cries`).
    pub(crate) dressed: Option<crate::cries::Worn>,
    /// A move was sent from an open window since the slots last came: what they then lack was put away, not used up.
    pub(crate) window_moved: bool,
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
    /// Both being read since the start, for the title (`menu::read_worlds`): every save is opened, too long for a frame. Once a title: only
    /// removing a world changes them there.
    pub(crate) reading: Option<std::thread::JoinHandle<(Vec<String>, Vec<String>)>>,
    /// A world being copied (`worlds`).
    pub(crate) copying: Option<crate::worlds::Copying>,
    /// What the last press on a world came to, under the pages' title.
    pub(crate) world_told: String,
    /// The backups of the world whose page is open: how long ago it was played, and its save.
    pub(crate) world_backups: Vec<(String, std::path::PathBuf)>,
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
    /// Seated (ADR 0216): feet on the seat and stand-up spot, as predicted; last server `ToClient::Seat`.
    pub(crate) seat: Option<(DVec3, DVec3)>,
    pub(crate) seat_told: Option<(DVec3, DVec3)>,
    /// The ship this player flies ([draft]): its instruments as last told; and the body it stands or sits in, moving, with when it last
    /// moved it: the view goes along with that body as it is drawn (`frame/eye.rs`).
    pub(crate) helm: Option<engine::ship::Helm>,
    /// The way that ship goes, kept from one word of its helm to the next; and whether a word came that has its place still to come.
    pub(crate) track: Option<crate::path::Track>,
    pub(crate) track_due: bool,
    /// What ails the ship this player is aboard, as last told, and when (`ToClient::Danger`, ADR 0610).
    pub(crate) danger: Option<(engine::dangers::Told, Instant)>,
    /// The cell of its hull struck last, and when.
    pub(crate) hull_struck: Option<(IVec3, Instant)>,
    /// When the leaks last hissed, and the seconds of a meteoroid's warning last beeped.
    pub(crate) leak_at: Instant,
    pub(crate) danger_beep: u32,
    pub(crate) ways: crate::ways::Ways,
    /// The launch gantries and what flies, for the map (`launches`).
    pub(crate) launches: crate::launches::Launches,
    /// The airships near as the server last told them (`ToClient::Airship`), and how far round their propellers are.
    pub(crate) airships: std::collections::BTreeMap<u32, crate::rigid::Runs>,
    /// How hard the engines of the ships in flight burn, 0 to 1, by their bodies (`ToClient::Burns`).
    pub(crate) burns: std::collections::BTreeMap<u32, f32>,
    /// How loud the airships' burners are where this player is, 0 to 1.
    pub(crate) blaze: f32,
    pub(crate) blades_at: std::time::Instant,
    pub(crate) shipcheck: crate::shipcheck::Drawn,
    pub(crate) landing: crate::landing::Landing,
    /// Whether a panel of the ship flown (its drawing on the pad, the count, the ground under it) stands at the right of the screen, as last drawn: the goal card gives way.
    pub(crate) side_taken: bool,
    /// The plane this player builds on both sides of (ADR 0614), and the one whose lines are drawn.
    pub(crate) mirror: Option<engine::mirror::Mirror>,
    /// Blueprints: the one in hand, those kept, their window ([draft], `blueprint`); the eye and look they are held out by.
    pub(crate) blue: crate::blueprint::Prints,
    pub(crate) print_eye: (glam::DVec3, glam::DVec3),
    pub(crate) ghost_mirror: Option<engine::mirror::Mirror>,
    pub(crate) aboard: Option<(u32, Instant)>,
    /// The ship floated beside (`phys::beside`), and when last.
    pub(crate) beside: Option<(u32, Instant)>,
    /// When the ships' engines last flamed (`rigid::exhaust`).
    pub(crate) exhaust_at: Instant,
    /// The packs mass drivers throw, on their way, and when `falls` last drew ([draft], `pods`).
    pub(crate) throws: Vec<crate::pods::Throw>,
    pub(crate) falls_at: Instant,
    /// The lift-offs told of ([0586], `liftoff`).
    pub(crate) liftoff: crate::liftoff::LiftOff,
    /// How hard a vent shakes the ground underfoot (0 to 1), and the world's second its vents were last played (`vents_play`).
    pub(crate) tremor: f32,
    pub(crate) vents_at: f64,
    /// The world's second a quake last rumbled, and the start of the one the player was last told of (`quakes_play`).
    pub(crate) quake_at: (f64, f64),
    /// How many ships burnt their engines in view the last frame.
    pub(crate) smoking: usize,
    /// The one moment all of a frame draws the rigid bodies at, the eye aboard one with them: at a crossing's speed a millisecond is metres.
    pub(crate) posed_at: Instant,
    /// The steps this player's jetpack pushed in (ADR 0402), as predicted, that the server has not answered.
    pub(crate) jetted: Vec<u32>,
    /// The carts on the rails (ADR 0402, `carts`) by id, and the one looked at.
    pub(crate) robots: crate::robots::Robots,
    /// The ships the yards' cranes build.
    pub(crate) slips: crate::cranes::Slips,
    pub(crate) carts: std::collections::BTreeMap<u32, crate::carts::Seen>,
    pub(crate) aim_cart: Option<u32>,
    /// Carts told of before the rail they are on: tried again each frame.
    pub(crate) carts_late: Vec<engine::rail::Cart>,
    /// When this player last asked to get up from a helm (`App::get_out`).
    pub(crate) got_up: Option<Instant>,
    /// The step this player jumped out of a cart in, until the server's answer is past it: a seat told before it is an old one.
    pub(crate) got_out: Option<u32>,
    /// The way the cart ridden faced last frame: the look turns with it.
    pub(crate) ride_way: Option<DVec3>,
    /// `acts=`'s `walk` holds the forward key until `halt`.
    pub(crate) act_walk: bool,
    pub(crate) act_jump: bool,
    /// Grapple hooks out (ADR 0402), by player: block held, fire time, last told (`App::start` seconds).
    pub(crate) hooks: std::collections::BTreeMap<u32, (Block, f64, f64)>,
    pub(crate) hook: Option<Block>,
    /// The view (F5, ADR 0208): 0 first person, 1 third person from behind, 2 from the front.
    pub(crate) person: u8,
    /// Photo mode (ADR 0625, `photo`); the next frame is saved as a picture; what came of the ones before.
    pub(crate) photo: Option<crate::photo::Photo>,
    pub(crate) photo_grab: bool,
    pub(crate) photo_said: (std::sync::mpsc::Sender<String>, std::sync::mpsc::Receiver<String>),
    /// What this player's body does for others to see (ADR 0625).
    pub(crate) gestures: crate::gestures::Gestures,
    /// The `person` before the player sat at a helm, for when it gets up.
    pub(crate) before_helm: Option<u8>,
    /// Other players as rosters tell them, by id (ADR 0209); and this player's total metres walked on ground.
    pub(crate) seen: std::collections::BTreeMap<u32, crate::looks::Seen>,
    pub(crate) strode: f64,
    /// Every player's look by id, as the server keeps them (`ToClient::Looks`, ADR 0212).
    pub(crate) worn: std::collections::BTreeMap<u32, String>,
    /// F10 row's look up to sight (radians) and ask time; kept if the teleport lands within `play::SIGHT_S`.
    pub(crate) sight_pitch: Option<(f64, std::time::Instant)>,
    /// Each body's sea as last told and laid here (`ToClient::Tide`): a singleplayer server has moved the body itself already.
    pub(crate) tides: std::collections::BTreeMap<u16, i32>,
    /// Its bodies are the server's own, on a thread of this process (`World::fresh`).
    pub(crate) own_server: bool,
    /// The water mesh's tiles still to be laid at a new sea level, a few a frame.
    pub(crate) resea: Vec<engine::liquid::Col>,
    /// The melted ground by body as last told, so what is meshed again (`ToClient::Melts`).
    pub(crate) melted: Vec<(u16, engine::world::Melt)>,
    /// Puffs of the fire front laid so far (`fire_front`): where the next one goes.
    pub(crate) front_n: u32,
    /// Meteorites on their way (ADR 0230): when told, the cell each strikes, direction, speed (m/s), seconds to go,
    /// glow (a lasting effect casting light), size in m, and the rings on the ground where it will land (`strikes`).
    pub(crate) meteors: Vec<Meteor>,
    /// What the line under the compass has said, and when (`nav::Told`).
    pub(crate) told: crate::nav::Told,
    /// Compass ground label: column (body, face, i, j), its name (`nav::ground_name`), shown-since time (fade).
    pub(crate) ground_label: ((usize, u8, i32, i32), Option<&'static str>, Instant),
    /// The looks drawn in slots, kept (`look_of`).
    pub(crate) looks: std::cell::RefCell<hud::Looks>,
    pub(crate) creative: bool,
    /// The ape's slots as the server last sent them, with this client's moves predicted on them (ADR 0074).
    pub(crate) inv: Vec<engine::items::Slot>,
    /// Unanswered `Items` moves; server slots wait for them, so an older `Inventory` cannot undo a prediction.
    pub(crate) items_pending: Vec<u32>,
    /// Every pile the server told of, by cell (ADR 0074).
    pub(crate) piles: std::collections::HashMap<Block, Vec<engine::items::Slot>>,
    /// The rigid bodies as the server sent them (ADR 0226), by id.
    pub(crate) rigid: std::collections::BTreeMap<u32, crate::rigid::Seen>,
    /// The glow and smoke following each hot lava bomb among them (`lay_rigid`).
    pub(crate) bomb_fx: std::collections::BTreeMap<u32, crate::fx::Handle>,
    /// Snow, ice and rock slabs in eighths near the player (`piles::slabs`, ADR 0189); laid-from (None: redo).
    pub(crate) slabs: Vec<crate::fx::FxGpu>,
    pub(crate) slabs_at: Option<glam::DVec3>,
    /// Inventory screen (ADR 0075): stack lifted (holder, slot, count), creative tab, search, scroll, shift.
    pub(crate) lifted: Option<(engine::items::Holder, u16, u16)>,
    /// Held right-button press with a stack lifted: slots passed, first pressed (2026-11-30: drag spreads).
    pub(crate) inv_drag: Option<(bool, Vec<(engine::items::Holder, u16)>)>,
    /// A shift press held in the inventory (Mouse Tweaks' shift-drag): the slot it last sent across.
    pub(crate) inv_sweep: Option<(engine::items::Holder, u16)>,
    /// The slot a stack was last lifted from and when, for a double-click's gather.
    pub(crate) lift_at: Option<(engine::items::Holder, u16, std::time::Instant)>,
    pub(crate) inv_tab: usize,
    pub(crate) inv_query: String,
    pub(crate) inv_scroll: usize,
    /// Creative's recipe viewer: its rows scrolled apart from the grid's (bugs/2026-11-25_20-03-16).
    /// On a screen's page: the first of its sections shown (`hud::screen`).
    pub(crate) dock_scroll: usize,
    /// The open chat's wheel turned short of a line, lines (a touchpad's pixel steps).
    pub(crate) chat_wheel: f64,
    pub(crate) shift: bool,
    /// Ctrl held: a text field's shortcuts (`textedit`)
    pub(crate) ctrl: bool,
    /// the focused text field's caret, selection and undo (bugs/2026-11-29_15-21-22)
    pub(crate) field: crate::textedit::Field,
    /// Crafting grid (ADR 0140): workbench in use, recipe viewer's item, cells the last Fill missed (drawn red).
    pub(crate) bench: Option<Block>,
    /// The furnace used (ADR 0141), while its window is open, as the server last sent it.
    pub(crate) furnace: Option<(Block, engine::furnace::Furnace)>,
    /// The furnace whose window was open last, as it was when it closed: whether a fire tool strikes at it (`play::strikes`).
    pub(crate) fire_seen: Option<(Block, engine::furnace::Furnace)>,
    /// The chest used (lane C), while its window is open: its slots as the server last sent them.
    pub(crate) chest: Option<(Block, Vec<engine::items::Slot>)>,
    /// The chests other players have open (`ToClient::Lids`).
    pub(crate) lids: Vec<Block>,
    /// How that holder does, as the server last said (`ToClient::Doing`).
    pub(crate) doing: Option<(Block, String, String)>,
    /// `chest` is a yard's store, opened by the block standing here (`ToClient::Opened`): none stands in its own cell.
    pub(crate) store: Option<glam::DVec3>,
    /// What is open is a chest or a workbench of a ship in flight (ADR 0639): the ship's body and the block, `store` in the body's cells.
    pub(crate) store_aboard: Option<(u32, u16)>,
    /// Where the ship this player walks about in goes, the seconds left, and when that was told (`ToClient::Voyage`).
    /// How fast the ship's time runs, and how many of those aboard lie in pods, follow it (`ToClient::Voyage`).
    pub(crate) voyage: Option<(u16, f32, Instant, f32, [u8; 2])>,
    /// The bodies that ship crosses between, and how much of the distance was behind it then, 0 to 1.
    pub(crate) crossed: ([u16; 2], f32),
    /// How far the camera behind the helm has risen over the ship for that way, 0 to 1 (`play::over_ship`).
    pub(crate) risen: f64,
    pub(crate) hull_told: std::cell::RefCell<crate::hullshade::Told>,
    /// The view of the space station while the ship docks there (`docking`).
    pub(crate) docking: crate::docking::Docking,
    /// The seat or bed of a ship in flight this player is in (`ToClient::Berth`), and how dark a sleeper's view is, 0 to 1.
    pub(crate) berth: Option<engine::voyage::Berth>,
    pub(crate) dozed: f32,
    /// The prospecting drill last used (ADR 0475): its cell, how it stands, what its hole found, and whether that is on the map.
    pub(crate) drill: Option<(Block, String, Option<engine::survey::Finding>, bool)>,
    /// The automatic switch set last and what the switches hold ([draft], `signals`).
    pub(crate) signals: crate::signals::Signals,
    pub(crate) signs: crate::signs::Signs,
    /// The key pressed last while a line was typed: only it repeats there.
    pub(crate) text_key: Option<winit::keyboard::KeyCode>,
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
    /// The recipes pinned to the screen (`pins`).
    pub(crate) pins: crate::pins::Pins,
    /// What came into the pack just now (`pickups`).
    pub(crate) pickups: crate::pickups::Pickups,
    pub(crate) unbuilt: crate::unbuilt::Unbuilt,
    /// When the light goes or comes next (`clock`).
    pub(crate) dusk: crate::clock::Kept,
    /// The name of the open chest as it is typed, and as it was then (`labels`).
    pub(crate) naming: Option<(String, String)>,
    /// The player's own to-do list (`notes`).
    pub(crate) notes: crate::notes::Notes,
    /// The pack's locked places (`locks`).
    pub(crate) locks: crate::locks::Locks,
    /// The favourites file's lines that name no item (an item renamed, or from a newer game), written back as read.
    pub(crate) favs_unknown: Vec<String>,
    /// The item list's search field has the keys (JEI's: a click on it; a click elsewhere, Enter or Esc let go).
    pub(crate) search_on: bool,
    /// The inventory's part under the pointer last frame, so the hover sound plays once as it comes on.
    pub(crate) inv_lit: Option<[f32; 4]>,
    /// When the heartbeat's loop began (hurt from whole), the red edge's beat timed from it; None while well.
    pub(crate) heart_from: Option<Instant>,
    /// The cells of the grid the last Fill found nothing for, and what goes there.
    pub(crate) lack: Vec<(usize, Option<u16>)>,
    /// Why the machine there took nothing at the last click, and when it was (`Game::refused`): its window's line for `REFUSED_S`.
    pub(crate) refused: Option<(Block, String, Instant)>,
    /// Units of water in the bucket (ADR 0020).
    pub(crate) bucket_water: u32,
    /// The live air where the player stands, as the server last sent it (W3); None on an older map.
    pub(crate) air: Option<engine::weather::Here>,
    /// The planet's air columns as the server sent them, and the clouds' map made from them (ADR 0076).
    pub(crate) sky: crate::weather::Sky,
    pub(crate) far_sky: crate::globe::FarSky,
    /// Rain and snow round the camera, lightning and thunder (ADR 0076).
    pub(crate) fall: crate::weather::Fall,
    /// The rocks between the worlds, as the last frame saw them.
    pub(crate) rocks: crate::rocks::Rocks,
    /// The clouds of a gas planet round the camera, their lightning and thunder.
    pub(crate) deep: crate::deep::Look,
    /// The flames on the burning cells nearest the camera (fire that spreads, ADR 0286).
    pub(crate) burning: crate::fx::Burning,
    /// Health and hunger as last told (ADR 0040), lowest health, when and from what each last fell, how dead.
    pub(crate) vitals: (u8, u8),
    pub(crate) health_min: u8,
    /// The breath as the server last sent it: 20 while breathing, less under water, buried or over the air.
    pub(crate) breath: u8,
    /// Core temperature as last sent, tenths of a degree C (ADR 0296); when `hud::core_level` last changed.
    pub(crate) core: (i16, Option<Instant>),
    /// Radiation as last sent (`ToClient::Radiation`): dose mSv, rate mSv/game hour, storm (on, seconds, when).
    pub(crate) rad: (f32, f32, Option<(bool, u32)>, Instant),
    pub(crate) flash: [(Instant, u8); 2],
    /// The clock when food was last eaten (bugs/2026-11-29_08-19-37).
    pub(crate) ate_at: f64,
    /// The clock when food was last eaten from the pack (`App::meal`).
    pub(crate) meal_at: f64,
    /// The crumbs of the food at the mouth, how many bites have shed them, and the slot it came from (`crumbs`).
    pub(crate) bitten: Option<(&'static str, u8, usize)>,
    /// The other players who eat: who, their crumbs, bites taken and since when (`App::munched`).
    pub(crate) munching: Vec<(u32, &'static str, u8, f64)>,
    pub(crate) dead: Option<String>,
    /// The mesh of the tiles that hold stored water, and how many of its quads the GPU has.
    pub(crate) water: water::WaterMesh,
    pub(crate) falls: crate::falls::Falls,
    /// The wind sea as the server last told it (ADR 0255).
    pub(crate) sea: water::Sea,
    pub(crate) wquad_n: u32,
    /// Whether the GPU's water mesh may hold a fluid nothing shows through.
    pub(crate) wquad_opaque: bool,
    /// The lamps near the camera (`gather_lamps`), the frame they were gathered at, and up to which change of the lights they were looked at.
    pub(crate) lamps: Vec<(u16, DVec3, [f32; 3])>,
    pub(crate) lamps_at: (u64, (u64, u64)),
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
    /// What the player chose to see over the world (F7, `overlays`).
    pub(crate) overlays: crate::overlays::Overlays,
    /// The clouds of the gas and heat overlays (ADR 0337): the cells last sent, whether their buffer needs rewriting, its vertices.
    pub(crate) gas_cells: Vec<engine::gas::Sent>,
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
    /// The lights seen from far and the machines' signal lights.
    pub(crate) glints: crate::glints::Glints,
    /// The fire of what burns its engines ([draft]).
    pub(crate) flames: crate::flame::Flames,
    pub(crate) ambience: crate::ambience::Ambience,
    /// What falls, drips, floats and twinkles round the eye.
    pub(crate) living: crate::living::Living,
    pub(crate) soarers: crate::looks::Soarers,
    /// Each near animal's neck turned after this player, eased (ADR 0269).
    pub(crate) watch: std::collections::HashMap<u32, (f32, glam::DVec3)>,
    /// Each drawn figure's body heading and body frame, by player; it turns round to the look (`watch::follow`).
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
    /// Title line under the name: why a join was refused or failed (bugs/2026-11-30_18-48-24-crash).
    pub(crate) title_note: Option<String>,
    /// The chat (ADR 0023): its lines with when they came, and the line being typed (T, or / for a command).
    pub(crate) chat: Vec<(Instant, String, bool)>,
    /// The cards of what just happened (`notices`).
    pub(crate) notices: crate::notices::Notices,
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
    /// The tries the joins before this run counted for (`rejoin=`, `reconnect::REJOIN` each).
    pub(crate) rejoin_used: usize,
    /// The first-hour hint showing (tips.rs): its trigger and since when.
    pub(crate) tip: Option<(usize, Instant)>,
    /// Server clock (/timewarp): time and warp at its last `You`, and when; the sky's clock eases onto it at the warp.
    pub(crate) clock: Option<(f64, f64, Instant)>,
    /// F3 overlay: last frames' times, last GPU time, RAM and VRAM now and then, what the last frame drew.
    pub(crate) f3: bool,
    /// F3 shows all its numbers, not the few (`play::brief`).
    pub(crate) f3_all: bool,
    pub(crate) recent: VecDeque<f32>,
    /// The places the player marked and the file they are kept in (beside the save; none without one).
    pub(crate) waypoints: Vec<nav::Waypoint>,
    pub(crate) waypoint_file: Option<String>,
    /// Where the server last said home is: its waypoint, once made, is the player's to hide or delete (`nav::home_moved`).
    pub(crate) home: Option<(usize, glam::DVec3)>,
    /// The game's own marks for this player (Death, a rare find), as the server last sent it (`nav::game_marks`).
    pub(crate) marks: Vec<nav::Waypoint>,
    /// The rare find that lies somewhere, as told last; its mark is one of `marks`.
    pub(crate) find: Option<engine::finds::Told>,
    /// The players' pings (pings.rs), whether the key was pressed since the last frame, and whether another's was explained.
    pub(crate) pings: Vec<crate::pings::Ping>,
    pub(crate) ping_due: bool,
    pub(crate) ping_told: bool,
    /// The book's own state (book.rs): every entry, whatever the server says (draft ADR journal-open).
    pub(crate) book: crate::book::Book,
    /// The guides and the one open (ADR 0239, guide.rs).
    pub(crate) guide: crate::guide::State,
    /// The globe map (M, ADR 0077).
    pub(crate) globe: crate::globe::State,
    /// The map's Factory view (ADR 0592, factory.rs).
    pub(crate) factory: crate::factory::State,
    /// What the chests hold and where an item lies (`stores`).
    pub(crate) stores: crate::stores::State,
    /// What the player did in this world, as last told, and when it was asked for (`tally`).
    pub(crate) tally: Option<engine::tally::Tally>,
    /// The world's own rules (`rules`).
    pub(crate) rules: engine::rules::Rules,
    pub(crate) tally_asked: Option<std::time::Instant>,
    /// The alarms from the factories ([draft], alarms.rs).
    pub(crate) alarms: crate::alarms::State,
    /// What the settings' search holds (bugs/2026-11-11_13-13-42); a new page starts it empty.
    pub(crate) key_query: String,
    /// The rows it found, kept until it changes: a key just rebound stays where it stands.
    pub(crate) found_rows: Vec<crate::settings::Row>,
    /// When the open menu page came up, and the row lit and since when: the menu's short motion.
    pub(crate) menu_since: Instant,
    pub(crate) lit: (Option<usize>, Instant),
    /// Play: the local server's last ticks, when each was seen and how long it took (ms), for F3's graph.
    pub(crate) ticks: VecDeque<(Instant, f32)>,
    pub(crate) gpu_last: f64,
    /// The same with the rays' structures built before it: all of the card's last frame.
    pub(crate) gpu_all: f64,
    /// The Dynamic resolution setting's scale.
    pub(crate) dynamic: crate::upscale::Dynamic,
    /// ADR 0025: frame of each timestamp slot, last frame's GPU end (ticks) and CPU stretches.
    pub(crate) ts_frames: [u64; TS_RING],
    pub(crate) gpu_end: Option<(u64, u64)>,
    /// The sun's shadows kept between frames.
    pub(crate) sun_keep: crate::sunkeep::SunKeep,
    pub(crate) seg_prev: [f64; CPU_STAGES.len()],
    /// Streamer's job time and count when loading finished; later jobs are remeshes and new chunks (ADR 0025, E).
    pub(crate) jobs_at_load: (f64, u64),
    pub(crate) mem: (f64, f64),
    pub(crate) drawn: Drawn,
    /// F9 grabs the frame first; Enter writes the form to bugs/ on a thread, reporting how.
    pub(crate) bug_grab: bool,
    pub(crate) bug: Option<String>,
    /// What the open report is about: a row of `report::ABOUT`.
    pub(crate) bug_about: usize,
    pub(crate) bug_shot: Option<image::RgbaImage>,
    pub(crate) bug_said: (std::sync::mpsc::Sender<String>, std::sync::mpsc::Receiver<String>),
    /// When the state was last noted for a crash's report (`engine::crash::note`), seconds since `start`.
    pub(crate) crash_noted: f64,
    /// Frame heartbeat (ADR 0467): `watchdog=` seconds late (5 default, 0 off) writes bugs/<UTC time>-freeze/freeze.md.
    pub(crate) beat: Option<engine::watchdog::Beat>,
    /// `freeze=s`: the frame thread sleeps s seconds once, 3 s in, to see the watchdog's report written.
    pub(crate) freeze: f64,
    /// lines=stdin: lines another program writes (the Studio's "Try in game"), run as if typed into chat.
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
    /// The start-up splash (`hud::splash`, `splash=1`): Some(None) until its first frame, then when it began.
    pub(crate) splash: Option<Option<Instant>>,
    /// The zoom is on; the window has the keyboard; when the frame cap lets the next frame start.
    pub(crate) zoomed: bool,
    /// Telescope (bugs/2026-11-30_19-20-07): looking through it (place held in hand), its zoom (`play::glass_step`).
    pub(crate) looking: bool,
    pub(crate) glass: f64,
    /// The dev telescope while it is up (`play::Scope`), and the watch point last sent for it (`ToServer::Watch`).
    pub(crate) scope: Option<crate::play::Scope>,
    /// The star telescope looked through ([draft], `telescope::Mount`).
    pub(crate) mount: Option<crate::telescope::Mount>,
    /// The camera drone this player flies ([draft], `drone`), and the others near the view by their docks.
    pub(crate) drone: Option<crate::drone::View>,
    /// The player drone this player works through ([draft], `avatar`).
    pub(crate) avatar: Option<crate::avatar::Worn>,
    /// The rovers near, the one driven and the one looked at (ADR 0627, `rovers`).
    pub(crate) rovers: crate::rovers::Rovers,
    /// What lives under Europa's ice.
    pub(crate) ocean: crate::ocean::Ocean,
    pub(crate) drones: std::collections::BTreeMap<(u16, u8, i32, i32, i32), crate::drone::Near>,
    pub(crate) watch_sent: Option<DVec3>,
    /// The dev laser's and heat gun's powers and beam (`devtools`).
    pub(crate) dev: crate::devtools::Dev,
    /// Sprint pressed once (the Sprint setting's "press once"): on until the walk ahead stops (`play::sprinting`).
    pub(crate) sprint_latch: bool,
    /// Walking on by itself, and crouched by one press.
    pub(crate) strides: crate::strides::Strides,
    pub(crate) keys_shown: crate::modes::Keys,
    pub(crate) focused: bool,
    /// Sound (docs/design/sound.md), and the metres walked since the last footstep.
    pub(crate) audio: audio::Audio,
    pub(crate) walked: f64,
    /// When a footstep last sounded, seconds of the run (`ambience::STEP_GAP_S`).
    pub(crate) stepped: f64,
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
    /// Title menu's saves as last listed, and the arguments the game restarts with on close (world picked or title).
    pub(crate) worlds: Vec<String>,
    pub(crate) next: Option<Vec<String>>,
    /// The window of the session before, taken over at the start (ADR 0073).
    pub(crate) carried: Option<std::sync::Arc<winit::window::Window>>,
    /// The graphics being made beside the window (`boot::Making`); `gpu` comes of it.
    pub(crate) making: Option<crate::boot::Making>,
    /// The most chunks the loading screen saw missing, its bar's whole, and the fill it has shown (ADR 0073).
    pub(crate) load_peak: (u32, f32),
    /// New world's bake or server map on a worker, before the game restarts with `next` (title draws its bar).
    pub(crate) loading: Option<menu::Loading>,
    /// The title's pre-bake of the seed the New World page offers (`menu::Prebake`), stopped when this app goes.
    pub(crate) prebake: Option<menu::Prebake>,
    /// Planet size a pre-bake was last tried for: one try per size (a failing child is not retried each frame).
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
