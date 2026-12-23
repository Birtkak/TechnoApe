# The core drill and the survey: seeing the ground before digging it

- **Status:** research and proposal, 2026-11-30. The developer's call the same day: the core drill is the
  game's dedicated ore-searching mechanic; it must be intuitive (compact explanations, a good ponder guide,
  good UI), and what it gives is a 3D picture that can be turned and looked into, to plan the digging.
  Nothing here is built (2026-12-23); the prospecting drill (ADR 0478) and the gravimeter (0511) are, and do part of it. Written from what is known of real exploration and other games, not a fresh search.
- Builds on: `prospecting.md`, ADR 0063 (ore bodies), 0095 (halos), 0239 (guides: the CPU diorama), 0030
  (waypoints), 0241 (the map's modes).

## What to learn from
| From | What it does | What to take |
|---|---|---|
| Real drilling | every hole is logged as a strip; holes on a line make a section; software (implicit modelling) grows an ore shell from the hits and bounds it by the misses | the shape is **inferred from holes**, and a miss is information |
| Deep Rock Galactic's terrain scanner | a small 3D model of the cave, turned with the mouse | loved because it is a toy: instant, readable, no menus |
| Subnautica's scanner room | a hologram of the sea bed with blips, standing in the room | the picture is a thing in the world that friends stand round |
| Eco's core samples | a core lists the layers under a spot | the core as an item; but a list is not a picture |
| Create's Ponder | a small scene plays a mechanism step by step, scrubbed back and forth | we have it: guides (ADR 0239) |
| Vintage Story's pick | a text line of "traces" to "rich" | what to avoid for the main mechanic: words, not a picture |

## The loop
**Drill, look, guess, drill again, dig.** Each hole costs rods and time; the survey shows what the holes
prove and how unsure the rest is; the player chooses the next hole to shrink the unknown, and stops when they
know enough to sink a shaft. The skill is spending few holes.

## The drill
- A block set on the ground. **Hand drill** (steam age's start): hold use to crank, 1 m a second, 30 m.
  **Steam drill**: fed charcoal and water, runs alone, 100 m. **Electric drill**: the crust's floor, later
  the mantle. A rod every 10 m, the bit wears by the rock's hardness.
- Its window while drilling: the **strip grows live**, a metre at a time, in each block's own colours, beside
  the depth, the rods left and the bit. The drill's sound follows the rock (soft soil, hard granite, a ring
  on ore, a rush where it breaks into a cave), so it reads with the window closed.
- It can be stopped at any depth; the core is as long as the hole. It leaves a capped collar on the ground,
  no diggable hole.
- A **core** is an item: its tooltip is the strip, small. Cores are kept, traded, stolen.

## The survey: a 3D picture built from what was measured
Opened at a **survey table** (a block: a workbench with a rack for cores), and from the map.
- **What it shows.** The land's surface over the area as a ghost relief; every core as a column at its true
  place and depth, drawn thick enough to read; and the game's **honest guess** from them:
  - an **ore hit** is a solid piece of the body, as thick as the core passed through;
  - **stained rock** in a core is a bubble round that depth: "ore lies in this shell, 3 to 8 m out". Two
    holes' bubbles cross in a ring, three in a spot: the search narrows by eye;
  - **two hits of one layer** are joined by a pale sheet, so a seam's dip and thickness show;
  - **a clean miss** cuts the guess back: no ore within the halo's reach of that hole.
  Solid is proven, pale is inferred, dithered is unknown. The true body is never shown; more holes sharpen it.
- **Looking.** Drag turns it, the wheel zooms, a **slice** (one drag) cuts it level or upright, a legend
  switches metals on and off. It is a toy first: it opens turned, in under a second, with nothing to set up.
- **Planning.** Click a point inside it: a **dig mark**. It says "42 m down, 6 m north-east of the drill",
  estimates what is there ("about 800 to 2,400 ore blocks"), and becomes a waypoint in the world with its
  depth (ADR 0030), so the shaft goes where the picture said.
- **One picture for every instrument.** The pickaxe's strikes land in it as bubbles (a band is a shell), the
  thumper's section as a curtain, the satellite's pass as paint on the surface. The map's ore layer is this
  survey seen from above: in survival only what was surveyed, in creative everything (the developer's call).
- **As a hologram.** With electricity the table gets a projector: the same picture stands over the table in
  the world, everyone round it sees it and can turn it and set marks. Before that it is a window.

## How it is taught
- **Three guides** (ADR 0239's dioramas), each under 20 seconds, opened with the guide key on the drill, a
  core or the table: *Drilling a core* (place, crank, the strip grows, take the core); *Reading a core*
  (stained rock means ore is near; the bubble appears); *Three holes find a seam* (the bubbles cross, the
  sheet joins, the dig mark goes in).
- **One line each** in the tooltips ("Drills a core: a picture of the ground below"). The legend is always on
  screen. The first core a player takes opens the survey once by itself.
- No text read-outs anywhere that a picture can say it.

## For the engine
- Drilling reads the column under the drill (`World::generated_under` with edits): no simulation.
- A survey is a list a player (or a table) holds: holes (place, strip of block ids), strikes, marks. Saved
  with the world, sent to its owners; small.
- The guess is geometry on that list (shells, sheets, cut-backs), made on the client off the frame thread.
- The picture can start on the guides' CPU diorama (orthographic, z-buffered, pixel look, about 1.8 ms a
  frame open): turning is a new yaw and pitch, pale and unknown are dither patterns. No renderer change. The
  in-world hologram is the one part that needs the renderer.

## Stages
1. The hand drill, the core item, the live strip and its sounds; the first guide.
2. The survey table and the 3D picture of cores alone: turn, zoom, slice.
3. The guess (bubbles, sheets, cut-backs), dig marks as waypoints, the estimate; two more guides.
4. Strikes in the survey; the map's ore layer; steam and electric drills.
5. The projector's hologram in the world.

## Decided by the developer, 2026-11-30
- **The game guesses:** the survey draws what the holes prove and infer (bubbles, sheets, cut-backs), marked
  as proven, inferred or unknown.
- **The first drill is held to crank.**
- **The hologram in the world comes with electricity.** Until then the survey is the same 3D picture in the
  survey table's window (turn, zoom, slice, dig marks, the guess: all of it), so the drill is fully useful
  from the steam age's start. Electricity only moves the picture out of the window into the room.
- **Surveys are shared by everyone on the server for now.** Later: parties, where a survey is shared only
  with chosen players.
- The hand drill's rods are **bronze** (iron comes at the Steam Age's end, after the first drill); the steam
  and electric drills' rods are steel.
