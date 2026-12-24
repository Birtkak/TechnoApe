# How the world is simulated

TechnoApe's planets are small, about 8 km across for a new Terra, but almost everything on them is worked
out rather than painted on. Two rules guide the design:

- **One general physics over special cases.** Water, lava and oil are one fluid system with different rows of
  data, not three features. Ice, water and steam are one substance in three states. Lava, a campfire and the
  rock under your feet all warm things by the same heat rule.
- **Real astrophysics, no fakes.** Gravity, orbits and magnetic fields come from masses, sizes and
  distances. When a number feels wrong in play, the fix is to change a body's make-up, never to bolt a fudge
  factor onto the physics.

There is one exception, and it is what makes a whole planet affordable. Something nobody has touched, like the
open sea or a crater's lava lake, is described by a formula and stored nowhere. That formula has to be the
state the simulation would settle into anyway, and the tests hold it to that: store a patch, step it, and
nothing moves. Touch it and it becomes counted matter that the simulation moves.

This page walks through the systems that are built and running today. Each section links to the design or
decision document behind it. Things not built yet are marked **Coming**.

---

## Real gravity and orbits

![Luna turning through her phases](media/luna.gif)

Every body is a row of data: its size, how much iron is in its core, how hot its inside still is, and the
density of crust, mantle and core. Mass, surface gravity, field strength and orbital periods all follow from
that row and one constant of gravity. Nobody sets a pull by hand.

- **One G, a little strong.** The constant is chosen so that Terra pulls 19.62 m/s², twice Earth's gravity,
  because that felt right on a small world. Luna has the real Moon's make-up and comes out at 3.6 m/s². Mars
  comes out at 0.43 of Terra's pull.
- **Kepler's periods.** Planets and moons travel fixed circular rails, which are pure functions of the
  clock, so every machine agrees on where they are. The period of each rail comes from Kepler's law and the
  real masses. With a 30-minute day, Terra's year comes out at about 334 days, Luna's month at about 24, and
  the seasons follow from a 25° axial tilt.
- **Everything else falls for real.** A player, a falling rock or a thrown lava bomb feels the summed pull of
  every body, not just the nearest one.
- **Perfect eclipses.** Luna is 3.7 times smaller than Terra and 30 Terra diameters away, the same ratios as
  the Moon and the Earth, so she exactly covers the sun. Eclipses are not scheduled. They happen when the
  geometry lines up, about seven solar and five lunar a year, and a totally eclipsed moon glows copper red.
- **No tides.** At the real masses Terra's tide would be half a millimetre, so the sea simply stands still.
- **No loading screens.** In creative flight you can rise from the ground into orbit, cross to Luna, land and
  come back without a loading screen. In a world made from generation 38 on, 37 bodies circle in the sky: the
  eight planets, Ceres, Pluto, every round moon and a few small ones (seven bodies in older worlds). Each one loads when it is close enough to matter, or from the start where a machine runs on it.

- **Ships and satellites.** A ship is a rigid body made of its blocks: climb, hover, landing, weight, thrust and propellant are real. The
  crossing between two bodies is the one thing that is not: a smooth path that takes minutes. Satellites keep to real orbits by the clock, and the
  space elevator's ribbon is as long and as strong as the body's own pull and spin ask.

Depth: [`decisions/bodies-and-orbits.md`](decisions/bodies-and-orbits.md).

---

## The planet bake

![Terra turning, day into night](media/terra.gif)

Noise can't make a river that runs downhill to the sea, a valley that river carved, or a desert in a
mountain's rain shadow. So a new world is **simulated once, when it is made**, over a coarse map of the whole
planet. This step is called the bake, and its result is saved with the world.

The stages run in order, and each one reads the results of the ones before:

1. **Plates.** Eight to fourteen tectonic plates, each moving its own way. Fold belts and volcanic arcs rise
   where plates meet, rifts open where they part, and old worn shields sit far inside them.
2. **Uplift against erosion.** Rivers wear the land down while the plates push it up, solved from a coarse
   32 m grid down to an 8 m one. This gives the heights, the drainage network, lakes and canyons.
3. **Sea and coast.** Shelves, beaches, and cliffs where hard rock faces open sea.
4. **Climate.** The same air model that runs the live weather (below) is run through a whole year on the
   finished land. That year sets each place's temperature, rain and wind.
