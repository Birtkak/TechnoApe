# TechnoApe – Vision

- **Status:** living document, the ground truth the code must agree with. Rewritten 2026-11-09 for the
  planets game (ADR 0001-0005); nothing of the earlier flat-world game applies.

## One-liner
A first-person survival and automation game on small spherical planets of 1 m blocks: walk around a planet,
dig into it, build factories on it, and fly up to orbit and on to its moon and the other planets without a loading screen.

## The idea
- **Planets you can hold in your head.** Terra is 4 km in radius (ADR 0021): you can walk around it in under
  two hours, see its curve, and reach space by climbing. One planet and its moon first, **Terra** and **Luna** (ADR 0026: each simulated once when the world is
  made, `worldgen.md`); by 2026-12-23 a small solar system to land on: Mars, Venus, Mercury and Callisto, and Jupiter to circle
  (ADR 0174, 0176, 0565, 0567, 0568); since the night after, every planet and round moon of the solar system (ADR 0654).
- **Building and automation with depth.** Minecraft-style building; machines, conveyors, pipes and power with
  depth: multi-stage processing, real choices, factories that grow. Content is designed fresh for
  planets (ADR 0002).
- **A world that reacts.** Blocks are solid and cheap; what is cut loose breaks off as rigid bodies that fall,
  slide and come to rest (ADR 0226). Water and lava are fill levels that flow and pool. The whole loaded area
  keeps running, not just a bubble around the player, and the planet answers what is done to it: burning
  warms it and makes smog, enough water poured makes a sea, a body mined half away pulls less
  (`reactive-world.md`). (Fine 12.5 cm cells are dropped: ADR 0303.)
- **Never alone.** Multiplayer from day one on the home server. AI apes are for play-testing only, not part
  of the finished game (ADR 0303).

## How the game grows (the developer, 2026-12-22)
- **Early, as GregTech:** each new machine is a first build of its own, made by hand.
- **Then as Factorio and Dyson Sphere Program:** the factory expands and production scales.
- **About 20 hours in** the player is between the first rocket flight and the landing on Luna.
- **Mid and late game:** land on a new body, place a newly unlocked machine, build spaceships.
- **Ships are built, not picked:** the hull is ordinary blocks in any shape and size; engines, life support, hatches
  and the like are models of several sizes that plug into it.
- **Travel is a big part of the game, and fun:** minutes, not hours; no launch windows and no sums for the player; flown by hand or by itself, with clear words
  about what a trip needs. Cargo flies unmanned (ADR 0563, 0572).
- **Past the ships:** the space elevator, which is what you need to start making huge spaceships and stations (the developer, 2026-12-23): they are
  built in its yard in orbit and never land. Then a Dyson swarm. Nothing goes faster than light before the way to the third
  star system, the full endgame.

## Pillars
1. **The planet is real.** One continuous sphere (cube-sphere grid, ADR 0003) with radial gravity: every
   block can be dug and placed, terrain comes from a deterministic generator, and the grid's seams are part of
   the world, not hidden.
2. **Crafting is decisions, not lists.** Layered chains, tag-based ingredients so substitutions emerge,
   machines and processes that matter. Depth over recipe count.
3. **Exploration pays.** Biomes, depth and other bodies hold different materials, so going farther and deeper
   opens new routes.
4. **One clean look.** Every block, item and model sits on one pixel grid of 32 px per 1 m block, with
   32x32 pixel textures (16 px until 2026-12-22), so nothing is ever the wrong size. Far terrain is honestly coarser.
   **Clean shapes, worn surfaces** (the developer, 2026-12-22: "PERFECTT. keep these also as a design vision"): a model has a
   clear, well built shape with real joints, bands and fittings, and is painted as if used for years. Wood has streaks of
   grain, stains and a dark ragged foot; stone and leather are mottled, bricks small with dark joints; iron is dark with patches
   and flecks of rust. Cloth, brass, glass and lamps stay clean, as the accents. Machines keep their calm riveted casings
   (ADR 0547). The decoration blocks are the example to follow (ADR 0552).
   Real-time shadows, a sun that circles the planet, dark nights and caves, rich 3D sound.
