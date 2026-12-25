# Vision and scope

What the game is, the engine under it, the rules of its planets, the ages, the air, and how the story and docs are
kept. What holds today. Numbers in brackets are the ADRs (`archive/NNNN-*.md`) a decision came from; INDEX.md lists
every number. Ground truth: `docs/design/vision.md`, `fundamentals.md`, `progression.md`, `lore.md`.

## The developer's calls

- **Planets first.** The planet and space are the identity of the game; small spherical worlds you walk around, dig
  into and fly between. Chosen because small voxels, a long view without LOD and fast travel cannot all be had on a
  flat world [0001].
- **Seamless travel** from the ground to orbit to other bodies with no loading cut: a far representation of each
  planet, a floating origin or double precision, radial gravity [0001].
- **Far terrain is drawn coarser (LOD), visibly but tidily:** bigger blocks with clean seams, no cross-fade. The look
  is part of the style [0001].
- **The planet's size stays a parameter.** The first playable's 1 km is not an upper bound; the engine keeps the radius
  a parameter and benchmarks the 4 km planet as headroom; it grows if a playtest finds it limiting [0001, 0008]. (Sizes
  in force: see grid-and-planets.md.)
- **Three planet rules are pillars:** sun and time zones, a finite planet, real orbits. Line of sight over the horizon
  is not one [0008].
- **Survival is harsh:** food, water, temperature and air, a main activity next to automation. Every need starts as a
  chore and ends as a factory [0008].
- **No megaprojects for now:** whether a milestone gets a planet-scale build is decided at that milestone [0301].
- **The player is an ape** with bare hands that climbs to orbit. The start has no tools, no suit, no map [0009].
- **Visit early, live late:** orbit and the moon are first reached about halfway; surviving there and hauling in bulk
  is the second half. Space content cannot be left to the end of development [0009].
- **Electricity is one logic**, with no voltage tiers; rotation powers everything from steam until the first
  generator [0009, 0303].
- **A whole planet can be mined out and drained** late in the game; it must be physically possible [0009].
- **The game has a water cycle, weather, pollution and radiation**, planned work [0010].
- **There is no stone age.** The Steam Age is the first age; the alloy stays bronze; iron stays inside the Steam Age
  (the dynamo needs its magnets); three furnaces [0137].
- **The 8 cube corners are ordinary ground**: nothing is placed there and no sites are kept clear [0136, which
  supersedes the corners call of 0027 and the corner-landmark line of 0003].
