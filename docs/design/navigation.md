# Finding your way: coordinates, the compass, waypoints, the map

- **Status:** parts 1 and 2 built 2026-11-11 (ADR 0030); part 3, the globe map, built and merged 2026-11-13
  (ADR 0077, with waypoints in survival); part 4 (the attitude ball) is a proposal; ships
  climb to orbit and find their way by autopilot since 2026-12-22 (ADR 0572).
- The developer's question: block coordinates as in a flat world do not fit small spinning planets with a
  moon and the space between. What then?

## The rule
A place is named the way a planet names it: **a body, a latitude, a longitude and a height.** It stays true
while the body spins and travels, reads the same on Terra and Luna, and a player can say it aloud. The
grid's own numbers (face, column, layer) stay in F3 for finding bugs.

- **North is the axis the body spins about** (its +z, `engine::sky`). So the sun rises in the east, the
  pole star stands still, and a compass means something.
- **Longitude 0 runs through the spawn** on Terra, the first Home. On a moon it runs through the middle of
  the face it keeps turned to its planet, so 0° on Luna is "under Terra".
- **Height** is over the body's mean radius. Over the sea follows when the sea level has a clean number.

## 1. Where you are (built)
"Terra 12.4 N 48.1 E 37 m up" stands in F3's Position group, and in creative under the compass with the setting "Coordinates in creative" on
(off by default since 2026-12-26, [draft]: that line otherwise says only what is new or harms, decisions/player-and-feel.md).

## 2. The compass and waypoints (built)
- **The compass** is a strip top middle: 60° either side of where you look, a tick every 15°, the four
  winds by letter, north in the accent colour.
- **A waypoint** is a name at a place on a body. It is made and edited from the globe map (ADR 0476): two
  quick clicks make one there, a click on one opens its card (Edit, Hide, Delete), a button marks where you stand.
  The map lists those of the world it shows; Pause > Waypoints opens the list of all of them, nearest first, with a
  Hide/Show button beside each and New waypoint here for one at your feet (ADR 0533). It shows in the world as its icon with its
  name and distance (the nearest sixteen), and on the compass at its bearing, held at the strip's end
  when it is further round. Kept beside the save, as the player's own notes.
- **Every friend on your world is on the compass** (2026-12-26), a small figure in the colour of their pings, from any distance over 8 m; look their
  way (within 6°) and the line under it says who it is and how far. K switches them off with the waypoints. The map's list has them under
  the world they are on, nearest first, in the Land and Travel views; a click turns the globe to one, whose card makes a waypoint there.
- **A waypoint's page** (ADR 0036): Edit on the map or a click in the list opens it, to type its name, pick its colour (twenty), its icon
  (diamond, square, plus, ring) and where it shows: on its own body (the default), always (from Luna or
  space too), or within 0.5 to 100 km of it. K (rebindable) switches the marks off and on, all but the Death mark and a machine picked in the factory view; the
  row "Waypoints shown" at the top of the waypoint menu holds it.
- **Survival has the waypoints and the compass; the coordinates are earned** (the developer, 2026-11-13,
  replacing 2026-11-11's "all three earned"): survival drops, sees and uses waypoints (the globe map, ADR 0077,
  the compass strip); where you are in numbers comes with the first tool that gives it (and F3 has it; creative by a setting).

Still to do here: a "Home" mark set by the first bed or base, sharing a waypoint in chat, and the tool itself
(crafting: a lodestone needle in the stone age is the obvious first).

## 3. The globe (proposal; after the bake)
A flat map lies about a small sphere, and the bake already holds the planet as a map with its coarser
copies. So the map is **a globe you turn**: drag to spin it, scroll to come closer, click to set a
waypoint, your own place and heading marked on it.
- It fills in as you see the world (learning by seeing, ADR 0027): land you have walked or looked over
  from a height is drawn, the rest is bare. Climbing a mountain or reaching orbit is how you chart.
- Layers come with their systems: height first, then biomes and rivers (W3, W5), what you built, ore you
  found, and from the EV age the survey satellite's view of everything.
- Luna gets its own globe; from orbit both show at once.
- Cost: it is the bake's coarse map as one textured sphere, no chunks, so it can open in a frame.
- Open questions for the developer: is the globe a tool to be made (proposed: yes, paper and ink in the
  stone or steam age), and does a map made by one player show to their friends?

## One map (built 2026-12-23, first step)
The map is one screen with many uses (the developer), so the game does not grow a screen for each. **What is far
away is on the map; what is in front of you is clicked in the world.** It has three parts that stay where they are:
the views along the top (Land, Travel, Ore, Weather, Factory, Launches), the list of worlds and what is on them at the left, and the
card of the thing picked at the right, with only what can be done to it. The wheel goes from a base to the planet
to all planets.
- A ship's map key opens it in Travel: how long to each world, or what is missing, and Fly here. A world out of reach is grey, one without a way back yellow, the rest white (not in their own colours there).
- There a click on the ground picks where to land: the nearest even ground, shown as wide as the ship.
- Launches is mission control: every launch gantry, what it lacks, holds and flies to, what is under way and in orbit. Using a mission control opens it.
  A gantry is set there by who stands at its mission control, or from anywhere with a relay satellite over that world.
- A gantry that belts keep filled is a cargo route: stopped or sent to a certain landing pad on its card, drawn from world to world in the system view.
- Land lists the camera drones and the player drones (**Take control** on the card, [draft]); one is looked through from its card at a lit drone console, or by relay satellite. Machines are only looked at from the map until a relay satellite is up.

## 4. Out in space (proposal; with the jetpack and the climb to orbit)
North means nothing between bodies. There the strip gives way to **an attitude ball**: a small sphere that
turns with you, marked with where Terra, Luna and the sun are, your waypoints, and the way you are moving
and its opposite. It is what makes a landing on Luna something a player can fly by hand.

## Checks
- `nav.rs` tests: latitude, longitude and bearings against the spin axis; the waypoints' file.
- `hud.rs` tests: north in the middle when facing it, a waypoint at its bearing, the strip across north.
- A scripted run: drop a waypoint, walk, drop another, see both, remove one; the file beside the save.
