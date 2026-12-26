# TechnoApe – Progression: from ape to orbit

- **Status:** living document, rewritten 2026-11-30 for the developer's calls of that day and on 2026-12-17
  for **four ages, Steam, Electric, Compute and Space** (ADR 0482; it was three, ADR 0301), **no hours per
  age** (ADR 0482: features are added, the developer plays, and what is too slow or too easy is changed then),
  **no megaprojects** (whether a milestone gets a planet-scale build is decided at that milestone),
  **electricity as one logic** with no voltage tiers (ADR 0303). The milestone tables are a pool of ideas
  sorted into the ages, to be cut as content is made. Since 2026-12-23 each age opens with **what of it is built**; by date it is
  in `docs/plans/roadmap.md`.
  The longer game this was first written for (ADR 0009: LV to an exotic tier, a megaproject an age, about
  100 hours to orbit) no longer holds. `ore-budget.md`'s amounts were made for it and are stale.

## The pace and the scale (the developer, 2026-12-22)
About 20 hours in, the player is between the first rocket flight and Luna; the other ages have no set hours. The
first of each machine is made by hand; after that the factory scales. Built on 22 and 23 December, in this order: assemblers (ADR 0555), belts as runs of
items (0556), rocket parts that cost far more than first machines (0562), then rockets and ships (0563, 0572). Each launch
uses fuel and parts, and each new body holds something home does not. Not played yet, but worked out
(2026-12-23, `cargo run -p engine --example pace`): 9 to 13 hours of pure work to the first rocket and 14 to 20 to Luna for one who knows every recipe and
place; reading, searching, planning and building belts come on top. The bot plays the Steam Age to the first circuit in 2.2 hours.

Between the machines there are small upgrades of the ape itself, one about every half hour of play, each a few minutes' work (the developer,
2026-12-26; `data/boosts.toml`): quicker hands and legs, a longer reach, a softer landing. When each opens and what it costs in time:
`cargo run -p engine --example pace -- upgrades`.

## The spine
You are an ape with bare hands on a small, finite planet. The **Steam Age** takes you from flint and fire
(copper after about half an hour) to shafts, cogs and machines that work while you are away, and ends at the
first generator (ADR 0137). The **Electric age** is one electricity all the way up: wires, generators,
machines in lines, a factory that processes ore, the instruments that find it, silicon, and at its end the
**Compute Box** (ADR 0482). The **Compute age** is what the box makes possible: a screen to work it, a factory
that decides for itself, and the box as a part of everything with logic built in. The **Space age** begins
with the rocket: orbit, the satellite, Luna visited and then lived on, fusion, the planets, robots and the space elevator.
Power stays the main thing to the end.

Two rules keep the ages from becoming a list:
1. **Every need starts as a chore and ends as a factory** (ADR 0008).
2. **The Steam Age teaches the whole game.** Boil water, turn a shaft: its fire, boiler and cogs are
   the inside of every later power plant. A reactor is a hotter fire under a bigger boiler.

## The ages at a glance (2026-12-17)

| Age | From | To |
|---|---|---|
| **Steam** | bare hands, flint, fire, copper, bronze | shafts and cogs, the first machines that work alone, iron and steel, the first generator, the first circuit |
| **Electric** | wires, generators, machines in lines | ore processed by a factory, chemistry, big power, silicon, the Compute Box |
| **Compute** | the Compute Box on a screen | logic in the factory, the box built into machines, everything the rocket needs |
| **Space** | the rocket | orbit, the satellite, a ship, Luna visited and lived on, the space elevator, Mars, Mercury (Venus beside the way), robots, Jupiter's moons, fusion |

- No hours per age (ADR 0482): how long an age takes is found by playing, and changed when the developer
  says it is too slow or too easy.
- No age ends in a set megaproject. An age ends when the next one's first thing can be made.
- After the space elevator: a Dyson swarm, antimatter, two more star systems ("After the space elevator" below).

## Milestones per age (ideas, sorted into the ages)

What each big step is and what it gives you. Rows are cut and moved as content is made.

### The Steam Age
**Built, all of it that the main path needs** (`docs/plans/steam-age.md`). Not built from the table: the hand crank, the fan, the
millstone and flour (bread is baked from the grain), and the multiblock blast furnace with a hot blast.

There is no stone age of its own (the developer, 2026-11-16; ADR 0137): flint tools, fire and copper are the
Steam Age's first half hour, so the time goes to steam, cogs and logistics.