- **Features first, speed in batches** (also process-gate-and-performance.md) [0096].
- **As close to real astrophysics as possible; what is not real is listed and judged** [0177, 2026-11-23; the
  liquids' part is in sky-weather-and-water.md]. **A stronger constant of gravity** [0180, 2026-11-23]: this universe's G is the one at which Terra's own mass
  (her row's densities and radius) pulls 19.62 m/s^2 at her surface, about 3,550 times the real one (2.4e-7; the
  exact value is computed from her row when built). No body's pull is set by hand after that: every pull, orbit,
  month and year follows from masses, distances and that one G. After `prototypes/tide-force` (derived tides on
  Terra are millimetres; Luna orbits 1.9 times too fast for Terra's mass; the sun has no mass) the developer
  dropped "playing feels the same" and the eclipse-fitted sizes and distances (the eclipse call of 0027/0037 no
  longer binds): everything is made real under the one G, free to change anything, each choice one row value; the
  developer kept them all but the tides, which are gone (2026-12-21, bodies-and-orbits.md "No tides, and real gravity
  stays"). Replaces: Terra's and
  Luna's `weight_g`, `TIDE_LUNA`/`TIDE_SUN`, the hand-set periods. **Kept as they are:** the water's 16 m cap on a deep wave's speed; the air as a
  coarse grid, with gravity added to it. **To make real:** every other body's pull derived the same
  way (Luna's is set by hand to Terra's today); gravity that falls off with height and bodies moved by it, before
  the climb to orbit; water by its body's gravity (`docs/design/liquids.md` step 1); a
  finite sea. **Open, no lean:** the gas giant as a drawn disc with no air to enter. **Cores, fields and deep grids**
  [0182, 2026-11-23]: a planet or moon has a liquid core when it is big and hot enough (its row's `heat`), and its
  magnetic field follows from that liquid, its size and its spin (`Interior::field`: liquid share times spin, in
  Terra's units), never set by hand; Mars has a core but basically no field (her row: a core, `heat` 0, so all
  solid). Every body with blocks gets a deep grid down to its core (replaces 0179's closed floor as the rule; it
  stays only as the top of a solid core). Open: `heat` is still a row value, not derived from size and age; the
  field does not read the body's size beyond its liquid share. **A bare bones model of the universe** [0183,
  2026-11-23]: the game should feel like one; matter changes phase: solids melt and vaporize and back, by
  temperature and pressure, a row a substance with its solid block, liquid and gas, on one ledger. Water first
  (ice, water, steam). Design: `docs/design/liquids.md` "Phases".

## Engine and code

- **The game is built on our own engine in Rust with wgpu** (the Pillars of Simulation Engine). Chosen after two
  spikes on one benchmark: a ready-made engine with an own renderer failed the flight gate and spent 5x the CPU on edits;
  Rust + wgpu held the budget [0002].
- **Everything is new.** No code, data or content of the old flat-world game is carried over; it is in git history
  only [0001, 0002].
- **Gameplay is Rust, content is data.** No script language. Items, recipes, machines, materials and biomes are data
  files with a schema and tests [0002].
- **Multiplayer from day one.** Singleplayer runs a local server; every system is server-authoritative from its first
  version and sends deltas [0002].
- **No frame stalls by design.** Streaming, meshing, simulation and saving run on worker threads; the frame thread
  only swaps finished results in under a per-frame budget. Every system ships with its benchmark [0002].
- **No simulation bubble.** The whole loaded area keeps simulating, full rate near the player, lower rates farther
  out [0002].
- **Saves hold only what changed:** untouched terrain is rebuilt from the seed; saves keep edits, entities and
  simulation state. A generator change therefore alters untouched ground in old worlds [0002]. (Save formats:
  multiplayer-saves-and-data.md.)
- **Libraries are picked per system when that system is built, each in its own ADR** (UI, audio, physics,
  networking) [0002].
- **Bots are clients.** A bot is a windowless client on the same protocol as a player; tests drive bots by script or
  live and get JSON state and filmstrips back; many bots load-test the server. AI apes are for play-testing only, not
  part of the finished game [0303].
- **Checks:** `cargo test`, plus a headless run printing JSON stats and a filmstrip in under a minute. Long benchmark
  series only for performance decisions [0002]. (Gate: process-gate-and-performance.md.)
- **No editor and no hot reload** was the first stance [0002]; data files for effects, blocks, items, creatures and
  herds now reload live (see studio-and-art.md, multiplayer-saves-and-data.md).
- **The first playable** was one planet and its moon, radial gravity, walk, dig and place, water as fill levels,
  sound, saving, test bots, no machines [0002]. Built.

## Look, audio and day

- **One pixel grid for every block, item and model:** one texel size everywhere, settled by the block look spike
  (`prototypes/block-look/`); textures are pixel art, not flat colours; every model is built on that grid [0002].
  The grid is 16 texels to a 1 m block since the block became 1 m (see grid-and-planets.md) [0002, amended by 0033];
  flora and leaves are painted finer (see studio-and-art.md).
- **Lighting:** block light from torches and lamps, the sun from its real direction around the planet, corner
  occlusion, dark caves, real-time shadows for the sun and moving lights [0002]. (Detail: rendering-and-lighting.md.)
- **The sun really circles the planet**, so the night side is dark [0002]. The day length is set in sky code
  (`sky::DAY`, 1800 s) (see sky-weather-and-water.md).
- **Movement:** snappy first-person walking and jumping in radial gravity; a jetpack or ship unlocks the climb to
  orbit [0002].
- **UI:** pixel-art panels and slot grids on the same pixel grid as the world, keyboard and mouse, drag and drop,
  shift-click, search [0002].
- **Content is designed fresh for planets.** The first planet is Earth-like with varied biomes (oceans, forests,
  deserts, mountains, caves, ores); the moon is barren with other ores [0002].
- **Rich audio early:** 3D sound with cave reverb, material-based footsteps and digging, wind and water from the first
  playable [0002].
- **Liquids are fill levels plus fine splashes** [0002, shaped by 0020; see sky-weather-and-water.md].

## Planet rules

- Gravity falls off with distance and the moon's rail is a real orbit [0008].
- Water and rock are counted, not fixed: nothing appears or vanishes by itself, but the player can remove all of it. A
  save must be able to store "this volume is gone", and nothing may assume the core is unreachable [0009, 0010].
  (Deep reach: deep-world.md.)
- A finite planet means deposits are counted, far LOD must show edits, and the late game needs recycling [0008].
- An edit on the wire is a shape, not a block; the server validates the whole shape [0008].
- Air and heat need enclosed rooms as a simulated concept [0008].

## Ages and progression

- **Four ages: Steam, Electric, Compute, Space** [0482]. No hours per age: the pace is found by playing [0482].
  Rotation (shafts, cogs) powers everything until the first generator. The Electric age ends at the **Compute
  Box**, a block worked through a screen and a part of everything with logic built in; the Space age begins
  with the rocket [0482]. Metals: copper first,
  bronze through the Steam Age, iron at its end, steel in the Electric age [0137, 0301].
- **The Steam Age:** flint tools, fire, copper (about half an hour), bronze, crank, boiler and engine, cogs, shaft
  machines, farm, iron. It **ends with the first steam generator** (a steam engine turning a dynamo). No megaproject
  [0137, 0301].
- **Steam and rain:** released steam returns as rain, so ponds refill naturally [0009].
- **Electricity:** generators are shafts turning dynamos [0009]; a cable limits and loses power, with no voltage
  tiers [0303] but a pole line's 11 kV through transformers (0517).
- **After Luna** [open in 0301; the developer, 2026-12-22]: Mars, Venus, Mercury, robots and the space elevator are built [0565 to 0577]; then a
  Dyson swarm, antimatter engines, and `lore.md`'s two more star systems, with nothing faster than light before the way to the third.
- **Three furnaces**, each one placed block with a plain window (in, fuel, out, heat): the crucible to 1100 C, the
  bloomery to 1400 C, the blast furnace to 1600 C. A multiblock blast furnace later reaches 2200 C (hot blast), for
  speed [0137]. The block with a window and an inventory is not built yet [0137].
- **No world-first rule:** "every process starts in the world and ends in a machine" is dropped; copper is melted in a
  furnace block from the start. World routes beside machines in `crafting.md` are optional [0137].
- The pit kiln, digging stick and hammer stone are no steps of their own; charcoal comes with bronze [0137].
- A milestone's rule is a measurement the simulation already makes (power, temperature, an orbit, tonnage) with a
  threshold and a duration, as data; bots can test it [0009].
- Three network rule sets on one engine: pipes (water, steam, later fuels and the exotic liquid), shafts, wires; each
  gets its own ADR and benchmark when built [0009].

### Three ages, no megaprojects, machines first [0301, 2026-11-30]
The developer's call. Three ages are tracked: **Steam, Electric, Space**; what comes after Luna is decided
then. First orbit roughly 10 to 15 hours in, a guideline: fun gameplay is key. **Megaprojects are removed**
from the plan; whether a milestone gets one is decided at that milestone, since they may no longer fit the
vision. The build order changes: the first machines and the shaft come before blasting, fine cells and
blueprints (`roadmap.md`).
Replaces: 0009's tiers (LV to Exotic), its megaproject an age and its hours (about 100 to orbit).
Open: `ore-budget.md`'s amounts are stale until redone from the recipes. (The design documents were brought in
line on 2026-11-30.)

### Four ages, the Compute Box, no hours per age [0482, 2026-12-17]
The developer's calls. **Four ages: Steam, Electric, Compute, Space.** The Electric age is seven steps (grid,
motor and machines, steel and the ore line, chemistry, big power, silicon, the Compute Box;
`progression.md`) and **ends at the Compute Box**, made out of parts. The box is a **block** that is placed,
connected to a screen and worked there, and a **crafting part** of everything with logic built in (rockets,
spaceships, drones). **Silicon is three machines:** arc furnace, crystal puller, chip fab. The **Compute
age** follows; the **Space age begins with the rocket**, which with the pressure suit and fuel leaves the
Electric age. **No hours per age and none to orbit:** features are added, the developer plays, and what is
too slow or too easy is changed then.
Replaces: 0301's three ages and its hours (orbit in roughly 10 to 15, the Steam Age about 4).
Open: what the Compute age holds besides its first pool; what the screen shows; the journal's fourth tab
(`data/journal.toml` knows `steam`, `electric`, `space`).

### Power limits the whole game; works take several inputs and give several outputs [0488, 2026-12-17]
The developer's calls, on the first look at the Electric age. **Power is the limiting factor through the whole
game:** a machine that asks more than one source gives is answered by building more sources, never by making the
machine ask less (the arc furnace's 20 kW stays; one turbine's 15 kW does not run it). **Works with several inputs
and several outputs will be used a lot,** so the work rows and the machines' windows take them (roasted galena gives
its lead and its acid). Also decided: chemistry (plastic, acid) runs in a powered chemistry machine, not in any
fire; the electrolyser runs on power; a chip may be bonded with aluminium wire as well as gold; the mining drill
stops when what it digs has nowhere to go; the sorter sorts as a stack crosses its middle; the electric motor
stands upright for a vertical shaft.
Alternatives rejected: a powered furnace that works slowly on a part share (power would stop being the limit).

