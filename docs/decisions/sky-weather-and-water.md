# Sky, weather and water

How water is simulated, drawn and bedded; the seasons' looks; the weather the player sees and hears (clouds, rain,
snow, wind, storms); the light snapped to texels; the globe map. What holds today. Numbers in brackets are the ADRs
(`archive/NNNN-*.md`) a decision came from; INDEX.md lists every number.

## The developer's calls

- Water has momentum and waves; a generated sea now, basin lakes with the biomes; splashes as client particles now,
  12.5 cm cells later; a bucket and simple swimming; creative pours freely but counted; no endless sources [0020].
- Grass and leaves stay one block each and their look follows the season; nothing stored, nothing meshed again per
  season [0061].
- Water "still looks ugly": the look is traced and clear, still on the pixel grid [0071].
- The water's clock steps 4 times a second so ripples, foam and falls jump like pixel art instead of gliding [0071].
- Blocks set into water must not make water behave strangely [0071].
- River, sea and lake bottoms are clay, sand or stone, whatever is geologically right; dirt too, never grass [0086].
- Rain must not fall above the clouds ("its snowing while i am above the clouds") [0108].
- The weather's cloud shadow is soft and cloud-shaped, not the cells' hard squares [0076].
- Lightning is rarer than the first version: every 20 to 40 s under a storm [0076].
- Clouds feel bunched and too dense: scattered cumulus with blue between in fair weather (a look call left to
  Claude, [0108]).
- The light is snapped to the block texture's texels, so shadows read as pixel art, not grain [0108].
- Creative sees the whole globe map, survival only what it has seen; survival has waypoints on the globe too [0077].
- **Liquids and gases are one system, and nothing is faked** [0177, 2026-11-23]: an untouched fluid may follow a
  formula as long as it is the state the simulation settles to; every fluid answers to its body's gravity; the first liquids are water, lava, liquid metals, oil and toxic sludge, and they
  mix and react in the open world, not only in machines; gases follow the same logic. No tides (2026-12-21, bodies-and-orbits.md). The simulation is to be as close to real astrophysics as possible. The design and its steps: `docs/design/liquids.md` (a proposal; each step is
  spiked and measured before it is built). Open: the layer cap; gases near the ground.
- **Only real liquids: every fake goes** [0236, 2026-11-26]: "Remove all fake liquid logic, only real things from
  now" (the developer, after F9 reports of water glitching and a lake that should have been a waterfall). Water is
  never made or destroyed to keep a ledger, and generation's water is what the simulation settles to or it is
  stored. The plan and its stages: "Real water, in stages" under the water's simulation.
- Open taste calls (colours and amounts are first guesses): every seasonal colour and how long autumn lasts [0061];
  the water's colours (`WATER_FOG`, the absorption) and how fast the underwater fog closes [0071]; foam as a thin
  broken line, not surf over the whole shelf [0071]; the Low preset does not set Water [0071]; cloud height, cell
  size, how much sky the cover fills, rain density and sound levels, snow white from 10 mm of water [0076]; the bed
  numbers (35 degrees, 1 %, 8 m, 1.5 m, 0.5 m), deep sea as mud over clay, alpine lakes as bare rock [0086].

## The water's simulation (`crates/engine/src/liquid.rs`)

The server simulates; clients show it [0020].

- **Model.** Shallow water on the columns' air runs ("gaps"): one node per gap holding water, a velocity per link
  (virtual pipes). Water is in integer units, 4096 to a block (`U`), so counts are exact [0020].
- Speed carries on from link to link; friction, a thin-sheet drag and a stop speed slow it. A fall into a gap
  passes at most Torricelli's flow. A full gap under a ceiling holds 1/16 block extra per block of head, so closed
  tunnels pass pressure on [0020].
- A step is 1/60 s; the server runs as many steps as the physics does [0020].
- **Closed gaps.** A link into or out of a closed gap passes at most what would level the two heads (half the
  difference, or the room plus the rest over K + 1 once the gap is full, K = 16), shared over the gap's links; the
  gap settles in a step, full, with the pressure share that matches the sea [0071].
- **Activity.** Only awake nodes are stepped; a node sleeps after 30 quiet steps. Every 15 steps a calm body is laid
  exactly flat (binary search for its level, every unit kept) and put to sleep [0020].
- **Budget.** At most 60 000 node-steps a tick (about 7 ms). Past that, water slows down instead of the server
  lagging. The count of skipped steps goes on the stats line [0020].
