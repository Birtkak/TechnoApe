# Multiblocks and electricity: research

- **Status:** research, 2026-12-09. No engine code was written. The developer made the calls of section 7 the same
  day: they are ADR 0414 (`docs/decisions/items-and-crafting.md`) and the list to build is `docs/plans/power.md`.
  Four calls went past this note's recommendation: the boiler's water comes by pipe and the full pipes are built
  first, an overloaded cable can start a fire, all three cables come at once, and rings of cable are solved.
- **The ask** (the developer, 2026-12-09): make the steel boiler a multiblock structure that draws in its own water
  and burns realistic fuel, give it a wire output to the machines, and work out an electricity system that mixes
  realism and gameplay.

## The short version

1. **The steel boiler is already a multiblock** (ADR 0402): 26 casings round a firebox, 3 x 3 x 3, formed by the
   server when the last piece is placed. What the ask adds is three things it lacks: its own water intake, fuel
   counted by its energy, and a wire out.
2. **Multiblocks: keep the mechanism, move the shape into data.** The way the boiler forms today (placed blocks are
   swapped for formed blocks, nothing extra is saved, nothing runs per tick) is as cheap as any game's and already
   works. It is written in Rust for this one machine. The recommendation is a data file of patterns with **ports**:
   cells that take one of several pieces (a casing, a safety valve, a water intake, a shaft end, a generator end).
3. **Electricity: one voltage, real copper, a flow in every cable.** Keep today's power pool for supply and demand
   (short supply slows every machine alike). Add the flow through each cable, summed along a tree in one pass.
   A cable loses power by its real resistance and melts when it carries more than its thickness allows. No voltage
   tiers (ADR 0303 holds). Measured: a network of 10,000 nodes solves in under 50 microseconds.

## 1. What exists today

Read from the data and the code on main at `262edc15`.

**The steel boiler** (`crates/engine/src/boiler.rs`, `crates/server/src/boilers.rs`, ADR 0402)
- Shape: a steel firebox in the middle of the bottom layer of a 3 x 3 x 3 of boiler casings. The casing on top of
  the middle may be a safety valve. The shape is Rust code, not data.
