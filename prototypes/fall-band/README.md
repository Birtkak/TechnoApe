# Fall band spike: a river waterfall as a band of stored water

**Question** (`docs/design/reactive-world.md` stage 2): can a river waterfall be simulated as a **band** of stored
1 m water, cheaply and stably? The band is some tens of metres of channel above the sill, the fall, the plunge pool
and a run-out. A fixed coarse flow feeds its upstream edge and its downstream edge drains. Four parts:
1. its awake nodes and cost a step, with and without cutting `settle` at the fall's links;
2. whether it holds its levels for an hour and conserves water exactly;
3. how short the reaches can be before the fall's shape changes;
4. what happens when it is made and removed while water runs: the jump a viewer sees, and the hand-back to the
   coarse store.

**Answer: yes.** A 6 m channel with a 12 m fall, 32 m above the lip and 32 m below the plunge pool, is 438 stored
nodes. It costs **0.05 ms a step at every flow** (all of it awake, far under 3,000). It holds its levels to a few mm
for an hour and its ledger is exact to the unit. Building it in the engine needs two changes to `liquid.rs`'s
`settle`; one of them fixes a bug that stops a fed pool from ever spilling. The downstream edge must be **held at
the coarse river's stage**; with that, 4 columns of run-out are enough. Handing the band back is exact. Remaking it
from the coarse cells' water is exact too, but it swings for up to a minute.

## Setup

`src/liquid.rs` and `src/liquid/phases.rs` are the engine's files copied unchanged; `crate::` becomes `engine::`
and their tests are cut. `patch_cut.py` then applies the spike's three changes, each behind a flag that is off by
default:
- `cut`: in `gather` (and so in `settle`), a link between floors more than `cut` blocks apart is neither followed
  nor counted against calm. `flatten` keeps that link's flow, and the node pouring over it stays awake.
- `wake_shore`: `flatten` wakes a body node that can spill onto a lower neighbour outside its body.
- `cut_fast`: every link flowing at `VSLOW` or faster is cut too, so `settle` works on each calm part of a body.

To rebuild the copy from the engine's file:
`sed 's/crate::/engine::/g; s/^#\[cfg(test)\]$/#[cfg(any())]/' ../../crates/engine/src/liquid.rs > src/liquid.rs && python -I patch_cut.py src/liquid.rs`.

The ground (`Band` in `src/main.rs`): banks at 50, all columns stored.
- The reach above the lip has its floor at 39: a pool held 1 m deep by the sill.
- One lip column, floor 40.
- A 12 m drop to an 8-column plunge pool, floor 25.
- The run-out, floor 28.

At the upstream edge the coarse flow is poured in whole units, spread across the width. The downstream edge is
either a free overfall (a weir, q = 1.705 h^1.5 m³/s per metre) or held at a stage, like the engine's downstream
open end. Each run starts with both pools full to their sills, then runs 600 s of game to settle.

Commands: `cargo run --release -- q1|q2|q3|q4|lake|profile`. Release build (fat LTO), Ryzen 5 5600X, one run each,
with other sessions sharing the PC. Each command prints one JSON line a case (`out/` is not kept).

## Measured

### 1. Awake nodes and cost (channel 6 x 32 + lip + 8 + 32 = 438 stored nodes, free-overfall end)

| inflow m³/s | `settle` as the engine has it (+ shore wake) | cut at the fall's links (`cut=2`) | also cut at fast links (`cut=-2`) |
|---|---|---|---|
| 0.2 | 438 node-steps a step, 0.050-0.056 ms | 409, 0.048 ms | 154, 0.026 ms |
| 2 | 438, 0.049-0.060 ms | 438, 0.055 ms | 437, 0.064 ms; level wobble up to 1.7 cm |
| 20 | 438, 0.049 ms | 438, 0.048 ms | 438, 0.061 ms |

A channel band is all awake because the whole river flows. That is fine: it is small.

The cut matters for a **lake** above the sill. In the run below, a 64 x 64 lake 1 m deep is fed across its full
upstream edge, then 8 x 6 columns of outlet channel lead to the lip (4,294 stored nodes):

| inflow m³/s | engine `settle` (+ shore wake) | `cut=2` | `cut=-2` |
|---|---|---|---|
| 0.2 | 1,236 awake, 936 node-steps, 0.20-0.26 ms | **38 awake**, 55 node-steps, 0.12 ms | 90 awake, 56, 0.13 ms |
| 2 | 3,594 awake, 3,670, 0.85-1.31 ms | 3,768, 3,691, 0.73-0.85 ms | 3,931, 3,942, 0.94 ms |
| 20 | 4,259 awake, 4,236, 0.95-1.08 ms | 4,193, 4,245, 0.78-1.11 ms | 4,240, 1.24 ms |

