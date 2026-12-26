# Effects and Sound

Particle effects, model states, sound rows, our own mixer, sound bases and chains, cave reverb, the Studio's
Sounds and Effects pages and sound import. What holds today. Numbers in brackets are the ADRs
(`archive/NNNN-*.md`) a decision came from; INDEX.md lists every number.

## The developer's calls
- Sounds come "both from the start": made in code and from recordings dropped in [0032].
- Blocks take time to dig in survival, as in Minecraft (hardness and tool, cracks while dug, creative instant);
  the effects' break burst is one look, cubes of the block's texels, with no second candidate [0031; built
  by 0034, see survival docs].
- Only the developer's own sounds, CC0, CC BY and Pixabay's sound effects (the Pixabay Content License) may
  come in as recordings [0066, 0446].
- The game is not planned for public release. Before any public release every CC BY row must be shown on a
  credits screen (author, title, source, licence) and a release check must refuse to ship without it [0066].
- Music plays at the title in place of wind (a loop may hold notes; a fourth bus and slider, Music) [0032].
- The game reads `data/sounds.toml` from disk at start when the file is there and parses, so a save made after
  the build is heard (the overseer's decision in 0048's review) [0048].

## Particle effects (`crates/client/src/fx.rs`, `data/effects.toml`)
- One system for every short-lived thing: debris, puffs, droplets, small motions. Rows from `data/effects.toml`
  (each field documented there, checked by `fx::parse` and a test). Built-in rows the code plays: `break`,
  `place`, `grow`, `spray`, `splash`, `chip` [0031, 0050].
- Pool: a fixed `CAP` of 1,024 / 4,096 / 16,384 by the Particles setting (few / normal / many), followed live
  in `run=play`. A full pool replaces the particle nearest its end among the next 32 from a moving cursor. A row
  of one plays one at every scale. At most 32 cell events a frame play; past them a break still drops what lies
  on its cell (`fall_through`). No allocation per frame [0031].
- Motion is in the body's frame, relative to its centre, under its own pull towards the centre, with drag. The
  floor is the top of the first solid block in the 8 under the particle's column (8 m with 1 m blocks); with none
  found the lookup goes on from where it stopped. On leaving its column a particle looks up the new one (one
  terrain height a crossing) or bounces off it if that cell is solid. A cell broken under resting debris drops it
  to the floor below. Debris collides only with the floor of its column and the side of the next, not overhangs or
  the player [0031].
- Draw: its own pass after the G-buffer's, one instance of 36 vertices per particle (debris a turning cube of the
  block's texels, a square a billboard, `block` the whole cell from the grid's corners), lit per fragment, never
  in the TLAS: particles cast no shadow. Particles are opaque in the G-buffer (smoke is grey squares, not haze;
  a blended pass would be a choice of its own). GPU stage `fx` and frame-thread stage `fx` [0031, 0050].
- Breaks come from deltas: `fx::changed` plays one `break` per solid-to-air change and one `place` per air-to-solid,
  whether one's own prediction, the server's answer or another player's edit. Debris size: `break` 0.1-0.18 m,
  `place` 0.04-0.07 m at 1 m blocks (16 texels to a block) [0031].
- The placed block grows: a `grow` particle draws the block from 0.05 of its size up; the real mesh waits
  `GROW_S` = 0.1 s and the grow ends when the mesh shows it, the cell changes again, or its 2 s particle ends. A
  click counts as shown at once, so `click_to_change_ms_max` measures a dig's remesh, not a place's [0031].
- Tweens and tracks (`fx::Tween`, `fx::Track`: linear, in, out, in-out, pulse, spring, shake): the block in hand
  dips on use (0.18 s) and bobs with the steps (one pulse per footstep count, `BOB` is `STEP_M` long, `walked`
  reset at each footstep) [0031].
- The water's droplets are `spray` particles that splash where they land; `water.rs` keeps only where they start
  [0031]. (also sky-weather-and-water.md)
- When effects play: `run=play`, `run=fx`, or any run with `fx=1`. Off, the pool is empty and nothing is drawn,
  so other runs and the reference views are unchanged [0031].
- Cracks and dig chips go through `Fx`; a run with effects off shows no dig progress [0031, see 0034]. (also
  mining-and-digging.md)
- `run=fx` is the benchmark: bursts of `break` 2-14 m ahead until `fx_n` (default 4,096) are alive; `fx_cap=` sets
  the pool; `fxedit=t:di:dj:dl:block,...` scripts edits at times for filmstrips (`air` to dig; entries in any
  order). It is in `tests/perf/baseline.json`, the full gate and the benchmark's small series [0031].
- Budget stated: frame thread `fx` proposed 0.05 ms (measured 0.06 ms p50, accepted as a shortcut; levers: step
  on a worker with a double buffer, or move the motion to the GPU); GPU `fx` 0.15 ms at 4,096 live, which 1 m
  blocks reach (levers none taken: one sun visibility per particle, fewer debris a block, a lower cap at
  "normal") [0031].

### Rows grown by 0050
- New optional row fields: `rate`, `start` ring (`radius`) / cone (`angle`, `dir`) / box (`box`), `gradient`
  (palette names via `fx::PALETTE`), `size_curve`, `bright_curve`, `noise = { strength, scale, speed }` (smooth
  value noise), `rise`, `spread` (a steady push each particle keeps), `glow`, look `model` and `texture`, `face`
  camera / flight / tumble; `count` is optional; `[[group]] name, rows`. Also `colour`, `then` [0050, 0051].