| Milestone | What it is | What it gives |
|---|---|---|
| **Flint tools** | twigs, loose stones and flint picked up; a hand axe and a knife made in the grid (ADR 0288: no knapping) | wood, reeds and hides; bare hands only take loose things |
| **Fire** | twigs, tinder and a spark | warmth, light, cooked food, fired clay; the night stops being deadly |
| **Crucible and copper** | a clay crucible furnace (below); nuggets washed out of a stream bed, melted and cast in a clay mould | a pick, an axe, a pot: real mining starts. About half an hour in. |
| **Tin and bronze** | tin is a walk away, not at your door; charcoal for the heat; melted with copper in the crucible | the first journey; bronze for boilers, pipes and gears |
| **Hand crank and pump** | your muscle turns a shaft; the shaft lifts water | water uphill into a tank; the same crank turns a millstone (flour, and crushed ore that gives more metal) |
| **Boiler and steam engine** | first the portable boiler (ADR 0384, built): bronze, one block, a bucket of water and a fire, enough for one or two small machines; then the steel multiblock boiler, much stronger: pumped water over a firebox, steam pushes a piston, dry it bursts | a shaft that turns without you: the first thing that works while you are away |
| **Cogs, shafts, gearboxes** | wood first, bronze later (the gearbox built, ADR 0398; no ratios yet) | one engine drives many machines; trade speed for force |
| **Shaft machines** | crusher, sawmill, trip hammer and wire drawer and bellows (built), fan, a slow conveyor | planks, plates, wire, more metal per ore, items that move without hands |
| **Farm, mill and oven** | crops on rain or a dug channel | food goes from a chore to a small line |
| **Iron** | a bloomery furnace (below) on charcoal | iron tools, a hand cart on rails, the trip hammer and a dynamo's core |
| **Glass and lead** | sand and lime (shells, limestone or marble) in the bloomery; galena in the crucible | bulbs, lenses, windows; solder, with tin |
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