### Crafting amounts are set for play; chemistry and item masses stay real [0490, 2026-12-17]
The developer's call. **What goes into a work and what comes out follow real chemistry** (galena gives lead and
acid, bauxite aluminium), and **every item keeps a real mass** (it counts where weight is felt: carrying, carts,
rockets and orbits). **A work's amounts are chosen for play:** round and plausible, not balanced to the gram; a work
may lose matter or make it. **Mass is conserved in the simulated world** (water, digging, falls, the matter ledger),
not in crafting.
Alternatives rejected: every work mass-balanced (late recipes become odd numbers and unwanted leftovers, worse with
several outputs, ADR 0488).
Replaces: the habit of sizing work amounts from item masses (ADR 0483's silicon, boule and wafer numbers may be rounded
for play).

### Loose ends closed: no fine cells, one electricity, bots only, shared surveys [0303, 2026-11-30]
The developer's calls. **Fine cells are removed** from the vision and the plan: what breaks loose is a rigid
body (0226); the built chips and loose blocks stay. **Electricity is one logic**, with no voltage tiers.
**AI apes are for play-testing only**, not the finished game. **Surveys and the map's ore are shared by
everyone** for now; parties that share with chosen players come later. **The hammer is the build hammer**
(for building, later); prospecting is the prospecting pickaxe's. **A fire warms the air around it, and the
air warms the ape** (no direct warmth rule). Hostile creatures keep waiting on the story.
Replaces: the vision's fine cells (0078's and 0079's plan beyond what is built), 0009's electric tiers, the
vision's AI players that settle.