- Looks: a texture look is the top face of a named block (painted or its pattern) from the buffer the terrain
  reads; no new buffer. A model look is drawn by the models' own draw (one more instance list) [0050].
- GPU particle stays 32 bytes: `info` bits 16-17 the face, 18 the texture, 24-31 glow x 32; a flight square's `a`
  is its direction (3 x 10 bits) and `angle` its streak (a 30th of a second's flight); a tumbling square is the
  debris cube a tenth as thick; a camera-facing square turns by its `angle`. A model-look particle is turned
  with `(t, up, s)`, never mirrored [0050].
- The pool owns its `Set` (rows, groups). API: `Fx::start(name, at) -> Option<Handle>`, `moved`, `stop`,
  `restart`, `play_named`, `Fx::show`, `Fx::swap`. Lasting rows emit `rate x scale x dt` a step (a fraction
  carried). `start` keeps an emitter for a count-only row too, so `restart` bursts it again [0050].
- Glow: emission per particle plus one lamp per lasting effect that glows, through the lamp list (its rows' glows
  added, mean gradient colour x glow x 0.25, flickering by the noise when the row has noise), added to the
  frame's lamps after the world's (`cap_lamps` keeps the nearest). Only lasting effects give a lamp; a burst
  lights nothing round it [0050].
- Live reload: `Fx::watch` puts `data/effects.toml` on a `gpu::watch` thread; the frame thread swaps the set at
  its next `step`; living particles and lasting effects keep their rows by name; a refused file, or one without a
  row the code plays (break, place, grow, spray, splash, chip), is named on stderr and the old rows stay
  [0050, 0134].
- `fxplay=name[:n]` starts n lasting copies on the ground ahead (a fan). `effect <name>` / `effect -` in the
  view protocol shows a row or group on the stand cell [0050, 0051].
- Draft rows (`data/drafts.txt`): `flames`, `embers`, `smoke`, group `fire`; `sparks`, `steam`, `dust`, `drip`,
  `glint`, `leaves` (look model `leaf`, `data/models/leaf.toml`) [0050].
- Cost stated: fifty fires (2,671 particles, 50 lamps) spend 0.19 ms of the frame thread, mostly the noise.
  shortcut: at hundreds of fires sample the noise at half rate or step on a worker [0050].

## Model states (`crates/engine/src/models.rs`, `crates/client/src/models.rs`)
- `Life { states, events }`, `State { name, clip, effects: [{effect, point}], sound, light: {point, colour,
  strength} }`, `Event { t, sound, effect, point }`. A model file gains `[[state]]` tables and timed clip events.
  The life is read from the model file into a separate `Life` (`parse_life(file, text, palette, effect?,
  sound?)`); `Model::parse` takes the `state` and `event` keys out before its strict read; `write_life` puts them
  back. **The Studio must save a model through `write_life(&model, &life)`** or it loses its states and events
  [0050].
- `parse_life` refuses by file and reason: a state or event naming no clip, point, effect or sound, a light
  colour not in the palette, an event outside its clip or with nothing to play. A state's effects and sounds are
  checked against the files in use (`effects=`, `sound_dir=`), not `data/`'s [0050].
- `events_between(clip, events, t0, t1)`: each event once a pass of a loop (at t, t + length, ...), once in all
  otherwise. `Model::point_at(poses, name)` [0050].
- Client: `model=name@state` and `Models::set_state(cell, state)` put a model into a state: its clip plays from 0,
  its lasting effects start at their points and follow the parts (`Fx::moved` each frame), its looping sound is
  held (`Audio::hold`) at the nearest one's loudness by its reach, its light is a lamp at its point, its clip's
  events play once a pass. A state no longer asked for stops its effects (their particles live out). A clip
  with events and no state (`model=boar:walk`) fires its events as a state "" [0050].
- A reload while a state plays stops that state's effects and starts them again from the new file (the clip's
  time kept); with no models left, every state stops and its sound is let go [0050].
- The draft furnace: points `chimney` and `door`, state `working` (clip `work`, fire at `flame`, smoke at
  `chimney`, `furnace.burn`, a `lamp` light of 0.7), events at t = 2.0 (door shut): `furnace.clank` and `sparks`
  at the door [0050].
- Placed blocks are put into a state by code; no game rule does it yet (machines will) [0050].
- shortcut: a state's looping sound has no direction (a bus-wide loop at the nearest one's loudness); pan it when
  the mixer holds a loop at a place [0050].

## Sound: rows and our own mixer (`crates/client/src/audio.rs`)
- Our own mixer on `cpal` (the sound card only), not `kira` or `rodio`: the same `Mixer::mix` runs on the card's
  thread and in tests, so loudness, place, voice cap and end silence are tested by number [0032].
- Pieces: `data/sounds.toml` rows, `render` (layers of filtered noise and tones with a fade), recordings by name
  from `data/sounds/` (`hound`, WAV only), `Mixer::mix`, and `Audio`, the game's side, which works out what the
  head hears and sends the mixer a message. The voice cap is 32 [0032].
- Every take is made when the card opens, on the card's own thread; the frame thread sends messages only [0032].
- A block names its material's sound (`sound` in `data/blocks.toml`, stone when none); a test
  (`every_block_has_its_sounds`) holds every block to having `dig.`, `place.` and `step.` rows. A new block,
  machine or creature gets sound by naming rows; a recording replaces a row without code [0032, 0054].
  (also items-and-crafting.md)
- Sounds start from cell events: the player's own dig or place from the first cell it changes (`edit::changes`),
  another player's from the server's delta through `fx::server_edit`, which reads a cell's old block only with
  effects on or for the three cells of a batch that are heard. A hammer's sound is the first changed cell's block.
  Steps, landings and the menu keep their own call sites [0031, 0032].