- **Blocks set into water** (to generation 20; from 21 the displaced water rises and runs off, 0236 stage 1). Water a block displaced whose gap above stands over the column's generated open water
  joins that water's account (`book(reach)`), only the part under that level and not in a river, so no puddle stays
  on the block and the ledger stays exact. After a dig the column closes and is forgotten (generation's sea again).
  Test: `a_block_placed_in_the_sea_and_dug_leaves_the_sea_as_it_was` [0071].
- **Play.** B takes the bucket: left click scoops up to a block, right click pours it. Creative pours and scoops a
  full block every time, counted. Swimming is in `phys::step`: buoyancy holds a body 80 % under water, drag, jump
  held swims up at 2 m/s, walking is slower by how deep you are [0020]. (also player-and-feel: the sprint's `sub`
  share and the dive key are in 0118.)

### The water's work budget and simulation distance [0468, 2026-12-15]
Two deterministic limits on the water's step, so a flood is a short delay of the water, not a long tick (the
developer's speed-and-stability round, 2026-12-15; `Liquids::budget`, `World::step_water_near`, ADR 0468 in
code). **Cap:** at most `water_cap` awake nodes a step (default `WATER_CAP` = WATER_BUDGET's 60,000, about 7 ms of
steady step); past it the nodes ranked last (by their tile's distance to the nearest player in whole metres, then by
node) are put to sleep as a settling node is (water kept, speeds dropped) and their columns parked. **Simulation
distance:** water of a tile whose centre lies over `sim_reach` m (default `SIM_REACH` = WATER_RANGE, 256 m: as far as
a client is sent the water whole) from every player sleeps likewise at every step, so a flow running out of reach
stops at its edge; with no player on, all of it waits. Once a second (60 steps) the tiles' ranks are asked again; the
parked tiles are looked at a sixtieth a step (in key order from a cursor) and each in reach is woken whatever the cap,
the cap's pass then putting the farthest back, so a pool a player comes to wakes while a farther flood holds the cap. Only counts and the players'
places decide, never the clock: a recording logs `Ev::Sim { cap, reach }` at its first tick and a replay steps with
it; a recording without it replays with neither limit. Parked columns are not saved: a load parks again every
column whose water would still move to or from a neighbour (`pushes`), so water parked mid-flow runs on when a player
comes near, as in the running world (`parked_water_runs_on_after_a_load`). Server arguments `water_cap=` and `sim=` (0: none). Herds (sites near players), the near gas,
live snow and fire's breathing were already near-player only; no other system needed a distance.
Measured: `water_budget_cost` (ignored test, a 300 x 300 flood of 45,000 awake nodes, play build): steady step
8.5-9 ms whole, 3.8-4.1 ms under a cap of 20,000. The 2-minute soak (20 bots, planet 256, play build, PC shared)
never reaches the cap (4,000-7,000 awake nodes); its water spikes (tick max 76-150 ms before, 23-69 ms after in
runs side by side) were the flows phase taking 10-30 ms for 4-7k nodes, some 3-6 us a node against about 0.1, in
serial and pooled runs alike: the PC's other load, not the water's work, which no work budget removes.
Alternatives rejected: a wall-clock budget (replays would not replay); stepping a share of the awake nodes in turn
(a node not stepped keeps its last outflows, which the step's gather reads as sent: units lost).
Open: the soak's spikes under a shared PC (thread priority, or fewer pool threads); cap and reach as taste.

### Real water, in stages [0236, 2026-11-26]
The developer's call (above): no fake liquid logic. What stays is 0177's one exception, held by a test per formula:
untouched fluid follows a formula only where storing it and stepping it moves nothing. Everything else is stored and
moved by the forces, and no unit is booked into an account to keep the books (`book`, `sea_extra`, `reach_extra`,
`rain_held`, `lat`, the open sea's edge snap, the settle-back, `spill` to an account, the sunk-under-generation
rule of 0071, `vapour` as a sink, `ground_extra`). Built one stage at a time, each with its red test and measured
cost, each its own branch; the next waits for the last to be played:
1. **Lakes and the sea are stored where they meet anything** (a lake by a breach, a shore, an edit): the bake levels a
   lake to its spill point after the rivers carve their beds (F9 2026-11-26_14-55-44: lake 816 at layer 1629.2
   stands 25 m over a canyon floor at 1603 that its rim does not hold), and a spill over a drop is stored water the
   client's mesh draws as a fall. A block set into the sea displaces its water into the neighbours (0071's booking
   goes). Test: that lake, stored and stepped, keeps its level, and its outflow runs down the canyon; a block in the
   sea leaves the sea's units whole. World generation bump. Until stage 3, a river's baked flow is poured in as real
   units where it enters the stored region (the lake's inflow), so a stored lake and its fall keep running instead of
   draining once and going still.
   **Built (2026-11-26), generation 21 (`world::LAKE_SILLS`); a world of an earlier one keeps its lakes and 0071:**
   - *A lake holds by its ground* (`Body::sill`, world-side: after the rivers' beds are cut and the cliffs raised, so
     the bake and the map, version 13, are unchanged): its level is a whole layer (the bake's floored), and a lake
     column beside a column that is not its lake and whose ground stands under its top (a lower shore, a river's bed
     in or out, the sea's floor, a canyon) is raised to the top as its sill. A river's water never holds a lake: once
     stored it runs off. So untouched lakes are 0177's exception exactly: stored and stepped, they keep their level.
     A seam's neighbour is not looked at (shortcut: a lake on a face's seam may leak there). **A fall's lip and face
     are natural rock** (the developer, 2026-11-26, of the first film's flat grey 25 m wall: "make it look like natural
     rock"): where a sill stands `FALL_M` or more over its neighbour, it rises 0 to 2 blocks more by a 7 m noise, so the
     lake spills through notches; the dry ground within 4 columns under such a lip (`Body::sill_face`) is raised to a
     slope down from it, 2 to 6 m a column with 1.5 m of wobble, so the face weathers back in ledges and meets the
     canyon's walls, always under the lake's top; sills and faces are the province's rock to the top, its strata by
     height (`Body::lip`), and grow no plant. Clutter wades only where its cell is under the top (`<`, not `<=`: a
     lake's top is a whole layer now, so the cell at it is dry).
   - *A lake that spills over a drop is stored* (`World::store_falls`, every 2 s round each player, 128 columns; stored a few hundred columns a tick by `World::work_falls`, `FALL_WORK`, so the tick never stalls):
     where its outlet river starts `FALL_M` = 2 m or more under its level (the developer, 2026-11-26: "2 m"; lake 816's drops 26 m), the
     whole lake (up to 60,000 columns; shortcut: a bigger one stays generated) and its shore are stored and held
     (`Liquids::falls`: not forgotten for matching generation). Rivers that touch it pour in through their open end;
     the rest of its through-flow (its outlet's baked flow, at the dry-weather `BASE`) is poured where its other
     inflows end (`Liquids::pours`). Fed, it stands over its sills by the head that passes that flow (a broad-crested
     weir, 1.5 times the critical depth of the flow per metre of the sills' width), so on storing it is lifted to that
     head once: the fall runs from the first step instead of after the lake has filled (lake 816: 7.8 cm, 14 M units).
     Every unit poured or lifted is counted in `Liquids::poured` (water carried in, as `rained`; saved among the
     reaches' extras under `liquid::POURED`, no new save tail). A river's open end upstream of any stored water pours
     its flow the same way, counted, not lent by its reach's account. Shortcut: a fall lake once stored stays stored
     after the players leave (stage 3's hand-over gives it back); where the fall's water reaches the generated river
     below, the open end still books it to that reach (stage 3).
   - *A block set into water displaces it into the gap over it* and on into the neighbours: 0071's booking of the
     part under generation's level is gone (`Ground::real_water`).
   Tests: `lake_816_stands_no_higher_than_its_rim` (51 leaks before, the canyon's 25 m among them),
   `lake_816_stored_falls_into_the_canyon` (both need that seed's 4 km bake), `a_lakes_columns_stored_and_stepped_keep_
   their_level` (six lakes of the 1536 planet; without the sills lake 29 loses 4,180 units in 10 s; a river's jet draws
   the surface down by its mouth, so columns within 8 of one are not held to the top), `a_block_placed_in_the_sea_books_
   nothing_and_leaves_no_puddle` (0071 booked 3,583 units). Cost: `docs/perf-debt.md`.
2. ~~**The tide is a force.**~~ Built 2026-11-26, removed 2026-12-21 with the tides (bodies-and-orbits.md, "No tides").
   `moment`, the second the ground's caches hold for, stays.
3. **The water cycle, on two scales of one physics** (the developer, 2026-11-26: rivers must fill again and feed the
   falls, or the world goes static once loaded). Every unit is counted on both scales and crosses between them whole:
   - *The air:* each weather cell holds vapour. Open water evaporates into it by its temperature, the air's and the
     wind; the wind carries it; cooling air (lifted over mountains, a front) condenses it to cloud and rain. Boiled
     water joins it too, so `vapour` stops being a sink (liquids.md step 6).
   - *The coarse land* (the map's cells, everywhere): each holds soil water, ground water, lake volume and its
     river's flow. Rain soaks the soil, its excess runs off, the soil drains to the ground water, the ground water
     feeds springs and the rivers' base flow, a lake fills to its spill point and overflows into its river, and
     every river runs down the baked river graph to the sea. Today's reach accounts become these stores.
   - *The stored region* (near players and edits): water block by block, as now, with friction from depth and slope
     (Manning) in place of `drag_for` and `steady_speed`. Where a river enters it, the coarse river's flow is poured
     in as stored units; where it leaves, they go back to the coarse river downstream; rain on its columns lands as
     stored water. The edges move as the region grows and shrinks, and the hand-over is the test: a unit in equals
     a unit out, and a river stepped across an edge carries the same flow on both sides.
   Its pace was a taste call, settled below (48 times real, as built); the ground water already runs about 52
   times fast (0190). Risks: determinism from the seed, a save format change, the hand-over at
   a moving edge. CPU: the coarse land is thousands of cells, not millions of columns.
   *Spiked* (2026-11-26, `prototypes/water-cycle/README.md`, on the 303036600 bake): the engine's `Air` unchanged
   and its `sea` term split into counted stores. These are ground water per air column (a linear store at 0190's pace),
   a store for each of the 11,506 channel cells (holding its water for length over the rest speed, 1 s sub-steps),
   each of the 987 lakes' volume over its beds spilling by the weir law, and the sea as what is left. Runoff goes down
   each 8 m map cell's steepest descent to the first river cell, lake or sea: 72.5 % of the land reaches rivers and
   lakes. `Weather::feeding`'s split gives them 15.9 %, because it caps a river cell's whole catchment at its own
   column; that split goes. Three game years: the ledger to the unit; to the sea 38.7 m^3/s against the bake's 38.13;
   a cell's flow 1.02 x the bake's at the median (0.66 to 1.53, q10 to q90); lakes a median 5.9 cm over their spill
   (0.5 m at most); 0.15 to 0.37 ms of one thread a game second over the air's 0.7 to 1.6. The bake's rest flows are
   to come from this model's year, not the rain-less-0.02 C rule. A drained lake is back at its spill in a median
   19.8 game days (q90 223, the 64 largest over a year). This is at the air's pace, where a 30 min day rains a real
   day's rain, so the land's fluxes run 48 x real; pace and river size are one knob. The hand-over plan is
   `prototypes/water-cycle/HANDOVER.md`: one owner per river cell, the coarse store poured in at the inflow edge, a
   free outfall back into the coarse store at the outflow edge, lakes whole on one side. **The pace** (the developer,
   2026-11-26: "Keep 48x"): the water cycle runs as built, at the air's pace (land fluxes about 48 times real,
   ground water at 0190's calendar pace), so the baked rivers keep their size and the median drained lake is back
   in about 10 h of play.
   **Built (2026-11-27), generation 22 (`world::WATER_CYCLE`) on map version 14; a world of an earlier one keeps the
   reaches' accounts and its map of version 13:**
   - *The coarse land* is the spike's, in the engine (`hydro::Land`), stepped on the air's worker after each air step
     (`weather::Sim`), saved as an eleventh tail (`Save::land`). Its lakes with an outlet start at the weir head their
     outlet's baked flow gives (Q = 1.7 B H^1.5), the bake's rest by the same law.
   - *The bake's rivers are its rest* (map version 14): the year's mean runoff per air column (`Means::runoff`) runs
     down the receivers in place of rain less 0.02 mm a day per C. On the 4 km planet, over a year from the bake's turn,
     a river cell's flow is 0.58 / 0.99 / 1.30 of its baked flow (q10 / q50 / q90; the old rule 0.66 / 1.02 / 1.53), the
     sea gets 38.25 m^3/s against 40.72 baked (6 % short: lake evaporation and pits, which the bake does not count).
     The wet biomes follow the flow, so they move a little too.
   - *One owner a store*: a river cell or lake is the stored water's while a stored column with open water lies in it
     (`Ground::coarse`, `Liquids::own` at each landing of the weather, `Land::own`). Taking a store hands the stored
     water what it holds over its rest (generation's water is the rest; a fall lake stored is handed its head, lake 816
     6.6 M units, so its fall runs from the first landing with nothing lifted from nowhere); the land keeps the rest
     until the store is its own again. What the land runs into an owned store (an upstream cell's outflow, the runoff,
     rain on an owned lake) is poured at its inlet, the stored column of it standing highest, over the next 10 s
     (`Liquids::inlets`). What stored water hands open water (the level an open end holds, a body forgotten, a spill)
     goes to the store of that column (`reach_extra`, so keyed), into the land at the next landing; the sea's into
     `Air::sea`. Every unit is whole, so the air's ledger with the land's plus the stored water's carried-in count
     (`rained`) never changes. No reach pours its baked flow (`feed`, `rainfed`, `lat`, `run_reaches` and the fall
     lakes' `pours` and `lift` are off in the cycle).
   - Tests: `a_unit_in_is_a_unit_out_across_the_hand_over` (the 1536 planet, a river stored and grown every 30 s: the
     ledger to the unit, 1,770 m^3 in and 1,675 out over 150 s); `lake_816_falls_fed_by_the_coarse_land` (the 4 km bake:
     fed by the land, nothing poured from nowhere, the fall on the canyon floor; with the cycle off nothing is handed or
     fed and the fall never reaches the canyon, so it fails); `the_bakes_rivers_are_the_lands_year`, `every_unit_is_kept_over_a_year`, the save's.
   - Shortcuts: a store is owned by the stored water's open water in it, so a lake partly stored trades with its own
     coarse store (a circulation, units kept); `reach_flow` (a wheel's read) is the old accounts' only; Luna has no
     coarse land; the inlet is one column a store; in the cycle every body's sea bookings (Luna's spills too) go into Terra's sea term (kept, but carried between bodies); an owned lake does not evaporate on the land (the sea term pays it).
4. **Eruptions from the chamber**: its pressure lifts stored lava up the conduit; the counted pour at the lip goes.
   **Built (2026-11-27), no world generation bump (every world with a live volcano erupts so from now, as 0220 changed
   them):**
   - *The melt enters at the conduit's foot* (`World::erupt`): while the conduit is open, the chamber's melt over its
     rest is poured into the crater's middle column at the chamber's middle layer, counted as it arrives from below
     (`Liquids::erupted`, as `rained` counts rain), and it lifts the stored lake up the conduit; the lake spills over its
     rim's lowest notch and runs down the cone by the ordinary flow. 0220's flank vent (`vent`, `VENT_DROP`) and the
     lip (`Crater::lip`) are gone. A call pours at most a second's flow: a coarse step (`/timewarp`) fills the chamber
     on the world's clock, but the lava's flow runs at its own steps (a coarse step's whole melt in the 2 m conduit
     stood 5.5 km tall over the bowl and froze to a pillar of basalt); so under `/timewarp` an eruption does not
     finish sooner, and no melt arrives while the conduit is open (the review: a coarse step's supply outgrew a second's
     pour and the eruption never ended; some 0.6 % of an eruption's melt). A melt refused at the foot (its cell built
     over) ends the eruption, its melt left below.
   - *The lake keeps its conduit's heat* (`Body::fluid_heat`, by the liquids' `Ground::heat_of` for lava alone): lava
     in a live crater's bowl, from its ground up to the crater's depth over the lake, rests at the chamber's heat, so
     lava lifted over the lake's rest level stays liquid (before, it rested at the air's and froze in the crater).
     Water there, the bowl's air and its rock keep `rest_heat`'s (the review: water in the bowl had read 1,150 C).
   - *Bigger eruptions* (the developer, 2026-11-27, "Bigger eruptions", after the measure: a crater's lake stands some
     20 m under its lip and takes 50,000 to 104,000 m3 to overflow on two 4 km bakes, against 1,700 m3 an eruption
     held): the arc's `eruption` is `bulk` 12 MPa (was 1000), `supply` 0.2778 chamber volumes a year (one eruption
     every 3 game years still), `effuse` 80 m3/s (was 20): an eruption is 83 % of the chamber, 142,000 m3 on the 4 km
     planet, 5,300 on the small one. On seed 303036600's first live crater, one eruption runs 1,775 s; the lake first
     runs over its lip at 840 s and 9,600 m3 runs down the cone by the end, the first basalt setting; none freezes in
     the crater. The small planet's lake stands 5.9 m higher after one and spills on the next.
   - `MAX_BOMBS` (0243) caps every bomb in flight, hot or cooled to scoria: an eruption of minutes threw 40 at once.
   - Tests: `an_eruption_lifts_the_lake_up_its_conduit_and_spills_over_its_lip` (the first second's melt all in the
     conduit's column, 3,228 m3 over the lip from three plugs' melt on the small planet, nothing frozen in the crater;
     red before: the melt went to the flank vent), `an_eruption_refused_at_its_conduit_ends`; the ledger test now also
     counts the crust a still-flowing node holds; `an_eruption_at_a_coarse_step_ends`,
     `only_lava_rests_at_the_craters_heat_in_its_bowl` (the review's, each seen failing).
   - Shortcuts: the melt enters at a fixed flow, not one the overpressure drives through the conduit; the risen lake
     does not drain back as the chamber's pressure falls (it stays up, so the next eruption spills at once); lava
     bombs' melt is still not taken from the chamber (0243). Cost: `docs/perf-debt.md`.
Alternatives rejected: patching each glitch inside the counted model (a drawn sheet over a generated drop): it is
the kind of fake this replaces.
Replaces: 0020's counted sea and `sea_extra`, 0059's reach accounts and runoff (stage 3), 0067's tide as a level, 0071's
booking of displaced water, 0190's formula exchange at the table's edge, 0196 and 0220's counted pour, each when its
stage is built.
The developer's answers (2026-11-26): untouched sea and lakes stay generated at rest (0177's exception, a test per
formula), stored only where something touches them; stage 1 starts now, with a world generation bump (old worlds
keep their lakes). **No tides** (2026-12-21; on 2026-11-26 they were kept real
and small): the tide grows as the raiser's density times its apparent size
cubed, so a metre needs Luna about 10 degrees wide, circling faster than Terra turns, and under the perfect eclipses
of 0041 a sun as wide and a year of about 4 days. At the real sizes Terra's
springs were 0.55 mm.

### Heat runs on two constants: a pace of 6 and blocks that store a fiftieth [0200, 2026-11-24]
The developer: "pace 6, bulk 300". **No one speed can serve:** a process held back by a block's stored heat (a
pond's ice, a pot's boil, a pit of lava's freeze) takes days to months at real rates, because a block is a tonne,
while small and surface ones (a flame across a plank, a hand by a fire) take seconds to hours; one factor fast enough
for the first makes the second instant. So heat runs on **two world constants** (`interior::HEAT_PACE`, `LIGHT`,
beside `G` and, like the stronger G of ADR 0180, a taste call): **every heat flow is `HEAT_PACE` = 6 times the real
one**, without exception (every conductivity, film coefficient, radiative term and contact term: `liquid::surface`
and `loss`, the rock's effusivity, `phases::Phases` k, k_ice, h and the sea's flux, the held rock's `ROCK_K`, a hot
fluid beside an ice block), and **every block and fluid stores `LIGHT` = 50 times less heat** than it really would
(specific and latent heats of water, ice and lava; the rock's volumetric heat, so its effusivity goes as
sqrt(6 / 50)). Densities, units and temperatures are untouched; the vapour curves keep the real latent heat.
What follows: what a block's heat holds back runs **300 times real**, a body that is not a block (a creature, later)
feels the pace alone, every steady temperature is the real one (T*, the rest depths, 100.000 C, 1.946 C at 700 Pa, the
sea's rest ice), and both sides of every exchange run on one rate, so ratios hold (a skin of lava boils the same water).
The closed forms say so: Stefan's growth rho L / dT (d^2 / 2k + d / h), the cube's melt 3 rho L / (5 h dT), the contact
term's 1 / sqrt(pi alpha t) (alpha 300 times, e sqrt(6/50) times) each come to real time / 300 (asserted in the tests).
Sublimation's vapour carries the real latent heat at the pace out of a block that stores a fiftieth: its mass flux is
300 times real, its surface the real one. **The one row exception:** a fluid row's `heat.pace` (`data/fluids.toml`,
over 0, default 1) slows its own loss to the air and rock; lava's is 0.5 (the developer, 2026-11-24, "make heat loss
a bit slower", so a flow runs further), so lava freezes at 150 times real. `react` has no rate: a skin a second, its
heat (real, in ratio, `LIGHT` cancels) exactly the water's boil; lava beside an ice block gives it the plain pace.
Matter flows keep the world's clock (an eruption's supply and `effuse`, ADR 0196; ground water, 0190). The calendar's
real-year factor is no longer used for heat. **Cost accepted:** a winter grows more ice than a real one: a pond under
-10 C air over a game winter (a quarter of 601,200 s, the real equivalent 4.5e7 s) by Stefan grows about 2.3 m,
against 0.9 m in a real three-month winter (2.6 times; it was a real winter's at 0187's 52.5).

| Tests (game seconds are seconds of play) | real | at 0187 | now (hand) |
|---|---|---|---|
| a block of water down an open shaft on 300 C rock, air 300 C (by hand) | 2.1e5 s | 2.1e5 s (58 h) | 700 s (12 min) |
| 4/3 block on 200.3 C rock under 199.6 C air (1536 world) | 816,748 s | 813,000 s | 2,760 s (2,722) |
| 4/3 block sealed in on 300 C rock | 3.91e6 s | 3,910,800 s | 13,080 s (13,036) |
| 1/8 block on 1000 C rock, one atmosphere / 700 Pa | 185,710 / 94,370 s | the same | 620 s / 320 s |
| 4/3 block in a shaft on 400 C rock under 20 C air, to one block | 3.18e6 s | 3,184,200 s | 10,560 s (10,621); rests at 0.843 m |
| 3 x 3 pit of lava two deep freezing through (lava at 150x) | about 5.2e5 s | about 5 days | 3,191 s at dt 1, 3,250 at dt 10 (3,467) |
| a sheet of lava half a block deep (by hand) | about 7e4 s | the same | about 470 s; liquid its first 130 s |
| a sheet an eighth of a block deep (by hand) | about 5e3 s | the same | about 33 s |
| an ice block's melt in +10 C air | 1.34e6 s | 24,540 s | 4,140 s (4,470) |
| the pond's two Stefan blocks under -10 C air | 9.9e6, 3.5e7 s | 188,820, 664,320 s | 33,000, 116,220 s (33,046, 116,242) |
| an ice block sublimating in no air | 3.2e6 s | 60,180 s | 10,380 s |

Replaces: 0187 (both its paces) and the single 52.5 pace on every flow drafted earlier on 2026-11-24; 0191's "gas
near a fire runs at real rates"; the real rates of 0193 and 0195 for lava and rock.
A coarse step never carries a fluid's heat past its place's temperature, and it freezes only from heat taken below
its freeze point (a thin sheet on ground over the freeze point stays liquid at any step). A fluid beside another
fluid loses nothing through that face (the exchange is `react`'s alone); through a face on an ice block it loses
exactly what `thaw` melts by (one function, `liquid::ice_face`, at the plain pace). A sheet frozen short of a block
is kept by its column (`Liquids::crust`, under a block, saved as a fifth tail) and joins the next freeze there.
Limits: `react` runs once a call, not by `dt`, so under `/timewarp` lava meeting water reacts slower than the rest.
An eruption's flow crusts in minutes at lava's 0.5: its 64 m3 on the small planet's cone (poured in 64 s) is 22 %
frozen at 80 s, half at 110 s and all by 190 s, so a flow runs a short way down the cone; the row's number is the
developer's knob. Rock frozen short of a block is held unseen (shortcut until layers in eighths, ADR 0189, can show
it). Stefan's growth in `phases` steps on the ice's thickness at the step's start, so a coarse step grows a thin
sheet too fast (shortcut: the closed form across a step when the warp makes it matter). A block of ice is still U
units, and its stored heat is its row's over `LIGHT` like every block's.

### Gas near the ground and fire that spreads [0191, 2026-11-23]
The developer's calls on the near-gas spike (`prototypes/near-gas/README.md`), not built yet (roadmap, the world
queue's step 8). Gas is sparse 1 m cells kept only where the air is off rest, conserving with the 128 m cells;
fire spreads by heat reaching the next block's ignition point, with the flame's sub-cell terms from the fuel's
row. **A forest can burn down**, simulated where a player is near and finished by a cheaper rule far away.
**Fire leaves solid char that stands**; a burnt build falls only once structural collapse exists. **Apes
breathe from their cell**: smoke and CO2 suffocate. **Fire and its gas run on the world's heat** when built
("Heat runs on two constants", 2026-11-24, replacing "gas near a fire runs at real rates"): fire's spread across a
surface follows the pace, about a minute a block of dry wood in still air (the spike's 6 minutes over
`HEAT_PACE` 6); a block's burn-out is decided when fire is built and must stay longer than the spread.

### Ground water: a table, flooded caves, springs [0190, 2026-11-23]
The developer's calls on the ground-water spike (`prototypes/ground-water/README.md`): the water table is the rest
state of Darcy flow, baked and counted per 8 m map cell where touched (a well or cave trades with its cell by a well
index). **The whole ground-water clock runs at the calendar's pace** (`Ground::calendar`, the real year over the sky's: it is
rain-driven and cannot be sped up in part; ADR 0200 took heat off that factor, ground water keeps it). **Caves below
the table are flooded.** **Springs start visible streams.** The bake's added time is accepted (`docs/perf-debt.md`).
New worlds only (generation 12, map version 10); every older world generates and stays dry as it was.
Built (2026-11-24), what holds:
- **The table** (`bake::ground`): steady unconfined Dupuit flow, div(K b grad h) + R = 0 under the ground, the sea,
  lakes and the bake's rivers as fixed heads, the ground as a ceiling. K and specific yield are rows of
  `data/rocks.toml` (`[water]`: the rain's recharge share, the `tight` K under which a rock is an aquifer's floor);
  the floor is the first tight layer under the ground, else the crust's bottom; tight rock at the ground has no
  table. Recharge is the share of rain less evaporation (at least a tenth of the rain). A link's conductance is the
  harmonic K times the mean thickness over the higher of its two floors (so each cell's balance has one root).
  Solved by over-relaxed Gauss-Seidel (omega 1.9, halved toward 1 while the residual stops shrinking; each cell's
  head by Newton in a bisection bracket; one thread, index order, deterministic) to a millimetre (`ground::TOL`), at
  most 20,000 sweeps (`ground::SWEEPS`); a field not settled by then is kept, and the map records the sweeps and the
  residual (`Map::solve`, `report=1`'s `ground_water.solve`). On **160 cells a face edge on every planet**, not the 8 m map cells: the 8 m solve on the 4 km planet ran 3 hours unsettled (its time goes as
  the edge's fourth power). Each solve cell is the mean of the map cells under it, held at its lowest drain; the
  table on the map cells is read back bilinearly (over a cube edge from the next face's cells, as the solve links
  them) and never over their own ground. The map keeps it per 8 m cell.
- **Springs**: a solve cell held at its ground seeps the recharge uphill of it; the flow goes to the lowest map
  cell under it where the table meets the ground, else the lowest with an aquifer. A spring of a litre a second or
  more (`ground::STREAM`) starts a stream down the drainage to a river, lake or the sea, laid as river reaches (water
  in the world); one that runs off the drainage is not laid. The springs themselves are not kept (the map keeps the
  table only), and their flow is the bake's rest state, not counted water: only the reaches they lay are in the
  world, as generation's water.
- **Flooded caves**: a cave whose floor lies under its column's table holds generation's water to it (a closed one
  full under it, at the pressure that puts its head at the table; one open to the sky a pond at the table). It is
  generation's water as the sea is: not counted until touched, then stored with the ledger unmoved. Drawn by its
  own flat surface quads in level-0 chunks.
- **Wells** (`Liquids::seep`, once a second on the server): a stored gap of water alone whose floor lies under its
  column's table trades with its map cell by Peaceman's index, Q = 2 pi K b / ln(0.198 dx / r_w), r_w 0.198 m,
  never past the cell's head. A dug hole under the table is stored dry and fills. A touched cell is counted in
  micro-units (`SUB` = 65,536 a unit) and draws from its four neighbours by Darcy, an untouched one at rest, never
  past equal heads (a fast rock's K would carry a pair past them in a step and swing); back
  within 1/64 m of rest with nothing owed it is dropped. **The ledger**: `counted()` carries `ground_extra` (units
  the aquifer took from stored water) and `ground_ledger()` (touched cells' water off rest and owed, less what the
  rest gave them, `rim`, less `ground_extra`) is always 0. Saved and hashed with the server's water.
- **`technoape-server report=1`** prints `ground_water`: the table's depth by province, the wettest and driest
  quarters, the share of tight land, springs and their streams, the flooded caves, the depth at and round the spawn,
  and how the solve ended (sweeps, residual, settled).
- Shortcuts: one rock's K a column (the top one's, layers unfolded); a well's cell over the ground does not seep
  (water poured into a well runs off at the rim); a touched cell trades with its four neighbours only; a layered
  gap (oil on water) takes no part.

### A dug space takes ground water slowly enough to bail [0527, 2026-12-18]
The developer's, from a mine 121 m down: "ground water is tad bit too much ... u should be able to clear it". A gap under
the table traded with its cell as a well through the aquifer's whole thickness (b some 100 to 200 m for a gallery two
blocks high) at the calendar's pace (52 times real): at 100 m of head a column of jointed basalt took some 2 m3 a second,
so a gallery was full the second it was dug and a bucket did nothing. Two changes to `Liquids::seep`'s well trade, no
new state:
- **b is the gap's own wetted height in the aquifer** (the cell's head or the gap's, no higher than its ceiling, over
  its floor or the aquifer's): partial penetration. A shaft open from the ground still counts all it stands in; a gap
  wholly under the aquifer's floor takes none.
- **The well trade runs on the world's clock**, as every other flow into a player's hole does. The calendar's pace
  stays where the rain sets it: the cells' Darcy trade with their neighbours, and the bake's table.
What it gives: Q = 2 pi K b / ln(dx / 1 m) times the head, a column. A gallery two high 100 m under the table: basalt
(1e-6 m/s) 0.6 l/s a column, a block in 28 minutes; andesite a tenth; sandstone and karst limestone 6 l/s, a block in
under 3 minutes a column (a wet mine: a sump and a pump). A shaft 3 m under the table in sandstone fills in hours, not
minutes: a well for water is dug deeper (its rate goes as depth squared) or beside open water. The seep never stops
(the cell's neighbours hold their rest); it is slow enough that a sump bailed now and then keeps a mine workable.
Shortcut kept: no cone of depression past the cell's four neighbours, so pumping does not dry the rock round a mine.
No format moved (save, wire, map, `made_hash`); a recording made before replays to other water. Replaces 0190's "at
the calendar's pace" for wells and its b.

### The ground water lies deep and stays in the rock [0461, 2026-12-12]
The developer's, after "still cannot find caves": "ease up on the water table too ... make it less prevalent ... or make it
so it's kind of stored in the block so it only comes out when you mine it". From generation 32 (`world::DEEP_TABLE`, the
number of the day's desert hills: worlds of that generation made earlier the same day get it on their next load):
- The table a column sees lies at least 16 m (`ground::DEEP_DRY`, was 3) under the ground away from open water and
  wetland: a hole, a cellar and a shallow mine stay dry; beside a river, a lake or the sea it still stands at their level.
- Caves are made dry at any depth (`Body::ground_water_col` gives none). The rock still holds its water: a gap dug
  below or beside a cave, its floor under the table, fills by `seep` at the old pace (and may run on into the cave); a gap
  whose floor is in the cave itself never does (`liquid::Ground::dry_cave`), whatever is built there. (On the 8 km planet of seed
  362277500 30 % of the caves' balls were flooded before, the table 4.6 to 11 m down by province.)
- The bake, its springs and rivers are unchanged. Wells must be dug deeper, or beside open water.
Replaces, from generation 32: 0190's "caves below the table are flooded" and 0289's 3 m.

### Shallow holes stay dry, films dry up, thin water is drawn thick [0289, 2026-11-29]
The developer's (2026-11-28): a hole of 1 to 3 blocks filled with a row of water almost anywhere, and water left by a
meteorite stayed on a block's side for days, looking like a texture. Three rules:
- The table a column sees (`Body::table_at`; caves, wells and `seep` all read it) lies at least `DRY_ZONE`, 3 m,
  under the ground, never under the level of the open water `water_at` gives there (a river's, a lake's, the sea's),
  and a wetland keeps the bake's (`map_table`), in a world of generation 24 (`world::DRY_ZONE`) on: an older world
  keeps the bake's, so its saves' cave water and ledgers hold (and its holes already filled stay filled). The bake's
  own table and its springs are unchanged (map 15). On the 8 km planet of seed 891131900 the bake's table stood within 3 m of the ground under 19.9 % of
  the dry land (11.4 % within 1 m), half of it over 128 columns from open water: valley floors where the solve on
  77 m cells met its ceiling. A hole of three blocks there stays dry; a fourth fills.
- Water under `liquid::MIN` (what the friction stop leaves on a ledge or a slope, an impact's splash) alone in an
  open gap, not in a well and not on generated water, evaporates into air whose humidity is followed
  (`Phases::evaporation`: the Lewis analogy over the liquid at the air's heat, paced as sublimation), booked to
  `vapour`. Two units at 15 C and 70 % in 54 s.
- The client draws water at least `THICK`, 0.1 layer, deep, with sides of that height; a film's sides stop at its
  own floor, never a fall.
Alternatives rejected: a new bake with a vadose zone (a new map version and generation for what a read-time rule
gives); evaporating every pond (the water cycle's balance is the rain's and the reaches', not this step's).
Open: the dry zone by the climate and the soil (one depth everywhere now); a pond's own evaporation.

### Settling water is one surface, goes round a placed block, and stops a few blocks out [0393, 2026-12-08]
The developer's (2026-12-07): settling water "looks like its stuck layer to block faces" and must look connected and
flowing; a block placed in water pushes it to the side, not on top; water spreads only so many blocks from a full
block.
- **Placing.** The water a block displaces goes evenly to the neighbours whose gap is open beside it and has room
  (`liquid::aside`, `push_aside`); with none (a shaft) it rises as before. Water only: other fluids rise. Every unit
  is kept.
- **Spread.** Water runs onto dry level ground only while it is deeper than `liquid::SPREAD`, 3/16 block (was 1/16).
  On a flat floor one block of water reaches 2 blocks out, ten reach 8, thirty reach 14. It is a limit by depth, not a
  count of blocks: nothing is lost and there are no endless sources, so more water still goes farther. At 1/4 block a
  slowly fed lake kept 254 of its 576 nodes awake.
- **Steps.** With a drop within `liquid::DROP`, 4 blocks, over level ground, thin water runs toward it all the same (from
  `MIN`; `liquid::nearer`), so a step drains whole into what lies below; the limit alone stranded a puddle behind every step's edge. An
  edge drips its film off at once (2026-11-30) only when nothing feeds it: a flow over steps stays joined.
- **Look.** The client's mesh (`water.rs`, `Near`) passes through each column's level at its middle and shares its
  edge and corner points with the water it meets. It is at least `THICK`, 0.2 block, deep; on dry ground it ends in a
  rounded front (`EDGE`, 0.6 of its depth), over a lip it bends into a sheet (`LIP`). A film under `MIN` is not drawn.
  A bent top is four quads, a flat one stays one. Normals come from the surface's slope and ripples run along the flow
  between columns; foam and ripples stay on the texel grid.
- **Lakes.** Generation's surface is drawn once a column (`sea_quads` leaves out what a lake or river stands over, also
  where its bed lies under the sea) and not on a bank just at its level.
Alternatives rejected: an edge run out to nothing on the ground (the developer: "super thin and not even connected").
Replaces: 0289's drawing of films and its 0.1 block.

### Snow lies in thin layers that build and melt [0189, 2026-11-23]
The developer: "have snow be smaller layers that build or melt over time", a slice of a block as in Minecraft,
"but our world interactions". Snow on the ground is a layer of a block's height in eighths, not a whole block. A player sinks into layers (feet on the ground under them, slowed by their depth) and walks on top of a full snow block. It is counted water: what falls leaves the air's vapour, a layer is its units, and
melt gives them back as water that runs off or soaks in (one ledger, ADR 0183). It builds where snow falls on
ground under freezing and melts by the heat at the place (air, sun, a fire, lava) on the world's heat (two
constants, 2026-11-24); enough
layers make a snow block, and deep old snow is where glaciers come from. Replaces the bake's fixed snow cover
in new worlds once built (roadmap, the world queue's step 7).

### Snow and ice in eighths: live columns near players, the formula elsewhere [0189 as built, 2026-11-24]
ADR 0189 built (`crates/engine/src/snow.rs`, `liquid::phases`). **Store:** a column's layer is its units of water
(U = 4096 a block) at a density of 125 kg/m^3: an eighth is 64 units (15.6 mm of water), a block of snow 512; it
lies on the column's top solid (`floor`) and shows `units / 64` eighths, 1 to 7. Eight eighths set the existing
`snow` block in the floor's cell where it is empty air no player stands in (a torch or a pair of feet keeps the layer at
seven eighths, taking no more; its 512 units still the layer's, `packed`) and the next layer lies on it; melting
down to a packed block takes it back. Only the server keeps it, and only where it differs from the formula: the
**live set** is every column within 16 (`LIVE`) of a player's feet on body 0 (33 x 33 = 1089 a player); elsewhere the
depth is the formula, the live air grid's lying snow (`Weather::snow`, mm of water a 128 m cell). Joining, a column
takes the formula's whole units (under a block) from that cell's lying snow; leaving, it gives back its layer (a
packed block stays a block, still lent). A column with water in its open gap (not a cave pool under it) holds
none, and is live again the second the water is gone. **Counted water:** fall takes `rain` (mm/h, where the column's air is under 0 C) from the same
cell's lying snow, then its soil; melt soaks into the cell's soil (not stored water: a layer melts to no puddle);
sublimation goes to `vapour`. A forced weather (`/weather snow`, for filming) lays and melts the live columns'
snow by its rain and temperature too; the grid and the water's heat stay the air's own. What a column takes or gives is booked `owed` to its air cell and settled at the
weather's next landing (`Weather::tick_owing`); settled from its lying snow, then its soil, then the water outside the
grid (the sea term: snow on a dry place, as a forced weather's, is the sea's vapour); what an air cell's columns take
between landings stays under what it could give at the last one (`Weather::has`), so a debt is always paid. The water ledger adds held less lent and the air's ledger lent
less owed, both 0 through fall, melt, sublimation, leaving and joining (`snow_tests.rs`). **Heat** (the two
constants, no pace of its own): melt is h(T_air) (T_air - 0) / L_f a second (L_f a unit as the water's), with no sun,
shade or ground term; under the triple point it sublimates as open ice does (`Phases::sublimation`, factored out of
`thaw`). By hand: an eighth at +5 C in still air goes in 64 x 1631 / (87.8 x 5) = 238 s of play (real heat is 300
times slower: 20 h); an hour of the grid's heavy snowfall (3 mm/h) lays 12.3 units, a fifth of an eighth, so the
first eighth shows after 5.2 h (falling snow on the live grid is a matter of hours to an eighth). **Ice in eighths:**
a water node under freezing air shows its freezing progress as ice eighths on its surface (the topmost a column) (`Liquids::ice_layers`,
floor(frac / 512), at most 7, its units still water in the node) and eight become the ice block as before; so 0195's
"less than a block never freezes" no longer holds: a third of a block freezes in eighths and melts back to exactly its
units. Lava's crust is not shown in layers (it needs its own store; not a few lines). **The player:** feet in a
layer sink to the ground under it and walk slower by `DRAG` = 0.5 of its depth (3 eighths: 0.81 of the pace); a
packed block is solid and stood on; a dig of the cell over a layer takes the layer, its water soaking in, and gives no
item; the look-at panel names "Snow" (or "Ice") and "N eighths deep, on <block>". **Wire:** `ToClient::Layers` (the
last variant) carries the changed columns once a second, every shown one on join; an older client never gets it from
an older server and a newer client joining an older server simply sees none. **Save:** a sixth tail after the crust,
written only when something is held, lent, owed or fallen short of a unit (`Snow::bare`), so a world without snow
writes the bytes it did and hashes as it did. A recording replays unchanged only for a world with no lying snow near a
player: a column joining there takes the formula's units, which moves `lent` and the hash (the recordings under
`tests/` replay as before). **Plants under snow** (the developer's call, 2026-11-24): snow builds over a plant as over
open ground, to a full block and on, and the plant is there again when it melts or the block is dug (the dig takes
the snow only), the same plant, kind and state. The plants in a floor's cell are clutter (`clutter.rs`, drawn only on
a column with no edit), so a block packed in a cell that held no edit remembers it (`packed`'s flag, in the snow tail)
and, when it goes, the cell's edit is taken away (`World::put_edit(b, None)`) rather than set to air, and the clients
are told so by `ToClient::Unedit` (the last variant) after the tick's edits: the plant is drawn again, hidden while a
block covers it and showing through a layer short of one. A cell with an edit (a cut plant's air) gets it back. **Drawing:** a slab of the
layer's height through the fx particle pipeline (Look::Block, the layer's block texture, z scaled), the 48 nearest,
rebuilt when a change arrives or the player moves 8 m; no remesh. Per second the server looks at the live columns
(a `here` per column: the weather at its air cell) and steps each; work is a few hundred nanoseconds a column.
Alternatives rejected: layers as blocks with a height (a block id per eighth: 8 rows a material, and the mesher's
cube faces); snow as stored fluid (`Liquids` is a gap fluid that flows; snow stays put); a live set as large as the
streamed view (the per-second work would grow with the view, not the players).
Shortcuts named in the code: the face edge cuts the live set (columns over a cube-face seam are not live); fall is judged by the column's air but taken from the cell's lying snow
then its soil; no sun, shade, wind or slope; the join is capped under a block (a deep formula drift shows as 7
eighths); partial ice is not walked on; slabs are not in the ray-traced scene; a block of
snow over a placed non-solid block or a player is not packed (seven eighths);
a dig takes a whole layer at once.
Open: the formula's own snow (the bake's fixed cover) stays as it is until the formula follows the live grid.

### Fluids are rows; lava, with no mixing [0186, 2026-11-23]
`data/fluids.toml` (`crates/engine/src/fluids.rs`, built in): a row a fluid, its place its kind (row 0 water,
rows only added at the end): `name`, `density` (kg/m3), `viscosity` (a whole number), `colour`, `light` (as a
block's, 0..4; a fluid with one glows), and `freeze`, `boil` ({ at = C, into }) and `reacts` ([{ with, gives,
heat }]) parsed but unused until liquids.md steps 4 and 5. First rows water (viscosity 1) and lava (2600 kg/m3,
viscosity 64, glowing orange). Not reloaded live (a kind is a row's place; a reload must reach the clients).
- **A node holds one kind** (`Node::kind`, 0 when empty). Two kinds never share a gap: a link into a gap holding
  another fluid passes nothing (a plain wall), and when two kinds flow into one empty gap in a step it takes the
  first link's and the others stay where they were. A pour into another fluid is refused. Where an edit joins two
  gaps of different fluids, the denser keeps the gap and displaced water joins its account (as 0071). Only water
  trades with the open sea, rivers and rain, is settled to the sea's level or forgotten as generation's; another
  fluid is always stored. `counted()` stays water's; `counted_of(kind)` is each fluid's, exact.
- **Viscosity** multiplies a link's friction a step: `v -= (v * visc >> 9).max(1)`, and the thin-sheet drag by the
  same factor; water's 1 is today's to the bit. Steady flow on a slope runs at 1/visc of water's; a lava dam break
  is overdamped (friction-led), so its front's time for a distance grows with the viscosity, linearly in that
  limit. Head, gravity (`Ground::g`) and every other rule are water's.
- **Wire and save** carry the kind in the top byte of a gap's units (`liquid::pack`: units | kind << 56). Water is
  kind 0, so a water-only world sends and saves the very bytes it did, every older save and recording loads and
  replays unchanged, and no save version or generation moves.
- **Look**: a glowing fluid's quads in the water mesh carry its light (7 bits a channel in `WQuad.info` bits 10..)
  and are drawn as the metal sea is (`metal_sea`, opaque, its own light); no new effect.
- A thick fluid stays awake only while the speed a head difference gives a link in a step outlasts that step's
  friction (`thick_moves`, under its body's pull); water keeps `moves`. Without it lava held still by friction
  never slept. On a slope lava still creeps for minutes before it sleeps (water runs off in seconds).
- **Play**: `/fluid <name>` sets what creative's bucket pours and scoops; survival's holds water. A stand run's
  `pour=t:di:dj:dl:fluid` pours through its server (docs/playing.md).
- **Fixed on the way:** the water mesh packed absolute layers while the GPU counts from the floor of the worlds
  before the mantle (`frame::gpu_r0`, ADR 0152), so every stored column (water too) was drawn `mantle` layers up,
  out of sight, since the mantle. Its quads are now in the GPU's layers.
Replaces: 0020's "a gap holds one number of water" (a gap holds one number of one fluid).
Open (step 4): layers by density in a gap instead of the wall, reactions (lava and water to rock and steam), the
look per fluid, lava's light into the block light and its heat on a player (it neither holds up nor hurts yet), a
server ledger for creative's other fluids.

### Lava lights, carries a body, and freezes to basalt [0193, 2026-11-23]
- **Context:** the world queue's step 2 (roadmap), `volcanoes.md` ("kept liquid by the heat"), ADR 0183 (matter
  changes phase) and 0187 (heat a source drives runs at real rates).
- **Light:** a fluid with a `light` lights the world as a lamp block does: `World::fluid_lamps` gives a lamp at the
  top cell of every stored glowing surface, one a 2 x 2 columns' patch at one cell's light, from the stored tiles
  round the camera (no scan of every node), gathered with the blocks' lamps (`gather_lamps`, nearest first, the
  Lamps setting's cap). A live crater's lake lights by its own lamps, worked out once when the map comes in
  (`Crater::lamps`): at most 16, a 4 x 4 grid of patches over it, each at its columns' mean surface and as bright as
  the 2 x 2 patches it stands for, so the lake is as bright in sum and no frame works out a lake; its columns once
  stored are left to those lamps, so none jumps. Water gives none. Taste default: that brightness and patch.
- **A body in a fluid:** `phys::step` reads the fluid at the feet (`World::fluid_surface`): it floats with
  `FLOAT x 1000 / density` of the body under (Archimedes, the body FLOAT of water's density as before), so lava at
  2600 kg/m3 carries it 0.31 under, mostly out; the vertical drag gains `3 (visc - 1) sub` a second (implicit) and
  the walk is slowed by `1 + (visc - 1) sub / 16` (a taste default). Only water is swum in (stroke, dive, under).
  Water's numbers are the old ones to the bit (its ratios are exactly 1): a hashed trace holds it. The burn is
  unchanged.
- **Heat and the freeze:** a fluid row may carry `heat = { pour, capacity, latent, conduct, emissivity }`; lava's is
  1150 C, 1200 J/(kg K), 400 kJ/kg, 1.5 W/(m K), 0.95 (basaltic lava as lava-flow models take it: Hawaiian eruption
  heat, its melt's heat capacity and latent heat of crystallisation 3.5 to 4.5e5 J/kg, conductivity 1 to 2 W/(m K),
  emissivity 0.9 to 0.95). A stored node of such a fluid holds a temperature (`liquid::Therm`, a sparse map beside
  the nodes) only while it is off its rest: poured at `pour`, mixed by units as it flows and is poured into, carried
  across an edit's regap (one heat per fluid a column). Its rest is `Ground::heat`: `Body::heat` at the place
  (`liquid::AMBIENT`, 15 C, without a map), and inside generation's lava its volcano's chamber heat, the formula's
  own reason it is liquid there, so generated lava never freezes and a stored patch of the lake rests as it is.
  `Liquids::cool`, once a second on the server (`tick`), only for those nodes: each loses heat through half its own
  depth (conduction in the lava) to the air over its open surface (radiation at its emissivity plus 10 W/(m2 K) of
  free convection, the surface's heat solved where the flows meet) and to air beside an open side, and to the rock
  under and beside it through the rock's own warming since it came (a semi-infinite solid, `sqrt(pi t) / e`, e 2200
  W s^0.5/(m2 K) for k 2.0, rho 2700, c 900). Past the freeze point the loss freezes units at the latent heat; each U
  frozen makes the node's floor cell its row's `freeze` block (basalt) through the ordinary edits (events, clients,
  save); a node frozen through hands its crust short of a block to a neighbour of the same fluid, else (a sheet) it
  froze into nothing. A cell that is taken (a player's feet, body or head, or a block set there) gets no block: the
  block's worth waits on the node and is tried the next second, so freezing buries nothing; each edit names what was
  there. Every unit frozen is booked to `Liquids::froze` by kind, so `counted_of(kind) + froze` stays
  what was carried in. Measured: a 3 x 3 pit of lava two blocks deep on cold ground freezes through in about 5 days
  (the hand calculation, 6 days, in the test); a thin sheet in under an hour; a crater lake never.
- **Save:** the heats (column, the node's floor, heat) and `froze` go after the version 22 layout's bytes, only when
  there are any; `Save::from_bytes` reads them if present, and a short or corrupt tail loads the save without them
  (logged). Each heat goes back on its column's node of that floor, else on a hot node there with none. Every
  stored node of a fluid with heat left without one, outside generation's lava, takes its row's pour heat, so no lava
  lies liquid for ever. So the version does not move: a world without heat (every
  water-only world, every older save) writes and reads the very bytes it did, and an older build reading a newer
  save with lava drops its heats (postcard ignores trailing bytes). Not on the wire: clients see the basalt edits and
  the water changes. Recordings replay (the step is in the tick and deterministic).
- **Not chosen:** a temperature on every node (water's nodes and bytes would change); a fixed timer to freeze; the
  remainder under a block rounded to a block (matter made from nothing).
- **Open:** a frozen block carries no heat, so the rock under a freezing pool is taken at the far rock's heat at once
  (a pool's last blocks freeze somewhat fast); one rock's thermal numbers for every block; lava meeting water (step 3);
  `froze` is not on the stats line.

### Fluids lie in layers by density; lava and water react [0194, 2026-11-23]
- **Context:** the world queue's step 3 (roadmap), `liquids.md` step 4 ("Mixing in the world"), ADR 0183 (matter
  changes phase), 0186 (fluids are rows, a wall between them) and 0193 (lava's heat).
- **A layer is a node.** A gap holds a stack of up to `liquid::LAYERS` (4) layers, each a node of one fluid with its
  own links and speeds, bottom-up in its column's list; a gap of one fluid is the one node it always was. Each node
  knows the units under and over it in its gap and how hard those over it press, in its own fluid's head
  (`restack`: units times their density over its own), so a layer's surface is its gap's floor plus what lies
  under it plus its own, and its head that surface plus that press. Every link rule is water's, applied a layer at
  a time through the layer's own depth in the window. Fluid passes along a link into its own fluid's layer, a dry
  gap, or, where the gap beyond holds none of it, through the link to that gap's bottom layer at the level it would
  lie there by density (`carry`); what arrives there becomes a layer of its own after the step (`layers_after`),
  sorted under the first lighter one. A gap without a fluid is dry ground to it (oil spreads over water only while
  thicker than `2 MIN`, as water over a floor).
- **Displacement:** a pour lands on the gap's top layer; a denser layer over a lighter one sinks through it at a
  Rayleigh-Taylor overturn's speed, sqrt(A g l) over the lighter one's viscosity (A the Atwood number, l a block):
  a block of water through two of oil in about 4.5 s. Emptied layers go, two of one fluid that come to touch join.
- **The cap:** a pour of a new fluid onto a full gap is refused (the bucket keeps it), a flow of one into it passes
  nothing, and an edit that joins gaps past it pushes the lightest fluid out to its account (water, as ADR 0071)
  or `spilt`: the ledgers stay exact. Water alone steps, sends and saves to the bit as before (a hashed trace).
- **Only water alone meets the sea:** a column with layers is never held at sea level, settled to it or forgotten;
  a stored calm body of one fluid is laid level by heads (`flatten`), not surfaces.
- **Lava and water react** (lava's `reacts` row, `Liquids::react`, once a second before `cool`): a lava node
  touching water (a layer on or under it, or a neighbour's beside its fluid) freezes a cell of itself, U units, at
  once into its freeze block (basalt; no obsidian block yet) at its floor, through the edits as `cool`'s are. That
  skin's heat as it cools from the node's heat to water's boil and freezes, `2600 kg (1200 J/(kg K) (T - 100) +
  400 kJ/kg)` and the reaction's `heat` (0), boils water off at `1000 kg (4186 (100 - T_w) + 2.257e6) J/kg`
  (water's new `heat` row with `vaporise`, read only by reactions so far): a block of skin at 1150 C over water at
  15 C boils 1.65 blocks, to a unit's rounding. Too little water for a skin makes the skin what it can quench; a film
  under a unit cools the lava node instead. Boiled water goes to `Liquids::vapour` (kind by kind; the air grid
  takes it in liquids.md step 6), frozen lava to `froze`: `counted_of + froze + vapour` is exact for every fluid,
  and the server's water ledger counts the steam. Each boil is an `Event::Boil { at, kind }` (the events' last
  kind) and the clients play `steam` there.
- **Wire and save:** a layered gap is one `(floor, ceil, units | kind << 56)` entry a layer, bottom-up, so the
  format does not change and a one-fluid world's bytes are what they were; an older build reading layers takes
  them as intervals in one gap (it keeps the units). `vapour` and `spilt` are a second tail after 0193's heat
  tail, written (with the heat tail before it) only when there are any; an older build ignores it, a bad one loads
  without it. No version moves.
- **Look:** a fluid other than water without a light is drawn opaque in its row's colour, lit by the sun and sky
  (`tinted` in the water shader, `WQuad.info` bit 31); the open gap's top layer decides a column's look. Oil's row:
  850 kg/m3, viscosity 4, dark.
- **Not chosen:** one node a gap with a stack of counts and one flow (layers would not flow by their own heads, oil
  could not spread over still water); instant sorting of a pour (no displacement to see).
- **Open:** a layer seen from the side under another; heat between layers that do not react; a skin by contact
  area (a lava node reacts with each node it touches once a second); obsidian by how fast it froze; steam near the
  ground (step 6); oil burning and sludge (later steps).
Replaces: 0186's "a node holds one kind", its wall and its refused pour, and "where an edit joins two gaps of
different fluids, the denser keeps the gap".

### Water freezes, melts and boils: one ledger over three phases [0195, 2026-11-24]
- **Context:** `liquids.md` step 5, ADR 0183 (matter changes phase), 0187 (two paces), 0193 (lava's sparse heat, its
  `froze` and `waiting`), 0194 (`react`, `vapour`); the rule and numbers of the spike `prototypes/water-phases`.
- **The rule** (`liquid::phases`, the spike's enthalpy method): stored water where its rest is liquid carries nothing.
  Once a second (`cool`) every stored water node alone in its gap is looked at; one open to the air (or under ice)
  where the air is under 0 C or under the triple point's pressure, or one on rock over its boiling point, is given
  lava's `Therm`. It is forgotten again when it holds no ice of its own, the air is over 0 C, the rock under its boiling
  point, or when nothing reaches it any more (a block other than ice set over it, another fluid laid on it). Heat flows
  a second (W/m^2, a column 1 m^2): to the air over an open surface, h (T - T_air); up through the ice over it,
  (0 - T_air) / (d / k_ice + 1 / h) (Stefan's law with the air's resistance, the ice holding no heat; a lid gives the
  water no heat back); from hot rock under it, through half its depth and the rock's cooling since it came (lava's;
  held rock gives steadily, through the walls too, since 2026-11-24, below).
  Past 0 C the loss is freezing progress (`Therm::frac`) while the water stays liquid and counted; once a whole U has
  frozen, its U units leave the node, are booked to `froze`, and the block of its row's `freeze` block, `ice`, is set
  through the edits as basalt is, in the node's top cell, so a pond grows ice from the top down; a step that freezes
  more sets every whole block, downward from there. A taken cell (a player) gets none: the block waits, booked, as
  0193's, and the freeze holds at that block until it is set. Gaining heat it melts its own progress first, then warms,
  never past the air's or the rock's heat, and boils whole units to `vapour` only where hot rock drives it over its
  boiling point (`frac` under 0 is the next unit's boil paid for), with an `Event::Boil`; what a melt has over is
  dropped. Under the triple point's pressure it has no liquid: (c dT + L_f) / (L_v + L_f) of it boils at once, every
  whole block of the rest freezes and what is short of a block boils too.
- **Stored sea is left to the formula in this step** (the review, 2026-11-24): a stored water node in a column of
  generated sea takes no part in freezing (no heat from cold air, no ice set); the sea's ice stays the bake's until
  the roadmap's "ice by physics" step gives the sheet a rule that returns to generation. Hot rock under it still
  boils it.
- **Ice blocks** (`Liquids::ice`, `thaw`): one placed, one the water froze, and one an edit was set beside (the bake's
  too) are followed. Each open face takes h (T_air - 0) from the air, a hot fluid beside it (lava) gives it through half
  a block of itself; the melt is held in the block, its area shrinking as a cube's (the spike's), until all of it went:
  the block is then air and its U units of water are poured there. Under the triple point it sublimates, its surface
  where the heat it takes pays the vapour leaving (Hertz-Knudsen in no air), its units to `vapour`, no water made.
- **Numbers** (water's row, `data/fluids.toml`, the solid named by `freeze.into`): L_f 334 kJ/kg, c 4186 J/(kg K),
  L_v 2.257 MJ/kg (the energy), conduct 0.6, ice's 2.22 W/(m K), molar mass 18.015 g/mol, triple point 611.657 Pa (CRC
  Handbook); the vapour curves through the triple point and 100 C at one atmosphere (the spike's fitted slope, within
  4 % of the real curve). h = 10 W/(m^2 K) free convection + 4 e sigma T^3 (about 5). Pressure: one atmosphere at the
  sea and the isothermal scale height R T / (M g) of Earth's air; a body without air 0 Pa. F = 8 / (1 / k_ice + 1 / h)
  = 15.4 W/m^2, derived from the bake's `t_sea_ice` (-8 C) so that its one-block sheet is the rest there (the real
  ocean gives 2 to 10; summer melt, which a year's mean cannot see, does the rest). **The pace** (ADR 0187): the real
  year (365.25 days) over the sky's (`Sky::year`; 52.5 for 334 days of 1800 s) on every flow with the air and sky and on
  F; rock and lava at real rates, and a pot a source heats loses to the air at the real rate. The heat step is the
  world clock's: under `/timewarp n` it runs n seconds a second.
- **The air:** the server's live air grid's temperature on the planet (`Weather::here`), else the baked climate with
  the season and the hour (`sky::temperature`), elsewhere the rock's (`Body::heat`).
- **One ledger:** `froze[water]` is units turned to ice blocks less those melted back, so the water ledger (server
  `water_ledger`) is `counted + vapour + froze + buckets - creative`: a change of phase never moves it. A block of ice
  dug or placed is not water until it melts (it then books -U from `froze`, the bake's too). Melted ice whose water
  has no place (its gap at its most layers) stays ice, booked, and tries again the next second.
- **Measured** (tests in `liquid/phase_tests.rs`, `world/volcano.rs`): a 1 m3 block in +10 C still air, 5 faces, melts
  to exactly 4096 units in 24,540 s (the cube's law by hand, 3 rho L / (5 h dT) over the pace: 25,549 s, 14 game
  days); a pond 4 1/3 blocks deep under -10 C air grows its first block in 188,820 s and its second in 664,320 s
  (Stefan by hand 188,865 and 664,352), liquid under it; 1/8 block on 1000 C rock boils dry in 185,710 s at one
  atmosphere (since 2026-11-24, below; 94,370 s at 700 Pa), never over 100.000 C, every unit in `vapour`; at 700 Pa it boils at 1.946 C; 100.00 C at 101,325 Pa,
  93.74 at 79,859 Pa (a 1 km peak at 19.62 m/s^2), -0.08 at 608 Pa (no liquid), -273.15 in no air; an ice block in no
  air sublimates in 6.0e4 s with no water made; 3 U in no air are 2 blocks of ice and 1 U of vapour in one step; a
  puddle of 2000 units at -30 C stays water; a block and a half ends as one block over half a block of water; a
  stored patch of polar sea under -20 C a game week takes no heat; a puddle half frozen melts at a 10,000 s step and
  boils nothing; water under an ice lid at -3 C a game year stays under 4 C; freezing waits while a player is in the
  cell, one block booked at most.
- **The bake's sheet against the formula** (not rebaked; stored sea does not freeze in this step, so it does not show):
  the rest sheet is k_ice ((0 - T) / F - 1 / h). It is one block (the bake's) only where the year's mean is -8 to
  -14.9 C. Colder, it is thicker (2.2 m at -16.6 C, 4.2 at -30); between -1.1 and -8 C the formula wants a sheet
  thinner than a block where the bake shows open sea. The first version let stored sea freeze by this rule and it
  crept outward over the cold sea, a column a game year (the review). The fix is the bake's sheet from the formula,
  its thickness by the year's mean at the cell (a bake format change), with "ice by physics".
- **Not built, and why:** evaporation from open water into dry air: at 20 C and half humidity it is about 6 mm a real
  day, 31 cm a game day at the pace, and with no rain on stored water and no vapour in the cell yet every stored pond
  would dry in days; it waits for the air grid's vapour and rain (step 6), and so does the sublimation of pond ice
  (the spike: a fifth faster freezing). Fires and furnaces as heat sources (their heat lives in the server's furnaces,
  not the ground); lava beside an ice block and hot rock are.
- **Save and wire:** water's heats ride 0193's heat tail, `froze` its tail, and a third tail names each heat's fluid
  (layers of one gap share a floor; a save without it restores its heats onto fluids other than water, as before); an
  ice block's melt so far is not saved (a reload starts it again, its units kept; every ice edit and its neighbours
  are followed again on load). No version moves; a world where water neither froze nor boiled writes the very bytes
  it did, and its water steps to the bit as before (a hashed trace). Clients see the ice through the edits.
- **Shortcuts named in the code:** a block of ice is U units (real ice 1.09 blocks); less than a block of water froze
  unseen until ADR 0189's "Snow and ice in eighths" (now it shows in eighths), and in no air what is short of a block boils at once; stored sea does not
  freeze (until ice by physics); water under a cave's roof or under another layer takes no part; the water under ice
  is one temperature; no heat between columns or layers; water's heat is not mixed as it flows; water beside an ice
  block gives it no heat; ice under freezing air keeps; Earth's air on every body; every stored water node is looked at
  a second (cost not measured, a feature round).
- **Limits** (the review, not fixed in this step): ice as an item is outside the water ledger: a frozen block dug and
  its item lost, or ice baked or given that melts, moves `froze` with no freeze to match; the ledger counts changes of
  phase, not the ice that exists. `exp`, `ln`, `cbrt` and `powf` in `pressure`, `p_sat`, `boils_at` and `thaw` are
  bit-stable on one binary, so a recording made on the Linux server and replayed on Windows may part where water
  changes phase.
- **Not chosen:** an ice layer in the node (a wire and save change for a thickness the block grid shows anyway); a
  temperature on every stored column (the spike: 30 times the time, 14 the memory, every save larger).
- **Open water boils on held rock (2026-11-24).** Water poured down an open shaft onto 300 C rock never boiled (64 C
  after 33 hours): the air 649 m down was the surface's 20 C, taken at the real rate, and the rock's heat came in as
  lava's contact cooling, 1 / sqrt(pi t), dying to nothing, from the floor alone. Both were wrong for rock the
  geotherm or a chamber holds at its heat. Now (`Solid::air_at`, `phases::drive`, `water_heat`):
  **Air in a hollow under the ground** is blended from the open air's to the rock's there (`Body::heat`) as
  1 - exp(-depth / 30 m), depth under the column's generated ground: 2 m down 6 % the rock's, 100 m 96 %. Air in a
  hole open upward trades with the sky by convection far deeper than the rock's own seasonal wave (2.9 m), so a pond
  in a pit or a quarry keeps the open air's weather (shortcut: one length for the shaft's convection, a rule of the
  hollow's width and depth once near-ground gas, ADR 0191, is built). At and over the ground it is exactly what it
  was; its pressure is the open air's at that height. **Held rock gives steadily**: only a cell of the planet's own
  ground (`Ground::held`: at or under its column's generated surface, not ice, not a plant; a placed block over the
  ground holds nothing), from the floor (tr - T) / (0.25 + d / 2k) and from each wall cell, by its share of the
  water's depth, (tw - T) / (0.25 + 0.5 / k): 0.25 m^2 K/W is half a block of rock at 2.0 W/(m K) (steady conduction
  from a field held far off into a sphere of the cell's half-width, k dT / r), in series with half the water's depth
  or half a block of it (k 0.6). Lava keeps its own decaying contact for the rock it warms. **It boils only where
  it can**: every flow is linear in the water's heat, so the held rock and the open air (h at the real rate) settle it
  at T* = sum G T / sum G; it boils where T* is over its boiling point by `REST_K` (0.5 K), at (sum G)(T* - T_boil),
  and where T* is under it and over 0 C it rests, liquid, with no heat entry (under freezing open air the rock is not
  counted, as before). By hand and measured: 4/3 block sealed in on 300 C rock boils dry in 3,910,787 s (the code
  3,910,800); open down a shaft on 300 C rock, the air at 300 C, a block boils in 2.1e5 s (58 hours), 4/3 in 2.7e5 s;
  on the 1536 test planet, whose rock passes 200 C (not 300) over its core, 4/3 block on 200.3 C rock under 199.6 C air
  dries in 813,000 s against 816,748 by hand. In a shaft on 400 C rock under 20 C open air 4/3 block boils to one in
  3,184,200 s (by hand 3,186,214) and rests at 0.843 m, where T* is 100.5 C; on 120 C rock under -5 C air T* is 31 C
  and it never takes a heat. Rock at 80 C under -20 C surface air keeps its water liquid and at rest, a heat entry
  dropped at the first step. A pond 2 m down a pit under -20 C air grows its first ice block 4 % later than at the
  surface (year's air -9 C). A basin of placed blocks over a live crater's flank, in air the chamber heats over 150 C,
  never boils; water in a pit dug into the flank's hot rock does. Rock passes 100 C (15 C air) about 610 m down under a
  shield and 230 m under an arc on the 4 km planet; stored water deeper boils off, generated water there is untouched
  (it follows the formula until stored).
  **Limits** (the review, not fixed): depth is measured under the column's own generated surface, so a hollow cut
  sideways into a cliff reads as deep; ice in a deep cellar melts where the year's mean is over 0 C; the air's pressure
  at depth is the open air's at that height (water boils at 100 C below the sea, not the 102 a real column of air
  gives 650 m down); the wake looks at a node's held rock only where its own column's rock at its floor or surface is
  over boiling (a hot wall of a neighbouring column alone does not wake it); under freezing open air the rock's heat is
  not counted; `h` is linearised at the air's heat (over 100 C air it overstates radiation by up to half).

### Lava drawn as a cracked crust, oil as a glossy slick with a film [0198, 2026-11-24]
The developer: "make liquids look more pretty". Lava (side bit 4 in `fs_water`, stored and the volcano's lake) is a
basalt crust (0.05, 0.043, 0.04), lit by the sun, the sky and 0.6 of the row's light, broken into 1.7 m plates (a
jittered grid's F2 - F1) whose cracks glow in the row's light; a slow swell of heat (value noise at 0.18 a metre)
widens the cracks from 13 cm to 50 cm (in F2 - F1 metres) so plates melt to open melt, adds a finer net at 0.4 of the plate size, and
warms the crust near its cracks; the crust drifts at (0.035, 0.02) columns a second. On the 1/16 m texels at
`WATER_STEPS`; a fall or a front runs molten,
streaked down. Oil (side bit 8, `tinted`) takes the water's ripple normal (`rippled`) at half the frequency, a third of
the pace and 0.05 tilt, a 6 % Fresnel to `sky_colour` along the reflected ray and Luna, a sharp glint (exponent 400
near), and a thin film's bands (a cosine palette over a drifting thickness and the angle) in drifting patches at 8 to
25 % of the sky, exaggerated over a real film's few per cent so a slick reads as oil from any angle. The water's own
look (ADR 0071: ripples, Fresnel, sky and traced reflection, glint, depth through the view ray, shore foam, falls,
under water) was already what this round set out to add, so it stays as it is.
Alternatives rejected: a crack pattern from a texture (the grid's noise is per texel already, no new binding); a
subsurface scatter term on the water's ripple flanks (tried: under 1/255 on the sea at noon, not worth its cost);
less absorption in green for clearer shallows (tried: the dim bed under the water showed more, so shallows darkened).
Open: lava's and oil's numbers are shader constants (`LAVA_PLATE`, `LAVA_DRIFT`, `LAVA_CRUST`, oil's in `tinted`), not
columns of `data/fluids.toml`, whose schema is the engine's; they move to the rows when a second glowing or tinted
fluid needs other numbers. Lava's flow direction does not move its crust (stored quads carry no flow).
A cool crack and the fine net are at least one 1/16 m texel across; past a footprint of 4 cm the cracks give way to
their mean share at that heat (0.13 + 0.3 heat^2 + 0.1 smoothstep(0.3, 0.7, heat), fitted to the pattern) and the
cores' mean lift (1.18), so a lake looks the same near and far; a fall's streaks sit on texels and fall a texel a step;
oil's far glint dims as the water's, and its film takes its share of what the Fresnel term leaves.
Limits: every pattern snaps once an hour, as the time uniform wraps at 3600 s (the water's ripples do too).
Limits: the patterns sit on face-grid columns, so they cut at cube-face seams (as the water's ripples).
Limits: any future glowing fluid gets lava's crust (side bit 4 is "glows").
Limits: oil in a cave reflects the open sky (no rays of its own).

## The sea and the ledger

- **The sea** is generated from the seed: every column whose ground is under the sea level holds water up to it.
  The sea level is 4 m under the planet's radius [0020] (also grid-and-planets: snapped to 1/8 block under a layer
  top, ADR 0021). The moon has no sea [0020].
- **No tide:** untouched, the sea stands at its one level; the shader and the physics (`World::water_surface`) ask the
  same number, so generation, swimming and the underwater test agree [0020, 0540].
- A column is stored only once water near it moves. The edge of the stored region is open sea: a stored column next
  to unstored sea, within 1.5 cm of the sea's level, is held at that level and the difference goes to the counted
  reservoir `sea_extra`. A calm body touching the open sea is laid at the sea's level; columns that are as
  generation gives them are forgotten again [0020].
- **Conservation.** `counted() = stored - generated + sea_extra` changes only when water is carried in or out. The
  server's ledger adds the buckets and what creative made or removed; it must be 0 and the soak checks it every
  tick. The save keeps stored columns, `sea_extra` and the ledger (save version 2; version 1 still loads) [0020].
- The sea's level follows its water in worlds of generation 39 on ("A sea that rises with its water", below).

### A sea that rises with its water (ADR 0660, 2026-12-24)
The developer's call (2026-11-30, `docs/design/reactive-world.md` stage 1). Not the Moon's tide, which stays out [0020]: the level moves with
the water the planet's sea holds.
- **The level** is read from what the sea has gained since the map was baked (`Air::sea`) through the map's own basin (`world::tide::Basin`:
  the water under every level, by an eighth of a layer). It goes there in steps of an eighth of a layer, an eighth of the way as each step
  of the air lands (some ten seconds): three metres in about three minutes. It stays within three quarters of a step, so rain
  and seasons never move it (measured: under 4 cm over three years, at +15 K and -25 K too). From -60 to +20 layers.
- **What moves it:** a strike that boils a sea away and the rain that brings it back; `/sea <m>` in creative. An ape's buckets and pumps
  are counted but far too small to see.
- **No block changes** but the ice that floats on it: beds, plants, sills and caves go by the sea at rest (`Body::rest_water_at`), what is
  drawn, swum in and simulated by the level (`Body::water_at`).
- **What is built:** before it comes over a built-on column, that column is stored dry; the water then runs in through its openings, so a shut
  room stays dry and an open one floods. Everybody is told in the chat before it moves by half a layer or more.
- **New worlds only**, generation 39 (`RISING_SEA`), its ground as at 38: nothing built on a shore in an older world ever floods by this.
- Saved without a new tail: its step among the reaches' water, as `POURED`. The wire: `ToClient::Tide` (protocol 0x7A_0039).
Alternatives rejected: storing the ocean's cells (ten times the water budget, [0255]); a level per sea (the map's seas are one water in
the air's account).
- **Cost:** nothing while it stands. A step beside a base of 90,000 built-on columns on the shore: under 5 ms on any tick until the whole
  base lies under water (docs/perf-debt.md).
Open: where it passes a river's level within a layer the mouth is drawn at the last layer's until the next; low land behind a dike fills all the same, as every low column holds the sea; ice on land and dry worlds' first sea are not in it; the
globe map keeps its first coast; the clouds and the air's heights go by the sea at rest.

## Water on the wire and in the client

- **Tiles.** Water goes out in tiles of 16 x 16 columns (`TILE`), each sent whole. A tile is sent when it changed by
  more than a dead band (1/64 block), or settled, since this client last had it. Tiles go to a client within 128 m,
  nearest first, about 16 KB a tick [0020; 256 m since F9 2026-11-26_14-53-31; past it a coarse copy, 0250].
- A tile goes out as last listed: each column's water as of its last listed change (`tile_sent`), not its current
  water; otherwise a neighbour's change within the dead band leaks out and a later undo is never heard [0020].
- Settled tiles reach a client exactly; the soak compares them with every bot [0020].

### Far water: a coarse copy past the whole tiles' reach [0250, 2026-11-27]
Every 5 s (`FAR_TICKS`) a client is sent `ToClient::FarWater` for the stored tiles past `WATER_RANGE` (256 m) whose
latest copy it lacks, nearest first, at most 64 KB a round. A copy is made once a version for every client, a few
a tick (`build_far`, 2 ms a tick at most); a flowing flood's goes out a round old while the next is made. Per cell of 4 x 4 columns (`net::FAR_CELL`) of which a
quarter or more hold stored fluid over what generation shows (dry land, or a stored sea a quarter layer over its level),
the cell, the mean surface (layers) and the fluid. A stored sea at its generated level is left out: the chunks' sea
draws it. A whole tile the client holds past 1.25 ranges (`FAR_EVICT`) is taken back: its copy replaces it on the
client (the chunks' sea covers it again) and the server sends it whole again in reach, so far tiles are no longer kept
stale. The client draws each cell as one flat top of 4 x 4 columns (water quad kind 5, `vs_water`), in its fluid's look
(lava glows from orbit). The glowing fluids' lamps are looked for on every face within reach of the camera, over a
seam too. Why: a flood or an eruption out of reach was not seen at all, from a hilltop or from orbit, and a far tile
once seen stayed as it was.
Alternatives rejected: whole tiles to any range (16 KB a tick is already the near flood's); a mesh of the coarse
cells with shared corners and sides (flat tops read the same from 256 m off).
Open: a stored sea drained under its level still shows full from afar (no mark of lower water); a far copy is drawn
over the coarse terrain chunks without cutting their sea; a whole tile held 256 to 320 m off gets no news until it
is taken back (the margin against swapping).
- **Meshing** (`crates/client/src/water.rs`). The generated sea is the terrain chunks' trailing quads at the exact
  sea level (terrain LOD and streaming for free). Tiles holding stored water are left out of those quads (down to
  level 4) and drawn by the water mesh: a top per column with corners shared with wet neighbours (never below its
  floor), and sides over lower water or floors (fronts, falls). Heights move from the last state to the new one over
  one tick on the GPU [0020].
- Droplets fly off sides that drop over half a block and splash where they land [0020].
- The sea's quads are meshed at its level's cell; the shader's `vs_sea` lays each vertex at the level [0020].

### The wind sea: a coarse wave field grown by the air's wind [0255, 2026-11-27]
Waves are a field of their own over the planet's sea (`engine::waves`), not the stored liquid: `liquid.rs` with
its settling, sleep and dead band is untouched, so nothing there flattens or resets them. A cell is 64 m (`CELL`, 96 a
face edge on the 4 km planet, about 30,000 sea cells); a cell holds the waves' energy (Hs) and a direction, and is
sea where generation's sea lies, not under the bake's sea ice. Each second (`WAVE_TICKS`) the server steps it from
the 10 m wind of the air grid (lane B): growth toward the fully developed Pierson-Moskowitz limit Hs = 0.21 U^2/g by
an exponential relax (bounded at any dt), its rate calibrated to the JONSWAP fetch law; the energy carried downwind at
the group speed min(g Tp / 4 pi, sqrt(g h)) by donor cells over the faces' seams (at most 16 sub-steps); breaking to
Hs <= 0.78 h. The period follows from a fixed steepness (Hs / L = 0.0257). A new server lays the rest state for 12 h
of its wind (144 steps of 300 s) on a worker, about 2.5 s on the 4 km planet, and takes it back 100 ticks later
plus a tick a 300 cells (about four times what it takes), waiting if it is not done, so every run is the same. Every 5 s, between the far water's rounds, a client is sent
`ToClient::Waves` for the cells within 2 km whose quantised Hs (4 cm, up to 10 m), peak period (0.1 s) or direction (1/256 turn)
moved past two steps, nearest first, at most 64 KB. The client keeps them in a 6-layer texture (`Sea`, binding 22);
`vs_sea` and the stored water's tops lift by a small spectrum of 4 bands (4 to 32 m) x 6 directions round the cell's
direction and peak, deep-water dispersion, phased from the world's clock, scaled to the cell's Hs, bands finer than
the pixels faded; the bands' speeds rounded to whole turns an hour (the clock wraps hourly); a sea over the 32 m
band's steepness (about 1.6 m) drawn at that; `fs_water` tilts the normal by its slope. Why: the developer chose simulated waves over drawn ones;
a coarse field because 1 m liquid nodes awake over a 256 m sea cost about 10 times the water budget and its wire.
Alternatives rejected: waves in `liquid.rs` (its settling and dead band flatten them; cost above); a radius of
simulated sea round each player (not the same sea for every player; costs per player).
Open: the field is not saved (laid again from the wind at load); the sea caves' swell does not read it yet; each face phases its waves in its own columns, so crests step across the
cube's edges at sea; the stored water's tops and the chunks' sea fade different bands, so their edge can step, and
stored water's sides are not lifted; a direction is an angle in the face's grid, skewed near its corners, where
cells are smaller and energy runs a little fast; seas over 1.6 m are drawn at 1.6 m (no longer bands yet); the bake's sea ice does not move; the air's wind over the sea is weak (about 2 m/s, so a sea of 5 to 25 cm).

### The wind sea on every body's seas and lakes, from its air and its liquid [0258, 2026-11-27]
The wind sea (0255) is no longer the planet's: the server keeps one field a body (`Server::seas`) wherever a body
has generated seas or lakes under an air grid, and nothing in it is Terra's. Gravity is the body's; the air's density
over each cell is its gases' (`[body.gases]`, ADR 0244: p M / (R T), the pressure fallen by `phases::pressure` to the
liquid's surface, at the air grid's temperature there); the liquid's density and viscosity are its row's in
`data/fluids.toml`. The wind's input goes as the air's density over the liquid's (Miles), so the growth time is the
measured one (water under Earth's air) times that ratio over Earth's (1000 / 1.225): liquid ammonia under Titan's
thick nitrogen grows about six times faster than water under ours, toward the same developed sea (Pierson-Moskowitz in
U^2/g holds for any pair); no air, no wind sea. The liquid's viscosity takes the waves' energy at 4 nu k^2 at the peak
(Lamb); with k = 2 pi STEEP / Hs that is a fixed toll a second, folded into the exact relaxation (the sea settles at
the developed sea less the toll over the growth rate), so a step of any length gives the same sea. On water it means
a wind under about 1 m/s raises no wind sea, as observed. Lakes are in the field: a lake's cells are joined only to cells whose surface stands within 1 m of theirs, so a
lake's waves never cross into the sea or another lake (on the 4 km planet 423 of 30,439 cells are lakes, up to 205 m up).
`ToClient::Waves` carries its body; the client keeps six texture layers a body (14 MB for the 16 the GPU holds) and
draws the waves on any body's sea, lakes and stored water. Why: the developer asked that a lake of liquid ammonia
under an exoplanet's air get its wind and waves from the same physics.
Alternatives rejected: a table of wave constants per body (not physics); one field for all bodies (each has its own
gravity, air and liquid).
Open: only the planet has an air grid (`Server::air_of`, lane B's), so only its seas and lakes have waves until another
body gets one; generation fills every body's seas and lakes with water, so the field is made with water's row until a
body's row names its liquid; the onset of waves by surface tension (capillary ripples) is not modelled, only the viscosity's;
a lake smaller than a 64 m cell, or one missed by a cell's centre, gets none; the temperature is the air grid's at the
datum, not lapsed to a high lake.

## The water's look (`fs_water`, `shader_water.wgsl`, post.wgsl)

Traced and clear, still on the pixel grid [0071].

- **Ripples.** Three octaves of value noise over the face's grid coordinates (columns, which are metres), passed
  from `vs_sea` and `vs_water` (`WOut.grid`, `face`), evaluated at the middle of each 1/16 m texel. They run on the
  sky's clock (`Globals.water.x`, world time mod 3600 s, so a `run=view` shot is the same every time); a river's run
  along its flow (`WOut.gflow`, columns a second, from the reach's fall). The clock steps 4 times a second
  (`WATER_STEPS`). Ripples calm where a pixel covers more than 4 cm of water and are gone at 40 cm: far water is
  flat, from orbit one blue with no seam between levels [0071].
- **Clear.** A ray down the view (up to 16 m; nothing met counts as its reach) gives the way through the water; it
  takes `exp(-k len)` of the light, k = (0.45, 0.12, 0.075) a metre (red goes first). Blended over the bed already
  drawn: alpha is what of the bed does not show; the colour is the water's own light (`WATER_FOG` lit by sun and
  ambient) plus the reflection [0071].
- **Reflection.** Fresnel with water's 2 % head-on. Within 250 m, and only where the Fresnel term is over 8 %, the
  terrain is traced up to 150 m and lit without shadow rays (`seen_lit`), fading into the sky over the last 50 m and
  between 8 and 16 %; past it the sky alone (`sky_colour`, with the sun's disc). Luna is added where the reflected
  ray meets its sphere, lit by its phase. The Reflections setting off leaves the sky only [0071].
- **Glint.** The sun's specular: exponent 900 on near ripples, 60 where they have calmed [0071].
- **Foam.** A broken line where the depth at the view ray's hit (way through times the cosine) matches a level that
  laps in and out between 0.05 and 0.35 m, near water only; on every front and fall (`side` quads) in streaks
  running down; on rapids by speed. (The first try, four short rays across the surface to the nearest bank, failed
  on stepped beaches.) [0071]
- **The sea behind the horizon** is not drawn when the camera is out of the water (water writes no depth). A fall seen
  from behind is drawn as its face; the discard comes before any ray [0071].
- **From under the surface:** the sky through a window overhead (Snell's), the deep around it, fogged [0071].
- **Under water** (post.wgsl composite): with the eye in water (`World::water_surface`) everything dims to
  (0.55, 0.8, 0.9) and fades into `WATER_FOG` times the day's light at 0.09 a metre (most of it by 12 m). The old
  flat blue veil (play.rs) is gone [0071, replacing 0020's veil].
- **Setting.** Graphics, Water: off (the old sheet, `water_old`), simple (ripples, Fresnel, the sky in it, a guessed
  3 m depth; no rays of its own), traced (the default); `g.opt.x` bits 4-5 [0071].
- Shortcuts: ripples and foam use per-face grid coordinates, so a cube face's edge has a pattern mismatch (calm there
  at any distance); the ripple clock is world time mod 3600 s, so the pattern jumps once every two game days; far
  water is not hazed into the air as far ground is [0071].
- Known limits of the mechanics: falls inside a column land at once; waves in deep water run at most at the speed of
  8 m deep water; a cube edge has a seam in the water mesh; one thread for the simulation; the dead band means a
  client's moving water can be up to 1/64 block off until it settles [0020].

## Beds under water (`Body::bed`, engine `world.rs`)

Chosen where the ground is chosen (`Body::ground_biome_at`, the one place the mesher, `generated_under`, physics and
the water read a column's blocks from); nothing is baked, no map version changed [0086].

A column is under water when the water's level (`water_at`) stands over its ground. The bed then depends on:
- **Slope** of the map's cell (`Map::slope`, four-neighbour rise over run) over `BED_STEEP` = 0.7 (about 35 degrees):
  bare rock, the province's (`ROCKS.at`), under any water; a lake in the alpine biome is rock too [0086].
- **Rivers**, by the reach's fall (m a metre) and flow: falling 1 % or more, gravel; under 0.2 % or 2 m deep or more,
  clay; a small stream (under 0.05 m2/s a metre of width), under 0.5 m deep, over land whose band is dirt, dirt;
  else sand [0086].
- **Lakes:** under 0.5 m over land whose band is dirt, dirt; to 1.5 m sand; deeper clay [0086].
- **The sea:** to 8 m sand; deeper mud on a band of clay; a warm reef keeps its row (sand and coral) [0086].
- Grass, snow and ice never: no rule returns them. The band under a bed is the bed's block (clay under mud), the rock
  below as before. Banks above the waterline keep the biome's ground [0086]. (Polar ice caps lay their sheet over
  open water by their own rule, ADR 0107, owned elsewhere.)
- Blocks used: `sand`, `clay`, `mud`, `gravel`, `dirt`, the provinces' rocks. Kept bakes stay valid; existing saves
  keep their edits and every unedited bed generates by this rule on the next load. Test:
  `world::baked_tests::the_beds_under_water_are_sand_clay_gravel_stone_or_dirt` (1536 planet, every second column)
  [0086].
- The bed is chosen per column; a stream narrower than the map's cell takes the cell's slope. `Map::roughs` takes
  its slope from the same `cell_slope`, bit-identical to before [0086].
- Sand and gravel fall (ADR 0079), so a bed of them over a cave falls when an edit wakes it [0086].

## Seasonal looks

- **Data.** A row of `data/blocks.toml` may name `[block.spring]`, `[block.autumn]`, `[block.winter]`, each with
  `colour`, `colour2`, `colour3`, `amount`, `contrast` and nothing else; the row's own look is summer's and a season
  it leaves out is that too. A season's colour brings its own darker and lighter parts unless named. `stagger` is 0
  to 10 days, refused on a row without seasons (`Registry::parse`). `blocks::Def::tone(season)` gives a season's
  look [0061].
- **First rows with seasons:** grass, the tundra, cold, meadow, scrub and marsh grasses, broadleaf leaves, shrub,
  reed. Spruce, jungle and acacia leaves, the savanna and jungle grasses and the cactus have none [0061].
- **Look table.** Four rows a block in the one look table (`looks[season * 256 + block]`, 64 bytes a row, 64 KB); no
  second table [0061].
- **The season at a place** is `sky::season_at(up, t)`: the year's phase in quarter turns (the south half a year
  on) and a strength, a smooth step on the latitude's sine from 10 to 35 degrees. The shader's `season` is its
  port [0061].
- **In the shader.** Each body carries its year's phase in the free float of `Body` (negative: no seasons; only the
  planet has them). `look_in` returns a block's row untouched when the block has no seasons (bit 8 of the row's
  `size`) or the place has none; else the two nearest seasons' rows mixed by the phase, mixed with the row's own by
  the strength. Terrain fragments, effects' pieces of blocks and a ray's seen colour all take it [0061].
- **Stagger.** A column's phase shifts by up to the row's `stagger`, two thirds by its patch of 4 x 4 columns and a
  third by the column, hashed on level-0 columns. A ray's seen colour takes no stagger [0061].
- **Painted seasons.** `data/textures/<block>[_top|_side|_bottom]@spring|@autumn|@winter.png` beside the base files
  (ADR 0045's rule each); the file without one is summer's. A face a season does not paint is the base's; a summer
  or unknown season is refused by name (`textures::Set::seasons`). Each season's paint goes in its look row's `tex`,
  `tex2` and `mean`; a season's paint alone gives a block seasons (bit 8 of `size`); bit 9 says a season paints its
  own. The shader mixes in the two nearest seasons' rows that paint this face only under bit 9; the seen colour
  mixes the rows' means. `blocks::SEASONS` and `blocks::ROW` name the seasons for files and tabs [0061].
- **Hotbar, "looking at" cube and block in hand** show the season where the player stands (`gpu::season_here`:
  `sky::season_at`, none off the planet), mixed as `look_in` mixes (no stagger); painted blocks by their rows'
  means. The cubes show summer's paint only (ADR 0098 on the cubes) [0061].
- **The Studio** (also studio-and-art): the Textures page has four season tabs (summer is the base files; Add season
  copies the base's files unsaved and writes a `[block.<season>]` with the base colour, Remove deletes both), a Year
  slider (day 0 to 53, each tab sets the day nearest its start) and North, Equator, South chips. The game view takes
  `season north|equator|south`: the seasons whole everywhere, as at that latitude (`Body.year` 8 and on is the phase
  at full strength), or none. `check=1` takes the season files, `shot=` takes `season=`. `data/palette.toml` has the
  ramps `autumn` and `dry grass` [0061].
- Check tool: `python -I tools/year_sheet.py out/x.png <run=stand's arguments>` makes the 12 frames of a year
  (`textures=dir` for scratch paint) [0061].
- **Cost:** about 0.03 ms (2 %) of GPU on `stand` and `orbit`; 48 KB more in the look table; nothing on the frame
  thread or workers [0061].
- Ground snow and bare trees were left outside 0061; lying snow is the weather's (below) [0061, 0076].

## Weather on the wire and in the world

- **Wire** (`engine::weather`): `Cell = [u8; 6]` per column: cover, the root of rain over 40 mm/h, wind east and
  north in quarter m/s, lying snow over 10 mm of water, temperature + 128. `ToClient::Sky { t, all, changed }`: 13,824
  columns on Terra whole on join (83 kB), then on each 10 s landing only those that moved more than a byte's step.
  The lying snow comes from the grid's `Air::snow` at each landing, not from the saved `View` (saves keep their
  layout) [0076]. The client never runs its own air grid [0076].
- **`/weather clear|cloudy|rain|storm|snow|auto`** (and `weather=` on any run, which also takes a number as a forced
  cover) forces one weather over the planet in what is sent only: the grid, the rivers' runoff, the ledgers and the
  soak's hash are untouched. The fixed views run under `weather=clear` (ADR 0073) [0076, 0108].
- **Cover.** The grid's `View::cover` takes `Air::cloud_share` (the cloud over what its layers hold at `cloud_max`)
  through a smooth step from 0.2 to 1.2 (it was `per_m2 / (per_m2 + cover_half)`, at most 0.01 on Terra). F3's
  cloud reads the same. The sun pass's own shade still uses `cover_half`, so clouds barely shade the bake's or the
  live grid's ground; changing it changes every bake [0076].
- **Rain is not water in the world;** that stays the grid's runoff to the rivers (ADR 0059) [0076].
- **Lying snow.** The terrain shader whitens faces that look up by the column's snow (bilinear over the columns),
  the face's pattern showing through where thin; fully white from 10 mm of water. Nothing in the world changes
  [0076].
- **Wind.** The effects pool's drag pulls a planet particle toward the wind where the camera is (leaves, smoke,
  snow); rain starts with the wind's velocity; the wind's sound rises with its speed. Fluffy crowns and plants of
  planes sway from the same wind at the camera (ADRs 0090, 0091; in a shot `g.water.w` is 0) [0076].
- **Settings:** Graphics "Clouds" (off, low, high; low by default) and "Rain and snow" (off, light, full) [0076].

## Clouds (`clouds.wgsl`, post.wgsl)

The clouds' shape, decks, movement and light are in rendering-and-lighting.md, "Clouds of lit cubes in three decks"
(2026-12-07). What holds here:
- **Heights.** The low deck is 250 to 640 m over the sea (`CL_BASE` 250, `CL_THICK` 390; also in `weather.rs`, a test
  holds the two to each other); two thin decks lie over it. The highest summits (350 m) stand in the low deck.
- **Cover mapping.** `cl_cover` maps the air grid's share c to the cover the cells fill to, `c - 1.4 max(c - 0.3, 0)
  (1 - c)` (0.3 gives 0.3, 0.6 gives 0.43, 0.95 gives 0.90), in the clouds, their shadow field and the sky's grey
  (`weather::cl_cover`, a test holds it to the shader's line) [0108].
- **The map.** The client blends the last two landings over the 10 s step so cover moves instead of jumping. A step
  landing mid-blend goes on from what showed. A joining client sees the current step at once [0076].
- **March.** After the water (premultiplied), ends at the sea's sphere (no cloud under the sea level, none through the
  planet) [0076, 0098].
- **Half resolution.** See "Clouds at half resolution" below: the march runs once for each 2 x 2 pixels unless
  `clouds_res=full` [0206].
- **Shadow.** Read where the sun ray crosses the clouds, in `light()` (so ground, bounce hits and particles get it;
  `cl_shadow`), smooth where the clouds are cubes. Clouds shadow only the sun's light, not the moon's; they are not in
  the traced scene, so only the water's own march mirrors them [0076].
- Shortcut: the cells' pattern and the cover step at the cube's twelve edges (each face's texture is sampled alone)
  [0076].
- **Cost accepted:** GPU median frame +0.8 ms with clouds low, +1.5 ms high (about 0.35 of it the shadow in
  `light()`); the frame thread gains a 166 kB texture blend at about 6 Hz and the drops' spawning [0076].

### Clouds at half resolution [0206, 2026-11-25]
The clouds' march runs once for each 2 x 2 pixels, in a pass of its own before the screen's (`fs_clouds_half`,
post.wgsl; `Gi::clouds_half`), because at 2560 x 1440 the march per pixel was 1.4 ms of a 6.7 ms GPU frame.
- **Targets.** Two at half the window's size, rebuilt with `Gi` on a resize (22 MB at 2560 x 1440): an
  `Rgba16Float` with the premultiplied colour and alpha, and an `Rgba32Float` with the nearest and the farthest of
  the four pixels' G-buffer distances (1e30 stands for the sky) and what the clouds hide up to each. 32-bit
  floats because Terra's clouds are marched from any distance, Luna's 235 km too; a 16-bit float ends at 65 km.
- **March.** The ray through the middle of the four pixels, to the farthest of their distances (the sky if any is
  sky), so no cloud is cut short behind a silhouette; on the way it notes what is hidden when it passes the
  nearest. The jitter is the same interleaved gradient noise by the half-resolution pixel; the upsample's blend
  of four smooths it.
- **Upsample** (`fs_clouds_up`, in the screen pass where `fs_clouds` ran): the four nearest half-resolution rays,
  bilinear. A ray counts only if it reached the pixel's own distance (2 % slack; the pixel's own 2 x 2 always
  did); the pixel takes the ray's far result or its near one, whichever distance is its own in proportion
  (`d / near >= far / d`: the far one), the near one as the ray's colour times `a_near / a_far`. So a ridge in
  front of a bank takes only the wisps in front of the ridge, and ridges against clouds stay as sharp as the
  G-buffer. Where all four count with their far result (most of the sky) the clouds' sampler blends them in one
  read; where none hides anything nothing is read but the four distances.
- **Not run** where `clouds` draws nothing at all: no cloud map yet, or the camera under the sea level
  (`clouds_seen`, frame.rs); then neither pass of the half path is recorded.
- **Measured** (play build, `run=stand quick=1`, full against half, two of each interleaved): at 2560 x 1440 the
  screen stage 3.76 / 3.73 -> 3.04 / 3.05 ms, GPU p50 7.08 / 7.09 -> 6.42 / 6.47, frame p50 7.71 / 7.76 ->
  6.89 / 6.95 (clouds off in the same weather: screen 2.52, so the clouds' share went 1.22 -> 0.52 ms); at
  1920 x 1080 2.34 / 2.35 -> 1.95 / 1.95, GPU p50 4.43 / 4.41 -> 4.01 / 4.02. The weather follows the wall
  clock, so only a pair compares; the first version (one distance a ray, 16-bit) measured 3.24 / 3.27 ->
  2.59 / 2.60 against 2.07 with clouds off: the same share.
- **Look** (shots of seven views, full against half; a shot is the window's picture at a third of its size, so
  these are 1920 x 1080 frames seen small): the same shapes (0.02 to 7 % of pixels differ by more than 4 of 255,
  under 1 % by more than 16); overcast and `weather=clear` are the same to the pixel; from 80 km and 300 km up
  the cloud deck is there as at full. Pixel for pixel at 2560 x 1440 (a filmstrip frame at `capture_w=2560`):
  the cells' edges are softer by about a pixel and the march's dither, a one-pixel hatch at full, is a fainter
  two-pixel mottle; no banding.
- **The aurora** stays at full resolution, in the same fragment as the upsample.
- **`clouds_res=full`** (a run argument) keeps the march per pixel: the reference for shots and speed.
- **Stage.** The half-resolution pass is timed in `screen`, where the full march was, so `GPU_STAGES` and the
  baseline's keys are unchanged.
Alternatives rejected: a checkerboard or temporal reuse (nothing accumulates the clouds over frames, a history would
shimmer or lag behind the wind); a stage of its own (the baseline's keys would move for no gain).
Open: the developer's look at it in play; from orbit at small windows the cells' edges are softer than at full.

## Rain, snow, storms and sound

- **Rain and snow** (`client::weather::Fall`): drops of the effects pool started over the camera, upwind by their
  fall, landing on the floor of the column they are over (re-done as they cross columns), so a roof or a cave's
  ceiling stops them; a small splash where they land, a ripple on water. Snow below 0 C at the camera: slow flakes
  with drag toward the wind. Spawning stops at two thirds of the pool's cap [0076]. Rain density 350 / 1,100 drops a
  second at 4 mm/h for light and full [0076].
- **Only under the clouds.** `weather::from_cloud(height over the sea)` is 1 under the slab's base falling to 0 at its
  top; a drop's spawn point draws against it (no draw under the base) and the rain's sound at the head is scaled by
  it (weighed where drops start, `RAIN_UP` + 2.5 m) [0108].
- **The sky** greys with cover and darkens with rain [0076].
- **Sound:** `rain` through the open sky, `rain.in` (low-passed) for the share of nearby drops that land above the
  head (a roof) [0076].
- **Storms:** rain over 8 mm/h. Each stormy column within 6 of the camera's strikes in a seeded share of 2 s slots
  (`strikes`: seed, column, slot), so every client sees the same strikes from the bytes alone; under a storm over all
  13 x 13 columns a strike comes every 40 s, every 20 s in rain twice as heavy [0076]. A strike within 2.5 km flashes
  (two flickers and a fade that lights every lit pixel by its albedo, weaker far off); its `thunder` plays from the
  strike, late by distance at 343 m/s, in the head (no position; gain by distance, the sound rows' reach caps at
  200 m). A later strike's flash keeps the latest; thunder's queue clears on a clock jump. The lightning's height is
  the slab's base (`CL_BASE`) [0076, 0105].

### Morning fog, rainbows, hail, whirlwinds, comets and shooting stars (ADR 0633, 2026-12-23)
Six things to see, asked for by the developer (the list; the numbers are defaults they have not judged). Each comes from the
live air or a real orbit, none hurts, breaks or moves anything, and none is saved.
- **Fog** (`engine::mist`): thick where the air is damp, the night cooled the ground under a clear sky and the wind is still; it
  grows from sunset, is thickest at sunrise and is burnt off by the time the sun stands 26 degrees up (where the winter
  noon sun stays under that, it thins over the afternoon). On the 6144 planet some
  11 % of mornings in a forest, 7 % on grass, 23 to 30 % at a coast, half in the highlands, 1 % in a desert. The server works it
  out for each player's place (`weather::Here::fog`); the client lays it on the country's mean height (whole up to 12 m over
  it, thinner by e every 16 m), so it fills valleys and hills stand out of it. Drawn in closed form in a full-screen pass (`post.wgsl
  fs_veil`) that runs only in fog or under a rainbow; with volumetric fog on, 0.6 of it goes into that march for the shafts.
- **Rainbow**: 42 degrees round the point across from the sun (the second at 52, turned about), when the sun shines where you stand and
  rain falls on the far side, so only while the sun is under 42 degrees.
- **Hail**: bursts inside a strong warm downpour (`weather::hail`); it bounces and rattles, and does no harm.
- **Whirlwinds** (`engine::whirl`): thin dust columns on hot dry still ground, on Terra and Mars, each from the seed and the clock,
  so all players see the same one. A sight only.
- **Comets** (`data/comets.toml`, `engine::comets`): five, by Kepler's laws on long ellipses on the sky's clock; blue gas tail
  straight from the sun, yellow dust tail lagging. No bodies to land on. On a new world (a year of 472 days) the first
  stands in the sky from the second week, the great one from day 128, then one every few months, each for some weeks.
- **Shooting stars**: one now and then on any night, many on two nights of every forty (a dozen showers a year), the same for all players.
`/weather fog`, `hail` and `rainbow` force the first three; F10 goes to the next bright comet and the next night of shooting stars.
Pictures: `fog=0..1`, `bow=0..1`, `whirls=1`, `comet=0`, `look=sun|bow|comet|streak`.

## Light snapped to texels [0108]

- **Where.** `terrain_lit` (every block face, cutout blocks and the crowns' fluff cards) takes its direct light at
  `lit_at`, the middle of its painting's texel (16 a cell edge; a coarse LOD level's as large as it draws them).
  Fine 32 px paintings (ADR 0090) are lit 2 x 2 painting texels a light texel. The functions sit between
  `// ---- the light's texels` markers in shader.wgsl (`tx_grid_of`, `tx_point`, `tx_snap`, `tx_seed`, `tx_k`).
- **On the cube-sphere grid itself:** a body-frame point to (face, column i, column j, layer), the two in-face
  coordinates to their texel's middle, back to the body frame, the face's own axis untouched. The fragment uses
  `local` (the painting's own point, so a swaying crown's light rides with its texels); `gi_trace` uses the
  G-buffer's point and normal.
- **Past a texel a pixel.** `tx_k`: where one pixel spans more than a texel (about 54 m at 1440p, 40 m at 1080p
  facing a face), the light's texels double until one spans a pixel again, on the same grid of whole texels. The step
  stops at a block (or a coarse level's painted texel); past that it returns 0, the pixel's own point.
- **Sun and lamps without random numbers.** `sun_seen` and `lamp_seen`: 2 rays, 4 in a penumbra (a penumbra is flat
  steps of a quarter); the sharp-shadow setting keeps one ray to the sun's middle; the moon is one ray to its
  middle. The sun's pairs lie on the disc's diagonals in a frame from the local up. A repeated lamp end takes the
  earlier ray's answer; the glass tint is the mean of the rays that got out. Up to 2 to 4 rays a lamp for the three
  strongest. At a bounce's hit (`seen`): one ray to the sun and one a lamp (`one_ray`).
- **Bounce.** `gi_trace` leaves from the texel's middle; it snaps only where the normal is within about 8 degrees of
  a grid axis (no slope, plant, model or effect snaps), else keeps the pixel's point. Its direction is from the
  pixel's own seed and the frame (2026-11-25, bug 2026-11-25_19-49-02: from the texel's seed every pixel of a texel
  shared one sample a frame, an error the smoothing could not average out, and faces lit mostly by the bounce showed
  blurred dark texel blotches).
- **No texel grid** (plants' stills, models, particles, water, glass panes' own pixels): their own pixel's point, but
  the same noiseless `sun_seen` / `lamp_seen`. Sloped tops keep the pixel's point. `fs_still` passes a footprint of
  -1 to `terrain_lit` ("light where you are"); a test holds it.
- **`direct_smooth`** (post.wgsl, ADR 0098's 3 x 3 smoothing of the direct light, albedo put back) is kept; it now only
  softens a texel step's edge by a pixel.
- **Cost accepted** (not optimised, ADR 0096): about +0.5 ms GPU at 1080p, +0.7 to +0.9 ms at 1440p, mostly
  `gbuffer` near the ground. Ideas: trace the second sun ray only where neighbouring texels disagree; skip penumbra
  rays past `tx_k`'s first doubling; cap the cloud march at a lower transmittance where the slab is thin.
- Known: a face seen exactly edge-on may pick the wrong axis for the bounce (smoothed anyway); `seen()` still takes a
  `px` it no longer uses past the bounce direction.

## The globe map (`crates/client/src/globe.rs`) [0077]

- **Opening.** M (rebindable, "Globe map", Keys page) opens `Menu::Globe`: an orthographic globe, north up; a drag
  turns it, the wheel zooms 1 to 64 times (and out past 1 to the system, ADR 0201 below). Two quick clicks make a
  waypoint on the ground there, a click on one offers Edit and Delete (ADR 0476). Buttons: every body, then Back,
  Mark my position and Waypoints (the list, ADR 0533). Latitude and longitude under the pointer use
  `nav::geo_text`. Holding M does not flicker it (key repeat does not reach the menu's close).
- **Picture.** The bake's map at mip 0, resampled once on a worker into latitude-longitude RGBA8 (Terra 1024 x 512,
  Luna 512 x 256): biome colours, sea by depth, lakes, every river cell, hillshade from the NW (ice cells in the ice
  colour over land, lake and sea alike, ADR 0107). About 82 to 109 ms, off the frame thread.
- **GPU.** One storage buffer (binding 20, 2.70 MB VRAM) holds a 128-byte view, both pictures and both seen-masks. The
  UI shader draws the globe in one rectangle (glyph 200): 3 x 3 pixel blocks, night side where Sol really is, the
  unseen bare, a line every 30 degrees. CPU per open frame: the view write; masks only when they change.
- **Seen-mask.** A bit per texel, marked out to the horizon from the eye's height over the ground (row spans by the
  law of cosines; twice a second at most, after a move), kept as `<save>.seen` (80 KB), written to `.tmp` and renamed
  every 60 s and on exit. Creative shows everything; survival shows what was seen. It is client-side beside the
  save, like waypoints; a client joined with `connect=` has no save, so it lasts a session there (shortcut until
  per-server files). Luna is told by its map's version (Luna's count from 101, `bake::luna`).
- **Waypoints in survival** are on the globe, the compass strip and in the world, in both modes; where
  you are in numbers stays creative's (the compass strip names only the body, the chat's line for a new waypoint has
  no latitude and longitude, the globe shows none under the pointer); survival can drop a waypoint only on land it
  has charted. Defaults, open to change.
- **Markers** are ordinary UI rectangles: you (ring and facing tail, filtered by id, not position), other players
  (white, named, shown everywhere), waypoints (icon, colour).
- **Server.** The player list goes out once a second as well as on joins and leaves, so positions are current (about
  150 KB/s at 50 bots; kept) (also multiplayer-saves-and-data).
- Edits show from the zoom where a block is a UI pixel (ADR 0201 below); the picture itself stays the bake's.

### The map zooms out to the system; building and digging show on it [0201, 2026-11-24]
The developer's calls (2026-11-24): "make the map a world and universe thing, almost like KSP: see all the planets
and moons, zoom in for more detail, add our new bodies"; "keep the buttons to quickly go to a planet"; "the map
didn't update when you build or mine", "add it so the server holds them".
- **One zoom.** The wheel runs on past the whole globe (zoom 1) down to the least zoom, where everything is within 45 %
  of the screen's height of the focused body (`globe::least`). Under 1 the map is the system, looked down on from
  the ecliptic's north, the focused body in the middle at the same pixels a metre as its globe, so nothing jumps.
  M opens it as before: on the player's body, at zoom 1.
- **The system.** Every body of the world's rows and the sun where `World::pose` (the sky's own) has them now, every
  frame the map is open; each a ball in its row's `colour` (glyph 201), at least 4 px across (`MIN_PX`). Each orbit
  is 257 points of the same poses over one period, relative to its parent, made every frame the system shows with
  the body's phase now in the middle and the phase stepped by the cube of an even step (so the points crowd round
  the body: the line runs through it and follows its path within a pixel over a screen round it at any zoom its
  disc shows at, where 256 even points left the chord 1.8 Terra radii off the path), drawn round the parent where
  it is now, each segment clipped to the screen (one crossing it with both ends off it shows), as 2 px dots a dot
  apart, 12000 at most; a moon's under 8 px is left out. Every name shows; a name whose box would lie on an earlier
  one joins its label ("Terra, Luna"). A click on a body focuses it at the same pixels a metre; on the focused
  body's disc once its marks show (40 px in radius) it is a click on its globe (ADR 0476), and focusing the
  focused body never turns it back; the player is a ring, others white dots, at their inertial places.
- **Any body's globe.** Every row with a bake has a picture and a seen-mask (a planet's 1024 x 512, a smaller
  body's 512 x 256; Mars and Callisto too), made on a worker of its own once its body's map is in (a body loaded on
  approach when it is, or, focused before that, from its bake of the world's hash alone on the worker, with
  "drawing the map..." meanwhile); the head names the focused one's place, so the shader reads any. A body with no
  picture (a gas body) is a plain ball in its colour. The buffer is 5.4 MB (was 2.7). `<save>.seen`
  holds the masks one after another in row order, so a file from before reads as it did.
- **Buttons.** One per body, a moon indented under its planet (`globe::order`), now rows of the map's list (player-and-feel.md, One map); each goes to its
  body's globe at zoom 1 from any zoom. `acts=`: `globe:zoomto:<z>` (0 the whole system), `globe:focus:<body>`.
- **Edits.** The server already holds every edit (its save) and sends all of them to every client on join and as
  they happen, so the client has the world's edits wherever they are; the map takes them from there and needs no
  message of its own. Each edited column is worked out again on the frame thread, 64 a frame at most (its top
  block from the touched layer down, how far over or under the generated ground; over the ground only an edited
  cell counts, so a trunk left of a felled tree is no build): its block's colour,
  brighter the higher built (to 1.6), darker the deeper dug (to 0.3), mixed into the picture's own texels (Edits are
  part of the map's picture, below).
  An edit on a body not loaded on the client waits and is worked out when the body loads.
- **Players** (the developer, 2026-11-24: "also add player(s) locations"). `ToClient::Players` already lists every
  player with where they are, once a second and on each join and leave, so no message was added. On a globe each
  player on it is a white named mark (you the ring with its tail); in the system each body with players has a mark
  under its ball naming them (more than three: "N players"), one out in space a dot; a button shows its body's count
  ("Terra (2)"). One who left is gone with the next list.
- **Relief** (the developer, 2026-11-24: "make the globes have depth, a small version of the real planet"). The
  picture's top byte is the ground's height (1 the body's lowest, 255 its highest; the sea a level surface), made by
  the same worker; the globe's ground stands out by the body's heights over its radius (`RELIEF` 1.0), at most a
  share of the radius by body (`relief_max`, the taste knob: Terra 6 % and Luna 5 % (2.5 % read as a painted ball), Mars and the rest 2.5 %; 8 % read as a potato on Mars's
  dichotomy). The shader follows each pixel block's ray into that ground (two steps a texel of the chord, 8 to 192,
  so a one-texel ridge at the limb is never stepped over; then 6 halvings), so a range shows at the limb; lit by the sun where it
  really is on that body (a soft terminator, the slopes steepened three times for the light, over the picture's own
  shade from the north-west), the night a dim blue floor, a rim of sky on a body with air. Marks sit on that ground
  (`State::lift`), and a click is found on it by the same march (`State::pick`), so a mark drawn near the limb is
  hit where it is drawn and the charted check reads the texel under the pointer. No mesh: the ray march needs none and keeps the globe one UI rectangle as before.
Alternatives rejected: a summary of edited cells kept and sent by the server (asked for, then not built: it would
repeat what `Edits` already sends every client); a 3D tilted camera (the top-down view reads at once); a displaced
sphere mesh in a pass of its own (a new pipeline for what one rectangle's ray march does).
Open: Jupiter's bands on its ball; a lazy body whose bake of the world's hash cannot be made keeps "drawing the
map..." on its globe.

### Edits are part of the map's picture (ADR 0597, 2026-12-23)
The developer: "The way the map shows edited blocks is very ugly". Each edited column was a flat square of its
block's colour laid over the globe from 1 px a metre: ragged brown specks a metre wide on ground drawn in 12 m texels,
without the globe's light. Now the edits are mixed into the terrain picture itself (`State::stain`): a texel takes the mean
colour of its edited columns by the share of it they fill, none under 6 % (a felled tree, a few holes), all of it from
40 %. So they lie in the ground's own grid, light and relief, show at every zoom, and are hidden on uncharted land by the
same test as the rest. Only the texels of the columns worked out this frame are written again (64 at most).
Single blocks and a building's outline are the next entry's.

### Zoomed in, the map is blocks one to one (ADR 0609, 2026-12-23)
The developer: "Have the map be 1 to 1 when fully zoomed in". Every block column is a square of its own in its highest
block's colour in the season there, a tree's crown, a torch and what was built or dug included, water over the bottom by its
depth, a step up lighter and a step down darker. The coarse picture fades into the blocks between 1.5 and 3 UI pixels a
metre; the wheel now goes on to 16 a metre (`globe::most`; it ended at 64 times the whole globe, some 2 on Terra, and still
does on bodies so small that this is closer).
As the blocks come in the relief is laid flat (or the squares would tear where one 12 m texel stands higher than the next) and the
night's dark goes, so a base is read at any hour. Uncharted land stays bare.
- The blocks come from the generated body itself (`Body::roofs`, 32 x 32 columns at a time, on a worker), not from loaded
  chunks: charted land shows them wherever it is, and nothing seen has to be kept. What was edited is laid over them from
  the edits the client has anyway (`State::cuts`).
- The GPU keeps 1024 such chunks (4 MB, a word a column) and a directory a face to find them; a chunk not in yet shows the
  coarse picture. At most 16 chunks go up a frame.
- The minimap shows the same blocks at one pixel a metre.
Not shown: water in ponds players made, seas of open lava after a planet is melted (their floor shows), lying snow, plants smaller than a block, and what a machine looks like (a square of its colour).
Views that colour the ground by something else (heights, heat, ores) stay coarse.
Alternatives rejected: a finer picture of the whole planet (12 m texels to 1 m is 144 times Terra's 32 MB); the loaded
chunks' own blocks (a hole wherever the player is not).

### The minimap (ADR 0598, 2026-12-23)
The developer: "Add a minimap". In play a 176 px square at the screen's top left shows the ground within some 90 m, north
up, the player in the middle with a tail the way they look, waypoints and other players on it; uncharted land is as bare on it as on
the map. The setting `Minimap` (on) turns it off. It is a window on the globe map itself, its blocks one to one (the entry above): one
rectangle of the same shader, seen from straight above (`globe::FLAT`: no march into the relief), lit from above so it
reads at night. It hides behind any page, an open chat and F3, in space, at a ship's helm, with a telescope or drone or through
another's eyes, and on a screen too small to leave the compass and the gas legend clear. A map left in another mode has its terrain
made again on the worker when it closes, and so has ground with new scars, every 10 s at most; any new
picture in play goes to the GPU 4 MB a frame (`TEXELS_A_FRAME`), not a planet's 32 MB at once.
Alternatives rejected: a picture of its own from the loaded blocks (sharper, but a second map to keep and pay for); one
that turns with the player (the map and the compass's words are north up).

### The map's view modes [0241, 2026-11-26]
The developer: "add more view modes to the map, like heat, wind, height etc." The globe shows one of six modes
(`globe::Mode`), switched by the keys under the view they belong to (player-and-feel.md, One map; Tab goes to the next view) or `acts=`
`globe:mode:<name>`; each but Terrain has a legend with its units in the page's lower right.
- **Terrain**: the picture of 0077 and 0201, unchanged. **Height**: the ground over the sea level, the sea pale to
  dark by its depth to the body's deepest, the land green to tan to brown to white at its highest (`height_stops`,
  scaled to the body's own range, which the worker returns beside the picture; an airless crust all land, lowest to
  highest). **Heat**: the air at the ground, C (the server's sea-level temperature less `air::Params::cool` by the
  height). **Wind**: the surface wind's speed, 0 to 15 m/s, with white streaks along it every 34 px of the screen (10 to 30 px long),
  as long as it is strong. **Rain**: rain and snow, mm/h, from 0.05 up; under it the cloud cover over a dry tan.
  **Rock**: the provinces (`bake::rock::NAMES`), a colour each, Terra's six or Luna's three in the legend.
- **No new data on the wire.** Heat, wind and rain are live from the columns `ToClient::Sky` already sends every
  client (ADR 0076: `weather::Cell`, temperature, rain, cover and wind a byte each), smoothed over the columns as the bake
  smooths its climate (`land::upsample_at`); height and rock come from the map the client already holds. Without the
  sky (another body, before the first columns) heat and rain fall back to the map's year of climate (`Climate`'s
  means), wind to "no air on <body>"; a body with neither shows a flat grey.
- **Same pipeline.** Each mode is a picture of the same layout made on the same worker (`globe::picture`): the same
  heights in the top byte, so the relief, the marks and the picking are unchanged, its colour the field's; the
  shader is untouched. A data mode is lit from the viewer (the head's sun set to the view's axis), so it reads on the
  night side; the shader's slopes still shade it. The focused body's picture is made again when the mode changes or,
  in a live mode, when new columns land (`weather::Sky::stamp`, every 10 s), one on a worker at a time: some tens of
  ms of a worker's time, nothing on the frame thread but the copy into the buffer. Edited columns are drawn in Terrain
  only.
Alternatives rejected: colouring in the shader (a shader change in an area another session writes, and the picture
already has a worker); a field sent by the server (the sky's columns already hold every live field the map needs).
Open: a lazy body not yet loaded keeps its Terrain picture in every mode; a season slider for the year's means.

### The server keeps each player's charts [0314, 2026-11-30]
What a player has charted (every body's seen mask, `globe::State::bytes`, about 150 KB) goes to the server as
`ToServer::Charts` with each 60 s map save and on exit, kept by player name in `Server::charts` and beside the save as
`<save>.charts` (postcard of name -> bytes, written with `<save>.herds`), and comes back as `ToClient::Charts` on join,
OR'd into the client's masks (bugs/2026-11-30_20-01-19: a remote server's survival player lost its map on a rejoin).
The client's own `<save>.seen` stays for a local world. At most 1 MiB a message is kept.
Replaces: 0077's "a client joined with `connect=` ... lasts a session there".

### The map tells another planet's air (ADR 0619, 2026-12-23)
The Wind, Rain and Heat pictures show the live air of the planet looked at, not Terra's alone (the developer, 2026-12-23: Venus read
"no air"). The client asks (`ToServer::FarSky`) and is sent every column at each step of the grid (`ToClient::FarSky`: wind in mm/s,
heat in tenths of a degree, as a `Cell`'s bytes hold neither Venus's 0.1 m/s nor her 460 C). It is the air a player there stands
in, or, with nobody there, one the server works out for the map from the planet's map alone, its ground not loaded, and drops when nobody
looks (`skies::Shown`). The ramps stretch over what that air spans. "No air" is said only of a body without `[body.gases]`.
Mars has such an air now (`Params::thin`, about 3 m/s in the mean), for the map alone: nothing on her ground feels it, her map is unchanged.
Open: her dust storms do not strengthen it.

### The map's picture four times finer [0315, 2026-11-30]
Each body's picture is `globe::DETAIL` = 4 times finer each way than its seen mask (Terra 4096 x 2048, about 12 m a
texel on the 8 km Terra, near the bake's cells; Luna 2048 x 1024), made on every core (rayon) on the picture's
worker; the masks keep their grid (word 28 of the head is the mask's width), so `.seen` files and the server's
charts read as before. The march takes up to 768 steps (was 192: two a texel, the long chords only the limb's).
bugs/2026-11-30_20-21-00 ("make the map more detailed"). The globe buffer grows to about 80 MB of VRAM.
Replaces: 0077's picture sizes and 2.70 MB.

## Each body's air (lane B: the air's stand-ins made simulation, 2026-11-27)

### Each body breathes its own air [0244, 2026-11-27]
A body's air is its row's `[body.gases]` in `data/bodies.toml`: `pa`, the pressure at its datum (the sea, or its
radius with none), and `mix`, mole fractions of `n2`, `o2`, `ar`, `co2` summing to 1 (within 0.01). The row's
`bodies::Gases` derives the molar mass (sum of x M) and the heat capacity by mass from those four gases' numbers;
`liquid::phases::pressure` falls from the body's `pa` by its own scale height R T / (M g). Terra: Earth's dry air,
101,325 Pa, 0.02897 kg/mol (unchanged). Mars: 610 Pa, 95.3 % CO2 (the real datum's), 0.0435 kg/mol, under water's
triple point, so ice there still goes straight to vapour. Luna, Callisto: no row, airless. `air` stays the sky's
colour and thinning (ADR 0022); `air = true` needs gases, and Mars has gases with `air = false` until its sky is drawn.
Alternatives rejected: one bool per body (Mars's thin air is neither); a table per gas in its own file (four gases).
Open: the Lewis analogy of `phases::flux` (its cp and 0.622) still breathes Earth's air on every body; the felt
temperature reads Mars as airless (`air = false`).

### A column's pressure in the air grid [0245, 2026-11-27]
`bake::air::Air::pressure(c, gases, g)` is the air's pressure at a column's mean ground, Pa: the body's own
air (ADR 0244) thinned by its scale height H = R T / (M g) over the ground at the column's surface temperature.
Nothing reads it yet, as liquids.md proposed: no state, no step cost. Its tide term (0.01 Pa) went with the tides
(2026-12-21).
Open: heavy gases near the ground (step 6's second half) are the near-gas store of ADR 0191, not built.

### The season trails the sun by what holds the heat [0248, 2026-11-27]
The developer's call (2026-11-27, "derived per place"): the baked year's temperature (`sky::temperature`, where no
live air gives one) takes the sun's declination `sky::season_lag(sea, year)` ago. The lag is the phase of a
column's answer to the year's sunlight, arg(B + sea i w C + (1 - sea) e sqrt(i w)) / w: B the air model's outgoing
heat a kelvin (`olr_b`, 4 W/(m^2 K)), C a 50 m mixed layer of sea water, e the rock's effusivity (conduction into
the ground), all on the world's heat (HEAT_PACE on flows, LIGHT under stored heat), w the year's frequency. `sea`
is the place's share of open water, the bake's air columns' `water` smoothed as its climate (`Map::sea_share`; 0
on a map before the climate). On the 54-day year: 12.7 days at sea, 11.9 on a half-water coast, 1.3 inland. Both
callers take it: the water's phases (`Solid::air`) and the F3 overlay.
Alternatives rejected: one Earth-like month everywhere (the developer chose per place); the sea's lag alone by
distance to the coast (the bake's water share is already the climate's own).
Open: the same answer damps the season's swing at sea (B / |B + i w C|, to a tenth), and `SEASON_K` stays 40 K
everywhere; the live air grid's sea holds about a tenth of this heat (`cap_sea`, sized for the day), so the live
weather's sea lags about 6.6 days, and matching it changes every new bake; the blocks' seasonal look
(`season_at`, ported in shader.wgsl) still follows the sun.

### Ice sublimates into the air's own vapour [0249, 2026-11-27]
An ice block the water follows (`Liquids::thaw`) under freezing air that holds a liquid now sublimates into it at
the same energy balance as under the triple point: its surface where the heat it takes from the air (and a hot
fluid beside it) pays for the vapour leaving, so its own cold follows. The flux is driven by the ice's vapour
pressure less the air's, pv = rh x p_sat(air, over water), diffusing (the Lewis analogy) or at the kinetic limit
under the air's pressure; none where the air holds as much (frost growing is not followed); no air holds none. `rh`
is the live air grid's surface humidity (`Air::humidity`, vapour over `sat_g`; `Weather::humidity`, kept beside the
view as `snow` is, so the save's layout is unchanged), handed to `World::cool_fluids_with` by the server.
`Ground::humidity` is None where nothing follows it (no live air: the baked year, Mars, a world without weather),
and there the old rule holds (ice keeps). A block holds what went and of that what sublimated; when it is gone the
sublimated units are booked to `vapour` and only the melted ones poured (`refreeze` keeps the ledger: what it
refreezes is the poured part). At -10 C in dry air a placed block goes in 80 game days; in the grid's starting 0.6
about three times slower.
Open: snow's sublimation over the triple point (`snow.rs` reads the humidity only under it); the vapour goes to the
liquids' `vapour` ledger, not into the air grid's cell (the hand-over to the grid is the water cycle's).

### The airless dust's day from its regolith's heat [0252, 2026-11-27]
The dust of a body without air (`World::dust_temp`, the felt temperature and the look-at panel) follows its
regolith through the day (`regolith::Cycle`), not the sun's balance over a fixed 95 K night: the lunar thermal
model of Hayne et al. 2017 (density 1100 to 1800 kg/m3 and contact conductivity 7.4e-4 to 3.4e-3 W/(m K) over a
7 cm e-folding, radiative conductivity 2.7 (T/350)^3 of it, heat capacity by temperature, albedo 0.12, emissivity
0.95, 0.018 W/m2 from below), a 1.2 m column solved by implicit steps to its day's periodic rest, per latitude
(19, the equator to the pole), spun up until its top and its bottom both settle. The real Moon's day gives
Diviner's 385 K at noon and 94 K at the equator's dawn;
at the world's heat pace a day of P world seconds is the real model's P x HEAT_PACE x LIGHT, so Luna's 16-day
(28,800 s) day is 3.4 real ones long: 112 C at noon, -162 C after dusk, -182 C at midnight, -188 C before dawn,
colder toward the poles. A body's
table is keyed by its sunlight and solar day (each to 1 %, from its pose), solved once on a worker (73 ms) and
read by latitude and hour (16 ns); until it lands the old balance stands in.
Open: shade (a hill, a wall, a crater never lit) and the sun's declination (taken off the latitude); the year's
wave and the geotherm under the column; a bot's first report on an airless body may read the stand-in balance (its
table not yet solved); a body whose sunlight or day crosses a 1 % step solves a second table.

### The near-gas store, sparse 1 m cells by column and layer [0254, 2026-11-27]
ADR 0191's store is built (`gas.rs`, the developer's call "build the store now", without fire): the spike's store (i)
on the engine's columns, cells keyed by (column, layer), neighbours by `Ground::neighbours` with the slot that faces
back kept a cell (a seam may turn the frame), up and down, open places by `Ground::gaps`. Species: n2, o2, ar, co2,
h2o and smoke, as whole mass units (1/8 mg) and heat in mJ. The air at rest at a place is the body's own mix
(`bodies::Gases::mix`, now kept from its row) at the world's temperature and pressure there (`Ground::air`, so the
scale height's lean comes with it); a body without air holds no cell. A cell takes exactly that air and gives back
exactly what it holds; `lent` counts what the store took, `made` what sources added, and per species and for the heat
`cells = lent + made` closes in whole units every step (asserted in every test step). One rule moves it, the spike's:
pressure plus buoyancy on each face, `C_ART` 10 m/s, `FRICTION` 1/64, whole units upwind, van Leer at the face. Two
changes from the spike: a source holds its cell a second (`HOLD`), so a steady small one (1 kW) gathers instead of being
handed back each step; and the rest's speed is 0.05 m/s, from its temperature's (a parcel 0.5 K warm keeps 0.03 m/s
against the friction on Terra), so a stratification inside the tolerance does not keep its cells. Measured: half a kg
of CO2 let out at a pit's bottom keeps 0.39 kg there after 60 s, the same of vapour 0.07 kg; a 1 kW source warms the
air two layers up in 20 s; a disturbance inside the tolerance is handed back once its second is up. An empty store
costs nothing (`step` returns).
Shortcuts: the plume rises at the linear friction's terminal speed (0.15 m/s for 1 kW, real drag about 0.4); no mixing
under a cell's size, so a warm remnant at the tolerance lingers till the scheme's own smearing spreads it (in a walled
box, for ever); the air at rest is dry (the weather's humidity not read); a cell is 1 m3 whatever its column's width;
edits reach it only through `Gas::edited` (a scan of the cells); a cube corner's columns, where one column may sit behind two slots, are not tested; cells cap at 200,000 (20,000 since 0257); not saved; nothing steps it yet: the server takes it in with its first
source (the air over lava, then heavy gases and fire), a few lines in its tick.

### The air over lava, warmed by the near gas [0257, 2026-11-27]
Lava's open surfaces within 24 m of a player (stored lava, and a live crater's lake by its formula) give the air over
them free convection every tick: McAdams' turbulent hot plate, Nu = 0.15 Ra^(1/3), so h = 0.15 k (g beta dT / (nu
alpha))^(1/3) per square metre whatever the surface's size, the air's properties at the film's heat (`gas::h_free`:
11.3 W/(m2 K) for lava at 1100 C under 15 C air on Terra, 12 kW a square metre). The server steps the near gas
(ADR 0254) each tick while it holds cells or a source is near, the air at rest the live air grid's; once a second it
gives back the cells 40 m from every player and sends each player the cells within 24 m over 0.5 K warmer than at rest
(`ToClient::WarmAir`), which its world keeps (`World::warm_air`) and the felt temperature and the look-at panel read as
the air in those cells. Measured: 16 m2 of lava puts 153 kW into the air, the cell over it 20 K warmer, a plume 5 K
warm nine layers up in 20 s (4,620 cells); a 3 x 3 pit of lava beside a player warms the air in it to 91 C in 10 s.
The cells' cap is now 20,000 (about 10 ms a step), so a crater's lake beside a player cannot stall the tick.
Shortcuts: the surface at the lava's own heat (a lake's crust is cooler) and its heat not taken from the lava
(`Liquids::cool` reckons the lava's loss to the air apart); the flux real, not at the world's heat pace; lava over a
face's edge from a player heats nothing; a plume off unwatched lava is not followed; the gas takes a fluid's layer for open
(`Ground::gaps`), so a cell may sit in the lava's top layer or in water (its warm air is not sent there); a player
beside 20,000 warm cells would be sent about 360 KB a second.

### The near gas at rest in the game's air [0462, 2026-12-15]
The near gas's air at rest (ADR 0254) is the world's, which cools 0.1 K a metre to 150 m and warms and cools through the
day; the store now rests in it, so one campfire holds a plume of a few thousand cells, not the cap of 20,000 for minutes
after it is out (found on a survival run: ticks 15-25 ms). Four changes, each with its test (`gas_tests`, `tests/fire`):
- **Rising costs heat:** a parcel moved up a layer gives the heat of its height, the most of its weight's work (m g 1 m:
  g / cp, 20 K a kilometre on Terra) and its heat capacity times how much colder the air at rest is a layer up, and has it
  back moving down (`gas::climb`, booked as made; a sealed shaft's heat plus m g z is what it was and what it was given).
  Without it the resting air was unstable and a fire's stirring fed itself.
  In the game's air (0.1 K a metre, ten times real) the second term wins everywhere, so the resting air is neutral by
  rule, not by its weight: heat plus m g z is then not conserved, the difference booked as made so the ledgers close.
  shortcut: the lapse stands in for the real g / cp, until the world's air cools at the real rate.
  The air's cooling counts up to 0.1 K a metre only (`gas::LAPSE_MAX`): steeper is a cave's warm air under the cold open
  air (`Solid::air_at` blends to the rock's heat with depth, up to about 0.4 K a metre), whose draught must still rise,
  or a body without air, whose stand-ins are each cell's own heat (hundreds of K a layer apart).
- **A cell moves with its air at rest:** when that is asked anew (the live air's view landed, `/heat`, a new key), each
  cell takes the change of its place's air at rest (each species and the heat, booked as lent), so it keeps what it was
  off by. A cell that would go below none of a species is left as it is.
- **`P_REST` 1e-3** (was 3e-4): a cell is at rest within 0.1 % of its pressure, under what half a kelvin makes in a shut
  room; a pressure that matters moves a face over `V_REST`.
- **No cell grows past `KEEP`** (40 m from every player; `Gas::step_within`): past it the gas trades with the air at rest
  through the edge's faces, as at the cap, instead of cells grown and given back each second.
Alternatives rejected: a looser rest for smoke and CO2 (it would change what the overlay and the breath read);
damping the pressure waves (the looser tolerance was enough).
Open: smoke still has no molar mass.

### The open air's wind stirs the near gas back to rest [0472, 2026-12-15]
The developer's call (2026-12-15, "option 1"): outdoors the wind carries a fire's leftover smoke and CO2 away, as in
reality; a shut room or a cave keeps its own until it is aired. Each step (`Gas::vent`, between the transport and the
rest), a cell under the sky (in its column's open run, nothing solid over it; `Cell::sky`, set as it is made and again
when its column is edited) and not kept by a source (`hold`: a second after a source gave to it; stirred, the cell over
a lava pool, thinner than its rest, was fed the rest's air each step and the pit drew cool air in, 43 C over it came to
33) trades `(W_MIX U + STILL_MIX) x open x DT` of what it is off the air at rest by with the air
at rest there, each species and the heat alike (so it moves straight to its rest, pressure and temperature with it),
booked as lent, at least one unit towards it (smoke's tolerance is under a unit), never past it. `open` is the share of
its four side faces not onto solid; a cell heavier than its rest is stirred over 1 + its Richardson number,
g (drho / rho) 1 m / (U^2 + 0.3^2) (a stable layer damps the eddies: a pool of CO2 in a pit stays, Lake Nyos). `U` the live air grid's
surface wind over the column (its speed, `/weather`'s least; 0 off Terra or without a live grid), asked once a column a
step. `W_MIX` 0.02 a second per m/s: the surface layer's eddy diffusivity kappa u* z at 1 m (u* some 0.05 U) over a 1 m
cell; `STILL_MIX` 0.01 a second (still air's own convection, a cell's excess halved in 70 s); at most `VENT_MAX` 0.5 a
step. Only state is read (the weather's view, the forced weather), so a replay is the same to the unit.
A 50 kW fire burnt 30 s on open ground (`gas_tests`): over it the overlay shows 21 cells in a 3 m/s breeze, 23 in still
air; 70 s after it is out the breeze's store is empty, still air's holds 186 cells at two minutes (759 without the
stirring, and growing); in a shut stone room under a 10 m/s gale its 0.157 kg of CO2 is all there two minutes on.
Stepping the store the two minutes after the fire: 0.48 ms a step before, 0.17 in still air, 0.026 in the breeze.
shortcut: the surface wind at every height (no log profile; aloft a plume fades no faster) and no advection: the
plume fades where it stands instead of drifting downwind in the store; the fire's smoke particles still drift by the
wind on the client.
Alternatives rejected: a tenth of the wind over the cell (sigma_u / 1 m, `W_MIX` 0.1): over a burning fire in a 3 m/s
breeze the overlay showed a third of still air's plume; carrying the cells downwind with the wind (a second transport, faces onto cells the
store does not hold): more than the call asked.
Replaces: 0462's open remnant (the fire's CO2 lying for minutes at 56 ppm over the rest, outdoors).

### The air grid's wind from its forces [0264, 2026-11-27]
The air grid's wind (`bake::air`, the bake's year and the live weather) is no longer relaxed toward hand-set bands
(easterly trades, westerlies, 2 m/s over the sea): each column's wind per layer is a vector stepped by its forces
(`Air::momentum`, `Params::momentum`). The pressure gradient is hydrostatic under a rigid lid at the grid's top (the
heat a column holds over a layer's middle, sum of theta h, times g / T0, by Green-Gauss over its edges, the column's
thickness-weighted mean taken off so the air does not pile up); the spin's Coriolis turns it exactly through the step
(f = 2 Omega sin lat); momentum mixes between layers at 5 m2/s and sideways between columns at 50 m2/s (`k_side`); the
ground drags the surface layer by the log law, C_d = (0.4 / ln(z / z0))^2, z0 2e-4 m over open water and 0.03 m over
land, log-mixed by the column's water (implicit). The columns' winds (east and north per layer) are the state and are
saved in the state's wind slot (the cube grid has two edges a column, so no format changes), so a load steps on to the
bit; each edge's wind is the mean of its two columns' along its normal, the ground's gate applied when heat, vapour and
dirt are carried.
- **The push is a declared share of the real one, scaled with the body's radius** (the developer chose Earth-like sea
  winds, then the same rule for every size, 2026-11-27): the world's equator and pole are a few km apart, not Earth's
  10,000 km, so the same contrast pushes about a thousand times harder; at the real push the wind sits at the 30 m/s
  clamp. The share is 0.0335 at the 4 km planet's radius (`push_scale`, stated at `PUSH_AT` 3,900 m) times the radius
  over it, so the 8 km planet's is 0.067 and every size feels the same push from the same heat (a test holds it).
  The 8 km planet (seed 933105400, a live grid handed the bake's year): the sea's surface wind 4.9 m/s mean, p95 10.7,
  peak 18; the 48-column test grid at its radius over days 10 to 20, 4.9, p95 11.3, the land 4.5.
- **The same push is not the same wind:** the wind grows faster than the push and with the size. On the 8 km map the
  unscaled 0.05 gave the sea 3.3 m/s and twice it, 0.10, gave 11 (p95 28, at the clamp); at the share chosen the 2 km
  map's sea blows 2.4, and the 16 km giant's, at 0.134, is not measured (likely stormier). The base was read off the
  8 km planet, new worlds' size, not off the test grids.
- **The sideways mixing is what makes it a result, not a grid's:** without it each column's heat jitter drove wind no
  neighbour evened out, and the sea's mean was 3.5, 6 and 12.5 m/s on grids of 24, 48 and 96 columns (the neighbours'
  difference as large as the wind). At 50 m2/s (about Smagorinsky's for cells of a hundred metres) the grids agree
  within a tenth.
- **The poles** (seed 933105400, the year's mean poleward of 80 degrees): on the 8 km planet north -11.4 C and 0.89 mm a
  day of rain, south -9.7 C and 0.03 (under the bands -1.0 C and 0.21, -6.4 C and 0.16; at the 0.10 share -7.0 and
  -8.1 C), both caps whole. On the 4 km planet the north ran 11.1 C at 7.6 mm a day and kept 3 % of its cap, so new
  worlds are 8 km or more (ADR 0265).
- **The heat's reference is T0's** (288 K): the push is from the heat over it, so air at that heat rests over hills (a
  test); over any other a high column's thinner surface layer pushed it along the slope.
- **The live grid starts from the bake's wind** (`Air::take_wind`, each fine column its coarse parent's), not from rest,
  which takes about ten days to stir up.
- **New worlds only:** generation 23 (`world::WIND_FORCES`) and map version 15 bake their year with it and run it live
  (`Climate::forces`, from the map's version, not in its bytes); a world of an earlier generation keeps the bands and
  plays on a map of version 14 (`Map::bake_v14`, the same bytes as before).
- What it does not make: no mid-latitude westerlies (easterlies at the surface there).
- Shortcuts: momentum is not carried by the wind (no advection), so no eddies of their own and nothing to counter a
  column's rain heating it (the 4 km north pole); the upper air's heat still relaxes to its radiative balance; one rigid
  lid at 1.5 km; Terra's pull and spin on every body's grid; |V| clamped at 30 m/s; the sideways mixing explicit, held
  under its stability bound (cells under about 30 m mix less); the bake's year against a year of live weather under the
  forces is not checked (the rain and rivers tests run on small planets' maps by the bands).

### The live air knows the ice, follows the seasons under a warp, and takes a dev heat [ADR 0310, 2026-11-30]
- **Ice in the live grid** (bugs/2026-11-29_15-16-03: 17.7 C over the ice cap at 80 N in late spring): each column's
  share of the map's ice biome (ADR 0107's sheets and sea ice) is `Air::ice`, set when the live grid is made
  (`Weather::cycle`). Ice reflects as snow (0.65) in the ground's and the upper air's balance and holds the
  ground at its melting point, the sun's surplus going into melt (a sheet metres thick outlasts any summer). On a
  1 km test planet an iced pole's summer air is 5.6 C where the same land bare reaches 25 C. The bake's year still
  runs without it (the ice biome comes from the bake's climate; ADR 0107's colder count stands), so maps do not change.
- **The seasons under a time warp** (bugs/2026-11-29_15-18-00): when the grid falls more than 160 s behind the clock it
  no longer only jumps its clock: `Air::skip` runs each column's heat (the day's mean sun, ground and surface air, the
  upper layers' balance, convection) over the last 12,000 s of the jump in 100 s substeps, twice, along the jump's sun
  and with the sun held, and adds the difference: the season's change, the rest of the heat (rain, carry) as the steps
  left it. At 10,000x from the equinox to the northern solstice the 60-90 N band comes to 20.1 C against 20.9 C stepped
  (3.5 C before); the southern winter 6 K colder than stepped (the jump has no carry between columns).
- **`/heat <K>`** (the developer's ask, a dev command): the whole planet's air K warmer (minus: colder) at rest, as
  `olr_b` W/m2 a K more sunlight and the upper air's balance K higher (`Params::heat`); 0 the sun's own; -100 to 100;
  not saved. Ice stays at its melting point under any heat (a sheet takes years to melt); world blocks of ice and snow
  melt only by their own rules.
- Open: ice that comes and goes with the climate (the bake's year with ice, sea ice that freezes and thaws); the
  sea's heat capacity is 1/15 of its seasonal mixed layer's for the game's year, so an open polar sea still runs warm
  in its summer.

### Each body's whole air, burnt to CO2, and the map's air and liquids [0333, 2026-12-01]
Each body with air keeps its whole air as kilograms of n2, o2, ar and co2 (`engine::atmos::Atmos`): started from its
row as a column of `pa / g` over the sphere at its datum, the change kept apart so a tick's grams are not lost in the
1e11. What burns books its oxygen to CO2 mole for mole: every burning cell its `fire::HRR` by Thornton's rule every
tick, near a player or not, and a furnace's fuel when lit, half its mass carbon (`FUEL_CARBON`). Once a second the
server sets `World::gases` from it: the air at rest the near gas takes, a fire breathes and water's phases go by
(`Ground::gases`, `Solid::gases`), its pressure by its mass against the row's; and the planet's weather warms by
3 K a doubling of its CO2 over the row's (`Weather::greenhouse`, on top of `/heat`). Kept beside the save
(`<save>.atmos`, postcard). `ToClient::Totals` (last of the variants) every 5 s and on join gives every body's air and
its liquids by kind, m^3: the map's seas and lakes (`atmos::sea_m3`), the water carried in or out since the seed, and
every other liquid the stored columns hold. The map (M) shows both in the upper right: gases by share, under 0.1 % in
ppm, the warming once it is a hundredth of a K, each line coloured by how an ape breathes it (green fine, amber
hard, red deadly; by partial pressure: O2 16 to 50 kPa fine, under 10 or over 160 deadly; CO2 under 0.5 kPa fine, from
4 deadly; N2 over 300 kPa narcotic; under 6.3 kPa in all, the Armstrong limit, deadly) under a verdict line of the worst;
liquids together and by share. A recording carries the air a save had (`Ev::Atmos`) and the server's hash holds it. The developer's call (2026-12-01):
the air total feeds back now, and the liquids are every liquid, not only water.
Open: no sink takes CO2 back (plants, rock, the sea); lava far from players and water generated in caves are not in the
liquids; a cell's area is a sixth of the sphere over `m * m`, not its own; a volcano breathes out no CO2 yet.

### The air at the eye harms an ape, each limit on its own [0334, 2026-12-01]
Every step of a survival player the air at the eye (its pressure there, the body's whole air's mix, ADR 0333) is
rated by `vitals::harms`, each harm on its own clock so they add up: under the Armstrong limit (6.3 kPa) the
vacuum; over 500 kPa the pressure (crushing over 2 MPa); and while it breathes (no `Choke`), oxygen under 16 kPa or
over 50 kPa (deadly under 10 or over 160), CO2 from 0.5 kPa (deadly from 4) and nitrogen over 300 kPa. A hard harm
costs a point every 20 s felt, a deadly one a point a second, the first a period in, a harm's count kept while it is
away (a head bobbing at the water pays no more); the air at the eye is read once a second; each kills with its own words ("boiled
in the vacuum", "suffocated in thin air", "was poisoned by oxygen", "choked on carbon dioxide", "drifted off in a
nitrogen stupor", "was crushed by the air"). Naked on Luna the vacuum, the held breath and the cold all count; on Mars
the vacuum, the thin oxygen and the CO2. The map's colours are the same rule (`vitals::gas_level`). The developer's call
(2026-12-01): every limit kills, each independently.
Open: no suit or mask yet; no place yet reaches the crushing pressure or narcotic nitrogen (the air's pressure is the datum's below
it, water's depth is not counted): the rule waits for one.

### A room's own air is breathed, a liquid presses on the eye, a meteorite's CO2 stays [0335, 2026-12-01]
The air an ape breathes is the near gas's cell at the eye where the store holds one (`Gas::breath_at`: its pressure,
its mix, its smoke in kg/m3), else the body's air at rest. A fire near a player gives back the CO2 of the oxygen it
takes, mole for mole, and smoke (`fire::SMOKE_PER_O2`, 5 % of the fuel's mass: its soot and carbon monoxide) into
the cells it breathes, so a closed room fills: a log in a 3 x 3 x 3 stone room kills the ape in it in about 85 s
(CO2 5 %, O2 16 %, smoke 2.7 g/m3). Smoke is a seventh harm: over 2 g/m3 hard, over 8 deadly ("choked on smoke").
Under a liquid its weight over the eye is added (`density g depth`, its row's density), so a diver 20 m down on
Terra is pressed hard and some 100 m down crushed. A meteorite's gas driven off carbonates (ADR 0332) is added to the
body's whole air too (`Atmos::add`), as the near gas gives its cells back to the air at rest. The developer's call
(2026-12-01).
Open: a room's air reaches the body's whole air only as its fire's booking (the near gas's own CO2 is not added
again); smoke is not drawn; an open fire's smoke dilutes and is not followed far from players.
Review (2026-12-01): the depth is from the surface of any liquid over the eye (`World::fluid_surface`: lava's as
well as water's) to the eye's own radius. A log burning in the open beside a player keeps about 5,600 near-gas cells
(three minutes, a test), the size of its warm plume, with or without its CO2 and smoke: under a third of the cap.
Still open: smoke has no molar mass, so it does not rise; the breath jumps from the cell's pressure to the rest's where
a cell dissolves (within `P_REST`); a sealed room's smoke stays (no soot settles).
### The 3D gas overlay: the near gas's cells drawn in the world [0337, 2026-12-01]
F7 (act `gas`, the Keys page's "Gas overlay") shows the gas around the player in the world, the developer's ask: once
a second the server sends each player `ToClient::Gas` (last variant), the nearest 4,096 cells within 24 m that
`gas::seen` shows, each with every species' kg over the air at rest there and the air at rest's kg. A cell shows the
species most over its `gas::SEEN` (kg in its 1 m3: N2 and O2 10 g, about 1 %; Ar 1 g; CO2 2 g, about 1,100 ppm;
steam 2 g; smoke 10 mg), or vacuum when it holds under a tenth of its air at rest, as a translucent box (0.2 to 0.5
opaque the further over), each kind's cloud by its skin. Every other open cell within 8 m (not those beside the
player's body) is a full box of one gas of the body's air at rest, drawn by the cell's place with the odds of its
share by mole, so the air reads as the mix it is (the developer: empty air must show its oxygen and nitrogen, as full
boxes): Terra's about 78 in 100 nitrogen, 21 oxygen, one argon; grey where the body has no air or less than the
Armstrong limit (Luna, Mars, space). Each air box draws its three lower faces whatever is beside it, so a gas's share
of the faces is its share of the cells; 0.05 opaque (the developer: more see-through; `gas_alpha=` another: the developer asked 0.8 to 0.9, which
filmed as a solid wall, 8 m of boxes deep). The colours are the developer's: oxygen green, CO2 dark red, nitrogen light
red, argon purple, vacuum grey; steam pale blue and smoke dark brown were picked to fit. Seen through the ground like
the outline. A legend at the screen's left edge names each colour's gas while it is on. Warm air and a species short of its rest are not shown (the developer: gases only).
Alternatives rejected: the store's own rest tolerances (a fire lit its whole surroundings); every cell (a release's
pressure wave wakes 20,000, 600 KB/s a player).
Open: depth-tested boxes instead of seen through the ground, if wanted.
Revised 2026-12-20 (the developer: research the overlay and make it better). Filmed, the air's boxes at one opacity
8 m deep tinted the whole view pink and green, so a cloud off its rest was hard to pick out and nothing said how much
gas there was. Now: the air's boxes fade with their distance from the player (half again `gas_alpha` in the nearest,
`gas_alpha` at 4.5 m, none past 9 m, a ball, not the 8 m cube's corners); each face is shaded by its side (top full,
sides 0.85 and 0.75, bottom 0.6) so a cloud reads as a shape; the boxes are drawn far to near, since they blend
without depth (before, in the hash map's order); and the legend reads out one cell: each gas's share by mole (%, ppm
under half a percent), smoke in mg/m3 and the pressure in kPa (`hud::gas_here`). The developer's yes, 2026-12-21: the
near air stronger, the readout of the open cell before the block aimed at (8 m; the eye's cell with none in reach),
and pressure. `ToClient::Gas` carries each cell's own pressure (`gas::Sent`, four bytes more a cell; the
protocol's number raised); a cell not sent reads the air at rest there as the body's whole air is now (the client's
`World::gases` from `ToClient::Totals`), none over the air's top; under a liquid no gas and its weight over the air's.
Cost, with F7 on: 3.0 ms of the frame thread at the most cells, once a second or a cell moved; 5 us a frame for the
readout (docs/perf-debt.md).
Open: a cell off only in heat or pressure is not sent, so it reads the air at rest's pressure.

### Dust aloft dims the sunlight: an impact winter [0339, 2026-12-01]
- **The air grid's `dirt` is fine dust, 1/16 kg a unit** (`air::KG_PER_DIRT`; 1 kg until smoke came, 2026-12-23): a cell holds `CELL_MAX` (2^28) units,
  1.7e7 kg, so 1e10 kg spread over the 4 km planet's upper cells is a fiftieth of what they hold; a loft into a full
  cell lays no more there (`Air::loft_dirt` returns what it laid; `dirt_total` grows by exactly that).
- **Optical depth from the column's dust**: tau = kg/m^2 x 3000 m^2/kg (`air::DUST_EXT`, 3 m^2/g: accumulation-mode
  dust and soot, Seinfeld and Pandis ch. 15). The ground's sunlight is times exp(-tau) in `sun_ground` and `skip`, so the
  ground cools under it (a test planet's land 2 K and more colder after a day at tau 60). Shortcuts: what the dust takes
  in is not given to the upper air; the slant path at a low sun is not longer; no settling by weight up high, only rain's washout
  (a micron grain falls some 100 m a day; the rain is what clears the low air).
- **Lofting** (`Weather::loft_dust(at, kg, reach_m)`, `Weather::loft_vapour(at, kg, reach_m)`): into the upper two layers
  of the columns within reach of `at`, weighted 1 - distance / reach, whole units by largest remainders (a thin dust a unit here and there, not piled on the nearest column: 100 kg on one 96 m column is already tau 33); queued and laid when the grid is next
  handed to its worker. Vapour (an impact's steam, 1 unit = 1/4096 of a block of water) is water from outside the grid:
  counted in `Weather::lofted`, which `ledger()` leaves out, so every ledger check still closes; it rains out by the
  grid's own rules.
- **On the wire**: `weather::Cell` is 7 bytes; the 7th is the column's tau as log2(1 + tau) x 25.5 (0 exactly 0, under
  3 % a step, 255 about 1000; `dust_byte`, `dust_tau`). There is no protocol version: a client and server of different
  builds already part at the blocks' and items' hash only, so old clients must update (the friends' build does itself).
- **The client** (`frame::dusty`): the sun's light (`sun_col`, which lights the ground and the sky's glow) times
  exp(-tau) at the eye's column; the sky's colour, its share in the haze, the clouds' ambient and the sky's day share
  times exp(-tau / 2) and toward a brown grey of the sky's own brightness by 1 - exp(-tau); the stars times exp(-tau) (`stars[2].w`, 0 before, is the share the dust takes). tau 1: the sun at 37 %, a hazy
  brownish sky at 61 %; tau 10: the sun gone, the sky under 1 %; tau 100: night. The half is a forward-scattering dust's
  rough share, not radiative transfer. Filmed on the 768 planet (`out/dust-ramp.png`): /dust 400 a pale grey overcast, 3000 a dark brown dusk at 9 am, 3e4 night.
- `/dust <kg> [reach m]` (a dev command, `docs/playing.md`).
- Open: the dust's absorbed heat warming the upper air (a real impact winter's stratosphere), settling by size, the
  dimming at the slant of a low sun, dust on other bodies' grids (Luna has none).

### Molten metals: a fluid for every metal [0363, 2026-12-02]
Every metal with a block or an ingot has a molten fluid row in `data/fluids.toml`, appended after oil: molten copper,
tin, bronze, iron and iron-nickel (the developer, 2026-12-02: "Add molten metals"). Gold and lead have only nuggets
and pebbles, so none yet. They are ordinary fluid rows on the one liquid model (0186, 0193): they flow by their
viscosity (times water's: copper 4, tin 2, bronze 4, iron and iron-nickel 6), sink through lighter fluids by their
density, and cool and freeze by `Liquids::cool` on the world's heat. Each one freezes into its metal's block, at a
block for U units, so a melted block is U units and freezes back into one block (native copper and iron-nickel's own
blocks; new cast blocks `tin` 252, `bronze` 253, `iron` 254). What froze short of a block waits in `crust` as lava's
does. Real numbers: the liquid's density at its melting point (copper 8020, tin 6990, bronze 7800, iron 6980,
iron-nickel 7050 kg/m3), the melting point (1085, 232, 800 for the crucible's 25 % tin bronze, 1538, 1500 C), poured
about 100 K over it, the solid's mean heat capacity to its melting point, its heat of fusion, the liquid's
conductivity and a clean melt's emissivity (CRC Handbook; Assael et al. 2006, 2010; NIST-JANAF; the Cu-Sn diagram).
They glow by `light` as lava does (the glow of a body at its pour heat; tin at 300 C none): one light a row, not
following the temperature as it cools. Water meeting one boils off and its skin freezes into the metal (`reacts`, as
lava's, by the rows' real heats). Any fluid poured at 200 C or more burns a player or animal in it as lava does
(`World::lava_at`, `world::BURNS_C`).
Alternatives rejected: a metal melting into lava (the developer: a metal is kept); a metal block's U units of liquid at
the liquid's density is not the solid's mass (a liquid metal is 5-12 % less dense): units count the metal, not kg.
Open: an ore's metal share melting out of it (ore rows give 1 to 3 ingots, under a unit: it melts into lava now);
the crucible and bloomery pouring molten metal into the world; a glow that follows the melt's temperature.

### Radiation from the sky, shelter under rock, and solar storms [0364, 2026-12-02]
A survival player's radiation dose (`engine::radiation`, `data/radiation.toml`) is a vital as the breath and the core
(saved since 2026-12-25, reset at respawn and in creative): it builds at the dose rate and the body repairs a share of it a game
day. The open sky's rate is the Moon's measured surface dose, 1.4 mSv/day (Chang'e 4 LND, Zhang 2020), times a play
scale. Two sources, each cut by e^-(g/cm2 / its length): cosmic rays (100 g/cm2, hard) and a storm's protons (15
g/cm2, soft). The g/cm2 come from 10 rays up from the eye over the sky's half, sampled every 0.5 m to 32 m through the
blocks by density (by kind: rock 2.7, soil and rubble 1.6, wood 0.6, plants 0.1, metal 7.9 g/cm3), worked out once a
second a player; the body's air counts as its column at rest (pressure over the pull: Terra 1033 g/cm2, Mars about 16,
Luna 0), and a field (`World::field`, Terra 1) turns away 65 % of the cosmic rays (the ISS's 0.5 against the Moon's
1.4 mSv/day) and all of a storm. Nothing is special-cased: a lava tube's roof, a buried base and Terra's air all
shield by that rule; 5 m of rock leaves nothing. Harm at real thresholds: from 1 Sv a point every 20 s (acute
radiation syndrome), from 4 Sv a point every 5 s ("died of radiation sickness"). Solar storms are the seed's and the
world clock's alone (`radiation::storm`): one in each 10-day window, at a time in its last four fifths, 4 game hours
long, told 180 s ahead; every body at once, so they bite where the sky lets a storm through (Luna, Mars, space). A
change of phase is a chat line to those players, and the HUD (beside the core's sign) shows the dose, the rate a game
hour and the storm's countdown (`ToClient::Radiation`, appended last). `Server::dose_rate(i)` serves other systems;
`radiation::rate`'s `worn` g/cm2 is the suit's hook (0 now). Under the dust of a body without air the felt temperature
is the rock's at that depth (`ground_heat`, the day's mean, the same at noon and midnight), no longer the surface's swing.
Taste defaults, the developer may change: the play scale 100 (140 mSv a day in the open), a storm 50 times the quiet
rate, 10 % repaired a game day (the open for good settles near 1.3 Sv), a storm every 10 game days, 4 hours long,
180 s of warning.
Alternatives rejected: a radiation field stored in the world (a few rays a second a player are cheap and see every
edit); a storm flag in the save (the schedule is a pure function of the seed and the clock).
Known limit: under a time warp or a sleep the dose builds per real physics step, as hunger does, while the storms run
on the world's clock, so a storm slept through costs little. Deep space takes the nearest body's whole field.
Open: liquids do not shield yet (water is 1 g/cm3); per-block densities as a row value; radioactive ore and reactors
(the second source); the dose in the save.

### The real local wind moves what the world moves, and none blows where there is no air [0431, 2026-12-09]
Flags, banners, curtains, awnings, bunting, wind chimes and the weathervane (0419) move by the air's surface wind
where the camera stands, the one `ToClient::Air` carries every `AIR_EVERY` ticks; that is now `Option<Here>`,
`None` off the planet (Luna and every body without an air grid), protocol 0x7A000D. Under `CALM` (0.5 m/s) and on
any body but Terra they are asked into no state: cloth hangs in its first pose, the chimes (rung by their clip's
events) are silent, the vane rests; above it cloth's clock runs at 0.2 a m/s (2.5 at most) and the vane swings by
up to the wind's speed in degrees. The client breeze that stirred them in calm is gone. The wind's cells are not
sent again: `ToClient::Sky` already sends the planet's columns quantised (0.25 m/s) and only on change (0076);
a placed model is within 128 m of the camera, inside the column the camera's Air reads. The bug
2026-12-09_19-42-20 ("there is no wind on the moon").
The weather sounds (the developer, 2026-12-09: mostly too loud): the weather's share of the wind level by the square
of its speed over 30 m/s (a 4 m/s breeze 0.02, a 25 m/s storm 0.7), the rain's by (mm/h / 20)^0.75; a Weather
sound setting, soft (the default) or strong (half as loud again).
Open: the recorded wind, rain, thunder and chime takes (CC0) are still to be downloaded and chosen.

### The weather station reads the live air grid [0503, 2026-12-18]
Context: the developer asked for a machine that reads the real air where it stands and warns of rain before it comes. Decision:
- `weather station` (block 1200, model by `tools/paint_air.py`) is a `use` row of 5 W (its telemetry), at work while its network
  gives power; a right click opens its own panel (`window = "screen"`, `power::Reading { own, panels }`,
  `engine::instruments::Panel::Station`), read once a second. Without power it reads nothing, as the screen: "dark".
- What it reads is the server's `Weather` at its block: heat, wind and rain from `here`; smog the column's dust optical depth
  (`Weather::tau`); pressure an air's at its height (`liquid::phases::pressure` of the body's gases) plus the grid's thermal low
  at the ground (`Air::surface_lows`: minus the density times the momentum's push times the column's heat over its rest, the
  area-weighted mean removed, so a warm column is low and a cold one high).
- It samples its glass every fifth of an hour (15 s) and keeps 16; the trend is the change over three game hours, read only when
  three hours are kept. Falling 1 hPa or more: "Rain likely: the glass is falling"; rising as much: fair; raining now says so. The
  rain over the last hour is the sampled rate summed.
- On a network with a screen and a Compute Box the stations' and liquefiers' panels are added to the screen's (up to `PANELS`, 4).
  PROTOCOL 0x7A_0019.
Alternatives rejected: a forecast read from the simulation's future (it would know what no glass can); a station that needs no
power (the screen's network row is the point).
Open: the samples are not saved (a restart reads the trend again); forced weather (`/weather`) is not seen in its glass.

### Lightning strikes what stands out, and a grounded rod takes it [0519, 2026-12-18]
Context: the developer's pick for the Electric Age (2026-12-18): storms that strike, set fire, trip breakers and hurt, and a rod
that keeps them off. Decision:
- **The server strikes** (`engine::lightning::strikes`, `server::lightning`): each tick, the columns within 6 of every player on
  the planet, in the world time since the last tick, from the air as the clients are sent it (`Server::sky`, the forced weather
  in it), the seed and the slot alone; 1 a tick at most, the earliest (a search costs up to 7 ms; two
  players' strikes rarely share a tick), and one each where players' columns overlap. A
  tick strikes over its last 5 s of world time at most: under a time warp above 100 (20 ticks a second) only that share
  of the storm strikes, and a jump of the clock strikes only its last 5 s. The clients no longer make their own: they draw the server's
  `Event::Strike { at, from }` (told within 6 km, as an eruption). Nothing but state decides a strike, so the live weather's
  replay limit is no worse: a replay of the same ticks with the same air strikes the same cells.
- **The rate** follows the rain, the one field of the air both sides share (a storm's rain is its convection's): none under
  2 mm/h, else 2/(40 x 169) of the 2 s slots times (rain / 8 mm)^2, at most 3 times. On the live 128 m columns (0.0139 km2) that
  is 0.64 strikes a km2 a minute at 8 mm/h, 1.9 in `/weather storm` (20 mm/h), 0.16 at 4 mm/h: round a player every 40 s,
  13 s and 2.5 minutes. Replaces 0076's 8 mm/h threshold and its twice at most.
- **Where** (`target`): the leader comes down over a point of the column; the strike meets, of the ground's and plants' tops,
  every built cell and the players' heads within 32 m across, the one whose height less d^2 / (2 x 45 m) is greatest (the
  rolling sphere of IEC 62305's class III). Where water lies over the leader's point, its surface is a top too (higher
  than the bed under it, so it wins over it): a strike on water does nothing below it (no fulgurite on a seabed), and hurts
  a player within 4 m of where it meets the water. A grounded `lightning rod` (block 1700, a 1 m copper rod that stacks into a mast)
  whose reach covers the point takes it first: 4 times its height over its column's generated ground, 32 m at most.
- **Grounded**, kept simple: a path of conductors (rods, blocks of `metal` 0.5 or more, power wires) from the rod, cell beside
  cell on its face, down or sideways to an unedited solid cell that does not burn, within 512 cells.
- **What it does:** a grounded rod: nothing. Else what burns at the struck cell (or round an ungrounded rod) is set alight
  (`Fires::light`), a struck sand cell turns to glass (a fulgurite), every breaker of a network with a cell within 2.5 m trips
  (`Server::surge`), a struck player is hurt 14 of 20 before armour. Creative players and spectators are never struck.
- **Look and sound** (client): the bolt starts at the clouds' base (250 m over the sea), or 125 m over the struck cell on
  a peak higher than that; the bolt is the `lightning bolt` effect's glowing dots along a midpoint-displaced channel with
  3 to 6 branches (`weather::bolt`), spaced and sized up with distance; the flash and the thunder as 0076, from the server's
  strike (thunder `far / 343` s late, heard within 6 km).
- `/strike [m]` (creative or spectator) strikes the ground m metres ahead now: to try a rod and to film a bolt.
- A weather station counts the strikes within 2 km over the last game hour (`Station::strikes`; not saved).
- PROTOCOL 0x7A_0021 (the event and the station's count). No save change.
Alternatives rejected: strikes made by each client from the bytes (0076's way): a strike that burns and trips must be the
server's; a rod by height alone (the rolling sphere decides the rest, the rod's reach is what a player can plan by).
Open: a struck network without a breaker takes no harm yet (machines are not damaged); columns across a face's edge are not
searched; strikes fall only round players; a struck network
  with no breaker and machines take no harm.

### What burns smokes, and much of it is smog (ADR 0632, 2026-12-23)
The developer's call (2026-11-30, `docs/design/reactive-world.md` stage 3). It holds in every world, older ones too: it changes
the air and what is seen, never a block.
- **Smoke by fuel:** `smoke` in `data/recipes.toml`'s fuels, grams of fine smoke a MJ burned: wood 0.5, tinder and fibre 0.6, coal
  0.4, charcoal and coke 0.06, naphtha 0.08, diesel and kerosene 0.05, a uranium rod none. A furnace's fuel is counted times
  `atmos::DAY_PACE` (48): a works runs at real rates and its days are 48 times shorter, so it smokes a day's smoke in a game day.
  A block on fire smokes at real pace (`fire::HRR`, once a second).
- **Where it goes:** `Weather::smoke` keeps kilograms by column until the grid is handed to its worker, then whole units
  (`KG_PER_DIRT`, now 1/16 kg) go into the column's lowest layer of the `dirt` that volcanoes and impacts already loft: the wind
  carries it, rain washes it down, it dims and cools the ground under it. Terra's only: no other weather is stepped.
- **It thins:** the two lower layers lose it over `SETTLE_S` (3,600 s), and over `CLOT_S` (200 s) the more its depth passes
  `CLOT_TAU` (1.6), as thick smoke clots and falls; both only by the share of the column's dust that lies low, so an impact's winter
  lasts. Over a 4 km planet's works, optical depth: 0.08 MW of coal 0.08, 0.5 MW 0.15,
  4 MW 0.7, 40 MW 2.6 (6.3 without the clotting).
- **What it does already:** the sun dims, the weather station reads hazy from 0.1 and thick from 0.5, and a chip fab's air is dirtier.
- **Its look** (`smog.wgsl`, client): a brown haze within 85 m or so of the ground, marched in 12 steps up to 3 km through the smoke
  the clients get anyway, and a brown dome from outside. Not marched where none is near; it fades from 2 to 3 km up and from 4 to 16 m under the ground. `smog=0` turns it off to compare.
- A save from before reads its volcanic dust as a sixteenth of what it was.
- Only what the fuel slot loses counts as burnt, for the smoke and now for the air's oxygen too: a sawmill's logs and a coke oven's
  coal were counted as fires before.
- No save, protocol or generation change.
Alternatives rejected: smoke cells near the ground carried into the grid (they are followed only near players, and a factory is
mostly far from them); no pace (a large works would need 40 days to show).
Open: a save loses the last seconds' smoke (under a unit a column and what waited for the grid's worker); a closed room by a works is as hazy as the open; smoke harms no one's breath or crops; no filter or scrubber; water and glass are not hazed; rockets and ships leave none; the
look is judged on a flat test world only.

## No longer holds

- 0462's "the remnant of a fire's CO2 lies for minutes at 56 ppm over the rest" (open) and its rejected "left as the
  overlay and the breath read them": outdoors the wind stirs it back to rest, the draft "The open air's wind stirs the
  near gas back to rest" (2026-12-15); a shut room keeps it.
- 0187, "Weather-driven heat runs at the calendar's pace" (2026-11-23), both its paces: heat exchanged with the air
  and sky faster by the real year over the game's (about 52.5, derived from the sky's rows), so a winter grew a real
  winter's ice; heat a source drives (a fire, a furnace, lava, the rock's own heat) at real rates, a pot's loss to the
  air taken at the real rate while a source heated it. With it 0191's "gas near a fire runs at real rates", 0193's
  "freezes to basalt at real rates", 0195's "rock and lava at real rates", and a single 52.5 pace on every flow that
  lived a few hours on 2026-11-24: replaced by the draft "Heat runs on two constants" (2026-11-24). The calendar's
  factor still sets the ground water's clock (0190), which is matter, not heat.
- 0186's "a node holds one kind": its wall between two fluids, its refused pour into another fluid, and the denser
  keeping a gap an edit joins; replaced by the draft "Fluids lie in layers by density; lava and water react".
- 0020's blue veil over the screen under water: replaced by 0071's composite dimming and fog.
- 0020's water mesh drawn without tide re-meshing: amended by 0067 (every 4 s of world time for wet tiles); that
  re-mesh went with 0236 stage 2 (the tide a force, a millimetre on Terra).
- 0071's first foam by four rays across the surface: dropped before the build for depth at the view ray's hit.
- 0076's cloud slab of 300 to 364 m, and its 8 m march step: replaced by 0098 (100 m, 4 m near the camera), then the
  base back at 250 m by 0105 (steps stay 4 m near the camera).
- 0098's cloud base of 100 m, `CL_K` 0.14: replaced by 0105 (250 m) and 0108 (`CL_K` 0.09).
- The 64 m slab of 16 m cells (0076, 0098, 0105, 0108's edge and falloff), its 240 s phases and 12 or 24 steps:
  replaced by the decks of cubes (2026-12-07, rendering-and-lighting.md).
- 0076's hard-edged cloud shadow of the 16 m cell: replaced in 0076 itself by the soft `cl_soft` shadow (0073's note
  that the shadows are hard by design is out of date).
- 0076's rain that spawns wherever the column's air says it rains, even above the slab: replaced by 0108's `from_cloud`.
- The sun's shadow by a dithered point of its disc (`in_disc`), the lamps' `lamp_target` random point and the
  bounce's per-pixel seed (0022, 0072, 0098's interleaved-gradient disc point): replaced by 0108's noiseless rays
  and texel light.
- 0077's status "not merged": it is merged (the globe is in `crates/client/src/globe.rs` and used by 0107).