### Speed and stability before more content [0463, 2026-12-15]
The developer's call: loading times, in-game speed and the client's stability must all get much better before
more content is added. Until then the work is the bake and the title-to-play load, the frame and tick budgets
(principle 9, `docs/perf-debt.md`) and client crashes and hangs; no new items, creatures, ages or systems.
Replaces: for now, 0096's order of features first and speed in batches.
**The stop on content is over:** the developer asked for the Electric age on 2026-12-17 (0482) and for the space age on 2026-12-22 (0553, 0561 to 0579);
0096's order holds again.

### A factory that scales, and ships built from blocks [0553, 2026-12-22]
The developer's calls. The start keeps GregTech's first builds; after that the factory expands and scales as in Factorio
and Dyson Sphere Program. **About 20 hours in, the player is between the first rocket flight and the landing on Luna.** Mid and
late game is landing on new bodies, placing newly unlocked machines and building spaceships. **A ship's hull is ordinary
blocks in the player's own shape and size; engines, life support, hatches and the like are models of several sizes, as
the doors and the chip fab are, plugged into it.**
Alternatives rejected: ships from ready-made modules alone (no shape of one's own).
Replaces: 0482's "none to orbit" (its other ages still have no hours).
Open: how a build becomes a ship, how it is flown, which parts it must have.

### The story ends with a delivery, and the game goes on (ADR 0687, 2026-12-25)
The developer's call. The Indigenti are desperate, not hostile, and live on a real world the player lands on. The first antimatter
brought to them is the ending; after it the player keeps playing and mends their world by deliveries. Refusing destroys nothing.
Text: `docs/design/lore.md`, "The ending, and the game after it"; the world: `docs/design/indigenti-world.md` (a plan, waiting for the developer's yes).
Alternatives rejected: the monolith taking over the player's factories (it gets the Indigenti no antimatter).
Replaces: the story's ending left open on purpose (0136), and that the Indigenti take the ape's free will.
Open: 0303's "no AI apes in the finished game" still holds for apes; people of the Indigenti are to live in their city.

### One lit street of the Indigenti first, in a world of its own (ADR 0688, 2026-12-25)
The developer said yes to one street with some 30 people, a works and a first delivery that turns the lights on, before a planet of it is made.
It is its own kind of world (`world::CITY`, 254, kept in a save as its generation; `city=1`), as the flat test world is, so no normal world shows it in the
sky or on the map. Its cells are a pure function of the place and its people one of the clock: neither is stored. What a delivery mends is
laid as plain edits, and how far it came is a named part of the save. What the works make is free to take: a world to look at, not to win in. Talk is written lines on cards, sent by a new message (`ToServer::Talk`).
Alternatives rejected: a body in every world (gives the story away); an AI that writes the talk (slow, costly, not the same for all).
Open: whether it feels alive, for the developer to judge; the sun that never sets, their look, the speed on the PC.

## The planet's air

- **One coarse air grid** around the whole planet carries heat, water, pollution and wind; weather is what the cells
  show; radiation uses it for fallout and for the shielding the air gives. Always running for the whole planet inside
  the deterministic tick. Not four grids, not scripted effects [0010]. (Built: sky-weather-and-water.md.)
- The temperature field that survival needs is part of this grid [0010].
- Water is counted from its first version; each substance gets a conservation law in the soak test (none appears or
  vanishes by itself; the player may take water out) [0010].
- Order of building: heat, water and weather are built; pollution comes with burning (`reactive-world.md` stage 3),
  radiation with the Space age [0010, 0301].

## Story, lore and docs

- The story is a living document in `docs/design/lore.md` (the Indigenti, a swarm that binds the first animal to touch
  its monument; a fuel ladder; three systems). `progression.md` is not rewritten until the story is settled [0136].
- Where the swarm's monument and other work stand is open (listed in `lore.md` and `open-questions.md`) [0136].
- Historical ADRs that speak of 0.5 m blocks or the old game record what was decided then; ADR 0033 and the fresh start
  supersede them [0136].
- Anything built from here may not assume structures at the corners. Corners stay a place where the grid folds and a
  test target for the soak and the fixed views [0136].
- The hostile creatures and the exotic resource wait on `lore.md` [0136].

## Open

- How hard pollution and radiation punish, and whether damage can be permanent (proposal: no) [0010].
- The planet's size beyond the standard sizes, if a playtest finds it limiting [0008].
- The block with a window and an inventory for furnaces, and a pass over `crafting.md` [0137].

## No longer holds

- 0136's story ending left open on purpose: settled in outline by the draft of 2026-12-25, "The story ends with a delivery".
- 0482's Space age with no hours to orbit: about 20 hours to between the first rocket and Luna (0553).
- 0001's 0.5 m world block, 16 px per 0.5 m, and its 0.3-1 km planets as the target: replaced by 0033 (1 m blocks)
  and 0021 (planet sizes).
- 0001's "fine 12.5 cm cells (4 per block edge)": eight per block edge since 0033.
- 0002's 0.5 m block fill levels and "a day is about 20 minutes": the day is 1800 s since 0041.
- 0002's "no hot reload": data files reload live (0134).
- 0008's 1 m brush (2 x 2 x 2) as the default dig: replaced by 0017 (bare hands dig and place single blocks; the
  brush stays in the engine for later tools; see mining-and-digging.md).
- 0008's "planet size open at 1 km": see 0021.
- 0009's stone age grouped with the steam age as a starter of about an hour, and Home as a megaproject: replaced by
  0137.
- 0009's power-decision history (a new kind of power every age): replaced in the same ADR by tiered electricity.
- 0009's tiers (LV to Exotic), a megaproject an age (0008, 0009; 0137's POWER!), about 110-150 hours to the moon
  base, an exotic resource after it: replaced by 0301.
- 0301's three ages (Steam, Electric, Space) and its hours (first orbit roughly 10 to 15 in, the Steam Age about
  4): replaced by 0482 (four ages, no hours).
- 0009's electricity in voltage tiers with transformers: replaced by 0303 (one logic).
- 0002's AI players that play on their own, and the vision's troop: replaced by 0303.
- 0033's 12.5 cm fine cells for gases, chiselling and intricate building (0078's and 0079's plan beyond the chips and
  loose blocks that are built): replaced by 0303.
- 0010's "design in progression.md is a proposal" status: the systems stand; the design doc follows the story.
- 0136's roadmap and status-line edits: history only.
