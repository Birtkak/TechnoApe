# Roadmap

Direction: ADR 0001 (planets first), 0002 (our own Rust + wgpu engine and what it does), 0003 (cube-sphere
grid), 0004 (frame budget), 0005 (platforms), 0006 (client/server split). Read those first.

Brought up to date 2026-12-23 (it stood at 2026-11-30 before). This file says what is done, what is in work
and what comes next, in order. How work is
done: features first, speed in batches (ADR 0096, CLAUDE.md principle 12); the debt is `docs/perf-debt.md`.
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
    still (0294; removed again, 0309), body temperature and clothes (0296, 0298, 0300), live fish
    (0299), guides (0239), the journal open from the start (0302).
  - **Feel, look and sound:** the body felt through the eye (0263), the ground answering the feet (0266),
    animals answering the player (0269, 0270), the land's sounds and music (0268), diegetic health and heat
    (0276), render scale, FXAA, fog, ray tracing on or off, the UI at any window size (0272 to 0279).
  - **Tools and the server:** roles (0262, 0271), one window from a double-click and the game as its own
    launcher (0281, 0297), the title on the 500 m planet (0282), pipelines kept on disk (0260), the faster
    bake and the 8 km planet on 10 m cells (0292, 0293), the crash catcher and real text fields (2026-11-30),
    optimisation batches.

- **2026-12-01 to 12-16**, all merged to main:
  - **Machines on shafts and the whole Steam Age** (`steam-age.md`, every line ticked): the water wheel and crusher (0374), the
    portable boiler (0384), sawmill, trip hammer and gearbox (0398, 0399), the bellows and blast furnace to steel, the steel multiblock boiler
    (0429, 0430), pipes with water and steam (0418, 0425), rails and carts, steam worn on the back, armour (0480), the first circuit.
  - **Power by wire** (`power.md`): fuel by its energy, cable networks with loss, heat and melting (0438 to 0443), rubber (0412).
  - **Impacts and the sky:** the real air of each body (0333, 0334), radiation and solar storms (0364), Luna's own resources (0365,
    0366), meteorites as bodies up to planet killers (0340, 0345, 0404), molten metals (0363).
  - **Building and decorating** (0419, 0422), the BlockCutter (0420), the quest-book journal (0403 to 0411), the ponder screen (0453).
  - **Loading, speed and stability** (0463): incremental saves (0466), the freeze watchdog (0467), the water's work budget (0468), faster bakes.
- **2026-12-17 to 12-21**, all merged to main:
  - **The Electric age to the Compute Box** (`electric-age.md`, every line ticked; 0482 to 0526): electric machines, the ore line, chemistry,
    the aluminium smelter, silicon to chips, cooling, vacuum and the clean room, the machine shop, battery tools, transformers and pole
    lines, the windmill, the geothermal well, oil and its refinery, the gravimeter, the hydrogen balloon, lifts, the Compute Box's power screen.
  - **Graphics:** the picture rebuilt over frames, TAA, FSR 3 and DLSS, light levels (0537, 0545, 0546), sun shadows kept between frames (0548).
- **2026-12-22 to 12-23**, all merged to main (the space part was built in one night, and its numbers are drafts the developer has not judged):
  - **Looks and sound:** every block at 32 px a metre (0551), decoration, armour and hand tools redrawn (0552, 0558), machines in one
    look (0547), 17 more recordings (0560). **Farming:** all-season crops, wheat, corn, turnip, pumpkin and bread (0549, 0557).
  - **A factory that scales:** the assembler (0555), belts with items on two lanes run by one cable (0556, 0559), the quarry, tunnel
    borer, bucket elevator, silo and automatic switch (0574), rails by wire (0575), big power up to a 1.5 MW uranium reactor (0573).
  - **The Compute age's rocket parts** (0562, `rocket-parts.md`): ten batch machines and thirty parts.
  - **Orbit** (0563, 0578): the launch gantry, satellites, the Luna probe, supply pods, a space station to live in, cargo routes.
  - **Spaceships of blocks** (0572): flown by hand or by themselves, small and large engines, life support, an airlock hatch, a fusion engine.
  - **Worlds to live on:** Luna's helium-3, thorium, fusion, titanium, mass driver, rooms with air and the Lunar Armour (0561); Mars (0565); Venus with
    live air (0567); Mercury (0568 to 0570). Venus and Mercury are in new worlds only.
  - **Physics:** small piles of dropped stacks come to rest instead of trembling (pull request 20).
  - **Across worlds:** the camera drone (0566, 0579), far factories that run from the server's start (0571), flying robots (0576), the
    **space elevator** in five stages (0577), and one journal path through it all (0564).
