# The Electric age, the list

What is to be built for the Electric age (`docs/design/progression.md`, ADR 0482): from the first dynamo to the
**Compute Box**. The developer asked for it on 2026-12-17, which lifts ADR 0463's hold on new content for this
age. A line is ticked when it is in main. Names below are fixed so the parts can be built side by side: data,
code and models use them as written.

Reuse before code: a machine with a window whose works run on power is data today. A `driven = true` furnace
row (data/recipes.toml) runs at `max(shaft drive, electric share)` (crates/server/src/furnaces.rs), so a
`kind = "use"` row in data/power.toml makes it electric; the vacuum pump is the pattern.

Ids: blocks 840 to 869 are the data part's, 870 to 889 the code part's. Decision entries are written `[draft]`
and numbered at merge (next free: 0483).

## A. Code (server and engine; one writer)
- [x] **Electric heat:** a furnace row whose fire is its power share, no fuel: heat rises toward its `top` by the
      share it gets (`electric furnace`, `arc furnace`, `crystal puller`)
- [x] **Electric motor:** a block that draws power and turns the shaft it touches, as a steam engine's shaft does
      (`electric motor`): bellows, conveyors and any shaft machine run where only a cable reaches
- [x] **Sorter:** a conveyor piece that sends one chosen item one way and the rest straight on (`sorter`)
- [x] **Turbine:** a steel-boiler piece that takes far more steam than the generator piece and gives several times
      its 2500 W (`steam turbine`)
- [x] **Mining drill:** an electric drill that digs the cells ahead of it and puts what it digs out behind
      (`mining drill`)

## B. Data (items, blocks, recipes, power, journal)
- [x] **Electric shaft machines:** `use` rows for the crusher, sawmill, trip hammer and wire drawer
- [x] **Battery:** `lead-acid battery` (a `store`), its `sulfuric acid` from roasted galena, its lead plates
- [x] **Ore line:** `ore washer` and `centrifuge` (driven electric machines): more metal from the same ore
- [x] **Chemistry:** `aluminium` from bauxite (alumina, then the electrolyser), `plastic` from wood or crops
- [x] **Silicon:** `quartz` from quartz-veined rock and quartzite; `arc furnace` (quartz and coke to `silicon`),
      `crystal puller` (silicon to a `silicon boule`, sawn to `silicon wafer`), `chip fab` (wafers to `chip`)
- [x] **The Compute Box:** `circuit board`, `chip`, `memory`, `aluminium case`; the `compute box`, a block to place
      and an item other recipes will take
- [x] **Journal:** an `electric` entry each, the main path from the dynamo to the Compute Box

## C. Models (one each, `docs`' machine look: a calm riveted casing, one frame a hatch)
- [x] `electric motor`, `sorter`, `steam turbine`, `mining drill`, `electric furnace`, `lead-acid battery`,
      `ore washer`, `centrifuge`, `arc furnace`, `crystal puller`, `chip fab`, `compute box`

## Open
What the Compute Box shows on a screen besides the base's power (ADR 0498); the playthrough bot taken to the Compute Box.
