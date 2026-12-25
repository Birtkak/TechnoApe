# The reactive world: one water cycle at two scales, and a planet that answers what is done to it

- **Status:** design proposal, 2026-11-30. The developer's call the same day: go ahead with the planet-wide
  and the near simulation; waterfalls; pollution that warms the planet and makes smog; terraforming with real
  effects; enough liquid dropped on a planet makes an ocean; a planet mined half away pulls less. Fire stays
  scary. No number yet: each stage takes its ADR number when it is built.
- Builds on: ADR 0177 (nothing faked), 0236 (only real liquids, stage 3's coarse land), 0250 (far water),
  0254 (near gas), 0256 (items weigh their matter), 0264 (the air grid's wind), 0181 (one G).

## What exists today (surveyed 2026-11-30)

| Scale | What | Where |
|---|---|---|
| planet, coarse | the air grid: 128 m cells, 4 layers, a 10 s step: heat, vapour, cloud, rain, snow, wind, a `dirt` field nothing feeds | `bake/air.rs`, `weather.rs` |
| planet, coarse | the land's water: runoff, ~8 m channel cells, lakes, a ground store; rivers do keep feeding | `hydro.rs` (`hydro::Land`) |
| planet, one number | the sea's water `Air::sea`; the sea's **level is a formula and does not rise** | `bake/air.rs` |
| near, fine | stored water: a node a column gap, virtual pipes, 60 steps a second, 60,000 node-steps a tick | `liquid.rs` |
| near, fine | near gas: sparse 1 m cells (N2, O2, Ar, CO2, H2O, smoke), 20,000 cells, only lava feeds it | `gas.rs` |

Real falling water exists only where a baked **lake** spills over 2 m, and then the whole lake is stored
(lake 816: 33,820 nodes awake, 7 ms a step, over budget). Rivers are "rapids, no waterfalls". Fire puts nothing
in the air. A body's mass is a constant of its data row; nothing counted what is dug away until stage 4.

## The idea

Nothing new is invented: the two scales are there. What is missing is that they **hand over** in both
directions, everywhere, and that what players do reaches the coarse scale.

1. **The coarse scale owns the amounts.** Every litre and every kilogram is in a planet-wide ledger: the air
   grid, the land's stores, the sea, the body's mass.
2. **The fine scale borrows a band.** Near players, water that is doing something (falling, being dammed, dug
   into) is stored 1 m water in a band, fed at its upstream edge by the coarse flow and drained at its
   downstream edge back into the coarse store. What sleeps goes back to the ledger.
3. **Every source and sink is booked to the coarse scale**, so a pond's evaporation, a fire's smoke and a
   bucket poured into the sea all change the planet.

## Stages, in the order to build

### 1. The sea rises with its water (small)
**Built 2026-12-24** (sky-weather-and-water.md, "A sea that rises with its water"), but for a dry body's first sea. The plan as it was:
- The bake keeps, per body, a table of **sea volume against level** (the land's hypsometry). The level is read
  from `Air::sea` through it.
- Stored water's `vapour` (films, boil, sublimation) is handed to the air cell above it, and open stored
  water evaporates as the formula sea does. The cycle closes.
- A dry body has an empty sea: its level lies under its lowest ground. Water poured there is stored, runs to
  the lowest basin and, once it sleeps, becomes that basin's coarse lake; enough of it is an ocean.
- Check: pour N units in a test, the level rises by the table's step; total water is constant over a year's run.

### 2. Waterfalls on rivers (the big one)
**Built 2026-12-23** (bake-and-landforms.md, "Steep rivers fall"), without the band: the client draws the fall, the server stores water
there only once it is touched. The plan as it was:
- **The bake leaves drops.** A river crossing a cliff band or a hard rock's edge (ADR 0222, 0224) keeps a
  knickpoint instead of being smoothed to rapids: a step of 2 to 40 m by the rock and the river's size. New
  worlds only (a generation).
- **A band, not a lake.** At a drop within range of a player the server stores a band: some tens of metres
  above the sill, the fall, the plunge pool. Inflow is the reach's coarse flow, poured across the band's
  upstream edge; the downstream edge hands water back to the reach. The lake behind stays a formula.
- `settle` is cut at the fall's links, so the band's flat parts sleep and only the fall and pool stay awake.
- The look: the falling sheet, mist at the foot, sound by the flow (the effects and sound that exist).
- **The prototype** (`prototypes/fall-band/`, measured 2026-11-30): a 6 m wide channel with a 12 m drop is 438
  stored nodes and 0.05 to 0.06 ms a step at 0.2, 2 and 20 m3/s; over an hour the ledger was exact and levels
  held within 5 mm. To build: a band of 8 columns above the sill, the lip, the plunge pool and 8 columns after;
  fed by the coarse flow; **the downstream edge held at the coarse river's level** (a weir there sets the
  pool's level wrongly); water handed back per coarse cell (0 lost); made at 128 columns and removed at about
  160; remade from the coarse cells, never dry (a dry band takes up to 35 minutes to fill). In `liquid.rs`:
  `settle` cut at links between floors more than 2 m apart, and **a bug to fix whatever happens with falls:
  `flatten` lays a slowly fed pool asleep beside a dry sill, so it never spills.** Not checked: the real
  planet's grid, a flow that changes, the look.

### 3. What burns and smelts reaches the air
**Built 2026-12-23** (sky-weather-and-water.md, "What burns smokes, and much of it is smog"), straight into the air grid by the fuel burned, not by way
of the near gas; the warming came earlier (ADR 0333). Left open: filters, harm to breath and crops. The plan as it was:
- Fire, furnaces and later machines call `gas::release` (smoke, CO2, heat) into the near gas; what leaves the
  near store's top is booked into the air cell's `dirt` and a new `co2` amount.
- **Smog** is `dirt` drawn: the haze and the sun's colour by the column's dirt; rain washes it out (built).
- **Warming** is a greenhouse term in the air grid's outgoing heat by the body's CO2 (and vapour). More CO2,
  warmer planet; ice and snow melt, the sea rises through stage 1.
- Fire also needs the near gas's oxygen and uses it up (the lane of 2026-11-30 builds the rule).

### 4. A body's mass is counted (built 2026-12-24, new worlds only: docs/decisions/bodies-and-orbits.md)
- A per-body ledger of mass added and removed (`Server::matter_out` already books by cause). `Interior`'s
  mass is the data row's less the ledger; the pull follows by ADR 0181 (the orbits of its moons do not yet).
- By hand this changes nothing one can feel on a planet, and on a small moon a hundredth after some three thousand blocks; it is for the late game's planet-eating machines.

### 5. Terraforming
Not a system of its own: stages 1 to 4 are the levers (water, gases, heat), and the biome a column shows
follows its climate over years. Designed when the first four stand.

## Three clocks and the calendar (the developer, 2026-11-30; final)
Surveyed the same day: the world ran on real speed, 48x (the day, the air's and land's water), about 52x (the
calendar: ground water) and 300x (heat held in blocks: `HEAT_PACE` 6 x `LIGHT` 50), and a year of 334 days,
167 hours of play, in a game that reaches orbit in 10 to 15. The developer's rule: nothing a player does may
take ten real hours to show; only a whole planet's climate may be slow.

**The calendar.** A day is **25 minutes** (1500 s; was 1800). A year is **six months of six days**: 36 days,
15 hours of play; a month is one turn of Luna's phases, 2.5 hours; a season is 9 days, 3 h 45 min. (A first
call of a 12-day year at 30 minutes was dropped as too quick.)

1. **Real speed** for what is watched: stored water's flow, fire, lava's flow and an eruption's pour, gas, bodies.
2. **The day clock, 57.6x** (86,400 / 1500): a game day does a real day's work: the sun, rain, rivers,
   the needs (hunger follows the day: about 37 min standing).
3. **The season clock, about 584x** (a real year / 54,000 s): a game year does a real year's work. It replaces
   the calendar's 52.5 and heat's 300: ice, snow, the ground's and the sea's stored heat, the season's lag,
   ground water, lakes.

Targets on the season clock (scaled from the survey, to be measured when built): 25 cm of ice at -10 C in
about 18 min, 1 m in about 4.7 h (9.2 h before); an ice block at +10 C gone in about 38 min (70); the first
snow layer in about 26 min of heavy snow (5.2 h); ground water back in about 29 min (5.4 h); a drained lake
back in 1 to 4 h (10 h); a full sea's waves in about 8 min on the day clock (8 h).

**Plants are faster than the calendar** (the developer: make crops and wild plants faster). Proposed numbers,
to be tuned by playing: a crop ripens in one game day (25 min; was 45) in its season and at half speed out of
it (near the equator, without seasons, at full speed all year), stopping only under frost or snow, so no crop waits out a season; a wild plant taken grows back after 3
game days (75 min; was at the next year).

Also decided:
- **The year by Kepler still** (ADR 0181): the 36 days come from the sun's row, not a constant set by hand.
- **Luna is brought in** to a month of 6 game days (9,000 s between new moons; 45,936 s before): about a third
  of her distance, about 3 times as wide in the sky. The look is the developer's to confirm on a film.
- **A volcano erupts once or twice a year** (every 7.5 to 15 hours of play; was every 3 years, about 500 h).
- **The 4 km Terra is the default again** (replaces ADR 0265's 8 km default; 8 km stays offered), once the
  poles' heat is right.
- Bugs the survey found, to fix: crops do not grow under time warp; `/sleep` moves the clock and nothing else
  (proposed: sleeping is a time warp, so everything advances); `hydro::TAU_GROUND` is hard-coded for the 4 km
  year; ponds never evaporate (stage 1); a fire warms nothing (stage 3; ADR 0303: through the air).
- All of this is a new generation; older worlds are dropped (the developer: fine while in development).

## Cost rules
- The coarse scale runs on the air worker and never on the frame thread; the fine scale stays inside
  `WATER_BUDGET`. Each stage writes its row in `docs/perf-debt.md` (principle 14).
- Not done: 1 m water for the open sea (ADR 0255: about ten times the budget). The sea is counted and its
  level real, its cells stored only where touched.

## Decided by the developer, 2026-11-30
- How fast the climate answers: a large coal works warms the planet by about 1 C in 10 hours of play, and it
  comes back down when the burning stops.
- Drops are a new generation. While the game is in development an old generation may simply be dropped:
  no need to keep old worlds loading as they were.