5. **Ground water and life.** A water table is solved from rain and rock permeability. It floods caves below
   it and feeds springs. Fifteen biomes, from ice and tundra to rain forest and warm reef, are chosen from
   temperature and rain.
6. **Rock and ore.** Rock provinces and layers come from the plate history. Ore bodies are counted objects,
   each with a host rock, a shape and a tonnage, so prospecting means reading the land.

All of it follows from the seed. The same seed gives the same planet, bit for bit, and worlds made by an
older version keep generating exactly as they did. Luna, Mars and the icy moon run their own lists of
stages: craters by surface age, maria, lava tubes, dry river beds, ice caps.

**How long:** about 3 minutes on the development PC for the default 8 km Terra (172 s, measured 2026-11-28). That happens once per
seed, and the map is kept on disk. The small 500 m planet behind the title menu bakes in about 24 seconds.

**Coming:** soil as its own stage, and living plants that grow and spread. Depth:
[`design/worldgen.md`](design/worldgen.md), [`decisions/bake-and-landforms.md`](decisions/bake-and-landforms.md).

---

## The deep world

![The aurora](media/aurora.gif)

There is no bedrock. The block grid carries on down through the crust and the mantle with no seam. Blocks
shrink smoothly from 1 m at the surface to about 0.7 m at the mantle's floor. That floor sits at 0.71 of the
planet's radius, about 1.2 km down on the 4 km test planet. Under it lies a sea of liquid iron and nickel.
The figures below are for that 4 km planet.

- **Pressure** is the weight of everything above: rock weighed by its zone's density, water and air, under
  the gravity inside the planet. It reaches about 10 MPa at the bottom of the crust and over 80 MPa at the
  mantle's floor.
- **Heat** rises with depth along a geotherm, the steady conduction of heat out of a sphere, set per rock
  province. Under a volcanic arc the rock reaches about 300 °C at 650 m down.
- **Rock formed by pressure and heat.** The mantle's rocks change where pressure and heat say they should:
  olive peridotite, then deep-blue ringwoodite, then brown bridgmanite. Each boundary moves with the
  province's heat. Diamond forms only in the ringwoodite under the cold provinces.
- **The metal sea** glows, lights the shaft that reaches it, and burns anyone who steps in.
- **The magnetic field** is derived from the liquid core: how much of the core is liquid, how fast the planet
  spins, and how hard a partly frozen inner core stirs it. Terra's field is 1. Luna's is effectively zero.
  Mars, with an all-liquid core that doesn't churn, has none. The field draws the **aurora**, an oval at 70°
  latitude that would widen toward the equator and dim as the field weakens.

**Coming:** mining the liquid core. Draining it will weaken the field, and the planet will pay for that with
a fading aurora, radiation at the surface, and air and water leaking away. Depth:
[`design/deep-world.md`](design/deep-world.md), [`design/planet-model.md`](design/planet-model.md).

---

## Fluids

Water, lava and oil are **one counted, conserved system**. A block of fluid is 4,096 whole units, so no
rounding drift can create or lose water. Each fluid is a row of data: density, viscosity, freezing and
boiling points, heat, and what it reacts with.

- **The rule underneath:** shallow water on the gaps between solid blocks. Each link between two columns
  carries a velocity and speeds up down the slope of the fluid's surface, under the body's own gravity. Water
  has momentum and makes waves, and a dam break on a low-gravity moon runs slower by the square root of the
  ratio of the pulls. Only disturbed water is simulated. Calm water is laid exactly level and goes to sleep.
- **Layers by density.** One gap can hold up to four layers. Oil floats on water. A denser fluid poured on a
  lighter one sinks through it at a real overturning speed: a block of water through two of oil takes about
  4.5 s.
- **Reactions.** Where lava touches water, a skin of lava freezes to basalt and boils off exactly the water
  its heat can boil. A block of skin at 1,150 °C boils about 1.65 blocks of 15 °C water, and you see a burst
  of steam.
- **Phases by temperature and pressure.** Ponds freeze from the top down over cold nights, ice blocks melt
  back into exactly their units of water, and water boils where hot rock drives it past its boiling point at
  the local air pressure. On Mars, at 610 Pa, the pressure is below water's triple point, so ice goes straight
  to vapour.
