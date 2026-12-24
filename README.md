# TechnoApe

A first-person survival and automation game on small spherical planets of 1 m blocks. You start as an ape with bare
hands, build up from flint and fire to factories, and fly a ship you built yourself to orbit and on to other worlds,
with no loading screen in between. It runs on its own engine, the Pillars of Simulation Engine, written in Rust + wgpu,
and is multiplayer from the first version: singleplayer is a local server.

[![The concept trailer: nine stills](docs/media/trailer.png)](docs/media/technoape-trailer-720p.mp4)

**[Watch the two-minute concept trailer](docs/media/technoape-trailer-720p.mp4)** (720p, 25 MB). It is a
concept cinematic of where the game is headed, not gameplay footage.

## In the game

Recorded from the game itself, as it runs today.

| | |
|:---:|:---:|
| ![Terra turning, day into night](docs/media/terra.gif) | ![Clouds and their shadows over a desert](docs/media/clouds.gif) |
| **Terra**, baked from a seed, turning from day into night | **Weather:** clouds and their shadows drifting over a desert |
| ![The aurora](docs/media/aurora.gif) | ![Luna turning through her phases](docs/media/luna.gif) |
| **The aurora**, drawn from the planet's magnetic field | **Luna:** craters and maria, turning through her phases |
| ![Mars turning](docs/media/mars.gif) | ![Jupiter turning](docs/media/jupiter.gif) |
| **Mars:** rust highlands, canyons and ice caps | **Jupiter**, the banded giant the moons circle |
| ![A volcano erupting at night](docs/media/volcano.gif) | ![A lava lake's cracked crust](docs/media/lava.gif) |
| **An eruption** at night: the crater's lake, and lava running down the cone | **A lava lake:** a dark crust broken by glowing cracks |

## How the world is simulated

Rivers carved by the bake, a weather model that runs whether anyone is near or not, lava and water as one
counted fluid, gravity from real masses, ledgers that never make matter from nothing: the systems
under the game are explained in **[How the world is simulated](docs/simulation.md)**.

## Status

In development since 2026-10-21, and on its own engine since 2026-11-09 (the first version, a flat world, was
set aside for planets), by one developer working with Claude Code. This is a personal project shown
as it is: there are no releases, the code changes daily, and nothing here is promised to work on your machine.

## Roadmap

The full plan, with dates and the decision behind each step, is in
[`docs/plans/roadmap.md`](docs/plans/roadmap.md). The story is in [`docs/design/lore.md`](docs/design/lore.md).

### Done

| Area | What is built |
|:-----|:--------------|
| **Engine** | Rust + wgpu from scratch · cube-sphere planets of 1 m blocks · streaming and meshing on worker threads · ray-traced light with coloured block light and soft shadows · TAA, FSR 3 and DLSS |
| **Terra** | Baked from a seed: plates, mountains, erosion, rivers and lakes, climate, biomes · seasons, live weather, lightning · forests, crops, herds of animals, wolves at night · a night sky with the Milky Way |
| **The Monolith** | A dark tower 1,000 m tall near the start of every new world, carved with signs that glow · nothing can dig it or get in |
| **The deep world** | Mantle and liquid metal core · gravity and pressure from each body's mass · rock that forms by pressure and heat · lava tubes, fissures and karst caves by rock |
| **Volcanoes and impacts** | Living volcanoes whose lava runs and freezes · meteorites from pebbles to planet killers, with craters by the real scaling law |
| **Fluids, heat and air** | Water, lava, oil and molten metals as one counted system · ground water, snow and ice · each body's own air, breathed, burnt and warmed, and thinner with height until breath, fire and sound fail · radiation and solar storms |
| **Finding ore** | Set a pick or hammer to the ore you want and strike rock: it answers "Iron 200m EAST, 21m DOWN" · a prospecting drill, a gravimeter and a survey satellite for what lies deeper |
| **Survival** | Digging along a rock's own cracks, rubble and falling roofs · hunger, breath, body temperature, clothes and armour · farming, fish, cooking · building and decoration blocks, and any shape cut from a block |
| **The Steam Age** | Flint, fire, copper, bronze, iron and steel · boilers, shafts, cogs and pipes · rails and carts · a steam jetpack, drill and grapple gun · the first circuit |
| **The Electric age** | Generators, cables that lose power and melt, pole lines · machines in lines, assemblers, belts, sorters and funnels · a machine works whose parts the bigger machines need · chemistry, oil, aluminium · silicon to chips to the Compute Box · quarries, silos and trains that run themselves · power up to a uranium reactor |
| **The Compute age** | Batch machines and the rocket works · thirty rocket parts, from turbine blades to the engine core |
| **Orbit** | Unmanned rockets · survey, mapping, weather, relay and power satellites, on orbits of any shape · a space station to live in, where ships dock and refuel · cargo routes between worlds · ships that stay in orbit with their engines off |
| **Spaceships** | Built of blocks in any shape, flown by hand or by autopilot · fuel tanks that join into bigger ones, a loader that fills them from belts · a checklist and a countdown before lift-off · a check of the ship's balance, side thrusters, a landing view, cockpit dials, saved ships · kerosene and fusion engines, life support, airlock hatches · Luna in 5 minutes, Mars in 20, Jupiter in 15 on fusion |
| **Danger in space** | Meteoroids, hull leaks to patch and solar storms, always with a warning and never while someone aboard is logged off |
| **Airships** | A bag of cloth in any shape over a burner, with a deck of blocks under it · propellers to steer · hydrogen, which lifts better and burns |
| **Across worlds** | A camera drone to look round a far base · factories that run while nobody is there · flying robots that carry, build and repair · a space elevator built in five stages, with a shipyard at the top for ships too big to ever land |
| **Map and HUD** | One map for all that is far away: every world as a globe, down to single blocks, with your ships, builds, waypoints and trips · a minimap · a Factory view: what is made and used a minute, and which machines stand still and why |
| **The journal** | A quest book with a page for everything, ticked off as you go, and one main path from flint to the space elevator |
| **Multiplayer** | Authoritative dedicated server · the same world from one seed on Windows and Linux · client prediction · scripted bots · recordings that replay to the same state · saves of what changed |
| **Tools** | The Studio for textures, models, effects and sounds · a gate of tests, a 50-bot soak, a speed guard and fixed viewpoints · playtests that start at any age, or in a huge factory (`/start`) · bug and idea reports written in the game (F9) |

### The worlds

| World | What it is | What it gives |
|:------|:-----------|:--------------|
| **Terra** | Home: seas, forests, deserts, ice caps | Everything up to the first rocket |
| **Luna** | No air, low gravity, craters and lava tubes | Helium-3 for fusion, titanium, thorium, rare earths; a mass driver that throws cargo home |
| **Mars** | Thin air, rust highlands, dust storms | Perchlorate salt, and rocket fuel made from her air and buried ice |
| **Venus** | 92 bar of CO₂ at 460 °C | Metal frost on the peaks: lead, and bismuth for superconductors |
| **Mercury** | No air, 346 °C at noon and -184 °C at night | Samarium and cobalt for the robots' magnets; a solar furnace |
| **Jupiter and Callisto** | A gas giant to circle, and her icy moon to land on | The view, so far |
| **Ceres** | A small dark world with patches of white soda | Soda that makes glass melt sooner, and water in the clay |
| **Phobos and Deimos** | The two rocks that circle Mars, 200 m through | Wet rock: water, so fuel, right beside Mars |
| **Pluto and Charon** | A heart of nitrogen ice, red highlands, and a moon that always hangs in the same place | Methane ice for rocket fuel |
| **All the rest** | Saturn, Uranus, Neptune and every round moon, 37 bodies in all | Read the map |

Most of the space part was built on 22 and 23 December 2026 and has hardly been played: expect its numbers to change.
The Monolith, Venus, Mercury and the worlds under Callisto in this table are only in worlds made since then.

### In work

Being built, or waiting to be checked and merged:

- [ ] **The whole solar system:** every planet and every round moon as a world, with a few of the small ones
- [ ] **Gas giants you can sink into:** Jupiter's air real all the way down, with winds, storms and lightning
- [ ] **A restless Venus:** eruptions, plumes and sinking crust, with the dangerous vents marked on the map
- [ ] **More life on Terra:** seventeen more animals, with birds that fly
- [ ] **Music** for every world, and the sounds of each place
- [ ] **A rover** for two, for Luna and Mars
- [ ] **The shipyard's cranes** build a whole ship from a saved plan
- [ ] **Flying by hand**, walking about during a long flight, and ships that break and leave a crater when they crash
- [ ] **Smog** from what burns
- [ ] **Waving, pointing and sitting**, and a photo mode
- [ ] **Casings that join** into one smooth wall

Still to be seen running: the camera drone in flight, docking at the station, a storm on Mars and the trips to other
planets have so far only been tested by machine.

### To do

- [ ] **Pace and balance:** a playthrough from bare hands to the first rocket, aimed at about 20 hours
- [ ] **Speed:** winning back frame time, over forests first
- [ ] **More ways to find ore:** the pan, and a core drill with a survey you can turn in 3D
- [ ] **A world that reacts:** waterfalls on rivers, a sea that rises with its water
- [ ] **A Dyson swarm**, the next giant build after the space elevator
- [ ] **Antimatter engines**, the last rung of the fuel ladder
- [ ] **Two more star systems**, with nothing faster than light before the way to the last one
- [ ] **Later:** hostile creatures, blasting

### The ages

The game is played through four ages. What comes after the space elevator is being decided step by step.

| Age | From | To |
|:----|:-----|:---|
| **Steam** | Bare hands, flint, fire, copper and bronze | Shafts and cogs, iron and steel, machines that work alone, the first circuit |
| **Electric** | Wires, generators, machines in lines | A factory that processes ore, chemistry, big power, silicon, the Compute Box |
| **Compute** | The Compute Box built into machines | Metal and ore by the batch, engines and hulls, the first rocket |
| **Space** | Satellites and a station | A ship of your own, Luna, fusion, the planets, robots, the space elevator |

## Build and run

Windows 11 with a recent discrete GPU is what it is built and measured on. With Rust (stable) installed:

```
cargo build --profile play
target/play/technoape.exe
```

The title menu opens; Singleplayer makes a new universe (the first bake of a new planet takes one to three minutes by its size, once per seed).
Keys, chat commands and the arguments that run the game off-screen are in `docs/playing.md`.

`cargo test` runs the logic tests. `bash tools/check.sh fast` is the gate the project holds itself to: tests,
a 50-bot soak and its replay, a speed guard against a frame budget of 12.5 ms (80 fps), and fixed viewpoints.

## Layout

| Path | Purpose |
|------|---------|
| `crates/engine` | The engine: the world on a cube-sphere grid, the bake, meshing, streaming, the player protocol. No window, no GPU |
| `crates/server` | The authoritative world; the dedicated server binary |
| `crates/client` | Window, renderer, sound, the game itself, benchmark runs |
| `crates/bot` | Windowless scripted players, for tests |
| `crates/studio` | The Studio: the project's own tool for textures, models, effects and maps |
| `data/` | Content as data: blocks, items, rocks, minerals, caves, bodies, creatures, machines, satellites, textures |
| `docs/design/vision.md` | What the game is: the ground truth |
| `docs/decisions/` | What has been decided and why, by topic; `INDEX.md` resolves every "ADR NNNN" cited in code |
| `docs/plans/roadmap.md` | What is done, what is in work and what comes next |
| `CLAUDE.md` | The working agreement between the developer and Claude Code |
| `prototypes/` | Throwaway spikes, each with a README of its question and measured answer |

## How it is made

Most of the code is written by Claude Code under the developer's direction; `CLAUDE.md` is the agreement they
work to. Every change to the engine is read by a reviewer that did not write it, a bug is fixed with a test
seen failing first, and performance is measured, not assumed.

## Licence

No licence is granted. The source is here to be read; all rights are reserved by the author. The trailer page
loads three.js (MIT) and the Syncopate and IBM Plex Mono fonts (SIL Open Font License).
