# Physics and destruction

What moves as a solid thing, how it breaks, and what an impact does to matter. Loose blocks falling cell by cell
stay in [mining-and-digging.md](mining-and-digging.md) - Loose blocks fall; this document is everything that moves
as a body.

## The developer's calls

### One rigid-body physics for everything that moves; impacts melt, boil and throw [0226, 2026-11-26]
The developer's call, asked before destructive physics and a meteorite playtest, with vehicles and spaceships to
come as multiblock structures:
- **One body model.** Every moving solid is a *body*: its own small block grid with an f64 pose (position,
  orientation), velocity and spin, mass, centre and inertia summed from its blocks' densities. It falls under every
  body's gravity (the same pull as the player's, `phys::pull`) and collides with the planet's grid and with other
  bodies. Ejecta, cut-off ground, vehicles and ships are all bodies; a body at rest on the ground may rejoin the grid.
- **Our own solver**, not a library: built on the grid like player physics, server-authoritative and deterministic
  from the seed. Its first version is a prototype that must pass a stack of 10 blocks, a 1000-block ship at rest,
  500 ejecta, a crash, and one hash on every run, with its ms per tick.
- **Bonds break by impulse and by load.** Each pair of touching blocks has a bond strength from its materials; hits
  break bonds by impulse, weight by load (an overhang too long snaps). What is cut off becomes its own body.
- **The planet's ground takes part.** Ground that loses its bond to the rest (by digging, impact or load) becomes a
  body, falls, and rejoins the grid at rest; this realises the collapse ADR 0079 designed.
- **The meteorite playtest** makes a crater of about 30 m from the impactor's mass and speed. Each material has its
  melt and boil points and heats (data, `data/blocks.toml`); what melts keeps its matter as a hot liquid that freezes
  back to that matter's solid (sand to glass); what boils goes into the gas cells (ADR 0191) as hot vapour that cools
  and falls back; loose and shattered blocks are thrown as bodies on arcs and land as a rim and blanket. Matter is
  counted: nothing vanishes.
Alternatives rejected: Rapier (a custom collider for the cube-sphere ground and a slower deterministic mode for
what our own solver gets by construction); bodies that only split when mined (a ship could never crash apart).
- **Players walk on and inside a moving body** in its own frame, as on the ground, while it flies or turns.
- **A body holds up to about 100k blocks** (a large ship or a station, some 50 x 50 x 40 m), kept in chunks, collided
  coarse to fine.
- **At rest, debris snaps and builds stay:** ejecta and broken ground at rest snap into the grid, each block to its
  nearest free cell, counted; a body built as a vehicle never rejoins the grid, it sleeps.
- **The meteorite is set off** from the F10 playtest menu (a fixed distance ahead, a countdown), by `/meteor [size]
  [speed] [angle]` at the crosshair, and headless by `run=impact`.
- **The order of the work:** the solver's prototype; bodies in the engine and on the wire; bonds; the meteorite;
  melts and vapour as matter.

## No longer holds

(Nothing yet.)
