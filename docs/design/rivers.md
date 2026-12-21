# Rivers at rest

- **Status:** design proposal, 2026-11-10, for the spike `prototypes/river-reach`. **Built:** rivers and lakes with
  counted water (ADR 0059), the developer's call (ADR 0020, 0026). Until W3's air grid runs live, a reach's runoff is
  the bake's mean rain over its catchment. The rest is routine technical default until spiked. Tides were designed
  here too, built and removed (2026-12-21, `docs/decisions/bodies-and-orbits.md`).
- **The rule** (ADR 0020): water that is doing what generation says costs nothing and is stored
  nowhere. Only disturbed water is simulated. Every unit is counted either way.

## Rivers

### The reach graph
- The bake leaves the river network as lines. Cut at every confluence, lake and waterfall, they are
  **reaches**: a few thousand on Terra.
- A reach holds: its line, bed profile and width (from the bake), the reaches it flows into, and one
  number that changes, **its water** in the liquid's units.
- Once a second (the air's step) each reach, upstream first:
  - takes in the runoff of its catchment (`air.md`, pass 7) and what the reaches above let out;
  - lets out a flow that grows with its water (a fixed curve per reach, from its slope and width);
  - loses a little to evaporation and seepage.
- **Lakes** are reaches with a large store and a spill level. A lake with no outlet in a dry basin
  shrinks to a salt flat by itself.
- A few thousand integer updates a second: nothing. It runs for the whole planet, always.
- Droughts, spring floods from snow melt and dry river beds all follow from the rain, with no extra rule.

### A reach at rest
- The generator fills a reach's columns to the level its water gives (a second curve per reach: water to
  depth). It is the river's version of "every column under the sea level holds water up to it".
- Levels are stepped to an eighth of a block, so a slowly rising river changes its mesh rarely.
- Speed is flow over cross-section. **A water wheel, a boat or a swimmer reads the reach's speed without
  waking any water.** Wheels sit in every early base, so this matters more than anything else here.
- Drawn as the sea is: surface quads with the chunks, moving along the line's direction.

### A reach disturbed
- An edit in or beside the river, a bucket, a pump, or live water arriving wakes the columns around it,
  exactly as touching the sea does today. They become stored, simulated water.
- The live patch has two open ends in the river. The upstream end **pours in** the reach's flow; the
  downstream end **takes out** whatever arrives. Both book against the reach's water, as the open sea
  books against `sea_extra`.
- **A dam** is then nothing special: live water piles up behind it, the downstream end receives less, the
  reaches below get less, and their generated level falls. Break it and a real wave runs down the live
  patch; past its end the reaches below simply receive more for a while.
- When the patch is calm and matches what the reach would generate, its columns are forgotten again.

### Questions for the spike
1. No visible step where a patch wakes or sleeps: the generated level and the simulated one must agree
   within the dead band (1/64 block).
2. The ledger: reach water + stored columns + the rest stays constant through a dam built and broken, in
   the soak.
3. How long a flood wave should stay live before the reaches take it back (cost against truth).
4. A pump or a wheel in an undisturbed reach wakes nothing: asserted by a work counter.
5. Waterfalls: a reach boundary with a drop. Drawn by the client; live only when touched.
