# Water cycle spike (ADR 0236 stage 3, first part)

**Question.** Can the coarse water cycle be built on two scales of one physics: vapour in the air grid, and counted
land stores (soil, ground water, channels, lakes to their spill, the sea) on the baked river graph? Does it keep
every unit, settle to the bake's rest flows and lake levels, cost little on one thread, and at what pace does a
drained lake refill?

**Answer.** Yes. Over three game years on the real bake (seed 303036600, planet 6144) the books close to the unit.
The rivers settle to the bake's flows: to the sea **38.7 m^3/s against the bake's 38.13 (+1.5 %)**, and the median
river cell carries **1.02x** its baked flow. The lakes stand a **median 5.9 cm** over their spill. The cost is
**0.7 to 1.6 ms of one thread per game second for the air** (already paid today) **plus 0.15 to 0.37 ms for the
land**. A drained lake is back at its spill in a **median 20 game days (10 h of play)**. 64 of the 364 lakes with
an outlet, the largest of them, are not back within a game year.

## What it is

`cargo run --release -- years=3 drain=1` (from anywhere inside the repository, which finds the bake in
`saves/bakes`). `diag=1` prints where the bake's flow goes and how much of the land drains, then stops.
`cargo test --release` runs the year's ledger and the lakes' volume against level.

- **The air** is the engine's own `bake::air::Air`, unchanged: vapour, cloud and soil water per 128 m column (4
  layers), evaporation toward saturation at the ground's temperature (faster in wind), the wind's carry,
  condensation by cooling (layer 0 rides the ground, so air pushed over a range cools and rains: orographic lift;
  convergence lifts it at fronts), and rain and snow. Its one fake is `sea: i64`, where every unit of rain on water,
  runoff and evaporation from water went. The spike keeps the air and splits that term.
- **The land** (`src/land.rs`), stepped after each 10 s air step:
  - the air's per-column runoff (soil seep and overflow) is taken out of `sea`: `BASE` (0.5) recharges the
    column's **ground water** (a linear store, Dupuit's S_y L^2 / 3 K b, 19,500 game s at ADR 0190's calendar
    pace), the rest and the ground's recession run off;
  - the runoff goes where the land really drains. Each 8 m map cell follows its **steepest descent**, a pit spilling
    over its lowest neighbour, to the first river cell, lake or sea it meets. 72.5 % of the land drains to rivers
    and lakes, 0.3 % to pits (sent to the sea) and the rest straight to the coast. This is built once at load, in
    1.2 s;
  - each of the 11,506 **channel cells** (`Map::rivers`, 8 m) is a store holding its water for length / speed (the
    bake's rest depth and Manning's speed, clamped 0.3 to 2 m/s), stepped at 1 s and passed downstream;
  - each of the 987 **lakes** holds its volume over its sorted beds. Rain on it and evaporation from it are its own,
    by area, out of the air's own water evaporation for its column. A lake over its spill pours over its outlet by
    the broad-crested weir law, Q = 1.7 B H^1.5;
  - **the sea** is what is left of `Air::sea`.
- Every move is whole units (4096 a m^3) in index order on one thread, so the air's ledger plus the land's stores
  never changes.

## Measured (`results-3-years.jsonl`)

| | year 0 (from the bake's rest) | year 1 | year 2 (every lake drained at its start) |
|---|---|---|---|
| ledger drift, units | 0 | 0 | 0 |
| to the sea, m^3/s (bake 38.13) | 38.26 | 38.69 | 24.50 |
| daily to-sea flow, low to high | 18.2 to 50.4 | 28.0 to 50.4 | 12.5 to 34.0 |
| a cell's flow over the bake's, q10 / q50 / q90 | 0.62 / 1.02 / 1.52 | 0.66 / 1.02 / 1.53 | 0.05 / 0.98 / 1.52 |
| flow-weighted mean abs ln ratio | 0.222 | 0.215 (about 24 %) | 1.13 |
| lake over its spill, m: q10 / q50 / q90 / max | 0.001 / 0.058 / 0.213 / 0.512 | 0.001 / 0.059 / 0.213 / 0.512 | -7.9 / 0.033 / 0.209 / 0.424 |
| lakes under their spill (evaporation beats inflow) | 10 | 10 | 76 |
| the air's runoff / what reached rivers and lakes, m^3/s | 57.5 / 43.8 | 57.5 / 43.8 | 57.5 / 43.8 |

- **The rest state** of ADR 0177 and 0236: the year's mean river flows are the bake's to 1.5 % at the mouths, and
  per cell within a factor of 1.5 for 80 % of them. The spread comes from the bake's rule (rain less 0.02 mm a day
  per C, at least a tenth of the rain) set against the air's own soil, whose runoff is 57.5 m^3/s against the rule's
  45.6, and from the drainage split. The bake should take its rest flows from this model's year (its stage 6, the
  formula as the simulation's rest), not the reverse.
- **The lakes' rest** is their spill plus the weir head that passes their inflow: centimetres, 0.5 m at most (the
  largest inflow over a narrow outlet). Ten lakes lose more to evaporation than they get and stand under the spill,
  which is what a real lake in a dry place does.
- **The cost.** Air step 6.9 to 15.7 ms on one thread (the high number with other sessions' builds on the PC), land
  step 1.5 to 3.7 ms, for each 10 s game step: 0.84 to 1.9 ms a game second together. The live `Weather` already runs
  the air on a worker. The land adds about a fifth of that. The 1 s channel sub-step is most of the land's cost
  (11,506 cells x 10).
- **The pace** (drained lakes, year 2, `refill_lakes`): back to the spill in 0.1 / 19.8 / 223 game days (q10 / q50 /
  q90) for the 300 lakes that came back. The 64 that did not are the largest: 1.9 to 3.1 million m^3 over 4 to 10 ha,
  fed by catchments whose inflow less evaporation is a few m^3/s or less. A game day is 30 min, so the median
  lake is back in about 10 h of play and the 90th percentile in about 110 h.

## The pace question (for the developer)

The air's rain already runs at the game's day: a 30 min day rains what a real day does, so every land flux is about
48 times real (and ground water runs at the calendar's 52, ADR 0190). The rest flows the bake lays as rivers are at
this pace. Hence:

- **As built (48 x real):** the numbers above. Rivers run at the bake's size, a small lake refills in a game day, a
  median one in 20 and the largest in over a game year.
- **Real rates (1 x):** every refill 48 times longer (the median lake 2.8 game years), and every river 48 times
  smaller than the bake's. The world would look dry.
- **Faster (P x):** the refills P times faster, but every river P times the flow. Refill time is volume over
  inflow, so a faster pace with rivers of today's size is not one physics.

The pace and the rivers' size are one knob. The spike's recommendation is to keep it as built.

## Shortcuts (each one line where it lives)

One aquifer everywhere (`TAU_GROUND`, to be the column's rock rows). Lakes in the air are counted in its water share,
and the land takes their rain and evaporation by area out of the air's own figure for the column (exact in sum, by
weight per column). The rivers' own surface is land to the air (narrow, under 1 %). Linear channel stores, no
backwater. A lake with no outlet only fills (a single one is fed: 0.05 m^3/s). Pits on the 8 m heights spill to
their lowest neighbour, and the 0.3 % left goes to the sea.

## Next

The engine step after `water-stage1` merges: `HANDOVER.md` (the stored region's edge) and ADR 0236 stage 3's
amendment.