- **2026-12-23, from the morning to the evening**, all merged to main:
  - **Lift-off and flight:** the ready-made ships redrawn and plumes with force; the first ship's guide, the fuel loader (0584), joined fuel tanks (0587),
    a checklist, a countdown and a word to everyone (0586), docking and refuelling at the station (0588, 0589), one cockpit strip and "Where to?"
    (0590), an end to the air at 1,500 m so a ship stays in low orbit (0585), a sky that fades out with height.
  - **The way there:** the machine works (0580), rocket fuel from oil alone and a probe before the autopilot flies to Luna (0581), forty journal pages in plain words, a
    machine's window that says what it lacks, twigs and sawn sticks (0594), choosing the ore to prospect for (0595, 0600).
  - **The world:** the Monolith in new worlds, generation 36 on (0591, 0593, 0601), the Milky Way, Venus's haze, the elevator's clawed base and tower.
  - **Map and HUD:** the Factory view (0592), edits in the map's picture (0597), a minimap (0598), settings by the names players know.
  - **Playtesting:** `/start` and F10 at any age (0583), F9 as one report form (0582). The first playtest's reports 1 to 19 are fixed (0596, 0599, 0603).
  - **Speed:** plants keep their sun shadows between frames, models draw their depth before the land.
- **2026-12-23, the second build** (main `8f12e94a`): what had been held back until the developer had played, let in by them that evening.
  - **Space:** meteoroids, hull leaks and solar storms on a crossing (0610), satellites on any ellipse (0611), engines that count where they stand, the ship check, side
    thrusters, match speed, the landing view, mirror building and saved ships (0614), dials (0615), the shipyard at the top of the space elevator (0616), the elevator lit at night.
  - **On the ground:** airships of blocks (0612), funnels between chests and belts (0613), one kind of fuel tank at half the price, a launch gantry,
    landing pad and fuel loader that a survival player can make, new ape models and movement (0605).
  - **The world:** breath, fire, torches, sound and drag by one curve of thinning air (0604); one seed, one world on Windows and Linux, generation 37 on (0606).
  - **Map:** one screen for all that is far away (0608), down to single blocks when zoomed in (0609).
  - **Scale and speed:** a huge factory to walk through and measure by (0607), a thousand robots in a fifth of the frame time, better far trees, and no more
    server freezes while another world's air is worked out.

## In work (2026-12-23)
Work of the night, on branches (pull request in brackets where there is one). None of it is on main; it goes in once the developer says so.
- **All planets and round moons, and some small moons:** 37 bodies, for new worlds only (generation 38).
- **Jupiter's real air** (77), to sink into, for any gas planet by its row. **Venus** (70): live air on the map, vents, plumes and sinking crust.
- **Terra:** seventeen more animals and birds that fly (76); smoke and smog from what burns (79).
- **Sound:** music for every world and the sounds of each place (71).
- **Players:** waving, pointing, sitting and a photo mode (72); a rover for two (78).
- **Ships:** the shipyard's cranes build from a saved plan (73); flying by hand with holds, walking about on a long flight, a crash that breaks the ship and digs a
  crater (the later commits of 49).
- **Looks and guidance:** casings that join into one surface (80), four times the room for painted faces (74), the journal split by world and the pace to
  Luna worked out (75).

