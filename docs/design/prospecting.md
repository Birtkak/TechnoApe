# Finding ore: every metal has its own tell

- **Status:** research and proposal, 2026-11-30, asked for by the developer: fun mechanics, the real ways
  deposits are found, and something of our own. Not built as written; since then came the prospecting drill (ADR 0478), the
  gravimeter (0511) and the survey satellite (0563). Written from what is known
  of real exploration and of other games, not from a fresh search of sources.
- Builds on: ADR 0063 (ore bodies), 0095 (halos), 0138 (samples, the strike), 0242 (the strike's bearing),
  `ore-budget.md` ("finding a body is an event").

## What we have
Loose samples over every body, gossan over deep copper and banded iron, gravels in the stream below a body,
altered rock round a body under the soil, and a hammer strike that names up to three metals, how strong, and
a coarse bearing within 16 to 48 m. That is the model of TerraFirmaCraft and Vintage Story, done well. Its
weakness: **every metal is found the same way**, and the way never changes from the flint age to orbit.

## What other games do
| Game | How ore is found | What to take |
|---|---|---|
| Minecraft | dig and hope | nothing |
| GregTech (GT6, GTNH) | big veins, small surface rocks above them, later a scanner | a vein is an event; signs above it |
| TerraFirmaCraft, Vintage Story | surface nuggets, a pick that reads "traces" to "rich" | what we have; it turns into a grid walk |
| Eco | a core drill returns the layers under it | a core is a picture of the ground, worth reading |
| Dwarf Fortress | no tool: the rock layer says what can be in it | knowing geology is the skill |
| Kerbal Space Program | orbit survey, then a surface scan, then a rover's narrow reading | a ladder from far and coarse to near and exact |
| Space Engineers, Satisfactory, Subnautica | a detector pings what is in range | easy, and no skill at all |

## How it is done for real, and what each gives a game
| Real method | The real logic | As play |
|---|---|---|
| Panning up a stream | heavy grains wash down from the lode; the count rises upstream and stops past the source, then the trail goes uphill | a trail to follow on the baked rivers |
| Gossan and stains | sulphide ore weathers to rust at the surface | built |
| Stained water | sulphide bodies bleed acid, rusty water into the stream below | an orange stream seen from far: walk up it |
| Indicator plants | some plants stand copper or zinc soil that kills the others (the copper flower, the zinc violet) | a flower that means copper; a bare patch that means metal |
| Magnetics | magnetite and banded iron bend a compass | the compass strip swings off north near iron |
| Radiometrics | uranium is heard on a counter | clicks that quicken |
| Gravity | a dense body pulls a little more | a late instrument; fits a planet whose mass is counted |
| Seismics | a shock's echo draws the layers | a blast and a row of listeners draw a section |
| Core drilling | the only proof: bring the rock up | a core item striped with what the hole went through |
| Crater ejecta | a crater throws up what lay under it; lunar geology reads it as a free drill hole | Luna's way: read the rays of a crater |
| Orbital spectra | a satellite reads minerals of bare ground along its track | a swath painted on the map under a real orbit |

## The proposal
**One rule: each metal has a tell that is its real one, and each age adds an instrument that sees farther
and coarser.** The strike stays as the close-in tool.

| Age | New way to look | Finds | Why it is ours |
|---|---|---|---|
| ape | **the pan**: scoop a stream bed, get a count of grains by metal; more upstream, none past the source | copper, tin, gold | the search is a walk up a real river, not a grid |
| ape | **stained streams and indicator plants** | copper, lead and zinc, iron | the land itself is the instrument; rewards looking from a hilltop |
| copper | the strike, with a **prospecting pickaxe** (the strike is built; the tool is the hammer today) | all within 48 m | – |
| iron | **the compass lies**: a lodestone makes a compass; it swings near magnetite and banded iron | iron | the HUD compass, already there, becomes an instrument; nobody does this |
| steam | **the core drill**: a hand-cranked, then steam drill takes a core 30 to 200 m down; the core is an item whose picture is the layers | coal seams, deep copper, all deep bodies | proof before sinking a shaft; cores can be kept, traded, shown |
| Electric | **the counter** (clicks) and **the thumper** (a charge and three listeners draw a section on a slate) | uranium; layers and voids | sound as the read-out |
| Space | **the survey satellite**: paints what bare ground shows, only under its track, on the map's Rock mode | surface kinds, planet-wide | real orbits decide what is seen: inclination is a choice (built: `playing.md`, Orbits) |
| Luna | **read the craters**: ejecta rays carry samples of what the impact dug up; deeper craters, deeper rock | Luna's ores | no rivers or plants there, so the method changes with the world |

What makes it fun: the tells chain (a stained stream, pan up it, strike at the top, core to be sure), each
step narrows the search by ten, and a player who knows which rock hosts which ore skips steps.

## Build first (three small ones)
1. **The pan.** A flat-bottom item; used on a stream bed it answers grains by metal from the gravel bodies
   and the bodies upstream of that reach (the bake knows what drains to each reach). Cheapest, most play.
2. **The compass lies.** The compass strip's north is pulled by iron bodies in range by their size and
   distance. A few lines on the client from data both sides already have.
3. **Indicator plants and stained streams.** Clutter rows over copper and lead bodies (the third sign
   `worldgen.md` stage 10 still owes), and a tint on a reach under a sulphide body.

## The core drill, in detail
- **What it is.** A block set on the ground with a crank (steam age), later a steam and an electric head. It
  drills straight down under itself and brings up a **core**: an item whose picture is a strip of the ground it
  went through, a pixel row a metre, in each block's own colour, with a depth tick every 10 m.
- **What it costs.** Time and steel: about 2 s a metre by hand (a minute for 30 m), a drill rod every 10 m of
  depth, and wear on the bit by the rock's hardness. Reach by head: hand 30 m, steam 100 m, electric to the
  crust's floor, later the mantle. Deep holes are a real spend, so where to drill is the decision.
- **What the core shows.** Soil, each rock, ore by its own block (and so its grade: rich in a body's middle),
  the stained rock of a halo, a gap where it crossed a cave, where the water table lay, heat at the bottom.
- **Why it is play, not a detector.** A hole is one line through the ground. A miss still talks: stained rock
  in the core means ore within 3 to 8 m of the hole, and which grade of stain says how near. Three cores in a
  row show a seam's dip and thickness, so a shaft can be sunk to the right depth at the right spot. It is the
  only tool that finds a 1.5 m coal seam 80 m down, and the only one that says how much is there.
- **Cores are things.** Kept, traded, laid side by side on a **core rack** to be read together. Drilling
  leaves no diggable hole (a real core is a hand wide), only a capped collar on the ground that names its core.
- **For the engine.** The server reads the generated column under the drill (`World::generated_under`, with
  edits): no simulation, no new field; the core's strip is a list of block ids on the item.

## Decided by the developer, 2026-11-30
- The close-in tool is a **prospecting pickaxe** (its own tool), not the hammer.
- The pan for the early game; the core drill, the electric instruments, the satellite and Luna's craters as
  proposed.
- **Ore on the map:** in survival only what has been surveyed, as coarse as the instrument read it; in
  creative all of it.

- **Dropped:** the compass that swings near iron (the HUD compass stays as it is), the indicator plants and
  the stained streams.
- **The hammer becomes the build hammer** (the copper and bronze hammers keep their items under that name,
  for building later, ADR 0017); it no longer prospects once the prospecting pickaxe exists.
- The core drill is the dedicated ore-searching mechanic: its design is `core-drill.md`.
