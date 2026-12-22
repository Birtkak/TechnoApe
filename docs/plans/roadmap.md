# Roadmap

Direction: ADR 0001 (planets first), 0002 (our own Rust + wgpu engine and what it does), 0003 (cube-sphere
grid), 0004 (frame budget), 0005 (platforms), 0006 (client/server split). Read those first.

Brought up to date 2026-11-30 (it stood at 2026-11-23 before). This file says what is done, what is in work
and what comes next, in order. How work is
done: features first, speed in batches (ADR 0096, CLAUDE.md principle 14); the debt is `docs/perf-debt.md`.
The ages are `docs/design/progression.md` (four: Steam, Electric, Compute, Space; ADR 0482).

## Done
- **Engine choice (2026-11-09):** a ready-made-engine spike (p14) and a Rust + wgpu spike (p15) drew the same benchmark;
  Rust won (ADR 0002). Both spikes lived on their own branches, deleted on 2026-11-16 (the tips: p14 `61fa82d0`, p15 `6a442e9d`).
- **Sphere grid (2026-11-09):** equi-angular cube-sphere, seams shown as the planet's grain (ADR 0003).
- **Engine base (2026-11-10):** `crates/engine` (world, meshing, streaming; no GPU) and `crates/client`
  (window, renderer, benchmark runs). Numbers: `docs/benchmarks.md`.
- **The first playable (2026-11-09 to 11-12)**, every point of it:
  - client and server split, deltas over the wire (ADR 0006); bots on the player protocol (`crates/bot`);
  - gravity, walking and collision in the local frame (ADR 0007, 0024); numbered input steps with
    reconciliation (ADR 0019);
  - the test harness: soak, state hash, flight recorder and replay, the gate (ADR 0011); fixed viewpoints,
    the crack detector and the feel report (ADR 0018); the speed guard (ADR 0025 K);
  - blocks from data (ADR 0013), 1 m blocks (ADR 0033), edits as brushes with prediction (ADR 0014, 0015,
    0017), saves of what changed (ADR 0016), survival dig times (ADR 0034);
  - water with a ledger (ADR 0020); ray-traced light, the sky's mechanics, eclipses (ADR 0022, 0036, 0037,
    0041); sound with our own mixer and cave reverb (ADR 0032, 0048, 0054);
  - health, hunger and death (ADR 0040); the settings menu and key bindings (ADR 0023, 0028); navigation
    parts 1 and 2: coordinates, compass, waypoints (ADR 0030); effects (ADR 0031, 0050); voxel models,
    structures, creatures' walk rig (ADR 0047, 0052, 0053).
- **The optimisation pass (2026-11-10 and 11, ADR 0025):** the traced light's cost brought back inside the
  budget on every run. Not reached: `stand` at 800 fps (it stands at about 580); left open there: `light()`
  as a compute pass (D2) and `fly`'s burst.
- **Terra and Luna, stages W0 to W6 (2026-11-11 and 12):**
  - W1, W2: the planet baked once per seed, heights, mips, river lines and beds, the spawn by score, ground
    detail by slope (ADR 0026, 0043, 0056, 0057, 0058);
  - W3: climate from the air grid, fifteen biomes, the axial tilt and seasons, the air grid live on the
    server (ADR 0042, 0055, 0060);
  - W3b: one block, a look per season, painted season files and the Studio's season tabs (ADR 0061);
  - W4: 16-bit block ids, rock provinces, caves by rock, counted ore bodies under a 192 m crust, and the
    material ledger opened with the ores (ADR 0062, 0063);
  - W5, first half: water in rivers and lakes, booked per reach, and rain from the live air that raises
    them (ADR 0059, save version 12);
  - W6: Luna's own bake, with ice in the polar shadow, and a full Luna that reads bright from Terra
    (ADR 0027, 0070).