- **The water cycle on two scales.** Near players, water moves block by block. Everywhere else, coarse stores
  hold soil water, ground water, lakes and river flow. Rain soaks in, runs off, feeds springs and rivers, and
  fills lakes to their spill points. Units cross between the two scales whole, so a river stepped across the
  edge carries the same flow on both sides. A lake that spills over a cliff becomes a real waterfall.

**Coming:** liquid metals and toxic sludge as fluids, oil that burns, and obsidian from fast-frozen lava.
Depth: [`design/liquids.md`](design/liquids.md),
[`decisions/sky-weather-and-water.md`](decisions/sky-weather-and-water.md).

---

## Heat

Heat follows **one rule everywhere**: real conductivity, convection and radiation, with real heat
capacities and latent heats from the rows. The same code cools a lava flow, freezes a pond and boils a pot.

Played at real rates, heat would break the game in two directions at once. A one-tonne block of ice takes
weeks to melt, while a flame crosses a plank in seconds. So the world runs on **two constants**: every heat
flow is 6 times faster than real, and every block stores a fiftieth of its real heat. Anything held back by a
block's stored heat therefore runs 300 times faster than real, and every steady temperature is still the real
one. An ice block melts in +10 °C air in a bit over an hour of play. A thin sheet of lava freezes in about half a
minute, and a 3 x 3 pit two blocks deep freezes through in under an hour.

**The temperature you feel** is what a globe thermometer would read, the measure engineers use for comfort.
It combines the air at your feet with heat radiated from everything in view, found by casting 384 rays from
the player. Standing beside a lava stream feels around 50 °C. Two metres from a campfire, 10 °C air feels
like 36 °C. On airless Luna there is only radiation and the ground, which follows a real lunar regolith model:
about 112 °C at noon and -180 °C at midnight.

