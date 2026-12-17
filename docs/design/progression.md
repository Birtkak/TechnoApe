# TechnoApe – Progression: from ape to orbit

- **Status:** living document, rewritten 2026-11-30 for the developer's calls of that day: **three ages,
  Steam, Electric and Space** (ADR 0301), first orbit roughly 10 to 15 hours in (a guideline: fun gameplay is
  key), **no megaprojects** (whether a milestone gets a planet-scale build is decided at that milestone),
  **electricity as one logic** with no voltage tiers (ADR 0303). The milestone tables are a pool of ideas
  sorted into the three ages, to be cut as content is made; what is built is in `docs/plans/roadmap.md`.
  The longer game this was first written for (ADR 0009: LV to an exotic tier, a megaproject an age, about
  100 hours to orbit) no longer holds. `ore-budget.md`'s amounts were made for it and are stale.

## The spine
You are an ape with bare hands on a small, finite planet. The **Steam Age** takes you from flint and fire
(copper after about half an hour) to shafts, cogs and machines that work while you are away, and ends at the
first generator (ADR 0137). The **Electric age** is one electricity all the way up: wires, generators,
machines in lines, a factory that processes ore, the instruments that find it, and the rocket. The **Space
age** starts at first orbit: the satellite, Luna visited and then lived on. What comes after Luna is decided
then. Power stays the main thing to the end.

Two rules keep the ages from becoming a list:
1. **Every need starts as a chore and ends as a factory** (ADR 0008).
2. **The Steam Age teaches the whole game.** Boil water, turn a shaft: its fire, boiler and cogs are
   the inside of every later power plant. A reactor is a hotter fire under a bigger boiler.

## The ages at a glance (2026-11-30)

| Age | Hours (a guideline) | From | To |
|---|---|---|---|
| **Steam** | 0 to about 4 | bare hands, flint, fire, copper, bronze | shafts and cogs, the first machines that work alone, iron and steel, the first generator |
| **Electric** | about 4 to 10-15 | wires, generators, machines in lines | ore processed by a factory, the instruments and drills, the rocket |
| **Space** | from 10-15 | first orbit | the satellite, Luna visited, then lived on |

- The hours per age are a proposal inside the developer's 10 to 15 to orbit.
- No age ends in a set megaproject. An age ends when the next one's first thing can be made.
- After Luna: open.

## Milestones per age (ideas, sorted into the three ages)

What each big step is and what it gives you. Rows are cut and moved as content is made.

### The Steam Age (to about 4 hours)
There is no stone age of its own (the developer, 2026-11-16; ADR 0137): flint tools, fire and copper are the
Steam Age's first half hour, so the time goes to steam, cogs and logistics.

| Milestone | What it is | What it gives |
|---|---|---|
| **Flint tools** | sticks, loose stones and flint picked up; a hand axe and a knife made in the grid (ADR 0288: no knapping) | wood, reeds and hides; bare hands only take loose things |
| **Fire** | sticks, tinder and a spark | warmth, light, cooked food, fired clay; the night stops being deadly |
| **Crucible and copper** | a clay crucible furnace (below); nuggets washed out of a stream bed, melted and cast in a clay mould | a pick, an axe, a pot: real mining starts. About half an hour in. |
| **Tin and bronze** | tin is a walk away, not at your door; charcoal for the heat; melted with copper in the crucible | the first journey; bronze for boilers, pipes and gears |
| **Hand crank and pump** | your muscle turns a shaft; the shaft lifts water | water uphill into a tank; the same crank turns a millstone (flour, and crushed ore that gives more metal) |
| **Boiler and steam engine** | first the portable boiler (ADR 0384, built): bronze, one block, a bucket of water and a fire, enough for one or two small machines; then the steel multiblock boiler, much stronger: pumped water over a firebox, steam pushes a piston, dry it bursts | a shaft that turns without you: the first thing that works while you are away |
| **Cogs, shafts, gearboxes** | wood first, bronze later (the gearbox built, ADR 0398; no ratios yet) | one engine drives many machines; trade speed for force |
| **Shaft machines** | crusher, sawmill, trip hammer and wire drawer and bellows (built), fan, a slow conveyor | planks, plates, wire, more metal per ore, items that move without hands |
| **Farm, mill and oven** | crops on rain or a dug channel | food goes from a chore to a small line |
| **Iron** | a bloomery furnace (below) on charcoal | iron tools, a hand cart on rails, the trip hammer and a dynamo's core |
| **Glass and lead** | sand and limestone in the bloomery; galena in the crucible | bulbs, lenses, windows; solder, with tin |
| **Steel** | a blast furnace blown by bellows on a shaft (built): iron on coke, coal baked in a bloomery (ADR 0478) | the steel multiblock boiler |
| **Steam generator** | a steam engine turning a dynamo: an iron core wound with copper wire (no lodestone, ADR 0399) | the first electricity |
| **The first circuit** | a plank board, copper wire, solder and a glass vacuum tube | The Steam Age is over. |