- **Looks and the living world (2026-11-12 to 14)**, all merged to main:
  - **Weather made visible** (ADR 0076): clouds, rain, wind, storms and snow from the live air grid; the
    water's look (ADR 0071) and beds under water (ADR 0086); taller mountains and clouds at 250 m (ADR 0105);
    sky, shadow and hand fixes (ADR 0072, 0098).
  - **Navigation part 3** (ADR 0077): the globe map, with waypoints in survival.
  - **Tides** (ADR 0067), built after the rivers and lakes of W5; removed 2026-12-21.
  - **Items and inventory** (ADR 0074, 0075): slots, packs, piles and the survival and creative screens;
    pick-ups and clutter on the ground (ADR 0082); flint (ADR 0097).
  - **See-through blocks and box models** (ADR 0068, 0069, 0081): cutout leaves, glass, still models in the
    chunk mesh; joined lamps (ADR 0085).
  - **Flora** (ADR 0088 to 0092, 0099, 0100): fluffy crowns, plants of crossed planes, trees with branches,
    denser forests, forests in the far chunks and over the face seams; painted at 32 pixels per metre.
  - **Peaceful animals** (ADR 0083): herds computed from the seed, drifting while nobody is near.
  - **Mining** (ADR 0087, 0093, 0094, 0095): rubble that blocks the way, stacks of 16, cracks and the drop along
    them, the changed rock around ore bodies. Slice (c), undercut and drop, is not built.
  - **The reacting world, first parts** (ADR 0078, 0079, 0101): the dig's chips, loose blocks that fall and
    slide, powders as slopes. (Fine cells and chiselling were dropped on 2026-11-30, ADR 0303.)
  - **Painted block textures** (ADR 0084), **the Studio's usability rounds and a palette that grows**
    (ADR 0064 to 0066, 0080), the light bug round (ADR 0072), streaming and LOD fixes (ADR 0073).
  - **Optimisation batches** (ADR 0102 to 0104): the CPU batch, the G-buffer batch, rays and clouds. The
    speed of the 11-13 round is the baseline now; open rows are in `docs/perf-debt.md`.
- **The Studio** (ADR 0044, 0046, 0049, 0051): textures from a palette, models, sounds, effects, structures
  and fauna pages, tied to the running game.
- **An audit of the whole repo (2026-11-12):** fifteen findings in the server, the protocol, saves, the
  engine's core and the client's frame, all fixed with tests.