- Off-screen runs open no card (`sound=1` does) and only count what would have played, so no benchmark or view
  moves [0032].
- Placement: a sound has a place against the head (pan, the far ear late, quieter with distance and gone at the
  row's reach, duller behind; the head's frame is the player's right, up and ahead on the planet) [0032, 0054].
- Music at the title in place of wind; takes never repeat and vary more; footsteps of heel and toe; a thump by
  the metres fallen. Rows are refused by `parse` for a loop whose steady layer with a delay writes past its
  buffer, or a loop shorter than a sample [0032].
- A card that is lost ends its thread and is tried again every two seconds [0032].
- `sound =` in `data/blocks.toml` changes the blocks' hash [0032]. (also multiplayer-saves-and-data.md)
- Latency stated: the 20 ms of `fundamentals.md` is not met on the dev PC's card (44 ms at worst, wireless
  headset, shared system mixer; the message waits at most one 10 ms buffer). Ways down: the system's low-delay
  shared mode, or exclusive mode as a setting. Mixer's longest call measured 63 us per 10 ms buffer [0032].
- shortcuts in the code: a sound's place is fixed against the head when it starts (moving sources need an update
  message); WAV only; a card that does not take floats stays silent [0032].

## The mix: what turns what down (`crates/client/src/audio.rs`, `tools/soundcheck`) (ADR 0677)
2026-12-24 [draft]. Asked by the developer (sounds that fit together, big moments that stand out); the numbers are
Claude's, measured, and not yet judged by ear.
- **Measured first.** `tools/soundcheck` plays scenes through the game's own mixer and says how loud each row is (LUFS)
  and how far it stands over the rest in its best band. Found: a boiler that burst raised the factory's loudness by 1 dB;
  a wreck 40 m off lay 13 dB under what drowned it; Europa's deep one 6 dB under the water; quakes and eruptions, nearly
  all under 150 Hz, pressed the sum 3 dB into the last stage and were nothing on a small speaker; one hum covered the machines.
- **Four numbers in a row of `sounds.toml`.** `mix` (dB): its place among the others, apart from `gain`, so a sound
  judged by ear keeps its samples. `near`: metres at which it is half as loud, 4 as before; huge things carry. `duck`
  (dB): how far it turns the world and the music down while it is loud, by its loudness at the ear, so far off hardly. What
  ducks is never ducked: 1 marks what must be heard through (the count, being hurt). `polish`: a chain for recordings.
  The interface is never ducked. The digs and places, the developer's picks, are left alone.
- **At most 6 of a row at once** (`ALIKE`): a hall of hammers is no wall of sound and leaves voices for an alarm.
- **The last stage holds the whole sum under 0.8** by a gain that closes in a millisecond and opens in 0.3 s; `tanh` only
  bends what slips past. Before, `tanh` over everything coloured every loud moment.
- **New rows:** `ship.ignite` as the engines catch, three seconds before lift-off; `ship.crash` for a ship that breaks (was
  the boiler's burst); a strike of lightning within 500 m also cracks (`thunder.near`: four takes of two recorded strikes, cut by
  `tools/cut-thunder.py`; the developer asked for real recordings after takes worked out in code; loudness by distance, `close_strike`). The engine's roar falls off
  slower with distance than the shake it gives the view.
- **A gas planet's deep layers** (2026-12-24, Claude's, unheard): each layer's `looks` has its own sound, which comes on with it as the last
  one goes; the sea churns on under all of them, half as loud, and the wind sinks to a fifth as the
  first layer comes on (client `deep::depths`).
- shortcut: the duck looks at a voice every 480 frames, so it closes a hundredth of a second late.