A water wheel and a windmill are side power, not a step: rotation without fuel, at the mercy of the weather.

**The three furnaces** (the developer, 2026-11-16). Each is one block you place and open, with a plain
window as a furnace has in other block games: what goes in, the fuel, what comes out, and its heat. A furnace
only works what its heat reaches.

| Furnace | Heat | Works | When |
|---|---|---|---|
| **Crucible** | 1100 C | copper (melts at 1085 C), tin, bronze, gold | the first half hour |
| **Bloomery** | 1400 C | iron as ingots straight out (ADR 0284: no bloom to hammer); it never melts (1538 C), so its tools are made at the workbench | the end of the Steam Age |
| **Blast furnace** | 1600 C | molten iron, steel | late in the Steam Age, with bellows on a shaft (ADR 0399); a multiblock one later reaches 2200 C (a hot blast) and makes more at a time |

### The Electric age (about 4 hours to first orbit at 10 to 15)
One electricity: no voltage tiers, no transformers between them (ADR 0303). How a wire limits and loses power
is in "Power" below.

| Milestone | What it is | What it gives |
|---|---|---|
| **Wire and the first grid** | copper wire from the dynamo to the machines | power goes round corners: machines stand where you want them, not where the shaft runs |
| **Electric motor and machines** | electric furnace, crusher, press | smaller, faster machines; shafts retire into the power plant |
| **Battery** | lead and acid cells | power through the night; the first storage |
| **Electric light** | a bulb | work and farming at night and underground |
| **Cold store** | a closed room cooled by a compressor | food stops spoiling: the food need becomes a factory |
| **Belts and sorters** | powered conveyors that split by item | a line that feeds itself |
| **Steel in bulk** | the blast furnace with an electric blower | drills, rails, pressure |
| **Drills and the ore line** | the electric core drill and survey (`core-drill.md`), a mining drill; washer and centrifuge | ore found by instrument, bulk digging, more metal from the same finite ore |
| **Electrolyser** | splits water and ores with current | aluminium; hydrogen and oxygen. The first way water leaves the cycle. |
| **Railway and locomotive** | steel track, a steam or electric engine | bulk ore from far away |
| **Chimney, filter, scrubber** | height, then a filter bed, then machines that take dirt out of air and water | the answers to smog (`reactive-world.md` stage 3) |
| **Turbine and storage** | a big boiler's steam through a turbine; water pumped uphill, flywheels, battery banks | several times the power per fuel; the night survived on stored day |
| **Solar field** | panels of silicon (so after the dynamo, ADR 0399) that want sun and no cloud | clean power that follows the day |
| **Circuits and logic** | silicon circuits, the second kind after the vacuum tube (ADR 0399); sensors, switches, arms | a factory that decides for itself |
| **Plastics, rubber and fuel** | chemistry on grown crops and wood; hydrogen and oxygen, or methane | seals, suits, the jetpack, rocket engines |
| **Pressure suit** | sealed, with air tanks | high altitude and vacuum: the air need in a bottle |
| **Rocket or launcher** | a chemical rocket, or an electric rail up a mountain (orbit is 204 m/s on the 4 km Terra) | orbit: the Space age |

### The Space age (from first orbit)

| Milestone | What it is | What it gives |
|---|---|---|
| **Survey satellite** | a computer and instruments in a stable orbit | the planet map and its ore from above (`prospecting.md`) |
| **First moon landing** | you, a suit, a flag | samples of the ores the planet lacks; Luna's craters (`prospecting.md`) |
| **Sealed habitat and airlock** | a room that holds air and heat in vacuum | a place to take the suit off |
| **Life support loop** | plants, a water recycler | no deliveries needed |
| **Radiators** | panels that shed heat to space | the limit on every machine and power plant off the planet |
| **Reactor** | fission: radiation, shielding, waste | steady power without sun |
| **Mass driver** | an electric rail on Luna | ore to the planet for almost nothing |

### After Luna (open; the older ideas)
Decided when Luna is lived on (ADR 0301). The ideas so far, from the longer game and the story (`lore.md`):