**Coming:** heat carried through blocks by their material, so walls insulate and a sealed room holds its
warmth. Depth: [`decisions/sky-weather-and-water.md`](decisions/sky-weather-and-water.md) ("Heat runs on two
constants"), [`decisions/player-and-feel.md`](decisions/player-and-feel.md) ("Felt temperature").

---

## Air and weather

![Clouds and their shadows over a desert](media/clouds.gif)

The weather is a real, coarse model of the whole atmosphere, and it runs all the time, whether anyone is near
or not. On the 8 km Terra it is 55,000 columns about 128 m across, each with four layers up to 1.5 km. Every
second, each cell takes in sunlight by the sun's height (eclipses included), exchanges heat with the ground,
moves its wind, and carries heat, vapour and cloud downwind in whole units.

- **Wind from forces.** Wind comes from pressure differences between warm and cold air, turned by the
  planet's spin and slowed by ground roughness: smooth over the sea, rough over land. Sea winds average about
  5 m/s, with gusts toward 18.
- **Rain and snow.** Air pushed up a mountain cools and rains, and the far side stays dry. Rain falls as snow
  below freezing. Storms bring lightning every 20 to 40 seconds.
- **Seasons that lag.** Places near the sea warm up and cool down later in the year than places inland,
  because water holds more heat. The lag is worked out for each place from how much heat it holds.
- **Snow and ice in eighths.** Near players, snow lies in layers an eighth of a block thick, as counted water
  taken from the air. It builds up, melts on the world's heat, or turns straight to vapour, and eight eighths
  make a full block.
- **A wind sea.** Waves grow from the wind over the open sea toward a fully developed sea state, travel at
  their group speed, and break on shallows.
- **Air for each body.** Each body has its own gas mix and its own scale height, the height over which air
  pressure falls off. Terra has Earth's air. Mars has 610 Pa of almost pure CO₂.

**Coming:** pollution and radiation in the air, and heavy gases such as smoke and CO₂ that pool in caves.
The fine 1 m gas store for that is built, and today it carries the hot air rising over lava. Depth:
[`design/air.md`](design/air.md), [`decisions/sky-weather-and-water.md`](decisions/sky-weather-and-water.md).

---

## Volcanoes

| | |
|:---:|:---:|
| ![A volcano erupting at night](media/volcano.gif) | ![A lava lake's cracked crust](media/lava.gif) |

The bake raises volcanic cones along Terra's volcanic arcs, and some of them are alive. A volcano is simply
**a place where the planet's heat reaches the surface**. A chamber of molten rock sits under it, and the rock
around it is hot by conduction from that chamber. Wherever the temperature is above lava's freezing point,
the rock is lava: the chamber, the conduit and the crater's lake.

- **Eruptions from pressure.** Melt keeps arriving in a live chamber. Pressure builds until it beats the plug
  of frozen rock in the conduit, about 10 MPa. Then melt flows in at the conduit's foot at 80 m³/s, lifts the
  lake up the conduit until it spills over the lowest notch in the rim, and runs down the cone. One eruption
  empties most of the chamber, about 142,000 m³ on a 4 km planet, and comes about every three game years.
  Each chamber starts partly full by its own seeded amount, so volcanoes don't erupt in step.
- **Lava that runs and freezes.** Erupted lava is ordinary counted fluid. It runs downhill by its viscosity,
  glows and lights the night, carries a body that falls in (it is 2.6 times denser than water) and burns it,
  and freezes to basalt once it has left the heat. A flow can bury a base.
- **Lava bombs.** An open conduit throws blobs of melt as real physical bodies on ballistic arcs. They cool to
  frothy scoria about 70 m out. One that lands still hot splashes into a puddle of lava.
- Animals keep off a live crater and its bare upper cone, and one caught there flees.

**Coming:** fumaroles, hot springs and their rocks (sulfur, pumice, obsidian), and visible warnings before an
eruption, such as rumbles and a rising lake. Today the warning is a chat line. Depth:
[`design/volcanoes.md`](design/volcanoes.md).

---

## Ground and mining

The rock is something to read. Cracks follow a rule computed from the rock and the place, the same on the
server and every client. Layered rocks (shale, limestone, sandstone) carry bedding planes that wave with their
layers. Massive rocks (granite, basalt) carry vertical joints a few columns apart.

- **Breaking along the grain.** Dig a block on a crack and 3 to 6 blocks along the same plane come loose as
  rubble. Off a crack you get one. A plain pick always works, just slower.
- **Rubble is real.** Broken rock is made of loose blocks that fall, fill the tunnel and have to be hauled
  away. Rubble falling into your head costs health, and being buried takes your breath.
- **Undercut roofs fall.** Dig out a room under layered rock wider than that rock can span (one column for
  shale, two for limestone) and the roof drops into it. Granite stands by itself.
- **Ore you follow.** An ore body has a rich core and a lean rim, and the rock around it is visibly altered,
  so a rock face tells you which way to dig.
- **Impacts.** A meteorite, set off from the playtest menu, digs its crater by a published crater scaling law
  from its size, speed and the local gravity. It throws 160 blocks as physical bodies and lays the rest as a
  rim and an ejecta blanket. Every block dug is accounted for.

**Coming:** blasting, bonds between blocks that break under load (overhangs that snap), and timber props.
Depth: [`design/mining.md`](design/mining.md), [`decisions/mining-and-digging.md`](decisions/mining-and-digging.md),
[`decisions/physics-and-destruction.md`](decisions/physics-and-destruction.md).

---

## Life

Plants stand where the bake's climate puts each biome: spruce in the cold forest, acacias far apart on the
savanna, reeds in wetlands, cacti in the desert. They change colour with the seasons.

Animals live in herds. The planet is cut into sites, and whether a site holds a herd, of what kind and how
many, is a pure function of the seed and that site's biome. Nothing is stored until a player comes within
about 96 m. Then the herd wakes and is simulated: animals graze, wander, sleep after sunset, turn away from
cliffs and deep water, and stay near home. They flee a player who rushes them, startle at digging nearby, and
warn their herd-mates. A hurt boar charges. When nobody is near, the herd sleeps. When it wakes again, each
animal has drifted to where it would have grazed in the meantime, worked out from the time gone rather than
stepped through it.

**Farming.** Wild potatoes, carrots, corn, turnips and pumpkins lie rarely where the climate suits each; wild wheat stands
in the dry grass. A hoe tills dirt into
farmland; a crop planted on it grows a stage at a time, by a roll every 10 s: ripe in about a day in
its best two seasons (turnips autumn and winter, corn spring and summer), in about two in the others. Air colder or
warmer than the crop grows in only stops it. The stages are blocks, so saves and replays keep them like any edit.

**Coming:** plants that grow, spread and can be felled, breeding, and hostile creatures. Depth:
[`design/creatures.md`](design/creatures.md), [`decisions/plants-and-creatures.md`](decisions/plants-and-creatures.md).

---

## Fire and furnaces

A fire is a heat source with a ceiling. Each fuel burns for a set time at its own temperature, and each
furnace heats toward the lower of the fuel's temperature and its own maximum. A job only progresses while the
heat is at or above what that job needs.

| | Burns | At |
|---|---|---|
| A twig | 8 s | 700 °C, too cool for copper |
| A log | 40 s | 1,150 °C |
| A coal lump | 80 s | 1,300 °C |
| Charcoal | 30 s | 1,450 °C, the one fuel for iron |

A **campfire** (two stones, two twigs) tops out at 600 °C. That is enough to cook meat at 150 °C and to warm
you through the felt temperature. A clay **crucible** reaches 1,100 °C, enough to melt copper at 1,085 °C and
cast it into tool heads. Tin and bronze follow.

A fire's fuel waits until it is lit: a **bow drill** used on it catches a spark in **tinder** (two plant fibre).
Once lit it lights each next fuel itself while its embers are warm; burnt out and cold, it must be lit again.
A log put in a lit fire as work, not fuel, chars at 400 °C into two **charcoal**, the hottest fuel.

A **bloomery** (clay over stone) reaches 1,400 °C, and only charcoal's fire takes it there. Bog iron, haematite
or iron pebbles come out as iron ingots; iron never melts in it (1,538 °C), so iron tools are made at the
workbench, not cast.

**Fire spreads** because things burn. Wood, leaves, plants and what is built of wood burn, each for its
own time: a log about 75 s, leaving ash, leaves about 10 s. A burning cell lights a neighbour that burns by
that block's chance a second, three times likelier upwards and more downwind, so a tree goes up from its
foot and a forest fire runs before the wind. Lava beside a tree sets it alight in seconds; a campfire only
lights what hangs right over it, and rarely. Water beside a fire, or rain on one open to the sky, puts it
out. Only burning cells are worked, at most 2,048 at once, and every chance comes from the seed, so a replay
burns the same way. Standing in fire hurts, and its flame warms the felt temperature.

**Coming:** the kiln and blast furnace, lightning that sets fires. Depth:
[`decisions/items-and-crafting.md`](decisions/items-and-crafting.md),
[`decisions/physics-and-destruction.md`](decisions/physics-and-destruction.md) ("Fire spreads").

---

## Nothing from nothing: the ledgers

The server keeps books, and the tests check them:

- **Water and every other fluid** are whole units. Rain, evaporation, freezing, boiling, eruptions and
  reactions each book what they consume and produce, so the totals stay exact.
- **Ore.** Every ore body on every body is counted from the moment the world exists. During the 50-bot soak
  test, the server checks every tick that its running count matches a fresh recount.
- **Matter in items.** Every item has a mass. Crafting and casting keep matter exactly. Fuel burnt, tool wear,
  knapping chips and food eaten are booked by cause, and no recipe is allowed to make matter.

**Coming:** a finite sea that drops as water is taken away, and a scanner that tells how much of a metal a
body still holds. Depth: [`decisions/rock-minerals-and-ore.md`](decisions/rock-minerals-and-ore.md) ("The
ledger"), [`decisions/items-and-crafting.md`](decisions/items-and-crafting.md) ("Items weigh their matter").

---

## Multiplayer and determinism

Singleplayer is a local server. The same server code runs inside the game or as a dedicated program, ticking
at 20 Hz. It owns the world and sends clients only what changed. It checks every edit (the block exists, the
material is known, the player is within reach) and trusts player input, never player positions. Clients
predict their own moves and edits and are corrected by the server.

The simulation is **deterministic from the seed**. Its state is integers where it matters, its sweeps run in a
fixed order, and its random events are hashed from the seed, the tick and the place. A recording of a server
session replays to the same world, checked by a state hash. The gate's soak runs 50 scripted bots against a
server, replays the result, saves, loads and demands the same hash back. Saves hold only what differs from the
seed.

One seed makes the same world on Windows and Linux: maps, caves, ore and blocks come from maths that rounds the same
everywhere (`engine::same`), held by a test. Worlds from before generation 37 keep the map they were made on, which only the
kind of system that made it can bake again. Depth: [`decisions/multiplayer-saves-and-data.md`](decisions/multiplayer-saves-and-data.md).