5. **Runs perfectly on the dev PC.** The frame budget of ADR 0004 holds in every run, and no system may stall
   the frame thread; weaker PCs use lower presets.
6. **Built to be tested by machine.** Bots are ordinary clients: tests drive them by script or live and read
   JSON state and filmstrips back, without anyone at the keyboard.

## Fixed decisions
- Perspective: first person. Blocks 1 m, the player one block wide and two tall (ADR 0033). No finer cells
  (ADR 0303).
- Engine: our own, the Pillars of Simulation Engine (`crates/engine`), Rust + wgpu; gameplay in Rust, content as data files (ADR 0002).
- Grid: equi-angular cube-sphere (ADR 0003).
- Budget: p99 <= 12.5 ms (80 fps; the developer, 2026-12-22), no frame > 16.7 ms, RAM <= 8 GB, VRAM <= 6 GB on the dev PC
  (ADR 0004). Tuned for 4 players.
- Platforms: Windows client, Linux server in Docker on the home server over Tailscale, automatic updates
  (ADR 0005).
- A day is 25 minutes and a year 36 days, 15 hours of play (the developer, 2026-11-30, `reactive-world.md`;
  30 minutes and a 334-day year until that is built). Saves hold only what changed (ADR 0002).
- Feel and rules (ADR 0008, detail in `fundamentals.md`):
  - **Tools are brushes:** a dig or place is one 1 m block (ADR 0033), better tools carry bigger brushes; the
    build hammer drags out lines, walls, floors and shapes (ADR 0017).
  - **Survival is harsh:** food (drinking is folded into it, 2026-11-30), temperature and air. Every need
    starts as a chore and ends as a factory.
  - **The planet's facts are rules:** the sun and time zones (dark, cold night side; solar power follows the
    sun), a finite planet (deposits run out, scars show from orbit), real orbits (things can orbit; cargo can
    be shot to Luna).
  - **No megaprojects for now** (the developer, 2026-11-30, ADR 0301): whether a milestone gets a
    planet-scale build is decided at that milestone. Decided for one, between spaceships and a Dyson swarm
    (2026-12-22): the space elevator, built as a draft (ADR 0577), in `../decisions/items-and-crafting.md`.
  - **Planet size is a parameter:** 4 km as standard (the default again, 2026-11-30), 8 km for the huge one
    (ADR 0021).
- **Ages (the developer, 2026-11-30 and 2026-12-17, ADR 0301 and 0482; `progression.md`):** **you are an ape** that starts with bare
  hands. Four ages are tracked: **Steam** (flint, fire, copper, then steam and cogs), **Electric** (it ends at
  the Compute Box), **Compute** and **Space** (it begins with the rocket); no hours per age but about 20 to
  the stretch between the first rocket and Luna (ADR 0553), the pace is found by playing; after the space elevator the rest is decided then. **Electricity is one logic** (ADR 0303): no voltage tiers. **Released steam
  returns as rain.** Late in the game a **whole planet can be mined out and drained** (ADR 0009).
- The planet's air (ADR 0010, detail in `progression.md` and `reactive-world.md`): a **water cycle, weather, pollution and
  radiation** run for the whole planet, not only around players.

## Open design questions (decide when they become relevant)
- What the Dyson swarm is and gives, and what the two other star systems hold.
- Decided in ADR 0027: Terra has animals and hostile creatures. (The journal is open from the start, ADR
  0302; it no longer fills in by doing and seeing.) (The 8 cube corners were to hold something made; dropped by ADR 0136.) What the hostile
  creatures are is open (`open-questions.md`).
- **The story** (`lore.md`, 2026-11-16): the Indigenti's swarm binds the first ape to touch its monument;
  three systems (Sol, Alpha Centauri, the Indigenti's star) and a fuel ladder of chemical, fusion and
  antimatter (the first two are in the game). The ending was settled in outline on 2026-12-25: the first antimatter brought to the
  Indigenti lights their city, and after it their broken world is mended by deliveries without end (`indigenti-world.md`). Not built.
- How fast needs drain, and what death costs (proposed in `needs.md`); how the ape carries (`items.md`).
- Magic or wands: dropped for now, may return later.