| Milestone | What it is | What it gives |
|---|---|---|
| **The raw exotic** | a material found only off the planet | the feed for the refinery |
| **The refinery** | makes the quantum liquid; draws more power than everything before it | warp fuel |
| **Fusion** | fuel from Luna | the power the refinery asks for |
| **Planet eater** | a miner that takes whole chunks; pumps that empty seas | a moon, then a planet, mined out and drained: the mass the Ark needs |
| **Orbital yard** | a dock in free fall | things too big to launch |
| **Warp drive** | fed by the quantum liquid | the next planet |

## Power, quite real
Three things flow, on one network engine (`networks.md`, `fundamentals.md` 2.5):

| Network | Carries | Rules worth playing with |
|---|---|---|
| **Pipes** | water, steam, later fuels | pressure and temperature; steam loses heat to cold air (more at night), a boiler without water bursts |
| **Shafts and cogs** | speed x torque | gear ratios trade one for the other; no storage; an overloaded shaft slows everything on it |
| **Wires** | power | see below |

**Electricity is one logic** (the developer, 2026-11-30, ADR 0303; the detail is its own decision and
benchmark when built):
- **Every generator is a shaft turning a dynamo.** Water wheel, windmill, steam engine, turbine, reactor: all
  make rotation first. Solar panels are the one exception. Rotation never goes obsolete; it moves inside the
  power plant.
- **No voltage tiers.** One kind of electricity from the first dynamo to the reactor: no LV to IV, no
  transformers between tiers, no machine burnt out by the wrong voltage. Better cables carry more and lose less.
- **Two ways to get it wrong** (decided, ADR 0414; the list is `docs/plans/power.md`): too little supply and machines slow down; too much through a
  cable and it heats, melts and can start a fire. A long thin line loses power on the way.
- **In space,** waste heat only leaves through radiators: a power plant on Luna is limited by how fast it
  sheds heat, not by how much sun it gets.

## The planet's air: water, weather, pollution, radiation
The developer's call (ADR 0010): the planet runs these four by itself, on a coarse grid of air cells around
the whole planet (built: `air.md`, `docs/simulation.md`). How what players do reaches it, burning that warms
the planet and makes smog, a sea that rises with its water, and the world's three clocks, is
`reactive-world.md` (2026-11-30).

- **Water goes round.** Steam that is let out goes into the air and comes back as rain, so ponds and lakes
  refill by themselves. Open water also evaporates in the sun. Rain falls where wet air cools: at dusk (which
  circles the planet once a game day) and on high ground. It lands on the surface and runs downhill with the
  ordinary water simulation. The water is **counted, not fixed:** none appears or vanishes by itself, but you
  can take it out of the cycle (see "Eating a planet").
- **Weather** is what the air cells show: clouds where the air is wet, rain and snow where it cools, wind
  driven by the warm day side and the cold night side, a storm where both are strong. It matters to play:
  rain waters crops, fills ponds and puts out fires; clouds dim solar panels; wind turns windmills and
  carries smoke; lightning hits the tallest thing.
- **Pollution:** smoke and waste from burning and from chemistry go into the air cell, drift with the wind
  and come down with the rain into water and soil. The planet is finite, so it has nowhere else to go. Enough
  of it and crops fail, water needs treating before crops take it, the ape coughs and the sun dims. The
  answers are builds: a tall chimney moves it, filters and scrubbers take it out (and leave a waste to store
  or process), clean power stops making it, plants clean it slowly.
- **Radiation** has two sources. *Rock and machines:* radioactive ore, reactors and their waste radiate;
  blocks between you and the source stop it, thick and dense ones best. Leaked material is pollution that
  fades slowly and travels with the same wind and rain. *Space:* the planet's air shields the surface. In
  orbit and on Luna the sun's radiation is unfiltered and solar storms are Luna's weather, so living
  there means living under rock. Dose builds up in the body and fades slowly.

Where each one bites:

| System | First felt | Becomes a problem | Tamed by |
|---|---|---|---|
| Water cycle | Steam: the boiler's pond refills in the rain | Electric: a dam is only as good as its rain | Electric: reservoirs, pumps, cooling towers |
| Weather | Steam: rain kills the fire, the wind is cold | Electric: wind and cloud make power unsteady | Electric: storage and long lines |
| Pollution | Steam: smoke in a closed room | Electric: coal and steel, smog, a warmer planet | Electric: filters, scrubbers and clean power |
| Radiation | Space: first orbit, the suit | Space: reactors, a moon without air | Space: shielding, bases under rock, waste stores |