### A machine is heard for what it does, and from where it stands (ADR 0704, 2026-12-26)
Twenty-nine kinds of machine worked in silence, reactors, turbines and the quarry among them, and some forty more shared one
hum in the middle of the head. Now each kind of work has its own voice (`docs/design/sound.md`, Machines): 17 rows, loops
laid from CC0 recordings by `tools/machine-sounds.py`; code-made ones stand in where a file is missing.
A held row has a side (`Msg::Hold`'s `side`, `Audio::hold_from`): the mean way to the machines of its kind weighed by
loudness squared, so it goes to the middle inside a hall. Its loudness is the root of the sum of squares, at most twice the
nearest one's (6 dB): "to feel an impact of huge factories" without a wall of noise. At most `LOOPS` 8 kinds at once, since a
held row never gives its voice up and the mixer has 32.
Alternatives rejected: a loop for each machine (hundreds of voices); more hums made in code (the developer prefers recordings).
Open: heard only by numbers (`tools/soundcheck`: -32 to -39 LUFS near one, as the table wants); the voices are for the
developer's ears. A loop's pace does not follow the machine's.

## Sound bases and chains (`crates/client/src/audio/chain.rs`)
- A row has `layer` or `from` (bases by row name, else `data/sounds/base/<name>.wav`), and either may carry
  `chain` and `spread`. Steps are tables named by their key (`{ lowpass = 1200, q = 0.7 }`), checked against
  `STEPS` (name, default, range), which the Studio's sliders also read. Spread:
  `spread = { pitch = 1.5, reverb = { mix = 0.1 } }` (a step's name gives its first number; a table under it any
  number by name); dotted keys read as the same table [0048].
- Steps: pitch (resample, then back to length by WSOLA), speed (WSOLA: 30 ms grains, half overlap, +-5 ms
  search), stretch (tape-like resample), RBJ biquads, reverb (four damped combs and two all-passes after
  Freeverb, sized by time to fall 60 dB, 0.3 to 4 s), echo (feedback delay until a thousandth), drive (tanh),
  tremolo, vibrato (a swinging delay sized so the pitch peaks at the depth), fade, trim (1 ms fades at cuts), reverse, gain, crush [0048].
- `parse` refuses, naming the row: both or neither of `layer`/`from`, an unknown step or number, a number out of
  range, a spread on a step not in the chain, trim or fade in a loop, a row made from itself directly or through
  others [0048].
- Take k uses take k (mod its count) of each base. The mix of bases is set to the row's gain; after the chain a
  take is only ever lowered to it. A loop's chain runs over three laps and keeps the middle one, its tail faded
  into its head. Each take draws its spread from a seed of the row's name and take, so a rebuild gives the same
  takes. Rows with no `from` and no `chain` go through `render` as before (a test holds their samples to a hash)
  [0048].
- A chain step may carry `on = false` (absent: on): the game leaves it out and the row sounds as without it (its
  spread draws nothing); the Studio reads and writes it [0048].
- `Bank::build(rows, dir, old)` makes rows after their bases and keeps the takes of any row whose key (the row,
  its bases' keys, its recordings' file times) is unchanged [0048].
- Live reload: the card's thread looks at `data/sounds.toml` and every file under `data/sounds/` twice a second;
  on a change it parses and builds there (`reload`), refusing by name a file that does not parse, a row that
  cannot be made, or a row that is gone; the old sounds stay. A good bank goes to the game's side, which takes it
  in `hold` (every frame) and in `play`, and sends it to the mixer in order with its plays. One-shots keep their
  old takes; a held row whose take changed gets a new voice easing in while the old eases out. The card's thread
  keeps the last two banks. At start the game reads `data/sounds.toml` from disk when present and parsing
  (`audio::start_rows`), the compiled-in rows when missing, and the compiled-in rows with the file named on
  stderr when it does not parse; the files' times are taken before the rows are read [0048, 0134].
- A row the bank lacks (a model's event or state naming one) is named once on stderr and skipped, debug and
  release alike [0048].
- Public for the Studio: `audio::render_row(bank, r, skip) -> Result<Vec<Vec<f32>>, String>` (every take at
  `RATE`; `skip` a step switched off, the others drawing the same numbers), `Audio::audition(samples, bus,
  distance, reach, dull)`, `Bank::build`, `audio::reload`, `audio::chain::{STEPS, Step, Spread, apply}` and each
  step's function [0048].
- Shipped: bases `base.thud` ... `base.scrape` (14 rows), `furnace.burn` (a loop) and `furnace.clank`; listed in
  `data/drafts.txt` as `data/sounds.toml#<row>` (a file path, `#`, a row's name) [0048].
- `sounds=1` reports per row `from`, `chain`, `ms` and `recordings` (a row's own files), and `load_ms`;
  `made_in_code` is false for a row that has a recording [0048, 0066].
- Cost: whole bank at the card's opening about 750 ms (`music.menu` alone 515 ms); `furnace.clank` 100 ms.
  shortcuts: a take is cut at a minute unfaded; with all 32 voices busy a reload swaps a held row's take in
  place (it may click). `pitch` and `speed` are the costly steps (if the Studio feels slow, search a decimated signal
  first) [0048].

## Cave reverb (`crates/client/src/audio.rs`)
- `room(solid, ear) -> (wet, size)`: 14 rays (the frame's six ways and eight corners) from the head, standing on
  the body's up (not the look), each out to the face of a cube 24 m from the head (a corner ray sqrt 3 times as
  far), 1 m steps, measured every 250 ms on the frame thread. The share that meet a solid cell (the block's
  `solid`; a row's `soft = true` (leaves, shrub, reed) is no wall) under half (a field: only the ground's five)
  gives no reverb; all full. `size` is the mean distance of the sideways and upward hits [0054].
- `Reverb`: the Freeverb shape of `chain::reverb` run sample by sample, each ear's 23 samples longer; rings 0.4 s
  (a burrow) to 3 s (a 24 m hall); at most half as loud as the sound; only the World and Steps buses feed it (the
  interface and music are in the head). Its share and feedback ease (no click); fully out it is not run and its
  buffers are cleared; a 1e-20 floor on the comb input stops denormals [0054].
- `Msg::Room { wet, size }`; `Audio::listen` (each frame in `frame/hear.rs`, measures every 250 ms, sends on a change
  of 0.02 or 1 m); `"room":{"wet","size","us_max"}` in every run's `audio` JSON. No rays without a card (an
  off-screen run measures with `sound=1`) or more than 24 m over the build headroom (`Body::over_top`): there the
  place is the open [0054].
- The reverb is one for all sounds: a sound in a cave heard from outside rings by the listener's place, not its
  own [0054].
- Cost stated: one `room` at worst about 0.17 ms every 250 ms on the frame thread. shortcuts: rays treat water as
  air and cactus and coral as walls; move `room()` to a worker if `us_max` ever shows in the frame budget [0054].
- Open: sound behind a wall duller and quieter (one ray per voice), water, machines, weather, voice, subtitles,
  output device and speakers settings [0032, 0054].

## The land's sounds answer the world (`crates/client/src/ambience.rs`)

### Birds, crickets, gusts, shelter, steps by speed and on snow [0268, 2026-11-28]
Birds call at random (an exponential wait) from 10 to 30 m round the head and 2 to 8 m up, the row `bird`
(8 takes), at `0.2 x (light + 6 light (1 - light))` a second, so the twilight's half light sings most, times
ramps for warmth (0 to 8 C), dryness (rain 0.3 to 4 mm/h stills them), the air, the open (1 - the cave
reverb's share) and `life`: the share of growing ground (grass, plants) under the feet, felt once a second and
followed over about half a minute. The held row `crickets` (two tones through 30 Hz and 1.5 Hz tremolos) plays
at night (light under 0.1 to 0.5) from 10 to 18 C, by the same dryness, life, air and open. The wind gusts
(three slow sines, depth wind / 12 m/s, at most a half) and a closed place keeps three quarters of it out. A
footstep's gain follows the body's speed (`0.55 + 0.45 speed / 4.3`, 0.5 to 1.35); on lying snow it plays
`step.snow`. No new wire, no server: all from what the client already has (the sky's cell, the cave reverb).
Open: birds by biome and species (one song everywhere for now); insects by day; rain on leaves or a roof.

### Each place has its own sounds, through the ground where there is no air (ADR 0624, 2026-12-23)
The developer said yes to "sounds of each place: birds in the morning, crickets at night, dripping caves, creaking ice on
the moons". Birds sing `light + 9.6 light (1 - light)` in growing light and `light + 3.2 light (1 - light)` in fading light
(times 0.2 a second, as 0268's other ramps). New rows, all made in code: `owl`, `ice.creak`, `ice.crack`, `rock.settle`,
`cave.stone`, and the held `wind.thin`, `wind.deep`, `suit.air`. Ice is a cell of `ambience::near` by the block's name.
With under 0.05 of the air left ice and rock play as `touch` (dull, half as loud), 4 to 20 m off, only on the ground
and not aboard a ship. Rates, levels and the pressures that choose a wind are in `ambience.rs`.
Replaces: 0268's one twilight chorus, the same at dawn and dusk.
Open: heard by nobody yet; frogs and the calls of new birds belong to the animals that make them.

## The worlds' music (`crates/client/src/audio/music.rs`, `data/music.toml`)

### Every world has its own track, a score the game plays itself (ADR 0623, 2026-12-23)
The developer asked for "a calm track per planet". A track is a row of `data/music.toml` (key, chords, two tunes, voices,
room); the game makes a piece of it on a worker thread from a seed: stereo, 24 kHz, 100 to 180 s, 3 to 9 minutes of
quiet between, `LOUD` 0.06 weighed over 150 Hz, `GAIN` 0.6 on the Music bus. The file is read again for every piece.
A world finds its track by name in `worlds`; a moon without one borrows its planet's in its own key; the rest play the
row with `other`; over a quarter of a radius up plays the row with `space`. The first arrival at a place in a session
calls its track in 20 to 45 s.
Alternatives rejected: recordings under a free licence (eleven of them would need a compressed format and a decoder, a
credits line each, and would be the same every time); the one random tune for every world of before (2026-11-28).
Open: nobody has heard it yet but by numbers; the tunes and how loud are for the developer's ears.

## Weather sounds (`crates/client/src/audio.rs`, `data/sounds.toml`)

### Weather textures: moving air, scattered drops, and a wide held loop [0380, 2026-12-06]
The held rows `wind`, `rain` and `rain.in` are textures rather than bands of noise with a tremolo: `wave =
"air"` is white noise through a two-pole rumble and three RBJ band-passes whose centres wander with the gust,
under four whole-cycle slow gust swings near alike in strength, shaped to fall deeper at the lulls, a fast flutter and a thin whistle
that opens in the strongest; `wave = "drops"` scatters a decaying ring and a tick of noise at random times,
pitches and strengths, the field thickening and thinning with the gust (`q` is how tonal its ring is against
its tick). A texture is a loop, has no delay, and
takes `rate` events a second (air 0.01..10, drops 1..1500), `depth` 0..1, `wander` 0..4 octaves (air), `vary`
0..3 octaves (drops); a drop field's `decay` is its longest ring, 0.001..1 s. `parse` refuses a texture that is
not a loop, one with a delay, a texture number on another wave, and the reverse. `wind` is 24 s and its three
air layers are drawn with whole turns a loop, so its gust pattern goes round without a seam; `rain` is 24 s of
a near patter, a far wash and hard ticks; `rain.in` is a lower field, low-passed, with a few long drips. The
loop of a row with a chain is closed by a straight crossfade (its two ends are the same sound a lap apart; by
equal power each round began 3 dB louder).

A loop of layers may have `width` 0..1 (0): the row is rendered twice, the second take from another salt, and
the mixer keeps the left take in the left ear and blends the right take into the right one as `width` grows
(right = (left (1 - width) + right take width) / sqrt((1 - width)² + width²), so the ears part in a linear
crossfade without a dip in loudness), so the weather stands around the head rather than in it. A recording
dropped in for a wide row has one side: it plays the same in both ears.
`wind` is 0.85 wide, `rain` 0.9, `rain.in` 0.6. A row made `from` bases, or not a loop, may not be wide (there
is no second take to make).

Measured 2026-12-07, after the first version was found to hiss and to heave (the left side; old row, first
version, now). Wind: energy over 1 kHz 9, 49, 7 %; the share of its gusts' swing in one steady cycle 92, 67,
34 %; half-second loudness swings 8.5, 14.3, 10.4 dB; rms 0.29, 0.26, 0.26. Rain: swings 0.7, 3.5, 1.3 dB.
`rain.in`: energy over 1 kHz by the test's filter 5, 23, 7 %; rms 0.072, 0.051, 0.072. The old wind was one take in both
ears whose colour barely moved and the old rain a 4 s band whose centroid did not. Bank load (2026-12-06) 1485 ms (music
589 ms; wind 67, rain 79 and rain.in 36 ms a side, and a wide row is made twice), about 26 MB of samples for
the three weather loops. Replaces the sound design of 0032's "wind that grows with height and speed" only
(its gain law `audio::wind` and 0268's gusts and shelter stay), and removes `base.wind.*`; `rain` and
`rain.in` had been a 4 s band of noise. Open: rain by surface (leaves, stone, water) and by rate as rows that
crossfade, wind under a roof (its dullness is still only the underwater one), and recordings where the
developer drops them in.

### A breeze most of the time, the recorded wind in high wind [0423, 2026-12-09]
The developer, on hearing the recorded wind (`data/sounds/wind*.wav`, CC0, kyles' Swiss Alps): fine, but too
intense for every moment. `audio::wind_mix` splits the wind's level (`audio::wind`: height, speed, the
weather's wind, gusts, shelter) between two held rows: `breeze`, the code-made air of 0380 (the old `wind`
row's layers), alone up to 0.3; `wind`, the recording, alone from 0.6; between, by equal power. Standing in a
light wind is about 0.07, a fast flight 0.25, a 30 m/s storm 0.7. Rejected: one row turned down (the recording
stays harsh when quiet); a calmer recording for the breeze (not tried yet; the code-made air is the one already tuned).

## Recordings in the game (`data/sounds/`)

### Fifty-four Pixabay recordings cut into the rows [0446, 2026-12-10]
The developer's call: Pixabay sound effects come in under the Pixabay Content License (`import::LICENCES`, the
Studio's licence chips); each file's row in `credits.toml` has its uploader, title, page and id (`id`). The
licence lets them ship in the game but not be handed out as sound files on their own.
`tools/cut-sounds.py` cuts them from the downloads (decoded 48 kHz mono) into `data/sounds/`, 16-bit mono at 48 kHz.
A loop runs from a start to the end point within 1 s of the one asked that matches the start's loudness, and its
first 1 to 1.5 s (0.2 s for the steam) crossfades, equal power, from the end's continuation. `tools/sound-seams.py`
holds every looped recording to its own sample steps and its own 50 ms loudness changes across the seam (a
`selftest` catches a click and a level jump). Loops are levelled by mean loudness as heard (after the row's
`gain`), a peak kept under 0.98. One-shot takes are levelled alike by their loudest 100 ms, the middle one's
peak at -3 dB, from their onset to their tail with a short fade. The weather's levels are low (the developer:
"too loud mostly"): breeze 0.12 (times the breeze's level, at most 0.3), wind 0.18, rain 0.056, rain.in 0.045.
Where each goes: `breeze` a soft wind, `wind` a winter wind (kyles' recording out), `rain` and `rain.in` (the
same low-passed at 950 Hz round its seam), `thunder`, `fire` (a roaring fire: the campfire and the world's
fires), `hearth` (a crackle, its peaks held 10 dB down; the fireplace's `placed` state), `boiler.run` (a gas
boiler; the steel and portable boilers' `lit` and `working` in place of `furnace.burn`), `steam.valve`,
`gear.creak` (rusty gears), `flint.strike`, `eat`, `jet` (six 0.3 s grains of the jetpack loop, since a push plays
ten a second), `step.stone` (concrete), `step.wood`, `step.plant` and `step.grass` (every other step of one walk
on leaves). The gravel blocks get their own family, `gravel` (`dig.gravel` and `place.gravel` made in code,
`step.gravel` recorded).
The second set (32 files): `chime.ring` (a small wind chime, five strikes, in place of the OpenGameArt cut: the
developer's pick), `step.water` (wading), `step.snow`, `step.metal`, `deer.call` (three bleats, a snort, a grunt),
`wolf.howl`, `hare.squeak`, `crickets`, `heartbeat` (two beats, about 70 a minute, cut in the quiet before a beat),
`pant`, `hurt`, `clock.tick` (a tick and a tock), `cart.clack` (three 0.35 s grains of a rolling cart, at 0.3 peak:
it plays at each joint), `drill` (four 0.5 s grains, a take a hit), `dynamo.hum`, `crusher.grind` (a jackhammer),
`saw.whine`, `hammer.strike` (four metal clinks, four hammer blows), `open.gate`, `close.gate`, `open.door`,
`close.door`. The boar's voice is the new `boar.grunt` (a grunt and a squeak) in place of `base.growl`.
Rows with no code to play them yet, each with a code-made fallback: `wind.dry` (a desert wind; the weather tells
the wind by strength only), `rustle` (wind in grass), `cave` and `cave.drip`, `torch.light`, `lantern.rattle`,
`water.flow` (a river), `water.calm` (a shore), `lava`, `underwater`, `wolf.growl`.
Open: all levels and the assignments are taste defaults nobody has heard yet. Playing the eleven waiting rows
needs client code (0447).

### The grass step is soft, not hollow [0454, 2026-12-12]
The developer: the grass walk sounds hollow. Measured: the eight takes, cut from dry leaves (0446), had nothing under 300 Hz, up to
97 % of a take at 500 to 1800 Hz (a knock on a box) and clicks 20 to 30 times their mean. `tools/grass-steps.py` holds the clicks
down, takes the box out, rolls off the hiss over 9 kHz and puts a soft puff at 70 to 240 Hz under each: now 26 to 38 % low, 0 to 3 %
box (one take 16 %), clicks at most 14 times the mean, all eight equally loud. Open, the developer's ear.

### Breaking and placing: takes made from blows and debris [0550, 2026-12-22]
The developer's call, by ear from three styles beside the old sounds: soft for stone, dirt, grass, gravel and plants, real for
dust and glass, hollow for wood, hum for metal (short, round, few high tones). `tools/block-sounds.py` makes them: a blow rings a
body's modes, the debris is many small blows scattered after it. `python -I tools/block-sounds.py data/sounds picked` writes the picks
(`PICKS`) as recordings, `dig.<material>*.wav` (5 takes) and `place.<material>*.wav` (4), each at 0.9 of full; a row's `gain` sets
its level, near the old sound's by A-weighted loudness (wood, and placing dirt and grass, louder: the old were almost only bass).
Each row's layers stay as its fallback without the files.

### Seventeen rows made in code are recordings [0560, 2026-12-22]
The developer's call, by ear beside the old sounds: BigSoundBank recordings (CC0) for `bird`, `step.dirt`, `land`, the iron door,
hatch, sliding door, shutter, window and curtain, `steam.chuff`, `steam.whistle`, `gear.whir`, `wheel.churn` and `cable.sizzle`.
`tools/cut-samples.py` cuts them and makes each as loud as the row's old sound (one-shots by the loudest 100 ms, loops by their
mean); peaks are rounded by at most 6 dB, so the curtain is 6 dB quieter. The iron door's closing keeps only the end of its
groan, so the clang falls as it shuts. The boiler's whistle is a pressure cooker's hiss, not a tone: the developer chose it
knowing that. A row's layers or bases stay as its fallback. The site bars bots from its audio: the developer downloads by hand.
The step on dirt is one take, varied only in pitch and loudness; two of the landing's four takes are lowered copies.
Open: whether one step on dirt tires the ear; `close.hatch`, `close.slide` and `close.cloth` are still made in code beside a recorded opening.

### The eleven waiting rows played from what the client knows [0447, 2026-12-11]
All in `crates/client/src/ambience.rs` (pure functions, a test each), wired in `frame/hear.rs`'s sound block and
`play.rs` `heard`; no wire, no server. Once a second `ambience::near` looks at 97 columns round the eye (rings
of twelve at 1.5 to 24 m, level whatever the look's pitch) at four heights (+1, -1, -2.5, -5 m) and keeps the nearest river water
(`World::stream`), still water and lava (`lava_at`, the seas of 0437 included), and the share of plant or grass
blocks out to 10 m; the same second takes the climate at the eye (`clutter::climate`) and whether a solid cell
lies within 24 m over the head, with the depth under the column's generated top (`first_air`).
The look round is spread over nine frames, one ring each (`ambience::Scan`, ADR 0448).
- `water.flow`, `water.calm`, `lava`: held at `0.6 (1 - d / reach)²` by the nearest cell (reach 24, 16, 24 m),
  as `fire_loud` falls off; times the air. With the eye under water `water.flow` and `water.calm` stop and
  `underwater` holds at 0.6; the rest of the world was already dulled there (`Audio::dull` 0.8, about 1.5 kHz), so
  no new muffling.
- `rustle`: `0.5 min(1, 3 plants) ramp(wind 1..12 m/s) air shelter(room)`, the weather's real wind (0431), none under water.
- `wind.dry`: `arid = ramp(heat 0.5..0.7) (1 - ramp(wet 0.25..0.4))` (about 15 to 23 C, under about 1 mm of
  rain a day); the recorded wind's share of `wind_mix` splits between `wind` and `wind.dry` by equal power. The
  breeze stays the breeze: a desert is heard only in a wind past 0.3 of the level, as the winter wind is.
- `cave`: `0.4 ramp(depth 3..12 m) (0.6 + 0.4 room)` under a ceiling, times the air; `cave.drip` at 0.2 a second
  while `cave` is over 0.05, half a metre under the first solid cell over a point 2 to 8 m round the head.
- `torch.light`: a `flame` block placed (`ambience::lit`, own and others' edits; not the spreading fire's own block), and a furnace or fireplace told
  burning anew (`ToClient::Fires`), one a message.
- `lantern.rattle`: every other footstep while a block named `lantern` is in the hand or the offhand, at 0.8.
- `wolf.growl`: an animal's new call while its `act` (the `herds::Mind` already on the wire) is `Charge` plays
  `<kind>.growl` when the bank has that row, its voice otherwise; a wolf calls once as it starts to hunt.
- The run's `audio` JSON has `held`: the loudest each held row was asked to be; `ambience` has `near_us`, the
  longest look round, and `cave` and `arid` now.
Rejected: muffling more under water (already done); a whoosh for every cell of a spreading fire (a forest fire
would hiss without end). Open: falling water that is not a river (stored water moving) is heard as calm; a
hanging lantern swaying in the wind; all levels are taste defaults nobody has heard.

### In a vacuum the engines sound only in a cabin (ADR 0635, 2026-12-23)
`ship.engine` was 0.6 for anyone aboard in space. It is 0.25 in a shut cabin with life support (looked at twice a second) and silent anywhere else.

## The Studio's Sounds and Effects pages (`crates/studio`)
- A save touches only its own row (`rows.rs`): a row runs from its `[[header]]` line to its last line of its own
  (blank lines and comments after it belong to what follows). The save puts the new text there in the file's own
  line endings, every other byte unchanged, checks the whole file with the game's reader (`audio::parse`,
  `fx::parse_set`), and writes through a temporary file and a rename. A new row goes at the end after one blank
  line. Keys the page does not edit (a sound's `layer`) and inner comments stay as written [0051].
- Sounds page (`sound.rs`, `ui/sounds.rs`): edits `from`, `chain`, `spread`, `variants`, and the row's `bus`
  (chips), `gain`, `reach` and `pitch` (sliders held to `sound::SCALARS`, a default not written). A card
  switched off is heard without (one off: `render_row`'s `skip`; several: left out) and is not saved (the 0048
  `on = false` key is a separate way to keep it in the file). Rendering runs on one worker thread, newest job of
  each kind wins, with a bank of only the rows the rendered rows are made from. Mutate moves each number by up to
  a share of its range (frequencies by octaves), deterministic for the wall's seed. Starts are ten fixed chains
  (`STARTS`). Loop rows are re-sent each lap, so an edit is heard from the next lap. In place's cave is a reverb
  step plus a little dullness [0051, 0048].
- Effects page (`effect.rs`, `ui/effects.rs`): writes its copy of the whole file to
  `out/studio-view/effects.toml` and the renderer plays from it. View protocol (`crates/client/src/view.rs`):
  `effects <file>` (swapped in by `Fx::swap`) and `effect <name>` / `effect -` (`Fx::show`). The Studio starts the
  renderer with `fx=1`. A page that does not set `Viewport::effect` shows none. A group's row switched off is not
  saved in it. The wall's previews are small closed-form sketches, not the game's renderer [0051].
- Effects inspector: `colour` (three sliders, for a square or texture without a gradient; "one colour" turns a
  gradient into its first stop's colour), a cone's `dir` (three sliders that never reach length 0), `then` (a
  pick of the file's saved rows), `look = "model"`/`"texture"` with a pick of `data/models/*.toml` or the game's
  blocks. `effect::choose_look` drops what the game takes only with another look (gradient and glow off squares
  and textures, a face off debris and blocks, white for a square with no colour), so the page never holds a row
  the game refuses. Under 220 points wide a label stands over its slider [0051].
- A shot never opens the sound card or writes into `data/`; the page never waits on a render [0051].

## Sound import in the Studio (`crates/studio`)
- Decoder: symphonia 0.5 (features `wav pcm ogg vorbis mp3 flac`; gapless MP3), a dependency of `crates/studio`
  only; the game does not link it and reads WAV alone [0066].
- Written format: 48 kHz (the mixer's `RATE`), one channel, 16-bit integer WAV, written with hound through a
  temporary file renamed over the target. Stereo is averaged; other rates resampled with a windowed sinc
  (Blackman, 16 zero crossings, low-passed under the lower Nyquist) [0066].
- The panel does, in order: the cut (two handles), Trim silence (under -40 dB of the peak, keeping 5 ms of quiet),
  5 ms fades at both ends, Level to the row's peak (the row's code-made peak over its gain; off, the file's own
  level held under full scale). A zero-length result is refused; a one-shot over 10 s is warned of, not refused;
  `import::share` works in f64 held to the length [0066].
- "Use as this sound" writes `data/sounds/<row>.wav`, or the next free take `<row>.1.wav` to `<row>.8.wav`;
  "Keep as a base" writes `data/sounds/base/<name>.wav`, a name no row or base has. Both are one undo step on the
  open row (numbered `Import #n data/sounds/...`, keyed by the open row). Undo and redo touch the WAV only while
  it is byte for byte what the step left, else refuse and say so. A Use keeps only its own credits row; undo sets
  or takes out that row in the file as it is then [0066].
- Credits: `data/sounds/credits.toml`, one `[[credit]]` per recording with `name` (its path under
  `data/sounds/`), `source` (URL), `licence` (`own`, `CC0`, `CC BY`, or what else was picked), `author`, `title`.
  The panel will not write a file without one of the three licences, nor without a source unless it is the
  developer's own, nor a CC BY one without author and title. `check=1` and the Studio's Problems list refuse
  every `*.wav` and `base/*.wav` under `data/sounds/` with no row, or whose licence is not one of the three, or a
  CC BY row lacking source, author or title [0066].
- A dropped file and a typed path take the same road (`import:<path>` from the command box and `cmd=`); `drive`
  has no drop step [0066].
- The Problems list replaces only the blocks error by the rows left out; any other error stays [0066].
- Open: a pending import is heard only in the panel, not in the family strip (a taste call left open). A long
  file is decoded on the Studio's frame thread (`shortcut:`); a worker when long files are common [0066].

## No longer holds
- 0031's `hud::sparks` and `App::acted`: gone, replaced by effects; the water's own droplets in its draw: now
  `spray` particles [0031].
- 0031's "break stays the burst alone at one click": replaced by 0034 (survival dig time, cracks through `Fx`).
- 0031's 0.5 m block sizes (debris 2 x 2 texels at 0.5 m) and its `baseline.json` `fx` row: replaced by the 1 m
  figures above (0033).
- 0032's "digs and places start at their own call sites until effects land": done, see "Sounds start from cell
  events".
- 0032's "Music at the title" as a later step and "not built: cave reverb": cave reverb built by 0054.
- 0048's "rows compiled in, card reads `sounds.toml`'s time only": replaced by `audio::start_rows` (0048 review).
- 0050's "sounds start from the rows compiled in": replaced by the same.
- 0051's "In place's cave is a reverb step plus a little dullness, until the game's cave reverb": the game's cave
  reverb exists (0054); the Studio audition still uses the step plus dullness.
- 0054's "Not built: water" and the 0051 "Review: not yet" lines: history only.