- Formed: when an edit completes the shape, the server swaps the blocks for formed ones: the firebox becomes
  `steel boiler` (it carries the furnace, the engine and the whole model), the two cells along its axle become
  `boiler axle` (a shaft's end), the rest `boiler wall` (draws nothing). One piece gone turns the rest back. Formed
  blocks drop what was placed.
- Saved: nothing of its own. The formed blocks are ordinary edits. Its heat, fuel and water sit in the furnace of
  its heart cell.
- Cost: looked at only when an edit lands within its 27 cells. Nothing per tick for the shape.
- Output: a **shaft** through it, 8000 N m falling to nothing at 1.5 rad/s, 3000 W at best (`data/shafts.toml`).
- Pressure: its heat is its pressure (180 C is 10 bar). Steam not used, or a fire under no water, raises it; at
  212 C (20 bar) it bursts. A safety valve holds it at 190 C.
- Limit: it forms on one face of the planet's grid only, as the shafts do.

**Water** today: a water bucket in the furnace's input slot, boiled away in 300 s (600 s in the portable boiler).
A **pump** (a 75 W load on a shaft, beside the boiler) tops the bucket up from water within 8 blocks under it or
beside it, out of the world's counted water (`Liquids::scoop`). No pipes exist: `copper pipe` is an item only. The
recipes' own comment calls these times a taste default: really boiling a cubic metre takes 2.6 GJ, over two hours
of the steel boiler's fire. Where the boiled water goes was not found in the furnace code; it does not seem to reach the air.

**Fuel and heat** today (`data/recipes.toml`, `crates/engine/src/furnace.rs`)
- A fuel item burns a fixed number of seconds toward a flame heat: a log 40 s at 1150 C, coal 80 s at 1300 C,
  charcoal 30 s at 1450 C. The same in every furnace.
- A furnace row has a top heat, a rise and a fall (C per second), and `hrr`, its fire's power in watts: 75 kW for
  the portable boiler, 300 kW for the steel one. The `hrr` only sets how much oxygen the fire breathes (ADR 0311).
- So fuel is not counted by energy. One log gives 3 MJ in the portable boiler and 12 MJ in the steel one. A real
  cubic metre of oak holds about 11 GJ.
- The boiler turns 300 kW of fire into 3 kW of shaft: 1 %. The first real engines gave 0.5 to 1 %, later piston
  engines 5 to 10 %.
- Elsewhere the world does count heat by real laws (`data/thermal.toml`, water's phases in
  `crates/engine/src/liquid/phases.rs`), on two world constants: every heat flow 6 times real, every stored heat
  50 times lighter (`interior::HEAT_PACE`, `LIGHT`), so what stored heat holds back runs 300 times real.

**Shafts** (`data/shafts.toml`, `crates/engine/src/shaft.rs`): everything joined turns at one speed; each tick the
sources' torque less the loads' and the friction, over the inertia, changes it. Gear ratios, flywheel, clutch,
conveyor. Measured at 1.7 microseconds a line a tick (`docs/perf-debt.md`).

**Electricity** (`data/power.toml`, `crates/engine/src/power.rs`, `crates/server/src/power.rs`)
- Machines that touch face to face, or through `copper cable`, are one network, found by a flood fill after an edit.
- Stepped once a second. Power only: what is made against what is wanted gives one share for the whole network.
  Lamps first, the rest into stores, stores give back when short. Energy is booked: made + drawn = used + charged
  + spilled.
- Sources: solar panels, and the **dynamo**: 200 W at its shaft's full rate (3 rad/s), a load on its shaft only while
  its network asks. It is asked for all or nothing.
- Uses: the lamp (60 W, lit only with all of it), the vacuum pump (100 W, works at the share it gets).
- Store: the electric flywheel, 9 MJ, 10 kW in or out. The charge is not saved: a restart empties every store.
- No wire loss, no limit on a cable, no overload. The code calls both shortcuts.
- To put the steel boiler's 3000 W on a wire today takes about 12 dynamos, each behind a step gear.

**Other things of more than one block**
- The bloomery and the blast furnace are one block each. Bellows work by standing beside a furnace on a shaft.
- The crusher lines up with the shaft beside it; rails turn to meet each other; the steam digger bores a 3 x 3 hole.
- Models may be larger than their block: the formed boiler's one model fills the 27 cells.
- Build guides exist (`data/guides/*.toml`, ADR 0239), with a multiblock template. No guide shows the steel boiler.
- `data/structures/` holds world generation's shapes (a boulder, an oak) as layers of letters with a key.

**Designs already written.** `docs/design/networks.md` proposes one graph for shafts, pipes, wires and belts, and
for wires a flow per cable, by a tree solved exactly or by relaxation, "to be decided by a spike".
`docs/design/progression.md` says what the player should feel: too little supply and machines slow, too much
through a cable and it melts, a long thin line loses power.

## 2. How other games do multiblocks

"Read" means the page was opened for this note. "From memory" means it is how the game is generally known to work
and the page could not be opened; check before leaning on a detail.

| Game | Shape | Formed when | What it becomes | Guide | Cost |
|---|---|---|---|---|---|
| Vintage Story (read) | a box up to 5 x 6 x 5, placed whole | on placing: filler blocks fill the box | one block and fillers that pass clicks to it | none needed | no scan at all |
| Factorio, Satisfactory (from memory) | one entity on a footprint | on placing | one entity | a ghost before placing, blueprints | none |
| Immersive Engineering (partly read) | a fixed pattern of plain blocks | a hammer on its middle block | one machine: a master and dummies | its manual, layer by layer (from memory) | on the click only |
| GregTech (from memory) | a fixed pattern round a controller, with hatches for items, fluids and energy in free wall cells | the controller checks, on a timer and on changes | blocks stay blocks; the controller runs | a preview in the recipe viewer | the timed check is a known cost |
| Mekanism boiler (read) | any box of casing from 3 x 3 x 4 to 18 x 18 x 18 | when the shell is whole | blocks stay; one shared state | none | a lag report exists for the largest sizes |
| Railcraft boiler (partly read) | a firebox under tank blocks, a few sizes | when whole | blocks stay | none | not known |
| Create (from memory) | a fluid tank becomes a boiler when an engine is put on it | on its own | the tank | its "ponder" scenes | small |

What the boilers do (Mekanism read, the rest from memory or search results):
- Mekanism: size sets everything. Output is the least of three limits: water, steam room and heat.
- Railcraft: more tanks, more steam. Heat builds slowly and a hot boiler burns fuel better. A boiler run dry and then
  given water explodes.
- Create: the boiler's level is the least of its heat, its water supply and its size. It tells the player which of
  the three holds it back.
- Factorio: a fuel item is an energy (coal 4 MJ). The boiler burns only what the engines ask for. Water comes by
  pipe from a pump at the shore. Nothing bursts.

Lessons
- Forming on an event (a placed block, a click) costs nothing while idle. Checking on a timer is what costs.
- A fixed pattern is easy to teach and to draw a guide for. A free size is a design game of its own.
- Hatches in free wall cells (GregTech) let one pattern serve many layouts. That is the "port" idea below.
- "The least of three limits", shown to the player, is the clearest boiler model seen.

## 3. How other games do electricity

| Game | Simulated | Too little supply | What limits a wire | The player thinks about | Server cost |
|---|---|---|---|---|---|
| Factorio (read) | power only, one pool a network | every machine slows by supply / demand | nothing | enough generation, accumulators for the night | grouped buffers, very cheap |
| Satisfactory (read) | power only | the whole grid trips; a lever resets it | nothing | never exceeding capacity, storage as a cushion | very cheap |
| Oxygen Not Included (read) | power only | not stated on the pages read | the weakest wire's rating caps the whole circuit's consumers (1, 2, 20, 50 kW); over it, wires take damage | splitting circuits with transformers | cheap |
| Immersive Engineering (search results) | energy packets | machines wait | a cap a wire tier; loss by length; an overloaded wire burns | wire tier and distance | per packet |
| GregTech (search results) | voltage tiers (each 4 times the last) and amps | machines wait | loss a block a amp; too many amps burn the cable; too many volts destroy the machine | tiers, transformers, cable choice | known as heavy |
| Mekanism (from memory) | energy as a number, one buffer a network | machines wait | a transfer rate a cable tier | little | cheap |
| Create (from memory) | stress: capacity against impact | the whole network stops | nothing on the shaft itself | adding sources before machines | cheap |
| Electrical Age (search results) | a real circuit solve, volts and amps at every node | voltage sags | real heating | real electrical design | no figure found; solving is the heavy part |

Lessons
- Every game that runs large factories simulates power only. A voltage at every node is rare and heavy.
- Short supply has two schools: everything slows (Factorio) or everything stops (Satisfactory, Create). This game's
  design already chose slowing.
- Oxygen Not Included puts the limit on the whole circuit, not on the cable that carries the power. It is cheap, but
  one thin wire anywhere caps everything, and the game needs transformers to live with that.
- Loss by distance and wires that burn (Immersive Engineering, GregTech) give cables a reason to be chosen.
- Voltage tiers are a progression gate, not physics the player needs. ADR 0303 already ruled them out.

## 4. Multiblocks for this game: three designs

All three keep what must hold here: the server decides, the tick is deterministic, nothing runs per tick for a
structure that is not changing, and the content is data with a schema and tests.

### M1. Placed whole
One item places the whole boiler. Its model fills 3 x 3 x 3 and the server sets filler blocks in the other 26 cells
(Vintage Story, Factorio).
- Data: a block row gets a `size`. Detection: none. Break: any cell breaks it all and drops the item.
- Cost: none. The player sees a ghost of the footprint before placing.
- For: the least to learn, no half-built states. Against: no building, no ports to choose, and one item must hold
  all the steel, so the structure cannot grow as the player finds metal.

### M2. A fixed pattern in data, with ports (recommended)
What the boiler does today, read from a data file instead of Rust.
- Data: a `[[multiblock]]` row with layers of letters and a key, as `data/structures/` and the recipes' grids do.
  Each key letter names the piece placed and the block it forms into. A **port** letter lists several pieces that
  may stand there. A sketch, not a schema:
  ```toml
  [[multiblock]]
  name = "steel boiler"
  heart = "H"                      # the cell that carries the machine
  layers = ["CWC AHA CCC", "CCC CCC CCC", "CCC CVC CCC"]
  [multiblock.key]
  H = { placed = "steel firebox", formed = "steel boiler" }
  C = { placed = "boiler casing", formed = "boiler wall" }
  V = [{ placed = "boiler casing", formed = "boiler wall" }, { placed = "safety valve", formed = "boiler valve" }]
  W = [{ placed = "boiler casing", formed = "boiler wall" }, { placed = "boiler intake", formed = "boiler intake on" }]
  A = [{ placed = "boiler casing", formed = "boiler axle" }, { placed = "generator", formed = "boiler generator" }]
  ```
- Detected and formed: as today. An edit near a heart checks that heart's pattern. Whole, its blocks are swapped for
  the formed ones in the same tick.
- Broken: one piece gone turns the rest back. Formed blocks drop what was placed.
- Saved: nothing new. The blocks are the state; the machine's state is its heart's furnace.
- Why formed pieces are blocks: a shaft, a wire, later a pipe sees a formed port as an ordinary neighbour. The
  networks need no code for multiblocks.
- Cost: nothing per tick. Per edit, a look-up of the hearts in reach, then at most the pattern's cells (27 here).
- The player sees: the guide (ADR 0239) drawn from the same layers, so the guide cannot go stale. A ghost in the
  world of the cells still missing, while the player holds a piece near a heart, is a small client feature on top.
- Tests: every piece is a block, every formed block drops its placed piece, no two patterns claim one formed block,
  and the pattern forms and comes apart in each turn (today's tests, made general).
- For: one mechanism for the next machines (`progression.md` names a multiblock blast furnace), no new saved state,
  the look stays one large model. Against: sizes are fixed; a bigger boiler is another row.

### M3. A free-size shell
Any box of casings within limits is a boiler; its size sets its water, its steam room and its power (Mekanism,
Create's tank).
- Data: a shell rule (casing on the faces, min and max size, what may stand in a face) and a formula a size.
- Detected: a scan of the shell after an edit to a casing; two boxes that touch and half-built boxes need rules.
- Saved: one state a structure, keyed by a corner, since no single heart block carries it.
- Cost: the scan is up to thousands of cells for a large box, on edits only. The one big model no longer fits; the
  look has to be built from wall pieces.
- For: the player designs the boiler. Against: the most code and the most edge cases, a new kind of saved state,
  and a design game the early ages were meant to be spared.

**Recommendation: M2.** It is today's proven mechanism with the shape lifted into data, it costs nothing per tick,
and ports give the choices the ask needs without a free-size solver. M1 is right for machines that are only large
(a model bigger than its block), M3 can come later for tanks if play asks for it.

### The steel boiler as the worked example (on M2)

- **Water: an intake port.** A `boiler intake` piece stands in a side cell of the bottom layer. It lifts water from
  the world's counted water touching it or within 8 blocks under it (the pump's rule and code, moved inside), into
  a tank in the boiler that holds one block of water in place of the bucket. Real boilers fed themselves this way
  from 1858, by an injector worked by their own steam. The pump stays for the portable boiler. When pipes are
  built, a pipe joins the same port and the 8 block reach can go.
- **Fuel by its energy.** Give each fuel an `energy` in joules beside its flame heat, and let the firebox burn at
  its own power (`hrr`). Then a fuel lasts energy / power, and the same log no longer gives four times as much in a
  bigger fire. With the world's own rule (what stored heat holds back runs 300 times real), a cubic metre of oak is about 37 MJ:
  two minutes in the steel boiler's 300 kW fire against today's 40 s, eight minutes in the portable one.
- **Steam from the fire's heat.** Water boiled per second = the fire's power x the boiler's efficiency / the heat
  it takes to boil a kilogram. On the same world rule a block of water lasts about 45 seconds at full fire (today:
  five minutes a bucket). A log then boils about three blocks of water, as it really would. Whether that is too
  thirsty is a taste call; the intake makes it the lake's problem, not the player's.
- **The least of three, shown.** The boiler's steam is the least of what its fire, its water and its demand allow,
  and its window says which one holds it back (Create's idea). Pressure, the safety valve and the burst stay.
- **Output: the axle cells are ports.** A casing there forms a shaft's end, as today. A `generator` piece there
  forms a wire's end: the boiler is then a source on the wire network, its 3000 W less the sixth the dynamo's
  windings lose, 2500 W. One end can be a shaft and the other a wire. "Every generator is a shaft turning a dynamo"
  (`progression.md`) stays true: the shaft is inside the model.
- **A cheaper way to the wire, for comparison:** leave the boiler alone and add one block, a large generator on its
  axle, as two data rows and a model. It meets "a wire output" with almost no code, but the wire starts one block
  outside the boiler.

## 5. Electricity for this game: three designs

All three keep ADR 0303 (one electricity, no tiers), the booked energy, and the step once a second.

### E1. The pool (today, finished)
One share a network: supply against demand. Add only what is missing: the stores' charge saved, a dynamo asked for
a part of its power, lamps that dim.
- The player thinks about: enough generation, storage for the night.
- Cost: measured at 13 microseconds for 10,000 nodes. Realism: energy is conserved, nothing else.
- Against: a cable is only a connection. The two ways to get it wrong that the design asks for cannot happen.

### E2. The pool, with a rating a network
Each cable kind has a rating in watts; a network whose machines draw more than its weakest cable's rating damages a
cable (Oxygen Not Included). Loss as a flat share by the network's cable length.
- Cost: as E1. The player thinks about: never mixing a thin cable into a big network.
- Against: a thin cable to one lamp caps the whole factory, which is neither real nor easy to guess. The game it
  comes from needs transformers to make it livable, and this game has none.

### E3. The pool, with a flow in every cable (recommended)
Supply and demand stay one pool, so short supply still slows every machine alike. On top, each cable run gets the
power that really passes through it.
- **How it is solved.** The network is a graph of machines and junctions joined by cable runs (a hundred blocks of
  cable are one run, `networks.md`). A spanning tree is taken from the network's lowest cell; the power through a
  run is the sum of what lies beyond it, in one pass from the leaves in. A cable that closes a loop carries nothing
  (a later solver can lift that).
- **One voltage, real copper.** At one fixed voltage (240 V is a taste default) a run's current is its power over
  the voltage, its loss is current squared times its real resistance, and its limit is the current its thickness
  can carry without overheating. Real copper gives playable numbers by itself:

  | Cable | Copper | Carries | Loss over 100 m at 3 kW | Loss over 100 m at its limit |
  |---|---|---|---|---|
  | thin (today's copper cable) | 1.5 mm2 | 3.6 kW | 6 % | 7 % |
  | thick | 16 mm2 | 18 kW | 0.6 % | 3.4 % |
  | bus bar | 150 mm2 | 72 kW | under 0.1 % | 1.4 % |

  So the first cable carries about one steel boiler, a long thin line visibly loses power, and a bigger plant
  wants a thick trunk with thin branches. No tiers and no transformers are needed for that.
- **Overload.** A run over its limit heats, by the heat the world already counts, and after some seconds melts: a
  block edit, with smoke first as a warning. A **fuse** block that breaks first and is cheap to replace gives the
  player a safe way to find the weak spot.
- **Storage.** Today's stores, with their charge saved.
- **Cost.** Measured in `prototypes/wire-tree`: 37 to 48 microseconds for one network of 10,000 nodes, solved only
  when a source or a load changes and once a second for the stores. The design budget for all networks is 2 ms a
  tick. Building the graph after an edit is the larger cost and is the same for every design.
- **The player sees:** lamps dim and machines slow when supply is short; a cable that smokes, then melts, where too
  much passes; a reading on a cable looked at ("2.1 of 3.6 kW, warm, 4 % lost"); a thick trunk as the fix.
- **For:** it is the behaviour `progression.md` and `networks.md` already ask for, the numbers are real, and only
  the cable that is overloaded fails. **Against:** rings carry nothing through their last cable until a later
  solver, and a fixed voltage books too much loss on a line far past its limit, so a run's flow must be capped at
  its rating.

### Looked at and not proposed: a voltage at every node
The fully real model, as Electrical Age does. In the spike a relaxed solve of the same 10,000 nodes took 170 to
300 ms from cold (3,700 to 5,700 sweeps), against 0.05 ms for the tree. Its behaviour (voltage sag along a line) is
also the hardest for a player to read. It is the model to return to only if loops and sag become the game.

**Recommendation: E3.** It adds the two failure modes the design wants at a cost that does not show, with numbers
taken from copper, not invented, and it leaves today's pool, stores and booked energy as they are.

## 6. What the recommendations would make wrong

Journal entries (`data/journal.toml`) that would need new text in the build round:
- `steel-boiler`: "26 boiler casings", "3000 W by shaft", "a bucket in 5 minutes".
- `pipes-gauges-pumps`: "A pump beside a boiler ... keeps the boiler's bucket full" would hold for the portable
  boiler only.
- `portable-boiler`: "A full bucket lasts 10 minutes", if fuel and water by energy apply to it too.
- `copper-cable`: its network text would need the cable's limit and loss, and thicker cables an entry.
- `electric-lamp`: "lights only while it has all of it", if lamps dim.
- `dynamo`: stays true; the generator piece wants a line.

Already out of step today, apart from this note: `copper-cable` and `wire-drawer` say three coils make three
cable; since ADR 0412 the recipe also takes a rubber.

Documents: `networks.md` (the wires' spike is answered), `progression.md` ("Power, quite real"), ADR 0402's steel
boiler and pump, the comments in `data/power.toml` and `data/shafts.toml`.

## 7. The calls

These were the note's "Not decided" list. The first choice of each is this note's recommendation.

**Answered by the developer, 2026-12-09 (ADR 0414):** 1 a fixed pattern in data with ports. 2 move the shape to
data now. 3 by pipe, and the full pipes of `networks.md` are built first (the note offered an intake piece).
4 by energy in every furnace. 5 by the fire's real heat. 6 a generator piece in the axle port. 7 1 %, 3 kW.
8 the flow in each cable. 9 yes, by real resistance. 10 it melts and may start a fire. 11 every machine slows
alike and lamps dim. 12 all three cables at once. 13 rings are solved. 14 watts only are shown.

Still open after the calls: the ring solver (a spike), the voltage behind the watts (240 V, never shown), how
fast a cable heats and what its fire catches, and whether the portable boiler's bucket follows its fire's heat.

1. **How is a multiblock made?** A fixed pattern in data with ports (M2) / placed whole as one big model (M1) /
   any size of shell (M3).
2. **Is the boiler rebuilt now or only extended?** Move the shape to data and add the ports / leave the Rust
   pattern and only add an intake and a generator piece to it.
3. **How does the boiler get water?** An intake piece in its wall, from water beside or under it / the pump beside
   it as today / wait for pipes.
4. **Is fuel counted by energy everywhere?** In every furnace (burn times change for all) / in boilers only / keep
   seconds a fuel.
5. **How thirsty is the boiler?** By the fire's real heat (a block of water in about 45 seconds) / a taste number as
   today (a bucket in five minutes).
6. **Where does the wire leave?** A generator piece in the boiler's axle port / a large generator block on the
   shaft outside / both.
7. **How much of the fire becomes power?** 1 % as today (3 kW) / nearer a real piston engine's 5 to 10 % (15 to
   30 kW from the same fire).
8. **What limits a wire?** The flow in each cable, real copper (E3) / a rating a network (E2) / nothing (E1).
9. **Do wires lose power with length?** Yes, by real resistance / no.
10. **What happens on overload?** The cable smokes, then melts, and a fuse can protect it / it melts and may start
    a fire / a breaker trips and nothing is lost.
11. **What happens when supply is short?** Every machine slows alike, lamps dim / lamps first and all or nothing
    as today / the network trips.
12. **Is there a second and third cable now?** Thin only, the others when a plant needs them / all three at once.
13. **Does a ring of cable work?** Its last cable carries nothing for now / forbid placing it / wait for a solver
    that handles rings.
14. **One voltage: which number is shown?** 240 V / another / hide volts and show only watts.

## Sources

Read for this note:
- Factorio, the electric system: https://wiki.factorio.com/Electric_system
- Factorio Friday Facts 209, the electric network's memory layout: https://factorio.com/blog/post/fff-209
- Satisfactory, the power grid and its fuse: https://satisfactory.wiki.gg/wiki/Power_grid
- Oxygen Not Included, wires and circuits: https://oxygennotincluded.wiki.gg/wiki/Wire and
  https://oxygennotincluded.wiki.gg/wiki/Guide/Power_Circuits
- Mekanism, the thermoelectric boiler: https://ftbwiki.org/Thermoelectric_Boiler_(Mekanism)
- Vintage Story, the multiblock block behaviour:
  https://wiki.vintagestory.at/index.php/Json_block_behaviors_Multiblock
- Immersive Engineering, the hammer that forms multiblocks: https://ftbwiki.org/Engineer%27s_Hammer

Seen only as search results, or stated from general knowledge of the game (the pages refused the fetch):
- GregTech cables and tiers: https://gregtechceu.github.io/GregTech-Modern/ (its cable page returned 404)
- Immersive Engineering wires: https://ftbwiki.org/Immersive_Engineering
- Railcraft's steam boiler: https://ftbwiki.org/Steam_Boiler_(Railcraft)
- Create's stress and steam engine: https://create.fandom.com/wiki/Steam_Engine
- Mekanism's largest structures and lag, an issue report as mirrored:
  https://lightrun.com/answers/mekanism-mekanism-max-size-induction-matrix-18x18x18-causes-server-lag
- Electrical Age: https://github.com/Dolu1990/eln
- Factorio Friday Facts 421, threading the networks: https://factorio.com/blog/post/fff-421

Physics: copper's resistivity 1.72e-8 ohm m; safe currents about 15 A for 1.5 mm2, 75 A for 16 mm2 and 300 A for
150 mm2 (round figures from wiring tables; a cable is counted one way, a real circuit's return doubles the loss);
oak about 700 kg a cubic metre at 16 MJ/kg; water takes about 2.7 MJ a kilogram from 20 C to steam at 10 bar.

Measured here: `prototypes/wire-tree/README.md`.