- **At 2 m³/s the lake does not sleep with any cut.** Its surface slopes 2.5 cm along its 64 m by friction, then
  drops 7 cm more into the outlet (`profile`). `SETTLE_DH` asks for 3 cm, so the lake is never "calm": fed water
  that flows is not still water.
- At 0.2 m³/s the cut lays the lake flat and leaves only the lip and the inlet awake. The 0.12 ms a step is mostly
  `gather` walking all 4,294 sleeping nodes every 15 steps from those few awake ones.

**The engine as it is (`ENGINE_AS_IS=1`, no shore wake) never spills.** `settle` lays a fed pool flat and asleep
beside a dry lip. The pours wake only the inlet, and every 15 steps the pool is laid flat again, so water never
reaches the lip. Over an hour at 0.2 m³/s in the channel, 0 m³/s went over the fall and the pool rose from 40.7 to
44.4 m. The wide lake at 0.2 and 2 m³/s also showed 0 awake. This bug is not specific to the spike: any lake fed
slowly up to a dry sill does the same. The shore wake fixes it, and every other row here has it on.

### 2. An hour of simulated time (216,000 steps, 32/32 band, free-overfall end)

| inflow | out over the hour | stored m³ (lo-hi over the hour) | levels lo-hi: mid reach / lip / plunge pool / run-out | worst ledger error | CPU for the hour |
|---|---|---|---|---|---|
| 0.2 | 0.1998 m³/s | 411.8-412.6 | 40.084-085 / 40.051-052 / 28.325-330 / 28.241-245 | **0 units** | 12 s |
| 2 | 2.0000 | 564.82-564.85 | 40.317 / 40.190 / 28.850-851 / 28.692 | **0** | 11-22 s |
| 20 | 20.0000 | 1082.52-1082.55 | 41.358-359 / 40.748 / 30.253-254 / 29.979-980 | **0** | 11-12 s |

- The ledger is checked every second: `stored == start + fed - drained`, in units.
- No drift, no drying, no flooding.
- The 0.2 m³/s row's outflow falls short by 0.0002 m³/s because the weir rounds each step's take down to a whole
  unit; the water is still in the band, not lost.
- `cut=2` gives the same rows. `cut=-2` is also exact, but its levels wobble 1.7 cm at 2 m³/s.

### 3. How short the reaches can be (`cut=2`)

The fall's shape is measured as 8 points: the 4 columns up to and including the lip, the plunge pool's mean level,
and the first 3 run-out columns, each the mean over 120 s. Each run is compared with a 64/64 band; the table gives
the largest difference.

| reach length (columns) | 4 | 8 | 16 | 32 |
|---|---|---|---|---|
| upstream, 0.2 / 2 / 20 m³/s | 3.8 / 0.2 / 0.0 cm | 3.8 / 0.2 / 0.0 | 3.5 / 0.2 / 0.0 | 2.9 / 0.5 / 0.0 |
| downstream, free-overfall end | 24 / 62 / 126 cm | 18 / 50 / 112 | 11 / 35 / 90 | 3 / 18 / 55 |
| downstream, end **held at the stage** | 0.2 / 0.2 / 0.0 cm | 1.9 / 0.2 / 0.0 | 5.2 / 0.1 / 0.0 | 12.3 / 0.0 / 0.0 |

- **The reach above the lip can be 4 columns.** The lip is a control: it fixes the level just above it. The 2-4 cm
  at 0.2 m³/s is the pool's own few-cm slack.
- **With a free-overfall end, the run-out never gets long enough.** The plunge pool's level is set by the
  tailwater, and with a weir at the band's end the tailwater depends on how much run-out lies between the pool and
  the weir.
- **Holding the end at the coarse river's stage makes the length not matter** at 2 and 20 m³/s: 0.2 cm at 4
  columns. The stage here is the 64/64 band's own mean level at that column.
- At 0.2 m³/s the held end drifts 2-12 cm at 8-32 columns. This spike did not explain why; 600 s may not be enough
  to settle a 0.2 m³/s pool against a held edge.
- The stage must come from the coarse river: the plunge pool sits about 1:1 on the tailwater's error.

### 4. Removing and remaking the band while water runs (32/32, `cut=2`, after 600 s)

| inflow | handed back | lost | jump on removal: upstream / fall / downstream cells | remade from the cells: units off, worst swing, within 1 cm of the old profile after | out to the coarse store while it settles | remade dry instead: 99 % full after |
|---|---|---|---|---|---|---|
| 0.2 | 1,668,388 units | **0** | 0.3 / 4.9 / 4.2 cm | 0, 3.8 cm, 20 s | 0.18-0.24 m³/s | 2,112 s |
| 2 | 2,314,820 | **0** | 1.0 / 19 / 10 cm | 0, 8.9 cm, 44 s | 1.42-2.14 | 321 s |
| 20 | 4,434,065 | **0** | 7.6 / **75** / 12 cm | 0, 55 cm, 56 s | 10.8-25.2 | 89 s |