### The Electric age
One electricity: no voltage tiers but one, a pole line's 11 kV through a transformer at each end ([draft], 2026-12-18; ADR
0303 amended). How a wire limits and loses power is in "Power" below. The age is twelve steps, each needing the one before it, and ends at the Compute Box
(the developer, 2026-12-17; ADR 0482; steps 2, 4, 6's refined copper, 7, 9 and 10 added the same day).
From step 7 on the important machines are multiblocks, and nearly all of them in the Space age (ADR 0506).

**Built: all twelve steps but step 5's core drill and survey** (`docs/plans/electric-age.md`), and of the side branches oil and a powered fridge. On 2026-12-22 came the assembler, belts
on two lanes, and what fills the stretch to the rocket (`docs/plans/electric-to-space.md`): diesel generators, a steam plant, quarries, bucket
elevators, silos, a switch that decides, and rails by wire; on 2026-12-23 the machine works, whose drive and control units the bigger machines are built round (ADR 0580). Also not built: water pumped uphill as a store, the cold room, the locomotive,
smoke filters and scrubbers (a chimney is decoration today).

| # | Milestone | What it is | What it gives |
|---|---|---|---|
| 1 | **Wire and the first grid** | copper wire from the dynamo to the machines; a bulb; lead and acid cells | power goes round corners: machines stand where you want them, not where the shaft runs; light at night and underground; power through the night |
| 2 | **Insulated wire and the meter** | bare wire leaks in rain and shorts in water; a coated wire does not; a hand meter reads watts, loss and heat on any wire or machine | the weather becomes the grid's problem, and the grid can be measured before it is rebuilt |
| 3 | **Electric motor and machines** | electric furnace, crusher, press; powered conveyors that split by item | smaller, faster machines; shafts retire into the power plant; a line that feeds itself |
| 4 | **Welding and the machine shop** | an arc welder joins steel plate; an electric lathe and mill turn precision parts (bearings, true shafts, gears); battery hand tools from them: a drill, a chainsaw and an angle grinder on a swappable battery pack, filled at a charging bench | welded tanks and vessels that hold more pressure than bolted iron; shafts and turbines that lose less to friction; parts the crystal puller needs; rock, wood and machines cut 2.5 times as fast as steel, on power from the grid |
| 5 | **Steel in bulk and the ore line** | the blast furnace with an electric blower; the electric core drill and survey (`core-drill.md`), a mining drill; washer and centrifuge | drills, rails, pressure; ore found by instrument (quartz and bauxite among it), bulk digging, more metal from the same finite ore |
| 6 | **Chemistry** | the electrolyser splits water and ores with current; acid; plastic and rubber from grown crops and wood; copper refined in an acid bath | hydrogen and oxygen (the first way water leaves the cycle); circuit boards, seals and insulation; refined copper, the better cable that carries more and loses less |
| 7 | **The aluminium smelter** | molten bauxite split by a great current | light metal for cables and frames, and the first demand big enough to need big power |
| 8 | **Big power** | a big boiler's steam through a turbine; a solar field of silicon panels that want sun and no cloud; water pumped uphill, flywheels, a windmill of aluminium blades built in any pattern on a bearing, turning a shaft by the live wind ([draft]); battery banks; transformers and power poles: an 11 kV line between bases, on porcelain insulators fired from clay | several times the power per fuel, the night survived on stored day: the power the silicon furnace asks for, brought from where it is made |
| 9 | **Cooling** | machines worked hard get hot; a water loop, a radiator and a cooling tower that puts steam in the sky | big machines run at full speed; the power plant tied to the water cycle and the weather |
| 10 | **Vacuum and the clean room** | a vacuum pump and gauge; a sealed room with filtered air, because the world's dust is real | better vacuum tubes; the crystal puller and chip fab can work; a smoggy base makes fewer good chips |
| 11 | **Silicon** | three machines: the arc furnace (quartz to silicon), the crystal puller (a single crystal, sawn to wafers), the chip fab (wafers to chips) | the chip: the second kind of circuit after the vacuum tube (ADR 0399) |
| 12 | **The Compute Box** | made out of parts: a board, chips, memory, a case | The Electric age is over. |

Side branches, in the pool but on nobody's way to the Compute Box:

| Milestone | What it is | What it gives |
|---|---|---|
| **Cold store** | a closed room cooled by a compressor | food stops spoiling: the food need becomes a factory |
| **Railway and locomotive** | steel track, a steam or electric engine | bulk ore from far away |
| **Oil** ([draft], the developer's pick 2026-12-18) | an electric derrick drills a cased well into a basin's oil field (a lens under the shale, on a fold's crest; tar seeps up over it) and pumps its crude; the refinery column, a six-high multiblock heated by wire, splits it by boiling range into naphtha, diesel and heavy residue, the residue again into lubricant and bitumen | strong fuels for boilers and fires; plastic for better cable and chip packages; cutting oil for the lathe; asphalt roads, quicker to walk |
| **Chimney, filter, scrubber** | height, then a filter bed, then machines that take dirt out of air and water | the answers to smog (`reactive-world.md` stage 3) |

### The Compute age
The Compute Box is two things (the developer, 2026-12-17; ADR 0482): **a block** you place, connect to a
screen and work, and **a part** of everything that has logic built in: rockets, spaceships, drones. The rows
are a first pool.

**Built:** the age is the way to the rocket (ADR 0562, `docs/plans/rocket-parts.md`): ten batch machines, thirty parts, the rocket works, propellant,
and at its end the first carrier rocket; beside it uranium power, the tunnel borer, the diamond drill and composite armour. The screen shows a base's power (ADR 0498), and the
automatic switch is the first logic (0574). Open: more logic (sensors, arms), and what else the screen shows.

| Milestone | What it is | What it gives |
|---|---|---|
| **Screen and the box at work** | a glass screen tube (the vacuum tube grown up) wired to a placed Compute Box | you work the box: it reads your power network and your factory |
| **Logic** | sensors, switches, arms, each with a chip or a box behind it | a factory that decides for itself |
| **Drones** | a small flying machine with a Compute Box in it | hands where you are not |
| **Fuel** | hydrogen and oxygen, or methane | the jetpack, rocket engines |
| **Pressure suit** | sealed, with air tanks | high altitude and vacuum: the air need in a bottle |

### The Space age (begins with the rocket)

**Built, in the journal's order** (ADR 0564): the launch gantry and its satellites, the space station (ships dock and refuel there, ADR 0588), the space suit, the Luna probe, a ship of one's own, Luna and her
helium-3 (a probe has to stand there first, ADR 0581), titanium, superconductors, the fusion reactor and the fusion engine, Mars, Mercury and her magnets, flying robots, the space elevator and the shipyard at its top. Venus,
the Lunar Armour, rooms with air on Luna, the mass driver and the camera drone lie beside that path. Of the table below only the life support loop is not built:
a room or a ship breathes from oxygen tanks, and nothing recycles water.

| Milestone | What it is | What it gives |
|---|---|---|
| **Rocket or launcher** | a chemical rocket with a Compute Box to steer it, or an electric rail up a mountain (orbit is 204 m/s on the 4 km Terra) | orbit |
| **Survey satellite** | a Compute Box and instruments in a stable orbit | the planet map and its ore from above (`prospecting.md`) |
| **First moon landing** | you, a suit, a flag | samples of the ores the planet lacks; Luna's craters (`prospecting.md`) |
| **Sealed habitat and airlock** | a room that holds air and heat in vacuum | a place to take the suit off |
| **Life support loop** | plants, a water recycler | no deliveries needed |
| **Radiators** | panels that shed heat to space | the limit on every machine and power plant off the planet |
| **Reactor** | fission: radiation, shielding, waste | steady power without sun |
| **Mass driver** | an electric rail on Luna | ore to the planet for almost nothing |

### Mars, the world after Luna (built 2026-12-22, numbers are drafts; ADR 0565)
Chemical engines reach it in 20 minutes. What it gives: **perchlorate salt** (oxygen from any furnace, solid boosters), and fuel made on
the spot by the **sabatier reactor**, so a ship need not carry its way home. What it asks: a base out of the **dust storms** (a lava tube
is ready made), power that is not only solar, water dug from buried ice, nickel from Luna for the reactor.

### Venus, Mercury and the robots (built 2026-12-22, numbers are drafts)
- **Venus** (ADR 0567), a side trip (her bismuth also makes the player drone, [draft]): 92 bar of CO2 at 460 C, air that is simulated and not a backdrop. Her peaks carry metal frost: lead, and bismuth for
  superconducting tape. The hard suit lasts about 20 minutes. A kerosene ship can land there but not leave.
- **Mercury** (ADR 0568 to 0570): no air, 346 C at noon and -184 C at night. The solar furnace gets hot
  enough for samarium only there, and samarium and cobalt make the magnet a robot needs.
- **Flying robots** (ADR 0576) carry between chests, build from a plan, clear and repair, 32 m round a station.

### A factory on every world (built 2026-12-24, a draft)
The developer's vision: dedicated factories on the main worlds, whose end products come together on the huge ship and give fusion, which reaches past Jupiter. The order is Luna, the
elevator's yard, Mars and Mercury, a huge ship on methane to Callisto and Ganymede, fusion, beyond. Each of the six main worlds has a puzzle and a reward that helps every other one:

| World | Puzzle | Reward |
|---|---|---|
| Terra | smog over a works | the space elevator |
| Luna | nothing burns | superconducting cable that loses nothing |
| Mars | dust storms | a rocket that carries nearly twice as much |
| Mercury | smelt while the sun is up, stored power by night | magnet motors: machines half as fast again |
| Callisto | hardly any sun | iridium drills, twice as fast |
| Ganymede | heavy ice melts where it is warm | fusion |

Every other world is there to see and for shortcuts. Decision: `docs/decisions/items-and-crafting.md`, "A factory on every world".

### The space elevator (built 2026-12-22, a draft; ADR 0577, 0616)
It is what you need to start making huge spaceships and stations (the developer, 2026-12-23): they are built in the yard at its top and never land.
The developer asked for a resource sink between spaceships and a Dyson swarm, and has since given the elevator this purpose. Five stages,
some 43,000 steel ingots of ribbon on a new world's Terra besides the parts, each of use alone: pods to anywhere on the same world, then to other worlds with no fuel.

### After the space elevator (direction set, nothing built)
The developer's direction (2026-12-22):
1. **A Dyson swarm.** What it is made of and gives is open.
2. **Antimatter engines:** Luna in 1 minute, Mars 3, Jupiter 6, a future Neptune 12 (ADR 0572). No such engine or planet is in the game. What makes the
   antimatter is open, the developer's to work out (2026-12-23); that the swarm makes it was proposed and turned down.
3. **Alpha Centauri, then the Indigenti's star** (`lore.md`). Nothing flies faster than light before the way to that third system: full endgame.

A material for this stretch, wanted for a later build (the developer, 2026-12-24): **hot black ice**, the superionic ice deep inside Uranus and Neptune. Its use
and the way to get it are open (`docs/plans/roadmap.md`, "Later").

The older ideas, from the longer game; none is planned, and fusion is since built:

| Milestone | What it is | What it gives |
|---|---|---|
| **The raw exotic** | a material found only off the planet | the feed for the refinery |
| **The refinery** | makes the quantum liquid; draws more power than everything before it | warp fuel |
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
- **No voltage tiers, but the line.** One kind of electricity from the first dynamo to the reactor: no LV to IV, no
  machine burnt out by the wrong voltage. Better cables carry more and lose less. The one exception ([draft], the developer's
  pick 2026-12-18): a transformer steps 240 V up to a pole line's 11 kV and back down, and the line between loses
  (240 / 11000)^2 of what the same copper would, so power can be made far from where it is used.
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
- **Why you would:** open; a body's mass is counted either way, and a planet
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
- What logic the Compute age gets besides the automatic switch, and what more the Compute Box's screen shows.
- What the Dyson swarm is made of and gives, and what Alpha Centauri holds.
- How hard pollution and radiation punish.
