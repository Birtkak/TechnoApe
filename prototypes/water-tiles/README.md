# Water on flat tiles

**Question:** does keeping the water in flat 16 x 16 tiles, instead of a store of columns with links, make its step
much faster? (Asked 2026-12-21, when a run of 50 players spent 3.2 of a tick's 16.5 ms on water.)

**Answer: no.** The same rule on tiles is 1.3 times as fast, not the ten times hoped for. Not taken into the engine.

`cargo run --release` (the code: `git show 327307e6:prototypes/water-tiles/src/tiles.rs`) runs the engine's water and the tiles side by side on five scenes: one gap a column, open to the
sky, water alone (what the tiles do not have: roofs, several gaps, other fluids, the unloaded edge). ns an awake
column and step, one run on a quiet PC:

| Scene | Engine | Tiles by rows | A cell at a time |
|---|---|---|---|
| deep basin, 9,216 columns | 62.5 | 48.4 | 49.4 |
| dam break, 16,384 | 60.2 | 47.3 | 65.0 |
| puddles, 65,536 | 207 | 155 | 137 |
| falls, 9,216 | 72.4 | 55.1 | 70.5 |
| one drip | 185 | 141 | 80.8 |

- Where the tiles' time goes in the deep basin: 32 ns the flow rule itself, 8 gathering, 3 who stays awake, 6 settling.
  The rule is arithmetic that no layout takes away; the columns' look-ups were already a small part.
- An early figure of 6.6 ns was a simplified rule (no friction, no carried speed, no thin film), so it said nothing
  about the engine's.
- Two scenes end the same to the unit; in three, 2 to 5 columns are 1 or 2 units (of 4,096 a block) off after hundreds of steps. Not hunted
  down, since the answer does not turn on it.
- In the 50 player run about half of the water's time is the edge of what is stored (`open_ends`, asking the ground beside
  it), which this does not cover. That is the place to look next, not the layout.