Cost and checks:
- The grid is small (`air.md`): columns 128 m wide, four layers, stepped every 10 s on a worker for the whole
  planet whether chunks are awake or not.
- Rain becomes blocks of water only where chunks are awake; elsewhere it goes straight into the pond's total.
- Each has a conservation law for the soak test (`fundamentals.md` 4.8): water at the start = on the planet
  + in the air + in pipes and tanks + used up + shipped away; pollution made = in the air + in water and
  soil + removed + faded.
- *Proposal:* nothing is ruined by accident for good. A poisoned lake or a fallout zone recovers slowly by
  itself and fast with a cleanup factory. Mining a planet away is a choice, not an accident.

## Eating a planet
The developer's call (ADR 0009): late in the game it is physically possible to mine out and drain a whole
planet.

- **Water and rock are counted, not fixed.** Water leaves the cycle when you tank it, split it in an
  electrolyser, ship it away or feed it to the refinery. Rain is only what the air and the seas still hold: a
  drained planet is a dry planet, and its weather dies with it.
- **The size of the job** (1 m blocks, ADR 0033): the 1 km Luna of ADR 0027 is 5 billion blocks, Terra
  320 billion. A machine taking 1,000 blocks a second needs 58 days for Luna and 10 years for Terra. So
  planet eaters take **whole chunks**, and Luna is the first body you can finish.
- **Why you would:** open with what comes after Luna; a body's mass is counted either way, and a planet
  mined half away pulls less (`reactive-world.md` stage 4).
- Engine needs, each its own ADR and spike when the time comes:
  - a save stores "this volume is gone", not 40 billion edits;
  - the grid reaches the core (built: `deep-world.md`);
  - gravity follows the mass that is left (decided 2026-11-30: `reactive-world.md` stage 4).

## The exotic resource (after Luna; an idea, not the plan)
- Appears only after the moon base. Working name: **quantum liquid** (warp fuel); the name and
  look are the developer's.
- *Proposal:* it is **made, not found**: a raw material that exists only off the planet, turned into the
  liquid by a process that eats power and mass on a scale nothing before it did. So the last age is still a
  power problem, and the best power plant wins.
- It flows in pipes like any liquid, with its own hard rule (to design: for example it decays unless kept
  cold or powered), and feeds the exotic technology: the warp drive first.

## What the calls need from the engine
- **One network engine, three rule sets** (pipes, shafts, wires). Each gets its own ADR and benchmark.
- **Milestones are measurements.** Where a milestone is kept as a journal entry, its rule is a quantity the
  simulation already tracks (power delivered, a room's temperature, an orbit's shape), a threshold and a
  duration, written as data, so a bot can reach it in a test. No megaprojects (ADR 0301).
- **Temperature is a field:** time of day, latitude (the poles sit in permanent twilight), height, depth
  (deep is warm, so a cave is the first shelter and later a heat source) and nearby fire, lava and machines.
- **Rooms** (`fundamentals.md` section 1) carry air and heat from Home to a moon base, and cold in the cold
  store.
- **The planet's air** above: one coarse grid for the whole planet, always running, deterministic, in the
  tick. The temperature field is part of it.
- **Bulk removal** ("Eating a planet"): coarse volumes in the save, a grid that can go below the crust.
- **The small planet makes space cheap:** a surface orbit is 204 m/s on Terra. Throwing something
  into orbit with a steam catapult or an electric rail is physically possible before rockets. Do not design
  against it; players who find it have earned it.

## The opening (proposal)
Dawn at a face centre, near water. Food comes first (`needs.md`). Night arrives after ten
minutes: dark and cold. The honest answers: build a fire and a shelter (costs wood and time), or find a cave,
which is warm. Following the day is not one: on the 4 km Terra the sunset moves at 22 m/s, and nobody on
foot keeps up (it was 5.6 m/s on the 1 km planet this was first written for). Home, the sleeping place beside
a fire, is the moment the ape stops fearing the night (ADR 0137).

## Open (taste calls for later)
- ~~How an ape learns~~ decided in ADR 0027: by doing and seeing, nothing locked (`journal.md`).
- ~~The troop of AI players~~ dropped 2026-11-30 (ADR 0303): AI apes are play-testing bots only.
- How fast needs drain and what death costs (proposed in `needs.md`).
- Which ores sit where (faces, depth, corners, moon) and how much: the finite budget.
- The hours per age (the table above is a proposal), found by the bot playthrough and by playing.
- What comes after Luna, and what the next planet changes.
- How hard pollution and radiation punish.