- **Removal:** each column's units go to its 8-column coarse cell, so the sum is exact. No water is in flight
  outside the nodes; the falling sheet is node water too.
- **The jump a viewer sees on removal** compares the live surface with each cell's water spread flat over its
  floors. In the fall's cells (lip and plunge pool in one flat level) it reaches 0.75 m at 20 m³/s. Elsewhere it is
  12 cm or less.
- **Remaking from the cells** pours each column to its cell's flat level, then puts each cell's rounding into its
  deepest column, so the units match exactly. There is no pop at that instant, because the drawn level is the one
  it starts from. The band then flows into its shape, swinging up to 55 cm at the fall for under a minute, and its
  outflow to the coarse store swings 0.5x-1.3x.
- **Never make a band dry from the flow alone:** it takes 1.5-35 minutes to fill, while the river below gets nothing.

## Recommendation for `liquid.rs` and `falls.rs`

**1. `flatten` wakes the shore (`liquid.rs`, about 15 lines). Needed regardless of falls.** After laying a body
flat, wake each node that has a link to a node outside the body, lower than its new surface within the window,
that `spreads` and `moves`. Without it, a fed lake laid flat below a dry sill never spills (measured above). Cost:
one pass over a laid body's links, every `settle` that lays it.

**2. Cut `settle` at a fall's links (`liquid.rs` `gather` and `flatten`, about 15 lines).**
- `gather` skips links between floors more than `FALL_M` (2) apart, both for joining and for the calm test.
- `flatten` keeps those links' speeds and keeps the lip node awake.
- What it buys: a slowly fed lake above a fall sleeps (1,236 awake down to 38 at 0.2 m³/s).
- What it does not buy: a lake that carries real flow (2 m³/s or more through a shallow 64 m lake) slopes past
  `SETTLE_DH`, so it stays awake whatever the cut. Lake 816's 33,820 awake nodes will not go to sleep this way;
  storing a band does that instead (point 3).
- Do not cut at every fast link (`cut_fast`): no gain at 2 and 20 m³/s, and it wobbles 1.7 cm.
- Follow-up: `gather` should stop at sleeping nodes that were already laid. Today a few awake nodes beside a
  sleeping lake make it walk the whole lake every 15 steps (most of the 0.12 ms at 4,294 nodes; about 1 ms
  predicted at lake 816's 45,000 nodes, not measured).

**3. Store a band, not the lake (`falls.rs` `store_fall`, about 100 lines).**
- Store the columns from 8 upstream of the sill to 8 past the plunge pool, across the channel's width. Upstream
  length hardly matters (4 columns measured); 8 gives a margin.
- The upstream edge is fed the coarse flow through the existing `pour_inlets` and river inlet machinery. For a lake,
  the edge is inside the lake: it is poured the flow too and holds the lake's level through the sill. Not measured
  here: an inner edge held at the lake's level instead of poured.
- The downstream edge is the existing river downstream open end, held at the **coarse channel's stage for the
  current flow** (`hydro::Land`'s channel depth over its bed). It must not be a free overfall, which needs more than
  64 columns of run-out.
- Size: a 6 m fall with 8 + lip + 8 + 8 columns is about 150 nodes; the measured 438-node band costs 0.05 ms a step
  at any flow. A 30 m wide river is about 750 nodes. Lake 816's fall drops from about 7 ms a step to well under
  0.5 ms (predicted from these rates, not measured on the real lake).

**4. Making and removing the band (`falls.rs`, with stage 3's hand-over).**
- Remove: sum each column's units into its coarse cell (`Liquids::hand`, `take`). Measured exact.
- Make: fill each cell's columns flat to the cell's water, put the rounding into one column, then let it run.
  Measured exact, settling in under a minute.
- Hysteresis: make the band at `FALL_REACH` (128 columns) and remove it at about 160. Otherwise a player standing at
  the edge pays the 0.75 m pop and the minute of swing over and over. At 128 m away a 0.75 m step in a
  falling sheet is small.
- Better, not measured: keep each fall's last profile, a few hundred bytes, and remake the band from it. That makes
  both the pop and the swing near zero; the profile is only used when the coarse flow still matches it.

Cost to build: points 1 and 2 are about 30 lines in `liquid.rs` with two tests (a fed pool spills over a dry sill; a
slowly fed lake sleeps beside its running fall). Points 3 and 4 are about 150 lines in `falls.rs`, plus a test that
replays stage 1's lake-816 fall stored as a band. Rivers then get waterfalls wherever the bake's drop over a reach
exceeds `FALL_M`, by the same path.

## Not checked
- A band on the real planet's grid (its corners, a curved channel, a fall wider than its channel).
- The held edge at 0.2 m³/s drifting 2-12 cm.
- A coarse flow that changes while a band runs (flood, drought). Only fixed flows were fed.
- The fall's look; no frames were rendered.
- The cost of the shore wake on large bodies.