- **2026-11-12 to 11-14** (each row's ADR says what was built and what it left open):
  - tides (0067); items' slots, piles and the inventory screens (0074, 0075); visible weather: clouds, rain,
    snow (0076, 0105); the globe map (0077); the dig's chips (0078); loose blocks and collapse (0079);
  - see-through and cutout blocks, glass and box models (0068, 0069, 0081); clutter and pick-ups (0082);
    peaceful animals in herds (0083); painted block textures (0084); joined lamps (0085);
  - mining: read the rock, rubble, cracks and drops, the ore halo (0087, 0093, 0094, 0095); flint (0097);
  - flora: fluffy crowns, plants of planes, trees with branches, forest in the far chunks (0088 to 0092,
    0099, 0100); taller mountains (0105);
  - features first, speed in batches (0096, `docs/perf-debt.md`); the first batches (0102, 0103, 0104).

- **Merged 2026-11-14:** the bug round of six F9 reports: powders only fall (0106), polar ice caps (0107),
  shadows snapped to texels, no rain or snow above the clouds, looser clouds (0108), builds seen from afar
  (0109); the first tools from flint (0110); the 1440p speed batch (0111: the forest at 2560 x 1440 is still
  GPU-bound at 12 to 17 ms); mining slice (c), undercut and drop (0112: roofs of closed rooms only).

- **2026-11-16 to 11-21**, all merged to main:
  - **The Steam Age's start** (ADR 0137 to 0143): ore samples and the prospecting strike, hand recipes and the
    copper tools, the crafting grid, workbench and recipe viewer, the crucible, tin and bronze, block windows.
  - **Aiming at things on the ground and plant fibre** (ADR 0144, 0147), the developer's queue of 11-14.
  - **Needs steps 1-3** (ADR 0145, 0146, 0148: thirst, breath, what death costs) and **the journal's steps 1-3**
    (ADR 0149 to 0151: the event list, its data and save, the book).
  - **The deep world** (ADR 0152, 0154, 0156, 0158, 0162): the layered grid, the mantle to R/√2, the metal sea,
    rock and minerals by pressure and heat, a body's interior from its row.
  - **Caves by rock** (ADR 0159 to 0161): lava tubes, fissures, arc basalt, karst; the generation number (0160).
  - **Bodies** (ADR 0163 to 0167, 0173 to 0176): any number of bodies posed on their parents, the magnetic field
    and the aurora, bake stages, Luna's rock, ore and caves, the Mars-like planet in the world, a gas giant and
    far points of light, sixteen bodies loaded on approach, the giant's icy moon (generation 7).
  - **Engine and tools:** block ids past 255 (ADR 0170, closes ADR 0062's `shortcut:`), a link's limits and
    ping (0168), the repo audit's fixes (bounded queues, silent links closed), the deep-world speed batch, the
    tick's water step off the shared pool, bounded BLAS release; the Studio's Maps page, new look and tuning
    by numbers (ADR 0153, 0155, 0157, 0169, 0171, 0172); the decisions folder as topic documents.

- **2026-11-21 to 11-30**, all merged to main (each ADR says what was built and what it left open):
  - **The world as a bare bones model** (the developer's queue of 2026-11-23): real gravity and tides from
    masses (ADR 0180, 0181); volcanoes, chambers and eruptions (0192); lava that lights, carries and freezes;
    fluids in layers by density, lava and water reacting; water's three phases on one ledger; the geotherm;
    ground water, springs and wet caves; snow and ice in eighths (0189); far water (0250); the near-gas store
    (0254); the wind sea (0255, 0258); items weigh their matter (0256); the wind from its forces (0264); wide
    rivers (0295); fire that spreads (0286).
  - **The early game:** the first minutes (0288), fire lighting (0283), charcoal and iron from the bloomery
    (0284), simple farming (0285), the bed and `/sleep` (0287), the chest (0261), the water pouch and pot
    still (0294; removed again, see below), body temperature and clothes (0296, 0298, 0300), live fish
    (0299), guides (0239), the journal open from the start (0302).
  - **Feel, look and sound:** the body felt through the eye (0263), the ground answering the feet (0266),
    animals answering the player (0269, 0270), the land's sounds and music (0268), diegetic health and heat
    (0276), render scale, FXAA, fog, ray tracing on or off, the UI at any window size (0272 to 0279).
  - **Tools and the server:** roles (0262, 0271), one window from a double-click and the game as its own
    launcher (0281, 0297), the title on the 500 m planet (0282), pipelines kept on disk (0260), the faster
    bake and the 8 km planet on 10 m cells (0292, 0293), the crash catcher and real text fields (2026-11-30),
    optimisation batches.

## In work (2026-11-30)
The bug round of the 2026-11-30 reports, in lanes that share no area:
- **Hand and items:** six reports; with it **drinking folded into food** and the water pouch removed (the
  developer, 2026-11-30: buckets stay).
- **World look:** river walls, shore foam, the bucket's water, far land.
- **Climate, plants, water and fire:** polar heat, plants under time warp, fire that needs oxygen and warms
  the air; then **the calendar** (a 25-minute day, a 36-day year), Luna brought in, faster plants and the
  4 km Terra as the default again (`reactive-world.md`, "Three clocks and the calendar").
- **Tools, models and sounds.**
- **A prototype:** a waterfall as a stored band (`prototypes/fall-band/`, measured 2026-11-30: 0.06 ms a
  step for a 12 m fall; to be built as `reactive-world.md` stage 2).

## Graphics settings and DLSS: still to do (2026-12-22)
The branch `gfx-settings` (the new graphics settings, DLSS, the credits page, the splash) is done and gated, not merged:
1. **Merge it:** a fresh review of the credits page and the splash (the DLSS work had its own), answered, then main
   taken in and merged. Its build to try meanwhile: `build/TechnoApe-dlss.exe`.
2. **Deploy:** the next friends' deploy after the merge ships DLSS, its DLL and both licence files (`tools/deploy.sh`
   does it where the three SDKs are in `~/Tools`); it makes the zip about 56 MB bigger.
3. **NVIDIA:** their logos on the splash and in the credits only after NVIDIA approves each use in writing, asked two
   weeks ahead; NVIDIA told before any commercial release (developer.nvidia.com/sw-notification).
4. **The credits' own line** ("A game by the TechnoApe developer") is a placeholder: the developer's wording.
5. **A window too big for its screen:** windowed at 2560x1440 on a 1440 screen spills onto a second, 60 Hz screen and
   VSync holds 60 fps there: shrink a window to fit its screen.
6. **Exclusive fullscreen with VSync on** paces frames unevenly (5.6 / 11.1 ms at 180 Hz), and with Low latency drops
   to half the refresh (90 fps).
7. **DLSS untried:** on AMD and Intel cards (it should not be offered there), flying, glass and smoke; NVIDIA's
   Performance model at 50 % on RTX 40 and later; the context made on a thread too (`docs/perf-debt.md`, DLSS).
8. **Leftover downloads** in `~/Tools/downloads` (`llvm`, about 860 MB; `vulkan`) may be deleted; the installed
   `dlss-sdk`, `vulkan-sdk` and `llvm` stay.

## Next
The order of 2026-11-30 (the developer; ADR 0301):
1. The bug lanes above, merged and gated.
2. **The first machines and the shaft** (`crafting.md`, `networks.md`): one line that turns ore into ingots
   with no ape touching it.
3. **The Steam Age from bare hands to its end** (the list being built: `steam-age.md`), played start to end by a bot script (times per step, to know them; no hours are aimed at, ADR 0482) and by the developer in an evening.
4. **Finding ore:** the pan, the prospecting pickaxe, the core drill and its survey (`prospecting.md`,
   `core-drill.md`).
5. **An optimisation batch** down `docs/perf-debt.md` (the game ran at 12.2 ms p99 against 8.3 in play).
6. **The Electric age's start:** a generator, wires (one logic, ADR 0303), the first electric machines. Its first part, decided
   on 2026-12-09 (ADR 0414), is the list `power.md`: fuel by energy, pipes, multiblocks in data, the steel boiler, wires.
7. **Space:** the jetpack and the climb to orbit with the attitude ball (`navigation.md` part 4), then Luna.

Beside these, where no area is shared: **the reactive world's stages** (`reactive-world.md`: the sea rises
with its water, waterfalls on rivers, burning reaches the air, a body's mass is counted, terraforming).

**How a day goes** (the developer plays only in the evening): by day, GIFs and shots for taste calls and a
bot that plays from bare hands and times each step; each evening `build/` is handed over stable, played by a
bot first, with a short note of what is new, what to try and what is known broken.

**Parked until a call:** blasting (`mining.md`); blueprints (ADR 0017); felled trees and living plants (W7);
sea caves and coastal cliffs; soil; glaciers and the ice sheet's thickness; vents and their rocks; the other
bodies' detail; the telescope; what the hostile creatures are (waits on the story, `lore.md`).

**Dropped:** megaprojects (ADR 0301: decided per milestone); fine cells and chiselling, voltage tiers, AI
players except as play-testing bots (ADR 0303); the tiers LV to Exotic (ADR 0301).

## Later
- **On the material ledger** (opened by W4's ores, exact through every dig and build as the water's is):
  world miners that remove whole chunks; a planet scanner that tells how much copper a body still holds.
  A finite sea whose level follows its water is `reactive-world.md` stage 1.
- **Radiation** (ore, reactors, waste; unshielded space and Luna) with the Space age (ADR 0010).
- **Builds in free space** (a ring around Luna) need their own grid, as ships do: a body's grid ends at its
  build headroom (ADR 0021).
- **After Luna** (open, ADR 0301): the story's fuel ladder and two more systems (`lore.md`).

Keep open from now on (ADR 0009): a whole planet can be mined out and drained late in the game, so no world
data or save format may assume the core is never dug or that water is a fixed amount.

## The Studio, beside all of the above
Our own program in which the developer makes the game's textures, voxel models, effects, sounds, maps, trees
and structures (ADR 0044; `docs/design/studio.md`, `studio-tools.md`). Built and in use;
its rounds are tool-tier work (CLAUDE.md principle 13).

## The benchmark
The engine keeps one benchmark as its performance check, so numbers stay comparable over time.

- **World:** Terra, the baked planet of 6144 columns a face edge (about 4 km radius), 1 m blocks (ADR 0033),
  a 192 m crust, with Luna 3.7 times smaller and 30 Terra diameters away (`data/bodies.toml`). `base` (531 m,
  comparable with the first spikes) and `huge` (8 km) on demand.
- **Runs** (uncapped, vsync off, 1920x1080, the dev PC), at half length since 2026-11-10:
  1. `stand`: standing on the surface, looking at the horizon.
  2. `fly`: at 20 m altitude, 60 m/s around the equator.
  3. `orbit`: from the ground straight up, across to Luna, land, back, with no load screen.
  4. `edit`: 2000 block changes a second within 10 m.
  5. `sim`: `stand`'s view while the server carries 50 bots (ADR 0025 S).
  6. `fx`: `fx_n=` particles kept alive (ADR 0031).
- **Output:** one JSON line per run (frame times, the frame thread's stages, GPU stages, mesh job time, RAM,
  VRAM, `missing_chunks_max`, `budget_ok`), plus filmstrips of `fly` and `orbit`.
- **Targets:** ADR 0004 in every run, `missing_chunks_max == 0` in `fly`; stretch: `stand` at 800 fps.
- **Two tools:** `bash tools/bench.sh` is the full series (about 8 min; results in `docs/benchmarks.md`);
  the gate's speed guard holds quick runs to `tests/perf/baseline.json` (re-measured 2026-11-12 on a quiet
  PC after W3b to W6).
- **Honest numbers:** release builds, nothing else heavy running, the warm-up excluded, 3 reps per run
  (median and worst), CPU and GPU ms reported separately, an ablation row per big optimisation.