## Built, not yet seen working in the game
Their tests pass; nobody has watched them run as of the evening of 2026-12-23. The second build passed the full gate that night; what of it has been
watched in play is not written down here. The first things to look at:
docking at the space station, the camera drone in flight, a mass driver's shot, a dust storm on Mars, and a whole trip to
another planet (ships have been watched flying to Luna). Nobody has played the way from bare hands to the first rocket either, so "about 20 hours" is an estimate.

## Graphics settings and DLSS: still to do (2026-12-22)
The new graphics settings, DLSS, the credits page and the splash are merged (ADR 0545, 0546). Left:
1. **Deploy:** the next friends' deploy ships DLSS, its DLL and both licence files (`tools/deploy.sh`
   does it where the three SDKs are in `~/Tools`); it makes the zip about 56 MB bigger.
2. **NVIDIA:** their logos on the splash and in the credits only after NVIDIA approves each use in writing, asked two
   weeks ahead; NVIDIA told before any commercial release (developer.nvidia.com/sw-notification).
3. **The credits' own line** ("A game by the TechnoApe developer") is a placeholder: the developer's wording.
4. **A window too big for its screen:** windowed at 2560x1440 on a 1440 screen spills onto a second, 60 Hz screen and
   VSync holds 60 fps there: shrink a window to fit its screen.
5. **Exclusive fullscreen with VSync on** paces frames unevenly (5.6 / 11.1 ms at 180 Hz), and with Low latency drops
   to half the refresh (90 fps).
6. **DLSS untried:** on AMD and Intel cards (it should not be offered there), flying, glass and smoke; NVIDIA's
   Performance model at 50 % on RTX 40 and later; the context made on a thread too (`docs/perf-debt.md`, DLSS).
7. **Leftover downloads** in `~/Tools/downloads` (`llvm`, about 860 MB; `vulkan`) may be deleted; the installed
   `dlss-sdk`, `vulkan-sdk` and `llvm` stay.

## Next
1. **Finish what is in work**, and look at the list above in the running game.
2. **The developer judges the night's choices**, and the numbers follow. The largest: the pace and costs from the Electric age to
   the elevator (`rocket-parts.md`, `electric-to-space.md`, ADR 0564), Venus and Mercury's trip times, a kerosene ship that can land on Venus and not
   leave, the Lunar Armour's limits, and whether the elevator is the right sink.
3. **A playthrough** from bare hands to the first rocket, by a bot and by the developer: is it near 20 hours (ADR 0553)?
4. **An optimisation batch** down `docs/perf-debt.md`: `sim`'s GPU time is over its baseline, and the forest seen from low above is the
   dearest view.
5. **The home server's update,** when the developer asks. First check that the installed backup is `deploy/backup.sh`'s, which
   takes the files beside the save too: `<save>.space` holds the satellites, the station and the routes.

**Still open from the plan of 2026-11-30**, agreed then and not built:
- **Finding ore:** the pan, the prospecting pickaxe, the core drill and its 3D survey (`prospecting.md`, `core-drill.md`). A hammer or flint pick set to one ore (ADR 0600), the prospecting drill, the
  gravimeter and the survey satellite are built and do part of it.
- **The reactive world** (`reactive-world.md`): terraforming.
  Smog from what burns, waterfalls on steep rivers, a sea that rises with its water and a body's mass that counts what is dug are built (2026-12-24). Burning already uses up the air's oxygen and its CO2 warms the planet (ADR 0333).
