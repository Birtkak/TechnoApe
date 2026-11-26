# The hand-over at the stored region's edge (ADR 0236 stage 3, the plan)

Written for the engine step after stage 1 (`water-stage1`) merges. Nothing here is built.

## What is where

- **The coarse land** (this spike's `Land`, on the server beside `Weather`): per air column its ground water; per
  baked river cell (`Map::rivers`, 8 m) a channel store with its holding time (length over the rest speed); per
  lake its volume over its bed, spilling by the weir law at its outlet; the sea is what is left of `Air::sea`.
- **The stored region**: `Liquids`' nodes, block by block. A map river cell is **stored** when any column of it
  (8 x 8 columns on the 4 km planet) holds a stored node of its river's water; else it is **coarse**.

## The rule: one owner a river cell

A river cell's water is either its coarse store or its columns' stored units, never both.

1. **A cell becomes stored** (the region grows over it, a player or edit nears): its coarse store `s[k]` is laid
   into its columns as stored units, at the rest profile (the bake's `Seg` depth scaled by `s[k] / rest`), the
   remainder (under a unit a column) staying in the store until the next cell; `s[k]` goes to 0 and the cell is
   skipped by the coarse step. Units moved: `s[k]` out, the same in. Exact.
2. **A cell becomes coarse** (the region shrinks): the units of its columns' river nodes are summed into `s[k]` and
   the nodes removed. A cell is given back only whole (every column of it unstored at once), so no cell is half
   owned. Its ground under the water stays generated (the bake's bed); a dug bed keeps the cell stored (as
   `forget_matching` keeps a column whose ground changed).
3. **Inflow edge**: a coarse cell whose receiver `to` is stored pours its outflow (`s[k] * frac`, the same units
   the coarse step computes) into the stored node at the receiver's upstream edge column, the deepest wet column
   of its channel across the cell boundary. This replaces `feed`, `rainfed` and the open end that holds a level.
4. **Outflow edge**: a stored river node whose link leads into a column of a coarse cell does not link to a
   generated level. The link's flux (the shallow-water link's own flow, computed as now on the stored side from
   its head and a free outfall: critical depth, Q = b sqrt(g) h^1.5, the stage-1 spill rule) leaves the node and is
   added to the coarse cell's store `s[k]`. This replaces the open end's level snap and `book(acct, d)`.
5. **Lakes**: a lake is stored whole or coarse whole (its volume is one number). A stored lake's outlet is an
   outflow edge (4.); a coarse lake fed by a stored river takes the units as `Lake::v`.
6. **Ground water**: the column's coarse ground water is the aquifer of ADR 0190. A well's trade (`seep`) draws
   from the air column's ground water store instead of the bake's rest head; the touched cell's `dev` becomes the
   store's change, so `ground_extra` goes.
7. **Rain on stored columns** lands as stored water (the column's share of `Air::fell`, by its land area), not as
   runoff into the coarse store: the air column's runoff given to the land is cut by the stored columns' share.

## The test (red first)

- `a_river_stepped_across_an_edge_carries_the_same_flow_on_both_sides`: a straight baked reach, the middle third
  stored. Over 600 s at rest the units poured in at the inflow edge equal those handed back at the outflow edge
  within the stored water's change, and the coarse cells downstream carry the flow of those upstream within 1 %.
- `a_unit_in_is_a_unit_out_at_a_moving_edge`: the region grows over cells and shrinks off them every 30 s; the
  air's ledger plus the land's stores plus the stored units never changes (whole units, exact).
- the conservation test of this spike (a year) on the engine's types.

## What goes (ADR 0236 lists them)

`reach_extra`, `rain_held`, `run_reaches`, `reach_flow` (a wheel reads the coarse store's flow, or the stored
node's), `lat` / `lacc` (a column's own runoff is rain on a stored column, 7.), `sea_extra` (the sea is `Air::sea`),
`Weather::feeding`'s `split` and `BASE` (the coarse land's split, every unit of runoff), `book`.

`Weather::feeding` today hands a column's runoff to the river cells in that column by their *whole* own catchment,
capped at the column's land: a river head drains at least 0.15 km^2 and a 128 m column holds 0.016 km^2, so on
this bake the reaches get 15.9 % of the land's runoff and the rest stays in the sea term. The spike's split (each
8 m map cell down its steepest descent, a pit spilling over its lowest neighbour, to the first river cell, lake or
sea) drains 72.5 % of the land to rivers and lakes, 0.3 % to pits, the rest straight to the coast. It is built once
at load (1.2 s for the 4 km planet's 3.5 M cells, one thread) and is the split the engine takes.

## Risks

- **Determinism**: the coarse step is integer units in index order on one thread (`Land::step`); no float sum
  crosses threads. Stored-region growth must happen at fixed tick points, as `Weather`'s landings do.
- **Save format**: the coarse stores are new state (ground water a column, a store a river cell, a volume a lake):
  a seventh tail after the snow's, written only where a store differs from its rest (most cells at rest at load).
- **The edge's flux at rest**: a stored reach at rest must pass exactly the coarse flow, or water piles up at an
  edge. The free outfall at 4. sets its own depth; the stored reach then settles to the depth that passes the
  inflow (Manning, ADR 0236's friction), which may differ from the baked depth by centimetres. That is the real
  answer, not a fault.