- **The calendar:** a 25-minute day and a 36-day year (today a day is 30 minutes and the year follows Kepler's law).

**How a day goes** (agreed 2026-11-30): by day, GIFs and shots for taste calls and a bot that plays from bare hands and times each step; each
evening `build/` is handed over stable, played by a bot first, with a short note of what is new, what to try and what is known broken.

**Proposed, not decided:** machines that work aboard a ship or station.

**Parked until a call:** blasting (`mining.md`); the attitude ball (`navigation.md` part 4; the autopilot does its job for now); felled trees and living plants (W7); sea caves and coastal cliffs; soil; glaciers and the
ice sheet's thickness; vents and their rocks; what the hostile creatures are (waits on the story, `lore.md`).

**Dropped:** a megaproject for every age (ADR 0301: decided per milestone; the space elevator is the one so far, ADR 0577); fine cells and
chiselling, voltage tiers but the pole line's, AI players except as play-testing bots (ADR 0303); the tiers LV to Exotic (ADR 0301); tides (ADR 0540).

## Later
- **On the material ledger** (opened by W4's ores, exact through every dig and build as the water's is):
  world miners that remove whole chunks; a planet scanner that tells how much copper a body still holds.
  A finite sea whose level follows its water is built (`reactive-world.md` stage 1).
- **A Linux client** (the developer, 2026-12-23: "in the future"). The world, the server and the bots run there already. A trial
  copy of the client built, started and drew a world on Linux on a software graphics driver, so the renderer (wgpu on Vulkan), sound
  and input need no rewrite. What is left:
  the `windows` crate as a Windows-only dependency, with Linux versions of what uses it (memory, VRAM and process checks in `sys.rs`,
  the console in `console.rs`, the loading window in `boot.rs`); the clipboard (`textedit.rs`); the updater's file names and the
  server's second download (`update.rs`); the watchdog's thread stacks; DLSS switched off or its Linux library added; the
  Studio's Windows calls; a package players can start; and a test on a real Linux PC with a graphics card, speed included.
  Until then new code that calls Windows goes behind `cfg(windows)`.
- **Radiation's other half** (ADR 0010): waste and fallout that travel with wind and rain. Space, solar storms, shielding and a working
  reactor's dose are built (ADR 0364, 0573).
- **Builds in free space** (a ring around Luna) past what ships and the space station do, which are rigid bodies (ADR 0563, 0572): a
  body's grid ends at its build headroom (ADR 0021).
- **The developer's direction past the elevator** (2026-12-22): a **Dyson swarm**, then **antimatter**, the last rung of the fuel ladder:
  Mars in 3 minutes, Jupiter in 6, a future Neptune in 12 (30 on fusion). What makes the antimatter is the developer's to work
  out (2026-12-23): do not assume the swarm does.
- **Hot black ice from Uranus and Neptune** (the developer, 2026-12-24: yes, for a later build): superionic ice, water squeezed so hard deep
  inside them that it stays solid at thousands of degrees, and black. A late-game material. Both are only air in the game, and a ship stops long before
  anything solid. Open: what it is for, and how it is got. *Suggested, not chosen:* a probe lowered on a very long cable, or a huge press on Terra.
- **Two more star systems** (`lore.md`): Alpha Centauri, then the Indigenti's star. Nothing goes faster than light before the way to
  that third system, which is the full endgame (the developer, 2026-12-22).

Keep open from now on (ADR 0009): a whole planet can be mined out and drained late in the game, so no world
data or save format may assume the core is never dug or that water is a fixed amount.

## The Studio, beside all of the above
Our own program in which the developer makes the game's textures, voxel models, effects, sounds, maps, trees
and structures (ADR 0044; `docs/design/studio.md`, `studio-tools.md`). Built and in use;
its rounds are tool-tier work.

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
  5. `sim`: `stand`'s view while the server carries 4 bots (50 until ADR 0554).
  6. `fx`: `fx_n=` particles kept alive (ADR 0031).
- **Output:** one JSON line per run (frame times, the frame thread's stages, GPU stages, mesh job time, RAM,
  VRAM, `missing_chunks_max`, `budget_ok`), plus filmstrips of `fly` and `orbit`.
- **Targets:** ADR 0004's budget as ADR 0554 sets it (p99 12.5 ms) in every run, `missing_chunks_max == 0` in `fly`; stretch: `stand` at 800 fps.
- **Two tools:** `bash tools/bench.sh` is the full series (about 8 min; results in `docs/benchmarks.md`);
  the gate's speed guard holds quick runs to `tests/perf/baseline.json` (re-measured 2026-11-12 on a quiet
  PC after W3b to W6).
- **Honest numbers:** release builds, nothing else heavy running, the warm-up excluded, 3 reps per run
  (median and worst), CPU and GPU ms reported separately, an ablation row per big optimisation.
